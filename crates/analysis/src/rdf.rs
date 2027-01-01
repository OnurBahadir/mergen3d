//! Radial distribution functions: the partial g(r) of each element pair
//! and the total, from the pair distances under the structure's periodic
//! boundaries.
//!
//! Crystals (periodic along a, b and c) are normalized by number density,
//!
//! g_ab(r) = V / (N_a N_b) · Σ_{i∈a} Σ_{j∈b, j≠i} δ(r − r_ij) / 4πr²,
//!
//! so g → 1 far away. Occupancies weigh the atoms (N_a sums them) and the
//! pairs (occ_i · occ_j), and atoms at one position (the species of a mixed
//! site) are never paired. The total is Σ_ab c_a c_b g_ab with c_a = N_a/N.
//! Molecules and slabs have no density to normalize by: their curves are
//! pair distance distributions, pairs per Å.
//!
//! The running coordination number n_ab(r) counts the b atoms within r of
//! an a atom on average. It is taken before smoothing, so its plateaus are
//! coordination numbers. Smoothing convolves the pair histogram with a
//! Gaussian of σ Å, which keeps each peak's area, before dividing by the
//! shell volumes.

use std::fmt::Write as _;

use mergen3d_core::{Element, Structure, fold_pairs};

/// Grid and smoothing of a radial distribution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RdfSettings {
    /// Largest distance, Å.
    pub r_max: f64,
    /// Grid spacing, Å.
    pub step: f64,
    /// Standard deviation of the Gaussian smoothing, Å; 0 for none.
    pub sigma: f64,
}

impl Default for RdfSettings {
    fn default() -> Self {
        Self { r_max: 10.0, step: 0.02, sigma: 0.05 }
    }
}

/// Most grid points a distribution may have.
pub const MAX_POINTS: usize = 200_000;

/// Gaussians are cut this many σ from their center.
const REACH: f64 = 4.0;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum RdfError {
    #[error("the structure has no atoms")]
    NoAtoms,
    #[error("the range, step and smoothing must be positive, with the step below the range")]
    BadSettings,
    #[error("{0} points are too many; use a coarser step or a shorter range")]
    TooManyPoints(usize),
}

/// The distribution of one element pair.
#[derive(Clone, Debug, PartialEq)]
pub struct Partial {
    pub a: Element,
    pub b: Element,
    /// g_ab at each grid point, or pairs per Å when not normalized.
    pub g: Vec<f64>,
    /// b atoms within r of an a atom, on average.
    pub n_ab: Vec<f64>,
    /// a atoms within r of a b atom, on average.
    pub n_ba: Vec<f64>,
}

impl Partial {
    /// `Ti–O`.
    pub fn name(&self) -> String {
        format!("{}–{}", self.a.symbol(), self.b.symbol())
    }
}

/// Radial distributions of a structure.
#[derive(Clone, Debug, PartialEq)]
pub struct Rdf {
    pub settings: RdfSettings,
    /// Grid points, Å: 0, step, 2·step, … up to the range.
    pub r: Vec<f64>,
    /// Number density N/V in Å⁻³ when the curves are normalized; `None`
    /// for pair distance distributions (molecules and slabs).
    pub density: Option<f64>,
    /// Each element with its atoms, weighed by occupancy: cations first,
    /// then anions, each in the order they first appear.
    pub elements: Vec<(Element, f64)>,
    /// Every element pair, in the order of `elements`.
    pub partials: Vec<Partial>,
    /// g(r) of all atoms, or pairs per Å when not normalized.
    pub total: Vec<f64>,
}

impl Rdf {
    pub fn normalized(&self) -> bool {
        self.density.is_some()
    }

    /// The partial of `a` and `b`, in either order.
    pub fn partial(&self, a: Element, b: Element) -> Option<&Partial> {
        self.partials.iter().find(|p| (p.a, p.b) == (a, b) || (p.a, p.b) == (b, a))
    }

