//! Surfaces: slabs cut from a crystal along a lattice plane (hkl).
//!
//! A slab starts from the oriented unit cell: a cell of the same lattice
//! whose first two vectors lie in the plane and whose third climbs one
//! interplanar spacing d. Its atoms fall into planes (heights along the
//! normal within [`PLANE_TOLERANCE`]); a cut in the gap below any plane is
//! a termination, and cuts that give the same sequence of planes are one.
//! The slab is n of those cells stacked from the cut and turned so that a′
//! lies along x and the normal along z, with vacuum above. It is in P1,
//! its sites groups of their atoms, and per-atom columns come along.

use std::collections::BTreeMap;

use glam::DVec3;

use crate::build::{self, BuildError, FREE_AXES};
use crate::cell::{self, CellChange, MAX_ATOMS};
use crate::edit::{Edit, ReplaceContents};
use crate::element::Element;
use crate::lattice::Lattice;
use crate::structure::{Atoms, Column, ColumnData, Structure, format_formula, hill_sort};

/// Atoms closer than this (Å) along the normal are one plane.
pub const PLANE_TOLERANCE: f64 = 0.1;

/// Largest Miller index accepted.
pub const MAX_INDEX: i32 = 99;

/// Two planes or spacings that differ by less than this (Å) are the same
/// when terminations are compared.
const SAME_SPACING: f64 = 0.05;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SurfaceError {
    #[error("write the plane as three indices h k l (or four, h k i l)")]
    Unreadable,
    #[error("the indices are all zero")]
    Zero,
    #[error("in the four-index form i must be −(h + k): ({h} {k} {i} {l})")]
    FourIndex { h: i32, k: i32, i: i32, l: i32 },
    #[error("Miller indices above {MAX_INDEX} are not supported")]
    TooLarge,
    #[error("there is no termination {0}")]
    NoTermination(usize),
    #[error(transparent)]
    Build(#[from] BuildError),
}

/// Miller indices from text: `1 1 0`, `1,1,0`, `(1 -1 0)`, the compact
/// `1-10` (one digit per index), or four indices `h k i l` for hexagonal
/// cells (`1 0 -1 0`, `10-10`), where i = −(h + k) is checked and dropped.
pub fn parse_miller(text: &str) -> Result<[i32; 3], SurfaceError> {
    let text = text.trim().replace('−', "-");
    let text = text.trim_start_matches(['(', '[', '{']).trim_end_matches([')', ']', '}']);
    let tokens: Vec<&str> =
        text.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).collect();
    let numbers: Vec<i32> = match tokens[..] {
        [one] if one.chars().filter(char::is_ascii_digit).count() >= 3 => compact(one)?,
        _ => tokens
            .iter()
            .map(|t| t.parse::<i32>().map_err(|_| SurfaceError::Unreadable))
            .collect::<Result<_, _>>()?,
    };
    let hkl = match numbers[..] {
        [h, k, l] => [h, k, l],
        [h, k, i, l] if i == -(h + k) => [h, k, l],
        [h, k, i, l] => return Err(SurfaceError::FourIndex { h, k, i, l }),
        _ => return Err(SurfaceError::Unreadable),
    };
    if hkl.iter().any(|v| v.abs() > MAX_INDEX) {
        return Err(SurfaceError::TooLarge);
    }
    if hkl == [0; 3] {
        return Err(SurfaceError::Zero);
    }
    Ok(hkl)
}

/// `1-10` → 1, −1, 0: one digit per index, a minus sign before a digit.
fn compact(token: &str) -> Result<Vec<i32>, SurfaceError> {
    let mut out = Vec::new();
    let mut negative = false;
    for c in token.chars() {
        match c {
            '-' if !negative => negative = true,
            '0'..='9' => {
                let digit = c as i32 - '0' as i32;
                out.push(if negative { -digit } else { digit });
                negative = false;
            }
            _ => return Err(SurfaceError::Unreadable),
        }
    }
    if negative { Err(SurfaceError::Unreadable) } else { Ok(out) }
}

/// Miller indices as text: `(110)`, `(1-10)`, or `(1 12 0)` when an index
/// has more than one digit.
pub fn miller_text(hkl: [i32; 3]) -> String {
    let sep = if hkl.iter().all(|v| v.abs() < 10) { "" } else { " " };
    format!("({})", hkl.map(|v| v.to_string()).join(sep))
}

/// The indices divided by their greatest common divisor.
pub fn reduced_indices(hkl: [i32; 3]) -> Result<[i32; 3], SurfaceError> {
    if hkl == [0; 3] {
        return Err(SurfaceError::Zero);
    }
    if hkl.iter().any(|v| v.abs() > MAX_INDEX) {
        return Err(SurfaceError::TooLarge);
    }
    let g = hkl.iter().fold(0, |g, &v| gcd(g, i64::from(v))) as i32;
    Ok(hkl.map(|v| v / g))
}

fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// g = gcd(a, b) ≥ 0 with x, y such that a·x + b·y = g.
fn bezout(a: i64, b: i64) -> (i64, i64, i64) {
    let (mut r0, mut r1) = (a, b);
    let (mut x0, mut x1) = (1, 0);
    let (mut y0, mut y1) = (0, 1);
    while r1 != 0 {
        let q = r0.div_euclid(r1);
        (r0, r1) = (r1, r0 - q * r1);
        (x0, x1) = (x1, x0 - q * x1);
        (y0, y1) = (y1, y0 - q * y1);
    }
    if r0 < 0 { (-r0, -x0, -y0) } else { (r0, x0, y0) }
}

/// The oriented unit cell of a plane (hkl).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orientation {
    /// The indices, divided by their common factor.
    pub hkl: [i32; 3],
    /// Rows a′, b′, c′ in terms of the old a, b, c; a′ and b′ lie in the
    /// plane, c′ climbs one spacing. The determinant is ±1, so the cell
    /// holds as many atoms as the old one.
    pub matrix: [[i32; 3]; 3],
    /// Unit normal (Cartesian, in the crystal's frame) on the side the
    /// plane faces: the direction of the reciprocal vector h a* + k b* + l c*.
    pub normal: DVec3,
    /// Interplanar spacing d (Å): how far c′ climbs along the normal.
    pub spacing: f64,
}

