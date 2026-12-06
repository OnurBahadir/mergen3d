//! Protein Data Bank format: `CRYST1`, `ATOM`/`HETATM`, `MODEL`, `CONECT`.
//!
//! Atoms are kept as listed. In crystallographic entries that is the
//! asymmetric unit; the space group is kept in `info` but not applied.

use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{
    Bond, BondOrder, Column, ColumnData, Element, Lattice, LatticeParameters, Structure,
};

use crate::columns::{
    ALT_LOC, ATOM_NAME, B_FACTOR, CHAIN_ID, FORMAL_CHARGE, HETATM, INSERTION_CODE, RESIDUE_NAME,
    RESIDUE_NUMBER,
};
use crate::text::{ElementSites, Lines, SpeciesCache, field, one_line, real};
use crate::{Format, ReadError, WriteError};

/// `info` key holding the `CRYST1` space-group symbol.
pub const SPACE_GROUP_KEY: &str = "pdb_space_group";

#[derive(Default)]
struct Model {
    serials: Vec<i64>,
    positions: Vec<DVec3>,
    elements: Vec<Element>,
    occupancies: Vec<f64>,
    b_factors: Vec<f64>,
    names: Vec<String>,
    alt_locs: Vec<String>,
    residues: Vec<String>,
    chains: Vec<String>,
    residue_numbers: Vec<i64>,
    insertion_codes: Vec<String>,
    hetatm: Vec<bool>,
    charges: Vec<i64>,
}

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let mut lines = Lines::new(text);
    let (mut title, mut compound, mut header) = (Vec::new(), Vec::new(), String::new());
    let mut cell: Option<(LatticeParameters, String)> = None;
    let mut models: Vec<Model> = Vec::new();
    let mut current: Option<Model> = None;
    let mut connections: Vec<(i64, i64)> = Vec::new();
    let mut species = SpeciesCache::default();
    let mut guessed_elements = 0;

    while let Some(line) = lines.next_line() {
        match field(line, 0..6) {
            "HEADER" => header = field(line, 62..66).to_owned(),
            "TITLE" => title.push(field(line, 10..80).to_owned()),
            "COMPND" => compound.push(field(line, 10..80).to_owned()),
            "CRYST1" => {
                let number = |range| {
                    real(field(line, range)).ok_or_else(|| lines.error("CRYST1 cannot be read"))
                };
                let parameters = LatticeParameters {
                    a: number(6..15)?,
                    b: number(15..24)?,
                    c: number(24..33)?,
                    alpha: number(33..40)?,
                    beta: number(40..47)?,
                    gamma: number(47..54)?,
                };
                cell = Some((parameters, field(line, 55..66).to_owned()));
            }
            "MODEL" => {
                if let Some(model) = current.take().filter(|m| !m.positions.is_empty()) {
                    models.push(model);
                }
                current = Some(Model::default());
            }
            "ENDMDL" => models.extend(current.take().filter(|m| !m.positions.is_empty())),
            "ATOM" | "HETATM" => {
                let model = current.get_or_insert_with(Model::default);
                read_atom(line, &lines, model, &mut species, &mut guessed_elements)?;
            }
            "CONECT" => {
                let Some(from) = hybrid36_decode(field(line, 6..11)) else { continue };
                for start in [11, 16, 21, 26] {
                    if let Some(to) = hybrid36_decode(field(line, start..start + 5)) {
                        connections.push((from, to));
                    }
                }
            }
            "END" => break,
            _ => {}
        }
    }
    models.extend(current.take().filter(|m| !m.positions.is_empty()));
    if models.is_empty() {
        return Err(ReadError::parse("the file has no ATOM or HETATM records"));
    }
    if guessed_elements > 0 {
        warnings.push(format!(
            "{guessed_elements} atoms had no element column; took it from the atom name"
        ));
    }

    let title = if !title.is_empty() {
        title.join(" ")
    } else if !compound.is_empty() {
        compound.join(" ")
    } else {
        header
    };
    // A 1 Å cubic cell is the placeholder of NMR and EM entries.
    let lattice = match &cell {
        Some((p, _)) if !(p.a == 1.0 && p.b == 1.0 && p.c == 1.0) => Some(
            Lattice::from_parameters(*p).map_err(|e| ReadError::parse(format!("CRYST1: {e}")))?,
        ),
        _ => None,
    };
    if let (Some(_), Some((_, group))) = (lattice, &cell)
        && !group.is_empty()
        && group.split_whitespace().collect::<String>() != "P1"
    {
        warnings.push(format!("atoms are shown as listed; the symmetry of {group} is not applied"));
    }

    let mut unknown_bonds = 0;
    let mut structures = Vec::with_capacity(models.len());
    for model in models {
        let mut s = match lattice {
            Some(lattice) => Structure::crystal(title.clone(), lattice),
            None => Structure::molecule(title.clone()),
        };
        if let Some((_, group)) = cell.as_ref().filter(|(_, g)| !g.is_empty() && lattice.is_some())
        {
            s.info.push((SPACE_GROUP_KEY.into(), group.clone()));
        }
        let mut sites = ElementSites::default();
        let mut index_of: HashMap<i64, u32> = HashMap::with_capacity(model.serials.len());
        for i in 0..model.positions.len() {
            let site = sites.get(&mut s, model.elements[i], model.occupancies[i]);
            let atom = s.push_atom(model.positions[i], site);
            index_of.entry(model.serials[i]).or_insert(atom as u32);
        }
        let mut seen = HashSet::new();
        for &(a, b) in &connections {
            let (Some(&a), Some(&b)) = (index_of.get(&a), index_of.get(&b)) else {
                unknown_bonds += 1;
                continue;
            };
            if a != b && seen.insert((a.min(b), a.max(b))) {
                s.bonds.push(Bond { a: a.min(b), b: a.max(b), order: BondOrder::Single });
            }
        }
        s.columns = model_columns(model);
        structures.push(s);
    }
    if unknown_bonds > 0 {
        warnings.push(format!(
            "{unknown_bonds} CONECT entries name atoms that do not exist and were skipped"
        ));
    }
    Ok(structures)
}

