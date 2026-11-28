//! Listening over time, for whoever made the sound to check it: how it goes beat by beat, the
//! notes heard in it, and how it differs from another version.

use crate::engine::Rendered;
use crate::measure::{brightness, db, loudest_window, pitch};
use crate::score::note_name;

fn mono(r: &Rendered, from: usize, to: usize) -> Vec<f64> {
    (from..to.min(r.left.len())).map(|i| 0.5 * (r.left[i] as f64 + r.right[i] as f64)).collect()
}

fn rms(x: &[f64]) -> f64 {
    if x.is_empty() {
        0.0
    } else {
        (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
    }
}

fn note_of(hz: f64) -> String {
    note_name(69.0 + 12.0 * (hz / 440.0).log2())
}

fn number(v: f64, digits: usize) -> String {
    if v.is_finite() {
        format!("{v:.digits$}")
    } else {
        "-inf".into()
    }
}

fn json_number(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.4}")
    } else {
        "null".into()
    }
}

/// One stretch of the sound: from `beat`, `beats` long.
#[derive(Debug, Clone, PartialEq)]
pub struct Stretch {
    pub beat: f64,
    pub seconds: f64,
    pub peak_db: f64,
    pub rms_db: f64,
    pub brightness_hz: Option<f64>,
    pub pitch_hz: Option<f64>,
}

/// The sound in stretches of `beats`, from its start to its end (tail included).
pub fn over(r: &Rendered, beats: f64) -> Vec<Stretch> {
    let rate = r.rate as f64;
    let mut out = Vec::new();
    let mut k = 0.0;
    loop {
        let (a, b) = (r.frame_at(k * beats), r.frame_at((k + 1.0) * beats));
        if a >= r.left.len() || b <= a {
            break;
        }
        let x = mono(r, a, b);
        let peak = (a..b.min(r.left.len())).map(|i| r.left[i].abs().max(r.right[i].abs()) as f64).fold(0.0, f64::max);
        let window = loudest_window(&x, 4096);
        out.push(Stretch {
            beat: k * beats,
            seconds: a as f64 / rate,
            peak_db: db(peak),
            rms_db: db(rms(&x)),
            brightness_hz: window.and_then(|w| brightness(w, rate)),
            pitch_hz: window.and_then(|w| pitch(w, rate)),
        });
        k += 1.0;
    }
    out
}

pub fn over_text(rows: &[Stretch]) -> String {
    let mut out = String::from("beat      time      peak dB  level dB  brightness  pitch\n");
    for s in rows {
        out += &format!(
            "{:<9} {:<9} {:>7}  {:>8}  {:>10}  {}\n",
            number(s.beat, 2),
            format!("{} s", number(s.seconds, 2)),
            number(s.peak_db, 1),
            number(s.rms_db, 1),
            s.brightness_hz.map(|h| format!("{h:.0} Hz")).unwrap_or_else(|| "-".into()),
            s.pitch_hz.map(|h| format!("{} ({h:.1} Hz)", note_of(h))).unwrap_or_else(|| "-".into()),
        );
    }
    out
}

