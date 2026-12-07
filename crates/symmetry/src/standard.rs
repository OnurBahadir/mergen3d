//! Other cells of a crystal: the Niggli-reduced cell, and the standard
//! conventional and primitive cells moyo finds.
//!
//! A Niggli reduction is a change of cell by an integer matrix (applied
//! with [`mergen3d_core::cell`], so the result is P1). A standard cell
//! keeps the space group found: its sites are the orbits of the new cell's
//! atoms, as if a CIF had listed them.

use std::collections::HashMap;

use glam::{DMat3, DVec3};
use mergen3d_core::build;
use mergen3d_core::cell::CellChange;
use mergen3d_core::symop::wrap;
use mergen3d_core::{DeclaredSymmetry, Lattice, Site, Structure};
use moyo::base::Lattice as MoyoLattice;

use crate::detect::{SymmetryError, SymmetryInput, analyze, search_standard, symmetry_input};
use crate::translations::Primitive;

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
/// standard orientation). Each new atom is traced back to an atom of
/// `structure` through moyo's transformation, so sites keep their labels
/// (split ones are numbered anew), per-atom columns come along, and
/// anisotropic displacements are turned into the new cell. In the primitive
/// cell of a centred group the operations are kept without a
/// Hermann–Mauguin symbol, which would name the centred setting.
pub fn standardized(
    structure: &Structure,
    symprec: f64,
    kind: StandardCell,
) -> Result<Structure, SymmetryError> {
    // Atoms in P1 keep their order; a site with anisotropic displacements
    // is split so that each atom carries its own (turned) tensor.
    let base = build::reduced(structure);
    let input = symmetry_input(&base)?;
    let (found, primitive) = search_standard(&input, symprec)?;
    let (cell, linear, shift) = match kind {
        StandardCell::Conventional => (&found.std_cell, found.std_linear, found.std_origin_shift),
        StandardCell::Primitive => {
            (&found.prim_std_cell, found.prim_std_linear, found.prim_std_origin_shift)
        }
    };
    let basis = cell.lattice.basis;
    let column = |k: usize| DVec3::new(basis[(0, k)], basis[(1, k)], basis[(2, k)]);
    let lattice = Lattice::new(column(0), column(1), column(2))
        .map_err(|e| SymmetryError::Search(e.to_string()))?;
    let old_lattice = base.lattice.expect("a crystal");
    let mut out = Structure::crystal(structure.title.clone(), lattice);
    out.pbc = structure.pbc;
    out.info = structure.info.clone();
    let positions: Vec<DVec3> =
        cell.positions.iter().map(|p| DVec3::new(p.x, p.y, p.z).map(wrap)).collect();
    let linear = DMat3::from_cols_array(&std::array::from_fn(|i| linear[(i % 3, i / 3)]));
    let shift = DVec3::new(shift.x, shift.y, shift.z);
    let traced =
        trace(&input, &positions, &cell.numbers, linear, shift, primitive.as_ref(), symprec);
    let mut displacements: Vec<Option<[f64; 6]>> = Vec::new();
    match traced {
        Some(from) => {
            let mut at_position: Vec<Vec<usize>> = vec![Vec::new(); input.positions.len()];
            for (atom, &position) in input.atom_to_position.iter().enumerate() {
                at_position[position as usize].push(atom);
            }
            let r = &found.std_rotation_matrix;
            let rotation = DMat3::from_cols_array(&std::array::from_fn(|i| r[(i % 3, i / 3)]));
            let mut group_of: HashMap<u32, u32> = HashMap::new();
            let mut rows = Vec::new();
            for (&f, &position) in positions.iter().zip(&from) {
                for &atom in &at_position[position as usize] {
                    let (element, occupancy, own) = base.atoms.species(atom);
                    let site = structure.atoms.sites()[atom];
                    let group = *group_of.entry(site).or_insert_with(|| {
                        let old = &structure.sites[site as usize];
                        let label = unsplit(old);
                        out.sites.push(Site { label, fract: None, u_aniso: None, ..old.clone() });
                        out.sites.len() as u32 - 1
                    });
                    out.atoms.push(lattice.to_cartesian(f), element, occupancy, group);
                    rows.push(Some(atom));
                    displacements.push(base.sites[own as usize].u_aniso.map(|u| {
                        let cartesian = build::u_cartesian(&old_lattice, u);
                        build::u_in_cell(&lattice, rotation * cartesian * rotation.transpose())
                    }));
                }
            }
            out.columns = build::gather_columns(&base.columns, &rows);
        }
        None => {
            // Not traced (should not happen): each type stands for the
            // atoms at its first position, without columns or tensors.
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
            let mut group_of: HashMap<u32, u32> = HashMap::new();
            for (&f, &t) in positions.iter().zip(&cell.numbers) {
                for &atom in &members[t as usize] {
                    let (element, occupancy, _) = base.atoms.species(atom);
                    let site = structure.atoms.sites()[atom];
                    let group = *group_of.entry(site).or_insert_with(|| {
                        let old = &structure.sites[site as usize];
                        out.sites.push(Site { fract: None, u_aniso: None, ..old.clone() });
                        out.sites.len() as u32 - 1
                    });
                    out.atoms.push(lattice.to_cartesian(f), element, occupancy, group);
                    displacements.push(None);
                }
            }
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
    let (mut made, from) = build::space_group_sites(&out, symmetry)
        .map_err(|e| SymmetryError::Search(e.to_string()))?;
    for (site, atom) in made.sites.iter_mut().zip(from) {
        site.u_aniso = atom.and_then(|a| displacements[a]);
    }
    Ok(made)
}

/// Where a standard cell lies in a crystal, for a preview before it is
/// made: its origin and edges (Cartesian, in the crystal's own frame and
/// orientation, before the refinement squares them up) and the atoms it
/// holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandardOutline {
    pub origin: DVec3,
    pub edges: [DVec3; 3],
    pub atoms: usize,
    /// The space group found.
    pub number: i32,
}

/// The `kind` cell [`standardized`] would make, as an outline.
pub fn standard_outline(
    structure: &Structure,
    symprec: f64,
    kind: StandardCell,
) -> Result<StandardOutline, SymmetryError> {
    let base = build::reduced(structure);
    let input = symmetry_input(&base)?;
    let (found, primitive) = search_standard(&input, symprec)?;
    let (linear, shift) = match kind {
        StandardCell::Conventional => (found.std_linear, found.std_origin_shift),
        StandardCell::Primitive => (found.prim_std_linear, found.prim_std_origin_shift),
    };
    let linear = DMat3::from_cols_array(&std::array::from_fn(|i| linear[(i % 3, i / 3)]));
    let shift = DVec3::new(shift.x, shift.y, shift.z);
    // x_in = B (P x_std + p), B taking the cell moyo searched to the input's.
    let to_input = primitive.map_or(DMat3::IDENTITY, |p| p.basis);
    let [a, b, c] = input.lattice.map(DVec3::from_array);
    let cell = DMat3::from_cols(a, b, c);
    let edges = cell * to_input * linear;
    let ratio = (to_input * linear).determinant().abs();
    Ok(StandardOutline {
        origin: cell * to_input * shift,
        edges: [edges.x_axis, edges.y_axis, edges.z_axis],
        atoms: (base.atoms.len() as f64 * ratio).round() as usize,
        number: found.number,
    })
}

/// A site's label without the `_k` a reduction to P1 gives each atom of a
/// site with anisotropic displacements (`O1_3` → `O1`).
fn unsplit(site: &Site) -> String {
    if site.u_aniso.is_some()
        && let Some((stem, k)) = site.label.rsplit_once('_')
        && !stem.is_empty()
        && !k.is_empty()
        && k.chars().all(|c| c.is_ascii_digit())
    {
        return stem.to_owned();
    }
    site.label.clone()
}

/// For each position of a standard cell, the position of the input it
/// comes from: x = P x_std + p in the cell moyo searched (the primitive
/// cell when one was found first), then in the input's own cell. `None`
/// if some position finds no input position of its type within 3 × symprec.
fn trace(
    input: &SymmetryInput,
    positions: &[DVec3],
    numbers: &[i32],
    linear: DMat3,
    shift: DVec3,
    primitive: Option<&Primitive>,
    symprec: f64,
) -> Option<Vec<u32>> {
    let [a, b, c] = input.lattice.map(DVec3::from_array);
    let lattice = Lattice::new(a, b, c).ok()?;
    let bins = lattice.vectors().map(|v| ((v.length() / 1.0).floor() as i64).clamp(1, 1024));
    let bin = |f: DVec3| -> [i64; 3] {
        let f = f.to_array();
        std::array::from_fn(|k| ((wrap(f[k]) * bins[k] as f64).floor() as i64).rem_euclid(bins[k]))
    };
    let mut grid: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for (k, p) in input.positions.iter().enumerate() {
        grid.entry(bin(DVec3::from_array(*p))).or_default().push(k as u32);
    }
    let tolerance = 3.0 * symprec.max(1e-5);
    positions
        .iter()
        .zip(numbers)
        .map(|(&x, &number)| {
            let mut f = linear * x + shift;
            if let Some(primitive) = primitive {
                f = primitive.basis * f;
            }
            let key = bin(f);
            let mut best: Option<(f64, u32)> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let cell = [
                            (key[0] + dx).rem_euclid(bins[0]),
                            (key[1] + dy).rem_euclid(bins[1]),
                            (key[2] + dz).rem_euclid(bins[2]),
                        ];
                        for &k in grid.get(&cell).into_iter().flatten() {
                            if input.types[k as usize] != number {
                                continue;
                            }
                            let d = lattice.periodic_distance(
                                f,
                                DVec3::from_array(input.positions[k as usize]),
                            );
                            if d < tolerance && best.is_none_or(|(e, _)| d < e) {
                                best = Some((d, k));
                            }
                        }
                    }
                }
            }
            best.map(|(_, k)| k)
        })
        .collect()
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
    fn standard_outlines_lie_where_the_cells_will() {
        let s = rock_salt();
        let primitive = standard_outline(&s, 0.01, StandardCell::Primitive).unwrap();
        assert_eq!((primitive.atoms, primitive.number), (2, 225));
        for edge in primitive.edges {
            assert!((edge.length() - 5.64 / 2f64.sqrt()).abs() < 1e-6, "{edge}");
        }
        // From a skewed supercell back to the cube, in the crystal's frame.
        let skewed = changed(&s, &CellChange::integral([[2, 1, 0], [0, 1, 0], [0, 0, 1]])).unwrap();
        let conventional = standard_outline(&skewed, 0.01, StandardCell::Conventional).unwrap();
        assert_eq!(conventional.atoms, 8);
        let volume = conventional.edges[0].dot(conventional.edges[1].cross(conventional.edges[2]));
        assert!((volume - 5.64f64.powi(3)).abs() < 1e-6, "{volume}");
        for edge in conventional.edges {
            assert!((edge.length() - 5.64).abs() < 1e-6, "{edge}");
            let along = edge.abs().max_element() / edge.length();
            assert!((along - 1.0).abs() < 1e-9, "edges along the axes: {edge}");
        }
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

    /// Rutile from P4₂/mnm with anisotropic displacements on O1.
    fn rutile() -> Structure {
        let ops = operations_for_number(136).unwrap();
        let symmetry = DeclaredSymmetry { number: Some(136), ops, ..Default::default() };
        let mut o = Site::new("O1", el("O")).at(DVec3::new(0.3053, 0.3053, 0.0));
        o.u_aniso = Some([0.010, 0.010, 0.006, 0.004, 0.0, 0.0]);
        let sites = vec![Site::new("Ti1", el("Ti")).at(DVec3::ZERO), o];
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        Structure::from_asymmetric_unit("TiO2", lattice, sites, symmetry, ExpandOptions::default())
    }

    #[test]
    fn standard_cells_keep_labels_columns_and_turned_displacements() {
        use mergen3d_core::build::FREE_AXES;
        use mergen3d_core::{Column, ColumnData};
        // A skewed 2 × 1 × 1 supercell of rutile in P1, turned in space,
        // with Ti fixed and a per-atom tag.
        let bulk = rutile();
        let mut s =
            changed(&bulk, &CellChange::integral([[2, 1, 0], [0, 1, 0], [0, 0, 1]])).unwrap();
        let turn = glam::DMat3::from_rotation_z(0.7) * glam::DMat3::from_rotation_x(0.3);
        let [a, b, c] = s.lattice.unwrap().vectors().map(|v| turn * v);
        let turned = Lattice::new(a, b, c).unwrap();
        for p in s.atoms.positions_mut() {
            *p = turn * *p;
        }
        s.lattice = Some(turned);
        let n = s.atoms.len();
        let free: Vec<bool> = (0..n).flat_map(|i| [s.atoms.elements()[i] != el("Ti"); 3]).collect();
        s.columns = vec![
            Column { name: FREE_AXES.into(), data: ColumnData::Logical { width: 3, values: free } },
            Column {
                name: "tag".into(),
                data: ColumnData::Integer { width: 1, values: (0..n as i64).collect() },
            },
        ];
        let standard = standardized(&s, 0.01, StandardCell::Conventional).unwrap();
        assert_eq!(standard.atoms.len(), 6);
        assert_eq!(standard.symmetry.as_ref().unwrap().number, Some(136));
        let labels: Vec<&str> = standard.sites.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["Ti1", "O1"]);
        // Ti stays fixed, O free; tags point at atoms of the same element.
        for i in 0..standard.atoms.len() {
            let ti = standard.atoms.elements()[i] == el("Ti");
            assert_eq!(build::fixed_axes(&standard, i), [ti; 3]);
            let ColumnData::Integer { values, .. } = &standard.column("tag").unwrap().data else {
                panic!()
            };
            assert_eq!(s.atoms.elements()[values[i] as usize], standard.atoms.elements()[i]);
        }
        // The tensor comes back in the standard cell: U11 = U22, U33 and
        // |U12| as in the CIF.
        let u = standard.sites[1].u_aniso.expect("O1 keeps its tensor");
        assert!((u[0] - 0.010).abs() < 1e-6 && (u[1] - 0.010).abs() < 1e-6, "{u:?}");
        assert!((u[2] - 0.006).abs() < 1e-6 && (u[3].abs() - 0.004).abs() < 1e-6, "{u:?}");
        assert!(u[4].abs() < 1e-6 && u[5].abs() < 1e-6, "{u:?}");
        assert!(standard.sites[0].u_aniso.is_none());
    }

    #[test]
    fn primitive_cells_of_big_supercells_trace_back_too() {
        // 4 × 4 × 4 rock salt (512 atoms): the search goes through the
        // primitive cell first.
        use mergen3d_core::{Column, ColumnData};
        let mut s = changed(&rock_salt(), &CellChange::supercell([4, 4, 4])).unwrap();
        let n = s.atoms.len();
        s.columns = vec![Column {
            name: "charge".into(),
            data: ColumnData::Real {
                width: 1,
                values: (0..n)
                    .map(|i| if s.atoms.elements()[i] == el("Na") { 1.0 } else { -1.0 })
                    .collect(),
            },
        }];
        let primitive = standardized(&s, 0.01, StandardCell::Primitive).unwrap();
        assert_eq!(primitive.atoms.len(), 2);
        let ColumnData::Real { values, .. } = &primitive.column("charge").unwrap().data else {
            panic!()
        };
        for (i, &q) in values.iter().enumerate() {
            let na = primitive.atoms.elements()[i] == el("Na");
            assert_eq!(q, if na { 1.0 } else { -1.0 });
        }
        let labels: Vec<&str> = primitive.sites.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["Na1", "Cl1"]);
    }
}
