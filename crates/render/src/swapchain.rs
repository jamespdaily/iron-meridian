//! The window's swapchain.

use crate::context::{Context, Surface};
use crate::resources::create_view;
use anyhow::{Result, bail};
use ash::{khr, vk};

pub struct Swapchain {
    pub loader: khr::swapchain::Device,
    pub handle: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub views: Vec<vk::ImageView>,
    /// Signalled when rendering to the image of the same index is finished.
    pub render_finished: Vec<vk::Semaphore>,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
}

impl Swapchain {
    /// `old` is retired and destroyed; pass the previous swapchain when resizing.
    pub fn new(ctx: &Context, size: (u32, u32), vsync: bool, old: Option<Swapchain>) -> Result<Swapchain> {
        let Some(Surface { loader: surface_loader, handle: surface }) = &ctx.surface else {
            bail!("a swapchain needs a window surface");
        };
        // SAFETY: plain queries on live objects.
        let (caps, formats, modes) = unsafe {
            (
                surface_loader.get_physical_device_surface_capabilities(ctx.physical, *surface)?,
                surface_loader.get_physical_device_surface_formats(ctx.physical, *surface)?,
                surface_loader.get_physical_device_surface_present_modes(ctx.physical, *surface)?,
            )
        };
        let format = [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB]
            .into_iter()
            .find_map(|want| formats.iter().find(|f| f.format == want))
            .or(formats.first())
            .copied()
            .ok_or_else(|| anyhow::anyhow!("surface offers no formats"))?;
        let present_mode = if vsync {
            vk::PresentModeKHR::FIFO
        } else {
            [vk::PresentModeKHR::MAILBOX, vk::PresentModeKHR::IMMEDIATE]
                .into_iter()
                .find(|m| modes.contains(m))
                .unwrap_or(vk::PresentModeKHR::FIFO)
        };
        let extent = if caps.current_extent.width != u32::MAX {
            caps.current_extent
        } else {
            vk::Extent2D {
                width: size.0.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: size.1.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            }
        };
        let mut image_count = caps.min_image_count + 1;
        if caps.max_image_count > 0 {
            image_count = image_count.min(caps.max_image_count);
        }

        let loader = old
            .as_ref()
            .map(|o| o.loader.clone())
            .unwrap_or_else(|| khr::swapchain::Device::new(&ctx.instance, &ctx.device));
        let info = vk::SwapchainCreateInfoKHR::default()
            .surface(*surface)
            .min_image_count(image_count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
            .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
            .pre_transform(caps.current_transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
            .present_mode(present_mode)
            .clipped(true)
            .old_swapchain(old.as_ref().map_or(vk::SwapchainKHR::null(), |o| o.handle));
        // SAFETY: valid create info; the old swapchain is idle (the renderer waited).
        let handle = unsafe { loader.create_swapchain(&info, None)? };
        if let Some(old) = old {
            old.destroy(&ctx.device);
        }
        // SAFETY: plain query.
        let images = unsafe { loader.get_swapchain_images(handle)? };
        let views = images
            .iter()
            .map(|&i| create_view(&ctx.device, i, format.format, vk::ImageAspectFlags::COLOR))
            .collect::<Result<Vec<_>>>()?;
        let render_finished = images
            .iter()
            // SAFETY: valid create info.
            .map(|_| unsafe { ctx.device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None) })
            .collect::<Result<Vec<_>, _>>()?;
        log::info!(
            "swapchain {}x{} {:?} {:?}, {} images",
            extent.width,
            extent.height,
            format.format,
            present_mode,
            images.len()
        );
        Ok(Swapchain { loader, handle, images, views, render_finished, format: format.format, extent })
    }

    pub fn destroy(self, device: &ash::Device) {
        // SAFETY: the caller has waited for the device to finish with the swapchain.
        unsafe {
            for s in self.render_finished {
                device.destroy_semaphore(s, None);
            }
            for v in self.views {
                device.destroy_image_view(v, None);
            }
            self.loader.destroy_swapchain(self.handle, None);
        }
    }
}
