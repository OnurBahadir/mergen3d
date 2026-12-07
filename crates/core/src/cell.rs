//! Cell operations: changing a crystal's cell by a matrix (a supercell is
//! the diagonal case) and straining it.
//!
//! A new cell's atoms are gathered from lattice translations of the old
//! ones. The result is in P1: the old sites become groups of their atoms
//! and keep their labels (`Ti1` → the 8 Ti of a 2 × 2 × 2 supercell).
//! Straining keeps the atoms' fractional coordinates, and the space group
//! as long as its operations still fit the new cell.

use std::collections::HashMap;

use glam::{DMat3, DVec3};
use rayon::prelude::*;

use crate::build::{self, BuildError};
use crate::edit::{Edit, ReplaceContents};
use crate::lattice::{Lattice, LatticeError};
use crate::structure::{Atoms, Structure};
use crate::symop::wrap;

/// Most atoms a cell operation may make.
pub const MAX_ATOMS: usize = 10_000_000;

/// Copies of atoms closer than this (Å) in a new cell are one atom: a
/// fractional matrix lands equivalent atoms of a centred cell on each other.
const MERGE: f64 = 0.01;

/// How far (in fractional units of the new cell) an atom may lie outside
/// it and still count as inside, snapped onto its face.
const FACE: f64 = 1e-6;

/// Most lattice translations a change may try.
const MAX_TRANSLATIONS: usize = 100_000_000;

/// A change of cell. Row *i* of `matrix` gives the new vector in terms of
/// the old ones (a′ = m₀₀ a + m₀₁ b + m₀₂ c, as pymatgen and ASE write
/// it); `origin` is where the new cell starts, in old fractional
/// coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellChange {
    pub matrix: [[f64; 3]; 3],
    pub origin: DVec3,
}

impl CellChange {
    pub const IDENTITY: Self =
        Self { matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], origin: DVec3::ZERO };

    /// `a × b × c` copies of the cell.
    pub fn supercell(counts: [u32; 3]) -> Self {
        let mut change = Self::IDENTITY;
        for (axis, &n) in counts.iter().enumerate() {
            change.matrix[axis][axis] = f64::from(n);
        }
        change
    }

    /// The change of an integer matrix, origin kept.
    pub fn integral(matrix: [[i32; 3]; 3]) -> Self {
        Self { matrix: matrix.map(|row| row.map(f64::from)), origin: DVec3::ZERO }
    }

    /// Columns are the new vectors in old fractional coordinates.
    fn columns(&self) -> DMat3 {
        DMat3::from_cols_array_2d(&self.matrix)
    }

    /// How many old cells fit in the new one; negative when the new cell
    /// has the other handedness.
    pub fn determinant(&self) -> f64 {
        self.columns().determinant()
    }

    /// Whether every entry is a whole number: the new cell is then made of
    /// whole old cells and no atoms land on each other.
    pub fn is_integral(&self) -> bool {
        self.matrix.iter().flatten().all(|&m| (m - m.round()).abs() < 1e-9)
    }

    /// Whether it changes nothing.
    pub fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    /// The new cell made from `lattice`.
    pub fn lattice(&self, lattice: &Lattice) -> Result<Lattice, LatticeError> {
        let old = lattice.vectors();
        let new = self.matrix.map(|row| row[0] * old[0] + row[1] * old[1] + row[2] * old[2]);
        Lattice::new(new[0], new[1], new[2])
    }

    /// How many atoms the new cell should hold for `atoms` in the old one.
    pub fn expected_atoms(&self, atoms: usize) -> f64 {
        atoms as f64 * self.determinant().abs()
    }
}

