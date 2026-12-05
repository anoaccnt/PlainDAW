//! The `plaindaw` program: check, render and measure a project folder.

// `!(a < b)` is meant: it is also true when a value is not a number.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use plaindaw::engine::Rendered;
use plaindaw::engine::{render_with_cost, Request, Song, DEFAULT_RATE};
use plaindaw::listen;
use plaindaw::measure::measure;
use plaindaw::player::{self, Event, OutputKind, Player, Range};
use plaindaw::score::parse_pitch;
use plaindaw::timeline::Start;
use plaindaw::{project, reference, starter, wav};

const USAGE: &str = "plaindaw: a minimal, AI-friendly DAW

  plaindaw                   (or a double-click) the window: your songs, a new one, any folder

  plaindaw open FOLDER       the window: the project's files drawn, live, and played
                             (--play to start at once; --screenshot FILE.png draws it to a file;
                             --code or --view: every panel on its file as code, or drawn;
                             --page song|files: the page it opens on;
                             --link FILE: link a file, an AI's terminal in the song's folder;
                             --theme soft|soft-dark|soft-light|sharp|sharp-dark|sharp-light)
  plaindaw new FOLDER        a starter project
  plaindaw check FOLDER      what is wrong in it, if anything
  plaindaw render FOLDER     the song as a WAV file (FOLDER/render.wav)
  plaindaw export FOLDER NAME  the song as a sound of the song's own: sounds/exports/NAME.wav
                             (a name used before: replaced)
  plaindaw measure FOLDER    numbers about the sound: length, level, pitch, brightness
  plaindaw compare A B       where two versions differ (each a project folder or a WAV file)
  plaindaw play FOLDER       the song through the sound card (Ctrl+C stops)
  plaindaw devices           the sound card outputs there are, and the MIDI inputs
  plaindaw tool NAME FILE    an edit done once: normalize, reverse, cut, remove, silence, fade, gain or
                             mix sounds;
                             quantize a pattern
  plaindaw sounds            the favourite folders and files (the window's browser): list, find,
                             hear (measure), copy one into a song (a sound, or a .node, .pat, .lib)
  plaindaw reference [FOLDER] how the files are written, and where this program and the song are

render and measure also take (export: --bits, --rate):
  --pattern NAME   a pattern instead of the song
  --tempo BPM      the tempo until the first tempo command (120 if not said): a pattern played
                   alone at the song's tempo
  --node NAME      only that node's sound
  --note PITCH     with --node: that node alone, playing one note (--len BEATS, --vel V)
  -o FILE          where the WAV goes (render)
  --bits 16|24|32  the WAV's samples (32-bit float if not said)
  --rate HZ        samples per second (48000 if not said)
  --json           measures as JSON (measure)
  --over BEATS     measure: a row for each stretch of that many beats
  --notes          measure: the notes heard, one after another
  --partials       measure: the strongest frequencies, from where it is loudest
  --decay          measure: when it is loudest, and how long it takes to fall 20, 40, 60 dB
  --bands          measure: its energy in each octave band
  --samples FROM TO  measure: the samples from FROM to TO seconds, as numbers

tools:
  plaindaw tool normalize SOUND.wav [--peak DB] [-o OUT.wav]    the loudest sample to DB (-1 if not said)
  plaindaw tool reverse SOUND.wav [-o OUT.wav]                  backwards
  plaindaw tool cut SOUND.wav --from SECONDS [--to SECONDS] [-o OUT.wav]      keep that part
  plaindaw tool remove SOUND.wav --from SECONDS --to SECONDS [-o OUT.wav]    take that part out
  plaindaw tool fade SOUND.wav [--in SECONDS] [--out SECONDS] [-o OUT.wav]    from silence, to silence
  plaindaw tool gain SOUND.wav --db DB [-o OUT.wav]                           louder, or quieter
  plaindaw tool silence SOUND.wav --from SECONDS --to SECONDS [-o OUT.wav]   that part silent, the rest in place
  plaindaw tool mix A.wav B.wav … [--at SECONDS…] -o OUT.wav                 added together, each from its start
  plaindaw tool quantize PATTERN.pat --grid BEATS [--strength 0..1]   times to the grid, in place
  (a new sound goes next to the old one, as NAME-normalized.wav and so on, as 32-bit float)

play also takes:
  --from BEAT      start there (the knobs as the commands before it left them)
  --to BEAT        stop there (the end of the music if not said)
  --loop           from --from to --to, again and again
  --watch          play again when a file changes, from the beat it was at
  --device NAME    an output by name (see `plaindaw devices`)
  --null           play nowhere, at the speed of a sound card
";

struct Options {
    folder: PathBuf,
    output: Option<PathBuf>,
    pattern: Option<String>,
    /// The tempo before the first tempo command.
    tempo: Option<f64>,
    node: Option<String>,
    note: Option<f64>,
    len: f64,
    vel: f64,
    bits: u16,
    rate: u32,
    json: bool,
    from: f64,
    to: Option<f64>,
    looping: bool,
    watch: bool,
    device: Option<String>,
    null: bool,
    /// Interpret the instruments' code instead of running it compiled (the same sound, slower).
    interpret: bool,
    over: Option<f64>,
    notes: bool,
    partials: bool,
    decay: bool,
    bands: bool,
    samples: Option<(f64, f64)>,
    other: Option<PathBuf>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        folder: PathBuf::new(),
        output: None,
        pattern: None,
        tempo: None,
        node: None,
        note: None,
        len: 1.0,
        vel: 0.8,
        bits: 32,
        rate: DEFAULT_RATE,
        json: false,
        from: 0.0,
        to: None,
        looping: false,
        watch: false,
        device: None,
        null: false,
        interpret: false,
        over: None,
        notes: false,
        partials: false,
        decay: false,
        bands: false,
        samples: None,
        other: None,
    };
    let mut folder = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut value = || -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| format!("`{a}` needs a value"))
        };
        let number = |s: String, what: &str| s.parse::<f64>().map_err(|_| format!("{what} is a number, not `{s}`"));
        match a {
            "-o" | "--output" => o.output = Some(PathBuf::from(value()?)),
            "--pattern" => o.pattern = Some(value()?),
            "--tempo" => {
                let v = number(value()?, "--tempo")?;
                if !(1.0..=1000.0).contains(&v) {
                    return Err("--tempo is from 1 to 1000 beats per minute".into());
                }
                o.tempo = Some(v);
            }
            "--node" => o.node = Some(value()?),
            "--note" => {
                let v = value()?;
                o.note = Some(parse_pitch(&v).ok_or_else(|| format!("`{v}` is not a pitch: a note name (C4, F#2) or a number"))?);
            }
            "--len" => o.len = number(value()?, "--len")?,
            "--vel" => o.vel = number(value()?, "--vel")?,
            "--bits" => {
                o.bits = match value()?.as_str() {
                    "16" => 16,
                    "24" => 24,
                    "32" => 32,
                    other => return Err(format!("--bits is 16, 24 or 32, not `{other}`")),
                }
            }
            "--rate" => {
                let v = number(value()?, "--rate")?;
                if !(8000.0..=384000.0).contains(&v) || v.fract() != 0.0 {
                    return Err("--rate is a whole number from 8000 to 384000".into());
                }
                o.rate = v as u32;
            }
            "--json" => o.json = true,
            "--from" => o.from = number(value()?, "--from")?,
            "--to" => o.to = Some(number(value()?, "--to")?),
            "--loop" => o.looping = true,
            "--watch" => o.watch = true,
            "--device" => o.device = Some(value()?),
            "--null" => o.null = true,
            "--interpret" => o.interpret = true,
            "--over" => {
                let v = number(value()?, "--over")?;
                if !(v > 0.0) {
                    return Err("--over is more than 0 beats".into());
                }
                o.over = Some(v);
            }
            "--notes" => o.notes = true,
            "--partials" => o.partials = true,
            "--decay" => o.decay = true,
            "--bands" => o.bands = true,
            "--samples" => {
                let from = number(value()?, "--samples FROM")?;
                let to = number(value()?, "--samples TO")?;
                o.samples = Some((from, to));
            }
            _ if a.starts_with('-') => return Err(format!("`{a}` is not an option (see `plaindaw help`)")),
            _ if folder.is_none() => folder = Some(PathBuf::from(a)),
            _ if o.other.is_none() => o.other = Some(PathBuf::from(a)),
            _ => return Err(format!("`{a}`: one folder at a time")),
        }
        i += 1;
    }
    o.folder = folder.ok_or("which project folder?")?;
    if o.note.is_some() && o.node.is_none() {
        return Err("--note plays one node: say which with --node".into());
    }
    if o.note.is_some() && o.pattern.is_some() {
        return Err("--note plays one note, --pattern a pattern: one or the other".into());
    }
    if !(o.len > 0.0) || !(0.0..=1.0).contains(&o.vel) {
        return Err("--len is more than 0 beats, --vel from 0 to 1".into());
    }
    if !(o.from >= 0.0) || o.to.is_some_and(|t| !(t > o.from)) {
        return Err("--from is 0 or more beats, and --to after it".into());
    }
    Ok(o)
}

