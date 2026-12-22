//! Shader interfaces and graphics pipelines.

use crate::effects::{Mark, Particle};
use crate::figure::{FigureInstance, FigureVertex};
use crate::mesh::{ModelInstance, ModelVertex, Vertex};
use crate::targets::DEPTH_FORMAT;
use anyhow::Result;
use ash::vk;
use std::ffi::CStr;
use std::io::Cursor;

macro_rules! shader {
    ($name:literal) => {
        include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv"))
    };
}

const GRASS: &[u8] = shader!("grass");
const TERRAIN: &[u8] = shader!("terrain");
const MODEL: &[u8] = shader!("model");
const FIGURE: &[u8] = shader!("figure");
const SKY: &[u8] = shader!("sky");
const AO: &[u8] = shader!("ao");
const AO_BLUR: &[u8] = shader!("ao_blur");
const BLOOM_DOWN: &[u8] = shader!("bloom_down");
const BLOOM_UP: &[u8] = shader!("bloom_up");
const PARTICLE: &[u8] = shader!("particle");
const MARK: &[u8] = shader!("mark");
const TONEMAP: &[u8] = shader!("tonemap");
const UI: &[u8] = shader!("ui");

/// Vertex inputs as (shader location, format, byte offset), those that say where things are first.
type Inputs<const N: usize> = [(u32, vk::Format, u32); N];
const F1: vk::Format = vk::Format::R32_SFLOAT;
const F2: vk::Format = vk::Format::R32G32_SFLOAT;
const F3: vk::Format = vk::Format::R32G32B32_SFLOAT;
const F4: vk::Format = vk::Format::R32G32B32A32_SFLOAT;
const TERRAIN_VERTEX: Inputs<2> = [(0, F3, 0), (1, F3, 12)];
const MODEL_VERTEX: Inputs<5> = [(0, F3, 0), (1, F3, 12), (2, F4, 24), (3, F4, 40), (4, F1, 56)];
const MODEL_INSTANCE: Inputs<6> = [(5, F4, 0), (6, F4, 16), (7, F4, 32), (8, F4, 48), (9, F4, 64), (10, F1, 80)];
const FIGURE_VERTEX: Inputs<8> = [
    (0, F3, 0),
    (1, vk::Format::R8G8B8A8_UINT, 32),
    (2, vk::Format::R8G8B8A8_UNORM, 36),
    (3, vk::Format::R16G16B16A16_SFLOAT, 40),
    (4, vk::Format::R16G16B16A16_SNORM, 12),
    (5, vk::Format::R16G16B16A16_SNORM, 20),
    (6, vk::Format::R16G16_UNORM, 28),
    (7, vk::Format::R8G8B8A8_SNORM, 48),
];
const FIGURE_INSTANCE: Inputs<4> = [(8, F4, 0), (9, vk::Format::R32_UINT, 16), (10, F4, 20), (11, F1, 36)];
const PARTICLE_INSTANCE: Inputs<4> = [(0, F4, 0), (1, F4, 16), (2, F4, 32), (3, F4, 48)];
const MARK_INSTANCE: Inputs<2> = [(0, F4, 0), (1, F4, 16)];
const UI_VERTEX: Inputs<4> = [(0, F2, 0), (1, F2, 8), (2, F4, 16), (3, F1, 32)];

/// Bytes of push constants every pipeline accepts: one `vec4`.
pub const PUSH_SIZE: u32 = 16;
pub const PUSH_STAGES: vk::ShaderStageFlags =
    vk::ShaderStageFlags::from_raw(vk::ShaderStageFlags::VERTEX.as_raw() | vk::ShaderStageFlags::FRAGMENT.as_raw());

/// One kind of descriptor set and the pipeline layout that uses it.
pub struct Interface {
    pub set: vk::DescriptorSetLayout,
    pub layout: vk::PipelineLayout,
}

impl Interface {
    /// `kinds` are bound from 0. Pipelines that use it see `outer`'s set, if
    /// any, as group 0 and this one after it.
    fn new(device: &ash::Device, kinds: &[vk::DescriptorType], outer: Option<&Interface>) -> Result<Interface> {
        let bindings: Vec<_> = kinds
            .iter()
            .enumerate()
            .map(|(i, &ty)| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(i as u32)
                    .descriptor_type(ty)
                    .descriptor_count(1)
                    .stage_flags(PUSH_STAGES)
            })
            .collect();
        let ranges = [vk::PushConstantRange { stage_flags: PUSH_STAGES, offset: 0, size: PUSH_SIZE }];
        // SAFETY: valid create infos on a live device.
        unsafe {
            let set = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let sets: Vec<_> = outer.map(|o| o.set).into_iter().chain([set]).collect();
            let layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&ranges),
                None,
            )?;
            Ok(Interface { set, layout })
        }
    }

    fn destroy(&self, device: &ash::Device) {
        // SAFETY: the caller guarantees nothing uses them any more.
        unsafe {
            device.destroy_pipeline_layout(self.layout, None);
            device.destroy_descriptor_set_layout(self.set, None);
        }
    }
}

