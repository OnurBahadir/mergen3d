//! Powder diffraction of X-rays and neutrons (Phase 6a).
//!
//! Every reflection inside the limiting sphere is computed one by one, as
//! pymatgen does: F(hkl) = Σⱼ fⱼ(s) oⱼ exp(−Bⱼ s²) exp(2πi h·rⱼ) over the
//! atoms of the cell, with s = sin θ / λ = 1 / (2d), occupancies oⱼ and
//! B = 8π²U. Reflections of equal d form a peak; inside a peak, the
//! reflections that the crystal's rotations (and Friedel's law) relate form a
//! family, whose size is its multiplicity. Nothing is taken from the space
//! group, so the counts are right for any cell, P1 included.
//!
//! A peak's intensity is Σ m|F|² × LP(θ), with the Lorentz-polarization
//! factor (1 + cos² 2θ) / (sin² θ cos θ) for X-rays (no monochromator) and
//! the Lorentz factor 1 / (sin² θ cos θ) for neutrons. The largest peak of
//! the range is 100.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Element, Lattice, Structure};
use rayon::prelude::*;

use crate::scattering;

/// What the beam is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Probe {
    XRay,
    Neutron,
}

impl Probe {
    pub fn name(self) -> &'static str {
        match self {
            Probe::XRay => "X-ray",
            Probe::Neutron => "neutron",
        }
    }
}

/// X-ray tube anodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anode {
    Cu,
    Mo,
    Co,
    Fe,
    Cr,
    Ag,
}

impl Anode {
    pub const ALL: [Anode; 6] = [Anode::Cu, Anode::Mo, Anode::Co, Anode::Fe, Anode::Cr, Anode::Ag];

    pub fn name(self) -> &'static str {
        match self {
            Anode::Cu => "Cu",
            Anode::Mo => "Mo",
            Anode::Co => "Co",
            Anode::Fe => "Fe",
            Anode::Cr => "Cr",
            Anode::Ag => "Ag",
        }
    }

    /// Kα1 and Kα2 in Å: the International Tables values, which pymatgen
    /// uses too.
    pub fn k_alpha(self) -> [f64; 2] {
        match self {
            Anode::Cu => [1.54056, 1.54439],
            Anode::Mo => [0.70930, 0.71359],
            Anode::Co => [1.78896, 1.79285],
            Anode::Fe => [1.93604, 1.93998],
            Anode::Cr => [2.28970, 2.29361],
            Anode::Ag => [0.559421, 0.563813],
        }
    }

    /// `cu`, `Cu` or `CU`.
    pub fn from_name(name: &str) -> Option<Anode> {
        Self::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(name.trim()))
    }
}

/// Intensity of Kα2 relative to Kα1.
pub const ALPHA2_RATIO: f64 = 0.5;

/// The beam: what it is, its wavelength and an optional second line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Radiation {
    pub probe: Probe,
    /// Å; Kα1 for an anode.
    pub wavelength: f64,
    /// Wavelength (Å) and intensity relative to the first line of a second
    /// line (Kα2).
    pub second: Option<(f64, f64)>,
    /// The anode the wavelengths are from, if any.
    pub anode: Option<Anode>,
}

impl Radiation {
    /// Kα1 of an anode, with Kα2 at half its intensity if `doublet`.
    pub fn anode(anode: Anode, doublet: bool) -> Self {
        let [alpha1, alpha2] = anode.k_alpha();
        Self {
            probe: Probe::XRay,
            wavelength: alpha1,
            second: doublet.then_some((alpha2, ALPHA2_RATIO)),
            anode: Some(anode),
        }
    }

    pub fn xray(wavelength: f64) -> Self {
        Self { probe: Probe::XRay, wavelength, second: None, anode: None }
    }

    pub fn neutron(wavelength: f64) -> Self {
        Self { probe: Probe::Neutron, wavelength, second: None, anode: None }
    }

