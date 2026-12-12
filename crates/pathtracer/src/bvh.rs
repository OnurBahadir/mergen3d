//! A bounding volume hierarchy over a scene's primitives.
//!
//! It is built on the CPU by binned SAH: each range is split where the
//! surface area heuristic says rays will test fewest boxes and primitives,
//! among 16 planes per axis. Large ranges near the root are binned, and
//! their halves built, in parallel. Nodes are laid out for the GPU: each
//! holds the boxes of both its children, so a ray reads one node per step
//! and goes to the nearer child first.

use glam::Vec3;
use rayon::prelude::*;

/// An axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl GpuNode {
    /// A root without children: nothing to hit.
    pub(crate) fn empty() -> Self {
        Self::new(Aabb::EMPTY, NO_CHILD, Aabb::EMPTY, NO_CHILD)
    }
}

impl Default for Aabb {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Aabb {
    /// Contains nothing; the union with any box is that box.
    pub const EMPTY: Self =
        Self { min: Vec3::splat(f32::INFINITY), max: Vec3::splat(f32::NEG_INFINITY) };

    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    /// The box around a sphere.
    pub fn around(center: Vec3, radius: f32) -> Self {
        Self { min: center - radius, max: center + radius }
    }

    pub fn of_points(points: impl IntoIterator<Item = Vec3>) -> Self {
        points.into_iter().fold(Self::EMPTY, Self::grow)
    }

    pub fn union(self, other: Self) -> Self {
        Self { min: self.min.min(other.min), max: self.max.max(other.max) }
    }

    pub fn grow(self, p: Vec3) -> Self {
        Self { min: self.min.min(p), max: self.max.max(p) }
    }

    /// Wider by `margin` on every side.
    pub fn padded(self, margin: f32) -> Self {
        Self { min: self.min - margin, max: self.max + margin }
    }

    pub fn is_empty(self) -> bool {
        self.min.cmpgt(self.max).any()
    }

    pub fn center(self) -> Vec3 {
        0.5 * (self.min + self.max)
    }

    pub fn contains(self, other: Self) -> bool {
        other.is_empty() || (self.min.cmple(other.min).all() && self.max.cmpge(other.max).all())
    }

    /// Half the surface area: the heuristic only compares areas.
    pub fn half_area(self) -> f32 {
        if self.is_empty() {
            return 0.0;
        }
        let d = self.max - self.min;
        d.x * d.y + d.y * d.z + d.z * d.x
    }

    /// Where a ray enters and leaves the box, if it does within `t_max`.
    /// `inv_dir` is 1 / direction, per axis.
    pub fn hit(self, origin: Vec3, inv_dir: Vec3, t_max: f32) -> Option<f32> {
        let t0 = (self.min - origin) * inv_dir;
        let t1 = (self.max - origin) * inv_dir;
        let near = t0.min(t1).max_element().max(0.0);
        let far = t0.max(t1).min_element().min(t_max);
        (near <= far).then_some(near)
    }
}

/// A node as the GPU reads it: the boxes of both children and what each
/// is (another node, a leaf of primitives, or nothing): 64 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuNode {
    pub left_min: [f32; 3],
    pub left: u32,
    pub left_max: [f32; 3],
    pub right: u32,
    pub right_min: [f32; 3],
    pad0: u32,
    pub right_max: [f32; 3],
    pad1: u32,
}

const _: () = assert!(size_of::<GpuNode>() == 64);

/// A child that is a leaf: its primitives are `order[first..first + count]`.
pub const LEAF: u32 = 1 << 31;
/// A child that holds nothing (the second child of a root that is a leaf).
pub const NO_CHILD: u32 = u32::MAX;
const FIRST_BITS: u32 = 28;
const FIRST_MASK: u32 = (1 << FIRST_BITS) - 1;
/// Most primitives a leaf can hold.
pub const MAX_LEAF: usize = 8;
/// Most primitives a hierarchy can hold.
pub const MAX_PRIMITIVES: usize = FIRST_MASK as usize - MAX_LEAF;

