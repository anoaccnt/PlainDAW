//! Sound files on the computer, and PlainDAW's own files (`.node`, `.pat`, `.lib`, as from another
//! song): what a folder holds, a search, a file copied into a song (a sound into `sounds/`, the
//! others into their own folders), and the favourite folders and files the person keeps (in a file
//! next to the program, one path a line). An AI that has only the linked file sees the favourites
//! and nothing else.

use std::path::{Path, PathBuf};

/// A sound: its two sides, and its rate.
pub type Sound = (Vec<f32>, Vec<f32>, u32);

/// The kinds of sound file: WAV is read as it is, the others decoded.
pub const KINDS: [&str; 6] = ["wav", "aif", "aiff", "flac", "mp3", "ogg"];

pub fn is_sound(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|x| KINDS.iter().any(|k| x.eq_ignore_ascii_case(k)))
}

/// PlainDAW's own files, and the song's folder each kind goes in.
pub const OWN: [(&str, &str); 3] = [("node", "nodes"), ("pat", "score"), ("lib", "lib")];

/// The song's folder a PlainDAW file goes in, when it is one.
pub fn own_folder(path: &Path) -> Option<&'static str> {
    let x = path.extension()?.to_str()?;
    OWN.iter().find(|(k, _)| x.eq_ignore_ascii_case(k)).map(|(_, f)| *f)
}

/// What is shown and copied from the computer: sounds, and PlainDAW's own files.
pub fn is_wanted(path: &Path) -> bool {
    is_sound(path) || own_folder(path).is_some()
}

fn is_wav(path: &Path) -> bool {
    path.extension().and_then(|x| x.to_str()).is_some_and(|x| x.eq_ignore_ascii_case("wav"))
}

/// A sound file's sides (a mono file gives both) and its rate, whatever its kind.
pub fn decode(path: &Path) -> Result<(Vec<f32>, Vec<f32>, u32), String> {
    if is_wav(path) {
        if let Ok(sound) = crate::wav::read(path) {
            return Ok(sound);
        }
    }
    decode_any(path).map_err(|e| format!("could not be read as a sound: {e}"))
}

fn decode_any(path: &Path) -> Result<(Vec<f32>, Vec<f32>, u32), String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(x) = path.extension().and_then(|x| x.to_str()) {
        hint.with_extension(x);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).ok_or("there is no sound in it")?;
    let (id, rate) = (track.id, track.codec_params.sample_rate.ok_or("its rate is not said")?);
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| e.to_string())?;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(Error::ResetRequired) => break,
            Err(e) => return Err(e.to_string()),
        };
        if packet.track_id() != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let sides = spec.channels.count().max(1);
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                for frame in buf.samples().chunks(sides) {
                    left.push(frame[0]);
                    right.push(*frame.get(1).unwrap_or(&frame[0]));
                }
            }
            Err(Error::DecodeError(_)) => continue, // (a damaged packet: the rest goes on)
            Err(e) => return Err(e.to_string()),
        }
    }
    if left.is_empty() {
        return Err("there is no sound in it".into());
    }
    Ok((left, right, rate))
}

/// How long a sound file lasts, from its header (without decoding it), when it says.
pub fn seconds(path: &Path) -> Option<f64> {
    if is_wav(path) {
        if let Ok(r) = hound::WavReader::open(path) {
            return Some(r.duration() as f64 / r.spec().sample_rate as f64);
        }
    }
    use symphonia::core::{formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};
    let stream = MediaSourceStream::new(Box::new(std::fs::File::open(path).ok()?), Default::default());
    let mut hint = Hint::new();
    if let Some(x) = path.extension().and_then(|x| x.to_str()) {
        hint.with_extension(x);
    }
    let probed = symphonia::default::get_probe().format(&hint, stream, &FormatOptions::default(), &MetadataOptions::default()).ok()?;
    let params = &probed.format.default_track()?.codec_params;
    Some(params.n_frames? as f64 / params.sample_rate? as f64)
}

/// One thing in a folder: a folder, or a sound file.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
}

/// What a folder holds of interest: its folders, then its sound files and PlainDAW files, each by
/// name (hidden ones left out).
pub fn list(dir: &Path) -> Result<Vec<Entry>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{} could not be read: {e}", dir.display()))?;
    let mut out: Vec<Entry> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let path = e.path();
            if name.starts_with('.') {
                return None;
            }
            let folder = path.is_dir();
            (folder || is_wanted(&path)).then_some(Entry { name, path, folder })
        })
        .collect();
    out.sort_by(|a, b| b.folder.cmp(&a.folder).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(out)
}

