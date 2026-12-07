//! Space-group detection with moyo.

use std::collections::HashMap;

use glam::DVec3;
use mergen3d_core::symop::wrap;
use mergen3d_core::{Structure, SymOp};
use moyo::MoyoDataset;
use moyo::base::{AngleTolerance, Cell, Lattice as MoyoLattice};
use moyo::data::Setting;
use nalgebra::{Matrix3, Vector3};

use crate::translations::{Primitive, primitive, search_cost};

/// Default position tolerance in Å. Coordinates in CIF files are often
/// given to 3–4 decimals, so a looser tolerance than spglib's 1e-5 is used.
pub const DEFAULT_SYMPREC: f64 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrystalSystem {
    Triclinic,
    Monoclinic,
    Orthorhombic,
    Tetragonal,
    Trigonal,
    Hexagonal,
    Cubic,
}

impl CrystalSystem {
    pub fn from_number(number: u16) -> Option<Self> {
        Some(match number {
            1..=2 => Self::Triclinic,
            3..=15 => Self::Monoclinic,
            16..=74 => Self::Orthorhombic,
            75..=142 => Self::Tetragonal,
            143..=167 => Self::Trigonal,
            168..=194 => Self::Hexagonal,
            195..=230 => Self::Cubic,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Triclinic => "triclinic",
            Self::Monoclinic => "monoclinic",
            Self::Orthorhombic => "orthorhombic",
            Self::Tetragonal => "tetragonal",
            Self::Trigonal => "trigonal",
            Self::Hexagonal => "hexagonal",
            Self::Cubic => "cubic",
        }
    }
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SymmetryError {
    #[error("symmetry needs a periodic structure")]
    NotPeriodic,
    #[error("the structure has no atoms")]
    NoAtoms,
    #[error("symmetry search failed: {0}")]
    Search(String),
    /// A cell that almost repeats, as a supercell with a few defects does,
    /// which moyo would take seconds to search.
    #[error(
        "{} atoms that almost repeat, as in a supercell with a few defects: symmetry was not searched (it would take seconds)",
        group_thousands(*.0)
    )]
    TooSlow(usize),
}

/// `12345` → `12,345`.
fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What moyo is given: one entry per distinct position. Atoms sharing a
/// position (mixed sites) become one entry whose type stands for the whole
/// mixture, so disorder does not look like overlapping atoms.
#[derive(Clone, Debug, PartialEq)]
pub struct SymmetryInput {
    /// Rows are a, b, c in Å.
    pub lattice: [[f64; 3]; 3],
    /// Fractional, wrapped into [0, 1).
    pub positions: Vec<[f64; 3]>,
    pub types: Vec<i32>,
    /// For each atom of the structure, its entry in `positions`.
    pub atom_to_position: Vec<u32>,
}

/// Collapses a structure into a [`SymmetryInput`].
pub fn symmetry_input(structure: &Structure) -> Result<SymmetryInput, SymmetryError> {
    let lattice = structure.lattice.filter(|_| structure.is_periodic());
    let lattice = lattice.ok_or(SymmetryError::NotPeriodic)?;
    if structure.atoms.is_empty() {
        return Err(SymmetryError::NoAtoms);
    }
    // Grid key at 1e-6 in fractional units; images of one site land on
    // identical keys because they come from identical arithmetic.
    let key =
        |f: DVec3| f.to_array().map(|x| ((wrap(x) * 1e6).round() as i64).rem_euclid(1_000_000));
    let mut index_of: HashMap<[i64; 3], u32> = HashMap::new();
    let mut members: Vec<Vec<(u8, u32)>> = Vec::new();
    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut atom_to_position = Vec::with_capacity(structure.atoms.len());
    let atoms = &structure.atoms;
    for (i, &p) in atoms.positions().iter().enumerate() {
        let f = lattice.to_fractional(p);
        let next = positions.len() as u32;
        let index = *index_of.entry(key(f)).or_insert_with(|| {
            positions.push(f.to_array().map(wrap));
            members.push(Vec::new());
            next
        });
        let occupancy = (f64::from(atoms.occupancies()[i]) * 1000.0).round() as u32;
        members[index as usize].push((atoms.elements()[i].z(), occupancy));
        atom_to_position.push(index);
    }
    let mut type_of: HashMap<Vec<(u8, u32)>, i32> = HashMap::new();
    let types = members
        .into_iter()
        .map(|mut mixture| {
            mixture.sort_unstable();
            let next = type_of.len() as i32;
            *type_of.entry(mixture).or_insert(next)
        })
        .collect();
    let rows = lattice.vectors().map(|v| v.to_array());
    Ok(SymmetryInput { lattice: rows, positions, types, atom_to_position })
}

