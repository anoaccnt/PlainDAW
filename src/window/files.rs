//! The Files page: the song as its files, for those who want it as code. At the side every file of
//! the song as a tree; a text file opens in the editor (line numbers, the languages' words in
//! colour, the mistakes marked on their lines), Ctrl+S saves it. A sound opens in the sound editor
//! (`editor.rs`), with recording and the computer's sounds at its side. What is changed and not
//! saved stays a draft (`drafts.rs`): going to another file, another song, or closing the window
//! asks nothing. A file changed outside is taken in when it was not edited here; when it was, the
//! person picks (and Ctrl+S asks first). The log and the command line are the page's bottom
//! (`log.rs`).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};

use super::drafts::Drafts;
use super::{theme, Ask, Dragged};
use crate::error::Diag;

/// How small and how large the code can be made.
const MIN_SIZE: f32 = 7.0;
const MAX_SIZE: f32 = 40.0;

/// A file open in the editor.
struct Open {
    path: PathBuf,
    /// As it is in the editor, and as it was on the disk when last read or saved (or when the
    /// edits of its draft began).
    text: String,
    disk: String,
    /// What is on the disk now, when it changed outside while this was edited.
    theirs: Option<Option<String>>,
}

#[derive(Default)]
pub struct FilesPage {
    folder: PathBuf,
    /// Every file and folder of the song: its path from the song's folder, whether a folder, how
    /// deep.
    tree: Vec<(String, PathBuf, bool, usize)>,
    scanned: Option<std::time::Instant>,
    /// The files with a draft (changes not saved), and those of them not on the disk.
    drafts: Drafts,
    drafted: BTreeSet<String>,
    missing: BTreeSet<String>,
    open: Option<Open>,
    /// When the open file was last typed in (its draft is kept a moment after).
    typed: Option<std::time::Instant>,
    /// A new file's path being typed (from the song's folder).
    naming: Option<String>,
    focus_naming: bool,
    /// The code's size (Ctrl+wheel, or a pinch, over it), and when it last changed (it is kept
    /// once it has stayed put a moment).
    size: f32,
    sized: Option<std::time::Instant>,
    /// Whether a sound is shown (in the sound editor) rather than the code editor, and which.
    pub sound: bool,
    pub showing: Option<PathBuf>,
    /// The sound editor's sound, when it has changes not saved (its path from the song's folder).
    pub editing: Option<String>,
    /// What it has to say (taken by the app into its bar), and the files saved here (for the log).
    pub said: Option<String>,
    pub saved: Vec<(PathBuf, String, String)>,
}

/// What can be opened in the editor: a file that is text.
fn read_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| "not text: it cannot be opened here".to_string())
}

impl FilesPage {
    pub fn new(folder: &Path) -> Self {
        let size = theme::setting("code_size").and_then(|v| v.parse::<f32>().ok()).filter(|s| (MIN_SIZE..=MAX_SIZE).contains(s));
        FilesPage {
            folder: folder.to_path_buf(),
            drafts: Drafts::for_song(folder),
            size: size.unwrap_or(theme::BODY),
            ..Default::default()
        }
    }

    /// Opens a file: its draft, if it has one (weighed against the disk at once), or the file.
    /// (The file open before is kept as a draft, when it has changes.)
    pub fn open(&mut self, path: &Path) {
        if self.open.as_ref().is_some_and(|o| o.path == path) {
            return;
        }
        self.keep_open();
        if let Some(d) = self.drafts.text(&self.rel(path)) {
            self.open = Some(Open { path: path.to_path_buf(), text: d.mine, disk: d.base, theirs: None });
            return;
        }
        match read_text(path) {
            Ok(text) => self.open = Some(Open { path: path.to_path_buf(), disk: text.clone(), text, theirs: None }),
            Err(e) => self.said = Some(format!("{} {e}", self.rel(path))),
        }
    }