    /// `Cu Kα1 1.54056 Å + Kα2 1.54439 Å`, `X-ray 0.70000 Å`, `neutron 1.54000 Å`.
    pub fn describe(&self) -> String {
        let mut text = match self.anode {
            Some(anode) => format!("{} Kα1 {:.5} Å", anode.name(), self.wavelength),
            None => format!("{} {:.5} Å", self.probe.name(), self.wavelength),
        };
        if let Some((wavelength, ratio)) = self.second {
            let name = if self.anode.is_some() { "Kα2" } else { "second line" };
            text.push_str(&format!(" + {name} {wavelength:.5} Å"));
            if ratio != ALPHA2_RATIO {
                text.push_str(&format!(" ×{ratio}"));
            }
        }
        text
    }
}

/// What to compute.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub radiation: Radiation,
    /// 2θ range in degrees.
    pub two_theta: [f64; 2],
    /// Debye–Waller factors from the sites' U_iso (or the U_eq of U_aniso).
    pub thermal: bool,
    /// Rotation parts of the crystal's symmetry operations in its own cell;
    /// reflections they relate are one family. Empty: the reflections of a
    /// peak with equal |F| are one family.
    pub rotations: Vec<[[i32; 3]; 3]>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            radiation: Radiation::anode(Anode::Cu, true),
            two_theta: [5.0, 90.0],
            thermal: true,
            rotations: Vec::new(),
        }
    }
}

/// Reflections related by symmetry: a row of the structure-factor table.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// Representative indices, non-negative where the family allows.
    pub hkl: [i32; 3],
    pub multiplicity: u32,
    /// |F|: electrons for X-rays, fm for neutrons; thermal factors included.
    pub f: f64,
    /// Its share of the peak, on the pattern's scale (largest peak 100).
    pub intensity: f64,
}

/// Reflections of one d.
#[derive(Clone, Debug, PartialEq)]
pub struct Peak {
    /// Å.
    pub d: f64,
    /// Degrees, for the first line.
    pub two_theta: f64,
    /// Integrated intensity of the first line; the largest peak is 100.
    pub intensity: f64,
    /// Σ m|F|² of the families, before the Lorentz-polarization factor.
    pub f_squared: f64,
    /// Strongest first.
    pub families: Vec<Family>,
}

/// One line of the stick pattern.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stick {
    pub two_theta: f64,
    pub intensity: f64,
    /// Index into [`Pattern::peaks`].
    pub peak: usize,
    /// From the second line (Kα2).
    pub second: bool,
}

/// A computed powder pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub radiation: Radiation,
    /// Degrees.
    pub two_theta: [f64; 2],
    /// By increasing 2θ, for the first line.
    pub peaks: Vec<Peak>,
    /// Hexagonal axes (a = b, γ = 120°): indices read best as (h k i l).
    pub hexagonal: bool,
    /// Elements left out for want of scattering data.
    pub missing: Vec<Element>,
    /// Reflections computed in the range, both Friedel mates counted.
    pub reflections: usize,
}

impl Pattern {
    /// Lines of both wavelengths inside the range, by increasing 2θ. A
    /// second-line peak has the first line's intensity × the ratio × the
    /// change of the Lorentz-polarization factor.
    pub fn sticks(&self) -> Vec<Stick> {
        let probe = self.radiation.probe;
        let mut sticks: Vec<Stick> = self
            .peaks
            .iter()
            .enumerate()
            .map(|(peak, p)| Stick {
                two_theta: p.two_theta,
                intensity: p.intensity,
                peak,
                second: false,
            })
            .collect();
        if let Some((wavelength, ratio)) = self.radiation.second {
            let [lo, hi] = self.two_theta;
            for (index, peak) in self.peaks.iter().enumerate() {
                let Some(two_theta) = two_theta_of(peak.d, wavelength) else { continue };
                if !(lo..=hi).contains(&two_theta) {
                    continue;
                }
                let change = lorentz_polarization(probe, two_theta)
                    / lorentz_polarization(probe, peak.two_theta);
                sticks.push(Stick {
                    two_theta,
                    intensity: peak.intensity * ratio * change,
                    peak: index,
                    second: true,
                });
            }
            sticks.sort_by(|a, b| a.two_theta.total_cmp(&b.two_theta));
        }
        sticks
    }

