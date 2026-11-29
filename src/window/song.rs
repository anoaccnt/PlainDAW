//! The song along the bottom: song.pat, laid out (or the file itself, as code). A row for each
//! pattern the song plays, a block for every time it plays it. Click a block or a name to see that
//! pattern in the commands; click the ruler to play from there. The other patterns (played inside
//! another, or not at all) are in its Patterns menu.

use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind};

use super::{header_with, show_code, theme, Ask, Cx, FileText, Mode, TimeZoom, View};
use crate::project::SONG;
use crate::score::Verb;

const NAMES: f32 = 84.0;
const RULER: f32 = 16.0;
const ROW: f32 = 20.0;

pub struct Song {
    mode: Mode,
    zoom: TimeZoom,
    text: FileText,
}

impl Song {
    pub fn new() -> Self {
        Song { mode: Mode::View, zoom: TimeZoom::new(14.0, (2.0, 120.0)), text: FileText::default() }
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
                for name in project.patterns.keys().filter(|n| n.as_str() != SONG) {
                    let by: Vec<&str> = project
                        .patterns
                        .iter()
                        .filter(|(_, p)| p.events.iter().any(|e| matches!(e.verb, Verb::Play { .. }) && &e.target == name))
                        .map(|(n, _)| n.as_str())
                        .collect();
                    let said = if by.is_empty() { "played by no pattern".to_string() } else { format!("played by {}", by.join(", ")) };
                    if ui.add(theme::item(name.as_str())).on_hover_text(said).clicked() {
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
        let area = self.zoom.area(ui, NAMES, egui::ScrollArea::both().id_salt("song").auto_shrink([false, false]));
        let beat_width = self.zoom.beat_width;
        let width = NAMES + length.max(1.0) as f32 * beat_width + 40.0;
        let height = RULER + rows.len().max(1) as f32 * ROW + 6.0;
        let shown = area.show(ui, |ui| {
            let (response, painter) = ui.allocate_painter(vec2(width.max(ui.available_width()), height), Sense::click());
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
            let row_rect = |row: usize| Rect::from_min_size(pos2(left, o.y + RULER + row as f32 * ROW + 2.0), vec2(NAMES - 6.0, ROW - 4.0));
            let mut clicked = None;
            for b in cx.blocks {
                let y = o.y + RULER + b.row as f32 * ROW;
                let r = Rect::from_min_max(pos2(x(b.beat) + 1.0, y + 3.0), pos2(x(b.beat + b.beats) - 1.0, y + ROW - 3.0));
                let picked = b.pattern == *cx.pattern;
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
                if response.clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) {
                    clicked = Some(b.pattern.clone());
                }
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
            if response.clicked() {
                if let Some(q) = response.interact_pointer_pos() {
                    if ruler.contains(q) {
                        let beat = ((q.x - x(0.0)) / beat_width).max(0.0) as f64;
                        cx.asks.push(Ask::Play { from: beat.floor() });
                    } else if let Some(row) = (0..rows.len()).find(|r| row_rect(*r).contains(q)) {
                        *cx.pattern = rows[row].clone();
                    } else if let Some(name) = clicked {
                        *cx.pattern = name;
                    }
                }
            }
        });
        self.zoom.shown(&shown);
    }
}
