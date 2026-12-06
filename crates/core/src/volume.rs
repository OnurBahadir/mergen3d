//! Volumetric data: values on a regular grid over a parallelepiped, such as
//! charge densities, potentials and orbitals.
//!
//! Grid point `(i, j, k)` of a periodic volume sits at fractional
//! coordinates `(i/nx, j/ny, k/nz)` of its box, and the values repeat with
//! the box; point `nx` is point 0 again. A volume that is not periodic runs
//! from face to face: point `(i, j, k)` sits at `(i/(nx−1), …)`. Values are
//! stored with x fastest, then y, then z, as VASP and XSF write them.

use glam::{DMat3, DVec3};

/// What the values of a volume measure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Quantity {
    /// Electrons per Å³.
    #[default]
    ChargeDensity,
    /// Electrostatic or total local potential, in eV.
    Potential,
    /// Electron localization function, 0 to 1.
    Elf,
    /// A wave function or orbital (signed).
    Orbital,
    /// Anything else, in the file's own units.
    Other,
}

impl Quantity {
    pub const ALL: [Self; 5] =
        [Self::ChargeDensity, Self::Potential, Self::Elf, Self::Orbital, Self::Other];

    pub fn name(self) -> &'static str {
        match self {
            Self::ChargeDensity => "charge density",
            Self::Potential => "potential",
            Self::Elf => "ELF",
            Self::Orbital => "orbital",
            Self::Other => "values",
        }
    }

    /// Unit of the values, empty if they have none.
    pub fn unit(self) -> &'static str {
        match self {
            Self::ChargeDensity => "e/Å³",
            Self::Potential => "eV",
            Self::Elf | Self::Orbital | Self::Other => "",
        }
    }

    /// Short name for files and command lines.
    pub fn key(self) -> &'static str {
        match self {
            Self::ChargeDensity => "density",
            Self::Potential => "potential",
            Self::Elf => "elf",
            Self::Orbital => "orbital",
            Self::Other => "other",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|q| q.key() == key)
    }
}

/// One quantity sampled on a volume's grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// "total", "magnetization", "m_x", … or a name from the file.
    pub name: String,
    /// One value per grid point, x fastest.
    pub values: Vec<f32>,
}

/// Values on a regular grid over a box.
#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub quantity: Quantity,
    /// Grid points along the three edges of the box.
    pub dims: [usize; 3],
    /// Corner of the box, Cartesian Å.
    pub origin: DVec3,
    /// The three edges of the box, Cartesian Å.
    pub edges: [DVec3; 3],
    /// Whether the values repeat with the box.
    pub periodic: bool,
    /// At least one; all on the same grid.
    pub fields: Vec<Field>,
}

/// Why a volume cannot be used.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum VolumeError {
    #[error("the grid needs at least {0} points along each edge")]
    TooFewPoints(usize),
    #[error("a grid of {0:?} points is too large")]
    TooLarge([usize; 3]),
    #[error("the box has no volume")]
    FlatBox,
    #[error("the volume has no values")]
    NoFields,
    #[error("field {name:?} has {found} values, the grid {expected}")]
    WrongLength { name: String, found: usize, expected: usize },
}

/// Summary of a field's values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldStats {
    pub min: f32,
    pub max: f32,
    pub mean: f64,
    /// Largest |value|.
    pub abs_max: f32,
    /// Values that are not finite (NaN or infinite), left out above.
    pub non_finite: usize,
}

impl FieldStats {
    /// Whether the field has values of both signs worth drawing: negative
    /// ones reach at least 5 % of the largest |value|.
    pub fn signed(&self) -> bool {
        self.min < 0.0 && -self.min >= 0.05 * self.abs_max
    }
}

/// Integrals of fields over a sphere (see [`Volume::sphere_integrals`]).
#[derive(Clone, Debug, PartialEq)]
pub struct SphereIntegral {
    /// ∫ value dV over the sphere, one per field given, in the field's
    /// unit times Å³ (electrons, for a charge density).
    pub integrals: Vec<f64>,
    /// The sphere's volume as the grid measures it, Å³: less than the
    /// sphere's where it leaves a grid that does not repeat.
    pub volume: f64,
}

/// Parts per grid cell along each edge where a sphere's surface cuts it.
const SPHERE_PARTS: usize = 4;

/// Largest number of grid points a volume may have (2³¹, so indices fit
/// in 32 bits on the GPU).
pub const MAX_POINTS: usize = 1 << 31;

