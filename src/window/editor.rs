//! The sound editor, on the Files page when a sound is opened: rows of sound, added together. The
//! sound opened is the first row; a recording, or a sound dropped on it (from the computer or the
//! song's files), is another, where it is dropped. A row's sound is moved by the bar along its top;
//! dragging across it chooses a part of that row, and the part (or the whole row) is kept, taken
//! out, made silent (what follows staying where it is: to keep the good part of each of several
//! sounds), faded, made louder or quieter, normalized, reversed. A row can be muted or soloed to
//! hear it, or taken away. Play plays the rows added (a second press stops them), a line across
//! them where the sound is; Save writes them added (the rows not muted)
//! as one sound, a new one or over the one opened (a sound of the song only), and then it is one row.
//! The same edits are `plaindaw tool …`, and the adding is `plaindaw tool mix`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::drafts::{stamp, Drafts, RowDraft, SoundDraft, Stamp};
use super::{theme, Ask, Dragged};
use crate::sounds::Sound;
use crate::tools;

/// An edit of a row, on its samples from `a` to `b`.
type RowEdit = fn(&mut Row, usize, usize);

/// One column of a drawing: each side's lowest and highest sample there.
type Column = [(f32, f32); 2];

/// A row: a sound, from where it starts (in samples, from the start of them all).
#[derive(Clone)]
struct Row {
    name: String,
    left: Vec<f32>,
    right: Vec<f32>,
    at: usize,
    mute: bool,
    solo: bool,
    /// Each change a new version; what is drawn of it, for which version, width and length.
    version: u64,
    drawn: Option<(u64, usize, usize, usize, Vec<Column>)>,
}

impl Row {
    fn new(name: &str, left: Vec<f32>, right: Vec<f32>, at: usize) -> Self {
        Row { name: name.to_string(), left, right, at, mute: false, solo: false, version: 0, drawn: None }
    }

    fn end(&self) -> usize {
        self.at + self.left.len()
    }
}

/// What a drag on the rows is doing.
#[derive(Clone, Copy)]
enum Drag {
    /// Choosing a part of a row, from a sample (of them all).
    Choosing(usize, usize),
    /// Moving a row: where it started, and the pointer's sample when the drag began.
    Moving(usize, usize, usize),
}

/// What is kept of the rows in a draft (which, where, muted, soloed), under the sound's path.
type Signature = (Option<String>, Vec<(u64, usize, bool, bool)>);

#[derive(Default)]
pub struct Editor {
    /// The song, and the drafts of its sounds: what is changed here and not saved yet.
    song: PathBuf,
    drafts: Drafts,
    /// The file opened (the first row's), or the name a sound not yet a file is saved under.
    file: Option<PathBuf>,
    new_name: Option<String>,
    rate: u32,
    rows: Vec<Row>,
    undo: Vec<Vec<Row>>,
    /// The row worked on, and the part chosen in it (samples of them all, from, to).
    current: usize,
    part: Option<(usize, usize)>,
    drag: Option<Drag>,
    changed: bool,
    /// The file as it was when the edits began, and whether it changed outside since (or is gone).
    base: Option<Stamp>,
    outside: Option<bool>,
    looked: Option<std::time::Instant>,
    /// What the rows were last frame and since when, and what the draft holds.
    signature: Signature,
    since: Option<std::time::Instant>,
    kept: Signature,
    /// When "Save over" was clicked once (a second click saves).
    armed: Option<std::time::Instant>,
    versions: u64,
    /// Where what Play plays starts (a sample of them all), and how far it is, playing (told by
    /// the app each frame: none when nothing of the editor's plays).
    played_from: Option<usize>,
    pub heard: Option<f64>,
    pub said: Option<String>,
}

/// Whether a click armed less than four seconds ago is still waiting for its second.
fn waiting(armed: Option<std::time::Instant>) -> bool {
    armed.is_some_and(|w| w.elapsed().as_secs_f32() < 4.0)
}

fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().to_string()
}

