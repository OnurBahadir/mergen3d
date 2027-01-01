//! Reading and writing structure files and volumetric data.
//!
//! Formats are recognized by file name first and by content second; gzip,
//! xz, bzip2 and zstd compression is undone transparently on reading and
//! applied on writing when the file name asks for it (`.cif.gz`).
//!
//! [`calculation`] reads the output of DFT and quantum-chemistry programs,
//! [`input`] their input files, which are written back with everything but
//! the structure kept.

pub mod ase;
pub mod calculation;
pub mod cif;
pub mod compress;
pub mod input;
pub mod lammps;
pub mod mol;
pub mod pdb;
pub mod phonopy;
pub mod poscar;
mod text;
pub mod trajectory;
pub mod volume;
pub mod xdatcar;
pub mod xyz;
mod yaml;
pub mod zip;

use std::fmt;
use std::path::Path;

pub use calculation::{Calculation, OutputKind};
pub use compress::Compression;
use mergen3d_core::{Element, Structure, StructureError, Volume};
pub use phonopy::{PhononKind, Phonons};
pub use trajectory::{Frame, FrameSource, Motion, Trajectory, TrajectoryFormat, VelocityUnit};
pub use volume::VaspKind;

/// What reading may need beyond the file itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadOptions {
    /// Elements of LAMMPS atom types 1, 2, …, when the file names none.
    pub lammps_types: Vec<Element>,
}

/// Names of the per-atom columns the readers create and the writers use.
pub mod columns {
    /// Three flags per atom: may x, y and z move (POSCAR selective
    /// dynamics, extended XYZ `move_mask`).
    pub const SELECTIVE_DYNAMICS: &str = "selective_dynamics";
    /// Integer formal charge (MOL/SDF, PDB).
    pub const FORMAL_CHARGE: &str = "formal_charge";
    pub const ATOM_NAME: &str = "atom_name";
    pub const RESIDUE_NAME: &str = "residue_name";
    pub const RESIDUE_NUMBER: &str = "residue_number";
    pub const CHAIN_ID: &str = "chain_id";
    pub const INSERTION_CODE: &str = "insertion_code";
    pub const ALT_LOC: &str = "alt_loc";
    pub const HETATM: &str = "hetatm";
    /// Isotropic B in Å², per atom.
    pub const B_FACTOR: &str = "b_factor";
    /// Magnetic moment (magnetic CIF), Cartesian, in Bohr magnetons.
    pub const MAGNETIC_MOMENT: &str = "magnetic_moment";
    /// Force on the atom (extended XYZ), Cartesian, in eV/Å.
    pub const FORCES: &str = "forces";
    /// How a vibrational mode displaces the atom at phase 0, Cartesian, in
    /// Å.
    pub const MODE_DISPLACEMENT: &str = "mode_displacement";
}

/// How VASP files are named when they have no extension: a file whose name
/// starts with one of these (`POSCAR_relaxed`, `CHGCAR.gz`) is read as VASP.
pub const VASP_NAMES: [&str; 8] =
    ["POSCAR", "CONTCAR", "CHGCAR", "CHG", "LOCPOT", "ELFCAR", "PARCHG", "AECCAR"];

/// A structure file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Cif,
    Poscar,
    Xyz,
    Pdb,
    Mol,
    /// XCrySDen structure and data grid file.
    Xsf,
    /// Gaussian cube: a structure with a grid (read only as a structure
    /// format; written with [`write_volume_file`]).
    Cube,
    /// LAMMPS data file (`read_data`, `write_data`).
    LammpsData,
    /// Input of Quantum ESPRESSO's `pw.x`.
    EspressoInput,
    /// CASTEP `.cell`.
    CastepCell,
    /// FHI-aims `geometry.in`.
    AimsGeometry,
    /// Gaussian input, `.gjf` or `.com`.
    GaussianInput,
    /// ORCA input, `.inp`.
    OrcaInput,
}

