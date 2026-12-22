use crate::context::Context;
use crate::effects::{self, Light, MAX_LIGHTS, Mark, Particle};
use crate::figure::{self, Bone, Figure, FigureBatch, FigureInstance, FigureMesh};
use crate::graph::{FrameGraph, ImageId, Plan, Start, Usage};
use crate::grass::{self, Heights, Patch};
use crate::ground::Ground;
use crate::mesh::{DrawList, MeshData, ModelInstance, ModelMesh};
use crate::pipeline::{PUSH_STAGES, Pipelines, Solid};
use crate::resources::{Buffer, Image, ImageInfo, one_time_submit, upload_texture};
use crate::shadow::{self, ATLAS_SIZE, CASCADE_SIZE, CASCADES};
use crate::swapchain::Swapchain;
use crate::targets::{DEPTH_FORMAT, MARKS_FORMAT, Targets};
use crate::timing::{PassTime, Timer};
use crate::ui::Sheets;
use anyhow::{Result, bail};
use ash::vk;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocator, AllocatorCreateDesc};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
use std::sync::{Arc, Mutex, MutexGuard};

const FRAMES_IN_FLIGHT: usize = 2;
/// Texels along each side of the map of marks: an eighth of a metre on a 512 m map.
const MARKS_SIZE: u32 = 4096;
/// Where the scene's shaders find figures' bones.
const BONES: u32 = 7;
const OFFSCREEN_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;

/// Where frames go.
pub enum Target {
    Window {
        display: RawDisplayHandle,
        window: RawWindowHandle,
        size: (u32, u32),
        vsync: bool,
    },
    /// An image of this size that [`Renderer::read_pixels`] can read back.
    Offscreen {
        size: (u32, u32),
    },
}

/// The camera and lighting for one frame.
#[derive(Clone, Copy, Debug)]
pub struct SceneView {
    /// Projection × view, with reverse-Z depth (near = 1, far = 0).
    pub view_proj: Mat4,
    pub camera_position: Vec3,
    /// Points towards the sun.
    pub sun_direction: Vec3,
    /// Fog density per metre.
    pub fog_density: f32,
    /// The nearest and furthest the ground can be from the camera, metres:
    /// where shadows are drawn.
    pub shadow_range: (f32, f32),
    /// Seconds on the clock that moves the clouds.
    pub time: f32,
}

/// What goes over the scene for one frame.
pub struct UiFrame<'a> {
    /// Drawn with the art from [`Renderer::load_ui`]; without any, not at all.
    pub canvas: &'a im_ui::Canvas,
    pub egui: EguiFrame<'a>,
}

/// The debug UI for one frame, as egui produced it.
pub struct EguiFrame<'a> {
    pub primitives: &'a [egui::ClippedPrimitive],
    /// Drained by [`Renderer::render`] as it applies the changes.
    pub textures_delta: &'a mut egui::TexturesDelta,
    pub pixels_per_point: f32,
}

/// What every pass knows about the frame. Matches `Frame` in shaders/lib/frame.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniforms {
    view_proj: Mat4,
    inv_view_proj_relative: Mat4,
    cascades: [Mat4; CASCADES],
    cascade_texel: [f32; CASCADES],
    sun_dir: Vec4,
    camera_pos: Vec4,
    screen: Vec4,
    map: Vec4,
    lights: [Light; MAX_LIGHTS],
}

impl FrameUniforms {
    /// `lights` are at most [`MAX_LIGHTS`].
    fn new(view: &SceneView, extent: vk::Extent2D, ground: &Heights, lights: &[Light]) -> FrameUniforms {
        let mut lit = [Light::zeroed(); MAX_LIGHTS];
        lit[..lights.len()].copy_from_slice(lights);
        let sun = view.sun_direction.normalize();
        let cascades = shadow::fit(view.view_proj, sun, view.shadow_range);
        let (width, height) = (extent.width as f32, extent.height as f32);
        // The view's rows are unit vectors, so this row's length is the projection's vertical scale.
        let focal = view.view_proj.row(1).truncate().length();
        FrameUniforms {
            view_proj: view.view_proj,
            inv_view_proj_relative: (view.view_proj * Mat4::from_translation(view.camera_position)).inverse(),
            cascades: cascades.view_proj,
            cascade_texel: cascades.texel,
            sun_dir: sun.extend(lights.len() as f32),
            camera_pos: view.camera_position.extend(view.fog_density),
            screen: Vec4::new(width, height, focal * height / 2.0, view.time),
            map: Vec4::new(1.0 / ground.size, ground.cells as f32, ground.cells as f32 / ground.size, 0.0),
            lights: lit,
        }
    }
}

struct GpuMesh {
    vertices: Buffer,
    indices: Buffer,
    index_count: u32,
}

/// Every model in one pair of buffers.
struct GpuModels {
    vertices: Buffer,
    indices: Buffer,
    /// Where each model's triangles are.
    ranges: Vec<ModelRange>,
}

#[derive(Clone, Copy)]
struct ModelRange {
    first_index: u32,
    index_count: u32,
    first_vertex: i32,
}

/// A figure's textures, and where each of its versions is in the shared buffers.
struct GpuFigure {
    details: Vec<ModelRange>,
    textures: [Image; 3],
    set: vk::DescriptorSet,
}

/// Every figure, with one pair of buffers between them.
struct GpuFigures {
    vertices: Buffer,
    indices: Buffer,
    all: Vec<GpuFigure>,
    sampler: vk::Sampler,
    pool: vk::DescriptorPool,
}

/// The ground's textures.
struct GpuGround {
    textures: Vec<Image>,
    heights: Buffer,
    set: vk::DescriptorSet,
    sampler: vk::Sampler,
    pool: vk::DescriptorPool,
}

/// One draw: `count` copies of a model, starting at `first` in the instance buffer.
#[derive(Clone, Copy)]
struct Batch {
    model: usize,
    first: u32,
    count: u32,
}

struct Frame {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    in_flight: vk::Fence,
    image_available: vk::Semaphore,
    instances: Buffer,
    figures: Buffer,
    bones: Buffer,
    particles: Buffer,
    marks: Buffer,
    ui_vertices: Buffer,
    ui_indices: Buffer,
    uniforms: Buffer,
    sets: Sets,
    timer: Timer,
    /// egui textures to free once this frame's previous submission has finished.
    textures_to_free: Vec<egui::TextureId>,
}

/// One frame in flight's descriptor sets. Rewritten when the targets are rebuilt.
#[derive(Default)]
struct Sets {
    scene: vk::DescriptorSet,
    ao: vk::DescriptorSet,
    ao_blur: vk::DescriptorSet,
    /// Reads the lit scene, for the first step down.
    bloom_source: vk::DescriptorSet,
    /// Reads each bloom level.
    bloom: Vec<vk::DescriptorSet>,
    tonemap: vk::DescriptorSet,
    /// Null until there is art.
    ui: vk::DescriptorSet,
}

/// How much there is to draw besides models.
#[derive(Clone, Copy, Default)]
struct Counts {
    particles: u32,
    marks: u32,
}

/// The passes of a frame, in the order the graph runs them.
#[derive(Clone, Copy)]
enum Pass {
    /// Stamps new marks into the ground's map of them.
    Marks,
    Shadows,
    Depth,
    Occlusion,
    OcclusionBlur,
    Scene,
    /// Smoke and fire over the scene.
    Effects,
    /// Fills this bloom level from the one above it.
    BloomDown(usize),
    /// Adds the level below onto this one.
    BloomUp(usize),
    Tonemap,
    Ui,
}

enum Output {
    Swapchain { swapchain: Swapchain, size: (u32, u32), vsync: bool, stale: bool },
    Offscreen { image: Image, extent: vk::Extent2D },
}