/// What the vertex shader reads.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Input {
    /// Nothing: the shader makes every corner from its number.
    None,
    Terrain,
    /// A model plus one [`ModelInstance`] per copy.
    Model,
    /// A figure plus one [`FigureInstance`] per copy.
    Figure,
    /// One [`Particle`] per quad.
    Particle,
    /// One [`Mark`] per quad.
    Mark,
    Ui,
}

/// How a pipeline treats the depth buffer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Depth {
    None,
    /// Lays depth down.
    Write,
    /// Lays depth down, pushed away from the light a little so surfaces don't shadow themselves.
    WriteBiased,
    /// Draws only what is at least as near as the depth already there.
    Test,
}

/// How a pipeline's colour meets what is already there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Blend {
    Replace,
    Add,
    /// Covers it by its alpha, which its colour is already multiplied by.
    Over,
    /// Keeps the greater of the two.
    Max,
}

struct Spec<'a> {
    spv: &'a [u8],
    vertex: &'a CStr,
    /// `None` for depth-only passes.
    color: Option<vk::Format>,
    input: Input,
    depth: Depth,
    samples: vk::SampleCountFlags,
    blend: Blend,
}

/// Standing grass casts no shadows, being too thin for them.
pub struct Grass {
    pub depth: vk::Pipeline,
    pub color: vk::Pipeline,
}

/// One mesh shader's pipelines.
pub struct Solid {
    pub shadow: vk::Pipeline,
    pub depth: vk::Pipeline,
    pub color: vk::Pipeline,
}

pub struct Pipelines {
    /// Things in the world: shadow map, comparison sampler, occlusion, marks on
    /// the ground, sampler, depth, figures' bones.
    pub scene: Interface,
    /// One figure's textures and their sampler, on top of `scene`.
    pub figure: Interface,
    /// The ground's materials, two images each, their sampler, and its heights, on top of `scene`.
    pub ground: Interface,
    /// Full-screen passes and the UI: two images and a sampler.
    pub screen: Interface,
    pub terrain: Solid,
    pub grass: Grass,
    pub models: Solid,
    pub figures: Solid,
    pub sky: vk::Pipeline,
    pub particles: vk::Pipeline,
    pub marks: vk::Pipeline,
    pub ao: vk::Pipeline,
    pub ao_blur: vk::Pipeline,
    pub bloom_down: vk::Pipeline,
    pub bloom_up: vk::Pipeline,
    pub tonemap: vk::Pipeline,
    pub ui: vk::Pipeline,
}

