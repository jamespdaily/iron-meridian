//! Pictures and letters, each packed into one sheet for the GPU.

use crate::color::{to_linear, to_srgb};
use crate::font::Font;
use crate::pack::Packer;
use anyhow::{Context, Result, ensure};
use glam::Vec2;
use std::collections::HashMap;
use std::io::BufReader;
use std::path::{Path, PathBuf};

const SHEET: u32 = 4096;
const LETTERS: u32 = 2048;
/// Halvings of the picture sheet, so shrunk pictures don't shimmer.
const LEVELS: u32 = 4;
/// Empty texels kept around each picture: none bleeds into its neighbour at the smallest level.
const MARGIN: u32 = 1 << LEVELS;

/// Where a picture is in the sheet.
#[derive(Clone, Copy, Debug)]
pub struct Slot {
    uv: [f32; 4],
    /// Its size in pixels.
    pub size: Vec2,
}

impl Slot {
    /// The spot in the sheet at `p`, from (0, 0) at its top left to (1, 1).
    pub(crate) fn at(&self, p: Vec2) -> [f32; 2] {
        let [l, t, r, b] = self.uv;
        [l + (r - l) * p.x, t + (b - t) * p.y]
    }
}

/// Pixels for the GPU: each level is half the size of the one before.
pub struct Texture {
    pub size: (u32, u32),
    pub levels: Vec<Vec<u8>>,
}

impl Texture {
    /// RGBA `texels` and every halving of them down to a single one. Colours
    /// in sRGB are averaged as light; opacity and other numbers as they are.
    pub fn halved(size: (u32, u32), texels: Vec<u8>, srgb: bool) -> Texture {
        let shades = Shades::new();
        let mut levels = vec![texels];
        let (mut w, mut h) = size;
        while w.max(h) > 1 {
            let (from, wide, tall) = (&levels[levels.len() - 1], w, h);
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
            let mut next = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| {
                        let (x, y) = ((2 * x + i).min(wide - 1), (2 * y + j).min(tall - 1));
                        ((y * wide + x) * 4) as usize
                    });
                    for c in 0..4 {
                        let sum: u32 = four.iter().map(|p| from[p + c] as u32).sum();
                        let light = || shades.average(four.map(|p| from[p + c]));
                        next.push(if srgb && c < 3 { light() } else { ((sum + 2) / 4) as u8 });
                    }
                }
            }
            levels.push(next);
        }
        Texture { size, levels }
    }
}

/// Tables that average sRGB bytes as light.
struct Shades {
    linear: Vec<f32>,
    srgb: Vec<u8>,
}

impl Shades {
    const FINE: usize = 1 << 13;

    fn new() -> Shades {
        let fine = Shades::FINE as f32;
        Shades {
            linear: (0..256).map(|v| to_linear(v as f32 / 255.0)).collect(),
            srgb: (0..=Shades::FINE).map(|v| (to_srgb(v as f32 / fine) * 255.0).round() as u8).collect(),
        }
    }

    fn encode(&self, light: f32) -> u8 {
        self.srgb[(light * Shades::FINE as f32 + 0.5) as usize]
    }

    fn average(&self, four: [u8; 4]) -> u8 {
        self.encode(four.iter().map(|v| self.linear[*v as usize]).sum::<f32>() / 4.0)
    }
}

pub struct Art {
    slots: HashMap<String, Slot>,
    fonts: HashMap<String, Font>,
    /// sRGB RGBA, multiplied by opacity.
    pub pictures: Texture,
    /// One byte a texel: letters' distance fields.
    pub letters: Texture,
}

/// The files in `dir` that end in `.extension`, by name without it, in order.
fn files(dir: &Path, extension: &str) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == extension)
            && let Some(name) = path.file_stem().and_then(|n| n.to_str())
        {
            out.push((name.to_owned(), path));
        }
    }
    out.sort();
    Ok(out)
}

