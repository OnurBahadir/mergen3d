//! A small PDF writer: one page of paths and text in the standard Courier
//! and Symbol fonts, which every reader has, so nothing is embedded. Scene
//! images add gradients (shadings), transparency and images.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write as _;

use anyhow::Result;
use flate2::Compression;
use flate2::write::ZlibEncoder;

use super::paint::{Affine, PathOp, Ramp, SceneCanvas, Shape, Stroke};
use super::svg::baseline;
use super::{Align, Canvas, Color, mono_width};

#[derive(Debug)]
pub struct PdfCanvas {
    content: String,
    size: [f32; 2],
    clipped: bool,
    /// Page points per canvas unit.
    scale: f32,
    /// Deflate the page's content.
    compress: bool,
    /// Shading dictionaries, by number.
    shadings: Vec<String>,
    /// Fill and stroke opacities in use, as alpha bytes.
    alphas: BTreeSet<(u8, u8)>,
    /// Image streams: each image and then its alpha mask.
    images: Vec<(Vec<u8>, Vec<u8>, [u32; 2])>,
}

/// Bytes deflated for a `/FlateDecode` stream.
fn deflate(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes).expect("writing to memory");
    encoder.finish().expect("writing to memory")
}

/// A stream object: its dictionary entries, then the data.
fn stream(entries: &str, data: &[u8]) -> Vec<u8> {
    [format!("<< {entries} /Length {} >>\nstream\n", data.len()).as_bytes(), data, b"\nendstream"]
        .concat()
}

/// A PDF function from 0 to 1 through the stops' colors.
fn ramp_function(ramp: &Ramp) -> String {
    let color = |[r, g, b]: [u8; 3]| {
        format!(
            "{:.4} {:.4} {:.4}",
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0
        )
    };
    let pair = |a: [u8; 3], b: [u8; 3]| {
        format!("<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >>", color(a), color(b))
    };
    let stops = &ramp.stops;
    match stops.len() {
        0 => pair([0; 3], [0; 3]),
        1 => pair(stops[0].1, stops[0].1),
        2 if stops[0].0 <= 0.0 && stops[1].0 >= 1.0 => pair(stops[0].1, stops[1].1),
        _ => {
            // Pieces between stops, with the end colors held to 0 and 1.
            let mut points: Vec<(f32, [u8; 3])> = Vec::new();
            if stops[0].0 > 0.0 {
                points.push((0.0, stops[0].1));
            }
            points.extend(stops.iter().copied());
            if points.last().is_some_and(|p| p.0 < 1.0) {
                points.push((1.0, points.last().expect("not empty").1));
            }
            let functions: Vec<String> = points.windows(2).map(|w| pair(w[0].1, w[1].1)).collect();
            let bounds: Vec<String> = points[1..points.len() - 1]
                .iter()
                .map(|p| format!("{:.5}", p.0.clamp(0.0, 1.0)))
                .collect();
            let encode = vec!["0 1"; functions.len()].join(" ");
            format!(
                "<< /FunctionType 3 /Domain [0 1] /Functions [{}] /Bounds [{}] /Encode [{encode}] >>",
                functions.join(" "),
                bounds.join(" ")
            )
        }
    }
}

/// Courier (F1) or Symbol (F2) and the byte of a character; `?` if
/// neither has it.
fn glyph(c: char) -> (u8, u8) {
    let code = c as u32;
    match c {
        ' '..='~' => (1, code as u8),
        // Windows-1252 is Latin-1 from 0xA0 on.
        '\u{a0}'..='\u{ff}' => (1, code as u8),
        '–' => (1, 0x96),
        '—' => (1, 0x97),
        '•' => (1, 0x95),
        '…' => (1, 0x85),
        '−' | '⁻' => (1, b'-'),
        '⁰' => (1, b'0'),
        _ => {
            const GREEK: &str = "αβγδεζηθικλμνξπρστυφχψωΓΔΘΛΞΠΣΦΨΩ";
            const SYMBOL: &[u8] = b"abgdezhqiklmnxprstufcywGDQLXPSFYW";
            match GREEK.chars().position(|g| g == c) {
                Some(i) => (2, SYMBOL[i]),
                None => (1, b'?'),
            }
        }
    }
}

fn components(color: Color) -> String {
    let [r, g, b, _] = color.map(|c| f32::from(c) / 255.0);
    format!("{r:.3} {g:.3} {b:.3}")
}

impl PdfCanvas {
    pub fn new(size: [f32; 2]) -> Self {
        Self::with_scale(size, 1.0)
    }

