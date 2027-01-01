//! Vibrational modes of a tab opened from a phonopy file or from the output
//! of a program that calculated them: the settings of the MODES tab, and the mode shown as a trajectory of one period, computed
//! frame by frame, with its displacement pattern as a vector column for
//! the arrows.

use std::sync::Arc;

use anyhow::Context as _;
use glam::DVec3;
use mergen3d_core::modes::{Amplitude, ComplexVectors, commensurate, modulation};
use mergen3d_core::{Column, ColumnData};
use mergen3d_io::phonopy::{THZ_TO_INVERSE_CM, THZ_TO_MEV};
use mergen3d_io::{
    Calculation, Frame, FrameSource, PhononKind, Phonons, Trajectory, TrajectoryFormat, columns,
};
use rayon::prelude::*;
use serde_json::{Value, json};

use crate::playback::{PlaybackSettings, Repeat};
use crate::project::{self, ProjectModes};
use crate::scene::{self, Scene};

/// Largest displacement a mode starts with, in Å.
pub const DEFAULT_AMPLITUDE: f64 = 0.5;
pub const AMPLITUDE_RANGE: std::ops::RangeInclusive<f64> = 0.01..=5.0;
/// Frames of one period a mode starts with: a second at 30 fps.
pub const DEFAULT_FRAMES: u32 = 30;
pub const FRAMES_RANGE: std::ops::RangeInclusive<u32> = 4..=600;
/// Most cells along an axis the supercell multiple may add.
pub const MAX_MULTIPLE: u32 = 20;

/// The unit frequencies are shown in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FrequencyUnit {
    #[default]
    Thz,
    InverseCm,
    Mev,
}

impl FrequencyUnit {
    pub const ALL: [Self; 3] = [Self::Thz, Self::InverseCm, Self::Mev];

    pub fn name(self) -> &'static str {
        match self {
            Self::Thz => "THz",
            Self::InverseCm => "cm⁻¹",
            Self::Mev => "meV",
        }
    }

    /// The unit the frequencies of `phonons` are first shown in: chemists
    /// count a molecule's in cm⁻¹.
    pub fn usual(phonons: &Phonons) -> Self {
        if phonons.is_molecule() { Self::InverseCm } else { Self::Thz }
    }

    /// For projects and the command line.
    pub fn key(self) -> &'static str {
        match self {
            Self::Thz => "thz",
            Self::InverseCm => "cm-1",
            Self::Mev => "mev",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.key().eq_ignore_ascii_case(key))
    }

    /// A frequency in THz in this unit.
    pub fn convert(self, thz: f64) -> f64 {
        match self {
            Self::Thz => thz,
            Self::InverseCm => thz * THZ_TO_INVERSE_CM,
            Self::Mev => thz * THZ_TO_MEV,
        }
    }

    /// A frequency in THz written in this unit: `5.124`, `170.9`.
    pub fn format(self, thz: f64) -> String {
        let value = self.convert(thz);
        // Imaginary frequencies phonopy writes as negative.
        let value = if value.abs() < 5e-5 { 0.0 } else { value };
        match self {
            Self::Thz | Self::Mev => format!("{value:.3}"),
            Self::InverseCm => format!("{value:.1}"),
        }
    }
}

/// Which mode: a q-point and a band, both from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModeKey {
    pub q: usize,
    pub band: usize,
}

/// How the mode shown is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct ModeSettings {
    /// The largest displacement of any atom, in Å.
    pub amplitude: f64,
    /// Phase of the reference component, in degrees.
    pub phase: f64,
    /// Frames of one period.
    pub frames: u32,
    /// The supercell is the smallest that fits q times these.
    pub multiples: [u32; 3],
    /// Arrows show the displacement pattern.
    pub arrows: bool,
    pub unit: FrequencyUnit,
}

