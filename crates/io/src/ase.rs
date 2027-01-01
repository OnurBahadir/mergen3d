//! ASE trajectories (`.traj`): the ULM files `ase.io.Trajectory` writes.
//!
//! A ULM file starts with a header: `- of Ulm` (or the older `AFFormat`),
//! a 16-byte tag (`ASE-Trajectory`), then the version, the item count and
//! where the table of the items' offsets lies, as little-endian int64s.
//! Each item, one frame, is an int64 length and a JSON object; arrays are
//! stored apart, 8-byte aligned, and the object names them as
//! `"positions.": {"ndarray": [shape, dtype, offset]}`. The first frame
//! holds the header data (atomic numbers, pbc, constraints); later frames
//! repeat it only when it changes.
//!
//! The offsets table gives every frame's place at once; the background pass
//! of [`crate::Trajectory::index`] reads each frame's JSON only, to check
//! that a frame repeating the header has the same atoms.

use std::fmt::Write as _;
use std::io::{self, Seek, SeekFrom, Write};

use glam::DVec3;
use mergen3d_core::{Column, ColumnData, Element, Lattice, Structure};
use rayon::prelude::*;

use crate::ReadError;
use crate::columns::SELECTIVE_DYNAMICS;
use crate::text::ElementSites;
use crate::trajectory::{Data, Frame, Motion, Scan, VelocityUnit, over_masses};

/// ASE's femtosecond in its own unit of time (Å·√(amu/eV)).
pub(crate) const ASE_FS: f64 = 0.098_226_947_884_640_63;
/// ASE grows the offsets table by this factor.
const BLOCK: usize = 42;
const TAG: &str = "ASE-Trajectory";

/// Where the frames of an ASE trajectory lie, and what they must share.
#[derive(Debug)]
pub(crate) struct Layout {
    /// Each frame's item: its length and JSON.
    offsets: Vec<u64>,
    elements: Vec<Element>,
    /// MD steps between frames, when ASE's dynamics wrote the file.
    interval: Option<i64>,
    /// The atoms' masses in u, when the file gives its own.
    masses: Option<Vec<f64>>,
}

/// The first frame's structure and span, the layout, and the time step in
/// fs when the file says.
pub(crate) type Opened = (Layout, Structure, (u64, u64), Option<f64>);