/// Detected symmetry of a structure.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// ITA number, 1–230.
    pub number: u16,
    /// moyo/spglib Hall setting number, 1–530.
    pub hall_number: u16,
    /// Short Hermann–Mauguin symbol, e.g. `P m -3 m`.
    pub hm_symbol: String,
    pub hm_full: String,
    pub hall_symbol: String,
    /// Operations in the structure's own cell.
    pub operations: Vec<SymOp>,
    /// Wyckoff letter of each atom.
    pub wyckoff: Vec<char>,
    /// Site symmetry symbol of each atom (oriented as in the standard cell).
    pub site_symmetry: Vec<String>,
    /// For each atom, the first atom of its symmetry orbit.
    pub orbits: Vec<u32>,
    /// Tolerance moyo ended up using (Å).
    pub symprec: f64,
    /// How many standard conventional cells the structure's cell holds (27
    /// for a 3 × 3 × 3 supercell, ¼ for the primitive cell of an F lattice).
    /// Wyckoff multiplicities count atoms per standard cell, so orbit sizes
    /// are divided by it.
    pub cells_per_standard: f64,
}

impl Analysis {
    /// The Wyckoff multiplicity of an orbit of `atoms` atoms in the
    /// structure's cell: atoms per standard conventional cell.
    pub fn multiplicity(&self, atoms: usize) -> usize {
        ((atoms as f64 / self.cells_per_standard).round() as usize).max(1)
    }

    pub fn crystal_system(&self) -> CrystalSystem {
        CrystalSystem::from_number(self.number).expect("moyo returns 1..=230")
    }

    /// `P m -3 m` → `Pm-3m`.
    pub fn hm_compact(&self) -> String {
        self.hm_symbol.split_whitespace().collect()
    }

    /// Crystal class (point group) in Hermann–Mauguin notation: `m-3m`.
    pub fn point_group(&self) -> &'static str {
        point_group(self.number)
    }

    /// Bravais lattice: crystal family and centering, `cF`, `mC`, `hR`.
    pub fn bravais_lattice(&self) -> String {
        let family = match self.crystal_system() {
            CrystalSystem::Triclinic => 'a',
            CrystalSystem::Monoclinic => 'm',
            CrystalSystem::Orthorhombic => 'o',
            CrystalSystem::Tetragonal => 't',
            CrystalSystem::Trigonal | CrystalSystem::Hexagonal => 'h',
            CrystalSystem::Cubic => 'c',
        };
        let centering = match self.hm_symbol.chars().next().unwrap_or('P') {
            'A' | 'B' | 'C' => 'C',
            other => other,
        };
        format!("{family}{centering}")
    }
}

/// Crystal class of space group `number` (1–230), by the ranges of
/// International Tables; `?` outside them.
pub fn point_group(number: u16) -> &'static str {
    const CLASSES: [(u16, &str); 32] = [
        (1, "1"),
        (2, "-1"),
        (5, "2"),
        (9, "m"),
        (15, "2/m"),
        (24, "222"),
        (46, "mm2"),
        (74, "mmm"),
        (80, "4"),
        (82, "-4"),
        (88, "4/m"),
        (98, "422"),
        (110, "4mm"),
        (122, "-42m"),
        (142, "4/mmm"),
        (146, "3"),
        (148, "-3"),
        (155, "32"),
        (161, "3m"),
        (167, "-3m"),
        (173, "6"),
        (174, "-6"),
        (176, "6/m"),
        (182, "622"),
        (186, "6mm"),
        (190, "-6m2"),
        (194, "6/mmm"),
        (199, "23"),
        (206, "m-3"),
        (214, "432"),
        (220, "-43m"),
        (230, "m-3m"),
    ];
    if number == 0 {
        return "?";
    }
    CLASSES.iter().find(|&&(last, _)| number <= last).map_or("?", |&(_, class)| class)
}

/// From this many positions on, the pure translations of the cell are
/// found first and moyo is given the primitive cell
/// ([`crate::translations`]); smaller cells cost moyo nothing.
const REDUCE_FROM: usize = 64;

/// The most atom matches moyo's search of a cell as given may take (about
/// 0.4 s); a supercell with a few defects can take far more.
const SEARCH_BUDGET: f64 = 1.0e6;

