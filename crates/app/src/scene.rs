//! What the window shows: one structure, opened from a file or generated
//! (the SrTiO3 demo supercell), its symmetry, and the rows the panels list.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result};
use glam::{DMat3, DVec3, Vec3};
use mergen3d_core::demo::{self, Cells, SRTIO3_A};
use mergen3d_core::display::{self, DisplayModel, DisplayOptions};
use mergen3d_core::{
    Bond, BondRules, ColumnData, DeclaredSymmetry, Element, ExpandOptions, FoundBond, Lattice,
    LatticeParameters, Site, Structure, SymOp, Volume, explicit_bonds, find_bonds,
};
use mergen3d_geometry::{
    HydrogenBondCriteria, cartesian_u, ellipsoid, equivalent_u, generating_op, isotropic_u,
    transform_u,
};
use mergen3d_io::{
    Calculation, Compression, Format, ReadOptions, ReadOutput, Trajectory, WriteError,
};
use mergen3d_render::{
    ArrowInstance, BondInstance, LineInstance, PieTable, RenderSettings, SceneGeometry,
    SphereInstance, TriangleInstance,
};
use mergen3d_symmetry::{Analysis, CrystalSystem, DEFAULT_SYMPREC, SymmetryError, analyze, tables};
use rayon::prelude::*;

use crate::palette::Palette;
use crate::phases::{Layer, LayerLayout, PhaseLayout};
use crate::polyhedra::{self, Coordination, Ligands};
use crate::symmetry::{SymmetryInfo, symmetry_info};

/// Structures of one file opened at most, each in a tab.
pub const MAX_STRUCTURES_OPENED: usize = 16;

/// Structures with more atoms are not searched for symmetry when opened.
pub const ANALYSIS_LIMIT: usize = 20_000;

/// Name of the demo compound.
pub const DEMO_NAME: &str = "SrTiO3";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomStyle {
    BallAndStick,
    SpaceFilling,
    Wireframe,
    Stick,
    /// Ball-and-stick atoms among coordination polyhedra, without bonds.
    Polyhedral,
}

/// Bond radius of ball-and-stick, in Å.
pub const BALL_AND_STICK_BOND: f32 = 0.12;
/// Radius of atoms and bonds in the stick style, in Å.
const STICK_RADIUS: f32 = 0.16;
/// Sphere radius against van der Waals radius in ball-and-stick.
const BALL_SCALE: f32 = 0.3;

impl AtomStyle {
    /// Short name, as the command line and project files write it.
    pub fn name(self) -> &'static str {
        match self {
            AtomStyle::BallAndStick => "ball",
            AtomStyle::SpaceFilling => "space",
            AtomStyle::Wireframe => "wire",
            AtomStyle::Stick => "stick",
            AtomStyle::Polyhedral => "poly",
        }
    }

    /// The style of a short name (see [`AtomStyle::name`]), any case;
    /// `polyhedral` too.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.to_lowercase().as_str() {
            "ball" => AtomStyle::BallAndStick,
            "space" => AtomStyle::SpaceFilling,
            "wire" => AtomStyle::Wireframe,
            "stick" => AtomStyle::Stick,
            "poly" | "polyhedral" => AtomStyle::Polyhedral,
            _ => return None,
        })
    }

    /// Drawn sphere radius in Å at radius scale 1, from the uploaded radius
    /// (the van der Waals radius unless changed): all of it for space
    /// filling (CPK), a third for ball-and-stick.
    pub fn radius(self, base: f32) -> f32 {
        match self {
            AtomStyle::BallAndStick | AtomStyle::Polyhedral => BALL_SCALE * base,
            AtomStyle::SpaceFilling => base,
            AtomStyle::Wireframe => 0.0,
            AtomStyle::Stick => STICK_RADIUS,
        }
    }

    /// Drawn sphere radius in Å of an atom whose uploaded radius is `base`,
    /// at radius scale `scale`, in a phase drawn in a style of its own.
    pub fn drawn_radius(self, base: f32, scale: f32) -> f32 {
        match self {
            AtomStyle::Stick => STICK_RADIUS,
            AtomStyle::Wireframe => 0.0,
            _ => self.radius(base) * scale,
        }
    }

    /// Whether bonds are drawn as cylinders.
    pub fn draws_bonds(self) -> bool {
        matches!(self, AtomStyle::BallAndStick | AtomStyle::Stick)
    }

    /// Settings for phases drawn in styles of their own, `self` being the
    /// first phase's: the spheres carry their drawn radii and only the
    /// bonds drawn as cylinders are uploaded (see [`Scene::overlay`]).
    /// Bonds take the first phase's radius.
    pub fn apply_to_phases(self, settings: &mut RenderSettings, bond_radius: f32) {
        settings.uniform_atom_radius = None;
        settings.bond_lines = false;
        settings.atom_scale = 1.0;
        settings.bond_radius = if self == AtomStyle::Stick { STICK_RADIUS } else { bond_radius };
    }

    /// Sets what this style shows and at what size. `scale` multiplies atom
    /// sizes (the Properties radius scale); `bond_radius` (Å) is the
    /// ball-and-stick bond radius.
    pub fn apply(self, settings: &mut RenderSettings, scale: f32, bond_radius: f32) {
        settings.uniform_atom_radius = None;
        settings.bond_lines = false;
        settings.bond_radius = bond_radius;
        match self {
            AtomStyle::BallAndStick => settings.atom_scale = BALL_SCALE * scale,
            AtomStyle::SpaceFilling => {
                settings.atom_scale = scale;
                settings.show_bonds = false;
            }
            AtomStyle::Wireframe => {
                settings.show_atoms = false;
                settings.bond_lines = true;
            }
            AtomStyle::Stick => {
                settings.uniform_atom_radius = Some(STICK_RADIUS);
                settings.bond_radius = STICK_RADIUS;
            }
            AtomStyle::Polyhedral => {
                settings.atom_scale = BALL_SCALE * scale;
                settings.show_bonds = false;
            }
        }
    }
}

/// One row of the site tables.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteRow {
    pub label: String,
    pub element: Element,
    /// Fractional position as the file gives it, for labelled sites.
    pub fract: Option<DVec3>,
    pub occupancy: f64,
    /// Atoms of this site in the structure.
    pub count: usize,
    /// Multiplicity and Wyckoff letter (`3c`), the letters when the site's
    /// atoms lie on several orbits (`a, c`), or empty if unknown.
    pub wyckoff: String,
    pub site_symmetry: String,
}