/// Whether a sound file or a PlainDAW file lies somewhere below `dir`, looking at `budget`
/// folders' contents at most (when it runs out, it says yes: a folder is hidden only when it is
/// known to hold none).
pub fn holds_files(dir: &Path, budget: &mut usize) -> bool {
    let mut queue = std::collections::VecDeque::from([dir.to_path_buf()]);
    while let Some(d) = queue.pop_front() {
        if *budget == 0 {
            return true;
        }
        *budget -= 1;
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if path.is_dir() {
                queue.push_back(path);
            } else if is_wanted(&path) {
                return true;
            }
        }
    }
    false
}

/// The sound files and PlainDAW files below `roots` whose names hold every one of `words` (any case), the nearest
/// first, `most` at most (and no more than 20000 folders looked into).
pub fn find(roots: &[PathBuf], words: &[String], most: usize) -> Vec<PathBuf> {
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let matches = |p: &Path| {
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        words.iter().all(|w| name.contains(w.as_str()))
    };
    let mut found = Vec::new();
    let mut queue: std::collections::VecDeque<PathBuf> = std::collections::VecDeque::new();
    for r in roots {
        if r.is_dir() {
            queue.push_back(r.clone());
        } else if is_wanted(r) && matches(r) {
            found.push(r.clone());
        }
    }
    let mut looked = 0;
    while let Some(d) = queue.pop_front() {
        looked += 1;
        if looked > 20000 || found.len() >= most {
            break;
        }
        let Ok(mut entries) = list(&d) else { continue };
        entries.retain(|e| !found.contains(&e.path));
        for e in entries {
            if e.folder {
                queue.push_back(e.path);
            } else if matches(&e.path) && found.len() < most {
                found.push(e.path);
            }
        }
    }
    found
}

/// A name for a sound: the file's own, with what a path or a node file would trip on made `-`.
pub fn sound_name(stem: &str) -> String {
    let name: String = stem.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    let name = name.trim_matches('-').to_string();
    if name.is_empty() {
        "sound".into()
    } else {
        name
    }
}

/// `sounds/NAME.wav` in `song`, or `sounds/NAME-2.wav` and so on when that is there already.
pub fn free_sound(song: &Path, name: &str) -> PathBuf {
    let dir = song.join("sounds");
    let mut path = dir.join(format!("{name}.wav"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name}-{n}.wav"));
        n += 1;
    }
    path
}

/// A file copied into the song, under its own name or `name`, one not taken: where it went, from
/// the song's folder. A sound goes into `sounds/` (a WAV file as it is, any other kind decoded and
/// written as 32-bit float WAV); a PlainDAW file into its own folder, as it is (only the file:
/// what it uses, the person copies too).
pub fn add(song: &Path, from: &Path, name: Option<&str>) -> Result<String, String> {
    if let Some(folder) = own_folder(from) {
        return add_own(song, from, name, folder);
    }
    if !is_sound(from) {
        return Err(format!("{} is not a sound file ({}) or a PlainDAW file (.node, .pat, .lib)", from.display(), KINDS.join(", ")));
    }
    let name = match name {
        Some(n) => {
            let n = n.trim_end_matches(".wav");
            if n.is_empty() || n.contains(['/', '\\']) || n.starts_with('.') {
                return Err(format!("`{n}` cannot name a sound: a plain name, as `kick`"));
            }
            sound_name(n)
        }
        None => sound_name(&from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
    };
    let to = free_sound(song, &name);
    std::fs::create_dir_all(song.join("sounds")).map_err(|e| format!("{} could not be made: {e}", song.join("sounds").display()))?;
    if is_wav(from) && crate::wav::read(from).is_ok() {
        std::fs::copy(from, &to).map_err(|e| format!("{} could not be copied: {e}", from.display()))?;
    } else {
        let (l, r, rate) = decode(from).map_err(|e| format!("{} {e}", from.display()))?;
        write(&to, l, r, rate)?;
    }
    Ok(to.strip_prefix(song).unwrap_or(&to).to_string_lossy().replace('\\', "/"))
}

/// A PlainDAW file copied into `folder` of the song, under a name the song can say (letters,
/// digits, `_` and `-`, from a letter or `_`).
fn add_own(song: &Path, from: &Path, name: Option<&str>, folder: &str) -> Result<String, String> {
    let x = from.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
    let name = match name {
        Some(n) => {
            let n = n.trim_end_matches(&format!(".{x}"));
            if n.is_empty() || n.contains(['/', '\\']) || n.starts_with('.') {
                return Err(format!("`{n}` cannot name a file: a plain name, as `bass`"));
            }
            n.to_string()
        }
        None => from.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
    };
    let mut name: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '-' }).collect();
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
        name.insert(0, '_');
    }
    let dir = song.join(folder);
    let mut to = dir.join(format!("{name}.{x}"));
    let mut n = 2;
    while to.exists() {
        to = dir.join(format!("{name}-{n}.{x}"));
        n += 1;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    std::fs::copy(from, &to).map_err(|e| format!("{} could not be copied: {e}", from.display()))?;
    Ok(to.strip_prefix(song).unwrap_or(&to).to_string_lossy().replace('\\', "/"))
}