fn read_atom(
    line: &str,
    lines: &Lines,
    model: &mut Model,
    species: &mut SpeciesCache,
    guessed_elements: &mut usize,
) -> Result<(), ReadError> {
    let coordinate = |range| {
        real(field(line, range)).ok_or_else(|| lines.error("the atom coordinates cannot be read"))
    };
    let position = DVec3::new(coordinate(30..38)?, coordinate(38..46)?, coordinate(46..54)?);
    let raw_name = line.get(12..16.min(line.len())).unwrap_or("");
    let element = match species.get(field(line, 76..78), Element::from_symbol) {
        Some(element) => element,
        None => {
            *guessed_elements += 1;
            element_from_name(raw_name).unwrap_or(Element::DUMMY)
        }
    };
    model
        .serials
        .push(hybrid36_decode(field(line, 6..11)).unwrap_or(model.serials.len() as i64 + 1));
    model.positions.push(position);
    model.elements.push(element);
    model.occupancies.push(real(field(line, 54..60)).unwrap_or(1.0));
    model.b_factors.push(real(field(line, 60..66)).unwrap_or(0.0));
    model.names.push(raw_name.trim().to_owned());
    model.alt_locs.push(field(line, 16..17).to_owned());
    model.residues.push(field(line, 17..20).to_owned());
    model.chains.push(field(line, 21..22).to_owned());
    model.residue_numbers.push(hybrid36_decode(field(line, 22..26)).unwrap_or(0));
    model.insertion_codes.push(field(line, 26..27).to_owned());
    model.hetatm.push(line.starts_with("HETATM"));
    model.charges.push(charge(field(line, 78..80)));
    Ok(())
}

/// Columns 13–14 hold the element right-justified: ` CA ` is a carbon,
/// `CA  ` a calcium.
fn element_from_name(raw: &str) -> Option<Element> {
    let bytes = raw.as_bytes();
    let first = *bytes.first()?;
    if first == b' ' || first.is_ascii_digit() {
        return Element::from_label(raw.get(1..)?.trim_start_matches(|c: char| c.is_ascii_digit()));
    }
    raw.get(..2).and_then(Element::from_symbol).or_else(|| Element::from_label(raw))
}

/// `2+` → 2, `1-` → -1.
fn charge(text: &str) -> i64 {
    let mut chars = text.chars();
    match (chars.next().and_then(|c| c.to_digit(10)), chars.next()) {
        (Some(n), Some('+')) => i64::from(n),
        (Some(n), Some('-')) => -i64::from(n),
        _ => 0,
    }
}

