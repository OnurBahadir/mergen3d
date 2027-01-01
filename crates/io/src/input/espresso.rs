//! Input of Quantum ESPRESSO's `pw.x`.

use std::fmt::Write as _;
use std::ops::Range;

use glam::DVec3;
use mergen3d_core::{Element, Lattice, Structure};

use super::{AtomList, Edits, free, lines, mesh, prefix, same_cell, single, species, title, zero};
use crate::calculation::BOHR;
use crate::{Format, ReadError, WriteError};

/// Cards that may follow the namelists.
const CARDS: [&str; 11] = [
    "ATOMIC_SPECIES",
    "ATOMIC_POSITIONS",
    "K_POINTS",
    "ADDITIONAL_K_POINTS",
    "CELL_PARAMETERS",
    "CONSTRAINTS",
    "OCCUPATIONS",
    "ATOMIC_VELOCITIES",
    "ATOMIC_FORCES",
    "SOLVENTS",
    "HUBBARD",
];

/// The element of a species, whose name is a symbol in any capitalization
/// that a digit or a few more characters may follow: `Si`, `SI`, `fe1`, `C_h`.
fn element(name: &str) -> Option<Element> {
    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count().min(2);
    (1..=letters).rev().find_map(|n| {
        let (first, rest) = name[..n].split_at(1);
        Element::from_symbol(&(first.to_ascii_uppercase() + &rest.to_ascii_lowercase()))
    })
}

/// A species name, which has three characters at most.
fn name(symbol: &str, rest: &str) -> String {
    symbol.chars().chain(rest.chars()).take(3).collect()
}

/// Whether a text looks like an input of `pw.x`.
pub(crate) fn sniff(text: &str) -> bool {
    let mut lines = text.lines().map(|l| l.trim_start().to_ascii_uppercase());
    lines.any(|l| {
        ["&CONTROL", "&SYSTEM", "ATOMIC_SPECIES", "ATOMIC_POSITIONS"]
            .iter()
            .any(|mark| l.starts_with(mark))
    })
}

/// The text with comments and the contents of strings blanked, byte for
/// byte as long.
fn masked(text: &str) -> String {
    let mut out = Vec::with_capacity(text.len());
    let (mut quote, mut comment, mut first) = (None, false, true);
    for &byte in text.as_bytes() {
        let keep = match byte {
            b'\n' => {
                (quote, comment, first) = (None, false, true);
                out.push(byte);
                continue;
            }
            _ if comment => b' ',
            b'\'' | b'"' => {
                match quote {
                    Some(open) if open == byte => quote = None,
                    None => quote = Some(byte),
                    Some(_) => {}
                }
                byte
            }
            _ if quote.is_some() => b'x',
            b'!' => {
                comment = true;
                b' '
            }
            b'#' if first => {
                comment = true;
                b' '
            }
            _ if byte.is_ascii() => byte,
            _ => b'x',
        };
        first &= byte.is_ascii_whitespace();
        out.push(keep);
    }
    // Only ASCII was pushed.
    String::from_utf8(out).unwrap_or_default()
}

/// One `key = value` of a namelist.
#[derive(Clone, Debug)]
struct Entry {
    /// Lowercase, without blanks: `celldm(1)`.
    key: String,
    /// From the key to the value's end and the comma after it.
    range: Range<usize>,
    value: Range<usize>,
}

struct Namelist {
    /// Lowercase: `system`.
    name: String,
    /// Where entries can be added: after `&SYSTEM`.
    start: usize,
    entries: Vec<Entry>,
}

struct Card {
    /// Uppercase.
    name: &'static str,
    /// From the card's name to the next card's.
    range: Range<usize>,
}

/// An input taken apart.
struct Input<'a> {
    text: &'a str,
    mask: String,
    namelists: Vec<Namelist>,
    cards: Vec<Card>,
}

