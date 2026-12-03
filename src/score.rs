//! Patterns (`.pat` files): commands in time. One command a line:
//! `TIME TARGET VERB ...`, with the time in beats from the pattern's start.

use crate::error::{did_you_mean, Diag};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Linear,
    Exp,
    Smooth,
}

impl Shape {
    /// The value `t` (0 to 1) of the way from `from` to `to`.
    pub fn at(self, from: f64, to: f64, t: f64) -> f64 {
        match self {
            Shape::Linear => from + (to - from) * t,
            Shape::Smooth => from + (to - from) * t * t * (3.0 - 2.0 * t),
            Shape::Exp if from > 0.0 && to > 0.0 => from * (to / from).powf(t),
            Shape::Exp => from + (to - from) * t,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verb {
    /// A note: pitch as a note number (60 is C4), velocity 0..1, length in beats.
    Note {
        pitch: f64,
        vel: f64,
        len: f64,
    },
    /// Play a pattern, or start a voice of a node (for a sound: `from` seconds into it).
    Play {
        from: Option<f64>,
        len: Option<f64>,
        vel: Option<f64>,
        /// Semitones every note it plays is moved by (a pattern's, at any depth; a voice's pitch).
        transpose: f64,
    },
    /// A knob to `value`; with `beats`, a value in beats (the knob hears it in seconds, at the
    /// tempo of the moment). For a knob of choices, `choice` is the name written (`set wave saw`)
    /// and `value` its place among them, once the project has read the node.
    Set {
        knob: String,
        value: f64,
        beats: bool,
        choice: Option<String>,
    },
    /// From `from` (or where the knob is) to `to`, over `over` beats; with `beats`, values in beats.
    Ramp {
        knob: String,
        from: Option<f64>,
        to: f64,
        over: f64,
        shape: Shape,
        beats: bool,
    },
    Tempo {
        bpm: f64,
    },
    /// A named note's pitch moved `to` semitones from its own, at once or over `over` beats.
    Bend {
        to: f64,
        over: Option<f64>,
        shape: Shape,
    },
    /// A recording sent into a node that takes sound, from this time: the whole of it, as it is.
    Feed {
        path: String,
        path_col: usize,
    },
}

/// `beat` or `beats` after a value: the value is in beats.
fn is_beat(word: &str) -> bool {
    word == "beat" || word == "beats"
}

#[derive(Debug, Clone, PartialEq)]
pub struct PatEvent {
    pub line: usize,
    pub col: usize,
    pub time: f64,
    pub target: String,
    pub target_col: usize,
    pub verb: Verb,
    /// The name a note (or a voice that `play` starts) is given with `as NAME`, for commands to it.
    pub label: Option<(String, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub name: String,
    pub file: String,
    pub length: Option<f64>,
    pub events: Vec<PatEvent>,
}

pub const NOTE_VEL: f64 = 0.8;
pub const PLAY_VEL: f64 = 1.0;
pub const NOTE_LEN: f64 = 1.0;

/// The words of a line with their columns, without its comment (`#` at the start of a word).
fn words(line: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in line.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, &line[s..i]));
            }
        } else if start.is_none() {
            if c == '#' {
                return out;
            }
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push((s, &line[s..]));
    }
    out.into_iter().map(|(i, w)| (line[..i].chars().count() + 1, w)).collect()
}

/// A pitch: a note name (`C4`, `F#2`, `Bb-1`; C4 is 60) or a note number.
pub fn parse_pitch(text: &str) -> Option<f64> {
    if let Ok(v) = text.parse::<f64>() {
        return v.is_finite().then_some(v);
    }
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    let class = match letter {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let rest: String = chars.collect();
    let (shift, octave) = if let Some(o) = rest.strip_prefix('#') {
        (1, o)
    } else if let Some(o) = rest.strip_prefix('b') {
        (-1, o)
    } else {
        (0, rest.as_str())
    };
    let octave: i32 = octave.parse().ok()?;
    Some(((octave + 1) * 12 + class + shift) as f64)
}

pub fn note_name(pitch: f64) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let n = pitch.round() as i64;
    let cents = ((pitch - n as f64) * 100.0).round() as i64;
    let name = format!("{}{}", NAMES[n.rem_euclid(12) as usize], n.div_euclid(12) - 1);
    if cents == 0 {
        name
    } else {
        format!("{name} {cents:+} cents")
    }
}