impl Format {
    pub const ALL: [Self; 13] = [
        Self::Cif,
        Self::Poscar,
        Self::Xyz,
        Self::Pdb,
        Self::Mol,
        Self::Xsf,
        Self::Cube,
        Self::LammpsData,
        Self::EspressoInput,
        Self::CastepCell,
        Self::AimsGeometry,
        Self::GaussianInput,
        Self::OrcaInput,
    ];
    /// Formats a structure alone can be written in.
    pub const WRITABLE: [Self; 12] = [
        Self::Cif,
        Self::Poscar,
        Self::Xyz,
        Self::Pdb,
        Self::Mol,
        Self::Xsf,
        Self::LammpsData,
        Self::EspressoInput,
        Self::CastepCell,
        Self::AimsGeometry,
        Self::GaussianInput,
        Self::OrcaInput,
    ];

    /// Whether files of this format also say how to calculate: an input
    /// file, which is written with the rest of it kept (see
    /// [`write_string_like`]).
    pub fn is_input(self) -> bool {
        matches!(
            self,
            Self::EspressoInput
                | Self::CastepCell
                | Self::AimsGeometry
                | Self::GaussianInput
                | Self::OrcaInput
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Cif => "CIF",
            Self::Poscar => "VASP POSCAR",
            Self::Xyz => "XYZ / extended XYZ",
            Self::Pdb => "PDB",
            Self::Mol => "MDL Molfile / SDF",
            Self::Xsf => "XCrySDen XSF",
            Self::Cube => "Gaussian cube",
            Self::LammpsData => "LAMMPS data",
            Self::EspressoInput => "Quantum ESPRESSO input",
            Self::CastepCell => "CASTEP cell",
            Self::AimsGeometry => "FHI-aims geometry.in",
            Self::GaussianInput => "Gaussian input",
            Self::OrcaInput => "ORCA input",
        }
    }

