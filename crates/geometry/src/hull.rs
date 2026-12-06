//! Convex hulls of small point sets, such as the ligands of a coordination
//! polyhedron, triangulated with the edges of their true faces marked: a
//! square face is two triangles, but only its four sides are face edges.

use glam::DVec3;

/// Points this far from a plane (relative to the set's size) lie in it.
const PLANE_TOLERANCE: f64 = 1e-9;
/// Adjacent triangles whose planes agree this well (relative) form one face.
const FACE_TOLERANCE: f64 = 1e-4;

/// One triangle of a hull, counterclockwise seen from outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HullTriangle {
    /// Indices into the points the hull was built from.
    pub corners: [u32; 3],
    /// Whether the sides a–b, b–c and c–a are edges of the hull's faces
    /// (false for diagonals inside a flat face).
    pub edges: [bool; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hull {
    pub triangles: Vec<HullTriangle>,
    /// All points lie in one plane: the hull is a polygon, seen from both
    /// sides, and has no volume.
    pub flat: bool,
    points: Vec<DVec3>,
}

impl Hull {
    /// Volume in cubic units of the points (0 for flat hulls).
    pub fn volume(&self) -> f64 {
        if self.flat {
            return 0.0;
        }
        let origin = self.points.iter().copied().sum::<DVec3>() / self.points.len() as f64;
        self.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.corners.map(|i| self.points[i as usize] - origin);
                a.dot(b.cross(c)) / 6.0
            })
            .sum()
    }

    /// The points the hull was built from.
    pub fn points(&self) -> &[DVec3] {
        &self.points
    }

    /// Indices of the points on the hull, ascending.
    pub fn vertices(&self) -> Vec<u32> {
        let mut used: Vec<u32> = self.triangles.iter().flat_map(|t| t.corners).collect();
        used.sort_unstable();
        used.dedup();
        used
    }
}

/// The convex hull of `points`, or `None` for fewer than three points or
/// points on one line. Points inside the hull are left out of it.
pub fn convex_hull(points: &[DVec3]) -> Option<Hull> {
    if points.len() < 3 {
        return None;
    }
    let centroid = points.iter().copied().sum::<DVec3>() / points.len() as f64;
    let scale = points.iter().map(|p| p.distance(centroid)).fold(0.0, f64::max);
    if scale.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let eps = PLANE_TOLERANCE * scale;

    // A first triangle as large as possible, then the point farthest off it.
    let p0 = 0;
    let p1 = farthest(points, |p| p.distance_squared(points[p0]))?;
    let axis = (points[p1] - points[p0]).normalize();
    let p2 = farthest(points, |p| {
        let d = p - points[p0];
        (d - axis * d.dot(axis)).length_squared()
    })?;
    let normal = (points[p1] - points[p0]).cross(points[p2] - points[p0]);
    if normal.length() <= eps * scale {
        return None;
    }
    let normal = normal.normalize();
    let p3 = farthest(points, |p| (p - points[p0]).dot(normal).abs())?;
    if (points[p3] - points[p0]).dot(normal).abs() <= FACE_TOLERANCE * scale {
        return Some(flat_hull(points, normal));
    }

    let mut faces: Vec<[u32; 3]> = Vec::new();
    let inside = (points[p0] + points[p1] + points[p2] + points[p3]) / 4.0;
    let simplex = [p0, p1, p2, p3].map(|i| i as u32);
    for [a, b, c] in [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]] {
        let face = [simplex[a], simplex[b], simplex[c]];
        faces.push(outward(points, face, inside));
    }
    let distance = |face: &[u32; 3], p: DVec3| {
        let [a, b, c] = face.map(|i| points[i as usize]);
        let n = (b - a).cross(c - a);
        (p - a).dot(n) / n.length().max(f64::MIN_POSITIVE)
    };
    for (i, &p) in points.iter().enumerate() {
        if simplex.contains(&(i as u32)) {
            continue;
        }
        let visible: Vec<bool> = faces.iter().map(|f| distance(f, p) > eps).collect();
        if !visible.contains(&true) {
            continue;
        }
        // Sides of seen faces whose other face is unseen form the horizon.
        let seen_edges: Vec<(u32, u32)> = faces
            .iter()
            .zip(&visible)
            .filter(|&(_, &v)| v)
            .flat_map(|(f, _)| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])])
            .collect();
        let horizon: Vec<(u32, u32)> =
            seen_edges.iter().copied().filter(|&(a, b)| !seen_edges.contains(&(b, a))).collect();
        let mut kept: Vec<[u32; 3]> =
            faces.iter().zip(&visible).filter(|&(_, &v)| !v).map(|(f, _)| *f).collect();
        kept.extend(horizon.into_iter().map(|(a, b)| [a, b, i as u32]));
        faces = kept;
    }

    let area = |f: &[u32; 3]| {
        let [a, b, c] = f.map(|i| points[i as usize]);
        (b - a).cross(c - a).length()
    };
    faces.retain(|f| area(f) > eps * scale);
    let triangles = faces
        .iter()
        .map(|face| {
            let mut edges = [true; 3];
            for (k, edge) in edges.iter_mut().enumerate() {
                let (a, b) = (face[k], face[(k + 1) % 3]);
                let twin = faces.iter().find(|g| (0..3).any(|m| g[m] == b && g[(m + 1) % 3] == a));
                if let Some(twin) = twin {
                    let far = *twin.iter().find(|&&v| v != a && v != b).expect("a triangle");
                    *edge = distance(face, points[far as usize]).abs() > FACE_TOLERANCE * scale;
                }
            }
            HullTriangle { corners: *face, edges }
        })
        .collect();
    Some(Hull { triangles, flat: false, points: points.to_vec() })
}