impl<'a> Input<'a> {
    fn new(text: &'a str) -> Self {
        let mask = masked(text);
        let mut namelists = Vec::new();
        let mut at = 0;
        while let Some(open) = mask[at..].find('&').map(|i| i + at) {
            let letters = mask[open + 1..].bytes().take_while(u8::is_ascii_alphanumeric).count();
            let start = open + 1 + letters;
            let name = mask[open + 1..start].to_ascii_lowercase();
            // A slash also divides in no namelist, and ends this one.
            let end = mask[start..].find('/').map_or(mask.len(), |i| start + i);
            let end = mask[start..end].find("&end").map_or(end, |i| start + i);
            namelists.push(Namelist { name, start, entries: entries(&mask, start..end) });
            at = (end + 1).min(mask.len());
            if mask[end..].starts_with("&end") {
                at = end + 4;
            }
        }
        let mut cards: Vec<Card> = Vec::new();
        for (range, line) in lines(&mask[at..]) {
            let word = line.trim_start().split(|c: char| !c.is_ascii_alphabetic() && c != '_');
            let word = word.into_iter().next().unwrap_or("").to_ascii_uppercase();
            if let Some(name) = CARDS.into_iter().find(|c| *c == word) {
                if let Some(last) = cards.last_mut() {
                    last.range.end = at + range.start;
                }
                cards.push(Card { name, range: at + range.start..text.len() });
            }
        }
        Self { text, mask, namelists, cards }
    }

    fn entry(&self, namelist: &str, key: &str) -> Option<&Entry> {
        let list = self.namelists.iter().find(|n| n.name == namelist)?;
        list.entries.iter().find(|e| e.key == key)
    }

    fn value(&self, key: &str) -> Option<&str> {
        self.entry("system", key).map(|e| &self.text[e.value.clone()])
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.value(key).and_then(crate::text::real)
    }

    fn card(&self, name: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.name == name)
    }

    /// The unit a card names, lowercase, and the words of its lines that
    /// hold any.
    fn rows(&self, card: &Card) -> (String, Vec<Vec<&str>>) {
        let mut found = lines(&self.mask[card.range.clone()]).into_iter().map(|(range, line)| {
            let start = card.range.start + range.start;
            &self.text[start..start + line.len()]
        });
        let clean = |line: &'a str| -> &'a str {
            let line = line.split('!').next().unwrap_or("");
            if line.trim_start().starts_with('#') { "" } else { line }
        };
        let header = clean(found.next().unwrap_or(""));
        let unit = header.trim_start().get(card.name.len()..).unwrap_or("");
        let unit = unit.trim_matches(|c: char| c.is_whitespace() || "(){}".contains(c));
        let rows = found.map(|l| clean(l).split_whitespace().collect::<Vec<_>>());
        (unit.to_ascii_lowercase(), rows.filter(|r| !r.is_empty()).collect())
    }

    /// The species: names, and the elements they stand for.
    fn species(&self) -> Vec<(String, Element)> {
        let Some(card) = self.card("ATOMIC_SPECIES") else { return Vec::new() };
        let (_, rows) = self.rows(card);
        rows.iter().filter_map(|r| Some((r[0].to_owned(), element(r[0])?))).collect()
    }

    /// The lattice parameter in Å, if the input gives one.
    fn alat(&self) -> Option<f64> {
        self.number("celldm(1)").map(|a| a * BOHR).or_else(|| self.number("a"))
    }

    fn lattice(&self) -> Result<Lattice, ReadError> {
        let ibrav = self.number("ibrav").unwrap_or(0.0) as i32;
        let [a, b, c] = if ibrav == 0 {
            let card = self.card("CELL_PARAMETERS");
            let card = card.ok_or_else(|| ReadError::parse("the input has no CELL_PARAMETERS"))?;
            let (unit, rows) = self.rows(card);
            let scale = match (unit.as_str(), self.alat()) {
                ("angstrom", _) => 1.0,
                ("bohr", _) | ("", None) => BOHR,
                (_, Some(alat)) => alat,
                _ => {
                    return Err(ReadError::parse(
                        "the cell is in units of a lattice parameter the input does not give",
                    ));
                }
            };
            let vector = |i: usize| {
                let row = rows.get(i)?;
                let mut x = row.iter().take(3).map(|t| evaluate(t));
                Some(DVec3::new(x.next()??, x.next()??, x.next()??) * scale)
            };
            match (vector(0), vector(1), vector(2)) {
                (Some(a), Some(b), Some(c)) => [a, b, c],
                _ => {
                    return Err(ReadError::parse(
                        "CELL_PARAMETERS needs three lines of three numbers",
                    ));
                }
            }
        } else {
            let a = self
                .alat()
                .ok_or_else(|| ReadError::parse(format!("ibrav = {ibrav} needs celldm(1) or A")))?;
            bravais(ibrav, a, |key| self.number(key)).ok_or_else(|| {
                ReadError::parse(format!("ibrav = {ibrav} with these parameters makes no cell"))
            })?
        };
        Lattice::new(a, b, c).map_err(|e| ReadError::parse(format!("the cell is flat: {e}")))
    }
}