/// What the panels show about the scene; cheap to clone, no atoms.
#[derive(Clone, Debug, Default)]
pub struct SceneInfo {
    /// Document tab and 3D view title.
    pub name: String,
    /// Small text after the name: the format, or the demo supercell size.
    pub meta: String,
    pub tooltip: String,
    /// `Pm-3m (221)`.
    pub space_group: Option<String>,
    /// Bottom-left readout of the 3D view.
    pub cell_readout: String,
    pub lattice: Option<LatticeParameters>,
    pub lattice_note: &'static str,
    pub sites: Vec<SiteRow>,
    /// Key/value rows of the Output panel.
    pub facts: Vec<(&'static str, String)>,
    /// Facts and site table as plain text, for the clipboard.
    pub summary: String,
    /// Unit cells along a, b and c when the scene is the demo.
    pub demo_supercell: Option<Cells>,
    /// Space group, Wyckoff positions and operations.
    pub symmetry: SymmetryInfo,
    /// The empty start, before any structure: the first one opened or made
    /// takes its tab.
    pub blank: bool,
}

#[derive(Debug)]
pub struct Scene {
    pub info: SceneInfo,
    /// Shared with the atom table and background jobs, so they need no copy.
    pub structure: Arc<Structure>,
    /// The file it came from, if any.
    pub path: Option<PathBuf>,
    /// Which structure of that file it is (CIF data blocks), from 0.
    pub block: usize,
    /// The file's contents, if it came from a project rather than the file
    /// itself; projects keep them.
    pub bytes: Option<Arc<[u8]>>,
    /// Reader notes, also written to the log.
    pub warnings: Vec<String>,
    /// Volumetric data the file holds (CHGCAR, cube, XSF), on the
    /// structure's grid.
    pub volume: Option<Arc<Volume>>,
    /// Bonds between the stored atoms (found, or listed by the file).
    pub bonds: Vec<FoundBond>,
    /// How `bonds` were found.
    pub bond_settings: BondSettings,
    /// Bonds per element pair.
    pub stats: Vec<PairStats>,
    /// What is drawn: atoms and images inside the boundary, completed.
    pub display: DisplayModel,
    /// The boundary and completion `display` was built with.
    pub options: DisplayOptions,
    /// The corners of each atom's polyhedron, from `bonds`.
    pub ligands: Ligands,
    /// How each element is coordinated.
    pub coordination: Vec<Coordination>,
    /// Cartesian U (Å²: xx, yy, zz, xy, xz, yz) of each atom whose site has
    /// displacement parameters; empty if none has.
    displacements: Vec<Option<[f32; 6]>>,
    /// Bounding sphere of the drawn atom centers.
    center: Vec3,
    radius: f32,
    elements: Vec<Element>,
    /// For each atom, the first atom of its orbit and its Wyckoff letter
    /// in the detected space group; empty if none was found.
    orbits: Vec<u32>,
    wyckoff: Vec<char>,
    /// Rotation parts of the detected space group's operations in the
    /// structure's cell; empty if none was found. Diffraction groups
    /// reflections into families with them.
    pub rotations: Vec<[[i32; 3]; 3]>,
    /// Where each phase lies, for a scene of several.
    phases: Option<PhaseLayout>,
    /// The structure was edited: it no longer matches its file.
    pub edited: bool,
    /// A frame of the trajectory at `path`, or the cell of a phonopy file
    /// of modes, not a structure read from that file: projects keep it as
    /// a record.
    pub from_trajectory: bool,
}

/// The distinct rotation parts of a space group's operations.
fn rotations(analysis: &Analysis) -> Vec<[[i32; 3]; 3]> {
    let mut out: Vec<[[i32; 3]; 3]> = analysis.operations.iter().map(|op| op.rotation).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The volumetric data of a crystal whose cell changed from `old` to
/// `new`: a grid spanning the old cell spans the new one (its values stay
/// at the same fractional points); any other grid stays where it is.
fn volume_following(volume: &Arc<Volume>, old: &Lattice, new: &Lattice) -> Arc<Volume> {
    let cell = [old.a(), old.b(), old.c()];
    let spans = volume
        .edges
        .iter()
        .zip(cell)
        .all(|(edge, axis)| (*edge - axis).length() <= 1e-6 * axis.length().max(1.0));
    if !spans {
        return volume.clone();
    }
    tracing::info!("the volumetric grid follows the new cell");
    let mut moved = Volume::clone(volume);
    moved.edges = [new.a(), new.b(), new.c()];
    moved.origin = new.to_cartesian(old.to_fractional(volume.origin));
    Arc::new(moved)
}

/// Whether the atoms of `new` sit where those of `old` did, in fractional
/// coordinates of their cells: the cell was strained and the space with it
/// (a grid goes along), not exchanged for another cell of the same crystal
/// (a supercell, another basis), which leaves the atoms and the grid where
/// they are.
fn moved_with_cell(old: &Structure, new: &Structure, from: &Lattice, to: &Lattice) -> bool {
    old.atoms.len() == new.atoms.len()
        && old.atoms.positions().par_iter().zip(new.atoms.positions()).all(|(&p, &q)| {
            let d = from.to_fractional(p) - to.to_fractional(q);
            (d - d.round()).abs().max_element() < 1e-6
        })
}

/// Added to a scene's meta text once its structure is edited.
const EDITED_MARK: &str = " · edited";

/// The meta text of a structure built here.
const NEW_MARK: &str = "new";

/// Smallest radius (Å) a structure built here is framed with.
const NEW_VIEW_RADIUS: f32 = 5.0;

/// How a scene is named: its tab title, the small text after it, its
/// tooltip and the File fact.
struct Label {
    name: String,
    meta: String,
    tooltip: String,
    file: Option<String>,
}

/// Searches the symmetry of a crystal not too large for it; the analysis,
/// or why there is none.
fn search_symmetry(
    structure: &Structure,
    warnings: &mut Vec<String>,
) -> (Option<Analysis>, String) {
    if !structure.is_periodic() {
        (None, "A molecule has no space group.".to_owned())
    } else if structure.atoms.len() > ANALYSIS_LIMIT {
        let why = format!(
            "{} atoms: symmetry was not searched (limit {})",
            group_thousands(structure.atoms.len()),
            group_thousands(ANALYSIS_LIMIT)
        );
        warnings.push(why.clone());
        (None, why)
    } else if structure.atoms.is_empty() {
        (None, "The cell holds no atoms.".to_owned())
    } else {
        match analyze(structure, DEFAULT_SYMPREC) {
            Ok(analysis) => (Some(analysis), String::new()),
            Err(error @ SymmetryError::TooSlow(_)) => {
                let why = error.to_string();
                warnings.push(why.clone());
                (None, why)
            }
            Err(error) => {
                warnings.push(error.to_string());
                (None, format!("The search failed: {error}"))
            }
        }
    }
}

/// What the panels show about `structure`.
fn scene_info(
    structure: &Structure,
    analysis: Option<&Analysis>,
    missing: String,
    label: Label,
    warnings: usize,
) -> SceneInfo {
    let mut facts = facts(structure, analysis, label.file);
    if warnings > 0 {
        facts.push(("Warnings", format!("{warnings} (see Log)")));
    }
    let rows = site_rows(structure, analysis);
    let lattice = structure.lattice.map(|l| l.parameters());
    SceneInfo {
        name: label.name,
        meta: label.meta,
        tooltip: label.tooltip,
        space_group: analysis.map(space_group_text).or_else(|| declared_text(structure)),
        cell_readout: cell_readout(lattice.as_ref()),
        lattice,
        lattice_note: if lattice.is_some() { "unit cell" } else { "no cell" },
        summary: summary(&facts, &rows, "sites"),
        sites: rows,
        facts,
        demo_supercell: None,
        symmetry: symmetry_info(
            structure,
            analysis,
            Some(missing),
            None,
            declared_text(structure),
            magnetic_group(structure),
        ),
        blank: false,
    }
}

/// Orbit of an atom whose phase has no space group, among phases that do.
const NO_ORBIT: u32 = u32::MAX;
/// Wyckoff letter of such an atom.
pub const NO_LETTER: char = ' ';

/// How bonds are found: the file's own list, or distance rules.
#[derive(Clone, Debug, PartialEq)]
pub struct BondSettings {
    pub rules: BondRules,
    /// Use the bonds the file lists (MOL/SDF, PDB `CONECT`), if it lists any.
    pub from_file: bool,
}

impl Default for BondSettings {
    fn default() -> Self {
        Self { rules: BondRules::default(), from_file: true }
    }
}

/// The bonds found between two elements (each periodic bond once).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PairStats {
    /// The lighter element first.
    pub a: Element,
    pub b: Element,
    pub count: usize,
    /// In Å.
    pub shortest: f64,
    pub longest: f64,
}

/// Bonds and drawing of a scene for new bond settings or a new boundary,
/// built off the UI thread.
#[derive(Debug)]
pub struct Built {
    pub bonds: Vec<FoundBond>,
    pub bond_settings: BondSettings,
    pub stats: Vec<PairStats>,
    pub display: DisplayModel,
    pub options: DisplayOptions,
    pub ligands: Ligands,
    pub coordination: Vec<Coordination>,
}

/// The bonds of `structure` under `settings`.
pub fn find_scene_bonds(structure: &Structure, settings: &BondSettings) -> Vec<FoundBond> {
    if settings.from_file && !structure.bonds.is_empty() {
        explicit_bonds(structure)
    } else {
        find_bonds(structure, &settings.rules)
    }
}

/// Finds the bonds (unless `bonds` are given, found under the same
/// settings) and what is drawn.
pub fn build(
    structure: &Structure,
    bonds: Option<Vec<FoundBond>>,
    bond_settings: BondSettings,
    options: DisplayOptions,
) -> Built {
    build_from_sites(structure, bonds, bond_settings, options, None)
}

/// As [`build`], with the copies at the cell's faces chosen by the atoms'
/// `sites` if given (see [`display::build_from_sites`]).
pub fn build_from_sites(
    structure: &Structure,
    bonds: Option<Vec<FoundBond>>,
    bond_settings: BondSettings,
    options: DisplayOptions,
    sites: Option<&[DVec3]>,
) -> Built {
    let bonds = bonds.unwrap_or_else(|| find_scene_bonds(structure, &bond_settings));
    // The display model, the pair statistics and the ligands only read
    // the bonds, so they are built side by side.
    let (display, (stats, (ligands, coordination))) = rayon::join(
        || display::build_from_sites(structure, &bonds, &options, sites),
        || {
            rayon::join(
                || pair_stats(structure, &bonds),
                || {
                    let ligands = Ligands::find(structure, &bonds);
                    let elements: Vec<Element> =
                        structure.composition().into_iter().map(|(e, _)| e).collect();
                    let coordination = polyhedra::coordination(structure, &ligands, &elements);
                    (ligands, coordination)
                },
            )
        },
    );
    Built { bonds, bond_settings, stats, display, options, ligands, coordination }
}

/// Counts and length ranges of bonds per element pair, by atomic number.
fn pair_stats(structure: &Structure, bonds: &[FoundBond]) -> Vec<PairStats> {
    type Tally = std::collections::HashMap<(Element, Element), (usize, f64, f64)>;
    let elements = structure.atoms.elements();
    let positions = structure.atoms.positions();
    let merge = |mut into: Tally, from: Tally| {
        for (key, (n, lo, hi)) in from {
            let entry = into.entry(key).or_insert((0, f64::INFINITY, 0.0));
            *entry = (entry.0 + n, entry.1.min(lo), entry.2.max(hi));
        }
        into
    };
    let tally = bonds
        .par_iter()
        .fold(Tally::new, |mut tally, bond| {
            let (a, b) = (elements[bond.a as usize], elements[bond.b as usize]);
            let key = if a <= b { (a, b) } else { (b, a) };
            let length = positions[bond.a as usize].distance(bond.far_end(structure));
            let entry = tally.entry(key).or_insert((0, f64::INFINITY, 0.0));
            *entry = (entry.0 + 1, entry.1.min(length), entry.2.max(length));
            tally
        })
        .reduce(Tally::new, merge);
    let mut stats: Vec<PairStats> = tally
        .into_iter()
        .map(|((a, b), (count, shortest, longest))| PairStats { a, b, count, shortest, longest })
        .collect();
    stats.sort_by_key(|s| (s.a, s.b));
    stats
}

/// The Output panel's line about what is drawn.
fn drawn_fact(display: &DisplayModel) -> String {
    format!(
        "{} spheres · {} bonds",
        group_thousands(display.spheres.len()),
        group_thousands(display.bonds.len())
    )
}

/// Scene data in the renderer's layout.
#[derive(Clone, Debug, Default)]
pub struct GpuScene {
    pub spheres: Vec<SphereInstance>,
    pub bonds: Vec<BondInstance>,
    pub pies: PieTable,
    pub lines: Vec<LineInstance>,
    pub triangles: Vec<TriangleInstance>,
    pub arrows: Vec<ArrowInstance>,
}

impl GpuScene {
    pub fn geometry(&self) -> SceneGeometry<'_> {
        SceneGeometry {
            spheres: &self.spheres,
            bonds: &self.bonds,
            pies: self.pies.words(),
            lines: &self.lines,
            triangles: &self.triangles,
            arrows: &self.arrows,
        }
    }
}

/// Text about one object, for the hover card and the Output panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InfoCard {
    pub title: String,
    /// Monospace lines under the title.
    pub lines: Vec<String>,
}

/// Unit cell edge color that stands out on `background` (sRGB).
pub fn cell_color(background: [u8; 3]) -> [u8; 3] {
    let luma = background.iter().map(|&c| u32::from(c)).sum::<u32>() / 3;
    if luma < 128 { [128, 136, 148] } else { [52, 56, 64] }
}

/// Wedge color of the unoccupied part of partly occupied sites.
const VACANCY: [u8; 3] = [236, 236, 236];

impl Scene {
    /// The SrTiO3 supercell of `cells` (a × b × c unit cells); its site table
    /// describes the parent cell, whose symmetry is detected like any file's.
    pub fn demo(cells: Cells) -> Self {
        let parent = demo_parent_cell();
        let analysis = analyze(&parent, DEFAULT_SYMPREC).ok();
        let cell_count: usize = cells.iter().map(|&n| n as usize).product();
        let mut rows = site_rows(&parent, analysis.as_ref());
        for row in &mut rows {
            row.count *= cell_count;
        }

        let [a, b, c] = cells.map(|n| f64::from(SRTIO3_A) * f64::from(n));
        let box_parameters = LatticeParameters { a, b, c, alpha: 90.0, beta: 90.0, gamma: 90.0 };
        let lattice = Lattice::from_parameters(box_parameters).expect("a box");
        let mut structure = Structure::crystal(DEMO_NAME, lattice);
        // The atoms are those of the supercell, so the sites only group them.
        structure.sites = parent.sites.iter().map(|s| Site { fract: None, ..s.clone() }).collect();
        let site_of = |element: Element| {
            structure.sites.iter().position(|s| s.element == element).expect("three sites") as u32
        };
        let sites_by_demo_element = demo::DemoElement::ALL
            .map(|e| site_of(Element::new(e.style().atomic_number).expect("a real element")));
        // The generator centers the supercell on the origin; the box starts
        // there instead, so Sr sits on its corners as in the parent cell.
        let shift = 0.5 * DVec3::new(a, b, c);
        let atoms = demo::perovskite_supercell(cells);
        for atom in &atoms {
            let position = atom.position.as_dvec3() + shift;
            structure.push_atom(position, sites_by_demo_element[atom.element.index()]);
        }

        let mut facts = facts(&parent, analysis.as_ref(), None);
        if let Some(group) = facts.iter_mut().find(|(k, _)| *k == "Space group") {
            group.1.push_str(" · parent cell");
        }
        let [na, nb, nc] = cells;
        facts[0] = ("Title", format!("{DEMO_NAME}, demo supercell {na} × {nb} × {nc}"));
        facts.retain(|(k, _)| *k != "Atoms");
        facts.push(("Supercell", format!("a' = {a:.3}  b' = {b:.3}  c' = {c:.3} Å")));
        facts.push(("Atoms", atom_counts(&structure)));

        let info = SceneInfo {
            name: DEMO_NAME.into(),
            meta: format!("{na}×{nb}×{nc}"),
            tooltip: "Generated demo structure: a SrTiO3 supercell".into(),
            space_group: analysis.as_ref().map(space_group_text),
            cell_readout: format!("a = {SRTIO3_A:.3} Å"),
            lattice: parent.lattice.map(|l| l.parameters()),
            lattice_note: "parent cell",
            summary: summary(&facts, &rows, "parent cell"),
            sites: rows,
            facts,
            demo_supercell: Some(cells),
            symmetry: symmetry_info(
                &parent,
                analysis.as_ref(),
                None,
                Some("parent cell"),
                declared_text(&parent),
                magnetic_group(&parent),
            ),
            blank: false,
        };
        Self::new(info, structure, None, Vec::new())
    }

    /// A scene without atoms, standing in while a real one is moved.
    pub fn empty() -> Self {
        Self::new(SceneInfo::default(), Structure::molecule(""), None, Vec::new())
    }

    /// What the window shows before any structure is open.
    pub fn blank() -> Self {
        let info = SceneInfo {
            name: "No structure".into(),
            tooltip: "Open a file or make a new structure from the File menu".into(),
            blank: true,
            ..SceneInfo::default()
        };
        Self::new(info, Structure::molecule(""), None, Vec::new())
    }

    /// Reads a structure file; of several structures in one file, the first.
    pub fn open(path: &Path) -> Result<Self> {
        let mut scenes = Self::read(path, false, &ReadOptions::default())?;
        Ok(scenes.remove(0))
    }

    /// Reads a structure file: each data block of a CIF is a structure of
    /// its own (the first [`MAX_STRUCTURES_OPENED`] are kept); of the
    /// several structures of other formats, the first is kept. `options`
    /// is what reading may need beyond the file (LAMMPS atom types).
    pub fn open_all_with(path: &Path, options: &ReadOptions) -> Result<Vec<Self>> {
        Self::read(path, true, options)
    }

