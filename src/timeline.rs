//! Patterns played into one timeline: what each node is told, at which sample.
//!
//! Commands are in beats. The clock's `tempo` commands, wherever they are, make the tempo map that
//! turns beats into seconds; instruments only ever see seconds and samples.

use std::collections::BTreeMap;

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
    NoteOn { id: u64, pitch: f64, vel: f64, from: f64 },
    NoteOff { id: u64 },
    Set { knob: usize, value: f64 },
    Ramp { knob: usize, from: Option<f64>, to: f64, frames: u64, shape: Shape },
}

impl Action {
    /// At the same sample: notes end, then knobs change, then notes start (and see the new knobs).
    fn rank(&self) -> u8 {
        match self {
            Action::NoteOff { .. } => 0,
            Action::Set { .. } | Action::Ramp { .. } => 1,
            Action::NoteOn { .. } => 2,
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
    Pattern(String),
    Note { node: String, pitch: f64, vel: f64, len: f64 },
}

impl Default for Start {
    fn default() -> Self {
        Start::Pattern(SONG.to_string())
    }
}

struct Abs {
    beat: f64,
    seq: u64,
    target: String,
    verb: Verb,
}

fn expand(project: &Project, name: &str, offset: f64, cut: Option<f64>, out: &mut Vec<Abs>, depth: usize) -> Result<(), Diag> {
    if depth > 64 {
        return Err(Diag::new(format!("patterns are nested more than 64 deep, at `{name}`")));
    }
    let p = &project.patterns[name];
    for ev in &p.events {
        if cut.is_some_and(|c| ev.time >= c) {
            continue;
        }
        let mut push = |beat: f64, verb: Verb| {
            let seq = out.len() as u64;
            out.push(Abs { beat, seq, target: ev.target.clone(), verb });
        };
        match &ev.verb {
            Verb::Play { len, times, .. } if project.patterns.contains_key(&ev.target) => {
                let one = match len {
                    Some(l) => *l,
                    None => project.pattern_length(&ev.target, &mut Vec::new())?,
                };
                for k in 0..*times {
                    let start = ev.time + k as f64 * one;
                    if cut.is_some_and(|c| start >= c) {
                        break;
                    }
                    let mut inner = len.map(|_| one);
                    if let Some(c) = cut {
                        inner = Some(inner.map_or(c - start, |i| i.min(c - start)));
                    }
                    expand(project, &ev.target, offset + start, inner, out, depth + 1)?;
                }
            }
            Verb::Play { from, len, vel, times } => {
                for k in 0..*times {
                    let start = ev.time + k as f64 * len.unwrap_or(0.0);
                    if cut.is_some_and(|c| start >= c) {
                        break;
                    }
                    let len = match (len, cut) {
                        (Some(l), Some(c)) => Some(l.min(c - start)),
                        (None, Some(c)) => Some(c - start),
                        (l, None) => *l,
                    };
                    push(offset + start, Verb::Play { from: *from, len, vel: *vel, times: 1 });
                }
            }
            Verb::Note { pitch, vel, len } => {
                let len = cut.map_or(*len, |c| len.min(c - ev.time));
                push(offset + ev.time, Verb::Note { pitch: *pitch, vel: *vel, len });
            }
            other => push(offset + ev.time, other.clone()),
        }
    }
    Ok(())
}

pub fn build(project: &Project, start: &Start, rate: f64) -> Result<Timeline, Diag> {
    let mut abs = Vec::new();
    let end_beat = match start {
        Start::Pattern(name) => {
            if !project.patterns.contains_key(name) {
                let what = if name == SONG {
                    "there is no song: the song is the pattern score/song.pat".to_string()
                } else {
                    format!("there is no pattern `{name}`.{}", did_you_mean(name, project.patterns.keys().map(|s| s.as_str())))
                };
                return Err(Diag::new(what));
            }
            expand(project, name, 0.0, None, &mut abs, 0)?;
            project.pattern_length(name, &mut Vec::new())?
        }
        Start::Note { node, pitch, vel, len } => {
            match project.nodes.get(node) {
                None => return Err(Diag::new(format!("there is no node `{node}`.{}", did_you_mean(node, project.names())))),
                Some(n) if !n.plays_notes() => return Err(Diag::new(format!("`{node}` plays no notes: it has no `voice`"))),
                _ => {}
            }
            abs.push(Abs { beat: 0.0, seq: 0, target: node.clone(), verb: Verb::Note { pitch: *pitch, vel: *vel, len: *len } });
            *len
        }
    };
    abs.sort_by(|a, b| a.beat.total_cmp(&b.beat).then(a.seq.cmp(&b.seq)));
    let changes: Vec<(f64, f64)> =
        abs.iter().filter_map(|a| if let Verb::Tempo { bpm } = a.verb { Some((a.beat, bpm)) } else { None }).collect();
    let tempo = TempoMap::new(&changes);
    let frame = |beat: f64| (tempo.seconds(beat) * rate).round() as u64;
    let mut actions: BTreeMap<String, Vec<(u64, u64, Action)>> = BTreeMap::new();
    let mut next_id = 0u64;
    for a in &abs {
        if a.target == CLOCK {
            continue;
        }
        let node = &project.nodes[&a.target];
        let list = actions.entry(a.target.clone()).or_default();
        let at = frame(a.beat);
        let mut note = |pitch: f64, vel: f64, from: f64, len: Option<f64>, list: &mut Vec<(u64, u64, Action)>| {
            let id = next_id;
            next_id += 1;
            list.push((at, a.seq, Action::NoteOn { id, pitch, vel, from }));
            if let Some(len) = len {
                let off = frame(a.beat + len).max(at + 1);
                list.push((off, a.seq, Action::NoteOff { id }));
            }
        };
        match &a.verb {
            Verb::Note { pitch, vel, len } => note(*pitch, *vel, 0.0, Some(*len), list),
            Verb::Play { from, len, vel, .. } => note(PLAY_PITCH, vel.unwrap_or(PLAY_VEL), from.unwrap_or(0.0), *len, list),
            Verb::Set { knob, value } => list.push((at, a.seq, Action::Set { knob: node.knob(knob).unwrap(), value: *value })),
            Verb::Ramp { knob, from, to, over, shape } => {
                let frames = (frame(a.beat + over).saturating_sub(at)).max(1);
                list.push((at, a.seq, Action::Ramp { knob: node.knob(knob).unwrap(), from: *from, to: *to, frames, shape: *shape }));
            }
            Verb::Tempo { .. } => {}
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
