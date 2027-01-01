//! LAMMPS: text dump files (`dump atom`, `dump custom`) as trajectories,
//! data files (`read_data`, `write_data`) as structures.
//!
//! LAMMPS numbers atom types rather than naming elements. A dump's
//! elements come from its `element` column if it has one, else from the
//! types the user gave, else from the masses in a data file next to it;
//! otherwise reading stops with [`ReadError::LammpsTypes`], so the user can
//! be asked. A data file's elements come from the comments or masses of
//! its `Masses` section, unless the user gave the types.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};

use glam::{DMat3, DVec3};
use mergen3d_core::{Bond, BondOrder, Column, ColumnData, Element, Lattice, Structure};

use crate::text::{ElementSites, Lines, real};
use crate::trajectory::{
    Data, Frame, LineReader, Motion, Scan, VelocityUnit, fast_real, parse_rows, short,
    split_through,
};
use crate::{Format, ReadError, ReadOptions, WriteError};

/// The per-atom column holding the LAMMPS atom type.
pub const TYPE_COLUMN: &str = "type";

/// A `Masses` row: type, mass, and the element it names or suggests.
type MassRow = (u32, f64, Option<Element>);
/// Rows of a data file section: line number, values, comment.
type Rows<'a> = Vec<(usize, &'a str, &'a str)>;

/// What every frame of a dump shares.
#[derive(Debug)]
pub(crate) struct DumpLayout {
    atoms: usize,
    slots: Slots,
    /// From `ITEM: UNITS`, which LAMMPS writes once.
    velocity_unit: Option<VelocityUnit>,
}

/// Where each atom of a frame goes: atoms are kept in the order of their
/// ids, whatever order a frame lists them in.
#[derive(Debug)]
enum Slots {
    /// No id column: atoms in file order.
    Rows,
    /// Slot per id (`u32::MAX` for ids not in the run).
    Ids(Vec<u32>),
    Map(HashMap<i64, u32>),
}

impl Slots {
    fn get(&self, row: usize, id: i64) -> Option<usize> {
        match self {
            Self::Rows => Some(row),
            Self::Ids(slots) => {
                let slot = *slots.get(usize::try_from(id).ok()?)?;
                (slot != u32::MAX).then_some(slot as usize)
            }
            Self::Map(slots) => slots.get(&id).map(|&s| s as usize),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coords {
    /// `x y z`: Cartesian, wrapped into the box.
    Wrapped,
    /// `xs ys zs`: fractions of the box.
    Scaled,
    /// `xu yu zu`: Cartesian, unwrapped.
    Unwrapped,
    /// `xsu ysu zsu`.
    ScaledUnwrapped,
}

/// What each value of an atom line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Other,
    Id,
    Type,
    Element,
    Coordinate(usize),
    Image(usize),
}

#[derive(Clone, Debug)]
struct Columns {
    roles: Vec<Role>,
    coords: Coords,
    has_id: bool,
    has_type: bool,
    has_element: bool,
    has_images: bool,
    /// The values `vx vy vz`, and `mass`.
    velocity: Option<[usize; 3]>,
    mass: Option<usize>,
}

/// The `ITEM:` lines before a frame's atoms.
#[derive(Debug)]
struct Header {
    step: Option<i64>,
    atoms: usize,
    lattice: Lattice,
    origin: DVec3,
    pbc: [bool; 3],
    columns: Columns,
    velocity_unit: Option<VelocityUnit>,
}

/// Lines from a file being indexed or from a frame's text.
trait LineSource {
    fn next(&mut self) -> Result<Option<&str>, Scan>;
}

impl<R: Read> LineSource for LineReader<R> {
    fn next(&mut self) -> Result<Option<&str>, Scan> {
        self.next_text()
    }
}

impl LineSource for Lines<'_> {
    fn next(&mut self) -> Result<Option<&str>, Scan> {
        Ok(self.next_line())
    }
}

fn bad(message: impl Into<String>) -> Scan {
    Scan::Bad(message.into())
}

/// Reads the header of the next frame; `None` at the end of the file.
fn read_header(source: &mut impl LineSource) -> Result<Option<Header>, Scan> {
    let mut line = loop {
        match source.next()? {
            None => return Ok(None),
            Some(l) if l.trim().is_empty() => {}
            Some(l) => break l.to_owned(),
        }
    };
    let (mut step, mut atoms, mut cell) = (None, None, None);
    let mut velocity_unit = None;
    'items: loop {
        let item = line
            .trim()
            .strip_prefix("ITEM:")
            .ok_or_else(|| bad(format!("expected an ITEM: line, found {:?}", short(&line))))?
            .trim()
            .to_owned();
        let upper = item.to_ascii_uppercase();
        if upper.starts_with("ATOMS") {
            let columns = parse_columns(&item[5..]).map_err(Scan::Bad)?;
            let atoms = atoms.ok_or_else(|| bad("the frame has no NUMBER OF ATOMS"))?;
            let (lattice, origin, pbc) = cell.ok_or_else(|| bad("the frame has no BOX BOUNDS"))?;
            return Ok(Some(Header { step, atoms, lattice, origin, pbc, columns, velocity_unit }));
        } else if upper.starts_with("TIMESTEP") {
            let text = value(source, "timestep")?;
            step = Some(text.parse::<i64>().map_err(|_| bad(format!("timestep {text:?}")))?);
        } else if upper.starts_with("NUMBER OF ATOMS") {
            let text = value(source, "number of atoms")?;
            atoms = Some(text.parse::<usize>().map_err(|_| bad(format!("atom count {text:?}")))?);
        } else if upper.starts_with("BOX BOUNDS") {
            let rows = [value(source, "box")?, value(source, "box")?, value(source, "box")?];
            cell = Some(parse_box(&item[10..], &rows).map_err(Scan::Bad)?);
        } else if upper.starts_with("UNITS") {
            velocity_unit = match value(source, "units")?.to_ascii_lowercase().as_str() {
                "real" => Some(VelocityUnit::AngstromPerFs),
                "metal" => Some(VelocityUnit::AngstromPerPs),
                _ => None,
            };
        } else {
            // ITEM: TIME and others: skip to the next item.
            loop {
                let next =
                    source.next()?.ok_or_else(|| bad("the file ends inside a frame header"))?;
                if next.trim_start().starts_with("ITEM:") {
                    line = next.to_owned();
                    continue 'items;
                }
            }
        }
        line = source.next()?.ok_or_else(|| bad("the file ends inside a frame header"))?.to_owned();
    }
}

