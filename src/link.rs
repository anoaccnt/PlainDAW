//! The linked file: how an AI that cannot run the program (in a container that shares only the
//! song's folder, say) runs it through the window. The AI adds a line at the end of `opendaw.md`
//! in the song, as it would type it in a terminal; the window runs it and adds what it printed
//! below. The file is the whole state: what was answered is known from the file itself (the n-th
//! answer is the n-th command's), so nothing is run twice, even across a restart.
//!
//! Only the program's own commands run, and only on the song: a path that leaves the song's folder
//! is refused. The window runs the program a second time to do it (no window, its output caught),
//! one command at a time, in the background.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

/// The linked file's name, in the song's folder.
pub const FILE: &str = "opendaw.md";
/// An answer is fenced with tildes: the reference, an answer too, has fences of backticks.
const ANSWER: &str = "~~~answer";
const END: &str = "~~~";
/// The commands that may be run through the file (not those that play, or open a window).
const ALLOWED: [&str; 7] = ["check", "render", "measure", "compare", "tool", "reference", "help"];
/// A command running longer is stopped.
const LONGEST: Duration = Duration::from_secs(300);
/// An answer longer is cut.
const MOST: usize = 200_000;

/// What the file says at its top, so that an AI needs nothing else.
pub fn header() -> String {
    format!(
        r#"# openDAW, linked

This file is linked to the openDAW window that has this song open. Through it, an AI that cannot run the program itself (in a container that shares only this folder, say) runs it in the window. The song is the folder this file is in: write its files there, and the window plays each one as soon as it is saved.

To run the program, add a line at the end of this file as you would type it in a terminal: `opendaw` and what follows, with paths inside the song (the song itself is `.`), and save. The window runs it and adds what it printed below, in a block that starts with `{ANSWER}`. Wait for that before you add the next line (lines added together run one after another). No answer after a few seconds (a render takes longer): the window is closed or not linked; ask the person.

Start with `opendaw reference`: how the files are written. Then, for example:

    opendaw check .                           what is wrong, if anything
    opendaw render .                          the song, as render.wav
    opendaw measure . --notes                 the notes heard, one after another
    opendaw measure . --node bass --note A1   one instrument alone, on one note
    opendaw compare render.wav before.wav     where two versions differ
    opendaw help                              every command

Only lines that start with `opendaw` (at the start of the line) are run; anything else is left alone.

"#
    )
}

/// The commands in the file not yet answered, in order: a line that starts with `opendaw`, outside
/// a fenced block, is a command; the n-th answer block answers the n-th command.
pub fn pending(text: &str) -> Vec<String> {
    let (mut commands, mut answers) = (Vec::new(), 0);
    let (mut in_answer, mut in_code) = (false, false);
    for line in text.lines() {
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
        } else if line == "opendaw" || line.starts_with("opendaw ") {
            commands.push(line.to_string());
        }
    }
    commands.into_iter().skip(answers).collect()
}