pub struct Renderer {
    // `Drop` tears everything down by hand, egui first and the allocator
    // last, before `ctx` destroys the device.
    egui: Option<egui_ash_renderer::Renderer<egui_ash_renderer::allocator::GpuAllocator>>,
    /// Command pool egui uses for texture uploads.
    upload_pool: vk::CommandPool,
    allocator: Option<Arc<Mutex<Allocator>>>,
    output: Option<Output>,
    targets: Option<Targets>,
    shadow_atlas: Option<Image>,
    /// Marks on the ground, kept from frame to frame.
    ground_marks: Option<Image>,
    /// Whether `ground_marks` has been wiped clean for its first use.
    marks_ready: bool,
    heights: Heights,
    /// Where grass stands this frame.
    grass: Vec<Patch>,
    pipelines: Pipelines,
    descriptors: vk::DescriptorPool,
    linear_clamp: vk::Sampler,
    shadow_sampler: vk::Sampler,
    ui_sheets: Option<Sheets>,
    gpu_times: Vec<PassTime>,
    terrain: Option<GpuMesh>,
    ground: Option<GpuGround>,
    models: Option<GpuModels>,
    figures: Option<GpuFigures>,
    /// This frame's draws; empty models are left out.
    batches: Vec<Batch>,
    figure_batches: Vec<FigureBatch>,
    counts: Counts,
    frames: Vec<Frame>,
    frame_index: usize,
    ctx: Context,
}

impl Renderer {
    /// `terrain` is the map, a square grid from [`crate::mesh::heightfield`], and `beyond` the
    /// ground round it, where no grass stands. [`DrawList`]s refer to `models` and `figures` by their places in the slices.
    pub fn new(
        target: Target,
        terrain: &MeshData,
        beyond: &MeshData,
        ground: &Ground,
        models: &[ModelMesh],
        figures: &[Figure],
    ) -> Result<Renderer> {
        let window = match &target {
            Target::Window { display, window, .. } => Some((*display, *window)),
            Target::Offscreen { .. } => None,
        };
        let ctx = Context::new(window)?;
        let device = &ctx.device;
        let allocator = Arc::new(Mutex::new(Allocator::new(&AllocatorCreateDesc {
            instance: ctx.instance.clone(),
            device: device.clone(),
            physical_device: ctx.physical,
            debug_settings: Default::default(),
            buffer_device_address: false,
            allocation_sizes: Default::default(),
        })?));
        let mut guard = allocator.lock().expect("allocator lock");
        let allocator_ref: &mut Allocator = &mut guard;

        let output = match target {
            Target::Window { size, vsync, .. } => {
                Output::Swapchain { swapchain: Swapchain::new(&ctx, size, vsync, None)?, size, vsync, stale: false }
            }
            Target::Offscreen { size } => {
                let extent = vk::Extent2D { width: size.0, height: size.1 };
                let image = Image::new(
                    device,
                    allocator_ref,
                    &ImageInfo {
                        name: "offscreen colour",
                        format: OFFSCREEN_FORMAT,
                        extent,
                        usage: vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                        samples: vk::SampleCountFlags::TYPE_1,
                        levels: 1,
                    },
                )?;
                Output::Offscreen { image, extent }
            }
        };
        let (color_format, extent) = match &output {
            Output::Swapchain { swapchain, .. } => (swapchain.format, swapchain.extent),
            Output::Offscreen { extent, .. } => (OFFSCREEN_FORMAT, *extent),
        };
        let targets = Targets::new(device, allocator_ref, extent)?;
        let shadow_atlas = Image::new(
            device,
            allocator_ref,
            &ImageInfo {
                name: "shadow atlas",
                format: DEPTH_FORMAT,
                extent: vk::Extent2D { width: ATLAS_SIZE, height: ATLAS_SIZE },
                usage: vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                samples: vk::SampleCountFlags::TYPE_1,
                levels: 1,
            },
        )?;
        let ground_marks = Image::new(
            device,
            allocator_ref,
            &ImageInfo {
                name: "ground marks",
                format: MARKS_FORMAT,
                extent: vk::Extent2D { width: MARKS_SIZE, height: MARKS_SIZE },
                usage: vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                samples: vk::SampleCountFlags::TYPE_1,
                levels: 1,
            },
        )?;
        let heights = Heights::of(terrain);
        let pipelines = Pipelines::new(device, color_format)?;
        let sampler = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE);
        // Reverse-Z: lit where the surface is at least as near the sun as the map says.
        let comparison = sampler.compare_enable(true).compare_op(vk::CompareOp::GREATER_OR_EQUAL);
        // SAFETY: valid create infos on a live device.
        let (linear_clamp, shadow_sampler) =
            unsafe { (device.create_sampler(&sampler, None)?, device.create_sampler(&comparison, None)?) };
        let descriptors = descriptor_pool(device)?;
        let mut land = terrain.clone();
        land.append(beyond);
        let terrain_mesh = upload_mesh(&ctx, allocator_ref, "terrain", &land)?;
        let ground = upload_ground(&ctx, allocator_ref, pipelines.ground.set, ground, &heights)?;
        let models = upload_models(&ctx, allocator_ref, models)?;
        let figures = upload_figures(&ctx, allocator_ref, pipelines.figure.set, figures)?;

