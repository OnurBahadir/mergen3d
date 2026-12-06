//! Slices through volumetric data: a plane cut to the drawn region, a
//! rectangle of sample points laid over it, and contour lines of the values
//! sampled there (marching squares).

use glam::DVec3;
use mergen3d_core::Lattice;
use rayon::prelude::*;

use crate::plane::{box_plane, fractional_normal};

/// A plane in fractional coordinates x of a lattice: h · x = offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FractionalPlane {
    pub h: DVec3,
    pub offset: f64,
}

impl FractionalPlane {
    /// The lattice plane (h k l) `offset` spacings from the origin.
    pub fn lattice(hkl: [i32; 3], offset: f64) -> Self {
        Self { h: DVec3::from_array(hkl.map(f64::from)), offset }
    }

    /// The plane through three Cartesian points, or `None` when they lie
    /// (nearly) on one line.
    pub fn through(lattice: &Lattice, points: [DVec3; 3]) -> Option<Self> {
        let [a, b, c] = points;
        let reach = (b - a).length().max((c - a).length()).max((c - b).length());
        let area = (b - a).cross(c - a).length();
        if area.is_nan() || area <= 1e-6 * reach * reach {
            return None;
        }
        let x = points.map(|p| lattice.to_fractional(p));
        let h = (x[1] - x[0]).cross(x[2] - x[0]);
        let h = h / h.abs().max_element();
        Some(Self { h, offset: h.dot(x[0]) })
    }

    /// Unit normal in Cartesian coordinates, toward increasing h · x.
    pub fn normal(&self, lattice: &Lattice) -> DVec3 {
        fractional_normal(lattice, self.h)
    }

    /// Corners in Å, counterclockwise seen from the side the normal points
    /// to, of the plane cut to the box of fractional coordinates from `min`
    /// to `max`; empty when they do not meet.
    pub fn polygon(&self, lattice: &Lattice, min: [f64; 3], max: [f64; 3]) -> Vec<DVec3> {
        box_plane(lattice, self.h, self.offset, min, max)
    }
}

/// The direction, in Å, a slice's map of the plane (h k l) runs along. When
/// c lies in the plane (l = 0) it is c × n, so that c points up the map:
/// (1 0 0) gives b, (1 1 0) [−1 1 0]. Otherwise a short lattice direction
/// [u v w] in the plane: (0 0 1) gives a, (1 1 1) [1 −1 0].
pub fn in_plane_direction(lattice: &Lattice, hkl: [i32; 3]) -> DVec3 {
    let [h, k, l] = hkl;
    let normal = fractional_normal(lattice, DVec3::from_array(hkl.map(f64::from)));
    if l == 0 && normal != DVec3::ZERO {
        return lattice.c().cross(normal);
    }
    let candidates = [
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
        [k, -h, 0],
        [l, 0, -h],
        [0, l, -k],
        [1, 1, 0],
        [1, -1, 0],
    ];
    let mut best: Option<DVec3> = None;
    for uvw in candidates {
        if uvw == [0; 3] || h * uvw[0] + k * uvw[1] + l * uvw[2] != 0 {
            continue;
        }
        let d = lattice.to_cartesian(DVec3::from_array(uvw.map(f64::from)));
        if best.is_none_or(|b| d.length() < b.length() * (1.0 - 1e-9)) {
            best = Some(d);
        }
    }
    best.unwrap_or_else(|| normal.any_orthonormal_vector())
}

/// A rectangle laid over a slice polygon, along which values are sampled
/// and the slice's map drawn: u runs along a chosen direction and v = n × u,
/// so the map shows the plane seen from the side its normal n points to.
#[derive(Clone, Debug, PartialEq)]
pub struct SliceFrame {
    /// The rectangle's corner at u = v = 0, Å.
    pub origin: DVec3,
    /// Unit vectors along the rectangle's sides.
    pub u: DVec3,
    pub v: DVec3,
    /// Lengths along u and v, Å.
    pub size: [f64; 2],
    /// The polygon in Å along u and v from `origin`, counterclockwise.
    pub outline: Vec<[f64; 2]>,
}

