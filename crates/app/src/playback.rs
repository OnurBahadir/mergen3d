//! Playing a trajectory: the frame shown, the frames prepared ahead of it
//! on a worker thread (decoded, unwrapped, interpolated, with bonds and a
//! drawing), and the trails of tracked atoms.
//!
//! The worker prepares what the playback asks for, in the order asked; a
//! new list replaces the old one, so a seek goes first. A change of the
//! settings that shape frames (unwrapping, in-between steps, bonds, the
//! boundary) starts a new generation: frames of older ones are dropped.
//! With *keep bonds*, the first frame of a generation is drawn in full and
//! the others only move its spheres.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

use std::io::Read as _;
use std::path::Path;

use anyhow::Context as _;
use glam::{DMat3, DVec3, Vec3};
use mergen3d_core::display::DisplayOptions;
use mergen3d_core::{Element, Lattice, Structure};
use mergen3d_io::{
    Calculation, Frame, OutputKind, PhononKind, Phonons, ReadError, ReadOptions, Trajectory,
    TrajectoryFormat,
};
use rayon::prelude::*;

use crate::modes::{FrequencyUnit, ModeSettings, ReopenedModes};
use crate::project;
use crate::scene::{self, BondSettings, Built, Scene};

/// What a path opens as.
pub enum Opened {
    /// Structures, each for a tab of its own (the data blocks of a CIF).
    Structures(Vec<Scene>),
    /// A trajectory, and the scene of its first frame.
    Trajectory(Box<Scene>, Arc<Trajectory>),
    /// The vibrational modes of a phonopy file, and the scene of its
    /// primitive cell.
    Modes(Box<Scene>, Arc<Phonons>),
    /// The output file of a DFT or quantum-chemistry program, and the scene
    /// of the step it opens at.
    Calculation(Box<Scene>, Arc<Calculation>),
}

/// Opens a structure file, a trajectory, a folder of NEB images, a phonopy
/// file of modes or a program's output file. An XYZ file of several frames
/// is a trajectory; of one, a structure with all its columns (forces,
/// charges, …).
pub fn open_path(path: &Path, options: &ReadOptions) -> anyhow::Result<Opened> {
    let what = || format!("could not open {}", path.display());
    if OutputKind::of_file(path).is_some() {
        let calculation = Calculation::open(path).with_context(what)?;
        let calculation = Arc::new(calculation);
        let scene = step_scene(&calculation, calculation.opening_step());
        return Ok(Opened::Calculation(Box::new(scene), calculation));
    }
    if phonon_kind(path).is_some() {
        let phonons = Phonons::open(path).with_context(what)?;
        let scene = Scene::from_phonons(&phonons);
        return Ok(Opened::Modes(Box::new(scene), Arc::new(phonons)));
    }
    if let Some(format) = trajectory_format(path) {
        match Trajectory::open(path, options) {
            // ASE writes single structures as .traj too: one frame is a
            // structure, which projects keep as a record.
            Ok(trajectory)
                if format == TrajectoryFormat::Ase
                    && !trajectory.has_more_frames().with_context(what)? =>
            {
                return Ok(Opened::Structures(vec![Scene::from_trajectory(&trajectory)]));
            }
            Ok(trajectory) if format != TrajectoryFormat::Xyz => {
                let scene = Scene::from_trajectory(&trajectory);
                return Ok(Opened::Trajectory(Box::new(scene), Arc::new(trajectory)));
            }
            Ok(trajectory) => {
                if trajectory.has_more_frames().with_context(what)? {
                    let scene = Scene::from_trajectory(&trajectory);
                    return Ok(Opened::Trajectory(Box::new(scene), Arc::new(trajectory)));
                }
            }
            // XYZ files the trajectory reader does not take are structures.
            Err(error) if format == TrajectoryFormat::Xyz => {
                tracing::info!("{}: not read as a trajectory ({error})", path.display());
            }
            Err(error) => return Err(anyhow::Error::new(error).context(what())),
        }
    }
    Scene::open_all_with(path, options).map(Opened::Structures)
}

/// What a run without a window opened.
pub struct Headless {
    pub scene: Scene,
    /// The time `--play` took.
    pub measured: Duration,
    pub trajectory: Option<Arc<Trajectory>>,
    pub calculation: Option<Arc<Calculation>>,
}

impl Headless {
    fn still(scene: Scene, calculation: Option<Arc<Calculation>>) -> Self {
        Self { scene, measured: Duration::ZERO, trajectory: None, calculation }
    }
}

/// Opens a path for a run without a window: a structure file's first
/// structure, or a trajectory's frame `args.frame` drawn as the window
/// draws it. With `--play`, `frames` frames (all if `None`) are prepared one
/// after another and the rate printed: decoding, unwrapping, bonds and the
/// drawing, as the window's worker makes them.
pub fn open_headless(
    path: &Path,
    args: &crate::cli::PlaybackArgs,
    mode: &crate::cli::ModeArgs,
    options: &ReadOptions,
    frames: Option<usize>,
) -> anyhow::Result<Headless> {
    let opened = open_path(path, options).map_err(|error| {
        if missing_lammps_types(&error).is_some() {
            error.context("give the elements of the atom types with --lammps-types, e.g. 1=Ti,2=O")
        } else {
            error
        }
    })?;
    let mut opening = 0;
    let mut output = None;
    let (scene, trajectory) = match opened {
        Opened::Structures(mut scenes) => return Ok(Headless::still(scenes.remove(0), None)),
        Opened::Trajectory(scene, trajectory) => (*scene, trajectory),
        Opened::Modes(scene, phonons) => match mode_given(&phonons, mode)? {
            // The mode's supercell at rest; the frames move it.
            Some(trajectory) => (Scene::from_trajectory(&trajectory), trajectory),
            None => return Ok(Headless::still(*scene, None)),
        },
        Opened::Calculation(scene, calculation) => {
            println!("  calculation: {}", crate::calculation::summary(&calculation));
            output = Some(calculation.clone());
            match modes_of(path, &calculation, mode)? {
                Some(trajectory) => (Scene::from_trajectory(&trajectory), trajectory),
                None => {
                    opening = calculation.opening_step();
                    match steps_of(&calculation) {
                        Some(trajectory) => (*scene, trajectory),
                        None => return Ok(Headless::still(*scene, output)),
                    }
                }
            }
        }
    };
    let mut measured = Duration::ZERO;
    let mut scene = scene;
    let started = Instant::now();
    trajectory.index(&AtomicBool::new(false))?;
    let count = trajectory.frame_count();
    let seconds = started.elapsed().as_secs_f64();
    // A rate only means something for large files that are read through;
    // an ASE trajectory's table gives the frames' places.
    let rate = (trajectory.byte_len() >= 1 << 26 && trajectory.format != TrajectoryFormat::Ase)
        .then(|| format!(" ({:.2} GB/s)", trajectory.byte_len() as f64 / seconds.max(1e-9) / 1e9));
    println!(
        "  trajectory: {count} frames of {} atoms found in {:.1} ms{}{}",
        group(trajectory.atom_count()),
        seconds * 1e3,
        rate.unwrap_or_default(),
        trajectory.stopped().map_or_else(String::new, |s| format!("; {s}"))
    );
    let recipe = Recipe::new(&args.settings, &scene.bond_settings, scene.options);
    let mut preparer = Preparer::new(trajectory.clone());
    let none = (&[][..], 0, 0);
    if args.play {
        let n = frames.unwrap_or(count).clamp(1, count);
        let mut times = Vec::with_capacity(n);
        let mut decode = Vec::with_capacity(n);
        let started = Instant::now();
        for k in 0..n {
            let step = Instant::now();
            preparer.frame(k).map_err(anyhow::Error::msg)?;
            decode.push(step.elapsed().as_secs_f64() * 1e3);
            // Decoded again from the cache: the time is the rest.
            let prepared = preparer.prepare(FrameKey::frame(k), &recipe, 0, none);
            prepared.map_err(anyhow::Error::msg)?;
            times.push(step.elapsed().as_secs_f64() * 1e3);
        }
        measured = started.elapsed();
        let elapsed = measured.as_secs_f64();
        let median = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        println!(
            "  playback: {n} frames prepared in {elapsed:.2} s = {:.1} frames/s; per frame: \
             median {:.1} ms, of which decoding {:.1} ms ({})",
            n as f64 / elapsed,
            median(&mut times),
            median(&mut decode),
            if recipe.keep_bonds { "bonds kept" } else { "bonds found every frame" }
        );
    }
    let frame = args.frame.unwrap_or(opening).min(count.saturating_sub(1));
    if args.frame.is_some() || recipe.unwrap {
        // A generation of its own: drawn in full.
        let prepared = preparer
            .prepare(FrameKey::frame(frame), &recipe, 1, none)
            .map_err(anyhow::Error::msg)?;
        if let Drawing::Built(built) = prepared.drawing {
            scene.show_frame(prepared.structure, *built);
        }
    }
    Ok(Headless { scene, measured, trajectory: Some(trajectory), calculation: output })
}

/// The steps of a calculation as a trajectory, when it has several.
pub fn steps_of(calculation: &Arc<Calculation>) -> Option<Arc<Trajectory>> {
    (calculation.steps.len() > 1).then(|| Arc::new(Trajectory::of_calculation(calculation.clone())))
}

/// The scene of step `i` of a calculation, drawn as it is when the steps
/// play: atoms at the cell's faces in the first step keep their copies.
pub fn step_scene(calculation: &Arc<Calculation>, i: usize) -> Scene {
    let mut scene = Scene::from_calculation(calculation, i);
    if let Some(steps) = steps_of(calculation).filter(|_| i > 0) {
        let recipe = Recipe::new(&PlaybackSettings::default(), &scene.bond_settings, scene.options);
        let prepared =
            Preparer::new(steps).prepare(FrameKey::frame(i), &recipe, 1, (&[][..], 0, 0));
        if let Ok(Prepared { structure, drawing: Drawing::Built(built), .. }) = prepared {
            scene.show_frame(structure, *built);
        }
    }
    scene
}

/// [`mode_given`] for the modes of the output file `path`.
fn modes_of(
    path: &Path,
    calculation: &Calculation,
    mode: &crate::cli::ModeArgs,
) -> anyhow::Result<Option<Arc<Trajectory>>> {
    if mode.key.is_none() {
        return Ok(None);
    }
    let phonons = Phonons::of_calculation(calculation)
        .with_context(|| format!("--mode: {} holds no vibrational modes", path.display()))?;
    mode_given(&phonons, mode)
}

/// The mode `--mode` picks, as a trajectory of one period, if it picks one.
fn mode_given(
    phonons: &Phonons,
    mode: &crate::cli::ModeArgs,
) -> anyhow::Result<Option<Arc<Trajectory>>> {
    let Some(key) = mode.key else { return Ok(None) };
    anyhow::ensure!(
        key.q < phonons.qpoints.len(),
        "--mode: the file has {} q-points, not {}",
        phonons.qpoints.len(),
        key.q + 1
    );
    anyhow::ensure!(
        key.band < phonons.band_count(),
        "--mode: the file has {} bands, not {}",
        phonons.band_count(),
        key.band + 1
    );
    let unit = FrequencyUnit::usual(phonons);
    let settings = ModeSettings { unit, ..mode.settings.clone() };
    let (trajectory, made) = crate::modes::mode_trajectory(phonons, key, &settings)?;
    let [a, b, c] = made.counts;
    let cells = match phonons.is_molecule() {
        true => String::new(),
        false => format!(" in {a} × {b} × {c} cells"),
    };
    println!("  mode: {}{cells}", crate::modes::mode_title(phonons, key, unit));
    Ok(Some(trajectory))
}

