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

/// A tempo change: at a beat, at once, or a ramp from there (from where it is, if no `from`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TempoChange {
    At { beat: f64, bpm: f64 },
    Ramp { beat: f64, from: Option<f64>, to: f64, over: f64, shape: Shape },
}

impl TempoChange {
    pub fn beat(&self) -> f64 {
        match self {
            TempoChange::At { beat, .. } | TempoChange::Ramp { beat, .. } => *beat,
        }
    }
}

/// The steps a ramp's seconds are added up in.
const RAMP_STEPS: usize = 512;

/// The tempo through the song, piece by piece: each from a beat (at a second), steady or a ramp.
#[derive(Debug, Clone, PartialEq)]
pub struct TempoMap {
    pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq)]
struct Piece {
    beat: f64,
    sec: f64,
    kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Steady(f64),
    /// From `from` to `to` BPM over `over` beats; `secs[k]` the seconds from its start to its
    /// `k`th of [`RAMP_STEPS`] steps (each step's seconds as its two ends' average).
    Ramp {
        from: f64,
        to: f64,
        over: f64,
        shape: Shape,
        secs: Vec<f64>,
    },
}

impl Kind {
    fn bpm(&self, x: f64) -> f64 {
        match self {
            Kind::Steady(bpm) => *bpm,
            Kind::Ramp { from, to, over, shape, .. } => shape.at(*from, *to, (x / over).clamp(0.0, 1.0)),
        }
    }

    /// Seconds from the piece's start to `x` beats into it.
    fn seconds(&self, x: f64) -> f64 {
        match self {
            Kind::Steady(bpm) => x * 60.0 / bpm,
            Kind::Ramp { over, to, secs, .. } => {
                if x >= *over {
                    return secs[RAMP_STEPS] + (x - over) * 60.0 / to;
                }
                let step = over / RAMP_STEPS as f64;
                let k = ((x / step).floor() as usize).min(RAMP_STEPS - 1);
                let u = k as f64 * step;
                secs[k] + (x - u) * 30.0 * (1.0 / self.bpm(u) + 1.0 / self.bpm(x))
            }
        }
    }
}

impl TempoMap {
    /// From tempo changes (beat, bpm), at once, in the order they happen.
    pub fn new(changes: &[(f64, f64)]) -> Self {
        let changes: Vec<TempoChange> = changes.iter().map(|&(beat, bpm)| TempoChange::At { beat, bpm }).collect();
        Self::with(&changes)
    }

    /// From tempo changes, at once or ramps, in the order they happen. A change cuts a ramp still
    /// going; a ramp with no `from` starts where the tempo is.
    pub fn with(changes: &[TempoChange]) -> Self {
        let mut map = TempoMap { pieces: vec![Piece { beat: 0.0, sec: 0.0, kind: Kind::Steady(DEFAULT_TEMPO) }] };
        for c in changes {
            let beat = c.beat().max(0.0);
            let now = map.tempo_at(beat);
            // (what came after it goes: it changes from here)
            while map.pieces.len() > 1 && map.pieces.last().unwrap().beat >= beat {
                map.pieces.pop();
            }
            let sec = map.seconds(beat);
            let first = map.pieces.len() == 1 && map.pieces[0].beat >= beat;
            let kind = match *c {
                TempoChange::At { bpm, .. } => Kind::Steady(bpm),
                TempoChange::Ramp { from, to, over, shape, .. } => {
                    let from = from.unwrap_or(now);
                    let mut kind = Kind::Ramp { from, to, over, shape, secs: Vec::new() };
                    let step = over / RAMP_STEPS as f64;
                    let mut secs = vec![0.0; RAMP_STEPS + 1];
                    for k in 1..=RAMP_STEPS {
                        let (a, b) = ((k - 1) as f64 * step, k as f64 * step);
                        secs[k] = secs[k - 1] + step * 30.0 * (1.0 / kind.bpm(a) + 1.0 / kind.bpm(b));
                    }
                    if let Kind::Ramp { secs: s, .. } = &mut kind {
                        *s = secs;
                    }
                    kind
                }
            };
            let end = match &kind {
                Kind::Ramp { to, over, .. } => Some((beat + over, *to, sec + kind.seconds(*over))),
                Kind::Steady(_) => None,
            };
            let piece = Piece { beat, sec, kind };
            if first {
                map.pieces[0] = piece;
            } else {
                map.pieces.push(piece);
            }
            if let Some((b, to, s)) = end {
                map.pieces.push(Piece { beat: b, sec: s, kind: Kind::Steady(to) });
            }
        }
        map
    }

