//! CIF data blocks → structures.

use std::f64::consts::PI;

use glam::{DMat3, DVec3};
use mergen3d_core::{
    Column, ColumnData, DeclaredSymmetry, Element, ExpandOptions, Lattice, LatticeParameters, Site,
    Structure, SymOp,
};
use mergen3d_symmetry::tables;

use super::syntax::{Block, Loop, Value};
use crate::{ReadError, columns};

/// `_space_group_symop.operation_xyz` (CIF 2) normalizes to the first.
const SYMOP_TAGS: [&str; 2] = ["_space_group_symop_operation_xyz", "_symmetry_equiv_pos_as_xyz"];
const HALL_TAGS: [&str; 2] = ["_space_group_name_hall", "_symmetry_space_group_name_hall"];
const HM_TAGS: [&str; 4] = [
    "_space_group_name_h-m_alt",
    "_symmetry_space_group_name_h-m",
    "_space_group_name_h-m_full",
    "_space_group_name_h-m_ref",
];
const NUMBER_TAGS: [&str; 2] = ["_space_group_it_number", "_symmetry_int_tables_number"];
const TITLE_TAGS: [&str; 4] = [
    "_chemical_name_mineral",
    "_chemical_name_systematic",
    "_chemical_name_common",
    "_chemical_formula_sum",
];
/// Magnetic CIF operations, `x,y,z,+1`: the fourth component is time
/// reversal. The listed operations combine with every centering
/// (anti)translation.
const MAGNETIC_OP_TAG: &str = "_space_group_symop_magn_operation_xyz";
const MAGNETIC_CENTERING_TAG: &str = "_space_group_symop_magn_centering_xyz";
/// How far (Å) an atom may lie from the image of its site under the
/// operation that made it: positions were snapped when expanded.
const ORBIT_TOLERANCE: f64 = 0.05;
/// Single-valued items that are interpreted, so not copied into `info`.
const CONSUMED: [&str; 6] = [
    "_cell_length_a",
    "_cell_length_b",
    "_cell_length_c",
    "_cell_angle_alpha",
    "_cell_angle_beta",
    "_cell_angle_gamma",
];

/// Builds a structure from every block that has atom sites.
pub fn structures(
    blocks: &[Block],
    warnings: &mut Vec<String>,
) -> Result<Vec<Structure>, ReadError> {
    let mut out = Vec::new();
    for block in blocks {
        if block.loop_with("_atom_site_label").is_none()
            && block.loop_with("_atom_site_type_symbol").is_none()
        {
            continue;
        }
        let mut local = Vec::new();
        let structure = structure(block, &mut local)?;
        let prefix =
            if blocks.len() > 1 { format!("data_{}: ", block.name) } else { String::new() };
        warnings.extend(local.into_iter().map(|w| format!("{prefix}{w}")));
        out.push(structure);
    }
    if out.is_empty() {
        return Err(ReadError::Parse {
            line: None,
            message: "no data block with atom sites".into(),
        });
    }
    Ok(out)
}

fn structure(block: &Block, warnings: &mut Vec<String>) -> Result<Structure, ReadError> {
    let parameters = cell(block)?;
    let lattice = Lattice::from_parameters(parameters).map_err(|e| ReadError::Parse {
        line: None,
        message: format!("data_{}: {e}", block.name),
    })?;
    let magnetic = magnetic_ops(block, warnings);
    let symmetry = symmetry(block, &parameters, &magnetic, warnings);
    let sites = sites(block, &lattice, warnings)?;
    let title = block
        .first_item(&TITLE_TAGS)
        .map(|v| v.text.trim().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| block.name.clone());
    let mut structure =
        Structure::from_asymmetric_unit(title, lattice, sites, symmetry, ExpandOptions::default());
    if let Some(column) = moments(block, &structure, &magnetic, warnings) {
        structure.columns.push(column);
    }
    structure.info.push(("_data_block".into(), block.name.clone()));
    for (tag, value) in &block.items {
        let interpreted = CONSUMED.contains(&tag.as_str())
            || SYMOP_TAGS.contains(&tag.as_str())
            || HALL_TAGS.contains(&tag.as_str())
            || HM_TAGS.contains(&tag.as_str())
            || NUMBER_TAGS.contains(&tag.as_str());
        if !interpreted && !value.missing() {
            structure.info.push((tag.clone(), value.text.clone()));
        }
    }
    Ok(structure)
}