impl SliceFrame {
    /// The smallest rectangle with a side along `direction` (projected into
    /// the plane) that holds the polygon `corners` of a plane with `normal`;
    /// `None` without a polygon or when `direction` is along the normal.
    pub fn new(corners: &[DVec3], normal: DVec3, direction: DVec3) -> Option<Self> {
        let n = normal.normalize_or_zero();
        let u = direction - n * direction.dot(n);
        let length = u.length();
        if corners.len() < 3
            || n == DVec3::ZERO
            || length.is_nan()
            || length <= 1e-9 * direction.length()
        {
            return None;
        }
        let u = u.normalize();
        let v = n.cross(u);
        let start = corners[0];
        let coords: Vec<[f64; 2]> =
            corners.iter().map(|&p| [(p - start).dot(u), (p - start).dot(v)]).collect();
        let lo = [0, 1].map(|a| coords.iter().map(|c| c[a]).fold(f64::INFINITY, f64::min));
        let hi = [0, 1].map(|a| coords.iter().map(|c| c[a]).fold(f64::NEG_INFINITY, f64::max));
        let mut outline: Vec<[f64; 2]> =
            coords.iter().map(|c| [c[0] - lo[0], c[1] - lo[1]]).collect();
        if signed_area(&outline) < 0.0 {
            outline.reverse();
        }
        Some(Self {
            origin: start + u * lo[0] + v * lo[1],
            u,
            v,
            size: [hi[0] - lo[0], hi[1] - lo[1]],
            outline,
        })
    }

    /// The point `s` Å along u and `t` Å along v from the origin.
    pub fn point(&self, [s, t]: [f64; 2]) -> DVec3 {
        self.origin + self.u * s + self.v * t
    }

    /// Where a point lies along u and v, Å, after projecting it onto the
    /// plane.
    pub fn coordinates(&self, p: DVec3) -> [f64; 2] {
        let d = p - self.origin;
        [d.dot(self.u), d.dot(self.v)]
    }

    pub fn normal(&self) -> DVec3 {
        self.u.cross(self.v)
    }

    /// Whether `(s, t)` lies in the polygon, or within `tolerance` Å of it.
    pub fn contains(&self, [s, t]: [f64; 2], tolerance: f64) -> bool {
        let n = self.outline.len();
        (0..n).all(|i| {
            let [ax, ay] = self.outline[i];
            let [bx, by] = self.outline[(i + 1) % n];
            let (ex, ey) = (bx - ax, by - ay);
            let length = (ex * ex + ey * ey).sqrt();
            ex * (t - ay) - ey * (s - ax) >= -tolerance * length
        })
    }

    /// Sample points along each side for points about `spacing` Å apart:
    /// at least 2, at most `max` per side.
    pub fn sample_counts(&self, spacing: f64, max: usize) -> [usize; 2] {
        self.size.map(|l| {
            let n = (l / spacing.max(1e-9)).round();
            if n.is_finite() { (n as usize + 1).clamp(2, max.max(2)) } else { 2 }
        })
    }

    /// Where sample point `(i, j)` of a grid of `counts` points lies along
    /// u and v, Å: the grid's corners are the rectangle's corners.
    pub fn sample_coordinates(&self, counts: [usize; 2], [i, j]: [usize; 2]) -> [f64; 2] {
        [
            self.size[0] * i as f64 / (counts[0].max(2) - 1) as f64,
            self.size[1] * j as f64 / (counts[1].max(2) - 1) as f64,
        ]
    }
}

/// The signed area of a polygon, positive counterclockwise.
fn signed_area(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    0.5 * (0..n)
        .map(|i| {
            let [ax, ay] = points[i];
            let [bx, by] = points[(i + 1) % n];
            ax * by - bx * ay
        })
        .sum::<f64>()
}

