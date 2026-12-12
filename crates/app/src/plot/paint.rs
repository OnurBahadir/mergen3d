//! What vector images of the 3D scene need beyond plots (Phase 9b): shapes
//! with Bézier outlines, gradient fills, translucent fills, dashed strokes,
//! embedded images and text with a halo. [`SceneCanvas`] is implemented by
//! the SVG and PDF canvases.

use anyhow::Result;

use super::{Canvas, Color};

/// A segment of a path, in canvas units (y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathOp {
    Move([f32; 2]),
    Line([f32; 2]),
    /// Two control points and the end.
    Cubic([f32; 2], [f32; 2], [f32; 2]),
    Close,
}

/// The outline of a filled or stroked shape, in canvas units (y down).
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Circle {
        center: [f32; 2],
        radius: f32,
    },
    /// Semi-axes, the first turned by `angle` radians from +x toward +y.
    Ellipse {
        center: [f32; 2],
        axes: [f32; 2],
        angle: f32,
    },
    /// Straight segments, closed when `closed`.
    Poly {
        points: Vec<[f32; 2]>,
        closed: bool,
    },
    Path(Vec<PathOp>),
}

/// An affine map of the plane: x' = a x + c y + e, y' = b x + d y + f, as
/// `[a, b, c, d, e, f]` (SVG's `matrix`).
pub type Affine = [f32; 6];

pub fn apply([a, b, c, d, e, f]: Affine, [x, y]: [f32; 2]) -> [f32; 2] {
    [a * x + c * y + e, b * x + d * y + f]
}

/// The inverse map; `None` if it flattens the plane.
pub fn invert([a, b, c, d, e, f]: Affine) -> Option<Affine> {
    let det = a * d - b * c;
    if det.abs() < 1e-12 || !det.is_finite() {
        return None;
    }
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    Some([ia, ib, ic, id, -(ia * e + ic * f), -(ib * e + id * f)])
}

/// Bézier circle constant: quarter arcs within 0.03 % of the radius.
const KAPPA: f32 = 0.552_284_8;

impl Shape {
    /// The map of the unit circle onto this circle or ellipse.
    pub fn unit_frame(&self) -> Option<Affine> {
        match *self {
            Shape::Circle { center, radius } => {
                Some([radius, 0.0, 0.0, radius, center[0], center[1]])
            }
            Shape::Ellipse { center, axes, angle } => {
                let (s, c) = angle.sin_cos();
                Some([c * axes[0], s * axes[0], -s * axes[1], c * axes[1], center[0], center[1]])
            }
            _ => None,
        }
    }

    /// The outline as moves, lines and cubic Béziers.
    pub fn ops(&self) -> Vec<PathOp> {
        match self {
            Shape::Circle { .. } | Shape::Ellipse { .. } => {
                let frame = self.unit_frame().expect("round shapes have a frame");
                let p = |x: f32, y: f32| apply(frame, [x, y]);
                let k = KAPPA;
                vec![
                    PathOp::Move(p(1.0, 0.0)),
                    PathOp::Cubic(p(1.0, k), p(k, 1.0), p(0.0, 1.0)),
                    PathOp::Cubic(p(-k, 1.0), p(-1.0, k), p(-1.0, 0.0)),
                    PathOp::Cubic(p(-1.0, -k), p(-k, -1.0), p(0.0, -1.0)),
                    PathOp::Cubic(p(k, -1.0), p(1.0, -k), p(1.0, 0.0)),
                    PathOp::Close,
                ]
            }
            Shape::Poly { points, closed } => {
                let mut ops: Vec<PathOp> = points
                    .iter()
                    .enumerate()
                    .map(|(i, &p)| if i == 0 { PathOp::Move(p) } else { PathOp::Line(p) })
                    .collect();
                if *closed && !ops.is_empty() {
                    ops.push(PathOp::Close);
                }
                ops
            }
            Shape::Path(ops) => ops.clone(),
        }
    }

