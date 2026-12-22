//! What the views draw, worked out from the files: where each node sits in the graph, the blocks
//! of the song, the notes and knob changes of a pattern. Pure: the views only paint it.

use std::collections::{BTreeMap, BTreeSet};

use crate::project::{Project, CLOCK, OUT, SONG};
use crate::score::{Shape, Verb};
use crate::timeline::{TempoMap, DEFAULT_TEMPO};

/// Where a node sits: its column (sound goes left to right) and its row in that column.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub name: String,
    pub column: usize,
    pub row: usize,
    pub wired: bool,
}

/// Columns by the longest path from a node nothing feeds; `out` alone in the last column; nodes
/// that are not in the graph in rows of their own below it, as wide as it (so that they do not
/// make it wider).
pub fn graph(p: &Project) -> Vec<Placed> {
    let wired: BTreeSet<&str> = p.edges.iter().flat_map(|e| [e.from.as_str(), e.to.as_str()]).filter(|n| *n != OUT).collect();
    let unwired: Vec<&str> = p.nodes.keys().map(|s| s.as_str()).filter(|n| !wired.contains(n)).collect();
    // Longest path from a source: a node's column is one more than its deepest input's.
    let mut depth: BTreeMap<&str, usize> = BTreeMap::new();
    // (sound that goes round in a circle: the wire back into a node being worked out is left out)
    fn depth_of<'a>(p: &'a Project, n: &'a str, memo: &mut BTreeMap<&'a str, usize>, visiting: &mut Vec<&'a str>) -> usize {
        if let Some(d) = memo.get(n) {
            return *d;
        }
        if visiting.contains(&n) {
            return 0;
        }
        visiting.push(n);
        let mut d = 0;
        for e in p.edges.iter().filter(|e| e.to == n) {
            if !visiting.contains(&e.from.as_str()) {
                d = d.max(depth_of(p, &e.from, memo, visiting) + 1);
            }
        }
        visiting.pop();
        memo.insert(n, d);
        d
    }
    for n in &wired {
        depth_of(p, n, &mut depth, &mut Vec::new());
    }
    let last = depth.values().copied().max().map(|d| d + 1).unwrap_or(0);
    let mut columns: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for n in &wired {
        columns.entry(depth[n]).or_default().push(n.to_string());
    }
    let rows = columns.values().map(Vec::len).max().unwrap_or(usize::from(!p.edges.is_empty()));
    let mut out = Vec::new();
    for (column, names) in columns {
        for (row, name) in names.into_iter().enumerate() {
            out.push(Placed { name, column, row, wired: true });
        }
    }
    if !p.edges.is_empty() {
        out.push(Placed { name: OUT.into(), column: last, row: 0, wired: true });
    }
    // (as wide as the graph, `out` too; three across when there is no graph)
    let across = if p.edges.is_empty() { 3 } else { last + 1 };
    for (k, n) in unwired.iter().enumerate() {
        out.push(Placed { name: n.to_string(), column: k % across, row: rows + k / across, wired: false });
    }
    out
}

/// A block of the song: a pattern played from `beat`, `beats` long.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub pattern: String,
    pub beat: f64,
    pub beats: f64,
    /// The row it is drawn on: one for each pattern, in the order they first play.
    pub row: usize,
    /// Its `play` line in the song.
    pub line: usize,
}

/// The patterns the song plays, each `play` a block.
pub fn song_blocks(p: &Project) -> Vec<Block> {
    let Some(song) = p.patterns.get(SONG) else { return Vec::new() };
    let mut rows: Vec<String> = Vec::new();
    let mut out = Vec::new();
    let mut events: Vec<_> = song.events.iter().collect();
    events.sort_by(|a, b| a.time.total_cmp(&b.time));
    for ev in events {
        let Verb::Play { len, .. } = &ev.verb else { continue };
        if !p.patterns.contains_key(&ev.target) {
            continue;
        }
        let one = len.unwrap_or_else(|| p.pattern_length(&ev.target, &mut Vec::new()).unwrap_or(0.0));
        let row = match rows.iter().position(|r| r == &ev.target) {
            Some(r) => r,
            None => {
                rows.push(ev.target.clone());
                rows.len() - 1
            }
        };
        out.push(Block { pattern: ev.target.clone(), beat: ev.time, beats: one, row, line: ev.line });
    }
    out
}

