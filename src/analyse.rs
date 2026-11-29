//! A sound looked at closer than `measure`'s summary: its partials (the strongest frequencies,
//! for tuning a sound and catching an octave off), how long it takes to fall 20, 40 and 60 dB
//! after its loudest (for tails and reverbs), its energy by octave band, and its samples as
//! numbers (for an AI that can only read text). Each as text, or as JSON.

use crate::engine::Rendered;
use crate::lang::dsp::Fft;

/// Both sides as one.
fn mono(r: &Rendered) -> Vec<f64> {
    r.left.iter().zip(&r.right).map(|(&l, &r)| 0.5 * (l as f64 + r as f64)).collect()
}

/// The level, every 5 ms (each over 10 ms), as power.
fn envelope(r: &Rendered) -> (Vec<f64>, f64) {
    let (win, hop) = ((0.010 * r.rate as f64) as usize, (0.005 * r.rate as f64).max(1.0) as usize);
    let n = r.left.len();
    let mut out = Vec::new();
    let mut a = 0;
    while a < n {
        let b = (a + win).min(n);
        let p = (a..b).map(|i| 0.5 * ((r.left[i] as f64).powi(2) + (r.right[i] as f64).powi(2))).sum::<f64>() / (b - a).max(1) as f64;
        out.push(p);
        a += hop;
    }
    (out, hop as f64 / r.rate as f64)
}

fn db(power: f64) -> f64 {
    10.0 * power.max(1e-20).log10()
}

/// The note nearest a frequency, as `A4 +12 cents`.
fn note(hz: f64) -> String {
    crate::score::note_name(69.0 + 12.0 * (hz / 440.0).log2())
}

/// A partial: its frequency and its level (dB from the strongest).
#[derive(Debug, Clone, PartialEq)]
pub struct Partial {
    pub hz: f64,
    pub db: f64,
}

/// The strongest frequencies (16 at most, within 60 dB of the strongest), lowest first, over a
/// window from where the sound is loudest: where it starts, and the window's length in seconds.
pub fn partials(r: &Rendered) -> (Vec<Partial>, f64, f64) {
    let x = mono(r);
    let rate = r.rate as f64;
    let (env, step) = envelope(r);
    let loudest = env.iter().enumerate().fold((0, 0.0), |m, (i, &p)| if p > m.1 { (i, p) } else { m }).0;
    let n = 32768usize.min(x.len().next_power_of_two()).max(4096);
    let start = ((loudest as f64 * step * rate) as usize).min(x.len().saturating_sub(n));
    let mut data: Vec<(f64, f64)> = (0..n)
        .map(|i| {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            (x.get(start + i).copied().unwrap_or(0.0) * w, 0.0)
        })
        .collect();
    Fft::new(n).run(&mut data, false);
    let mag: Vec<f64> = data[..n / 2].iter().map(|(re, im)| re * re + im * im).collect();
    let top = mag.iter().cloned().fold(0.0, f64::max);
    if top <= 0.0 {
        return (Vec::new(), start as f64 / rate, n as f64 / rate);
    }
    let floor = top * 1e-6; // (60 dB down)
    let mut peaks: Vec<Partial> = (2..mag.len() - 1)
        .filter(|&k| mag[k] > floor && mag[k] > mag[k - 1] && mag[k] >= mag[k + 1])
        .map(|k| {
            // Between bins, by a parabola through the three around the peak (in dB).
            let (a, b, c) = (db(mag[k - 1]), db(mag[k]), db(mag[k + 1]));
            let d = 0.5 * (a - c) / (a - 2.0 * b + c);
            let d = if d.is_finite() { d.clamp(-0.5, 0.5) } else { 0.0 };
            Partial { hz: (k as f64 + d) * rate / n as f64, db: b - 0.25 * (a - c) * d - db(top) }
        })
        .collect();
    peaks.sort_by(|a, b| b.db.total_cmp(&a.db));
    peaks.truncate(16);
    // (from the strongest, as found between bins)
    let strongest = peaks.first().map(|p| p.db).unwrap_or(0.0);
    peaks.iter_mut().for_each(|p| p.db -= strongest);
    peaks.sort_by(|a, b| a.hz.total_cmp(&b.hz));
    (peaks, start as f64 / rate, n as f64 / rate)
}

