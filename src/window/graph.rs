//! The instruments: the graph as the `graph` file wires it, sound going left to right into `out`
//! (or the file itself, as code); a click on a node picks it, a click on no node lets it go; a
//! node's right-click menu duplicates it. Ctrl+wheel (or a pinch)
//! zooms it, the point under the pointer staying where it is; held and dragged, it moves. Below it, the picked
//! node: its knobs (dragged up or down, they are heard as they turn, and their starting value is
//! written into the node's file when the drag ends), or its file as code.

use egui::{vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind};

use super::editing;
use super::layout::{graph, Placed};
use super::{header, show_code, theme, Ask, Cx, FileText, Mode, View};
use crate::lang::parser::InKind;
use crate::project::OUT;

const BOX: egui::Vec2 = vec2(104.0, 40.0);
const GAP_X: f32 = 30.0;
const GAP_Y: f32 = 22.0;

pub struct Graph {
    mode: Mode,
    graph: FileText,
    node: FileText,
    /// The picked node shown as its knobs (view) or its file (code).
    node_mode: Mode,
    /// A knob being turned: its node and name, where its drag is (0 to 1 along its range), and
    /// its value now.
    turning: Option<(String, String, f64, f64)>,
    /// The node a right-click menu is for.
    menu: Option<String>,
    /// How large the graph is drawn, and where its scroll area was and was on screen last frame.
    scale: f32,
    last: Option<(egui::Vec2, Rect)>,
}

/// A knob's value along its range, 0 to 1: by ratios when the range spans a hundredfold or
/// more (frequencies, times), else in steps alike.
fn along(k: &crate::lang::parser::KnobDecl, v: f64) -> f64 {
    if k.min > 0.0 && k.max / k.min >= 100.0 {
        ((v / k.min).ln() / (k.max / k.min).ln()).clamp(0.0, 1.0)
    } else {
        ((v - k.min) / (k.max - k.min)).clamp(0.0, 1.0)
    }
}

/// The value at `f` (0 to 1) along a knob's range: on its steps, else to as many decimals as a
/// step of a thousandth of it shows.
fn at_along(k: &crate::lang::parser::KnobDecl, f: f64) -> f64 {
    let f = f.clamp(0.0, 1.0);
    let (v, step) = if k.min > 0.0 && k.max / k.min >= 100.0 {
        let v = k.min * (k.max / k.min).powf(f);
        (v, v * (k.max / k.min).ln() / 1000.0)
    } else {
        (k.min + (k.max - k.min) * f, (k.max - k.min) / 1000.0)
    };
    let (v, step) = match k.step {
        Some(s) => (k.snapped(v), s),
        None => (v, step),
    };
    let decimals = (-step.log10()).ceil().clamp(0.0, 6.0) as i32;
    let scale = 10f64.powi(decimals);
    ((v * scale).round() / scale).clamp(k.min, k.max)
}

impl Graph {
    pub fn new() -> Self {
        Graph {
            mode: Mode::View,
            graph: FileText::default(),
            node: FileText::default(),
            node_mode: Mode::View,
            turning: None,
            menu: None,
            scale: 1.0,
            last: None,
        }
    }