/// Two sides written as a 32-bit float WAV file.
pub fn write(path: &Path, left: Vec<f32>, right: Vec<f32>, rate: u32) -> Result<(), String> {
    crate::wav::write(path, &crate::engine::Rendered::sound(left, right, rate), 32).map(|_| ()).map_err(|e| e.to_string())
}

/// The favourite folders and files: in a file, one path a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Favourites {
    pub file: PathBuf,
    pub paths: Vec<PathBuf>,
}

impl Favourites {
    /// Those kept next to the program (`favourites.txt`).
    pub fn here() -> Self {
        Self::load(&crate::platform::program_folder().join("favourites.txt"))
    }

    pub fn load(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        let paths = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(PathBuf::from).collect();
        Favourites { file: file.to_path_buf(), paths }
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.paths.iter().any(|p| p == path)
    }

    /// A path made a favourite, or not, and the file written again.
    pub fn set(&mut self, path: &Path, on: bool) -> Result<(), String> {
        if on == self.contains(path) {
            return Ok(());
        }
        if on {
            self.paths.push(path.to_path_buf());
        } else {
            self.paths.retain(|p| p != path);
        }
        let mut text = String::from(
            "# PlainDAW's favourite sound folders and files, one a line. The window shows them (beside the sound editor), and an AI\n\
             # (`plaindaw sounds`, or the linked file) sees them and nothing else of the computer.\n",
        );
        for p in &self.paths {
            text.push_str(&p.to_string_lossy());
            text.push('\n');
        }
        std::fs::write(&self.file, text).map_err(|e| format!("{} could not be written: {e}", self.file.display()))
    }

