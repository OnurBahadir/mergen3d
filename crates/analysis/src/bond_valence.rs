//! Bond valences after Brese & O'Keeffe, and oxidation states estimated from
//! them the way pymatgen's `BVAnalyzer` does.
//!
//! The R₀ of a pair follows from the two elements' parameters r and c
//! (O'Keeffe & Brese 1991): R₀ = r₁ + r₂ − r₁r₂(√c₁ − √c₂)² / (c₁r₁ + c₂r₂).
//! A bond of length R carries s = exp((R₀ − R) / b) valence units. Pairs
//! count when one of the two elements is among O'Keeffe & Brese's anions
//! (H B C Si N P As Sb O S Se Te F Cl Br I) and the elements differ; the
//! less electronegative one takes the bond as positive valence.
//!
//! - [`bond_valence_sums`]: each atom's sum with the usual b = 0.37 Å, over
//!   the neighbours within a cutoff (4 Å by default), weighted by their
//!   occupancy; two partially occupied atoms of one site are alternative
//!   positions and do not count.
//! - [`estimate_oxidation_states`]: pymatgen's maximum a posteriori
//!   estimate. Each group of equivalent sites gets the state most probable
//!   for its sum (computed as pymatgen does: b = 0.31 Å, distances scaled,
//!   occupancies of both ends), given the spread of the sums mined from the
//!   ICSD and how often each state occurs there; among the charge-neutral
//!   assignments the most probable one wins.

use std::collections::{BTreeMap, HashMap};

use glam::DVec3;
use mergen3d_core::{Element, Pair, Structure, fold_pairs};
use thiserror::Error;

use crate::bv_tables::{ELECTRONEGATIVE, ICSD_SUMS, PARAMETERS};

/// The usual softness of bond valences, Å.
pub const B: f64 = 0.37;
/// The softness pymatgen mined its ICSD statistics with, Å.
const B_ICSD: f64 = 0.31;
/// Neighbours farther than this do not count, Å (pymatgen's `max_radius`).
pub const CUTOFF: f64 = 4.0;
/// pymatgen's `max_permutations`: assignments tried before giving up.
const MAX_PERMUTATIONS: usize = 100_000;
/// pymatgen's charge-neutrality tolerance for partially occupied structures.
const NEUTRALITY_TOLERANCE: f64 = 1e-5;

/// Brese & O'Keeffe's r (Å) and c of an element, with its Pauling
/// electronegativity.
fn parameters(element: Element) -> Option<(f64, f64, f64)> {
    PARAMETERS
        .binary_search_by_key(&element.z(), |row| row.0)
        .ok()
        .map(|i| (PARAMETERS[i].1, PARAMETERS[i].2, PARAMETERS[i].3))
}

/// Whether bond-valence parameters exist for an element.
pub fn has_parameters(element: Element) -> bool {
    parameters(element).is_some()
}

fn is_electronegative(element: Element) -> bool {
    ELECTRONEGATIVE.contains(&element.z())
}

/// R₀ of the bond between two elements, Å; `None` when either has no
/// parameters.
pub fn r0(a: Element, b: Element) -> Option<f64> {
    let (r1, c1, _) = parameters(a)?;
    let (r2, c2, _) = parameters(b)?;
    Some(r1 + r2 - r1 * r2 * (c1.sqrt() - c2.sqrt()).powi(2) / (c1 * r1 + c2 * r2))
}

/// The signed valence `a` takes from a bond of length `distance` to `b` with
/// softness `b_soft`, or `None` when the pair does not count.
fn signed_valence(a: Element, b: Element, distance: f64, b_soft: f64) -> Option<f64> {
    if a == b || !(is_electronegative(a) || is_electronegative(b)) {
        return None;
    }
    let (_, _, xa) = parameters(a)?;
    let (_, _, xb) = parameters(b)?;
    let s = ((r0(a, b)? - distance) / b_soft).exp();
    Some(if xa < xb { s } else { -s })
}

