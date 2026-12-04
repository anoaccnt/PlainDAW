//! The commands of one pattern (the one picked in the song along the bottom), as code or drawn.
//! As code: its file. Drawn: what it plays (other patterns, sounds) at the top, its notes as a
//! piano roll, and a lane for each knob it moves. Ctrl+wheel zooms along time, Ctrl+Shift+wheel
//! stretches the roll's rows; the wheel scrolls.
//!
//! A few edits, each written into the pattern's file at once: a click on an empty spot of the
//! roll adds a note for the instrument picked (a grid step long); a note dragged moves (in time and
//! pitch), its right end lengthens it. Each block of what it plays is a `play` line, edited as a
//! note is, with no end to drag and only along: a click on an empty spot of a row plays that row's
//! pattern there; dragged, a block moves in time (another pattern there: delete it, click the
//! other's row). Delete (the
//! pointer over one) or the right-click menu deletes either. A right-click on an empty spot plays a pattern there, or a new one. A note or block
//! clicked (dragged, right-clicked, or just added) is the one chosen, drawn in the pick's colour:
//! Delete deletes it (else what the pointer is over); Escape, or a click on an empty spot where no
//! note is added, lets it go. A drag on an empty spot of the roll draws a note: as long as the
//! drag goes, to the grid. Several are chosen together: Ctrl+click adds one or takes it out,
//! Ctrl+drag from an empty spot draws a box that adds what it touches; one of them dragged
//! moves them all, Delete deletes them all. The edits snap to a
//! grid (by the zoom, or one picked), or (snap off, in the right-click menu's Grid) to a hundredth
//! of a beat.

use std::collections::BTreeSet;

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke};

use super::editing;
use super::layout::{local_beat, pattern, Drawn};
use super::{header, show_code, theme, Ask, Cx, FileText, Mode, TimeZoom, View};
use crate::project::{Project, SONG};
use crate::score::note_name;

const KEYS: f32 = 64.0; // the column of names at the left
                        // (a row of what the pattern plays, and a knob's lane, in semitones of the roll: the vertical
                        // zoom stretches them all alike)
const PLAYS: f32 = 2.0;
const LANE: f32 = 5.0;
/// A recording is summed up for drawing by the lowest and highest of every this many frames.
const WAVE: usize = 256;

/// A recording summed up for drawing: the lowest and highest of every `WAVE` frames (of both sides).
type Wave = std::sync::Arc<Vec<(f32, f32)>>;

pub struct Commands {
    mode: Mode,
    zoom: TimeZoom,
    text: FileText,
    /// What a drag is doing, and where it began.
    drag: Option<(Hit, egui::Pos2)>,
    /// The notes and blocks chosen: their pattern, and their lines there.
    chosen: (String, BTreeSet<usize>),
    /// A box being drawn (Ctrl+drag) to choose what it touches: where it began, from the view's
    /// corner.
    boxing: Option<egui::Vec2>,
    /// A note being drawn by a drag on an empty spot of the roll: its beat and pitch (its length
    /// follows the pointer until it is let go).
    sketch: Option<(f64, f64)>,
    /// What a right-click menu is for, and the name typed there for a new pattern (once asked for).
    menu: Option<Hit>,
    naming: Option<String>,
    /// A note's pitch typed in the right-click menu (a name, or a number: between semitones too).
    pitch_typed: String,
    /// The pitches the roll shows, for the pattern shown: they only grow while it is shown, so a
    /// note added or moved does not move the rows under the pointer.
    range: Option<(String, f64, f64)>,
    /// The grid the edits snap to (none: by the zoom), and whether they snap.
    grid: Option<f64>,
    snap: bool,
    /// Each recording fed, summed up for drawing: by its path, with the sound it was summed from.
    waves: std::collections::HashMap<String, (std::sync::Arc<crate::lang::vm::Sound>, Wave)>,
}

/// The grids a pattern's edits can snap to, in beats.
const GRIDS: [(f64, &str); 9] = [
    (4.0, "4 beats"),
    (2.0, "2 beats"),
    (1.0, "1 beat"),
    (0.5, "1/2 beat"),
    (1.0 / 3.0, "1/3 beat"),
    (0.25, "1/4 beat"),
    (1.0 / 6.0, "1/6 beat"),
    (0.125, "1/8 beat"),
    (0.0625, "1/16 beat"),
];

/// The grid under a timeline, from `top` to `bottom`: a line at each bar, each beat and each step
/// of the grid (`step`, when it snaps finer than a beat), as many as are far enough apart to read,
/// over the beats shown (`shown`) up to `end`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn grid_lines(
    painter: &egui::Painter,
    t: &theme::Palette,
    x: impl Fn(f64) -> f32,
    beat_width: f32,
    step: Option<f64>,
    shown: (f64, f64),
    end: f64,
    (top, bottom): (f32, f32),
) {
    let (from, to) = (shown.0.max(0.0), shown.1.min(end));
    let unit = match step {
        Some(s) if s < 1.0 && s as f32 * beat_width >= 6.0 => s,
        _ if beat_width >= 6.0 => 1.0,
        _ => 4.0,
    };
    let mut k = (from / unit).floor() as i64;
    while (k as f64) * unit <= to {
        let b = k as f64 * unit;
        if b > 0.0 && b < end {
            let level = if (b / 4.0).fract().abs() < 1e-9 {
                theme::Grid::Bar
            } else if b.fract().abs() < 1e-9 {
                theme::Grid::Beat
            } else {
                theme::Grid::Step
            };
            theme::grid(painter, pos2(x(b), top), pos2(x(b), bottom), level, t);
        }
        k += 1;
    }
}

/// A view's Grid in its right-click menu: what its edits snap to (by the zoom, `by_zoom` now, or
/// one picked), and whether they snap at all (else to a hundredth of a beat).
pub(crate) fn grid_menu(ui: &mut egui::Ui, grid: &mut Option<f64>, snap: &mut bool, by_zoom: f64) {
    let said = match grid {
        None => format!("Grid: {} (by the zoom)", grid_name(by_zoom)),
        Some(g) => format!("Grid: {}", grid_name(*g)),
    };
    let said = if *snap { said } else { format!("{said}, no snap") };
    ui.menu_button(said, |ui| {
        super::theme::menu(ui);
        if ui.selectable_label(grid.is_none(), "By the zoom").clicked() {
            *grid = None;
            ui.close();
        }
        for (g, name) in GRIDS {
            if ui.selectable_label(*grid == Some(g), name).clicked() {
                *grid = Some(g);
                *snap = true;
                ui.close();
            }
        }
        ui.separator();
        theme::menu_checkbox(ui, snap, "Snap").on_hover_text("off: to a hundredth of a beat");
    });
}