impl Default for ModeSettings {
    fn default() -> Self {
        Self {
            amplitude: DEFAULT_AMPLITUDE,
            phase: 0.0,
            frames: DEFAULT_FRAMES,
            multiples: [1; 3],
            arrows: true,
            unit: FrequencyUnit::Thz,
        }
    }
}

impl ModeSettings {
    pub fn to_json(&self) -> Value {
        json!({
            "amplitude": self.amplitude,
            "phase": self.phase,
            "frames": self.frames,
            "multiples": self.multiples,
            "arrows": self.arrows,
            "unit": self.unit.key(),
        })
    }

    pub fn from_json(value: &Value) -> Self {
        let d = Self::default();
        let multiples = value["multiples"]
            .as_array()
            .filter(|m| m.len() == 3)
            .map(|m| {
                [0, 1, 2]
                    .map(|i| m[i].as_u64().map_or(1, |n| n.clamp(1, MAX_MULTIPLE.into()) as u32))
            })
            .unwrap_or(d.multiples);
        Self {
            amplitude: value["amplitude"]
                .as_f64()
                .map_or(d.amplitude, |a| a.clamp(*AMPLITUDE_RANGE.start(), *AMPLITUDE_RANGE.end())),
            phase: value["phase"].as_f64().unwrap_or(d.phase),
            frames: value["frames"]
                .as_u64()
                .map_or(d.frames, |n| (n as u32).clamp(*FRAMES_RANGE.start(), *FRAMES_RANGE.end())),
            multiples,
            arrows: value["arrows"].as_bool().unwrap_or(d.arrows),
            unit: value["unit"].as_str().and_then(FrequencyUnit::from_key).unwrap_or(d.unit),
        }
    }
}

/// How a mode plays: one period a second, looping, with the bonds of the
/// first frame.
pub fn playback() -> PlaybackSettings {
    PlaybackSettings {
        fps: DEFAULT_FRAMES as f32,
        repeat: Repeat::Loop,
        keep_bonds: true,
        ..PlaybackSettings::default()
    }
}

/// The modes of a tab, as the MODES tab shows them.
#[derive(Clone, Debug)]
pub struct ModesPanel {
    pub phonons: Arc<Phonons>,
    pub settings: ModeSettings,
    /// The q-point whose bands are listed.
    pub selected_q: usize,
    /// The mode drawn, if any.
    pub shown: Option<ModeKey>,
    /// The supercell of the mode drawn, and whether q fits it exactly.
    pub supercell: Option<([u32; 3], bool)>,
    /// Why the last mode could not be shown.
    pub error: Option<String>,
}

impl ModesPanel {
    pub fn new(phonons: Arc<Phonons>) -> Self {
        let unit = FrequencyUnit::usual(&phonons);
        Self {
            phonons,
            settings: ModeSettings { unit, ..ModeSettings::default() },
            selected_q: 0,
            shown: None,
            supercell: None,
            error: None,
        }
    }
}

/// q as the window writes it: `(0.5, 0, 0.333)`.
pub fn q_text(q: DVec3) -> String {
    let c = |x: f64| {
        let x = if x.abs() < 5e-8 { 0.0 } else { x };
        let s = format!("{x:.4}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".to_owned() } else { s.to_owned() }
    };
    format!("({}, {}, {})", c(q.x), c(q.y), c(q.z))
}

/// A mode's title: `X (0.5, 0, 0.5) · band 3 · 3.980 THz`, or for those of
/// an output file, all at Γ, `mode 7 · 1595.1 cm⁻¹`.
pub fn mode_title(phonons: &Phonons, key: ModeKey, unit: FrequencyUnit) -> String {
    let Some(point) = phonons.qpoints.get(key.q) else { return String::new() };
    let label = point.label.as_deref().map(|l| format!("{l} ")).unwrap_or_default();
    let frequency = point.frequencies.get(key.band).copied().unwrap_or(0.0);
    if matches!(phonons.kind, PhononKind::Calculation(_)) {
        return format!("mode {} · {} {}", key.band + 1, unit.format(frequency), unit.name());
    }
    format!(
        "{label}{} · band {} · {} {}",
        q_text(point.q),
        key.band + 1,
        unit.format(frequency),
        unit.name()
    )
}

