//! The player, through an output that goes nowhere and keeps what it was given.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use plaindaw::engine::Song;
use plaindaw::player::{open, signature, Event, OutputKind, Player, Range, CEILING};
use plaindaw::project::{load, Project};
use plaindaw::starter;
use plaindaw::timeline::Start;

fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("player-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    dir
}

fn project(dir: &Path) -> Project {
    load(dir).unwrap_or_else(|e| panic!("{e:?}"))
}

fn song(p: &Project) -> Song {
    Song::new(p, &Start::default(), None, 48000).unwrap()
}

/// Waits for an event, at most `seconds`.
fn wait(player: &Player, seconds: f64, want: impl Fn(&Event) -> bool) -> Option<Event> {
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < seconds {
        if let Ok(e) = player.events.recv_timeout(Duration::from_millis(20)) {
            if want(&e) {
                return Some(e);
            }
        }
    }
    None
}

fn tone(gain: f64) -> String {
    format!(
        "in notes\nout audio\nvoice {{\n var ph = 0\n env e\n ph = wrap(ph + freq / rate)\n out = sine(ph) * {gain} * e.adsr(0.001, 0, 1, 0.01)\n}}\n"
    )
}

#[test]
fn what_is_played_is_what_is_rendered() {
    let dir = folder("same", &starter::FILES);
    let p = project(&dir);
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: false, record: Some(record.clone()) }, 48000).unwrap();
    let player = Player::start(song(&p), Range { from: 28.0, to: None, looping: false }, &out);
    assert!(wait(&player, 60.0, |e| *e == Event::Ended).is_some());
    drop(out);
    let heard = record.lock().unwrap().clone();
    // The same, sample for sample, as the song rendered from beat 28.
    let mut s = song(&p);
    let at = s.frame_at(28.0);
    s.seek(at);
    let mut expected = Vec::new();
    let (mut l, mut r) = ([0f32; 64], [0f32; 64]);
    while expected.len() < heard.len() {
        s.render_block(&mut l, &mut r);
        for j in 0..64 {
            expected.push(l[j]);
            expected.push(r[j]);
        }
    }
    assert!(heard.len() > 2 * 48000 * 3, "{}", heard.len()); // the last 4 beats (2.1 s) and the tail
    let first_difference = heard.iter().zip(&expected).position(|(a, b)| a != b);
    assert_eq!(first_difference, None, "the guard acted, or the player went its own way");
}

#[test]
fn a_loop_stays_in_its_range() {
    let dir = folder("loop", &starter::FILES);
    let p = project(&dir);
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: false, record: Some(record.clone()) }, 48000).unwrap();
    let player = Player::start(song(&p), Range { from: 4.0, to: Some(6.0), looping: true }, &out);
    let start = Instant::now();
    let mut beats = Vec::new();
    while record.lock().unwrap().len() < 2 * 48000 * 4 && start.elapsed().as_secs() < 60 {
        beats.push(player.beat());
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(record.lock().unwrap().len() >= 2 * 48000 * 4, "it stopped");
    assert!(player.is_playing());
    // (the position is where the next sample would be: at the loop's end, a sample's rounding past 6)
    let inside = |b: &f64| (4.0..=6.0 + 1e-4).contains(b);
    assert!(beats.iter().all(inside), "{:?}", beats.iter().find(|b| !inside(b)));
    assert!(beats.iter().any(|b| *b < 4.5) && beats.iter().any(|b| *b > 5.5));
}