/// Bond-valence sums of every atom with b = 0.37 Å over the neighbours
/// within `cutoff` Å: positive for cations, negative for anions, `None` for
/// atoms of elements without parameters.
pub fn bond_valence_sums(structure: &Structure, cutoff: f64) -> Vec<Option<f64>> {
    let atoms = &structure.atoms;
    let n = atoms.len();
    let elements = atoms.elements();
    let occupancies = atoms.occupancies();
    let sites = atoms.sites();
    let sums = fold_pairs(
        structure,
        cutoff,
        || vec![0.0; n],
        |sums: &mut Vec<f64>, pair: Pair| {
            let (i, j) = (pair.a as usize, pair.b as usize);
            if sites[i] == sites[j] && occupancies[i] < 1.0 && occupancies[j] < 1.0 {
                return;
            }
            // A self-image pair stands for the opposite image too, but an
            // element never takes valence from itself.
            if let Some(v) = signed_valence(elements[i], elements[j], pair.distance, B) {
                sums[i] += f64::from(occupancies[j]) * v;
            }
            if let Some(v) = signed_valence(elements[j], elements[i], pair.distance, B) {
                sums[j] += f64::from(occupancies[i]) * v;
            }
        },
        add,
    );
    (0..n).map(|i| has_parameters(elements[i]).then_some(sums[i])).collect()
}

fn add(mut a: Vec<f64>, b: Vec<f64>) -> Vec<f64> {
    for (x, y) in a.iter_mut().zip(b) {
        *x += y;
    }
    a
}

/// Why oxidation states could not be estimated.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum OxidationError {
    #[error("no atoms")]
    NoAtoms,
    #[error("no bond-valence parameters for {}", names(.0))]
    NoParameters(Vec<Element>),
    #[error("no probable oxidation state for {}", .0.symbol())]
    NoState(Element),
    #[error("no charge-neutral assignment of oxidation states was found")]
    NotNeutral,
}

fn names(elements: &[Element]) -> String {
    elements.iter().map(|e| e.symbol()).collect::<Vec<_>>().join(", ")
}

/// Settings of the estimate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EstimateSettings {
    /// Neighbours within this distance count, Å.
    pub cutoff: f64,
    /// Distances are multiplied by this before the valences (pymatgen's
    /// `distance_scale_factor`): 1 for experimental structures, 1.015 for
    /// structures relaxed with GGA, which overestimates bond lengths.
    pub distance_scale: f64,
}

impl Default for EstimateSettings {
    fn default() -> Self {
        Self { cutoff: CUTOFF, distance_scale: 1.0 }
    }
}

/// One position of the structure: the atoms sharing it (a mixed site has
/// several) and its composition, by element.
#[derive(Debug)]
struct Position {
    /// `(element, occupancy)` ordered as pymatgen orders species: by
    /// electronegativity, then symbol.
    species: Vec<(Element, f64)>,
}

impl Position {
    fn ordered(&self) -> bool {
        self.species.len() == 1 && self.species[0].1 > 0.9999
    }

    /// Composition-weighted electronegativity (pymatgen's
    /// `average_electroneg`).
    fn electronegativity(&self) -> f64 {
        let total: f64 = self.species.iter().map(|s| s.1).sum();
        let weighted: f64 =
            self.species.iter().map(|&(e, o)| o * parameters(e).map_or(0.0, |p| p.2)).sum();
        weighted / total
    }
}

/// Groups atoms at one position (to 10⁻⁶ in lattice coordinates, or Å for
/// molecules): the position of each atom, and the positions.
fn positions(structure: &Structure) -> (Vec<usize>, Vec<Position>) {
    let atoms = &structure.atoms;
    let lattice = structure.lattice.filter(|_| structure.is_periodic());
    let key = |p: DVec3| -> [i64; 3] {
        match lattice {
            Some(l) => l.to_fractional(p).to_array().map(|x| {
                let x = x - x.floor();
                ((x * 1e6).round() as i64).rem_euclid(1_000_000)
            }),
            None => p.to_array().map(|x| (x * 1e6).round() as i64),
        }
    };
    let mut index: HashMap<[i64; 3], usize> = HashMap::new();
    let mut of_atom = Vec::with_capacity(atoms.len());
    let mut members: Vec<BTreeMap<u8, f64>> = Vec::new();
    for (i, &p) in atoms.positions().iter().enumerate() {
        let next = members.len();
        let at = *index.entry(key(p)).or_insert_with(|| {
            members.push(BTreeMap::new());
            next
        });
        *members[at].entry(atoms.elements()[i].z()).or_insert(0.0) +=
            f64::from(atoms.occupancies()[i]);
        of_atom.push(at);
    }
    let positions = members
        .into_iter()
        .map(|composition| {
            let mut species: Vec<(Element, f64)> = composition
                .into_iter()
                .filter_map(|(z, o)| Element::new(z).map(|e| (e, o.min(1.0))))
                .collect();
            species.sort_by(|a, b| {
                let x = |e: Element| parameters(e).map_or(f64::INFINITY, |p| p.2);
                x(a.0).total_cmp(&x(b.0)).then_with(|| a.0.symbol().cmp(b.0.symbol()))
            });
            Position { species }
        })
        .collect();
    (of_atom, positions)
}

