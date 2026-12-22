//! The frame graph: passes declare how they use each image, and the graph
//! works out every layout transition and memory barrier between them.
//!
//! Planning is pure, so the barrier rules are tested without a GPU. The
//! renderer records each pass itself, calling [`Plan::record_before`] first.
//! Transient memory aliasing and async compute are not handled yet.

use ash::vk;

/// How a pass uses an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usage {
    /// Written (and blended or loaded) as a colour attachment.
    ColorAttachment,
    /// Depth tested and written.
    DepthAttachment,
    /// Depth tested and written, then resolved from many samples to one at the
    /// end of the pass. Both the many-sample and the one-sample image use this.
    DepthResolve,
    /// Read by a fragment shader.
    Sampled,
    /// Read by a vertex or fragment shader.
    SampledByVertex,
    /// Read by a copy.
    TransferSrc,
    /// Handed to the presentation engine.
    Present,
}

/// The pipeline stages, accesses and layout an image is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageState {
    pub stage: vk::PipelineStageFlags2,
    pub access: vk::AccessFlags2,
    pub layout: vk::ImageLayout,
}

impl Usage {
    pub fn state(self) -> ImageState {
        use vk::{AccessFlags2 as A, ImageLayout as L, PipelineStageFlags2 as S};
        let (stage, access, layout) = match self {
            Usage::ColorAttachment => (
                S::COLOR_ATTACHMENT_OUTPUT,
                A::COLOR_ATTACHMENT_READ | A::COLOR_ATTACHMENT_WRITE,
                L::COLOR_ATTACHMENT_OPTIMAL,
            ),
            Usage::DepthAttachment => (
                S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS,
                A::DEPTH_STENCIL_ATTACHMENT_READ | A::DEPTH_STENCIL_ATTACHMENT_WRITE,
                L::DEPTH_ATTACHMENT_OPTIMAL,
            ),
            // Vulkan does every resolve, even of depth, in the colour output stage.
            Usage::DepthResolve => (
                S::EARLY_FRAGMENT_TESTS | S::LATE_FRAGMENT_TESTS | S::COLOR_ATTACHMENT_OUTPUT,
                A::DEPTH_STENCIL_ATTACHMENT_READ
                    | A::DEPTH_STENCIL_ATTACHMENT_WRITE
                    | A::COLOR_ATTACHMENT_READ
                    | A::COLOR_ATTACHMENT_WRITE,
                L::DEPTH_ATTACHMENT_OPTIMAL,
            ),
            Usage::Sampled => (S::FRAGMENT_SHADER, A::SHADER_SAMPLED_READ, L::SHADER_READ_ONLY_OPTIMAL),
            Usage::SampledByVertex => {
                (S::VERTEX_SHADER | S::FRAGMENT_SHADER, A::SHADER_SAMPLED_READ, L::SHADER_READ_ONLY_OPTIMAL)
            }
            Usage::TransferSrc => (S::COPY, A::TRANSFER_READ, L::TRANSFER_SRC_OPTIMAL),
            // The present engine waits on a semaphore, so no stage or access follows.
            Usage::Present => (S::NONE, A::NONE, L::PRESENT_SRC_KHR),
        };
        ImageState { stage, access, layout }
    }

    fn writes(self) -> bool {
        matches!(self, Usage::ColorAttachment | Usage::DepthAttachment | Usage::DepthResolve)
    }
}

/// What an imported image holds when the frame starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Its contents are not needed. `last` is how the previous frame used it,
    /// which this frame's first use must wait for.
    Discard { last: Usage },
    /// It still holds what the previous frame left, which used it as `last`.
    Keep { last: Usage },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ImageId(usize);

#[derive(Clone, Debug)]
struct ImageDecl {
    name: &'static str,
    handle: vk::Image,
    aspect: vk::ImageAspectFlags,
    start: Start,
    finish: Option<Usage>,
}

#[derive(Clone, Debug)]
struct PassDecl {
    name: &'static str,
    uses: Vec<(ImageId, Usage)>,
}

#[derive(Default)]
pub struct FrameGraph {
    images: Vec<ImageDecl>,
    passes: Vec<PassDecl>,
}

/// One layout transition or memory dependency on one image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition {
    pub image: ImageId,
    pub from: ImageState,
    pub to: ImageState,
}

pub struct Plan {
    images: Vec<ImageDecl>,
    pass_names: Vec<&'static str>,
    /// `before[i]` runs before pass `i`; the last entry runs after every pass.
    before: Vec<Vec<Transition>>,
}

impl FrameGraph {
    pub fn new() -> FrameGraph {
        FrameGraph::default()
    }

    /// Adds an image from outside the graph. `finish` is the usage it must be
    /// left in after the last pass (for example `Present`).
    pub fn import(
        &mut self,
        name: &'static str,
        handle: vk::Image,
        aspect: vk::ImageAspectFlags,
        start: Start,
        finish: Option<Usage>,
    ) -> ImageId {
        self.images.push(ImageDecl { name, handle, aspect, start, finish });
        ImageId(self.images.len() - 1)
    }

