//! Output files of DFT and quantum-chemistry programs: VASP (`vasprun.xml`,
//! `OUTCAR`), Quantum ESPRESSO (`pw.x`), CASTEP (`.castep`), FHI-aims,
//! Gaussian and ORCA.
//!
//! Every reader gives one [`Calculation`]: what was calculated as labelled
//! values, how the run ended, its steps (structure, energies, forces,
//! stress, moments) and its vibrational modes. Files are recognized by
//! their contents, since `.out` and `.log` say nothing about the program.
//! A file cut short (a run that stopped or still goes on) gives the steps
//! it has.
//!
//! Units are those of the rest of the program: Å, eV, eV/Å, GPa, µB, THz
//! and fs, whatever the file uses.

mod aims;
mod castep;
mod espresso;
mod gaussian;
mod orca;
mod outcar;
mod vasprun;
mod xml;

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_core::{Column, ColumnData, Element, Lattice, Site, Structure};

use crate::{Compression, ReadError, columns, compress};

/// One hartree in eV (CODATA 2018).
pub const HARTREE: f64 = 27.211_386_245_988;
/// One rydberg in eV.
pub const RYDBERG: f64 = HARTREE / 2.0;
/// One bohr in Å (CODATA 2018).
pub const BOHR: f64 = crate::phonopy::BOHR;
/// One eV/Å³ in GPa.
pub const EV_A3_TO_GPA: f64 = 160.217_663_4;
/// One cm⁻¹ in THz.
pub const CM_TO_THZ: f64 = 0.029_979_245_8;

/// Bytes looked at to tell the program.
const HEAD: usize = 1 << 16;

/// A program whose output is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Program {
    Vasp,
    Espresso,
    Castep,
    Aims,
    Gaussian,
    Orca,
}

impl Program {
    pub const ALL: [Self; 6] =
        [Self::Vasp, Self::Espresso, Self::Castep, Self::Aims, Self::Gaussian, Self::Orca];

    pub fn name(self) -> &'static str {
        match self {
            Self::Vasp => "VASP",
            Self::Espresso => "Quantum ESPRESSO",
            Self::Castep => "CASTEP",
            Self::Aims => "FHI-aims",
            Self::Gaussian => "Gaussian",
            Self::Orca => "ORCA",
        }
    }

    /// Whether its users count energies in hartree.
    pub fn in_hartree(self) -> bool {
        matches!(self, Self::Gaussian | Self::Orca)
    }
}

/// An output file that is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OutputKind {
    Vasprun,
    Outcar,
    Espresso,
    Castep,
    Aims,
    Gaussian,
    Orca,
}

impl OutputKind {
    /// Extensions output files usually have, for file dialogs.
    pub const EXTENSIONS: [&'static str; 5] = ["out", "log", "xml", "castep", "pwo"];

    /// The name of the file as its program's users know it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Vasprun => "VASP vasprun.xml",
            Self::Outcar => "VASP OUTCAR",
            Self::Espresso => "Quantum ESPRESSO output",
            Self::Castep => "CASTEP output",
            Self::Aims => "FHI-aims output",
            Self::Gaussian => "Gaussian output",
            Self::Orca => "ORCA output",
        }
    }

    /// Short name for tabs.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::Vasprun => "VASPRUN",
            Self::Outcar => "OUTCAR",
            Self::Espresso => "QE",
            Self::Castep => "CASTEP",
            Self::Aims => "AIMS",
            Self::Gaussian => "GAUSSIAN",
            Self::Orca => "ORCA",
        }
    }

    pub fn program(self) -> Program {
        match self {
            Self::Vasprun | Self::Outcar => Program::Vasp,
            Self::Espresso => Program::Espresso,
            Self::Castep => Program::Castep,
            Self::Aims => Program::Aims,
            Self::Gaussian => Program::Gaussian,
            Self::Orca => Program::Orca,
        }
    }

    /// From the start of a file's text.
    pub fn sniff(head: &str) -> Option<Self> {
        let first = head.lines().map(str::trim_start).find(|l| !l.is_empty())?;
        if first.starts_with("<?xml") || first.starts_with("<modeling") {
            return head.contains("<modeling>").then_some(Self::Vasprun);
        }
        if first.starts_with("vasp.") || head.contains("\n INCAR:") && head.contains("POTCAR:") {
            return Some(Self::Outcar);
        }
        let marks = [
            ("Program PWSCF", Self::Espresso),
            ("CASTEP version", Self::Castep),
            ("CCC   AA    SSS  TTTTT  EEEEE  PPPP", Self::Castep),
            ("Invoking FHI-aims", Self::Aims),
            ("Entering Gaussian System", Self::Gaussian),
            ("This is part of the Gaussian", Self::Gaussian),
            ("* O   R   C   A *", Self::Orca),
        ];
        marks
            .iter()
            .filter_map(|&(mark, kind)| head.find(mark).map(|at| (at, kind)))
            .min_by_key(|&(at, _)| at)
            .map(|(_, kind)| kind)
    }

    /// Whether `path` is an output file of one of the programs, by its
    /// contents; files whose names say they are something else are not
    /// looked into.
    pub fn of_file(path: &Path) -> Option<Self> {
        if !may_be_output(path) {
            return None;
        }
        let head = head_of(path)?;
        Self::sniff(&String::from_utf8_lossy(&head))
    }
}

