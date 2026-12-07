//! Other cells of a crystal: the Niggli-reduced cell, and the standard
//! conventional and primitive cells moyo finds.
//!
//! A Niggli reduction is a change of cell by an integer matrix (applied
//! with [`mergen3d_core::cell`], so the result is P1). A standard cell
//! keeps the space group found: its sites are the orbits of the new cell's
//! atoms, as if a CIF had listed them.

use std::collections::HashMap;

use glam::DVec3;
use mergen3d_core::build;
use mergen3d_core::cell::CellChange;
use mergen3d_core::symop::wrap;
use mergen3d_core::{DeclaredSymmetry, Lattice, Site, Structure};
use moyo::base::Lattice as MoyoLattice;

use crate::detect::{SymmetryError, analyze, search_standard, symmetry_input};

/// Which standard cell to make.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardCell {
    /// The conventional cell of the standard setting (F, I, C… centred).
    Conventional,
    /// The primitive cell of the standard conventional one.
    Primitive,
}

impl StandardCell {
    pub fn name(self) -> &'static str {
        match self {
            Self::Conventional => "conventional",
            Self::Primitive => "primitive",
        }
    }
}

/// The change of cell (an integer matrix, origin kept) to the Niggli-reduced
/// cell of `lattice`. The identity if it is reduced already.
pub fn niggli_change(lattice: &Lattice) -> Result<CellChange, SymmetryError> {
    let rows = lattice.vectors().map(|v| v.to_array());
    let (_, t) = MoyoLattice::from_basis(rows)
        .niggli_reduce()
        .map_err(|e| SymmetryError::Search(e.to_string()))?;
    // moyo's reduced basis is B·T with basis vectors as columns, so the new
    // vector k is Σⱼ T[j][k] times old vector j.
    let matrix = std::array::from_fn(|k| std::array::from_fn(|j| t[(j, k)]));
    Ok(CellChange::integral(matrix))
}

