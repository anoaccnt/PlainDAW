//! The page the window opens on when no song is given (a double-click): your songs, a new one,
//! a song somewhere else, and how to work with an AI.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::theme;
use crate::platform;

/// A folder is a song when it has a song's files.
pub fn is_song(dir: &Path) -> bool {
    dir.join("graph").is_file() || dir.join("score").is_dir() || dir.join("nodes").is_dir()
}

fn folders(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        // (not hidden ones, nor the program's own drafts)
        .filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.') && e.path() != platform::drafts_folder())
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
    /// Whether the other folders are shown (to open a song from elsewhere).
    elsewhere: bool,
    /// The song still open behind this page (Songs pressed in it): marked in the list.
    pub open: Option<PathBuf>,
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
        // (other folders: browsed from the person's own)
        let here = platform::home_folder();
        StartPage {
            songs_dir: platform::songs_folder(),
            songs: Vec::new(),
            scanned: None,
            typed: here.display().to_string(),
            browse: here,
            said: String::new(),
            elsewhere: false,
            theme: Default::default(),
            theme_picked: None,
            open: None,
        }
    }

    /// What is used now and then: a song from elsewhere, the songs' folder, the reference, the theme.
    fn menu(&mut self, ui: &mut egui::Ui) {
        super::theme::menu(ui);
        use super::theme::item;
        if ui
            .add(item(if self.elsewhere { "Hide the other folders" } else { "Open from elsewhere…" }))
            .on_hover_text("a song in another folder, or a new one there")
            .clicked()
        {
            self.elsewhere = !self.elsewhere;
            ui.close();
        }
        if self.songs_dir.is_dir() && ui.add(item("Show the songs' folder")).clicked() {
            if let Err(e) = platform::show_folder(&self.songs_dir) {
                self.said = e;
            }
            ui.close();
        }
        let how = "The reference says how the files are written, and where the program and your songs are: paste it to your \
                   AI, then ask it for a song. An AI that runs commands works in the song's folder itself; one in a chat writes \
                   the files for you to save there; one with only a folder of its own (in a container) gets a terminal in the \
                   song's folder through one file (inside a song: Menu, AI).";
        if ui.add(item("Copy the reference")).on_hover_text(how).clicked() {
            ui.ctx().copy_text(crate::reference::for_ai(None));
            self.said = "the reference is copied: paste it to your AI".into();
            ui.close();
        }
        ui.separator();
        ui.menu_button("Theme", |ui| {
            super::theme::menu(ui);
            for c in super::theme::Choice::ALL {
                if ui.selectable_label(c == self.theme, c.said()).clicked() {
                    self.theme_picked = Some(c);
                    ui.close();
                }
            }
        });
    }

    /// Another folder: a song there opened, or a new one started there.
    fn browser(&mut self, ui: &mut egui::Ui, open: &mut Option<PathBuf>) {
        ui.horizontal(|ui| {
            if ui.button("Up").clicked() {
                if let Some(parent) = self.browse.parent() {
                    self.browse = parent.to_path_buf();
                    self.typed = self.browse.display().to_string();
                }
            }
            let r = theme::path_field(ui, egui::Id::unique("elsewhere path"), &mut self.typed);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && Path::new(&self.typed).is_dir() {
                self.browse = PathBuf::from(&self.typed);
            }
        });
        if is_song(&self.browse) {
            if ui.button("Open this song").clicked() {
                *open = Some(self.browse.clone());
            }
        } else if ui.button("New song here").on_hover_text("in a new folder inside this one").clicked() {
            let folder = new_song_name(&self.browse);
            match crate::starter::write(&folder) {
                Ok(()) => *open = Some(folder),
                Err(e) => self.said = e,
            }
        }
        egui::ScrollArea::vertical().id_salt("browse").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for (name, path) in folders(&self.browse) {
                let song = is_song(&path);
                let text = if song { format!("> {name}") } else { format!("{name}/") };
                let r = ui.selectable_label(false, text);
                if r.clicked() {
                    if song {
                        *open = Some(path);
                    } else {
                        self.typed = path.display().to_string();
                        self.browse = path;
                    }
                }
            }
        });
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
                    ui.add_space(32.0);
                    ui.heading(egui::RichText::new("PlainDAW").size(30.0)).on_hover_text(
                        "A song is a folder of plain files: instruments that make sound (nodes) and commands that say what \
                         happens when (patterns). You write them, or your AI does, and the window plays every change.",
                    );
                    ui.label(theme::quiet("A minimal, AI-friendly DAW."));
                    ui.add_space(24.0);
                });
                // The rest in a narrow column down the middle, its text to the left.
                let column = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                    let room = ui.available_rect_before_wrap();
                    let w = room.width().min(460.0);
                    let rect = egui::Rect::from_min_size(egui::pos2(room.center().x - w / 2.0, room.top()), egui::vec2(w, 1e6));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)), |ui| add(ui));
                };
                column(ui, &mut |ui| {
                    ui.horizontal(|ui| {
                        ui.heading("Songs").on_hover_text(format!(
                            "in {}, next to the program: nothing is written anywhere else",
                            self.songs_dir.display()
                        ));
                        if ui.button("New song").on_hover_text("a short starter song, to change or to start again from").clicked() {
                            let folder = new_song_name(&self.songs_dir);
                            match crate::starter::write(&folder) {
                                Ok(()) => open = Some(folder),
                                Err(e) => self.said = e,
                            }
                        }
                        ui.menu_button("Menu", |ui| self.menu(ui));
                    });
                    ui.add_space(6.0);
                    if self.songs.is_empty() {
                        ui.label(theme::quiet("no songs yet"));
                    }
                    ui.scope(|ui| {
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        for (name, path) in &self.songs {
                            let open_now = self.open.as_deref() == Some(path.as_path());
                            let r = ui.selectable_label(open_now, egui::RichText::new(format!("> {name}")).size(16.0));
                            if r.on_hover_text(if open_now { "open: back to it as it was left" } else { "open it" }).clicked() {
                                open = Some(path.clone());
                            }
                        }
                    });
                    if self.elsewhere {
                        ui.add_space(18.0);
                        self.browser(ui, &mut open);
                    }
                    if !self.said.is_empty() {
                        ui.add_space(12.0);
                        ui.label(theme::quiet(self.said.as_str()));
                    }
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
        let dir = std::env::temp_dir().join(format!("plaindaw-start-{}", std::process::id()));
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
