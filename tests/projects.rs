//! Whole projects, written as files, checked, rendered and measured.

use std::path::{Path, PathBuf};

use plaindaw::engine::{render, Rendered, Request, Song};
use plaindaw::measure::measure;
use plaindaw::project::{load, Project};
use plaindaw::starter;
use plaindaw::timeline::{build, Action, Start};

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
}

fn project(name: &str, files: &[(&str, &str)]) -> Project {
    let dir = folder(name);
    write(&dir, files);
    match load(&dir) {
        Ok(p) => p,
        Err(e) => panic!("{name}: {}", e.iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")),
    }
}

fn mistakes(name: &str, files: &[(&str, &str)]) -> Vec<String> {
    let dir = folder(name);
    write(&dir, files);
    load(&dir).err().unwrap_or_default().into_iter().map(|d| d.to_string()).collect()
}

/// The song rendered, by the code compiled to native code; and the same, to the bit, interpreted.
fn song(p: &Project) -> Rendered {
    let native = render(p, &Request::default()).unwrap();
    let interpreted = render(p, &Request { interpret: true, ..Request::default() }).unwrap();
    assert!(native == interpreted, "compiled and interpreted differ: {}", first_difference(&native, &interpreted));
    native
}

fn first_difference(a: &Rendered, b: &Rendered) -> String {
    if a.left.len() != b.left.len() {
        return format!("{} samples, and {}", a.left.len(), b.left.len());
    }
    match (0..a.left.len()).find(|&i| a.left[i].to_bits() != b.left[i].to_bits() || a.right[i].to_bits() != b.right[i].to_bits()) {
        Some(i) => format!("at sample {i}: {} {} / {} {}", a.left[i], a.right[i], b.left[i], b.right[i]),
        None => format!("warnings {:?} / {:?}", a.warnings, b.warnings),
    }
}

const SINE: &str = "in notes\nout audio\nknob gain 0 .. 1 = 1\nvoice {\n var ph = 0\n env e\n ph = wrap(ph + freq / rate)\n out = sine(ph) * 0.5 * gain * e.adsr(0.005, 0, 1, 0.01)\n}\n";

#[test]
fn the_starter_song() {
    let p = project("starter", &starter::FILES);
    let a = song(&p);
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let m = measure(&a);
    assert!((a.end_frame as f64 / 48000.0 - 32.0 * 60.0 / 112.0).abs() < 0.001); // 32 beats at 112 bpm
    assert!(m.peak_db < -0.5 && m.peak_db > -6.0, "{}", m.peak_db);
    assert_eq!(m.clipped, 0);
    assert!(m.sound_seconds > 17.0 && m.seconds < 27.2, "{} {}", m.sound_seconds, m.seconds);
    // The same files, the same sound, to the last bit.
    assert_eq!(a, song(&p));
}

#[test]
fn one_note_alone_is_measured_as_written() {
    let p = project("alone", &starter::FILES);
    let note = |node: &str, pitch: f64, len: f64| {
        let start = Start::Note { node: node.into(), pitch, vel: 0.8, len };
        measure(&render(&p, &Request { start, ..Request::default() }).unwrap())
    };
    let bass = note("bass", 33.0, 2.0); // A1
    assert!((bass.pitch_hz.unwrap() - 55.0).abs() < 0.3, "{:?}", bass.pitch_hz);
    let keys = note("keys", 57.0, 2.0); // A3
    assert!((keys.pitch_hz.unwrap() - 220.0).abs() < 0.5, "{:?}", keys.pitch_hz);
    // A note's length is in beats (120 by default): 2 beats, then its release of 1.5 s.
    assert!((keys.sound_seconds - 2.5).abs() < 0.2, "{}", keys.sound_seconds);
    let kick = note("kick", 36.0, 0.25);
    assert!(kick.sound_seconds < 2.5, "{}", kick.sound_seconds);
}

#[test]
fn tempo_turns_beats_into_seconds() {
    let p = project(
        "tempo",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", SINE),
            ("score/song.pat", "0 clock tempo 60\n1 tone note A4 len 1\n2 clock tempo 120\n3 tone note A4 len 1\n"),
        ],
    );
    let t = build(&p, &Start::default(), 48000.0).unwrap();
    let ons: Vec<u64> = t.actions["tone"].iter().filter(|a| matches!(a.action, Action::NoteOn { .. })).map(|a| a.frame).collect();
    // Beat 1 at 60 bpm is 1 s; beat 3 is 2 s plus one beat at 120 bpm.
    assert_eq!(ons, vec![48000, 120000]);
    let r = song(&p);
    let first = r.left.iter().position(|v| v.abs() > 1e-6).unwrap();
    assert!((48000..48010).contains(&first), "{first}");
}

#[test]
fn ramps_move_knobs() {
    let p = project(
        "ramp",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", SINE),
            ("score/song.pat", "0 tone set gain 0\n0 tone note A4 len 4\n0 tone ramp gain 0 -> 1 over 4\n"),
        ],
    );
    let r = song(&p);
    let level = |from: f64, to: f64| {
        let (a, b) = ((from * 48000.0) as usize, (to * 48000.0) as usize);
        r.left[a..b].iter().map(|v| v.abs()).fold(0.0f32, f32::max)
    };
    // 4 beats at 120 bpm: the gain is 1/4 at 0.5 s, 3/4 at 1.5 s.
    assert!(level(0.0, 0.1) < 0.03);
    assert!((level(0.4, 0.5) - 0.125).abs() < 0.01, "{}", level(0.4, 0.5));
    assert!((level(1.4, 1.5) - 0.375).abs() < 0.01, "{}", level(1.4, 1.5));
}

#[test]
fn knobs_of_choices_and_steps() {
    const SHAPES: &str = "in notes\nout audio\nknob wave sine | square = sine\nknob octave -1 .. 1 = 0 step 1\nvoice {\n var ph = 0\n env e\n ph = wrap(ph + freq / rate)\n let s = sine(ph)\n out = (wave == 1 ? (s > 0 ? 0.5 : -0.5) : s * 0.5) * e.adsr(0.005, 0, 1, 0.01)\n}\n";
    let p = project(
        "choices",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", SHAPES),
            ("score/song.pat", "0 tone note A4 len 4\n0 tone set octave 1\n2 tone set wave square\n"),
        ],
    );
    let r = song(&p);
    // A sine before beat 2 (1 s), a square after: nearly every sample at full height.
    let full = |from: f64, to: f64| {
        let (a, b) = ((from * 48000.0) as usize, (to * 48000.0) as usize);
        r.left[a..b].iter().filter(|v| (v.abs() - 0.5).abs() < 0.01).count() as f64 / (b - a) as f64
    };
    assert!(full(0.2, 0.9) < 0.2, "{}", full(0.2, 0.9));
    assert!(full(1.1, 1.9) > 0.9, "{}", full(1.1, 1.9));
    let one = |pat: &str| {
        let m = mistakes("choices-wrong", &[("graph", "tone -> out\n"), ("nodes/tone.node", SHAPES), ("score/song.pat", pat)]);
        assert_eq!(m.len(), 1, "{pat}: {m:?}");
        m[0].clone()
    };
    assert!(one("0 tone set wave squre\n").contains("is one of sine, square, not `squre`. Did you mean `square`?"));
    assert!(one("0 tone set wave 1\n").contains("by name: `set wave sine`"));
    assert!(one("0 tone ramp wave -> 1 over 2\n").contains("with `set`"));
    assert!(one("0 tone set wave square beat\n").contains("not a value in beats"));
    assert!(one("0 tone set octave 0.5\n").contains("steps of 1 from -1: 0.5 is between two"));
    assert!(one("0 tone ramp octave -> 1 over 2\n").contains("with `set`"));
    assert!(one("0 tone set octave up\n").contains("a number from -1 to 1, not `up`"));
    assert!(one("0 tone note C4 as a\n1 a set press soft\n").contains("numbers, not `soft`"));
}

