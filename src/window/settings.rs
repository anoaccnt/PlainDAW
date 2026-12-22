//! The Menu: a window of what is set now and then, its parts at the left. The song (rendered as a
//! WAV file, its folder), the AI (how one works with the song: the reference, the linked file), the
//! look, where the sound goes, and the keys (each bound again by a click, then the key: Escape keeps
//! it, Backspace leaves none). Escape closes it.

use super::keys::{self, Act, Bind};
use super::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Part {
    #[default]
    Song,
    Ai,
    Look,
    Sound,
    Keys,
}

/// What the Menu asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// The song as its files are saved, written as `render.wav` in its folder.
    Render,
    ShowFolder,
    CopyReference,
    Link,
    EndLink,
    Theme(theme::Choice),
    /// Another sound output: a device by name, or the system's default.
    Output(Option<String>),
    /// Another delay between a key pressed and its sound (ms, about).
    Delay(u32),
    /// The input's key turns it on and off at each press (else: heard while held).
    InputToggles(bool),
    /// Another input to record from and hear live: a device by name, or the system's.
    InputDevice(Option<String>),
    /// The input's test, started or ended.
    InputTest(bool),
    /// What happened, for the bar.
    Status(String),
}

/// What the Menu shows of the app.
pub struct Facts<'a> {
    pub theme: theme::Choice,
    pub output: &'a str,
    /// Why it plays nowhere (none: it plays where it says).
    pub output_why: &'a str,
    /// The output chosen (none: the system's default), where it may not have opened.
    pub output_chosen: Option<String>,
    /// A small window over the Menu (Link a file): Escape is that one's.
    pub asking: bool,
    /// The linked file, if there is one.
    pub linked: Option<String>,
    /// The song's folder.
    pub folder: String,
    /// Whether the song is being rendered, and what the last render said.
    pub rendering: bool,
    pub rendered: Option<&'a str>,
    /// The MIDI keyboards listened to.
    pub midi: Vec<String>,
    /// The delay chosen between a key pressed and its sound (ms, about).
    pub delay: u32,
    /// Whether the input's key turns it on and off (else: heard while held), the input chosen
    /// (none: the system's), and the one listened to.
    pub input_toggles: bool,
    pub input: Option<String>,
    pub input_heard: Option<String>,
    pub input_test: InputTest<'a>,
}

/// How the input's test goes.
pub enum InputTest<'a> {
    Off,
    /// Its level now, and whether only silence came so far.
    On {
        level: f32,
        silent: bool,
    },
    /// Why it could not be listened to.
    Failed(&'a str),
}

#[derive(Default)]
pub struct Menu {
    pub open: bool,
    part: Part,
    /// The act whose key is being waited for.
    waiting: Option<Act>,
    /// The sound devices, read when the Sound part is first shown: outputs, and inputs.
    devices: Option<Vec<String>>,
    inputs: Option<Vec<String>>,
}

impl Menu {
    /// Whether it waits for a key (the keys then do nothing else).
    pub fn takes_keys(&self) -> bool {
        self.open && self.waiting.is_some()
    }

