//! MD: the shown tab's trajectory as a molecular-dynamics run (Phase 7e).
//! One background pass over the file reads the energies, the velocities and
//! where the atoms go; the curves against time, the mean squared
//! displacement and the mean radial distribution come from what it kept,
//! over the range of frames picked.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak, mpsc};

use glam::DVec3;
use mergen3d_analysis::dynamics::{
    self, BondKind, Directions, Fit, Lengths, Msd, MsdSettings, Spread, Start, Track, Unwrapper,
};
use mergen3d_analysis::{Rdf, RdfSettings};
use mergen3d_core::{Structure, build};
use mergen3d_io::{Trajectory, TrajectoryFormat, VelocityUnit};
use rayon::prelude::*;

use super::Palette;
use super::rdf::{RdfLook, default_partials};
use crate::cli::AnalysisArgs;
use crate::measure::{AtomImage, MeasureKind, Measurement};
use crate::plot::{self, Color, Layer, Mark, Plot};
use crate::scene::{self, BondSettings};

/// Memory the atoms' paths may take, and the most frames kept of them.
const TRACK_BYTES: usize = 512 << 20;
const TRACK_FRAMES: usize = 4000;
/// Most frames the mean radial distribution is taken over.
const RDF_FRAMES: usize = 1000;
/// Atoms decoded side by side at most.
const AHEAD_ATOMS: usize = 4 << 20;

/// What the view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// Curves against time.
    Time,
    Msd,
    /// The radial distribution averaged over the range.
    Rdf,
}

/// One of the plots against time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Panel {
    Energy,
    Total,
    Temperature,
    Bonds,
    Distances,
    Angles,
}

impl Panel {
    pub const ALL: [Self; 6] =
        [Self::Energy, Self::Total, Self::Temperature, Self::Bonds, Self::Distances, Self::Angles];

    pub fn name(self) -> &'static str {
        match self {
            Self::Energy => "Potential energy",
            Self::Total => "Total energy",
            Self::Temperature => "Temperature",
            Self::Bonds => "Bond lengths",
            Self::Distances => "Measured distances",
            Self::Angles => "Measured angles",
        }
    }

    fn axis(self) -> &'static str {
        match self {
            Self::Energy => "Potential energy (eV)",
            Self::Total => "Total energy (eV)",
            Self::Temperature => "Temperature (K)",
            Self::Bonds => "Bond lengths, mean and range (Å)",
            Self::Distances => "Distances (Å)",
            Self::Angles => "Angles (°)",
        }
    }

    /// Decimals and unit of its values.
    fn digits(self) -> (usize, &'static str) {
        match self {
            Self::Energy | Self::Total => (3, " eV"),
            Self::Temperature => (1, " K"),
            Self::Bonds | Self::Distances => (3, " Å"),
            Self::Angles => (1, "°"),
        }
    }

    /// Why a run has nothing for it.
    pub fn missing(self) -> &'static str {
        match self {
            Self::Energy => "The file gives no energies",
            Self::Total => "Needs energies and velocities in the file",
            Self::Temperature => "The file gives no velocities or temperatures",
            Self::Bonds => "The first frame has no bonds",
            Self::Distances => "Measure a distance in the 3D view (D)",
            Self::Angles => "Measure an angle or a dihedral in the 3D view (A)",
        }
    }
}

/// What one pass over the file keeps.
#[derive(Debug)]
pub struct Run {
    pub steps: Vec<Option<i64>>,
    /// eV, one per frame, when every frame has one.
    pub energy: Option<Vec<f64>>,
    /// ½ Σ m v² in u times the file's velocity unit squared.
    kinetic: Option<Vec<f64>>,
    /// K, where the file gives the temperature and not the velocities.
    given_temperature: Option<Vec<f64>>,
    /// The unit of the velocities, when the file says it.
    pub unit: Option<VelocityUnit>,
    /// The unit taken when it does not.
    default_unit: VelocityUnit,
    pub freedoms: usize,
    pub bonds: Vec<(BondKind, Vec<Lengths>)>,
    pub track: Track,
    /// Frames between those of `track`.
    pub stride: usize,
    pub millis: f64,
}

/// Reads the run of `trajectory`, whose frames must all be found; counts
/// the frames done in `done`. `None` once `cancel` is set.
pub fn read_run(
    trajectory: &Trajectory,
    bonds: &BondSettings,
    done: &AtomicUsize,
    cancel: &AtomicBool,
) -> Result<Option<Run>, String> {
    let started = std::time::Instant::now();
    let first = &trajectory.first;
    let (atoms, frames) = (trajectory.atom_count(), trajectory.frame_count());
    let elements = first.atoms.elements().to_vec();
    let found = scene::find_scene_bonds(first, bonds);
    let kinds =
        BondKind::group(&elements, found.iter().map(|b| (b.a, b.b, b.image.map(i32::from))));
    let mut lengths = vec![Vec::with_capacity(frames); kinds.len()];
    let mut track = Track::new(elements.clone(), elements.iter().map(|e| e.mass()).collect());
    let stride = Track::stride(atoms, frames, TRACK_BYTES, TRACK_FRAMES);
    let mut unwrapper = Unwrapper::new(first.pbc);
    let mut steps = Vec::with_capacity(frames);
    let (mut energy, mut kinetic) = (Some(Vec::new()), Some(Vec::new()));
    let mut unit = None;

    // Frames are decoded side by side and taken in order.
    let ahead = (AHEAD_ATOMS / atoms.max(1)).clamp(1, 64);
    for from in (0..frames).step_by(ahead) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let batch: Vec<_> = (from..(from + ahead).min(frames))
            .into_par_iter()
            .map(|k| trajectory.frame_and_motion(k))
            .collect();
        for (k, read) in (from..).zip(batch) {
            let (frame, motion) = read.map_err(|e| e.to_string())?;
            let lattice = frame.lattice.or(first.lattice);
            let at = unwrapper.next(&frame.positions, lattice.as_ref(), frame.images.as_deref());
            let cell = lattice.map(|l| l.matrix());
            for (kind, lengths) in kinds.iter().zip(&mut lengths) {
                lengths.push(kind.lengths(&at, cell.as_ref()));
            }
            if k % stride == 0 {
                track.push(k, &at, lattice);
            }
            steps.push(frame.step);
            energy = energy.zip(frame.energy).map(|(mut all, e)| {
                all.push(e);
                all
            });
            if let Some(motion) = &motion {
                unit = unit.or(motion.unit);
                if k == 0
                    && let Some(masses) = &motion.masses
                {
                    track.masses.clone_from(masses);
                }
            }
            kinetic = kinetic.zip(motion).map(|(mut all, motion)| {
                all.push(dynamics::kinetic_sum(&motion.velocities, &track.masses));
                all
            });
            done.store(k + 1, Ordering::Relaxed);
        }
    }
    // As the program that wrote the run counts them.
    let lammps = trajectory.format == TrajectoryFormat::LammpsDump;
    let fixed: usize = (0..atoms)
        .map(|i| build::fixed_axes(first, i).iter().filter(|fixed| **fixed).count())
        .sum();
    let freedoms = (3 * atoms).saturating_sub(if lammps { 3 } else { fixed });
    Ok(Some(Run {
        steps,
        energy,
        kinetic,
        given_temperature: trajectory
            .calculation
            .as_ref()
            .and_then(|c| c.steps.iter().map(|s| s.temperature).collect()),
        unit,
        default_unit: if lammps {
            VelocityUnit::AngstromPerPs
        } else {
            VelocityUnit::AngstromPerFs
        },
        freedoms,
        bonds: kinds.into_iter().zip(lengths).collect(),
        track,
        stride,
        millis: started.elapsed().as_secs_f64() * 1e3,
    }))
}

impl Run {
    pub fn frame_count(&self) -> usize {
        self.steps.len()
    }

    pub fn has_velocities(&self) -> bool {
        self.kinetic.is_some()
    }

    /// The unit the velocities are taken in: the file's, else `picked`.
    pub fn unit_or(&self, picked: Option<VelocityUnit>) -> VelocityUnit {
        self.unit.or(picked).unwrap_or(self.default_unit)
    }