/// Probabilities of an element's oxidation states given a site's sum, as
/// pymatgen computes them: a Gaussian of the ICSD sums times how often the
/// state occurs, normalized; states below `keep` of the best are dropped.
/// Most probable first.
fn probabilities(element: Element, sum: f64, keep: f64) -> Vec<(i8, f64)> {
    let mut states: Vec<(i8, f64)> = ICSD_SUMS
        .iter()
        .filter(|row| row.0 == element.z() && row.1 != 0 && row.3 > 0.0)
        .map(|&(_, state, mean, spread, occurs)| {
            (state, (-(sum - mean).powi(2) / 2.0 / spread.powi(2)).exp() / spread * occurs)
        })
        .collect();
    let total: f64 = states.iter().map(|s| s.1).sum();
    for state in &mut states {
        state.1 = if total > 0.0 { state.1 / total } else { 0.0 };
    }
    // Stable, like Python's `sorted`.
    states.sort_by(|a, b| b.1.total_cmp(&a.1));
    let best = states.first().map_or(0.0, |s| s.1);
    states.retain(|s| s.1 > keep * best);
    states
}

/// Oxidation states of every atom, estimated as pymatgen's `BVAnalyzer`
/// does (see the module notes). `groups[i]` names the group of equivalent
/// atoms of atom `i` (for instance the first atom of its symmetry orbit;
/// `i` itself to treat every atom alone); the first position of a group
/// stands for all of it.
pub fn estimate_oxidation_states(
    structure: &Structure,
    groups: &[u32],
    settings: EstimateSettings,
) -> Result<Vec<i8>, OxidationError> {
    let atoms = &structure.atoms;
    if atoms.is_empty() {
        return Err(OxidationError::NoAtoms);
    }
    let mut missing: Vec<Element> =
        atoms.elements().iter().copied().filter(|&e| !has_parameters(e)).collect();
    missing.sort_by_key(|e| e.z());
    missing.dedup();
    if !missing.is_empty() {
        return Err(OxidationError::NoParameters(missing));
    }
    let (of_atom, positions) = positions(structure);
    let ordered = positions.iter().all(Position::ordered);
    let position_sums = position_sums(structure, &of_atom, positions.len(), settings);
    let elements = atoms.elements();

    // Groups of equivalent positions, in order of their first position,
    // then by decreasing electronegativity (a stable sort, as pymatgen's).
    let mut group_of: HashMap<u32, usize> = HashMap::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    let mut seen = vec![false; positions.len()];
    for (i, &p) in of_atom.iter().enumerate() {
        if std::mem::replace(&mut seen[p], true) {
            continue;
        }
        let key = groups.get(i).copied().unwrap_or(i as u32);
        let next = members.len();
        let g = *group_of.entry(key).or_insert_with(|| {
            members.push(Vec::new());
            next
        });
        members[g].push(p);
    }
    members.sort_by(|a, b| {
        positions[b[0]].electronegativity().total_cmp(&positions[a[0]].electronegativity())
    });

    // Candidate states of each (group, species), most probable first.
    let keep = if ordered { 0.01 } else { 1e-3 };
    let mut slots: Vec<Slot> = Vec::new();
    for (g, group) in members.iter().enumerate() {
        let first = &positions[group[0]];
        let sum = position_sums[group[0]];
        for &(element, occupancy) in &first.species {
            let states = probabilities(element, sum, keep);
            if states.is_empty() || states[0].1 <= 0.0 {
                return Err(OxidationError::NoState(element));
            }
            let weight = group.len() as f64 * if ordered { 1.0 } else { occupancy };
            slots.push(Slot { group: g, element, weight, states });
        }
    }

    let mut search = Search {
        slots: &slots,
        tolerance: if ordered { 0.0 } else { NEUTRALITY_TOLERANCE },
        spread: if ordered { 1 } else { 2 },
        tried: 0,
        best: None,
        assigned: Vec::with_capacity(slots.len()),
    };
    search.recurse();
    let Some((_, best)) = search.best else { return Err(OxidationError::NotNeutral) };

    // Back to the atoms: each takes its group's state for its element.
    let mut state_of: HashMap<(usize, u8), i8> = HashMap::new();
    for (slot, &state) in slots.iter().zip(&best) {
        state_of.insert((slot.group, slot.element.z()), state);
    }
    let mut group_of_position = vec![0; positions.len()];
    for (g, group) in members.iter().enumerate() {
        for &p in group {
            group_of_position[p] = g;
        }
    }
    Ok((0..atoms.len())
        .map(|i| {
            let g = group_of_position[of_atom[i]];
            state_of.get(&(g, elements[i].z())).copied().unwrap_or(0)
        })
        .collect())
}

