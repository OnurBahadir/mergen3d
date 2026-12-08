//! Isosurfaces of the shown structure's volumetric data: the levels set in
//! the Isosurfaces window, the fields offered (spin up and down are made
//! from a total and a magnetization), what the surfaces are colored by,
//! and the surfaces the renderer computes on the GPU.

use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use glam::{DVec3, Vec3};
use mergen3d_core::display::Boundary;
use mergen3d_core::{FieldStats, Lattice, Quantity, Volume, default_level, quantile};
use mergen3d_geometry::cells_in_box;
use mergen3d_render::{
    ColorMap, GridValues, IsosurfaceSpec, Renderer, VOLUME_BUDGET, VolumeFit, VolumeUpload,
};
use rayon::prelude::*;

use crate::cli::IsoArgs;

/// Color of positive lobes (and of surfaces of one sign).
pub const POSITIVE: [u8; 3] = [240, 196, 64];
/// Color of negative lobes.
pub const NEGATIVE: [u8; 3] = [64, 190, 226];
/// Colors further levels take in turn: positive lobe, negative lobe.
const LEVEL_COLORS: [([u8; 3], [u8; 3]); 4] = [
    (POSITIVE, NEGATIVE),
    ([235, 120, 80], [110, 140, 235]),
    ([150, 210, 100], [200, 110, 210]),
    ([236, 236, 230], [120, 124, 136]),
];
/// Opacity of new levels.
pub const OPACITY: f32 = 0.6;
/// Most cells the surfaces of one level may cover (tiled over the boundary).
const MAX_CELLS: f64 = 2.0e9;

/// One level as the user set it up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoLevel {
    /// In the field's unit; for ± lobes, their |value|.
    pub level: f32,
    pub color: [u8; 3],
    /// Color of the negative lobe, if drawn.
    pub negative: [u8; 3],
    pub opacity: f32,
    pub visible: bool,
}

impl IsoLevel {
    /// The `count`-th level added.
    pub fn new(level: f32, count: usize) -> Self {
        let (color, negative) = LEVEL_COLORS[count % LEVEL_COLORS.len()];
        Self { level, color, negative, opacity: OPACITY, visible: true }
    }
}

/// A field isosurfaces can be drawn of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldChoice {
    /// A field of the file, by index.
    Stored(usize),
    /// `(total + magnetization) / 2`.
    SpinUp,
    /// `(total − magnetization) / 2`.
    SpinDown,
}

impl FieldChoice {
    /// The fields of `volume`, then spin up and down if it holds a total
    /// and a magnetization.
    pub fn all(volume: &Volume) -> Vec<Self> {
        let mut all: Vec<Self> = (0..volume.fields.len()).map(Self::Stored).collect();
        if spin_pair(volume).is_some() {
            all.extend([Self::SpinUp, Self::SpinDown]);
        }
        all
    }

    pub fn name(self, volume: &Volume) -> String {
        match self {
            Self::Stored(i) => volume.fields.get(i).map_or_else(String::new, |f| f.name.clone()),
            Self::SpinUp => "spin up".into(),
            Self::SpinDown => "spin down".into(),
        }
    }

    /// The field's values, made if need be.
    pub fn values(self, volume: &Volume) -> Cow<'_, [f32]> {
        let spin = |sign: f32| -> Cow<'_, [f32]> {
            let Some((t, m)) = spin_pair(volume) else {
                return Cow::Borrowed(&volume.fields[0].values);
            };
            let (t, m) = (&volume.fields[t].values, &volume.fields[m].values);
            Cow::Owned(t.par_iter().zip(m).map(|(&t, &m)| 0.5 * (t + sign * m)).collect())
        };
        match self {
            Self::Stored(i) => Cow::Borrowed(&volume.fields[i.min(volume.fields.len() - 1)].values),
            Self::SpinUp => spin(1.0),
            Self::SpinDown => spin(-1.0),
        }
    }
}

/// The field of `volume` named `name` (case aside): a stored field, or `up`
/// / `down` (`spin up` / `spin down`) for the spin channels.
pub fn field_named(volume: &Volume, name: &str) -> Option<FieldChoice> {
    let name = name.trim().to_lowercase();
    let name = match name.as_str() {
        "up" => "spin up",
        "down" => "spin down",
        other => other,
    };
    FieldChoice::all(volume).into_iter().find(|c| c.name(volume).to_lowercase() == name)
}

/// The total and magnetization fields, if both are there (ISPIN = 2).
pub(crate) fn spin_pair(volume: &Volume) -> Option<(usize, usize)> {
    let at = |name: &str| volume.fields.iter().position(|f| f.name == name);
    Some((at("total")?, at("magnetization")?))
}

/// What isosurfaces take their colors from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorSource {
    /// Each level's own colors.
    #[default]
    Levels,
    /// A field of the same data, such as a magnetization over the total
    /// density.
    Field(FieldChoice),
    /// A field of another file over the same box ([`VolumeFile`]), such as
    /// a potential over a density.
    Other(FieldChoice),
}