        let mut frames = Vec::with_capacity(FRAMES_IN_FLIGHT);
        for i in 0..FRAMES_IN_FLIGHT {
            // SAFETY: valid create infos on a live device.
            let (pool, cmd, in_flight, image_available) = unsafe {
                let pool = device.create_command_pool(
                    &vk::CommandPoolCreateInfo::default().queue_family_index(ctx.queue_family),
                    None,
                )?;
                let cmd = device.allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1),
                )?[0];
                let fence =
                    device.create_fence(&vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED), None)?;
                let sem = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None)?;
                (pool, cmd, fence, sem)
            };
            let instances = instance_buffer::<ModelInstance>(device, allocator_ref, "models", 1024)?;
            let figures = instance_buffer::<FigureInstance>(device, allocator_ref, "figures", 256)?;
            let bones = instance_buffer::<Bone>(device, allocator_ref, "bones", 1 << 13)?;
            let particles = instance_buffer::<Particle>(device, allocator_ref, "particles", 1024)?;
            let marks = instance_buffer::<Mark>(device, allocator_ref, "marks", 64)?;
            let ui_vertices = instance_buffer::<im_ui::Vertex>(device, allocator_ref, "ui vertices", 1 << 14)?;
            let ui_indices = instance_buffer::<u32>(device, allocator_ref, "ui indices", 1 << 16)?;
            let uniforms = Buffer::new(
                device,
                allocator_ref,
                &format!("frame uniforms (frame {i})"),
                size_of::<FrameUniforms>() as u64,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
                MemoryLocation::CpuToGpu,
            )?;
            frames.push(Frame {
                pool,
                cmd,
                in_flight,
                image_available,
                instances,
                figures,
                bones,
                particles,
                marks,
                ui_vertices,
                ui_indices,
                uniforms,
                sets: Sets::default(),
                timer: Timer::new(device, ctx.timestamp_period.is_some())?,
                textures_to_free: Vec::new(),
            });
        }
        drop(guard);

        let egui = egui_ash_renderer::Renderer::with_gpu_allocator(
            allocator.clone(),
            device.clone(),
            egui_ash_renderer::RenderMode::DynamicRendering(egui_ash_renderer::DynamicRendering {
                color_attachment_format: color_format,
                depth_attachment_format: None,
                stencil_attachment_format: None,
            }),
            egui_ash_renderer::Options {
                in_flight_frames: FRAMES_IN_FLIGHT,
                enable_depth_test: false,
                enable_depth_write: false,
                srgb_framebuffer: is_srgb(color_format),
            },
        )?;
        // SAFETY: valid create info on a live device.
        let upload_pool = unsafe {
            device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(ctx.queue_family)
                    .flags(vk::CommandPoolCreateFlags::TRANSIENT | vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )?
        };

        let mut renderer = Renderer {
            egui: Some(egui),
            upload_pool,
            allocator: Some(allocator),
            output: Some(output),
            targets: Some(targets),
            shadow_atlas: Some(shadow_atlas),
            ground_marks: Some(ground_marks),
            marks_ready: false,
            heights,
            grass: Vec::new(),
            pipelines,
            descriptors,
            linear_clamp,
            shadow_sampler,
            ui_sheets: None,
            gpu_times: Vec::new(),
            terrain: Some(terrain_mesh),
            ground: Some(ground),
            models: Some(models),
            figures: Some(figures),
            batches: Vec::new(),
            figure_batches: Vec::new(),
            counts: Counts::default(),
            frames,
            frame_index: 0,
            ctx,
        };
        renderer.write_sets()?;
        Ok(renderer)
    }

    /// Points every descriptor set at the current targets. Nothing may be using the old ones.
    fn write_sets(&mut self) -> Result<()> {
        let device = &self.ctx.device;
        let targets = self.targets.as_ref().expect("targets exist");
        let atlas = self.shadow_atlas.as_ref().expect("shadow atlas exists").view;
        let marks = self.ground_marks.as_ref().expect("ground marks exist").view;
        let (scene, screen) = (self.pipelines.scene.set, self.pipelines.screen.set);
        // SAFETY: the caller guarantees the sets are idle; the pool holds enough for every frame.
        unsafe { device.reset_descriptor_pool(self.descriptors, vk::DescriptorPoolResetFlags::empty())? };
        for frame in &mut self.frames {
            let set = |layout, bindings: &[Binding]| {
                let all = [&[Binding::Uniforms(frame.uniforms.handle)], bindings].concat();
                write_set(device, self.descriptors, layout, &all)
            };
            // Passes that read one image have it in both slots.
            let screen_set = |a: vk::ImageView, b: vk::ImageView| {
                set(screen, &[Binding::Image(a), Binding::Image(b), Binding::Sampler(self.linear_clamp)])
            };
            let (depth, light) = (targets.depth.view, targets.color.view);
            let raw = targets.occlusion_raw.view;
            frame.sets = Sets {
                scene: set(
                    scene,
                    &[
                        Binding::Image(atlas),
                        Binding::Sampler(self.shadow_sampler),
                        Binding::Image(targets.occlusion.view),
                        Binding::Image(marks),
                        Binding::Sampler(self.linear_clamp),
                        Binding::Image(depth),
                        Binding::Storage(frame.bones.handle),
                    ],
                )?,
                ao: screen_set(depth, depth)?,
                ao_blur: screen_set(raw, depth)?,
                bloom_source: screen_set(light, light)?,
                bloom: targets.bloom.iter().map(|b| screen_set(b.view, b.view)).collect::<Result<_>>()?,
                tonemap: screen_set(light, targets.bloom[0].view)?,
                ui: match &self.ui_sheets {
                    Some(s) => set(screen, &s.bindings())?,
                    None => vk::DescriptorSet::null(),
                },
            };
        }
        Ok(())
    }

    /// Gives the UI its pictures and letters, in place of any it had.
    pub fn load_ui(&mut self, art: &im_ui::Art) -> Result<()> {
        // SAFETY: plain wait.
        unsafe { self.ctx.device.device_wait_idle()? };
        let sheets = Sheets::new(&self.ctx, &mut self.allocator(), art)?;
        if let Some(old) = self.ui_sheets.replace(sheets) {
            old.destroy(&self.ctx.device, &mut self.allocator());
        }
        self.write_sets()
    }

    /// Wipes scorches and tracks off the ground, for a new match.
    pub fn clear_marks(&mut self) {
        self.marks_ready = false;
    }

    /// What the GPU spent on each pass of a recent frame; empty if it can't say.
    pub fn gpu_times(&self) -> &[PassTime] {
        &self.gpu_times
    }

    pub fn gpu_name(&self) -> &str {
        &self.ctx.device_name
    }

    /// Vulkan validation errors so far; always 0 when validation is off.
    pub fn validation_errors(&self) -> u32 {
        self.ctx.validation_errors()
    }

    pub fn validation_enabled(&self) -> bool {
        self.ctx.validation_enabled()
    }

    pub fn extent(&self) -> (u32, u32) {
        match self.output.as_ref().expect("output exists until drop") {
            Output::Swapchain { swapchain, .. } => (swapchain.extent.width, swapchain.extent.height),
            Output::Offscreen { extent, .. } => (extent.width, extent.height),
        }
    }

    /// Tells the renderer the window changed size; the swapchain is rebuilt before the next frame.
    pub fn resize(&mut self, width: u32, height: u32) {
        if let Some(Output::Swapchain { size, stale, .. }) = &mut self.output {
            *size = (width, height);
            *stale = true;
        }
    }

    /// Draws one frame. In a window it returns once the frame is queued for
    /// presentation; offscreen, once the GPU has finished it.
    pub fn render(&mut self, view: &SceneView, scene: &mut DrawList, ui: Option<UiFrame>) -> Result<()> {
        profiling::scope!("render");
        if self.rebuild_swapchain_if_stale()? {
            return Ok(());
        }
        let device = self.ctx.device.clone();
        let frame_index = self.frame_index;
        let fence = self.frames[frame_index].in_flight;
        {
            profiling::scope!("wait for frame in flight");
            // SAFETY: the fence belongs to this device.
            unsafe { device.wait_for_fences(&[fence], true, u64::MAX)? };
        }
        if let Some(period) = self.ctx.timestamp_period {
            self.gpu_times = self.frames[frame_index].timer.read(&device, period)?;
        }
        // That frame is finished, so the textures it was last to use can go.
        let to_free = std::mem::take(&mut self.frames[frame_index].textures_to_free);
        if !to_free.is_empty() {
            let egui = self.egui.as_mut().expect("egui exists");
            for id in to_free {
                egui.free_texture(id)?;
            }
        }
        let mut ui = ui;
        if let Some(ui) = &mut ui {
            profiling::scope!("upload ui textures");
            let egui = self.egui.as_mut().expect("egui exists");
            // egui 0.36 can send several deltas per texture; they apply in order.
            for (id, deltas) in ui.egui.textures_delta.set.drain() {
                for delta in &deltas {
                    egui.set_texture(self.ctx.queue, self.upload_pool, id, delta)?;
                }
            }
        }

        // Pick the image to draw into.
        let (image, view_handle, extent, image_index) = match self.output.as_mut().expect("output exists") {
            Output::Swapchain { swapchain, stale, .. } => {
                // SAFETY: the semaphore is unsignalled: its last wait completed before the fence above.
                let acquired = unsafe {
                    swapchain.loader.acquire_next_image(
                        swapchain.handle,
                        u64::MAX,
                        self.frames[frame_index].image_available,
                        vk::Fence::null(),
                    )
                };
                match acquired {
                    Ok((i, suboptimal)) => {
                        *stale |= suboptimal;
                        (swapchain.images[i as usize], swapchain.views[i as usize], swapchain.extent, Some(i))
                    }
                    Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                        *stale = true;
                        return Ok(());
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            Output::Offscreen { image, extent } => (image.handle, image.view, *extent, None),
        };
        // SAFETY: the frame's previous submission has completed (fence above).
        unsafe { device.reset_fences(&[fence])? };

        self.grass = grass::patches(view.view_proj, view.camera_position, &self.heights);
        effects::brightest(&mut scene.lights);
        effects::sort_back_to_front(&mut scene.particles, view.camera_position);
        self.reserve(frame_index, scene, ui.as_ref().map(|ui| ui.canvas))?;
        if let Some(ui) = &ui {
            self.frames[frame_index].ui_vertices.write(&ui.canvas.vertices);
            self.frames[frame_index].ui_indices.write(&ui.canvas.indices);
        }
        self.frames[frame_index].particles.write(&scene.particles);
        self.frames[frame_index].marks.write(&scene.marks);
        self.counts = Counts { particles: scene.particles.len() as u32, marks: scene.marks.len() as u32 };
        scene.marks.clear();
        self.batches.clear();
        let mut first = 0;
        for (model, copies) in scene.by_model().iter().enumerate().filter(|(_, c)| !c.is_empty()) {
            self.frames[frame_index].instances.write_at(first, copies);
            self.batches.push(Batch { model, first: first as u32, count: copies.len() as u32 });
            first += copies.len();
        }

        self.write_figures(frame_index, scene, view, extent);

        self.frames[frame_index].uniforms.write(&[FrameUniforms::new(view, extent, &self.heights, &scene.lights)]);
        let output = OutputImage { image, view: view_handle, extent, present: image_index.is_some() };
        self.record(frame_index, &output, ui.as_ref())?;
        self.marks_ready = true;
        if let Some(ui) = &mut ui {
            self.frames[frame_index].textures_to_free.extend(ui.egui.textures_delta.free.drain());
        }

        let frame = &self.frames[frame_index];
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(frame.cmd)];
        match (image_index, self.output.as_mut().expect("output exists")) {
            (Some(i), Output::Swapchain { swapchain, stale, .. }) => {
                let waits = [vk::SemaphoreSubmitInfo::default()
                    .semaphore(frame.image_available)
                    .stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)];
                let signals = [vk::SemaphoreSubmitInfo::default()
                    .semaphore(swapchain.render_finished[i as usize])
                    .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS)];
                let submit = vk::SubmitInfo2::default()
                    .wait_semaphore_infos(&waits)
                    .command_buffer_infos(&cmds)
                    .signal_semaphore_infos(&signals);
                // SAFETY: the command buffer is fully recorded and every handle is live.
                unsafe { device.queue_submit2(self.ctx.queue, &[submit], frame.in_flight)? };
                let wait = [swapchain.render_finished[i as usize]];
                let swapchains = [swapchain.handle];
                let indices = [i];
                let info = vk::PresentInfoKHR::default()
                    .wait_semaphores(&wait)
                    .swapchains(&swapchains)
                    .image_indices(&indices);
                // SAFETY: as above.
                match unsafe { swapchain.loader.queue_present(self.ctx.queue, &info) } {
                    Ok(suboptimal) => *stale |= suboptimal,
                    Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => *stale = true,
                    Err(e) => return Err(e.into()),
                }
            }
            _ => {
                let submit = vk::SubmitInfo2::default().command_buffer_infos(&cmds);
                // SAFETY: as above.
                unsafe {
                    device.queue_submit2(self.ctx.queue, &[submit], frame.in_flight)?;
                    device.wait_for_fences(&[frame.in_flight], true, u64::MAX)?;
                }
            }
        }
        self.frame_index = (self.frame_index + 1) % FRAMES_IN_FLIGHT;
        Ok(())
    }

    /// Fills in this frame's figures and their bones.
    fn write_figures(&mut self, frame_index: usize, scene: &DrawList, view: &SceneView, extent: vk::Extent2D) {
        let figures = self.figures.as_ref().expect("figures exist");
        let details: Vec<usize> = figures.all.iter().map(|f| f.details.len()).collect();
        let focal = view.view_proj.row(1).truncate().length() * extent.height as f32 / 2.0;
        let pixels = |p: Vec3| focal / p.distance(view.camera_position).max(0.01);
        let (instances, batches) = figure::batches(&scene.figures, &details, pixels);
        self.frames[frame_index].figures.write(&instances);
        self.frames[frame_index].bones.write(&scene.figures.bones);
        self.figure_batches = batches;
    }

    /// Declares the frame's passes to a graph, in order.
    fn plan(&self, output: &OutputImage, has_ui: bool) -> (Plan, Vec<Pass>) {
        use Usage::{ColorAttachment, DepthAttachment, DepthResolve, Sampled, SampledByVertex};
        let targets = self.targets.as_ref().expect("targets exist");
        let mut graph = FrameGraph::new();
        // One set of images serves both frames in flight; the graph orders their use.
        let mut target =
            |name, image: &Image, last| graph.import(name, image.handle, image.aspect, Start::Discard { last }, None);
        let atlas = target("shadow atlas", self.shadow_atlas.as_ref().expect("shadow atlas exists"), SampledByVertex);
        let depth_msaa = target("depth (4 samples)", &targets.depth_msaa, DepthAttachment);
        let depth = target("depth", &targets.depth, Sampled);
        let raw = target("occlusion (raw)", &targets.occlusion_raw, Sampled);
        let occlusion = target("occlusion", &targets.occlusion, Sampled);
        let light_msaa = target("light (4 samples)", &targets.color_msaa, ColorAttachment);
        let light = target("light", &targets.color, Sampled);
        let bloom: Vec<_> = targets.bloom.iter().map(|b| target("bloom", b, Sampled)).collect();
        let marks = self.ground_marks.as_ref().expect("ground marks exist");
        let start = if self.marks_ready { Start::Keep { last: Sampled } } else { Start::Discard { last: Sampled } };
        let marks = graph.import("ground marks", marks.handle, marks.aspect, start, None);
        let finish = if output.present { Usage::Present } else { Usage::TransferSrc };
        let color = graph.import(
            "colour",
            output.image,
            vk::ImageAspectFlags::COLOR,
            Start::Discard { last: finish },
            Some(finish),
        );

        let mut passes = Vec::new();
        let mut pass = |kind, name, uses: &[(ImageId, Usage)]| {
            graph.pass(name, uses);
            passes.push(kind);
        };
        if self.counts.marks > 0 || !self.marks_ready {
            pass(Pass::Marks, "marks", &[(marks, ColorAttachment)]);
        }
        pass(Pass::Shadows, "shadows", &[(atlas, DepthAttachment)]);
        pass(Pass::Depth, "depth", &[(depth_msaa, DepthResolve), (depth, DepthResolve)]);
        pass(Pass::Occlusion, "occlusion", &[(depth, Sampled), (raw, ColorAttachment)]);
        pass(Pass::OcclusionBlur, "occlusion", &[(raw, Sampled), (depth, Sampled), (occlusion, ColorAttachment)]);
        pass(
            Pass::Scene,
            "scene",
            &[
                (atlas, Sampled),
                (occlusion, Sampled),
                (marks, Sampled),
                (depth_msaa, DepthAttachment),
                (light_msaa, ColorAttachment),
                (light, ColorAttachment),
            ],
        );
        if self.counts.particles > 0 {
            pass(Pass::Effects, "effects", &[(atlas, SampledByVertex), (depth, Sampled), (light, ColorAttachment)]);
        }
        for level in 0..bloom.len() {
            let source = if level == 0 { light } else { bloom[level - 1] };
            pass(Pass::BloomDown(level), "bloom", &[(source, Sampled), (bloom[level], ColorAttachment)]);
        }
        for level in (0..bloom.len() - 1).rev() {
            pass(Pass::BloomUp(level), "bloom", &[(bloom[level + 1], Sampled), (bloom[level], ColorAttachment)]);
        }
        pass(Pass::Tonemap, "tone map", &[(light, Sampled), (bloom[0], Sampled), (color, ColorAttachment)]);
        if has_ui {
            pass(Pass::Ui, "ui", &[(color, ColorAttachment)]);
        }
        (graph.plan(), passes)
    }

    fn record(&mut self, frame_index: usize, output: &OutputImage, ui: Option<&UiFrame>) -> Result<()> {
        profiling::scope!("record");
        let device = self.ctx.device.clone();
        let device = &device;
        let (plan, passes) = self.plan(output, ui.is_some());
        let (cmd, pool) = (self.frames[frame_index].cmd, self.frames[frame_index].pool);
        // SAFETY: the pool's previous submission finished (fence waited in `render`).
        unsafe {
            device.reset_command_pool(pool, vk::CommandPoolResetFlags::empty())?;
            device.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
        }
        self.frames[frame_index].timer.reset(device, cmd);
        for (i, &pass) in passes.iter().enumerate() {
            self.frames[frame_index].timer.begin(device, cmd, plan.pass_name(i));
            plan.record_before(device, cmd, i);
            match (pass, ui) {
                (Pass::Ui, Some(ui)) => {
                    let color = [attachment(output.view, vk::AttachmentLoadOp::LOAD)];
                    begin_rendering(device, cmd, output.extent, &color, None);
                    if self.ui_sheets.is_some() {
                        self.draw_ui(&self.frames[frame_index], ui.canvas, output.extent);
                    }
                    let egui = self.egui.as_mut().expect("egui exists");
                    egui.cmd_draw(cmd, output.extent, ui.egui.pixels_per_point, ui.egui.primitives)?;
                    // SAFETY: matches the begin above.
                    unsafe { device.cmd_end_rendering(cmd) };
                }
                _ => self.record_pass(&self.frames[frame_index], pass, output),
            }
            self.frames[frame_index].timer.end(device, cmd);
        }
        plan.record_before(device, cmd, plan.pass_count());
        // SAFETY: recording is complete.
        unsafe { device.end_command_buffer(cmd)? };
        Ok(())
    }

    fn record_pass(&self, frame: &Frame, pass: Pass, output: &OutputImage) {
        use vk::AttachmentLoadOp as Load;
        let device = &self.ctx.device;
        let cmd = frame.cmd;
        let targets = self.targets.as_ref().expect("targets exist");
        let pipelines = &self.pipelines;
        let sets = &frame.sets;
        let screen_pass = |pipeline, set, target: vk::ImageView, extent, load, params| {
            begin_rendering(device, cmd, extent, &[attachment(target, load)], None);
            self.draw_screen(cmd, pipeline, set, params);
            // SAFETY: matches the begin above.
            unsafe { device.cmd_end_rendering(cmd) };
        };
        // SAFETY: the command buffer is recording, and every handle recorded here is live until its fence signals.
        unsafe {
            match pass {
                Pass::Marks => {
                    let target = self.ground_marks.as_ref().expect("ground marks exist");
                    let load = if self.marks_ready { Load::LOAD } else { Load::CLEAR };
                    begin_rendering(device, cmd, target.extent, &[attachment(target.view, load)], None);
                    self.draw_quads(cmd, frame, pipelines.marks, &frame.marks, self.counts.marks);
                    device.cmd_end_rendering(cmd);
                }
                Pass::Effects => {
                    begin_rendering(device, cmd, output.extent, &[attachment(targets.color.view, Load::LOAD)], None);
                    self.draw_quads(cmd, frame, pipelines.particles, &frame.particles, self.counts.particles);
                    device.cmd_end_rendering(cmd);
                }
                Pass::Shadows => {
                    let atlas = self.shadow_atlas.as_ref().expect("shadow atlas exists");
                    let depth =
                        attachment(atlas.view, Load::CLEAR).image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL);
                    begin_rendering(device, cmd, atlas.extent, &[], Some(&depth));
                    self.bind(cmd, pipelines.scene.layout, sets.scene);
                    for cascade in 0..CASCADES as u32 {
                        let tile = vk::Offset2D {
                            x: ((cascade & 1) * CASCADE_SIZE) as i32,
                            y: ((cascade >> 1) * CASCADE_SIZE) as i32,
                        };
                        let size = vk::Extent2D { width: CASCADE_SIZE, height: CASCADE_SIZE };
                        set_area(device, cmd, vk::Rect2D { offset: tile, extent: size });
                        self.push(cmd, pipelines.scene.layout, [cascade, 0, 0, 0]);
                        self.draw_solids(cmd, frame, |s| s.shadow);
                    }
                    device.cmd_end_rendering(cmd);
                }
                Pass::Depth => {
                    let depth = attachment(targets.depth_msaa.view, Load::CLEAR)
                        .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                        // Averaging depths would invent surfaces that aren't there.
                        .resolve_mode(vk::ResolveModeFlags::SAMPLE_ZERO)
                        .resolve_image_view(targets.depth.view)
                        .resolve_image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL);
                    begin_rendering(device, cmd, output.extent, &[], Some(&depth));
                    self.bind(cmd, pipelines.scene.layout, sets.scene);
                    self.draw_solids(cmd, frame, |s| s.depth);
                    self.draw_grass(cmd, pipelines.grass.depth);
                    device.cmd_end_rendering(cmd);
                }
                Pass::Scene => {
                    // The sky covers whatever solids don't, so there is nothing to clear.
                    let color = attachment(targets.color_msaa.view, Load::DONT_CARE)
                        .store_op(vk::AttachmentStoreOp::DONT_CARE)
                        .resolve_mode(vk::ResolveModeFlags::AVERAGE)
                        .resolve_image_view(targets.color.view)
                        .resolve_image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
                    let depth = attachment(targets.depth_msaa.view, Load::LOAD)
                        .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                        .store_op(vk::AttachmentStoreOp::DONT_CARE);
                    begin_rendering(device, cmd, output.extent, &[color], Some(&depth));
                    self.bind(cmd, pipelines.scene.layout, sets.scene);
                    self.draw_solids(cmd, frame, |s| s.color);
                    self.draw_grass(cmd, pipelines.grass.color);
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipelines.sky);
                    device.cmd_draw(cmd, 3, 1, 0, 0);
                    device.cmd_end_rendering(cmd);
                }
                Pass::Occlusion => {
                    let target = &targets.occlusion_raw;
                    screen_pass(pipelines.ao, sets.ao, target.view, target.extent, Load::DONT_CARE, [0.0; 4]);
                }
                Pass::OcclusionBlur => {
                    let target = &targets.occlusion;
                    screen_pass(pipelines.ao_blur, sets.ao_blur, target.view, target.extent, Load::DONT_CARE, [0.0; 4]);
                }
                Pass::BloomDown(level) => {
                    let target = &targets.bloom[level];
                    let source = if level == 0 { sets.bloom_source } else { sets.bloom[level - 1] };
                    // Only the first step needs to tame single hot pixels.
                    let params = [if level == 0 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0];
                    screen_pass(pipelines.bloom_down, source, target.view, target.extent, Load::DONT_CARE, params);
                }
                Pass::BloomUp(level) => {
                    let target = &targets.bloom[level];
                    let source = sets.bloom[level + 1];
                    screen_pass(pipelines.bloom_up, source, target.view, target.extent, Load::LOAD, [0.0; 4]);
                }
                Pass::Tonemap => {
                    let params = [targets.bloom.len() as f32, 0.0, 0.0, 0.0];
                    let (view, extent) = (output.view, output.extent);
                    screen_pass(pipelines.tonemap, sets.tonemap, view, extent, Load::DONT_CARE, params);
                }
                Pass::Ui => unreachable!("`record` draws the UI itself"),
            }
        }
    }

    /// Draws the standing grass.
    fn draw_grass(&self, cmd: vk::CommandBuffer, pipeline: vk::Pipeline) {
        let device = &self.ctx.device;
        let (point, layout) = (vk::PipelineBindPoint::GRAPHICS, self.pipelines.ground.layout);
        let ground = self.ground.as_ref().expect("the ground exists").set;
        // SAFETY: called inside a pass with matching attachments; the set is live.
        unsafe {
            device.cmd_bind_pipeline(cmd, point, pipeline);
            device.cmd_bind_descriptor_sets(cmd, point, layout, 1, &[ground], &[]);
            for patch in &self.grass {
                self.push(cmd, layout, [patch.corner.x, patch.corner.y, 0.0, 0.0]);
                device.cmd_draw(cmd, grass::TUFT_VERTICES, patch.tufts, 0, 0);
            }
        }
    }

    /// Draws the terrain and the models with whichever pipeline `which` picks.
    fn draw_solids(&self, cmd: vk::CommandBuffer, frame: &Frame, which: impl Fn(&Solid) -> vk::Pipeline) {
        let device = &self.ctx.device;
        let terrain = self.terrain.as_ref().expect("terrain exists");
        let models = self.models.as_ref().expect("models exist");
        // SAFETY: called inside a pass with matching attachments, with live buffers.
        unsafe {
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, which(&self.pipelines.terrain));
            let (point, layout) = (vk::PipelineBindPoint::GRAPHICS, self.pipelines.ground.layout);
            let ground = self.ground.as_ref().expect("the ground exists").set;
            device.cmd_bind_descriptor_sets(cmd, point, layout, 1, &[ground], &[]);
            device.cmd_bind_vertex_buffers(cmd, 0, &[terrain.vertices.handle], &[0]);
            device.cmd_bind_index_buffer(cmd, terrain.indices.handle, 0, vk::IndexType::UINT32);
            device.cmd_draw_indexed(cmd, terrain.index_count, 1, 0, 0, 0);
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, which(&self.pipelines.models));
            device.cmd_bind_vertex_buffers(cmd, 0, &[models.vertices.handle, frame.instances.handle], &[0, 0]);
            device.cmd_bind_index_buffer(cmd, models.indices.handle, 0, vk::IndexType::UINT32);
            for b in &self.batches {
                let r = models.ranges[b.model];
                device.cmd_draw_indexed(cmd, r.index_count, b.count, r.first_index, r.first_vertex, b.first);
            }
            let figures = self.figures.as_ref().expect("figures exist");
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, which(&self.pipelines.figures));
            device.cmd_bind_vertex_buffers(cmd, 0, &[figures.vertices.handle, frame.figures.handle], &[0, 0]);
            device.cmd_bind_index_buffer(cmd, figures.indices.handle, 0, vk::IndexType::UINT32);
            for b in &self.figure_batches {
                let f = &figures.all[b.figure];
                let (r, layout) = (f.details[b.detail], self.pipelines.figure.layout);
                device.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, layout, 1, &[f.set], &[]);
                device.cmd_draw_indexed(cmd, r.index_count, b.count, r.first_index, r.first_vertex, b.first);
            }
        }
    }

    /// Draws `count` quads, one per instance in `instances`.
    fn draw_quads(
        &self,
        cmd: vk::CommandBuffer,
        frame: &Frame,
        pipeline: vk::Pipeline,
        instances: &Buffer,
        count: u32,
    ) {
        self.bind(cmd, self.pipelines.scene.layout, frame.sets.scene);
        // SAFETY: called inside a pass with matching attachments, with a live buffer of at least `count` instances.
        unsafe {
            self.ctx.device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            self.ctx.device.cmd_bind_vertex_buffers(cmd, 0, &[instances.handle], &[0]);
            self.ctx.device.cmd_draw(cmd, 6, count, 0, 0);
        }
    }

    fn draw_ui(&self, frame: &Frame, canvas: &im_ui::Canvas, extent: vk::Extent2D) {
        let (device, cmd) = (&self.ctx.device, frame.cmd);
        self.bind(cmd, self.pipelines.screen.layout, frame.sets.ui);
        // SAFETY: called inside a pass with matching attachments, with live
        // buffers that hold all of `canvas`.
        unsafe {
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipelines.ui);
            device.cmd_bind_vertex_buffers(cmd, 0, &[frame.ui_vertices.handle], &[0]);
            device.cmd_bind_index_buffer(cmd, frame.ui_indices.handle, 0, vk::IndexType::UINT32);
            for batch in &canvas.batches {
                let limit = [extent.width, extent.height, extent.width, extent.height];
                let edge = |i: usize| (batch.clip[i].round().max(0.0) as u32).min(limit[i]);
                let (left, top, right, bottom) = (edge(0), edge(1), edge(2), edge(3));
                if right <= left || bottom <= top {
                    continue;
                }
                let scissor = vk::Rect2D {
                    offset: vk::Offset2D { x: left as i32, y: top as i32 },
                    extent: vk::Extent2D { width: right - left, height: bottom - top },
                };
                device.cmd_set_scissor(cmd, 0, &[scissor]);
                device.cmd_draw_indexed(cmd, batch.indices.len() as u32, 1, batch.indices.start, 0, 0);
            }
        }
        set_area(device, cmd, vk::Rect2D { offset: vk::Offset2D::default(), extent });
    }

    fn draw_screen(&self, cmd: vk::CommandBuffer, pipeline: vk::Pipeline, set: vk::DescriptorSet, params: [f32; 4]) {
        let layout = self.pipelines.screen.layout;
        self.bind(cmd, layout, set);
        self.push(cmd, layout, params);
        // SAFETY: called inside a pass with matching attachments.
        unsafe {
            self.ctx.device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
            self.ctx.device.cmd_draw(cmd, 3, 1, 0, 0);
        }
    }

    fn bind(&self, cmd: vk::CommandBuffer, layout: vk::PipelineLayout, set: vk::DescriptorSet) {
        // SAFETY: the set was allocated with this layout's set layout.
        unsafe {
            self.ctx.device.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::GRAPHICS, layout, 0, &[set], &[]);
        }
    }

    fn push<T: Pod>(&self, cmd: vk::CommandBuffer, layout: vk::PipelineLayout, values: [T; 4]) {
        // SAFETY: four 4-byte values fill the range every layout declares.
        unsafe { self.ctx.device.cmd_push_constants(cmd, layout, PUSH_STAGES, 0, bytemuck::cast_slice(&values)) };
    }

    /// Reads the last offscreen frame back as tightly packed sRGB RGBA8 rows, top row first.
    pub fn read_pixels(&mut self) -> Result<Vec<u8>> {
        let Some(Output::Offscreen { image, extent }) = &self.output else {
            bail!("read_pixels needs an offscreen renderer");
        };
        let (image, extent) = (image.handle, *extent);
        let device = self.ctx.device.clone();
        // SAFETY: plain wait.
        unsafe { device.device_wait_idle()? };
        let len = (extent.width * extent.height * 4) as u64;
        let readback = Buffer::new(
            &device,
            &mut self.allocator(),
            "readback",
            len,
            vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuToCpu,
        )?;
        one_time_submit(&device, self.ctx.queue, self.ctx.queue_family, |cmd| {
            let region = vk::BufferImageCopy::default()
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .image_extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 });
            // SAFETY: the image is in TRANSFER_SRC_OPTIMAL after `render`, and the buffer is large enough.
            unsafe {
                device.cmd_copy_image_to_buffer(
                    cmd,
                    image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    readback.handle,
                    &[region],
                )
            };
        })?;
        let pixels = readback.read(len as usize).to_vec();
        readback.destroy(&device, &mut self.allocator());
        Ok(pixels)
    }

    /// Returns true if the frame should be skipped (the window is minimised).
    fn rebuild_swapchain_if_stale(&mut self) -> Result<bool> {
        let Some(Output::Swapchain { stale: true, size, vsync, .. }) = &self.output else {
            return Ok(false);
        };
        let (size, vsync) = (*size, *vsync);
        if size.0 == 0 || size.1 == 0 {
            return Ok(true);
        }
        // SAFETY: plain wait.
        unsafe { self.ctx.device.device_wait_idle()? };
        let Some(Output::Swapchain { swapchain, .. }) = self.output.take() else { unreachable!() };
        let old_format = swapchain.format;
        let swapchain = Swapchain::new(&self.ctx, size, vsync, Some(swapchain))?;
        if swapchain.format != old_format {
            bail!(
                "swapchain format changed from {old_format:?} to {:?}; pipelines would need rebuilding",
                swapchain.format
            );
        }
        let extent = swapchain.extent;
        self.output = Some(Output::Swapchain { swapchain, size, vsync, stale: false });
        let old = self.targets.take().expect("targets exist");
        let mut allocator = self.allocator();
        old.destroy(&self.ctx.device, &mut allocator);
        let targets = Targets::new(&self.ctx.device, &mut allocator, extent)?;
        drop(allocator);
        self.targets = Some(targets);
        self.write_sets()?;
        Ok(false)
    }

    /// Makes a frame's buffers big enough for `scene` and the UI. Its fence must have been waited on.
    fn reserve(&mut self, frame_index: usize, scene: &DrawList, ui: Option<&im_ui::Canvas>) -> Result<()> {
        let device = self.ctx.device.clone();
        let shared = self.allocator.clone().expect("allocator exists until drop");
        let mut allocator = shared.lock().expect("allocator lock");
        let frame = &mut self.frames[frame_index];
        let models = scene.by_model().iter().map(Vec::len).sum();
        grow::<ModelInstance>(&device, &mut allocator, &mut frame.instances, "models", models)?;
        let figures = &scene.figures;
        grow::<FigureInstance>(&device, &mut allocator, &mut frame.figures, "figures", figures.len())?;
        if grow::<Bone>(&device, &mut allocator, &mut frame.bones, "bones", figures.bones.len())? {
            let buffer = [vk::DescriptorBufferInfo { buffer: frame.bones.handle, offset: 0, range: vk::WHOLE_SIZE }];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(frame.sets.scene)
                .dst_binding(BONES)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                .buffer_info(&buffer);
            // SAFETY: the frame's last submission has finished, so nothing uses its set.
            unsafe { device.update_descriptor_sets(&[write], &[]) };
        }
        grow::<Particle>(&device, &mut allocator, &mut frame.particles, "particles", scene.particles.len())?;
        grow::<Mark>(&device, &mut allocator, &mut frame.marks, "marks", scene.marks.len())?;
        let (vertices, indices) = ui.map_or((0, 0), |c| (c.vertices.len(), c.indices.len()));
        grow::<im_ui::Vertex>(&device, &mut allocator, &mut frame.ui_vertices, "ui vertices", vertices)?;
        grow::<u32>(&device, &mut allocator, &mut frame.ui_indices, "ui indices", indices)?;
        Ok(())
    }
}

