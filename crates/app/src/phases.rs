//! Phases drawn over a document's first structure: each placed by a
//! translation and an axis mapping, with its own visibility, style and
//! boundary. The scene shown draws them all (see [`Scene::overlay`]).

use std::collections::BTreeSet;
use std::ops::Range;

use glam::{DMat3, DVec3};
use mergen3d_core::display::DisplayOptions;
use mergen3d_core::{Element, Lattice};

use crate::polyhedra::default_centers;
use crate::scene::{AtomStyle, Scene};

/// How a phase lies over the first: a direction of the phase along a
/// direction of the first, a second direction of the phase in the plane of
/// that one and a second direction of the first (on its side), and the
/// phase's origin at `origin`. Directions are `[uvw]` of each cell, or
/// Cartesian for a structure without one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Where the phase's origin goes: fractional coordinates of the first
    /// phase's cell, or Å if it has none.
    pub origin: [f64; 3],
    /// `[phase, first]`: the phase's direction lies along the first's.
    pub along: [[f64; 3]; 2],
    /// `[phase, first]`: the phase's direction turns toward the first's.
    pub toward: [[f64; 3]; 2],
}

impl Default for Placement {
    fn default() -> Self {
        Self { origin: [0.0; 3], along: [[1.0, 0.0, 0.0]; 2], toward: [[0.0, 1.0, 0.0]; 2] }
    }
}

/// A rotation then a translation, in Å.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub rotation: DMat3,
    pub translation: DVec3,
}

impl Transform {
    pub const IDENTITY: Self = Self { rotation: DMat3::IDENTITY, translation: DVec3::ZERO };

    pub fn apply(&self, p: DVec3) -> DVec3 {
        self.rotation * p + self.translation
    }

    /// Where `p` was before the transform.
    pub fn undo(&self, p: DVec3) -> DVec3 {
        self.rotation.transpose() * (p - self.translation)
    }
}

impl Placement {
    /// The transform taking the phase (cell `phase`) onto the first
    /// (cell `first`), or why there is none.
    pub fn transform(
        &self,
        first: Option<&Lattice>,
        phase: Option<&Lattice>,
    ) -> Result<Transform, &'static str> {
        let direction = |lattice: Option<&Lattice>, uvw: [f64; 3]| {
            let v = DVec3::from(uvw);
            lattice.map_or(v, |l| l.to_cartesian(v))
        };
        // Columns: the first direction, the second made perpendicular to
        // it, and their cross product.
        let frame = |u: DVec3, v: DVec3| {
            let x = u.try_normalize()?;
            let y = (v - x * v.dot(x)).try_normalize()?;
            Some(DMat3::from_cols(x, y, x.cross(y)))
        };
        let target = frame(direction(first, self.along[1]), direction(first, self.toward[1]))
            .ok_or("the two directions of the first phase are parallel or zero")?;
        let source = frame(direction(phase, self.along[0]), direction(phase, self.toward[0]))
            .ok_or("the two directions of this phase are parallel or zero")?;
        let origin = DVec3::from(self.origin);
        Ok(Transform {
            rotation: target * source.transpose(),
            translation: first.map_or(origin, |l| l.to_cartesian(origin)),
        })
    }
}

/// What the user sets for a phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhaseSettings {
    pub visible: bool,
    pub style: AtomStyle,
    pub placement: Placement,
}

impl Default for PhaseSettings {
    fn default() -> Self {
        Self { visible: true, style: AtomStyle::BallAndStick, placement: Placement::default() }
    }
}

/// A structure drawn over the document's first one.
#[derive(Debug)]
pub struct Phase {
    /// Its own bonds and drawing, in its own frame, inside its own
    /// boundary.
    pub scene: Scene,
    pub settings: PhaseSettings,
}

/// The phases of a document. The first is the structure the document
/// opened with; the Bonds, Boundary and Symmetry windows are about it, and
/// the main style draws it.
#[derive(Debug)]
pub struct Overlay {
    pub first: Scene,
    pub first_visible: bool,
    pub phases: Vec<Phase>,
}

impl Overlay {
    /// The transform of each phase over the first; a placement that cannot
    /// be used leaves its phase where it is.
    pub fn transforms(&self) -> Vec<Result<Transform, &'static str>> {
        let first = self.first.structure.lattice;
        self.phases
            .iter()
            .map(|p| {
                p.settings.placement.transform(first.as_ref(), p.scene.structure.lattice.as_ref())
            })
            .collect()
    }

    /// The scene drawing every phase; the first in `first_style`.
    pub fn merged(&self, first_style: AtomStyle) -> Scene {
        let transforms = self.transforms();
        let mut layers = vec![Layer {
            scene: &self.first,
            visible: self.first_visible,
            style: first_style,
            transform: Transform::IDENTITY,
        }];
        for (phase, transform) in self.phases.iter().zip(transforms) {
            layers.push(Layer {
                scene: &phase.scene,
                visible: phase.settings.visible,
                style: phase.settings.style,
                transform: transform.unwrap_or(Transform::IDENTITY),
            });
        }
        Scene::overlay(&layers)
    }

    /// The polyhedron centers of each phase: `first` for the first; a
    /// phase in the polyhedral style takes its usual centers, others none.
    pub fn polyhedron_centers(&self, first: BTreeSet<Element>) -> Vec<BTreeSet<Element>> {
        let mut centers = vec![first];
        centers.extend(self.phases.iter().map(|p| {
            if p.settings.style == AtomStyle::Polyhedral {
                default_centers(&p.scene.coordination)
            } else {
                BTreeSet::new()
            }
        }));
        centers
    }

    /// The rows the Objects panel and Phase window edit, phases past the
    /// first.
    pub fn rows(&self) -> Vec<PhaseRow> {
        self.phases
            .iter()
            .zip(self.transforms())
            .map(|(p, transform)| PhaseRow {
                name: p.scene.info.name.clone(),
                atoms: p.scene.atom_count(),
                periodic: p.scene.structure.is_periodic(),
                settings: p.settings,
                options: p.scene.options,
                problem: transform.err().map(str::to_owned),
            })
            .collect()
    }
}

