//! Z-matrices: atoms by distance, angle and dihedral to atoms before them.

use glam::DVec3;

/// One atom: up to three atoms before it (from 0) and the distance (Å),
/// angle and dihedral (degrees) to them. The first three atoms use none, one
/// and two of them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Row {
    pub to: [usize; 3],
    pub values: [f64; 3],
}

/// The Cartesian positions. Errors name the atom (from 1).
pub fn positions(rows: &[Row]) -> Result<Vec<DVec3>, String> {
    let mut out: Vec<DVec3> = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let needs = i.min(3);
        if row.to[..needs].iter().any(|&j| j >= i) {
            return Err(format!("atom {} is placed by an atom that comes after it", i + 1));
        }
        let [length, angle, dihedral] = row.values;
        let (sin, cos) = angle.to_radians().sin_cos();
        let position = match i {
            0 => DVec3::ZERO,
            1 => out[row.to[0]] + DVec3::Z * length,
            2 => {
                let (a, b) = (out[row.to[0]], out[row.to[1]]);
                if row.to[0] == row.to[1] {
                    return Err(format!("atom {} is placed twice by the same atom", i + 1));
                }
                a + length * ((b - a).normalize_or_zero() * cos + DVec3::X * sin)
            }
            _ => {
                let [a, b, c] = row.to.map(|j| out[j]);
                let axis = (a - b).normalize_or_zero();
                let normal = (b - c).normalize_or_zero().cross(axis);
                if normal.length() < 1e-6 {
                    return Err(format!("atom {} is placed by three atoms on one line", i + 1));
                }
                let normal = normal.normalize();
                let (s, c) = dihedral.to_radians().sin_cos();
                let across = normal.cross(axis);
                a + length * (-axis * cos + across * (sin * c) + normal * (sin * s))
            }
        };
        out.push(position);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angle(a: DVec3, b: DVec3, c: DVec3) -> f64 {
        (a - b).angle_between(c - b).to_degrees()
    }

    /// The dihedral a-b-c-d as IUPAC signs it: positive when, looking from b
    /// to c, d is clockwise of a.
    fn dihedral(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
        let (u, v, w) = (b - a, c - b, d - c);
        let y = v.length() * u.dot(v.cross(w));
        y.atan2(u.cross(v).dot(v.cross(w))).to_degrees()
    }

    #[test]
    fn hydrogen_peroxide_has_its_angles_and_hand() {
        let rows = [
            Row::default(),
            Row { to: [0, 0, 0], values: [1.45, 0.0, 0.0] },
            Row { to: [0, 1, 0], values: [0.97, 100.0, 0.0] },
            Row { to: [1, 0, 2], values: [0.98, 101.0, 115.0] },
        ];
        let p = positions(&rows).unwrap();
        assert!((p[0].distance(p[1]) - 1.45).abs() < 1e-12);
        assert!((p[1].distance(p[3]) - 0.98).abs() < 1e-12);
        assert!((angle(p[2], p[0], p[1]) - 100.0).abs() < 1e-9);
        assert!((angle(p[3], p[1], p[0]) - 101.0).abs() < 1e-9);
        assert!((dihedral(p[3], p[1], p[0], p[2]) - 115.0).abs() < 1e-9);
    }

    #[test]
    fn atoms_that_cannot_place_another_are_named() {
        let line = [
            Row::default(),
            Row { to: [0, 0, 0], values: [1.0, 0.0, 0.0] },
            Row { to: [1, 0, 0], values: [1.0, 180.0, 0.0] },
            Row { to: [2, 1, 0], values: [1.0, 90.0, 0.0] },
        ];
        assert!(positions(&line).unwrap_err().contains("atom 4"));
        let late = [Row::default(), Row { to: [1, 0, 0], values: [1.0, 0.0, 0.0] }];
        assert!(positions(&late).unwrap_err().contains("atom 2"));
    }
}
