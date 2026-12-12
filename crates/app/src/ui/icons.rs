//! Vector icons drawn with the egui painter, so the UI needs no icon font
//! and stays crisp at any display scale.

use std::f32::consts::{FRAC_PI_6, PI};

use egui::{Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, vec2};

use super::theme::{ACCENT, ACCENT_TINT, HOVER, TEXT, TEXT_DISABLED};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Rotate,
    Magnify,
    Translate,
    Select,
    Distance,
    Angle,
    Dihedral,
    Hide,
    New,
    Open,
    Save,
    Export,
    Undo,
    Redo,
    Fit,
    Plus,
    Move,
    Turn,
    AddAtom,
    Adsorb,
    Play,
    Pause,
    StepBack,
    StepForward,
    First,
    Last,
}

/// A square icon button. Disabled buttons still report hover for tooltips.
pub fn button(ui: &mut Ui, icon: Icon, size: f32, selected: bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, format!("{icon:?}"))
    });
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 2.0, ACCENT_TINT);
        } else if enabled && response.hovered() {
            painter.rect_filled(rect, 2.0, HOVER);
        }
        let color = match (enabled, selected) {
            (false, _) => TEXT_DISABLED,
            (true, true) => ACCENT,
            (true, false) => TEXT,
        };
        let inset = (size * 0.22).round();
        paint(painter, rect.shrink(inset), icon, Stroke::new(1.5, color));
    }
    response
}

/// Maps unit coordinates (0..1, y down) into `rect`.
struct Grid(Rect);

impl Grid {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        self.0.min + vec2(x, y) * self.0.size()
    }

    fn s(&self, v: f32) -> f32 {
        v * self.0.width()
    }
}

fn arc(center: Pos2, radius: f32, start: f32, end: f32) -> Vec<Pos2> {
    let steps = 24;
    (0..=steps)
        .map(|i| {
            let a = start + (end - start) * i as f32 / steps as f32;
            center + vec2(a.cos(), a.sin()) * radius
        })
        .collect()
}

/// Two short strokes forming an arrowhead at `tip`, pointing along `dir`.
fn arrow_head(painter: &Painter, tip: Pos2, dir: Vec2, length: f32, stroke: Stroke) {
    let back = -dir.normalized() * length;
    for angle in [FRAC_PI_6, -FRAC_PI_6] {
        let (s, c) = angle.sin_cos();
        let wing = vec2(back.x * c - back.y * s, back.x * s + back.y * c);
        painter.line_segment([tip, tip + wing], stroke);
    }
}

fn polyline(painter: &Painter, points: Vec<Pos2>, stroke: Stroke) {
    painter.add(Shape::line(points, stroke));
}

