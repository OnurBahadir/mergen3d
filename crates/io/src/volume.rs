//! Volumetric data in files: the VASP CHGCAR family (CHGCAR, CHG, LOCPOT,
//! ELFCAR, PARCHG, AECCAR), Gaussian cube and XCrySDen XSF.
//!
//! Grids of tens of millions of values are parsed in parallel: the text is
//! cut into pieces at whitespace, each piece is read on its own thread, and
//! the pieces are joined in order.

use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Element, Field, Lattice, Quantity, Structure, Volume};
use rayon::prelude::*;

use crate::text::{ElementSites, Lines, one_line, real, split_line, symbol_or_number};
use crate::{Format, ReadError, WriteError};

/// One bohr in Å (CODATA 2018).
pub const BOHR: f64 = 0.529_177_210_903;

/// What a VASP volumetric file holds, told from its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VaspKind {
    /// CHGCAR, CHG, PARCHG, AECCAR: ρ·V_cell per grid point.
    #[default]
    Density,
    /// LOCPOT: eV.
    Potential,
    /// ELFCAR: 0 to 1.
    Elf,
}

impl VaspKind {
    /// From a file name such as `LOCPOT` or `ELFCAR.gz`; `None` if the name
    /// says nothing.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_uppercase();
        if name.starts_with("LOCPOT") {
            Some(Self::Potential)
        } else if name.starts_with("ELFCAR") {
            Some(Self::Elf)
        } else if ["CHGCAR", "CHG", "PARCHG", "AECCAR"].iter().any(|p| name.starts_with(p)) {
            Some(Self::Density)
        } else {
            None
        }
    }

    pub fn quantity(self) -> Quantity {
        match self {
            Self::Density => Quantity::ChargeDensity,
            Self::Potential => Quantity::Potential,
            Self::Elf => Quantity::Elf,
        }
    }
}

// ---------------------------------------------------------------- numbers

/// Numbers read from a stretch of text.
struct Run {
    values: Vec<f32>,
    /// Byte offset just past the last number read.
    end: usize,
    /// A token that is no number, if one stopped the run: where it starts.
    stopped: Option<usize>,
}

fn number(token: &str) -> Option<f32> {
    token.parse::<f32>().ok().or_else(|| real(token).map(|v| v as f32))
}

/// Up to `limit` numbers from `text[start..end]`; `end` must not cut a
/// number in two.
fn run(text: &str, start: usize, end: usize, limit: usize) -> Run {
    let bytes = text.as_bytes();
    let mut values = Vec::with_capacity(limit.min((end - start) / 8 + 1));
    let (mut at, mut last) = (start, start);
    while values.len() < limit {
        while at < end && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if at >= end {
            break;
        }
        let first = at;
        while at < end && !bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        match number(&text[first..at]) {
            Some(v) => {
                values.push(v);
                last = at;
            }
            None => return Run { values, end: last, stopped: Some(first) },
        }
    }
    Run { values, end: last, stopped: None }
}

/// The token at byte `at`, shortened, for messages.
fn token_at(text: &str, at: usize) -> String {
    text[at..].split_ascii_whitespace().next().unwrap_or("").chars().take(24).collect()
}

/// Reads `count` numbers separated by whitespace from the start of `text`;
/// returns them and the byte offset just past the last. Large counts are
/// read in parallel.
pub(crate) fn numbers(text: &str, count: usize) -> Result<(Vec<f32>, usize), ReadError> {
    const PARALLEL: usize = 1 << 16;
    const HEAD: usize = 1024;
    let short = |found: usize, stopped: Option<usize>| {
        let reason = match stopped {
            Some(at) => format!(", then {:?}", token_at(text, at)),
            None => String::new(),
        };
        ReadError::parse(format!("expected {count} grid values, found {found}{reason}"))
    };
    if count < PARALLEL {
        let r = run(text, 0, text.len(), count);
        return if r.values.len() == count {
            Ok((r.values, r.end))
        } else {
            Err(short(r.values.len(), r.stopped))
        };
    }
    // How many bytes a number takes, from the first ones; files written by
    // one program keep one layout, so this finds the end closely.
    let head = run(text, 0, text.len(), HEAD);
    if head.values.len() < HEAD {
        return Err(short(head.values.len(), head.stopped));
    }
    let bytes = text.as_bytes();
    let to_space = |mut at: usize| {
        while at < bytes.len() && !bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        at
    };
    let stride = head.end as f64 / HEAD as f64;
    let estimate = to_space(((count as f64 * stride) as usize).min(text.len()));
    let size = (estimate / (rayon::current_num_threads().max(1) * 4)).max(1 << 20);
    let mut bounds = vec![0];
    while let Some(&last) = bounds.last()
        && last < estimate
    {
        bounds.push(to_space((last + size).min(estimate)));
    }
    let runs: Vec<Run> = bounds.par_windows(2).map(|w| run(text, w[0], w[1], usize::MAX)).collect();
    let mut values = Vec::with_capacity(count);
    let mut end = 0;
    for (w, r) in bounds.windows(2).zip(runs) {
        let need = count - values.len();
        if r.values.len() >= need {
            let end = if r.values.len() == need { r.end } else { run(text, w[0], w[1], need).end };
            values.extend_from_slice(&r.values[..need]);
            return Ok((values, end));
        }
        values.extend_from_slice(&r.values);
        end = r.end;
        if r.stopped.is_some() {
            return Err(short(values.len(), r.stopped));
        }
    }
    // The estimate fell short: go on one number after another.
    let rest = run(text, end, text.len(), count - values.len());
    values.extend_from_slice(&rest.values);
    if values.len() == count {
        Ok((values, rest.end))
    } else {
        Err(short(values.len(), rest.stopped))
    }
}