pub fn parse_pattern(name: &str, file: &str, src: &str) -> Result<Pattern, Diag> {
    let mut pattern = Pattern { name: name.to_string(), file: file.to_string(), length: None, events: Vec::new() };
    for (i, line) in src.lines().enumerate() {
        let n = i + 1;
        let mut w = words(line);
        if w.is_empty() {
            continue;
        }
        // `… as NAME` at the end of a line names what it starts.
        let mut label = None;
        if w.len() >= 5 && w[w.len() - 2].1 == "as" {
            let (col, name) = w[w.len() - 1];
            label = Some((name.to_string(), col));
            w.truncate(w.len() - 2);
        }
        let err = |col: usize, msg: String| Diag::at(file, n, col, msg);
        let num = |k: usize, what: &str| -> Result<f64, Diag> {
            let Some((col, text)) = w.get(k) else {
                let col = w.last().map(|(c, t)| c + t.chars().count() + 1).unwrap_or(1);
                return Err(err(col, format!("missing {what}")));
            };
            text.parse::<f64>().ok().filter(|v| v.is_finite()).ok_or_else(|| err(*col, format!("{what} is a number, not `{text}`")))
        };
        if w[0].1 == "length" {
            if pattern.length.is_some() {
                return Err(err(w[0].0, "`length` is given twice".into()));
            }
            let len = num(1, "the pattern's length in beats")?;
            if len <= 0.0 {
                return Err(err(w[1].0, "a pattern's length is more than 0 beats".into()));
            }
            if w.len() > 2 {
                return Err(err(w[2].0, "a `length` line has only the number of beats".into()));
            }
            pattern.length = Some(len);
            continue;
        }
        let time = num(0, "the time in beats (the first word of a command)")?;
        if time < 0.0 {
            return Err(err(w[0].0, "a command's time is 0 or more beats".into()));
        }
        let Some(&(target_col, target)) = w.get(1) else {
            return Err(err(w[0].0, "a command is `TIME TARGET VERB …`, as in `0 bass note C2`: the target is missing".into()));
        };
        let Some(&(verb_col, verb)) = w.get(2) else {
            return Err(err(
                target_col,
                format!("what should `{target}` do? A verb is missing: note, play, feed, set, ramp, bend or tempo"),
            ));
        };
        // Options are `key value` pairs after the verb's own words.
        let options = |from: usize, allowed: &[&str]| -> Result<Vec<(String, f64, usize)>, Diag> {
            let mut out: Vec<(String, f64, usize)> = Vec::new();
            let mut k = from;
            while k < w.len() {
                let (col, key) = w[k];
                if !allowed.contains(&key) {
                    let hint = did_you_mean(key, allowed.iter().copied());
                    let quoted: Vec<String> = allowed.iter().map(|a| format!("`{a}`")).collect();
                    let (last, rest) = quoted.split_last().unwrap();
                    let list = if rest.is_empty() { last.clone() } else { format!("{} and {last}", rest.join(", ")) };
                    return Err(err(col, format!("`{verb}` takes {list}, not `{key}`.{hint}")));
                }
                if out.iter().any(|o| o.0 == key) {
                    return Err(err(col, format!("`{key}` is given twice")));
                }
                let value = num(k + 1, &format!("`{key}`"))?;
                out.push((key.to_string(), value, col));
                k += 2;
            }
            Ok(out)
        };
        let get = |opts: &[(String, f64, usize)], key: &str| opts.iter().find(|o| o.0 == key).map(|o| (o.1, o.2));
        let verb = match verb {
            "note" => {
                let Some(&(pcol, ptext)) = w.get(3) else {
                    return Err(err(verb_col, "a note needs its pitch, as in `note C4` or `note 60`".into()));
                };
                let pitch = parse_pitch(ptext)
                    .ok_or_else(|| err(pcol, format!("`{ptext}` is not a pitch: a note name (C4, F#2, Bb3) or a note number")))?;
                let o = options(4, &["vel", "len"])?;
                let vel = match get(&o, "vel") {
                    Some((v, c)) if !(0.0..=1.0).contains(&v) => return Err(err(c, "`vel` is from 0 to 1".into())),
                    Some((v, _)) => v,
                    None => NOTE_VEL,
                };
                let len = match get(&o, "len") {
                    Some((v, c)) if v <= 0.0 => return Err(err(c, "`len` is more than 0 beats".into())),
                    Some((v, _)) => v,
                    None => NOTE_LEN,
                };
                Verb::Note { pitch, vel, len }
            }
            "play" => {
                // (the score is flat: a pattern played again is a line of its own)
                if let Some(&(c, _)) = w.iter().skip(3).step_by(2).find(|x| x.1 == "times") {
                    return Err(err(
                        c,
                        "`times` is gone: each time it plays is a `play` line of its own, at its beat (the score is flat: each block a line)".into(),
                    ));
                }
                let o = options(3, &["from", "len", "vel", "transpose"])?;
                let from = get(&o, "from")
                    .map(|(v, c)| if v < 0.0 { Err(err(c, "`from` is 0 or more seconds".into())) } else { Ok(v) })
                    .transpose()?;
                let len = get(&o, "len")
                    .map(|(v, c)| if v <= 0.0 { Err(err(c, "`len` is more than 0 beats".into())) } else { Ok(v) })
                    .transpose()?;
                let vel = get(&o, "vel")
                    .map(|(v, c)| if !(0.0..=1.0).contains(&v) { Err(err(c, "`vel` is from 0 to 1".into())) } else { Ok(v) })
                    .transpose()?;
                let transpose = match get(&o, "transpose") {
                    Some((v, c)) if !v.is_finite() || v.abs() > 128.0 => {
                        return Err(err(c, "`transpose` is a number of semitones, -128 to 128".into()))
                    }
                    Some((v, _)) => v,
                    None => 0.0,
                };
                Verb::Play { from, len, vel, transpose }
            }
            "set" => {
                let Some(&(_, knob)) = w.get(3) else {
                    return Err(err(verb_col, "`set` needs a knob and a value, as in `set cutoff 800`".into()));
                };
                // (a word for a value: one of the knob's choices, `set wave saw`)
                let choice = w.get(4).filter(|x| x.1.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')).map(|x| x.1.to_string());
                let value = if choice.is_some() { 0.0 } else { num(4, &format!("the value for `{knob}`"))? };
                let beats = w.get(5).is_some_and(|x| is_beat(x.1));
                let k = if beats { 6 } else { 5 };
                if let Some(&(c, extra)) = w.get(k) {
                    return Err(err(c, format!("`set` takes a knob and a value (and `beat`); `{extra}` is one word too many")));
                }
                Verb::Set { knob: knob.to_string(), value, beats, choice }
            }
            "ramp" => {
                // ramp KNOB [FROM] -> TO over BEATS [shape]
                let Some(&(_, knob)) = w.get(3) else {
                    return Err(err(verb_col, "`ramp` needs a knob, as in `ramp cutoff 200 -> 2000 over 4`".into()));
                };
                let mut k = 4;
                let mut from_beats = None;
                let from = if w.get(k).map(|x| x.1) != Some("->") {
                    let v = num(k, "where the ramp starts (or `->` to start where the knob is)")?;
                    k += 1;
                    if let Some(&(c, word)) = w.get(k).filter(|x| is_beat(x.1)) {
                        from_beats = Some((c, word));
                        k += 1;
                    }
                    Some(v)
                } else {
                    None
                };
                if w.get(k).map(|x| x.1) != Some("->") {
                    let col = w.get(k).map(|x| x.0).unwrap_or(verb_col);
                    return Err(err(col, "a ramp is `ramp KNOB FROM -> TO over BEATS`: `->` is missing".into()));
                }
                let to = num(k + 1, "where the ramp ends")?;
                let beats = w.get(k + 2).is_some_and(|x| is_beat(x.1));
                if let (Some((c, word)), false) = (from_beats, beats) {
                    return Err(err(c, format!("`{word}` counts for both ends: write it after where the ramp ends")));
                }
                if beats {
                    k += 1;
                }
                if w.get(k + 2).map(|x| x.1) != Some("over") {
                    let col = w.get(k + 2).map(|x| x.0).unwrap_or(verb_col);
                    return Err(err(col, "a ramp needs `over BEATS`: how long it takes".into()));
                }
                let over = num(k + 3, "how many beats the ramp takes")?;
                if over <= 0.0 {
                    return Err(err(w[k + 3].0, "a ramp takes more than 0 beats (`set` changes a knob at once)".into()));
                }
                let shape = match w.get(k + 4) {
                    None => Shape::Linear,
                    Some((_, "linear")) => Shape::Linear,
                    Some((_, "exp")) => Shape::Exp,
                    Some((_, "smooth")) => Shape::Smooth,
                    Some((c, other)) => return Err(err(*c, format!("a ramp's shape is `linear`, `exp` or `smooth`, not `{other}`"))),
                };
                if let Some(&(c, extra)) = w.get(k + 5) {
                    return Err(err(c, format!("`{extra}` is one word too many")));
                }
                Verb::Ramp { knob: knob.to_string(), from, to, over, shape, beats }
            }
            "bend" => {
                // bend SEMITONES [over BEATS] [shape]
                let to = num(3, "how many semitones from the note's own pitch")?;
                let (over, k) = if w.get(4).map(|x| x.1) == Some("over") {
                    let over = num(5, "how many beats the bend takes")?;
                    if over <= 0.0 {
                        return Err(err(w[5].0, "a bend takes more than 0 beats (without `over`, it is at once)".into()));
                    }
                    (Some(over), 6)
                } else {
                    (None, 4)
                };
                let shape = match w.get(k) {
                    None => Shape::Linear,
                    Some((_, "linear")) if over.is_some() => Shape::Linear,
                    Some((_, "smooth")) if over.is_some() => Shape::Smooth,
                    Some((c, other)) if over.is_some() => {
                        return Err(err(*c, format!("a bend's shape is `linear` or `smooth`, not `{other}`")))
                    }
                    Some((c, other)) => return Err(err(*c, format!("`bend` takes semitones and `over BEATS`, not `{other}`"))),
                };
                if let Some(&(c, extra)) = w.get(k + 1) {
                    return Err(err(c, format!("`{extra}` is one word too many")));
                }
                Verb::Bend { to, over, shape }
            }
            "feed" => {
                // feed "sounds/x.wav": the whole recording, as it is
                let Some(&(pcol, ptext)) = w.get(3) else {
                    return Err(err(verb_col, "`feed` needs a sound file, as in `feed \"sounds/voice.wav\"`".into()));
                };
                let path = ptext.trim_matches('"');
                if path.is_empty() || !path.to_ascii_lowercase().ends_with(".wav") {
                    return Err(err(pcol, format!("`{ptext}` is not a WAV file of the song, as in \"sounds/voice.wav\"")));
                }
                if let Some(&(c, extra)) = w.get(4) {
                    return Err(err(
                        c,
                        format!("`feed` takes only the sound file (the whole of it, as it is); `{extra}` is one word too many"),
                    ));
                }
                Verb::Feed { path: path.to_string(), path_col: pcol }
            }
            "tempo" => {
                let bpm = num(3, "the tempo in beats per minute")?;
                if !(1.0..=1000.0).contains(&bpm) {
                    return Err(err(w[3].0, "a tempo is from 1 to 1000 beats per minute".into()));
                }
                if let Some(&(c, extra)) = w.get(4) {
                    return Err(err(c, format!("`tempo` takes one number; `{extra}` is one word too many")));
                }
                Verb::Tempo { bpm }
            }
            other => {
                let hint = did_you_mean(other, ["note", "play", "feed", "set", "ramp", "bend", "tempo"]);
                return Err(err(verb_col, format!("`{other}` is not a verb: note, play, feed, set, ramp, bend or tempo.{hint}")));
            }
        };
        if let Some((_, col)) = &label {
            if !matches!(verb, Verb::Note { .. } | Verb::Play { .. }) {
                return Err(err(*col - 3, "`as NAME` names a note (or what `play` starts), for commands to it".into()));
            }
        }
        pattern.events.push(PatEvent { line: n, col: w[0].0, time, target: target.to_string(), target_col, verb, label });
    }
    Ok(pattern)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitches() {
        assert_eq!(parse_pitch("C4"), Some(60.0));
        assert_eq!(parse_pitch("A4"), Some(69.0));
        assert_eq!(parse_pitch("F#2"), Some(42.0));
        assert_eq!(parse_pitch("Bb-1"), Some(10.0));
        assert_eq!(parse_pitch("60.5"), Some(60.5));
        assert_eq!(parse_pitch("H2"), None);
        assert_eq!(note_name(69.0), "A4");
        assert_eq!(note_name(60.2), "C4 +20 cents");
    }

    #[test]
    fn a_pattern() {
        let p = parse_pattern(
            "verse",
            "score/verse.pat",
            "length 16  # four bars\n\n0 bass note G2 vel 0.6 len 2\n1.5 bass note C#3\n4 echo ramp feedback 0.4 -> 0.8 over 8 smooth\n\
             6 echo ramp mix -> 0 over 2\n8 voice play from 1.5 len 4\n12 echo set mix 0.3\n0 clock tempo 96\n0 drums play\n",
        )
        .unwrap();
        assert_eq!(p.length, Some(16.0));
        assert_eq!(p.events.len(), 8);
        assert_eq!(p.events[0].verb, Verb::Note { pitch: 43.0, vel: 0.6, len: 2.0 });
        assert_eq!(p.events[1].verb, Verb::Note { pitch: 49.0, vel: NOTE_VEL, len: NOTE_LEN });
        assert_eq!(
            p.events[2].verb,
            Verb::Ramp { knob: "feedback".into(), from: Some(0.4), to: 0.8, over: 8.0, shape: Shape::Smooth, beats: false }
        );
        assert!(matches!(p.events[3].verb, Verb::Ramp { from: None, .. }));
        assert_eq!(p.events[4].verb, Verb::Play { from: Some(1.5), len: Some(4.0), vel: None, transpose: 0.0 });
        assert_eq!(p.events[7].verb, Verb::Play { from: None, len: None, vel: None, transpose: 0.0 });
        let p = parse_pattern("p", "score/p.pat", "0 verse play transpose -5 len 4\n").unwrap();
        assert_eq!(p.events[0].verb, Verb::Play { from: None, len: Some(4.0), vel: None, transpose: -5.0 });
        // (`times` is gone: a line for each time)
        let e = parse_pattern("p", "score/p.pat", "0 verse play times 2\n").unwrap_err().to_string();
        assert!(e.starts_with("score/p.pat:1:14:") && e.contains("a `play` line of its own"), "{e}");
        let p = parse_pattern(
            "p",
            "score/p.pat",
            "0 lead note C4 len 4 as a\n1 a bend 2 over 0.5 smooth\n2 a bend 0\n3 a ramp press -> 1 over 1\n",
        )
        .unwrap();
        assert_eq!(p.events[0].label.as_ref().map(|l| l.0.as_str()), Some("a"));
        assert_eq!(p.events[0].verb, Verb::Note { pitch: 60.0, vel: NOTE_VEL, len: 4.0 });
        assert_eq!(p.events[1].verb, Verb::Bend { to: 2.0, over: Some(0.5), shape: Shape::Smooth });
        assert_eq!(p.events[2].verb, Verb::Bend { to: 0.0, over: None, shape: Shape::Linear });
        // Values in beats.
        let p = parse_pattern(
            "p",
            "score/p.pat",
            "0 arp set step 0.25 beat\n0 dub ramp time 0.5 -> 0.75 beats over 4 exp\n0 dub ramp time 1 beat -> 2 beat over 1\n",
        )
        .unwrap();
        assert_eq!(p.events[0].verb, Verb::Set { knob: "step".into(), value: 0.25, beats: true, choice: None });
        assert_eq!(
            p.events[1].verb,
            Verb::Ramp { knob: "time".into(), from: Some(0.5), to: 0.75, over: 4.0, shape: Shape::Exp, beats: true }
        );
        assert!(matches!(p.events[2].verb, Verb::Ramp { from: Some(1.0), to: 2.0, beats: true, .. }));
        let e = parse_pattern("p", "score/p.pat", "0 dub ramp time 1 beat -> 2 over 1\n").unwrap_err().to_string();
        assert!(e.contains("counts for both ends"), "{e}");
    }

    #[test]
    fn mistakes_say_where() {
        let e = |src: &str| parse_pattern("p", "score/p.pat", src).unwrap_err().to_string();
        assert_eq!(
            e("0 bass nite C4"),
            "score/p.pat:1:8: `nite` is not a verb: note, play, feed, set, ramp, bend or tempo. Did you mean `note`?"
        );
        assert!(e("0 a bend 2 over 0").contains("more than 0 beats"));
        assert!(e("0 a bend 2 smooth").contains("not `smooth`"));
        assert!(e("0 bass set cutoff 3 as x").contains("names a note"));
        assert!(e("0 bass note C4 velocity 1").contains("Did you mean `vel`"));
        assert!(e("0 bass note X4").contains("not a pitch"));
        assert!(e("0 bass note C4 vel 2").contains("from 0 to 1"));
        assert!(e("0 bass ramp cutoff 1 2 over 4").contains("`->` is missing"));
        assert!(e("0 bass ramp cutoff 1 -> 2").contains("needs `over BEATS`"));
        assert!(e("x bass note C4").contains("time in beats"));
        assert!(e("0 bass").contains("A verb is missing"));
        assert!(e("\n\n-1 bass note C4").starts_with("score/p.pat:3:1:"));
    }
}
