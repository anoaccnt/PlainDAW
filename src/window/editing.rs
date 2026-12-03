//! The few edits made in the views (notes, blocks, knobs, a new pattern, a node's copy), as changes
//! to the files' text: each made on the text the view was drawn from, rewriting only the words that
//! change, and said as the AI would read it. Pure: the app writes them, if the files still hold
//! the text they were made on.

use std::sync::Arc;

use crate::edit;
use crate::project::{Project, CLOCK, OUT};
use crate::score::{note_name, Verb};

/// One file's change: its text before (none: no file) and after (none: taken away).
#[derive(Debug, Clone, PartialEq)]
pub struct FileChange {
    pub file: String,
    pub from: Option<Arc<str>>,
    pub to: Option<Arc<str>>,
}

/// What the person changed in a view, all of it or none.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub files: Vec<FileChange>,
    /// As the AI would read it: where (`score/bass.pat:12`), and what.
    pub said: String,
    /// A knob's starting value (node, knob, before, after): already heard as it turned, so the
    /// song playing takes it in place, its notes not starting again.
    pub knob: Option<(String, String, f64, f64)>,
}

impl Change {
    fn one(file: &str, from: &Arc<str>, to: String, said: String) -> Option<Change> {
        (to.as_str() != &**from).then(|| Change {
            files: vec![FileChange { file: file.to_string(), from: Some(from.clone()), to: Some(to.into()) }],
            said,
            knob: None,
        })
    }

    /// The change that takes this one back.
    pub fn undone(&self) -> Change {
        Change {
            files: self.files.iter().rev().map(|f| FileChange { file: f.file.clone(), from: f.to.clone(), to: f.from.clone() }).collect(),
            said: format!("undone: {}", self.said),
            knob: self.knob.clone().map(|(n, k, a, b)| (n, k, b, a)),
        }
    }
}

/// A pattern's file and its text as drawn.
fn pattern_text<'a>(p: &'a Project, pattern: &str) -> Option<(&'a str, &'a Arc<str>)> {
    let file = p.patterns.get(pattern)?.file.as_str();
    Some((file, p.texts.get(file)?))
}

/// A command line as said in the bar and to the AI: one space after its time, whatever the
/// file's columns put there.
fn said(line: &str) -> String {
    match line.split_once(' ') {
        Some((time, rest)) => format!("{time} {}", rest.trim_start()),
        None => line.to_string(),
    }
}

/// The command on a line of a pattern.
fn command<'a>(p: &'a Project, pattern: &str, line: usize) -> Option<&'a crate::score::PatEvent> {
    p.patterns.get(pattern)?.events.iter().find(|e| e.line == line)
}

/// A pitch written as the line wrote its own: a note name for a name (when whole), else a number.
fn pitch_word(old: &str, pitch: f64) -> String {
    if old.parse::<f64>().is_err() && pitch.fract() == 0.0 {
        note_name(pitch)
    } else {
        edit::number(pitch)
    }
}

/// A note moved: to another beat, another pitch, or both.
pub fn move_note(p: &Project, pattern: &str, line: usize, beat: f64, pitch: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let ev = command(p, pattern, line)?;
    let Verb::Note { pitch: old, .. } = ev.verb else { return None };
    let words = edit::words(text, line);
    let mut to = text.to_string();
    let mut said = Vec::new();
    if beat != ev.time {
        to = edit::set_word(&to, line, 0, &edit::number(beat))?;
        said.push(format!("beat {} → {}", edit::number(ev.time), edit::number(beat)));
    }
    if pitch != old {
        to = edit::set_word(&to, line, 3, &pitch_word(words.get(3)?, pitch))?;
        said.push(format!("{} → {}", note_name(old), note_name(pitch)));
    }
    Change::one(file, text, to, format!("{file}:{line}: {}'s note moved, {}", ev.target, said.join(", ")))
}