/// Three positive whole numbers, and nothing else, on a line.
fn three_counts(line: &str) -> Option<[usize; 3]> {
    let mut tokens = line.split_whitespace();
    let mut dims = [0; 3];
    for d in &mut dims {
        *d = tokens.next()?.parse().ok().filter(|&n| n > 0)?;
    }
    tokens.next().is_none().then_some(dims)
}

fn point_count(dims: [usize; 3]) -> Result<usize, ReadError> {
    dims.iter()
        .try_fold(1usize, |acc, &n| acc.checked_mul(n))
        .filter(|&p| p <= mergen3d_core::volume::MAX_POINTS)
        .ok_or_else(|| ReadError::parse(format!("a grid of {dims:?} points is too large")))
}

// ------------------------------------------------------------------- VASP

/// The grids that follow the atom positions of a CHGCAR-like file (`rest`
/// is the text after the positions), or `None` for a plain POSCAR.
pub(crate) fn read_vasp_grids(
    rest: &str,
    lattice: &Lattice,
    kind: VaspKind,
    warnings: &mut Vec<String>,
) -> Result<Option<Volume>, ReadError> {
    let mut text = rest;
    let dims = loop {
        let Some((line, after)) = split_line(text) else { return Ok(None) };
        if line.trim().is_empty() {
            text = after;
            continue;
        }
        match three_counts(line) {
            Some(dims) => {
                text = after;
                break dims;
            }
            None => return Ok(None),
        }
    };
    let points = point_count(dims)?;
    let mut grids = Vec::new();
    loop {
        let (values, used) = numbers(text, points)
            .map_err(|e| ReadError::parse(format!("grid {}: {e}", grids.len() + 1)))?;
        grids.push(values);
        text = &text[used..];
        if grids.len() == 4 {
            break;
        }
        // Augmentation charges and per-atom moments may come first; the
        // next grid starts after a line repeating the grid size.
        let mut found = false;
        while let Some((line, after)) = split_line(text) {
            text = after;
            if three_counts(line) == Some(dims) {
                found = true;
                break;
            }
        }
        if !found {
            break;
        }
    }
    let names: Vec<String> = match (kind, grids.len()) {
        (VaspKind::Density, 2) => vec!["total".into(), "magnetization".into()],
        (VaspKind::Density, 4) => {
            ["total", "m_x", "m_y", "m_z"].into_iter().map(String::from).collect()
        }
        (kind, n) => {
            let first = match kind {
                VaspKind::Density => "total",
                VaspKind::Potential => "potential",
                VaspKind::Elf => "ELF",
            };
            std::iter::once(first.to_owned()).chain((2..=n).map(|k| format!("block {k}"))).collect()
        }
    };
    if kind == VaspKind::Density && grids.len() == 3 {
        warnings.push("3 grids found; expected 1, 2 (spin) or 4 (non-collinear)".into());
    }
    // Densities are stored times the cell volume.
    let scale = if kind == VaspKind::Density { (1.0 / lattice.volume()) as f32 } else { 1.0 };
    let fields = grids
        .into_iter()
        .zip(names)
        .map(|(mut values, name)| {
            if scale != 1.0 {
                values.par_iter_mut().for_each(|v| *v *= scale);
            }
            Field { name, values }
        })
        .collect();
    let volume = Volume::new(kind.quantity(), dims, DVec3::ZERO, lattice.vectors(), true, fields)
        .map_err(|e| ReadError::parse(format!("the grid is unusable: {e}")))?;
    Ok(Some(volume))
}

