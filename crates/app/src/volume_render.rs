//! Volume rendering as the user sets it up: the field drawn, the transfer
//! function (colors from a gradient, opacities from control points over a
//! linear or logarithmic scale) and how dense the volume looks.

use anyhow::{Context as _, Result, bail};
use glam::{DVec3, Vec3};
use mergen3d_core::display::Boundary;
use mergen3d_core::{FieldStats, Quantity, Volume, quantile};
use mergen3d_render::{
    ColorMap, Renderer, VOLUME_BUDGET, VolumeFit, VolumeRenderGrid, VolumeRenderStyle,
};
use rayon::prelude::*;

use crate::cli::VolumeArgs;
use crate::isosurfaces::{FieldChoice, Gradient, color_range, field_named, fitted_values};

/// Optical depth across a mean cell edge where the opacity is 1 and the
/// density 1.
const DEPTH_PER_EDGE: f32 = 16.0;

/// Bars of the transfer function editor's histogram.
pub const HISTOGRAM_BINS: usize = 128;

/// Logarithmic ranges span at most this many decades by default.
const DEFAULT_DECADES: f32 = 4.0;

/// A point of the opacity curve: where in the scale (0 at the range's low
/// end, 1 at its high end) and how opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpacityPoint {
    pub at: f32,
    pub opacity: f32,
}

impl OpacityPoint {
    pub const fn new(at: f32, opacity: f32) -> Self {
        Self { at, opacity }
    }
}

/// Opacity curves to start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpacityShape {
    /// Clear at the low end, rising to the high end: densities.
    Ramp,
    /// Opaque at both ends, clear in the middle: signed values around 0.
    Valley,
    /// A band in the middle.
    Band,
    /// The same everywhere.
    Flat,
}

impl OpacityShape {
    pub const ALL: [Self; 4] = [Self::Ramp, Self::Valley, Self::Band, Self::Flat];

    pub fn name(self) -> &'static str {
        match self {
            Self::Ramp => "Ramp",
            Self::Valley => "Valley",
            Self::Band => "Band",
            Self::Flat => "Flat",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Ramp => "ramp",
            Self::Valley => "valley",
            Self::Band => "band",
            Self::Flat => "flat",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key().eq_ignore_ascii_case(name))
    }

    pub fn points(self) -> Vec<OpacityPoint> {
        let p = OpacityPoint::new;
        match self {
            Self::Ramp => vec![p(0.0, 0.0), p(0.3, 0.0), p(1.0, 0.85)],
            Self::Valley => vec![p(0.0, 0.85), p(0.4, 0.0), p(0.6, 0.0), p(1.0, 0.85)],
            Self::Band => vec![p(0.0, 0.0), p(0.4, 0.0), p(0.55, 0.7), p(0.7, 0.0), p(1.0, 0.0)],
            Self::Flat => vec![p(0.0, 0.3), p(1.0, 0.3)],
        }
    }
}

/// The Volume Rendering window's settings for one structure.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeRender {
    pub show: bool,
    pub field: FieldChoice,
    pub gradient: Gradient,
    pub logarithmic: bool,
    /// Values at the ends of the scale.
    pub range: [f32; 2],
    /// The opacity curve: sorted by `at`, the first at 0 and the last at 1.
    pub points: Vec<OpacityPoint>,
    /// How dense the volume looks, 0 to 1 (see [`DEPTH_PER_EDGE`]).
    pub density: f32,
}

impl Default for VolumeRender {
    fn default() -> Self {
        Self {
            show: false,
            field: FieldChoice::Stored(0),
            gradient: Gradient::Viridis,
            logarithmic: false,
            range: [0.0, 1.0],
            points: OpacityShape::Ramp.points(),
            density: 0.5,
        }
    }
}

/// What a field's values suggest for drawing them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub gradient: Gradient,
    pub logarithmic: bool,
    pub range: [f32; 2],
    pub shape: OpacityShape,
}