/// A note made `len` beats long.
pub fn note_length(p: &Project, pattern: &str, line: usize, len: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let ev = command(p, pattern, line)?;
    let Verb::Note { len: old, .. } = ev.verb else { return None };
    if len == old {
        return None;
    }
    let len_word = edit::number(len);
    let value = (len != crate::score::NOTE_LEN || edit::words(text, line).iter().any(|w| w == "len")).then_some(len_word.as_str());
    let to = edit::set_option(text, line, 4, "len", value)?;
    Change::one(
        file,
        text,
        to,
        format!("{file}:{line}: {}'s note made {} beat{} long", ev.target, len_word, if len == 1.0 { "" } else { "s" }),
    )
}

/// A note for `node`, among its own in the pattern.
pub fn add_note(p: &Project, pattern: &str, node: &str, beat: f64, pitch: f64, len: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let after = edit::place_for(text, node, beat);
    let pitch = if pitch.fract() == 0.0 { note_name(pitch) } else { edit::number(pitch) };
    let mut line = edit::command_line(text, &edit::number(beat), &format!("{node} note {pitch}"));
    if len != crate::score::NOTE_LEN {
        line.push_str(&format!(" len {}", edit::number(len)));
    }
    let to = edit::insert_line(text, after, &line);
    Change::one(file, text, to, format!("{file}:{}: a note added: `{}`", after + 1, said(&line)))
}

/// Lines as said to the AI: `3, 5, 9`.
fn lines_said(lines: &[usize]) -> String {
    lines.iter().map(usize::to_string).collect::<Vec<_>>().join(", ")
}

/// Notes and blocks chosen together, moved together: `dx` beats along and the notes `dpitch`
/// semitones up, as far as none goes before beat 0 or out of MIDI's 0 to 127 (they keep their
/// places to one another). Other commands among `lines` stay.
pub fn move_group(p: &Project, pattern: &str, lines: &[usize], dx: f64, dpitch: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let moved: Vec<&crate::score::PatEvent> = lines
        .iter()
        .filter_map(|l| command(p, pattern, *l))
        .filter(|e| matches!(e.verb, Verb::Note { .. } | Verb::Play { .. } | Verb::Feed { .. }))
        .collect();
    let earliest = moved.iter().map(|e| e.time).fold(f64::INFINITY, f64::min);
    let dx = if earliest.is_finite() { dx.max(-earliest) } else { dx };
    let pitches = moved.iter().filter_map(|e| match e.verb {
        Verb::Note { pitch, .. } => Some(pitch),
        _ => None,
    });
    let (low, high) = pitches.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    let dpitch = if low.is_finite() { dpitch.clamp(-low, 127.0 - high) } else { 0.0 };
    let mut to = text.to_string();
    for e in &moved {
        if dx != 0.0 {
            to = edit::set_word(&to, e.line, 0, &edit::number(e.time + dx))?;
        }
        if let (Verb::Note { pitch, .. }, true) = (&e.verb, dpitch != 0.0) {
            let words = edit::words(text, e.line);
            to = edit::set_word(&to, e.line, 3, &pitch_word(words.get(3)?, pitch + dpitch))?;
        }
    }
    let mut how = Vec::new();
    if dx != 0.0 {
        how.push(format!("{}{} beat{}", if dx > 0.0 { "+" } else { "" }, edit::number(dx), if dx.abs() == 1.0 { "" } else { "s" }));
    }
    if dpitch != 0.0 {
        how.push(format!(
            "{}{} semitone{}",
            if dpitch > 0.0 { "+" } else { "" },
            edit::number(dpitch),
            if dpitch.abs() == 1.0 { "" } else { "s" }
        ));
    }
    let at: Vec<usize> = moved.iter().map(|e| e.line).collect();
    Change::one(file, text, to, format!("{file}: {} moved together, {} (lines {})", moved.len(), how.join(", "), lines_said(&at)))
}

