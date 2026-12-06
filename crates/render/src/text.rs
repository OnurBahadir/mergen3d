//! Signed distance field glyphs for labels in the 3D view. The Hack font
//! (bundled with egui) is rasterized once into an atlas that stores, per
//! texel, the distance to the glyph outline; text drawn from it stays sharp
//! at any size and can take a halo for free.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};

/// Atlas texels per font height (ab_glyph's height: ascent − descent).
pub(crate) const ATLAS_SCALE: f32 = 32.0;
/// Distances are stored up to this many atlas texels from the outline.
pub(crate) const SPREAD: f32 = 8.0;
/// Empty texels around each glyph, so halos are not cut off.
const PAD: u32 = SPREAD as u32;
/// Glyphs are rasterized this much finer than the atlas, for accurate edges.
const SUPERSAMPLE: u32 = 4;
const ATLAS_WIDTH: u32 = 512;
/// Printable ASCII, then the extra characters of units and measured
/// values; other characters show as `?`.
const FIRST: char = ' ';
const LAST: char = '~';
const EXTRA: [char; 13] = ['°', 'Å', '–', '·', 'µ', 'μ', '±', '²', '³', 'α', 'β', 'γ', '×'];
const FALLBACK: char = '?';
/// Stands in for "no feature here" in the distance transform.
const FAR: f64 = 1e20;

/// Where one glyph's quad goes and which atlas texels it shows; mirrors
/// `Glyph` in `labels.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GlyphQuad {
    /// Quad corners from the pen position in font heights, y up:
    /// left, bottom, right, top.
    pub plane: [f32; 4],
    /// Atlas coordinates: left, top, right, bottom.
    pub uv: [f32; 4],
}

/// One glyph of a laid-out label: its index in the atlas and where its pen
/// position lies from the label's anchor, in font heights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlacedGlyph {
    pub glyph: u32,
    pub offset: [f32; 2],
}

#[derive(Debug)]
pub(crate) struct FontAtlas {
    pub width: u32,
    pub height: u32,
    /// Distance per texel: 0.5 on the outline, more inside.
    pub pixels: Vec<u8>,
    /// Printable ASCII by code minus [`FIRST`], then [`EXTRA`].
    pub glyphs: Vec<GlyphQuad>,
    advances: Vec<f32>,
    /// Whether a glyph has ink (a space has none).
    inked: Vec<bool>,
    /// Half the height of a capital letter, to center labels on it.
    middle: f32,
}

impl FontAtlas {
    pub fn new() -> Self {
        let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR)
            .expect("the bundled Hack font parses");
        let scaled = font.as_scaled(PxScale::from(ATLAS_SCALE));
        let mut packer = ShelfPacker::default();
        let mut bitmaps = Vec::new();
        let mut glyphs = Vec::new();
        let mut advances = Vec::new();
        let mut inked = Vec::new();
        for (index, ch) in (FIRST..=LAST).chain(EXTRA).enumerate() {
            advances.push(scaled.h_advance(font.glyph_id(ch)) / ATLAS_SCALE);
            glyphs.push(GlyphQuad::default());
            let field = glyph_field(&font, ch);
            inked.push(field.is_some());
            if let Some(field) = field {
                let (x, y) = packer.place(field.width, field.height);
                bitmaps.push((index, x, y, field));
            }
        }
        let width = ATLAS_WIDTH;
        let height = packer.height().next_multiple_of(4);
        let mut pixels = vec![0u8; (width * height) as usize];
        let (w, h) = (width as f32, height as f32);
        for (index, x, y, field) in &bitmaps {
            let row_len = field.width as usize;
            for row in 0..field.height {
                let start = ((y + row) * width + x) as usize;
                let source = row as usize * row_len;
                pixels[start..start + row_len]
                    .copy_from_slice(&field.values[source..source + row_len]);
            }
            glyphs[*index] = GlyphQuad {
                plane: field.plane,
                uv: [
                    *x as f32 / w,
                    *y as f32 / h,
                    (x + field.width) as f32 / w,
                    (y + field.height) as f32 / h,
                ],
            };
        }
        let capital = font
            .outline_glyph(font.glyph_id('H').with_scale(PxScale::from(ATLAS_SCALE)))
            .map_or(0.7, |g| -g.px_bounds().min.y / ATLAS_SCALE);
        Self { width, height, pixels, glyphs, advances, inked, middle: 0.5 * capital }
    }

    fn index_of(ch: char) -> usize {
        let ascii = LAST as usize - FIRST as usize + 1;
        if (FIRST..=LAST).contains(&ch) {
            ch as usize - FIRST as usize
        } else if let Some(i) = EXTRA.iter().position(|&e| e == ch) {
            ascii + i
        } else {
            FALLBACK as usize - FIRST as usize
        }
    }

    /// Lays `text` out on one line centered on the anchor, appending its
    /// glyphs to `out`.
    pub fn layout(&self, text: &str, out: &mut Vec<PlacedGlyph>) {
        let start = out.len();
        let mut pen = 0.0;
        for ch in text.chars() {
            let index = Self::index_of(ch);
            if self.inked[index] {
                out.push(PlacedGlyph { glyph: index as u32, offset: [pen, 0.0] });
            }
            pen += self.advances[index];
        }
        for glyph in &mut out[start..] {
            glyph.offset[0] -= 0.5 * pen;
            glyph.offset[1] -= self.middle;
        }
    }
}