    pub fn pass(&mut self, name: &'static str, uses: &[(ImageId, Usage)]) {
        self.passes.push(PassDecl { name, uses: uses.to_vec() });
    }

    pub fn plan(self) -> Plan {
        let mut current: Vec<Option<(ImageState, bool)>> = vec![None; self.images.len()];
        let mut before = Vec::with_capacity(self.passes.len() + 1);
        for pass in &self.passes {
            let mut transitions = Vec::new();
            for &(image, usage) in &pass.uses {
                transitions.extend(self.step(&mut current, image, usage));
            }
            before.push(transitions);
        }
        let mut last = Vec::new();
        for (i, decl) in self.images.iter().enumerate() {
            // Only images some pass touched need leaving in their finishing state.
            if let (Some(finish), Some(_)) = (decl.finish, current[i]) {
                last.extend(self.step(&mut current, ImageId(i), finish));
            }
        }
        before.push(last);
        Plan { pass_names: self.passes.iter().map(|p| p.name).collect(), images: self.images, before }
    }

    /// Moves `image` into `usage`, returning the barrier needed, if any.
    fn step(&self, current: &mut [Option<(ImageState, bool)>], image: ImageId, usage: Usage) -> Option<Transition> {
        let to = usage.state();
        let (from, wrote) = current[image.0].unwrap_or_else(|| match self.images[image.0].start {
            Start::Discard { last } => {
                (ImageState { layout: vk::ImageLayout::UNDEFINED, ..last.state() }, last.writes())
            }
            Start::Keep { last } => (last.state(), last.writes()),
        });
        current[image.0] = Some((to, usage.writes()));
        // Read after read in the same layout needs nothing unless a stage that has not
        // waited for the last write joins in; any write, or a layout change, does.
        let needed = from.layout != to.layout || wrote || usage.writes() || !from.stage.contains(to.stage);
        needed.then_some(Transition { image, from, to })
    }
}

impl Plan {
    /// Transitions to record before pass `pass` (or after the last pass when `pass` equals the pass count).
    pub fn before(&self, pass: usize) -> &[Transition] {
        &self.before[pass]
    }

    pub fn pass_count(&self) -> usize {
        self.pass_names.len()
    }

    pub fn pass_name(&self, pass: usize) -> &'static str {
        self.pass_names[pass]
    }

    pub fn image_name(&self, id: ImageId) -> &'static str {
        self.images[id.0].name
    }

    /// Records the transitions due before `pass` as one barrier batch.
    pub fn record_before(&self, device: &ash::Device, cmd: vk::CommandBuffer, pass: usize) {
        let barriers: Vec<vk::ImageMemoryBarrier2> = self.before[pass]
            .iter()
            .map(|t| {
                let decl = &self.images[t.image.0];
                vk::ImageMemoryBarrier2::default()
                    .src_stage_mask(t.from.stage)
                    .src_access_mask(write_part(t.from.access))
                    .dst_stage_mask(t.to.stage)
                    .dst_access_mask(t.to.access)
                    .old_layout(t.from.layout)
                    .new_layout(t.to.layout)
                    .image(decl.handle)
                    .subresource_range(crate::resources::subresource(decl.aspect))
            })
            .collect();
        if !barriers.is_empty() {
            // SAFETY: the command buffer is recording and the images are live for this frame.
            unsafe {
                device.cmd_pipeline_barrier2(cmd, &vk::DependencyInfo::default().image_memory_barriers(&barriers))
            };
        }
    }
}

