//! The commands of one pattern (the one picked in the song along the bottom), as code or drawn.
//! As code: its file. Drawn: what it plays (other patterns, sounds) at the top, its notes as a
//! piano roll, and a lane for each knob it moves. Ctrl+wheel zooms; the wheel scrolls.
//!
//! A few edits, each written into the pattern's file at once: a click on an empty spot of the
//! roll adds a note for the instrument picked (a grid step long); a note dragged moves (in time and
//! pitch), its right end lengthens it; a block of what it plays dragged moves, the end of its last
//! time plays it more or fewer times; Delete (the pointer over one) or the right-click menu deletes
//! either. A right-click on an empty spot plays a pattern there, or a new one.

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke};

use super::editing;
use super::layout::{local_beat, pattern, Drawn};
use super::{header, show_code, theme, Ask, Cx, FileText, Mode, TimeZoom, View};
use crate::project::{Project, SONG};
use crate::score::note_name;

const KEYS: f32 = 64.0; // the column of names at the left
const ROW: f32 = 11.0; // a semitone
const LANE: f32 = 54.0; // a knob's lane
const PLAYS: f32 = 22.0; // a row of what the pattern plays

pub struct Commands {
    mode: Mode,
    zoom: TimeZoom,
    /// The pattern the zoom was fitted to: a pattern newly shown is fitted to the view's width.
    fitted: Option<String>,
    text: FileText,
    /// What a drag is doing, and where it began.
    drag: Option<(Hit, egui::Pos2)>,
    /// What a right-click menu is for, and the name typed there for a new pattern.
    menu: Option<Hit>,
    naming: String,
    /// The pitches the roll shows, for the pattern shown: they only grow while it is shown, so a
    /// note added or moved does not move the rows under the pointer.
    range: Option<(String, f64, f64)>,
}

/// What is under the pointer: a note (its end: to lengthen it), a block of what the pattern plays
/// (its `play` line; the end of its last time: to play it more or fewer times), or an empty spot.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Hit {
    Note { line: usize, beat: f64, beats: f64, pitch: f64, end: bool },
    Play { line: usize, beat: f64, one: Option<f64>, times: u32, end: bool, target: String, is_pattern: bool },
    Empty { beat: f64, pitch: Option<f64> },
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

/// A drag's end, as the change it makes (none: nothing changed). `dx` in beats, `dy` in
/// semitones (up is more).
pub(crate) fn dragged(p: &Project, pattern: &str, hit: &Hit, dx: f64, dy: f64, step: f64) -> Option<editing::Change> {
    let snap = |v: f64| (v / step).round() * step;
    let moved = dx.abs() >= step / 2.0;
    match hit {
        Hit::Note { line, beat, beats, end: true, .. } => {
            let len = if moved { (snap(beat + beats + dx) - beat).max(step) } else { *beats };
            editing::note_length(p, pattern, *line, len)
        }
        Hit::Note { line, beat, pitch, end: false, .. } => {
            let at = if moved { snap(beat + dx).max(0.0) } else { *beat };
            editing::move_note(p, pattern, *line, at, pitch + dy.round())
        }
        Hit::Play { line, one: Some(one), times, end: true, .. } if *one > 0.0 => {
            let n = ((*times as f64 * one + dx) / one).round().max(1.0) as u32;
            editing::play_times(p, pattern, *line, n)
        }
        Hit::Play { line, beat, end: false, .. } if moved => editing::move_play(p, pattern, *line, snap(beat + dx).max(0.0)),
        _ => None,
    }
}

