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
    let mut line =
        format!("{} {node} note {}", edit::number(beat), if pitch.fract() == 0.0 { note_name(pitch) } else { edit::number(pitch) });
    if len != crate::score::NOTE_LEN {
        line.push_str(&format!(" len {}", edit::number(len)));
    }
    let to = edit::insert_line(text, after, &line);
    Change::one(file, text, to, format!("{file}:{}: a note added: `{line}`", after + 1))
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
    if !matches!(ev.verb, Verb::Play { .. }) || beat == ev.time {
        return None;
    }
    let to = edit::set_word(text, line, 0, &edit::number(beat))?;
    Change::one(file, text, to, format!("{file}:{line}: {} moved from beat {} to {}", ev.target, edit::number(ev.time), edit::number(beat)))
}

/// A `play` played `times` times.
pub fn play_times(p: &Project, pattern: &str, line: usize, times: u32) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let ev = command(p, pattern, line)?;
    let Verb::Play { times: old, .. } = ev.verb else { return None };
    if times == old || times == 0 {
        return None;
    }
    let had = edit::words(text, line).iter().skip(3).any(|w| w == "times");
    let value = (times != 1 || had).then(|| times.to_string());
    let to = edit::set_option(text, line, 3, "times", value.as_deref())?;
    Change::one(file, text, to, format!("{file}:{line}: {} played {times} time{}", ev.target, if times == 1 { "" } else { "s" }))
}

/// `target` played at `beat` in a pattern (after the commands at that beat or before).
pub fn add_play(p: &Project, pattern: &str, target: &str, beat: f64) -> Option<Change> {
    let (file, text) = pattern_text(p, pattern)?;
    let line = format!("{} {target} play", edit::number(beat));
    let after = last_at_or_before(text, beat);
    let to = edit::insert_line(text, after, &line);
    Change::one(file, text, to, format!("{file}:{}: `{line}` added", after + 1))
}

/// The last line holding a command at `beat` or before (0 when none: then after a `length` line,
/// if one opens the file).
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
    let word = edit::number(value);
    let to = edit::set_number_at(text, k.start.line, k.start.col, &word)?;
    let unit = k.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default();
    let mut change =
        Change::one(&def.file, text, to, format!("{}:{}: {node}'s knob {knob} starts at {word}{unit}", def.file, k.start.line))?;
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
        let dir = std::env::temp_dir().join(format!("opendaw-editing-{}-{n}", std::process::id()));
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
        assert_eq!(line(&c, 5), "1 bass note C2 len 0.25"); // (after bass's commands at beat 1 or before)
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
    fn blocks_move_repeat_and_new_patterns_are_played() {
        let p = starter_project();
        // song.pat:3 is `0  beat play times 8`.
        let c = move_play(&p, "song", 3, 4.0).unwrap();
        assert_eq!(line(&c, 3), "4  beat play times 8        # beat.pat is 4 beats long: 32 beats of drums");
        let c = play_times(&p, "song", 3, 2).unwrap();
        assert!(line(&c, 3).starts_with("0  beat play times 2 "));
        let c = play_times(&p, "song", 5, 3).unwrap(); // `16 chords play times 2`
        assert!(line(&c, 5).starts_with("16 chords play times 3"));
        let c = add_play(&p, "song", "chords", 8.0).unwrap();
        assert_eq!(line(&c, 5), "8 chords play");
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
