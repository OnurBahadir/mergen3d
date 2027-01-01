//! phonopy's phonon files: `band.yaml`, `mesh.yaml` and `qpoints.yaml`.
//!
//! The header (cell, counts, path labels) is read as YAML. The `phonon:`
//! list is split at its q-points, which are scanned for their frequencies
//! side by side. Eigenvectors are read when asked for, one q-point at a
//! time: from the file itself, or from memory for a compressed file, so a
//! large `mesh.yaml` is not held in memory.
//!
//! `qpoints.yaml` carries no structure; it is taken from `phonopy.yaml`,
//! `phonopy_disp.yaml`, `band.yaml` or `mesh.yaml` beside it, whichever has
//! the same atom count and reciprocal lattice.
//!
//! The modes of a DFT or quantum-chemistry program's output are held the
//! same way, as those of one q-point, Γ ([`Phonons::of_calculation`]); a
//! molecule's have no cell.

use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_core::modes::ComplexVectors;
use mergen3d_core::{Element, Lattice, Site, Structure};
use rayon::prelude::*;

use crate::calculation::{Calculation, OutputKind};
use crate::trajectory::Data;
use crate::yaml::{self, Value};
use crate::{Compression, ReadError, compress};

/// Å per Bohr (CODATA 2018), for calculators whose files are in atomic
/// units (Quantum ESPRESSO, ABINIT, …).
pub const BOHR: f64 = 0.529_177_210_903;

/// THz → cm⁻¹ and THz → meV.
pub const THZ_TO_INVERSE_CM: f64 = 33.356_409_519_815_2;
pub const THZ_TO_MEV: f64 = 4.135_667_696;

/// Files that may hold the structure of a `qpoints.yaml`, in the order they
/// are tried.
const CELL_FILES: [&str; 4] = ["phonopy.yaml", "phonopy_disp.yaml", "band.yaml", "mesh.yaml"];

/// Which file of modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhononKind {
    /// Bands along a path (`band.yaml`).
    Band,
    /// A sampling mesh (`mesh.yaml`).
    Mesh,
    /// Chosen q-points (`qpoints.yaml`).
    Qpoints,
    /// The normal modes in a program's output.
    Calculation(OutputKind),
}

impl PhononKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Band => "phonopy band structure",
            Self::Mesh => "phonopy mesh",
            Self::Qpoints => "phonopy q-points",
            Self::Calculation(kind) => kind.name(),
        }
    }

    /// Short name for tabs.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::Band => "BAND",
            Self::Mesh => "MESH",
            Self::Qpoints => "QPOINTS",
            Self::Calculation(kind) => kind.short_name(),
        }
    }

    /// A phonopy file, from a name such as `band.yaml`, `mesh-444.yaml` or
    /// `qpoints.yaml.xz`.
    pub fn from_path(path: &Path) -> Option<Self> {
        let path = match Compression::from_path(path) {
            Compression::None => path,
            _ => Path::new(path.file_stem()?),
        };
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        if !(name.ends_with(".yaml") || name.ends_with(".yml")) {
            return None;
        }
        [("band", Self::Band), ("mesh", Self::Mesh), ("qpoints", Self::Qpoints)]
            .into_iter()
            .find(|(start, _)| name.starts_with(start))
            .map(|(_, kind)| kind)
    }

    /// From the start of a file: phonopy's lists have `nqpoint:` and a
    /// `phonon:` key; a mesh names its `mesh:`, a band structure its
    /// segments.
    pub fn sniff(head: &str) -> Option<Self> {
        let key = |k: &str| head.lines().any(|l| l.starts_with(k));
        if !key("nqpoint:") || !(key("phonon:") || key("reciprocal_lattice:")) {
            return None;
        }
        Some(if key("mesh:") {
            Self::Mesh
        } else if key("segment_nqpoint:") || key("npath:") {
            Self::Band
        } else {
            Self::Qpoints
        })
    }
}