/// Frames of a trajectory prepared one after another, as a run without a
/// window draws them into a video.
pub struct HeadlessFrames {
    preparer: Preparer,
    recipe: Recipe,
    generation: u64,
}

impl HeadlessFrames {
    pub fn new(trajectory: Arc<Trajectory>, recipe: Recipe) -> Self {
        Self { preparer: Preparer::new(trajectory), recipe, generation: 2 }
    }

    /// The frame at `key`: drawn in full the first time, then with kept
    /// bonds only moved.
    pub fn prepare(&mut self, key: FrameKey) -> anyhow::Result<Prepared> {
        let none = (&[][..], 0, 0);
        self.preparer.prepare(key, &self.recipe, self.generation, none).map_err(anyhow::Error::msg)
    }
}

/// What a trajectory can be saved as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrajectoryOut {
    #[default]
    Xdatcar,
    ExtXyz,
    LammpsDump,
    Ase,
}

impl TrajectoryOut {
    pub const ALL: [Self; 4] = [Self::Xdatcar, Self::ExtXyz, Self::LammpsDump, Self::Ase];

    pub fn name(self) -> &'static str {
        match self {
            Self::Xdatcar => "VASP XDATCAR",
            Self::ExtXyz => "Extended XYZ",
            Self::LammpsDump => "LAMMPS dump",
            Self::Ase => "ASE trajectory",
        }
    }

    /// A file name for a run called `stem`.
    pub fn file_name(self, stem: &str) -> String {
        match self {
            Self::Xdatcar => "XDATCAR".to_owned(),
            Self::ExtXyz => format!("{stem}.extxyz"),
            Self::LammpsDump => format!("{stem}.lammpstrj"),
            Self::Ase => format!("{stem}.traj"),
        }
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Xdatcar => &["xdatcar"],
            Self::ExtXyz => &["extxyz", "xyz"],
            Self::LammpsDump => &["lammpstrj", "lammpsdump", "dump"],
            Self::Ase => &["traj"],
        }
    }

    /// The format a file name asks for.
    pub fn from_path(path: &Path) -> Option<Self> {
        match TrajectoryFormat::from_path(path)? {
            TrajectoryFormat::Xdatcar => Some(Self::Xdatcar),
            TrajectoryFormat::Xyz => Some(Self::ExtXyz),
            TrajectoryFormat::LammpsDump => Some(Self::LammpsDump),
            TrajectoryFormat::Ase => Some(Self::Ase),
            TrajectoryFormat::Neb | TrajectoryFormat::Mode | TrajectoryFormat::Calculation => None,
        }
    }
}

/// `--save-trajectory`: the trajectory given on the command line, saved
/// as its options say.
pub fn save_from_args(args: &crate::cli::Args) -> anyhow::Result<()> {
    let (Some(input), Some(output)) = (&args.open, &args.video.save_trajectory) else {
        return Ok(());
    };
    let format = TrajectoryOut::from_path(output)
        .context("name the file XDATCAR, .extxyz, .lammpstrj or .traj")?;
    let options = ReadOptions { lammps_types: args.lammps_types.clone() };
    let trajectory = match open_path(input, &options)? {
        Opened::Trajectory(_, trajectory) => trajectory,
        Opened::Modes(_, phonons) => mode_given(&phonons, &args.mode)?.with_context(|| {
            format!("{} holds modes: pick one with --mode Q:BAND", input.display())
        })?,
        Opened::Calculation(_, calculation) => match modes_of(input, &calculation, &args.mode)? {
            Some(trajectory) => trajectory,
            None => Arc::new(Trajectory::of_calculation(calculation)),
        },
        Opened::Structures(_) => anyhow::bail!("{} holds no trajectory", input.display()),
    };
    let started = Instant::now();
    trajectory.index(&AtomicBool::new(false))?;
    let save = args.video.saved(args.playback.settings.unwrap);
    let frames = save.frames(trajectory.frame_count());
    let done = std::sync::atomic::AtomicUsize::new(0);
    let saved = save_trajectory(trajectory, output, format, &frames, save.unwrap, &done)?;
    println!(
        "saved {saved} frames as {} to {} in {:.1} s",
        format.name(),
        output.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// Writes frames `frames` (from 0) of `trajectory` to `path`, unwrapped if
/// asked; `done` counts the frames written. Returns how many.
pub fn save_trajectory(
    trajectory: Arc<Trajectory>,
    path: &Path,
    format: TrajectoryOut,
    frames: &[usize],
    unwrap: bool,
    done: &std::sync::atomic::AtomicUsize,
) -> anyhow::Result<usize> {
    use mergen3d_io::ase::TrajWriter;
    use mergen3d_io::lammps::DumpWriter;
    use mergen3d_io::xdatcar::XdatcarWriter;
    use std::io::{BufWriter, Write as _};

    enum Out {
        Xdatcar(XdatcarWriter<BufWriter<std::fs::File>>),
        Xyz(BufWriter<std::fs::File>),
        Dump(DumpWriter<BufWriter<std::fs::File>>),
        Ase(TrajWriter<BufWriter<std::fs::File>>),
    }
    anyhow::ensure!(!frames.is_empty(), "no frames to save");
    let first = &trajectory.first;
    if format == TrajectoryOut::Xdatcar && first.lattice.is_none() {
        anyhow::bail!("an XDATCAR needs a cell, and this trajectory has none");
    }
    let file = std::fs::File::create(path)
        .with_context(|| format!("could not create {}", path.display()))?;
    let mut file = Some(BufWriter::new(file));
    let recipe = Recipe {
        between: 0,
        unwrap,
        keep_bonds: false,
        // The atoms go out where the file has them.
        hold: false,
        bond_settings: BondSettings::default(),
        options: DisplayOptions::default(),
    };
    let mut preparer = Preparer::new(trajectory.clone());
    let mut out = match format {
        // Made with the first frame, which tells whether frames have cells.
        TrajectoryOut::Xdatcar => None,
        TrajectoryOut::ExtXyz => file.take().map(Out::Xyz),
        TrajectoryOut::LammpsDump => {
            file.take().map(|f| Out::Dump(DumpWriter::new(first, unwrap, f)))
        }
        TrajectoryOut::Ase => match file.take() {
            Some(f) => Some(Out::Ase(TrajWriter::new(first, f)?)),
            None => None,
        },
    };
    for (n, &k) in frames.iter().enumerate() {
        let what = || format!("frame {}", k + 1);
        if out.is_none() {
            // A header with every frame when the file gives a cell with each.
            let own_cell = preparer.frame(k).map_err(anyhow::Error::msg).with_context(what)?;
            let variable = own_cell.lattice.is_some();
            let file = file.take().context("the file is gone")?;
            out = Some(Out::Xdatcar(XdatcarWriter::new(first, variable, file)?));
        }
        let ((positions, lattice), Stamp { step, energy }) = preparer
            .placed(FrameKey::frame(k), &recipe, 0)
            .map_err(anyhow::Error::msg)
            .with_context(what)?;
        match out.as_mut().context("no writer")? {
            Out::Xdatcar(w) => w.frame(lattice.as_ref(), &positions)?,
            Out::Xyz(w) => {
                let columns = preparer.frame(k).map_err(anyhow::Error::msg)?.columns.clone();
                let frame = Frame { positions, lattice, step, images: None, energy, columns };
                let mut structure = trajectory.structure(&frame);
                // The first frame's info, but this frame's step and energy.
                structure.info.retain(|(k, _)| k != "step" && !k.eq_ignore_ascii_case("energy"));
                if let Some(step) = step {
                    structure.info.push(("step".to_owned(), step.to_string()));
                }
                if let Some(energy) = energy {
                    structure.info.push(("energy".to_owned(), format!("{energy:?}")));
                }
                w.write_all(mergen3d_io::xyz::write(&[structure])?.as_bytes())?;
            }
            Out::Dump(w) => w.frame(step.unwrap_or(k as i64), lattice.as_ref(), &positions)?,
            Out::Ase(w) => w.frame(lattice.as_ref(), &positions, energy)?,
        }
        done.store(n + 1, Ordering::Relaxed);
    }
    match out {
        Some(Out::Xdatcar(w)) => drop(w.finish()?),
        Some(Out::Xyz(mut w)) => w.flush()?,
        Some(Out::Dump(w)) => drop(w.finish()?),
        Some(Out::Ase(w)) => drop(w.finish()?),
        None => {}
    }
    Ok(frames.len())
}

fn group(n: usize) -> String {
    scene::group_thousands(n)
}

/// The files a project's tab shows beside what the project keeps, opened
/// again.
#[derive(Debug, Default)]
pub struct Reopened {
    pub calculation: Option<Arc<Calculation>>,
    pub trajectory: Option<Arc<Trajectory>>,
    pub modes: Option<Box<ReopenedModes>>,
}

impl Reopened {
    /// Opens the files of `opened` again; what fails is noted there, and
    /// what the project keeps is shown instead.
    pub fn of(opened: &mut project::Opened, options: &ReadOptions) -> Self {
        let calculation = crate::calculation::reopen(opened);
        let trajectory = reopen(opened, calculation.as_ref(), options);
        let modes = crate::modes::reopen(opened, calculation.as_deref()).map(Box::new);
        Self { calculation, trajectory, modes }
    }
}

/// Opens again the trajectory a project's tab plays, the steps of its
/// `calculation` or a file's: its first scene becomes the trajectory's, with
/// the saved boundary and bond rules. If it cannot be opened, the frame kept
/// in the project is shown, with a note.
fn reopen(
    opened: &mut project::Opened,
    calculation: Option<&Arc<Calculation>>,
    options: &ReadOptions,
) -> Option<Arc<Trajectory>> {
    let saved = opened.rest.trajectory.as_ref()?;
    if calculation.is_none()
        && opened.rest.calculation.as_ref().is_some_and(|c| c.path == saved.path)
    {
        // Noted when the calculation could not be opened.
        return None;
    }
    let read = match calculation {
        Some(calculation) => Ok(Trajectory::of_calculation(calculation.clone())),
        None => Trajectory::open(&saved.path, options),
    };
    let trajectory = match read {
        Ok(trajectory) if trajectory.atom_count() == opened.first.atom_count() => trajectory,
        Ok(trajectory) => {
            opened.rest.notes.push(format!(
                "the trajectory {} now has {} atoms, not {}: frame {} is shown as saved",
                saved.path.display(),
                trajectory.atom_count(),
                opened.first.atom_count(),
                saved.frame + 1
            ));
            return None;
        }
        Err(error) => {
            opened.rest.notes.push(format!(
                "the trajectory {} could not be opened ({error}): frame {} is shown as saved",
                saved.path.display(),
                saved.frame + 1
            ));
            return None;
        }
    };
    let mut scene = Scene::from_trajectory(&trajectory);
    let (bonds, boundary) = (opened.first.bond_settings.clone(), opened.first.options);
    if bonds != scene.bond_settings || boundary != scene.options {
        let built = scene::build(&scene.structure, None, bonds, boundary);
        scene.apply(built);
    }
    opened.first = scene;
    Some(Arc::new(trajectory))
}

/// Whether `path` is a phonopy file of modes, by its name (`band.yaml`,
/// `mesh.yaml`, `qpoints.yaml`) or, for other YAML files, its first lines.
pub fn phonon_kind(path: &Path) -> Option<PhononKind> {
    if let Some(kind) = PhononKind::from_path(path) {
        return Some(kind);
    }
    let extension = path.extension()?.to_str()?;
    if !(extension.eq_ignore_ascii_case("yaml") || extension.eq_ignore_ascii_case("yml")) {
        return None;
    }
    let mut head = vec![0; 8192];
    let read = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).ok()?;
    head.truncate(read);
    PhononKind::sniff(&String::from_utf8_lossy(&head))
}

/// A trajectory's format from its name, or from its first lines.
fn trajectory_format(path: &Path) -> Option<TrajectoryFormat> {
    if let Some(format) = TrajectoryFormat::from_path(path) {
        return Some(format);
    }
    let mut head = vec![0; 4096];
    let read = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)).ok()?;
    head.truncate(read);
    let format = TrajectoryFormat::sniff(&String::from_utf8_lossy(&head))?;
    // A POSCAR has no configuration lines; one that sniffs so is an XDATCAR.
    (format != TrajectoryFormat::Neb).then_some(format)
}