/// `structure` in the cell `change` makes: P1, sites as groups of their
/// atoms, atoms ordered by the old atom they copy. The new cell starts at
/// the Cartesian origin, so an origin shift moves the atoms. Fails if the matrix is
/// singular, the result too large, or (for a fractional matrix) the atoms
/// do not repeat with the new translations, which shows as more atoms than
/// the new volume holds.
pub fn changed(structure: &Structure, change: &CellChange) -> Result<Structure, BuildError> {
    let old = structure.lattice.ok_or(BuildError::NotCrystal)?;
    if change.determinant().abs() < 1e-9 {
        return Err(BuildError::Singular);
    }
    let lattice = change.lattice(&old).map_err(|_| BuildError::Singular)?;
    let expected = change.expected_atoms(structure.atoms.len());
    if expected > MAX_ATOMS as f64 + 0.5 {
        return Err(BuildError::TooMany(expected.round() as usize));
    }
    let base = build::reduced(structure);
    let columns = change.columns();
    let to_new = columns.inverse();
    let translations = translations(&columns, change.origin)?;
    let shifts: Vec<DVec3> = translations.iter().map(|&n| to_new * n).collect();
    let starts: Vec<DVec3> = base
        .atoms
        .positions()
        .par_iter()
        .map(|&p| to_new * (old.to_fractional(p).map(wrap) - change.origin))
        .collect();
    let mut images: Vec<(u32, DVec3)> = starts
        .par_iter()
        .enumerate()
        .flat_map_iter(|(atom, &start)| {
            shifts.iter().filter_map(move |&shift| {
                let f = start + shift;
                let inside =
                    f.cmpge(DVec3::splat(-FACE)).all() && f.cmplt(DVec3::splat(1.0 - FACE)).all();
                inside.then(|| (atom as u32, f.max(DVec3::ZERO)))
            })
        })
        .collect();
    if !change.is_integral() {
        images = merged(images, &base.atoms, &lattice);
    }
    if (images.len() as f64 - expected).abs() > 0.5 {
        return Err(BuildError::Mismatch { atoms: images.len(), expected });
    }
    let mut atoms = Atoms::with_capacity(images.len());
    let mut rows = Vec::with_capacity(images.len());
    for &(atom, f) in &images {
        let (element, occupancy, site) = base.atoms.species(atom as usize);
        atoms.push(lattice.to_cartesian(f), element, occupancy, site);
        rows.push(Some(atom as usize));
    }
    let mut sites = build::prune_sites(&base.sites, &mut atoms);
    // Anisotropic displacements are written in the cell's basis.
    for site in &mut sites {
        if let Some(u) = site.u_aniso {
            site.u_aniso = Some(build::u_in_cell(&lattice, build::u_cartesian(&old, u)));
        }
    }
    Ok(Structure {
        title: base.title.clone(),
        lattice: Some(lattice),
        pbc: base.pbc,
        sites,
        atoms,
        bonds: Vec::new(),
        symmetry: Some(build::p1_symmetry()),
        columns: build::gather_columns(&base.columns, &rows),
        info: base.info.clone(),
    })
}

/// Changes a crystal's cell (see [`changed`]); `description` names the
/// edit ("Make 2 × 2 × 1 supercell").
pub fn change_cell(
    structure: &Structure,
    change: &CellChange,
    description: impl Into<String>,
) -> Result<Box<dyn Edit>, BuildError> {
    let edited = changed(structure, change)?;
    Ok(Box::new(ReplaceContents::new(description, edited)))
}

/// The edit's name for a supercell: "Make 2 × 2 × 1 supercell".
pub fn supercell_description(counts: [u32; 3]) -> String {
    let [a, b, c] = counts;
    format!("Make {a} × {b} × {c} supercell")
}

/// Integer translations (old fractional) whose copies of atoms in the old
/// cell may land in the new one: those of the box around its corners.
fn translations(columns: &DMat3, origin: DVec3) -> Result<Vec<DVec3>, BuildError> {
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for corner in 0..8u32 {
        let s =
            DVec3::new(f64::from(corner & 1), f64::from(corner >> 1 & 1), f64::from(corner >> 2));
        let at = origin + *columns * s;
        lo = lo.min(at);
        hi = hi.max(at);
    }
    // A copy f + n of an atom at f in [0, 1) lies in [n, n + 1).
    let from = (lo - 1e-6).floor() - 1.0;
    let to = (hi + 1e-6).ceil();
    let counts = (to - from + 1.0).max(DVec3::ZERO);
    let total = counts.x * counts.y * counts.z;
    if total > MAX_TRANSLATIONS as f64 {
        return Err(BuildError::TooMany(total as usize));
    }
    let mut out = Vec::with_capacity(total as usize);
    let [x0, y0, z0] = from.to_array().map(|v| v as i64);
    let [x1, y1, z1] = to.to_array().map(|v| v as i64);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                out.push(DVec3::new(x as f64, y as f64, z as f64));
            }
        }
    }
    Ok(out)
}

