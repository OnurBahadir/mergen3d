//! Project files (`.mergen`): a ZIP archive of `project.json`, which holds a
//! tab's phases (placement, style, boundary, bond rules) and its view
//! (isosurfaces included), and of the files the phases came from, byte for
//! byte, so a project opens on any machine: volumetric data travels in its
//! CHGCAR, cube or XSF file, as does a second file the isosurfaces are
//! colored by. A structure edited or built here travels as an exact record
//! ([`crate::record`]) beside the file it came from.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use glam::DVec3;
use mergen3d_core::demo::Cells;
use mergen3d_core::display::{Boundary, Completion, DisplayOptions};
use mergen3d_core::{BondRule, BondRules, Element, Quantity, Structure, Volume};
use mergen3d_io::{Format, VolumeFormat};
use serde_json::{Value, json};

use crate::arithmetic::{self, DerivedField};
use crate::calculation::StepValue;
use crate::isosurfaces::VolumeFile;
use crate::modes::{ModeKey, ModeSettings};
use crate::phases::{Phase, PhaseSettings, Placement};
use crate::playback::PlaybackSettings;
use crate::record;
use crate::scene::{self, AtomStyle, BondSettings, Scene};

/// File name extension of projects.
pub const EXTENSION: &str = "mergen";
/// `format` of `project.json`.
const FORMAT: &str = "mergen3d-project";
/// Version of `project.json` this build writes and reads in full: 2 adds
/// isosurfaces and the file they are colored by; 3 slices, fields made by
/// formulas (and their files) and volume rendering; 4 structures edited or
/// built here, as exact records; 5 the trajectory a tab plays; 6 the
/// vibrational modes of a tab opened from a phonopy file; 7 the output file
/// of a program whose steps a tab shows.
pub const VERSION: u64 = 7;
const SETTINGS: &str = "project.json";

/// Whether `path` names a project file.
pub fn is_project(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Where a phase's structure comes from.
#[derive(Clone, Debug)]
pub enum Source {
    Demo(Cells),
    /// Structure `block` of a file. Its bytes are kept if the scene came
    /// from a project, else read from `path` when saving; if that fails,
    /// `structure` is written instead.
    File {
        name: String,
        path: Option<PathBuf>,
        block: usize,
        bytes: Option<Arc<[u8]>>,
        structure: Arc<Structure>,
        /// The file's volumetric data, kept with `structure` if need be.
        volume: Option<Arc<Volume>>,
    },
    /// Built here: there is only its record.
    Built {
        name: String,
    },
}

impl Source {
    pub fn of(scene: &Scene) -> Self {
        match scene.info.demo_supercell {
            Some(cells) => Source::Demo(cells),
            // A trajectory's frame: not its file's first structure.
            None if scene.from_trajectory => Source::Built { name: scene.info.name.clone() },
            None if scene.path.is_none() && scene.bytes.is_none() => {
                Source::Built { name: scene.info.name.clone() }
            }
            None => Source::File {
                name: scene.info.name.clone(),
                path: scene.path.clone(),
                block: scene.block,
                bytes: scene.bytes.clone(),
                structure: scene.structure.clone(),
                volume: scene.volume.clone(),
            },
        }
    }
}

/// A structure edited or built here, as a project keeps it: exactly, and
/// where its volumetric grid went (the grid follows a changed cell).
#[derive(Clone, Debug)]
pub struct Edited {
    pub structure: Arc<Structure>,
    /// The grid's corner and edges (Å).
    pub grid: Option<(DVec3, [DVec3; 3])>,
}

/// A phase as a project keeps it.
#[derive(Clone, Debug)]
pub struct ProjectPhase {
    pub source: Source,
    /// The structure as edited, if it no longer is its source's.
    pub edited: Option<Edited>,
    pub options: DisplayOptions,
    pub bond_settings: BondSettings,
    /// The first phase's style is the view's, so its `style` is unused.
    pub settings: PhaseSettings,
}

impl ProjectPhase {
    pub fn of(scene: &Scene, settings: PhaseSettings) -> Self {
        let source = Source::of(scene);
        let edited = (scene.edited || matches!(source, Source::Built { .. })).then(|| Edited {
            structure: scene.structure.clone(),
            grid: scene.volume.as_ref().map(|v| (v.origin, v.edges)),
        });
        Self {
            source,
            edited,
            options: scene.options,
            bond_settings: scene.bond_settings.clone(),
            settings,
        }
    }
}

/// The trajectory a tab plays: where it is (it is not copied into the
/// project), the frame shown and how it plays. The frame shown is also kept
/// as the first phase's record, shown if the trajectory cannot be opened.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectTrajectory {
    pub path: PathBuf,
    pub frame: usize,
    pub settings: PlaybackSettings,
}

/// The modes of a tab opened from a phonopy file: where the file is (it
/// is not copied into the project), the q-point listed, the mode shown and
/// how, and its place in the period and playback. The cell shown is also
/// kept as the first phase's record, shown if the file cannot be opened.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectModes {
    pub path: PathBuf,
    pub selected_q: usize,
    pub shown: Option<ModeKey>,
    pub settings: ModeSettings,
    pub frame: usize,
    pub playback: Option<PlaybackSettings>,
}