    /// A canvas of `size` units on a page `scale` points per unit, with its
    /// content deflated.
    pub fn with_scale(size: [f32; 2], scale: f32) -> Self {
        let mut content = String::from("1 j 1 J\n");
        if scale != 1.0 {
            let _ = writeln!(content, "{scale} 0 0 {scale} 0 0 cm");
        }
        Self {
            content,
            size,
            clipped: false,
            scale,
            compress: scale != 1.0,
            shadings: Vec::new(),
            alphas: BTreeSet::new(),
            images: Vec::new(),
        }
    }

    /// y down to PDF's y up.
    fn y(&self, y: f32) -> f32 {
        self.size[1] - y
    }

    /// A shape's outline as path operators, in PDF's y up.
    fn path(&mut self, shape: &Shape) {
        for op in shape.ops() {
            let _ = match op {
                PathOp::Move([x, y]) => writeln!(self.content, "{x:.2} {:.2} m", self.y(y)),
                PathOp::Line([x, y]) => writeln!(self.content, "{x:.2} {:.2} l", self.y(y)),
                PathOp::Cubic([ax, ay], [bx, by], [x, y]) => writeln!(
                    self.content,
                    "{ax:.2} {:.2} {bx:.2} {:.2} {x:.2} {:.2} c",
                    self.y(ay),
                    self.y(by),
                    self.y(y)
                ),
                PathOp::Close => writeln!(self.content, "h"),
            };
        }
    }

    /// Sets opacities other than full.
    fn opacity(&mut self, fill: u8, stroke: u8) {
        if fill < 255 || stroke < 255 {
            self.alphas.insert((fill, stroke));
            let _ = writeln!(self.content, "/A{fill}_{stroke} gs");
        }
    }

    fn stroke_state(&mut self, stroke: &Stroke) {
        let _ = writeln!(self.content, "{} RG {:.2} w", components(stroke.color), stroke.width);
        if !stroke.round {
            self.content.push_str("0 J\n");
        }
        if let Some([dash, gap, offset]) = stroke.dash {
            let _ = writeln!(self.content, "[{dash:.2} {gap:.2}] {offset:.2} d");
        }
    }

    /// The resources other than fonts.
    fn resources(&self, first_image: usize) -> String {
        let mut out = String::new();
        if !self.shadings.is_empty() {
            out.push_str(" /Shading <<");
            for (i, shading) in self.shadings.iter().enumerate() {
                let _ = write!(out, " /S{i} {shading}");
            }
            out.push_str(" >>");
        }
        if !self.alphas.is_empty() {
            out.push_str(" /ExtGState <<");
            for (fill, stroke) in &self.alphas {
                let (f, s) = (f32::from(*fill) / 255.0, f32::from(*stroke) / 255.0);
                let _ =
                    write!(out, " /A{fill}_{stroke} << /Type /ExtGState /ca {f:.4} /CA {s:.4} >>");
            }
            out.push_str(" >>");
        }
        if !self.images.is_empty() {
            out.push_str(" /XObject <<");
            for i in 0..self.images.len() {
                let _ = write!(out, " /Im{i} {} 0 R", first_image + 2 * i);
            }
            out.push_str(" >>");
        }
        out
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.unclip();
        let [w, h] = self.size.map(|v| v * self.scale);
        let content = std::mem::take(&mut self.content).into_bytes();
        let content = if self.compress {
            stream("/Filter /FlateDecode", &deflate(&content))
        } else {
            stream("", &content)
        };
        // Images follow the seven fixed objects, each before its mask.
        let first_image = 8;
        let resources = self.resources(first_image);
        let mut objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents 4 0 R \
                 /Resources << /Font << /F1 5 0 R /F2 6 0 R >>{resources} >> >>"
            )
            .into_bytes(),
            content,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
                .to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>".to_vec(),
            b"<< /Producer (MERGEN3D) >>".to_vec(),
        ];
        for (i, (color, alpha, [iw, ih])) in self.images.iter().enumerate() {
            let mask = first_image + 2 * i + 1;
            let common = format!(
                "/Type /XObject /Subtype /Image /Width {iw} /Height {ih} /BitsPerComponent 8 /Filter /FlateDecode"
            );
            objects
                .push(stream(&format!("{common} /ColorSpace /DeviceRGB /SMask {mask} 0 R"), color));
            objects.push(stream(&format!("{common} /ColorSpace /DeviceGray"), alpha));
        }
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(object);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for offset in offsets {
            let _ = writeln!(table, "{offset:010} 00000 n ");
        }
        let _ = write!(
            table,
            "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        );
        out.extend_from_slice(table.as_bytes());
        out
    }
}