impl Orientation {
    /// The cell's vectors a′, b′, c′ (Cartesian, crystal frame).
    pub fn vectors(&self, lattice: &Lattice) -> [DVec3; 3] {
        self.matrix.map(|row| lattice.to_cartesian(DVec3::from_array(row.map(f64::from))))
    }
}

/// The oriented unit cell of (hkl) in `lattice`: a′ and b′ are the
/// shortest in-plane basis (Lagrange-reduced, γ ≥ 90°), c′ as close to the
/// normal as whole in-plane steps allow, and the set right-handed.
pub fn orient(lattice: &Lattice, hkl: [i32; 3]) -> Result<Orientation, SurfaceError> {
    let hkl = reduced_indices(hkl)?;
    let [h, k, l] = hkl.map(i64::from);
    type V = [i64; 3];
    let (mut u, mut v, mut w): (V, V, V);
    if h == 0 && k == 0 {
        // l = ±1 once reduced.
        (u, v, w) = ([1, 0, 0], [0, 1, 0], [0, 0, l]);
    } else {
        // h·u = h·v = 0 and h·w = 1; the determinant works out to 1.
        let (g, p, q) = bezout(h, k);
        let (_, r, s) = bezout(g, l);
        u = [k / g, -h / g, 0];
        v = [p * l, q * l, -g];
        w = [p * r, q * r, s];
    }
    let cart = |m: V| lattice.to_cartesian(DVec3::new(m[0] as f64, m[1] as f64, m[2] as f64));
    let step = |a: V, b: V, m: i64| -> V { [a[0] - m * b[0], a[1] - m * b[1], a[2] - m * b[2]] };
    // Lagrange (Gauss) reduction of the in-plane basis.
    for _ in 0..10_000 {
        if cart(v).length_squared() < cart(u).length_squared() {
            std::mem::swap(&mut u, &mut v);
        }
        let (cu, cv) = (cart(u), cart(v));
        let m = (cu.dot(cv) / cu.length_squared()).round();
        let next = step(v, u, m as i64);
        // Stop once a step no longer shortens v (ties at |u·v| = |u|²/2
        // would swing back and forth).
        if m == 0.0 || cart(next).length_squared() >= cv.length_squared() * (1.0 - 1e-12) {
            break;
        }
        v = next;
    }
    let (cu, cv) = (cart(u), cart(v));
    if cu.dot(cv) > 1e-9 * cu.length() * cv.length() {
        u = u.map(|x| -x);
    }
    if cart(u).cross(cart(v)).dot(cart(w)) < 0.0 {
        std::mem::swap(&mut u, &mut v);
    }
    let (cu, cv, cw) = (cart(u), cart(v), cart(w));
    let normal = cu.cross(cv).normalize();
    let spacing = cw.dot(normal);
    // Bring c′ as close to the normal as whole steps along a′ and b′ allow.
    let (alpha, beta) = in_plane(cu, cv, cw - normal * spacing);
    let mut best = (f64::INFINITY, 0, 0);
    for a in [alpha.floor(), alpha.ceil()] {
        for b in [beta.floor(), beta.ceil()] {
            let length = (cw - a * cu - b * cv).length_squared();
            if length < best.0 - 1e-12 {
                best = (length, a as i64, b as i64);
            }
        }
    }
    w = step(step(w, u, best.1), v, best.2);
    let to_i32 = |m: V| m.map(|x| x as i32);
    Ok(Orientation { hkl, matrix: [to_i32(u), to_i32(v), to_i32(w)], normal, spacing })
}

/// Coefficients (α, β) of an in-plane vector `p` = α u + β v.
fn in_plane(u: DVec3, v: DVec3, p: DVec3) -> (f64, f64) {
    let (uu, uv, vv) = (u.dot(u), u.dot(v), v.dot(v));
    let det = uu * vv - uv * uv;
    let (pu, pv) = (p.dot(u), p.dot(v));
    ((pu * vv - pv * uv) / det, (pv * uu - pu * uv) / det)
}

/// A plane of atoms in the oriented unit cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Plane {
    /// Mean height (Å) above the cell's floor; planes come in order of
    /// height, the first just above the widest gap, so the last may lie
    /// above d.
    pub height: f64,
    /// Lowest and highest atom (Å, same scale as `height`).
    pub low: f64,
    pub high: f64,
    /// Occupancy-weighted atoms per element, Hill order.
    pub composition: Vec<(Element, f64)>,
}

impl Plane {
    pub fn formula(&self) -> String {
        format_formula(&self.composition, "")
    }
}

/// A distinct way to cut the crystal along the plane.
#[derive(Clone, Debug, PartialEq)]
pub struct Termination {
    /// Height (Å) of the cut in the oriented unit cell, in [0, d).
    pub cut: f64,
    /// The plane just above the cut: the slab's bottom face.
    pub first: usize,
    /// Formulas of the bottom and top planes of a slab of whole cells.
    pub bottom: String,
    pub top: String,
    /// Whether those two faces differ (a slab of whole cells may be polar).
    pub faces_differ: bool,
}

impl Termination {
    /// `"O | O"`: the top face over the bottom one.
    pub fn label(&self) -> String {
        format!("{} | {}", self.top, self.bottom)
    }
}

/// A crystal analysed for cutting along (hkl): the oriented unit cell, its
/// planes and the distinct terminations.
#[derive(Clone, Debug)]
pub struct SurfaceCut {
    pub orientation: Orientation,
    /// The oriented unit cell, in the crystal's frame (P1, columns kept).
    pub unit: Structure,
    pub planes: Vec<Plane>,
    pub terminations: Vec<Termination>,
    /// Height (Å, in [0, d)) and plane of each atom of `unit`.
    heights: Vec<f64>,
    plane_of: Vec<usize>,
}

/// How thick a slab is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thickness {
    /// Whole oriented unit cells (each one spacing d thick).
    Layers(u32),
    /// At least this many Å of cells (n · d ≥ the value).
    Angstrom(f64),
}