/// The line after an `ITEM:` line.
fn value(source: &mut impl LineSource, what: &str) -> Result<String, Scan> {
    Ok(source
        .next()?
        .ok_or_else(|| bad(format!("the file ends before the {what}")))?
        .trim()
        .to_owned())
}

/// The box from `ITEM: BOX BOUNDS` flags and its three lines: the cell,
/// where its corner is, and which directions are periodic.
fn parse_box(flags: &str, rows: &[String; 3]) -> Result<(Lattice, DVec3, [bool; 3]), String> {
    let flags: Vec<&str> = flags.split_whitespace().collect();
    let codes: Vec<&str> = flags
        .iter()
        .copied()
        .filter(|f| f.len() == 2 && f.bytes().all(|b| b"pfsm".contains(&b)))
        .collect();
    let pbc = match codes[..] {
        [a, b, c] => [a == "pp", b == "pp", c == "pp"],
        _ => [true; 3],
    };
    let numbers = |row: &str| -> Result<Vec<f64>, String> {
        row.split_whitespace()
            .map(|t| real(t).ok_or_else(|| format!("{t:?} in the box is not a number")))
            .collect()
    };
    let rows = [numbers(&rows[0])?, numbers(&rows[1])?, numbers(&rows[2])?];
    let need = |n: usize| {
        if rows.iter().all(|r| r.len() >= n) {
            Ok(())
        } else {
            Err(format!("each box line needs {n} numbers"))
        }
    };
    let (a, b, c, origin) = if flags.contains(&"abc") {
        // General triclinic: each line is a cell vector and a corner coordinate.
        need(4)?;
        let v = |r: &[f64]| DVec3::new(r[0], r[1], r[2]);
        (v(&rows[0]), v(&rows[1]), v(&rows[2]), DVec3::new(rows[0][3], rows[1][3], rows[2][3]))
    } else if flags.contains(&"xy") {
        need(3)?;
        let (xy, xz, yz) = (rows[0][2], rows[1][2], rows[2][2]);
        let xlo = rows[0][0] - 0f64.min(xy).min(xz).min(xy + xz);
        let xhi = rows[0][1] - 0f64.max(xy).max(xz).max(xy + xz);
        let ylo = rows[1][0] - 0f64.min(yz);
        let yhi = rows[1][1] - 0f64.max(yz);
        let (zlo, zhi) = (rows[2][0], rows[2][1]);
        (
            DVec3::new(xhi - xlo, 0.0, 0.0),
            DVec3::new(xy, yhi - ylo, 0.0),
            DVec3::new(xz, yz, zhi - zlo),
            DVec3::new(xlo, ylo, zlo),
        )
    } else {
        need(2)?;
        (
            DVec3::new(rows[0][1] - rows[0][0], 0.0, 0.0),
            DVec3::new(0.0, rows[1][1] - rows[1][0], 0.0),
            DVec3::new(0.0, 0.0, rows[2][1] - rows[2][0]),
            DVec3::new(rows[0][0], rows[1][0], rows[2][0]),
        )
    };
    let lattice = Lattice::new(a, b, c).map_err(|e| format!("the box is invalid: {e}"))?;
    Ok((lattice, origin, pbc))
}

/// The column names after `ITEM: ATOMS`.
fn parse_columns(names: &str) -> Result<Columns, String> {
    let names: Vec<&str> = names.split_whitespace().collect();
    let at = |n: &str| names.iter().position(|x| *x == n);
    let triple = |a: &str, b: &str, c: &str| Some([at(a)?, at(b)?, at(c)?]);
    let (xyz, coords) = triple("x", "y", "z")
        .map(|t| (t, Coords::Wrapped))
        .or_else(|| triple("xs", "ys", "zs").map(|t| (t, Coords::Scaled)))
        .or_else(|| triple("xu", "yu", "zu").map(|t| (t, Coords::Unwrapped)))
        .or_else(|| triple("xsu", "ysu", "zsu").map(|t| (t, Coords::ScaledUnwrapped)))
        .ok_or("the atoms need x y z, xs ys zs, xu yu zu or xsu ysu zsu columns")?;
    let mut roles = vec![Role::Other; names.len()];
    for (axis, &k) in xyz.iter().enumerate() {
        roles[k] = Role::Coordinate(axis);
    }
    let images = triple("ix", "iy", "iz");
    if let Some(images) = images {
        for (axis, &k) in images.iter().enumerate() {
            roles[k] = Role::Image(axis);
        }
    }
    let mut set = |name: &str, role: Role| at(name).inspect(|&k| roles[k] = role).is_some();
    let has_id = set("id", Role::Id);
    let has_type = set("type", Role::Type);
    let has_element = set("element", Role::Element);
    Ok(Columns {
        roles,
        coords,
        has_id,
        has_type,
        has_element,
        has_images: images.is_some(),
        velocity: triple("vx", "vy", "vz"),
        mass: at("mass"),
    })
}