/// Index of the point with the largest `key`.
fn farthest(points: &[DVec3], key: impl Fn(DVec3) -> f64) -> Option<usize> {
    points.iter().enumerate().max_by(|a, b| key(*a.1).total_cmp(&key(*b.1))).map(|(i, _)| i)
}

/// `face` ordered so its normal points away from `inside`.
fn outward(points: &[DVec3], face: [u32; 3], inside: DVec3) -> [u32; 3] {
    let [a, b, c] = face.map(|i| points[i as usize]);
    if (b - a).cross(c - a).dot(a - inside) < 0.0 { [face[0], face[2], face[1]] } else { face }
}

/// The convex polygon of points in one plane (normal `normal`), as a fan.
fn flat_hull(points: &[DVec3], normal: DVec3) -> Hull {
    let u = normal.any_orthonormal_vector();
    let w = normal.cross(u);
    let mut order: Vec<u32> = (0..points.len() as u32).collect();
    let planar = |i: u32| {
        let p = points[i as usize];
        (p.dot(u), p.dot(w))
    };
    order.sort_by(|&i, &j| {
        let (a, b) = (planar(i), planar(j));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    // Andrew's monotone chain, counterclockwise around `normal`.
    let cross = |o: u32, a: u32, b: u32| {
        let (o, a, b) = (planar(o), planar(a), planar(b));
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let scale = points.iter().map(|p| p.distance(points[0])).fold(0.0, f64::max);
    let eps = PLANE_TOLERANCE * scale * scale;
    let mut ring: Vec<u32> = Vec::new();
    for pass in [order.clone(), order.iter().rev().copied().collect()] {
        let start = ring.len();
        for i in pass {
            while ring.len() >= start + 2
                && cross(ring[ring.len() - 2], ring[ring.len() - 1], i) <= eps
            {
                ring.pop();
            }
            ring.push(i);
        }
        ring.pop();
    }
    let last = ring.len().saturating_sub(1);
    let triangles = (1..last)
        .map(|k| HullTriangle {
            corners: [ring[0], ring[k], ring[k + 1]],
            edges: [k == 1, true, k + 1 == last],
        })
        .collect();
    Hull { triangles, flat: true, points: points.to_vec() }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn octahedron(r: f64) -> Vec<DVec3> {
        vec![DVec3::X, -DVec3::X, DVec3::Y, -DVec3::Y, DVec3::Z, -DVec3::Z]
            .into_iter()
            .map(|v| v * r)
            .collect()
    }

    fn cube() -> Vec<DVec3> {
        (0..8)
            .map(|i| DVec3::new(f64::from(i & 1), f64::from((i >> 1) & 1), f64::from((i >> 2) & 1)))
            .collect()
    }

    /// Every directed side has exactly one reversed twin: a closed surface.
    fn is_closed(hull: &Hull) -> bool {
        let sides: Vec<(u32, u32)> = hull
            .triangles
            .iter()
            .flat_map(|t| {
                let c = t.corners;
                [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])]
            })
            .collect();
        sides.iter().all(|&(a, b)| sides.iter().filter(|&&s| s == (b, a)).count() == 1)
    }

    #[test]
    fn octahedra_have_eight_faces_and_all_edges() {
        let hull = convex_hull(&octahedron(2.0)).unwrap();
        assert_eq!(hull.triangles.len(), 8);
        assert!(hull.triangles.iter().all(|t| t.edges == [true; 3]));
        assert!((hull.volume() - 4.0 / 3.0 * 8.0).abs() < 1e-12);
        assert!(is_closed(&hull) && !hull.flat);
    }

    #[test]
    fn square_faces_hide_their_diagonals() {
        let mut points = cube();
        // A point inside is not part of the hull.
        points.push(DVec3::splat(0.5));
        let hull = convex_hull(&points).unwrap();
        assert_eq!(hull.triangles.len(), 12);
        assert!(hull.triangles.iter().all(|t| t.edges.iter().filter(|&&e| !e).count() == 1));
        assert!((hull.volume() - 1.0).abs() < 1e-12);
        assert_eq!(hull.vertices(), (0..8).collect::<Vec<u32>>());
        assert!(is_closed(&hull));
    }

    #[test]
    fn coplanar_points_make_a_polygon() {
        // Square planar coordination, with a point in the middle.
        let points = [DVec3::X, DVec3::Y, -DVec3::X, -DVec3::Y, DVec3::ZERO].map(|p| p * 2.0);
        let hull = convex_hull(&points).unwrap();
        assert!(hull.flat);
        assert_eq!(hull.volume(), 0.0);
        assert_eq!(hull.triangles.len(), 2);
        let drawn: usize =
            hull.triangles.iter().map(|t| t.edges.iter().filter(|&&e| e).count()).sum();
        assert_eq!(drawn, 4, "the four sides, not the diagonal");
        assert_eq!(hull.vertices(), [0, 1, 2, 3]);
    }

    #[test]
    fn too_few_or_collinear_points_have_no_hull() {
        assert!(convex_hull(&[DVec3::X, DVec3::Y]).is_none());
        assert!(convex_hull(&[DVec3::ZERO, DVec3::X, 2.0 * DVec3::X]).is_none());
        assert!(convex_hull(&[DVec3::ONE; 4]).is_none());
    }

    proptest! {
        #[test]
        fn hulls_enclose_their_points(
            raw in prop::collection::vec((-1.0f64..1.0, -1.0f64..1.0, -1.0f64..1.0), 4..40)
        ) {
            let points: Vec<DVec3> = raw.into_iter().map(|(x, y, z)| DVec3::new(x, y, z)).collect();
            let Some(hull) = convex_hull(&points) else { return Ok(()) };
            prop_assume!(!hull.flat);
            prop_assert!(is_closed(&hull));
            for t in &hull.triangles {
                let [a, b, c] = t.corners.map(|i| points[i as usize]);
                let n = (b - a).cross(c - a).normalize();
                for &p in &points {
                    prop_assert!((p - a).dot(n) < 1e-7, "a point outside a face");
                }
            }
            // Euler: V − E + F = 2 for the triangulated surface.
            let v = hull.vertices().len() as i64;
            let f = hull.triangles.len() as i64;
            prop_assert_eq!(v - 3 * f / 2 + f, 2);
            prop_assert!(hull.volume() > 0.0);
        }
    }
}
