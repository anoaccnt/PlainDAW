//! The window's app: the project read from its files (again whenever one changes), the views, and
//! playing.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::browser::Browser;
use super::commands::Commands;
use super::editing::Change;
use super::editor::Editor;
use super::files::FilesPage;
use super::graph::Graph;
use super::keys::{self, Act};
use super::layout::{song_blocks, song_spans, Block, Span};
use super::log::{Log, Who};
use super::recorder::RecordPanel;
use super::settings::{Facts, InputTest, Menu, Said};
use super::song::Song as SongView;
use super::sounds::Sounds;
use super::start::StartPage;
use super::{theme, Ask, Cx, Dragged, Mode, Options, Page, View};
use crate::engine::Song;
use crate::link::Follower;
use crate::player::{self, Event, Output, OutputKind, Player, Range, SoundPlayer};
use crate::project::{self, Project, SONG};
use crate::timeline::Start;

/// What the Menu says plays the song when no device could.
const NOWHERE: &str = "nowhere: no device could play";

pub struct App {
    options: Options,
    project: Option<Arc<Project>>,
    mistakes: Vec<String>,
    signature: u64,
    last_look: Instant,
    blocks: Vec<Block>,
    /// Each time a pattern plays in the song, those played by other patterns too.
    spans: Vec<Span>,
    node: Option<String>,
    pattern: String,
    output: Option<Output>,
    output_note: String,
    /// Why it plays nowhere, when no device could play (said under the pointer in the Menu).
    output_why: String,
    player: Option<Player>,
    /// A sound playing on its own: a file's (its path), or the sound editor's rows (none).
    preview: Option<(SoundPlayer, Option<PathBuf>)>,
    /// A sound being read (in the background) to be heard.
    hearing: Option<(PathBuf, Receiver<Result<crate::sounds::Sound, String>>)>,
    page: Page,
    /// The browser of the computer's sounds (at the side of the sound editor), made when first shown.
    browser: Option<Browser>,
    recorder: RecordPanel,
    editor: Editor,
    /// A file the person asked to delete, until they say they are sure.
    deleting: Option<PathBuf>,
    /// The file whose changes are to be dropped (once the person is sure).
    dropping: Option<PathBuf>,
    files: FilesPage,
    log: Log,
    /// The files' mistakes, as found (the strings in `mistakes` are these, said).
    diags: Vec<crate::error::Diag>,
    theme: theme::Choice,
    from: f64,
    looping: bool,
    status: String,
    sounds: Sounds,
    graph: Graph,
    commands: Commands,
    song: SongView,
    frames: u64,
    shot: Arc<Mutex<Option<Result<(), String>>>>,
    shot_asked: bool,
    start: StartPage,
    /// The linked file, while there is one: a terminal in the song's folder for an AI.
    link: Option<Follower>,
    /// On the songs' page with the song still open (Songs pressed): the same song picked there
    /// comes back as it was left; another one is opened in its place.
    browsing: bool,
    /// The path being typed for a file to link (while the window asking for it is open), and the
    /// last one linked.
    link_typed: Option<String>,
    link_last: String,
    /// The person's edits in the views, to take back (Ctrl+Z) and to make again (Ctrl+Shift+Z).
    undo: Vec<Change>,
    redo: Vec<Change>,
    /// A knob's new start was just written, already heard: the song playing keeps going (its
    /// notes not starting again) instead of the new version taking over.
    turned: bool,
    /// A touchpad's pinches the window toolkit does not give (X11), as zoom factors.
    pinches: Option<Receiver<f32>>,
    /// The Menu: a window of what is set now and then.
    settings: Menu,
    /// While the song does not play: a player of only what the keys play (through the graph).
    live: Option<Player>,
    /// The notes held (the key or MIDI note, their note's id, the node it went to), the octave the
    /// note keys play in, when one was last pressed, and the next note's id.
    held: Vec<(Held, u64, String)>,
    octave: u8,
    last_key: Instant,
    next_live: u64,
    /// The song being rendered to `render.wav` (Menu, Song), and what the last render said.
    rendering: Option<Receiver<Result<String, String>>>,
    rendered: Option<String>,
    /// The MIDI keyboards listened to while a song is open, what they say, and when they were
    /// last looked for.
    midi: Option<(crate::midi::Keyboards, Receiver<crate::midi::Said>)>,
    midi_look: Instant,
    /// Whether the sound card's input is heard live through the instrument picked (one that takes
    /// sound): while its key is held, or on and off at each press. The input listened to (opened at
    /// the first press, let go after a minute unused), when it was last heard, and which player it
    /// was given to, for which node.
    input_on: bool,
    input_last: Instant,
    listening: Option<crate::record::Listening>,
    input_given: Option<(u64, String)>,
    /// The input tried out in Menu, Sound (or why it could not be), while that part is shown.
    input_test: Option<Result<crate::record::Trial, String>>,
}