/// Sums of the positions as the estimate computes them (pymatgen's
/// `calculate_bv_sum`): b = 0.31 Å, scaled distances, both ends'
/// occupancies, alternative positions counted.
fn position_sums(
    structure: &Structure,
    of_atom: &[usize],
    count: usize,
    settings: EstimateSettings,
) -> Vec<f64> {
    let atoms = &structure.atoms;
    let elements = atoms.elements();
    let occupancies = atoms.occupancies();
    let scale = settings.distance_scale;
    let atom_sums = fold_pairs(
        structure,
        settings.cutoff,
        || vec![0.0; atoms.len()],
        |sums: &mut Vec<f64>, pair: Pair| {
            let (i, j) = (pair.a as usize, pair.b as usize);
            let weight = f64::from(occupancies[i]) * f64::from(occupancies[j]);
            let d = pair.distance * scale;
            if let Some(v) = signed_valence(elements[i], elements[j], d, B_ICSD) {
                sums[i] += weight * v;
            }
            if let Some(v) = signed_valence(elements[j], elements[i], d, B_ICSD) {
                sums[j] += weight * v;
            }
        },
        add,
    );
    let mut sums = vec![0.0; count];
    for (i, &p) in of_atom.iter().enumerate() {
        sums[p] += atom_sums[i];
    }
    sums
}

/// For each atom, the sum of its position as [`estimate_oxidation_states`]
/// weighs it (b = 0.31 Å, pymatgen's scale); for comparing with pymatgen.
pub fn estimate_sums(structure: &Structure, settings: EstimateSettings) -> Vec<f64> {
    let (of_atom, positions) = positions(structure);
    let sums = position_sums(structure, &of_atom, positions.len(), settings);
    of_atom.iter().map(|&p| sums[p]).collect()
}

/// A group of equivalent positions and one of its elements, with the
/// states it may take.
#[derive(Debug)]
struct Slot {
    group: usize,
    element: Element,
    /// Atoms the state is counted for: positions in the group, times the
    /// element's occupancy when the structure is disordered.
    weight: f64,
    states: Vec<(i8, f64)>,
}

/// pymatgen's depth-first search over the slots' states, pruned when the
/// remaining states can no longer make the cell neutral.
#[derive(Debug)]
struct Search<'a> {
    slots: &'a [Slot],
    tolerance: f64,
    /// Largest difference allowed between the states of one element.
    spread: i8,
    tried: usize,
    best: Option<(f64, Vec<i8>)>,
    assigned: Vec<i8>,
}

