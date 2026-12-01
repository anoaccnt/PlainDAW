//! Patterns played into one timeline: what each node is told, at which sample.
//!
//! Commands are in beats. The clock's `tempo` commands, wherever they are, make the tempo map that
//! turns beats into seconds; instruments only ever see seconds and samples.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::lang::vm::Sound;

use crate::error::{did_you_mean, Diag};
use crate::project::{Project, CLOCK, SONG};
use crate::score::{Shape, Verb, PLAY_VEL};

pub const DEFAULT_TEMPO: f64 = 120.0;
pub const PLAY_PITCH: f64 = 60.0;

#[derive(Debug, Clone, PartialEq)]
pub struct TempoMap {
    /// (beat, second, tempo) where each tempo starts.
    segments: Vec<(f64, f64, f64)>,
}

impl TempoMap {
    /// From tempo changes (beat, bpm), in the order they happen.
    pub fn new(changes: &[(f64, f64)]) -> Self {
        let mut segments = vec![(0.0, 0.0, DEFAULT_TEMPO)];
        for &(beat, bpm) in changes {
            let last = *segments.last().unwrap();
            if beat <= last.0 {
                segments.last_mut().unwrap().2 = bpm;
            } else {
                let sec = last.1 + (beat - last.0) * 60.0 / last.2;
                segments.push((beat, sec, bpm));
            }
        }
        TempoMap { segments }
    }

    pub fn seconds(&self, beat: f64) -> f64 {
        let i = self.segments.partition_point(|s| s.0 <= beat).max(1) - 1;
        let (b, s, bpm) = self.segments[i];
        s + (beat - b) * 60.0 / bpm
    }

    /// The beat heard at a time: the reverse of `seconds`.
    pub fn beat(&self, seconds: f64) -> f64 {
        let i = self.segments.partition_point(|s| s.1 <= seconds).max(1) - 1;
        let (b, s, bpm) = self.segments[i];
        b + (seconds - s) * bpm / 60.0
    }