impl Volume {
    /// A volume, checked.
    pub fn new(
        quantity: Quantity,
        dims: [usize; 3],
        origin: DVec3,
        edges: [DVec3; 3],
        periodic: bool,
        fields: Vec<Field>,
    ) -> Result<Self, VolumeError> {
        let volume = Self { quantity, dims, origin, edges, periodic, fields };
        volume.validate()?;
        Ok(volume)
    }

    pub fn validate(&self) -> Result<(), VolumeError> {
        let least = if self.periodic { 1 } else { 2 };
        if self.dims.iter().any(|&n| n < least) {
            return Err(VolumeError::TooFewPoints(least));
        }
        let points = self.dims.iter().try_fold(1usize, |acc, &n| acc.checked_mul(n));
        let points = points.filter(|&p| p <= MAX_POINTS).ok_or(VolumeError::TooLarge(self.dims))?;
        if self.box_volume().abs() < 1e-12 || !self.box_volume().is_finite() {
            return Err(VolumeError::FlatBox);
        }
        if self.fields.is_empty() {
            return Err(VolumeError::NoFields);
        }
        for field in &self.fields {
            if field.values.len() != points {
                return Err(VolumeError::WrongLength {
                    name: field.name.clone(),
                    found: field.values.len(),
                    expected: points,
                });
            }
        }
        Ok(())
    }

