//! The linked file: a terminal in the song's folder, for an AI that has only that file (in a
//! container that shares one folder, say). The AI adds a command at the end of the file, as it
//! would type it in a terminal in the song's folder; the window runs it there and puts what it
//! printed right under it. The file is the whole state: a command with an answer under it is done,
//! so nothing runs twice, even after the window is opened again.
//!
//! It stays short: when the AI adds commands, those answered before are cleared away (it has read
//! them: it wrote after them), and the file is the explanation at its top and the commands at hand.
//!
//! It is not a shell: only the commands an AI needs to read and write a song's files, and the
//! program's own, and only inside the song's folder (no path leaves it).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// An answer is fenced with tildes: files and the reference have fences of backticks.
const ANSWER: &str = "~~~answer";
const END: &str = "~~~";
/// The commands the file takes.
const COMMANDS: [&str; 8] = ["plaindaw", "ls", "cat", "rm", "mv", "cp", "mkdir", "pwd"];
/// The program's commands that run through the file (not those that play, or open a window).
const PROGRAM: [&str; 9] = ["check", "render", "export", "measure", "compare", "tool", "sounds", "reference", "help"];
const LONGEST: Duration = Duration::from_secs(300);
const MOST: usize = 200_000;

/// What the file says at its top, so that an AI needs nothing else.
pub fn header() -> String {
    format!(
        r#"# PlainDAW: a terminal in a song's folder

This file is linked to the PlainDAW window that has a song open. Add a command at the end of this file, on a line of its own, as you would type it in a terminal in the song's folder, and save: the window runs it there and puts what it printed right under it, in a block that starts with `{ANSWER}`. Several commands added together run one after another. Wait for the answers before you add more: when you do, the commands answered before are cleared away, so the file stays short. No answer after a few seconds (a render takes longer): the window is closed or the file is not linked; ask the person.

The commands:

    plaindaw reference                  how a song's files are written: start here
    ls  /  ls -R  /  ls FOLDER          the song's files
    cat FILE                            a file
    cat > FILE <<'EOF'                  write a file, whole: its lines follow, then a line EOF
    rm FILE  /  mv A B  /  cp A B  /  mkdir FOLDER
    plaindaw check .                    what is wrong in the song, if anything (`.` is the song)
    plaindaw render .                   the song, as render.wav
    plaindaw export .                   the song, kept as a sound of its own: sounds/exports/NAME.wav
    plaindaw measure . --notes          the notes heard; `--node bass --note A1`: one instrument alone
    plaindaw compare render.wav old.wav where two versions differ
    plaindaw sounds                     the person's favourite folders and files
    plaindaw sounds find kick 808       sound files (and .node, .pat, .lib) there whose names hold the words
    plaindaw sounds list FOLDER         what a favourite folder holds
    plaindaw measure FILE               hear a sound file: its length, level, pitch, brightness
    plaindaw sounds add . FILE          a sound copied into the song's sounds/, as WAV (a .node, .pat or .lib into its folder)
    plaindaw help                       every command of the program

Paths are inside the song's folder; `plaindaw sounds`, `measure` and `compare` also read the favourite folders and files. The window plays every change to the song's files as soon as it is made. The person changes a few things in the window too (notes, knobs, blocks): an answer ends by saying what they changed since the one before. Read a file again before you write it whole.

"#
    )
}

/// A command in the file: its line, and the text that follows it when it writes a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub line: String,
    pub text: Option<String>,
}

fn is_command(line: &str) -> bool {
    line.split_whitespace().next().is_some_and(|w| COMMANDS.contains(&w)) && !line.starts_with(char::is_whitespace)
}

/// The end word of a `<<` in a line: `cat > a <<'EOF'` → EOF.
fn heredoc(line: &str) -> Option<String> {
    let (_, rest) = line.split_once("<<")?;
    let word = rest.trim().trim_start_matches('-').trim_matches(['\'', '"']).to_string();
    (!word.is_empty()).then_some(word)
}

/// A command in the file: what it asks, its lines as written, its last line, and whether an
/// answer is under it.
struct Item {
    asked: Asked,
    raw: String,
    last: usize,
    answered: bool,
}