fn cell(block: &Block) -> Result<LatticeParameters, ReadError> {
    let number = |tag: &str| block.item(tag).and_then(Value::as_f64);
    let length = |tag: &str| {
        number(tag).ok_or_else(|| ReadError::Parse {
            line: None,
            message: format!("data_{}: missing {tag}", block.name),
        })
    };
    // Missing angles default to 90°, as several programs write them only
    // when they differ.
    let angle = |tag: &str| number(tag).unwrap_or(90.0);
    Ok(LatticeParameters {
        a: length("_cell_length_a")?,
        b: length("_cell_length_b")?,
        c: length("_cell_length_c")?,
        alpha: angle("_cell_angle_alpha"),
        beta: angle("_cell_angle_beta"),
        gamma: angle("_cell_angle_gamma"),
    })
}

/// Operations from the magnetic list, else the explicit list, else the
/// Hall symbol, else the H-M symbol, else the group number, else P1.
fn symmetry(
    block: &Block,
    parameters: &LatticeParameters,
    magnetic: &[(SymOp, f64)],
    warnings: &mut Vec<String>,
) -> DeclaredSymmetry {
    let text = |tags: &[&str]| block.first_item(tags).map(|v| v.text.trim().to_owned());
    let mut declared = DeclaredSymmetry {
        hm_symbol: text(&HM_TAGS),
        hall_symbol: text(&HALL_TAGS),
        number: block.first_item(&NUMBER_TAGS).and_then(Value::as_f64).map(|n| n as u16),
        ops: Vec::new(),
    };

    let listed: Vec<&Value> = SYMOP_TAGS
        .iter()
        .map(|t| block.column_values(t))
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    let mut bad = 0;
    for &(op, _) in magnetic {
        if !declared.ops.iter().any(|o| o.equivalent(&op)) {
            declared.ops.push(op);
        }
    }
    for value in listed.into_iter().filter(|_| magnetic.is_empty()) {
        match SymOp::parse(&value.text) {
            Ok(op) => {
                if !declared.ops.iter().any(|o| o.equivalent(&op)) {
                    declared.ops.push(op);
                }
            }
            Err(_) => bad += 1,
        }
    }
    if bad > 0 {
        warnings.push(format!("{bad} symmetry operations could not be read and were skipped"));
    }
    if !declared.ops.is_empty() {
        if !declared.ops.iter().any(SymOp::is_identity) {
            declared.ops.insert(0, SymOp::IDENTITY);
            warnings.push("the operation list lacks x,y,z; added it".into());
        }
        return declared;
    }

    let from_symbols = declared
        .hall_symbol
        .as_deref()
        .and_then(tables::operations_for_hall)
        .map(|ops| (ops, "Hall symbol"))
        .or_else(|| {
            let hm = declared.hm_symbol.as_deref()?;
            Some((tables::operations_for_hm(hm, Some(parameters))?, "Hermann–Mauguin symbol"))
        })
        .or_else(|| Some((tables::operations_for_number(declared.number?)?, "space-group number")));
    match from_symbols {
        Some((ops, source)) => {
            warnings.push(format!(
                "no operation list; generated {} operations from the {source}",
                ops.len()
            ));
            declared.ops = ops;
        }
        None => {
            warnings.push("no symmetry given; treating the structure as P1".into());
            declared.ops = vec![SymOp::IDENTITY];
        }
    }
    declared
}

/// The magnetic operations with their time reversal (+1 or −1): every
/// listed operation after every centering; empty unless the block is a
/// magnetic CIF.
fn magnetic_ops(block: &Block, warnings: &mut Vec<String>) -> Vec<(SymOp, f64)> {
    let mut bad = 0;
    let mut read = |tag: &str| -> Vec<(SymOp, f64)> {
        let parsed = block
            .column_values(tag)
            .iter()
            .map(|v| SymOp::parse(&v.text).ok().zip(time_reversal(&v.text)))
            .collect::<Vec<_>>();
        bad += parsed.iter().filter(|p| p.is_none()).count();
        parsed.into_iter().flatten().collect()
    };
    let ops = read(MAGNETIC_OP_TAG);
    let mut centerings = read(MAGNETIC_CENTERING_TAG);
    if bad > 0 {
        warnings
            .push(format!("{bad} magnetic symmetry operations could not be read and were skipped"));
    }
    if ops.is_empty() {
        return Vec::new();
    }
    if centerings.is_empty() {
        centerings.push((SymOp::IDENTITY, 1.0));
    }
    let mut combined: Vec<(SymOp, f64)> = Vec::with_capacity(ops.len() * centerings.len());
    for (centering, flip) in &centerings {
        for (op, reversal) in &ops {
            let op = centering.compose(op);
            let reversal = flip * reversal;
            if !combined.iter().any(|(o, r)| o.equivalent(&op) && *r == reversal) {
                combined.push((op, reversal));
            }
        }
    }
    combined
}

