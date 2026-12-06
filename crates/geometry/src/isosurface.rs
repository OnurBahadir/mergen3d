//! Isosurfaces of volumetric data by marching cubes.
//!
//! The case table is built here rather than copied: on each face of a
//! cell, the edges where the values cross the level are joined in pairs
//! (on a face with two inside corners diagonally apart, so that the inside
//! corners stay apart), the segments are linked into loops and each loop is
//! fanned into triangles. A face's pairs depend only on its own four
//! corners, so neighbouring cells agree on it and the surface has no
//! cracks. The GPU (`mergen3d-render`) uses the same table; this module is
//! its reference and computes surfaces for export.

use std::ops::Range;
use std::sync::OnceLock;

use glam::{DVec3, Mat3, Vec3};
use mergen3d_core::Volume;
use rayon::prelude::*;

/// Corner `c` of a cell is at (c & 1, c >> 1 & 1, c >> 2 & 1).
pub const CORNERS: [[u8; 3]; 8] =
    [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];

/// The twelve edges of a cell as pairs of corners, the first nearer the
/// origin: four along x, four along y, four along z.
pub const EDGES: [[u8; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

/// The six faces, each as its corners counter-clockwise seen from outside.
const FACES: [[u8; 4]; 6] =
    [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];

/// Triangles of each of the 256 cases. A case has bit `c` set when corner
/// `c` is inside (its value above the level); its triangles are edge
/// indices, three each, from `edges[offsets[case]..offsets[case + 1]]`, and
/// face out of the inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseTable {
    pub offsets: [u16; 257],
    pub edges: Vec<u8>,
}

impl CaseTable {
    /// The triangles' edges of `case`, three per triangle.
    pub fn triangles(&self, case: usize) -> &[u8] {
        &self.edges[usize::from(self.offsets[case])..usize::from(self.offsets[case + 1])]
    }

    /// Offsets then edges, one word each, as the GPU reads the table.
    pub fn words(&self) -> Vec<u32> {
        let offsets = self.offsets.iter().map(|&o| u32::from(o) + 257);
        offsets.chain(self.edges.iter().map(|&e| u32::from(e))).collect()
    }
}

/// The table, built once.
pub fn case_table() -> &'static CaseTable {
    static TABLE: OnceLock<CaseTable> = OnceLock::new();
    TABLE.get_or_init(build_table)
}

fn edge_between(a: u8, b: u8) -> u8 {
    let (a, b) = (a.min(b), a.max(b));
    EDGES.iter().position(|&e| e == [a, b]).expect("corners share an edge") as u8
}

fn build_table() -> CaseTable {
    let mut offsets = [0u16; 257];
    let mut edges = Vec::new();
    for case in 0..256usize {
        let inside = |c: u8| case >> c & 1 == 1;
        // Directed segments, from where the face is entered to where it is
        // left, walking each face counter-clockwise from outside.
        let mut segments: Vec<(u8, u8)> = Vec::new();
        for face in FACES {
            // (edge, entering) in walking order.
            let crossings: Vec<(u8, bool)> = (0..4)
                .filter_map(|k| {
                    let (a, b) = (face[k], face[(k + 1) % 4]);
                    (inside(a) != inside(b)).then(|| (edge_between(a, b), inside(b)))
                })
                .collect();
            // Each entry pairs with the next exit: with four crossings this
            // cuts off each inside corner by itself.
            for (i, &(edge, entering)) in crossings.iter().enumerate() {
                if entering {
                    let (exit, _) = crossings[(i + 1) % crossings.len()];
                    segments.push((edge, exit));
                }
            }
        }
        let mut used = vec![false; segments.len()];
        while let Some(first) = used.iter().position(|u| !u) {
            let mut ring = Vec::new();
            let mut at = first;
            loop {
                used[at] = true;
                ring.push(segments[at].0);
                let next = segments[at].1;
                match segments.iter().position(|s| s.0 == next) {
                    Some(n) if n == first => break,
                    Some(n) if !used[n] => at = n,
                    _ => unreachable!("case {case}: segments do not close"),
                }
            }
            for i in 1..ring.len() - 1 {
                edges.extend([ring[0], ring[i], ring[i + 1]]);
            }
        }
        offsets[case + 1] = edges.len() as u16;
    }
    CaseTable { offsets, edges }
}

