//! MDL Molfile and SD files (V2000 and V3000 connection tables).

use std::collections::HashMap;
use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Bond, BondOrder, Column, ColumnData, Element, Structure};

use crate::columns::FORMAL_CHARGE;
use crate::text::{ElementSites, SpeciesCache, field, one_line, real};
use crate::{ReadError, WriteError};

/// Every record up to `$$$$` becomes a molecule; SD data items go to `info`.
pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let mut records: Vec<(usize, Vec<&str>)> = vec![(1, Vec::new())];
    for (i, line) in text.lines().enumerate() {
        if line.trim_end() == "$$$$" {
            records.push((i + 2, Vec::new()));
        } else {
            records.last_mut().expect("never empty").1.push(line);
        }
    }
    let mut species = SpeciesCache::default();
    let mut unknown = 0;
    let mut out = Vec::new();
    for (first_line, lines) in records {
        if lines.iter().all(|l| l.trim().is_empty()) {
            continue;
        }
        out.push(record(&lines, first_line, &mut species, &mut unknown)?);
    }
    if out.is_empty() {
        return Err(ReadError::parse("the file holds no molecules"));
    }
    if unknown > 0 {
        warnings
            .push(format!("{unknown} atoms with an unknown or query symbol are shown as dummies"));
    }
    Ok(out)
}

/// What a connection table holds before it becomes a structure.
#[derive(Default)]
struct Table {
    positions: Vec<DVec3>,
    elements: Vec<Element>,
    charges: Vec<i64>,
    bonds: Vec<Bond>,
}

fn record(
    lines: &[&str],
    first_line: usize,
    species: &mut SpeciesCache,
    unknown: &mut usize,
) -> Result<Structure, ReadError> {
    let at = |i: usize, message: String| ReadError::at(first_line + i, message);
    if lines.len() < 4 {
        return Err(at(lines.len(), "a molfile needs three header lines and a counts line".into()));
    }
    let counts = lines[3];
    let mut element = |symbol: &str| {
        species.get(symbol, Element::from_symbol).unwrap_or_else(|| {
            *unknown += 1;
            Element::DUMMY
        })
    };
    let (table, end) = if counts.contains("V3000") {
        v3000(lines, first_line, &mut element)?
    } else {
        v2000(lines, first_line, &mut element)?
    };

    let mut s = Structure::molecule(lines[0].trim());
    let mut sites = ElementSites::default();
    for (&position, &element) in table.positions.iter().zip(&table.elements) {
        let site = sites.get(&mut s, element, 1.0);
        s.push_atom(position, site);
    }
    s.bonds = table.bonds;
    if table.charges.iter().any(|&c| c != 0) {
        s.columns.push(Column {
            name: FORMAL_CHARGE.into(),
            data: ColumnData::Integer { width: 1, values: table.charges },
        });
    }
    s.info = data_items(&lines[end..]);
    Ok(s)
}

/// Fixed columns; returns the table and the index of the line after `M  END`.
fn v2000(
    lines: &[&str],
    first_line: usize,
    element: &mut impl FnMut(&str) -> Element,
) -> Result<(Table, usize), ReadError> {
    let at = |i: usize, message: &str| ReadError::at(first_line + i, message);
    let counts = lines[3];
    let atoms: usize =
        field(counts, 0..3).parse().map_err(|_| at(3, "the atom count cannot be read"))?;
    let bonds: usize =
        field(counts, 3..6).parse().map_err(|_| at(3, "the bond count cannot be read"))?;
    if lines.len() < 4 + atoms + bonds {
        return Err(at(lines.len(), "the file ends inside the connection table"));
    }

    let mut table = Table::default();
    for (i, line) in lines[4..4 + atoms].iter().enumerate() {
        let fixed = (|| {
            let xyz = DVec3::new(
                real(field(line, 0..10))?,
                real(field(line, 10..20))?,
                real(field(line, 20..30))?,
            );
            Some((xyz, field(line, 31..34), field(line, 36..39)))
        })();
        // Some programs drift off the fixed columns; whitespace still works.
        let (xyz, symbol, charge_code) = match fixed {
            Some(found) => found,
            None => {
                let t: Vec<&str> = line.split_whitespace().collect();
                let xyz =
                    (|| Some(DVec3::new(real(t.first()?)?, real(t.get(1)?)?, real(t.get(2)?)?)))()
                        .ok_or_else(|| at(4 + i, "the atom coordinates cannot be read"))?;
                (xyz, t.get(3).copied().unwrap_or(""), t.get(5).copied().unwrap_or("0"))
            }
        };
        table.positions.push(xyz);
        table.elements.push(element(symbol));
        let charge = match charge_code.parse::<i64>().unwrap_or(0) {
            code @ 1..=3 => 4 - code,
            code @ 5..=7 => 4 - code,
            _ => 0,
        };
        table.charges.push(charge);
    }
    for (i, line) in lines[4 + atoms..4 + atoms + bonds].iter().enumerate() {
        let number = |range| field(line, range).parse::<u32>().ok();
        let (Some(a), Some(b), Some(kind)) = (number(0..3), number(3..6), number(6..9)) else {
            return Err(at(4 + atoms + i, "the bond line cannot be read"));
        };
        if a == 0 || b == 0 || a as usize > atoms || b as usize > atoms {
            return Err(at(4 + atoms + i, "the bond names an atom that does not exist"));
        }
        table.bonds.push(Bond { a: a - 1, b: b - 1, order: BondOrder::from_mol_code(kind as u8) });
    }

    let mut end = lines.len();
    let mut charges_listed = false;
    for (i, line) in lines.iter().enumerate().skip(4 + atoms + bonds) {
        if line.starts_with("M  END") {
            end = i + 1;
            break;
        }
        if let Some(rest) = line.strip_prefix("M  CHG") {
            // A charge property line replaces every charge of the atom block.
            if !charges_listed {
                table.charges.iter_mut().for_each(|c| *c = 0);
                charges_listed = true;
            }
            let values: Vec<i64> = rest.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            for &[atom, value] in values.get(1..).unwrap_or_default().as_chunks::<2>().0 {
                if let Some(charge) =
                    usize::try_from(atom - 1).ok().and_then(|a| table.charges.get_mut(a))
                {
                    *charge = value;
                }
            }
        }
    }
    Ok((table, end))
}

