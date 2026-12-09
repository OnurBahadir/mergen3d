//! SITES: coordination, bond-valence sums, oxidation states and polyhedron
//! measures of each symmetry-distinct site.
//!
//! - Neighbours are the bonded atoms, as the 3D view's bonds and polyhedra
//!   have them: in ionic structures a cation's neighbours are its anions;
//!   anions keep every bonded atom. Atoms sharing a position (the species
//!   of a mixed site) count once.
//! - Bond-valence sums use every pair within 4 Å, whatever the bond rules.
//! - Oxidation states come from the file when it gives every site one, and
//!   are otherwise estimated from the sums, charge-neutral, with
//!   symmetry-equivalent atoms alike; a state set by hand wins.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::sync::{Arc, mpsc};

use glam::DVec3;
use mergen3d_analysis::bond_valence::{
    CUTOFF, EstimateSettings, bond_valence_sums, estimate_oxidation_states,
};
use mergen3d_core::{Element, FoundBond, Structure};
use mergen3d_geometry::Polyhedron;
use mergen3d_geometry::polyhedron::effective_coordination;

use super::identity;
use crate::polyhedra::is_ligand;
use crate::scene::Scene;

/// pymatgen's distance scale for structures relaxed with GGA.
pub const GGA_SCALE: f64 = 1.015;

/// Neighbours closer than this to one another (Å) are one atom of a mixed
/// site.
const SAME_NEIGHBOUR: f64 = 1e-3;

/// Size and distortion of a coordination polyhedron.
#[derive(Clone, Debug, PartialEq)]
pub struct Measures {
    pub volume: f64,
    /// Baur's distortion index.
    pub distortion: f64,
    pub elongation: Option<f64>,
    /// Bond angle variance, degrees².
    pub angle_variance: Option<f64>,
    pub shape: &'static str,
}

/// One symmetry-distinct site (one species of it, for a mixed site).
#[derive(Clone, Debug, PartialEq)]
pub struct SiteRow {
    /// The first atom of the site.
    pub atom: u32,
    pub label: String,
    pub element: Element,
    /// Multiplicity and Wyckoff letter (`4a`), or the atom count.
    pub wyckoff: String,
    pub atoms: usize,
    pub occupancy: f32,
    /// Neighbours by element, most first.
    pub neighbours: Vec<(Element, usize)>,
    /// Bond lengths, shortest first, Å.
    pub lengths: Vec<f64>,
    pub bvs: Option<f64>,
    pub file_oxidation: Option<i8>,
    pub estimated: Option<i8>,
    pub polyhedron: Option<Measures>,
}

impl SiteRow {
    pub fn coordination(&self) -> usize {
        self.lengths.len()
    }

    pub fn mean_length(&self) -> Option<f64> {
        (!self.lengths.is_empty())
            .then(|| self.lengths.iter().sum::<f64>() / self.lengths.len() as f64)
    }

    /// Hoppe's ECoN and weighted mean bond length.
    pub fn effective(&self) -> Option<(f64, f64)> {
        effective_coordination(&self.lengths)
    }

    /// `4 O + 2 F`.
    pub fn neighbour_text(&self) -> String {
        if self.neighbours.is_empty() {
            return "—".into();
        }
        let parts: Vec<String> =
            self.neighbours.iter().map(|(e, n)| format!("{n} {}", e.symbol())).collect();
        parts.join(" + ")
    }
}

/// Where an oxidation state came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    File,
    Estimate,
    Manual,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::File => "file",
            Source::Estimate => "BVS estimate",
            Source::Manual => "set by hand",
        }
    }
}

/// The computed table.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteTable {
    pub rows: Vec<SiteRow>,
    /// The file gives every atom's site an oxidation state.
    pub file_states: bool,
    /// Why the estimate failed, when it was tried and did.
    pub estimate_error: Option<String>,
    pub gga: bool,
}

impl SiteTable {
    /// The state of a row and its source, a state set by hand first.
    pub fn oxidation(
        &self,
        row: &SiteRow,
        overrides: &BTreeMap<Element, i8>,
    ) -> Option<(i8, Source)> {
        if let Some(&state) = overrides.get(&row.element) {
            return Some((state, Source::Manual));
        }
        if self.file_states {
            return row.file_oxidation.map(|s| (s, Source::File));
        }
        row.estimated.map(|s| (s, Source::Estimate))
    }