    /// Whether the Sound part is shown (the input's test ends with it).
    pub fn shows_sound(&self) -> bool {
        self.open && self.part == Part::Sound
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
                        let key = if act.by_place() { physical.unwrap_or(key) } else { key };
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
        } else if ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && !ctx.egui_wants_keyboard_input()
            && !facts.asking
            // (a list open in it, as the inputs': Escape is that one's)
            && !egui::Popup::is_any_open(ctx)
        {
            self.open = false;
            return said;
        }
        let mut open = self.open;
        let room = ctx.content_rect();
        egui::Window::new("Menu")
            .open(&mut open)
            .collapsible(false)
            // (one size for every part: it does not jump from one to the next)
            .resizable(false)
            .fixed_size([(room.width() - 32.0).min(860.0), (room.height() - 32.0).min(540.0)])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(room.center())
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(110.0);
                        for (part, name) in
                            [(Part::Song, "Song"), (Part::Ai, "AI"), (Part::Look, "Look"), (Part::Sound, "Sound"), (Part::Keys, "Keys")]
                        {
                            if ui.selectable_label(self.part == part, name).clicked() {
                                self.part = part;
                                self.waiting = None;
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| match self.part {
                        Part::Song => self.song(ui, facts, &mut said),
                        Part::Ai => self.ai(ui, facts, &mut said),
                        Part::Look => {
                            ui.label(egui::RichText::new("Theme").strong().size(theme::BODY + 2.0));
                            if let Some(c) = theme::picker(ui, facts.theme) {
                                said.push(Said::Theme(c));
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
        ui.horizontal(|ui| {
            let render = ui
                .add_enabled(!facts.rendering, egui::Button::new("Render to WAV"))
                .on_hover_text("the song as its files are saved, as render.wav in its folder (as `plaindaw render .`)");
            if render.clicked() {
                said.push(Said::Render);
            }
            if facts.rendering {
                ui.spinner();
                ui.label(theme::quiet("rendering…"));
            } else if let Some(r) = facts.rendered {
                ui.label(theme::quiet(r));
            }
        });
        if ui.button("Show the folder").on_hover_text("where the song's files are").clicked() {
            said.push(Said::ShowFolder);
        }
    }

    /// What an AI is given to work with the song: how each is used is said under the pointer.
    fn ai(&mut self, ui: &mut egui::Ui, facts: &Facts, said: &mut Vec<Said>) {
        ui.label(egui::RichText::new("Any AI").strong().size(theme::BODY + 2.0));
        let copy = ui.button("Copy the reference").on_hover_text(format!(
            "how the files are written, and where this song is: paste it to the AI first. One that runs commands works in \
             the song's folder ({}); one in a chat answers with files to save there",
            facts.folder
        ));
        if copy.clicked() {
            said.push(Said::CopyReference);
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("An AI in a folder of its own").strong().size(theme::BODY + 2.0));
        match &facts.linked {
            Some(file) => {
                ui.horizontal(|ui| {
                    if ui.button("End the link").on_hover_text("the file stays as it is").clicked() {
                        said.push(Said::EndLink);
                    }
                    // (cut short with … where the Menu ends; whole under the pointer)
                    ui.add(egui::Label::new(theme::quiet(file.as_str())).truncate()).on_hover_text(file.as_str());
                });
            }
            None => {
                let link = ui.button("Link a file…").on_hover_text(
                    "a file in that folder (a container's, say) that works as a terminal in the song's: tell the AI to read it. \
                     Through it the AI reaches only this song, and reads your favourite sound folders",
                );
                if link.clicked() {
                    said.push(Said::Link);
                }
            }
        }
    }

    fn sound(&mut self, ui: &mut egui::Ui, facts: &Facts, said: &mut Vec<Said>) {
        ui.label(egui::RichText::new("Output").strong().size(theme::BODY + 2.0));
        let devices = self.devices.get_or_insert_with(crate::player::device_names).clone();
        ui.horizontal(|ui| {
            // (a click on the one chosen opens it again)
            let chosen = facts.output_chosen.as_deref();
            let (picked, _) = device_list(ui, "output", chosen, &devices);
            if let Some(d) = picked {
                said.push(Said::Output(d));
            }
            if ui.small_button("Look again").on_hover_text("the devices there are now").clicked() {
                (self.devices, self.inputs) = (None, None);
            }
        });
        let now = ui.label(theme::quiet(format!("now: {}", facts.output)));
        if !facts.output_why.is_empty() {
            now.on_hover_text(facts.output_why);
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Delay playing live").strong().size(theme::BODY + 2.0)).on_hover_text(
            "between a key pressed (or a MIDI key) and its sound, about, the system's own besides; shorter may crackle on a \
             slower computer or with a heavy song",
        );
        ui.horizontal(|ui| {
            for ms in crate::player::DELAYS {
                if ui.selectable_label(facts.delay == ms, format!("{ms} ms")).clicked() && facts.delay != ms {
                    said.push(Said::Delay(ms));
                }
            }
        });
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Input").strong().size(theme::BODY + 2.0))
            .on_hover_text("the microphone or line that Recording records, and that is played live");
        let inputs = self.inputs.get_or_insert_with(crate::record::input_names).clone();
        ui.horizontal(|ui| {
            let (picked, opened) = device_list(ui, "input", facts.input.as_deref(), &inputs);
            if let Some(d) = picked.filter(|d| d.as_deref() != facts.input.as_deref()) {
                said.push(Said::InputDevice(d));
            }
            if opened {
                self.inputs = None; // (those there are now)
            }
            let testing = matches!(facts.input_test, InputTest::On { .. });
            let test = ui.button(if testing { "Stop" } else { "Test" }).on_hover_text("shows how loud it is; nothing is heard or kept");
            if test.clicked() {
                said.push(Said::InputTest(!testing));
            }
            if let InputTest::On { level, silent } = facts.input_test {
                theme::meter(ui, level);
                if silent {
                    ui.label(theme::quiet("silent")).on_hover_text(
                        "it is open but nothing comes: muted, turned down, or not the one plugged in (the system's sound settings \
                         say which one is its default)",
                    );
                }
            }
        });
        if let InputTest::Failed(why) = facts.input_test {
            // (the system's own words, long, under the pointer)
            const CANNOT: &str = " cannot be heard";
            let short = why.find(CANNOT).map_or(why, |at| &why[..at + CANNOT.len()]);
            ui.colored_label(theme::palette(ui).bad, short).on_hover_text(why);
        }
        let key = keys::map().of(Act::Input).to_vec();
        ui.horizontal(|ui| {
            // (the key as a key cap: one sign alone, a backtick, is easily missed)
            if key.is_empty() {
                ui.label(theme::quiet("no live key (Keys)")).on_hover_text("its key, bound again in Keys");
            } else {
                ui.label("live key:").on_hover_text(
                    "the input heard through the instrument picked, if it takes sound, as the keys play one that plays notes: \
                     only heard, nothing kept (Recording keeps it plain). Headphones: else the speakers come back in",
                );
                ui.label(key_caps(ui, &key)).on_hover_text("its key, bound again in Keys");
            }
            for (toggles, name) in [(false, "while held"), (true, "on and off at each press")] {
                if ui.selectable_label(facts.input_toggles == toggles, name).clicked() && facts.input_toggles != toggles {
                    said.push(Said::InputToggles(toggles));
                }
            }
        });
        if let Some(name) = &facts.input_heard {
            ui.label(theme::quiet(format!("hearing {name}")));
        }
        ui.add_space(10.0);
        ui.label(egui::RichText::new("MIDI keyboards").strong().size(theme::BODY + 2.0))
            .on_hover_text("each one plugged in plays the instrument picked, as the note keys do (found within seconds)");
        if facts.midi.is_empty() {
            ui.label(theme::quiet("none"));
        }
        for name in &facts.midi {
            ui.label(name.as_str());
        }
    }

    fn keys(&mut self, ui: &mut egui::Ui, said: &mut Vec<Said>) {
        let map = keys::map();
        let acts = Act::all();
        // (a grid for each group, the names' column as wide in each: the keys line up from one
        // group to the next, and the note keys' layouts, above theirs, widen no column)
        let font = egui::TextStyle::Body.resolve(ui.style());
        let names =
            acts.iter().map(|a| ui.painter().layout_no_wrap(a.said(), font.clone(), egui::Color32::WHITE).size().x).fold(0.0, f32::max);
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            let mut k = 0;
            while k < acts.len() {
                let group = acts[k].group();
                let end = acts[k..].iter().position(|a| a.group() != group).map_or(acts.len(), |n| k + n);
                if k > 0 {
                    ui.add_space(12.0);
                }
                ui.label(egui::RichText::new(group).strong().size(theme::BODY + 2.0));
                // (the note keys: laid out one of three ways, picked in a list; none shown picked
                // once a key is bound again by hand)
                if matches!(acts[k], Act::Note(_)) {
                    let now = keys::layout();
                    ui.horizontal(|ui| {
                        ui.label("Layout");
                        let shown = now.map_or("keys of your own", |l| l.said());
                        egui::ComboBox::from_id_salt("note keys' layout").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                            for l in keys::Layout::ALL {
                                if ui.selectable_label(now == Some(l), l.said()).clicked() {
                                    if let Err(e) = keys::lay_out(l) {
                                        said.push(Said::Status(e));
                                    }
                                }
                            }
                        });
                    });
                }
                egui::Grid::new(("keys", group)).num_columns(3).spacing([16.0, 4.0]).show(ui, |ui| {
                    for &act in &acts[k..end] {
                        ui.scope(|ui| {
                            ui.set_min_width(names);
                            ui.label(act.said());
                        });
                        let binds = map.of(act);
                        let text: egui::WidgetText = if self.waiting == Some(act) {
                            theme::hint("press a key…").into()
                        } else if binds.is_empty() {
                            theme::quiet("none").into()
                        } else {
                            // (as key caps: a key that is one small sign, a backtick, is seen)
                            key_caps(ui, binds).into()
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
                k = end;
            }
        });
    }
}

/// Keys as key caps, a space between one and the next (no comma: the comma key is one of them).
fn key_caps(ui: &egui::Ui, binds: &[Bind]) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let cap = egui::TextFormat {
        font_id: font.clone(),
        color: ui.visuals().text_color(),
        background: ui.visuals().code_bg_color,
        ..Default::default()
    };
    let gap = egui::TextFormat { font_id: font, ..Default::default() };
    let mut job = egui::text::LayoutJob::default();
    for (i, b) in binds.iter().enumerate() {
        if i > 0 {
            job.append("  ", 0.0, gap.clone());
        }
        job.append(&b.shown(), 0.0, cap.clone());
    }
    job
}

/// A list of sound devices to pick from, the one chosen shown (none: the system's default): the one
/// clicked, if one was (none: the system's default), and whether the list was just opened.
fn device_list(ui: &mut egui::Ui, salt: &str, chosen: Option<&str>, devices: &[String]) -> (Option<Option<String>>, bool) {
    let mut picked = None;
    let list = egui::ComboBox::from_id_salt(salt).width(320.0).selected_text(chosen.unwrap_or("The system's default")).show_ui(ui, |ui| {
        if ui.selectable_label(chosen.is_none(), "The system's default").clicked() {
            picked = Some(None);
        }
        for d in devices {
            if ui.selectable_label(chosen == Some(d.as_str()), d.as_str()).clicked() {
                picked = Some(Some(d.clone()));
            }
        }
    });
    (picked, list.response.clicked())
}