/// A phase as the UI shows and edits it.
#[derive(Clone, Debug, PartialEq)]
pub struct PhaseRow {
    pub name: String,
    pub atoms: usize,
    /// Whether it has a cell, so a boundary of its own.
    pub periodic: bool,
    pub settings: PhaseSettings,
    /// Its boundary, in its own cell.
    pub options: DisplayOptions,
    /// Why its placement cannot be used, if it cannot.
    pub problem: Option<String>,
}

/// One phase as [`Scene::overlay`] takes it.
#[derive(Clone, Copy, Debug)]
pub struct Layer<'a> {
    pub scene: &'a Scene,
    pub visible: bool,
    pub style: AtomStyle,
    pub transform: Transform,
}

/// Where each phase lies in a scene of several.
#[derive(Clone, Debug, Default)]
pub struct PhaseLayout {
    pub layers: Vec<LayerLayout>,
    /// Bonds of phases drawn as wireframe: pairs of spheres, drawn as
    /// lines since the bonds drawn as cylinders leave them out.
    pub line_bonds: Vec<[u32; 2]>,
}

/// One phase in a scene of several.
#[derive(Clone, Debug)]
pub struct LayerLayout {
    pub name: String,
    pub atoms: Range<u32>,
    /// Empty if the phase is hidden.
    pub spheres: Range<u32>,
    pub visible: bool,
    pub style: AtomStyle,
    pub transform: Transform,
    /// Its own cell, before the transform.
    pub lattice: Option<Lattice>,
}

impl PhaseLayout {
    /// Which phase an atom belongs to.
    pub fn phase_of_atom(&self, atom: u32) -> usize {
        self.layers.partition_point(|l| l.atoms.end <= atom).min(self.layers.len() - 1)
    }

    /// Which phase draws a sphere.
    pub fn phase_of_sphere(&self, sphere: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.spheres.contains(&sphere))
    }
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    fn close(a: DVec3, b: DVec3) -> bool {
        a.distance(b) < 1e-9
    }

    #[test]
    fn default_placement_keeps_standard_cells_where_they_are() {
        let cubic = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let other = Lattice::from_parameters(LatticeParameters {
            a: 5.0,
            b: 6.0,
            c: 7.0,
            alpha: 90.0,
            beta: 100.0,
            gamma: 90.0,
        })
        .unwrap();
        let t = Placement::default().transform(Some(&cubic), Some(&other)).unwrap();
        assert!(t.rotation.abs_diff_eq(DMat3::IDENTITY, 1e-12));
        assert_eq!(t.translation, DVec3::ZERO);
        assert_eq!(Placement::default().transform(None, None).unwrap(), Transform::IDENTITY);
    }

    #[test]
    fn directions_map_onto_directions_and_the_origin_moves() {
        let first = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let phase = Lattice::from_parameters(LatticeParameters::cubic(2.0)).unwrap();
        // The phase's [100] along the first's [110], its [010] toward
        // [-110]: a 45° turn about z.
        let placement = Placement {
            origin: [0.5, 0.0, 0.25],
            along: [[1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            toward: [[0.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
        };
        let t = placement.transform(Some(&first), Some(&phase)).unwrap();
        assert!(close(t.translation, DVec3::new(2.0, 0.0, 1.0)));
        let s = 0.5_f64.sqrt();
        assert!(close(t.rotation * DVec3::X, DVec3::new(s, s, 0.0)));
        assert!(close(t.rotation * DVec3::Z, DVec3::Z));
        assert!((t.rotation.determinant() - 1.0).abs() < 1e-12);
        let p = DVec3::new(0.3, -1.2, 2.5);
        assert!(close(t.undo(t.apply(p)), p));

        // A second direction of the phase need not be perpendicular: only
        // its side of the plane counts.
        let slanted = Placement { toward: [[1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]], ..placement };
        let u = slanted.transform(Some(&first), Some(&phase)).unwrap();
        assert!(u.rotation.abs_diff_eq(t.rotation, 1e-12));

        let parallel = Placement { toward: [[2.0, 0.0, 0.0], [0.0, 1.0, 0.0]], ..placement };
        assert!(parallel.transform(Some(&first), Some(&phase)).is_err());
        let zero = Placement { along: [[1.0, 0.0, 0.0], [0.0; 3]], ..placement };
        assert!(zero.transform(Some(&first), Some(&phase)).is_err());
    }

    #[test]
    fn layouts_find_the_phase_of_atoms_and_spheres() {
        let layer = |atoms: Range<u32>, spheres: Range<u32>| LayerLayout {
            name: String::new(),
            atoms,
            spheres,
            visible: true,
            style: AtomStyle::BallAndStick,
            transform: Transform::IDENTITY,
            lattice: None,
        };
        let layout = PhaseLayout {
            layers: vec![layer(0..4, 0..10), layer(4..6, 10..10), layer(6..9, 10..13)],
            line_bonds: Vec::new(),
        };
        let phases: Vec<usize> = (0..9).map(|a| layout.phase_of_atom(a)).collect();
        assert_eq!(phases, [0, 0, 0, 0, 1, 1, 2, 2, 2]);
        assert_eq!(layout.phase_of_sphere(9), Some(0));
        assert_eq!(layout.phase_of_sphere(10), Some(2));
        assert_eq!(layout.phase_of_sphere(13), None);
    }
}
