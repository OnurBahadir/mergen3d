//! Slices through volumetric data: planes set up in the Slices window, the
//! values sampled over each, drawn in the 3D view and on the 2D map.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use glam::{DVec3, Vec3};
use mergen3d_core::display::Boundary;
use mergen3d_core::{Lattice, Quantity, Structure, Volume};
use mergen3d_geometry::{
    ContourSegment, FractionalPlane, SliceFrame, contour_segments, in_plane_direction,
};
use mergen3d_render::{ColorMap, MAX_SLICE_CORNERS, SliceSpec, SliceStyle};
use rayon::prelude::*;

use crate::cli::SliceArgs;
use crate::isosurfaces::{FieldChoice, Gradient, color_range, field_named, spin_pair};

/// Samples along a side of a slice at most.
pub const MAX_SAMPLES: usize = 2048;

/// Samples of one slice at most.
const MAX_TOTAL_SAMPLES: usize = 4 << 20;

/// Sample spacing as a share of the grid's finest spacing.
const SPACING: f64 = 0.75;

/// Contour lines of a new slice.
pub const DEFAULT_CONTOURS: u32 = 8;

/// Contour line color of a new slice: dark, partly transparent.
pub const DEFAULT_CONTOUR_COLOR: [u8; 4] = [16, 16, 20, 150];

/// Lowest end of a logarithmic range, as a share of its highest.
const LOG_SPAN: f32 = 1e-4;

/// How a slice's plane is given.
#[derive(Clone, Debug, PartialEq)]
pub enum SlicePlane {
    /// The lattice plane (h k l) `offset` spacings from the origin
    /// (h x + k y + l z = offset in fractional coordinates).
    Lattice { hkl: [i32; 3], offset: f64 },
    /// The plane through three atoms, by position (Å), named after them.
    /// The map's horizontal axis runs from the first to the second.
    Atoms { points: [DVec3; 3], labels: [String; 3] },
}

impl SlicePlane {
    /// `(1 1 0) · 0.5` or `Ti1 – O1 – O2`.
    pub fn name(&self) -> String {
        match self {
            Self::Lattice { hkl: [h, k, l], offset } => format!("({h} {k} {l}) · {offset}"),
            Self::Atoms { labels, .. } => labels.join(" – "),
        }
    }
}

/// One slice as the user set it up.
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub plane: SlicePlane,
    pub field: FieldChoice,
    pub gradient: Gradient,
    /// Values at the ends of the color scale.
    pub range: [f32; 2],
    pub logarithmic: bool,
    /// Contour lines between the range's ends, evenly spaced in the scale.
    pub contours: u32,
    /// sRGB color and opacity of the contour lines.
    pub contour_color: [u8; 4],
    pub opacity: f32,
    pub visible: bool,
}

impl Slice {
    /// A slice of `field` through `plane`, colored to fit its values once
    /// sampled (see [`fit`](Self::fit)).
    pub fn new(plane: SlicePlane, field: FieldChoice) -> Self {
        Self {
            plane,
            field,
            gradient: Gradient::Heat,
            range: [0.0, 1.0],
            logarithmic: false,
            contours: DEFAULT_CONTOURS,
            contour_color: DEFAULT_CONTOUR_COLOR,
            opacity: 1.0,
            visible: true,
        }
    }

    /// Chooses the color scale for the values sampled: blue–white–red
    /// around zero for signed values, a logarithmic heat scale for
    /// densities spanning decades, a linear one otherwise.
    pub fn fit(&mut self, samples: &SliceSamples) {
        let (min, max) = (samples.min, samples.max);
        let top = min.abs().max(max.abs());
        let signed = min < 0.0 && -min >= 0.05 * top;
        (self.gradient, self.logarithmic) = if signed {
            (Gradient::Diverging, false)
        } else if samples.quantity == Quantity::Potential {
            (Gradient::Spectrum, false)
        } else if matches!(samples.quantity, Quantity::ChargeDensity | Quantity::Other)
            && max > 0.0
            && min < 0.01 * max
        {
            (Gradient::Heat, true)
        } else {
            (Gradient::Heat, false)
        };
        self.fit_range(samples);
    }

    /// Sets the range to the values sampled, keeping the scale.
    pub fn fit_range(&mut self, samples: &SliceSamples) {
        self.range = fitted_range(samples.min, samples.max, self.logarithmic, self.gradient);
    }

    /// Where `value` lies in the color scale: 0 at the low end, 1 at the
    /// high end (beyond them outside the range).
    pub fn position(&self, value: f32) -> f32 {
        scale_position(value, self.range, self.logarithmic)
    }

    /// Values of the contour lines, from low to high.
    pub fn contour_levels(&self) -> Vec<f32> {
        contour_levels(self.range, self.logarithmic, self.contours)
    }