/// `M  V30` lines (with `-` continuations); returns the table and the index
/// of the line after `M  END`.
fn v3000(
    lines: &[&str],
    first_line: usize,
    element: &mut impl FnMut(&str) -> Element,
) -> Result<(Table, usize), ReadError> {
    let mut statements: Vec<(usize, String)> = Vec::new();
    let mut end = lines.len();
    let mut pending: Option<(usize, String)> = None;
    for (i, line) in lines.iter().enumerate().skip(4) {
        if line.starts_with("M  END") {
            end = i + 1;
            break;
        }
        let Some(body) = line.strip_prefix("M  V30 ") else { continue };
        let (start, mut text) = pending.take().unwrap_or((i, String::new()));
        match body.trim_end().strip_suffix('-') {
            Some(head) => {
                text.push_str(head);
                pending = Some((start, text));
            }
            None => {
                text.push_str(body.trim_end());
                statements.push((start, text));
            }
        }
    }

    let mut table = Table::default();
    let mut index_of: HashMap<u32, u32> = HashMap::new();
    let mut block = "";
    for (i, statement) in &statements {
        let at = |message: &str| ReadError::at(first_line + i, message);
        let tokens = v3000_tokens(statement);
        match tokens.first().map(String::as_str) {
            Some("BEGIN") => {
                block = match tokens.get(1).map(String::as_str) {
                    Some("ATOM") => "atom",
                    Some("BOND") => "bond",
                    _ => "",
                };
                continue;
            }
            Some("END") => {
                block = "";
                continue;
            }
            _ => {}
        }
        match block {
            "atom" => {
                let index: u32 = tokens
                    .first()
                    .and_then(|t| t.parse().ok())
                    .ok_or_else(|| at("bad atom index"))?;
                let number = |k: usize| tokens.get(k).and_then(|t| real(t));
                let (Some(x), Some(y), Some(z)) = (number(2), number(3), number(4)) else {
                    return Err(at("the atom coordinates cannot be read"));
                };
                index_of.insert(index, table.positions.len() as u32);
                table.positions.push(DVec3::new(x, y, z));
                table.elements.push(element(tokens.get(1).map_or("", String::as_str)));
                let charge =
                    tokens.iter().find_map(|t| t.strip_prefix("CHG=")).and_then(|v| v.parse().ok());
                table.charges.push(charge.unwrap_or(0));
            }
            "bond" => {
                let number = |k: usize| tokens.get(k).and_then(|t| t.parse::<u32>().ok());
                let (Some(kind), Some(a), Some(b)) = (number(1), number(2), number(3)) else {
                    return Err(at("the bond cannot be read"));
                };
                let (Some(&a), Some(&b)) = (index_of.get(&a), index_of.get(&b)) else {
                    return Err(at("the bond names an atom that does not exist"));
                };
                table.bonds.push(Bond { a, b, order: BondOrder::from_mol_code(kind as u8) });
            }
            _ => {}
        }
    }
    Ok((table, end))
}