/// Draws `icon` inside `rect` with `stroke`.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, stroke: Stroke) {
    let g = Grid(rect);
    let head = g.s(0.28);
    match icon {
        Icon::Rotate => {
            let (start, end) = (-0.6 * PI, 1.1 * PI);
            let points = arc(g.p(0.5, 0.5), g.s(0.42), start, end);
            let tip = *points.last().expect("arc has points");
            polyline(painter, points, stroke);
            arrow_head(painter, tip, vec2(-end.sin(), end.cos()), head, stroke);
        }
        Icon::Magnify => {
            painter.circle_stroke(g.p(0.4, 0.4), g.s(0.3), stroke);
            let handle = Stroke::new(stroke.width * 1.8, stroke.color);
            painter.line_segment([g.p(0.62, 0.62), g.p(0.95, 0.95)], handle);
        }
        Icon::Translate => {
            painter.line_segment([g.p(0.0, 0.5), g.p(1.0, 0.5)], stroke);
            painter.line_segment([g.p(0.5, 0.0), g.p(0.5, 1.0)], stroke);
            for (tip, dir) in [
                (g.p(0.0, 0.5), vec2(-1.0, 0.0)),
                (g.p(1.0, 0.5), vec2(1.0, 0.0)),
                (g.p(0.5, 0.0), vec2(0.0, -1.0)),
                (g.p(0.5, 1.0), vec2(0.0, 1.0)),
            ] {
                arrow_head(painter, tip, dir, head * 0.8, stroke);
            }
        }
        Icon::Select => {
            let points = [
                (0.22, 0.02),
                (0.22, 0.82),
                (0.42, 0.64),
                (0.56, 0.98),
                (0.70, 0.92),
                (0.56, 0.58),
                (0.82, 0.58),
            ];
            painter
                .add(Shape::closed_line(points.iter().map(|&(x, y)| g.p(x, y)).collect(), stroke));
        }
        Icon::Distance => {
            painter.line_segment([g.p(0.05, 0.5), g.p(0.95, 0.5)], stroke);
            painter.line_segment([g.p(0.05, 0.25), g.p(0.05, 0.75)], stroke);
            painter.line_segment([g.p(0.95, 0.25), g.p(0.95, 0.75)], stroke);
            arrow_head(painter, g.p(0.08, 0.5), vec2(-1.0, 0.0), head * 0.7, stroke);
            arrow_head(painter, g.p(0.92, 0.5), vec2(1.0, 0.0), head * 0.7, stroke);
        }
        Icon::Angle => {
            let vertex = g.p(0.1, 0.9);
            painter.line_segment([vertex, g.p(1.0, 0.9)], stroke);
            painter.line_segment([vertex, g.p(0.62, 0.08)], stroke);
            let to = (g.p(0.62, 0.08) - vertex).angle();
            polyline(painter, arc(vertex, g.s(0.45), to, 0.0), stroke);
        }
        Icon::Dihedral => {
            let points = [g.p(0.05, 0.3), g.p(0.35, 0.8), g.p(0.65, 0.2), g.p(0.95, 0.7)];
            polyline(painter, points.to_vec(), stroke);
            for p in points {
                painter.circle_filled(p, stroke.width * 1.4, stroke.color);
            }
        }
        Icon::Hide => {
            let steps = 20;
            let lid = |sign: f32| {
                (0..=steps).map(move |i| {
                    let t = i as f32 / steps as f32;
                    (t, 0.5 + sign * 0.3 * (PI * t).sin())
                })
            };
            let mut outline: Vec<Pos2> = lid(-1.0).map(|(t, y)| g.p(t, y)).collect();
            outline.extend(lid(1.0).collect::<Vec<_>>().into_iter().rev().map(|(t, y)| g.p(t, y)));
            painter.add(Shape::closed_line(outline, stroke));
            painter.circle_stroke(g.p(0.5, 0.5), g.s(0.13), stroke);
            painter.line_segment([g.p(0.1, 0.95), g.p(0.9, 0.05)], stroke);
        }
        Icon::New => {
            let page =
                [g.p(0.15, 0.0), g.p(0.62, 0.0), g.p(0.85, 0.23), g.p(0.85, 1.0), g.p(0.15, 1.0)];
            painter.add(Shape::closed_line(page.to_vec(), stroke));
            polyline(painter, vec![g.p(0.62, 0.0), g.p(0.62, 0.23), g.p(0.85, 0.23)], stroke);
        }
        Icon::Open => {
            let back = [
                g.p(0.0, 0.9),
                g.p(0.0, 0.1),
                g.p(0.35, 0.1),
                g.p(0.45, 0.22),
                g.p(0.85, 0.22),
                g.p(0.85, 0.4),
            ];
            polyline(painter, back.to_vec(), stroke);
            let front = [g.p(0.0, 0.9), g.p(0.18, 0.4), g.p(1.0, 0.4), g.p(0.82, 0.9)];
            painter.add(Shape::closed_line(front.to_vec(), stroke));
        }
        Icon::Save => {
            let body = [
                g.p(0.05, 0.05),
                g.p(0.78, 0.05),
                g.p(0.95, 0.22),
                g.p(0.95, 0.95),
                g.p(0.05, 0.95),
            ];
            painter.add(Shape::closed_line(body.to_vec(), stroke));
            let shutter = Rect::from_min_max(g.p(0.25, 0.05), g.p(0.7, 0.33));
            painter.rect_stroke(shutter, 0.0, stroke, StrokeKind::Middle);
            let label = Rect::from_min_max(g.p(0.22, 0.55), g.p(0.78, 0.95));
            painter.rect_stroke(label, 0.0, stroke, StrokeKind::Middle);
        }
        Icon::Export => {
            let frame = Rect::from_min_max(g.p(0.0, 0.1), g.p(1.0, 0.9));
            painter.rect_stroke(frame, g.s(0.06), stroke, StrokeKind::Middle);
            polyline(
                painter,
                vec![
                    g.p(0.08, 0.82),
                    g.p(0.38, 0.45),
                    g.p(0.58, 0.68),
                    g.p(0.72, 0.55),
                    g.p(0.92, 0.82),
                ],
                stroke,
            );
            painter.circle_stroke(g.p(0.74, 0.3), g.s(0.09), stroke);
        }
        Icon::Undo | Icon::Redo => {
            // From the left, over the top, down to the lower right; the
            // arrowhead sits on the left end pointing down.
            let mut points = arc(g.p(0.5, 0.55), g.s(0.38), -PI, 0.3 * PI);
            if icon == Icon::Redo {
                for p in &mut points {
                    p.x = rect.center().x * 2.0 - p.x;
                }
            }
            let tip = points[0];
            polyline(painter, points, stroke);
            arrow_head(painter, tip, vec2(0.0, 1.0), head, stroke);
        }
        Icon::Fit => {
            let l = 0.32;
            for (corner, dx, dy) in [
                (g.p(0.0, 0.0), 1.0, 1.0),
                (g.p(1.0, 0.0), -1.0, 1.0),
                (g.p(0.0, 1.0), 1.0, -1.0),
                (g.p(1.0, 1.0), -1.0, -1.0),
            ] {
                polyline(
                    painter,
                    vec![corner + vec2(dx * g.s(l), 0.0), corner, corner + vec2(0.0, dy * g.s(l))],
                    stroke,
                );
            }
            painter.circle_stroke(rect.center(), g.s(0.14), stroke);
        }
        Icon::Plus => {
            painter.line_segment([g.p(0.5, 0.15), g.p(0.5, 0.85)], stroke);
            painter.line_segment([g.p(0.15, 0.5), g.p(0.85, 0.5)], stroke);
        }
        Icon::Move => {
            // Three axes from a corner, as the gizmo draws them.
            let origin = g.p(0.22, 0.78);
            for (tip, dir) in [
                (g.p(1.0, 0.78), vec2(1.0, 0.0)),
                (g.p(0.22, 0.0), vec2(0.0, -1.0)),
                (g.p(0.72, 0.28), vec2(1.0, -1.0)),
            ] {
                painter.line_segment([origin, tip], stroke);
                arrow_head(painter, tip, dir, head * 0.8, stroke);
            }
            painter.rect_filled(
                Rect::from_center_size(origin, Vec2::splat(g.s(0.16))),
                0.0,
                stroke.color,
            );
        }
        Icon::Turn => {
            // A ring about an upright axis, its front arc ending in an arrow.
            painter.line_segment([g.p(0.5, 0.0), g.p(0.5, 1.0)], stroke);
            let steps = 24;
            let ring: Vec<Pos2> = (0..=steps)
                .map(|i| {
                    let a = 0.15 * PI + 1.7 * PI * i as f32 / steps as f32;
                    g.p(0.5 + 0.46 * a.cos(), 0.5 + 0.2 * a.sin())
                })
                .collect();
            let tip = *ring.last().expect("ring has points");
            let before = ring[ring.len() - 2];
            polyline(painter, ring, stroke);
            arrow_head(painter, tip, tip - before, head * 0.8, stroke);
        }
        Icon::AddAtom => {
            painter.circle_stroke(g.p(0.4, 0.6), g.s(0.36), stroke);
            painter.line_segment([g.p(0.82, 0.0), g.p(0.82, 0.36)], stroke);
            painter.line_segment([g.p(0.64, 0.18), g.p(1.0, 0.18)], stroke);
        }
        Icon::Adsorb => {
            // A row of surface atoms with a molecule standing in a hollow.
            for x in [0.17, 0.5, 0.83] {
                painter.circle_stroke(g.p(x, 0.83), g.s(0.15), stroke);
            }
            painter.circle_stroke(g.p(0.335, 0.5), g.s(0.11), stroke);
            painter.line_segment([g.p(0.335, 0.39), g.p(0.335, 0.27)], stroke);
            painter.circle_stroke(g.p(0.335, 0.16), g.s(0.11), stroke);
        }
        Icon::Play => triangle(painter, &g, 0.2, 0.9, stroke),
        Icon::Pause => {
            for x in [0.22, 0.62] {
                bar(painter, &g, x, 0.16, stroke);
            }
        }
        Icon::StepForward => {
            triangle(painter, &g, 0.12, 0.7, stroke);
            bar(painter, &g, 0.74, 0.14, stroke);
        }
        Icon::StepBack => {
            triangle(painter, &g, 0.88, 0.3, stroke);
            bar(painter, &g, 0.12, 0.14, stroke);
        }
        Icon::Last => {
            triangle(painter, &g, 0.04, 0.44, stroke);
            triangle(painter, &g, 0.4, 0.8, stroke);
            bar(painter, &g, 0.82, 0.12, stroke);
        }
        Icon::First => {
            triangle(painter, &g, 0.96, 0.56, stroke);
            triangle(painter, &g, 0.6, 0.2, stroke);
            bar(painter, &g, 0.06, 0.12, stroke);
        }
    }
}