/// A command line in words, as a terminal splits it: on spaces, but not inside double quotes.
pub fn words(line: &str) -> Result<Vec<String>, String> {
    let (mut out, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if quoted {
        return Err("a quote is not closed".into());
    }
    if any {
        out.push(word);
    }
    Ok(out)
}

/// Whether a command may be run: one of the program's own, every path inside the song.
pub fn allowed(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first() else { return Err("`opendaw` and then what? (`opendaw help` lists every command)".into()) };
    if !ALLOWED.contains(&command.as_str()) {
        return Err(format!("`{command}` is not run through the file: {} are", ALLOWED.join(", ")));
    }
    for a in &args[1..] {
        let leaves = Path::new(a).is_absolute()
            || a.starts_with(['/', '\\'])
            || a.get(1..2) == Some(":")
            || a.split(['/', '\\']).any(|part| part == "..");
        if leaves {
            return Err(format!("`{a}` is outside the song: paths here are inside it (the song itself is `.`)"));
        }
    }
    Ok(())
}

/// Runs one line of the file: what it printed, or why it was not run.
pub fn run(program: &Path, song: &Path, line: &str) -> String {
    let args = match words(line) {
        Ok(mut w) => {
            w.remove(0); // (`opendaw`)
            w
        }
        Err(e) => return format!("not run: {e}"),
    };
    if let Err(e) = allowed(&args) {
        return format!("not run: {e}");
    }
    if args[0] == "reference" {
        return crate::reference::reference(); // (the file has said where things are)
    }
    let mut command = crate::platform::quiet(Command::new(program));
    let child = command.args(&args).current_dir(song).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return format!("not run: the program could not be started ({e})"),
    };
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
    let err = err.join().unwrap_or_default();
    if !err.trim().is_empty() {
        if !said.is_empty() && !said.ends_with('\n') {
            said.push('\n');
        }
        said.push_str(&err);
    }
    match status {
        None => said.push_str(&format!("\n(stopped: it ran longer than {} s)", LONGEST.as_secs())),
        Some(s) if !s.success() && said.trim().is_empty() => said.push_str(&format!("(it stopped with code {})", s.code().unwrap_or(-1))),
        _ => {}
    }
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

/// The block that answers a command, as it goes into the file.
pub fn answer(line: &str, said: &str) -> String {
    format!("{ANSWER}\n> {line}\n{}\n{END}\n", said.trim_end())
}

/// The window's side of the link: looks at the file now and then, runs what it asks, one command
/// at a time, and adds each answer.
pub struct Follower {
    pub file: PathBuf,
    song: PathBuf,
    program: PathBuf,
    seen: Option<(u64, SystemTime)>,
    running: Option<(String, mpsc::Receiver<String>)>,
}

impl Follower {
    /// Links the song: its `opendaw.md` is made (saying how it works) if it is not there yet.
    pub fn start(song: &Path, program: &Path) -> Result<Follower, String> {
        let file = song.join(FILE);
        if !file.exists() {
            std::fs::write(&file, header()).map_err(|e| format!("{} could not be written: {e}", file.display()))?;
        }
        Ok(Follower { file, song: song.to_path_buf(), program: program.to_path_buf(), seen: None, running: None })
    }

    /// Whether a command is running.
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// A look at the file: a command that finished is answered, the next one asked is started.
    /// What happened, for the status; an error when the file is gone (the link ends).
    pub fn step(&mut self) -> Result<Option<String>, String> {
        if let Some((line, done)) = &self.running {
            let said = match done.try_recv() {
                Ok(said) => said,
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => "not run: it broke off".to_string(),
            };
            let line = line.clone();
            self.running = None;
            self.seen = None;
            self.add(&answer(&line, &said))?;
            return Ok(Some(format!("the AI ran `{line}`")));
        }
        let meta = std::fs::metadata(&self.file).map_err(|_| format!("{FILE} is gone: the link ends"))?;
        let now = (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        if self.seen == Some(now) {
            return Ok(None);
        }
        self.seen = Some(now);
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        let Some(line) = pending(&text).into_iter().next() else { return Ok(None) };
        let (tell, done) = mpsc::channel();
        let (program, song, asked) = (self.program.clone(), self.song.clone(), line.clone());
        std::thread::spawn(move || {
            let _ = tell.send(run(&program, &song, &asked));
        });
        self.running = Some((line.clone(), done));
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

    fn w(s: &str) -> Vec<String> {
        words(s).unwrap()
    }

    #[test]
    fn the_nth_answer_answers_the_nth_command() {
        let text = format!(
            "{}opendaw check .\n{ANSWER}\n> opendaw check .\nno mistakes\n{END}\nopendaw render .\nopendaw measure . --notes\n",
            header()
        );
        assert_eq!(pending(&text), ["opendaw render .", "opendaw measure . --notes"]);
        // The header's examples are indented, the reference in an answer is fenced: none is a command.
        assert!(pending(&header()).is_empty());
        let reference = answer("opendaw reference", &format!("```\nopendaw check .\n```\n{}", crate::reference::reference()));
        assert_eq!(pending(&format!("opendaw reference\n{reference}opendaw check .\n")), ["opendaw check ."]);
    }

    #[test]
    fn words_as_a_terminal_splits_them() {
        assert_eq!(w(r#"opendaw  render . -o "takes/a b.wav""#), ["opendaw", "render", ".", "-o", "takes/a b.wav"]);
        assert!(words(r#"opendaw render "x"#).is_err());
    }

    #[test]
    fn only_the_programs_commands_and_only_inside_the_song() {
        assert!(allowed(&w("measure . --node bass --notes")).is_ok());
        assert!(allowed(&w("render . -o takes/x.wav")).is_ok());
        assert!(allowed(&w("play .")).is_err());
        assert!(allowed(&w("open .")).is_err());
        assert!(allowed(&[]).is_err());
        for outside in ["/etc/passwd", "../other", "takes/../../x", r"C:\x", r"..\x", r"\\server\x"] {
            assert!(allowed(&["render".into(), ".".into(), "-o".into(), outside.into()]).is_err(), "{outside}");
        }
    }
}