impl Pipelines {
    pub fn new(device: &ash::Device, output: vk::Format) -> Result<Pipelines> {
        use crate::targets::{HDR_FORMAT, MARKS_FORMAT, OCCLUSION_FORMAT, SAMPLES};
        use vk::DescriptorType as D;
        let scene = Interface::new(
            device,
            &[
                D::UNIFORM_BUFFER,
                D::SAMPLED_IMAGE,
                D::SAMPLER,
                D::SAMPLED_IMAGE,
                D::SAMPLED_IMAGE,
                D::SAMPLER,
                D::SAMPLED_IMAGE,
                D::STORAGE_BUFFER,
            ],
            None,
        )?;
        let figure = [D::SAMPLED_IMAGE, D::SAMPLED_IMAGE, D::SAMPLED_IMAGE, D::SAMPLER];
        let figure = Interface::new(device, &figure, Some(&scene))?;
        let ground = [vec![D::SAMPLED_IMAGE; 8], vec![D::SAMPLER, D::STORAGE_BUFFER]].concat();
        let ground = Interface::new(device, &ground, Some(&scene))?;
        let screen = [D::UNIFORM_BUFFER, D::SAMPLED_IMAGE, D::SAMPLED_IMAGE, D::SAMPLER];
        let screen = Interface::new(device, &screen, None)?;
        let one = vk::SampleCountFlags::TYPE_1;

        let solid = |spv, input, layout| -> Result<Solid> {
            let make = |vertex, color, depth, samples| {
                create(device, layout, &Spec { spv, vertex, color, input, depth, samples, blend: Blend::Replace })
            };
            Ok(Solid {
                shadow: make(c"vs_shadow", None, Depth::WriteBiased, one)?,
                depth: make(c"vs_main", None, Depth::Write, SAMPLES)?,
                color: make(c"vs_main", Some(HDR_FORMAT), Depth::Test, SAMPLES)?,
            })
        };
        let grass = |color, depth| {
            let (spv, vertex, input) = (GRASS, c"vs_main", Input::None);
            create(
                device,
                ground.layout,
                &Spec { spv, vertex, color, input, depth, samples: SAMPLES, blend: Blend::Replace },
            )
        };
        let drawn = |spv, format, input, blend| {
            let spec =
                Spec { spv, vertex: c"vs_main", color: Some(format), input, depth: Depth::None, samples: one, blend };
            create(device, screen.layout, &spec)
        };
        let full = |spv, format, blend| drawn(spv, format, Input::None, blend);
        let sky = Spec {
            spv: SKY,
            vertex: c"vs_main",
            color: Some(HDR_FORMAT),
            input: Input::None,
            depth: Depth::Test,
            samples: SAMPLES,
            blend: Blend::Replace,
        };
        let flat = |spv, format, input, blend| {
            let spec =
                Spec { spv, vertex: c"vs_main", color: Some(format), input, depth: Depth::None, samples: one, blend };
            create(device, scene.layout, &spec)
        };
        Ok(Pipelines {
            terrain: solid(TERRAIN, Input::Terrain, ground.layout)?,
            grass: Grass { depth: grass(None, Depth::Write)?, color: grass(Some(HDR_FORMAT), Depth::Test)? },
            models: solid(MODEL, Input::Model, scene.layout)?,
            figures: solid(FIGURE, Input::Figure, figure.layout)?,
            sky: create(device, scene.layout, &sky)?,
            particles: flat(PARTICLE, HDR_FORMAT, Input::Particle, Blend::Over)?,
            marks: flat(MARK, MARKS_FORMAT, Input::Mark, Blend::Max)?,
            ao: full(AO, OCCLUSION_FORMAT, Blend::Replace)?,
            ao_blur: full(AO_BLUR, OCCLUSION_FORMAT, Blend::Replace)?,
            bloom_down: full(BLOOM_DOWN, HDR_FORMAT, Blend::Replace)?,
            bloom_up: full(BLOOM_UP, HDR_FORMAT, Blend::Add)?,
            tonemap: full(TONEMAP, output, Blend::Replace)?,
            ui: drawn(UI, output, Input::Ui, Blend::Over)?,
            scene,
            figure,
            ground,
            screen,
        })
    }

    pub fn destroy(&self, device: &ash::Device) {
        let solids =
            [&self.terrain, &self.models, &self.figures].into_iter().flat_map(|s| [s.shadow, s.depth, s.color]);
        let rest = [
            self.grass.depth,
            self.grass.color,
            self.sky,
            self.particles,
            self.marks,
            self.ao,
            self.ao_blur,
            self.bloom_down,
            self.bloom_up,
            self.tonemap,
            self.ui,
        ];
        for pipeline in solids.chain(rest) {
            // SAFETY: the caller guarantees nothing uses it any more.
            unsafe { device.destroy_pipeline(pipeline, None) };
        }
        self.scene.destroy(device);
        self.figure.destroy(device);
        self.ground.destroy(device);
        self.screen.destroy(device);
    }
}

