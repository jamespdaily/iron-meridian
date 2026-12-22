//! Vulkan instance, device and queue.

use anyhow::{Context as _, Result, anyhow, bail};
use ash::{ext::debug_utils, khr, vk};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicU32, Ordering};

const VALIDATION_LAYER: &CStr = c"VK_LAYER_KHRONOS_validation";

pub struct Context {
    /// Keeps the Vulkan loader library loaded for as long as the instance lives.
    _entry: ash::Entry,
    pub instance: ash::Instance,
    debug: Option<Debug>,
    pub surface: Option<Surface>,
    pub physical: vk::PhysicalDevice,
    pub device_name: String,
    pub device: ash::Device,
    pub queue_family: u32,
    pub queue: vk::Queue,
    /// Nanoseconds per GPU timestamp tick; `None` if the queue has no timestamps.
    pub timestamp_period: Option<f32>,
    /// How many samples a texture seen at a slant may take; 1 where the GPU can't.
    pub sharpest_slants: f32,
}

pub struct Surface {
    pub loader: khr::surface::Instance,
    pub handle: vk::SurfaceKHR,
}

struct Debug {
    loader: debug_utils::Instance,
    messenger: vk::DebugUtilsMessengerEXT,
    errors: Box<AtomicU32>,
}

/// Validation runs in debug builds, or when `IM_VALIDATION=1`; `IM_VALIDATION=0` turns it off.
fn validation_wanted() -> bool {
    match std::env::var("IM_VALIDATION").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => cfg!(debug_assertions),
    }
}

impl Context {
    pub fn new(window: Option<(RawDisplayHandle, RawWindowHandle)>) -> Result<Context> {
        // SAFETY: loads the system Vulkan loader; nothing else runs during the call.
        let entry = unsafe { ash::Entry::load() }.context("no Vulkan loader found: install a Vulkan driver")?;

        let mut extensions: Vec<*const i8> = match window {
            Some((display, _)) => ash_window::enumerate_required_extensions(display)?.to_vec(),
            None => Vec::new(),
        };
        // SAFETY: plain query.
        let layers_available = unsafe { entry.enumerate_instance_layer_properties()? };
        let validation =
            validation_wanted() && layers_available.iter().any(|l| l.layer_name_as_c_str() == Ok(VALIDATION_LAYER));
        if validation_wanted() && !validation {
            log::warn!("validation requested but {VALIDATION_LAYER:?} is not installed");
        }
        let layers: Vec<*const i8> = if validation { vec![VALIDATION_LAYER.as_ptr()] } else { vec![] };
        if validation {
            extensions.push(debug_utils::NAME.as_ptr());
        }

        let app = vk::ApplicationInfo::default()
            .application_name(c"Iron Meridian")
            .engine_name(c"Iron Meridian")
            .api_version(vk::API_VERSION_1_3);
        let info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_layer_names(&layers)
            .enabled_extension_names(&extensions);
        // SAFETY: every pointer in `info` outlives the call.
        let instance = unsafe { entry.create_instance(&info, None) }.context("creating the Vulkan instance")?;

        let debug = validation.then(|| create_debug(&entry, &instance)).transpose()?;

        let surface = match window {
            Some((display, handle)) => {
                // SAFETY: the window outlives the renderer, which owns this context.
                let handle = unsafe { ash_window::create_surface(&entry, &instance, display, handle, None)? };
                Some(Surface { loader: khr::surface::Instance::new(&entry, &instance), handle })
            }
            None => None,
        };

        let (physical, queue_family, device_name) = pick_device(&instance, surface.as_ref())?;
        log::info!("using GPU: {device_name}");

        let priorities = [1.0];
        let queues =
            [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_family).queue_priorities(&priorities)];
        let device_extensions: Vec<*const i8> =
            if surface.is_some() { vec![khr::swapchain::NAME.as_ptr()] } else { vec![] };
        let mut features13 =
            vk::PhysicalDeviceVulkan13Features::default().dynamic_rendering(true).synchronization2(true);
        // SAFETY: a plain query on a live instance.
        let has = unsafe { instance.get_physical_device_features(physical) };
        // Textures seen at a slant stay sharp where the GPU can do it.
        let sharp_slants = has.sampler_anisotropy == vk::TRUE;
        let features = vk::PhysicalDeviceFeatures::default().sampler_anisotropy(sharp_slants);
        let info = vk::DeviceCreateInfo::default()
            .enabled_features(&features)
            .queue_create_infos(&queues)
            .enabled_extension_names(&device_extensions)
            .push_next(&mut features13);
        // SAFETY: `physical` came from this instance and the features were checked in `pick_device`.
        let device = unsafe { instance.create_device(physical, &info, None) }.context("creating the Vulkan device")?;
        // SAFETY: family and index were requested above.
        let queue = unsafe { device.get_device_queue(queue_family, 0) };

        // SAFETY: plain queries on a live instance.
        let (timestamp_period, sharpest_slants) = unsafe {
            let family = instance.get_physical_device_queue_family_properties(physical)[queue_family as usize];
            let limits = instance.get_physical_device_properties(physical).limits;
            let sharpest = if sharp_slants { limits.max_sampler_anisotropy.min(8.0) } else { 1.0 };
            ((family.timestamp_valid_bits > 0).then_some(limits.timestamp_period), sharpest)
        };