/// Primitives a leaf gets when splitting it would not pay.
const LEAF_SIZE: usize = 4;
const BINS: usize = 16;
/// Cost of testing a node's boxes, against 1 for a primitive.
const TRAVERSAL_COST: f32 = 1.0;
/// Ranges larger than this are binned and built in parallel.
const PARALLEL: usize = 32 * 1024;
/// Below this depth ranges are halved by count, so the GPU's stack of
/// nodes to visit never overflows.
const MEDIAN_DEPTH: u32 = 36;

fn leaf(first: usize, count: usize) -> u32 {
    debug_assert!((1..=MAX_LEAF).contains(&count) && first <= MAX_PRIMITIVES);
    LEAF | ((count as u32 - 1) << FIRST_BITS) | first as u32
}

/// The primitives of a leaf child: first in the order, and how many.
pub fn leaf_range(child: u32) -> (usize, usize) {
    ((child & FIRST_MASK) as usize, ((child >> FIRST_BITS) & 7) as usize + 1)
}

impl GpuNode {
    fn new(left_box: Aabb, left: u32, right_box: Aabb, right: u32) -> Self {
        Self {
            left_min: left_box.min.to_array(),
            left,
            left_max: left_box.max.to_array(),
            right,
            right_min: right_box.min.to_array(),
            pad0: 0,
            right_max: right_box.max.to_array(),
            pad1: 0,
        }
    }

    /// The same node in an array where its subtree starts `offset` later.
    fn moved(mut self, offset: u32) -> Self {
        for child in [&mut self.left, &mut self.right] {
            if *child & LEAF == 0 {
                *child += offset;
            }
        }
        self
    }

    pub fn left_box(&self) -> Aabb {
        Aabb::new(Vec3::from(self.left_min), Vec3::from(self.left_max))
    }

    pub fn right_box(&self) -> Aabb {
        Aabb::new(Vec3::from(self.right_min), Vec3::from(self.right_max))
    }
}

/// A hierarchy: node 0 is the root; leaves name primitives by their place
/// in `order`, which holds the indices of the boxes it was built from.
#[derive(Clone, Debug, Default)]
pub struct Bvh {
    pub nodes: Vec<GpuNode>,
    pub order: Vec<u32>,
    /// Nodes on the longest path from the root to a leaf.
    pub depth: u32,
}

/// Builds a hierarchy over the primitives inside `boxes` (which must not be
/// empty boxes).
pub fn build(boxes: &[Aabb]) -> Bvh {
    assert!(boxes.len() <= MAX_PRIMITIVES, "{} primitives are too many", boxes.len());
    let centers: Vec<Vec3> = boxes.par_iter().map(|b| b.center()).collect();
    let mut order: Vec<u32> = (0..boxes.len() as u32).collect();
    let builder = Builder { boxes, centers: &centers };
    let built = if boxes.is_empty() {
        Built::Leaf { child: NO_CHILD, bounds: Aabb::EMPTY }
    } else {
        builder.parallel(&mut order, 0, 0)
    };
    let mut nodes = Vec::new();
    let (root, bounds, height) = place(built, &mut nodes);
    if nodes.is_empty() {
        nodes.push(GpuNode::new(bounds, root, Aabb::EMPTY, NO_CHILD));
    }
    Bvh { nodes, order, depth: height.max(1) }
}

/// A subtree as built: near the root a tree of its own, below that a
/// block of nodes built in one go.
enum Built {
    Leaf { child: u32, bounds: Aabb },
    Inner { bounds: Aabb, children: Box<(Built, Built)> },
    Block { bounds: Aabb, root: u32, nodes: Vec<GpuNode>, height: u32 },
}