    /// The peak table as CSV, one row per family; comment lines first.
    pub fn peaks_csv(&self, title: &str) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# MERGEN3D powder pattern: {title}");
        let _ = writeln!(out, "# {}", self.radiation.describe());
        let [lo, hi] = self.two_theta;
        let _ = writeln!(out, "# 2theta range {lo}-{hi} deg; intensity: largest peak 100");
        let unit = match self.radiation.probe {
            Probe::XRay => "F_electrons",
            Probe::Neutron => "F_fm",
        };
        let _ = writeln!(out, "two_theta,d,h,k,l,multiplicity,{unit},intensity,peak_intensity");
        for peak in &self.peaks {
            for family in &peak.families {
                let [h, k, l] = family.hkl;
                let _ = writeln!(
                    out,
                    "{:.5},{:.6},{h},{k},{l},{},{:.5},{:.5},{:.5}",
                    peak.two_theta,
                    peak.d,
                    family.multiplicity,
                    family.f,
                    family.intensity,
                    peak.intensity
                );
            }
        }
        out
    }
}

/// `1 1 1`, or `1 0 -1 0` on hexagonal axes.
pub fn hkl_text([h, k, l]: [i32; 3], hexagonal: bool) -> String {
    if hexagonal { format!("{h} {k} {} {l}", -h - k) } else { format!("{h} {k} {l}") }
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum DiffractionError {
    #[error("diffraction needs a crystal: a structure with a periodic cell")]
    NotPeriodic,
    #[error("the structure has no atoms")]
    NoAtoms,
    #[error("no atom of the structure has scattering data ({})", names(.0))]
    NoScatterers(Vec<Element>),
    #[error("the wavelength must be a positive number of Å")]
    Wavelength,
    #[error("the 2θ range must lie between 0 and 180° and not be empty")]
    Range,
    #[error("the zone axis cannot be [0 0 0]")]
    Zone,
    #[error("the accelerating voltage must be positive")]
    Voltage,
    #[error(
        "{reflections} reflections × {atoms} atoms is too much work; try the primitive cell \
         or a narrower range"
    )]
    TooLarge { atoms: usize, reflections: usize },
}

fn names(elements: &[Element]) -> String {
    elements.iter().map(|e| e.symbol()).collect::<Vec<_>>().join(", ")
}

/// Atoms × reflections above which a pattern is refused (a few seconds).
pub(crate) const WORK_LIMIT: f64 = 2e9;

/// Lorentz-polarization factor at `two_theta` (degrees).
pub fn lorentz_polarization(probe: Probe, two_theta: f64) -> f64 {
    let theta = (two_theta / 2.0).to_radians();
    let (sin, cos) = theta.sin_cos();
    let lorentz = 1.0 / (sin * sin * cos);
    match probe {
        Probe::XRay => lorentz * (1.0 + (2.0 * theta).cos().powi(2)),
        Probe::Neutron => lorentz,
    }
}

/// 2θ in degrees of a spacing `d` (Å), if the wavelength reaches it.
pub fn two_theta_of(d: f64, wavelength: f64) -> Option<f64> {
    let sin = wavelength / (2.0 * d);
    (sin <= 1.0).then(|| 2.0 * sin.asin().to_degrees())
}

/// Which scattering factor the atoms get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Factor {
    XRay,
    Electron,
    Neutron,
}

/// Atoms of one element and one B, fractional positions with occupancies.
#[derive(Debug)]
struct Group {
    element: Element,
    b: f64,
    atoms: Vec<(DVec3, f64)>,
}

/// The cell contents as scatterers.
#[derive(Debug)]
pub(crate) struct Cell {
    pub lattice: Lattice,
    pub reciprocal: Lattice,
    pub atoms: usize,
    pub missing: Vec<Element>,
    factor: Factor,
    groups: Vec<Group>,
}