/// Finds the space group, operations and Wyckoff positions of a crystal.
pub fn analyze(structure: &Structure, symprec: f64) -> Result<Analysis, SymmetryError> {
    let input = symmetry_input(structure)?;
    analyze_input(&input, symprec, input.positions.len() >= REDUCE_FROM)
}

/// [`analyze`] on a collapsed structure, its primitive cell found first
/// if `reduce`.
fn analyze_input(
    input: &SymmetryInput,
    symprec: f64,
    reduce: bool,
) -> Result<Analysis, SymmetryError> {
    let (dataset, primitive) = search(input, symprec, reduce)?;
    let moyo_operations: Vec<SymOp> = dataset
        .operations
        .iter()
        .map(|op| {
            let mut rotation = [[0; 3]; 3];
            for (i, row) in rotation.iter_mut().enumerate() {
                for (j, value) in row.iter_mut().enumerate() {
                    *value = op.rotation[(i, j)];
                }
            }
            let t = op.translation;
            SymOp { rotation, translation: DVec3::new(t.x, t.y, t.z) }.normalized()
        })
        .collect();
    let operations = match &primitive {
        Some(primitive) => primitive.lift(&moyo_operations),
        None => moyo_operations,
    };

    // Per-position results back to every atom; moyo's entry for a
    // position is that of its class in the primitive cell if it got one.
    let entry = |position: u32| match &primitive {
        Some(primitive) => primitive.class[position as usize] as usize,
        None => position as usize,
    };
    let mut first_atom_at: Vec<Option<u32>> = vec![None; input.positions.len()];
    for (atom, &position) in input.atom_to_position.iter().enumerate() {
        first_atom_at[position as usize].get_or_insert(atom as u32);
    }
    // An orbit is represented by its first position, as moyo does.
    let mut first_in_orbit: HashMap<usize, u32> = HashMap::new();
    let representative: Vec<u32> = (0..input.positions.len() as u32)
        .map(|p| *first_in_orbit.entry(dataset.orbits[entry(p)]).or_insert(p))
        .collect();
    let positions = &input.atom_to_position;
    let wyckoff = positions.iter().map(|&p| dataset.wyckoffs[entry(p)]).collect();
    let site_symmetry =
        positions.iter().map(|&p| dataset.site_symmetry_symbols[entry(p)].clone()).collect();
    let orbits = positions
        .iter()
        .map(|&p| {
            first_atom_at[representative[p as usize] as usize].expect("every position has an atom")
        })
        .collect();

    let symbols = dataset.hall_symbol();
    Ok(Analysis {
        number: dataset.number as u16,
        hall_number: dataset.hall_number as u16,
        hm_symbol: symbols.hm_short.to_owned(),
        hm_full: symbols.hm_full.to_owned(),
        hall_symbol: symbols.hall_symbol.to_owned(),
        operations,
        wyckoff,
        site_symmetry,
        orbits,
        symprec: dataset.symprec,
        cells_per_standard: cell_volume(input) / dataset.std_cell.lattice.volume(),
    })
}

/// moyo's search of a collapsed structure: of its primitive cell, found
/// first if `reduce` and the cell holds more than one, else of the cell as
/// given. The standard cells of both are the same.
pub(crate) fn search(
    input: &SymmetryInput,
    symprec: f64,
    reduce: bool,
) -> Result<(MoyoDataset, Option<Primitive>), SymmetryError> {
    // A tighter tolerance than moyo's: a translation taken here must be one
    // moyo would take; any it would add, it finds in the primitive cell.
    if let Some(primitive) = reduce.then(|| primitive(input, symprec / 2.0)).flatten()
        && let Ok(found) = dataset(&primitive.input, symprec)
    {
        return Ok((found, Some(primitive)));
    }
    if reduce && search_cost(input, symprec / 2.0) > SEARCH_BUDGET {
        return Err(SymmetryError::TooSlow(input.atom_to_position.len()));
    }
    Ok((dataset(input, symprec)?, None))
}

/// [`search`] with the primitive cell found first for large cells, as
/// [`analyze`] does; the primitive cell, if one was, is the cell the
/// dataset describes.
pub(crate) fn search_standard(
    input: &SymmetryInput,
    symprec: f64,
) -> Result<(MoyoDataset, Option<Primitive>), SymmetryError> {
    search(input, symprec, input.positions.len() >= REDUCE_FROM)
}