/// One atom line.
#[derive(Clone, Copy, Debug)]
struct Row {
    id: i64,
    position: DVec3,
    image: [i32; 3],
}

impl Header {
    /// Whether frames carry image counts: given, or from unwrapped coordinates.
    fn has_images(&self) -> bool {
        self.columns.has_images
            || matches!(self.columns.coords, Coords::Unwrapped | Coords::ScaledUnwrapped)
    }

    /// Reads an atom line into a Cartesian position relative to the box
    /// corner, wrapped into the cell when the file gives it unwrapped.
    fn row(&self, matrix: &DMat3, inverse: &DMat3, line: &str) -> Result<Row, String> {
        let roles = &self.columns.roles;
        let mut row = Row { id: 0, position: DVec3::ZERO, image: [0; 3] };
        let mut raw = [0.0; 3];
        let mut count = 0;
        for (k, token) in line.split_ascii_whitespace().enumerate() {
            match roles.get(k) {
                Some(Role::Id) => {
                    row.id = token.parse().map_err(|_| format!("id {token:?}"))?;
                }
                Some(Role::Coordinate(axis)) => {
                    raw[*axis] =
                        fast_real(token).ok_or_else(|| format!("{token:?} is not a number"))?;
                }
                Some(Role::Image(axis)) => {
                    row.image[*axis] =
                        token.parse().map_err(|_| format!("image flag {token:?}"))?;
                }
                _ => {}
            }
            count = k + 1;
        }
        if count < roles.len() {
            return Err(format!("expected {} values, found {count}", roles.len()));
        }
        let raw = DVec3::from_array(raw);
        row.position = match self.columns.coords {
            Coords::Wrapped => raw - self.origin,
            Coords::Scaled => *matrix * raw,
            Coords::Unwrapped | Coords::ScaledUnwrapped => {
                let fraction = if self.columns.coords == Coords::Unwrapped {
                    *inverse * (raw - self.origin)
                } else {
                    raw
                };
                let mut wrapped = fraction.to_array();
                for axis in 0..3 {
                    if self.pbc[axis] {
                        let cells = wrapped[axis].floor();
                        wrapped[axis] -= cells;
                        // Images of the file plus those of unwrapping.
                        row.image[axis] += cells as i32;
                    }
                }
                *matrix * DVec3::from_array(wrapped)
            }
        };
        Ok(row)
    }
}

/// Reads the first frame of a dump.
pub(crate) fn open_dump(
    data: &Data,
    path: &Path,
    options: &ReadOptions,
    warnings: &mut Vec<String>,
) -> Result<(DumpLayout, Structure, (u64, u64)), ReadError> {
    let error = |scan: Scan| match scan {
        Scan::Io(e) => ReadError::Io(e),
        Scan::Bad(m) => ReadError::parse(m),
    };
    let mut lines = data.reader(0)?;
    let start = lines.position();
    let header = read_header(&mut lines)
        .map_err(error)?
        .ok_or_else(|| ReadError::parse("the file holds no frames"))?;
    let found = lines.skip_lines(header.atoms)?;
    if found < header.atoms {
        return Err(ReadError::parse(format!(
            "the first frame ends after {found} of {} atom lines",
            header.atoms
        )));
    }
    let end = lines.position();
    let bytes = data.read((start, end))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = Lines::new(&text);
    read_header(&mut lines).map_err(error)?;
    let columns = &header.columns;
    // The first frame's rows with their types and elements.
    let parsed = parse_rows(
        lines.rest().as_bytes(),
        || (),
        |_, line| {
            let mut kind = 0u32;
            let mut element = None;
            for (k, token) in line.split_ascii_whitespace().enumerate() {
                match columns.roles.get(k) {
                    Some(Role::Type) => {
                        kind = token.parse().map_err(|_| format!("type {token:?}"))?;
                    }
                    Some(Role::Element) => {
                        element = Some(
                            Element::from_symbol(token)
                                .or_else(|| Element::from_label(token))
                                .unwrap_or(Element::DUMMY),
                        );
                    }
                    _ => {}
                }
            }
            let id = if columns.has_id {
                line.split_ascii_whitespace()
                    .nth(columns.roles.iter().position(|r| *r == Role::Id).unwrap_or(0))
                    .and_then(|t| t.parse::<i64>().ok())
                    .ok_or("an atom line has no id")?
            } else {
                0
            };
            Ok((id, kind, element))
        },
    )
    .map_err(ReadError::parse)?;
    if parsed.len() != header.atoms {
        return Err(ReadError::parse(format!(
            "the first frame has {} atom lines, not {}",
            parsed.len(),
            header.atoms
        )));
    }
    // Atoms go in the order of their ids.
    let mut order: Vec<usize> = (0..parsed.len()).collect();
    let slots = if columns.has_id {
        order.sort_by_key(|&row| parsed[row].0);
        if let Some(pair) = order.windows(2).find(|w| parsed[w[0]].0 == parsed[w[1]].0) {
            return Err(ReadError::parse(format!("atom id {} comes twice", parsed[pair[0]].0)));
        }
        let ids = order.iter().map(|&row| parsed[row].0);
        let (low, high) = (parsed[order[0]].0, parsed[*order.last().unwrap_or(&0)].0);
        if low >= 0 && (high as u64) < 4 * parsed.len() as u64 + 1024 {
            let mut slots = vec![u32::MAX; high as usize + 1];
            for (slot, id) in ids.enumerate() {
                slots[id as usize] = slot as u32;
            }
            Slots::Ids(slots)
        } else {
            Slots::Map(ids.enumerate().map(|(slot, id)| (id, slot as u32)).collect())
        }
    } else {
        Slots::Rows
    };
    let layout = DumpLayout { atoms: header.atoms, slots, velocity_unit: header.velocity_unit };
    let frame = layout.decode(&bytes).map_err(ReadError::parse)?;

    let types: Vec<u32> = order.iter().map(|&row| parsed[row].1).collect();
    let elements: Vec<Element> = if columns.has_element {
        let elements: Vec<Element> =
            order.iter().map(|&row| parsed[row].2.unwrap_or(Element::DUMMY)).collect();
        let unknown = elements.iter().filter(|e| e.is_dummy()).count();
        if unknown > 0 {
            warnings.push(format!("{unknown} atoms with an unknown element are shown as dummies"));
        }
        elements
    } else if columns.has_type {
        let map = type_elements(&types, path, options, warnings)?;
        types.iter().map(|&t| map[t as usize - 1]).collect()
    } else {
        warnings.push("the dump has no type or element column; atoms are shown as dummies".into());
        vec![Element::DUMMY; header.atoms]
    };

    let title = match header.step {
        Some(step) => format!("LAMMPS dump, timestep {step}"),
        None => "LAMMPS dump".into(),
    };
    let mut structure = Structure::crystal(title, header.lattice);
    structure.pbc = header.pbc;
    let mut sites = ElementSites::default();
    for (position, element) in frame.positions.iter().zip(&elements) {
        let site = sites.get(&mut structure, *element, 1.0);
        structure.push_atom(*position, site);
    }
    if columns.has_type {
        let values = types.iter().map(|&t| i64::from(t)).collect();
        structure.columns.push(Column {
            name: TYPE_COLUMN.into(),
            data: ColumnData::Integer { width: 1, values },
        });
    }
    Ok((layout, structure, (start, end)))
}