/// Color scales values are mapped through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gradient {
    /// Blue through white to red: signed values around zero.
    #[default]
    Diverging,
    /// Blue, cyan, green, yellow, red.
    Spectrum,
    /// Black, red, yellow, white.
    Heat,
    /// Dark to light gray.
    Gray,
    /// Dark violet through blue and green to yellow, evenly bright in
    /// steps (the viridis map of matplotlib, CC0).
    Viridis,
}

impl Gradient {
    pub const ALL: [Self; 5] =
        [Self::Diverging, Self::Spectrum, Self::Heat, Self::Gray, Self::Viridis];

    /// The gradient's name on the command line and in projects.
    pub fn key(self) -> &'static str {
        match self {
            Self::Diverging => "diverging",
            Self::Spectrum => "spectrum",
            Self::Heat => "heat",
            Self::Gray => "gray",
            Self::Viridis => "viridis",
        }
    }

    /// The gradient named on the command line.
    pub fn named(name: &str) -> Option<Self> {
        match name.to_lowercase().as_str() {
            "diverging" | "bwr" => Some(Self::Diverging),
            "spectrum" | "rainbow" => Some(Self::Spectrum),
            "heat" => Some(Self::Heat),
            "gray" | "grey" => Some(Self::Gray),
            "viridis" => Some(Self::Viridis),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Diverging => "Blue–white–red",
            Self::Spectrum => "Spectrum",
            Self::Heat => "Heat",
            Self::Gray => "Gray",
            Self::Viridis => "Viridis",
        }
    }

    fn stops(self) -> &'static [[u8; 3]] {
        match self {
            Self::Diverging => &[[44, 88, 196], [236, 236, 236], [204, 52, 44]],
            Self::Spectrum => {
                &[[44, 56, 200], [36, 176, 222], [72, 192, 92], [240, 212, 60], [222, 58, 40]]
            }
            Self::Heat => {
                &[[24, 18, 28], [158, 32, 30], [236, 138, 40], [250, 228, 120], [255, 255, 240]]
            }
            Self::Gray => &[[48, 48, 52], [236, 236, 232]],
            Self::Viridis => &[
                [68, 1, 84],
                [72, 40, 120],
                [62, 74, 137],
                [49, 104, 142],
                [38, 130, 142],
                [31, 158, 137],
                [53, 183, 121],
                [109, 205, 89],
                [180, 222, 44],
                [253, 231, 37],
            ],
        }
    }

    /// The sRGB color at `t`, from 0 (the low end) to 1.
    pub fn at(self, t: f32) -> [u8; 3] {
        let stops = self.stops();
        let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
        let i = (x.floor() as usize).min(stops.len() - 2);
        let f = x - i as f32;
        let (a, b) = (stops[i], stops[i + 1]);
        std::array::from_fn(|c| {
            (f32::from(a[c]) + f * (f32::from(b[c]) - f32::from(a[c]))).round() as u8
        })
    }

    /// 256 colors from the low end to the high one, as RGBA8 with red in
    /// the lowest byte (the renderer's color map).
    pub fn colors(self) -> [u32; 256] {
        std::array::from_fn(|i| {
            let [r, g, b] = self.at(i as f32 / 255.0);
            u32::from_le_bytes([r, g, b, 255])
        })
    }
}

/// How isosurfaces are colored.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceColoring {
    pub source: ColorSource,
    pub gradient: Gradient,
    /// Values at the gradient's ends; beyond them, the end colors.
    pub range: [f32; 2],
}

impl Default for SurfaceColoring {
    fn default() -> Self {
        Self { source: ColorSource::Levels, gradient: Gradient::Diverging, range: [-1.0, 1.0] }
    }
}

/// Another file's volumetric data over the same box as the shown data's:
/// to color isosurfaces with, or an operand of a formula.
#[derive(Clone)]
pub struct VolumeFile {
    pub path: PathBuf,
    pub volume: Arc<Volume>,
    /// The file's bytes, if it came from a project (saving reads `path`
    /// otherwise).
    pub bytes: Option<Arc<[u8]>>,
}

impl VolumeFile {
    /// The file's name.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(|| self.path.display().to_string(), |n| n.to_string_lossy().into_owned())
    }
}

impl fmt::Debug for VolumeFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VolumeFile")
            .field("path", &self.path)
            .field("dims", &self.volume.dims)
            .finish_non_exhaustive()
    }
}

/// Whether two volumes span the same box (their grids may differ), so one
/// can color the other's isosurfaces.
pub fn same_box(a: &Volume, b: &Volume) -> bool {
    let scale = a.edges.iter().chain(&b.edges).map(|e| e.length()).fold(0.0, f64::max);
    let close = |x: DVec3, y: DVec3| x.distance(y) <= 1e-4 * scale.max(1.0);
    a.periodic == b.periodic
        && close(a.origin, b.origin)
        && a.edges.iter().zip(&b.edges).all(|(&x, &y)| close(x, y))
}

