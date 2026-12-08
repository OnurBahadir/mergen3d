//! Plots drawn one way on screen and into SVG, PDF and PNG files (Phase
//! 6a). A [`Plot`] holds marks in data units; [`draw`] lays it out on any
//! [`Canvas`] and returns the [`Frame`] that maps data to the canvas, so
//! the screen can turn the pointer back into data.

pub mod axis;
pub mod pdf;
pub mod png;
pub mod screen;
pub mod svg;

use std::path::Path;

use anyhow::{Context as _, Result, bail};

/// sRGB with straight alpha.
pub type Color = [u8; 4];

/// Where a text's anchor point is on its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Min,
    Center,
    Max,
}

/// Drawing primitives in points, y down, from the canvas's top left.
pub trait Canvas {
    fn line(&mut self, points: &[[f32; 2]], width: f32, color: Color);
    fn fill_rect(&mut self, min: [f32; 2], max: [f32; 2], color: Color);
    fn disc(&mut self, center: [f32; 2], radius: f32, color: Color);
    /// `anchor` sits at `align` of the text's box (x, y).
    fn text(&mut self, anchor: [f32; 2], align: [Align; 2], text: &str, size: f32, color: Color);
    /// Width of `text` at `size` points.
    fn text_width(&self, text: &str, size: f32) -> f32;
    /// Later drawing is cut to this rectangle until [`Canvas::unclip`].
    fn clip(&mut self, min: [f32; 2], max: [f32; 2]);
    fn unclip(&mut self);
}

/// Monospace advance: Hack and Courier are 0.6 em wide.
pub fn mono_width(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * 0.6 * size
}

/// What a plot shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// A polyline.
    Line { points: Vec<[f64; 2]>, width: f32 },
    /// Vertical segments `[x, y_from, y_to]`.
    Sticks { sticks: Vec<[f64; 3]>, width: f32 },
    /// Discs of a radius in points.
    Discs { discs: Vec<([f64; 2], f32)> },
    /// Text centered a few points above data positions; one that would
    /// overlap an earlier label is left out, so put the important first.
    Labels { labels: Vec<([f64; 2], String)>, above: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub mark: Mark,
    pub color: Color,
    /// Legend entry; empty for none.
    pub name: String,
}

/// Colors and sizes of everything that is not data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub background: Option<Color>,
    pub frame: Color,
    pub tick: Color,
    pub text: Color,
    /// Points.
    pub tick_size: f32,
    pub label_size: f32,
}

impl Style {
    /// White paper, black ink: files.
    pub const PAPER: Style = Style {
        background: Some([255, 255, 255, 255]),
        frame: [40, 40, 40, 255],
        tick: [40, 40, 40, 255],
        text: [20, 20, 20, 255],
        tick_size: 9.0,
        label_size: 10.0,
    };
}

/// A plot in data units.
#[derive(Clone, Debug, PartialEq)]
pub struct Plot {
    pub x_label: String,
    pub y_label: String,
    /// Shown ranges.
    pub x: [f64; 2],
    pub y: [f64; 2],
    /// One data unit is as long on x as on y (diffraction spots).
    pub equal_aspect: bool,
    /// Tick labels on the y axis.
    pub y_ticks: bool,
    pub layers: Vec<Layer>,
}

/// Where a drawn plot's data area is, and its ranges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Data area in canvas points.
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub x: [f64; 2],
    pub y: [f64; 2],
}

impl Frame {
    pub fn to_canvas(self, [x, y]: [f64; 2]) -> [f32; 2] {
        let u = (x - self.x[0]) / (self.x[1] - self.x[0]);
        let v = (y - self.y[0]) / (self.y[1] - self.y[0]);
        [
            self.min[0] + (u as f32) * (self.max[0] - self.min[0]),
            self.max[1] - (v as f32) * (self.max[1] - self.min[1]),
        ]
    }

    pub fn to_data(self, [px, py]: [f32; 2]) -> [f64; 2] {
        let u = f64::from((px - self.min[0]) / (self.max[0] - self.min[0]));
        let v = f64::from((self.max[1] - py) / (self.max[1] - self.min[1]));
        [self.x[0] + u * (self.x[1] - self.x[0]), self.y[0] + v * (self.y[1] - self.y[0])]
    }

    /// Data units per point along x.
    pub fn x_per_point(&self) -> f64 {
        (self.x[1] - self.x[0]) / f64::from(self.max[0] - self.min[0]).max(1.0)
    }
}