    /// How the renderer colors the slice.
    pub fn draw_style(&self) -> SliceStyle {
        SliceStyle {
            color_map: ColorMap { range: self.range, colors: self.gradient.colors() },
            logarithmic: self.logarithmic,
            opacity: self.opacity,
            contours: self.contours,
            contour_color: self.contour_color,
        }
    }
}

/// A range over `[min, max]` for a scale: logarithmic ranges start no
/// lower than [`LOG_SPAN`] of their end, and blue–white–red ones are
/// centered on zero.
pub fn fitted_range(min: f32, max: f32, logarithmic: bool, gradient: Gradient) -> [f32; 2] {
    if !(min.is_finite() && max.is_finite()) {
        return [0.0, 1.0];
    }
    if logarithmic {
        let hi = max.max(f32::MIN_POSITIVE * 1e6);
        let lo = min.max(hi * LOG_SPAN);
        if hi > lo { [lo, hi] } else { [hi * 0.5, hi] }
    } else {
        color_range(gradient, [min, max])
    }
}

/// Where `value` lies in a linear or logarithmic scale over `range`: 0 at
/// its low end, 1 at its high end.
pub fn scale_position(value: f32, [lo, hi]: [f32; 2], logarithmic: bool) -> f32 {
    let s = |v: f32| if logarithmic { v.max(1e-30).ln() } else { v };
    let (a, b) = (s(lo), s(hi));
    if b > a { (s(value) - a) / (b - a) } else { 0.5 }
}

/// `count` values evenly spaced in the scale strictly between the range's
/// ends.
pub fn contour_levels([lo, hi]: [f32; 2], logarithmic: bool, count: u32) -> Vec<f32> {
    let n = count as f32 + 1.0;
    (1..=count)
        .map(|i| {
            let t = i as f32 / n;
            if logarithmic {
                let (a, b) = (lo.max(1e-30).ln(), hi.max(1e-30).ln());
                (a + t * (b - a)).exp()
            } else {
                lo + t * (hi - lo)
            }
        })
        .collect()
}

/// Where slices are cut: a box of fractional coordinates of a lattice (a
/// crystal's boundary, or a molecule's grid box) whose origin lies at
/// `origin`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub lattice: Lattice,
    pub origin: DVec3,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

/// A slice's plane cut to the region.
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub plane: FractionalPlane,
    /// The polygon, Å.
    pub corners: Vec<DVec3>,
    pub frame: SliceFrame,
}

impl Region {
    /// The boundary of a crystal, or the grid's box of a structure without
    /// a cell (whose (h k l) then refer to the box's edges).
    pub fn new(volume: &Volume, lattice: Option<&Lattice>, boundary: &Boundary) -> Option<Self> {
        match lattice {
            Some(&lattice) => {
                Some(Self { lattice, origin: DVec3::ZERO, min: boundary.min, max: boundary.max })
            }
            None => {
                let [a, b, c] = volume.edges;
                let lattice = Lattice::new(a, b, c).ok()?;
                Some(Self { lattice, origin: volume.origin, min: [0.0; 3], max: [1.0; 3] })
            }
        }
    }

    /// The plane in the lattice's fractional coordinates.
    pub fn fractional_plane(&self, plane: &SlicePlane) -> Option<FractionalPlane> {
        match plane {
            SlicePlane::Lattice { hkl, offset } => {
                (*hkl != [0; 3]).then(|| FractionalPlane::lattice(*hkl, *offset))
            }
            SlicePlane::Atoms { points, .. } => {
                FractionalPlane::through(&self.lattice, points.map(|p| p - self.origin))
            }
        }
    }

    /// The plane cut to the region, or `None` if it misses it.
    pub fn cut(&self, plane: &SlicePlane) -> Option<Cut> {
        let fractional = self.fractional_plane(plane)?;
        let corners: Vec<DVec3> = fractional
            .polygon(&self.lattice, self.min, self.max)
            .into_iter()
            .map(|p| p + self.origin)
            .collect();
        let direction = match plane {
            SlicePlane::Lattice { hkl, .. } => in_plane_direction(&self.lattice, *hkl),
            SlicePlane::Atoms { points, .. } => points[1] - points[0],
        };
        let frame = SliceFrame::new(&corners, fractional.normal(&self.lattice), direction)?;
        Some(Cut { plane: fractional, corners, frame })
    }
}

/// A slice's values on a grid of points over its frame.
#[derive(Clone, Debug)]
pub struct SliceSamples {
    /// What was sampled, to tell when to sample again.
    volume: Arc<Volume>,
    field: FieldChoice,
    plane: SlicePlane,
    region: Region,
    pub quantity: Quantity,
    pub cut: Cut,
    /// Points along u and v.
    pub counts: [usize; 2],
    /// Values, along u fastest, from v = 0 up.
    pub values: Vec<f32>,
    /// Points inside the polygon.
    pub inside: Vec<bool>,
    /// Lowest and highest value inside.
    pub min: f32,
    pub max: f32,
}

