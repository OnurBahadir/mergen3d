//! Reading and writing structure files.
//!
//! Formats are recognized by file name first and by content second; gzip,
//! xz, bzip2 and zstd compression is undone transparently on reading and
//! applied on writing when the file name asks for it (`.cif.gz`).

pub mod cif;
pub mod compress;
pub mod mol;
pub mod pdb;
pub mod poscar;
mod text;
pub mod xyz;
pub mod zip;

use std::fmt;
use std::path::Path;

pub use compress::Compression;
use mergen3d_core::{Structure, StructureError};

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
}

/// A structure file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Cif,
    Poscar,
    Xyz,
    Pdb,
    Mol,
}

impl Format {
    pub const ALL: [Self; 5] = [Self::Cif, Self::Poscar, Self::Xyz, Self::Pdb, Self::Mol];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cif => "CIF",
            Self::Poscar => "VASP POSCAR",
            Self::Xyz => "XYZ / extended XYZ",
            Self::Pdb => "PDB",
            Self::Mol => "MDL Molfile / SDF",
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
        }
    }

    /// From the file name, ignoring a compression extension. VASP files are
    /// usually named `POSCAR`, `CONTCAR`, `POSCAR_relaxed` and so on.
    pub fn from_path(path: &Path) -> Option<Self> {
        let path = match Compression::from_path(path) {
            Compression::None => path,
            _ => Path::new(path.file_stem()?),
        };
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        if let Some(found) = extension
            .as_deref()
            .and_then(|e| Self::ALL.into_iter().find(|f| f.extensions().contains(&e)))
        {
            return Some(found);
        }
        let name = path.file_name()?.to_str()?.to_ascii_uppercase();
        ["POSCAR", "CONTCAR", "CHGCAR", "LOCPOT", "ELFCAR"]
            .iter()
            .any(|p| name.starts_with(p))
            .then_some(Self::Poscar)
    }

    /// Recognizes a format from the text itself.
    pub fn sniff(text: &str) -> Option<Self> {
        let lines: Vec<&str> = text.lines().take(64).collect();
        let first =
            lines.iter().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with('#'))?;
        if first.to_ascii_lowercase().starts_with("data_") {
            return Some(Self::Cif);
        }
        const PDB_RECORDS: [&str; 8] =
            ["HEADER", "CRYST1", "ATOM  ", "HETATM", "REMARK", "COMPND", "TITLE ", "MODEL "];
        if lines.iter().any(|l| PDB_RECORDS.iter().any(|r| l.starts_with(r))) {
            return Some(Self::Pdb);
        }
        if lines.len() >= 4 && (lines[3].contains("V2000") || lines[3].contains("V3000")) {
            return Some(Self::Mol);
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
}

/// Reads a structure file, decompressing and detecting its format.
pub fn read_file(path: &Path) -> Result<ReadOutput, ReadError> {
    let bytes = std::fs::read(path)?;
    read_bytes(bytes, Some(path), None)
}

/// Reads file contents. The format is `format` if given, else told from
/// `name` (which may carry a compression extension), else from the text.
pub fn read_bytes(
    bytes: Vec<u8>,
    name: Option<&Path>,
    format: Option<Format>,
) -> Result<ReadOutput, ReadError> {
    let (bytes, compression) = compress::decompress(bytes)?;
    let mut warnings = Vec::new();
    let text = decode_text(bytes, &mut warnings);
    let format = format
        .or_else(|| name.and_then(Format::from_path))
        .or_else(|| Format::sniff(&text))
        .ok_or(ReadError::UnknownFormat)?;
    let mut output = read_str(&text, format)?;
    warnings.append(&mut output.warnings);
    output.warnings = warnings;
    output.compression = compression;
    Ok(output)
}

/// Reads text in a known format.
pub fn read_str(text: &str, format: Format) -> Result<ReadOutput, ReadError> {
    let mut warnings = Vec::new();
    let structures = match format {
        Format::Cif => cif::read(text, &mut warnings)?,
        Format::Poscar => poscar::read(text, &mut warnings)?,
        Format::Xyz => xyz::read(text, &mut warnings)?,
        Format::Pdb => pdb::read(text, &mut warnings)?,
        Format::Mol => mol::read(text, &mut warnings)?,
    };
    for structure in &structures {
        structure.validate()?;
    }
    Ok(ReadOutput { structures, warnings, format, compression: Compression::None })
}

/// Writes structures as text.
pub fn write_string(structures: &[Structure], format: Format) -> Result<String, WriteError> {
    if structures.is_empty() {
        return Err(WriteError::Empty);
    }
    match format {
        Format::Cif => cif::write(structures),
        Format::Poscar => poscar::write(structures),
        Format::Xyz => xyz::write(structures),
        Format::Pdb => pdb::write(structures),
        Format::Mol => mol::write(structures),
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
    let format = format
        .or_else(|| Format::from_path(path))
        .ok_or_else(|| WriteError::UnknownFormat(path.display().to_string()))?;
    let text = write_string(structures, format)?;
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
        for format in Format::ALL {
            let text = write_string(&original, format).unwrap();
            assert_eq!(Format::sniff(&text), Some(format), "{format}:\n{text}");
            let again = read_str(&text, format).unwrap().structures.remove(0);
            assert_eq!(again.atoms.len(), 5, "{format}");
            assert_eq!(again.formula(), reference.formula(), "{format}");
            assert_eq!(again.lattice.is_some(), format != Format::Mol, "{format}");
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