    /// What the curves are, for axis titles.
    pub fn quantity(&self) -> &'static str {
        if self.normalized() { "g(r)" } else { "Pairs per Å" }
    }

    /// The grid, the total and every partial with its running coordination
    /// numbers, as comma-separated values with a commented header.
    pub fn csv(&self, title: &str) -> String {
        let s = &self.settings;
        let mut out = String::new();
        let _ = writeln!(out, "# Radial distribution of {title}");
        match self.density {
            Some(density) => {
                let _ = writeln!(out, "# g(r) normalized by number density {density:.6} Å^-3");
            }
            None => {
                let _ = writeln!(out, "# Not periodic: pair distance distribution, pairs per Å");
            }
        }
        let _ = writeln!(
            out,
            "# Step {} Å, Gaussian smoothing sigma {} Å; n_XY(r) counts Y atoms within r of an \
             X atom, before smoothing",
            s.step, s.sigma
        );
        out.push_str("r_A,total");
        for p in &self.partials {
            let (a, b) = (p.a.symbol(), p.b.symbol());
            let _ = write!(out, ",{a}-{b}");
        }
        for p in &self.partials {
            let (a, b) = (p.a.symbol(), p.b.symbol());
            let _ = write!(out, ",n_{a}{b}");
            if p.a != p.b {
                let _ = write!(out, ",n_{b}{a}");
            }
        }
        out.push('\n');
        for (k, r) in self.r.iter().enumerate() {
            let _ = write!(out, "{r:.4},{:.6}", self.total[k]);
            for p in &self.partials {
                let _ = write!(out, ",{:.6}", p.g[k]);
            }
            for p in &self.partials {
                let _ = write!(out, ",{:.6}", p.n_ab[k]);
                if p.a != p.b {
                    let _ = write!(out, ",{:.6}", p.n_ba[k]);
                }
            }
            out.push('\n');
        }
        out
    }
}

/// The mean of the distributions of many frames holding the same atoms.
#[derive(Clone, Debug, Default)]
pub struct RdfMean {
    sum: Option<Rdf>,
    frames: usize,
}

impl RdfMean {
    /// Adds a frame, computed with the same settings as the others.
    pub fn add(&mut self, rdf: Rdf) {
        self.frames += 1;
        let Some(sum) = &mut self.sum else {
            self.sum = Some(rdf);
            return;
        };
        let plus =
            |to: &mut [f64], from: &[f64]| to.iter_mut().zip(from).for_each(|(a, b)| *a += b);
        plus(&mut sum.total, &rdf.total);
        for (a, b) in sum.partials.iter_mut().zip(&rdf.partials) {
            plus(&mut a.g, &b.g);
            plus(&mut a.n_ab, &b.n_ab);
            plus(&mut a.n_ba, &b.n_ba);
        }
        sum.density = sum.density.zip(rdf.density).map(|(a, b)| a + b);
    }

    /// Joins the frames of `other`.
    pub fn merge(mut self, other: Self) -> Self {
        let frames = self.frames + other.frames;
        if let Some(rdf) = other.sum {
            self.add(rdf);
        }
        self.frames = frames;
        self
    }

    /// The mean, if there was a frame.
    pub fn mean(self) -> Option<Rdf> {
        let mut mean = self.sum?;
        let share = 1.0 / self.frames as f64;
        let scale = |values: &mut [f64]| values.iter_mut().for_each(|v| *v *= share);
        scale(&mut mean.total);
        for p in &mut mean.partials {
            scale(&mut p.g);
            scale(&mut p.n_ab);
            scale(&mut p.n_ba);
        }
        mean.density = mean.density.map(|d| d * share);
        Some(mean)
    }
}

/// Index of the unordered pair `(i, j)`, `i ≤ j`, of `n` kinds.
fn pair_index(i: usize, j: usize, n: usize) -> usize {
    let (i, j) = if i <= j { (i, j) } else { (j, i) };
    i * n - i * (i + 1) / 2 + j
}

/// Pair histograms of one thread.
struct Histograms {
    /// Ordered pairs per element pair at the nearest grid point (both
    /// orders counted once each for unlike elements, twice for like).
    nearest: Vec<f64>,
    /// The same, in (r_k − step, r_k], for the running coordination.
    within: Vec<f64>,
}

