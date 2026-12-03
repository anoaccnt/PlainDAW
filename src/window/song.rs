//! The song along the bottom: song.pat, laid out (or the file itself, as code). A row for each
//! pattern the song plays, a block for every time it plays it. Click a block or a name to see that
//! pattern in the commands (its row's name inverted); click the ruler to play from there. The other patterns (played inside
//! another, or not at all) are in its Patterns menu.
//!
//! Its blocks are edited as a pattern's (in the commands) are, written into song.pat at once, each
//! block a `play` line: a click on an empty spot of a row plays that row's pattern there; dragged, a
//! block moves in time only (another pattern there: delete it, click the other's row), snapping to
//! bars (beats when a beat is drawn wide enough) or the grid picked in the right-click menu, where
//! snap is turned off too (then to a hundredth of a beat); the one clicked is chosen
//! (in the pick's colour, the others plain), Delete or the right-click menu deletes it; a right-click on an empty spot plays a
//! pattern there, or a new one. Several are chosen as in the commands: Ctrl+click adds one or
//! takes it out, Ctrl+drag from an empty spot draws a box that adds what it touches; one of
//! them dragged moves them all, Delete deletes them all.

use std::collections::BTreeSet;

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind};

use super::commands::{boxed, dragged, draw_box, grid_menu, menu, moving, Hit};
use super::{header_with, show_code, theme, Ask, Cx, FileText, Mode, TimeZoom, View};
use crate::project::SONG;
use crate::score::Verb;

/// The height of the song's tempo lane.
const TEMPO: f32 = 48.0;

const NAMES: f32 = 84.0;
const RULER: f32 = 16.0;

pub struct Song {
    mode: Mode,
    zoom: TimeZoom,
    text: FileText,
    drag: Option<(Hit, egui::Pos2)>,
    menu: Option<Hit>,
    naming: Option<String>,
    /// The blocks chosen: their lines in song.pat.
    chosen: BTreeSet<usize>,
    /// A box being drawn (Ctrl+drag) to choose what it touches: where it began, from the view's
    /// corner.
    boxing: Option<egui::Vec2>,
    /// The grid the edits snap to (none: by the zoom), and whether they snap.
    grid: Option<f64>,
    snap: bool,
}

impl Song {
    pub fn new() -> Self {
        Song {
            mode: Mode::View,
            zoom: TimeZoom::new(14.0, (2.0, 120.0), 20.0, (12.0, 64.0)),
            text: FileText::default(),
            drag: None,
            menu: None,
            naming: None,
            chosen: BTreeSet::new(),
            boxing: None,
            grid: None,
            snap: true,
        }
    }

    pub fn showing(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }
}