impl Renderer {
    fn allocator(&self) -> MutexGuard<'_, Allocator> {
        self.allocator.as_ref().expect("allocator exists until drop").lock().expect("allocator lock")
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let device = self.ctx.device.clone();
        let device = &device;
        // SAFETY: after the wait nothing is in use, and each object is destroyed exactly once.
        unsafe {
            let _ = device.device_wait_idle();
            // egui holds a reference to the allocator: it goes first.
            drop(self.egui.take());
            device.destroy_command_pool(self.upload_pool, None);
            let shared = self.allocator.take().expect("allocator exists until drop");
            let mut guard = shared.lock().expect("allocator lock");
            let allocator: &mut Allocator = &mut guard;
            for frame in self.frames.drain(..) {
                device.destroy_semaphore(frame.image_available, None);
                device.destroy_fence(frame.in_flight, None);
                device.destroy_command_pool(frame.pool, None);
                frame.timer.destroy(device);
                frame.instances.destroy(device, allocator);
                frame.figures.destroy(device, allocator);
                frame.bones.destroy(device, allocator);
                frame.particles.destroy(device, allocator);
                frame.marks.destroy(device, allocator);
                frame.ui_vertices.destroy(device, allocator);
                frame.ui_indices.destroy(device, allocator);
                frame.uniforms.destroy(device, allocator);
            }
            if let Some(mesh) = self.terrain.take() {
                mesh.vertices.destroy(device, allocator);
                mesh.indices.destroy(device, allocator);
            }
            if let Some(ground) = self.ground.take() {
                for image in ground.textures {
                    image.destroy(device, allocator);
                }
                ground.heights.destroy(device, allocator);
                device.destroy_sampler(ground.sampler, None);
                device.destroy_descriptor_pool(ground.pool, None);
            }
            if let Some(models) = self.models.take() {
                models.vertices.destroy(device, allocator);
                models.indices.destroy(device, allocator);
            }
            if let Some(figures) = self.figures.take() {
                figures.vertices.destroy(device, allocator);
                figures.indices.destroy(device, allocator);
                for image in figures.all.into_iter().flat_map(|f| f.textures) {
                    image.destroy(device, allocator);
                }
                device.destroy_sampler(figures.sampler, None);
                device.destroy_descriptor_pool(figures.pool, None);
            }
            if let Some(sheets) = self.ui_sheets.take() {
                sheets.destroy(device, allocator);
            }
            self.pipelines.destroy(device);
            device.destroy_descriptor_pool(self.descriptors, None);
            device.destroy_sampler(self.linear_clamp, None);
            device.destroy_sampler(self.shadow_sampler, None);
            if let Some(targets) = self.targets.take() {
                targets.destroy(device, allocator);
            }
            for image in [self.shadow_atlas.take(), self.ground_marks.take()].into_iter().flatten() {
                image.destroy(device, allocator);
            }
            match self.output.take() {
                Some(Output::Swapchain { swapchain, .. }) => swapchain.destroy(device),
                Some(Output::Offscreen { image, .. }) => image.destroy(device, allocator),
                None => {}
            }
            drop(guard);
            // The allocator must go before the device, which `ctx` destroys when it drops next.
            match Arc::try_unwrap(shared) {
                Ok(allocator) => drop(allocator),
                Err(_) => log::error!("GPU allocator still shared at shutdown; its memory leaks"),
            }
        }
    }
}

