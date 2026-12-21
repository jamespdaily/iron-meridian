use crate::context::Context;
use crate::mesh::{self, MeshData};
use crate::pipeline::{self, Kind};
use crate::resources::{Buffer, Image, one_time_submit, subresource};
use crate::swapchain::Swapchain;
use anyhow::{Result, bail};
use ash::vk;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocator, AllocatorCreateDesc};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle};

const FRAMES_IN_FLIGHT: usize = 2;
const DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;
const OFFSCREEN_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
/// Hazy, warm industrial sky; also the fog colour. Linear RGB.
const SKY: [f32; 3] = [0.3, 0.27, 0.22];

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
}

/// One placeholder unit. Matches the unit shader's instance inputs.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UnitInstance {
    pub centre: [f32; 3],
    pub size: f32,
    /// Linear RGB, alpha unused.
    pub color: [f32; 4],
}

/// Push constants shared by every pipeline. Matches `Scene` in the shaders.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SceneConstants {
    view_proj: [f32; 16],
    sun_dir: [f32; 4],
    camera_pos: [f32; 4],
    sky: [f32; 4],
}

struct GpuMesh {
    vertices: Buffer,
    indices: Buffer,
    index_count: u32,
}

struct Frame {
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    in_flight: vk::Fence,
    image_available: vk::Semaphore,
    instances: Buffer,
}

enum Output {
    Swapchain { swapchain: Swapchain, size: (u32, u32), vsync: bool, stale: bool },
    Offscreen { image: Image, extent: vk::Extent2D },
}

pub struct Renderer {
    // Field order matters only for `Drop`, which tears everything down by hand
    // before `ctx` drops last.
    allocator: Option<Allocator>,
    output: Option<Output>,
    depth: Option<Image>,
    layout: vk::PipelineLayout,
    terrain_pipeline: vk::Pipeline,
    unit_pipeline: vk::Pipeline,
    terrain: Option<GpuMesh>,
    cube: Option<GpuMesh>,
    frames: Vec<Frame>,
    frame_index: usize,
    ctx: Context,
}

impl Renderer {
    pub fn new(target: Target, terrain: &MeshData) -> Result<Renderer> {
        let window = match &target {
            Target::Window { display, window, .. } => Some((*display, *window)),
            Target::Offscreen { .. } => None,
        };
        let ctx = Context::new(window)?;
        let device = &ctx.device;
        let mut allocator = Allocator::new(&AllocatorCreateDesc {
            instance: ctx.instance.clone(),
            device: device.clone(),
            physical_device: ctx.physical,
            debug_settings: Default::default(),
            buffer_device_address: false,
            allocation_sizes: Default::default(),
        })?;

        let output = match target {
            Target::Window { size, vsync, .. } => {
                Output::Swapchain { swapchain: Swapchain::new(&ctx, size, vsync, None)?, size, vsync, stale: false }
            }
            Target::Offscreen { size } => {
                let extent = vk::Extent2D { width: size.0, height: size.1 };
                let image = Image::new(
                    device,
                    &mut allocator,
                    "offscreen colour",
                    OFFSCREEN_FORMAT,
                    extent,
                    vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC,
                    vk::ImageAspectFlags::COLOR,
                )?;
                Output::Offscreen { image, extent }
            }
        };
        let (color_format, extent) = match &output {
            Output::Swapchain { swapchain, .. } => (swapchain.format, swapchain.extent),
            Output::Offscreen { extent, .. } => (OFFSCREEN_FORMAT, *extent),
        };
        let depth = create_depth(device, &mut allocator, extent)?;
        let layout = pipeline::create_layout(device)?;
        let terrain_pipeline = pipeline::create(device, layout, Kind::Terrain, color_format, DEPTH_FORMAT)?;
        let unit_pipeline = pipeline::create(device, layout, Kind::Units, color_format, DEPTH_FORMAT)?;
        let terrain_mesh = upload_mesh(&ctx, &mut allocator, "terrain", terrain)?;
        let cube = upload_mesh(&ctx, &mut allocator, "cube", &mesh::cube())?;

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
            let instances = instance_buffer(device, &mut allocator, i, 1024)?;
            frames.push(Frame { pool, cmd, in_flight, image_available, instances });
        }