impl SliceSamples {
    /// Samples `field` of `volume` over `plane` cut to `region`, about
    /// [`SPACING`] grid spacings apart; `None` if the plane misses the
    /// region or the field does not exist.
    pub fn new(
        volume: &Arc<Volume>,
        field: FieldChoice,
        region: &Region,
        plane: &SlicePlane,
    ) -> Option<Self> {
        let reader = FieldReader::new(volume, field)?;
        let cut = region.cut(plane)?;
        let frame = &cut.frame;
        let finest = volume.steps().iter().map(|s| s.length()).fold(f64::INFINITY, f64::min);
        let mut spacing = SPACING * finest;
        let mut counts = frame.sample_counts(spacing, MAX_SAMPLES);
        while counts[0] * counts[1] > MAX_TOTAL_SAMPLES {
            spacing *= 1.25;
            counts = frame.sample_counts(spacing, MAX_SAMPLES);
        }
        let [nu, nv] = counts;
        let tolerance = 1e-6 * frame.size[0].max(frame.size[1]);
        let (values, inside): (Vec<f32>, Vec<bool>) = (0..nu * nv)
            .into_par_iter()
            .map(|k| {
                let st = frame.sample_coordinates(counts, [k % nu, k / nu]);
                (reader.at(frame.point(st)), frame.contains(st, tolerance))
            })
            .unzip();
        let (min, max) = values
            .iter()
            .zip(&inside)
            .filter(|&(v, &i)| i && v.is_finite())
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), (&v, _)| (lo.min(v), hi.max(v)));
        let (min, max) = if min <= max { (min, max) } else { (0.0, 0.0) };
        Some(Self {
            volume: volume.clone(),
            field,
            plane: plane.clone(),
            region: *region,
            quantity: volume.quantity,
            cut,
            counts,
            values,
            inside,
            min,
            max,
        })
    }

    /// Whether these are the samples of `field` of `volume` over `plane`
    /// cut to `region`.
    pub fn is_of(
        &self,
        volume: &Arc<Volume>,
        field: FieldChoice,
        region: &Region,
        plane: &SlicePlane,
    ) -> bool {
        Arc::ptr_eq(&self.volume, volume)
            && self.field == field
            && self.region == *region
            && self.plane == *plane
    }

    pub fn frame(&self) -> &SliceFrame {
        &self.cut.frame
    }

    /// Distance between neighbouring samples along u and v, Å.
    pub fn spacing(&self) -> [f64; 2] {
        let f = self.frame();
        [0, 1].map(|a| f.size[a] / (self.counts[a] - 1) as f64)
    }

    /// The value at `(s, t)` Å along u and v, interpolated between the
    /// samples; `None` outside the polygon.
    pub fn value_at(&self, st: [f64; 2]) -> Option<f32> {
        let frame = self.frame();
        if !frame.contains(st, 1e-6 * frame.size[0].max(frame.size[1])) {
            return None;
        }
        Some(self.interpolated(st))
    }

    /// The samples interpolated bilinearly at `(s, t)` Å, clamped to the
    /// rectangle.
    fn interpolated(&self, [s, t]: [f64; 2]) -> f32 {
        let [nu, nv] = self.counts;
        let [du, dv] = self.spacing();
        let gx = (s / du).clamp(0.0, (nu - 1) as f64);
        let gy = (t / dv).clamp(0.0, (nv - 1) as f64);
        let (i, j) = ((gx as usize).min(nu - 2), (gy as usize).min(nv - 2));
        let (fx, fy) = ((gx - i as f64) as f32, (gy - j as f64) as f32);
        let at = |i: usize, j: usize| self.values[i + nu * j];
        let low = at(i, j) + fx * (at(i + 1, j) - at(i, j));
        let high = at(i, j + 1) + fx * (at(i + 1, j + 1) - at(i, j + 1));
        low + fy * (high - low)
    }

    /// Fractional coordinates of a point (Å) in the region's lattice: the
    /// crystal's, or the grid's box for a structure without a cell.
    pub fn fractional(&self, p: DVec3) -> DVec3 {
        self.region.lattice.to_fractional(p - self.region.origin)
    }

    /// The value of the volume itself at a point, Å.
    pub fn volume_value(&self, p: DVec3) -> Option<f32> {
        Some(FieldReader::new(&self.volume, self.field)?.at(p))
    }

    /// Values of the volume along the line from `a` to `b` (Å along u and
    /// v), at `n` points: (distance from `a`, value).
    pub fn profile(&self, a: [f64; 2], b: [f64; 2], n: usize) -> Vec<(f64, f32)> {
        let Some(reader) = FieldReader::new(&self.volume, self.field) else {
            return Vec::new();
        };
        let (pa, pb) = (self.frame().point(a), self.frame().point(b));
        let length = pa.distance(pb);
        let n = n.max(2);
        (0..n)
            .map(|k| {
                let t = k as f64 / (n - 1) as f64;
                (t * length, reader.at(pa.lerp(pb, t)))
            })
            .collect()
    }

    /// Contour lines at `levels`, in grid coordinates, inside the polygon.
    pub fn contours(&self, levels: &[f32]) -> Vec<(usize, Vec<ContourSegment>)> {
        levels
            .iter()
            .enumerate()
            .map(|(k, &level)| {
                (k, contour_segments(&self.values, self.counts, level, Some(&self.inside)))
            })
            .collect()
    }

    /// What the renderer draws, or `None` for a polygon it cannot take.
    pub fn draw_spec<'a>(&'a self, corners: &'a [Vec3], slice: &Slice) -> Option<SliceSpec<'a>> {
        if corners.len() > MAX_SLICE_CORNERS {
            return None;
        }
        let f = self.frame();
        Some(SliceSpec {
            corners,
            origin: f.origin.as_vec3(),
            sides: [(f.u * f.size[0]).as_vec3(), (f.v * f.size[1]).as_vec3()],
            counts: self.counts,
            values: &self.values,
            style: slice.draw_style(),
        })
    }

    /// The map's pixels for `slice`, one per sample: sRGB with opacity,
    /// rows from the top (highest v) down; clear outside the polygon.
    pub fn pixels(&self, slice: &Slice) -> Vec<[u8; 4]> {
        let [nu, nv] = self.counts;
        let colors = slice.gradient.colors();
        (0..nu * nv)
            .into_par_iter()
            .map(|k| {
                let (i, row) = (k % nu, k / nu);
                let index = i + nu * (nv - 1 - row);
                if !self.inside[index] {
                    return [0; 4];
                }
                let t = slice.position(self.values[index]).clamp(0.0, 1.0);
                let [r, g, b, _] = colors[(t * 255.0).round() as usize].to_le_bytes();
                [r, g, b, 255]
            })
            .collect()
    }

    /// The map as an image `scale` times the samples in size, with its
    /// contour lines: values interpolated between the samples, clear
    /// outside the polygon.
    pub fn image(&self, slice: &Slice, scale: usize) -> image::RgbaImage {
        let scale = scale.max(1);
        let [nu, nv] = self.counts;
        let (w, h) = ((nu - 1) * scale + 1, (nv - 1) * scale + 1);
        let [du, dv] = self.spacing();
        let colors = slice.gradient.colors();
        let mut pixels: Vec<[u8; 4]> = (0..w * h)
            .into_par_iter()
            .map(|k| {
                let (x, row) = (k % w, k / w);
                let y = h - 1 - row;
                let st = [x as f64 / scale as f64 * du, y as f64 / scale as f64 * dv];
                match self.value_at(st) {
                    Some(v) => {
                        let t = slice.position(v).clamp(0.0, 1.0);
                        let [r, g, b, _] = colors[(t * 255.0).round() as usize].to_le_bytes();
                        [r, g, b, 255]
                    }
                    None => [0; 4],
                }
            })
            .collect();
        // Line coverage per pixel, the most of any segment, so joints are
        // not drawn twice; then blended once.
        let width = (1.5 * (scale as f32).sqrt()).max(1.2);
        let mut coverage = vec![0.0f32; w * h];
        for (_, segments) in self.contours(&slice.contour_levels()) {
            for [a, b] in segments {
                // Sample coordinates to pixels, y down.
                let to_px =
                    |p: [f32; 2]| [p[0] * scale as f32, (h - 1) as f32 - p[1] * scale as f32];
                cover_segment(&mut coverage, [w, h], to_px(a), to_px(b), width);
            }
        }
        let [cr, cg, cb, ca] = slice.contour_color.map(f32::from);
        for (pixel, &c) in pixels.iter_mut().zip(&coverage) {
            let c = c * ca / 255.0;
            if c > 0.0 && pixel[3] > 0 {
                for (channel, line) in pixel.iter_mut().zip([cr, cg, cb]) {
                    *channel =
                        (f32::from(*channel) + c * (line - f32::from(*channel))).round() as u8;
                }
            }
        }
        let bytes: Vec<u8> = pixels.into_iter().flatten().collect();
        image::RgbaImage::from_raw(w as u32, h as u32, bytes).expect("one pixel per sample")
    }

    /// The samples as text: a header of `#` lines, then one row of values
    /// per line along u, from v = 0 up, NaN outside the polygon (the
    /// "matrix" layout plotting programs read).
    pub fn text(&self, slice: &Slice, field_name: &str) -> String {
        let f = self.frame();
        let [nu, nv] = self.counts;
        let [du, dv] = self.spacing();
        let v3 = |v: DVec3| format!("{:.6} {:.6} {:.6}", v.x, v.y, v.z);
        let mut out = String::new();
        let _ = writeln!(
            out,
            "# MERGEN3D slice {} of {field_name} ({})",
            slice.plane.name(),
            self.quantity.unit()
        );
        let _ = writeln!(out, "# origin (Å): {}", v3(f.origin));
        let _ = writeln!(out, "# u (unit vector): {}", v3(f.u));
        let _ = writeln!(out, "# v (unit vector): {}", v3(f.v));
        let _ =
            writeln!(out, "# {nu} × {nv} samples, {du:.6} Å apart along u and {dv:.6} Å along v");
        let _ = writeln!(out, "# point (i, j) lies at origin + i·{du:.6}·u + j·{dv:.6}·v");
        let _ = writeln!(out, "# one line per j (from 0), one column per i; NaN outside the slice");
        for j in 0..nv {
            let row: Vec<String> = (0..nu)
                .map(|i| {
                    let k = i + nu * j;
                    if self.inside[k] { format!("{:.6e}", self.values[k]) } else { "NaN".into() }
                })
                .collect();
            out.push_str(&row.join(" "));
            out.push('\n');
        }
        out
    }
}

