//! CASTEP's `.cell` file.

use std::fmt::Write as _;
use std::ops::Range;

use glam::DVec3;
use mergen3d_core::{Element, Lattice, LatticeParameters, Structure};

use super::{AtomList, Edits, free, lines, moment, same_cell, single, species, title, zero};
use crate::calculation::BOHR;
use crate::text::real;
use crate::{Format, ReadError, WriteError};

/// A line before its comment.
fn code(line: &str) -> &str {
    line.split(['!', '#', ';']).next().unwrap_or("").trim()
}

/// The name of a `%BLOCK`, uppercase.
fn block_name(line: &str) -> Option<String> {
    let mut words = code(line).split_whitespace();
    let starts = words.next()?.eq_ignore_ascii_case("%block");
    words.next().filter(|_| starts).map(|n| n.replace('_', "").to_ascii_uppercase())
}

/// Whether a text looks like a `.cell` file.
pub(crate) fn sniff(text: &str) -> bool {
    text.lines()
        .filter_map(block_name)
        .any(|n| n.starts_with("LATTICE") || n.starts_with("POSITIONS"))
}

struct Block<'a> {
    /// Uppercase, without underscores (which CASTEP ignores).
    name: String,
    /// From `%BLOCK` to the end of the `%ENDBLOCK` line.
    range: Range<usize>,
    /// The lines between them, without comments.
    rows: Vec<&'a str>,
}

fn blocks(text: &str) -> Vec<Block<'_>> {
    let mut out: Vec<Block> = Vec::new();
    let mut open = false;
    for (range, line) in lines(text) {
        if let Some(name) = block_name(line) {
            out.push(Block { name, range, rows: Vec::new() });
            open = true;
        } else if let Some(block) = out.last_mut().filter(|_| open) {
            block.range.end = range.end;
            let line = code(line);
            if line.to_ascii_lowercase().starts_with("%endblock") {
                open = false;
            } else if !line.is_empty() {
                block.rows.push(line);
            }
        }
    }
    out
}

/// The unit on a block's first line, in Å, and the rows after it.
fn unit<'a, 'b>(rows: &'b [&'a str]) -> Result<(f64, &'b [&'a str]), ReadError> {
    let Some((first, rest)) = rows.split_first() else { return Ok((1.0, rows)) };
    if first.split_whitespace().count() != 1 || real(first).is_some() {
        return Ok((1.0, rows));
    }
    let scale = match first.to_ascii_lowercase().as_str() {
        "ang" => 1.0,
        "bohr" | "a0" => BOHR,
        "nm" => 10.0,
        "pm" => 0.01,
        "cm" => 1e8,
        "m" => 1e10,
        other => {
            return Err(ReadError::parse(format!("the length unit {other:?} is not known")));
        }
    };
    Ok((scale, rest))
}

fn three(row: &str) -> Option<DVec3> {
    let mut x = row.split_whitespace().map(real);
    Some(DVec3::new(x.next()??, x.next()??, x.next()??))
}

fn lattice(blocks: &[Block]) -> Result<Lattice, ReadError> {
    let find = |name: &str| blocks.iter().find(|b| b.name == name);
    let short = || ReadError::parse("the cell block needs its numbers in rows of three");
    let flat = |e: mergen3d_core::LatticeError| ReadError::parse(e.to_string());
    if let Some(block) = find("LATTICECART") {
        let (scale, rows) = unit(&block.rows)?;
        let vector = |i: usize| rows.get(i).and_then(|r| three(r)).map(|v| v * scale);
        let (Some(a), Some(b), Some(c)) = (vector(0), vector(1), vector(2)) else {
            return Err(short());
        };
        return Lattice::new(a, b, c).map_err(flat);
    }
    let block = find("LATTICEABC")
        .ok_or_else(|| ReadError::parse("the file has no LATTICE_CART or LATTICE_ABC block"))?;
    let (scale, rows) = unit(&block.rows)?;
    let (Some(lengths), Some(angles)) =
        (rows.first().and_then(|r| three(r)), rows.get(1).and_then(|r| three(r)))
    else {
        return Err(short());
    };
    Lattice::from_parameters(LatticeParameters {
        a: lengths.x * scale,
        b: lengths.y * scale,
        c: lengths.z * scale,
        alpha: angles.x,
        beta: angles.y,
        gamma: angles.z,
    })
    .map_err(flat)
}