    /// Structure `block` (from 0) of a file's contents `bytes`; `path` is
    /// where the file was, and names its format.
    pub fn from_bytes(bytes: Arc<[u8]>, path: &Path, block: usize) -> Result<Self> {
        let ReadOutput { structures, warnings, format, compression, volume } =
            mergen3d_io::read_bytes(bytes.to_vec(), Some(path), None)
                .with_context(|| format!("could not read {}", path.display()))?;
        let total = structures.len();
        let structure = structures.into_iter().nth(block).with_context(|| {
            format!("{} holds {total} structures, not {}", path.display(), block + 1)
        })?;
        let kept = if format == Format::Cif { total.min(MAX_STRUCTURES_OPENED) } else { 1 };
        let part = (kept > 1).then_some((block + 1, kept));
        let mut scene =
            Self::from_structure(path, structure, warnings, (format, compression), part);
        scene.block = block;
        scene.bytes = Some(bytes);
        scene.volume = volume.filter(|_| block == 0).map(Arc::new);
        Ok(scene)
    }

    fn read(path: &Path, all: bool, options: &ReadOptions) -> Result<Vec<Self>> {
        let ReadOutput { structures, mut warnings, format, compression, volume } =
            mergen3d_io::read_file_with(path, options)
                .with_context(|| format!("could not open {}", path.display()))?;
        let total = structures.len();
        let separate = format == Format::Cif;
        let kept = if separate && all { total.min(MAX_STRUCTURES_OPENED) } else { 1 };
        if total > kept {
            warnings.push(if separate {
                format!("the file holds {total} structures; the first {kept} open")
            } else {
                format!("the file holds {total} structures; showing the first")
            });
        }
        let mut file_warnings = Some(warnings);
        let mut volume = volume.map(Arc::new);
        Ok(structures
            .into_iter()
            .take(kept)
            .enumerate()
            .map(|(i, structure)| {
                let part = (kept > 1).then_some((i + 1, kept));
                let warnings = file_warnings.take().unwrap_or_default();
                let mut scene =
                    Self::from_structure(path, structure, warnings, (format, compression), part);
                scene.block = i;
                scene.volume = volume.take();
                scene
            })
            .collect())
    }

    /// The scene of `structure`, read from `path`; `part` is its place
    /// among the structures opened from the file.
    fn from_structure(
        path: &Path,
        structure: Structure,
        warnings: Vec<String>,
        (format, compression): (Format, Compression),
        part: Option<(usize, usize)>,
    ) -> Self {
        let kind = (short_name(format), format.name());
        Self::from_file(path, structure, warnings, kind, compression, part)
    }

    /// The scene of a trajectory's first frame.
    pub fn from_trajectory(trajectory: &Trajectory) -> Self {
        if let Some(calculation) = &trajectory.calculation {
            return Self::from_calculation(calculation, calculation.opening_step());
        }
        let format = trajectory.format;
        let mut warnings = trajectory.warnings.clone();
        warnings.extend(trajectory.stopped());
        let mut scene = Self::from_file(
            &trajectory.path,
            trajectory.first.clone(),
            warnings,
            (format.short_name(), format.name()),
            trajectory.compression,
            None,
        );
        scene.from_trajectory = true;
        scene
    }

    /// The scene of step `i` of a program's output file.
    pub fn from_calculation(calculation: &Calculation, i: usize) -> Self {
        let kind = calculation.kind;
        let mut scene = Self::from_file(
            &calculation.path,
            calculation.structure(i),
            calculation.warnings.clone(),
            (kind.short_name(), kind.name()),
            calculation.compression,
            None,
        );
        scene.from_trajectory = true;
        scene
    }

    /// The scene of a phonopy file's primitive cell.
    pub fn from_phonons(phonons: &mergen3d_io::Phonons) -> Self {
        let kind = phonons.kind;
        let mut scene = Self::from_file(
            &phonons.path,
            phonons.structure(),
            phonons.warnings.clone(),
            (kind.short_name(), kind.name()),
            phonons.compression,
            None,
        );
        scene.from_trajectory = true;
        scene
    }

    /// The scene of `structure`, read from `path` in the format named
    /// `short` (tabs) and `long`.
    fn from_file(
        path: &Path,
        structure: Structure,
        mut warnings: Vec<String>,
        (short, long): (&str, &str),
        compression: Compression,
        part: Option<(usize, usize)>,
    ) -> Self {
        let (analysis, missing) = search_symmetry(&structure, &mut warnings);
        let name = path
            .file_name()
            .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let mut meta = match compression.extension() {
            Some(extension) => format!("{short} · {extension}"),
            None => short.to_owned(),
        };
        let mut tooltip = path.display().to_string();
        if let Some((i, n)) = part {
            meta = format!("{meta} {i}/{n}");
            tooltip = format!(
                "{tooltip}
structure {i} of {n}: {}",
                plain_title(&structure.title)
            );
        }
        let file = format!("{name} · {long}{}", compression_note(compression));
        let label = Label { name, meta, tooltip, file: Some(file) };
        let info = scene_info(&structure, analysis.as_ref(), missing, label, warnings.len());
        let mut scene = Self::new(info, structure, Some(path.to_owned()), warnings);
        if let Some(analysis) = analysis
            && analysis.orbits.len() == scene.atom_count()
        {
            scene.rotations = rotations(&analysis);
            scene.orbits = analysis.orbits;
            scene.wyckoff = analysis.wyckoff;
        }
        scene
    }

    /// The scene of a structure built here rather than read from a file.
    pub fn created(structure: Structure) -> Self {
        let mut warnings = Vec::new();
        let (analysis, missing) = search_symmetry(&structure, &mut warnings);
        let kind = if structure.is_periodic() { "crystal" } else { "molecule" };
        let label = Label {
            name: structure.title.clone(),
            meta: NEW_MARK.into(),
            tooltip: format!("A new {kind}, built here"),
            file: None,
        };
        let info = scene_info(&structure, analysis.as_ref(), missing, label, warnings.len());
        let mut scene = Self::new(info, structure, None, warnings);
        scene.rotations = analysis.as_ref().map(rotations).unwrap_or_default();
        scene.edited = true;
        scene
    }

    /// The scene of this scene's structure after an edit: the same file,
    /// name, bond rules and boundary, its symmetry searched again. A
    /// `quick` one, drawn while an edit follows the mouse, keeps the facts
    /// and the symmetry found before.
    pub fn edited(&self, structure: Structure, quick: bool) -> Scene {
        let mut warnings = Vec::new();
        let same_atoms = structure.atoms.len() == self.atom_count();
        let (info, analysis) = if quick {
            (self.info.clone(), None)
        } else {
            let (analysis, missing) = search_symmetry(&structure, &mut warnings);
            // A structure built here stays `new` however it is edited.
            let meta = match self.info.meta.trim_end_matches(EDITED_MARK) {
                NEW_MARK => NEW_MARK.to_owned(),
                meta => format!("{meta}{EDITED_MARK}"),
            };
            let label = Label {
                name: self.info.name.clone(),
                meta,
                tooltip: self.info.tooltip.clone(),
                file: self.info.facts.iter().find(|(k, _)| *k == "File").map(|f| f.1.clone()),
            };
            let info = scene_info(&structure, analysis.as_ref(), missing, label, 0);
            (info, analysis)
        };
        let built = build(&structure, None, self.bond_settings.clone(), self.options);
        let mut scene = Self::assemble(info, structure, self.path.clone(), warnings, built);
        scene.block = self.block;
        scene.bytes = self.bytes.clone();
        scene.from_trajectory = self.from_trajectory;
        scene.volume = match (&self.volume, self.structure.lattice, scene.structure.lattice) {
            (Some(volume), Some(old), Some(new)) if old != new => {
                if moved_with_cell(&self.structure, &scene.structure, &old, &new) {
                    Some(volume_following(volume, &old, &new))
                } else {
                    tracing::info!(
                        "the volumetric grid keeps its box: the cell changed, the atoms stayed"
                    );
                    Some(volume.clone())
                }
            }
            _ => self.volume.clone(),
        };
        scene.edited = true;
        match analysis {
            Some(analysis) if analysis.orbits.len() == scene.atom_count() => {
                scene.rotations = rotations(&analysis);
                scene.orbits = analysis.orbits;
                scene.wyckoff = analysis.wyckoff;
            }
            None if quick && same_atoms => {
                scene.orbits = self.orbits.clone();
                scene.wyckoff = self.wyckoff.clone();
                scene.rotations = self.rotations.clone();
            }
            _ => {}
        }
        scene
    }

    /// Wyckoff letters the atoms sit on, with the elements on each and how
    /// many atoms; empty without a detected space group.
    pub fn wyckoff_groups(&self) -> Vec<(char, String, usize)> {
        let elements = self.structure.atoms.elements();
        let mut groups: BTreeMap<char, (BTreeSet<Element>, usize)> = BTreeMap::new();
        for (atom, &letter) in self.wyckoff.iter().enumerate() {
            if letter == NO_LETTER {
                continue;
            }
            let entry = groups.entry(letter).or_default();
            entry.0.insert(elements[atom]);
            entry.1 += 1;
        }
        groups
            .into_iter()
            .map(|(letter, (on, count))| {
                let names = on.iter().map(|e| e.symbol()).collect::<Vec<_>>().join(" ");
                (letter, names, count)
            })
            .collect()
    }

    /// Wyckoff letter of each atom; empty without a space group.
    pub fn wyckoff_letters(&self) -> &[char] {
        &self.wyckoff
    }

    /// Wyckoff letter of an atom, if a space group was found.
    pub fn wyckoff_letter(&self, atom: u32) -> Option<char> {
        self.wyckoff.get(atom as usize).copied().filter(|&c| c != NO_LETTER)
    }

    /// Which symmetry class an atom is in: its orbit in the detected space
    /// group, else its site of the file. Equal for equivalent atoms.
    pub fn equivalence_class(&self, atom: u32) -> u32 {
        match self.orbits.get(atom as usize) {
            Some(&first) if first != NO_ORBIT => first,
            _ => self.structure.atoms.sites()[atom as usize] | (1 << 31),
        }
    }

    fn new(
        info: SceneInfo,
        structure: Structure,
        path: Option<PathBuf>,
        warnings: Vec<String>,
    ) -> Self {
        // Files that list bonds (MOL/SDF, PDB CONECT) keep them; everything
        // else gets bonds from the distance rules.
        let built = build(&structure, None, BondSettings::default(), DisplayOptions::default());
        Self::assemble(info, structure, path, warnings, built)
    }

    fn assemble(
        info: SceneInfo,
        structure: Structure,
        path: Option<PathBuf>,
        warnings: Vec<String>,
        built: Built,
    ) -> Self {
        let mut info = info;
        if !info.facts.iter().any(|(k, _)| *k == "Drawn") {
            info.facts.push(("Drawn", String::new()));
        }
        let elements: Vec<Element> = structure.composition().into_iter().map(|(e, _)| e).collect();
        let mut scene = Self {
            info,
            structure: Arc::new(structure),
            path,
            block: 0,
            bytes: None,
            warnings,
            volume: None,
            bonds: Vec::new(),
            bond_settings: BondSettings::default(),
            stats: Vec::new(),
            display: DisplayModel::default(),
            options: DisplayOptions::default(),
            ligands: Ligands::default(),
            coordination: Vec::new(),
            displacements: Vec::new(),
            center: Vec3::ZERO,
            radius: 1.0,
            elements,
            orbits: Vec::new(),
            rotations: Vec::new(),
            wyckoff: Vec::new(),
            phases: None,
            edited: false,
            from_trajectory: false,
        };
        scene.apply(built);
        scene.displacements = displacements(&scene.structure);
        scene
    }