/// Reads the header and the first frame.
pub(crate) fn open(data: &Data, warnings: &mut Vec<String>) -> Result<Opened, ReadError> {
    let len = data.len();
    let head = data.read((0, len.min(48)))?;
    if head.starts_with(b"PickleTr") {
        return Err(ReadError::parse(
            "this is an old ASE pickle trajectory: open it in ASE and write it again \
             (ase.io.write) to make a ULM .traj",
        ));
    }
    if !(head.starts_with(b"- of Ulm") || head.starts_with(b"AFFormat")) || head.len() < 48 {
        return Err(ReadError::parse("not an ASE trajectory: the ULM header is missing"));
    }
    let tag = String::from_utf8_lossy(&head[8..24]).trim().to_owned();
    if tag != TAG {
        return Err(ReadError::parse(format!(
            "this ULM file holds {:?}, not an ASE trajectory",
            if tag.is_empty() { "untagged data" } else { &tag }
        )));
    }
    let int = |at: usize| i64::from_le_bytes(head[at..at + 8].try_into().unwrap_or_default());
    let (items, table) = (int(32), int(40));
    if items <= 0 {
        return Err(ReadError::parse("the trajectory holds no frames"));
    }
    let (items, table) = (items as u64, u64::try_from(table).unwrap_or(u64::MAX));
    if items.checked_mul(8).and_then(|n| table.checked_add(n)).is_none_or(|end| end > len) {
        return Err(ReadError::parse(format!(
            "the table of the {items} frames runs past the end of the file"
        )));
    }
    let offsets: Vec<u64> = data
        .read((table, table + items * 8))?
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| u64::try_from(i64::from_le_bytes(*b)).unwrap_or(0))
        .collect();
    let bad = |e: Scan| match e {
        Scan::Io(error) => ReadError::Io(error),
        Scan::Bad(message) => ReadError::parse(format!("frame 1: {message}")),
    };
    let (item, end) = read_item(data, offsets[0]).map_err(bad)?;
    let span = (offsets[0], end);
    let little = little_endian(&item);
    let numbers = ints(data, &item, "numbers", little)
        .map_err(bad)?
        .ok_or_else(|| ReadError::parse("frame 1 has no atomic numbers"))?;
    let elements = numbers
        .iter()
        .map(|&z| u8::try_from(z).ok().and_then(Element::new))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| ReadError::parse("frame 1 has an atomic number out of range"))?;
    let positions = positions(data, &item, elements.len(), little).map_err(bad)?;
    let pbc = match item.get("pbc") {
        Some(Json::List(flags)) if flags.len() == 3 => {
            [0, 1, 2].map(|k| flags[k].as_bool().unwrap_or(false))
        }
        Some(Json::Bool(all)) => [*all; 3],
        _ => [false; 3],
    };
    let lattice = cell(data, &item, little).map_err(bad)?;
    if lattice.is_none() && pbc.iter().any(|&p| p) {
        warnings.push("the file says periodic but gives no cell: read as a molecule".into());
    }
    let mut first = match lattice {
        Some(lattice) => Structure::crystal(String::new(), lattice),
        None => Structure::molecule(String::new()),
    };
    first.pbc = if lattice.is_some() { pbc } else { [false; 3] };
    let mut sites = ElementSites::default();
    for (&element, &position) in elements.iter().zip(&positions) {
        let site = sites.get(&mut first, element, 1.0);
        first.push_atom(position, site);
    }
    if let Some(flags) = constraints(&item, elements.len(), warnings) {
        first.columns.push(Column {
            name: SELECTIVE_DYNAMICS.into(),
            data: ColumnData::Logical { width: 3, values: flags },
        });
    }
    // ASE's molecular dynamics describe the run: a time step in ASE's unit,
    // and the steps between frames written.
    let description = item.get("description");
    let dynamics = description
        .and_then(|d| d.get("type"))
        .and_then(Json::as_str)
        .is_some_and(|t| t == "molecular-dynamics");
    let timestep = description
        .and_then(|d| d.get("timestep"))
        .and_then(Json::as_f64)
        .filter(|t| dynamics && t.is_finite() && *t > 0.0);
    let interval = timestep.map(|_| {
        description.and_then(|d| d.get("interval")).and_then(Json::as_i64).unwrap_or(1).max(1)
    });
    // Given only when they are not the elements'.
    let masses = reals(data, &item, "masses", little)
        .map_err(bad)?
        .filter(|m| m.len() == elements.len() && m.iter().all(|m| m.is_finite() && *m >= 0.0));
    let layout = Layout { offsets, elements, interval, masses };
    Ok((layout, first, span, timestep.map(|t| t / ASE_FS)))
}

impl Layout {
    pub(crate) fn frame_count(&self) -> usize {
        self.offsets.len()
    }

    /// Checks frame `k` and gives its item's span, or `None` past the last.
    pub(crate) fn scan(&self, data: &Data, k: usize) -> Result<Option<(u64, u64)>, Scan> {
        let Some(&offset) = self.offsets.get(k) else { return Ok(None) };
        let (item, end) = read_item(data, offset)?;
        self.same_atoms(data, &item)?;
        match array(&item, "positions")? {
            Some(a) if a.shape == [self.elements.len(), 3] => {}
            Some(a) => {
                return Err(Scan::Bad(format!("its positions have the shape {:?}", a.shape)));
            }
            None => return Err(Scan::Bad("it has no positions".into())),
        }
        Ok(Some((offset, end)))
    }

    /// Frame `k` from its item's bytes.
    pub(crate) fn decode(&self, bytes: &[u8], data: &Data, k: usize) -> Result<Frame, String> {
        let text = bytes.get(8..).ok_or("the frame is cut short")?;
        let item = Json::parse(std::str::from_utf8(text).map_err(|e| e.to_string())?)?;
        let little = little_endian(&item);
        self.same_atoms(data, &item).map_err(scan_text)?;
        let positions = positions(data, &item, self.elements.len(), little).map_err(scan_text)?;
        let lattice = cell(data, &item, little).map_err(scan_text)?;
        // Children are named with a dot, as arrays are.
        let energy = item.get("calculator.").and_then(|c| c.get("energy")).and_then(Json::as_f64);
        Ok(Frame {
            positions,
            lattice,
            step: self.interval.map(|n| k as i64 * n),
            energy,
            ..Frame::default()
        })
    }

