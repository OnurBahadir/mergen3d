//! SVG canvas: a vector image any browser or vector editor opens.

use std::fmt::Write as _;

use anyhow::Result;

use super::paint::{Affine, PathOp, Ramp, SceneCanvas, Shape, Stroke, base64, invert, png_bytes};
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
    /// Gradients, by number.
    defs: String,
    ramps: usize,
    /// Page points per canvas unit.
    scale: f32,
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
        Self::with_scale(size, 1.0)
    }

    /// A canvas of `size` units on a page `scale` points per unit.
    pub fn with_scale(size: [f32; 2], scale: f32) -> Self {
        Self {
            body: String::new(),
            size,
            clips: 0,
            clipped: false,
            defs: String::new(),
            ramps: 0,
            scale,
        }
    }

    pub fn finish(mut self) -> String {
        self.unclip();
        let [w, h] = self.size;
        let [pw, ph] = [w * self.scale, h * self.scale];
        let defs = if self.defs.is_empty() {
            String::new()
        } else {
            format!("<defs>\n{}</defs>\n", self.defs)
        };
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{pw}pt\" height=\"{ph}pt\" \
             viewBox=\"0 0 {w} {h}\" font-family=\"Hack, 'DejaVu Sans Mono', Menlo, Consolas, monospace\">\n\
             <!-- MERGEN3D -->\n{defs}{}</svg>\n",
            self.body
        )
    }

    /// The element of a shape, without its closing `/>`.
    fn element(shape: &Shape) -> String {
        match shape {
            Shape::Circle { center: [x, y], radius } => {
                format!("<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{radius:.2}\"")
            }
            Shape::Ellipse { center: [x, y], axes: [rx, ry], angle } => format!(
                "<ellipse cx=\"{x:.2}\" cy=\"{y:.2}\" rx=\"{rx:.2}\" ry=\"{ry:.2}\" \
                 transform=\"rotate({:.2} {x:.2} {y:.2})\"",
                angle.to_degrees()
            ),
            Shape::Poly { points, closed } => {
                let mut list = String::with_capacity(points.len() * 14);
                for [x, y] in points {
                    let _ = write!(list, "{x:.2},{y:.2} ");
                }
                let tag = if *closed { "polygon" } else { "polyline" };
                format!("<{tag} points=\"{}\"", list.trim_end())
            }
            Shape::Path(ops) => format!("<path d=\"{}\"", path_data(ops)),
        }
    }
}

/// SVG path data of moves, lines and cubics.
fn path_data(ops: &[PathOp]) -> String {
    let mut d = String::with_capacity(ops.len() * 16);
    for op in ops {
        let _ = match op {
            PathOp::Move([x, y]) => write!(d, "M{x:.2} {y:.2}"),
            PathOp::Line([x, y]) => write!(d, "L{x:.2} {y:.2}"),
            PathOp::Cubic([ax, ay], [bx, by], [x, y]) => {
                write!(d, "C{ax:.2} {ay:.2} {bx:.2} {by:.2} {x:.2} {y:.2}")
            }
            PathOp::Close => write!(d, "Z"),
        };
    }
    d
}

fn stroke_attributes(stroke: Option<&Stroke>) -> String {
    let Some(s) = stroke else { return String::new() };
    let mut out = format!(
        " stroke=\"{}\"{} stroke-width=\"{:.2}\" stroke-linejoin=\"round\"",
        rgb(s.color),
        opacity(s.color, "stroke"),
        s.width
    );
    out.push_str(if s.round { " stroke-linecap=\"round\"" } else { "" });
    if let Some([dash, gap, offset]) = s.dash {
        let _ = write!(
            out,
            " stroke-dasharray=\"{dash:.2} {gap:.2}\" stroke-dashoffset=\"{offset:.2}\""
        );
    }
    out
}

/// Whether two maps are the same within a thousandth of a unit.
fn same_map(a: Affine, b: Affine) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-3 * (1.0 + y.abs()))
}

