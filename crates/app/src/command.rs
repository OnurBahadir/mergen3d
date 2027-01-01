//! Edits of the first phase's structure that the window and an `--offscreen`
//! run share. Each turns the structure and its selected atoms into an edit
//! of the history and the atoms to select after it; [`apply`] makes the
//! edits the command line asks for, through [`Editable`]: the window's
//! document, or a [`Headless`] one that keeps only the scene.

use std::path::Path;

use glam::DVec3;
use mergen3d_core::adsorption::{self, ADSORBATES, Adsorbate, SiteOptions, SurfaceSites};
use mergen3d_core::build::{self, BuildError};
use mergen3d_core::cell::{self, CellChange};
use mergen3d_core::doping::{self, Pick};
use mergen3d_core::edit::{Edit, ReplaceContents};
use mergen3d_core::interface::{self, InterfaceSpec, MatchOptions};
use mergen3d_core::surface::{self, SlabSpec};
use mergen3d_core::{DeclaredSymmetry, Element, Lattice, LatticeParameters, Structure};
use mergen3d_io::Format;
use mergen3d_symmetry::standard::{self, StandardCell};
use mergen3d_symmetry::{DEFAULT_SYMPREC, tables};

use crate::cli::{Args, EditArg, ReduceArg};
use crate::editor::{self, Reselect, Target, Transform};
use crate::scene::{Scene, group_thousands};
use crate::selection::SphereSet;
use crate::ui::{DopeTarget, Doping, Reduction};

/// An edit made, or why it could not be.
pub type Made = Result<Box<dyn Edit>, BuildError>;

/// A structure being edited: what the shared edits need of it.
pub trait Editable {
    /// The scene whose structure edits change (the first phase's).
    fn edited_scene(&self) -> &Scene;
    /// The selected atoms of that structure, each once, where drawn.
    fn targets(&self) -> Vec<Target>;
    /// Whether edits keep the space group.
    fn keep_symmetry(&self) -> bool;
    /// Makes `made`, selecting `reselect`'s atoms after it; the status
    /// tells what it did or why it could not.
    fn perform(&mut self, made: Made, reselect: Reselect);
    /// Selects these atoms of the edited structure.
    fn select_atoms(&mut self, atoms: &[u32]);
    /// The status line: what the last edit did.
    fn status(&mut self) -> &mut String;
}

/// An empty structure to start with: a 5 Å cube in P1, or a molecule.
pub fn empty_structure(crystal: bool) -> Structure {
    if !crystal {
        return Structure::molecule("untitled");
    }
    let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.0)).expect("a cube");
    let mut structure = Structure::crystal("untitled", lattice);
    structure.symmetry = Some(build::p1_symmetry());
    structure
}

/// The selected atoms, each once, in the order drawn.
fn selected(e: &impl Editable) -> Vec<u32> {
    e.targets().iter().map(|t| t.atom).collect()
}

/// The selected atoms, to select again after an edit that leaves them
/// numbered as before (`edited` has as many atoms as the structure).
pub fn reselect_same(e: &impl Editable, edited: &Structure) -> Reselect {
    if edited.atoms.len() != e.edited_scene().atom_count() {
        return Reselect::Nothing;
    }
    let mut atoms = selected(e);
    atoms.sort_unstable();
    Reselect::Same(atoms)
}

/// The edit that moves `targets` by `transform`, and which atoms to select
/// after it.
pub fn move_edit(
    structure: &Structure,
    targets: &[Target],
    transform: &Transform,
    keep: bool,
) -> (Made, Reselect) {
    let moves = editor::moved(targets, transform);
    let sites = structure.atoms.sites();
    let mut moved_sites: Vec<u32> = targets.iter().map(|t| sites[t.atom as usize]).collect();
    moved_sites.sort_unstable();
    moved_sites.dedup();
    let reselect = Reselect::Moved {
        atoms: targets.iter().map(|t| t.atom).collect(),
        sites: moved_sites,
        count: structure.atoms.len(),
    };
    let verb = match transform {
        Transform::Move(_) => "Move",
        Transform::Turn { .. } => "Turn",
    };
    (build::place_atoms(structure, &moves, keep, verb), reselect)
}

