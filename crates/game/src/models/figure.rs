//! Figures made by `art/figures` and how their bones move.
//!
//! A figure is `data/figures/NAME.ron`, which lists its bones and named spots
//! and is built into the program, next to its mesh and textures, which load
//! when the renderer starts.

use anyhow::{Context, Result, ensure};
use glam::{Affine3A, Quat, Vec3};
use im_render::{Figure, FigureMesh, FigureVertex, Texture};
use serde::Deserialize;
use std::collections::HashMap;
use std::io::BufReader;
use std::path::Path;

#[derive(Debug, Deserialize)]
pub struct Bone {
    name: String,
    /// Always earlier in the list.
    parent: Option<usize>,
    /// Where it turns, in the figure as it was built.
    at: Vec3,
    /// The radius it rolls on, if it is a wheel.
    roll: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct Spot {
    bone: usize,
    at: Vec3,
}

#[derive(Clone, Copy, Debug, Deserialize)]
struct Detail {
    vertices: usize,
    indices: usize,
}

/// A figure's bones and named spots.
#[derive(Debug, Deserialize)]
pub struct Skeleton {
    bones: Vec<Bone>,
    details: Vec<Detail>,
    points: HashMap<String, Spot>,
    /// Metres from one link of its tracks to the next, if it has any.
    link: Option<f32>,
}

impl Skeleton {
    /// Reads a file written by `art/figures/bake.py`.
    pub(super) fn read(text: &str) -> Skeleton {
        ron::from_str(text).expect("a figure's description, which a test reads")
    }

    /// What each bone does when the figure stays as it was built: nothing.
    pub fn at_rest(&self) -> Vec<Affine3A> {
        vec![Affine3A::IDENTITY; self.bones.len()]
    }

    pub fn bone(&self, name: &str) -> usize {
        self.bones.iter().position(|b| b.name == name).unwrap_or_else(|| panic!("no bone called {name}"))
    }

    /// Where a bone turns, on the figure as it was built.
    pub fn joint(&self, name: &str) -> Vec3 {
        self.bones[self.bone(name)].at
    }

    pub fn spot_as_built(&self, name: &str) -> Vec3 {
        self.points.get(name).unwrap_or_else(|| panic!("no spot called {name}")).at
    }

    /// Where a named spot is on a figure whose bones are at `pose`.
    pub fn spot(&self, name: &str, pose: &[Affine3A]) -> Vec3 {
        let spot = self.points.get(name).unwrap_or_else(|| panic!("no spot called {name}"));
        pose[spot.bone].transform_point3(spot.at)
    }

    /// Metres from one link of its tracks to the next, if it has any.
    pub fn link(&self) -> Option<f32> {
        self.link
    }

    /// Moves the figure to `place` after rolling its wheels `travel` metres and
    /// moving each bone in `moved` about its own joint. Gives what takes each
    /// bone from where it was built to where it is.
    pub fn pose(&self, place: Affine3A, travel: f32, moved: &[(&str, Affine3A)]) -> Vec<Affine3A> {
        let moved: Vec<_> = moved.iter().map(|(name, by)| (self.bone(name), *by)).collect();
        let mut out: Vec<Affine3A> = Vec::with_capacity(self.bones.len());
        for (i, bone) in self.bones.iter().enumerate() {
            let parent = bone.parent.map_or(place, |p| out[p]);
            let turn = bone.roll.map_or(Quat::IDENTITY, |r| Quat::from_rotation_x(travel / r));
            let by = moved.iter().find(|(b, _)| *b == i).map_or(Affine3A::IDENTITY, |(_, by)| *by);
            let own = Affine3A::from_translation(bone.at) * by * Affine3A::from_quat(turn);
            out.push(parent * own * Affine3A::from_translation(-bone.at));
        }
        out
    }

