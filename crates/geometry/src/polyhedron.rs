//! Coordination polyhedra: the convex hull of the atoms bonded to a center,
//! with the usual measures of its size and distortion.

use glam::DVec3;

use crate::hull::{Hull, convex_hull};

#[derive(Clone, Debug, PartialEq)]
pub struct Polyhedron {
    /// Ligand positions relative to the center, in Å.
    pub ligands: Vec<DVec3>,
    pub hull: Hull,
}

impl Polyhedron {
    /// The polyhedron of ligands at `ligands` (relative to the center), or
    /// `None` when they span no area (fewer than three, or on one line).
    pub fn new(ligands: Vec<DVec3>) -> Option<Self> {
        let hull = convex_hull(&ligands)?;
        Some(Self { ligands, hull })
    }

    pub fn coordination(&self) -> usize {
        self.ligands.len()
    }

    /// In Å³; 0 for flat polygons.
    pub fn volume(&self) -> f64 {
        self.hull.volume()
    }

    pub fn mean_bond_length(&self) -> f64 {
        self.ligands.iter().map(|l| l.length()).sum::<f64>() / self.ligands.len() as f64
    }

    /// Baur's (1974) distortion index: the mean relative deviation of the
    /// bond lengths from their mean.
    pub fn distortion_index(&self) -> f64 {
        let mean = self.mean_bond_length();
        let deviation: f64 = self.ligands.iter().map(|l| (l.length() - mean).abs()).sum();
        deviation / (self.ligands.len() as f64 * mean)
    }

    /// Robinson et al.'s (1971) quadratic elongation ⟨λ⟩ for tetrahedra and
    /// octahedra: the mean squared ratio of each bond length to that of the
    /// regular polyhedron of the same volume (1 when regular).
    pub fn quadratic_elongation(&self) -> Option<f64> {
        let volume = self.volume();
        let regular = match self.coordination() {
            // V = 8 l³ / (9 √3) and V = 4 l³ / 3.
            4 if !self.hull.flat => (9.0 * 3f64.sqrt() * volume / 8.0).cbrt(),
            6 if !self.hull.flat => (0.75 * volume).cbrt(),
            _ => return None,
        };
        let sum: f64 = self.ligands.iter().map(|l| (l.length() / regular).powi(2)).sum();
        Some(sum / self.coordination() as f64)
    }

    /// A name for the shape by coordination number.
    pub fn shape_name(&self) -> &'static str {
        match (self.coordination(), self.hull.flat) {
            (3, _) => "triangle",
            (4, true) => "square",
            (4, false) => "tetrahedron",
            (5, _) => "five-coordinate polyhedron",
            (6, false) => "octahedron",
            (8, false) => "eight-coordinate polyhedron",
            (_, true) => "polygon",
            _ => "polyhedron",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn octahedron(lengths: [f64; 3]) -> Vec<DVec3> {
        let [x, y, z] = lengths;
        vec![x * DVec3::X, -x * DVec3::X, y * DVec3::Y, -y * DVec3::Y, z * DVec3::Z, -z * DVec3::Z]
    }

    #[test]
    fn regular_octahedra_are_undistorted() {
        let p = Polyhedron::new(octahedron([1.95; 3])).unwrap();
        assert_eq!(p.coordination(), 6);
        assert_eq!(p.shape_name(), "octahedron");
        assert!((p.volume() - 4.0 / 3.0 * 1.95f64.powi(3)).abs() < 1e-12);
        assert!((p.mean_bond_length() - 1.95).abs() < 1e-12);
        assert!(p.distortion_index().abs() < 1e-12);
        assert!((p.quadratic_elongation().unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn stretched_octahedra_are_distorted() {
        let p = Polyhedron::new(octahedron([1.9, 1.9, 2.3])).unwrap();
        assert!(p.distortion_index() > 0.05);
        assert!(p.quadratic_elongation().unwrap() > 1.005);
    }

    #[test]
    fn regular_tetrahedra_are_undistorted() {
        let ligands: Vec<DVec3> =
            [[1.0, 1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0]]
                .map(|v| DVec3::from_array(v) * 0.94)
                .to_vec();
        let p = Polyhedron::new(ligands).unwrap();
        assert_eq!(p.shape_name(), "tetrahedron");
        assert!((p.quadratic_elongation().unwrap() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn linear_coordination_has_no_polyhedron() {
        assert!(Polyhedron::new(vec![DVec3::X, -DVec3::X]).is_none());
        let square = Polyhedron::new(vec![DVec3::X, DVec3::Y, -DVec3::X, -DVec3::Y]).unwrap();
        assert_eq!(square.shape_name(), "square");
        assert_eq!(square.quadratic_elongation(), None);
    }
}