#[test]
fn a_new_version_takes_over_where_the_old_one_was() {
    let loud = tone(0.5);
    let dir = folder("swap", &[("graph", "t -> out\n"), ("nodes/t.node", &loud), ("score/song.pat", "length 64\n0 t note A4 len 64\n")]);
    let p = project(&dir);
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: true, record: Some(record.clone()) }, 48000).unwrap();
    let player = Player::start(song(&p), Range { from: 0.0, to: None, looping: false }, &out);
    std::thread::sleep(Duration::from_millis(400));
    // The note went on before; after the change it is quieter and its pitch is the same.
    std::fs::write(dir.join("nodes/t.node"), tone(0.1)).unwrap();
    let mut new = song(&project(&dir));
    new.seek(0);
    let before = record.lock().unwrap().len();
    let beat = player.beat();
    player.swap(new);
    std::thread::sleep(Duration::from_millis(400));
    let heard = record.lock().unwrap().clone();
    let peak = |s: &[f32]| s.iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!((peak(&heard[before.saturating_sub(4800)..before]) - 0.5).abs() < 0.01);
    // (what was in the ring still sounds for up to 0.1 s, then the fade, 20 ms)
    let after = &heard[before + 2 * 48000 * 15 / 100..];
    assert!((peak(after) - 0.1).abs() < 0.01, "{}", peak(after));
    assert!(player.beat() > beat, "it did not go on from where it was: {} then {}", beat, player.beat());
}

#[test]
fn the_guard_keeps_live_sound_below_full_scale() {
    let dir = folder("guard", &[("graph", "t -> out\n"), ("nodes/t.node", &tone(3.0)), ("score/song.pat", "0 t note A4 len 1\n")]);
    let p = project(&dir);
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: false, record: Some(record.clone()) }, 48000).unwrap();
    let player = Player::start(song(&p), Range { from: 0.0, to: None, looping: false }, &out);
    assert!(matches!(wait(&player, 30.0, |e| matches!(e, Event::Guarded(_))), Some(Event::Guarded(n)) if n > 0));
    assert!(wait(&player, 30.0, |e| *e == Event::Ended).is_some());
    let peak = record.lock().unwrap().iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(peak <= CEILING as f32 + 1e-6 && peak > 0.9, "{peak}");
}

#[test]
fn the_files_signature_changes_with_the_files_only() {
    let dir = folder("signature", &starter::FILES);
    let a = signature(&dir);
    std::fs::write(dir.join("render.wav"), b"not a part of the project").unwrap();
    std::fs::write(dir.join("notes.txt"), b"nor this").unwrap();
    assert_eq!(signature(&dir), a);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(dir.join("score/beat.pat"), starter::file("score/beat.pat").replace("vel 0.7", "vel 0.6")).unwrap();
    assert_ne!(signature(&dir), a);
}

#[test]
fn a_sound_says_where_it_is_until_its_end_is_heard() {
    // A quarter of a second, through an output paced as a sound card would be.
    let out = open(OutputKind::Null { paced: true, record: None }, 48000).unwrap();
    let n = 12_000;
    let sound = plaindaw::player::SoundPlayer::start(vec![0.1; n], vec![0.1; n], 48000, &out);
    let start = Instant::now();
    let mut last = 0.0;
    while sound.is_playing() && start.elapsed() < Duration::from_secs(5) {
        let at = sound.heard();
        assert!(at >= last && at <= n as f64 + 1.0, "{at} after {last}");
        last = at;
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!sound.is_playing());
    // (it ended once all of it was heard, not when it was all sent: a tenth of a second sooner)
    assert!(start.elapsed() >= Duration::from_millis(230), "{:?}", start.elapsed());
    assert!(sound.heard() >= n as f64 - 1.0);
}

#[test]
fn a_knob_turned_is_heard_at_once_and_kept_through_a_jump() {
    let dir = folder(
        "turn",
        &[
            ("graph", "src -> amp -> out\n"),
            ("nodes/src.node", "out audio\nprocess {\n out = 1\n}\n"),
            ("nodes/amp.node", "in audio\nout audio\nknob gain 0 .. 1 = 0.25\nprocess {\n out = in * gain\n}\n"),
            ("score/song.pat", "length 4\n"),
        ],
    );
    let p = project(&dir);
    let mut s = song(&p);
    s.seek(0);
    let (mut l, mut r) = ([0f32; 64], [0f32; 64]);
    s.render_block(&mut l, &mut r);
    assert_eq!(l[10], 0.25);
    assert!(s.turn("amp", "gain", 0.5));
    s.render_block(&mut l, &mut r);
    assert_eq!(l[10], 0.5);
    // (a jump starts it where it was turned to, not where its code says)
    s.seek(0);
    s.render_block(&mut l, &mut r);
    assert_eq!(l[10], 0.5);
    assert_eq!(s.knob_values("amp"), Some(vec![0.5]));
    assert!(!s.turn("amp", "nope", 1.0) && !s.turn("nobody", "gain", 1.0));
}

