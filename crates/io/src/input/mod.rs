//! Input files of DFT and quantum-chemistry programs: `pw.x`, CASTEP
//! `.cell`, FHI-aims `geometry.in`, Gaussian and ORCA.
//!
//! Reading takes the structure and leaves the calculation's settings alone.
//! Writing puts a structure into the text of an input file, which keeps
//! everything else as it is, comments too; without such a text it makes a
//! short one, whose values to be chosen are marked as placeholders.

pub mod aims;
pub mod castep;
pub mod espresso;
pub mod gaussian;
pub mod orca;
mod zmatrix;

use std::collections::HashMap;
use std::ops::Range;

use glam::DVec3;
use mergen3d_core::{Column, ColumnData, Element, Lattice, Site, Structure};

use crate::{Format, ReadError, WriteError, columns};

/// Keys of a structure's `info` for the whole molecule's charge and spin
/// multiplicity.
pub const CHARGE: &str = "charge";
pub const MULTIPLICITY: &str = "multiplicity";

/// What a reader gathers about the atoms.
#[derive(Default)]
struct AtomList {
    labels: Vec<String>,
    elements: Vec<Element>,
    positions: Vec<DVec3>,
    /// Which directions each atom may move along.
    free: Vec<[bool; 3]>,
    moments: Vec<f64>,
    occupancies: Vec<f64>,
}

impl AtomList {
    fn push(&mut self, label: &str, element: Element, position: DVec3) {
        self.labels.push(label.to_owned());
        self.elements.push(element);
        self.positions.push(position);
        self.free.push([true; 3]);
        self.moments.push(0.0);
        self.occupancies.push(1.0);
    }

    fn len(&self) -> usize {
        self.positions.len()
    }

    fn structure(self, title: &str, lattice: Option<Lattice>) -> Result<Structure, ReadError> {
        if self.positions.is_empty() {
            return Err(ReadError::parse("the file lists no atoms"));
        }
        let mut structure = match lattice {
            Some(lattice) => Structure::crystal(title, lattice),
            None => Structure::molecule(title),
        };
        let mut sites: HashMap<(&str, u64), u32> = HashMap::new();
        for i in 0..self.len() {
            let (label, element) = (self.labels[i].as_str(), self.elements[i]);
            let occupancy = self.occupancies[i];
            let site = if label == element.symbol() && occupancy == 1.0 {
                structure.element_site(element)
            } else {
                *sites.entry((label, occupancy.to_bits())).or_insert_with(|| {
                    structure.add_site(Site::new(label, element).with_occupancy(occupancy))
                })
            };
            structure.push_atom(self.positions[i], site);
        }
        if self.free.iter().any(|f| *f != [true; 3]) {
            structure.columns.push(Column {
                name: columns::SELECTIVE_DYNAMICS.into(),
                data: ColumnData::Logical {
                    width: 3,
                    values: self.free.into_iter().flatten().collect(),
                },
            });
        }
        if self.moments.iter().any(|m| *m != 0.0) {
            structure.columns.push(Column {
                name: columns::MAGNETIC_MOMENT.into(),
                data: ColumnData::Real {
                    width: 3,
                    values: self.moments.iter().flat_map(|&m| [0.0, 0.0, m]).collect(),
                },
            });
        }
        Ok(structure)
    }
}

/// The one structure to write, if `format` can hold it.
fn single(structures: &[Structure], format: Format) -> Result<&Structure, WriteError> {
    let unsupported = |what: &str| WriteError::Unsupported { format, what: what.into() };
    let [structure] = structures else { return Err(unsupported("more than one structure")) };
    if structure.atoms.is_empty() {
        return Err(WriteError::Empty);
    }
    if structure.atoms.occupancies().iter().any(|&o| o < 1.0) {
        return Err(unsupported("partially occupied sites"));
    }
    if structure.atoms.elements().iter().any(|e| e.is_dummy()) {
        return Err(unsupported("dummy atoms"));
    }
    Ok(structure)
}

/// The species name of every atom: those `known` to the file, by label and
/// then by element; else one `form` makes of the symbol and what follows it
/// in the label that an input or output file gave the atom (`Fe`, `1`).
/// Different labels get different names.
fn species(
    structure: &Structure,
    known: &[(String, Element)],
    form: impl Fn(&str, &str) -> String,
) -> Vec<String> {
    let mut given: Vec<(String, String)> = Vec::new();
    let named: Vec<String> = structure
        .sites
        .iter()
        .map(|site| {
            let symbol = site.element.symbol();
            let find = |name: &str| known.iter().find(|(n, e)| n == name && *e == site.element);
            let same = || known.iter().find(|(_, e)| *e == site.element);
            if let Some((name, _)) = find(&site.label).or_else(|| find(symbol)).or_else(same) {
                return name.clone();
            }
            // The labels of a CIF name its sites, not species.
            let own =
                site.fract.is_none() && Element::from_label(&site.label) == Some(site.element);
            let rest = site.label.get(symbol.len()..).filter(|_| own).unwrap_or("");
            let rest: String = rest.chars().filter(char::is_ascii_alphanumeric).collect();
            let label = format!("{symbol}{rest}");
            if let Some((_, name)) = given.iter().find(|(l, _)| *l == label) {
                return name.clone();
            }
            let taken = |name: &String| {
                given.iter().any(|(_, n)| n == name) || known.iter().any(|(n, _)| n == name)
            };
            let mut name = form(symbol, &rest);
            let mut numbers = 1..100;
            while taken(&name) {
                let Some(number) = numbers.next() else { break };
                name = form(symbol, &number.to_string());
            }
            given.push((label, name.clone()));
            name
        })
        .collect();
    let sites = structure.atoms.sites().iter().zip(structure.atoms.elements());
    sites
        .map(|(&site, element)| {
            let name = named.get(site as usize).filter(|_| {
                structure.sites.get(site as usize).is_some_and(|s| s.element == *element)
            });
            name.cloned().unwrap_or_else(|| element.symbol().to_owned())
        })
        .collect()
}