/// Moves or turns the selected atoms.
pub fn transform_selection(e: &mut impl Editable, transform: Transform) {
    let targets = e.targets();
    if targets.is_empty() {
        *e.status() = "Select atoms to move first".into();
        return;
    }
    let structure = e.edited_scene().structure.clone();
    let (made, reselect) = move_edit(&structure, &targets, &transform, e.keep_symmetry());
    e.perform(made, reselect);
}

/// Deletes the selected atoms (keeping the space group, their sites with
/// all equivalent atoms).
pub fn delete_selected(e: &mut impl Editable) {
    let atoms = selected(e);
    if atoms.is_empty() {
        return;
    }
    let made = build::delete_atoms(&e.edited_scene().structure, &atoms, e.keep_symmetry());
    e.perform(made, Reselect::Nothing);
}

/// Makes the selected atoms `element` (keeping the space group, their
/// whole sites).
pub fn set_selected_element(e: &mut impl Editable, element: Element) {
    let atoms = selected(e);
    if atoms.is_empty() {
        return;
    }
    let made = build::set_element(&e.edited_scene().structure, &atoms, element, e.keep_symmetry());
    e.perform(made, Reselect::Same(atoms));
}

/// Adds an atom of `element` at `at` (Å); keeping the space group, a new
/// site with its equivalent atoms. The new atoms are selected.
pub fn add_atom(e: &mut impl Editable, element: Element, at: DVec3) {
    let structure = e.edited_scene().structure.clone();
    let count = structure.atoms.len() as u32;
    let made = build::add_atoms(&structure, &[(element, at)], e.keep_symmetry());
    e.perform(made, Reselect::AtomsFrom(count));
}

/// Fixes or frees the selected atoms along some axes.
pub fn set_fixed(e: &mut impl Editable, fixed: [Option<bool>; 3]) {
    let mut atoms = selected(e);
    if atoms.is_empty() {
        return;
    }
    atoms.sort_unstable();
    let made = build::set_fixed(&e.edited_scene().structure, &atoms, fixed);
    e.perform(made, Reselect::Same(atoms));
}

/// Gives the structure another cell; atoms keep their fractional or
/// their Cartesian positions.
pub fn set_cell(e: &mut impl Editable, parameters: LatticeParameters, keep_fractional: bool) {
    let lattice = match Lattice::from_parameters(parameters) {
        Ok(lattice) => lattice,
        Err(error) => {
            *e.status() = format!("Cannot edit: {error}");
            return;
        }
    };
    let structure = e.edited_scene().structure.clone();
    let made = build::set_lattice(&structure, lattice, keep_fractional);
    let reselect = if keep_fractional || !build::has_space_group(&structure) {
        reselect_same(e, &structure)
    } else {
        Reselect::Nothing
    };
    e.perform(made, reselect);
}

/// Gives the structure another space group.
pub fn set_space_group(e: &mut impl Editable, symmetry: DeclaredSymmetry) {
    let made = build::set_space_group(&e.edited_scene().structure, symmetry);
    e.perform(made, Reselect::Nothing);
}