fn model_columns(model: Model) -> Vec<Column> {
    let text = |name: &str, values: Vec<String>| Column {
        name: name.into(),
        data: ColumnData::Text(values),
    };
    let mut columns = vec![
        text(ATOM_NAME, model.names),
        text(RESIDUE_NAME, model.residues),
        text(CHAIN_ID, model.chains),
        Column {
            name: RESIDUE_NUMBER.into(),
            data: ColumnData::Integer { width: 1, values: model.residue_numbers },
        },
    ];
    if model.insertion_codes.iter().any(|c| !c.is_empty()) {
        columns.push(text(INSERTION_CODE, model.insertion_codes));
    }
    if model.alt_locs.iter().any(|c| !c.is_empty()) {
        columns.push(text(ALT_LOC, model.alt_locs));
    }
    columns.push(Column {
        name: HETATM.into(),
        data: ColumnData::Logical { width: 1, values: model.hetatm },
    });
    columns.push(Column {
        name: B_FACTOR.into(),
        data: ColumnData::Real { width: 1, values: model.b_factors },
    });
    if model.charges.iter().any(|&c| c != 0) {
        columns.push(Column {
            name: FORMAL_CHARGE.into(),
            data: ColumnData::Integer { width: 1, values: model.charges },
        });
    }
    columns
}

/// Writes all structures, as `MODEL`s when there is more than one. Bonds of
/// the first structure become `CONECT` records.
pub fn write(structures: &[Structure]) -> Result<String, WriteError> {
    let first = structures.first().ok_or(WriteError::Empty)?;
    let mut out = String::new();
    let title = one_line(&first.title);
    let chunks: Vec<String> =
        title.chars().collect::<Vec<_>>().chunks(70).map(|c| c.iter().collect()).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        if i == 0 {
            let _ = writeln!(out, "TITLE     {chunk}");
        } else {
            let _ = writeln!(out, "TITLE   {:>2}{chunk}", i + 1);
        }
    }
    if let Some(lattice) = first.lattice {
        let p = lattice.parameters();
        // The atoms are the whole cell unless they came from a PDB file.
        let group = first
            .info
            .iter()
            .find(|(k, _)| k == SPACE_GROUP_KEY)
            .map_or("P 1", |(_, v)| v.as_str());
        let _ = writeln!(
            out,
            "CRYST1{:>9.3}{:>9.3}{:>9.3}{:>7.2}{:>7.2}{:>7.2} {group:<11}{:>4}",
            p.a, p.b, p.c, p.alpha, p.beta, p.gamma, 1
        );
    }
    for (m, s) in structures.iter().enumerate() {
        if structures.len() > 1 {
            let _ = writeln!(out, "MODEL     {:>4}", m + 1);
        }
        atoms(&mut out, s)?;
        if structures.len() > 1 {
            out.push_str("ENDMDL\n");
        }
    }
    conect(&mut out, first)?;
    out.push_str("END\n");
    Ok(out)
}

fn atoms(out: &mut String, s: &Structure) -> Result<(), WriteError> {
    let text = |name: &str| match s.column(name).map(|c| &c.data) {
        Some(ColumnData::Text(values)) => Some(values),
        _ => None,
    };
    let integer = |name: &str| match s.column(name).map(|c| &c.data) {
        Some(ColumnData::Integer { width: 1, values }) => Some(values),
        _ => None,
    };
    let (names, residues, chains, alt_locs, insertion_codes) =
        (text(ATOM_NAME), text(RESIDUE_NAME), text(CHAIN_ID), text(ALT_LOC), text(INSERTION_CODE));
    let (residue_numbers, charges) = (integer(RESIDUE_NUMBER), integer(FORMAL_CHARGE));
    let hetatm = match s.column(HETATM).map(|c| &c.data) {
        Some(ColumnData::Logical { width: 1, values }) => Some(values),
        _ => None,
    };
    let b_factors = match s.column(B_FACTOR).map(|c| &c.data) {
        Some(ColumnData::Real { width: 1, values }) => Some(values),
        _ => None,
    };
    // PDB coordinates assume the standard cell orientation (a along x, b in
    // the xy plane); other orientations are rotated into it.
    let standard = s.lattice.map(|l| {
        (l, Lattice::from_parameters(l.parameters()).expect("parameters of a valid cell"))
    });

    let atoms = &s.atoms;
    for i in 0..atoms.len() {
        let element = atoms.elements()[i];
        let site = &s.sites[atoms.sites()[i] as usize];
        let mut p = atoms.positions()[i];
        if let Some((cell, standard)) = &standard {
            p = standard.to_cartesian(cell.to_fractional(p));
        }
        if p.to_array().iter().any(|&x| !(-999.9995..9999.9995).contains(&x)) {
            return Err(WriteError::Unsupported {
                format: Format::Pdb,
                what: "coordinates beyond -999 to 9999 Å".into(),
            });
        }
        let serial = hybrid36_encode(5, i as i64 + 1).ok_or_else(|| WriteError::Unsupported {
            format: Format::Pdb,
            what: "this many atoms".into(),
        })?;
        let symbol = element.symbol();
        let name = names.map_or(symbol, |n| n[i].as_str());
        let name: String = name.chars().take(4).collect();
        let name = if name.chars().count() < 4 && symbol.len() == 1 {
            format!(" {name:<3}")
        } else {
            format!("{name:<4}")
        };
        let first_char =
            |values: Option<&Vec<String>>| values.and_then(|v| v[i].chars().next()).unwrap_or(' ');
        let residue: String = residues.map_or("MOL", |r| r[i].as_str()).chars().take(3).collect();
        let residue_number = hybrid36_encode(4, residue_numbers.map_or(1, |r| r[i]))
            .unwrap_or_else(|| "9999".into());
        let record = match (hetatm, residues) {
            (Some(h), _) if !h[i] => "ATOM",
            (None, Some(_)) => "ATOM",
            _ => "HETATM",
        };
        let b = b_factors.map_or_else(|| site.u_iso.map_or(0.0, |u| u * 8.0 * PI * PI), |b| b[i]);
        let charge = match charges.map_or(0, |c| c[i]) {
            0 => "  ".to_owned(),
            q => format!("{}{}", q.unsigned_abs().min(9), if q > 0 { '+' } else { '-' }),
        };
        let _ = writeln!(
            out,
            "{record:<6}{serial:>5} {name}{}{residue:>3} {}{residue_number:>4}{}   {:>8.3}{:>8.3}{:>8.3}{:>6.2}{:>6.2}          {:>2}{charge}",
            first_char(alt_locs),
            first_char(chains),
            first_char(insertion_codes),
            p.x,
            p.y,
            p.z,
            atoms.occupancies()[i],
            b,
            symbol.to_ascii_uppercase(),
        );
    }
    Ok(())
}