/// Values of one field of a volume at Cartesian points.
struct FieldReader<'a> {
    volume: &'a Volume,
    inverse: glam::DMat3,
    /// Fields added with weights: one for a stored field, total and
    /// magnetization for a spin channel.
    terms: Vec<(usize, f32)>,
}

impl<'a> FieldReader<'a> {
    fn new(volume: &'a Volume, field: FieldChoice) -> Option<Self> {
        let terms = match field {
            FieldChoice::Stored(i) => {
                if i >= volume.fields.len() {
                    return None;
                }
                vec![(i, 1.0)]
            }
            FieldChoice::SpinUp | FieldChoice::SpinDown => {
                let (total, magnetization) = spin_pair(volume)?;
                let sign = if field == FieldChoice::SpinUp { 0.5 } else { -0.5 };
                vec![(total, 0.5), (magnetization, sign)]
            }
        };
        Some(Self { volume, inverse: volume.matrix().inverse(), terms })
    }

    fn at(&self, p: DVec3) -> f32 {
        let fractional = self.inverse * (p - self.volume.origin);
        self.terms
            .iter()
            .map(|&(field, weight)| weight * self.volume.sample(field, fractional))
            .sum()
    }
}

/// Marks how much of each pixel (rows from the top) an antialiased segment
/// `width` pixels wide covers, keeping the most.
fn cover_segment(coverage: &mut [f32], [w, h]: [usize; 2], a: [f32; 2], b: [f32; 2], width: f32) {
    let reach = 0.5 * width + 1.0;
    let x0 = (a[0].min(b[0]) - reach).floor().max(0.0) as usize;
    let x1 = ((a[0].max(b[0]) + reach).ceil().max(0.0) as usize).min(w.saturating_sub(1));
    let y0 = (a[1].min(b[1]) - reach).floor().max(0.0) as usize;
    let y1 = ((a[1].max(b[1]) + reach).ceil().max(0.0) as usize).min(h.saturating_sub(1));
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length2 = dx * dx + dy * dy;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (px, py) = (x as f32, y as f32);
            let t = if length2 > 0.0 {
                (((px - a[0]) * dx + (py - a[1]) * dy) / length2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance = (a[0] + t * dx - px).hypot(a[1] + t * dy - py);
            let c = (0.5 * width + 0.5 - distance).clamp(0.0, 1.0);
            let cell = &mut coverage[x + w * y];
            *cell = cell.max(c);
        }
    }
}