/// The edit that Niggli-reduces the cell or makes a standard cell, or why
/// there is none to make.
pub fn reduction_edit(structure: &Structure, reduction: Reduction) -> Result<Made, String> {
    match reduction {
        Reduction::Niggli => {
            let lattice = structure.lattice.ok_or("A molecule has no cell")?;
            match standard::niggli_change(&lattice) {
                Ok(change) if change.is_identity() => {
                    Err("The cell is Niggli-reduced already".into())
                }
                Ok(change) => Ok(cell::change_cell(structure, &change, "Niggli-reduce cell")),
                Err(error) => Err(format!("Cannot reduce the cell: {error}")),
            }
        }
        Reduction::Standard(kind) => match standard::standardized(structure, DEFAULT_SYMPREC, kind)
        {
            Ok(standard) => {
                let description = format!("Make the {} cell", kind.name());
                Ok(Ok(Box::new(ReplaceContents::new(description, standard)) as Box<dyn Edit>))
            }
            Err(error) => Err(format!("Cannot standardize: {error}")),
        },
    }
}

/// The atoms a doping chooses among (`selected` for the selection), and
/// those it chooses.
pub fn dopants(
    structure: &Structure,
    selected: Vec<u32>,
    doping: &Doping,
) -> Result<(Vec<u32>, Vec<u32>), BuildError> {
    let atoms = &structure.atoms;
    let all = 0..atoms.len() as u32;
    let pool: Vec<u32> = match doping.target {
        DopeTarget::Selection => selected,
        DopeTarget::Element(element) => {
            all.filter(|&i| atoms.elements()[i as usize] == element).collect()
        }
        DopeTarget::Site(site) => all.filter(|&i| atoms.sites()[i as usize] == site).collect(),
    };
    let count = doping.amount.of(pool.len());
    let chosen = doping::choose(structure, &pool, count, doping.pick, doping.seed)?;
    Ok((pool, chosen))
}

/// The edit that substitutes (`replace`) or removes the `chosen` atoms,
/// and which atoms to select after it.
pub fn doping_edit(
    structure: &Structure,
    chosen: Vec<u32>,
    replace: Option<Element>,
) -> (Made, Reselect) {
    match replace {
        Some(element) => (doping::substitute(structure, &chosen, element), Reselect::Same(chosen)),
        None => (doping::vacancies(structure, &chosen), Reselect::Nothing),
    }
}

/// The selected atoms, sorted, each once.
pub fn selected_sorted(e: &impl Editable) -> Vec<u32> {
    let mut atoms = selected(e);
    atoms.sort_unstable();
    atoms.dedup();
    atoms
}

/// Substitutes or removes the atoms `doping` chooses.
fn dope(e: &mut impl Editable, doping: &Doping) {
    let structure = e.edited_scene().structure.clone();
    match dopants(&structure, selected_sorted(e), doping) {
        Ok((_, chosen)) => {
            let (made, reselect) = doping_edit(&structure, chosen, doping.replace);
            e.perform(made, reselect);
        }
        Err(error) => e.perform(Err(error), Reselect::Nothing),
    }
}

/// Puts the atoms in one group per element.
pub fn sort_atoms(e: &mut impl Editable) {
    match doping::sort_by_element(&e.edited_scene().structure) {
        Some(edit) => e.perform(Ok(edit), Reselect::Nothing),
        None => *e.status() = "The atoms are grouped by element already".into(),
    }
}

/// The atoms lower than `height` (Å) along the normal of the a–b plane
/// (z for a molecule), and what to say about them.
pub fn atoms_below(structure: &Structure, height: f64) -> (Vec<u32>, String) {
    let normal = structure.lattice.map_or(DVec3::Z, |l| l.a().cross(l.b()).normalize());
    let heights: Vec<f64> = structure.atoms.positions().iter().map(|p| p.dot(normal)).collect();
    let atoms: Vec<u32> =
        (0..heights.len() as u32).filter(|&i| heights[i as usize] < height).collect();
    let (low, high) = heights
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &h| (lo.min(h), hi.max(h)));
    let message = if heights.is_empty() {
        "No atoms".into()
    } else {
        format!(
            "Selected {} atoms below {height:.2} Å (heights {low:.2} to {high:.2} Å)",
            group_thousands(atoms.len())
        )
    };
    (atoms, message)
}