impl ProjectModes {
    fn to_json(&self) -> Value {
        json!({
            "path": self.path.display().to_string(),
            "q": self.selected_q,
            "shown": self.shown.map(|k| json!({ "q": k.q, "band": k.band })),
            "settings": self.settings.to_json(),
            "frame": self.frame,
            "playback": self.playback.as_ref().map(PlaybackSettings::to_json),
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let index = |v: &Value| v.as_u64().map(|n| n as usize);
        let shown = &value["shown"];
        Some(Self {
            path: PathBuf::from(value["path"].as_str()?),
            selected_q: index(&value["q"]).unwrap_or(0),
            shown: index(&shown["q"])
                .zip(index(&shown["band"]))
                .map(|(q, band)| ModeKey { q, band }),
            settings: ModeSettings::from_json(&value["settings"]),
            frame: index(&value["frame"]).unwrap_or(0),
            playback: value["playback"]
                .is_object()
                .then(|| PlaybackSettings::from_json(&value["playback"])),
        })
    }
}

/// The output file of a program a tab was opened from: where it is (it is
/// not copied into the project), the step shown and what was plotted. The
/// step's structure is also kept as the first phase's record, shown if the
/// file cannot be opened.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectCalculation {
    pub path: PathBuf,
    pub step: usize,
    pub plotted: BTreeSet<StepValue>,
}

impl ProjectCalculation {
    fn to_json(&self) -> Value {
        json!({
            "path": self.path.display().to_string(),
            "step": self.step,
            "plotted": self.plotted.iter().map(|q| q.key()).collect::<Vec<_>>(),
        })
    }

    fn from_json(value: &Value) -> Option<Self> {
        let keys: Vec<&str> =
            value["plotted"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        Some(Self {
            path: PathBuf::from(value["path"].as_str()?),
            step: value["step"].as_u64().unwrap_or(0) as usize,
            plotted: StepValue::ALL.into_iter().filter(|q| keys.contains(&q.key())).collect(),
        })
    }
}

/// What a project holds: the phases of a tab, the first being the
/// structure it opened, and its view settings (see
/// [`crate::ui::UiState::project_view`]).
#[derive(Clone, Debug)]
pub struct Project {
    pub phases: Vec<ProjectPhase>,
    pub view: Value,
    /// Another file's data the isosurfaces are colored by.
    pub color_volume: Option<VolumeFile>,
    /// Files opened for formulas, and the fields made by formulas, which
    /// are made again on opening.
    pub operand_files: Vec<VolumeFile>,
    pub derived: Vec<DerivedField>,
    pub calculation: Option<ProjectCalculation>,
    pub trajectory: Option<ProjectTrajectory>,
    pub modes: Option<ProjectModes>,
}

/// A project as opened: its scenes built, with the saved boundaries and
/// bond rules.
#[derive(Debug)]
pub struct Opened {
    pub first: Scene,
    pub rest: OpenedRest,
}

/// What an opened project adds to its first scene.
#[derive(Debug)]
pub struct OpenedRest {
    pub first_visible: bool,
    pub phases: Vec<Phase>,
    pub view: Value,
    pub color_volume: Option<VolumeFile>,
    pub operand_files: Vec<VolumeFile>,
    /// Fields to make again over the first scene's data, in order.
    pub derived: Vec<DerivedField>,
    pub calculation: Option<ProjectCalculation>,
    pub trajectory: Option<ProjectTrajectory>,
    pub modes: Option<ProjectModes>,
    /// What could not be read as saved.
    pub notes: Vec<String>,
}

/// Writes `project` to `path`, replacing it only once the whole file is
/// written. Returns notes on what could not be kept as it was.
pub fn write(path: &Path, project: &Project) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut phases = Vec::new();
    for (k, phase) in project.phases.iter().enumerate() {
        let mut source = match &phase.source {
            Source::Demo(cells) => json!({ "demo": cells }),
            Source::Built { name } => json!({ "name": name }),
            Source::File { name, path: original, block, bytes, structure, volume } => {
                let kept = bytes
                    .as_deref()
                    .map(<[u8]>::to_vec)
                    .or_else(|| original.as_ref().and_then(|p| std::fs::read(p).ok()));
                let (file_name, data, block) = match kept {
                    Some(data) => (name.clone(), data, *block),
                    // The record alone holds an edited structure.
                    None if phase.edited.is_some() && volume.is_none() => {
                        let original = original.as_ref().map(|p| p.display().to_string());
                        let source = json!({ "name": name, "path": original });
                        phases.push(phase_json(phase, with_record(source, k, phase, &mut files)));
                        continue;
                    }
                    None => {
                        // The file is gone: keep the structure (and its
                        // data) as shown.
                        let (file_name, text, note) =
                            rewritten(name, structure, volume.as_deref())?;
                        notes.push(note);
                        (file_name, text.into_bytes(), 0)
                    }
                };
                // A file several phases came from is kept once.
                let entry = match files.iter().find(|(_, d)| *d == data) {
                    Some((entry, _)) => entry.clone(),
                    None => {
                        let entry = format!("structures/{}/{file_name}", k + 1);
                        files.push((entry.clone(), data));
                        entry
                    }
                };
                let original = original.as_ref().map(|p| p.display().to_string());
                json!({ "file": entry, "path": original, "block": block })
            }
        };
        source = with_record(source, k, phase, &mut files);
        phases.push(phase_json(phase, source));
    }
    let mut color_volume = Value::Null;
    if let Some(other) = &project.color_volume {
        let name = other.name();
        let kept =
            other.bytes.as_deref().map(<[u8]>::to_vec).or_else(|| std::fs::read(&other.path).ok());
        match kept {
            Some(data) => {
                let entry = format!("volumes/{name}");
                files.push((entry.clone(), data));
                color_volume = json!({ "file": entry, "path": other.path.display().to_string() });
            }
            None => notes.push(format!(
                "{name} could not be read again: the isosurfaces are not colored by it in the project"
            )),
        }
    }
    let mut operand_files = Vec::new();
    for (k, file) in project.operand_files.iter().enumerate() {
        let name = file.name();
        let kept =
            file.bytes.as_deref().map(<[u8]>::to_vec).or_else(|| std::fs::read(&file.path).ok());
        match kept {
            Some(data) => {
                let entry = format!("volumes/operands/{}/{name}", k + 1);
                files.push((entry.clone(), data));
                operand_files
                    .push(json!({ "file": entry, "path": file.path.display().to_string() }));
            }
            None => {
                notes.push(format!(
                    "{name} could not be read again: fields made from it are not kept"
                ));
                operand_files.push(Value::Null);
            }
        }
    }
    let settings = json!({
        "format": FORMAT,
        "version": VERSION,
        "app": concat!("MERGEN3D ", env!("CARGO_PKG_VERSION")),
        "phases": phases,
        "view": project.view,
        "color_volume": color_volume,
        "arithmetic": {
            "files": operand_files,
            "fields": arithmetic::recipes_json(&project.derived),
        },
        "calculation": project.calculation.as_ref().map(ProjectCalculation::to_json),
        "trajectory": project.trajectory.as_ref().map(|t| json!({
            "path": t.path.display().to_string(),
            "frame": t.frame,
            "settings": t.settings.to_json(),
        })),
        "modes": project.modes.as_ref().map(ProjectModes::to_json),
    });
    let text = serde_json::to_string_pretty(&settings).context("could not write the settings")?;
    let mut entries: Vec<(&str, &[u8])> = vec![(SETTINGS, text.as_bytes())];
    entries.extend(files.iter().map(|(name, data)| (name.as_str(), data.as_slice())));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let zip = mergen3d_io::zip::write(&entries, now)?;
    let file_name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!(".{file_name}.mergen3d-partial"));
    std::fs::write(&temporary, zip)
        .with_context(|| format!("could not write {}", path.display()))?;
    std::fs::rename(&temporary, path)
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
        .with_context(|| format!("could not write {}", path.display()))?;
    Ok(notes)
}

