//! The song along the bottom: each pattern it plays, a row, every repeat a block. Click a block
//! to see its pattern; click the ruler to play from there.

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind};

use super::{theme, Ask, Cx, View};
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
            let t = theme::palette(ui);
            let small = theme::mono(theme::SMALL);
            // The ruler (click it to play from there): ticks every 4 beats, or 16 when far out.
            let ruler = Rect::from_min_size(pos2(o.x + NAMES, o.y), vec2(width - NAMES, RULER));
            painter.line_segment([pos2(x(0.0), o.y + RULER - 1.0), pos2(x(length), o.y + RULER - 1.0)], Stroke::new(1.0, t.fg));
            let step = if self.beat_width < 6.0 { 16 } else { 4 };
            for b in (0..=length.ceil() as usize).step_by(step) {
                let at = x(b as f64);
                painter.line_segment([pos2(at, o.y + RULER - 5.0), pos2(at, o.y + RULER - 1.0)], Stroke::new(1.0, t.fg));
                painter.text(pos2(at + 2.0, o.y + 1.0), Align2::LEFT_TOP, b.to_string(), small.clone(), t.fg);
            }
            painter.line_segment([pos2(x(length), o.y), pos2(x(length), o.y + height)], Stroke::new(2.0, t.fg));
            // A row for each pattern the song plays: its name, and a box for each time it plays;
            // the pattern shown above, inverted.
            let mut names: Vec<(usize, &str)> = cx.blocks.iter().map(|b| (b.row, b.pattern.as_str())).collect();
            names.sort();
            names.dedup();
            for (row, name) in names {
                let y = o.y + RULER + row as f32 * ROW;
                painter.text(pos2(o.x + 4.0, y + ROW / 2.0), Align2::LEFT_CENTER, name, small.clone(), t.fg);
            }
            let mut clicked_block = None;
            for b in cx.blocks {
                let y = o.y + RULER + b.row as f32 * ROW;
                let r = Rect::from_min_max(pos2(x(b.beat) + 1.0, y + 3.0), pos2(x(b.beat + b.beats) - 1.0, y + ROW - 3.0));
                let picked = b.pattern == *cx.pattern;
                let ink = if picked { t.bg } else { t.fg };
                painter.rect_filled(r, 0.0, if picked { t.fg } else { t.bg });
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, t.fg), StrokeKind::Inside);
                if r.width() > 24.0 {
                    painter.with_clip_rect(r.shrink(1.0)).text(
                        r.left_center() + vec2(4.0, 0.0),
                        Align2::LEFT_CENTER,
                        &b.pattern,
                        small.clone(),
                        ink,
                    );
                }
                if response.clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
                    clicked_block = Some(b.pattern.clone());
                }
            }
            if let Some(b) = cx.playhead {
                painter.line_segment([pos2(x(b), o.y), pos2(x(b), o.y + height)], Stroke::new(2.0, t.accent));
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