    /// The velocities of a frame, from its momenta.
    pub(crate) fn motion(&self, bytes: &[u8], data: &Data) -> Result<Option<Motion>, String> {
        let text = bytes.get(8..).ok_or("the frame is cut short")?;
        let item = Json::parse(std::str::from_utf8(text).map_err(|e| e.to_string())?)?;
        let atoms = self.elements.len();
        let momenta = reals(data, &item, "momenta", little_endian(&item)).map_err(scan_text)?;
        let Some(momenta) = momenta else { return Ok(None) };
        if momenta.len() != 3 * atoms {
            return Err(format!("it has {} momentum values for {atoms} atoms", momenta.len()));
        }
        let mut velocities: Vec<DVec3> =
            momenta.as_chunks::<3>().0.iter().map(|p| DVec3::from_array(*p)).collect();
        over_masses(&mut velocities, self.masses.as_deref(), &self.elements);
        Ok(Some(Motion { velocities, unit: Some(VelocityUnit::Ase), masses: self.masses.clone() }))
    }

    /// A frame that repeats the header must have the first frame's atoms.
    fn same_atoms(&self, data: &Data, item: &Json) -> Result<(), Scan> {
        let Some(numbers) = ints(data, item, "numbers", little_endian(item))? else {
            return Ok(());
        };
        let same = numbers.len() == self.elements.len()
            && numbers.iter().zip(&self.elements).all(|(z, e)| *z == i64::from(e.z()));
        if same {
            Ok(())
        } else {
            Err(Scan::Bad(format!(
                "it has other atoms than the first frame ({} against {})",
                numbers.len(),
                self.elements.len()
            )))
        }
    }
}

fn scan_text(error: Scan) -> String {
    match error {
        Scan::Io(error) => error.to_string(),
        Scan::Bad(message) => message,
    }
}

/// The JSON of the item at `offset`, and where it ends.
fn read_item(data: &Data, offset: u64) -> Result<(Json, u64), Scan> {
    let len = data.len();
    if offset < 48 || offset.saturating_add(8) > len {
        return Err(Scan::Bad("the file ends before it".into()));
    }
    let size = data.read((offset, offset + 8))?;
    let size = i64::from_le_bytes(size.as_ref().try_into().unwrap_or_default());
    let end = u64::try_from(size)
        .ok()
        .and_then(|s| (offset + 8).checked_add(s))
        .filter(|end| *end <= len)
        .ok_or_else(|| Scan::Bad("the file ends inside it".into()))?;
    let text = data.read((offset + 8, end))?;
    let text = std::str::from_utf8(&text).map_err(|e| Scan::Bad(e.to_string()))?;
    Ok((Json::parse(text)?, end))
}

