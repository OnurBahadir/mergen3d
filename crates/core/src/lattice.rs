//! Unit cell geometry.

use glam::{DMat3, DVec3};

/// Cell lengths in Å and angles in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatticeParameters {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
}

impl LatticeParameters {
    pub fn cubic(a: f64) -> Self {
        Self { a, b: a, c: a, alpha: 90.0, beta: 90.0, gamma: 90.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum LatticeError {
    #[error("cell lengths and angles must be finite and positive")]
    NonPositive,
    #[error("cell angles {alpha}°, {beta}°, {gamma}° do not close a cell")]
    ImpossibleAngles { alpha: f64, beta: f64, gamma: f64 },
    #[error("lattice vectors are coplanar or nearly so")]
    Degenerate,
}

/// A unit cell given by its three edge vectors **a**, **b**, **c** (Å).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lattice {
    /// Columns are a, b, c, so `matrix * fractional = cartesian`.
    matrix: DMat3,
    inverse: DMat3,
}

impl Lattice {
    /// A lattice from explicit vectors, as POSCAR or extXYZ give them.
    pub fn new(a: DVec3, b: DVec3, c: DVec3) -> Result<Self, LatticeError> {
        if !(a.is_finite() && b.is_finite() && c.is_finite()) {
            return Err(LatticeError::NonPositive);
        }
        let matrix = DMat3::from_cols(a, b, c);
        let scale = a.length() * b.length() * c.length();
        if scale <= 0.0 || matrix.determinant().abs() < 1e-8 * scale {
            return Err(LatticeError::Degenerate);
        }
        Ok(Self { matrix, inverse: matrix.inverse() })
    }

    /// A lattice in the standard orientation: **a** along x, **b** in the
    /// xy plane, **c** completing a right-handed set.
    pub fn from_parameters(p: LatticeParameters) -> Result<Self, LatticeError> {
        let LatticeParameters { a, b, c, alpha, beta, gamma } = p;
        let lengths_ok = [a, b, c].iter().all(|v| v.is_finite() && *v > 0.0);
        let angles_ok =
            [alpha, beta, gamma].iter().all(|v| v.is_finite() && *v > 0.0 && *v < 180.0);
        if !(lengths_ok && angles_ok) {
            return Err(LatticeError::NonPositive);
        }
        let (ca, cb, cg) = (cos_deg(alpha), cos_deg(beta), cos_deg(gamma));
        let sg = (1.0 - cg * cg).sqrt();
        let cx = cb;
        let cy = (ca - cb * cg) / sg;
        let cz2 = 1.0 - cx * cx - cy * cy;
        if cz2 <= 1e-12 {
            return Err(LatticeError::ImpossibleAngles { alpha, beta, gamma });
        }
        Self::new(
            DVec3::new(a, 0.0, 0.0),
            DVec3::new(b * cg, b * sg, 0.0),
            DVec3::new(c * cx, c * cy, c * cz2.sqrt()),
        )
    }

    pub fn a(&self) -> DVec3 {
        self.matrix.x_axis
    }

    pub fn b(&self) -> DVec3 {
        self.matrix.y_axis
    }

    pub fn c(&self) -> DVec3 {
        self.matrix.z_axis
    }

    pub fn vectors(&self) -> [DVec3; 3] {
        [self.a(), self.b(), self.c()]
    }

    /// Columns are a, b, c.
    pub fn matrix(&self) -> DMat3 {
        self.matrix
    }

    pub fn parameters(&self) -> LatticeParameters {
        let [a, b, c] = self.vectors();
        let angle = |u: DVec3, v: DVec3| u.angle_between(v).to_degrees();
        LatticeParameters {
            a: a.length(),
            b: b.length(),
            c: c.length(),
            alpha: angle(b, c),
            beta: angle(a, c),
            gamma: angle(a, b),
        }
    }

    /// Cell volume in Å³ (always positive, also for left-handed cells).
    pub fn volume(&self) -> f64 {
        self.matrix.determinant().abs()
    }

    pub fn to_cartesian(&self, fractional: DVec3) -> DVec3 {
        self.matrix * fractional
    }

    pub fn to_fractional(&self, cartesian: DVec3) -> DVec3 {
        self.inverse * cartesian
    }

    /// The reciprocal lattice without the 2π factor: **a**\*·**a** = 1.
    pub fn reciprocal(&self) -> Lattice {
        let matrix = self.inverse.transpose();
        Lattice { matrix, inverse: self.matrix.transpose() }
    }

    /// Distance in Å between two fractional positions, using the nearest
    /// periodic image along each axis.
    pub fn periodic_distance(&self, f1: DVec3, f2: DVec3) -> f64 {
        let d = f1 - f2;
        self.to_cartesian(d - d.round()).length()
    }
}

/// Cosine of an angle in degrees, exact for the angles of the common
/// crystal systems so that cubic and hexagonal cells come out clean.
fn cos_deg(degrees: f64) -> f64 {
    if degrees == 90.0 {
        0.0
    } else if degrees == 60.0 {
        0.5
    } else if degrees == 120.0 {
        -0.5
    } else {
        degrees.to_radians().cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn cubic_cell_is_diagonal() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(3.905)).unwrap();
        assert_eq!(lattice.a(), DVec3::new(3.905, 0.0, 0.0));
        assert_eq!(lattice.b(), DVec3::new(0.0, 3.905, 0.0));
        assert_eq!(lattice.c(), DVec3::new(0.0, 0.0, 3.905));
        assert!(close(lattice.volume(), 3.905f64.powi(3)));
    }

    #[test]
    fn parameters_survive_a_round_trip() {
        let p =
            LatticeParameters { a: 5.1, b: 7.3, c: 9.8, alpha: 78.0, beta: 101.5, gamma: 115.2 };
        let back = Lattice::from_parameters(p).unwrap().parameters();
        for (x, y) in [
            (p.a, back.a),
            (p.b, back.b),
            (p.c, back.c),
            (p.alpha, back.alpha),
            (p.beta, back.beta),
            (p.gamma, back.gamma),
        ] {
            assert!((x - y).abs() < 1e-9, "{x} vs {y}");
        }
    }

    #[test]
    fn hexagonal_volume() {
        let p = LatticeParameters { a: 3.0, b: 3.0, c: 5.0, alpha: 90.0, beta: 90.0, gamma: 120.0 };
        let lattice = Lattice::from_parameters(p).unwrap();
        assert!(close(lattice.volume(), 3.0 * 3.0 * 5.0 * 3f64.sqrt() / 2.0));
        assert_eq!(lattice.b().x, -1.5);
    }

    #[test]
    fn fractional_and_cartesian_invert_each_other() {
        let p = LatticeParameters { a: 4.0, b: 6.0, c: 8.0, alpha: 80.0, beta: 95.0, gamma: 105.0 };
        let lattice = Lattice::from_parameters(p).unwrap();
        let f = DVec3::new(0.12, -0.7, 1.3);
        let back = lattice.to_fractional(lattice.to_cartesian(f));
        assert!((back - f).length() < 1e-12);
    }

    #[test]
    fn reciprocal_is_dual() {
        let p = LatticeParameters { a: 4.0, b: 6.0, c: 8.0, alpha: 80.0, beta: 95.0, gamma: 105.0 };
        let lattice = Lattice::from_parameters(p).unwrap();
        let star = lattice.reciprocal();
        for (i, u) in lattice.vectors().into_iter().enumerate() {
            for (j, v) in star.vectors().into_iter().enumerate() {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((u.dot(v) - expected).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn impossible_cells_are_rejected() {
        let flat =
            LatticeParameters { a: 1.0, b: 1.0, c: 1.0, alpha: 120.0, beta: 120.0, gamma: 120.0 };
        assert!(matches!(
            Lattice::from_parameters(flat),
            Err(LatticeError::ImpossibleAngles { .. })
        ));
        assert_eq!(
            Lattice::from_parameters(LatticeParameters::cubic(-1.0)),
            Err(LatticeError::NonPositive)
        );
        assert_eq!(Lattice::new(DVec3::X, DVec3::Y, DVec3::X), Err(LatticeError::Degenerate));
    }

    #[test]
    fn periodic_distance_wraps() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(10.0)).unwrap();
        let d = lattice.periodic_distance(DVec3::new(0.05, 0.0, 0.0), DVec3::new(0.95, 0.0, 0.0));
        assert!(close(d, 1.0));
    }
}