pub fn partials_text(r: &Rendered) -> String {
    let (peaks, from, long) = partials(r);
    let mut out = format!("partials, from {from:.3} s (where it is loudest), over {long:.2} s:\n");
    out.push_str("      Hz       dB  note               × lowest\n");
    let lowest = peaks.first().map(|p| p.hz).unwrap_or(1.0);
    for p in &peaks {
        out.push_str(&format!("{:>9.2}  {:>6.1}  {:<17}  {:>7.3}\n", p.hz, p.db, note(p.hz), p.hz / lowest));
    }
    if peaks.is_empty() {
        out.push_str("(silence)\n");
    }
    out
}

pub fn partials_json(r: &Rendered) -> String {
    let (peaks, from, long) = partials(r);
    let list: Vec<String> = peaks.iter().map(|p| format!("{{\"hz\": {:.3}, \"db\": {:.2}}}", p.hz, p.db)).collect();
    format!("{{\"from\": {from:.4}, \"seconds\": {long:.4}, \"partials\": [{}]}}", list.join(", "))
}

/// How the level goes: when it is loudest, how long it took to get there (from 60 dB below), and
/// how long after that until it was last above 20, 40 and 60 dB below (none: not by the end).
#[derive(Debug, Clone, PartialEq)]
pub struct Decay {
    pub peak_at: f64,
    pub peak_db: f64,
    pub attack: f64,
    pub falls: [Option<f64>; 3],
}

pub fn decay(r: &Rendered) -> Decay {
    let (env, step) = envelope(r);
    let (top_i, top) = env.iter().enumerate().fold((0, 0.0), |m, (i, &p)| if p > m.1 { (i, p) } else { m });
    let below = |x: f64| top * 10f64.powf(-x / 10.0);
    let start = env[..=top_i.min(env.len().saturating_sub(1))].iter().position(|&p| p >= below(60.0)).unwrap_or(top_i);
    let falls = [20.0, 40.0, 60.0].map(|x| {
        let last = env.iter().rposition(|&p| p >= below(x))?;
        (last + 1 < env.len()).then(|| (last + 1 - top_i) as f64 * step)
    });
    Decay { peak_at: top_i as f64 * step, peak_db: db(top), attack: (top_i - start) as f64 * step, falls }
}

pub fn decay_text(r: &Rendered) -> String {
    let d = decay(r);
    let length = r.left.len() as f64 / r.rate as f64;
    let mut out = format!("loudest at {:.3} s ({:.1} dB), {:.3} s after it began\n", d.peak_at, d.peak_db, d.attack);
    for (x, t) in [20, 40, 60].iter().zip(d.falls) {
        match t {
            Some(t) => out.push_str(&format!("down {x} dB   {t:.3} s after the loudest\n")),
            None => out.push_str(&format!("down {x} dB   not by its end ({length:.3} s)\n")),
        }
    }
    out
}

pub fn decay_json(r: &Rendered) -> String {
    let d = decay(r);
    let f = |t: Option<f64>| t.map(|t| format!("{t:.4}")).unwrap_or_else(|| "null".into());
    format!(
        "{{\"peak_at\": {:.4}, \"peak_db\": {:.2}, \"attack\": {:.4}, \"down_20\": {}, \"down_40\": {}, \"down_60\": {}}}",
        d.peak_at,
        d.peak_db,
        d.attack,
        f(d.falls[0]),
        f(d.falls[1]),
        f(d.falls[2])
    )
}

/// The octave bands: their middles in Hz.
pub const BANDS: [f64; 10] = [31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];

/// Each octave band's share of the energy, in dB (0 dB would be all of it).
pub fn bands(r: &Rendered) -> Vec<(f64, f64)> {
    let x = mono(r);
    let n = 4096;
    let fft = Fft::new(n);
    let mut power = vec![0.0; n / 2];
    let mut a = 0;
    loop {
        let mut data: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
                (x.get(a + i).copied().unwrap_or(0.0) * w, 0.0)
            })
            .collect();
        fft.run(&mut data, false);
        for (p, (re, im)) in power.iter_mut().zip(&data) {
            *p += re * re + im * im;
        }
        a += n / 2;
        if a >= x.len() {
            break;
        }
    }
    let hz = |k: usize| k as f64 * r.rate as f64 / n as f64;
    let total: f64 = power[1..].iter().sum();
    BANDS
        .iter()
        .map(|&c| {
            let (lo, hi) = (c / 2f64.sqrt(), c * 2f64.sqrt());
            let e: f64 = power.iter().enumerate().filter(|(k, _)| hz(*k) >= lo && hz(*k) < hi).map(|(_, p)| p).sum();
            (c, db(e / total.max(1e-30)))
        })
        .collect()
}

