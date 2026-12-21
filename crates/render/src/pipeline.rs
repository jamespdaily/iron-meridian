//! Graphics pipelines.

use crate::mesh::Vertex;
use crate::renderer::{SceneConstants, UnitInstance};
use anyhow::Result;
use ash::vk;
use std::io::Cursor;

pub const TERRAIN_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/terrain.spv"));
pub const UNIT_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/unit.spv"));

pub fn create_layout(device: &ash::Device) -> Result<vk::PipelineLayout> {
    let ranges = [vk::PushConstantRange {
        stage_flags: vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
        offset: 0,
        size: size_of::<SceneConstants>() as u32,
    }];
    // SAFETY: valid create info.
    Ok(unsafe {
        device.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&ranges), None)?
    })
}

/// Whether the pipeline reads per-instance unit data after the per-vertex data.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Terrain,
    Units,
}

pub fn create(
    device: &ash::Device,
    layout: vk::PipelineLayout,
    kind: Kind,
    color_format: vk::Format,
    depth_format: vk::Format,
) -> Result<vk::Pipeline> {
    let spv = match kind {
        Kind::Terrain => TERRAIN_SPV,
        Kind::Units => UNIT_SPV,
    };
    let code = ash::util::read_spv(&mut Cursor::new(spv))?;
    // SAFETY: the SPIR-V was produced and validated by naga at build time.
    let module = unsafe { device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)? };
    let stages = [
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::VERTEX)
            .module(module)
            .name(c"vs_main"),
        vk::PipelineShaderStageCreateInfo::default()
            .stage(vk::ShaderStageFlags::FRAGMENT)
            .module(module)
            .name(c"fs_main"),
    ];

    let mut bindings = vec![vk::VertexInputBindingDescription {
        binding: 0,
        stride: size_of::<Vertex>() as u32,
        input_rate: vk::VertexInputRate::VERTEX,
    }];
    let f3 = vk::Format::R32G32B32_SFLOAT;
    let f4 = vk::Format::R32G32B32A32_SFLOAT;
    let mut attributes = vec![
        vk::VertexInputAttributeDescription { location: 0, binding: 0, format: f3, offset: 0 },
        vk::VertexInputAttributeDescription { location: 1, binding: 0, format: f3, offset: 12 },
    ];
    if kind == Kind::Units {
        bindings.push(vk::VertexInputBindingDescription {
            binding: 1,
            stride: size_of::<UnitInstance>() as u32,
            input_rate: vk::VertexInputRate::INSTANCE,
        });
        attributes.push(vk::VertexInputAttributeDescription { location: 2, binding: 1, format: f4, offset: 0 });
        attributes.push(vk::VertexInputAttributeDescription { location: 3, binding: 1, format: f4, offset: 16 });
    }
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&bindings)
        .vertex_attribute_descriptions(&attributes);
    let input_assembly =
        vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
    let raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(vk::CullModeFlags::BACK)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    let multisample =
        vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(vk::SampleCountFlags::TYPE_1);
    // Reverse-Z: near is 1, far is 0, so nearer fragments have greater depth.
    let depth = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(true)
        .depth_write_enable(true)
        .depth_compare_op(vk::CompareOp::GREATER);
    let blend_attachments =
        [vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA)];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let color_formats = [color_format];
    let mut rendering = vk::PipelineRenderingCreateInfo::default()
        .color_attachment_formats(&color_formats)
        .depth_attachment_format(depth_format);
    let info = vk::GraphicsPipelineCreateInfo::default()
        .stages(&stages)
        .vertex_input_state(&vertex_input)
        .input_assembly_state(&input_assembly)
        .viewport_state(&viewport)
        .rasterization_state(&raster)
        .multisample_state(&multisample)
        .depth_stencil_state(&depth)
        .color_blend_state(&blend)
        .dynamic_state(&dynamic)
        .layout(layout)
        .push_next(&mut rendering);
    // SAFETY: every pointer in `info` outlives the call; the module is destroyed after.
    let pipeline = unsafe {
        let result = device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
        device.destroy_shader_module(module, None);
        result.map_err(|(_, e)| e)?[0]
    };
    Ok(pipeline)
}