/// A right-click menu's items for what it was opened on: delete, copy where it is (for the AI);
/// on an empty spot, a pattern played there, or a new one.
pub(crate) fn menu(ui: &mut egui::Ui, p: &Project, pattern: &str, hit: &Hit, naming: &mut String, asks: &mut Vec<Ask>) -> Option<String> {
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
                if let Some(c) = editing::delete_command(p, pattern, *line) {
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
        Hit::Empty { beat, .. } => {
            let beat = *beat;
            ui.menu_button(format!("Play here (beat {})", crate::edit::number(beat)), |ui| {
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
            let ok = editing::name_ok(p, naming.trim());
            let t = theme::palette(ui);
            let ink = if ok || naming.is_empty() { t.fg } else { t.bad };
            let field =
                egui::TextEdit::singleline(naming).hint_text(theme::hint("new pattern's name")).text_color(ink).desired_width(200.0);
            let r = ui.add(field).on_hover_text("Enter: a new pattern, four beats long, empty, played here");
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && ok {
                if let Some(c) = editing::new_pattern(p, pattern, naming.trim(), beat) {
                    asks.push(Ask::Write(c));
                }
                naming.clear();
                ui.close();
            }
        }
    }
    open
}

impl Commands {
    pub fn new() -> Self {
        Commands {
            mode: Mode::Code,
            zoom: TimeZoom::new(48.0, (6.0, 400.0)),
            fitted: None,
            text: FileText::default(),
            drag: None,
            menu: None,
            naming: String::new(),
            range: None,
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
            ui.label("click a pattern in the song below to see it here");
            return;
        };
        if self.mode == Mode::Code {
            show_code(ui, "pattern code", self.text.read(ui, project.root.join(&file)), f32::INFINITY, &file);
            return;
        }
        let d: Drawn = pattern(project, cx.pattern);
        ui.label(format!(
            "{} beats · {} notes · {} knob lane{}",
            crate::tools::beats(d.length),
            d.notes.len(),
            d.lanes.len(),
            if d.lanes.len() == 1 { "" } else { "s" }
        ));
        if self.fitted.as_deref() != Some(cx.pattern.as_str()) {
            self.fitted = Some(cx.pattern.clone());
            let room = ui.available_width() - KEYS - 40.0;
            self.zoom.beat_width = (room / d.length.max(1.0) as f32).clamp(6.0, 120.0);
        }
        let area = self.zoom.area(ui, KEYS, egui::ScrollArea::both().id_salt("commands").auto_shrink([false, false]));
        let beat_width = self.zoom.beat_width;
        let step = grid(beat_width);
        let play_rows: Vec<String> = {
            let mut rows: Vec<String> = Vec::new();
            for p in &d.plays {
                if !rows.contains(&p.target) {
                    rows.push(p.target.clone());
                }
            }
            rows
        };
        // The instrument picked, when it plays notes: a click on the roll adds one of its own (the
        // roll is there for it, even with no notes yet).
        let drawing = cx.node.clone().filter(|n| project.nodes.get(n).is_some_and(|d| d.plays_notes()));
        let roll = !d.notes.is_empty() || drawing.is_some();
        let (lowest, highest) = match &self.range {
            Some((p, lo, hi)) if p == cx.pattern.as_str() => (lo.min(d.lowest), hi.max(d.highest)),
            _ => (d.lowest, d.highest),
        };
        self.range = Some((cx.pattern.clone(), lowest, highest));
        let pitches = (highest - lowest).max(1.0) as usize + 1;
        let roll_top = play_rows.len() as f32 * PLAYS + if play_rows.is_empty() { 0.0 } else { 6.0 };
        let roll_h = if roll { pitches as f32 * ROW } else { 0.0 };
        let lanes_top = roll_top + roll_h + 6.0;
        let tempo_h = if d.tempos.is_empty() { 0.0 } else { 24.0 };
        let height = lanes_top + d.lanes.len() as f32 * LANE + tempo_h + 20.0;
        let width = KEYS + (d.length.max(1.0) as f32) * beat_width + 40.0;
        let playhead = cx.playhead.and_then(|b| local_beat(cx.blocks, cx.pattern, b));
        let mut pick = None;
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
                if bar && b > 0 && (b as f64) < d.length {
                    theme::dotted(&painter, &[pos2(at, o.y + 2.0), pos2(at, bottom)], t.faint);
                }
            }
            painter.line_segment([pos2(x(d.length), o.y - 17.0), pos2(x(d.length), bottom)], Stroke::new(2.0, t.line));
            // What it plays: a box for each time, with what it is.
            let plays_rect = Rect::from_min_max(pos2(x(0.0), o.y), pos2(x(d.length.max(1.0)), o.y + roll_top));
            for (row, target) in play_rows.iter().enumerate() {
                let y = o.y + row as f32 * PLAYS;
                labels.push((4.0, y + PLAYS / 2.0, Align2::LEFT_CENTER, target.clone()));
                let mine: Vec<&super::layout::Play> = d.plays.iter().filter(|p| &p.target == target).collect();
                for (k, p) in mine.iter().enumerate() {
                    let end = p.beats.map(|b| p.beat + b).unwrap_or(p.beat + 0.5);
                    let r = Rect::from_min_max(pos2(x(p.beat) + 1.0, y + 3.0), pos2(x(end).max(x(p.beat) + 4.0) - 1.0, y + PLAYS - 3.0));
                    let round = t.round.min(r.height() / 2.0);
                    painter.rect_filled(r, round, t.boxes);
                    painter.rect_stroke(r, round, Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
                    if r.width() > 24.0 {
                        painter.with_clip_rect(r.shrink(1.0)).text(
                            r.left_center() + vec2(5.0, 0.0),
                            Align2::LEFT_CENTER,
                            target,
                            small.clone(),
                            t.fg,
                        );
                    }
                    if p.is_pattern && response.double_clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
                        pick = Some(target.clone());
                    }
                    // (the times of one `play` line: the first is where it starts, the last's end
                    // how many times)
                    let first = mine.iter().position(|q| q.line == p.line).unwrap_or(k);
                    let times = mine.iter().filter(|q| q.line == p.line).count() as u32;
                    let last = mine.iter().rposition(|q| q.line == p.line) == Some(k);
                    let start = mine[first].beat;
                    let hit = |end: bool| Hit::Play {
                        line: p.line,
                        beat: start,
                        one: p.beats,
                        times,
                        end,
                        target: target.clone(),
                        is_pattern: p.is_pattern,
                    };
                    if last && p.beats.is_some() {
                        hits.push((Rect::from_min_max(pos2(r.right() - 5.0, r.top()), pos2(r.right() + 3.0, r.bottom())), hit(true)));
                    }
                    hits.push((r, hit(false)));
                }
            }
            // The piano roll: a dotted line under each C. The picked node's notes solid (all of
            // them, when none is picked), the others' in outline; the louder, the taller.
            let y_of = |pitch: f64| o.y + roll_top + (highest - pitch) as f32 * ROW;
            let roll_rect = Rect::from_min_max(pos2(x(0.0), o.y + roll_top), pos2(x(d.length.max(1.0)), o.y + roll_top + roll_h));
            if roll {
                for k in 0..pitches {
                    let pitch = highest - k as f64;
                    let y = y_of(pitch);
                    let c = (pitch.round() as i64).rem_euclid(12) == 0;
                    if c {
                        theme::dotted(&painter, &[pos2(o.x + KEYS, y + ROW), pos2(x(d.length), y + ROW)], t.faint);
                    }
                    if c || pitches <= 16 {
                        labels.push((KEYS - 6.0, y + ROW / 2.0, Align2::RIGHT_CENTER, note_name(pitch)));
                    }
                }
                for n in &d.notes {
                    let y = y_of(n.pitch.round()) + ROW / 2.0;
                    let half = (ROW / 2.0 - 1.0) * (0.4 + 0.6 * n.vel.clamp(0.0, 1.0) as f32);
                    let r =
                        Rect::from_min_max(pos2(x(n.beat) + 1.0, y - half), pos2(x(n.beat + n.beats).max(x(n.beat) + 3.0) - 1.0, y + half));
                    let own = cx.node.as_deref().is_none_or(|picked| picked == n.node || !project.nodes.contains_key(picked));
                    let round = (t.round / 2.0).min(r.height() / 2.0);
                    if own {
                        painter.rect_filled(r, round, t.content);
                    } else {
                        painter.rect_stroke(r, round, Stroke::new(1.0, t.content), egui::StrokeKind::Inside);
                    }
                    // (grabbed a row high, whatever its loudness)
                    let grab = Rect::from_min_max(pos2(r.left(), y - ROW / 2.0), pos2(r.right(), y + ROW / 2.0));
                    let hit = |end: bool| Hit::Note { line: n.line, beat: n.beat, beats: n.beats, pitch: n.pitch, end };
                    hits.push((
                        Rect::from_min_max(pos2(grab.right() - 4.0, grab.top()), pos2(grab.right() + 3.0, grab.bottom())),
                        hit(true),
                    ));
                    hits.push((grab, hit(false)));
                }
            }
            // A lane for each knob it moves: its value as a line.
            for (i, lane) in d.lanes.iter().enumerate() {
                let top = o.y + lanes_top + i as f32 * LANE;
                let r = Rect::from_min_max(pos2(x(0.0), top), pos2(x(d.length), top + LANE - 8.0));
                painter.rect_stroke(r, t.round, Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
                labels.push((4.0, top + 2.0, Align2::LEFT_TOP, format!("{}\n{}", lane.node, lane.knob)));
                let y = |v: f64| r.bottom() - 2.0 - ((v - lane.min) / (lane.max - lane.min)) as f32 * (r.height() - 4.0);
                let points: Vec<egui::Pos2> = lane.points.iter().map(|(b, v)| pos2(x(*b), y(*v))).collect();
                painter.add(egui::Shape::line(points, Stroke::new(1.5, t.content)));
            }
            if !d.tempos.is_empty() {
                let top = o.y + lanes_top + d.lanes.len() as f32 * LANE;
                labels.push((4.0, top + 4.0, Align2::LEFT_TOP, "tempo".into()));
                for (beat, bpm) in &d.tempos {
                    painter.text(pos2(x(*beat) + 3.0, top + 4.0), Align2::LEFT_TOP, format!("{bpm} bpm"), small.clone(), t.fg);
                }
            }
            // What is under a point: a note or block (their ends first), else an empty spot of the
            // roll or of the plays' rows (its beat on the grid, below it).
            let hit_at = |q: egui::Pos2| -> Option<Hit> {
                if let Some((_, h)) = hits.iter().find(|(r, _)| r.contains(q)) {
                    return Some(h.clone());
                }
                let beat = ((beat_at(q.x) / step).floor() * step).max(0.0);
                if roll && roll_rect.contains(q) {
                    let pitch = highest - ((q.y - o.y - roll_top) / ROW).floor() as f64;
                    return Some(Hit::Empty { beat, pitch: Some(pitch) });
                }
                (plays_rect.contains(q) || (q.x >= x(0.0) && q.y >= o.y)).then_some(Hit::Empty { beat, pitch: None })
            };
            let hover = response.hover_pos().and_then(hit_at);
            match &hover {
                Some(Hit::Note { end: true, .. } | Hit::Play { end: true, .. }) => {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal)
                }
                Some(Hit::Note { .. } | Hit::Play { .. }) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                _ => {}
            }
            // A drag: what it grabbed, drawn where it goes; written when it ends.
            if response.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
                self.drag = from.and_then(|q| hit_at(q).filter(|h| !matches!(h, Hit::Empty { .. })).map(|h| (h, q)));
            }
            if let (Some((hit, from)), Some(q)) = (&self.drag, response.interact_pointer_pos()) {
                let (dx, dy) = (((q.x - from.x) / beat_width) as f64, -((q.y - from.y) / ROW) as f64);
                if let Some(change) = dragged(project, cx.pattern, hit, dx, dy, step) {
                    // (where it goes: the change, drawn from what it would make)
                    let after = change.files[0].to.as_deref().unwrap_or("");
                    if let Ok(new) = crate::score::parse_pattern(cx.pattern, &file, after) {
                        let line = match hit {
                            Hit::Note { line, .. } | Hit::Play { line, .. } => *line,
                            Hit::Empty { .. } => 0,
                        };
                        if let Some(ev) = new.events.iter().find(|e| e.line == line) {
                            let ghost = match (&ev.verb, hit) {
                                (crate::score::Verb::Note { pitch, len, .. }, _) => {
                                    let y = y_of(pitch.round()) + ROW / 2.0;
                                    Some(Rect::from_min_max(
                                        pos2(x(ev.time), y - ROW / 2.0 + 1.0),
                                        pos2(x(ev.time + len), y + ROW / 2.0 - 1.0),
                                    ))
                                }
                                (crate::score::Verb::Play { times, .. }, Hit::Play { one, target, .. }) => {
                                    let row = play_rows.iter().position(|r| r == target).unwrap_or(0) as f32;
                                    let y = o.y + row * PLAYS;
                                    let long = one.unwrap_or(0.5) * *times as f64;
                                    Some(Rect::from_min_max(pos2(x(ev.time), y + 2.0), pos2(x(ev.time + long), y + PLAYS - 2.0)))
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
                    let (dx, dy) = (((q.x - from.x) / beat_width) as f64, -((q.y - from.y) / ROW) as f64);
                    if let Some(change) = dragged(project, cx.pattern, &hit, dx, dy, step) {
                        cx.asks.push(Ask::Write(change));
                    }
                }
            }
            // A click on an empty spot of the roll: a note of the instrument picked, there.
            if response.clicked() {
                if let (Some(Hit::Empty { beat, pitch: Some(pitch) }), Some(node)) =
                    (response.interact_pointer_pos().and_then(hit_at), drawing.as_deref())
                {
                    if let Some(c) = editing::add_note(project, cx.pattern, node, beat, pitch, step) {
                        cx.asks.push(Ask::Write(c));
                    }
                }
            }
            // Delete, the pointer over a note or a block.
            if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete)) {
                if let Some(Hit::Note { line, .. } | Hit::Play { line, .. }) = &hover {
                    if let Some(c) = editing::delete_command(project, cx.pattern, *line) {
                        cx.asks.push(Ask::Write(c));
                    }
                }
            }
            if response.secondary_clicked() {
                self.menu = response.interact_pointer_pos().and_then(hit_at);
                self.naming.clear();
            }
            // (open until a click outside: a new pattern's name is typed in it)
            let stays = egui::Popup::context_menu(&response).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            stays.show(|ui| {
                let Some(hit) = self.menu.clone() else {
                    ui.close();
                    return;
                };
                if let Some(open) = menu(ui, project, cx.pattern, &hit, &mut self.naming, cx.asks) {
                    pick = Some(open);
                }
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
            for (dx, y, align, text) in labels {
                painter.text(pos2(left + dx, y), align, text, small.clone(), t.fg);
            }
        });
        self.zoom.shown(&shown);
        if let Some(name) = pick {
            *cx.pattern = name;
        }
    }
}
