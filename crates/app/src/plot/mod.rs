//! Plots drawn one way on screen and into SVG, PDF and PNG files (Phase
//! 6a). A [`Plot`] holds marks in data units; [`draw`] lays it out on any
//! [`Canvas`] and returns the [`Frame`] that maps data to the canvas, so
//! the screen can turn the pointer back into data.

pub mod axis;
pub mod paint;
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
    /// Fills a simple polygon (convex ones on screen).
    fn polygon(&mut self, points: &[[f32; 2]], color: Color);
    /// Fills between two curves over the same x: `[x, y, y]`.
    fn band(&mut self, points: &[[f32; 3]], color: Color) {
        let upper = points.iter().map(|p| [p[0], p[1]]);
        let lower = points.iter().rev().map(|p| [p[0], p[2]]);
        self.polygon(&upper.chain(lower).collect::<Vec<_>>(), color);
    }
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
    /// The area between two curves: `[x, y_from, y_to]`.
    Band { points: Vec<[f64; 3]> },
    /// Vertical segments `[x, y_from, y_to]`.
    Sticks { sticks: Vec<[f64; 3]>, width: f32 },
    /// Discs of a radius in points.
    Discs { discs: Vec<([f64; 2], f32)> },
    /// Text centered a few points above data positions; one that would
    /// overlap an earlier label is left out, so put the important first.
    Labels { labels: Vec<([f64; 2], String)>, above: f32 },
    /// A filled convex polygon, outlined with a width and color if given.
    /// Without points it is only a legend entry, a filled square.
    Polygon { points: Vec<[f64; 2]>, outline: Option<(f32, Color)> },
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
    /// Behind the legend, and its outline.
    pub legend_fill: Color,
    pub legend_edge: Color,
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
        legend_fill: [255, 255, 255, 255],
        legend_edge: [200, 200, 200, 255],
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
    /// The x axis counts (steps, frames): ticks at whole numbers only.
    pub whole_x: bool,
    /// Tick labels on the y axis.
    pub y_ticks: bool,
    /// Frame, ticks and axis titles; without them the data fill the canvas
    /// (drawings such as crystal shapes).
    pub axes: bool,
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
    draw_at(plot, style, canvas, frame, true);
    frame
}

/// Draws plots that share their x range one above the other on `size`
/// points, with the x axis's labels under the last. At least `left` points
/// are kept for the numbers of the y axes.
pub fn draw_stack(
    plots: &[Plot],
    style: &Style,
    canvas: &mut dyn Canvas,
    size: [f32; 2],
    left: f32,
) -> Vec<Frame> {
    if let Some(background) = style.background {
        canvas.fill_rect([0.0, 0.0], size, background);
    }
    let Some(last) = plots.len().checked_sub(1) else { return Vec::new() };
    // Each on its own first, for the widest tick labels.
    let alone: Vec<Frame> = plots.iter().map(|p| layout(p, style, canvas, size)).collect();
    let left = alone.iter().map(|f| f.min[0]).fold(left, f32::max);
    let (top, bottom) = (alone[0].min[1], size[1] - alone[0].max[1]);
    let height = ((size[1] - bottom) / plots.len() as f32 - top).max(10.0);
    plots
        .iter()
        .zip(alone)
        .enumerate()
        .map(|(i, (plot, alone))| {
            let y = (i as f32 * (top + height) + top).round();
            let min = [left, y];
            let max = [alone.max[0].max(left + 10.0), (y + height).round()];
            let frame = Frame { min, max, ..alone };
            draw_at(plot, style, canvas, frame, i == last);
            frame
        })
        .collect()
}