fn create(device: &ash::Device, layout: vk::PipelineLayout, spec: &Spec) -> Result<vk::Pipeline> {
    let code = ash::util::read_spv(&mut Cursor::new(spec.spv))?;
    // SAFETY: the SPIR-V was produced and validated by naga at build time.
    let module = unsafe { device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)? };
    let stage = |stage, name| vk::PipelineShaderStageCreateInfo::default().stage(stage).module(module).name(name);
    let mut stages = vec![stage(vk::ShaderStageFlags::VERTEX, spec.vertex)];
    if spec.color.is_some() {
        stages.push(stage(vk::ShaderStageFlags::FRAGMENT, c"fs_main"));
    }

    let mut bindings = Vec::new();
    let mut attributes = Vec::new();
    let mut binding = |stride: usize, input_rate, formats: &[(u32, vk::Format, u32)]| {
        let binding = bindings.len() as u32;
        bindings.push(vk::VertexInputBindingDescription { binding, stride: stride as u32, input_rate });
        for &(location, format, offset) in formats {
            attributes.push(vk::VertexInputAttributeDescription { location, binding, format, offset });
        }
    };
    use vk::VertexInputRate as Rate;
    // Shadow maps need only where things are, not which way they face or their colour.
    let positions_only = spec.depth == Depth::WriteBiased;
    let used =
        |all: &'static [(u32, vk::Format, u32)], places: usize| if positions_only { &all[..places] } else { all };
    match spec.input {
        Input::None => {}
        Input::Terrain => binding(size_of::<Vertex>(), Rate::VERTEX, used(&TERRAIN_VERTEX, 1)),
        Input::Model => {
            binding(size_of::<ModelVertex>(), Rate::VERTEX, used(&MODEL_VERTEX, 1));
            binding(size_of::<ModelInstance>(), Rate::INSTANCE, used(&MODEL_INSTANCE, 3));
        }
        Input::Figure => {
            binding(size_of::<FigureVertex>(), Rate::VERTEX, used(&FIGURE_VERTEX, 4));
            binding(size_of::<FigureInstance>(), Rate::INSTANCE, used(&FIGURE_INSTANCE, 2));
        }
        Input::Particle => binding(size_of::<Particle>(), Rate::INSTANCE, &PARTICLE_INSTANCE),
        Input::Mark => binding(size_of::<Mark>(), Rate::INSTANCE, &MARK_INSTANCE),
        Input::Ui => binding(size_of::<im_ui::Vertex>(), Rate::VERTEX, &UI_VERTEX),
    }
    let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
        .vertex_binding_descriptions(&bindings)
        .vertex_attribute_descriptions(&attributes);
    let input_assembly =
        vk::PipelineInputAssemblyStateCreateInfo::default().topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    let viewport = vk::PipelineViewportStateCreateInfo::default().viewport_count(1).scissor_count(1);
    let solid = matches!(spec.input, Input::Terrain | Input::Model | Input::Figure);
    let mut raster = vk::PipelineRasterizationStateCreateInfo::default()
        .polygon_mode(vk::PolygonMode::FILL)
        .cull_mode(if solid { vk::CullModeFlags::BACK } else { vk::CullModeFlags::NONE })
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .line_width(1.0);
    if spec.depth == Depth::WriteBiased {
        // Negative, because reverse-Z puts nearer at greater depth.
        raster = raster.depth_bias_enable(true).depth_bias_constant_factor(-2.0).depth_bias_slope_factor(-1.5);
    }
    let multisample = vk::PipelineMultisampleStateCreateInfo::default().rasterization_samples(spec.samples);
    // Reverse-Z: near is 1, far is 0, so nearer fragments have greater depth.
    let depth = vk::PipelineDepthStencilStateCreateInfo::default()
        .depth_test_enable(spec.depth != Depth::None)
        .depth_write_enable(matches!(spec.depth, Depth::Write | Depth::WriteBiased))
        .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
    let mut target = vk::PipelineColorBlendAttachmentState::default().color_write_mask(vk::ColorComponentFlags::RGBA);
    use vk::{BlendFactor as F, BlendOp as Op};
    let mix = match spec.blend {
        Blend::Replace => None,
        Blend::Add => Some((F::ONE, F::ONE, Op::ADD)),
        Blend::Over => Some((F::ONE, F::ONE_MINUS_SRC_ALPHA, Op::ADD)),
        // The factors are ignored.
        Blend::Max => Some((F::ONE, F::ONE, Op::MAX)),
    };
    if let Some((from, to, op)) = mix {
        target = target
            .blend_enable(true)
            .src_color_blend_factor(from)
            .dst_color_blend_factor(to)
            .color_blend_op(op)
            .src_alpha_blend_factor(from)
            .dst_alpha_blend_factor(to)
            .alpha_blend_op(op);
    }
    let color_formats: Vec<vk::Format> = spec.color.into_iter().collect();
    let blend_attachments = vec![target; color_formats.len()];
    let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
    let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
    let mut rendering = vk::PipelineRenderingCreateInfo::default().color_attachment_formats(&color_formats);
    if spec.depth != Depth::None {
        rendering = rendering.depth_attachment_format(DEPTH_FORMAT);
    }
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
    unsafe {
        let result = device.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None);
        device.destroy_shader_module(module, None);
        Ok(result.map_err(|(_, e)| e)?[0])
    }
}
