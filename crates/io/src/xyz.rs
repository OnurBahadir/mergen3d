//! XYZ and extended XYZ (one or more frames).
//!
//! Extended XYZ carries the cell and per-atom arrays in the comment line:
//! `Lattice="a1 a2 a3 b1 b2 b3 c1 c2 c3" Properties=species:S:1:pos:R:3 pbc="T T T"`.

use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Column, ColumnData, Element, Lattice, Structure};

use crate::columns::SELECTIVE_DYNAMICS;
use crate::text::{ElementSites, Lines, SpeciesCache, logical, one_line, real, symbol_or_number};
use crate::{ReadError, WriteError};

/// extXYZ's name for "may move" flags, which POSCAR calls selective dynamics.
const MOVE_MASK: &str = "move_mask";
const OCCUPANCY_NAMES: [&str; 3] = ["occupancy", "occupancies", "occ"];
const TITLE_KEYS: [&str; 3] = ["title", "name", "comment"];

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let mut lines = Lines::new(text);
    let mut frames = Vec::new();
    let mut species = SpeciesCache::default();
    let mut notes = Notes::default();
    loop {
        while lines.peek().is_some_and(|l| l.trim().is_empty()) {
            lines.next_line();
        }
        let Some(count_line) = lines.next_line() else { break };
        let count: usize = count_line
            .split_whitespace()
            .next()
            .and_then(|t| t.parse().ok())
            .ok_or_else(|| lines.error("expected the number of atoms"))?;
        let comment = lines.next_line().unwrap_or("");
        frames.push(frame(&mut lines, count, comment, &mut species, &mut notes)?);
    }
    if frames.is_empty() {
        return Err(ReadError::parse("the file holds no frames"));
    }
    if notes.extra_columns {
        warnings.push("values after x y z in a plain XYZ file were ignored".into());
    }
    if notes.unknown > 0 {
        warnings
            .push(format!("{} atoms with an unknown element are shown as dummies", notes.unknown));
    }
    if notes.pbc_without_lattice {
        warnings.push("pbc was given without a Lattice and was ignored".into());
    }
    Ok(frames)
}

#[derive(Default)]
struct Notes {
    extra_columns: bool,
    unknown: usize,
    pbc_without_lattice: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Real,
    Integer,
    Logical,
    Text,
}

#[derive(Debug)]
struct Property {
    name: String,
    kind: Kind,
    width: usize,
}