    /// The scene drawing several phases: the atoms of all, in order, each
    /// phase's moved by its transform; the spheres of the shown ones, each
    /// inside its own boundary, and the bonds of those whose style draws
    /// them. The first layer's cell, symmetry, bonds rules and boundary are
    /// the scene's; its transform is the identity.
    pub fn overlay(layers: &[Layer<'_>]) -> Self {
        let first = layers[0].scene;
        let mut structure = (*first.structure).clone();
        let mut display = DisplayModel::default();
        let mut ligands = Ligands::default();
        let mut layout = PhaseLayout::default();
        let mut coordination = first.coordination.clone();
        let mut sites = Vec::new();
        let with_displacements = layers.iter().any(|l| l.scene.has_displacements());
        let with_orbits = layers.iter().any(|l| !l.scene.orbits.is_empty());
        let (mut displacements, mut orbits, mut wyckoff) = (Vec::new(), Vec::new(), Vec::new());
        for (k, layer) in layers.iter().enumerate() {
            let (scene, t) = (layer.scene, layer.transform);
            let n = scene.atom_count();
            let atom_offset = if k == 0 { 0 } else { structure.atoms.len() as u32 };
            if k > 0 {
                let site_offset = structure.sites.len() as u32;
                structure.sites.extend(scene.structure.sites.iter().cloned());
                let atoms = &scene.structure.atoms;
                for (&p, &site) in atoms.positions().iter().zip(atoms.sites()) {
                    structure.push_atom(t.apply(p), site + site_offset);
                }
                structure.bonds.extend(scene.structure.bonds.iter().map(|b| Bond {
                    a: b.a + atom_offset,
                    b: b.b + atom_offset,
                    order: b.order,
                }));
                for c in &scene.coordination {
                    if !coordination.iter().any(|f| f.element == c.element) {
                        coordination.push(*c);
                    }
                }
            }
            sites.extend(scene.info.sites.iter().cloned());
            let sphere_start = display.spheres.len() as u32;
            if layer.visible {
                let bond_start = display.bonds.len();
                display.append(&scene.display, atom_offset, |p| t.apply(p));
                if !layer.style.draws_bonds() {
                    let bonds = display.bonds.split_off(bond_start);
                    if layer.style == AtomStyle::Wireframe {
                        layout.line_bonds.extend(bonds);
                    }
                }
            }
            ligands.append(&scene.ligands, atom_offset, n, t.rotation.as_mat3());
            if with_displacements {
                if scene.displacements.is_empty() {
                    displacements.extend(std::iter::repeat_n(None, n));
                } else {
                    let turn = |u: &Option<[f32; 6]>| u.map(|u| rotate_u(u, t.rotation));
                    displacements.extend(scene.displacements.iter().map(turn));
                }
            }
            if with_orbits {
                if scene.orbits.len() == n {
                    orbits.extend(scene.orbits.iter().map(|&o| o + atom_offset));
                    wyckoff.extend_from_slice(&scene.wyckoff);
                } else {
                    orbits.extend(std::iter::repeat_n(NO_ORBIT, n));
                    wyckoff.extend(std::iter::repeat_n(NO_LETTER, n));
                }
            }
            layout.layers.push(LayerLayout {
                name: scene.info.name.clone(),
                atoms: atom_offset..atom_offset + n as u32,
                spheres: sphere_start..display.spheres.len() as u32,
                visible: layer.visible,
                style: layer.style,
                transform: t,
                lattice: scene.structure.lattice,
            });
        }
        pad_columns(&mut structure.columns, structure.atoms.len());

        let mut info = first.info.clone();
        info.meta = format!("{} +{}", info.meta, layers.len() - 1);
        let names: Vec<&str> = layers[1..].iter().map(|l| l.scene.info.name.as_str()).collect();
        info.tooltip = format!("{}\nphases over it: {}", info.tooltip, names.join(", "));
        let phases: Vec<String> = layers
            .iter()
            .enumerate()
            .map(|(k, l)| {
                let hidden = if l.visible { "" } else { ", hidden" };
                let atoms = group_thousands(l.scene.atom_count());
                format!("{}. {} ({atoms} atoms{hidden})", k + 1, l.scene.info.name)
            })
            .collect();
        info.facts.retain(|(k, _)| *k != "Drawn" && *k != "Phases");
        info.facts.push(("Phases", phases.join("   ")));
        info.facts.push(("Drawn", drawn_fact(&display)));
        info.sites = sites;
        info.summary = summary(&info.facts, &info.sites, "sites of all phases");
        let elements: Vec<Element> = structure.composition().into_iter().map(|(e, _)| e).collect();
        let (center, radius) = bounding_sphere(display.spheres.iter().map(|s| s.position));
        Self {
            info,
            structure: Arc::new(structure),
            path: first.path.clone(),
            block: first.block,
            bytes: first.bytes.clone(),
            warnings: Vec::new(),
            // Each phase keeps its own grid.
            volume: None,
            // Each phase keeps its own bonds; they are found again there.
            bonds: Vec::new(),
            bond_settings: first.bond_settings.clone(),
            stats: first.stats.clone(),
            display,
            options: first.options,
            ligands,
            coordination,
            displacements,
            center,
            radius,
            elements,
            orbits,
            // Phases share no space group.
            rotations: Vec::new(),
            wyckoff,
            phases: Some(layout),
            edited: first.edited,
            from_trajectory: false,
        }
    }

    /// Whether any atom has displacement parameters to draw as ellipsoids.
    pub fn has_displacements(&self) -> bool {
        !self.displacements.is_empty()
    }

    /// Cartesian U of an atom, if its site has displacement parameters.
    fn displacement(&self, atom: u32) -> Option<DMat3> {
        let [xx, yy, zz, xy, xz, yz] = (*self.displacements.get(atom as usize)?)?.map(f64::from);
        Some(DMat3::from_cols(
            DVec3::new(xx, xy, xz),
            DVec3::new(xy, yy, yz),
            DVec3::new(xz, yz, zz),
        ))
    }

    /// Draws the atoms with displacement parameters as the ellipsoids that
    /// hold them with the probability whose scale is `k` (see
    /// [`mergen3d_geometry::probability_scale`]). Returns how many atoms
    /// could not be drawn so (U not positive definite).
    pub fn apply_ellipsoids(&self, gpu: &mut GpuScene, k: f64) -> usize {
        let mut flat = 0;
        for (sphere, instance) in self.display.spheres.iter().zip(&mut gpu.spheres) {
            if instance.flags & SphereInstance::PIE != 0 {
                continue;
            }
            let Some(u) = self.displacement(sphere.atom) else { continue };
            let Some((m, reach)) = ellipsoid(u, k) else {
                flat += 1;
                continue;
            };
            let words = [m.x_axis.x, m.y_axis.y, m.z_axis.z, m.y_axis.x, m.z_axis.x, m.z_axis.y]
                .map(|w| w as f32);
            let offset = gpu.pies.push_ellipsoid(words);
            *instance = instance.with_ellipsoid(offset, reach as f32);
        }
        flat
    }

    /// Takes new bonds and a new drawing (see [`build`]). Sphere indices
    /// change.
    pub fn apply(&mut self, built: Built) {
        let Built { bonds, bond_settings, stats, display, options, ligands, coordination } = built;
        if let Some(fact) = self.info.facts.iter_mut().find(|(k, _)| *k == "Drawn") {
            fact.1 = drawn_fact(&display);
        }
        (self.center, self.radius) = bounding_sphere(display.spheres.iter().map(|s| s.position));
        self.bonds = bonds;
        self.bond_settings = bond_settings;
        self.stats = stats;
        self.display = display;
        self.options = options;
        self.ligands = ligands;
        self.coordination = coordination;
    }

    /// Shows another frame of a trajectory: the same atoms, placed anew,
    /// with a drawing of their own. The facts stay those of the first
    /// frame, but for the cell.
    pub fn show_frame(&mut self, structure: Arc<Structure>, built: Built) {
        let cell_changed = structure.lattice != self.structure.lattice;
        self.structure = structure;
        self.apply(built);
        if cell_changed {
            self.cell_changed();
        }
    }

    /// Moves the drawn spheres to `positions` (one per sphere) for another
    /// frame of a trajectory whose bonds and drawing are kept.
    pub fn move_frame(&mut self, structure: Arc<Structure>, positions: &[DVec3]) {
        let cell_changed = structure.lattice != self.structure.lattice;
        self.structure = structure;
        self.display
            .spheres
            .par_iter_mut()
            .zip(positions)
            .for_each(|(sphere, &position)| sphere.position = position);
        if cell_changed {
            self.cell_changed();
        }
    }

    /// The readouts that tell the cell, after it changed.
    fn cell_changed(&mut self) {
        let parameters = self.structure.lattice.map(|l| l.parameters());
        self.info.lattice = parameters;
        self.info.cell_readout = cell_readout(parameters.as_ref());
    }

    /// The file the structure was read from, if it was read from one.
    pub fn original(&self) -> Option<Original> {
        let path = self.path.clone().filter(|_| !self.from_trajectory)?;
        Some(Original { path, bytes: self.bytes.clone() })
    }

    /// Elements present, in Hill order.
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    /// Whether the structure has anion formers, which keeps cations of
    /// ionic solids apart (see [`BondRules`]).
    pub fn is_ionic(&self) -> bool {
        self.elements.iter().any(|e| e.is_anion_former())
    }

    /// Whether the file listed bonds of its own.
    pub fn has_file_bonds(&self) -> bool {
        !self.structure.bonds.is_empty()
    }

    pub fn atom_count(&self) -> usize {
        self.structure.atoms.len()
    }

    pub fn center(&self) -> Vec3 {
        self.center
    }

    /// Bounding radius including the largest drawn atom. A structure built
    /// here is framed with room to grow around its first atoms.
    pub fn view_radius(&self, style: AtomStyle, palette: &Palette) -> f32 {
        let largest =
            self.elements.iter().map(|&e| style.radius(palette.radius(e))).fold(0.0, f32::max);
        let radius = self.radius + largest;
        if self.info.meta == NEW_MARK { radius.max(NEW_VIEW_RADIUS) } else { radius }
    }

    /// The scene in the renderer's layout, colored by `palette`. Sizes are
    /// unscaled; the style scales them in the shaders, so style changes need
    /// no new upload. Unit cell edges take `cell_color`.
    pub fn gpu_scene(&self, cell_color: [u8; 3], palette: &Palette) -> GpuScene {
        let atoms = &self.structure.atoms;
        let elements = atoms.elements();
        let occupancies = atoms.occupancies();
        let mut pies = PieTable::default();
        let mut pie_of_atom: Vec<(u32, u32)> = Vec::new();
        let spheres = self
            .display
            .spheres
            .iter()
            .map(|sphere| {
                let atom = sphere.atom;
                let members =
                    self.display.mixed_members(atom).unwrap_or(std::slice::from_ref(&atom));
                // The member with the largest share sets size and bond color.
                let main = members
                    .iter()
                    .copied()
                    .max_by(|&a, &b| occupancies[a as usize].total_cmp(&occupancies[b as usize]))
                    .unwrap_or(atom);
                let element = elements[main as usize];
                let instance = SphereInstance::new(
                    sphere.position.as_vec3(),
                    palette.radius(element),
                    palette.color(element),
                );
                let total: f32 = members.iter().map(|&m| occupancies[m as usize]).sum();
                if members.len() == 1 && total >= 0.999 {
                    return instance;
                }
                let offset = match pie_of_atom.binary_search_by_key(&atom, |&(a, _)| a) {
                    Ok(i) => pie_of_atom[i].1,
                    Err(i) => {
                        let mut wedges: Vec<([u8; 3], f32)> = members
                            .iter()
                            .map(|&m| {
                                (palette.color(elements[m as usize]), occupancies[m as usize])
                            })
                            .collect();
                        if total < 0.999 {
                            wedges.push((VACANCY, 1.0 - total));
                        }
                        let offset = pies.push(&wedges);
                        pie_of_atom.insert(i, (atom, offset));
                        offset
                    }
                };
                instance.with_pie(offset)
            })
            .collect();
        let bonds = self.display.bonds.iter().map(|&spheres| BondInstance { spheres }).collect();
        let lines = self.cell_lines(cell_color);
        GpuScene { spheres, bonds, pies, lines, ..GpuScene::default() }
    }

    /// Of several phases, gives each sphere the radius of its phase's style
    /// at radius scale `scale`; the first's style is `first_style`.
    pub fn apply_phase_radii(&self, gpu: &mut GpuScene, first_style: AtomStyle, scale: f32) {
        let Some(layout) = &self.phases else { return };
        for (k, layer) in layout.layers.iter().enumerate() {
            let style = if k == 0 { first_style } else { layer.style };
            let range = layer.spheres.start as usize..layer.spheres.end as usize;
            for sphere in &mut gpu.spheres[range] {
                *sphere = sphere.with_fixed_radius(style.drawn_radius(sphere.radius, scale));
            }
        }
    }

    /// The edges of the unit cell, if there is one; of each shown phase's
    /// cell in a scene of several.
    pub fn cell_lines(&self, color: [u8; 3]) -> Vec<LineInstance> {
        match &self.phases {
            None => self
                .structure
                .lattice
                .map_or_else(Vec::new, |lattice| cell_edges(&lattice, color, |p| p)),
            Some(layout) => layout
                .layers
                .iter()
                .filter(|l| l.visible)
                .filter_map(|l| Some(cell_edges(&l.lattice?, color, |p| l.transform.apply(p))))
                .flatten()
                .collect(),
        }
    }

    /// Where each phase lies, for a scene of several.
    pub fn phase_layout(&self) -> Option<&PhaseLayout> {
        self.phases.as_ref()
    }

    /// The bonds of phases drawn as wireframe, as lines half in the color
    /// of each end; none where `hidden` says an end is hidden.
    pub fn phase_bond_lines(
        &self,
        palette: &Palette,
        hidden: impl Fn(u32) -> bool,
    ) -> Vec<LineInstance> {
        let Some(layout) = &self.phases else { return Vec::new() };
        let elements = self.structure.atoms.elements();
        let spheres = &self.display.spheres;
        let mut lines = Vec::with_capacity(2 * layout.line_bonds.len());
        for &[a, b] in &layout.line_bonds {
            if hidden(a) || hidden(b) {
                continue;
            }
            let (sa, sb) = (&spheres[a as usize], &spheres[b as usize]);
            let (pa, pb) = (sa.position.as_vec3(), sb.position.as_vec3());
            let middle = 0.5 * (pa + pb);
            lines.push(LineInstance::new(pa, middle, palette.color(elements[sa.atom as usize])));
            lines.push(LineInstance::new(middle, pb, palette.color(elements[sb.atom as usize])));
        }
        lines
    }

    /// Cartesian position (Å) of `atom` moved by the cell vectors `image`
    /// of its phase.
    pub fn image_position(&self, atom: u32, image: [i16; 3]) -> Option<DVec3> {
        let stored = *self.structure.atoms.positions().get(atom as usize)?;
        let image = DVec3::from(image.map(f64::from));
        let shift = match &self.phases {
            Some(layout) => {
                let layer = &layout.layers[layout.phase_of_atom(atom)];
                layer
                    .lattice
                    .map_or(DVec3::ZERO, |l| layer.transform.rotation * l.to_cartesian(image))
            }
            None => self.structure.lattice.map_or(DVec3::ZERO, |l| l.to_cartesian(image)),
        };
        Some(stored + shift)
    }

    /// Fractional coordinates of a drawn `position` of `atom`, in the cell
    /// of its phase.
    fn fractional(&self, atom: u32, position: DVec3) -> Option<DVec3> {
        match &self.phases {
            Some(layout) => {
                let layer = &layout.layers[layout.phase_of_atom(atom)];
                Some(layer.lattice?.to_fractional(layer.transform.undo(position)))
            }
            None => Some(self.structure.lattice?.to_fractional(position)),
        }
    }

    /// Hydrogen bonds between drawn spheres: `[hydrogen, acceptor]` pairs.
    pub fn hydrogen_bonds(&self, criteria: &HydrogenBondCriteria) -> Vec<[u32; 2]> {
        let elements = self.structure.atoms.elements();
        let spheres = &self.display.spheres;
        if !spheres.iter().any(|s| elements[s.atom as usize] == Element::H) {
            return Vec::new();
        }
        let positions: Vec<DVec3> = spheres.iter().map(|s| s.position).collect();
        let sphere_elements: Vec<Element> =
            spheres.iter().map(|s| elements[s.atom as usize]).collect();
        mergen3d_geometry::hydrogen_bonds(
            &positions,
            &sphere_elements,
            &self.display.bonds,
            criteria,
        )
    }
}

impl Scene {
    /// Spheres drawn (atoms and their periodic images).
    pub fn sphere_count(&self) -> usize {
        self.display.spheres.len()
    }