/// Runs `work` on every item at once, one thread each, and keeps their order.
fn all_at_once<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> Result<R> + Sync) -> Result<Vec<R>> {
    std::thread::scope(|s| {
        let work = &work;
        let threads: Vec<_> = items.iter().map(|i| s.spawn(move || work(i))).collect();
        threads.into_iter().map(|t| t.join().expect("a loader panicked")).collect()
    })
}

impl Art {
    /// Loads `art/*.webp` and `fonts/*.ttf` under `dir`.
    pub fn load(dir: &Path) -> Result<Art> {
        let (slots, pictures) = load_pictures(&files(&dir.join("art"), "webp")?)?;
        let (fonts, letters) = load_letters(&files(&dir.join("fonts"), "ttf")?)?;
        Ok(Art { slots, fonts, pictures, letters })
    }

    pub fn picture(&self, name: &str) -> Option<Slot> {
        self.slots.get(name).copied()
    }

    pub fn font(&self, name: &str) -> Option<&Font> {
        self.fonts.get(name)
    }
}

/// A picture, halved again and again, with its margin.
struct Halved {
    size: (u32, u32),
    /// Of the first level, margin included.
    cell: (u32, u32),
    levels: Vec<Vec<u8>>,
}

fn load_pictures(files: &[(String, PathBuf)]) -> Result<(HashMap<String, Slot>, Texture)> {
    let pictures = all_at_once(files, |(_, path)| halve(path).with_context(|| format!("loading {}", path.display())))?;
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(pictures[i].cell.1));
    let mut packer = Packer::new(SHEET, SHEET);
    let mut corners = vec![(0, 0); files.len()];
    for &i in &order {
        let (w, h) = pictures[i].cell;
        corners[i] = packer.place(w, h).with_context(|| format!("no room in the sheet for {}", files[i].0))?;
    }
    let size = (SHEET, packer.height.max(MARGIN));
    let mut levels: Vec<Vec<u8>> = (0..LEVELS).map(|l| vec![0; ((size.0 >> l) * (size.1 >> l) * 4) as usize]).collect();
    let mut slots = HashMap::new();
    for ((name, _), (picture, &(x, y))) in files.iter().zip(pictures.iter().zip(&corners)) {
        for (l, level) in levels.iter_mut().enumerate() {
            blit(level, size.0 >> l, &picture.levels[l], picture.cell.0 >> l, (x >> l, y >> l), 4);
        }
        let (w, h) = (picture.size.0 as f32, picture.size.1 as f32);
        let (l, t) = ((x + MARGIN / 2) as f32, (y + MARGIN / 2) as f32);
        let (sw, sh) = (size.0 as f32, size.1 as f32);
        slots.insert(name.clone(), Slot { uv: [l / sw, t / sh, (l + w) / sw, (t + h) / sh], size: Vec2::new(w, h) });
    }
    Ok((slots, Texture { size, levels }))
}

/// Copies rows of `width` pixels, `bytes` each, to `at` in a picture `across` pixels wide.
fn blit(to: &mut [u8], across: u32, from: &[u8], width: u32, at: (u32, u32), bytes: u32) {
    for (row, line) in from.chunks_exact((width * bytes) as usize).enumerate() {
        let start = (((at.1 + row as u32) * across + at.0) * bytes) as usize;
        to[start..start + line.len()].copy_from_slice(line);
    }
}

