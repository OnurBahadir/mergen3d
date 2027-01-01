//! Gaussian's input, `.gjf` or `.com`.

use std::collections::HashMap;
use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Element, Lattice, Structure};

use super::zmatrix::{self, Row};
use super::{
    AtomList, CHARGE, Edits, MULTIPLICITY, charge_and_multiplicity, free, lines, prefix, single,
    title, zero,
};
use crate::text::real;
use crate::{Format, ReadError, WriteError};

/// Where the parts of an input are, as line numbers from 0.
struct Parts {
    /// The title's first line.
    title: usize,
    /// The line of charge and multiplicity.
    charge: usize,
    /// The first line after the atoms, which is blank if there is one.
    end: usize,
}

fn is_route(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

/// Finds the parts of the first job: `%` lines, the route, a blank line, the
/// title, a blank line, the charge and the atoms.
fn parts(lines: &[&str]) -> Option<Parts> {
    let blank = |i: usize| lines.get(i).is_none_or(|l| l.trim().is_empty());
    let code = |l: &&str| !l.trim().is_empty() && !l.trim_start().starts_with(['%', '!']);
    let route = lines.iter().position(code).filter(|&i| is_route(lines[i]))?;
    let title = (route..lines.len()).find(|&i| blank(i))? + 1;
    let charge = (title..lines.len()).find(|&i| blank(i))? + 1;
    let line = lines.get(charge)?;
    let numbers: Option<Vec<i64>> = line
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(|w| w.parse().ok())
        .collect();
    numbers.filter(|n| n.len() >= 2 && n.len() % 2 == 0)?;
    let end = (charge + 1..lines.len()).find(|&i| blank(i)).unwrap_or(lines.len());
    Some(Parts { title, charge, end })
}

/// Whether a text looks like a Gaussian input.
pub(crate) fn sniff(text: &str) -> bool {
    parts(&text.lines().take(256).collect::<Vec<_>>()).is_some()
}

/// The atoms of a molecule specification.
struct Molecule {
    atoms: AtomList,
    vectors: Vec<DVec3>,
    /// Names of the values in it, when they are given after it.
    named: bool,
    ghosts: usize,
}

/// The name of an atom (`C`, `6`, `C12`, `C-CT-0.25(Iso=13)`) and the rest
/// of its line, in which commas are blanks.
fn split_atom(line: &str) -> (&str, String) {
    let line = line.split('!').next().unwrap_or("").trim();
    let mut depth = 0;
    let end = line
        .find(|c: char| {
            depth += i32::from(c == '(') - i32::from(c == ')');
            depth == 0 && (c.is_whitespace() || c == ',')
        })
        .unwrap_or(line.len());
    (&line[..end], line[end..].replace(',', " "))
}

fn atom_element(name: &str) -> Option<Element> {
    let symbol = name.split(['-', '(']).next().unwrap_or("");
    symbol.parse::<u8>().ok().and_then(Element::new).or_else(|| Element::from_label(symbol))
}

/// Values given by name after the molecule: `B1 1.39` or `B1=1.39`.
fn variables(rows: &[&str]) -> Option<HashMap<String, f64>> {
    let rows = rows.iter().map(|l| l.split('!').next().unwrap_or("").trim());
    let headings = ["variables:", "constants:"];
    rows.filter(|l| !l.is_empty() && !headings.contains(&l.to_ascii_lowercase().as_str()))
        .map(|line| {
            let (name, value) = line.split_once(|c: char| c == '=' || c.is_whitespace())?;
            let value = value.trim_start_matches(|c: char| c == '=' || c.is_whitespace());
            let starts = name.starts_with(|c: char| c.is_ascii_alphabetic());
            let value = real(value.split_whitespace().next()?)?;
            starts.then(|| (name.to_ascii_lowercase(), value))
        })
        .collect()
}

fn molecule(
    rows: &[&str],
    values: &HashMap<String, f64>,
    numbered_from: usize,
) -> Result<Molecule, ReadError> {
    let mut made =
        Molecule { atoms: AtomList::default(), vectors: Vec::new(), named: false, ghosts: 0 };
    // Cartesian positions and Z-matrix rows may be mixed by the file, but
    // not here.
    let mut names: Vec<String> = Vec::new();
    let mut matrix: Vec<Row> = Vec::new();
    let mut kinds: Vec<(Option<Element>, bool)> = Vec::new();
    let mut cartesian: Vec<DVec3> = Vec::new();
    for (k, line) in rows.iter().enumerate() {
        let number = numbered_from + k;
        let trimmed = line.trim();
        if trimmed.starts_with('!') || trimmed.is_empty() {
            continue;
        }
        let (name, rest) = split_atom(line);
        let words: Vec<&str> = rest.split_whitespace().collect();
        // A value, or the name of one (with a sign) given after the atoms.
        let mut named = false;
        let mut value = |text: &str| {
            real(text).or_else(|| {
                named = true;
                let (sign, name) = match text.strip_prefix('-') {
                    Some(name) => (-1.0, name),
                    None => (1.0, text.trim_start_matches('+')),
                };
                values.get(&name.to_ascii_lowercase()).map(|v| sign * v)
            })
        };
        let mut place = |from: usize| {
            let xyz = words.get(from..from + 3)?;
            Some(DVec3::new(value(xyz[0])?, value(xyz[1])?, value(xyz[2])?))
        };
        let frozen = words.first().is_some_and(|w| matches!(*w, "-1" | "0")) && words.len() >= 4;
        let whole = words.first().is_some_and(|w| w.parse::<usize>().is_ok_and(|n| n > 0));
        let label = words.first().is_some_and(|w| names.iter().any(|n| n == w));
        let at = if words.is_empty() || whole || label && !frozen {
            None
        } else {
            let at = place(usize::from(frozen));
            Some(at.ok_or_else(|| ReadError::at(number, "the atom's position is not known"))?)
        };
        if name.eq_ignore_ascii_case("tv") {
            made.vectors.extend(at);
            made.named |= named;
            continue;
        }
        let ghost = name.to_ascii_lowercase().contains("-bq") || name.eq_ignore_ascii_case("bq");
        let dummy = ghost || name.eq_ignore_ascii_case("x") || name.eq_ignore_ascii_case("xx");
        let element = if dummy { None } else { atom_element(name) };
        if element.is_none() && !dummy {
            return Err(ReadError::at(number, format!("the element of {name:?} is not known")));
        }
        made.ghosts += usize::from(ghost);
        kinds.push((element, frozen && words[0] == "-1"));
        if let Some(at) = at {
            cartesian.push(at);
        } else {
            let mut row = Row::default();
            for (j, pair) in words.chunks(2).take(3).enumerate() {
                let to = pair[0].parse::<usize>().ok().map(|n| n.wrapping_sub(1));
                let to = to.or_else(|| names.iter().position(|n| n == pair[0]));
                let unknown = || ReadError::at(number, format!("atom {:?} is not known", pair[0]));
                row.to[j] = to.filter(|&t| t < names.len()).ok_or_else(unknown)?;
                let text = pair.get(1).copied().unwrap_or("");
                row.values[j] = value(text).ok_or_else(|| {
                    ReadError::at(number, format!("the value of {text:?} is not given"))
                })?;
            }
            if words.len() == 7 && words[6].trim_start_matches(['+', '-']) != "0" {
                return Err(ReadError::at(
                    number,
                    "a Z-matrix that places an atom by two angles is not read",
                ));
            }
            matrix.push(row);
        }
        names.push(name.to_owned());
        made.named |= named;
    }
    let positions = match (matrix.is_empty(), cartesian.is_empty()) {
        (_, true) => zmatrix::positions(&matrix).map_err(ReadError::parse)?,
        (true, false) => cartesian,
        (false, false) => {
            return Err(ReadError::parse(
                "the atoms are given partly by positions and partly by a Z-matrix",
            ));
        }
    };
    for ((element, frozen), at) in kinds.into_iter().zip(positions) {
        if let Some(element) = element {
            made.atoms.push(element.symbol(), element, at);
            if frozen && let Some(free) = made.atoms.free.last_mut() {
                *free = [false; 3];
            }
        }
    }
    Ok(made)
}

/// The values named after the atoms and the line (from 0) after them.
fn values_after(lines: &[&str], parts: &Parts) -> (HashMap<String, f64>, usize) {
    // `Variables:` may also follow the atoms without a blank line.
    let mut values = HashMap::new();
    let inside = &lines[parts.charge + 1..parts.end];
    if let Some(at) = inside
        .iter()
        .position(|l| matches!(l.trim().to_ascii_lowercase().as_str(), "variables:" | "constants:"))
    {
        values.extend(variables(&inside[at..]).unwrap_or_default());
    }
    let mut end = parts.end;
    while end < lines.len() {
        let next = (end + 1..lines.len()).find(|&i| lines[i].trim().is_empty());
        let section = &lines[end + 1..next.unwrap_or(lines.len()).max(end + 1)];
        match variables(section).filter(|v| !v.is_empty()) {
            Some(found) => values.extend(found),
            None => break,
        }
        end = next.unwrap_or(lines.len());
    }
    (values, end)
}

/// The lines of the atoms, without variables that follow them directly.
fn atom_rows<'a, 'b>(lines: &'b [&'a str], parts: &Parts) -> &'b [&'a str] {
    let rows = &lines[parts.charge + 1..parts.end];
    let headings = ["variables:", "constants:"];
    let end = rows.iter().position(|l| headings.contains(&l.trim().to_ascii_lowercase().as_str()));
    &rows[..end.unwrap_or(rows.len())]
}

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let lines: Vec<&str> = text.lines().collect();
    let parts = parts(&lines).ok_or_else(|| {
        ReadError::parse(
            "a Gaussian input has a route (#…), a title, the charge and multiplicity, and atoms, \
             with blank lines between them",
        )
    })?;
    let (values, _) = values_after(&lines, &parts);
    let made = molecule(atom_rows(&lines, &parts), &values, parts.charge + 2)?;
    if made.atoms.len() == 0 {
        return Err(ReadError::parse(
            "the input lists no atoms: it takes them from a checkpoint file",
        ));
    }
    let lattice = match made.vectors[..] {
        [] => None,
        [a, b, c] => Some(Lattice::new(a, b, c).map_err(|e| ReadError::parse(e.to_string()))?),
        _ => {
            warnings.push("translation vectors along one or two directions are not shown".into());
            None
        }
    };
    if made.ghosts > 0 {
        warnings.push(format!(
            "{} ghost atoms (basis functions without atoms) are not shown",
            made.ghosts
        ));
    }
    let mut structure = made.atoms.structure(lines[parts.title].trim(), lattice)?;
    let mut numbers = lines[parts.charge].split(|c: char| c.is_whitespace() || c == ',');
    let mut next = || numbers.by_ref().find(|w| !w.is_empty()).unwrap_or("").to_owned();
    structure.info.push((CHARGE.into(), next()));
    structure.info.push((MULTIPLICITY.into(), next()));
    Ok(vec![structure])
}