/// The primitive cell, or the molecule, the modes belong to.
#[derive(Clone, Debug, PartialEq)]
pub struct PhononCell {
    /// In Å; `None` for a molecule.
    pub lattice: Option<Lattice>,
    /// Symbols as the file writes them (`Fe1` when phonopy tells atoms of
    /// one element apart).
    pub symbols: Vec<String>,
    pub elements: Vec<Element>,
    /// Cartesian, in Å.
    pub positions: Vec<DVec3>,
    /// In amu.
    pub masses: Vec<f64>,
}

impl PhononCell {
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// The cell as a structure: one site per symbol.
    pub fn structure(&self, title: &str) -> Structure {
        let mut structure = match self.lattice {
            Some(lattice) => Structure::crystal(title, lattice),
            None => Structure::molecule(title),
        };
        let mut sites: HashMap<&str, u32> = HashMap::new();
        for ((symbol, &element), &position) in
            self.symbols.iter().zip(&self.elements).zip(&self.positions)
        {
            let site = *sites.entry(symbol).or_insert_with(|| {
                if symbol == element.symbol() {
                    structure.element_site(element)
                } else {
                    structure.add_site(Site::new(symbol.as_str(), element))
                }
            });
            structure.push_atom(position, site);
        }
        structure
    }
}

/// A q-point and its frequencies.
#[derive(Clone, Debug, PartialEq)]
pub struct QPoint {
    /// Reduced coordinates of the reciprocal lattice.
    pub q: DVec3,
    /// Distance along the band path (`band.yaml`), in the file's 1/length.
    pub distance: Option<f64>,
    /// Multiplicity in the mesh (`mesh.yaml` with symmetry).
    pub weight: Option<u32>,
    /// The name of a special point at the end of a path segment (Γ, X, …).
    pub label: Option<String>,
    /// In THz, one per band, ascending; imaginary frequencies are negative.
    pub frequencies: Vec<f64>,
}

/// Where eigenvectors come from.
#[derive(Debug)]
enum Source {
    /// A phonopy file, and each q-point's bytes in it, start and end.
    File(Data, Vec<(u64, u64)>),
    /// Those of Γ, one per band.
    Vectors(Vec<ComplexVectors>),
}

/// A file of modes, open for reading eigenvectors.
#[derive(Debug)]
pub struct Phonons {
    pub kind: PhononKind,
    pub path: PathBuf,
    pub compression: Compression,
    pub cell: PhononCell,
    /// The file the cell came from, when the file itself has none.
    pub cell_from: Option<PathBuf>,
    /// The sampling mesh of `mesh.yaml`.
    pub mesh: Option<[u32; 3]>,
    pub qpoints: Vec<QPoint>,
    /// Whether the file has eigenvectors (phonopy writes them only when
    /// asked: `--eigvecs`, `EIGENVECTORS = .TRUE.`).
    pub has_eigenvectors: bool,
    /// Things assumed or repaired while reading.
    pub warnings: Vec<String>,
    source: Source,
}

impl Phonons {
    /// Reads a phonopy file's header and frequencies.
    pub fn open(path: &Path) -> Result<Self, ReadError> {
        let (bytes, compression) = compress::decompress(std::fs::read(path)?)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|e| ReadError::parse(format!("the file is not UTF-8 text ({e})")))?;
        let kind = PhononKind::from_path(path)
            .or_else(|| PhononKind::sniff(&text[..floor_boundary(text, 1 << 16)]))
            .ok_or(ReadError::UnknownFormat)?;
        let mut warnings = Vec::new();
        let (header_end, list) =
            phonon_list(text).ok_or_else(|| ReadError::parse("the file has no `phonon:` list"))?;
        let header = yaml::parse(&text[..header_end], 1)?;
        let natom = header
            .get("natom")
            .and_then(Value::as_usize)
            .filter(|&n| n > 0)
            .ok_or_else(|| ReadError::parse("the header gives no atom count (`natom`)"))?;
        let unit = length_unit(header.get("length_unit"))?;
        let reciprocal = reciprocal_lattice(&header, unit);
        let (cell, cell_from) = match cell_of(&header, unit, &mut warnings)? {
            Some(cell) => (cell, None),
            None => {
                let (cell, from) = sibling_cell(path, natom, reciprocal, &mut warnings)?;
                (cell, Some(from))
            }
        };
        if cell.len() != natom {
            return Err(ReadError::parse(format!(
                "the header gives {natom} atoms, the cell has {}",
                cell.len()
            )));
        }
        let mesh =
            header.get("mesh").and_then(Value::as_vec3).map(|m| m.to_array().map(|x| x as u32));