/// A grid, said.
fn grid_name(step: f64) -> String {
    GRIDS
        .iter()
        .find(|(g, _)| (g - step).abs() < 1e-9)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("{} beat", crate::edit::number(step)))
}

/// What is under the pointer: a note (its end: to lengthen it), a block of what the pattern plays
/// (its `play` line), or an empty spot (of the roll: a pitch; of a row of blocks: what it plays).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Hit {
    Note {
        line: usize,
        beat: f64,
        beats: f64,
        pitch: f64,
        end: bool,
    },
    Play {
        line: usize,
        beat: f64,
        one: Option<f64>,
        target: String,
        is_pattern: bool,
    },
    Empty {
        beat: f64,
        pitch: Option<f64>,
        row: Option<String>,
    },
    /// The pattern's end: dragged, its length.
    Length {
        beats: f64,
    },
}

/// The grid a pattern's edits snap to, by how wide a beat is drawn: quarters, halves or beats.
pub(crate) fn grid(beat_width: f32) -> f64 {
    if beat_width >= 96.0 {
        0.25
    } else if beat_width >= 48.0 {
        0.5
    } else {
        1.0
    }
}

/// The lines a drag of `hit` moves: the group chosen, when it grabbed one of them to move it (not
/// to lengthen it), else its own.
pub(crate) fn moving(hit: &Hit, group: &BTreeSet<usize>) -> Vec<usize> {
    match hit {
        Hit::Note { line, end: false, .. } | Hit::Play { line, .. } if group.len() > 1 && group.contains(line) => {
            group.iter().copied().collect()
        }
        Hit::Note { line, .. } | Hit::Play { line, .. } => vec![*line],
        _ => Vec::new(),
    }
}

/// The notes and blocks a box drawn over a view touches: their lines.
pub(crate) fn boxed(hits: &[(Rect, Hit)], area: Rect) -> BTreeSet<usize> {
    hits.iter()
        .filter_map(|(r, h)| match h {
            Hit::Note { line, end: false, .. } | Hit::Play { line, .. } if r.intersects(area) => Some(*line),
            _ => None,
        })
        .collect()
}

/// A box being drawn to choose what it touches: its outline, in the pick's colour.
pub(crate) fn draw_box(painter: &egui::Painter, area: Rect, t: &theme::Palette) {
    painter.rect_stroke(area, 0.0, Stroke::new(1.0, t.pick), egui::StrokeKind::Inside);
}

/// A drag's end, as the change it makes (none: nothing changed). `dx` in beats; `to`: the pitch a
/// note goes to (a block moves only in time). Times snap to `step`, or (not `snapping`) to a
/// hundredth of a beat. A note or block of the `group` chosen moves them all: the one grabbed
/// snaps, the others go as far (notes by whole semitones).
#[allow(clippy::too_many_arguments)]
pub(crate) fn dragged(
    p: &Project,
    pattern: &str,
    hit: &Hit,
    dx: f64,
    to: Option<f64>,
    step: f64,
    snapping: bool,
    group: &BTreeSet<usize>,
) -> Option<editing::Change> {
    let step = if snapping { step } else { 0.01 };
    let snap = |v: f64| (v / step).round() * step;
    let moved = dx.abs() >= step / 2.0;
    let lines = moving(hit, group);
    if lines.len() > 1 {
        return match hit {
            Hit::Note { beat, pitch, .. } => {
                let at = if moved { snap(beat + dx).max(0.0) } else { *beat };
                editing::move_group(p, pattern, &lines, at - beat, (to.unwrap_or(*pitch) - pitch).round())
            }
            Hit::Play { beat, .. } if moved => editing::move_group(p, pattern, &lines, snap(beat + dx).max(0.0) - beat, 0.0),
            _ => None,
        };
    }
    match hit {
        // (from its end as drawn, which a pattern's length may cut: not moved, nothing changed)
        Hit::Note { line, beat, beats, end: true, .. } if moved => {
            editing::note_length(p, pattern, *line, (snap(beat + beats + dx) - beat).max(step))
        }
        Hit::Note { line, beat, pitch, end: false, .. } => {
            let at = if moved { snap(beat + dx).max(0.0) } else { *beat };
            editing::move_note(p, pattern, *line, at, to.unwrap_or(*pitch))
        }
        Hit::Play { line, beat, .. } if moved => editing::move_play(p, pattern, *line, snap(beat + dx).max(0.0)),
        Hit::Length { beats } if moved => editing::set_length(p, pattern, snap(beats + dx).max(step)),
        _ => None,
    }
}

/// A right-click menu's items for what it was opened on: delete (the whole `group` chosen, when it
/// is one of them), copy where it is (for the AI); on an empty spot, a pattern played there, or a
/// new one (`naming`: its name, once New pattern… is clicked).
pub(crate) fn menu(
    ui: &mut egui::Ui,
    p: &Project,
    pattern: &str,
    hit: &Hit,
    naming: &mut Option<String>,
    group: &BTreeSet<usize>,
    asks: &mut Vec<Ask>,
) -> Option<String> {
    let file = p.patterns.get(pattern).map(|x| x.file.clone()).unwrap_or_default();
    let mut open = None;
    match hit {
        Hit::Note { line, .. } | Hit::Play { line, .. } => {
            if let Hit::Play { target, is_pattern: true, .. } = hit {
                if ui.add(theme::item("Open")).clicked() {
                    open = Some(target.clone());
                    ui.close();
                }
            }
            if ui.add(theme::item("Delete")).on_hover_text("also Delete, the pointer over it").clicked() {
                let c = if group.len() > 1 && group.contains(line) {
                    editing::delete_group(p, pattern, &group.iter().copied().collect::<Vec<_>>())
                } else {
                    editing::delete_command(p, pattern, *line)
                };
                if let Some(c) = c {
                    asks.push(Ask::Write(c));
                }
                ui.close();
            }
            let place = format!("{file}:{line}");
            if ui.add(theme::item("Copy its place")).on_hover_text(format!("{place}: to tell your AI")).clicked() {
                ui.ctx().copy_text(place);
                ui.close();
            }
        }
        Hit::Length { .. } => ui.close(),
        Hit::Empty { beat, .. } => {
            let beat = *beat;
            ui.menu_button(format!("Play here (beat {})", crate::edit::number(beat)), |ui| {
                super::theme::menu(ui);
                // (not the pattern itself, nor the song: a pattern cannot play itself)
                for name in p.patterns.keys().filter(|n| n.as_str() != SONG && n.as_str() != pattern) {
                    if ui.add(theme::item(name.as_str())).clicked() {
                        if let Some(c) = editing::add_play(p, pattern, name, beat) {
                            asks.push(Ask::Write(c));
                        }
                        ui.close();
                    }
                }
            });
            // (the item, then in its place its name typed: the cursor in it)
            let id = ui.make_persistent_id("new pattern's name");
            match naming {
                None => {
                    if ui.add(theme::item("New pattern…")).on_hover_text("four beats long, empty, played here").clicked() {
                        *naming = Some(String::new());
                        ui.memory_mut(|m| m.request_focus(id));
                    }
                }
                Some(typed) => {
                    let ok = editing::name_ok(p, typed.trim());
                    let t = theme::palette(ui);
                    let ink = if ok || typed.is_empty() { t.fg } else { t.bad };
                    let field = egui::TextEdit::singleline(typed)
                        .id(id)
                        .hint_text(theme::hint("its name, then Enter"))
                        .text_color(ink)
                        .desired_width(200.0);
                    let r = theme::framed(ui, |ui| ui.add(field)).on_hover_text("a new pattern, four beats long, empty, played here");
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && ok {
                        if let Some(c) = editing::new_pattern(p, pattern, typed.trim(), beat) {
                            asks.push(Ask::Write(c));
                        }
                        *naming = None;
                        ui.close();
                    }
                }
            }
        }
    }
    open
}