/// The atoms as the lines of a molecule specification.
fn atom_lines(structure: &Structure) -> String {
    let elements = structure.atoms.elements();
    let fixed = (0..elements.len()).any(|i| free(structure, i) == [false; 3]);
    let mut out = String::new();
    for (i, (element, p)) in elements.iter().zip(structure.atoms.positions()).enumerate() {
        let _ = write!(out, " {:<2}", element.symbol());
        if fixed {
            out.push_str(if free(structure, i) == [false; 3] { "  -1" } else { "   0" });
        }
        let _ = writeln!(out, " {:>16.10} {:>16.10} {:>16.10}", zero(p.x), zero(p.y), zero(p.z));
    }
    if let Some(lattice) = structure.lattice {
        for v in lattice.vectors() {
            out.push_str(if fixed { " Tv   0" } else { " Tv" });
            let _ =
                writeln!(out, " {:>16.10} {:>16.10} {:>16.10}", zero(v.x), zero(v.y), zero(v.z));
        }
    }
    out
}

/// Writes the structure; `original` is an input to keep all but the atoms
/// of.
pub fn write(structures: &[Structure], original: Option<&str>) -> Result<String, WriteError> {
    let structure = single(structures, Format::GaussianInput)?;
    let (charge, multiplicity) = charge_and_multiplicity(structure);
    let atoms = atom_lines(structure);
    let text = original.unwrap_or("");
    let ranges = lines(text);
    let old: Vec<&str> = ranges.iter().map(|(_, l)| *l).collect();
    let Some(parts) = parts(&old) else {
        let mut out = format!("%chk={}.chk\n", prefix(structure));
        out.push_str("! placeholder: the method, the basis set and what to calculate\n");
        out.push_str("#p B3LYP/6-31G(d) opt\n\n");
        let _ = write!(out, "{}\n\n{charge} {multiplicity}\n{atoms}\n", title(structure));
        return Ok(out);
    };
    let (values, after) = values_after(&old, &parts);
    let made = molecule(atom_rows(&old, &parts), &values, 1);
    let same_atoms = made.as_ref().is_ok_and(|m| m.atoms.elements == structure.atoms.elements());
    // Values named after the atoms go with them.
    let end = if made.is_ok_and(|m| m.named) { after } else { parts.end };
    let place = |line: usize| ranges.get(line).map_or(text.len(), |(range, _)| range.start);
    let mut edits = Edits::default();
    edits.replace(place(parts.charge + 1)..place(end), atoms);
    if end >= old.len() {
        edits.insert(text.len(), "\n");
    }
    if !same_atoms && structure.info.iter().any(|(k, _)| k == CHARGE) {
        // The electrons changed: a multiplicity they allow.
        let numbers = old[parts.charge].split_whitespace().count();
        if numbers == 2 {
            let (range, line) = &ranges[parts.charge];
            edits
                .replace(range.start..range.start + line.len(), format!("{charge} {multiplicity}"));
        }
    }
    if !same_atoms {
        // A list of bonds (`geom=connectivity`) numbers the atoms that were
        // there.
        let route = (0..parts.title).filter(|&i| is_route(old[i]) || i > 0);
        for i in route {
            let lower = old[i].to_ascii_lowercase();
            if let Some(at) = lower.find("geom=connectivity") {
                let start = ranges[i].0.start + at;
                edits.replace(start..start + "geom=connectivity".len(), "");
                let section = end + 1;
                let stop = (section..old.len()).find(|&k| old[k].trim().is_empty());
                edits.replace(place(section)..place(stop.map_or(old.len(), |s| s + 1)), "");
            }
        }
    }
    Ok(edits.apply(text))
}