#[test]
fn patterns_play_patterns() {
    let p = project(
        "nested",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", SINE),
            ("score/four.pat", "length 4\n0 tone note C4 len 0.5\n1 tone note D4 len 0.5\n2 tone note E4 len 2\n3 tone note F4 len 0.5\n"),
            ("score/song.pat", "0 four play len 2.5\n2.5 four play len 2.5\n5 four play len 2.5\n10 four play\n"),
        ],
    );
    let t = build(&p, &Start::default(), 48000.0).unwrap();
    let ons: Vec<u64> = t.actions["tone"].iter().filter(|a| matches!(a.action, Action::NoteOn { .. })).map(|a| a.frame / 24000).collect();
    // Three repeats 2.5 beats apart, each cut after beat 2.5 (C, D, E), then the whole pattern.
    assert_eq!(ons, vec![0, 1, 2, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13]);
    // E4 cut at 2.5 beats: it ends half a beat after it starts.
    let first_e = t.actions["tone"].iter().position(|a| matches!(a.action, Action::NoteOn { pitch, .. } if pitch == 64.0)).unwrap();
    let id = match t.actions["tone"][first_e].action {
        Action::NoteOn { id, .. } => id,
        _ => unreachable!(),
    };
    let off = t.actions["tone"].iter().find(|a| a.action == Action::NoteOff { id }).unwrap();
    assert_eq!(off.frame - t.actions["tone"][first_e].frame, 12000);
    assert_eq!(t.end_beat, 14.0);
}

#[test]
fn sounds_are_played_from_where_they_are_asked() {
    let dir = folder("sounds");
    std::fs::create_dir_all(dir.join("sounds")).unwrap();
    let spec = hound::WavSpec { channels: 1, sample_rate: 44100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(dir.join("sounds/a440.wav"), spec).unwrap();
    for i in 0..44100 {
        w.write_sample(((std::f64::consts::TAU * 440.0 * i as f64 / 44100.0).sin() * 16000.0) as i16).unwrap();
    }
    w.finalize().unwrap();
    write(
        &dir,
        &[
            ("graph", "player -> out\n"),
            (
                "nodes/player.node",
                "in notes\nout audio\nsound t \"sounds/a440.wav\"\nvoice {\n out = t.read(from + age) * vel\n if from + age >= t.length {\n end\n }\n}\n",
            ),
            ("score/song.pat", "0 player play\n4 player play from 0.75\n"),
        ],
    );
    let p = load(&dir).unwrap();
    let r = song(&p);
    let m = measure(&r);
    assert!((m.pitch_hz.unwrap() - 440.0).abs() < 1.0, "{:?}", m.pitch_hz);
    // The whole sound (1 s) from beat 0; from 0.75 s at beat 4 (2 s): it ends at 2.25 s.
    assert!((m.sound_seconds - 2.25).abs() < 0.01, "{}", m.sound_seconds);
    let at = |s: f64| r.left[((s * 48000.0) as usize)..((s * 48000.0) as usize + 480)].iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(at(0.5) > 0.4 && at(1.5) < 1e-6 && at(2.1) > 0.4);
}

#[test]
fn voices_are_shared_and_stolen() {
    let p = project(
        "voices",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", &SINE.replace("knob gain", "voices 1\nknob gain")),
            ("score/song.pat", "0 tone note C4 len 4\n1 tone note G4 len 1\n"),
        ],
    );
    let r = song(&p);
    // One voice: G4 takes it from C4; after G4's length, nothing sounds.
    let m = measure(&Rendered::sound(r.left[26000..46000].to_vec(), r.right[26000..46000].to_vec(), 48000));
    assert!((m.pitch_hz.unwrap() - 392.0).abs() < 1.0, "{:?}", m.pitch_hz);
    assert!(measure(&r).sound_seconds < 1.1);
}

#[test]
fn invalid_numbers_become_silence_and_are_reported() {
    let p = project(
        "nan",
        &[
            ("graph", "bad -> out\n"),
            ("nodes/bad.node", "in notes\nout audio\nvoice {\n out = 0 / (age - age)\n}\n"),
            ("score/song.pat", "0 bad note C4 len 0.5\n"),
        ],
    );
    let r = song(&p);
    assert!(r.left.iter().all(|v| *v == 0.0));
    assert_eq!(r.warnings.len(), 1);
    assert!(r.warnings[0].contains("`bad`"), "{}", r.warnings[0]);
}

#[test]
fn a_voice_that_never_ends_is_reported() {
    let p = project(
        "drone",
        &[
            ("graph", "drone -> out\n"),
            ("nodes/drone.node", "in notes\nout audio\nvoice {\n var ph = 0\n ph = wrap(ph + freq / rate)\n out = sine(ph) * 0.3\n}\n"),
            ("score/song.pat", "0 drone note A4 len 1\n"),
        ],
    );
    let r = render(&p, &Request { tail: 1.0, ..Request::default() }).unwrap();
    assert!((r.seconds() - 1.5).abs() < 0.01, "{}", r.seconds());
    assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
    assert!(r.warnings[0].contains("still sounding"), "{}", r.warnings[0]);
}

#[test]
fn listening_to_one_node_in_the_song() {
    let p = project("tap", &starter::FILES);
    let req = Request { tap: Some("bass".into()), ..Request::default() };
    let bass = measure(&render(&p, &req).unwrap());
    let all = measure(&song(&p));
    assert!(bass.rms_db < all.rms_db - 1.0);
    assert!(bass.sound_seconds < 17.5, "{}", bass.sound_seconds); // (the bass ends with the song; the echo does not)
}

#[test]
fn every_file_says_its_first_mistake() {
    let m = mistakes(
        "mistakes",
        &[
            ("graph", "bass -> out\n"),
            ("nodes/bass.node", "in notes\nout audio\nvoice {\n out = sine(phse)\n}\n"),
            ("nodes/lead.node", "in notes\nout audio\nvoices 99\nvoice {\n out = 0\n}\n"),
            ("score/song.pat", "0 bass nite C4\n"),
        ],
    );
    assert_eq!(m.len(), 3, "{m:?}");
    assert!(m[0].starts_with("nodes/bass.node:4:13: there is no `phse`"), "{}", m[0]);
    assert!(m[1].starts_with("nodes/lead.node:3:1:"), "{}", m[1]);
    assert!(m[2].starts_with("score/song.pat:1:8:"), "{}", m[2]);
}

#[test]
fn the_parts_must_fit_together() {
    let base = |graph: &'static str, pat: &'static str| {
        vec![
            ("graph", graph),
            ("nodes/tone.node", SINE),
            ("nodes/fx.node", "in audio\nout audio\nprocess {\n out = in\n}\n"),
            ("score/song.pat", pat),
        ]
    };
    let one = |name: &str, graph: &'static str, pat: &'static str| {
        let m = mistakes(name, &base(graph, pat));
        assert_eq!(m.len(), 1, "{m:?}");
        m[0].clone()
    };
    assert!(one("m1", "tone -> fx -> fx2\n", "").contains("there is no node `fx2`"));
    assert!(one("m2", "fx -> tone\n", "").contains("`tone` takes no sound"));
    assert!(one("m4", "tone -> out\n", "0 tnoe note C4\n").contains("Did you mean `tone`"));
    assert!(one("m5", "tone -> out\n", "0 fx note C4\n").contains("plays no notes"));
    assert!(one("m6", "tone -> out\n", "0 tone set gian 1\n").contains("has no knob `gian`: it has gain"));
    assert!(one("m7", "tone -> out\n", "0 tone set gain 3\n").contains("goes from 0 to 1, not to 3"));
    assert!(one("m8", "tone -> out\n", "0 song play\n").contains("in a circle"));
    assert!(one("m9", "tone -> out\n", "0 tone tempo 90\n").contains("for the clock"));
    assert!(one("m10", "out -> fx\n", "").contains("nothing comes out of it"));
    assert!(one("m11", "tone -> out\n", "length 2\n3 tone note C4\n").contains("past the pattern's length"));
    // (at the end itself: said as where it ends, not past it)
    assert!(one("m12", "tone -> out\n", "length 2\n2 tone note C4\n").contains("where the pattern ends"));
}