    /// Extensions for file dialogs; the first is used when writing.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Cif => &["cif", "mcif"],
            Self::Poscar => &["vasp", "poscar"],
            Self::Xyz => &["xyz", "extxyz"],
            Self::Pdb => &["pdb", "ent"],
            Self::Mol => &["sdf", "mol", "sd"],
            Self::Xsf => &["xsf"],
            Self::Cube => &["cube", "cub"],
            Self::LammpsData => &["data", "lmp"],
            Self::EspressoInput => &["in", "pwi", "pwin", "qe"],
            Self::CastepCell => &["cell"],
            Self::AimsGeometry => &["geometry.in", "next_step"],
            Self::GaussianInput => &["gjf", "com"],
            Self::OrcaInput => &["inp"],
        }
    }

    /// From the file name, ignoring a compression extension. VASP files are
    /// usually named `POSCAR`, `CONTCAR`, `POSCAR_relaxed` and so on;
    /// `geometry.in` and names that end so are those of FHI-aims, other `.in`
    /// files those of Quantum ESPRESSO.
    pub fn from_path(path: &Path) -> Option<Self> {
        let path = match Compression::from_path(path) {
            Compression::None => path,
            _ => Path::new(path.file_stem()?),
        };
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let name = path.file_name()?.to_str()?;
        if extension.as_deref() == Some("in") && name.to_ascii_lowercase().ends_with("geometry.in")
        {
            return Some(Self::AimsGeometry);
        }
        if let Some(found) = extension
            .as_deref()
            .and_then(|e| Self::ALL.into_iter().find(|f| f.extensions().contains(&e)))
        {
            return Some(found);
        }
        let name = name.to_ascii_uppercase();
        if name.starts_with("DATA.") {
            return Some(Self::LammpsData);
        }
        VASP_NAMES.iter().any(|p| name.starts_with(p)).then_some(Self::Poscar)
    }

    /// The format of a file with this name and text. Several programs call
    /// their input `.in` or `.inp`, so there the text comes first.
    fn of(path: &Path, text: &str) -> Option<Self> {
        let named = Self::from_path(path);
        named.filter(|f| f.is_input()).and_then(|_| Self::sniff(text)).or(named)
    }

    /// Recognizes a format from the text itself.
    pub fn sniff(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text.lines().take(64).collect();
        let first =
            lines.iter().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with('#'))?;
        if first.to_ascii_lowercase().starts_with("data_") {
            return Some(Self::Cif);
        }
        let inputs = [
            (Self::EspressoInput, input::espresso::sniff as fn(&str) -> bool),
            (Self::CastepCell, input::castep::sniff),
            (Self::AimsGeometry, input::aims::sniff),
            (Self::GaussianInput, input::gaussian::sniff),
            (Self::OrcaInput, input::orca::sniff),
        ];
        let mut head = text.len().min(1 << 18);
        while !text.is_char_boundary(head) {
            head -= 1;
        }
        if let Some((found, _)) = inputs.into_iter().find(|(_, sniff)| sniff(&text[..head])) {
            return Some(found);
        }
        const XSF_KEYWORDS: [&str; 8] = [
            "CRYSTAL",
            "PRIMVEC",
            "PRIMCOORD",
            "ATOMS",
            "ANIMSTEPS",
            "SLAB",
            "POLYMER",
            "MOLECULE",
        ];
        let xsf = lines.iter().map(|l| l.trim()).filter(|l| !l.starts_with('#')).any(|l| {
            let word = l.split_whitespace().next().unwrap_or("");
            XSF_KEYWORDS.contains(&word) || word.starts_with("BEGIN_BLOCK_DATAGRID")
        });
        if xsf {
            return Some(Self::Xsf);
        }
        // Two comment lines, then the atom count and origin, then three axes:
        // each a whole number and three reals.
        let axis_line = |line: &str| {
            let t: Vec<&str> = line.split_whitespace().collect();
            t.len() >= 4
                && t[0].parse::<i64>().is_ok()
                && t[1..4].iter().all(|x| x.parse::<f64>().is_ok())
        };
        if lines.len() >= 6 && (2..6).all(|i| axis_line(lines[i])) {
            return Some(Self::Cube);
        }
        const PDB_RECORDS: [&str; 8] =
            ["HEADER", "CRYST1", "ATOM  ", "HETATM", "REMARK", "COMPND", "TITLE ", "MODEL "];
        if lines.iter().any(|l| PDB_RECORDS.iter().any(|r| l.starts_with(r))) {
            return Some(Self::Pdb);
        }
        if lines.len() >= 4 && (lines[3].contains("V2000") || lines[3].contains("V3000")) {
            return Some(Self::Mol);
        }
        // A title, then "8 atoms" among the header lines.
        let lammps_data = lines.iter().skip(1).take(16).any(|l| {
            let mut t = l.split('#').next().unwrap_or("").split_whitespace();
            t.next().is_some_and(|n| n.parse::<usize>().is_ok())
                && t.next() == Some("atoms")
                && t.next().is_none()
        });
        if lammps_data {
            return Some(Self::LammpsData);
        }
        if first.parse::<usize>().is_ok() && lines.len() >= 2 {
            return Some(Self::Xyz);
        }
        let numbers = |line: &str| {
            line.split_whitespace().map(str::parse::<f64>).take(3).collect::<Result<Vec<_>, _>>()
        };
        let looks_like_poscar = lines.len() >= 5
            && numbers(lines[1]).is_ok_and(|n| !n.is_empty())
            && lines[2..5].iter().all(|l| numbers(l).is_ok_and(|n| n.len() == 3));
        looks_like_poscar.then_some(Self::Poscar)
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{}", located(*.line, .message))]
    Parse { line: Option<usize>, message: String },
    #[error("the file format could not be recognized")]
    UnknownFormat,
    #[error("the file describes an inconsistent structure: {0}")]
    Structure(#[from] StructureError),
    /// LAMMPS atom types whose elements are not known; `guesses` holds
    /// what could be told for types 1, 2, … (from masses).
    #[error("the elements of LAMMPS atom types {} are not known", type_list(.types))]
    LammpsTypes { types: Vec<u32>, guesses: Vec<Option<Element>> },
}

fn type_list(types: &[u32]) -> String {
    types.iter().map(u32::to_string).collect::<Vec<_>>().join(", ")
}