/// Selects the atoms lower than `height` (Å).
pub fn select_below(e: &mut impl Editable, height: f64) {
    let (atoms, message) = atoms_below(&e.edited_scene().structure, height);
    e.select_atoms(&atoms);
    *e.status() = message;
}

/// The edit that puts `adsorbate` on site `index` of `sites`, and which
/// atoms to select after it (the new ones).
pub fn adsorb_edit(
    structure: &Structure,
    sites: &SurfaceSites,
    index: usize,
    adsorbate: &Adsorbate,
    height: Option<f64>,
    turn: f64,
) -> (Made, Reselect) {
    let site = &sites.sites[index];
    let at = adsorption::binding_position(structure, sites, site, adsorbate.binding, height);
    let class = sites.classes.get(site.class).map_or("", |c| c.label.as_str());
    let description = format!("Adsorb {} on {class}", adsorbate.name);
    let count = structure.atoms.len() as u32;
    let made = adsorption::adsorb(structure, adsorbate, at, sites.normal, turn, description)
        .map(|(edit, _)| edit);
    (made, Reselect::AtomsFrom(count))
}

/// The adsorbate an `--adsorb` value names: a ready molecule, or a file's
/// structure binding through its first atom.
pub fn adsorbate_named(name: &str) -> Result<Adsorbate, String> {
    if let Some(ready) = adsorption::adsorbate(name) {
        return Ok(ready);
    }
    let path = Path::new(name);
    if !path.exists() {
        return Err(format!(
            "{name} is neither a molecule of the list ({}) nor a file",
            ADSORBATES.join(", ")
        ));
    }
    let read = mergen3d_io::read_file(path).map_err(|e| e.to_string())?;
    let structure =
        read.structures.into_iter().next().ok_or_else(|| format!("{name} holds no structure"))?;
    Adsorbate::from_structure(&structure, 0).map_err(|e: BuildError| e.to_string())
}

/// `--slab`: prints the terminations, then cuts the slab. Whether it was
/// made.
fn slab(
    e: &mut impl Editable,
    hkl: [i32; 3],
    mut spec: SlabSpec,
    termination: Option<usize>,
) -> bool {
    let structure = e.edited_scene().structure.clone();
    let cut = match surface::cut(&structure, hkl) {
        Ok(cut) => cut,
        Err(error) => {
            tracing::error!("--slab: {error}");
            return false;
        }
    };
    println!(
        "  slab {}: d = {:.4} Å, {} atoms per layer; terminations (top | bottom):",
        surface::miller_text(cut.orientation.hkl),
        cut.orientation.spacing,
        cut.unit.atoms.len()
    );
    for (i, t) in cut.terminations.iter().enumerate() {
        let faces = if t.faces_differ { "faces differ" } else { "matching faces" };
        println!("    {}  {}  ({faces})", i + 1, t.label());
    }
    spec.termination = termination
        .unwrap_or_else(|| cut.terminations.iter().position(|t| !t.faces_differ).unwrap_or(0));
    let slab = match cut.slab(&spec) {
        Ok(slab) => slab,
        Err(error) => {
            tracing::error!("--slab: {error}");
            return false;
        }
    };
    let dipole = slab.dipole.map_or_else(|| "unknown".to_owned(), |d| format!("{d:.3} e·Å"));
    println!(
        "  slab: termination {}, {} atoms, {:.2} Å thick, vacuum {:.2} Å, faces {} | {}, \
         {}stoichiometric, dipole {dipole}, {} fixed",
        spec.termination + 1,
        slab.structure.atoms.len(),
        slab.thickness,
        slab.vacuum,
        slab.top,
        slab.bottom,
        if slab.stoichiometric { "" } else { "not " },
        slab.fixed
    );
    let description = surface::slab_description(cut.orientation.hkl, slab.layers);
    let edit = Box::new(ReplaceContents::new(description, slab.structure)) as Box<dyn Edit>;
    e.perform(Ok(edit), Reselect::Nothing);
    true
}