fn halve(path: &Path) -> Result<Halved> {
    let mut decoder = image_webp::WebPDecoder::new(BufReader::new(std::fs::File::open(path)?))?;
    let (w, h) = decoder.dimensions();
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let mut raw = vec![0; decoder.output_buffer_size().context("too large")?];
    decoder.read_image(&mut raw)?;

    let shades = Shades::new();

    // Sizes with a margin come out whole however often they are halved.
    let round_up = |v: u32| (v + MARGIN).next_multiple_of(MARGIN);
    let (cw, ch) = (round_up(w), round_up(h));
    let mut level = vec![0u8; (cw * ch * 4) as usize];
    for y in 0..ch {
        for x in 0..cw {
            // The margin repeats the edge, so nothing dark creeps in.
            let sx = x.saturating_sub(MARGIN / 2).min(w - 1);
            let sy = y.saturating_sub(MARGIN / 2).min(h - 1);
            let from = &raw[((sy * w + sx) * channels) as usize..][..channels as usize];
            let to = &mut level[((y * cw + x) * 4) as usize..][..4];
            let alpha = if channels == 4 { from[3] } else { 255 };
            for c in 0..3 {
                let v = from[c];
                to[c] = if alpha == 255 { v } else { shades.encode(shades.linear[v as usize] * alpha as f32 / 255.0) };
            }
            to[3] = alpha;
        }
    }
    let mut levels = vec![level];
    for l in 1..LEVELS {
        let (pw, w, h) = (cw >> (l - 1), cw >> l, ch >> l);
        let previous = &levels[l as usize - 1];
        let mut next = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| (((2 * y + j) * pw + 2 * x + i) * 4) as usize);
                let to = &mut next[((y * w + x) * 4) as usize..][..4];
                for c in 0..3 {
                    to[c] = shades.average(four.map(|p| previous[p + c]));
                }
                to[3] = (four.iter().map(|p| previous[p + 3] as u32).sum::<u32>() / 4) as u8;
            }
        }
        levels.push(next);
    }
    Ok(Halved { size: (w, h), cell: (cw, ch), levels })
}

fn load_letters(files: &[(String, PathBuf)]) -> Result<(HashMap<String, Font>, Texture)> {
    let mut parsed = all_at_once(files, |(_, path)| {
        Font::parse(&std::fs::read(path)?).with_context(|| format!("loading {}", path.display()))
    })?;
    let mut order: Vec<(usize, usize)> =
        parsed.iter().enumerate().flat_map(|(f, (_, fields))| (0..fields.len()).map(move |i| (f, i))).collect();
    order.sort_by_key(|&(f, i)| std::cmp::Reverse(parsed[f].1[i].size.1));
    let mut packer = Packer::new(LETTERS, SHEET);
    let mut corners = Vec::with_capacity(order.len());
    for &(f, i) in &order {
        let (w, h) = parsed[f].1[i].size;
        corners.push(packer.place(w, h).context("too many letters for the sheet")?);
    }
    let size = (LETTERS, packer.height.max(1));
    ensure!(size.1 <= SHEET);
    let mut sheet = vec![0; (size.0 * size.1) as usize];
    for (&(f, i), &(x, y)) in order.iter().zip(&corners) {
        let (font, fields) = &mut parsed[f];
        let field = &fields[i];
        let (w, h) = field.size;
        blit(&mut sheet, size.0, &field.texels, w, (x, y), 1);
        let (sw, sh) = (size.0 as f32, size.1 as f32);
        font.place(field, [x as f32 / sw, y as f32 / sh, (x + w) as f32 / sw, (y + h) as f32 / sh]);
    }
    let fonts = files.iter().map(|(name, _)| name.clone()).zip(parsed.into_iter().map(|(font, _)| font)).collect();
    Ok((fonts, Texture { size, levels: vec![sheet] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_averages_light_but_not_opacity() {
        let black_and_white = [[0, 0, 0, 0], [255, 255, 255, 200]].concat();
        let light = Texture::halved((2, 1), black_and_white.clone(), true);
        // Half the light of white is 188 in sRGB.
        assert_eq!(light.levels, [black_and_white.clone(), vec![188, 188, 188, 100]]);
        let plain = Texture::halved((2, 1), black_and_white, false);
        assert_eq!(plain.levels[1], [128, 128, 128, 100]);
        let odd = Texture::halved((5, 3), vec![9; 5 * 3 * 4], false);
        assert_eq!(odd.levels.iter().map(Vec::len).collect::<Vec<_>>(), [60, 8, 4]);
    }
}