/// One period of a mode: frame `k` of `n` shows the displacement at phase
/// angle 2πk/n.
#[derive(Debug)]
struct ModeFrames {
    rest: Vec<DVec3>,
    displacement: ComplexVectors,
    frames: usize,
}

impl FrameSource for ModeFrames {
    fn frame(&self, i: usize) -> Frame {
        let theta = std::f64::consts::TAU * i as f64 / self.frames as f64;
        let (sin, cos) = theta.sin_cos();
        let d = &self.displacement;
        let positions = self
            .rest
            .par_iter()
            .zip(d.re.par_iter().zip(&d.im))
            .map(|(&p, (&re, &im))| p + re * cos + im * sin)
            .collect();
        // The strip shows the phase angle instead of a step.
        Frame { positions, ..Frame::default() }
    }
}

/// What a mode's trajectory was made with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModeMade {
    pub counts: [u32; 3],
    /// q fits the supercell exactly.
    pub exact: bool,
}

/// A mode of `phonons` as a trajectory of one period in its supercell.
pub fn mode_trajectory(
    phonons: &Phonons,
    key: ModeKey,
    settings: &ModeSettings,
) -> anyhow::Result<(Arc<Trajectory>, ModeMade)> {
    let point = phonons.qpoints.get(key.q).context("there is no such q-point")?;
    anyhow::ensure!(key.band < phonons.band_count(), "there is no band {}", key.band + 1);
    let eigenvectors = phonons.eigenvectors(key.q)?;
    let fit = commensurate(point.q);
    let counts = match phonons.is_molecule() {
        true => [1; 3],
        false => [0, 1, 2].map(|i| fit.counts[i] * settings.multiples[i].max(1)),
    };
    let primitive = phonons.structure();
    let mut made = modulation(
        &primitive,
        &phonons.cell.masses,
        fit.q,
        &eigenvectors[key.band],
        counts,
        settings.phase,
        Amplitude::Largest(settings.amplitude),
    )?;
    let mut warnings = Vec::new();
    if !fit.exact {
        warnings.push(format!(
            "q = {} does not repeat in a supercell of up to {} cells along an axis; it is shown \
             as {} in {} × {} × {} cells",
            q_text(point.q),
            mergen3d_core::modes::MAX_DENOMINATOR,
            q_text(fit.q),
            counts[0],
            counts[1],
            counts[2]
        ));
    }
    let pattern = made.displacement.at(0.0);
    made.supercell.title = mode_title(phonons, key, settings.unit);
    made.supercell.columns.retain(|c| c.name != columns::MODE_DISPLACEMENT);
    made.supercell.columns.push(Column {
        name: columns::MODE_DISPLACEMENT.into(),
        data: ColumnData::Real {
            width: 3,
            values: pattern.iter().flat_map(|v| v.to_array()).collect(),
        },
    });
    let frames = settings.frames.clamp(*FRAMES_RANGE.start(), *FRAMES_RANGE.end()) as usize;
    let source = ModeFrames {
        rest: made.supercell.atoms.positions().to_vec(),
        displacement: made.displacement,
        frames,
    };
    let trajectory = Trajectory::computed(
        TrajectoryFormat::Mode,
        phonons.path.clone(),
        made.supercell,
        frames,
        Arc::new(source),
        warnings,
    );
    Ok((Arc::new(trajectory), ModeMade { counts, exact: fit.exact }))
}

/// A project's modes opened again: the file, what was saved, and the mode
/// it showed, made again.
#[derive(Debug)]
pub struct ReopenedModes {
    pub phonons: Arc<Phonons>,
    pub saved: ProjectModes,
    pub mode: Option<(Arc<Trajectory>, ModeMade)>,
}