/// The commands in the file, in order. A command still being written (its file's text not ended
/// yet) and what follows it are left for later.
fn items(text: &str) -> Vec<Item> {
    let lines: Vec<&str> = text.lines().collect();
    let (mut out, mut i, mut in_code) = (Vec::new(), 0, false);
    while i < lines.len() {
        let line = lines[i].trim_end();
        if line == ANSWER {
            while i < lines.len() && lines[i].trim_end() != END {
                i += 1;
            }
        } else if line.starts_with("```") {
            in_code = !in_code;
        } else if !in_code && is_command(line) {
            let start = i;
            let text = match heredoc(line) {
                Some(end) => {
                    let mut j = i + 1;
                    while j < lines.len() && lines[j].trim_end() != end {
                        j += 1;
                    }
                    if j == lines.len() {
                        break;
                    }
                    let body: String = lines[i + 1..j].iter().map(|l| format!("{l}\n")).collect();
                    i = j; // (its end line)
                    Some(body)
                }
                None => None,
            };
            let answered = lines[i + 1..].iter().find(|l| !l.trim().is_empty()).is_some_and(|l| l.trim_end() == ANSWER);
            let raw: String = lines[start..=i].iter().map(|l| format!("{l}\n")).collect();
            out.push(Item { asked: Asked { line: line.to_string(), text }, raw, last: i, answered });
        }
        i += 1;
    }
    out
}

/// The commands in the file not yet answered, in order.
pub fn pending(text: &str) -> Vec<Asked> {
    items(text).into_iter().filter(|x| !x.answered).map(|x| x.asked).collect()
}

/// The file with the answer put right under its command (the first one not answered that asks
/// it); none when the command is no longer there.
pub fn with_answer(text: &str, asked: &Asked, said: &str) -> Option<String> {
    let item = items(text).into_iter().find(|x| !x.answered && x.asked == *asked)?;
    let lines: Vec<&str> = text.lines().collect();
    let mut out: String = lines[..=item.last].iter().map(|l| format!("{l}\n")).collect();
    out.push_str(&answer(said));
    out.extend(lines[item.last + 1..].iter().map(|l| format!("{l}\n")));
    Some(out)
}

/// The file cleared: the explanation at its top, and the commands not yet answered.
pub fn cleared(text: &str) -> String {
    let mut out = header();
    out.extend(items(text).into_iter().filter(|x| !x.answered).map(|x| x.raw));
    out
}

