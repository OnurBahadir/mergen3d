//! Trajectories: many frames of one set of atoms, read from disk frame by
//! frame (VASP XDATCAR, LAMMPS dumps, multi-frame XYZ, ASE trajectories,
//! NEB image folders).
//!
//! [`Trajectory::open`] reads the header and the first frame.
//! [`Trajectory::index`] then finds where every other frame lies, in one
//! pass over the file that a background thread runs while the first frame
//! is shown. [`Trajectory::frame`] reads one frame's bytes and decodes its
//! atom lines in parallel. Every frame holds the same atoms in the same
//! order; the cell may change from frame to frame.
//!
//! Files are read with positional reads rather than memory mapping, which
//! would need unsafe code; copying a frame's bytes costs little next to
//! parsing them. Compressed files are decompressed into memory.
//!
//! A trajectory can also be made from frames computed on request
//! ([`Trajectory::computed`]): a vibrational mode plays this way. So do the
//! steps of a DFT or quantum-chemistry program's output
//! ([`Trajectory::of_calculation`]).

use std::borrow::Cow;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use glam::DVec3;
use mergen3d_core::{Column, Element, Lattice, Structure};
use rayon::prelude::*;

use crate::calculation::{Calculation, OutputKind};
use crate::text::{real, symbol_or_number};
use crate::{Compression, ReadError, ReadOptions, ase, columns, lammps, xdatcar, xyz};

/// One frame: where the atoms are, and what changes with them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// Cartesian positions in Å, in the order of the first frame's atoms.
    pub positions: Vec<DVec3>,
    /// The cell, when the file gives one with every frame.
    pub lattice: Option<Lattice>,
    /// The step of the run (LAMMPS timestep, XDATCAR configuration number,
    /// NEB image number).
    pub step: Option<i64>,
    /// How many cells each atom has crossed, when the file says (LAMMPS
    /// image flags or unwrapped coordinates): `positions` plus these cells
    /// are the unwrapped positions.
    pub images: Option<Vec<[i32; 3]>>,
    /// The energy in eV, when the file gives one with every frame (ASE
    /// trajectories, extended XYZ `energy=`).
    pub energy: Option<f64>,
    /// Values of the atoms at this frame besides their places: the forces
    /// and moments of a calculation's step.
    pub columns: Vec<Column>,
}

/// Units velocities come in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VelocityUnit {
    /// LAMMPS `real`, GPUMD.
    AngstromPerFs,
    /// LAMMPS `metal`.
    AngstromPerPs,
    /// ASE: Å per Å·√(u/eV).
    Ase,
}

impl VelocityUnit {
    pub const ALL: [Self; 3] = [Self::AngstromPerFs, Self::AngstromPerPs, Self::Ase];

    pub fn name(self) -> &'static str {
        match self {
            Self::AngstromPerFs => "Å/fs",
            Self::AngstromPerPs => "Å/ps",
            Self::Ase => "ASE",
        }
    }

    /// One unit in Å/fs.
    pub fn angstrom_per_fs(self) -> f64 {
        match self {
            Self::AngstromPerFs => 1.0,
            Self::AngstromPerPs => 1e-3,
            Self::Ase => ase::ASE_FS,
        }
    }
}

/// How the atoms of a frame move, when the file says.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    /// In the file's unit, in the order of the first frame's atoms.
    pub velocities: Vec<DVec3>,
    /// The unit, when the file says it.
    pub unit: Option<VelocityUnit>,
    /// The masses in u, when the file gives its own; else the elements'.
    pub masses: Option<Vec<f64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrajectoryFormat {
    Xdatcar,
    LammpsDump,
    Xyz,
    /// ASE's binary trajectory (ULM, `.traj`).
    Ase,
    /// A folder of NEB images `00`, `01`, … each with a POSCAR or CONTCAR.
    Neb,
    /// One period of a vibrational mode, computed frame by frame.
    Mode,
    /// The steps of an output file of a DFT or quantum-chemistry program.
    Calculation,
}

impl TrajectoryFormat {
    /// The formats read from files and folders, but for the output files of
    /// programs, which only their contents tell ([`OutputKind::of_file`]).
    pub const ALL: [Self; 5] = [Self::Xdatcar, Self::LammpsDump, Self::Xyz, Self::Ase, Self::Neb];

    pub fn name(self) -> &'static str {
        match self {
            Self::Xdatcar => "VASP XDATCAR",
            Self::LammpsDump => "LAMMPS dump",
            Self::Xyz => "XYZ / extended XYZ",
            Self::Ase => "ASE trajectory",
            Self::Neb => "NEB images",
            Self::Mode => "vibrational mode",
            Self::Calculation => "calculation",
        }
    }

    /// Short name for tabs.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::Xdatcar => "XDATCAR",
            Self::LammpsDump => "DUMP",
            Self::Xyz => "XYZ",
            Self::Ase => "TRAJ",
            Self::Neb => "NEB",
            Self::Mode => "MODE",
            Self::Calculation => "STEPS",
        }
    }

    /// Extensions for file dialogs.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Xdatcar => &["xdatcar"],
            Self::LammpsDump => &["lammpstrj", "lammpsdump", "dump"],
            Self::Xyz => &["xyz", "extxyz"],
            Self::Ase => &["traj"],
            Self::Neb | Self::Mode | Self::Calculation => &[],
        }
    }

    /// From the name of a file (ignoring a compression extension), or a
    /// folder of NEB images.
    pub fn from_path(path: &Path) -> Option<Self> {
        if path.is_dir() {
            return neb_images(path).is_ok().then_some(Self::Neb);
        }
        let path = match Compression::from_path(path) {
            Compression::None => path,
            _ => Path::new(path.file_stem()?),
        };
        let name = path.file_name()?.to_str()?.to_ascii_lowercase();
        let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        // The extension first: `dump.xyz` is an XYZ file.
        let by_extension = extension.and_then(|extension| {
            [Self::Xdatcar, Self::LammpsDump, Self::Xyz, Self::Ase]
                .into_iter()
                .find(|f| f.extensions().contains(&extension.as_str()))
        });
        by_extension.or_else(|| {
            if name.starts_with("xdatcar") {
                Some(Self::Xdatcar)
            } else if name.starts_with("dump.") {
                Some(Self::LammpsDump)
            } else {
                None
            }
        })
    }

    /// From the start of a file's text.
    pub fn sniff(head: &str) -> Option<Self> {
        if ["- of Ulm", "AFFormat", "PickleTrajectory"].iter().any(|m| head.starts_with(m)) {
            return Some(Self::Ase);
        }
        let lines: Vec<&str> = head.lines().take(12).collect();
        let first = lines.iter().map(|l| l.trim()).find(|l| !l.is_empty())?;
        if first.starts_with("ITEM: TIMESTEP") || first.starts_with("ITEM: UNITS") {
            return Some(Self::LammpsDump);
        }
        // A POSCAR header then "Direct configuration=     1".
        let config = lines.iter().skip(5).take(4).any(|l| xdatcar::is_configuration(l));
        config.then_some(Self::Xdatcar)
    }
}