/// Splits a V3000 statement at spaces, keeping `"quoted text"` and
/// `(parenthesized lists)` whole.
fn v3000_tokens(statement: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut depth) = (false, 0_u32);
    for c in statement.chars() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => {
                depth += 1;
                current.push(c);
            }
            ')' if !quoted => {
                depth = depth.saturating_sub(1);
                current.push(c);
            }
            c if c.is_whitespace() && !quoted && depth == 0 => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// `> <name>` header lines followed by value lines up to a blank line.
fn data_items(lines: &[&str]) -> Vec<(String, String)> {
    let mut items = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if !line.starts_with('>') {
            continue;
        }
        let name = match (line.find('<'), line.rfind('>')) {
            (Some(open), Some(close)) if close > open => line[open + 1..close].to_owned(),
            _ => continue,
        };
        let mut value = Vec::new();
        while i < lines.len() && !lines[i].trim().is_empty() {
            value.push(lines[i]);
            i += 1;
        }
        items.push((name, value.join("\n")));
    }
    items
}

/// Writes an SD file: one record per structure, V2000 unless the molecule
/// is too large for its fixed columns.
pub fn write(structures: &[Structure]) -> Result<String, WriteError> {
    let mut out = String::new();
    for s in structures {
        let _ = writeln!(out, "{}", one_line(&s.title));
        out.push_str("  MERGEN3D          3D\n\n");
        let charges = match s.column(FORMAL_CHARGE).map(|c| &c.data) {
            Some(ColumnData::Integer { width: 1, values }) => Some(values.as_slice()),
            _ => None,
        };
        let fits = s.atoms.len() <= 999
            && s.bonds.len() <= 999
            && s.atoms.positions().iter().all(|p| p.to_array().iter().all(|x| x.abs() < 99_999.0));
        if fits {
            v2000_text(&mut out, s, charges);
        } else {
            v3000_text(&mut out, s, charges);
        }
        out.push_str("M  END\n");
        for (key, value) in &s.info {
            if key.is_empty() || key.starts_with('_') || key.contains(['<', '>']) {
                continue;
            }
            let value: Vec<&str> = value.lines().filter(|l| !l.trim().is_empty()).collect();
            let _ = writeln!(out, "> <{key}>\n{}\n", value.join("\n"));
        }
        out.push_str("$$$$\n");
    }
    Ok(out)
}

fn v2000_text(out: &mut String, s: &Structure, charges: Option<&[i64]>) {
    let atoms = &s.atoms;
    let _ =
        writeln!(out, "{:>3}{:>3}  0  0  0  0  0  0  0  0999 V2000", atoms.len(), s.bonds.len());
    for (i, p) in atoms.positions().iter().enumerate() {
        let code = match charges.map_or(0, |c| c[i]) {
            q @ -3..=3 if q != 0 => 4 - q,
            _ => 0,
        };
        let _ = writeln!(
            out,
            "{:>10.4}{:>10.4}{:>10.4} {:<3} 0{code:>3}  0  0  0  0  0  0  0  0  0  0",
            p.x,
            p.y,
            p.z,
            atoms.elements()[i].symbol()
        );
    }
    for bond in &s.bonds {
        let _ = writeln!(out, "{:>3}{:>3}{:>3}  0", bond.a + 1, bond.b + 1, bond.order.mol_code());
    }
    let charged: Vec<(usize, i64)> = charges
        .map(|c| c.iter().copied().enumerate().filter(|&(_, q)| q != 0).collect())
        .unwrap_or_default();
    for chunk in charged.chunks(8) {
        let _ = write!(out, "M  CHG{:>3}", chunk.len());
        for &(atom, q) in chunk {
            let _ = write!(out, " {:>3} {q:>3}", atom + 1);
        }
        out.push('\n');
    }
}