impl Cell {
    pub fn new(
        structure: &Structure,
        factor: Factor,
        thermal: bool,
    ) -> Result<Self, DiffractionError> {
        let lattice = structure.lattice.filter(|_| structure.is_periodic());
        let lattice = lattice.ok_or(DiffractionError::NotPeriodic)?;
        let atoms = &structure.atoms;
        if atoms.is_empty() {
            return Err(DiffractionError::NoAtoms);
        }
        let mut groups: Vec<Group> = Vec::new();
        let mut index: HashMap<(u8, u64), usize> = HashMap::new();
        let mut missing = Vec::new();
        let mut count = 0;
        for (i, &position) in atoms.positions().iter().enumerate() {
            let (element, occupancy, site) = atoms.species(i);
            let known = match factor {
                Factor::XRay | Factor::Electron => scattering::electron(element, 0.0).is_some(),
                Factor::Neutron => scattering::neutron(element).is_some(),
            };
            if !known {
                // Dummy atoms are placeholders and scatter nothing.
                if !element.is_dummy() && !missing.contains(&element) {
                    missing.push(element);
                }
                continue;
            }
            let b = if thermal { site_b(structure, site, &lattice) } else { 0.0 };
            let slot = *index.entry((element.z(), b.to_bits())).or_insert_with(|| {
                groups.push(Group { element, b, atoms: Vec::new() });
                groups.len() - 1
            });
            groups[slot].atoms.push((lattice.to_fractional(position), f64::from(occupancy)));
            count += 1;
        }
        missing.sort_by_key(|e| e.z());
        if groups.is_empty() {
            return Err(DiffractionError::NoScatterers(missing));
        }
        Ok(Self {
            reciprocal: lattice.reciprocal(),
            lattice,
            atoms: count,
            missing,
            factor,
            groups,
        })
    }

    /// |g| in Å⁻¹ of a reflection.
    pub fn g(&self, [h, k, l]: [i32; 3]) -> f64 {
        self.reciprocal.to_cartesian(DVec3::new(f64::from(h), f64::from(k), f64::from(l))).length()
    }

    /// F(hkl) as (real, imaginary) at s = |g| / 2.
    pub fn structure_factor(&self, hkl: [i32; 3], s: f64) -> (f64, f64) {
        let h = DVec3::new(f64::from(hkl[0]), f64::from(hkl[1]), f64::from(hkl[2]));
        let s2 = s * s;
        let (mut re, mut im) = (0.0, 0.0);
        for group in &self.groups {
            let f = match self.factor {
                Factor::XRay => scattering::xray(group.element, s),
                Factor::Electron => scattering::electron(group.element, s),
                Factor::Neutron => scattering::neutron(group.element),
            };
            let f = f.unwrap_or(0.0) * (-group.b * s2).exp();
            let (mut group_re, mut group_im) = (0.0, 0.0);
            for &(r, occupancy) in &group.atoms {
                let (sin, cos) = (2.0 * PI * h.dot(r)).sin_cos();
                group_re += occupancy * cos;
                group_im += occupancy * sin;
            }
            re += f * group_re;
            im += f * group_im;
        }
        (re, im)
    }

    /// Reflections with g_min ≤ |g| ≤ g_max in the Friedel half-space
    /// (h > 0, or h = 0 and k > 0, or h = k = 0 and l > 0) that `keep`
    /// accepts, with |g|; refused when they would take too long.
    pub fn half_sphere(
        &self,
        g_min: f64,
        g_max: f64,
        keep: impl Fn([i32; 3]) -> bool,
    ) -> Result<Vec<([i32; 3], f64)>, DiffractionError> {
        // Points in the sphere ≈ its volume × the cell volume.
        let estimate = 4.0 / 3.0 * PI * g_max.powi(3) * self.lattice.volume() / 2.0;
        if estimate * self.atoms as f64 > WORK_LIMIT {
            return Err(DiffractionError::TooLarge {
                atoms: self.atoms,
                reflections: estimate as usize * 2,
            });
        }
        // |h| = |g · a| ≤ g_max |a|.
        let bound = |v: DVec3| (g_max * v.length() + 1e-9).floor() as i32;
        let [a, b, c] = self.lattice.vectors().map(bound);
        let mut points = Vec::new();
        for h in 0..=a {
            for k in -b..=b {
                for l in -c..=c {
                    let half = h > 0 || (h == 0 && (k > 0 || (k == 0 && l > 0)));
                    if !half || !keep([h, k, l]) {
                        continue;
                    }
                    let g = self.g([h, k, l]);
                    if g >= g_min && g <= g_max {
                        points.push(([h, k, l], g));
                    }
                }
            }
        }
        Ok(points)
    }
}