/// Arrays of an item are big-endian only when it says so.
fn little_endian(item: &Json) -> bool {
    item.get("_little_endian").and_then(Json::as_bool).unwrap_or(true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Dtype {
    F64,
    F32,
    I64,
    I32,
    I16,
    I8,
    U8,
    Bool,
}

impl Dtype {
    fn of(name: &str) -> Option<Self> {
        Some(match name {
            "float64" | "<f8" | ">f8" | "f8" => Self::F64,
            "float32" | "<f4" | ">f4" | "f4" => Self::F32,
            "int64" | "<i8" | ">i8" | "i8" => Self::I64,
            "int32" | "<i4" | ">i4" | "i4" => Self::I32,
            "int16" | "<i2" | ">i2" | "i2" => Self::I16,
            "int8" | "i1" => Self::I8,
            "uint8" | "u1" => Self::U8,
            "bool" | "b1" => Self::Bool,
            _ => return None,
        })
    }

    fn size(self) -> usize {
        match self {
            Self::F64 | Self::I64 => 8,
            Self::F32 | Self::I32 => 4,
            Self::I16 => 2,
            Self::I8 | Self::U8 | Self::Bool => 1,
        }
    }

    /// One value from its bytes, as a real.
    fn real(self, b: &[u8], little: bool) -> f64 {
        macro_rules! take {
            ($t:ty) => {{
                let bytes = b.try_into().unwrap_or_default();
                if little { <$t>::from_le_bytes(bytes) } else { <$t>::from_be_bytes(bytes) }
            }};
        }
        match self {
            Self::F64 => take!(f64),
            Self::F32 => f64::from(take!(f32)),
            Self::I64 => take!(i64) as f64,
            Self::I32 => f64::from(take!(i32)),
            Self::I16 => f64::from(take!(i16)),
            Self::I8 => f64::from(b[0] as i8),
            Self::U8 => f64::from(b[0]),
            Self::Bool => f64::from(u8::from(b[0] != 0)),
        }
    }
}

/// An array stored apart from an item's JSON.
#[derive(Debug)]
struct Array {
    shape: Vec<usize>,
    dtype: Dtype,
    offset: u64,
}

/// The array `name` of an item (`"name.": {"ndarray": …}`), if it has one.
fn array(item: &Json, name: &str) -> Result<Option<Array>, Scan> {
    let Some(entry) = item.get(&format!("{name}.")) else { return Ok(None) };
    let Some(Json::List(parts)) = entry.get("ndarray") else { return Ok(None) };
    let bad = || Scan::Bad(format!("the array {name} is not described as ASE describes arrays"));
    let [shape, dtype, offset] = parts.as_slice() else { return Err(bad()) };
    let shape = match shape {
        Json::List(dims) => dims
            .iter()
            .map(|d| d.as_i64().and_then(|d| usize::try_from(d).ok()))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(bad)?,
        _ => return Err(bad()),
    };
    let dtype = dtype.as_str().ok_or_else(bad)?;
    let dtype = Dtype::of(dtype)
        .ok_or_else(|| Scan::Bad(format!("the array {name} has the type {dtype:?}")))?;
    let offset = offset.as_i64().and_then(|o| u64::try_from(o).ok()).ok_or_else(bad)?;
    Ok(Some(Array { shape, dtype, offset }))
}

/// The values of an array, as reals.
fn read_array(data: &Data, a: &Array, little: bool) -> Result<Vec<f64>, Scan> {
    let count: usize = a.shape.iter().product();
    let size = a.dtype.size();
    let end = a.offset.checked_add((count * size) as u64).filter(|end| *end <= data.len());
    let end = end.ok_or_else(|| Scan::Bad("an array runs past the end of the file".into()))?;
    let bytes = data.read((a.offset, end))?;
    Ok(bytes.par_chunks_exact(size).map(|b| a.dtype.real(b, little)).collect())
}

/// Reals named `name`: a stored array, a JSON list (nested or not) or
/// ASE's `{"__ndarray__": [shape, dtype, values]}`.
fn reals(data: &Data, item: &Json, name: &str, little: bool) -> Result<Option<Vec<f64>>, Scan> {
    if let Some(a) = array(item, name)? {
        return read_array(data, &a, little).map(Some);
    }
    let Some(value) = item.get(name) else { return Ok(None) };
    let mut out = Vec::new();
    flatten(value, &mut out)
        .then_some(Some(out))
        .ok_or_else(|| Scan::Bad(format!("{name} is not a list of numbers")))
}

fn flatten(value: &Json, out: &mut Vec<f64>) -> bool {
    match value {
        Json::Number(x) => {
            out.push(*x);
            true
        }
        Json::Bool(b) => {
            out.push(f64::from(u8::from(*b)));
            true
        }
        Json::List(items) => items.iter().all(|v| flatten(v, out)),
        Json::Map(_) => match value.get("__ndarray__") {
            Some(Json::List(parts)) if parts.len() == 3 => flatten(&parts[2], out),
            _ => false,
        },
        _ => false,
    }
}

fn ints(data: &Data, item: &Json, name: &str, little: bool) -> Result<Option<Vec<i64>>, Scan> {
    Ok(reals(data, item, name, little)?.map(|v| v.into_iter().map(|x| x as i64).collect()))
}

fn positions(data: &Data, item: &Json, atoms: usize, little: bool) -> Result<Vec<DVec3>, Scan> {
    let values = reals(data, item, "positions", little)?
        .ok_or_else(|| Scan::Bad("it has no positions".into()))?;
    if values.len() != 3 * atoms {
        return Err(Scan::Bad(format!(
            "it has {} position values for {atoms} atoms",
            values.len()
        )));
    }
    Ok(values.as_chunks::<3>().0.iter().map(|p| DVec3::from_array(*p)).collect())
}

/// The cell of an item; none when it is zero or flat.
fn cell(data: &Data, item: &Json, little: bool) -> Result<Option<Lattice>, Scan> {
    let Some(values) = reals(data, item, "cell", little)? else { return Ok(None) };
    let v = |k: usize| DVec3::new(values[3 * k], values[3 * k + 1], values[3 * k + 2]);
    match values.len() {
        9 => Ok(Lattice::new(v(0), v(1), v(2)).ok()),
        // Lengths of an orthorhombic cell.
        3 => {
            Ok(Lattice::new(DVec3::X * values[0], DVec3::Y * values[1], DVec3::Z * values[2]).ok())
        }
        n => Err(Scan::Bad(format!("its cell has {n} values"))),
    }
}

/// Selective dynamics (true: free) from ASE's `FixAtoms` and `FixCartesian`;
/// other constraints are left out with a note.
fn constraints(item: &Json, atoms: usize, warnings: &mut Vec<String>) -> Option<Vec<bool>> {
    let text = item.get("constraints")?.as_str()?;
    let Ok(Json::List(list)) = Json::parse(text) else { return None };
    let mut flags = vec![true; 3 * atoms];
    let mut any = false;
    let mut others = Vec::new();
    for constraint in &list {
        let name = constraint.get("name").and_then(Json::as_str).unwrap_or("?");
        let kwargs = constraint.get("kwargs");
        let indices = |key: &str| -> Vec<usize> {
            let mut values = Vec::new();
            match kwargs.and_then(|k| k.get(key)) {
                // A mask of every atom, or indices.
                Some(Json::List(l))
                    if l.len() == atoms && l.iter().all(|v| v.as_bool().is_some()) =>
                {
                    l.iter()
                        .enumerate()
                        .filter(|(_, v)| v.as_bool() == Some(true))
                        .for_each(|(i, _)| values.push(i));
                }
                Some(value) => {
                    let mut reals = Vec::new();
                    flatten(value, &mut reals);
                    values.extend(reals.into_iter().filter_map(|x| usize::try_from(x as i64).ok()));
                }
                None => {}
            }
            values.retain(|&i| i < atoms);
            values
        };
        let (fixed, mask) = match name {
            "FixAtoms" => (indices("indices"), [true; 3]),
            "FixCartesian" => {
                let mut mask = [true; 3];
                if let Some(Json::List(m)) = kwargs.and_then(|k| k.get("mask"))
                    && m.len() == 3
                {
                    mask = [0, 1, 2].map(|k| {
                        m[k].as_bool().or(m[k].as_f64().map(|x| x != 0.0)).unwrap_or(true)
                    });
                }
                (indices("a"), mask)
            }
            other => {
                others.push(other.to_owned());
                continue;
            }
        };
        for i in fixed {
            for (axis, &fix) in mask.iter().enumerate() {
                if fix {
                    flags[3 * i + axis] = false;
                    any = true;
                }
            }
        }
    }
    if !others.is_empty() {
        others.sort();
        others.dedup();
        warnings.push(format!("ASE constraints left out: {}", others.join(", ")));
    }
    any.then_some(flags)
}

/// Writes an ASE trajectory frame by frame, as ASE writes one, so that ASE
/// reads it and can append to it.
pub struct TrajWriter<W: Write + Seek> {
    out: W,
    at: u64,
    offsets: Vec<u64>,
    atoms: usize,
    /// Header data, written with the first frame.
    header: Option<(Vec<Element>, [bool; 3], String)>,
}

impl<W: Write + Seek> std::fmt::Debug for TrajWriter<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrajWriter").field("frames", &self.offsets.len()).finish_non_exhaustive()
    }
}