/// The image a frame ends up in.
struct OutputImage {
    image: vk::Image,
    view: vk::ImageView,
    extent: vk::Extent2D,
    /// Shown in a window, rather than read back.
    present: bool,
}

/// What a descriptor slot holds.
#[derive(Clone, Copy)]
pub enum Binding {
    Uniforms(vk::Buffer),
    Storage(vk::Buffer),
    Image(vk::ImageView),
    Sampler(vk::Sampler),
}

/// Room for every set of every frame in flight at the longest bloom chain.
fn descriptor_pool(device: &ash::Device) -> Result<vk::DescriptorPool> {
    const SETS: u32 = 16 * FRAMES_IN_FLIGHT as u32;
    let sizes = [
        vk::DescriptorPoolSize { ty: vk::DescriptorType::UNIFORM_BUFFER, descriptor_count: SETS },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: SETS * 4 },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLER, descriptor_count: SETS * 2 },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: FRAMES_IN_FLIGHT as u32 },
    ];
    let info = vk::DescriptorPoolCreateInfo::default().max_sets(SETS).pool_sizes(&sizes);
    // SAFETY: valid create info on a live device.
    Ok(unsafe { device.create_descriptor_pool(&info, None)? })
}

fn write_set(
    device: &ash::Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    bindings: &[Binding],
) -> Result<vk::DescriptorSet> {
    let layouts = [layout];
    let info = vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&layouts);
    // SAFETY: the pool and layout are live.
    let set = unsafe { device.allocate_descriptor_sets(&info)? }[0];
    let write = |i: usize, ty| vk::WriteDescriptorSet::default().dst_set(set).dst_binding(i as u32).descriptor_type(ty);
    let buffers: Vec<_> = bindings
        .iter()
        .map(|b| match *b {
            Binding::Uniforms(buffer) | Binding::Storage(buffer) => {
                [vk::DescriptorBufferInfo { buffer, offset: 0, range: vk::WHOLE_SIZE }]
            }
            _ => Default::default(),
        })
        .collect();
    let images: Vec<_> = bindings
        .iter()
        .map(|b| match *b {
            Binding::Image(view) => {
                let layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
                [vk::DescriptorImageInfo::default().image_view(view).image_layout(layout)]
            }
            Binding::Sampler(sampler) => [vk::DescriptorImageInfo::default().sampler(sampler)],
            _ => Default::default(),
        })
        .collect();
    use vk::DescriptorType as D;
    let writes: Vec<_> = (0..bindings.len())
        .map(|i| match bindings[i] {
            Binding::Uniforms(_) => write(i, D::UNIFORM_BUFFER).buffer_info(&buffers[i]),
            Binding::Storage(_) => write(i, D::STORAGE_BUFFER).buffer_info(&buffers[i]),
            Binding::Image(_) => write(i, D::SAMPLED_IMAGE).image_info(&images[i]),
            Binding::Sampler(_) => write(i, D::SAMPLER).image_info(&images[i]),
        })
        .collect();
    // SAFETY: the set was just allocated, and everything it points at is live.
    unsafe { device.update_descriptor_sets(&writes, &[]) };
    Ok(set)
}