/// What slab to make from a [`SurfaceCut`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlabSpec {
    pub thickness: Thickness,
    /// Empty space (Å) between the top face and the periodic image of the
    /// bottom one; never less than the bulk spacing there, so 0 continues
    /// the crystal.
    pub vacuum: f64,
    /// Index into [`SurfaceCut::terminations`].
    pub termination: usize,
    /// Trim planes off the top until it matches the bottom face.
    pub same_faces: bool,
    /// Slab at the bottom of the cell (vacuum above) instead of centred.
    pub at_bottom: bool,
    /// Copies along a′ and b′.
    pub repeat: [u32; 2],
    /// Fix every atom of this many bottom layers (selective dynamics).
    pub fix_bottom: u32,
}

impl Default for SlabSpec {
    fn default() -> Self {
        Self {
            thickness: Thickness::Layers(4),
            vacuum: 15.0,
            termination: 0,
            same_faces: false,
            at_bottom: false,
            repeat: [1, 1],
            fix_bottom: 0,
        }
    }
}

/// A slab and what it is like.
#[derive(Clone, Debug)]
pub struct Slab {
    pub structure: Structure,
    /// Oriented unit cells stacked.
    pub layers: u32,
    /// Atomic planes in the slab (per in-plane copy).
    pub planes: usize,
    /// Planes trimmed off the top to match the faces.
    pub trimmed: usize,
    /// From the lowest to the highest atom (Å).
    pub thickness: f64,
    /// Empty space between the faces across the cell boundary (Å).
    pub vacuum: f64,
    /// Area of the cell's a–b face (Å²).
    pub area: f64,
    /// Formulas of the bottom and top planes.
    pub bottom: String,
    pub top: String,
    /// Whether the composition is the bulk's.
    pub stoichiometric: bool,
    /// Dipole along the normal (e·Å per cell), when every atom has an
    /// oxidation state.
    pub dipole: Option<f64>,
    /// Atoms fixed in the bottom layers.
    pub fixed: usize,
}

impl Slab {
    /// Whether the two faces differ.
    pub fn faces_differ(&self) -> bool {
        self.top != self.bottom
    }
}

/// Analyses `structure` for cutting along `hkl` (indices of its current
/// cell).
pub fn cut(structure: &Structure, hkl: [i32; 3]) -> Result<SurfaceCut, SurfaceError> {
    let lattice = structure.lattice.ok_or(BuildError::NotCrystal)?;
    if structure.atoms.is_empty() {
        return Err(BuildError::Nothing.into());
    }
    let orientation = orient(&lattice, hkl)?;
    let unit = cell::changed(structure, &CellChange::integral(orientation.matrix))?;
    let frame = unit.lattice.expect("a crystal");
    let d = orientation.spacing;
    let heights: Vec<f64> = unit
        .atoms
        .positions()
        .iter()
        .map(|&p| {
            let f = frame.to_fractional(p).z.rem_euclid(1.0);
            if f >= 1.0 - 1e-12 { 0.0 } else { f * d }
        })
        .collect();
    let (planes, plane_of) = find_planes(&heights, d, &unit.atoms);
    let terminations = terminations(&planes, d);
    Ok(SurfaceCut { orientation, unit, planes, terminations, heights, plane_of })
}

/// Clusters atoms by height into planes, walking up from the widest gap.
fn find_planes(heights: &[f64], d: f64, atoms: &Atoms) -> (Vec<Plane>, Vec<usize>) {
    let n = heights.len();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| heights[a].total_cmp(&heights[b]));
    let mut start = 0;
    let mut widest = f64::NEG_INFINITY;
    for i in 0..n {
        let next = if i + 1 < n { heights[order[i + 1]] } else { heights[order[0]] + d };
        let gap = next - heights[order[i]];
        if gap > widest {
            widest = gap;
            start = (i + 1) % n;
        }
    }
    let mut planes = Vec::new();
    let mut plane_of = vec![0; n];
    let mut members: Vec<(usize, f64)> = Vec::new();
    let mut flush = |members: &mut Vec<(usize, f64)>, planes: &mut Vec<Plane>| {
        let mut counts: BTreeMap<Element, f64> = BTreeMap::new();
        for &(atom, _) in members.iter() {
            *counts.entry(atoms.elements()[atom]).or_default() +=
                f64::from(atoms.occupancies()[atom]);
            plane_of[atom] = planes.len();
        }
        let mut composition: Vec<(Element, f64)> = counts.into_iter().collect();
        hill_sort(&mut composition);
        let sum: f64 = members.iter().map(|m| m.1).sum();
        planes.push(Plane {
            height: sum / members.len() as f64,
            low: members[0].1,
            high: members[members.len() - 1].1,
            composition,
        });
        members.clear();
    };
    for step in 0..n {
        let atom = order[(start + step) % n];
        let z = if start + step >= n { heights[atom] + d } else { heights[atom] };
        if members.last().is_some_and(|&(_, last)| z - last > PLANE_TOLERANCE) {
            flush(&mut members, &mut planes);
        }
        members.push((atom, z));
    }
    flush(&mut members, &mut planes);
    (planes, plane_of)
}

/// One termination per distinct cut: the cut below plane i lies midway in
/// the gap under it; two cuts are the same when the planes above them
/// repeat with the same compositions and spacings.
fn terminations(planes: &[Plane], d: f64) -> Vec<Termination> {
    let count = planes.len();
    // Plane i's composition and the spacing up to the next one.
    let spacing = |i: usize| {
        if i + 1 < count {
            planes[i + 1].height - planes[i].height
        } else {
            planes[0].height + d - planes[i].height
        }
    };
    let same = |a: usize, b: usize| {
        (0..count).all(|step| {
            let (i, j) = ((a + step) % count, (b + step) % count);
            same_composition(&planes[i].composition, &planes[j].composition)
                && (spacing(i) - spacing(j)).abs() < SAME_SPACING
        })
    };
    let mut kept: Vec<usize> = Vec::new();
    for i in 0..count {
        if kept.iter().all(|&j| !same(i, j)) {
            kept.push(i);
        }
    }
    kept.into_iter()
        .map(|i| {
            let below = (i + count - 1) % count;
            let under = if i == 0 { planes[below].high - d } else { planes[below].high };
            let cut = (0.5 * (under + planes[i].low)).rem_euclid(d);
            let faces_differ =
                !same_composition(&planes[i].composition, &planes[below].composition);
            Termination {
                cut: if cut >= d - 1e-12 { 0.0 } else { cut },
                first: i,
                bottom: planes[i].formula(),
                top: planes[below].formula(),
                faces_differ,
            }
        })
        .collect()
}