/// A species as the file writes it, an atomic number or a symbol that more
/// may follow (`Fe:up`, `Fe1`), and its element.
fn element(word: &str) -> Option<Element> {
    if let Ok(number) = word.parse() {
        return Element::new(number);
    }
    let letters = word.bytes().take_while(u8::is_ascii_alphabetic).count().min(2);
    // Any capitalization is allowed.
    (1..=letters).rev().find_map(|n| {
        let (first, rest) = word[..n].split_at(1);
        Element::from_symbol(&(first.to_ascii_uppercase() + &rest.to_ascii_lowercase()))
    })
}

/// The name of a species: as the file writes it, or the symbol for a number.
fn species_name(word: &str, element: Element) -> &str {
    if word.parse::<u8>().is_ok() || word.eq_ignore_ascii_case(element.symbol()) {
        element.symbol()
    } else {
        word
    }
}

/// A species name: the element, and what tells apart atoms of it.
fn name(symbol: &str, rest: &str) -> String {
    if rest.is_empty() { symbol.to_owned() } else { format!("{symbol}:{rest}") }
}

/// The value after `name` in a row's extras: `SPIN= 2.0`, `SPIN=2.0`.
fn extra<'a>(row: &'a str, name: &str) -> Option<&'a str> {
    let at = row.to_ascii_uppercase().find(name)? + name.len();
    let value = row[at..].trim_start().strip_prefix(['=', ':'])?.trim_start();
    value.split(|c: char| c.is_whitespace() || c == ',').next()
}

/// Which of the atoms, whose species are `names`, a row of constraints
/// means by a species and numbers among its atoms (from 1; none: all).
fn meant(names: &[String], word: &str, numbers: &[usize]) -> Option<Vec<usize>> {
    let word = species_name(word, element(word)?);
    let of_species = (0..names.len()).filter(|&i| names[i].eq_ignore_ascii_case(word));
    let of_species: Vec<usize> = of_species.collect();
    if numbers.is_empty() {
        return Some(of_species);
    }
    numbers.iter().map(|n| of_species.get(n.wrapping_sub(1)).copied()).collect()
}

/// Which directions the atoms may move along, or `None` when the
/// constraints are of other kinds as well.
fn constrained(block: &Block, names: &[String]) -> Option<Vec<[bool; 3]>> {
    let mut free = vec![[true; 3]; names.len()];
    let mut seen: Vec<&str> = Vec::new();
    for row in &block.rows {
        let words: Vec<&str> = row.split_whitespace().collect();
        if words[0].eq_ignore_ascii_case("fix:") || words[0].eq_ignore_ascii_case("unfix:") {
            short_form(row, names, &mut free)?;
            continue;
        }
        // Rows of one constraint share its number.
        let [number, species, atom, x, y, z] = words[..] else { return None };
        if seen.contains(&number) {
            return None;
        }
        seen.push(number);
        let along = [real(x)?, real(y)?, real(z)?];
        let mut axes = (0..3).filter(|&k| along[k] != 0.0);
        let (Some(axis), None) = (axes.next(), axes.next()) else { return None };
        for i in meant(names, species, &[atom.parse().ok()?])? {
            free[i][axis] = false;
        }
    }
    Some(free)
}

/// `fix: all unfix: H`, `fix: C 1`, `fix: C{1,3,5-10}`.
fn short_form(row: &str, names: &[String], free: &mut [[bool; 3]]) -> Option<()> {
    let row = row.replace('{', " { ").replace('}', " } ").replace(',', " ");
    let mut words = row.split_whitespace().peekable();
    let mut to = true;
    while let Some(word) = words.next() {
        match word.to_ascii_lowercase().as_str() {
            "fix:" => to = false,
            "unfix:" => to = true,
            "all" => free.fill([to; 3]),
            _ => {
                let mut numbers = Vec::new();
                while let Some(next) = words.next_if(|w| {
                    w.starts_with(|c: char| c.is_ascii_digit() || c == '{' || c == '}')
                }) {
                    if let Some((from, to)) = next.split_once('-') {
                        numbers.extend(from.parse::<usize>().ok()?..=to.parse().ok()?);
                    } else if next != "{" && next != "}" {
                        numbers.push(next.parse().ok()?);
                    }
                    if numbers.len() > names.len() {
                        return None;
                    }
                }
                for i in meant(names, word, &numbers)? {
                    free[i] = [to; 3];
                }
            }
        }
    }
    Some(())
}