/// A colour attachment that is kept, cleared to zero if it is cleared. (Zero is
/// also the far end of reverse-Z depth.)
fn attachment(view: vk::ImageView, load: vk::AttachmentLoadOp) -> vk::RenderingAttachmentInfo<'static> {
    vk::RenderingAttachmentInfo::default()
        .image_view(view)
        .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        .load_op(load)
        .store_op(vk::AttachmentStoreOp::STORE)
        .clear_value(vk::ClearValue::default())
}

/// Starts rendering over the whole of `extent`.
fn begin_rendering(
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    extent: vk::Extent2D,
    color: &[vk::RenderingAttachmentInfo],
    depth: Option<&vk::RenderingAttachmentInfo>,
) {
    let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
    let mut info = vk::RenderingInfo::default().render_area(area).layer_count(1).color_attachments(color);
    if let Some(depth) = depth {
        info = info.depth_attachment(depth);
    }
    // SAFETY: the command buffer is recording and the attachments are live.
    unsafe { device.cmd_begin_rendering(cmd, &info) };
    set_area(device, cmd, area);
}

/// Draws into `area` only.
fn set_area(device: &ash::Device, cmd: vk::CommandBuffer, area: vk::Rect2D) {
    let viewport = vk::Viewport {
        x: area.offset.x as f32,
        y: area.offset.y as f32,
        width: area.extent.width as f32,
        height: area.extent.height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    };
    // SAFETY: the command buffer is recording.
    unsafe {
        device.cmd_set_viewport(cmd, 0, &[viewport]);
        device.cmd_set_scissor(cmd, 0, &[area]);
    }
}

