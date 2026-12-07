//! Structures → CIF 1.1 text.

use std::collections::HashMap;
use std::fmt::Write as _;

use mergen3d_core::structure::format_formula;
use mergen3d_core::{Structure, SymOp};

use crate::WriteError;

/// Writes one data block. Structures that carry an asymmetric unit and its
/// operations are written that way; anything else is written in P1 with
/// every atom listed.
pub fn write(structure: &Structure) -> Result<String, WriteError> {
    let lattice = structure.lattice.ok_or(WriteError::NeedsLattice("CIF"))?;
    let mut out = String::new();
    let _ = writeln!(out, "# Written by MERGEN3D {}", env!("CARGO_PKG_VERSION"));
    let block = structure
        .info
        .iter()
        .find(|(k, _)| k == "_data_block")
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| block_name(&structure.title));
    let _ = writeln!(out, "data_{block}");

    let mut written_formula = false;
    for (tag, value) in &structure.info {
        if !tag.starts_with('_') || tag == "_data_block" || tag == "_audit_creation_method" {
            continue;
        }
        written_formula |= tag == "_chemical_formula_sum";
        item(&mut out, tag, value);
    }
    item(&mut out, "_audit_creation_method", &format!("MERGEN3D {}", env!("CARGO_PKG_VERSION")));
    if !structure.info.iter().any(|(k, _)| k.starts_with("_chemical_name"))
        && !structure.title.is_empty()
    {
        item(&mut out, "_chemical_name_common", &structure.title);
    }
    if !written_formula && !structure.atoms.is_empty() {
        item(&mut out, "_chemical_formula_sum", &format_formula(&structure.composition(), " "));
    }

    let p = lattice.parameters();
    out.push('\n');
    for (tag, value) in [
        ("_cell_length_a", p.a),
        ("_cell_length_b", p.b),
        ("_cell_length_c", p.c),
        ("_cell_angle_alpha", p.alpha),
        ("_cell_angle_beta", p.beta),
        ("_cell_angle_gamma", p.gamma),
    ] {
        let _ = writeln!(out, "{tag:<20}{value:.6}");
    }
    let _ = writeln!(out, "{:<20}{:.4}", "_cell_volume", lattice.volume());

    let asymmetric = structure.symmetry.as_ref().filter(|s| {
        !s.ops.is_empty()
            && structure.atoms.sites().iter().all(|&i| structure.sites[i as usize].fract.is_some())
    });
    out.push('\n');
    match asymmetric {
        Some(symmetry) => {
            if let Some(hm) = &symmetry.hm_symbol {
                item(&mut out, "_space_group_name_H-M_alt", hm);
            }
            if let Some(hall) = &symmetry.hall_symbol {
                item(&mut out, "_space_group_name_Hall", hall);
            }
            if let Some(number) = symmetry.number {
                let _ = writeln!(out, "_space_group_IT_number {number}");
            }
            symop_loop(&mut out, &symmetry.ops);
            asymmetric_sites(&mut out, structure);
        }
        None => {
            item(&mut out, "_space_group_name_H-M_alt", "P 1");
            let _ = writeln!(out, "_space_group_IT_number 1");
            symop_loop(&mut out, &[SymOp::IDENTITY]);
            all_atoms(&mut out, structure);
        }
    }
    Ok(out)
}

fn symop_loop(out: &mut String, ops: &[SymOp]) {
    out.push_str("\nloop_\n_space_group_symop_id\n_space_group_symop_operation_xyz\n");
    for (i, op) in ops.iter().enumerate() {
        let _ = writeln!(out, "{:<4}'{op}'", i + 1);
    }
}

const SITE_HEADER: &str = "\nloop_\n_atom_site_label\n_atom_site_type_symbol\n_atom_site_fract_x\n\
_atom_site_fract_y\n_atom_site_fract_z\n_atom_site_occupancy\n_atom_site_U_iso_or_equiv\n";

fn asymmetric_sites(out: &mut String, structure: &Structure) {
    out.push_str(SITE_HEADER);
    let mut aniso = Vec::new();
    for site in structure.sites.iter().filter(|s| s.fract.is_some()) {
        let f = site.fract.expect("filtered");
        let u = site.u_iso.map_or_else(|| "?".to_owned(), |u| format!("{u:.5}"));
        let _ = writeln!(
            out,
            "{:<8} {:<5} {:>10.6} {:>10.6} {:>10.6} {:>7.4} {u}",
            value_text(&site.label),
            type_symbol(site.element.symbol(), site.oxidation),
            tidy(f.x),
            tidy(f.y),
            tidy(f.z),
            site.occupancy,
        );
        if let Some(u) = site.u_aniso {
            aniso.push((site.label.as_str(), u));
        }
    }
    if !aniso.is_empty() {
        out.push_str("\nloop_\n_atom_site_aniso_label\n");
        for key in ["11", "22", "33", "12", "13", "23"] {
            let _ = writeln!(out, "_atom_site_aniso_U_{key}");
        }
        for (label, u) in aniso {
            let _ = write!(out, "{:<8}", value_text(label));
            for value in u {
                let _ = write!(out, " {value:>9.5}");
            }
            out.push('\n');
        }
    }
}

