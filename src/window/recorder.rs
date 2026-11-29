//! The Sounds page's recording: an input, Record and Stop, a level meter. What is recorded goes
//! into the song's `takes/` directly (`takes/recording.wav`, then `recording-2.wav` …), with the
//! song playing along when asked.

use std::path::Path;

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
}

impl RecordPanel {
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    fn stop(&mut self, song: &Path, asks: &mut Vec<Ask>) {
        let Some(r) = self.recording.take() else { return };
        if self.with_song {
            asks.push(Ask::Stop);
        }
        let (l, rr, rate) = r.stop();
        if l.is_empty() {
            self.said = Some("nothing was recorded".into());
            return;
        }
        let to = crate::sounds::free_take(song, "recording");
        let seconds = l.len() as f64 / rate as f64;
        let written =
            std::fs::create_dir_all(song.join("takes")).map_err(|e| e.to_string()).and_then(|_| crate::sounds::write(&to, l, rr, rate));
        let rel = to.strip_prefix(song).unwrap_or(&to).to_string_lossy().replace('\\', "/");
        self.said = Some(match written {
            Ok(()) => format!("recorded {rel} ({seconds:.2} s)"),
            Err(e) => e,
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, song: &Path, from: f64, asks: &mut Vec<Ask>) {
        let inputs = self.inputs.get_or_insert_with(input_names).clone();
        ui.horizontal(|ui| {
            ui.heading("Recording");
            ui.label("into the song's takes/");
        });
        ui.horizontal(|ui| {
            let busy = self.recording.is_some();
            ui.add_enabled_ui(!busy, |ui| {
                egui::ComboBox::from_id_salt("input")
                    .selected_text(self.input.clone().unwrap_or_else(|| "the system's input".into()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.input, None, "the system's input");
                        for name in &inputs {
                            ui.selectable_value(&mut self.input, Some(name.clone()), name);
                        }
                    });
                ui.checkbox(&mut self.with_song, "with the song")
                    .on_hover_text("the song plays while it records (from the beat in the bar)");
            });
            if busy {
                if ui.button("Stop").clicked() {
                    self.stop(song, asks);
                }
            } else if ui.button("Record").clicked() {
                match Recorder::start(self.input.as_deref()) {
                    Ok(r) => {
                        self.said = Some(format!("recording from {}", r.name));
                        self.recording = Some(r);
                        if self.with_song {
                            asks.push(Ask::Play { from });
                        }
                    }
                    Err(e) => self.said = Some(e),
                }
            }
            let (seconds, peak) = match &self.recording {
                Some(r) => (r.seconds(), r.level()),
                None => (0.0, 0.0),
            };
            self.level = peak.max(self.level * 0.85);
            ui.monospace(format!("{:>2}:{:05.2}", (seconds / 60.0) as u32, seconds % 60.0));
            // The level, from -60 dB to 0 dB; past 0 dB, in the colour for what is wrong.
            let (rect, _) = ui.allocate_exact_size(egui::vec2(200.0, 14.0), egui::Sense::hover());
            let t = theme::palette(ui);
            let db = 20.0 * self.level.max(1e-6).log10();
            let part = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, t.fg), egui::StrokeKind::Inside);
            let fill = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * part, rect.height()));
            ui.painter().rect_filled(fill, 0.0, if self.level > 1.0 { t.bad } else { t.fg });
            if inputs.is_empty() {
                ui.label("(no sound card inputs found)");
            }
        });
    }
}
