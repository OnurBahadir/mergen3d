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

    /// Robinson et al.'s (1971) bond angle variance σ² in degrees²:
    /// Σ (θᵢ − θ₀)² / (m − 1) over the angles the polyhedron's edges subtend
    /// at the center, for tetrahedra (all 6, θ₀ = 109.47°) and octahedra (the
    /// 12 cis angles, the smallest of the 15, θ₀ = 90°); 0 when regular.
    pub fn bond_angle_variance(&self) -> Option<f64> {
        let ideal = match self.coordination() {
            4 if !self.hull.flat => (-1.0f64 / 3.0).acos().to_degrees(),
            6 if !self.hull.flat => 90.0,
            _ => return None,
        };
        let mut angles = Vec::with_capacity(15);
        for (i, a) in self.ligands.iter().enumerate() {
            for b in &self.ligands[i + 1..] {
                angles.push(a.angle_between(*b).to_degrees());
            }
        }
        angles.sort_by(f64::total_cmp);
        let edges = if self.coordination() == 4 { 6 } else { 12 };
        let sum: f64 = angles[..edges].iter().map(|t| (t - ideal).powi(2)).sum();
        Some(sum / (edges - 1) as f64)
    }

    /// Hoppe's (1979) effective coordination number and weighted mean bond
    /// length; see [`effective_coordination`].
    pub fn effective_coordination(&self) -> Option<(f64, f64)> {
        let lengths: Vec<f64> = self.ligands.iter().map(|l| l.length()).collect();
        effective_coordination(&lengths)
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

/// Hoppe's (1979) effective coordination number ECoN = Σ exp(1 − (lᵢ/l_av)⁶)
/// and the weighted mean bond length l_av = Σ lᵢ wᵢ / Σ wᵢ with
/// wᵢ = exp(1 − (lᵢ/l_min)⁶), as `(ECoN, l_av)`: long bonds count for less
/// than one. `None` without bonds.
pub fn effective_coordination(lengths: &[f64]) -> Option<(f64, f64)> {
    let shortest = lengths.iter().copied().filter(|l| *l > 0.0).reduce(f64::min)?;
    let weight = |l: f64, to: f64| (1.0 - (l / to).powi(6)).exp();
    let total: f64 = lengths.iter().map(|&l| weight(l, shortest)).sum();
    let mean = lengths.iter().map(|&l| l * weight(l, shortest)).sum::<f64>() / total;
    let econ = lengths.iter().map(|&l| weight(l, mean)).sum();
    Some((econ, mean))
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
        assert!(p.bond_angle_variance().unwrap().abs() < 1e-12);
        let (econ, mean) = p.effective_coordination().unwrap();
        assert!((econ - 6.0).abs() < 1e-12 && (mean - 1.95).abs() < 1e-12);
    }

    #[test]
    fn sheared_octahedra_have_angle_variance() {
        // Tilting one axis by 10° opens two cis angles to 100° and closes
        // two to 80°: σ² = 4 · 10² / 11.
        let t = 10f64.to_radians();
        let z = DVec3::new(t.sin(), 0.0, t.cos()) * 2.0;
        let ligands = vec![2.0 * DVec3::X, -2.0 * DVec3::X, 2.0 * DVec3::Y, -2.0 * DVec3::Y, z, -z];
        let p = Polyhedron::new(ligands).unwrap();
        assert!((p.bond_angle_variance().unwrap() - 400.0 / 11.0).abs() < 1e-9);
    }

    #[test]
    fn long_bonds_count_for_less_than_one() {
        // A Jahn–Teller octahedron, four bonds at 1.95 Å and two at 2.40 Å.
        let (econ, mean) = effective_coordination(&[1.95, 1.95, 1.95, 1.95, 2.4, 2.4]).unwrap();
        assert!(econ > 4.0 && econ < 5.0, "{econ}");
        assert!(mean > 1.95 && mean < 2.1, "{mean}");
        assert_eq!(effective_coordination(&[]), None);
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
        assert!(p.bond_angle_variance().unwrap().abs() < 1e-9);
    }

    #[test]
    fn linear_coordination_has_no_polyhedron() {
        assert!(Polyhedron::new(vec![DVec3::X, -DVec3::X]).is_none());
        let square = Polyhedron::new(vec![DVec3::X, DVec3::Y, -DVec3::X, -DVec3::Y]).unwrap();
        assert_eq!(square.shape_name(), "square");
        assert_eq!(square.quadratic_elongation(), None);
    }
}