fn frame(
    lines: &mut Lines,
    count: usize,
    comment: &str,
    species: &mut SpeciesCache,
    notes: &mut Notes,
) -> Result<Structure, ReadError> {
    let extended = ["Lattice=", "Properties=", "properties="].iter().any(|k| comment.contains(k));
    let mut info =
        if extended { key_values(comment).map_err(|m| lines.error(m))? } else { Vec::new() };
    let mut take = |keys: &[&str]| -> Option<String> {
        let index =
            info.iter().position(|(k, _)| keys.iter().any(|key| k.eq_ignore_ascii_case(key)))?;
        Some(info.remove(index).1)
    };

    let properties = match take(&["Properties"]) {
        Some(text) => parse_properties(&text).map_err(|m| lines.error(m))?,
        None => vec![
            Property { name: "species".into(), kind: Kind::Text, width: 1 },
            Property { name: "pos".into(), kind: Kind::Real, width: 3 },
        ],
    };
    let lattice = match take(&["Lattice"]) {
        Some(text) => Some(parse_lattice(&text).map_err(|m| lines.error(m))?),
        None => None,
    };
    let pbc = take(&["pbc"]);
    let title = if extended {
        TITLE_KEYS.iter().find_map(|k| take(&[*k])).unwrap_or_default()
    } else {
        comment.trim().to_owned()
    };

    let mut structure = match lattice {
        Some(lattice) => {
            let mut s = Structure::crystal(title, lattice);
            if let Some(pbc) = &pbc {
                let flags: Option<Vec<bool>> = pbc.split_whitespace().map(logical).collect();
                match flags.as_deref() {
                    Some(&[a, b, c]) => s.pbc = [a, b, c],
                    _ => return Err(lines.error("pbc needs three T/F values")),
                }
            }
            s
        }
        None => {
            notes.pbc_without_lattice |= pbc.is_some();
            Structure::molecule(title)
        }
    };
    structure.info = info;

    // Where each property's values sit on an atom line.
    let mut offset = 0;
    let (mut species_at, mut position_at, mut occupancy_at) = (None, None, None);
    let mut columns: Vec<(usize, &Property, ColumnData)> = Vec::new();
    for property in &properties {
        let name = property.name.to_ascii_lowercase();
        match (name.as_str(), property.kind, property.width) {
            ("species" | "element" | "symbols", Kind::Text, 1) => {
                species_at = Some((offset, false));
            }
            ("z" | "numbers", Kind::Integer, 1) if species_at.is_none() => {
                species_at = Some((offset, true));
            }
            ("pos" | "positions", Kind::Real, 3) => position_at = Some(offset),
            (n, Kind::Real, 1) if OCCUPANCY_NAMES.contains(&n) => occupancy_at = Some(offset),
            _ => {
                let data = match property.kind {
                    Kind::Real => ColumnData::Real {
                        width: property.width,
                        values: Vec::with_capacity(count * property.width),
                    },
                    Kind::Integer => ColumnData::Integer {
                        width: property.width,
                        values: Vec::with_capacity(count * property.width),
                    },
                    Kind::Logical => ColumnData::Logical {
                        width: property.width,
                        values: Vec::with_capacity(count * property.width),
                    },
                    Kind::Text => ColumnData::Text(Vec::with_capacity(count)),
                };
                columns.push((offset, property, data));
            }
        }
        offset += property.width;
    }
    let tokens_per_atom = offset;
    let (Some((species_at, species_is_number)), Some(position_at)) = (species_at, position_at)
    else {
        return Err(lines.error("Properties must include species (or Z) and pos"));
    };

    let mut sites = ElementSites::default();
    let mut tokens: Vec<&str> = Vec::with_capacity(tokens_per_atom + 4);
    for _ in 0..count {
        let line = lines.expect("an atom line")?;
        tokens.clear();
        tokens.extend(line.split_ascii_whitespace());
        if tokens.len() < tokens_per_atom {
            return Err(
                lines.error(format!("expected {tokens_per_atom} values, found {}", tokens.len()))
            );
        }
        notes.extra_columns |= !extended && tokens.len() > tokens_per_atom;
        let symbol = tokens[species_at];
        let element = if species_is_number {
            symbol.parse::<u8>().ok().and_then(Element::new)
        } else {
            species.get(symbol, |s| symbol_or_number(s).or_else(|| Element::from_label(s)))
        };
        let element = element.unwrap_or_else(|| {
            notes.unknown += 1;
            Element::DUMMY
        });
        let mut xyz = [0.0; 3];
        for (value, token) in xyz.iter_mut().zip(&tokens[position_at..position_at + 3]) {
            *value =
                real(token).ok_or_else(|| lines.error(format!("{token:?} is not a number")))?;
        }
        let occupancy = match occupancy_at {
            Some(at) => {
                real(tokens[at]).ok_or_else(|| lines.error("the occupancy is not a number"))?
            }
            None => 1.0,
        };
        let site = sites.get(&mut structure, element, occupancy);
        structure.push_atom(DVec3::from_array(xyz), site);

        for (at, property, data) in &mut columns {
            let values = &tokens[*at..*at + property.width];
            let bad = || lines.error(format!("a value of {} cannot be read", property.name));
            match data {
                ColumnData::Real { values: out, .. } => {
                    for token in values {
                        out.push(real(token).ok_or_else(bad)?);
                    }
                }
                ColumnData::Integer { values: out, .. } => {
                    for token in values {
                        out.push(token.parse().map_err(|_| bad())?);
                    }
                }
                ColumnData::Logical { values: out, .. } => {
                    for token in values {
                        out.push(logical(token).ok_or_else(bad)?);
                    }
                }
                ColumnData::Text(out) => out.push(values[0].to_owned()),
            }
        }
    }
    structure.columns = columns
        .into_iter()
        .map(|(_, property, data)| {
            let is_mask =
                property.name == MOVE_MASK && property.kind == Kind::Logical && property.width == 3;
            Column {
                name: if is_mask { SELECTIVE_DYNAMICS.into() } else { property.name.clone() },
                data,
            }
        })
        .collect();
    Ok(structure)
}