/// Only writes need making available; listing reads in a source access mask does nothing.
fn write_part(access: vk::AccessFlags2) -> vk::AccessFlags2 {
    access
        & (vk::AccessFlags2::COLOR_ATTACHMENT_WRITE
            | vk::AccessFlags2::DEPTH_STENCIL_ATTACHMENT_WRITE
            | vk::AccessFlags2::TRANSFER_WRITE
            | vk::AccessFlags2::SHADER_WRITE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vk::Handle;

    fn image(g: &mut FrameGraph, name: &'static str, last: Usage, finish: Option<Usage>) -> ImageId {
        g.import(name, vk::Image::from_raw(1), vk::ImageAspectFlags::COLOR, Start::Discard { last }, finish)
    }

    #[test]
    fn first_use_discards_and_waits_for_the_previous_frame() {
        let mut g = FrameGraph::new();
        let depth = image(&mut g, "depth", Usage::DepthAttachment, None);
        g.pass("scene", &[(depth, Usage::DepthAttachment)]);
        let plan = g.plan();
        let t = plan.before(0)[0];
        assert_eq!(t.from.layout, vk::ImageLayout::UNDEFINED);
        assert_eq!(t.from.stage, Usage::DepthAttachment.state().stage, "waits for last frame's depth writes");
        assert_eq!(t.to, Usage::DepthAttachment.state());
        assert!(plan.before(1).is_empty(), "no finishing usage, so nothing after the last pass");
    }

    #[test]
    fn scene_then_present() {
        let mut g = FrameGraph::new();
        let color = image(&mut g, "colour", Usage::Present, Some(Usage::Present));
        g.pass("scene", &[(color, Usage::ColorAttachment)]);
        let plan = g.plan();
        assert_eq!(plan.before(0).len(), 1);
        assert_eq!(plan.before(0)[0].to.layout, vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let last = plan.before(1);
        assert_eq!(last.len(), 1);
        assert_eq!(
            (last[0].from.layout, last[0].to.layout),
            (vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL, vk::ImageLayout::PRESENT_SRC_KHR)
        );
    }

    #[test]
    fn write_after_write_in_the_same_layout_still_gets_a_barrier() {
        let mut g = FrameGraph::new();
        let color = image(&mut g, "colour", Usage::Present, Some(Usage::Present));
        g.pass("scene", &[(color, Usage::ColorAttachment)]);
        g.pass("ui", &[(color, Usage::ColorAttachment)]);
        let plan = g.plan();
        let between = plan.before(1);
        assert_eq!(between.len(), 1);
        assert_eq!(between[0].from.layout, between[0].to.layout);
        assert_eq!(plan.image_name(between[0].image), "colour");
    }

    #[test]
    fn read_after_read_in_the_same_layout_needs_nothing() {
        let mut g = FrameGraph::new();
        let src = image(&mut g, "source", Usage::TransferSrc, Some(Usage::TransferSrc));
        g.pass("render", &[(src, Usage::ColorAttachment)]);
        g.pass("copy a", &[(src, Usage::TransferSrc)]);
        g.pass("copy b", &[(src, Usage::TransferSrc)]);
        let plan = g.plan();
        assert_eq!(plan.before(1).len(), 1, "write then read: barrier");
        assert!(plan.before(2).is_empty(), "read then read: none");
        assert!(plan.before(3).is_empty(), "already in the finishing state");
    }

    #[test]
    fn a_resolved_depth_is_made_readable_from_the_resolve_stage() {
        let mut g = FrameGraph::new();
        let depth = image(&mut g, "depth", Usage::Sampled, None);
        g.pass("depth", &[(depth, Usage::DepthResolve)]);
        g.pass("occlusion", &[(depth, Usage::Sampled)]);
        let t = g.plan().before(1)[0];
        assert!(t.from.stage.contains(vk::PipelineStageFlags2::COLOR_ATTACHMENT_OUTPUT));
        assert!(write_part(t.from.access).contains(vk::AccessFlags2::COLOR_ATTACHMENT_WRITE));
        assert_eq!(t.to.layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    }

    #[test]
    fn a_vertex_shader_joining_in_waits_for_the_write_too() {
        let mut g = FrameGraph::new();
        let shadows = image(&mut g, "shadows", Usage::SampledByVertex, None);
        g.pass("shadows", &[(shadows, Usage::DepthAttachment)]);
        g.pass("scene", &[(shadows, Usage::Sampled)]);
        g.pass("effects", &[(shadows, Usage::SampledByVertex)]);
        let t = g.plan().before(2)[0];
        assert_eq!(t.from.stage, vk::PipelineStageFlags2::FRAGMENT_SHADER, "chained behind the first reader");
        assert!(t.to.stage.contains(vk::PipelineStageFlags2::VERTEX_SHADER));
        assert_eq!(t.from.layout, t.to.layout);
    }

    #[test]
    fn kept_images_keep_their_contents() {
        let mut g = FrameGraph::new();
        let start = Start::Keep { last: Usage::Sampled };
        let marks = g.import("marks", vk::Image::from_raw(1), vk::ImageAspectFlags::COLOR, start, None);
        g.pass("marks", &[(marks, Usage::ColorAttachment)]);
        g.pass("scene", &[(marks, Usage::Sampled)]);
        let plan = g.plan();
        assert_eq!(plan.before(0)[0].from.layout, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL, "not UNDEFINED");
        assert_eq!(plan.before(1).len(), 1);

        let mut g = FrameGraph::new();
        let marks = g.import("marks", vk::Image::from_raw(1), vk::ImageAspectFlags::COLOR, start, None);
        g.pass("scene", &[(marks, Usage::Sampled)]);
        assert!(g.plan().before(0).is_empty(), "read last frame and this one: nothing to wait for");
    }

    #[test]
    fn images_no_pass_uses_are_left_alone() {
        let mut g = FrameGraph::new();
        let used = image(&mut g, "used", Usage::Present, Some(Usage::Present));
        let _unused = image(&mut g, "unused", Usage::Present, Some(Usage::Present));
        g.pass("scene", &[(used, Usage::ColorAttachment)]);
        let plan = g.plan();
        assert!(plan.before(0).iter().chain(plan.before(1)).all(|t| t.image == used));
    }

    #[test]
    fn source_access_lists_only_writes() {
        let a = Usage::ColorAttachment.state().access;
        assert_eq!(write_part(a), vk::AccessFlags2::COLOR_ATTACHMENT_WRITE);
        assert_eq!(write_part(Usage::TransferSrc.state().access), vk::AccessFlags2::NONE);
    }
}
