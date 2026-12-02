//! The song's log, at the bottom of the Files page: what the AI runs through the linked file and
//! what it answered; every file of the song that changed, from anywhere (and its lines); the
//! mistakes as they come and go. Kept while the window is open, written nowhere. Under it a command
//! line with the linked file's commands, for the person.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use super::theme;
use crate::error::Diag;

/// Who or what a line of the log is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// The AI, through the linked file.
    Ai,
    /// The person, at the command line or saving a file.
    You,
    /// A file of the song that changed.
    Files,
    /// The mistakes in the files.
    Mistakes,
}

pub struct Entry {
    pub who: Who,
    pub line: String,
    /// More, shown when the line is clicked: what a command printed, the lines that changed.
    pub more: String,
    pub open: bool,
}

/// The files a log follows, by what is in them: their text, or (a sound) its length.
#[derive(Default)]
struct Seen {
    texts: HashMap<PathBuf, String>,
    others: HashMap<PathBuf, u64>,
}

fn is_text(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n == "graph")
        || p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x, "node" | "lib" | "pat" | "txt" | "md"))
}

fn look(folder: &Path) -> Seen {
    let mut seen = Seen::default();
    fn walk(dir: &Path, depth: usize, seen: &mut Seen) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                if depth < 4 {
                    walk(&path, depth + 1, seen);
                }
            } else if is_text(&path) {
                if let Ok(t) = std::fs::read_to_string(&path) {
                    seen.texts.insert(path, t);
                }
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")) && path.file_name().is_some_and(|n| n != "render.wav")
            {
                seen.others.insert(path.clone(), e.metadata().map(|m| m.len()).unwrap_or(0));
            }
        }
    }
    walk(folder, 0, &mut seen);
    seen
}