impl Commands {
    pub fn new() -> Self {
        Commands {
            mode: Mode::Code,
            zoom: TimeZoom::new(48.0, (6.0, 400.0), 11.0, (4.0, 40.0)),
            text: FileText::default(),
            drag: None,
            menu: None,
            naming: None,
            pitch_typed: String::new(),
            range: None,
            chosen: (String::new(), BTreeSet::new()),
            boxing: None,
            sketch: None,
            grid: None,
            snap: true,
            waves: Default::default(),
        }
    }

    /// One note or block chosen alone (none: none chosen).
    fn choose(&mut self, pattern: &str, line: Option<usize>) {
        self.chosen = (pattern.to_string(), line.into_iter().collect());
    }

    /// A note or block added to what is chosen, or (chosen already) taken out of it.
    fn toggle(&mut self, pattern: &str, line: usize) {
        if self.chosen.0 != pattern {
            self.chosen = (pattern.to_string(), BTreeSet::new());
        }
        if !self.chosen.1.remove(&line) {
            self.chosen.1.insert(line);
        }
    }

    pub fn showing(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }
}

impl View for Commands {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let Some(project) = cx.project else {
            ui.heading("Commands");
            ui.label("(the project could not be read)");
            return;
        };
        // A pattern the song plays (the song itself is the panel along the bottom).
        let file = project.patterns.get(cx.pattern.as_str()).filter(|_| cx.pattern.as_str() != SONG).map(|p| p.file.clone());
        header(ui, "Commands", file.as_deref().unwrap_or(""), &mut self.mode);
        let Some(file) = file else {
            ui.label(theme::quiet("click a pattern in the song below to see it here"));
            return;
        };
        if self.mode == Mode::Code {
            show_code(ui, "pattern code", self.text.read(ui, project.root.join(&file)), f32::INFINITY, &file);
            return;
        }
        let d: Drawn = pattern(project, cx.pattern);
        // (what it has: none of a kind, not said; a recording fed is a sound, a pattern played a play)
        let count = |n: usize, one: &str| match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {one}s")),
        };
        let fed = d.plays.iter().filter(|p| p.feed.is_some()).count();
        let said: Vec<String> = std::iter::once(Some(format!("{} beats", crate::tools::beats(d.length))))
            .chain([
                count(d.notes.len(), "note"),
                count(fed, "sound"),
                count(d.plays.len() - fed, "play"),
                count(d.lanes.len(), "knob lane"),
            ])
            .flatten()
            .collect();
        ui.label(said.join(" · "));
        // (by song and pattern: another song's pattern of the same name is fitted afresh)
        let shown = format!("{}|{}", project.root.display(), cx.pattern);
        self.zoom.fit(&shown, ui.available_width() - KEYS - 40.0, d.length);
        // (a row for each thing played, and for each recording fed: (what it is, a recording?))
        let play_rows: Vec<(String, bool)> = {
            let mut rows: Vec<(String, bool)> = Vec::new();
            for p in &d.plays {
                let key = p.feed.clone().unwrap_or_else(|| p.target.clone());
                if !rows.iter().any(|r| r.0 == key) {
                    rows.push((key, p.feed.is_some()));
                }
            }
            rows
        };
        // (each recording's sound, summed up for drawing once each time its file is read)
        let waves: std::collections::HashMap<String, Wave> = play_rows
            .iter()
            .filter(|r| r.1)
            .filter_map(|(path, _)| {
                let sound = project.fed.get(path)?;
                let kept = self.waves.get(path).filter(|(s, _)| std::sync::Arc::ptr_eq(&s.left, &sound.left));
                let wave = match kept {
                    Some((_, w)) => w.clone(),
                    None => {
                        let w = Wave::new(summed(sound));
                        self.waves.insert(path.clone(), (sound.clone(), w.clone()));
                        w
                    }
                };
                Some((path.clone(), wave))
            })
            .collect();
        self.waves.retain(|path, _| waves.contains_key(path));
        // The instrument picked, when it plays notes: a click on the roll adds one of its own (the
        // roll is there for it, even with no notes yet).
        let drawing = cx.node.clone().filter(|n| project.nodes.get(n).is_some_and(|d| d.plays_notes()));
        let roll = !d.notes.is_empty() || drawing.is_some();
        let (lowest, highest) = match &self.range {
            Some((p, lo, hi)) if p == cx.pattern.as_str() => (lo.min(d.lowest), hi.max(d.highest)),
            _ => (d.lowest, d.highest),
        };
        self.range = Some((cx.pattern.clone(), lowest, highest));
        // The roll's rows, top to bottom: every semitone, and a row of its own for each pitch
        // between them that a note has; while a note between them is dragged, its offset beside
        // every semitone too (so that it can keep it, or land on a semitone and lose it).
        let between = |p: f64| (p - p.round()).abs() > 1e-6;
        let dragged_offset = match &self.drag {
            Some((Hit::Note { pitch, end: false, .. }, _)) if between(*pitch) => Some(pitch - pitch.floor()),
            _ => None,
        };
        let mut lanes: Vec<f64> = (lowest as i64..=highest as i64).map(|p| p as f64).collect();
        lanes.extend(d.notes.iter().map(|n| n.pitch).filter(|p| between(*p) && *p > lowest && *p < highest));
        if let Some(f) = dragged_offset {
            lanes.extend((lowest as i64..highest as i64).map(|p| p as f64 + f));
        }
        lanes.sort_by(|a, b| b.total_cmp(a));
        lanes.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        let pitches = lanes.len();
        let semitones = lanes.iter().filter(|p| !between(**p)).count();
        let area = self.zoom.area(ui, KEYS, 18.0, egui::ScrollArea::both().id_salt("commands").auto_shrink([false, false]));
        let (beat_width, row) = (self.zoom.beat_width, self.zoom.row);
        let (plays, lane_h) = (PLAYS * row, LANE * row);
        let roll_top = play_rows.len() as f32 * plays + if play_rows.is_empty() { 0.0 } else { 6.0 };
        let (step, snapping) = (self.grid.unwrap_or(grid(beat_width)), self.snap);
        // (where a click lands: on the grid, below it, or to a hundredth of a beat)
        let place = move |b: f64| if snapping { (b / step + 1e-9).floor() * step } else { (b * 100.0).floor() / 100.0 };
        let roll_h = if roll { pitches as f32 * row } else { 0.0 };
        let lanes_top = roll_top + roll_h + 6.0;
        let height = lanes_top + d.lanes.len() as f32 * lane_h + 20.0;
        let width = KEYS + (d.length.max(1.0) as f32) * beat_width + 40.0;
        let playhead = cx.playhead.and_then(|b| local_beat(cx.blocks, cx.pattern, b));
        let mut pick = None;
        // (those chosen, while their lines in this pattern still hold a note or a play)
        let chosen: BTreeSet<usize> = if self.chosen.0 == cx.pattern.as_str() { self.chosen.1.clone() } else { BTreeSet::new() };
        let chosen: BTreeSet<usize> = chosen
            .into_iter()
            .filter(|l| {
                project.patterns.get(cx.pattern.as_str()).is_some_and(|pat| {
                    pat.events.iter().any(|e| {
                        e.line == *l
                            && matches!(
                                e.verb,
                                crate::score::Verb::Note { .. } | crate::score::Verb::Play { .. } | crate::score::Verb::Feed { .. }
                            )
                    })
                })
            })
            .collect();
        let shown = area.show(ui, |ui| {
            let (response, painter) =
                ui.allocate_painter(vec2(width.max(ui.available_width()), height.max(ui.available_height())), Sense::click_and_drag());
            let t = theme::palette(ui);
            let o = response.rect.min + vec2(0.0, 18.0);
            let x = |beat: f64| o.x + KEYS + beat as f32 * beat_width;
            let beat_at = |px: f32| ((px - o.x - KEYS) / beat_width) as f64;
            let small = theme::mono(theme::SMALL);
            // What can be grabbed, where it is drawn.
            let mut hits: Vec<(Rect, Hit)> = Vec::new();
            // The names at the left (what is played, the notes, the knobs): drawn last, in a column
            // that stays at the left when the view is scrolled along.
            let mut labels: Vec<(f32, f32, Align2, String)> = Vec::new();
            // The ruler: a tick for each beat, a longer one and its number for each bar; the bars
            // dotted down through the rest. The end of the pattern: a solid line.
            let total = d.length.max(1.0).ceil() as usize;
            let bottom = o.y + height;
            painter.line_segment([pos2(x(0.0), o.y - 1.0), pos2(x(d.length), o.y - 1.0)], Stroke::new(1.0, t.line));
            for b in 0..=total {
                let bar = b % 4 == 0;
                let at = x(b as f64);
                painter.line_segment([pos2(at, o.y - if bar { 8.0 } else { 4.0 }), pos2(at, o.y - 1.0)], Stroke::new(1.0, t.line));
                if bar || beat_width > 30.0 {
                    painter.text(pos2(at + 3.0, o.y - 17.0), Align2::LEFT_TOP, b.to_string(), small.clone(), t.fg);
                }
            }
            // The grid under it all: bars, beats and the grid's steps down, rows across (below).
            let clip = ui.clip_rect();
            let shown_beats = (beat_at(clip.left()), beat_at(clip.right()));
            let finer = snapping.then_some(step);
            grid_lines(&painter, &t, x, beat_width, finer, shown_beats, d.length, (o.y, bottom));
            painter.line_segment([pos2(x(d.length), o.y - 17.0), pos2(x(d.length), bottom)], Stroke::new(2.0, t.line));
            // (the grid, as short ticks between the beats', when it snaps finer than a beat)
            if snapping && step < 1.0 && step as f32 * beat_width >= 6.0 {
                let n = (d.length / step).round() as usize;
                for k in (1..n).filter(|k| ((*k as f64 * step).fract()).abs() > 1e-6) {
                    let at = x(k as f64 * step);
                    painter.line_segment([pos2(at, o.y - 3.0), pos2(at, o.y - 1.0)], Stroke::new(1.0, t.line));
                }
            }
            // (a pattern's `length` cuts what sounds past it: drawn cut there too)
            let cut = project.patterns.get(cx.pattern.as_str()).and_then(|p| p.length);
            let cut_at = |end: f64| cut.map_or(end, |c| end.min(c));
            // What it plays: a box for each time, with what it is.
            let plays_rect = Rect::from_min_max(pos2(x(0.0), o.y), pos2(x(d.length.max(1.0)), o.y + roll_top));
            for (row, (key, _)) in play_rows.iter().enumerate() {
                let y = o.y + row as f32 * plays;
                theme::grid(&painter, pos2(x(0.0), y + plays), pos2(x(d.length), y + plays), theme::Grid::Row, &t);
                // (a recording's row: its file's name; its blocks: the instrument each goes into)
                labels.push((4.0, y + plays / 2.0, Align2::LEFT_CENTER, key.rsplit('/').next().unwrap_or(key).to_string()));
                let mine: Vec<&super::layout::Play> = d.plays.iter().filter(|p| p.feed.as_ref().unwrap_or(&p.target) == key).collect();
                for p in &mine {
                    let whole = p.beats.map(|b| p.beat + b).unwrap_or(p.beat + 0.5);
                    let end = cut_at(whole);
                    let r = Rect::from_min_max(pos2(x(p.beat) + 1.0, y + 3.0), pos2(x(end).max(x(p.beat) + 4.0) - 1.0, y + plays - 3.0));
                    let round = t.round.min(r.height() / 2.0);
                    let lit = chosen.contains(&p.line);
                    // (a recording fed, as a note: solid when its instrument is picked, else in outline)
                    let own = p.feed.is_none() || cx.node.as_deref().is_none_or(|picked| picked == p.target);
                    if lit {
                        painter.rect_filled(r, round, t.pick);
                    } else if own {
                        painter.rect_filled(r, round, if p.feed.is_some() { t.content } else { t.boxes });
                    }
                    if !lit && (p.feed.is_none() || !own) {
                        painter.rect_stroke(
                            r,
                            round,
                            Stroke::new(1.0, if p.feed.is_some() { t.content } else { t.line }),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let (fill, ink) = if lit {
                        (t.pick, t.on_pick)
                    } else if p.feed.is_some() && own {
                        (t.content, t.bg)
                    } else {
                        (t.bg, if p.feed.is_some() { t.content } else { t.fg })
                    };
                    // (a recording's sound, along its block)
                    if let Some(wave) = p.feed.as_ref().and_then(|f| waves.get(f)) {
                        // (the whole recording along its time; what is cut off, not shown)
                        let all = Rect::from_min_max(r.min, pos2(x(whole).max(r.right() + 1.0) - 1.0, r.max.y));
                        // (clear of its rounded ends, which its outline draws)
                        let inside = r.shrink2(vec2(round.max(1.0), 1.0)).intersect(clip);
                        draw_wave(&painter.with_clip_rect(inside), wave, all.shrink2(vec2(1.0, 2.0)), ink);
                    }
                    if r.width() > 24.0 {
                        let inside = painter.with_clip_rect(r.shrink(1.0));
                        let name = inside.layout_no_wrap(p.target.clone(), small.clone(), ink);
                        let at = r.left_center() + vec2(5.0, -name.size().y / 2.0);
                        if p.feed.is_some() {
                            // (on the sound, on a patch of the block's own colour)
                            let patch = Rect::from_min_size(at, name.size()).expand2(vec2(3.0, 0.0));
                            inside.rect_filled(patch, 0.0, fill);
                        }
                        inside.galley(at, name, ink);
                    }
                    if p.is_pattern && response.double_clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
                        pick = Some(p.target.clone());
                    }
                    hits.push((
                        r,
                        Hit::Play { line: p.line, beat: p.beat, one: p.beats, target: p.target.clone(), is_pattern: p.is_pattern },
                    ));
                }
            }
            // The piano roll: a dotted line under each C. The picked node's notes solid (all of
            // them, when none is picked), the others' in outline; the louder, the taller.
            // (a pitch's row: its own, else the nearest; and the pitch of the row at a height)
            let lane_of = |pitch: f64| {
                lanes.iter().position(|l| (l - pitch).abs() < 1e-6).unwrap_or_else(|| {
                    (0..lanes.len()).min_by(|a, b| (lanes[*a] - pitch).abs().total_cmp(&(lanes[*b] - pitch).abs())).unwrap_or(0)
                })
            };
            let y_of = |pitch: f64| o.y + roll_top + lane_of(pitch) as f32 * row;
            let lane_at = |y: f32| lanes.get(((y - o.y - roll_top) / row).floor().max(0.0) as usize).copied();
            let roll_rect = Rect::from_min_max(pos2(x(0.0), o.y + roll_top), pos2(x(d.length.max(1.0)), o.y + roll_top + roll_h));
            if roll {
                for (k, &pitch) in lanes.iter().enumerate() {
                    let y = o.y + roll_top + k as f32 * row;
                    let off = between(pitch);
                    let c = !off && (pitch.round() as i64).rem_euclid(12) == 0;
                    // (a line under each semitone; under each C, a bar's; under a row between, a step's)
                    let level = if c {
                        theme::Grid::Bar
                    } else if off {
                        theme::Grid::Step
                    } else {
                        theme::Grid::Row
                    };
                    theme::grid(&painter, pos2(x(0.0), y + row), pos2(x(d.length), y + row), level, &t);
                    if off {
                        // (a row between semitones a note is on: its nearest semitone, and how far in
                        // cents; the rows a drag shows for a while, none)
                        if d.notes.iter().any(|n| (n.pitch - pitch).abs() < 1e-6) {
                            let cents = ((pitch - pitch.round()) * 100.0).round();
                            labels.push((
                                KEYS - 6.0,
                                y + row / 2.0,
                                Align2::RIGHT_CENTER,
                                format!("{}{cents:+}c", note_name(pitch.round())),
                            ));
                        }
                    } else if c || row >= 13.0 || (semitones <= 16 && row >= 9.0) {
                        labels.push((KEYS - 6.0, y + row / 2.0, Align2::RIGHT_CENTER, note_name(pitch)));
                    }
                }
                for n in &d.notes {
                    let shown = cut_at(n.beat + n.beats);
                    let y = y_of(n.pitch) + row / 2.0;
                    let half = (row / 2.0 - 1.0) * (0.4 + 0.6 * n.vel.clamp(0.0, 1.0) as f32);
                    let r = Rect::from_min_max(pos2(x(n.beat) + 1.0, y - half), pos2(x(shown).max(x(n.beat) + 3.0) - 1.0, y + half));
                    let own = cx.node.as_deref().is_none_or(|picked| picked == n.node || !project.nodes.contains_key(picked));
                    let round = (t.round / 2.0).min(r.height() / 2.0);
                    if chosen.contains(&n.line) {
                        // (one chosen: in the pick's colour, a row high)
                        let tall = Rect::from_min_max(pos2(r.left(), y - row / 2.0 + 1.0), pos2(r.right(), y + row / 2.0 - 1.0));
                        painter.rect_filled(tall, round, t.pick);
                    } else if own {
                        painter.rect_filled(r, round, t.content);
                    } else {
                        painter.rect_stroke(r, round, Stroke::new(1.0, t.content), egui::StrokeKind::Inside);
                    }
                    // (grabbed a row high, whatever its loudness)
                    let grab = Rect::from_min_max(pos2(r.left(), y - row / 2.0), pos2(r.right(), y + row / 2.0));
                    // (its end grabbed where it is drawn)
                    let hit = |end: bool| Hit::Note { line: n.line, beat: n.beat, beats: shown - n.beat, pitch: n.pitch, end };
                    hits.push((
                        Rect::from_min_max(pos2(grab.right() - 4.0, grab.top()), pos2(grab.right() + 3.0, grab.bottom())),
                        hit(true),
                    ));
                    hits.push((grab, hit(false)));
                }
            }
            // A lane for each knob it moves: its value as a line.
            for (i, lane) in d.lanes.iter().enumerate() {
                let top = o.y + lanes_top + i as f32 * lane_h;
                let r = Rect::from_min_max(pos2(x(0.0), top), pos2(x(d.length), top + lane_h - 8.0));
                painter.rect_stroke(r, t.round, Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
                let name = if lane.node == crate::project::CLOCK { "tempo".to_string() } else { format!("{}\n{}", lane.node, lane.knob) };
                labels.push((4.0, top + 2.0, Align2::LEFT_TOP, name));
                let y = |v: f64| r.bottom() - 2.0 - ((v - lane.min) / (lane.max - lane.min)) as f32 * (r.height() - 4.0);
                let points: Vec<egui::Pos2> = lane.points.iter().map(|(b, v)| pos2(x(*b), y(*v))).collect();
                painter.add(egui::Shape::line(points, Stroke::new(1.5, t.content)));
                // (a knob of choices: the one it starts at and each it is set to)
                for (beat, choice) in &lane.named {
                    painter.text(pos2(x(*beat) + 3.0, r.top() + 2.0), Align2::LEFT_TOP, choice, small.clone(), t.fg);
                }
                // (the tempo's lane: what it is at each change, and where each ramp ends)
                if lane.node == crate::project::CLOCK {
                    for (beat, bpm) in &d.tempos {
                        painter.text(pos2(x(*beat) + 3.0, r.top() + 2.0), Align2::LEFT_TOP, format!("{bpm} bpm"), small.clone(), t.fg);
                    }
                }
            }
            // (the pattern's end, grabbed along its line: below what is drawn there)
            hits.push((
                Rect::from_min_max(pos2(x(d.length) - 4.0, o.y - 17.0), pos2(x(d.length) + 4.0, bottom)),
                Hit::Length { beats: d.length },
            ));
            // What is under a point: a note or block (their ends first), else an empty spot of the
            // roll or of the plays' rows (its beat on the grid, below it).
            let hit_at = |q: egui::Pos2| -> Option<Hit> {
                if let Some((_, h)) = hits.iter().find(|(r, _)| r.contains(q)) {
                    return Some(h.clone());
                }
                let beat = place(beat_at(q.x)).max(0.0);
                if roll && roll_rect.contains(q) {
                    return Some(Hit::Empty { beat, pitch: lane_at(q.y), row: None });
                }
                if plays_rect.contains(q) {
                    let k = ((q.y - o.y) / plays).floor() as usize;
                    return Some(Hit::Empty { beat, pitch: None, row: play_rows.get(k).map(|r| r.0.clone()) });
                }
                // (the knobs' lanes: nothing there to make)
                let lanes_at = o.y + lanes_top;
                if q.y >= lanes_at && q.y < lanes_at + d.lanes.len() as f32 * lane_h {
                    return None;
                }
                (q.x >= x(0.0) && q.y >= o.y).then_some(Hit::Empty { beat, pitch: None, row: None })
            };
            let hover = response.hover_pos().and_then(hit_at);
            match &hover {
                Some(Hit::Note { end: true, .. } | Hit::Length { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal),
                Some(Hit::Note { .. } | Hit::Play { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                _ => {}
            }
            // A drag: what it grabbed (one of those chosen: all of them), drawn where it goes;
            // written when it ends. From an empty spot of the roll, a note of the instrument
            // picked, as long as the drag goes; with Ctrl, from any empty spot, a box: what it
            // touches is added to those chosen (with Ctrl held, nothing chosen is let go).
            let ctrl = ui.input(|i| i.modifiers.command);
            if response.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
                match from.map(|q| (hit_at(q), q)) {
                    Some((Some(Hit::Empty { .. }) | None, q)) if ctrl => self.boxing = Some(q - response.rect.min),
                    Some((Some(Hit::Empty { beat, pitch: Some(pitch), .. }), _)) if drawing.is_some() && !between(pitch) => {
                        self.sketch = Some((beat, pitch));
                    }
                    Some((Some(Hit::Empty { .. }) | None, _)) => {}
                    Some((Some(h), q)) => {
                        if let Hit::Note { line, .. } | Hit::Play { line, .. } = &h {
                            if ctrl && !chosen.contains(line) {
                                self.chosen = (cx.pattern.clone(), chosen.clone());
                                self.chosen.1.insert(*line);
                            } else if !chosen.contains(line) {
                                self.choose(cx.pattern, Some(*line));
                            }
                        }
                        self.drag = Some((h, q));
                    }
                    None => {}
                }
            }
            if let (Some(start), Some(q)) = (self.boxing, response.interact_pointer_pos()) {
                let area = Rect::from_two_pos(response.rect.min + start, q);
                draw_box(&painter, area, &t);
                if response.drag_stopped() {
                    self.chosen = (cx.pattern.clone(), chosen.union(&boxed(&hits, area)).copied().collect());
                    self.boxing = None;
                }
            }
            // The note being drawn: from where the drag began to the grid line nearest the pointer
            // (a grid step at least), drawn as it goes; written, and chosen, when let go.
            if let (Some((start, pitch)), Some(q), Some(node)) = (self.sketch, response.interact_pointer_pos(), drawing.as_deref()) {
                let least = if snapping { step } else { 0.01 };
                let end = (beat_at(q.x) / least).round() * least;
                let len = (end - start).max(least);
                let y = y_of(pitch) + row / 2.0;
                let r = Rect::from_min_max(pos2(x(start) + 1.0, y - row / 2.0 + 1.0), pos2(x(start + len) - 1.0, y + row / 2.0 - 1.0));
                painter.rect_filled(r, (t.round / 2.0).min(r.height() / 2.0), t.pick);
                if response.drag_stopped() {
                    if let Some(c) = editing::add_note(project, cx.pattern, node, start, pitch, len) {
                        let line = project.texts.get(&file).map(|text| crate::edit::place_for(text, node, start) + 1);
                        self.choose(cx.pattern, line);
                        cx.asks.push(Ask::Write(c));
                    }
                    self.sketch = None;
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                (self.boxing, self.sketch) = (None, None);
            }
            // (what a drag moves: the group chosen now, this frame's choosing included)
            let group: BTreeSet<usize> = if self.chosen.0 == cx.pattern.as_str() { self.chosen.1.clone() } else { BTreeSet::new() };
            // (along in beats; for a note, the pitch of the row it is dragged to: one between
            // semitones keeps its offset or lands on a semitone, one on a semitone stays on them)
            let deltas = |hit: &Hit, q: egui::Pos2, from: egui::Pos2| {
                let to = match hit {
                    Hit::Note { pitch, end: false, .. } => {
                        let k = lane_of(*pitch) as i64 + ((q.y - from.y) / row).round() as i64;
                        let target = lanes[k.clamp(0, lanes.len() as i64 - 1) as usize];
                        let f = pitch - pitch.floor();
                        let keeps = between(*pitch) && ((target - target.floor()) - f).abs() < 1e-6;
                        Some(if !between(target) || keeps { target } else { target.round() })
                    }
                    _ => None,
                };
                (((q.x - from.x) / beat_width) as f64, to)
            };
            if let (Some((hit, from)), Some(q)) = (&self.drag, response.interact_pointer_pos()) {
                let (dx, to) = deltas(hit, q, *from);
                if let Some(change) = dragged(project, cx.pattern, hit, dx, to, step, snapping, &group) {
                    // (where it goes: the change, drawn from what it would make)
                    let after = change.files[0].to.as_deref().unwrap_or("");
                    if let Ok(new) = crate::score::parse_pattern(cx.pattern, &file, after) {
                        if let (Hit::Length { .. }, Some(l)) = (hit, new.length) {
                            painter.line_segment([pos2(x(l), o.y - 17.0), pos2(x(l), bottom)], Stroke::new(2.0, t.pick));
                        }
                        for ev in moving(hit, &group).iter().filter_map(|line| new.events.iter().find(|e| e.line == *line)) {
                            let ghost = match (&ev.verb, hit) {
                                (crate::score::Verb::Note { pitch, len, .. }, _) => {
                                    let y = y_of(*pitch) + row / 2.0;
                                    Some(Rect::from_min_max(
                                        pos2(x(ev.time), y - row / 2.0 + 1.0),
                                        pos2(x(cut_at(ev.time + len)), y + row / 2.0 - 1.0),
                                    ))
                                }
                                (crate::score::Verb::Play { .. } | crate::score::Verb::Feed { .. }, Hit::Play { one, .. }) => {
                                    let key = match &ev.verb {
                                        crate::score::Verb::Feed { path, .. } => path,
                                        _ => &ev.target,
                                    };
                                    let k = play_rows.iter().position(|r| &r.0 == key).unwrap_or(0) as f32;
                                    let y = o.y + k * plays;
                                    let long = one.unwrap_or(0.5);
                                    Some(Rect::from_min_max(pos2(x(ev.time), y + 2.0), pos2(x(cut_at(ev.time + long)), y + plays - 2.0)))
                                }
                                _ => None,
                            };
                            if let Some(g) = ghost {
                                painter.rect_stroke(g, t.round.min(4.0), Stroke::new(2.0, t.pick), egui::StrokeKind::Inside);
                            }
                        }
                    }
                }
            }
            if response.drag_stopped() {
                if let (Some((hit, from)), Some(q)) = (self.drag.take(), response.interact_pointer_pos()) {
                    let (dx, to) = deltas(&hit, q, from);
                    if let Some(change) = dragged(project, cx.pattern, &hit, dx, to, step, snapping, &group) {
                        cx.asks.push(Ask::Write(change));
                    }
                }
            }
            // A click: a note or block chosen (with Ctrl, added to those chosen, or taken out);
            // on an empty spot of the roll, a note of the instrument picked, there; of a row of
            // blocks, that row's pattern played there (each chosen); elsewhere, none chosen (with
            // Ctrl: nothing made, nothing let go).
            if response.clicked() {
                match (response.interact_pointer_pos().and_then(hit_at), drawing.as_deref()) {
                    (Some(Hit::Note { line, .. } | Hit::Play { line, .. }), _) if ctrl => {
                        // (from those chosen now: none whose line no longer holds one)
                        self.chosen = (cx.pattern.clone(), chosen.clone());
                        self.toggle(cx.pattern, line);
                    }
                    _ if ctrl => {}
                    (Some(Hit::Note { line, .. } | Hit::Play { line, .. }), _) => self.choose(cx.pattern, Some(line)),
                    (Some(Hit::Empty { beat, row: Some(target), .. }), _) => {
                        // (a recording's row: fed again, into the instrument picked)
                        let fed = play_rows.iter().any(|r| r.0 == target && r.1);
                        let added = if fed {
                            match editing::dropped(project, cx.pattern, &project.root.join(&target), beat, cx.node.as_deref()) {
                                Ok(c) => Some(c),
                                Err(e) => {
                                    cx.asks.push(Ask::Say(e));
                                    None
                                }
                            }
                        } else {
                            editing::add_play(project, cx.pattern, &target, beat)
                        };
                        if let Some(c) = added {
                            // (its line: among the instrument's own, for a recording fed)
                            let among = if fed { cx.node.clone().unwrap_or_default() } else { target.clone() };
                            let line = project.texts.get(&file).map(|text| editing::play_line(text, &among, beat));
                            self.choose(cx.pattern, line);
                            cx.asks.push(Ask::Write(c));
                        }
                    }
                    // (a click makes a note on a semitone: one between them is typed, in the menu)
                    (Some(Hit::Empty { beat, pitch: Some(pitch), .. }), Some(node)) if !between(pitch) => {
                        if let Some(c) = editing::add_note(project, cx.pattern, node, beat, pitch, step) {
                            // (its line: where it goes, among its instrument's)
                            let line = project.texts.get(&file).map(|text| crate::edit::place_for(text, node, beat) + 1);
                            self.choose(cx.pattern, line);
                            cx.asks.push(Ask::Write(c));
                        }
                    }
                    _ => self.choose(cx.pattern, None),
                }
            }
            // A sound of the song dropped: fed there, into the instrument picked.
            // (the pointer read as it is: egui says nothing is hovered while something is dragged)
            if let (Some(d), Some(q)) = (response.dnd_release_payload::<super::Dragged>(), ui.ctx().pointer_latest_pos()) {
                match editing::dropped(project, cx.pattern, &d.0, place(beat_at(q.x)).max(0.0), cx.node.as_deref()) {
                    Ok(c) => cx.asks.push(Ask::Write(c)),
                    Err(e) => cx.asks.push(Ask::Say(e)),
                }
            }
            // Delete: those chosen, else what the pointer is over (the pointer over this view: what
            // is chosen in the song below stays).
            if response.contains_pointer() && super::keys::pressed(ui, super::keys::Act::Delete) {
                let change = if chosen.len() > 1 {
                    editing::delete_group(project, cx.pattern, &chosen.iter().copied().collect::<Vec<_>>())
                } else {
                    chosen
                        .first()
                        .copied()
                        .or(match &hover {
                            Some(Hit::Note { line, .. } | Hit::Play { line, .. }) => Some(*line),
                            _ => None,
                        })
                        .and_then(|l| editing::delete_command(project, cx.pattern, l))
                };
                if let Some(c) = change {
                    cx.asks.push(Ask::Write(c));
                    self.choose(cx.pattern, None);
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
                self.choose(cx.pattern, None);
            }
            if response.secondary_clicked() {
                self.menu = response.interact_pointer_pos().and_then(hit_at);
                // (one of those chosen: they stay chosen, the menu's Delete deletes them all)
                if let Some(Hit::Note { line, .. } | Hit::Play { line, .. }) = &self.menu {
                    if !chosen.contains(line) {
                        self.choose(cx.pattern, Some(*line));
                    }
                }
                self.naming = None;
            }
            // (open until a click outside: a new pattern's name is typed in it)
            let stays = egui::Popup::context_menu(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            stays.show(|ui| {
                super::theme::menu(ui);
                let Some(hit) = self.menu.clone() else {
                    ui.close();
                    return;
                };
                if let Some(open) = menu(ui, project, cx.pattern, &hit, &mut self.naming, &self.chosen.1, cx.asks) {
                    pick = Some(open);
                }
                // On the roll, a note of the instrument picked at a pitch typed (between semitones
                // too, which a click does not make).
                if let (Hit::Empty { beat, pitch: Some(_), .. }, Some(node)) = (&hit, drawing.as_deref()) {
                    let typed = crate::score::parse_pitch(self.pitch_typed.trim());
                    let ink = if typed.is_some() || self.pitch_typed.is_empty() { t.fg } else { t.bad };
                    let field = egui::TextEdit::singleline(&mut self.pitch_typed)
                        .hint_text(theme::hint("a note: C4, 60.3…"))
                        .text_color(ink)
                        .desired_width(200.0);
                    let r = theme::framed(ui, |ui| ui.add(field))
                        .on_hover_text(format!("Enter: a note of {node} there; a number between semitones (60.5 a quarter tone above C4)"));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        if let Some(c) = typed.and_then(|pitch| editing::add_note(project, cx.pattern, node, *beat, pitch, step)) {
                            let line = project.texts.get(&file).map(|text| crate::edit::place_for(text, node, *beat) + 1);
                            self.choose(cx.pattern, line);
                            cx.asks.push(Ask::Write(c));
                            self.pitch_typed.clear();
                            ui.close();
                        }
                    }
                }
                // The roll's own: what its edits snap to.
                ui.separator();
                grid_menu(ui, &mut self.grid, &mut self.snap, step);
            });
            if let Some(b) = playhead {
                painter.line_segment([pos2(x(b), o.y - 17.0), pos2(x(b), o.y + height)], Stroke::new(2.0, t.accent));
            }
            let left = o.x.max(ui.clip_rect().left());
            if left > o.x {
                let (top, end) = (response.rect.top(), response.rect.bottom());
                painter.rect_filled(Rect::from_min_max(pos2(left, top), pos2(left + KEYS, end)), 0.0, t.bg);
                painter.line_segment([pos2(left + KEYS, top), pos2(left + KEYS, end)], Stroke::new(1.0, t.line));
            }
            // (each line of a name cut short with … where it would go past the column)
            for (dx, y, align, text) in labels {
                let right = align.x() == egui::Align::Max;
                let room = if right { dx - 2.0 } else { KEYS - dx - 4.0 };
                let lines: Vec<_> = text
                    .lines()
                    .map(|l| {
                        let mut job = egui::text::LayoutJob::simple_singleline(l.to_string(), small.clone(), t.fg);
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        painter.layout_job(job)
                    })
                    .collect();
                let size = vec2(lines.iter().map(|g| g.size().x).fold(0.0, f32::max), lines.iter().map(|g| g.size().y).sum());
                let mut at = align.anchor_size(pos2(left + dx, y), size).min;
                for g in lines {
                    let (w, h) = (g.size().x, g.size().y);
                    painter.galley(pos2(if right { at.x + size.x - w } else { at.x }, at.y), g, t.fg);
                    at.y += h;
                }
            }
        });
        self.zoom.shown(&shown);
        if let Some(name) = pick {
            *cx.pattern = name;
        }
    }
}

/// A recording summed up for drawing: the lowest and highest of every `WAVE` frames, of both sides.
fn summed(sound: &crate::lang::vm::Sound) -> Vec<(f32, f32)> {
    let ends = |a: usize| {
        let b = (a + WAVE).min(sound.left.len());
        sound.left[a..b].iter().chain(&sound.right[a..b.min(sound.right.len())]).fold((0f32, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
    };
    (0..sound.left.len()).step_by(WAVE).map(ends).collect()
}

/// A recording's sound drawn as the sound editor draws it, across `r`: a line down each column,
/// from the lowest to the highest the sound goes there.
fn draw_wave(painter: &egui::Painter, wave: &[(f32, f32)], r: Rect, ink: egui::Color32) {
    let columns = r.width().max(1.0) as usize;
    let n = wave.len();
    if n == 0 {
        return;
    }
    let (mid, half) = (r.center().y, r.height() / 2.0);
    let shown = painter.clip_rect();
    for c in 0..columns {
        let x = r.left() + c as f32 + 0.5;
        if x < shown.left() || x > shown.right() {
            continue;
        }
        let (a, b) = (c * n / columns, ((c + 1) * n / columns).max(c * n / columns + 1).min(n));
        let (lo, hi) = wave[a..b].iter().fold((0f32, 0f32), |(lo, hi), &(l, h)| (lo.min(l), hi.max(h)));
        let y = |v: f32| mid - v.clamp(-1.0, 1.0) * half;
        painter.line_segment([pos2(x, y(hi)), pos2(x, y(lo) + 0.5)], Stroke::new(1.0, ink));
    }
}
