//! The Sounds page's editing: a sound dragged in (one of the song's, or one from the computer)
//! is drawn; dragging across it chooses a part, and the part is kept, taken out, faded in or out,
//! made louder or quieter, normalized or reversed (the whole sound when no part is chosen). The
//! edits stay here, with undo, until saved: as a new take, or over the old one (only a take of the
//! song, never a file elsewhere on the computer). The same edits are `opendaw tool …`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{theme, Ask, Dragged};
use crate::sounds::Sound;
use crate::tools;

#[derive(Default)]
pub struct Editor {
    /// The sound's file, and the sound as it is now.
    file: Option<PathBuf>,
    sound: Option<Sound>,
    undo: Vec<(Vec<f32>, Vec<f32>)>,
    /// The part chosen, in samples (from, to).
    part: Option<(usize, usize)>,
    dragging_from: Option<usize>,
    changed: bool,
    /// When "Save over" was clicked once (a second click saves).
    armed: Option<std::time::Instant>,
    pub said: Option<String>,
}

impl Editor {
    fn open(&mut self, path: &Path) {
        match crate::sounds::decode(path) {
            Ok(s) => {
                let dropped = self.changed;
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                self.said = Some(if dropped {
                    format!("editing {name} (the edits not saved before were dropped)")
                } else {
                    format!("editing {name}")
                });
                self.file = Some(path.to_path_buf());
                self.sound = Some(s);
                self.undo.clear();
                self.part = None;
                self.changed = false;
            }
            Err(e) => self.said = Some(format!("{} {e}", path.display())),
        }
    }

    /// The part to work on: the chosen one, or the whole sound.
    fn range(&self) -> (usize, usize) {
        let n = self.sound.as_ref().map(|s| s.0.len()).unwrap_or(0);
        self.part.filter(|(a, b)| b > a).unwrap_or((0, n))
    }

    /// An edit, kept for undo.
    fn edit(&mut self, what: &str, f: impl FnOnce(&mut Vec<f32>, &mut Vec<f32>, u32, usize, usize) -> Option<(usize, usize)>) {
        let (a, b) = self.range();
        let Some((l, r, rate)) = &mut self.sound else { return };
        self.undo.push((l.clone(), r.clone()));
        if self.undo.len() > 30 {
            self.undo.remove(0);
        }
        self.part = f(l, r, *rate, a, b);
        self.changed = true;
        self.said = Some(what.to_string());
    }

