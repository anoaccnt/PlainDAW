//! The Sounds page's editing: a sound dragged in (one of the song's, or one from the computer),
//! or one just recorded, is drawn; dragging across it chooses a part, and the part is kept, taken out, faded in or out,
//! made louder or quieter, normalized or reversed (the whole sound when no part is chosen). The
//! edits stay here, with undo, until saved: as a new take, or over the old one (only a take of the
//! song, never a file elsewhere on the computer). The same edits are `opendaw tool …`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{theme, Ask, Dragged};
use crate::sounds::Sound;
use crate::tools;

/// One column of the drawing: each side's lowest and highest sample there.
type Column = [(f32, f32); 2];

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
    /// When "Close" was clicked once with something not saved (a second click closes).
    closing: Option<std::time::Instant>,
    /// The name a sound with no file yet (one just recorded) is saved under.
    new_name: Option<String>,
    /// Which version of the sound this is (each edit is a new one), and what is drawn of it: for
    /// each column, each side's lowest and highest sample.
    version: u64,
    drawn: Option<(u64, usize, Vec<Column>)>,
    pub said: Option<String>,
}

/// Whether a click armed less than four seconds ago is still waiting for its second.
fn waiting(armed: Option<std::time::Instant>) -> bool {
    armed.is_some_and(|w| w.elapsed().as_secs_f32() < 4.0)
}