/// moyo's symmetry search on a collapsed structure.
fn dataset(input: &SymmetryInput, symprec: f64) -> Result<MoyoDataset, SymmetryError> {
    let [a, b, c] = input.lattice;
    let basis = Matrix3::new(a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]);
    let positions = input.positions.iter().map(|p| Vector3::new(p[0], p[1], p[2])).collect();
    let cell = Cell::new(MoyoLattice::new(basis), positions, input.types.clone());
    MoyoDataset::new(&cell, symprec, AngleTolerance::Default, Setting::Standard, false)
        .map_err(|e| SymmetryError::Search(e.to_string()))
}

/// Volume of the input's cell in Å³.
fn cell_volume(input: &SymmetryInput) -> f64 {
    let [a, b, c] = input.lattice.map(DVec3::from_array);
    a.dot(b.cross(c)).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::operations_for_number;
    use mergen3d_core::cell::{CellChange, changed};
    use mergen3d_core::doping::substitute;
    use mergen3d_core::{
        DeclaredSymmetry, Element, ExpandOptions, Lattice, LatticeParameters, Site,
    };

    fn expand(number: u16, lattice: Lattice, sites: Vec<Site>) -> Structure {
        let ops = operations_for_number(number).unwrap();
        let symmetry = DeclaredSymmetry { number: Some(number), ops, ..Default::default() };
        Structure::from_asymmetric_unit("t", lattice, sites, symmetry, ExpandOptions::default())
    }

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    #[test]
    fn crystal_classes_follow_the_numbers() {
        assert_eq!(point_group(1), "1");
        assert_eq!(point_group(14), "2/m");
        assert_eq!(point_group(136), "4/mmm");
        assert_eq!(point_group(167), "-3m");
        assert_eq!(point_group(221), "m-3m");
        assert_eq!(point_group(231), "?");
    }

    #[test]
    fn perovskite_is_pm3m() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(3.905)).unwrap();
        let s = expand(
            221,
            lattice,
            vec![
                Site::new("Sr1", el("Sr")).at(DVec3::ZERO),
                Site::new("Ti1", el("Ti")).at(DVec3::splat(0.5)),
                Site::new("O1", el("O")).at(DVec3::new(0.0, 0.5, 0.5)),
            ],
        );
        assert_eq!(s.atoms.len(), 5);
        let a = analyze(&s, DEFAULT_SYMPREC).unwrap();
        assert_eq!(a.number, 221);
        assert_eq!(a.hm_compact(), "Pm-3m");
        assert_eq!(a.crystal_system(), CrystalSystem::Cubic);
        assert_eq!(a.operations.len(), 48);
        assert_eq!((a.point_group(), a.bravais_lattice().as_str()), ("m-3m", "cP"));
        assert_eq!(a.wyckoff, vec!['a', 'b', 'c', 'c', 'c']);
        assert_eq!(a.orbits, vec![0, 1, 2, 2, 2]);
    }

    #[test]
    fn rutile_is_p42mnm() {
        let p = LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        };
        let lattice = Lattice::from_parameters(p).unwrap();
        let s = expand(
            136,
            lattice,
            vec![
                Site::new("Ti1", el("Ti")).at(DVec3::ZERO),
                Site::new("O1", el("O")).at(DVec3::new(0.3053, 0.3053, 0.0)),
            ],
        );
        assert_eq!(s.atoms.len(), 6);
        let a = analyze(&s, DEFAULT_SYMPREC).unwrap();
        assert_eq!(a.number, 136);
        assert_eq!(a.wyckoff[0], 'a');
        assert_eq!(a.wyckoff[2], 'f');
    }

    #[test]
    fn mixed_site_counts_as_one_position() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.2)).unwrap();
        let s = expand(
            225,
            lattice,
            vec![
                Site::new("Mg1", el("Mg")).at(DVec3::ZERO).with_occupancy(0.5),
                Site::new("Ni1", el("Ni")).at(DVec3::ZERO).with_occupancy(0.5),
                Site::new("O1", el("O")).at(DVec3::splat(0.5)),
            ],
        );
        assert_eq!(s.atoms.len(), 12, "4 Mg + 4 Ni sharing positions + 4 O");
        let input = symmetry_input(&s).unwrap();
        assert_eq!(input.positions.len(), 8);
        let a = analyze(&s, DEFAULT_SYMPREC).unwrap();
        assert_eq!(a.number, 225, "rock salt with a mixed cation site");
    }

    fn rutile() -> Structure {
        let p = LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        };
        expand(
            136,
            Lattice::from_parameters(p).unwrap(),
            vec![
                Site::new("Ti1", el("Ti")).at(DVec3::ZERO),
                Site::new("O1", el("O")).at(DVec3::new(0.3053, 0.3053, 0.0)),
            ],
        )
    }

    fn rock_salt(cations: Vec<Site>) -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.64)).unwrap();
        let mut sites = cations;
        sites.push(Site::new("Cl1", el("Cl")).at(DVec3::splat(0.5)));
        expand(225, lattice, sites)
    }

    fn perovskite() -> Structure {
        expand(
            221,
            Lattice::from_parameters(LatticeParameters::cubic(3.905)).unwrap(),
            vec![
                Site::new("Sr1", el("Sr")).at(DVec3::ZERO),
                Site::new("Ti1", el("Ti")).at(DVec3::splat(0.5)),
                Site::new("O1", el("O")).at(DVec3::new(0.0, 0.5, 0.5)),
            ],
        )
    }

    fn wurtzite() -> Structure {
        let p =
            LatticeParameters { a: 3.25, b: 3.25, c: 5.21, alpha: 90.0, beta: 90.0, gamma: 120.0 };
        expand(
            186,
            Lattice::from_parameters(p).unwrap(),
            vec![
                Site::new("Zn1", el("Zn")).at(DVec3::new(1.0 / 3.0, 2.0 / 3.0, 0.0)),
                Site::new("O1", el("O")).at(DVec3::new(1.0 / 3.0, 2.0 / 3.0, 0.382)),
            ],
        )
    }

    fn supercell(s: &Structure, matrix: [[i32; 3]; 3]) -> Structure {
        changed(s, &CellChange::integral(matrix)).unwrap()
    }

    fn substituted(s: &Structure, atoms: &[u32], element: &str) -> Structure {
        let mut out = s.clone();
        substitute(s, atoms, el(element)).unwrap().apply(&mut out);
        out
    }

    /// The analysis through the primitive cell, which must have been found
    /// if `reduces`, equals moyo's of the cell as given.
    fn same_both_ways(s: &Structure, reduces: bool) -> Analysis {
        let input = symmetry_input(s).unwrap();
        let found = crate::translations::primitive(&input, DEFAULT_SYMPREC / 2.0);
        assert_eq!(found.is_some(), reduces, "{} atoms", s.atoms.len());
        let direct = analyze_input(&input, DEFAULT_SYMPREC, false).unwrap();
        let reduced = analyze_input(&input, DEFAULT_SYMPREC, true).unwrap();
        assert_eq!((reduced.number, reduced.hall_number), (direct.number, direct.hall_number));
        assert_eq!(
            (&reduced.hm_symbol, &reduced.hall_symbol),
            (&direct.hm_symbol, &direct.hall_symbol)
        );
        assert_eq!(reduced.wyckoff, direct.wyckoff);
        assert_eq!(reduced.site_symmetry, direct.site_symmetry);
        assert_eq!(reduced.orbits, direct.orbits);
        assert!((reduced.cells_per_standard - direct.cells_per_standard).abs() < 1e-9);
        let key = |op: &SymOp| {
            (op.rotation, op.translation.to_array().map(|x| (wrap(x + 1e-7) * 1e5).round() as i64))
        };
        let mut a: Vec<_> = reduced.operations.iter().map(key).collect();
        let mut b: Vec<_> = direct.operations.iter().map(key).collect();
        a.sort_unstable();
        b.sort_unstable();
        assert_eq!(a, b, "operations");
        reduced
    }

    #[test]
    fn supercells_analyze_alike_through_their_primitive_cell() {
        let r = same_both_ways(&supercell(&rutile(), [[2, 0, 0], [0, 2, 0], [0, 0, 3]]), true);
        assert_eq!((r.number, r.operations.len()), (136, 16 * 12));
        // Face centring alone, then with a supercell.
        let salt = rock_salt(vec![Site::new("Na1", el("Na")).at(DVec3::ZERO)]);
        assert_eq!(same_both_ways(&salt, true).operations.len(), 48 * 4);
        same_both_ways(&supercell(&salt, [[2, 0, 0], [0, 2, 0], [0, 0, 2]]), true);
        // A skewed cell of the same crystal.
        same_both_ways(&supercell(&salt, [[2, 1, 0], [0, 1, 0], [0, 0, 1]]), true);
        // Operations that do not keep a 2 × 1 × 1 cell are left out.
        let long =
            same_both_ways(&supercell(&perovskite(), [[2, 0, 0], [0, 1, 0], [0, 0, 1]]), true);
        assert_eq!(long.number, 221);
        assert!(long.operations.len() < 48 * 2);
        // Hexagonal: an orthohexagonal cell and a 2 × 2 × 1 one.
        same_both_ways(&supercell(&wurtzite(), [[1, 0, 0], [1, 2, 0], [0, 0, 1]]), true);
        same_both_ways(&supercell(&wurtzite(), [[2, 0, 0], [0, 2, 0], [0, 0, 1]]), true);
        // A mixed cation site.
        let mixed = rock_salt(vec![
            Site::new("Mg1", el("Mg")).at(DVec3::ZERO).with_occupancy(0.5),
            Site::new("Ni1", el("Ni")).at(DVec3::ZERO).with_occupancy(0.5),
        ]);
        same_both_ways(&supercell(&mixed, [[2, 0, 0], [0, 1, 0], [0, 0, 1]]), true);
    }

    #[test]
    fn primitive_and_doped_cells_are_left_to_moyo() {
        same_both_ways(&rutile(), false);
        // One substitution leaves no translation at all.
        let big = supercell(&rutile(), [[2, 0, 0], [0, 2, 0], [0, 0, 2]]);
        let doped = same_both_ways(&substituted(&big, &[0], "Nb"), false);
        assert!(doped.number < 136);
    }

    #[test]
    fn a_dopant_and_its_translate_keep_that_translation() {
        // 2 × 1 × 1 rutile with the Ti at 0 0 0 and at ½ 0 0 replaced.
        let s = supercell(&rutile(), [[2, 0, 0], [0, 1, 0], [0, 0, 1]]);
        let lattice = s.lattice.unwrap();
        let at = |f: DVec3| {
            (0..s.atoms.len() as u32)
                .find(|&i| {
                    let d = lattice.to_fractional(s.atoms.positions()[i as usize]) - f;
                    (d - d.round()).length() < 1e-6
                })
                .unwrap()
        };
        let doped = substituted(&s, &[at(DVec3::ZERO), at(DVec3::new(0.5, 0.0, 0.0))], "Nb");
        let input = symmetry_input(&doped).unwrap();
        let primitive = crate::translations::primitive(&input, DEFAULT_SYMPREC / 2.0).unwrap();
        assert_eq!(primitive.translations.len(), 2);
        assert_eq!(primitive.input.positions.len(), 6);
        same_both_ways(&doped, true);
    }

    #[test]
    fn a_large_supercell_with_one_vacancy_is_not_searched() {
        let big = supercell(&rutile(), [[16, 0, 0], [0, 16, 0], [0, 0, 4]]);
        let oxygen = big.atoms.len() as u32 - 1;
        let mut s = big.clone();
        mergen3d_core::doping::vacancies(&big, &[oxygen]).unwrap().apply(&mut s);
        assert_eq!(analyze(&s, DEFAULT_SYMPREC), Err(SymmetryError::TooSlow(6143)));
        assert!(
            SymmetryError::TooSlow(6143).to_string().starts_with("6,143 atoms that almost repeat")
        );
        // Many substitutions spread over it fail moyo's candidates at once.
        let every_fifth: Vec<u32> = (0..2048).step_by(5).collect();
        let doped = substituted(&big, &every_fifth, "Nb");
        assert!(analyze(&doped, DEFAULT_SYMPREC).is_ok());
    }

    #[test]
    #[ignore = "timing; run with --release --ignored --nocapture"]
    fn a_large_supercell_is_analyzed_quickly() {
        let s = supercell(&rutile(), [[32, 0, 0], [0, 32, 0], [0, 0, 3]]);
        let start = std::time::Instant::now();
        let a = analyze(&s, DEFAULT_SYMPREC).unwrap();
        eprintln!("{} atoms: {:?}", s.atoms.len(), start.elapsed());
        assert_eq!((a.number, a.operations.len()), (136, 16 * 3072));
    }

    #[test]
    fn molecules_have_no_space_group() {
        let mut s = Structure::molecule("H2");
        let h = s.element_site(Element::H);
        s.push_atom(DVec3::ZERO, h);
        assert_eq!(analyze(&s, DEFAULT_SYMPREC), Err(SymmetryError::NotPeriodic));
    }
}