/// Whether the name leaves it open that the file is an output: no
/// extension, or one that says nothing of another format.
fn may_be_output(path: &Path) -> bool {
    let plain = match Compression::from_path(path) {
        Compression::None => path,
        _ => match path.file_stem() {
            Some(stem) => Path::new(stem),
            None => return false,
        },
    };
    let name = plain.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_uppercase();
    if crate::VASP_NAMES.iter().any(|v| name.starts_with(v)) || name.starts_with("XDATCAR") {
        return false;
    }
    let extension = plain.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let other = crate::Format::ALL.iter().any(|f| f.extensions().contains(&extension.as_str()))
        || crate::TrajectoryFormat::ALL
            .iter()
            .any(|f| f.extensions().contains(&extension.as_str()))
        || ["yaml", "yml", "mergen", "json", "zip", "png", "jpg", "pdf", "svg", "csv"]
            .contains(&extension.as_str());
    !other
}

/// The first bytes of a file, decompressed.
fn head_of(path: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut magic = [0u8; 8];
    let read = file.read(&mut magic).ok()?;
    let mut head = Vec::with_capacity(HEAD);
    if Compression::sniff(&magic[..read]) == Compression::None {
        head.extend_from_slice(&magic[..read]);
        file.take((HEAD - read) as u64).read_to_end(&mut head).ok()?;
    } else {
        head = compress::decompress_head(&std::fs::read(path).ok()?, HEAD).ok()?;
    }
    Some(head)
}

/// What a run was for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Task {
    #[default]
    SinglePoint,
    Relaxation,
    Dynamics,
    Frequencies,
}

impl Task {
    pub fn name(self) -> &'static str {
        match self {
            Self::SinglePoint => "Single point",
            Self::Relaxation => "Relaxation",
            Self::Dynamics => "Molecular dynamics",
            Self::Frequencies => "Vibrational frequencies",
        }
    }
}

/// How a run ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Ending {
    /// The program wrote its last lines.
    Finished,
    /// The file ends before them: the run was stopped or still goes on.
    #[default]
    CutShort,
    /// The program stopped with an error.
    Failed(String),
}

/// A labelled value of a calculation: its functional, cutoff, k-points, …
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub name: &'static str,
    pub value: String,
}