/// Lays the plot out on `size` points and draws it.
pub fn draw(plot: &Plot, style: &Style, canvas: &mut dyn Canvas, size: [f32; 2]) -> Frame {
    if let Some(background) = style.background {
        canvas.fill_rect([0.0, 0.0], size, background);
    }
    let frame = layout(plot, style, canvas, size);
    let [min, max] = [frame.min, frame.max];

    canvas.clip(min, max);
    let mut taken: Vec<[f32; 4]> = Vec::new();
    for layer in &plot.layers {
        draw_mark(&layer.mark, layer.color, &frame, style, canvas, &mut taken);
    }
    canvas.unclip();

    // Frame and ticks over the data.
    let rect =
        [[min[0], min[1]], [max[0], min[1]], [max[0], max[1]], [min[0], max[1]], [min[0], min[1]]];
    canvas.line(&rect, 1.0, style.frame);
    let ts = style.tick_size;
    let x_ticks = axis::ticks(frame.x, f64::from(max[0] - min[0]) / 70.0);
    for (value, text) in &x_ticks {
        let x = frame.to_canvas([*value, frame.y[0]])[0];
        canvas.line(&[[x, max[1]], [x, max[1] + 4.0]], 1.0, style.tick);
        canvas.text([x, max[1] + 6.0], [Align::Center, Align::Min], text, ts, style.text);
    }
    if plot.y_ticks {
        for (value, text) in axis::ticks(frame.y, f64::from(max[1] - min[1]) / 40.0) {
            let y = frame.to_canvas([frame.x[0], value])[1];
            canvas.line(&[[min[0] - 4.0, y], [min[0], y]], 1.0, style.tick);
            canvas.text([min[0] - 6.0, y], [Align::Max, Align::Center], &text, ts, style.text);
        }
    }
    let ls = style.label_size;
    canvas.text(
        [0.5 * (min[0] + max[0]), max[1] + 8.0 + 1.3 * ts],
        [Align::Center, Align::Min],
        &plot.x_label,
        ls,
        style.text,
    );
    canvas.text([min[0], min[1] - 6.0], [Align::Min, Align::Max], &plot.y_label, ls, style.text);
    legend(plot, style, canvas, &frame);
    frame
}

/// The data area: room for tick labels left and below, the y label above.
fn layout(plot: &Plot, style: &Style, canvas: &dyn Canvas, size: [f32; 2]) -> Frame {
    let ts = style.tick_size;
    let mut left = 12.0;
    if plot.y_ticks {
        // The widest label of a first guess at the ticks.
        let guess = axis::ticks(plot.y, f64::from(size[1]) / 60.0);
        let widest = guess.iter().map(|(_, t)| canvas.text_width(t, ts)).fold(0.0, f32::max);
        left += widest + 6.0;
    }
    let top = 10.0 + 1.4 * style.label_size;
    let bottom = 14.0 + 1.3 * ts + 1.4 * style.label_size;
    let right = 14.0;
    let mut min = [left, top];
    let mut max = [(size[0] - right).max(left + 10.0), (size[1] - bottom).max(top + 10.0)];
    let (mut x, mut y) = (plot.x, plot.y);
    if plot.equal_aspect {
        // Widen the range that is shorter per point.
        let (w, h) = (f64::from(max[0] - min[0]), f64::from(max[1] - min[1]));
        let (sx, sy) = ((x[1] - x[0]) / w, (y[1] - y[0]) / h);
        if sx > sy {
            let half = 0.5 * sx * h;
            let c = 0.5 * (y[0] + y[1]);
            y = [c - half, c + half];
        } else {
            let half = 0.5 * sy * w;
            let c = 0.5 * (x[0] + x[1]);
            x = [c - half, c + half];
        }
    }
    // Also when NaN: an empty range gets a unit around its start.
    if x[1].partial_cmp(&x[0]) != Some(std::cmp::Ordering::Greater) {
        x = [x[0] - 0.5, x[0] + 0.5];
    }
    if y[1].partial_cmp(&y[0]) != Some(std::cmp::Ordering::Greater) {
        y = [y[0] - 0.5, y[0] + 0.5];
    }
    min = [min[0].round(), min[1].round()];
    max = [max[0].round(), max[1].round()];
    Frame { min, max, x, y }
}

fn draw_mark(
    mark: &Mark,
    color: Color,
    frame: &Frame,
    style: &Style,
    canvas: &mut dyn Canvas,
    taken: &mut Vec<[f32; 4]>,
) {
    match mark {
        Mark::Line { points, width } => {
            let points = thin_line(points, frame);
            canvas.line(&points, *width, color);
        }
        Mark::Sticks { sticks, width } => {
            for &[x, a, b] in sticks {
                if x < frame.x[0] || x > frame.x[1] {
                    continue;
                }
                let p = frame.to_canvas([x, a]);
                let q = frame.to_canvas([x, b]);
                canvas.line(&[p, q], *width, color);
            }
        }
        Mark::Discs { discs } => {
            for &(p, radius) in discs {
                let c = frame.to_canvas(p);
                let inside = c[0] >= frame.min[0] - radius
                    && c[0] <= frame.max[0] + radius
                    && c[1] >= frame.min[1] - radius
                    && c[1] <= frame.max[1] + radius;
                if inside {
                    canvas.disc(c, radius, color);
                }
            }
        }
        Mark::Labels { labels, above } => {
            let size = style.tick_size;
            // Half an em of space around each label keeps neighbors apart.
            let pad = 0.5 * size;
            for (p, text) in labels {
                let c = frame.to_canvas(*p);
                if c[0] < frame.min[0] || c[0] > frame.max[0] {
                    continue;
                }
                let w = canvas.text_width(text, size);
                let h = 1.2 * size;
                let bottom = c[1] - above;
                // Near a side the label moves inward rather than out.
                let lo = frame.min[0] + 0.5 * w + 2.0;
                let x = c[0].clamp(lo, (frame.max[0] - 0.5 * w - 2.0).max(lo));
                let rect = [x - 0.5 * w - pad, bottom - h, x + 0.5 * w + pad, bottom];
                let outside = rect[1] < frame.min[1] || rect[3] > frame.max[1];
                let overlaps = taken
                    .iter()
                    .any(|t| rect[0] < t[2] && t[0] < rect[2] && rect[1] < t[3] && t[1] < rect[3]);
                if outside || overlaps {
                    continue;
                }
                taken.push(rect);
                canvas.text([x, bottom], [Align::Center, Align::Max], text, size, color);
            }
        }
    }
}

