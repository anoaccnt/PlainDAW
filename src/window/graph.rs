//! The instruments: the graph as the `graph` file wires it, sound going left to right into `out`
//! (or the file itself, as code). Below it, the picked node as its file says it: its knobs, and
//! the file itself.

use egui::{vec2, Align2, Color32, Rect, Sense, Stroke, StrokeKind};

use super::layout::{graph, Placed};
use super::{header, show_code, theme, Cx, FileText, Mode, View};
use crate::lang::parser::InKind;
use crate::project::OUT;

const BOX: egui::Vec2 = vec2(104.0, 40.0);
const GAP_X: f32 = 30.0;
const GAP_Y: f32 = 22.0;

pub struct Graph {
    mode: Mode,
    graph: FileText,
    node: FileText,
}

impl Graph {
    pub fn new() -> Self {
        Graph { mode: Mode::View, graph: FileText::default(), node: FileText::default() }
    }

    pub fn showing(mut self, mode: Mode) -> Self {
        self.mode = mode;
        self
    }

    /// The graph, drawn: a box for each node, wires between them; click a node to pick it.
    fn drawn(ui: &mut egui::Ui, cx: &mut Cx, project: &crate::project::Project, placed: &[Placed], size: egui::Vec2, height: f32) {
        egui::ScrollArea::both().id_salt("graph").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            let (response, painter) = ui.allocate_painter(size.max(vec2(ui.available_width(), 120.0)), Sense::click());
            let origin = response.rect.min + vec2(8.0, 20.0);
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
                        painter.text(to + vec2(-4.0, -3.0), Align2::RIGHT_BOTTOM, port, theme::mono(theme::SMALL), t.fg);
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
                    let kind = match node.map(|n| n.file.as_str()) {
                        // (a copy, `verb2 is verb` in the graph, plays another node's file)
                        Some(file) if file != format!("nodes/{}.node", p.name) => {
                            format!("copy of {}", file.trim_start_matches("nodes/").trim_end_matches(".node"))
                        }
                        _ => match node.and_then(|n| n.input) {
                            Some(InKind::Notes) => "plays notes",
                            Some(InKind::Audio) => "takes sound",
                            None => "makes sound",
                        }
                        .to_string(),
                    };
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
                        r.shrink(3.0),
                        (t.round - 2.0).max(0.0),
                        Stroke::new(1.0, if picked { ink } else { t.content }),
                        StrokeKind::Inside,
                    );
                }
                painter.text(r.left_top() + vec2(8.0, 7.0), Align2::LEFT_TOP, name, theme::mono(theme::BODY), ink);
                painter.text(r.left_bottom() + vec2(8.0, -6.0), Align2::LEFT_BOTTOM, kind, theme::mono(theme::SMALL), ink);
                if response.clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) && p.name != OUT {
                    clicked = Some(p.name.clone());
                }
            }
            // (over the first of those not in the graph, in the gap above it)
            if let Some(first) = placed.iter().find(|p| !p.wired) {
                let at = rect_of(first, origin).left_top() - vec2(0.0, 3.0);
                painter.text(at, Align2::LEFT_BOTTOM, "dotted: not in the graph", theme::mono(theme::SMALL), t.faint);
            }
            if let Some(name) = clicked {
                *cx.node = Some(name);
            }
        });
    }
}

fn rect_of(p: &Placed, origin: egui::Pos2) -> Rect {
    Rect::from_min_size(origin + vec2(p.column as f32 * (BOX.x + GAP_X), p.row as f32 * (BOX.y + GAP_Y)), BOX)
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
        let columns = placed.iter().map(|p| p.column + 1).max().unwrap_or(1);
        let rows = placed.iter().map(|p| p.row + 1).max().unwrap_or(1);
        let size = vec2(columns as f32 * (BOX.x + GAP_X) + 16.0, rows as f32 * (BOX.y + GAP_Y) + 28.0);
        let height = (ui.available_height() * 0.5).max(160.0);
        if self.mode == Mode::Code {
            show_code(ui, "graph code", self.graph.read(ui, project.root.join("graph")), height, "graph");
        } else {
            Self::drawn(ui, cx, project, &placed, size, height);
        }
        ui.separator();
        let Some(name) = cx.node.clone() else {
            ui.label("click an instrument to see it");
            return;
        };
        let Some(node) = project.nodes.get(&name) else {
            *cx.node = None;
            return;
        };
        ui.horizontal(|ui| {
            ui.strong(&name);
            ui.label(&node.file);
        });
        egui::Grid::new("knobs").spacing(egui::vec2(16.0, 4.0)).show(ui, |ui| {
            for k in &node.knobs {
                ui.label(&k.name);
                ui.label(format!("{} .. {}", k.min, k.max));
                ui.label(format!("starts at {}{}", k.default, k.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default()));
                ui.end_row();
            }
        });
        if node.knobs.is_empty() {
            ui.label("no knobs");
        }
        // The file itself: the node is what it says.
        ui.separator();
        show_code(ui, "source", self.node.read(ui, project.root.join(&node.file)), f32::INFINITY, &node.file);
    }
}