/// The entries between `range` of a masked namelist.
fn entries(mask: &str, range: Range<usize>) -> Vec<Entry> {
    let body = &mask[range.clone()];
    let bytes = body.as_bytes();
    // Where each key starts, and its `=`.
    let keys: Vec<(usize, usize)> = body
        .match_indices('=')
        .map(|(equals, _)| {
            let mut at = body[..equals].trim_end().len();
            if at > 0 && bytes[at - 1] == b')' {
                at = body[..at].rfind('(').unwrap_or(0);
                at = body[..at].trim_end().len();
            }
            while at > 0
                && (bytes[at - 1].is_ascii_alphanumeric() || b"_%".contains(&bytes[at - 1]))
            {
                at -= 1;
            }
            (at, equals)
        })
        .collect();
    let mut out = Vec::new();
    for (i, &(start, equals)) in keys.iter().enumerate() {
        let end = keys.get(i + 1).map_or(body.len(), |k| k.0).max(equals + 1);
        let end = equals + 1 + body[equals + 1..end].trim_end().len();
        let value = body[equals + 1..end].trim_end_matches([',', ' ', '\t', '\r', '\n']);
        let value = equals + 1 + (value.len() - value.trim_start().len())..equals + 1 + value.len();
        out.push(Entry {
            key: body[start..equals].split_whitespace().collect::<String>().to_ascii_lowercase(),
            range: range.start + start..range.start + end,
            value: range.start + value.start..range.start + value.end,
        });
    }
    out
}