/// `structure` in its standard `kind` cell, with the space group found
/// within `symprec` (Å) and its sites. The cell is the refined one moyo
/// returns (lengths and angles exact for the crystal system, in its
/// standard orientation). Site labels are given anew (`O1`, `O2`…);
/// per-atom columns and anisotropic displacements, which do not carry over
/// to the new cell, are dropped. In the primitive cell of a centred group
/// the operations are kept without a Hermann–Mauguin symbol, which would
/// name the centred setting.
pub fn standardized(
    structure: &Structure,
    symprec: f64,
    kind: StandardCell,
) -> Result<Structure, SymmetryError> {
    let input = symmetry_input(structure)?;
    let found = search_standard(&input, symprec)?;
    // Each type stands for the atoms at its first position (a mixture for
    // a disordered site).
    let types = input.types.iter().map(|&t| t as usize + 1).max().unwrap_or(0);
    let mut first_position: Vec<Option<u32>> = vec![None; types];
    for (position, &t) in input.types.iter().enumerate() {
        first_position[t as usize].get_or_insert(position as u32);
    }
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); types];
    for (atom, &position) in input.atom_to_position.iter().enumerate() {
        let t = input.types[position as usize] as usize;
        if first_position[t] == Some(position) {
            members[t].push(atom);
        }
    }
    let cell = match kind {
        StandardCell::Conventional => &found.std_cell,
        StandardCell::Primitive => &found.prim_std_cell,
    };
    let basis = cell.lattice.basis;
    let column = |k: usize| DVec3::new(basis[(0, k)], basis[(1, k)], basis[(2, k)]);
    let lattice = Lattice::new(column(0), column(1), column(2))
        .map_err(|e| SymmetryError::Search(e.to_string()))?;
    let mut out = Structure::crystal(structure.title.clone(), lattice);
    out.pbc = structure.pbc;
    out.info = structure.info.clone();
    let mut group_of: HashMap<u32, u32> = HashMap::new();
    for (position, &t) in cell.positions.iter().zip(&cell.numbers) {
        let f = DVec3::new(position.x, position.y, position.z).map(wrap);
        for &atom in &members[t as usize] {
            let (element, occupancy, site) = structure.atoms.species(atom);
            let group = *group_of.entry(site).or_insert_with(|| {
                let old = &structure.sites[site as usize];
                out.sites.push(Site { fract: None, u_aniso: None, ..old.clone() });
                out.sites.len() as u32 - 1
            });
            out.atoms.push(lattice.to_cartesian(f), element, occupancy, group);
        }
    }
    let analysis = analyze(&out, symprec)?;
    let named = kind == StandardCell::Conventional || analysis.hm_symbol.starts_with('P');
    let symmetry = DeclaredSymmetry {
        hm_symbol: named.then(|| analysis.hm_symbol.clone()),
        hall_symbol: named.then(|| analysis.hall_symbol.clone()),
        number: Some(analysis.number),
        ops: analysis.operations,
    };
    build::with_space_group(&out, symmetry).map_err(|e| SymmetryError::Search(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::operations_for_number;
    use mergen3d_core::cell::changed;
    use mergen3d_core::{Element, ExpandOptions, LatticeParameters};

    fn cubic(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn rock_salt() -> Structure {
        let ops = operations_for_number(225).unwrap();
        let symmetry = DeclaredSymmetry {
            hm_symbol: Some("F m -3 m".into()),
            number: Some(225),
            ops,
            ..Default::default()
        };
        let sites = vec![
            Site::new("Na1", el("Na")).at(DVec3::ZERO),
            Site::new("Cl1", el("Cl")).at(DVec3::splat(0.5)),
        ];
        Structure::from_asymmetric_unit(
            "NaCl",
            cubic(5.64),
            sites,
            symmetry,
            ExpandOptions::default(),
        )
    }

    #[test]
    fn rock_salt_goes_to_its_primitive_cell_and_back() {
        let s = rock_salt();
        assert_eq!(s.atoms.len(), 8);
        let primitive = standardized(&s, 0.01, StandardCell::Primitive).unwrap();
        assert_eq!(primitive.atoms.len(), 2);
        let p = primitive.lattice.unwrap().parameters();
        assert!((p.a - 5.64 / 2f64.sqrt()).abs() < 1e-6 && (p.alpha - 60.0).abs() < 1e-6);
        let symmetry = primitive.symmetry.as_ref().unwrap();
        assert_eq!((symmetry.number, symmetry.hm_symbol.as_deref()), (Some(225), None));
        assert_eq!(symmetry.ops.len(), 48);
        assert!(build::has_space_group(&primitive));

        let conventional = standardized(&primitive, 0.01, StandardCell::Conventional).unwrap();
        assert_eq!(conventional.atoms.len(), 8);
        let symmetry = conventional.symmetry.as_ref().unwrap();
        assert_eq!(symmetry.hm_symbol.as_deref(), Some("F m -3 m"));
        let labels: Vec<&str> = conventional.sites.iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels.len(), 2, "{labels:?}");
        assert!(conventional.sites.iter().all(|s| s.fract.is_some()));
        assert!((conventional.lattice.unwrap().parameters().a - 5.64).abs() < 1e-6);
    }

    #[test]
    fn a_skewed_supercell_standardizes_to_the_conventional_cell() {
        let s = rock_salt();
        let skewed = CellChange::integral([[2, 1, 0], [0, 1, 0], [0, 0, 1]]);
        let p1 = changed(&s, &skewed).unwrap();
        assert_eq!(p1.atoms.len(), 16);
        let analysis = analyze(&p1, 0.01).unwrap();
        assert_eq!(analysis.number, 225);
        assert!((analysis.cells_per_standard - 2.0).abs() < 1e-9);
        let conventional = standardized(&p1, 0.01, StandardCell::Conventional).unwrap();
        assert_eq!(conventional.atoms.len(), 8);
        assert_eq!(conventional.symmetry.as_ref().unwrap().number, Some(225));
    }

    #[test]
    fn niggli_undoes_a_skewed_basis() {
        let s = rock_salt();
        // a′ = a + b + c, b′ = b + c, c′ = c: the same cube, badly chosen.
        let skewed = changed(&s, &CellChange::integral([[1, 1, 1], [0, 1, 1], [0, 0, 1]])).unwrap();
        let lattice = skewed.lattice.unwrap();
        assert!(lattice.parameters().a > 9.0);
        let change = niggli_change(&lattice).unwrap();
        assert!((change.determinant().abs() - 1.0).abs() < 1e-9);
        let reduced = changed(&skewed, &change).unwrap();
        assert_eq!(reduced.atoms.len(), 8);
        let p = reduced.lattice.unwrap().parameters();
        for length in [p.a, p.b, p.c] {
            assert!((length - 5.64).abs() < 1e-9, "{p:?}");
        }
        // Reducing a reduced cell changes nothing.
        assert!(niggli_change(&reduced.lattice.unwrap()).unwrap().is_identity());
    }

    #[test]
    fn primitive_cells_count_a_quarter_of_the_standard_cell() {
        let primitive = standardized(&rock_salt(), 0.01, StandardCell::Primitive).unwrap();
        let analysis = analyze(&primitive, 0.01).unwrap();
        assert!((analysis.cells_per_standard - 0.25).abs() < 1e-9);
    }
}