impl ReadError {
    /// A parse error at a line (1-based).
    pub fn at(line: usize, message: impl Into<String>) -> Self {
        Self::Parse { line: Some(line), message: message.into() }
    }

    /// A parse error with no particular line.
    pub fn parse(message: impl Into<String>) -> Self {
        Self::Parse { line: None, message: message.into() }
    }
}

fn located(line: Option<usize>, message: &str) -> String {
    match line {
        Some(line) => format!("line {line}: {message}"),
        None => message.to_owned(),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0} needs a unit cell, and this structure has none")]
    NeedsLattice(&'static str),
    #[error("{format} cannot hold {what}")]
    Unsupported { format: Format, what: String },
    #[error("the format of {0:?} could not be told from its name")]
    UnknownFormat(String),
    #[error("there is nothing to write")]
    Empty,
}

/// What reading a file produced.
#[derive(Debug)]
pub struct ReadOutput {
    /// One per data block, frame or molecule.
    pub structures: Vec<Structure>,
    /// Things that were skipped, assumed or repaired along the way.
    pub warnings: Vec<String>,
    pub format: Format,
    pub compression: Compression,
    /// Volumetric data the file holds (CHGCAR, cube, XSF), on the first
    /// structure's grid.
    pub volume: Option<Volume>,
}

/// Reads a structure file, decompressing and detecting its format.
pub fn read_file(path: &Path) -> Result<ReadOutput, ReadError> {
    read_file_with(path, &ReadOptions::default())
}

/// [`read_file`] with what the file itself does not say.
pub fn read_file_with(path: &Path, options: &ReadOptions) -> Result<ReadOutput, ReadError> {
    let bytes = std::fs::read(path)?;
    read_bytes_with(bytes, Some(path), None, options)
}

/// Reads file contents. The format is `format` if given, else told from
/// `name` (which may carry a compression extension), else from the text.
pub fn read_bytes(
    bytes: Vec<u8>,
    name: Option<&Path>,
    format: Option<Format>,
) -> Result<ReadOutput, ReadError> {
    read_bytes_with(bytes, name, format, &ReadOptions::default())
}

/// [`read_bytes`] with what the file itself does not say.
pub fn read_bytes_with(
    bytes: Vec<u8>,
    name: Option<&Path>,
    format: Option<Format>,
    options: &ReadOptions,
) -> Result<ReadOutput, ReadError> {
    let (bytes, compression) = compress::decompress(bytes)?;
    let mut warnings = Vec::new();
    let text = decode_text(bytes, &mut warnings);
    let format = format
        .or_else(|| name.and_then(|n| Format::of(n, &text)))
        .or_else(|| Format::sniff(&text))
        .ok_or(ReadError::UnknownFormat)?;
    let kind =
        name.and_then(|n| n.file_name()).and_then(|n| n.to_str()).and_then(VaspKind::from_name);
    let mut output = read_text(&text, format, kind, options)?;
    warnings.append(&mut output.warnings);
    output.warnings = warnings;
    output.compression = compression;
    Ok(output)
}

/// Reads text in a known format.
pub fn read_str(text: &str, format: Format) -> Result<ReadOutput, ReadError> {
    read_str_as(text, format, None)
}

/// Reads text in a known format; `kind` says what the grids of a VASP
/// file hold (from its name). Without it, grids are taken as charge
/// densities, with a warning.
pub fn read_str_as(
    text: &str,
    format: Format,
    kind: Option<VaspKind>,
) -> Result<ReadOutput, ReadError> {
    read_text(text, format, kind, &ReadOptions::default())
}

fn read_text(
    text: &str,
    format: Format,
    kind: Option<VaspKind>,
    options: &ReadOptions,
) -> Result<ReadOutput, ReadError> {
    let mut warnings = Vec::new();
    let mut volume = None;
    let structures = match format {
        Format::Cif => cif::read(text, &mut warnings)?,
        Format::Poscar => {
            let (structure, grids) =
                poscar::read_with_grids(text, kind.unwrap_or_default(), &mut warnings)?;
            if grids.is_some() && kind.is_none() {
                warnings.push(
                    "the file name does not say what the grid holds; read it as a charge \
                     density (name it LOCPOT or ELFCAR otherwise)"
                        .into(),
                );
            }
            volume = grids;
            vec![structure]
        }
        Format::Xyz => xyz::read(text, &mut warnings)?,
        Format::Pdb => pdb::read(text, &mut warnings)?,
        Format::Mol => mol::read(text, &mut warnings)?,
        Format::Xsf => {
            let (structure, grids) = volume::read_xsf(text, &mut warnings)?;
            volume = grids;
            vec![structure]
        }
        Format::Cube => {
            let (structure, grid) = volume::read_cube(text, &mut warnings)?;
            volume = Some(grid);
            vec![structure]
        }
        Format::LammpsData => vec![lammps::read_data(text, options, &mut warnings)?],
        Format::EspressoInput => input::espresso::read(text, &mut warnings)?,
        Format::CastepCell => input::castep::read(text, &mut warnings)?,
        Format::AimsGeometry => input::aims::read(text, &mut warnings)?,
        Format::GaussianInput => input::gaussian::read(text, &mut warnings)?,
        Format::OrcaInput => input::orca::read(text, &mut warnings)?,
    };
    for structure in &structures {
        structure.validate()?;
    }
    Ok(ReadOutput { structures, warnings, format, compression: Compression::None, volume })
}

/// Writes structures as text.
pub fn write_string(structures: &[Structure], format: Format) -> Result<String, WriteError> {
    write_string_like(structures, format, None)
}

/// [`write_string`], where an input file of a DFT or quantum-chemistry
/// program ([`Format::is_input`]) keeps everything but the structure from
/// `original`, the text of another one.
pub fn write_string_like(
    structures: &[Structure],
    format: Format,
    original: Option<&str>,
) -> Result<String, WriteError> {
    if structures.is_empty() {
        return Err(WriteError::Empty);
    }
    match format {
        Format::Cif => cif::write(structures),
        Format::Poscar => poscar::write(structures),
        Format::Xyz => xyz::write(structures),
        Format::Pdb => pdb::write(structures),
        Format::Mol => mol::write(structures),
        Format::Xsf => match structures {
            [structure] => volume::write_xsf(structure, None),
            _ => Err(WriteError::Unsupported {
                format: Format::Xsf,
                what: "more than one structure".into(),
            }),
        },
        Format::Cube => Err(WriteError::Unsupported {
            format: Format::Cube,
            what: "a structure without volumetric data".into(),
        }),
        Format::LammpsData => match structures {
            [structure] => lammps::write_data(structure),
            _ => Err(WriteError::Unsupported {
                format: Format::LammpsData,
                what: "more than one structure".into(),
            }),
        },
        Format::EspressoInput => input::espresso::write(structures, original),
        Format::CastepCell => input::castep::write(structures, original),
        Format::AimsGeometry => input::aims::write(structures, original),
        Format::GaussianInput => input::gaussian::write(structures, original),
        Format::OrcaInput => input::orca::write(structures, original),
    }
}

/// Writes a file, compressing it if its name ends in `.gz`, `.xz`, `.bz2` or
/// `.zst`. The format is `format` if given, else told from the name. The
/// file is replaced only once the new contents are completely written.
pub fn write_file(
    path: &Path,
    structures: &[Structure],
    format: Option<Format>,
) -> Result<(), WriteError> {
    write_file_like(path, structures, format, None)
}

/// [`write_file`] with the contents of the file the structures came from and
/// its name: an input file written as one of the same program keeps
/// everything but the structure (see [`write_string_like`]).
pub fn write_file_like(
    path: &Path,
    structures: &[Structure],
    format: Option<Format>,
    original: Option<(Vec<u8>, &Path)>,
) -> Result<(), WriteError> {
    let format = format
        .or_else(|| Format::from_path(path))
        .ok_or_else(|| WriteError::UnknownFormat(path.display().to_string()))?;
    let original = original.filter(|_| format.is_input()).and_then(|(bytes, name)| {
        let (bytes, _) = compress::decompress(bytes).ok()?;
        let text = decode_text(bytes, &mut Vec::new());
        (Format::of(name, &text) == Some(format)).then_some(text)
    });
    let text = write_string_like(structures, format, original.as_deref())?;
    write_atomically(path, &text)
}

/// Formats volumetric data is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VolumeFormat {
    /// VASP CHGCAR layout: a POSCAR, then each field as a grid.
    Vasp,
    /// Gaussian cube, one field.
    Cube,
    /// XSF, every field as a data grid.
    Xsf,
}

