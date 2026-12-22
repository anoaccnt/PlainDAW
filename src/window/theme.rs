//! The look. Two of them, each dark or light (as the system has it, or as picked; kept in
//! `settings.txt` next to the program):
//!
//! - Sharp: high contrast, square. A ground and an ink: white on black, or (light) black on white,
//!   the same two swapped. Text is the ink, and so is every line that sets panels or boxes apart;
//!   a button is a block of ink with its text in the ground. No greys: what matters less is drawn
//!   thinner or dotted, never fainter. A few vivid colours, each at least 7:1 on the ground: what
//!   is picked (with the ground's colour on it), what sounds, the playhead, a mistake, and the
//!   code's words, numbers, quoted text and comments.
//! - Soft: rounder and gentler on the eyes. A ground that is not quite black (or white), text that
//!   is not quite white (or black), boxes a shade off the ground, lines that are quieter than the
//!   text, and a few muted colours: blue for what is picked, green for what sounds (notes, a
//!   sound's shape), amber for the playhead, red for a mistake.
//!
//! Every view takes its colours from the palette's roles, never from the look itself.

use egui::class::HasClasses as _;
use egui::style::{ScrollStyle, WidgetVisuals};
use egui::theme::{DefaultStyle, StyleProvider};
use egui::widget_style::{ButtonStyle, StyleArgs, TextEditStyle, WidgetState};
use egui::{Button, Color32, CornerRadius, FontFamily, FontId, Pos2, Shadow, Stroke, TextStyle, Theme};
use std::sync::atomic::{AtomicU8, Ordering};

/// What each colour is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The ground.
    pub bg: Color32,
    /// Text.
    pub fg: Color32,
    /// The playhead.
    pub accent: Color32,
    /// A mistake.
    pub bad: Color32,
    /// Lines that set panels and boxes apart, rulers.
    pub line: Color32,
    /// Guides: dotted lines, what is there to help.
    pub faint: Color32,
    /// The inside of a box (a node, a block, a pattern played).
    pub boxes: Color32,
    /// What is picked, and the text on it.
    pub pick: Color32,
    pub on_pick: Color32,
    /// A button, and its text.
    pub button: Color32,
    pub on_button: Color32,
    /// What sounds: notes, a knob's line, a sound's shape, a level.
    pub content: Color32,
    /// Code: the languages' own words, numbers, text in quotes, comments.
    pub word: Color32,
    pub number: Color32,
    pub quoted: Color32,
    pub comment: Color32,
    /// How round the corners are.
    pub round: f32,
}

/// Sharp's colours: what is picked, what sounds, the playhead, a mistake, and the code's.
struct Vivid {
    pick: Color32,
    content: Color32,
    accent: Color32,
    bad: Color32,
    word: Color32,
    quoted: Color32,
    comment: Color32,
}

const fn sharp(bg: Color32, fg: Color32, c: Vivid) -> Palette {
    Palette {
        bg,
        fg,
        accent: c.accent,
        bad: c.bad,
        line: fg,
        faint: fg,
        boxes: bg,
        pick: c.pick,
        on_pick: bg,
        button: fg,
        on_button: bg,
        content: c.content,
        word: c.word,
        number: c.content,
        quoted: c.quoted,
        comment: c.comment,
        round: 0.0,
    }
}

pub const DARK: Palette = sharp(
    Color32::BLACK,
    Color32::WHITE,
    Vivid {
        pick: Color32::from_rgb(0x00, 0xd7, 0xff),
        content: Color32::from_rgb(0x44, 0xff, 0x88),
        accent: Color32::from_rgb(0xff, 0xb0, 0x00),
        bad: Color32::from_rgb(0xff, 0x6b, 0x6b),
        word: Color32::from_rgb(0x6c, 0xb6, 0xff),
        quoted: Color32::from_rgb(0xff, 0xd7, 0x5f),
        comment: Color32::from_rgb(0xc7, 0x92, 0xea),
    },
);