        Ok(Renderer {
            allocator: Some(allocator),
            output: Some(output),
            depth: Some(depth),
            layout,
            terrain_pipeline,
            unit_pipeline,
            terrain: Some(terrain_mesh),
            cube: Some(cube),
            frames,
            frame_index: 0,
            ctx,
        })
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
    pub fn render(&mut self, view: &SceneView, units: &[UnitInstance]) -> Result<()> {
        if self.rebuild_swapchain_if_stale()? {
            return Ok(());
        }
        let device = self.ctx.device.clone();
        let frame_index = self.frame_index;
        let fence = self.frames[frame_index].in_flight;
        // SAFETY: the fence belongs to this device.
        unsafe { device.wait_for_fences(&[fence], true, u64::MAX)? };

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

        self.ensure_instance_capacity(frame_index, units.len())?;
        self.frames[frame_index].instances.write(units);

        let constants = SceneConstants {
            view_proj: view.view_proj.to_cols_array(),
            sun_dir: view.sun_direction.normalize().extend(0.0).to_array(),
            camera_pos: view.camera_position.extend(view.fog_density).to_array(),
            sky: [SKY[0], SKY[1], SKY[2], 1.0],
        };
        let present = image_index.is_some();
        self.record(frame_index, image, view_handle, extent, &constants, units.len() as u32, present)?;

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

    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        frame_index: usize,
        image: vk::Image,
        view: vk::ImageView,
        extent: vk::Extent2D,
        constants: &SceneConstants,
        unit_count: u32,
        present: bool,
    ) -> Result<()> {
        let device = &self.ctx.device;
        let frame = &self.frames[frame_index];
        let cmd = frame.cmd;
        let depth = self.depth.as_ref().expect("depth exists");
        let terrain = self.terrain.as_ref().expect("terrain exists");
        let cube = self.cube.as_ref().expect("cube exists");
        // SAFETY: the pool's previous submission finished (fence waited in `render`),
        // and every handle recorded here is live.
        unsafe {
            device.reset_command_pool(frame.pool, vk::CommandPoolResetFlags::empty())?;
            device.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;

            let to_attachment = [
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                    .dst_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                    .dst_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                    .image(image)
                    .subresource_range(subresource(vk::ImageAspectFlags::COLOR)),
                // One depth image serves both frames in flight; this barrier orders them.
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS)
                    .src_access_mask(vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE)
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::EARLY_FRAGMENT_TESTS | vk::PipelineStageFlags2::LATE_FRAGMENT_TESTS,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_READ
                            | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    )
                    .old_layout(vk::ImageLayout::UNDEFINED)
                    .new_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                    .image(depth.handle)
                    .subresource_range(subresource(vk::ImageAspectFlags::DEPTH)),
            ];
            device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&to_attachment));

            let color = [vk::RenderingAttachmentInfo::default()
                .image_view(view)
                .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .clear_value(vk::ClearValue { color: vk::ClearColorValue { float32: [SKY[0], SKY[1], SKY[2], 1.0] } })];
            let depth_attachment = vk::RenderingAttachmentInfo::default()
                .image_view(depth.view)
                .image_layout(vk::ImageLayout::DEPTH_ATTACHMENT_OPTIMAL)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::DONT_CARE)
                .clear_value(vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 0.0, stencil: 0 } });
            let area = vk::Rect2D { offset: vk::Offset2D::default(), extent };
            device.cmd_begin_rendering(
                cmd,
                &vk::RenderingInfo::default()
                    .render_area(area)
                    .layer_count(1)
                    .color_attachments(&color)
                    .depth_attachment(&depth_attachment),
            );
            device.cmd_set_viewport(
                cmd,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: extent.width as f32,
                    height: extent.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            device.cmd_set_scissor(cmd, 0, &[area]);
            device.cmd_push_constants(
                cmd,
                self.layout,
                vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                0,
                bytemuck::bytes_of(constants),
            );

            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.terrain_pipeline);
            device.cmd_bind_vertex_buffers(cmd, 0, &[terrain.vertices.handle], &[0]);
            device.cmd_bind_index_buffer(cmd, terrain.indices.handle, 0, vk::IndexType::UINT32);
            device.cmd_draw_indexed(cmd, terrain.index_count, 1, 0, 0, 0);

            if unit_count > 0 {
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.unit_pipeline);
                device.cmd_bind_vertex_buffers(cmd, 0, &[cube.vertices.handle, frame.instances.handle], &[0, 0]);
                device.cmd_bind_index_buffer(cmd, cube.indices.handle, 0, vk::IndexType::UINT32);
                device.cmd_draw_indexed(cmd, cube.index_count, unit_count, 0, 0, 0);
            }
            device.cmd_end_rendering(cmd);

            let (layout, dst_stage, dst_access) = if present {
                (vk::ImageLayout::PRESENT_SRC_KHR, vk::PipelineStageFlags2::NONE, vk::AccessFlags2::NONE)
            } else {
                (vk::ImageLayout::TRANSFER_SRC_OPTIMAL, vk::PipelineStageFlags2::COPY, vk::AccessFlags2::TRANSFER_READ)
            };
            let to_output = [vk::ImageMemoryBarrier2::default()
                .src_stage_mask(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT)
                .src_access_mask(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE)
                .dst_stage_mask(dst_stage)
                .dst_access_mask(dst_access)
                .old_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
                .new_layout(layout)
                .image(image)
                .subresource_range(subresource(vk::ImageAspectFlags::COLOR))];
            device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&to_output));
            device.end_command_buffer(cmd)?;
        }
        Ok(())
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
        let allocator = self.allocator.as_mut().expect("allocator exists");
        let readback = Buffer::new(
            &device,
            allocator,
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
        readback.destroy(&device, self.allocator.as_mut().expect("allocator exists"));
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
        let allocator = self.allocator.as_mut().expect("allocator exists");
        self.depth.take().expect("depth exists").destroy(&self.ctx.device, allocator);
        self.depth = Some(create_depth(&self.ctx.device, allocator, extent)?);
        Ok(false)
    }

    fn ensure_instance_capacity(&mut self, frame_index: usize, count: usize) -> Result<()> {
        let needed = (count * size_of::<UnitInstance>()) as u64;
        if self.frames[frame_index].instances.size >= needed {
            return Ok(());
        }
        let device = &self.ctx.device;
        let allocator = self.allocator.as_mut().expect("allocator exists");
        let capacity = count.next_power_of_two();
        let new = instance_buffer(device, allocator, frame_index, capacity)?;
        // The frame's fence was waited on, so the GPU is done with the old buffer.
        std::mem::replace(&mut self.frames[frame_index].instances, new).destroy(device, allocator);
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        let device = &self.ctx.device;
        // SAFETY: after the wait nothing is in use, and each object is destroyed exactly once.
        unsafe {
            let _ = device.device_wait_idle();
            let allocator = self.allocator.as_mut().expect("allocator exists until drop");
            for frame in self.frames.drain(..) {
                device.destroy_semaphore(frame.image_available, None);
                device.destroy_fence(frame.in_flight, None);
                device.destroy_command_pool(frame.pool, None);
                frame.instances.destroy(device, allocator);
            }
            for mesh in [self.terrain.take(), self.cube.take()].into_iter().flatten() {
                mesh.vertices.destroy(device, allocator);
                mesh.indices.destroy(device, allocator);
            }
            device.destroy_pipeline(self.terrain_pipeline, None);
            device.destroy_pipeline(self.unit_pipeline, None);
            device.destroy_pipeline_layout(self.layout, None);
            if let Some(depth) = self.depth.take() {
                depth.destroy(device, allocator);
            }
            match self.output.take() {
                Some(Output::Swapchain { swapchain, .. }) => swapchain.destroy(device),
                Some(Output::Offscreen { image, .. }) => image.destroy(device, allocator),
                None => {}
            }
        }
        // The allocator must go before the device, which `ctx` destroys when it drops next.
        drop(self.allocator.take());
    }
}