/// Triangles of an isosurface, three vertices each, in Å.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IsoMesh {
    pub positions: Vec<Vec3>,
    /// Unit normals out of the inside, from the field's gradient.
    pub normals: Vec<Vec3>,
}

impl IsoMesh {
    pub fn triangle_count(&self) -> usize {
        self.positions.len() / 3
    }

    /// Total area, Å².
    pub fn area(&self) -> f64 {
        self.positions
            .par_chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(Vec3::as_dvec3);
                0.5 * (b - a).cross(c - a).length()
            })
            .sum()
    }
}

/// Cells of `volume` (by their lowest corner) inside the fractional box
/// `lo`–`hi`: for a periodic grid, every cell touching the box, beyond the
/// grid as well; otherwise every cell of the grid.
pub fn cells_in_box(volume: &Volume, lo: DVec3, hi: DVec3) -> [Range<i64>; 3] {
    let [lo, hi] = [lo.to_array(), hi.to_array()];
    std::array::from_fn(|a| {
        let n = volume.dims[a] as i64;
        if volume.periodic {
            let scale = n as f64;
            // A little slack, so a box ending on a grid plane needs no
            // extra layer of cells.
            let first = (lo[a] * scale + 1e-6).floor() as i64;
            let last = (hi[a] * scale - 1e-6).ceil() as i64;
            first..last.max(first + 1)
        } else {
            0..(n - 1).max(0)
        }
    })
}

/// The isosurface of field `field` at `level` over `cells`; with `negate`,
/// of the field's negative at `level` (the negative lobe of a signed field
/// at −`level`). Cells beyond a periodic grid wrap; a non-periodic grid
/// keeps to its own cells.
pub fn isosurface(
    volume: &Volume,
    field: usize,
    level: f32,
    negate: bool,
    cells: [Range<i64>; 3],
) -> IsoMesh {
    let table = case_table();
    let values = &volume.fields[field].values;
    let [nx, ny, nz] = volume.dims.map(|n| n as i64);
    let n = [nx, ny, nz];
    let cells: [Range<i64>; 3] = std::array::from_fn(|a| clip(&cells[a], n[a], volume.periodic));
    let sign = if negate { -1.0 } else { 1.0 };
    let value = |p: [i64; 3]| -> f32 {
        let [i, j, k] = if volume.periodic {
            [p[0].rem_euclid(nx), p[1].rem_euclid(ny), p[2].rem_euclid(nz)]
        } else {
            [p[0].clamp(0, nx - 1), p[1].clamp(0, ny - 1), p[2].clamp(0, nz - 1)]
        };
        sign * values[(i + nx * (j + ny * k)) as usize]
    };
    let steps = volume.steps();
    let to_world = Mat3::from_cols_array_2d(&steps.map(|s| s.as_vec3().to_array()));
    let origin = volume.origin.as_vec3();
    // Gradients transform with the inverse transpose.
    let normal_matrix = to_world.inverse().transpose();
    let gradient = |p: [i64; 3]| -> Vec3 {
        let d = |a: usize| {
            let (mut lo, mut hi) = (p, p);
            lo[a] -= 1;
            hi[a] += 1;
            0.5 * (value(hi) - value(lo))
        };
        Vec3::new(d(0), d(1), d(2))
    };

    let slabs: Vec<IsoMesh> = cells[2]
        .clone()
        .into_par_iter()
        .map(|k| {
            let mut mesh = IsoMesh::default();
            for j in cells[1].clone() {
                for i in cells[0].clone() {
                    let corner = |c: usize| {
                        let o = CORNERS[c];
                        [i + i64::from(o[0]), j + i64::from(o[1]), k + i64::from(o[2])]
                    };
                    let v: [f32; 8] = std::array::from_fn(|c| value(corner(c)));
                    let case = (0..8).fold(0usize, |m, c| m | usize::from(v[c] > level) << c);
                    let triangles = table.triangles(case);
                    if triangles.is_empty() {
                        continue;
                    }
                    let g: [Vec3; 8] = std::array::from_fn(|c| gradient(corner(c)));
                    for &edge in triangles {
                        let [a, b] = EDGES[usize::from(edge)].map(usize::from);
                        let t = (level - v[a]) / (v[b] - v[a]);
                        let pa = Vec3::from_array(CORNERS[a].map(f32::from));
                        let pb = Vec3::from_array(CORNERS[b].map(f32::from));
                        let local = pa + t * (pb - pa);
                        let grid = Vec3::new(i as f32, j as f32, k as f32) + local;
                        mesh.positions.push(origin + to_world * grid);
                        let n = normal_matrix * g[a].lerp(g[b], t);
                        mesh.normals.push(-n.normalize_or_zero());
                    }
                }
            }
            mesh
        })
        .collect();
    let mut mesh = IsoMesh::default();
    for slab in slabs {
        mesh.positions.extend(slab.positions);
        mesh.normals.extend(slab.normals);
    }
    mesh
}

