//! The `opendaw` program: check, render and measure a project folder.

// `!(a < b)` is meant: it is also true when a value is not a number.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use opendaw::engine::{render_with_cost, Request, Song, DEFAULT_RATE};
use opendaw::measure::measure;
use opendaw::player::{self, Event, OutputKind, Player, Range};
use opendaw::score::parse_pitch;
use opendaw::timeline::Start;
use opendaw::{project, reference, starter, wav};

const USAGE: &str = "opendaw: a minimal, AI-friendly DAW

  opendaw new FOLDER        a starter project
  opendaw check FOLDER      what is wrong in it, if anything
  opendaw render FOLDER     the song as a WAV file (FOLDER/render.wav)
  opendaw measure FOLDER    numbers about the sound: length, level, pitch, brightness
  opendaw play FOLDER       the song through the sound card (Ctrl+C stops)
  opendaw devices           the sound card outputs there are
  opendaw reference         how the files are written

render and measure also take:
  --pattern NAME   a pattern instead of the song
  --node NAME      only that node's sound
  --note PITCH     with --node: that node alone, playing one note (--len BEATS, --vel V)
  -o FILE          where the WAV goes (render)
  --bits 16|24|32  the WAV's samples (32-bit float if not said)
  --rate HZ        samples per second (48000 if not said)
  --json           measures as JSON (measure)

play also takes:
  --from BEAT      start there (the knobs as the commands before it left them)
  --to BEAT        stop there (the end of the music if not said)
  --loop           from --from to --to, again and again
  --watch          play again when a file changes, from the beat it was at
  --device NAME    an output by name (see `opendaw devices`)
  --null           play nowhere, at the speed of a sound card
";

struct Options {
    folder: PathBuf,
    output: Option<PathBuf>,
    pattern: Option<String>,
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
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        folder: PathBuf::new(),
        output: None,
        pattern: None,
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
            _ if a.starts_with('-') => return Err(format!("`{a}` is not an option (see `opendaw help`)")),
            _ if folder.is_none() => folder = Some(PathBuf::from(a)),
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
        (_, _, Some(p)) => Start::Pattern(p.clone()),
        _ => Start::default(),
    };
    let tap = if o.note.is_none() { o.node.clone() } else { None };
    Request { start, tap, rate: o.rate, ..Request::default() }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        print!("{USAGE}");
        return ExitCode::from(2);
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
            print!("{}", reference::reference());
            ExitCode::SUCCESS
        }
        "new" => {
            let Some(folder) = rest.first() else { return usage("opendaw new FOLDER: where should the project go?".into()) };
            let folder = Path::new(folder);
            if folder.exists() && std::fs::read_dir(folder).map(|mut d| d.next().is_some()).unwrap_or(true) {
                return usage(format!("{} is not empty: a new project goes into a new folder", folder.display()));
            }
            for (path, text) in starter::FILES {
                let full = folder.join(path);
                if let Err(e) = std::fs::create_dir_all(full.parent().unwrap()).and_then(|_| std::fs::write(&full, text)) {
                    eprintln!("{} could not be written: {e}", full.display());
                    return ExitCode::from(1);
                }
            }
            println!("a new project in {}: try `opendaw render {}`", folder.display(), folder.display());
            ExitCode::SUCCESS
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
            match opendaw::timeline::build(&p, &Start::default(), o.rate as f64) {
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
            ExitCode::SUCCESS
        }
        "render" | "measure" => {
            let o = match options(rest) {
                Ok(o) => o,
                Err(e) => return usage(e),
            };
            let p = match load(&o.folder) {
                Ok(p) => p,
                Err(code) => return code,
            };
            let (rendered, cost) = match render_with_cost(&p, &request(&o)) {
                Ok(r) => r,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(1);
                }
            };
            for w in &rendered.warnings {
                eprintln!("warning: {w}");
            }
            if command == "measure" {
                let m = measure(&rendered);
                let nodes: Vec<String> = cost.nodes.iter().map(|(n, c)| format!("{n} {:.1}%", c * 100.0)).collect();
                if o.json {
                    let per: Vec<String> = cost.nodes.iter().map(|(n, c)| format!("\"{n}\": {c:.4}")).collect();
                    let json = m.json();
                    println!(
                        "{}, \"cost\": {{\"total\": {:.4}, \"nodes\": {{{}}}}}}}",
                        &json[..json.len() - 1],
                        cost.total,
                        per.join(", ")
                    );
                } else {
                    print!("{}", m.text());
                    println!("cost        {:.1}% of real time ({})", cost.total * 100.0, nodes.join(", "));
                }
                return ExitCode::SUCCESS;
            }
            let out = o.output.clone().unwrap_or_else(|| o.folder.join("render.wav"));
            match wav::write(&out, &rendered, o.bits) {
                Ok(clipped) => {
                    let m = measure(&rendered);
                    println!(
                        "wrote {}: {:.2} s ({:.2} s of music, then its tail), peak {:.1} dB",
                        out.display(),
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
        "devices" => {
            let names = player::device_names();
            if names.is_empty() {
                println!("no sound card outputs (`opendaw play --null` plays nowhere)");
            }
            for n in names {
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
    Song::new(&p, &r.start, r.tap.as_deref(), rate).map_err(|e| eprintln!("{e}")).ok()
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