/// The cell vectors (Å) of Bravais lattice `ibrav` with parameter `a` (Å),
/// as `pw.x` sets them up; `number` gives the other parameters by key.
fn bravais(ibrav: i32, a: f64, number: impl Fn(&str) -> Option<f64>) -> Option<[DVec3; 3]> {
    // Either the ratios and cosines or the lengths (Å) and cosines by name.
    let ratio = |key: &str, length: &str| {
        number(key).filter(|x| *x != 0.0).map(|r| r * a).or_else(|| number(length))
    };
    let cosine = |key: &str, name: &str| number(key).or_else(|| number(name));
    let b = || ratio("celldm(2)", "b").filter(|b| *b > 0.0);
    let c = || ratio("celldm(3)", "c").filter(|c| *c > 0.0);
    let v = DVec3::new;
    let h = a / 2.0;
    Some(match ibrav {
        1 => [v(a, 0.0, 0.0), v(0.0, a, 0.0), v(0.0, 0.0, a)],
        2 => [v(-h, 0.0, h), v(0.0, h, h), v(-h, h, 0.0)],
        3 => [v(h, h, h), v(-h, h, h), v(-h, -h, h)],
        -3 => [v(-h, h, h), v(h, -h, h), v(h, h, -h)],
        4 => [v(a, 0.0, 0.0), v(-h, h * 3_f64.sqrt(), 0.0), v(0.0, 0.0, c()?)],
        5 | -5 => {
            let cos = cosine("celldm(4)", "cosab")?;
            let tx = ((1.0 - cos) / 2.0).sqrt();
            let ty = ((1.0 - cos) / 6.0).sqrt();
            let tz = ((1.0 + 2.0 * cos) / 3.0).sqrt();
            if ibrav == 5 {
                [
                    v(a * tx, -a * ty, a * tz),
                    v(0.0, 2.0 * a * ty, a * tz),
                    v(-a * tx, -a * ty, a * tz),
                ]
            } else {
                let side = a / 3_f64.sqrt();
                let u = side * (tz - 2.0 * 2_f64.sqrt() * ty);
                let w = side * (tz + 2_f64.sqrt() * ty);
                [v(u, w, w), v(w, u, w), v(w, w, u)]
            }
        }
        6 => [v(a, 0.0, 0.0), v(0.0, a, 0.0), v(0.0, 0.0, c()?)],
        7 => {
            let k = c()? / 2.0;
            [v(h, -h, k), v(h, h, k), v(-h, -h, k)]
        }
        8 => [v(a, 0.0, 0.0), v(0.0, b()?, 0.0), v(0.0, 0.0, c()?)],
        9 => [v(h, b()? / 2.0, 0.0), v(-h, b()? / 2.0, 0.0), v(0.0, 0.0, c()?)],
        -9 => [v(h, -b()? / 2.0, 0.0), v(h, b()? / 2.0, 0.0), v(0.0, 0.0, c()?)],
        91 => {
            let (l, k) = (b()? / 2.0, c()? / 2.0);
            [v(a, 0.0, 0.0), v(0.0, l, -k), v(0.0, l, k)]
        }
        10 => {
            let (l, k) = (b()? / 2.0, c()? / 2.0);
            [v(h, 0.0, k), v(h, l, 0.0), v(0.0, l, k)]
        }
        11 => {
            let (l, k) = (b()? / 2.0, c()? / 2.0);
            [v(h, l, k), v(-h, l, k), v(-h, -l, k)]
        }
        12 | 13 => {
            let cos = cosine("celldm(4)", "cosab")?;
            let (b, c) = (b()?, c()?);
            let second = v(b * cos, b * (1.0 - cos * cos).sqrt(), 0.0);
            if ibrav == 12 {
                [v(a, 0.0, 0.0), second, v(0.0, 0.0, c)]
            } else {
                [v(h, 0.0, -c / 2.0), second, v(h, 0.0, c / 2.0)]
            }
        }
        -12 | -13 => {
            let cos = cosine("celldm(5)", "cosac")?;
            let (b, c) = (b()?, c()?);
            let third = v(c * cos, 0.0, c * (1.0 - cos * cos).sqrt());
            if ibrav == -12 {
                [v(a, 0.0, 0.0), v(0.0, b, 0.0), third]
            } else {
                [v(h, b / 2.0, 0.0), v(-h, b / 2.0, 0.0), third]
            }
        }
        14 => {
            let (b, c) = (b()?, c()?);
            let cos_bc = cosine("celldm(4)", "cosbc")?;
            let cos_ac = cosine("celldm(5)", "cosac")?;
            let cos_ab = cosine("celldm(6)", "cosab")?;
            let sin_ab = (1.0 - cos_ab * cos_ab).sqrt();
            let height = 1.0 + 2.0 * cos_bc * cos_ac * cos_ab
                - cos_bc * cos_bc
                - cos_ac * cos_ac
                - cos_ab * cos_ab;
            [
                v(a, 0.0, 0.0),
                v(b * cos_ab, b * sin_ab, 0.0),
                v(c * cos_ac, c * (cos_bc - cos_ac * cos_ab) / sin_ab, c * height.sqrt() / sin_ab),
            ]
        }
        _ => return None,
    })
}

/// A coordinate, which may be an expression: `1/3`, `0.5*sqrt(3)`.
fn evaluate(text: &str) -> Option<f64> {
    if let Some(x) = crate::text::real(text) {
        return Some(x);
    }
    let mut parser = Expression { bytes: text.as_bytes(), at: 0 };
    let value = parser.sum()?;
    (parser.at == text.len() && value.is_finite()).then_some(value)
}

