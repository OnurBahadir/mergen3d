//! A small PDF writer: one page of paths and text in the standard Courier
//! and Symbol fonts, which every reader has, so nothing is embedded.

use std::fmt::Write as _;

use super::svg::baseline;
use super::{Align, Canvas, Color, mono_width};

#[derive(Debug)]
pub struct PdfCanvas {
    content: String,
    size: [f32; 2],
    clipped: bool,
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
        Self { content: String::from("1 j 1 J\n"), size, clipped: false }
    }

    /// y down to PDF's y up.
    fn y(&self, y: f32) -> f32 {
        self.size[1] - y
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.unclip();
        let [w, h] = self.size;
        let content = self.content.into_bytes();
        let objects: Vec<Vec<u8>> = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents 4 0 R \
                 /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>"
            )
            .into_bytes(),
            [
                format!("<< /Length {} >>\nstream\n", content.len()).as_bytes(),
                &content,
                b"\nendstream",
            ]
            .concat(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
                .to_vec(),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Symbol >>".to_vec(),
            b"<< /Producer (MERGEN3D) >>".to_vec(),
        ];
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

    fn text(&mut self, [x, y]: [f32; 2], align: [Align; 2], text: &str, size: f32, color: Color) {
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
        let _ = write!(self.content, "BT {} rg {x:.2} {y:.2} Td", components(color));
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
