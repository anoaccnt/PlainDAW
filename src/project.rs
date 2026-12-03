//! A project: a folder holding `graph`, `nodes/*.node`, `score/*.pat` and the sounds.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{did_you_mean, Diag};
use crate::node::{compile_node, NodeDef};
use crate::score::{parse_pattern, Pattern, Verb};

pub const OUT: &str = "out";
pub const CLOCK: &str = "clock";
pub const SONG: &str = "song";

#[derive(Debug, Clone)]
pub struct Edge {
    pub from: String,
    pub to: String,
    /// The side input it goes into (`kick -> comp.key`), or none for the main input.
    pub port: Option<String>,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub nodes: BTreeMap<String, Arc<NodeDef>>,
    pub patterns: BTreeMap<String, Pattern>,
    pub edges: Vec<Edge>,
    /// The text each file was read from (`graph`, `nodes/…`, `score/…`): what the window draws,
    /// and edits.
    pub texts: BTreeMap<String, Arc<str>>,
    /// The recordings `feed` sends into nodes, by their path in the song.
    pub fed: BTreeMap<String, Arc<crate::lang::vm::Sound>>,
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !name.contains("->")
}

/// Every file of a kind in a folder of the project, sorted by name: (name, path as the project says it).
/// Files changed in memory (as the project says each, its new text; none: taken away), read
/// instead of the folder's: what an edit would make, checked before it is written.
pub type Changed = [(String, Option<String>)];