/// A trajectory open for reading.
#[derive(Debug)]
pub struct Trajectory {
    pub format: TrajectoryFormat,
    pub path: PathBuf,
    /// The first frame as a whole structure: elements, sites and the cell.
    /// It carries only columns that stay the same along the run.
    pub first: Structure,
    /// Things assumed or repaired while opening.
    pub warnings: Vec<String>,
    pub compression: Compression,
    /// Femtoseconds per step of [`Frame::step`], when the file says (ASE's
    /// molecular dynamics).
    pub time_step_fs: Option<f64>,
    /// The calculation whose steps these are.
    pub calculation: Option<Arc<Calculation>>,
    data: Data,
    layout: Layout,
    index: RwLock<Index>,
}

#[derive(Debug, Default)]
struct Index {
    /// Where each frame found so far lies in the file: start and end.
    spans: Vec<(u64, u64)>,
    complete: bool,
    /// Why indexing stopped before the end of the file.
    stopped: Option<String>,
}

/// Frames made on request rather than read: [`Trajectory::computed`].
pub trait FrameSource: Send + Sync + std::fmt::Debug {
    /// Frame `i`, below the count the trajectory was made with.
    fn frame(&self, i: usize) -> Frame;
}

#[derive(Debug)]
pub(crate) enum Data {
    File { path: PathBuf, file: File, len: u64 },
    Memory(Vec<u8>),
    Frames(Vec<Frame>),
    Computed(Arc<dyn FrameSource>),
}

#[derive(Debug)]
pub(crate) enum Layout {
    Xdatcar(xdatcar::Layout),
    Lammps(lammps::DumpLayout),
    Xyz(XyzLayout),
    Ase(ase::Layout),
    Neb,
    Computed,
}

#[derive(Debug)]
pub(crate) struct XyzLayout {
    atoms: usize,
    elements: Vec<Element>,
}

/// Per-atom columns that stay the same along a run; the others (forces,
/// velocities) belong to the frame they were read with and are dropped.
const STATIC_COLUMNS: [&str; 9] = [
    columns::SELECTIVE_DYNAMICS,
    columns::FORMAL_CHARGE,
    columns::ATOM_NAME,
    columns::RESIDUE_NAME,
    columns::RESIDUE_NUMBER,
    columns::CHAIN_ID,
    columns::INSERTION_CODE,
    columns::HETATM,
    lammps::TYPE_COLUMN,
];

impl Trajectory {
    /// Opens a trajectory file or a folder of NEB images: reads the first
    /// frame and leaves the others to [`Trajectory::index`].
    pub fn open(path: &Path, options: &ReadOptions) -> Result<Self, ReadError> {
        if path.is_dir() {
            return Self::open_neb(path);
        }
        if OutputKind::of_file(path).is_some() {
            return Ok(Self::of_calculation(Arc::new(Calculation::open(path)?)));
        }
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut magic = [0u8; 8];
        let read = file.read(&mut magic)?;
        let compression = Compression::sniff(&magic[..read]);
        let data = if compression == Compression::None {
            Data::File { path: path.to_owned(), file, len }
        } else {
            let (bytes, _) = crate::compress::decompress(std::fs::read(path)?)?;
            Data::Memory(bytes)
        };
        let head = data.read((0, data.len().min(4096)))?;
        let format = TrajectoryFormat::from_path(path)
            .filter(|f| *f != TrajectoryFormat::Neb)
            .or_else(|| TrajectoryFormat::sniff(&String::from_utf8_lossy(&head)))
            .ok_or(ReadError::UnknownFormat)?;
        let mut warnings = Vec::new();
        let mut time_step_fs = None;
        let (layout, mut first, span) = match format {
            TrajectoryFormat::Xdatcar => {
                let (layout, first, span) = xdatcar::open(&data, &mut warnings)?;
                (Layout::Xdatcar(layout), first, span)
            }
            TrajectoryFormat::LammpsDump => {
                let (layout, first, span) = lammps::open_dump(&data, path, options, &mut warnings)?;
                (Layout::Lammps(layout), first, span)
            }
            TrajectoryFormat::Xyz => {
                let (layout, first, span) = open_xyz(&data, &mut warnings)?;
                (Layout::Xyz(layout), first, span)
            }
            TrajectoryFormat::Ase => {
                let (layout, first, span, time_step) = ase::open(&data, &mut warnings)?;
                time_step_fs = time_step;
                (Layout::Ase(layout), first, span)
            }
            TrajectoryFormat::Neb => unreachable!("folders are handled above"),
            TrajectoryFormat::Mode | TrajectoryFormat::Calculation => {
                unreachable!("these are not read from trajectory files")
            }
        };
        first.validate()?;
        first.columns.retain(|c| STATIC_COLUMNS.contains(&c.name.as_str()));
        let index = Index { spans: vec![span], ..Index::default() };
        Ok(Self {
            format,
            path: path.to_owned(),
            first,
            warnings,
            compression,
            time_step_fs,
            calculation: None,
            data,
            layout,
            index: RwLock::new(index),
        })
    }