/// `--interface`: reads the film, prints the matches, stacks the one
/// chosen. Whether it was made.
fn interface(
    e: &mut impl Editable,
    film: &Path,
    choice: usize,
    options: &MatchOptions,
    spec: InterfaceSpec,
) -> bool {
    let read = match mergen3d_io::read_file(film) {
        Ok(read) => read,
        Err(error) => {
            tracing::error!("--interface: could not read {}: {error}", film.display());
            return false;
        }
    };
    let Some(film) = read.structures.into_iter().next() else {
        tracing::error!("--interface: the file holds no structure");
        return false;
    };
    let substrate = e.edited_scene().structure.clone();
    let matches = match interface::find_matches(&substrate, &film, options) {
        Ok(matches) => matches,
        Err(error) => {
            tracing::error!("--interface: {error}");
            return false;
        }
    };
    println!("  interface matches (substrate : film cells):");
    println!(
        "    {:>3} {:>7} {:>9} {:>7} {:>7} {:>6} {:>6}",
        "", "atoms", "area Å²", "εa′ %", "εb′ %", "Δγ °", "twist"
    );
    for (i, m) in matches.iter().take(10).enumerate() {
        let (s, f) = m.multiples();
        println!(
            "    {:>3} {:>7} {:>9.2} {:>+7.2} {:>+7.2} {:>+6.2} {:>6.1}  {s} : {f}",
            i + 1,
            m.atoms,
            m.area,
            m.strain[0] * 100.0,
            m.strain[1] * 100.0,
            m.strain[2],
            m.twist
        );
    }
    let Some(found) = matches.get(choice - 1) else {
        tracing::error!(
            "--interface-match: there are {} matches; allow a larger --max-area or --match-tolerance",
            matches.len()
        );
        return false;
    };
    let made = interface::make_interface(&substrate, &film, found, &spec).map(|(edit, _)| edit);
    e.perform(made, Reselect::Nothing);
    true
}

/// `--adsorb`: prints the site classes, puts the molecule on the one asked
/// for. Whether it was put.
fn adsorb(
    e: &mut impl Editable,
    molecule: &str,
    site: Option<&str>,
    number: usize,
    height: Option<f64>,
    turn: f64,
) -> bool {
    let adsorbate = match adsorbate_named(molecule) {
        Ok(adsorbate) => adsorbate,
        Err(error) => {
            tracing::error!("--adsorb: {error}");
            return false;
        }
    };
    let structure = e.edited_scene().structure.clone();
    let sites = match adsorption::find_sites(&structure, &SiteOptions::default()) {
        Ok(sites) => sites,
        Err(error) => {
            tracing::error!("--adsorb: {error}");
            return false;
        }
    };
    println!("  adsorption sites:");
    for class in &sites.classes {
        println!("    {:<24} ×{}", class.label, class.count);
    }
    let class = match site {
        Some(word) => sites.class_of(word, number),
        None => sites.classes.get(number - 1),
    };
    let Some(class) = class else {
        tracing::error!("--adsorb: there is no site {}:{number}", site.unwrap_or("class"));
        return false;
    };
    let (made, reselect) = adsorb_edit(&structure, &sites, class.first, &adsorbate, height, turn);
    e.perform(made, reselect);
    true
}