struct Expression<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Expression<'_> {
    fn take(&mut self, options: &[u8]) -> Option<u8> {
        let found = self.bytes.get(self.at).copied().filter(|b| options.contains(b))?;
        self.at += 1;
        Some(found)
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(sign) = self.take(b"+-") {
            let next = self.product()?;
            value += if sign == b'+' { next } else { -next };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        while let Some(sign) = self.take(b"*/") {
            let next = self.power()?;
            value = if sign == b'*' { value * next } else { value / next };
        }
        Some(value)
    }

    fn power(&mut self) -> Option<f64> {
        if let Some(sign) = self.take(b"+-") {
            let value = self.power()?;
            return Some(if sign == b'-' { -value } else { value });
        }
        let value = self.term()?;
        match self.take(b"^") {
            Some(_) => Some(value.powf(self.power()?)),
            None => Some(value),
        }
    }

    fn term(&mut self) -> Option<f64> {
        let start = self.at;
        let letters = self.bytes[start..].iter().take_while(|b| b.is_ascii_alphabetic()).count();
        self.at += letters;
        if self.take(b"(").is_some() {
            let value = self.sum()?;
            self.take(b")")?;
            return Some(match &self.bytes[start..start + letters] {
                b"" => value,
                b"sqrt" => value.sqrt(),
                b"sin" => value.sin(),
                b"cos" => value.cos(),
                b"tan" => value.tan(),
                b"exp" => value.exp(),
                b"abs" => value.abs(),
                _ => return None,
            });
        }
        if letters > 0 {
            return None;
        }
        // A number, whose exponent may have a sign.
        while let Some(&byte) = self.bytes.get(self.at) {
            let exponent = self.at > start && b"eEdD".contains(&self.bytes[self.at - 1]);
            if byte.is_ascii_digit()
                || byte == b'.'
                || self.at > start && b"eEdD".contains(&byte)
                || exponent && b"+-".contains(&byte)
            {
                self.at += 1;
            } else {
                break;
            }
        }
        crate::text::real(std::str::from_utf8(&self.bytes[start..self.at]).ok()?)
    }
}

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let input = Input::new(text);
    let card = input
        .card("ATOMIC_POSITIONS")
        .ok_or_else(|| ReadError::parse("the input has no ATOMIC_POSITIONS"))?;
    if input.number("space_group").is_some_and(|n| n != 0.0) {
        return Err(ReadError::parse(
            "inputs that list only the atoms not equivalent by space_group are not read",
        ));
    }
    let lattice = input.lattice()?;
    let (unit, rows) = input.rows(card);
    let scale = match unit.as_str() {
        "crystal" => None,
        "angstrom" => Some(1.0),
        "bohr" => Some(BOHR),
        // The same as `alat` when nothing is said.
        "" | "alat" => Some(input.alat().unwrap_or_else(|| lattice.a().length())),
        other => {
            return Err(ReadError::parse(format!("positions in units of {other:?} are not read")));
        }
    };
    let expected = input.number("nat").map(|n| n as usize);
    let mut atoms = AtomList::default();
    for row in rows.iter().take(expected.unwrap_or(usize::MAX)) {
        let element = element(row[0]).ok_or_else(|| {
            ReadError::parse(format!("the element of species {:?} is not known", row[0]))
        })?;
        let mut x = row[1..].iter().map(|t| evaluate(t));
        let (Some(Some(a)), Some(Some(b)), Some(Some(c))) = (x.next(), x.next(), x.next()) else {
            return Err(ReadError::parse(format!("atom {} has no position", atoms.len() + 1)));
        };
        let at = DVec3::new(a, b, c);
        atoms.push(row[0], element, scale.map_or_else(|| lattice.to_cartesian(at), |s| at * s));
        if let Some(flags) = row.get(4..7) {
            let last = atoms.free.len() - 1;
            atoms.free[last] = [0, 1, 2].map(|k| flags[k] != "0");
        }
    }
    if let Some(expected) = expected.filter(|n| *n > atoms.len()) {
        warnings.push(format!("nat is {expected}, but {} atoms are listed", atoms.len()));
    }
    let title = input.entry("control", "title").or(input.entry("control", "prefix"));
    let title = title.map(|e| text[e.value.clone()].trim_matches(['\'', '"']).trim());
    Ok(vec![atoms.structure(title.unwrap_or(""), Some(lattice))?])
}

