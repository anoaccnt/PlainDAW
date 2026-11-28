//! The commands of one pattern, drawn: what it plays (other patterns, takes) at the top, its notes
//! as a piano roll, and a lane for each knob it moves. Ctrl+wheel zooms; the wheel scrolls.

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke};

use super::layout::{local_beat, pattern, Drawn};
use super::{node_color, Cx, View};
use crate::score::note_name;

const KEYS: f32 = 64.0; // the column of names at the left
const ROW: f32 = 11.0; // a semitone
const LANE: f32 = 54.0; // a knob's lane
const PLAYS: f32 = 22.0; // a row of what the pattern plays

pub struct Commands {
    beat_width: f32,
    /// The pattern the zoom was fitted to: a pattern newly shown is fitted to the view's width.
    fitted: Option<String>,
}

impl Commands {
    pub fn new() -> Self {
        Commands { beat_width: 48.0, fitted: None }
    }
}

impl View for Commands {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let Some(project) = cx.project else {
            ui.heading("Commands");
            ui.weak("(the project could not be read)");
            return;
        };
        ui.horizontal(|ui| {
            ui.heading("Commands");
            egui::ComboBox::from_id_salt("pattern").selected_text(format!("score/{}.pat", cx.pattern)).show_ui(ui, |ui| {
                for name in project.patterns.keys() {
                    ui.selectable_value(cx.pattern, name.clone(), format!("score/{name}.pat"));
                }
            });
        });
        if !project.patterns.contains_key(cx.pattern.as_str()) {
            ui.weak("there is no such pattern");
            return;
        }
        let d: Drawn = pattern(project, cx.pattern);
        ui.weak(format!(
            "{} beats · {} notes · {} knob lane{} · Ctrl+wheel zooms",
            crate::tools::beats(d.length),
            d.notes.len(),
            d.lanes.len(),
            if d.lanes.len() == 1 { "" } else { "s" }
        ));
        if self.fitted.as_deref() != Some(cx.pattern.as_str()) {
            self.fitted = Some(cx.pattern.clone());
            let room = ui.available_width() - KEYS - 40.0;
            self.beat_width = (room / d.length.max(1.0) as f32).clamp(6.0, 120.0);
        }
        if ui.ui_contains_pointer() {
            let (zoom, ctrl) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.ctrl || i.modifiers.command));
            if ctrl && zoom != 0.0 {
                self.beat_width = (self.beat_width * (1.0 + zoom * 0.004)).clamp(6.0, 400.0);
            }
        }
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
        let width = KEYS + (d.length.max(1.0) as f32) * self.beat_width + 40.0;
        let playhead = cx.playhead.and_then(|b| local_beat(cx.blocks, cx.pattern, b));
        let mut pick = None;
        egui::ScrollArea::both().id_salt("commands").auto_shrink([false, false]).show(ui, |ui| {
            let (response, painter) =
                ui.allocate_painter(vec2(width.max(ui.available_width()), height.max(ui.available_height())), Sense::click());
            let o = response.rect.min + vec2(0.0, 16.0);
            let x = |beat: f64| o.x + KEYS + beat as f32 * self.beat_width;
            // The ruler and the beat lines.
            let total = d.length.max(1.0).ceil() as usize;
            for b in 0..=total {
                let strong = b % 4 == 0;
                let color = if strong { Color32::from_gray(75) } else { Color32::from_gray(48) };
                painter.line_segment([pos2(x(b as f64), o.y), pos2(x(b as f64), o.y + height)], Stroke::new(1.0, color));
                if strong || self.beat_width > 30.0 {
                    painter.text(
                        pos2(x(b as f64) + 2.0, o.y - 14.0),
                        Align2::LEFT_TOP,
                        b.to_string(),
                        FontId::monospace(10.0),
                        Color32::GRAY,
                    );
                }
            }
            painter
                .line_segment([pos2(x(d.length), o.y - 14.0), pos2(x(d.length), o.y + height)], Stroke::new(2.0, Color32::from_gray(120)));
            // What it plays.
            for (row, target) in play_rows.iter().enumerate() {
                let y = o.y + row as f32 * PLAYS;
                painter.text(
                    pos2(o.x + 4.0, y + PLAYS / 2.0),
                    Align2::LEFT_CENTER,
                    target,
                    FontId::proportional(11.0),
                    Color32::LIGHT_GRAY,
                );
                for p in d.plays.iter().filter(|p| &p.target == target) {
                    let end = p.beats.map(|b| p.beat + b).unwrap_or(p.beat + 0.5);
                    let r = Rect::from_min_max(pos2(x(p.beat), y + 2.0), pos2(x(end).max(x(p.beat) + 3.0), y + PLAYS - 2.0));
                    let fill = if p.is_pattern { Color32::from_rgb(70, 90, 130) } else { node_color(target, 0.5) };
                    painter.rect_filled(r, 3.0, fill);
                    painter.text(r.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER, target, FontId::proportional(10.0), Color32::WHITE);
                    if p.is_pattern && response.double_clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
                        pick = Some(target.clone());
                    }
                }
            }
            // The piano roll.
            if !d.notes.is_empty() {
                let y_of = |pitch: f64| o.y + roll_top + (d.highest - pitch) as f32 * ROW;
                for k in 0..pitches {
                    let pitch = d.highest - k as f64;
                    let y = y_of(pitch);
                    let black = matches!((pitch.round() as i64).rem_euclid(12), 1 | 3 | 6 | 8 | 10);
                    painter.rect_filled(
                        Rect::from_min_size(pos2(o.x + KEYS, y), vec2(width, ROW)),
                        0.0,
                        if black { Color32::from_black_alpha(60) } else { Color32::TRANSPARENT },
                    );
                    if (pitch.round() as i64).rem_euclid(12) == 0 || pitches <= 16 {
                        painter.text(
                            pos2(o.x + KEYS - 4.0, y + ROW / 2.0),
                            Align2::RIGHT_CENTER,
                            note_name(pitch),
                            FontId::monospace(9.0),
                            Color32::GRAY,
                        );
                    }
                }
                for n in &d.notes {
                    let y = y_of(n.pitch.round());
                    let r = Rect::from_min_max(
                        pos2(x(n.beat) + 1.0, y + 1.0),
                        pos2(x(n.beat + n.beats).max(x(n.beat) + 3.0) - 1.0, y + ROW - 1.0),
                    );
                    painter.rect_filled(r, 2.0, node_color(&n.node, n.vel as f32));
                }
            }
            // A lane for each knob it moves.
            for (i, lane) in d.lanes.iter().enumerate() {
                let top = o.y + lanes_top + i as f32 * LANE;
                let r = Rect::from_min_size(pos2(o.x + KEYS, top), vec2(width - KEYS, LANE - 8.0));
                painter.rect_filled(r, 2.0, Color32::from_black_alpha(50));
                painter.text(
                    pos2(o.x + 4.0, top + 2.0),
                    Align2::LEFT_TOP,
                    format!("{}\n{}", lane.node, lane.knob),
                    FontId::proportional(10.0),
                    Color32::LIGHT_GRAY,
                );
                let y = |v: f64| r.bottom() - ((v - lane.min) / (lane.max - lane.min)) as f32 * r.height();
                let points: Vec<egui::Pos2> = lane.points.iter().map(|(b, v)| pos2(x(*b), y(*v))).collect();
                painter.add(egui::Shape::line(points, Stroke::new(2.0, node_color(&lane.node, 0.9))));
            }
            if !d.tempos.is_empty() {
                let top = o.y + lanes_top + d.lanes.len() as f32 * LANE;
                painter.text(pos2(o.x + 4.0, top + 4.0), Align2::LEFT_TOP, "tempo", FontId::proportional(10.0), Color32::LIGHT_GRAY);
                for (beat, bpm) in &d.tempos {
                    painter.text(
                        pos2(x(*beat) + 2.0, top + 4.0),
                        Align2::LEFT_TOP,
                        format!("{bpm} bpm"),
                        FontId::proportional(10.0),
                        Color32::from_rgb(220, 190, 90),
                    );
                }
            }
            if let Some(b) = playhead {
                painter.line_segment([pos2(x(b), o.y - 14.0), pos2(x(b), o.y + height)], Stroke::new(2.0, Color32::from_rgb(255, 120, 80)));
            }
        });
        if let Some(name) = pick {
            *cx.pattern = name;
        }
    }
}
