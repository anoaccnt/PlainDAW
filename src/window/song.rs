//! The song along the bottom: each pattern it plays, a row, every repeat a block. Click a block
//! to see its pattern; click the ruler to play from there.

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke};

use super::{Ask, Cx, View};
use crate::project::SONG;

const NAMES: f32 = 84.0;
const RULER: f32 = 16.0;
const ROW: f32 = 20.0;

pub struct Song {
    beat_width: f32,
}

impl Song {
    pub fn new() -> Self {
        Song { beat_width: 14.0 }
    }
}

impl View for Song {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let Some(project) = cx.project else { return };
        let rows = cx.blocks.iter().map(|b| b.row + 1).max().unwrap_or(0);
        let length = project.patterns.get(SONG).map(|_| project.pattern_length(SONG, &mut Vec::new()).unwrap_or(0.0)).unwrap_or(0.0);
        if ui.ui_contains_pointer() {
            let (zoom, ctrl) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.ctrl || i.modifiers.command));
            if ctrl && zoom != 0.0 {
                self.beat_width = (self.beat_width * (1.0 + zoom * 0.004)).clamp(2.0, 120.0);
            }
        }
        let width = NAMES + length.max(1.0) as f32 * self.beat_width + 40.0;
        let height = RULER + rows.max(1) as f32 * ROW + 6.0;
        egui::ScrollArea::horizontal().id_salt("song").auto_shrink([false, true]).show(ui, |ui| {
            let (response, painter) = ui.allocate_painter(vec2(width.max(ui.available_width()), height), Sense::click());
            let o = response.rect.min;
            let x = |beat: f64| o.x + NAMES + beat as f32 * self.beat_width;
            let ruler = Rect::from_min_size(pos2(o.x + NAMES, o.y), vec2(width - NAMES, RULER));
            painter.rect_filled(ruler, 0.0, Color32::from_gray(35));
            let step = if self.beat_width < 6.0 { 16 } else { 4 };
            for b in (0..=length.ceil() as usize).step_by(step) {
                painter.line_segment(
                    [pos2(x(b as f64), o.y + RULER - 5.0), pos2(x(b as f64), o.y + height)],
                    Stroke::new(1.0, Color32::from_gray(55)),
                );
                painter.text(pos2(x(b as f64) + 2.0, o.y + 1.0), Align2::LEFT_TOP, b.to_string(), FontId::monospace(10.0), Color32::GRAY);
            }
            painter.line_segment([pos2(x(length), o.y), pos2(x(length), o.y + height)], Stroke::new(2.0, Color32::from_gray(120)));
            let mut names: Vec<(usize, &str)> = cx.blocks.iter().map(|b| (b.row, b.pattern.as_str())).collect();
            names.sort();
            names.dedup();
            for (row, name) in names {
                let y = o.y + RULER + row as f32 * ROW;
                let picked = name == cx.pattern.as_str();
                painter.text(
                    pos2(o.x + 4.0, y + ROW / 2.0),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(11.0),
                    if picked { Color32::WHITE } else { Color32::GRAY },
                );
            }
            let mut clicked_block = None;
            for b in cx.blocks {
                let y = o.y + RULER + b.row as f32 * ROW;
                let r = Rect::from_min_max(pos2(x(b.beat) + 1.0, y + 2.0), pos2(x(b.beat + b.beats) - 1.0, y + ROW - 2.0));
                let picked = b.pattern == *cx.pattern;
                painter.rect_filled(r, 3.0, if picked { Color32::from_rgb(90, 120, 170) } else { Color32::from_rgb(60, 75, 100) });
                if r.width() > 30.0 {
                    painter.text(
                        r.left_center() + vec2(4.0, 0.0),
                        Align2::LEFT_CENTER,
                        &b.pattern,
                        FontId::proportional(10.0),
                        Color32::WHITE,
                    );
                }
                if response.clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
                    clicked_block = Some(b.pattern.clone());
                }
            }
            if let Some(b) = cx.playhead {
                painter.line_segment([pos2(x(b), o.y), pos2(x(b), o.y + height)], Stroke::new(2.0, Color32::from_rgb(255, 120, 80)));
            }
            if response.clicked() {
                if let Some(q) = response.interact_pointer_pos() {
                    if ruler.contains(q) {
                        let beat = ((q.x - x(0.0)) / self.beat_width).max(0.0) as f64;
                        cx.asks.push(Ask::Play { from: beat.floor() });
                    } else if let Some(name) = clicked_block {
                        *cx.pattern = name;
                    } else if q.x < o.x + NAMES {
                        *cx.pattern = SONG.to_string();
                    }
                }
            }
        });
    }
}