impl<W: Write + Seek> TrajWriter<W> {
    /// A trajectory of the atoms of `first`: its elements, pbc and fixed
    /// atoms (selective dynamics) go into the header.
    pub fn new(first: &Structure, mut out: W) -> io::Result<Self> {
        let mut header = Vec::with_capacity(56);
        header.extend_from_slice(b"- of Ulm");
        header.extend_from_slice(format!("{TAG:16}").as_bytes());
        for value in [3i64, 0, 48, -1] {
            header.extend_from_slice(&value.to_le_bytes());
        }
        out.write_all(&header)?;
        let flags = match first.column(SELECTIVE_DYNAMICS).map(|c| &c.data) {
            Some(ColumnData::Logical { width: 3, values }) => Some(values.as_slice()),
            _ => None,
        };
        Ok(Self {
            out,
            at: header.len() as u64,
            offsets: Vec::new(),
            atoms: first.atoms.len(),
            header: Some((
                first.atoms.elements().to_vec(),
                first.pbc,
                flags.map(constraint_text).unwrap_or_default(),
            )),
        })
    }

    /// Adds a frame: positions in Å, the cell (none: zero) and the energy
    /// in eV if known.
    pub fn frame(
        &mut self,
        lattice: Option<&Lattice>,
        positions: &[DVec3],
        energy: Option<f64>,
    ) -> io::Result<()> {
        if positions.len() != self.atoms {
            return Err(io::Error::other(format!(
                "a frame of {} atoms in a trajectory of {}",
                positions.len(),
                self.atoms
            )));
        }
        let mut json = String::from("{");
        if let Some((elements, pbc, constraints)) = self.header.take() {
            let numbers: Vec<u8> =
                elements.iter().flat_map(|e| i64::from(e.z()).to_le_bytes()).collect();
            let at = self.array(&numbers)?;
            let pbc = pbc.map(|p| if p { "true" } else { "false" }).join(", ");
            let _ = write!(
                json,
                "\"version\": 1, \"pbc\": [{pbc}], \"numbers.\": {{\"ndarray\": [[{}], \"int64\", {at}]}}, ",
                elements.len()
            );
            if !constraints.is_empty() {
                let _ = write!(json, "\"constraints\": {}, ", json_string(&constraints));
            }
        }
        let bytes: Vec<u8> =
            positions.iter().flat_map(|p| p.to_array()).flat_map(f64::to_le_bytes).collect();
        let at = self.array(&bytes)?;
        let _ = write!(
            json,
            "\"positions.\": {{\"ndarray\": [[{}, 3], \"float64\", {at}]}}, ",
            self.atoms
        );
        let vectors = lattice.map_or([DVec3::ZERO; 3], Lattice::vectors);
        let rows: Vec<String> = vectors
            .iter()
            .map(|v| format!("[{}, {}, {}]", number(v.x), number(v.y), number(v.z)))
            .collect();
        let _ = write!(json, "\"cell\": [{}]", rows.join(", "));
        if let Some(energy) = energy {
            let _ = write!(
                json,
                ", \"calculator.\": {{\"name\": \"unknown\", \"energy\": {}}}",
                number(energy)
            );
        }
        json.push('}');
        self.offsets.push(self.at);
        self.put(&(json.len() as i64).to_le_bytes())?;
        self.put(json.as_bytes())
    }

