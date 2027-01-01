//! ORCA's input, `.inp`.

use std::fmt::Write as _;
use std::ops::Range;

use glam::DVec3;
use mergen3d_core::{Element, Structure};

use super::zmatrix::{self, Row};
use super::{
    AtomList, CHARGE, Edits, MULTIPLICITY, charge_and_multiplicity, lines, single, title, zero,
};
use crate::calculation::BOHR;
use crate::text::real;
use crate::{Format, ReadError, WriteError};

/// A line before its comment. (A `#` also ends one.)
fn code(line: &str) -> &str {
    line.split('#').next().unwrap_or("").trim()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Cartesian,
    /// `* int`: three atoms, then three values.
    Internal,
    /// `* gzmt`: pairs of atom and value, as Gaussian has them.
    Pairs,
    /// `* xyzfile`: in another file.
    File,
}

/// The atoms of an input: after a line `* xyz 0 1` up to `*`.
struct Coordinates<'a> {
    kind: Kind,
    charge: &'a str,
    multiplicity: &'a str,
    /// The line that opens the block, and the lines between it and the end.
    header: Range<usize>,
    body: Range<usize>,
    rows: Vec<&'a str>,
}

fn find(text: &str) -> Option<Coordinates<'_>> {
    let mut found: Option<Coordinates> = None;
    for (range, line) in lines(text) {
        let line = code(line);
        if let Some(block) = &mut found {
            if line.starts_with('*') {
                return found;
            }
            block.body.end = range.end;
            if !line.is_empty() {
                block.rows.push(line);
            }
        } else if let Some(rest) = line.strip_prefix('*') {
            let words: Vec<&str> = rest.split_whitespace().collect();
            let [kind, charge, multiplicity, ..] = words[..] else { continue };
            let kind = match kind.to_ascii_lowercase().as_str() {
                "xyz" => Kind::Cartesian,
                "int" | "internal" => Kind::Internal,
                "gzmt" => Kind::Pairs,
                "xyzfile" | "gzmtfile" | "pdbfile" => Kind::File,
                _ => continue,
            };
            found = Some(Coordinates {
                kind,
                charge,
                multiplicity,
                header: range.clone(),
                body: range.end..range.end,
                rows: Vec::new(),
            });
            if kind == Kind::File {
                return found;
            }
        }
    }
    found
}

/// Whether a text looks like an ORCA input.
pub(crate) fn sniff(text: &str) -> bool {
    find(text).is_some()
}