fn v3000_text(out: &mut String, s: &Structure, charges: Option<&[i64]>) {
    let atoms = &s.atoms;
    out.push_str("  0  0  0     0  0            999 V3000\n");
    out.push_str("M  V30 BEGIN CTAB\n");
    let _ = writeln!(out, "M  V30 COUNTS {} {} 0 0 0", atoms.len(), s.bonds.len());
    out.push_str("M  V30 BEGIN ATOM\n");
    for (i, p) in atoms.positions().iter().enumerate() {
        let _ = write!(
            out,
            "M  V30 {} {} {:.4} {:.4} {:.4} 0",
            i + 1,
            atoms.elements()[i].symbol(),
            p.x,
            p.y,
            p.z
        );
        match charges.map_or(0, |c| c[i]) {
            0 => out.push('\n'),
            q => {
                let _ = writeln!(out, " CHG={q}");
            }
        }
    }
    out.push_str("M  V30 END ATOM\n");
    if !s.bonds.is_empty() {
        out.push_str("M  V30 BEGIN BOND\n");
        for (i, bond) in s.bonds.iter().enumerate() {
            let _ = writeln!(
                out,
                "M  V30 {} {} {} {}",
                i + 1,
                bond.order.mol_code(),
                bond.a + 1,
                bond.b + 1
            );
        }
        out.push_str("M  V30 END BOND\n");
    }
    out.push_str("M  V30 END CTAB\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACETATE: &str = "\
acetate
  test      2D

  4  3  0  0  0  0  0  0  0  0999 V2000
    0.0000    0.0000    0.0000 C   0  0  0  0  0  0  0  0  0  0  0  0
    1.5000    0.0000    0.0000 C   0  0  0  0  0  0  0  0  0  0  0  0
    2.2500    1.2990    0.0000 O   0  0  0  0  0  0  0  0  0  0  0  0
    2.2500   -1.2990    0.0000 O   0  5  0  0  0  0  0  0  0  0  0  0
  1  2  1  0
  2  3  2  0
  2  4  1  0
M  END
> <SMILES>
CC(=O)[O-]

> <note>
first line
second line

$$$$
water
  test

  3  2  0  0  0  0  0  0  0  0999 V2000
    0.0000    0.0000    0.0000 O   0  0
    0.9600    0.0000    0.0000 H   0  0
   -0.2400    0.9300    0.0000 H   0  0
  1  2  1  0
  1  3  1  0
M  CHG  1   1  -1
M  END
$$$$
";

    #[test]
    fn sd_records_bonds_charges_and_data() {
        let molecules = read(ACETATE, &mut Vec::new()).unwrap();
        assert_eq!(molecules.len(), 2);
        let acetate = &molecules[0];
        assert_eq!(acetate.title, "acetate");
        assert_eq!(acetate.formula(), "C2O2");
        assert_eq!(acetate.bonds[1], Bond { a: 1, b: 2, order: BondOrder::Double });
        assert_eq!(
            acetate.column(FORMAL_CHARGE).unwrap().data,
            ColumnData::Integer { width: 1, values: vec![0, 0, 0, -1] }
        );
        assert_eq!(acetate.info[0], ("SMILES".into(), "CC(=O)[O-]".into()));
        assert_eq!(acetate.info[1].1, "first line\nsecond line");
        let Some(ColumnData::Integer { values, .. }) =
            molecules[1].column(FORMAL_CHARGE).map(|c| &c.data)
        else {
            panic!()
        };
        assert_eq!(values, &[-1, 0, 0]);
    }

    #[test]
    fn written_sd_reads_back() {
        let original = read(ACETATE, &mut Vec::new()).unwrap();
        let text = write(&original).unwrap();
        let again = read(&text, &mut Vec::new()).unwrap();
        for (a, b) in original.iter().zip(&again) {
            assert_eq!(a.title, b.title);
            assert_eq!(a.bonds, b.bonds);
            assert_eq!(a.columns, b.columns, "{text}");
            assert_eq!(a.info, b.info);
            assert_eq!(a.atoms.positions(), b.atoms.positions());
        }
    }

    #[test]
    fn v3000_reads_and_large_molecules_write_it() {
        let text = "\
ethene
  test

  0  0  0     0  0            999 V3000
M  V30 BEGIN CTAB
M  V30 COUNTS 2 1 0 0 0
M  V30 BEGIN ATOM
M  V30 1 C 0 0 0 0
M  V30 2 C 1.33 0 -
M  V30 0 0 CHG=1
M  V30 END ATOM
M  V30 BEGIN BOND
M  V30 1 2 1 2
M  V30 END BOND
M  V30 END CTAB
M  END
";
        let s = read(text, &mut Vec::new()).unwrap().remove(0);
        assert_eq!(s.atoms.len(), 2);
        assert_eq!(s.atoms.positions()[1].x, 1.33);
        assert_eq!(s.bonds[0].order, BondOrder::Double);
        assert_eq!(
            s.column(FORMAL_CHARGE).unwrap().data,
            ColumnData::Integer { width: 1, values: vec![0, 1] }
        );

        let mut big = Structure::molecule("chain");
        let carbon = big.element_site(Element::C);
        for i in 0..1200 {
            big.push_atom(DVec3::new(f64::from(i) * 1.5, 0.0, 0.0), carbon);
        }
        big.bonds = (0..1199).map(|i| Bond { a: i, b: i + 1, order: BondOrder::Single }).collect();
        let written = write(&[big]).unwrap();
        assert!(written.contains("V3000"));
        let again = read(&written, &mut Vec::new()).unwrap().remove(0);
        assert_eq!(again.atoms.len(), 1200);
        assert_eq!(again.bonds.len(), 1199);
    }
}
