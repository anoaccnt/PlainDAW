//! The window: the project's files drawn, live. Sounds at the left, the instruments' graph, the
//! commands of a pattern, and the song along the bottom.
//!
//! Every view draws the project as the files say it (`Project`, re-read whenever a file changes)
//! and asks the app for what it cannot do itself (play, stop, preview a sound) through [`Ask`].
//! A new view is a new type that implements [`View`].

mod app;
mod browser;
mod commands;
mod drafts;
mod editing;
mod editor;
mod files;
mod graph;
mod keys;
pub mod layout;
mod log;
mod recorder;
mod settings;
mod song;
mod sounds;
pub mod start;
pub mod theme;

use std::path::PathBuf;

use crate::project::Project;

/// What a view asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Play the song from a beat.
    Play {
        from: f64,
    },
    Stop,
    /// Play a sound file on its own (`Stop` stops it).
    Preview(PathBuf),
    /// Copy a file from the computer into the song: a sound into `sounds/`, a PlainDAW file into
    /// its own folder.
    CopyIn(PathBuf),
    /// Edit a sound file (in the sound editor, on the Files page).
    Edit(PathBuf),
    /// Drop a file's changes not saved, its draft (once the person is sure).
    DropDraft(PathBuf),
    /// Delete one of the song's sounds (once the person is sure).
    DeleteSound(PathBuf),
    /// Play a sound on its own: the sound editor's rows.
    Hear(std::sync::Arc<crate::sounds::Sound>),
    /// Show the sound editor (on the Files page); emptied first for a new sound, unless it has
    /// changes not saved.
    SoundEditor {
        empty: bool,
    },
    /// Show another page.
    Page(Page),
    /// An edit made in a view: its files rewritten (if they still hold what was drawn).
    Write(editing::Change),
    /// Something to say in the bar.
    Say(String),
    /// Another input to record from and hear live: a device by name, or the system's.
    Input(Option<String>),
    /// A knob being turned: heard at once while the song plays (written when the turn ends).
    Turn {
        node: String,
        knob: String,
        value: f64,
    },
}

/// The window's pages, switched in its bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    /// The song: its sounds, instruments, commands, and the song along the bottom.
    #[default]
    Song,
    /// The song's files: a text file edited as code, a sound in the sound editor (with recording and
    /// the computer's sounds at its side); the song's log and a command line.
    Files,
}

/// A sound file being dragged (from the browser or the song's sounds).
#[derive(Debug, Clone, PartialEq)]
pub struct Dragged(pub PathBuf);

/// What every view sees and may change: the project, what is picked, where the song is.
pub struct Cx<'a> {
    pub project: Option<&'a Project>,
    pub blocks: &'a [layout::Block],
    /// Each time a pattern plays in the song, at any depth (where its playhead is).
    pub spans: &'a [layout::Span],
    pub node: &'a mut Option<String>,
    pub pattern: &'a mut String,
    /// The beat the song is at, while it plays.
    pub playhead: Option<f64>,
    /// The sound file playing on its own, if one is.
    pub heard: Option<&'a std::path::Path>,
    /// The picked node's knobs as its code hears them now, while the song plays.
    pub knobs: Option<Vec<f64>>,
    pub asks: &'a mut Vec<Ask>,
}

pub trait View {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx);
}

/// Every view, as the window lays them out, without a window: for tests. (Each panel that has a
/// file both ways: as code and drawn.)
pub fn draw_all(ui: &mut egui::Ui, cx: &mut Cx, folder: &std::path::Path) {
    let mut views: Vec<Box<dyn View>> = vec![Box::new(sounds::Sounds::new(folder))];
    for mode in [Mode::Code, Mode::View] {
        views.push(Box::new(graph::Graph::new().showing(mode)));
        views.push(Box::new(commands::Commands::new().showing(mode)));
        views.push(Box::new(song::Song::new().showing(mode)));
    }
    for v in &mut views {
        v.show(ui, cx);
    }
    // The sound editor's and its browser (not recording: it asks the sound card for its inputs).
    let favourites = crate::sounds::Favourites::load(&folder.join("no-favourites.txt"));
    browser::Browser::with(favourites).show(ui, cx.asks);
    editor::Editor::default().show(ui, folder, cx.asks);
    // The Files page's.
    let mut files = files::FilesPage::new(folder);
    files.look();
    files.show_tree(ui, cx.asks);
    files.show_editor(ui, &[]);
    log::Log::new(folder).show(ui);
}