/// The name an export is given (its file, in sounds/exports/): a plain one.
fn export_name(name: Option<&Path>) -> Result<String, String> {
    let Some(name) = name else {
        return Err("plaindaw export FOLDER NAME: the song's folder, then a name for the export (sounds/exports/NAME.wav)".into());
    };
    let n = name.to_string_lossy();
    let n = n.trim_end_matches(".wav");
    if n.is_empty() || n.contains(['/', '\\']) || n.starts_with('.') {
        return Err(format!("`{n}` cannot name an export: a plain name, as `chorus-take-2`"));
    }
    let n = plaindaw::sounds::sound_name(n);
    if n == "render" {
        return Err("render.wav is the scratch render, which the window passes over: another name".into());
    }
    Ok(n)
}

/// A sound written into the song: whole, or not at all (its samples go next to it first, under a
/// name the window passes over, then take its place), so nothing reads half of it.
fn export(out: &Path, r: &Rendered, bits: u16) -> Result<u64, plaindaw::error::Diag> {
    let fail = |e: std::io::Error| plaindaw::error::Diag::new(format!("{} could not be written: {e}", out.display()));
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let name = out.file_name().unwrap_or_default().to_string_lossy();
    let temp = out.with_file_name(format!(".{name}.{}.new", std::process::id()));
    let clipped = wav::write(&temp, r, bits).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })?;
    std::fs::rename(&temp, out).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        fail(e)
    })?;
    Ok(clipped)
}