/// B = 8π²U of a site, from U_iso or the U_eq of U_aniso; 0 without either.
fn site_b(structure: &Structure, site: u32, lattice: &Lattice) -> f64 {
    let Some(site) = structure.sites.get(site as usize) else { return 0.0 };
    let u = site.u_iso.or_else(|| site.u_aniso.map(|u| u_equivalent(lattice, u)));
    match u {
        Some(u) if u.is_finite() && u > 0.0 => 8.0 * PI * PI * u,
        _ => 0.0,
    }
}

/// U_eq = ⅓ Σᵢⱼ Uⁱʲ aᵢ* aⱼ* (aᵢ · aⱼ) of CIF's [U11, U22, U33, U12, U13, U23].
fn u_equivalent(lattice: &Lattice, [u11, u22, u33, u12, u13, u23]: [f64; 6]) -> f64 {
    let reciprocal = lattice.reciprocal().vectors().map(DVec3::length);
    let vectors = lattice.vectors();
    let u = [[u11, u12, u13], [u12, u22, u23], [u13, u23, u33]];
    let mut sum = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            sum += u[i][j] * reciprocal[i] * reciprocal[j] * vectors[i].dot(vectors[j]);
        }
    }
    sum / 3.0
}

/// a = b and γ = 120° with α = β = 90°.
pub(crate) fn hexagonal_axes(lattice: &Lattice) -> bool {
    let p = lattice.parameters();
    (p.a - p.b).abs() < 1e-3 * p.a
        && (p.alpha - 90.0).abs() < 0.05
        && (p.beta - 90.0).abs() < 0.05
        && (p.gamma - 120.0).abs() < 0.05
}

/// Reflections whose |g| agree to this fraction are one peak.
const SAME_D: f64 = 1e-7;
/// Peaks weaker than this (largest 100) are dropped, as in pymatgen.
const WEAKEST: f64 = 1e-3;

/// A reflection with |F|².
#[derive(Clone, Copy, Debug)]
struct Reflection {
    hkl: [i32; 3],
    g: f64,
    f2: f64,
}

/// The powder pattern of a crystal.
pub fn powder_pattern(
    structure: &Structure,
    settings: &Settings,
) -> Result<Pattern, DiffractionError> {
    let radiation = settings.radiation;
    let wavelength = radiation.wavelength;
    let positive = |x: f64| x.is_finite() && x > 0.0;
    if !positive(wavelength)
        || radiation.second.is_some_and(|(w, r)| !positive(w) || r.is_nan() || r < 0.0)
    {
        return Err(DiffractionError::Wavelength);
    }
    let [lo, hi] = settings.two_theta;
    if !(lo.is_finite() && hi.is_finite() && 0.0 <= lo && lo < hi && hi <= 180.0) {
        return Err(DiffractionError::Range);
    }
    let factor = match radiation.probe {
        Probe::XRay => Factor::XRay,
        Probe::Neutron => Factor::Neutron,
    };
    let cell = Cell::new(structure, factor, settings.thermal)?;
    let g_of = |two_theta: f64| 2.0 * (two_theta / 2.0).to_radians().sin() / wavelength;
    let half = cell.half_sphere(g_of(lo), g_of(hi), |_| true)?;
    let mut reflections: Vec<Reflection> = half
        .par_iter()
        .map(|&(hkl, g)| {
            let (re, im) = cell.structure_factor(hkl, g / 2.0);
            Reflection { hkl, g, f2: re * re + im * im }
        })
        .collect();
    // Friedel mates: |F(−h)| = |F(h)| without anomalous scattering.
    let mates: Vec<Reflection> =
        reflections.iter().map(|r| Reflection { hkl: r.hkl.map(|i| -i), ..*r }).collect();
    reflections.extend(mates);
    reflections.sort_by(|a, b| a.g.total_cmp(&b.g).then(b.hkl.cmp(&a.hkl)));

    let laue: Vec<[[i32; 3]; 3]> =
        settings.rotations.iter().flat_map(|r| [*r, r.map(|row| row.map(|x| -x))]).collect();
    let lp = |two_theta: f64| lorentz_polarization(radiation.probe, two_theta);
    let mut peaks = Vec::new();
    let mut start = 0;
    while start < reflections.len() {
        let g0 = reflections[start].g;
        let end =
            start + reflections[start..].iter().take_while(|r| r.g - g0 <= SAME_D * g0).count();
        let members = &reflections[start..end];
        start = end;
        let d = 1.0 / members[0].g;
        let Some(two_theta) = two_theta_of(d, wavelength) else { continue };
        let f_squared: f64 = members.iter().map(|r| r.f2).sum();
        let families = families(members, &laue)
            .into_iter()
            .map(|(hkl, multiplicity, f2_sum)| Family {
                hkl,
                multiplicity,
                f: (f2_sum / f64::from(multiplicity)).sqrt(),
                intensity: f2_sum * lp(two_theta),
            })
            .collect();
        peaks.push(Peak {
            d,
            two_theta,
            intensity: f_squared * lp(two_theta),
            f_squared,
            families,
        });
    }
    let strongest = peaks.iter().map(|p| p.intensity).fold(0.0, f64::max);
    if strongest > 0.0 {
        let scale = 100.0 / strongest;
        peaks.retain(|p| p.intensity * scale > WEAKEST);
        for peak in &mut peaks {
            peak.intensity *= scale;
            for family in &mut peak.families {
                family.intensity *= scale;
            }
            let top = peak.families.iter().map(|f| f.intensity).fold(0.0, f64::max);
            // Absent reflections that share the d of a present one go.
            peak.families.retain(|f| f.intensity > WEAKEST || f.intensity == top);
            peak.families
                .sort_by(|a, b| b.intensity.total_cmp(&a.intensity).then(b.hkl.cmp(&a.hkl)));
        }
    } else {
        peaks.clear();
    }
    peaks.sort_by(|a, b| a.two_theta.total_cmp(&b.two_theta));
    Ok(Pattern {
        radiation,
        two_theta: settings.two_theta,
        peaks,
        hexagonal: hexagonal_axes(&cell.lattice),
        missing: cell.missing,
        reflections: reflections.len(),
    })
}

