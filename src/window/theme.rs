//! The look. Two of them, each dark or light (as the system has it, or as picked; kept in
//! `settings.txt` next to the program):
//!
//! - Terminal: two colours. A ground and an ink: white on black, or (light) black on white, the
//!   same two swapped. All text is the ink, and so is every line that sets panels or boxes apart;
//!   a button is a block of ink with its text in the ground; what is picked is inverted. No greys:
//!   what matters less is drawn thinner or dotted, never fainter. Colour only for the two things
//!   that need it: the playhead, and a mistake.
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

const fn terminal(bg: Color32, fg: Color32, accent: Color32, bad: Color32) -> Palette {
    Palette {
        bg,
        fg,
        accent,
        bad,
        line: fg,
        faint: fg,
        boxes: bg,
        pick: fg,
        on_pick: bg,
        button: fg,
        on_button: bg,
        content: fg,
        word: fg,
        number: fg,
        quoted: fg,
        comment: fg,
        round: 0.0,
    }
}

pub const DARK: Palette = terminal(Color32::BLACK, Color32::WHITE, Color32::from_rgb(255, 176, 0), Color32::from_rgb(255, 85, 85));

pub const LIGHT: Palette = terminal(Color32::WHITE, Color32::BLACK, Color32::from_rgb(190, 90, 0), Color32::from_rgb(200, 0, 0));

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
    #[default]
    Terminal,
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
        Choice { look: Look::Terminal, shade: Shade::System },
        Choice { look: Look::Terminal, shade: Shade::Dark },
        Choice { look: Look::Terminal, shade: Shade::Light },
        Choice { look: Look::Soft, shade: Shade::System },
        Choice { look: Look::Soft, shade: Shade::Dark },
        Choice { look: Look::Soft, shade: Shade::Light },
    ];

    /// As it is written (in `settings.txt`, after `--theme`): `terminal`, `dark`, `light`,
    /// `soft`, `soft-dark`, `soft-light`.
    pub fn name(self) -> &'static str {
        match (self.look, self.shade) {
            (Look::Terminal, Shade::System) => "terminal",
            (Look::Terminal, Shade::Dark) => "dark",
            (Look::Terminal, Shade::Light) => "light",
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
            (Look::Terminal, Shade::System) => "terminal, as the system",
            (Look::Terminal, Shade::Dark) => "terminal, dark",
            (Look::Terminal, Shade::Light) => "terminal, light",
            (Look::Soft, Shade::System) => "soft, as the system",
            (Look::Soft, Shade::Dark) => "soft, dark",
            (Look::Soft, Shade::Light) => "soft, light",
        }
    }
}

/// The look shown now (one for the whole window).
static LOOK: AtomicU8 = AtomicU8::new(0);

fn look() -> Look {
    if LOOK.load(Ordering::Relaxed) == 1 {
        Look::Soft
    } else {
        Look::Terminal
    }
}

pub fn of(look: Look, dark: bool) -> Palette {
    match (look, dark) {
        (Look::Terminal, true) => DARK,
        (Look::Terminal, false) => LIGHT,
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
    let text = std::fs::read_to_string(&file).unwrap_or_else(|_| "# openDAW's settings, one a line: name = value.\n".into());
    let mut lines: Vec<String> =
        text.lines().filter(|l| l.split_once('=').is_none_or(|(k, _)| k.trim() != name)).map(String::from).collect();
    lines.push(format!("{name} = {value}"));
    std::fs::write(&file, lines.join("\n") + "\n").map_err(|e| format!("{} could not be written: {e}", file.display()))
}

/// The theme kept (terminal, as the system, when none).
pub fn kept() -> Choice {
    setting("theme").and_then(|v| Choice::parse(&v)).unwrap_or_default()
}

/// Keeps a theme.
pub fn keep(choice: Choice) -> Result<(), String> {
    set_setting("theme", choice.name())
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
    // (terminal: the scroll bar in ink; soft: a shade off the ground)
    style.spacing.scroll = ScrollStyle { foreground_color: p.round == 0.0, ..ScrollStyle::thin() };
    style.animation_time = 0.0; // (a terminal does not fade: things are there, or not)
    let soft = p.round > 0.0;
    let round = CornerRadius::same(p.round as u8);
    let v = &mut style.visuals;
    v.dark_mode = dark;
    v.override_text_color = None;
    v.weak_text_color = Some(if soft { p.faint } else { p.fg }); // (terminal: one ink, nothing said in grey)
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
    v.selection.bg_fill = p.pick; // (what is picked, and picked text: terminal inverts)
    v.selection.stroke = Stroke::new(1.0, p.on_pick);
    v.text_cursor.stroke = Stroke::new(2.0, if soft { p.pick } else { p.fg });
    v.striped = false;
    v.button_frame = true;
    let w = &mut v.widgets;
    // Terminal: ink on the ground, with a line of ink around what can be used; buttons are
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

/// Buttons, in the terminal look: a block of ink with the text in the ground; under the pointer,
/// the other way round, so it is plain which one a click goes to. A button that marks a choice
/// (one of a list) is inverted only when it is the one chosen. A text field keeps its line of ink
/// when it has the cursor (egui would draw it in the selection's colour, which is the ground). In
/// the soft look, the widgets' own visuals (set in `apply`) do.
struct Widgets;

impl StyleProvider<ButtonStyle> for Widgets {
    fn style(&mut self, args: &StyleArgs<'_>) -> ButtonStyle {
        let mut s = StyleProvider::<ButtonStyle>::style(&mut DefaultStyle, args);
        // (a drop-down is a choice too: a line round it, its arrow in ink)
        let choice = [Button::CLASS_SELECTED, Button::CLASS_HIDE_FRAME_WHEN_INACTIVE, Button::CLASS_NO_FRAME, egui::ComboBox::CLASS]
            .iter()
            .any(|c| args.classes.has_class(c));
        if look() == Look::Terminal && !choice && matches!(args.state, WidgetState::Inactive | WidgetState::Active) {
            let p = of(Look::Terminal, args.style.visuals.dark_mode);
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
        s.atom_layout.frame.stroke.color = if look() == Look::Terminal { p.fg } else { p.faint };
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ink on the ground is as far apart as it gets; the two colours read on it too.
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
            assert!(ratio(p.accent, p.bg) >= 4.5, "{:?}", p.accent); // (WCAG's AA for text)
            assert!(ratio(p.bad, p.bg) >= 4.5, "{:?}", p.bad);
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