    /// The images of a NEB folder, all read now: they are few.
    fn open_neb(dir: &Path) -> Result<Self, ReadError> {
        let images = neb_images(dir).map_err(ReadError::parse)?;
        let mut warnings = Vec::new();
        let mut structures = Vec::with_capacity(images.len());
        let mut from_contcar = Vec::new();
        for (name, file) in &images {
            let output = crate::read_file(file)
                .map_err(|e| ReadError::parse(format!("image {name}: {e}")))?;
            if structures.is_empty() {
                warnings.extend(output.warnings);
            }
            let structure = output.structures.into_iter().next().ok_or_else(|| {
                ReadError::parse(format!("image {name}: the file holds no structure"))
            })?;
            if file.file_name().is_some_and(|f| f.eq_ignore_ascii_case("CONTCAR")) {
                from_contcar.push(name.clone());
            }
            structures.push(structure);
        }
        let mut first = structures[0].clone();
        for ((name, _), structure) in images.iter().zip(&structures).skip(1) {
            if structure.atoms.elements() != first.atoms.elements() {
                return Err(ReadError::parse(format!(
                    "image {name} has other atoms than image {} ({} against {})",
                    images[0].0,
                    structure.formula(),
                    first.formula()
                )));
            }
        }
        if !from_contcar.is_empty() {
            warnings.push(format!(
                "images {} were read from CONTCAR, the others from POSCAR",
                from_contcar.join(", ")
            ));
        }
        let frames: Vec<Frame> = images
            .iter()
            .zip(&structures)
            .map(|((name, _), s)| Frame {
                positions: s.atoms.positions().to_vec(),
                lattice: s.lattice,
                step: name.parse().ok(),
                ..Frame::default()
            })
            .collect();
        first.validate()?;
        first.columns.retain(|c| STATIC_COLUMNS.contains(&c.name.as_str()));
        let spans = (0..frames.len() as u64).map(|i| (i, i + 1)).collect();
        Ok(Self {
            format: TrajectoryFormat::Neb,
            path: dir.to_owned(),
            first,
            warnings,
            compression: Compression::None,
            time_step_fs: None,
            calculation: None,
            data: Data::Frames(frames),
            layout: Layout::Neb,
            index: RwLock::new(Index { spans, complete: true, stopped: None }),
        })
    }

    /// A trajectory of `frames` frames that `source` computes, of the
    /// atoms of `first`; `path` is the file they come from.
    pub fn computed(
        format: TrajectoryFormat,
        path: PathBuf,
        first: Structure,
        frames: usize,
        source: Arc<dyn FrameSource>,
        warnings: Vec<String>,
    ) -> Self {
        let spans = (0..frames as u64).map(|i| (i, i + 1)).collect();
        Self {
            format,
            path,
            first,
            warnings,
            compression: Compression::None,
            time_step_fs: None,
            calculation: None,
            data: Data::Computed(source),
            layout: Layout::Computed,
            index: RwLock::new(Index { spans, complete: true, stopped: None }),
        }
    }

    /// The steps of a calculation, with the forces and moments of each.
    pub fn of_calculation(calculation: Arc<Calculation>) -> Self {
        let made = Self::computed(
            TrajectoryFormat::Calculation,
            calculation.path.clone(),
            calculation.atoms.clone(),
            calculation.steps.len(),
            calculation.clone(),
            calculation.warnings.clone(),
        );
        Self {
            compression: calculation.compression,
            time_step_fs: calculation.time_step_fs,
            calculation: Some(calculation),
            ..made
        }
    }

    pub fn atom_count(&self) -> usize {
        self.first.atoms.len()
    }

    /// Frames found so far; all of them once [`Trajectory::is_indexed`].
    pub fn frame_count(&self) -> usize {
        self.read_index().spans.len()
    }

    pub fn is_indexed(&self) -> bool {
        self.read_index().complete
    }

    /// Why indexing stopped before the end of the file, if it did: a frame
    /// that could not be read ends the trajectory before it.
    pub fn stopped(&self) -> Option<String> {
        self.read_index().stopped.clone()
    }

    /// Whether anything but blank space follows the first frame: a file
    /// with one frame is better opened as a structure, with all its
    /// columns.
    pub fn has_more_frames(&self) -> Result<bool, ReadError> {
        match &self.data {
            Data::Frames(frames) => return Ok(frames.len() > 1),
            Data::Computed(_) => return Ok(self.frame_count() > 1),
            _ => {}
        }
        if let Layout::Ase(layout) = &self.layout {
            return Ok(layout.frame_count() > 1);
        }
        let end = self.read_index().spans.first().map_or(0, |s| s.1);
        let len = self.data.len();
        if end >= len {
            return Ok(false);
        }
        let tail = self.data.read((end, len.min(end + 4096)))?;
        Ok(!tail.iter().all(u8::is_ascii_whitespace) || len > end + 4096)
    }

    /// Bytes of the file (after decompression).
    pub fn byte_len(&self) -> u64 {
        self.data.len()
    }

    /// Where indexing has got to, in bytes.
    pub fn indexed_bytes(&self) -> u64 {
        self.read_index().spans.last().map_or(0, |s| s.1)
    }