    pub fn sphere_position(&self, sphere: u32) -> Option<Vec3> {
        self.display.spheres.get(sphere as usize).map(|s| s.position.as_vec3())
    }

    /// The atoms a sphere shows: one, or all members of a mixed site.
    fn sphere_atoms(&self, sphere: u32) -> Option<&[u32]> {
        let s = self.display.spheres.get(sphere as usize)?;
        Some(self.display.mixed_members(s.atom).unwrap_or(std::slice::from_ref(&s.atom)))
    }

    /// Site label of an atom, or its element symbol if the site has none.
    pub fn atom_label(&self, atom: u32) -> &str {
        let atoms = &self.structure.atoms;
        let site = atoms.sites()[atom as usize] as usize;
        match self.structure.sites.get(site) {
            Some(site) if !site.label.is_empty() => &site.label,
            _ => atoms.elements()[atom as usize].symbol(),
        }
    }

    /// Label text of a sphere: its site label, `Fe1/Ni1` for mixed sites.
    pub fn sphere_label(&self, sphere: u32) -> String {
        self.sphere_atoms(sphere).map_or_else(String::new, |atoms| {
            atoms.iter().map(|&a| self.atom_label(a)).collect::<Vec<_>>().join("/")
        })
    }

    /// What the hover card says about a sphere.
    pub fn sphere_card(&self, sphere: u32) -> Option<InfoCard> {
        let drawn = self.display.spheres.get(sphere as usize)?;
        let members = self.sphere_atoms(sphere)?;
        let atoms = &self.structure.atoms;
        let elements: Vec<&str> =
            members.iter().map(|&a| atoms.elements()[a as usize].symbol()).collect();
        let title = format!("{}  ·  {}", self.sphere_label(sphere), elements.join("/"));
        let mut lines = Vec::new();
        if let Some(layout) = &self.phases {
            let k = layout.phase_of_atom(drawn.atom);
            lines.push(format!("phase {}  ·  {}", k + 1, layout.layers[k].name));
        }
        if let Some(f) = self.fractional(drawn.atom, drawn.position) {
            let f = f.to_array().map(|v| unsigned_zero(v, 5));
            lines.push(format!("frac  {:>8.5} {:>8.5} {:>8.5}", f[0], f[1], f[2]));
        }
        let p = drawn.position.to_array().map(|v| unsigned_zero(v, 4));
        lines.push(format!("xyz   {:>8.4} {:>8.4} {:>8.4} Å", p[0], p[1], p[2]));
        let occupancy: f32 = members.iter().map(|&a| atoms.occupancies()[a as usize]).sum();
        let mut site = format!("occ   {occupancy:.3}");
        let row = self.info.sites.get(atoms.sites()[drawn.atom as usize] as usize);
        if let Some(row) = row.filter(|r| !r.wyckoff.is_empty()) {
            write!(site, "  ·  {}", row.wyckoff).expect("writing to a String");
            if !row.site_symmetry.is_empty() {
                write!(site, "  ·  {}", row.site_symmetry).expect("writing to a String");
            }
        }
        lines.push(site);
        if let Some(u) = self.displacement(drawn.atom) {
            lines.push(format!("Ueq   {:.5} Å²", equivalent_u(u)));
        }
        let mut index = format!("atom  #{}", group_thousands(drawn.atom as usize + 1));
        if drawn.image != [0; 3] {
            let [a, b, c] = drawn.image;
            write!(index, "  ·  image {a:+} {b:+} {c:+}").expect("writing to a String");
        }
        lines.push(index);
        Some(InfoCard { title, lines })
    }

    /// What the hover card says about a bond.
    pub fn bond_card(&self, bond: u32) -> Option<InfoCard> {
        let [a, b] = *self.display.bonds.get(bond as usize)?;
        let spheres = &self.display.spheres;
        let length = spheres[a as usize].position.distance(spheres[b as usize].position);
        Some(InfoCard {
            title: format!("{} — {}", self.sphere_label(a), self.sphere_label(b)),
            lines: vec![format!("bond  {length:.4} Å")],
        })
    }

    /// The polyhedron around a sphere and its name, e.g. `TiO6 octahedron`.
    fn polyhedron(&self, sphere: u32) -> Option<(String, polyhedra::Polyhedron)> {
        let drawn = self.display.spheres.get(sphere as usize)?;
        let shape = polyhedra::polyhedron(&self.ligands, drawn.atom)?;
        let elements = self.structure.atoms.elements();
        let (ligands, _) = self.ligands.of(drawn.atom);
        let formula = polyhedra::formula(
            elements[drawn.atom as usize],
            ligands.iter().map(|&a| elements[a as usize]),
        );
        Some((format!("{formula} {}", shape.shape_name()), shape))
    }

    pub fn polyhedron_name(&self, sphere: u32) -> Option<String> {
        self.polyhedron(sphere).map(|(name, _)| name)
    }

    /// What the hover card says about the polyhedron around a sphere.
    pub fn polyhedron_card(&self, sphere: u32) -> Option<InfoCard> {
        let (name, shape) = self.polyhedron(sphere)?;
        let title = format!("{}  ·  {name}", self.sphere_label(sphere));
        let mut lines = vec![
            format!("CN    {}", shape.coordination()),
            format!("V     {:.4} Å³", shape.volume()),
            format!("⟨d⟩   {:.4} Å", shape.mean_bond_length()),
            format!("D     {:.5}", shape.distortion_index()),
        ];
        if let Some(elongation) = shape.quadratic_elongation() {
            lines.push(format!("⟨λ⟩   {elongation:.5}"));
        }
        Some(InfoCard { title, lines })
    }

    /// Rows for the Output panel about the selected spheres: their count,
    /// the first few with positions, and the distance between two.
    pub fn selection_rows(&self, selected: &[u32], total: usize) -> Vec<(String, String)> {
        const LISTED: usize = 8;
        let mut rows = vec![(
            "Selected".to_owned(),
            format!(
                "{} of {} spheres",
                group_thousands(total),
                group_thousands(self.sphere_count())
            ),
        )];
        for &sphere in selected.iter().take(LISTED) {
            let Some(drawn) = self.display.spheres.get(sphere as usize) else { continue };
            let position = match self.fractional(drawn.atom, drawn.position) {
                Some(f) => {
                    let f = f.to_array().map(|v| unsigned_zero(v, 5));
                    format!("{:>8.5} {:>8.5} {:>8.5}", f[0], f[1], f[2])
                }
                None => {
                    let p = drawn.position.to_array().map(|v| unsigned_zero(v, 4));
                    format!("{:>8.4} {:>8.4} {:>8.4} Å", p[0], p[1], p[2])
                }
            };
            rows.push((self.sphere_label(sphere), position));
        }
        if total > LISTED {
            rows.push((String::new(), format!("… {} more", group_thousands(total - LISTED))));
        }
        if let [a, b] = selected {
            let spheres = &self.display.spheres;
            let d = spheres[*a as usize].position.distance(spheres[*b as usize].position);
            rows.push(("Distance".to_owned(), format!("{d:.4} Å")));
        }
        rows
    }
}

/// The twelve edges of the unit cell.
fn cell_edges(
    lattice: &Lattice,
    color: [u8; 3],
    place: impl Fn(DVec3) -> DVec3,
) -> Vec<LineInstance> {
    let corner = |i: u32| {
        let f = DVec3::new(f64::from(i & 1), f64::from((i >> 1) & 1), f64::from((i >> 2) & 1));
        place(lattice.to_cartesian(f)).as_vec3()
    };
    let mut edges = Vec::with_capacity(12);
    for i in 0..8u32 {
        for axis in [1u32, 2, 4] {
            if i & axis == 0 {
                edges.push(LineInstance::new(corner(i), corner(i | axis), color));
            }
        }
    }
    edges
}

/// Cartesian U (xx, yy, zz, xy, xz, yz) turned by `rotation`: R U Rᵀ.
fn rotate_u([xx, yy, zz, xy, xz, yz]: [f32; 6], rotation: DMat3) -> [f32; 6] {
    let [xx, yy, zz, xy, xz, yz] = [xx, yy, zz, xy, xz, yz].map(f64::from);
    let u =
        DMat3::from_cols(DVec3::new(xx, xy, xz), DVec3::new(xy, yy, yz), DVec3::new(xz, yz, zz));
    let t = rotation * u * rotation.transpose();
    let (x, y, z) = (t.x_axis, t.y_axis, t.z_axis);
    [x.x, y.y, z.z, y.x, z.x, z.y].map(|w| w as f32)
}

/// Extends per-atom columns to `atoms` rows: phases without the column
/// have zero vectors (not drawn as arrows), no value (NaN), 0, false or
/// empty text.
fn pad_columns(columns: &mut [mergen3d_core::Column], atoms: usize) {
    for column in columns {
        let missing = atoms.saturating_sub(column.data.rows());
        match &mut column.data {
            ColumnData::Real { width, values } => {
                let fill = if *width == 3 { 0.0 } else { f64::NAN };
                values.extend(std::iter::repeat_n(fill, missing * *width));
            }
            ColumnData::Integer { width, values } => {
                values.extend(std::iter::repeat_n(0, missing * *width));
            }
            ColumnData::Logical { width, values } => {
                values.extend(std::iter::repeat_n(false, missing * *width));
            }
            ColumnData::Text(values) => values.extend(std::iter::repeat_n(String::new(), missing)),
        }
    }
}

/// Center of the bounding box and the largest distance from it.
fn bounding_sphere(points: impl Iterator<Item = DVec3> + Clone) -> (Vec3, f32) {
    let Some((lo, hi)) = points.clone().fold(None, |acc: Option<(DVec3, DVec3)>, p| {
        Some(acc.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))))
    }) else {
        return (Vec3::ZERO, 1.0);
    };
    let center = 0.5 * (lo + hi);
    let radius = points.map(|p| p.distance_squared(center)).fold(0.0, f64::max).sqrt();
    (center.as_vec3(), radius as f32)
}

