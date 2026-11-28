//! The look: two colours, like a terminal. A ground and an ink: white on black, or (light) black
//! on white, the same two swapped. All text is the ink, and so is every line that sets panels or
//! boxes apart; a button is a block of ink with its text in the ground; what is picked is inverted.
//! No greys: what matters less is drawn thinner or dotted, never fainter. Colour only for the
//! two things that need it: the playhead, and a mistake. Every view takes its colours from here.

use egui::class::HasClasses as _;
use egui::style::{ScrollStyle, WidgetVisuals};
use egui::theme::{DefaultStyle, StyleProvider};
use egui::widget_style::{ButtonStyle, StyleArgs, TextEditStyle, WidgetState};
use egui::{Button, Color32, CornerRadius, FontFamily, FontId, Pos2, Shadow, Stroke, TextStyle, Theme};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The ground.
    pub bg: Color32,
    /// The ink: text, lines, what is picked.
    pub fg: Color32,
    /// The playhead.
    pub accent: Color32,
    /// A mistake.
    pub bad: Color32,
}

pub const DARK: Palette =
    Palette { bg: Color32::BLACK, fg: Color32::WHITE, accent: Color32::from_rgb(255, 176, 0), bad: Color32::from_rgb(255, 85, 85) };

pub const LIGHT: Palette =
    Palette { bg: Color32::WHITE, fg: Color32::BLACK, accent: Color32::from_rgb(190, 90, 0), bad: Color32::from_rgb(200, 0, 0) };

fn of(dark: bool) -> Palette {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

/// The palette of the theme being shown.
pub fn palette(ui: &egui::Ui) -> Palette {
    of(ui.visuals().dark_mode)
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

/// The look, for both themes; which is shown follows the system.
pub fn install(ctx: &egui::Context) {
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        ctx.style_mut_of(theme, |style| apply(style, of(dark), dark));
    }
    ctx.add_widget_theme::<ButtonStyle>(Look);
    ctx.add_widget_theme::<TextEditStyle>(Look);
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
    style.spacing.scroll = ScrollStyle { foreground_color: true, ..ScrollStyle::thin() };
    style.animation_time = 0.0; // (a terminal does not fade: things are there, or not)
    let v = &mut style.visuals;
    v.dark_mode = dark;
    v.override_text_color = None;
    v.weak_text_color = Some(p.fg); // (one ink: nothing is said in grey)
    v.panel_fill = p.bg;
    v.window_fill = p.bg;
    v.extreme_bg_color = p.bg;
    v.text_edit_bg_color = Some(p.bg);
    v.faint_bg_color = p.bg;
    v.code_bg_color = p.bg;
    v.hyperlink_color = p.fg;
    v.warn_fg_color = p.accent;
    v.error_fg_color = p.bad;
    v.window_stroke = Stroke::new(1.0, p.fg);
    v.window_corner_radius = CornerRadius::ZERO;
    v.menu_corner_radius = CornerRadius::ZERO;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.selection.bg_fill = p.fg; // (what is picked, and picked text: inverted)
    v.selection.stroke = Stroke::new(1.0, p.bg);
    v.text_cursor.stroke = Stroke::new(2.0, p.fg);
    v.striped = false;
    v.button_frame = true;
    let ink = |width: f32| Stroke::new(width, p.fg);
    let w = &mut v.widgets;
    // Ink on the ground, with a line of ink around what can be used; buttons are inverted on top
    // of this (by `Look`), the rest (a checkbox, a field, a scroll bar) stays like this.
    let states: [(&mut WidgetVisuals, f32); 5] =
        [(&mut w.noninteractive, 1.0), (&mut w.inactive, 1.0), (&mut w.hovered, 1.0), (&mut w.active, 2.0), (&mut w.open, 1.0)];
    for (state, border) in states {
        state.bg_fill = p.bg;
        state.weak_bg_fill = p.bg;
        state.bg_stroke = ink(border);
        state.fg_stroke = ink(1.0);
        state.corner_radius = CornerRadius::ZERO;
        state.expansion = 0.0;
    }
}

/// Buttons: a block of ink with the text in the ground; under the pointer, the other way round,
/// so it is plain which one a click goes to. A button that marks a choice (one of a list) is
/// inverted only when it is the one chosen. A text field keeps its line of ink when it has the
/// cursor (egui would draw it in the selection's colour, which is the ground).
struct Look;

impl StyleProvider<ButtonStyle> for Look {
    fn style(&mut self, args: &StyleArgs<'_>) -> ButtonStyle {
        let mut s = StyleProvider::<ButtonStyle>::style(&mut DefaultStyle, args);
        let choice = [Button::CLASS_SELECTED, Button::CLASS_HIDE_FRAME_WHEN_INACTIVE, Button::CLASS_NO_FRAME]
            .iter()
            .any(|c| args.classes.has_class(c));
        if !choice && matches!(args.state, WidgetState::Inactive | WidgetState::Active) {
            let p = of(args.style.visuals.dark_mode);
            s.atom_layout.frame.fill = p.fg;
            s.atom_layout.text_style.color = p.bg;
        }
        s
    }
}

impl StyleProvider<TextEditStyle> for Look {
    fn style(&mut self, args: &StyleArgs<'_>) -> TextEditStyle {
        let mut s = StyleProvider::<TextEditStyle>::style(&mut DefaultStyle, args);
        s.atom_layout.frame.stroke.color = of(args.style.visuals.dark_mode).fg;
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
    }
}
