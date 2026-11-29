//! Tools over the files: edits that are not instruments or commands, done once, offline. On a
//! take (a WAV file): normalize, reverse, cut, remove, fade, gain (the Sounds page's editing does
//! the same, on a part of a take). On a pattern: quantize.

/// Scales a sound so that its peak is `peak_db` (0 dB is full scale). Silence stays silence.
pub fn normalize(left: &mut [f32], right: &mut [f32], peak_db: f64) -> f64 {
    let peak = left.iter().chain(right.iter()).fold(0f32, |m, v| m.max(v.abs())) as f64;
    if peak <= 0.0 {
        return 1.0;
    }
    let gain = 10f64.powf(peak_db / 20.0) / peak;
    for v in left.iter_mut().chain(right.iter_mut()) {
        *v = (*v as f64 * gain) as f32;
    }
    gain
}

pub fn reverse(left: &mut [f32], right: &mut [f32]) {
    left.reverse();
    right.reverse();
}

/// The part from `from` to `to` seconds (to the end when `None`), with 5 ms fades at its edges
/// so that it does not click.
pub fn cut(left: &[f32], right: &[f32], rate: u32, from: f64, to: Option<f64>) -> Result<(Vec<f32>, Vec<f32>), String> {
    let n = left.len();
    let a = (from * rate as f64).round() as usize;
    let b = to.map(|t| (t * rate as f64).round() as usize).unwrap_or(n).min(n);
    if a >= b {
        return Err(format!(
            "nothing to keep: from {from} s to {} s (the take is {:.3} s)",
            to.unwrap_or(n as f64 / rate as f64),
            n as f64 / rate as f64
        ));
    }
    Ok(keep(left, right, rate, a, b))
}

/// The samples from `a` to `b` kept, with 5 ms fades at the edges that were cut.
pub fn keep(left: &[f32], right: &[f32], rate: u32, a: usize, b: usize) -> (Vec<f32>, Vec<f32>) {
    let n = left.len();
    let (a, b) = (a.min(n), b.min(n));
    let (mut l, mut r) = (left[a..b].to_vec(), right[a..b].to_vec());
    let fade = ((0.005 * rate as f64) as usize).min((b - a) / 2);
    for i in 0..fade {
        let g = i as f32 / fade as f32;
        let k = l.len() - 1 - i;
        if a > 0 {
            l[i] *= g;
            r[i] *= g;
        }
        if b < n {
            l[k] *= g;
            r[k] *= g;
        }
    }
    (l, r)
}

/// The part from `from` to `to` seconds taken out, what was on either side joined (with 5 ms
/// fades at the join, so that it does not click).
pub fn remove(left: &[f32], right: &[f32], rate: u32, from: f64, to: f64) -> Result<(Vec<f32>, Vec<f32>), String> {
    let n = left.len();
    let a = ((from * rate as f64).round().max(0.0) as usize).min(n);
    let b = ((to * rate as f64).round().max(0.0) as usize).min(n);
    if a >= b {
        return Err(format!("nothing to take out: from {from} s to {to} s (the take is {:.3} s)", n as f64 / rate as f64));
    }
    if a == 0 && b == n {
        return Err("that is the whole take: nothing would be left".into());
    }
    Ok(take_out(left, right, rate, a, b))
}

/// The samples from `a` to `b` taken out, with 5 ms fades on either side of the join.
pub fn take_out(left: &[f32], right: &[f32], rate: u32, a: usize, b: usize) -> (Vec<f32>, Vec<f32>) {
    let n = left.len();
    let (a, b) = (a.min(n), b.min(n).max(a.min(n)));
    let (mut l, mut r) = ([&left[..a], &left[b..]].concat(), [&right[..a], &right[b..]].concat());
    let fade = (0.005 * rate as f64) as usize;
    let (before, after) = (fade.min(a), fade.min(n - b));
    for i in 0..before {
        let g = i as f32 / before as f32;
        l[a - 1 - i] *= g;
        r[a - 1 - i] *= g;
    }
    for i in 0..after {
        let g = i as f32 / after as f32;
        l[a + i] *= g;
        r[a + i] *= g;
    }
    (l, r)
}

