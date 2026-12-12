//! Vibrational modes: the displacements of a mode in a supercell, and the
//! positions along one period of its oscillation.
//!
//! The displacements follow phonopy's modulation. For a mode of wave vector
//! **q** with eigenvector **e** (mass-weighted, one complex 3-vector per atom
//! of the primitive cell), atom *s* of a supercell, a copy of primitive atom
//! *j* at **r** (fractional coordinates of the primitive cell), moves by
//!
//! **u**ₛ = A / √(N mⱼ) · e^{iφ} · **e**ⱼ · e^{2πi **q**·**r**}
//!
//! where N is the supercell's atom count. The phase φ is counted from the
//! first component of largest magnitude (atom by atom, x y z), so the
//! pattern does not depend on the phase the eigensolver gave **e**. The
//! displacement at phase angle θ of the oscillation is Re(**u** e^{−iθ});
//! at θ = 0 it is phonopy's modulated supercell.

use glam::DVec3;

use crate::build::{gather_columns, p1_symmetry};
use crate::lattice::Lattice;
use crate::structure::{Atoms, Structure};

/// Largest number of cells along an axis the automatic supercell takes for
/// one component of q: a 100 × 100 × 100 mesh's points fit.
pub const MAX_DENOMINATOR: u32 = 100;

/// How close q must come to a fraction of the supercell (phonopy prints q
/// with seven decimals; fractions of denominators up to
/// [`MAX_DENOMINATOR`] are 1e-4 apart or more, so there is no doubt).
const RATIONAL_TOLERANCE: f64 = 2e-6;

/// Relative tolerance for components of equal magnitude when the phase
/// reference is chosen (phonopy's `PHASE_REFERENCE_RTOL`).
const PHASE_REFERENCE_RTOL: f64 = 1e-8;

/// Most atoms a mode's supercell may have.
pub const MAX_ATOMS: usize = 2_000_000;

/// One complex 3-vector per atom: `re + i im`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComplexVectors {
    pub re: Vec<DVec3>,
    pub im: Vec<DVec3>,
}

impl ComplexVectors {
    pub fn zeros(n: usize) -> Self {
        Self { re: vec![DVec3::ZERO; n], im: vec![DVec3::ZERO; n] }
    }

    pub fn len(&self) -> usize {
        self.re.len()
    }

    pub fn is_empty(&self) -> bool {
        self.re.is_empty()
    }

    /// The real vectors at phase angle `theta` (radians): Re(v e^{−iθ}).
    pub fn at(&self, theta: f64) -> Vec<DVec3> {
        let (sin, cos) = theta.sin_cos();
        self.re.iter().zip(&self.im).map(|(&re, &im)| re * cos + im * sin).collect()
    }

    /// The longest of the real vectors over a whole period: the largest
    /// semi-major axis of the ellipses they trace.
    pub fn largest(&self) -> f64 {
        self.re.iter().zip(&self.im).map(|(&re, &im)| semi_major_axis(re, im)).fold(0.0, f64::max)
    }
}

/// Half the longest diameter of the ellipse `re cos θ + im sin θ`.
pub fn semi_major_axis(re: DVec3, im: DVec3) -> f64 {
    let (a, b, ab) = (re.length_squared(), im.length_squared(), re.dot(im));
    let half = 0.5 * (a - b);
    (0.5 * (a + b) + (half * half + ab * ab).sqrt()).max(0.0).sqrt()
}

/// The diagonal supercell a wave vector fits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Commensurate {
    /// Cells along a, b and c.
    pub counts: [u32; 3],
    /// q snapped onto the supercell: each component a multiple of
    /// 1 / count.
    pub q: DVec3,
    /// Whether q fits the supercell; otherwise the nearest fit up to
    /// [`MAX_DENOMINATOR`] was taken.
    pub exact: bool,
}

