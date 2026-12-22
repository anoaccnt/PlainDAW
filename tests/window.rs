//! Every view drawn without a window, on projects as they come: whole, empty, odd, broken.

use std::path::{Path, PathBuf};

use plaindaw::project::load;
use plaindaw::starter;
use plaindaw::window::layout::{song_blocks, song_spans};
use plaindaw::window::{draw_all, Ask, Cx};

fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("window-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    dir
}

/// A few frames of every view, for each pattern and node picked in turn: nothing may panic.
fn draw(dir: &Path) {
    let project = load(dir).ok();
    let blocks = project.as_ref().map(song_blocks).unwrap_or_default();
    let spans = project.as_ref().map(song_spans).unwrap_or_default();
    let ctx = egui::Context::default();
    let mut patterns: Vec<String> = project.as_ref().map(|p| p.patterns.keys().cloned().collect()).unwrap_or_default();
    patterns.push("song".into());
    patterns.push("nonesuch".into());
    let mut nodes: Vec<Option<String>> = project.as_ref().map(|p| p.nodes.keys().cloned().map(Some).collect()).unwrap_or_default();
    nodes.push(None);
    nodes.push(Some("nonesuch".into()));
    for pattern in &patterns {
        for node in &nodes {
            let (mut pattern, mut node, mut asks) = (pattern.clone(), node.clone(), Vec::<Ask>::new());
            for playhead in [None, Some(0.0), Some(5.5), Some(1e6)] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let mut cx = Cx {
                        project: project.as_ref(),
                        blocks: &blocks,
                        spans: &spans,
                        node: &mut node,
                        pattern: &mut pattern,
                        playhead,
                        heard: None,
                        knobs: None,
                        asks: &mut asks,
                    };
                    draw_all(ui, &mut cx, dir);
                });
                out.textures_delta.clear(); // (no GPU to send the font to)
            }
        }
    }
}

#[test]
fn the_starter_project() {
    draw(&folder("starter", &starter::FILES));
}

#[test]
fn an_empty_folder_and_a_broken_one() {
    draw(&folder("empty", &[]));
    draw(&folder("broken", &[("graph", "a -> nowhere\n"), ("nodes/a.node", "out audio\nprocess {\n out = q\n}\n")]));
}

#[test]
fn odd_projects() {
    // A node in no path, a pattern with nothing in it, one with only knob changes, a sound that is not a WAV.
    draw(&folder(
        "odd",
        &[
            ("graph", "tone -> out\n"),
            ("nodes/tone.node", "in notes\nout audio\nknob g 0 .. 1 = 1\nvoice {\n out = sine(age * freq) * g\n}\n"),
            ("nodes/lonely.node", "out audio\nprocess {\n out = 0\n}\n"),
            ("score/song.pat", "0 empty play\n0 knobs play\n2 knobs play\n4 knobs play\n0 clock tempo 90\n"),
            ("score/empty.pat", "# nothing\n"),
            ("score/knobs.pat", "length 2\n0 tone ramp g 0 -> 1 over 2 exp\n1 tone set g 0.5\n"),
            ("sounds/not-a.wav", "this is not a wav file"),
        ],
    ));
}

#[test]
fn the_start_page() {
    // (it only reads: nothing is clicked, so nothing is made)
    let ctx = egui::Context::default();
    let mut page = plaindaw::window::start::StartPage::new();
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            assert!(page.show(ui).is_none());
        });
        out.textures_delta.clear();
    }
}