/// One step of a run: a structure and what was calculated for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Step {
    /// Cartesian, in Å, in the order of the calculation's atoms.
    pub positions: Vec<DVec3>,
    pub lattice: Option<Lattice>,
    /// In eV: extrapolated to zero smearing where the program says it, as
    /// ASE takes it.
    pub energy: Option<f64>,
    /// The free energy of the smeared electrons in eV, when it is given
    /// apart from the energy; the forces belong to it.
    pub free_energy: Option<f64>,
    /// Cartesian, in eV/Å, one per atom.
    pub forces: Option<Vec<DVec3>>,
    /// In GPa: xx, yy, zz, yz, xz, xy; positive when the cell pulls
    /// inwards (tension), as in ASE. The pressure is minus their mean.
    pub stress: Option<[f64; 6]>,
    /// The pressure in GPa when the file gives it without a stress.
    pub pressure: Option<f64>,
    /// The cell's moment in µB, along z when the spins are collinear.
    pub magnetization: Option<DVec3>,
    /// The atoms' moments in µB, along z when the spins are collinear.
    pub moments: Option<Vec<DVec3>>,
    /// Electronic (SCF) iterations.
    pub scf: Option<u32>,
    /// Whether they converged.
    pub scf_converged: Option<bool>,
    /// In K.
    pub temperature: Option<f64>,
}

impl Step {
    /// In GPa; positive when the cell wants to grow.
    pub fn pressure(&self) -> Option<f64> {
        self.pressure.or_else(|| self.stress.map(|s| -(s[0] + s[1] + s[2]) / 3.0))
    }

    /// The moment as one number: along z, or its length when it points
    /// elsewhere.
    pub fn moment(&self) -> Option<f64> {
        self.magnetization.map(|m| {
            let aside = m.x.abs().max(m.y.abs());
            if aside > 1e-3 { m.length() } else { m.z }
        })
    }
}

/// The normal modes of a structure at Γ.
#[derive(Clone, Debug, PartialEq)]
pub struct Modes {
    /// The structure they belong to: Cartesian, in Å.
    pub positions: Vec<DVec3>,
    pub lattice: Option<Lattice>,
    /// In u, one per atom.
    pub masses: Vec<f64>,
    /// In THz, ascending; imaginary frequencies are negative.
    pub frequencies: Vec<f64>,
    /// Mass-weighted and normalized, one vector per atom for each
    /// frequency; empty when the file has the frequencies only.
    pub vectors: Vec<Vec<DVec3>>,
}

impl Modes {
    /// Puts the modes in ascending order.
    fn sorted(mut self) -> Self {
        let mut order: Vec<usize> = (0..self.frequencies.len()).collect();
        order.sort_by(|&a, &b| self.frequencies[a].total_cmp(&self.frequencies[b]));
        self.frequencies = order.iter().map(|&i| self.frequencies[i]).collect();
        if !self.vectors.is_empty() {
            let mut vectors: Vec<Option<Vec<DVec3>>> =
                std::mem::take(&mut self.vectors).into_iter().map(Some).collect();
            self.vectors = order.iter().filter_map(|&i| vectors[i].take()).collect();
        }
        self
    }
}

/// Cartesian displacements of one mode made a normalized mass-weighted
/// vector.
fn mass_weighted(displacements: &[DVec3], masses: &[f64]) -> Vec<DVec3> {
    let mut vector: Vec<DVec3> =
        displacements.iter().zip(masses).map(|(d, m)| *d * m.sqrt()).collect();
    let norm = vector.iter().map(|v| v.length_squared()).sum::<f64>().sqrt();
    if norm > 0.0 {
        vector.iter_mut().for_each(|v| *v /= norm);
    }
    vector
}

/// What an output file holds.
#[derive(Clone, Debug)]
pub struct Calculation {
    pub kind: OutputKind,
    pub path: PathBuf,
    pub compression: Compression,
    /// The program's version as it writes it.
    pub version: Option<String>,
    pub task: Task,
    /// What was calculated, in the order to show it in.
    pub settings: Vec<Setting>,
    pub ending: Ending,
    /// For a relaxation, whether it met its criterion; otherwise whether
    /// the last electronic cycle did. `None` when the file does not say.
    pub converged: Option<bool>,
    /// The atoms, as in the first step, with the columns that stay the same
    /// (selective dynamics).
    pub atoms: Structure,
    /// Whether the selective-dynamics flags run along the cell's vectors
    /// (VASP) rather than x, y and z.
    flags_along_cell: bool,
    /// At least one.
    pub steps: Vec<Step>,
    pub modes: Option<Modes>,
    /// Femtoseconds per step, for molecular dynamics.
    pub time_step_fs: Option<f64>,
    /// Things assumed, skipped or repaired while reading.
    pub warnings: Vec<String>,
}