        Ok(Context {
            _entry: entry,
            instance,
            debug,
            surface,
            physical,
            device_name,
            device,
            queue_family,
            queue,
            timestamp_period,
            sharpest_slants,
        })
    }

    /// Validation errors reported so far (always 0 when validation is off).
    pub fn validation_errors(&self) -> u32 {
        self.debug.as_ref().map_or(0, |d| d.errors.load(Ordering::Relaxed))
    }

    pub fn validation_enabled(&self) -> bool {
        self.debug.is_some()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the renderer has destroyed every child object and waited for the device to idle.
        unsafe {
            self.device.destroy_device(None);
            if let Some(s) = &self.surface {
                s.loader.destroy_surface(s.handle, None);
            }
            if let Some(d) = &self.debug {
                d.loader.destroy_debug_utils_messenger(d.messenger, None);
            }
            self.instance.destroy_instance(None);
        }
    }
}

fn create_debug(entry: &ash::Entry, instance: &ash::Instance) -> Result<Debug> {
    let errors = Box::new(AtomicU32::new(0));
    let info = vk::DebugUtilsMessengerCreateInfoEXT::default()
        .message_severity(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR | vk::DebugUtilsMessageSeverityFlagsEXT::WARNING)
        .message_type(
            vk::DebugUtilsMessageTypeFlagsEXT::GENERAL
                | vk::DebugUtilsMessageTypeFlagsEXT::VALIDATION
                | vk::DebugUtilsMessageTypeFlagsEXT::PERFORMANCE,
        )
        .pfn_user_callback(Some(debug_callback))
        .user_data(&*errors as *const AtomicU32 as *mut c_void);
    let loader = debug_utils::Instance::new(entry, instance);
    // SAFETY: `errors` is boxed, so its address is stable for the messenger's life.
    let messenger = unsafe { loader.create_debug_utils_messenger(&info, None)? };
    Ok(Debug { loader, messenger, errors })
}

unsafe extern "system" fn debug_callback(
    severity: vk::DebugUtilsMessageSeverityFlagsEXT,
    _types: vk::DebugUtilsMessageTypeFlagsEXT,
    data: *const vk::DebugUtilsMessengerCallbackDataEXT<'_>,
    user: *mut c_void,
) -> vk::Bool32 {
    // SAFETY: the loader passes valid callback data, and `user` is the boxed counter from `create_debug`.
    let message = unsafe {
        let p = (*data).p_message;
        if p.is_null() { "(no message)".into() } else { CStr::from_ptr(p).to_string_lossy() }
    };
    if severity.contains(vk::DebugUtilsMessageSeverityFlagsEXT::ERROR) {
        // SAFETY: see above.
        unsafe { &*(user as *const AtomicU32) }.fetch_add(1, Ordering::Relaxed);
        log::error!("vulkan: {message}");
    } else {
        log::warn!("vulkan: {message}");
    }
    vk::FALSE
}

/// Picks the best GPU that has Vulkan 1.3 with dynamic rendering and
/// synchronization2, and a graphics queue that can present to `surface`.
/// Discrete GPUs win over integrated, virtual and software ones.
fn pick_device(instance: &ash::Instance, surface: Option<&Surface>) -> Result<(vk::PhysicalDevice, u32, String)> {
    // SAFETY: plain queries on a live instance.
    let devices = unsafe { instance.enumerate_physical_devices()? };
    let mut best: Option<(u32, vk::PhysicalDevice, u32, String)> = None;
    for pd in devices {
        // SAFETY: plain queries on a device from this instance.
        let props = unsafe { instance.get_physical_device_properties(pd) };
        let name = props.device_name_as_c_str().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if props.api_version < vk::API_VERSION_1_3 {
            log::info!("skipping {name}: needs Vulkan 1.3");
            continue;
        }
        let mut f13 = vk::PhysicalDeviceVulkan13Features::default();
        let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut f13);
        // SAFETY: as above.
        unsafe { instance.get_physical_device_features2(pd, &mut f2) };
        if f13.dynamic_rendering == vk::FALSE || f13.synchronization2 == vk::FALSE {
            log::info!("skipping {name}: needs dynamic rendering and synchronization2");
            continue;
        }
        // SAFETY: as above.
        let families = unsafe { instance.get_physical_device_queue_family_properties(pd) };
        let family = families.iter().enumerate().position(|(i, f)| {
            f.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                && surface.is_none_or(|s| {
                    // SAFETY: as above.
                    unsafe { s.loader.get_physical_device_surface_support(pd, i as u32, s.handle) }.unwrap_or(false)
                })
        });
        let Some(family) = family else {
            log::info!("skipping {name}: no graphics queue that can present");
            continue;
        };
        let score = match props.device_type {
            vk::PhysicalDeviceType::DISCRETE_GPU => 4,
            vk::PhysicalDeviceType::INTEGRATED_GPU => 3,
            vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
            _ => 1,
        };
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, pd, family as u32, name));
        }
    }
    let (_, pd, family, name) = best.ok_or_else(|| anyhow!("no GPU supports Vulkan 1.3 with dynamic rendering"))?;
    if name.is_empty() {
        bail!("selected GPU reported no name");
    }
    Ok((pd, family, name))
}