    /// Writes the table of offsets and the count into the header.
    pub fn finish(mut self) -> io::Result<W> {
        let count = self.offsets.len();
        let table = if count <= 1 {
            48
        } else {
            // ASE writes the next offset into the table's free room.
            let mut room = 1;
            while count > room {
                room *= BLOCK;
            }
            self.align()?;
            let table = self.at;
            let mut bytes = Vec::with_capacity(room * 8);
            for k in 0..room {
                bytes
                    .extend_from_slice(&self.offsets.get(k).map_or(0, |o| *o as i64).to_le_bytes());
            }
            self.put(&bytes)?;
            table
        };
        if count == 1 {
            self.out.seek(SeekFrom::Start(48))?;
            self.out.write_all(&(self.offsets[0] as i64).to_le_bytes())?;
        }
        self.out.seek(SeekFrom::Start(32))?;
        self.out.write_all(&(count as i64).to_le_bytes())?;
        self.out.write_all(&(table as i64).to_le_bytes())?;
        self.out.seek(SeekFrom::End(0))?;
        self.out.flush()?;
        Ok(self.out)
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.out.write_all(bytes)?;
        self.at += bytes.len() as u64;
        Ok(())
    }

    /// Pads to 8 bytes as ASE does.
    fn align(&mut self) -> io::Result<()> {
        let pad = (8 - self.at % 8) % 8;
        self.put(&b"########"[..pad as usize])
    }

    fn array(&mut self, bytes: &[u8]) -> io::Result<u64> {
        self.align()?;
        let at = self.at;
        self.put(bytes)?;
        Ok(at)
    }
}