/// Puts a subtree's nodes into `nodes`; returns what its parent calls it,
/// its box and how many nodes deep it is.
fn place(built: Built, nodes: &mut Vec<GpuNode>) -> (u32, Aabb, u32) {
    match built {
        Built::Leaf { child, bounds } => (child, bounds, 0),
        Built::Block { bounds, root, nodes: block, height } => {
            let offset = nodes.len() as u32;
            nodes.extend(block.into_iter().map(|node| node.moved(offset)));
            (root + offset, bounds, height)
        }
        Built::Inner { bounds, children } => {
            let at = nodes.len();
            nodes.push(GpuNode::default());
            let (left, right) = *children;
            let (left, left_box, left_height) = place(left, nodes);
            let (right, right_box, right_height) = place(right, nodes);
            nodes[at] = GpuNode::new(left_box, left, right_box, right);
            (at as u32, bounds, 1 + left_height.max(right_height))
        }
    }
}

#[derive(Clone, Copy)]
struct Bin {
    count: u32,
    bounds: Aabb,
}

const NO_BIN: Bin = Bin { count: 0, bounds: Aabb::EMPTY };

type Bins = [[Bin; BINS]; 3];

fn merge_bins(mut a: Bins, b: Bins) -> Bins {
    for (axis_a, axis_b) in a.iter_mut().zip(&b) {
        for (x, y) in axis_a.iter_mut().zip(axis_b) {
            x.count += y.count;
            x.bounds = x.bounds.union(y.bounds);
        }
    }
    a
}

struct Builder<'a> {
    boxes: &'a [Aabb],
    centers: &'a [Vec3],
}