/// How a panel shows its file: every panel that draws a file can show the file itself instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The file, as it is written.
    Code,
    /// The file, drawn.
    View,
}

/// A panel's first line: what it is, its file, and at the right the switch between the file as
/// code and drawn (the one shown, inverted). The same in every panel.
pub(crate) fn header(ui: &mut egui::Ui, title: &str, file: &str, mode: &mut Mode) {
    header_with(ui, title, file, mode, |_| {});
}

/// The same, with something of the panel's own after its file (a menu).
pub(crate) fn header_with(ui: &mut egui::Ui, title: &str, file: &str, mode: &mut Mode, extra: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.heading(title);
        ui.label(file);
        extra(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.selectable_value(mode, Mode::View, "view").on_hover_text("the file, drawn");
            ui.selectable_value(mode, Mode::Code, "code").on_hover_text("the file, as it is written");
        });
    });
}

/// Zoom along time, the same in every view that has a timeline: Ctrl+wheel, or a pinch on a
/// trackpad (egui gives both as one zoom factor, not as a scroll), while the pointer is over the
/// view. The beat under the pointer stays where it is. With Shift too, its rows are stretched
/// instead (a semitone of the roll, a pattern's row in the song), the row under the pointer
/// staying where it is. A pinch (where the system gives one: not on Linux, and on Windows it
/// comes as Ctrl+wheel) zooms both ways.
#[derive(Debug)]
pub(crate) struct TimeZoom {
    pub beat_width: f32,
    range: (f32, f32),
    /// How tall a row is drawn, and how tall it may be.
    pub row: f32,
    rows: (f32, f32),
    /// Where the view's scroll area was scrolled to, and where its inside was on screen, last
    /// frame.
    last: Option<(egui::Vec2, egui::Rect)>,
    /// Until when a zoom stretches the rows: egui smooths a wheel's turn over the next frames,
    /// which go by the modifiers the wheel turned with.
    stretching: f64,
    /// What the zoom was last fitted to: (what is shown, the room it was fitted in, how many
    /// beats long it was, the zoom it was given then).
    fitted: Option<(String, f32, f64, f32)>,
}

impl TimeZoom {
    pub fn new(beat_width: f32, range: (f32, f32), row: f32, rows: (f32, f32)) -> Self {
        TimeZoom { beat_width, range, row, rows, last: None, stretching: 0.0, fitted: None }
    }

    /// `beats` fitted to the `room` across: when `what` (a song's pattern, the song) is newly
    /// shown, and again when the room changes (a panel or the window resized) or it gets longer
    /// or shorter, while the zoom is still the one fitted (not zoomed since by hand).
    pub fn fit(&mut self, what: &str, room: f32, beats: f64) {
        let again = match &self.fitted {
            Some((shown, was, long, given)) => {
                shown != what || (((was - room).abs() > 0.5 || (long - beats).abs() > 1e-9) && self.beat_width == *given)
            }
            None => true,
        };
        if again {
            self.beat_width = (room / beats.max(1.0) as f32).clamp(self.range.0, self.range.1.min(120.0));
            self.fitted = Some((what.to_string(), room, beats, self.beat_width));
        }
    }