/// A command line in words, as a terminal splits it: on spaces, but not inside quotes.
pub fn words(line: &str) -> Result<Vec<String>, String> {
    let (mut out, mut word, mut quote, mut any) = (Vec::new(), String::new(), None, false);
    for c in line.chars() {
        match (c, quote) {
            ('"' | '\'', None) => {
                quote = Some(c);
                any = true;
            }
            (c, Some(q)) if c == q => quote = None,
            (c, None) if c.is_whitespace() => {
                if any {
                    out.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            (c, _) => {
                word.push(c);
                any = true;
            }
        }
    }
    if quote.is_some() {
        return Err("a quote is not closed".into());
    }
    if any {
        out.push(word);
    }
    Ok(out)
}

/// A path inside the song, or why not.
fn inside(song: &Path, path: &str) -> Result<PathBuf, String> {
    let leaves = Path::new(path).is_absolute()
        || path.starts_with(['/', '\\', '~'])
        || path.get(1..2) == Some(":")
        || path.split(['/', '\\']).any(|part| part == "..");
    if leaves {
        return Err(format!("`{path}` is outside the song: paths here are inside its folder"));
    }
    Ok(song.join(path))
}

/// Runs one command in the song's folder: what it printed, or why it was not run.
pub fn run(program: &Path, song: &Path, asked: &Asked) -> String {
    let head = asked.line.split("<<").next().unwrap_or_default();
    let mut w = match words(head) {
        Ok(w) => w,
        Err(e) => return format!("not run: {e}"),
    };
    // `cat > a` and `cat >a` alike.
    w = w
        .into_iter()
        .flat_map(
            |x| if x.len() > 1 && x.starts_with('>') && !x.starts_with(">>") { vec![">".into(), x[1..].to_string()] } else { vec![x] },
        )
        .collect();
    let mut said = act(program, song, asked, &w).unwrap_or_else(|e| format!("not run: {e}"));
    if said.len() > MOST {
        let mut cut = MOST;
        while !said.is_char_boundary(cut) {
            cut -= 1;
        }
        said.truncate(cut);
        said.push_str("\n(cut here: the rest is too long for the file)");
    }
    said
}

/// One command, done.
fn act(program: &Path, song: &Path, asked: &Asked, w: &[String]) -> Result<String, String> {
    let paths =
        |w: &[String]| -> Result<Vec<PathBuf>, String> { w.iter().filter(|a| !a.starts_with('-')).map(|a| inside(song, a)).collect() };
    let Some(command) = w.first() else { return Err("which command?".into()) };
    match command.as_str() {
        "plaindaw" => program_says(program, song, &w[1..]),
        "pwd" => Ok("(the song's folder)".into()),
        "ls" => {
            let deep = w.iter().any(|a| a.starts_with('-') && a.contains('R'));
            let mut folders = paths(&w[1..])?;
            if folders.is_empty() {
                folders.push(song.to_path_buf());
            }
            let mut out = String::new();
            for f in folders {
                list(song, &f, deep, &mut out)?;
            }
            Ok(out)
        }
        "cat" if w.get(1).is_some_and(|a| a == ">" || a == ">>") => {
            let Some(text) = &asked.text else { return Err("the text to write comes after `<<'EOF'`, then a line EOF".into()) };
            let to = paths(&w[2..])?.into_iter().next().ok_or("cat > FILE: which file?")?;
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let written = if w[1] == ">>" {
                use std::io::Write;
                std::fs::OpenOptions::new().create(true).append(true).open(&to).and_then(|mut f| f.write_all(text.as_bytes()))
            } else {
                std::fs::write(&to, text)
            };
            written.map_err(|e| e.to_string())?;
            Ok(format!("wrote {} ({} lines)", w[2], text.lines().count()))
        }
        "cat" => {
            let mut out = String::new();
            for p in paths(&w[1..])? {
                let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", rel(song, &p)))?;
                match String::from_utf8(bytes) {
                    Ok(t) => out.push_str(&t),
                    Err(e) => out.push_str(&format!("({}: not text, {} bytes)\n", rel(song, &p), e.into_bytes().len())),
                }
            }
            Ok(out)
        }
        "rm" => {
            for p in paths(&w[1..])? {
                let gone = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
                gone.map_err(|e| format!("{}: {e}", rel(song, &p)))?;
            }
            Ok(String::new())
        }
        "mkdir" => {
            for p in paths(&w[1..])? {
                std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
            }
            Ok(String::new())
        }
        "mv" | "cp" => {
            let p = paths(&w[1..])?;
            let [from, to] = p.as_slice() else { return Err(format!("{} A B: two paths", w[0])) };
            let to = if to.is_dir() { to.join(from.file_name().unwrap_or_default()) } else { to.clone() };
            let done = if w[0] == "mv" { std::fs::rename(from, &to) } else { std::fs::copy(from, &to).map(|_| ()) };
            done.map_err(|e| e.to_string())?;
            Ok(String::new())
        }
        other => Err(format!("`{other}` is not run here")),
    }
}

/// A path in the song as the file shows it: with `/`, on every system (Windows takes it too).
fn rel(song: &Path, p: &Path) -> String {
    p.strip_prefix(song).unwrap_or(p).display().to_string().replace('\\', "/")
}

fn list(song: &Path, dir: &Path, deep: bool, out: &mut String) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", rel(song, dir)))?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        if path.is_dir() {
            out.push_str(&format!("{}/\n", rel(song, &path)));
            if deep {
                list(song, &path, deep, out)?;
            }
        } else {
            out.push_str(&format!("{}\n", rel(song, &path)));
        }
    }
    Ok(())
}