pub fn over_json(rows: &[Stretch]) -> String {
    let items: Vec<String> = rows
        .iter()
        .map(|s| {
            format!(
                "{{\"beat\": {}, \"seconds\": {}, \"peak_db\": {}, \"rms_db\": {}, \"brightness_hz\": {}, \"pitch_hz\": {}}}",
                json_number(s.beat),
                json_number(s.seconds),
                json_number(s.peak_db),
                json_number(s.rms_db),
                s.brightness_hz.map(json_number).unwrap_or_else(|| "null".into()),
                s.pitch_hz.map(json_number).unwrap_or_else(|| "null".into()),
            )
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// A note heard: where it starts, its pitch (none for a drum), how loud, how long.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub beat: f64,
    pub seconds: f64,
    pub pitch_hz: Option<f64>,
    pub level_db: f64,
    pub beats: f64,
}

/// The notes heard, one after another: each starts where the sound rises sharply (6 dB within
/// 50 ms, above -50 dB) or where its pitch moves by more than half a semitone and stays there
/// (placed to about 10 ms), and ends at the next start or where it has faded 30 dB. One note at
/// a time: a chord is heard as one sound, and the same note played again without a dip in
/// between is not heard again.
pub fn notes(r: &Rendered) -> Vec<Heard> {
    let rate = r.rate as f64;
    let hop = (rate / 100.0) as usize; // 10 ms
    let n = r.left.len() / hop;
    // The level over 40 ms (a low note's whole cycle, down to 25 Hz), every 10 ms; and over each
    // 10 ms alone, to place an attack exactly.
    let short: Vec<f64> = (0..n).map(|i| db(rms(&mono(r, i * hop, (i + 1) * hop)))).collect();
    let energy: Vec<f64> = (0..n).map(|i| db(rms(&mono(r, (i + 1).saturating_sub(4) * hop, (i + 1) * hop)))).collect();
    let mut starts: Vec<usize> = Vec::new();
    for i in 0..n {
        let before = if i == 0 { f64::NEG_INFINITY } else { energy[i.saturating_sub(5)..i].iter().cloned().fold(f64::INFINITY, f64::min) };
        if energy[i] > -50.0 && energy[i] - before >= 6.0 {
            // Where in the last 40 ms it rose: the first 10 ms already near its new level.
            let attack = (i.saturating_sub(3)..=i).find(|&j| short[j] > energy[i] - 10.0).unwrap_or(i);
            if starts.last().is_none_or(|&s| attack >= s + 5) {
                starts.push(attack);
            }
        }
    }
    // Within each stretch the sound is up, where the pitch moves and stays moved.
    let window = 4096.min(r.left.len());
    let note_at = |h: usize, until: usize| -> Option<f64> {
        let (from, to) = (h * hop, (h * hop + window).min(until * hop));
        if to < from + 3072 {
            return None;
        }
        pitch(&mono(r, from, to), rate).map(|hz| 69.0 + 12.0 * (hz / 440.0).log2())
    };
    let mut all = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        all.push(s);
        let next = starts.get(k + 1).copied().unwrap_or(n);
        let mut current = None;
        let mut moved: Option<(usize, f64)> = None;
        let mut h = s + 3;
        while h < next {
            match (note_at(h, next), current) {
                (Some(m), None) => current = Some(m),
                (Some(m), Some(c)) if (m - c).abs() > 0.5 => match moved {
                    Some((at, first)) if (m - first).abs() <= 0.5 => {
                        // The first window to hear the new pitch starts 0 to 20 ms before the
                        // change (measured from 41 Hz to 440 Hz): look for it 10 ms at a time.
                        let first_new = (at.saturating_sub(8).max(s + 1)..=at)
                            .find(|&j| note_at(j, next).is_some_and(|q| (q - m).abs() <= 0.5))
                            .unwrap_or(at);
                        all.push(first_new + 1);
                        current = Some(m);
                        moved = None;
                    }
                    _ => moved = Some((h, m)),
                },
                _ => moved = None,
            }
            h += 4;
        }
    }
    all.sort();
    all.dedup();
    let starts = all;
    let mut out = Vec::new();
    for (k, &s) in starts.iter().enumerate() {
        let next = starts.get(k + 1).copied().unwrap_or(n);
        let loudest = energy[s..next].iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let end = (s..next).find(|&i| i > s && energy[i] < loudest - 30.0).unwrap_or(next);
        // The pitch a little after the attack, where the note has settled.
        let from = (s + 3).min(end) * hop;
        let to = (end * hop).min(from + 4096);
        let x = mono(r, from, to);
        let pitch_hz = if x.len() >= 1024 { pitch(&x, rate) } else { None };
        out.push(Heard {
            beat: r.beat_at(s * hop),
            seconds: (s * hop) as f64 / rate,
            pitch_hz,
            level_db: loudest,
            beats: r.beat_at(end * hop) - r.beat_at(s * hop),
        });
    }
    out
}

pub fn notes_text(notes: &[Heard]) -> String {
    let mut out = String::from("beat      time      note                       level dB  beats\n");
    for h in notes {
        out += &format!(
            "{:<9} {:<9} {:<26} {:>8}  {}\n",
            number(h.beat, 2),
            format!("{} s", number(h.seconds, 2)),
            h.pitch_hz.map(|hz| format!("{} ({hz:.1} Hz)", note_of(hz))).unwrap_or_else(|| "- (no pitch)".into()),
            number(h.level_db, 1),
            number(h.beats, 2)
        );
    }
    if notes.is_empty() {
        out += "(nothing heard)\n";
    }
    out
}

pub fn notes_json(notes: &[Heard]) -> String {
    let items: Vec<String> = notes
        .iter()
        .map(|h| {
            format!(
                "{{\"beat\": {}, \"seconds\": {}, \"pitch_hz\": {}, \"note\": {}, \"level_db\": {}, \"beats\": {}}}",
                json_number(h.beat),
                json_number(h.seconds),
                h.pitch_hz.map(json_number).unwrap_or_else(|| "null".into()),
                h.pitch_hz.map(|hz| format!("\"{}\"", note_of(hz))).unwrap_or_else(|| "null".into()),
                json_number(h.level_db),
                json_number(h.beats),
            )
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// Where two versions of a sound differ.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub from_seconds: f64,
    pub to_seconds: f64,
    pub from_beat: f64,
    pub to_beat: f64,
    /// The level in each version over that stretch, and the level of what changed.
    pub a_db: f64,
    pub b_db: f64,
    pub change_db: f64,
    pub a_brightness: Option<f64>,
    pub b_brightness: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Comparison {
    pub same: bool,
    pub a_seconds: f64,
    pub b_seconds: f64,
    pub differences: Vec<Difference>,
}

/// Compares `a` with `b`, 10 ms at a time: a stretch differs where what changed (a - b) is above
/// -80 dB; stretches less than 100 ms apart are one. Beats are `b`'s when it has a tempo.
pub fn compare(a: &Rendered, b: &Rendered) -> Result<Comparison, String> {
    if a.rate != b.rate {
        return Err(format!("one is at {} Hz and the other at {} Hz: render them at the same rate (--rate)", a.rate, b.rate));
    }
    let rate = a.rate as f64;
    let hop = (rate / 100.0) as usize;
    let n = a.left.len().max(b.left.len());
    let at = |r: &Rendered, i: usize| (r.left.get(i).copied().unwrap_or(0.0) as f64, r.right.get(i).copied().unwrap_or(0.0) as f64);
    let same = a.left.len() == b.left.len() && a.left == b.left && a.right == b.right;
    let hops = n.div_ceil(hop);
    let mut differs = vec![false; hops];
    for (h, d) in differs.iter_mut().enumerate() {
        let mut e = 0.0;
        let mut count = 0;
        for i in h * hop..((h + 1) * hop).min(n) {
            let ((al, ar), (bl, br)) = (at(a, i), at(b, i));
            e += 0.5 * ((al - bl).powi(2) + (ar - br).powi(2));
            count += 1;
        }
        *d = count > 0 && (e / count as f64).sqrt() > 1e-4;
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (h, &d) in differs.iter().enumerate() {
        if !d {
            continue;
        }
        match ranges.last_mut() {
            Some((_, end)) if h <= *end + 10 => *end = h + 1,
            _ => ranges.push((h, h + 1)),
        }
    }
    let differences = ranges
        .into_iter()
        .map(|(h0, h1)| {
            let (f0, f1) = (h0 * hop, (h1 * hop).min(n));
            let xa = mono(a, f0, f1);
            let xb = mono(b, f0, f1);
            let change: Vec<f64> = (f0..f1).map(|i| 0.5 * ((at(a, i).0 - at(b, i).0) + (at(a, i).1 - at(b, i).1))).collect();
            Difference {
                from_seconds: f0 as f64 / rate,
                to_seconds: f1 as f64 / rate,
                from_beat: b.beat_at(f0),
                to_beat: b.beat_at(f1),
                a_db: db(rms(&xa)),
                b_db: db(rms(&xb)),
                change_db: db(rms(&change)),
                a_brightness: loudest_window(&xa, 4096).and_then(|w| brightness(w, rate)),
                b_brightness: loudest_window(&xb, 4096).and_then(|w| brightness(w, rate)),
            }
        })
        .collect();
    Ok(Comparison { same, a_seconds: a.seconds(), b_seconds: b.seconds(), differences })
}

impl Comparison {
    pub fn text(&self, a: &str, b: &str) -> String {
        if self.same {
            return "the same, sample for sample\n".into();
        }
        let mut out = format!("{a}: {} s, {b}: {} s\n", number(self.a_seconds, 2), number(self.b_seconds, 2));
        if self.differences.is_empty() {
            out += "no difference above -80 dB\n";
            return out;
        }
        out += &format!("they differ in {} place{}:\n", self.differences.len(), if self.differences.len() == 1 { "" } else { "s" });
        for d in self.differences.iter().take(20) {
            let bright = match (d.a_brightness, d.b_brightness) {
                (Some(x), Some(y)) => format!(", brightness {x:.0} -> {y:.0} Hz"),
                _ => String::new(),
            };
            out += &format!(
                "  beats {} to {} ({} to {} s): level {} -> {} dB, the change itself {} dB{bright}\n",
                number(d.from_beat, 2),
                number(d.to_beat, 2),
                number(d.from_seconds, 2),
                number(d.to_seconds, 2),
                number(d.a_db, 1),
                number(d.b_db, 1),
                number(d.change_db, 1),
            );
        }
        if self.differences.len() > 20 {
            out += &format!("  … and {} more\n", self.differences.len() - 20);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, parts: &[(f64, f64, f64)]) -> Rendered {
        // (seconds, hz, gain), one after another, each with a quick attack.
        let mut s = Vec::new();
        for &(secs, hz, gain) in parts {
            let n = (secs * rate as f64) as usize;
            for i in 0..n {
                let t = i as f64 / rate as f64;
                let env = (t / 0.005).min(1.0) * (1.0 - (t / secs).powi(8));
                s.push((gain * env * (std::f64::consts::TAU * hz * t).sin()) as f32);
            }
        }
        Rendered::sound(s.clone(), s, rate)
    }

    #[test]
    fn notes_one_after_another_are_heard_by_their_pitch() {
        // No dip between them: only the pitch says a new note has begun.
        let rate = 48000;
        let mut s = Vec::new();
        let mut phase = 0.0;
        for (secs, hz) in [(0.5, 110.0), (0.5, 165.0), (0.5, 82.4)] {
            for _ in 0..(secs * rate as f64) as usize {
                phase += hz / rate as f64;
                s.push((0.4 * (std::f64::consts::TAU * phase).sin()) as f32);
            }
        }
        let heard = notes(&Rendered::sound(s.clone(), s, rate));
        assert_eq!(heard.len(), 3, "{heard:?}");
        for (h, (want_s, want_hz)) in heard.iter().zip([(0.0, 110.0), (0.5, 165.0), (1.0, 82.4)]) {
            assert!((h.seconds - want_s).abs() <= 0.0101, "{heard:?}");
            assert!((h.pitch_hz.unwrap() / want_hz - 1.0).abs() < 0.01, "{heard:?}");
        }
    }

    #[test]
    fn the_notes_of_a_melody_are_heard() {
        let melody = [(0.5, 220.0, 0.5), (0.5, 0.0, 0.0), (0.25, 330.0, 0.4), (0.25, 0.0, 0.0), (0.5, 110.0, 0.6)];
        let heard = notes(&tone(48000, &melody));
        assert_eq!(heard.len(), 3, "{heard:?}");
        let hz: Vec<f64> = heard.iter().map(|h| h.pitch_hz.unwrap()).collect();
        for (got, want) in hz.iter().zip([220.0, 330.0, 110.0]) {
            assert!((got / want - 1.0).abs() < 0.01, "{hz:?}");
        }
        // At 120 bpm (a sound with no song): the starts at 0, 1 s and 1.5 s are beats 0, 2 and 3.
        let beats: Vec<f64> = heard.iter().map(|h| h.beat).collect();
        for (got, want) in beats.iter().zip([0.0, 2.0, 3.0]) {
            assert!((got - want).abs() < 0.03, "{beats:?}");
        }
        assert!(notes_text(&heard).contains("A3"));
    }

    #[test]
    fn a_sound_beat_by_beat() {
        let r = tone(48000, &[(1.0, 440.0, 0.5), (1.0, 0.0, 0.0)]);
        let rows = over(&r, 1.0); // half a second each
        assert_eq!(rows.len(), 4);
        assert!(rows[0].peak_db > -7.0 && rows[3].peak_db == f64::NEG_INFINITY);
        assert!((rows[1].pitch_hz.unwrap() - 440.0).abs() < 1.0);
        assert!(over_text(&rows).contains("A4"));
    }

    #[test]
    fn differences_are_found_where_they_are() {
        let a = tone(48000, &[(1.0, 440.0, 0.5), (1.0, 220.0, 0.5), (1.0, 440.0, 0.5)]);
        let b = tone(48000, &[(1.0, 440.0, 0.5), (1.0, 220.0, 0.25), (1.0, 440.0, 0.5)]);
        let c = compare(&a, &b).unwrap();
        assert!(!c.same);
        assert_eq!(c.differences.len(), 1, "{c:?}");
        let d = &c.differences[0];
        assert!((d.from_seconds - 1.0).abs() < 0.02 && (d.to_seconds - 2.0).abs() < 0.02, "{d:?}");
        assert!((d.a_db - d.b_db - 6.0).abs() < 0.2, "{d:?}");
        assert!(compare(&a, &a).unwrap().same);
        assert!(compare(&a, &Rendered::sound(vec![], vec![], 44100)).is_err());
    }
}
