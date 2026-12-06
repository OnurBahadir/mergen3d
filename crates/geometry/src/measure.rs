//! Distances, bond angles and dihedral angles between atom positions.

use glam::DVec3;

pub fn distance(a: DVec3, b: DVec3) -> f64 {
    a.distance(b)
}

/// The angle a–b–c at `b`, in degrees; 0 if an arm has no length.
pub fn angle(a: DVec3, b: DVec3, c: DVec3) -> f64 {
    let (u, v) = (a - b, c - b);
    if u.length_squared() == 0.0 || v.length_squared() == 0.0 {
        return 0.0;
    }
    u.angle_between(v).to_degrees()
}

/// The dihedral angle a–b–c–d about the b–c axis, in degrees from −180 to
/// 180 (IUPAC sign: positive when d turns clockwise from a, seen along b→c).
pub fn dihedral(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    let (b1, b2, b3) = (b - a, c - b, d - c);
    let y = b2.length() * b1.dot(b2.cross(b3));
    let x = b1.cross(b2).dot(b2.cross(b3));
    y.atan2(x).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_of_simple_shapes() {
        assert!((distance(DVec3::ZERO, DVec3::new(3.0, 4.0, 0.0)) - 5.0).abs() < 1e-12);
        assert!((angle(DVec3::X, DVec3::ZERO, DVec3::Y) - 90.0).abs() < 1e-12);
        assert!((angle(DVec3::X, DVec3::ZERO, -DVec3::X) - 180.0).abs() < 1e-12);
        assert_eq!(angle(DVec3::ZERO, DVec3::ZERO, DVec3::Y), 0.0);
    }

    #[test]
    fn dihedrals_follow_the_iupac_sign() {
        // Looking from b along +z toward c, d at +y is a clockwise quarter
        // turn from a at +x: +90°.
        let (a, b, c) = (DVec3::X, DVec3::ZERO, DVec3::Z);
        assert!(dihedral(a, b, c, DVec3::X + DVec3::Z).abs() < 1e-12);
        assert!((dihedral(a, b, c, -DVec3::X + DVec3::Z).abs() - 180.0).abs() < 1e-12);
        assert!((dihedral(a, b, c, DVec3::Y + DVec3::Z) - 90.0).abs() < 1e-12);
        assert!((dihedral(a, b, c, -DVec3::Y + DVec3::Z) + 90.0).abs() < 1e-12);
    }
}