/// A number as VASP writes grid values, Fortran's `(1X,E17.11)` for
/// `digits` = 11: ` 0.12345678901E+01`, ` -.12345678901E+01`; the field is
/// always `digits + 7` wide.
fn fortran_e(out: &mut String, v: f32, digits: usize) {
    let v = if v.is_finite() { v } else { 0.0 };
    // Fortran drops the leading zero to make room for the sign.
    let lead = if v.is_sign_negative() && v != 0.0 { " -." } else { " 0." };
    if v == 0.0 {
        let _ = write!(out, "{lead}{:0<digits$}E+00", "");
        return;
    }
    // d.ddd…e±x → 0.dddd…E±(x+1)
    let scientific = format!("{:.*e}", digits - 1, f64::from(v.abs()));
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0) + 1;
    let digits_only: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let _ = write!(
        out,
        "{lead}{digits_only}E{}{:02}",
        if exponent < 0 { '-' } else { '+' },
        exponent.abs()
    );
}

/// A number as C's `% .{decimals}E` writes it after a space, so fields
/// are separated: `  1.23456E-01`, ` -1.23456E-01`.
fn c_e(out: &mut String, v: f32, decimals: usize) {
    let v = if v.is_finite() { v } else { 0.0 };
    let sign = if v.is_sign_negative() && v != 0.0 { " -" } else { "  " };
    let scientific = format!("{:.*e}", decimals, f64::from(v.abs()));
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let _ = write!(
        out,
        "{sign}{mantissa}E{}{:02}",
        if exponent < 0 { '-' } else { '+' },
        exponent.abs()
    );
}

/// Values in rows of `per_line`, each written by `write`, rows built in
/// parallel.
fn rows(values: &[f32], per_line: usize, write: impl Fn(&mut String, f32) + Sync) -> String {
    const ROWS_PER_TASK: usize = 4096;
    values
        .par_chunks(per_line * ROWS_PER_TASK)
        .map(|block| {
            let mut out = String::with_capacity(block.len() * 19 + block.len() / per_line + 1);
            for row in block.chunks(per_line) {
                for &v in row {
                    write(&mut out, v);
                }
                out.push('\n');
            }
            out
        })
        .collect::<Vec<String>>()
        .concat()
}

/// Checks that a volume's grid spans the cell exactly, as VASP's do.
fn spans_cell(volume: &Volume, lattice: &Lattice, format: Format) -> Result<(), WriteError> {
    let close = |a: DVec3, b: DVec3| a.distance(b) <= 1e-4 * (1.0 + b.length());
    let fits = volume.periodic
        && close(volume.origin, DVec3::ZERO)
        && volume.edges.iter().zip(lattice.vectors()).all(|(&e, v)| close(e, v));
    if fits {
        Ok(())
    } else {
        Err(WriteError::Unsupported {
            format,
            what: "a grid that does not span the unit cell from its origin".into(),
        })
    }
}

/// A CHGCAR-style file: the structure as a POSCAR, then each field of the
/// volume as a grid (charge densities times the cell volume, as VASP
/// stores them), five values per line.
pub fn write_vasp(structure: &Structure, volume: &Volume) -> Result<String, WriteError> {
    let lattice = structure.lattice.ok_or(WriteError::NeedsLattice("CHGCAR"))?;
    spans_cell(volume, &lattice, Format::Poscar)?;
    let mut out = crate::poscar::write(std::slice::from_ref(structure))?;
    let scale =
        if volume.quantity == Quantity::ChargeDensity { lattice.volume() as f32 } else { 1.0 };
    let [nx, ny, nz] = volume.dims;
    for field in &volume.fields {
        let _ = writeln!(out, "\n{nx:5}{ny:5}{nz:5}");
        out.push_str(&rows(&field.values, 5, |out, v| fortran_e(out, v * scale, 11)));
    }
    Ok(out)
}

// ------------------------------------------------------------------- cube