    /// Number of grid points.
    pub fn len(&self) -> usize {
        self.dims.iter().product()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Volume of the box in Å³ (negative for a left-handed box).
    pub fn box_volume(&self) -> f64 {
        self.edges[0].dot(self.edges[1].cross(self.edges[2]))
    }

    /// The box edges as matrix columns.
    pub fn matrix(&self) -> DMat3 {
        DMat3::from_cols(self.edges[0], self.edges[1], self.edges[2])
    }

    /// Grid intervals along each edge: `n` for a periodic grid, `n − 1`
    /// otherwise.
    pub fn intervals(&self) -> [usize; 3] {
        self.dims.map(|n| if self.periodic { n } else { n - 1 })
    }

    /// From one grid point to the next along each edge, Å.
    pub fn steps(&self) -> [DVec3; 3] {
        let n = self.intervals();
        [0, 1, 2].map(|a| self.edges[a] / n[a] as f64)
    }

    /// Index of a grid point in a field's values.
    pub fn index(&self, [i, j, k]: [usize; 3]) -> usize {
        i + self.dims[0] * (j + self.dims[1] * k)
    }

    /// Cartesian position of grid point `(i, j, k)`; indices may lie outside
    /// the grid (periodic images).
    pub fn position(&self, [i, j, k]: [i64; 3]) -> DVec3 {
        let [a, b, c] = self.steps();
        self.origin + a * i as f64 + b * j as f64 + c * k as f64
    }

    /// Fractional coordinates of the box for a Cartesian position.
    pub fn to_fractional(&self, position: DVec3) -> DVec3 {
        self.matrix().inverse() * (position - self.origin)
    }

    /// A field's value at grid point `(i, j, k)`; periodic volumes wrap,
    /// others clamp to the grid.
    pub fn value(&self, field: usize, point: [i64; 3]) -> f32 {
        self.value_in(&self.fields[field].values, point)
    }

    /// The value of `values` (one per grid point) at grid point `(i, j, k)`,
    /// wrapping or clamping like [`value`](Self::value).
    fn value_in(&self, values: &[f32], [i, j, k]: [i64; 3]) -> f32 {
        let at = |v: i64, n: usize| {
            if self.periodic {
                v.rem_euclid(n as i64) as usize
            } else {
                v.clamp(0, n as i64 - 1) as usize
            }
        };
        let point = [at(i, self.dims[0]), at(j, self.dims[1]), at(k, self.dims[2])];
        values[self.index(point)]
    }

    /// A field at fractional coordinates of the box, interpolated
    /// trilinearly between the eight grid points around it.
    pub fn sample(&self, field: usize, fractional: DVec3) -> f32 {
        self.interpolate(&self.fields[field].values, fractional)
    }

    /// `values` (one per grid point, a field or one made from fields) at
    /// fractional coordinates of the box, like [`sample`](Self::sample).
    pub fn interpolate(&self, values: &[f32], fractional: DVec3) -> f32 {
        let n = self.intervals();
        let g =
            [fractional.x * n[0] as f64, fractional.y * n[1] as f64, fractional.z * n[2] as f64];
        let base = g.map(|v| v.floor() as i64);
        let t = [0, 1, 2].map(|a| (g[a] - base[a] as f64) as f32);
        let mut sum = 0.0;
        for corner in 0..8 {
            let d = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let weight: f32 = (0..3).map(|a| if d[a] == 1 { t[a] } else { 1.0 - t[a] }).product();
            if weight != 0.0 {
                let p = [0, 1, 2].map(|a| base[a] + i64::from(d[a]));
                sum += weight * self.value_in(values, p);
            }
        }
        sum
    }

    /// Integrals of `fields` (values on this grid) over the sphere of
    /// `radius` Å around `center` (Cartesian). Each grid point stands for
    /// the cell around it; a cell the sphere's surface cuts counts the
    /// share of it inside, or, if cells are not much smaller than the
    /// sphere, is split into 4×4×4 parts valued by trilinear interpolation. A periodic grid
    /// repeats beyond its box (the sphere may reach into its images); a
    /// grid that does not repeat counts nothing outside its box.
    pub fn sphere_integrals(
        &self,
        fields: &[&[f32]],
        center: DVec3,
        radius: f64,
    ) -> SphereIntegral {
        use rayon::prelude::*;
        let n = self.intervals();
        let [s0, s1, s2] = self.steps();
        let inverse = self.matrix().inverse();
        let middle = inverse * (center - self.origin);
        let radius = radius.max(0.0);
        // Half the longest diagonal of a cell: points this far from the
        // surface have their whole cell on one side.
        let half = 0.5
            * [s0 + s1 + s2, s0 + s1 - s2, s0 - s1 + s2, -s0 + s1 + s2]
                .iter()
                .map(|d| d.length())
                .fold(0.0, f64::max);
        let range = |a: usize| -> (i64, i64) {
            // The sphere's reach along fractional axis a is the radius
            // times the length of row a of the inverse matrix.
            let row = DVec3::new(inverse.x_axis[a], inverse.y_axis[a], inverse.z_axis[a]);
            let reach = (radius + half) * row.length();
            let lo = ((middle[a] - reach) * n[a] as f64).floor() as i64 - 1;
            let hi = ((middle[a] + reach) * n[a] as f64).ceil() as i64 + 1;
            if self.periodic { (lo, hi) } else { (lo.max(0), hi.min(self.dims[a] as i64 - 1)) }
        };
        let ranges = [range(0), range(1), range(2)];
        let cell = self.box_volume().abs() / (n[0] * n[1] * n[2]) as f64;
        // Trapezoid weights at the faces of a grid that does not repeat.
        let edge = |i: i64, a: usize| {
            if !self.periodic && (i == 0 || i == self.dims[a] as i64 - 1) { 0.5 } else { 1.0 }
        };
        let wrap = |i: i64, a: usize| i.rem_euclid(self.dims[a] as i64) as usize;
        let parts = SPHERE_PARTS as f64;
        let part_weight = 1.0 / parts.powi(3);
        // Cells much smaller than the sphere: a cell its surface cuts counts
        // the share of it inside the tangent plane there (linear across the
        // cell's width along the radius, so unbiased), valued at its point.
        // Larger ones are split into 4×4×4 parts valued by interpolation.
        let split = half > radius / 16.0;
        let reach = radius + half;
        let along = s0.length_squared();
        let slab = |k: i64| -> (Vec<f64>, f64) {
            let mut sums = vec![0.0; fields.len()];
            let mut inside = 0.0;
            let add = |sums: &mut [f64], weight: f64, index: usize| {
                for (sum, values) in sums.iter_mut().zip(fields) {
                    *sum += weight * f64::from(values[index]);
                }
            };
            for j in ranges[1].0..=ranges[1].1 {
                let base = self.origin + s1 * j as f64 + s2 * k as f64;
                // The points of this row within reach: a quadratic in i.
                let q = base - center;
                let b = q.dot(s0);
                let discriminant = b * b - along * (q.length_squared() - reach * reach);
                if discriminant < 0.0 {
                    continue;
                }
                let root = discriminant.sqrt();
                let first = (((-b - root) / along).floor() as i64).max(ranges[0].0);
                let last = (((-b + root) / along).ceil() as i64).min(ranges[0].1);
                for i in first..=last {
                    let p = base + s0 * i as f64;
                    let d = p.distance(center);
                    if d >= reach {
                        continue;
                    }
                    let w = edge(i, 0) * edge(j, 1) * edge(k, 2);
                    let index = self.index([wrap(i, 0), wrap(j, 1), wrap(k, 2)]);
                    if d <= radius - half {
                        add(&mut sums, w, index);
                        inside += w;
                        continue;
                    }
                    if !split {
                        let normal = (p - center) / d;
                        let width =
                            s0.dot(normal).abs() + s1.dot(normal).abs() + s2.dot(normal).abs();
                        let share = (0.5 + (radius - d) / width).clamp(0.0, 1.0);
                        add(&mut sums, w * share, index);
                        inside += w * share;
                        continue;
                    }
                    for c in 0..SPHERE_PARTS {
                        for b in 0..SPHERE_PARTS {
                            for a in 0..SPHERE_PARTS {
                                let t = [a, b, c].map(|x| (x as f64 + 0.5) / parts - 0.5);
                                let q = p + s0 * t[0] + s1 * t[1] + s2 * t[2];
                                if q.distance(center) > radius {
                                    continue;
                                }
                                let g = [i as f64 + t[0], j as f64 + t[1], k as f64 + t[2]];
                                let fractional = DVec3::new(
                                    g[0] / n[0] as f64,
                                    g[1] / n[1] as f64,
                                    g[2] / n[2] as f64,
                                );
                                if !self.periodic
                                    && (fractional.min_element() < 0.0
                                        || fractional.max_element() > 1.0)
                                {
                                    continue;
                                }
                                for (sum, values) in sums.iter_mut().zip(fields) {
                                    *sum += part_weight
                                        * f64::from(self.interpolate(values, fractional));
                                }
                                inside += part_weight;
                            }
                        }
                    }
                }
            }
            (sums, inside)
        };
        let (sums, inside) = (ranges[2].0..=ranges[2].1).into_par_iter().map(slab).reduce(
            || (vec![0.0; fields.len()], 0.0),
            |(mut a, x), (b, y)| {
                a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
                (a, x + y)
            },
        );
        SphereIntegral { integrals: sums.iter().map(|s| s * cell).collect(), volume: inside * cell }
    }

    /// The integral of `values` over the whole box (the cell, for a
    /// periodic grid), in their unit times Å³.
    pub fn box_integral(&self, values: &[f32]) -> f64 {
        use rayon::prelude::*;
        let n = self.intervals();
        let cell = self.box_volume().abs() / (n[0] * n[1] * n[2]) as f64;
        if self.periodic {
            return values.par_iter().map(|&v| f64::from(v)).sum::<f64>() * cell;
        }
        let [nx, ny, nz] = self.dims;
        let edge = |i: usize, n: usize| if i == 0 || i == n - 1 { 0.5 } else { 1.0 };
        let sum: f64 = values
            .par_iter()
            .enumerate()
            .map(|(index, &v)| {
                let (i, j, k) = (index % nx, (index / nx) % ny, index / (nx * ny));
                edge(i, nx) * edge(j, ny) * edge(k, nz) * f64::from(v)
            })
            .sum();
        sum * cell
    }

    /// Minimum, maximum and mean of a field.
    pub fn stats(&self, field: usize) -> FieldStats {
        FieldStats::of(&self.fields[field].values)
    }

    /// The value below which a fraction `q` (0 to 1) of the field's
    /// |values| (`absolute`) or values lie, from up to a million evenly
    /// spaced samples.
    pub fn quantile(&self, field: usize, q: f64, absolute: bool) -> f32 {
        quantile(&self.fields[field].values, q, absolute)
    }

    /// A level that shows a field well (see [`default_level`]).
    pub fn default_level(&self, field: usize) -> f32 {
        default_level(&self.fields[field].values)
    }
    /// Spin up and spin down from a total and a magnetization field
    /// (`(total ± magnetization) / 2`), as two new fields.
    pub fn spin_channels(&self, total: usize, magnetization: usize) -> [Field; 2] {
        use rayon::prelude::*;
        let t = &self.fields[total].values;
        let m = &self.fields[magnetization].values;
        let channel =
            |sign: f32| t.par_iter().zip(m).map(|(&t, &m)| 0.5 * (t + sign * m)).collect();
        [
            Field { name: "spin up".into(), values: channel(1.0) },
            Field { name: "spin down".into(), values: channel(-1.0) },
        ]
    }

    /// The volume on a grid `factor` times coarser along each edge, so very
    /// large grids fit a GPU. Each new point averages the old ones around
    /// it with a tent filter as wide as the new spacing. The box stays the
    /// same, and so does periodicity.
    pub fn downsampled(&self, factor: usize) -> Self {
        let fields = self
            .fields
            .iter()
            .map(|f| Field { name: f.name.clone(), values: self.downsample(&f.values, factor) })
            .collect();
        Self { dims: self.downsampled_dims(factor), fields, ..self.geometry() }
    }

    /// Points per axis of the grid `factor` times coarser.
    pub fn downsampled_dims(&self, factor: usize) -> [usize; 3] {
        let factor = factor.max(1);
        if self.periodic {
            self.dims.map(|n| n.div_ceil(factor))
        } else {
            self.dims.map(|n| (n - 1).div_ceil(factor) + 1)
        }
    }

    /// The volume's box and grid without its fields.
    fn geometry(&self) -> Self {
        Self {
            quantity: self.quantity,
            dims: self.dims,
            origin: self.origin,
            edges: self.edges,
            periodic: self.periodic,
            fields: Vec::new(),
        }
    }

    /// `values`, one per grid point (a field or one made from fields), on
    /// the grid `factor` times coarser (see [`downsampled`](Self::downsampled)).
    pub fn downsample(&self, values: &[f32], factor: usize) -> Vec<f32> {
        use rayon::prelude::*;
        let dims = self.downsampled_dims(factor);
        let new = Self { dims, ..self.geometry() };
        let (old, fresh) = (self.intervals(), new.intervals());
        // Old grid steps per new one, and so the tent's half-width.
        let scale = [0, 1, 2].map(|a| old[a] as f64 / fresh[a] as f64);
        let [nx, ny, _] = dims;
        let taps = |c: f64, r: f64| -> Vec<(i64, f64)> {
            let lo = (c - r).floor() as i64 + 1;
            let hi = (c + r).ceil() as i64 - 1;
            let mut taps: Vec<(i64, f64)> =
                (lo..=hi).map(|x| (x, 1.0 - (x as f64 - c).abs() / r)).collect();
            taps.retain(|&(_, w)| w > 0.0);
            if taps.is_empty() {
                taps.push((c.round() as i64, 1.0));
            }
            taps
        };
        (0..new.len())
            .into_par_iter()
            .map(|index| {
                let p = [index % nx, (index / nx) % ny, index / (nx * ny)];
                let t = [0, 1, 2].map(|a| taps(p[a] as f64 * scale[a], scale[a]));
                let (mut sum, mut weights) = (0.0f64, 0.0f64);
                for &(z, wz) in &t[2] {
                    for &(y, wy) in &t[1] {
                        for &(x, wx) in &t[0] {
                            let v = self.value_in(values, [x, y, z]);
                            if v.is_finite() {
                                let w = wx * wy * wz;
                                sum += w * f64::from(v);
                                weights += w;
                            }
                        }
                    }
                }
                if weights > 0.0 { (sum / weights) as f32 } else { f32::NAN }
            })
            .collect()
    }
}

impl FieldStats {
    /// Minimum, maximum and mean of `values`, leaving out those that are
    /// not finite.
    pub fn of(values: &[f32]) -> Self {
        use rayon::prelude::*;
        let (min, max, sum, count) = values
            .par_chunks(1 << 16)
            .map(|chunk| {
                let mut acc = (f32::INFINITY, f32::NEG_INFINITY, 0.0f64, 0usize);
                for &v in chunk.iter().filter(|v| v.is_finite()) {
                    acc.0 = acc.0.min(v);
                    acc.1 = acc.1.max(v);
                    acc.2 += f64::from(v);
                    acc.3 += 1;
                }
                acc
            })
            .reduce(
                || (f32::INFINITY, f32::NEG_INFINITY, 0.0, 0),
                |a, b| (a.0.min(b.0), a.1.max(b.1), a.2 + b.2, a.3 + b.3),
            );
        if count == 0 {
            return Self { min: 0.0, max: 0.0, mean: 0.0, abs_max: 0.0, non_finite: values.len() };
        }
        Self {
            min,
            max,
            mean: sum / count as f64,
            abs_max: min.abs().max(max.abs()),
            non_finite: values.len() - count,
        }
    }
}

/// The value below which a fraction `q` (0 to 1) of `values` (their
/// absolute values, if `absolute`) lie, from up to a million evenly spaced
/// samples.
pub fn quantile(values: &[f32], q: f64, absolute: bool) -> f32 {
    const SAMPLES: usize = 1 << 20;
    let stride = values.len().div_ceil(SAMPLES).max(1);
    let mut sample: Vec<f32> = values
        .iter()
        .step_by(stride)
        .filter(|v| v.is_finite())
        .map(|&v| if absolute { v.abs() } else { v })
        .collect();
    if sample.is_empty() {
        return 0.0;
    }
    let at = ((sample.len() - 1) as f64 * q.clamp(0.0, 1.0)).round() as usize;
    let (_, value, _) = sample.select_nth_unstable_by(at, f32::total_cmp);
    *value
}

/// A level that shows `values` well: for values of one sign, the one 80 %
/// of the grid lies below (so the surface wraps the densest fifth); for
/// signed values, the |value| 95 % of the grid lies below, drawn as a
/// positive and a negative lobe. Never zero.
pub fn default_level(values: &[f32]) -> f32 {
    let stats = FieldStats::of(values);
    let level =
        if stats.signed() { quantile(values, 0.95, true) } else { quantile(values, 0.80, false) };
    let floor = stats.abs_max * 1e-3;
    if level.abs() > floor || floor == 0.0 {
        if level == 0.0 { 1e-6 } else { level }
    } else {
        floor.copysign(level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(n: usize, periodic: bool, f: impl Fn(DVec3) -> f32) -> Volume {
        let edges = [DVec3::X * 4.0, DVec3::Y * 4.0, DVec3::Z * 4.0];
        let mut volume = Volume {
            quantity: Quantity::ChargeDensity,
            dims: [n; 3],
            origin: DVec3::ZERO,
            edges,
            periodic,
            fields: vec![Field { name: "total".into(), values: vec![0.0; n * n * n] }],
        };
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let p = volume.position([i as i64, j as i64, k as i64]);
                    let index = volume.index([i, j, k]);
                    volume.fields[0].values[index] = f(p);
                }
            }
        }
        volume
    }