#[test]
fn notes_played_live_sound_through_the_graph_with_no_commands() {
    let dir = folder(
        "live",
        &[
            ("graph", "keys -> amp -> out\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate * 0.5\n}\n"),
            ("nodes/amp.node", "in audio\nout audio\nprocess {\n out = in * 0.5\n}\n"),
            ("score/song.pat", "length 4\n0 keys note C4 len 4\n"),
        ],
    );
    let p = project(&dir);
    // (the song's own note is left out: only what is played sounds)
    let mut s = song(&p).live_only();
    s.seek(0);
    let (mut l, mut r) = ([0f32; 64], [0f32; 64]);
    s.render_block(&mut l, &mut r);
    assert!(l.iter().all(|v| *v == 0.0));
    assert!(s.live("keys", 1 << 62, Some((60.0, 1.0))));
    s.render_block(&mut l, &mut r);
    assert_eq!(l[10], 0.25);
    assert!(s.live("keys", 1 << 62, None));
    s.render_block(&mut l, &mut r);
    assert_eq!(l[10], 0.0);
    // (only a node that plays notes takes them; the song goes on far past its end)
    assert!(!s.live("amp", 1, Some((60.0, 1.0))));
    assert!(s.end() > 1 << 40);
}

#[test]
fn a_player_of_only_what_is_played_live() {
    let dir = folder(
        "live-player",
        &[
            ("graph", "keys -> out\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate * 0.5\n}\n"),
            ("score/song.pat", "length 1\n0 keys note C4\n"),
        ],
    );
    let p = project(&dir);
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: true, record: Some(record.clone()) }, 48000).unwrap();
    let player = Player::start(song(&p).live_only(), Range { from: 0.0, to: None, looping: false }, &out);
    std::thread::sleep(Duration::from_millis(150));
    // (nothing yet: the song's own note is not played)
    assert!(record.lock().unwrap().iter().all(|v| *v == 0.0));
    player.live("keys", 7, Some((60.0, 1.0)));
    std::thread::sleep(Duration::from_millis(250));
    let loud = record.lock().unwrap().iter().filter(|v| (**v - 0.5).abs() < 1e-6).count();
    assert!(loud > 1000, "{loud}");
    player.live("keys", 7, None);
    std::thread::sleep(Duration::from_millis(250));
    let n = record.lock().unwrap().len();
    let tail = record.lock().unwrap()[n - 2000..].iter().all(|v| *v == 0.0);
    assert!(tail && player.is_playing());
}

/// Samples heard between a live note sent and its sound, with the ring's lead at `lead`.
fn heard_after(lead: Option<usize>) -> usize {
    let dir = folder(
        &format!("delay-{lead:?}"),
        &[
            ("graph", "keys -> out\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate * 0.5\n}\n"),
            ("score/song.pat", "length 1\n"),
        ],
    );
    let p = project(&dir);
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: true, record: Some(record.clone()) }, 48000).unwrap();
    if let Some(lead) = lead {
        out.ring.set_lead(lead);
    }
    let player = Player::start(song(&p).live_only(), Range { from: 0.0, to: None, looping: false }, &out);
    std::thread::sleep(Duration::from_millis(250));
    let sent = record.lock().unwrap().len() / 2;
    player.live("keys", 7, Some((60.0, 1.0)));
    std::thread::sleep(Duration::from_millis(300));
    let heard = record.lock().unwrap().chunks(2).position(|f| f[0] != 0.0).expect("the note is heard");
    heard - sent
}