/// ASE's constraints for selective dynamics: atoms fixed on all three axes
/// as `FixAtoms`, the others by their mask as `FixCartesian`.
fn constraint_text(flags: &[bool]) -> String {
    let mut groups: Vec<([bool; 3], Vec<usize>)> = Vec::new();
    for (i, free) in flags.as_chunks::<3>().0.iter().enumerate() {
        let fixed = [!free[0], !free[1], !free[2]];
        if fixed == [false; 3] {
            continue;
        }
        match groups.iter_mut().find(|(m, _)| *m == fixed) {
            Some((_, atoms)) => atoms.push(i),
            None => groups.push((fixed, vec![i])),
        }
    }
    if groups.is_empty() {
        return String::new();
    }
    groups.sort_by_key(|(m, _)| *m != [true; 3]);
    let list = |atoms: &[usize]| atoms.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
    let items: Vec<String> = groups
        .iter()
        .map(|(mask, atoms)| {
            if *mask == [true; 3] {
                format!("{{\"name\": \"FixAtoms\", \"kwargs\": {{\"indices\": [{}]}}}}", list(atoms))
            } else {
                let mask = mask.map(|m| if m { "true" } else { "false" }).join(", ");
                format!(
                    "{{\"name\": \"FixCartesian\", \"kwargs\": {{\"a\": [{}], \"mask\": [{mask}]}}}}",
                    list(atoms)
                )
            }
        })
        .collect();
    format!("[{}]", items.join(", "))
}

/// A number as Python's JSON reads it back exactly.
fn number(x: f64) -> String {
    if x.is_nan() {
        "NaN".into()
    } else if x.is_infinite() {
        if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        format!("{x:?}")
    }
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A JSON value. ASE's JSON may hold `NaN` and `Infinity`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    pub(crate) fn parse(text: &str) -> Result<Json, String> {
        let mut parser = Parser { bytes: text.as_bytes(), at: 0, depth: 0 };
        let value = parser.value()?;
        parser.space();
        if parser.at < parser.bytes.len() {
            return Err(parser.error("text after the JSON value"));
        }
        Ok(value)
    }

    pub(crate) fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub(crate) fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(x) => Some(*x),
            _ => None,
        }
    }

    pub(crate) fn as_i64(&self) -> Option<i64> {
        self.as_f64().filter(|x| x.fract() == 0.0 && x.abs() < 9.0e15).map(|x| x as i64)
    }

    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    depth: usize,
}