/// Splits the reflections of one d into families: orbits of the Laue
/// operations, or equal |F|² without them. Each is (representative,
/// multiplicity, Σ|F|²).
fn families(members: &[Reflection], laue: &[[[i32; 3]; 3]]) -> Vec<([i32; 3], u32, f64)> {
    let mut out = Vec::new();
    if laue.is_empty() {
        let mut sorted: Vec<&Reflection> = members.iter().collect();
        sorted.sort_by(|a, b| b.f2.total_cmp(&a.f2));
        let floor = 1e-12 * sorted[0].f2.max(1e-300);
        let mut i = 0;
        while i < sorted.len() {
            let f2 = sorted[i].f2;
            let n =
                sorted[i..].iter().take_while(|r| (f2 - r.f2).abs() <= 1e-6 * f2 + floor).count();
            let group = &sorted[i..i + n];
            let hkl = representative(group.iter().map(|r| r.hkl));
            out.push((hkl, n as u32, group.iter().map(|r| r.f2).sum()));
            i += n;
        }
        return out;
    }
    let lookup: HashMap<[i32; 3], usize> =
        members.iter().enumerate().map(|(i, r)| (r.hkl, i)).collect();
    let mut seen = vec![false; members.len()];
    for i in 0..members.len() {
        if seen[i] {
            continue;
        }
        let mut orbit = vec![i];
        seen[i] = true;
        let h = members[i].hkl;
        for rotation in laue {
            // Indices transform as a row vector: h' = h R.
            let image: [i32; 3] =
                std::array::from_fn(|j| (0..3).map(|k| h[k] * rotation[k][j]).sum());
            if let Some(&j) = lookup.get(&image)
                && !seen[j]
            {
                seen[j] = true;
                orbit.push(j);
            }
        }
        let hkl = representative(orbit.iter().map(|&j| members[j].hkl));
        out.push((hkl, orbit.len() as u32, orbit.iter().map(|&j| members[j].f2).sum()));
    }
    out
}