/// Elements of types 1, 2, …: from the user, else from the masses of a
/// data file next to the dump.
fn type_elements(
    types: &[u32],
    dump: &Path,
    options: &ReadOptions,
    warnings: &mut Vec<String>,
) -> Result<Vec<Element>, ReadError> {
    let mut distinct = types.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.first() == Some(&0) {
        return Err(ReadError::parse("atom types start at 1; this dump has type 0"));
    }
    let highest = distinct.last().copied().unwrap_or(0) as usize;
    if !options.lammps_types.is_empty() {
        if options.lammps_types.len() < highest {
            return Err(ReadError::LammpsTypes { types: distinct, guesses: Vec::new() });
        }
        return Ok(options.lammps_types.clone());
    }
    let nearby = masses_nearby(dump);
    let guesses: Vec<Option<Element>> = (1..=highest as u32)
        .map(|t| {
            nearby
                .as_ref()
                .and_then(|(_, masses)| masses.iter().find(|m| m.0 == t))
                .and_then(|m| m.2)
        })
        .collect();
    match (nearby, guesses.iter().copied().collect::<Option<Vec<Element>>>()) {
        (Some((file, _)), Some(elements)) => {
            let named: Vec<String> = distinct
                .iter()
                .map(|&t| format!("{t} = {}", elements[t as usize - 1].symbol()))
                .collect();
            warnings.push(format!("atom types from the masses in {file}: {}", named.join(", ")));
            Ok(elements)
        }
        _ => Err(ReadError::LammpsTypes { types: distinct, guesses }),
    }
}

/// The element of a mass in u: the nearest within 0.1 u. A mass of exactly
/// 1 is taken for reduced (Lennard-Jones) units, not hydrogen.
pub fn element_from_mass(mass: f64) -> Option<Element> {
    if (mass - 1.0).abs() < 1e-12 {
        return None;
    }
    let best = Element::all()
        .min_by(|a, b| (a.mass() - mass).abs().total_cmp(&(b.mass() - mass).abs()))?;
    ((best.mass() - mass).abs() <= 0.1).then_some(best)
}

/// The rows of a data file's `Masses` section: type, mass, and the element
/// its comment names or its mass suggests.
fn parse_masses(text: &str) -> Vec<MassRow> {
    let mut lines = text.lines();
    if !lines.any(|l| strip_comment(l).0 == "Masses") {
        return Vec::new();
    }
    let mut masses = Vec::new();
    for line in lines {
        let (body, comment) = strip_comment(line);
        if body.is_empty() {
            if masses.is_empty() {
                continue;
            }
            break;
        }
        match mass_row(body, comment) {
            Some(row) => masses.push(row),
            None => break,
        }
    }
    masses
}

/// `1 15.9994 # O` → type, mass, and the element the comment names or the
/// mass suggests.
fn mass_row(body: &str, comment: &str) -> Option<MassRow> {
    let mut tokens = body.split_whitespace();
    let kind = tokens.next()?.parse::<u32>().ok()?;
    let mass = real(tokens.next()?)?;
    let named = comment.split_whitespace().next().and_then(Element::from_symbol);
    Some((kind, mass, named.or_else(|| element_from_mass(mass))))
}

/// A line without its `#` comment, trimmed, and the comment.
fn strip_comment(line: &str) -> (&str, &str) {
    match line.split_once('#') {
        Some((body, comment)) => (body.trim(), comment.trim()),
        None => (line.trim(), ""),
    }
}

/// Whether a file is named like a LAMMPS data file.
fn is_data_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    let name = name.to_ascii_lowercase();
    name.starts_with("data.") || [".data", ".lmp", ".lammps"].iter().any(|e| name.ends_with(e))
}

/// The masses of a data file next to `dump`, one with the same stem first.
fn masses_nearby(dump: &Path) -> Option<(String, Vec<MassRow>)> {
    let dir = dump.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let stem = dump.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_data_name(p))
        .collect();
    candidates.sort_by_key(|p| {
        let same = p.file_stem().is_some_and(|s| s.to_string_lossy().to_ascii_lowercase() == stem);
        (!same, p.clone())
    });
    for file in candidates.iter().take(16) {
        let mut head = Vec::new();
        std::fs::File::open(file).ok()?.take(8 << 20).read_to_end(&mut head).ok()?;
        let masses = parse_masses(&String::from_utf8_lossy(&head));
        if !masses.is_empty() {
            let name =
                file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            return Some((name, masses));
        }
    }
    None
}