/// Cartesian U of every atom whose site has displacement parameters,
/// turned by the symmetry operation that made the atom from its site.
fn displacements(structure: &Structure) -> Vec<Option<[f32; 6]>> {
    let sites = &structure.sites;
    if !sites.iter().any(|s| s.u_aniso.is_some() || s.u_iso.is_some()) {
        return Vec::new();
    }
    let identity = [SymOp::IDENTITY];
    let ops = match &structure.symmetry {
        Some(symmetry) if !symmetry.ops.is_empty() => symmetry.ops.as_slice(),
        _ => &identity,
    };
    let atom_sites = structure.atoms.sites();
    (0..structure.atoms.len())
        .into_par_iter()
        .map(|atom| {
            let site = &sites[atom_sites[atom] as usize];
            let u = match (site.u_aniso, site.u_iso, structure.lattice) {
                (Some(aniso), _, Some(lattice)) => {
                    let u = cartesian_u(&lattice, aniso);
                    let op = site.fract.zip(structure.fractional(atom)).and_then(|(from, to)| {
                        generating_op(ops, from, to, &lattice, ORBIT_TOLERANCE)
                    });
                    op.map_or(u, |op| transform_u(&lattice, op, u))
                }
                (_, Some(iso), _) => isotropic_u(iso),
                _ => return None,
            };
            let (x, y, z) = (u.x_axis, u.y_axis, u.z_axis);
            Some([x.x, y.y, z.z, y.x, z.x, z.y].map(|w| w as f32))
        })
        .collect()
}

/// How far (Å) an atom may lie from the image of its site's position under
/// the operation that made it: positions were snapped when expanded.
const ORBIT_TOLERANCE: f64 = 0.05;

/// SrTiO3's asymmetric unit expanded with the operations of Pm-3m.
fn demo_parent_cell() -> Structure {
    let lattice =
        Lattice::from_parameters(LatticeParameters::cubic(f64::from(SRTIO3_A))).expect("a cube");
    let element = |symbol| Element::from_symbol(symbol).expect("a real element");
    let sites = vec![
        Site::new("Sr1", element("Sr")).at(DVec3::ZERO),
        Site::new("Ti1", element("Ti")).at(DVec3::splat(0.5)),
        Site::new("O1", element("O")).at(DVec3::new(0.0, 0.5, 0.5)),
    ];
    let symmetry = DeclaredSymmetry {
        hm_symbol: Some("P m -3 m".into()),
        number: Some(221),
        ops: tables::operations_for_number(221).expect("group 221 exists"),
        ..DeclaredSymmetry::default()
    };
    Structure::from_asymmetric_unit(DEMO_NAME, lattice, sites, symmetry, ExpandOptions::default())
}

/// The file a scene came from, to be read again when the structure is saved.
#[derive(Clone, Debug)]
pub struct Original {
    path: PathBuf,
    /// Its contents, if a project kept them.
    bytes: Option<Arc<[u8]>>,
}

/// Writes `structure` to `path`. An input file written as one of the program
/// its `original` was for keeps everything else that said.
pub fn save_structure(
    path: &Path,
    structure: &Structure,
    format: Option<Format>,
    original: Option<&Original>,
) -> Result<(), WriteError> {
    let input = format.or_else(|| Format::from_path(path)).is_some_and(Format::is_input);
    let original = original.filter(|_| input).and_then(|o| {
        let bytes = match &o.bytes {
            Some(bytes) => bytes.to_vec(),
            None => std::fs::read(&o.path).ok()?,
        };
        Some((bytes, o.path.as_path()))
    });
    mergen3d_io::write_file_like(path, std::slice::from_ref(structure), format, original)
}

/// `CIF`, `POSCAR`, … for the document tab.
fn short_name(format: Format) -> &'static str {
    match format {
        Format::Cif => "CIF",
        Format::Poscar => "POSCAR",
        Format::Xyz => "XYZ",
        Format::Pdb => "PDB",
        Format::Mol => "SDF",
        Format::Xsf => "XSF",
        Format::Cube => "cube",
        Format::LammpsData => "LAMMPS",
        Format::EspressoInput => "QE IN",
        Format::CastepCell => "CELL",
        Format::AimsGeometry => "AIMS IN",
        Format::GaussianInput => "GJF",
        Format::OrcaInput => "ORCA IN",
    }
}

fn compression_note(compression: Compression) -> String {
    compression.extension().map_or_else(String::new, |e| format!(", {e} compressed"))
}

fn space_group_text(analysis: &Analysis) -> String {
    format!("{} ({})", analysis.hm_compact(), analysis.number)
}

/// The space group the file states, when none was detected.
fn declared_text(structure: &Structure) -> Option<String> {
    let declared = structure.symmetry.as_ref()?;
    let symbol: Option<String> =
        declared.hm_symbol.as_ref().map(|s| s.split_whitespace().collect());
    match (symbol, declared.number) {
        (Some(symbol), Some(number)) => Some(format!("{symbol} ({number})")),
        (Some(symbol), None) => Some(symbol),
        (None, Some(number)) => Some(format!("No. {number}")),
        (None, None) => None,
    }
}

fn cell_readout(lattice: Option<&LatticeParameters>) -> String {
    let Some(p) = lattice else { return "MOLECULE · NO CELL".into() };
    let equal = (p.a - p.b).abs() < 1e-4 && (p.b - p.c).abs() < 1e-4;
    if equal {
        format!("a = {:.3} Å", p.a)
    } else {
        format!("a b c = {:.3} × {:.3} × {:.3} Å", p.a, p.b, p.c)
    }
}

/// `5  (Sr 1, Ti 1, O 3)`: atoms per element, in Hill order.
fn atom_counts(structure: &Structure) -> String {
    let mut counts = vec![0_usize; Element::MAX_Z as usize + 1];
    for element in structure.atoms.elements() {
        counts[element.z() as usize] += 1;
    }
    let parts: Vec<String> = structure
        .composition()
        .iter()
        .map(|&(e, _)| format!("{e} {}", group_thousands(counts[e.z() as usize])))
        .collect();
    let shown =
        if parts.len() > 8 { format!("{}, …", parts[..8].join(", ")) } else { parts.join(", ") };
    format!("{}  ({shown})", group_thousands(structure.atoms.len()))
}

/// A title for display: COD and journal CIFs mark up names with HTML tags
/// (`<i>N</i>-methyl…`), which are dropped.
fn plain_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut in_tag = false;
    for c in title.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if out.is_empty() { "—".to_owned() } else { out }
}

fn facts(
    structure: &Structure,
    analysis: Option<&Analysis>,
    file: Option<String>,
) -> Vec<(&'static str, String)> {
    let title = plain_title(&structure.title);
    let mut facts = vec![("Title", title)];
    if let Some(file) = file {
        facts.push(("File", file));
    }
    let (formula, z) = structure.reduced_formula();
    let formula =
        if structure.is_periodic() && z > 1 { format!("{formula}  (Z = {z})") } else { formula };
    facts.push(("Formula", if structure.atoms.is_empty() { "—".into() } else { formula }));

    let declared = declared_text(structure);
    match analysis {
        Some(a) => {
            let system = CrystalSystem::from_number(a.number).map_or("", CrystalSystem::name);
            facts.push(("Space group", format!("{} (No. {}), {system}", a.hm_compact(), a.number)));
            let declared_number = structure.symmetry.as_ref().and_then(|d| d.number);
            if let (Some(text), Some(number)) = (&declared, declared_number)
                && number != a.number
            {
                facts.push(("Declared", text.clone()));
            }
        }
        None if structure.is_periodic() => {
            let text =
                declared.map_or_else(|| "not determined".into(), |d| format!("{d} · as declared"));
            facts.push(("Space group", text));
        }
        None => {}
    }
    if let Some(magnetic) = magnetic_group(structure) {
        facts.push(("Magnetic group", magnetic));
    }
    if let Some(lattice) = structure.lattice {
        let p = lattice.parameters();
        facts.push((
            "Lattice",
            format!(
                "a = {:.5}  b = {:.5}  c = {:.5} Å   α = {:.3}  β = {:.3}  γ = {:.3}°",
                p.a, p.b, p.c, p.alpha, p.beta, p.gamma
            ),
        ));
        let volume = lattice.volume();
        let density = match density(structure) {
            Some(rho) => format!("   ρ = {rho:.4} g/cm³"),
            None => String::new(),
        };
        facts.push(("Unit cell", format!("V = {volume:.3} Å³{density}")));
    }
    facts.push(("Atoms", atom_counts(structure)));
    facts
}

/// The magnetic space group a magnetic CIF names.
fn magnetic_group(structure: &Structure) -> Option<String> {
    ["_space_group_magn_name_bns", "_space_group_magn_name_og"].iter().zip(["BNS", "OG"]).find_map(
        |(tag, setting)| {
            let (_, name) = structure.info.iter().find(|(k, _)| k == tag)?;
            Some(format!("{} ({setting})", name.trim()))
        },
    )
}

/// Grams of the cell's atoms (weighted by occupancy) per cm³.
fn density(structure: &Structure) -> Option<f64> {
    /// g/cm³ of one atomic mass unit per Å³.
    const AMU_PER_CUBIC_ANGSTROM: f64 = 1.660_539_066_6;
    let volume = structure.lattice?.volume();
    let sites = &structure.sites;
    let mass: f64 = structure
        .atoms
        .elements()
        .iter()
        .zip(structure.atoms.sites())
        .map(|(e, &s)| e.mass() * sites.get(s as usize).map_or(1.0, |s| s.occupancy))
        .sum();
    (volume > 0.0 && mass > 0.0).then_some(mass / volume * AMU_PER_CUBIC_ANGSTROM)
}

fn site_rows(structure: &Structure, analysis: Option<&Analysis>) -> Vec<SiteRow> {
    // Atoms per orbit, by its first atom.
    let mut orbit_size = vec![0_usize; structure.atoms.len()];
    if let Some(a) = analysis.filter(|a| a.orbits.len() == structure.atoms.len()) {
        for &first in &a.orbits {
            orbit_size[first as usize] += 1;
        }
    }
    let mut counts = vec![0_usize; structure.sites.len()];
    let mut first_atom: Vec<Option<usize>> = vec![None; structure.sites.len()];
    let mut letters: Vec<BTreeSet<char>> = vec![BTreeSet::new(); structure.sites.len()];
    for (atom, &site) in structure.atoms.sites().iter().enumerate() {
        let site = site as usize;
        counts[site] += 1;
        first_atom[site].get_or_insert(atom);
        if let Some(a) = analysis {
            letters[site].insert(a.wyckoff[atom]);
        }
    }
    structure
        .sites
        .iter()
        .enumerate()
        .map(|(i, site)| {
            let (wyckoff, site_symmetry) = match (letters[i].len(), analysis, first_atom[i]) {
                (1, Some(a), Some(first)) => {
                    let letter = letters[i].first().expect("one letter");
                    let size = a.orbits.get(first).map_or(counts[i], |&o| orbit_size[o as usize]);
                    (format!("{}{letter}", a.multiplicity(size)), a.site_symmetry[first].clone())
                }
                (0 | 1, ..) => (String::new(), String::new()),
                _ => (
                    letters[i].iter().map(char::to_string).collect::<Vec<_>>().join(", "),
                    String::new(),
                ),
            };
            SiteRow {
                label: site.label.clone(),
                element: site.element,
                fract: site.fract,
                occupancy: site.occupancy,
                count: counts[i],
                wyckoff,
                site_symmetry,
            }
        })
        .collect()
}