fn stop_list(ramp: &Ramp) -> String {
    let mut out = String::new();
    for &(offset, [r, g, b]) in &ramp.stops {
        let _ =
            writeln!(out, "<stop offset=\"{offset:.4}\" stop-color=\"#{r:02x}{g:02x}{b:02x}\"/>");
    }
    out
}

impl SceneCanvas for SvgCanvas {
    fn add_ramp(&mut self, ramp: &Ramp) -> usize {
        let id = self.ramps;
        self.ramps += 1;
        let stops = stop_list(ramp);
        let _ = match ramp.radial {
            Some([fx, fy]) => write!(
                self.defs,
                "<radialGradient id=\"g{id}\" gradientUnits=\"userSpaceOnUse\" cx=\"0\" cy=\"0\" r=\"1\" \
                 fx=\"{fx:.4}\" fy=\"{fy:.4}\">\n{stops}</radialGradient>\n"
            ),
            None => write!(
                self.defs,
                "<linearGradient id=\"g{id}\" gradientUnits=\"userSpaceOnUse\" x1=\"0\" y1=\"-1\" x2=\"0\" y2=\"1\">\n\
                 {stops}</linearGradient>\n"
            ),
        };
        id
    }

    fn fill(&mut self, shape: &Shape, color: Color, stroke: Option<&Stroke>) {
        let fill = format!(" fill=\"{}\"{}", rgb(color), opacity(color, "fill"));
        let _ =
            writeln!(self.body, "{}{fill}{}/>", Self::element(shape), stroke_attributes(stroke));
    }

    fn fill_ramp(&mut self, shape: &Shape, ramp: usize, frame: Affine, stroke: Option<&Stroke>) {
        // The shape is written in the ramp's space and mapped back by a
        // transform, so gradients are shared; a circle or an ellipse filled
        // in its own frame is the unit circle.
        let Some(inverse) = invert(frame) else { return };
        let local = match shape.unit_frame() {
            Some(own) if same_map(own, frame) => "<circle r=\"1\"".to_owned(),
            _ => Self::element(&shape.mapped(inverse)),
        };
        let [a, b, c, d, e, f] = frame;
        let _ = writeln!(
            self.body,
            "{local} transform=\"matrix({a:.4} {b:.4} {c:.4} {d:.4} {e:.2} {f:.2})\" fill=\"url(#g{ramp})\"/>"
        );
        if let Some(stroke) = stroke {
            self.stroke(shape, stroke);
        }
    }

    fn stroke(&mut self, shape: &Shape, stroke: &Stroke) {
        let _ = writeln!(
            self.body,
            "{} fill=\"none\"{}/>",
            Self::element(shape),
            stroke_attributes(Some(stroke))
        );
    }

    fn image(&mut self, min: [f32; 2], max: [f32; 2], size: [u32; 2], rgba: &[u8]) -> Result<()> {
        let png = png_bytes(size, rgba)?;
        let _ = writeln!(
            self.body,
            "<image x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" \
             preserveAspectRatio=\"none\" href=\"data:image/png;base64,{}\"/>",
            min[0],
            min[1],
            max[0] - min[0],
            max[1] - min[1],
            base64(&png)
        );
        Ok(())
    }

    fn halo_text(
        &mut self,
        [x, y]: [f32; 2],
        text: &str,
        size: f32,
        color: Color,
        halo: f32,
        halo_color: Color,
    ) {
        if text.is_empty() {
            return;
        }
        let halo = if halo > 0.0 {
            format!(
                " stroke=\"{}\"{} stroke-width=\"{:.2}\" stroke-linejoin=\"round\" paint-order=\"stroke\"",
                rgb(halo_color),
                opacity(halo_color, "stroke"),
                2.0 * halo
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            self.body,
            "<text x=\"{x:.2}\" y=\"{:.2}\" font-size=\"{size:.2}\" text-anchor=\"middle\" fill=\"{}\"{}{halo}>{}</text>",
            baseline(y, Align::Center, size),
            rgb(color),
            opacity(color, "fill"),
            escape(text)
        );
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