fn same_composition(a: &[(Element, f64)], b: &[(Element, f64)]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.0 == y.0 && (x.1 - y.1).abs() < 1e-6)
}

impl SurfaceCut {
    /// Oriented unit cells needed for `thickness`.
    pub fn layers_for(&self, thickness: Thickness) -> u32 {
        match thickness {
            Thickness::Layers(n) => n.max(1),
            Thickness::Angstrom(t) => {
                let n = (t / self.orientation.spacing - 1e-9).ceil();
                if n.is_finite() { n.clamp(1.0, 1e6) as u32 } else { 1 }
            }
        }
    }

    /// The part of the crystal a slab takes (origin and edges a, b, c,
    /// Cartesian in the crystal's frame), before it is turned and trimmed.
    pub fn outline(&self, spec: &SlabSpec) -> [DVec3; 4] {
        let lattice = self.unit.lattice.expect("a crystal");
        let [u, v, w] = lattice.vectors();
        let cut = self.terminations.get(spec.termination).map_or(0.0, |t| t.cut);
        let layers = f64::from(self.layers_for(spec.thickness));
        let [ra, rb] = spec.repeat.map(|r| f64::from(r.max(1)));
        [w * (cut / self.orientation.spacing), u * ra, v * rb, w * layers]
    }

    /// Atoms a slab would hold.
    pub fn atom_count(&self, spec: &SlabSpec) -> usize {
        let [ra, rb] = spec.repeat.map(|r| r.max(1) as usize);
        self.unit.atoms.len() * self.layers_for(spec.thickness) as usize * ra * rb
    }

    /// Builds the slab `spec` describes.
    pub fn slab(&self, spec: &SlabSpec) -> Result<Slab, SurfaceError> {
        let termination = self
            .terminations
            .get(spec.termination)
            .ok_or(SurfaceError::NoTermination(spec.termination))?;
        let expected = self.atom_count(spec);
        if expected > MAX_ATOMS {
            return Err(BuildError::TooMany(expected).into());
        }
        let d = self.orientation.spacing;
        let layers = self.layers_for(spec.thickness);
        let [ra, rb] = spec.repeat.map(|r| r.max(1));
        let count = self.planes.len();
        let first = termination.first;
        let cut = termination.cut;
        let total = layers as usize * count;
        // Planes off the top until it matches the bottom face.
        let mut trimmed = 0;
        if spec.same_faces {
            let bottom = &self.planes[first].composition;
            trimmed = (0..count.min(total))
                .find(|&t| {
                    let top = (first + 2 * count - 1 - t) % count;
                    same_composition(&self.planes[top].composition, bottom)
                })
                .unwrap_or(0);
        }
        let kept_planes = total - trimmed;
        // Heights of a plane's lowest and highest atoms above the cut.
        let rank_of = |plane: usize| (plane + count - first) % count;
        let low_above = |plane: usize| (self.planes[plane].low - cut).rem_euclid(d);
        let high_above =
            |plane: usize| low_above(plane) + self.planes[plane].high - self.planes[plane].low;

        let frame = self.unit.lattice.expect("a crystal");
        let [cu, cv, cw] = frame.vectors();
        let normal = self.orientation.normal;
        let (alpha, beta) = in_plane(cu, cv, cw - normal * d);
        // Turned frame: a′ along x, the normal along z.
        let e1 = cu.normalize();
        let e2 = normal.cross(e1);
        let a_vec = DVec3::new(cu.length(), 0.0, 0.0);
        let b_vec = DVec3::new(cv.dot(e1), cv.dot(e2), 0.0);

        // (OUC atom, layer, height above the cut, in-plane fractions).
        struct Placed {
            atom: usize,
            layer: u32,
            height: f64,
            fa: f64,
            fb: f64,
        }
        let mut placed = Vec::with_capacity(self.unit.atoms.len() * layers as usize);
        for (atom, &p) in self.unit.atoms.positions().iter().enumerate() {
            let f = frame.to_fractional(p);
            let h = self.heights[atom];
            let rank = rank_of(self.plane_of[atom]);
            // An atom below the cut comes from the cell above.
            let lift = if h < cut { 1.0 } else { 0.0 };
            for layer in 0..layers {
                if layer as usize * count + rank >= kept_planes {
                    continue;
                }
                let g = f.z.rem_euclid(1.0) + lift + f64::from(layer);
                let height = (h - cut).rem_euclid(d) + f64::from(layer) * d;
                placed.push(Placed {
                    atom,
                    layer,
                    height,
                    fa: (f.x + g * alpha).rem_euclid(1.0),
                    fb: (f.y + g * beta).rem_euclid(1.0),
                });
            }
        }
        let (z_min, z_max) =
            placed.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(p.height), hi.max(p.height))
            });
        let thickness = z_max - z_min;
        // The bulk spacing above the top plane and below the bottom one.
        let top_rank = kept_planes - 1;
        let next = (first + top_rank + 1) % count;
        let next_low = low_above(next) + ((top_rank + 1) / count) as f64 * d;
        let gap_above = (next_low - z_max).max(0.0);
        let below = (first + count - 1) % count;
        let gap_below = (z_min - (high_above(below) - d)).max(0.0);
        let room = spec.vacuum.max(gap_above).max(0.0);
        let height = thickness + room;
        let floor = if spec.at_bottom { (0.5 * gap_below).min(0.5 * room) } else { 0.5 * room };
        let offset = floor - z_min;
        let lattice = Lattice::new(
            a_vec * f64::from(ra),
            b_vec * f64::from(rb),
            DVec3::new(0.0, 0.0, height),
        )
        .map_err(|_| BuildError::Singular)?;

        let mut atoms = Atoms::with_capacity(expected);
        let mut rows = Vec::with_capacity(expected);
        let mut layer_of = Vec::with_capacity(expected);
        // Atoms in the order of the cell's atoms (so element blocks stay
        // together), then by layer, then by copy.
        for p in &placed {
            let (element, occupancy, site) = self.unit.atoms.species(p.atom);
            for i in 0..ra {
                for j in 0..rb {
                    let fa = (p.fa + f64::from(i)) / f64::from(ra);
                    let fb = (p.fb + f64::from(j)) / f64::from(rb);
                    let position = lattice.to_cartesian(DVec3::new(fa, fb, 0.0))
                        + DVec3::new(0.0, 0.0, p.height + offset);
                    atoms.push(position, element, occupancy, site);
                    rows.push(Some(p.atom));
                    layer_of.push(p.layer);
                }
            }
        }
        let mut sites = build::prune_sites(&self.unit.sites, &mut atoms);
        // Displacement tensors turn with the frame into the new cell.
        let turn = glam::DMat3::from_cols(e1, e2, normal).transpose();
        for site in &mut sites {
            if let Some(u) = site.u_aniso {
                let cartesian = turn * build::u_cartesian(&frame, u) * turn.transpose();
                site.u_aniso = Some(build::u_in_cell(&lattice, cartesian));
            }
        }
        let mut columns = build::gather_columns(&self.unit.columns, &rows);
        let fixed = layer_of.iter().filter(|&&l| l < spec.fix_bottom).count();
        if fixed > 0 {
            fix_layers(&mut columns, &layer_of, spec.fix_bottom);
        }
        let dipole = dipole(&atoms, &sites, z_min + offset, z_max + offset);
        let stoichiometric = trimmed == 0 || same_ratio(&composition(&atoms), &self.unit);
        let structure = Structure {
            title: self.unit.title.clone(),
            lattice: Some(lattice),
            pbc: [true; 3],
            sites,
            atoms,
            bonds: Vec::new(),
            symmetry: Some(build::p1_symmetry()),
            columns,
            info: self.unit.info.clone(),
        };
        let top_plane = (first + top_rank) % count;
        Ok(Slab {
            structure,
            layers,
            planes: kept_planes,
            trimmed,
            thickness,
            vacuum: room,
            area: a_vec.cross(b_vec).length() * f64::from(ra * rb),
            bottom: self.planes[first].formula(),
            top: self.planes[top_plane].formula(),
            stoichiometric,
            dipole,
            fixed,
        })
    }
}

