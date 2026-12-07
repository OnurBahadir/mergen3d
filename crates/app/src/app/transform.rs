//! The Transform window's operations on the first phase's structure:
//! changing, reducing and straining its cell, doping it, cutting it into a
//! slab and stacking a film on it. Each is an edit of the history, or opens
//! its result in a new tab.

use std::sync::Arc;

use mergen3d_core::build::BuildError;
use mergen3d_core::cell::{self, CellChange};
use mergen3d_core::doping;
use mergen3d_core::edit::{Edit, ReplaceContents};
use mergen3d_core::interface::{self, InterfaceSpec, Match};
use mergen3d_core::surface::{self, SlabSpec, SurfaceError};
use mergen3d_core::{Lattice, Structure};
use mergen3d_symmetry::DEFAULT_SYMPREC;
use mergen3d_symmetry::standard;

use super::Running;
use crate::editor::Reselect;
use crate::scene::{Scene, group_thousands};
use crate::ui::{DopeTarget, Doping, Reduction};

/// The atoms a doping preview chose, and among which, so that Apply
/// changes the same atoms and a new preview chooses among the same ones
/// although the selection now shows the choice.
#[derive(Debug)]
pub(super) struct DopingPreview {
    /// The structure previewed (its address).
    structure: usize,
    doping: Doping,
    pool: Vec<u32>,
    chosen: Vec<u32>,
}

/// The address of a structure, to tell whether it is still the one shown.
fn address(structure: &Arc<Structure>) -> usize {
    Arc::as_ptr(structure) as usize
}

impl Running {
    /// Changes the cell by a matrix (a supercell among them).
    pub(super) fn change_cell(&mut self, change: CellChange, description: String, new_tab: bool) {
        let made = cell::change_cell(&self.first_scene().structure, &change, description);
        self.finish_transform(made, Reselect::Nothing, new_tab);
    }

    /// Niggli-reduces the cell or makes a standard cell.
    pub(super) fn reduce_cell(&mut self, reduction: Reduction, new_tab: bool) {
        let structure = self.first_scene().structure.clone();
        let made = match reduction {
            Reduction::Niggli => {
                let Some(lattice) = structure.lattice else {
                    self.ui.status.message = "A molecule has no cell".into();
                    return;
                };
                match standard::niggli_change(&lattice) {
                    Ok(change) if change.is_identity() => {
                        self.ui.status.message = "The cell is Niggli-reduced already".into();
                        return;
                    }
                    Ok(change) => cell::change_cell(&structure, &change, "Niggli-reduce cell"),
                    Err(error) => {
                        self.ui.status.message = format!("Cannot reduce the cell: {error}");
                        return;
                    }
                }
            }
            Reduction::Standard(kind) => {
                match standard::standardized(&structure, DEFAULT_SYMPREC, kind) {
                    Ok(standard) => {
                        let description = format!("Make the {} cell", kind.name());
                        Ok(Box::new(ReplaceContents::new(description, standard)) as Box<dyn Edit>)
                    }
                    Err(error) => {
                        self.ui.status.message = format!("Cannot standardize: {error}");
                        return;
                    }
                }
            }
        };
        self.finish_transform(made, Reselect::Nothing, new_tab);
    }

    /// Strains the cell to `lattice`; atoms keep their numbers.
    pub(super) fn strain_cell(&mut self, lattice: Lattice, description: String, new_tab: bool) {
        let structure = self.first_scene().structure.clone();
        let reselect = self.reselect_same(&structure);
        let made = cell::strain(&structure, lattice, description);
        self.finish_transform(made, reselect, new_tab);
    }

    /// Selects the atoms `doping` would change.
    pub(super) fn preview_doping(&mut self, doping: Doping) {
        self.cancel_preview();
        match self.choose_dopants(&doping) {
            Ok((pool, chosen)) => {
                self.select_atoms(&chosen, false);
                self.ui.status.message = format!(
                    "{} of {} atoms would change",
                    group_thousands(chosen.len()),
                    group_thousands(pool.len())
                );
                let structure = address(&self.first_scene().structure);
                self.doping_preview = Some(DopingPreview { structure, doping, pool, chosen });
            }
            Err(error) => self.ui.status.message = format!("Cannot dope: {error}"),
        }
    }

