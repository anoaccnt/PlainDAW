//! Recording, at the side of the sound editor (the Files page, a sound open): an input, Record and Stop, a level meter, the song playing along
//! when asked. What is recorded goes to Editing first, where Save as a new sound keeps it
//! (`sounds/recording.wav`, then `recording-2.wav` …).

use super::{theme, Ask};
use crate::record::{input_names, Recorder};

#[derive(Default)]
pub struct RecordPanel {
    inputs: Option<Vec<String>>,
    /// The input picked (the system's when none).
    input: Option<String>,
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
        ui.horizontal_wrapped(|ui| {
            ui.heading("Recording");
            let busy = self.recording.is_some();
            if busy {
                if ui.button("Stop").clicked() {
                    self.stop(asks);
                }
            } else if ui.button("Record").on_hover_text("what is recorded goes to Editing; Save keeps it").clicked() {
                match Recorder::start(self.input.as_deref()) {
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
            // The level, from -60 dB to 0 dB; past 0 dB, in the colour for what is wrong.
            let (rect, _) = ui.allocate_exact_size(egui::vec2(140.0, 14.0), egui::Sense::hover());
            let t = theme::palette(ui);
            let db = 20.0 * self.level.max(1e-6).log10();
            let part = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            ui.painter().rect_filled(rect, t.round.min(7.0), t.boxes);
            let fill = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * part, rect.height()));
            ui.painter().rect_filled(fill, t.round.min(7.0), if self.level > 1.0 { t.bad } else { t.content });
            ui.painter().rect_stroke(rect, t.round.min(7.0), egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
            // (the input is not changed while it records: the options are not shown then)
            ui.scope(|ui| {
                if busy {
                    ui.set_invisible();
                }
                let input = self.input.clone().unwrap_or_else(|| "the system's input".into());
                ui.menu_button("Options", |ui| {
                    super::theme::menu(ui);
                    ui.menu_button(format!("Input: {input}"), |ui| {
                        super::theme::menu(ui);
                        if ui.selectable_label(self.input.is_none(), "the system's input").clicked() {
                            self.input = None;
                            ui.close();
                        }
                        for name in &inputs {
                            if ui.selectable_label(self.input.as_ref() == Some(name), name).clicked() {
                                self.input = Some(name.clone());
                                ui.close();
                            }
                        }
                        if inputs.is_empty() {
                            theme::menu_note(ui, theme::quiet("no sound card inputs found"));
                        }
                    });
                    super::theme::framed(ui, |ui| ui.checkbox(&mut self.with_song, "With the song"))
                        .on_hover_text("the song plays while it records, from the beat in the bar");
                });
            });
        });
        if let Some(why) = &self.failed {
            ui.label(theme::quiet(NO_INPUT)).on_hover_text(why.as_str());
        }
    }
}