    #[test]
    fn grids_place_points_and_wrap() {
        let v = cube(8, true, |p| p.x as f32);
        assert_eq!(v.steps()[0], DVec3::X * 0.5);
        assert_eq!(v.position([2, 0, 0]), DVec3::new(1.0, 0.0, 0.0));
        assert_eq!(v.value(0, [9, 0, 0]), v.value(0, [1, 0, 0]));
        assert_eq!(v.value(0, [-1, 0, 0]), 3.5);
        // Halfway between points 1 and 2 (x = 0.5 and 1.0).
        assert!((v.sample(0, DVec3::new(0.1875, 0.0, 0.0)) - 0.75).abs() < 1e-6);
        let open = cube(9, false, |p| p.x as f32);
        assert_eq!(open.steps()[0], DVec3::X * 0.5);
        assert_eq!(open.position([8, 0, 0]).x, 4.0);
        assert_eq!(open.value(0, [12, 0, 0]), 4.0);
        assert!(open.validate().is_ok());
        let bad = Volume { dims: [9, 9, 8], ..open };
        assert!(matches!(bad.validate(), Err(VolumeError::WrongLength { .. })));
    }

    #[test]
    fn stats_levels_and_spin_channels() {
        let v = cube(16, true, |p| (-(p - DVec3::splat(2.0)).length_squared()).exp() as f32);
        let s = v.stats(0);
        assert!(s.max > 0.9 && s.min >= 0.0 && !s.signed());
        let level = v.default_level(0);
        let above = v.fields[0].values.iter().filter(|&&x| x > level).count();
        let fraction = above as f64 / v.len() as f64;
        assert!((0.15..0.25).contains(&fraction), "{fraction}");

        let orbital = cube(16, true, |p| {
            ((p.x - 2.0) * (-(p - DVec3::splat(2.0)).length_squared()).exp()) as f32
        });
        assert!(orbital.stats(0).signed());
        assert!(orbital.default_level(0) > 0.0);

        let mut spin = cube(4, true, |_| 3.0);
        spin.fields.push(Field { name: "magnetization".into(), values: vec![1.0; 64] });
        let [up, down] = spin.spin_channels(0, 1);
        assert_eq!((up.values[0], down.values[0]), (2.0, 1.0));
    }

