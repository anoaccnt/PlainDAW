//! The browser of the computer's sound files and PlainDAW files (`.node`, `.pat`, `.lib`: from
//! other songs), at the side of the Files page, as svGUI's. Folders that hold none are hidden
//! (found out in the background); a path can be typed; folders and
//! files can be made favourites (kept next to the program: an AI sees them, and nothing else of the
//! computer). A click plays a sound (again, stops it); a double-click, the button, or dragging it onto the song's
//! files copies it into the song (a sound into `sounds/`, a PlainDAW file into its own folder, only
//! the file); a sound dragged onto the sound editor is a row. It only reads: the one thing it
//! writes is the copy, in the song.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use super::{theme, Ask, Dragged};
use crate::sounds::{self, Entry, Favourites};

/// What the background finds out about a folder's entries.
enum Found {
    /// Whether a folder holds a sound or a PlainDAW file somewhere below it.
    Holds(PathBuf, bool),
    /// How long a sound file lasts.
    Lasts(PathBuf, f64),
}

pub struct Browser {
    /// The folder shown.
    at: PathBuf,
    typed: String,
    favourites: Favourites,
    only_favourites: bool,
    entries: Vec<Entry>,
    trouble: Option<String>,
    picked: Option<PathBuf>,
    holds: HashMap<PathBuf, bool>,
    lasts: HashMap<PathBuf, f64>,
    /// The background's answers about the folder shown (a new folder drops the old channel, and
    /// with it the old search).
    found: Option<Receiver<Found>>,
    said: Option<String>,
    /// The sound file playing on its own (told by the app each frame).
    pub heard: Option<PathBuf>,
}

