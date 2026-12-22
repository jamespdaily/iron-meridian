//! Figures: textured models moved by bones, such as a tank or a soldier.

use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Mat4, Vec3};
use im_ui::Texture;

/// One corner of a figure. Matches the figure shader's vertex inputs and
/// what `art/figures/bake.py` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct FigureVertex {
    pub position: [f32; 3],
    /// Of 32,767, as is `tangent`. The last is unused.
    pub normal: [i16; 4],
    /// Along the texture's u axis; the last says which side v is on.
    pub tangent: [i16; 4],
    /// Of 65,535.
    pub uv: [u16; 2],
    /// The bones it moves with, and how much with each, of 255 in all.
    pub bones: [u8; 4],
    pub weights: [u8; 4],
    /// For a caterpillar track, how far it is to the same corner of the next
    /// link (half-precision floats).
    pub slide: [u16; 4],
    /// That corner's normal, of 127.
    pub slide_normal: [i8; 4],
}

#[derive(Clone, Debug, Default)]
pub struct FigureMesh {
    pub vertices: Vec<FigureVertex>,
    pub indices: Vec<u32>,
}

/// A figure as the renderer is given it.
pub struct Figure {
    /// From the finest to the coarsest.
    pub details: Vec<FigureMesh>,
    /// sRGB; opacity is how much of it is the owner's paint, stored as a share
    /// of [`TEAM_PAINT`].
    pub color: Texture,
    /// The bumps' x and y, and how brightly it glows.
    pub normal: Texture,
    /// Occlusion, roughness, metal.
    pub surface: Texture,
}

/// Below this many pixels a metre each finer version gives way to the next.
const SWITCH: [f32; 2] = [52.0, 17.0];

/// Which of `count` versions to draw where a metre covers `pixels`.
pub(crate) fn detail(pixels: f32, count: usize) -> usize {
    SWITCH.iter().filter(|s| pixels < **s).count().min(count - 1)
}

/// One figure in the scene.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FigureCopy {
    pub position: Vec3,
    /// The owner's colour (linear RGB).
    pub team: [f32; 3],
    /// How far its tracks have run, in links.
    pub links: f32,
    /// A colour laid over everything, and how strongly (0 to 1).
    pub tint: [f32; 4],
    /// Any number; copies with different ones weather differently.
    pub seed: f32,
}

/// [`FigureCopy`] as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct FigureInstance {
    team: [f32; 4],
    first_bone: u32,
    tint: [f32; 4],
    seed: f32,
}

/// The rows of a bone's transform from where the model was built to the world.
pub(crate) type Bone = [[f32; 4]; 3];

#[derive(Clone, Debug, Default)]
pub(crate) struct FigureList {
    /// By figure number, each with the place of its first bone.
    pub copies: Vec<Vec<(FigureCopy, u32)>>,
    pub bones: Vec<Bone>,
}

impl FigureList {
    pub fn clear(&mut self) {
        self.copies.iter_mut().for_each(Vec::clear);
        self.bones.clear();
    }

    pub fn push(&mut self, figure: usize, copy: FigureCopy, bones: &[Affine3A]) {
        if self.copies.len() <= figure {
            self.copies.resize_with(figure + 1, Vec::new);
        }
        self.copies[figure].push((copy, self.bones.len() as u32));
        self.bones.extend(bones.iter().map(|b| {
            let m = Mat4::from(*b).transpose();
            [m.x_axis.to_array(), m.y_axis.to_array(), m.z_axis.to_array()]
        }));
    }

    pub fn len(&self) -> usize {
        self.copies.iter().map(Vec::len).sum()
    }
}

/// One draw: `count` copies of one version of a figure, from `first` in the instance buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FigureBatch {
    pub figure: usize,
    pub detail: usize,
    pub first: u32,
    pub count: u32,
}

/// Sorts what there is to draw into one draw for each version in use.
/// `details` is how many each figure has, and `pixels` how many a metre covers at a point.
/// A figure drawn bigger than it was built needs more detail to match.
pub(crate) fn batches(
    list: &FigureList,
    details: &[usize],
    pixels: impl Fn(Vec3) -> f32,
) -> (Vec<FigureInstance>, Vec<FigureBatch>) {
    let mut instances = Vec::with_capacity(list.len());
    let mut batches = Vec::new();
    let size = |first_bone: u32| Vec3::from(list.bones[first_bone as usize].map(|row| row[0])).length();
    let wants = |c: &FigureCopy, first_bone: u32| pixels(c.position) * size(first_bone);
    for (figure, copies) in list.copies.iter().enumerate() {
        for wanted in 0..details[figure] {
            let first = instances.len() as u32;
            instances.extend(copies.iter().filter(|(c, b)| detail(wants(c, *b), details[figure]) == wanted).map(
                |&(c, first_bone)| FigureInstance {
                    team: [c.team[0], c.team[1], c.team[2], c.links.rem_euclid(1.0)],
                    first_bone,
                    tint: c.tint,
                    seed: c.seed,
                },
            ));
            let count = instances.len() as u32 - first;
            if count > 0 {
                batches.push(FigureBatch { figure, detail: wanted, first, count });
            }
        }
    }
    (instances, batches)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(x: f32, links: f32) -> FigureCopy {
        FigureCopy { position: Vec3::new(x, 0.0, 0.0), team: [0.1; 3], links, tint: [0.0; 4], seed: x }
    }

    #[test]
    fn near_figures_are_drawn_finely_and_far_ones_coarsely() {
        let mut list = FigureList::default();
        let bones = [Affine3A::IDENTITY; 3];
        for x in [900.0, 10.0, 60.0, 11.0] {
            list.push(1, copy(x, -0.25), &bones);
        }
        let (instances, batches) = batches(&list, &[1, 3], |p| 1500.0 / p.x);
        let batch = |detail, first, count| FigureBatch { figure: 1, detail, first, count };
        assert_eq!(batches, [batch(0, 0, 2), batch(1, 2, 1), batch(2, 3, 1)]);
        let order: Vec<_> = instances.iter().map(|i| (i.seed, i.first_bone)).collect();
        assert_eq!(order, [(10.0, 3), (11.0, 9), (60.0, 6), (900.0, 0)], "each keeps its own bones");
        assert_eq!(instances[0].team[3], 0.75, "a track running backwards still slides forward to the next link");
    }

    #[test]
    fn a_giant_far_off_is_drawn_as_finely_as_it_looks() {
        let mut list = FigureList::default();
        list.push(0, copy(400.0, 0.0), &[Affine3A::from_scale(Vec3::splat(20.0))]);
        let (_, batches) = batches(&list, &[3], |p| 1500.0 / p.x);
        assert_eq!(batches[0].detail, 0);
    }

    #[test]
    fn a_figure_with_one_version_is_always_drawn_with_it() {
        assert_eq!(detail(0.001, 1), 0);
        assert_eq!(detail(0.001, 3), 2);
    }

    #[test]
    fn a_vertex_is_as_big_as_the_baker_makes_it() {
        assert_eq!(size_of::<FigureVertex>(), 52);
    }
}