impl DumpLayout {
    /// Finds the next frame.
    pub(crate) fn scan<R: Read>(
        &self,
        lines: &mut LineReader<R>,
    ) -> Result<Option<(u64, u64)>, Scan> {
        let start = lines.position();
        let Some(header) = read_header(lines)? else { return Ok(None) };
        if header.atoms != self.atoms {
            return Err(bad(format!("it has {} atoms, not {}", header.atoms, self.atoms)));
        }
        let found = lines.skip_lines(header.atoms)?;
        if found < header.atoms {
            return Err(bad(format!("the file ends after {found} of {} atom lines", header.atoms)));
        }
        Ok(Some((start, lines.position())))
    }

    /// Decodes one frame.
    pub(crate) fn decode(&self, bytes: &[u8]) -> Result<Frame, String> {
        let (head, rows) = split_through(bytes, |l| l.trim_start().starts_with("ITEM: ATOMS"))?;
        let mut lines = Lines::new(head);
        let header = match read_header(&mut lines) {
            Ok(Some(header)) => header,
            Ok(None) => return Err("the frame is empty".into()),
            Err(Scan::Bad(m)) => return Err(m),
            Err(Scan::Io(e)) => return Err(e.to_string()),
        };
        if header.atoms != self.atoms {
            return Err(format!("it has {} atoms, not {}", header.atoms, self.atoms));
        }
        let matrix = header.lattice.matrix();
        let inverse = matrix.inverse();
        let rows = parse_rows(rows, || (), |_, line| header.row(&matrix, &inverse, line))?;
        if rows.len() != self.atoms {
            return Err(format!("{} atom lines, not {}", rows.len(), self.atoms));
        }
        let mut positions = vec![DVec3::ZERO; self.atoms];
        let mut images = header.has_images().then(|| vec![[0; 3]; self.atoms]);
        let mut filled = vec![false; self.atoms];
        for (i, row) in rows.iter().enumerate() {
            let slot = self
                .slots
                .get(i, row.id)
                .ok_or_else(|| format!("atom id {} is not in the first frame", row.id))?;
            if std::mem::replace(&mut filled[slot], true) {
                return Err(format!("atom id {} comes twice", row.id));
            }
            positions[slot] = row.position;
            if let Some(images) = &mut images {
                images[slot] = row.image;
            }
        }
        Ok(Frame {
            positions,
            lattice: Some(header.lattice),
            step: header.step,
            images,
            ..Frame::default()
        })
    }

    /// The velocities of one frame, when it has `vx vy vz`.
    pub(crate) fn motion(&self, bytes: &[u8]) -> Result<Option<Motion>, String> {
        let (head, rows) = split_through(bytes, |l| l.trim_start().starts_with("ITEM: ATOMS"))?;
        let columns = match read_header(&mut Lines::new(head)) {
            Ok(Some(header)) => header.columns,
            Ok(None) => return Err("the frame is empty".into()),
            Err(Scan::Bad(m)) => return Err(m),
            Err(Scan::Io(e)) => return Err(e.to_string()),
        };
        let Some(at) = columns.velocity else { return Ok(None) };
        let rows = parse_rows(
            rows,
            || (),
            |(), line| {
                let (mut id, mut v, mut mass) = (0i64, [0.0; 3], 0.0);
                for (k, token) in line.split_ascii_whitespace().enumerate() {
                    let number =
                        || fast_real(token).ok_or_else(|| format!("{token:?} is not a number"));
                    if let Some(axis) = at.iter().position(|&a| a == k) {
                        v[axis] = number()?;
                    } else if Some(k) == columns.mass {
                        mass = number()?;
                    } else if columns.roles.get(k) == Some(&Role::Id) {
                        id = token.parse().map_err(|_| format!("id {token:?}"))?;
                    }
                }
                Ok((id, DVec3::from_array(v), mass))
            },
        )?;
        let mut velocities = vec![DVec3::ZERO; self.atoms];
        let mut masses = columns.mass.map(|_| vec![0.0; self.atoms]);
        for (i, &(id, v, mass)) in rows.iter().enumerate() {
            let slot = self
                .slots
                .get(i, id)
                .filter(|s| *s < self.atoms)
                .ok_or_else(|| format!("atom id {id} is not in the first frame"))?;
            velocities[slot] = v;
            if let Some(masses) = &mut masses {
                masses[slot] = mass;
            }
        }
        Ok(Some(Motion { velocities, unit: self.velocity_unit, masses }))
    }
}

/// Atom styles read from data files: the columns of type and x.
fn style_columns(style: &str) -> Option<(usize, usize, usize)> {
    // (type column, x column, values before image flags)
    Some(match style {
        "atomic" => (1, 2, 5),
        "charge" => (1, 3, 6),
        "full" => (2, 4, 7),
        "molecular" | "bond" | "angle" => (2, 3, 6),
        "sphere" => (1, 4, 7),
        _ => return None,
    })
}

const SECTIONS: [&str; 24] = [
    "Atoms",
    "Velocities",
    "Masses",
    "Ellipsoids",
    "Lines",
    "Triangles",
    "Bodies",
    "Bonds",
    "Angles",
    "Dihedrals",
    "Impropers",
    "Pair Coeffs",
    "PairIJ Coeffs",
    "Bond Coeffs",
    "Angle Coeffs",
    "Dihedral Coeffs",
    "Improper Coeffs",
    "BondBond Coeffs",
    "BondAngle Coeffs",
    "MiddleBondTorsion Coeffs",
    "EndBondTorsion Coeffs",
    "AngleTorsion Coeffs",
    "AngleAngleTorsion Coeffs",
    "AngleAngle Coeffs",
];