pub const LIGHT: Palette = sharp(
    Color32::WHITE,
    Color32::BLACK,
    Vivid {
        pick: Color32::from_rgb(0x00, 0x4b, 0xbd),
        content: Color32::from_rgb(0x00, 0x5f, 0x24),
        accent: Color32::from_rgb(0x8a, 0x45, 0x00),
        bad: Color32::from_rgb(0xb0, 0x00, 0x00),
        word: Color32::from_rgb(0x00, 0x40, 0xb0),
        quoted: Color32::from_rgb(0x7a, 0x4a, 0x00),
        comment: Color32::from_rgb(0x6a, 0x1b, 0x9a),
    },
);

pub const SOFT_DARK: Palette = Palette {
    bg: Color32::from_rgb(0x23, 0x26, 0x2e),
    fg: Color32::from_rgb(0xd5, 0xd9, 0xe0),
    accent: Color32::from_rgb(0xe5, 0xb5, 0x67),
    bad: Color32::from_rgb(0xe5, 0x78, 0x80),
    line: Color32::from_rgb(0x3c, 0x41, 0x4c),
    faint: Color32::from_rgb(0x5c, 0x63, 0x70),
    boxes: Color32::from_rgb(0x2e, 0x32, 0x3c),
    pick: Color32::from_rgb(0x7f, 0xa6, 0xd8),
    on_pick: Color32::from_rgb(0x1b, 0x1e, 0x24),
    button: Color32::from_rgb(0x37, 0x3c, 0x47),
    on_button: Color32::from_rgb(0xd5, 0xd9, 0xe0),
    content: Color32::from_rgb(0x8c, 0xc5, 0xa8),
    word: Color32::from_rgb(0x8f, 0xb4, 0xe3),
    number: Color32::from_rgb(0x9c, 0xcf, 0xb4),
    quoted: Color32::from_rgb(0xe0, 0xbd, 0x84),
    comment: Color32::from_rgb(0x80, 0x88, 0x96),
    round: 6.0,
};

pub const SOFT_LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xf4, 0xf1, 0xea),
    fg: Color32::from_rgb(0x36, 0x3b, 0x46),
    accent: Color32::from_rgb(0xa8, 0x66, 0x14),
    bad: Color32::from_rgb(0xb8, 0x42, 0x38),
    line: Color32::from_rgb(0xd6, 0xd0, 0xc4),
    faint: Color32::from_rgb(0xb3, 0xac, 0x9e),
    boxes: Color32::from_rgb(0xea, 0xe6, 0xdc),
    pick: Color32::from_rgb(0x46, 0x71, 0x9f),
    on_pick: Color32::from_rgb(0xf8, 0xf6, 0xf0),
    button: Color32::from_rgb(0xe2, 0xdd, 0xd1),
    on_button: Color32::from_rgb(0x36, 0x3b, 0x46),
    content: Color32::from_rgb(0x3b, 0x8a, 0x6e),
    word: Color32::from_rgb(0x3d, 0x68, 0x9a),
    number: Color32::from_rgb(0x2f, 0x7a, 0x5e),
    quoted: Color32::from_rgb(0x95, 0x5a, 0x12),
    comment: Color32::from_rgb(0x7a, 0x76, 0x6c),
    round: 6.0,
};

/// The two looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Look {
    Sharp,
    #[default]
    Soft,
}

/// Dark, light, or as the system has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shade {
    #[default]
    System,
    Dark,
    Light,
}

/// A theme: a look, and a shade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Choice {
    pub look: Look,
    pub shade: Shade,
}

impl Choice {
    pub const ALL: [Choice; 6] = [
        Choice { look: Look::Soft, shade: Shade::System },
        Choice { look: Look::Soft, shade: Shade::Dark },
        Choice { look: Look::Soft, shade: Shade::Light },
        Choice { look: Look::Sharp, shade: Shade::System },
        Choice { look: Look::Sharp, shade: Shade::Dark },
        Choice { look: Look::Sharp, shade: Shade::Light },
    ];