impl Search<'_> {
    fn recurse(&mut self) {
        if self.tried > MAX_PERMUTATIONS {
            return;
        }
        let i = self.assigned.len();
        let charge = |pick: &dyn Fn(&Slot) -> i8, assigned: &[i8]| -> f64 {
            self.slots
                .iter()
                .enumerate()
                .map(|(k, slot)| {
                    let state = if k < assigned.len() { assigned[k] } else { pick(slot) };
                    f64::from(state) * slot.weight
                })
                .sum()
        };
        let highest = charge(&|s| s.states.iter().map(|x| x.0).max().unwrap_or(0), &self.assigned);
        let lowest = charge(&|s| s.states.iter().map(|x| x.0).min().unwrap_or(0), &self.assigned);
        if highest < -self.tolerance || lowest > self.tolerance {
            self.tried += 1;
            return;
        }
        if i == self.slots.len() {
            self.evaluate();
            self.tried += 1;
            return;
        }
        for k in 0..self.slots[i].states.len() {
            let state = self.slots[i].states[k].0;
            self.assigned.push(state);
            self.recurse();
            self.assigned.pop();
        }
    }

    fn evaluate(&mut self) {
        let mut range: HashMap<u8, (i8, i8)> = HashMap::new();
        for (slot, &state) in self.slots.iter().zip(&self.assigned) {
            let entry = range.entry(slot.element.z()).or_insert((state, state));
            entry.0 = entry.0.min(state);
            entry.1 = entry.1.max(state);
        }
        if range.values().any(|(lo, hi)| hi - lo > self.spread) {
            return;
        }
        let score: f64 = self
            .slots
            .iter()
            .zip(&self.assigned)
            .map(|(slot, &state)| slot.states.iter().find(|s| s.0 == state).map_or(0.0, |s| s.1))
            .product();
        if self.best.as_ref().is_none_or(|(best, _)| score > *best) {
            self.best = Some((score, self.assigned.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use mergen3d_core::{Lattice, LatticeParameters, Site};

    use super::*;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn crystal(parameters: LatticeParameters, atoms: &[(&str, [f64; 3])]) -> Structure {
        let lattice = Lattice::from_parameters(parameters).unwrap();
        let sites = atoms.iter().map(|(s, f)| Site::new(*s, el(s)).at(DVec3::from(*f))).collect();
        Structure::from_asymmetric_unit(
            "test",
            lattice,
            sites,
            Default::default(),
            Default::default(),
        )
    }

    fn srtio3() -> Structure {
        crystal(
            LatticeParameters::cubic(3.905),
            &[
                ("Sr", [0.0, 0.0, 0.0]),
                ("Ti", [0.5, 0.5, 0.5]),
                ("O", [0.5, 0.5, 0.0]),
                ("O", [0.5, 0.0, 0.5]),
                ("O", [0.0, 0.5, 0.5]),
            ],
        )
    }

    #[test]
    fn r0_follows_the_element_parameters() {
        // O'Keeffe & Brese's table gives 1.815 Å for Ti–O from r and c.
        let r = r0(el("Ti"), el("O")).unwrap();
        assert!((r - 1.8146).abs() < 1e-3, "{r}");
        assert_eq!(r0(el("Ti"), el("O")), r0(el("O"), el("Ti")));
        assert!(r0(el("Xe"), el("O")).is_none() || has_parameters(el("Xe")));
    }

    #[test]
    fn srtio3_sums_are_near_the_formal_charges() {
        let s = srtio3();
        let sums = bond_valence_sums(&s, CUTOFF);
        for (i, sum) in sums.iter().enumerate() {
            let sum = sum.unwrap();
            let expected = match s.atoms.elements()[i].symbol() {
                "Sr" => 2.0,
                "Ti" => 4.0,
                _ => -2.0,
            };
            assert!((sum - expected).abs() < 0.4, "{} {sum}", s.atoms.elements()[i].symbol());
        }
        // Charge balance holds for the sums too.
        let total: f64 = sums.iter().map(|s| s.unwrap()).sum();
        assert!(total.abs() < 1e-9, "{total}");
    }

    #[test]
    fn srtio3_states_are_formal() {
        let s = srtio3();
        let groups: Vec<u32> = (0..s.atoms.len() as u32).collect();
        let states = estimate_oxidation_states(&s, &groups, EstimateSettings::default()).unwrap();
        for (i, &state) in states.iter().enumerate() {
            let expected = match s.atoms.elements()[i].symbol() {
                "Sr" => 2,
                "Ti" => 4,
                _ => -2,
            };
            assert_eq!(state, expected);
        }
    }

    #[test]
    fn mixed_sites_take_one_state_per_element() {
        // Half Sr, half Ba on the A site.
        let mut s = srtio3();
        let a = s.atoms.positions()[0];
        let site = s.add_site(Site::new("Ba", el("Ba")).with_occupancy(0.5));
        let sr_site = s.atoms.sites()[0];
        s.sites[sr_site as usize].occupancy = 0.5;
        s.atoms.set_species(0, el("Sr"), 0.5, sr_site);
        s.atoms.push(a, el("Ba"), 0.5, site);
        let groups: Vec<u32> = (0..s.atoms.len() as u32).collect();
        let states = estimate_oxidation_states(&s, &groups, EstimateSettings::default()).unwrap();
        let of = |symbol: &str| {
            states[s.atoms.elements().iter().position(|e| e.symbol() == symbol).unwrap()]
        };
        assert_eq!((of("Sr"), of("Ba"), of("Ti"), of("O")), (2, 2, 4, -2));
    }

    #[test]
    fn missing_parameters_are_named() {
        let s = crystal(LatticeParameters::cubic(4.0), &[("Xe", [0.0; 3]), ("O", [0.5; 3])]);
        if has_parameters(el("Xe")) {
            return;
        }
        let groups = [0, 1];
        assert_eq!(
            estimate_oxidation_states(&s, &groups, EstimateSettings::default()),
            Err(OxidationError::NoParameters(vec![el("Xe")]))
        );
        assert!(bond_valence_sums(&s, CUTOFF)[0].is_none());
    }
}
