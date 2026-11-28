//! An instrument: a `.node` file, checked and compiled, with its takes.

use std::path::{Component, Path};

use crate::error::Diag;
use crate::lang::compile::{compile_block, Kind, Program};
use crate::lang::parser::{parse_node, InKind, KnobDecl, TakeDecl};
use crate::lang::vm::Take;

pub const DEFAULT_VOICES: usize = 8;

#[derive(Debug, Clone)]
pub struct NodeDef {
    pub name: String,
    /// As the project names it: "nodes/bass.node".
    pub file: String,
    pub input: Option<InKind>,
    pub knobs: Vec<KnobDecl>,
    pub voices: usize,
    pub takes: Vec<TakeDecl>,
    pub take_data: Vec<Take>,
    pub voice: Option<Program>,
    pub process: Option<Program>,
}

impl NodeDef {
    pub fn plays_notes(&self) -> bool {
        self.voice.is_some()
    }

    pub fn takes_audio(&self) -> bool {
        self.input == Some(InKind::Audio)
    }

    pub fn knob(&self, name: &str) -> Option<usize> {
        self.knobs.iter().position(|k| k.name == name)
    }
}

/// A node from its text. `root` is the project folder, for its takes (none are read when it is
/// `None`, as for an example in the reference).
pub fn compile_node(name: &str, file: &str, src: &str, root: Option<&Path>) -> Result<NodeDef, Diag> {
    let ast = parse_node(src).map_err(|d| d.in_file(file))?;
    let at = |pos: crate::lang::parser::Pos, msg: String| Diag::at(file, pos.line, pos.col, msg);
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
        if ast.voice.is_none() {
            return Err(at(pos, "`in notes` needs a `voice { }`: the code that plays one note".into()));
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
    let voice = ast.voice.as_ref().map(|b| compile_block(Kind::Voice, b, &ast.knobs, &ast.takes, file)).transpose()?;
    let process = ast.process.as_ref().map(|b| compile_block(Kind::Process, b, &ast.knobs, &ast.takes, file)).transpose()?;
    let mut take_data = Vec::new();
    if let Some(root) = root {
        for t in &ast.takes {
            take_data.push(load_take(root, &t.path).map_err(|m| at(t.pos, m))?);
        }
    }
    Ok(NodeDef {
        name: name.to_string(),
        file: file.to_string(),
        input,
        knobs: ast.knobs,
        voices: ast.voices.map(|v| v.0).unwrap_or(DEFAULT_VOICES),
        takes: ast.takes,
        take_data,
        voice,
        process,
    })
}

/// A WAV file inside the project; a mono file gives both sides.
fn load_take(root: &Path, path: &str) -> Result<Take, String> {
    let rel = Path::new(path);
    if rel.is_absolute() || rel.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("`{path}`: takes are files inside the project, named from its folder (as in \"takes/voice.wav\")"));
    }
    let (left, right, rate) = crate::wav::read(&root.join(rel)).map_err(|e| format!("`{path}` {e}"))?;
    Ok(Take { left, right, rate: rate as f64 })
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
        assert!(msg("in notes\nout audio\nprocess {\n out = 0\n}").contains("needs a `voice"));
        assert!(msg("out audio\nvoices 3\nprocess {\n out = 0\n}").contains("there is no `voice`"));
        assert!(msg("out audio").contains("nothing makes sound"));
        assert!(msg("out audio\nprocess {\n out = q\n}").starts_with("nodes/x.node:3:8:"));
        let n = compile_node("x", "nodes/x.node", "in notes\nout audio\nvoice {\n out = sine(age * freq)\n}", None).unwrap();
        assert!(n.plays_notes() && n.voices == DEFAULT_VOICES);
    }

    #[test]
    fn takes_stay_inside_the_project() {
        let src = "in notes\nout audio\ntake t \"../outside.wav\"\nvoice {\n out = t.read(age)\n}";
        let e = compile_node("x", "nodes/x.node", src, Some(Path::new("/tmp"))).unwrap_err();
        assert!(e.message.contains("inside the project"));
    }
}