/// A slice with its samples (`None`: it misses the boundary).
pub type SampledSlice = (Slice, Option<Arc<SliceSamples>>);

/// The slices the command line asks for, of `field` unless it names
/// another, colored to fit their values unless it says how.
pub fn from_args(
    args: &SliceArgs,
    volume: &Arc<Volume>,
    structure: &Structure,
    region: &Region,
    field: FieldChoice,
) -> Result<Vec<SampledSlice>> {
    let field = match &args.field {
        Some(name) => field_named(volume, name)
            .with_context(|| format!("--slice-field: the data has no field {name:?}"))?,
        None => field,
    };
    if let (Some(true), Some((lo, _))) = (args.logarithmic, args.range)
        && lo <= 0.0
    {
        bail!("--slice-range: a logarithmic scale needs LO > 0");
    }
    let mut planes = Vec::new();
    for &(hkl, at) in &args.planes {
        let middle =
            (0..3).map(|a| f64::from(hkl[a]) * 0.5 * (region.min[a] + region.max[a])).sum();
        planes.push(SlicePlane::Lattice { hkl, offset: at.unwrap_or(middle) });
    }
    let n = structure.atoms.len();
    for atoms in &args.atoms {
        if let Some(bad) = atoms.iter().find(|&&a| a > n) {
            bail!("--slice-atoms: there is no atom {bad} (the structure has {n})");
        }
        let points = atoms.map(|a| structure.atoms.positions()[a - 1]);
        let labels = atoms.map(|a| {
            let site = structure.atoms.sites()[a - 1] as usize;
            structure.sites.get(site).map_or_else(|| format!("#{a}"), |s| s.label.clone())
        });
        let plane = SlicePlane::Atoms { points, labels };
        if region.fractional_plane(&plane).is_none() {
            bail!(
                "--slice-atoms {}: the atoms lie on one line",
                atoms.map(|a| a.to_string()).join(",")
            );
        }
        planes.push(plane);
    }
    Ok(planes
        .into_iter()
        .map(|plane| {
            let samples = SliceSamples::new(volume, field, region, &plane).map(Arc::new);
            let mut slice = Slice::new(plane, field);
            if let Some(samples) = &samples {
                slice.fit(samples);
            }
            if args.gradient.is_some() || args.logarithmic.is_some() {
                slice.gradient = args.gradient.unwrap_or(slice.gradient);
                slice.logarithmic = args.logarithmic.unwrap_or(slice.logarithmic);
                if let Some(samples) = &samples {
                    slice.fit_range(samples);
                }
            }
            if let Some((lo, hi)) = args.range {
                slice.range = [lo, hi];
            }
            slice.contours = args.contours.unwrap_or(slice.contours);
            slice.opacity = args.opacity.unwrap_or(slice.opacity);
            (slice, samples)
        })
        .collect())
}