pub fn bands_text(r: &Rendered) -> String {
    let mut out = String::from("   band     share\n");
    for (c, d) in bands(r) {
        let label = if c >= 1000.0 { format!("{} kHz", c / 1000.0) } else { format!("{c} Hz") };
        out.push_str(&format!("{label:>8}  {:>6.1} dB\n", d.max(-120.0)));
    }
    out
}

pub fn bands_json(r: &Rendered) -> String {
    let list: Vec<String> = bands(r).iter().map(|(c, d)| format!("{{\"hz\": {c}, \"db\": {:.2}}}", d.max(-120.0))).collect();
    format!("[{}]", list.join(", "))
}

/// The most samples given as numbers at once.
pub const MOST_SAMPLES: usize = 20000;

/// The samples from `from` to `to` seconds: each frame's number, then left and right.
pub fn samples(r: &Rendered, from: f64, to: f64, json: bool) -> Result<String, String> {
    let rate = r.rate as f64;
    let a = (from.max(0.0) * rate).round() as usize;
    let b = ((to * rate).round() as usize).min(r.left.len());
    if b <= a {
        return Err(format!("no samples from {from} s to {to} s (it lasts {:.3} s)", r.left.len() as f64 / rate));
    }
    if b - a > MOST_SAMPLES {
        return Err(format!("{} samples from {from} s to {to} s: {MOST_SAMPLES} at most at once (a shorter stretch)", b - a));
    }
    if json {
        let l: Vec<String> = (a..b).map(|i| format!("{}", r.left[i])).collect();
        let rr: Vec<String> = (a..b).map(|i| format!("{}", r.right[i])).collect();
        return Ok(format!("{{\"rate\": {}, \"first\": {a}, \"left\": [{}], \"right\": [{}]}}", r.rate, l.join(", "), rr.join(", ")));
    }
    let mut out = format!("{} samples a second; frame, left, right:\n", r.rate);
    for i in a..b {
        out.push_str(&format!("{i} {:.7} {:.7}\n", r.left[i], r.right[i]));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(f: impl Fn(f64) -> f64, seconds: f64) -> Rendered {
        let n = (seconds * 48000.0) as usize;
        let x: Vec<f32> = (0..n).map(|i| f(i as f64 / 48000.0) as f32).collect();
        Rendered::sound(x.clone(), x, 48000)
    }

    #[test]
    fn partials_are_found() {
        // 220 Hz, and a quieter partial at 2.76 times it (as a bar's).
        let r = sound(|t| (std::f64::consts::TAU * 220.0 * t).sin() + 0.25 * (std::f64::consts::TAU * 607.2 * t).sin(), 1.0);
        let (p, _, _) = partials(&r);
        assert_eq!(p.len(), 2, "{p:?}");
        assert!((p[0].hz - 220.0).abs() < 0.5 && p[0].db.abs() < 0.5, "{p:?}");
        assert!((p[1].hz - 607.2).abs() < 0.5 && (p[1].db + 12.04).abs() < 0.5, "{p:?}");
    }

    #[test]
    fn a_decay_is_timed() {
        // Loud at once, then down 60 dB a second (an exponential tail), over two seconds.
        let r = sound(|t| (std::f64::consts::TAU * 440.0 * t).sin() * 10f64.powf(-3.0 * t), 2.0);
        let d = decay(&r);
        assert!(d.peak_at < 0.02, "{d:?}");
        for (want, got) in [0.333, 0.667, 1.0].iter().zip(d.falls) {
            assert!((got.unwrap() - want).abs() < 0.02, "{d:?}");
        }
        // One that never falls 60 dB by its end.
        let r = sound(|t| (std::f64::consts::TAU * 440.0 * t).sin() * 10f64.powf(-0.5 * t), 1.0);
        assert_eq!(decay(&r).falls[2], None);
    }

    #[test]
    fn bands_and_samples() {
        let r = sound(|t| (std::f64::consts::TAU * 1000.0 * t).sin(), 0.5);
        let b = bands(&r);
        let loudest = b.iter().max_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
        assert_eq!(loudest.0, 1000.0);
        assert!(loudest.1 > -0.5, "{b:?}");
        let s = samples(&r, 0.0, 0.0001, false).unwrap();
        assert_eq!(s.lines().count(), 1 + 5);
        assert!(samples(&r, 0.0, 1.0, false).unwrap_err().contains("at most"));
    }
}
