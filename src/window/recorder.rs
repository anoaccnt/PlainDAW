//! Recording, at the side of the sound editor (the Files page, a sound open): an input, Record and Stop, a level meter, the song playing along
//! when asked. What is recorded goes to Editing first, where Save as a new sound keeps it
//! (`sounds/recording.wav`, then `recording-2.wav` …).

use super::{theme, Ask};
use crate::record::{input_names, Recorder};

#[derive(Default)]
pub struct RecordPanel {
    /// The inputs there are, read again each time the options open.
    inputs: Option<Vec<String>>,
    recording: Option<Recorder>,
    /// Whether the song plays while recording (to sing or play along to it).
    with_song: bool,
    /// The level shown: the loudest of late, falling back slowly.
    level: f32,
    /// What it has to say (taken by the app into its bar).
    pub said: Option<String>,
    /// Why the last Record could not start (said in the panel, the system's words on hover).
    failed: Option<String>,
    /// What was just recorded (taken by the app, for Editing).
    pub recorded: Option<crate::sounds::Sound>,
}

/// What is said when Record cannot start (the system's own words, under the pointer).
const NO_INPUT: &str = "nothing recorded: no input could record";

impl RecordPanel {
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    fn stop(&mut self, asks: &mut Vec<Ask>) {
        let Some(r) = self.recording.take() else { return };
        if self.with_song {
            asks.push(Ask::Stop);
        }
        let sound = r.stop();
        self.level = 0.0;
        if sound.0.is_empty() {
            self.said = Some("nothing was recorded".into());
            return;
        }
        self.recorded = Some(sound);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, from: f64, asks: &mut Vec<Ask>) {
        let inputs = self.inputs.get_or_insert_with(input_names).clone();
        // (the one chosen in Menu, Sound: tried there, recorded here)
        let chosen = super::app::chosen_input();
        ui.horizontal_wrapped(|ui| {
            ui.heading("Recording");
            let busy = self.recording.is_some();
            if busy {
                if ui.button("Stop").clicked() {
                    self.stop(asks);
                }
            } else if ui.button("Record").on_hover_text("what is recorded goes to Editing; Save keeps it").clicked() {
                match Recorder::start(chosen.as_deref()) {
                    Ok(r) => {
                        self.failed = None;
                        self.said = Some(format!("recording from {}", r.name));
                        self.recording = Some(r);
                        if self.with_song {
                            asks.push(Ask::Play { from });
                        }
                    }
                    Err(e) => {
                        self.said = Some(NO_INPUT.into());
                        self.failed = Some(e);
                    }
                }
            }
            let (seconds, peak) = match &self.recording {
                Some(r) => (r.seconds(), r.level()),
                None => (0.0, 0.0),
            };
            self.level = peak.max(self.level * 0.85);
            ui.monospace(format!("{:>2}:{:05.2}", (seconds / 60.0) as u32, seconds % 60.0));
            theme::meter(ui, self.level);
            // (the input is not changed while it records: the options are not shown then)
            ui.scope(|ui| {
                if busy {
                    ui.set_invisible();
                }
                let input = chosen.clone().unwrap_or_else(|| "the system's input".into());
                let options = ui.menu_button("Options", |ui| {
                    super::theme::menu(ui);
                    ui.menu_button(format!("Input: {input}"), |ui| {
                        super::theme::menu(ui);
                        if ui.selectable_label(chosen.is_none(), "the system's input").clicked() {
                            asks.push(Ask::Input(None));
                            ui.close();
                        }
                        for name in &inputs {
                            if ui.selectable_label(chosen.as_ref() == Some(name), name).clicked() {
                                asks.push(Ask::Input(Some(name.clone())));
                                ui.close();
                            }
                        }
                        if inputs.is_empty() {
                            theme::menu_note(ui, theme::quiet("no sound card inputs found"));
                        }
                    });
                    theme::menu_checkbox(ui, &mut self.with_song, "With the song")
                        .on_hover_text("the song plays while it records, from the beat in the bar");
                });
                if options.response.clicked() {
                    self.inputs = None;
                }
            });
        });
        if let Some(why) = &self.failed {
            ui.label(theme::quiet(NO_INPUT)).on_hover_text(why.as_str());
        }
    }
}
