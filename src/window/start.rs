//! The page the window opens on when no song is given (a double-click): your songs, a new one,
//! a song somewhere else, and how to work with an AI.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::platform;

/// A folder is a song when it has a song's files.
pub fn is_song(dir: &Path) -> bool {
    dir.join("graph").is_file() || dir.join("score").is_dir() || dir.join("nodes").is_dir()
}

fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| (e.file_name().to_string_lossy().to_string(), e.path()))
        .collect();
    out.sort_by_key(|f| f.0.to_lowercase());
    out
}

/// The first free name for a new song in `dir`: song-1, song-2, …
pub fn new_song_name(dir: &Path) -> PathBuf {
    (1..).map(|n| dir.join(format!("song-{n}"))).find(|p| !p.exists()).unwrap()
}

pub struct StartPage {
    songs_dir: PathBuf,
    songs: Vec<(String, PathBuf)>,
    scanned: Option<Instant>,
    browse: PathBuf,
    typed: String,
    said: String,
    /// The theme shown, and one picked here (taken by the app).
    pub theme: super::theme::Choice,
    pub theme_picked: Option<super::theme::Choice>,
}

impl Default for StartPage {
    fn default() -> Self {
        Self::new()
    }
}

impl StartPage {
    pub fn new() -> Self {
        let here = platform::program_folder();
        StartPage {
            songs_dir: platform::songs_folder(),
            songs: Vec::new(),
            scanned: None,
            typed: here.display().to_string(),
            browse: here,
            said: String::new(),
            theme: Default::default(),
            theme_picked: None,
        }
    }

    /// The page; the folder of the song to open, when one is picked (a new one is made first).
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        if self.scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.scanned = Some(Instant::now());
            self.songs = folders(&self.songs_dir).into_iter().filter(|(_, p)| is_song(p)).collect();
        }
        let mut open = None;
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.set_max_width(680.0);
                    ui.add_space(24.0);
                    ui.heading(egui::RichText::new("openDAW").size(30.0));
                    ui.label("A minimal, AI-friendly DAW.");
                    ui.add_space(6.0);
                    ui.label(
                        "A song is a folder of plain files: instruments that make sound (nodes) and commands that say \
                         what happens when (patterns). You write them, or your AI does, and the window plays every change.",
                    );
                    ui.add_space(18.0);
                });
                // The rest in a column down the middle, its text to the left.
                let column = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                    let room = ui.available_rect_before_wrap();
                    let w = room.width().min(680.0);
                    let rect = egui::Rect::from_min_size(egui::pos2(room.center().x - w / 2.0, room.top()), egui::vec2(w, 1e6));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), |ui| add(ui));
                };
                column(ui, &mut |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Your songs");
                        if ui.button("New song").on_hover_text("a short starter song, to change or to start again from").clicked() {
                            let folder = new_song_name(&self.songs_dir);
                            match crate::starter::write(&folder) {
                                Ok(()) => open = Some(folder),
                                Err(e) => self.said = e,
                            }
                        }
                        if self.songs_dir.is_dir() && ui.button("Show the folder").clicked() {
                            if let Err(e) = platform::show_folder(&self.songs_dir) {
                                self.said = e;
                            }
                        }
                    });
                    ui.label(format!("in {}, next to the program (nothing is written anywhere else)", self.songs_dir.display()));
                    ui.add_space(4.0);
                    if self.songs.is_empty() {
                        ui.label("No songs yet: start one with New song.");
                    }
                    for (name, path) in &self.songs {
                        if ui.selectable_label(false, egui::RichText::new(format!("> {name}")).size(16.0)).clicked() {
                            open = Some(path.clone());
                        }
                    }
                    ui.add_space(18.0);
                    ui.heading("Somewhere else");
                    ui.horizontal(|ui| {
                        if ui.button("Up").clicked() {
                            if let Some(parent) = self.browse.parent() {
                                self.browse = parent.to_path_buf();
                                self.typed = self.browse.display().to_string();
                            }
                        }
                        let r = ui.add(egui::TextEdit::singleline(&mut self.typed).desired_width(440.0));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && Path::new(&self.typed).is_dir() {
                            self.browse = PathBuf::from(&self.typed);
                        }
                    });
                    if is_song(&self.browse) {
                        if ui.button("Open this song").clicked() {
                            open = Some(self.browse.clone());
                        }
                    } else if ui.button("Start a new song in a folder here").clicked() {
                        let folder = new_song_name(&self.browse);
                        match crate::starter::write(&folder) {
                            Ok(()) => open = Some(folder),
                            Err(e) => self.said = e,
                        }
                    }
                    egui::ScrollArea::vertical().id_salt("browse").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                        for (name, path) in folders(&self.browse) {
                            let song = is_song(&path);
                            let text = if song { format!("{name}   (a song: open)") } else { format!("{name}/") };
                            if ui.selectable_label(false, text).clicked() {
                                if song {
                                    open = Some(path);
                                } else {
                                    self.typed = path.display().to_string();
                                    self.browse = path;
                                }
                            }
                        }
                    });
                    ui.add_space(18.0);
                    ui.heading("With an AI");
                    ui.label(
                        "Give your AI the reference: how the files are written, and where the program and your songs are. \
                         Then ask it for a song, or a sound. An AI that can run commands (Claude Code and the like) works in \
                         the song's folder itself; one in a chat writes the files for you to save there. One that has only a \
                         folder of its own (in a container, say) gets a terminal in the song's folder through one file: \
                         \"Link a file…\" inside the song. The window plays every change, and \
                         says what is wrong if something is.",
                    );
                    if ui.button("Copy the reference").on_hover_text("inside a song, the reference names that song too").clicked() {
                        ui.ctx().copy_text(crate::reference::for_ai(None));
                        self.said = "The reference is copied: paste it to your AI.".into();
                    }
                    if !self.said.is_empty() {
                        ui.add_space(8.0);
                        ui.label(&self.said);
                    }
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        ui.label("Theme");
                        if let Some(c) = super::theme::picker(ui, self.theme) {
                            self.theme_picked = Some(c);
                        }
                    });
                });
            });
        });
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_songs_get_free_names_and_are_songs() {
        let dir = std::env::temp_dir().join(format!("opendaw-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("song-1")).unwrap();
        assert_eq!(new_song_name(&dir), dir.join("song-2"));
        let folder = new_song_name(&dir);
        crate::starter::write(&folder).unwrap();
        assert!(is_song(&folder) && !is_song(&dir.join("song-1")));
        assert!(crate::starter::write(&folder).is_err()); // (not over a song)
        let _ = std::fs::remove_dir_all(&dir);
    }
}