    /// Loads the mesh and textures of the figure called `name` in `dir`.
    pub(super) fn load(&self, dir: &Path, name: &str) -> Result<Figure> {
        let path = dir.join(format!("{name}.mesh"));
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let details = self.meshes(&bytes).with_context(|| format!("reading {}", path.display()))?;
        let picture = |kind: &str, srgb: bool| {
            let path = dir.join(format!("{name}_{kind}.webp"));
            texture(&path, srgb).with_context(|| format!("loading {}", path.display()))
        };
        std::thread::scope(|s| {
            let color = s.spawn(|| picture("color", true));
            let normal = s.spawn(|| picture("normal", false));
            let surface = picture("surface", false)?;
            let color = color.join().expect("a loader panicked")?;
            let normal = normal.join().expect("a loader panicked")?;
            Ok(Figure { details, color, normal, surface })
        })
    }

    fn meshes(&self, bytes: &[u8]) -> Result<Vec<FigureMesh>> {
        let sizes = self.details.iter().map(|d| (d.vertices * size_of::<FigureVertex>(), d.indices * 4));
        let expected: usize = sizes.clone().map(|(v, i)| v + i).sum();
        ensure!(bytes.len() == expected, "{} bytes, not the {expected} its description calls for", bytes.len());
        let mut rest = bytes;
        let meshes = sizes.map(|(v, i)| {
            let (vertices, after) = rest.split_at(v);
            let (indices, after) = after.split_at(i);
            rest = after;
            // The bytes may start anywhere, so they are copied rather than viewed.
            FigureMesh {
                vertices: bytemuck::pod_collect_to_vec(vertices),
                indices: bytemuck::pod_collect_to_vec(indices),
            }
        });
        Ok(meshes.collect())
    }
}

/// Reads a .webp and halves it down to a single texel.
pub(super) fn texture(path: &Path, srgb: bool) -> Result<Texture> {
    let mut decoder = image_webp::WebPDecoder::new(BufReader::new(std::fs::File::open(path)?))?;
    let size = decoder.dimensions();
    let mut texels = vec![0; decoder.output_buffer_size().context("too large")?];
    decoder.read_image(&mut texels)?;
    if !decoder.has_alpha() {
        texels = texels.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    }
    Ok(Texture::halved(size, texels, srgb))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn skeleton() -> Skeleton {
        let bone = |name: &str, parent, at, roll| Bone { name: name.into(), parent, at, roll };
        Skeleton {
            bones: vec![
                bone("root", None, Vec3::ZERO, None),
                bone("wheel", Some(0), Vec3::new(1.0, 0.5, 0.0), Some(0.5)),
                bone("turret", Some(0), Vec3::new(0.0, 1.0, 0.0), None),
                bone("gun", Some(2), Vec3::new(0.0, 1.0, 1.0), None),
            ],
            details: Vec::new(),
            points: HashMap::new(),
            link: None,
        }
    }

    fn near(a: Vec3, b: Vec3) {
        assert!((a - b).length() < 1e-5, "{a}, not {b}");
    }

    #[test]
    fn a_figure_at_rest_is_as_it_was_built() {
        for bone in skeleton().pose(Affine3A::IDENTITY, 0.0, &[]) {
            near(bone.transform_point3(Vec3::new(1.0, 2.0, 3.0)), Vec3::new(1.0, 2.0, 3.0));
        }
    }

    #[test]
    fn a_wheel_rolls_the_way_it_travels() {
        // A quarter turn: its top goes forward, towards +z.
        let bones = skeleton().pose(Affine3A::IDENTITY, 0.5 * FRAC_PI_2, &[]);
        near(bones[1].transform_point3(Vec3::new(1.0, 1.0, 0.0)), Vec3::new(1.0, 0.5, 0.5));
    }

    #[test]
    fn a_gun_goes_round_with_its_turret_and_slides_back_along_itself() {
        let turned = ("turret", Affine3A::from_rotation_y(FRAC_PI_2));
        let kicked = ("gun", Affine3A::from_translation(Vec3::new(0.0, 0.0, -0.25)));
        let place = Affine3A::from_translation(Vec3::new(10.0, 0.0, 0.0));
        let bones = skeleton().pose(place, 0.0, &[turned, kicked]);
        // The muzzle, 2 m ahead when built, now points along +x.
        near(bones[3].transform_point3(Vec3::new(0.0, 1.0, 2.0)), Vec3::new(11.75, 1.0, 0.0));
        near(bones[0].transform_point3(Vec3::ZERO), Vec3::new(10.0, 0.0, 0.0));
    }
}