/// `images` (old atom, new fractional position) without copies of the same
/// species closer than [`MERGE`] to an earlier one, across the cell's faces
/// too. Order is kept.
fn merged(images: Vec<(u32, DVec3)>, atoms: &Atoms, lattice: &Lattice) -> Vec<(u32, DVec3)> {
    let lengths = lattice.vectors().map(DVec3::length);
    let bins = lengths.map(|l| ((l / (4.0 * MERGE)).floor() as i64).clamp(1, 1 << 20));
    let bin_of = |f: DVec3| -> [i64; 3] {
        let f = f.to_array();
        std::array::from_fn(|k| ((f[k] * bins[k] as f64).floor() as i64).rem_euclid(bins[k]))
    };
    let species = |atom: u32| {
        let (element, occupancy, _) = atoms.species(atom as usize);
        (element, occupancy.to_bits())
    };
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut kept: Vec<(u32, DVec3)> = Vec::with_capacity(images.len());
    for (atom, f) in images {
        let bin = bin_of(f);
        let mut duplicate = false;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let key = [
                        (bin[0] + dx).rem_euclid(bins[0]),
                        (bin[1] + dy).rem_euclid(bins[1]),
                        (bin[2] + dz).rem_euclid(bins[2]),
                    ];
                    let Some(list) = grid.get(&key) else { continue };
                    for &k in list {
                        let (other, g) = kept[k];
                        if species(other) == species(atom)
                            && lattice.periodic_distance(f, g) < MERGE
                        {
                            duplicate = true;
                            break 'search;
                        }
                    }
                }
            }
        }
        if !duplicate {
            grid.entry(bin).or_default().push(kept.len());
            kept.push((atom, f));
        }
    }
    kept
}

/// The cell with a, b and c lengthened by `percent` each (angles kept).
pub fn strained_axes(lattice: &Lattice, percent: [f64; 3]) -> Result<Lattice, LatticeError> {
    let [a, b, c] = lattice.vectors();
    let scale = percent.map(|p| 1.0 + p / 100.0);
    Lattice::new(a * scale[0], b * scale[1], c * scale[2])
}

/// The cell deformed by the symmetric Cartesian strain tensor ε, given in
/// percent in Voigt order xx, yy, zz, yz, xz, xy (tensor components, so a
/// shear angle γ needs γ/2): each vector v becomes (I + ε) v.
pub fn strained_tensor(lattice: &Lattice, voigt: [f64; 6]) -> Result<Lattice, LatticeError> {
    let [xx, yy, zz, yz, xz, xy] = voigt.map(|v| v / 100.0);
    let deformation = DMat3::from_cols(
        DVec3::new(1.0 + xx, xy, xz),
        DVec3::new(xy, 1.0 + yy, yz),
        DVec3::new(xz, yz, 1.0 + zz),
    );
    let [a, b, c] = lattice.vectors().map(|v| deformation * v);
    Lattice::new(a, b, c)
}

/// `structure` in the strained cell `lattice`, atoms keeping their
/// fractional coordinates. The space group stays if its operations fit the
/// new cell; otherwise the structure is reduced to P1 first.
pub fn strained(structure: &Structure, lattice: Lattice) -> Result<Structure, BuildError> {
    let old = structure.lattice.ok_or(BuildError::NotCrystal)?;
    let fits = structure.operations().iter().all(|op| keeps_metric(op.rotation_matrix(), &lattice));
    let mut edited = if fits { structure.clone() } else { build::reduced(structure) };
    for p in edited.atoms.positions_mut() {
        *p = lattice.to_cartesian(old.to_fractional(*p));
    }
    edited.lattice = Some(lattice);
    Ok(edited)
}

/// Strains a crystal's cell to `lattice` (see [`strained`]).
pub fn strain(
    structure: &Structure,
    lattice: Lattice,
    description: impl Into<String>,
) -> Result<Box<dyn Edit>, BuildError> {
    let edited = strained(structure, lattice)?;
    Ok(Box::new(ReplaceContents::new(description, edited)))
}

