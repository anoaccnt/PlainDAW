//! Numbers about a sound, so that whoever made it (a person or an AI) can check it.

use crate::engine::Rendered;
use crate::score::note_name;

#[derive(Debug, Clone, PartialEq)]
pub struct Measures {
    /// The whole render, tail included.
    pub seconds: f64,
    /// Until the sound last rises above -60 dB.
    pub sound_seconds: f64,
    pub peak_db: f64,
    pub rms_db: f64,
    /// Where the sound is loudest, if it has a clear pitch.
    pub pitch_hz: Option<f64>,
    /// The spectrum's centre of mass at the loudest moment, in Hz.
    pub brightness_hz: Option<f64>,
    /// Samples beyond full scale (they would be cut off in a 16- or 24-bit file).
    pub clipped: u64,
}

pub(crate) fn db(x: f64) -> f64 {
    if x > 0.0 {
        20.0 * x.log10()
    } else {
        f64::NEG_INFINITY
    }
}

pub fn measure(r: &Rendered) -> Measures {
    let rate = r.rate as f64;
    let n = r.left.len();
    let mono: Vec<f64> = (0..n).map(|i| 0.5 * (r.left[i] as f64 + r.right[i] as f64)).collect();
    let mut peak: f64 = 0.0;
    let mut clipped = 0;
    let mut last_loud = None;
    for i in 0..n {
        for v in [r.left[i] as f64, r.right[i] as f64] {
            peak = peak.max(v.abs());
            if v.abs() > 1.0 {
                clipped += 1;
            }
            if v.abs() > 0.001 {
                last_loud = Some(i);
            }
        }
    }
    let sound_frames = last_loud.map(|i| i + 1).unwrap_or(0);
    // The level over the sound itself, not over the silence after it.
    let rms = if sound_frames > 0 {
        let s: f64 = (0..sound_frames).map(|i| 0.5 * ((r.left[i] as f64).powi(2) + (r.right[i] as f64).powi(2))).sum();
        (s / sound_frames as f64).sqrt()
    } else {
        0.0
    };
    let window = loudest_window(&mono, 4096);
    let (pitch_hz, brightness_hz) = match window {
        Some(w) => (pitch(w, rate), brightness(w, rate)),
        None => (None, None),
    };
    Measures {
        seconds: n as f64 / rate,
        sound_seconds: sound_frames as f64 / rate,
        peak_db: db(peak),
        rms_db: db(rms),
        pitch_hz,
        brightness_hz,
        clipped,
    }
}

/// The `size` samples around the loudest stretch, or nothing for silence.
pub(crate) fn loudest_window(x: &[f64], size: usize) -> Option<&[f64]> {
    if x.len() < 64 {
        return None;
    }
    let block = 1024.min(x.len());
    let mut best = (0.0, 0usize);
    let mut at = 0;
    while at + block <= x.len() {
        let e: f64 = x[at..at + block].iter().map(|v| v * v).sum();
        if e > best.0 {
            best = (e, at);
        }
        at += block / 2;
    }
    if best.0 < 1e-12 {
        return None;
    }
    let size = size.min(x.len());
    let start = best.1.saturating_sub((size - block.min(size)) / 2).min(x.len() - size);
    Some(&x[start..start + size])
}

/// The fundamental by YIN (de Cheveigné and Kawahara, 2002), from 30 Hz to 5 kHz.
pub(crate) fn pitch(x: &[f64], rate: f64) -> Option<f64> {
    let lo = (rate / 5000.0).floor().max(2.0) as usize;
    let hi = ((rate / 30.0).ceil() as usize).min(x.len() / 2);
    if hi <= lo + 2 {
        return None;
    }
    let w = x.len() - hi;
    // d(τ) = Σ (x[j] - x[j+τ])² over j < w = Σ x[j]² + Σ x[j+τ]² - 2 Σ x[j] x[j+τ]; the last sum
    // for every τ at once by FFT, the others from running sums.
    let size = (x.len() + w).next_power_of_two();
    let (mut ar, mut ai) = (vec![0.0; size], vec![0.0; size]);
    let (mut br, mut bi) = (vec![0.0; size], vec![0.0; size]);
    ar[..x.len()].copy_from_slice(x);
    br[..w].copy_from_slice(&x[..w]);
    fft(&mut ar, &mut ai);
    fft(&mut br, &mut bi);
    // A · conj(B), conjugated, transformed and conjugated again: the inverse transform.
    for k in 0..size {
        let (re, im) = (ar[k] * br[k] + ai[k] * bi[k], ai[k] * br[k] - ar[k] * bi[k]);
        ar[k] = re;
        ai[k] = -im;
    }
    fft(&mut ar, &mut ai);
    let cross = |tau: usize| ar[tau] / size as f64;
    let mut prefix = vec![0.0; x.len() + 1];
    for (j, v) in x.iter().enumerate() {
        prefix[j + 1] = prefix[j] + v * v;
    }
    let head = prefix[w];
    let mut d = vec![0.0; hi + 1];
    for (tau, dt) in d.iter_mut().enumerate().skip(1) {
        *dt = (head + prefix[tau + w] - prefix[tau] - 2.0 * cross(tau)).max(0.0);
    }
    // Cumulative mean normalized difference.
    let mut cmnd = vec![1.0; hi + 1];
    let mut running = 0.0;
    for tau in 1..=hi {
        running += d[tau];
        cmnd[tau] = if running > 0.0 { d[tau] * tau as f64 / running } else { 1.0 };
    }
    let mut tau = lo;
    let found = loop {
        if tau >= hi {
            break None;
        }
        if cmnd[tau] < 0.12 {
            while tau + 1 < hi && cmnd[tau + 1] < cmnd[tau] {
                tau += 1;
            }
            break Some(tau);
        }
        tau += 1;
    }?;
    // Between samples: the parabola through the dip.
    let (a, b, c) = (cmnd[found - 1], cmnd[found], cmnd[found + 1]);
    let shift = if (a - 2.0 * b + c).abs() > 1e-12 { 0.5 * (a - c) / (a - 2.0 * b + c) } else { 0.0 };
    Some(rate / (found as f64 + shift.clamp(-1.0, 1.0)))
}

