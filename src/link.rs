//! The linked file: a terminal in the song's folder, for an AI that has only that file (in a
//! container that shares one folder, say). The AI adds a command at the end of the file, as it
//! would type it in a terminal in the song's folder; the window runs it there and adds what it
//! printed below. The file is the whole state: the n-th answer answers the n-th command, so nothing
//! runs twice, even after the window is opened again.
//!
//! It is not a shell: only the commands an AI needs to read and write a song's files, and the
//! program's own, and only inside the song's folder (no path leaves it).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// An answer is fenced with tildes: files and the reference have fences of backticks.
const ANSWER: &str = "~~~answer";
const END: &str = "~~~";
/// The commands the file takes.
const COMMANDS: [&str; 8] = ["opendaw", "ls", "cat", "rm", "mv", "cp", "mkdir", "pwd"];
/// The program's commands that run through the file (not those that play, or open a window).
const PROGRAM: [&str; 7] = ["check", "render", "measure", "compare", "tool", "reference", "help"];
const LONGEST: Duration = Duration::from_secs(300);
const MOST: usize = 200_000;

/// What the file says at its top, so that an AI needs nothing else.
pub fn header() -> String {
    format!(
        r#"# openDAW: a terminal in a song's folder

This file is linked to the openDAW window that has a song open. Add a command at the end of this file, on a line of its own, as you would type it in a terminal in the song's folder, and save: the window runs it there and adds what it printed below, in a block that starts with `{ANSWER}`. Wait for that before you add the next one. No answer after a few seconds (a render takes longer): the window is closed or the file is not linked; ask the person.

The commands:

    opendaw reference                  how a song's files are written: start here
    ls  /  ls -R  /  ls FOLDER         the song's files
    cat FILE                           a file
    cat > FILE <<'EOF'                 write a file, whole: its lines follow, then a line EOF
    rm FILE  /  mv A B  /  cp A B  /  mkdir FOLDER
    opendaw check .                    what is wrong in the song, if anything (`.` is the song)
    opendaw render .                   the song, as render.wav
    opendaw measure . --notes          the notes heard; `--node bass --note A1`: one instrument alone
    opendaw compare render.wav old.wav where two versions differ
    opendaw help                       every command of the program

Paths are inside the song's folder. The window plays every change to the song's files as soon as it is made.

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

/// The commands in the file not yet answered, in order. A command still being written (its file's
/// text not ended yet) waits.
pub fn pending(text: &str) -> Vec<Asked> {
    let (mut asked, mut answers) = (Vec::new(), 0);
    let (mut in_answer, mut in_code) = (false, false);
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let line = line.trim_end();
        if in_answer {
            in_answer = line != END;
        } else if line.starts_with("```") {
            in_code = !in_code;
        } else if in_code {
            continue;
        } else if line == ANSWER {
            in_answer = true;
            answers += 1;
        } else if is_command(line) {
            let text = match heredoc(line) {
                Some(end) => {
                    let mut body = String::new();
                    let mut ended = false;
                    for l in lines.by_ref() {
                        if l.trim_end() == end {
                            ended = true;
                            break;
                        }
                        body.push_str(l);
                        body.push('\n');
                    }
                    if !ended {
                        break;
                    }
                    Some(body)
                }
                None => None,
            };
            asked.push(Asked { line: line.to_string(), text });
        }
    }
    asked.into_iter().skip(answers).collect()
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
        "opendaw" => program_says(program, song, &w[1..]),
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
fn program_says(program: &Path, song: &Path, args: &[String]) -> Result<String, String> {
    let Some(command) = args.first() else { return Err("`opendaw` and then what? (`opendaw help` lists every command)".into()) };
    if !PROGRAM.contains(&command.as_str()) {
        return Err(format!("`opendaw {command}` is not run here: {} are", PROGRAM.join(", ")));
    }
    for a in &args[1..] {
        if !a.starts_with('-') {
            inside(song, a)?;
        }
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

/// The block that answers a command, as it goes into the file.
pub fn answer(asked: &Asked, said: &str) -> String {
    let said = said.trim_end();
    format!("{ANSWER}\n> {}\n{said}{}{END}\n", asked.line, if said.is_empty() { "" } else { "\n" })
}

/// The window's side of the link: looks at the file now and then, runs what it asks, one command
/// at a time, and adds each answer.
pub struct Follower {
    pub file: PathBuf,
    song: PathBuf,
    program: PathBuf,
    seen: Option<(u64, SystemTime)>,
    running: Option<(Asked, mpsc::Receiver<String>)>,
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
        Ok(Follower { file: file.to_path_buf(), song: song.to_path_buf(), program: program.to_path_buf(), seen: None, running: None })
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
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
            self.seen = None;
            self.add(&answer(&asked, &said))?;
            return Ok(Some(format!("the AI ran `{}`", asked.line)));
        }
        let name = self.file.file_name().unwrap_or_default().to_string_lossy().to_string();
        let meta = std::fs::metadata(&self.file).map_err(|_| format!("{name} is gone: the link ends"))?;
        let now = (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        if self.seen == Some(now) {
            return Ok(None);
        }
        self.seen = Some(now);
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let Some(asked) = pending(&text).into_iter().next() else { return Ok(None) };
        let (tell, done) = mpsc::channel();
        let (program, song, job) = (self.program.clone(), self.song.clone(), asked.clone());
        std::thread::spawn(move || {
            let _ = tell.send(run(&program, &song, &job));
        });
        let line = asked.line.clone();
        self.running = Some((asked, done));
        Ok(Some(format!("the AI asks `{line}`")))
    }

    /// Adds to the end of the file, on a line of its own.
    fn add(&self, text: &str) -> Result<(), String> {
        use std::io::Write;
        let old = std::fs::read(&self.file).unwrap_or_default();
        let gap = if old.is_empty() || old.ends_with(b"\n") { "" } else { "\n" };
        std::fs::OpenOptions::new()
            .append(true)
            .open(&self.file)
            .and_then(|mut f| f.write_all(format!("{gap}{text}").as_bytes()))
            .map_err(|e| format!("{} could not be written: {e}", self.file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(line: &str) -> Asked {
        Asked { line: line.into(), text: None }
    }

    #[test]
    fn the_nth_answer_answers_the_nth_command() {
        let text = format!("{}ls\n{ANSWER}\n> ls\ngraph\n{END}\ncat graph\nopendaw check .\n", header());
        assert_eq!(pending(&text), [asked("cat graph"), asked("opendaw check .")]);
        assert!(pending(&header()).is_empty()); // (its examples are indented)
                                                // An answer holding the reference, fences and all, is one answer.
        let reference = answer(&asked("opendaw reference"), &format!("```\nls\n```\n{}", crate::reference::reference()));
        assert_eq!(pending(&format!("opendaw reference\n{reference}ls\n")), [asked("ls")]);
    }

    #[test]
    fn a_file_written_whole_waits_for_its_end() {
        let start = "cat > nodes/a.node <<'EOF'\nout audio\nls\n";
        assert!(pending(start).is_empty());
        let whole = format!("{start}EOF\nls\n");
        assert_eq!(
            pending(&whole),
            [Asked { line: "cat > nodes/a.node <<'EOF'".into(), text: Some("out audio\nls\n".into()) }, asked("ls")]
        );
    }

    #[test]
    fn words_as_a_terminal_splits_them() {
        assert_eq!(words(r#"opendaw  render . -o "takes/a b.wav""#).unwrap(), ["opendaw", "render", ".", "-o", "takes/a b.wav"]);
        assert_eq!(words("cat 'a b'").unwrap(), ["cat", "a b"]);
        assert!(words(r#"cat "x"#).is_err());
    }

    #[test]
    fn nothing_leaves_the_song() {
        let song = Path::new("/song");
        for outside in ["/etc/passwd", "../other", "takes/../../x", r"C:\x", r"..\x", r"\\server\x", "~/x"] {
            assert!(inside(song, outside).is_err(), "{outside}");
        }
        assert_eq!(inside(song, "nodes/a.node").unwrap(), song.join("nodes/a.node"));
        let program = Path::new("/nowhere");
        for line in ["cat /etc/passwd", "rm ../x", "opendaw render . -o /tmp/x.wav", "opendaw play .", "sh -c ls", "cat > /tmp/x <<EOF"] {
            let a = Asked { line: line.into(), text: Some(String::new()) };
            assert!(run(program, song, &a).starts_with("not run"), "{line}");
        }
    }
}