/// A Gaussian cube file. The grid is taken as periodic, its box (the
/// number of points times the step along each axis) as the unit cell, and
/// everything is moved so the box starts at the origin. Densities (by the
/// comment lines) in bohr⁻³ become Å⁻³; other values stay as written.
pub fn read_cube(text: &str, warnings: &mut Vec<String>) -> Result<(Structure, Volume), ReadError> {
    let mut lines = Lines::new(text);
    let title = lines.expect("the first comment line")?.trim().to_owned();
    let comment = lines.expect("the second comment line")?.trim().to_owned();
    let line = lines.expect("the atom count and grid origin")?;
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let atom_count: i64 = tokens
        .first()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| lines.error("expected the number of atoms"))?;
    let reals = |tokens: &[&str]| -> Option<DVec3> {
        Some(DVec3::new(real(tokens.first()?)?, real(tokens.get(1)?)?, real(tokens.get(2)?)?))
    };
    let origin = reals(tokens.get(1..).unwrap_or(&[]))
        .ok_or_else(|| lines.error("expected the grid origin after the atom count"))?;
    let mut fields_per_point: usize =
        tokens.get(4).and_then(|t| t.parse().ok()).unwrap_or(1).max(1);

    let mut dims = [0usize; 3];
    let mut steps = [DVec3::ZERO; 3];
    let mut angstrom = false;
    for axis in 0..3 {
        let line = lines.expect("a grid axis")?;
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let n: i64 = tokens
            .first()
            .and_then(|t| t.parse().ok())
            .filter(|&n: &i64| n != 0)
            .ok_or_else(|| lines.error("a grid axis starts with its number of points"))?;
        if axis == 0 {
            angstrom = n < 0;
        }
        dims[axis] = n.unsigned_abs() as usize;
        steps[axis] = reals(tokens.get(1..).unwrap_or(&[]))
            .ok_or_else(|| lines.error("a grid axis needs a step vector"))?;
    }
    let unit = if angstrom { 1.0 } else { BOHR };

    let mut atoms = Vec::new();
    for _ in 0..atom_count.unsigned_abs() {
        let line = lines.expect("an atom")?;
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let z = tokens.first().and_then(|t| real(t)).map(|z| z.round() as i64);
        let position = reals(tokens.get(2..).unwrap_or(&[]));
        let (Some(z), Some(position)) = (z, position) else {
            return Err(lines.error("an atom line needs Z, a charge and x, y, z"));
        };
        let element = u8::try_from(z).ok().and_then(Element::new).unwrap_or(Element::DUMMY);
        atoms.push((element, (position - origin) * unit));
    }
    // A negative atom count announces a list of orbitals, one field each.
    if atom_count < 0 {
        let mut listed: Vec<usize> = Vec::new();
        let mut expected = None;
        while expected.is_none_or(|n| listed.len() < n) {
            let line = lines.expect("the list of orbitals")?;
            for token in line.split_whitespace() {
                let value: usize = token
                    .parse()
                    .map_err(|_| lines.error("the orbital list holds whole numbers"))?;
                if expected.is_none() {
                    expected = Some(value);
                } else {
                    listed.push(value);
                }
            }
        }
        fields_per_point = listed.len().max(1);
    }

    let points = point_count(dims)?;
    let total = points
        .checked_mul(fields_per_point)
        .ok_or_else(|| ReadError::parse("the grid is too large"))?;
    let (values, _) = numbers(lines.rest(), total)?;

    let lower = format!("{title} {comment}").to_lowercase();
    let quantity = if atom_count < 0 || lower.contains("orbital") || lower.contains(" mo ") {
        Quantity::Orbital
    } else if lower.contains("density") {
        Quantity::ChargeDensity
    } else {
        Quantity::Other
    };
    let scale = if quantity == Quantity::ChargeDensity && !angstrom {
        (1.0 / BOHR.powi(3)) as f32
    } else {
        1.0
    };
    // The file runs z fastest; volumes run x fastest.
    let [nx, ny, nz] = dims;
    let fields = (0..fields_per_point)
        .map(|f| {
            let mut out = vec![0.0f32; points];
            out.par_chunks_mut(nx * ny).enumerate().for_each(|(iz, plane)| {
                for iy in 0..ny {
                    for ix in 0..nx {
                        let at = iz + nz * (iy + ny * ix);
                        plane[ix + nx * iy] = values[f + fields_per_point * at] * scale;
                    }
                }
            });
            let name = if fields_per_point == 1 {
                quantity.name().to_owned()
            } else {
                format!("{} {}", quantity.name(), f + 1)
            };
            Field { name, values: out }
        })
        .collect();

    let edges = [0, 1, 2].map(|a| steps[a] * dims[a] as f64 * unit);
    let lattice = Lattice::new(edges[0], edges[1], edges[2])
        .map_err(|e| ReadError::parse(format!("the grid box is invalid: {e}")))?;
    let name = if title.is_empty() { comment.clone() } else { title };
    let mut structure = Structure::crystal(name, lattice);
    let mut sites = ElementSites::default();
    for (element, position) in atoms {
        let site = sites.get(&mut structure, element, 1.0);
        structure.push_atom(position, site);
    }
    if origin != DVec3::ZERO {
        warnings.push(format!(
            "moved everything by {:.4} {:.4} {:.4} Å so the grid box starts at the origin",
            -origin.x * unit,
            -origin.y * unit,
            -origin.z * unit
        ));
    }
    let volume = Volume::new(quantity, dims, DVec3::ZERO, edges, true, fields)
        .map_err(|e| ReadError::parse(format!("the grid is unusable: {e}")))?;
    Ok((structure, volume))
}