#[test]
fn the_block_size_changes_nothing() {
    let p = project("blocks", &starter::FILES);
    let whole = song(&p);
    for size in [1usize, 7, 64] {
        let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
        let (mut l, mut r) = (vec![0f32; size], vec![0f32; size]);
        let mut got = Vec::new();
        while got.len() < 3 * 48000 {
            s.render_block(&mut l, &mut r);
            got.extend_from_slice(&l);
        }
        assert_eq!(&got[..3 * 48000], &whole.left[..3 * 48000], "blocks of {size}");
    }
}

#[test]
fn jumping_to_a_beat_chases_the_knobs() {
    let p = project(
        "chase",
        &[
            ("graph", "level -> out\n"),
            ("nodes/level.node", "out audio\nknob v 0 .. 10 = 0\nprocess {\n out = v\n}\n"),
            ("score/song.pat", "length 8\n0 level ramp v 0 -> 4 over 4\n5 level set v 9\n6 level ramp v -> 1 over 2\n"),
        ],
    );
    let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
    let mut at = |beat: f64| {
        let frame = s.frame_at(beat);
        s.seek(frame);
        let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
        s.render_block(&mut l, &mut r);
        l[0] as f64
    };
    assert!((at(2.0) - 2.0).abs() < 1e-3); // half way up the first ramp
    assert!((at(4.5) - 4.0).abs() < 1e-3); // the ramp is over
    assert!((at(5.5) - 9.0).abs() < 1e-3); // set
    assert!((at(7.0) - 5.0).abs() < 1e-3); // from 9 towards 1, half way
    assert!(at(0.0).abs() < 1e-3); // and back to the start
    let s2 = Song::new(&p, &Start::default(), None, 48000).unwrap();
    assert!((s2.beat_at(s2.frame_at(6.25)) - 6.25).abs() < 1e-4);
}