/// Reads a data file.
pub fn read_data(
    text: &str,
    options: &ReadOptions,
    warnings: &mut Vec<String>,
) -> Result<Structure, ReadError> {
    let mut lines = Lines::new(text);
    let title = lines.next_line().unwrap_or("").trim().to_owned();
    let (mut atoms, mut types) = (None, None);
    let mut bounds = [[0.0, 0.0]; 3];
    let mut tilt = DVec3::ZERO;
    let mut sections: HashMap<&str, (String, Rows)> = HashMap::new();
    let mut current: Option<&str> = None;
    while let Some(line) = lines.next_line() {
        let number = lines.number();
        let (body, comment) = strip_comment(line);
        if body.is_empty() {
            continue;
        }
        if let Some(&section) = SECTIONS.iter().find(|s| **s == body) {
            current = Some(section);
            sections.insert(section, (comment.to_owned(), Vec::new()));
            continue;
        }
        if let Some(section) = current {
            if let Some(rows) = sections.get_mut(section) {
                rows.1.push((number, body, comment));
            }
            continue;
        }
        // Header lines: "8 atoms", "0.0 10.0 xlo xhi", "0 0 0 xy xz yz".
        let tokens: Vec<&str> = body.split_whitespace().collect();
        let tail = |n: usize| tokens[tokens.len().saturating_sub(n)..].join(" ");
        let value = |i: usize| -> Result<f64, ReadError> {
            tokens
                .get(i)
                .and_then(|t| real(t))
                .ok_or_else(|| ReadError::at(number, "expected a number"))
        };
        match tail(2).as_str() {
            "atom types" => types = Some(value(0)? as usize),
            "xlo xhi" => bounds[0] = [value(0)?, value(1)?],
            "ylo yhi" => bounds[1] = [value(0)?, value(1)?],
            "zlo zhi" => bounds[2] = [value(0)?, value(1)?],
            _ if tail(1) == "atoms" => atoms = Some(value(0)? as usize),
            _ if tail(3) == "xy xz yz" => tilt = DVec3::new(value(0)?, value(1)?, value(2)?),
            _ => {}
        }
    }
    let atoms = atoms.ok_or_else(|| ReadError::parse("the header has no atom count"))?;
    let (style_comment, rows) = sections
        .remove("Atoms")
        .ok_or_else(|| ReadError::parse("the file has no Atoms section"))?;
    if rows.len() != atoms {
        return Err(ReadError::parse(format!(
            "the Atoms section has {} rows, the header says {atoms}",
            rows.len()
        )));
    }
    let width = rows.first().map_or(0, |(_, r, _)| r.split_whitespace().count());
    let style = style_comment.split_whitespace().next().map(str::to_owned).unwrap_or_else(|| {
        let base = if width >= 8 { width - 3 } else { width };
        let charge = rows
            .first()
            .and_then(|(_, r, _)| r.split_whitespace().nth(2))
            .is_some_and(|t| t.contains(['.', 'e', 'E', '-']));
        let guess = match base {
            5 => "atomic",
            6 if charge => "charge",
            6 => "molecular",
            _ => "full",
        };
        warnings
            .push(format!("the Atoms section names no style; read as {guess} from its columns"));
        guess.to_owned()
    });
    let (type_at, x_at, needed) = style_columns(&style).ok_or_else(|| {
        ReadError::parse(format!(
            "atom style {style:?} is not read; atomic, charge, full, molecular, bond, angle and \
             sphere are"
        ))
    })?;

    let a = DVec3::new(bounds[0][1] - bounds[0][0], 0.0, 0.0);
    let b = DVec3::new(tilt.x, bounds[1][1] - bounds[1][0], 0.0);
    let c = DVec3::new(tilt.y, tilt.z, bounds[2][1] - bounds[2][0]);
    let origin = DVec3::new(bounds[0][0], bounds[1][0], bounds[2][0]);
    let lattice =
        Lattice::new(a, b, c).map_err(|e| ReadError::parse(format!("the box is invalid: {e}")))?;

    let mut parsed = Vec::with_capacity(atoms);
    for &(number, row, _) in &rows {
        let tokens: Vec<&str> = row.split_whitespace().collect();
        if tokens.len() < needed {
            return Err(ReadError::at(number, format!("expected {needed} values for {style}")));
        }
        let id: i64 = tokens[0].parse().map_err(|_| ReadError::at(number, "the atom id"))?;
        let kind: u32 =
            tokens[type_at].parse().map_err(|_| ReadError::at(number, "the atom type"))?;
        let mut xyz = [0.0; 3];
        for (axis, value) in xyz.iter_mut().enumerate() {
            *value = real(tokens[x_at + axis])
                .ok_or_else(|| ReadError::at(number, "a coordinate is not a number"))?;
        }
        parsed.push((id, kind, DVec3::from_array(xyz) - origin));
    }
    parsed.sort_by_key(|p| p.0);
    if let Some(pair) = parsed.windows(2).find(|w| w[0].0 == w[1].0) {
        return Err(ReadError::parse(format!("atom id {} comes twice", pair[0].0)));
    }

    let highest = parsed.iter().map(|p| p.1).max().unwrap_or(0).max(types.unwrap_or(0) as u32);
    let masses: Vec<MassRow> = sections
        .get("Masses")
        .map(|(_, rows)| {
            rows.iter().filter_map(|&(_, body, comment)| mass_row(body, comment)).collect()
        })
        .unwrap_or_default();
    let elements: Vec<Element> = if options.lammps_types.len() >= highest as usize {
        options.lammps_types.clone()
    } else {
        let guesses: Vec<Option<Element>> =
            (1..=highest).map(|t| masses.iter().find(|m| m.0 == t).and_then(|m| m.2)).collect();
        match guesses.iter().copied().collect::<Option<Vec<_>>>() {
            Some(elements) => elements,
            None => {
                let mut distinct: Vec<u32> = parsed.iter().map(|p| p.1).collect();
                distinct.sort_unstable();
                distinct.dedup();
                return Err(ReadError::LammpsTypes { types: distinct, guesses });
            }
        }
    };

    let mut structure =
        Structure::crystal(if title.is_empty() { "LAMMPS data".into() } else { title }, lattice);
    let mut sites = ElementSites::default();
    let mut slot_of = HashMap::with_capacity(parsed.len());
    for (slot, &(id, kind, position)) in parsed.iter().enumerate() {
        let element = elements.get(kind as usize - 1).copied().unwrap_or(Element::DUMMY);
        let site = sites.get(&mut structure, element, 1.0);
        structure.push_atom(position, site);
        slot_of.insert(id, slot as u32);
    }
    structure.columns.push(Column {
        name: TYPE_COLUMN.into(),
        data: ColumnData::Integer {
            width: 1,
            values: parsed.iter().map(|p| i64::from(p.1)).collect(),
        },
    });
    if let Some((_, rows)) = sections.get("Bonds") {
        for &(number, row, _) in rows {
            let tokens: Vec<&str> = row.split_whitespace().collect();
            let end = |i: usize| -> Result<u32, ReadError> {
                tokens
                    .get(i)
                    .and_then(|t| t.parse::<i64>().ok())
                    .and_then(|id| slot_of.get(&id).copied())
                    .ok_or_else(|| ReadError::at(number, "a bond names an atom that is not there"))
            };
            structure.bonds.push(Bond { a: end(2)?, b: end(3)?, order: BondOrder::Single });
        }
    }
    Ok(structure)
}