    /// The kinetic energy of every frame, eV.
    fn kinetic_ev(&self, unit: VelocityUnit) -> Option<Vec<f64>> {
        let scale = unit.angstrom_per_fs().powi(2) * dynamics::U_A2_FS2;
        Some(self.kinetic.as_ref()?.iter().map(|k| k * scale).collect())
    }

    fn temperature(&self, unit: VelocityUnit) -> Option<Vec<f64>> {
        if self.kinetic.is_none() {
            return self.given_temperature.clone();
        }
        self.kinetic_ev(unit)?
            .into_iter()
            .map(|k| dynamics::temperature(k, self.freedoms))
            .collect()
    }

    /// Kept frames lie the same number of steps apart.
    fn is_even(&self) -> bool {
        let steps: Vec<Option<i64>> =
            self.track.frames.iter().map(|&f| self.steps.get(f).copied().flatten()).collect();
        match (steps.first().copied().flatten(), steps.get(1).copied().flatten()) {
            (Some(a), Some(b)) => {
                steps.windows(2).all(|w| w[0].zip(w[1]).is_some_and(|(x, y)| y - x == b - a))
            }
            _ => true,
        }
    }
}

/// The x axis of the curves: time when the run's time step is known, else
/// steps or frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// `fs`, `ps` or `ns`; empty for steps and frames.
    pub unit: &'static str,
    pub label: String,
    /// One per frame, rising.
    pub values: Vec<f64>,
    /// Picoseconds per unit, when it is time.
    pub ps: Option<f64>,
}

impl Axis {
    /// Of frames with `steps`, `dt` fs per step (0 when not known).
    pub fn new(steps: &[Option<i64>], dt: f64) -> Self {
        let given: Option<Vec<f64>> = steps.iter().map(|s| s.map(|s| s as f64)).collect();
        // Runs joined into one file may start again from step 0.
        let rising = given.as_ref().is_none_or(|v| v.windows(2).all(|w| w[0] < w[1]));
        let frames = || (1..=steps.len()).map(|k| k as f64).collect::<Vec<f64>>();
        if !rising {
            return Self { unit: "", label: "Frame".into(), values: frames(), ps: None };
        }
        if dt > 0.0 {
            let base = given.unwrap_or_else(|| (0..steps.len()).map(|k| k as f64).collect());
            let last = base.last().copied().unwrap_or(0.0) * dt;
            let (unit, fs) = if last < 1e3 {
                ("fs", 1.0)
            } else if last < 1e7 {
                ("ps", 1e3)
            } else {
                ("ns", 1e6)
            };
            return Self {
                unit,
                label: format!("Time ({unit})"),
                values: base.iter().map(|s| s * dt / fs).collect(),
                ps: Some(fs / 1e3),
            };
        }
        match given {
            Some(values) => Self { unit: "", label: "Step".into(), values, ps: None },
            None => Self { unit: "", label: "Frame".into(), values: frames(), ps: None },
        }
    }

    /// The frame nearest to `x`.
    pub fn nearest(&self, x: f64) -> usize {
        let after = self.values.partition_point(|v| *v < x).min(self.values.len().max(1) - 1);
        match after.checked_sub(1) {
            Some(before) if x - self.values[before] < self.values[after] - x => before,
            _ => after,
        }
    }

    pub fn span(&self) -> [f64; 2] {
        [self.values.first().copied().unwrap_or(0.0), self.values.last().copied().unwrap_or(1.0)]
    }

    /// Decimals that tell neighbouring frames apart.
    pub fn decimals(&self) -> usize {
        let [a, b] = self.span();
        let step = (b - a) / self.values.len().saturating_sub(1).max(1) as f64;
        if step > 0.0 { (-step.log10()).ceil().clamp(0.0, 6.0) as usize } else { 0 }
    }
}

/// A measurement of the 3D view followed through the run.
#[derive(Clone, Debug)]
struct Measured {
    /// What tells it from others.
    atoms: Vec<AtomImage>,
    kind: MeasureKind,
    label: String,
    /// The frame it was first seen at, and each atom from the first there.
    seen: (usize, Vec<DVec3>),
    /// The cells each atom is moved by from its unwrapped place, once the
    /// run is read.
    cells: Option<Vec<DVec3>>,
}

impl Measured {
    /// Settles which images are measured, from where the atoms were when
    /// it was first seen.
    fn settle(&mut self, track: &Track) {
        let (frame, from_first) = &self.seen;
        let k = track.frames.partition_point(|f| f <= frame).saturating_sub(1);
        let Some(cell) = track.cells.get(k) else { return };
        let origin = track.position(k, self.atoms[0].atom as usize);
        let cells = self.atoms.iter().zip(from_first).map(|(a, seen)| {
            let unwrapped = track.position(k, a.atom as usize) - origin;
            cell.map_or(DVec3::ZERO, |l| (l.matrix().inverse() * (*seen - unwrapped)).round())
        });
        self.cells = Some(cells.collect());
    }

    /// Its value at every kept frame.
    fn values(&self, track: &Track) -> Option<Vec<f64>> {
        let cells = self.cells.as_ref()?;
        let at = |k: usize| {
            let m = track.cells[k].map(|l| l.matrix());
            let points: Vec<DVec3> = self
                .atoms
                .iter()
                .zip(cells)
                .map(|(a, n)| {
                    track.position(k, a.atom as usize) + m.map_or(DVec3::ZERO, |m| m * *n)
                })
                .collect();
            self.kind.value(&points)
        };
        Some((0..track.frames.len()).map(at).collect())
    }
}

/// The atoms of a measurement by element and number: `Sc1–S41`; a prime
/// marks an atom in another cell.
fn numbered(structure: &Structure, atoms: &[AtomImage]) -> String {
    let elements = structure.atoms.elements();
    let name = |a: &AtomImage| {
        let symbol = elements.get(a.atom as usize).map_or("?", |e| e.symbol());
        let prime = if a.image == [0; 3] { "" } else { "'" };
        format!("{symbol}{}{prime}", a.atom + 1)
    };
    atoms.iter().map(name).collect::<Vec<_>>().join("–")
}

/// Work on a thread of its own, told to stop when dropped.
#[derive(Debug)]
struct Job<K, T> {
    key: K,
    receiver: mpsc::Receiver<T>,
    cancel: Arc<AtomicBool>,
}

impl<K, T: Send + 'static> Job<K, T> {
    fn start(
        name: &str,
        key: K,
        work: impl FnOnce(&AtomicBool) -> T + Send + 'static,
    ) -> std::io::Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        let theirs = cancel.clone();
        std::thread::Builder::new().name(name.into()).spawn(move || {
            let _ = sender.send(work(&theirs));
        })?;
        Ok(Self { key, receiver, cancel })
    }
}

impl<K, T> Drop for Job<K, T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Takes the result of a finished job with its key.
fn finished<K, T>(job: &mut Option<Job<K, T>>) -> Option<(K, T)>
where
    K: Clone,
{
    let result = match job.as_ref()?.receiver.try_recv() {
        Ok(result) => Some(result),
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => None,
    };
    let key = job.take()?.key.clone();
    Some((key, result?))
}

/// The trajectory looked at.
#[derive(Clone, Debug)]
struct Source {
    trajectory: Arc<Trajectory>,
    bonds: BondSettings,
    /// fs per step; 0 when not known.
    dt: f64,
}

/// What is kept of a trajectory while another tab is shown.
#[derive(Debug, Default)]
struct Kept {
    range: Option<[usize; 2]>,
    measured: Vec<Measured>,
}

type MsdKey = (Range<usize>, MsdSettings);
type RdfKey = (Range<usize>, RdfSettings);
/// The mean distribution, and the frames it is of.
pub type MeanRdf = (Arc<Rdf>, usize);
/// The same from the thread; `None` once cancelled.
type RdfResult = Result<Option<(Rdf, usize)>, String>;

/// A value over the range, for the list beside the plots.
#[derive(Clone, Debug, PartialEq)]
pub struct Average {
    pub panel: Panel,
    pub name: String,
    pub color: Option<Color>,
    pub spread: Spread,
    pub text: String,
}

