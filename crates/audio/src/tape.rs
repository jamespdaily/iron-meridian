//! Sound without a sound card: for tests, and for `--record`.

use crate::synth::RATE;
use anyhow::Result;
use kira::backend::{Backend, Renderer};
use std::io::Write;
use std::path::Path;

/// Plays only when read from, as fast as the machine can.
pub struct Tape(Option<Renderer>);

impl Backend for Tape {
    type Settings = ();
    type Error = std::convert::Infallible;

    fn setup(_: (), _internal_buffer_size: usize) -> Result<(Tape, u32), Self::Error> {
        Ok((Tape(None), RATE))
    }

    fn start(&mut self, renderer: Renderer) -> Result<(), Self::Error> {
        self.0 = Some(renderer);
        Ok(())
    }
}

impl Tape {
    pub(crate) fn read(&mut self, frames: usize) -> Vec<[f32; 2]> {
        let renderer = self.0.as_mut().expect("kira starts its backend before handing it over");
        let mut out = vec![0.0; frames * 2];
        // A sound card asks for about this much at a time.
        for chunk in out.chunks_mut(1024) {
            renderer.on_start_processing();
            renderer.process(chunk, 2);
        }
        out.as_chunks::<2>().0.to_vec()
    }
}

/// Writes 16-bit stereo at `RATE`.
pub fn write_wav(path: &Path, frames: &[[f32; 2]]) -> Result<()> {
    let mut f = std::io::BufWriter::new(std::fs::File::create(path)?);
    let bytes = u32::try_from(frames.len() * 4)?;
    f.write_all(b"RIFF")?;
    f.write_all(&(36 + bytes).to_le_bytes())?;
    f.write_all(b"WAVEfmt ")?;
    f.write_all(&16u32.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?; // plain samples
    f.write_all(&2u16.to_le_bytes())?;
    f.write_all(&RATE.to_le_bytes())?;
    f.write_all(&(RATE * 4).to_le_bytes())?;
    f.write_all(&4u16.to_le_bytes())?;
    f.write_all(&16u16.to_le_bytes())?;
    f.write_all(b"data")?;
    f.write_all(&bytes.to_le_bytes())?;
    for sample in frames.iter().flatten() {
        f.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
    }
    Ok(f.flush()?)
}