/// The fourth component of a magnetic operation: 1, or −1 if it reverses
/// time.
fn time_reversal(text: &str) -> Option<f64> {
    let cleaned = text.trim().trim_matches(|c| c == '\'' || c == '"');
    match cleaned.rsplit(',').next()?.trim() {
        "+1" | "1" => Some(1.0),
        "-1" => Some(-1.0),
        _ => None,
    }
}

/// Magnetic moments from the `_atom_site_moment_` loop, given in Bohr
/// magnetons along unit vectors parallel to a, b and c, as a per-atom
/// Cartesian column. Each atom's moment is its site's turned by the
/// operation that made the atom: m' = θ det(R) R m, a time-odd axial
/// vector, with R in Cartesian form.
fn moments(
    block: &Block,
    structure: &Structure,
    magnetic: &[(SymOp, f64)],
    warnings: &mut Vec<String>,
) -> Option<Column> {
    let table = block.loop_with("_atom_site_moment_label")?;
    let label_col = table.column("_atom_site_moment_label")?;
    let axis_cols: Option<Vec<usize>> = ["x", "y", "z"]
        .iter()
        .map(|axis| table.column(&format!("_atom_site_moment_crystalaxis_{axis}")))
        .collect();
    let Some(axis_cols) = axis_cols else {
        warnings.push("magnetic moments without crystal-axis components were skipped".into());
        return None;
    };
    let lattice = structure.lattice?;
    let cell = lattice.matrix();
    let unit_axes =
        DMat3::from_cols(cell.x_axis.normalize(), cell.y_axis.normalize(), cell.z_axis.normalize());
    let mut site_moments: Vec<Option<DVec3>> = vec![None; structure.sites.len()];
    let mut unmatched = 0;
    for row in 0..table.rows() {
        let label = table.get(row, label_col).as_str();
        let site = label.and_then(|l| structure.sites.iter().position(|s| s.label == l));
        let components: Option<Vec<f64>> =
            axis_cols.iter().map(|&c| table.get(row, c).as_f64()).collect();
        match (site, components) {
            (Some(site), Some(m)) => {
                site_moments[site] = Some(unit_axes * DVec3::new(m[0], m[1], m[2]));
            }
            _ => unmatched += 1,
        }
    }
    if unmatched > 0 {
        warnings.push(format!("{unmatched} magnetic moments name no atom site and were skipped"));
    }
    if site_moments.iter().all(Option::is_none) {
        return None;
    }
    // Without magnetic operations, the space group's keep time.
    let declared: Vec<(SymOp, f64)> =
        structure.symmetry.iter().flat_map(|s| s.ops.iter().map(|&op| (op, 1.0))).collect();
    let ops = if magnetic.is_empty() { declared.as_slice() } else { magnetic };
    let to_cell = cell.inverse();
    let atom_sites = structure.atoms.sites();
    let mut values = Vec::with_capacity(3 * structure.atoms.len());
    for (atom, &site) in atom_sites.iter().enumerate() {
        let site = site as usize;
        let moment = site_moments[site].map_or(DVec3::ZERO, |m| {
            let from = structure.sites[site].fract;
            let to = structure.fractional(atom);
            let op = from.zip(to).and_then(|(from, to)| {
                ops.iter()
                    .find(|(op, _)| lattice.periodic_distance(op.apply(from), to) < ORBIT_TOLERANCE)
            });
            op.map_or(m, |(op, reversal)| {
                let rotation = cell * op.rotation_matrix() * to_cell;
                reversal * f64::from(op.determinant()) * (rotation * m)
            })
        });
        values.extend(moment.to_array());
    }
    Some(Column {
        name: columns::MAGNETIC_MOMENT.into(),
        data: ColumnData::Real { width: 3, values },
    })
}