/// Which directions atom `i` may move along.
fn free(structure: &Structure, i: usize) -> [bool; 3] {
    match structure.column(columns::SELECTIVE_DYNAMICS).map(|c| &c.data) {
        Some(ColumnData::Logical { width: 3, values }) => {
            [values[3 * i], values[3 * i + 1], values[3 * i + 2]]
        }
        _ => [true; 3],
    }
}

/// The moment of atom `i` along z, when the structure has moments.
fn moment(structure: &Structure, i: usize) -> Option<f64> {
    match structure.column(columns::MAGNETIC_MOMENT).map(|c| &c.data) {
        Some(ColumnData::Real { width: 3, values }) => Some(values[3 * i + 2]),
        _ => None,
    }
}

/// The charge and multiplicity of a molecule: what its file said, else
/// neutral and the lowest spin its electrons allow.
fn charge_and_multiplicity(structure: &Structure) -> (i64, i64) {
    let said = |keys: &[&str]| {
        let value = structure.info.iter().find(|(k, _)| keys.contains(&k.as_str()))?;
        value.1.trim().parse::<f64>().ok().map(|x| x.round() as i64)
    };
    let formal = match structure.column(columns::FORMAL_CHARGE).map(|c| &c.data) {
        Some(ColumnData::Integer { width: 1, values }) => values.iter().sum(),
        _ => 0,
    };
    let charge = said(&[CHARGE]).unwrap_or(formal);
    let electrons =
        structure.atoms.elements().iter().map(|e| i64::from(e.z())).sum::<i64>() - charge;
    let lowest = 1 + electrons.rem_euclid(2);
    let multiplicity = said(&[MULTIPLICITY, "spin"])
        .filter(|m| *m > 0 && (m - lowest).rem_euclid(2) == 0)
        .unwrap_or(lowest);
    (charge, multiplicity)
}

/// The k-point mesh whose points lie at most 0.2 Å⁻¹ (2π included) apart.
fn mesh(lattice: &Lattice) -> [u32; 3] {
    lattice.reciprocal().vectors().map(|b| {
        let length = b.length() * std::f64::consts::TAU;
        (length / 0.2 - 1e-6).ceil().max(1.0) as u32
    })
}

/// A short name for files and titles, from the formula.
fn prefix(structure: &Structure) -> String {
    structure.reduced_formula().0
}

/// The title to write on one line.
fn title(structure: &Structure) -> String {
    let title = crate::text::one_line(&structure.title);
    if title.trim().is_empty() { structure.formula() } else { title.trim().to_owned() }
}

/// Whether two cells are the same to what files write.
fn same_cell(a: &Lattice, b: &Lattice) -> bool {
    a.vectors().iter().zip(b.vectors()).all(|(a, b)| a.distance(b) < 1e-6)
}

/// Changes to a text by byte ranges of it, which do not overlap.
#[derive(Default)]
struct Edits {
    list: Vec<(Range<usize>, String)>,
}

impl Edits {
    fn replace(&mut self, range: Range<usize>, text: impl Into<String>) {
        self.list.push((range, text.into()));
    }

    fn insert(&mut self, at: usize, text: impl Into<String>) {
        self.replace(at..at, text);
    }

    fn apply(mut self, text: &str) -> String {
        // Stable, so that several texts inserted at one place keep their
        // order.
        self.list.sort_by_key(|(range, _)| range.start);
        let mut out = String::with_capacity(text.len() + 256);
        let mut at = 0;
        for (range, new) in &self.list {
            out.push_str(&text[at..range.start.max(at)]);
            out.push_str(new);
            at = range.end.max(at);
        }
        out.push_str(&text[at..]);
        out
    }
}

/// The lines of a text with the byte ranges they take, line breaks
/// included.
fn lines(text: &str) -> Vec<(Range<usize>, &str)> {
    let mut at = 0;
    text.split_inclusive('\n')
        .map(|line| {
            let range = at..at + line.len();
            at = range.end;
            (range, line.trim_end_matches(['\n', '\r']))
        })
        .collect()
}

/// A coordinate without `-0`.
fn zero(x: f64) -> f64 {
    if x.abs() < 5e-13 { 0.0 } else { x }
}