    /// As it is written (in `settings.txt`, after `--theme`): `soft`, `soft-dark`, `soft-light`,
    /// `sharp`, `sharp-dark`, `sharp-light`.
    pub fn name(self) -> &'static str {
        match (self.look, self.shade) {
            (Look::Sharp, Shade::System) => "sharp",
            (Look::Sharp, Shade::Dark) => "sharp-dark",
            (Look::Sharp, Shade::Light) => "sharp-light",
            (Look::Soft, Shade::System) => "soft",
            (Look::Soft, Shade::Dark) => "soft-dark",
            (Look::Soft, Shade::Light) => "soft-light",
        }
    }

    pub fn parse(name: &str) -> Option<Choice> {
        Choice::ALL.into_iter().find(|c| c.name() == name.trim())
    }

    /// As the picker says it.
    pub fn said(self) -> &'static str {
        match (self.look, self.shade) {
            (Look::Sharp, Shade::System) => "sharp, as the system",
            (Look::Sharp, Shade::Dark) => "sharp, dark",
            (Look::Sharp, Shade::Light) => "sharp, light",
            (Look::Soft, Shade::System) => "soft, as the system",
            (Look::Soft, Shade::Dark) => "soft, dark",
            (Look::Soft, Shade::Light) => "soft, light",
        }
    }
}

/// The look shown now (one for the whole window).
static LOOK: AtomicU8 = AtomicU8::new(1);

fn look() -> Look {
    if LOOK.load(Ordering::Relaxed) == 1 {
        Look::Soft
    } else {
        Look::Sharp
    }
}

pub fn of(look: Look, dark: bool) -> Palette {
    match (look, dark) {
        (Look::Sharp, true) => DARK,
        (Look::Sharp, false) => LIGHT,
        (Look::Soft, true) => SOFT_DARK,
        (Look::Soft, false) => SOFT_LIGHT,
    }
}

/// The palette of the theme being shown.
pub fn palette(ui: &egui::Ui) -> Palette {
    of(look(), ui.visuals().dark_mode)
}

/// Shows a theme (and keeps it shown: the styles of both shades are made again).
pub fn choose(ctx: &egui::Context, choice: Choice) {
    LOOK.store(if choice.look == Look::Soft { 1 } else { 0 }, Ordering::Relaxed);
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        ctx.style_mut_of(theme, |style| apply(style, of(choice.look, dark), dark));
    }
    ctx.set_theme(match choice.shade {
        Shade::System => egui::ThemePreference::System,
        Shade::Dark => egui::ThemePreference::Dark,
        Shade::Light => egui::ThemePreference::Light,
    });
}

/// A setting kept in `settings.txt` next to the program (`name = value`, one a line).
pub fn setting(name: &str) -> Option<String> {
    let text = std::fs::read_to_string(crate::platform::program_folder().join("settings.txt")).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_string())
}

/// Keeps a setting in `settings.txt` next to the program (its other lines left as they are).
pub fn set_setting(name: &str, value: &str) -> Result<(), String> {
    let file = crate::platform::program_folder().join("settings.txt");
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| "# PlainDAW's settings, one a line: name = value.\n".into());
    let mut lines: Vec<String> =
        text.lines().filter(|l| l.split_once('=').is_none_or(|(k, _)| k.trim() != name)).map(String::from).collect();
    lines.push(format!("{name} = {value}"));
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| format!("{} could not be written: {e}", file.display()))
}

/// The theme kept (soft, as the system, when none).
pub fn kept() -> Choice {
    setting("theme").and_then(|v| Choice::parse(&v)).unwrap_or_default()
}

/// Keeps a theme.
pub fn keep(choice: Choice) -> Result<(), String> {
    set_setting("theme", choice.name())
}

/// An input's level (1: as loud as it goes), from -60 dB to 0 dB; past 0 dB, in the colour for what
/// is wrong.
pub fn meter(ui: &mut egui::Ui, level: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(140.0, 14.0), egui::Sense::hover());
    let t = palette(ui);
    let round = t.round.min(7.0);
    let part = ((20.0 * level.max(1e-6).log10() + 60.0) / 60.0).clamp(0.0, 1.0);
    ui.painter().rect_filled(rect, round, t.boxes);
    let fill = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width() * part, rect.height()));
    ui.painter().rect_filled(fill, round, if level > 1.0 { t.bad } else { t.content });
    ui.painter().rect_stroke(rect, round, egui::Stroke::new(1.0, t.line), egui::StrokeKind::Inside);
}

