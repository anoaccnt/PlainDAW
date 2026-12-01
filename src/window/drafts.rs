//! Drafts: what is changed in the editors and not saved yet, kept next to the program (`drafts/`,
//! a folder for each song), so that nothing has to be saved before going elsewhere: another file,
//! another song, or closing the window. The song's folder holds only what was saved (what plays,
//! what the AI sees); a draft goes over its file only when the person saves it.
//!
//! A text: `text/PATH` (as in the editor) and `base/PATH` (the file when the edits began, to tell
//! when it changed outside since). A sound: `sound/PATH/rows.txt` and a WAV for each row
//! (`row-VERSION.wav`, written once for each version of a row: moving one rewrites only the list).
//! Sounds are written by one thread, in the order asked, so that the window never waits on a long
//! one; a text is small, and written at once.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

/// A file's length and when it last changed (nanoseconds): enough to tell it changed.
pub type Stamp = (u64, u128);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    let when = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some((m.len(), when))
}

/// The drafts of one song (none for no song).
#[derive(Clone, Default)]
pub struct Drafts {
    dir: Option<PathBuf>,
}

/// A text kept: as it is in the editor, and as its file was when the edits began.
pub struct TextDraft {
    pub mine: String,
    pub base: String,
}

/// A sound kept: its rows, at its rate; a file of the song's (with how it was when the edits
/// began) or a new sound.
pub struct SoundDraft {
    pub rate: u32,
    pub new: bool,
    pub base: Option<Stamp>,
    pub rows: Vec<RowDraft>,
}

pub struct RowDraft {
    pub version: u64,
    pub at: usize,
    pub mute: bool,
    pub solo: bool,
    pub name: String,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// A name made safe for a folder: letters, digits, `-` and `_` (anything else `-`).
fn plain(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    if s.is_empty() {
        "song".into()
    } else {
        s
    }
}

/// FNV-1a: the same number for the same text, on every system and every build.
fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

impl Drafts {
    /// The drafts of the song in `song`, next to the program. A song next to the program is known
    /// by its path from there (the folder can move whole); one elsewhere, by its whole path.
    pub fn for_song(song: &Path) -> Self {
        if song.as_os_str().is_empty() {
            return Drafts::default();
        }
        let program = crate::platform::program_folder();
        let song = std::path::absolute(song).unwrap_or_else(|_| song.to_path_buf());
        let program = std::path::absolute(&program).unwrap_or(program);
        let known = match song.strip_prefix(&program) {
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => song.to_string_lossy().replace('\\', "/"),
        };
        let name = song.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        Drafts::at(&program.join("drafts").join(format!("{}-{:016x}", plain(&name), fnv(&known))))
    }

    /// The drafts kept in `dir`.
    pub fn at(dir: &Path) -> Self {
        Drafts { dir: Some(dir.to_path_buf()) }
    }

    fn path(&self, kind: &str, rel: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        // (a path inside the song only)
        if rel.is_empty() || rel.split('/').any(|p| p == ".." || p.is_empty()) || Path::new(rel).is_absolute() {
            return None;
        }
        Some(dir.join(kind).join(rel))
    }

    pub fn text(&self, rel: &str) -> Option<TextDraft> {
        let mine = std::fs::read_to_string(self.path("text", rel)?).ok()?;
        let base = std::fs::read_to_string(self.path("base", rel)?).unwrap_or_default();
        Some(TextDraft { mine, base })
    }

    pub fn keep_text(&self, rel: &str, mine: &str, base: &str) -> Result<(), String> {
        let (Some(t), Some(b)) = (self.path("text", rel), self.path("base", rel)) else { return Ok(()) };
        for (path, text) in [(&t, mine), (&b, base)] {
            path.parent().map(std::fs::create_dir_all).unwrap_or(Ok(())).map_err(|e| e.to_string())?;
            std::fs::write(path, text).map_err(|e| format!("the draft of {rel} could not be kept: {e}"))?;
        }
        Ok(())
    }

    pub fn drop_text(&self, rel: &str) {
        for kind in ["text", "base"] {
            if let Some(p) = self.path(kind, rel) {
                let _ = std::fs::remove_file(&p);
                self.tidy(&p);
            }
        }
    }