/// Writes the map of `samples` as a PNG at least about `min_side` pixels on
/// its longer side.
pub fn write_map_png(
    samples: &SliceSamples,
    slice: &Slice,
    path: &Path,
    min_side: usize,
) -> Result<()> {
    let longest = samples.counts[0].max(samples.counts[1]).max(2) - 1;
    let scale = min_side.div_ceil(longest).clamp(1, 8);
    let image = samples.image(slice, scale);
    image
        .save_with_format(path, image::ImageFormat::Png)
        .with_context(|| format!("writing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use mergen3d_core::demo::perovskite_density;

    use super::*;

    fn srtio3(n: usize, spin: bool) -> (Lattice, Arc<Volume>) {
        let (structure, volume) = perovskite_density(n, spin);
        (structure.lattice.unwrap(), Arc::new(volume))
    }

    #[test]
    fn scales_and_contours_are_evenly_spaced() {
        assert_eq!(contour_levels([0.0, 1.0], false, 3), vec![0.25, 0.5, 0.75]);
        let log = contour_levels([0.01, 100.0], true, 3);
        for (a, b) in log.iter().zip([0.1, 1.0, 10.0]) {
            assert!((a - b).abs() < 1e-4 * b, "{log:?}");
        }
        assert!(contour_levels([0.0, 1.0], false, 0).is_empty());
        assert!((scale_position(1.0, [0.1, 10.0], true) - 0.5).abs() < 1e-6);
        assert!((scale_position(0.25, [0.0, 1.0], false) - 0.25).abs() < 1e-6);
        assert_eq!(scale_position(3.0, [1.0, 1.0], false), 0.5);
        assert_eq!(fitted_range(-0.2, 1.0, false, Gradient::Diverging), [-1.0, 1.0]);
        assert_eq!(fitted_range(0.0, 2.0, true, Gradient::Heat), [2e-4, 2.0]);
        assert_eq!(fitted_range(f32::NAN, 2.0, true, Gradient::Heat), [0.0, 1.0]);
    }

    #[test]
    fn slices_sample_the_volume_over_the_boundary() {
        let (lattice, volume) = srtio3(40, true);
        let boundary = Boundary { min: [0.0; 3], max: [2.0, 1.0, 1.0] };
        let region = Region::new(&volume, Some(&lattice), &boundary).unwrap();
        // (0 0 2) at 1: the plane z = ½ through Ti and two oxygens.
        let plane = SlicePlane::Lattice { hkl: [0, 0, 2], offset: 1.0 };
        let samples = SliceSamples::new(&volume, FieldChoice::Stored(0), &region, &plane).unwrap();
        let a = f64::from(mergen3d_core::demo::SRTIO3_A);
        let size = samples.frame().size;
        assert!((size[0] - 2.0 * a).abs() < 1e-9 && (size[1] - a).abs() < 1e-9, "{size:?}");
        // Spaced by about ¾ of the grid's spacing.
        let [du, dv] = samples.spacing();
        assert!(du <= 0.76 * a / 40.0 && du > 0.6 * a / 40.0, "{du}");
        assert!((du - dv).abs() < 0.1 * du);
        assert!(samples.inside.iter().all(|&i| i));
        // The samples are the volume's values: Ti at (½, ½, ½) and the
        // next cell's at (3/2, ½, ½).
        for x in [0.5, 1.5] {
            let st = [x * a, 0.5 * a];
            let p = samples.frame().point(st);
            assert!((p.z - 0.5 * a).abs() < 1e-9);
            let expected = volume.sample(0, lattice.to_fractional(p).fract());
            let got = samples.value_at(st).unwrap();
            assert!((got - expected).abs() < 0.02 * expected, "{got} vs {expected}");
        }
        assert!(samples.max > 10.0 * samples.min && samples.min > 0.0);
        let mut slice = Slice::new(plane.clone(), FieldChoice::Stored(0));
        slice.fit(&samples);
        assert!(slice.logarithmic && slice.gradient == Gradient::Heat);
        assert_eq!(slice.range[1], samples.max);
        // The same request needs no new samples; another plane does.
        assert!(samples.is_of(&volume, FieldChoice::Stored(0), &region, &plane));
        let other = SlicePlane::Lattice { hkl: [0, 0, 2], offset: 0.5 };
        assert!(!samples.is_of(&volume, FieldChoice::Stored(0), &region, &other));
        // Spin channels add up to the total.
        let up = SliceSamples::new(&volume, FieldChoice::SpinUp, &region, &plane).unwrap();
        let down = SliceSamples::new(&volume, FieldChoice::SpinDown, &region, &plane).unwrap();
        for k in (0..samples.values.len()).step_by(97) {
            let sum = up.values[k] + down.values[k];
            assert!((sum - samples.values[k]).abs() < 1e-4 * samples.values[k].abs().max(1.0));
        }
        // The magnetization is signed: blue–white–red around zero.
        let m = SliceSamples::new(&volume, FieldChoice::Stored(1), &region, &plane).unwrap();
        let mut slice = Slice::new(plane, FieldChoice::Stored(1));
        slice.fit(&m);
        assert!(!slice.logarithmic && slice.gradient == Gradient::Diverging);
        assert_eq!(slice.range[0], -slice.range[1]);
        // Planes that miss the boundary, and fields that do not exist.
        let beyond = SlicePlane::Lattice { hkl: [0, 0, 1], offset: 3.0 };
        assert!(SliceSamples::new(&volume, FieldChoice::Stored(0), &region, &beyond).is_none());
        let missing = SlicePlane::Lattice { hkl: [0, 0, 1], offset: 0.5 };
        assert!(SliceSamples::new(&volume, FieldChoice::Stored(5), &region, &missing).is_none());
    }

    #[test]
    fn three_atoms_lay_out_the_map_from_the_first_to_the_second() {
        let (lattice, volume) = srtio3(24, false);
        let region = Region::new(&volume, Some(&lattice), &Boundary::default()).unwrap();
        let a = f64::from(mergen3d_core::demo::SRTIO3_A);
        // Sr at the origin, Ti at the body centre, O at (½, ½, 0): a
        // diagonal plane holding the Sr–Ti line.
        let points = [DVec3::ZERO, DVec3::splat(0.5 * a), DVec3::new(0.5 * a, 0.5 * a, 0.0)];
        let labels = ["Sr1".to_string(), "Ti1".into(), "O3".into()];
        let plane = SlicePlane::Atoms { points, labels };
        assert_eq!(plane.name(), "Sr1 – Ti1 – O3");
        let samples = SliceSamples::new(&volume, FieldChoice::Stored(0), &region, &plane).unwrap();
        let f = samples.frame();
        assert!((f.u - DVec3::ONE.normalize()).length() < 1e-9, "{}", f.u);
        for p in points {
            let st = f.coordinates(p);
            assert!(f.point(st).distance(p) < 1e-9, "{p} lies in the plane");
            assert!(f.contains(st, 1e-6));
        }
        // The (1 -1 0) diagonal plane of the cube is a rectangle a × a√2,
        // turned in the map's frame, whose u runs along the Sr–Ti line.
        let share =
            samples.inside.iter().filter(|&&i| i).count() as f64 / samples.inside.len() as f64;
        let expected = a * a * 2f64.sqrt() / (f.size[0] * f.size[1]);
        assert!((share - expected).abs() < 0.02, "{share} vs {expected}");
        // Densest at Ti, the profile from Sr to Ti dips between them.
        let profile = samples.profile(f.coordinates(points[0]), f.coordinates(points[1]), 51);
        assert_eq!(profile.len(), 51);
        assert!((profile[50].0 - 0.5 * a * 3f64.sqrt()).abs() < 1e-9);
        let (ends, middle) = (profile[0].1.min(profile[50].1), profile[25].1);
        assert!(middle < 0.1 * ends, "{middle} vs {ends}");
    }

    #[test]
    fn maps_draw_clear_outside_the_polygon_and_export() {
        let (lattice, volume) = srtio3(24, false);
        let region = Region::new(&volume, Some(&lattice), &Boundary::default()).unwrap();
        let plane = SlicePlane::Lattice { hkl: [1, 1, 1], offset: 1.0 };
        let samples = SliceSamples::new(&volume, FieldChoice::Stored(0), &region, &plane).unwrap();
        assert_eq!(samples.cut.corners.len(), 3);
        let inside = samples.inside.iter().filter(|&&i| i).count() as f64;
        // A triangle fills half its rectangle.
        let share = inside / samples.inside.len() as f64;
        assert!((share - 0.5).abs() < 0.05, "{share}");
        let mut slice = Slice::new(plane, FieldChoice::Stored(0));
        slice.fit(&samples);
        let pixels = samples.pixels(&slice);
        assert_eq!(pixels.len(), samples.values.len());
        let clear = pixels.iter().filter(|p| p[3] == 0).count() as f64;
        assert!((clear / pixels.len() as f64 - (1.0 - share)).abs() < 1e-9);
        // Contours lie inside the polygon.
        let contours = samples.contours(&slice.contour_levels());
        assert_eq!(contours.len(), DEFAULT_CONTOURS as usize);
        assert!(contours.iter().map(|(_, s)| s.len()).sum::<usize>() > 10);
        let image = samples.image(&slice, 3);
        assert_eq!(image.width() as usize, (samples.counts[0] - 1) * 3 + 1);
        // The triangle's apex is at the bottom middle: its corners are clear.
        assert_eq!(image.get_pixel(0, image.height() - 1)[3], 0);
        assert_eq!(image.get_pixel(image.width() / 2, image.height() / 2)[3], 255);
        let text = samples.text(&slice, "total");
        let rows: Vec<&str> = text.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(rows.len(), samples.counts[1]);
        assert_eq!(rows[0].split(' ').count(), samples.counts[0]);
        assert!(text.contains("NaN") && text.starts_with("# MERGEN3D slice (1 1 1) · 1 of total"));
        let dir = std::env::temp_dir().join(format!("mergen3d-map-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("map.png");
        write_map_png(&samples, &slice, &path, 200).unwrap();
        let back = image::open(&path).unwrap();
        assert!(back.width() >= 200);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn command_line_slices_take_planes_atoms_and_colors() {
        let (structure, volume) = perovskite_density(16, true);
        let lattice = structure.lattice.unwrap();
        let volume = Arc::new(volume);
        let boundary = Boundary { min: [0.0; 3], max: [1.0, 1.0, 2.0] };
        let region = Region::new(&volume, Some(&lattice), &boundary).unwrap();
        let args = SliceArgs {
            planes: vec![([0, 0, 1], None), ([1, 0, 0], Some(0.5))],
            atoms: vec![[1, 2, 5]],
            contours: Some(3),
            ..SliceArgs::default()
        };
        let slices =
            from_args(&args, &volume, &structure, &region, FieldChoice::Stored(0)).unwrap();
        assert_eq!(slices.len(), 3);
        // (0 0 1) through the middle of a boundary two cells high: z = 1.
        assert_eq!(slices[0].0.plane, SlicePlane::Lattice { hkl: [0, 0, 1], offset: 1.0 });
        assert_eq!(slices[1].0.plane, SlicePlane::Lattice { hkl: [1, 0, 0], offset: 0.5 });
        assert_eq!(slices[2].0.plane.name(), "Sr1 – Ti1 – O3");
        assert!(slices.iter().all(|(s, samples)| s.contours == 3 && samples.is_some()));
        assert!(slices[0].0.logarithmic, "densities get a logarithmic scale");
        // The command line's colors win; a named field is found.
        let args = SliceArgs {
            planes: vec![([0, 0, 1], None)],
            field: Some("magnetization".into()),
            gradient: Some(Gradient::Gray),
            logarithmic: Some(false),
            range: Some((-1.0, 2.0)),
            ..SliceArgs::default()
        };
        let slices =
            from_args(&args, &volume, &structure, &region, FieldChoice::Stored(0)).unwrap();
        let slice = &slices[0].0;
        assert_eq!(slice.field, FieldChoice::Stored(1));
        assert_eq!(
            (slice.gradient, slice.logarithmic, slice.range),
            (Gradient::Gray, false, [-1.0, 2.0])
        );
        for bad in [
            SliceArgs { field: Some("ELF".into()), ..SliceArgs::default() },
            SliceArgs { atoms: vec![[1, 2, 9]], ..SliceArgs::default() },
            SliceArgs { logarithmic: Some(true), range: Some((0.0, 1.0)), ..SliceArgs::default() },
        ] {
            assert!(from_args(&bad, &volume, &structure, &region, FieldChoice::Stored(0)).is_err());
        }
    }
}