/// Text that says less than the rest (what is not there yet, a hint): slanted, so that it never
/// reads as content, in Sharp too where it keeps the ink.
pub fn quiet(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).weak().italics()
}

/// What an empty field takes, shown in it: slanted, so that it does not read as typed.
pub fn hint(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).italics()
}

/// A menu's look, called first in each (egui's own leaves items a hair's room around their
/// text): items as roomy across as a button.
pub fn menu(ui: &mut egui::Ui) {
    let all = ui.ctx().global_style();
    let s = ui.style_mut();
    s.spacing.button_padding.x = all.spacing.button_padding.x;
    // (in the body's size, whatever the row it opened from is written in: a panel's header)
    s.override_text_style = None;
    s.override_font_id = None;
}

/// A line of text in a menu (what it is for, or that there is nothing), in from the edge as the
/// items' text is.
pub fn menu_note(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let inset = egui::Margin { left: ui.spacing().button_padding.x as i8, ..Default::default() };
    egui::Frame::NONE.inner_margin(inset).show(ui, |ui| ui.label(text)).inner
}

/// A field or a checkbox in a menu, framed (egui's menus take the frames off everything, and a
/// field or a box with none reads as greyed out); the menu's items stay unframed. Soft: in the
/// faint text's colour (the lines between panels are too quiet on a menu's ground).
pub fn framed<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let frame = match look() {
        Look::Soft => Stroke::new(1.0, palette(ui).faint),
        Look::Sharp => ui.ctx().global_style().visuals.widgets.inactive.bg_stroke,
    };
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_stroke = frame;
        add(ui)
    })
    .inner
}

/// A checkbox in a menu: framed (as `framed`), its box where the items' text starts.
pub fn menu_checkbox(ui: &mut egui::Ui, on: &mut bool, text: impl Into<egui::WidgetText>) -> egui::Response {
    let inset = egui::Margin { left: ui.spacing().button_padding.x as i8, ..Default::default() };
    egui::Frame::NONE.inner_margin(inset).show(ui, |ui| framed(ui, |ui| ui.checkbox(on, text))).inner
}

/// A folder's path to type, on one line. While it is not typed in, its end is shown (the
/// folder's own name), cut short with … at its start where it is too long; a click types in it.
/// The response is the field's (Enter: `lost_focus`, with the key) or, not typed in, the shown
/// path's.
pub fn path_field(ui: &mut egui::Ui, id: egui::Id, text: &mut String) -> egui::Response {
    if ui.memory(|m| m.has_focus(id)) {
        return ui.add(egui::TextEdit::singleline(text).id(id).desired_width(f32::INFINITY));
    }
    let v = ui.visuals().clone();
    let font = TextStyle::Body.resolve(ui.style());
    let height = ui.spacing().interact_size.y;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::click());
    let pad = ui.spacing().button_padding.x.min(4.0);
    let room = rect.width() - 2.0 * pad;
    // (the text's own width tells how much of its end fits; the font's letters are all as wide)
    let whole = ui.painter().layout_no_wrap(text.clone(), font.clone(), v.text_color());
    let shown = if whole.size().x <= room || text.is_empty() {
        whole
    } else {
        let each = whole.size().x / text.chars().count().max(1) as f32;
        let fits = ((room / each) as usize).saturating_sub(1);
        let tail: String = text.chars().rev().take(fits).collect::<Vec<_>>().into_iter().rev().collect();
        ui.painter().layout_no_wrap(format!("…{tail}"), font, v.text_color())
    };
    let w = &v.widgets.inactive;
    ui.painter().rect(rect, w.corner_radius, v.text_edit_bg_color(), w.bg_stroke, egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(rect.left() + pad, rect.center().y - shown.size().y / 2.0), shown, v.text_color());
    if r.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }
    r.on_hover_cursor(egui::CursorIcon::Text)
}