/// The smallest diagonal supercell in which a mode of wave vector `q`
/// (reduced coordinates of the reciprocal lattice) repeats.
pub fn commensurate(q: DVec3) -> Commensurate {
    let mut counts = [1; 3];
    let mut snapped = [0.0; 3];
    let mut exact = true;
    for axis in 0..3 {
        let x = q[axis];
        // How far q is from the nearest multiple of 1 / n.
        let error = |n: u32| {
            let n = f64::from(n);
            (x - (x * n).round() / n).abs()
        };
        let n = (1..=MAX_DENOMINATOR).find(|&n| error(n) < RATIONAL_TOLERANCE);
        let n = n.unwrap_or_else(|| {
            exact = false;
            // The nearest fraction, of the smallest supercell among equals.
            (1..=MAX_DENOMINATOR).min_by(|&a, &b| error(a).total_cmp(&error(b))).unwrap_or(1)
        });
        counts[axis] = n;
        snapped[axis] = (x * f64::from(n)).round() / f64::from(n);
    }
    Commensurate { counts, q: DVec3::from_array(snapped), exact }
}

/// Whether `q` repeats in a supercell of `counts`.
pub fn fits(q: DVec3, counts: [u32; 3]) -> bool {
    (0..3).all(|axis| {
        let n = f64::from(counts[axis]);
        (q[axis] - (q[axis] * n).round() / n).abs() < RATIONAL_TOLERANCE
    })
}

/// How large the displacements are made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amplitude {
    /// phonopy's amplitude, in √amu·Å.
    Phonopy(f64),
    /// The largest displacement of any atom over a period, in Å.
    Largest(f64),
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ModeError {
    #[error("the eigenvector has {got} atoms, the structure {atoms}")]
    AtomCount { got: usize, atoms: usize },
    #[error("there are {got} masses for {atoms} atoms")]
    Masses { got: usize, atoms: usize },
    #[error("atom {0} has no positive mass")]
    Mass(usize),
    #[error("a structure without a unit cell has only modes at q = 0")]
    NotPeriodic,
    #[error("a supercell needs at least one cell along each axis")]
    EmptySupercell,
    #[error("the supercell would have {0} atoms; at most {MAX_ATOMS} are allowed")]
    TooMany(usize),
    #[error("the mode does not move any atom")]
    NoMotion,
}

/// A mode's displacements in a supercell.
#[derive(Clone, Debug)]
pub struct Modulation {
    /// The supercell, atoms at rest; P1, ordered by the primitive atom they
    /// copy, then by cell (a fastest).
    pub supercell: Structure,
    /// Complex displacement of each supercell atom, in Å.
    pub displacement: ComplexVectors,
    /// The primitive atom each supercell atom copies.
    pub primitive_atoms: Vec<u32>,
    pub counts: [u32; 3],
    /// The wave vector used (reduced coordinates).
    pub q: DVec3,
}

impl Modulation {
    /// Atom positions at phase angle `theta` (radians) of the oscillation.
    pub fn positions_at(&self, theta: f64) -> Vec<DVec3> {
        let (sin, cos) = theta.sin_cos();
        let d = &self.displacement;
        self.supercell
            .atoms
            .positions()
            .iter()
            .zip(d.re.iter().zip(&d.im))
            .map(|(&p, (&re, &im))| p + re * cos + im * sin)
            .collect()
    }

    /// The largest displacement of any atom over a period, in Å.
    pub fn largest(&self) -> f64 {
        self.displacement.largest()
    }

    /// Scales the displacements so the largest is `length` Å.
    pub fn scale_to(&mut self, length: f64) {
        let largest = self.largest();
        if largest > 0.0 {
            let k = length / largest;
            self.displacement.re.iter_mut().for_each(|v| *v *= k);
            self.displacement.im.iter_mut().for_each(|v| *v *= k);
        }
    }
}