impl Editor {
    /// The sound editor of a song. (Each version of a row is a number never used before, even
    /// after the program starts again: a draft's rows are written once for each.)
    pub fn for_song(song: &Path) -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros() as u64).unwrap_or(1);
        Editor { song: song.to_path_buf(), drafts: Drafts::for_song(song), versions: now, ..Editor::default() }
    }

    /// Empty, the song and its drafts kept.
    fn emptied(&self) -> Editor {
        Editor { song: self.song.clone(), drafts: self.drafts.clone(), versions: self.versions, ..Editor::default() }
    }

    fn fresh(&mut self) -> u64 {
        self.versions += 1;
        self.versions
    }

    fn rel(&self, path: &Path) -> Option<String> {
        path.strip_prefix(&self.song).ok().map(|r| r.to_string_lossy().replace('\\', "/"))
    }

    /// What it holds, as a path in the song (a new sound's: where it will be saved).
    pub fn shown(&self) -> Option<PathBuf> {
        self.key().map(|k| self.song.join(k))
    }

    /// The path its draft is kept under: the file's, or the one a new sound will have.
    fn key(&self) -> Option<String> {
        match (&self.file, &self.new_name) {
            (Some(f), _) => self.rel(f),
            (None, Some(n)) => Some(format!("sounds/{n}.wav")),
            (None, None) => None,
        }
    }

    /// The path of what it holds, when it has changes not saved.
    pub fn unsaved(&self) -> Option<String> {
        self.key().filter(|_| self.changed)
    }

    fn signature(&self) -> Signature {
        (self.key(), self.rows.iter().map(|r| (r.version, r.at, r.mute, r.solo)).collect())
    }

    /// Its changes kept as a draft (none left when there are no rows).
    fn keep_draft(&mut self) {
        let Some(key) = self.key() else { return };
        if self.rows.is_empty() {
            self.drafts.drop_sound(&key);
        } else {
            let rows = self
                .rows
                .iter()
                .map(|r| RowDraft {
                    version: r.version,
                    at: r.at,
                    mute: r.mute,
                    solo: r.solo,
                    name: r.name.clone(),
                    left: r.left.clone(),
                    right: r.right.clone(),
                })
                .collect();
            self.drafts.keep_sound(&key, SoundDraft { rate: self.rate, new: self.file.is_none(), base: self.base, rows });
        }
        self.kept = self.signature();
    }

    /// Before it holds something else (or the song closes): its changes kept, if any.
    pub fn leave(&mut self) {
        if self.changed && self.kept != self.signature() {
            self.keep_draft();
        }
    }

    /// Opens a sound of the song: its draft, if it has one, or the file. (What it held before is
    /// kept as a draft, when it has changes.)
    pub fn open(&mut self, path: &Path) {
        let rel = self.rel(path);
        if self.changed && rel.is_some() && rel == self.key() {
            return;
        }
        self.leave();
        let name = stem(path);
        if let Some(d) = rel.as_deref().and_then(|r| self.drafts.sound(r)) {
            *self = self.emptied();
            self.rate = d.rate;
            if d.new {
                self.new_name = Some(name.clone());
            } else {
                self.file = Some(path.to_path_buf());
                self.base = d.base;
            }
            for r in d.rows {
                self.versions = self.versions.max(r.version);
                let mut row = Row::new(&r.name, r.left, r.right, r.at);
                (row.mute, row.solo, row.version) = (r.mute, r.solo, r.version);
                self.rows.push(row);
            }
            self.changed = true;
            self.kept = self.signature();
            self.signature = self.kept.clone();
            if !d.new {
                self.look_outside();
            }
            self.said = Some(format!("{name}: its changes, not saved"));
            return;
        }
        match crate::sounds::decode(path) {
            Ok((l, r, rate)) => {
                *self = self.emptied();
                (self.file, self.rate, self.base) = (Some(path.to_path_buf()), rate, stamp(path));
                let mut row = Row::new(&name, l, r, 0);
                row.version = self.fresh();
                self.rows.push(row);
                self.said = Some(format!("editing {name}"));
            }
            Err(e) => self.said = Some(format!("{} {e}", path.display())),
        }
    }

    /// Whether the file changed outside since the edits began (or is gone).
    fn look_outside(&mut self) {
        self.looked = Some(std::time::Instant::now());
        let Some(file) = &self.file else { return };
        self.outside = match stamp(file) {
            None => Some(false),
            Some(s) if Some(s) != self.base => Some(true),
            _ => None,
        };
    }

    /// A name for a new sound: no file's and no draft's.
    fn free_name(&self, name: &str) -> String {
        let name = crate::sounds::sound_name(name);
        let drafts = self.drafts.list();
        let free = |n: &str| !self.song.join("sounds").join(format!("{n}.wav")).exists() && !drafts.contains(&format!("sounds/{n}.wav"));
        let mut n = 2;
        let mut out = name.clone();
        while !free(&out) {
            out = format!("{name}-{n}");
            n += 1;
        }
        out
    }

    /// A sound added as a row, from `at` (samples): the first row when there are none (a sound not
    /// yet a file, saved under `name`).
    fn add(&mut self, name: &str, (l, r, rate): Sound, at: usize) {
        if self.rows.is_empty() {
            *self = self.emptied();
            (self.new_name, self.rate, self.changed) = (Some(self.free_name(name)), rate, true);
            let mut row = Row::new(name, l, r, 0);
            row.version = self.fresh();
            self.rows.push(row);
            return;
        }
        self.keep_for_undo();
        let (l, r) = tools::resample(&l, &r, rate, self.rate);
        let mut row = Row::new(name, l, r, at);
        row.version = self.fresh();
        self.rows.push(row);
        self.current = self.rows.len() - 1;
        self.part = None;
        self.changed = true;
    }

    /// A sound just recorded: a new row (the first, when there are none), not saved until Save.
    pub fn add_recording(&mut self, sound: Sound) {
        let seconds = sound.0.len() as f64 / sound.2.max(1) as f64;
        self.add("recording", sound, 0);
        self.said = Some(format!("recorded {seconds:.2} s: a row here; Save keeps it"));
    }

    /// A sound file dropped on the editor: a row from `at`. (One of the song's dropped on an empty
    /// editor is that sound, opened; one from elsewhere is a new sound, saved under its own name.)
    fn add_file(&mut self, path: &Path, at: usize, song: &Path) {
        if self.rows.is_empty() && path.starts_with(song) {
            self.open(path);
            return;
        }
        match crate::sounds::decode(path) {
            Ok(sound) => {
                let name = stem(path);
                self.add(&name, sound, at);
                self.said = Some(format!("{name}: a row"));
            }
            Err(e) => self.said = Some(format!("{} {e}", path.display())),
        }
    }

    /// A sound deleted (by the person, here): its draft gone too, and it is closed if open here.
    pub fn forget(&mut self, path: &Path) {
        let Some(rel) = self.rel(path) else { return };
        self.drafts.drop_sound(&rel);
        if self.key().as_deref() == Some(rel.as_str()) {
            *self = self.emptied();
        }
    }

    /// A sound's changes dropped: if it is open here, it is the file again (or nothing, for a new
    /// sound).
    pub fn drop_draft(&mut self, path: &Path) {
        let Some(rel) = self.rel(path) else { return };
        self.drafts.drop_sound(&rel);
        if self.key().as_deref() == Some(rel.as_str()) {
            *self = self.emptied();
            if path.is_file() {
                self.open(path);
            }
        }
    }

    /// Emptied, for a new sound (what it held kept as a draft, when it has changes).
    pub fn empty(&mut self) {
        self.leave();
        *self = self.emptied();
        self.said = Some("a new sound: record, or drop one here".into());
    }

    fn close(&mut self) {
        self.leave();
        let had = self.changed && !self.rows.is_empty();
        *self = self.emptied();
        self.said = Some(if had { "closed: its changes stay, not saved (* in the files)" } else { "the sound editor is empty" }.into());
    }

    /// Its changes kept as a draft a moment after they stop changing; and whether the file
    /// changed outside, every second.
    fn keep_now_and_then(&mut self) {
        let now = self.signature();
        if now != self.signature {
            self.signature = now;
            self.since = Some(std::time::Instant::now());
        }
        if self.changed && self.since.is_some_and(|t| t.elapsed().as_secs_f32() > 1.0) && self.signature != self.kept {
            self.since = None;
            self.keep_draft();
        }
        if self.changed && self.file.is_some() && self.looked.is_none_or(|t| t.elapsed().as_secs_f32() > 1.0) {
            self.look_outside();
        }
    }

    fn keep_for_undo(&mut self) {
        self.undo.push(self.rows.clone());
        if self.undo.len() > 20 {
            self.undo.remove(0);
        }
    }

    fn touched(&mut self, k: usize) {
        self.versions += 1;
        if let Some(row) = self.rows.get_mut(k) {
            row.version = self.versions;
        }
        self.changed = true;
    }

    /// The part to work on, in the current row's own samples: the part chosen, or all of it.
    fn range(&self) -> (usize, usize) {
        let Some(row) = self.rows.get(self.current) else { return (0, 0) };
        match self.part {
            Some((a, b)) if b > a => (a.saturating_sub(row.at).min(row.left.len()), b.saturating_sub(row.at).min(row.left.len())),
            _ => (0, row.left.len()),
        }
    }

    /// An edit of the current row (its part, or all of it), kept for undo. The edit gives the part
    /// to keep chosen afterwards (in the row's own samples), if any.
    fn edit(&mut self, what: &str, f: impl FnOnce(&mut Row, u32, usize, usize) -> Option<(usize, usize)>) {
        let (a, b) = self.range();
        if self.rows.get(self.current).is_none() || b <= a {
            return;
        }
        self.keep_for_undo();
        let rate = self.rate;
        let row = &mut self.rows[self.current];
        let kept = f(row, rate, a, b);
        let at = row.at;
        self.part = kept.map(|(a, b)| (a + at, b + at));
        self.touched(self.current);
        self.said = Some(format!("{what}: {}", self.rows[self.current].name));
    }

    /// The edits, on the part chosen (or the whole row): in the Edit menu, and on a right-click.
    fn edit_menu(&mut self, ui: &mut egui::Ui) {
        super::theme::menu(ui);
        let part = self.part.is_some_and(|(a, b)| b > a);
        let done = |ui: &mut egui::Ui, r: egui::Response| {
            let clicked = r.clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        if let Some(row) = self.rows.get(self.current) {
            theme::menu_note(ui, theme::quiet(format!("row: {}", row.name)));
        }
        // (the part's edits only with a part chosen: what cannot be used is not shown)
        if part {
            let r = ui.add(theme::item("Keep the part")).on_hover_text("cut the rest of the row away");
            if done(ui, r) {
                self.edit("kept the part", |row, rate, a, b| {
                    (row.left, row.right) = tools::keep(&row.left, &row.right, rate, a, b);
                    row.at += a;
                    None
                });
            }
            let r = ui.add(theme::item("Delete the part")).on_hover_text("taken out: what follows moves up");
            if done(ui, r) {
                self.edit("took the part out", |row, rate, a, b| {
                    (row.left, row.right) = tools::take_out(&row.left, &row.right, rate, a, b);
                    None
                });
            }
            let r = ui.add(theme::item("Silence the part")).on_hover_text("made silent: what follows stays where it is");
            if done(ui, r) {
                self.edit("silenced the part", |row, _, a, b| {
                    tools::silence(&mut row.left, &mut row.right, a, b);
                    Some((a, b))
                });
            }
        }
        ui.separator();
        let edits: [(&str, &str, RowEdit); 6] = [
            ("Fade in", "faded in", |row, a, b| tools::fade(&mut row.left, &mut row.right, a, b, true)),
            ("Fade out", "faded out", |row, a, b| tools::fade(&mut row.left, &mut row.right, a, b, false)),
            ("Louder, +3 dB", "3 dB louder", |row, a, b| tools::gain(&mut row.left, &mut row.right, a, b, 3.0)),
            ("Quieter, -3 dB", "3 dB quieter", |row, a, b| tools::gain(&mut row.left, &mut row.right, a, b, -3.0)),
            ("Normalize", "normalized to -1 dB", |row, a, b| {
                tools::normalize(&mut row.left[a..b], &mut row.right[a..b], -1.0);
            }),
            ("Reverse", "reversed", |row, a, b| tools::reverse(&mut row.left[a..b], &mut row.right[a..b])),
        ];
        for (label, what, f) in edits {
            let r = ui.add(theme::item(label));
            if done(ui, r) {
                self.edit(what, |row, _, a, b| {
                    f(row, a, b);
                    Some((a, b))
                });
            }
        }
    }

    fn undo_last(&mut self) {
        if self.undo.is_empty() {
            self.said = Some("nothing to undo".into());
        }
        if let Some(rows) = self.undo.pop() {
            self.rows = rows;
            self.versions += 1;
            for row in &mut self.rows {
                row.drawn = None;
            }
            self.current = self.current.min(self.rows.len().saturating_sub(1));
            self.part = None;
            self.changed = true;
            self.said = Some("undone".into());
        }
    }

    /// The rows added: those heard (`solo`: only the soloed ones, if any), else those not muted.
    fn mixed(&self, heard: bool) -> (Vec<f32>, Vec<f32>) {
        let any_solo = heard && self.rows.iter().any(|r| r.solo);
        let parts: Vec<(&[f32], &[f32], usize)> = self
            .rows
            .iter()
            .filter(|r| if any_solo { r.solo } else { !r.mute })
            .map(|r| (r.left.as_slice(), r.right.as_slice(), r.at))
            .collect();
        tools::mix(&parts)
    }

    /// Saving: the rows added, as a new sound or over the one opened.
    fn save_menu(&mut self, ui: &mut egui::Ui, song: &Path) {
        super::theme::menu(ui);
        if ui.add(theme::item("As a new sound")).on_hover_text("the rows not muted, added").clicked() {
            self.save(song, false);
            ui.close();
        }
        // (only a sound of the song can be saved over, and only with changes)
        let Some(ours) = self
            .file
            .as_ref()
            .filter(|f| f.starts_with(song) && self.changed)
            .map(|f| f.strip_prefix(song).unwrap_or(f).display().to_string())
        else {
            return;
        };
        let armed = waiting(self.armed);
        let label = if armed { format!("Sure? Over {ours}") } else { format!("Over {ours}") };
        if ui.add(theme::item(label)).on_hover_text("the nodes that play it hear the new one").clicked() {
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
        if self.rows.is_empty() {
            return;
        }
        if over && self.outside == Some(true) {
            self.said = Some("it changed outside since your edits began: Keep mine (written over it) or Take theirs".into());
            return;
        }
        let was = self.key();
        let to = match (&self.file, over, &self.new_name) {
            (Some(file), true, _) => file.clone(),
            (None, true, _) => return,
            // (one recorded, or a sound deleted while here: under its own name)
            (None, false, Some(name)) => crate::sounds::free_sound(song, name),
            (file, false, _) => {
                let stem = file.as_ref().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let stem = stem.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-').trim_end_matches("-edit").to_string();
                crate::sounds::free_sound(song, &format!("{}-edit", if stem.is_empty() { "sound" } else { &stem }))
            }
        };
        let (l, r) = self.mixed(false);
        let done = std::fs::create_dir_all(song.join("sounds"))
            .map_err(|e| e.to_string())
            .and_then(|_| crate::sounds::write(&to, l.clone(), r.clone(), self.rate));
        let rel = to.strip_prefix(song).unwrap_or(&to).to_string_lossy().replace('\\', "/");
        match done {
            Ok(()) => {
                // Saved: one row, what was written.
                let name = to.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let n = self.rows.len();
                self.rows = vec![Row::new(&name, l, r, 0)];
                self.rows[0].version = self.fresh();
                self.file = Some(to.clone());
                self.new_name = None;
                self.changed = false;
                (self.base, self.outside) = (stamp(&to), None);
                // (its changes are in a file now: no draft of them is left)
                if let Some(k) = was {
                    self.drafts.drop_sound(&k);
                }
                self.kept = self.signature();
                self.current = 0;
                self.part = None;
                self.undo.clear();
                self.said = Some(if n > 1 { format!("saved {rel}: {n} rows, added") } else { format!("saved {rel}") });
            }
            Err(e) => self.said = Some(e),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, song: &Path, asks: &mut Vec<Ask>) {
        self.keep_now_and_then();
        let area = ui.max_rect();
        let t = theme::palette(ui);
        let name = match (&self.file, &self.new_name) {
            (Some(f), _) => {
                Some(format!("{}{}", f.strip_prefix(song).unwrap_or(f).display(), if self.changed { " (not saved)" } else { "" }))
            }
            (None, Some(n)) => Some(format!("{n} (not saved yet)")),
            (None, None) => None,
        };
        ui.horizontal(|ui| {
            ui.heading("Sound");
            match &name {
                Some(n) => ui.label(n.as_str()),
                None => ui
                    .label(theme::quiet("drop a sound here"))
                    .on_hover_text("from the computer (at the side) or the song's files; or record one"),
            };
        });
        let rate = self.rate.max(1);
        let seconds = |k: usize| k as f64 / rate as f64;
        let total = self.rows.iter().map(Row::end).max().unwrap_or(0).max(1);
        // Where what Play plays is now (a sample of them all), while it plays.
        let playhead = self.played_from.zip(self.heard).map(|(from, heard)| from + heard as usize);
        let playing = playhead.is_some();
        let mut drop_at = 0usize;
        if !self.rows.is_empty() {
            ui.horizontal(|ui| {
                if playing {
                    if ui.button("Stop").clicked() {
                        asks.push(Ask::Stop);
                    }
                } else if ui
                    .button("Play")
                    .on_hover_text("the rows added (only the soloed ones, if any): the part chosen, or all")
                    .clicked()
                {
                    let (l, r) = self.mixed(true);
                    let (a, b) = match self.part {
                        Some((a, b)) if b > a => (a.min(l.len()), b.min(l.len())),
                        _ => (0, l.len()),
                    };
                    self.played_from = Some(a);
                    asks.push(Ask::Hear(Arc::new((l[a..b].to_vec(), r[a..b].to_vec(), rate))));
                }
                ui.menu_button("Edit", |ui| self.edit_menu(ui)).response.on_hover_text("also a right-click on a row");
                if ui.button("Undo").clicked() {
                    self.undo_last();
                }
                // (open until a click outside: "Over …" asks for a second click, there)
                let stays = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                egui::containers::menu::MenuButton::new("Save").config(stays).ui(ui, |ui| self.save_menu(ui, song));
                if ui.button("Close").on_hover_text("its changes stay, not saved, to come back to").clicked() {
                    self.close();
                    return;
                }
                // (cut short where the room ends: a row too wide would widen the lanes below past it)
                let said = theme::quiet(match self.part {
                    Some((a, b)) if b > a => format!("{:.3} - {:.3} s ({:.3} s)", seconds(a), seconds(b), seconds(b - a)),
                    _ => format!("{:.3} s · {} row{}", seconds(total), self.rows.len(), if self.rows.len() == 1 { "" } else { "s" }),
                });
                ui.add(egui::Label::new(said).truncate())
                    .on_hover_text("drag across a row to choose a part; drag the bar along its top to move it; drop a sound to add a row");
            });
        }
        if let Some(changed) = self.outside {
            let mut choice = None;
            ui.horizontal(|ui| {
                ui.colored_label(t.bad, if changed { "it changed outside since your edits began:" } else { "it is not there any more:" });
                if changed {
                    if ui.button("Keep mine").on_hover_text("written over theirs").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Take theirs").on_hover_text("your changes dropped").clicked() {
                        choice = Some(false);
                    }
                } else {
                    ui.label(theme::quiet("Save writes it again"));
                }
            });
            match choice {
                Some(true) => {
                    self.outside = None;
                    self.save(song, true);
                }
                Some(false) => {
                    if let Some(f) = self.file.clone() {
                        self.drop_draft(&f);
                    }
                }
                None => {}
            }
        }
        if !self.rows.is_empty() {
            let names = 120.0;
            let lanes = ui.available_rect_before_wrap();
            // (the rows and the gaps between them fill the room, and no more: nothing to scroll)
            let n = self.rows.len() as f32;
            let height = ((lanes.height() - ui.spacing().item_spacing.y * (n - 1.0)) / n).clamp(56.0, 240.0);
            // (clear of the scroll bar's room, so that each lane's right side shows; within the
            // panel, whatever a row above took)
            let width = (lanes.width().min(area.right() - lanes.left()) - names - ui.spacing().scroll.allocated_width()).max(40.0);
            let sample_at = |x: f32| (((x - lanes.left() - names) / width).clamp(0.0, 1.0) as f64 * total as f64) as usize;
            if let Some(p) = ui.ctx().pointer_latest_pos() {
                drop_at = sample_at(p.x);
            }
            let mut take_away = None;
            egui::ScrollArea::vertical().id_salt("rows").auto_shrink([false, false]).show(ui, |ui| {
                for k in 0..self.rows.len() {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(names + width, height), egui::Sense::hover());
                    // At the left: the row's name, mute, solo, take away.
                    let head = egui::Rect::from_min_size(rect.min, egui::vec2(names - 6.0, height));
                    // (a child of its own, which takes no room of the rows' from the layout)
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().max_rect(head.shrink(2.0)).layout(egui::Layout::top_down(egui::Align::Min)));
                    {
                        let ui = &mut child;
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        let row = &mut self.rows[k];
                        ui.label(&row.name).on_hover_text(&row.name);
                        ui.horizontal(|ui| {
                            ui.toggle_value(&mut row.mute, "M").on_hover_text("muted: not heard, and not saved");
                            ui.toggle_value(&mut row.solo, "S").on_hover_text("soloed: heard alone (with the other soloed ones)");
                            if ui.small_button("×").on_hover_text("take this row away").clicked() {
                                take_away = Some(k);
                            }
                        });
                    }
                    // The sound, along all of them; its bar along the top moves it.
                    let lane = egui::Rect::from_min_max(egui::pos2(rect.left() + names, rect.top()), rect.max);
                    let resp = ui.interact(lane, ui.scope_id().with(("row", k)), egui::Sense::click_and_drag());
                    let x_of = |s: usize| lane.left() + width * s as f32 / total as f32;
                    let (start, end) = (self.rows[k].at, self.rows[k].end());
                    let clip =
                        egui::Rect::from_x_y_ranges(x_of(start)..=x_of(end).max(x_of(start) + 2.0), lane.top() + 2.0..=lane.bottom() - 2.0);
                    let bar = egui::Rect::from_min_size(clip.min, egui::vec2(clip.width(), 12.0));
                    if resp.drag_started() {
                        let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()).unwrap_or(lane.min);
                        self.current = k;
                        self.drag = Some(if bar.contains(origin) {
                            self.keep_for_undo();
                            Drag::Moving(k, start, sample_at(origin.x))
                        } else {
                            Drag::Choosing(k, sample_at(origin.x))
                        });
                    }
                    if let (Some(drag), Some(p)) = (self.drag, resp.interact_pointer_pos()) {
                        match drag {
                            Drag::Choosing(row, from) if row == k => {
                                let to = sample_at(p.x).clamp(start, end);
                                let from = from.clamp(start, end);
                                self.part = Some((from.min(to), from.max(to)));
                            }
                            Drag::Moving(row, at0, grabbed) if row == k => {
                                let now = sample_at(p.x) as i64;
                                self.rows[k].at = (at0 as i64 + now - grabbed as i64).max(0) as usize;
                                // (moved, not changed: its drawing and its draft's sound stay)
                                self.changed = true;
                            }
                            _ => {}
                        }
                    }
                    if resp.drag_stopped() {
                        self.drag = None;
                    }
                    if resp.clicked() {
                        self.current = k;
                        self.part = None;
                    }
                    if resp.secondary_clicked() {
                        self.current = k;
                    }
                    resp.context_menu(|ui| self.edit_menu(ui));
                    if bar.contains(ui.ctx().pointer_hover_pos().unwrap_or_default()) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    }
                    self.paint_row(ui, k, lane, clip, bar, total, playhead, &t);
                }
            });
            if let Some(k) = take_away {
                self.keep_for_undo();
                self.rows.remove(k);
                self.current = self.current.min(self.rows.len().saturating_sub(1));
                self.part = None;
                self.changed = true;
                if self.rows.is_empty() {
                    self.close();
                }
            }
        }
        // (the room it is given, kept)
        let rest = ui.available_size();
        if rest.y > 0.0 {
            ui.allocate_space(rest);
        }
        // A sound dropped here: a row, from where it is dropped.
        let zone = ui.interact(area, ui.scope_id().with("edit-drop"), egui::Sense::hover());
        // (only a sound: a PlainDAW file is copied onto the song's files)
        if zone.dnd_hover_payload::<Dragged>().is_some_and(|d| crate::sounds::is_sound(&d.0)) {
            ui.painter().rect_stroke(area.shrink(2.0), t.round, egui::Stroke::new(2.0, t.pick), egui::StrokeKind::Inside);
        }
        if let Some(d) = zone.dnd_release_payload::<Dragged>().filter(|d| crate::sounds::is_sound(&d.0)) {
            self.add_file(&d.0, drop_at, song);
        }
    }

    /// A row drawn: its lane, its sound (the part chosen inverted; muted, faint), its bar, and
    /// where what plays is.
    #[allow(clippy::too_many_arguments)]
    fn paint_row(
        &mut self,
        ui: &egui::Ui,
        k: usize,
        lane: egui::Rect,
        clip: egui::Rect,
        bar: egui::Rect,
        total: usize,
        playhead: Option<usize>,
        t: &theme::Palette,
    ) {
        let painter = ui.painter_at(lane);
        let current = k == self.current;
        painter.rect_stroke(lane, 0.0, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
        painter.rect_filled(clip, t.round.min(4.0), t.boxes);
        painter.rect_filled(bar, t.round.min(4.0), if current { t.pick } else { t.line });
        let width = lane.width();
        let columns = (clip.width().max(1.0)) as usize;
        let row = &mut self.rows[k];
        let n = row.left.len().max(1);
        let key = (row.version, columns, total, row.at);
        if !row.drawn.as_ref().is_some_and(|d| (d.0, d.1, d.2, d.3) == key) {
            let ends = |x: &[f32]| x.iter().fold((0f32, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)));
            let cols = (0..columns)
                .map(|c| {
                    let (s0, s1) = (c * n / columns, ((c + 1) * n / columns).max(c * n / columns + 1).min(row.left.len()));
                    if s0 >= s1 {
                        [(0.0, 0.0); 2]
                    } else {
                        [ends(&row.left[s0..s1]), ends(&row.right[s0..s1])]
                    }
                })
                .collect();
            row.drawn = Some((key.0, key.1, key.2, key.3, cols));
        }
        let part = self.part.filter(|(a, b)| current && b > a);
        let x_of = |s: usize| lane.left() + width * s as f32 / total as f32;
        if let Some((a, b)) = part {
            painter.rect_filled(egui::Rect::from_x_y_ranges(x_of(a)..=x_of(b), clip.top() + 12.0..=clip.bottom()), 0.0, t.pick);
        }
        let body = egui::Rect::from_min_max(egui::pos2(clip.left(), clip.top() + 12.0), clip.max);
        let ink = if row.mute { t.faint } else { t.content };
        let cols = &row.drawn.as_ref().unwrap().4;
        for side in 0..2 {
            let half = body.height() / 2.0;
            let mid = body.top() + half * (side as f32 + 0.5);
            for (c, col) in cols.iter().enumerate() {
                let s = row.at + c * n / columns;
                let (lo, hi) = col[side];
                let x = clip.left() + c as f32 + 0.5;
                let ink = if part.is_some_and(|(a, b)| s >= a && s < b) { t.on_pick } else { ink };
                let y = |v: f32| mid - v.clamp(-1.0, 1.0) * half * 0.45;
                painter.line_segment([egui::pos2(x, y(hi)), egui::pos2(x, y(lo) + 0.5)], egui::Stroke::new(1.0, ink));
            }
        }
        if let Some(s) = playhead.filter(|&s| s <= total) {
            // (in the part chosen, in its ink)
            let ink = if part.is_some_and(|(a, b)| s >= a && s < b) { t.on_pick } else { t.accent };
            let x = x_of(s);
            painter.line_segment([egui::pos2(x, lane.top()), egui::pos2(x, lane.bottom())], egui::Stroke::new(2.0, ink));
        }
    }
}