impl Parser<'_> {
    fn error(&self, what: &str) -> String {
        format!("bad JSON at byte {}: {what}", self.at)
    }

    fn space(&mut self) {
        while self.bytes.get(self.at).is_some_and(|b| b.is_ascii_whitespace()) {
            self.at += 1;
        }
    }

    fn eat(&mut self, word: &str) -> bool {
        let found = self.bytes[self.at..].starts_with(word.as_bytes());
        if found {
            self.at += word.len();
        }
        found
    }

    fn value(&mut self) -> Result<Json, String> {
        self.space();
        let Some(&b) = self.bytes.get(self.at) else { return Err(self.error("it ends early")) };
        match b {
            b'{' | b'[' => {
                self.depth += 1;
                if self.depth > 128 {
                    return Err(self.error("nested too deep"));
                }
                let value = if b == b'{' { self.map() } else { self.list() };
                self.depth -= 1;
                value
            }
            b'"' => self.string().map(Json::Text),
            _ if self.eat("true") => Ok(Json::Bool(true)),
            _ if self.eat("false") => Ok(Json::Bool(false)),
            _ if self.eat("null") => Ok(Json::Null),
            _ if self.eat("NaN") => Ok(Json::Number(f64::NAN)),
            _ if self.eat("Infinity") => Ok(Json::Number(f64::INFINITY)),
            _ if self.eat("-Infinity") => Ok(Json::Number(f64::NEG_INFINITY)),
            _ => self.number(),
        }
    }

    fn map(&mut self) -> Result<Json, String> {
        self.at += 1;
        let mut entries = Vec::new();
        self.space();
        if self.eat("}") {
            return Ok(Json::Map(entries));
        }
        loop {
            self.space();
            if self.bytes.get(self.at) != Some(&b'"') {
                return Err(self.error("expected a key"));
            }
            let key = self.string()?;
            self.space();
            if !self.eat(":") {
                return Err(self.error("expected ':'"));
            }
            entries.push((key, self.value()?));
            self.space();
            if self.eat(",") {
                continue;
            }
            if self.eat("}") {
                return Ok(Json::Map(entries));
            }
            return Err(self.error("expected ',' or '}'"));
        }
    }

    fn list(&mut self) -> Result<Json, String> {
        self.at += 1;
        let mut items = Vec::new();
        self.space();
        if self.eat("]") {
            return Ok(Json::List(items));
        }
        loop {
            items.push(self.value()?);
            self.space();
            if self.eat(",") {
                continue;
            }
            if self.eat("]") {
                return Ok(Json::List(items));
            }
            return Err(self.error("expected ',' or ']'"));
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.at += 1;
        let mut out = String::new();
        loop {
            let start = self.at;
            while self.bytes.get(self.at).is_some_and(|b| *b != b'"' && *b != b'\\') {
                self.at += 1;
            }
            let run = std::str::from_utf8(&self.bytes[start..self.at])
                .map_err(|_| self.error("not UTF-8"))?;
            out.push_str(run);
            match self.bytes.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let Some(&e) = self.bytes.get(self.at) else {
                        return Err(self.error("it ends in an escape"));
                    };
                    self.at += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let mut code = self.hex()?;
                            if (0xD800..0xDC00).contains(&code) && self.eat("\\u") {
                                let low = self.hex()?;
                                code = 0x10000
                                    + ((code - 0xD800) << 10)
                                    + (low.wrapping_sub(0xDC00) & 0x3FF);
                            }
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                        _ => return Err(self.error("unknown escape")),
                    }
                }
                _ => return Err(self.error("the string is not closed")),
            }
        }
    }

    fn hex(&mut self) -> Result<u32, String> {
        let digits = self.bytes.get(self.at..self.at + 4).ok_or_else(|| self.error("short \\u"))?;
        let text = std::str::from_utf8(digits).map_err(|_| self.error("bad \\u"))?;
        let code = u32::from_str_radix(text, 16).map_err(|_| self.error("bad \\u"))?;
        self.at += 4;
        Ok(code)
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E'))
        {
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or("");
        text.parse::<f64>().map(Json::Number).map_err(|_| {
            self.at = start;
            self.error("expected a value")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_reads_what_python_writes() {
        let value = Json::parse(
            r#" {"a": [1, -2.5e-3, NaN, Infinity, -Infinity], "s": "q\"\\\/\né😀",
               "t": true, "f": false, "n": null, "m": {}, "l": []} "#,
        )
        .unwrap();
        let Some(Json::List(a)) = value.get("a") else { panic!("{value:?}") };
        assert_eq!(a[0].as_i64(), Some(1));
        assert_eq!(a[1].as_f64(), Some(-0.0025));
        assert!(a[2].as_f64().unwrap().is_nan());
        assert_eq!((a[3].as_f64(), a[4].as_f64()), (Some(f64::INFINITY), Some(f64::NEG_INFINITY)));
        assert_eq!(value.get("s").and_then(Json::as_str), Some("q\"\\/\né😀"));
        assert_eq!(value.get("t").and_then(Json::as_bool), Some(true));
        assert_eq!(value.get("n"), Some(&Json::Null));
        assert_eq!(value.get("m"), Some(&Json::Map(Vec::new())));
        for bad in ["", "{", "[1,]", "{\"a\" 1}", "\"open", "tru", "[1] 2", "{1: 2}"] {
            assert!(Json::parse(bad).is_err(), "{bad:?}");
        }
        let deep = "[".repeat(200) + &"]".repeat(200);
        assert!(Json::parse(&deep).unwrap_err().contains("deep"));
    }

    #[test]
    fn numbers_and_strings_are_written_for_python() {
        for x in [0.0, -0.0, 1.0, 19.390_937_308_361_615, -705.925_920_286_434_8, 1e-300, 6.02e23] {
            let text = number(x);
            assert_eq!(Json::parse(&text).unwrap().as_f64().map(f64::to_bits), Some(x.to_bits()));
        }
        assert_eq!(number(f64::NAN), "NaN");
        assert_eq!(number(f64::NEG_INFINITY), "-Infinity");
        let text = "[{\"name\": \"FixAtoms\"}]\n\t\u{1}";
        assert_eq!(Json::parse(&json_string(text)).unwrap().as_str(), Some(text));
    }

    #[test]
    fn selective_dynamics_becomes_fix_atoms_and_fix_cartesian() {
        let free = [true; 3];
        let flags: Vec<bool> =
            [[false; 3], free, [true, true, false], [false; 3], [true, true, false]].concat();
        let text = constraint_text(&flags);
        assert_eq!(
            text,
            "[{\"name\": \"FixAtoms\", \"kwargs\": {\"indices\": [0, 3]}}, \
             {\"name\": \"FixCartesian\", \"kwargs\": {\"a\": [2, 4], \"mask\": [false, false, true]}}]"
        );
        let item = Json::Map(vec![("constraints".into(), Json::Text(text))]);
        assert_eq!(constraints(&item, 5, &mut Vec::new()), Some(flags));
        assert_eq!(constraint_text(&[true; 6]), "");
    }
}