/// What holds a note: a note key (by its place in the layout), or a MIDI keyboard's key (by its
/// note number).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Held {
    Key(u8),
    Midi(u8),
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        // The theme given, or the one picked last (kept next to the program).
        let choice = options.theme.unwrap_or_else(theme::kept);
        theme::install(&cc.egui_ctx, choice);
        // Ctrl+wheel zooms by about a fifth a notch (egui's own is half again faster).
        cc.egui_ctx.options_mut(|o| o.input_options.scroll_zoom_speed = 1.0 / 400.0);
        let kind = if options.null || options.screenshot.is_some() {
            OutputKind::Null { paced: true, record: None }
        } else {
            OutputKind::Device(theme::setting("output").filter(|o| !o.is_empty()))
        };
        let (output, output_note, output_why) = match player::open_with(kind, crate::engine::DEFAULT_RATE, delay()) {
            Ok(o) => {
                let note = o.name.clone();
                (Some(o), note, String::new())
            }
            Err(e) => match player::open(OutputKind::Null { paced: true, record: None }, crate::engine::DEFAULT_RATE) {
                Ok(o) => (Some(o), NOWHERE.to_string(), e),
                Err(_) => (None, NOWHERE.to_string(), e),
            },
        };
        let mut app = App {
            sounds: Sounds::new(&options.folder),
            graph: Graph::new().showing(options.mode.unwrap_or(Mode::View)),
            commands: Commands::new().showing(options.mode.unwrap_or(Mode::Code)),
            song: SongView::new().showing(options.mode.unwrap_or(Mode::View)),
            project: None,
            mistakes: Vec::new(),
            signature: 0,
            last_look: Instant::now(),
            blocks: Vec::new(),
            spans: Vec::new(),
            node: options.node.clone(),
            pattern: options.pattern.clone().unwrap_or_else(|| SONG.to_string()),
            output,
            output_note,
            output_why,
            player: None,
            preview: None,
            hearing: None,
            page: options.page,
            browser: None,
            recorder: RecordPanel::default(),
            editor: Editor::for_song(&options.folder),
            deleting: None,
            dropping: None,
            files: FilesPage::new(&options.folder),
            log: Log::new(&options.folder),
            diags: Vec::new(),
            theme: choice,
            from: 0.0,
            looping: false,
            status: String::new(),
            frames: 0,
            shot: Arc::new(Mutex::new(None)),
            shot_asked: false,
            start: StartPage::new(),
            link: None,
            browsing: false,
            link_typed: None,
            link_last: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            turned: false,
            pinches: {
                let ctx = cc.egui_ctx.clone();
                crate::platform::pinches(cc, move || ctx.request_repaint())
            },
            settings: Menu::default(),
            live: None,
            held: Vec::new(),
            octave: 3,
            last_key: Instant::now(),
            next_live: 0,
            rendering: None,
            rendered: None,
            midi: None,
            midi_look: Instant::now(),
            input_on: false,
            input_last: Instant::now(),
            listening: None,
            input_test: None,
            input_given: None,
            options,
        };
        if app.has_song() {
            app.reload();
            if let Some(file) = app.options.link.clone() {
                app.set_link(Some(file));
            }
            app.from = app.options.from;
            if app.options.play {
                app.play(app.options.from);
            }
        }
        app
    }

    /// No song yet: the start page.
    fn has_song(&self) -> bool {
        !self.options.folder.as_os_str().is_empty()
    }

    /// Another song: what was playing stops, everything picked is let go.
    fn open_song(&mut self, ctx: &egui::Context, folder: PathBuf) {
        // (what was changed and not saved in the song before stays, as drafts)
        self.files.leave();
        self.editor.leave();
        self.editor = Editor::for_song(&folder);
        self.player = None;
        self.preview = None;
        self.hearing = None;
        (self.rendering, self.rendered) = (None, None);
        self.sounds = Sounds::new(&folder);
        self.files = FilesPage::new(&folder);
        self.log = Log::new(&folder);
        self.options.folder = folder;
        self.project = None;
        self.mistakes.clear();
        self.blocks.clear();
        self.spans.clear();
        self.node = None;
        self.pattern = SONG.to_string();
        // (another song opens on its Song page; the one left, picked again, comes back as it was)
        self.page = Page::Song;
        self.from = 0.0;
        self.status.clear();
        self.link = None;
        self.reload();
        let name = self.options.folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("PlainDAW: {name}")));
    }

    /// Everything that sounds stopped: the song, a sound heard, the keyboards, the input.
    fn hush(&mut self) {
        self.player = None;
        self.preview = None;
        self.hearing = None;
        self.release(|h| matches!(h, Held::Midi(_)));
        self.midi = None;
        (self.input_on, self.listening, self.input_given, self.input_test) = (false, None, None, None);
    }

    fn close_song(&mut self, ctx: &egui::Context) {
        self.files.leave();
        self.editor.leave();
        self.hush();
        self.browsing = false;
        self.options.folder = PathBuf::new();
        self.project = None;
        self.mistakes.clear();
        self.status.clear();
        self.link = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Title("PlainDAW".into()));
    }

    /// Links a file to the song (made if it is not there), or ends the link.
    fn set_link(&mut self, file: Option<PathBuf>) {
        self.link = None;
        let Some(file) = file else {
            self.status = "not linked: the file is left as it is".into();
            return;
        };
        let file = std::path::absolute(&file).unwrap_or(file);
        self.link_last = file.display().to_string();
        match Follower::start(&file, &self.options.folder, &crate::platform::program()) {
            Ok(f) => {
                self.status = format!("linked: {}", file.display());
                self.link = Some(f);
            }
            Err(e) => self.status = e,
        }
    }

    /// The small window that asks which file to link: over the window dimmed (what is behind it
    /// is not read along its edges); Escape or a click beside it, as Cancel.
    fn ask_link(&mut self, ctx: &egui::Context) {
        let Some(mut typed) = self.link_typed.take() else { return };
        let (mut link, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("link a file")).frame(egui::Frame::window(&ctx.global_style()));
        let shown = modal.show(ctx, |ui| {
            // (wide enough to cover where the Menu's text starts: no letters of it at its edge)
            ui.set_width(600.0);
            ui.vertical_centered(|ui| ui.heading("Link a file"));
            ui.separator();
            ui.label(
                "A file an AI writes commands into, as into a terminal in this song's folder: the window runs them and writes \
                 the answers into it. Put it where the AI can reach it (a folder its container shares). It is made if it is \
                 not there, saying at its top how it works.",
            );
            ui.add_space(4.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut typed)
                    .desired_width(f32::INFINITY)
                    .hint_text(theme::hint("the file's whole path, as /home/me/shared/plaindaw.md")),
            );
            link |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                link |= ui.button("Link").clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
        cancel |= shown.should_close();
        if link && !typed.trim().is_empty() {
            self.set_link(Some(PathBuf::from(typed.trim())));
        } else if !cancel {
            self.link_typed = Some(typed);
        }
    }

    /// After each frame: the screenshot asked for, and when to draw again.
    fn after_frame(&mut self, ui: &mut egui::Ui) {
        self.frames += 1;
        if let Some(path) = self.options.screenshot.clone() {
            if self.frames >= 6 && !self.shot_asked {
                self.shot_asked = true;
                let done = self.shot.clone();
                ui.ctx().request_screenshot(move |image| {
                    *done.lock().unwrap() = Some(save_png(&path, &image));
                });
            }
            let finished = self.shot.lock().unwrap().take();
            if let Some(result) = finished {
                if let Err(e) = result {
                    eprintln!("{e}");
                }
                SHOT_TAKEN.store(true, Ordering::Relaxed);
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ui.ctx().request_repaint();
        } else if self.player.is_some()
            || self.hearing.is_some()
            || self.recorder.is_recording()
            || matches!(self.input_test, Some(Ok(_)))
            || self.log.is_running()
            || self.preview.as_ref().is_some_and(|(p, _)| p.is_playing())
        {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
    }

    /// The files again: a project that reads well replaces the one shown; a mistake is said,
    /// and the last good project stays.
    fn reload(&mut self) {
        if !self.has_song() {
            return;
        }
        self.signature = player::signature(&self.options.folder);
        // (only the reload right after a knob's start was written keeps the song playing as it is)
        let turned = std::mem::take(&mut self.turned);
        match project::load(&self.options.folder) {
            Ok(p) => {
                self.mistakes.clear();
                self.diags.clear();
                self.log.mistakes(&[]);
                self.blocks = song_blocks(&p);
                self.spans = song_spans(&p);
                // The song is the panel along the bottom; the commands show a pattern it plays
                // (the first, unless one is picked), or any other.
                if self.pattern == SONG || !p.patterns.contains_key(&self.pattern) {
                    let first = self.blocks.first().map(|b| b.pattern.clone());
                    let other = p.patterns.keys().find(|k| k.as_str() != SONG).cloned();
                    self.pattern = first.or(other).unwrap_or_else(|| SONG.into());
                }
                let p = Arc::new(p);
                // (what the keys play goes through the new version too)
                if let (Some(live), Some(out), false) = (&self.live, &self.output, turned) {
                    if let Ok(song) = Song::new(&p, &Start::default(), None, out.rate) {
                        live.swap(song.live_only());
                    }
                }
                if turned {
                    // (the song playing has the knob's new start already)
                } else if let (Some(player), Some(out)) = (&self.player, &self.output) {
                    match Song::new(&p, &Start::default(), None, out.rate) {
                        Ok(song) => {
                            player.swap(song);
                            self.status = format!("the files changed: the new version goes on from beat {:.1}", player.beat());
                        }
                        Err(e) => self.mistakes = vec![e.to_string()],
                    }
                }
                self.project = Some(p);
            }
            Err(errors) => {
                self.mistakes = errors.iter().map(|e| e.to_string()).collect();
                self.log.mistakes(&errors);
                self.diags = errors;
            }
        }
    }

    fn play(&mut self, from: f64) {
        self.preview = None;
        self.hearing = None;
        self.live = None;
        self.player = None; // (one producer at a time: the old one stops first)
        let (Some(p), Some(out)) = (&self.project, &self.output) else { return };
        match Song::new(p, &Start::default(), None, out.rate) {
            Ok(song) => {
                self.from = from;
                self.player = Some(Player::start(song, Range { from, to: None, looping: self.looping }, out));
                self.status = format!("playing from beat {from}");
            }
            Err(e) => self.status = e.to_string(),
        }
    }

    /// A change made in a view, written if every file it touches still holds the text it was made
    /// on (else not made: the files changed since they were drawn). Said in the log, and to the AI
    /// with its next answer.
    fn write(&mut self, change: &Change) -> bool {
        let root = self.options.folder.clone();
        for f in &change.files {
            let now = std::fs::read_to_string(root.join(&f.file)).ok();
            if now.as_deref() != f.from.as_deref() {
                self.status = format!("{} changed since it was drawn: not made, look again", f.file);
                return false;
            }
        }
        // (an edit that would make a mistake is not made: the song read as it would be, first)
        if let Some(mistake) = new_mistake(&root, change) {
            self.status = format!("not made: it would make a mistake ({mistake})");
            return false;
        }
        for f in &change.files {
            let path = root.join(&f.file);
            let done = match &f.to {
                Some(text) => write_whole(&path, text),
                None => std::fs::remove_file(&path).map_err(|e| format!("{} could not be deleted: {e}", f.file)),
            };
            if let Err(e) = done {
                self.status = e;
                return false;
            }
        }
        let files: Vec<(PathBuf, Option<&str>, Option<&str>)> =
            change.files.iter().map(|f| (root.join(&f.file), f.from.as_deref(), f.to.as_deref())).collect();
        self.log.edited(&change.said, &files);
        if let Some(f) = &mut self.link {
            f.told.push(change.said.clone());
        }
        if let Some((node, knob, _, value)) = &change.knob {
            for player in self.player.iter().chain(&self.live) {
                player.turn(node, knob, *value);
                self.turned = true;
            }
        }
        self.reload();
        self.status = change.said.clone();
        true
    }

    /// The last edit taken back (`back`), or the last taken back made again.
    fn undo(&mut self, back: bool) {
        let popped = if back { self.undo.pop() } else { self.redo.pop() };
        let Some(change) = popped else {
            self.status = if back { "nothing to undo".into() } else { "nothing to redo".into() };
            return;
        };
        if back {
            if self.write(&change.undone()) {
                self.redo.push(change);
            }
        } else if self.write(&change) {
            self.undo.push(change);
        }
    }

    /// A sound file heard: read in the background (a long one takes a moment), then played.
    fn preview(&mut self, path: PathBuf) {
        self.player = None;
        self.live = None;
        self.preview = None;
        let (tell, read) = channel();
        let file = path.clone();
        std::thread::spawn(move || {
            let _ = tell.send(crate::sounds::decode(&file));
        });
        self.hearing = Some((path, read));
    }

    /// The sound file playing on its own (or being read to be), if one is.
    fn heard_file(&self) -> Option<PathBuf> {
        let playing = self.preview.as_ref().filter(|(p, _)| p.is_playing()).and_then(|(_, f)| f.clone());
        self.hearing.as_ref().map(|(f, _)| f.clone()).or(playing)
    }

    /// Where the sound editor's rows are, playing: their samples heard.
    fn heard_rows(&self) -> Option<f64> {
        self.preview.as_ref().filter(|(p, f)| f.is_none() && p.is_playing()).map(|(p, _)| p.heard())
    }

    fn take_heard(&mut self) {
        let Some((path, read)) = &self.hearing else { return };
        let Ok(sound) = read.try_recv() else { return };
        let path = path.clone();
        self.hearing = None;
        let Some(out) = &self.output else { return };
        match sound {
            Ok((l, r, rate)) => {
                self.preview = Some((SoundPlayer::start(l, r, rate, out), Some(path.clone())));
                self.status = format!("playing {}", path.strip_prefix(&self.options.folder).unwrap_or(&path).display());
            }
            Err(e) => self.status = format!("{} {e}", path.display()),
        }
    }

    /// The Menu, if open, and what it asks for.
    fn settings(&mut self, ctx: &egui::Context) {
        let done = match self.rendering.as_ref().map(|r| r.try_recv()) {
            Some(Ok(done)) => Some(done.unwrap_or_else(|e| e)),
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => Some("not rendered: the render stopped".to_string()),
            _ => None,
        };
        if let Some(said) = done {
            self.status = said.clone();
            (self.rendering, self.rendered) = (None, Some(said));
        }
        let facts = Facts {
            theme: self.theme,
            output: &self.output_note,
            output_why: &self.output_why,
            output_chosen: theme::setting("output").filter(|o| !o.is_empty()),
            asking: self.link_typed.is_some(),
            linked: self.link.as_ref().map(|f| f.file.display().to_string()),
            folder: self.options.folder.display().to_string(),
            rendering: self.rendering.is_some(),
            rendered: self.rendered.as_deref(),
            midi: self.midi.as_ref().map(|(k, _)| k.names()).unwrap_or_default(),
            delay: delay(),
            input_toggles: input_toggles(),
            input: chosen_input(),
            input_heard: self.listening.as_ref().map(|l| l.name.clone()),
            input_test: match &mut self.input_test {
                None => InputTest::Off,
                Some(Ok(t)) => InputTest::On { level: t.level(), silent: t.silent() },
                Some(Err(e)) => InputTest::Failed(e),
            },
        };
        for said in self.settings.show(ctx, &facts) {
            match said {
                Said::Render => {
                    let (tell, read) = channel();
                    let (folder, ctx) = (self.options.folder.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let _ = tell.send(render_song(&folder));
                        ctx.request_repaint();
                    });
                    self.rendering = Some(read);
                    self.status = "rendering the song…".into();
                }
                Said::ShowFolder => {
                    if let Err(e) = crate::platform::show_folder(&self.options.folder) {
                        self.status = e;
                    }
                }
                Said::CopyReference => {
                    ctx.copy_text(crate::reference::for_ai(Some(&self.options.folder)));
                    self.status = "the reference is copied: paste it to your AI".into();
                }
                Said::Link => self.link_typed = Some(self.link_last.clone()),
                Said::EndLink => self.set_link(None),
                Said::Theme(c) => self.set_theme(ctx, c),
                Said::Output(name) => self.set_output(name),
                Said::InputToggles(t) => {
                    if let Err(e) = theme::set_setting("input-key", if t { "toggle" } else { "hold" }) {
                        self.status = e;
                    }
                    self.input_on = false;
                }
                Said::InputDevice(name) => self.set_input(name),
                Said::InputTest(on) => self.test_input(on),
                Said::Delay(ms) => {
                    if let Err(e) = theme::set_setting("delay", &ms.to_string()) {
                        self.status = e;
                    }
                    self.set_output(theme::setting("output").filter(|o| !o.is_empty()));
                }
                Said::Status(s) => self.status = s,
            }
        }
        if !self.settings.shows_sound() {
            self.input_test = None;
        }
    }

    /// Another input (a device by name, or the system's), kept: recorded from, and heard live. One
    /// being tried out: the new one is, from now on.
    fn set_input(&mut self, name: Option<String>) {
        if let Err(e) = theme::set_setting("input", name.as_deref().unwrap_or("")) {
            self.status = e;
        }
        self.let_input_go();
        if self.input_test.is_some() {
            self.test_input(true);
        }
    }

    /// The input tried out (Menu, Sound), or no more.
    fn test_input(&mut self, on: bool) {
        self.input_test = None; // (the one before lets it go first, and so does what is heard live)
        if on {
            self.input_on = false;
            self.let_input_go();
            self.input_test = Some(crate::record::Trial::start(chosen_input().as_deref()));
        }
    }

    /// The input listened to no more (some open for one listener at a time).
    fn let_input_go(&mut self) {
        (self.listening, self.input_given) = (None, None);
        for p in self.player.iter().chain(&self.live) {
            p.input(None);
        }
    }

    /// Another sound output (a device by name, or the system's default), kept: what plays stops.
    fn set_output(&mut self, name: Option<String>) {
        (self.player, self.live, self.preview, self.hearing) = (None, None, None, None);
        // (the input again, at the new output's rate)
        (self.listening, self.input_given) = (None, None);
        self.output = None; // (the old one lets the device go first)
        match player::open_with(OutputKind::Device(name.clone()), crate::engine::DEFAULT_RATE, delay()) {
            Ok(o) => {
                self.output_note = o.name.clone();
                self.output_why.clear();
                self.output = Some(o);
                if let Err(e) = theme::set_setting("output", name.as_deref().unwrap_or("")) {
                    self.status = e;
                }
            }
            Err(e) => {
                // (the system's default instead, else nowhere: as when the window opened)
                let fallback = player::open_with(OutputKind::Device(None), crate::engine::DEFAULT_RATE, delay())
                    .or_else(|_| player::open(OutputKind::Null { paced: true, record: None }, crate::engine::DEFAULT_RATE));
                if let Ok(o) = fallback {
                    self.output_note = if o.name.starts_with("nowhere") { NOWHERE.to_string() } else { o.name.clone() };
                    self.output = Some(o);
                }
                self.output_why = e.clone();
                self.status = e;
            }
        }
    }

    /// The keys, as bound: play and stop, undo and redo (on the Song page: the Files page's
    /// editors have their own), the octave, and the note keys, which play the instrument picked
    /// (into the song as it plays, else through a player of their own). Not while a field takes
    /// the keys, nor while the Menu waits for one.
    fn keys(&mut self, ui: &egui::Ui, asks: &mut Vec<Ask>) {
        let lost = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
        if lost {
            self.release_all();
        }
        let map = keys::map();
        let (pressed, released) = ui.input(|i| map.read_events(&i.events));
        for act in released {
            match act {
                Act::Note(n) => self.note_off(Held::Key(n)),
                Act::Input if !input_toggles() => self.input_on = false,
                _ => {}
            }
        }
        if ui.ctx().egui_wants_keyboard_input() || self.settings.takes_keys() {
            return;
        }
        for act in pressed {
            match act {
                Act::Play => asks.push(if self.player.is_some() { Ask::Stop } else { Ask::Play { from: self.from } }),
                Act::Undo | Act::Redo if self.page == Page::Song => self.undo(act == Act::Undo),
                Act::Undo | Act::Redo | Act::Delete => {} // (Delete: the views', over what the pointer is on)
                Act::OctaveDown => self.set_octave(self.octave.saturating_sub(1)),
                Act::OctaveUp => self.set_octave((self.octave + 1).min(8)),
                Act::Octave(o) => self.set_octave(o),
                Act::Note(n) => {
                    let pitch = (self.octave as f64 + 1.0) * 12.0 + n as f64;
                    self.note_on(Held::Key(n), pitch, crate::score::NOTE_VEL);
                }
                Act::Input => {
                    self.input_on = !input_toggles() || !self.input_on;
                    if self.input_on && self.picked_takes_sound().is_none() {
                        self.status = "the input goes into the instrument picked in the graph: pick one that takes sound".into();
                    }
                }
            }
        }
        // (the keys' own player goes when they have been quiet a while)
        if self.live.is_some() && self.held.is_empty() && self.input_given.is_none() && self.last_key.elapsed() > Duration::from_secs(10) {
            self.live = None;
        }
    }

    fn set_octave(&mut self, octave: u8) {
        self.octave = octave;
        let low = crate::score::note_name(((octave as i32 + 1) * 12) as f64);
        self.status = format!("the note keys: octave {octave} (from {low})");
    }

    /// How far ahead the sound is rendered: the delay chosen while something can be played live
    /// (an instrument that plays notes is picked, or the keys' own player plays), else the safe
    /// tenth of a second.
    fn set_lead(&self) {
        let Some(out) = &self.output else { return };
        let picked = self.node.as_ref().zip(self.project.as_ref()).is_some_and(|(n, p)| p.nodes.get(n).is_some_and(|d| d.plays_notes()));
        let live = picked || self.live.is_some() || self.input_given.is_some();
        out.ring.set_lead(if live { out.live_lead } else { out.ring.capacity() });
    }

    /// The MIDI keyboards' notes, played as the note keys' are (from any page, whatever has the
    /// keys); the keyboards looked for again every few seconds (one plugged in, one gone).
    fn midi(&mut self, ctx: &egui::Context) {
        let (keyboards, heard) = self.midi.get_or_insert_with(|| {
            let ctx = ctx.clone();
            crate::midi::Keyboards::new(move || ctx.request_repaint())
        });
        if self.midi_look.elapsed() >= Duration::from_secs(2) {
            self.midi_look = Instant::now();
            keyboards.look();
        }
        let said: Vec<crate::midi::Said> = heard.try_iter().collect();
        for s in said {
            match s {
                crate::midi::Said::On { note, vel } => self.note_on(Held::Midi(note), note as f64, vel),
                crate::midi::Said::Off { note } => self.note_off(Held::Midi(note)),
                crate::midi::Said::AllOff => self.release(|h| matches!(h, Held::Midi(_))),
            }
        }
    }

    /// A note key or a MIDI key pressed: the instrument picked plays its note, while the song plays
    /// into it, else through the keys' own player (the song's graph, none of its commands).
    fn note_on(&mut self, by: Held, pitch: f64, vel: f64) {
        if self.held.iter().any(|h| h.0 == by) {
            return;
        }
        let Some(project) = &self.project else { return };
        let Some(node) = self.node.clone().filter(|name| project.nodes.get(name).is_some_and(|d| d.plays_notes())) else {
            self.status = "notes play the instrument picked in the graph: pick one that plays notes".into();
            return;
        };
        if !(0.0..=127.0).contains(&pitch) {
            return;
        }
        if !self.start_live() {
            return;
        }
        self.next_live += 1;
        let id = (1u64 << 62) + self.next_live;
        if let Some(p) = self.player.as_ref().or(self.live.as_ref()) {
            p.live(&node, id, Some((pitch, vel)));
        }
        self.held.push((by, id, node));
        self.last_key = Instant::now();
    }

    /// The keys' own player (the song's graph, none of its commands), started unless the song or
    /// it plays already. Whether one plays now.
    fn start_live(&mut self) -> bool {
        if self.player.is_some() || self.live.is_some() {
            return true;
        }
        let (Some(project), Some(out)) = (&self.project, &self.output) else { return false };
        match Song::new(project, &Start::default(), None, out.rate) {
            Ok(song) => {
                (self.preview, self.hearing) = (None, None);
                self.live = Some(Player::start(song.live_only(), Range { from: 0.0, to: None, looping: false }, out));
                true
            }
            Err(e) => {
                self.status = e.to_string();
                false
            }
        }
    }

    /// The instrument picked, if it takes sound (where the input goes).
    fn picked_takes_sound(&self) -> Option<String> {
        let (node, project) = (self.node.as_ref()?, self.project.as_ref()?);
        project.nodes.get(node).is_some_and(|d| d.takes_audio()).then(|| node.clone())
    }

    /// The sound card's input, while on: listened to, and given to the player playing (the song's,
    /// else the keys' own, started for it), into the instrument picked if it takes sound. Not while
    /// a sound is heard on its own (one player at a time).
    fn input(&mut self) {
        if !self.input_on {
            if self.input_given.take().is_some() {
                for p in self.player.iter().chain(&self.live) {
                    p.input(None);
                }
            }
            // (kept open a while, so that the next press is heard at once; not where Recording may
            // want it: some inputs open once at a time)
            if self.listening.is_some() && (self.page == Page::Files || self.input_last.elapsed() > Duration::from_secs(60)) {
                self.listening = None;
            }
            return;
        }
        self.input_last = Instant::now();
        self.input_test = None;
        let target = self.picked_takes_sound();
        // (opened only for an instrument that takes sound)
        if target.is_some() && self.listening.is_none() {
            let Some(rate) = self.output.as_ref().map(|o| o.rate) else { return };
            match crate::record::Listening::start(chosen_input().as_deref(), rate, delay()) {
                Ok(l) => self.listening = Some(l),
                Err(e) => {
                    self.status = e;
                    self.input_on = false;
                    return;
                }
            }
            self.input_given = None;
        }
        if target.is_some() && self.preview.is_none() && self.hearing.is_none() {
            self.start_live();
        }
        let player = self.player.as_ref().or(self.live.as_ref());
        let want = target.zip(player).map(|(node, p)| (p.id, node));
        if want == self.input_given {
            return;
        }
        for p in self.player.iter().chain(&self.live) {
            p.input(None);
        }
        if let (Some((_, node)), Some(p), Some(l)) = (&want, player, &self.listening) {
            p.input(Some(crate::player::LiveInput { node: node.clone(), ring: l.ring.clone(), cushion: l.cushion }));
        }
        self.input_given = want;
    }

    fn note_off(&mut self, by: Held) {
        self.release(|h| h == by);
    }

    /// The notes held by what `which` says let go.
    fn release(&mut self, which: impl Fn(Held) -> bool) {
        let (off, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.held).into_iter().partition(|h| which(h.0));
        self.held = kept;
        for (_, id, node) in off {
            for p in self.player.iter().chain(&self.live) {
                p.live(&node, id, None);
            }
        }
        self.last_key = Instant::now();
    }

    /// Every note key let go (the window lost the keys: their releases would not come; a MIDI
    /// keyboard's still do).
    fn release_all(&mut self) {
        self.release(|h| matches!(h, Held::Key(_)));
        if !input_toggles() {
            self.input_on = false;
        }
    }

    /// Another theme, shown and kept.
    fn set_theme(&mut self, ctx: &egui::Context, c: theme::Choice) {
        self.theme = c;
        theme::choose(ctx, c);
        if let Err(e) = theme::keep(c) {
            self.status = e;
        }
    }

    /// The small window that asks whether a sound is to be deleted for good.
    fn ask_delete(&mut self, ctx: &egui::Context) {
        let Some(path) = self.deleting.clone() else { return };
        let rel = path.strip_prefix(&self.options.folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        // The nodes that play it: they would be mistakes until they play another.
        let players: Vec<String> = self
            .project
            .iter()
            .flat_map(|p| p.nodes.values())
            .filter(|n| n.sounds.iter().any(|t| t.paths.contains(&rel)))
            .map(|n| n.file.clone())
            .collect();
        let (mut yes, mut no) = (false, false);
        egui::Window::new("Delete a file")
            .collapsible(false)
            .resizable(false)
            .fade_in(false)
            .fade_out(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(format!("Delete {rel}? It is gone for good: there is no bin to take it back from."));
                if !players.is_empty() {
                    ui.colored_label(
                        theme::palette(ui).bad,
                        format!(
                            "{} {} it: the song has a mistake until {} another.",
                            players.join(", "),
                            if players.len() == 1 { "plays" } else { "play" },
                            if players.len() == 1 { "it plays" } else { "they play" }
                        ),
                    );
                }
                ui.horizontal(|ui| {
                    yes = ui.button("Delete").clicked();
                    no = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
        if yes {
            self.deleting = None;
            self.status = match std::fs::remove_file(&path) {
                Ok(()) => {
                    self.editor.forget(&path);
                    self.files.forget(&path);
                    format!("deleted {rel}")
                }
                Err(e) => format!("{rel} could not be deleted: {e}"),
            };
        } else if no {
            self.deleting = None;
        }
    }

    /// The small window that asks whether a file's changes not saved are to be dropped.
    fn ask_drop(&mut self, ctx: &egui::Context) {
        let Some(path) = self.dropping.clone() else { return };
        let rel = path.strip_prefix(&self.options.folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
        let (mut yes, mut no) = (false, false);
        egui::Window::new("Drop changes")
            .collapsible(false)
            .resizable(false)
            .fade_in(false)
            .fade_out(false)
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.label(if path.exists() {
                    format!("Drop the changes to {rel}? It goes back to what was saved; they are gone for good.")
                } else {
                    format!("Drop {rel}? It was never saved: it is gone for good.")
                });
                ui.horizontal(|ui| {
                    yes = ui.button("Drop").clicked();
                    no = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
                });
            });
        if yes {
            self.dropping = None;
            self.files.drop_draft(&path);
            self.editor.drop_draft(&path);
            self.status = format!("dropped the changes to {rel}");
        } else if no {
            self.dropping = None;
        }
    }

    /// A file from the computer copied into the song: a sound into its sounds, a PlainDAW file
    /// into its folder (only the file).
    fn copy_in(&mut self, path: &std::path::Path) {
        self.status = match crate::sounds::add(&self.options.folder, path, None) {
            Ok(to) if crate::sounds::is_sound(path) => format!("copied into {to}: a node plays it with sound NAME \"{to}\""),
            Ok(to) => format!("copied into {to}"),
            Err(e) => e,
        };
    }

    fn bar(&mut self, ui: &mut egui::Ui, asks: &mut Vec<Ask>) -> bool {
        let mut back = false;
        ui.horizontal(|ui| {
            if ui.button("Songs").on_hover_text("back to your songs").clicked() {
                back = true;
            }
            ui.separator();
            ui.selectable_value(&mut self.page, Page::Song, "Song").on_hover_text("the song: instruments, commands");
            ui.selectable_value(&mut self.page, Page::Files, "Files")
                .on_hover_text("the song's files: code, and sounds (find, record, edit); what the AI does");
            ui.separator();
            let playing = self.player.as_ref().is_some_and(|p| p.is_playing());
            if ui.button(if playing { "Stop" } else { "Play" }).on_hover_text("Space").clicked() {
                asks.push(if playing { Ask::Stop } else { Ask::Play { from: self.from } });
            }
            ui.add(egui::DragValue::new(&mut self.from).range(0.0..=100_000.0).speed(0.25).prefix("from beat "));
            ui.checkbox(&mut self.looping, "loop");
            // (its room kept when nothing plays, so that the bar does not move when it starts)
            let beat = self.player.as_ref().map(|p| format!("beat {:>7.2}", p.beat())).unwrap_or_default();
            let font = theme::mono(theme::BODY);
            let wide = ui.painter().layout_no_wrap("beat 0000.00".into(), font, egui::Color32::WHITE).size().x;
            ui.add_sized([wide, ui.spacing().interact_size.y], egui::Label::new(egui::RichText::new(beat).monospace()));
            ui.separator();
            let name = self.options.folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            ui.label(name).on_hover_text(self.options.folder.display().to_string());
            if ui.button("Menu").on_hover_text("the song rendered, its folder; the AI; the look, the sound, the keys").clicked() {
                self.settings.open = !self.settings.open;
            }
            if let (true, Some((_, node))) = (self.input_on, &self.input_given) {
                let tip = "the sound card's input, heard live through it (nothing kept): a click turns it off";
                if ui
                    .add(egui::Label::new(theme::quiet(format!("input → {node}"))).sense(egui::Sense::click()))
                    .on_hover_text(tip)
                    .clicked()
                {
                    self.input_on = false;
                }
            }
            if let Some(f) = &self.link {
                let name = f.file.file_name().unwrap_or_default().to_string_lossy().to_string();
                let said = if f.busy() { "linked (running)" } else { "linked" };
                ui.label(theme::quiet(said))
                    .on_hover_text(format!("{name}: an AI's terminal in this song's folder (Menu, AI: End the link)"));
            }
            if !self.mistakes.is_empty() {
                ui.separator();
                ui.colored_label(
                    theme::palette(ui).bad,
                    format!("{} mistake{}", self.mistakes.len(), if self.mistakes.len() == 1 { "" } else { "s" }),
                );
            }
            if !self.status.is_empty() {
                ui.separator();
                // (cut short with … where the window ends; whole under the pointer)
                ui.add(egui::Label::new(self.status.as_str()).truncate()).on_hover_text(self.status.as_str());
            }
        });
        back
    }
}

impl eframe::App for App {
    /// A pinch read from the system (X11) goes in as egui's own: every view's zoom takes it.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        let Some(pinches) = &self.pinches else { return };
        let factor: f32 = pinches.try_iter().product();
        if factor != 1.0 && factor.is_finite() && factor > 0.0 {
            raw.events.push(egui::Event::Zoom(factor));
        }
    }

    /// The window closing: what is changed and not saved stays, as drafts.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.files.leave();
        self.editor.leave();
        super::drafts::flush();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.has_song() || self.browsing {
            if let Some(c) = self.start.theme_picked.take() {
                self.set_theme(&ui.ctx().clone(), c);
            }
            self.start.theme = self.theme;
            self.start.open = self.browsing.then(|| self.options.folder.clone());
            if let Some(folder) = self.start.show(ui) {
                let ctx = ui.ctx().clone();
                if self.browsing && folder == self.options.folder {
                    // (the song left: back as it was)
                    self.browsing = false;
                    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("PlainDAW: {name}")));
                } else {
                    if self.browsing {
                        self.close_song(&ctx);
                    }
                    self.open_song(&ctx, folder);
                }
            }
            self.after_frame(ui);
            return;
        }
        // The files are the project: look at them a few times a second.
        if self.last_look.elapsed() >= Duration::from_millis(300) {
            self.last_look = Instant::now();
            let now = player::signature(&self.options.folder);
            for (path, old, new) in std::mem::take(&mut self.files.saved) {
                self.log.saved(&path, &old, &new);
            }
            if now != self.signature {
                self.log.changes();
                self.reload();
            }
            self.files.look();
            if let Some(f) = &mut self.link {
                match f.step() {
                    Ok(Some(said)) => self.status = said,
                    Ok(None) => {}
                    Err(e) => {
                        self.status = e;
                        self.link = None;
                    }
                }
            }
            if let Some(f) = &mut self.link {
                for (line, said) in std::mem::take(&mut f.done) {
                    self.log.add(Who::Ai, format!("$ {line}"), said);
                }
            }
        }
        if let Some(p) = &self.player {
            while let Ok(e) = p.events.try_recv() {
                match e {
                    Event::Ended => self.status = "the end".into(),
                    Event::Guarded(n) => self.status = format!("the guard turned the sound down ({n} samples): it goes above full scale"),
                    Event::Underruns(n, heavy) => {
                        let list: Vec<String> = heavy.iter().map(|(name, s)| format!("{name} {:.0}%", s * 100.0)).collect();
                        self.status = format!("the sound broke up ({n}): the time goes to {}", list.join(", "));
                        if self.output.as_ref().is_some_and(|o| o.ring.lead() < o.ring.capacity()) {
                            self.status.push_str(" (a longer delay, in Menu → Sound, may help)");
                        }
                    }
                }
            }
        }
        if self.player.as_ref().is_some_and(|p| !p.is_playing()) {
            self.player = None;
        }
        if self.preview.as_ref().is_some_and(|(p, _)| !p.is_playing()) {
            self.preview = None;
            // (heard to its end: what it said is over)
            if self.status.starts_with("playing ") {
                self.status.clear();
            }
        }
        self.take_heard();
        let heard = self.heard_file();
        self.editor.heard = self.heard_rows();
        let mut asks = Vec::new();
        self.midi(&ui.ctx().clone());
        self.keys(ui, &mut asks);
        // (after the keys: a press or a release is heard at once, not at the next frame)
        self.input();
        self.set_lead();
        let playhead = self.player.as_ref().map(|p| p.beat());
        let knobs = match (&self.player, &self.node) {
            (Some(p), Some(n)) => p.knobs(n),
            _ => None,
        };
        let back = egui::Panel::top("bar").show(ui, |ui| self.bar(ui, &mut asks)).inner;
        self.ask_link(&ui.ctx().clone());
        let project = self.project.clone();
        let mut cx = Cx {
            project: project.as_deref(),
            blocks: &self.blocks,
            spans: &self.spans,
            node: &mut self.node,
            pattern: &mut self.pattern,
            playhead,
            heard: heard.as_deref(),
            knobs,
            asks: &mut asks,
        };
        if self.page == Page::Files {
            let log = &mut self.log;
            egui::Panel::bottom("log").resizable(true).default_size(220.0).show(ui, |ui| log.show(ui));
        }
        if self.page == Page::Song {
            egui::Panel::bottom("song").resizable(true).default_size(180.0).show(ui, |ui| self.song.show(ui, &mut cx));
        }
        // (on the Files page the mistakes are on their lines, and in the log)
        if !self.mistakes.is_empty() && self.page != Page::Files {
            let mistakes = self.mistakes.clone();
            let said = if project.is_some() {
                "The files have mistakes; what is shown (and played) is the last version that worked:"
            } else {
                "The files have mistakes, so there is nothing to show yet; it shows as soon as they are put right:"
            };
            egui::Panel::bottom("mistakes").show(ui, |ui| {
                ui.colored_label(theme::palette(ui).bad, said);
                for m in mistakes.iter().take(8) {
                    ui.monospace(m);
                }
            });
        }
        match self.page {
            Page::Files => {
                let (files, diags) = (&mut self.files, &self.diags);
                (files.showing, files.editing) = (self.editor.shown(), self.editor.unsaved());
                egui::Panel::left("files").resizable(true).default_size(240.0).show(ui, |ui| files.show_tree(ui, cx.asks));
                // At the side, whatever is open: recording, and the computer's files to copy in.
                let from = self.from;
                let browser = self.browser.get_or_insert_with(Browser::new);
                browser.heard = heard.clone();
                let recorder = &mut self.recorder;
                egui::Panel::right("browser").resizable(true).default_size(360.0).show(ui, |ui| {
                    recorder.show(ui, from, cx.asks);
                    ui.separator();
                    browser.show(ui, cx.asks);
                });
                if files.sound {
                    let (folder, editor) = (self.options.folder.clone(), &mut self.editor);
                    egui::CentralPanel::default().show(ui, |ui| editor.show(ui, &folder, cx.asks));
                } else {
                    egui::CentralPanel::default().show(ui, |ui| files.show_editor(ui, diags));
                }
            }
            Page::Song => {
                egui::Panel::left("sounds").resizable(true).default_size(220.0).show(ui, |ui| self.sounds.show(ui, &mut cx));
                egui::Panel::left("instruments").resizable(true).default_size(440.0).show(ui, |ui| self.graph.show(ui, &mut cx));
                egui::CentralPanel::default().show(ui, |ui| self.commands.show(ui, &mut cx));
            }
        }
        // The name of a sound being dragged, at the pointer.
        if let (Some(d), Some(at)) = (egui::DragAndDrop::payload::<Dragged>(ui.ctx()), ui.ctx().pointer_latest_pos()) {
            let name = d.0.file_name().unwrap_or_default().to_string_lossy().to_string();
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("dragged")));
            let t = theme::palette(ui);
            let galley = painter.layout_no_wrap(name, theme::mono(theme::BODY), t.on_pick);
            let rect = egui::Rect::from_min_size(at + egui::vec2(12.0, 8.0), galley.size() + egui::vec2(12.0, 6.0));
            painter.rect_filled(rect, t.round, t.pick);
            painter.galley(rect.min + egui::vec2(6.0, 3.0), galley, t.on_pick);
        }
        if let Some(sound) = self.recorder.recorded.take() {
            self.editor.add_recording(sound);
            self.files.sound = true;
        }
        if let Some(said) = self.recorder.said.take().or_else(|| self.editor.said.take()).or_else(|| self.files.said.take()) {
            self.status = said;
        }
        for ask in asks {
            match ask {
                Ask::Play { from } => self.play(from),
                Ask::Stop => {
                    self.player = None;
                    self.preview = None;
                    self.hearing = None;
                    self.status = "stopped".into();
                }
                Ask::Preview(path) => self.preview(path),
                Ask::CopyIn(path) => self.copy_in(&path),
                Ask::Edit(path) => {
                    // A sound: in the sound editor, on the Files page.
                    self.page = Page::Files;
                    self.files.sound = true;
                    self.editor.open(&path);
                }
                Ask::DeleteSound(path) => self.deleting = Some(path),
                Ask::DropDraft(path) => self.dropping = Some(path),
                Ask::Hear(sound) => {
                    self.player = None;
                    self.live = None;
                    self.preview = None;
                    self.hearing = None;
                    if let Some(out) = &self.output {
                        let (l, r, rate) = (*sound).clone();
                        self.preview = Some((SoundPlayer::start(l, r, rate, out), None));
                        self.status = "playing the rows added".into();
                    }
                }
                Ask::SoundEditor { empty } => {
                    self.page = Page::Files;
                    self.files.sound = true;
                    if empty {
                        self.editor.empty();
                    }
                }
                Ask::Page(p) => self.page = p,
                Ask::Write(change) => {
                    if self.write(&change) {
                        self.undo.push(change);
                        self.redo.clear();
                    }
                }
                Ask::Say(s) => self.status = s,
                Ask::Input(name) => self.set_input(name),
                Ask::Turn { node, knob, value } => {
                    for p in self.player.iter().chain(&self.live) {
                        p.turn(&node, &knob, value);
                    }
                }
            }
        }
        self.ask_delete(&ui.ctx().clone());
        self.ask_drop(&ui.ctx().clone());
        self.settings(&ui.ctx().clone());
        // (the song stays open behind the songs' page, quiet)
        if back {
            self.hush();
            self.browsing = true;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title("PlainDAW".into()));
        }
        self.after_frame(ui);
    }
}

