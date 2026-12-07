//! Surfaces in the editor: the adsorption sites the Adsorb tool marks
//! (found again when the structure or the depth changes), putting a
//! molecule on one, and selecting the atoms below a height.

use std::path::Path;
use std::sync::Arc;

use mergen3d_core::Structure;
use mergen3d_core::adsorption::{
    self, ADSORBATES, Adsorbate, SiteError, SiteOptions, SurfaceSites,
};
use mergen3d_core::build::BuildError;
use mergen3d_core::edit::{Edit, ReplaceContents};
use mergen3d_core::interface::{self, InterfaceSpec, MatchOptions};
use mergen3d_core::surface::{self, SlabSpec};

use super::Running;
use crate::editor::Reselect;
use crate::scene::group_thousands;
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
        let Some(site) = sites.sites.get(index) else { return };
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
        let turn = a.turn;
        let at = adsorption::binding_position(&structure, &sites, site, adsorbate.binding, height);
        let class = sites.classes.get(site.class).map_or("", |c| c.label.as_str());
        let description = format!("Adsorb {} on {class}", adsorbate.name);
        let count = structure.atoms.len() as u32;
        let made = adsorption::adsorb(&structure, &adsorbate, at, sites.normal, turn, description)
            .map(|(edit, _)| edit);
        self.perform_edit(made, Reselect::AtomsFrom(count));
    }

    /// Selects the atoms of the first phase lower than `height` (Å) along
    /// the normal of the a–b plane (z for a molecule).
    pub(super) fn select_below(&mut self, height: f64) {
        let structure = self.first_scene().structure.clone();
        let normal = structure.lattice.map_or(glam::DVec3::Z, |l| l.a().cross(l.b()).normalize());
        let heights: Vec<f64> = structure.atoms.positions().iter().map(|p| p.dot(normal)).collect();
        let atoms: Vec<u32> =
            (0..heights.len() as u32).filter(|&i| heights[i as usize] < height).collect();
        self.select_atoms(&atoms, false);
        let (low, high) = heights
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &h| (lo.min(h), hi.max(h)));
        self.ui.status.message = if heights.is_empty() {
            "No atoms".into()
        } else {
            format!(
                "Selected {} atoms below {height:.2} Å (heights {low:.2} to {high:.2} Å)",
                group_thousands(atoms.len())
            )
        };
    }
}

/// The adsorbate an `--adsorb` value names: a ready molecule, or a file's
/// structure binding through its first atom.
pub(super) fn adsorbate_named(name: &str) -> Result<Adsorbate, String> {
    if let Some(ready) = adsorption::adsorbate(name) {
        return Ok(ready);
    }
    let path = std::path::Path::new(name);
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

impl Running {
    /// `--slab`: prints the terminations, then cuts the slab. Whether it
    /// was made.
    pub(super) fn cli_slab(
        &mut self,
        hkl: [i32; 3],
        mut spec: SlabSpec,
        termination: Option<usize>,
    ) -> bool {
        let structure = self.first_scene().structure.clone();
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
        self.finish_transform(Ok(edit), Reselect::Nothing, false);
        true
    }

    /// `--interface`: reads the film, prints the matches, stacks the one
    /// chosen. Whether it was made.
    pub(super) fn cli_interface(
        &mut self,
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
        let substrate = self.first_scene().structure.clone();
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
        self.finish_transform(made, Reselect::Nothing, false);
        true
    }

    /// `--adsorb`: prints the site classes, puts the molecule on the one
    /// asked for. Whether it was put.
    pub(super) fn cli_adsorb(
        &mut self,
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
        let structure = self.first_scene().structure.clone();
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
        let site = &sites.sites[class.first];
        let at = adsorption::binding_position(&structure, &sites, site, adsorbate.binding, height);
        let description = format!("Adsorb {} on {}", adsorbate.name, class.label);
        let count = structure.atoms.len() as u32;
        let made = adsorption::adsorb(&structure, &adsorbate, at, sites.normal, turn, description)
            .map(|(edit, _)| edit);
        self.perform_edit(made, Reselect::AtomsFrom(count));
        true
    }
}
