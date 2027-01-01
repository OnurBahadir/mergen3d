//! PNG canvas: a small anti-aliased rasterizer on the CPU, text in egui's
//! Hack font (the one the window uses), so plots render without a GPU.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use anyhow::{Context as _, Result};

use super::svg::baseline;
use super::{Align, Canvas, Color};

#[derive(Debug)]
pub struct PngCanvas {
    width: usize,
    height: usize,
    /// Pixels per point.
    scale: f32,
    /// sRGB, 0–1, opaque.
    pixels: Vec<[f32; 3]>,
    /// Pixel rectangle drawing is cut to: x0, y0, x1, y1 (exclusive).
    clip: [usize; 4],
    font: FontRef<'static>,
}

impl PngCanvas {
    pub fn new(size: [f32; 2], scale: f32) -> Result<Self> {
        let width = (size[0] * scale).round().max(1.0) as usize;
        let height = (size[1] * scale).round().max(1.0) as usize;
        let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR)
            .context("the bundled Hack font")?;
        Ok(Self {
            width,
            height,
            scale,
            pixels: vec![[1.0; 3]; width * height],
            clip: [0, 0, width, height],
            font,
        })
    }

    pub fn finish(self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        // 72 points per inch.
        let per_meter = (self.scale * 72.0 / 0.0254).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: per_meter,
            yppu: per_meter,
            unit: png::Unit::Meter,
        }));
        let bytes: Vec<u8> = self
            .pixels
            .iter()
            .flat_map(|p| p.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect();
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&bytes)?;
        writer.finish()?;
        Ok(out)
    }

    fn blend(&mut self, x: usize, y: usize, color: Color, coverage: f32) {
        let [x0, y0, x1, y1] = self.clip;
        if x < x0 || x >= x1 || y < y0 || y >= y1 {
            return;
        }
        let alpha = coverage.clamp(0.0, 1.0) * f32::from(color[3]) / 255.0;
        if alpha <= 0.0 {
            return;
        }
        let pixel = &mut self.pixels[y * self.width + x];
        for (c, &source) in pixel.iter_mut().zip(&color[..3]) {
            *c += (f32::from(source) / 255.0 - *c) * alpha;
        }
    }

    /// The pixel box of points `min`–`max` (in pixels), cut to the clip.
    fn span(&self, min: [f32; 2], max: [f32; 2]) -> Option<[usize; 4]> {
        let [cx0, cy0, cx1, cy1] = self.clip;
        let x0 = (min[0].floor().max(0.0) as usize).max(cx0);
        let y0 = (min[1].floor().max(0.0) as usize).max(cy0);
        let x1 = (max[0].ceil().max(0.0) as usize).min(cx1);
        let y1 = (max[1].ceil().max(0.0) as usize).min(cy1);
        (x0 < x1 && y0 < y1).then_some([x0, y0, x1, y1])
    }

    fn glyph_scale(&self, size: f32) -> PxScale {
        let em = self.font.units_per_em().unwrap_or(2048.0);
        PxScale::from(size * self.scale * self.font.height_unscaled() / em)
    }

    /// The glyph of a character, `-` for a superscript minus and `?` for
    /// anything else the font lacks.
    fn glyph_id(&self, c: char) -> ab_glyph::GlyphId {
        let id = self.font.glyph_id(c);
        if id.0 != 0 {
            return id;
        }
        self.font.glyph_id(if c == '⁻' { '-' } else { '?' })
    }
}