    /// Elements of the table, in order of first appearance.
    pub fn elements(&self) -> Vec<Element> {
        let mut out: Vec<Element> = Vec::new();
        for row in &self.rows {
            if !out.contains(&row.element) {
                out.push(row.element);
            }
        }
        out
    }

    /// The global instability index √(mean (BVS − V)²) over the atoms with
    /// both, weighted by occupancy, and how many atoms it covers.
    pub fn instability(&self, overrides: &BTreeMap<Element, i8>) -> Option<f64> {
        let (mut sum, mut weight) = (0.0, 0.0);
        for row in &self.rows {
            let (Some(bvs), Some((state, _))) = (row.bvs, self.oxidation(row, overrides)) else {
                continue;
            };
            let w = row.atoms as f64 * f64::from(row.occupancy);
            sum += w * (bvs - f64::from(state)).powi(2);
            weight += w;
        }
        (weight > 0.0).then(|| (sum / weight).sqrt())
    }

    /// Every row as comma-separated values with a commented header.
    pub fn csv(&self, title: &str, overrides: &BTreeMap<Element, i8>) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Sites of {title}");
        let _ = writeln!(
            out,
            "# Coordination from the bond rules; BVS with b = 0.37 Å over pairs within {CUTOFF} Å \
             (Brese & O'Keeffe parameters){}",
            if self.gga { "; estimate with distances × 1.015 (GGA)" } else { "" }
        );
        if let Some(gii) = self.instability(overrides) {
            let _ = writeln!(out, "# Global instability index {gii:.4} v.u.");
        }
        out.push_str(
            "label,element,wyckoff,atoms,occupancy,cn,neighbours,mean_length_A,min_length_A,\
             max_length_A,bvs,oxidation,oxidation_source,bvs_minus_oxidation,econ,\
             weighted_mean_length_A,distortion_index,quadratic_elongation,\
             bond_angle_variance_deg2,volume_A3,shape\n",
        );
        let opt =
            |v: Option<f64>, digits: usize| v.map_or(String::new(), |v| format!("{v:.digits$}"));
        for row in &self.rows {
            let state = self.oxidation(row, overrides);
            let effective = row.effective();
            let p = row.polyhedron.as_ref();
            let _ = writeln!(
                out,
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                csv_field(&row.label),
                row.element.symbol(),
                row.wyckoff,
                row.atoms,
                row.occupancy,
                row.coordination(),
                csv_field(&row.neighbour_text()),
                opt(row.mean_length(), 4),
                opt(row.lengths.first().copied(), 4),
                opt(row.lengths.last().copied(), 4),
                opt(row.bvs, 3),
                state.map_or(String::new(), |(s, _)| s.to_string()),
                state.map_or("", |(_, source)| source.name()),
                opt(row.bvs.zip(state).map(|(b, (s, _))| b - f64::from(s)), 3),
                opt(effective.map(|e| e.0), 3),
                opt(effective.map(|e| e.1), 4),
                opt(p.map(|p| p.distortion), 5),
                opt(p.and_then(|p| p.elongation), 5),
                opt(p.and_then(|p| p.angle_variance), 3),
                opt(p.map(|p| p.volume), 4),
                p.map_or("", |p| p.shape),
            );
        }
        out
    }
}

/// A field quoted when it holds a comma or a quote.
fn csv_field(text: &str) -> String {
    if text.contains([',', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.into()
    }
}

/// What the table is computed from.
#[derive(Clone, Debug)]
struct Inputs {
    structure: Arc<Structure>,
    bonds: Arc<Vec<FoundBond>>,
    /// The symmetry class of each atom.
    classes: Arc<Vec<u32>>,
    wyckoff: Arc<Wyckoff>,
}

/// The Wyckoff positions the atoms sit on, if a space group was found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wyckoff {
    /// The letter of each atom.
    pub letters: Vec<Option<char>>,
    /// The position of each letter: its multiplicity in the standard cell
    /// and the letter, `6b` (also in a supercell).
    pub names: BTreeMap<char, String>,
}

impl Wyckoff {
    pub fn of(scene: &Scene) -> Self {
        let n = scene.atom_count() as u32;
        let names = scene
            .info
            .symmetry
            .wyckoff
            .iter()
            .filter_map(|row| Some((row.position.chars().last()?, row.position.clone())))
            .collect();
        Self { letters: (0..n).map(|a| scene.wyckoff_letter(a)).collect(), names }
    }