impl Editor {
    pub fn open(&mut self, path: &Path) {
        match crate::sounds::decode(path) {
            Ok(s) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                self.said = Some(format!("editing {name}{}", self.dropping()));
                self.start(Some(path.to_path_buf()), s, false);
            }
            Err(e) => self.said = Some(format!("{} {e}", path.display())),
        }
    }

    /// A sound just recorded: here first, not saved until Save as a new take.
    pub fn take_recording(&mut self, sound: Sound) {
        let seconds = sound.0.len() as f64 / sound.2.max(1) as f64;
        self.said = Some(format!("recorded {seconds:.2} s: it is in Editing; Save as a new take keeps it{}", self.dropping()));
        self.start(None, sound, true);
        self.new_name = Some("recording".into());
    }

    /// A take deleted: if it is the one here, it stays here, as a sound not saved.
    pub fn forget(&mut self, path: &Path) {
        if self.file.as_deref() == Some(path) {
            self.new_name = path.file_stem().map(|s| s.to_string_lossy().to_string());
            self.file = None;
            self.changed = true;
        }
    }

    /// What is said when what was here is replaced before it was saved.
    fn dropping(&self) -> &'static str {
        if self.sound.is_some() && self.changed {
            " (what was in Editing, not saved, is gone)"
        } else {
            ""
        }
    }

    fn start(&mut self, file: Option<PathBuf>, sound: Sound, changed: bool) {
        self.version += 1;
        self.file = file;
        self.sound = Some(sound);
        self.undo.clear();
        self.part = None;
        self.changed = changed;
        self.new_name = None;
        self.armed = None;
        self.closing = None;
    }

    fn close(&mut self) {
        *self = Editor { said: Some("Editing is empty".into()), ..Editor::default() };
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
        self.version += 1;
        self.changed = true;
        self.said = Some(what.to_string());
    }

    /// The edits, on the part chosen (or all of it): in the Edit menu, and on a right-click.
    fn edit_menu(&mut self, ui: &mut egui::Ui) {
        let part = self.part.is_some_and(|(a, b)| b > a);
        let done = |ui: &mut egui::Ui, r: egui::Response| {
            let clicked = r.clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        let r = ui.add_enabled(part, theme::item("Keep the part")).on_hover_text("cut the rest away");
        if done(ui, r) {
            self.edit("kept the part", |l, r, rate, a, b| {
                (*l, *r) = tools::keep(l, r, rate, a, b);
                None
            });
        }
        let r = ui.add_enabled(part, theme::item("Delete the part"));
        if done(ui, r) {
            self.edit("took the part out", |l, r, rate, a, b| {
                (*l, *r) = tools::take_out(l, r, rate, a, b);
                None
            });
        }
        ui.separator();
        let r = ui.add(theme::item("Fade in"));
        if done(ui, r) {
            self.edit("faded in", |l, r, _, a, b| {
                tools::fade(l, r, a, b, true);
                Some((a, b))
            });
        }
        let r = ui.add(theme::item("Fade out"));
        if done(ui, r) {
            self.edit("faded out", |l, r, _, a, b| {
                tools::fade(l, r, a, b, false);
                Some((a, b))
            });
        }
        let r = ui.add(theme::item("Louder, +3 dB"));
        if done(ui, r) {
            self.edit("3 dB louder", |l, r, _, a, b| {
                tools::gain(l, r, a, b, 3.0);
                Some((a, b))
            });
        }
        let r = ui.add(theme::item("Quieter, -3 dB"));
        if done(ui, r) {
            self.edit("3 dB quieter", |l, r, _, a, b| {
                tools::gain(l, r, a, b, -3.0);
                Some((a, b))
            });
        }
        let r = ui.add(theme::item("Normalize")).on_hover_text("its loudest sample to -1 dB");
        if done(ui, r) {
            self.edit("normalized to -1 dB", |l, r, _, a, b| {
                tools::normalize(&mut l[a..b], &mut r[a..b], -1.0);
                Some((a, b))
            });
        }
        let r = ui.add(theme::item("Reverse"));
        if done(ui, r) {
            self.edit("reversed", |l, r, _, a, b| {
                tools::reverse(&mut l[a..b], &mut r[a..b]);
                Some((a, b))
            });
        }
    }

    fn undo_last(&mut self) {
        if let (Some((l, r)), Some(s)) = (self.undo.pop(), &mut self.sound) {
            (s.0, s.1) = (l, r);
            self.version += 1;
            self.part = None;
            self.changed = true;
            self.said = Some("undone".into());
        }
    }

    /// Saving: as a new take, or over the old one (a take of the song; a second click to be sure).
    fn save_menu(&mut self, ui: &mut egui::Ui, song: &Path) {
        if ui.add(theme::item("As a new take")).clicked() {
            self.save(song, false);
            ui.close();
        }
        let ours = self.file.as_ref().filter(|f| f.starts_with(song)).map(|f| f.strip_prefix(song).unwrap_or(f).display().to_string());
        let armed = waiting(self.armed);
        let label = match (&ours, armed) {
            (Some(f), false) => format!("Over {f}"),
            (Some(f), true) => format!("Sure? Over {f}"),
            (None, _) => "Over the old one".into(),
        };
        let hover = if ours.is_some() { "the nodes that play it hear the new one" } else { "only a take of the song can be saved over" };
        if ui.add_enabled(ours.is_some() && self.changed, theme::item(label)).on_hover_text(hover).clicked() {
            if armed {
                self.armed = None;
                self.save(song, true);
                ui.close();
            } else {
                self.armed = Some(std::time::Instant::now());
            }
        }
    }

    fn save(&mut self, song: &Path, over: bool) {
        let Some((l, r, rate)) = &self.sound else { return };
        let to = match (&self.file, over, &self.new_name) {
            (Some(file), true, _) => file.clone(),
            (None, true, _) => return,
            // (one recorded, or a take deleted while here: under its own name)
            (None, false, Some(name)) => crate::sounds::free_take(song, name),
            (file, false, _) => {
                let stem = file.as_ref().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-').trim_end_matches("-edit").to_string();
                crate::sounds::free_take(song, &format!("{}-edit", if stem.is_empty() { "sound" } else { &stem }))
            }
        };
        let done = std::fs::create_dir_all(song.join("takes"))
            .map_err(|e| e.to_string())
            .and_then(|_| crate::sounds::write(&to, l.clone(), r.clone(), *rate));
        let rel = to.strip_prefix(song).unwrap_or(&to).to_string_lossy().replace('\\', "/");
        self.said = Some(match done {
            Ok(()) => {
                self.file = Some(to.clone());
                self.new_name = None;
                self.changed = false;
                format!("saved {rel}")
            }
            Err(e) => e,
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, song: &Path, asks: &mut Vec<Ask>) {
        let area = ui.max_rect();
        let t = theme::palette(ui);
        let name = match (&self.file, &self.new_name) {
            (Some(f), _) => {
                Some(format!("{}{}", f.strip_prefix(song).unwrap_or(f).display(), if self.changed { " (edited, not saved)" } else { "" }))
            }
            (None, Some(n)) => Some(format!("{n} (not saved yet)")),
            (None, None) => None,
        };
        ui.horizontal(|ui| {
            ui.heading("Editing");
            match &name {
                Some(n) => ui.label(n.as_str()),
                None => ui.weak("drop a sound here").on_hover_text("from the song's sounds or the computer's; or record one"),
            };
        });
        if let Some((l, _, rate)) = &self.sound {
            let (n, rate) = (l.len().max(1), *rate);
            let seconds = |k: usize| k as f64 / rate as f64;
            ui.horizontal(|ui| {
                let (a, b) = self.range();
                if ui.button("Hear").on_hover_text("the part chosen, or all of it").clicked() {
                    if let Some((l, r, _)) = &self.sound {
                        asks.push(Ask::Hear(Arc::new((l[a..b].to_vec(), r[a..b].to_vec(), rate))));
                    }
                }
                ui.menu_button("Edit", |ui| self.edit_menu(ui)).response.on_hover_text("also a right-click on the sound");
                if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo")).clicked() {
                    self.undo_last();
                }
                ui.menu_button("Save", |ui| self.save_menu(ui, song));
                let closing = waiting(self.closing);
                if ui
                    .button(if closing { "Sure? Drop it" } else { "Close" })
                    .on_hover_text("empty Editing (the files stay as they are)")
                    .clicked()
                {
                    if !self.changed || closing {
                        self.close();
                    } else {
                        self.closing = Some(std::time::Instant::now());
                    }
                }
                ui.weak(match self.part {
                    Some((a, b)) if b > a => format!("{:.3} - {:.3} s ({:.3} s)", seconds(a), seconds(b), seconds(b - a)),
                    _ => format!("{:.3} s", seconds(n)),
                })
                .on_hover_text("drag across the sound to choose a part; a click lets it go");
            });
            // The sound: the left side above, the right below; the part chosen inverted.
            // (all the room there is, to the pixel: egui sizes a bottom panel by what is drawn in it,
            // so a sound drawn a little shorter than its room would make the panel shrink, a little
            // each time it is drawn)
            let height = ui.available_height().max(60.0);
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
            painter.rect_filled(rect, t.round, t.boxes);
            painter.rect_stroke(rect, t.round, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            let x_of = |k: usize| rect.left() + rect.width() * k as f32 / n as f32;
            let chosen = self.part.filter(|(a, b)| b > a);
            if let Some((a, b)) = chosen {
                painter.rect_filled(egui::Rect::from_x_y_ranges(x_of(a)..=x_of(b), rect.y_range()), 0.0, t.pick);
            }
            let columns = rect.width().max(1.0) as usize;
            // (worked out again only when the sound or the width changes)
            if !self.drawn.as_ref().is_some_and(|d| d.0 == self.version && d.1 == columns) {
                let (l, r, _) = self.sound.as_ref().unwrap();
                let span = |c: usize| (c * n / columns, ((c + 1) * n / columns).max(c * n / columns + 1).min(l.len()));
                let ends = |x: &[f32]| x.iter().fold((0f32, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                let cols = (0..columns)
                    .map(|c| {
                        let (s0, s1) = span(c);
                        if s0 >= s1 {
                            [(0.0, 0.0); 2]
                        } else {
                            [ends(&l[s0..s1]), ends(&r[s0..s1])]
                        }
                    })
                    .collect();
                self.drawn = Some((self.version, columns, cols));
            }
            let cols = &self.drawn.as_ref().unwrap().2;
            for side in 0..2 {
                let half = rect.height() / 2.0;
                let mid = rect.top() + half * (side as f32 + 0.5);
                for (c, col) in cols.iter().enumerate() {
                    let s0 = c * n / columns;
                    let (lo, hi) = col[side];
                    let x = rect.left() + c as f32 + 0.5;
                    let ink = if chosen.is_some_and(|(a, b)| s0 >= a && s0 < b) { t.on_pick } else { t.content };
                    let y = |v: f32| mid - v.clamp(-1.0, 1.0) * half * 0.45;
                    painter.line_segment([egui::pos2(x, y(hi)), egui::pos2(x, y(lo) + 0.5)], egui::Stroke::new(1.0, ink));
                }
            }
            resp.context_menu(|ui| self.edit_menu(ui));
        }
        // (the panel keeps its size, empty or not)
        let rest = ui.available_size();
        if rest.y > 0.0 {
            ui.allocate_space(rest);
        }
        // A sound dropped here is the one edited.
        let zone = ui.interact(area, ui.scope_id().with("edit-drop"), egui::Sense::hover());
        if zone.dnd_hover_payload::<Dragged>().is_some() {
            ui.painter().rect_stroke(area.shrink(2.0), t.round, egui::Stroke::new(2.0, t.pick), egui::StrokeKind::Inside);
        }
        if let Some(d) = zone.dnd_release_payload::<Dragged>() {
            self.open(&d.0);
        }
    }
}