/// The nine numbers of an extended XYZ `Lattice` value.
fn parse_lattice(text: &str) -> Result<Lattice, String> {
    let numbers: Option<Vec<f64>> = text
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .map(real)
        .collect();
    let Some([ax, ay, az, bx, by, bz, cx, cy, cz]) =
        numbers.as_deref().and_then(|n| <[f64; 9]>::try_from(n).ok())
    else {
        return Err("Lattice needs nine numbers".into());
    };
    Lattice::new(DVec3::new(ax, ay, az), DVec3::new(bx, by, bz), DVec3::new(cx, cy, cz))
        .map_err(|e| format!("the cell is invalid: {e}"))
}

/// Where the values of a frame sit on its atom lines, and its cell: what
/// decoding the later frames of a trajectory needs from their comment line.
#[derive(Clone, Debug)]
pub(crate) struct FrameLayout {
    pub lattice: Option<Lattice>,
    /// Token of the species (or atomic number when `species_is_number`).
    pub species_at: usize,
    pub species_is_number: bool,
    /// Token of x; y and z follow.
    pub position_at: usize,
    /// Tokens on an atom line.
    pub tokens: usize,
    /// `energy=` of an extended XYZ frame, in eV.
    pub energy: Option<f64>,
    pub velocity: Option<VelocityColumn>,
    /// Token of the atom's mass.
    pub mass_at: Option<usize>,
}

/// The token of an atom line where its velocity starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VelocityColumn {
    /// ASE's momenta.
    Momenta(usize),
    Velocities(usize),
}

/// The layout a frame's comment line describes (plain XYZ: species, x, y, z).
pub(crate) fn frame_layout(comment: &str) -> Result<FrameLayout, String> {
    let extended = ["Lattice=", "Properties=", "properties="].iter().any(|k| comment.contains(k));
    let info = if extended { key_values(comment)? } else { Vec::new() };
    let value =
        |key: &str| info.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str());
    let properties = match value("Properties") {
        Some(text) => parse_properties(text)?,
        None => vec![
            Property { name: "species".into(), kind: Kind::Text, width: 1 },
            Property { name: "pos".into(), kind: Kind::Real, width: 3 },
        ],
    };
    let lattice = value("Lattice").map(parse_lattice).transpose()?;
    let mut offset = 0;
    let (mut species, mut position) = (None, None);
    let (mut velocity, mut mass_at) = (None, None);
    for property in &properties {
        match (property.name.to_ascii_lowercase().as_str(), property.kind, property.width) {
            ("species" | "element" | "symbols", Kind::Text, 1) => species = Some((offset, false)),
            ("z" | "numbers", Kind::Integer, 1) if species.is_none() => {
                species = Some((offset, true));
            }
            ("pos" | "positions", Kind::Real, 3) => position = Some(offset),
            ("momenta", Kind::Real, 3) => velocity = Some(VelocityColumn::Momenta(offset)),
            ("vel" | "velo" | "velocity" | "velocities", Kind::Real, 3) if velocity.is_none() => {
                velocity = Some(VelocityColumn::Velocities(offset));
            }
            ("mass" | "masses", Kind::Real, 1) => mass_at = Some(offset),
            _ => {}
        }
        offset += property.width;
    }
    let (Some((species_at, species_is_number)), Some(position_at)) = (species, position) else {
        return Err("Properties must include species (or Z) and pos".into());
    };
    let energy = value("energy").and_then(|e| e.trim().parse::<f64>().ok());
    Ok(FrameLayout {
        lattice,
        species_at,
        species_is_number,
        position_at,
        tokens: offset,
        energy,
        velocity,
        mass_at,
    })
}

