//! Editing the shown structure: edits the history can undo, previews of a
//! move or turn following the mouse, and showing the structure edits make.
//! Of several phases, edits change the first.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use glam::{DVec3, Vec3};
use mergen3d_core::build::{self, BuildError};
use mergen3d_core::cell::{self, CellChange};
use mergen3d_core::doping::Pick;
use mergen3d_core::edit::Edit;
use mergen3d_core::{
    Column, ColumnData, DeclaredSymmetry, Element, FoundBond, Lattice, LatticeParameters, Site,
    Structure,
};
use mergen3d_io::Format;
use mergen3d_render::Picked;
use mergen3d_symmetry::standard::StandardCell;
use mergen3d_symmetry::tables;

use super::Running;
use crate::cli::{Args, EditArg, ReduceArg};
use crate::editor::{self, Reselect, Target, Transform};
use crate::scene::{Scene, group_thousands};
use crate::selection::SphereSet;
use crate::ui::{
    DataRow, DopeTarget, Doping, EditKind, EditTool, NewStructure, Reduction, ViewClick,
};

/// Fixed atoms marked at most, in the order drawn.
const MAX_MARKS: usize = 5_000;

/// What the marks of fixed atoms were found for: the scene shown, the
/// structure edited and the spheres drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MarksFor {
    generation: u64,
    structure: usize,
    spheres: (usize, usize),
}

/// The drawn spheres of `first`'s atoms fixed along some axis, with the
/// axes.
fn fixed_marks(scene: &Scene, first: &Structure) -> Vec<(DVec3, [bool; 3])> {
    let Some(Column { data: ColumnData::Logical { width: 3, values: free }, .. }) =
        first.column(build::FREE_AXES)
    else {
        return Vec::new();
    };
    let n = first.atoms.len().min(free.len() / 3);
    scene
        .display
        .spheres
        .iter()
        .filter(|s| (s.atom as usize) < n)
        .filter_map(|s| {
            let i = 3 * s.atom as usize;
            let fixed = [!free[i], !free[i + 1], !free[i + 2]];
            fixed.contains(&true).then_some((s.position, fixed))
        })
        .take(MAX_MARKS)
        .collect()
}

/// The sum of the unit vectors from each bonded neighbour of `atom` to the
/// atom itself, neighbours across periodic boundaries included: where a
/// new bond points least into the others.
fn neighbour_directions(structure: &Structure, bonds: &[FoundBond], atom: u32) -> DVec3 {
    let positions = structure.atoms.positions();
    let at = positions[atom as usize];
    bonds
        .iter()
        .filter_map(|bond| {
            let far = if bond.a == atom {
                bond.far_end(structure)
            } else if bond.b == atom {
                // The bond's other end, seen from b: a shifted back.
                let reversed = FoundBond { a: bond.b, b: bond.a, image: bond.image.map(|v| -v) };
                reversed.far_end(structure)
            } else {
                return None;
            };
            Some((at - far).normalize_or_zero())
        })
        .sum()
}

/// An empty structure to start with: a 5 Å cube in P1, or a molecule.
pub(super) fn empty_structure(crystal: bool) -> Structure {
    if !crystal {
        return Structure::molecule("untitled");
    }
    let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.0)).expect("a cube");
    let mut structure = Structure::crystal("untitled", lattice);
    structure.symmetry = Some(build::p1_symmetry());
    structure
}

/// Structures up to this many atoms are rebuilt whole while a preview
/// follows the mouse, so bonds and equivalent atoms follow too. Larger ones
/// only move the selected spheres on the GPU until the edit is made.
const QUICK_REBUILD_LIMIT: usize = 5_000;

/// A move or turn of the selected atoms shown before it is made.
pub(super) struct Preview {
    targets: Vec<Target>,
    /// Keep the space group (as the edit will).
    keep: bool,
    /// The transform shown, if any yet.
    transform: Option<Transform>,
    shown: Shown,
}

/// How a preview is drawn.
enum Shown {
    /// The scene is rebuilt for each change: the scene before the first,
    /// with its selection and hidden spheres, to put back.
    Rebuilt { before: Option<Box<(Scene, SphereSet, SphereSet)>> },
    /// The targets' spheres move on the GPU: each sphere, the target it
    /// follows and where it was.
    Spheres(Vec<(u32, u32, [f32; 3])>),
}

/// Drawn spheres by atom and periodic image, to find them again after the
/// scene is rebuilt.
type SphereKeys = HashSet<(u32, [i16; 3])>;

