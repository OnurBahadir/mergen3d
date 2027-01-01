//! Molecular-dynamics runs (Phase 7e): the temperature, the lengths of the
//! bonds followed through the run, the radial distribution averaged over
//! frames, and the mean squared displacement with the diffusion coefficient.
//!
//! The caller reads the frames; an [`Unwrapper`] follows the atoms across
//! the cell's faces and a [`Track`] keeps where they went, in single
//! precision relative to the first frame. Everything but energies and
//! velocities is computed from it.
//!
//! The temperature is T = 2 E_kin / (N_f k_B). The mean squared
//! displacement is either that from one frame,
//!
//! MSD(t) = ⟨|r_i(t₀ + t) − r_i(t₀)|²⟩_i,
//!
//! or its average over every start t₀ of the range. In d dimensions free
//! diffusion gives MSD = 2 d D t (Einstein), so D is the slope of a fit
//! over 2d. [`Fit::exponent`], α of MSD ∝ t^α over the same times, tells
//! diffusion (α ≈ 1) from atoms vibrating in place (α ≈ 0).

use glam::{DMat3, DVec3};
use mergen3d_core::{Element, Lattice, Structure};
use rayon::prelude::*;

use crate::rdf::{Rdf, RdfError, RdfMean, RdfSettings, rdf};

/// k_B in eV/K (CODATA 2018, exact).
pub const BOLTZMANN: f64 = 8.617_333_262e-5;
/// 1 u·(Å/fs)² in eV.
pub const U_A2_FS2: f64 = 103.642_696_5;
/// 1 Å²/ps in cm²/s.
pub const A2_PS_IN_CM2_S: f64 = 1e-4;

/// ½ Σ m v² in u times the velocity unit squared.
pub fn kinetic_sum(velocities: &[DVec3], masses: &[f64]) -> f64 {
    0.5 * velocities
        .par_iter()
        .zip(masses)
        .with_min_len(1 << 12)
        .map(|(v, m)| m * v.length_squared())
        .sum::<f64>()
}

/// The temperature in K of `kinetic` eV in `freedoms` degrees of freedom.
pub fn temperature(kinetic: f64, freedoms: usize) -> Option<f64> {
    (freedoms > 0).then_some(2.0 * kinetic / (freedoms as f64 * BOLTZMANN))
}

/// Mean and standard deviation (of the values, not of the mean).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    pub mean: f64,
    pub deviation: f64,
}

/// The mean and spread of `values`; `None` of none.
pub fn spread(values: impl Iterator<Item = f64> + Clone) -> Option<Spread> {
    let n = values.clone().count();
    if n == 0 {
        return None;
    }
    let mean = values.clone().sum::<f64>() / n as f64;
    let variance = values.map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
    Some(Spread { mean, deviation: variance.sqrt() })
}

/// Follows atoms across the faces of the cell: an atom that jumps by more
/// than half a cell between frames has crossed a periodic face.
#[derive(Clone, Debug)]
pub struct Unwrapper {
    pbc: [bool; 3],
    /// Fractions in the frame before, and the cells crossed until then.
    before: Vec<DVec3>,
    images: Vec<[i32; 3]>,
}

impl Unwrapper {
    pub fn new(pbc: [bool; 3]) -> Self {
        Self { pbc, before: Vec::new(), images: Vec::new() }
    }

    /// The unwrapped positions of the next frame; `given` are the cells
    /// crossed when the file says them.
    pub fn next(
        &mut self,
        positions: &[DVec3],
        lattice: Option<&Lattice>,
        given: Option<&[[i32; 3]]>,
    ) -> Vec<DVec3> {
        let Some(lattice) = lattice else { return positions.to_vec() };
        let m = lattice.matrix();
        let shift = |n: &[i32; 3]| m * DVec3::from(n.map(f64::from));
        if let Some(given) = given {
            return positions.par_iter().zip(given).map(|(p, n)| *p + shift(n)).collect();
        }
        let inverse = m.inverse();
        let now: Vec<DVec3> = positions.par_iter().map(|p| inverse * *p).collect();
        if self.before.len() == now.len() {
            let pbc = self.pbc;
            self.images.par_iter_mut().zip(&now).zip(&self.before).for_each(|((n, q), p)| {
                let d = *q - *p;
                for axis in 0..3 {
                    if pbc[axis] {
                        n[axis] -= d[axis].round() as i32;
                    }
                }
            });
        } else {
            self.images = vec![[0; 3]; now.len()];
        }
        self.before = now;
        positions.par_iter().zip(&self.images).map(|(p, n)| *p + shift(n)).collect()
    }
}