/// Makes the edits the command line asks for, in their order, printing
/// what each did, then saves the structure if asked.
pub fn apply(e: &mut impl Editable, args: &Args) {
    for edit in &args.edits {
        match *edit {
            EditArg::Move(shift) => transform_selection(e, Transform::Move(DVec3::from(shift))),
            EditArg::Turn { degrees, axis, lattice } => {
                let Some(center) = editor::center(&e.targets()) else {
                    tracing::error!("--turn: no atoms are selected (use --select)");
                    continue;
                };
                let axis = if lattice {
                    match e.edited_scene().structure.lattice {
                        Some(l) => l.vectors()[axis].normalize(),
                        None => {
                            tracing::error!("--turn: a molecule has no a, b or c axis");
                            continue;
                        }
                    }
                } else {
                    [DVec3::X, DVec3::Y, DVec3::Z][axis]
                };
                let angle = degrees.to_radians();
                transform_selection(e, Transform::Turn { center, axis, angle });
            }
            EditArg::Element(element) => set_selected_element(e, element),
            EditArg::Delete => delete_selected(e),
            EditArg::Add(element, at) => {
                let at = DVec3::from(at);
                let at = match e.edited_scene().structure.lattice {
                    Some(lattice) => lattice.to_cartesian(at),
                    None => at,
                };
                add_atom(e, element, at);
            }
            EditArg::Fix(axes) => set_fixed(e, axes.map(Some)),
            EditArg::Cell([a, b, c, alpha, beta, gamma]) => {
                set_cell(e, LatticeParameters { a, b, c, alpha, beta, gamma }, true);
            }
            EditArg::Supercell(counts) => {
                // Without a file the demo is built at this size.
                if args.open.is_none() && args.new.is_none() {
                    continue;
                }
                let change = CellChange::supercell(counts);
                let description = cell::supercell_description(counts);
                let made = cell::change_cell(&e.edited_scene().structure, &change, description);
                e.perform(made, Reselect::Nothing);
            }
            EditArg::Transform { matrix, origin } => {
                let change = CellChange { matrix, origin: DVec3::from(origin) };
                if change.determinant() <= 0.0 {
                    tracing::error!("--transform: the determinant must be positive");
                    continue;
                }
                let made =
                    cell::change_cell(&e.edited_scene().structure, &change, "Transform cell");
                e.perform(made, Reselect::Nothing);
            }
            EditArg::Reduce(cell) => {
                let reduction = match cell {
                    ReduceArg::Niggli => Reduction::Niggli,
                    ReduceArg::Primitive => Reduction::Standard(StandardCell::Primitive),
                    ReduceArg::Conventional => Reduction::Standard(StandardCell::Conventional),
                };
                match reduction_edit(&e.edited_scene().structure, reduction) {
                    Ok(made) => e.perform(made, Reselect::Nothing),
                    Err(why) => *e.status() = why,
                }
            }
            EditArg::Strain(percent) => {
                let Some(lattice) = e.edited_scene().structure.lattice else {
                    tracing::error!("--strain: a molecule has no cell");
                    continue;
                };
                match cell::strained_axes(&lattice, percent) {
                    Ok(new) => strain(e, new, cell::strain_description(percent)),
                    Err(error) => {
                        tracing::error!("--strain: {error}");
                        continue;
                    }
                }
            }
            EditArg::StrainTensor(voigt) => {
                let Some(lattice) = e.edited_scene().structure.lattice else {
                    tracing::error!("--strain-tensor: a molecule has no cell");
                    continue;
                };
                match cell::strained_tensor(&lattice, voigt) {
                    Ok(new) => strain(e, new, "Strain cell (tensor)".into()),
                    Err(error) => {
                        tracing::error!("--strain-tensor: {error}");
                        continue;
                    }
                }
            }
            EditArg::Dope { ref from, to, amount } => {
                let structure = &e.edited_scene().structure;
                let target = if from.eq_ignore_ascii_case("selection") {
                    DopeTarget::Selection
                } else if let Some(element) = Element::from_symbol(from).filter(|el| {
                    el.symbol() == from.as_str() && structure.atoms.elements().contains(el)
                }) {
                    DopeTarget::Element(element)
                } else if let Some(site) = structure.sites.iter().position(|s| s.label == *from) {
                    DopeTarget::Site(site as u32)
                } else {
                    tracing::error!("doping: the structure has no element or site `{from}`");
                    continue;
                };
                let pick = if args.spread { Pick::Spread } else { Pick::Random };
                dope(e, &Doping { target, amount, replace: to, pick, seed: args.seed });
            }
            EditArg::SortAtoms => sort_atoms(e),
            EditArg::Slab { hkl, spec, termination } => {
                if !slab(e, hkl, spec, termination) {
                    continue;
                }
            }
            EditArg::Interface { ref film, choice, options, spec } => {
                if !interface(e, film, choice, &options, spec) {
                    continue;
                }
            }
            EditArg::Adsorb { ref molecule, ref site, number, height, turn } => {
                if !adsorb(e, molecule, site.as_deref(), number, height, turn) {
                    continue;
                }
            }
            EditArg::SelectBelow(height) => select_below(e, height),
            EditArg::SpaceGroup(ref text) => {
                let parameters = e.edited_scene().structure.lattice.map(|l| l.parameters());
                match tables::declared_symmetry(text, parameters.as_ref()) {
                    Some(symmetry) => set_space_group(e, symmetry),
                    None => {
                        tracing::error!("--space-group: no space group is called `{text}`");
                        continue;
                    }
                }
            }
        }
        println!("  edit: {}", e.status());
    }
    if let Some(path) = &args.save_structure {
        let scene = e.edited_scene();
        let format = Format::from_path(path);
        let original = scene.original();
        match crate::scene::save_structure(path, &scene.structure, format, original.as_ref()) {
            Ok(()) => println!("  structure: {}", path.display()),
            Err(error) => tracing::error!("could not write {}: {error:#}", path.display()),
        }
    }
}

