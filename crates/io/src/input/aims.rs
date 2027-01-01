//! FHI-aims' `geometry.in`.

use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Element, Lattice, Structure};

use super::{AtomList, free, moment, single, species, title, zero};
use crate::text::{logical, real};
use crate::{Format, ReadError, WriteError};

/// Lines that belong to the atom or cell vector above them.
const OF_ATOMS: [&str; 10] = [
    "constrain_relaxation",
    "initial_moment",
    "initial_charge",
    "initial_spin",
    "velocity",
    "RT_TDDFT_initial_velocity",
    "calculate_friction",
    "magnetic_response",
    "magnetic_moment",
    "nuclear_spin",
];

/// The words of a line before its comment.
fn words(line: &str) -> Vec<&str> {
    line.split('#').next().unwrap_or("").split_whitespace().collect()
}

/// Whether a text looks like a `geometry.in`.
pub(crate) fn sniff(text: &str) -> bool {
    let first = text.lines().map(words).find(|w| !w.is_empty());
    first.is_some_and(|w| match w[..] {
        ["lattice_vector", x, y, z, ..] => [x, y, z].iter().all(|t| real(t).is_some()),
        ["atom" | "atom_frac", x, y, z, label, ..] => {
            [x, y, z].iter().all(|t| real(t).is_some()) && Element::from_label(label).is_some()
        }
        _ => false,
    })
}

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let mut vectors = Vec::new();
    let mut atoms = AtomList::default();
    let mut fractional = Vec::new();
    let (mut of_atom, mut empty) = (false, 0);
    for (i, line) in text.lines().enumerate() {
        let words = words(line);
        let Some(&key) = words.first() else { continue };
        let place = || {
            let mut x = words.iter().skip(1).map(|t| real(t));
            Some(DVec3::new(x.next()??, x.next()??, x.next()??))
        };
        match key {
            "lattice_vector" => {
                let vector = place()
                    .ok_or_else(|| ReadError::at(i + 1, "a cell vector needs three numbers"))?;
                vectors.push(vector);
                of_atom = false;
            }
            "atom" | "atom_frac" => {
                let at =
                    place().ok_or_else(|| ReadError::at(i + 1, "an atom needs three numbers"))?;
                let label = words.get(4).copied().unwrap_or("");
                let element = Element::from_label(label).ok_or_else(|| {
                    ReadError::at(i + 1, format!("the element of species {label:?} is not known"))
                })?;
                atoms.push(label, element, at);
                fractional.push(key == "atom_frac");
                of_atom = true;
            }
            "empty" | "multipole" | "pseudocore" => {
                empty += usize::from(key == "empty");
                of_atom = false;
            }
            "initial_moment" if of_atom => {
                if let Some(last) = atoms.moments.last_mut() {
                    *last = words.get(1).and_then(|t| real(t)).unwrap_or(0.0);
                }
            }
            "constrain_relaxation" if of_atom => {
                if let (Some(last), Some(&what)) = (atoms.free.last_mut(), words.get(1)) {
                    match what {
                        "x" => last[0] = false,
                        "y" => last[1] = false,
                        "z" => last[2] = false,
                        _ if logical(what) == Some(true) => *last = [false; 3],
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let lattice = match vectors[..] {
        [] => None,
        [a, b, c] => Some(Lattice::new(a, b, c).map_err(|e| ReadError::parse(e.to_string()))?),
        _ => return Err(ReadError::parse(format!("{} cell vectors, not three", vectors.len()))),
    };
    for (at, fractional) in atoms.positions.iter_mut().zip(fractional) {
        if fractional {
            let lattice = lattice
                .ok_or_else(|| ReadError::parse("atom_frac needs a cell, and there is none"))?;
            *at = lattice.to_cartesian(*at);
        }
    }
    if empty > 0 {
        warnings.push(format!("{empty} empty sites (basis functions without atoms) are not shown"));
    }
    Ok(vec![atoms.structure("", lattice)?])
}

/// The species of the atoms of a text, in their order.
fn labels(text: &str) -> Vec<&str> {
    let atoms =
        text.lines().map(words).filter(|w| matches!(w.first(), Some(&"atom" | &"atom_frac")));
    atoms.filter_map(|w| w.get(4).copied()).collect()
}

/// Writes the structure; `original` is a file to keep the comments, the
/// other keywords and, for the same atoms, what it says of each of them.
pub fn write(structures: &[Structure], original: Option<&str>) -> Result<String, WriteError> {
    let structure = single(structures, Format::AimsGeometry)?;
    let original = original.filter(|t| sniff(t)).unwrap_or("");
    let old = labels(original);
    let mut known: Vec<(String, Element)> = Vec::new();
    for label in &old {
        if let Some(element) = Element::from_label(label)
            && !known.iter().any(|(n, _)| n == label)
        {
            known.push(((*label).to_owned(), element));
        }
    }
    let names = species(structure, &known, |symbol, rest| format!("{symbol}{rest}"));
    let same_atoms = old.len() == names.len() && old.iter().zip(&names).all(|(a, b)| a == b);

    // Comments before the first keyword, lines on atoms that are kept, and
    // keywords of the whole structure.
    let (mut head, mut rest) = (String::new(), String::new());
    let mut kept: Vec<Vec<&str>> = vec![Vec::new(); old.len()];
    let mut cell: Vec<Vec<&str>> = Vec::new();
    let (mut atom, mut count) = (None, 0);
    let (mut seen, mut fractional) = (false, None);
    for line in original.lines() {
        let words = words(line);
        let Some(&key) = words.first() else {
            // Comments among the atoms go with them.
            let part =
                if !seen { Some(&mut head) } else { Some(&mut rest).filter(|r| !r.is_empty()) };
            if let Some(part) = part {
                part.push_str(line);
                part.push('\n');
            }
            continue;
        };
        seen = true;
        match key {
            "lattice_vector" => {
                cell.push(Vec::new());
                atom = None;
            }
            "atom" | "atom_frac" => {
                fractional = fractional.or(Some(key == "atom_frac"));
                atom = Some(count);
                count += 1;
            }
            // Written anew from the structure.
            "constrain_relaxation" | "initial_moment" | "velocity" if atom.is_some() => {}
            _ if OF_ATOMS.contains(&key) => match atom {
                Some(i) => {
                    if let Some(lines) = kept.get_mut::<usize>(i) {
                        lines.push(line.trim());
                    }
                }
                None => {
                    if let Some(lines) = cell.last_mut() {
                        lines.push(line.trim());
                    }
                }
            },
            // Parameters for the atoms that were there.
            _ if key.starts_with("symmetry_") && !same_atoms => {}
            _ => {
                rest.push_str(line);
                rest.push('\n');
            }
        }
    }

    let mut out = head;
    if original.is_empty() {
        let _ = writeln!(out, "# {}", title(structure));
    }
    if let Some(lattice) = structure.lattice {
        for (i, v) in lattice.vectors().into_iter().enumerate() {
            let _ = writeln!(
                out,
                "lattice_vector {:>16.10} {:>16.10} {:>16.10}",
                zero(v.x),
                zero(v.y),
                zero(v.z)
            );
            for line in cell.get(i).into_iter().flatten() {
                let _ = writeln!(out, "  {line}");
            }
        }
    }
    let lattice = structure.lattice.filter(|_| fractional.unwrap_or(false));
    for (i, (name, &at)) in names.iter().zip(structure.atoms.positions()).enumerate() {
        let (key, p) = match lattice {
            Some(lattice) => ("atom_frac", lattice.to_fractional(at)),
            None => ("atom", at),
        };
        let _ = writeln!(
            out,
            "{key} {:>16.10} {:>16.10} {:>16.10} {name}",
            zero(p.x),
            zero(p.y),
            zero(p.z)
        );
        match free(structure, i) {
            [true, true, true] => {}
            [false, false, false] => out.push_str("  constrain_relaxation .true.\n"),
            free => {
                for (axis, _) in ["x", "y", "z"].iter().zip(free).filter(|(_, free)| !free) {
                    let _ = writeln!(out, "  constrain_relaxation {axis}");
                }
            }
        }
        if let Some(moment) = moment(structure, i).filter(|m| *m != 0.0) {
            let _ = writeln!(out, "  initial_moment {moment}");
        }
        if same_atoms {
            for line in &kept[i] {
                let _ = writeln!(out, "  {line}");
            }
        }
    }
    out.push_str(&rest);
    Ok(out)
}