/// Opens again the phonopy file whose modes a project's tab showed, or takes
/// them from its `calculation`, and makes the mode it showed: its supercell
/// at rest replaces the record the project kept. What fails is noted, and
/// the record stays.
pub fn reopen(
    opened: &mut project::Opened,
    calculation: Option<&Calculation>,
) -> Option<ReopenedModes> {
    let saved = opened.rest.modes.clone()?;
    if opened.rest.calculation.as_ref().is_some_and(|c| c.path == saved.path)
        && calculation.is_none()
    {
        // Noted when the calculation could not be opened.
        return None;
    }
    let phonons = match calculation.and_then(Phonons::of_calculation) {
        Some(phonons) => Ok(phonons),
        None => Phonons::open(&saved.path),
    };
    let phonons = match phonons {
        Ok(phonons) => Arc::new(phonons),
        Err(error) => {
            opened.rest.notes.push(format!(
                "the phonopy file {} could not be opened ({error}): the cell is shown as saved",
                saved.path.display()
            ));
            return None;
        }
    };
    let mode = saved.shown.and_then(|key| match mode_trajectory(&phonons, key, &saved.settings) {
        Ok((trajectory, made)) => {
            let mut scene = Scene::from_trajectory(&trajectory);
            let (bonds, boundary) = (opened.first.bond_settings.clone(), opened.first.options);
            if bonds != scene.bond_settings || boundary != scene.options {
                let built = scene::build(&scene.structure, None, bonds, boundary);
                scene.apply(built);
            }
            opened.first = scene;
            Some((trajectory, made))
        }
        Err(error) => {
            opened.rest.notes.push(format!(
                "mode {}:{} of {} could not be shown ({error:#}): the cell is shown as saved",
                key.q + 1,
                key.band + 1,
                saved.path.display()
            ));
            None
        }
    });
    Some(ReopenedModes { phonons, saved, mode })
}

/// `--mode Q:BAND` (both from 1) as a key.
pub fn parse_mode(text: &str) -> Result<ModeKey, String> {
    let (q, band) = text.split_once(':').ok_or("give the mode as Q:BAND, e.g. 3:4")?;
    let number = |s: &str, what: &str| {
        s.trim()
            .parse::<usize>()
            .ok()
            .filter(|&n| n >= 1)
            .ok_or_else(|| format!("the {what} of --mode is counted from 1, not {s:?}"))
    };
    Ok(ModeKey { q: number(q, "q-point")? - 1, band: number(band, "band")? - 1 })
}