impl Fit {
    /// Blue–white–red with a valley for signed values, a logarithmic
    /// ramp for densities spanning decades, a linear one otherwise.
    pub fn of(values: &[f32], quantity: Quantity) -> Self {
        let stats = FieldStats::of(values);
        let (min, max) = (stats.min, stats.max);
        let top = min.abs().max(max.abs());
        if !(min.is_finite() && max.is_finite()) {
            return Self {
                gradient: Gradient::Viridis,
                logarithmic: false,
                range: [0.0, 1.0],
                shape: OpacityShape::Ramp,
            };
        }
        if min < 0.0 && -min >= 0.05 * top && quantity != Quantity::Potential {
            // The extremes of a moment or an orbital are few: a high
            // quantile of |values| shows the lobes.
            let edge = quantile(values, 0.999, true).max(top * 1e-3);
            return Self {
                gradient: Gradient::Diverging,
                logarithmic: false,
                range: [-edge, edge],
                shape: OpacityShape::Valley,
            };
        }
        if quantity == Quantity::Potential {
            return Self {
                gradient: Gradient::Spectrum,
                logarithmic: false,
                range: color_range(Gradient::Spectrum, [min, max]),
                shape: OpacityShape::Ramp,
            };
        }
        if max > 0.0 && min < 0.01 * max && quantity != Quantity::Elf {
            // Cores are few and dense: the top end sits below them.
            let hi = quantile(values, 0.9995, false).max(max * 1e-3).max(f32::MIN_POSITIVE * 1e6);
            // No lower than the values go: a bulk density spends no
            // decades of the scale on values it does not have.
            let decades = hi * 10f32.powf(-DEFAULT_DECADES);
            let lo = if min > 0.0 && min < hi { decades.max(min) } else { decades };
            return Self {
                gradient: Gradient::Viridis,
                logarithmic: true,
                range: [lo, hi],
                shape: OpacityShape::Ramp,
            };
        }
        Self {
            gradient: Gradient::Viridis,
            logarithmic: false,
            range: color_range(Gradient::Viridis, [min, max]),
            shape: OpacityShape::Ramp,
        }
    }
}

impl VolumeRender {
    /// Drawing `field` of `volume` as its values suggest, hidden.
    pub fn for_field(volume: &Volume, field: FieldChoice) -> Self {
        let mut style = Self { field, ..Self::default() };
        style.fit(&field.values(volume), volume.quantity, true);
        style
    }

    /// Takes what the values suggest: the range, and also the scale,
    /// gradient and opacity curve if `all`.
    pub fn fit(&mut self, values: &[f32], quantity: Quantity, all: bool) {
        let fit = Fit::of(values, quantity);
        if all {
            self.gradient = fit.gradient;
            self.logarithmic = fit.logarithmic;
            self.points = fit.shape.points();
            self.range = fit.range;
        } else if self.logarithmic == fit.logarithmic {
            self.range = fit.range;
        } else {
            // Keep the scale chosen: fit the range in it.
            let stats = FieldStats::of(values);
            self.range =
                crate::slices::fitted_range(stats.min, stats.max, self.logarithmic, self.gradient);
        }
    }

    /// Where `value` lies in the scale: 0 at the low end, 1 at the high.
    pub fn position(&self, value: f32) -> f32 {
        crate::slices::scale_position(value, self.range, self.logarithmic)
    }

    /// The value at scale position `t`.
    pub fn value_at(&self, t: f32) -> f32 {
        let [lo, hi] = self.range;
        if self.logarithmic {
            let (a, b) = (lo.max(1e-30).ln(), hi.max(1e-30).ln());
            (a + t * (b - a)).exp()
        } else {
            lo + t * (hi - lo)
        }
    }