impl Calculation {
    /// Reads an output file.
    pub fn open(path: &Path) -> Result<Self, ReadError> {
        let (bytes, compression) = compress::decompress(std::fs::read(path)?)?;
        let mut warnings = Vec::new();
        let text = crate::decode_text(bytes, &mut warnings);
        let mut made = Self::read_str(&text)?;
        made.path = path.to_owned();
        made.compression = compression;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        made.atoms.title = name.unwrap_or_default();
        // VASP writes its XML as Latin-1; nothing in it needs more.
        if made.kind != OutputKind::Vasprun {
            warnings.append(&mut made.warnings);
            made.warnings = warnings;
        }
        Ok(made)
    }

    /// Reads the text of an output file.
    pub fn read_str(text: &str) -> Result<Self, ReadError> {
        let mut head = text.len().min(HEAD);
        while !text.is_char_boundary(head) {
            head -= 1;
        }
        let kind = OutputKind::sniff(&text[..head]).ok_or(ReadError::UnknownFormat)?;
        let draft = match kind {
            OutputKind::Vasprun => vasprun::read(text),
            OutputKind::Outcar => outcar::read(text),
            OutputKind::Espresso => espresso::read(text),
            OutputKind::Castep => castep::read(text),
            OutputKind::Aims => aims::read(text),
            OutputKind::Gaussian => gaussian::read(text),
            OutputKind::Orca => orca::read(text),
        }?;
        draft.finish(kind)
    }

    /// The structure of step `i` (from 0) with its forces and moments.
    pub fn structure(&self, i: usize) -> Structure {
        let step = &self.steps[i];
        let mut structure = self.atoms.clone();
        structure.atoms.positions_mut().copy_from_slice(&step.positions);
        structure.lattice = step.lattice.or(structure.lattice);
        structure.columns.extend(step.columns());
        structure
    }

    /// The step a file opens at: the last, except for frequencies, whose
    /// later steps are the atoms moved aside.
    pub fn opening_step(&self) -> usize {
        if self.task == Task::Frequencies { 0 } else { self.steps.len() - 1 }
    }