/// A star to click (a favourite, or not): drawn, not a letter of a font (the fonts have none):
/// filled in the pick's colour when on, an outline when off; brighter under the pointer.
pub fn star(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let size = ui.text_style_height(&TextStyle::Body);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let p = palette(ui);
    let (c, outer) = (rect.center(), size * 0.5);
    let points: Vec<Pos2> = (0..10)
        .map(|k| {
            let a = std::f32::consts::PI * (k as f32 / 5.0 - 0.5);
            let radius = if k % 2 == 0 { outer } else { outer * 0.42 };
            c + egui::vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    let ink = if r.hovered() {
        p.fg
    } else if on {
        p.pick
    } else {
        p.faint
    };
    if on {
        // (filled from its middle, a triangle to each pair of points: the star is not convex)
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(c, ink);
        for q in &points {
            mesh.colored_vertex(*q, ink);
        }
        for k in 0..10u32 {
            mesh.add_triangle(0, k + 1, (k + 1) % 10 + 1);
        }
        ui.painter().add(mesh);
    } else {
        ui.painter().add(egui::Shape::closed_line(points, Stroke::new(1.0, ink)));
    }
    r
}

/// An item of a menu: its text alone, framed only under the pointer.
pub fn item(text: impl Into<egui::WidgetText>) -> Button<'static> {
    Button::new(text).frame_when_inactive(false)
}

/// The theme picker (in the bar, and on the start page): the theme picked, if one was.
pub fn picker(ui: &mut egui::Ui, now: Choice) -> Option<Choice> {
    let mut picked = None;
    egui::ComboBox::from_id_salt("theme").selected_text(now.said()).show_ui(ui, |ui| {
        for c in Choice::ALL {
            if ui.selectable_label(c == now, c.said()).clicked() {
                picked = Some(c);
            }
        }
    });
    picked
}

/// The type: one monospace face, in a few sizes.
pub const BODY: f32 = 13.0;
pub const SMALL: f32 = 11.0;

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// A dotted line through `points`: a line that is there to help, not to say something. A dot
/// every 3 points, each a square point on the grid, so it stays crisp. (One mesh of squares:
/// egui would draw a square this small as a line, and a line this short not at all.)
pub fn dotted(painter: &egui::Painter, points: &[Pos2], color: Color32) {
    let mut mesh = egui::Mesh::default();
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let steps = ((b - a).length() / 3.0).floor() as usize;
        for i in 0..=steps {
            let p = a + (b - a) * (i as f32 / steps.max(1) as f32);
            mesh.add_colored_rect(egui::Rect::from_min_size(p.floor(), egui::vec2(1.0, 1.0)), color);
        }
    }
    painter.add(mesh);
}

/// How much a line of a timeline's grid marks: a row's edge, a step of the grid, a beat, a bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grid {
    Row,
    Step,
    Beat,
    Bar,
}

/// A line of a timeline's grid, from `a` to `b`, the quieter the less it marks. Soft: shades off
/// the ground; Sharp: the ink, dotted the sparser the less it marks (never fainter).
pub fn grid(painter: &egui::Painter, a: Pos2, b: Pos2, level: Grid, p: &Palette) {
    // (on the pixel, sharp)
    let (a, b) = (a.floor() + egui::vec2(0.5, 0.5), b.floor() + egui::vec2(0.5, 0.5));
    if look() == Look::Soft {
        let c = match level {
            Grid::Row | Grid::Step => p.boxes,
            Grid::Beat => p.line,
            Grid::Bar => p.faint,
        };
        painter.line_segment([a, b], egui::Stroke::new(1.0, c));
        return;
    }
    // (a bar a thin line; a beat finely dotted; the rows and steps sparser, the steps sparsest)
    if level == Grid::Bar {
        painter.line_segment([a, b], egui::Stroke::new(1.0, p.fg));
        return;
    }
    let gap = match level {
        Grid::Beat => 3.0,
        Grid::Row => 6.0,
        _ => 12.0,
    };
    let mut mesh = egui::Mesh::default();
    let steps = ((b - a).length() / gap).floor() as usize;
    for i in 0..=steps {
        let q = a + (b - a) * (i as f32 / steps.max(1) as f32);
        mesh.add_colored_rect(egui::Rect::from_min_size(q.floor(), egui::vec2(1.0, 1.0)), p.fg);
    }
    painter.add(mesh);
}