/// Commands taken out together: their lines.
pub fn delete_group(p: &Project, pattern: &str, lines: &[usize]) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let mut at: Vec<usize> = lines.iter().copied().filter(|l| command(p, pattern, *l).is_some()).collect();
    at.sort_unstable();
    at.dedup();
    let mut to = text.to_string();
    // (from the last up: a line taken out moves those below it)
    for l in at.iter().rev() {
        to = edit::remove_line(&to, *l)?;
    }
    Change::one(file, text, to, format!("{file}: {} deleted together (lines {})", at.len(), lines_said(&at)))
}

/// A command taken out: its line.
pub fn delete_command(p: &Project, pattern: &str, line: usize) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let was = edit::words(text, line).join(" ");
    let to = edit::remove_line(text, line)?;
    Change::one(file, text, to, format!("{file}:{line}: `{was}` deleted"))
}

/// A `play` moved to another beat.
pub fn move_play(p: &Project, pattern: &str, line: usize, beat: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let ev = command(p, pattern, line)?;
    if !matches!(ev.verb, Verb::Play { .. } | Verb::Feed { .. }) || beat == ev.time {
        return None;
    }
    let to = edit::set_word(text, line, 0, &edit::number(beat))?;
    Change::one(file, text, to, format!("{file}:{line}: {} moved from beat {} to {}", ev.target, edit::number(ev.time), edit::number(beat)))
}

/// `target` played at `beat` in a pattern (after the commands at that beat or before).
pub fn add_play(p: &Project, pattern: &str, target: &str, beat: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let line = edit::command_line(text, &edit::number(beat), &format!("{target} play"));
    let after = play_line(text, target, beat) - 1;
    let to = edit::insert_line(text, after, &line);
    Change::one(file, text, to, format!("{file}:{}: `{}` added", after + 1, said(&line)))
}

/// A pattern's length: its `length` line given `beats`, or one put in at its top.
pub fn set_length(p: &Project, pattern: &str, beats: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let n = edit::number(beats);
    let line = (1..=text.lines().count()).find(|k| edit::words(text, *k).first().map(String::as_str) == Some("length"));
    let to = match line {
        Some(k) => edit::set_word(text, k, 1, &n)?,
        None => edit::insert_line(text, 0, &format!("length {n}")),
    };
    (to != text.as_ref()).then_some(())?;
    Change::one(file, text, to, format!("{file}: length {n}"))
}

/// A recording of the song (`path`, from its folder) fed into `node` at `beat` in a pattern (among
/// that node's lines, in time).
pub fn add_feed(p: &Project, pattern: &str, node: &str, path: &str, beat: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let line = edit::command_line(text, &edit::number(beat), &format!("{node} feed \"{path}\""));
    let after = play_line(text, node, beat) - 1;
    let to = edit::insert_line(text, after, &line);
    Change::one(file, text, to, format!("{file}:{}: `{}` added", after + 1, said(&line)))
}

/// A sound of the song dropped on a pattern (not the song) at `beat`: fed into the instrument
/// picked, which takes sound.
pub fn dropped(p: &Project, pattern: &str, file: &std::path::Path, beat: f64, picked: Option<&str>) -> Result<Change, String> {
    let rel = file.strip_prefix(&p.root).map_err(|_| "only the song's own sounds".to_string())?;
    let path = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    let node = picked
        .filter(|n| p.nodes.get(*n).is_some_and(|d| d.takes_audio()))
        .ok_or_else(|| "a sound goes into an instrument that takes sound: pick one in the graph, then drop it".to_string())?;
    add_feed(p, pattern, node, &path, beat).ok_or_else(|| "it could not be written".to_string())
}

/// The line a `play` of `target` added at `beat` goes on: among the plays of it, in time (else
/// after the last command at that beat or before, or the `length` line that opens the file).
pub fn play_line(text: &str, target: &str, beat: f64) -> usize {
    let own = text.lines().any(|l| l.split_whitespace().nth(1) == Some(target) && !l.trim_start().starts_with('#'));
    if own {
        edit::place_for(text, target, beat) + 1
    } else {
        last_at_or_before(text, beat) + 1
    }
}