    /// The largest force on any atom at step `i`, in eV/Å, and the atom:
    /// what a relaxation has to bring down, so what acts along fixed
    /// directions does not count.
    pub fn largest_force(&self, i: usize) -> Option<(f64, usize)> {
        let step = &self.steps[i];
        let flags = match self.atoms.column(columns::SELECTIVE_DYNAMICS).map(|c| &c.data) {
            Some(ColumnData::Logical { values, .. }) => Some(values),
            _ => None,
        };
        let along = self
            .flags_along_cell
            .then(|| step.lattice.or(self.atoms.lattice).map(|l| l.matrix()))
            .flatten();
        let free = |(i, &force): (usize, &DVec3)| {
            let Some(flags) = flags else { return force };
            let may = [0, 1, 2].map(|k| flags[3 * i + k]);
            if may == [true; 3] {
                return force;
            }
            let keep = DVec3::from(may.map(|m| if m { 1.0 } else { 0.0 }));
            match along {
                Some(m) => m * (m.inverse() * force * keep),
                None => force * keep,
            }
        };
        step.forces
            .as_ref()?
            .iter()
            .enumerate()
            .map(|(i, f)| (free((i, f)).length(), i))
            .max_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub fn program(&self) -> Program {
        self.kind.program()
    }

    /// The program and its version: `VASP 6.3.0`.
    pub fn program_text(&self) -> String {
        match &self.version {
            Some(version) => format!("{} {version}", self.program().name()),
            None => self.program().name().to_owned(),
        }
    }

    /// The value of a setting.
    pub fn setting(&self, name: &str) -> Option<&str> {
        self.settings.iter().find(|s| s.name == name).map(|s| s.value.as_str())
    }

    /// How the run ended, in words.
    pub fn outcome(&self) -> String {
        let converged = match (self.task, self.converged) {
            (_, None) => "",
            (Task::Relaxation, Some(true)) => "relaxed to its criterion",
            (Task::Relaxation, Some(false)) => "not relaxed to its criterion",
            (_, Some(true)) => "electronic cycle converged",
            (_, Some(false)) => "electronic cycle not converged",
        };
        let end = match &self.ending {
            Ending::Finished if converged.is_empty() => "finished",
            Ending::Finished => "",
            Ending::CutShort => "the file ends before the run does",
            Ending::Failed(why) => why,
        };
        match (converged.is_empty(), end.is_empty()) {
            (false, false) => format!("{converged}; {end}"),
            (false, true) => converged.to_owned(),
            _ => end.to_owned(),
        }
    }

    /// Whether nothing is known to have gone wrong.
    pub fn is_sound(&self) -> bool {
        self.ending == Ending::Finished && self.converged != Some(false)
    }
}

impl Step {
    /// Forces and moments as per-atom columns.
    pub(crate) fn columns(&self) -> Vec<Column> {
        let column = |name: &str, values: &[DVec3]| Column {
            name: name.into(),
            data: ColumnData::Real {
                width: 3,
                values: values.iter().flat_map(|v| v.to_array()).collect(),
            },
        };
        let forces = self.forces.iter().map(|f| column(columns::FORCES, f));
        let moments = self
            .moments
            .iter()
            .filter(|m| m.iter().any(|v| *v != DVec3::ZERO))
            .map(|m| column(columns::MAGNETIC_MOMENT, m));
        forces.chain(moments).collect()
    }
}

/// What a reader gathers: the parts of a [`Calculation`] as they turn up.
#[derive(Default)]
struct Draft {
    version: Option<String>,
    task: Task,
    settings: Vec<Setting>,
    ending: Ending,
    converged: Option<bool>,
    elements: Vec<Element>,
    /// The names of the atoms' species, when the file has its own (`Fe1`);
    /// else empty.
    labels: Vec<String>,
    /// Which directions each atom may move along, when the file says.
    free: Option<Vec<[bool; 3]>>,
    flags_along_cell: bool,
    steps: Vec<Step>,
    modes: Option<Modes>,
    time_step_fs: Option<f64>,
    warnings: Vec<String>,
}

impl Draft {
    /// Adds a setting, unless it says nothing.
    fn set(&mut self, name: &'static str, value: impl Into<String>) {
        let value = value.into();
        if !value.trim().is_empty() {
            self.settings.push(Setting { name, value });
        }
    }