impl VolumeFormat {
    pub const ALL: [Self; 3] = [Self::Vasp, Self::Cube, Self::Xsf];

    pub fn name(self) -> &'static str {
        match self {
            Self::Vasp => "VASP CHGCAR",
            Self::Cube => "Gaussian cube",
            Self::Xsf => "XCrySDen XSF",
        }
    }

    /// Extensions for file dialogs; VASP files go by name (CHGCAR) and
    /// get `vasp`.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Vasp => &["vasp"],
            Self::Cube => &["cube", "cub"],
            Self::Xsf => &["xsf"],
        }
    }

    /// From a file name, ignoring a compression extension.
    pub fn from_path(path: &Path) -> Option<Self> {
        match Format::from_path(path)? {
            Format::Poscar => Some(Self::Vasp),
            Format::Cube => Some(Self::Cube),
            Format::Xsf => Some(Self::Xsf),
            _ => None,
        }
    }
}

/// Writes a structure and its volumetric data as text; a cube file holds
/// field `field` only.
pub fn write_volume_string(
    structure: &Structure,
    volume: &Volume,
    field: usize,
    format: VolumeFormat,
) -> Result<String, WriteError> {
    match format {
        VolumeFormat::Vasp => volume::write_vasp(structure, volume),
        VolumeFormat::Cube => volume::write_cube(structure, volume, field),
        VolumeFormat::Xsf => volume::write_xsf(structure, Some(volume)),
    }
}

