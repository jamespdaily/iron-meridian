//! Buffers and images with their memory.

use crate::context::Context;
use anyhow::Result;
use ash::vk;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::{Allocation, AllocationCreateDesc, AllocationScheme, Allocator};
use im_ui::Texture;

pub struct Buffer {
    pub handle: vk::Buffer,
    allocation: Option<Allocation>,
    pub size: u64,
}

impl Buffer {
    pub fn new(
        device: &ash::Device,
        allocator: &mut Allocator,
        name: &str,
        size: u64,
        usage: vk::BufferUsageFlags,
        location: MemoryLocation,
    ) -> Result<Buffer> {
        let info = vk::BufferCreateInfo::default().size(size.max(4)).usage(usage);
        // SAFETY: valid create info on a live device.
        let handle = unsafe { device.create_buffer(&info, None)? };
        // SAFETY: as above.
        let requirements = unsafe { device.get_buffer_memory_requirements(handle) };
        let allocation = allocator.allocate(&AllocationCreateDesc {
            name,
            requirements,
            location,
            linear: true,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;
        // SAFETY: the allocation was made for this buffer's requirements.
        unsafe { device.bind_buffer_memory(handle, allocation.memory(), allocation.offset())? };
        Ok(Buffer { handle, allocation: Some(allocation), size })
    }

    /// Copies `data` to the start of a host-visible buffer.
    pub fn write<T: bytemuck::Pod>(&mut self, data: &[T]) {
        self.write_at(0, data);
    }

    /// Copies `data` in as elements `first..` of a host-visible buffer of `T`.
    pub fn write_at<T: bytemuck::Pod>(&mut self, first: usize, data: &[T]) {
        let bytes: &[u8] = bytemuck::cast_slice(data);
        let start = first * size_of::<T>();
        let end = start + bytes.len();
        assert!(end as u64 <= self.size, "write up to byte {end} of a {}-byte buffer", self.size);
        let mapped = self.allocation.as_mut().and_then(|a| a.mapped_slice_mut()).expect("buffer is not host-visible");
        mapped[start..end].copy_from_slice(bytes);
    }

    pub fn read(&self, len: usize) -> &[u8] {
        let mapped = self.allocation.as_ref().and_then(|a| a.mapped_slice()).expect("buffer is not host-visible");
        &mapped[..len]
    }

    pub fn destroy(mut self, device: &ash::Device, allocator: &mut Allocator) {
        // SAFETY: the caller guarantees the GPU is no longer using the buffer.
        unsafe { device.destroy_buffer(self.handle, None) };
        if let Some(a) = self.allocation.take() {
            allocator.free(a).expect("freeing buffer memory");
        }
    }
}

pub struct Image {
    pub handle: vk::Image,
    pub view: vk::ImageView,
    pub extent: vk::Extent2D,
    pub aspect: vk::ImageAspectFlags,
    allocation: Option<Allocation>,
}

pub struct ImageInfo<'a> {
    pub name: &'a str,
    pub format: vk::Format,
    pub extent: vk::Extent2D,
    pub usage: vk::ImageUsageFlags,
    pub samples: vk::SampleCountFlags,
    /// How many sizes it is kept in, each half the one before.
    pub levels: u32,
}

impl Image {
    pub fn new(device: &ash::Device, allocator: &mut Allocator, image: &ImageInfo) -> Result<Image> {
        let &ImageInfo { name, format, extent, usage, samples, levels } = image;
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D { width: extent.width, height: extent.height, depth: 1 })
            .mip_levels(levels)
            .array_layers(1)
            .samples(samples)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage);
        // SAFETY: valid create info on a live device.
        let handle = unsafe { device.create_image(&info, None)? };
        // SAFETY: as above.
        let requirements = unsafe { device.get_image_memory_requirements(handle) };
        let allocation = allocator.allocate(&AllocationCreateDesc {
            name,
            requirements,
            location: MemoryLocation::GpuOnly,
            linear: false,
            allocation_scheme: AllocationScheme::GpuAllocatorManaged,
        })?;
        // SAFETY: the allocation was made for this image's requirements.
        unsafe { device.bind_image_memory(handle, allocation.memory(), allocation.offset())? };
        let aspect = if usage.contains(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT) {
            vk::ImageAspectFlags::DEPTH
        } else {
            vk::ImageAspectFlags::COLOR
        };
        let view = create_view(device, handle, format, aspect)?;
        Ok(Image { handle, view, extent, aspect, allocation: Some(allocation) })
    }

    pub fn destroy(mut self, device: &ash::Device, allocator: &mut Allocator) {
        // SAFETY: the caller guarantees the GPU is no longer using the image.
        unsafe {
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.handle, None);
        }
        if let Some(a) = self.allocation.take() {
            allocator.free(a).expect("freeing image memory");
        }
    }
}