    /// The shape mapped by `map`.
    pub fn mapped(&self, map: Affine) -> Shape {
        let ops = self.ops();
        let f = |p: [f32; 2]| apply(map, p);
        Shape::Path(
            ops.into_iter()
                .map(|op| match op {
                    PathOp::Move(p) => PathOp::Move(f(p)),
                    PathOp::Line(p) => PathOp::Line(f(p)),
                    PathOp::Cubic(a, b, c) => PathOp::Cubic(f(a), f(b), f(c)),
                    PathOp::Close => PathOp::Close,
                })
                .collect(),
        )
    }
}

/// A color ramp for gradient fills, in its own space: a radial ramp runs
/// from `focus` (offset 0) to the unit circle around the origin (offset 1);
/// a linear one along y from −1 (offset 0) to 1 (offset 1). Both continue
/// with their end colors beyond.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    /// Offsets from 0 to 1, rising, with opaque colors.
    pub stops: Vec<(f32, [u8; 3])>,
    pub radial: Option<[f32; 2]>,
}

/// How a shape's outline is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: Color,
    /// Dash and gap lengths, and how far into the pattern the line starts.
    pub dash: Option<[f32; 3]>,
    /// Round ends (butt ends otherwise).
    pub round: bool,
}

impl Stroke {
    pub fn solid(width: f32, color: Color) -> Self {
        Self { width, color, dash: None, round: true }
    }
}

/// Drawing beyond plots, for vector images of the scene.
pub trait SceneCanvas: Canvas {
    /// Registers a ramp; the number names it in [`SceneCanvas::fill_ramp`].
    fn add_ramp(&mut self, ramp: &Ramp) -> usize;
    /// Fills a shape with a color (its alpha is the opacity), then strokes
    /// its outline if asked.
    fn fill(&mut self, shape: &Shape, color: Color, stroke: Option<&Stroke>);
    /// Fills a shape with a ramp whose space `frame` maps onto the canvas,
    /// then strokes its outline if asked.
    fn fill_ramp(&mut self, shape: &Shape, ramp: usize, frame: Affine, stroke: Option<&Stroke>);
    /// Draws a shape's outline only.
    fn stroke(&mut self, shape: &Shape, stroke: &Stroke);
    /// Stretches an image (straight-alpha sRGB, rows from the top) over a
    /// rectangle.
    fn image(&mut self, min: [f32; 2], max: [f32; 2], size: [u32; 2], rgba: &[u8]) -> Result<()>;
    /// Text centered on `anchor`, over a halo `halo` units wide around the
    /// letters in `halo_color` (none if the width is 0).
    fn halo_text(
        &mut self,
        anchor: [f32; 2],
        text: &str,
        size: f32,
        color: Color,
        halo: f32,
        halo_color: Color,
    );
}

/// Straight-alpha RGBA to PNG bytes.
pub fn png_bytes(size: [u32; 2], rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = ::png::Encoder::new(&mut out, size[0], size[1]);
    encoder.set_color(::png::ColorType::Rgba);
    encoder.set_depth(::png::BitDepth::Eight);
    encoder.set_compression(::png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()?;
    Ok(out)
}

/// Standard base64 with padding.
pub fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn affine_maps_invert() {
        let map = [2.0, 0.5, -1.0, 3.0, 4.0, -2.0];
        let inverse = invert(map).unwrap();
        let p = apply(inverse, apply(map, [1.5, -0.25]));
        assert!((p[0] - 1.5).abs() < 1e-5 && (p[1] + 0.25).abs() < 1e-5);
        assert!(invert([1.0, 2.0, 2.0, 4.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn circles_stay_on_their_radius() {
        let circle = Shape::Circle { center: [10.0, 20.0], radius: 5.0 };
        // Bézier midpoints lie within 0.03 % of the radius.
        let mut last = [0.0; 2];
        for op in circle.ops() {
            match op {
                PathOp::Move(p) => last = p,
                PathOp::Cubic(a, b, c) => {
                    let mid = |i: usize| (last[i] + 3.0 * a[i] + 3.0 * b[i] + c[i]) / 8.0;
                    let r = ((mid(0) - 10.0).powi(2) + (mid(1) - 20.0).powi(2)).sqrt();
                    assert!((r - 5.0).abs() < 5.0 * 3e-4, "{r}");
                    last = c;
                }
                _ => {}
            }
        }
    }
}