/// The MD view's state.
#[derive(Debug)]
pub struct MdView {
    pub page: Page,
    /// The plots against time turned off.
    pub off: BTreeSet<Panel>,
    /// The velocities' unit, picked when the file does not say it.
    unit: Option<VelocityUnit>,
    /// First and last frame of the averages; all when `None`.
    pub range: Option<[usize; 2]>,
    /// Zoomed x range of the curves, in the axis's unit.
    pub zoom: Option<[f64; 2]>,
    pub msd_settings: MsdSettings,
    /// Where the line is fitted, as fractions of the times shown.
    pub fit: [f64; 2],
    /// Elements left out of the displacement plot (indices).
    pub msd_off: BTreeSet<usize>,
    pub rdf_settings: RdfSettings,
    pub rdf_look: RdfLook,
    pub rdf_zoom: Option<[f64; 2]>,
    pub run: Option<Result<Arc<Run>, String>>,
    pub msd: Option<Arc<Msd>>,
    pub rdf: Option<Result<MeanRdf, String>>,
    source: Option<Source>,
    axis: Option<Arc<Axis>>,
    measured: Vec<Measured>,
    /// The curves computed so far; emptied when what they are of changes.
    curves: RefCell<BTreeMap<Panel, Arc<Vec<Curve>>>>,
    done: Arc<AtomicUsize>,
    run_job: Option<Job<(), Result<Option<Run>, String>>>,
    msd_of: Option<MsdKey>,
    msd_job: Option<Job<MsdKey, Option<Msd>>>,
    rdf_of: Option<RdfKey>,
    rdf_job: Option<Job<RdfKey, RdfResult>>,
    others: Vec<(Weak<Trajectory>, Kept)>,
    /// A range in ps (in steps or frames without a time step) to take once
    /// the run is read.
    asked: Option<[f64; 2]>,
    /// Points left of the plots against time for the numbers of their y
    /// axes: does not shrink while zoomed, so what is under the pointer
    /// stays there.
    pub margin: f32,
    /// The limit of the range being dragged in the plot: 0 or 1.
    pub dragged: Option<usize>,
}

impl Default for MdView {
    fn default() -> Self {
        Self {
            page: Page::Time,
            off: BTreeSet::from([Panel::Total]),
            unit: None,
            range: None,
            zoom: None,
            msd_settings: MsdSettings::default(),
            fit: [0.2, 0.8],
            msd_off: BTreeSet::new(),
            rdf_settings: RdfSettings { sigma: 0.02, ..RdfSettings::default() },
            rdf_look: RdfLook { total: true, partials: BTreeSet::new(), running: false },
            rdf_zoom: None,
            run: None,
            msd: None,
            rdf: None,
            source: None,
            axis: None,
            measured: Vec::new(),
            curves: RefCell::default(),
            done: Arc::new(AtomicUsize::new(0)),
            run_job: None,
            msd_of: None,
            msd_job: None,
            rdf_of: None,
            rdf_job: None,
            others: Vec::new(),
            asked: None,
            margin: 0.0,
            dragged: None,
        }
    }
}

impl MdView {
    /// The shown tab's trajectory, its bond rules and fs per step.
    pub fn set_source(&mut self, source: Option<(&Arc<Trajectory>, &BondSettings, f64)>) {
        let same = match (&self.source, source) {
            (None, None) => true,
            (Some(mine), Some((trajectory, _, _))) => Arc::ptr_eq(&mine.trajectory, trajectory),
            _ => false,
        };
        if !same {
            if let Some(old) = self.source.take() {
                let kept = Kept { range: self.range, measured: std::mem::take(&mut self.measured) };
                self.others.push((Arc::downgrade(&old.trajectory), kept));
            }
            self.others.retain(|(t, _)| t.strong_count() > 0);
            let found = source.and_then(|(trajectory, _, _)| {
                self.others.iter().position(|(t, _)| t.as_ptr() == Arc::as_ptr(trajectory))
            });
            let kept = found.map(|i| self.others.swap_remove(i).1).unwrap_or_default();
            self.range = kept.range;
            self.measured = kept.measured;
            self.zoom = None;
            self.dragged = None;
            self.msd_off.clear();
            self.forget();
        }
        let Some((trajectory, bonds, dt)) = source else { return };
        match &mut self.source {
            Some(mine) => {
                if mine.bonds != *bonds {
                    mine.bonds = bonds.clone();
                    self.forget();
                } else if mine.dt != dt {
                    mine.dt = dt;
                    self.axis = None;
                    self.zoom = None;
                }
            }
            None => {
                let (trajectory, bonds) = (trajectory.clone(), bonds.clone());
                self.source = Some(Source { trajectory, bonds, dt });
            }
        }
    }

    /// Takes the velocities in `unit`, of a file that does not say theirs.
    pub fn set_unit(&mut self, unit: VelocityUnit) {
        self.unit = Some(unit);
        self.curves.get_mut().clear();
    }

    pub fn unit(&self) -> Option<VelocityUnit> {
        self.unit
    }

    /// Drops what was read and computed.
    fn forget(&mut self) {
        self.curves.get_mut().clear();
        self.run = None;
        self.run_job = None;
        self.axis = None;
        self.msd = None;
        self.msd_of = None;
        self.msd_job = None;
        self.rdf = None;
        self.rdf_of = None;
        self.rdf_job = None;
    }

    /// Takes the measurements of the 3D view; `position` gives an atom's
    /// place in the scene, which shows frame `shown`.
    pub fn watch(
        &mut self,
        measurements: &[Measurement],
        shown: usize,
        position: impl Fn(AtomImage) -> Option<DVec3>,
    ) {
        let Some(source) = &self.source else { return };
        let atoms = source.trajectory.atom_count();
        // Atoms of other phases are not in the run.
        let ours = |m: &&Measurement| m.atoms.iter().all(|a| (a.atom as usize) < atoms);
        let same = measurements.iter().filter(ours).map(|m| &m.atoms);
        if same.eq(self.measured.iter().map(|m| &m.atoms)) {
            return;
        }
        self.curves.get_mut().clear();
        let mut old = std::mem::take(&mut self.measured);
        for m in measurements.iter().filter(ours) {
            if let Some(i) = old.iter().position(|o| o.atoms == m.atoms) {
                self.measured.push(old.swap_remove(i));
                continue;
            }
            let Some(points) = m.points(&position) else { continue };
            let from_first = points.iter().map(|p| *p - points[0]).collect();
            self.measured.push(Measured {
                atoms: m.atoms.clone(),
                kind: m.kind,
                label: numbered(&source.trajectory.first, &m.atoms),
                seen: (shown, from_first),
                cells: None,
            });
        }
    }

    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    pub fn ready(&self) -> Option<&Arc<Run>> {
        self.run.as_ref()?.as_ref().ok()
    }

    /// Frames read so far, of how many, while the file is read; the count
    /// is zero until every frame is found.
    pub fn progress(&self) -> Option<(usize, usize)> {
        let source = self.source.as_ref()?;
        if self.run.is_some() {
            return None;
        }
        let total =
            if source.trajectory.is_indexed() { source.trajectory.frame_count() } else { 0 };
        Some((self.done.load(Ordering::Relaxed), total))
    }

    /// Whether the page shown has something to save.
    pub fn has_result(&self) -> bool {
        match self.page {
            Page::Time => !self.panels().is_empty(),
            Page::Msd => self.msd.is_some(),
            Page::Rdf => matches!(self.rdf, Some(Ok(_))),
        }
    }

    pub fn computing(&self) -> bool {
        self.msd_job.is_some() || self.rdf_job.is_some()
    }

    /// The x axis, once the run is read.
    pub fn axis(&mut self) -> Option<Arc<Axis>> {
        let run = self.ready()?.clone();
        let dt = self.source.as_ref()?.dt;
        Some(self.axis.get_or_insert_with(|| Arc::new(Axis::new(&run.steps, dt))).clone())
    }