/// The LAMMPS atom types whose elements are not known, and the elements
/// their masses suggest, if opening failed for want of them.
pub fn missing_lammps_types(error: &anyhow::Error) -> Option<(Vec<u32>, Vec<Option<Element>>)> {
    error.chain().find_map(|e| match e.downcast_ref::<ReadError>() {
        Some(ReadError::LammpsTypes { types, guesses }) => Some((types.clone(), guesses.clone())),
        _ => None,
    })
}

/// Most atoms whose trails are drawn.
pub const MAX_TRAILS: usize = 2000;
/// Most in-between steps.
pub const MAX_BETWEEN: u32 = 9;
/// Playback speed range, frames (or steps) per second.
pub const FPS_RANGE: std::ops::RangeInclusive<f32> = 0.5..=120.0;
/// Longest trail, in frames.
pub const MAX_TRAIL_LENGTH: u32 = 500;
/// Memory the frames prepared ahead may take, roughly.
const AHEAD_BYTES: usize = 1 << 30;
/// Memory the unwrapping checkpoints may take.
const CHECKPOINT_BYTES: usize = 256 << 20;
/// Memory the decoded frames kept for reuse may take.
const FRAME_CACHE_BYTES: usize = 256 << 20;
/// How often results are looked for while a frame is awaited.
const POLL: Duration = Duration::from_millis(4);

/// What playback does at the ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    /// From the last frame to the first again.
    #[default]
    Loop,
    /// Stops at the last frame.
    Once,
    /// Back and forth.
    Bounce,
}

impl Repeat {
    pub const ALL: [Self; 3] = [Self::Loop, Self::Once, Self::Bounce];

    pub fn name(self) -> &'static str {
        match self {
            Self::Loop => "loop",
            Self::Once => "once",
            Self::Bounce => "bounce",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name().eq_ignore_ascii_case(name))
    }
}

/// How a trajectory plays, as the playback strip edits it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaybackSettings {
    /// Frames, or steps between them, shown per second.
    pub fps: f32,
    pub repeat: Repeat,
    /// Steps drawn between neighbouring frames, by the shortest
    /// displacement; 0 for none.
    pub between: u32,
    /// Atoms follow continuous paths out of the cell.
    pub unwrap: bool,
    /// The bonds and drawing of a frame are kept for the next ones, whose
    /// atoms only move (fast; for solids).
    pub keep_bonds: bool,
    /// The selected atoms draw where they were in the last frames.
    pub trails: bool,
    pub trail_length: u32,
    /// Femtoseconds per step of the run (per frame when the file gives no
    /// steps); 0 shows frame numbers only.
    pub dt_fs: f64,
}

impl PlaybackSettings {
    /// Δt in fs for `trajectory`: the one set, else the file's time step
    /// (ASE's molecular dynamics), else 0.
    pub fn dt_for(&self, trajectory: &Trajectory) -> f64 {
        if self.dt_fs > 0.0 { self.dt_fs } else { trajectory.time_step_fs.unwrap_or(0.0) }
    }

    /// As projects keep them.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "fps": self.fps,
            "repeat": self.repeat.name(),
            "between": self.between,
            "unwrap": self.unwrap,
            "keep_bonds": self.keep_bonds,
            "trails": self.trails,
            "trail_length": self.trail_length,
            "dt_fs": self.dt_fs,
        })
    }

    /// From a project; what is missing or out of range is the default.
    pub fn from_json(value: &serde_json::Value) -> Self {
        let default = Self::default();
        let flag = |name: &str, default: bool| value[name].as_bool().unwrap_or(default);
        let fps = value["fps"].as_f64().map(|f| f as f32).filter(|f| FPS_RANGE.contains(f));
        let between = value["between"].as_u64().filter(|&b| b <= u64::from(MAX_BETWEEN));
        let length = value["trail_length"]
            .as_u64()
            .filter(|l| (1..=u64::from(MAX_TRAIL_LENGTH)).contains(l));
        let dt = value["dt_fs"].as_f64().filter(|d| *d >= 0.0 && d.is_finite());
        Self {
            fps: fps.unwrap_or(default.fps),
            repeat: value["repeat"].as_str().and_then(Repeat::from_name).unwrap_or(default.repeat),
            between: between.map_or(default.between, |b| b as u32),
            unwrap: flag("unwrap", default.unwrap),
            keep_bonds: flag("keep_bonds", default.keep_bonds),
            trails: flag("trails", default.trails),
            trail_length: length.map_or(default.trail_length, |l| l as u32),
            dt_fs: dt.unwrap_or(default.dt_fs),
        }
    }
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            fps: 10.0,
            repeat: Repeat::Loop,
            between: 0,
            unwrap: false,
            keep_bonds: false,
            trails: false,
            trail_length: 20,
            dt_fs: 0.0,
        }
    }
}

/// A frame (`step` 0), or a step between it and the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FrameKey {
    pub frame: usize,
    pub step: u32,
}

impl FrameKey {
    pub fn frame(frame: usize) -> Self {
        Self { frame, step: 0 }
    }
}

/// What shapes the frames prepared: a change starts a new generation.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub between: u32,
    pub unwrap: bool,
    pub keep_bonds: bool,
    /// Atoms near where the first frame has them (see [`HOLD_DISTANCE`])
    /// stay on their side of the cell and keep their copies at its faces.
    pub hold: bool,
    pub bond_settings: BondSettings,
    pub options: DisplayOptions,
}

impl Recipe {
    pub fn new(settings: &PlaybackSettings, bonds: &BondSettings, options: DisplayOptions) -> Self {
        Self {
            between: settings.between,
            unwrap: settings.unwrap,
            keep_bonds: settings.keep_bonds,
            hold: true,
            bond_settings: bonds.clone(),
            options,
        }
    }
}

/// What the file says of a frame besides where its atoms are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stamp {
    /// The run's step.
    pub step: Option<i64>,
    /// The energy in eV.
    pub energy: Option<f64>,
}

/// A frame made ready to show.
#[derive(Debug)]
pub struct Prepared {
    pub key: FrameKey,
    pub generation: u64,
    pub structure: Arc<Structure>,
    pub drawing: Drawing,
    /// The run's step and energy at the frame, if the file says.
    pub stamp: Stamp,
    pub trails: Trails,
    /// Time the worker took, in ms.
    pub millis: f64,
}

#[derive(Debug)]
pub enum Drawing {
    /// Bonds and a drawing of its own.
    Built(Box<Built>),
    /// The spheres of the generation's first drawing, at these positions.
    Moved(Vec<DVec3>),
}

/// Where tracked atoms were in earlier frames: per atom, offsets from where
/// it is now, newest first (the first is zero).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trails {
    pub version: u64,
    pub atoms: Vec<(u32, Vec<Vec3>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Frame(FrameKey),
    /// Only the trails at this frame (the tracked atoms changed).
    Trails(FrameKey),
}

enum Ready {
    Frame(Prepared),
    Trails(FrameKey, Trails),
    Failed { generation: u64, message: String },
}

struct Queue {
    wanted: VecDeque<Want>,
    recipe: Arc<Recipe>,
    generation: u64,
    tracked: Arc<Vec<u32>>,
    trail_length: u32,
    trail_version: u64,
    quit: bool,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The thread preparing frames.
struct Worker {
    shared: Arc<Shared>,
    results: mpsc::Receiver<Ready>,
}

impl Worker {
    fn start(trajectory: Arc<Trajectory>, recipe: Recipe) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                wanted: VecDeque::new(),
                recipe: Arc::new(recipe),
                generation: 0,
                tracked: Arc::new(Vec::new()),
                trail_length: 0,
                trail_version: 0,
                quit: false,
            }),
            wake: Condvar::new(),
        });
        let (sender, results) = mpsc::channel();
        let theirs = shared.clone();
        std::thread::Builder::new()
            .name("mergen3d-frames".into())
            .spawn(move || Preparer::new(trajectory).run(&theirs, &sender))?;
        Ok(Self { shared, results })
    }

    /// Replaces what is waiting to be prepared.
    fn want(&self, wanted: &[Want]) {
        self.shared.lock().wanted = wanted.iter().copied().collect();
        self.shared.wake.notify_one();
    }

    /// Starts a generation; returns its number.
    fn set_recipe(&self, recipe: Recipe) -> u64 {
        let mut queue = self.shared.lock();
        queue.generation += 1;
        queue.recipe = Arc::new(recipe);
        queue.wanted.clear();
        queue.generation
    }

    /// Sets the atoms whose trails are drawn; returns the trails' version.
    fn track(&self, atoms: Vec<u32>, length: u32) -> u64 {
        let mut queue = self.shared.lock();
        queue.tracked = Arc::new(atoms);
        queue.trail_length = length;
        queue.trail_version += 1;
        queue.trail_version
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shared.lock().quit = true;
        self.shared.wake.notify_all();
    }
}

/// Atom positions and the cell they are in.
type Placed = (Vec<DVec3>, Option<Lattice>);

/// Spheres kept for a generation: the atom and image of each, and where
/// the atoms were when they were found.
struct Kept {
    generation: u64,
    spheres: Vec<(u32, [i16; 3])>,
    reference: Vec<DVec3>,
}

/// A walk along the frames, counting the cells each atom crosses.
#[derive(Clone)]
struct Cursor {
    frame: usize,
    positions: Arc<Frame>,
    images: Arc<Vec<[i32; 3]>>,
}

/// Cells crossed by each atom, worked out frame by frame from the shortest
/// displacements, kept at checkpoints so a jump walks only from the last
/// one before it.
#[derive(Default)]
struct Unwrapper {
    /// Frames between checkpoints; 0 until chosen.
    every: usize,
    /// At frames 0, `every`, 2 `every`, …
    checkpoints: Vec<Arc<Vec<[i32; 3]>>>,
    /// Where playback got to.
    playback: Option<Cursor>,
    /// Where the background pass got to.
    pass: Option<Cursor>,
}

struct Preparer {
    trajectory: Arc<Trajectory>,
    /// Decoded frames, most recently used last.
    frames: VecDeque<(usize, Arc<Frame>)>,
    frame_capacity: usize,
    /// Whether the file gives the cells crossed (LAMMPS image flags), once
    /// a frame was read.
    images_given: Option<bool>,
    unwrapper: Unwrapper,
    kept: Option<Kept>,
    /// Where the first frame has the atoms, in fractions of its cell, once
    /// needed.
    sites: Option<Arc<Vec<DVec3>>>,
    /// Positions and cell of the tracked atoms by frame, for a version.
    tracked_at: (u64, HashMap<usize, Placed>),
}