fn files(root: &Path, folder: &str, ext: &str, changed: &Changed, errors: &mut Vec<Diag>) -> Vec<(String, String, PathBuf)> {
    let dir = root.join(folder);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir).map(|e| e.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let in_here = |rel: &str| rel.starts_with(&format!("{folder}/")) && rel.ends_with(&format!(".{ext}"));
    for (rel, text) in changed.iter().filter(|(rel, _)| in_here(rel)) {
        let path = root.join(rel);
        paths.retain(|p| *p != path);
        if text.is_some() {
            paths.push(path);
        }
    }
    let mut out = Vec::new();
    for path in paths {
        let changed_here = changed.iter().any(|(rel, t)| t.is_some() && root.join(rel) == path);
        if path.extension().and_then(|e| e.to_str()) != Some(ext) || !(changed_here || path.is_file()) {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let rel = format!("{folder}/{stem}.{ext}");
        if !valid_name(stem) {
            errors.push(Diag::at(
                &rel,
                0,
                0,
                format!("`{stem}` cannot be a name: use letters, digits, `_` and `-`, starting with a letter"),
            ));
            continue;
        }
        if stem == OUT || stem == CLOCK {
            errors.push(Diag::at(&rel, 0, 0, format!("`{stem}` is the name of something built in: pick another name")));
            continue;
        }
        out.push((stem.to_string(), rel, path));
    }
    out.sort();
    out
}

/// Everything in the folder, checked. Every mistake found is given back, a file's first one each.
pub fn load(root: &Path) -> Result<Project, Vec<Diag>> {
    load_with(root, &[])
}

/// The folder as it would be with some files changed (in memory, nothing written): what an edit
/// would make of it.
pub fn load_with(root: &Path, changed: &Changed) -> Result<Project, Vec<Diag>> {
    let read = |rel: &str, path: &Path| match changed.iter().find(|(r, _)| r == rel) {
        Some((_, Some(text))) => Ok(text.clone()),
        Some((_, None)) => Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
        None => std::fs::read_to_string(path),
    };
    let mut errors = Vec::new();
    if !root.is_dir() {
        return Err(vec![Diag::new(format!("{} is not a project folder", root.display()))]);
    }
    let mut nodes = BTreeMap::new();
    let mut texts: BTreeMap<String, Arc<str>> = BTreeMap::new();
    for (name, rel, path) in files(root, "nodes", "node", changed, &mut errors) {
        match read(&rel, &path) {
            Ok(src) => match compile_node(&name, &rel, &src, Some(root)).inspect(|_| {
                texts.insert(rel.clone(), src.as_str().into());
            }) {
                Ok(node) => {
                    nodes.insert(name, Arc::new(node));
                }
                Err(d) => errors.push(d),
            },
            Err(e) => errors.push(Diag::at(&rel, 0, 0, format!("could not be read: {e}"))),
        }
    }
    let graph = read("graph", &root.join("graph")).ok();
    let mut patterns = BTreeMap::new();
    for (name, rel, path) in files(root, "score", "pat", changed, &mut errors) {
        if nodes.contains_key(&name) {
            errors.push(Diag::at(
                &rel,
                0,
                0,
                format!("`{name}` is the name of a node too (nodes/{name}.node): commands could not tell them apart"),
            ));
            continue;
        }
        match read(&rel, &path) {
            Ok(src) => match parse_pattern(&name, &rel, &src) {
                Ok(p) => {
                    texts.insert(rel.clone(), src.as_str().into());
                    patterns.insert(name, p);
                }
                Err(d) => errors.push(d),
            },
            Err(e) => errors.push(Diag::at(&rel, 0, 0, format!("could not be read: {e}"))),
        }
    }
    let edges = match &graph {
        Some(src) => match parse_graph(src) {
            Ok(e) => e,
            Err(d) => {
                errors.push(d);
                Vec::new()
            }
        },
        None => Vec::new(), // (no graph: nothing is heard, but the project can still be checked)
    };
    if let Some(src) = &graph {
        texts.insert("graph".into(), src.as_str().into());
    }
    let mut project = Project { root: root.to_path_buf(), nodes, patterns, edges, texts, fed: BTreeMap::new() };
    if errors.is_empty() {
        errors.extend(project.check_graph());
        errors.extend(project.check_patterns());
    }
    if errors.is_empty() {
        project.resolve_choices();
    }
    // The recordings fed into nodes, each read once.
    if errors.is_empty() {
        let mut fed = BTreeMap::new();
        for p in project.patterns.values() {
            for ev in &p.events {
                let Verb::Feed { path, path_col, .. } = &ev.verb else { continue };
                if fed.contains_key(path) {
                    continue;
                }
                match crate::node::load_sound(root, path) {
                    Ok(s) => {
                        fed.insert(path.clone(), Arc::new(s));
                    }
                    Err(e) => errors.push(Diag::at(&p.file, ev.line, *path_col, e)),
                }
            }
        }
        project.fed = fed;
    }
    if errors.is_empty() {
        Ok(project)
    } else {
        Err(errors)
    }
}

/// `a -> b -> c` a line: sound goes from left to right. `a -> b.key` sends it into b's side input
/// `key`.
pub fn parse_graph(src: &str) -> Result<Vec<Edge>, Diag> {
    let mut edges = Vec::new();
    for (i, raw) in src.lines().enumerate() {
        let line = match raw.find('#') {
            Some(k) => &raw[..k],
            None => raw,
        };
        if line.trim().is_empty() {
            continue;
        }
        let mut names = Vec::new();
        let mut offset = 0;
        for part in line.split("->") {
            let col = offset + part.len() - part.trim_start().len() + 1;
            let whole = part.trim();
            let (name, port) = match whole.split_once('.') {
                Some((n, p)) => (n.trim(), Some(p.trim())),
                None => (whole, None),
            };
            if name.is_empty() || !valid_name(name) || port.is_some_and(|p| !valid_name(p)) {
                let what = if whole.is_empty() { "a name is missing".to_string() } else { format!("`{whole}` is not a name") };
                return Err(Diag::at("graph", i + 1, col, format!("{what}: a line of the graph is `a -> b`, sound going from a to b")));
            }
            if port.is_some() && names.is_empty() {
                return Err(Diag::at(
                    "graph",
                    i + 1,
                    col,
                    format!("`{whole}` names a side input: it goes after an arrow, where sound goes in (`kick -> {whole}`)"),
                ));
            }
            names.push((name.to_string(), port.map(str::to_string), col));
            offset += part.len() + 2;
        }
        if names.len() < 2 {
            return Err(Diag::at("graph", i + 1, 1, "a line of the graph is `a -> b`, sound going from a to b"));
        }
        for pair in names.windows(2) {
            edges.push(Edge { from: pair[0].0.clone(), to: pair[1].0.clone(), port: pair[1].1.clone(), line: i + 1, col: pair[1].2 });
        }
    }
    Ok(edges)
}

impl Project {
    pub fn names(&self) -> Vec<&str> {
        self.nodes.keys().map(|s| s.as_str()).collect()
    }

    fn check_graph(&self) -> Vec<Diag> {
        let mut errors = Vec::new();
        for e in &self.edges {
            let unknown = |name: &str| {
                let mut all = self.names();
                all.push(OUT);
                format!("there is no node `{name}` (nodes/{name}.node).{}", did_you_mean(name, all))
            };
            if e.from == OUT {
                errors.push(Diag::at("graph", e.line, 1, "`out` is where the sound goes: nothing comes out of it"));
            } else if !self.nodes.contains_key(&e.from) {
                errors.push(Diag::at("graph", e.line, 1, unknown(&e.from)));
            }
            if e.to == OUT {
                if let Some(port) = &e.port {
                    errors.push(Diag::at("graph", e.line, e.col, format!("`out` has no side inputs: `out.{port}` goes nowhere")));
                }
            } else {
                match (self.nodes.get(&e.to), &e.port) {
                    (None, _) => errors.push(Diag::at("graph", e.line, e.col, unknown(&e.to))),
                    (Some(n), None) if !n.takes_audio() => errors.push(Diag::at(
                        "graph",
                        e.line,
                        e.col,
                        format!("`{}` takes no sound: it would need `in audio` (nodes/{}.node)", e.to, e.to),
                    )),
                    (Some(n), Some(port)) if !n.sides.contains(port) => {
                        let has = if n.sides.is_empty() { "it has none".to_string() } else { format!("it has {}", n.sides.join(", ")) };
                        errors.push(Diag::at(
                            "graph",
                            e.line,
                            e.col,
                            format!(
                                "`{}` has no side input `{port}` ({has}): it would need `side {port}` (nodes/{}.node).{}",
                                e.to,
                                e.to,
                                did_you_mean(port, n.sides.iter().map(|s| s.as_str()))
                            ),
                        ));
                    }
                    _ => {}
                }
            }
        }
        errors
    }

    /// Who feeds a node's main input (or `out`).
    pub fn inputs(&self, to: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.edges.iter().filter(|e| e.to == to && e.port.is_none() && seen.insert(e.from.clone())).map(|e| e.from.clone()).collect()
    }

    /// Who feeds a node's side input `port`.
    pub fn side_inputs(&self, to: &str, port: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.edges
            .iter()
            .filter(|e| e.to == to && e.port.as_deref() == Some(port) && seen.insert(e.from.clone()))
            .map(|e| e.from.clone())
            .collect()
    }

    /// Who a node hears, by any input: what must sound before it.
    fn feeders(&self, to: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.edges.iter().filter(|e| e.to == to && seen.insert(e.from.clone())).map(|e| e.from.clone()).collect()
    }

    /// The nodes that are heard at `to` (`out` when `None`), each after those that feed it. Sound
    /// may go round in a circle: the wire that closes it brings what the node it comes from made a
    /// sample before (the order puts that node after).
    pub fn order(&self, to: Option<&str>) -> Vec<String> {
        let target = to.unwrap_or(OUT).to_string();
        let mut order = Vec::new();
        let mut state: HashMap<String, u8> = HashMap::new(); // 1 visiting, 2 done
        fn visit(p: &Project, n: &str, state: &mut HashMap<String, u8>, order: &mut Vec<String>) {
            if state.contains_key(n) {
                return; // (done, or being visited: a circle, closed by this wire)
            }
            state.insert(n.to_string(), 1);
            for i in p.feeders(n) {
                visit(p, &i, state, order);
            }
            state.insert(n.to_string(), 2);
            if n != OUT {
                order.push(n.to_string());
            }
        }
        visit(self, &target, &mut state, &mut order);
        order
    }

    /// Nodes that patterns play but that are not heard: no path in the graph brings their sound to
    /// `out`. Not a mistake (a node can be listened to alone), but most likely one.
    pub fn played_but_not_heard(&self) -> Vec<(String, String)> {
        let heard: HashSet<String> = self.order(None).into_iter().collect();
        let mut out: Vec<(String, String)> = Vec::new();
        for p in self.patterns.values() {
            for ev in &p.events {
                let t = &ev.target;
                if self.nodes.contains_key(t) && !heard.contains(t) && !out.iter().any(|(n, _)| n == t) {
                    out.push((t.clone(), p.file.clone()));
                }
            }
        }
        out.sort();
        out
    }

    /// Each `set` of a knob of choices given the choice's place (checked already).
    fn resolve_choices(&mut self) {
        for p in self.patterns.values_mut() {
            for ev in &mut p.events {
                let Verb::Set { knob, value, choice: Some(c), .. } = &mut ev.verb else { continue };
                let Some(node) = self.nodes.get(&ev.target) else { continue };
                let Some(k) = node.knob(knob) else { continue };
                if let Some(at) = node.knobs[k].choices.iter().position(|x| x == c) {
                    *value = at as f64;
                }
            }
        }
    }

    /// Each command, checked against what it is sent to.
    fn check_patterns(&self) -> Vec<Diag> {
        let mut errors = Vec::new();
        for p in self.patterns.values() {
            if let Err(d) = self.check_labels(p) {
                errors.push(d);
                continue;
            }
            for ev in &p.events {
                if let Err(d) = self.check_event(p, ev) {
                    errors.push(d);
                    break;
                }
            }
            if errors.is_empty() {
                if let Err(d) = self.pattern_length(&p.name, &mut Vec::new()) {
                    errors.push(d);
                }
            }
            if let (Some(length), true) = (p.length, errors.is_empty()) {
                if let Some(ev) = p.events.iter().find(|e| e.time >= length) {
                    errors.push(Diag::at(
                        &p.file,
                        ev.line,
                        ev.col,
                        if ev.time == length {
                            format!("this command is at beat {}, where the pattern ends (its length is {length})", ev.time)
                        } else {
                            format!("this command is at beat {}, past the pattern's length {length}", ev.time)
                        },
                    ));
                }
            }
        }
        errors
    }

    /// The names notes are given in a pattern (`as NAME`): each a name, once, on what a node
    /// plays, and not the name of anything else.
    fn check_labels(&self, p: &Pattern) -> Result<(), Diag> {
        let mut seen: Vec<&str> = Vec::new();
        for ev in &p.events {
            let Some((label, col)) = &ev.label else { continue };
            let err = |msg: String| Diag::at(&p.file, ev.line, *col, msg);
            if !valid_name(label) {
                return Err(err(format!("`{label}` cannot be a name: use letters, digits and `_`, starting with a letter")));
            }
            if self.nodes.contains_key(label) || self.patterns.contains_key(label) || label == CLOCK || label == OUT {
                return Err(err(format!("`{label}` is the name of something else already: commands to it could not tell them apart")));
            }
            if seen.contains(&label.as_str()) {
                return Err(err(format!("`{label}` names two notes in this pattern")));
            }
            if self.patterns.contains_key(&ev.target) {
                return Err(err("`as` names a note, or a voice that `play` starts: a pattern played is not one".into()));
            }
            seen.push(label);
        }
        Ok(())
    }

    fn check_event(&self, p: &Pattern, ev: &crate::score::PatEvent) -> Result<(), Diag> {
        let err = |msg: String| Diag::at(&p.file, ev.line, ev.target_col, msg);
        let t = ev.target.as_str();
        // A command to a note named in this pattern.
        if let Some(named) = p.events.iter().find(|e| e.label.as_ref().is_some_and(|l| l.0 == t)) {
            let node = &self.nodes[&named.target];
            if ev.time < named.time {
                return Err(err(format!("`{t}` starts at beat {}: a command to it comes then or after", named.time)));
            }
            return match &ev.verb {
                Verb::Bend { .. } => Ok(()),
                Verb::Set { beats: true, .. } | Verb::Ramp { beats: true, .. } => {
                    Err(err("a note's own values are numbers, not beats (`beat` is for a node's knob, heard in seconds)".into()))
                }
                Verb::Set { choice: Some(c), .. } => Err(err(format!("a note's own values are numbers, not `{c}`"))),
                Verb::Set { knob: name, value, .. } | Verb::Ramp { knob: name, to: value, .. } => {
                    let Some(k) = node.expr(name) else {
                        let names: Vec<&str> = node.exprs.iter().map(|k| k.name.as_str()).collect();
                        let list = if names.is_empty() {
                            format!("it has none (a node declares them as `expression {name} 0 .. 1 = 0`)")
                        } else {
                            format!("it has {}", names.join(", "))
                        };
                        let knob = if node.knob(name).is_some() {
                            format!(" (`{name}` is a knob of the node: `{} set {name} …` sets it for every note)", named.target)
                        } else {
                            String::new()
                        };
                        return Err(err(format!(
                            "`{t}` is a note of `{}`, which has no per-note value `{name}`: {list}.{knob}{}",
                            named.target,
                            did_you_mean(name, names.iter().copied())
                        )));
                    };
                    let k = &node.exprs[k];
                    let from = if let Verb::Ramp { from, .. } = &ev.verb { *from } else { None };
                    for v in std::iter::once(*value).chain(from) {
                        if v < k.min || v > k.max {
                            return Err(err(format!("`{t}.{name}` goes from {} to {}, not to {v}", k.min, k.max)));
                        }
                    }
                    Ok(())
                }
                _ => Err(err(format!("`{t}` is a note (line {}): it takes `bend`, `set` and `ramp`", named.line))),
            };
        }
        if let Verb::Bend { .. } = ev.verb {
            return Err(err(format!("`bend` moves one note: name it with `as`, as in `0 {t} note C4 as a`, then `1 a bend 2 over 0.5`")));
        }
        if t == CLOCK {
            let bpm_ok = |v: f64| (1.0..=1000.0).contains(&v);
            return match &ev.verb {
                Verb::Tempo { .. } => Ok(()),
                Verb::Ramp { knob, from, to, beats: false, .. } if knob == "tempo" => {
                    if std::iter::once(*to).chain(*from).all(bpm_ok) {
                        Ok(())
                    } else {
                        Err(err("a tempo is from 1 to 1000 beats per minute".into()))
                    }
                }
                _ => Err(err("the clock takes `tempo BPM` and `ramp tempo [FROM] -> TO over BEATS` only".into())),
            };
        }
        if let Verb::Tempo { .. } = ev.verb {
            return Err(err(format!("`tempo` is for the clock: `{} clock tempo …`", ev.time)));
        }
        if self.patterns.contains_key(t) {
            return match ev.verb {
                Verb::Play { from: None, .. } => Ok(()),
                Verb::Play { .. } => Err(err(format!("`{t}` is a pattern: it takes `len`, `transpose` and `vel`, not `from`"))),
                _ => Err(err(format!("`{t}` is a pattern: it can only be played (`{} {t} play`)", ev.time))),
            };
        }
        let Some(node) = self.nodes.get(t) else {
            let mut all: Vec<&str> = self.names();
            all.extend(self.patterns.keys().map(|s| s.as_str()));
            all.push(CLOCK);
            return Err(err(format!("there is no node or pattern `{t}`.{}", did_you_mean(t, all))));
        };
        match &ev.verb {
            Verb::Note { .. } if !node.plays_notes() => Err(err(format!("`{t}` plays no notes: it has no `voice` ({})", node.file))),
            Verb::Feed { .. } if !node.takes_audio() => Err(err(format!(
                "`{t}` takes no sound (`in audio`): `feed` sends a recording into one that does, as an effect ({})",
                node.file
            ))),
            Verb::Play { .. } if !node.plays_notes() => Err(err(format!("`{t}` has no `voice` to play ({})", node.file))),
            Verb::Set { knob, value, beats, .. } | Verb::Ramp { knob, to: value, beats, .. } => {
                let Some(k) = node.knob(knob) else {
                    let names: Vec<&str> = node.knobs.iter().map(|k| k.name.as_str()).collect();
                    let list = if names.is_empty() { "it has none".to_string() } else { format!("it has {}", names.join(", ")) };
                    return Err(err(format!("`{t}` has no knob `{knob}`: {list}.{}", did_you_mean(knob, names.iter().copied()))));
                };
                let k = &node.knobs[k];
                let ramp = matches!(ev.verb, Verb::Ramp { .. });
                let choice = if let Verb::Set { choice, .. } = &ev.verb { choice.as_deref() } else { None };
                if !k.choices.is_empty() {
                    let list = k.choices.join(", ");
                    return match choice {
                        _ if ramp => Err(err(format!(
                            "`{t}.{knob}` is one of {list}: it changes at once, with `set` (a ramp has nothing between them)"
                        ))),
                        _ if *beats => Err(err(format!("`{t}.{knob}` is one of {list}, not a value in beats"))),
                        Some(c) if k.choices.iter().any(|x| x == c) => Ok(()),
                        Some(c) => Err(err(format!(
                            "`{t}.{knob}` is one of {list}, not `{c}`.{}",
                            did_you_mean(c, k.choices.iter().map(|x| x.as_str()))
                        ))),
                        None => Err(err(format!("`{t}.{knob}` is one of {list}, by name: `set {knob} {}`", k.choices[0]))),
                    };
                }
                if let Some(c) = choice {
                    return Err(err(format!("`{t}.{knob}` is a number from {} to {}, not `{c}`", k.min, k.max)));
                }
                if let Some(s) = k.step {
                    if ramp {
                        return Err(err(format!(
                            "`{t}.{knob}` moves in steps of {s}: it changes at once, with `set` (a ramp would glide between them)"
                        )));
                    }
                    if *beats {
                        return Err(err(format!("`{t}.{knob}` moves in steps of {s}, not in beats")));
                    }
                    if (k.min..=k.max).contains(value) && !k.on_step(*value) {
                        return Err(err(format!("`{t}.{knob}` moves in steps of {s} from {}: {value} is between two", k.min)));
                    }
                }
                let from = if let Verb::Ramp { from, .. } = &ev.verb { *from } else { None };
                for v in std::iter::once(*value).chain(from) {
                    // (in beats, the seconds depend on the tempo then: the render says when one is past an end)
                    if *beats && v < 0.0 {
                        return Err(err(format!("`{t}.{knob}`: a value in beats is 0 or more, not {v}")));
                    }
                    if !*beats && (v < k.min || v > k.max) {
                        return Err(err(format!("`{t}.{knob}` goes from {} to {}, not to {v}", k.min, k.max)));
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// A pattern's length in beats: its `length`, else where its last command ends.
    pub fn pattern_length(&self, name: &str, stack: &mut Vec<String>) -> Result<f64, Diag> {
        let p = &self.patterns[name];
        if stack.iter().any(|s| s == name) {
            stack.push(name.to_string());
            return Err(Diag::at(&p.file, 0, 0, format!("patterns play each other in a circle: {}", stack.join(" -> "))));
        }
        stack.push(name.to_string());
        let mut end: f64 = 0.0;
        for ev in &p.events {
            let dur = match &ev.verb {
                Verb::Note { len, .. } => *len,
                Verb::Ramp { over, .. } => *over,
                Verb::Bend { over, .. } => over.unwrap_or(0.0),
                Verb::Play { len, .. } => match (len, self.patterns.contains_key(&ev.target)) {
                    (Some(l), _) => *l,
                    (None, true) => self.pattern_length(&ev.target, stack)?,
                    (None, false) => 0.0,
                },
                _ => 0.0,
            };
            end = end.max(ev.time + dur);
        }
        stack.pop();
        Ok(p.length.unwrap_or(end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_lines() {
        let e = parse_graph("bass -> echo -> out  # the bass\n\nkeys->out\n").unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!((e[1].from.as_str(), e[1].to.as_str(), e[1].col), ("echo", "out", 17));
        assert_eq!(e[2].from, "keys");
        assert!(parse_graph("bass ->").unwrap_err().message.contains("missing"));
        assert!(parse_graph("bass").unwrap_err().message.contains("`a -> b`"));
        assert!(parse_graph("ba ss -> out").unwrap_err().message.contains("not a name"));
        let e = parse_graph("kick -> comp.key\nbass -> comp.key -> out\n").unwrap();
        assert_eq!((e[0].to.as_str(), e[0].port.as_deref()), ("comp", Some("key")));
        assert_eq!((e[2].from.as_str(), e[2].to.as_str(), e[2].port.as_deref()), ("comp", "out", None));
        assert!(parse_graph("comp.key -> out").unwrap_err().message.contains("goes after an arrow"));
        assert!(parse_graph("kick -> comp.").unwrap_err().message.contains("not a name"));
    }
}