/// `species:S:1:pos:R:3:forces:R:3` → properties.
fn parse_properties(text: &str) -> Result<Vec<Property>, String> {
    let parts: Vec<&str> = text.split(':').collect();
    if !parts.len().is_multiple_of(3) {
        return Err(format!("Properties {text:?} is not a list of name:type:count"));
    }
    parts
        .chunks(3)
        .map(|chunk| {
            let kind = match chunk[1] {
                "R" | "r" => Kind::Real,
                "I" | "i" => Kind::Integer,
                "L" | "l" => Kind::Logical,
                "S" | "s" => Kind::Text,
                other => return Err(format!("unknown property type {other:?}")),
            };
            let width: usize =
                chunk[2].parse().map_err(|_| format!("bad property count {:?}", chunk[2]))?;
            if width == 0 || (kind == Kind::Text && width != 1) {
                return Err(format!("property {} has an unsupported count {width}", chunk[0]));
            }
            Ok(Property { name: chunk[0].to_owned(), kind, width })
        })
        .collect()
}

/// Splits an extended XYZ comment line into key–value pairs. Values may be
/// bare, `"quoted"` (with `\"` escapes), `{in braces}` or `[in, brackets]`;
/// a key alone means true.
fn key_values(line: &str) -> Result<Vec<(String, String)>, String> {
    let mut pairs = Vec::new();
    let mut chars = line.chars().peekable();
    let skip_space = |chars: &mut std::iter::Peekable<std::str::Chars>| {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
    };
    loop {
        skip_space(&mut chars);
        if chars.peek().is_none() {
            break;
        }
        let key = token(&mut chars, true)?;
        skip_space(&mut chars);
        let value = if chars.peek() == Some(&'=') {
            chars.next();
            skip_space(&mut chars);
            token(&mut chars, false)?
        } else {
            "T".to_owned()
        };
        pairs.push((key, value));
    }
    Ok(pairs)
}

fn token(chars: &mut std::iter::Peekable<std::str::Chars>, is_key: bool) -> Result<String, String> {
    let mut out = String::new();
    match chars.peek().copied() {
        Some('"') => {
            chars.next();
            loop {
                match chars.next() {
                    Some('\\') => match chars.next() {
                        Some('n') => out.push('\n'),
                        Some(c) => out.push(c),
                        None => return Err("unterminated quoted value".into()),
                    },
                    Some('"') => break,
                    Some(c) => out.push(c),
                    None => return Err("unterminated quoted value".into()),
                }
            }
        }
        Some(open @ ('{' | '[')) if !is_key => {
            chars.next();
            let close = if open == '{' { '}' } else { ']' };
            loop {
                match chars.next() {
                    Some(c) if c == close => break,
                    Some(',') => out.push(' '),
                    Some(c) => out.push(c),
                    None => return Err(format!("missing {close:?}")),
                }
            }
            out = out.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        _ => {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || (is_key && c == '=') {
                    break;
                }
                out.push(c);
                chars.next();
            }
        }
    }
    Ok(out)
}

/// Writes every structure as a frame. Plain XYZ when there is nothing for
/// the extended comment line to carry, extended XYZ otherwise.
pub fn write(structures: &[Structure]) -> Result<String, WriteError> {
    let mut out = String::new();
    for structure in structures {
        frame_text(&mut out, structure);
    }
    Ok(out)
}