/// A cell in LAMMPS's form, a along x and b in the xy plane: the cell
/// vectors as columns, the bounds `lo hi` along x, y and z, and the tilts
/// `xy xz yz` if any.
fn lammps_cell(lattice: &Lattice) -> (DMat3, [[f64; 2]; 3], Option<DVec3>) {
    let [a, b, c] = lattice.vectors();
    let ax = a.length();
    let unit = a / ax;
    let bx = b.dot(unit);
    let by = unit.cross(b).length();
    let cx = c.dot(unit);
    let cy = (b.dot(c) - bx * cx) / by;
    let cz = (c.length_squared() - cx * cx - cy * cy).max(0.0).sqrt();
    let rotated =
        DMat3::from_cols(DVec3::new(ax, 0.0, 0.0), DVec3::new(bx, by, 0.0), DVec3::new(cx, cy, cz));
    let tilted = [bx, cx, cy].iter().any(|t| t.abs() > 1e-10 * ax.max(1.0));
    (rotated, [[0.0, ax], [0.0, by], [0.0, cz]], tilted.then(|| DVec3::new(bx, cx, cy)))
}

/// Writes a LAMMPS dump frame by frame (`id type element x y z`, or
/// `xu yu zu` for unwrapped positions), so a long run never sits in memory.
/// Types number the elements in the order they first appear; a crystal's
/// cell is turned into LAMMPS's form as in data files, and a molecule gets
/// a box 5 Å around each frame.
#[derive(Debug)]
pub struct DumpWriter<W> {
    out: W,
    elements: Vec<Element>,
    types: Vec<usize>,
    pbc: [bool; 3],
    unwrapped: bool,
}

impl<W: std::io::Write> DumpWriter<W> {
    pub fn new(first: &Structure, unwrapped: bool, out: W) -> Self {
        let elements = first.atoms.elements().to_vec();
        let mut kinds: Vec<Element> = Vec::new();
        let types = elements
            .iter()
            .map(|e| match kinds.iter().position(|k| k == e) {
                Some(k) => k + 1,
                None => {
                    kinds.push(*e);
                    kinds.len()
                }
            })
            .collect();
        let pbc = if first.lattice.is_some() { first.pbc } else { [false; 3] };
        Self { out, elements, types, pbc, unwrapped }
    }