/// The program's own command, run a second time (no window, its output caught) in the song's folder.
/// Whether a program command's paths may be used here: the song's, and the favourite sound
/// folders and files for the commands that only read them (`sounds`, `measure`, `compare`; a
/// sound is copied into this song, nowhere else).
fn paths_allowed(song: &Path, args: &[String], favourites: &crate::sounds::Favourites) -> Result<(), String> {
    let reads = matches!(args.first().map(String::as_str), Some("sounds" | "measure" | "compare"));
    for (k, a) in args.iter().enumerate().skip(1) {
        if a.starts_with('-') {
            continue;
        }
        let the_song = args[0] == "sounds" && args.get(1).is_some_and(|x| x == "add") && k == 2;
        if let Err(e) = inside(song, a) {
            // (a path from elsewhere that is not there: said as such, not as one outside the song)
            if reads && !the_song && !Path::new(a).exists() {
                return Err(format!("there is no `{a}` (`plaindaw sounds` lists the favourites)"));
            }
            if !reads || the_song || !favourites.allows(Path::new(a)) {
                return Err(if reads && !the_song { format!("{e}, or in a favourite folder (`plaindaw sounds` lists them)") } else { e });
            }
        }
    }
    Ok(())
}

fn program_says(program: &Path, song: &Path, args: &[String]) -> Result<String, String> {
    let Some(command) = args.first() else { return Err("`plaindaw` and then what? (`plaindaw help` lists every command)".into()) };
    if !PROGRAM.contains(&command.as_str()) {
        return Err(format!("`plaindaw {command}` is not run here: {} are", PROGRAM.join(", ")));
    }
    if matches!(command.as_str(), "sounds" | "measure" | "compare") {
        paths_allowed(song, args, &crate::sounds::Favourites::here())?;
    } else {
        paths_allowed(song, args, &crate::sounds::Favourites::load(Path::new("")))?;
    }
    if command == "reference" {
        return Ok(crate::reference::reference());
    }
    let child = crate::platform::quiet(Command::new(program))
        .args(args)
        .current_dir(song)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = child.map_err(|e| format!("the program could not be started ({e})"))?;
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).to_string()
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() > LONGEST => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break None,
        }
    };
    let mut said = out.join().unwrap_or_default();
    said.push_str(&err.join().unwrap_or_default());
    match status {
        None => said.push_str(&format!("\n(stopped: it ran longer than {} s)", LONGEST.as_secs())),
        Some(s) if !s.success() && said.trim().is_empty() => said.push_str(&format!("(it stopped with code {})", s.code().unwrap_or(-1))),
        _ => {}
    }
    Ok(said)
}

/// The block that answers a command, as it goes into the file, under it.
fn answer(said: &str) -> String {
    let said = said.trim_end();
    format!("{ANSWER}\n{}\n{END}\n", if said.is_empty() { "(done)" } else { said })
}

/// An answer, with what the person changed in the window since the last (the files it says are
/// not as the AI last read them).
fn with_told(said: String, told: &[String]) -> String {
    if told.is_empty() {
        return said;
    }
    let list: Vec<String> = told.iter().map(|t| format!("- {t}")).collect();
    format!(
        "{}\n\nThe person changed in the window meanwhile (read these files again before writing them):\n{}",
        said.trim_end(),
        list.join("\n")
    )
}

/// The window's side of the link: looks at the file now and then, clears away what was answered
/// when new commands come, runs them one at a time, and puts each answer under its command.
pub struct Follower {
    pub file: PathBuf,
    song: PathBuf,
    program: PathBuf,
    /// The file as last looked at, and as the window last wrote it.
    seen: Option<String>,
    wrote: Option<String>,
    running: Option<(Asked, mpsc::Receiver<String>)>,
    /// The commands run since the window last looked, each with what it printed (for its log).
    pub done: Vec<(String, String)>,
    /// What the person changed in the window since the AI's last answer: said with the next.
    pub told: Vec<String>,
}

