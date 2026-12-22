//! What the ground is made of.

use im_ui::Texture;

/// One of the ground's materials: a square that repeats without a seam.
pub struct GroundMaterial {
    /// sRGB, with height as opacity.
    pub color: Texture,
    /// The bumps' x and y, roughness, openness.
    pub surface: Texture,
}

impl GroundMaterial {
    /// Flat and all one colour.
    pub fn plain(color: [u8; 3]) -> GroundMaterial {
        let texel = |t: [u8; 4], srgb| Texture::halved((1, 1), t.to_vec(), srgb);
        GroundMaterial {
            color: texel([color[0], color[1], color[2], 128], true),
            surface: texel([128, 128, 240, 255], false),
        }
    }
}

/// The ground's materials, each where its name says.
pub struct Ground {
    pub turf: GroundMaterial,
    pub mud: GroundMaterial,
    pub gravel: GroundMaterial,
    /// Seen square on, for cliffs.
    pub rock: GroundMaterial,
}

impl Ground {
    /// In the order the shader has them.
    pub(crate) fn all(&self) -> [&GroundMaterial; 4] {
        [&self.turf, &self.mud, &self.gravel, &self.rock]
    }
}