/// Strains the cell to `lattice`; atoms keep their numbers.
fn strain(e: &mut impl Editable, lattice: Lattice, description: String) {
    let structure = e.edited_scene().structure.clone();
    let reselect = reselect_same(e, &structure);
    e.perform(cell::strain(&structure, lattice, description), reselect);
}

/// A structure edited without a window: the scene of an `--offscreen` run,
/// with the atoms selected. Edits are not recorded for undo.
pub struct Headless {
    pub scene: Scene,
    /// The selected spheres of the scene.
    pub selection: SphereSet,
    keep_symmetry: bool,
    status: String,
}

impl Headless {
    /// Takes `scene` with the atoms `--select` picks selected.
    pub fn new(scene: Scene, args: &Args) -> Self {
        let mut selection = SphereSet::new(scene.sphere_count());
        if let Some(label) = &args.select {
            selection.assign(|i| scene.sphere_label(i) == *label);
        }
        Self { scene, selection, keep_symmetry: args.keep_symmetry, status: String::new() }
    }
}

impl Editable for Headless {
    fn edited_scene(&self) -> &Scene {
        &self.scene
    }

    fn targets(&self) -> Vec<Target> {
        let scene = &self.scene;
        editor::targets(
            &scene.display,
            scene.structure.atoms.positions(),
            self.selection.iter(),
            scene.atom_count(),
        )
    }

    fn keep_symmetry(&self) -> bool {
        self.keep_symmetry
    }

    fn perform(&mut self, made: Made, reselect: Reselect) {
        let mut edit = match made {
            Ok(edit) => edit,
            Err(error) => {
                self.status = format!("Cannot edit: {error}");
                return;
            }
        };
        let mut structure = Structure::clone(&self.scene.structure);
        edit.apply(&mut structure);
        self.scene = self.scene.edited(structure, false);
        let wanted = reselect.atoms(self.scene.structure.atoms.sites());
        self.select_atoms(&wanted);
        self.status = edit.description();
    }

    fn select_atoms(&mut self, atoms: &[u32]) {
        let mut wanted = SphereSet::new(self.scene.atom_count());
        for &atom in atoms {
            wanted.insert(atom);
        }
        let display = &self.scene.display;
        self.selection = SphereSet::new(self.scene.sphere_count());
        self.selection
            .assign(|i| editor::sphere_atoms(display, i).iter().any(|&a| wanted.contains(a)));
    }