/// A Gaussian cube file of one field, in bohr: densities in bohr⁻³, other
/// values as they are. Values run z fastest, six per line.
pub fn write_cube(
    structure: &Structure,
    volume: &Volume,
    field: usize,
) -> Result<String, WriteError> {
    let Some(values) = volume.fields.get(field).map(|f| &f.values) else {
        return Err(WriteError::Empty);
    };
    let mut out = String::new();
    let title = one_line(&structure.title);
    let _ = writeln!(out, "{}", if title.is_empty() { "MERGEN3D" } else { &title });
    let _ = writeln!(
        out,
        "{} ({}) written by MERGEN3D",
        volume.quantity.name(),
        volume.fields[field].name
    );
    let origin = volume.origin / BOHR;
    let _ = writeln!(
        out,
        "{:5} {:12.6} {:12.6} {:12.6}",
        structure.atoms.len(),
        origin.x,
        origin.y,
        origin.z
    );
    for (n, step) in volume.dims.iter().zip(volume.steps()) {
        let s = step / BOHR;
        let _ = writeln!(out, "{n:5} {:12.6} {:12.6} {:12.6}", s.x, s.y, s.z);
    }
    for (&element, &position) in structure.atoms.elements().iter().zip(structure.atoms.positions())
    {
        let p = position / BOHR;
        let z = element.z();
        let _ = writeln!(out, "{z:5} {:12.6} {:12.6} {:12.6} {:12.6}", f64::from(z), p.x, p.y, p.z);
    }
    let scale = if volume.quantity == Quantity::ChargeDensity { BOHR.powi(3) as f32 } else { 1.0 };
    let [nx, ny, nz] = volume.dims;
    let columns: Vec<String> = (0..nx * ny)
        .into_par_iter()
        .map(|column| {
            let (ix, iy) = (column / ny, column % ny);
            let mut text = String::with_capacity(nz * 14 + nz / 6 + 1);
            for iz in 0..nz {
                c_e(&mut text, values[volume.index([ix, iy, iz])] * scale, 5);
                if iz % 6 == 5 || iz + 1 == nz {
                    text.push('\n');
                }
            }
            text
        })
        .collect();
    out.push_str(&columns.concat());
    Ok(out)
}

// -------------------------------------------------------------------- XSF

/// Whether a line opens an XSF section.
fn xsf_keyword(line: &str) -> bool {
    let word = line.split_whitespace().next().unwrap_or("");
    word.len() > 2 && word.chars().all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
}

/// A 3D data grid of an XSF file, as written.
struct DataGrid {
    name: String,
    dims: [usize; 3],
    origin: DVec3,
    span: [DVec3; 3],
    values: Vec<f32>,
}