/// How levels of a field are chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelRange {
    /// Lowest and highest level offered.
    pub range: [f32; 2],
    /// Levels spread on a logarithmic scale (densities, |orbitals|).
    pub logarithmic: bool,
    /// Levels are |values|, drawn as a positive and a negative lobe.
    pub signed: bool,
}

impl LevelRange {
    pub fn of(quantity: Quantity, stats: &FieldStats) -> Self {
        let linear = |lo: f32, hi: f32| {
            let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 1.0, lo + 1.0) };
            Self { range: [lo, hi], logarithmic: false, signed: false }
        };
        // Four decades below the top, but not below the smallest value: no
        // level under it crosses the data (bulk densities start well above
        // zero).
        let log = |top: f32, floor: f32, signed| {
            if top > 0.0 {
                let lo = if floor < top { (top * 1e-4).max(floor) } else { top * 1e-4 };
                Self { range: [lo, top], logarithmic: true, signed }
            } else {
                linear(stats.min, stats.max)
            }
        };
        match quantity {
            Quantity::Elf => linear(0.0, stats.max.max(1.0)),
            Quantity::Potential => linear(stats.min, stats.max),
            _ if stats.signed() => log(stats.abs_max, 0.0, true),
            _ if stats.min >= -1e-3 * stats.abs_max => log(stats.max, stats.min, false),
            _ => linear(stats.min, stats.max),
        }
    }

    pub fn clamp(&self, level: f32) -> f32 {
        if level.is_finite() { level.clamp(self.range[0], self.range[1]) } else { self.range[0] }
    }
}

/// What the Isosurfaces window shows about the data.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeInfo {
    pub quantity: Quantity,
    pub dims: [usize; 3],
    pub periodic: bool,
    pub choices: Vec<(FieldChoice, String)>,
    /// Of the field shown.
    pub stats: FieldStats,
    pub range: LevelRange,
    /// The grid's box is the unit cell: surfaces can fill the boundary.
    pub tiles: bool,
    /// How the GPU holds the grid, and its points per axis there.
    pub stored: Option<(VolumeFit, [usize; 3])>,
}

impl VolumeInfo {
    /// `F32`, `F16`, `F16 · ÷2`, for the status bar.
    pub fn stored_text(&self) -> Option<String> {
        let (fit, [x, y, z]) = self.stored?;
        let precision = if fit.half { "F16" } else { "F32" };
        let thinned = if fit.factor > 1 { format!(" ÷{}", fit.factor) } else { String::new() };
        Some(format!("{x}×{y}×{z} {precision}{thinned}"))
    }
}

/// The Isosurfaces window's settings for one structure.
#[derive(Clone, Debug, PartialEq)]
pub struct IsosurfaceStyle {
    pub show: bool,
    pub field: FieldChoice,
    pub levels: Vec<IsoLevel>,
    /// Also the negative lobe of a signed field.
    pub both_signs: bool,
    /// Fill the boundary with the cell's surfaces, cut at its faces.
    pub follow_boundary: bool,
    pub coloring: SurfaceColoring,
}

impl Default for IsosurfaceStyle {
    fn default() -> Self {
        Self {
            show: false,
            field: FieldChoice::Stored(0),
            levels: Vec::new(),
            both_signs: true,
            follow_boundary: true,
            coloring: SurfaceColoring::default(),
        }
    }
}

impl IsosurfaceStyle {
    /// Settings for a volume just opened: its first field at a level that
    /// shows it well, shown.
    pub fn for_volume(volume: &Volume, lattice: Option<&Lattice>) -> (Self, VolumeInfo) {
        let mut style = Self { show: true, ..Self::default() };
        let info = style.choose_field(volume, lattice, FieldChoice::Stored(0));
        (style, info)
    }

    /// Shows `field` with one level at its default; returns what the window
    /// shows about it.
    pub fn choose_field(
        &mut self,
        volume: &Volume,
        lattice: Option<&Lattice>,
        field: FieldChoice,
    ) -> VolumeInfo {
        let values = field.values(volume);
        let info = info(volume, lattice, &values);
        self.field = field;
        self.levels =
            vec![IsoLevel::new(info.range.clamp(good_level(volume.quantity, &values)), 0)];
        info
    }

    /// Puts the first level at the field's default (adding it if there is
    /// none).
    pub fn default_levels(&mut self, volume: &Volume) {
        let values = self.field.values(volume);
        let level = good_level(volume.quantity, &values);
        match self.levels.first_mut() {
            Some(first) => first.level = level,
            None => self.levels.push(IsoLevel::new(level, 0)),
        }
    }
}