#[test]
fn jumping_into_a_note_starts_it_there() {
    let dir = folder("into-a-sound");
    std::fs::create_dir_all(dir.join("sounds")).unwrap();
    let spec = hound::WavSpec { channels: 1, sample_rate: 48000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(dir.join("sounds/ramp.wav"), spec).unwrap();
    for i in 0..96000 {
        w.write_sample(i as f32 / 96000.0).unwrap(); // a sound that says where it is: 0 to 1 over 2 s
    }
    w.finalize().unwrap();
    write(
        &dir,
        &[
            ("graph", "player -> out\n"),
            ("nodes/player.node", "in notes\nout audio\nsound t \"sounds/ramp.wav\"\nvoice {\n out = t.read(from + age)\n if from + age >= t.length {\n end\n }\n}\n"),
            ("score/song.pat", "0 player play\n"),
        ],
    );
    let p = load(&dir).unwrap();
    let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
    s.seek(48000); // one second in: the sound goes on from its middle
    let (mut l, mut r) = ([0f32; 64], [0f32; 64]);
    s.render_block(&mut l, &mut r);
    assert!((l[0] - 0.5).abs() < 1e-4, "{}", l[0]);
}

#[test]
fn a_knob_can_be_given_beats() {
    // The node gives what it hears of its knob. 0.25 beat at 120 BPM is 0.125 s; from beat 4, at
    // 60 BPM, 0.25 s. A ramp in beats goes in beats (0.5 to 1 beat at 60: 0.5 s to 1 s). A value
    // in seconds again does not follow the tempo. 4 beats at 240 BPM is 1 s: past the range.
    let p = project(
        "beats",
        &[
            ("graph", "x -> out\n"),
            ("nodes/x.node", "out audio\nknob step 0.01 .. 2 = 0.3 s\nprocess {\n out = step\n}\n"),
            (
                "score/song.pat",
                "length 20\n1 x set step 0.25 beat\n4 clock tempo 60\n6 x ramp step 0.5 -> 1 beat over 2\n10 x set step 0.3\n\
                 12 clock tempo 90\n14 x set step 4 beats\n16 clock tempo 240\n",
            ),
        ],
    );
    let a = song(&p);
    let tempo = plaindaw::timeline::TempoMap::new(&[(4.0, 60.0), (12.0, 90.0), (16.0, 240.0)]);
    let at = |beat: f64| a.left[(tempo.seconds(beat) * 48000.0) as usize + 10] as f64;
    let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
    assert!(near(at(0.5), 0.3)); // its starting value
    assert!(near(at(2.0), 0.125));
    assert!(near(at(5.0), 0.25)); // the tempo halved: the same quarter beat, twice as long
    assert!((at(7.0) - 0.75).abs() < 1e-3); // halfway up the ramp: 0.75 beat at 60
    assert!(near(at(9.0), 1.0));
    assert!(near(at(11.0), 0.3) && near(at(13.0), 0.3)); // seconds again: the tempo leaves it
    assert!(near(at(15.0), 2.0)); // 4 beats at 90 is 2.67 s: held at 2
    assert!(near(at(17.0), 1.0)); // at 240, 1 s
    assert!(a.warnings.iter().any(|w| w.contains("`x.step`, given in beats") && w.contains("past its range")), "{:?}", a.warnings);
    // From the middle, the same.
    let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
    s.seek((tempo.seconds(7.0) * 48000.0) as u64);
    let (mut l, mut r) = ([0f32; 64], [0f32; 64]);
    s.render_block(&mut l, &mut r);
    assert!((l[10] as f64 - at(7.0)).abs() < 1e-6, "{} {}", l[10], at(7.0));
}

const NOISE: &str = "out audio\nprocess {\n out = noise() * 0.5\n}\n";

fn through(name: &str, fx: &str, extra: &[(&str, &str)]) -> Rendered {
    let mut files =
        vec![("graph", "src -> fx -> out\n"), ("nodes/src.node", NOISE), ("nodes/fx.node", fx), ("score/song.pat", "length 1\n")];
    files.extend_from_slice(extra);
    song(&project(name, &files))
}

#[test]
fn an_object_of_the_nodes_own_is_its_code_written_out() {
    // Two allpasses in a row and a level follower: as objects, and the same written in the block.
    let objects = "in audio\nout audio\n\
        object allpass {\n delay d 0.1\n fn run(x, t, g) {\n let y = d.read(t)\n let v = x + g * y\n d.write(v)\n y - g * v\n }\n}\n\
        object follower {\n var level = 0\n fn track(x, k) {\n level = level + (abs(x) - level) * k\n level\n }\n}\n\
        process {\n allpass ap[2]\n follower f\n let a = ap[0].run(in, 0.003, 0.5)\n let b = ap[1].run(a, 0.007, 0.6)\n out = b * f.track(in, 0.01)\n}\n";
    let inline = "in audio\nout audio\n\
        process {\n delay d1 0.1\n delay d2 0.1\n var level = 0\n \
        let y1 = d1.read(0.003)\n let v1 = in + 0.5 * y1\n d1.write(v1)\n let a = y1 - 0.5 * v1\n \
        let y2 = d2.read(0.007)\n let v2 = a + 0.6 * y2\n d2.write(v2)\n let b = y2 - 0.6 * v2\n \
        level = level + (abs(in) - level) * 0.01\n out = b * level\n}\n";
    let (a, b) = (through("objects-as-objects", objects, &[]), through("objects-written-out", inline, &[]));
    assert!(a.left.iter().any(|&x| x != 0.0));
    assert!(a == b, "{}", first_difference(&a, &b));
}

#[test]
fn objects_hold_objects_and_are_picked_as_the_sound_plays() {
    // A diffuser of four allpasses, one for each side picked by `lane` as it plays; the same with
    // each side's named.
    let kinds =
        "object allpass {\n delay d 0.1\n fn run(x, t, g) {\n let y = d.read(t)\n let v = x + g * y\n d.write(v)\n y - g * v\n }\n}\n\
        object diffuser {\n allpass ap[4]\n var times = [0.0047, 0.0061, 0.0073, 0.0089]\n var count = 0\n \
        fn run(x) {\n count += 1\n let y = x\n for i in 0 .. 3 {\n y = ap[i].run(y, times[i], 0.6)\n }\n y + count * 0.000001\n }\n}\n";
    let picked = format!("in audio\nout audio\n{kinds}process {{\n diffuser dif[2]\n out = dif[lane].run(in)\n}}\n");
    let named =
        format!("in audio\nout audio\n{kinds}process {{\n diffuser dif[2]\n out = lane == 0 ? dif[0].run(in) : dif[1].run(in)\n}}\n");
    let (a, b) = (through("objects-picked", &picked, &[]), through("objects-named", &named, &[]));
    assert!(a == b, "{}", first_difference(&a, &b));
    // and the two sides are two objects: each counts only its own samples
    let counted = through(
        "objects-count",
        &format!("in audio\nout audio\n{kinds}process {{\n diffuser dif[2]\n let y = dif[lane].run(0)\n out = y\n}}\n"),
        &[],
    );
    assert!((counted.left[99] as f64 - 100.0 * 0.000001).abs() < 1e-9, "{}", counted.left[99]);
    assert_eq!(counted.left[99], counted.right[99]);
}

#[test]
fn a_library_is_shared_by_nodes() {
    let lib = "object gain {\n var g = 1\n fn run(x, k) {\n g = k\n x * g * half(1)\n }\n}\nfn half(x) = x / 2\n";
    let user = "in audio\nout audio\nuse \"lib/tools.lib\"\nprocess {\n gain a\n out = a.run(in, 2)\n}\n";
    let a = through("library", user, &[("lib/tools.lib", lib)]);
    let b = through("library-not", "in audio\nout audio\nprocess {\n out = in\n}\n", &[]);
    assert!(a == b, "{}", first_difference(&a, &b));
    // A mistake in it is the library's, at its line.
    let e = mistakes(
        "library-mistake",
        &[
            ("graph", "x -> out\n"),
            ("nodes/x.node", "out audio\nuse \"lib/bad.lib\"\nprocess {\n out = 0\n}\n"),
            ("lib/bad.lib", "object o {\n fn run(x) {\n x + nope\n }\n}\n"),
        ],
    );
    assert!(e.iter().any(|m| m.starts_with("lib/bad.lib:3:") && m.contains("nope")), "{e:?}");
    let e = mistakes(
        "library-knob",
        &[
            ("graph", "x -> out\n"),
            ("nodes/x.node", "out audio\nuse \"lib/k.lib\"\nprocess {\n out = 0\n}\n"),
            ("lib/k.lib", "knob a 0 .. 1 = 0\n"),
        ],
    );
    assert!(e.iter().any(|m| m.contains("`knob` belongs in a node")), "{e:?}");
    let e =
        mistakes("library-none", &[("graph", "x -> out\n"), ("nodes/x.node", "out audio\nuse \"lib/none.lib\"\nprocess {\n out = 0\n}\n")]);
    assert!(e.iter().any(|m| m.starts_with("nodes/x.node:2:") && m.contains("could not be read")), "{e:?}");
}

#[test]
fn a_pattern_can_be_played_transposed() {
    // `riff` is A4; played 12 up it is A5, and inside a pattern played 7 up, E6 (twice transposed).
    let p = project(
        "transpose",
        &[
            ("graph", "keys -> out\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate * freq\n}\n"),
            ("score/riff.pat", "length 1\n0 keys note A4 len 1\n"),
            ("score/up.pat", "length 1\n0 riff play transpose 12\n"),
            ("score/song.pat", "length 3\n0 riff play\n1 riff play transpose 12\n2 up play transpose 7\n"),
        ],
    );
    let a = song(&p);
    let at = |beat: f64| a.left[(beat * 24000.0) as usize + 100] as f64;
    assert!((at(0.0) - 440.0).abs() < 1e-3);
    assert!((at(1.0) - 880.0).abs() < 1e-3);
    assert!((at(2.0) - 440.0 * 2f64.powf(19.0 / 12.0)).abs() < 1e-2, "{}", at(2.0));
}

#[test]
fn a_pattern_can_be_played_softer_and_alone_at_a_tempo() {
    // The voice gives its velocity. `riff` at 0.8, played at vel 0.5 (0.4), and inside `up`
    // played at 0.5 again (0.2).
    let p = project(
        "pattern-vel",
        &[
            ("graph", "keys -> out\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate * vel\n}\n"),
            ("score/riff.pat", "length 1\n0 keys note A4 len 1 vel 0.8\n"),
            ("score/up.pat", "length 1\n0 riff play vel 0.5\n"),
            ("score/song.pat", "length 3\n0 riff play\n1 riff play vel 0.5\n2 up play vel 0.5\n"),
        ],
    );
    let a = song(&p);
    let at = |beat: f64| a.left[(beat * 24000.0) as usize + 100] as f64;
    assert!(
        (at(0.0) - 0.8).abs() < 1e-6 && (at(1.0) - 0.4).abs() < 1e-6 && (at(2.0) - 0.2).abs() < 1e-6,
        "{} {} {}",
        at(0.0),
        at(1.0),
        at(2.0)
    );
    // `up` alone, at 60 BPM: its one beat lasts a second.
    let alone = render(&p, &Request { start: Start::Pattern { name: "up".into(), tempo: Some(60.0) }, ..Request::default() }).unwrap();
    assert_eq!(alone.end_frame, 48000);
    assert!((alone.left[40000] as f64 - 0.4).abs() < 1e-6);
}

#[test]
fn several_sounds_are_picked_as_they_play() {
    // Three sounds, each a steady level (0.1, 0.2, 0.3); a note picks one by its pitch (C4 the
    // first): read as `t[k]`, and by number through an object of a library that is only handed
    // the first sound's number and how many there are.
    let dir = folder("sound-arrays");
    std::fs::create_dir_all(dir.join("sounds")).unwrap();
    for (k, level) in [0.1f32, 0.2, 0.3].iter().enumerate() {
        let spec = hound::WavSpec { channels: 1, sample_rate: 48000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
        let mut w = hound::WavWriter::create(dir.join(format!("sounds/t{k}.wav")), spec).unwrap();
        for _ in 0..48000 * (k + 1) {
            w.write_sample(*level).unwrap();
        }
        w.finalize().unwrap();
    }
    write(
        &dir,
        &[
            ("graph", "keys -> out\nkeys2 -> out\n"),
            (
                "nodes/keys.node",
                "in notes\nout audio\nsound t [\"sounds/t0.wav\",\n  \"sounds/t1.wav\", \"sounds/t2.wav\"]\n\
                 voice {\n let k = pitch - 60\n outl = gate * t[k].read(age)\n outr = gate * (t[k].length * 0.01 + t.count * 0.001)\n}\n",
            ),
            (
                "nodes/keys2.node",
                "in notes\nout audio\nuse \"lib/s.lib\"\nsound t [\"sounds/t0.wav\", \"sounds/t1.wav\", \"sounds/t2.wav\"]\n\
                 voice {\n sampler s\n outl = gate * s.play(t.id, t.count, pitch - 60, age)\n outr = 0\n}\n",
            ),
            ("lib/s.lib", "object sampler {\n fn play(first, n, k, at) {\n sound_read(first + k % n, at)\n }\n}\n"),
            ("score/song.pat", "length 3\n0 keys note C4 len 1\n1 keys note C#4 len 1\n2 keys note D4 len 1\n"),
            ("score/other.pat", "length 3\n0 keys2 note C4 len 1\n1 keys2 note C#4 len 1\n2 keys2 note D4 len 1\n"),
        ],
    );
    let p = load(&dir).unwrap();
    let a = song(&p);
    let at = |beat: f64| (a.left[(beat * 24000.0) as usize + 100] as f64, a.right[(beat * 24000.0) as usize + 100] as f64);
    for (beat, level, seconds) in [(0.0, 0.1, 1.0), (1.0, 0.2, 2.0), (2.0, 0.3, 3.0)] {
        let (l, r) = at(beat);
        assert!((l - level).abs() < 1e-6 && (r - (seconds * 0.01 + 0.003)).abs() < 1e-6, "{beat}: {l} {r}");
    }
    let b = render(&p, &Request { start: Start::Pattern { name: "other".into(), tempo: None }, ..Request::default() }).unwrap();
    for (beat, level) in [(0.0, 0.1), (1.0, 0.2), (2.0, 0.3)] {
        let l = b.left[(beat * 24000.0) as usize + 100] as f64;
        assert!((l - level).abs() < 1e-6, "{beat}: {l}");
    }
    let interpreted =
        render(&p, &Request { start: Start::Pattern { name: "other".into(), tempo: None }, interpret: true, ..Request::default() })
            .unwrap();
    assert!(b == interpreted);
    // Mistakes: several read without saying which; one past the end; numbers with no sounds.
    let e = mistakes(
        "sound-arrays-wrong",
        &[
            ("graph", "x -> out\n"),
            ("nodes/x.node", "out audio\nprocess {\n out = sound_read(0, 0)\n}\n"),
            ("score/song.pat", "length 1\n"),
        ],
    );
    assert!(e.iter().any(|m| m.contains("declares none")), "{e:?}");
}

#[test]
fn the_bassline_is_heard_note_for_note() {
    let p = project("hear-bass", &starter::FILES);
    let r = render(&p, &Request { tap: Some("bass".into()), ..Request::default() }).unwrap();
    let heard = plaindaw::listen::notes(&r);
    // bassline.pat: A1, A1, C2, A1 (straight after C2: heard by its pitch), F1, F1, G1, E1.
    let want = [(0.0, 33.0), (0.75, 33.0), (1.5, 36.0), (2.0, 33.0), (4.0, 29.0), (4.75, 29.0), (5.5, 31.0), (6.0, 28.0)];
    for (h, (beat, key)) in heard.iter().zip(want) {
        let got = 69.0 + 12.0 * (h.pitch_hz.unwrap() / 440.0).log2();
        assert!((h.beat - beat).abs() < 0.05 && (got - key).abs() < 0.1, "{h:?} for {beat} {key}");
    }
    assert!(heard.len() >= 8);
}

#[test]
fn a_comparison_finds_where_an_edit_took_effect() {
    let before = song(&project("compare-a", &starter::FILES));
    let moved: Vec<(&str, String)> = starter::FILES
        .iter()
        .map(|(p, t)| (*p, if *p == "score/song.pat" { t.replace("16 chords", "20 chords") } else { t.to_string() }))
        .collect();
    let files: Vec<(&str, &str)> = moved.iter().map(|(p, t)| (*p, t.as_str())).collect();
    let after = song(&project("compare-b", &files));
    let c = plaindaw::listen::compare(&before, &after).unwrap();
    assert!(!c.same);
    assert!((c.differences[0].from_beat - 16.0).abs() < 0.05, "{:?}", c.differences[0]);
    assert!(plaindaw::listen::compare(&before, &before).unwrap().same);
}

#[test]
fn legato_takes_the_held_voice_over_and_glide_slides_from_the_note_before() {
    // 120 bpm: a beat is 24000 samples.
    let p = project(
        "legato",
        &[
            ("graph", "mono -> out\n"),
            (
                "nodes/mono.node",
                "in notes\nout audio\nlegato\nvoice {\n var n = 0\n n += 1\n outl = legato * 1000 + n / rate\n outr = glide(0.5)\n if gate == 0 {\n end\n }\n}\n",
            ),
            // Two notes that touch (the second takes the first's voice over), then one after a gap.
            ("score/song.pat", "0 mono note C4 len 1\n1 mono note G4 len 1\n3 mono note C5 len 1\n"),
        ],
    );
    let a = song(&p);
    let at = |beat: f64| {
        let i = (beat * 24000.0) as usize;
        (a.left[i] as f64, a.right[i] as f64)
    };
    let (l, r) = at(0.5);
    assert!((l - 0.25).abs() < 0.001 && r == 60.0, "{l} {r}"); // not legato; its own pitch to glide from
    let (l, r) = at(1.5);
    assert!((l - 1000.75).abs() < 0.001, "{l}"); // legato, and its state went on from the first note
    assert!((r - 63.5).abs() < 0.001, "{r}"); // half way from C4 to G4
    let (l, r) = at(3.5);
    assert!((l - 0.25).abs() < 0.001, "{l}"); // after a gap: a fresh start
    assert!((r - 69.5).abs() < 0.001, "{r}"); // still gliding, from G4 (the note before) to C5
}

#[test]
fn a_side_input_hears_another_node() {
    let p = project(
        "side",
        &[
            ("graph", "src -> duck.key\nduck -> out\n"),
            ("nodes/src.node", "out audio\nprocess {\n out = lane == 0 ? 0.25 : -0.5\n}\n"),
            ("nodes/duck.node", "out audio\nside key\nprocess {\n out = key + (lane == 0 ? key.r : key.l) * 10\n}\n"),
            ("score/song.pat", "length 1\n"),
        ],
    );
    let a = song(&p);
    assert_eq!((a.left[100], a.right[100]), (0.25 - 5.0, -0.5 + 2.5));
    let m = mistakes(
        "side-mistakes",
        &[
            ("graph", "src -> duck.kye\nsrc -> duck\nduck -> out\n"),
            ("nodes/src.node", "out audio\nprocess {\n out = 0\n}\n"),
            ("nodes/duck.node", "out audio\nside key\nprocess {\n out = key\n}\n"),
        ],
    )
    .join("\n");
    assert!(m.contains("no side input `kye` (it has key)") && m.contains("Did you mean `key`"), "{m}");
    assert!(m.contains("`duck` takes no sound: it would need `in audio`"), "{m}");
}

#[test]
fn a_supersaw_made_in_a_loop_plays_its_note() {
    let p = project(
        "supersaw",
        &[
            ("graph", "saws -> out\n"),
            (
                "nodes/saws.node",
                "in notes\nout audio\nknob spread 0 .. 1 = 0.3\nfn cents(c) = pow(2, c / 1200)\nvoice {\n var ph[7] = noise() * 0.5 + 0.5\n \
                 let detune = [-21, -13, -6, 0, 6, 13, 21]\n env e\n let s = 0\n for i in 0 .. ph.length - 1 {\n \
                 let step = freq * cents(detune[i] * spread) / rate\n ph[i] = wrap(ph[i] + step)\n s += blsaw(ph[i], step)\n }\n \
                 out = s / 7 * e.adsr(0.01, 0.1, 0.8, 0.1) * 0.5\n}\n",
            ),
            ("score/song.pat", "0 saws note A3 len 2\n"),
        ],
    );
    let a = song(&p);
    assert!(a.warnings.is_empty(), "{:?}", a.warnings);
    let m = measure(&a);
    let pitch = m.pitch_hz.expect("a pitch");
    assert!((pitch / 220.0 - 1.0).abs() < 0.03, "{pitch}");
}

#[test]
fn a_node_played_but_not_in_the_graph_is_pointed_out() {
    let p = project(
        "unheard",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", SINE),
            ("nodes/lost.node", SINE),
            ("score/song.pat", "0 tone note C4\n0 lost note E4\n"),
        ],
    );
    assert_eq!(p.played_but_not_heard(), [("lost".to_string(), "score/song.pat".to_string())]);
}

#[test]
fn sound_that_goes_round_in_a_circle_comes_back_a_sample_later() {
    const IMPULSE: &str = "out audio\nprocess {\n var n = 0\n n += 1\n out = n == 1 ? 1 : 0\n}\n";
    const HALF: &str = "in audio\nout audio\nprocess {\n out = in * 0.5\n}\n";
    // A node into itself: 1, then half of it again each sample.
    let p = project(
        "feedback",
        &[
            ("graph", "imp -> fb -> out\nfb -> fb\n"),
            ("nodes/imp.node", IMPULSE),
            ("nodes/fb.node", HALF),
            ("score/song.pat", "length 1\n"),
        ],
    );
    let a = song(&p);
    assert_eq!(a.left[..4], [0.5, 0.25, 0.125, 0.0625]);
    // Round two nodes: a hears the impulse and b; b hears a.
    let files = [
        ("graph", "imp -> a -> b -> out\nb -> a\n"),
        ("nodes/imp.node", IMPULSE),
        ("nodes/a.node", HALF),
        ("nodes/b.node", HALF),
        ("score/song.pat", "length 1\n"),
    ];
    let p = project("feedback2", &files);
    let a = song(&p);
    assert_eq!(a.left[..4], [0.25, 0.0625, 0.015625, 0.00390625]);
    // The same to the bit, whatever the size of the blocks.
    for size in [1usize, 7, 64] {
        let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
        let (mut l, mut r) = (vec![0f32; size], vec![0f32; size]);
        let mut got = Vec::new();
        while got.len() < 1000 {
            s.render_block(&mut l, &mut r);
            got.extend_from_slice(&l);
        }
        assert_eq!(&got[..1000], &a.left[..1000], "blocks of {size}");
    }
}

#[test]
fn commands_to_one_note_move_only_that_note() {
    // 120 bpm: a beat is 24000 samples. The voice gives its pitch on the left, its `press` on the right.
    const TONE: &str =
        "in notes\nout audio\nexpression press 0 .. 1 = 0.25\nvoice {\n outl = pitch\n outr = press\n if gate == 0 {\n end\n }\n}\n";
    let p = project(
        "per-note",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", TONE),
            (
                "score/song.pat",
                "0 tone note C4 len 4 as a\n0 tone note E4 len 4 as b\n1 a bend 2 over 1\n2 b set press 1\n3 a ramp press -> 0.75 over 1\n",
            ),
        ],
    );
    let a = song(&p);
    let at = |beat: f64| {
        let i = (beat * 24000.0) as usize;
        (a.left[i] as f64, a.right[i] as f64)
    };
    assert_eq!(at(0.5), (124.0, 0.5)); // C4 + E4; both presses at their start
    assert!((at(1.5).0 - 125.0).abs() < 1e-3); // a half way up its bend, b where it was
    assert_eq!(at(2.5), (126.0, 1.25)); // a bent 2; b's press set
    assert!((at(3.5).1 - 1.5).abs() < 1e-3); // a's press half way to 0.75, b's at 1
                                             // A jump into the middle: the notes started there as they would be.
    let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
    s.seek(60000); // beat 2.5
    let (mut l, mut r) = ([0f32; 1], [0f32; 1]);
    s.render_block(&mut l, &mut r);
    assert_eq!((l[0], r[0]), (126.0, 1.25));
    // A pattern played twice: two notes named `a`, each moved by its own commands.
    let p = project(
        "per-note-twice",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", TONE),
            ("score/song.pat", "0 p play\n2 p play\n"),
            ("score/p.pat", "length 2\n0 tone note C4 len 2 as a\n1 a bend 1\n"),
        ],
    );
    let a = song(&p);
    let pitch = |beat: f64| a.left[(beat * 24000.0) as usize];
    assert_eq!([pitch(0.5), pitch(1.5), pitch(2.5), pitch(3.5)], [60.0, 61.0, 60.0, 61.0]);
}