impl Running {
    /// Applies an edit made by the builder to the first phase's structure,
    /// records it and shows the result with `reselect`'s atoms selected.
    pub(super) fn perform_edit(
        &mut self,
        made: Result<Box<dyn Edit>, BuildError>,
        reselect: Reselect,
    ) {
        let edit = match made {
            Ok(edit) => edit,
            Err(error) => {
                self.ui.status.message = format!("Cannot edit: {error}");
                return;
            }
        };
        let description = edit.description();
        let mut structure = Structure::clone(&self.first_scene().structure);
        self.history.perform(edit, &mut structure);
        self.show_edited(structure, &reselect);
        self.ui.status.message = description;
    }

    /// Undoes the last edit; the same atoms stay selected if their numbers
    /// did not change.
    pub(super) fn undo(&mut self) {
        self.cancel_preview();
        let mut structure = Structure::clone(&self.first_scene().structure);
        let Some(description) = self.history.undo(&mut structure) else { return };
        let reselect = self.reselect_same(&structure);
        self.show_edited(structure, &reselect);
        self.ui.status.message = format!("Undid {description}");
    }

    /// Does the last undone edit again.
    pub(super) fn redo(&mut self) {
        self.cancel_preview();
        let mut structure = Structure::clone(&self.first_scene().structure);
        let Some(description) = self.history.redo(&mut structure) else { return };
        let reselect = self.reselect_same(&structure);
        self.show_edited(structure, &reselect);
        self.ui.status.message = format!("Redid {description}");
    }

    /// The selected atoms of the first phase, to select again after an
    /// edit that leaves them numbered as before (as many atoms as before).
    pub(super) fn reselect_same(&self, edited: &Structure) -> Reselect {
        if edited.atoms.len() != self.first_scene().atom_count() {
            return Reselect::Nothing;
        }
        let mut atoms: Vec<u32> = self.edit_targets().iter().map(|t| t.atom).collect();
        atoms.sort_unstable();
        Reselect::Same(atoms)
    }

    /// The selected atoms of the first phase, each once, where drawn.
    pub(super) fn edit_targets(&self) -> Vec<Target> {
        let first = self.first_scene();
        editor::targets(
            &self.scene.display,
            first.structure.atoms.positions(),
            self.selection.iter(),
            first.atom_count(),
        )
    }

    /// Tells the UI which atoms edits would act on, unless a preview has
    /// moved them.
    pub(super) fn refresh_edit_targets(&mut self) {
        if self.preview.is_some() {
            return;
        }
        let targets = self.edit_targets();
        let structure = &self.first_scene().structure;
        let lattice = structure.lattice.map(|l| l.vectors());
        let mut fixed_counts = [0; 3];
        if structure.column(build::FREE_AXES).is_some() {
            for target in &targets {
                let fixed = build::fixed_axes(structure, target.atom as usize);
                for (count, fixed) in fixed_counts.iter_mut().zip(fixed) {
                    *count += usize::from(fixed);
                }
            }
        }
        let n = targets.len();
        let edit = &mut self.ui.edit;
        edit.count = n;
        edit.center = editor::center(&targets);
        edit.lattice = lattice;
        edit.fixed = fixed_counts.map(|count| match count {
            0 => Some(false),
            count if count == n => Some(true),
            _ => None,
        });
    }

    /// The spheres of the shown scene with these keys.
    fn spheres_with_keys(&self, keys: &SphereKeys) -> SphereSet {
        let drawn = &self.scene.display.spheres;
        let mut set = SphereSet::new(drawn.len());
        if !keys.is_empty() {
            for (i, s) in drawn.iter().enumerate() {
                if keys.contains(&(s.atom, s.image)) {
                    set.insert(i as u32);
                }
            }
        }
        set
    }