/// A filled triangle from the vertical edge at `back` to the point at
/// `tip` (right of it to point right, left to point left).
fn triangle(painter: &Painter, g: &Grid, back: f32, tip: f32, stroke: Stroke) {
    let points = vec![g.p(back, 0.1), g.p(tip, 0.5), g.p(back, 0.9)];
    painter.add(Shape::convex_polygon(points, stroke.color, Stroke::NONE));
}

/// A filled upright bar from `x`, `width` wide.
fn bar(painter: &Painter, g: &Grid, x: f32, width: f32, stroke: Stroke) {
    painter.rect_filled(Rect::from_min_max(g.p(x, 0.1), g.p(x + width, 0.9)), 0.0, stroke.color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_paints() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::splat(20.0));
            for icon in [
                Icon::Rotate,
                Icon::Magnify,
                Icon::Translate,
                Icon::Select,
                Icon::Distance,
                Icon::Angle,
                Icon::Dihedral,
                Icon::Hide,
                Icon::New,
                Icon::Open,
                Icon::Save,
                Icon::Export,
                Icon::Undo,
                Icon::Redo,
                Icon::Fit,
                Icon::Plus,
                Icon::Move,
                Icon::Turn,
                Icon::AddAtom,
                Icon::Adsorb,
                Icon::Play,
                Icon::Pause,
                Icon::StepBack,
                Icon::StepForward,
                Icon::First,
                Icon::Last,
            ] {
                paint(&painter, rect, icon, Stroke::new(1.5, egui::Color32::WHITE));
            }
        });
        // egui asserts that texture deltas are consumed.
        output.textures_delta.clear();
    }
}