/// P1: every atom, labelled per element (`O1`, `O2`, …) unless its site
/// label is already unique to it.
fn all_atoms(out: &mut String, structure: &Structure) {
    let lattice = structure.lattice.expect("checked by write");
    out.push_str(SITE_HEADER);
    let mut atoms_per_site: HashMap<u32, usize> = HashMap::new();
    for &site in structure.atoms.sites() {
        *atoms_per_site.entry(site).or_default() += 1;
    }
    let mut counters: HashMap<&str, usize> = HashMap::new();
    let atoms = &structure.atoms;
    for i in 0..atoms.len() {
        let site_index = atoms.sites()[i];
        let site = &structure.sites[site_index as usize];
        let symbol = atoms.elements()[i].symbol();
        let label = if atoms_per_site[&site_index] == 1 && !site.label.is_empty() {
            site.label.clone()
        } else {
            let n = counters.entry(symbol).or_default();
            *n += 1;
            format!("{symbol}{n}")
        };
        let f = lattice.to_fractional(atoms.positions()[i]);
        let u = site.u_iso.map_or_else(|| "?".to_owned(), |u| format!("{u:.5}"));
        let _ = writeln!(
            out,
            "{:<8} {:<5} {:>10.6} {:>10.6} {:>10.6} {:>7.4} {u}",
            value_text(&label),
            type_symbol(symbol, site.oxidation),
            tidy(f.x),
            tidy(f.y),
            tidy(f.z),
            atoms.occupancies()[i],
        );
    }
}

/// A coordinate as written with six decimals: one that would read
/// `-0.000000` (an edit's rounding left it a hair below zero) reads 0.
fn tidy(value: f64) -> f64 {
    if value.abs() < 5e-7 { 0.0 } else { value }
}

fn type_symbol(symbol: &str, oxidation: Option<i8>) -> String {
    match oxidation {
        Some(0) | None => symbol.to_owned(),
        Some(q) => format!("{symbol}{}{}", q.unsigned_abs(), if q > 0 { '+' } else { '-' }),
    }
}

/// `tag value`, quoting or using a text field as the value needs.
fn item(out: &mut String, tag: &str, value: &str) {
    if value.contains('\n') {
        let _ = writeln!(out, "{tag}\n;\n{value}\n;");
    } else {
        let _ = writeln!(out, "{tag} {}", value_text(value));
    }
}

/// A single-line value as CIF needs it written: bare if possible, else in
/// quotes that cannot be confused with its content.
fn value_text(value: &str) -> String {
    let reserved = ["data_", "loop_", "save_", "global_", "stop_"];
    let lower = value.to_ascii_lowercase();
    let needs_quotes = value.is_empty()
        || value.contains(char::is_whitespace)
        || value.starts_with(['_', '#', '$', '\'', '"', '[', ']', ';'])
        || reserved.iter().any(|r| lower.starts_with(r))
        || value == "?"
        || value == ".";
    if !needs_quotes {
        value.to_owned()
    } else if !value.contains("' ") && !value.ends_with('\'') {
        format!("'{value}'")
    } else {
        format!("\"{value}\"")
    }
}

/// A data block name from a title: no whitespace, ASCII only.
fn block_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_ascii_graphic() { c } else { '_' }).collect();
    if name.is_empty() { "mergen3d".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_quoted_when_needed() {
        assert_eq!(value_text("Sr1"), "Sr1");
        assert_eq!(value_text("P m -3 m"), "'P m -3 m'");
        assert_eq!(value_text("O'Keeffe's"), "O'Keeffe's");
        assert_eq!(value_text("it's a test"), "'it's a test'");
        assert_eq!(value_text("rock' s"), "\"rock' s\"");
        assert_eq!(value_text("data_x"), "'data_x'");
        assert_eq!(value_text(""), "''");
    }

    #[test]
    fn type_symbols_carry_charges() {
        assert_eq!(type_symbol("Fe", Some(3)), "Fe3+");
        assert_eq!(type_symbol("O", Some(-2)), "O2-");
        assert_eq!(type_symbol("Na", None), "Na");
    }
}
