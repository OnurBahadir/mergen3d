//! Lattice planes (h k l) cut to the drawn region of a crystal.

use glam::DVec3;
use mergen3d_core::Lattice;

/// Interplanar spacing d of (h k l), in Å; infinite for (0 0 0).
pub fn d_spacing(lattice: &Lattice, hkl: [i32; 3]) -> f64 {
    let g = plane_normal(lattice, hkl);
    1.0 / g.length()
}

/// h a* + k b* + l c*: perpendicular to the planes, of length 1 / d.
pub fn plane_normal(lattice: &Lattice, hkl: [i32; 3]) -> DVec3 {
    let reciprocal = lattice.reciprocal();
    let [h, k, l] = hkl.map(f64::from);
    reciprocal.a() * h + reciprocal.b() * k + reciprocal.c() * l
}

/// Corners in Å, in order around the polygon, of the plane (h k l) that
/// lies `offset` spacings from the origin (h x + k y + l z = offset in
/// fractional coordinates), cut to the box of fractional coordinates from
/// `min` to `max`. Empty when they do not meet or `hkl` is (0 0 0).
pub fn lattice_plane(
    lattice: &Lattice,
    hkl: [i32; 3],
    offset: f64,
    min: [f64; 3],
    max: [f64; 3],
) -> Vec<DVec3> {
    if hkl == [0; 3] {
        return Vec::new();
    }
    box_plane(lattice, DVec3::from_array(hkl.map(f64::from)), offset, min, max)
}

/// Unit normal, in Cartesian coordinates, of the planes h · x = constant
/// in fractional coordinates x, toward increasing h · x; `h` need not be
/// whole numbers.
pub fn fractional_normal(lattice: &Lattice, h: DVec3) -> DVec3 {
    let reciprocal = lattice.reciprocal();
    (reciprocal.a() * h.x + reciprocal.b() * h.y + reciprocal.c() * h.z).normalize_or_zero()
}

/// Corners in Å, in order around the polygon (counterclockwise seen from
/// the side [`fractional_normal`] points to), of the plane h · x = `offset`
/// in fractional coordinates x, cut to the box of fractional coordinates
/// from `min` to `max`. Empty when they do not meet or `h` is zero.
pub fn box_plane(
    lattice: &Lattice,
    h: DVec3,
    offset: f64,
    min: [f64; 3],
    max: [f64; 3],
) -> Vec<DVec3> {
    if !h.is_finite() || h == DVec3::ZERO || !offset.is_finite() {
        return Vec::new();
    }
    let corner = |i: u32| {
        DVec3::new(
            if i & 1 == 0 { min[0] } else { max[0] },
            if i & 2 == 0 { min[1] } else { max[1] },
            if i & 4 == 0 { min[2] } else { max[2] },
        )
    };
    let side = |p: DVec3| h.dot(p) - offset;
    let scale = h.abs().element_sum()
        * (DVec3::from_array(max) - DVec3::from_array(min)).abs().max_element();
    let eps = 1e-12 * scale.max(1.0);
    let mut points: Vec<DVec3> = Vec::new();
    let mut add = |p: DVec3| {
        if !points.iter().any(|q| q.distance(p) < 1e-9) {
            points.push(p);
        }
    };
    for i in 0..8u32 {
        let p = corner(i);
        if side(p).abs() <= eps {
            add(p);
        }
        for axis in [1u32, 2, 4] {
            if i & axis != 0 {
                continue;
            }
            let q = corner(i | axis);
            let (sp, sq) = (side(p), side(q));
            if sp.abs() > eps && sq.abs() > eps && (sp < 0.0) != (sq < 0.0) {
                add(p + (q - p) * (sp / (sp - sq)));
            }
        }
    }
    if points.len() < 3 {
        return Vec::new();
    }
    let cartesian: Vec<DVec3> = points.iter().map(|&p| lattice.to_cartesian(p)).collect();
    let center = cartesian.iter().copied().sum::<DVec3>() / cartesian.len() as f64;
    let normal = fractional_normal(lattice, h);
    let u = normal.any_orthonormal_vector();
    let w = normal.cross(u);
    let mut ordered = cartesian;
    ordered.sort_by(|a, b| {
        let angle = |p: &DVec3| {
            let d = *p - center;
            d.dot(w).atan2(d.dot(u))
        };
        angle(a).total_cmp(&angle(b))
    });
    ordered
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    fn cubic(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    #[test]
    fn spacings_follow_the_cubic_formula() {
        let lattice = cubic(4.0);
        assert!((d_spacing(&lattice, [1, 0, 0]) - 4.0).abs() < 1e-12);
        assert!((d_spacing(&lattice, [1, 1, 0]) - 4.0 / 2f64.sqrt()).abs() < 1e-12);
        assert!((d_spacing(&lattice, [1, 1, 1]) - 4.0 / 3f64.sqrt()).abs() < 1e-12);
        let hexagonal = Lattice::from_parameters(LatticeParameters {
            a: 3.0,
            b: 3.0,
            c: 5.0,
            alpha: 90.0,
            beta: 90.0,
            gamma: 120.0,
        })
        .unwrap();
        // 1/d² = 4/3 (h² + hk + k²)/a² + l²/c².
        let d = d_spacing(&hexagonal, [1, 0, 0]);
        assert!((d - 3.0 * 3f64.sqrt() / 2.0).abs() < 1e-12, "{d}");
    }

    #[test]
    fn planes_are_cut_to_the_box() {
        let lattice = cubic(4.0);
        let unit = ([0.0; 3], [1.0; 3]);
        let square = lattice_plane(&lattice, [1, 0, 0], 0.5, unit.0, unit.1);
        assert_eq!(square.len(), 4);
        assert!(square.iter().all(|p| (p.x - 2.0).abs() < 1e-12));
        let triangle = lattice_plane(&lattice, [1, 1, 1], 1.0, unit.0, unit.1);
        assert_eq!(triangle.len(), 3);
        let hexagon = lattice_plane(&lattice, [1, 1, 1], 1.5, unit.0, unit.1);
        assert_eq!(hexagon.len(), 6);
        // Neighbours around the hexagon are one edge apart.
        for (i, p) in hexagon.iter().enumerate() {
            let q = hexagon[(i + 1) % 6];
            assert!((p.distance(q) - 2.0 * 2f64.sqrt()).abs() < 1e-9, "{hexagon:?}");
        }
        assert!(lattice_plane(&lattice, [1, 0, 0], 2.0, unit.0, unit.1).is_empty());
        assert!(lattice_plane(&lattice, [0, 0, 0], 0.0, unit.0, unit.1).is_empty());
        // A face of the box itself.
        assert_eq!(lattice_plane(&lattice, [0, 0, 1], 0.0, unit.0, unit.1).len(), 4);
        // Larger boxes hold the plane further out.
        assert_eq!(lattice_plane(&lattice, [1, 0, 0], 2.0, [0.0; 3], [2.0; 3]).len(), 4);
    }
}