    /// Whether `path` is a favourite file or lies inside a favourite folder (both as they truly
    /// are, links followed, so that `..` cannot step out of one).
    pub fn allows(&self, path: &Path) -> bool {
        let Ok(real) = path.canonicalize() else { return false };
        self.paths.iter().filter_map(|p| p.canonicalize().ok()).any(|f| real == f || (f.is_dir() && real.starts_with(&f)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plaindaw-sounds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn tone(path: &Path, rate: u32) {
        let (l, r): (Vec<f32>, Vec<f32>) = (0..rate / 10).map(|i| ((i as f32 * 0.05).sin(), 0.5)).unzip();
        write(path, l, r, rate).unwrap();
    }

    #[test]
    fn folders_are_listed_searched_and_copied_from() {
        let d = folder("lib");
        std::fs::create_dir_all(d.join("drums/kicks")).unwrap();
        std::fs::create_dir_all(d.join("empty/deeper")).unwrap();
        std::fs::write(d.join("notes.txt"), "not a sound").unwrap();
        tone(&d.join("drums/kicks/Big Kick 01.wav"), 44100);
        tone(&d.join("drums/snare.wav"), 44100);
        let names: Vec<String> = list(&d).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["drums", "empty"]);
        assert!(holds_files(&d.join("drums"), &mut 100));
        assert!(!holds_files(&d.join("empty"), &mut 100));
        assert!(holds_files(&d.join("empty"), &mut 1)); // (not sure: not hidden)
        assert_eq!(find(std::slice::from_ref(&d), &["KICK".into()], 10), [d.join("drums/kicks/Big Kick 01.wav")]);
        // Copied into a song: under a name a node file can say, never over another.
        let song = folder("song");
        assert_eq!(add(&song, &d.join("drums/kicks/Big Kick 01.wav"), None).unwrap(), "sounds/Big-Kick-01.wav");
        assert_eq!(add(&song, &d.join("drums/kicks/Big Kick 01.wav"), None).unwrap(), "sounds/Big-Kick-01-2.wav");
        assert_eq!(add(&song, &d.join("drums/snare.wav"), Some("sn")).unwrap(), "sounds/sn.wav");
        assert_eq!(std::fs::read(song.join("sounds/sn.wav")).unwrap(), std::fs::read(d.join("drums/snare.wav")).unwrap());
        assert!(add(&song, &d.join("notes.txt"), None).is_err());
        assert!(add(&song, &d.join("drums/snare.wav"), Some("../x")).is_err());
    }

    #[test]
    fn plaindaw_files_are_listed_and_copied_as_they_are() {
        let d = folder("own");
        let (old, song) = (d.join("old-song"), d.join("song"));
        std::fs::create_dir_all(old.join("nodes")).unwrap();
        std::fs::create_dir_all(song.join("nodes")).unwrap();
        std::fs::write(old.join("nodes/bass.node"), "in notes\nout audio\n").unwrap();
        std::fs::write(old.join("notes.txt"), "not ours").unwrap();
        std::fs::write(song.join("nodes/bass.node"), "the song's own").unwrap();
        let names: Vec<String> = list(&old.join("nodes")).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["bass.node"]);
        assert!(holds_files(&old, &mut 10) && list(&old).unwrap().iter().all(|e| e.name != "notes.txt"));
        // Into its folder, under a name not taken, as it is; a name the song can say.
        assert_eq!(add(&song, &old.join("nodes/bass.node"), None).unwrap(), "nodes/bass-2.node");
        assert_eq!(std::fs::read_to_string(song.join("nodes/bass-2.node")).unwrap(), "in notes\nout audio\n");
        assert_eq!(add(&song, &old.join("nodes/bass.node"), Some("8 bit")).unwrap(), "nodes/_8-bit.node");
        std::fs::write(old.join("verse.pat"), "length 4\n").unwrap();
        assert_eq!(add(&song, &old.join("verse.pat"), None).unwrap(), "score/verse.pat");
        assert!(add(&song, &old.join("notes.txt"), None).is_err());
    }

    #[test]
    fn favourites_are_kept_and_bound_what_is_seen() {
        let d = folder("fav");
        std::fs::create_dir_all(d.join("lib/sub")).unwrap();
        std::fs::create_dir_all(d.join("private")).unwrap();
        tone(&d.join("lib/sub/a.wav"), 48000);
        tone(&d.join("private/b.wav"), 48000);
        tone(&d.join("one.wav"), 48000);
        let file = d.join("favourites.txt");
        let mut f = Favourites::load(&file);
        f.set(&d.join("lib"), true).unwrap();
        f.set(&d.join("one.wav"), true).unwrap();
        let f = Favourites::load(&file);
        assert_eq!(f.paths, [d.join("lib"), d.join("one.wav")]);
        assert!(f.allows(&d.join("lib/sub/a.wav")));
        assert!(f.allows(&d.join("one.wav")));
        assert!(!f.allows(&d.join("private/b.wav")));
        assert!(!f.allows(&d.join("lib/../private/b.wav")));
        assert!(!f.allows(&d));
    }

    #[test]
    fn other_kinds_are_decoded() {
        // An AIFF file made by hand: 16-bit mono, 4 samples.
        let d = folder("aiff");
        let samples: [i16; 4] = [0, 16384, -16384, 32767];
        let mut ssnd = vec![0u8; 8];
        for s in samples {
            ssnd.extend_from_slice(&s.to_be_bytes());
        }
        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes()); // channels
        comm.extend_from_slice(&(samples.len() as u32).to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&[0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]); // 44100 as an 80-bit float
        let mut body = b"AIFF".to_vec();
        for (id, chunk) in [(b"COMM", comm), (b"SSND", ssnd)] {
            body.extend_from_slice(id);
            body.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            body.extend_from_slice(&chunk);
        }
        let mut file = b"FORM".to_vec();
        file.extend_from_slice(&(body.len() as u32).to_be_bytes());
        file.extend_from_slice(&body);
        std::fs::write(d.join("t.aiff"), file).unwrap();
        let (l, r, rate) = decode(&d.join("t.aiff")).unwrap();
        assert_eq!(rate, 44100);
        assert_eq!(l.len(), 4);
        assert!((l[1] - 0.5).abs() < 1e-4 && l == r, "{l:?}");
        let song = folder("aiff-song");
        assert_eq!(add(&song, &d.join("t.aiff"), None).unwrap(), "sounds/t.wav");
        assert_eq!(crate::wav::read(&song.join("sounds/t.wav")).unwrap().0, l);
    }
}