    /// A sound's draft, once what was asked to be written before is written.
    pub fn sound(&self, rel: &str) -> Option<SoundDraft> {
        let dir = self.path("sound", rel)?;
        flush();
        let list = std::fs::read_to_string(dir.join("rows.txt")).ok()?;
        let mut d = SoundDraft { rate: 0, new: false, base: None, rows: Vec::new() };
        for line in list.lines() {
            let mut w = line.splitn(6, ' ');
            match w.next() {
                Some("rate") => d.rate = w.next()?.parse().ok()?,
                Some("new") => d.new = true,
                Some("base") => d.base = Some((w.next()?.parse().ok()?, w.next()?.parse().ok()?)),
                Some("row") => {
                    let version: u64 = w.next()?.parse().ok()?;
                    let at = w.next()?.parse().ok()?;
                    let mute = w.next()? == "1";
                    let solo = w.next()? == "1";
                    let name = w.next().unwrap_or("").to_string();
                    let (left, right, _) = crate::sounds::decode(&dir.join(format!("row-{version}.wav"))).ok()?;
                    d.rows.push(RowDraft { version, at, mute, solo, name, left, right });
                }
                _ => {}
            }
        }
        (d.rate > 0 && !d.rows.is_empty()).then_some(d)
    }

    pub fn keep_sound(&self, rel: &str, draft: SoundDraft) {
        if let Some(dir) = self.path("sound", rel) {
            send(Job::Keep(dir, draft));
        }
    }

    pub fn drop_sound(&self, rel: &str) {
        if let Some(dir) = self.path("sound", rel) {
            send(Job::Drop(dir, self.dir.clone().unwrap_or_default()));
        }
    }

    /// The files of the song that have a draft (their paths from the song's folder).
    pub fn list(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let Some(dir) = &self.dir else { return out };
        fn walk(dir: &Path, root: &Path, sound: bool, out: &mut BTreeSet<String>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            for e in entries.flatten() {
                let p = e.path();
                let rel = || p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                if p.is_dir() {
                    if sound && p.join("rows.txt").is_file() {
                        out.insert(rel());
                    } else {
                        walk(&p, root, sound, out);
                    }
                } else if !sound {
                    out.insert(rel());
                }
            }
        }
        walk(&dir.join("text"), &dir.join("text"), false, &mut out);
        walk(&dir.join("sound"), &dir.join("sound"), true, &mut out);
        out
    }

    /// The empty folders a draft leaves behind, gone (up to the song's own).
    fn tidy(&self, gone: &Path) {
        let Some(dir) = &self.dir else { return };
        let mut p = gone.parent();
        while let Some(d) = p {
            if d == dir.as_path() || !d.starts_with(dir) || std::fs::remove_dir(d).is_err() {
                break;
            }
            p = d.parent();
        }
    }
}

enum Job {
    Keep(PathBuf, SoundDraft),
    /// A sound's draft gone, and the empty folders it leaves (up to the song's drafts).
    Drop(PathBuf, PathBuf),
    Flush(Sender<()>),
}

/// The thread that writes the sounds, one after another.
fn send(job: Job) {
    static WRITER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();
    let writer = WRITER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                match job {
                    Job::Keep(dir, draft) => {
                        if let Err(e) = keep_sound(&dir, draft) {
                            eprintln!("{e}");
                        }
                    }
                    Job::Drop(dir, root) => {
                        let _ = std::fs::remove_dir_all(&dir);
                        let mut p = dir.parent();
                        while let Some(d) = p {
                            if d == root.as_path() || !d.starts_with(&root) || std::fs::remove_dir(d).is_err() {
                                break;
                            }
                            p = d.parent();
                        }
                    }
                    Job::Flush(done) => {
                        let _ = done.send(());
                    }
                }
            }
        });
        Mutex::new(tx)
    });
    let _ = writer.lock().unwrap().send(job);
}

/// Waits until every sound asked to be written (or dropped) is.
pub fn flush() {
    let (tx, rx) = channel();
    send(Job::Flush(tx));
    let _ = rx.recv();
}