    fn save(&mut self, song: &Path, over: bool) {
        let (Some((l, r, rate)), Some(file)) = (&self.sound, &self.file) else { return };
        let to = if over {
            file.clone()
        } else {
            let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "sound".into());
            let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-').trim_end_matches("-edit").to_string();
            crate::sounds::free_take(song, &format!("{}-edit", if stem.is_empty() { "sound" } else { &stem }))
        };
        let done = std::fs::create_dir_all(song.join("takes"))
            .map_err(|e| e.to_string())
            .and_then(|_| crate::sounds::write(&to, l.clone(), r.clone(), *rate));
        let rel = to.strip_prefix(song).unwrap_or(&to).to_string_lossy().replace('\\', "/");
        self.said = Some(match done {
            Ok(()) => {
                self.file = Some(to.clone());
                self.changed = false;
                format!("saved {rel}")
            }
            Err(e) => e,
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, song: &Path, asks: &mut Vec<Ask>) {
        let area = ui.max_rect();
        let t = theme::palette(ui);
        let name = self.file.as_ref().map(|f| f.strip_prefix(song).unwrap_or(f).display().to_string());
        ui.horizontal(|ui| {
            ui.heading("Editing");
            match &name {
                Some(n) => ui.label(format!("{n}{}", if self.changed { " (edited, not saved)" } else { "" })),
                None => ui.label("drag a sound here, from the song's sounds or from the computer's"),
            };
        });
        if let Some((l, r, rate)) = &self.sound {
            let (l, r, rate) = (l.clone(), r.clone(), *rate);
            let n = l.len().max(1);
            let seconds = |k: usize| k as f64 / rate as f64;
            ui.horizontal(|ui| {
                let (a, b) = self.range();
                let what = match self.part {
                    Some((a, b)) if b > a => format!("the part from {:.3} s to {:.3} s ({:.3} s)", seconds(a), seconds(b), seconds(b - a)),
                    _ => format!("all of it ({:.3} s): drag across it to choose a part", seconds(n)),
                };
                if ui.button("Hear").clicked() {
                    asks.push(Ask::Hear(Arc::new((l[a..b].to_vec(), r[a..b].to_vec(), rate))));
                }
                ui.label(what);
            });
            // The sound: the left side above, the right below; the part chosen inverted.
            let height = (ui.available_height() - 40.0).max(60.0);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click_and_drag());
            let at = |x: f32| (((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * n as f64) as usize;
            if resp.drag_started() {
                // (from where the button went down, not where the drag was first seen)
                if let Some(p) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
                    self.dragging_from = Some(at(p.x));
                }
            }
            if let (Some(from), Some(p)) = (self.dragging_from, resp.interact_pointer_pos()) {
                let to = at(p.x);
                self.part = Some((from.min(to), from.max(to)));
            }
            if resp.drag_stopped() {
                self.dragging_from = None;
            }
            if resp.clicked() {
                self.part = None;
            }
            let painter = ui.painter_at(rect);
            painter.rect_stroke(rect, 0.0, egui::Stroke::new(1.0, t.fg), egui::StrokeKind::Inside);
            let x_of = |k: usize| rect.left() + rect.width() * k as f32 / n as f32;
            let chosen = self.part.filter(|(a, b)| b > a);
            if let Some((a, b)) = chosen {
                painter.rect_filled(egui::Rect::from_x_y_ranges(x_of(a)..=x_of(b), rect.y_range()), 0.0, t.fg);
            }
            let columns = rect.width().max(1.0) as usize;
            for (side, samples) in [(0, &l), (1, &r)] {
                let half = rect.height() / 2.0;
                let mid = rect.top() + half * (side as f32 + 0.5);
                for c in 0..columns {
                    let (s0, s1) = (c * n / columns, ((c + 1) * n / columns).max(c * n / columns + 1).min(n));
                    if s0 >= samples.len() {
                        break;
                    }
                    let (lo, hi) = samples[s0..s1.min(samples.len())].iter().fold((0f32, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                    let x = rect.left() + c as f32 + 0.5;
                    let ink = if chosen.is_some_and(|(a, b)| s0 >= a && s0 < b) { t.bg } else { t.fg };
                    let y = |v: f32| mid - v.clamp(-1.0, 1.0) * half * 0.45;
                    painter.line_segment([egui::pos2(x, y(hi)), egui::pos2(x, y(lo) + 0.5)], egui::Stroke::new(1.0, ink));
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Keep").on_hover_text("keep the part, take out the rest").clicked() {
                    self.edit("kept the part", |l, r, rate, a, b| {
                        (*l, *r) = tools::keep(l, r, rate, a, b);
                        None
                    });
                }
                if ui.add_enabled(chosen.is_some(), egui::Button::new("Delete")).on_hover_text("take the part out").clicked() {
                    self.edit("took the part out", |l, r, rate, a, b| {
                        (*l, *r) = tools::take_out(l, r, rate, a, b);
                        None
                    });
                }
                if ui.button("Fade in").clicked() {
                    self.edit("faded in", |l, r, _, a, b| {
                        tools::fade(l, r, a, b, true);
                        Some((a, b))
                    });
                }
                if ui.button("Fade out").clicked() {
                    self.edit("faded out", |l, r, _, a, b| {
                        tools::fade(l, r, a, b, false);
                        Some((a, b))
                    });
                }
                if ui.button("+3 dB").clicked() {
                    self.edit("3 dB louder", |l, r, _, a, b| {
                        tools::gain(l, r, a, b, 3.0);
                        Some((a, b))
                    });
                }
                if ui.button("-3 dB").clicked() {
                    self.edit("3 dB quieter", |l, r, _, a, b| {
                        tools::gain(l, r, a, b, -3.0);
                        Some((a, b))
                    });
                }
                if ui.button("Normalize").on_hover_text("its loudest sample to -1 dB").clicked() {
                    self.edit("normalized to -1 dB", |l, r, _, a, b| {
                        tools::normalize(&mut l[a..b], &mut r[a..b], -1.0);
                        Some((a, b))
                    });
                }
                if ui.button("Reverse").clicked() {
                    self.edit("reversed", |l, r, _, a, b| {
                        tools::reverse(&mut l[a..b], &mut r[a..b]);
                        Some((a, b))
                    });
                }
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).clicked() {
                    if let (Some((l, r)), Some(s)) = (self.undo.pop(), &mut self.sound) {
                        (s.0, s.1) = (l, r);
                        self.part = None;
                        self.changed = true;
                        self.said = Some("undone".into());
                    }
                }
                ui.separator();
                if ui.button("Save as a new take").clicked() {
                    self.save(song, false);
                }
                let ours = self.file.as_ref().is_some_and(|f| f.starts_with(song));
                let armed = self.armed.is_some_and(|w| w.elapsed().as_secs_f32() < 4.0);
                let label = if armed { "Sure? Save over it" } else { "Save over it" };
                let hover = if ours {
                    "replace the take with this (the nodes that play it hear the new one)"
                } else {
                    "only a take of the song can be saved over"
                };
                if ui.add_enabled(ours && self.changed, egui::Button::new(label)).on_hover_text(hover).clicked() {
                    if armed {
                        self.armed = None;
                        self.save(song, true);
                    } else {
                        self.armed = Some(std::time::Instant::now());
                    }
                }
            });
        }
        // (the panel keeps its size, empty or not)
        let rest = ui.available_size();
        if rest.y > 0.0 {
            ui.allocate_space(rest);
        }
        // A sound dropped here is the one edited.
        let zone = ui.interact(area, ui.scope_id().with("edit-drop"), egui::Sense::hover());
        if zone.dnd_hover_payload::<Dragged>().is_some() {
            ui.painter().rect_stroke(area.shrink(2.0), 0.0, egui::Stroke::new(2.0, t.fg), egui::StrokeKind::Inside);
        }
        if let Some(d) = zone.dnd_release_payload::<Dragged>() {
            self.open(&d.0);
        }
    }
}
