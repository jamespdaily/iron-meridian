//! The UI's pictures and letters on the GPU.

use crate::context::Context;
use crate::renderer::Binding;
use crate::resources::{Image, upload_texture};
use anyhow::Result;
use ash::vk;
use gpu_allocator::vulkan::Allocator;
use im_ui::Art;

pub struct Sheets {
    pictures: Image,
    letters: Image,
    /// Blends between the sizes a picture is kept in.
    sampler: vk::Sampler,
}

impl Sheets {
    pub fn new(ctx: &Context, allocator: &mut Allocator, art: &Art) -> Result<Sheets> {
        let pictures = upload_texture(ctx, allocator, "ui pictures", vk::Format::R8G8B8A8_SRGB, &art.pictures)?;
        let letters = upload_texture(ctx, allocator, "ui letters", vk::Format::R8_UNORM, &art.letters)?;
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