    fn status(&mut self) -> &mut String {
        &mut self.status
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use mergen3d_core::Site;

    use super::*;
    use crate::cli::{self, Command};

    fn args(words: &[&str]) -> Args {
        match cli::parse(words.iter().map(ToString::to_string)).unwrap() {
            Command::Run(args) => args,
            Command::Help => panic!("expected Run"),
        }
    }

    fn rutile() -> Structure {
        let ops = tables::operations_for_number(136).unwrap();
        let symmetry = DeclaredSymmetry { number: Some(136), ops, ..Default::default() };
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let sites = vec![
            Site::new("Ti1", Element::from_symbol("Ti").unwrap()).at(DVec3::ZERO),
            Site::new("O1", Element::O).at(DVec3::new(0.3053, 0.3053, 0.0)),
        ];
        Structure::from_asymmetric_unit("rutile", lattice, sites, symmetry, Default::default())
    }

    fn selected_atoms(edited: &Headless) -> Vec<u32> {
        let mut atoms: Vec<u32> = edited.targets().iter().map(|t| t.atom).collect();
        atoms.sort_unstable();
        atoms
    }

    #[test]
    fn the_command_line_makes_the_window_s_slab_without_a_window() {
        let mut args = args(&[
            "--slab",
            "110",
            "--layers",
            "4",
            "--fix-bottom",
            "2",
            "--supercell",
            "3x2x1",
            "--adsorb",
            "CO@top:3",
        ]);
        // A supercell is an edit of a structure read (or new), not the demo.
        args.open = Some(PathBuf::from("rutile.cif"));
        let mut edited = Headless::new(Scene::created(rutile()), &args);
        apply(&mut edited, &args);
        let structure = &edited.scene.structure;
        assert_eq!(structure.atoms.len(), 146);
        let fixed = (0..146).filter(|&i| build::fixed_axes(structure, i).contains(&true)).count();
        assert_eq!(fixed, 72);
        // The molecule put down is selected, as the window shows it.
        assert_eq!(selected_atoms(&edited), [144, 145]);
        assert_eq!(edited.status, "Adsorb CO on top Ti (1)");
    }

    #[test]
    fn each_edit_acts_on_the_atoms_the_last_one_left_selected() {
        let args = args(&[
            "--new",
            "crystal",
            "--add",
            "Ti@0,0,0",
            "--add",
            "O@0.5,0.5,0.5",
            "--element",
            "N",
            "--move",
            "0,0,1",
        ]);
        let mut edited = Headless::new(Scene::created(empty_structure(true)), &args);
        apply(&mut edited, &args);
        let atoms = &edited.scene.structure.atoms;
        assert_eq!(atoms.elements(), [Element::from_symbol("Ti").unwrap(), Element::N]);
        // --add selected the O, --element made it N, --move moved it alone.
        assert!(atoms.positions()[0].length() < 1e-9);
        let moved = atoms.positions()[1];
        assert!((moved - DVec3::new(2.5, 2.5, 3.5)).length() < 1e-9, "{moved}");
        assert_eq!(selected_atoms(&edited), [1]);
    }

    #[test]
    fn refused_edits_say_why_and_change_nothing() {
        let args = args(&["--new", "molecule", "--add", "O@0,0,0", "--reduce", "niggli"]);
        let mut edited = Headless::new(Scene::created(empty_structure(false)), &args);
        apply(&mut edited, &args);
        assert_eq!(edited.scene.structure.atoms.len(), 1);
        assert_eq!(edited.status, "A molecule has no cell");
        // Nothing is selected: deleting does nothing.
        edited.selection = SphereSet::new(edited.scene.sphere_count());
        delete_selected(&mut edited);
        assert_eq!(edited.scene.structure.atoms.len(), 1);
    }
}
