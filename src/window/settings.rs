//! The Menu: a window of what is set now and then, its parts at the left. The song (its folder,
//! the reference for an AI, the linked file), the look, where the sound goes, and the keys (each
//! bound again by a click, then the key: Escape keeps it, Backspace leaves none). Escape closes it.

use super::keys::{self, Act, Bind};
use super::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Part {
    #[default]
    Song,
    Look,
    Sound,
    Keys,
}

/// What the Menu asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    ShowFolder,
    CopyReference,
    Link,
    EndLink,
    Theme(theme::Choice),
    /// Another sound output: a device by name, or the system's default.
    Output(Option<String>),
    /// What happened, for the bar.
    Status(String),
}

/// What the Menu shows of the app.
pub struct Facts<'a> {
    pub theme: theme::Choice,
    pub output: &'a str,
    /// The linked file, if there is one.
    pub linked: Option<String>,
}

#[derive(Default)]
pub struct Menu {
    pub open: bool,
    part: Part,
    /// The act whose key is being waited for.
    waiting: Option<Act>,
    /// The sound devices, read when the Sound part is first shown.
    devices: Option<Vec<String>>,
}

impl Menu {
    /// Whether it waits for a key (the keys then do nothing else).
    pub fn takes_keys(&self) -> bool {
        self.open && self.waiting.is_some()
    }

    pub fn show(&mut self, ctx: &egui::Context, facts: &Facts) -> Vec<Said> {
        let mut said = Vec::new();
        keys::WAITING.store(self.takes_keys(), std::sync::atomic::Ordering::Relaxed);
        if !self.open {
            return said;
        }
        // A key, while one is waited for: that act's (with the modifiers held).
        if let Some(act) = self.waiting {
            let got = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, physical_key, pressed: true, repeat: false, modifiers } => {
                        Some((*key, *physical_key, *modifiers))
                    }
                    _ => None,
                })
            });
            if let Some((key, physical, m)) = got {
                self.waiting = None;
                let binds = match key {
                    egui::Key::Escape => None,
                    egui::Key::Backspace => Some(Vec::new()),
                    _ => {
                        // (a note key by where it is on the keyboard)
                        let key = if matches!(act, Act::Note(_)) { physical.unwrap_or(key) } else { key };
                        Some(vec![Bind { key, ctrl: m.command, shift: m.shift, alt: m.alt }])
                    }
                };
                if let Some(binds) = binds {
                    match keys::bind(act, binds) {
                        Ok(taken) if !taken.is_empty() => {
                            let names: Vec<String> = taken.iter().map(Act::said).collect();
                            said.push(Said::Status(format!("that key was {}'s: now {}'s", names.join(", "), act.said())));
                        }
                        Ok(_) => {}
                        Err(e) => said.push(Said::Status(e)),
                    }
                }
                ctx.input_mut(|i| i.events.clear());
            }
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input() {
            self.open = false;
            return said;
        }
        let mut open = self.open;
        let room = ctx.content_rect();
        egui::Window::new("Menu")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([room.width().min(760.0), room.height().min(520.0)])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(room.center())
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(110.0);
                        for (part, name) in [(Part::Song, "Song"), (Part::Look, "Look"), (Part::Sound, "Sound"), (Part::Keys, "Keys")] {
                            if ui.selectable_label(self.part == part, name).clicked() {
                                self.part = part;
                                self.waiting = None;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| match self.part {
                        Part::Song => self.song(ui, facts, &mut said),
                        Part::Look => {
                            for c in theme::Choice::ALL {
                                if ui.selectable_label(c == facts.theme, c.said()).clicked() {
                                    said.push(Said::Theme(c));
                                }
                            }
                        }
                        Part::Sound => self.sound(ui, facts, &mut said),
                        Part::Keys => self.keys(ui, &mut said),
                    });
                });
            });
        if !open {
            self.waiting = None;
        }
        self.open = open;
        said
    }

    fn song(&mut self, ui: &mut egui::Ui, facts: &Facts, said: &mut Vec<Said>) {
        if ui.button("Show the folder").on_hover_text("where the song's files are: where your AI writes").clicked() {
            said.push(Said::ShowFolder);
        }
        if ui.button("Copy the reference").on_hover_text("how the files are written, and where this song is: paste it to your AI").clicked()
        {
            said.push(Said::CopyReference);
        }
        match &facts.linked {
            Some(file) => {
                ui.horizontal(|ui| {
                    if ui.button("End the link").on_hover_text("the file stays as it is").clicked() {
                        said.push(Said::EndLink);
                    }
                    ui.label(theme::quiet(file.as_str()));
                });
            }
            None => {
                if ui
                    .button("Link a file…")
                    .on_hover_text("a file an AI writes commands into, as into a terminal in this song's folder")
                    .clicked()
                {
                    said.push(Said::Link);
                }
            }
        }
    }

    fn sound(&mut self, ui: &mut egui::Ui, facts: &Facts, said: &mut Vec<Said>) {
        ui.label(format!("Now: {}", facts.output));
        ui.add_space(4.0);
        let devices = self.devices.get_or_insert_with(crate::player::device_names).clone();
        if ui.selectable_label(false, "The system's default").clicked() {
            said.push(Said::Output(None));
        }
        for d in devices {
            if ui.selectable_label(d == facts.output, d.as_str()).clicked() {
                said.push(Said::Output(Some(d)));
            }
        }
        if ui.small_button("Look again").on_hover_text("the devices there are now").clicked() {
            self.devices = None;
        }
    }

    fn keys(&mut self, ui: &mut egui::Ui, said: &mut Vec<Said>) {
        let map = keys::map();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("keys").num_columns(3).spacing([16.0, 4.0]).show(ui, |ui| {
                let mut group = "";
                for act in Act::all() {
                    if act.group() != group {
                        if !group.is_empty() {
                            ui.label("");
                            ui.end_row();
                        }
                        group = act.group();
                        ui.label(egui::RichText::new(group).strong().size(theme::BODY + 2.0));
                        ui.end_row();
                        // (the note keys: laid out one of svGUI's ways, at a click)
                        if matches!(act, Act::Note(_)) {
                            let now = keys::layout();
                            for l in keys::Layout::ALL {
                                ui.label("");
                                if ui.selectable_label(now == Some(l), l.said()).clicked() {
                                    if let Err(e) = keys::lay_out(l) {
                                        said.push(Said::Status(e));
                                    }
                                }
                                ui.end_row();
                            }
                        }
                    }
                    ui.label(act.said());
                    let binds = map.of(act);
                    let text = if self.waiting == Some(act) {
                        theme::hint("press a key…")
                    } else if binds.is_empty() {
                        theme::quiet("none")
                    } else {
                        egui::RichText::new(binds.iter().map(Bind::shown).collect::<Vec<_>>().join(", "))
                    };
                    if ui
                        .selectable_label(self.waiting == Some(act), text)
                        .on_hover_text("click, then press its new key (Escape: keep it, Backspace: none)")
                        .clicked()
                    {
                        self.waiting = if self.waiting == Some(act) { None } else { Some(act) };
                    }
                    // (the note keys go back by their layout, above)
                    if binds != act.defaults().as_slice() && !matches!(act, Act::Note(_)) {
                        if ui.small_button("default").clicked() {
                            if let Err(e) = keys::bind(act, act.defaults()) {
                                said.push(Said::Status(e));
                            }
                        }
                    } else {
                        ui.label("");
                    }
                    ui.end_row();
                }
            });
        });
    }
}