fn last_at_or_before(text: &str, beat: f64) -> usize {
    let mut at = 0;
    for (k, _) in text.lines().enumerate() {
        let w = edit::words(text, k + 1);
        match w.first().map(|t| (t.as_str(), t.parse::<f64>())) {
            Some(("length", _)) if at == 0 => at = k + 1,
            Some((_, Ok(time))) if time <= beat => at = k + 1,
            _ => {}
        }
    }
    at
}

/// A name a new pattern or node can have: not a pattern's, a node's, or one built in.
pub fn free_name(p: &Project, stem: &str) -> String {
    let taken = |n: &str| p.patterns.contains_key(n) || p.nodes.contains_key(n) || n == OUT || n == CLOCK;
    if !taken(stem) {
        return stem.to_string();
    }
    let base = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    (2..).map(|k| format!("{base}{k}")).find(|n| !taken(n)).unwrap()
}

/// Whether a name can be a new pattern's or node's.
pub fn name_ok(p: &Project, name: &str) -> bool {
    let mut c = name.chars();
    matches!(c.next(), Some(f) if f.is_ascii_alphabetic() || f == '_')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && free_name(p, name) == name
}

/// A new pattern (four beats, empty), played at `beat` in `pattern`.
pub fn new_pattern(p: &Project, pattern: &str, name: &str, beat: f64) -> Option<Change> {
    if !name_ok(p, name) {
        return None;
    }
    let mut change = add_play(p, pattern, name, beat)?;
    let file = format!("score/{name}.pat");
    change.files.insert(0, FileChange { file: file.clone(), from: None, to: Some("length 4\n".into()) });
    change.said = format!("{file} is new (4 beats, empty), played at {}", change.said.split(':').take(2).collect::<Vec<_>>().join(":"));
    Some(change)
}

/// A copy of a node's file, under a name of its own (in no wire of the graph yet).
pub fn duplicate_node(p: &Project, node: &str) -> Option<Change> {
    let def = p.nodes.get(node)?;
    let text = p.texts.get(&def.file)?;
    let name = free_name(p, &format!("{node}2"));
    let file = format!("nodes/{name}.node");
    Some(Change {
        files: vec![FileChange { file: file.clone(), from: None, to: Some(text.clone()) }],
        said: format!("{file} is new: a copy of {}, not in the graph yet", def.file),
        knob: None,
    })
}