/// The input chosen (none: the system's), kept next to the program.
pub(super) fn chosen_input() -> Option<String> {
    theme::setting("input").filter(|n| !n.is_empty())
}

/// Whether the input's key turns it on and off at each press (else: heard while held).
fn input_toggles() -> bool {
    theme::setting("input-key").as_deref() == Some("toggle")
}

/// The delay chosen between a key pressed and its sound (ms, about), kept next to the program.
fn delay() -> u32 {
    theme::setting("delay").and_then(|d| d.parse().ok()).filter(|d| player::DELAYS.contains(d)).unwrap_or(player::DEFAULT_DELAY)
}

/// The song as its files are saved, written as `render.wav` in its folder (as `plaindaw render .`):
/// what came of it, for the bar.
fn render_song(folder: &std::path::Path) -> Result<String, String> {
    let p = project::load(folder).map_err(|e| {
        format!("not rendered: the song has {} mistake{} (on the Files page)", e.len(), if e.len() == 1 { "" } else { "s" })
    })?;
    let r = crate::engine::render(&p, &crate::engine::Request::default()).map_err(|e| format!("not rendered: {e}"))?;
    let path = folder.join("render.wav");
    crate::wav::write(&path, &r, 32).map_err(|e| e.to_string())?;
    let s = r.seconds().round() as u64;
    let mut said = format!("rendered: render.wav in the song's folder, {}:{:02}", s / 60, s % 60);
    if let Some(w) = r.warnings.first() {
        said.push_str(&format!(" ({w})"));
    }
    Ok(said)
}