    /// The picked node's knobs: a row each, its name, the knob (its starting value; while the song
    /// plays, a dot where the commands have it now), its value. A knob of choices is a dropdown of
    /// them in the value's place (while the song plays, the one the commands have now beside it).
    fn knobs(&mut self, ui: &mut egui::Ui, cx: &mut Cx, project: &crate::project::Project, name: &str) {
        let Some(node) = project.nodes.get(name) else { return };
        if node.knobs.is_empty() {
            ui.label(theme::quiet("no knobs"));
            return;
        }
        let t = theme::palette(ui);
        let live = cx.knobs.clone();
        egui::ScrollArea::vertical().id_salt("knobs").auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("knobs").spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                for (i, k) in node.knobs.iter().enumerate() {
                    let turning = self.turning.as_ref().filter(|(n, kn, _, _)| n == name && kn == &k.name);
                    let value = turning.map(|t| t.3).unwrap_or(k.default);
                    ui.label(&k.name);
                    if !k.choices.is_empty() {
                        ui.label("");
                        ui.horizontal(|ui| {
                            let mut picked = None;
                            let now = k.choice(k.default).unwrap_or_default();
                            egui::ComboBox::from_id_salt(("choice", name, &k.name)).selected_text(now).show_ui(ui, |ui| {
                                for (j, c) in k.choices.iter().enumerate() {
                                    if ui.selectable_label(j as f64 == k.default, c.as_str()).clicked() {
                                        picked = Some(j as f64);
                                    }
                                }
                            });
                            if let Some(change) =
                                picked.filter(|v| *v != k.default).and_then(|v| editing::knob_start(project, name, &k.name, v))
                            {
                                cx.asks.push(Ask::Write(change));
                            }
                            if let Some(playing) = live.as_ref().and_then(|v| v.get(i)).and_then(|v| k.choice(*v)) {
                                if playing != now {
                                    ui.label(egui::RichText::new(playing).color(t.accent)).on_hover_text("where the commands have it now");
                                }
                            }
                        });
                        ui.end_row();
                        continue;
                    }
                    let (resp, painter) = ui.allocate_painter(vec2(26.0, 26.0), Sense::click_and_drag());
                    let unit = k.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default();
                    let resp = resp.on_hover_text(match k.step {
                        Some(s) => format!("{} .. {}{unit}, in steps of {s}: drag up or down", k.min, k.max),
                        None => format!("{} .. {}{unit}: drag up or down (Shift: finely)", k.min, k.max),
                    });
                    // The knob: a ring, the part up to its value drawn over it, a line to it.
                    let c = resp.rect.center();
                    let r = 11.0;
                    let angle = |f: f64| std::f32::consts::PI * (0.75 + 1.5 * f as f32);
                    let on = |f: f64, rr: f32| c + vec2(angle(f).cos(), angle(f).sin()) * rr;
                    let ring = |to: f64| (0..=24).map(|s| on(to * s as f64 / 24.0, r)).collect::<Vec<_>>();
                    painter.add(egui::Shape::line(ring(1.0), Stroke::new(1.0, t.line)));
                    let f = along(k, value);
                    let ink = if resp.hovered() || resp.dragged() { t.pick } else { t.content };
                    painter.add(egui::Shape::line(ring(f), Stroke::new(3.0, ink)));
                    painter.line_segment([c, on(f, r)], Stroke::new(2.0, t.fg));
                    if let Some(now) = live.as_ref().and_then(|v| v.get(i)) {
                        if (along(k, *now) - f).abs() > 0.004 {
                            painter.circle_filled(on(along(k, *now), r), 3.0, t.accent);
                        }
                    }
                    if resp.drag_started() {
                        self.turning = Some((name.to_string(), k.name.clone(), f, k.default));
                    }
                    if resp.dragged() {
                        if let Some(turn) = self.turning.as_mut().filter(|(n, kn, _, _)| n == name && kn == &k.name) {
                            let fine = ui.input(|i| i.modifiers.shift);
                            turn.2 = (turn.2 - resp.drag_delta().y as f64 / if fine { 2000.0 } else { 200.0 }).clamp(0.0, 1.0);
                            let v = at_along(k, turn.2);
                            if v != turn.3 {
                                turn.3 = v;
                                cx.asks.push(Ask::Turn { node: name.to_string(), knob: k.name.clone(), value: v });
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some((_, _, _, v)) = self.turning.take() {
                            if let Some(change) = editing::knob_start(project, name, &k.name, v) {
                                cx.asks.push(Ask::Write(change));
                            }
                        }
                    }
                    let shown = crate::edit::number(value);
                    ui.label(format!("{shown}{}", k.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default()));
                    ui.end_row();
                }
            });
        });
    }

    pub fn showing(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// The graph, drawn: a box for each node, wires between them; click a node to pick it.
    /// How large the graph is drawn (at its scale): to the last box's edge (no gap after it, or a
    /// graph that fits would scroll), and the margins.
    fn size(&self, placed: &[Placed]) -> egui::Vec2 {
        let columns = placed.iter().map(|p| p.column + 1).max().unwrap_or(1) as f32;
        let rows = placed.iter().map(|p| p.row + 1).max().unwrap_or(1) as f32;
        vec2(columns * (BOX.x + GAP_X) - GAP_X, rows * (BOX.y + GAP_Y) - GAP_Y) * self.scale + vec2(16.0, 28.0)
    }

    fn drawn(&mut self, ui: &mut egui::Ui, cx: &mut Cx, project: &crate::project::Project, placed: &[Placed], height: f32) {
        // Ctrl+wheel or a pinch over it: larger or smaller, the point under the pointer kept there.
        let mut area = egui::ScrollArea::both().id_salt("graph").max_height(height).auto_shrink([false, true]);
        let (zoom, pointer) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        if let (Some(q), Some((offset, inside))) = (pointer, self.last) {
            if zoom != 1.0 && inside.contains(q) {
                let old = self.scale;
                self.scale = (old * zoom).clamp(0.4, 2.5);
                let rel = q - inside.min;
                area = area.scroll_offset(((offset + rel) * (self.scale / old) - rel).max(egui::Vec2::ZERO));
            }
        }
        let s = self.scale;
        let size = self.size(placed);
        let menu = &mut self.menu;
        let shown = area.show(ui, |ui| {
            let (response, painter) = ui.allocate_painter(size.max(vec2(ui.available_width(), 120.0)), Sense::click_and_drag());
            // Held and dragged: the graph moves with the pointer.
            if response.dragged() {
                ui.scroll_with_delta_animation(response.drag_delta(), egui::style::ScrollAnimation::none());
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            let origin = response.rect.min + vec2(8.0, 20.0);
            let rect_of = |p: &Placed, origin: egui::Pos2| rect_of(p, origin, s);
            let (body, small) = (theme::mono(theme::BODY * s), theme::mono(theme::SMALL * s));
            let at = |name: &str| placed.iter().find(|p| p.name == name).map(|p| rect_of(p, origin));
            let t = theme::palette(ui);
            // Wires: thin; those of the picked node, thicker. Into a side input: dotted, the input's
            // name where it arrives.
            for e in &project.edges {
                let (Some(a), Some(b)) = (at(&e.from), at(&e.to)) else { continue };
                let (from, to) = (a.right_center(), b.left_center());
                let pull = ((to.x - from.x) * 0.5).max(30.0);
                let lit = cx.node.as_deref().is_some_and(|n| n == e.from || n == e.to);
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                    [from, from + vec2(pull, 0.0), to - vec2(pull, 0.0), to],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(if lit { 2.0 } else { 1.0 }, if lit { t.fg } else { t.faint }),
                );
                match &e.port {
                    None => {
                        painter.add(curve);
                    }
                    Some(port) => {
                        theme::dotted(&painter, &curve.flatten(Some(0.5)), if lit { t.fg } else { t.faint });
                        painter.text(to + vec2(-4.0, -3.0), Align2::RIGHT_BOTTOM, port, small.clone(), t.fg);
                    }
                }
            }
            // Nodes: a box with a line around it (dotted when not wired in); the picked one inverted.
            let mut clicked = None;
            for p in placed {
                let r = rect_of(p, origin);
                let picked = cx.node.as_deref() == Some(p.name.as_str());
                let (name, kind) = if p.name == OUT {
                    ("out".to_string(), "what you hear".to_string())
                } else {
                    let node = project.nodes.get(&p.name);
                    let kind = match node.and_then(|n| n.input) {
                        Some(InKind::Notes) => "plays notes",
                        Some(InKind::Audio) => "takes sound",
                        None => "makes sound",
                    }
                    .to_string();
                    (p.name.clone(), kind)
                };
                let (fill, ink) = if picked { (t.pick, t.on_pick) } else { (t.boxes, t.fg) };
                painter.rect_filled(r, t.round, fill);
                if p.wired {
                    painter.rect_stroke(r, t.round, Stroke::new(1.0, if picked { t.pick } else { t.line }), StrokeKind::Inside);
                } else {
                    let r = r.shrink(0.5);
                    theme::dotted(&painter, &[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()], t.faint);
                }
                if p.name == OUT {
                    painter.rect_stroke(
                        r.shrink(3.0 * s),
                        (t.round - 2.0).max(0.0),
                        Stroke::new(1.0, if picked { ink } else { t.content }),
                        StrokeKind::Inside,
                    );
                }
                painter.text(r.left_top() + vec2(8.0, 7.0) * s, Align2::LEFT_TOP, name, body.clone(), ink);
                painter.text(r.left_bottom() + vec2(8.0, -6.0) * s, Align2::LEFT_BOTTOM, kind, small.clone(), ink);
                if response.clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) && p.name != OUT {
                    clicked = Some(p.name.clone());
                }
                // (right-clicked: its menu, and it picked, as a click picks it)
                if response.secondary_clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) && p.name != OUT {
                    *menu = Some(p.name.clone());
                    clicked = Some(p.name.clone());
                }
            }
            // (one not in the graph, drawn dotted: said under the pointer)
            if response.hover_pos().is_some_and(|q| placed.iter().any(|p| !p.wired && rect_of(p, origin).contains(q))) {
                response.clone().on_hover_text_at_pointer("dotted: not in the graph (no wire to or from it yet)");
            }
            if response.secondary_clicked()
                && !placed.iter().any(|p| p.name != OUT && response.interact_pointer_pos().is_some_and(|q| rect_of(p, origin).contains(q)))
            {
                *menu = None;
            }
            // A node's menu: a copy of it (its file), where it is (for the AI).
            response.context_menu(|ui| {
                super::theme::menu(ui);
                let Some(name) = menu.clone() else {
                    ui.close();
                    return;
                };
                let file = project.nodes.get(&name).map(|n| n.file.clone()).unwrap_or_default();
                if ui.add(theme::item("Duplicate")).on_hover_text("its file copied, under a name of its own").clicked() {
                    if let Some(change) = editing::duplicate_node(project, &name) {
                        cx.asks.push(Ask::Write(change));
                    }
                    ui.close();
                }
                if ui.add(theme::item("Copy its place")).on_hover_text(format!("{file}: to tell your AI")).clicked() {
                    ui.ctx().copy_text(file);
                    ui.close();
                }
            });
            // (a click on no box at all: no instrument picked)
            let on_a_box = |q: egui::Pos2| placed.iter().any(|p| rect_of(p, origin).contains(q));
            if response.clicked() && clicked.is_none() && response.interact_pointer_pos().is_some_and(|q| !on_a_box(q)) {
                *cx.node = None;
            }
            if let Some(name) = clicked {
                *cx.node = Some(name);
            }
        });
        self.last = Some((shown.state.clamped_offset(), shown.inner_rect));
    }
}

