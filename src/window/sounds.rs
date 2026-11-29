//! The song's sounds: every WAV file in its folder. Click one to hear it; drag one to the Sounds
//! page's editing; drop a sound from the computer's (the Sounds page's browser) on it to copy it
//! into the song. Right-click one (or Delete, the pointer over the list) to hear, edit or delete it.

use std::path::{Path, PathBuf};

use super::{theme, Ask, Cx, Dragged, Page, View};

#[derive(Default)]
pub struct Sounds {
    folder: PathBuf,
    files: Vec<(String, PathBuf, f64)>,
    signature: u64,
    playing: Option<PathBuf>,
    /// Shown on the Sounds page (else on the song's, with a way there).
    pub on_sounds_page: bool,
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
            if !self.on_sounds_page && ui.small_button("More…").on_hover_text("the Sounds page: find, record and edit sounds").clicked() {
                cx.asks.push(Ask::Page(Page::Sounds));
            }
        });
        ui.separator();
        if self.files.is_empty() {
            ui.weak("none yet")
                .on_hover_text("the song's sounds are its WAV files (takes/NAME.wav): copy, record or edit one on the Sounds page");
        }
        let hint = if self.on_sounds_page {
            "click: hear · drag: to Editing · right-click: more · drop a sound here to copy it in"
        } else {
            "click: hear · right-click: more"
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // (a name too long for the panel is cut short, not wrapped)
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for (rel, path, seconds) in &self.files {
                let picked = self.playing.as_ref() == Some(path);
                let r = ui
                    .add(egui::Button::selectable(picked, format!("{rel}  {seconds:.2} s")).truncate())
                    .interact(egui::Sense::click_and_drag())
                    .on_hover_text(hint);
                if r.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), Dragged(path.clone()));
                }
                if r.clicked() {
                    self.playing = Some(path.clone());
                    cx.asks.push(Ask::Preview(path.clone()));
                }
                r.context_menu(|ui| {
                    if ui.add(theme::item("Hear")).clicked() {
                        cx.asks.push(Ask::Preview(path.clone()));
                    }
                    if ui.add(theme::item("Edit")).on_hover_text("in Editing, on the Sounds page").clicked() {
                        cx.asks.push(Ask::Edit(path.clone()));
                    }
                    if ui.add(theme::item("Delete…")).clicked() {
                        cx.asks.push(Ask::DeleteSound(path.clone()));
                    }
                });
            }
        });
        // Delete, the pointer over the list: the take last clicked (once the person is sure).
        let typing = ui.ctx().egui_wants_keyboard_input();
        if !typing && ui.rect_contains_pointer(area) && ui.input(|i| i.key_pressed(egui::Key::Delete)) {
            if let Some(p) = self.playing.clone().filter(|p| p.is_file()) {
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
                cx.asks.push(Ask::AddSound(d.0.clone()));
            }
        }
    }
}