/// Draws the plot with its data area at `frame`; `x_labels` also writes the
/// numbers and the title of the x axis.
fn draw_at(plot: &Plot, style: &Style, canvas: &mut dyn Canvas, frame: Frame, x_labels: bool) {
    let [min, max] = [frame.min, frame.max];

    canvas.clip(min, max);
    let mut taken: Vec<[f32; 4]> = Vec::new();
    for layer in &plot.layers {
        draw_mark(&layer.mark, layer.color, &frame, style, canvas, &mut taken);
    }
    canvas.unclip();
    if !plot.axes {
        legend(plot, style, canvas, &frame);
        return;
    }

    // Frame and ticks over the data.
    let rect =
        [[min[0], min[1]], [max[0], min[1]], [max[0], max[1]], [min[0], max[1]], [min[0], min[1]]];
    canvas.line(&rect, 1.0, style.frame);
    let ts = style.tick_size;
    let mut x_count = f64::from(max[0] - min[0]) / 70.0;
    if plot.whole_x {
        x_count = x_count.min(frame.x[1] - frame.x[0]);
    }
    let x_ticks = axis::ticks(frame.x, x_count);
    for (value, text) in &x_ticks {
        let x = frame.to_canvas([*value, frame.y[0]])[0];
        canvas.line(&[[x, max[1]], [x, max[1] + 4.0]], 1.0, style.tick);
        if x_labels {
            canvas.text([x, max[1] + 6.0], [Align::Center, Align::Min], text, ts, style.text);
        }
    }
    if plot.y_ticks {
        for (value, text) in axis::ticks(frame.y, (f64::from(max[1] - min[1]) / 40.0).max(2.0)) {
            let y = frame.to_canvas([frame.x[0], value])[1];
            canvas.line(&[[min[0] - 4.0, y], [min[0], y]], 1.0, style.tick);
            canvas.text([min[0] - 6.0, y], [Align::Max, Align::Center], &text, ts, style.text);
        }
    }
    let ls = style.label_size;
    if x_labels {
        canvas.text(
            [0.5 * (min[0] + max[0]), max[1] + 8.0 + 1.3 * ts],
            [Align::Center, Align::Min],
            &plot.x_label,
            ls,
            style.text,
        );
    }
    canvas.text([min[0], min[1] - 6.0], [Align::Min, Align::Max], &plot.y_label, ls, style.text);
    legend(plot, style, canvas, &frame);
}