/// A buffer the CPU fills each frame with up to `capacity` instances, vertices, indices or bones.
fn instance_buffer<T>(device: &ash::Device, allocator: &mut Allocator, name: &str, capacity: usize) -> Result<Buffer> {
    let size = (capacity * size_of::<T>()) as u64;
    let usage =
        vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::INDEX_BUFFER | vk::BufferUsageFlags::STORAGE_BUFFER;
    Buffer::new(device, allocator, name, size, usage, MemoryLocation::CpuToGpu)
}

/// Replaces `buffer` if it cannot hold `count` instances, and says whether it did.
/// The GPU must be done with it.
fn grow<T>(
    device: &ash::Device,
    allocator: &mut Allocator,
    buffer: &mut Buffer,
    name: &str,
    count: usize,
) -> Result<bool> {
    let short = buffer.size < (count * size_of::<T>()) as u64;
    if short {
        let new = instance_buffer::<T>(device, allocator, name, count.next_power_of_two())?;
        std::mem::replace(buffer, new).destroy(device, allocator);
    }
    Ok(short)
}

fn upload_mesh(ctx: &Context, allocator: &mut Allocator, name: &str, mesh: &MeshData) -> Result<GpuMesh> {
    let vertices = upload(ctx, allocator, name, &mesh.vertices, vk::BufferUsageFlags::VERTEX_BUFFER)?;
    let indices = upload(ctx, allocator, name, &mesh.indices, vk::BufferUsageFlags::INDEX_BUFFER)?;
    Ok(GpuMesh { vertices, indices, index_count: mesh.indices.len() as u32 })
}