fn keep_sound(dir: &Path, d: SoundDraft) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    let mut list = format!("rate {}\n", d.rate);
    if d.new {
        list.push_str("new\n");
    }
    if let Some((len, when)) = d.base {
        list.push_str(&format!("base {len} {when}\n"));
    }
    let mut kept = BTreeSet::new();
    for row in d.rows {
        let file = format!("row-{}.wav", row.version);
        if !dir.join(&file).is_file() {
            crate::sounds::write(&dir.join(&file), row.left, row.right, d.rate)?;
        }
        let name = row.name.replace(['\n', '\r'], " ");
        list.push_str(&format!("row {} {} {} {} {name}\n", row.version, row.at, row.mute as u8, row.solo as u8));
        kept.insert(file);
    }
    // (the list whole, or not at all)
    let tmp = dir.join("rows.txt.new");
    std::fs::write(&tmp, list).and_then(|_| std::fs::rename(&tmp, dir.join("rows.txt"))).map_err(|e| e.to_string())?;
    for e in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with("row-") && name.ends_with(".wav") && !kept.contains(&name) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Drafts {
        let dir = std::env::temp_dir().join(format!("plaindaw-drafts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Drafts::at(&dir)
    }

    #[test]
    fn a_text_is_kept_and_dropped() {
        let d = place("text");
        d.keep_text("nodes/bass.node", "mine", "base").unwrap();
        let t = d.text("nodes/bass.node").unwrap();
        assert_eq!((t.mine.as_str(), t.base.as_str()), ("mine", "base"));
        assert_eq!(d.list().into_iter().collect::<Vec<_>>(), ["nodes/bass.node"]);
        d.drop_text("nodes/bass.node");
        assert!(d.text("nodes/bass.node").is_none() && d.list().is_empty());
        assert!(d.keep_text("../outside", "x", "").is_ok() && d.text("../outside").is_none());
    }

    #[test]
    fn a_sound_is_kept_row_by_row() {
        let d = place("sound");
        let row = |version, at, left: Vec<f32>| RowDraft {
            version,
            at,
            mute: false,
            solo: version == 2,
            name: format!("r {version}"),
            right: left.clone(),
            left,
        };
        d.keep_sound(
            "sounds/a.wav",
            SoundDraft { rate: 8000, new: false, base: Some((4, 7)), rows: vec![row(1, 0, vec![0.5; 10]), row(2, 3, vec![0.25; 4])] },
        );
        // Moved, and one row changed: only the new version is written; the old one goes.
        d.keep_sound(
            "sounds/a.wav",
            SoundDraft { rate: 8000, new: false, base: Some((4, 7)), rows: vec![row(1, 5, vec![0.5; 10]), row(3, 3, vec![-0.25; 4])] },
        );
        let s = d.sound("sounds/a.wav").unwrap();
        assert_eq!((s.rate, s.new, s.base), (8000, false, Some((4, 7))));
        assert_eq!(
            s.rows.iter().map(|r| (r.version, r.at, r.solo, r.name.as_str())).collect::<Vec<_>>(),
            [(1, 5, false, "r 1"), (3, 3, false, "r 3")]
        );
        assert_eq!(s.rows[1].left, vec![-0.25; 4]);
        let dir = d.path("sound", "sounds/a.wav").unwrap();
        assert!(!dir.join("row-2.wav").exists());
        assert_eq!(d.list().into_iter().collect::<Vec<_>>(), ["sounds/a.wav"]);
        d.drop_sound("sounds/a.wav");
        assert!(d.sound("sounds/a.wav").is_none() && d.list().is_empty());
    }

    #[test]
    fn a_song_is_known_by_its_path() {
        let a = Drafts::for_song(Path::new("/somewhere/my song"));
        let b = Drafts::for_song(Path::new("/elsewhere/my song"));
        let name = |d: &Drafts| d.dir.as_ref().unwrap().file_name().unwrap().to_string_lossy().to_string();
        assert!(name(&a).starts_with("my-song-") && name(&a) != name(&b));
        assert!(Drafts::for_song(Path::new("")).dir.is_none());
    }
}