    /// The opacity curve at `t`, linear between its points.
    pub fn opacity_at(&self, t: f32) -> f32 {
        let points = &self.points;
        let Some(first) = points.first() else { return 0.0 };
        if t <= first.at {
            return first.opacity;
        }
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t <= b.at {
                let f = if b.at > a.at { (t - a.at) / (b.at - a.at) } else { 1.0 };
                return a.opacity + f * (b.opacity - a.opacity);
            }
        }
        points[points.len() - 1].opacity
    }

    /// Keeps the curve sorted, inside 0 to 1, starting at 0 and ending at 1.
    pub fn tidy_points(&mut self) {
        for p in &mut self.points {
            p.at = p.at.clamp(0.0, 1.0);
            p.opacity = p.opacity.clamp(0.0, 1.0);
        }
        self.points.sort_by(|a, b| a.at.total_cmp(&b.at));
        if self.points.len() < 2 {
            self.points = OpacityShape::Flat.points();
        }
        self.points[0].at = 0.0;
        let last = self.points.len() - 1;
        self.points[last].at = 1.0;
    }

    /// The transfer function as the renderer takes it: the gradient's
    /// colors with the curve's opacities.
    pub fn color_map(&self) -> ColorMap {
        let colors = std::array::from_fn(|i| {
            let t = i as f32 / 255.0;
            let [r, g, b] = self.gradient.at(t);
            let a = (self.opacity_at(t) * 255.0).round() as u8;
            u32::from_le_bytes([r, g, b, a])
        });
        ColorMap { range: self.range, colors }
    }

    /// How the renderer draws `volume`: within the boundary if its box is
    /// the unit cell (`tiles`), else its box.
    pub fn draw_style(
        &self,
        volume: &Volume,
        boundary: &Boundary,
        tiles: bool,
    ) -> VolumeRenderStyle {
        let region = if tiles {
            [boundary.min, boundary.max].map(|c| DVec3::from_array(c).as_vec3())
        } else {
            [Vec3::ZERO, Vec3::ONE]
        };
        let edge = volume.edges.iter().map(|e| e.length()).sum::<f64>() as f32 / 3.0;
        VolumeRenderStyle {
            color_map: self.color_map(),
            extinction: self.density.max(0.0).powi(2) * DEPTH_PER_EDGE / edge.max(1e-3),
            region,
        }
    }
}

/// Volume rendering as the command line asks: `None` if it asks for none.
pub fn from_args(args: &VolumeArgs, volume: &Volume) -> Result<Option<VolumeRender>> {
    if !args.show {
        return Ok(None);
    }
    let field = match &args.field {
        Some(name) => field_named(volume, name)
            .with_context(|| format!("--volume-field: the data has no field “{name}”"))?,
        None => FieldChoice::Stored(0),
    };
    let mut style = VolumeRender { show: true, ..VolumeRender::for_field(volume, field) };
    if let Some(logarithmic) = args.logarithmic
        && logarithmic != style.logarithmic
    {
        style.logarithmic = logarithmic;
        style.fit(&field.values(volume), volume.quantity, false);
    }
    if let Some(gradient) = args.gradient {
        style.gradient = gradient;
    }
    if let Some(shape) = args.shape {
        style.points = shape.points();
    }
    if let Some((lo, hi)) = args.range {
        style.range = [lo, hi];
    }
    if let Some(density) = args.density {
        style.density = density;
    }
    if style.logarithmic && style.range[0] <= 0.0 {
        bail!("--volume-range: a logarithmic scale needs a low end above 0");
    }
    Ok(Some(style))
}

/// Gives `renderer` the grid of `field` of `volume` for volume rendering,
/// thinned if need be to fit the GPU; returns how, and its points per axis.
pub fn upload_grid(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    volume: &Volume,
    field: FieldChoice,
    logarithmic: bool,
) -> (VolumeFit, [usize; 3]) {
    let max_dim = device.limits().max_texture_dimension_3d;
    let fit = VolumeFit::new(volume.dims, volume.periodic, max_dim, VOLUME_BUDGET / 2);
    let (dims, values) = fitted_values(volume, field.values(volume), fit);
    let grid = VolumeRenderGrid {
        dims,
        values: &values,
        periodic: volume.periodic,
        logarithmic,
        origin: volume.origin.as_vec3(),
        edges: volume.edges.map(|e| e.as_vec3()),
    };
    renderer.set_volume_rendering(device, queue, Some(&grid));
    (fit, dims)
}