#[test]
fn commands_to_one_note_are_checked() {
    const TONE: &str = "in notes\nout audio\nexpression press 0 .. 1 = 0\nknob gain 0 .. 1 = 1\nvoice {\n out = press\n}\n";
    let m = |name: &str, pat: &str| {
        mistakes(name, &[("graph", "tone -> out\n"), ("nodes/tone.node", TONE), ("score/song.pat", pat)]).join("\n")
    };
    assert!(m("pn1", "0 tone note C4\n0 tone bend 2\n").contains("name it with `as`"));
    assert!(m("pn2", "1 tone note C4 as a\n0 a bend 2\n").contains("starts at beat 1"));
    assert!(m("pn3", "0 tone note C4 as a\n1 a set pres 1\n").contains("no per-note value `pres`: it has press"));
    assert!(m("pn4", "0 tone note C4 as a\n1 a set gain 1\n").contains("is a knob of the node"));
    assert!(m("pn5", "0 tone note C4 as a\n1 a set press 3\n").contains("goes from 0 to 1, not to 3"));
    assert!(m("pn6", "0 tone note C4 as tone\n").contains("name of something else"));
    assert!(m("pn7", "0 tone note C4 as a\n0 tone note E4 as a\n").contains("names two notes"));
    assert!(m("pn8", "0 tone note C4 as a\n1 a note D4\n").contains("takes `bend`, `set` and `ramp`"));
}