/// Marks the atoms of layers below `bottom` fixed along x, y and z.
fn fix_layers(columns: &mut Vec<Column>, layer_of: &[u32], bottom: u32) {
    let n = layer_of.len();
    let index = match columns.iter().position(|c| c.name == FREE_AXES) {
        Some(i) => i,
        None => {
            columns.push(Column {
                name: FREE_AXES.into(),
                data: ColumnData::Logical { width: 3, values: vec![true; 3 * n] },
            });
            columns.len() - 1
        }
    };
    if let ColumnData::Logical { width: 3, values } = &mut columns[index].data {
        for (atom, &layer) in layer_of.iter().enumerate() {
            if layer < bottom {
                values[3 * atom..3 * atom + 3].fill(false);
            }
        }
    }
}

/// Occupancy-weighted atoms per element.
fn composition(atoms: &Atoms) -> BTreeMap<Element, f64> {
    let mut counts = BTreeMap::new();
    for (&e, &o) in atoms.elements().iter().zip(atoms.occupancies()) {
        *counts.entry(e).or_insert(0.0) += f64::from(o);
    }
    counts
}

/// Whether `counts` are in the proportions of `bulk`'s composition.
fn same_ratio(counts: &BTreeMap<Element, f64>, bulk: &Structure) -> bool {
    let bulk = composition(&bulk.atoms);
    if bulk.len() != counts.len() || bulk.keys().ne(counts.keys()) {
        return false;
    }
    let (e0, b0) = bulk.iter().next().map(|(e, n)| (*e, *n)).unwrap_or((Element::DUMMY, 1.0));
    let ratio = counts[&e0] / b0;
    bulk.iter().all(|(e, n)| (counts[e] - n * ratio).abs() < 1e-6 * (1.0 + counts[e]))
}

/// Dipole along z (e·Å) about the slab's middle, if every atom's site has
/// an oxidation state.
fn dipole(atoms: &Atoms, sites: &[crate::structure::Site], low: f64, high: f64) -> Option<f64> {
    let middle = 0.5 * (low + high);
    let mut sum = 0.0;
    for (index, &p) in atoms.positions().iter().enumerate() {
        let (_, occupancy, site) = atoms.species(index);
        let charge = f64::from(sites[site as usize].oxidation?);
        sum += charge * f64::from(occupancy) * (p.z - middle);
    }
    Some(sum)
}

/// The edit's name: "Make (110) slab, 4 layers".
pub fn slab_description(hkl: [i32; 3], layers: u32) -> String {
    let unit = if layers == 1 { "layer" } else { "layers" };
    format!("Make {} slab, {layers} {unit}", miller_text(hkl))
}