/// How many of `values` fall in each of [`HISTOGRAM_BINS`] bins across the
/// scale of `style`, as a share of the fullest bin on a square-root scale
/// (so sparse bins still show). Up to a million evenly spaced samples.
pub fn histogram(values: &[f32], style: &VolumeRender) -> Vec<f32> {
    let stride = values.len().div_ceil(1_000_000).max(1);
    let counts = values
        .par_iter()
        .step_by(stride)
        .fold(
            || vec![0u32; HISTOGRAM_BINS],
            |mut counts, &v| {
                let t = style.position(v);
                if (0.0..=1.0).contains(&t) {
                    let bin = ((t * HISTOGRAM_BINS as f32) as usize).min(HISTOGRAM_BINS - 1);
                    counts[bin] += 1;
                }
                counts
            },
        )
        .reduce(
            || vec![0u32; HISTOGRAM_BINS],
            |mut a, b| {
                a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                a
            },
        );
    let top = counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    counts.iter().map(|&c| (c as f32 / top).sqrt()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_follow_the_values() {
        let density: Vec<f32> = (0..1000).map(|i| 1e-3 * 1.01f32.powi(i)).collect();
        let fit = Fit::of(&density, Quantity::ChargeDensity);
        assert!(fit.logarithmic && fit.shape == OpacityShape::Ramp);
        assert!((fit.range[1] / fit.range[0] - 1e4).abs() < 1.0);
        let signed: Vec<f32> = (0..1000).map(|i| (i as f32 - 500.0) / 100.0).collect();
        let fit = Fit::of(&signed, Quantity::ChargeDensity);
        assert_eq!((fit.gradient, fit.shape), (Gradient::Diverging, OpacityShape::Valley));
        assert_eq!(fit.range[0], -fit.range[1]);
        let potential: Vec<f32> = (0..100).map(|i| i as f32 - 80.0).collect();
        let fit = Fit::of(&potential, Quantity::Potential);
        assert!(
            !fit.logarithmic && fit.gradient == Gradient::Spectrum && fit.range == [-80.0, 19.0]
        );
        let elf: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect();
        assert!(!Fit::of(&elf, Quantity::Elf).logarithmic);
    }

    #[test]
    fn a_bulk_density_s_scale_starts_at_its_lowest_value() {
        // Between 0.02 and 3.1 as in bulk silicon: no vacuum below.
        let bulk: Vec<f32> = (0..1000).map(|i| 0.02 * 1.00506f32.powi(i)).collect();
        let fit = Fit::of(&bulk, Quantity::ChargeDensity);
        assert!(fit.logarithmic);
        assert_eq!(fit.range[0], 0.02);
        assert!(fit.range[1] > 3.0);
    }

    #[test]
    fn the_transfer_function_follows_its_curve() {
        let mut style =
            VolumeRender { range: [0.01, 100.0], logarithmic: true, ..VolumeRender::default() };
        assert!((style.position(1.0) - 0.5).abs() < 1e-6);
        assert!((style.value_at(0.5) - 1.0).abs() < 1e-5);
        style.points = vec![OpacityPoint::new(0.6, 1.0), OpacityPoint::new(0.2, 0.0)];
        style.tidy_points();
        assert_eq!(style.points, [OpacityPoint::new(0.0, 0.0), OpacityPoint::new(1.0, 1.0)]);
        assert!((style.opacity_at(0.25) - 0.25).abs() < 1e-6);
        let map = style.color_map();
        assert_eq!(map.colors[0].to_le_bytes()[3], 0);
        assert_eq!(map.colors[255].to_le_bytes()[3], 255);
        assert_eq!(map.colors[255].to_le_bytes()[..3], Gradient::Viridis.at(1.0));
        // Half of the values in the upper half of the scale.
        let values: Vec<f32> = (0..1000).map(|i| if i % 2 == 0 { 0.1 } else { 10.0 }).collect();
        let bars = histogram(&values, &style);
        assert_eq!(bars.len(), HISTOGRAM_BINS);
        assert_eq!(bars.iter().filter(|&&b| b == 1.0).count(), 2);
        assert_eq!(OpacityShape::named("VALLEY"), Some(OpacityShape::Valley));
    }
}