/// The edit's name for a strain along the axes: "Strain a +1%, c −0.5%".
pub fn strain_description(percent: [f64; 3]) -> String {
    let parts: Vec<String> = ["a", "b", "c"]
        .iter()
        .zip(percent)
        .filter(|(_, p)| *p != 0.0)
        .map(|(axis, p)| {
            let sign = if p > 0.0 { "+" } else { "−" };
            format!("{axis} {sign}{}%", trim(p.abs()))
        })
        .collect();
    if parts.is_empty() { "Strain cell".into() } else { format!("Strain {}", parts.join(", ")) }
}

/// A number without trailing zeros: `0.5`, `2`.
fn trim(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Whether a rotation (fractional basis) keeps the metric of `lattice`,
/// so that it is still a symmetry of the cell's shape.
fn keeps_metric(rotation: DMat3, lattice: &Lattice) -> bool {
    let m = lattice.matrix();
    let metric = m.transpose() * m;
    let turned = rotation.transpose() * metric * rotation;
    let scale = metric.to_cols_array().iter().fold(0.0_f64, |s, v| s.max(v.abs()));
    turned
        .to_cols_array()
        .iter()
        .zip(metric.to_cols_array())
        .all(|(a, b)| (a - b).abs() <= 1e-6 * scale)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::FREE_AXES;
    use crate::edit::History;
    use crate::element::Element;
    use crate::lattice::LatticeParameters;
    use crate::structure::{Column, ColumnData, DeclaredSymmetry, Site};
    use crate::symop::SymOp;

    fn cubic(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    /// SrTiO₃ in P1 as a POSCAR gives it: one group per element, with
    /// selective dynamics fixing Sr.
    fn perovskite() -> Structure {
        let mut s = Structure::crystal("SrTiO3", cubic(3.905));
        let sr = s.element_site(Element::from_symbol("Sr").unwrap());
        let ti = s.element_site(Element::from_symbol("Ti").unwrap());
        let o = s.element_site(Element::O);
        let lattice = s.lattice.unwrap();
        let mut put = |f: [f64; 3], site| {
            s.push_atom(lattice.to_cartesian(DVec3::from_array(f)), site);
        };
        put([0.0, 0.0, 0.0], sr);
        put([0.5, 0.5, 0.5], ti);
        put([0.5, 0.5, 0.0], o);
        put([0.5, 0.0, 0.5], o);
        put([0.0, 0.5, 0.5], o);
        let mut free = vec![true; 15];
        free[..3].copy_from_slice(&[false; 3]);
        s.columns.push(Column {
            name: FREE_AXES.into(),
            data: ColumnData::Logical { width: 3, values: free },
        });
        s
    }

    /// NaCl from Fm-3m: 4 Na and 4 Cl in the conventional cell.
    fn rock_salt() -> Structure {
        let ops = fcc_ops();
        let symmetry = DeclaredSymmetry { number: Some(225), ops, ..Default::default() };
        let sites = vec![
            Site::new("Na1", Element::from_symbol("Na").unwrap()).at(DVec3::ZERO),
            Site::new("Cl1", Element::from_symbol("Cl").unwrap()).at(DVec3::splat(0.5)),
        ];
        Structure::from_asymmetric_unit("NaCl", cubic(5.64), sites, symmetry, Default::default())
    }

    /// The centring translations of F with the identity (enough to expand
    /// the two special positions of rock salt).
    fn fcc_ops() -> Vec<SymOp> {
        ["x,y,z", "x,y+1/2,z+1/2", "x+1/2,y,z+1/2", "x+1/2,y+1/2,z"]
            .map(|t| SymOp::parse(t).unwrap())
            .to_vec()
    }

    fn fractional(s: &Structure) -> Vec<DVec3> {
        let lattice = s.lattice.unwrap();
        s.atoms.positions().iter().map(|&p| lattice.to_fractional(p)).collect()
    }

    #[test]
    fn supercells_copy_atoms_sites_and_columns() {
        let s = perovskite();
        let big = changed(&s, &CellChange::supercell([2, 2, 1])).unwrap();
        assert_eq!(big.atoms.len(), 20);
        let p = big.lattice.unwrap().parameters();
        assert!((p.a - 7.81).abs() < 1e-9 && (p.c - 3.905).abs() < 1e-9);
        // Sites stay groups with their labels; atoms follow the old order.
        let labels: Vec<&str> = big.sites.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, ["Sr", "Ti", "O"]);
        assert_eq!(big.atoms.sites()[..4], [0, 0, 0, 0]);
        assert_eq!(big.atoms.sites()[8..12], [2, 2, 2, 2]);
        assert!(
            fractional(&big)
                .iter()
                .all(|f| f.cmpge(DVec3::ZERO).all() && f.cmplt(DVec3::ONE).all())
        );
        // Every copy of Sr stays fixed.
        let Some(Column { data: ColumnData::Logical { values, .. }, .. }) = big.column(FREE_AXES)
        else {
            panic!("the column is kept");
        };
        assert_eq!(values.len(), 60);
        assert!(values[..12].iter().all(|v| !v) && values[12..].iter().all(|&v| v));
        assert_eq!(big.symmetry.as_ref().unwrap().number, Some(1));
    }

    #[test]
    fn supercells_undo_exactly() {
        let mut s = rock_salt();
        let original = s.clone();
        let mut history = History::default();
        let counts = [2, 1, 3];
        let edit = change_cell(&s, &CellChange::supercell(counts), supercell_description(counts));
        let edit = edit.unwrap();
        assert_eq!(edit.description(), "Make 2 × 1 × 3 supercell");
        history.perform(edit, &mut s);
        assert_eq!(s.atoms.len(), 48);
        history.undo(&mut s);
        assert_eq!(s, original);
    }

    #[test]
    fn a_fractional_matrix_makes_the_primitive_cell_of_rock_salt() {
        let s = rock_salt();
        let half = 0.5;
        let change = CellChange {
            matrix: [[0.0, half, half], [half, 0.0, half], [half, half, 0.0]],
            origin: DVec3::ZERO,
        };
        let primitive = changed(&s, &change).unwrap();
        assert_eq!(primitive.atoms.len(), 2);
        let p = primitive.lattice.unwrap().parameters();
        assert!((p.a - 5.64 / 2f64.sqrt()).abs() < 1e-9);
        assert!((p.alpha - 60.0).abs() < 1e-9);
        let elements: Vec<&str> = primitive.atoms.elements().iter().map(|e| e.symbol()).collect();
        assert_eq!(elements, ["Na", "Cl"]);
    }

    #[test]
    fn matrices_the_structure_does_not_repeat_with_are_refused() {
        let s = perovskite();
        let half = 0.5;
        let change = CellChange {
            matrix: [[0.0, half, half], [half, 0.0, half], [half, half, 0.0]],
            origin: DVec3::ZERO,
        };
        assert!(matches!(changed(&s, &change), Err(BuildError::Mismatch { .. })));
        let flat = CellChange {
            matrix: [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            ..CellChange::IDENTITY
        };
        assert_eq!(changed(&s, &flat).unwrap_err(), BuildError::Singular);
        let huge = CellChange::supercell([200, 200, 200]);
        assert!(matches!(changed(&s, &huge), Err(BuildError::TooMany(40_000_000))));
        assert_eq!(changed(&Structure::molecule("m"), &huge).unwrap_err(), BuildError::NotCrystal);
    }

    #[test]
    fn skewed_matrices_and_origin_shifts_keep_every_atom_once() {
        let s = perovskite();
        // a′ = a − b, b′ = a + b: twice the cell, turned 45°.
        let mut change = CellChange::integral([[1, -1, 0], [1, 1, 0], [0, 0, 1]]);
        change.origin = DVec3::new(0.5, 0.0, 0.0);
        let turned = changed(&s, &change).unwrap();
        assert_eq!(turned.atoms.len(), 10);
        let p = turned.lattice.unwrap().parameters();
        assert!((p.a - 3.905 * 2f64.sqrt()).abs() < 1e-9 && (p.gamma - 90.0).abs() < 1e-9);
        // Each atom is a lattice translation of an old one of its element,
        // seen from the new origin (the new cell starts at zero).
        let old = s.lattice.unwrap();
        let lattice = turned.lattice.unwrap();
        for (i, &position) in turned.atoms.positions().iter().enumerate() {
            let f = lattice.to_fractional(position);
            assert!(f.cmpge(DVec3::ZERO).all() && f.cmplt(DVec3::ONE).all(), "{f}");
            let from = old.to_fractional(position) + change.origin;
            let element = turned.atoms.elements()[i];
            let matches = s.atoms.positions().iter().zip(s.atoms.elements()).any(|(&q, &e)| {
                let d = from - old.to_fractional(q);
                (d - d.round()).length() < 1e-9 && e == element
            });
            assert!(matches, "atom {i}");
        }
        // The shifted origin moves Sr off the corner.
        let sr = lattice.to_fractional(turned.atoms.positions()[0]);
        assert!(sr.z.abs() < 1e-9 && (sr.x - 0.25).abs() < 1e-9 && (sr.y - 0.25).abs() < 1e-9);
    }

    /// Timing on the reference machine; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_million_atom_supercell_is_quick() {
        let s = perovskite();
        let started = std::time::Instant::now();
        let big = changed(&s, &CellChange::supercell([59; 3])).unwrap();
        let elapsed = started.elapsed();
        assert_eq!(big.atoms.len(), 1_026_895);
        println!(
            "59³ supercell: {} atoms in {:.0} ms",
            big.atoms.len(),
            elapsed.as_secs_f64() * 1e3
        );
    }

    #[test]
    fn hexagonal_cells_become_orthohexagonal() {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 2.46,
            b: 2.46,
            c: 6.7,
            alpha: 90.0,
            beta: 90.0,
            gamma: 120.0,
        })
        .unwrap();
        let mut s = Structure::crystal("graphite-like", lattice);
        let c = s.element_site(Element::C);
        for f in [[0.0, 0.0, 0.25], [1.0 / 3.0, 2.0 / 3.0, 0.25]] {
            s.push_atom(lattice.to_cartesian(DVec3::from_array(f)), c);
        }
        let ortho = changed(&s, &CellChange::integral([[1, 0, 0], [1, 2, 0], [0, 0, 1]])).unwrap();
        assert_eq!(ortho.atoms.len(), 4);
        let p = ortho.lattice.unwrap().parameters();
        assert!((p.b - 2.46 * 3f64.sqrt()).abs() < 1e-9 && (p.gamma - 90.0).abs() < 1e-9);
    }

    #[test]
    fn strain_keeps_fractional_coordinates_and_fitting_symmetry() {
        let s = rock_salt();
        let lattice = s.lattice.unwrap();
        // Equal strain keeps the cube and its operations.
        let even = strained(&s, strained_axes(&lattice, [1.0; 3]).unwrap()).unwrap();
        assert_eq!(even.symmetry, s.symmetry);
        assert!((even.lattice.unwrap().parameters().a - 5.6964).abs() < 1e-9);
        for (a, b) in fractional(&even).iter().zip(fractional(&s)) {
            assert!((*a - b).length() < 1e-12);
        }
        // A fourfold axis along z survives straining c, not straining a.
        let mut fourfold = s.clone();
        fourfold.symmetry.as_mut().unwrap().ops.push(SymOp::parse("-y,x,z").unwrap());
        let along_c = strained_axes(&lattice, [0.0, 0.0, 2.0]).unwrap();
        assert_eq!(strained(&fourfold, along_c).unwrap().symmetry, fourfold.symmetry);
        let along_a = strained_axes(&lattice, [2.0, 0.0, 0.0]).unwrap();
        let orthorhombic = strained(&fourfold, along_a).unwrap();
        assert_eq!(orthorhombic.symmetry.as_ref().unwrap().number, Some(1));
        assert_eq!(orthorhombic.atoms.len(), 8);
        let sheared = strained_tensor(&lattice, [0.0, 0.0, 0.0, 0.0, 0.0, 1.0]).unwrap();
        assert!((sheared.parameters().gamma - 90.0).abs() > 1.0);
        assert!(strained(&Structure::molecule("m"), lattice).is_err());
        assert_eq!(strain_description([1.0, 0.0, -0.5]), "Strain a +1%, c −0.5%");
        assert_eq!(strain_description([0.0; 3]), "Strain cell");
    }
}