/// Radial distributions of `structure`.
pub fn rdf(structure: &Structure, settings: &RdfSettings) -> Result<Rdf, RdfError> {
    let RdfSettings { r_max, step, sigma } = *settings;
    if !(r_max.is_finite() && step.is_finite() && sigma.is_finite())
        || r_max <= 0.0
        || step <= 0.0
        || step >= r_max
        || sigma < 0.0
    {
        return Err(RdfError::BadSettings);
    }
    let points = (r_max / step + 1e-9).floor() as usize + 1;
    if points > MAX_POINTS {
        return Err(RdfError::TooManyPoints(points));
    }
    let elements = structure.atoms.elements();
    let occupancies = structure.atoms.occupancies();
    if elements.is_empty() {
        return Err(RdfError::NoAtoms);
    }

    // Kinds of atom, cations first.
    let mut kinds: Vec<(Element, f64)> = Vec::new();
    for (e, &occupancy) in elements.iter().zip(occupancies) {
        match kinds.iter_mut().find(|(k, _)| k == e) {
            Some((_, count)) => *count += f64::from(occupancy),
            None => kinds.push((*e, f64::from(occupancy))),
        }
    }
    kinds.sort_by_key(|(e, _)| e.is_anion_former());
    let kind: Vec<usize> =
        elements.iter().map(|e| kinds.iter().position(|(k, _)| k == e).unwrap_or(0)).collect();
    let n = kinds.len();
    let pairs = n * (n + 1) / 2;

    // The histogram reaches past the range so smoothing there is right.
    let margin = if sigma > 0.0 { (REACH * sigma / step).ceil() as usize } else { 0 };
    let bins = points + margin;
    let cutoff = bins as f64 * step;
    let histograms = fold_pairs(
        structure,
        cutoff,
        || Histograms { nearest: vec![0.0; pairs * bins], within: vec![0.0; pairs * points] },
        |h, pair| {
            let (i, j) = (pair.a as usize, pair.b as usize);
            let (ki, kj) = (kind[i], kind[j]);
            let like = if ki == kj { 2.0 } else { 1.0 };
            let weight = like * f64::from(occupancies[i]) * f64::from(occupancies[j]);
            let p = pair_index(ki, kj, n);
            let nearest = (pair.distance / step).round() as usize;
            if nearest < bins {
                h.nearest[p * bins + nearest] += weight;
            }
            let within = (pair.distance / step - 1e-9).ceil().max(0.0) as usize;
            if within < points {
                h.within[p * points + within] += weight;
            }
        },
        |mut a, b| {
            a.nearest.iter_mut().zip(&b.nearest).for_each(|(x, y)| *x += y);
            a.within.iter_mut().zip(&b.within).for_each(|(x, y)| *x += y);
            a
        },
    );

    let kernel = gaussian(sigma / step);
    let r: Vec<f64> = (0..points).map(|k| k as f64 * step).collect();
    // Shell volume around each grid point, ∫ 4πr² over r_k ± step/2.
    let shell: Vec<f64> = r
        .iter()
        .map(|&r| {
            let (lo, hi) = ((r - step / 2.0).max(0.0), r + step / 2.0);
            4.0 / 3.0 * std::f64::consts::PI * (hi.powi(3) - lo.powi(3))
        })
        .collect();
    let density = (structure.pbc == [true; 3])
        .then(|| structure.lattice.map(|l| l.volume()))
        .flatten()
        .filter(|v| *v > 0.0)
        .map(|volume| (volume, kinds.iter().map(|(_, c)| c).sum::<f64>() / volume));

    let total_atoms: f64 = kinds.iter().map(|(_, c)| c).sum();
    let mut total = vec![0.0; points];
    let mut partials = Vec::with_capacity(pairs);
    for a in 0..n {
        for b in a..n {
            let p = pair_index(a, b, n);
            let smooth = convolve(&histograms.nearest[p * bins..(p + 1) * bins], &kernel, points);
            let (na, nb) = (kinds[a].1, kinds[b].1);
            let g: Vec<f64> = match density {
                Some((volume, _)) if na > 0.0 && nb > 0.0 => (0..points)
                    .map(|k| if k == 0 { 0.0 } else { volume * smooth[k] / (na * nb * shell[k]) })
                    .collect(),
                Some(_) => vec![0.0; points],
                // Unordered pairs per Å.
                None => {
                    let like = if a == b { 2.0 } else { 1.0 };
                    smooth.iter().map(|c| c / (like * step)).collect()
                }
            };
            // Both orders of unlike pairs go into the total.
            let orders = if a == b { 1.0 } else { 2.0 };
            for k in 0..points {
                total[k] += match density {
                    Some((volume, _)) if k > 0 => {
                        orders * volume * smooth[k] / (total_atoms * total_atoms * shell[k])
                    }
                    Some(_) => 0.0,
                    None => orders * smooth[k] / (2.0 * step),
                };
            }
            let mut running = 0.0;
            let mut n_ab = Vec::with_capacity(points);
            let mut n_ba = Vec::with_capacity(points);
            for count in &histograms.within[p * points..(p + 1) * points] {
                running += count;
                n_ab.push(if na > 0.0 { running / na } else { 0.0 });
                n_ba.push(if nb > 0.0 { running / nb } else { 0.0 });
            }
            partials.push(Partial { a: kinds[a].0, b: kinds[b].0, g, n_ab, n_ba });
        }
    }
    Ok(Rdf {
        settings: *settings,
        r,
        density: density.map(|(_, d)| d),
        elements: kinds,
        partials,
        total,
    })
}