/// A glyph's distance field: `width × height` atlas texels.
struct GlyphField {
    width: u32,
    height: u32,
    values: Vec<u8>,
    plane: [f32; 4],
}

/// Rasterizes `ch` finely, then stores the signed distance to its outline
/// at the center of each atlas texel. `None` for glyphs without ink.
fn glyph_field(font: &FontRef<'_>, ch: char) -> Option<GlyphField> {
    let s = SUPERSAMPLE;
    let scale = ATLAS_SCALE * s as f32;
    let glyph = font.glyph_id(ch).with_scale_and_position(PxScale::from(scale), point(0.0, 0.0));
    let outlined = font.outline_glyph(glyph)?;
    let bounds = outlined.px_bounds();
    let ink_w = (bounds.max.x - bounds.min.x) as u32;
    let ink_h = (bounds.max.y - bounds.min.y) as u32;
    let width = ink_w.div_ceil(s) + 2 * PAD;
    let height = ink_h.div_ceil(s) + 2 * PAD;
    let (fine_w, fine_h) = ((width * s) as usize, (height * s) as usize);
    let mut inside = vec![false; fine_w * fine_h];
    let margin = (PAD * s) as usize;
    outlined.draw(|x, y, coverage| {
        if coverage >= 0.5 {
            inside[(y as usize + margin) * fine_w + x as usize + margin] = true;
        }
    });

    // Squared distances to the nearest inside and outside sample.
    let mut to_inside: Vec<f64> = inside.iter().map(|&i| if i { 0.0 } else { FAR }).collect();
    let mut to_outside: Vec<f64> = inside.iter().map(|&i| if i { FAR } else { 0.0 }).collect();
    distance_transform(&mut to_inside, fine_w, fine_h);
    distance_transform(&mut to_outside, fine_w, fine_h);
    // Signed distance in fine samples, positive inside; the outline lies
    // halfway between an inside and an outside sample.
    let signed = |i: usize| {
        if inside[i] { to_outside[i].sqrt() - 0.5 } else { 0.5 - to_inside[i].sqrt() }
    };

    let mut values = Vec::with_capacity((width * height) as usize);
    let half = (s / 2) as usize;
    for y in 0..height as usize {
        for x in 0..width as usize {
            // The texel center falls between the four middle fine samples.
            let (fx, fy) = (x * s as usize + half, y * s as usize + half);
            let d = (signed(fy * fine_w + fx)
                + signed(fy * fine_w + fx - 1)
                + signed((fy - 1) * fine_w + fx)
                + signed((fy - 1) * fine_w + fx - 1))
                / (4.0 * f64::from(s));
            let encoded = 0.5 + d / (2.0 * f64::from(SPREAD));
            values.push((encoded.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }

    let left = (bounds.min.x - (PAD * s) as f32) / scale;
    let top = -(bounds.min.y - (PAD * s) as f32) / scale;
    let plane = [left, top - height as f32 / ATLAS_SCALE, left + width as f32 / ATLAS_SCALE, top];
    Some(GlyphField { width, height, values, plane })
}

/// Squared Euclidean distance transform of a grid, in place: every cell gets
/// the squared distance to the nearest cell that held 0 (Felzenszwalb and
/// Huttenlocher, 2012). Cells far from any such cell hold [`FAR`] or more.
fn distance_transform(grid: &mut [f64], width: usize, height: usize) {
    let n = width.max(height);
    let mut line = vec![0.0; n];
    let mut out = vec![0.0; n];
    let mut hull = vec![0usize; n];
    let mut bounds = vec![0.0; n + 1];
    for x in 0..width {
        for y in 0..height {
            line[y] = grid[y * width + x];
        }
        transform_line(&line[..height], &mut out[..height], &mut hull, &mut bounds);
        for y in 0..height {
            grid[y * width + x] = out[y];
        }
    }
    for y in 0..height {
        let row = &mut grid[y * width..(y + 1) * width];
        line[..width].copy_from_slice(row);
        transform_line(&line[..width], &mut out[..width], &mut hull, &mut bounds);
        row.copy_from_slice(&out[..width]);
    }
}

/// One dimension of [`distance_transform`]: the lower envelope of the
/// parabolas `(q - p)² + f(p)`.
fn transform_line(f: &[f64], d: &mut [f64], hull: &mut [usize], bounds: &mut [f64]) {
    let parabola = |q: usize| f[q] + (q * q) as f64;
    // Where the parabola of `q` starts to undercut that of `p`.
    let crossing = |q: usize, p: usize| (parabola(q) - parabola(p)) / (2.0 * (q - p) as f64);
    let mut k = 0;
    hull[0] = 0;
    bounds[0] = f64::NEG_INFINITY;
    bounds[1] = f64::INFINITY;
    for q in 1..f.len() {
        // Terminates at k = 0, whose bound is -∞ (all values are finite).
        let mut s = crossing(q, hull[k]);
        while s <= bounds[k] {
            k -= 1;
            s = crossing(q, hull[k]);
        }
        k += 1;
        hull[k] = q;
        bounds[k] = s;
        bounds[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, value) in d.iter_mut().enumerate() {
        while bounds[k + 1] < q as f64 {
            k += 1;
        }
        let p = hull[k];
        let dq = q as f64 - p as f64;
        *value = dq * dq + f[p];
    }
}

/// Places rectangles left to right in rows of the atlas width.
#[derive(Default)]
struct ShelfPacker {
    x: u32,
    y: u32,
    row_height: u32,
}

impl ShelfPacker {
    /// One texel of space between glyphs keeps filtering from bleeding.
    const GAP: u32 = 1;

    fn place(&mut self, width: u32, height: u32) -> (u32, u32) {
        if self.x + width > ATLAS_WIDTH {
            self.x = 0;
            self.y += self.row_height + Self::GAP;
            self.row_height = 0;
        }
        let at = (self.x, self.y);
        self.x += width + Self::GAP;
        self.row_height = self.row_height.max(height);
        at
    }

    fn height(&self) -> u32 {
        self.y + self.row_height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texel(atlas: &FontAtlas, ch: char, u: f32, v: f32) -> u8 {
        let g = atlas.glyphs[FontAtlas::index_of(ch)];
        let x = ((g.uv[0] + u * (g.uv[2] - g.uv[0])) * atlas.width as f32) as u32;
        let y = ((g.uv[1] + v * (g.uv[3] - g.uv[1])) * atlas.height as f32) as u32;
        atlas.pixels[(y * atlas.width + x) as usize]
    }

    #[test]
    fn distance_transform_matches_brute_force() {
        let (w, h) = (9, 7);
        let features = [(1, 1), (7, 2), (4, 6)];
        let mut grid = vec![FAR; w * h];
        for &(x, y) in &features {
            grid[y * w + x] = 0.0;
        }
        distance_transform(&mut grid, w, h);
        for y in 0..h {
            for x in 0..w {
                let expected = features
                    .iter()
                    .map(|&(fx, fy)| {
                        let (dx, dy) = (x as f64 - fx as f64, y as f64 - fy as f64);
                        dx * dx + dy * dy
                    })
                    .fold(f64::INFINITY, f64::min);
                assert_eq!(grid[y * w + x], expected, "({x}, {y})");
            }
        }
    }

    #[test]
    fn atlas_holds_inside_and_outside_distances() {
        let atlas = FontAtlas::new();
        assert_eq!(atlas.width, ATLAS_WIDTH);
        assert!(atlas.height <= 512, "atlas grew to {} rows", atlas.height);
        // The stem of an `l` is inside, the padding far outside.
        let deepest = (1..20)
            .flat_map(|i| (1..20).map(move |j| (i as f32 / 20.0, j as f32 / 20.0)))
            .map(|(u, v)| texel(&atlas, 'l', u, v))
            .max()
            .unwrap_or(0);
        assert!(deepest > 136, "deepest inside value {deepest}");
        assert_eq!(texel(&atlas, 'l', 0.0, 0.0), 0);
        // `O` is hollow.
        assert!(texel(&atlas, 'O', 0.5, 0.5) < 128);
        // No ink for spaces, but an advance.
        assert!(!atlas.inked[FontAtlas::index_of(' ')]);
        assert!(atlas.advances[FontAtlas::index_of(' ')] > 0.0);
    }

    #[test]
    fn labels_center_on_their_anchor() {
        let atlas = FontAtlas::new();
        let mut glyphs = Vec::new();
        atlas.layout("Ti1", &mut glyphs);
        assert_eq!(glyphs.len(), 3);
        // A monospace font: the middle glyph's pen sits half an advance left.
        let advance = atlas.advances[FontAtlas::index_of('T')];
        assert!((glyphs[1].offset[0] + 0.5 * advance).abs() < 1e-5);
        assert!(glyphs.iter().all(|g| (g.offset[1] + atlas.middle).abs() < 1e-6));
        // Unknown characters fall back to `?`; spaces only advance.
        glyphs.clear();
        atlas.layout("中 b", &mut glyphs);
        assert_eq!(glyphs[0].glyph as usize, FontAtlas::index_of('?'));
        assert_eq!(glyphs.len(), 2);
        // Units and angles have their own glyphs, with ink, in the font.
        let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).unwrap();
        for ch in EXTRA {
            assert_ne!(font.glyph_id(ch).0, 0, "the font lacks {ch}");
            let index = FontAtlas::index_of(ch);
            assert_ne!(index, FontAtlas::index_of('?'), "{ch}");
            assert!(atlas.inked[index], "{ch} has no ink");
        }
    }
}