/// Replaces a crystal with a slab of it (see [`SurfaceCut::slab`]).
pub fn make_slab(
    structure: &Structure,
    hkl: [i32; 3],
    spec: &SlabSpec,
) -> Result<(Box<dyn Edit>, Slab), SurfaceError> {
    let cut = cut(structure, hkl)?;
    let slab = cut.slab(spec)?;
    let description = slab_description(cut.orientation.hkl, slab.layers);
    Ok((Box::new(ReplaceContents::new(description, slab.structure.clone())), slab))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lattice::LatticeParameters;
    use crate::structure::{DeclaredSymmetry, Site};
    use crate::symop::SymOp;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn cubic(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    fn crystal(lattice: Lattice, ops: &[&str], sites: Vec<Site>) -> Structure {
        let ops: Vec<SymOp> = ops.iter().map(|t| SymOp::parse(t).unwrap()).collect();
        let symmetry = DeclaredSymmetry { ops, ..Default::default() };
        Structure::from_asymmetric_unit("test", lattice, sites, symmetry, Default::default())
    }

    /// Rutile TiO₂ (P4₂/mnm), a = 4.594, c = 2.959, x(O) = 0.3053.
    fn rutile() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let ops = [
            "x,y,z",
            "-x,-y,z",
            "-y+1/2,x+1/2,z+1/2",
            "y+1/2,-x+1/2,z+1/2",
            "-x+1/2,y+1/2,-z+1/2",
            "x+1/2,-y+1/2,-z+1/2",
            "y,x,-z",
            "-y,-x,-z",
            "-x,-y,-z",
            "x,y,-z",
            "y+1/2,-x+1/2,-z+1/2",
            "-y+1/2,x+1/2,-z+1/2",
            "x+1/2,-y+1/2,z+1/2",
            "-x+1/2,y+1/2,z+1/2",
            "-y,-x,z",
            "y,x,z",
        ];
        let mut ti = Site::new("Ti1", el("Ti")).at(DVec3::ZERO);
        ti.oxidation = Some(4);
        let mut o = Site::new("O1", el("O")).at(DVec3::new(0.3053, 0.3053, 0.0));
        o.oxidation = Some(-2);
        crystal(lattice, &ops, vec![ti, o])
    }

    fn rock_salt() -> Structure {
        let ops = ["x,y,z", "x,y+1/2,z+1/2", "x+1/2,y,z+1/2", "x+1/2,y+1/2,z"];
        let mut na = Site::new("Na1", el("Na")).at(DVec3::ZERO);
        na.oxidation = Some(1);
        let mut cl = Site::new("Cl1", el("Cl")).at(DVec3::splat(0.5));
        cl.oxidation = Some(-1);
        crystal(cubic(5.64), &ops, vec![na, cl])
    }

    fn copper() -> Structure {
        let ops = ["x,y,z", "x,y+1/2,z+1/2", "x+1/2,y,z+1/2", "x+1/2,y+1/2,z"];
        crystal(cubic(3.615), &ops, vec![Site::new("Cu1", el("Cu")).at(DVec3::ZERO)])
    }

    fn determinant(m: [[i32; 3]; 3]) -> i64 {
        let m = m.map(|r| r.map(i64::from));
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }

    #[test]
    fn miller_indices_are_read_in_every_form() {
        assert_eq!(parse_miller("1 1 0"), Ok([1, 1, 0]));
        assert_eq!(parse_miller("1,-1,0"), Ok([1, -1, 0]));
        assert_eq!(parse_miller("(1 1 1)"), Ok([1, 1, 1]));
        assert_eq!(parse_miller("110"), Ok([1, 1, 0]));
        assert_eq!(parse_miller("1-10"), Ok([1, -1, 0]));
        assert_eq!(parse_miller("10-10"), Ok([1, 0, 0]));
        assert_eq!(parse_miller("1 1 -2 0"), Ok([1, 1, 0]));
        assert_eq!(parse_miller("0 0 0 1"), Ok([0, 0, 1]));
        assert_eq!(parse_miller("1 12 0"), Ok([1, 12, 0]));
        assert_eq!(parse_miller("1 −1 0"), Ok([1, -1, 0]));
        assert_eq!(parse_miller("0 0 0"), Err(SurfaceError::Zero));
        assert!(matches!(parse_miller("1 1 1 1"), Err(SurfaceError::FourIndex { .. })));
        assert_eq!(parse_miller("1 1"), Err(SurfaceError::Unreadable));
        assert_eq!(parse_miller("a b c"), Err(SurfaceError::Unreadable));
        assert_eq!(parse_miller("1 200 0"), Err(SurfaceError::TooLarge));
        assert_eq!(miller_text([1, -1, 0]), "(1-10)");
        assert_eq!(miller_text([1, 12, 0]), "(1 12 0)");
    }

    #[test]
    fn oriented_cells_are_unimodular_and_climb_one_spacing() {
        let lattice = cubic(4.0);
        let cases: [([i32; 3], f64); 6] = [
            ([1, 0, 0], 4.0),
            ([0, 0, 1], 4.0),
            ([1, 1, 0], 4.0 / 2f64.sqrt()),
            ([1, 1, 1], 4.0 / 3f64.sqrt()),
            ([2, 2, 2], 4.0 / 3f64.sqrt()),
            ([3, -1, 2], 4.0 / 14f64.sqrt()),
        ];
        for (hkl, d) in cases {
            let o = orient(&lattice, hkl).unwrap();
            assert_eq!(determinant(o.matrix).abs(), 1, "{hkl:?}");
            assert!((o.spacing - d).abs() < 1e-9, "{hkl:?}: {} vs {d}", o.spacing);
            let [u, v, w] = o.vectors(&lattice);
            assert!(u.dot(o.normal).abs() < 1e-9 && v.dot(o.normal).abs() < 1e-9);
            assert!((w.dot(o.normal) - d).abs() < 1e-9);
            assert!(u.cross(v).dot(w) > 0.0, "right-handed");
            assert!(u.dot(v) <= 1e-9, "γ ≥ 90°");
            // The normal points along h a* + k b* + l c*.
            let g = lattice.reciprocal().to_cartesian(DVec3::from_array(hkl.map(f64::from)));
            assert!((g.normalize() - o.normal).length() < 1e-9);
        }
        // (110) of a cube: in-plane a√2 and a, c′ along the normal.
        let o = orient(&lattice, [1, 1, 0]).unwrap();
        let [u, v, w] = o.vectors(&lattice);
        let mut lengths = [u.length(), v.length()];
        lengths.sort_by(f64::total_cmp);
        assert!((lengths[0] - 4.0).abs() < 1e-9 && (lengths[1] - 4.0 * 2f64.sqrt()).abs() < 1e-9);
        // A simple cubic lattice repeats along [110] only every two planes,
        // so c′ leans by half an in-plane step: as upright as it can be.
        let lean = w - o.normal * o.spacing;
        assert!((lean.length() - 2.0 * 2f64.sqrt()).abs() < 1e-9, "{}", lean.length());
    }

    #[test]
    fn hexagonal_basal_plane_keeps_its_120_degree_cell() {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 3.0,
            b: 3.0,
            c: 5.0,
            alpha: 90.0,
            beta: 90.0,
            gamma: 120.0,
        })
        .unwrap();
        let o = orient(&lattice, parse_miller("0001").unwrap()).unwrap();
        let [u, v, _] = o.vectors(&lattice);
        assert!((u.angle_between(v).to_degrees() - 120.0).abs() < 1e-9);
        assert!((o.spacing - 5.0).abs() < 1e-9);
        // Left-handed cells work too.
        let left = Lattice::new(DVec3::X * 3.0, DVec3::Y * 4.0, DVec3::NEG_Z * 5.0).unwrap();
        let o = orient(&left, [1, 1, 1]).unwrap();
        let [u, v, w] = o.vectors(&left);
        assert!(u.cross(v).dot(w) > 0.0);
    }

    #[test]
    fn rutile_110_has_three_planes_and_three_terminations() {
        let cut = cut(&rutile(), [1, 1, 0]).unwrap();
        assert_eq!(cut.unit.atoms.len(), 6);
        let formulas: Vec<String> = cut.planes.iter().map(Plane::formula).collect();
        assert_eq!(formulas.len(), 3, "{formulas:?}");
        assert_eq!(formulas.iter().filter(|f| *f == "O").count(), 2);
        assert!(formulas.contains(&"O2Ti2".to_string()), "{formulas:?}");
        assert_eq!(cut.terminations.len(), 3);
        let symmetric: Vec<&Termination> =
            cut.terminations.iter().filter(|t| !t.faces_differ).collect();
        assert_eq!(symmetric.len(), 1);
        assert_eq!(symmetric[0].label(), "O | O");
    }

    #[test]
    fn rutile_110_slab_is_turned_centred_and_stoichiometric() {
        let cut = cut(&rutile(), [1, 1, 0]).unwrap();
        let termination = cut.terminations.iter().position(|t| !t.faces_differ).unwrap();
        let spec = SlabSpec { termination, vacuum: 15.0, ..SlabSpec::default() };
        let slab = cut.slab(&spec).unwrap();
        let s = &slab.structure;
        assert_eq!(s.atoms.len(), 24);
        assert_eq!(slab.layers, 4);
        assert_eq!(slab.planes, 12);
        assert!(slab.stoichiometric && !slab.faces_differ());
        assert_eq!(s.symmetry.as_ref().unwrap().number, Some(1));
        let lattice = s.lattice.unwrap();
        let [a, b, c] = lattice.vectors();
        assert!(a.y.abs() < 1e-12 && a.z.abs() < 1e-12, "a′ along x");
        assert!(b.z.abs() < 1e-12 && c.x.abs() < 1e-12 && c.y.abs() < 1e-12, "c along z");
        // In-plane cell of rutile (110): c and a√2.
        let mut lengths = [a.length(), b.length()];
        lengths.sort_by(f64::total_cmp);
        assert!((lengths[0] - 2.959).abs() < 1e-9);
        assert!((lengths[1] - 4.594 * 2f64.sqrt()).abs() < 1e-9);
        // Vacuum: the empty space across the boundary is what was asked for.
        let zs: Vec<f64> = s.atoms.positions().iter().map(|p| p.z).collect();
        let (lo, hi) = zs.iter().fold((f64::MAX, f64::MIN), |(l, h), &z| (l.min(z), h.max(z)));
        assert!((c.z - (hi - lo) - 15.0).abs() < 1e-9);
        assert!(((lo + hi) / 2.0 - c.z / 2.0).abs() < 1e-9, "centred");
        assert!((slab.thickness - (hi - lo)).abs() < 1e-12);
        // Charges cancel and the faces match: no dipole.
        assert!(slab.dipole.unwrap().abs() < 1e-9);
        // Labels stay as groups.
        let labels: Vec<&str> = s.sites.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["Ti1", "O1"]);
        // Interatomic distances are the bulk's: the shortest Ti–O stays.
        let ti_o = shortest(s, el("Ti"), el("O"));
        assert!((ti_o - shortest(&rutile(), el("Ti"), el("O"))).abs() < 1e-9);
    }

    fn shortest(s: &Structure, a: Element, b: Element) -> f64 {
        let lattice = s.lattice.unwrap();
        let mut best = f64::MAX;
        for (i, &p) in s.atoms.positions().iter().enumerate() {
            for (j, &q) in s.atoms.positions().iter().enumerate() {
                if s.atoms.elements()[i] == a && s.atoms.elements()[j] == b {
                    let d = lattice
                        .periodic_distance(lattice.to_fractional(p), lattice.to_fractional(q));
                    best = best.min(d);
                }
            }
        }
        best
    }

    #[test]
    fn zero_vacuum_continues_the_crystal() {
        let cut = cut(&rutile(), [1, 1, 0]).unwrap();
        let spec = SlabSpec { vacuum: 0.0, thickness: Thickness::Layers(3), ..SlabSpec::default() };
        for termination in 0..cut.terminations.len() {
            let slab = cut.slab(&SlabSpec { termination, ..spec }).unwrap();
            let c = slab.structure.lattice.unwrap().c().z;
            assert!((c - 3.0 * cut.orientation.spacing).abs() < 1e-9);
            let s = &slab.structure;
            assert!(
                (shortest(s, el("O"), el("O")) - shortest(&rutile(), el("O"), el("O"))).abs()
                    < 1e-9
            );
        }
    }

    #[test]
    fn rock_salt_111_is_polar_and_same_faces_trims_it() {
        let cut = cut(&rock_salt(), [1, 1, 1]).unwrap();
        assert_eq!(cut.planes.len(), 2);
        assert_eq!(cut.terminations.len(), 2);
        assert!(cut.terminations.iter().all(|t| t.faces_differ));
        let plain =
            cut.slab(&SlabSpec { thickness: Thickness::Layers(3), ..SlabSpec::default() }).unwrap();
        assert!(plain.stoichiometric && plain.faces_differ());
        // Na and Cl planes alternate: a dipole across the slab.
        assert!(plain.dipole.unwrap().abs() > 1.0);
        let spec =
            SlabSpec { thickness: Thickness::Layers(3), same_faces: true, ..SlabSpec::default() };
        let trimmed = cut.slab(&spec).unwrap();
        assert_eq!(trimmed.trimmed, 1);
        assert_eq!(trimmed.planes, 5);
        assert!(!trimmed.faces_differ() && !trimmed.stoichiometric);
        assert_eq!(trimmed.structure.atoms.len(), plain.structure.atoms.len() * 5 / 6);
        // Mirror-symmetric charges: no dipole.
        assert!(trimmed.dipole.unwrap().abs() < 1e-9);
    }

    #[test]
    fn fcc_111_has_one_termination_and_thickness_in_angstrom() {
        let cut = cut(&copper(), [1, 1, 1]).unwrap();
        assert_eq!(cut.terminations.len(), 1);
        let d = cut.orientation.spacing;
        assert_eq!(cut.layers_for(Thickness::Angstrom(10.0)), (10.0 / d).ceil() as u32);
        assert_eq!(cut.layers_for(Thickness::Angstrom(2.0 * d)), 2);
        assert_eq!(cut.layers_for(Thickness::Angstrom(0.0)), 1);
        let slab = cut.slab(&SlabSpec::default()).unwrap();
        assert!(slab.dipole.is_none(), "no oxidation states");
        // Close-packed planes 2.087 Å apart.
        let mut zs: Vec<f64> = slab.structure.atoms.positions().iter().map(|p| p.z).collect();
        zs.sort_by(f64::total_cmp);
        zs.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        assert!((zs[1] - zs[0] - 3.615 / 3f64.sqrt()).abs() < 1e-9);
    }

    #[test]
    fn repeats_columns_and_fixed_layers_come_along() {
        let mut bulk = rutile();
        bulk = build::reduced(&bulk);
        let n = bulk.atoms.len();
        bulk.columns.push(Column {
            name: "forces".into(),
            data: ColumnData::Real { width: 1, values: (0..n).map(|i| i as f64).collect() },
        });
        let cut = cut(&bulk, [1, 1, 0]).unwrap();
        let spec = SlabSpec {
            repeat: [2, 3],
            fix_bottom: 2,
            thickness: Thickness::Layers(4),
            ..SlabSpec::default()
        };
        let slab = cut.slab(&spec).unwrap();
        let s = &slab.structure;
        assert_eq!(s.atoms.len(), 6 * 4 * 6);
        assert_eq!(cut.atom_count(&spec), s.atoms.len());
        assert_eq!(slab.fixed, s.atoms.len() / 2);
        let fixed = (0..s.atoms.len()).filter(|&i| build::fixed_axes(s, i) == [true; 3]).count();
        assert_eq!(fixed, slab.fixed);
        // The fixed atoms are the lowest ones.
        let z_fixed = (0..s.atoms.len())
            .filter(|&i| build::fixed_axes(s, i)[0])
            .map(|i| s.atoms.positions()[i].z)
            .fold(f64::MIN, f64::max);
        let z_free = (0..s.atoms.len())
            .filter(|&i| !build::fixed_axes(s, i)[0])
            .map(|i| s.atoms.positions()[i].z)
            .fold(f64::MAX, f64::min);
        assert!(z_fixed < z_free);
        let forces = s.column("forces").unwrap();
        assert_eq!(forces.data.rows(), s.atoms.len());
        let lattice = s.lattice.unwrap();
        assert!(
            s.atoms
                .positions()
                .iter()
                .map(|&p| lattice.to_fractional(p))
                .all(|f| f.cmpge(DVec3::ZERO).all() && f.cmplt(DVec3::ONE).all())
        );
        assert!((slab.area - lattice.a().cross(lattice.b()).length()).abs() < 1e-9);
    }

    #[test]
    fn at_bottom_puts_the_cut_at_the_floor() {
        let cut = cut(&copper(), [1, 0, 0]).unwrap();
        let spec = SlabSpec { at_bottom: true, ..SlabSpec::default() };
        let slab = cut.slab(&spec).unwrap();
        let lo = slab.structure.atoms.positions().iter().map(|p| p.z).fold(f64::MAX, f64::min);
        // Half the bulk gap below the bottom plane (fcc (100): d/2 between planes).
        assert!((lo - cut.orientation.spacing / 4.0).abs() < 1e-9);
    }

    #[test]
    fn make_slab_is_an_undoable_edit() {
        let bulk = rutile();
        let (edit, slab) = make_slab(&bulk, [1, 1, 0], &SlabSpec::default()).unwrap();
        assert_eq!(edit.description(), "Make (110) slab, 4 layers");
        let mut history = crate::edit::History::new(10);
        let mut s = bulk.clone();
        history.perform(edit, &mut s);
        assert_eq!(s.atoms.len(), slab.structure.atoms.len());
        history.undo(&mut s);
        assert_eq!(s, bulk);
        assert!(matches!(
            cut(&Structure::molecule("m"), [1, 0, 0]),
            Err(SurfaceError::Build(BuildError::NotCrystal))
        ));
        assert!(matches!(
            cut_and(&bulk, SlabSpec { termination: 9, ..SlabSpec::default() }),
            Err(SurfaceError::NoTermination(9))
        ));
    }

    fn cut_and(s: &Structure, spec: SlabSpec) -> Result<Slab, SurfaceError> {
        cut(s, [1, 1, 0])?.slab(&spec)
    }

    #[test]
    fn displacement_tensors_turn_with_the_slab() {
        let mut bulk = rutile();
        bulk.sites[1].u_aniso = Some([0.010, 0.010, 0.006, 0.004, 0.0, 0.0]);
        let lattice = bulk.lattice.unwrap();
        let before = build::u_cartesian(&lattice, bulk.sites[1].u_aniso.unwrap());
        let slab = cut(&bulk, [1, 1, 0]).unwrap().slab(&SlabSpec::default()).unwrap();
        let s = &slab.structure;
        let frame = s.lattice.unwrap();
        // Every O atom's tensor keeps its trace and eigenvalues (here: its
        // determinant) once back in Cartesian form.
        let mut seen = 0;
        for site in s.sites.iter().filter(|x| x.element == el("O")) {
            let after = build::u_cartesian(&frame, site.u_aniso.unwrap());
            let trace = |m: glam::DMat3| m.x_axis.x + m.y_axis.y + m.z_axis.z;
            assert!((trace(after) - trace(before)).abs() < 1e-9);
            assert!((after.determinant() - before.determinant()).abs() < 1e-12);
            seen += 1;
        }
        assert_eq!(seen, 4, "one split site per O atom of the cell");
    }

    #[test]
    #[ignore = "timing"]
    fn million_atom_slab_is_fast() {
        let cut = cut(&rutile(), [1, 1, 0]).unwrap();
        let spec =
            SlabSpec { repeat: [60, 50], thickness: Thickness::Layers(56), ..SlabSpec::default() };
        let start = std::time::Instant::now();
        let slab = cut.slab(&spec).unwrap();
        let elapsed = start.elapsed();
        println!("{} atoms in {elapsed:?}", slab.structure.atoms.len());
        assert!(slab.structure.atoms.len() > 1_000_000);
        assert!(elapsed.as_secs_f64() < 0.5);
    }
}