#[test]
fn sound_code_that_sets_both_sides_runs_once_for_both() {
    // A ping-pong: the left side's echo goes right, the right side's left; both sides worked out
    // in one run.
    let p = project(
        "stereo-process",
        &[
            ("graph", "imp -> pp -> out\n"),
            ("nodes/imp.node", "out audio\nprocess {\n var n = 0\n n += 1\n out = n == 1 ? 1 : 0\n}\n"),
            (
                "nodes/pp.node",
                "in audio\nout audio\nprocess {\n delay l 1\n delay r 1\n let fromr = r.read(10 / rate)\n let froml = l.read(10 / rate)\n \
                 l.write(inl + fromr * 0.5)\n r.write(froml * 0.5)\n outl = froml\n outr = fromr\n}\n",
            ),
            ("score/song.pat", "length 1\n"),
        ],
    );
    let a = song(&p);
    let (l, r) = (&a.left, &a.right);
    assert_eq!((l[10], r[10]), (1.0, 0.0)); // the impulse, 10 samples late, on the left
    assert_eq!((l[20], r[20]), (0.0, 0.5)); // then on the right
    assert_eq!((l[30], r[30]), (0.25, 0.0)); // then left again
}

#[test]
fn a_spectral_filter_written_in_the_language() {
    // Overlap-add by hand: a Hann window, 4 frames over each sample, `fft`, a brick wall above
    // bin 40 (about 1.9 kHz), `ifft`, the window again. 500 Hz goes through, 1024 samples late;
    // 8 kHz does not.
    const SPECTRAL: &str = "in audio
out audio
process {
  var input[1024] = 0
  var at = 0
  var count = 0
  var re[1024] = 0
  var im[1024] = 0
  var acc[2048] = 0
  var out_at = 0
  input[at] = in
  at = (at + 1) % 1024
  count += 1
  if count % 256 == 0 {
    for i in 0 .. 1023 {
      re[i] = input[(at + i) % 1024] * (0.5 - 0.5 * cos(tau * i / 1024))
      im[i] = 0
    }
    fft(re, im)
    for k in 41 .. 983 {
      re[k] = 0
      im[k] = 0
    }
    ifft(re, im)
    for i in 0 .. 1023 {
      acc[(out_at + 1 + i) % 2048] += re[i] * (0.5 - 0.5 * cos(tau * i / 1024)) / 1.5
    }
  }
  out = acc[out_at]
  acc[out_at] = 0
  out_at = (out_at + 1) % 2048
}
";
    let p = project(
        "spectral",
        &[
            ("graph", "src -> spectral -> out\n"),
            (
                "nodes/src.node",
                "out audio\nprocess {\n var n = 0\n n += 1\n out = sin(tau * 500 * n / rate) + sin(tau * 8000 * n / rate)\n}\n",
            ),
            ("nodes/spectral.node", SPECTRAL),
            ("score/song.pat", "length 2\n"),
        ],
    );
    let a = song(&p);
    for (t, &got) in a.left.iter().enumerate().take(20000).skip(4000) {
        let want = (std::f64::consts::TAU * 500.0 * (t as f64 - 1023.0) / 48000.0).sin();
        assert!((got as f64 - want).abs() < 1e-3, "{t}: {got} {want}");
    }
}

