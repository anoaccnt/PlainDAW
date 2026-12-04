//! An instrument: a `.node` file, checked and compiled, with its sounds.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

use crate::error::Diag;

use crate::lang::compile::{check_fns, check_objects, compile_block, Decls, Kind, Program};
use crate::lang::parser::{parse_node, InKind, KnobDecl, NodeAst, Pos, SoundDecl};
use crate::lang::vm::Sound;

pub const DEFAULT_VOICES: usize = 8;

#[derive(Debug, Clone)]
pub struct NodeDef {
    pub name: String,
    /// As the project names it: "nodes/bass.node".
    pub file: String,
    pub input: Option<InKind>,
    pub knobs: Vec<KnobDecl>,
    /// Each note's own values (`expression`).
    pub exprs: Vec<KnobDecl>,
    pub voices: usize,
    /// One note at a time: a note that comes while one is held takes its voice over.
    pub legato: bool,
    /// The side inputs' names, in the order they were declared.
    pub sides: Vec<String>,
    pub sounds: Vec<SoundDecl>,
    /// (shared: a copy of the node in the graph plays the same sound)
    pub sound_data: Arc<Vec<Sound>>,
    pub voice: Option<Program>,
    pub process: Option<Program>,
}

impl NodeDef {
    /// Whether it is given notes: to a `voice`, or held for its sound code.
    pub fn plays_notes(&self) -> bool {
        self.input == Some(InKind::Notes)
    }

    pub fn takes_audio(&self) -> bool {
        self.input == Some(InKind::Audio)
    }

    pub fn knob(&self, name: &str) -> Option<usize> {
        self.knobs.iter().position(|k| k.name == name)
    }

    /// A note's own value, by name.
    pub fn expr(&self, name: &str) -> Option<usize> {
        self.exprs.iter().position(|k| k.name == name)
    }
}

/// A node from its text. `root` is the project folder, for its sounds (none are read when it is
/// `None`, as for an example in the reference).
pub fn compile_node(name: &str, file: &str, src: &str, root: Option<&Path>) -> Result<NodeDef, Diag> {
    let mut ast = parse_node(src).map_err(|d| d.in_file(file))?;
    let at = |pos: crate::lang::parser::Pos, msg: String| Diag::at(file, pos.line, pos.col, msg);
    if let Some((_, pos)) = ast.uses.first() {
        let Some(root) = root else {
            return Err(at(*pos, "`use` reads a file of the project: there is no project here".into()));
        };
        let mut used = Vec::new();
        for (path, pos) in ast.uses.clone() {
            use_library(root, &path, pos, file, &mut ast, &mut used)?;
        }
    }
    if ast.output.is_none() {
        return Err(Diag::at(file, 1, 1, "a node needs `out audio`: every node makes sound"));
    }
    let input = ast.input.map(|(k, _)| k);
    if let Some(block) = &ast.voice {
        if input != Some(InKind::Notes) {
            return Err(at(block.pos, "a `voice` plays notes: the node needs `in notes`".into()));
        }
    }
    if let Some((InKind::Notes, pos)) = ast.input {
        if ast.voice.is_none() && ast.process.is_none() {
            return Err(at(
                pos,
                "`in notes` needs a `voice { }` (the code that plays one note), or sound code that reads the notes held".into(),
            ));
        }
    }
    if let Some((_, pos)) = ast.voices {
        if ast.voice.is_none() {
            return Err(at(pos, "`voices` says how many notes the `voice` plays at once: there is no `voice`".into()));
        }
    }
    if ast.voice.is_none() && ast.process.is_none() {
        return Err(Diag::at(file, 1, 1, "nothing makes sound here: a node needs a `voice { }`, a `process { }`, or both"));
    }
    if let Some(pos) = ast.legato {
        if ast.voice.is_none() {
            return Err(at(pos, "`legato` is how a `voice` takes over the note before: there is no `voice`".into()));
        }
        if let Some((n, vpos)) = ast.voices.filter(|v| v.0 > 1) {
            return Err(at(vpos, format!("`legato` plays one note at a time: `voices {n}` cannot go with it (leave `voices` out)")));
        }
    }
    if let (Some(side), None) = (ast.sides.first(), &ast.process) {
        return Err(at(side.pos, format!("the sound code (`process {{ }}`) hears a side input: `{}` is heard by no one", side.name)));
    }
    if let (Some(e), false) = (ast.exprs.first(), ast.input.is_some_and(|i| i.0 == InKind::Notes)) {
        return Err(at(e.pos, format!("a note's own value belongs to a node given notes (`in notes`): `{}` is read by no one", e.name)));
    }
    let decls = Decls {
        knobs: &ast.knobs,
        exprs: &ast.exprs,
        sounds: &ast.sounds,
        sides: &ast.sides,
        fns: &ast.fns,
        objects: &ast.objects,
        notes: input == Some(InKind::Notes),
    };
    check_fns(decls, file)?;
    check_objects(decls, file)?;
    let mut voice = ast.voice.as_ref().map(|b| compile_block(Kind::Voice, b, decls, file)).transpose()?;
    let mut process = ast.process.as_ref().map(|b| compile_block(Kind::Process, b, decls, file)).transpose()?;
    // To native code, as far as it can be (else interpreted).
    for p in voice.iter_mut().chain(process.iter_mut()) {
        p.native = crate::lang::jit::compile(p);
    }
    let mut sound_data = Vec::new();
    if let Some(root) = root {
        for t in &ast.sounds {
            for path in &t.paths {
                sound_data.push(load_sound(root, path).map_err(|m| at(t.pos, m))?);
            }
        }
    }
    Ok(NodeDef {
        name: name.to_string(),
        file: file.to_string(),
        input,
        knobs: ast.knobs,
        exprs: ast.exprs,
        voices: if ast.legato.is_some() { 1 } else { ast.voices.map(|v| v.0).unwrap_or(DEFAULT_VOICES) },
        legato: ast.legato.is_some(),
        sides: ast.sides.iter().map(|s| s.name.clone()).collect(),
        sounds: ast.sounds,
        sound_data: Arc::new(sound_data),
        voice,
        process,
    })
}