    fn read_index(&self) -> std::sync::RwLockReadGuard<'_, Index> {
        self.index.read().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Finds the frames after those known, to the end of the file or until
    /// `cancel` is set. A frame that cannot be read ends the trajectory
    /// before it ([`Trajectory::stopped`] says why); only reading the file
    /// itself fails.
    pub fn index(&self, cancel: &AtomicBool) -> Result<(), ReadError> {
        let from = {
            let index = self.read_index();
            if index.complete {
                return Ok(());
            }
            index.spans.last().map_or(0, |s| s.1)
        };
        let mut lines = self.data.reader(from)?;
        let mut batch = Vec::new();
        let mut flushed = Instant::now();
        let flush = |batch: &mut Vec<(u64, u64)>, done: Option<Option<String>>| {
            let mut index = self.index.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            index.spans.append(batch);
            if let Some(stopped) = done {
                index.complete = true;
                index.stopped = stopped;
            }
        };
        loop {
            if cancel.load(Ordering::Relaxed) {
                flush(&mut batch, None);
                return Ok(());
            }
            let found = match &self.layout {
                Layout::Xdatcar(layout) => layout.scan(&mut lines),
                Layout::Lammps(layout) => layout.scan(&mut lines),
                Layout::Xyz(layout) => scan_xyz(&mut lines, Some(layout.atoms)),
                Layout::Ase(layout) => layout.scan(&self.data, self.frame_count() + batch.len()),
                Layout::Neb | Layout::Computed => Ok(None),
            };
            match found {
                Ok(Some(span)) => batch.push(span),
                Ok(None) => {
                    flush(&mut batch, Some(None));
                    return Ok(());
                }
                Err(Scan::Io(error)) => {
                    flush(&mut batch, None);
                    return Err(error.into());
                }
                Err(Scan::Bad(message)) => {
                    let frame = self.frame_count() + batch.len() + 1;
                    let note = format!("frame {frame}: {message}; the trajectory ends before it");
                    flush(&mut batch, Some(Some(note)));
                    return Ok(());
                }
            }
            if batch.len() >= 1024 || flushed.elapsed() > Duration::from_millis(50) {
                flush(&mut batch, None);
                flushed = Instant::now();
            }
        }
    }

    /// Frame `i` (from 0) and the velocities the file gives with it.
    pub fn frame_and_motion(&self, i: usize) -> Result<(Frame, Option<Motion>), ReadError> {
        let frame = self.frame(i)?;
        let span = match &self.data {
            Data::Frames(_) | Data::Computed(_) => return Ok((frame, None)),
            _ => self.read_index().spans.get(i).copied().ok_or_else(|| no_frame(i))?,
        };
        let motion = match &self.layout {
            Layout::Xdatcar(_) | Layout::Neb | Layout::Computed => Ok(None),
            Layout::Lammps(layout) => layout.motion(&self.data.read(span)?),
            Layout::Xyz(layout) => xyz_motion(layout, &self.data.read(span)?),
            Layout::Ase(layout) => layout.motion(&self.data.read(span)?, &self.data),
        };
        let motion = motion.map_err(|m| ReadError::parse(format!("frame {}: {m}", i + 1)))?;
        Ok((frame, motion))
    }

    /// Reads and decodes frame `i` (from 0).
    pub fn frame(&self, i: usize) -> Result<Frame, ReadError> {
        match &self.data {
            Data::Frames(frames) => return frames.get(i).cloned().ok_or_else(|| no_frame(i)),
            Data::Computed(source) if i < self.frame_count() => return Ok(source.frame(i)),
            Data::Computed(_) => return Err(no_frame(i)),
            _ => {}
        }
        let span = self.read_index().spans.get(i).copied().ok_or_else(|| no_frame(i))?;
        let bytes = self.data.read(span)?;
        let decoded = match &self.layout {
            Layout::Xdatcar(layout) => layout.decode(&bytes),
            Layout::Lammps(layout) => layout.decode(&bytes),
            Layout::Xyz(layout) => decode_xyz(layout, &bytes),
            Layout::Ase(layout) => layout.decode(&bytes, &self.data, i),
            Layout::Neb | Layout::Computed => unreachable!("these frames are not read"),
        };
        let frame = decoded.map_err(|m| ReadError::parse(format!("frame {}: {m}", i + 1)))?;
        debug_assert_eq!(frame.positions.len(), self.atom_count());
        Ok(frame)
    }

    /// The first frame's structure with the atoms, cell and values of
    /// `frame`.
    pub fn structure(&self, frame: &Frame) -> Structure {
        let mut structure = self.first.clone();
        structure.atoms.positions_mut().copy_from_slice(&frame.positions);
        if let Some(lattice) = frame.lattice {
            structure.lattice = Some(lattice);
        }
        structure.columns.extend(frame.columns.iter().cloned());
        structure
    }
}

impl FrameSource for Calculation {
    fn frame(&self, i: usize) -> Frame {
        let step = &self.steps[i];
        Frame {
            positions: step.positions.clone(),
            lattice: step.lattice,
            energy: step.energy,
            columns: step.columns(),
            ..Frame::default()
        }
    }
}

fn no_frame(i: usize) -> ReadError {
    ReadError::parse(format!("frame {} has not been found in the file yet", i + 1))
}

impl Data {
    pub(crate) fn len(&self) -> u64 {
        match self {
            Self::File { len, .. } => *len,
            Self::Memory(bytes) => bytes.len() as u64,
            Self::Frames(frames) => frames.len() as u64,
            Self::Computed(_) => 0,
        }
    }