#[test]
fn state_objects_can_be_picked_as_the_sound_plays() {
    // Filters and delays named by a number, and the same picked by a loop's counter as the sound
    // plays (one of them round past the end): the same sound.
    let known = "in audio\nout audio\nprocess {\n filter f[3]\n delay d[2] 0.01\n d[0].write(in)\n d[1].write(in)\n \
                 let s = f[0].lp(in, 300, 1) + f[1].hp(in, 2000, 1) + f[2].bp(in, 800, 2)\n out = s + d[0].read(0.001) + d[1].read(0.002)\n}\n";
    let picked = "in audio\nout audio\nknob n 1 .. 3 = 3\nprocess {\n filter f[3]\n delay d[2] 0.01\n for k in 0 .. n - 2 {\n d[k].write(in)\n }\n \
                  let s = 0\n for i in 0 .. n - 1 {\n if i == 0 {\n s += f[i].lp(in, 300, 1)\n }\n if i == 1 {\n s += f[i + 3].hp(in, 2000, 1)\n }\n \
                  if i == 2 {\n s += f[i].bp(in, 800, 2)\n }\n }\n let e = 0\n for k in 0 .. n - 2 {\n e += d[k].read(0.001 * (k + 1))\n }\n out = s + e\n}\n";
    let render_with = |name: &str, fx: &str| {
        song(&project(
            name,
            &[
                ("graph", "src -> fx -> out\n"),
                ("nodes/src.node", "out audio\nprocess {\n out = noise()\n}\n"),
                ("nodes/fx.node", fx),
                ("score/song.pat", "length 1\n"),
            ],
        ))
    };
    let (a, b) = (render_with("objects-known", known), render_with("objects-picked", picked));
    assert!(a.left.iter().any(|&x| x != 0.0));
    assert!(a == b, "{}", first_difference(&a, &b));
}

#[test]
fn sound_code_can_hold_its_notes_itself() {
    // No `voice`: the sound code reads the notes held, and plays them its own way (here, it gives
    // how many there are, and their pitches' sum, and the newest's id and age).
    let p = project(
        "held",
        &[
            ("graph", "poly -> out\n"),
            (
                "nodes/poly.node",
                "in notes\nout audio\nexpression press 0 .. 1 = 0.5\nprocess {\n let s = 0\n for k in 0 .. note_count() - 1 {\n s += note_pitch(k)\n }\n \
                 outl = note_count() * 1000 + s\n outr = note_count() > 0 ? note_id(note_count() - 1) * 100 + note_age(note_count() - 1) + note_value(0, 1) * 10 : 0\n}\n",
            ),
            ("score/song.pat", "length 4\n0 poly note C4 len 2 as a\n1 poly note E4 len 2\n1.5 a bend 1\n"),
        ],
    );
    let a = song(&p);
    let at = |beat: f64| {
        let i = (beat * 24000.0) as usize;
        (a.left[i] as f64, a.right[i] as f64)
    };
    assert_eq!(at(0.5).0, 1060.0); // one note, C4
    assert!((at(0.5).1 - (0.0 * 100.0 + 0.25 + 5.0)).abs() < 1e-3, "{}", at(0.5).1); // id 0, 0.25 s in, press 0.5
    assert_eq!(at(1.25).0, 2124.0); // C4 and E4
    assert_eq!(at(1.75).0, 2125.0); // C4 bent a semitone
    assert_eq!(at(2.5).0, 1064.0); // C4 let go: E4 alone
    assert_eq!(at(3.5).0, 0.0);
}

#[test]
fn instruments_are_compiled_to_native_code() {
    // (so that comparing compiled and interpreted compares something)
    let p = project("native", &starter::FILES);
    for n in p.nodes.values() {
        assert!(n.voice.iter().chain(&n.process).all(|prog| prog.native.is_some()), "{} was not compiled", n.name);
    }
    // A loop that does not end is stopped, compiled as interpreted, and reported.
    let p = project(
        "runaway",
        &[
            ("graph", "spin -> out\n"),
            ("nodes/spin.node", "out audio\nprocess {\n while 1 {\n }\n out = 0.5\n}\n"),
            ("score/song.pat", "length 0.01\n"),
        ],
    );
    assert!(p.nodes["spin"].process.as_ref().unwrap().native.is_some());
    let a = song(&p);
    assert!(a.warnings.iter().any(|w| w.contains("did not end")), "{:?}", a.warnings);
}

#[test]
fn a_song_is_read_as_an_edit_would_leave_it_with_nothing_written() {
    let files = [
        ("graph", "lead -> out\n"),
        ("nodes/lead.node", "in notes\nout audio\nvoice {\n out = gate * 0.1\n}\n"),
        ("score/song.pat", "length 4\n0 riff play\n"),
        ("score/riff.pat", "length 4\n0 lead note C4 len 2 as a\n1 a bend 2\n"),
    ];
    let dir = folder("load-with");
    write(&dir, &files);
    let with = |changed: &[(&str, Option<&str>)]| {
        let changed: Vec<(String, Option<String>)> = changed.iter().map(|(r, t)| (r.to_string(), t.map(String::from))).collect();
        plaindaw::project::load_with(&dir, &changed)
    };
    // The named note taken out: its bend names no note any more, a mistake.
    let e = with(&[("score/riff.pat", Some("length 4\n1 a bend 2\n"))]).unwrap_err();
    assert!(e.iter().any(|d| d.to_string().starts_with("score/riff.pat:2")), "{e:?}");
    // A new pattern, played: there, as it would be; the folder untouched.
    let p = with(&[("score/verse.pat", Some("length 4\n")), ("score/song.pat", Some("length 8\n0 riff play\n4 verse play\n"))]).unwrap();
    assert!(p.patterns.contains_key("verse") && !dir.join("score/verse.pat").exists());
    // A pattern taken away: gone (and the song that plays it says so).
    assert!(with(&[("score/riff.pat", None)]).is_err());
    assert!(load(&dir).is_ok());
}