/// Writes a structure and its volumetric data to a file, compressed if its
/// name asks for it; the format is `format` if given, else told from the
/// name.
pub fn write_volume_file(
    path: &Path,
    structure: &Structure,
    volume: &Volume,
    field: usize,
    format: Option<VolumeFormat>,
) -> Result<(), WriteError> {
    let format = format
        .or_else(|| VolumeFormat::from_path(path))
        .ok_or_else(|| WriteError::UnknownFormat(path.display().to_string()))?;
    let text = write_volume_string(structure, volume, field, format)?;
    write_atomically(path, &text)
}

/// Compresses `text` as the name asks and replaces the file only once the
/// new contents are completely written.
fn write_atomically(path: &Path, text: &str) -> Result<(), WriteError> {
    let bytes = compress::compress(text.as_bytes(), Compression::from_path(path))?;
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{file_name}.mergen3d-partial"));
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })?;
    Ok(())
}

/// UTF-8 if valid (minus a byte-order mark), else Latin-1, which older CIF
/// and PDB files often are.
fn decode_text(bytes: Vec<u8>, warnings: &mut Vec<String>) -> String {
    match String::from_utf8(bytes) {
        Ok(mut text) => {
            if text.starts_with('\u{FEFF}') {
                text.drain(..3);
            }
            text
        }
        Err(e) => {
            warnings.push("the file is not valid UTF-8; read it as Latin-1".into());
            e.into_bytes().into_iter().map(char::from).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_from_names() {
        let f = |name: &str| Format::from_path(Path::new(name));
        assert_eq!(f("a.cif"), Some(Format::Cif));
        assert_eq!(f("dir/A.CIF.gz"), Some(Format::Cif));
        assert_eq!(f("POSCAR"), Some(Format::Poscar));
        assert_eq!(f("CONTCAR_relaxed.xz"), Some(Format::Poscar));
        assert_eq!(f("traj.extxyz"), Some(Format::Xyz));
        assert_eq!(f("1abc.ent"), Some(Format::Pdb));
        assert_eq!(f("set.sdf.zst"), Some(Format::Mol));
        assert_eq!(f("notes.txt"), None);
        assert_eq!(f("si.scf.in"), Some(Format::EspressoInput));
        assert_eq!(f("geometry.in"), Some(Format::AimsGeometry));
        assert_eq!(f("Si.geometry.in"), Some(Format::AimsGeometry));
        assert_eq!(f("geometry.in.next_step"), Some(Format::AimsGeometry));
        assert_eq!(f("water.gjf"), Some(Format::GaussianInput));
    }

    #[test]
    fn formats_from_content() {
        assert_eq!(Format::sniff("# comment\ndata_x\n"), Some(Format::Cif));
        assert_eq!(Format::sniff("CRYST1    3.905    3.905\nATOM      1"), Some(Format::Pdb));
        assert_eq!(Format::sniff("2\nwater\nO 0 0 0\nH 0 0 1\n"), Some(Format::Xyz));
        assert_eq!(
            Format::sniff("SrTiO3\n1.0\n3.9 0 0\n0 3.9 0\n0 0 3.9\nSr Ti O\n1 1 3\nDirect\n"),
            Some(Format::Poscar)
        );
        let mol = "benzene\n  MERGEN3D\n\n  6  6  0  0  0  0  0  0  0  0999 V2000\n";
        assert_eq!(Format::sniff(mol), Some(Format::Mol));
        assert_eq!(Format::sniff("hello there\n"), None);
    }

    #[test]
    fn compressed_cif_reads_and_writes() {
        let dir = std::env::temp_dir().join(format!("mergen3d-io-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("SrTiO3.cif.xz");
        let original = read_str(cif::tests::PEROVSKITE, Format::Cif).unwrap();
        write_file(&path, &original.structures, None).unwrap();
        let again = read_file(&path).unwrap();
        assert_eq!(again.format, Format::Cif);
        assert_eq!(again.compression, Compression::Xz);
        assert_eq!(again.structures[0].atoms.len(), 5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// SrTiO3 through every format: each output is recognized by content
    /// alone and reads back to the same atoms (to the format's precision).
    #[test]
    fn every_format_round_trips_and_is_recognized() {
        let original = read_str(cif::tests::PEROVSKITE, Format::Cif).unwrap().structures;
        let reference = &original[0];
        for format in Format::WRITABLE {
            let text = write_string(&original, format).unwrap();
            assert_eq!(Format::sniff(&text), Some(format), "{format}:\n{text}");
            let again = read_str(&text, format).unwrap().structures.remove(0);
            assert_eq!(again.atoms.len(), 5, "{format}");
            assert_eq!(again.formula(), reference.formula(), "{format}");
            let crystal = !matches!(format, Format::Mol | Format::OrcaInput);
            assert_eq!(again.lattice.is_some(), crystal, "{format}");
            let tolerance = if format == Format::Pdb { 1e-3 } else { 1e-4 };
            for (p, q) in reference.atoms.positions().iter().zip(again.atoms.positions()) {
                assert!(p.distance(*q) < tolerance, "{format}: {p} vs {q}");
            }
        }
    }

    #[test]
    fn latin1_text_is_accepted() {
        let mut bytes = b"data_x\n_journal_name_full 'Z. Kristallogr. M\xFCnchen'\n".to_vec();
        bytes.extend_from_slice(
            b"_cell_length_a 4\n_cell_length_b 4\n_cell_length_c 4\nloop_\n_atom_site_label\n",
        );
        bytes.extend_from_slice(
            b"_atom_site_fract_x\n_atom_site_fract_y\n_atom_site_fract_z\nNa1 0 0 0\n",
        );
        let output = read_bytes(bytes, None, None).unwrap();
        assert!(output.warnings[0].contains("Latin-1"));
        let journal =
            output.structures[0].info.iter().find(|(k, _)| k == "_journal_name_full").unwrap();
        assert!(journal.1.contains("München"));
    }
}