/// Writes the structure as an input; `original` is one to keep all but the
/// structure of.
pub fn write(structures: &[Structure], original: Option<&str>) -> Result<String, WriteError> {
    let structure = single(structures, Format::EspressoInput)?;
    let lattice = structure.lattice.ok_or(WriteError::NeedsLattice("A pw.x input"))?;
    match original.filter(|t| sniff(t)) {
        Some(text) => Ok(rewrite(structure, &lattice, text)),
        None => Ok(fresh(structure, &lattice)),
    }
}

fn cell_card(lattice: &Lattice) -> String {
    let mut out = "CELL_PARAMETERS angstrom\n".to_owned();
    for v in lattice.vectors() {
        let _ = writeln!(out, "  {:>16.10} {:>16.10} {:>16.10}", zero(v.x), zero(v.y), zero(v.z));
    }
    out
}

fn positions_card(
    structure: &Structure,
    lattice: &Lattice,
    names: &[String],
    crystal: bool,
) -> String {
    let unit = if crystal { "crystal" } else { "angstrom" };
    let mut out = format!("ATOMIC_POSITIONS {unit}\n");
    for (i, (name, &at)) in names.iter().zip(structure.atoms.positions()).enumerate() {
        let p = if crystal { lattice.to_fractional(at) } else { at };
        let _ = write!(
            out,
            "  {name:<4} {:>16.10} {:>16.10} {:>16.10}",
            zero(p.x),
            zero(p.y),
            zero(p.z)
        );
        let free = free(structure, i);
        if free != [true; 3] {
            let flags = free.map(u8::from);
            let _ = write!(out, "  {} {} {}", flags[0], flags[1], flags[2]);
        }
        out.push('\n');
    }
    out
}

/// A row of ATOMIC_SPECIES with a made-up name of a pseudopotential.
fn species_row(name: &str, element: Element) -> String {
    format!("  {name:<4} {:>10.4}  {}.UPF\n", element.mass(), element.symbol())
}

/// The names in `names` once each, with their elements, in their order.
fn kinds(names: &[String], structure: &Structure) -> Vec<(String, Element)> {
    let mut out: Vec<(String, Element)> = Vec::new();
    for (name, &element) in names.iter().zip(structure.atoms.elements()) {
        if !out.iter().any(|(n, _)| n == name) {
            out.push((name.clone(), element));
        }
    }
    out
}

fn fresh(structure: &Structure, lattice: &Lattice) -> String {
    let names = species(structure, &[], name);
    let kinds = kinds(&names, structure);
    let [a, b, c] = mesh(lattice);
    let mut out = String::new();
    let _ = writeln!(out, "! {}", title(structure));
    let _ = writeln!(out, "&CONTROL\n  calculation = 'scf'\n  prefix = '{}'", prefix(structure));
    out.push_str("  pseudo_dir = './'\n/\n&SYSTEM\n  ibrav = 0\n");
    let _ = writeln!(out, "  nat = {}\n  ntyp = {}", names.len(), kinds.len());
    out.push_str("  ecutwfc = 50  ! placeholder: what the pseudopotentials need\n/\n");
    out.push_str("&ELECTRONS\n/\n! placeholder: the pseudopotentials\nATOMIC_SPECIES\n");
    for (name, element) in &kinds {
        out.push_str(&species_row(name, *element));
    }
    out.push_str(&cell_card(lattice));
    out.push_str(&positions_card(structure, lattice, &names, true));
    out.push_str("! placeholder: converge the mesh\n");
    let _ = writeln!(out, "K_POINTS automatic\n  {a} {b} {c} 0 0 0");
    out
}