/// Plain-text facts and site table, for the clipboard.
fn summary(facts: &[(&'static str, String)], rows: &[SiteRow], heading: &str) -> String {
    let mut out = String::new();
    for (key, value) in facts {
        let _ = writeln!(out, "{key:<15}{value}");
    }
    let _ = writeln!(out, "\nStructure parameters ({heading})");
    let _ = writeln!(out, "      Label  Elem      x        y        z     Occ.   Site  Sym.");
    for (i, row) in rows.iter().enumerate() {
        let [x, y, z] = row.fract.map_or_else(
            || ["—".to_owned(), "—".into(), "—".into()],
            |f| f.to_array().map(|v| format!("{v:8.5}")),
        );
        let _ = writeln!(
            out,
            "  {:>3}  {:<5}  {:<4} {x:>8} {y:>8} {z:>8}  {:.3}   {:<4}  {}",
            i + 1,
            row.label,
            row.element.symbol(),
            row.occupancy,
            row.wyckoff,
            row.site_symmetry
        );
    }
    out
}

/// Fractional coordinate as printed in compact tables: `0`, `½`, or decimals.
pub fn fraction(v: f64) -> String {
    const EPS: f64 = 1e-6;
    if v.abs() < EPS {
        "0".into()
    } else if (v - 0.5).abs() < EPS {
        "½".into()
    } else {
        format!("{v:.4}")
    }
}

/// `1234567` → `"1,234,567"`.
/// `value` to be printed with `decimals` decimals, made +0 if it would read
/// as `-0.000…` (positions an operation or an edit left a hair below zero).
pub fn unsigned_zero(value: f64, decimals: i32) -> f64 {
    if value.abs() < 0.5 * 10_f64.powi(-decimals) { 0.0 } else { value }
}

pub fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vectors;

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(group_thousands(0), "0");
        assert_eq!(group_thousands(999), "999");
        assert_eq!(group_thousands(1000), "1,000");
        assert_eq!(group_thousands(1_026_895), "1,026,895");
    }

    #[test]
    fn demo_draws_the_supercell_box_with_bonds() {
        let scene = Scene::demo([2; 3]);
        assert_eq!(scene.atom_count(), 40);
        // Ti–O bonds: 6 per Ti; Sr–O: 12 per Sr.
        assert_eq!(scene.bonds.len(), 8 * 6 + 8 * 12);
        // Atoms on the faces of the box show on both sides: 3³ Sr corners,
        // 2³ Ti, and O on the faces of 2×2×2 cells.
        let gpu = scene.gpu_scene([0; 3], &Palette::default());
        assert_eq!(gpu.spheres.len(), 27 + 8 + 3 * 2 * 2 * 3);
        assert_eq!(gpu.lines.len(), 12);
        assert!(gpu.pies.is_empty());
        assert!(gpu.bonds.iter().flat_map(|b| b.spheres).all(|i| (i as usize) < gpu.spheres.len()));
    }

    #[test]
    fn partial_occupancy_draws_pies() {
        let mut structure = Structure::crystal(
            "mixed",
            Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap(),
        );
        let fe = structure
            .add_site(Site::new("Fe1", Element::from_symbol("Fe").unwrap()).with_occupancy(0.6));
        let ni = structure
            .add_site(Site::new("Ni1", Element::from_symbol("Ni").unwrap()).with_occupancy(0.3));
        let o = structure.add_site(Site::new("O1", Element::from_symbol("O").unwrap()));
        structure.push_atom(DVec3::splat(2.0), fe);
        structure.push_atom(DVec3::splat(2.0), ni);
        structure.push_atom(DVec3::new(2.0, 2.0, 0.0), o);
        let scene = Scene::new(SceneInfo::default(), structure, None, Vec::new());
        let gpu = scene.gpu_scene([0; 3], &Palette::default());
        let pie: Vec<_> =
            gpu.spheres.iter().filter(|s| s.flags & SphereInstance::PIE != 0).collect();
        assert_eq!(pie.len(), 1, "one sphere for the mixed Fe/Ni site");
        // Fe, Ni and the 10 % vacancy.
        assert_eq!(gpu.pies.words()[0], 3);
        assert_eq!(
            pie[0].color,
            SphereInstance::new(Vec3::ZERO, 1.0, Element::from_symbol("Fe").unwrap().color()).color
        );
    }

    #[test]
    fn demo_sites_come_from_symmetry_detection() {
        let scene = Scene::demo([3; 3]);
        let rows = &scene.info.sites;
        let wyckoff: Vec<&str> = rows.iter().map(|r| r.wyckoff.as_str()).collect();
        assert_eq!(wyckoff, ["1a", "1b", "3c"], "Wyckoff positions of the parent cell");
        let counts: Vec<usize> = rows.iter().map(|r| r.count).collect();
        assert_eq!(counts, [27, 27, 81], "atoms in the supercell");
        assert_eq!(scene.info.space_group.as_deref(), Some("Pm-3m (221)"));
        let text = &scene.info.summary;
        assert!(text.contains("135  (O 81, Sr 27, Ti 27)"), "{text}");
        assert!(text.contains("V = 59.547"), "{text}");
        assert!(text.contains("O1     O     0.00000  0.50000  0.50000  1.000"), "{text}");
    }

    #[test]
    fn demo_supercells_differ_per_axis() {
        let scene = Scene::demo([2, 4, 3]);
        assert_eq!(scene.atom_count(), 120);
        assert_eq!(scene.info.meta, "2×4×3");
        assert_eq!(scene.info.demo_supercell, Some([2, 4, 3]));
        let box_parameters = scene.structure.lattice.expect("a box").parameters();
        let edges = [box_parameters.a, box_parameters.b, box_parameters.c];
        for (edge, n) in edges.into_iter().zip([2.0, 4.0, 3.0]) {
            assert!((edge - n * f64::from(SRTIO3_A)).abs() < 1e-9, "{edges:?}");
        }
        let counts: Vec<usize> = scene.info.sites.iter().map(|r| r.count).collect();
        assert_eq!(counts, [24, 24, 72]);
        assert!(scene.info.summary.contains("demo supercell 2 × 4 × 3"), "{}", scene.info.summary);
    }

    #[test]
    fn supercells_show_the_wyckoff_multiplicities_of_the_standard_cell() {
        let ops = tables::operations_for_number(136).unwrap();
        let symmetry =
            mergen3d_core::DeclaredSymmetry { number: Some(136), ops, ..Default::default() };
        let lattice = Lattice::from_parameters(mergen3d_core::LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let sites = vec![
            mergen3d_core::Site::new("Ti1", Element::from_symbol("Ti").unwrap()).at(DVec3::ZERO),
            mergen3d_core::Site::new("O1", Element::O).at(DVec3::new(0.3053, 0.3053, 0.0)),
        ];
        let rutile =
            Structure::from_asymmetric_unit("rutile", lattice, sites, symmetry, Default::default());
        let scene = Scene::created(rutile);
        let change = mergen3d_core::cell::CellChange::supercell([2, 2, 3]);
        let big = mergen3d_core::cell::changed(&scene.structure, &change).unwrap();
        let edited = scene.edited(big, false);
        let wyckoff: Vec<&str> = edited.info.sites.iter().map(|r| r.wyckoff.as_str()).collect();
        assert_eq!(wyckoff, ["2a", "4f"]);
        let counts: Vec<usize> = edited.info.sites.iter().map(|r| r.count).collect();
        assert_eq!(counts, [24, 48]);
    }

    #[test]
    fn opened_files_fill_the_panels() {
        let dir = std::env::temp_dir().join(format!("mergen3d-scene-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rutile.cif");
        std::fs::write(
            &path,
            "data_rutile\n_cell_length_a 4.594\n_cell_length_b 4.594\n_cell_length_c 2.959\n\
             _symmetry_space_group_name_H-M 'P 42/m n m'\nloop_\n_atom_site_label\n_atom_site_fract_x\n\
             _atom_site_fract_y\n_atom_site_fract_z\nTi1 0 0 0\nO1 0.3053 0.3053 0\n",
        )
        .unwrap();
        let scene = Scene::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(scene.atom_count(), 6);
        assert_eq!(scene.info.meta, "CIF");
        assert_eq!(scene.info.space_group.as_deref(), Some("P4_2/mnm (136)"));
        let wyckoff: Vec<&str> = scene.info.sites.iter().map(|r| r.wyckoff.as_str()).collect();
        assert_eq!(wyckoff, ["2a", "4f"]);
        assert!(scene.info.facts.iter().any(|(k, v)| *k == "Formula" && v == "O2Ti  (Z = 2)"));
        let palette = Palette::default();
        assert!(
            scene.view_radius(AtomStyle::SpaceFilling, &palette)
                > scene.view_radius(AtomStyle::BallAndStick, &palette)
        );
    }

    #[test]
    fn phases_draw_together_each_placed_and_styled() {
        use crate::phases::{Layer, Placement, Transform};
        let dir = std::env::temp_dir().join(format!("mergen3d-phases-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("water.xyz");
        std::fs::write(
            &path,
            "3
water
O 0 0 0
H 0.96 0 0
H -0.24 0.93 0
",
        )
        .unwrap();
        let water = Scene::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let first = Scene::demo([1; 3]);
        let a = f64::from(SRTIO3_A);
        let shift = Placement { origin: [0.5, 0.0, 0.0], ..Placement::default() }
            .transform(first.structure.lattice.as_ref(), None)
            .unwrap();
        let layer = |scene: &'static Scene, visible, style, transform| Layer {
            scene,
            visible,
            style,
            transform,
        };
        let first: &'static Scene = Box::leak(Box::new(first));
        let water: &'static Scene = Box::leak(Box::new(water));
        let base = layer(first, true, AtomStyle::BallAndStick, Transform::IDENTITY);

        // Space filling: the water's spheres, moved, without its bonds.
        let merged = Scene::overlay(&[base, layer(water, true, AtomStyle::SpaceFilling, shift)]);
        let n = first.sphere_count();
        assert_eq!(merged.atom_count(), first.atom_count() + 3);
        assert_eq!(merged.sphere_count(), n + water.sphere_count());
        assert_eq!(merged.display.bonds, first.display.bonds);
        let moved = merged.display.spheres[n].position - water.display.spheres[0].position;
        assert!((moved - DVec3::new(0.5 * a, 0.0, 0.0)).length() < 1e-9);
        let layout = merged.phase_layout().unwrap();
        assert_eq!(layout.phase_of_sphere(n as u32), Some(1));
        assert_eq!(layout.phase_of_atom(first.atom_count() as u32), 1);
        let card = merged.sphere_card(n as u32).unwrap();
        assert_eq!(card.lines[0], "phase 2  ·  water.xyz");
        let atom = merged.display.spheres[n].atom;
        assert_eq!(merged.image_position(atom, [0; 3]), Some(merged.display.spheres[n].position));
        assert_eq!(merged.cell_lines([0; 3]).len(), 12, "the molecule has no cell");
        assert!(merged.info.facts.iter().any(|(k, v)| *k == "Phases" && v.contains("water")));
        assert_eq!(merged.info.sites.len(), merged.structure.sites.len());

        // Wireframe: its bonds become lines; a hidden phase keeps its atoms.
        let wire = Scene::overlay(&[base, layer(water, true, AtomStyle::Wireframe, shift)]);
        assert_eq!(wire.phase_layout().unwrap().line_bonds.len(), water.display.bonds.len());
        assert_eq!(wire.phase_bond_lines(&Palette::default(), |_| false).len(), 4);
        let hidden = Scene::overlay(&[
            layer(first, false, AtomStyle::BallAndStick, Transform::IDENTITY),
            layer(water, true, AtomStyle::BallAndStick, shift),
        ]);
        assert_eq!(hidden.sphere_count(), water.sphere_count());
        assert_eq!(hidden.atom_count(), first.atom_count() + 3);
        assert_eq!(hidden.display.bonds.len(), water.display.bonds.len());
        assert!(hidden.cell_lines([0; 3]).is_empty());

        // A turned crystal keeps its cell, octahedra and polyhedron volumes.
        let turn = Placement {
            along: [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            toward: [[0.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
            ..Placement::default()
        };
        let lattice = first.structure.lattice;
        let turn = turn.transform(lattice.as_ref(), lattice.as_ref()).unwrap();
        let both = Scene::overlay(&[base, layer(first, true, AtomStyle::Polyhedral, turn)]);
        assert_eq!(both.cell_lines([0; 3]).len(), 24);
        assert_eq!(both.display.bonds.len(), first.display.bonds.len(), "no bonds in polyhedral");
        let ti = |scene: &Scene, from: usize| {
            (from..scene.sphere_count()).find(|&i| scene.sphere_label(i as u32) == "Ti1").unwrap()
                as u32
        };
        let (mine, theirs) = (ti(&both, 0), ti(&both, n));
        assert_eq!(both.polyhedron_name(theirs).as_deref(), Some("TiO6 octahedron"));
        assert_eq!(
            both.polyhedron_card(mine).unwrap().lines,
            both.polyhedron_card(theirs).unwrap().lines
        );
    }

    #[test]
    fn displacements_turn_with_their_phase() {
        let quarter = DMat3::from_rotation_z(std::f64::consts::FRAC_PI_2);
        let u = rotate_u([0.01, 0.02, 0.03, 0.0, 0.0, 0.0], quarter);
        let expected = [0.02, 0.01, 0.03, 0.0, 0.0, 0.0];
        assert!(u.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-7), "{u:?}");
    }

    #[test]
    fn data_blocks_open_as_separate_scenes() {
        let dir = std::env::temp_dir().join(format!("mergen3d-blocks-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two.cif");
        let block = |name: &str, a: f64| {
            format!(
                "data_{name}
_cell_length_a {a}
_cell_length_b {a}
_cell_length_c {a}
                 _symmetry_space_group_name_H-M 'P m -3 m'
loop_
_atom_site_label
                 _atom_site_fract_x
_atom_site_fract_y
_atom_site_fract_z
Na1 0 0 0
                 Cl1 0.5 0.5 0.5
"
            )
        };
        std::fs::write(&path, block("one", 3.0) + &block("two", 4.0)).unwrap();
        let scenes = Scene::open_all_with(&path, &ReadOptions::default()).unwrap();
        let first = Scene::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(scenes.len(), 2);
        assert_eq!(scenes[1].info.meta, "CIF 2/2");
        assert!(
            scenes[1].info.tooltip.ends_with("structure 2 of 2: two"),
            "{}",
            scenes[1].info.tooltip
        );
        assert_eq!(scenes[1].structure.lattice.unwrap().parameters().a, 4.0);
        // The file's notes go with the first scene only.
        assert!(scenes[1].warnings.is_empty());
        assert_eq!(first.info.meta, "CIF");
        assert!(first.warnings.iter().any(|w| w.contains("holds 2 structures")));
        assert_eq!(scenes[0].info.symmetry.facts[0].1, "Pm-3m (No. 221)");
    }

    #[test]
    fn displacements_turn_with_the_symmetry_that_made_each_atom() {
        let dir = std::env::temp_dir().join(format!("mergen3d-adp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("p4.cif");
        std::fs::write(
            &path,
            "data_p4
_cell_length_a 5
_cell_length_b 5
_cell_length_c 4
             _cell_angle_alpha 90
_cell_angle_beta 90
_cell_angle_gamma 90
             loop_
_symmetry_equiv_pos_as_xyz
x,y,z
-y,x,z
-x,-y,z
y,-x,z
             loop_
_atom_site_label
_atom_site_type_symbol
_atom_site_fract_x
             _atom_site_fract_y
_atom_site_fract_z
Fe1 Fe 0.1 0.2 0.3
             loop_
_atom_site_aniso_label
_atom_site_aniso_U_11
_atom_site_aniso_U_22
             _atom_site_aniso_U_33
_atom_site_aniso_U_12
_atom_site_aniso_U_13
             _atom_site_aniso_U_23
Fe1 0.01 0.03 0.02 0 0 0
",
        )
        .unwrap();
        let scene = Scene::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(scene.has_displacements());
        assert_eq!(scene.atom_count(), 4);
        for atom in 0..4u32 {
            let f = scene.structure.fractional(atom as usize).unwrap();
            let u = scene.displacement(atom).unwrap();
            // Atoms on x = 0.1 or 0.9 have the site's U; the 4-fold turns
            // the others' long axis from y to x.
            let along_x = (f.x - 0.1).abs() < 1e-6 || (f.x - 0.9).abs() < 1e-6;
            let (xx, yy) = if along_x { (0.01, 0.03) } else { (0.03, 0.01) };
            assert!((u.x_axis.x - xx).abs() < 1e-6 && (u.y_axis.y - yy).abs() < 1e-6, "{f}: {u}");
        }
        let mut gpu = scene.gpu_scene([0; 3], &Palette::default());
        assert_eq!(scene.apply_ellipsoids(&mut gpu, 1.5382), 0);
        assert!(gpu.spheres.iter().all(|s| s.flags & SphereInstance::ELLIPSOID != 0));
        assert_eq!(gpu.pies.words().len(), 6 * gpu.spheres.len());
        let card = scene.sphere_card(0).unwrap();
        assert!(card.lines.iter().any(|l| l == "Ueq   0.02000 Å²"), "{:?}", card.lines);
    }

    #[test]
    fn magnetic_cifs_bring_their_moments_and_group() {
        let dir = std::env::temp_dir().join(format!("mergen3d-mcif-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("afm.mcif");
        std::fs::write(
            &path,
            "data_afm
_cell_length_a 4
_cell_length_b 4
_cell_length_c 4
_space_group_magn.name_BNS 'P_I m-3m'
loop_
_space_group_symop_magn_operation.xyz
x,y,z,+1
loop_
_space_group_symop_magn_centering.xyz
x,y,z,+1
x+1/2,y+1/2,z+1/2,-1
loop_
_atom_site_label
_atom_site_fract_x
_atom_site_fract_y
_atom_site_fract_z
Mn1 0 0 0
O1 0.5 0.5 0
loop_
_atom_site_moment.label
_atom_site_moment.crystalaxis_x
_atom_site_moment.crystalaxis_y
_atom_site_moment.crystalaxis_z
Mn1 0 0 4
",
        )
        .unwrap();
        let scene = Scene::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let group = scene.info.facts.iter().find(|(k, _)| *k == "Magnetic group");
        assert_eq!(group.map(|(_, v)| v.as_str()), Some("P_I m-3m (BNS)"));
        let source = mergen3d_io::columns::MAGNETIC_MOMENT;
        assert_eq!(vectors::vector_columns(&scene.structure), [source]);
        let manual = std::collections::BTreeMap::new();
        let moments = vectors::vectors(&scene.structure, source, &manual).unwrap();
        let style = vectors::VectorStyle::for_source(source, moments.longest(scene.atom_count()));
        let mesh = vectors::build_arrows(&scene.display, &moments, &style, |_| false);
        // Every drawn Mn carries a moment, up at the corners and down at
        // the body center; O carries none.
        let elements = scene.structure.atoms.elements();
        let manganese = scene
            .display
            .spheres
            .iter()
            .filter(|s| elements[s.atom as usize].symbol() == "Mn")
            .count();
        assert_eq!(mesh.arrows.len(), manganese);
        for (arrow, &sphere) in mesh.arrows.iter().zip(&mesh.spheres) {
            let position = scene.display.spheres[sphere as usize].position;
            let corner = (position.x / 4.0 - (position.x / 4.0).round()).abs() < 1e-6;
            let up = arrow.tip[2] > arrow.tail[2];
            assert_eq!(up, corner, "{position}");
            // Centered: 3 Å long, half on each side.
            assert!((arrow.tip[2] - arrow.tail[2]).abs() - 3.0 < 1e-5);
            assert!(((arrow.tip[2] + arrow.tail[2]) / 2.0 - position.z as f32).abs() < 1e-5);
        }
    }

    #[test]
    fn wyckoff_positions_and_equivalent_atoms_come_from_the_space_group() {
        let dir = std::env::temp_dir().join(format!("mergen3d-wyckoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rutile.cif");
        std::fs::write(
            &path,
            "data_rutile
_cell_length_a 4.5937
_cell_length_b 4.5937
_cell_length_c 2.9587
_symmetry_space_group_name_H-M 'P 42/m n m'
loop_
_atom_site_label
_atom_site_fract_x
_atom_site_fract_y
_atom_site_fract_z
Ti1 0 0 0
O1 0.30479 0.30479 0
",
        )
        .unwrap();
        let scene = Scene::open(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(scene.wyckoff_groups(), [('a', "Ti".to_owned(), 2), ('f', "O".to_owned(), 4)]);
        let elements = scene.structure.atoms.elements();
        let titanium: Vec<u32> =
            (0..6).filter(|&a| elements[a as usize].symbol() == "Ti").collect();
        let oxygen: Vec<u32> = (0..6).filter(|&a| elements[a as usize].symbol() == "O").collect();
        let class = |a| scene.equivalence_class(a);
        assert!(titanium.iter().all(|&a| class(a) == class(titanium[0])));
        assert!(oxygen.iter().all(|&a| class(a) == class(oxygen[0])));
        assert_ne!(class(titanium[0]), class(oxygen[0]));
        assert_eq!(scene.wyckoff_letter(oxygen[1]), Some('f'));
        // Without a space group, the file's sites say what is equivalent.
        let demo = Scene::demo([1, 1, 1]);
        assert!(demo.wyckoff_groups().is_empty());
        assert_eq!(demo.equivalence_class(0), demo.structure.atoms.sites()[0] | (1 << 31));
    }

    #[test]
    fn missing_files_are_errors() {
        let error = Scene::open(Path::new("no/such/file.cif")).unwrap_err();
        assert!(format!("{error:#}").contains("could not open"));
    }

    #[test]
    fn titles_lose_markup() {
        assert_eq!(
            plain_title("<i>N</i>-Hydroxypyridine  monohydrate"),
            "N-Hydroxypyridine monohydrate"
        );
        assert_eq!(plain_title("Fe<sub>2</sub>O<sub>3</sub>"), "Fe2O3");
        assert_eq!(plain_title("  "), "—");
    }

    #[test]
    fn cards_describe_atoms_and_bonds() {
        let scene = Scene::demo([1; 3]);
        // The Ti in the middle of the cell.
        let ti = (0..scene.sphere_count() as u32)
            .find(|&i| scene.sphere_label(i) == "Ti1")
            .expect("a Ti sphere");
        let card = scene.sphere_card(ti).expect("a card");
        assert_eq!(card.title, "Ti1  ·  Ti");
        assert_eq!(card.lines[0], "frac   0.50000  0.50000  0.50000");
        assert!(card.lines[2].starts_with("occ   1.000  ·  1b"), "{:?}", card.lines);
        let bond = scene.display.bonds.iter().position(|b| b.contains(&ti)).expect("a Ti bond");
        let card = scene.bond_card(bond as u32).expect("a card");
        assert!(card.title.contains("Ti1") && card.title.contains("O1"), "{}", card.title);
        assert_eq!(card.lines, [format!("bond  {:.4} Å", SRTIO3_A / 2.0)]);
        assert_eq!(scene.sphere_card(u32::MAX), None);

        let rows = scene.selection_rows(&[ti, ti], 2);
        assert_eq!(rows[0].1, format!("2 of {} spheres", scene.sphere_count()));
        assert_eq!(rows.last().expect("rows").1, "0.0000 Å");
    }

    #[test]
    fn new_rules_and_boundaries_rebuild_the_drawing() {
        use mergen3d_core::BondRule;
        use mergen3d_core::display::{Boundary, Completion};
        let mut scene = Scene::demo([1; 3]);
        let sr = Element::from_symbol("Sr").unwrap();
        let ti = Element::from_symbol("Ti").unwrap();
        let pairs: Vec<(Element, Element, usize)> =
            scene.stats.iter().map(|s| (s.a, s.b, s.count)).collect();
        assert_eq!(pairs, [(Element::O, ti, 6), (Element::O, sr, 12)]);
        let ti_o = scene.stats[0];
        assert!((ti_o.shortest - f64::from(SRTIO3_A) / 2.0).abs() < 1e-5);
        assert!((ti_o.longest - ti_o.shortest).abs() < 1e-9);
        assert!(scene.is_ionic() && !scene.has_file_bonds());

        // No Sr–O bonds, two cells along a.
        let mut settings = scene.bond_settings.clone();
        settings.rules.set_pair(BondRule::new(sr, Element::O, 0.0, 0.0));
        let options = DisplayOptions {
            boundary: Boundary { min: [0.0; 3], max: [2.0, 1.0, 1.0] },
            completion: Completion::None,
        };
        let spheres = scene.sphere_count();
        scene.apply(build(&scene.structure, None, settings.clone(), options));
        assert_eq!(scene.stats.len(), 1);
        assert_eq!(scene.display.bonds.len(), 2 * 6, "Ti–O in two cells");
        assert!(scene.sphere_count() > spheres);
        assert_eq!(scene.bond_settings, settings);
        let drawn = &scene.info.facts.iter().find(|(k, _)| *k == "Drawn").unwrap().1;
        assert_eq!(*drawn, format!("{} spheres · 12 bonds", scene.sphere_count()));
    }

    #[test]
    fn fractions_print_compactly() {
        assert_eq!(fraction(0.0), "0");
        assert_eq!(fraction(0.5), "½");
        assert_eq!(fraction(0.25), "0.2500");
    }
}