/// Where browsing starts when there are no favourites: the person's own folder.
fn home() -> PathBuf {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

impl Browser {
    pub fn new() -> Self {
        Self::with(Favourites::here())
    }

    pub fn with(favourites: Favourites) -> Self {
        let only = !favourites.paths.is_empty();
        let mut b = Browser {
            at: PathBuf::new(),
            typed: String::new(),
            favourites,
            only_favourites: only,
            entries: Vec::new(),
            trouble: None,
            picked: None,
            holds: HashMap::new(),
            lasts: HashMap::new(),
            found: None,
            said: None,
            heard: None,
        };
        b.go(&home());
        b.only_favourites = only;
        b
    }

    /// Shows a folder (leaving the favourites).
    pub fn go(&mut self, dir: &Path) {
        self.only_favourites = false;
        self.at = dir.to_path_buf();
        self.typed = dir.display().to_string();
        self.trouble = None;
        match sounds::list(dir) {
            Ok(e) => self.entries = e,
            Err(e) => {
                self.entries.clear();
                self.trouble = Some(e);
            }
        }
        self.search(self.entries.iter().map(|e| (e.path.clone(), e.folder)).collect());
    }

    /// In the background: which folders hold sounds, and how long the sounds last.
    fn search(&mut self, items: Vec<(PathBuf, bool)>) {
        let (tell, found) = channel();
        self.found = Some(found);
        let known: Vec<PathBuf> = self.holds.keys().chain(self.lasts.keys()).cloned().collect();
        std::thread::spawn(move || {
            for (path, folder) in items {
                if known.contains(&path) {
                    continue;
                }
                let answer = if folder {
                    Found::Holds(path.clone(), sounds::holds_files(&path, &mut 2000))
                } else {
                    match sounds::seconds(&path) {
                        Some(s) => Found::Lasts(path.clone(), s),
                        None => continue,
                    }
                };
                if tell.send(answer).is_err() {
                    return; // (another folder is shown: this one is of no more use)
                }
            }
        });
    }

    fn take_found(&mut self) {
        let Some(found) = &self.found else { return };
        while let Ok(f) = found.try_recv() {
            match f {
                Found::Holds(p, h) => {
                    self.holds.insert(p, h);
                }
                Found::Lasts(p, s) => {
                    self.lasts.insert(p, s);
                }
            }
        }
    }

    fn star(&mut self, ui: &mut egui::Ui, path: &Path) {
        let on = self.favourites.contains(path);
        let r = ui.add(egui::Button::new(if on { "[*]" } else { "[ ]" }).frame(false)).on_hover_text(if on {
            "a favourite: click to take it out"
        } else {
            "make it a favourite (an AI sees the favourites)"
        });
        if r.clicked() {
            if let Err(e) = self.favourites.set(path, !on) {
                self.said = Some(e);
            }
        }
    }

    /// One row: a star, then a folder to go into, or a file to copy or drag (a sound, also to hear).
    /// (`whole`: its whole path said on hover, for a name shown without it)
    fn row(&mut self, ui: &mut egui::Ui, entry: &Entry, whole: bool, asks: &mut Vec<Ask>) {
        ui.horizontal(|ui| {
            self.star(ui, &entry.path);
            let name = entry.name.clone();
            let path = entry.path.display().to_string();
            if entry.folder {
                let r = ui.add(egui::Button::selectable(false, format!("{name}/")).truncate());
                let r = if whole { r.on_hover_text(&path) } else { r };
                if r.clicked() {
                    self.go(&entry.path);
                }
                return;
            }
            let lasts = self.lasts.get(&entry.path).map(|s| format!("   {s:.2} s")).unwrap_or_default();
            let picked = self.picked.as_deref() == Some(entry.path.as_path());
            let sound = sounds::is_sound(&entry.path);
            let r = ui
                .add(egui::Button::selectable(picked, format!("{name}{lasts}")).truncate())
                .interact(egui::Sense::click_and_drag())
                .on_hover_text({
                    let hint = if sound {
                        "click: play (again: stop) · double-click, or drag onto the song's files: copy into the song"
                    } else {
                        "double-click, or drag onto the song's files: copy into the song (only this file)"
                    };
                    if whole {
                        format!("{path}\n{hint}")
                    } else {
                        hint.to_string()
                    }
                });
            if r.drag_started() {
                egui::DragAndDrop::set_payload(ui.ctx(), Dragged(entry.path.clone()));
            }
            if r.double_clicked() {
                asks.push(Ask::CopyIn(entry.path.clone()));
            } else if r.clicked() {
                self.picked = Some(entry.path.clone());
                if sound {
                    // (a second press stops it)
                    let playing = self.heard.as_deref() == Some(entry.path.as_path());
                    asks.push(if playing { Ask::Stop } else { Ask::Preview(entry.path.clone()) });
                }
            }
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        self.take_found();
        ui.heading("This computer");
        ui.horizontal(|ui| {
            if ui.selectable_label(self.only_favourites, "Favourites").on_hover_text("the favourite folders and files").clicked() {
                self.only_favourites = !self.only_favourites;
            }
            if ui.button("Up").on_hover_text("the folder this one is in").clicked() {
                if let Some(up) = self.at.parent().map(Path::to_path_buf) {
                    self.go(&up);
                }
            }
            let at = self.at.clone();
            if !self.only_favourites {
                self.star(ui, &at);
            }
            let r =
                ui.add(egui::TextEdit::singleline(&mut self.typed).desired_width(f32::INFINITY).hint_text(theme::hint("a folder's path")));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                let typed = PathBuf::from(self.typed.trim());
                if typed.is_dir() {
                    self.go(&typed);
                } else if typed.is_file() {
                    if let Some(dir) = typed.parent() {
                        self.go(dir);
                        self.picked = Some(typed);
                    }
                } else {
                    self.said = Some(format!("{} is not a folder here", typed.display()));
                }
            }
        });
        if let Some(said) = &self.said {
            ui.label(said.as_str());
        }
        ui.separator();
        let bottom = 30.0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(ui.available_height() - bottom).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            if self.only_favourites {
                if self.favourites.paths.is_empty() {
                    ui.label(theme::quiet("no favourites yet"))
                        .on_hover_text("[ ] next to a folder or a sound makes it one; Up, or a path, to browse");
                }
                // (each by its name; names alike, by as much of the path as tells them apart)
                let names = short_names(&self.favourites.paths);
                let favourites: Vec<Entry> =
                    self.favourites.paths.iter().zip(names).map(|(p, name)| Entry { name, path: p.clone(), folder: p.is_dir() }).collect();
                for e in &favourites {
                    self.row(ui, e, true, asks);
                }
                return;
            }
            if let Some(t) = &self.trouble {
                ui.label(t.as_str());
            }
            let entries = self.entries.clone();
            let mut shown = 0;
            for e in &entries {
                // (a folder known to hold no sound is left out; one not known yet is shown)
                if e.folder && self.holds.get(&e.path) == Some(&false) {
                    continue;
                }
                shown += 1;
                self.row(ui, e, false, asks);
            }
            if shown == 0 && self.trouble.is_none() {
                ui.label(theme::quiet("nothing to copy here"));
            }
        });
        ui.horizontal(|ui| {
            // (only when a file is picked: what cannot be used is not shown)
            let Some(picked) = self.picked.clone().filter(|p| p.is_file()) else { return };
            let label = format!("Copy {} into the song", picked.file_name().unwrap_or_default().to_string_lossy());
            if ui
                .button(label)
                .on_hover_text("a sound (WAV, AIFF, FLAC, MP3, OGG: as WAV) into sounds/; a .node, .pat or .lib into its folder")
                .clicked()
            {
                asks.push(Ask::CopyIn(picked));
            }
        });
    }
}

/// Each path by its shortest ending (its name, then the folders it is in, one by one) that no
/// other path of the list ends with; the whole path when nothing shorter does.
fn short_names(paths: &[PathBuf]) -> Vec<String> {
    let parts: Vec<Vec<String>> =
        paths.iter().map(|p| p.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect()).collect();
    let ends_alike = |a: &[String], b: &[String], n: usize| a.len() >= n && b.len() >= n && a[a.len() - n..] == b[b.len() - n..];
    paths
        .iter()
        .zip(&parts)
        .enumerate()
        .map(|(i, (path, mine))| {
            let mut n = 1;
            while n < mine.len() && parts.iter().enumerate().any(|(j, other)| j != i && ends_alike(mine, other, n)) {
                n += 1;
            }
            if n >= mine.len() {
                path.display().to_string()
            } else {
                mine[mine.len() - n..].join("/")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_alike_are_told_apart_by_their_folders() {
        let p = |s: &str| PathBuf::from(s);
        let names =
            short_names(&[p("/m/songs/a/nodes/bass.node"), p("/m/songs/b/nodes/bass.node"), p("/m/samples/drums"), p("/m/kick.wav")]);
        assert_eq!(names, ["a/nodes/bass.node", "b/nodes/bass.node", "drums", "kick.wav"]);
        // The same path twice: nothing tells them apart, so the whole path.
        assert_eq!(short_names(&[p("/x/y.wav"), p("/x/y.wav")]), ["/x/y.wav", "/x/y.wav"]);
    }
}