/// Lines `KEY value` or `KEY : value` outside blocks, as the key without
/// underscores and the value.
fn keyword(line: &str) -> Option<(String, String)> {
    let line = code(line);
    let end = line.find(|c: char| c.is_whitespace() || c == ':' || c == '=').unwrap_or(line.len());
    let key = line[..end].replace('_', "").to_ascii_uppercase();
    let value = line[end..].trim_start_matches([' ', '\t', ':', '=']).trim();
    (!key.is_empty() && !key.starts_with('%')).then(|| (key, value.to_ascii_lowercase()))
}

pub fn read(text: &str, _warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let blocks = blocks(text);
    let lattice = lattice(&blocks)?;
    let positions = blocks.iter().find(|b| matches!(&*b.name, "POSITIONSFRAC" | "POSITIONSABS"));
    let positions = positions
        .ok_or_else(|| ReadError::parse("the file has no POSITIONS_FRAC or POSITIONS_ABS block"))?;
    let absolute = positions.name == "POSITIONSABS";
    let (scale, rows) = if absolute { unit(&positions.rows)? } else { (1.0, &positions.rows[..]) };
    let mut atoms = AtomList::default();
    for row in rows {
        let (word, rest) = row.split_once(char::is_whitespace).unwrap_or((row, ""));
        let element = element(word).ok_or_else(|| {
            ReadError::parse(format!("the element of species {word:?} is not known"))
        })?;
        let at = three(rest)
            .ok_or_else(|| ReadError::parse(format!("atom {} has no position", atoms.len() + 1)))?;
        let label = species_name(word, element);
        atoms.push(label, element, if absolute { at * scale } else { lattice.to_cartesian(at) });
        let last = atoms.len() - 1;
        if let Some(spin) = extra(rest, "SPIN").and_then(real) {
            atoms.moments[last] = spin;
        }
        // `MIXTURE:( 1 0.667 )`: the mixture's number and the atom's share.
        if let Some(at) = rest.to_ascii_uppercase().find("MIXTURE") {
            let inside = rest[at..].split(['(', ')']).nth(1).unwrap_or("");
            if let Some(share) = inside.split_whitespace().nth(1).and_then(real) {
                atoms.occupancies[last] = share;
            }
        }
    }
    if let Some(block) = blocks.iter().find(|b| b.name == "IONICCONSTRAINTS")
        && let Some(free) = constrained(block, &atoms.labels)
    {
        atoms.free = free;
    }
    let all = text.lines().filter_map(keyword);
    if all.into_iter().any(|(k, v)| k == "FIXALLIONS" && v.starts_with('t')) {
        atoms.free.fill([false; 3]);
    }
    Ok(vec![atoms.structure("", Some(lattice))?])
}

fn cell_block(lattice: &Lattice) -> String {
    let mut out = "%BLOCK LATTICE_CART\nang\n".to_owned();
    for v in lattice.vectors() {
        let _ = writeln!(out, "  {:>16.10} {:>16.10} {:>16.10}", zero(v.x), zero(v.y), zero(v.z));
    }
    out.push_str("%ENDBLOCK LATTICE_CART\n");
    out
}

fn positions_block(structure: &Structure, lattice: &Lattice, names: &[String]) -> String {
    let mut out = "%BLOCK POSITIONS_FRAC\n".to_owned();
    for (i, (name, &at)) in names.iter().zip(structure.atoms.positions()).enumerate() {
        let p = lattice.to_fractional(at);
        let (x, y, z) = (zero(p.x), zero(p.y), zero(p.z));
        let _ = write!(out, "  {name:<4} {x:>16.10} {y:>16.10} {z:>16.10}");
        if let Some(moment) = moment(structure, i).filter(|m| *m != 0.0) {
            let _ = write!(out, "  SPIN= {moment}");
        }
        out.push('\n');
    }
    out.push_str("%ENDBLOCK POSITIONS_FRAC\n");
    out
}