impl Preparer {
    fn new(trajectory: Arc<Trajectory>) -> Self {
        let atoms = trajectory.atom_count().max(1);
        let frame_capacity = (FRAME_CACHE_BYTES / (atoms * 24)).clamp(3, 64);
        Self {
            trajectory,
            frames: VecDeque::new(),
            frame_capacity,
            images_given: None,
            unwrapper: Unwrapper::default(),
            kept: None,
            sites: None,
            tracked_at: (0, HashMap::new()),
        }
    }

    fn run(mut self, shared: &Shared, sender: &mpsc::Sender<Ready>) {
        loop {
            let (want, recipe, generation, tracked, length, version) = {
                let mut queue = shared.lock();
                loop {
                    if queue.quit {
                        return;
                    }
                    let want = queue.wanted.pop_front();
                    if want.is_some() || (queue.recipe.unwrap && self.pass_open()) {
                        break (
                            want,
                            queue.recipe.clone(),
                            queue.generation,
                            queue.tracked.clone(),
                            queue.trail_length,
                            queue.trail_version,
                        );
                    }
                    queue = shared.wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
                }
            };
            let trail = (tracked.as_slice(), length, version);
            let ready = match want {
                None => {
                    if let Err(message) = self.pass_step() {
                        tracing::warn!("unwrapping stopped: {message}");
                        self.unwrapper.pass = None;
                        self.unwrapper.every = usize::MAX;
                    }
                    continue;
                }
                Some(Want::Frame(key)) => match self.prepare(key, &recipe, generation, trail) {
                    Ok(prepared) => Ready::Frame(prepared),
                    Err(message) => Ready::Failed { generation, message },
                },
                Some(Want::Trails(key)) => {
                    match self
                        .placed(key, &recipe, generation)
                        .and_then(|((positions, _), _)| self.trails(key, &positions, trail))
                    {
                        Ok(trails) => Ready::Trails(key, trails),
                        Err(message) => Ready::Failed { generation, message },
                    }
                }
            };
            if sender.send(ready).is_err() {
                return;
            }
        }
    }

    /// Frame `i`, decoded or kept from before.
    fn frame(&mut self, i: usize) -> Result<Arc<Frame>, String> {
        if let Some(at) = self.frames.iter().position(|(k, _)| *k == i) {
            let entry = self.frames.remove(at).expect("found");
            let frame = entry.1.clone();
            self.frames.push_back(entry);
            return Ok(frame);
        }
        let frame = Arc::new(self.trajectory.frame(i).map_err(|e| e.to_string())?);
        self.images_given.get_or_insert(frame.images.is_some());
        self.frames.push_back((i, frame.clone()));
        while self.frames.len() > self.frame_capacity {
            self.frames.pop_front();
        }
        Ok(frame)
    }

    fn lattice_of(&self, frame: &Frame) -> Option<Lattice> {
        frame.lattice.or(self.trajectory.first.lattice)
    }

    /// Where the atoms of `key` are drawn: unwrapped or not, between frames
    /// or not, and on the side of the cell where the kept spheres or the
    /// first frame have them; with the cell and the run's step.
    fn placed(
        &mut self,
        key: FrameKey,
        recipe: &Recipe,
        generation: u64,
    ) -> Result<(Placed, Stamp), String> {
        let pbc = self.trajectory.first.pbc;
        let a = self.frame(key.frame)?;
        let lattice_a = self.lattice_of(&a);
        let start =
            if recipe.unwrap { self.unwrapped(key.frame, &a)? } else { a.positions.clone() };
        let between = key.step > 0 && recipe.between > 0 && key.frame + 1 < self.frame_count();
        let (mut positions, lattice) = if between {
            let b = self.frame(key.frame + 1)?;
            let lattice_b = self.lattice_of(&b);
            let t = f64::from(key.step) / f64::from(recipe.between + 1);
            let lattice = match (lattice_a, lattice_b) {
                (Some(la), Some(lb)) => {
                    let [a1, a2, a3] = la.vectors();
                    let [b1, b2, b3] = lb.vectors();
                    Lattice::new(a1.lerp(b1, t), a2.lerp(b2, t), a3.lerp(b3, t)).ok().or(Some(la))
                }
                (lattice, _) => lattice,
            };
            let positions = if recipe.unwrap {
                let end = self.unwrapped(key.frame + 1, &b)?;
                start.par_iter().zip(&end).map(|(p, q)| p.lerp(*q, t)).collect()
            } else if let (Some(la), Some(lb), Some(l)) = (lattice_a, lattice_b, lattice) {
                // In fractions, by the shortest way across the cell.
                let (ia, ib, m) = (la.matrix().inverse(), lb.matrix().inverse(), l.matrix());
                a.positions
                    .par_iter()
                    .zip(&b.positions)
                    .map(|(p, q)| {
                        let (fa, fb) = (ia * *p, ib * *q);
                        m * (fa + t * nearest(fb - fa, pbc))
                    })
                    .collect()
            } else {
                a.positions.par_iter().zip(&b.positions).map(|(p, q)| p.lerp(*q, t)).collect()
            };
            (positions, lattice)
        } else {
            (start, lattice_a)
        };
        // Near the reference, so kept bonds do not stretch across the cell.
        if let (Some(kept), Some(lattice), false) = (&self.kept, lattice, recipe.unwrap)
            && kept.generation == generation
            && recipe.keep_bonds
        {
            let (m, inverse) = (lattice.matrix(), lattice.matrix().inverse());
            positions
                .par_iter_mut()
                .zip(&kept.reference)
                .for_each(|(p, r)| *p = *r + shortest(m, inverse, pbc, *p - *r));
        } else if let Some(lattice) = lattice
            && let Some(sites) = self.sites(recipe)?
        {
            let (m, inverse) = (lattice.matrix(), lattice.matrix().inverse());
            positions.par_iter_mut().zip(sites.par_iter()).for_each(|(p, site)| {
                let cells = held(m, inverse * *p - *site, pbc);
                // Left as it is to the last digit where it need not move.
                if let Some(cells) = cells.filter(|c| *c != DVec3::ZERO) {
                    *p -= m * cells;
                }
            });
        }
        Ok(((positions, lattice), Stamp { step: a.step, energy: a.energy }))
    }

    /// The first frame's atoms in fractions of its cell, if `recipe` holds
    /// atoms near them.
    fn sites(&mut self, recipe: &Recipe) -> Result<Option<Arc<Vec<DVec3>>>, String> {
        if !recipe.hold || recipe.unwrap || self.trajectory.first.pbc == [false; 3] {
            return Ok(None);
        }
        if self.sites.is_none() {
            let first = self.frame(0)?;
            let Some(lattice) = self.lattice_of(&first) else { return Ok(None) };
            let inverse = lattice.matrix().inverse();
            self.sites = Some(Arc::new(first.positions.par_iter().map(|p| inverse * *p).collect()));
        }
        Ok(self.sites.clone())
    }

    fn frame_count(&self) -> usize {
        self.trajectory.frame_count()
    }

    fn prepare(
        &mut self,
        key: FrameKey,
        recipe: &Recipe,
        generation: u64,
        trail: (&[u32], u32, u64),
    ) -> Result<Prepared, String> {
        let started = Instant::now();
        let ((positions, lattice), stamp) = self.placed(key, recipe, generation)?;
        let columns = self.frame(key.frame)?.columns.clone();
        let mut structure =
            self.trajectory.structure(&Frame { positions, lattice, columns, ..Frame::default() });
        if recipe.unwrap {
            // Atoms are drawn where they are, not folded into the cell.
            structure.pbc = [false; 3];
        }
        let kept = self.kept.as_ref().filter(|k| recipe.keep_bonds && k.generation == generation);
        let translations = lattice.map_or([DVec3::ZERO; 3], |l| l.vectors());
        let place = |positions: &[DVec3], atom: u32, image: [i16; 3]| {
            let [x, y, z] = image.map(f64::from);
            positions[atom as usize]
                + x * translations[0]
                + y * translations[1]
                + z * translations[2]
        };
        let drawing = match kept {
            Some(kept) => {
                let positions = structure.atoms.positions();
                Drawing::Moved(
                    kept.spheres
                        .par_iter()
                        .map(|&(atom, image)| place(positions, atom, image))
                        .collect(),
                )
            }
            None => {
                let sites = self.sites(recipe)?;
                // A mode keeps the bonds of the cell at rest, whatever the
                // frame drawn first.
                let rest = (recipe.keep_bonds && self.trajectory.format == TrajectoryFormat::Mode)
                    .then_some(&self.trajectory.first);
                // Copies at the cell's faces go by the first frame for the
                // atoms still near it, so they do not come and go.
                let sites = match (rest, lattice, sites) {
                    (None, Some(lattice), Some(sites)) => {
                        let (m, inverse) = (lattice.matrix(), lattice.matrix().inverse());
                        let positions = structure.atoms.positions();
                        let of = |(p, site): (&DVec3, &DVec3)| {
                            let f = inverse * *p;
                            if held(m, f - *site, structure.pbc).is_some() { *site } else { f }
                        };
                        Some(positions.par_iter().zip(sites.par_iter()).map(of).collect::<Vec<_>>())
                    }
                    _ => None,
                };
                let mut built = scene::build_from_sites(
                    rest.unwrap_or(&structure),
                    None,
                    recipe.bond_settings.clone(),
                    recipe.options,
                    sites.as_deref(),
                );
                if rest.is_some() {
                    let positions = structure.atoms.positions();
                    built
                        .display
                        .spheres
                        .par_iter_mut()
                        .for_each(|s| s.position = place(positions, s.atom, s.image));
                }
                if recipe.keep_bonds {
                    self.kept = Some(Kept {
                        generation,
                        spheres: built.display.spheres.iter().map(|s| (s.atom, s.image)).collect(),
                        reference: rest.unwrap_or(&structure).atoms.positions().to_vec(),
                    });
                }
                Drawing::Built(Box::new(built))
            }
        };
        let trails = self.trails(key, structure.atoms.positions(), trail)?;
        Ok(Prepared {
            key,
            generation,
            structure: Arc::new(structure),
            drawing,
            stamp,
            trails,
            millis: started.elapsed().as_secs_f64() * 1e3,
        })
    }