/// The first mistake a change would make in the song (none: it reads as well as before). Mistakes
/// it has already (in other files) do not count.
fn new_mistake(root: &std::path::Path, change: &Change) -> Option<String> {
    let changed: Vec<(String, Option<String>)> = change.files.iter().map(|f| (f.file.clone(), f.to.as_deref().map(String::from))).collect();
    let after = match project::load_with(root, &changed) {
        Ok(_) => return None,
        Err(e) => e,
    };
    let before: Vec<String> = project::load(root).err().unwrap_or_default().iter().map(|d| d.to_string()).collect();
    after.iter().map(|d| d.to_string()).find(|d| !before.contains(d))
}

/// A file written whole, or not at all: its new text goes next to it first, then takes its place
/// (so the player, and an AI, never read half of it).
fn write_whole(path: &std::path::Path, text: &str) -> Result<(), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temp = path.with_file_name(format!(".{name}.{}.new", std::process::id()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    std::fs::write(&temp, text).map_err(|e| format!("{} could not be written: {e}", path.display()))?;
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{} could not be written: {e}", path.display())
    })
}

/// Whether the screenshot asked for was written (the window closes after it).
pub static SHOT_TAKEN: AtomicBool = AtomicBool::new(false);

fn save_png(path: &std::path::Path, image: &egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{} could not be written: {e}", path.display()))?;
    let [w, h] = image.size;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