fn rewrite(structure: &Structure, lattice: &Lattice, text: &str) -> String {
    let input = Input::new(text);
    let known = input.species();
    let names = species(structure, &known, name);
    let new: Vec<(String, Element)> = kinds(&names, structure)
        .into_iter()
        .filter(|(name, _)| !known.iter().any(|(n, _)| n == name))
        .collect();
    let same_cell = input.lattice().is_ok_and(|old| same_cell(&old, lattice));
    let old_names: Vec<&str> = match input.card("ATOMIC_POSITIONS") {
        Some(card) => input.rows(card).1.iter().map(|r| r[0]).collect(),
        None => Vec::new(),
    };
    let same_atoms =
        old_names.len() == names.len() && old_names.iter().zip(&names).all(|(a, b)| a == b);

    let mut edits = Edits::default();
    // Entries first: the counts, and the cell as vectors.
    let system = input.namelists.iter().find(|n| n.name == "system");
    let at = system.map(|n| n.start);
    let mut set = |key: &str, value: String| match (input.entry("system", key), at) {
        (Some(entry), _) => edits.replace(entry.value.clone(), value),
        (None, Some(at)) => edits.insert(at, format!("\n  {key} = {value}")),
        (None, None) => {}
    };
    set("nat", names.len().to_string());
    set("ntyp", (known.len() + new.len()).to_string());
    if !same_cell {
        set("ibrav", "0".to_owned());
        const SHAPE: [&str; 6] = ["a", "b", "c", "cosab", "cosac", "cosbc"];
        for entry in system.iter().flat_map(|n| &n.entries) {
            if entry.key.starts_with("celldm(") || SHAPE.contains(&entry.key.as_str()) {
                edits.replace(whole_line(&input.mask, entry.range.clone()), "");
            }
        }
    }

    // A card ends where the next starts; blank lines and comments between
    // them stay.
    let body = |card: &Card| {
        let end = input.mask[card.range.clone()].trim_end().len();
        let end = card.range.start + end;
        let line = input.text[end..].find('\n').map_or(text.len(), |i| end + i + 1);
        card.range.start..line
    };
    let positions = |crystal| positions_card(structure, lattice, &names, crystal);
    let mut missing = String::new();
    match input.card("ATOMIC_SPECIES") {
        Some(card) if !new.is_empty() => {
            let rows: String = new.iter().map(|(n, e)| species_row(n, *e)).collect();
            let end = body(card).end;
            let gap = if text[..end].ends_with('\n') { "" } else { "\n" };
            edits.insert(end, format!("{gap}{rows}"));
            let names: Vec<&str> = new.iter().map(|(n, _)| n.as_str()).collect();
            let note = format!("! placeholder: the pseudopotential of {}\n", names.join(", "));
            edits.insert(card.range.start, note);
        }
        Some(_) => {}
        None => {
            let rows: String = new.iter().map(|(n, e)| species_row(n, *e)).collect();
            missing.push_str(&format!("ATOMIC_SPECIES\n{rows}"));
        }
    }
    match input.card("CELL_PARAMETERS") {
        Some(_) if same_cell => {}
        Some(card) => edits.replace(body(card), cell_card(lattice)),
        None if !same_cell => missing.push_str(&cell_card(lattice)),
        None => {}
    }
    match input.card("ATOMIC_POSITIONS") {
        Some(card) => {
            let unit = input.rows(card).0;
            edits.replace(body(card), positions(!matches!(unit.as_str(), "angstrom" | "bohr")));
        }
        None => missing.push_str(&positions(true)),
    }
    if !same_atoms {
        // One row per atom that was there.
        for card in ["ATOMIC_VELOCITIES", "ATOMIC_FORCES"] {
            if let Some(card) = input.card(card) {
                edits.replace(body(card), "");
            }
        }
    }
    let mut out = edits.apply(text);
    if !missing.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&missing);
    }
    out
}

/// `range`, or its whole line when nothing else is on it.
fn whole_line(mask: &str, range: Range<usize>) -> Range<usize> {
    let start = mask[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = mask[range.end..].find('\n').map_or(mask.len(), |i| range.end + i + 1);
    let alone =
        mask[start..range.start].trim().is_empty() && mask[range.end..end].trim().is_empty();
    if alone { start..end } else { range }
}