fn upload_models(ctx: &Context, allocator: &mut Allocator, models: &[ModelMesh]) -> Result<GpuModels> {
    let (mut vertices, mut indices, mut ranges) = (Vec::new(), Vec::new(), Vec::new());
    for m in models {
        ranges.push(ModelRange {
            first_index: indices.len() as u32,
            index_count: m.indices.len() as u32,
            first_vertex: vertices.len() as i32,
        });
        vertices.extend_from_slice(&m.vertices);
        indices.extend_from_slice(&m.indices);
    }
    Ok(GpuModels {
        vertices: upload(ctx, allocator, "models", &vertices, vk::BufferUsageFlags::VERTEX_BUFFER)?,
        indices: upload(ctx, allocator, "models", &indices, vk::BufferUsageFlags::INDEX_BUFFER)?,
        ranges,
    })
}

fn upload_ground(
    ctx: &Context,
    allocator: &mut Allocator,
    layout: vk::DescriptorSetLayout,
    ground: &Ground,
    heights: &Heights,
) -> Result<GpuGround> {
    let (sampler, pool) = detail_set_parts(ctx, 1, 8, vk::SamplerAddressMode::REPEAT)?;
    let mut textures = Vec::new();
    for m in ground.all() {
        textures.push(upload_texture(ctx, allocator, "ground colour", vk::Format::R8G8B8A8_SRGB, &m.color)?);
        textures.push(upload_texture(ctx, allocator, "ground surface", vk::Format::R8G8B8A8_UNORM, &m.surface)?);
    }
    let heights = upload(ctx, allocator, "ground heights", &heights.all, vk::BufferUsageFlags::STORAGE_BUFFER)?;
    let images = textures.iter().map(|t| Binding::Image(t.view));
    let bindings: Vec<_> = images.chain([Binding::Sampler(sampler), Binding::Storage(heights.handle)]).collect();
    let set = write_set(&ctx.device, pool, layout, &bindings)?;
    Ok(GpuGround { textures, heights, set, sampler, pool })
}

/// A sampler for textures seen at a slant, and a pool for `sets` sets of `images` images,
/// it and a buffer.
fn detail_set_parts(
    ctx: &Context,
    sets: u32,
    images: u32,
    edge: vk::SamplerAddressMode,
) -> Result<(vk::Sampler, vk::DescriptorPool)> {
    let sizes = [
        vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLED_IMAGE, descriptor_count: sets * images },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::SAMPLER, descriptor_count: sets },
        vk::DescriptorPoolSize { ty: vk::DescriptorType::STORAGE_BUFFER, descriptor_count: sets },
    ];
    let slants = ctx.sharpest_slants;
    let info = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::LINEAR)
        .min_filter(vk::Filter::LINEAR)
        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
        .address_mode_u(edge)
        .address_mode_v(edge)
        .anisotropy_enable(slants > 1.0)
        .max_anisotropy(slants)
        .max_lod(vk::LOD_CLAMP_NONE);
    let pool = vk::DescriptorPoolCreateInfo::default().max_sets(sets).pool_sizes(&sizes);
    // SAFETY: valid create infos on a live device.
    unsafe { Ok((ctx.device.create_sampler(&info, None)?, ctx.device.create_descriptor_pool(&pool, None)?)) }
}

fn upload_figures(
    ctx: &Context,
    allocator: &mut Allocator,
    layout: vk::DescriptorSetLayout,
    figures: &[Figure],
) -> Result<GpuFigures> {
    let count = figures.len().max(1) as u32;
    let (sampler, pool) = detail_set_parts(ctx, count, 3, vk::SamplerAddressMode::CLAMP_TO_EDGE)?;
    let (mut vertices, mut indices, mut all) = (Vec::new(), Vec::new(), Vec::new());
    for f in figures {
        let mut place = |m: &FigureMesh| {
            let range = ModelRange {
                first_index: indices.len() as u32,
                index_count: m.indices.len() as u32,
                first_vertex: vertices.len() as i32,
            };
            vertices.extend_from_slice(&m.vertices);
            indices.extend_from_slice(&m.indices);
            range
        };
        let details = f.details.iter().map(&mut place).collect();
        let textures = [
            upload_texture(ctx, allocator, "figure colour", vk::Format::R8G8B8A8_SRGB, &f.color)?,
            upload_texture(ctx, allocator, "figure bumps", vk::Format::R8G8B8A8_UNORM, &f.normal)?,
            upload_texture(ctx, allocator, "figure surface", vk::Format::R8G8B8A8_UNORM, &f.surface)?,
        ];
        let [color, normal, surface] = [0, 1, 2].map(|i| Binding::Image(textures[i].view));
        let set = write_set(&ctx.device, pool, layout, &[color, normal, surface, Binding::Sampler(sampler)])?;
        all.push(GpuFigure { details, textures, set });
    }
    let vertices = upload(ctx, allocator, "figures", &vertices, vk::BufferUsageFlags::VERTEX_BUFFER)?;
    let indices = upload(ctx, allocator, "figures", &indices, vk::BufferUsageFlags::INDEX_BUFFER)?;
    Ok(GpuFigures { vertices, indices, all, sampler, pool })
}

/// Copies `data` into device-local memory through a staging buffer.
fn upload<T: Pod>(
    ctx: &Context,
    allocator: &mut Allocator,
    name: &str,
    data: &[T],
    usage: vk::BufferUsageFlags,
) -> Result<Buffer> {
    let device = &ctx.device;
    let size = std::mem::size_of_val(data) as u64;
    let target = Buffer::new(
        device,
        allocator,
        name,
        size,
        usage | vk::BufferUsageFlags::TRANSFER_DST,
        MemoryLocation::GpuOnly,
    )?;
    if size == 0 {
        return Ok(target);
    }
    let mut staging = Buffer::new(
        device,
        allocator,
        &format!("{name} staging"),
        size,
        vk::BufferUsageFlags::TRANSFER_SRC,
        MemoryLocation::CpuToGpu,
    )?;
    staging.write(data);
    one_time_submit(device, ctx.queue, ctx.queue_family, |cmd| {
        let region = [vk::BufferCopy { src_offset: 0, dst_offset: 0, size }];
        // SAFETY: both buffers are live and at least `size` bytes.
        unsafe { device.cmd_copy_buffer(cmd, staging.handle, target.handle, &region) };
    })?;
    staging.destroy(device, allocator);
    Ok(target)
}

fn is_srgb(format: vk::Format) -> bool {
    matches!(format, vk::Format::B8G8R8A8_SRGB | vk::Format::R8G8B8A8_SRGB)
}