/// The bonds of one pair of elements, as the first frame has them.
#[derive(Clone, Debug, PartialEq)]
pub struct BondKind {
    pub a: Element,
    pub b: Element,
    /// The two atoms and the cell the second is in.
    pub bonds: Vec<(u32, u32, [i32; 3])>,
}

impl BondKind {
    /// `Sc–S`.
    pub fn name(&self) -> String {
        format!("{}–{}", self.a.symbol(), self.b.symbol())
    }

    /// The bonds by pair of elements, cations first, in the order of the
    /// elements in `elements`.
    pub fn group(
        elements: &[Element],
        bonds: impl Iterator<Item = (u32, u32, [i32; 3])>,
    ) -> Vec<Self> {
        let mut order: Vec<Element> = Vec::new();
        for e in elements {
            if !order.contains(e) {
                order.push(*e);
            }
        }
        order.sort_by_key(|e| e.is_anion_former());
        let rank = |e: Element| order.iter().position(|o| *o == e).unwrap_or(0);
        let mut kinds: Vec<Self> = Vec::new();
        for (i, j, image) in bonds {
            let (mut a, mut b) = (elements[i as usize], elements[j as usize]);
            if rank(a) > rank(b) {
                (a, b) = (b, a);
            }
            match kinds.iter_mut().find(|k| (k.a, k.b) == (a, b)) {
                Some(kind) => kind.bonds.push((i, j, image)),
                None => kinds.push(Self { a, b, bonds: vec![(i, j, image)] }),
            }
        }
        kinds.sort_by_key(|k| (rank(k.a), rank(k.b)));
        kinds
    }

    /// The bonds' lengths in a frame of unwrapped positions.
    pub fn lengths(&self, unwrapped: &[DVec3], cell: Option<&DMat3>) -> Lengths {
        let (sum, min, max) = self
            .bonds
            .par_iter()
            .with_min_len(1 << 12)
            .map(|&(a, b, image)| {
                let shift = cell.map_or(DVec3::ZERO, |m| *m * DVec3::from(image.map(f64::from)));
                let d = (unwrapped[b as usize] + shift - unwrapped[a as usize]).length();
                (d, d, d)
            })
            .reduce(|| (0.0, f64::INFINITY, 0.0), |x, y| (x.0 + y.0, x.1.min(y.1), x.2.max(y.2)));
        Lengths { mean: sum / self.bonds.len().max(1) as f64, min, max }
    }
}

/// The lengths of one kind of bond in a frame, Å.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lengths {
    pub mean: f64,
    pub min: f64,
    pub max: f64,
}

/// Where every atom went, at evenly picked frames of a run.
#[derive(Clone, Debug)]
pub struct Track {
    pub elements: Vec<Element>,
    pub masses: Vec<f64>,
    /// The run's frame of each frame kept.
    pub frames: Vec<usize>,
    /// The cell at each, if the run has one.
    pub cells: Vec<Option<Lattice>>,
    /// Positions in the first frame, Å.
    first: Vec<DVec3>,
    /// Displacements from there, frame after frame.
    moved: Vec<[f32; 3]>,
}

impl Track {
    pub fn new(elements: Vec<Element>, masses: Vec<f64>) -> Self {
        Self {
            elements,
            masses,
            frames: Vec::new(),
            cells: Vec::new(),
            first: Vec::new(),
            moved: Vec::new(),
        }
    }

    /// Frames to step by so that `frames` of `atoms` atoms fit in `bytes`
    /// and are at most `most`.
    pub fn stride(atoms: usize, frames: usize, bytes: usize, most: usize) -> usize {
        let fit = (bytes / (atoms.max(1) * size_of::<[f32; 3]>())).clamp(2, most.max(2));
        frames.div_ceil(fit).max(1)
    }

