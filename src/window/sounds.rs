//! The song's sounds, at the side of the Song page: every WAV file in its folder. Click one to play
//! it (again, to stop it); right-click one (or Delete, the pointer over the list) to play, edit (in
//! the sound editor, on the Files page) or delete it.

use std::path::{Path, PathBuf};

use super::{theme, Ask, Cx, Dragged, View};

#[derive(Default)]
pub struct Sounds {
    folder: PathBuf,
    files: Vec<(String, PathBuf, f64)>,
    signature: u64,
    /// The sound last clicked.
    picked: Option<PathBuf>,
}

impl Sounds {
    pub fn new(folder: &Path) -> Self {
        Sounds { folder: folder.to_path_buf(), signature: u64::MAX, ..Default::default() }
    }

    fn rescan(&mut self) {
        let signature = crate::player::signature(&self.folder);
        if signature == self.signature {
            return;
        }
        self.signature = signature;
        let mut files = Vec::new();
        fn walk(dir: &Path, root: &Path, depth: usize, out: &mut Vec<(String, PathBuf, f64)>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for e in entries.flatten() {
                let path = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                // (not hidden files, nor the renders the program writes into the folder)
                if name.starts_with('.') || name == "target" || name == "render.wav" {
                    continue;
                }
                if path.is_dir() && depth < 4 {
                    walk(&path, root, depth + 1, out);
                } else if path.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
                    let seconds = hound::WavReader::open(&path).map(|r| r.duration() as f64 / r.spec().sample_rate as f64).unwrap_or(0.0);
                    let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().to_string();
                    out.push((rel, path, seconds));
                }
            }
        }
        walk(&self.folder, &self.folder, 0, &mut files);
        files.sort_by(|a, b| a.0.cmp(&b.0));
        self.files = files;
    }
}

impl View for Sounds {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        self.rescan();
        let area = ui.max_rect();
        ui.horizontal(|ui| {
            ui.heading("Sounds");
            if ui.small_button("Sound editor").on_hover_text("find, record and edit sounds: on the Files page").clicked() {
                cx.asks.push(Ask::SoundEditor { empty: false });
            }
        });
        ui.separator();
        if self.files.is_empty() {
            ui.label(theme::quiet("none yet"))
                .on_hover_text("the song's sounds are its WAV files (sounds/NAME.wav): copy, record or edit one on the Files page");
        }
        let hint = "click: play (again: stop) · right-click: more";
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // (a name too long for the panel is cut short, not wrapped)
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for (rel, path, seconds) in &self.files {
                let picked = self.picked.as_ref() == Some(path);
                let playing = cx.heard == Some(path.as_path());
                // (a second press stops it)
                let play = if playing { Ask::Stop } else { Ask::Preview(path.clone()) };
                let r = ui
                    .add(egui::Button::selectable(picked, format!("{rel}  {seconds:.2} s")).truncate())
                    .interact(egui::Sense::click_and_drag())
                    .on_hover_text(hint);
                if r.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), Dragged(path.clone()));
                }
                if r.clicked() {
                    self.picked = Some(path.clone());
                    cx.asks.push(play.clone());
                }
                r.context_menu(|ui| {
                    super::theme::menu(ui);
                    if ui.add(theme::item(if playing { "Stop" } else { "Play" })).clicked() {
                        cx.asks.push(play.clone());
                    }
                    if ui.add(theme::item("Edit")).on_hover_text("in the sound editor, on the Files page").clicked() {
                        cx.asks.push(Ask::Edit(path.clone()));
                    }
                    if ui.add(theme::item("Delete…")).clicked() {
                        cx.asks.push(Ask::DeleteSound(path.clone()));
                    }
                });
            }
        });
        // Delete, the pointer over the list: the sound last clicked (once the person is sure).
        let typing = ui.ctx().egui_wants_keyboard_input();
        if !typing && ui.rect_contains_pointer(area) && super::keys::pressed(ui, super::keys::Act::Delete) {
            if let Some(p) = self.picked.clone().filter(|p| p.is_file()) {
                cx.asks.push(Ask::DeleteSound(p));
            }
        }
        // A sound from elsewhere dropped here is copied into the song.
        let zone = ui.interact(area, ui.scope_id().with("drop"), egui::Sense::hover());
        if let Some(d) = zone.dnd_hover_payload::<Dragged>() {
            if !d.0.starts_with(&self.folder) {
                let t = theme::palette(ui);
                ui.painter().rect_stroke(area.shrink(2.0), t.round, egui::Stroke::new(2.0, t.pick), egui::StrokeKind::Inside);
            }
        }
        if let Some(d) = zone.dnd_release_payload::<Dragged>() {
            if !d.0.starts_with(&self.folder) {
                cx.asks.push(Ask::CopyIn(d.0.clone()));
            }
        }
    }
}