    #[test]
    fn sphere_integrals_measure_volume_and_charge() {
        use std::f64::consts::PI;
        // A constant 1 measures the sphere's volume, also across the
        // periodic boundary (a sphere around a corner).
        let one = cube(40, true, |_| 1.0);
        let values = [one.fields[0].values.as_slice()];
        for center in [DVec3::splat(2.0), DVec3::new(0.1, 3.9, 0.0)] {
            let r = 1.3;
            let s = one.sphere_integrals(&values, center, r);
            let exact = 4.0 / 3.0 * PI * r.powi(3);
            assert!((s.integrals[0] / exact - 1.0).abs() < 2e-3, "{center}: {s:?}");
            assert!((s.volume / exact - 1.0).abs() < 2e-3);
        }
        // Fine grids weigh cut cells by the share inside.
        let fine = cube(100, true, |_| 1.0);
        let r = 1.3;
        let s = fine.sphere_integrals(
            &[fine.fields[0].values.as_slice()],
            DVec3::new(0.3, 2.0, 3.9),
            r,
        );
        let exact = 4.0 / 3.0 * PI * r.powi(3);
        assert!((s.volume / exact - 1.0).abs() < 1e-3, "{s:?} vs {exact}");
        // A normalized Gaussian: the share inside 2σ.
        let sigma: f64 = 0.35;
        let c = DVec3::new(2.05, 1.9, 2.1);
        let norm = (2.0 * PI).powf(1.5) * sigma.powi(3);
        let gauss = cube(48, true, |p| {
            ((-(p - c).length_squared() / (2.0 * sigma * sigma)).exp() / norm) as f32
        });
        let g = [gauss.fields[0].values.as_slice(), one.fields[0].values.as_slice()];
        // The second field is on another grid: only the first is used.
        let s = gauss.sphere_integrals(&g[..1], c, 2.0 * sigma);
        let x: f64 = 2.0f64;
        // P(|X| < 2σ) for a 3D normal: erf(x/√2) − √(2/π) x e^(−x²/2),
        // erf(√2) = 0.954499736.
        let share = 0.954_499_736 - (2.0 / PI).sqrt() * x * (-x * x / 2.0).exp();
        assert!((s.integrals[0] - share).abs() < 5e-3, "{} vs {share}", s.integrals[0]);
        let fine = cube(100, true, |p| {
            ((-(p - c).length_squared() / (2.0 * sigma * sigma)).exp() / norm) as f32
        });
        let s = fine.sphere_integrals(&[fine.fields[0].values.as_slice()], c, 2.0 * sigma);
        assert!((s.integrals[0] - share).abs() < 2e-3, "{} vs {share}", s.integrals[0]);
        assert!((gauss.box_integral(&gauss.fields[0].values) - 1.0).abs() < 1e-4);
        // A grid that does not repeat counts only what lies in its box.
        let open = cube(41, false, |_| 1.0);
        let corner = open.sphere_integrals(&[open.fields[0].values.as_slice()], DVec3::ZERO, 1.0);
        let eighth = PI / 6.0;
        assert!((corner.integrals[0] / eighth - 1.0).abs() < 0.02, "{corner:?}");
        assert!((open.box_integral(&open.fields[0].values) - 64.0).abs() < 1e-9);
    }

    #[test]
    fn downsampling_keeps_the_box_and_spacing() {
        let flat = cube(8, true, |_| 2.0).downsampled(2);
        assert_eq!(flat.dims, [4; 3]);
        assert_eq!(flat.steps()[0], DVec3::X);
        assert!(flat.validate().is_ok());
        assert!(flat.fields[0].values.iter().all(|&v| (v - 2.0).abs() < 1e-6));
        // A ramp stays a ramp inside the grid.
        let open = cube(9, false, |p| p.x as f32).downsampled(2);
        assert_eq!(open.dims, [5; 3]);
        assert_eq!(open.position([4, 0, 0]).x, 4.0);
        for i in 1..4 {
            let v = open.fields[0].values[open.index([i, 2, 2])];
            assert!((v - i as f32).abs() < 1e-5, "{i}: {v}");
        }
        // Sizes that do not divide still give an even grid over the box.
        let odd = cube(9, true, |_| 1.0).downsampled(2);
        assert_eq!(odd.dims, [5; 3]);
        assert!((odd.steps()[0].x - 0.8).abs() < 1e-12);
    }
}