    /// The trails of the tracked atoms at `key`, whose atoms are drawn at
    /// `current`: each step back is the shortest displacement between two
    /// frames, so the trails run on across the cell's faces.
    fn trails(
        &mut self,
        key: FrameKey,
        current: &[DVec3],
        (tracked, length, version): (&[u32], u32, u64),
    ) -> Result<Trails, String> {
        if tracked.is_empty() || length == 0 {
            return Ok(Trails { version, atoms: Vec::new() });
        }
        if self.tracked_at.0 != version {
            self.tracked_at = (version, HashMap::new());
        }
        let first = key.frame.saturating_sub(length as usize);
        // Only the frames of this trail stay.
        self.tracked_at.1.retain(|&j, _| j >= first && j <= key.frame + 1);
        for j in first..=key.frame {
            if !self.tracked_at.1.contains_key(&j) {
                let frame = self.frame(j)?;
                let positions = tracked.iter().map(|&a| frame.positions[a as usize]).collect();
                let lattice = self.lattice_of(&frame);
                self.tracked_at.1.insert(j, (positions, lattice));
            }
        }
        let pbc = self.trajectory.first.pbc;
        let at = &self.tracked_at.1;
        let step = |lattice: Option<Lattice>, d: DVec3| match lattice {
            Some(l) => shortest(l.matrix(), l.matrix().inverse(), pbc, d),
            None => d,
        };
        let atoms = tracked
            .iter()
            .enumerate()
            .map(|(i, &atom)| {
                let now = current[atom as usize];
                let (positions, lattice) = &at[&key.frame];
                // Where the atom was at the frame itself, then before it.
                let mut q = now - step(*lattice, now - positions[i]);
                let mut points = vec![Vec3::ZERO];
                if key.step > 0 {
                    points.push((q - now).as_vec3());
                }
                for j in (first..key.frame).rev() {
                    let (later, lattice) = &at[&(j + 1)];
                    let (earlier, _) = &at[&j];
                    q -= step(*lattice, later[i] - earlier[i]);
                    points.push((q - now).as_vec3());
                }
                (atom, points)
            })
            .collect();
        Ok(Trails { version, atoms })
    }

    /// Unwrapped positions of frame `k`.
    fn unwrapped(&mut self, k: usize, frame: &Frame) -> Result<Vec<DVec3>, String> {
        let Some(lattice) = self.lattice_of(frame) else { return Ok(frame.positions.clone()) };
        let images = match &frame.images {
            Some(images) => Arc::new(images.clone()),
            None => self.images_at(k)?,
        };
        let m = lattice.matrix();
        Ok(frame
            .positions
            .par_iter()
            .zip(images.par_iter())
            .map(|(p, n)| *p + m * DVec3::new(f64::from(n[0]), f64::from(n[1]), f64::from(n[2])))
            .collect())
    }

    /// Picks the checkpoint spacing so they fit their memory.
    fn choose_spacing(&mut self) {
        if self.unwrapper.every != 0 {
            return;
        }
        let t = &self.trajectory;
        let found = t.frame_count().max(1);
        let frames = if t.is_indexed() {
            found
        } else {
            let read = t.indexed_bytes().max(1);
            (t.byte_len() as f64 / read as f64 * found as f64).ceil() as usize
        };
        let bytes = frames.saturating_mul(t.atom_count().max(1)).saturating_mul(12);
        self.unwrapper.every = bytes.div_ceil(CHECKPOINT_BYTES).max(1);
        self.unwrapper.checkpoints = vec![Arc::new(vec![[0; 3]; t.atom_count()])];
    }

    /// The cells each atom has crossed by frame `k`.
    fn images_at(&mut self, k: usize) -> Result<Arc<Vec<[i32; 3]>>, String> {
        self.choose_spacing();
        let every = self.unwrapper.every;
        let checkpoint = (k / every).min(self.unwrapper.checkpoints.len() - 1);
        let mut start = Cursor {
            frame: checkpoint * every,
            positions: self.frame(checkpoint * every)?,
            images: self.unwrapper.checkpoints[checkpoint].clone(),
        };
        for cursor in [&self.unwrapper.playback, &self.unwrapper.pass].into_iter().flatten() {
            if cursor.frame <= k && cursor.frame > start.frame {
                start = cursor.clone();
            }
        }
        let mut cursor = start;
        while cursor.frame < k {
            cursor = self.advance(&cursor)?;
        }
        let images = cursor.images.clone();
        self.unwrapper.playback = Some(cursor);
        Ok(images)
    }

    /// One frame on from `cursor`, keeping a checkpoint where one is due.
    fn advance(&mut self, cursor: &Cursor) -> Result<Cursor, String> {
        let next = cursor.frame + 1;
        let frame = self.frame(next)?;
        let pbc = self.trajectory.first.pbc;
        let (before, after) = (self.lattice_of(&cursor.positions), self.lattice_of(&frame));
        let images = match (before, after) {
            (Some(la), Some(lb)) => {
                let (ia, ib) = (la.matrix().inverse(), lb.matrix().inverse());
                cursor
                    .positions
                    .positions
                    .par_iter()
                    .zip(&frame.positions)
                    .zip(cursor.images.par_iter())
                    .map(|((p, q), n)| {
                        let d = ib * *q - ia * *p;
                        let mut out = *n;
                        for axis in 0..3 {
                            if pbc[axis] {
                                out[axis] -= d[axis].round() as i32;
                            }
                        }
                        out
                    })
                    .collect()
            }
            _ => cursor.images.as_ref().clone(),
        };
        let images = Arc::new(images);
        let every = self.unwrapper.every;
        if next.is_multiple_of(every) && next / every == self.unwrapper.checkpoints.len() {
            self.unwrapper.checkpoints.push(images.clone());
        }
        Ok(Cursor { frame: next, positions: frame, images })
    }

    /// Whether the background pass has checkpoints left to find.
    fn pass_open(&self) -> bool {
        if self.images_given != Some(false) || self.unwrapper.every == usize::MAX {
            return false;
        }
        if self.trajectory.first.lattice.is_none() {
            return false;
        }
        let reached = self.unwrapper.pass.as_ref().map_or(0, |c| c.frame);
        let known = self.unwrapper.checkpoints.len().saturating_sub(1) * self.unwrapper.every;
        reached.max(known) + 1 < self.frame_count()
    }

    /// The background pass walks one frame on.
    fn pass_step(&mut self) -> Result<(), String> {
        self.choose_spacing();
        let cursor = match self.unwrapper.pass.take() {
            Some(cursor) => cursor,
            None => {
                let last = self.unwrapper.checkpoints.len() - 1;
                let frame = last * self.unwrapper.every;
                Cursor {
                    frame,
                    positions: self.frame(frame)?,
                    images: self.unwrapper.checkpoints[last].clone(),
                }
            }
        };
        self.unwrapper.pass = Some(self.advance(&cursor)?);
        Ok(())
    }
}

/// `d` (fractions) moved by whole cells to lie within half a cell, along
/// periodic axes.
fn nearest(mut d: DVec3, pbc: [bool; 3]) -> DVec3 {
    for axis in 0..3 {
        if pbc[axis] {
            d[axis] -= d[axis].round();
        }
    }
    d
}

/// The shortest of the Cartesian displacement `d` and its translations by
/// the cell (`m` and its `inverse`), along periodic axes.
fn shortest(m: DMat3, inverse: DMat3, pbc: [bool; 3], d: DVec3) -> DVec3 {
    m * nearest(inverse * d, pbc)
}

/// Atoms within this distance (Å) of where the first frame has them are drawn
/// with the copies they have there: more than atoms of a solid vibrate, less
/// than most jumps to a neighbouring site.
const HOLD_DISTANCE: f64 = 2.0;

/// The same as a part of the cell's edges, so that small cells do not hold
/// atoms halfway across.
const HOLD_FRACTION: f64 = 0.25;

/// Whether an atom `d` (fractions of the cell `m`) from its site is held
/// there: if so, the whole cells to take from it to come near the site.
fn held(m: DMat3, d: DVec3, pbc: [bool; 3]) -> Option<DVec3> {
    let near = nearest(d, pbc);
    let close = (0..3).all(|axis| !pbc[axis] || near[axis].abs() <= HOLD_FRACTION)
        && (m * near).length_squared() <= HOLD_DISTANCE * HOLD_DISTANCE;
    close.then(|| DVec3::from([0, 1, 2].map(|i| if pbc[i] { d[i].round() } else { 0.0 })))
}

/// What comes after a frame in the playing direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    Key(FrameKey, bool),
    /// The last frame found so far; more are being looked for.
    Wait,
    End,
}

/// The playback of one trajectory: what is shown and what is wanted next.
pub struct Playback {
    pub trajectory: Arc<Trajectory>,
    pub settings: PlaybackSettings,
    pub shown: FrameKey,
    /// The run's step and energy at the frame shown, if the file says.
    pub shown_stamp: Stamp,
    pub playing: bool,
    forward: bool,
    due: Option<Instant>,
    /// A frame to show as soon as it is ready (a seek, or a new drawing).
    target: Option<FrameKey>,
    worker: Worker,
    cancel: Arc<AtomicBool>,
    index_error: Arc<Mutex<Option<String>>>,
    ready: BTreeMap<FrameKey, Prepared>,
    asked: Vec<Want>,
    recipe: Recipe,
    generation: u64,
    /// The generation whose full drawing the scene shows; moved frames
    /// apply only to it.
    drawn: Option<u64>,
    /// The selected atoms, whose trails are drawn while trails are on.
    watched: Vec<u32>,
    /// The atoms and trail length the worker follows.
    tracked: (Vec<u32>, u32),
    pub trails: Trails,
    trail_version: u64,
    trails_wanted: bool,
    trails_changed: bool,
    /// Milliseconds the worker took for recent frames, smoothed.
    pub prepare_ms: f64,
    shown_at: VecDeque<Instant>,
    /// Why playback stopped, if a frame could not be read.
    pub error: Option<String>,
    /// A frame to seek once the index finds it.
    pending: Option<usize>,
}