#[test]
fn a_short_lead_plays_a_live_note_sooner() {
    // (a tenth of a second at first: safe from hiccups)
    let safe = heard_after(None);
    assert!(safe > 4000, "{safe}");
    // (20 ms, as the delay chosen by default: half of it the ring's lead)
    let short = heard_after(Some(480));
    assert!(short <= 480 + 2 * 64, "{short}");
}

fn through_fx(name: &str) -> PathBuf {
    folder(
        name,
        &[
            ("graph", "fx -> out\nkeys -> out\n"),
            ("nodes/fx.node", "in audio\nout audio\nprocess {\n out = in * 0.5\n}\n"),
            ("nodes/keys.node", "in notes\nout audio\nvoice {\n out = gate * 0.5\n}\n"),
            ("score/song.pat", "length 1\n"),
        ],
    )
}

#[test]
fn sound_from_outside_goes_into_a_node_that_takes_sound_for_one_block() {
    let p = project(&through_fx("feed"));
    let mut s = song(&p).live_only();
    assert!(!s.feed("keys", &[1.0; 64], &[1.0; 64]), "keys takes no sound");
    assert!(s.feed("fx", &[0.5; 64], &[-0.5; 64]));
    let (mut l, mut r) = ([0f32; 64], [0f32; 64]);
    s.render_block(&mut l, &mut r);
    assert!(l.iter().all(|v| *v == 0.25) && r.iter().all(|v| *v == -0.25), "{l:?}");
    // (a block only: then silence again)
    s.render_block(&mut l, &mut r);
    assert!(l.iter().chain(&r).all(|v| *v == 0.0));
}

#[test]
fn a_player_hears_a_live_input_through_a_node_while_it_is_given() {
    let p = project(&through_fx("input"));
    let record = Arc::new(Mutex::new(Vec::new()));
    let out = open(OutputKind::Null { paced: true, record: Some(record.clone()) }, 48000).unwrap();
    let player = Player::start(song(&p).live_only(), Range { from: 0.0, to: None, looping: false }, &out);
    // (a sound card's input, as its callback would: a block every 1.3 ms)
    let ring = Arc::new(plaindaw::player::Ring::new(24000));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (r, s) = (ring.clone(), stop.clone());
    let card = std::thread::spawn(move || {
        while !s.load(std::sync::atomic::Ordering::Relaxed) {
            for _ in 0..64 {
                r.push([0.5, 0.5]);
            }
            std::thread::sleep(Duration::from_micros(1333));
        }
    });
    player.input(Some(plaindaw::player::LiveInput { node: "fx".into(), ring, cushion: 128 }));
    std::thread::sleep(Duration::from_millis(400));
    let heard = record.lock().unwrap().iter().filter(|v| **v == 0.25).count();
    assert!(heard > 10_000, "{heard}");
    player.input(None);
    std::thread::sleep(Duration::from_millis(300));
    let n = record.lock().unwrap().len();
    assert!(record.lock().unwrap()[n - 4000..].iter().all(|v| *v == 0.0));
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    card.join().unwrap();
}

#[test]
fn the_playhead_waits_at_the_end_while_the_song_rings_out() {
    let dir = folder("ring", &starter::FILES);
    let p = project(&dir);
    let s = song(&p);
    let end = s.end_beat();
    let out = open(OutputKind::Null { paced: false, record: None }, 48000).unwrap();
    let player = Player::start(s, Range { from: end - 1.0, to: None, looping: false }, &out);
    let start = Instant::now();
    let (mut last, mut after) = (0.0, false);
    while player.is_playing() && start.elapsed() < Duration::from_secs(30) {
        last = player.beat();
        after |= (last - end).abs() < 1e-3;
        std::thread::sleep(Duration::from_millis(1));
    }
    // (its echo rings on for beats after its end: the playhead stays there meanwhile)
    assert!(!player.is_playing() && after && last <= end + 1e-3, "{last} after {end}");
}