    /// The bytes from `start` to `end`.
    pub(crate) fn read(&self, (start, end): (u64, u64)) -> io::Result<Cow<'_, [u8]>> {
        match self {
            Self::File { file, .. } => {
                let mut buffer = vec![0; usize::try_from(end - start).map_err(io::Error::other)?];
                // Large frames are read in pieces side by side.
                const PIECE: usize = 1 << 22;
                buffer
                    .par_chunks_mut(PIECE)
                    .enumerate()
                    .try_for_each(|(k, piece)| read_at(file, piece, start + (k * PIECE) as u64))?;
                Ok(Cow::Owned(buffer))
            }
            Self::Memory(bytes) => {
                let range = usize::try_from(start).map_err(io::Error::other)?
                    ..usize::try_from(end).map_err(io::Error::other)?;
                bytes.get(range).map(Cow::Borrowed).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::UnexpectedEof, "past the end of the data")
                })
            }
            Self::Frames(_) | Self::Computed(_) => Ok(Cow::Borrowed(&[])),
        }
    }

    /// Lines from `from` on. A file gets a handle of its own, so the
    /// positional reads of decoding do not move its cursor.
    pub(crate) fn reader(&self, from: u64) -> io::Result<LineReader<Box<dyn Read + '_>>> {
        let inner: Box<dyn Read + '_> = match self {
            Self::File { path, .. } => {
                let mut file = File::open(path)?;
                file.seek(SeekFrom::Start(from))?;
                Box::new(file)
            }
            Self::Memory(bytes) => {
                let from = usize::try_from(from).map_err(io::Error::other)?.min(bytes.len());
                Box::new(&bytes[from..])
            }
            Self::Frames(_) | Self::Computed(_) => Box::new(io::empty()),
        };
        Ok(LineReader::new(inner, from))
    }
}

#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(buffer, offset)
}