/// Distance from `p` to the segment `a`–`b`.
fn distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length2 = dx * dx + dy * dy;
    let t = if length2 > 0.0 {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (ex, ey) = (p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
    (ex * ex + ey * ey).sqrt()
}

impl Canvas for PngCanvas {
    fn line(&mut self, points: &[[f32; 2]], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let s = self.scale;
        let points: Vec<[f32; 2]> = points.iter().map(|p| [p[0] * s, p[1] * s]).collect();
        let px = width * s;
        // Lines thinner than a pixel are a pixel wide and fainter.
        let half = 0.5 * px.max(1.0);
        let fade = px.min(1.0);
        let reach = half + 1.0;
        let (mut min, mut max) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for p in &points {
            for i in 0..2 {
                min[i] = min[i].min(p[i] - reach);
                max[i] = max[i].max(p[i] + reach);
            }
        }
        let Some([x0, y0, x1, y1]) = self.span(min, max) else { return };
        // The largest coverage of any segment, so joints are not darker.
        let w = x1 - x0;
        let mut coverage = vec![0f32; w * (y1 - y0)];
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let lo = [a[0].min(b[0]) - reach, a[1].min(b[1]) - reach];
            let hi = [a[0].max(b[0]) + reach, a[1].max(b[1]) + reach];
            let Some([sx0, sy0, sx1, sy1]) = self.span(lo, hi) else { continue };
            for y in sy0..sy1 {
                for x in sx0..sx1 {
                    let d = distance([x as f32 + 0.5, y as f32 + 0.5], a, b);
                    let c = (half + 0.5 - d).clamp(0.0, 1.0);
                    let cell = &mut coverage[(y - y0) * w + (x - x0)];
                    *cell = cell.max(c);
                }
            }
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let c = coverage[(y - y0) * w + (x - x0)];
                if c > 0.0 {
                    self.blend(x, y, color, c * fade);
                }
            }
        }
    }

    fn fill_rect(&mut self, min: [f32; 2], max: [f32; 2], color: Color) {
        let s = self.scale;
        let (min, max) = ([min[0] * s, min[1] * s], [max[0] * s, max[1] * s]);
        let Some([x0, y0, x1, y1]) = self.span(min, max) else { return };
        let overlap = |a: f32, lo: f32, hi: f32| ((a + 1.0).min(hi) - a.max(lo)).clamp(0.0, 1.0);
        for y in y0..y1 {
            let cy = overlap(y as f32, min[1], max[1]);
            for x in x0..x1 {
                let cx = overlap(x as f32, min[0], max[0]);
                self.blend(x, y, color, cx * cy);
            }
        }
    }

    fn disc(&mut self, center: [f32; 2], radius: f32, color: Color) {
        let s = self.scale;
        let (c, r) = ([center[0] * s, center[1] * s], (radius * s).max(0.5));
        let Some([x0, y0, x1, y1]) =
            self.span([c[0] - r - 1.0, c[1] - r - 1.0], [c[0] + r + 1.0, c[1] + r + 1.0])
        else {
            return;
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - c[0], y as f32 + 0.5 - c[1]);
                let d = (dx * dx + dy * dy).sqrt();
                self.blend(x, y, color, r + 0.5 - d);
            }
        }
    }

    fn polygon(&mut self, points: &[[f32; 2]], color: Color) {
        if points.len() < 3 {
            return;
        }
        let s = self.scale;
        let points: Vec<[f32; 2]> = points.iter().map(|p| [p[0] * s, p[1] * s]).collect();
        let (mut min, mut max) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for p in &points {
            for i in 0..2 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        let Some([x0, y0, x1, y1]) = self.span(min, max) else { return };
        // Coverage from 4 × 4 samples a pixel, inside by the even–odd rule.
        let inside = |px: f32, py: f32| {
            let mut odd = false;
            let mut j = points.len() - 1;
            for i in 0..points.len() {
                let (a, b) = (points[i], points[j]);
                if (a[1] > py) != (b[1] > py)
                    && px < a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
                {
                    odd = !odd;
                }
                j = i;
            }
            odd
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let mut hits = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = x as f32 + (sx as f32 + 0.5) / 4.0;
                        let py = y as f32 + (sy as f32 + 0.5) / 4.0;
                        hits += u32::from(inside(px, py));
                    }
                }
                if hits > 0 {
                    self.blend(x, y, color, hits as f32 / 16.0);
                }
            }
        }
    }

    fn band(&mut self, points: &[[f32; 3]], color: Color) {
        let (Some(first), Some(last)) = (points.first(), points.last()) else { return };
        let s = self.scale;
        let Some([x0, y0, x1, y1]) =
            self.span([first[0] * s, 0.0], [last[0] * s, self.height as f32])
        else {
            return;
        };
        // Four columns a pixel, each filled from one edge to the other.
        let mut coverage = vec![0f32; y1 - y0];
        let mut next = 1;
        for x in x0..x1 {
            coverage.fill(0.0);
            for sub in 0..4u8 {
                let at = (x as f32 + (f32::from(sub) + 0.5) / 4.0) / s;
                if at < first[0] || at > last[0] {
                    continue;
                }
                while next + 1 < points.len() && points[next][0] < at {
                    next += 1;
                }
                let (Some(a), Some(b)) = (points.get(next - 1), points.get(next)) else { continue };
                let t = ((at - a[0]) / (b[0] - a[0]).max(1e-6)).clamp(0.0, 1.0);
                let edge = |i: usize| (a[i] + (b[i] - a[i]) * t) * s;
                let (low, high) = (edge(1).min(edge(2)), edge(1).max(edge(2)));
                let from = (low.floor().max(0.0) as usize).clamp(y0, y1);
                let to = (high.ceil().max(0.0) as usize).clamp(from, y1);
                for y in from..to {
                    let inside = (y as f32 + 1.0).min(high) - (y as f32).max(low);
                    coverage[y - y0] += 0.25 * inside.clamp(0.0, 1.0);
                }
            }
            for (y, c) in (y0..).zip(&coverage) {
                if *c > 0.0 {
                    self.blend(x, y, color, *c);
                }
            }
        }
    }

    fn text(&mut self, anchor: [f32; 2], align: [Align; 2], text: &str, size: f32, color: Color) {
        if text.is_empty() {
            return;
        }
        let scale = self.glyph_scale(size);
        let width = self.text_width(text, size) * self.scale;
        let mut x = anchor[0] * self.scale
            - match align[0] {
                Align::Min => 0.0,
                Align::Center => 0.5 * width,
                Align::Max => width,
            };
        let y = baseline(anchor[1], align[1], size) * self.scale;
        let font = self.font.clone();
        let scaled = font.as_scaled(scale);
        for c in text.chars() {
            let id = self.glyph_id(c);
            let glyph = id.with_scale_and_position(scale, point(x, y));
            if let Some(outline) = font.outline_glyph(glyph) {
                let bounds = outline.px_bounds();
                let (left, top) = (bounds.min.x.floor() as i64, bounds.min.y.floor() as i64);
                let mut cells = Vec::new();
                outline.draw(|gx, gy, coverage| {
                    cells.push((left + i64::from(gx), top + i64::from(gy), coverage));
                });
                for (px, py, coverage) in cells {
                    if px >= 0 && py >= 0 {
                        self.blend(px as usize, py as usize, color, coverage);
                    }
                }
            }
            x += scaled.h_advance(id);
        }
    }

    fn text_width(&self, text: &str, size: f32) -> f32 {
        let scaled = self.font.as_scaled(self.glyph_scale(size));
        let pixels: f32 = text.chars().map(|c| scaled.h_advance(self.glyph_id(c))).sum();
        pixels / self.scale
    }

    fn clip(&mut self, min: [f32; 2], max: [f32; 2]) {
        let s = self.scale;
        let x0 = (min[0] * s).floor().max(0.0) as usize;
        let y0 = (min[1] * s).floor().max(0.0) as usize;
        let x1 = ((max[0] * s).ceil().max(0.0) as usize).min(self.width);
        let y1 = ((max[1] * s).ceil().max(0.0) as usize).min(self.height);
        self.clip = [x0, y0, x1.max(x0), y1.max(y0)];
    }

    fn unclip(&mut self) {
        self.clip = [0, 0, self.width, self.height];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_text_leave_ink_inside_the_clip_only() {
        let mut canvas = PngCanvas::new([100.0, 50.0], 2.0).unwrap();
        canvas.clip([0.0, 0.0], [50.0, 50.0]);
        canvas.line(&[[10.0, 25.0], [90.0, 25.0]], 1.0, [0, 0, 0, 255]);
        canvas.unclip();
        canvas.text([75.0, 10.0], [Align::Center, Align::Center], "2θ", 10.0, [0, 0, 0, 255]);
        let dark = |x: usize, y: usize| canvas.pixels[y * canvas.width + x][0] < 0.5;
        // y = 25 pt is the boundary between pixel rows 49 and 50.
        assert!(dark(40, 49) && dark(40, 50));
        assert!(!dark(120, 50), "the line was cut at x = 50 pt");
        assert!((140..160).any(|x| (10..30).any(|y| dark(x, y))), "the text is drawn");
        let bytes = canvas.finish().unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
    }

    #[test]
    fn bands_fill_as_polygons_do() {
        let points: Vec<[f32; 3]> = (0..=60u8)
            .map(|k| {
                let x = f32::from(k);
                [5.0 + 0.5 * x, 12.0 + (0.4 * x).sin() * 4.0, 28.0 + (0.7 * x).cos() * 6.0]
            })
            .collect();
        let color = [0, 0, 0, 255];
        let mut band = PngCanvas::new([40.0, 40.0], 2.0).unwrap();
        band.band(&points, color);
        let mut polygon = PngCanvas::new([40.0, 40.0], 2.0).unwrap();
        let upper = points.iter().map(|p| [p[0], p[1]]);
        let lower = points.iter().rev().map(|p| [p[0], p[2]]);
        polygon.polygon(&upper.chain(lower).collect::<Vec<_>>(), color);
        let worst = band.pixels.iter().zip(&polygon.pixels).map(|(a, b)| (a[0] - b[0]).abs());
        assert!(worst.fold(0.0, f32::max) < 0.2);
        let ink = |c: &PngCanvas| c.pixels.iter().map(|p| 1.0 - p[0]).sum::<f32>();
        assert!((ink(&band) / ink(&polygon) - 1.0).abs() < 0.005 && ink(&band) > 500.0);
        // Nothing to fill, and outside the canvas.
        band.band(&[], color);
        band.band(&[[1.0, 2.0, 3.0]], color);
        band.band(&[[-5.0, -9.0, 90.0], [90.0, -9.0, 90.0]], color);
    }

    #[test]
    fn polygons_fill_their_inside() {
        let mut canvas = PngCanvas::new([40.0, 40.0], 1.0).unwrap();
        canvas.polygon(&[[10.0, 10.0], [30.0, 10.0], [10.0, 30.0]], [0, 0, 0, 255]);
        let ink = |x: usize, y: usize| 1.0 - canvas.pixels[y * canvas.width + x][0];
        assert!(ink(12, 12) > 0.99);
        assert!(ink(28, 28) < 0.01, "beyond the hypotenuse");
        // Pixel 19 straddles the hypotenuse x + y = 40 at row 20.
        assert!((ink(19, 20) - 0.5).abs() < 0.2);
    }

    #[test]
    fn hack_is_as_wide_as_the_layout_assumes() {
        let canvas = PngCanvas::new([10.0, 10.0], 1.0).unwrap();
        let w = canvas.text_width("0123456789", 10.0);
        assert!((w - 60.0).abs() < 0.5, "{w}");
    }
}