fn frame_text(out: &mut String, s: &Structure) {
    let atoms = &s.atoms;
    let partial = atoms.occupancies().iter().any(|&o| o != 1.0);
    let info: Vec<&(String, String)> = s
        .info
        .iter()
        .filter(|(k, _)| {
            !k.is_empty()
                && !k.starts_with('_')
                && !k.contains(|c: char| c.is_whitespace() || c == '=' || c == '"')
                && !["lattice", "properties", "pbc"].contains(&k.to_ascii_lowercase().as_str())
                && !TITLE_KEYS.contains(&k.to_ascii_lowercase().as_str())
        })
        .collect();
    let extended = s.lattice.is_some() || partial || !s.columns.is_empty() || !info.is_empty();

    let _ = writeln!(out, "{}", atoms.len());
    if extended {
        let mut comment = Vec::new();
        if let Some(lattice) = s.lattice {
            let numbers: Vec<String> = lattice
                .vectors()
                .iter()
                .flat_map(|v| v.to_array())
                .map(|x| format!("{x}"))
                .collect();
            comment.push(format!("Lattice=\"{}\"", numbers.join(" ")));
        }
        let mut properties = String::from("species:S:1:pos:R:3");
        if partial {
            properties.push_str(":occupancy:R:1");
        }
        for column in &s.columns {
            let (kind, width) = match &column.data {
                ColumnData::Real { width, .. } => ('R', *width),
                ColumnData::Integer { width, .. } => ('I', *width),
                ColumnData::Logical { width, .. } => ('L', *width),
                ColumnData::Text(_) => ('S', 1),
            };
            let name = if column.name == SELECTIVE_DYNAMICS && width == 3 {
                MOVE_MASK.to_owned()
            } else {
                property_name(&column.name)
            };
            let _ = write!(properties, ":{name}:{kind}:{width}");
        }
        comment.push(format!("Properties={properties}"));
        if s.lattice.is_some() {
            let flags: Vec<&str> = s.pbc.iter().map(|&p| if p { "T" } else { "F" }).collect();
            comment.push(format!("pbc=\"{}\"", flags.join(" ")));
        }
        let title = one_line(&s.title);
        if !title.is_empty() {
            comment.push(format!("title={}", quote(&title)));
        }
        for (key, value) in info {
            comment.push(format!("{key}={}", quote(&one_line(value))));
        }
        let _ = writeln!(out, "{}", comment.join(" "));
    } else {
        let _ = writeln!(out, "{}", one_line(&s.title));
    }

    for i in 0..atoms.len() {
        let p = atoms.positions()[i];
        let _ = write!(
            out,
            "{:<2} {:>16.10} {:>16.10} {:>16.10}",
            atoms.elements()[i].symbol(),
            p.x,
            p.y,
            p.z
        );
        if partial {
            let _ = write!(out, " {:.6}", atoms.occupancies()[i]);
        }
        for column in &s.columns {
            match &column.data {
                ColumnData::Real { width, values } => {
                    for v in &values[i * width..(i + 1) * width] {
                        let _ = write!(out, " {v:>16.10}");
                    }
                }
                ColumnData::Integer { width, values } => {
                    for v in &values[i * width..(i + 1) * width] {
                        let _ = write!(out, " {v}");
                    }
                }
                ColumnData::Logical { width, values } => {
                    for &v in &values[i * width..(i + 1) * width] {
                        out.push_str(if v { " T" } else { " F" });
                    }
                }
                ColumnData::Text(values) => {
                    let text: String = values[i]
                        .chars()
                        .map(|c| if c.is_whitespace() { '_' } else { c })
                        .collect();
                    let _ = write!(out, " {}", if text.is_empty() { "_" } else { &text });
                }
            }
        }
        out.push('\n');
    }
}

fn property_name(name: &str) -> String {
    let clean: String =
        name.chars().map(|c| if c.is_whitespace() || c == ':' { '_' } else { c }).collect();
    if clean.is_empty() { "column".into() } else { clean }
}