impl Builder<'_> {
    /// Builds the subtree of `indices`, whose first sits at `start` in the
    /// order; large halves are built in parallel.
    fn parallel(&self, indices: &mut [u32], start: usize, depth: u32) -> Built {
        if indices.len() <= PARALLEL {
            let mut nodes = Vec::with_capacity(indices.len() / 2);
            let (root, bounds, height) = self.sequential(indices, start, depth, &mut nodes);
            return if root & LEAF != 0 {
                Built::Leaf { child: root, bounds }
            } else {
                Built::Block { bounds, root, nodes, height }
            };
        }
        let (bounds, centers) = indices
            .par_chunks(16 * 1024)
            .map(|chunk| self.bounds(chunk))
            .reduce(|| (Aabb::EMPTY, Aabb::EMPTY), |a, b| (a.0.union(b.0), a.1.union(b.1)));
        let mid = self.split(indices, bounds, centers, depth, true).unwrap_or(indices.len() / 2);
        let (left, right) = indices.split_at_mut(mid);
        let (left, right) = rayon::join(
            || self.parallel(left, start, depth + 1),
            || self.parallel(right, start + mid, depth + 1),
        );
        Built::Inner { bounds, children: Box::new((left, right)) }
    }

    /// Builds the subtree of `indices` into `nodes`; returns its root (a
    /// node there or a leaf), box and height.
    fn sequential(
        &self,
        indices: &mut [u32],
        start: usize,
        depth: u32,
        nodes: &mut Vec<GpuNode>,
    ) -> (u32, Aabb, u32) {
        let (bounds, centers) = self.bounds(indices);
        let Some(mid) = self.split(indices, bounds, centers, depth, false) else {
            return (leaf(start, indices.len()), bounds, 0);
        };
        let at = nodes.len();
        nodes.push(GpuNode::default());
        let (left, right) = indices.split_at_mut(mid);
        let (left, left_box, left_height) = self.sequential(left, start, depth + 1, nodes);
        let (right, right_box, right_height) =
            self.sequential(right, start + mid, depth + 1, nodes);
        nodes[at] = GpuNode::new(left_box, left, right_box, right);
        (at as u32, bounds, 1 + left_height.max(right_height))
    }

    /// The box around the primitives, and the box around their centers.
    fn bounds(&self, indices: &[u32]) -> (Aabb, Aabb) {
        indices.iter().fold((Aabb::EMPTY, Aabb::EMPTY), |(b, c), &i| {
            (b.union(self.boxes[i as usize]), c.grow(self.centers[i as usize]))
        })
    }

    fn bins(&self, indices: &[u32], origin: Vec3, scale: Vec3) -> Bins {
        let mut bins = [[NO_BIN; BINS]; 3];
        for &i in indices {
            let at = bin_of(self.centers[i as usize], origin, scale);
            let b = self.boxes[i as usize];
            for axis in 0..3 {
                let bin = &mut bins[axis][at[axis]];
                bin.count += 1;
                bin.bounds = bin.bounds.union(b);
            }
        }
        bins
    }

    /// Reorders `indices` into two parts and returns the size of the first,
    /// or `None` when they make a leaf.
    fn split(
        &self,
        indices: &mut [u32],
        bounds: Aabb,
        centers: Aabb,
        depth: u32,
        parallel: bool,
    ) -> Option<usize> {
        let n = indices.len();
        if n <= LEAF_SIZE {
            return None;
        }
        let extent = centers.max - centers.min;
        let axis = longest_axis(extent);
        if extent[axis] <= 0.0 {
            // Every center at one point: no plane separates them.
            return (n > MAX_LEAF).then(|| self.halve(indices, axis));
        }
        if depth >= MEDIAN_DEPTH {
            return Some(self.halve(indices, axis));
        }
        let scale = Vec3::select(extent.cmpgt(Vec3::ZERO), BINS as f32 / extent, Vec3::ZERO);
        let bins = if parallel {
            indices
                .par_chunks(16 * 1024)
                .map(|chunk| self.bins(chunk, centers.min, scale))
                .reduce(|| [[NO_BIN; BINS]; 3], merge_bins)
        } else {
            self.bins(indices, centers.min, scale)
        };

        let mut best = (f32::INFINITY, 0, 0);
        for (axis, bins) in bins.iter().enumerate() {
            if extent[axis] <= 0.0 {
                continue;
            }
            // Areas and counts left of each plane, swept from the left.
            let mut left = [(0.0f32, 0u32); BINS - 1];
            let mut acc = NO_BIN;
            for (plane, bin) in bins[..BINS - 1].iter().enumerate() {
                acc.count += bin.count;
                acc.bounds = acc.bounds.union(bin.bounds);
                left[plane] = (acc.bounds.half_area(), acc.count);
            }
            let mut acc = NO_BIN;
            for plane in (0..BINS - 1).rev() {
                let bin = bins[plane + 1];
                acc.count += bin.count;
                acc.bounds = acc.bounds.union(bin.bounds);
                let (area, count) = left[plane];
                if count == 0 || acc.count == 0 {
                    continue;
                }
                let cost = area * count as f32 + acc.bounds.half_area() * acc.count as f32;
                if cost < best.0 {
                    best = (cost, axis, plane);
                }
            }
        }
        let (cost, axis, plane) = best;
        let area = bounds.half_area().max(f32::MIN_POSITIVE);
        if n <= MAX_LEAF && TRAVERSAL_COST + cost / area >= n as f32 {
            return None;
        }
        if !cost.is_finite() {
            return Some(self.halve(indices, longest_axis(extent)));
        }
        let mid = partition(indices, |i| {
            bin_of(self.centers[i as usize], centers.min, scale)[axis] <= plane
        });
        if mid == 0 || mid == n {
            return Some(self.halve(indices, axis));
        }
        Some(mid)
    }

    /// Splits at the median center along `axis`.
    fn halve(&self, indices: &mut [u32], axis: usize) -> usize {
        let mid = indices.len() / 2;
        let key = |i: &u32| self.centers[*i as usize][axis];
        indices.select_nth_unstable_by(mid, |a, b| key(a).total_cmp(&key(b)));
        mid
    }
}