        let starts: Vec<usize> = std::iter::once(list)
            .filter(|&at| text[at..].starts_with("- q-position:"))
            .chain(text[list..].match_indices("\n- q-position:").map(|(at, _)| list + at + 1))
            .collect();
        if starts.is_empty() {
            return Err(ReadError::parse("the `phonon:` list has no q-points"));
        }
        let spans: Vec<(u64, u64)> = starts
            .iter()
            .zip(starts.iter().skip(1).copied().chain(std::iter::once(text.len())))
            .map(|(&s, e)| (s as u64, e as u64))
            .collect();
        let mut qpoints = spans
            .par_iter()
            .enumerate()
            .map(|(i, &(s, e))| {
                scan_qpoint(&text[s as usize..e as usize], natom)
                    .map_err(|m| ReadError::parse(format!("q-point {}: {m}", i + 1)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if let Some(n) = header.get("nqpoint").and_then(Value::as_usize)
            && n != qpoints.len()
        {
            warnings.push(format!(
                "the header lists {n} q-points, the file has {}; it may be cut short",
                qpoints.len()
            ));
        }
        if kind == PhononKind::Band {
            label_segments(&header, &mut qpoints);
        }
        let (s, e) = spans[0];
        let has_eigenvectors = text[s as usize..e as usize].contains("eigenvector:");

        let data = if compression == Compression::None {
            let file = File::open(path)?;
            let len = file.metadata()?.len();
            drop(bytes);
            Data::File { path: path.to_owned(), file, len }
        } else {
            Data::Memory(bytes)
        };
        Ok(Self {
            kind,
            path: path.to_owned(),
            compression,
            cell,
            cell_from,
            mesh,
            qpoints,
            has_eigenvectors,
            warnings,
            source: Source::File(data, spans),
        })
    }

    /// The modes of an output file, if it has any.
    pub fn of_calculation(calculation: &Calculation) -> Option<Self> {
        let modes = calculation.modes.as_ref()?;
        let atoms = &calculation.atoms;
        let (labels, elements) = (atoms.atoms.sites(), atoms.atoms.elements());
        let symbol = |(&site, element): (&u32, &Element)| {
            atoms.sites.get(site as usize).map_or(element.symbol(), |s| &s.label).to_owned()
        };
        let vectors: Vec<ComplexVectors> = modes
            .vectors
            .iter()
            .map(|v| ComplexVectors { re: v.clone(), im: vec![DVec3::ZERO; v.len()] })
            .collect();
        Some(Self {
            kind: PhononKind::Calculation(calculation.kind),
            path: calculation.path.clone(),
            compression: calculation.compression,
            cell: PhononCell {
                lattice: modes.lattice,
                symbols: labels.iter().zip(elements).map(symbol).collect(),
                elements: elements.to_vec(),
                positions: modes.positions.clone(),
                masses: modes.masses.clone(),
            },
            cell_from: None,
            mesh: None,
            qpoints: vec![QPoint {
                q: DVec3::ZERO,
                distance: None,
                weight: None,
                label: modes.lattice.map(|_| "Γ".to_owned()),
                frequencies: modes.frequencies.clone(),
            }],
            has_eigenvectors: !vectors.is_empty(),
            warnings: Vec::new(),
            source: Source::Vectors(vectors),
        })
    }

    /// Whether the modes are those of a molecule.
    pub fn is_molecule(&self) -> bool {
        self.cell.lattice.is_none()
    }

    /// Bands per q-point: three per atom, but for programs that leave out
    /// the motions of a molecule as a whole.
    pub fn band_count(&self) -> usize {
        self.qpoints.first().map_or(0, |q| q.frequencies.len())
    }

    /// The cell as a structure, titled with the file's name.
    pub fn structure(&self) -> Structure {
        let title = self.path.file_name().map(|n| n.to_string_lossy().into_owned());
        self.cell.structure(title.as_deref().unwrap_or("phonopy"))
    }

    /// The eigenvectors of every band at q-point `q` (from 0): one complex
    /// 3-vector per atom, Cartesian, mass-weighted and normalized as phonopy
    /// writes them.
    pub fn eigenvectors(&self, q: usize) -> Result<Vec<ComplexVectors>, ReadError> {
        if !self.has_eigenvectors {
            return Err(ReadError::parse(match self.kind {
                PhononKind::Calculation(_) => "the file has the frequencies only",
                _ => {
                    "the file has no eigenvectors; have phonopy write them with --eigvecs \
                     (EIGENVECTORS = .TRUE.)"
                }
            }));
        }
        let no_point = || ReadError::parse(format!("there is no q-point {}", q + 1));
        let (data, spans) = match &self.source {
            Source::File(data, spans) => (data, spans),
            Source::Vectors(vectors) if q == 0 => return Ok(vectors.clone()),
            Source::Vectors(_) => return Err(no_point()),
        };
        let span = *spans.get(q).ok_or_else(no_point)?;
        let bytes = data.read(span)?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|e| ReadError::parse(format!("the file is not UTF-8 text ({e})")))?;
        read_eigenvectors(text, self.cell.len())
            .map_err(|m| ReadError::parse(format!("q-point {}: {m}", q + 1)))
    }
}

/// Where the header ends and the `phonon:` list starts.
fn phonon_list(text: &str) -> Option<(usize, usize)> {
    let at = if text.starts_with("phonon:") {
        0
    } else {
        text.match_indices("\nphonon:").map(|(at, _)| at + 1).next()?
    };
    let list = text[at..].find('\n').map_or(text.len(), |n| at + n + 1);
    Some((at, list))
}

/// The largest char boundary at or below `at`.
fn floor_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Å per length unit of the file.
fn length_unit(value: Option<&Value>) -> Result<f64, ReadError> {
    match value.and_then(Value::as_str).map(str::to_ascii_lowercase).as_deref() {
        None | Some("angstrom") | Some("ang") | Some("a") => Ok(1.0),
        Some("au") | Some("bohr") => Ok(BOHR),
        Some("nm") => Ok(10.0),
        Some(other) => Err(ReadError::parse(format!("unknown length unit {other:?}"))),
    }
}

/// The reciprocal lattice of the header in 1/Å, rows a*, b*, c*.
fn reciprocal_lattice(header: &Value, unit: f64) -> Option<[DVec3; 3]> {
    let rows = header.get("reciprocal_lattice")?.as_seq()?;
    match rows {
        [a, b, c] => Some([a.as_vec3()? / unit, b.as_vec3()? / unit, c.as_vec3()? / unit]),
        _ => None,
    }
}

/// The cell of a mapping with `lattice` and `points`, if it has them.
fn cell_of(
    map: &Value,
    unit: f64,
    warnings: &mut Vec<String>,
) -> Result<Option<PhononCell>, ReadError> {
    let (Some(lattice), Some(points)) = (map.get("lattice"), map.get("points")) else {
        return Ok(None);
    };
    let rows = lattice
        .as_seq()
        .filter(|rows| rows.len() == 3)
        .ok_or_else(|| ReadError::parse("`lattice` needs three rows"))?;
    let vector = |i: usize| {
        rows[i]
            .as_vec3()
            .map(|v| v * unit)
            .ok_or_else(|| ReadError::parse(format!("lattice row {} is not three numbers", i + 1)))
    };
    let lattice = Lattice::new(vector(0)?, vector(1)?, vector(2)?)
        .map_err(|e| ReadError::parse(format!("the lattice: {e}")))?;
    let points = points.as_seq().ok_or_else(|| ReadError::parse("`points` is not a list"))?;
    let mut cell = PhononCell {
        lattice: Some(lattice),
        symbols: Vec::with_capacity(points.len()),
        elements: Vec::with_capacity(points.len()),
        positions: Vec::with_capacity(points.len()),
        masses: Vec::with_capacity(points.len()),
    };
    let mut guessed = Vec::new();
    for (i, point) in points.iter().enumerate() {
        let what = |m: &str| ReadError::parse(format!("point {}: {m}", i + 1));
        let symbol =
            point.get("symbol").and_then(Value::as_str).ok_or_else(|| what("no symbol"))?;
        let element = Element::from_symbol(symbol.trim_end_matches(|c: char| c.is_ascii_digit()))
            .ok_or_else(|| what(&format!("unknown element {symbol:?}")))?;
        let f = point
            .get("coordinates")
            .and_then(Value::as_vec3)
            .ok_or_else(|| what("no fractional coordinates"))?;
        let mass = match point.get("mass").and_then(Value::as_f64) {
            Some(m) if m > 0.0 => m,
            _ => {
                guessed.push(symbol.to_owned());
                element.mass()
            }
        };
        cell.symbols.push(symbol.to_owned());
        cell.elements.push(element);
        cell.positions.push(lattice.to_cartesian(f));
        cell.masses.push(mass);
    }
    if !guessed.is_empty() {
        guessed.dedup();
        warnings.push(format!(
            "no mass given for {}; the standard atomic mass is used",
            guessed.join(", ")
        ));
    }
    Ok(Some(cell))
}

/// The structure of a file that has none, from a phonopy file beside it.
fn sibling_cell(
    path: &Path,
    natom: usize,
    reciprocal: Option<[DVec3; 3]>,
    warnings: &mut Vec<String>,
) -> Result<(PhononCell, PathBuf), ReadError> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let own = path.canonicalize().ok();
    let mut tried = Vec::new();
    for name in CELL_FILES {
        for suffix in ["", ".gz", ".xz", ".bz2", ".zst"] {
            let candidate = dir.join(format!("{name}{suffix}"));
            if !candidate.is_file() || candidate.canonicalize().ok() == own {
                continue;
            }
            let mut notes = Vec::new();
            match read_cell_file(&candidate, &mut notes) {
                Ok(Some(cell)) if cell.len() == natom && same_reciprocal(&cell, reciprocal) => {
                    warnings.extend(notes);
                    warnings.push(format!(
                        "the structure comes from {}",
                        candidate.file_name().unwrap_or_default().to_string_lossy()
                    ));
                    return Ok((cell, candidate));
                }
                Ok(_) => tried.push(format!(
                    "{} (another cell)",
                    candidate.file_name().unwrap_or_default().to_string_lossy()
                )),
                Err(e) => tried.push(format!(
                    "{} ({e})",
                    candidate.file_name().unwrap_or_default().to_string_lossy()
                )),
            }
        }
    }
    let mut message = format!(
        "{} has no structure; put phonopy.yaml, phonopy_disp.yaml, band.yaml or mesh.yaml of \
         the same run beside it",
        path.file_name().unwrap_or_default().to_string_lossy()
    );
    if !tried.is_empty() {
        message += &format!(" (tried {})", tried.join(", "));
    }
    Err(ReadError::parse(message))
}

/// The primitive cell of `phonopy.yaml` or `phonopy_disp.yaml`, or the cell
/// of a band or mesh file's header.
fn read_cell_file(
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<PhononCell>, ReadError> {
    let (bytes, _) = compress::decompress(std::fs::read(path)?)?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|e| ReadError::parse(format!("not UTF-8 text ({e})")))?;
    if let Some((block, first)) = top_level_block(text, "primitive_cell:") {
        let unit = top_level_block(text, "physical_unit:")
            .map(|(b, line)| yaml::parse(b, line))
            .transpose()?
            .and_then(|v| v.get("physical_unit").and_then(|u| u.get("length")).cloned());
        let unit = length_unit(unit.as_ref())?;
        let value = yaml::parse(block, first)?;
        let primitive = value.get("primitive_cell").unwrap_or(&Value::Null);
        return cell_of(primitive, unit, warnings);
    }
    let Some((end, _)) = phonon_list(text) else { return Ok(None) };
    let header = yaml::parse(&text[..end], 1)?;
    let unit = length_unit(header.get("length_unit"))?;
    cell_of(&header, unit, warnings)
}

/// The lines of top-level key `key` (with its line) and the number of its
/// line: up to the next line that starts another top-level key.
fn top_level_block<'a>(text: &'a str, key: &str) -> Option<(&'a str, usize)> {
    let start = if text.starts_with(key) {
        0
    } else {
        text.match_indices(&format!("\n{key}")).map(|(at, _)| at + 1).next()?
    };
    let first = text[..start].matches('\n').count() + 1;
    let mut end = text.len();
    let mut at = text[start..].find('\n').map_or(text.len(), |n| start + n + 1);
    while at < text.len() {
        let line = &text[at..];
        let next = line.find('\n').map_or(text.len(), |n| at + n + 1);
        let starts_key = line
            .as_bytes()
            .first()
            .is_some_and(|&b| !matches!(b, b' ' | b'-' | b'#' | b'\r' | b'\n'));
        if starts_key {
            end = at;
            break;
        }
        at = next;
    }
    Some((&text[start..end], first))
}