    /// First and last frame of the averages.
    pub fn frames(&self) -> [usize; 2] {
        let last = self.ready().map_or(0, |r| r.frame_count().saturating_sub(1));
        let [from, to] = self.range.unwrap_or([0, last]);
        let to = to.min(last);
        [from.min(to), to]
    }

    /// Averages over frames `from` to `to`, at least two.
    pub fn set_frames(&mut self, [from, to]: [usize; 2]) {
        let last = self.ready().map_or(0, |r| r.frame_count().saturating_sub(1));
        let from = from.min(last.saturating_sub(1));
        let to = to.clamp((from + 1).min(last), last);
        self.range = ([from, to] != [0, last]).then_some([from, to]);
    }

    /// Starts and takes the background work of the page shown; true while
    /// some runs.
    pub fn update(&mut self) -> bool {
        let Some(source) = &self.source else { return false };
        if self.run.is_none() {
            if !source.trajectory.is_indexed() {
                return true;
            }
            if let Some(((), result)) = finished(&mut self.run_job) {
                self.take_run(result);
            } else if self.run_job.is_none() {
                let (trajectory, bonds) = (source.trajectory.clone(), source.bonds.clone());
                self.done = Arc::new(AtomicUsize::new(0));
                let done = self.done.clone();
                match Job::start("mergen3d-md", (), move |cancel| {
                    read_run(&trajectory, &bonds, &done, cancel)
                }) {
                    Ok(job) => self.run_job = Some(job),
                    Err(error) => self.run = Some(Err(error.to_string())),
                }
            }
            if self.run.is_none() {
                return true;
            }
        }
        let Some(run) = self.ready().cloned() else { return false };
        for m in self.measured.iter_mut().filter(|m| m.cells.is_none()) {
            m.settle(&run.track);
            self.curves.get_mut().clear();
        }
        if let Some((key, msd)) = finished(&mut self.msd_job) {
            self.msd = msd.map(Arc::new);
            self.msd_of = Some(key);
        }
        if let Some((key, rdf)) = finished(&mut self.rdf_job) {
            self.take_rdf(rdf);
            self.rdf_of = Some(key);
        }
        let range = run.track.within(self.frames());
        match self.page {
            Page::Time => {}
            Page::Msd => {
                let mut settings = self.msd_settings;
                if self.uneven() {
                    settings.start = Start::First;
                }
                let key = (range, settings);
                let wanted = self.msd_of.as_ref() != Some(&key)
                    && self.msd_job.as_ref().is_none_or(|j| j.key != key);
                if wanted {
                    let over = key.0.clone();
                    let job = Job::start("mergen3d-msd", key, move |cancel| {
                        dynamics::msd(&run.track, over, settings, || {
                            !cancel.load(Ordering::Relaxed)
                        })
                    });
                    self.msd_job = job.ok();
                }
            }
            Page::Rdf => {
                let settings = self.rdf_settings;
                let key = (range, settings);
                let wanted = self.rdf_of.as_ref() != Some(&key)
                    && self.rdf_job.as_ref().is_none_or(|j| j.key != key);
                if wanted && let Some(source) = &self.source {
                    let (over, trajectory) = (key.0.clone(), source.trajectory.clone());
                    let job = Job::start("mergen3d-md-rdf", key, move |cancel| {
                        mean_rdf(&run, over, &trajectory.first, &settings, cancel)
                    });
                    self.rdf_job = job.ok();
                }
            }
        }
        self.computing()
    }

    fn take_run(&mut self, result: Result<Option<Run>, String>) {
        match result {
            Ok(Some(run)) => {
                tracing::info!(
                    "read {} frames for the MD view in {:.0} ms",
                    run.frame_count(),
                    run.millis
                );
                self.run = Some(Ok(Arc::new(run)));
                if let Some(asked) = self.asked.take()
                    && let Some(axis) = self.axis()
                {
                    let per_ps = axis.ps.map_or(1.0, |ps| 1.0 / ps);
                    self.set_frames(asked.map(|x| axis.nearest(x * per_ps)));
                }
            }
            Ok(None) => {}
            Err(error) => self.run = Some(Err(error)),
        }
    }

    fn take_rdf(&mut self, result: RdfResult) {
        let result = match result {
            Ok(Some((rdf, frames))) => Ok((rdf, frames)),
            Ok(None) => Err("the range holds no frames".to_owned()),
            Err(error) => Err(error),
        };
        if let Ok((rdf, _)) = &result
            && !matches!(self.rdf, Some(Ok(_)))
        {
            self.rdf_look.partials = default_partials(rdf);
            self.rdf_zoom = None;
        }
        self.rdf = Some(result.map(|(rdf, frames)| (Arc::new(rdf), frames)));
    }

    /// Takes the command line's settings.
    pub fn apply_args(&mut self, args: &AnalysisArgs) {
        if let Some(range) = args.md_range {
            self.asked = Some(range);
        }
        if let Some(directions) = args.msd_directions {
            self.msd_settings.directions = directions;
        }
        if let Some(start) = args.msd_start {
            self.msd_settings.start = start;
        }
        if args.rdf_settings != RdfSettings::default() {
            self.rdf_settings = args.rdf_settings;
        }
        self.rdf_look.running = args.rdf_running;
        if args.msd.is_some() || args.msd_plot.is_some() {
            self.page = Page::Msd;
        } else if args.md_rdf.is_some() || args.md_rdf_plot.is_some() {
            self.page = Page::Rdf;
        }
    }