/// The member with the most non-negative indices, then the largest.
fn representative(hkls: impl Iterator<Item = [i32; 3]>) -> [i32; 3] {
    hkls.max_by_key(|h| (h.iter().filter(|&&i| i >= 0).count(), *h)).expect("a family has members")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mergen3d_core::LatticeParameters;

    pub fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    /// A cubic crystal of `a` Å with atoms at fractional positions.
    pub fn cubic(a: f64, atoms: &[(&str, [f64; 3])]) -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap();
        let mut s = Structure::crystal("test", lattice);
        for &(symbol, f) in atoms {
            s.atoms.push(lattice.to_cartesian(DVec3::from(f)), el(symbol), 1.0, 0);
        }
        s.sites.push(mergen3d_core::Site::new("X", el(atoms[0].0)));
        s
    }

    pub fn fcc(symbol: &str, shift: [f64; 3]) -> Vec<(&str, [f64; 3])> {
        [[0.0, 0.0, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]]
            .into_iter()
            .map(|p| (symbol, std::array::from_fn(|i| (p[i] + shift[i]) % 1.0)))
            .collect()
    }

    pub fn silicon() -> Structure {
        let mut atoms = fcc("Si", [0.0; 3]);
        atoms.extend(fcc("Si", [0.25; 3]));
        cubic(5.431, &atoms)
    }

    /// The 48 rotations of m-3m: signed permutation matrices.
    pub fn cubic_rotations() -> Vec<[[i32; 3]; 3]> {
        let mut out = Vec::new();
        for p in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            for signs in 0..8 {
                let mut m = [[0; 3]; 3];
                for row in 0..3 {
                    m[row][p[row]] = if signs >> row & 1 == 1 { -1 } else { 1 };
                }
                out.push(m);
            }
        }
        out
    }

    fn cu_alpha1() -> Settings {
        Settings {
            radiation: Radiation::anode(Anode::Cu, false),
            two_theta: [10.0, 90.0],
            thermal: false,
            rotations: cubic_rotations(),
        }
    }

    #[test]
    fn silicon_has_the_diamond_reflections() {
        let pattern = powder_pattern(&silicon(), &cu_alpha1()).unwrap();
        let rows: Vec<([i32; 3], u32)> =
            pattern.peaks.iter().map(|p| (p.families[0].hkl, p.families[0].multiplicity)).collect();
        // (200) and (222) are forbidden in Fd-3m.
        assert_eq!(
            rows,
            [
                ([1, 1, 1], 8),
                ([2, 2, 0], 12),
                ([3, 1, 1], 24),
                ([4, 0, 0], 6),
                ([3, 3, 1], 24),
                ([4, 2, 2], 24)
            ]
        );
        // Bragg's law at a = 5.431 Å, λ = 1.54056 Å.
        let expected = [28.4413, 47.3010, 56.1202, 69.1272, 76.3731, 88.0263];
        for (peak, two_theta) in pattern.peaks.iter().zip(expected) {
            assert!((peak.two_theta - two_theta).abs() < 1e-4, "{} vs {two_theta}", peak.two_theta);
        }
        assert_eq!(pattern.peaks[0].intensity, 100.0);
        assert!(!pattern.hexagonal && pattern.missing.is_empty());
    }

    #[test]
    fn families_without_rotations_fall_back_on_equal_amplitudes() {
        let mut settings = cu_alpha1();
        settings.rotations.clear();
        let with = powder_pattern(&silicon(), &cu_alpha1()).unwrap();
        let without = powder_pattern(&silicon(), &settings).unwrap();
        assert_eq!(with.peaks.len(), without.peaks.len());
        for (a, b) in with.peaks.iter().zip(&without.peaks) {
            assert!((a.intensity - b.intensity).abs() < 1e-9);
            let count = |p: &Peak| p.families.iter().map(|f| f.multiplicity).sum::<u32>();
            assert_eq!(count(a), count(b));
        }
        // Identity only (P1): each family is a Friedel pair.
        settings.rotations = vec![[[1, 0, 0], [0, 1, 0], [0, 0, 1]]];
        let p1 = powder_pattern(&silicon(), &settings).unwrap();
        assert!(p1.peaks.iter().flat_map(|p| &p.families).all(|f| f.multiplicity == 2));
        assert_eq!(p1.peaks[0].families.len(), 4);
    }

    #[test]
    fn rock_salt_alternates_strong_and_weak_reflections() {
        let mut atoms = fcc("Na", [0.0; 3]);
        atoms.extend(fcc("Cl", [0.5, 0.0, 0.0]));
        let nacl = cubic(5.64, &atoms);
        let pattern = powder_pattern(&nacl, &cu_alpha1()).unwrap();
        let hkl: Vec<[i32; 3]> = pattern.peaks.iter().map(|p| p.families[0].hkl).collect();
        assert_eq!(&hkl[..4], [[1, 1, 1], [2, 0, 0], [2, 2, 0], [3, 1, 1]]);
        // F(111) = 4(f_Na − f_Cl), F(200) = 4(f_Na + f_Cl).
        let f111 = pattern.peaks[0].families[0].f;
        let s = 1.0 / (2.0 * pattern.peaks[0].d);
        let fa = |e: &str| scattering::xray(el(e), s).unwrap();
        assert!((f111 - 4.0 * (fa("Cl") - fa("Na"))).abs() < 1e-9);
        assert_eq!(pattern.peaks[1].intensity, 100.0);
    }

    #[test]
    fn thermal_factors_damp_high_angles() {
        let mut si = silicon();
        si.sites[0].u_iso = Some(0.01);
        let mut settings = cu_alpha1();
        let cold = powder_pattern(&si, &settings).unwrap();
        settings.thermal = true;
        let warm = powder_pattern(&si, &settings).unwrap();
        let b = 8.0 * PI * PI * 0.01;
        for (c, w) in cold.peaks.iter().zip(&warm.peaks) {
            // Relative to (111): exp(−2B (s² − s₁₁₁²)).
            let s2 = |p: &Peak| (0.5 / p.d).powi(2);
            let expected = c.intensity * (-2.0 * b * (s2(c) - s2(&cold.peaks[0]))).exp();
            assert!((w.intensity - expected).abs() < 1e-9 * expected.max(1.0));
        }
        assert!(warm.peaks[4].intensity < cold.peaks[4].intensity);
    }

    #[test]
    fn the_alpha2_line_follows_each_peak() {
        let mut settings = cu_alpha1();
        settings.radiation = Radiation::anode(Anode::Cu, true);
        let pattern = powder_pattern(&silicon(), &settings).unwrap();
        let sticks = pattern.sticks();
        assert_eq!(sticks.len(), 2 * pattern.peaks.len());
        let second = sticks.iter().find(|s| s.second && s.peak == 0).unwrap();
        assert!((second.two_theta - 28.5136).abs() < 1e-4, "{}", second.two_theta);
        assert!((second.intensity - 50.0).abs() < 0.5, "{}", second.intensity);
    }

    #[test]
    fn neutrons_see_negative_lengths() {
        // TiC-like rock salt: b(Ti) < 0 makes (111) stronger than (200).
        let mut atoms = fcc("Ti", [0.0; 3]);
        atoms.extend(fcc("C", [0.5, 0.0, 0.0]));
        let tic = cubic(4.33, &atoms);
        let mut settings = cu_alpha1();
        settings.radiation = Radiation::neutron(1.54);
        let pattern = powder_pattern(&tic, &settings).unwrap();
        let b = |e: &str| scattering::neutron(el(e)).unwrap();
        assert!((pattern.peaks[0].families[0].f - 4.0 * (b("C") - b("Ti")).abs()).abs() < 1e-9);
        assert!((pattern.peaks[1].families[0].f - 4.0 * (b("C") + b("Ti")).abs()).abs() < 1e-9);
    }

    #[test]
    fn bad_input_is_refused() {
        let si = silicon();
        let mut settings = cu_alpha1();
        settings.two_theta = [50.0, 40.0];
        assert_eq!(powder_pattern(&si, &settings), Err(DiffractionError::Range));
        settings.two_theta = [10.0, 90.0];
        settings.radiation.wavelength = 0.0;
        assert_eq!(powder_pattern(&si, &settings), Err(DiffractionError::Wavelength));
        let molecule = Structure::molecule("water");
        assert_eq!(powder_pattern(&molecule, &cu_alpha1()), Err(DiffractionError::NotPeriodic));
    }

    #[test]
    fn indices_read_with_four_numbers_on_hexagonal_axes() {
        assert_eq!(hkl_text([1, 0, 0], true), "1 0 -1 0");
        assert_eq!(hkl_text([1, -1, 2], false), "1 -1 2");
    }
}