/// A knob's starting value, as its node's code says it.
pub fn knob_start(p: &Project, node: &str, knob: &str, value: f64) -> Option<Change> {
    let def = p.nodes.get(node)?;
    let k = &def.knobs[def.knob(knob)?];
    let text = p.texts.get(&def.file)?;
    // (a knob of choices starts at a name)
    let (word, was) = match (k.choice(value), k.choice(k.default)) {
        (Some(c), Some(w)) => (c.to_string(), w.to_string()),
        _ => (edit::number(value), edit::number(k.default)),
    };
    let to = if k.choices.is_empty() {
        edit::set_number_at(text, k.start.line, k.start.col, &word)?
    } else {
        edit::set_name_at(text, k.start.line, k.start.col, &word)?
    };
    let unit = k.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default();
    // (from what to what: read as well when it is undone)
    let said = format!("{}:{}: {node}'s knob {knob} from {was}{unit} to {word}{unit}", def.file, k.start.line);
    let mut change = Change::one(&def.file, text, to, said)?;
    change.knob = Some((node.to_string(), knob.to_string(), k.default, value));
    Some(change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starter;

    fn starter_project() -> Project {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("plaindaw-editing-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in starter::FILES.iter() {
            let full = dir.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        let p = crate::project::load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        p
    }

    fn after(c: &Change, k: usize) -> String {
        c.files[k].to.as_deref().unwrap().to_string()
    }

    fn line(c: &Change, n: usize) -> String {
        after(c, 0).lines().nth(n - 1).unwrap().to_string()
    }

    #[test]
    fn a_patterns_length_is_set_or_put_in() {
        let p = starter_project();
        // beat.pat starts with `length 4`; bassline.pat too: set. A pattern with none gets one.
        let c = set_length(&p, "beat", 6.0).unwrap();
        assert_eq!(line(&c, 1), "length 6");
        assert!(set_length(&p, "beat", 4.0).is_none());
    }

    #[test]
    fn a_sound_dropped_is_fed_into_the_instrument_picked() {
        let p = starter_project();
        let vox = p.root.join("sounds").join("vox.wav");
        let c = dropped(&p, "beat", &vox, 2.0, Some("echo")).unwrap();
        assert!(after(&c, 0).lines().any(|l| l == "2   echo feed \"sounds/vox.wav\""), "{}", after(&c, 0));
        assert!(dropped(&p, "beat", &vox, 0.0, Some("bass")).unwrap_err().contains("takes sound"));
        assert!(dropped(&p, "beat", std::path::Path::new("/elsewhere/a.wav"), 0.0, Some("echo")).is_err());
    }

    #[test]
    fn notes_move_lengthen_come_and_go() {
        let p = starter_project();
        // bassline.pat:3 is `0    bass note A1 len 0.5`.
        let c = move_note(&p, "bassline", 3, 0.5, 33.0).unwrap();
        assert_eq!(line(&c, 3), "0.5    bass note A1 len 0.5");
        assert_eq!(c.said, "score/bassline.pat:3: bass's note moved, beat 0 → 0.5");
        let c = move_note(&p, "bassline", 3, 0.0, 35.0).unwrap();
        assert_eq!(line(&c, 3), "0    bass note B1 len 0.5");
        assert!(move_note(&p, "bassline", 3, 0.0, 33.0).is_none()); // (nothing moved)
        let c = note_length(&p, "bassline", 3, 1.5).unwrap();
        assert_eq!(line(&c, 3), "0    bass note A1 len 1.5");
        let c = add_note(&p, "bassline", "bass", 1.0, 36.0, 0.25).unwrap();
        // (after bass's commands at beat 1 or before, in the file's columns)
        assert_eq!(line(&c, 5), "1    bass note C2 len 0.25");
        assert!(c.said.starts_with("score/bassline.pat:5: a note added"));
        let c = delete_command(&p, "bassline", 3).unwrap();
        assert_eq!(after(&c, 0).lines().count(), p.texts["score/bassline.pat"].lines().count() - 1);
        assert_eq!(c.said, "score/bassline.pat:3: `0 bass note A1 len 0.5` deleted");
        // What is made reads back as what was meant.
        let back = crate::score::parse_pattern(
            "bassline",
            "score/bassline.pat",
            &after(&add_note(&p, "bassline", "bass", 1.0, 36.0, 1.0).unwrap(), 0),
        )
        .unwrap();
        assert!(back.events.iter().any(|e| e.time == 1.0 && e.verb == Verb::Note { pitch: 36.0, vel: crate::score::NOTE_VEL, len: 1.0 }));
    }

    #[test]
    fn notes_chosen_together_move_and_go_together() {
        let p = starter_project();
        // bassline.pat:3 `0 bass note A1 len 0.5`, :4 `0.75 bass note A1 …`, :5 `1.5 bass note C2 …`.
        let c = move_group(&p, "bassline", &[3, 5], 1.0, 2.0).unwrap();
        assert_eq!(line(&c, 3), "1    bass note B1 len 0.5");
        assert_eq!(line(&c, 4), "0.75 bass note A1 len 0.25 vel 0.6"); // (not chosen: stays)
        assert_eq!(line(&c, 5), "2.5  bass note D2 len 0.5");
        assert_eq!(c.said, "score/bassline.pat: 2 moved together, +1 beat, +2 semitones (lines 3, 5)");
        // (none before beat 0: the one at 0 holds them all there; the ramp on line 2 is no note)
        let c = move_group(&p, "bassline", &[2, 3, 4], -1.0, 0.0);
        assert!(c.is_none());
        let c = move_group(&p, "bassline", &[4, 5], -1.0, 0.0).unwrap();
        // (the space after the time kept as it was, as a note moved alone)
        assert_eq!(line(&c, 4), "0 bass note A1 len 0.25 vel 0.6");
        assert_eq!(line(&c, 5), "0.75  bass note C2 len 0.5"); // (held at 0 by the one at 0.75)
                                                               // Blocks too, in the song.
        let c = move_group(&p, "song", &[3, 4], 2.0, 5.0).unwrap();
        assert!(line(&c, 3).starts_with("2  beat play"), "{}", line(&c, 3));
        let c = delete_group(&p, "bassline", &[5, 3]).unwrap();
        let text = after(&c, 0);
        assert_eq!(text.lines().count(), p.texts["score/bassline.pat"].lines().count() - 2);
        assert_eq!(text.lines().nth(2), Some("0.75 bass note A1 len 0.25 vel 0.6"));
        assert_eq!(c.said, "score/bassline.pat: 2 deleted together (lines 3, 5)");
    }

    #[test]
    fn blocks_move_repeat_and_new_patterns_are_played() {
        let p = starter_project();
        // song.pat:3 is `0  beat play        # beat.pat is …`.
        let c = move_play(&p, "song", 3, 2.0).unwrap();
        assert_eq!(line(&c, 3), "2  beat play        # beat.pat is 4 beats long: 32 beats of drums");
        assert_eq!(c.said, "score/song.pat:3: beat moved from beat 0 to 2");
        assert!(move_play(&p, "song", 3, 0.0).is_none()); // (nothing moved)
        let c = add_play(&p, "song", "chords", 8.0).unwrap();
        // (among chords' own plays, in time: just before `16 chords play`, line 15)
        assert_eq!(play_line(&p.texts["score/song.pat"], "chords", 8.0), 15);
        assert_eq!(line(&c, 15), "8  chords play");
        // (a pattern the song does not play yet: after the commands at that beat or before)
        assert_eq!(play_line(&p.texts["score/song.pat"], "verse", 8.0), 13);
        let c = new_pattern(&p, "song", "verse", 32.0).unwrap();
        assert_eq!((c.files[0].file.as_str(), c.files[0].from.is_none()), ("score/verse.pat", true));
        assert_eq!(after(&c, 1).lines().last(), Some("32 verse play"));
        assert!(new_pattern(&p, "song", "beat", 0.0).is_none()); // (taken)
        assert!(new_pattern(&p, "song", "bass", 0.0).is_none()); // (a node's)
        assert_eq!(free_name(&p, "beat"), "beat2");
        // Undone, every file is as it was.
        let u = c.undone();
        assert_eq!(u.files[1].to, None);
        assert_eq!(u.files[0].to.as_deref(), Some(&*p.texts["score/song.pat"]));
    }

    #[test]
    fn a_knob_starts_elsewhere_and_a_node_is_copied() {
        let p = starter_project();
        let bass = &p.nodes["bass"];
        let k = bass.knob("cutoff").unwrap();
        let c = knob_start(&p, "bass", "cutoff", 1200.0).unwrap();
        let reread = crate::node::compile_node("bass", "nodes/bass.node", &after(&c, 0), None).unwrap();
        assert_eq!(reread.knobs[k].default, 1200.0);
        assert_eq!(c.knob, Some(("bass".into(), "cutoff".into(), bass.knobs[k].default, 1200.0)));
        let d = duplicate_node(&p, "bass").unwrap();
        assert_eq!(d.files[0].file, "nodes/bass2.node");
        assert_eq!(d.files[0].to.as_deref(), Some(&*p.texts["nodes/bass.node"]));
    }
}
