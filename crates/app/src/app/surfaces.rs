//! Surfaces in the editor: the adsorption sites the Adsorb tool marks
//! (found again when the structure or the depth changes), putting a
//! molecule on one, and selecting the atoms below a height.

use std::sync::Arc;

use mergen3d_core::Structure;
use mergen3d_core::adsorption::{
    self, ADSORBATES, Adsorbate, SiteError, SiteOptions, SurfaceSites,
};

use super::Running;
use crate::command;
use crate::ui::{ClassRow, EditTool, Molecule, SiteMark};

/// Most atoms a tab's structure may have to be offered as a molecule.
const MOLECULE_ATOMS: usize = 200;

/// The sites found for a structure (its address) at a depth.
#[derive(Debug)]
pub(super) struct FoundSites {
    structure: usize,
    depth: f64,
    sites: Result<Arc<SurfaceSites>, SiteError>,
}

impl Running {
    /// Keeps the Adsorb tool's marks and molecules current while it is on.
    pub(super) fn sync_adsorb_ui(&mut self, structure: &Arc<Structure>) {
        if !(self.ui.edit.active && self.ui.edit.tool == EditTool::Adsorb) {
            self.ui.edit.adsorb.hovered = None;
            return;
        }
        let address = Arc::as_ptr(structure) as usize;
        let depth = self.ui.edit.adsorb.depth;
        let stale =
            self.found_sites.as_ref().is_none_or(|f| f.structure != address || f.depth != depth);
        if stale {
            let sites = adsorption::find_sites(structure, &SiteOptions { depth }).map(Arc::new);
            let a = &mut self.ui.edit.adsorb;
            match &sites {
                Ok(found) => {
                    a.sites = found
                        .sites
                        .iter()
                        .map(|s| SiteMark { position: s.position, kind: s.kind, class: s.class })
                        .collect();
                    a.classes = found
                        .classes
                        .iter()
                        .map(|c| ClassRow { kind: c.kind, label: c.label.clone(), count: c.count })
                        .collect();
                    a.error = None;
                }
                Err(error) => {
                    a.sites.clear();
                    a.classes.clear();
                    a.error = Some(error.to_string());
                }
            }
            self.found_sites = Some(FoundSites { structure: address, depth, sites });
        }
        let molecules = self
            .documents
            .iter()
            .enumerate()
            .filter_map(|(i, document)| {
                let d = document.as_ref()?;
                let s = &d.overlay.as_ref().map_or(&d.scene, |o| &o.first).structure;
                if s.atoms.is_empty() || s.atoms.len() > MOLECULE_ATOMS {
                    return None;
                }
                let name = self.ui.documents.get(i).map_or_else(String::new, |t| t.name.clone());
                Some((i, name, s.atoms.elements().to_vec()))
            })
            .collect();
        self.ui.edit.adsorb.molecules = molecules;
    }

    /// Puts the Adsorb tool's molecule on site `index` of those marked; the
    /// new atoms are selected.
    pub(super) fn adsorb_at(&mut self, index: usize) {
        self.cancel_preview();
        let structure = self.first_scene().structure.clone();
        let address = Arc::as_ptr(&structure) as usize;
        let Some(sites) = self
            .found_sites
            .as_ref()
            .filter(|f| f.structure == address)
            .and_then(|f| f.sites.as_ref().ok())
            .cloned()
        else {
            self.ui.status.message = "The sites are being found again; click once more".into();
            return;
        };
        if index >= sites.sites.len() {
            return;
        }
        let a = &self.ui.edit.adsorb;
        let adsorbate = match a.molecule {
            Molecule::Ready(i) => ADSORBATES.get(i).and_then(|name| adsorption::adsorbate(name)),
            Molecule::Tab(document) => self
                .documents
                .get(document)
                .and_then(Option::as_ref)
                .map(|d| &d.overlay.as_ref().map_or(&d.scene, |o| &o.first).structure)
                .and_then(|s| Adsorbate::from_structure(s, a.binding).ok()),
        };
        let Some(adsorbate) = adsorbate else {
            self.ui.status.message = "Choose the molecule to put down".into();
            return;
        };
        let height = (!a.auto_height).then_some(a.height);
        let (made, reselect) =
            command::adsorb_edit(&structure, &sites, index, &adsorbate, height, a.turn);
        self.perform_edit(made, reselect);
    }

    /// Selects the atoms of the first phase lower than `height` (Å) along
    /// the normal of the a–b plane (z for a molecule).
    pub(super) fn select_below(&mut self, height: f64) {
        command::select_below(self, height);
    }
}