/// A mode of `primitive` (atoms with `masses` in amu) as displacements of a
/// supercell of `counts` cells: wave vector `q` in reduced coordinates,
/// eigenvector `eigenvector` (one complex 3-vector per primitive atom),
/// phase `phase_degrees` of the reference component, size `amplitude`.
pub fn modulation(
    primitive: &Structure,
    masses: &[f64],
    q: DVec3,
    eigenvector: &ComplexVectors,
    counts: [u32; 3],
    phase_degrees: f64,
    amplitude: Amplitude,
) -> Result<Modulation, ModeError> {
    let atoms = primitive.atoms.len();
    if eigenvector.len() != atoms || eigenvector.im.len() != atoms {
        return Err(ModeError::AtomCount { got: eigenvector.len(), atoms });
    }
    if masses.len() != atoms {
        return Err(ModeError::Masses { got: masses.len(), atoms });
    }
    if let Some(bad) = masses.iter().position(|&m| !(m > 0.0 && m.is_finite())) {
        return Err(ModeError::Mass(bad));
    }
    if counts.contains(&0) {
        return Err(ModeError::EmptySupercell);
    }
    let cells = counts.iter().map(|&n| n as usize).product::<usize>();
    let total = cells.saturating_mul(atoms);
    if total > MAX_ATOMS {
        return Err(ModeError::TooMany(total));
    }
    let lattice = primitive.lattice;
    if lattice.is_none() && (q != DVec3::ZERO || cells != 1) {
        return Err(ModeError::NotPeriodic);
    }

    // Each primitive atom's fractional position in [0, 1), so its copy in
    // the first cell is where phonopy has it.
    let fractional: Vec<DVec3> = match lattice {
        Some(l) => primitive.atoms.positions().iter().map(|&p| wrap(l.to_fractional(p))).collect(),
        None => vec![DVec3::ZERO; atoms],
    };
    let tau = std::f64::consts::TAU;
    let scale = 1.0 / (total as f64).sqrt();
    // e_j / √m_j, before the phase of the copy.
    let weighted: Vec<(DVec3, DVec3)> = (0..atoms)
        .map(|j| {
            let w = scale / masses[j].sqrt();
            (eigenvector.re[j] * w, eigenvector.im[j] * w)
        })
        .collect();

    // The phase reference: the first component of largest magnitude, in
    // the copy of its atom in the first cell.
    let magnitude = |j: usize, k: usize| weighted[j].0[k].hypot(weighted[j].1[k]);
    let largest = (0..atoms)
        .flat_map(|j| (0..3).map(move |k| (j, k)))
        .fold(0.0, |m, (j, k)| f64::max(m, magnitude(j, k)));
    if largest == 0.0 {
        return Err(ModeError::NoMotion);
    }
    let (rj, rk) = (0..atoms)
        .flat_map(|j| (0..3).map(move |k| (j, k)))
        .find(|&(j, k)| (magnitude(j, k) - largest).abs() <= PHASE_REFERENCE_RTOL * largest)
        .expect("the largest component is among them");
    let (re, im) = rotate((weighted[rj].0[rk], weighted[rj].1[rk]), tau * q.dot(fractional[rj]));
    let norm = re.hypot(im);
    // e^{iφ} / (u_ref / |u_ref|)
    let fix = rotate((re / norm, -im / norm), phase_degrees.to_radians());

    let supercell_lattice = lattice.map(|l| {
        let [a, b, c] = l.vectors();
        Lattice::new(a * f64::from(counts[0]), b * f64::from(counts[1]), c * f64::from(counts[2]))
            .expect("a multiple of a cell is a cell")
    });
    let mut out = Atoms::with_capacity(total);
    let mut displacement =
        ComplexVectors { re: Vec::with_capacity(total), im: Vec::with_capacity(total) };
    let mut primitive_atoms = Vec::with_capacity(total);
    let mut rows = Vec::with_capacity(total);
    for j in 0..atoms {
        let (element, occupancy, site) = primitive.atoms.species(j);
        for c in 0..counts[2] {
            for b in 0..counts[1] {
                for a in 0..counts[0] {
                    let r = fractional[j] + DVec3::new(f64::from(a), f64::from(b), f64::from(c));
                    let position = match lattice {
                        Some(l) => l.to_cartesian(r),
                        None => primitive.atoms.positions()[j],
                    };
                    let phase = multiply(fix, rotate((1.0, 0.0), tau * q.dot(r)));
                    let (wr, wi) = weighted[j];
                    // (wr + i wi)(pr + i pi)
                    displacement.re.push(wr * phase.0 - wi * phase.1);
                    displacement.im.push(wr * phase.1 + wi * phase.0);
                    out.push(position, element, occupancy, site);
                    primitive_atoms.push(j as u32);
                    rows.push(Some(j));
                }
            }
        }
    }

    let mut supercell = Structure {
        title: primitive.title.clone(),
        lattice: supercell_lattice,
        pbc: primitive.pbc,
        sites: primitive
            .sites
            .iter()
            .cloned()
            .map(|mut s| {
                s.fract = None;
                s
            })
            .collect(),
        atoms: out,
        bonds: Vec::new(),
        symmetry: lattice.map(|_| p1_symmetry()),
        columns: gather_columns(&primitive.columns, &rows),
        info: primitive.info.clone(),
    };
    if cells == 1 {
        supercell.bonds = primitive.bonds.clone();
    }
    let mut modulation = Modulation { supercell, displacement, primitive_atoms, counts, q };
    match amplitude {
        Amplitude::Phonopy(a) => {
            modulation.displacement.re.iter_mut().for_each(|v| *v *= a);
            modulation.displacement.im.iter_mut().for_each(|v| *v *= a);
        }
        Amplitude::Largest(length) => modulation.scale_to(length),
    }
    Ok(modulation)
}