/// The fixed directions as constraints; empty when all atoms may move.
fn constraints_block(structure: &Structure, names: &[String]) -> String {
    let mut rows = String::new();
    let mut count = 0;
    for (i, name) in names.iter().enumerate() {
        let number = names[..=i].iter().filter(|n| *n == name).count();
        for (axis, _) in free(structure, i).iter().enumerate().filter(|(_, free)| !**free) {
            count += 1;
            let along = [0, 1, 2].map(|k| u8::from(k == axis));
            let [x, y, z] = along;
            let _ = writeln!(rows, "  {count:>4}  {name:<4} {number:>4}  {x} {y} {z}");
        }
    }
    if rows.is_empty() {
        return rows;
    }
    format!("%BLOCK IONIC_CONSTRAINTS\n{rows}%ENDBLOCK IONIC_CONSTRAINTS\n")
}

/// Writes the structure; `original` is a file to keep all but the structure
/// of.
pub fn write(structures: &[Structure], original: Option<&str>) -> Result<String, WriteError> {
    let structure = single(structures, Format::CastepCell)?;
    let lattice = structure.lattice.ok_or(WriteError::NeedsLattice("A .cell file"))?;
    let Some(text) = original.filter(|t| sniff(t)) else {
        let names = species(structure, &[], name);
        let mut out = format!("! {}\n{}\n", title(structure), cell_block(&lattice));
        out.push_str(&positions_block(structure, &lattice, &names));
        let constraints = constraints_block(structure, &names);
        if !constraints.is_empty() {
            let _ = write!(out, "\n{constraints}");
        }
        out.push_str("\nSYMMETRY_GENERATE\nKPOINTS_MP_SPACING 0.04  ! placeholder: converge it\n");
        return Ok(out);
    };

    let blocks = blocks(text);
    let named = |names: &[&str]| blocks.iter().find(|b| names.contains(&b.name.as_str()));
    let places = named(&["POSITIONSFRAC", "POSITIONSABS"]);
    let old: Vec<(String, Element)> = places
        .iter()
        .flat_map(|b| &b.rows)
        .filter_map(|r| {
            let word = r.split_whitespace().next()?;
            let element = element(word)?;
            Some((species_name(word, element).to_owned(), element))
        })
        .collect();
    let names = species(structure, &old, name);
    let same_atoms = old.len() == names.len() && old.iter().zip(&names).all(|(a, b)| a.0 == *b);
    let same_cell = self::lattice(&blocks).is_ok_and(|l| same_cell(&l, &lattice));

    let mut edits = Edits::default();
    let mut missing = String::new();
    let mut put = |block: Option<&Block>, new: String| match block {
        Some(block) => edits.replace(block.range.clone(), new),
        None if !new.is_empty() => {
            missing.push('\n');
            missing.push_str(&new);
        }
        None => {}
    };
    if !same_cell {
        put(named(&["LATTICECART", "LATTICEABC"]), cell_block(&lattice));
    }
    put(places, positions_block(structure, &lattice, &names));
    // Constraints that say what the structure does stay as they are, and so
    // do those of other kinds as long as the atoms they number do.
    let constraints = named(&["IONICCONSTRAINTS"]);
    let all = text.lines().filter_map(keyword);
    let all = all.into_iter().any(|(k, v)| k == "FIXALLIONS" && v.starts_with('t'));
    let now: Vec<[bool; 3]> = (0..names.len()).map(|i| free(structure, i)).collect();
    let keep = same_atoms
        && (all && now.iter().all(|f| *f == [false; 3])
            || constraints.is_some_and(|b| constrained(b, &names).is_none_or(|f| f == now)));
    if !keep {
        put(constraints, constraints_block(structure, &names));
    }
    if !same_atoms {
        for block in blocks.iter().filter(|b| b.name == "IONICVELOCITIES") {
            put(Some(block), String::new());
        }
    }
    // Operations of the structure that was there; the program finds the new
    // ones.
    if let Some(block) = named(&["SYMMETRYOPS"]) {
        let asked = text.lines().filter_map(keyword).any(|(k, _)| k == "SYMMETRYGENERATE");
        let new = if asked { "" } else { "SYMMETRY_GENERATE\n" };
        put(Some(block), new.to_owned());
    }
    let mut out = edits.apply(text);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&missing);
    Ok(out)
}