/// The look, for both shades, and the theme chosen shown.
pub fn install(ctx: &egui::Context, choice: Choice) {
    ctx.add_widget_theme::<ButtonStyle>(Widgets);
    ctx.add_widget_theme::<TextEditStyle>(Widgets);
    choose(ctx, choice);
}

fn apply(style: &mut egui::Style, p: Palette, dark: bool) {
    style.text_styles = [
        (TextStyle::Small, mono(SMALL)),
        (TextStyle::Body, mono(BODY)),
        (TextStyle::Button, mono(BODY)),
        (TextStyle::Heading, mono(16.0)),
        (TextStyle::Monospace, mono(BODY)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 5.0);
    style.spacing.button_padding = egui::vec2(8.0, 3.0);
    // (sharp: the scroll bar in ink, and what goes on past a scroll area's edge not faded into
    // grey; soft: a shade off the ground, the edges faded)
    let sharp = p.round == 0.0;
    let fade = egui::style::ScrollFadeStyle { strength: if sharp { 0.0 } else { 0.5 }, ..Default::default() };
    style.spacing.scroll = ScrollStyle { foreground_color: sharp, fade, ..ScrollStyle::thin() };
    style.animation_time = 0.0; // (nothing fades: things are there, or not)
    let soft = p.round > 0.0;
    let round = CornerRadius::same(p.round as u8);
    let v = &mut style.visuals;
    v.dark_mode = dark;
    v.override_text_color = None;
    v.weak_text_color = Some(if soft { p.faint } else { p.fg }); // (sharp: one ink, nothing said in grey)
    v.panel_fill = p.bg;
    v.window_fill = if soft { p.boxes } else { p.bg };
    v.extreme_bg_color = if soft { p.boxes } else { p.bg };
    v.text_edit_bg_color = Some(if soft { p.boxes } else { p.bg });
    v.faint_bg_color = p.bg;
    v.code_bg_color = p.bg;
    v.hyperlink_color = if soft { p.pick } else { p.fg };
    v.warn_fg_color = p.accent;
    v.error_fg_color = p.bad;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = round;
    v.menu_corner_radius = round;
    v.window_shadow =
        if soft { Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(60) } } else { Shadow::NONE };
    v.popup_shadow = if soft { Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(50) } } else { Shadow::NONE };
    v.selection.bg_fill = p.pick; // (what is picked, and picked text: in the ground's colour on it)
    v.selection.stroke = Stroke::new(1.0, p.on_pick);
    v.text_cursor.stroke = Stroke::new(2.0, if soft { p.pick } else { p.fg });
    v.striped = false;
    v.button_frame = true;
    let w = &mut v.widgets;
    // Sharp: ink on the ground, with a line of ink around what can be used; buttons are
    // inverted on top of this (by `Widgets`), the rest (a checkbox, a field, a scroll bar) stays
    // like this. Soft: buttons a shade off the ground, lighter under the pointer, no lines round
    // them; the lines between panels quieter than the text.
    let states: [(&mut WidgetVisuals, f32, bool); 5] = [
        (&mut w.noninteractive, 1.0, false),
        (&mut w.inactive, 1.0, false),
        (&mut w.hovered, 1.0, true),
        (&mut w.active, 2.0, true),
        (&mut w.open, 1.0, true),
    ];
    for (state, border, lit) in states {
        if soft {
            state.bg_fill = if lit { p.line } else { p.button };
            state.weak_bg_fill = if lit { p.line } else { p.button };
            state.bg_stroke = Stroke::new(1.0, if lit { p.faint } else { p.line });
            state.fg_stroke = Stroke::new(1.0, p.fg);
            state.corner_radius = round;
        } else {
            state.bg_fill = p.bg;
            state.weak_bg_fill = p.bg;
            state.bg_stroke = Stroke::new(border, p.fg);
            state.fg_stroke = Stroke::new(1.0, p.fg);
            state.corner_radius = CornerRadius::ZERO;
        }
        state.expansion = 0.0;
    }
    if soft {
        // (lines between panels and around what cannot be used: quieter than the text)
        w.noninteractive.bg_fill = p.bg;
        w.noninteractive.weak_bg_fill = p.bg;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    }
}