    /// The open file's changes kept as a draft (its draft gone, when it has none).
    fn keep_open(&mut self) {
        self.typed = None;
        let Some(o) = &self.open else { return };
        let rel = self.rel(&o.path);
        if o.text == o.disk {
            self.drafts.drop_text(&rel);
        } else if let Err(e) = self.drafts.keep_text(&rel, &o.text, &o.disk) {
            self.said = Some(e);
        }
        self.scanned = None;
    }

    /// Before the song closes: the open file's changes kept.
    pub fn leave(&mut self) {
        self.keep_open();
    }

    /// A file's changes dropped: if it is open, it is the file again.
    pub fn drop_draft(&mut self, path: &Path) {
        self.drafts.drop_text(&self.rel(path));
        if self.open.as_ref().is_some_and(|o| o.path == path) {
            self.open = None;
            self.typed = None;
            if path.is_file() {
                self.open(path);
            }
        }
        self.scanned = None;
    }

    fn rel(&self, p: &Path) -> String {
        p.strip_prefix(&self.folder).unwrap_or(p).to_string_lossy().replace('\\', "/")
    }

    /// The song's files again (every second at most), and the open file against the disk.
    pub fn look(&mut self) {
        if self.typed.is_some_and(|t| t.elapsed().as_secs_f32() > 0.5) {
            self.keep_open();
        }
        if self.scanned.is_none_or(|t| t.elapsed().as_secs_f32() > 1.0) {
            self.scanned = Some(std::time::Instant::now());
            let mut tree = Vec::new();
            fn walk(dir: &Path, root: &Path, depth: usize, out: &mut Vec<(String, PathBuf, bool, usize)>) {
                let Ok(entries) = std::fs::read_dir(dir) else { return };
                let mut entries: Vec<_> = entries.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).collect();
                // (the files of a folder first, then its folders, each by name)
                entries.sort_by_key(|e| (e.path().is_dir(), e.file_name()));
                for e in entries {
                    let path = e.path();
                    let rel = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                    let folder = path.is_dir();
                    out.push((rel, path.clone(), folder, depth));
                    if folder && depth < 4 {
                        walk(&path, root, depth + 1, out);
                    }
                }
            }
            walk(&self.folder, &self.folder, 0, &mut tree);
            // Drafts of files not on the disk (a new sound, or a file gone): in the tree too.
            self.drafted = self.drafts.list();
            self.missing.clear();
            for rel in &self.drafted {
                if !tree.iter().any(|e| &e.0 == rel) {
                    self.missing.insert(rel.clone());
                    place(&mut tree, rel, &self.folder);
                }
            }
            self.tree = tree;
        }
        let Some(o) = &mut self.open else { return };
        let now = std::fs::read(&o.path).ok().and_then(|b| String::from_utf8(b).ok());
        if now.as_deref() == Some(o.disk.as_str()) {
            return;
        }
        if o.text == o.disk && now.is_some() {
            // (not edited here: what is on the disk now is what is shown)
            o.text = now.clone().unwrap();
            o.disk = o.text.clone();
            o.theirs = None;
        } else {
            o.theirs = Some(now);
        }
    }

    /// A file that was deleted (by the person, here): its draft gone too, and closed if open.
    pub fn forget(&mut self, path: &Path) {
        self.drafts.drop_text(&self.rel(path));
        if self.open.as_ref().is_some_and(|o| o.path == path) {
            self.open = None;
            self.typed = None;
        }
        self.scanned = None;
    }

    /// Ctrl+S: written, unless it changed outside since the edits began (then the person picks).
    fn save(&mut self) {
        let Some(o) = &self.open else { return };
        if let Some(theirs) = &o.theirs {
            let rel = self.rel(&o.path);
            self.said = Some(match theirs {
                Some(_) => format!("{rel} changed outside since your edits began: Keep mine (written over it) or Take theirs"),
                None => format!("{rel} is not there any more: Keep mine (written again)"),
            });
            return;
        }
        self.write();
    }

    fn write(&mut self) {
        self.typed = None;
        let Some(o) = &mut self.open else { return };
        let rel = o.path.strip_prefix(&self.folder).unwrap_or(&o.path).to_string_lossy().replace('\\', "/");
        let made = o.path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(()));
        match made.and_then(|_| std::fs::write(&o.path, &o.text)) {
            Ok(()) => {
                self.saved.push((o.path.clone(), o.disk.clone(), o.text.clone()));
                o.disk = o.text.clone();
                o.theirs = None;
                self.drafts.drop_text(&rel);
                self.scanned = None;
                self.said = Some(format!("saved {rel}"));
            }
            Err(e) => self.said = Some(format!("{rel} could not be saved: {e}")),
        }
    }

    /// The tree of the song's files, at the page's side.
    pub fn show_tree(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) {
        ui.horizontal(|ui| {
            ui.heading("Files");
            ui.menu_button("New", |ui| {
                super::theme::menu(ui);
                if ui.add(theme::item("Sound")).on_hover_text("in the sound editor: record, or drop sounds in").clicked() {
                    asks.push(Ask::SoundEditor { empty: true });
                    ui.close();
                }
                if ui.add(theme::item("File…")).on_hover_text("its path, as nodes/lead.node").clicked() {
                    self.naming = Some(String::new());
                    self.focus_naming = true;
                    ui.close();
                }
            });
        });
        ui.separator();
        if let Some(typed) = &mut self.naming {
            let r = ui.add(egui::TextEdit::singleline(typed).hint_text(theme::hint("nodes/lead.node")).desired_width(f32::INFINITY));
            // (the keys go to it once, when it opens; a click elsewhere takes them, and closes it
            // when nothing was typed)
            if std::mem::take(&mut self.focus_naming) {
                r.request_focus();
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) || (r.lost_focus() && !enter && typed.trim().is_empty()) {
                self.naming = None;
            } else if r.lost_focus() && enter {
                let typed = typed.trim().to_string();
                self.naming = None;
                let leaves = Path::new(&typed).is_absolute() || typed.split(['/', '\\']).any(|p| p == ".." || p.is_empty());
                let path = self.folder.join(&typed);
                if typed.is_empty() || leaves {
                    self.said = Some(format!("`{typed}` is not a path inside the song"));
                } else if crate::sounds::is_sound(&path) {
                    self.said = Some("a sound is made in the sound editor: New → Sound".into());
                } else if path.exists() {
                    self.said = Some(format!("{typed} is there already"));
                } else {
                    let made = path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).and_then(|_| std::fs::write(&path, ""));
                    match made {
                        Ok(()) => {
                            self.scanned = None;
                            self.open(&path);
                            self.said = Some(format!("made {typed}"));
                        }
                        Err(e) => self.said = Some(format!("{typed} could not be made: {e}")),
                    }
                }
            }
        }
        // (a file not saved: a draft, the one open with changes, the sound editor's with changes)
        let mut unsaved = self.drafted.clone();
        unsaved.extend(self.open.as_ref().filter(|o| o.text != o.disk).map(|o| self.rel(&o.path)));
        unsaved.extend(self.editing.clone());
        let open = if self.sound { self.showing.clone() } else { self.open.as_ref().map(|o| o.path.clone()) };
        let area = ui.max_rect();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for (rel, path, folder, depth) in self.tree.clone() {
                let name = rel.rsplit('/').next().unwrap_or(&rel).to_string();
                ui.horizontal(|ui| {
                    ui.add_space(depth as f32 * 14.0);
                    if folder {
                        ui.label(theme::quiet(format!("{name}/")));
                        return;
                    }
                    let (draft, missing) = (unsaved.contains(&rel), self.missing.contains(&rel));
                    let label = format!("{}{name}{}", if draft { "* " } else { "" }, if missing { " (not saved)" } else { "" });
                    let r = ui.add(egui::Button::selectable(open.as_ref() == Some(&path), label).truncate());
                    // (a sound can be dragged: onto the sound editor, a row)
                    let wav = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"));
                    let r = if wav { r.interact(egui::Sense::click_and_drag()) } else { r };
                    if wav && r.drag_started() {
                        egui::DragAndDrop::set_payload(ui.ctx(), Dragged(path.clone()));
                    }
                    if r.clicked() {
                        if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
                            asks.push(Ask::Edit(path.clone()));
                        } else {
                            self.sound = false;
                            self.open(&path);
                        }
                    }
                    r.context_menu(|ui| {
                        super::theme::menu(ui);
                        if draft && ui.add(theme::item("Drop changes…")).clicked() {
                            asks.push(Ask::DropDraft(path.clone()));
                            ui.close();
                        }
                        if !missing && ui.add(theme::item("Delete…")).clicked() {
                            asks.push(Ask::DeleteSound(path.clone()));
                            ui.close();
                        }
                    });
                });
            }
        });
        // A sound from the computer dropped on the files: copied into the song's sounds.
        let zone = ui.interact(area, ui.scope_id().with("files-drop"), egui::Sense::hover());
        if let Some(d) = zone.dnd_hover_payload::<Dragged>() {
            if !d.0.starts_with(&self.folder) {
                let t = theme::palette(ui);
                ui.painter().rect_stroke(area.shrink(2.0), t.round, egui::Stroke::new(2.0, t.pick), egui::StrokeKind::Inside);
            }
        }
        if let Some(d) = zone.dnd_release_payload::<Dragged>() {
            if !d.0.starts_with(&self.folder) {
                asks.push(Ask::CopyIn(d.0.clone()));
            }
        }
    }

    /// The editor, with the open file's mistakes on their lines.
    pub fn show_editor(&mut self, ui: &mut egui::Ui, mistakes: &[Diag]) {
        let t = theme::palette(ui);
        let Some(o) = &mut self.open else {
            ui.add_space(8.0);
            ui.label(theme::quiet("pick a file at the side"));
            return;
        };
        let rel = o.path.strip_prefix(&self.folder).unwrap_or(&o.path).to_string_lossy().replace('\\', "/");
        let changed = o.text != o.disk;
        let (mut save, mut close, mut keep_mine, mut typed) = (false, false, false, false);
        ui.horizontal(|ui| {
            ui.heading(&rel);
            if changed {
                ui.label(theme::quiet("not saved"));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = ui.button("Close").on_hover_text("its changes stay, not saved, to come back to").clicked();
                // (only with changes: what cannot be used is not shown)
                save = changed && ui.button("Save").on_hover_text("Ctrl+S: the window plays it at once").clicked();
            });
        });
        if let Some(theirs) = o.theirs.clone() {
            let mut take = false;
            ui.horizontal(|ui| {
                ui.colored_label(
                    t.bad,
                    if theirs.is_some() { "it changed outside since your edits began:" } else { "it is not there any more:" },
                );
                keep_mine =
                    ui.button("Keep mine").on_hover_text(if theirs.is_some() { "written over theirs" } else { "written again" }).clicked();
                take = theirs.is_some() && ui.button("Take theirs").on_hover_text("your changes dropped").clicked();
            });
            if keep_mine {
                o.theirs = None;
            }
            if take {
                o.text = theirs.clone().unwrap();
                o.disk = o.text.clone();
                o.theirs = None;
                self.drafts.drop_text(&rel);
            }
        }
        // Its mistakes: under the name, and marked on their lines.
        let own: Vec<&Diag> = mistakes.iter().filter(|d| d.file == rel).collect();
        for d in own.iter().take(3) {
            ui.colored_label(t.bad, format!("{}:{}: {}", d.line, d.col, d.message));
        }
        let bad_lines: Vec<usize> = own.iter().map(|d| d.line).collect();
        // Ctrl+wheel (or a pinch) over the code: larger or smaller, as in a code editor.
        if ui.rect_contains_pointer(ui.available_rect_before_wrap()) {
            let zoom = ui.input(|i| i.zoom_delta());
            if zoom != 1.0 {
                // (about a point a notch, as a code editor does; a pinch, smoothly)
                self.size = (self.size + 5.5 * zoom.ln()).clamp(MIN_SIZE, MAX_SIZE);
                self.sized = Some(std::time::Instant::now());
            }
        }
        if self.sized.is_some_and(|t| t.elapsed().as_secs_f32() > 0.5) {
            self.sized = None;
            let _ = theme::set_setting("code_size", &format!("{:.1}", self.size));
        }
        let font = theme::mono(self.size);
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap: f32| -> Arc<egui::Galley> {
            let job = colour(text.as_str(), &font, &theme::palette(ui), &rel);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        egui::ScrollArea::both().id_salt("file").auto_shrink([false, false]).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let lines = o.text.lines().count().max(1);
                let gutter = 10.0 + 0.62 * font.size * (lines.to_string().len() as f32 + 1.0);
                let (gutter_rect, _) = ui.allocate_exact_size(egui::vec2(gutter, 0.0), egui::Sense::hover());
                let out = egui::TextEdit::multiline(&mut o.text)
                    .code_editor()
                    .frame(egui::Frame::NONE)
                    .desired_width(f32::INFINITY)
                    .desired_rows(30)
                    .layouter(&mut layouter)
                    .show(ui);
                typed = out.response.changed();
                // The line numbers, each by its line; a line with a mistake marked.
                let painter = ui.painter();
                let mut line = 1;
                let mut start = true;
                for row in &out.galley.rows {
                    if start {
                        let y = out.galley_pos.y + row.pos.y;
                        let bad = bad_lines.contains(&line);
                        let text = if bad { format!("{line}!") } else { line.to_string() };
                        painter.text(
                            egui::pos2(gutter_rect.left() + gutter - 6.0, y),
                            egui::Align2::RIGHT_TOP,
                            text,
                            font.clone(),
                            if bad { t.bad } else { t.faint },
                        );
                        line += 1;
                    }
                    start = row.ends_with_newline;
                }
            });
        });
        if typed {
            self.typed = Some(std::time::Instant::now());
        }
        if keep_mine {
            self.write();
        } else if save || (ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S))) {
            self.save();
        }
        if close {
            self.keep_open();
            self.open = None;
        }
    }
}