/// An XSF file: its first structure and its 3D data grids. Grids of
/// periodic structures repeat their first points at the far faces
/// ("general grids"); those points are dropped. Grids that do not share the
/// first grid's shape are skipped.
pub fn read_xsf(
    text: &str,
    warnings: &mut Vec<String>,
) -> Result<(Structure, Option<Volume>), ReadError> {
    let mut lines = Lines::new(text);
    let mut periodic = false;
    let mut vectors: Option<[DVec3; 3]> = None;
    let mut atoms: Vec<(Element, DVec3)> = Vec::new();
    let mut grids: Vec<DataGrid> = Vec::new();
    let mut title = String::from("XSF");

    let read_vector = |lines: &mut Lines| -> Result<DVec3, ReadError> {
        let line = lines.expect("a vector")?;
        let v: Vec<f64> = line.split_whitespace().map_while(real).take(3).collect();
        match v[..] {
            [x, y, z] => Ok(DVec3::new(x, y, z)),
            _ => Err(lines.error("a vector needs three numbers")),
        }
    };
    let atom_line = |line: &str| -> Option<(Element, DVec3)> {
        let mut t = line.split_whitespace();
        let element = symbol_or_number(t.next()?)?;
        let x = real(t.next()?)?;
        let y = real(t.next()?)?;
        let z = real(t.next()?)?;
        Some((element, DVec3::new(x, y, z)))
    };

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(comment) = trimmed.strip_prefix('#') {
            if title == "XSF" && !comment.trim().is_empty() {
                title = comment.trim().to_owned();
            }
            continue;
        }
        let word = trimmed.split_whitespace().next().unwrap_or("");
        match word {
            "ANIMSTEPS" => {
                if trimmed.split_whitespace().nth(1).and_then(|n| n.parse::<usize>().ok()) > Some(1)
                {
                    warnings.push("an animated XSF file; only its first step was read".into());
                }
            }
            "CRYSTAL" => periodic = true,
            "SLAB" | "POLYMER" => {
                periodic = true;
                warnings.push(format!("{word}: taken as periodic along all three vectors"));
            }
            "MOLECULE" => periodic = false,
            "PRIMVEC" => {
                let read =
                    [read_vector(&mut lines)?, read_vector(&mut lines)?, read_vector(&mut lines)?];
                vectors.get_or_insert(read);
            }
            "CONVVEC" => {
                for _ in 0..3 {
                    read_vector(&mut lines)?;
                }
            }
            "PRIMCOORD" => {
                let header = lines.expect("the atom count")?;
                let count: usize = header
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse().ok())
                    .ok_or_else(|| lines.error("PRIMCOORD needs the number of atoms"))?;
                let mut read = Vec::with_capacity(count);
                for _ in 0..count {
                    let line = lines.expect("an atom")?;
                    read.push(
                        atom_line(line)
                            .ok_or_else(|| lines.error("an atom needs an element and x, y, z"))?,
                    );
                }
                if atoms.is_empty() {
                    atoms = read;
                }
            }
            "ATOMS" => {
                let mut read = Vec::new();
                while let Some(line) = lines.peek() {
                    match atom_line(line) {
                        Some(atom) if !xsf_keyword(line) => {
                            read.push(atom);
                            lines.next_line();
                        }
                        _ if line.trim().is_empty() => {
                            lines.next_line();
                        }
                        _ => break,
                    }
                }
                if atoms.is_empty() {
                    atoms = read;
                }
            }
            w if w.starts_with("BEGIN_BLOCK_DATAGRID_2D") || w.starts_with("BLOCK_DATAGRID_2D") => {
                warnings.push("2D data grids are not read".into());
                while let Some(line) = lines.next_line() {
                    if line.trim_start().starts_with("END_BLOCK_DATAGRID_2D") {
                        break;
                    }
                }
            }
            w if w.starts_with("BEGIN_DATAGRID_3D") || w.starts_with("DATAGRID_3D_") => {
                let name = w
                    .trim_start_matches("BEGIN_")
                    .trim_start_matches("DATAGRID_3D")
                    .trim_start_matches('_')
                    .to_owned();
                let line = lines.expect("the grid size")?;
                let dims = three_counts(line)
                    .ok_or_else(|| lines.error("a data grid starts with three point counts"))?;
                let origin = read_vector(&mut lines)?;
                let span =
                    [read_vector(&mut lines)?, read_vector(&mut lines)?, read_vector(&mut lines)?];
                let points = point_count(dims)?;
                let rest = lines.rest();
                let (values, used) = numbers(rest, points)
                    .map_err(|e| ReadError::parse(format!("data grid {name:?}: {e}")))?;
                let newlines = rest.as_bytes()[..used].iter().filter(|&&b| b == b'\n').count();
                lines = Lines::resume(&rest[used..], lines.number() + newlines);
                grids.push(DataGrid { name, dims, origin, span, values });
            }
            _ => {}
        }
    }

    let lattice = match (periodic, vectors) {
        (true, Some([a, b, c])) => Some(
            Lattice::new(a, b, c)
                .map_err(|e| ReadError::parse(format!("the cell is invalid: {e}")))?,
        ),
        (true, None) => {
            warnings.push("CRYSTAL without PRIMVEC; read as a molecule".into());
            None
        }
        _ => None,
    };
    let mut structure = match lattice {
        Some(lattice) => Structure::crystal(title, lattice),
        None => Structure::molecule(title),
    };
    let mut sites = ElementSites::default();
    for (element, position) in atoms {
        let site = sites.get(&mut structure, element, 1.0);
        structure.push_atom(position, site);
    }

    let mut grids = grids.into_iter();
    let Some(DataGrid { name, dims, origin, span, values }) = grids.next() else {
        return Ok((structure, None));
    };
    let periodic = lattice.is_some();
    let mut fields = vec![(name, values)];
    for grid in grids {
        let DataGrid { name, values, .. } = grid;
        if (grid.dims, grid.origin, grid.span) == (dims, origin, span) {
            fields.push((name, values));
        } else {
            warnings.push(format!("data grid {name:?} has another shape than the first; skipped"));
        }
    }
    // A periodic structure's general grid repeats its first points at the
    // far faces: keep each point once.
    let (dims, fields) = if periodic && dims.iter().all(|&n| n >= 2) {
        let unique = dims.map(|n| n - 1);
        let [ux, uy, uz] = unique;
        let fields = fields
            .into_iter()
            .map(|(name, values)| {
                let mut out = Vec::with_capacity(ux * uy * uz);
                for k in 0..uz {
                    for j in 0..uy {
                        let row = dims[0] * (j + dims[1] * k);
                        out.extend_from_slice(&values[row..row + ux]);
                    }
                }
                (name, out)
            })
            .collect::<Vec<_>>();
        (unique, fields)
    } else {
        (dims, fields)
    };
    let fields = fields
        .into_iter()
        .enumerate()
        .map(|(k, (name, values))| Field {
            name: if name.is_empty() { format!("grid {}", k + 1) } else { name },
            values,
        })
        .collect();
    let volume = Volume::new(Quantity::Other, dims, origin, span, periodic, fields)
        .map_err(|e| ReadError::parse(format!("the data grid is unusable: {e}")))?;
    Ok((structure, Some(volume)))
}