/// Where a node's box is drawn, `s` times as large as it is at first.
fn rect_of(p: &Placed, origin: egui::Pos2, s: f32) -> Rect {
    Rect::from_min_size(origin + vec2(p.column as f32 * (BOX.x + GAP_X), p.row as f32 * (BOX.y + GAP_Y)) * s, BOX * s)
}

impl View for Graph {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        let Some(project) = cx.project else {
            ui.heading("Instruments");
            ui.label("(the project could not be read)");
            return;
        };
        header(ui, "Instruments", "graph", &mut self.mode);
        let placed = graph(project);
        let height = (ui.available_height() * 0.5).max(160.0);
        if self.mode == Mode::Code {
            // (as tall as the graph was drawn: what is below stays where it was)
            let drawn = self.size(&placed).y.max(120.0).min(height);
            show_code(ui, "graph code", self.graph.read(ui, project.root.join("graph")), drawn, "graph");
        } else {
            self.drawn(ui, cx, project, &placed, height);
        }
        ui.separator();
        let Some(name) = cx.node.clone() else {
            ui.label(theme::quiet("click an instrument to see it"));
            return;
        };
        let Some(node) = project.nodes.get(&name) else {
            *cx.node = None;
            return;
        };
        let file = node.file.clone();
        header(ui, &name, &file, &mut self.node_mode);
        if self.node_mode == Mode::Code {
            show_code(ui, "source", self.node.read(ui, project.root.join(&file)), f32::INFINITY, &file);
        } else {
            self.knobs(ui, cx, project, &name);
        }
    }
}