/// The polyline inside the x range, at most two points per half point:
/// the first and the extreme of each run keep peaks sharp.
fn thin_line(points: &[[f64; 2]], frame: &Frame) -> Vec<[f32; 2]> {
    let first = points.partition_point(|p| p[0] < frame.x[0]).saturating_sub(1);
    let last = (points.partition_point(|p| p[0] <= frame.x[1]) + 1).min(points.len());
    let points = &points[first..last.max(first)];
    let step = 0.5 * frame.x_per_point();
    if points.len() < 4 * (f64::from(frame.max[0] - frame.min[0]) as usize).max(1) {
        return points.iter().map(|&p| frame.to_canvas(p)).collect();
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let start = points[i][0];
        let mut j = i;
        let (mut lo, mut hi) = (i, i);
        while j < points.len() && points[j][0] - start < step {
            if points[j][1] < points[lo][1] {
                lo = j;
            }
            if points[j][1] > points[hi][1] {
                hi = j;
            }
            j += 1;
        }
        let (a, b) = if lo < hi { (lo, hi) } else { (hi, lo) };
        out.push(frame.to_canvas(points[a]));
        if b != a {
            out.push(frame.to_canvas(points[b]));
        }
        i = j;
    }
    out
}

fn legend(plot: &Plot, style: &Style, canvas: &mut dyn Canvas, frame: &Frame) {
    let entries: Vec<&Layer> = plot.layers.iter().filter(|l| !l.name.is_empty()).collect();
    if entries.is_empty() {
        return;
    }
    let size = style.tick_size;
    let row = 1.5 * size;
    let widest = entries.iter().map(|l| canvas.text_width(&l.name, size)).fold(0.0, f32::max);
    let x = frame.max[0] - widest - 28.0;
    let mut y = frame.min[1] + 8.0 + 0.5 * row;
    for layer in entries {
        canvas.line(&[[x, y], [x + 16.0, y]], 2.0, layer.color);
        canvas.text([x + 22.0, y], [Align::Min, Align::Center], &layer.name, size, style.text);
        y += row;
    }
}

/// File formats a plot can be written to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlotFormat {
    Svg,
    Pdf,
    Png,
}

impl PlotFormat {
    pub fn from_path(path: &Path) -> Option<PlotFormat> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "svg" => Some(PlotFormat::Svg),
            "pdf" => Some(PlotFormat::Pdf),
            "png" => Some(PlotFormat::Png),
            _ => None,
        }
    }
}

/// Points of a written plot, and PNG pixels per point.
pub const FILE_SIZE: [f32; 2] = [640.0, 400.0];
pub const PNG_SCALE: f32 = 3.0;

/// The plot as the bytes of an SVG, PDF or PNG file.
pub fn file_bytes(plot: &Plot, format: PlotFormat, size: [f32; 2]) -> Result<Vec<u8>> {
    let style = Style::PAPER;
    Ok(match format {
        PlotFormat::Svg => {
            let mut canvas = svg::SvgCanvas::new(size);
            draw(plot, &style, &mut canvas, size);
            canvas.finish().into_bytes()
        }
        PlotFormat::Pdf => {
            let mut canvas = pdf::PdfCanvas::new(size);
            draw(plot, &style, &mut canvas, size);
            canvas.finish()
        }
        PlotFormat::Png => {
            let mut canvas = png::PngCanvas::new(size, PNG_SCALE)?;
            draw(plot, &style, &mut canvas, size);
            canvas.finish()?
        }
    })
}

/// Writes the plot to `path`, its format from the extension.
pub fn write(plot: &Plot, path: &Path) -> Result<()> {
    let Some(format) = PlotFormat::from_path(path) else {
        bail!("{}: plots are written as .svg, .pdf or .png", path.display());
    };
    let bytes = file_bytes(plot, format, FILE_SIZE)?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}