fn conect(out: &mut String, s: &Structure) -> Result<(), WriteError> {
    let mut neighbours: Vec<Vec<u32>> = vec![Vec::new(); s.atoms.len()];
    for bond in &s.bonds {
        neighbours[bond.a as usize].push(bond.b);
        neighbours[bond.b as usize].push(bond.a);
    }
    let serial = |i: u32| {
        hybrid36_encode(5, i64::from(i) + 1).ok_or_else(|| WriteError::Unsupported {
            format: Format::Pdb,
            what: "this many atoms".into(),
        })
    };
    for (atom, list) in neighbours.iter_mut().enumerate() {
        list.sort_unstable();
        for chunk in list.chunks(4) {
            let _ = write!(out, "CONECT{:>5}", serial(atom as u32)?);
            for &other in chunk {
                let _ = write!(out, "{:>5}", serial(other)?);
            }
            out.push('\n');
        }
    }
    Ok(())
}

const DIGITS_UPPER: &[u8; 36] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS_LOWER: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// Hybrid-36: decimal up to `10^width - 1`, then base 36 with an uppercase
/// and then a lowercase leading letter, as large PDB files number atoms.
fn hybrid36_encode(width: u32, value: i64) -> Option<String> {
    let decimal = 10_i64.pow(width);
    if value < decimal {
        let text = value.to_string();
        return (text.len() <= width as usize).then_some(text);
    }
    let block = 26 * 36_i64.pow(width - 1);
    let mut rest = value - decimal;
    let digits = if rest < block {
        DIGITS_UPPER
    } else {
        rest -= block;
        if rest >= block {
            return None;
        }
        DIGITS_LOWER
    };
    rest += 10 * 36_i64.pow(width - 1);
    let mut out = vec![b'0'; width as usize];
    for slot in out.iter_mut().rev() {
        *slot = digits[(rest % 36) as usize];
        rest /= 36;
    }
    String::from_utf8(out).ok()
}