impl Canvas for PdfCanvas {
    fn line(&mut self, points: &[[f32; 2]], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let _ = writeln!(self.content, "{} RG {width} w", components(color));
        for (i, [x, y]) in points.iter().enumerate() {
            let op = if i == 0 { "m" } else { "l" };
            let _ = writeln!(self.content, "{x:.2} {:.2} {op}", self.y(*y));
        }
        self.content.push_str("S\n");
    }

    fn fill_rect(&mut self, min: [f32; 2], max: [f32; 2], color: Color) {
        let _ = writeln!(
            self.content,
            "{} rg {:.2} {:.2} {:.2} {:.2} re f",
            components(color),
            min[0],
            self.y(max[1]),
            max[0] - min[0],
            max[1] - min[1]
        );
    }

    fn disc(&mut self, [x, y]: [f32; 2], r: f32, color: Color) {
        // Four Bézier quarters.
        let k = 0.552_284_8 * r;
        let y = self.y(y);
        let _ = writeln!(
            self.content,
            "{} rg {:.2} {y:.2} m {:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c \
             {:.2} {:.2} {:.2} {:.2} {:.2} {y:.2} c \
             {:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c \
             {:.2} {:.2} {:.2} {:.2} {:.2} {y:.2} c f",
            components(color),
            x + r,
            x + r,
            y + k,
            x + k,
            y + r,
            y + r,
            x - k,
            y + r,
            x - r,
            y + k,
            x - r,
            x - r,
            y - k,
            x - k,
            y - r,
            y - r,
            x + k,
            y - r,
            x + r,
            y - k,
            x + r,
        );
    }

    fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        if points.len() < 3 {
            return;
        }
        let _ = writeln!(self.content, "{} rg", components(color));
        for (i, [x, y]) in points.iter().enumerate() {
            let op = if i == 0 { "m" } else { "l" };
            let _ = writeln!(self.content, "{x:.2} {:.2} {op}", self.y(*y));
        }
        self.content.push_str(
            "h f
",
        );
    }

    fn text(&mut self, anchor: [f32; 2], align: [Align; 2], text: &str, size: f32, color: Color) {
        let paint = format!("{} rg", components(color));
        self.text_object(anchor, align, text, size, &paint);
    }

    fn text_width(&self, text: &str, size: f32) -> f32 {
        mono_width(text, size)
    }

    fn clip(&mut self, min: [f32; 2], max: [f32; 2]) {
        self.unclip();
        let _ = writeln!(
            self.content,
            "q {:.2} {:.2} {:.2} {:.2} re W n",
            min[0],
            self.y(max[1]),
            max[0] - min[0],
            max[1] - min[1]
        );
        self.clipped = true;
    }

    fn unclip(&mut self) {
        if self.clipped {
            self.content.push_str("Q\n");
            self.clipped = false;
        }
    }
}

impl PdfCanvas {
    /// A text object painted as `paint` sets up (color, render mode).
    fn text_object(
        &mut self,
        [x, y]: [f32; 2],
        align: [Align; 2],
        text: &str,
        size: f32,
        paint: &str,
    ) {
        if text.is_empty() {
            return;
        }
        let width = mono_width(text, size);
        let x = match align[0] {
            Align::Min => x,
            Align::Center => x - 0.5 * width,
            Align::Max => x - width,
        };
        let y = self.y(baseline(y, align[1], size));
        let _ = write!(self.content, "BT {paint} {x:.2} {y:.2} Td");
        // Runs of one font.
        let mut font = 0;
        let mut run = String::new();
        for c in text.chars() {
            let (f, byte) = glyph(c);
            if f != font {
                if !run.is_empty() {
                    let _ = write!(self.content, " ({run}) Tj");
                    run.clear();
                }
                let _ = write!(self.content, " /F{f} {size} Tf");
                font = f;
            }
            match byte {
                b'(' | b')' | b'\\' => {
                    run.push('\\');
                    run.push(byte as char);
                }
                0x20..=0x7e => run.push(byte as char),
                _ => {
                    let _ = write!(run, "\\{byte:03o}");
                }
            }
        }
        let _ = writeln!(self.content, " ({run}) Tj ET");
    }
}

impl SceneCanvas for PdfCanvas {
    fn add_ramp(&mut self, ramp: &Ramp) -> usize {
        let function = ramp_function(ramp);
        let shading = match ramp.radial {
            Some([fx, fy]) => format!(
                "<< /ShadingType 3 /ColorSpace /DeviceRGB /Coords [{fx:.4} {fy:.4} 0 0 0 1] \
                 /Function {function} /Extend [true true] >>"
            ),
            None => format!(
                "<< /ShadingType 2 /ColorSpace /DeviceRGB /Coords [0 -1 0 1] \
                 /Function {function} /Extend [true true] >>"
            ),
        };
        self.shadings.push(shading);
        self.shadings.len() - 1
    }