    /// The position of `atom`'s, empty without one.
    fn name(&self, atom: usize) -> String {
        self.letters
            .get(atom)
            .copied()
            .flatten()
            .and_then(|letter| self.names.get(&letter).cloned())
            .unwrap_or_default()
    }
}

/// The SITES view's state.
#[derive(Debug, Default)]
pub struct Sites {
    /// Distances × 1.015 in the estimate, for GGA-relaxed structures.
    pub gga: bool,
    pub overrides: BTreeMap<Element, i8>,
    pub selected: Option<usize>,
    pub table: Option<Arc<SiteTable>>,
    inputs: Option<Inputs>,
    generation: u64,
    computed_for: Option<(u64, bool)>,
    job: Option<((u64, bool), mpsc::Receiver<SiteTable>)>,
}

impl Sites {
    pub fn set_scene(&mut self, scene: &Scene) {
        let same = self
            .inputs
            .as_ref()
            .is_some_and(|i| identity(&i.structure) == identity(&scene.structure));
        if !same {
            self.selected = None;
            self.overrides.clear();
        }
        let n = scene.atom_count() as u32;
        self.inputs = Some(Inputs {
            structure: scene.structure.clone(),
            bonds: Arc::new(scene.bonds.clone()),
            classes: Arc::new((0..n).map(|a| scene.equivalence_class(a)).collect()),
            wyckoff: Arc::new(Wyckoff::of(scene)),
        });
        self.generation += 1;
    }

    pub fn has_atoms(&self) -> bool {
        self.inputs.as_ref().is_some_and(|i| !i.structure.atoms.is_empty())
    }