fn longest_axis(extent: Vec3) -> usize {
    if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    }
}

fn bin_of(center: Vec3, origin: Vec3, scale: Vec3) -> [usize; 3] {
    let at = (center - origin) * scale;
    [at.x, at.y, at.z].map(|v| (v.max(0.0) as usize).min(BINS - 1))
}

/// Moves the indices `first` holds for to the front; returns how many.
fn partition(indices: &mut [u32], first: impl Fn(u32) -> bool) -> usize {
    let mut at = 0;
    for i in 0..indices.len() {
        if first(indices[i]) {
            indices.swap(at, i);
            at += 1;
        }
    }
    at
}

impl Bvh {
    /// The nearest hit along a ray, traversed as the GPU does it:
    /// `hit(primitive, t_max)` gives the distance to primitive `primitive`
    /// (an index into the boxes) if it is hit before `t_max`.
    pub fn closest(
        &self,
        origin: Vec3,
        dir: Vec3,
        mut hit: impl FnMut(u32, f32) -> Option<f32>,
    ) -> Option<(u32, f32)> {
        let inv = dir.recip();
        let mut best: Option<(u32, f32)> = None;
        let mut stack = Vec::with_capacity(64);
        let mut node = Some(0u32);
        while let Some(at) = node.take().or_else(|| stack.pop()) {
            let n = self.nodes[at as usize];
            let t_max = best.map_or(f32::INFINITY, |b| b.1);
            let mut inner = Vec::with_capacity(2);
            for (child, bounds) in [(n.left, n.left_box()), (n.right, n.right_box())] {
                if child == NO_CHILD {
                    continue;
                }
                let t_max = best.map_or(t_max, |b| b.1);
                let Some(near) = bounds.hit(origin, inv, t_max) else { continue };
                if child & LEAF != 0 {
                    let (first, count) = leaf_range(child);
                    for &primitive in &self.order[first..first + count] {
                        let t_max = best.map_or(f32::INFINITY, |b| b.1);
                        if let Some(t) = hit(primitive, t_max).filter(|&t| t < t_max) {
                            best = Some((primitive, t));
                        }
                    }
                } else {
                    inner.push((child, near));
                }
            }
            inner.sort_by(|a, b| a.1.total_cmp(&b.1));
            if let Some(&(far, _)) = inner.get(1) {
                stack.push(far);
            }
            node = inner.first().map(|&(near, _)| near);
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator, so the tests need no crate.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }

        fn vec(&mut self) -> Vec3 {
            Vec3::new(self.next(), self.next(), self.next())
        }
    }

    fn hit_sphere(origin: Vec3, dir: Vec3, center: Vec3, radius: f32) -> Option<f32> {
        let oc = origin - center;
        let b = oc.dot(dir);
        let c = oc.length_squared() - radius * radius;
        let h = b * b - c;
        if h < 0.0 {
            return None;
        }
        let t = -b - h.sqrt();
        (t >= 0.0).then_some(t)
    }

    fn check_structure(bvh: &Bvh, boxes: &[Aabb]) {
        // Each primitive once, and every box inside its parent's.
        let mut seen = vec![0u32; boxes.len()];
        let mut stack = vec![(0u32, Aabb::new(Vec3::splat(-1e30), Vec3::splat(1e30)))];
        while let Some((at, outer)) = stack.pop() {
            let n = bvh.nodes[at as usize];
            for (child, bounds) in [(n.left, n.left_box()), (n.right, n.right_box())] {
                if child == NO_CHILD {
                    continue;
                }
                assert!(outer.contains(bounds));
                if child & LEAF != 0 {
                    let (first, count) = leaf_range(child);
                    for &p in &bvh.order[first..first + count] {
                        seen[p as usize] += 1;
                        assert!(bounds.padded(1e-5).contains(boxes[p as usize]));
                    }
                } else {
                    stack.push((child, bounds));
                }
            }
        }
        assert!(seen.iter().all(|&s| s == 1));
    }