/// Buttons, in the sharp look: a block of ink with the text in the ground; under the pointer,
/// the other way round, so it is plain which one a click goes to. A button that marks a choice
/// (one of a list) is inverted only when it is the one chosen. A text field keeps its line of ink
/// when it has the cursor (egui would draw it in the selection's colour, which is the ground). In
/// the soft look, the widgets' own visuals (set in `apply`) do.
struct Widgets;

impl StyleProvider<ButtonStyle> for Widgets {
    fn style(&mut self, args: &StyleArgs<'_>) -> ButtonStyle {
        let mut s = StyleProvider::<ButtonStyle>::style(&mut DefaultStyle, args);
        // (a drop-down is a choice too: a line round it, its arrow in ink; so is anything in a
        // menu, as a submenu's item: an item like the others)
        let choice = [Button::CLASS_SELECTED, Button::CLASS_HIDE_FRAME_WHEN_INACTIVE, Button::CLASS_NO_FRAME, egui::ComboBox::CLASS]
            .iter()
            .any(|c| args.classes.has_class(c))
            || args.stack.contained_in(egui::UiKind::Menu)
            || args.stack.contained_in(egui::UiKind::Popup);
        if look() == Look::Sharp && !choice && matches!(args.state, WidgetState::Inactive | WidgetState::Active) {
            let p = of(Look::Sharp, args.style.visuals.dark_mode);
            s.atom_layout.frame.fill = p.button;
            s.atom_layout.text_style.color = p.on_button;
        }
        s
    }
}

impl StyleProvider<TextEditStyle> for Widgets {
    fn style(&mut self, args: &StyleArgs<'_>) -> TextEditStyle {
        let mut s = StyleProvider::<TextEditStyle>::style(&mut DefaultStyle, args);
        let p = of(look(), args.style.visuals.dark_mode);
        s.atom_layout.frame.stroke.color = if look() == Look::Sharp { p.fg } else { p.faint };
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ink on the ground is as far apart as it gets; Sharp's colours are AAA on it (and its
    /// ground on what is picked).
    #[test]
    fn contrast() {
        let luminance = |c: Color32| {
            let lin = |x: u8| {
                let s = x as f64 / 255.0;
                if s <= 0.03928 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
        };
        let ratio = |a: Color32, b: Color32| {
            let (x, y) = (luminance(a), luminance(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        };
        for p in [DARK, LIGHT] {
            assert_eq!(ratio(p.fg, p.bg), 21.0);
            for c in [p.pick, p.content, p.accent, p.bad, p.word, p.number, p.quoted, p.comment] {
                assert!(ratio(c, p.bg) >= 7.0, "{c:?} {}", ratio(c, p.bg)); // (WCAG's AAA for text)
            }
            assert!(ratio(p.on_pick, p.pick) >= 7.0);
        }
        assert_eq!((DARK.bg, DARK.fg), (LIGHT.fg, LIGHT.bg)); // (light is dark, swapped)
                                                              // Soft: gentler, still easy to read (AAA for text, AA for the colours and on what is picked).
        for p in [SOFT_DARK, SOFT_LIGHT] {
            let r = ratio(p.fg, p.bg);
            assert!((7.0..15.0).contains(&r), "{r}");
            for c in [p.accent, p.bad, p.pick, p.content, p.word, p.number, p.quoted, p.comment] {
                assert!(ratio(c, p.bg) >= 3.0, "{c:?} {}", ratio(c, p.bg));
            }
            assert!(ratio(p.on_pick, p.pick) >= 4.5, "{}", ratio(p.on_pick, p.pick));
            assert!(ratio(p.on_button, p.button) >= 7.0);
        }
        for c in Choice::ALL {
            assert_eq!(Choice::parse(c.name()), Some(c));
        }
    }
}