    /// Starts a computation when the scene or the settings changed and
    /// takes a finished one; true while one runs.
    pub fn update(&mut self) -> bool {
        if let Some((key, receiver)) = &self.job {
            match receiver.try_recv() {
                Ok(table) => {
                    self.computed_for = Some(*key);
                    if self.table.as_ref().map(|t| t.rows.len()) != Some(table.rows.len()) {
                        self.selected = None;
                    }
                    self.table = Some(Arc::new(table));
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        let Some(inputs) = self.inputs.clone() else { return false };
        let key = (self.generation, self.gga);
        if self.computed_for != Some(key) && self.job.is_none() {
            let gga = self.gga;
            let (sender, receiver) = mpsc::channel();
            let spawned =
                std::thread::Builder::new().name("mergen3d-sites".into()).spawn(move || {
                    let _ = sender.send(compute(&inputs, gga));
                });
            match spawned {
                Ok(_) => self.job = Some((key, receiver)),
                Err(error) => {
                    tracing::error!("could not start the site analysis: {error}");
                    self.computed_for = Some(key);
                }
            }
        }
        self.job.is_some()
    }

    pub fn job_running(&self) -> bool {
        self.job.is_some()
    }
}

/// The site table of `structure` with its `bonds`, atoms grouped by
/// `classes` (equal for symmetry-equivalent atoms).
pub fn site_table(
    structure: &Structure,
    bonds: &[FoundBond],
    classes: &[u32],
    wyckoff: &Wyckoff,
    gga: bool,
) -> SiteTable {
    let elements = structure.atoms.elements();
    let positions = structure.atoms.positions();
    let occupancies = structure.atoms.occupancies();
    let site_of = structure.atoms.sites();
    let n = elements.len();
    let class = |atom: usize| classes.get(atom).copied().unwrap_or(atom as u32);

    // One row per class and element; its first atom stands for it.
    let mut row_of: HashMap<(u32, u8), usize> = HashMap::new();
    let mut rows: Vec<SiteRow> = Vec::new();
    let mut representative: Vec<Option<usize>> = vec![None; n];
    for atom in 0..n {
        let key = (class(atom), elements[atom].z());
        let next = rows.len();
        let row = *row_of.entry(key).or_insert(next);
        if row == next {
            let site = structure.sites.get(site_of[atom] as usize);
            rows.push(SiteRow {
                atom: atom as u32,
                label: site.map_or_else(|| elements[atom].symbol().to_owned(), |s| s.label.clone()),
                element: elements[atom],
                wyckoff: String::new(),
                atoms: 0,
                occupancy: occupancies[atom],
                neighbours: Vec::new(),
                lengths: Vec::new(),
                bvs: None,
                file_oxidation: site.and_then(|s| s.oxidation),
                estimated: None,
                polyhedron: None,
            });
            representative[atom] = Some(row);
        }
        rows[row].atoms += 1;
    }
    for row in &mut rows {
        row.wyckoff = wyckoff.name(row.atom as usize);
    }

    // Neighbours of the representative atoms.
    let ionic = elements.iter().any(|e| e.is_anion_former());
    let keeps = |center: Element, neighbour: Element| {
        center.is_anion_former() || is_ligand(center, neighbour, ionic)
    };
    let mut found: Vec<Vec<(DVec3, Element)>> = vec![Vec::new(); rows.len()];
    for bond in bonds {
        let (a, b) = (bond.a as usize, bond.b as usize);
        if a >= n || b >= n {
            continue;
        }
        let offset = bond.far_end(structure) - positions[a];
        if let Some(row) = representative[a]
            && keeps(elements[a], elements[b])
        {
            found[row].push((offset, elements[b]));
        }
        if let Some(row) = representative[b]
            && keeps(elements[b], elements[a])
        {
            found[row].push((-offset, elements[a]));
        }
    }
    for (row, neighbours) in rows.iter_mut().zip(found) {
        let mut kept: Vec<(DVec3, Element)> = Vec::with_capacity(neighbours.len());
        for (offset, element) in neighbours {
            if !kept.iter().any(|(o, _)| o.distance(offset) < SAME_NEIGHBOUR) {
                kept.push((offset, element));
            }
        }
        let mut counts: Vec<(Element, usize)> = Vec::new();
        for (_, element) in &kept {
            match counts.iter_mut().find(|(e, _)| e == element) {
                Some((_, count)) => *count += 1,
                None => counts.push((*element, 1)),
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.z().cmp(&b.0.z())));
        row.neighbours = counts;
        row.lengths = kept.iter().map(|(o, _)| o.length()).collect();
        row.lengths.sort_by(f64::total_cmp);
        row.polyhedron =
            Polyhedron::new(kept.iter().map(|(o, _)| *o).collect()).map(|p| Measures {
                volume: p.volume(),
                distortion: p.distortion_index(),
                elongation: p.quadratic_elongation(),
                angle_variance: p.bond_angle_variance(),
                shape: p.shape_name(),
            });
    }

    let sums = bond_valence_sums(structure, CUTOFF);
    for row in &mut rows {
        row.bvs = sums.get(row.atom as usize).copied().flatten();
    }
    let file_states = n > 0
        && site_of
            .iter()
            .all(|&s| structure.sites.get(s as usize).is_some_and(|s| s.oxidation.is_some()));
    let mut estimate_error = None;
    if !file_states && n > 0 {
        let settings = EstimateSettings {
            distance_scale: if gga { GGA_SCALE } else { 1.0 },
            ..EstimateSettings::default()
        };
        let groups: Vec<u32> = (0..n).map(class).collect();
        match estimate_oxidation_states(structure, &groups, settings) {
            Ok(states) => {
                for row in &mut rows {
                    row.estimated = states.get(row.atom as usize).copied();
                }
            }
            Err(error) => estimate_error = Some(error.to_string()),
        }
    }
    SiteTable { rows, file_states, estimate_error, gga }
}

fn compute(inputs: &Inputs, gga: bool) -> SiteTable {
    site_table(&inputs.structure, &inputs.bonds, &inputs.classes, &inputs.wyckoff, gga)
}

#[cfg(test)]
mod tests {
    use mergen3d_core::{Lattice, LatticeParameters, Site, find_bonds};

    use super::*;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn srtio3() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(3.905)).unwrap();
        let sites = [
            ("Sr1", "Sr", [0.0, 0.0, 0.0]),
            ("Ti1", "Ti", [0.5, 0.5, 0.5]),
            ("O1", "O", [0.5, 0.5, 0.0]),
            ("O2", "O", [0.5, 0.0, 0.5]),
            ("O3", "O", [0.0, 0.5, 0.5]),
        ]
        .iter()
        .map(|(label, symbol, f)| Site::new(*label, el(symbol)).at(DVec3::from(*f)))
        .collect();
        Structure::from_asymmetric_unit(
            "SrTiO3",
            lattice,
            sites,
            Default::default(),
            Default::default(),
        )
    }

    fn table(structure: &Structure) -> SiteTable {
        let bonds = find_bonds(structure, &Default::default());
        // The three oxygens are one class, as Pm-3m makes them.
        let classes = [0, 1, 2, 2, 2];
        site_table(structure, &bonds, &classes, &Wyckoff::default(), false)
    }

    #[test]
    fn perovskite_sites() {
        let s = srtio3();
        let t = table(&s);
        assert_eq!(t.rows.len(), 3);
        let ti = t.rows.iter().find(|r| r.element == el("Ti")).unwrap();
        assert_eq!(ti.coordination(), 6);
        assert_eq!(ti.neighbour_text(), "6 O");
        assert!((ti.mean_length().unwrap() - 3.905 / 2.0).abs() < 1e-9);
        let p = ti.polyhedron.as_ref().unwrap();
        assert_eq!(p.shape, "octahedron");
        assert!(p.angle_variance.unwrap().abs() < 1e-9);
        let (econ, _) = ti.effective().unwrap();
        assert!((econ - 6.0).abs() < 1e-9);
        assert!((ti.bvs.unwrap() - 4.0).abs() < 0.4, "{:?}", ti.bvs);
        // The oxygen keeps its cations: 2 Ti, and Sr if the rules bond it.
        let o = t.rows.iter().find(|r| r.element == el("O")).unwrap();
        assert_eq!(o.atoms, 3);
        assert!(o.neighbours.iter().any(|&(e, n)| e == el("Ti") && n == 2));
        // No states in the file: estimated, neutral.
        assert!(!t.file_states && t.estimate_error.is_none());
        let none = BTreeMap::new();
        let states: Vec<i8> = t.rows.iter().map(|r| t.oxidation(r, &none).unwrap().0).collect();
        assert_eq!(states, [2, 4, -2]);
        assert!(t.instability(&none).unwrap() < 0.3);
        // A state set by hand wins.
        let manual = BTreeMap::from([(el("Ti"), 3)]);
        assert_eq!(t.oxidation(ti, &manual), Some((3, Source::Manual)));
    }

    #[test]
    fn supercells_name_the_positions_of_the_standard_cell() {
        let symmetry = mergen3d_core::DeclaredSymmetry {
            number: Some(136),
            ops: mergen3d_symmetry::tables::operations_for_number(136).unwrap(),
            ..Default::default()
        };
        let tetragonal = LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        };
        let lattice = Lattice::from_parameters(tetragonal).unwrap();
        let sites = vec![
            Site::new("Ti1", el("Ti")).at(DVec3::ZERO),
            Site::new("O1", Element::O).at(DVec3::new(0.3053, 0.3053, 0.0)),
        ];
        let rutile =
            Structure::from_asymmetric_unit("rutile", lattice, sites, symmetry, Default::default());
        let scene = Scene::created(rutile);
        let change = mergen3d_core::cell::CellChange::supercell([2, 2, 3]);
        let big = mergen3d_core::cell::changed(&scene.structure, &change).unwrap();
        let scene = scene.edited(big, false);
        let n = scene.atom_count() as u32;
        let classes: Vec<u32> = (0..n).map(|a| scene.equivalence_class(a)).collect();
        let wyckoff = Wyckoff::of(&scene);
        let table = site_table(&scene.structure, &scene.bonds, &classes, &wyckoff, false);
        let rows: Vec<(&str, usize)> =
            table.rows.iter().map(|r| (r.wyckoff.as_str(), r.atoms)).collect();
        assert_eq!(rows, [("2a", 24), ("4f", 48)]);
        // Without a space group the column stays empty.
        let plain =
            site_table(&scene.structure, &scene.bonds, &classes, &Wyckoff::default(), false);
        assert!(plain.rows.iter().all(|r| r.wyckoff.is_empty()));
    }

    #[test]
    fn file_states_win_over_the_estimate() {
        let mut s = srtio3();
        for (site, state) in s.sites.iter_mut().zip([2, 4, -2, -2, -2]) {
            site.oxidation = Some(state);
        }
        let t = table(&s);
        assert!(t.file_states);
        let none = BTreeMap::new();
        assert!(t.rows.iter().all(|r| t.oxidation(r, &none).unwrap().1 == Source::File));
        assert!(t.rows.iter().all(|r| r.estimated.is_none()));
    }

    #[test]
    fn the_table_has_a_row_per_site() {
        let t = table(&srtio3());
        let csv = t.csv("SrTiO3", &BTreeMap::new());
        let lines: Vec<&str> = csv.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].starts_with("label,element,wyckoff,atoms"));
        let ti = lines.iter().find(|l| l.starts_with("Ti1,")).unwrap();
        assert!(ti.contains(",6,6 O,") && ti.contains(",octahedron"), "{ti}");
        assert!(ti.contains(",4,BVS estimate,"), "{ti}");
    }
}