    fn piece_at(&self, beat: f64) -> &Piece {
        let i = self.pieces.partition_point(|p| p.beat <= beat).max(1) - 1;
        &self.pieces[i]
    }

    pub fn seconds(&self, beat: f64) -> f64 {
        let p = self.piece_at(beat);
        p.sec + p.kind.seconds(beat - p.beat)
    }

    /// The beat heard at a time: the reverse of `seconds`.
    pub fn beat(&self, seconds: f64) -> f64 {
        let i = self.pieces.partition_point(|p| p.sec <= seconds).max(1) - 1;
        let p = &self.pieces[i];
        match &p.kind {
            Kind::Steady(bpm) => p.beat + (seconds - p.sec) * bpm / 60.0,
            Kind::Ramp { over, to, secs, .. } => {
                let s = seconds - p.sec;
                if s >= secs[RAMP_STEPS] {
                    return p.beat + over + (s - secs[RAMP_STEPS]) * to / 60.0;
                }
                // (its step, then the beat in it: the seconds only grow with the beats)
                let k = secs.partition_point(|v| *v <= s).clamp(1, RAMP_STEPS) - 1;
                let step = over / RAMP_STEPS as f64;
                let (mut lo, mut hi) = (k as f64 * step, (k + 1) as f64 * step);
                for _ in 0..40 {
                    let mid = 0.5 * (lo + hi);
                    if p.kind.seconds(mid) < s {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                p.beat + 0.5 * (lo + hi)
            }
        }
    }

    pub fn tempo_at(&self, beat: f64) -> f64 {
        let p = self.piece_at(beat);
        p.kind.bpm(beat - p.beat)
    }

    /// Where the tempo changes, for what hears it (knobs in beats): every change, and through a
    /// ramp, every 64th of it.
    pub fn changes(&self) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        for p in &self.pieces {
            match &p.kind {
                Kind::Steady(bpm) => out.push((p.beat, *bpm)),
                Kind::Ramp { over, .. } => {
                    out.extend((0..64).map(|k| {
                        let x = over * k as f64 / 64.0;
                        (p.beat + x, p.kind.bpm(x))
                    }));
                }
            }
        }
        out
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
    /// A recording into the node's input from here, the whole of it (cut at the sample `until`,
    /// where its pattern ends).
    Feed {
        sound: Arc<Sound>,
        until: Option<u64>,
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
    /// For a recording fed: the beat its pattern ends at, where it is cut.
    until: Option<f64>,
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
    // (a pattern that says its length cuts what it plays there: notes, voices, recordings)
    let cut = match (cut, p.length) {
        (Some(c), Some(l)) => Some(c.min(l)),
        (c, l) => c.or(l),
    };
    for ev in &p.events {
        if cut.is_some_and(|c| ev.time >= c) {
            continue;
        }
        let mut push = |beat: f64, verb: Verb| {
            let seq = out.len() as u64;
            out.push(Abs {
                beat,
                seq,
                target: ev.target.clone(),
                verb,
                instance,
                label: ev.label.as_ref().map(|l| l.0.clone()),
                until: None,
            });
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
            Verb::Feed { .. } => {
                push(offset + ev.time, ev.verb.clone());
                out.last_mut().unwrap().until = cut.map(|c| offset + c);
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
                until: None,
            });
            *len
        }
    };
    abs.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.seq.cmp(&b.seq)));
    let first = match start {
        Start::Pattern { tempo: Some(bpm), .. } => Some((0.0, *bpm)),
        _ => None,
    };
    let changes: Vec<TempoChange> = first
        .map(|(beat, bpm)| TempoChange::At { beat, bpm })
        .into_iter()
        .chain(abs.iter().filter(|a| a.target == CLOCK).filter_map(|a| match &a.verb {
            Verb::Tempo { bpm } => Some(TempoChange::At { beat: a.beat, bpm: *bpm }),
            Verb::Ramp { from, to, over, shape, .. } => {
                Some(TempoChange::Ramp { beat: a.beat, from: *from, to: *to, over: *over, shape: *shape })
            }
            _ => None,
        }))
        .collect();
    let tempo = TempoMap::with(&changes);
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
            Verb::Set { knob, value, beats, .. } => {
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
            // (the whole recording, as it is: no command changes it)
            Verb::Feed { path, .. } => {
                let Some(sound) = project.fed.get(path) else { continue };
                let until = a.until.map(|b| frame(b).max(at));
                list.push((at, a.seq, Action::Feed { sound: sound.clone(), until }));
            }
            Verb::Tempo { .. } | Verb::Bend { .. } => {}
        }
    }
    let heard = tempo.changes();
    for node in &in_beats {
        let list = actions.get_mut(node).unwrap();
        for &(beat, bpm) in &heard {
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
