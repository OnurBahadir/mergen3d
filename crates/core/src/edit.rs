//! Undoable edits. Every change the editor makes to a structure goes
//! through an [`Edit`] so that [`History`] can undo and redo it. The
//! builder exposes this in Phase 5; Phase 1 lays the groundwork.

use std::fmt;

use glam::DVec3;

use crate::lattice::Lattice;
use crate::structure::Structure;

/// A reversible change. `revert` must restore exactly what `apply` changed;
/// edits store whatever they overwrite to make that bit-exact.
pub trait Edit: fmt::Debug + Send {
    /// Short text for menus: "Undo Move 3 atoms".
    fn description(&self) -> String;
    fn apply(&mut self, structure: &mut Structure);
    fn revert(&mut self, structure: &mut Structure);
}

/// Undo and redo stacks with a size limit.
#[derive(Debug)]
pub struct History {
    undo: Vec<Box<dyn Edit>>,
    redo: Vec<Box<dyn Edit>>,
    limit: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::new(200)
    }
}

impl History {
    pub fn new(limit: usize) -> Self {
        Self { undo: Vec::new(), redo: Vec::new(), limit: limit.max(1) }
    }

    /// Applies `edit` and records it. Clears the redo stack.
    pub fn perform(&mut self, mut edit: Box<dyn Edit>, structure: &mut Structure) {
        edit.apply(structure);
        self.redo.clear();
        self.undo.push(edit);
        if self.undo.len() > self.limit {
            self.undo.remove(0);
        }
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
