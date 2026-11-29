//! The commands of one pattern (the one picked in the song along the bottom), as code or drawn.
//! As code: its file. Drawn: what it plays (other patterns, takes) at the top, its notes as a
//! piano roll, and a lane for each knob it moves. Ctrl+wheel zooms; the wheel scrolls.

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke};

use super::layout::{local_beat, pattern, Drawn};
use super::{header, show_code, theme, Cx, FileText, Mode, TimeZoom, View};
use crate::project::SONG;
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
}

impl Commands {
    pub fn new() -> Self {
        Commands { mode: Mode::Code, zoom: TimeZoom::new(48.0, (6.0, 400.0)), fitted: None, text: FileText::default() }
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
            show_code(ui, "pattern code", self.text.read(ui, project.root.join(file)), f32::INFINITY);
            return;
        }
        let d: Drawn = pattern(project, cx.pattern);
        ui.label(format!(
            "{} beats · {} notes · {} knob lane{} · Ctrl+wheel zooms",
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
        let play_rows: Vec<String> = {
            let mut rows: Vec<String> = Vec::new();
            for p in &d.plays {
                if !rows.contains(&p.target) {
                    rows.push(p.target.clone());
                }
            }
            rows
        };
        let pitches = (d.highest - d.lowest).max(1.0) as usize + 1;
        let roll_top = play_rows.len() as f32 * PLAYS + if play_rows.is_empty() { 0.0 } else { 6.0 };
        let roll_h = if d.notes.is_empty() { 0.0 } else { pitches as f32 * ROW };
        let lanes_top = roll_top + roll_h + 6.0;
        let tempo_h = if d.tempos.is_empty() { 0.0 } else { 24.0 };
        let height = lanes_top + d.lanes.len() as f32 * LANE + tempo_h + 20.0;
        let width = KEYS + (d.length.max(1.0) as f32) * beat_width + 40.0;
        let playhead = cx.playhead.and_then(|b| local_beat(cx.blocks, cx.pattern, b));
        let mut pick = None;
        let shown = area.show(ui, |ui| {
            let (response, painter) =
                ui.allocate_painter(vec2(width.max(ui.available_width()), height.max(ui.available_height())), Sense::click());
            let t = theme::palette(ui);
            let o = response.rect.min + vec2(0.0, 18.0);
            let x = |beat: f64| o.x + KEYS + beat as f32 * beat_width;
            let small = theme::mono(theme::SMALL);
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
            for (row, target) in play_rows.iter().enumerate() {
                let y = o.y + row as f32 * PLAYS;
                labels.push((4.0, y + PLAYS / 2.0, Align2::LEFT_CENTER, target.clone()));
                for p in d.plays.iter().filter(|p| &p.target == target) {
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
                }
            }
            // The piano roll: a dotted line under each C. The picked node's notes solid (all of
            // them, when none is picked), the others' in outline; the louder, the taller.
            if !d.notes.is_empty() {
                let y_of = |pitch: f64| o.y + roll_top + (d.highest - pitch) as f32 * ROW;
                for k in 0..pitches {
                    let pitch = d.highest - k as f64;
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