/// A library (`use "lib/reverb.lib"`, said at `pos` in `by`): its functions and objects become the
/// node's, and the libraries it uses too, each once.
fn use_library(root: &Path, path: &str, pos: Pos, by: &str, node: &mut NodeAst, used: &mut Vec<String>) -> Result<(), Diag> {
    let at = |m: String| Diag::at(by, pos.line, pos.col, m);
    let rel = Path::new(path);
    if rel.is_absolute() || rel.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(at(format!("`{path}`: a library is a file inside the project, named from its folder (as in \"lib/reverb.lib\")")));
    }
    if used.iter().any(|u| u == path) {
        return Ok(());
    }
    used.push(path.to_string());
    let src = std::fs::read_to_string(root.join(rel)).map_err(|e| at(format!("`{path}` could not be read: {e}")))?;
    let lib = parse_node(&src).map_err(|d| d.in_file(path))?;
    let not_here = [
        ("in", lib.input.map(|i| i.1)),
        ("out", lib.output),
        ("knob", lib.knobs.first().map(|k| k.pos)),
        ("expression", lib.exprs.first().map(|k| k.pos)),
        ("voices", lib.voices.map(|v| v.1)),
        ("sound", lib.sounds.first().map(|t| t.pos)),
        ("side", lib.sides.first().map(|s| s.pos)),
        ("legato", lib.legato),
        ("voice", lib.voice.as_ref().map(|b| b.pos)),
        ("process", lib.process.as_ref().map(|b| b.pos)),
    ];
    if let Some((word, Some(p))) = not_here.iter().find(|w| w.1.is_some()) {
        return Err(Diag::at(path, p.line, p.col, format!("a library holds `fn`s and `object`s (and `use`s): `{word}` belongs in a node")));
    }
    for f in lib.fns {
        if let Some(other) = node.fns.iter().find(|g| g.name == f.name) {
            let there = other.file.as_deref().unwrap_or(by);
            return Err(Diag::at(path, f.pos.line, f.pos.col, format!("function `{}` is declared in {there} too", f.name)));
        }
        node.fns.push(crate::lang::parser::FnDecl { file: Some(path.to_string()), ..f });
    }
    for o in lib.objects {
        if let Some(other) = node.objects.iter().find(|g| g.name == o.name) {
            let there = other.file.as_deref().unwrap_or(by);
            return Err(Diag::at(path, o.pos.line, o.pos.col, format!("object `{}` is declared in {there} too", o.name)));
        }
        node.objects.push(crate::lang::parser::ObjectDecl { file: Some(path.to_string()), ..o });
    }
    for (inner, p) in lib.uses {
        use_library(root, &inner, p, path, node, used)?;
    }
    Ok(())
}

/// A sound file read: where, its length and when it last changed, and its samples while a song
/// still uses them.
struct Kept {
    full: PathBuf,
    len: u64,
    changed: SystemTime,
    left: Weak<Vec<f32>>,
    right: Weak<Vec<f32>>,
    rate: f64,
}

