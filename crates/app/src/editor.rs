//! The structure editor's side of the app: which atoms the selection
//! edits, where a move or turn of the selection puts them, and which atoms
//! to select after an edit.

use glam::{DQuat, DVec3};
use mergen3d_core::display::DisplayModel;

/// An atom an edit acts on, as the selection draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub atom: u32,
    /// Where its selected sphere is: the atom itself or a periodic image.
    pub drawn: DVec3,
    /// Where the atom is stored.
    pub stored: DVec3,
}

/// A move or turn of the selection, dragged or typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transform {
    /// By a Cartesian offset (Å).
    Move(DVec3),
    /// About an axis through a point, by an angle (radians, right-handed).
    Turn { center: DVec3, axis: DVec3, angle: f64 },
}

impl Transform {
    pub fn apply(&self, point: DVec3) -> DVec3 {
        match *self {
            Transform::Move(offset) => point + offset,
            Transform::Turn { center, axis, angle } => {
                let axis = axis.try_normalize().unwrap_or(DVec3::Z);
                center + DQuat::from_axis_angle(axis, angle) * (point - center)
            }
        }
    }

    /// Whether it leaves everything where it is.
    pub fn is_identity(&self) -> bool {
        match *self {
            Transform::Move(offset) => offset.length_squared() < 1e-24,
            Transform::Turn { angle, .. } => angle.abs() < 1e-12,
        }
    }
}

/// The atoms a sphere draws: one, or all of a mixed site's.
pub fn sphere_atoms(display: &DisplayModel, sphere: u32) -> &[u32] {
    match display.spheres.get(sphere as usize) {
        Some(s) => display.mixed_members(s.atom).unwrap_or(std::slice::from_ref(&s.atom)),
        None => &[],
    }
}

/// The atoms of the selected spheres that lie among the first `limit`
/// atoms (those of the phase edited), each once: its first selected sphere
/// says where it is drawn.
pub fn targets(
    display: &DisplayModel,
    positions: &[DVec3],
    selected: impl Iterator<Item = u32>,
    limit: usize,
) -> Vec<Target> {
    let mut seen = vec![false; limit.min(positions.len())];
    let mut targets = Vec::new();
    for sphere in selected {
        let Some(drawn) = display.spheres.get(sphere as usize).map(|s| s.position) else {
            continue;
        };
        for &atom in sphere_atoms(display, sphere) {
            let index = atom as usize;
            if index < seen.len() && !std::mem::replace(&mut seen[index], true) {
                targets.push(Target { atom, drawn, stored: positions[index] });
            }
        }
    }
    targets
}

/// The middle of the drawn targets.
pub fn center(targets: &[Target]) -> Option<DVec3> {
    (!targets.is_empty())
        .then(|| targets.iter().map(|t| t.drawn).sum::<DVec3>() / targets.len() as f64)
}

/// Where each target's atom goes: its drawn sphere moved or turned, the
/// atom itself the same lattice translation away from it as before.
pub fn moved(targets: &[Target], transform: &Transform) -> Vec<(u32, DVec3)> {
    targets.iter().map(|t| (t.atom, transform.apply(t.drawn) - (t.drawn - t.stored))).collect()
}

/// Which atoms to select once an edit is shown.
#[derive(Clone, Debug, PartialEq)]
pub enum Reselect {
    /// The same atoms (their numbers did not change).
    Same(Vec<u32>),
    /// None.
    Nothing,
    /// The atoms numbered from this on (appended ones).
    AtomsFrom(u32),
    /// The atoms of these sites.
    Sites(Vec<u32>),
    /// Moved atoms: the same ones if there are still `count` atoms, else
    /// the atoms of their sites (a site leaving a special position gains
    /// atoms, and those after it are numbered anew).
    Moved { atoms: Vec<u32>, sites: Vec<u32>, count: usize },
}

impl Reselect {
    /// The atoms to select among `sites` (each atom's site).
    pub fn atoms(&self, sites: &[u32]) -> Vec<u32> {
        let n = sites.len() as u32;
        match self {
            Reselect::Same(atoms) => atoms.iter().copied().filter(|&a| a < n).collect(),
            Reselect::Nothing => Vec::new(),
            Reselect::AtomsFrom(first) => (*first..n).collect(),
            Reselect::Sites(wanted) => {
                (0..n).filter(|&a| wanted.contains(&sites[a as usize])).collect()
            }
            Reselect::Moved { atoms, count, .. } if *count == sites.len() => {
                Reselect::Same(atoms.clone()).atoms(sites)
            }
            Reselect::Moved { sites: wanted, .. } => Reselect::Sites(wanted.clone()).atoms(sites),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::display::DisplaySphere;

    fn sphere(position: DVec3, atom: u32, image: [i16; 3]) -> DisplaySphere {
        DisplaySphere { position, atom, image, inside: true }
    }

    #[test]
    fn targets_take_each_atom_once_from_its_first_sphere() {
        let mut display = DisplayModel::default();
        // Atom 0 and its image one cell (4 Å) along x, atom 1, and atom 5
        // of another phase.
        display.spheres = vec![
            sphere(DVec3::new(4.0, 0.0, 0.0), 0, [1, 0, 0]),
            sphere(DVec3::ZERO, 0, [0, 0, 0]),
            sphere(DVec3::new(1.0, 1.0, 1.0), 1, [0, 0, 0]),
            sphere(DVec3::new(9.0, 0.0, 0.0), 5, [0, 0, 0]),
        ];
        let positions = vec![DVec3::ZERO, DVec3::ONE, DVec3::ZERO];
        let found = targets(&display, &positions, [0, 1, 2, 3].into_iter(), 2);
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0],
            Target { atom: 0, drawn: DVec3::new(4.0, 0.0, 0.0), stored: DVec3::ZERO }
        );
        assert_eq!(found[1].atom, 1);
        assert_eq!(center(&found), Some(DVec3::new(2.5, 0.5, 0.5)));
    }

    #[test]
    fn images_move_their_atoms() {
        let image = Target { atom: 0, drawn: DVec3::new(4.0, 0.0, 0.0), stored: DVec3::ZERO };
        let moved = moved(&[image], &Transform::Move(DVec3::new(0.0, 1.0, 0.0)));
        assert_eq!(moved, vec![(0, DVec3::new(0.0, 1.0, 0.0))]);
        // A quarter turn about z through the origin takes the image at
        // (4, 0, 0) to (0, 4, 0); the atom stays 4 Å along −x from it.
        let turn = Transform::Turn {
            center: DVec3::ZERO,
            axis: DVec3::Z,
            angle: std::f64::consts::FRAC_PI_2,
        };
        let (_, to) = super::moved(&[image], &turn)[0];
        assert!((to - DVec3::new(-4.0, 4.0, 0.0)).length() < 1e-12);
        assert!(Transform::Move(DVec3::ZERO).is_identity());
    }

    #[test]
    fn reselection_follows_numbers_or_sites() {
        let sites = [0, 0, 1, 2, 2];
        assert_eq!(Reselect::Same(vec![1, 7]).atoms(&sites), vec![1]);
        assert_eq!(Reselect::AtomsFrom(3).atoms(&sites), vec![3, 4]);
        assert_eq!(Reselect::Sites(vec![0, 2]).atoms(&sites), vec![0, 1, 3, 4]);
        assert!(Reselect::Nothing.atoms(&sites).is_empty());
        let moved = |count| Reselect::Moved { atoms: vec![3], sites: vec![2], count };
        assert_eq!(moved(5).atoms(&sites), vec![3]);
        assert_eq!(moved(4).atoms(&sites), vec![3, 4]);
    }
}