fn create_depth(device: &ash::Device, allocator: &mut Allocator, extent: vk::Extent2D) -> Result<Image> {
    Image::new(
        device,
        allocator,
        "depth",
        DEPTH_FORMAT,
        extent,
        vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
        vk::ImageAspectFlags::DEPTH,
    )
}

fn instance_buffer(device: &ash::Device, allocator: &mut Allocator, frame: usize, capacity: usize) -> Result<Buffer> {
    Buffer::new(
        device,
        allocator,
        &format!("unit instances (frame {frame})"),
        (capacity * size_of::<UnitInstance>()) as u64,
        vk::BufferUsageFlags::VERTEX_BUFFER,
        MemoryLocation::CpuToGpu,
    )
}

/// Copies a mesh into device-local memory through a staging buffer.
fn upload_mesh(ctx: &Context, allocator: &mut Allocator, name: &str, mesh: &MeshData) -> Result<GpuMesh> {
    let device = &ctx.device;
    let upload = |allocator: &mut Allocator, bytes: &[u8], usage: vk::BufferUsageFlags| -> Result<Buffer> {
        let size = bytes.len() as u64;
        let mut staging = Buffer::new(
            device,
            allocator,
            &format!("{name} staging"),
            size,
            vk::BufferUsageFlags::TRANSFER_SRC,
            MemoryLocation::CpuToGpu,
        )?;
        staging.write(bytes);
        let target = Buffer::new(
            device,
            allocator,
            name,
            size,
            usage | vk::BufferUsageFlags::TRANSFER_DST,
            MemoryLocation::GpuOnly,
        )?;
        one_time_submit(device, ctx.queue, ctx.queue_family, |cmd| {
            // SAFETY: both buffers are live and at least `size` bytes.
            unsafe {
                device.cmd_copy_buffer(
                    cmd,
                    staging.handle,
                    target.handle,
                    &[vk::BufferCopy { src_offset: 0, dst_offset: 0, size }],
                )
            };
        })?;
        staging.destroy(device, allocator);
        Ok(target)
    };
    let vertices = upload(allocator, bytemuck::cast_slice(&mesh.vertices), vk::BufferUsageFlags::VERTEX_BUFFER)?;
    let indices = upload(allocator, bytemuck::cast_slice(&mesh.indices), vk::BufferUsageFlags::INDEX_BUFFER)?;
    Ok(GpuMesh { vertices, indices, index_count: mesh.indices.len() as u32 })
}