impl View for Song {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let Some(project) = cx.project else { return };
        let file = project.patterns.get(SONG).map(|p| p.file.clone()).unwrap_or_else(|| format!("score/{SONG}.pat"));
        let picked = &mut *cx.pattern;
        header_with(ui, "Song", &file, &mut self.mode, |ui| {
            ui.menu_button("Patterns", |ui| {
                super::theme::menu(ui);
                for name in project.patterns.keys().filter(|n| n.as_str() != SONG) {
                    let by: Vec<&str> = project
                        .patterns
                        .iter()
                        .filter(|(_, p)| p.events.iter().any(|e| matches!(e.verb, Verb::Play { .. }) && &e.target == name))
                        .map(|(n, _)| n.as_str())
                        .collect();
                    let said = if by.is_empty() { "played by no pattern".to_string() } else { format!("played by {}", by.join(", ")) };
                    // (the one shown above: marked)
                    if ui.selectable_label(*picked == *name, name.as_str()).on_hover_text(said).clicked() {
                        *picked = name.clone();
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text("every pattern: those inside another, or played by none, too");
        });
        if self.mode == Mode::Code {
            show_code(ui, "song code", self.text.read(ui, project.root.join(&file)), f32::INFINITY, &file);
            return;
        }
        // A row for each pattern the song plays, in the order they first play (the others are in
        // the Patterns menu: a row would stay empty).
        let mut rows: Vec<String> = Vec::new();
        for b in cx.blocks {
            if rows.len() <= b.row {
                rows.resize(b.row + 1, String::new());
            }
            rows[b.row] = b.pattern.clone();
        }
        let length = project.patterns.get(SONG).map(|_| project.pattern_length(SONG, &mut Vec::new()).unwrap_or(0.0)).unwrap_or(0.0);
        // (the whole song across the view, until zoomed)
        self.zoom.fit(&format!("{}|{SONG}", project.root.display()), ui.available_width() - NAMES - 40.0, length);
        let area = self.zoom.area(ui, NAMES, RULER, egui::ScrollArea::both().id_salt("song").auto_shrink([false, false]));
        let row = self.zoom.row;
        let beat_width = self.zoom.beat_width;
        let width = NAMES + length.max(1.0) as f32 * beat_width + 40.0;
        // The song's tempo, under its rows, as a pattern's lane (if it says one).
        let drawn = super::layout::pattern(project, SONG);
        let tempo = drawn.lanes.iter().find(|l| l.node == crate::project::CLOCK);
        let tempo_h = if tempo.is_some() { TEMPO } else { 0.0 };
        let height = RULER + rows.len().max(1) as f32 * row + 6.0 + tempo_h;
        let shown = area.show(ui, |ui| {
            let (response, painter) =
                ui.allocate_painter(vec2(width.max(ui.available_width()), height.max(ui.available_height())), Sense::click_and_drag());
            let o = response.rect.min;
            let x = |beat: f64| o.x + NAMES + beat as f32 * beat_width;
            let t = theme::palette(ui);
            let small = theme::mono(theme::SMALL);
            // A name in the column at the left: the one shown above, inverted.
            let name_at = |r: Rect, name: &str, picked: bool| {
                if picked {
                    painter.rect_filled(r, t.round, t.pick);
                }
                painter.with_clip_rect(r).text(
                    r.left_center() + vec2(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    name,
                    small.clone(),
                    if picked { t.on_pick } else { t.fg },
                );
            };
            // The ruler (click it to play from there): ticks every 4 beats, or 16 when far out.
            let ruler = Rect::from_min_size(pos2(o.x + NAMES, o.y), vec2(width - NAMES, RULER));
            painter.line_segment([pos2(x(0.0), o.y + RULER - 1.0), pos2(x(length), o.y + RULER - 1.0)], Stroke::new(1.0, t.line));
            let step = if beat_width < 6.0 { 16 } else { 4 };
            for b in (0..=length.ceil() as usize).step_by(step) {
                let at = x(b as f64);
                painter.line_segment([pos2(at, o.y + RULER - 5.0), pos2(at, o.y + RULER - 1.0)], Stroke::new(1.0, t.line));
                painter.text(pos2(at + 2.0, o.y + 1.0), Align2::LEFT_TOP, b.to_string(), small.clone(), t.fg);
            }
            painter.line_segment([pos2(x(length), o.y), pos2(x(length), o.y + height)], Stroke::new(2.0, t.line));
            // Each row: the pattern's name, and a box for each time the song plays it; the pattern
            // shown above, inverted. The names are drawn last, in a column that stays at the left
            // when the song is scrolled along.
            let left = o.x.max(ui.clip_rect().left());
            let row_rect = |k: usize| Rect::from_min_size(pos2(left, o.y + RULER + k as f32 * row + 2.0), vec2(NAMES - 6.0, row - 4.0));
            let mut clicked = None;
            let mut tempo_row: Option<Rect> = None;
            // (edits snap to bars, or to beats when a beat is drawn wide enough to aim at one, or to
            // the grid picked; not snapping, to a hundredth of a beat)
            let by_zoom = if beat_width >= 24.0 { 1.0 } else { 4.0 };
            let (step, snapping) = (self.grid.unwrap_or(by_zoom), self.snap);
            let place = move |b: f64| if snapping { (b / step + 1e-9).floor() * step } else { (b * 100.0).floor() / 100.0 };
            // The grid under the blocks: bars, beats and the grid's steps down, a line under each row.
            let clip = ui.clip_rect();
            let shown_beats = (((clip.left() - x(0.0)) / beat_width) as f64, ((clip.right() - x(0.0)) / beat_width) as f64);
            let rows_bottom = o.y + RULER + rows.len().max(1) as f32 * row;
            super::commands::grid_lines(
                &painter,
                &t,
                x,
                beat_width,
                snapping.then_some(step),
                shown_beats,
                length,
                (o.y + RULER, rows_bottom),
            );
            for k in 1..=rows.len() {
                let y = o.y + RULER + k as f32 * row;
                theme::grid(&painter, pos2(x(0.0), y), pos2(x(length), y), theme::Grid::Row, &t);
            }
            // (the grid, as short ticks under the ruler, when it is finer than its ticks)
            if snapping && step < 4.0 && step as f32 * beat_width >= 6.0 {
                let n = (length / step).round() as usize;
                for k in (1..n).filter(|k| ((*k as f64 * step) % 4.0).abs() > 1e-6) {
                    let at = x(k as f64 * step);
                    painter.line_segment([pos2(at, o.y + RULER - 3.0), pos2(at, o.y + RULER - 1.0)], Stroke::new(1.0, t.line));
                }
            }
            let mut hits: Vec<(Rect, Hit)> = Vec::new();
            // (the blocks chosen, while their lines still play a pattern)
            let chosen: BTreeSet<usize> = self.chosen.iter().copied().filter(|l| cx.blocks.iter().any(|b| b.line == *l)).collect();
            for b in cx.blocks {
                let y = o.y + RULER + b.row as f32 * row;
                let r = Rect::from_min_max(pos2(x(b.beat) + 1.0, y + 3.0), pos2(x(b.beat + b.beats) - 1.0, y + row - 3.0));
                hits.push((r, Hit::Play { line: b.line, beat: b.beat, one: Some(b.beats), target: b.pattern.clone(), is_pattern: true }));
                // (only the block chosen stands out: the pattern shown above is said by its row's name)
                let picked = chosen.contains(&b.line);
                let round = t.round.min(r.height() / 2.0);
                painter.rect_filled(r, round, if picked { t.pick } else { t.boxes });
                painter.rect_stroke(r, round, Stroke::new(1.0, if picked { t.pick } else { t.line }), StrokeKind::Inside);
                if r.width() > 24.0 {
                    painter.with_clip_rect(r.shrink(1.0)).text(
                        r.left_center() + vec2(4.0, 0.0),
                        Align2::LEFT_CENTER,
                        &b.pattern,
                        small.clone(),
                        if picked { t.on_pick } else { t.fg },
                    );
                }
            }
            let hit_at = |q: egui::Pos2| -> Option<Hit> {
                if let Some((_, h)) = hits.iter().find(|(r, _)| r.contains(q)) {
                    return Some(h.clone());
                }
                let beat = place(((q.x - x(0.0)) / beat_width) as f64).max(0.0);
                let k = ((q.y - o.y - RULER) / row).floor();
                let on_row = (k >= 0.0).then(|| rows.get(k as usize).cloned()).flatten();
                // (the tempo's lane: nothing there to make)
                let tempo_top = rows_bottom + 6.0;
                if tempo.is_some() && q.y >= tempo_top && q.y < tempo_top + TEMPO - 6.0 {
                    return None;
                }
                (q.y > o.y + RULER && q.x >= x(0.0)).then_some(Hit::Empty { beat, pitch: None, row: on_row })
            };
            let hover = response.hover_pos().and_then(hit_at);
            if let Some(Hit::Play { .. }) = &hover {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }
            // A drag: the block grabbed (one of those chosen: all of them); with Ctrl, from an
            // empty spot, a box: what it touches is added to those chosen.
            let ctrl = ui.input(|i| i.modifiers.command);
            if response.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).or(response.interact_pointer_pos());
                match from.map(|q| (hit_at(q), q)) {
                    Some((Some(h @ Hit::Play { .. }), q)) => {
                        if let Hit::Play { line, .. } = &h {
                            if ctrl {
                                self.chosen = chosen.clone();
                                self.chosen.insert(*line);
                            } else if !chosen.contains(line) {
                                self.chosen = BTreeSet::from([*line]);
                            }
                        }
                        self.drag = Some((h, q));
                    }
                    Some((_, q)) if ctrl => self.boxing = Some(q - response.rect.min),
                    Some(_) => {}
                    None => {}
                }
            }
            if let (Some(start), Some(q)) = (self.boxing, response.interact_pointer_pos()) {
                let area = Rect::from_two_pos(response.rect.min + start, q);
                draw_box(&painter, area, &t);
                if response.drag_stopped() {
                    self.chosen = chosen.union(&boxed(&hits, area)).copied().collect();
                    self.boxing = None;
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                self.boxing = None;
            }
            // (what a drag moves: the blocks chosen now, this frame's choosing included)
            let group = self.chosen.clone();
            // (along, in beats)
            let along = |q: egui::Pos2, from: egui::Pos2| ((q.x - from.x) / beat_width) as f64;
            // A block dragged: drawn where it goes; written when the drag ends.
            if let (Some((hit @ Hit::Play { .. }, from)), Some(q)) = (&self.drag, response.interact_pointer_pos()) {
                let dx = along(q, *from);
                if let Some(change) = dragged(project, SONG, hit, dx, None, step, snapping, &group) {
                    let after = change.files[0].to.as_deref().unwrap_or("");
                    if let Ok(new) = crate::score::parse_pattern(SONG, &file, after) {
                        for ev in moving(hit, &group).iter().filter_map(|line| new.events.iter().find(|e| e.line == *line)) {
                            // (on the row of what it plays now, as long as that is)
                            let k = rows.iter().position(|r| *r == ev.target).unwrap_or(0) as f32;
                            let y = o.y + RULER + k * row;
                            let long = match &ev.verb {
                                Verb::Play { len: Some(l), .. } => *l,
                                _ => project.pattern_length(&ev.target, &mut Vec::new()).unwrap_or(1.0),
                            };
                            let g = Rect::from_min_max(pos2(x(ev.time), y + 2.0), pos2(x(ev.time + long), y + row - 2.0));
                            painter.rect_stroke(g, t.round.min(4.0), Stroke::new(2.0, t.fg), StrokeKind::Inside);
                        }
                    }
                }
            }
            if response.drag_stopped() {
                if let (Some((hit, from)), Some(q)) = (self.drag.take(), response.interact_pointer_pos()) {
                    let dx = along(q, from);
                    if let Some(change) = dragged(project, SONG, &hit, dx, None, step, snapping, &group) {
                        cx.asks.push(Ask::Write(change));
                    }
                }
            }
            // Delete: the blocks chosen, else the one the pointer is over (the pointer over the song:
            // what is chosen in a pattern above stays).
            if response.contains_pointer() && super::keys::pressed(ui, super::keys::Act::Delete) {
                let change = if chosen.len() > 1 {
                    super::editing::delete_group(project, SONG, &chosen.iter().copied().collect::<Vec<_>>())
                } else {
                    chosen
                        .first()
                        .copied()
                        .or(match &hover {
                            Some(Hit::Play { line, .. }) => Some(*line),
                            _ => None,
                        })
                        .and_then(|l| super::editing::delete_command(project, SONG, l))
                };
                if let Some(c) = change {
                    cx.asks.push(Ask::Write(c));
                    self.chosen.clear();
                }
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) && !ui.ctx().egui_wants_keyboard_input() {
                self.chosen.clear();
            }
            if response.secondary_clicked() {
                self.menu = response.interact_pointer_pos().and_then(hit_at);
                // (one of those chosen: they stay chosen, the menu's Delete deletes them all)
                if let Some(Hit::Play { line, .. }) = &self.menu {
                    if !chosen.contains(line) {
                        self.chosen = BTreeSet::from([*line]);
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
                if let Some(open) = menu(ui, project, SONG, &hit, &mut self.naming, &self.chosen, cx.asks) {
                    clicked = Some(open);
                }
                // The song's own: what its edits snap to.
                ui.separator();
                grid_menu(ui, &mut self.grid, &mut self.snap, by_zoom);
            });
            if let Some(lane) = tempo {
                let top = o.y + RULER + rows.len().max(1) as f32 * row + 6.0;
                let r = Rect::from_min_max(pos2(x(0.0), top), pos2(x(length), top + TEMPO - 6.0));
                painter.rect_stroke(r, t.round, Stroke::new(1.0, t.line), StrokeKind::Inside);
                let y = |v: f64| r.bottom() - 2.0 - ((v - lane.min) / (lane.max - lane.min)) as f32 * (r.height() - 4.0);
                let points: Vec<egui::Pos2> = lane.points.iter().map(|(b, v)| pos2(x(*b), y(*v))).collect();
                painter.add(egui::Shape::line(points, Stroke::new(1.5, t.content)));
                for (beat, bpm) in &drawn.tempos {
                    painter.text(pos2(x(*beat) + 3.0, r.top() + 2.0), Align2::LEFT_TOP, format!("{bpm} bpm"), small.clone(), t.fg);
                }
                tempo_row = Some(Rect::from_min_size(pos2(left, top + 2.0), vec2(NAMES - 6.0, TEMPO - 10.0)));
            }
            if let Some(b) = cx.playhead {
                painter.line_segment([pos2(x(b), o.y), pos2(x(b), o.y + height)], Stroke::new(2.0, t.accent));
            }
            if left > o.x {
                let (top, end) = (response.rect.top(), response.rect.bottom());
                painter.rect_filled(Rect::from_min_max(pos2(left, top), pos2(left + NAMES - 2.0, end)), 0.0, t.bg);
                painter.line_segment([pos2(left + NAMES - 2.0, top), pos2(left + NAMES - 2.0, end)], Stroke::new(1.0, t.line));
            }
            for (row, name) in rows.iter().enumerate() {
                name_at(row_rect(row), name, name == cx.pattern.as_str());
            }
            if let Some(r) = tempo_row {
                name_at(r, "tempo", false);
            }
            if response.clicked() {
                if let Some(q) = response.interact_pointer_pos() {
                    if ruler.contains(q) {
                        let beat = ((q.x - x(0.0)) / beat_width).max(0.0) as f64;
                        cx.asks.push(Ask::Play { from: beat.floor() });
                    } else if let Some(row) = (0..rows.len()).find(|r| row_rect(*r).contains(q)) {
                        *cx.pattern = rows[row].clone();
                    } else {
                        // A block: its pattern shown above, the block chosen; an empty spot of a
                        // row: that row's pattern played there (and chosen); else none chosen.
                        match hit_at(q) {
                            // (with Ctrl: added to those chosen, or taken out)
                            Some(Hit::Play { line, .. }) if ctrl => {
                                // (from those chosen now: none whose line no longer plays one)
                                self.chosen = chosen.clone();
                                if !self.chosen.remove(&line) {
                                    self.chosen.insert(line);
                                }
                            }
                            _ if ctrl => {}
                            Some(Hit::Play { line, target, .. }) => {
                                *cx.pattern = target;
                                self.chosen = BTreeSet::from([line]);
                            }
                            Some(Hit::Empty { beat, row: Some(target), .. }) => {
                                if let Some(c) = super::editing::add_play(project, SONG, &target, beat) {
                                    self.chosen = project
                                        .texts
                                        .get(&file)
                                        .map(|text| super::editing::play_line(text, &target, beat))
                                        .into_iter()
                                        .collect();
                                    cx.asks.push(Ask::Write(c));
                                }
                            }
                            _ => self.chosen.clear(),
                        }
                    }
                }
            }
            // (a block's Open, from its menu)
            if let Some(name) = clicked {
                *cx.pattern = name;
            }
        });
        self.zoom.shown(&shown);
    }
}