    /// Substitutes or removes the atoms `doping` chooses: those of its
    /// preview if it was the last one.
    pub(super) fn apply_doping(&mut self, doping: Doping, new_tab: bool) {
        let structure = self.first_scene().structure.clone();
        let previewed = self
            .doping_preview
            .as_ref()
            .filter(|p| p.structure == address(&structure) && p.doping == doping)
            .map(|p| p.chosen.clone());
        let chosen = match previewed {
            Some(chosen) => Ok(chosen),
            None => self.choose_dopants(&doping).map(|(_, chosen)| chosen),
        };
        let made = chosen.and_then(|chosen| match doping.replace {
            Some(element) => doping::substitute(&structure, &chosen, element)
                .map(|e| (e, Reselect::Same(chosen))),
            None => doping::vacancies(&structure, &chosen).map(|e| (e, Reselect::Nothing)),
        });
        match made {
            Ok((edit, reselect)) => self.finish_transform(Ok(edit), reselect, new_tab),
            Err(error) => self.finish_transform(Err(error), Reselect::Nothing, new_tab),
        }
    }

    /// Puts the atoms in one group per element.
    pub(super) fn sort_atoms(&mut self) {
        match doping::sort_by_element(&self.first_scene().structure) {
            Some(edit) => self.finish_transform(Ok(edit), Reselect::Nothing, false),
            None => self.ui.status.message = "The atoms are grouped by element already".into(),
        }
    }

    /// The atoms a doping chooses among, and those it chooses.
    fn choose_dopants(&self, doping: &Doping) -> Result<(Vec<u32>, Vec<u32>), BuildError> {
        let structure = &self.first_scene().structure;
        let atoms = &structure.atoms;
        let all = 0..atoms.len() as u32;
        let pool: Vec<u32> = match doping.target {
            DopeTarget::Selection => {
                let mut selected: Vec<u32> = self.edit_targets().iter().map(|t| t.atom).collect();
                selected.sort_unstable();
                selected.dedup();
                // After a preview the selection shows its choice: choose
                // again among the atoms it chose from.
                match &self.doping_preview {
                    Some(p) if p.structure == address(structure) && p.chosen == selected => {
                        p.pool.clone()
                    }
                    _ => selected,
                }
            }
            DopeTarget::Element(element) => {
                all.filter(|&i| atoms.elements()[i as usize] == element).collect()
            }
            DopeTarget::Site(site) => all.filter(|&i| atoms.sites()[i as usize] == site).collect(),
        };
        let count = doping.amount.of(pool.len());
        let chosen = doping::choose(structure, &pool, count, doping.pick, doping.seed)?;
        Ok((pool, chosen))
    }

    /// Makes an edit of the Transform window: in place (undoable), or in a
    /// new tab named after it.
    /// Cuts the crystal into a slab along `hkl`.
    pub(super) fn make_slab(&mut self, hkl: [i32; 3], spec: SlabSpec, new_tab: bool) {
        let made = match surface::make_slab(&self.first_scene().structure, hkl, &spec) {
            Ok((edit, _)) => Ok(edit),
            Err(SurfaceError::Build(error)) => Err(error),
            Err(error) => {
                self.ui.status.message = format!("Cannot make the slab: {error}");
                return;
            }
        };
        self.finish_transform(made, Reselect::Nothing, new_tab);
        // The slab is turned and taller than the crystal was.
        if !new_tab {
            self.ui.fit();
        }
    }

    /// Stacks `film` on the crystal in the matched cells of `found`.
    pub(super) fn make_interface(
        &mut self,
        film: &Structure,
        found: &Match,
        spec: InterfaceSpec,
        new_tab: bool,
    ) {
        let substrate = self.first_scene().structure.clone();
        let made = interface::make_interface(&substrate, film, found, &spec).map(|(edit, _)| edit);
        self.finish_transform(made, Reselect::Nothing, new_tab);
        if !new_tab {
            self.ui.fit();
        }
    }

    pub(super) fn finish_transform(
        &mut self,
        made: Result<Box<dyn Edit>, BuildError>,
        reselect: Reselect,
        new_tab: bool,
    ) {
        self.cancel_preview();
        self.doping_preview = None;
        if !new_tab {
            self.perform_edit(made, reselect);
            return;
        }
        let mut edit = match made {
            Ok(edit) => edit,
            Err(error) => {
                self.ui.status.message = format!("Cannot edit: {error}");
                return;
            }
        };
        if let Some(why) = self.documents_locked() {
            self.ui.status.message = why;
            return;
        }
        let description = edit.description();
        let mut structure = Structure::clone(&self.first_scene().structure);
        edit.apply(&mut structure);
        structure.title = format!("{} — {description}", structure.title);
        self.open_document(Scene::created(structure));
        self.ui.status.message = format!("{description} (in a new tab)");
    }
}