    /// Shows the first phase's structure after an edit: its symmetry found
    /// and bonds built again, the view kept. Hidden atoms and measurements
    /// stay if the atoms kept their numbers; `reselect` says which atoms
    /// are selected.
    pub(super) fn show_edited(&mut self, structure: Structure, reselect: &Reselect) {
        let started = Instant::now();
        let before = self.first_scene().atom_count();
        let edited = self.first_scene().edited(structure, false);
        let after = edited.atom_count();
        // Appended atoms leave the others' numbers, unless phases drawn
        // over the first are numbered after it.
        let appended = matches!(reselect, Reselect::AtomsFrom(n) if *n as usize == before);
        let kept = after == before || (self.overlay.is_none() && appended);
        let wanted = reselect.atoms(edited.structure.atoms.sites());
        let hidden = if kept { sphere_keys(&self.scene, &self.hidden) } else { SphereKeys::new() };
        match &mut self.overlay {
            Some(overlay) => {
                overlay.first = edited;
                self.scene = overlay.merged(self.ui.style);
                self.merged_style = self.ui.style;
                self.ui.phases = overlay.rows();
            }
            None => self.scene = edited,
        }
        // A rebuild started before the edit no longer applies.
        self.generation += 1;
        if !kept {
            self.ui.measurements.clear();
        }
        self.measure_again();
        self.ui.scene_rebuilt(&self.scene);
        self.ui
            .atoms
            .set_structure(self.scene.structure.clone(), self.scene.wyckoff_letters().to_vec());
        self.ui.status.atoms = self.scene.atom_count();
        self.update_title();
        self.selection = SphereSet::new(self.scene.sphere_count());
        self.hidden = self.spheres_with_keys(&hidden);
        self.ui.status.hidden = self.hidden.count();
        self.ui.picks.clear();
        self.hovered = Picked::Nothing;
        self.picks.clear();
        self.upload_scene();
        self.upload_lines();
        self.upload_isosurfaces();
        self.upload_slices();
        self.upload_volume_render();
        self.select_atoms(&wanted, false);
        // A structure started empty is framed once it has atoms.
        if before == 0 {
            self.ui.fit();
        }
        tracing::info!(
            "showed the edited structure ({} atoms) in {:.0} ms",
            group_thousands(after),
            started.elapsed().as_secs_f64() * 1e3
        );
    }

    /// Hands the UI what it shows about editing each frame: what can be
    /// undone and redone, and whether there is a space group to keep.
    pub(super) fn sync_edit_ui(&mut self) {
        let edit = &mut self.ui.edit;
        edit.undo = self.history.undo_description();
        edit.redo = self.history.redo_description();
        let structure = &self.overlay.as_ref().map_or(&self.scene, |o| &o.first).structure;
        edit.space_group = build::has_space_group(structure);
        self.ui.data.set_structure(structure);
        self.ui.transform.set_structure(structure);
        if self.ui.transform.wants_films() {
            let films = self
                .documents
                .iter()
                .enumerate()
                .filter_map(|(i, document)| {
                    // The tab shown is `None` here: it is the substrate.
                    let d = document.as_ref()?;
                    let film = &d.overlay.as_ref().map_or(&d.scene, |o| &o.first).structure;
                    let name =
                        self.ui.documents.get(i).map_or_else(String::new, |t| t.name.clone());
                    film.lattice.is_some().then(|| (i, name, film.clone()))
                })
                .collect();
            self.ui.transform.interface.set_films(films);
        }
        let structure = &structure.clone();
        self.sync_adsorb_ui(structure);
        // Edit mode marks fixed atoms; found again when the drawing changes.
        let wanted = self.ui.edit.active.then_some(MarksFor {
            generation: self.generation,
            structure: Arc::as_ptr(structure) as usize,
            spheres: (
                self.scene.display.spheres.as_ptr() as usize,
                self.scene.display.spheres.len(),
            ),
        });
        if wanted != self.marks_for {
            self.ui.edit.marks = match &wanted {
                Some(_) => fixed_marks(&self.scene, structure),
                None => Vec::new(),
            };
            self.marks_for = wanted;
        }
    }

    /// Fixes or frees the selected atoms along some axes.
    pub(super) fn set_fixed(&mut self, fixed: [Option<bool>; 3]) {
        self.cancel_preview();
        let mut atoms: Vec<u32> = self.edit_targets().iter().map(|t| t.atom).collect();
        if atoms.is_empty() {
            return;
        }
        atoms.sort_unstable();
        let made = build::set_fixed(&self.first_scene().structure, &atoms, fixed);
        self.perform_edit(made, Reselect::Same(atoms));
    }