    pub fn push(&mut self, frame: usize, unwrapped: &[DVec3], cell: Option<Lattice>) {
        if self.first.is_empty() {
            self.first = unwrapped.to_vec();
        }
        self.frames.push(frame);
        self.cells.push(cell);
        self.moved
            .extend(unwrapped.iter().zip(&self.first).map(|(p, q)| (*p - *q).as_vec3().to_array()));
    }

    pub fn atom_count(&self) -> usize {
        self.elements.len()
    }

    /// The frames kept at index `k`: one displacement per atom.
    fn at(&self, k: usize) -> &[[f32; 3]] {
        let n = self.atom_count();
        &self.moved[k * n..(k + 1) * n]
    }

    /// The unwrapped position of `atom` at the `k`th frame kept.
    pub fn position(&self, k: usize, atom: usize) -> DVec3 {
        self.first[atom] + DVec3::from(self.at(k)[atom].map(f64::from))
    }

    /// Indices of the kept frames from run frame `from` to `to`.
    pub fn within(&self, [from, to]: [usize; 2]) -> std::ops::Range<usize> {
        let start = self.frames.partition_point(|f| *f < from);
        start..self.frames.partition_point(|f| *f <= to).max(start)
    }

    /// The displacements' mean at each frame of `range`, weighed by mass
    /// (by count when no atom has one).
    fn drift(&self, range: std::ops::Range<usize>) -> Vec<DVec3> {
        let total: f64 = self.masses.iter().sum();
        let n = self.atom_count().max(1) as f64;
        range
            .into_par_iter()
            .map(|k| {
                let moved = self.at(k).iter().map(|d| DVec3::from(d.map(f64::from)));
                if total > 0.0 {
                    moved.zip(&self.masses).map(|(d, m)| d * *m).sum::<DVec3>() / total
                } else {
                    moved.sum::<DVec3>() / n
                }
            })
            .collect()
    }
}

/// From where displacements are counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Averaged over every frame of the range as the start; times up to
    /// half the range.
    Every,
    /// From the range's first frame.
    First,
}

/// Which part of the displacements counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Directions {
    Space,
    /// In the plane of a and b.
    Plane,
    /// Along the normal of that plane.
    Normal,
}