fn sites(
    block: &Block,
    lattice: &Lattice,
    warnings: &mut Vec<String>,
) -> Result<Vec<Site>, ReadError> {
    let table = block
        .loop_with("_atom_site_label")
        .or_else(|| block.loop_with("_atom_site_type_symbol"))
        .expect("caller checked for atom sites");
    let col = |tag: &str| table.column(tag);
    let label_col = col("_atom_site_label");
    let type_col = col("_atom_site_type_symbol");
    let fract = [col("_atom_site_fract_x"), col("_atom_site_fract_y"), col("_atom_site_fract_z")];
    let cartn = [col("_atom_site_cartn_x"), col("_atom_site_cartn_y"), col("_atom_site_cartn_z")];
    let occupancy_col = col("_atom_site_occupancy");
    let u_col = col("_atom_site_u_iso_or_equiv");
    let b_col = col("_atom_site_b_iso_or_equiv");
    let calc_col = col("_atom_site_calc_flag");

    let use_cartesian = fract.iter().any(Option::is_none);
    if use_cartesian && cartn.iter().any(Option::is_none) {
        return Err(ReadError::Parse {
            line: None,
            message: format!("data_{}: atom sites have no coordinates", block.name),
        });
    }

    let mut sites = Vec::with_capacity(table.rows());
    let (mut unknown, mut dummies, mut unplaced) = (0, 0, 0);
    for row in 0..table.rows() {
        let get = |c: Option<usize>| c.map(|c| table.get(row, c));
        let label = get(label_col).and_then(Value::as_str).unwrap_or_default().to_owned();
        let type_symbol = get(type_col).and_then(Value::as_str);
        if get(calc_col).and_then(Value::as_str).is_some_and(|f| f.eq_ignore_ascii_case("dum")) {
            dummies += 1;
            continue;
        }
        let Some(element) =
            type_symbol.and_then(Element::from_label).or_else(|| Element::from_label(&label))
        else {
            unknown += 1;
            continue;
        };
        let coordinates = if use_cartesian { cartn } else { fract };
        let xyz: Option<Vec<f64>> =
            coordinates.iter().map(|&c| get(c).and_then(Value::as_f64)).collect();
        let Some(xyz) = xyz else {
            unplaced += 1;
            continue;
        };
        let mut position = DVec3::new(xyz[0], xyz[1], xyz[2]);
        if use_cartesian {
            position = lattice.to_fractional(position);
        }
        let label = if label.is_empty() { format!("{element}{}", row + 1) } else { label };
        let mut site = Site::new(label, element).at(position);
        site.occupancy = get(occupancy_col).and_then(Value::as_f64).unwrap_or(1.0);
        site.oxidation = type_symbol.and_then(oxidation_state);
        site.u_iso = get(u_col)
            .and_then(Value::as_f64)
            .or_else(|| get(b_col).and_then(Value::as_f64).map(|b| b / (8.0 * PI * PI)));
        sites.push(site);
    }
    if unknown > 0 {
        warnings.push(format!("{unknown} atom sites with an unknown element were skipped"));
    }
    if dummies > 0 {
        warnings.push(format!("{dummies} dummy atom sites were skipped"));
    }
    if unplaced > 0 {
        warnings.push(format!("{unplaced} atom sites without coordinates were skipped"));
    }
    if let Some(aniso) = block.loop_with("_atom_site_aniso_label") {
        read_aniso(aniso, &mut sites);
    }
    Ok(sites)
}

/// Fills `u_aniso` from the `_atom_site_aniso_` loop (U or B values).
fn read_aniso(table: &Loop, sites: &mut [Site]) {
    let Some(label_col) = table.column("_atom_site_aniso_label") else { return };
    const KEYS: [&str; 6] = ["11", "22", "33", "12", "13", "23"];
    let columns = |prefix: &str| -> Option<Vec<usize>> {
        KEYS.iter().map(|k| table.column(&format!("_atom_site_aniso_{prefix}_{k}"))).collect()
    };
    let (columns, scale) = match (columns("u"), columns("b")) {
        (Some(c), _) => (c, 1.0),
        (None, Some(c)) => (c, 1.0 / (8.0 * PI * PI)),
        (None, None) => return,
    };
    for row in 0..table.rows() {
        let Some(label) = table.get(row, label_col).as_str() else { continue };
        let values: Option<Vec<f64>> =
            columns.iter().map(|&c| table.get(row, c).as_f64()).collect();
        let (Some(values), Some(site)) = (values, sites.iter_mut().find(|s| s.label == label))
        else {
            continue;
        };
        let mut u = [0.0; 6];
        for (slot, value) in u.iter_mut().zip(values) {
            *slot = value * scale;
        }
        site.u_aniso = Some(u);
    }
}

