//! Undoable edits. Every change the editor makes to a structure goes
//! through an [`Edit`] so that [`History`] can undo and redo it. The
//! builder's operations ([`crate::build`]) compute them.

use std::fmt;

use glam::DVec3;

use crate::element::Element;
use crate::lattice::Lattice;
use crate::structure::{Atoms, Bond, Column, ColumnData, DeclaredSymmetry, Site, Structure};

/// A reversible change. `revert` must restore exactly what `apply` changed;
/// edits store whatever they overwrite to make that bit-exact.
pub trait Edit: fmt::Debug + Send {
    /// Short text for menus: "Undo Move 3 atoms".
    fn description(&self) -> String;
    fn apply(&mut self, structure: &mut Structure);
    fn revert(&mut self, structure: &mut Structure);
    /// About how much memory the edit holds, for the history's budget.
    fn bytes(&self) -> usize {
        0
    }
}

/// Undo and redo stacks with a limit on their length and on the memory the
/// edits hold (a snapshot of a million atoms is some 40 MB).
#[derive(Debug)]
pub struct History {
    undo: Vec<Box<dyn Edit>>,
    redo: Vec<Box<dyn Edit>>,
    limit: usize,
    budget: usize,
}

/// Default memory budget of a history: 1 GiB.
pub const HISTORY_BUDGET: usize = 1 << 30;