impl std::fmt::Debug for Playback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Playback")
            .field("path", &self.trajectory.path)
            .field("shown", &self.shown)
            .field("playing", &self.playing)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl Playback {
    /// Starts finding the trajectory's frames and a worker to prepare
    /// them; frame 0 is shown, or the step a calculation opens at.
    pub fn start(
        trajectory: Arc<Trajectory>,
        mut settings: PlaybackSettings,
        bonds: &BondSettings,
        options: DisplayOptions,
    ) -> std::io::Result<Self> {
        settings.dt_fs = settings.dt_for(&trajectory);
        let cancel = Arc::new(AtomicBool::new(false));
        let index_error = Arc::new(Mutex::new(None));
        if !trajectory.is_indexed() {
            let (theirs, stop, error) = (trajectory.clone(), cancel.clone(), index_error.clone());
            std::thread::Builder::new().name("mergen3d-index".into()).spawn(move || {
                let started = Instant::now();
                match theirs.index(&stop) {
                    Ok(()) if theirs.is_indexed() => tracing::info!(
                        "indexed {} frames of {} in {:.0} ms",
                        theirs.frame_count(),
                        theirs.path.display(),
                        started.elapsed().as_secs_f64() * 1e3
                    ),
                    Ok(()) => {}
                    Err(e) => {
                        *error.lock().unwrap_or_else(PoisonError::into_inner) = Some(e.to_string());
                    }
                }
            })?;
        }
        let recipe = Recipe::new(&settings, bonds, options);
        let worker = Worker::start(trajectory.clone(), recipe.clone())?;
        let opening = trajectory.calculation.as_ref().map_or(0, |c| c.opening_step());
        let mut playback = Self {
            trajectory,
            settings,
            shown: FrameKey::default(),
            shown_stamp: Stamp::default(),
            playing: false,
            forward: true,
            due: None,
            target: None,
            worker,
            cancel,
            index_error,
            ready: BTreeMap::new(),
            asked: Vec::new(),
            recipe,
            generation: 0,
            drawn: None,
            watched: Vec::new(),
            tracked: (Vec::new(), 0),
            trails: Trails::default(),
            trail_version: 0,
            trails_wanted: false,
            trails_changed: false,
            prepare_ms: 0.0,
            shown_at: VecDeque::new(),
            error: None,
            pending: None,
        };
        playback.opened_at(opening);
        Ok(playback)
    }

    /// Says that the scene shows step `i` of a calculation already.
    pub fn opened_at(&mut self, i: usize) {
        if let Some(step) = self.trajectory.calculation.as_ref().and_then(|c| c.steps.get(i)) {
            self.shown = FrameKey::frame(i);
            self.shown_stamp = Stamp { step: None, energy: step.energy };
        }
    }

    pub fn frame_count(&self) -> usize {
        self.trajectory.frame_count()
    }

    pub fn is_indexed(&self) -> bool {
        self.trajectory.is_indexed()
    }

    /// Why finding frames stopped early, if it did.
    pub fn index_note(&self) -> Option<String> {
        let error = self.index_error.lock().unwrap_or_else(PoisonError::into_inner).clone();
        error.or_else(|| self.trajectory.stopped())
    }

    /// Frames shown per second lately.
    pub fn shown_fps(&self) -> Option<f64> {
        let (first, last) = (self.shown_at.front()?, self.shown_at.back()?);
        let seconds = last.duration_since(*first).as_secs_f64();
        (self.shown_at.len() > 2 && seconds > 0.0)
            .then(|| (self.shown_at.len() - 1) as f64 / seconds)
    }

    /// The time at the frame shown, in fs, when a time step is set.
    pub fn time_fs(&self) -> Option<f64> {
        (self.settings.dt_fs > 0.0).then(|| {
            let base = self.shown_stamp.step.map_or(self.shown.frame as f64, |s| s as f64);
            base * self.settings.dt_fs
        })
    }

    /// Shows `frame` (from 0) once it is ready.
    pub fn seek(&mut self, frame: usize) {
        let last = self.frame_count().saturating_sub(1);
        self.target = Some(FrameKey::frame(frame.min(last)));
        self.due = None;
        self.pending = None;
    }

    /// Shows `key` (a frame or a step after it) once it is ready.
    pub fn seek_key(&mut self, key: FrameKey) {
        let last = self.frame_count().saturating_sub(1);
        let frame = key.frame.min(last);
        let step = if frame < last { key.step.min(self.recipe.between) } else { 0 };
        self.target = Some(FrameKey { frame, step });
        self.due = None;
        self.pending = None;
    }

    /// Whether `key` is shown and nothing else is on its way.
    pub fn showing(&self, key: FrameKey) -> bool {
        self.shown == key && self.target.is_none()
    }

    /// Whether a frame sought is still on its way.
    pub fn seeking(&self) -> bool {
        self.target.is_some() || self.pending.is_some()
    }

    /// Steps drawn between neighbouring frames.
    pub fn between(&self) -> u32 {
        self.recipe.between
    }

    /// Seeks `frame` now if it is found, else once the index finds it (or
    /// the last frame, if there are fewer).
    pub fn seek_when_found(&mut self, frame: usize) {
        if frame < self.frame_count() || !self.indexing() {
            self.seek(frame);
        } else {
            self.pending = Some(frame);
        }
    }

    /// Pauses and moves `by` frames.
    pub fn step(&mut self, by: i64) {
        self.playing = false;
        let frame = self.shown.frame as i64 + by;
        let last = self.frame_count().saturating_sub(1) as i64;
        self.seek(frame.clamp(0, last) as usize);
    }

    pub fn play(&mut self, now: Instant) {
        let at_end = self.shown.frame + 1 >= self.frame_count() && self.is_indexed();
        if self.settings.repeat == Repeat::Once && at_end {
            self.seek(0);
        }
        self.playing = true;
        self.due = Some(now);
        self.shown_at.clear();
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.due = None;
    }

    pub fn toggle(&mut self, now: Instant) {
        if self.playing { self.pause() } else { self.play(now) }
    }

    /// Takes new settings: those that shape frames prepare them again.
    pub fn set_settings(
        &mut self,
        settings: PlaybackSettings,
        bonds: &BondSettings,
        options: DisplayOptions,
    ) {
        self.settings = settings;
        self.set_recipe(Recipe::new(&self.settings, bonds, options));
        self.retrack();
    }

    /// Takes new playback settings, the bonds and boundary kept.
    pub fn set_playback(&mut self, settings: PlaybackSettings) {
        let (bonds, options) = (self.recipe.bond_settings.clone(), self.recipe.options);
        self.set_settings(settings, &bonds, options);
    }

    fn set_recipe(&mut self, recipe: Recipe) {
        if recipe == self.recipe {
            return;
        }
        if recipe.between != self.recipe.between {
            self.shown.step = self.shown.step.min(recipe.between);
        }
        self.recipe = recipe.clone();
        self.generation = self.worker.set_recipe(recipe);
        self.ready.clear();
        self.asked.clear();
        self.drawn = None;
        self.target = Some(self.shown);
    }

    /// Draws the shown frame again, in a new generation.
    pub fn redraw(&mut self) {
        self.generation = self.worker.set_recipe(self.recipe.clone());
        self.ready.clear();
        self.asked.clear();
        self.drawn = None;
        self.target = Some(self.shown);
    }

    /// Draws trails for `atoms` (the selected ones) while trails are on.
    pub fn track(&mut self, mut atoms: Vec<u32>) {
        atoms.truncate(MAX_TRAILS);
        self.watched = atoms;
        self.retrack();
    }

    /// Has the worker follow the selected atoms if trails are on, else none.
    fn retrack(&mut self) {
        let length = if self.settings.trails { self.settings.trail_length } else { 0 };
        let atoms = if length == 0 { Vec::new() } else { self.watched.clone() };
        if (&atoms, length) == (&self.tracked.0, self.tracked.1) {
            return;
        }
        self.tracked = (atoms.clone(), length);
        let empty = atoms.is_empty();
        self.trail_version = self.worker.track(atoms, length);
        if empty {
            self.trails = Trails { version: self.trail_version, atoms: Vec::new() };
            self.trails_changed = true;
        } else {
            self.trails_wanted = true;
            self.asked.clear();
        }
    }

    /// Whether the trails changed since last asked.
    pub fn take_trails_changed(&mut self) -> bool {
        std::mem::take(&mut self.trails_changed)
    }

    /// Frames prepared ahead: as many as fit their memory.
    fn ahead(&self) -> usize {
        let atoms = self.trajectory.atom_count().max(1);
        let each = atoms * if self.recipe.keep_bonds { 64 } else { 400 };
        (AHEAD_BYTES / each).clamp(1, 16)
    }

    fn next(&self, key: FrameKey, forward: bool) -> Next {
        let count = self.frame_count();
        let between = self.recipe.between;
        if count <= 1 {
            return if self.is_indexed() { Next::End } else { Next::Wait };
        }
        if forward {
            if key.frame + 1 < count {
                return Next::Key(
                    if key.step < between {
                        FrameKey { frame: key.frame, step: key.step + 1 }
                    } else {
                        FrameKey::frame(key.frame + 1)
                    },
                    true,
                );
            }
            if !self.is_indexed() {
                return Next::Wait;
            }
            match self.settings.repeat {
                Repeat::Loop => Next::Key(FrameKey::frame(0), true),
                Repeat::Once => Next::End,
                Repeat::Bounce => self.next(key, false),
            }
        } else {
            if key.step > 0 {
                return Next::Key(FrameKey { frame: key.frame, step: key.step - 1 }, false);
            }
            if key.frame > 0 {
                return Next::Key(FrameKey { frame: key.frame - 1, step: between }, false);
            }
            match self.settings.repeat {
                Repeat::Loop => Next::Key(FrameKey::frame(count - 1), false),
                Repeat::Once => Next::End,
                Repeat::Bounce => self.next(key, true),
            }
        }
    }

    /// Takes what the worker finished; returns a frame to show now, if one
    /// is due and ready.
    pub fn tick(&mut self, now: Instant) -> Option<Prepared> {
        if let Some(frame) = self.pending
            && (frame < self.frame_count() || !self.indexing())
        {
            self.seek(frame);
        }
        while let Ok(ready) = self.worker.results.try_recv() {
            match ready {
                Ready::Frame(prepared) if prepared.generation == self.generation => {
                    self.ready.insert(prepared.key, prepared);
                }
                Ready::Frame(_) => {}
                Ready::Trails(key, trails) => {
                    if trails.version == self.trail_version && key == self.shown {
                        self.trails = trails;
                        self.trails_changed = true;
                    }
                }
                Ready::Failed { generation, message } if generation == self.generation => {
                    tracing::warn!("trajectory: {message}");
                    self.error = Some(message);
                    self.playing = false;
                    self.target = None;
                }
                Ready::Failed { .. } => {}
            }
        }
        let shown = self.take_due(now);
        self.ask();
        shown
    }

    fn take_due(&mut self, now: Instant) -> Option<Prepared> {
        if let Some(target) = self.target {
            let prepared = self.ready.remove(&target)?;
            return self.accept(prepared, now);
        }
        if !self.playing || self.due.is_some_and(|due| now < due) {
            return None;
        }
        match self.next(self.shown, self.forward) {
            Next::Key(key, forward) => {
                let prepared = self.ready.remove(&key)?;
                self.forward = forward;
                let period = Duration::from_secs_f32(1.0 / self.settings.fps.max(0.01));
                // One period after the last frame was due; a late frame
                // does not hurry the next one.
                let next = self.due.unwrap_or(now) + period;
                self.due = Some(if next < now { now + period } else { next });
                self.accept(prepared, now)
            }
            Next::Wait => None,
            Next::End => {
                self.playing = false;
                None
            }
        }
    }

    fn accept(&mut self, prepared: Prepared, now: Instant) -> Option<Prepared> {
        match prepared.drawing {
            Drawing::Moved(_) if self.drawn != Some(prepared.generation) => {
                // Its drawing was never shown: draw this frame in full.
                let key = prepared.key;
                self.redraw();
                self.target = Some(key);
                return None;
            }
            Drawing::Moved(_) => {}
            Drawing::Built(_) => self.drawn = Some(prepared.generation),
        }
        if self.target == Some(prepared.key) {
            self.target = None;
        }
        self.shown = prepared.key;
        self.shown_stamp = prepared.stamp;
        self.prepare_ms = if self.prepare_ms == 0.0 {
            prepared.millis
        } else {
            0.8 * self.prepare_ms + 0.2 * prepared.millis
        };
        self.shown_at.push_back(now);
        while self.shown_at.len() > 30 {
            self.shown_at.pop_front();
        }
        if prepared.trails.version == self.trail_version {
            self.trails = prepared.trails.clone();
            self.trails_changed = true;
            self.trails_wanted = false;
        }
        self.error = None;
        Some(prepared)
    }

    /// Tells the worker what to prepare: the target or the next frames,
    /// and the trails of the frame shown if they are out of date. Frames
    /// prepared but no longer wanted are dropped.
    fn ask(&mut self) {
        let mut wanted = Vec::new();
        if self.trails_wanted && self.target.is_none() {
            wanted.push(Want::Trails(self.shown));
        }
        let mut keys = Vec::new();
        let (mut key, mut forward) = (self.shown, self.forward);
        if let Some(target) = self.target {
            keys.push(target);
            key = target;
        }
        if self.playing || self.target.is_some() {
            while keys.len() < self.ahead() {
                match self.next(key, forward) {
                    Next::Key(next, direction) if !keys.contains(&next) => {
                        keys.push(next);
                        (key, forward) = (next, direction);
                    }
                    _ => break,
                }
            }
        }
        self.ready.retain(|k, _| keys.contains(k));
        wanted.extend(keys.into_iter().filter(|k| !self.ready.contains_key(k)).map(Want::Frame));
        if wanted != self.asked {
            self.worker.want(&wanted);
            self.asked = wanted;
        }
    }

    /// When the window should next look at the playback: a frame due, or
    /// results awaited.
    pub fn wake_at(&self, now: Instant) -> Option<Instant> {
        let waiting = self.target.is_some() || self.trails_wanted;
        if waiting || (self.playing && self.due.is_none_or(|due| due <= now)) {
            return Some(now + POLL);
        }
        if self.playing { self.due } else { None }
    }

    /// Whether frames are still being looked for.
    pub fn indexing(&self) -> bool {
        !self.is_indexed() && self.index_note().is_none()
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::{Element, LatticeParameters};
    use mergen3d_io::ReadOptions;
    use mergen3d_io::xdatcar::XdatcarWriter;

    /// An XDATCAR of one atom crossing the cell along x, 0.3 per frame.
    fn crossing(frames: usize) -> (tempdir::Dir, Arc<Trajectory>) {
        let dir = tempdir::Dir::new("crossing");
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(10.0)).unwrap();
        let mut structure = Structure::crystal("crossing", lattice);
        let site = structure.element_site(Element::from_symbol("Ar").unwrap());
        structure.push_atom(DVec3::new(1.0, 5.0, 5.0), site);
        let site = structure.element_site(Element::from_symbol("Ne").unwrap());
        structure.push_atom(DVec3::new(5.0, 5.0, 5.0), site);
        let path = dir.path.join("XDATCAR");
        let file = std::fs::File::create(&path).unwrap();
        let mut writer = XdatcarWriter::new(&structure, false, file).unwrap();
        for k in 0..frames {
            let x = (1.0 + 3.0 * k as f64).rem_euclid(10.0);
            writer.frame(None, &[DVec3::new(x, 5.0, 5.0), DVec3::new(5.0, 5.0, 5.0)]).unwrap();
        }
        writer.finish().unwrap();
        let trajectory = Trajectory::open(&path, &ReadOptions::default()).unwrap();
        trajectory.index(&AtomicBool::new(false)).unwrap();
        (dir, Arc::new(trajectory))
    }

    mod tempdir {
        pub struct Dir {
            pub path: std::path::PathBuf,
        }
        impl Dir {
            pub fn new(name: &str) -> Self {
                let path = std::env::temp_dir().join(format!(
                    "mergen3d-playback-{name}-{}-{:?}",
                    std::process::id(),
                    std::thread::current().id()
                ));
                std::fs::create_dir_all(&path).unwrap();
                Self { path }
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.path);
            }
        }
    }

    #[test]
    fn ase_trajectories_open_and_save() {
        let (dir, xdatcar) = crossing(4);
        let traj = dir.path.join("crossing.traj");
        let done = std::sync::atomic::AtomicUsize::new(0);
        let format = TrajectoryOut::from_path(&traj).unwrap();
        assert_eq!(format, TrajectoryOut::Ase);
        let saved = save_trajectory(xdatcar.clone(), &traj, format, &[0, 1, 2, 3], false, &done);
        assert_eq!(saved.unwrap(), 4);
        let Opened::Trajectory(scene, again) = open_path(&traj, &ReadOptions::default()).unwrap()
        else {
            panic!("a .traj of four frames is a trajectory");
        };
        assert_eq!(scene.info.name, "crossing.traj");
        again.index(&AtomicBool::new(false)).unwrap();
        assert_eq!(again.frame_count(), 4);
        for k in 0..4 {
            assert_eq!(again.frame(k).unwrap().positions, xdatcar.frame(k).unwrap().positions);
        }
        // One frame is a structure, kept by projects as a record.
        let one = dir.path.join("one.traj");
        save_trajectory(xdatcar, &one, TrajectoryOut::Ase, &[2], false, &done).unwrap();
        let Opened::Structures(scenes) = open_path(&one, &ReadOptions::default()).unwrap() else {
            panic!("a .traj of one frame is a structure");
        };
        assert_eq!(scenes.len(), 1);
        assert!(scenes[0].from_trajectory);
        assert_eq!(scenes[0].structure.atoms.positions()[0].x, 7.0);
    }

    #[test]
    fn frame_energies_reach_the_strip_and_saved_files() {
        let dir = tempdir::Dir::new("energies");
        let path = dir.path.join("md.extxyz");
        let frame = |e: f64, x: f64| {
            format!(
                "2\nLattice=\"6 0 0 0 6 0 0 0 6\" Properties=species:S:1:pos:R:3 energy={e} pbc=\"T T T\"\nAr {x} 1 1\nAr 3 3 3\n"
            )
        };
        let text: String =
            (0..3).map(|k| frame(-1.5 - 0.25 * f64::from(k), 1.0 + 0.1 * f64::from(k))).collect();
        std::fs::write(&path, text).unwrap();
        let Opened::Trajectory(_, trajectory) = open_path(&path, &ReadOptions::default()).unwrap()
        else {
            panic!("three frames are a trajectory");
        };
        trajectory.index(&AtomicBool::new(false)).unwrap();
        let mut preparer = Preparer::new(trajectory.clone());
        let r = recipe(false, 0, false);
        let (_, stamp) = preparer.placed(FrameKey::frame(2), &r, 0).unwrap();
        assert_eq!(stamp, Stamp { step: None, energy: Some(-2.0) });
        // Each frame keeps its own energy (the first frame's info used to
        // give every frame its energy).
        let out = dir.path.join("again.extxyz");
        let done = std::sync::atomic::AtomicUsize::new(0);
        save_trajectory(trajectory.clone(), &out, TrajectoryOut::ExtXyz, &[0, 1, 2], false, &done)
            .unwrap();
        let again = Trajectory::open(&out, &ReadOptions::default()).unwrap();
        again.index(&AtomicBool::new(false)).unwrap();
        let energies: Vec<Option<f64>> = (0..3).map(|k| again.frame(k).unwrap().energy).collect();
        assert_eq!(energies, [Some(-1.5), Some(-1.75), Some(-2.0)]);
        let traj = dir.path.join("again.traj");
        save_trajectory(trajectory, &traj, TrajectoryOut::Ase, &[1, 2], false, &done).unwrap();
        let again = Trajectory::open(&traj, &ReadOptions::default()).unwrap();
        again.index(&AtomicBool::new(false)).unwrap();
        let energies: Vec<Option<f64>> = (0..2).map(|k| again.frame(k).unwrap().energy).collect();
        assert_eq!(energies, [Some(-1.75), Some(-2.0)]);
    }

    #[test]
    fn the_files_time_step_is_taken_when_none_is_set() {
        let (_dir, xdatcar) = crossing(3);
        let mut trajectory = Arc::into_inner(xdatcar).unwrap();
        let settings = PlaybackSettings::default();
        assert_eq!(settings.dt_for(&trajectory), 0.0);
        trajectory.time_step_fs = Some(2.0);
        assert_eq!(settings.dt_for(&trajectory), 2.0);
        let set = PlaybackSettings { dt_fs: 0.5, ..PlaybackSettings::default() };
        assert_eq!(set.dt_for(&trajectory), 0.5);
        let playback = Playback::start(
            Arc::new(trajectory),
            settings,
            &BondSettings::default(),
            DisplayOptions::default(),
        )
        .unwrap();
        assert_eq!(playback.settings.dt_fs, 2.0);
    }

    fn recipe(unwrap: bool, between: u32, keep_bonds: bool) -> Recipe {
        Recipe {
            between,
            unwrap,
            keep_bonds,
            hold: true,
            bond_settings: BondSettings::default(),
            options: DisplayOptions::default(),
        }
    }

    /// Frames of a 10 Å cell with one Ar atom at `xs`, at y = z = 5.
    fn one_atom(name: &str, xs: &[f64]) -> (tempdir::Dir, Arc<Trajectory>) {
        let dir = tempdir::Dir::new(name);
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(10.0)).unwrap();
        let mut structure = Structure::crystal(name, lattice);
        let site = structure.element_site(Element::from_symbol("Ar").unwrap());
        structure.push_atom(DVec3::new(xs[0], 5.0, 5.0), site);
        let path = dir.path.join("XDATCAR");
        let file = std::fs::File::create(&path).unwrap();
        let mut writer = XdatcarWriter::new(&structure, false, file).unwrap();
        for &x in xs {
            writer.frame(None, &[DVec3::new(x, 5.0, 5.0)]).unwrap();
        }
        writer.finish().unwrap();
        let trajectory = Trajectory::open(&path, &ReadOptions::default()).unwrap();
        trajectory.index(&AtomicBool::new(false)).unwrap();
        (dir, Arc::new(trajectory))
    }

    /// Where frame `k` of `preparer` draws its spheres along x.
    fn drawn_at(preparer: &mut Preparer, k: usize, r: &Recipe) -> Vec<f64> {
        let prepared = preparer.prepare(FrameKey::frame(k), r, k as u64, (&[], 0, 0)).unwrap();
        let Drawing::Built(built) = prepared.drawing else { panic!("expected a drawing") };
        let mut xs: Vec<f64> = built.display.spheres.iter().map(|s| s.position.x).collect();
        xs.sort_by(f64::total_cmp);
        xs
    }

    #[test]
    fn atoms_on_a_face_stay_drawn_on_both_sides() {
        // On the face, in, out (folded back by the file), then gone for good.
        let (_dir, trajectory) = one_atom("face", &[0.0, 0.3, 9.6, 1.9, 2.2, 7.7]);
        let mut preparer = Preparer::new(trajectory.clone());
        let near = |xs: &[f64], want: &[f64]| {
            assert_eq!(xs.len(), want.len(), "{xs:?}, not {want:?}");
            assert!(xs.iter().zip(want).all(|(x, w)| (x - w).abs() < 1e-6), "{xs:?}, not {want:?}");
        };
        let r = recipe(false, 0, false);
        for (k, want) in [
            (0, &[0.0, 10.0][..]),
            (1, &[0.3, 10.3]),
            (2, &[-0.4, 9.6]),
            (3, &[1.9, 11.9]),
            (4, &[2.2]),
            (5, &[7.7]),
            // The same whatever was shown before.
            (2, &[-0.4, 9.6]),
        ] {
            near(&drawn_at(&mut preparer, k, &r), want);
        }
        // Without holding, the copies come and go.
        let free = Recipe { hold: false, ..r.clone() };
        near(&drawn_at(&mut preparer, 1, &free), &[0.3]);
        near(&drawn_at(&mut preparer, 2, &free), &[9.6]);
        // Kept bonds begun at any frame have the copies too.
        let kept = recipe(false, 0, true);
        near(&drawn_at(&mut Preparer::new(trajectory), 2, &kept), &[-0.4, 9.6]);
    }

    #[test]
    fn atoms_inside_the_cell_cross_a_face_without_jumping() {
        let (_dir, trajectory) = one_atom("inside", &[0.2, 9.9, 0.1]);
        let mut preparer = Preparer::new(trajectory.clone());
        let r = recipe(false, 0, false);
        let xs: Vec<Vec<f64>> = (0..3).map(|k| drawn_at(&mut preparer, k, &r)).collect();
        for (x, want) in xs.iter().zip([0.2, -0.1, 0.1]) {
            assert!(x.len() == 1 && (x[0] - want).abs() < 1e-6, "{xs:?}");
        }
        // Saved again, the file's own places stay.
        let path = trajectory.path.with_file_name("again.xyz");
        let done = std::sync::atomic::AtomicUsize::new(0);
        save_trajectory(trajectory, &path, TrajectoryOut::ExtXyz, &[1], false, &done).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.lines().last().unwrap().contains("9.9"), "{text}");
    }

    #[test]
    fn small_cells_hold_atoms_less_far() {
        let cubic = |a: f64| DMat3::from_diagonal(DVec3::splat(a));
        let x = |x: f64| DVec3::new(x, 0.0, 0.0);
        // 1.2 Å in 3 and 10 Å cells, and across a face of the larger.
        assert_eq!(held(cubic(3.0), x(0.4), [true; 3]), None);
        assert_eq!(held(cubic(10.0), x(0.12), [true; 3]), Some(DVec3::ZERO));
        assert_eq!(held(cubic(10.0), x(0.88), [true; 3]), Some(x(1.0)));
        // Along an axis that does not repeat, nothing is folded.
        assert_eq!(held(cubic(10.0), x(0.88), [false, true, true]), None);
    }

    #[test]
    fn projects_open_the_trajectory_again() {
        let (dir, trajectory) = crossing(5);
        let mut scene = Scene::from_trajectory(&trajectory);
        let mut preparer = Preparer::new(trajectory.clone());
        let prepared =
            preparer.prepare(FrameKey::frame(3), &recipe(false, 0, false), 1, (&[], 0, 0)).unwrap();
        let Drawing::Built(built) = prepared.drawing else { panic!("expected a drawing") };
        scene.show_frame(prepared.structure, *built);
        let x = scene.structure.atoms.positions()[0].x;
        assert!((x - 0.0).abs() < 1e-6, "frame 4 has the atom at 10 = 0, not {x}");
        let settings = PlaybackSettings { fps: 24.0, unwrap: true, ..PlaybackSettings::default() };
        let saved = project::ProjectTrajectory {
            path: trajectory.path.clone(),
            frame: 3,
            settings: settings.clone(),
        };
        let project = project::Project {
            phases: vec![project::ProjectPhase::of(&scene, Default::default())],
            view: serde_json::json!({}),
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: Some(saved.clone()),
            modes: None,
        };
        let path = dir.path.join("run.mergen");
        assert!(project::write(&path, &project).unwrap().is_empty());
        // The trajectory stays where it is: the project keeps one frame.
        let entries = mergen3d_io::zip::read(&std::fs::read(&path).unwrap()).unwrap();
        assert!(entries.iter().all(|e| !e.name.contains("XDATCAR")));

        let mut opened = project::open(&path).unwrap();
        assert_eq!(opened.rest.trajectory.as_ref(), Some(&saved));
        let again = reopen(&mut opened, None, &ReadOptions::default()).unwrap();
        // Found in the background, as playback starts.
        again.index(&AtomicBool::new(false)).unwrap();
        assert_eq!(again.frame_count(), 5);
        assert!(opened.first.from_trajectory && opened.rest.notes.is_empty());

        // Without the trajectory, the frame saved is shown.
        std::fs::remove_file(&trajectory.path).unwrap();
        let mut opened = project::open(&path).unwrap();
        assert!(reopen(&mut opened, None, &ReadOptions::default()).is_none());
        assert!(opened.rest.notes[0].contains("frame 4 is shown as saved"));
        let x = opened.first.structure.atoms.positions()[0].x;
        assert!(x.abs() < 1e-6 || (x - 10.0).abs() < 1e-6, "{x}");
        assert_eq!(PlaybackSettings::from_json(&settings.to_json()), settings);
        assert_eq!(
            PlaybackSettings::from_json(&serde_json::json!({})),
            PlaybackSettings::default()
        );
    }

    #[test]
    fn unwrapping_follows_atoms_across_the_cell() {
        let (_dir, trajectory) = crossing(12);
        let mut preparer = Preparer::new(trajectory);
        let r = recipe(true, 0, false);
        // Frame 9 is 27 Å on: x = 28, not 8. A jump back and forth agrees.
        for k in [9, 3, 11, 9] {
            let ((positions, _), _) = preparer.placed(FrameKey::frame(k), &r, 0).unwrap();
            assert!((positions[0].x - (1.0 + 3.0 * k as f64)).abs() < 1e-6, "{k}: {positions:?}");
        }
        // The background pass fills checkpoints to the end.
        while preparer.pass_open() {
            preparer.pass_step().unwrap();
        }
        let ((positions, _), _) = preparer.placed(FrameKey::frame(11), &r, 0).unwrap();
        assert!((positions[0].x - 34.0).abs() < 1e-6);
        // Wrapped, it stays in the cell.
        let ((positions, _), _) =
            preparer.placed(FrameKey::frame(9), &recipe(false, 0, false), 0).unwrap();
        assert!((positions[0].x - 8.0).abs() < 1e-6);
    }

    #[test]
    fn steps_between_frames_take_the_short_way() {
        let (_dir, trajectory) = crossing(4);
        let mut preparer = Preparer::new(trajectory);
        // Frame 2 has x = 7, frame 3 x = 0 (10): halfway is 8.5, not 3.5.
        let r = recipe(false, 1, false);
        let ((positions, _), _) = preparer.placed(FrameKey { frame: 2, step: 1 }, &r, 0).unwrap();
        assert!((positions[0].x - 8.5).abs() < 1e-6, "{positions:?}");
        let ((positions, _), _) =
            preparer.placed(FrameKey { frame: 2, step: 1 }, &recipe(true, 1, false), 0).unwrap();
        assert!((positions[0].x - 8.5).abs() < 1e-6, "{positions:?}");
    }

    #[test]
    fn trails_run_on_across_the_cell() {
        let (_dir, trajectory) = crossing(6);
        let mut preparer = Preparer::new(trajectory);
        let r = recipe(false, 0, false);
        let key = FrameKey::frame(4);
        let ((positions, _), _) = preparer.placed(key, &r, 0).unwrap();
        let trails = preparer.trails(key, &positions, (&[0], 3, 1)).unwrap();
        assert_eq!(trails.atoms.len(), 1);
        let xs: Vec<f32> = trails.atoms[0].1.iter().map(|p| p.x).collect();
        assert_eq!(xs.len(), 4);
        for (i, x) in xs.iter().enumerate() {
            assert!((x + 3.0 * i as f32).abs() < 1e-4, "{xs:?}");
        }
    }

    #[test]
    fn kept_bonds_move_the_first_drawing() {
        let (_dir, trajectory) = crossing(5);
        let mut preparer = Preparer::new(trajectory);
        let r = recipe(false, 0, true);
        let none = (&[][..], 0, 0);
        let first = preparer.prepare(FrameKey::frame(0), &r, 7, none).unwrap();
        let Drawing::Built(built) = first.drawing else { panic!("the first frame is drawn") };
        let next = preparer.prepare(FrameKey::frame(2), &r, 7, none).unwrap();
        let Drawing::Moved(moved) = next.drawing else { panic!("later frames move") };
        assert_eq!(moved.len(), built.display.spheres.len());
        // The Ar atom is at 7 and drawn at -3: the image nearest where it
        // began (1), so kept bonds do not stretch across the cell.
        assert!((next.structure.atoms.positions()[0].x + 3.0).abs() < 1e-6);
        // A new generation draws in full again.
        let again = preparer.prepare(FrameKey::frame(3), &r, 8, none).unwrap();
        assert!(matches!(again.drawing, Drawing::Built(_)));
    }

    #[test]
    fn playback_steps_loop_and_bounce() {
        let (_dir, trajectory) = crossing(3);
        let settings = PlaybackSettings { between: 1, ..PlaybackSettings::default() };
        let mut playback = Playback::start(
            trajectory,
            settings.clone(),
            &BondSettings::default(),
            DisplayOptions::default(),
        )
        .unwrap();
        playback.recipe.between = 1;
        let walk = |playback: &Playback, mut key: FrameKey, mut forward: bool, n: usize| {
            let mut keys = Vec::new();
            for _ in 0..n {
                match playback.next(key, forward) {
                    Next::Key(next, direction) => {
                        keys.push((next.frame, next.step));
                        (key, forward) = (next, direction);
                    }
                    other => panic!("{other:?}"),
                }
            }
            keys
        };
        assert_eq!(
            walk(&playback, FrameKey::frame(0), true, 6),
            [(0, 1), (1, 0), (1, 1), (2, 0), (0, 0), (0, 1)]
        );
        playback.settings.repeat = Repeat::Bounce;
        assert_eq!(
            walk(&playback, FrameKey::frame(1), true, 5),
            [(1, 1), (2, 0), (1, 1), (1, 0), (0, 1)]
        );
        playback.settings.repeat = Repeat::Once;
        assert_eq!(playback.next(FrameKey::frame(2), true), Next::End);
    }

    #[test]
    fn playback_shows_what_the_worker_prepares() {
        let (_dir, trajectory) = crossing(4);
        let mut playback = Playback::start(
            trajectory,
            PlaybackSettings::default(),
            &BondSettings::default(),
            DisplayOptions::default(),
        )
        .unwrap();
        playback.seek(2);
        let started = Instant::now();
        let shown = loop {
            if let Some(prepared) = playback.tick(Instant::now()) {
                break prepared;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "frame 2 never came");
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!(shown.key, FrameKey::frame(2));
        assert_eq!(playback.shown, FrameKey::frame(2));
        assert!((shown.structure.atoms.positions()[0].x - 7.0).abs() < 1e-6);
    }

    #[test]
    fn trails_follow_atoms_selected_before_they_were_on() {
        let (_dir, trajectory) = crossing(4);
        let mut playback = Playback::start(
            trajectory,
            PlaybackSettings::default(),
            &BondSettings::default(),
            Default::default(),
        )
        .unwrap();
        playback.track(vec![0]);
        assert!(playback.tracked.0.is_empty(), "trails are off");
        let on = PlaybackSettings { trails: true, trail_length: 3, ..playback.settings.clone() };
        playback.set_playback(on);
        assert_eq!(playback.tracked, (vec![0], 3));
        let off = PlaybackSettings { trails: false, ..playback.settings.clone() };
        playback.set_playback(off);
        assert_eq!(playback.tracked, (Vec::new(), 0));
    }

    #[test]
    fn frames_follow_the_rate() {
        let (_dir, trajectory) = crossing(40);
        let settings = PlaybackSettings { fps: 20.0, ..PlaybackSettings::default() };
        let mut playback =
            Playback::start(trajectory, settings, &BondSettings::default(), Default::default())
                .unwrap();
        let start = Instant::now();
        playback.play(start);
        // A clock run by hand: frames are due every 50 ms, and come as
        // soon as the worker has them. It stands still until the first
        // frame is there, which a busy machine may take a while to prepare.
        let mut times = Vec::new();
        let mut clock = start;
        while times.len() < 6 {
            if let Some(prepared) = playback.tick(clock) {
                times.push((prepared.key.frame, clock - start));
            } else if times.is_empty() {
                assert!(start.elapsed() < Duration::from_secs(10), "the first frame never came");
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            assert!(clock - start < Duration::from_secs(5), "frames stopped: {times:?}");
            std::thread::sleep(Duration::from_millis(1));
            clock += Duration::from_millis(1);
        }
        for pair in times.windows(2) {
            let gap = pair[1].1 - pair[0].1;
            assert!(
                (Duration::from_millis(45)..=Duration::from_millis(55)).contains(&gap),
                "{times:?}"
            );
        }
    }
}