    /// Waits for everything the page needs: for the command line. The
    /// frames must all be found.
    pub fn finish(&mut self) -> Result<Arc<Run>, String> {
        if self.source.as_ref().is_some_and(|s| !s.trajectory.is_indexed()) {
            return Err("the frames could not all be found".into());
        }
        while self.update() {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        self.run.clone().unwrap_or_else(|| Err("there is no trajectory".into()))
    }

    /// Whether the run has something for `panel`.
    pub fn has(&self, panel: Panel) -> bool {
        let Some(run) = self.ready() else { return false };
        match panel {
            Panel::Energy => run.energy.is_some(),
            Panel::Total => run.energy.is_some() && run.has_velocities(),
            Panel::Temperature => {
                run.has_velocities() && run.freedoms > 0 || run.given_temperature.is_some()
            }
            Panel::Bonds => !run.bonds.is_empty(),
            Panel::Distances => self.measured.iter().any(|m| m.kind == MeasureKind::Distance),
            Panel::Angles => self.measured.iter().any(|m| m.kind != MeasureKind::Distance),
        }
    }

    /// The curves of `panel`, computed the first time they are asked for.
    fn curves(&self, run: &Run, panel: Panel) -> Arc<Vec<Curve>> {
        let compute = || Arc::new(self.compute_curves(run, panel));
        self.curves.borrow_mut().entry(panel).or_insert_with(compute).clone()
    }

    fn compute_curves(&self, run: &Run, panel: Panel) -> Vec<Curve> {
        let unit = run.unit_or(self.unit);
        let alone = |values: Option<Vec<f64>>| {
            values
                .map(|values| Curve { name: String::new(), values, reach: None, kept: false })
                .into_iter()
                .collect()
        };
        match panel {
            Panel::Energy => alone(run.energy.clone()),
            Panel::Total => {
                alone(run.energy.as_ref().zip(run.kinetic_ev(unit)).map(|(potential, kinetic)| {
                    potential.iter().zip(kinetic).map(|(p, k)| p + k).collect()
                }))
            }
            Panel::Temperature => alone(run.temperature(unit)),
            Panel::Bonds => run
                .bonds
                .iter()
                .map(|(kind, lengths)| Curve {
                    name: kind.name(),
                    values: lengths.iter().map(|l| l.mean).collect(),
                    reach: Some(lengths.iter().map(|l| [l.min, l.max]).collect()),
                    kept: false,
                })
                .collect(),
            Panel::Distances | Panel::Angles => self
                .measured
                .iter()
                .filter(|m| (m.kind == MeasureKind::Distance) == (panel == Panel::Distances))
                .filter_map(|m| {
                    let values = m.values(&run.track)?;
                    Some(Curve { name: m.label.clone(), values, reach: None, kept: true })
                })
                .collect(),
        }
    }

    /// The panels shown, in order.
    pub fn panels(&self) -> Vec<Panel> {
        Panel::ALL.into_iter().filter(|p| !self.off.contains(p) && self.has(*p)).collect()
    }

    /// The curves against time, one plot per panel, over `shown` of the x
    /// axis; what is outside the range is faint.
    pub fn time_plots(&self, axis: &Axis, shown: [f64; 2], palette: &Palette) -> Vec<Plot> {
        let Some(run) = self.ready() else { return Vec::new() };
        let frames = self.frames();
        let limits = frames.map(|f| axis.values[f]);
        let whole = self.range.is_none();
        self.panels()
            .into_iter()
            .map(|panel| {
                let curves = self.curves(run, panel);
                let mut layers = Vec::new();
                let mut reach = [f64::INFINITY, f64::NEG_INFINITY];
                let mut see = |x: f64, y: f64| {
                    if x >= shown[0] && x <= shown[1] {
                        reach = [reach[0].min(y), reach[1].max(y)];
                    }
                };
                let single = curves.len() == 1 && curves[0].name.is_empty();
                // Bands below all lines.
                for (i, curve) in curves.iter().enumerate() {
                    let Some(ends) = &curve.reach else { continue };
                    let points: Vec<[f64; 3]> = ends
                        .iter()
                        .enumerate()
                        .map(|(k, e)| [axis.values[k], e[0], e[1]])
                        .collect();
                    points.iter().for_each(|p| {
                        see(p[0], p[1]);
                        see(p[0], p[2]);
                    });
                    let [r, g, b, _] = palette.color(i);
                    let mut add = |points: &[[f64; 3]], alpha| {
                        layers.push(Layer {
                            mark: Mark::Band { points: points.to_vec() },
                            color: [r, g, b, alpha],
                            name: String::new(),
                        });
                    };
                    let [from, to] = frames;
                    add(&points[..=from], 20);
                    add(&points[from..=to], 48);
                    add(&points[to..], 20);
                }
                for (i, curve) in curves.iter().enumerate() {
                    let color = if single { palette.total } else { palette.color(i) };
                    let points = curve.points(run, axis);
                    points.iter().for_each(|p| see(p[0], p[1]));
                    let [r, g, b, a] = color;
                    let faint = [r, g, b, a / 3];
                    let mut add = |points: &[[f64; 2]], color, name: &str| {
                        let mark = Mark::Line { points: points.to_vec(), width: 1.3 };
                        layers.push(Layer { mark, color, name: name.to_owned() });
                    };
                    if whole {
                        add(&points, color, &curve.name);
                    } else {
                        let from = points.partition_point(|p| p[0] < limits[0]);
                        let to = points.partition_point(|p| p[0] <= limits[1]).max(from);
                        add(&points[..(from + 1).min(points.len())], faint, "");
                        add(&points[to.saturating_sub(1)..], faint, "");
                        add(&points[from..to], color, &curve.name);
                    }
                }
                // The mean of a curve that has the panel to itself.
                if single && let Some(mean) = curves[0].spread(run, frames) {
                    layers.push(Layer {
                        mark: Mark::Line {
                            points: limits.map(|x| [x, mean.mean]).to_vec(),
                            width: 1.0,
                        },
                        color: palette.muted,
                        name: String::new(),
                    });
                }
                let pad = 0.06 * (reach[1] - reach[0]);
                Plot {
                    x_label: axis.label.clone(),
                    y_label: panel.axis().into(),
                    x: shown,
                    y: [reach[0] - pad, reach[1] + pad],
                    equal_aspect: false,
                    whole_x: axis.unit.is_empty(),
                    y_ticks: true,
                    axes: true,
                    layers,
                }
            })
            .collect()
    }

    /// The mean and spread over the range of every curve shown.
    pub fn averages(&self, palette: &Palette) -> Vec<Average> {
        let Some(run) = self.ready() else { return Vec::new() };
        let frames = self.frames();
        let mut out = Vec::new();
        for panel in self.panels() {
            for (i, curve) in self.curves(run, panel).iter().enumerate() {
                let Some(spread) = curve.spread(run, frames) else { continue };
                let (digits, unit) = panel.digits();
                let Spread { mean, deviation } = spread;
                out.push(Average {
                    panel,
                    color: (!curve.name.is_empty()).then(|| palette.color(i)),
                    name: if curve.name.is_empty() {
                        panel.name().into()
                    } else {
                        curve.name.clone()
                    },
                    spread,
                    text: format!("{mean:.digits$} ± {deviation:.digits$}{unit}"),
                });
            }
        }
        out
    }

    /// Every curve shown at `frame`, by name, as text.
    pub fn values_at(&self, frame: usize) -> Vec<(String, String)> {
        let Some(run) = self.ready() else { return Vec::new() };
        let mut out = Vec::new();
        for panel in self.panels() {
            for curve in self.curves(run, panel).iter() {
                let k = if curve.kept { frame / run.stride } else { frame };
                let Some(value) = curve.values.get(k) else { continue };
                let (digits, unit) = panel.digits();
                let name =
                    if curve.name.is_empty() { panel.name().into() } else { curve.name.clone() };
                let mut text = format!("{value:.digits$}{unit}");
                if let Some([low, high]) = curve.reach.as_ref().and_then(|r| r.get(k)) {
                    let _ = write!(text, " ({low:.digits$}–{high:.digits$})");
                }
                out.push((name, text));
            }
        }
        out
    }

    /// The times of the mean squared displacement: the lag of each point,
    /// in the axis's unit.
    pub fn lags(&self, axis: &Axis) -> Option<Vec<f64>> {
        let (run, msd) = (self.ready()?, self.msd.as_ref()?);
        let (range, _) = self.msd_of.as_ref()?;
        let frames = run.track.frames.get(range.clone())?;
        let first = axis.values[*frames.first()?];
        // Every start: the frames lie evenly.
        Some(frames.iter().take(msd.total.len()).map(|&f| axis.values[f] - first).collect())
    }

    /// Why displacements cannot be averaged over every start.
    pub fn uneven(&self) -> bool {
        self.msd_settings.start == Start::Every && self.ready().is_some_and(|r| !r.is_even())
    }

    /// The line through each curve of the displacement, the total last:
    /// needs the time step.
    pub fn fits(&self, axis: &Axis) -> Vec<Option<Fit>> {
        let (Some(msd), Some(lags)) = (&self.msd, self.lags(axis)) else { return Vec::new() };
        let Some(ps) = axis.ps else { return vec![None; msd.elements.len() + 1] };
        let last = lags.last().copied().unwrap_or(0.0);
        let [from, to] = self.fit.map(|f| f * last);
        let fit = |curve: &[f64]| {
            let points: Vec<[f64; 2]> = lags
                .iter()
                .zip(curve)
                .filter(|(t, _)| **t >= from && **t <= to)
                .map(|(t, v)| [t * ps, *v])
                .collect();
            dynamics::fit(&points, msd.settings.directions.dimensions())
        };
        msd.elements.iter().map(|(_, _, c)| fit(c)).chain([fit(&msd.total)]).collect()
    }

    /// The displacement against the lag, with the fitted lines of curves
    /// that diffuse.
    pub fn msd_plot(&self, axis: &Axis, palette: &Palette) -> Option<Plot> {
        let (msd, lags) = (self.msd.as_ref()?, self.lags(axis)?);
        let fits = self.fits(axis);
        let last = lags.last().copied().unwrap_or(1.0);
        let n = msd.elements.len();
        let mut layers = Vec::new();
        let mut top = 0.0f64;
        for i in 0..=n {
            // One element is the total.
            if self.msd_off.contains(&i) || (i == n && n == 1) {
                continue;
            }
            let (name, curve, color) = match msd.elements.get(i) {
                Some((e, _, curve)) => (e.symbol().to_owned(), curve, palette.color(i)),
                None => ("all".to_owned(), &msd.total, palette.total),
            };
            top = curve.iter().copied().fold(top, f64::max);
            let points = lags.iter().zip(curve).map(|(t, v)| [*t, *v]).collect();
            layers.push(Layer { mark: Mark::Line { points, width: 1.6 }, color, name });
            if let Some(fit) = fits.get(i).copied().flatten().filter(|f| !f.is_bound())
                && let Some(ps) = axis.ps
            {
                let ends = self.fit.map(|f| f * last);
                let points = ends.map(|t| [t, fit.intercept + fit.slope * t * ps]).to_vec();
                layers.push(Layer {
                    mark: Mark::Line { points, width: 1.0 },
                    color: palette.muted,
                    name: String::new(),
                });
            }
        }
        let direction = match msd.settings.directions {
            Directions::Space => "",
            Directions::Plane => " in the a–b plane",
            Directions::Normal => " along the normal of a–b",
        };
        Some(Plot {
            x_label: match axis.unit {
                "" => axis.label.to_lowercase() + "s from the start",
                unit => format!("Δt ({unit})"),
            },
            y_label: format!("Mean squared displacement{direction} (Å²)"),
            x: [0.0, last],
            y: [0.0, if top > 0.0 { 1.08 * top } else { 1.0 }],
            equal_aspect: false,
            whole_x: axis.unit.is_empty(),
            y_ticks: true,
            axes: true,
            layers,
        })
    }

    /// The range as text: `1.00–7.00 ps`.
    pub fn range_text(&self, axis: &Axis) -> String {
        let [a, b] = self.frames().map(|f| axis.values[f]);
        let digits = axis.decimals();
        match axis.unit {
            "" => format!("{} {a:.0}–{b:.0}", axis.label.to_lowercase() + "s"),
            unit => format!("{a:.digits$}–{b:.digits$} {unit}"),
        }
    }

    /// What the tables call the run: its title, else its file's name.
    fn title(&self) -> String {
        let Some(source) = &self.source else { return String::new() };
        let title = source.trajectory.first.title.trim();
        let file = || source.trajectory.path.file_name().map(|n| n.to_string_lossy().into_owned());
        if title.is_empty() { file().unwrap_or_default() } else { title.to_owned() }
    }

    /// The curves as a table: a row per frame.
    pub fn time_csv(&mut self) -> Option<String> {
        let (axis, title) = (self.axis()?, self.title());
        let run = self.ready()?.clone();
        let unit = run.unit_or(self.unit);
        let mut out = format!("# Molecular dynamics of {title}\n");
        let _ = writeln!(out, "# Averages over {}:", self.range_text(&axis));
        for average in self.averages(&Palette::PAPER) {
            let _ = writeln!(out, "#   {}: {}", average.name, average.text);
        }
        if run.has_velocities() {
            let _ = writeln!(
                out,
                "# Temperature from {} degrees of freedom, velocities in {}",
                run.freedoms,
                unit.name()
            );
        }
        let dt = self.source.as_ref().map_or(0.0, |s| s.dt);
        let mut columns: Vec<(String, Vec<f64>, bool)> = Vec::new();
        if let Some(energy) = &run.energy {
            columns.push(("potential_eV".into(), energy.clone(), false));
        }
        if let Some(kinetic) = run.kinetic_ev(unit) {
            columns.push(("kinetic_eV".into(), kinetic, false));
        }
        if let Some(temperature) = run.temperature(unit) {
            columns.push(("temperature_K".into(), temperature, false));
        }
        for (kind, lengths) in &run.bonds {
            let name = format!("{}-{}", kind.a.symbol(), kind.b.symbol());
            let column = |pick: fn(&Lengths) -> f64| lengths.iter().map(pick).collect();
            columns.push((format!("{name}_mean_A"), column(|l| l.mean), false));
            columns.push((format!("{name}_min_A"), column(|l| l.min), false));
            columns.push((format!("{name}_max_A"), column(|l| l.max), false));
        }
        for m in &self.measured {
            let Some(values) = m.values(&run.track) else { continue };
            let unit = if m.kind == MeasureKind::Distance { "A" } else { "deg" };
            let name = m.label.replace('–', "-");
            columns.push((format!("{name}_{unit}"), values, true));
        }
        out.push_str("frame,step,time_fs");
        for (name, _, _) in &columns {
            let _ = write!(out, ",{name}");
        }
        out.push('\n');
        for (k, step) in run.steps.iter().enumerate() {
            let _ = write!(out, "{},", k + 1);
            if let Some(step) = step {
                let _ = write!(out, "{step}");
            }
            out.push(',');
            if dt > 0.0 {
                let _ = write!(out, "{:.4}", step.map_or(k as f64, |s| s as f64) * dt);
            }
            for (_, values, kept) in &columns {
                out.push(',');
                // Measurements are known at the kept frames only.
                let at =
                    if *kept { (k % run.stride == 0).then_some(k / run.stride) } else { Some(k) };
                if let Some(value) = at.and_then(|k| values.get(k)) {
                    let _ = write!(out, "{value:.6}");
                }
            }
            out.push('\n');
        }
        Some(out)
    }

    /// The displacement as a table, with the fits in its header.
    pub fn msd_csv(&mut self) -> Option<String> {
        let (axis, title) = (self.axis()?, self.title());
        let (msd, lags) = (self.msd.clone()?, self.lags(&axis)?);
        let mut out = format!("# Mean squared displacement of {title}, Å²\n");
        let start = match msd.settings.start {
            Start::Every => "averaged over every start in",
            Start::First => "from the first frame of",
        };
        let _ = writeln!(out, "# {start} {}", self.range_text(&axis));
        let directions = match msd.settings.directions {
            Directions::Space => "in space",
            Directions::Plane => "in the plane of a and b",
            Directions::Normal => "along the normal of a and b",
        };
        let still = if msd.settings.still { ", center of mass held still" } else { "" };
        let _ = writeln!(out, "# {directions}{still}");
        let names: Vec<&str> =
            msd.elements.iter().map(|(e, _, _)| e.symbol()).chain(["all"]).collect();
        let last = lags.last().copied().unwrap_or(0.0);
        for (name, fit) in names.iter().zip(self.fits(&axis)) {
            let Some(fit) = fit else { continue };
            let _ = writeln!(
                out,
                "# {name}: {}; fitted over {:.4}–{:.4} {}",
                fit_text(&fit),
                self.fit[0] * last,
                self.fit[1] * last,
                axis.unit
            );
        }
        let unit = if axis.unit.is_empty() { axis.label.to_lowercase() } else { axis.unit.into() };
        let _ = writeln!(out, "dt_{unit},{}", names.join(","));
        for (k, lag) in lags.iter().enumerate() {
            let _ = write!(out, "{lag:.6}");
            for (_, _, curve) in &msd.elements {
                let _ = write!(out, ",{:.6}", curve[k]);
            }
            let _ = writeln!(out, ",{:.6}", msd.total[k]);
        }
        Some(out)
    }

    /// The mean distribution as a table.
    pub fn rdf_csv(&mut self) -> Option<String> {
        let (axis, title) = (self.axis()?, self.title());
        let Some(Ok((rdf, frames))) = &self.rdf else { return None };
        Some(rdf.csv(&format!("{title}, mean of {frames} frames in {}", self.range_text(&axis))))
    }
}

/// Writes the files the command line asks for, of the run of `view`, and
/// prints where and the averages.
pub fn write_requested(view: &mut MdView, args: &AnalysisArgs) -> anyhow::Result<()> {
    use anyhow::{Context as _, anyhow};
    let page = view.page;
    let write = |path: &std::path::Path, text: Option<String>| {
        let text = text.context("there is nothing to write")?;
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    };
    let run = view.finish().map_err(|e| anyhow!("molecular dynamics: {e}"))?;
    let axis = view.axis().context("the run has no frames")?;
    println!(
        "  molecular dynamics: {} frames of {} atoms read in {:.0} ms; over {}:",
        run.frame_count(),
        run.track.atom_count(),
        run.millis,
        view.range_text(&axis)
    );
    for average in view.averages(&Palette::PAPER) {
        println!("    {}: {}", average.name, average.text);
    }
    if let Some(path) = &args.md {
        write(path, view.time_csv())?;
        println!("  molecular dynamics table: {}", path.display());
    }
    if let Some(path) = &args.md_plot {
        plot::write_stack(&view.time_plots(&axis, axis.span(), &Palette::PAPER), path)?;
        println!("  molecular dynamics plot: {}", path.display());
    }
    if args.msd.is_some() || args.msd_plot.is_some() {
        view.page = Page::Msd;
        view.finish().map_err(|e| anyhow!("{e}"))?;
        let msd = view.msd.clone().context("the range is too short for a displacement")?;
        let names = msd.elements.iter().map(|(e, _, _)| e.symbol()).chain(["all"]);
        for (name, fit) in names.zip(view.fits(&axis)) {
            if let Some(fit) = fit {
                println!("    displacement of {name}: {}", fit_text(&fit));
            }
        }
        if let Some(path) = &args.msd {
            write(path, view.msd_csv())?;
            println!("  displacement table: {}", path.display());
        }
        if let Some(path) = &args.msd_plot {
            let plot = view.msd_plot(&axis, &Palette::PAPER).context("there is no displacement")?;
            plot::write(&plot, path)?;
            println!("  displacement plot: {}", path.display());
        }
    }
    if args.md_rdf.is_some() || args.md_rdf_plot.is_some() {
        view.page = Page::Rdf;
        view.finish().map_err(|e| anyhow!("{e}"))?;
        let (rdf, frames) = match &view.rdf {
            Some(Ok(mean)) => mean.clone(),
            Some(Err(error)) => return Err(anyhow!("radial distribution: {error}")),
            None => return Err(anyhow!("there is no radial distribution")),
        };
        println!("    radial distribution: mean of {frames} frames");
        if let Some(path) = &args.md_rdf {
            write(path, view.rdf_csv())?;
            println!("  mean radial distribution table: {}", path.display());
        }
        if let Some(path) = &args.md_rdf_plot {
            view.rdf_look.partials = super::rdf_partials(&rdf, &args.rdf_pairs);
            let range = [0.0, rdf.settings.r_max];
            let plot = super::rdf::rdf_plot(&rdf, &view.rdf_look, range, &Palette::PAPER);
            plot::write(&plot, path)?;
            println!("  mean radial distribution plot: {}", path.display());
        }
    }
    view.page = page;
    Ok(())
}

/// `D = 1.2e-5 cm²/s (MSD ∝ t^0.98)`, or that the atoms stay in place.
pub fn fit_text(fit: &Fit) -> String {
    let power = format!("MSD ∝ t^{:.2}", fit.exponent);
    if fit.is_bound() {
        format!("vibrating in place ({power})")
    } else {
        format!("D = {:.2e} cm²/s ({power})", fit.diffusion)
    }
}

fn mean_rdf(
    run: &Run,
    range: Range<usize>,
    first: &Structure,
    settings: &RdfSettings,
    cancel: &AtomicBool,
) -> RdfResult {
    let go_on = || !cancel.load(Ordering::Relaxed);
    dynamics::mean_rdf(&run.track, range, first, settings, RDF_FRAMES, go_on)
        .map_err(|e| e.to_string())
}

/// One curve against time.
#[derive(Debug)]
struct Curve {
    name: String,
    values: Vec<f64>,
    /// Lowest and highest around each value.
    reach: Option<Vec<[f64; 2]>>,
    /// One value per kept frame rather than per frame.
    kept: bool,
}

impl Curve {
    fn points(&self, run: &Run, axis: &Axis) -> Vec<[f64; 2]> {
        let value = self.values.iter().copied();
        if self.kept {
            run.track.frames.iter().zip(value).map(|(&f, v)| [axis.values[f], v]).collect()
        } else {
            axis.values.iter().zip(value).map(|(&x, v)| [x, v]).collect()
        }
    }