    /// Zooms when asked; the scroll area to show this frame (scrolled to keep the beat, or the
    /// row, under the pointer in place, when it zoomed). `before` is the room before beat 0 (the
    /// names), `above` the room above the rows (the ruler).
    pub fn area(&mut self, ui: &egui::Ui, before: f32, above: f32, area: egui::ScrollArea) -> egui::ScrollArea {
        // (Shift as it was when the wheel turned, through the frames its turn is smoothed over)
        let (zoom, pointer, now, wheel, pinch) = ui.input(|i| {
            let wheel = i.events.iter().rev().find_map(|e| match e {
                egui::Event::MouseWheel { modifiers, .. } if modifiers.command => Some(modifiers.shift),
                _ => None,
            });
            let pinch = i.multi_touch().is_some() || i.events.iter().any(|e| matches!(e, egui::Event::Zoom(_)));
            (i.zoom_delta(), i.pointer.hover_pos(), i.time, wheel, pinch)
        });
        match wheel {
            Some(true) => self.stretching = now + 0.5,
            Some(false) => self.stretching = 0.0,
            None => {}
        }
        let shift = now < self.stretching || ui.input(|i| i.modifiers.shift);
        let (Some(pointer), Some((offset, inside))) = (pointer, self.last) else { return area };
        if zoom == 1.0 || !inside.contains(pointer) {
            return area;
        }
        if pinch {
            // (both ways, the point under the pointer kept where it is)
            let (old_w, old_r) = (self.beat_width, self.row);
            self.beat_width = (old_w * zoom).clamp(self.range.0, self.range.1);
            self.row = (old_r * zoom).clamp(self.rows.0, self.rows.1);
            let beat = ((offset.x + pointer.x - inside.left() - before) / old_w).max(0.0);
            let rows = ((offset.y + pointer.y - inside.top() - above) / old_r).max(0.0);
            return area.scroll_offset(egui::vec2(
                (offset.x + beat * (self.beat_width - old_w)).max(0.0),
                (offset.y + rows * (self.row - old_r)).max(0.0),
            ));
        }
        if shift {
            let old = self.row;
            self.row = (old * zoom).clamp(self.rows.0, self.rows.1);
            let rows = ((offset.y + pointer.y - inside.top() - above) / old).max(0.0);
            return area.vertical_scroll_offset((offset.y + rows * (self.row - old)).max(0.0));
        }
        let old = self.beat_width;
        self.beat_width = (old * zoom).clamp(self.range.0, self.range.1);
        let beat = ((offset.x + pointer.x - inside.left() - before) / old).max(0.0);
        area.horizontal_scroll_offset((offset.x + beat * (self.beat_width - old)).max(0.0))
    }

    /// After the scroll area is shown: where it is, for the next frame.
    pub fn shown<R>(&mut self, output: &egui::scroll_area::ScrollAreaOutput<R>) {
        self.last = Some((output.state.clamped_offset(), output.inner_rect));
    }
}

/// A file's text as it is on disk (mistakes and all), read again a few times a second.
#[derive(Debug, Default)]
pub(crate) struct FileText {
    path: PathBuf,
    text: String,
}

impl FileText {
    pub fn read(&mut self, ui: &egui::Ui, path: PathBuf) -> &str {
        if self.path != path || ui.ctx().cumulative_frame_nr().is_multiple_of(30) {
            self.text = std::fs::read_to_string(&path).unwrap_or_default();
            self.path = path;
        }
        &self.text
    }
}

/// A file's text as code, in colour as in the Files page's editor (`file` says its language): its
/// lines numbered (a mistake says where by line), never wrapped. At most `max_height` tall
/// (shrunk to the text), or all the room there is when that is infinite.
pub(crate) fn show_code(ui: &mut egui::Ui, id: &str, text: &str, max_height: f32, file: &str) {
    // (as tall as given, however few its lines: what is below it stays where it was drawn)
    let area = egui::ScrollArea::both().id_salt(id).max_height(max_height).auto_shrink([false, false]);
    let t = theme::palette(ui);
    area.show(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let width = text.lines().count().max(1).to_string().len();
            let numbers: String = (1..=text.lines().count().max(1)).map(|i| format!("{i:>width$} │ \n")).collect();
            ui.add(egui::Label::new(egui::RichText::new(numbers).monospace().color(t.faint)).wrap_mode(egui::TextWrapMode::Extend));
            let job = files::colour(text, &theme::mono(theme::BODY), &t, file);
            ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend));
        });
    });
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub folder: PathBuf,
    /// Draw the window, write it to this PNG file, and close (for checking the views).
    pub screenshot: Option<PathBuf>,
    pub size: Option<(f32, f32)>,
    pub pattern: Option<String>,
    pub node: Option<String>,
    /// Play nowhere (no sound card).
    pub null: bool,
    /// Start playing when it opens, from this beat.
    pub play: bool,
    pub from: f64,
    /// The theme; the one picked in the window (kept next to the program) when not given.
    pub theme: Option<theme::Choice>,
    /// Every panel on its file as code, or drawn; each its own way when not given.
    pub mode: Option<Mode>,
    /// A file to link at once: a terminal in the song's folder for an AI.
    pub link: Option<PathBuf>,
    /// The page it opens on.
    pub page: Page,
}

pub fn open(options: Options) -> Result<(), String> {
    let (w, h) = options.size.unwrap_or((1400.0, 860.0));
    let title = match options.folder.file_name() {
        Some(n) => format!("PlainDAW: {}", n.to_string_lossy()),
        None => "PlainDAW".to_string(),
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]).with_title(title),
        ..Default::default()
    };
    eframe::run_native("PlainDAW", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, options))))).map_err(|e| e.to_string())
}