/// `--mode-supercell 2x2x1` as multiples.
pub fn parse_multiples(text: &str) -> Result<[u32; 3], String> {
    let parts: Vec<&str> = text.split(['x', 'X', ',', '×']).map(str::trim).collect();
    let numbers: Vec<u32> = parts
        .iter()
        .map(|p| p.parse::<u32>().ok().filter(|n| (1..=MAX_MULTIPLE).contains(n)))
        .collect::<Option<_>>()
        .ok_or_else(|| format!("give three whole numbers from 1 to {MAX_MULTIPLE}, e.g. 2x2x1"))?;
    <[u32; 3]>::try_from(numbers).map_err(|_| "give three numbers, e.g. 2x2x1".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn phonons(path: &str) -> Phonons {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../io/tests/phonopy").join(path);
        Phonons::open(&path).unwrap()
    }

    #[test]
    fn units_convert_and_format() {
        assert_eq!(FrequencyUnit::Thz.format(5.12345), "5.123");
        assert_eq!(FrequencyUnit::InverseCm.format(1.0), "33.4");
        assert_eq!(FrequencyUnit::Mev.format(1.0), "4.136");
        assert_eq!(FrequencyUnit::Thz.format(-1e-7), "0.000");
        assert_eq!(FrequencyUnit::Thz.format(-1.503), "-1.503");
        assert_eq!(FrequencyUnit::from_key("CM-1"), Some(FrequencyUnit::InverseCm));
    }

    #[test]
    fn settings_round_trip() {
        let settings = ModeSettings {
            amplitude: 0.3,
            phase: 45.0,
            frames: 60,
            multiples: [2, 1, 3],
            arrows: false,
            unit: FrequencyUnit::Mev,
        };
        assert_eq!(ModeSettings::from_json(&settings.to_json()), settings);
        let wild = json!({ "amplitude": 99.0, "frames": 1, "multiples": [0, 50, 2] });
        let read = ModeSettings::from_json(&wild);
        assert_eq!(read.amplitude, 5.0);
        assert_eq!(read.frames, 4);
        assert_eq!(read.multiples, [1, 20, 2]);
    }

    #[test]
    fn command_line_modes_parse() {
        assert_eq!(parse_mode("3:4"), Ok(ModeKey { q: 2, band: 3 }));
        assert!(parse_mode("0:1").is_err());
        assert!(parse_mode("3").is_err());
        assert_eq!(parse_multiples("2x2x1"), Ok([2, 2, 1]));
        assert_eq!(parse_multiples("1,3,1"), Ok([1, 3, 1]));
        assert!(parse_multiples("2x2").is_err());
        assert!(parse_multiples("0x1x1").is_err());
    }

    #[test]
    fn q_points_read_short() {
        assert_eq!(q_text(DVec3::new(0.5, 0.0, 1.0 / 3.0)), "(0.5, 0, 0.3333)");
        assert_eq!(q_text(DVec3::new(-0.0, -0.25, 0.0)), "(0, -0.25, 0)");
    }

    #[test]
    fn a_mode_plays_one_period() {
        let phonons = phonons("nacl/qpoints.yaml");
        // X = (½, 0, ½), band 3.
        let key = ModeKey { q: 1, band: 2 };
        let settings = ModeSettings { amplitude: 0.4, frames: 12, ..ModeSettings::default() };
        let (trajectory, made) = mode_trajectory(&phonons, key, &settings).unwrap();
        assert_eq!(made.counts, [2, 1, 2]);
        assert!(made.exact);
        assert_eq!(trajectory.format, TrajectoryFormat::Mode);
        assert_eq!(trajectory.frame_count(), 12);
        assert_eq!(trajectory.atom_count(), 8);
        let rest = trajectory.first.atoms.positions().to_vec();
        let largest = |frame: &Frame| {
            frame.positions.iter().zip(&rest).map(|(p, r)| (*p - *r).length()).fold(0.0, f64::max)
        };
        let first = trajectory.frame(0).unwrap();
        assert!((largest(&first) - 0.4).abs() < 1e-9, "{}", largest(&first));
        // Half a period on, every atom is on the other side.
        let half = trajectory.frame(6).unwrap();
        for ((a, b), r) in first.positions.iter().zip(&half.positions).zip(&rest) {
            assert!(((*a - *r) + (*b - *r)).length() < 1e-9);
        }
        assert!(trajectory.frame(12).is_err());
        let column = trajectory.first.column(columns::MODE_DISPLACEMENT).unwrap();
        assert_eq!(column.data.rows(), 8);
        assert!(trajectory.first.title.contains("band 3"), "{}", trajectory.first.title);
        // Twice as many cells along a.
        let wider = ModeSettings { multiples: [2, 1, 1], ..settings };
        let (trajectory, made) = mode_trajectory(&phonons, key, &wider).unwrap();
        assert_eq!(made.counts, [4, 1, 2]);
        assert_eq!(trajectory.atom_count(), 16);
    }

    #[test]
    fn a_molecules_mode_plays_without_a_cell() {
        let text = "
                                 * O   R   C   A *
CARTESIAN COORDINATES (ANGSTROEM)
---------------------------------
  H      0.000000    0.000000    0.000000
  H      0.000000    0.000000    0.750000

CARTESIAN COORDINATES (A.U.)
  NO LB      ZA    FRAG     MASS         X           Y           Z
   0 H     1.0000    0     1.008    0.000000    0.000000    0.000000
   1 H     1.0000    0     1.008    0.000000    0.000000    1.417295

FINAL SINGLE POINT ENERGY        -1.170000000000

VIBRATIONAL FREQUENCIES
     0:    4400.00 cm**-1

NORMAL MODES
                  0
      0       0.000000
      1       0.000000
      2       0.707107
      3       0.000000
      4       0.000000
      5      -0.707107
";
        let calculation = Calculation::read_str(text).unwrap();
        let phonons = Phonons::of_calculation(&calculation).unwrap();
        let panel = ModesPanel::new(std::sync::Arc::new(phonons));
        assert_eq!(panel.settings.unit, FrequencyUnit::InverseCm);
        let key = ModeKey { q: 0, band: 0 };
        // A supercell asked for means nothing here.
        let settings = ModeSettings { multiples: [2, 2, 2], frames: 8, ..panel.settings.clone() };
        let (trajectory, made) = mode_trajectory(&panel.phonons, key, &settings).unwrap();
        assert_eq!((made.counts, trajectory.atom_count()), ([1; 3], 2));
        assert!(trajectory.first.lattice.is_none());
        let frame = trajectory.frame(0).unwrap();
        let length = frame.positions[1].z - frame.positions[0].z;
        assert!((length - (0.75 - 2.0 * settings.amplitude)).abs() < 1e-9, "{length}");
        assert_eq!(mode_title(&panel.phonons, key, settings.unit), "mode 1 · 4400.0 cm⁻¹");
    }

    #[test]
    fn projects_show_the_mode_again() {
        let dir =
            std::env::temp_dir().join(format!("mergen3d-modes-project-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../io/tests/phonopy/nacl");
        // qpoints.yaml takes its cell from band.yaml beside it.
        for name in ["qpoints.yaml", "band.yaml"] {
            std::fs::copy(fixtures.join(name), dir.join(name)).unwrap();
        }
        let phonons = Phonons::open(&dir.join("qpoints.yaml")).unwrap();
        let key = ModeKey { q: 1, band: 2 };
        let settings = ModeSettings { amplitude: 0.3, frames: 20, ..ModeSettings::default() };
        let (trajectory, _) = mode_trajectory(&phonons, key, &settings).unwrap();
        let scene = Scene::from_trajectory(&trajectory);
        let saved = ProjectModes {
            path: phonons.path.clone(),
            selected_q: 1,
            shown: Some(key),
            settings: settings.clone(),
            frame: 5,
            playback: Some(playback()),
        };
        let project = project::Project {
            phases: vec![project::ProjectPhase::of(&scene, Default::default())],
            view: json!({}),
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: None,
            modes: Some(saved.clone()),
        };
        let path = dir.join("modes.mergen");
        assert!(project::write(&path, &project).unwrap().is_empty());
        let mut opened = project::open(&path).unwrap();
        assert_eq!(opened.rest.modes.as_ref(), Some(&saved));
        let again = reopen(&mut opened, None).unwrap();
        let (trajectory, made) = again.mode.unwrap();
        assert_eq!((made.counts, trajectory.frame_count()), ([2, 1, 2], 20));
        assert_eq!(opened.first.atom_count(), 8);
        assert!(opened.first.from_trajectory && opened.rest.notes.is_empty());
        // Without the file, the cell saved is shown.
        std::fs::remove_file(dir.join("qpoints.yaml")).unwrap();
        let mut opened = project::open(&path).unwrap();
        assert!(reopen(&mut opened, None).is_none());
        assert!(opened.rest.notes[0].contains("could not be opened"), "{:?}", opened.rest.notes);
        assert_eq!(opened.first.atom_count(), 8);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn modes_without_eigenvectors_say_so() {
        let phonons = phonons("cscl/band.yaml");
        let error = mode_trajectory(&phonons, ModeKey { q: 0, band: 3 }, &ModeSettings::default())
            .unwrap_err();
        assert!(format!("{error:#}").contains("--eigvecs"));
    }
}