/// The sound files read. The song is read again at every change of one of its files: a sound file
/// that has not changed since (its length, its time) gives the samples already read, instead of
/// being read again (a sampled instrument's hundreds of megabytes, every time).
static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// A WAV file inside the project; a mono file gives both sides.
pub(crate) fn load_sound(root: &Path, path: &str) -> Result<Sound, String> {
    let rel = Path::new(path);
    if rel.is_absolute() || rel.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("`{path}`: sounds are files inside the project, named from its folder (as in \"sounds/voice.wav\")"));
    }
    let full = root.join(rel);
    let stamp = std::fs::metadata(&full).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
    if let Some((len, changed)) = stamp {
        let kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = kept.iter().find(|k| k.full == full && k.len == len && k.changed == changed) {
            if let (Some(left), Some(right)) = (k.left.upgrade(), k.right.upgrade()) {
                return Ok(Sound { left, right, rate: k.rate });
            }
        }
    }
    let (left, right, rate) = crate::wav::read(&full).map_err(|e| format!("`{path}` {e}"))?;
    let sound = Sound { left: Arc::new(left), right: Arc::new(right), rate: rate as f64 };
    if let Some((len, changed)) = stamp {
        let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        // (what no song uses any more, and what this file was before, let go)
        kept.retain(|k| k.left.strong_count() > 0 && k.full != full);
        kept.push(Kept { full, len, changed, left: Arc::downgrade(&sound.left), right: Arc::downgrade(&sound.right), rate: sound.rate });
    }
    Ok(sound)
}

/// A WAV file's sides (a mono file gives both) and its rate.
pub fn read_wav(full: &Path) -> Result<(Vec<f32>, Vec<f32>, u32), String> {
    let mut reader = hound::WavReader::open(full).map_err(|e| format!("could not be read as a WAV file: {e}"))?;
    let spec = reader.spec();
    let samples: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let scale = 1.0 / (1u64 << (spec.bits_per_sample - 1)) as f32;
            reader.samples::<i32>().map(|s| s.map(|v| v as f32 * scale)).collect::<Result<_, _>>()
        }
    }
    .map_err(|e| format!("is damaged: {e}"))?;
    let channels = spec.channels.max(1) as usize;
    let frames = samples.len() / channels;
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for f in 0..frames {
        left.push(samples[f * channels]);
        right.push(samples[f * channels + if channels > 1 { 1 } else { 0 }]);
    }
    Ok((left, right, spec.sample_rate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_node_must_fit() {
        let msg = |src: &str| compile_node("x", "nodes/x.node", src, None).unwrap_err().to_string();
        assert!(msg("process {\n out = 0\n}").contains("needs `out audio`"));
        assert!(msg("out audio\nvoice {\n out = 0\n}").contains("needs `in notes`"));
        assert!(msg("in notes\nout audio").contains("needs a `voice"));
        assert!(msg("out audio\nvoices 3\nprocess {\n out = 0\n}").contains("there is no `voice`"));
        assert!(msg("out audio").contains("nothing makes sound"));
        assert!(msg("out audio\nprocess {\n out = q\n}").starts_with("nodes/x.node:3:8:"));
        assert!(msg("out audio\nlegato\nprocess {\n out = 0\n}").contains("there is no `voice`"));
        assert!(msg("in notes\nout audio\nlegato\nvoices 4\nvoice {\n out = 0\n}").contains("cannot go with it"));
        assert!(msg("in notes\nout audio\nside key\nvoice {\n out = 0\n}").contains("heard by no one"));
        let n = compile_node("x", "nodes/x.node", "in notes\nout audio\nlegato\nvoice {\n out = 0\n}", None).unwrap();
        assert!(n.legato && n.voices == 1);
        let n = compile_node("x", "nodes/x.node", "in notes\nout audio\nvoice {\n out = sine(age * freq)\n}", None).unwrap();
        assert!(n.plays_notes() && n.voices == DEFAULT_VOICES);
    }

    #[test]
    fn a_sound_file_is_read_again_only_when_it_changes() {
        let dir = std::env::temp_dir().join(format!("plaindaw-sound-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sounds")).unwrap();
        let write = |frames: usize| {
            let spec = hound::WavSpec { channels: 1, sample_rate: 48000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
            let mut w = hound::WavWriter::create(dir.join("sounds/a.wav"), spec).unwrap();
            for i in 0..frames {
                w.write_sample((i % 100) as i16 * 100).unwrap();
            }
            w.finalize().unwrap();
        };
        write(1000);
        let a = load_sound(&dir, "sounds/a.wav").unwrap();
        let b = load_sound(&dir, "sounds/a.wav").unwrap();
        assert!(Arc::ptr_eq(&a.left, &b.left) && Arc::ptr_eq(&a.right, &b.right));
        write(1200);
        let c = load_sound(&dir, "sounds/a.wav").unwrap();
        assert!(!Arc::ptr_eq(&a.left, &c.left));
        assert_eq!(c.left.len(), 1200);
        // (used by no song any more: let go, and read again)
        drop((a, b, c));
        assert!(KEPT.lock().unwrap().iter().all(|k| k.full != dir.join("sounds/a.wav") || k.left.strong_count() == 0));
        assert_eq!(load_sound(&dir, "sounds/a.wav").unwrap().left.len(), 1200);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sounds_stay_inside_the_project() {
        let src = "in notes\nout audio\nsound t \"../outside.wav\"\nvoice {\n out = t.read(age)\n}";
        let e = compile_node("x", "nodes/x.node", src, Some(Path::new("/tmp"))).unwrap_err();
        assert!(e.message.contains("inside the project"));
    }
}