/// A one-second recording at 48 kHz that says where it is: 0 to 1 over its length.
fn ramp_wav(dir: &Path) {
    std::fs::create_dir_all(dir.join("sounds")).unwrap();
    let spec = hound::WavSpec { channels: 1, sample_rate: 48000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(dir.join("sounds/ramp.wav"), spec).unwrap();
    for i in 0..48000 {
        w.write_sample(i as f32 / 48000.0).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
fn feed_sends_a_whole_recording_into_a_node_that_takes_sound() {
    // At 120 BPM a beat is 0.5 s: 24000 samples. The effect halves what comes in.
    let dir = folder("feed");
    ramp_wav(&dir);
    write(
        &dir,
        &[
            ("graph", "fx -> out\n"),
            ("nodes/fx.node", "in audio\nout audio\nprocess {\n out = in * 0.5\n}\n"),
            ("score/take.pat", "0 fx feed \"sounds/ramp.wav\"\n"),
            ("score/song.pat", "length 8\n1 fx feed \"sounds/ramp.wav\"\n4 take play len 1 vel 0.5\n"),
        ],
    );
    let p = load(&dir).unwrap();
    let r = song(&p);
    let at = |i: usize| r.left[i];
    assert_eq!(at(24000 - 1), 0.0);
    assert!((at(24000 + 12000) - 0.25 * 0.5).abs() < 1e-5, "{}", at(36000));
    // (the whole of it, then nothing)
    assert!(at(24000 + 47999) > 0.49 && at(24000 + 48000 + 10) == 0.0);
    // In a pattern played for one beat, half as loud: the recording as it is, cut where the
    // pattern ends (one beat: half a second).
    assert!((at(96000 + 12000) - 0.25 * 0.5).abs() < 1e-5, "{}", at(108000));
    assert!(at(96000 + 23999) > 0.24 && at(96000 + 24000) == 0.0, "{} {}", at(96000 + 23999), at(96000 + 24000));
    // Jumped into, it goes on from where it would be.
    let mut s = Song::new(&p, &Start::default(), None, 48000).unwrap();
    s.seek(24000 + 12000);
    let (mut l, mut rr) = ([0f32; 64], [0f32; 64]);
    s.render_block(&mut l, &mut rr);
    assert!((l[0] - 0.25 * 0.5).abs() < 1e-5, "{}", l[0]);
}

#[test]
fn feed_mistakes_are_said_where_they_are() {
    let dir = folder("feed-wrong");
    ramp_wav(&dir);
    let wrong = |pat: &str| {
        write(
            &dir,
            &[
                ("graph", "fx -> out\nkeys -> out\n"),
                ("nodes/fx.node", "in audio\nout audio\nprocess {\n out = in\n}\n"),
                ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate\n}\n"),
                ("score/take.pat", "length 1\n"),
                ("score/song.pat", pat),
            ],
        );
        load(&dir).err().unwrap_or_default().into_iter().map(|d| d.to_string()).collect::<Vec<_>>().join("\n")
    };
    assert!(wrong("0 keys feed \"sounds/ramp.wav\"\n").contains("takes no sound"));
    let missing = wrong("0 fx feed \"sounds/none.wav\"\n");
    assert!(missing.contains("song.pat:1:11") && missing.contains("none.wav"), "{missing}");
    assert!(wrong("0 fx feed notes.txt\n").contains("not a WAV file"));
    assert!(wrong("0 fx feed\n").contains("needs a sound file"));
    assert!(wrong("0 fx feed \"sounds/ramp.wav\" vel 0.5\n").contains("takes only the sound file"));
    assert!(wrong("0 take feed \"sounds/ramp.wav\"\n").contains("is a pattern"));
}

#[test]
fn the_tempo_ramps_as_a_knob_does() {
    use plaindaw::score::Shape;
    use plaindaw::timeline::{TempoChange, TempoMap};
    // 120 to 60 BPM over 4 beats, straight: the seconds are 60/bpm added up, 2 ln 2 for the ramp.
    let t = TempoMap::with(&[TempoChange::Ramp { beat: 0.0, from: None, to: 60.0, over: 4.0, shape: Shape::Linear }]);
    let ramp = 4.0 * 60.0 / 60.0 * (2.0f64).ln(); // ∫ 60 / (120 - 15 b) db over 0..4
    assert!((t.seconds(4.0) - ramp).abs() < 1e-6, "{}", t.seconds(4.0));
    assert!((t.seconds(6.0) - ramp - 2.0).abs() < 1e-6);
    assert_eq!(t.tempo_at(2.0), 90.0);
    assert_eq!(t.tempo_at(9.0), 60.0);
    for beat in [0.0, 0.3, 1.7, 3.999, 4.0, 5.5] {
        assert!((t.beat(t.seconds(beat)) - beat).abs() < 1e-9, "{beat}");
    }
    // A change cuts a ramp still going; a step change is as before.
    let cut = TempoMap::with(&[
        TempoChange::Ramp { beat: 0.0, from: Some(100.0), to: 200.0, over: 8.0, shape: Shape::Smooth },
        TempoChange::At { beat: 2.0, bpm: 60.0 },
    ]);
    assert_eq!(cut.tempo_at(5.0), 60.0);
    assert!((cut.seconds(4.0) - cut.seconds(2.0) - 2.0).abs() < 1e-9);
    assert_eq!(TempoMap::new(&[(0.0, 60.0), (4.0, 120.0)]).seconds(6.0), 5.0);
}

#[test]
fn notes_follow_a_tempo_ramp_and_the_clock_says_what_it_takes() {
    let files = |song: &str| {
        vec![
            ("graph", "keys -> out\n".to_string()),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate\n}\n".to_string()),
            ("score/song.pat", song.to_string()),
        ]
    };
    let make = |name: &str, song: &str| {
        let f = files(song);
        let refs: Vec<(&str, &str)> = f.iter().map(|(a, b)| (*a, b.as_str())).collect();
        (project(name, &refs), mistakes(&format!("{name}-m"), &refs))
    };
    // From 120 to 60 over 4 beats: the note at beat 4 starts 2 ln 2 s in.
    let (p, _) = make("tempo-ramp", "length 6\n0 clock ramp tempo 120 -> 60 over 4\n4 keys note C4 len 1\n");
    let r = song(&p);
    let start = r.left.iter().position(|v| *v > 0.5).unwrap() as f64 / 48000.0;
    assert!((start - 4.0 * (2.0f64).ln()).abs() < 1.0 / 48000.0 + 1e-6, "{start}");
    let wrong = |song: &str| {
        let f = files(song);
        let refs: Vec<(&str, &str)> = f.iter().map(|(a, b)| (*a, b.as_str())).collect();
        mistakes("tempo-wrong", &refs).join("\n")
    };
    assert!(wrong("0 clock ramp tempo 120 -> 2000 over 4\n").contains("1 to 1000"));
    assert!(wrong("0 clock ramp speed -> 90 over 4\n").contains("ramp tempo"));
    assert!(wrong("0 clock set tempo 90\n").contains("ramp tempo"));
}

#[test]
fn a_patterns_length_cuts_what_sounds_past_it() {
    // A 4-beat note in a 2-beat pattern ends at beat 2 (1 s at 120 BPM); the recording fed at
    // beat 1 too (half a second of it).
    let dir = folder("length-cuts");
    ramp_wav(&dir);
    write(
        &dir,
        &[
            ("graph", "keys -> out\nfx -> out\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate\n}\n"),
            ("nodes/fx.node", "in audio\nout audio\nprocess {\n out = in\n}\n"),
            ("score/short.pat", "length 2\n0 keys note C4 len 4\n1 fx feed \"sounds/ramp.wav\"\n"),
            ("score/song.pat", "length 4\n0 short play\n"),
        ],
    );
    let r = song(&load(&dir).unwrap());
    // (the note's gate: 1 until beat 2; the recording: from beat 1 to 2)
    assert!(r.left[47999] > 0.99 && r.left[48010] < 0.01, "{} {}", r.left[47999], r.left[48010]);
    assert!(r.left[24000 + 12000] > 1.2 && r.left[24000 + 12000] < 1.3, "{}", r.left[36000]);
}
