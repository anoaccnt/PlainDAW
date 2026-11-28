//! The sounds at hand: every WAV file in the project's folder. Click one to hear it.

use std::path::{Path, PathBuf};

use super::{Ask, Cx, View};

#[derive(Default)]
pub struct Sounds {
    folder: PathBuf,
    files: Vec<(String, PathBuf, f64)>,
    signature: u64,
    playing: Option<PathBuf>,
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
        ui.heading("Sounds");
        ui.label("WAV files in the project: click to hear one");
        ui.separator();
        if self.files.is_empty() {
            ui.label("(none yet: takes go in the project's folder, as takes/NAME.wav)");
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (rel, path, seconds) in &self.files {
                let picked = self.playing.as_ref() == Some(path);
                let r = ui.selectable_label(picked, format!("{rel}  ({seconds:.2} s)"));
                if r.clicked() {
                    self.playing = Some(path.clone());
                    cx.asks.push(Ask::Preview(path.clone()));
                }
            }
        });
    }
}