/// A segment of a contour line, between two points in grid coordinates
/// (first index, second index).
pub type ContourSegment = [[f32; 2]; 2];

/// Contour lines of `values` at `level` by marching squares, as segments in
/// grid coordinates, for a grid of `dims` values stored first index
/// fastest. Cells with a value that is not finite, or with a corner outside
/// `mask` when one is given, are skipped; saddles are resolved by the mean
/// of the cell's corners.
pub fn contour_segments(
    values: &[f32],
    dims: [usize; 2],
    level: f32,
    mask: Option<&[bool]>,
) -> Vec<ContourSegment> {
    let [nx, ny] = dims;
    assert_eq!(values.len(), nx * ny, "one value per grid point");
    if let Some(mask) = mask {
        assert_eq!(mask.len(), values.len(), "one mask entry per grid point");
    }
    if nx < 2 || ny < 2 || !level.is_finite() {
        return Vec::new();
    }
    (0..ny - 1)
        .into_par_iter()
        .flat_map_iter(|j| {
            let mut row = Vec::new();
            for i in 0..nx - 1 {
                let at = [i + nx * j, i + 1 + nx * j, i + 1 + nx * (j + 1), i + nx * (j + 1)];
                if mask.is_some_and(|m| at.iter().any(|&k| !m[k])) {
                    continue;
                }
                let v = at.map(|k| values[k]);
                if v.iter().any(|x| !x.is_finite()) {
                    continue;
                }
                cell_segments(i as f32, j as f32, v, level, &mut row);
            }
            row
        })
        .collect()
}