impl Follower {
    /// Links a file to the song: made (saying how it works) if it is not there or is empty.
    pub fn start(file: &Path, song: &Path, program: &Path) -> Result<Follower, String> {
        if std::fs::metadata(file).map(|m| m.len() == 0).unwrap_or(true) {
            if let Some(parent) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| format!("{} could not be made: {e}", parent.display()))?;
            }
            std::fs::write(file, header()).map_err(|e| format!("{} could not be written: {e}", file.display()))?;
        }
        let f = Follower {
            file: file.to_path_buf(),
            song: song.to_path_buf(),
            program: program.to_path_buf(),
            seen: None,
            wrote: None,
            running: None,
            done: Vec::new(),
            told: Vec::new(),
        };
        Ok(f)
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    fn name(&self) -> String {
        self.file.file_name().unwrap_or_default().to_string_lossy().to_string()
    }

    fn read(&self) -> Result<String, String> {
        std::fs::read_to_string(&self.file).map_err(|_| format!("{} is gone: the link ends", self.name()))
    }

    /// Writes the file, unless it changed since it was read as `was` (then the next look does it
    /// again, from what is there now).
    fn write(&mut self, was: &str, new: String) -> Result<(), String> {
        if self.read()? != was {
            self.seen = None;
            return Ok(());
        }
        std::fs::write(&self.file, &new).map_err(|e| format!("{} could not be written: {e}", self.file.display()))?;
        self.seen = Some(new.clone());
        self.wrote = Some(new);
        Ok(())
    }

    /// A look at the file: a command that finished is answered, the next one asked is started.
    /// What happened, for the status; an error when the file is gone (the link ends).
    pub fn step(&mut self) -> Result<Option<String>, String> {
        if let Some((asked, done)) = &self.running {
            let said = match done.try_recv() {
                Ok(said) => said,
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => "not run: it broke off".to_string(),
            };
            let asked = asked.clone();
            self.running = None;
            self.done.push((asked.line.clone(), said.clone()));
            let said = with_told(said, &std::mem::take(&mut self.told));
            let text = self.read()?;
            if let Some(new) = with_answer(&text, &asked, &said) {
                self.write(&text, new)?;
            }
            self.seen = None; // (the next command, if any, at once)
            return Ok(Some(format!("the AI ran `{}`", asked.line)));
        }
        let text = self.read()?;
        if self.seen.as_ref() == Some(&text) {
            return Ok(None);
        }
        self.seen = Some(text.clone());
        let Some(asked) = pending(&text).into_iter().next() else { return Ok(None) };
        // New commands from the AI: what was answered before goes.
        if self.wrote.as_ref() != Some(&text) {
            let new = cleared(&text);
            if new != text {
                self.write(&text, new)?;
            }
        }
        let (tell, done) = mpsc::channel();
        let (program, song, job) = (self.program.clone(), self.song.clone(), asked.clone());
        std::thread::spawn(move || {
            let _ = tell.send(run(&program, &song, &job));
        });
        let line = asked.line.clone();
        self.running = Some((asked, done));
        Ok(Some(format!("the AI asks `{line}`")))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_answer_says_what_the_person_changed_meanwhile() {
        assert_eq!(super::with_told("ok\n".into(), &[]), "ok\n");
        let said = super::with_told("ok\n".into(), &["score/a.pat:3: a note added".into()]);
        assert!(said.starts_with("ok\n\nThe person changed") && said.ends_with("- score/a.pat:3: a note added"), "{said}");
    }

    #[test]
    fn favourite_sounds_are_read_and_nothing_else_outside() {
        let d = std::env::temp_dir().join(format!("plaindaw-link-fav-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in ["song", "lib", "private"] {
            std::fs::create_dir_all(d.join(f)).unwrap();
        }
        std::fs::write(d.join("lib/kick.wav"), "").unwrap();
        std::fs::write(d.join("private/secret.wav"), "").unwrap();
        let mut fav = crate::sounds::Favourites::load(&d.join("favourites.txt"));
        fav.set(&d.join("lib"), true).unwrap();
        let song = d.join("song");
        let ok = |args: &[&str]| paths_allowed(&song, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>(), &fav);
        let kick = d.join("lib/kick.wav").display().to_string();
        let secret = d.join("private/secret.wav").display().to_string();
        let lib = d.join("lib").display().to_string();
        assert!(ok(&["sounds", "add", ".", &kick]).is_ok());
        assert!(ok(&["sounds", "add", ".", &kick, "--as", "k"]).is_ok());
        assert!(ok(&["sounds", "list", &lib]).is_ok());
        assert!(ok(&["measure", &kick]).is_ok());
        assert!(ok(&["sounds", "add", ".", &secret]).unwrap_err().contains("favourite"));
        assert!(ok(&["measure", &secret]).is_err());
        assert!(ok(&["sounds", "add", &lib, &kick]).is_err()); // (into a favourite folder: no)
        assert!(ok(&["tool", "normalize", &kick]).is_err()); // (it would write next to it)
        assert!(ok(&["render", ".", "-o", &kick]).is_err());
        // A favourite folder whose name has spaces, quoted as a terminal takes it; one not there.
        std::fs::create_dir_all(d.join("lib/Cinematic Sounds/SFX")).unwrap();
        let spaced = format!("plaindaw sounds list \"{}\"", d.join("lib/Cinematic Sounds/SFX").display());
        let w = words(&spaced).unwrap();
        assert!(paths_allowed(&song, &w[1..], &fav).is_ok(), "{w:?}");
        let gone = format!("plaindaw sounds list \"{}\"", d.join("lib/Cinematic Sounds/NOPE").display());
        let e = paths_allowed(&song, &words(&gone).unwrap()[1..], &fav).unwrap_err();
        assert!(e.starts_with("there is no"), "{e}");
    }

    use super::*;

    fn asked(line: &str) -> Asked {
        Asked { line: line.into(), text: None }
    }

    #[test]
    fn an_answer_goes_under_its_command() {
        let text = format!("{}ls\ncat graph\nplaindaw check .\n", header());
        assert_eq!(pending(&text), [asked("ls"), asked("cat graph"), asked("plaindaw check .")]);
        assert!(pending(&header()).is_empty()); // (its examples are indented)
        let one = with_answer(&text, &asked("ls"), "graph\nnodes/\n").unwrap();
        assert!(one.ends_with(&format!("ls\n{ANSWER}\ngraph\nnodes/\n{END}\ncat graph\nplaindaw check .\n")), "{one}");
        assert_eq!(pending(&one), [asked("cat graph"), asked("plaindaw check .")]);
        // An answer holding the reference, fences, commands and all, is one answer.
        let two = with_answer(&one, &asked("cat graph"), &format!("```\nls\n```\n{}", crate::reference::reference())).unwrap();
        assert_eq!(pending(&two), [asked("plaindaw check .")]);
        assert_eq!(with_answer(&two, &asked("rm x"), ""), None);
    }

    #[test]
    fn what_was_answered_is_cleared_away() {
        let text = format!("{}ls\n{ANSWER}\ngraph\n{END}\nnotes the AI kept\ncat graph\n", header());
        assert_eq!(cleared(&text), format!("{}cat graph\n", header()));
        assert_eq!(cleared(&header()), header());
    }

    #[test]
    fn a_file_written_whole_waits_for_its_end() {
        let start = "cat > nodes/a.node <<'EOF'\nout audio\nls\n";
        assert!(pending(start).is_empty());
        let whole = format!("{start}EOF\nls\n");
        let write = Asked { line: "cat > nodes/a.node <<'EOF'".into(), text: Some("out audio\nls\n".into()) };
        assert_eq!(pending(&whole), [write.clone(), asked("ls")]);
        let answered = with_answer(&whole, &write, "wrote nodes/a.node (2 lines)").unwrap();
        assert!(answered.contains(&format!("EOF\n{ANSWER}\nwrote")), "{answered}");
        assert_eq!(cleared(&answered), format!("{}ls\n", header()));
        let empty = "cat > a <<EOF\nEOF\n";
        assert_eq!(pending(empty), [Asked { line: "cat > a <<EOF".into(), text: Some(String::new()) }]);
    }

    #[test]
    fn words_as_a_terminal_splits_them() {
        assert_eq!(words(r#"plaindaw  render . -o "sounds/a b.wav""#).unwrap(), ["plaindaw", "render", ".", "-o", "sounds/a b.wav"]);
        assert_eq!(words("cat 'a b'").unwrap(), ["cat", "a b"]);
        assert!(words(r#"cat "x"#).is_err());
    }

    #[test]
    fn nothing_leaves_the_song() {
        let song = Path::new("/song");
        for outside in ["/etc/passwd", "../other", "sounds/../../x", r"C:\x", r"..\x", r"\\server\x", "~/x"] {
            assert!(inside(song, outside).is_err(), "{outside}");
        }
        assert_eq!(inside(song, "nodes/a.node").unwrap(), song.join("nodes/a.node"));
        let program = Path::new("/nowhere");
        for line in ["cat /etc/passwd", "rm ../x", "plaindaw render . -o /tmp/x.wav", "plaindaw play .", "sh -c ls", "cat > /tmp/x <<EOF"] {
            let a = Asked { line: line.into(), text: Some(String::new()) };
            assert!(run(program, song, &a).starts_with("not run"), "{line}");
        }
    }
}