    /// Checks that the steps belong together and makes the calculation.
    fn finish(mut self, kind: OutputKind) -> Result<Calculation, ReadError> {
        let atoms = self.elements.len();
        if atoms == 0 {
            return Err(ReadError::parse("the file names no atoms"));
        }
        let before = self.steps.len();
        self.steps.retain(|s| s.positions.len() == atoms);
        if self.steps.is_empty() {
            return Err(ReadError::parse(if before == 0 {
                "the file has no structure: the run stopped before it wrote one"
            } else {
                "the file's structures have other atoms than its atom list"
            }));
        }
        if self.steps.len() < before {
            let left = before - self.steps.len();
            self.warnings.push(format!("{left} incomplete steps were left out"));
        }
        for step in &mut self.steps {
            step.forces = step.forces.take().filter(|f| f.len() == atoms);
            step.moments = step.moments.take().filter(|m| m.len() == atoms);
        }
        self.modes = self.modes.take().filter(|m| {
            m.positions.len() == atoms
                && m.masses.len() == atoms
                && !m.frequencies.is_empty()
                && m.vectors.iter().all(|v| v.len() == atoms)
                && (m.vectors.is_empty() || m.vectors.len() == m.frequencies.len())
        });
        let first = &self.steps[0];
        let mut structure = match first.lattice {
            Some(lattice) => Structure::crystal("", lattice),
            None => Structure::molecule(""),
        };
        let mut sites: HashMap<&str, u32> = HashMap::new();
        for (i, (&element, &position)) in self.elements.iter().zip(&first.positions).enumerate() {
            let site = match self.labels.get(i).filter(|l| *l != element.symbol()) {
                Some(label) => *sites
                    .entry(label)
                    .or_insert_with(|| structure.add_site(Site::new(label.as_str(), element))),
                None => structure.element_site(element),
            };
            structure.push_atom(position, site);
        }
        let fixes =
            |free: &Vec<[bool; 3]>| free.len() == atoms && free.iter().any(|f| *f != [true; 3]);
        if let Some(free) = self.free.filter(fixes) {
            structure.columns.push(Column {
                name: columns::SELECTIVE_DYNAMICS.into(),
                data: ColumnData::Logical {
                    width: 3,
                    values: free.into_iter().flatten().collect(),
                },
            });
        }
        for (name, key) in
            [("Charge", crate::input::CHARGE), ("Multiplicity", crate::input::MULTIPLICITY)]
        {
            if let Some(setting) = self.settings.iter().find(|s| s.name == name) {
                structure.info.push((key.to_owned(), setting.value.clone()));
            }
        }
        structure.validate()?;
        Ok(Calculation {
            kind,
            path: PathBuf::new(),
            compression: Compression::None,
            version: self.version,
            task: self.task,
            settings: self.settings,
            ending: self.ending,
            converged: self.converged,
            atoms: structure,
            flags_along_cell: self.flags_along_cell,
            steps: self.steps,
            modes: self.modes.map(Modes::sorted),
            time_step_fs: self.time_step_fs,
            warnings: self.warnings,
        })
    }
}

/// The real numbers of a line, also where Fortran ran them together
/// (`15.4217-12.8227`): a sign after a digit starts a new number.
fn numbers(line: &str) -> Vec<f64> {
    let mut out = Vec::new();
    for word in line.split_whitespace() {
        if let Some(x) = crate::text::real(word) {
            out.push(x);
            continue;
        }
        let bytes = word.as_bytes();
        let mut start = 0;
        for i in 1..=bytes.len() {
            let splits = i == bytes.len()
                || matches!(bytes[i], b'-' | b'+')
                    && (bytes[i - 1].is_ascii_digit() || bytes[i - 1] == b'.');
            if splits {
                if let Some(x) = crate::text::real(&word[start..i]) {
                    out.push(x);
                }
                start = i;
            }
        }
    }
    out
}

/// The first three of `values` as a vector.
fn vec3(values: &[f64]) -> Option<DVec3> {
    (values.len() >= 3).then(|| DVec3::new(values[0], values[1], values[2]))
}

/// The first number after `mark` in `line`.
fn number_after(line: &str, mark: &str) -> Option<f64> {
    let rest = &line[line.find(mark)? + mark.len()..];
    let rest = rest.trim_start_matches([' ', '=', ':', '\t']);
    let end = rest
        .find(|c: char| {
            !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'E' | 'e' | 'D' | 'd'))
        })
        .unwrap_or(rest.len());
    crate::text::real(&rest[..end])
}

/// The text after `mark` in `line`, trimmed.
fn after<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    line.find(mark).map(|at| line[at + mark.len()..].trim())
}

/// A number without needless zeros.
fn plain(x: f64) -> String {
    let text = format!("{x:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

/// A small number as `1e-5` when its digits would run long.
fn small(x: f64) -> String {
    if x == 0.0 || (1e-3..1e5).contains(&x.abs()) { plain(x) } else { format!("{x:e}") }
}

/// A k-point mesh in words: `7 × 7 × 7, Γ-centered (20 points)`.
fn mesh_text(mesh: [u32; 3], note: &str, points: Option<usize>) -> String {
    let mut text = format!("{} × {} × {}", mesh[0], mesh[1], mesh[2]);
    if !note.is_empty() {
        text.push_str(", ");
        text.push_str(note);
    }
    if let Some(points) = points {
        text.push_str(&format!(" ({points} point{})", if points == 1 { "" } else { "s" }));
    }
    text
}