/// A phase's entry in `project.json`.
fn phase_json(phase: &ProjectPhase, source: Value) -> Value {
    json!({
        "source": source,
        "boundary": boundary_json(&phase.options),
        "bonds": bonds_json(&phase.bond_settings),
        "visible": phase.settings.visible,
        "style": phase.settings.style.name(),
        "placement": placement_json(&phase.settings.placement),
    })
}

/// `source` naming the record of phase `k`'s edited structure, which joins
/// `files`, and where its grid went.
fn with_record(
    mut source: Value,
    k: usize,
    phase: &ProjectPhase,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Value {
    let Some(edited) = &phase.edited else { return source };
    let entry = format!("structures/{}/structure.json", k + 1);
    files.push((entry.clone(), record::to_bytes(&edited.structure)));
    source["edited"] = json!(entry);
    if let Some((origin, edges)) = edited.grid {
        let xyz = |v: DVec3| json!([v.x, v.y, v.z]);
        source["grid"] = json!({ "origin": xyz(origin), "edges": edges.map(xyz) });
    }
    source
}

/// A file that can no longer be read, written again from what was read:
/// its name in the project, its text and a note saying so.
fn rewritten(
    name: &str,
    structure: &Arc<Structure>,
    volume: Option<&Volume>,
) -> Result<(String, String, String)> {
    let stem = Path::new(name)
        .file_stem()
        .map_or_else(|| "structure".to_owned(), |s| s.to_string_lossy().into_owned());
    if let Some(volume) = volume {
        // VASP files say what their grid holds by name; XSF keeps the rest.
        let vasp = match volume.quantity {
            Quantity::ChargeDensity => Some("CHGCAR"),
            Quantity::Potential => Some("LOCPOT"),
            Quantity::Elf => Some("ELFCAR"),
            Quantity::Orbital | Quantity::Other => None,
        }
        .filter(|_| structure.lattice.is_some() && volume.periodic);
        let (file_name, format) = match vasp {
            Some(file) => (file.to_owned(), VolumeFormat::Vasp),
            None => (format!("{stem}.xsf"), VolumeFormat::Xsf),
        };
        if let Ok(text) = mergen3d_io::write_volume_string(structure, volume, 0, format) {
            let note = format!("{name} could not be read again: it is kept as {}", format.name());
            return Ok((file_name, text, note));
        }
    }
    let format = if structure.lattice.is_some() { Format::Cif } else { Format::Xyz };
    let text = mergen3d_io::write_string(std::slice::from_ref(structure), format)
        .with_context(|| format!("could not write {name} as {format}"))?;
    let lost = if volume.is_some() { ", without its volumetric data" } else { "" };
    let note = format!("{name} could not be read again: it is kept as {format}{lost}");
    Ok((format!("{stem}.{}", format.extensions()[0]), text, note))
}

/// Reads a project and builds its scenes.
pub fn open(path: &Path) -> Result<Opened> {
    let bytes =
        std::fs::read(path).with_context(|| format!("could not open {}", path.display()))?;
    let entries = mergen3d_io::zip::read(&bytes)
        .with_context(|| format!("{} is not a readable project", path.display()))?;
    let settings = entries.iter().find(|e| e.name == SETTINGS).with_context(|| {
        format!("{} is not a MERGEN3D project: it has no {SETTINGS}", path.display())
    })?;
    let root: Value = serde_json::from_slice(&settings.data)
        .with_context(|| format!("the settings of {} are damaged", path.display()))?;
    if root["format"] != FORMAT {
        bail!("{} is not a MERGEN3D project", path.display());
    }
    let mut notes = Vec::new();
    let version = root["version"].as_u64().unwrap_or(0);
    if version > VERSION {
        notes.push(format!(
            "the project was saved by a newer MERGEN3D (format {version}); what this one does not know is left out"
        ));
    }
    let saved = root["phases"]
        .as_array()
        .filter(|p| !p.is_empty())
        .context("the project has no structure")?;
    let mut scenes = Vec::with_capacity(saved.len());
    for (k, phase) in saved.iter().enumerate() {
        let source = &phase["source"];
        let mut edited = match source["edited"].as_str() {
            Some(entry) => {
                let data = entries
                    .iter()
                    .find(|e| e.name == entry)
                    .with_context(|| format!("{entry} is missing from the project"))?;
                Some(record::from_bytes(&data.data).with_context(|| format!("in {entry}"))?)
            }
            None => None,
        };
        let mut scene = match source.get("demo") {
            Some(cells) => {
                let [a, b, c] = numbers::<3>(cells).context("a demo phase has no size")?;
                let cells =
                    [a, b, c].map(|n| n.clamp(1.0, f64::from(crate::cli::MAX_SUPERCELL)) as u32);
                Scene::demo(cells)
            }
            // Built here, or its file gone: the record alone.
            None if source["file"].is_null() => {
                let structure =
                    edited.take().with_context(|| format!("phase {} names no file", k + 1))?;
                let mut scene = Scene::created(structure);
                if let Some(name) = source["name"].as_str() {
                    name.clone_into(&mut scene.info.name);
                }
                scene
            }
            None => {
                let entry = source["file"]
                    .as_str()
                    .with_context(|| format!("phase {} names no file", k + 1))?;
                let data = entries
                    .iter()
                    .find(|e| e.name == entry)
                    .with_context(|| format!("{entry} is missing from the project"))?;
                let original =
                    source["path"].as_str().map_or_else(|| PathBuf::from(entry), PathBuf::from);
                let block = source["block"].as_u64().unwrap_or(0) as usize;
                Scene::from_bytes(Arc::from(data.data.as_slice()), &original, block)?
            }
        };
        if let Some(structure) = edited {
            scene = scene.edited(structure, false);
            if let Some(volume) = &scene.volume
                && let Some((origin, edges)) = grid_at(&source["grid"])
                && (volume.origin, volume.edges) != (origin, edges)
            {
                let mut moved = Volume::clone(volume);
                (moved.origin, moved.edges) = (origin, edges);
                scene.volume = Some(Arc::new(moved));
            }
        }
        let options = read_boundary(&phase["boundary"], scene.options);
        let bond_settings = read_bonds(&phase["bonds"], &scene.bond_settings, &mut notes);
        if options != scene.options || bond_settings != scene.bond_settings {
            let bonds = (bond_settings == scene.bond_settings).then(|| scene.bonds.clone());
            let built = scene::build(&scene.structure, bonds, bond_settings, options);
            scene.apply(built);
        }
        let settings = PhaseSettings {
            visible: phase["visible"].as_bool().unwrap_or(true),
            style: phase["style"]
                .as_str()
                .and_then(AtomStyle::from_name)
                .unwrap_or(AtomStyle::BallAndStick),
            placement: read_placement(&phase["placement"]),
        };
        scenes.push(Phase { scene, settings });
    }
    let first = scenes.remove(0);
    let color_volume = read_color_volume(&root["color_volume"], &entries, &mut notes);
    let mut operand_files = Vec::new();
    let mut renumbered = Vec::new();
    for saved in root["arithmetic"]["files"].as_array().into_iter().flatten() {
        match read_color_volume(saved, &entries, &mut notes) {
            Some(file) => {
                renumbered.push(Some(operand_files.len()));
                operand_files.push(file);
            }
            None => renumbered.push(None),
        }
    }
    let derived = arithmetic::read_recipes(&root["arithmetic"]["fields"], &renumbered, &mut notes);
    let saved = &root["trajectory"];
    let trajectory = saved["path"].as_str().map(|path| ProjectTrajectory {
        path: PathBuf::from(path),
        frame: saved["frame"].as_u64().unwrap_or(0) as usize,
        settings: PlaybackSettings::from_json(&saved["settings"]),
    });
    Ok(Opened {
        first: first.scene,
        rest: OpenedRest {
            first_visible: first.settings.visible,
            phases: scenes,
            view: root["view"].clone(),
            color_volume,
            operand_files,
            derived,
            calculation: ProjectCalculation::from_json(&root["calculation"]),
            trajectory,
            modes: ProjectModes::from_json(&root["modes"]),
            notes,
        },
    })
}

/// A grid's corner and edges as `with_record` writes them.
fn grid_at(value: &Value) -> Option<(DVec3, [DVec3; 3])> {
    let vector = |v: &Value| numbers::<3>(v).map(DVec3::from);
    let edges = value["edges"].as_array().filter(|e| e.len() == 3)?;
    let edges = [vector(&edges[0])?, vector(&edges[1])?, vector(&edges[2])?];
    Some((vector(&value["origin"])?, edges))
}

/// A second file's data the project keeps (to color isosurfaces by, or
/// for formulas), if it keeps one there.
fn read_color_volume(
    saved: &Value,
    entries: &[mergen3d_io::zip::Entry],
    notes: &mut Vec<String>,
) -> Option<VolumeFile> {
    let entry = saved["file"].as_str()?;
    let path = saved["path"].as_str().map_or_else(|| PathBuf::from(entry), PathBuf::from);
    let Some(data) = entries.iter().find(|e| e.name == entry) else {
        notes.push(format!("{entry} is missing from the project"));
        return None;
    };
    let read = mergen3d_io::read_bytes(data.data.clone(), Some(&path), None);
    match read.map(|r| r.volume) {
        Ok(Some(volume)) => Some(VolumeFile {
            path,
            volume: Arc::new(volume),
            bytes: Some(Arc::from(data.data.as_slice())),
        }),
        Ok(None) => {
            notes.push(format!("{entry} holds no volumetric data"));
            None
        }
        Err(error) => {
            notes.push(format!("{entry} could not be read: {error}"));
            None
        }
    }
}

fn boundary_json(options: &DisplayOptions) -> Value {
    let completion = match options.completion {
        Completion::None => "none",
        Completion::Neighbours => "neighbours",
        Completion::Molecules => "molecules",
    };
    json!({ "min": options.boundary.min, "max": options.boundary.max, "completion": completion })
}

fn read_boundary(value: &Value, default: DisplayOptions) -> DisplayOptions {
    let completion = match value["completion"].as_str() {
        Some("none") => Completion::None,
        Some("neighbours") => Completion::Neighbours,
        Some("molecules") => Completion::Molecules,
        _ => default.completion,
    };
    let boundary = match (numbers::<3>(&value["min"]), numbers::<3>(&value["max"])) {
        (Some(min), Some(max)) if (0..3).all(|i| min[i] <= max[i]) => Boundary { min, max },
        _ => default.boundary,
    };
    DisplayOptions { boundary, completion }
}

fn bonds_json(settings: &BondSettings) -> Value {
    let rules = &settings.rules;
    let pairs: Vec<Value> =
        rules.pairs.iter().map(|r| json!([r.a.symbol(), r.b.symbol(), r.min, r.max])).collect();
    json!({
        "from_file": settings.from_file,
        "pairs": pairs,
        "covalent_fallback": rules.covalent_fallback,
        "tolerance": rules.tolerance,
        "min_distance": rules.min_distance,
        "ionic_heuristic": rules.ionic_heuristic,
    })
}

fn read_bonds(value: &Value, default: &BondSettings, notes: &mut Vec<String>) -> BondSettings {
    if !value.is_object() {
        return default.clone();
    }
    let d = &default.rules;
    let pairs = match value["pairs"].as_array() {
        Some(pairs) => pairs
            .iter()
            .filter_map(|p| {
                let element = |i: usize| p[i].as_str().and_then(Element::from_symbol);
                let rule = (element(0), element(1), p[2].as_f64(), p[3].as_f64());
                match rule {
                    (Some(a), Some(b), Some(min), Some(max)) => Some(BondRule::new(a, b, min, max)),
                    _ => {
                        notes.push(format!("a bond rule was not understood: {p}"));
                        None
                    }
                }
            })
            .collect(),
        None => d.pairs.clone(),
    };
    BondSettings {
        from_file: value["from_file"].as_bool().unwrap_or(default.from_file),
        rules: BondRules {
            pairs,
            covalent_fallback: value["covalent_fallback"].as_bool().unwrap_or(d.covalent_fallback),
            tolerance: value["tolerance"].as_f64().unwrap_or(d.tolerance),
            min_distance: value["min_distance"].as_f64().unwrap_or(d.min_distance),
            ionic_heuristic: value["ionic_heuristic"].as_bool().unwrap_or(d.ionic_heuristic),
        },
    }
}

fn placement_json(p: &Placement) -> Value {
    json!({ "origin": p.origin, "along": p.along, "toward": p.toward })
}

fn read_placement(value: &Value) -> Placement {
    let d = Placement::default();
    let pair = |v: &Value, default: [[f64; 3]; 2]| match (numbers::<3>(&v[0]), numbers::<3>(&v[1]))
    {
        (Some(a), Some(b)) => [a, b],
        _ => default,
    };
    Placement {
        origin: numbers::<3>(&value["origin"]).unwrap_or(d.origin),
        along: pair(&value["along"], d.along),
        toward: pair(&value["toward"], d.toward),
    }
}

/// `N` finite numbers of a JSON array.
pub fn numbers<const N: usize>(value: &Value) -> Option<[f64; N]> {
    let array = value.as_array().filter(|a| a.len() == N)?;
    let mut out = [0.0; N];
    for (o, v) in out.iter_mut().zip(array) {
        *o = v.as_f64().filter(|x| x.is_finite())?;
    }
    Some(out)
}

/// `rrggbb`.
pub fn color_hex([r, g, b]: [u8; 3]) -> String {
    format!("{r:02x}{g:02x}{b:02x}")
}

/// A color written by [`color_hex`].
pub fn color_from(value: &Value) -> Option<[u8; 3]> {
    let text = value.as_str()?.trim_start_matches('#');
    if text.len() != 6 {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(text.get(i..i + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_through_json() {
        let options = DisplayOptions {
            boundary: Boundary { min: [-1.0, 0.0, 0.0], max: [2.0, 1.0, 1.5] },
            completion: Completion::Neighbours,
        };
        assert_eq!(read_boundary(&boundary_json(&options), DisplayOptions::default()), options);
        let mut bonds = BondSettings::default();
        bonds.rules.tolerance = 0.25;
        bonds.from_file = false;
        bonds.rules.pairs.push(BondRule::new(Element::O, Element::H, 0.5, 1.3));
        let mut notes = Vec::new();
        assert_eq!(read_bonds(&bonds_json(&bonds), &BondSettings::default(), &mut notes), bonds);
        assert!(notes.is_empty());
        let placement = Placement {
            origin: [0.5, 0.25, 0.0],
            along: [[1.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            toward: [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        };
        assert_eq!(read_placement(&placement_json(&placement)), placement);
        // What is missing or wrong keeps the defaults.
        assert_eq!(read_placement(&json!({ "origin": [1, "x", 0] })), Placement::default());
        let odd = json!({ "min": [0, 0, 0], "max": [1, -1, 1], "completion": "all" });
        assert_eq!(read_boundary(&odd, DisplayOptions::default()), DisplayOptions::default());
        assert_eq!(color_from(&json!(color_hex([1, 128, 255]))), Some([1, 128, 255]));
        assert_eq!(color_from(&json!("12345")), None);
    }

    #[test]
    fn projects_keep_files_phases_and_view() {
        let dir = std::env::temp_dir().join(format!("mergen3d-project-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cif = dir.join("rutile.cif");
        std::fs::write(
            &cif,
            "data_rutile\n_cell_length_a 4.594\n_cell_length_b 4.594\n_cell_length_c 2.959\n\
             _symmetry_space_group_name_H-M 'P 42/m n m'\nloop_\n_atom_site_label\n_atom_site_fract_x\n\
             _atom_site_fract_y\n_atom_site_fract_z\nTi1 0 0 0\nO1 0.3053 0.3053 0\n",
        )
        .unwrap();
        let first = Scene::open(&cif).unwrap();
        let mut boundary = DisplayOptions::default();
        boundary.boundary.max = [2.0, 1.0, 1.0];
        let built = scene::build(&first.structure, None, first.bond_settings.clone(), boundary);
        let mut wide = Scene::open(&cif).unwrap();
        wide.apply(built);
        let placement = Placement { origin: [0.0, 0.0, 1.0], ..Placement::default() };
        let phase = PhaseSettings { visible: false, style: AtomStyle::Polyhedral, placement };
        let project = Project {
            phases: vec![
                ProjectPhase::of(&first, PhaseSettings::default()),
                ProjectPhase::of(&wide, phase),
                ProjectPhase::of(&Scene::demo([2, 1, 1]), PhaseSettings::default()),
            ],
            view: json!({ "style": "space" }),
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: None,
            modes: None,
        };
        let saved = dir.join("both.mergen");
        assert!(write(&saved, &project).unwrap().is_empty());
        // The project no longer needs the file.
        std::fs::remove_file(&cif).unwrap();
        let opened = open(&saved).unwrap();
        let entries = mergen3d_io::zip::read(&std::fs::read(&saved).unwrap()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["project.json", "structures/1/rutile.cif"], "the file is kept once");

        assert_eq!(opened.first.atom_count(), 6);
        assert_eq!(opened.first.info.name, "rutile.cif");
        assert!(opened.first.bytes.is_some());
        let rest = &opened.rest;
        assert!(rest.first_visible && rest.notes.is_empty());
        assert_eq!(rest.phases.len(), 2);
        assert_eq!(rest.phases[0].settings, phase);
        assert_eq!(rest.phases[0].scene.options, boundary);
        assert_eq!(rest.phases[0].scene.sphere_count(), wide.sphere_count());
        assert_eq!(rest.phases[1].scene.info.demo_supercell, Some([2, 1, 1]));
        assert_eq!(rest.view["style"], "space");

        // Saved again from the opened scene, the kept bytes go along.
        let again = Project {
            phases: vec![ProjectPhase::of(&opened.first, PhaseSettings::default())],
            view: Value::Null,
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: None,
            modes: None,
        };
        let dir = std::env::temp_dir().join(format!("mergen3d-project2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("again.mergen");
        assert!(write(&path, &again).unwrap().is_empty());
        assert_eq!(open(&path).unwrap().first.atom_count(), 6);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A small VASP file of a 3 Å cubic cell, its grid `n` points a side.
    fn vasp_text(n: usize, value: impl Fn(usize) -> f64) -> String {
        let mut text =
            format!("Si\n1.0\n3 0 0\n0 3 0\n0 0 3\nSi\n1\nDirect\n0 0 0\n\n{n} {n} {n}\n");
        for i in 0..n * n * n {
            text.push_str(&format!(" {:.6}", value(i)));
            if i % 5 == 4 {
                text.push('\n');
            }
        }
        text.push('\n');
        text
    }

    #[test]
    fn projects_keep_volumes_and_the_file_they_are_colored_by() {
        let dir = std::env::temp_dir().join(format!("mergen3d-project4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chgcar = dir.join("CHGCAR");
        let locpot = dir.join("LOCPOT");
        std::fs::write(&chgcar, vasp_text(4, |i| 27.0 * i as f64)).unwrap();
        std::fs::write(&locpot, vasp_text(3, |i| -(i as f64))).unwrap();
        let scene = Scene::open(&chgcar).unwrap();
        let volume = scene.volume.clone().unwrap();
        let other = mergen3d_io::read_file(&locpot).unwrap().volume.unwrap();
        assert_eq!(other.quantity, Quantity::Potential);
        let potential = other.fields[0].name.clone();
        let color_volume =
            VolumeFile { path: locpot.clone(), volume: Arc::new(other), bytes: None };
        // The LOCPOT is also operand B of a formula over the CHGCAR.
        let operand = color_volume.clone();
        let recipe = DerivedField {
            name: "sum".into(),
            formula: "A + B".into(),
            operands: vec![
                arithmetic::Operand { letter: 'A', source: None, field: "total".into() },
                arithmetic::Operand { letter: 'B', source: Some(0), field: potential },
            ],
        };
        let project = Project {
            phases: vec![ProjectPhase::of(&scene, PhaseSettings::default())],
            view: json!({ "isosurfaces": { "show": true } }),
            color_volume: Some(color_volume),
            operand_files: vec![operand],
            derived: vec![recipe.clone()],
            calculation: None,
            trajectory: None,
            modes: None,
        };
        let path = dir.join("si.mergen");
        assert!(write(&path, &project).unwrap().is_empty());
        std::fs::remove_file(&chgcar).unwrap();
        std::fs::remove_file(&locpot).unwrap();
        let opened = open(&path).unwrap();
        let back = opened.first.volume.as_deref().unwrap();
        assert_eq!(back.dims, [4; 3]);
        assert_eq!(back.fields[0].values, volume.fields[0].values);
        let rest = &opened.rest;
        assert!(rest.notes.is_empty(), "{:?}", rest.notes);
        let colors = rest.color_volume.as_ref().unwrap();
        assert_eq!((colors.name(), colors.volume.dims), ("LOCPOT".to_owned(), [3; 3]));
        assert_eq!(colors.volume.quantity, Quantity::Potential);
        assert!(colors.bytes.is_some());
        assert_eq!(rest.view["isosurfaces"]["show"], true);
        assert_eq!(rest.derived, [recipe]);
        assert_eq!(rest.operand_files.len(), 1);
        let shown = opened.first.volume.clone().unwrap();
        let (made, kept, notes) = arithmetic::rebuild(&shown, &rest.operand_files, &rest.derived);
        assert!(notes.is_empty() && kept.len() == 1, "{notes:?}");
        assert_eq!(made.fields[1].name, "sum");

        // Files gone before saving: the data is written again from what was
        // read; the coloring file is left out, with notes.
        let gone = Project {
            phases: vec![ProjectPhase::of(&scene, PhaseSettings::default())],
            view: Value::Null,
            color_volume: Some(VolumeFile {
                path: locpot,
                volume: colors.volume.clone(),
                bytes: None,
            }),
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: None,
            modes: None,
        };
        let notes = write(&path, &gone).unwrap();
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes[0].contains("VASP CHGCAR"), "{notes:?}");
        let opened = open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let back = opened.first.volume.as_deref().unwrap();
        assert_eq!((back.quantity, back.dims), (Quantity::ChargeDensity, [4; 3]));
        for (a, b) in back.fields[0].values.iter().zip(&volume.fields[0].values) {
            assert!((a - b).abs() <= 1e-6 * b.abs().max(1.0), "{a} vs {b}");
        }
        assert!(opened.rest.color_volume.is_none());
    }

    #[test]
    fn grids_follow_strains_but_not_supercells() {
        use mergen3d_core::cell::{self, CellChange};

        let dir = std::env::temp_dir().join(format!("mergen3d-project6-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chgcar = dir.join("CHGCAR");
        std::fs::write(&chgcar, vasp_text(4, |i| i as f64)).unwrap();
        let scene = Scene::open(&chgcar).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let edges = scene.volume.as_ref().unwrap().edges;
        // A supercell is another cell of the same crystal: the grid stays,
        // and stays when it is undone.
        let big = cell::changed(&scene.structure, &CellChange::supercell([2, 1, 1])).unwrap();
        let bigger = scene.edited(big, false);
        assert_eq!(bigger.volume.as_ref().unwrap().edges, edges);
        let back = bigger.edited(Structure::clone(&scene.structure), false);
        assert_eq!(back.volume.as_ref().unwrap().edges, edges);
        // A strain carries it along.
        let lattice = scene.structure.lattice.unwrap();
        let longer = cell::strained_axes(&lattice, [10.0, 0.0, 0.0]).unwrap();
        let strained = scene.edited(cell::strained(&scene.structure, longer).unwrap(), false);
        let a = strained.volume.as_ref().unwrap().edges[0].length();
        assert!((a - edges[0].length() * 1.1).abs() < 1e-9, "{a}");
    }

    #[test]
    fn edited_and_built_structures_travel_as_records() {
        use mergen3d_core::build;
        use mergen3d_core::{Lattice, LatticeParameters};

        let dir = std::env::temp_dir().join(format!("mergen3d-project5-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let chgcar = dir.join("CHGCAR");
        std::fs::write(&chgcar, vasp_text(4, |i| i as f64)).unwrap();
        let scene = Scene::open(&chgcar).unwrap();
        let values = scene.volume.as_ref().unwrap().fields[0].values.clone();
        // A longer cell (the grid follows it), and the atom fixed.
        let mut structure = Structure::clone(&scene.structure);
        let longer = LatticeParameters { c: 4.5, ..LatticeParameters::cubic(3.0) };
        let longer = Lattice::from_parameters(longer).unwrap();
        let mut edit = build::set_lattice(&structure, longer, true).unwrap();
        edit.apply(&mut structure);
        let mut edit = build::set_fixed(&structure, &[0], [Some(true); 3]).unwrap();
        edit.apply(&mut structure);
        let edited = scene.edited(structure.clone(), false);
        let edges = edited.volume.as_ref().unwrap().edges;
        assert_eq!(edges[2], DVec3::new(0.0, 0.0, 4.5));
        // And a molecule built here.
        let mut water = Structure::molecule("water");
        let o = water.element_site(Element::O);
        water.push_atom(DVec3::new(0.0, 0.0, 0.123_456_789_123), o);
        let built = Scene::created(water.clone());
        let project = Project {
            phases: vec![
                ProjectPhase::of(&edited, PhaseSettings::default()),
                ProjectPhase::of(&built, PhaseSettings::default()),
            ],
            view: Value::Null,
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: None,
            modes: None,
        };
        let path = dir.join("edited.mergen");
        assert!(write(&path, &project).unwrap().is_empty());
        std::fs::remove_file(&chgcar).unwrap();
        let entries = mergen3d_io::zip::read(&std::fs::read(&path).unwrap()).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "project.json",
                "structures/1/CHGCAR",
                "structures/1/structure.json",
                "structures/2/structure.json"
            ]
        );
        let opened = open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(opened.rest.notes.is_empty(), "{:?}", opened.rest.notes);
        let first = &opened.first;
        assert_eq!(*first.structure, structure, "the edited structure, exactly");
        assert!(first.edited && first.info.meta.ends_with("edited"));
        let volume = first.volume.as_deref().unwrap();
        assert_eq!(volume.edges, edges);
        assert_eq!(volume.fields[0].values, values);
        let phase = &opened.rest.phases[0].scene;
        assert_eq!(*phase.structure, water);
        assert_eq!(phase.info.name, "water");
    }

    #[test]
    fn strangers_and_gone_files_are_handled() {
        let dir = std::env::temp_dir().join(format!("mergen3d-project3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("x.mergen");
        std::fs::write(&path, b"not a zip").unwrap();
        assert!(open(&path).is_err());
        let zip = mergen3d_io::zip::write(&[("readme.txt", b"hi".as_slice())], 0).unwrap();
        std::fs::write(&path, zip).unwrap();
        assert!(format!("{:#}", open(&path).unwrap_err()).contains("project.json"));

        // A structure whose file is gone is kept as written now (XYZ).
        let xyz = dir.join("w.xyz");
        std::fs::write(&xyz, "3\nwater\nO 0 0 0\nH 0.96 0 0\nH -0.24 0.93 0\n").unwrap();
        let scene = Scene::open(&xyz).unwrap();
        std::fs::remove_file(&xyz).unwrap();
        let project = Project {
            phases: vec![ProjectPhase::of(&scene, PhaseSettings::default())],
            view: Value::Null,
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: None,
            trajectory: None,
            modes: None,
        };
        let notes = write(&path, &project).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        let opened = open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(opened.first.atom_count(), 3);
        assert!(is_project(Path::new("a/B.MERGEN")) && !is_project(Path::new("a.cif")));
    }
}