/// `Fe3+` → 3, `O2-` → -2, `Cl-` → -1, `Fe` → None.
fn oxidation_state(type_symbol: &str) -> Option<i8> {
    let sign = match type_symbol.chars().last()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let body = &type_symbol[..type_symbol.len() - 1];
    let digits: String = body.chars().rev().take_while(char::is_ascii_digit).collect();
    let magnitude: i8 = if digits.is_empty() {
        1
    } else {
        digits.chars().rev().collect::<String>().parse().ok()?
    };
    Some(sign * magnitude)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAGNETIC: &str = "\
data_test
_cell_length_a 4
_cell_length_b 4
_cell_length_c 5
_cell_angle_alpha 90
_cell_angle_beta 90
_cell_angle_gamma 90
_space_group_magn.name_BNS 'test'
loop_
_space_group_symop_magn_operation.id
_space_group_symop_magn_operation.xyz
1 x,y,z,+1
2 -x,-y,z,+1
3 -x,-y,-z,+1
4 x,y,-z,+1
loop_
_space_group_symop_magn_centering.id
_space_group_symop_magn_centering.xyz
1 x,y,z,+1
2 x+1/2,y+1/2,z,-1
loop_
_atom_site_label
_atom_site_type_symbol
_atom_site_fract_x
_atom_site_fract_y
_atom_site_fract_z
Fe1 Fe 0.25 0 0.2
O1 O 0 0 0
loop_
_atom_site_moment.label
_atom_site_moment.crystalaxis_x
_atom_site_moment.crystalaxis_y
_atom_site_moment.crystalaxis_z
Fe1 2.0 0.0 1.0
";

    #[test]
    fn magnetic_moments_follow_the_operations_and_time_reversal() {
        let mut warnings = Vec::new();
        let structures = crate::cif::read(MAGNETIC, &mut warnings).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let s = &structures[0];
        let Some(Column { name, data: ColumnData::Real { width: 3, values } }) =
            s.column(columns::MAGNETIC_MOMENT).cloned()
        else {
            panic!("no moments");
        };
        assert_eq!(name, columns::MAGNETIC_MOMENT);
        let moment = |fract: [f64; 3]| {
            let atom = (0..s.atoms.len())
                .find(|&i| {
                    let lattice = s.lattice.unwrap();
                    lattice.periodic_distance(s.fractional(i).unwrap(), DVec3::from(fract)) < 1e-6
                })
                .unwrap_or_else(|| panic!("no atom at {fract:?}"));
            DVec3::from_slice(&values[3 * atom..3 * atom + 3])
        };
        // Fe1 sits on no special position: 4 operations × 2 centerings.
        assert_eq!(s.atoms.elements().iter().filter(|e| e.symbol() == "Fe").count(), 8);
        assert_eq!(moment([0.25, 0.0, 0.2]), DVec3::new(2.0, 0.0, 1.0));
        // A two-fold about z turns the axial vector's in-plane part.
        assert_eq!(moment([0.75, 0.0, 0.2]), DVec3::new(-2.0, 0.0, 1.0));
        // Inversion leaves it as it is.
        assert_eq!(moment([0.75, 0.0, 0.8]), DVec3::new(2.0, 0.0, 1.0));
        // The mirror z → −z: det −1 times the turned vector.
        assert_eq!(moment([0.25, 0.0, 0.8]), DVec3::new(-2.0, 0.0, 1.0));
        // The anti-translation reverses time.
        assert_eq!(moment([0.75, 0.5, 0.2]), DVec3::new(-2.0, 0.0, -1.0));
        // Atoms without a moment get none.
        assert_eq!(moment([0.0, 0.0, 0.0]), DVec3::ZERO);
        assert_eq!(time_reversal("x+1/2,y,z,-1"), Some(-1.0));
        assert_eq!(time_reversal("x,y,z"), None);
    }

    #[test]
    fn oxidation_states_parse() {
        assert_eq!(oxidation_state("Fe3+"), Some(3));
        assert_eq!(oxidation_state("O2-"), Some(-2));
        assert_eq!(oxidation_state("Cl-"), Some(-1));
        assert_eq!(oxidation_state("Fe"), None);
    }
}