/// An XSF file: the structure (CRYSTAL with PRIMVEC and PRIMCOORD, or
/// ATOMS for a molecule) and, if given, every field of the volume as a 3D
/// data grid. Periodic grids are written as general grids, repeating their
/// first points at the far faces.
pub fn write_xsf(structure: &Structure, volume: Option<&Volume>) -> Result<String, WriteError> {
    if structure.atoms.occupancies().iter().any(|&o| o < 1.0) {
        return Err(WriteError::Unsupported {
            format: Format::Xsf,
            what: "partially occupied sites".into(),
        });
    }
    let mut out = String::new();
    let title = one_line(&structure.title);
    let _ = writeln!(out, "# {}", if title.is_empty() { structure.formula() } else { title });
    let _ = writeln!(out, "# written by MERGEN3D");
    let atom_lines = |out: &mut String| {
        for (&element, &p) in structure.atoms.elements().iter().zip(structure.atoms.positions()) {
            let _ = writeln!(out, "{:3} {:16.10} {:16.10} {:16.10}", element.z(), p.x, p.y, p.z);
        }
    };
    match structure.lattice {
        Some(lattice) => {
            out.push_str("CRYSTAL\nPRIMVEC\n");
            for v in lattice.vectors() {
                let _ = writeln!(out, " {:16.10} {:16.10} {:16.10}", v.x, v.y, v.z);
            }
            let _ = writeln!(out, "PRIMCOORD\n {} 1", structure.atoms.len());
            atom_lines(&mut out);
        }
        None => {
            out.push_str("ATOMS\n");
            atom_lines(&mut out);
        }
    }
    if let Some(volume) = volume {
        out.push_str("BEGIN_BLOCK_DATAGRID_3D\n mergen3d\n");
        let general = volume.dims.map(|n| if volume.periodic { n + 1 } else { n });
        let [gx, gy, gz] = general;
        for field in &volume.fields {
            let name: String = field
                .name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect();
            let _ = writeln!(out, " BEGIN_DATAGRID_3D_{name}\n {gx} {gy} {gz}");
            for v in std::iter::once(volume.origin).chain(volume.edges) {
                let _ = writeln!(out, " {:16.10} {:16.10} {:16.10}", v.x, v.y, v.z);
            }
            let values: Vec<f32> = (0..gx * gy * gz)
                .into_par_iter()
                .map(|index| {
                    let (i, j, k) = (index % gx, (index / gx) % gy, index / (gx * gy));
                    let [nx, ny, nz] = volume.dims;
                    field.values[volume.index([i % nx, j % ny, k % nz])]
                })
                .collect();
            out.push_str(&rows(&values, 6, |out, v| c_e(out, v, 6)));
            out.push_str(" END_DATAGRID_3D\n");
        }
        out.push_str("END_BLOCK_DATAGRID_3D\n");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_in_parallel_and_stop_where_told() {
        let mut text = String::new();
        for i in 0..200_000 {
            let _ = write!(text, "{:.6E}{}", i as f32 * 0.5, if i % 5 == 4 { "\n" } else { " " });
        }
        text.push_str("augmentation occupancies 1 2\n0.1 0.2\n");
        let (values, used) = numbers(&text, 200_000).unwrap();
        assert_eq!(values.len(), 200_000);
        assert_eq!(values[123_457], 123_457.0 * 0.5);
        assert!(text[used..].trim_start().starts_with("augmentation"));
        let error = numbers(&text, 200_003).unwrap_err().to_string();
        assert!(error.contains("found 200000") && error.contains("augmentation"), "{error}");
        // Fortran exponents and a short read.
        assert_eq!(numbers("1.5D-1 2", 2).unwrap().0, vec![0.15, 2.0]);
        assert!(numbers("1 2", 3).is_err());
    }

    #[test]
    fn numbers_are_written_as_fortran_and_c_do() {
        let mut s = String::new();
        fortran_e(&mut s, 12.5, 11);
        fortran_e(&mut s, -0.000_976_562_5, 11);
        fortran_e(&mut s, 0.0, 11);
        assert_eq!(s, " 0.12500000000E+02 -.97656250000E-03 0.00000000000E+00");
        let mut c = String::new();
        c_e(&mut c, 0.123_456, 5);
        c_e(&mut c, -1.5e-10, 5);
        assert_eq!(c, "  1.23456E-01 -1.50000E-10");
    }

    /// A monoclinic cell with two atoms and a spin-polarized density on an
    /// uneven grid.
    fn sample() -> (Structure, Volume) {
        let lattice = Lattice::new(
            DVec3::new(4.0, 0.0, 0.0),
            DVec3::new(0.0, 5.0, 0.0),
            DVec3::new(-1.0, 0.0, 6.0),
        )
        .unwrap();
        let mut structure = Structure::crystal("sample", lattice);
        for (element, frac) in [("Fe", DVec3::ZERO), ("O", DVec3::new(0.5, 0.25, 0.75))] {
            let site = structure.element_site(Element::from_symbol(element).unwrap());
            structure.push_atom(lattice.to_cartesian(frac), site);
        }
        let dims = [6, 5, 7];
        let points = dims[0] * dims[1] * dims[2];
        let total = (0..points).map(|i| 0.01 + (i as f32 * 0.37).sin().abs() * 3.0).collect();
        let magnetization = (0..points).map(|i| (i as f32 * 0.11).cos() * 0.5).collect();
        let volume = Volume::new(
            Quantity::ChargeDensity,
            dims,
            DVec3::ZERO,
            lattice.vectors(),
            true,
            vec![
                Field { name: "total".into(), values: total },
                Field { name: "magnetization".into(), values: magnetization },
            ],
        )
        .unwrap();
        (structure, volume)
    }

    fn assert_close(a: &[f32], b: &[f32], relative: f32) {
        assert_eq!(a.len(), b.len());
        let scale = a.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            assert!((x - y).abs() <= relative * scale, "point {i}: {x} vs {y}");
        }
    }

    fn assert_same_atoms(a: &Structure, b: &Structure) {
        assert_eq!(a.atoms.elements(), b.atoms.elements());
        for (p, q) in a.atoms.positions().iter().zip(b.atoms.positions()) {
            assert!(p.distance(*q) < 1e-5, "{p} vs {q}");
        }
    }

    #[test]
    fn vasp_grids_survive_writing_and_reading() {
        let (structure, volume) = sample();
        let text = write_vasp(&structure, &volume).unwrap();
        assert_eq!(Format::sniff(&text), Some(Format::Poscar));
        // Augmentation data after each grid, as VASP writes it, is skipped.
        let marker = "
 6 5 7
";
        let second = text.find(marker).map(|at| text[at + 1..].find(marker).unwrap() + at + 1);
        let text = match second {
            Some(at) => format!(
                "{}augmentation occupancies 1 4
 0.1 0.2 0.3 0.4
{}",
                &text[..at + 1],
                &text[at + 1..]
            ),
            None => text,
        };
        let read = crate::read_str_as(&text, Format::Poscar, Some(VaspKind::Density)).unwrap();
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        assert_same_atoms(&structure, &read.structures[0]);
        let again = read.volume.unwrap();
        assert_eq!((again.dims, again.quantity), (volume.dims, Quantity::ChargeDensity));
        let names: Vec<_> = again.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["total", "magnetization"]);
        for (a, b) in volume.fields.iter().zip(&again.fields) {
            assert_close(&a.values, &b.values, 1e-6);
        }
        // Without a telling name the grids are still read, with a warning.
        let unnamed = crate::read_str(&text, Format::Poscar).unwrap();
        assert_eq!(unnamed.warnings.len(), 1);
        // A plain POSCAR has no grid.
        let plain = crate::write_string(std::slice::from_ref(&structure), Format::Poscar).unwrap();
        let plain = crate::read_str_as(&plain, Format::Poscar, Some(VaspKind::Density)).unwrap();
        assert!(plain.volume.is_none() && plain.warnings.is_empty());
    }

    #[test]
    fn cube_files_survive_writing_and_reading() {
        let (structure, volume) = sample();
        let text = write_cube(&structure, &volume, 1).unwrap();
        assert_eq!(Format::sniff(&text), Some(Format::Cube));
        let mut warnings = Vec::new();
        let (again_structure, again) = read_cube(&text, &mut warnings).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_same_atoms(&structure, &again_structure);
        assert_eq!((again.dims, again.quantity), (volume.dims, Quantity::ChargeDensity));
        assert_eq!(again.fields.len(), 1);
        assert_close(&volume.fields[1].values, &again.fields[0].values, 1e-5);
        for (a, b) in volume.edges.iter().zip(again.edges) {
            assert!(a.distance(b) < 1e-5);
        }
        assert!(write_cube(&structure, &volume, 2).is_err());
    }

    #[test]
    fn xsf_grids_survive_writing_and_reading() {
        let (structure, volume) = sample();
        let text = write_xsf(&structure, Some(&volume)).unwrap();
        assert_eq!(Format::sniff(&text), Some(Format::Xsf));
        let mut warnings = Vec::new();
        let (again_structure, again) = read_xsf(&text, &mut warnings).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_same_atoms(&structure, &again_structure);
        let again = again.unwrap();
        assert_eq!((again.dims, again.periodic), (volume.dims, true));
        let names: Vec<_> = again.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["total", "magnetization"]);
        for (a, b) in volume.fields.iter().zip(&again.fields) {
            assert_close(&a.values, &b.values, 1e-5);
        }
        // A molecule, without a grid.
        let mut molecule = Structure::molecule("water");
        for (element, p) in [("O", DVec3::ZERO), ("H", DVec3::X), ("H", DVec3::Y)] {
            let site = molecule.element_site(Element::from_symbol(element).unwrap());
            molecule.push_atom(p, site);
        }
        let text = write_xsf(&molecule, None).unwrap();
        let (again, grid) = read_xsf(&text, &mut warnings).unwrap();
        assert!(grid.is_none() && again.lattice.is_none());
        assert_same_atoms(&molecule, &again);
    }
}