    /// The edit that moves `targets` by `transform`, and which atoms to
    /// select after it.
    fn move_edit(
        structure: &Structure,
        targets: &[Target],
        transform: &Transform,
        keep: bool,
    ) -> (Result<Box<dyn Edit>, BuildError>, Reselect) {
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

    /// Moves or turns the selected atoms at once (typed in the panel).
    pub(super) fn transform_selection(&mut self, transform: Transform) {
        self.cancel_preview();
        let targets = self.edit_targets();
        if targets.is_empty() {
            self.ui.status.message = "Select atoms to move first".into();
            return;
        }
        let keep = self.ui.edit.keep_symmetry;
        let structure = self.first_scene().structure.clone();
        let (made, reselect) = Self::move_edit(&structure, &targets, &transform, keep);
        self.perform_edit(made, reselect);
    }

    /// Shows the selected atoms moved or turned by `transform`, starting a
    /// preview if none is under way.
    pub(super) fn preview_edit(&mut self, transform: Transform) {
        if self.preview.is_none() && !self.start_preview() {
            return;
        }
        let Some(mut preview) = self.preview.take() else { return };
        preview.transform = Some(transform);
        match &mut preview.shown {
            Shown::Rebuilt { before } => {
                // The scene the edit starts from: the one shown before the
                // first change.
                let base = match before {
                    Some(before) => &before.0,
                    None => &self.scene,
                };
                let (made, reselect) =
                    Self::move_edit(&base.structure, &preview.targets, &transform, preview.keep);
                let Ok(mut edit) = made else {
                    self.preview = Some(preview);
                    return;
                };
                let mut structure = Structure::clone(&base.structure);
                edit.apply(&mut structure);
                let scene = base.edited(structure, true);
                let kept = scene.atom_count() == base.atom_count();
                let wanted = reselect.atoms(scene.structure.atoms.sites());
                let hidden = match before {
                    _ if !kept => SphereKeys::new(),
                    Some(before) => sphere_keys(&before.0, &before.2),
                    None => sphere_keys(&self.scene, &self.hidden),
                };
                let shown = std::mem::replace(&mut self.scene, scene);
                if before.is_none() {
                    let selection = std::mem::take(&mut self.selection);
                    let hidden_before = std::mem::take(&mut self.hidden);
                    *before = Some(Box::new((shown, selection, hidden_before)));
                }
                self.preview = Some(preview);
                self.selection = SphereSet::new(self.scene.sphere_count());
                self.hidden = self.spheres_with_keys(&hidden);
                self.hovered = Picked::Nothing;
                self.picks.clear();
                self.measure_again();
                self.upload_scene();
                self.select_atoms(&wanted, false);
            }
            Shown::Spheres(spheres) => {
                let deltas: Vec<Vec3> = editor::moved(&preview.targets, &transform)
                    .iter()
                    .zip(&preview.targets)
                    .map(|(&(_, to), t)| (to - t.stored).as_vec3())
                    .collect();
                for &(sphere, target, from) in spheres.iter() {
                    let position = Vec3::from(from) + deltas[target as usize];
                    self.gpu.spheres[sphere as usize].position = position.into();
                }
                let changed: Vec<u32> = spheres.iter().map(|s| s.0).collect();
                self.preview = Some(preview);
                self.write_spheres(&changed);
            }
        }
        self.window.request_redraw();
    }

    /// Starts a preview of the selected atoms; false if none is selected.
    fn start_preview(&mut self) -> bool {
        let targets = self.edit_targets();
        if targets.is_empty() {
            return false;
        }
        let count = self.first_scene().atom_count();
        let shown = if self.overlay.is_none() && count <= QUICK_REBUILD_LIMIT {
            Shown::Rebuilt { before: None }
        } else {
            let mut target_of = vec![u32::MAX; count];
            for (k, t) in targets.iter().enumerate() {
                target_of[t.atom as usize] = k as u32;
            }
            let spheres = self
                .scene
                .display
                .spheres
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let target = *target_of.get(s.atom as usize)?;
                    (target != u32::MAX).then(|| (i as u32, target, self.gpu.spheres[i].position))
                })
                .collect();
            Shown::Spheres(spheres)
        };
        let keep = self.ui.edit.keep_symmetry;
        self.preview = Some(Preview { targets, keep, transform: None, shown });
        true
    }

    /// Puts back what a preview changed: the scene shown before it, or the
    /// spheres where they were.
    pub(super) fn cancel_preview(&mut self) {
        // A drag under way in the UI ends with it.
        self.ui.edit.drag = None;
        let Some(preview) = self.preview.take() else { return };
        match preview.shown {
            Shown::Rebuilt { before: Some(before) } => {
                let (scene, selection, hidden) = *before;
                self.scene = scene;
                self.selection = selection;
                self.hidden = hidden;
                self.ui.status.hidden = self.hidden.count();
                self.hovered = Picked::Nothing;
                self.picks.clear();
                self.measure_again();
                self.upload_scene();
            }
            Shown::Rebuilt { before: None } => {}
            Shown::Spheres(spheres) => {
                for &(sphere, _, from) in &spheres {
                    self.gpu.spheres[sphere as usize].position = from;
                }
                let changed: Vec<u32> = spheres.iter().map(|s| s.0).collect();
                self.write_spheres(&changed);
            }
        }
        self.selection_changed();
    }

    /// Makes the edit a preview showed: the structure is changed from where
    /// it was before the preview.
    pub(super) fn commit_preview(&mut self) {
        let Some(preview) = self.preview.as_ref() else { return };
        let Some(transform) = preview.transform.filter(|t| !t.is_identity()) else {
            self.cancel_preview();
            return;
        };
        let Some(preview) = self.preview.take() else { return };
        match preview.shown {
            Shown::Rebuilt { before: Some(before) } => {
                let (scene, selection, hidden) = *before;
                self.scene = scene;
                self.selection = selection;
                self.hidden = hidden;
            }
            Shown::Rebuilt { before: None } => {}
            Shown::Spheres(spheres) => {
                for &(sphere, _, from) in &spheres {
                    self.gpu.spheres[sphere as usize].position = from;
                }
            }
        }
        let structure = self.first_scene().structure.clone();
        let (made, reselect) =
            Self::move_edit(&structure, &preview.targets, &transform, preview.keep);
        self.perform_edit(made, reselect);
    }

    /// Deletes the selected atoms (keeping the space group, their sites
    /// with all equivalent atoms).
    pub(super) fn delete_selected(&mut self) {
        self.cancel_preview();
        let atoms: Vec<u32> = self.edit_targets().iter().map(|t| t.atom).collect();
        if atoms.is_empty() {
            return;
        }
        let keep = self.ui.edit.keep_symmetry;
        let made = build::delete_atoms(&self.first_scene().structure, &atoms, keep);
        self.perform_edit(made, Reselect::Nothing);
    }

    /// Copies the selected atoms where they are drawn, selects the copies
    /// and starts moving them.
    pub(super) fn duplicate_selected(&mut self) {
        self.cancel_preview();
        let targets = self.edit_targets();
        if targets.is_empty() {
            return;
        }
        let structure = self.first_scene().structure.clone();
        let elements = structure.atoms.elements();
        let copies: Vec<(Element, DVec3)> =
            targets.iter().map(|t| (elements[t.atom as usize], t.drawn)).collect();
        let count = structure.atoms.len() as u32;
        let made = build::add_atoms(&structure, &copies, self.ui.edit.keep_symmetry);
        let made_ok = made.is_ok();
        self.perform_edit(made, Reselect::AtomsFrom(count));
        if made_ok {
            self.ui.status.message = format!("Duplicated {}: move the copies", targets.len());
            self.ui.edit.pending = Some(EditKind::Move);
        }
    }

    /// Makes the selected atoms `element` (keeping the space group, their
    /// whole sites).
    pub(super) fn set_selected_element(&mut self, element: Element) {
        self.cancel_preview();
        let atoms: Vec<u32> = self.edit_targets().iter().map(|t| t.atom).collect();
        if atoms.is_empty() {
            return;
        }
        let keep = self.ui.edit.keep_symmetry;
        let made = build::set_element(&self.first_scene().structure, &atoms, element, keep);
        self.perform_edit(made, Reselect::Same(atoms));
    }

    /// Adds an atom of `element` at `at` (Å); keeping the space group, a
    /// new site with its equivalent atoms. The new atoms are selected.
    pub(super) fn add_atom(&mut self, element: Element, at: DVec3) {
        self.cancel_preview();
        let structure = self.first_scene().structure.clone();
        let count = structure.atoms.len() as u32;
        let made = build::add_atoms(&structure, &[(element, at)], self.ui.edit.keep_symmetry);
        self.perform_edit(made, Reselect::AtomsFrom(count));
    }

    /// The Add tool's click: on an atom of the edited phase, a new atom
    /// bonded to it, pointing away from its neighbors (drawn or not:
    /// across the boundary too); elsewhere, one where the click meets the
    /// plane through the selection.
    pub(super) fn add_at_click(&mut self, click: &ViewClick, picked: Picked) {
        let element = self.ui.edit.element;
        let first = self.first_scene();
        let count = first.atom_count() as u32;
        let display = &self.scene.display;
        if let Picked::Sphere(sphere) = picked
            && let Some(anchor) = display.spheres.get(sphere as usize).filter(|s| s.atom < count)
        {
            let structure = &first.structure;
            let bonded = structure.atoms.elements()[anchor.atom as usize];
            let radius = |e: Element| f64::from(e.covalent_radius().unwrap_or(0.75));
            let length = radius(bonded) + radius(element);
            let away = neighbour_directions(structure, &first.bonds, anchor.atom);
            // Alone, or with neighbors all around: up the screen.
            let direction = if away.length() > 0.3 {
                away.normalize()
            } else {
                self.ui.camera.basis().1.as_dvec3()
            };
            let at = anchor.position + direction * length;
            self.add_atom(element, at);
        } else if let Some(point) = click.point {
            self.add_atom(element, point);
        }
    }

    /// Gives the structure another cell (Structure Data).
    pub(super) fn set_cell(&mut self, parameters: LatticeParameters, keep_fractional: bool) {
        self.cancel_preview();
        let lattice = match Lattice::from_parameters(parameters) {
            Ok(lattice) => lattice,
            Err(error) => {
                self.ui.status.message = format!("Cannot edit: {error}");
                return;
            }
        };
        let structure = self.first_scene().structure.clone();
        let made = build::set_lattice(&structure, lattice, keep_fractional);
        let reselect = if keep_fractional || !build::has_space_group(&structure) {
            self.reselect_same(&structure)
        } else {
            Reselect::Nothing
        };
        self.perform_edit(made, reselect);
    }

    /// Gives the structure another space group (Structure Data).
    pub(super) fn set_space_group(&mut self, symmetry: DeclaredSymmetry) {
        self.cancel_preview();
        let made = build::set_space_group(&self.first_scene().structure, symmetry);
        self.perform_edit(made, Reselect::Nothing);
    }

    /// Reduces the structure to P1, every atom kept and free.
    pub(super) fn reduce_to_p1(&mut self) {
        self.cancel_preview();
        let structure = self.first_scene().structure.clone();
        let Some(edit) = build::reduce_to_p1(&structure) else {
            self.ui.status.message = "The structure has no space group to reduce".into();
            return;
        };
        let reselect = self.reselect_same(&structure);
        self.perform_edit(Ok(edit), reselect);
    }

    /// Sets or adds a row of the Structure Data table: a site of a
    /// structure listing sites, else an atom.
    pub(super) fn set_data_row(&mut self, index: Option<usize>, row: DataRow) {
        self.cancel_preview();
        let structure = self.first_scene().structure.clone();
        if !build::lists_sites(&structure) {
            let at = structure.lattice.map_or(row.position, |l| l.to_cartesian(row.position));
            match index {
                Some(i) => {
                    let made = build::set_atom(
                        &structure,
                        i as u32,
                        row.element,
                        row.occupancy as f32,
                        at,
                    );
                    self.perform_edit(made, Reselect::Same(vec![i as u32]));
                }
                None => self.add_atom(row.element, at),
            }
            return;
        }
        let label = if row.label.is_empty() {
            build::next_label(&structure.sites, row.element)
        } else {
            row.label
        };
        let old = index.and_then(|i| structure.sites.get(i));
        let mut site = old.cloned().unwrap_or_else(|| Site::new(label.clone(), row.element));
        if site.element != row.element {
            site.oxidation = None;
        }
        if site.u_iso != row.u_iso {
            site.u_aniso = None;
        }
        site.label = label;
        site.element = row.element;
        site.fract = Some(row.position);
        site.occupancy = row.occupancy;
        site.u_iso = row.u_iso;
        let (made, changed) = match index {
            Some(i) => (build::set_site(&structure, i, site), i),
            None => (build::append_site(&structure, site), structure.sites.len()),
        };
        self.perform_edit(made, Reselect::Sites(vec![changed as u32]));
    }

    /// Deletes a row of the Structure Data table: a site and its atoms, or
    /// an atom.
    pub(super) fn delete_data_row(&mut self, index: usize) {
        self.cancel_preview();
        let structure = self.first_scene().structure.clone();
        let made = if build::lists_sites(&structure) {
            build::remove_site(&structure, index)
        } else {
            build::delete_atoms(&structure, &[index as u32], false)
        };
        self.perform_edit(made, Reselect::Nothing);
    }

    /// Opens an empty molecule or crystal in a new tab, in edit mode: a
    /// crystal with Structure Data open to add sites, a molecule with the
    /// Add tool.
    pub(super) fn new_structure(&mut self, new: NewStructure) {
        if let Some(why) = self.documents_locked() {
            self.ui.status.message = why;
            return;
        }
        let crystal = new.crystal.is_some();
        let structure = match new.crystal {
            None => Structure::molecule(new.name),
            Some((parameters, symmetry)) => match Lattice::from_parameters(parameters) {
                Ok(lattice) => {
                    let mut structure = Structure::crystal(new.name, lattice);
                    structure.symmetry = Some(symmetry);
                    structure
                }
                Err(error) => {
                    self.ui.status.message = format!("Cannot make the crystal: {error}");
                    return;
                }
            },
        };
        self.open_document(Scene::created(structure));
        self.ui.edit.active = true;
        if crystal {
            self.ui.data.open = true;
            self.ui.status.message = "New crystal: add its sites in Structure Data".into();
        } else {
            self.ui.edit.tool = EditTool::Add;
            self.ui.status.message = "New molecule: click in the 3D view to add atoms".into();
        }
    }

    /// Enters edit mode, makes the moves and turns and saves the structure
    /// the command line asks for.
    pub(super) fn apply_edit_args(&mut self, args: &Args) {
        self.ui.edit.keep_symmetry = args.keep_symmetry;
        self.ui.edit.active = args.edit || args.new.is_some();
        for edit in &args.edits {
            match *edit {
                EditArg::Move(shift) => {
                    self.transform_selection(Transform::Move(DVec3::from(shift)));
                }
                EditArg::Turn { degrees, axis, lattice } => {
                    let Some(center) = self.ui.edit.center else {
                        tracing::error!("--turn: no atoms are selected (use --select)");
                        continue;
                    };
                    let axis = if lattice {
                        match self.first_scene().structure.lattice {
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
                    self.transform_selection(Transform::Turn { center, axis, angle });
                }
                EditArg::Element(element) => self.set_selected_element(element),
                EditArg::Delete => self.delete_selected(),
                EditArg::Add(element, at) => {
                    let at = DVec3::from(at);
                    let at = match self.first_scene().structure.lattice {
                        Some(lattice) => lattice.to_cartesian(at),
                        None => at,
                    };
                    self.add_atom(element, at);
                }
                EditArg::Fix(axes) => self.set_fixed(axes.map(Some)),
                EditArg::Cell([a, b, c, alpha, beta, gamma]) => {
                    let parameters = LatticeParameters { a, b, c, alpha, beta, gamma };
                    self.set_cell(parameters, true);
                }
                EditArg::Supercell(counts) => {
                    // Without a file the demo is built at this size.
                    if args.open.is_none() && args.new.is_none() {
                        continue;
                    }
                    let description = cell::supercell_description(counts);
                    self.change_cell(CellChange::supercell(counts), description, false);
                }
                EditArg::Transform { matrix, origin } => {
                    let change = CellChange { matrix, origin: DVec3::from(origin) };
                    if change.determinant() <= 0.0 {
                        tracing::error!("--transform: the determinant must be positive");
                        continue;
                    }
                    self.change_cell(change, "Transform cell".into(), false);
                }
                EditArg::Reduce(cell) => {
                    let reduction = match cell {
                        ReduceArg::Niggli => Reduction::Niggli,
                        ReduceArg::Primitive => Reduction::Standard(StandardCell::Primitive),
                        ReduceArg::Conventional => Reduction::Standard(StandardCell::Conventional),
                    };
                    self.reduce_cell(reduction, false);
                }
                EditArg::Strain(percent) => {
                    let Some(lattice) = self.first_scene().structure.lattice else {
                        tracing::error!("--strain: a molecule has no cell");
                        continue;
                    };
                    match cell::strained_axes(&lattice, percent) {
                        Ok(new) => self.strain_cell(new, cell::strain_description(percent), false),
                        Err(error) => {
                            tracing::error!("--strain: {error}");
                            continue;
                        }
                    }
                }
                EditArg::StrainTensor(voigt) => {
                    let Some(lattice) = self.first_scene().structure.lattice else {
                        tracing::error!("--strain-tensor: a molecule has no cell");
                        continue;
                    };
                    match cell::strained_tensor(&lattice, voigt) {
                        Ok(new) => self.strain_cell(new, "Strain cell (tensor)".into(), false),
                        Err(error) => {
                            tracing::error!("--strain-tensor: {error}");
                            continue;
                        }
                    }
                }
                EditArg::Dope { ref from, to, amount } => {
                    let structure = &self.first_scene().structure;
                    let target = if from.eq_ignore_ascii_case("selection") {
                        DopeTarget::Selection
                    } else if let Some(element) = Element::from_symbol(from).filter(|e| {
                        e.symbol() == from.as_str() && structure.atoms.elements().contains(e)
                    }) {
                        DopeTarget::Element(element)
                    } else if let Some(site) = structure.sites.iter().position(|s| s.label == *from)
                    {
                        DopeTarget::Site(site as u32)
                    } else {
                        tracing::error!("doping: the structure has no element or site `{from}`");
                        continue;
                    };
                    let pick = if args.spread { Pick::Spread } else { Pick::Random };
                    let doping = Doping { target, amount, replace: to, pick, seed: args.seed };
                    self.apply_doping(doping, false);
                }
                EditArg::SortAtoms => self.sort_atoms(),
                EditArg::Slab { hkl, spec, termination } => {
                    if !self.cli_slab(hkl, spec, termination) {
                        continue;
                    }
                }
                EditArg::Interface { ref film, choice, options, spec } => {
                    if !self.cli_interface(film, choice, &options, spec) {
                        continue;
                    }
                }
                EditArg::Adsorb { ref molecule, ref site, number, height, turn } => {
                    if !self.cli_adsorb(molecule, site.as_deref(), number, height, turn) {
                        continue;
                    }
                }
                EditArg::SelectBelow(height) => self.select_below(height),
                EditArg::SpaceGroup(ref text) => {
                    let parameters = self.first_scene().structure.lattice.map(|l| l.parameters());
                    match tables::declared_symmetry(text, parameters.as_ref()) {
                        Some(symmetry) => self.set_space_group(symmetry),
                        None => {
                            tracing::error!("--space-group: no space group is called `{text}`");
                            continue;
                        }
                    }
                }
            }
            println!("  edit: {}", self.ui.status.message);
        }
        // The window opens on the edited structure: a slab or supercell is
        // framed whole, and --zoom applies to that.
        if !args.edits.is_empty() {
            self.ui.frame_scene();
        }
        if let Some(path) = &args.save_structure {
            let structure = &self.first_scene().structure;
            let format = Format::from_path(path);
            match mergen3d_io::write_file(path, std::slice::from_ref(structure), format) {
                Ok(()) => println!("  structure: {}", path.display()),
                Err(error) => tracing::error!("could not write {}: {error:#}", path.display()),
            }
        }
    }

    /// Writes spheres whose instances changed to the GPU, in runs of
    /// neighbors; `changed` ascends.
    fn write_spheres(&mut self, changed: &[u32]) {
        let mut start = 0;
        while start < changed.len() {
            let mut end = start + 1;
            while end < changed.len() && changed[end] == changed[end - 1] + 1 {
                end += 1;
            }
            let (first, last) = (changed[start] as usize, changed[end - 1] as usize);
            self.renderer.update_spheres(
                &self.queue,
                first as u32,
                &self.gpu.spheres[first..=last],
            );
            start = end;
        }
    }
}

/// The spheres of `scene` among `spheres` by atom and image.
fn sphere_keys(scene: &Scene, spheres: &SphereSet) -> SphereKeys {
    let drawn = &scene.display.spheres;
    spheres.iter().filter_map(|i| drawn.get(i as usize)).map(|s| (s.atom, s.image)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::{BondRules, LatticeParameters, find_bonds};

    #[test]
    fn new_atoms_point_away_from_neighbours_across_the_boundary() {
        // An O–H pair bonded across the a face: H sits 1 Å below O in x.
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(10.0)).unwrap();
        let mut s = Structure::crystal("pair", lattice);
        for (element, x) in [(Element::O, 0.05), (Element::H, 0.95)] {
            let site = s.element_site(element);
            s.push_atom(lattice.to_cartesian(DVec3::new(x, 0.5, 0.5)), site);
        }
        let bonds = find_bonds(&s, &BondRules::default());
        assert_eq!(bonds.len(), 1, "one bond, through the boundary");
        let away = neighbour_directions(&s, &bonds, 0);
        assert!((away - DVec3::X).length() < 1e-9, "O: {away}");
        let away = neighbour_directions(&s, &bonds, 1);
        assert!((away + DVec3::X).length() < 1e-9, "H: {away}");
    }
}