    fn spread(&self, run: &Run, [from, to]: [usize; 2]) -> Option<Spread> {
        let range = if self.kept { run.track.within([from, to]) } else { from..to + 1 };
        dynamics::spread(self.values.get(range)?.iter().copied())
    }
}

#[cfg(test)]
mod tests {
    use mergen3d_core::Element;
    use mergen3d_io::ReadOptions;

    use super::*;

    /// A file in a folder of its own, removed when dropped.
    struct Temp(std::path::PathBuf);

    impl Temp {
        fn new(name: &str, text: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("mergen3d-md-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("run.xyz"), text).unwrap();
            Self(dir)
        }

        fn open(&self) -> Arc<Trajectory> {
            let trajectory =
                Trajectory::open(&self.0.join("run.xyz"), &ReadOptions::default()).unwrap();
            trajectory.index(&AtomicBool::new(false)).unwrap();
            Arc::new(trajectory)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Two hydrogens 0.8 Å apart that move 0.5 Å per frame along x through
    /// a 10 Å cell, and an argon that stays; atoms are written wrapped.
    fn moving(frames: usize) -> String {
        let mut text = String::new();
        for k in 0..frames {
            let _ = writeln!(
                text,
                "3\nLattice=\"10 0 0 0 10 0 0 0 10\" \
                 Properties=species:S:1:pos:R:3:vel:R:3 energy={} pbc=\"T T T\"",
                -(k as f64)
            );
            let x = |from: f64| (from + 0.5 * k as f64).rem_euclid(10.0);
            let _ = writeln!(text, "H {} 5 5 0.01 0 0", x(8.0));
            let _ = writeln!(text, "H {} 5 5 0.01 0 0", x(8.8));
            let _ = writeln!(text, "Ar 5 1 5 0 0 0");
        }
        text
    }

    fn view(run: &Arc<Trajectory>, dt: f64) -> MdView {
        let mut md = MdView::default();
        md.set_source(Some((run, &BondSettings::default(), dt)));
        md
    }

    fn distance(a: AtomImage, b: AtomImage) -> Measurement {
        Measurement {
            kind: MeasureKind::Distance,
            atoms: vec![a, b],
            label: String::new(),
            value: 0.0,
        }
    }

    #[test]
    fn axes_take_time_steps_or_frames() {
        let steps: Vec<Option<i64>> = (0..5).map(|k| Some(k * 10)).collect();
        let time = Axis::new(&steps, 1.0);
        assert_eq!((time.unit, time.ps), ("fs", Some(1e-3)));
        assert_eq!(time.values, [0.0, 10.0, 20.0, 30.0, 40.0]);
        assert_eq!([-5.0, 4.9, 5.1, 29.0, 99.0].map(|x| time.nearest(x)), [0, 0, 1, 3, 4]);
        let long = Axis::new(&steps, 50.0);
        assert_eq!((long.unit, long.ps, long.values[4]), ("ps", Some(1.0), 2.0));
        assert_eq!(long.decimals(), 1);
        assert_eq!(Axis::new(&steps, 1e6).unit, "ns");
        let plain = Axis::new(&steps, 0.0);
        assert_eq!((plain.label.as_str(), plain.values[1], plain.ps), ("Step", 10.0, None));
        // No steps, and a run that starts again.
        assert_eq!(Axis::new(&[None; 3], 0.0).values, [1.0, 2.0, 3.0]);
        assert_eq!(Axis::new(&[None; 3], 2.0).values, [0.0, 2.0, 4.0]);
        let again = Axis::new(&[Some(0), Some(10), Some(0)], 1.0);
        assert_eq!((again.label.as_str(), again.ps), ("Frame", None));
    }

    #[test]
    fn curves_follow_atoms_across_the_cell() {
        let file = Temp::new("curves", &moving(41));
        let run = file.open();
        let mut md = view(&run, 1.0);
        // Seen at frame 5 (x = 0.5 and 1.3): the pair, and the argon from
        // the next cell along x.
        let places = [[0.5, 5.0, 5.0], [1.3, 5.0, 5.0], [5.0, 1.0, 5.0]].map(DVec3::from);
        let at = |a: AtomImage| {
            let cells = DVec3::from(a.image.map(f64::from));
            Some(places[a.atom as usize] + 10.0 * cells)
        };
        let atom = |atom, image| AtomImage { atom, image };
        let pair = distance(atom(0, [0; 3]), atom(1, [0; 3]));
        let far = distance(atom(1, [0; 3]), atom(2, [1, 0, 0]));
        md.watch(&[pair, far], 5, at);
        let read = md.finish().unwrap();
        assert_eq!((read.frame_count(), read.stride, read.freedoms), (41, 1, 9));
        // The bond stays whole though one end leaves the cell first.
        assert_eq!(read.bonds.len(), 1);
        assert_eq!(read.bonds[0].0.name(), "H–H");
        assert!(read.bonds[0].1.iter().all(|l| (l.mean - 0.8).abs() < 1e-9));

        let curves = md.curves(&read, Panel::Distances);
        assert_eq!(curves[0].name, "H1–H2");
        assert_eq!(curves[1].name, "H2–Ar3'");
        assert!(curves[0].values.iter().all(|v| (v - 0.8).abs() < 1e-9));
        // From 15 − 1.3 along x and 4 along y at frame 5, 0.5 less a frame.
        for (k, v) in curves[1].values.iter().enumerate() {
            let x = 13.7 - 0.5 * (k as f64 - 5.0);
            assert!((v - x.hypot(4.0)).abs() < 1e-9, "frame {k}: {v}");
        }

        // ½ Σ m v² with v = 0.01 Å/fs; 10 times slower in Å/ps units.
        let kinetic = Element::H.mass() * 1e-4 * dynamics::U_A2_FS2;
        let expected = dynamics::temperature(kinetic, 9).unwrap();
        let temperature = md.curves(&read, Panel::Temperature)[0].values.clone();
        assert!((temperature[7] - expected).abs() < 1e-9 * expected);
        assert!(read.unit.is_none());
        md.set_unit(VelocityUnit::AngstromPerPs);
        let slow = md.curves(&read, Panel::Temperature)[0].values.clone();
        assert!((slow[7] / expected - 1e-6).abs() < 1e-12);
    }

    #[test]
    fn averages_are_over_the_range() {
        let file = Temp::new("range", &moving(41));
        let run = file.open();
        let mut md = view(&run, 100.0);
        md.asked = Some([1.0, 2.0]);
        md.finish().unwrap();
        let axis = md.axis().unwrap();
        assert_eq!((axis.unit, md.frames()), ("ps", [10, 20]));
        assert_eq!(md.range_text(&axis), "1.0–2.0 ps");
        let energy = md.averages(&Palette::PAPER).remove(0);
        assert_eq!((energy.panel, energy.spread.mean), (Panel::Energy, -15.0));
        // Limits keep apart and inside the run; the whole run is no range.
        md.set_frames([30, 30]);
        assert_eq!(md.frames(), [30, 31]);
        md.set_frames([99, 99]);
        assert_eq!(md.frames(), [39, 40]);
        md.set_frames([0, 99]);
        assert_eq!(md.range, None);

        // Drawn: what is outside the range apart from what is inside.
        md.set_frames([10, 20]);
        let plots = md.time_plots(&axis, axis.span(), &Palette::PAPER);
        assert_eq!(plots.len(), md.panels().len());
        assert!(!md.panels().contains(&Panel::Total), "off at first");
        let ends = |layer: &Layer| match &layer.mark {
            Mark::Line { points, .. } => [points[0][0], points[points.len() - 1][0]],
            _ => panic!("a line"),
        };
        let drawn: Vec<[f64; 2]> = plots[0].layers.iter().map(ends).collect();
        assert_eq!(drawn, [[0.0, 1.0], [2.0, 4.0], [1.0, 2.0], [1.0, 2.0]]);

        // Another tab's run and back: the range is kept.
        let other = file.open();
        md.set_source(Some((&other, &BondSettings::default(), 100.0)));
        assert!(md.range.is_none() && md.run.is_none());
        md.set_source(Some((&run, &BondSettings::default(), 100.0)));
        assert_eq!(md.range, Some([10, 20]));
        md.set_source(None);
        assert!(!md.has_source() && !md.update());
    }

    #[test]
    fn displacements_and_distributions_follow_the_settings() {
        let file = Temp::new("msd", &moving(41));
        let run = file.open();
        let mut md = view(&run, 100.0);
        md.page = Page::Msd;
        md.msd_settings.still = false;
        md.finish().unwrap();
        let axis = md.axis().unwrap();
        let lags = md.lags(&axis).unwrap();
        // 5 Å/ps for the hydrogens: (5 t)², which is no diffusion but t².
        let msd = md.msd.clone().unwrap();
        assert_eq!(lags.len(), 21);
        let (element, count, h) = &msd.elements[0];
        assert_eq!((element.symbol(), *count), ("H", 2));
        assert!(lags.iter().zip(h).all(|(t, v)| (v - (5.0 * t).powi(2)).abs() < 1e-6));
        let fit = md.fits(&axis)[0].unwrap();
        assert!((fit.exponent - 2.0).abs() < 1e-6 && !fit.is_bound());
        assert!(md.fits(&axis)[1].is_none_or(|f| f.is_bound()), "argon stays");
        assert!(md.msd_plot(&axis, &Palette::PAPER).unwrap().layers.len() >= 3);
        let csv = md.msd_csv().unwrap();
        assert!(csv.starts_with("# Mean squared displacement of run.xyz, Å²\n"), "{csv}");
        assert!(csv.contains("\ndt_ps,H,Ar,all\n"));

        // Across x nothing moves.
        md.msd_settings.directions = Directions::Normal;
        md.finish().unwrap();
        assert!(md.msd.as_ref().unwrap().total.iter().all(|v| *v < 1e-12));

        md.page = Page::Rdf;
        md.finish().unwrap();
        let Some(Ok((rdf, frames))) = &md.rdf else { panic!("a distribution") };
        let peak = rdf.partials[0].g.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap();
        assert!((rdf.r[peak.0] - 0.8).abs() < 0.03 && *frames == 41);
        assert!(md.rdf_csv().unwrap().contains("run.xyz, mean of 41 frames in 0.0–4.0 ps"));
    }

    #[test]
    fn tables_have_a_row_per_frame() {
        let file = Temp::new("csv", &moving(5));
        let run = file.open();
        let mut md = view(&run, 0.0);
        md.finish().unwrap();
        let csv = md.time_csv().unwrap();
        let rows: Vec<&str> = csv.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows[0],
            "frame,step,time_fs,potential_eV,kinetic_eV,temperature_K,H-H_mean_A,H-H_min_A,H-H_max_A"
        );
        // Neither steps nor a time step: both columns stay empty.
        assert!(rows[2].starts_with("2,,,-1.000000,"), "{}", rows[2]);
    }

    #[test]
    fn uneven_frames_are_counted_from_the_first() {
        // Steps 0, 1, 2, 3, 10.
        let mut text = String::new();
        for (k, step) in [0, 1, 2, 3, 10].into_iter().enumerate() {
            let _ = writeln!(
                text,
                "ITEM: TIMESTEP\n{step}\nITEM: NUMBER OF ATOMS\n1\n\
                 ITEM: BOX BOUNDS pp pp pp\n0 10\n0 10\n0 10\n\
                 ITEM: ATOMS id element x y z\n1 Ar {k} 0 0"
            );
        }
        let file = Temp::new("uneven", "");
        let path = file.0.join("run.lammpstrj");
        std::fs::write(&path, text).unwrap();
        let run = Trajectory::open(&path, &ReadOptions::default()).unwrap();
        run.index(&AtomicBool::new(false)).unwrap();
        let mut md = view(&Arc::new(run), 1.0);
        md.page = Page::Msd;
        md.msd_settings.still = false;
        md.finish().unwrap();
        assert!(md.uneven());
        let axis = md.axis().unwrap();
        assert_eq!(md.lags(&axis).unwrap(), [0.0, 1.0, 2.0, 3.0, 10.0]);
        let total = &md.msd.as_ref().unwrap().total;
        assert!(total.iter().zip([0.0, 1.0, 4.0, 9.0, 16.0]).all(|(a, b)| (a - b).abs() < 1e-9));
        assert!(!md.has(Panel::Energy) && !md.has(Panel::Temperature) && !md.has(Panel::Bonds));
    }
}