    pub fn tempo_at(&self, beat: f64) -> f64 {
        let i = self.segments.partition_point(|s| s.0 <= beat).max(1) - 1;
        self.segments[i].2
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    NoteOn {
        id: u64,
        pitch: f64,
        vel: f64,
        from: f64,
    },
    NoteOff {
        id: u64,
    },
    /// A knob to `value`; with `beat`, the value is in beats, and the knob hears it times
    /// `beat` (the seconds a beat lasts then) until a tempo change says otherwise.
    Set {
        knob: usize,
        value: f64,
        beat: Option<f64>,
    },
    Ramp {
        knob: usize,
        from: Option<f64>,
        to: f64,
        frames: u64,
        shape: Shape,
        beat: Option<f64>,
    },
    /// The tempo changed: a beat lasts `beat` seconds now (for the knobs whose values are in beats).
    Tempo {
        beat: f64,
    },
    /// One sounding note's own value (`index` 0 its bend in semitones, 1 on the node's
    /// `expression`s): to `to`, at once when `frames` is 0, else from `from` (or where it is).
    NoteValue {
        id: u64,
        index: usize,
        from: Option<f64>,
        to: f64,
        frames: u64,
        shape: Shape,
    },
    /// A recording into the node's input from here: `from` seconds into it, until the sample
    /// `until` (or its end), its samples times `vel`.
    Feed {
        sound: Arc<Sound>,
        from: f64,
        until: Option<u64>,
        vel: f64,
    },
}

impl Action {
    /// At the same sample: notes end, then knobs change, then notes start (and see the new knobs),
    /// then commands to one note (to a note started then too).
    fn rank(&self) -> u8 {
        match self {
            Action::NoteOff { .. } => 0,
            Action::Set { .. } | Action::Ramp { .. } | Action::Tempo { .. } => 1,
            Action::NoteOn { .. } | Action::Feed { .. } => 2,
            Action::NoteValue { .. } => 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Timed {
    pub frame: u64,
    pub action: Action,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    pub actions: BTreeMap<String, Vec<Timed>>,
    pub end_beat: f64,
    pub end_frame: u64,
    pub tempo: TempoMap,
}

/// What is played: a pattern (the song is the pattern named `song`), or one note of a node.
#[derive(Debug, Clone, PartialEq)]
pub enum Start {
    /// A pattern, at `tempo` until its first tempo command (120 if not said).
    Pattern {
        name: String,
        tempo: Option<f64>,
    },
    Note {
        node: String,
        pitch: f64,
        vel: f64,
        len: f64,
    },
}

impl Default for Start {
    fn default() -> Self {
        Start::Pattern { name: SONG.to_string(), tempo: None }
    }
}

struct Abs {
    beat: f64,
    seq: u64,
    target: String,
    verb: Verb,
    /// Which time a pattern was played: a note's name (`as`) means a note of the same one.
    instance: u64,
    label: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn expand(
    project: &Project,
    name: &str,
    offset: f64,
    cut: Option<f64>,
    out: &mut Vec<Abs>,
    instances: &mut u64,
    depth: usize,
    transpose: f64,
    loud: f64,
) -> Result<(), Diag> {
    if depth > 64 {
        return Err(Diag::new(format!("patterns are nested more than 64 deep, at `{name}`")));
    }
    let instance = *instances;
    *instances += 1;
    let p = &project.patterns[name];
    for ev in &p.events {
        if cut.is_some_and(|c| ev.time >= c) {
            continue;
        }
        let mut push = |beat: f64, verb: Verb| {
            let seq = out.len() as u64;
            out.push(Abs { beat, seq, target: ev.target.clone(), verb, instance, label: ev.label.as_ref().map(|l| l.0.clone()) });
        };
        match &ev.verb {
            Verb::Play { len, transpose: by, vel, .. } if project.patterns.contains_key(&ev.target) => {
                let start = ev.time;
                if cut.is_some_and(|c| start >= c) {
                    continue;
                }
                let mut inner = *len;
                if let Some(c) = cut {
                    inner = Some(inner.map_or(c - start, |i| i.min(c - start)));
                }
                let loud = loud * vel.unwrap_or(1.0);
                expand(project, &ev.target, offset + start, inner, out, instances, depth + 1, transpose + by, loud)?;
            }
            Verb::Play { from, len, vel, transpose: by } => {
                let start = ev.time;
                if cut.is_some_and(|c| start >= c) {
                    continue;
                }
                let len = match (len, cut) {
                    (Some(l), Some(c)) => Some(l.min(c - start)),
                    (None, Some(c)) => Some(c - start),
                    (l, None) => *l,
                };
                // (a velocity said, or the one it plays at when not, scaled by the patterns' around it)
                let vel = if loud == 1.0 { *vel } else { Some(vel.unwrap_or(PLAY_VEL) * loud) };
                push(offset + start, Verb::Play { from: *from, len, vel, transpose: transpose + by });
            }
            Verb::Note { pitch, vel, len } => {
                let len = cut.map_or(*len, |c| len.min(c - ev.time));
                push(offset + ev.time, Verb::Note { pitch: *pitch + transpose, vel: *vel * loud, len });
            }
            // (a recording is not transposed: it is sound, played as it is)
            Verb::Feed { path, path_col, from, len, vel } => {
                let len = match (len, cut) {
                    (Some(l), Some(c)) => Some(l.min(c - ev.time)),
                    (None, Some(c)) => Some(c - ev.time),
                    (l, None) => *l,
                };
                push(offset + ev.time, Verb::Feed { path: path.clone(), path_col: *path_col, from: *from, len, vel: *vel * loud });
            }
            other => push(offset + ev.time, other.clone()),
        }
    }
    Ok(())
}

pub fn build(project: &Project, start: &Start, rate: f64) -> Result<Timeline, Diag> {
    let mut abs = Vec::new();
    let end_beat = match start {
        Start::Pattern { name, .. } => {
            if !project.patterns.contains_key(name) {
                let what = if name == SONG {
                    "there is no song: the song is the pattern score/song.pat".to_string()
                } else {
                    format!("there is no pattern `{name}`.{}", did_you_mean(name, project.patterns.keys().map(|s| s.as_str())))
                };
                return Err(Diag::new(what));
            }
            expand(project, name, 0.0, None, &mut abs, &mut 0, 0, 0.0, 1.0)?;
            project.pattern_length(name, &mut Vec::new())?
        }
        Start::Note { node, pitch, vel, len } => {
            match project.nodes.get(node) {
                None => return Err(Diag::new(format!("there is no node `{node}`.{}", did_you_mean(node, project.names())))),
                Some(n) if !n.plays_notes() => return Err(Diag::new(format!("`{node}` plays no notes: it has no `voice`"))),
                _ => {}
            }
            abs.push(Abs {
                beat: 0.0,
                seq: 0,
                target: node.clone(),
                verb: Verb::Note { pitch: *pitch, vel: *vel, len: *len },
                instance: 0,
                label: None,
            });
            *len
        }
    };
    abs.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.seq.cmp(&b.seq)));
    let first = match start {
        Start::Pattern { tempo: Some(bpm), .. } => Some((0.0, *bpm)),
        _ => None,
    };
    let changes: Vec<(f64, f64)> = first
        .into_iter()
        .chain(abs.iter().filter_map(|a| if let Verb::Tempo { bpm } = a.verb { Some((a.beat, bpm)) } else { None }))
        .collect();
    let tempo = TempoMap::new(&changes);
    let frame = |beat: f64| (tempo.seconds(beat) * rate).round() as u64;
    let mut actions: BTreeMap<String, Vec<(u64, u64, Action)>> = BTreeMap::new();
    // Every note its id first, so that a command to a named note finds it on any line.
    let mut ids: Vec<u64> = vec![0; abs.len()];
    let mut named: HashMap<(u64, &str), (u64, &str)> = HashMap::new();
    let mut next_id = 0u64;
    // The nodes given values in beats: they hear of every tempo change.
    let mut in_beats: HashSet<String> = HashSet::new();
    for (k, a) in abs.iter().enumerate() {
        if matches!(a.verb, Verb::Note { .. } | Verb::Play { .. }) && project.nodes.contains_key(&a.target) {
            ids[k] = next_id;
            if let Some(label) = &a.label {
                named.insert((a.instance, label.as_str()), (next_id, a.target.as_str()));
            }
            next_id += 1;
        }
    }
    for (k, a) in abs.iter().enumerate() {
        if a.target == CLOCK {
            continue;
        }
        let at = frame(a.beat);
        // A command to a named note: one of that note's own values.
        if let Some(&(id, node)) = named.get(&(a.instance, a.target.as_str())) {
            let n = &project.nodes[node];
            let list = actions.entry(node.to_string()).or_default();
            let frames_over = |over: f64| (frame(a.beat + over).saturating_sub(at)).max(1);
            let action = match &a.verb {
                Verb::Bend { to, over, shape } => {
                    Action::NoteValue { id, index: 0, from: None, to: *to, frames: over.map_or(0, frames_over), shape: *shape }
                }
                Verb::Set { knob, value, .. } => {
                    Action::NoteValue { id, index: 1 + n.expr(knob).unwrap(), from: None, to: *value, frames: 0, shape: Shape::Linear }
                }
                Verb::Ramp { knob, from, to, over, shape, .. } => Action::NoteValue {
                    id,
                    index: 1 + n.expr(knob).unwrap(),
                    from: *from,
                    to: *to,
                    frames: frames_over(*over),
                    shape: *shape,
                },
                _ => continue,
            };
            list.push((at, a.seq, action));
            continue;
        }
        let node = &project.nodes[&a.target];
        let list = actions.entry(a.target.clone()).or_default();
        let id = ids[k];
        let note = |pitch: f64, vel: f64, from: f64, len: Option<f64>, list: &mut Vec<(u64, u64, Action)>| {
            list.push((at, a.seq, Action::NoteOn { id, pitch, vel, from }));
            if let Some(len) = len {
                let off = frame(a.beat + len).max(at + 1);
                list.push((off, a.seq, Action::NoteOff { id }));
            }
        };
        match &a.verb {
            Verb::Note { pitch, vel, len } => note(*pitch, *vel, 0.0, Some(*len), list),
            Verb::Play { from, len, vel, transpose, .. } => {
                note(PLAY_PITCH + transpose, vel.unwrap_or(PLAY_VEL), from.unwrap_or(0.0), *len, list)
            }
            Verb::Set { knob, value, beats } => {
                let beat = beats.then(|| 60.0 / tempo.tempo_at(a.beat));
                list.push((at, a.seq, Action::Set { knob: node.knob(knob).unwrap(), value: *value, beat }));
                in_beats.insert(a.target.clone());
            }
            Verb::Ramp { knob, from, to, over, shape, beats } => {
                let frames = (frame(a.beat + over).saturating_sub(at)).max(1);
                let beat = beats.then(|| 60.0 / tempo.tempo_at(a.beat));
                list.push((at, a.seq, Action::Ramp { knob: node.knob(knob).unwrap(), from: *from, to: *to, frames, shape: *shape, beat }));
                in_beats.insert(a.target.clone());
            }
            Verb::Feed { path, from, len, vel, .. } => {
                let Some(sound) = project.fed.get(path) else { continue };
                let until = len.map(|l| frame(a.beat + l).max(at + 1));
                list.push((at, a.seq, Action::Feed { sound: sound.clone(), from: *from, until, vel: *vel }));
            }
            Verb::Tempo { .. } | Verb::Bend { .. } => {}
        }
    }
    for node in &in_beats {
        let list = actions.get_mut(node).unwrap();
        for &(beat, bpm) in &changes {
            list.push((frame(beat), 0, Action::Tempo { beat: 60.0 / bpm }));
        }
    }
    let actions = actions
        .into_iter()
        .map(|(name, mut list)| {
            list.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.rank().cmp(&b.2.rank())).then(a.1.cmp(&b.1)));
            (name, list.into_iter().map(|(frame, _, action)| Timed { frame, action }).collect())
        })
        .collect();
    Ok(Timeline { actions, end_beat, end_frame: frame(end_beat), tempo })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beats_become_seconds_through_the_tempo() {
        let t = TempoMap::new(&[]);
        assert_eq!(t.seconds(4.0), 2.0);
        let t = TempoMap::new(&[(0.0, 60.0), (4.0, 120.0)]);
        assert_eq!(t.seconds(4.0), 4.0);
        assert_eq!(t.seconds(6.0), 5.0);
        assert_eq!(t.tempo_at(5.0), 120.0);
        assert_eq!(t.tempo_at(1.0), 60.0);
        for beat in [0.0, 1.5, 4.0, 7.25] {
            assert!((t.beat(t.seconds(beat)) - beat).abs() < 1e-12);
        }
    }
}