/// The data area: room for tick labels left and below, the y label above.
fn layout(plot: &Plot, style: &Style, canvas: &dyn Canvas, size: [f32; 2]) -> Frame {
    let ts = style.tick_size;
    let mut left = 12.0;
    if plot.axes && plot.y_ticks {
        // The widest label of a first guess at the ticks.
        let guess = axis::ticks(plot.y, f64::from(size[1]) / 60.0);
        let widest = guess.iter().map(|(_, t)| canvas.text_width(t, ts)).fold(0.0, f32::max);
        left += widest + 6.0;
    }
    let (top, bottom, right) = if plot.axes {
        (10.0 + 1.4 * style.label_size, 14.0 + 1.3 * ts + 1.4 * style.label_size, 14.0)
    } else {
        (12.0, 12.0, 12.0)
    };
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
        Mark::Band { points } => canvas.band(&thin_band(points, frame), color),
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
        Mark::Polygon { points, outline } => {
            if points.len() < 3 {
                return;
            }
            let corners: Vec<[f32; 2]> = points.iter().map(|&p| frame.to_canvas(p)).collect();
            canvas.polygon(&corners, color);
            if let Some((width, stroke)) = outline {
                let mut ring = corners;
                ring.push(ring[0]);
                canvas.line(&ring, *width, *stroke);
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

/// The band inside the x range, one piece per half point: the lowest and
/// the highest of each run keep its reach.
fn thin_band(points: &[[f64; 3]], frame: &Frame) -> Vec<[f32; 3]> {
    let first = points.partition_point(|p| p[0] < frame.x[0]).saturating_sub(1);
    let last = (points.partition_point(|p| p[0] <= frame.x[1]) + 1).min(points.len());
    let step = 0.5 * frame.x_per_point();
    let mut out: Vec<[f32; 3]> = Vec::new();
    let mut start = f64::NEG_INFINITY;
    for &[x, a, b] in &points[first..last.max(first)] {
        let low = frame.to_canvas([x, a.min(b)]);
        let high = frame.to_canvas([x, a.max(b)])[1];
        match out.last_mut() {
            Some(piece) if x - start < step => {
                piece[1] = piece[1].max(low[1]);
                piece[2] = piece[2].min(high);
            }
            _ => {
                start = x;
                out.push([low[0], low[1], high]);
            }
        }
    }
    out
}

/// Space between the legend and the data area's edges, and inside its box.
const LEGEND_MARGIN: f32 = 6.0;
const LEGEND_PAD: f32 = 6.0;
/// Between legend columns.
const LEGEND_GAP: f32 = 12.0;

/// The legend in a box at the top right, or the top left when fewer
/// data run under it there; entries that do not fit in one column of the
/// data area's height continue in more.
fn legend(plot: &Plot, style: &Style, canvas: &mut dyn Canvas, frame: &Frame) {
    let entries: Vec<&Layer> = plot.layers.iter().filter(|l| !l.name.is_empty()).collect();
    if entries.is_empty() {
        return;
    }
    let size = style.tick_size;
    let row = 1.5 * size;
    let widest = entries.iter().map(|l| canvas.text_width(&l.name, size)).fold(0.0, f32::max);
    // Key 16, a gap of 6, the text.
    let column = widest + 22.0;
    let room = frame.max[1] - frame.min[1] - 2.0 * (LEGEND_MARGIN + LEGEND_PAD);
    let rows = ((room / row).floor().max(1.0) as usize).min(entries.len());
    let columns = entries.len().div_ceil(rows);
    let rows = entries.len().div_ceil(columns);
    let w = columns as f32 * column + (columns - 1) as f32 * LEGEND_GAP + 2.0 * LEGEND_PAD;
    let h = rows as f32 * row + 2.0 * LEGEND_PAD;
    let top = frame.min[1] + LEGEND_MARGIN;
    let right = [frame.max[0] - LEGEND_MARGIN - w, top];
    let left = [frame.min[0] + LEGEND_MARGIN, top];
    let under = |min: [f32; 2]| crowding(plot, frame, min, [min[0] + w, min[1] + h]);
    let min = if under(left) < under(right) { left } else { right };
    let max = [min[0] + w, min[1] + h];

    canvas.fill_rect(min, max, style.legend_fill);
    let ring = [[min[0], min[1]], [max[0], min[1]], [max[0], max[1]], [min[0], max[1]], min];
    canvas.line(&ring, 1.0, style.legend_edge);
    for (i, layer) in entries.iter().enumerate() {
        let x = min[0] + LEGEND_PAD + (i / rows) as f32 * (column + LEGEND_GAP);
        let y = min[1] + LEGEND_PAD + ((i % rows) as f32 + 0.5) * row;
        if matches!(layer.mark, Mark::Polygon { .. }) {
            canvas.fill_rect([x + 3.0, y - 5.0], [x + 13.0, y + 5.0], layer.color);
        } else {
            canvas.line(&[[x, y], [x + 16.0, y]], 2.0, layer.color);
        }
        canvas.text([x + 22.0, y], [Align::Min, Align::Center], &layer.name, size, style.text);
    }
}

/// How many pieces of data (line segments, sticks, discs, labels,
/// polygon edges) the rectangle `min`..`max` in canvas points covers.
fn crowding(plot: &Plot, frame: &Frame, min: [f32; 2], max: [f32; 2]) -> usize {
    let inside = |p: [f32; 2], r: f32| {
        p[0] >= min[0] - r && p[0] <= max[0] + r && p[1] >= min[1] - r && p[1] <= max[1] + r
    };
    let mut count = 0;
    for layer in &plot.layers {
        match &layer.mark {
            Mark::Line { points, .. } => {
                let points = thin_line(points, frame);
                count += points.windows(2).filter(|s| crosses(s[0], s[1], min, max)).count();
            }
            // Goes with a line through it.
            Mark::Band { .. } => {}
            Mark::Sticks { sticks, .. } => {
                count += sticks
                    .iter()
                    .filter(|&&[x, a, b]| {
                        crosses(frame.to_canvas([x, a]), frame.to_canvas([x, b]), min, max)
                    })
                    .count();
            }
            Mark::Discs { discs } => {
                count += discs.iter().filter(|&&(p, r)| inside(frame.to_canvas(p), r)).count();
            }
            Mark::Labels { labels, .. } => {
                count += labels.iter().filter(|(p, _)| inside(frame.to_canvas(*p), 0.0)).count();
            }
            Mark::Polygon { points, .. } => {
                let corners: Vec<[f32; 2]> = points.iter().map(|&p| frame.to_canvas(p)).collect();
                count += (0..corners.len())
                    .filter(|&i| crosses(corners[i], corners[(i + 1) % corners.len()], min, max))
                    .count();
            }
        }
    }
    count
}

/// Whether the segment `a`..`b` meets the rectangle `min`..`max`
/// (Liang–Barsky clipping).
fn crosses(a: [f32; 2], b: [f32; 2], min: [f32; 2], max: [f32; 2]) -> bool {
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for k in 0..2 {
        let d = b[k] - a[k];
        for (p, q) in [(-d, a[k] - min[k]), (d, max[k] - a[k])] {
            if p == 0.0 {
                if q < 0.0 {
                    return false;
                }
            } else {
                let t = q / p;
                if p < 0.0 {
                    t0 = t0.max(t);
                } else {
                    t1 = t1.min(t);
                }
                if t0 > t1 {
                    return false;
                }
            }
        }
    }
    true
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
/// Points of a written drawing such as a crystal shape.
pub const SQUARE_FILE_SIZE: [f32; 2] = [520.0, 480.0];
pub const PNG_SCALE: f32 = 3.0;

/// The plot as the bytes of an SVG, PDF or PNG file.
pub fn file_bytes(plot: &Plot, format: PlotFormat, size: [f32; 2]) -> Result<Vec<u8>> {
    drawing_bytes(format, size, &|canvas| {
        draw(plot, &Style::PAPER, canvas, size);
    })
}

/// What `draw` draws as the bytes of a file.
fn drawing_bytes(
    format: PlotFormat,
    size: [f32; 2],
    draw: &dyn Fn(&mut dyn Canvas),
) -> Result<Vec<u8>> {
    Ok(match format {
        PlotFormat::Svg => {
            let mut canvas = svg::SvgCanvas::new(size);
            draw(&mut canvas);
            canvas.finish().into_bytes()
        }
        PlotFormat::Pdf => {
            let mut canvas = pdf::PdfCanvas::new(size);
            draw(&mut canvas);
            canvas.finish()
        }
        PlotFormat::Png => {
            let mut canvas = png::PngCanvas::new(size, PNG_SCALE)?;
            draw(&mut canvas);
            canvas.finish()?
        }
    })
}

/// Writes the plot to `path`, its format from the extension.
pub fn write(plot: &Plot, path: &Path) -> Result<()> {
    write_sized(plot, path, FILE_SIZE)
}

/// Writes the plot to `path` on `size` points.
pub fn write_sized(plot: &Plot, path: &Path, size: [f32; 2]) -> Result<()> {
    let bytes = file_bytes(plot, format_of(path)?, size)?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

/// Writes plots that share their x range one above the other to `path`.
pub fn write_stack(plots: &[Plot], path: &Path) -> Result<()> {
    let size = [FILE_SIZE[0], 60.0 + 150.0 * plots.len().max(1) as f32];
    let bytes = drawing_bytes(format_of(path)?, size, &|canvas| {
        draw_stack(plots, &Style::PAPER, canvas, size, 0.0);
    })?;
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

fn format_of(path: &Path) -> Result<PlotFormat> {
    let Some(format) = PlotFormat::from_path(path) else {
        bail!("{}: plots are written as .svg, .pdf or .png", path.display());
    };
    Ok(format)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps the texts drawn, with their anchors.
    #[derive(Default)]
    struct Texts(Vec<([f32; 2], String)>);

    impl Canvas for Texts {
        fn line(&mut self, _: &[[f32; 2]], _: f32, _: Color) {}
        fn fill_rect(&mut self, _: [f32; 2], _: [f32; 2], _: Color) {}
        fn disc(&mut self, _: [f32; 2], _: f32, _: Color) {}
        fn polygon(&mut self, _: &[[f32; 2]], _: Color) {}
        fn text(&mut self, anchor: [f32; 2], _: [Align; 2], text: &str, _: f32, _: Color) {
            self.0.push((anchor, text.to_owned()));
        }
        fn text_width(&self, text: &str, size: f32) -> f32 {
            mono_width(text, size)
        }
        fn clip(&mut self, _: [f32; 2], _: [f32; 2]) {}
        fn unclip(&mut self) {}
    }

    fn lines(count: usize, rising: bool) -> Plot {
        let layers = (0..count)
            .map(|i| {
                let lift = i as f64 * 0.01;
                let points = (0..=100)
                    .map(|k| {
                        let x = f64::from(k) / 100.0;
                        [x, if rising { x - lift } else { 1.0 - x - lift }]
                    })
                    .collect();
                Layer {
                    mark: Mark::Line { points, width: 1.0 },
                    color: [0, 0, 0, 255],
                    name: format!("curve {i}"),
                }
            })
            .collect();
        Plot {
            x_label: "x".into(),
            y_label: "y".into(),
            x: [0.0, 1.0],
            y: [0.0, 1.0],
            equal_aspect: false,
            whole_x: false,
            y_ticks: true,
            axes: true,
            layers,
        }
    }

    /// Anchors of the legend's texts, and the data area.
    fn legend_of(plot: &Plot, size: [f32; 2]) -> (Vec<[f32; 2]>, Frame) {
        let mut canvas = Texts::default();
        let frame = draw(plot, &Style::PAPER, &mut canvas, size);
        let anchors = canvas
            .0
            .iter()
            .filter(|(_, text)| text.starts_with("curve"))
            .map(|(anchor, _)| *anchor)
            .collect();
        (anchors, frame)
    }

    #[test]
    fn the_legend_goes_where_fewer_data_run() {
        let size = [400.0, 300.0];
        let middle = |frame: &Frame| 0.5 * (frame.min[0] + frame.max[0]);
        // Falling curves leave the top right free, rising ones the top left.
        let (falling, frame) = legend_of(&lines(3, false), size);
        assert!(falling.iter().all(|a| a[0] > middle(&frame)), "{falling:?}");
        let (rising, frame) = legend_of(&lines(3, true), size);
        assert!(rising.iter().all(|a| a[0] < middle(&frame)), "{rising:?}");
    }

    #[test]
    fn a_long_legend_continues_in_columns_inside_the_data_area() {
        let (anchors, frame) = legend_of(&lines(12, false), [500.0, 140.0]);
        assert_eq!(anchors.len(), 12);
        assert!(anchors.iter().all(|a| a[1] > frame.min[1] && a[1] < frame.max[1]), "{anchors:?}");
        let mut columns: Vec<i32> = anchors.iter().map(|a| a[0].round() as i32).collect();
        columns.dedup();
        assert!(columns.len() > 1, "{anchors:?}");
    }

    #[test]
    fn stacked_plots_share_their_x_axis() {
        let mut plots = vec![lines(1, true), lines(2, false), lines(1, true)];
        // Wide tick labels on one move the others too.
        plots[1].y = [-70_000.5, -70_000.0];
        let mut canvas = Texts::default();
        let size = [400.0, 420.0];
        let frames = draw_stack(&plots, &Style::PAPER, &mut canvas, size, 0.0);
        assert_eq!(frames.len(), 3);
        for pair in frames.windows(2) {
            assert_eq!((pair[0].min[0], pair[0].max[0]), (pair[1].min[0], pair[1].max[0]));
            assert!(pair[0].max[1] < pair[1].min[1]);
        }
        assert!(frames[2].max[1] < size[1] - 20.0 && frames[0].max[1] - frames[0].min[1] > 80.0);
        // One x title, under the last; a y title above each.
        let count = |text: &str| canvas.0.iter().filter(|(_, t)| t == text).count();
        assert_eq!((count("x"), count("y")), (1, 3));
        assert!(draw_stack(&[], &Style::PAPER, &mut canvas, size, 0.0).is_empty());
        let wide = draw_stack(&plots, &Style::PAPER, &mut canvas, size, 120.0);
        assert!(wide.iter().all(|f| f.min[0] == 120.0));
    }

    #[test]
    fn bands_keep_their_reach_when_thinned() {
        let points: Vec<[f64; 3]> = (0..100_000)
            .map(|k| {
                let x = f64::from(k) / 100_000.0;
                [x, if k == 50_000 { -1.0 } else { 0.4 }, if k == 70_000 { 2.0 } else { 0.6 }]
            })
            .collect();
        let frame = Frame { min: [0.0, 0.0], max: [100.0, 100.0], x: [0.0, 1.0], y: [0.0, 1.0] };
        let thin = thin_band(&points, &frame);
        assert!((150..=201).contains(&thin.len()), "{}", thin.len());
        let low = thin.iter().map(|p| p[1]).fold(0.0, f32::max);
        let high = thin.iter().map(|p| p[2]).fold(100.0, f32::min);
        assert!((low - 200.0).abs() < 1e-3 && (high + 100.0).abs() < 1e-3);
    }

    #[test]
    fn segments_meet_rectangles_they_cross() {
        let (min, max) = ([0.0, 0.0], [10.0, 10.0]);
        assert!(crosses([-5.0, 5.0], [15.0, 5.0], min, max));
        assert!(crosses([2.0, 2.0], [3.0, 3.0], min, max));
        assert!(!crosses([-5.0, -1.0], [15.0, -1.0], min, max));
        assert!(!crosses([11.0, 0.0], [20.0, 10.0], min, max));
        assert!(crosses([5.0, -5.0], [5.0, 15.0], min, max));
    }
}