fn quote(value: &str) -> String {
    if !value.is_empty()
        && !value.contains(|c: char| c.is_whitespace() || c == '=' || c == '"' || c == '\\')
    {
        return value.to_owned();
    }
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_xyz_frames() {
        let text = "3\nwater\nO 0 0 0\nH 0.96 0 0\n1 -0.24 0.93 0\n\n2\nsecond frame\nC 0 0 0 0.1\nO 0 0 1.13 -0.1\n";
        let mut warnings = Vec::new();
        let frames = read(text, &mut warnings).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].title, "water");
        assert_eq!(frames[0].formula(), "H2O");
        assert!(!frames[0].is_periodic());
        assert_eq!(frames[1].atoms.positions()[1].z, 1.13);
        assert!(warnings.iter().any(|w| w.contains("ignored")), "{warnings:?}");
    }

    const EXTENDED: &str = "\
2
Lattice=\"5.43 0 0 0 5.43 0 0 0 5.43\" Properties=species:S:1:pos:R:3:forces:R:3:move_mask:L:3:tag:I:1 energy=-10.84 pbc=\"T T F\" config_type=\"bulk Si\" relaxed
Si 0.0 0.0 0.0   0.1 0.2 0.3  T T F 7
Si 1.3575 1.3575 1.3575  -0.1 -0.2 -0.3  F F F 8
";

    #[test]
    fn extended_xyz_arrays_and_info() {
        let s = read(EXTENDED, &mut Vec::new()).unwrap().remove(0);
        assert_eq!(s.pbc, [true, true, false]);
        assert!((s.lattice.unwrap().volume() - 5.43_f64.powi(3)).abs() < 1e-9);
        assert_eq!(s.columns.len(), 3);
        assert_eq!(s.columns[0].name, "forces");
        assert_eq!(s.columns[1].name, SELECTIVE_DYNAMICS);
        assert_eq!(s.columns[2].data, ColumnData::Integer { width: 1, values: vec![7, 8] });
        let info: Vec<(&str, &str)> =
            s.info.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(info, [("energy", "-10.84"), ("config_type", "bulk Si"), ("relaxed", "T")]);
        s.validate().unwrap();
    }

    #[test]
    fn extended_xyz_round_trips() {
        let original = read(EXTENDED, &mut Vec::new()).unwrap();
        let text = write(&original).unwrap();
        let again = read(&text, &mut Vec::new()).unwrap().remove(0);
        let a = &original[0];
        assert_eq!(again.lattice, a.lattice, "{text}");
        assert_eq!(again.pbc, a.pbc);
        assert_eq!(again.columns, a.columns);
        assert_eq!(again.info, a.info);
        for (p, q) in a.atoms.positions().iter().zip(again.atoms.positions()) {
            assert!(p.distance(*q) < 1e-9);
        }
    }

    #[test]
    fn partial_occupancy_survives() {
        let text =
            "2\nProperties=species:S:1:pos:R:3:occupancy:R:1\nFe 0 0 0 0.75\nCo 0 0 0 0.25\n";
        let s = read(text, &mut Vec::new()).unwrap().remove(0);
        assert_eq!(s.formula(), "Co0.25Fe0.75");
        let again =
            read(&write(std::slice::from_ref(&s)).unwrap(), &mut Vec::new()).unwrap().remove(0);
        assert_eq!(again.formula(), "Co0.25Fe0.75");
    }

    #[test]
    fn comment_line_syntax() {
        let pairs = key_values(r#"a=1 b = "x \"y\"" c={1 2 3} d=[1, 2,3] flag"#).unwrap();
        let expected =
            [("a", "1"), ("b", "x \"y\""), ("c", "1 2 3"), ("d", "1 2 3"), ("flag", "T")];
        let pairs: Vec<(&str, &str)> =
            pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(pairs, expected);
        assert!(key_values("a=\"open").is_err());
    }
}