/// How many beats a recording fed at `beat` of a pattern covers (it is as many seconds long as it
/// is: the tempo only says how many beats that is), at the pattern's tempo (its own tempo
/// commands, else the song's; 120 if none).
pub fn fed_beats(p: &Project, pattern: &str, beat: f64, path: &str) -> f64 {
    let seconds = p.fed.get(path).map_or(1.0, |s| s.seconds());
    let tempos = |name: &str| -> Vec<(f64, f64)> {
        let Some(pat) = p.patterns.get(name) else { return Vec::new() };
        let mut t: Vec<(f64, f64)> = pat
            .events
            .iter()
            .filter_map(|e| if let Verb::Tempo { bpm } = e.verb { (e.target == CLOCK).then_some((e.time, bpm)) } else { None })
            .collect();
        t.sort_by(|a, b| a.0.total_cmp(&b.0));
        t
    };
    let mut changes = tempos(pattern);
    if changes.is_empty() && pattern != SONG {
        changes = tempos(SONG);
    }
    let map = TempoMap::new(&changes);
    map.beat(map.seconds(beat) + seconds) - beat
}

/// A time a pattern plays in the song, from a beat of the song to another.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub pattern: String,
    pub from: f64,
    pub to: f64,
}

/// Each time a pattern plays in the song: its blocks, the patterns those play, and so on.
pub fn song_spans(p: &Project) -> Vec<Span> {
    // (cut as the player cuts them: `len`, and a pattern's own length, end what plays inside)
    fn plays(p: &Project, name: &str, at: f64, cut: Option<f64>, depth: usize, out: &mut Vec<Span>) {
        let Some(pattern) = p.patterns.get(name).filter(|_| depth <= 64) else { return };
        for ev in &pattern.events {
            let Verb::Play { len, .. } = &ev.verb else { continue };
            let Some(played) = p.patterns.get(&ev.target) else { continue };
            let ends = [*len, played.length, cut.map(|c| c - ev.time)];
            let cut = ends.into_iter().flatten().reduce(f64::min);
            let beats = cut.unwrap_or_else(|| p.pattern_length(&ev.target, &mut Vec::new()).unwrap_or(0.0));
            if beats > 0.0 {
                let from = at + ev.time;
                out.push(Span { pattern: ev.target.clone(), from, to: from + beats });
                plays(p, &ev.target, from, cut, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    plays(p, SONG, 0.0, p.patterns.get(SONG).and_then(|s| s.length), 0, &mut out);
    out
}

/// Where in a pattern the song's playhead is, if the pattern plays then (more than once at a time:
/// in the one that started last).
pub fn local_beat(spans: &[Span], pattern: &str, song_beat: f64) -> Option<f64> {
    if pattern == SONG {
        return Some(song_beat);
    }
    let playing = spans.iter().filter(|s| s.pattern == pattern && s.from <= song_beat && song_beat < s.to);
    playing.map(|s| song_beat - s.from).min_by(f64::total_cmp)
}

/// A pattern, as its commands are drawn.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drawn {
    pub length: f64,
    pub notes: Vec<Note>,
    /// One lane per node and knob that the pattern changes.
    pub lanes: Vec<Lane>,
    /// Patterns and voices played (a sound, another pattern).
    pub plays: Vec<Play>,
    pub tempos: Vec<(f64, f64)>,
    pub lowest: f64,
    pub highest: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub beat: f64,
    pub beats: f64,
    pub pitch: f64,
    pub vel: f64,
    pub node: String,
    /// The line of the pattern's file it was written on.
    pub line: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Lane {
    pub node: String,
    pub knob: String,
    pub min: f64,
    pub max: f64,
    /// The knob's value through the pattern: (beat, value), straight lines between (a ramp's
    /// shape is followed).
    pub points: Vec<(f64, f64)>,
    /// A knob of choices: the one it starts at and each one it is set to, by name, at its beat.
    pub named: Vec<(f64, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    pub beat: f64,
    pub beats: Option<f64>,
    pub target: String,
    pub is_pattern: bool,
    pub line: usize,
    /// A `feed` line's recording (then `target` is the node it goes into).
    pub feed: Option<String>,
}

/// A knob's changes in a pattern: (beat, over beats, from, to, shape); a `set` is over 0 beats.
type Changes = Vec<(f64, f64, Option<f64>, f64, Shape)>;

pub fn pattern(p: &Project, name: &str) -> Drawn {
    let Some(pat) = p.patterns.get(name) else { return Drawn::default() };
    let mut d = Drawn { length: p.pattern_length(name, &mut Vec::new()).unwrap_or(0.0), ..Drawn::default() };
    let mut events: Vec<_> = pat.events.iter().collect();
    events.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.line.cmp(&b.line)));
    let mut lanes: BTreeMap<(String, String), Changes> = BTreeMap::new();
    for ev in &events {
        match &ev.verb {
            Verb::Note { pitch, vel, len } => {
                d.notes.push(Note { beat: ev.time, beats: *len, pitch: *pitch, vel: *vel, node: ev.target.clone(), line: ev.line })
            }
            Verb::Play { len, .. } => {
                let is_pattern = p.patterns.contains_key(&ev.target);
                let one = match (len, is_pattern) {
                    (Some(l), _) => Some(*l),
                    (None, true) => p.pattern_length(&ev.target, &mut Vec::new()).ok(),
                    (None, false) => None,
                };
                d.plays.push(Play { beat: ev.time, beats: one, target: ev.target.clone(), is_pattern, line: ev.line, feed: None });
            }
            Verb::Set { knob, value, .. } => {
                lanes.entry((ev.target.clone(), knob.clone())).or_default().push((ev.time, 0.0, Some(*value), *value, Shape::Linear))
            }
            Verb::Ramp { knob, from, to, over, shape, .. } => {
                // (the clock's: where it ends, said in the tempo's lane)
                if ev.target == CLOCK {
                    d.tempos.push((ev.time + over, *to));
                }
                lanes.entry((ev.target.clone(), knob.clone())).or_default().push((ev.time, *over, *from, *to, *shape))
            }
            Verb::Tempo { bpm } => {
                d.tempos.push((ev.time, *bpm));
                lanes.entry((CLOCK.to_string(), "tempo".to_string())).or_default().push((ev.time, 0.0, Some(*bpm), *bpm, Shape::Linear))
            }
            Verb::Bend { .. } => {} // (a named note's: shown in the code)
            Verb::Feed { path, .. } => d.plays.push(Play {
                beat: ev.time,
                beats: Some(fed_beats(p, name, ev.time, path)),
                target: ev.target.clone(),
                is_pattern: false,
                line: ev.line,
                feed: Some(path.clone()),
            }),
        }
    }
    for ((node, knob), changes) in lanes {
        // (a knob: its range, from where its code starts it; the tempo: the range of its values,
        // from the first, with room around them)
        let mut choices: &[String] = &[];
        let (min, max, start) = if node == CLOCK {
            let values: Vec<f64> = changes.iter().flat_map(|c| c.2.into_iter().chain([c.3])).collect();
            let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            let room = ((hi - lo) * 0.1).max(10.0);
            (lo - room, hi + room, changes.first().map_or(DEFAULT_TEMPO, |c| c.2.unwrap_or(c.3)))
        } else {
            let Some(n) = p.nodes.get(&node) else { continue };
            let Some(k) = n.knob(&knob) else { continue };
            let k = &n.knobs[k];
            choices = &k.choices;
            (k.min, k.max, k.default)
        };
        let name = |v: f64| choices.get(v.round().max(0.0) as usize).cloned();
        let named: Vec<(f64, String)> =
            std::iter::once((0.0, start)).chain(changes.iter().map(|c| (c.0, c.3))).filter_map(|(b, v)| Some((b, name(v)?))).collect();
        // The value from the pattern's start, as the commands move it.
        let mut value = start;
        let mut points = vec![(0.0, value)];
        for (beat, over, from, to, shape) in changes {
            points.push((beat, value));
            if over == 0.0 {
                value = to;
                points.push((beat, value));
                continue;
            }
            let start = from.unwrap_or(value);
            points.push((beat, start));
            for i in 1..=16 {
                let t = i as f64 / 16.0;
                let v = match shape {
                    Shape::Linear => start + (to - start) * t,
                    Shape::Smooth => start + (to - start) * t * t * (3.0 - 2.0 * t),
                    Shape::Exp if start > 0.0 && to > 0.0 => start * (to / start).powf(t),
                    Shape::Exp => start + (to - start) * t,
                };
                points.push((beat + over * t, v));
            }
            value = to;
        }
        points.push((d.length.max(points.last().map(|p| p.0).unwrap_or(0.0)), value));
        d.lanes.push(Lane { node, knob, min, max, points, named });
    }
    let (lo, hi) = d.notes.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), n| (lo.min(n.pitch), hi.max(n.pitch)));
    // At least an octave in view, with a little room above and below.
    (d.lowest, d.highest) = if lo.is_finite() { ((lo - 2.0).floor(), (hi + 2.0).ceil().max(lo + 12.0)) } else { (48.0, 72.0) };
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::starter;

    fn starter_project() -> Project {
        starter_with(&[])
    }

    /// The starter song, with more files.
    fn starter_with(more: &[(&str, &str)]) -> Project {
        // (one folder each: the tests run at the same time)
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("plaindaw-layout-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in starter::FILES.iter().chain(more) {
            let full = dir.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        let p = crate::project::load(&dir).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        p
    }

    #[test]
    fn the_graph_goes_left_to_right() {
        let placed = graph(&starter_project());
        let col = |n: &str| placed.iter().find(|p| p.name == n).unwrap().column;
        assert!(col("bass") < col("echo") && col("keys") < col("echo") && col("echo") < col("out"));
        assert_eq!(col("kick"), col("bass"));
        assert!(placed.iter().all(|p| p.wired));
    }

    #[test]
    fn nodes_not_in_the_graph_go_below_it() {
        let spare = "in notes\nout audio\nvoice {\n out = 0\n}\n";
        let more: Vec<(&str, &str)> =
            (0..4).map(|k| (["nodes/a.node", "nodes/b.node", "nodes/c.node", "nodes/d.node"][k], spare)).collect();
        let placed = graph(&starter_with(&more));
        let wired: Vec<&Placed> = placed.iter().filter(|p| p.wired).collect();
        let (columns, rows) = (wired.iter().map(|p| p.column).max().unwrap() + 1, wired.iter().map(|p| p.row).max().unwrap() + 1);
        let spare: Vec<(usize, usize)> = placed.iter().filter(|p| !p.wired).map(|p| (p.column, p.row)).collect();
        // As wide as the graph (no wider), in the rows after it.
        assert_eq!(spare, (0..4).map(|k| (k % columns, rows + k / columns)).collect::<Vec<_>>());
        assert!(spare.iter().all(|&(c, _)| c < columns));
    }

    #[test]
    fn the_song_is_blocks_of_patterns() {
        let blocks = song_blocks(&starter_project());
        let of = |n: &str| blocks.iter().filter(|b| b.pattern == n).count();
        assert_eq!((of("beat"), of("bassline"), of("chords")), (8, 4, 2));
        let chords: Vec<f64> = blocks.iter().filter(|b| b.pattern == "chords").map(|b| b.beat).collect();
        assert_eq!(chords, vec![16.0, 24.0]);
    }

    #[test]
    fn the_playhead_is_found_in_a_pattern_at_any_depth() {
        let spans = song_spans(&starter_project());
        assert_eq!(local_beat(&spans, "chords", 26.5), Some(2.5));
        assert_eq!(local_beat(&spans, "chords", 10.0), None);
        assert_eq!(local_beat(&spans, "song", 10.0), Some(10.0));
        // A verse plays a fill, which plays a roll: at 4 whole, at 20 the first 6 beats of it only.
        let spans = song_spans(&starter_with(&[
            ("score/song.pat", "4 verse play\n20 verse play len 6\n"),
            ("score/verse.pat", "length 8\n0 kick note C2\n4 fill play\n6 fill play\n"),
            ("score/fill.pat", "0 kick note C2\n1 roll play\n"),
            ("score/roll.pat", "length 2\n0 hat note C5\n1 hat note C5\n"),
        ]));
        assert_eq!(local_beat(&spans, "verse", 5.0), Some(1.0));
        assert_eq!(local_beat(&spans, "fill", 8.5), Some(0.5));
        assert_eq!(local_beat(&spans, "roll", 9.5), Some(0.5));
        assert_eq!(local_beat(&spans, "roll", 11.5), Some(0.5)); // (the second fill's)
        assert_eq!(local_beat(&spans, "roll", 12.5), None); // (cut by the verse's length)
        assert_eq!(local_beat(&spans, "roll", 25.5), Some(0.5));
        assert_eq!(local_beat(&spans, "fill", 26.5), None); // (cut by the `len` it is played with)
        assert_eq!(local_beat(&spans, "fill", 6.0), None);
    }

    #[test]
    fn a_pattern_is_notes_and_lanes() {
        let p = starter_project();
        let d = pattern(&p, "bassline");
        assert_eq!(d.length, 8.0);
        assert_eq!(d.notes.len(), 8);
        assert_eq!(d.notes[0].line, 3); // (the ramp is line 2, before it in the file)
        assert_eq!(d.lanes.len(), 1);
        let lane = &d.lanes[0];
        assert_eq!((lane.node.as_str(), lane.knob.as_str()), ("bass", "cutoff"));
        assert_eq!(lane.points.first(), Some(&(0.0, 900.0)));
        assert!((lane.points.last().unwrap().1 - 2400.0).abs() < 1e-9);
        assert!(d.lowest <= 28.0 && d.highest >= 36.0);
        let s = pattern(&p, "song");
        assert_eq!(s.plays.len(), 8 + 4 + 2);
        assert_eq!(s.tempos, vec![(0.0, 112.0)]);
    }
}