fn load(folder: &Path) -> Result<project::Project, ExitCode> {
    project::load(folder).map_err(|errors| {
        for e in &errors {
            eprintln!("{e}");
        }
        eprintln!("{} mistake{} in {}", errors.len(), if errors.len() == 1 { "" } else { "s" }, folder.display());
        ExitCode::from(1)
    })
}

fn request(o: &Options) -> Request {
    let start = match (o.note, &o.node, &o.pattern) {
        (Some(pitch), Some(node), _) => Start::Note { node: node.clone(), pitch, vel: o.vel, len: o.len },
        (_, _, p) => Start::Pattern { name: p.clone().unwrap_or_else(|| plaindaw::project::SONG.to_string()), tempo: o.tempo },
    };
    let tap = if o.note.is_none() { o.node.clone() } else { None };
    Request { start, tap, rate: o.rate, interpret: o.interpret, ..Request::default() }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        // Started with nothing to do (a double-click): the window, on its start page. Without a
        // desktop to show it on, what the program can do.
        if !plaindaw::platform::has_display() {
            print!("{USAGE}");
            return ExitCode::from(2);
        }
        plaindaw::platform::let_go_of_own_console();
        return match plaindaw::window::open(plaindaw::window::Options::default()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("the window could not open: {e}");
                print!("{USAGE}");
                ExitCode::from(1)
            }
        };
    };
    let rest = &args[1..];
    let usage = |e: String| {
        eprintln!("{e}");
        ExitCode::from(2)
    };
    match command.as_str() {
        "help" | "-h" | "--help" => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        "reference" => {
            let song = rest.first().map(Path::new);
            if song.is_some_and(|s| !s.is_dir()) {
                return usage(format!("{} is not a project folder", rest[0]));
            }
            print!("{}", reference::for_ai(song));
            ExitCode::SUCCESS
        }
        "new" => {
            let Some(folder) = rest.first() else { return usage("plaindaw new FOLDER: where should the project go?".into()) };
            let folder = Path::new(folder);
            match starter::write(folder) {
                Ok(()) => {
                    println!("a new project in {}: try `plaindaw render {}`", folder.display(), folder.display());
                    ExitCode::SUCCESS
                }
                Err(e) => usage(e),
            }
        }
        "check" => {
            let o = match options(rest) {
                Ok(o) => o,
                Err(e) => return usage(e),
            };
            let p = match load(&o.folder) {
                Ok(p) => p,
                Err(code) => return code,
            };
            match plaindaw::timeline::build(&p, &Start::default(), o.rate as f64) {
                Ok(t) => println!(
                    "no mistakes: {} node{}, {} pattern{}; the song is {} beats ({:.2} s before its tail)",
                    p.nodes.len(),
                    if p.nodes.len() == 1 { "" } else { "s" },
                    p.patterns.len(),
                    if p.patterns.len() == 1 { "" } else { "s" },
                    t.end_beat,
                    t.end_frame as f64 / o.rate as f64
                ),
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(1);
                }
            }
            for (node, file) in p.played_but_not_heard() {
                println!(
                    "note: `{node}` is played ({file}) but not heard: no line of the graph brings its sound to `out` (as `{node} -> out`)"
                );
            }
            ExitCode::SUCCESS
        }
        "render" | "measure" | "export" => {
            let o = match options(rest) {
                Ok(o) => o,
                Err(e) => return usage(e),
            };
            let exported = if command == "export" {
                if o.output.is_some() || o.pattern.is_some() || o.node.is_some() {
                    return usage(
                        "export saves the whole song in sounds/exports/: a part, or another place, is `plaindaw render … -o FILE.wav`"
                            .into(),
                    );
                }
                match export_name(o.other.as_deref()) {
                    Ok(name) => Some(format!("sounds/exports/{name}.wav")),
                    Err(e) => return usage(e),
                }
            } else {
                if let Some(extra) = &o.other {
                    return usage(format!("`{}`: one folder at a time", extra.display()));
                }
                None
            };
            // (a sound file is measured as it is: there is nothing to render)
            let from_file = command == "measure" && o.folder.is_file();
            if from_file && (o.node.is_some() || o.pattern.is_some() || o.note.is_some()) {
                return usage("a WAV file has no nodes or patterns: --node, --pattern and --note are for a project".into());
            }
            let (rendered, cost) = if from_file {
                match sound_of(&o.folder, &o) {
                    Ok(r) => (r, None),
                    Err(code) => return code,
                }
            } else {
                let p = match load(&o.folder) {
                    Ok(p) => p,
                    Err(code) => return code,
                };
                match render_with_cost(&p, &request(&o)) {
                    Ok((r, c)) => (r, Some(c)),
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::from(1);
                    }
                }
            };
            for w in &rendered.warnings {
                eprintln!("warning: {w}");
            }
            if command == "measure" && (o.partials || o.decay || o.bands || o.samples.is_some()) {
                use plaindaw::analyse;
                if o.partials {
                    println!("{}", if o.json { analyse::partials_json(&rendered) } else { analyse::partials_text(&rendered) });
                }
                if o.decay {
                    println!("{}", if o.json { analyse::decay_json(&rendered) } else { analyse::decay_text(&rendered) });
                }
                if o.bands {
                    println!("{}", if o.json { analyse::bands_json(&rendered) } else { analyse::bands_text(&rendered) });
                }
                if let Some((from, to)) = o.samples {
                    match analyse::samples(&rendered, from, to, o.json) {
                        Ok(s) => print!("{s}"),
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(1);
                        }
                    }
                }
                if o.over.is_none() && !o.notes {
                    return ExitCode::SUCCESS;
                }
            }
            if command == "measure" && (o.over.is_some() || o.notes) {
                if let Some(beats) = o.over {
                    let rows = listen::over(&rendered, beats);
                    if o.json {
                        println!("{}", listen::over_json(&rows));
                    } else {
                        print!("{}", listen::over_text(&rows));
                    }
                }
                if o.notes {
                    let heard = listen::notes(&rendered);
                    if o.json {
                        println!("{}", listen::notes_json(&heard));
                    } else {
                        print!("{}", listen::notes_text(&heard));
                    }
                }
                return ExitCode::SUCCESS;
            }
            if command == "measure" {
                let m = measure(&rendered);
                if o.json {
                    let json = m.json();
                    match &cost {
                        Some(cost) => {
                            let per: Vec<String> = cost.nodes.iter().map(|(n, c)| format!("\"{n}\": {c:.4}")).collect();
                            println!(
                                "{}, \"cost\": {{\"total\": {:.4}, \"nodes\": {{{}}}}}}}",
                                &json[..json.len() - 1],
                                cost.total,
                                per.join(", ")
                            );
                        }
                        None => println!("{json}"),
                    }
                } else {
                    print!("{}", m.text());
                    if let Some(cost) = &cost {
                        let nodes: Vec<String> = cost.nodes.iter().map(|(n, c)| format!("{n} {:.1}%", c * 100.0)).collect();
                        println!("cost        {:.1}% of real time ({})", cost.total * 100.0, nodes.join(", "));
                    }
                }
                return ExitCode::SUCCESS;
            }
            let (out, shown) = match &exported {
                Some(shown) => {
                    let out = o.folder.join(shown);
                    let again = if out.exists() { " (in place of the one before)" } else { "" };
                    (out, format!("{shown}{again}"))
                }
                None => {
                    let out = o.output.clone().unwrap_or_else(|| o.folder.join("render.wav"));
                    let shown = out.display().to_string();
                    (out, shown)
                }
            };
            let written = if exported.is_some() { export(&out, &rendered, o.bits) } else { wav::write(&out, &rendered, o.bits) };
            match written {
                Ok(clipped) => {
                    let m = measure(&rendered);
                    println!(
                        "wrote {}: {:.2} s ({:.2} s of music, then its tail), peak {:.1} dB",
                        shown,
                        rendered.seconds(),
                        rendered.end_frame as f64 / rendered.rate as f64,
                        m.peak_db
                    );
                    if clipped > 0 {
                        eprintln!("warning: {clipped} samples were above full scale and cut off (32-bit float keeps them)");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "compare" => {
            let o = match options(rest) {
                Ok(o) => o,
                Err(e) => return usage(e),
            };
            let Some(other) = o.other.clone() else {
                return usage("plaindaw compare A B: two versions, each a project folder or a WAV file".into());
            };
            let (a, b) = match (sound_of(&o.folder, &o), sound_of(&other, &o)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(code), _) | (_, Err(code)) => return code,
            };
            match listen::compare(&a, &b) {
                Ok(c) => {
                    print!("{}", c.text(&o.folder.display().to_string(), &other.display().to_string()));
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(1)
                }
            }
        }
        "tool" => tool(rest),
        "sounds" => sounds(rest),
        "open" => {
            let mut w = plaindaw::window::Options::default();
            let mut i = 0;
            while i < rest.len() {
                let a = rest[i].as_str();
                let mut value = || {
                    i += 1;
                    rest.get(i).cloned()
                };
                match a {
                    "--screenshot" => w.screenshot = value().map(PathBuf::from),
                    "--pattern" => w.pattern = value(),
                    "--node" => w.node = value(),
                    "--null" => w.null = true,
                    "--play" => w.play = true,
                    "--link" => match value() {
                        Some(file) => w.link = Some(PathBuf::from(file)),
                        None => return usage("--link FILE: which file?".into()),
                    },
                    "--page" => match value().as_deref() {
                        Some("song") => w.page = plaindaw::window::Page::Song,
                        Some("files") => w.page = plaindaw::window::Page::Files,
                        _ => return usage("--page is song or files".into()),
                    },
                    "--code" => w.mode = Some(plaindaw::window::Mode::Code),
                    "--view" => w.mode = Some(plaindaw::window::Mode::View),
                    "--theme" => match value().as_deref().and_then(plaindaw::window::theme::Choice::parse) {
                        Some(c) => w.theme = Some(c),
                        None => return usage(
                            "--theme is soft, soft-dark, soft-light, sharp, sharp-dark or sharp-light (without it, the one picked in the window)"
                                .into(),
                        ),
                    },
                    "--from" => match value().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v >= 0.0) {
                        Some(b) => w.from = b,
                        None => return usage("--from is a beat, 0 or more".into()),
                    },
                    "--size" => {
                        w.size = value().and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))));
                        if w.size.is_none() {
                            return usage("--size is WIDTHxHEIGHT, as in 1400x860".into());
                        }
                    }
                    _ if a.starts_with('-') => return usage(format!("`{a}` is not an option of `open`")),
                    _ => w.folder = PathBuf::from(a),
                }
                i += 1;
            }
            if !w.folder.as_os_str().is_empty() && !w.folder.is_dir() {
                return usage(format!("{} is not a project folder", w.folder.display()));
            }
            match plaindaw::window::open(w) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("the window could not open: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "devices" => {
            let names = player::device_names();
            if names.is_empty() {
                println!("no sound card outputs (`plaindaw play --null` plays nowhere)");
            }
            for n in names {
                println!("{n}");
            }
            let midi = plaindaw::midi::input_names();
            println!("\nMIDI inputs (each plays the instrument picked in the window):");
            if midi.is_empty() {
                println!("none");
            }
            for n in midi {
                println!("{n}");
            }
            ExitCode::SUCCESS
        }
        "play" => match options(rest) {
            Ok(o) => play(&o),
            Err(e) => usage(e),
        },
        other => usage(format!("`{other}` is not a command\n\n{USAGE}")),
    }
}

