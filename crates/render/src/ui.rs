//! The UI's pictures and letters on the GPU.

use crate::context::Context;
use crate::renderer::Binding;
use crate::resources::{Buffer, Image, ImageInfo, one_time_submit, subresource};
use anyhow::Result;
use ash::vk;
use gpu_allocator::MemoryLocation;
use gpu_allocator::vulkan::Allocator;
use im_ui::{Art, Texture};

pub struct Sheets {
    pictures: Image,
    letters: Image,
    /// Blends between the sizes a picture is kept in.
    sampler: vk::Sampler,
}

impl Sheets {
    pub fn new(ctx: &Context, allocator: &mut Allocator, art: &Art) -> Result<Sheets> {
        let pictures = upload(ctx, allocator, "ui pictures", vk::Format::R8G8B8A8_SRGB, &art.pictures)?;
        let letters = upload(ctx, allocator, "ui letters", vk::Format::R8_UNORM, &art.letters)?;
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .max_lod(vk::LOD_CLAMP_NONE);
        // SAFETY: valid create info on a live device.
        let sampler = unsafe { ctx.device.create_sampler(&info, None)? };
        Ok(Sheets { pictures, letters, sampler })
    }

    pub fn bindings(&self) -> [Binding; 3] {
        [Binding::Image(self.pictures.view), Binding::Image(self.letters.view), Binding::Sampler(self.sampler)]
    }

    pub fn destroy(self, device: &ash::Device, allocator: &mut Allocator) {
        // SAFETY: the caller guarantees the GPU is no longer using it.
        unsafe { device.destroy_sampler(self.sampler, None) };
        self.pictures.destroy(device, allocator);
        self.letters.destroy(device, allocator);
    }
}

/// Copies a texture with all its levels to an image ready for shaders to read.
fn upload(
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