    /// Writes the next frame: Cartesian positions in the first structure's
    /// order, the frame's cell (or none) and the run's step.
    pub fn frame(
        &mut self,
        step: i64,
        lattice: Option<&Lattice>,
        positions: &[DVec3],
    ) -> Result<(), WriteError> {
        if positions.len() != self.elements.len() {
            return Err(WriteError::Unsupported {
                format: Format::LammpsData,
                what: format!(
                    "a frame of {} atoms in a run of {}",
                    positions.len(),
                    self.elements.len()
                ),
            });
        }
        let mut text = String::with_capacity(positions.len() * 48 + 256);
        let _ =
            write!(text, "ITEM: TIMESTEP\n{step}\nITEM: NUMBER OF ATOMS\n{}\n", positions.len());
        let flags: Vec<&str> = self.pbc.iter().map(|&p| if p { "pp" } else { "ff" }).collect();
        let flags = flags.join(" ");
        let placed: Vec<DVec3> = match lattice {
            Some(lattice) => {
                let (rotated, bounds, tilt) = lammps_cell(lattice);
                match tilt {
                    Some(t) => {
                        let (xy, xz, yz) = (t.x, t.y, t.z);
                        let low = 0f64.min(xy).min(xz).min(xy + xz);
                        let high = 0f64.max(xy).max(xz).max(xy + xz);
                        let _ = writeln!(text, "ITEM: BOX BOUNDS xy xz yz {flags}");
                        let _ = writeln!(
                            text,
                            "{:.10} {:.10} {xy:.10}",
                            bounds[0][0] + low,
                            bounds[0][1] + high
                        );
                        let _ = writeln!(
                            text,
                            "{:.10} {:.10} {xz:.10}",
                            bounds[1][0] + 0f64.min(yz),
                            bounds[1][1] + 0f64.max(yz)
                        );
                        let _ =
                            writeln!(text, "{:.10} {:.10} {yz:.10}", bounds[2][0], bounds[2][1]);
                    }
                    None => {
                        let _ = writeln!(text, "ITEM: BOX BOUNDS {flags}");
                        for [lo, hi] in bounds {
                            let _ = writeln!(text, "{lo:.10} {hi:.10}");
                        }
                    }
                }
                positions.iter().map(|&p| rotated * lattice.to_fractional(p)).collect()
            }
            None => {
                let low = positions.iter().fold(DVec3::splat(f64::INFINITY), |m, p| m.min(*p));
                let high = positions.iter().fold(DVec3::splat(f64::NEG_INFINITY), |m, p| m.max(*p));
                let (low, high) = if positions.is_empty() {
                    (DVec3::ZERO, DVec3::ZERO)
                } else {
                    (low - 5.0, high + 5.0)
                };
                let _ = writeln!(text, "ITEM: BOX BOUNDS {flags}");
                for axis in 0..3 {
                    let _ = writeln!(text, "{:.10} {:.10}", low[axis], high[axis]);
                }
                positions.to_vec()
            }
        };
        let names = if self.unwrapped { "xu yu zu" } else { "x y z" };
        let _ = writeln!(text, "ITEM: ATOMS id type element {names}");
        for (i, p) in placed.iter().enumerate() {
            let _ = writeln!(
                text,
                "{} {} {} {:.8} {:.8} {:.8}",
                i + 1,
                self.types[i],
                self.elements[i].symbol(),
                p.x,
                p.y,
                p.z
            );
        }
        self.out.write_all(text.as_bytes())?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<W, WriteError> {
        self.out.flush()?;
        Ok(self.out)
    }
}

/// Writes a data file (atom style atomic, with bonds when the structure
/// lists them). A crystal's cell is turned into LAMMPS's form, a along x
/// and b in the xy plane; a molecule gets a box 5 Å around it.
pub fn write_data(structure: &Structure) -> Result<String, WriteError> {
    if structure.atoms.occupancies().iter().any(|&o| o < 1.0) {
        return Err(WriteError::Unsupported {
            format: Format::LammpsData,
            what: "partially occupied sites".into(),
        });
    }
    let elements = structure.atoms.elements();
    let mut kinds: Vec<Element> = Vec::new();
    for &element in elements {
        if !kinds.contains(&element) {
            kinds.push(element);
        }
    }
    let (bounds, tilt, positions): ([[f64; 2]; 3], Option<DVec3>, Vec<DVec3>) =
        match structure.lattice {
            Some(lattice) => {
                let (rotated, bounds, tilt) = lammps_cell(&lattice);
                let positions = structure
                    .atoms
                    .positions()
                    .iter()
                    .map(|&p| rotated * lattice.to_fractional(p))
                    .collect();
                (bounds, tilt, positions)
            }
            None => {
                let positions = structure.atoms.positions().to_vec();
                let low = positions.iter().fold(DVec3::splat(f64::INFINITY), |m, p| m.min(*p));
                let high = positions.iter().fold(DVec3::splat(f64::NEG_INFINITY), |m, p| m.max(*p));
                let (low, high) =
                    if positions.is_empty() { (DVec3::ZERO, DVec3::ZERO) } else { (low, high) };
                let pad = 5.0;
                (
                    [
                        [low.x - pad, high.x + pad],
                        [low.y - pad, high.y + pad],
                        [low.z - pad, high.z + pad],
                    ],
                    None,
                    positions,
                )
            }
        };
    let mut out = String::new();
    let title = crate::text::one_line(&structure.title);
    let _ = writeln!(
        out,
        "{} (written by MERGEN3D)\n",
        if title.is_empty() { structure.formula() } else { title }
    );
    let _ = writeln!(out, "{} atoms", positions.len());
    let _ = writeln!(out, "{} atom types", kinds.len());
    if !structure.bonds.is_empty() {
        let _ = writeln!(out, "{} bonds", structure.bonds.len());
        let _ = writeln!(out, "1 bond types");
    }
    out.push('\n');
    for (axis, name) in ["x", "y", "z"].iter().enumerate() {
        let _ = writeln!(out, "{:.10} {:.10} {name}lo {name}hi", bounds[axis][0], bounds[axis][1]);
    }
    if let Some(t) = tilt {
        let _ = writeln!(out, "{:.10} {:.10} {:.10} xy xz yz", t.x, t.y, t.z);
    }
    out.push_str("\nMasses\n\n");
    for (k, element) in kinds.iter().enumerate() {
        let _ = writeln!(out, "{} {:.6} # {}", k + 1, element.mass(), element.symbol());
    }
    out.push_str("\nAtoms # atomic\n\n");
    for (i, (position, element)) in positions.iter().zip(elements).enumerate() {
        let kind = kinds.iter().position(|e| e == element).unwrap_or(0) + 1;
        let _ = writeln!(
            out,
            "{} {kind} {:.10} {:.10} {:.10}",
            i + 1,
            position.x,
            position.y,
            position.z
        );
    }
    if !structure.bonds.is_empty() {
        out.push_str("\nBonds\n\n");
        for (i, bond) in structure.bonds.iter().enumerate() {
            let _ = writeln!(out, "{} 1 {} {}", i + 1, bond.a + 1, bond.b + 1);
        }
    }
    Ok(out)
}