    fn fill(&mut self, shape: &Shape, color: Color, stroke: Option<&Stroke>) {
        self.content.push_str("q\n");
        self.opacity(color[3], stroke.map_or(255, |s| s.color[3]));
        let _ = writeln!(self.content, "{} rg", components(color));
        if let Some(stroke) = stroke {
            self.stroke_state(stroke);
        }
        self.path(shape);
        self.content.push_str(if stroke.is_some() { "B\nQ\n" } else { "f\nQ\n" });
    }

    fn fill_ramp(&mut self, shape: &Shape, ramp: usize, frame: Affine, stroke: Option<&Stroke>) {
        // Clip to the shape, then paint the shading in the ramp's space,
        // with y turned up like the page.
        let [a, b, c, d, e, f] = frame;
        self.content.push_str("q\n");
        self.path(shape);
        let _ = writeln!(
            self.content,
            "W n\n{a:.4} {:.4} {c:.4} {:.4} {e:.2} {:.2} cm\n/S{ramp} sh\nQ",
            -b,
            -d,
            self.y(f)
        );
        if let Some(stroke) = stroke {
            self.stroke(shape, stroke);
        }
    }

    fn stroke(&mut self, shape: &Shape, stroke: &Stroke) {
        self.content.push_str("q\n");
        self.opacity(255, stroke.color[3]);
        self.stroke_state(stroke);
        self.path(shape);
        self.content.push_str("S\nQ\n");
    }

    fn image(&mut self, min: [f32; 2], max: [f32; 2], size: [u32; 2], rgba: &[u8]) -> Result<()> {
        let pixels = rgba.len() / 4;
        let mut color = Vec::with_capacity(pixels * 3);
        let mut alpha = Vec::with_capacity(pixels);
        for p in rgba.as_chunks::<4>().0 {
            color.extend_from_slice(&p[..3]);
            alpha.push(p[3]);
        }
        self.images.push((deflate(&color), deflate(&alpha), size));
        let _ = writeln!(
            self.content,
            "q {:.2} 0 0 {:.2} {:.2} {:.2} cm /Im{} Do Q",
            max[0] - min[0],
            max[1] - min[1],
            min[0],
            self.y(max[1]),
            self.images.len() - 1
        );
        Ok(())
    }

    fn halo_text(
        &mut self,
        anchor: [f32; 2],
        text: &str,
        size: f32,
        color: Color,
        halo: f32,
        halo_color: Color,
    ) {
        let center = [Align::Center, Align::Center];
        if halo > 0.0 {
            self.content.push_str("q\n");
            self.opacity(255, halo_color[3]);
            let paint = format!("1 Tr {} RG {:.2} w", components(halo_color), 2.0 * halo);
            self.text_object(anchor, center, text, size, &paint);
            self.content.push_str("Q\n");
        }
        let paint = format!("{} rg", components(color));
        self.text_object(anchor, center, text, size, &paint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greek_letters_come_from_symbol() {
        assert_eq!(glyph('θ'), (2, b'q'));
        assert_eq!(glyph('Å'), (1, 0xc5));
        assert_eq!(glyph('°'), (1, 0xb0));
        assert_eq!(glyph('漢'), (1, b'?'));
    }

    #[test]
    fn the_file_has_a_valid_cross_reference_table() {
        let mut canvas = PdfCanvas::new([200.0, 100.0]);
        canvas.line(&[[10.0, 10.0], [190.0, 90.0]], 1.0, [0, 0, 0, 255]);
        canvas.text(
            [100.0, 50.0],
            [Align::Center, Align::Center],
            "2θ (°) (a)",
            10.0,
            [0, 0, 0, 255],
        );
        let bytes = canvas.finish();
        let find = |needle: &str| bytes.windows(needle.len()).rposition(|w| w == needle.as_bytes());
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(find("/F2 10 Tf (q) Tj").is_some());
        assert!(find("\\(a\\)").is_some());
        // Every offset in the table points at its object.
        let xref = find("\nxref\n").unwrap() + 1;
        let after = find("startxref\n").unwrap() + 10;
        let digits: Vec<u8> =
            bytes[after..].iter().copied().take_while(u8::is_ascii_digit).collect();
        let start: usize = String::from_utf8(digits).unwrap().parse().unwrap();
        assert_eq!(start, xref);
        let table = String::from_utf8(bytes[xref..].to_vec()).unwrap();
        for (i, line) in table.lines().skip(3).take(7).enumerate() {
            let offset: usize = line[..10].parse().unwrap();
            assert!(
                bytes[offset..].starts_with(format!("{} 0 obj", i + 1).as_bytes()),
                "object {}",
                i + 1
            );
        }
    }
}