/// The segments of one cell whose corners, counterclockwise from (i, j),
/// hold `v`.
fn cell_segments(i: f32, j: f32, v: [f32; 4], level: f32, out: &mut Vec<ContourSegment>) {
    let above = v.map(|x| x >= level);
    let case = above.iter().enumerate().fold(0u8, |c, (k, &a)| c | (u8::from(a) << k));
    if case == 0 || case == 15 {
        return;
    }
    // Corner positions, counterclockwise: (i, j), (i+1, j), (i+1, j+1), (i, j+1).
    let corner = [[i, j], [i + 1.0, j], [i + 1.0, j + 1.0], [i, j + 1.0]];
    // Edge e runs from corner e to corner e + 1: bottom, right, top, left.
    let crossing = |e: usize| -> [f32; 2] {
        let (a, b) = (e, (e + 1) % 4);
        let t = ((level - v[a]) / (v[b] - v[a])).clamp(0.0, 1.0);
        [
            corner[a][0] + t * (corner[b][0] - corner[a][0]),
            corner[a][1] + t * (corner[b][1] - corner[a][1]),
        ]
    };
    let crossed: Vec<usize> = (0..4).filter(|&e| above[e] != above[(e + 1) % 4]).collect();
    if crossed.len() == 2 {
        out.push([crossing(crossed[0]), crossing(crossed[1])]);
        return;
    }
    // A saddle: corners 0 and 2 on one side, 1 and 3 on the other. Where
    // the mean lies decides which pair joins through the middle; the
    // segments cut off the corners of the other pair.
    let center_above = v.iter().sum::<f32>() / 4.0 >= level;
    let cut_odd = center_above == above[0];
    let (first, second) = if cut_odd {
        // Cut off corners 1 (edges 0, 1) and 3 (edges 2, 3).
        ([0, 1], [2, 3])
    } else {
        // Cut off corners 0 (edges 3, 0) and 2 (edges 1, 2).
        ([3, 0], [1, 2])
    };
    out.push([crossing(first[0]), crossing(first[1])]);
    out.push([crossing(second[0]), crossing(second[1])]);
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    fn cubic(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    #[test]
    fn planes_through_three_atoms_meet_the_box() {
        let lattice = cubic(4.0);
        // Three corners of the cube's top face: the plane z = 4 Å.
        let points =
            [DVec3::new(0.0, 0.0, 4.0), DVec3::new(4.0, 0.0, 4.0), DVec3::new(0.0, 4.0, 4.0)];
        let plane = FractionalPlane::through(&lattice, points).unwrap();
        assert!((plane.normal(&lattice) - DVec3::Z).length() < 1e-12);
        assert_eq!(plane.polygon(&lattice, [0.0; 3], [1.0; 3]).len(), 4);
        // A diagonal plane through three face centres of the cube.
        let points =
            [DVec3::new(2.0, 2.0, 0.0), DVec3::new(2.0, 0.0, 2.0), DVec3::new(0.0, 2.0, 2.0)];
        let plane = FractionalPlane::through(&lattice, points).unwrap();
        let polygon = plane.polygon(&lattice, [0.0; 3], [1.0; 3]);
        assert_eq!(polygon.len(), 3);
        for p in points {
            assert!((plane.h.dot(lattice.to_fractional(p)) - plane.offset).abs() < 1e-12);
        }
        // On one line: no plane.
        let line = [DVec3::ZERO, DVec3::X, DVec3::X * 2.0];
        assert!(FractionalPlane::through(&lattice, line).is_none());
        assert!(FractionalPlane::through(&lattice, [DVec3::ZERO; 3]).is_none());
    }

    #[test]
    fn maps_are_laid_out_along_short_lattice_directions() {
        let lattice = cubic(4.0);
        let dir = |hkl| in_plane_direction(&lattice, hkl).normalize();
        assert!((dir([0, 0, 1]) - DVec3::X).length() < 1e-12);
        assert!((dir([1, 0, 0]) - DVec3::Y).length() < 1e-12);
        let d = dir([1, 1, 0]);
        assert!((d - DVec3::new(-1.0, 1.0, 0.0).normalize()).length() < 1e-12, "{d}");
        let d = dir([1, 1, 1]);
        assert!(d.dot(DVec3::ONE).abs() < 1e-12, "{d}");
        assert!((d.length() - 1.0).abs() < 1e-12);
        for hkl in [[1, 2, 3], [2, -1, 5], [0, 1, 1]] {
            let normal = fractional_normal(&lattice, DVec3::from_array(hkl.map(f64::from)));
            assert!(in_plane_direction(&lattice, hkl).dot(normal).abs() < 1e-9, "{hkl:?}");
        }
    }

    #[test]
    fn frames_hold_the_polygon() {
        let lattice = cubic(4.0);
        let plane = FractionalPlane::lattice([0, 0, 1], 0.5);
        let corners = plane.polygon(&lattice, [0.0; 3], [2.0, 1.0, 1.0]);
        let frame = SliceFrame::new(&corners, plane.normal(&lattice), DVec3::X).unwrap();
        // A, b and the normal c make a right-handed map: a right, b up.
        assert!((frame.u - DVec3::X).length() < 1e-12);
        assert!((frame.v - DVec3::Y).length() < 1e-12);
        assert!((frame.normal() - DVec3::Z).length() < 1e-12);
        assert!((frame.size[0] - 8.0).abs() < 1e-9 && (frame.size[1] - 4.0).abs() < 1e-9);
        assert!((frame.origin - DVec3::new(0.0, 0.0, 2.0)).length() < 1e-9);
        assert!(signed_area(&frame.outline) > 0.0);
        assert!(frame.contains([4.0, 2.0], 0.0));
        assert!(frame.contains([8.0, 4.0], 1e-9));
        assert!(!frame.contains([8.1, 2.0], 1e-3));
        assert_eq!(frame.coordinates(DVec3::new(3.0, 1.0, 7.0)), [3.0, 1.0]);
        assert_eq!(frame.point([3.0, 1.0]), DVec3::new(3.0, 1.0, 2.0));
        assert_eq!(frame.sample_counts(0.5, 1000), [17, 9]);
        assert_eq!(frame.sample_counts(0.001, 100), [100, 100]);
        assert_eq!(frame.sample_coordinates([17, 9], [16, 8]), [8.0, 4.0]);
        // The (1 1 1) triangle: a rectangle around it, a triangle inside.
        let plane = FractionalPlane::lattice([1, 1, 1], 1.0);
        let corners = plane.polygon(&lattice, [0.0; 3], [1.0; 3]);
        let direction = in_plane_direction(&lattice, [1, 1, 1]);
        let frame = SliceFrame::new(&corners, plane.normal(&lattice), direction).unwrap();
        let side = 4.0 * 2f64.sqrt();
        assert!((frame.size[0] - side).abs() < 1e-9, "{:?}", frame.size);
        assert!((frame.size[1] - side * 3f64.sqrt() / 2.0).abs() < 1e-9);
        let inside =
            frame.outline.iter().fold([0.0, 0.0], |c, p| [c[0] + p[0] / 3.0, c[1] + p[1] / 3.0]);
        assert!(frame.contains(inside, 0.0));
        assert!(!frame.contains([0.0, 0.0], 1e-6) || !frame.contains(frame.size, 1e-6));
        assert!(
            SliceFrame::new(&corners, plane.normal(&lattice), plane.normal(&lattice)).is_none()
        );
    }

    #[test]
    fn contours_of_a_cone_are_circles() {
        let n = 101;
        let center = 50.0f32;
        let values: Vec<f32> = (0..n * n)
            .map(|k| {
                let (i, j) = ((k % n) as f32, (k / n) as f32);
                ((i - center).powi(2) + (j - center).powi(2)).sqrt()
            })
            .collect();
        let segments = contour_segments(&values, [n, n], 30.0, None);
        assert!(segments.len() > 100);
        let mut length = 0.0;
        for [a, b] in &segments {
            for p in [a, b] {
                let r = ((p[0] - center).powi(2) + (p[1] - center).powi(2)).sqrt();
                assert!((r - 30.0).abs() < 0.1, "{r}");
            }
            length += ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        }
        let circumference = 2.0 * std::f32::consts::PI * 30.0;
        assert!((length - circumference).abs() < 0.01 * circumference, "{length}");
        // Nothing beyond the values, nothing where the mask is off.
        assert!(contour_segments(&values, [n, n], 1000.0, None).is_empty());
        let mask = vec![false; n * n];
        assert!(contour_segments(&values, [n, n], 30.0, Some(&mask)).is_empty());
        let mut holes = values.clone();
        holes.iter_mut().for_each(|v| *v = f32::NAN);
        assert!(contour_segments(&holes, [n, n], 30.0, None).is_empty());
    }

    #[test]
    fn saddles_follow_the_mean() {
        // High corners 0 and 2, low 1 and 3.
        let mut out = Vec::new();
        cell_segments(0.0, 0.0, [1.0, 0.0, 1.0, 0.0], 0.4, &mut out);
        // Mean 0.5 is above 0.4: the high corners join, the low ones are cut off.
        assert_eq!(out.len(), 2);
        let cuts_corner = |s: &ContourSegment, c: [f32; 2]| {
            s.iter().all(|p| (p[0] - c[0]).abs() <= 1.0 && (p[1] - c[1]).abs() <= 1.0)
                && s.iter().any(|p| p[0] == c[0])
                && s.iter().any(|p| p[1] == c[1])
        };
        assert!(out.iter().any(|s| cuts_corner(s, [1.0, 0.0])));
        assert!(out.iter().any(|s| cuts_corner(s, [0.0, 1.0])));
        out.clear();
        cell_segments(0.0, 0.0, [1.0, 0.0, 1.0, 0.0], 0.6, &mut out);
        assert!(out.iter().any(|s| cuts_corner(s, [0.0, 0.0])));
        assert!(out.iter().any(|s| cuts_corner(s, [1.0, 1.0])));
    }
}