/// The samples from `a` to `b` (a range of the take) faded in (`rising`: from silence to the
/// sound) or out, in a straight line.
pub fn fade(left: &mut [f32], right: &mut [f32], a: usize, b: usize, rising: bool) {
    let (a, b) = (a.min(left.len()), b.min(left.len()));
    let n = b.saturating_sub(a);
    for i in 0..n {
        let g = if rising { i as f32 / n as f32 } else { 1.0 - (i + 1) as f32 / n as f32 };
        left[a + i] *= g;
        right[a + i] *= g;
    }
}

/// The samples from `a` to `b` made `db` louder (quieter when below 0).
pub fn gain(left: &mut [f32], right: &mut [f32], a: usize, b: usize, db: f64) {
    let g = 10f64.powf(db / 20.0);
    let (a, b) = (a.min(left.len()), b.min(left.len()));
    for v in left[a..b].iter_mut().chain(right[a..b].iter_mut()) {
        *v = (*v as f64 * g) as f32;
    }
}

/// A beat count as a pattern writes it: no more decimals than it needs.
pub fn beats(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// Moves each command of a pattern's text to the nearest multiple of `grid` beats (`strength` 1),
/// or part of the way there. The rest of each line is left as it is. Gives the new text and how
/// many commands moved.
pub fn quantize(text: &str, grid: f64, strength: f64) -> (String, usize) {
    let mut moved = 0;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let start = line.len() - line.trim_start().len();
        let end = line[start..].find(char::is_whitespace).map(|e| start + e).unwrap_or(line.trim_end().len().max(start));
        let word = &line[start..end];
        match word.parse::<f64>() {
            Ok(t) if !word.starts_with('#') && t.is_finite() => {
                let target = (t / grid).round() * grid;
                let new = t + (target - t) * strength;
                if (new - t).abs() > 1e-9 {
                    moved += 1;
                    out.push_str(&line[..start]);
                    let text = beats(new);
                    out.push_str(&text);
                    // (keep the columns lined up when the new time is shorter)
                    let pad = word.len().saturating_sub(text.len());
                    let rest = &line[end..];
                    if pad > 0 && rest.starts_with(char::is_whitespace) {
                        out.push_str(&" ".repeat(pad));
                    }
                    out.push_str(rest);
                } else {
                    out.push_str(line);
                }
            }
            _ => out.push_str(line),
        }
    }
    (out, moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_reverse_cut() {
        let (mut l, mut r) = (vec![0.1f32, -0.25, 0.2], vec![0.0f32, 0.05, -0.1]);
        let g = normalize(&mut l, &mut r, 0.0);
        assert!((g - 4.0).abs() < 1e-9 && (l[1] + 1.0).abs() < 1e-6);
        reverse(&mut l, &mut r);
        assert!((l[0] - 0.8).abs() < 1e-6 && (r[2] - 0.0).abs() < 1e-9);
        let one: Vec<f32> = vec![1.0; 48000];
        let (cl, _) = cut(&one, &one, 48000, 0.25, Some(0.75)).unwrap();
        assert_eq!(cl.len(), 24000);
        assert_eq!(cl[0], 0.0); // faded in
        assert_eq!(cl[12000], 1.0);
        assert!(cut(&one, &one, 48000, 0.5, Some(0.25)).is_err());
        let (whole, _) = cut(&one, &one, 48000, 0.0, None).unwrap();
        assert_eq!(whole, one); // (nothing cut: no fades)
    }

    #[test]
    fn quantize_moves_times_and_nothing_else() {
        let text = "# a groove\nlength 4\n0.02 kick note C2   # early\n1.1  kick note C2 vel 0.7\n2.49 hat note C5\n\n3 kick note C2\n";
        let (new, moved) = quantize(text, 0.5, 1.0);
        assert_eq!(moved, 3);
        assert_eq!(
            new,
            "# a groove\nlength 4\n0    kick note C2   # early\n1    kick note C2 vel 0.7\n2.5  hat note C5\n\n3 kick note C2\n"
        );
        let (half, _) = quantize("1.2 kick note C2\n", 1.0, 0.5);
        assert_eq!(half, "1.1 kick note C2\n");
        assert_eq!(beats(0.1 + 0.2), "0.3");
        assert_eq!(beats(-0.0), "0");
    }
}
