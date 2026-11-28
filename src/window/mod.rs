//! The window: the project's files drawn, live. Sounds at the left, the instruments' graph, the
//! commands of a pattern, and the song along the bottom.
//!
//! Every view draws the project as the files say it (`Project`, re-read whenever a file changes)
//! and asks the app for what it cannot do itself (play, stop, preview a sound) through [`Ask`].
//! A new view is a new type that implements [`View`].

mod app;
mod commands;
mod graph;
pub mod layout;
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
    /// Hear a sound file.
    Preview(PathBuf),
}

/// What every view sees and may change: the project, what is picked, where the song is.
pub struct Cx<'a> {
    pub project: Option<&'a Project>,
    pub blocks: &'a [layout::Block],
    pub node: &'a mut Option<String>,
    pub pattern: &'a mut String,
    /// The beat the song is at, while it plays.
    pub playhead: Option<f64>,
    pub asks: &'a mut Vec<Ask>,
}

pub trait View {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx);
}

/// Every view, as the window lays them out, without a window: for tests. (The commands twice:
/// as code and drawn.)
pub fn draw_all(ui: &mut egui::Ui, cx: &mut Cx, folder: &std::path::Path) {
    let mut views: Vec<Box<dyn View>> = vec![
        Box::new(sounds::Sounds::new(folder)),
        Box::new(graph::Graph::new()),
        Box::new(commands::Commands::new()),
        Box::new(commands::Commands::new().showing(commands::Mode::View)),
        Box::new(song::Song::new()),
    ];
    for v in &mut views {
        v.show(ui, cx);
    }
}

/// A file's text as code: its lines numbered (a mistake says where by line), never wrapped.
pub(crate) fn show_code(ui: &mut egui::Ui, id: &str, text: &str) {
    egui::ScrollArea::both().id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        let width = text.lines().count().max(1).to_string().len();
        let numbered: String = text.lines().enumerate().map(|(i, line)| format!("{:>width$} │ {line}\n", i + 1)).collect();
        ui.add(egui::Label::new(egui::RichText::new(numbered).monospace()).wrap_mode(egui::TextWrapMode::Extend));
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
    /// Dark or light; the system's when not given.
    pub theme: Option<egui::Theme>,
    /// The pattern drawn, not as code.
    pub view: bool,
}

pub fn open(options: Options) -> Result<(), String> {
    let (w, h) = options.size.unwrap_or((1400.0, 860.0));
    let title = match options.folder.file_name() {
        Some(n) => format!("openDAW: {}", n.to_string_lossy()),
        None => "openDAW".to_string(),
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([w, h]).with_title(title),
        ..Default::default()
    };
    eframe::run_native("openDAW", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, options))))).map_err(|e| e.to_string())
}