pub fn create_view(
    device: &ash::Device,
    image: vk::Image,
    format: vk::Format,
    aspect: vk::ImageAspectFlags,
) -> Result<vk::ImageView> {
    let info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(format)
        .subresource_range(subresource(aspect));
    // SAFETY: valid create info for a live image.
    Ok(unsafe { device.create_image_view(&info, None)? })
}

pub fn subresource(aspect: vk::ImageAspectFlags) -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: aspect,
        base_mip_level: 0,
        level_count: vk::REMAINING_MIP_LEVELS,
        base_array_layer: 0,
        layer_count: 1,
    }
}

/// Records `record` into a fresh command buffer, submits it and waits for it to finish.
pub fn one_time_submit(
    device: &ash::Device,
    queue: vk::Queue,
    queue_family: u32,
    record: impl FnOnce(vk::CommandBuffer),
) -> Result<()> {
    // SAFETY: every object is created, used and destroyed within this call, and waited on.
    unsafe {
        let pool = device.create_command_pool(
            &vk::CommandPoolCreateInfo::default()
                .queue_family_index(queue_family)
                .flags(vk::CommandPoolCreateFlags::TRANSIENT),
            None,
        )?;
        let cmd = device.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(1),
        )?[0];
        device.begin_command_buffer(
            cmd,
            &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
        )?;
        record(cmd);
        device.end_command_buffer(cmd)?;
        let fence = device.create_fence(&vk::FenceCreateInfo::default(), None)?;
        let cmds = [vk::CommandBufferSubmitInfo::default().command_buffer(cmd)];
        device.queue_submit2(queue, &[vk::SubmitInfo2::default().command_buffer_infos(&cmds)], fence)?;
        device.wait_for_fences(&[fence], true, u64::MAX)?;
        device.destroy_fence(fence, None);
        device.destroy_command_pool(pool, None);
    }
    Ok(())
}

/// Copies a texture with all its levels to an image ready for shaders to read.
pub fn upload_texture(
    ctx: &Context,
    allocator: &mut Allocator,
    name: &str,
    format: vk::Format,
    texture: &Texture,
) -> Result<Image> {
    let device = &ctx.device;
    let (width, height) = texture.size;
    let info = ImageInfo {
        name,
        format,
        extent: vk::Extent2D { width, height },
        usage: vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
        samples: vk::SampleCountFlags::TYPE_1,
        levels: texture.levels.len() as u32,
    };
    let image = Image::new(device, allocator, &info)?;
    let (mut regions, mut size) = (Vec::new(), 0);
    for (level, texels) in texture.levels.iter().enumerate() {
        let whole = vk::ImageSubresourceLayers {
            aspect_mask: image.aspect,
            mip_level: level as u32,
            base_array_layer: 0,
            layer_count: 1,
        };
        let extent = vk::Extent3D { width: width >> level, height: height >> level, depth: 1 };
        let region = vk::BufferImageCopy::default().buffer_offset(size as u64);
        regions.push(region.image_subresource(whole).image_extent(extent));
        size += texels.len();
    }
    let usage = vk::BufferUsageFlags::TRANSFER_SRC;
    let mut staging = Buffer::new(device, allocator, name, size as u64, usage, MemoryLocation::CpuToGpu)?;
    let mut at = 0;
    for texels in &texture.levels {
        staging.write_at(at, texels);
        at += texels.len();
    }
    one_time_submit(device, ctx.queue, ctx.queue_family, |cmd| {
        use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
        let change = |from: (S, A, L), to: (S, A, L)| {
            let barrier = [vk::ImageMemoryBarrier2::default()
                .image(image.handle)
                .subresource_range(subresource(image.aspect))
                .src_stage_mask(from.0)
                .src_access_mask(from.1)
                .old_layout(from.2)
                .dst_stage_mask(to.0)
                .dst_access_mask(to.1)
                .new_layout(to.2)];
            let info = vk::DependencyInfo::default().image_memory_barriers(&barrier);
            // SAFETY: the image is live and only this command buffer uses it.
            unsafe { device.cmd_pipeline_barrier2(cmd, &info) };
        };
        let filling = (S::COPY, A::TRANSFER_WRITE, L::TRANSFER_DST_OPTIMAL);
        change((S::NONE, A::NONE, L::UNDEFINED), filling);
        // SAFETY: both are live, and the regions cover exactly what was written above.
        unsafe {
            device.cmd_copy_buffer_to_image(cmd, staging.handle, image.handle, L::TRANSFER_DST_OPTIMAL, &regions)
        };
        change(filling, (S::FRAGMENT_SHADER, A::SHADER_SAMPLED_READ, L::SHADER_READ_ONLY_OPTIMAL));
    })?;
    staging.destroy(device, allocator);
    Ok(image)
}