impl Directions {
    pub fn dimensions(self) -> usize {
        match self {
            Self::Space => 3,
            Self::Plane => 2,
            Self::Normal => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsdSettings {
    pub start: Start,
    pub directions: Directions,
    /// Takes out the motion of the center of mass.
    pub still: bool,
}

impl Default for MsdSettings {
    fn default() -> Self {
        Self { start: Start::Every, directions: Directions::Space, still: true }
    }
}

/// Mean squared displacements in Å², at lags counted in kept frames: 0, 1,
/// 2, …
#[derive(Clone, Debug, PartialEq)]
pub struct Msd {
    pub settings: MsdSettings,
    /// Each element with its atoms and curve, in the order they appear.
    pub elements: Vec<(Element, usize, Vec<f64>)>,
    pub total: Vec<f64>,
}

/// The mean squared displacement over the kept frames `range` of `track`.
/// `None` when they are fewer than two, or `go_on` turns false on the way.
pub fn msd(
    track: &Track,
    range: std::ops::Range<usize>,
    settings: MsdSettings,
    go_on: impl Fn() -> bool + Sync,
) -> Option<Msd> {
    let count = range.len();
    if count < 2 || track.atom_count() == 0 {
        return None;
    }
    let lags = match settings.start {
        Start::Every => count / 2 + 1,
        Start::First => count,
    };
    let drift = if settings.still { track.drift(range.clone()) } else { vec![DVec3::ZERO; count] };
    let drift: Vec<[f32; 3]> = drift.iter().map(|d| d.as_vec3().to_array()).collect();
    // The normal of a and b; z without a cell.
    let normal = track.cells[range.start]
        .map(|l| {
            let m = l.matrix();
            m.x_axis.cross(m.y_axis).normalize_or(DVec3::Z)
        })
        .unwrap_or(DVec3::Z)
        .as_vec3()
        .to_array();

    let mut kinds: Vec<(Element, usize)> = Vec::new();
    let kind: Vec<usize> = track
        .elements
        .iter()
        .map(|e| {
            let at = kinds.iter().position(|(k, _)| k == e).unwrap_or_else(|| {
                kinds.push((*e, 0));
                kinds.len() - 1
            });
            kinds[at].1 += 1;
            at
        })
        .collect();

    let sums = (0..track.atom_count())
        .into_par_iter()
        .fold(
            || (vec![0.0f64; kinds.len() * lags], [vec![0.0f32; count], vec![], vec![]]),
            |(mut sums, mut path), atom| {
                if !go_on() {
                    return (sums, path);
                }
                // The atom's path as one list per direction that counts.
                let used = match settings.directions {
                    Directions::Normal => 1,
                    _ => 3,
                };
                for list in &mut path[..used] {
                    list.resize(count, 0.0);
                }
                for (k, from) in range.clone().enumerate() {
                    let d = track.at(from)[atom];
                    let mut d = [d[0] - drift[k][0], d[1] - drift[k][1], d[2] - drift[k][2]];
                    let along = d[0] * normal[0] + d[1] * normal[1] + d[2] * normal[2];
                    match settings.directions {
                        Directions::Space => {}
                        Directions::Plane => {
                            for axis in 0..3 {
                                d[axis] -= along * normal[axis];
                            }
                        }
                        Directions::Normal => d[0] = along,
                    }
                    for axis in 0..used {
                        path[axis][k] = d[axis];
                    }
                }
                let curve = &mut sums[kind[atom] * lags..(kind[atom] + 1) * lags];
                for (lag, sum) in curve.iter_mut().enumerate().skip(1) {
                    for list in &path[..used] {
                        *sum += match settings.start {
                            Start::Every => {
                                squares(&list[lag..], &list[..count - lag]) / (count - lag) as f64
                            }
                            Start::First => f64::from(list[lag] - list[0]).powi(2),
                        };
                    }
                }
                (sums, path)
            },
        )
        .map(|(sums, _)| sums)
        .reduce(
            || vec![0.0; kinds.len() * lags],
            |mut a, b| {
                a.iter_mut().zip(&b).for_each(|(x, y)| *x += y);
                a
            },
        );
    if !go_on() {
        return None;
    }
    let atoms = track.atom_count() as f64;
    let total =
        (0..lags).map(|l| (0..kinds.len()).map(|k| sums[k * lags + l]).sum::<f64>() / atoms);
    let total = total.collect();
    let elements = kinds
        .iter()
        .enumerate()
        .map(|(k, &(e, n))| {
            let curve = sums[k * lags..(k + 1) * lags].iter().map(|s| s / n as f64).collect();
            (e, n, curve)
        })
        .collect();
    Some(Msd { settings, elements, total })
}

/// Σ (a − b)², eight at a time.
fn squares(a: &[f32], b: &[f32]) -> f64 {
    let (a8, a_rest) = a.as_chunks::<8>();
    let (b8, b_rest) = b.as_chunks::<8>();
    let mut sums = [0.0f32; 8];
    for (x, y) in a8.iter().zip(b8) {
        for i in 0..8 {
            let d = x[i] - y[i];
            sums[i] += d * d;
        }
    }
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(x, y)| (x - y) * (x - y)).sum();
    sums.iter().map(|s| f64::from(*s)).sum::<f64>() + f64::from(rest)
}

/// A straight line through a mean squared displacement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// Å² per ps.
    pub slope: f64,
    /// Å².
    pub intercept: f64,
    /// α of MSD ∝ t^α over the same times.
    pub exponent: f64,
    /// D = slope / 2d, in cm²/s.
    pub diffusion: f64,
}

/// Below this exponent atoms vibrate in place rather than wander.
pub const BOUND_EXPONENT: f64 = 0.5;

impl Fit {
    /// Whether the atoms only vibrate in place, so that D means nothing.
    pub fn is_bound(&self) -> bool {
        self.exponent < BOUND_EXPONENT || self.slope <= 0.0
    }
}

/// Least squares through the points (time in ps, MSD in Å²) in `dimensions`
/// dimensions; `None` of fewer than three.
pub fn fit(points: &[[f64; 2]], dimensions: usize) -> Option<Fit> {
    let line = |points: &[[f64; 2]]| {
        let n = points.len() as f64;
        let x = points.iter().map(|p| p[0]).sum::<f64>() / n;
        let y = points.iter().map(|p| p[1]).sum::<f64>() / n;
        let xx: f64 = points.iter().map(|p| (p[0] - x).powi(2)).sum();
        let xy: f64 = points.iter().map(|p| (p[0] - x) * (p[1] - y)).sum();
        (xx > 0.0).then_some((xy / xx, y - xy / xx * x))
    };
    if points.len() < 3 {
        return None;
    }
    let (slope, intercept) = line(points)?;
    let logs: Vec<[f64; 2]> = points
        .iter()
        .filter(|p| p[0] > 0.0 && p[1] > 0.0)
        .map(|p| [p[0].ln(), p[1].ln()])
        .collect();
    let exponent = if logs.len() < 3 { 0.0 } else { line(&logs).map_or(0.0, |l| l.0) };
    let diffusion = slope / (2 * dimensions) as f64 * A2_PS_IN_CM2_S;
    Some(Fit { slope, intercept, exponent, diffusion })
}

/// The mean radial distribution of the kept frames `range` of `track`,
/// evenly picked when they are more than `most`, and how many were used.
/// `structure` gives the elements, occupancies and periodicity.
pub fn mean_rdf(
    track: &Track,
    range: std::ops::Range<usize>,
    structure: &Structure,
    settings: &RdfSettings,
    most: usize,
    go_on: impl Fn() -> bool + Sync,
) -> Result<Option<(Rdf, usize)>, RdfError> {
    let step = range.len().div_ceil(most.max(1)).max(1);
    let picked: Vec<usize> = range.step_by(step).collect();
    let mean = picked
        .par_iter()
        .with_max_len(1)
        .map(|&k| {
            if !go_on() {
                return Ok(RdfMean::default());
            }
            let mut frame = structure.clone();
            for (atom, p) in frame.atoms.positions_mut().iter_mut().enumerate() {
                *p = track.position(k, atom);
            }
            if let Some(cell) = track.cells[k] {
                frame.lattice = Some(cell);
            }
            let mut mean = RdfMean::default();
            mean.add(rdf(&frame, settings)?);
            Ok(mean)
        })
        .try_reduce(RdfMean::default, |a, b| Ok(a.merge(b)))?;
    Ok(if go_on() { mean.mean().map(|m| (m, picked.len())) } else { None })
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn cube(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    /// Steps of ±1 or 0 of a small generator of our own.
    fn steps(seed: &mut u64) -> f64 {
        *seed =
            seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        if *seed >> 63 == 0 { 1.0 } else { -1.0 }
    }

    /// `atoms` walking `step` Å each way every frame.
    fn walkers(atoms: usize, frames: usize, step: f64) -> Track {
        let mut track = Track::new(vec![el("Li"); atoms], vec![el("Li").mass(); atoms]);
        let mut at = vec![DVec3::ZERO; atoms];
        let mut seed = 7;
        for k in 0..frames {
            track.push(k, &at, Some(cube(10.0)));
            for p in &mut at {
                *p += DVec3::new(steps(&mut seed), steps(&mut seed), steps(&mut seed)) * step;
            }
        }
        track
    }

    #[test]
    fn temperature_follows_equipartition() {
        // One argon atom with ½ m v² = 3/2 k_B T at 300 K.
        let m = el("Ar").mass();
        let v = (3.0 * BOLTZMANN * 300.0 / (m * U_A2_FS2)).sqrt();
        let kinetic = kinetic_sum(&[DVec3::X * v], &[m]) * U_A2_FS2;
        assert!((temperature(kinetic, 3).unwrap() - 300.0).abs() < 1e-9);
        // √(3 k_B T / m) of argon at 300 K is 432.8 m/s.
        assert!((v * 1e5 - 432.8).abs() < 0.1, "{}", v * 1e5);
        assert_eq!(temperature(kinetic, 0), None);
    }

    #[test]
    fn spreads_are_of_the_values() {
        let s = spread([1.0, 2.0, 3.0, 4.0].into_iter()).unwrap();
        assert!((s.mean - 2.5).abs() < 1e-12 && (s.deviation - 1.25f64.sqrt()).abs() < 1e-12);
        assert_eq!(spread(std::iter::empty()), None);
    }

    #[test]
    fn atoms_are_followed_across_faces() {
        let cell = cube(10.0);
        let mut follow = Unwrapper::new([true, true, false]);
        // 0.9 a frame along x: wrapped at 10, twice.
        for k in 0..25 {
            let x = 0.9 * f64::from(k);
            let wrapped = DVec3::new(x % 10.0, 0.0, x % 10.0);
            let at = follow.next(&[wrapped], Some(&cell), None)[0];
            assert!((at.x - x).abs() < 1e-9, "{at}");
            // c is not periodic: z keeps what the file says.
            assert!((at.z - x % 10.0).abs() < 1e-9);
        }
        // Cells given by the file are taken as they are.
        let at = follow.next(&[DVec3::X], Some(&cell), Some(&[[2, 0, -1]]))[0];
        assert!((at - DVec3::new(21.0, 0.0, -10.0)).length() < 1e-9);
        // Molecules have no cell.
        assert_eq!(follow.next(&[DVec3::Y], None, None), [DVec3::Y]);
    }

    #[test]
    fn bonds_are_grouped_and_followed() {
        let elements = [el("O"), el("Ti"), el("O")];
        let bonds = [(0, 1, [0, 0, 0]), (1, 2, [1, 0, 0]), (0, 2, [0, 0, 0])];
        let kinds = BondKind::group(&elements, bonds.into_iter());
        let names: Vec<String> = kinds.iter().map(BondKind::name).collect();
        assert_eq!(names, ["Ti–O", "O–O"]);
        let m = cube(10.0).matrix();
        let at = [DVec3::ZERO, DVec3::X * 2.0, DVec3::X * -4.5];
        let l = kinds[0].lengths(&at, Some(&m));
        // 2 to the first oxygen, 10 − 4.5 − 2 = 3.5 to the second's image.
        assert!((l.min - 2.0).abs() < 1e-12 && (l.max - 3.5).abs() < 1e-12);
        assert!((l.mean - 2.75).abs() < 1e-12);
    }

    #[test]
    fn a_straight_flight_is_ballistic() {
        // Two atoms flying apart at 1 and 2 Å a frame: MSD = (1 + 4)/2 k².
        let mut track = Track::new(vec![el("Li"), el("O")], vec![1.0, 2.0]);
        for k in 0..11 {
            let x = k as f64;
            track.push(k, &[DVec3::X * x, DVec3::X * -2.0 * x], Some(cube(10.0)));
        }
        let free = MsdSettings { still: false, ..MsdSettings::default() };
        for start in [Start::Every, Start::First] {
            let m = msd(&track, 0..11, MsdSettings { start, ..free }, || true).unwrap();
            assert_eq!(m.total.len(), if start == Start::Every { 6 } else { 11 });
            for (k, v) in m.total.iter().enumerate() {
                assert!((v - 2.5 * (k * k) as f64).abs() < 1e-6, "{k} {v}");
            }
            assert_eq!((m.elements[0].0, m.elements[0].1), (el("Li"), 1));
            assert!((m.elements[1].2[3] - 36.0).abs() < 1e-6);
        }
        // Their center of mass drifts by (1 − 4)/3 = −1 a frame.
        let m = msd(&track, 0..11, MsdSettings::default(), || true).unwrap();
        assert!((m.elements[0].2[1] - 4.0).abs() < 1e-6 && (m.elements[1].2[1] - 1.0).abs() < 1e-6);
        let points: Vec<[f64; 2]> =
            m.total.iter().enumerate().skip(1).map(|(k, v)| [k as f64, *v]).collect();
        assert!((fit(&points, 3).unwrap().exponent - 2.0).abs() < 1e-6);
        // All of it lies in the plane of a and b.
        let part = |directions| {
            msd(&track, 0..11, MsdSettings { directions, ..free }, || true).unwrap().total[1]
        };
        assert!((part(Directions::Plane) - 2.5).abs() < 1e-6);
        assert!(part(Directions::Normal).abs() < 1e-9);
        // Too short a range, or stopped.
        assert_eq!(msd(&track, 3..4, free, || true), None);
        assert_eq!(msd(&track, 0..11, free, || false), None);
    }

    #[test]
    fn random_walks_diffuse() {
        // ±0.1 Å along each axis a frame: MSD = 0.03 Å² a frame. At 10 fs a
        // frame that is 3 Å²/ps, D = 0.5 Å²/ps.
        let track = walkers(400, 401, 0.1);
        let settings = MsdSettings { still: false, ..MsdSettings::default() };
        let m = msd(&track, 0..401, settings, || true).unwrap();
        let points: Vec<[f64; 2]> =
            m.total.iter().enumerate().skip(20).map(|(k, v)| [k as f64 * 0.01, *v]).collect();
        let f = fit(&points, 3).unwrap();
        assert!((f.diffusion / (0.5 * A2_PS_IN_CM2_S) - 1.0).abs() < 0.1, "{f:?}");
        assert!((f.exponent - 1.0).abs() < 0.1 && !f.is_bound(), "{f:?}");
        // One of the three directions.
        let normal = MsdSettings { directions: Directions::Normal, ..settings };
        let n = msd(&track, 0..401, normal, || true).unwrap();
        assert!((n.total[50] / m.total[50] - 1.0 / 3.0).abs() < 0.03);
    }

    #[test]
    fn vibrating_atoms_do_not_diffuse() {
        let mut track = Track::new(vec![el("Si")], vec![28.0]);
        for k in 0..400 {
            let x = (0.9 * k as f64).sin() * 0.1;
            track.push(k, &[DVec3::X * x], Some(cube(10.0)));
        }
        let settings = MsdSettings { still: false, ..MsdSettings::default() };
        let m = msd(&track, 0..400, settings, || true).unwrap();
        let points: Vec<[f64; 2]> =
            m.total.iter().enumerate().skip(20).map(|(k, v)| [k as f64, *v]).collect();
        assert!(fit(&points, 3).unwrap().is_bound());
        assert_eq!(fit(&points[..2], 3), None);
    }

    #[test]
    fn long_runs_are_thinned_to_fit() {
        assert_eq!(Track::stride(120, 701, 512 << 20, 4000), 1);
        assert_eq!(Track::stride(120, 8001, 512 << 20, 4000), 3);
        // 12 MB a frame: 42 frames fit in 512 MB.
        assert_eq!(Track::stride(1 << 20, 420, 512 << 20, 4000), 10);
        let mut track = walkers(3, 10, 0.1);
        track.frames = (0..10).map(|k| 5 * k).collect();
        assert_eq!(track.within([5, 20]), 1..5);
        assert_eq!(track.within([6, 9]), 2..2);
        assert_eq!(track.within([0, 1000]), 0..10);
    }

    #[test]
    fn mean_distributions_average_their_frames() {
        // Two atoms at 2 Å in one frame and 3 Å in the next.
        let mut s = Structure::crystal(String::new(), cube(12.0));
        s.pbc = [true; 3];
        let site = s.element_site(el("Ar"));
        s.push_atom(DVec3::ZERO, site);
        s.push_atom(DVec3::X * 2.0, site);
        let mut track = Track::new(vec![el("Ar"); 2], vec![40.0; 2]);
        // The second frame has left the cell, as unwrapped atoms do.
        track.push(0, &[DVec3::ZERO, DVec3::X * 2.0], s.lattice);
        track.push(1, &[DVec3::X * 24.0, DVec3::X * 27.0], s.lattice);
        let settings = RdfSettings { r_max: 5.0, step: 0.02, sigma: 0.05 };
        let (mean, used) = mean_rdf(&track, 0..2, &s, &settings, 500, || true).unwrap().unwrap();
        assert_eq!(used, 2);
        let n = |r: f64| mean.partials[0].n_ab[(r / 0.02).round() as usize];
        assert!((n(2.5) - 0.5).abs() < 1e-9 && (n(3.5) - 1.0).abs() < 1e-9);
        let alone = rdf(&s, &settings).unwrap();
        let peak = (2.0f64 / 0.02).round() as usize;
        assert!((mean.total[peak] - 0.5 * alone.total[peak]).abs() < 1e-9);
        // At most one frame: the first.
        let (_, used) = mean_rdf(&track, 0..2, &s, &settings, 1, || true).unwrap().unwrap();
        assert_eq!(used, 1);
        assert!(mean_rdf(&track, 0..2, &s, &settings, 9, || false).unwrap().is_none());
    }
}