impl Default for History {
    fn default() -> Self {
        Self::new(200)
    }
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit: limit.max(1), budget: HISTORY_BUDGET }
    }

    /// The same, holding edits of at most `budget` bytes together (the
    /// last edit is kept whatever its size).
    pub fn with_budget(limit: usize, budget: usize) -> Self {
        Self { budget, ..Self::new(limit) }
    }

    /// Applies `edit` and records it. Clears the redo stack.
    pub fn perform(&mut self, mut edit: Box<dyn Edit>, structure: &mut Structure) {
        edit.apply(structure);
        self.redo.clear();
        self.undo.push(edit);
        self.trim();
    }

    /// Records an edit already applied to the structure (as a preview was).
    pub fn record(&mut self, edit: Box<dyn Edit>) {
        self.redo.clear();
        self.undo.push(edit);
        self.trim();
    }

    /// Drops the oldest edits past the length limit or the budget.
    fn trim(&mut self) {
        let mut held: usize = self.undo.iter().map(|e| e.bytes()).sum();
        while self.undo.len() > self.limit || (self.undo.len() > 1 && held > self.budget) {
            held -= self.undo.remove(0).bytes();
        }
    }

    /// Number of edits that can be undone.
    pub fn len(&self) -> usize {
        self.undo.len()
    }

    pub fn is_empty(&self) -> bool {
        self.undo.is_empty()
    }

    /// Reverts the last edit; returns its description.
    pub fn undo(&mut self, structure: &mut Structure) -> Option<String> {
        let mut edit = self.undo.pop()?;
        edit.revert(structure);
        let description = edit.description();
        self.redo.push(edit);
        Some(description)
    }

    /// Re-applies the last undone edit; returns its description.
    pub fn redo(&mut self, structure: &mut Structure) -> Option<String> {
        let mut edit = self.redo.pop()?;
        edit.apply(structure);
        let description = edit.description();
        self.undo.push(edit);
        Some(description)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_description(&self) -> Option<String> {
        self.undo.last().map(|e| e.description())
    }

    pub fn redo_description(&self) -> Option<String> {
        self.redo.last().map(|e| e.description())
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// Everything about a structure an edit may replace at once: what the
/// cell holds and its symmetry, not the title or file data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contents {
    pub lattice: Option<Lattice>,
    pub pbc: [bool; 3],
    pub sites: Vec<Site>,
    pub atoms: Atoms,
    pub bonds: Vec<Bond>,
    pub symmetry: Option<DeclaredSymmetry>,
    pub columns: Vec<Column>,
}

impl Contents {
    /// Takes the contents out of `structure` (its title and info stay).
    pub fn take(structure: Structure) -> Self {
        Self {
            lattice: structure.lattice,
            pbc: structure.pbc,
            sites: structure.sites,
            atoms: structure.atoms,
            bonds: structure.bonds,
            symmetry: structure.symmetry,
            columns: structure.columns,
        }
    }

    fn swap(&mut self, structure: &mut Structure) {
        std::mem::swap(&mut self.lattice, &mut structure.lattice);
        std::mem::swap(&mut self.pbc, &mut structure.pbc);
        std::mem::swap(&mut self.sites, &mut structure.sites);
        std::mem::swap(&mut self.atoms, &mut structure.atoms);
        std::mem::swap(&mut self.bonds, &mut structure.bonds);
        std::mem::swap(&mut self.symmetry, &mut structure.symmetry);
        std::mem::swap(&mut self.columns, &mut structure.columns);
    }

    fn bytes(&self) -> usize {
        // Position, element, occupancy and site per atom.
        let atoms = self.atoms.len() * 33;
        let sites = self.sites.len() * std::mem::size_of::<Site>();
        let bonds = self.bonds.len() * std::mem::size_of::<Bond>();
        atoms + sites + bonds + self.columns.iter().map(column_bytes).sum::<usize>()
    }
}

fn column_bytes(column: &Column) -> usize {
    match &column.data {
        ColumnData::Real { values, .. } => values.len() * 8,
        ColumnData::Integer { values, .. } => values.len() * 8,
        ColumnData::Logical { values, .. } => values.len(),
        ColumnData::Text(values) => values.iter().map(|v| v.len() + 24).sum(),
    }
}

/// Replaces the structure's contents with others made from it (the
/// builder's operations that add, remove or regroup atoms).
#[derive(Debug)]
pub struct ReplaceContents {
    description: String,
    contents: Contents,
}

impl ReplaceContents {
    /// Replaces the contents with those of `edited`.
    pub fn new(description: impl Into<String>, edited: Structure) -> Self {
        Self { description: description.into(), contents: Contents::take(edited) }
    }
}

impl Edit for ReplaceContents {
    fn description(&self) -> String {
        self.description.clone()
    }

    fn apply(&mut self, structure: &mut Structure) {
        self.contents.swap(structure);
    }

    fn revert(&mut self, structure: &mut Structure) {
        self.contents.swap(structure);
    }

    fn bytes(&self) -> usize {
        self.contents.bytes()
    }
}

/// Puts atoms at new Cartesian positions (Å).
#[derive(Debug)]
pub struct SetPositions {
    description: String,
    atoms: Vec<u32>,
    /// The positions the atoms do not have now.
    positions: Vec<DVec3>,
}

impl SetPositions {
    pub fn new(description: impl Into<String>, atoms: Vec<u32>, positions: Vec<DVec3>) -> Self {
        assert_eq!(atoms.len(), positions.len(), "a position per atom");
        Self { description: description.into(), atoms, positions }
    }

    /// The atoms it moves.
    pub fn atoms(&self) -> &[u32] {
        &self.atoms
    }

    fn swap(&mut self, structure: &mut Structure) {
        let positions = structure.atoms.positions_mut();
        for (&i, p) in self.atoms.iter().zip(&mut self.positions) {
            std::mem::swap(&mut positions[i as usize], p);
        }
    }
}

impl Edit for SetPositions {
    fn description(&self) -> String {
        self.description.clone()
    }

    fn apply(&mut self, structure: &mut Structure) {
        self.swap(structure);
    }

    fn revert(&mut self, structure: &mut Structure) {
        self.swap(structure);
    }

    fn bytes(&self) -> usize {
        self.atoms.len() * 28
    }
}

/// Gives atoms another element and site, adding the site first if it is
/// new (how atoms of formats without sites change element).
#[derive(Debug)]
pub struct SetSpecies {
    description: String,
    atoms: Vec<u32>,
    element: Element,
    site: SpeciesSite,
    /// Element, occupancy and site each atom had.
    before: Vec<(Element, f32, u32)>,
}

/// The site atoms move to.
#[derive(Debug)]
pub enum SpeciesSite {
    Existing(u32),
    /// Appended to the sites when applied, removed again when reverted.
    New(Site),
}

impl SetSpecies {
    pub fn new(
        description: impl Into<String>,
        atoms: Vec<u32>,
        element: Element,
        site: SpeciesSite,
    ) -> Self {
        Self { description: description.into(), atoms, element, site, before: Vec::new() }
    }
}

impl Edit for SetSpecies {
    fn description(&self) -> String {
        self.description.clone()
    }

    fn apply(&mut self, structure: &mut Structure) {
        let site = match &self.site {
            SpeciesSite::Existing(index) => *index,
            SpeciesSite::New(site) => structure.add_site(site.clone()),
        };
        self.before = self.atoms.iter().map(|&i| structure.atoms.species(i as usize)).collect();
        for (&i, &(_, occupancy, _)) in self.atoms.iter().zip(&self.before) {
            structure.atoms.set_species(i as usize, self.element, occupancy, site);
        }
    }

    fn revert(&mut self, structure: &mut Structure) {
        for (&i, &(element, occupancy, site)) in self.atoms.iter().zip(&self.before) {
            structure.atoms.set_species(i as usize, element, occupancy, site);
        }
        if matches!(self.site, SpeciesSite::New(_)) {
            structure.sites.pop();
        }
    }

    fn bytes(&self) -> usize {
        self.atoms.len() * 16
    }
}

/// Replaces, adds or removes one per-atom column (selective dynamics).
#[derive(Debug)]
pub struct SetColumn {
    description: String,
    name: String,
    /// The column the structure does not have now (`None`: absent).
    column: Option<Column>,
}

impl SetColumn {
    /// Sets column `name` to `column`, or removes it if `None`.
    pub fn new(description: impl Into<String>, name: &str, column: Option<Column>) -> Self {
        Self { description: description.into(), name: name.to_owned(), column }
    }

    fn swap(&mut self, structure: &mut Structure) {
        let index = structure.columns.iter().position(|c| c.name == self.name);
        let old = index.map(|i| structure.columns.remove(i));
        if let Some(column) = self.column.take() {
            let at = index.unwrap_or(structure.columns.len());
            structure.columns.insert(at, column);
        }
        self.column = old;
    }
}

impl Edit for SetColumn {
    fn description(&self) -> String {
        self.description.clone()
    }

    fn apply(&mut self, structure: &mut Structure) {
        self.swap(structure);
    }

    fn revert(&mut self, structure: &mut Structure) {
        self.swap(structure);
    }

    fn bytes(&self) -> usize {
        self.column.as_ref().map_or(0, column_bytes)
    }
}

/// Renames the structure.
#[derive(Debug)]
pub struct SetTitle(pub String);

impl Edit for SetTitle {
    fn description(&self) -> String {
        "Rename structure".into()
    }

    fn apply(&mut self, structure: &mut Structure) {
        std::mem::swap(&mut self.0, &mut structure.title);
    }

    fn revert(&mut self, structure: &mut Structure) {
        std::mem::swap(&mut self.0, &mut structure.title);
    }
}

/// Moves atoms by a Cartesian offset (Å).
#[derive(Debug)]
pub struct TranslateAtoms {
    atoms: Vec<u32>,
    delta: DVec3,
    before: Vec<DVec3>,
}

impl TranslateAtoms {
    pub fn new(atoms: Vec<u32>, delta: DVec3) -> Self {
        Self { atoms, delta, before: Vec::new() }
    }
}

impl Edit for TranslateAtoms {
    fn description(&self) -> String {
        match self.atoms.len() {
            1 => "Move atom".into(),
            n => format!("Move {n} atoms"),
        }
    }

    fn apply(&mut self, structure: &mut Structure) {
        let positions = structure.atoms.positions_mut();
        self.before = self.atoms.iter().map(|&i| positions[i as usize]).collect();
        for &i in &self.atoms {
            positions[i as usize] += self.delta;
        }
    }

    fn revert(&mut self, structure: &mut Structure) {
        let positions = structure.atoms.positions_mut();
        for (&i, &p) in self.atoms.iter().zip(&self.before) {
            positions[i as usize] = p;
        }
    }
}

/// Replaces the lattice. With `keep_fractional`, atoms keep their
/// fractional coordinates and move with the cell (how editing lattice
/// parameters behaves); otherwise they stay put in space.
#[derive(Debug)]
pub struct SetLattice {
    lattice: Option<Lattice>,
    keep_fractional: bool,
    before_positions: Vec<DVec3>,
}

impl SetLattice {
    pub fn new(lattice: Option<Lattice>, keep_fractional: bool) -> Self {
        Self { lattice, keep_fractional, before_positions: Vec::new() }
    }
}

impl Edit for SetLattice {
    fn description(&self) -> String {
        "Change lattice".into()
    }

    fn apply(&mut self, structure: &mut Structure) {
        let old = structure.lattice;
        if let (true, Some(old), Some(new)) = (self.keep_fractional, old, self.lattice) {
            let positions = structure.atoms.positions_mut();
            self.before_positions = positions.to_vec();
            for p in positions.iter_mut() {
                *p = new.to_cartesian(old.to_fractional(*p));
            }
        }
        structure.lattice = self.lattice;
        self.lattice = old;
    }

    fn revert(&mut self, structure: &mut Structure) {
        std::mem::swap(&mut structure.lattice, &mut self.lattice);
        if !self.before_positions.is_empty() {
            structure.atoms.positions_mut().copy_from_slice(&self.before_positions);
            self.before_positions.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Element;
    use crate::lattice::LatticeParameters;

    fn crystal() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let mut s = Structure::crystal("cell", lattice);
        let site = s.element_site(Element::O);
        s.push_atom(DVec3::new(1.0, 2.0, 3.0), site);
        s.push_atom(DVec3::new(0.3, 0.1, 0.7), site);
        s
    }

    #[test]
    fn undo_and_redo_restore_exactly() {
        let mut s = crystal();
        let original = s.clone();
        let mut history = History::default();
        history.perform(Box::new(TranslateAtoms::new(vec![0], DVec3::new(0.1, 0.2, 0.3))), &mut s);
        history.perform(Box::new(SetTitle("moved".into())), &mut s);
        let bigger = Lattice::from_parameters(LatticeParameters::cubic(5.0)).unwrap();
        history.perform(Box::new(SetLattice::new(Some(bigger), true)), &mut s);
        assert_eq!(s.title, "moved");
        assert_eq!(s.lattice, Some(bigger));
        let edited = s.clone();

        assert_eq!(history.undo(&mut s).as_deref(), Some("Change lattice"));
        assert_eq!(history.undo(&mut s).as_deref(), Some("Rename structure"));
        assert_eq!(history.undo(&mut s).as_deref(), Some("Move atom"));
        assert!(history.undo(&mut s).is_none());
        assert_eq!(s, original);

        while history.redo(&mut s).is_some() {}
        assert_eq!(s, edited);
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut s = crystal();
        let mut history = History::default();
        history.perform(Box::new(SetTitle("a".into())), &mut s);
        history.undo(&mut s);
        assert!(history.can_redo());
        history.perform(Box::new(SetTitle("b".into())), &mut s);
        assert!(!history.can_redo());
        assert_eq!(history.undo_description().as_deref(), Some("Rename structure"));
    }

    #[test]
    fn lattice_change_scales_fractional_positions() {
        let mut s = crystal();
        let before = s.fractional(0).unwrap();
        let bigger = Lattice::from_parameters(LatticeParameters::cubic(8.0)).unwrap();
        let mut edit = SetLattice::new(Some(bigger), true);
        edit.apply(&mut s);
        assert!((s.fractional(0).unwrap() - before).length() < 1e-12);
        assert_eq!(s.atoms.positions()[0], DVec3::new(2.0, 4.0, 6.0));
    }

    #[test]
    fn history_respects_limit() {
        let mut s = crystal();
        let mut history = History::new(2);
        for name in ["a", "b", "c"] {
            history.perform(Box::new(SetTitle(name.into())), &mut s);
        }
        assert!(history.undo(&mut s).is_some());
        assert!(history.undo(&mut s).is_some());
        assert!(history.undo(&mut s).is_none());
        assert_eq!(s.title, "a");
    }
}