#[cfg(windows)]
fn read_at(file: &File, mut buffer: &mut [u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buffer.is_empty() {
        match file.seek_read(buffer, offset) {
            Ok(0) => {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the file got shorter"));
            }
            Ok(n) => {
                buffer = &mut buffer[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Why the search for the next frame stopped.
#[derive(Debug)]
pub(crate) enum Scan {
    /// The file could not be read.
    Io(io::Error),
    /// The frame is not what the format says it should be.
    Bad(String),
}

impl From<io::Error> for Scan {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<String> for Scan {
    fn from(message: String) -> Self {
        Self::Bad(message)
    }
}

/// Lines of a large file read in big blocks, knowing the byte offset of
/// each; skipping lines only counts line ends.
pub(crate) struct LineReader<R> {
    inner: R,
    buffer: Vec<u8>,
    /// Next unread byte and end of the data in `buffer`.
    at: usize,
    end: usize,
    /// File offset of `buffer[0]`.
    offset: u64,
    eof: bool,
}

impl<R: Read> LineReader<R> {
    const BLOCK: usize = 1 << 22;
    /// Bytes looked at together when skipping lines: small, so that short
    /// frames do not count the line ends of all that follows them.
    const PIECE: usize = 1 << 11;

    pub(crate) fn new(inner: R, offset: u64) -> Self {
        Self { inner, buffer: vec![0; Self::BLOCK], at: 0, end: 0, offset, eof: false }
    }

    /// Offset of the next unread byte.
    pub(crate) fn position(&self) -> u64 {
        self.offset + self.at as u64
    }

    /// Keeps the unread bytes and reads more after them.
    fn fill(&mut self) -> io::Result<()> {
        if self.at > 0 {
            self.buffer.copy_within(self.at..self.end, 0);
            self.offset += self.at as u64;
            self.end -= self.at;
            self.at = 0;
        }
        if self.end == self.buffer.len() {
            self.buffer.resize(self.buffer.len() * 2, 0);
        }
        loop {
            match self.inner.read(&mut self.buffer[self.end..]) {
                Ok(0) => {
                    self.eof = true;
                    return Ok(());
                }
                Ok(n) => {
                    self.end += n;
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Where the next line lies in `buffer`, without its line end; `None`
    /// at the end.
    fn next_range(&mut self) -> io::Result<Option<(usize, usize)>> {
        let (start, mut stop) = loop {
            if let Some(i) = self.buffer[self.at..self.end].iter().position(|&b| b == b'\n') {
                let start = self.at;
                self.at += i + 1;
                break (start, start + i);
            }
            if self.eof {
                if self.at == self.end {
                    return Ok(None);
                }
                let start = self.at;
                self.at = self.end;
                break (start, self.end);
            }
            self.fill()?;
        };
        if stop > start && self.buffer[stop - 1] == b'\r' {
            stop -= 1;
        }
        Ok(Some((start, stop)))
    }

    /// The next line without its line end; `None` at the end.
    pub(crate) fn next_line(&mut self) -> io::Result<Option<&[u8]>> {
        Ok(self.next_range()?.map(|(start, stop)| &self.buffer[start..stop]))
    }

    /// The next line as text.
    pub(crate) fn next_text(&mut self) -> Result<Option<&str>, Scan> {
        match self.next_line()? {
            Some(line) => std::str::from_utf8(line)
                .map(Some)
                .map_err(|_| Scan::Bad("a line is not text".into())),
            None => Ok(None),
        }
    }

    /// The next line that is not blank, and its offset.
    pub(crate) fn next_filled(&mut self) -> Result<Option<(u64, &str)>, Scan> {
        loop {
            let at = self.position();
            let Some((start, stop)) = self.next_range()? else { return Ok(None) };
            if self.buffer[start..stop].iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            let line = std::str::from_utf8(&self.buffer[start..stop])
                .map_err(|_| Scan::Bad("a line is not text".into()))?;
            return Ok(Some((at, line)));
        }
    }

    /// Skips `n` lines; returns how many there were.
    pub(crate) fn skip_lines(&mut self, n: usize) -> io::Result<usize> {
        let mut left = n;
        // Bytes were passed since the last line end: a line without one.
        let mut open_line = false;
        while left > 0 {
            let piece = self.end.min(self.at + Self::PIECE);
            let chunk = &self.buffer[self.at..piece];
            let count = chunk.iter().filter(|&&b| b == b'\n').count();
            if count >= left {
                let mut seen = 0;
                for (i, &b) in chunk.iter().enumerate() {
                    if b == b'\n' {
                        seen += 1;
                        if seen == left {
                            self.at += i + 1;
                            return Ok(n);
                        }
                    }
                }
            }
            left -= count;
            if let Some(&last) = chunk.last() {
                open_line = last != b'\n';
            }
            self.at = piece;
            if piece < self.end {
                continue;
            }
            if self.eof {
                // A last line without a line end still counts.
                return Ok(n - left + usize::from(open_line));
            }
            self.fill()?;
        }
        Ok(n)
    }
}

impl<R> std::fmt::Debug for LineReader<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LineReader").field("position", &(self.offset + self.at as u64)).finish()
    }
}

/// Parses the lines of `bytes` that are not blank, in parallel when there
/// are many; each piece gets its own `state` and is checked to be text on
/// its own (pieces end at line ends, which never split a character). An
/// error names the row (from 1).
pub(crate) fn parse_rows<S, T: Send + Sync + Copy>(
    bytes: &[u8],
    state: impl Fn() -> S + Sync,
    parse: impl Fn(&mut S, &str) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    const PIECE: usize = 1 << 16;
    let pieces = if bytes.len() < 2 * PIECE {
        1
    } else {
        (rayon::current_num_threads() * 4).min(bytes.len() / PIECE).max(1)
    };
    let mut bounds = vec![0];
    for k in 1..pieces {
        let from = (bytes.len() * k / pieces).max(*bounds.last().unwrap_or(&0));
        let at =
            bytes[from..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| from + i + 1);
        if at > *bounds.last().unwrap_or(&0) && at < bytes.len() {
            bounds.push(at);
        }
    }
    bounds.push(bytes.len());
    let parts: Vec<Result<Vec<T>, (usize, String)>> = bounds
        .par_windows(2)
        .map(|w| {
            let piece = std::str::from_utf8(&bytes[w[0]..w[1]])
                .map_err(|_| (0, "a line is not text".to_owned()))?;
            let mut state = state();
            let mut out = Vec::with_capacity(piece.len() / 32 + 1);
            for line in piece.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                match parse(&mut state, line) {
                    Ok(value) => out.push(value),
                    Err(message) => return Err((out.len(), message)),
                }
            }
            Ok(out)
        })
        .collect();
    let mut done = Vec::with_capacity(parts.len());
    let mut offsets = Vec::with_capacity(parts.len() + 1);
    offsets.push(0);
    for part in parts {
        match part {
            Ok(values) => {
                offsets.push(offsets.last().copied().unwrap_or(0) + values.len());
                done.push(values);
            }
            Err((i, message)) => {
                let row = offsets.last().copied().unwrap_or(0) + i + 1;
                return Err(format!("row {row}: {message}"));
            }
        }
    }
    // Gathered in parallel straight into place.
    let total = offsets.last().copied().unwrap_or(0);
    Ok((0..total)
        .into_par_iter()
        .with_min_len(1 << 12)
        .map(|i| {
            let piece = offsets.partition_point(|&o| o <= i) - 1;
            done[piece][i - offsets[piece]]
        })
        .collect())
}

/// The first `n` lines of `bytes` as text, and the bytes after them.
pub(crate) fn split_head(bytes: &[u8], n: usize) -> Result<(&str, &[u8]), String> {
    let mut end = 0;
    for _ in 0..n {
        end = match bytes[end..].iter().position(|&b| b == b'\n') {
            Some(i) => end + i + 1,
            None => bytes.len(),
        };
    }
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| "a line is not text".to_owned())?;
    Ok((head, &bytes[end..]))
}

/// The lines of `bytes` up to the first that `last` accepts, as text, and
/// the bytes after it.
pub(crate) fn split_through(
    bytes: &[u8],
    last: impl Fn(&str) -> bool,
) -> Result<(&str, &[u8]), String> {
    let mut end = 0;
    while end < bytes.len() {
        let stop =
            bytes[end..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| end + i + 1);
        let line =
            std::str::from_utf8(&bytes[end..stop]).map_err(|_| "a line is not text".to_owned())?;
        end = stop;
        if last(line) {
            break;
        }
    }
    let head = std::str::from_utf8(&bytes[..end]).map_err(|_| "a line is not text".to_owned())?;
    Ok((head, &bytes[end..]))
}

/// Three reals at the start of `tokens`.
pub(crate) fn three_reals<'a>(tokens: &mut impl Iterator<Item = &'a str>) -> Option<DVec3> {
    Some(DVec3::new(
        fast_real(tokens.next()?)?,
        fast_real(tokens.next()?)?,
        fast_real(tokens.next()?)?,
    ))
}

/// Powers of ten a double holds exactly.
const POWERS_OF_TEN: [f64; 16] =
    [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15];

/// A real number, quickly for the plain decimals trajectories are full of
/// (`-0.12345678`): with at most 15 digits and no exponent, the digits and
/// the power of ten are exact doubles, so one division rounds correctly and
/// gives what `str::parse` gives (Clinger's fast path). Anything else goes
/// to [`real`].
pub(crate) fn fast_real(token: &str) -> Option<f64> {
    let bytes = token.as_bytes();
    let (negative, digits) = match bytes.first() {
        Some(b'-') => (true, &bytes[1..]),
        Some(b'+') => (false, &bytes[1..]),
        _ => (false, bytes),
    };
    let mut mantissa: u64 = 0;
    let (mut count, mut decimals) = (0usize, 0usize);
    let mut dot = false;
    for &c in digits {
        match c {
            b'0'..=b'9' => {
                if count == 15 {
                    return real(token);
                }
                mantissa = mantissa * 10 + u64::from(c - b'0');
                count += 1;
                decimals += usize::from(dot);
            }
            b'.' if !dot => dot = true,
            _ => return real(token),
        }
    }
    if count == 0 {
        return real(token);
    }
    let value = mantissa as f64 / POWERS_OF_TEN[decimals];
    Some(if negative { -value } else { value })
}

/// The numbered image folders of a NEB run (`00`, `01`, …) and the file
/// read from each: CONTCAR when it is there and not empty, else POSCAR.
pub fn neb_images(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut images = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) || !entry.path().is_dir() {
            continue;
        }
        let folder = entry.path();
        let contcar = folder.join("CONTCAR");
        let poscar = folder.join("POSCAR");
        let file = if std::fs::metadata(&contcar).is_ok_and(|m| m.len() > 0) {
            contcar
        } else if poscar.is_file() {
            poscar
        } else {
            continue;
        };
        images.push((name, file));
    }
    images.sort_by_key(|(name, _)| name.parse::<u64>().unwrap_or(u64::MAX));
    if images.len() < 2 {
        return Err(format!(
            "{} has no NEB images: numbered folders (00, 01, …) with a POSCAR or CONTCAR",
            dir.display()
        ));
    }
    Ok(images)
}

/// Reads the first frame of a multi-frame XYZ file.
fn open_xyz(
    data: &Data,
    warnings: &mut Vec<String>,
) -> Result<(XyzLayout, Structure, (u64, u64)), ReadError> {
    let mut lines = data.reader(0)?;
    let span = match scan_xyz(&mut lines, None) {
        Ok(Some(span)) => span,
        Ok(None) => return Err(ReadError::parse("the file holds no frames")),
        Err(Scan::Io(error)) => return Err(error.into()),
        Err(Scan::Bad(message)) => return Err(ReadError::parse(message)),
    };
    let bytes = data.read(span)?;
    let first = xyz::read(&String::from_utf8_lossy(&bytes), warnings)?
        .into_iter()
        .next()
        .ok_or_else(|| ReadError::parse("the file holds no frames"))?;
    let layout = XyzLayout { atoms: first.atoms.len(), elements: first.atoms.elements().to_vec() };
    Ok((layout, first, span))
}

/// Finds the next XYZ frame: the atom count, the comment line and the
/// atom lines. `atoms` is the count every frame must have.
fn scan_xyz<R: Read>(
    lines: &mut LineReader<R>,
    atoms: Option<usize>,
) -> Result<Option<(u64, u64)>, Scan> {
    let Some((start, count_line)) = lines.next_filled()? else { return Ok(None) };
    let count: usize =
        count_line.split_whitespace().next().and_then(|t| t.parse().ok()).ok_or_else(|| {
            format!("expected the number of atoms, found {:?}", short(count_line))
        })?;
    if let Some(atoms) = atoms
        && count != atoms
    {
        return Err(Scan::Bad(format!("it has {count} atoms, not {atoms}")));
    }
    if lines.next_line()?.is_none() {
        return Err(Scan::Bad("the file ends before the comment line".into()));
    }
    let found = lines.skip_lines(count)?;
    if found < count {
        return Err(Scan::Bad(format!("the file ends after {found} of {count} atom lines")));
    }
    Ok(Some((start, lines.position())))
}

fn decode_xyz(layout: &XyzLayout, bytes: &[u8]) -> Result<Frame, String> {
    let (head, rows) = split_head(bytes, 2)?;
    let comment = head.lines().nth(1).unwrap_or("");
    let frame = xyz::frame_layout(comment)?;
    let elements = &layout.elements;
    let parsed = parse_rows(
        rows,
        || None::<(String, Option<Element>)>,
        |last, line| {
            let mut symbol = "";
            let mut xyz = [0.0; 3];
            let mut tokens = 0;
            for (k, token) in line.split_ascii_whitespace().enumerate() {
                if k == frame.species_at {
                    symbol = token;
                } else if (frame.position_at..frame.position_at + 3).contains(&k) {
                    xyz[k - frame.position_at] =
                        fast_real(token).ok_or_else(|| format!("{token:?} is not a number"))?;
                }
                tokens = k + 1;
            }
            if tokens < frame.tokens {
                return Err(format!("expected {} values, found {tokens}", frame.tokens));
            }
            let element = match last {
                Some((text, element)) if text == symbol => *element,
                _ => {
                    let element = if frame.species_is_number {
                        symbol.parse::<u8>().ok().and_then(Element::new)
                    } else {
                        symbol_or_number(symbol).or_else(|| Element::from_label(symbol))
                    };
                    *last = Some((symbol.to_owned(), element));
                    element
                }
            };
            Ok((element.unwrap_or(Element::DUMMY), DVec3::from_array(xyz)))
        },
    )?;
    if parsed.len() != layout.atoms {
        return Err(format!("{} atom lines, not {}", parsed.len(), layout.atoms));
    }
    if let Some(i) = parsed.iter().zip(elements).position(|((e, _), first)| e != first) {
        return Err(format!(
            "atom {} is {}, but {} in the first frame",
            i + 1,
            parsed[i].0.symbol(),
            elements[i].symbol()
        ));
    }
    Ok(Frame {
        positions: parsed.into_iter().map(|(_, p)| p).collect(),
        lattice: frame.lattice,
        energy: frame.energy,
        ..Frame::default()
    })
}

/// The velocities of an extended XYZ frame: its `momenta` (in ASE's unit,
/// as ASE writes them) over the masses, or its `vel` in a unit it does not
/// say.
fn xyz_motion(layout: &XyzLayout, bytes: &[u8]) -> Result<Option<Motion>, String> {
    let (head, rows) = split_head(bytes, 2)?;
    let frame = xyz::frame_layout(head.lines().nth(1).unwrap_or(""))?;
    let Some(velocity) = frame.velocity else { return Ok(None) };
    let (at, momenta) = match velocity {
        xyz::VelocityColumn::Momenta(at) => (at, true),
        xyz::VelocityColumn::Velocities(at) => (at, false),
    };
    let parsed = parse_rows(
        rows,
        || (),
        |(), line| {
            let mut v = [0.0; 3];
            let mut mass = 0.0;
            for (k, token) in line.split_ascii_whitespace().enumerate() {
                let number =
                    || fast_real(token).ok_or_else(|| format!("{token:?} is not a number"));
                if (at..at + 3).contains(&k) {
                    v[k - at] = number()?;
                } else if Some(k) == frame.mass_at {
                    mass = number()?;
                }
            }
            Ok((DVec3::from_array(v), mass))
        },
    )?;
    if parsed.len() != layout.atoms {
        return Err(format!("{} atom lines, not {}", parsed.len(), layout.atoms));
    }
    let masses = frame.mass_at.map(|_| parsed.iter().map(|(_, m)| *m).collect::<Vec<f64>>());
    let mut velocities: Vec<DVec3> = parsed.into_iter().map(|(v, _)| v).collect();
    if momenta {
        over_masses(&mut velocities, masses.as_deref(), &layout.elements);
    }
    Ok(Some(Motion { velocities, unit: momenta.then_some(VelocityUnit::Ase), masses }))
}

/// Momenta made velocities: over `masses`, else the elements' masses.
pub(crate) fn over_masses(momenta: &mut [DVec3], masses: Option<&[f64]>, elements: &[Element]) {
    for (i, p) in momenta.iter_mut().enumerate() {
        let mass = masses.map_or_else(|| elements[i].mass(), |m| m[i]);
        *p = if mass > 0.0 { *p / mass } else { DVec3::ZERO };
    }
}

/// The start of a line, for messages.
pub(crate) fn short(line: &str) -> String {
    let line = line.trim();
    match line.char_indices().nth(40) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reader(text: &str) -> LineReader<&[u8]> {
        let mut lines = LineReader::new(text.as_bytes(), 0);
        // Tiny blocks, so lines cross block edges.
        lines.buffer = vec![0; 5];
        lines
    }

    #[test]
    fn lines_are_skipped_across_pieces() {
        // Lines of 0 to 96 bytes, 200 kB: many pieces, ends anywhere.
        let lengths: Vec<usize> = (0..4000).map(|k| (k * 37) % 97).collect();
        let text: String = lengths.iter().map(|n| "x".repeat(*n) + "\n").collect();
        let ends: Vec<u64> = lengths
            .iter()
            .scan(0, |at, n| {
                *at += *n as u64 + 1;
                Some(*at)
            })
            .collect();
        for n in [1, 7, 60, 999] {
            let mut lines = LineReader::new(text.as_bytes(), 0);
            let mut done = 0;
            while done + n <= 4000 {
                assert_eq!(lines.skip_lines(n).unwrap(), n);
                done += n;
                assert_eq!(lines.position(), ends[done - 1], "{n} at a time");
            }
            assert_eq!(lines.skip_lines(n).unwrap(), 4000 - done);
        }
    }

    #[test]
    fn lines_cross_block_edges_and_know_their_offsets() {
        let text = "first line\r\nsecond\n\nfourth";
        let mut lines = reader(text);
        assert_eq!(lines.next_line().unwrap(), Some(&b"first line"[..]));
        assert_eq!(lines.position(), 12);
        assert_eq!(
            lines.next_filled().unwrap().map(|(at, l)| (at, l.to_owned())),
            Some((12, "second".into()))
        );
        assert_eq!(
            lines.next_filled().unwrap().map(|(at, l)| (at, l.to_owned())),
            Some((20, "fourth".into()))
        );
        assert!(lines.next_line().unwrap().is_none());
    }

    #[test]
    fn skipping_counts_line_ends() {
        let text = "a\nbb\nccc\ndddd\neeeee";
        let mut lines = reader(text);
        assert_eq!(lines.skip_lines(2).unwrap(), 2);
        assert_eq!(lines.next_line().unwrap(), Some(&b"ccc"[..]));
        // Two lines are left, the last without a line end.
        assert_eq!(lines.skip_lines(5).unwrap(), 2);
        assert_eq!(lines.position(), text.len() as u64);
    }

    #[test]
    fn fast_reals_match_the_standard_parser() {
        for text in [
            "0.12345678",
            "-0.00000001",
            "123456789.012345",
            "1",
            "-3.",
            ".5",
            "+2.25",
            "0.1000000000000000055511",
            "1.5e-3",
            "2.0D+02",
            "-0.0",
            "999999999999999",
        ] {
            let expected = real(text).unwrap();
            assert_eq!(fast_real(text).unwrap().to_bits(), expected.to_bits(), "{text}");
        }
        for text in ["", "-", ".", "1.2.3", "abc", "1e"] {
            assert_eq!(fast_real(text), real(text), "{text:?}");
        }
    }

    #[test]
    fn rows_parse_in_parallel_in_order() {
        let text: String = (0..100_000).map(|i| format!("{i} {}\n", i * 2)).collect();
        let rows = parse_rows(
            text.as_bytes(),
            || (),
            |_, line| {
                let mut t = line.split_whitespace();
                Ok(t.next().unwrap().parse::<u32>().unwrap())
            },
        )
        .unwrap();
        assert_eq!(rows.len(), 100_000);
        assert!(rows.iter().enumerate().all(|(i, &v)| v as usize == i));
        let error = parse_rows(
            text.as_bytes(),
            || (),
            |_, line| {
                if line.starts_with("77777 ") { Err("bad".to_owned()) } else { Ok(()) }
            },
        )
        .unwrap_err();
        assert_eq!(error, "row 77778: bad");
    }
}
