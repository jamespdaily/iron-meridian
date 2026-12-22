use serde::{Deserialize, Deserializer, de::Error};

/// Linear RGB already multiplied by its opacity, which is last.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color(pub [f32; 4]);

impl Color {
    /// `0xRRGGBB`, as a designer would write it.
    pub fn hex(rgb: u32) -> Color {
        let channel = |shift: u32| to_linear(((rgb >> shift) & 0xff) as f32 / 255.0);
        Color([channel(16), channel(8), channel(0), 1.0])
    }

    /// The same colour, `opacity` times as solid.
    pub fn fade(self, opacity: f32) -> Color {
        Color(self.0.map(|c| c * opacity))
    }

    pub fn mix(self, other: Color, share: f32) -> Color {
        Color(std::array::from_fn(|i| self.0[i] + (other.0[i] - self.0[i]) * share))
    }

    /// `#rrggbb`, or `#rrggbbaa` with an opacity.
    fn parse(text: &str) -> Option<Color> {
        let digits = text.strip_prefix('#')?;
        let value = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Color::hex(value)),
            8 => Some(Color::hex(value >> 8).fade((value & 0xff) as f32 / 255.0)),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
        let text = String::deserialize(d)?;
        Color::parse(&text).ok_or_else(|| D::Error::custom(format!("{text:?} is not a colour like #f2c511")))
    }
}

pub(crate) fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub(crate) fn to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_as_written_and_carry_their_opacity() {
        assert_eq!(Color::parse("#ffffff"), Some(Color([1.0; 4])));
        assert_eq!(Color::parse("#ffffff00"), Some(Color([0.0; 4])));
        assert_eq!(Color::parse("#fff"), None);
        assert_eq!(Color::parse("red"), None);
        assert!((to_srgb(to_linear(0.4)) - 0.4).abs() < 1e-4);
    }
}