/// Whether the cell's reciprocal lattice is the one given (when one is).
fn same_reciprocal(cell: &PhononCell, reciprocal: Option<[DVec3; 3]>) -> bool {
    let Some(rows) = reciprocal else { return true };
    let Some(lattice) = cell.lattice else { return false };
    let r = lattice.reciprocal();
    let ours = r.vectors();
    ours.iter().zip(&rows).all(|(a, b)| (*a - *b).abs().max_element() < 1e-6 * (1.0 + a.length()))
}

/// Gives the special points of a band path their names: `labels` pairs the
/// two ends of each segment of `segment_nqpoint` points.
fn label_segments(header: &Value, qpoints: &mut [QPoint]) {
    let (Some(labels), Some(counts)) = (
        header.get("labels").and_then(Value::as_seq),
        header.get("segment_nqpoint").and_then(Value::as_seq),
    ) else {
        return;
    };
    let mut start = 0;
    for (pair, count) in labels.iter().zip(counts) {
        let Some(count) = count.as_usize().filter(|&n| n > 0) else { return };
        let end = start + count - 1;
        if let Some([a, b]) = pair.as_seq().and_then(|p| <&[Value; 2]>::try_from(p).ok()) {
            for (at, label) in [(start, a), (end, b)] {
                if let (Some(q), Some(name)) = (qpoints.get_mut(at), label.as_str()) {
                    q.label = Some(display_label(name));
                }
            }
        }
        start += count;
    }
}