/// A fractional position in [0, 1) along each axis; values a hair below a
/// whole number count as that number.
fn wrap(f: DVec3) -> DVec3 {
    f.to_array()
        .map(|x| {
            let w = x - x.floor();
            if 1.0 - w < 1e-10 { 0.0 } else { w }
        })
        .into()
}

/// `z e^{iθ}` for `z = (re, im)`.
fn rotate((re, im): (f64, f64), theta: f64) -> (f64, f64) {
    let (sin, cos) = theta.sin_cos();
    (re * cos - im * sin, re * sin + im * cos)
}

fn multiply((a, b): (f64, f64), (c, d): (f64, f64)) -> (f64, f64) {
    (a * c - b * d, a * d + b * c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Element, Site};

    fn chain() -> Structure {
        let mut s = Structure::crystal(
            "chain",
            Lattice::new(DVec3::X * 3.0, DVec3::Y * 3.0, DVec3::Z * 3.0).unwrap(),
        );
        let a = s.add_site(Site::new("Na", Element::new(11).unwrap()));
        let b = s.add_site(Site::new("Cl", Element::new(17).unwrap()));
        s.push_atom(DVec3::ZERO, a);
        s.push_atom(DVec3::new(1.5, 0.0, 0.0), b);
        s
    }

    fn vectors(re: &[[f64; 3]]) -> ComplexVectors {
        ComplexVectors {
            re: re.iter().map(|&v| DVec3::from_array(v)).collect(),
            im: vec![DVec3::ZERO; re.len()],
        }
    }

    #[test]
    fn commensurate_supercells_are_the_smallest() {
        let c = commensurate(DVec3::new(0.5, 0.0, 0.3333333));
        assert_eq!(c.counts, [2, 1, 3]);
        assert!(c.exact);
        assert!((c.q.z - 1.0 / 3.0).abs() < 1e-15);
        assert_eq!(commensurate(DVec3::new(-0.25, 0.75, 1.0)).counts, [4, 4, 1]);
        // A 40 × 40 × 40 mesh's point next to Γ.
        let near = commensurate(DVec3::splat(-0.025));
        assert_eq!((near.counts, near.exact), ([40; 3], true));
        let odd = commensurate(DVec3::new(0.3141593, 0.0, 0.0));
        assert!(!odd.exact);
        // The nearest fraction, 11/35, not the smallest cell.
        assert_eq!(odd.counts[0], 35);
        assert!((odd.q.x - 11.0 / 35.0).abs() < 1e-15);
        assert!(fits(DVec3::new(0.5, 0.0, 0.25), [2, 1, 4]));
        assert!(fits(DVec3::new(0.5, 0.0, 0.25), [4, 3, 8]));
        assert!(!fits(DVec3::new(0.5, 0.0, 0.25), [3, 1, 4]));
    }

    #[test]
    fn the_largest_excursion_is_the_semi_major_axis() {
        let r = semi_major_axis(DVec3::X * 2.0, DVec3::Y);
        assert!((r - 2.0).abs() < 1e-12);
        let r = semi_major_axis(DVec3::X, DVec3::X);
        assert!((r - 2f64.sqrt()).abs() < 1e-12);
    }

    #[test]
    fn a_zone_boundary_mode_alternates_between_cells() {
        // Both atoms move along x; at q = (½, 0, 0) copies one cell apart move
        // in opposite directions.
        let s = chain();
        let e = vectors(&[[0.6, 0.0, 0.0], [0.8, 0.0, 0.0]]);
        let m = modulation(
            &s,
            &[23.0, 35.45],
            DVec3::new(0.5, 0.0, 0.0),
            &e,
            [2, 1, 1],
            0.0,
            Amplitude::Largest(0.5),
        )
        .unwrap();
        assert_eq!(m.supercell.atoms.len(), 4);
        assert_eq!(m.primitive_atoms, [0, 0, 1, 1]);
        let d = m.displacement.at(0.0);
        assert!((m.largest() - 0.5).abs() < 1e-12);
        // The phase is counted from Cl (|e|/√m is larger there), so Cl
        // copies move furthest at phase 0, in opposite directions. Na sits
        // half a cell from Cl: e^{2πi q·r} = i puts it a quarter period
        // away (phonopy's convention keeps the positions in the phase), at
        // rest now and furthest a quarter period later.
        assert!(d[2].x.abs() > 0.1 && (d[2].x + d[3].x).abs() < 1e-12, "{d:?}");
        assert!(d[0].length() < 1e-12 && d[1].length() < 1e-12, "{d:?}");
        let later = m.displacement.at(std::f64::consts::FRAC_PI_2);
        assert!(later[2].length() < 1e-12 && later[3].length() < 1e-12, "{later:?}");
        assert!(later[0].x.abs() > 0.1 && (later[0].x + later[1].x).abs() < 1e-12, "{later:?}");
        assert_eq!(m.supercell.lattice.unwrap().a(), DVec3::new(6.0, 0.0, 0.0));
        m.supercell.validate().unwrap();
    }

    #[test]
    fn the_phase_does_not_depend_on_the_eigenvector_phase() {
        let s = chain();
        let e = ComplexVectors {
            re: vec![DVec3::new(0.3, 0.1, 0.0), DVec3::new(0.0, 0.5, 0.2)],
            im: vec![DVec3::new(0.2, -0.4, 0.1), DVec3::new(0.6, 0.0, 0.1)],
        };
        let q = DVec3::new(0.25, 0.0, 0.0);
        let a =
            modulation(&s, &[1.0, 2.0], q, &e, [4, 1, 1], 30.0, Amplitude::Phonopy(1.0)).unwrap();
        let turn = (0.7f64).sin_cos();
        let turned = ComplexVectors {
            re: e.re.iter().zip(&e.im).map(|(&r, &i)| r * turn.1 - i * turn.0).collect(),
            im: e.re.iter().zip(&e.im).map(|(&r, &i)| r * turn.0 + i * turn.1).collect(),
        };
        let b = modulation(&s, &[1.0, 2.0], q, &turned, [4, 1, 1], 30.0, Amplitude::Phonopy(1.0))
            .unwrap();
        for (x, y) in a.displacement.re.iter().zip(&b.displacement.re) {
            assert!((*x - *y).length() < 1e-12);
        }
    }

    #[test]
    fn molecules_have_only_gamma_modes() {
        let mut s = Structure::molecule("CO");
        let c = s.element_site(Element::C);
        let o = s.element_site(Element::O);
        s.push_atom(DVec3::ZERO, c);
        s.push_atom(DVec3::new(0.0, 0.0, 1.13), o);
        let e = vectors(&[[0.0, 0.0, 0.75], [0.0, 0.0, -0.66]]);
        let m =
            modulation(&s, &[12.0, 16.0], DVec3::ZERO, &e, [1, 1, 1], 0.0, Amplitude::Largest(0.2))
                .unwrap();
        assert!(m.supercell.lattice.is_none());
        assert_eq!(m.positions_at(0.0).len(), 2);
        let err = modulation(
            &s,
            &[12.0, 16.0],
            DVec3::X * 0.5,
            &e,
            [2, 1, 1],
            0.0,
            Amplitude::Largest(0.2),
        );
        assert_eq!(err.unwrap_err(), ModeError::NotPeriodic);
    }
}