/// The files, as a song ready to play; mistakes said. In `--watch`, mistakes are not the end.
fn ready(o: &Options, rate: u32) -> Option<Song> {
    let p = project::load(&o.folder)
        .map_err(|errors| {
            for e in &errors {
                eprintln!("{e}");
            }
        })
        .ok()?;
    let r = request(o);
    let mut song = Song::new(&p, &r.start, r.tap.as_deref(), rate).map_err(|e| eprintln!("{e}")).ok()?;
    if r.interpret {
        song.interpret();
    }
    Some(song)
}

/// Waits until the files have changed and stayed as they are for a moment (an editor or an AI
/// may write several in a row).
fn wait_for_change(folder: &Path, seen: &mut u64) {
    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let now = player::signature(folder);
        if now != *seen {
            std::thread::sleep(std::time::Duration::from_millis(150));
            if player::signature(folder) == now {
                *seen = now;
                return;
            }
        }
    }
}

fn play(o: &Options) -> ExitCode {
    let kind = if o.null { OutputKind::Null { paced: true, record: None } } else { OutputKind::Device(o.device.clone()) };
    let out = match player::open(kind, o.rate) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let range = Range { from: o.from, to: o.to, looping: o.looping };
    let mut seen = player::signature(&o.folder);
    let song = loop {
        if let Some(song) = ready(o, out.rate) {
            break song;
        }
        if !o.watch {
            return ExitCode::from(1);
        }
        eprintln!("waiting for the mistakes to be put right…");
        wait_for_change(&o.folder, &mut seen);
    };
    let what = match &o.pattern {
        Some(p) => format!("pattern `{p}`"),
        None => "the song".into(),
    };
    println!(
        "playing {what} of {} from beat {}{} on {} at {} Hz. Ctrl+C stops.",
        o.folder.display(),
        o.from,
        if o.looping { ", in a loop" } else { "" },
        out.name,
        out.rate
    );
    let mut player = Some(Player::start(song, range, &out));
    loop {
        let mut ended = false;
        if let Some(p) = &player {
            while let Ok(event) = p.events.try_recv() {
                match event {
                    Event::Ended => ended = true,
                    Event::Guarded(n) => eprintln!(
                        "the guard turned the sound down ({n} samples so far, near beat {:.1}): the song goes above full scale there",
                        p.beat()
                    ),
                    Event::Underruns(n, heavy) => {
                        let list: Vec<String> = heavy.iter().map(|(name, share)| format!("{name} {:.0}%", share * 100.0)).collect();
                        eprintln!(
                            "the sound broke up ({n} times so far): rendering is slower than real time. The time goes to {}",
                            list.join(", ")
                        );
                    }
                }
            }
        }
        if ended {
            if !o.watch {
                return ExitCode::SUCCESS;
            }
            println!("the end: it plays again when a file changes");
            player = None;
        }
        if !o.watch {
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        if player.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let now = player::signature(&o.folder);
            if now == seen {
                continue;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
            if player::signature(&o.folder) != now {
                continue; // (still being written)
            }
            seen = now;
        } else {
            wait_for_change(&o.folder, &mut seen);
        }
        match ready(o, out.rate) {
            None => eprintln!("still playing the last version that worked"),
            Some(song) => match &player {
                Some(p) => {
                    p.swap(song);
                    println!("changed: the new version goes on from beat {:.2}", p.beat());
                }
                None => {
                    player = Some(Player::start(song, range, &out));
                    println!("changed: playing from beat {}", o.from);
                }
            },
        }
    }
}

/// A version to compare: a project folder, rendered now (with the choices given), or a WAV file.
fn sound_of(path: &Path, o: &Options) -> Result<Rendered, ExitCode> {
    if path.is_dir() {
        let p = load(path)?;
        return plaindaw::engine::render(&p, &request(o)).map_err(|e| {
            eprintln!("{e}");
            ExitCode::from(1)
        });
    }
    let (l, r, rate) = plaindaw::sounds::decode(path).map_err(|e| {
        eprintln!("{} {e}", path.display());
        ExitCode::from(1)
    })?;
    Ok(Rendered::sound(l, r, rate))
}

/// `plaindaw tool mix A.wav B.wav … [--at SECONDS…] -o OUT.wav`: sounds added together, each from its
/// own start (the first's rate; the others brought to it).
fn tool_mix(args: &[String]) -> ExitCode {
    let run = || -> Result<String, String> {
        let (mut files, mut at, mut out) = (Vec::new(), Vec::new(), None);
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "-o" | "--output" => {
                    out = Some(PathBuf::from(args.get(i + 1).ok_or("-o needs the file to write")?));
                    i += 2;
                    continue;
                }
                "--at" => {
                    i += 1;
                    while let Some(v) = args.get(i).filter(|a| !a.starts_with("--") && a.as_str() != "-o") {
                        at.push(v.parse::<f64>().map_err(|_| format!("--at takes seconds, not `{v}`"))?);
                        i += 1;
                    }
                    continue;
                }
                other if other.starts_with('-') => return Err(format!("`tool mix` does not take {other}")),
                f => files.push(PathBuf::from(f)),
            }
            i += 1;
        }
        let out = out.ok_or("tool mix needs -o OUT.wav: where the mix goes")?;
        if files.len() < 2 {
            return Err("tool mix adds two sounds or more: plaindaw tool mix A.wav B.wav [--at 0 1.5] -o OUT.wav".into());
        }
        if !at.is_empty() && at.len() != files.len() {
            return Err(format!("--at gives each sound its start: {} sounds, {} starts", files.len(), at.len()));
        }
        let mut sounds = Vec::new();
        let mut rate = 0;
        for f in &files {
            let (l, r, from) = plaindaw::sounds::decode(f).map_err(|e| format!("{} {e}", f.display()))?;
            if rate == 0 {
                rate = from;
            }
            sounds.push(plaindaw::tools::resample(&l, &r, from, rate));
        }
        let parts: Vec<(&[f32], &[f32], usize)> = sounds
            .iter()
            .enumerate()
            .map(|(k, (l, r))| (l.as_slice(), r.as_slice(), (at.get(k).copied().unwrap_or(0.0).max(0.0) * rate as f64).round() as usize))
            .collect();
        let (l, r) = plaindaw::tools::mix(&parts);
        let sound = Rendered::sound(l, r, rate);
        wav::write(&out, &sound, 32).map_err(|e| e.to_string())?;
        Ok(format!("wrote {} ({:.3} s, {} sounds)", out.display(), sound.seconds(), files.len()))
    };
    match run() {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

/// `plaindaw sounds …`: the favourite folders and files, what they hold (sounds and PlainDAW files),
/// and one copied into a song.
fn sounds(args: &[String]) -> ExitCode {
    use plaindaw::sounds::{self as s, Favourites};
    let favourites = Favourites::here();
    let seconds = |p: &std::path::Path| s::seconds(p).map(|x| format!("  ({x:.2} s)")).unwrap_or_default();
    let run = || -> Result<String, String> {
        match args.first().map(String::as_str) {
            None => {
                if favourites.paths.is_empty() {
                    return Ok(format!(
                        "no favourites yet: the person makes them in the window, on the Files page (they are kept in {})",
                        favourites.file.display()
                    ));
                }
                let mut out = String::from("the favourite folders and files:\n");
                for p in &favourites.paths {
                    let what = if p.is_dir() {
                        "/"
                    } else if p.exists() {
                        ""
                    } else {
                        "  (not there now)"
                    };
                    out.push_str(&format!("{}{what}{}\n", p.display(), if p.is_file() { seconds(p) } else { String::new() }));
                }
                Ok(out)
            }
            Some("list") => {
                let dir = args.get(1).ok_or("plaindaw sounds list FOLDER: which folder?")?;
                let mut out = String::new();
                for e in s::list(std::path::Path::new(dir))? {
                    if e.folder && !s::holds_files(&e.path, &mut 500) {
                        continue; // (a folder known to hold none)
                    }
                    if e.folder {
                        out.push_str(&format!("{}/\n", e.path.display()));
                    } else {
                        out.push_str(&format!("{}{}\n", e.path.display(), seconds(&e.path)));
                    }
                }
                Ok(if out.is_empty() { "(no sounds, PlainDAW files or folders in it)".into() } else { out })
            }
            Some("find") => {
                let words: Vec<String> = args[1..].to_vec();
                if words.is_empty() {
                    return Err("plaindaw sounds find WORD…: the words a file's name holds, as `kick 808`".into());
                }
                let found = s::find(&favourites.paths, &words, 200);
                if found.is_empty() {
                    return Ok("nothing found in the favourites".into());
                }
                Ok(found.iter().map(|p| format!("{}{}\n", p.display(), seconds(p))).collect())
            }
            Some("add") => {
                let (Some(song), Some(file)) = (args.get(1), args.get(2)) else {
                    return Err(
                        "plaindaw sounds add SONG FILE [--as NAME]: the song's folder, then the file (a sound, or a .node, .pat or .lib)"
                            .into(),
                    );
                };
                let name = match &args[3..] {
                    [] => None,
                    [k, v] if k == "--as" => Some(v.as_str()),
                    _ => return Err("plaindaw sounds add SONG FILE [--as NAME]".into()),
                };
                let song = PathBuf::from(song);
                if !song.join("graph").is_file() && !song.join("score").is_dir() {
                    return Err(format!("{} is not a song's folder", song.display()));
                }
                let to = s::add(&song, std::path::Path::new(file), name)?;
                if s::own_folder(std::path::Path::new(file)).is_some() {
                    return Ok(format!("copied into {to} (only the file: what it uses is not copied)"));
                }
                Ok(format!("copied into {to}{} (a node plays it: sound NAME \"{to}\")", seconds(&song.join(&to))))
            }
            Some(other) => {
                Err(format!("`plaindaw sounds {other}`: the commands are `plaindaw sounds`, `list FOLDER`, `find WORD…`, `add SONG FILE`"))
            }
        }
    };
    match run() {
        Ok(said) => {
            print!("{}", if said.ends_with('\n') { said } else { said + "\n" });
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

fn tool(args: &[String]) -> ExitCode {
    let fail = |e: String| {
        eprintln!("{e}");
        ExitCode::from(2)
    };
    if args.first().is_some_and(|a| a == "mix") {
        return tool_mix(&args[1..]);
    }
    let (Some(name), Some(file)) = (args.first(), args.get(1)) else {
        return fail(
            "plaindaw tool NAME FILE: normalize, reverse, cut, remove, silence, fade, gain, mix or quantize (see `plaindaw help`)".into(),
        );
    };
    let file = PathBuf::from(file);
    let mut opts: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut i = 2;
    while i < args.len() {
        let key = args[i].trim_start_matches('-').to_string();
        let Some(value) = args.get(i + 1) else { return fail(format!("`{}` needs a value", args[i])) };
        opts.insert(if key == "o" { "output".into() } else { key }, value.clone());
        i += 2;
    }
    let allowed: &[&str] = match name.as_str() {
        "normalize" => &["peak", "output"],
        "reverse" => &["output"],
        "cut" => &["from", "to", "output"],
        "remove" => &["from", "to", "output"],
        "silence" => &["from", "to", "output"],
        "fade" => &["in", "out", "output"],
        "gain" => &["db", "output"],
        "quantize" => &["grid", "strength"],
        other => return fail(format!("`{other}` is not a tool: normalize, reverse, cut, remove, silence, fade, gain, mix or quantize")),
    };
    if let Some(k) = opts.keys().find(|k| !allowed.contains(&k.as_str())) {
        return fail(format!("`tool {name}` does not take --{k}"));
    }
    let num = |k: &str| -> Result<Option<f64>, String> {
        opts.get(k).map(|v| v.parse::<f64>().map_err(|_| format!("--{k} is a number, not `{v}`"))).transpose()
    };
    let run = || -> Result<String, String> {
        if name == "quantize" {
            let grid = num("grid")?.ok_or("quantize needs --grid BEATS, as in --grid 0.25")?;
            let strength = num("strength")?.unwrap_or(1.0);
            if !(grid > 0.0) || !(0.0..=1.0).contains(&strength) {
                return Err("--grid is more than 0 beats, --strength from 0 to 1".into());
            }
            let text = std::fs::read_to_string(&file).map_err(|e| format!("{} could not be read: {e}", file.display()))?;
            if let Err(d) = plaindaw::score::parse_pattern("p", &file.display().to_string(), &text) {
                return Err(format!("{d} (put it right before quantizing)"));
            }
            let (new, moved) = plaindaw::tools::quantize(&text, grid, strength);
            std::fs::write(&file, new).map_err(|e| format!("{} could not be written: {e}", file.display()))?;
            return Ok(format!("{moved} command{} moved to the {grid}-beat grid in {}", if moved == 1 { "" } else { "s" }, file.display()));
        }
        let (mut l, mut r, rate) = wav::read(&file).map_err(|e| format!("{} {e}", file.display()))?;
        let suffix = match name.as_str() {
            "normalize" => {
                let peak = num("peak")?.unwrap_or(-1.0);
                plaindaw::tools::normalize(&mut l, &mut r, peak);
                "normalized"
            }
            "reverse" => {
                plaindaw::tools::reverse(&mut l, &mut r);
                "reversed"
            }
            "remove" => {
                let from = num("from")?.ok_or("remove needs --from SECONDS and --to SECONDS")?;
                let to = num("to")?.ok_or("remove needs --from SECONDS and --to SECONDS")?;
                (l, r) = plaindaw::tools::remove(&l, &r, rate, from, to)?;
                "removed"
            }
            "silence" => {
                let from = num("from")?.ok_or("silence needs --from SECONDS and --to SECONDS")?;
                let to = num("to")?.ok_or("silence needs --from SECONDS and --to SECONDS")?;
                let at = |s: f64| ((s.max(0.0) * rate as f64).round() as usize).min(l.len());
                let (a, b) = (at(from), at(to));
                plaindaw::tools::silence(&mut l, &mut r, a, b);
                "silenced"
            }
            "fade" => {
                let (fin, fout) = (num("in")?.unwrap_or(0.0), num("out")?.unwrap_or(0.0));
                if fin <= 0.0 && fout <= 0.0 {
                    return Err("fade needs --in SECONDS (from the start) or --out SECONDS (to the end), or both".into());
                }
                let n = l.len();
                let samples = |s: f64| ((s.max(0.0) * rate as f64).round() as usize).min(n);
                plaindaw::tools::fade(&mut l, &mut r, 0, samples(fin), true);
                let out = samples(fout);
                plaindaw::tools::fade(&mut l, &mut r, n - out, n, false);
                "faded"
            }
            "gain" => {
                let db = num("db")?.ok_or("gain needs --db DB, as in --db -6")?;
                let n = l.len();
                plaindaw::tools::gain(&mut l, &mut r, 0, n, db);
                "gain"
            }
            _ => {
                let from = num("from")?.ok_or("cut needs --from SECONDS")?;
                (l, r) = plaindaw::tools::cut(&l, &r, rate, from, num("to")?)?;
                "cut"
            }
        };
        let out = match opts.get("output") {
            Some(o) => PathBuf::from(o),
            None => {
                let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("sound");
                file.with_file_name(format!("{stem}-{suffix}.wav"))
            }
        };
        let sound = Rendered::sound(l, r, rate);
        wav::write(&out, &sound, 32).map_err(|e| e.to_string())?;
        Ok(format!("wrote {} ({:.3} s)", out.display(), sound.seconds()))
    };
    match run() {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}