/// The surfaces drawn for `style`, as (level, negated) pairs.
fn surfaces_drawn(style: &IsosurfaceStyle, info: &VolumeInfo) -> Vec<(f32, bool)> {
    let mut drawn = Vec::new();
    for level in style.levels.iter().filter(|l| l.visible) {
        if info.range.signed {
            drawn.push((level.level.abs(), false));
            if style.both_signs {
                drawn.push((level.level.abs(), true));
            }
        } else {
            drawn.push((level.level, false));
        }
    }
    drawn
}

/// The range of the colors the surfaces of `style` show (over `volume`,
/// colored by its own fields or `other`'s), or `None` if they show none.
pub fn fitted_color_range(
    volume: &Volume,
    style: &IsosurfaceStyle,
    info: &VolumeInfo,
    other: Option<&VolumeFile>,
) -> Option<[f32; 2]> {
    let (color_volume, choice) = match style.coloring.source {
        ColorSource::Levels => return None,
        ColorSource::Field(c) => (volume, c),
        ColorSource::Other(c) => (&*other?.volume, c),
    };
    let values = style.field.values(volume);
    let colors = choice.values(color_volume);
    let range = range_on_surfaces(volume, &values, style, info, color_volume, &colors)
        .unwrap_or_else(|| {
            let stats = FieldStats::of(&colors);
            [stats.min, stats.max]
        });
    Some(color_range(style.coloring.gradient, range))
}

/// Sets up `style` (and `info`, about the field shown) for `volume` as the
/// command line asks; returns the other file's data the surfaces are
/// colored by, if any.
pub fn apply_args(
    args: &IsoArgs,
    volume: &Volume,
    lattice: Option<&Lattice>,
    style: &mut IsosurfaceStyle,
    info: &mut VolumeInfo,
) -> Result<Option<VolumeFile>> {
    if let Some(name) = &args.field {
        let Some(field) = field_named(volume, name) else {
            let names: Vec<String> = info.choices.iter().map(|(_, n)| n.clone()).collect();
            bail!("--iso-field: no field `{name}`; the data has {}", names.join(", "));
        };
        *info = style.choose_field(volume, lattice, field);
    }
    if !args.levels.is_empty() {
        style.levels = args.levels.iter().enumerate().map(|(i, &l)| IsoLevel::new(l, i)).collect();
    }
    if let Some(opacity) = args.opacity {
        style.levels.iter_mut().for_each(|l| l.opacity = opacity);
    }
    style.show &= !args.hide;
    if let Some(gradient) = args.gradient {
        style.coloring.gradient = gradient;
    }
    let mut other = None;
    if let Some(source) = &args.color_by {
        style.coloring.source = match field_named(volume, source) {
            Some(field) => ColorSource::Field(field),
            None => {
                let path = PathBuf::from(source);
                let read = mergen3d_io::read_file(&path)
                    .with_context(|| format!("--color-by: could not read {source}"))?;
                let data = read
                    .volume
                    .with_context(|| format!("--color-by: {source} holds no volumetric data"))?;
                if !same_box(volume, &data) {
                    bail!("--color-by: the grid of {source} does not span the same box");
                }
                other = Some(VolumeFile { path, volume: Arc::new(data), bytes: None });
                ColorSource::Other(FieldChoice::Stored(0))
            }
        };
        style.coloring.range = match args.color_range {
            Some((lo, hi)) => [lo, hi],
            None => fitted_color_range(volume, style, info, other.as_ref())
                .unwrap_or(style.coloring.range),
        };
    }
    Ok(other)
}

/// Gives `renderer` the grid of `field` of `volume` to make isosurfaces
/// of, thinned or halved to fit its GPU; returns how it is held and its
/// points per axis.
pub fn upload_volume(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    volume: &Volume,
    field: FieldChoice,
) -> (VolumeFit, [usize; 3]) {
    let max_dim = device.limits().max_texture_dimension_3d;
    let fit = VolumeFit::new(volume.dims, volume.periodic, max_dim, VOLUME_BUDGET);
    let (dims, values) = fitted_values(volume, field.values(volume), fit);
    let grid = grid_of(volume, dims);
    let table = mergen3d_geometry::case_table().words();
    let upload = VolumeUpload {
        grid: GridValues { dims, values: &values, periodic: volume.periodic, half: fit.half },
        origin: volume.origin.as_vec3(),
        steps: steps(&grid),
        table: &table,
    };
    renderer.set_volume(device, queue, Some(&upload));
    (fit, dims)
}

/// Gives `renderer` the grid of `field` of `volume` (over the same box as
/// the isosurfaces' grid) to color the surfaces by; returns its points per
/// axis.
pub fn upload_color_grid(
    renderer: &mut Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    volume: &Volume,
    field: FieldChoice,
) -> [usize; 3] {
    let max_dim = device.limits().max_texture_dimension_3d;
    let fit = VolumeFit::new(volume.dims, volume.periodic, max_dim, VOLUME_BUDGET);
    let (dims, values) = fitted_values(volume, field.values(volume), fit);
    let grid = GridValues { dims, values: &values, periodic: volume.periodic, half: fit.half };
    renderer.set_color_grid(device, queue, Some(&grid));
    dims
}

