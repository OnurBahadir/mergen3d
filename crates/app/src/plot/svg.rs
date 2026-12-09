//! SVG canvas: a vector image any browser or vector editor opens.

use std::fmt::Write as _;

use super::{Align, Canvas, Color, mono_width};

/// Baseline below a text box's top, center and bottom, in em: the same
/// in every file canvas.
pub(super) fn baseline(y: f32, align: Align, size: f32) -> f32 {
    match align {
        Align::Min => y + 0.75 * size,
        Align::Center => y + 0.35 * size,
        Align::Max => y - 0.2 * size,
    }
}

#[derive(Debug)]
pub struct SvgCanvas {
    body: String,
    size: [f32; 2],
    clips: usize,
    clipped: bool,
}

fn rgb([r, g, b, _]: Color) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn opacity(color: Color, what: &str) -> String {
    if color[3] == 255 {
        String::new()
    } else {
        format!(" {what}-opacity=\"{:.3}\"", f32::from(color[3]) / 255.0)
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

impl SvgCanvas {
    pub fn new(size: [f32; 2]) -> Self {
        Self { body: String::new(), size, clips: 0, clipped: false }
    }

    pub fn finish(mut self) -> String {
        self.unclip();
        let [w, h] = self.size;
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}pt\" height=\"{h}pt\" \
             viewBox=\"0 0 {w} {h}\" font-family=\"Hack, 'DejaVu Sans Mono', Menlo, Consolas, monospace\">\n\
             <!-- MERGEN3D -->\n{}</svg>\n",
            self.body
        )
    }
}

impl Canvas for SvgCanvas {
    fn line(&mut self, points: &[[f32; 2]], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let mut list = String::with_capacity(points.len() * 14);
        for [x, y] in points {
            let _ = write!(list, "{x:.2},{y:.2} ");
        }
        let _ = writeln!(
            self.body,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\"{} stroke-width=\"{width}\" \
             stroke-linejoin=\"round\" stroke-linecap=\"butt\"/>",
            list.trim_end(),
            rgb(color),
            opacity(color, "stroke")
        );
    }

    fn fill_rect(&mut self, min: [f32; 2], max: [f32; 2], color: Color) {
        let _ = writeln!(
            self.body,
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\"{}/>",
            min[0],
            min[1],
            max[0] - min[0],
            max[1] - min[1],
            rgb(color),
            opacity(color, "fill")
        );
    }

    fn disc(&mut self, [x, y]: [f32; 2], radius: f32, color: Color) {
        let _ = writeln!(
            self.body,
            "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{radius:.2}\" fill=\"{}\"{}/>",
            rgb(color),
            opacity(color, "fill")
        );
    }

    fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        if points.len() < 3 {
            return;
        }
        let mut list = String::with_capacity(points.len() * 14);
        for [x, y] in points {
            let _ = write!(list, "{x:.2},{y:.2} ");
        }
        let _ = writeln!(
            self.body,
            "<polygon points=\"{}\" fill=\"{}\"{}/>",
            list.trim_end(),
            rgb(color),
            opacity(color, "fill")
        );
    }

    fn text(&mut self, [x, y]: [f32; 2], align: [Align; 2], text: &str, size: f32, color: Color) {
        if text.is_empty() {
            return;
        }
        let anchor = match align[0] {
            Align::Min => "start",
            Align::Center => "middle",
            Align::Max => "end",
        };
        let _ = writeln!(
            self.body,
            "<text x=\"{x:.2}\" y=\"{:.2}\" font-size=\"{size}\" text-anchor=\"{anchor}\" fill=\"{}\"{}>{}</text>",
            baseline(y, align[1], size),
            rgb(color),
            opacity(color, "fill"),
            escape(text)
        );
    }

    fn text_width(&self, text: &str, size: f32) -> f32 {
        mono_width(text, size)
    }

    fn clip(&mut self, min: [f32; 2], max: [f32; 2]) {
        self.unclip();
        self.clips += 1;
        let id = self.clips;
        let _ = writeln!(
            self.body,
            "<clipPath id=\"clip{id}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>\n\
             <g clip-path=\"url(#clip{id})\">",
            min[0],
            min[1],
            max[0] - min[0],
            max[1] - min[1]
        );
        self.clipped = true;
    }

    fn unclip(&mut self) {
        if self.clipped {
            self.body.push_str("</g>\n");
            self.clipped = false;
        }
    }
}