/// A Gaussian of `sigma` grid steps sampled at the grid, summing to 1;
/// `[1]` when narrower than a step.
fn gaussian(sigma: f64) -> Vec<f64> {
    if sigma < 0.5 {
        return vec![1.0];
    }
    let half = (REACH * sigma).ceil() as i64;
    let mut kernel: Vec<f64> =
        (-half..=half).map(|k| (-0.5 * (k as f64 / sigma).powi(2)).exp()).collect();
    let sum: f64 = kernel.iter().sum();
    kernel.iter_mut().for_each(|w| *w /= sum);
    kernel
}

/// `values` convolved with the centered `kernel`, at the first `points`
/// indices; values before index 0 are taken as zero.
fn convolve(values: &[f64], kernel: &[f64], points: usize) -> Vec<f64> {
    let half = (kernel.len() / 2) as i64;
    (0..points as i64)
        .map(|k| {
            kernel
                .iter()
                .enumerate()
                .filter_map(|(m, w)| {
                    let at = k + half - m as i64;
                    usize::try_from(at).ok().and_then(|at| values.get(at)).map(|v| v * w)
                })
                .sum()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use mergen3d_core::{Lattice, LatticeParameters, Site};

    use super::*;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn crystal(a: f64, atoms: &[(&str, f64, [f64; 3])]) -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap();
        let sites = atoms
            .iter()
            .map(|(s, occupancy, f)| {
                Site::new(*s, el(s)).at(DVec3::from(*f)).with_occupancy(*occupancy)
            })
            .collect();
        Structure::from_asymmetric_unit(
            "test",
            lattice,
            sites,
            Default::default(),
            Default::default(),
        )
    }

    fn fcc(symbol: &str, a: f64) -> Structure {
        let s = |f| (symbol, 1.0, f);
        crystal(
            a,
            &[s([0.0, 0.0, 0.0]), s([0.5, 0.5, 0.0]), s([0.5, 0.0, 0.5]), s([0.0, 0.5, 0.5])],
        )
    }

    fn rock_salt(cation: &[(&str, f64)], anion: &str, a: f64) -> Structure {
        let mut atoms = Vec::new();
        for f in [[0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.5, 0.0, 0.5], [0.0, 0.5, 0.5]] {
            for (symbol, occupancy) in cation {
                atoms.push((*symbol, *occupancy, f));
            }
            atoms.push((anion, 1.0, [f[0] + 0.5, f[1], f[2]]));
        }
        crystal(a, &atoms)
    }

    /// Value of `curve` at the grid point nearest `r`.
    fn at(rdf: &Rdf, curve: &[f64], r: f64) -> f64 {
        curve[(r / rdf.settings.step).round() as usize]
    }

    #[test]
    fn fcc_shells_count_their_neighbours() {
        // Shells at a/√2, a, a√1.5, a√2, a√2.5 hold 12, 6, 24, 12, 24 atoms.
        let a = 3.615;
        let rdf = rdf(&fcc("Cu", a), &RdfSettings::default()).unwrap();
        assert!(rdf.normalized());
        let p = rdf.partial(el("Cu"), el("Cu")).unwrap();
        let shells = [0.5f64, 1.0, 1.5, 2.0, 2.5].map(|x| a * x.sqrt());
        let mut expected = 0.0;
        for (shell, count) in shells.iter().zip([12.0, 6.0, 24.0, 12.0, 24.0]) {
            expected += count;
            // Between this shell and the next the count is flat.
            let n = at(&rdf, &p.n_ab, shell + 0.1);
            assert!((n - expected).abs() < 1e-9, "n({}) = {n}, not {expected}", shell + 0.1);
        }
        assert!(at(&rdf, &p.n_ab, shells[0] - 0.1).abs() < 1e-12);
        // Each peak of g holds its shell: ρ ∫ g 4πr² dr = 12 for the first.
        let density = rdf.density.unwrap();
        assert!((density - 4.0 / a.powi(3)).abs() < 1e-12);
        let (lo, hi) = (shells[0] - 0.4, shells[0] + 0.4);
        let area: f64 = rdf
            .r
            .iter()
            .zip(&p.g)
            .filter(|(r, _)| **r > lo && **r < hi)
            .map(|(r, g)| density * g * 4.0 * std::f64::consts::PI * r * r * rdf.settings.step)
            .sum();
        assert!((area - 12.0).abs() < 0.05, "{area}");
        // One element: the total is the partial.
        assert_eq!(rdf.total, p.g);
        // Nothing closer than the first shell.
        assert!(rdf.r.iter().zip(&p.g).all(|(r, g)| *r > lo || *g == 0.0));
    }

    #[test]
    fn far_away_the_distribution_averages_to_one() {
        let settings = RdfSettings { r_max: 20.0, step: 0.02, sigma: 0.5 };
        let rdf = rdf(&fcc("Cu", 3.615), &settings).unwrap();
        let far: Vec<f64> =
            rdf.r.iter().zip(&rdf.total).filter(|(r, _)| **r > 15.0).map(|(_, g)| *g).collect();
        let mean = far.iter().sum::<f64>() / far.len() as f64;
        assert!((mean - 1.0).abs() < 0.03, "{mean}");
    }

    #[test]
    fn rock_salt_partials_and_total() {
        let a = 5.64;
        let rdf = rdf(&rock_salt(&[("Na", 1.0)], "Cl", a), &RdfSettings::default()).unwrap();
        let names: Vec<String> = rdf.partials.iter().map(Partial::name).collect();
        assert_eq!(names, ["Na–Na", "Na–Cl", "Cl–Cl"]);
        let na_cl = rdf.partial(el("Cl"), el("Na")).unwrap();
        assert!((at(&rdf, &na_cl.n_ab, a / 2.0 + 0.1) - 6.0).abs() < 1e-9);
        assert!((at(&rdf, &na_cl.n_ba, a / 2.0 + 0.1) - 6.0).abs() < 1e-9);
        let na_na = rdf.partial(el("Na"), el("Na")).unwrap();
        assert!(at(&rdf, &na_na.n_ab, a / 2.0 + 0.1).abs() < 1e-12);
        assert!((at(&rdf, &na_na.n_ab, a / 2f64.sqrt() + 0.1) - 12.0).abs() < 1e-9);
        // The total weighs the partials by concentration: ½ each here.
        for k in 0..rdf.r.len() {
            let sum: f64 = rdf
                .partials
                .iter()
                .map(|p| if p.a == p.b { 0.25 * p.g[k] } else { 0.5 * p.g[k] })
                .sum();
            assert!((rdf.total[k] - sum).abs() < 1e-9 * (1.0 + sum), "at {}", rdf.r[k]);
        }
    }

    #[test]
    fn occupancies_weigh_the_atoms_and_mixed_sites_do_not_pair() {
        // Half the cation sites Na, half K: each anion has 3 Na of its 6.
        let a = 5.64;
        let s = rock_salt(&[("Na", 0.5), ("K", 0.5)], "Cl", a);
        let rdf = rdf(&s, &RdfSettings::default()).unwrap();
        assert_eq!(
            rdf.elements.iter().map(|(e, _)| e.symbol()).collect::<Vec<_>>(),
            ["Na", "K", "Cl"]
        );
        let na_cl = rdf.partial(el("Na"), el("Cl")).unwrap();
        assert!((at(&rdf, &na_cl.n_ab, a / 2.0 + 0.1) - 6.0).abs() < 1e-9);
        assert!((at(&rdf, &na_cl.n_ba, a / 2.0 + 0.1) - 3.0).abs() < 1e-9);
        // Na and K share positions but never pair there.
        let na_k = rdf.partial(el("Na"), el("K")).unwrap();
        assert!(at(&rdf, &na_k.n_ab, a / 2f64.sqrt() - 0.1).abs() < 1e-12);
        assert!((at(&rdf, &na_k.n_ab, a / 2f64.sqrt() + 0.1) - 6.0).abs() < 1e-9);
    }

    #[test]
    fn molecules_give_pair_distance_distributions() {
        let mut water = Structure::molecule("water");
        water.sites.push(Site::new("O", el("O")));
        water.sites.push(Site::new("H", el("H")));
        water.atoms.push(DVec3::ZERO, el("O"), 1.0, 0);
        water.atoms.push(DVec3::new(0.757, 0.586, 0.0), el("H"), 1.0, 1);
        water.atoms.push(DVec3::new(-0.757, 0.586, 0.0), el("H"), 1.0, 1);
        let settings = RdfSettings { r_max: 3.0, step: 0.01, sigma: 0.0 };
        let rdf = rdf(&water, &settings).unwrap();
        assert!(!rdf.normalized());
        assert_eq!(rdf.quantity(), "Pairs per Å");
        // Two O–H pairs at 0.957 Å and one H–H pair at 1.514 Å.
        let area = |curve: &[f64]| curve.iter().sum::<f64>() * settings.step;
        let oh = rdf.partial(el("O"), el("H")).unwrap();
        let hh = rdf.partial(el("H"), el("H")).unwrap();
        assert!((area(&oh.g) - 2.0).abs() < 1e-9);
        assert!((area(&hh.g) - 1.0).abs() < 1e-9);
        assert!((area(&rdf.total) - 3.0).abs() < 1e-9);
        assert!((at(&rdf, &hh.g, 1.514) - 100.0).abs() < 1e-9);
        // Each H has one O; the O has two H.
        assert_eq!((oh.a, oh.b), (el("H"), el("O")));
        assert_eq!((at(&rdf, &oh.n_ab, 1.0), at(&rdf, &oh.n_ba, 1.0)), (1.0, 2.0));
    }

    #[test]
    fn smoothing_keeps_the_area() {
        let s = fcc("Al", 4.05);
        let sharp = rdf(&s, &RdfSettings { sigma: 0.0, ..Default::default() }).unwrap();
        let soft = rdf(&s, &RdfSettings { sigma: 0.1, ..Default::default() }).unwrap();
        let area = |rdf: &Rdf| -> f64 {
            rdf.r.iter().zip(&rdf.total).filter(|(r, _)| **r < 3.4).map(|(r, g)| g * r * r).sum()
        };
        assert!((area(&sharp) - area(&soft)).abs() < 1e-3 * area(&sharp));
        assert!(
            soft.total.iter().cloned().fold(0.0, f64::max)
                < sharp.total.iter().cloned().fold(0.0, f64::max)
        );
        assert_eq!(sharp.partials[0].n_ab, soft.partials[0].n_ab);
    }

    #[test]
    fn bad_settings_are_refused() {
        let s = fcc("Cu", 3.615);
        let bad = |r_max, step, sigma| rdf(&s, &RdfSettings { r_max, step, sigma }).unwrap_err();
        assert_eq!(bad(0.0, 0.02, 0.0), RdfError::BadSettings);
        assert_eq!(bad(10.0, 0.0, 0.0), RdfError::BadSettings);
        assert_eq!(bad(10.0, 20.0, 0.0), RdfError::BadSettings);
        assert_eq!(bad(10.0, 0.02, -1.0), RdfError::BadSettings);
        assert_eq!(bad(10.0, 1e-5, 0.0), RdfError::TooManyPoints(1_000_001));
        let empty = Structure::molecule("empty");
        assert_eq!(rdf(&empty, &RdfSettings::default()).unwrap_err(), RdfError::NoAtoms);
    }

    #[test]
    fn the_table_has_every_curve() {
        let rdf = rdf(&rock_salt(&[("Na", 1.0)], "Cl", 5.64), &RdfSettings::default()).unwrap();
        let csv = rdf.csv("NaCl");
        let header = csv.lines().find(|l| !l.starts_with('#')).unwrap();
        assert_eq!(header, "r_A,total,Na-Na,Na-Cl,Cl-Cl,n_NaNa,n_NaCl,n_ClNa,n_ClCl");
        assert_eq!(csv.lines().filter(|l| !l.starts_with('#')).count(), rdf.r.len() + 1);
    }
}