/// How two versions of a file differ: the lines taken out (`- `) and put in (`+ `), and how many.
pub fn difference(old: &str, new: &str) -> (usize, String) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let front = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let back = a[front..].iter().rev().zip(b[front..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[front..a.len() - back], &b[front..b.len() - back]);
    // The rest by their longest common run of lines (small enough here: what an edit touches).
    let mut out = Vec::new();
    if a.len() * b.len() <= 250_000 {
        let mut l = vec![vec![0u32; b.len() + 1]; a.len() + 1];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                l[i][j] = if a[i] == b[j] { l[i + 1][j + 1] + 1 } else { l[i + 1][j].max(l[i][j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() || j < b.len() {
            if i < a.len() && j < b.len() && a[i] == b[j] {
                i += 1;
                j += 1;
            } else if i < a.len() && (j == b.len() || l[i + 1][j] >= l[i][j + 1]) {
                out.push(format!("{:>4} - {}", front + i + 1, a[i]));
                i += 1;
            } else {
                out.push(format!("{:>4} + {}", front + j + 1, b[j]));
                j += 1;
            }
        }
    } else {
        out.extend(a.iter().enumerate().map(|(k, x)| format!("{:>4} - {x}", front + k + 1)));
        out.extend(b.iter().enumerate().map(|(k, x)| format!("{:>4} + {x}", front + k + 1)));
    }
    (out.len(), out.join("\n"))
}

pub struct Log {
    folder: PathBuf,
    entries: VecDeque<Entry>,
    seen: Seen,
    mistakes: Vec<String>,
    typed: String,
    running: Option<(String, Receiver<String>)>,
}

impl Log {
    pub fn new(folder: &Path) -> Self {
        Log {
            folder: folder.to_path_buf(),
            entries: VecDeque::new(),
            seen: look(folder),
            mistakes: Vec::new(),
            typed: String::new(),
            running: None,
        }
    }

    pub fn add(&mut self, who: Who, line: impl Into<String>, more: impl Into<String>) {
        self.entries.push_back(Entry { who, line: line.into(), more: more.into(), open: false });
        while self.entries.len() > 500 {
            self.entries.pop_front();
        }
    }

    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.folder).unwrap_or(p).to_string_lossy().replace('\\', "/")
    }

    /// The files again: each one that changed since the last look, with its lines.
    pub fn changes(&mut self) {
        let now = look(&self.folder);
        let mut said = Vec::new();
        for (p, text) in &now.texts {
            match self.seen.texts.get(p) {
                Some(old) if old == text => {}
                Some(old) => {
                    let (n, more) = difference(old, text);
                    said.push((format!("{} changed: {n} line{}", self.rel(p), if n == 1 { "" } else { "s" }), more));
                }
                None => said.push((format!("{} is new: {} lines", self.rel(p), text.lines().count()), text.clone())),
            }
        }
        for p in self.seen.texts.keys().chain(self.seen.others.keys()) {
            if !now.texts.contains_key(p) && !now.others.contains_key(p) {
                said.push((format!("{} was deleted", self.rel(p)), String::new()));
            }
        }
        for (p, len) in &now.others {
            match self.seen.others.get(p) {
                Some(old) if old == len => {}
                Some(_) => said.push((format!("{} changed", self.rel(p)), String::new())),
                None => said.push((format!("{} is new", self.rel(p)), String::new())),
            }
        }
        said.sort();
        for (line, more) in said {
            self.add(Who::Files, line, more);
        }
        self.seen = now;
    }

    /// A file the person saved in the editor: said as theirs (not as a change from outside).
    pub fn saved(&mut self, path: &Path, old: &str, new: &str) {
        let (n, more) = difference(old, new);
        self.add(Who::You, format!("saved {}: {n} line{}", self.rel(path), if n == 1 { "" } else { "s" }), more);
        self.seen.texts.insert(path.to_path_buf(), new.to_string());
    }

    /// An edit the person made in a view: said as the AI would read it, with the lines of each
    /// file it changed (a file made or deleted, whole).
    pub fn edited(&mut self, said: &str, files: &[(PathBuf, Option<&str>, Option<&str>)]) {
        let mut more = Vec::new();
        for (path, old, new) in files {
            let (_, lines) = difference(old.unwrap_or(""), new.unwrap_or(""));
            more.push(format!("{}\n{lines}", self.rel(path)));
            match new {
                Some(t) => {
                    self.seen.texts.insert(path.clone(), t.to_string());
                }
                None => {
                    self.seen.texts.remove(path);
                }
            }
        }
        self.add(Who::You, said, more.join("\n"));
    }

    /// The mistakes, when they are not what they were.
    pub fn mistakes(&mut self, now: &[Diag]) {
        let list: Vec<String> = now.iter().map(|d| d.to_string()).collect();
        if list == self.mistakes {
            return;
        }
        if list.is_empty() {
            self.add(Who::Mistakes, "no mistakes now", "");
        } else {
            let n = list.len();
            self.add(Who::Mistakes, format!("{n} mistake{}: {}", if n == 1 { "" } else { "s" }, list[0]), list.join("\n"));
        }
        self.mistakes = list;
    }

    /// The person's command, when it has finished.
    fn take_ran(&mut self) {
        let Some((line, done)) = &self.running else { return };
        let Ok(said) = done.try_recv() else { return };
        let line = line.clone();
        self.running = None;
        self.add(Who::You, format!("$ {line}"), said);
        if let Some(e) = self.entries.back_mut() {
            e.open = true;
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.take_ran();
        let t = theme::palette(ui);
        // The panel's room, claimed whole and at once, then shared out by hand: the title at the
        // top, the command line at the bottom, the log between. (egui sizes a bottom panel by what
        // is drawn in it; drawn so, nothing can make it grow or shrink.)
        let full = ui.available_rect_before_wrap();
        ui.allocate_rect(full, egui::Sense::hover());
        let line = 26.0;
        let top = egui::Rect::from_min_size(full.min, egui::vec2(full.width(), line));
        let bottom = egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - line), full.max);
        let middle = egui::Rect::from_min_max(
            egui::pos2(full.left(), top.bottom() + 2.0),
            egui::pos2(full.right(), (bottom.top() - 4.0).max(top.bottom() + 2.0)),
        );
        let across = egui::Layout::left_to_right(egui::Align::Center);
        let mut ui_top = ui.new_child(egui::UiBuilder::new().max_rect(top).layout(across));
        ui_top.heading("Log");
        if ui_top.small_button("Clear").clicked() {
            self.entries.clear();
        }
        let mut ui_list = ui.new_child(egui::UiBuilder::new().max_rect(middle).layout(egui::Layout::top_down(egui::Align::Min)));
        egui::ScrollArea::vertical().id_salt("log").auto_shrink([false, false]).stick_to_bottom(true).show(&mut ui_list, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            if self.entries.is_empty() {
                ui.label(theme::quiet("nothing yet"))
                    .on_hover_text("what the AI runs through the linked file, the files that change, the mistakes");
            }
            for e in self.entries.iter_mut() {
                let who = match e.who {
                    Who::Ai => "ai  ",
                    Who::You => "you ",
                    Who::Files => "file",
                    Who::Mistakes => "!   ",
                };
                let color = match e.who {
                    Who::Mistakes if e.line != "no mistakes now" => t.bad,
                    Who::Ai => t.word,
                    _ => t.fg,
                };
                let text = egui::RichText::new(format!("{who} {}", e.line)).color(color).monospace();
                // (plain text, a frame only under the pointer: open or not, the lines below say)
                let r = ui.add(egui::Button::selectable(false, text).truncate());
                if !e.more.is_empty() {
                    let r = r.on_hover_text(if e.open { "click: less" } else { "click: more" });
                    if r.clicked() {
                        e.open = !e.open;
                    }
                }
                if e.open && !e.more.is_empty() {
                    let shown: String = e.more.lines().take(80).collect::<Vec<_>>().join("\n");
                    // (in from the edge as the entry's own text is, inside its frame)
                    let inset = egui::Margin { left: ui.spacing().button_padding.x as i8, ..Default::default() };
                    egui::Frame::NONE.inner_margin(inset).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(shown).monospace().color(t.faint)).wrap_mode(egui::TextWrapMode::Extend),
                        );
                    });
                }
            }
        });
        let mut ui_line = ui.new_child(egui::UiBuilder::new().max_rect(bottom).layout(across));
        let ui = &mut ui_line;
        ui.monospace("$");
        let busy = self.running.is_some();
        // (while one runs, the next can be typed: Enter waits for it)
        let r = ui.add(egui::TextEdit::singleline(&mut self.typed).desired_width(f32::INFINITY).hint_text(theme::hint(if busy {
            "running…"
        } else {
            "ls, cat FILE, plaindaw check ."
        })));
        if !busy && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.typed.trim().is_empty() {
            let line = std::mem::take(&mut self.typed).trim().to_string();
            let (tell, done) = channel();
            let (program, song, job) = (crate::platform::program(), self.folder.clone(), line.clone());
            std::thread::spawn(move || {
                let _ = tell.send(crate::link::run(&program, &song, &crate::link::Asked { line: job, text: None }));
            });
            self.running = Some((line, done));
            r.request_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_said_by_its_lines() {
        let (n, more) = difference("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
        assert_eq!(n, 3, "{more}");
        assert_eq!(more, "   2 - b\n   2 + B\n   5 + e");
        assert_eq!(difference("same\n", "same\n").0, 0);
    }
}