/// A non-periodic grid's cells end one short of its points.
fn clip(range: &Range<i64>, n: i64, periodic: bool) -> Range<i64> {
    if periodic { range.clone() } else { range.start.max(0)..range.end.min(n - 1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::{Field, Quantity};
    use std::collections::HashMap;

    #[test]
    fn the_table_cuts_off_corners_and_mirrors_itself() {
        let table = case_table();
        assert!(table.triangles(0).is_empty() && table.triangles(255).is_empty());
        // One corner inside: one triangle around it.
        for c in 0..8 {
            let t = table.triangles(1 << c);
            assert_eq!(t.len(), 3);
            assert!(t.iter().all(|&e| EDGES[usize::from(e)].contains(&(c as u8))));
        }
        let most = (0..256).map(|c| table.triangles(c).len() / 3).max().unwrap();
        eprintln!("at most {most} triangles a cell, {} edges in all", table.edges.len());
        assert!(most <= 6);
        // Every case's triangles use exactly its crossing edges.
        for case in 0..256usize {
            let crossing: Vec<u8> = (0..12u8)
                .filter(|&e| {
                    let [a, b] = EDGES[usize::from(e)];
                    (case >> a & 1) != (case >> b & 1)
                })
                .collect();
            let mut used: Vec<u8> = table.triangles(case).to_vec();
            used.sort_unstable();
            used.dedup();
            assert_eq!(used, crossing, "case {case}");
        }
        let words = table.words();
        assert_eq!(words.len(), 257 + table.edges.len());
        assert_eq!(words[256] as usize, 257 + table.edges.len());
    }

    fn grid(dims: [usize; 3], edges: [DVec3; 3], f: impl Fn(DVec3) -> f32) -> Volume {
        let mut values = Vec::with_capacity(dims[0] * dims[1] * dims[2]);
        for k in 0..dims[2] {
            for j in 0..dims[1] {
                for i in 0..dims[0] {
                    let frac = DVec3::new(
                        i as f64 / dims[0] as f64,
                        j as f64 / dims[1] as f64,
                        k as f64 / dims[2] as f64,
                    );
                    values.push(f(frac));
                }
            }
        }
        let field = Field { name: "test".into(), values };
        Volume::new(Quantity::Other, dims, DVec3::ZERO, edges, true, vec![field]).unwrap()
    }

    /// Every directed edge, except those `rim` accepts, is matched by its
    /// reverse: the surface is closed and consistently oriented.
    fn assert_closed(mesh: &IsoMesh, rim: impl Fn(Vec3, Vec3) -> bool) {
        let key = |p: Vec3| p.to_array().map(f32::to_bits);
        let mut open: HashMap<([u32; 3], [u32; 3]), i32> = HashMap::new();
        for t in mesh.positions.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                if rim(a, b) {
                    continue;
                }
                let (a, b) = (key(a), key(b));
                if a == b {
                    continue;
                }
                if a < b {
                    *open.entry((a, b)).or_default() += 1;
                } else {
                    *open.entry((b, a)).or_default() -= 1;
                }
            }
        }
        let unmatched = open.values().filter(|&&n| n != 0).count();
        assert_eq!(unmatched, 0, "{unmatched} edges without a reverse twin");
    }

    #[test]
    fn spheres_are_closed_outward_and_the_right_size() {
        let a = 10.0;
        let edges = [DVec3::X * a, DVec3::Y * a, DVec3::Z * a];
        let r = 3.0;
        let volume =
            grid([40, 40, 40], edges, |f| (r - (f - DVec3::splat(0.5)).length() * a) as f32);
        let all = cells_in_box(&volume, DVec3::ZERO, DVec3::ONE);
        assert_eq!(all, [0..40, 0..40, 0..40]);
        let mesh = isosurface(&volume, 0, 0.0, false, all);
        assert_closed(&mesh, |_, _| false);
        let area = mesh.area();
        let exact = 4.0 * std::f64::consts::PI * r * r;
        assert!((area - exact).abs() < 0.02 * exact, "{area} vs {exact}");
        let center = Vec3::splat(5.0);
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            assert!(((*p - center).length() - 3.0).abs() < 0.05);
            assert!(n.dot((*p - center).normalize()) > 0.99, "{n} at {p}");
            // The triangle's winding agrees with the normal.
        }
        for t in mesh.positions.chunks(3) {
            let face = (t[1] - t[0]).cross(t[2] - t[0]);
            assert!(face.dot((t[0] - center).normalize()) >= 0.0);
        }
        // The negated field gives the same sphere, facing the other way (cut
        // a little differently where the grid is ambiguous).
        let inverted =
            isosurface(&volume, 0, 0.0, true, cells_in_box(&volume, DVec3::ZERO, DVec3::ONE));
        assert_closed(&inverted, |_, _| false);
        assert!((inverted.area() - area).abs() < 0.005 * area);
        assert!(
            inverted.normals.iter().zip(&inverted.positions).all(|(n, p)| n.dot(*p - center) < 0.0)
        );
    }

    #[test]
    fn noise_gives_closed_surfaces_across_periodic_images() {
        // A smooth periodic field with many saddles, on a grid of 0.5 Å
        // steps, so points on the faces of the box are exact.
        let tau = std::f64::consts::TAU;
        let wave = |f: DVec3| {
            ((tau * f.x).sin() * (tau * 2.0 * f.y).cos()
                + (tau * (f.z + f.x)).cos() * 0.7
                + (tau * 3.0 * f.y).sin() * (tau * f.z).sin() * 0.5) as f32
        };
        let size = Vec3::new(6.5, 5.5, 4.5);
        let edges = [DVec3::X * 6.5, DVec3::Y * 5.5, DVec3::Z * 4.5];
        let volume = grid([13, 11, 9], edges, wave);
        // Edges along a face of the box are where the surface is cut open.
        let rim = |a: Vec3, b: Vec3| {
            (0..3).any(|k| (a[k] == 0.0 && b[k] == 0.0) || (a[k] == size[k] && b[k] == size[k]))
        };
        let skewed =
            [DVec3::new(6.0, 0.0, 0.0), DVec3::new(1.5, 5.0, 0.0), DVec3::new(-1.0, 0.5, 7.0)];
        let skewed = grid([13, 11, 9], skewed, wave);
        for level in [-0.6f32, 0.0, 0.31, 0.9] {
            let cells = cells_in_box(&volume, DVec3::ZERO, DVec3::ONE);
            let mesh = isosurface(&volume, 0, level, false, cells);
            assert!(mesh.triangle_count() > 0);
            assert_closed(&mesh, rim);
            // Two images along a: twice the triangles, in any cell.
            let one = isosurface(&skewed, 0, level, false, [0..13, 0..11, 0..9]);
            let double = isosurface(&skewed, 0, level, false, [-13..13, 0..11, 0..9]);
            assert_eq!(double.triangle_count(), 2 * one.triangle_count());
        }
    }

    #[test]
    fn boxes_select_cells() {
        let edges = [DVec3::X * 4.0, DVec3::Y * 4.0, DVec3::Z * 4.0];
        let volume = grid([10, 10, 10], edges, |_| 0.0);
        assert_eq!(
            cells_in_box(&volume, DVec3::splat(-0.5), DVec3::new(1.5, 1.0, 0.25)),
            [-5..15, -5..10, -5..3]
        );
        let mut molecule = volume.clone();
        molecule.periodic = false;
        assert_eq!(
            cells_in_box(&molecule, DVec3::splat(-1.0), DVec3::splat(2.0)),
            [0..9, 0..9, 0..9]
        );
        // Flat fields have no surface.
        assert_eq!(isosurface(&volume, 0, 0.5, false, [0..10, 0..10, 0..10]).triangle_count(), 0);
    }
}