/// Whether a simple keyword (`! … Bohrs`) is given.
fn asks(text: &str, keyword: &str) -> bool {
    text.lines()
        .filter_map(|l| code(l).strip_prefix('!'))
        .any(|l| l.split_whitespace().any(|w| w.eq_ignore_ascii_case(keyword)))
}

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let block = find(text).ok_or_else(|| {
        ReadError::parse("the input has no atoms between `* xyz charge multiplicity` and `*`")
    })?;
    if block.kind == Kind::File {
        let name = code(&text[block.header.clone()]).split_whitespace().nth(4).unwrap_or("");
        return Err(ReadError::parse(format!(
            "the atoms are in another file, {name:?}: open that"
        )));
    }
    let scale = if asks(text, "bohrs") { BOHR } else { 1.0 };
    let (mut kinds, mut positions, mut matrix) = (Vec::new(), Vec::new(), Vec::new());
    let (mut ghosts, mut charges) = (0, 0);
    for (i, row) in block.rows.iter().enumerate() {
        let number = i + 1;
        // `C 0 0 0`, `C(1) 0 0 0` (a fragment), `C : 0 0 0` (only its basis
        // functions), `DA 0 0 0` (nothing), `Q 0.5 0 0 0` (a charge).
        let mut words: Vec<&str> = row.split_whitespace().collect();
        let label = words.remove(0);
        if label.eq_ignore_ascii_case("q") {
            charges += 1;
            continue;
        }
        let ghost = label.ends_with(':') || words.first() == Some(&":");
        if words.first() == Some(&":") {
            words.remove(0);
        }
        let symbol = label.split(['(', ':']).next().unwrap_or("");
        let dummy = ghost || symbol.eq_ignore_ascii_case("da") || symbol.eq_ignore_ascii_case("x");
        let element = if dummy { None } else { Element::from_label(symbol) };
        if element.is_none() && !dummy {
            return Err(ReadError::parse(format!("atom {number}: {label:?} is no element")));
        }
        ghosts += usize::from(ghost);
        // A trailing `$` keeps a coordinate fixed in a scan.
        let value = |w: &&str| real(w.trim_end_matches('$'));
        let values: Vec<f64> = words.iter().map_while(value).collect();
        let short = || ReadError::parse(format!("atom {number} has no position"));
        let atom = |x: f64| (x as usize).wrapping_sub(1).min(usize::MAX - 1);
        match block.kind {
            Kind::Cartesian => {
                let [x, y, z, ..] = values[..] else { return Err(short()) };
                positions.push(DVec3::new(x, y, z) * scale);
            }
            Kind::Internal => {
                let [a, b, c, length, angle, dihedral, ..] = values[..] else {
                    return Err(short());
                };
                let to = [a, b, c].map(atom);
                matrix.push(Row { to, values: [length * scale, angle, dihedral] });
            }
            Kind::Pairs => {
                let mut made = Row::default();
                for (j, pair) in values.as_chunks::<2>().0.iter().take(3).enumerate() {
                    made.to[j] = atom(pair[0]);
                    made.values[j] = pair[1];
                }
                made.values[0] *= scale;
                matrix.push(made);
            }
            Kind::File => {}
        }
        kinds.push(element);
    }
    if !matrix.is_empty() {
        positions = zmatrix::positions(&matrix).map_err(ReadError::parse)?;
    }
    let mut atoms = AtomList::default();
    for (element, at) in kinds.into_iter().zip(positions) {
        if let Some(element) = element {
            atoms.push(element.symbol(), element, at);
        }
    }
    if ghosts > 0 {
        warnings
            .push(format!("{ghosts} ghost atoms (basis functions without atoms) are not shown"));
    }
    if charges > 0 {
        warnings.push(format!("{charges} point charges are not shown"));
    }
    let mut structure = atoms.structure("", None)?;
    structure.info.push((CHARGE.into(), block.charge.to_owned()));
    structure.info.push((MULTIPLICITY.into(), block.multiplicity.to_owned()));
    Ok(vec![structure])
}

/// Writes the structure's atoms (ORCA knows no cell); `original` is an input
/// to keep all but the atoms of.
pub fn write(structures: &[Structure], original: Option<&str>) -> Result<String, WriteError> {
    let structure = single(structures, Format::OrcaInput)?;
    let (charge, multiplicity) = charge_and_multiplicity(structure);
    let text = original.unwrap_or("");
    let block = find(text);
    let scale = if block.is_some() && asks(text, "bohrs") { 1.0 / BOHR } else { 1.0 };
    let mut atoms = String::new();
    for (element, &p) in structure.atoms.elements().iter().zip(structure.atoms.positions()) {
        let p = p * scale;
        let (x, y, z) = (zero(p.x), zero(p.y), zero(p.z));
        let _ = writeln!(atoms, " {:<2} {x:>16.10} {y:>16.10} {z:>16.10}", element.symbol());
    }
    let Some(block) = block else {
        return Ok(format!(
            "# {}\n! B3LYP def2-SVP Opt  # placeholder: the method, the basis set and the task\n\n\
             * xyz {charge} {multiplicity}\n{atoms}*\n",
            title(structure)
        ));
    };
    let mut edits = Edits::default();
    let same_atoms = read(text, &mut Vec::new())
        .is_ok_and(|old| old[0].atoms.elements() == structure.atoms.elements());
    if block.kind != Kind::Cartesian || !same_atoms {
        edits.replace(block.header.clone(), format!("* xyz {charge} {multiplicity}\n"));
    }
    // Another file's atoms had no end.
    let end = if block.kind == Kind::File { "*\n" } else { "" };
    edits.replace(block.body, format!("{atoms}{end}"));
    Ok(edits.apply(text))
}