/// The range of `colors` (values over `color_grid`, which spans `volume`'s
/// box) at the grid points next to where the surfaces of `style` cross
/// `values` (over `volume`'s grid): where the colors are seen. `None` if no
/// surface crosses the grid.
pub fn range_on_surfaces(
    volume: &Volume,
    values: &[f32],
    style: &IsosurfaceStyle,
    info: &VolumeInfo,
    color_grid: &Volume,
    colors: &[f32],
) -> Option<[f32; 2]> {
    let drawn = surfaces_drawn(style, info);
    if drawn.is_empty() {
        return None;
    }
    let [nx, ny, nz] = volume.dims;
    let same_grid = color_grid.dims == volume.dims;
    let intervals = volume.intervals().map(|n| n.max(1) as f64);
    let index = |i: usize, j: usize, k: usize| i + nx * (j + ny * k);
    // The next point along an axis: wrapping, or none past the last.
    let next = |i: usize, n: usize| {
        if i + 1 < n {
            Some(i + 1)
        } else if volume.periodic && n > 1 {
            Some(0)
        } else {
            None
        }
    };
    let crosses = |a: f32, b: f32| {
        drawn.iter().any(|&(level, negate)| {
            let (a, b) = if negate { (-a, -b) } else { (a, b) };
            (a > level) != (b > level)
        })
    };
    let slab = |k: usize| -> Option<[f32; 2]> {
        let mut found: Option<[f32; 2]> = None;
        for j in 0..ny {
            for i in 0..nx {
                let v = values[index(i, j, k)];
                let near = [
                    next(i, nx).map(|x| index(x, j, k)),
                    next(j, ny).map(|y| index(i, y, k)),
                    next(k, nz).map(|z| index(i, j, z)),
                ];
                if !near.iter().flatten().any(|&n| crosses(v, values[n])) {
                    continue;
                }
                let c = if same_grid {
                    colors[index(i, j, k)]
                } else {
                    let frac = DVec3::new(
                        i as f64 / intervals[0],
                        j as f64 / intervals[1],
                        k as f64 / intervals[2],
                    );
                    color_grid.interpolate(colors, frac)
                };
                if c.is_finite() {
                    found = Some(found.map_or([c, c], |[lo, hi]| [lo.min(c), hi.max(c)]));
                }
            }
        }
        found
    };
    (0..nz).into_par_iter().filter_map(slab).reduce_with(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
}

/// A color range for the gradient: around zero for blue–white–red when
/// the values have both signs; never empty.
pub fn color_range(gradient: Gradient, [lo, hi]: [f32; 2]) -> [f32; 2] {
    let (lo, hi) = if gradient == Gradient::Diverging && lo < 0.0 && hi > 0.0 {
        let top = lo.abs().max(hi);
        (-top, top)
    } else {
        (lo, hi)
    };
    if hi > lo {
        [lo, hi]
    } else {
        let pad = if lo != 0.0 { 0.05 * lo.abs() } else { 1.0 };
        [lo - pad, lo + pad]
    }
}

/// A level that shows `values` well.
fn good_level(quantity: Quantity, values: &[f32]) -> f32 {
    match quantity {
        // Potentials have no natural zero: the top fifth.
        Quantity::Potential => quantile(values, 0.8, false),
        _ => default_level(values).abs(),
    }
}

/// What the window shows about a field of `volume` with values `values`.
pub fn info(volume: &Volume, lattice: Option<&Lattice>, values: &[f32]) -> VolumeInfo {
    let stats = FieldStats::of(values);
    VolumeInfo {
        quantity: volume.quantity,
        dims: volume.dims,
        periodic: volume.periodic,
        choices: FieldChoice::all(volume).into_iter().map(|c| (c, c.name(volume))).collect(),
        stats,
        range: LevelRange::of(volume.quantity, &stats),
        tiles: box_is_cell(volume, lattice),
        stored: None,
    }
}

/// Whether the grid's box is the lattice's unit cell, from the origin.
pub fn box_is_cell(volume: &Volume, lattice: Option<&Lattice>) -> bool {
    let Some(lattice) = lattice else { return false };
    if !volume.periodic {
        return false;
    }
    let scale = lattice.vectors().iter().map(|v| v.length()).fold(0.0, f64::max);
    let close = |a: DVec3, b: DVec3| a.distance(b) <= 1e-4 * scale;
    close(volume.origin, DVec3::ZERO)
        && volume.edges.iter().zip(lattice.vectors()).all(|(&e, v)| close(e, v))
}

/// A volume's box over a grid of `dims` points, without fields.
pub fn grid_of(volume: &Volume, dims: [usize; 3]) -> Volume {
    Volume {
        quantity: volume.quantity,
        dims,
        origin: volume.origin,
        edges: volume.edges,
        periodic: volume.periodic,
        fields: Vec::new(),
    }
}

/// The surfaces to compute for `style`, on `grid` (the volume's box with
/// the points the GPU holds), filling `boundary` if asked and possible.
pub fn specs(
    grid: &Volume,
    style: &IsosurfaceStyle,
    info: &VolumeInfo,
    boundary: &Boundary,
) -> Vec<IsosurfaceSpec> {
    if !style.show {
        return Vec::new();
    }
    let whole = cells_in_box(grid, DVec3::ZERO, DVec3::ONE);
    let (cells, clip) = if info.tiles && style.follow_boundary {
        let [lo, hi] = [boundary.min, boundary.max].map(DVec3::from_array);
        let cells = cells_in_box(grid, lo, hi);
        let count: f64 = cells.iter().map(|r| (r.end - r.start) as f64).product();
        if count <= MAX_CELLS {
            (cells, Some([lo.as_vec3(), hi.as_vec3()]))
        } else {
            tracing::warn!("the boundary holds too many grid cells; isosurfaces fill one cell");
            (whole, None)
        }
    } else {
        (whole, None)
    };
    let cells = cells.map(|r| [r.start, r.end]);
    let lobes = info.range.signed && style.both_signs;
    let coloring = &style.coloring;
    let color_map = (coloring.source != ColorSource::Levels)
        .then(|| ColorMap { range: coloring.range, colors: coloring.gradient.colors() });
    let mut specs = Vec::new();
    for level in style.levels.iter().filter(|l| l.visible) {
        let alpha = (level.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        let spec = |value: f32, negate: bool, [r, g, b]: [u8; 3]| IsosurfaceSpec {
            level: value,
            negate,
            color: [r, g, b, alpha],
            cells,
            clip,
            color_map: color_map.clone(),
        };
        if info.range.signed {
            specs.push(spec(level.level.abs(), false, level.color));
            if lobes {
                specs.push(spec(level.level.abs(), true, level.negative));
            }
        } else {
            specs.push(spec(level.level, false, level.color));
        }
    }
    specs
}

/// The box's points as the GPU gets them, with the points per axis.
pub fn fitted_values<'a>(
    volume: &Volume,
    values: Cow<'a, [f32]>,
    fit: VolumeFit,
) -> ([usize; 3], Cow<'a, [f32]>) {
    if fit.factor > 1 {
        let dims = volume.downsampled_dims(fit.factor);
        (dims, Cow::Owned(volume.downsample(&values, fit.factor)))
    } else {
        (volume.dims, values)
    }
}

/// Steps between the points of `grid`, Å.
pub fn steps(grid: &Volume) -> [Vec3; 3] {
    grid.steps().map(|s| s.as_vec3())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::Field;

    fn volume(values: Vec<f32>, names: &[&str], quantity: Quantity) -> Volume {
        let edges = [DVec3::X * 3.0, DVec3::Y * 3.0, DVec3::Z * 3.0];
        let fields =
            names.iter().map(|n| Field { name: (*n).into(), values: values.clone() }).collect();
        Volume::new(quantity, [2, 2, 2], DVec3::ZERO, edges, true, fields).unwrap()
    }

    #[test]
    fn spin_channels_are_offered_with_a_total_and_a_magnetization() {
        let v = volume(
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
            &["total", "magnetization"],
            Quantity::ChargeDensity,
        );
        let all = FieldChoice::all(&v);
        assert_eq!(
            all,
            [
                FieldChoice::Stored(0),
                FieldChoice::Stored(1),
                FieldChoice::SpinUp,
                FieldChoice::SpinDown
            ]
        );
        assert_eq!(FieldChoice::SpinUp.values(&v)[2], 3.0);
        assert_eq!(FieldChoice::SpinDown.values(&v)[2], 0.0);
        let one = volume(vec![0.0; 8], &["total"], Quantity::ChargeDensity);
        assert_eq!(FieldChoice::all(&one), [FieldChoice::Stored(0)]);
    }

    #[test]
    fn levels_follow_the_kind_of_data() {
        let density = FieldStats { min: 0.0, max: 50.0, mean: 1.0, abs_max: 50.0, non_finite: 0 };
        let r = LevelRange::of(Quantity::ChargeDensity, &density);
        assert!(r.logarithmic && !r.signed && r.range == [50.0e-4, 50.0]);
        // A bulk density's slider starts at its smallest value.
        let bulk = FieldStats { min: 0.02, max: 3.1, mean: 0.2, abs_max: 3.1, non_finite: 0 };
        assert_eq!(LevelRange::of(Quantity::ChargeDensity, &bulk).range, [0.02, 3.1]);
        let orbital = FieldStats { min: -0.4, max: 0.5, mean: 0.0, abs_max: 0.5, non_finite: 0 };
        let r = LevelRange::of(Quantity::Orbital, &orbital);
        assert!(r.logarithmic && r.signed);
        let potential =
            FieldStats { min: -30.0, max: 5.0, mean: -3.0, abs_max: 30.0, non_finite: 0 };
        let r = LevelRange::of(Quantity::Potential, &potential);
        assert!(!r.logarithmic && !r.signed && r.range == [-30.0, 5.0]);
        assert_eq!(r.clamp(9.0), 5.0);
        let elf = FieldStats { min: 0.0, max: 0.97, mean: 0.3, abs_max: 0.97, non_finite: 0 };
        assert_eq!(LevelRange::of(Quantity::Elf, &elf).range, [0.0, 1.0]);
    }

    #[test]
    fn gradients_run_from_end_to_end() {
        for gradient in Gradient::ALL {
            let stops = gradient.stops();
            assert_eq!(gradient.at(0.0), stops[0]);
            assert_eq!(gradient.at(1.0), stops[stops.len() - 1]);
            assert_eq!(gradient.at(-3.0), gradient.at(0.0));
            let colors = gradient.colors();
            assert_eq!(colors[0].to_le_bytes(), [stops[0][0], stops[0][1], stops[0][2], 255]);
        }
        assert_eq!(Gradient::Diverging.at(0.5), [236, 236, 236]);
        assert_eq!(Gradient::named("GREY"), Some(Gradient::Gray));
        assert_eq!(Gradient::named("Viridis"), Some(Gradient::Viridis));
        // Around zero for blue–white–red only; never empty.
        assert_eq!(color_range(Gradient::Diverging, [-0.2, 0.5]), [-0.5, 0.5]);
        assert_eq!(color_range(Gradient::Heat, [-0.2, 0.5]), [-0.2, 0.5]);
        assert_eq!(color_range(Gradient::Heat, [2.0, 2.0]), [1.9, 2.1]);
        assert_eq!(color_range(Gradient::Gray, [0.0, 0.0]), [-1.0, 1.0]);
    }

    #[test]
    fn colors_span_what_the_surfaces_show() {
        // Values rise along x (0 to 7, wrapping back to 0); colors are 10 x.
        let edges = [DVec3::X * 4.0, DVec3::Y * 4.0, DVec3::Z * 4.0];
        let n = 8;
        let at =
            |f: &dyn Fn(usize) -> f32| -> Vec<f32> { (0..n * n * n).map(|i| f(i % n)).collect() };
        let fields = vec![
            Field { name: "total".into(), values: at(&|x| x as f32) },
            Field { name: "magnetization".into(), values: at(&|x| 10.0 * x as f32) },
        ];
        let v =
            Volume::new(Quantity::ChargeDensity, [n; 3], DVec3::ZERO, edges, true, fields).unwrap();
        let (mut style, info) = IsosurfaceStyle::for_volume(&v, None);
        style.levels = vec![IsoLevel::new(3.5, 0)];
        let values = FieldChoice::Stored(0).values(&v);
        let colors = FieldChoice::Stored(1).values(&v);
        // The level is crossed from x = 3 to 4, and from 7 back to 0.
        let seen = range_on_surfaces(&v, &values, &style, &info, &v, &colors);
        assert_eq!(seen, Some([30.0, 70.0]));
        // A coarser color grid over the same box is interpolated.
        let flat = Volume::new(
            Quantity::Potential,
            [3; 3],
            DVec3::ZERO,
            edges,
            true,
            vec![Field { name: "potential".into(), values: vec![-2.0; 27] }],
        )
        .unwrap();
        assert!(same_box(&v, &flat));
        let other = VolumeFile { path: "LOCPOT".into(), volume: Arc::new(flat), bytes: None };
        style.coloring.source = ColorSource::Other(FieldChoice::Stored(0));
        style.coloring.gradient = Gradient::Spectrum;
        assert_eq!(fitted_color_range(&v, &style, &info, Some(&other)), Some([-2.1, -1.9]));
        assert_eq!(fitted_color_range(&v, &style, &info, None), None);
        // No surface crossing the grid: the whole field.
        style.levels[0].level = 100.0;
        style.coloring.source = ColorSource::Field(FieldChoice::Stored(1));
        assert_eq!(fitted_color_range(&v, &style, &info, None), Some([0.0, 70.0]));
        // Surfaces colored from data get the gradient as a color map.
        style.coloring.range = [0.0, 70.0];
        let specs = specs(&v, &style, &info, &Boundary::default());
        let map = specs[0].color_map.as_ref().unwrap();
        assert_eq!(map.range, [0.0, 70.0]);
        assert_eq!(map.colors, Gradient::Spectrum.colors());
        let shifted = Volume { origin: DVec3::X, ..v.clone() };
        assert!(!same_box(&v, &shifted));
    }

    #[test]
    fn fields_are_found_by_name() {
        let v = volume(vec![1.0; 8], &["total", "magnetization"], Quantity::ChargeDensity);
        assert_eq!(field_named(&v, "Total"), Some(FieldChoice::Stored(0)));
        assert_eq!(field_named(&v, " magnetization "), Some(FieldChoice::Stored(1)));
        assert_eq!(field_named(&v, "up"), Some(FieldChoice::SpinUp));
        assert_eq!(field_named(&v, "spin down"), Some(FieldChoice::SpinDown));
        assert_eq!(field_named(&v, "LOCPOT"), None);
        let info = VolumeInfo {
            stored: Some((VolumeFit { half: true, factor: 2 }, [20, 20, 30])),
            ..info(&v, None, &v.fields[0].values)
        };
        assert_eq!(info.stored_text().as_deref(), Some("20×20×30 F16 ÷2"));
    }

    #[test]
    fn command_line_sets_levels_fields_and_colors() {
        let v = volume(
            vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0],
            &["total", "magnetization"],
            Quantity::ChargeDensity,
        );
        let (mut style, mut info) = IsosurfaceStyle::for_volume(&v, None);
        let args = IsoArgs {
            levels: vec![2.5, 4.5],
            field: Some("down".into()),
            opacity: Some(1.0),
            color_by: Some("magnetization".into()),
            gradient: Some(Gradient::Heat),
            color_range: Some((-1.0, 1.0)),
            ..IsoArgs::default()
        };
        let other = apply_args(&args, &v, None, &mut style, &mut info).unwrap();
        assert!(other.is_none());
        assert_eq!(style.field, FieldChoice::SpinDown);
        assert_eq!(info.stats, FieldStats::of(&FieldChoice::SpinDown.values(&v)));
        assert_eq!(style.levels.iter().map(|l| l.level).collect::<Vec<_>>(), [2.5, 4.5]);
        assert!(style.levels.iter().all(|l| l.opacity == 1.0 && l.visible));
        assert_eq!(style.coloring.source, ColorSource::Field(FieldChoice::Stored(1)));
        assert_eq!(style.coloring.gradient, Gradient::Heat);
        assert_eq!(style.coloring.range, [-1.0, 1.0]);
        assert!(style.show);
        let hide = IsoArgs { hide: true, ..IsoArgs::default() };
        apply_args(&hide, &v, None, &mut style, &mut info).unwrap();
        assert!(!style.show);
        let wrong = IsoArgs { field: Some("charge".into()), ..IsoArgs::default() };
        let error = apply_args(&wrong, &v, None, &mut style, &mut info).unwrap_err();
        assert!(error.to_string().contains("total, magnetization, spin up, spin down"));
        let missing = IsoArgs { color_by: Some("no/such/LOCPOT".into()), ..IsoArgs::default() };
        assert!(apply_args(&missing, &v, None, &mut style, &mut info).is_err());
    }

    #[test]
    fn surfaces_fill_the_boundary_with_both_lobes() {
        let lattice = Lattice::new(DVec3::X * 3.0, DVec3::Y * 3.0, DVec3::Z * 3.0).unwrap();
        let v = volume(
            vec![-1.0, 2.0, -3.0, 4.0, 0.5, -0.5, 1.0, -2.0],
            &["orbital"],
            Quantity::Orbital,
        );
        let (mut style, info) = IsosurfaceStyle::for_volume(&v, Some(&lattice));
        assert!(style.show && info.tiles && info.range.signed);
        assert_eq!(style.levels.len(), 1);
        let boundary = Boundary { min: [-0.5, 0.0, 0.0], max: [1.5, 1.0, 1.0] };
        let specs = specs(&v, &style, &info, &boundary);
        assert_eq!(specs.len(), 2);
        assert!(!specs[0].negate && specs[1].negate);
        assert_eq!(specs[0].cells, [[-1, 3], [0, 2], [0, 2]]);
        assert_eq!(specs[0].clip, Some([Vec3::new(-0.5, 0.0, 0.0), Vec3::new(1.5, 1.0, 1.0)]));
        assert_eq!(specs[1].color[..3], NEGATIVE);
        style.follow_boundary = false;
        style.both_signs = false;
        let one = super::specs(&v, &style, &info, &boundary);
        assert_eq!(one.len(), 1);
        assert_eq!((one[0].cells, one[0].clip), ([[0, 2], [0, 2], [0, 2]], None));
        // A grid that is not the cell does not tile.
        let shifted = Volume { origin: DVec3::splat(0.5), ..v.clone() };
        assert!(!box_is_cell(&shifted, Some(&lattice)));
        style.show = false;
        assert!(super::specs(&v, &style, &info, &boundary).is_empty());
    }
}
