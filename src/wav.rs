//! A render written as a WAV file.

use std::path::Path;

use crate::engine::Rendered;
use crate::error::Diag;

/// A WAV file read back: its sides (a mono file gives both) and its rate.
pub fn read(path: &Path) -> Result<(Vec<f32>, Vec<f32>, u32), String> {
    crate::node::read_wav(path)
}

/// Writes 16- or 24-bit whole numbers, or 32-bit floats. Returns how many samples were cut off
/// at full scale (never for floats, which keep them).
pub fn write(path: &Path, r: &Rendered, bits: u16) -> Result<u64, Diag> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: r.rate,
        bits_per_sample: bits,
        sample_format: if bits == 32 { hound::SampleFormat::Float } else { hound::SampleFormat::Int },
    };
    let fail = |e: hound::Error| Diag::new(format!("{} could not be written: {e}", path.display()));
    let mut w = hound::WavWriter::create(path, spec).map_err(fail)?;
    let mut clipped = 0;
    let full = ((1i64 << (bits - 1)) - 1) as f64;
    for i in 0..r.left.len() {
        for v in [r.left[i], r.right[i]] {
            if bits == 32 {
                w.write_sample(v).map_err(fail)?;
            } else {
                let x = v as f64;
                if x.abs() > 1.0 {
                    clipped += 1;
                }
                w.write_sample((x.clamp(-1.0, 1.0) * full).round() as i32).map_err(fail)?;
            }
        }
    }
    w.finalize().map_err(fail)?;
    Ok(clipped)
}
