//! Project files (`.mergen`): a ZIP archive of `project.json`, which holds a
//! tab's phases (placement, style, boundary, bond rules) and its view, and
//! of the structure files the phases came from, byte for byte, so a project
//! opens on any machine. Later versions add volumetric data (Phase 4).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use mergen3d_core::demo::Cells;
use mergen3d_core::display::{Boundary, Completion, DisplayOptions};
use mergen3d_core::{BondRule, BondRules, Element, Structure};
use mergen3d_io::Format;
use serde_json::{Value, json};

use crate::phases::{Phase, PhaseSettings, Placement};
use crate::scene::{self, AtomStyle, BondSettings, Scene};

/// File name extension of projects.
pub const EXTENSION: &str = "mergen";
/// `format` of `project.json`.
const FORMAT: &str = "mergen3d-project";
/// Version of `project.json` this build writes and reads in full.
pub const VERSION: u64 = 1;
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
    },
}

impl Source {
    pub fn of(scene: &Scene) -> Self {
        match scene.info.demo_supercell {
            Some(cells) => Source::Demo(cells),
            None => Source::File {
                name: scene.info.name.clone(),
                path: scene.path.clone(),
                block: scene.block,
                bytes: scene.bytes.clone(),
                structure: scene.structure.clone(),
            },
        }
    }
}

/// A phase as a project keeps it.
#[derive(Clone, Debug)]
pub struct ProjectPhase {
    pub source: Source,
    pub options: DisplayOptions,
    pub bond_settings: BondSettings,
    /// The first phase's style is the view's, so its `style` is unused.
    pub settings: PhaseSettings,
}

impl ProjectPhase {
    pub fn of(scene: &Scene, settings: PhaseSettings) -> Self {
        Self {
            source: Source::of(scene),
            options: scene.options,
            bond_settings: scene.bond_settings.clone(),
            settings,
        }
    }
}

/// What a project holds: the phases of a tab, the first being the
/// structure it opened, and its view settings (see
/// [`crate::ui::UiState::project_view`]).
#[derive(Clone, Debug)]
pub struct Project {
    pub phases: Vec<ProjectPhase>,
    pub view: Value,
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
        let source = match &phase.source {
            Source::Demo(cells) => json!({ "demo": cells }),
            Source::File { name, path: original, block, bytes, structure } => {
                let kept = bytes
                    .as_deref()
                    .map(<[u8]>::to_vec)
                    .or_else(|| original.as_ref().and_then(|p| std::fs::read(p).ok()));
                let (file_name, data, block) = match kept {
                    Some(data) => (name.clone(), data, *block),
                    None => {
                        // The file is gone: keep the structure as shown.
                        let format =
                            if structure.lattice.is_some() { Format::Cif } else { Format::Xyz };
                        let text =
                            mergen3d_io::write_string(std::slice::from_ref(structure), format)
                                .with_context(|| format!("could not write {name} as {format}"))?;
                        notes.push(format!(
                            "{name} could not be read again: it is kept as {format}"
                        ));
                        let stem = Path::new(name).file_stem().map_or_else(
                            || "structure".to_owned(),
                            |s| s.to_string_lossy().into_owned(),
                        );
                        (format!("{stem}.{}", format.extensions()[0]), text.into_bytes(), 0)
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
        phases.push(json!({
            "source": source,
            "boundary": boundary_json(&phase.options),
            "bonds": bonds_json(&phase.bond_settings),
            "visible": phase.settings.visible,
            "style": phase.settings.style.name(),
            "placement": placement_json(&phase.settings.placement),
        }));
    }
    let settings = json!({
        "format": FORMAT,
        "version": VERSION,
        "app": concat!("MERGEN3D ", env!("CARGO_PKG_VERSION")),
        "phases": phases,
        "view": project.view,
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
        let mut scene = match source.get("demo") {
            Some(cells) => {
                let [a, b, c] = numbers::<3>(cells).context("a demo phase has no size")?;
                let cells =
                    [a, b, c].map(|n| n.clamp(1.0, f64::from(crate::cli::MAX_SUPERCELL)) as u32);
                Scene::demo(cells)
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
    Ok(Opened {
        first: first.scene,
        rest: OpenedRest {
            first_visible: first.settings.visible,
            phases: scenes,
            view: root["view"].clone(),
            notes,
        },
    })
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
        };
        let dir = std::env::temp_dir().join(format!("mergen3d-project2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("again.mergen");
        assert!(write(&path, &again).unwrap().is_empty());
        assert_eq!(open(&path).unwrap().first.atom_count(), 6);
        std::fs::remove_dir_all(&dir).unwrap();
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
        };
        let notes = write(&path, &project).unwrap();
        assert_eq!(notes.len(), 1, "{notes:?}");
        let opened = open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(opened.first.atom_count(), 3);
        assert!(is_project(Path::new("a/B.MERGEN")) && !is_project(Path::new("a.cif")));
    }
}
