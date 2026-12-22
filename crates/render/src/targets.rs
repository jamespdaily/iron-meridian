//! The images the frame is built up in, sized to the output.

use crate::resources::{Image, ImageInfo};
use anyhow::Result;
use ash::vk;
use gpu_allocator::vulkan::Allocator;

pub const DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;
/// Light before tone mapping: 16-bit floats, so highlights keep their brightness.
pub const HDR_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
pub const OCCLUSION_FORMAT: vk::Format = vk::Format::R8_UNORM;
/// Marks on the ground: scorch and track.
pub const MARKS_FORMAT: vk::Format = vk::Format::R8G8_UNORM;
/// Vulkan guarantees four samples for these formats on every GPU.
pub const SAMPLES: vk::SampleCountFlags = vk::SampleCountFlags::TYPE_4;
const MAX_BLOOM_LEVELS: u32 = 6;

pub struct Targets {
    pub depth_msaa: Image,
    pub depth: Image,
    pub color_msaa: Image,
    pub color: Image,
    pub occlusion_raw: Image,
    pub occlusion: Image,
    /// Each half the size of the one before; the first is half the screen.
    pub bloom: Vec<Image>,
}

/// The sizes of the bloom chain for a screen, down to about eight pixels.
fn bloom_sizes(extent: vk::Extent2D) -> Vec<vk::Extent2D> {
    (1..=MAX_BLOOM_LEVELS)
        .map(|i| vk::Extent2D { width: (extent.width >> i).max(1), height: (extent.height >> i).max(1) })
        .enumerate()
        .take_while(|(i, e)| *i == 0 || e.width.min(e.height) >= 8)
        .map(|(_, e)| e)
        .collect()
}

impl Targets {
    pub fn new(device: &ash::Device, allocator: &mut Allocator, extent: vk::Extent2D) -> Result<Targets> {
        use vk::ImageUsageFlags as U;
        let mut image = |name, format, extent, usage, samples| {
            Image::new(device, allocator, &ImageInfo { name, format, extent, usage, samples, levels: 1 })
        };
        let one = vk::SampleCountFlags::TYPE_1;
        let (depth, color) = (U::DEPTH_STENCIL_ATTACHMENT, U::COLOR_ATTACHMENT);
        Ok(Targets {
            depth_msaa: image("depth (4 samples)", DEPTH_FORMAT, extent, depth, SAMPLES)?,
            depth: image("depth", DEPTH_FORMAT, extent, depth | U::SAMPLED, one)?,
            color_msaa: image("light (4 samples)", HDR_FORMAT, extent, color, SAMPLES)?,
            color: image("light", HDR_FORMAT, extent, color | U::SAMPLED, one)?,
            occlusion_raw: image("occlusion (raw)", OCCLUSION_FORMAT, extent, color | U::SAMPLED, one)?,
            occlusion: image("occlusion", OCCLUSION_FORMAT, extent, color | U::SAMPLED, one)?,
            bloom: bloom_sizes(extent)
                .into_iter()
                .map(|size| image("bloom", HDR_FORMAT, size, color | U::SAMPLED, one))
                .collect::<Result<_>>()?,
        })
    }

    pub fn destroy(self, device: &ash::Device, allocator: &mut Allocator) {
        let Targets { depth_msaa, depth, color_msaa, color, occlusion_raw, occlusion, bloom } = self;
        for image in [depth_msaa, depth, color_msaa, color, occlusion_raw, occlusion].into_iter().chain(bloom) {
            image.destroy(device, allocator);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bloom_halves_until_small_and_always_has_a_level() {
        let sizes = |width, height| -> Vec<(u32, u32)> {
            bloom_sizes(vk::Extent2D { width, height }).iter().map(|e| (e.width, e.height)).collect()
        };
        assert_eq!(sizes(3840, 2160).len(), MAX_BLOOM_LEVELS as usize);
        assert_eq!(sizes(160, 120), [(80, 60), (40, 30), (20, 15)]);
        assert_eq!(sizes(9, 4), [(4, 2)]);
        assert_eq!(sizes(1, 1), [(1, 1)]);
    }
}