    fn spheres(count: usize, seed: u64) -> (Vec<Vec3>, Vec<f32>, Vec<Aabb>) {
        let mut rng = Lcg(seed);
        let centers: Vec<Vec3> = (0..count).map(|_| rng.vec() * 40.0).collect();
        let radii: Vec<f32> = (0..count).map(|_| 0.2 + rng.next()).collect();
        let boxes = centers.iter().zip(&radii).map(|(&c, &r)| Aabb::around(c, r)).collect();
        (centers, radii, boxes)
    }

    #[test]
    fn closest_hits_match_brute_force() {
        for (count, seed) in [(1, 1), (3, 2), (37, 3), (2_000, 4), (70_000, 5)] {
            let (centers, radii, boxes) = spheres(count, seed);
            let bvh = build(&boxes);
            check_structure(&bvh, &boxes);
            let mut rng = Lcg(seed + 100);
            for _ in 0..300 {
                let origin = rng.vec() * 60.0 - 10.0;
                let dir = (rng.vec() - 0.5).normalize();
                let sphere =
                    |i: u32| hit_sphere(origin, dir, centers[i as usize], radii[i as usize]);
                let brute = (0..count as u32)
                    .filter_map(|i| sphere(i).map(|t| (i, t)))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let found = bvh.closest(origin, dir, |i, _| sphere(i));
                assert_eq!(found.map(|f| f.1), brute.map(|b| b.1), "{count} spheres");
            }
        }
    }

    /// `cargo test --release -p mergen3d-pathtracer -- --ignored --nocapture`
    #[test]
    #[ignore = "a timing: 4.7 million boxes, the size of a million atoms and their bonds"]
    fn time_a_large_build() {
        let side = 109;
        let mut boxes = Vec::new();
        let mut rng = Lcg(9);
        for i in 0..side * side * side {
            let p =
                Vec3::new((i % side) as f32, (i / side % side) as f32, (i / side / side) as f32);
            let p = p * 3.9 + rng.vec() * 0.2;
            boxes.push(Aabb::around(p, 0.7));
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                let q = p + axis * 1.95;
                boxes.push(Aabb::of_points([p, q]).padded(0.12));
            }
        }
        let boxes = &boxes[..4_700_000];
        let started = std::time::Instant::now();
        let bvh = build(boxes);
        println!(
            "{} boxes: {} nodes, depth {}, in {:.0} ms",
            boxes.len(),
            bvh.nodes.len(),
            bvh.depth,
            started.elapsed().as_secs_f64() * 1e3
        );
    }

    #[test]
    fn degenerate_scenes_still_build() {
        // All at one point: leaves of at most eight, halved by count.
        let boxes = vec![Aabb::around(Vec3::ONE, 0.5); 1000];
        let bvh = build(&boxes);
        check_structure(&bvh, &boxes);
        assert!(bvh.depth <= 64);
        let empty = build(&[]);
        assert_eq!(empty.nodes.len(), 1);
        assert_eq!(empty.nodes[0].left, NO_CHILD);
        assert!(empty.closest(Vec3::ZERO, Vec3::X, |_, _| Some(1.0)).is_none());
    }

    #[test]
    fn a_lattice_makes_a_shallow_tree() {
        let boxes: Vec<Aabb> = (0..40 * 40 * 40)
            .map(|i| {
                let p = Vec3::new((i % 40) as f32, (i / 40 % 40) as f32, (i / 1600) as f32);
                Aabb::around(p * 2.0, 0.6)
            })
            .collect();
        let bvh = build(&boxes);
        check_structure(&bvh, &boxes);
        // 64,000 boxes in leaves of up to 8: about log2(64000 / 4) ≈ 14 levels.
        assert!(bvh.depth <= 24, "depth {}", bvh.depth);
    }
}