/// A special point's name without LaTeX: `$\Gamma$` → `Γ`.
pub fn display_label(name: &str) -> String {
    const GREEK: [(&str, &str); 8] = [
        ("\\Gamma", "Γ"),
        ("\\Delta", "Δ"),
        ("\\Sigma", "Σ"),
        ("\\Lambda", "Λ"),
        ("\\Pi", "Π"),
        ("\\Xi", "Ξ"),
        ("\\Omega", "Ω"),
        ("\\mathrm", ""),
    ];
    let mut out = name.replace('$', "");
    for (tex, letter) in GREEK {
        out = out.replace(tex, letter);
    }
    out.replace(['{', '}', '_'], "").trim().to_owned()
}

/// The q-point, distance, weight, label and frequencies of one item of the
/// `phonon:` list.
fn scan_qpoint(text: &str, natom: usize) -> Result<QPoint, String> {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    let q = first
        .strip_prefix("- q-position:")
        .and_then(|rest| vec3(yaml::strip_comment(rest)))
        .ok_or("the q-position is not three numbers")?;
    let mut point = QPoint {
        q,
        distance: None,
        weight: None,
        label: None,
        frequencies: Vec::with_capacity(3 * natom),
    };
    for line in lines {
        let t = line.trim_start();
        // Eigenvector rows and atom markers are most of the text.
        if t.starts_with('-') || t.is_empty() {
            continue;
        }
        let value = |key: &str| {
            t.strip_prefix(key).map(|rest| yaml::strip_comment(rest).trim().trim_end_matches('\r'))
        };
        if let Some(v) = value("frequency:") {
            let f: f64 = v.parse().map_err(|_| format!("frequency {v:?} is not a number"))?;
            point.frequencies.push(f);
        } else if let Some(v) = value("distance:") {
            point.distance = v.parse().ok();
        } else if let Some(v) = value("weight:") {
            point.weight = v.parse().ok();
        } else if let Some(v) = value("label:") {
            point.label = Some(display_label(v.trim_matches(['\'', '"'])));
        }
    }
    if point.frequencies.len() != 3 * natom {
        return Err(format!(
            "{} bands for {natom} atoms; there should be {}",
            point.frequencies.len(),
            3 * natom
        ));
    }
    Ok(point)
}

