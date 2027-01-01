//! The plot canvas of the window: an egui painter.

use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, pos2};

use super::{Align, Canvas, Color};

pub struct ScreenCanvas<'a> {
    painter: &'a Painter,
    origin: Pos2,
    clip: Option<Rect>,
}

fn color32([r, g, b, a]: Color) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

impl std::fmt::Debug for ScreenCanvas<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenCanvas").field("origin", &self.origin).finish_non_exhaustive()
    }
}

impl<'a> ScreenCanvas<'a> {
    /// Draws at `origin` (the plot's top left) with `painter`.
    pub fn new(painter: &'a Painter, origin: Pos2) -> Self {
        Self { painter, origin, clip: None }
    }

    fn at(&self, [x, y]: [f32; 2]) -> Pos2 {
        pos2(self.origin.x + x, self.origin.y + y)
    }

    fn painter(&self) -> Painter {
        match self.clip {
            Some(rect) => self.painter.with_clip_rect(rect.intersect(self.painter.clip_rect())),
            None => self.painter.clone(),
        }
    }
}

impl Canvas for ScreenCanvas<'_> {
    fn line(&mut self, points: &[[f32; 2]], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let points: Vec<Pos2> = points.iter().map(|&p| self.at(p)).collect();
        self.painter().line(points, Stroke::new(width, color32(color)));
    }

    fn fill_rect(&mut self, min: [f32; 2], max: [f32; 2], color: Color) {
        self.painter().rect_filled(
            Rect::from_min_max(self.at(min), self.at(max)),
            0.0,
            color32(color),
        );
    }

    fn disc(&mut self, center: [f32; 2], radius: f32, color: Color) {
        self.painter().circle_filled(self.at(center), radius, color32(color));
    }

    fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        if points.len() < 3 {
            return;
        }
        let points: Vec<Pos2> = points.iter().map(|&p| self.at(p)).collect();
        self.painter().add(egui::Shape::convex_polygon(points, color32(color), Stroke::NONE));
    }

    fn band(&mut self, points: &[[f32; 3]], color: Color) {
        // A strip of triangles: epaint fills only convex polygons.
        let color = color32(color);
        let mut mesh = egui::Mesh::default();
        for &[x, y0, y1] in points {
            let next = mesh.vertices.len() as u32;
            mesh.colored_vertex(self.at([x, y0]), color);
            mesh.colored_vertex(self.at([x, y1]), color);
            if next > 0 {
                mesh.add_triangle(next - 2, next - 1, next);
                mesh.add_triangle(next - 1, next, next + 1);
            }
        }
        self.painter().add(egui::Shape::mesh(mesh));
    }

    fn text(&mut self, anchor: [f32; 2], align: [Align; 2], text: &str, size: f32, color: Color) {
        let to = |a: Align| match a {
            Align::Min => egui::Align::Min,
            Align::Center => egui::Align::Center,
            Align::Max => egui::Align::Max,
        };
        let align = Align2([to(align[0]), to(align[1])]);
        let font = FontId::new(size, FontFamily::Monospace);
        self.painter().text(self.at(anchor), align, text, font, color32(color));
    }

    fn text_width(&self, text: &str, size: f32) -> f32 {
        let font = FontId::new(size, FontFamily::Monospace);
        self.painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE).size().x
    }

    fn clip(&mut self, min: [f32; 2], max: [f32; 2]) {
        self.clip = Some(Rect::from_min_max(self.at(min), self.at(max)));
    }

    fn unclip(&mut self) {
        self.clip = None;
    }
}