fn hybrid36_decode(text: &str) -> Option<i64> {
    let first = text.chars().next()?;
    if first.is_ascii_digit() || first == '-' {
        return text.parse().ok();
    }
    let width = text.len() as u32;
    let lower = first.is_ascii_lowercase();
    let mut value = 0_i64;
    for c in text.chars() {
        let digit = match c {
            '0'..='9' => c as i64 - '0' as i64,
            'A'..='Z' if !lower => c as i64 - 'A' as i64 + 10,
            'a'..='z' if lower => c as i64 - 'a' as i64 + 10,
            _ => return None,
        };
        value = value * 36 + digit;
    }
    let offset = 10_i64.pow(width) - 10 * 36_i64.pow(width - 1);
    Some(value + offset + if lower { 26 * 36_i64.pow(width - 1) } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
HEADER    HYDROLASE                               01-JAN-00   1ABC
TITLE     A SMALL TEST PEPTIDE
CRYST1   10.000   12.000   14.000  90.00  90.00  90.00 P 21 21 21    4
ATOM      1  N   GLY A   1      -1.200   0.400   0.100  1.00 10.50           N
ATOM      2  CA  GLY A   1       0.000   0.000   0.000  1.00 11.00           C
ATOM      3  C   GLY A   1       1.200   0.800   0.000  0.50 12.00           C
HETATM    4 FE   HEM A 101       5.000   5.000   5.000  1.00 20.00          FE2+
HETATM    5  O   HOH A 201       7.000   7.000   7.000  1.00 30.00
CONECT    1    2
CONECT    2    1    3
END
";

    #[test]
    fn reads_atoms_cell_and_bonds() {
        let mut warnings = Vec::new();
        let s = read(SAMPLE, &mut warnings).unwrap().remove(0);
        assert_eq!(s.title, "A SMALL TEST PEPTIDE");
        assert_eq!(s.atoms.len(), 5);
        assert_eq!(s.formula(), "C1.5FeNO");
        assert_eq!(s.atoms.elements()[3], Element::from_symbol("Fe").unwrap());
        assert_eq!(s.atoms.elements()[4], Element::O, "taken from the name");
        assert_eq!(s.bonds.len(), 2);
        assert_eq!(s.lattice.unwrap().parameters().c, 14.0);
        assert!(warnings.iter().any(|w| w.contains("P 21 21 21")), "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("atom name")), "{warnings:?}");
        let Some(ColumnData::Integer { values, .. }) = s.column(FORMAL_CHARGE).map(|c| &c.data)
        else {
            panic!()
        };
        assert_eq!(values[3], 2);
        s.validate().unwrap();
    }

    #[test]
    fn written_pdb_reads_back() {
        let original = read(SAMPLE, &mut Vec::new()).unwrap();
        let text = write(&original).unwrap();
        let again = read(&text, &mut Vec::new()).unwrap().remove(0);
        let a = &original[0];
        assert_eq!(again.formula(), a.formula());
        assert_eq!(again.bonds, a.bonds);
        assert_eq!(again.columns, a.columns, "{text}");
        assert_eq!(again.info, a.info);
        for (p, q) in a.atoms.positions().iter().zip(again.atoms.positions()) {
            assert!(p.distance(*q) < 1e-9);
        }
        assert!(text.contains("HETATM    4 FE   HEM A 101"), "{text}");
        assert!(text.contains("ATOM      2  CA  GLY A   1"), "{text}");
    }

    #[test]
    fn models_become_structures() {
        let text = "MODEL        1\nATOM      1  C   MOL     1       0.000   0.000   0.000  1.00  0.00           C\nENDMDL\n\
MODEL        2\nATOM      1  C   MOL     1       1.000   0.000   0.000  1.00  0.00           C\nENDMDL\nEND\n";
        let frames = read(text, &mut Vec::new()).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].atoms.positions()[0].x, 1.0);
        assert!(!frames[0].is_periodic());
    }

    #[test]
    fn hybrid36_numbers() {
        assert_eq!(hybrid36_encode(5, 99_999).as_deref(), Some("99999"));
        assert_eq!(hybrid36_encode(5, 100_000).as_deref(), Some("A0000"));
        assert_eq!(hybrid36_encode(4, 10_000).as_deref(), Some("A000"));
        for value in [1, 99_999, 100_000, 123_456, 43_770_015, 43_770_016, 87_440_031] {
            let text = hybrid36_encode(5, value).unwrap();
            assert_eq!(hybrid36_decode(&text), Some(value), "{text}");
        }
        assert_eq!(hybrid36_encode(5, 87_440_032), None);
    }

    #[test]
    fn rotated_cells_are_written_in_standard_orientation() {
        let lattice = Lattice::new(
            DVec3::new(0.0, 4.0, 0.0),
            DVec3::new(-4.0, 0.0, 0.0),
            DVec3::new(0.0, 0.0, 4.0),
        )
        .unwrap();
        let mut s = Structure::crystal("rotated", lattice);
        let site = s.element_site(Element::O);
        s.push_atom(DVec3::new(0.0, 1.0, 0.0), site);
        let text = write(&[s]).unwrap();
        let again = read(&text, &mut Vec::new()).unwrap().remove(0);
        assert!((again.atoms.positions()[0] - DVec3::new(1.0, 0.0, 0.0)).length() < 1e-9, "{text}");
    }
}