/// The pitch of a stretch, if it has one clearly (YIN, 30 Hz to 5 kHz).
pub fn pitch_of(x: &[f64], rate: f64) -> Option<f64> {
    pitch(x, rate)
}

/// The spectral centroid of a Hann-windowed stretch.
pub(crate) fn brightness(x: &[f64], rate: f64) -> Option<f64> {
    let n = x.len().next_power_of_two() / if x.len().is_power_of_two() { 1 } else { 2 };
    if n < 64 {
        return None;
    }
    let mut re: Vec<f64> = (0..n).map(|i| x[i] * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos())).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    let (mut weighted, mut total) = (0.0, 0.0);
    for k in 1..n / 2 {
        let mag = (re[k] * re[k] + im[k] * im[k]).sqrt();
        weighted += mag * k as f64 * rate / n as f64;
        total += mag;
    }
    (total > 1e-9).then(|| weighted / total)
}

/// In place, radix 2 (the length is a power of two).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (a, b) = (start + k, start + k + len / 2);
                let (xr, xi) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        len <<= 1;
    }
}

fn number(v: f64, digits: usize) -> String {
    if v.is_finite() {
        format!("{v:.digits$}")
    } else {
        "-inf".into()
    }
}

impl Measures {
    pub fn text(&self) -> String {
        let mut out = String::new();
        out += &format!("length      {} s (sound until {} s)\n", number(self.seconds, 3), number(self.sound_seconds, 3));
        out += &format!("peak        {} dB\n", number(self.peak_db, 1));
        out += &format!("level       {} dB (rms)\n", number(self.rms_db, 1));
        match self.pitch_hz {
            Some(hz) => out += &format!("pitch       {} Hz ({})\n", number(hz, 2), note_name(69.0 + 12.0 * (hz / 440.0).log2())),
            None => out += "pitch       none clear\n",
        }
        match self.brightness_hz {
            Some(hz) => out += &format!("brightness  {} Hz\n", number(hz, 0)),
            None => out += "brightness  none (silence)\n",
        }
        if self.clipped > 0 {
            out += &format!("clipped     {} samples above full scale\n", self.clipped);
        }
        out
    }

    pub fn json(&self) -> String {
        let n = |v: f64| if v.is_finite() { format!("{v:.4}") } else { "null".into() };
        let o = |v: Option<f64>| v.map(n).unwrap_or_else(|| "null".into());
        format!(
            "{{\"seconds\": {}, \"sound_seconds\": {}, \"peak_db\": {}, \"rms_db\": {}, \"pitch_hz\": {}, \"note\": {}, \"brightness_hz\": {}, \"clipped\": {}}}",
            n(self.seconds),
            n(self.sound_seconds),
            n(self.peak_db),
            n(self.rms_db),
            o(self.pitch_hz),
            self.pitch_hz.map(|hz| format!("\"{}\"", note_name(69.0 + 12.0 * (hz / 440.0).log2()))).unwrap_or_else(|| "null".into()),
            o(self.brightness_hz),
            self.clipped
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, seconds: f64, gain: f64) -> Rendered {
        let rate = 48000;
        let n = (seconds * rate as f64) as usize;
        let s: Vec<f32> = (0..n).map(|i| (gain * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32).collect();
        Rendered::sound(s.clone(), s, rate)
    }

    #[test]
    fn a_sine_is_measured_as_it_is() {
        let m = measure(&sine(220.0, 1.0, 0.5));
        assert!((m.peak_db - -6.02).abs() < 0.05, "{}", m.peak_db);
        assert!((m.rms_db - -9.03).abs() < 0.05, "{}", m.rms_db);
        assert!((m.pitch_hz.unwrap() - 220.0).abs() < 0.5, "{:?}", m.pitch_hz);
        assert!((m.brightness_hz.unwrap() - 220.0).abs() < 40.0, "{:?}", m.brightness_hz);
        assert_eq!(m.clipped, 0);
        assert!((m.sound_seconds - 1.0).abs() < 0.01);
        assert!(m.text().contains("A3"));
        for hz in [55.0, 440.0, 1760.0] {
            assert!((measure(&sine(hz, 0.5, 0.8)).pitch_hz.unwrap() / hz - 1.0).abs() < 0.005);
        }
    }

    #[test]
    fn noise_has_no_pitch_and_silence_nothing() {
        let mut x = 1u64;
        let s: Vec<f32> = (0..48000)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                ((x >> 33) as f64 / (1u64 << 31) as f64 - 1.0) as f32 * 0.5
            })
            .collect();
        let m = measure(&Rendered::sound(s.clone(), s, 48000));
        assert!(m.pitch_hz.is_none(), "{:?}", m.pitch_hz);
        assert!(m.brightness_hz.unwrap() > 5000.0);
        let quiet = measure(&Rendered::sound(vec![0.0; 4800], vec![0.0; 4800], 48000));
        assert_eq!(quiet.peak_db, f64::NEG_INFINITY);
        assert!(quiet.pitch_hz.is_none() && quiet.brightness_hz.is_none());
        assert!(quiet.json().contains("\"peak_db\": null"));
    }
}
