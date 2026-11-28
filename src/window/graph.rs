//! The instruments: the graph as the `graph` file wires it, sound going left to right into `out`.
//! Below it, the picked node as its file says it: its knobs, and the file itself.

use egui::{vec2, Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind};

use super::layout::{graph, Placed};
use super::{node_color, Cx, View};
use crate::lang::parser::InKind;
use crate::project::OUT;

const BOX: egui::Vec2 = vec2(100.0, 36.0);
const GAP_X: f32 = 40.0;
const GAP_Y: f32 = 22.0;

#[derive(Default)]
pub struct Graph {
    text: Option<(String, String)>, // (file, its text) for the picked node
}

impl Graph {
    pub fn new() -> Self {
        Graph::default()
    }
}

fn rect_of(p: &Placed, origin: egui::Pos2) -> Rect {
    Rect::from_min_size(origin + vec2(p.column as f32 * (BOX.x + GAP_X), p.row as f32 * (BOX.y + GAP_Y)), BOX)
}

impl View for Graph {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx) {
        ui.heading("Instruments");
        let Some(project) = cx.project else {
            ui.weak("(the project could not be read)");
            return;
        };
        let placed = graph(project);
        let columns = placed.iter().map(|p| p.column + 1).max().unwrap_or(1);
        let rows = placed.iter().map(|p| p.row + 1).max().unwrap_or(1);
        let size = vec2(columns as f32 * (BOX.x + GAP_X) + 16.0, rows as f32 * (BOX.y + GAP_Y) + 16.0);
        let height = (ui.available_height() * 0.5).max(160.0);
        egui::ScrollArea::both().id_salt("graph").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            let (response, painter) = ui.allocate_painter(size.max(vec2(ui.available_width(), 120.0)), Sense::click());
            let origin = response.rect.min + vec2(8.0, 8.0);
            let at = |name: &str| placed.iter().find(|p| p.name == name).map(|p| rect_of(p, origin));
            for e in &project.edges {
                let (Some(a), Some(b)) = (at(&e.from), at(&e.to)) else { continue };
                let (from, to) = (a.right_center(), b.left_center());
                let pull = ((to.x - from.x) * 0.5).max(30.0);
                let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                    [from, from + vec2(pull, 0.0), to - vec2(pull, 0.0), to],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::new(2.0, node_color(&e.from, 0.7)),
                );
                painter.add(curve);
            }
            let mut clicked = None;
            for p in &placed {
                let r = rect_of(p, origin);
                let picked = cx.node.as_deref() == Some(p.name.as_str());
                let (fill, label) = if p.name == OUT {
                    (Color32::from_gray(60), "out\nwhat you hear".to_string())
                } else {
                    let kind = match project.nodes.get(&p.name).and_then(|n| n.input) {
                        Some(InKind::Notes) => "plays notes",
                        Some(InKind::Audio) => "takes sound",
                        None => "makes sound",
                    };
                    (node_color(&p.name, if picked { 1.0 } else { 0.35 }), format!("{}\n{kind}", p.name))
                };
                painter.rect_filled(r, 6.0, fill);
                if picked {
                    painter.rect_stroke(r, 6.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Outside);
                }
                if !p.wired {
                    painter.rect_stroke(r, 6.0, Stroke::new(1.0, Color32::from_gray(140)), StrokeKind::Inside);
                }
                // (dark text on a bright box, light on a dark one)
                let [cr, cg, cb, _] = fill.to_array();
                let light = 0.299 * cr as f32 + 0.587 * cg as f32 + 0.114 * cb as f32 > 150.0;
                let ink = if light { Color32::from_gray(20) } else { Color32::WHITE };
                painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(12.0), ink);
                if response.clicked() && response.interact_pointer_pos().is_some_and(|q| r.contains(q)) && p.name != OUT {
                    clicked = Some(p.name.clone());
                }
            }
            if placed.iter().any(|p| !p.wired) {
                let r = Rect::from_min_size(origin, vec2(BOX.x, 12.0));
                painter.text(
                    r.left_top() - vec2(0.0, 2.0),
                    Align2::LEFT_BOTTOM,
                    "not in the graph",
                    FontId::proportional(10.0),
                    Color32::GRAY,
                );
            }
            if let Some(name) = clicked {
                *cx.node = Some(name);
            }
        });
        ui.separator();
        let Some(name) = cx.node.clone() else {
            ui.weak("click an instrument to see it");
            return;
        };
        let Some(node) = project.nodes.get(&name) else {
            *cx.node = None;
            return;
        };
        ui.horizontal(|ui| {
            ui.strong(&name);
            ui.weak(&node.file);
        });
        egui::Grid::new("knobs").striped(true).show(ui, |ui| {
            for k in &node.knobs {
                ui.label(&k.name);
                ui.weak(format!("{} .. {}", k.min, k.max));
                ui.label(format!("starts at {}{}", k.default, k.unit.as_ref().map(|u| format!(" {u}")).unwrap_or_default()));
                ui.end_row();
            }
        });
        if node.knobs.is_empty() {
            ui.weak("no knobs");
        }
        // The file itself: the node is what it says.
        let path = project.root.join(&node.file);
        if self.text.as_ref().map(|t| &t.0) != Some(&node.file) || ui.ctx().cumulative_frame_nr().is_multiple_of(30) {
            self.text = Some((node.file.clone(), std::fs::read_to_string(&path).unwrap_or_default()));
        }
        ui.separator();
        egui::ScrollArea::vertical().id_salt("source").auto_shrink([false, false]).show(ui, |ui| {
            if let Some((_, text)) = &self.text {
                ui.label(egui::RichText::new(text).monospace().size(12.0));
            }
        });
    }
}