/// A file not on the disk (one with a draft only) put in the tree: in its folder (made, if the
/// folder is not there either), after what is in it.
fn place(tree: &mut Vec<(String, PathBuf, bool, usize)>, rel: &str, root: &Path) {
    let parts: Vec<&str> = rel.split('/').collect();
    let mut at = tree.len();
    let mut here = String::new();
    for (depth, part) in parts.iter().enumerate() {
        here = if here.is_empty() { part.to_string() } else { format!("{here}/{part}") };
        let folder = depth + 1 < parts.len();
        match tree.iter().position(|e| e.0 == here) {
            Some(i) if folder => {
                let inside = format!("{here}/");
                at = i + 1 + tree[i + 1..].iter().take_while(|e| e.0.starts_with(&inside)).count();
            }
            Some(_) => return,
            None => {
                tree.insert(at, (here.clone(), root.join(&here), folder, depth));
                at += 1;
            }
        }
    }
}

/// A file's text in colour: the words of its language, numbers, text in quotes, comments.
pub(crate) fn colour(text: &str, font: &egui::FontId, t: &theme::Palette, file: &str) -> LayoutJob {
    const NODE: &[&str] = &[
        "in",
        "out",
        "knob",
        "expression",
        "voices",
        "sound",
        "side",
        "legato",
        "fn",
        "object",
        "use",
        "voice",
        "process",
        "var",
        "let",
        "if",
        "else",
        "for",
        "while",
        "break",
        "continue",
        "end",
        "delay",
        "filter",
        "env",
        "notes",
        "audio",
    ];
    const PATTERN: &[&str] = &[
        "note",
        "play",
        "set",
        "ramp",
        "bend",
        "feed",
        "tempo",
        "as",
        "len",
        "vel",
        "transpose",
        "from",
        "over",
        "beat",
        "beats",
        "linear",
        "exp",
        "smooth",
        "clock",
        "length",
        "->",
    ];
    const GRAPH: &[&str] = &["->", "is", "out"];
    let words: &[&str] = if file.ends_with(".pat") {
        PATTERN
    } else if file == "graph" {
        GRAPH
    } else if file.ends_with(".node") || file.ends_with(".lib") {
        NODE
    } else {
        &[]
    };
    let mut job = LayoutJob::default();
    let mut add = |s: &str, color: egui::Color32| job.append(s, 0.0, TextFormat { font_id: font.clone(), color, ..Default::default() });
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        let end_of = |k: usize| chars.get(k).map(|c| c.0).unwrap_or(text.len());
        if c == '#' {
            let mut k = i;
            while k < chars.len() && chars[k].1 != '\n' {
                k += 1;
            }
            add(&text[at..end_of(k)], t.comment);
            i = k;
        } else if c == '"' {
            let mut k = i + 1;
            while k < chars.len() && chars[k].1 != '"' && chars[k].1 != '\n' {
                k += 1;
            }
            let k = (k + 1).min(chars.len());
            add(&text[at..end_of(k)], t.quoted);
            i = k;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|n| n.1.is_ascii_digit())) {
            let mut k = i;
            while k < chars.len() && (chars[k].1.is_ascii_alphanumeric() || chars[k].1 == '.') {
                k += 1;
            }
            add(&text[at..end_of(k)], t.number);
            i = k;
        } else if c.is_alphabetic() || c == '_' {
            let mut k = i;
            while k < chars.len() && (chars[k].1.is_alphanumeric() || chars[k].1 == '_' || chars[k].1 == '#') {
                k += 1;
            }
            let w = &text[at..end_of(k)];
            add(w, if words.contains(&w) { t.word } else { t.fg });
            i = k;
        } else if c == '-' && chars.get(i + 1).is_some_and(|n| n.1 == '>') {
            add("->", if words.contains(&"->") { t.word } else { t.fg });
            i += 2;
        } else {
            add(&text[at..end_of(i + 1)], t.fg);
            i += 1;
        }
    }
    job.wrap.max_width = f32::INFINITY;
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_coloured_by_what_it_is() {
        let t = theme::SOFT_DARK;
        let font = theme::mono(theme::BODY);
        let job = colour("knob cutoff 40 .. 8000 = 900 hz # the cutoff\nsound v \"sounds/v.wav\"\n", &font, &t, "nodes/x.node");
        let part = |s: &str| {
            job.sections
                .iter()
                .find(|x| job.text[x.byte_range.start.0..x.byte_range.end.0].contains(s))
                .map(|x| x.format.color)
                .unwrap_or_else(|| panic!("{s}"))
        };
        assert_eq!(part("knob"), t.word);
        assert_eq!(part("cutoff"), t.fg);
        assert_eq!(part("8000"), t.number);
        assert_eq!(part("# the cutoff"), t.comment);
        assert_eq!(part("\"sounds/v.wav\""), t.quoted);
        assert_eq!(job.text, "knob cutoff 40 .. 8000 = 900 hz # the cutoff\nsound v \"sounds/v.wav\"\n");
        // A note name is a word, not a number and a word; `C#3` stays whole.
        let job = colour("0 bass note C#3 vel 0.8\n", &font, &t, "score/a.pat");
        assert!(job.sections.iter().any(|x| job.text[x.byte_range.start.0..x.byte_range.end.0].contains("C#3")));
    }
}