/// `[ x, y, z ]`.
fn vec3(text: &str) -> Option<DVec3> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut it = inner.split(',').map(|x| x.trim().parse::<f64>());
    let v = DVec3::new(it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
    it.next().is_none().then_some(v)
}

/// `[ re, im ]`.
fn complex(text: &str) -> Option<(f64, f64)> {
    let inner = text.trim().strip_prefix('[')?.strip_suffix(']')?;
    let (re, im) = inner.split_once(',')?;
    Some((re.trim().parse().ok()?, im.trim().parse().ok()?))
}

/// The eigenvectors of every band of one item of the `phonon:` list.
fn read_eigenvectors(text: &str, natom: usize) -> Result<Vec<ComplexVectors>, String> {
    let rows = 3 * natom;
    let mut bands = Vec::with_capacity(rows);
    let mut values: Vec<(f64, f64)> = Vec::with_capacity(rows);
    let mut reading = false;
    let finish = |values: &mut Vec<(f64, f64)>, bands: &mut Vec<ComplexVectors>| {
        if values.len() != rows {
            return Err(format!(
                "band {} has {} eigenvector components for {natom} atoms",
                bands.len() + 1,
                values.len()
            ));
        }
        let mut v = ComplexVectors::zeros(natom);
        for (atom, [x, y, z]) in values.as_chunks::<3>().0.iter().enumerate() {
            v.re[atom] = DVec3::new(x.0, y.0, z.0);
            v.im[atom] = DVec3::new(x.1, y.1, z.1);
        }
        bands.push(v);
        values.clear();
        Ok(())
    };
    let mut started = false;
    for line in text.lines() {
        let t = line.trim().trim_end_matches('\r');
        if t.starts_with("frequency:") {
            if started {
                finish(&mut values, &mut bands)?;
            }
            started = true;
            reading = false;
        } else if t.starts_with("eigenvector:") {
            reading = true;
        } else if reading {
            if let Some(row) = t.strip_prefix('-').map(str::trim_start)
                && row.starts_with('[')
            {
                let row = yaml::strip_comment(row);
                values.push(complex(row).ok_or_else(|| format!("{row:?} is not [ re, im ]"))?);
            } else if !t.starts_with('-') && !t.is_empty() {
                reading = false;
            }
        }
    }
    if started {
        finish(&mut values, &mut bands)?;
    }
    if bands.len() != rows {
        return Err(format!("{} bands with eigenvectors for {natom} atoms", bands.len()));
    }
    Ok(bands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_come_from_names_and_text() {
        assert_eq!(PhononKind::from_path(Path::new("x/band.yaml")), Some(PhononKind::Band));
        assert_eq!(PhononKind::from_path(Path::new("mesh-444.yaml.xz")), Some(PhononKind::Mesh));
        assert_eq!(PhononKind::from_path(Path::new("QPOINTS.yaml")), Some(PhononKind::Qpoints));
        assert_eq!(PhononKind::from_path(Path::new("band.dat")), None);
        assert_eq!(PhononKind::from_path(Path::new("phonopy.yaml")), None);
        let mesh = "mesh: [ 4, 4, 4 ]\nnqpoint: 8\nphonon:\n";
        assert_eq!(PhononKind::sniff(mesh), Some(PhononKind::Mesh));
        let band = "nqpoint: 3\nnpath: 1\nphonon:\n";
        assert_eq!(PhononKind::sniff(band), Some(PhononKind::Band));
        assert_eq!(PhononKind::sniff("nqpoint: 1\nphonon:\n"), Some(PhononKind::Qpoints));
        assert_eq!(PhononKind::sniff("phonopy:\n  version: 2\n"), None);
    }

    #[test]
    fn labels_lose_their_latex() {
        assert_eq!(display_label("$\\Gamma$"), "Γ");
        assert_eq!(display_label("X"), "X");
        assert_eq!(display_label("$\\mathrm{K}_1$"), "K1");
    }

    #[test]
    fn a_qpoint_item_scans() {
        let item = "- q-position: [    0.5000000,    0.0000000,    0.5000000 ]\r
  distance:    0.1773050\r
  band:\r
  - # 1\r
    frequency:   -1.25\r
    eigenvector:\r
    - # atom 1\r
      - [  1.0,  0.0 ]\r
      - [  0.0,  0.5 ]\r
      - [  0.0,  0.0 ]\r
  - # 2\r
    frequency:    2.5\r
    eigenvector:\r
    - # atom 1\r
      - [  0.0,  0.0 ]\r
      - [  1.0,  0.0 ]\r
      - [  0.0, -0.5 ]\r
  - # 3\r
    frequency:    3.0\r
    group_velocity: [ 0.1, 0.2, 0.3 ]\r
    eigenvector:\r
    - # atom 1\r
      - [  0.0,  0.0 ]\r
      - [  0.0,  0.0 ]\r
      - [  1.0,  0.0 ]\r
";
        let q = scan_qpoint(item, 1).unwrap();
        assert_eq!(q.q, DVec3::new(0.5, 0.0, 0.5));
        assert_eq!(q.distance, Some(0.177305));
        assert_eq!(q.frequencies, [-1.25, 2.5, 3.0]);
        let e = read_eigenvectors(item, 1).unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].re[0], DVec3::X);
        assert_eq!(e[0].im[0], DVec3::new(0.0, 0.5, 0.0));
        assert_eq!(e[1].im[0], DVec3::new(0.0, 0.0, -0.5));
        assert_eq!(e[2].re[0], DVec3::Z);
        assert!(scan_qpoint(item, 2).is_err());
        assert!(read_eigenvectors(item, 2).is_err());
    }

    #[test]
    fn top_level_blocks_stop_at_the_next_key() {
        let text = "a:\n  x: 1\nprimitive_cell:\n  lattice:\n  - [ 1, 0, 0 ]\n# note\nunit_cell:\n  y: 2\n";
        let (block, line) = top_level_block(text, "primitive_cell:").unwrap();
        assert_eq!(block, "primitive_cell:\n  lattice:\n  - [ 1, 0, 0 ]\n# note\n");
        assert_eq!(line, 3);
        assert!(top_level_block(text, "supercell:").is_none());
    }
}
