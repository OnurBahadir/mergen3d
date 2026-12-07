//! The pure translations of a crystal given in a supercell, found before
//! moyo is asked. moyo matches every atom for every candidate translation
//! and keeps the matches, which grows as the square of the atoms: a
//! 32 × 32 × 3 rutile supercell takes seconds. Here a candidate is checked
//! only if the translations found so far do not generate it already, so
//! a supercell costs a few passes over its atoms. moyo is then given the
//! primitive cell, and [`crate::detect`] lifts its answers back.

use glam::{DMat3, DVec3};
use mergen3d_core::SymOp;
use mergen3d_core::doping::SplitMix64;
use mergen3d_core::symop::wrap;

use crate::detect::SymmetryInput;

/// The primitive cell of a crystal, from the pure translations of its cell.
#[derive(Clone, Debug)]
pub(crate) struct Primitive {
    /// The primitive cell, one entry per position.
    pub input: SymmetryInput,
    /// For each position of the original input, its position in `input`.
    pub class: Vec<u32>,
    /// Columns: the primitive vectors in fractional coordinates of the
    /// original cell.
    pub basis: DMat3,
    /// The pure translations, fractional in the original cell and wrapped
    /// into [0, 1); the first is zero.
    pub translations: Vec<DVec3>,
}

impl Primitive {
    /// Operations of the primitive cell in the original cell, each with
    /// every pure translation, as moyo gives them for a supercell: those
    /// whose rotation is not integral there (they do not keep its lattice)
    /// are left out.
    pub fn lift(&self, operations: &[SymOp]) -> Vec<SymOp> {
        let inverse = self.basis.inverse();
        let rotated: Vec<SymOp> = operations
            .iter()
            .filter_map(|op| {
                let rows = op.rotation.map(|row| row.map(f64::from));
                let w = self.basis * DMat3::from_cols_array_2d(&rows).transpose() * inverse;
                let mut rotation = [[0; 3]; 3];
                for (i, row) in rotation.iter_mut().enumerate() {
                    for (j, value) in row.iter_mut().enumerate() {
                        let x = w.col(j)[i];
                        if (x - x.round()).abs() > 1e-6 {
                            return None;
                        }
                        *value = x.round() as i32;
                    }
                }
                Some(SymOp { rotation, translation: self.basis * op.translation })
            })
            .collect();
        let mut lifted = Vec::with_capacity(rotated.len() * self.translations.len());
        for &t in &self.translations {
            for op in &rotated {
                lifted.push(SymOp { translation: op.translation + t, ..*op }.normalized());
            }
        }
        lifted
    }
}

/// The primitive cell of `input` if its cell holds more than one, with
/// positions matched within `tolerance` (Å). `None` if the cell is
/// primitive, or if the translations do not hold up (noise near the
/// tolerance): moyo then searches the cell as given.
pub(crate) fn primitive(input: &SymmetryInput, tolerance: f64) -> Option<Primitive> {
    let n = input.positions.len();
    if input.types.iter().any(|&t| t < 0) {
        return None;
    }
    let kinds = input.types.iter().map(|&t| t as usize + 1).max()?;
    let mut counts = vec![0usize; kinds];
    for &t in &input.types {
        counts[t as usize] += 1;
    }
    // A translation maps each type onto itself, so their number divides
    // every count: one substitution or vacancy leaves none.
    if counts.iter().fold(0, |g, &c| gcd(g, c)) < 2 {
        return None;
    }
    let rarest = (0..kinds).filter(|&t| counts[t] > 0).min_by_key(|&t| (counts[t], t))? as i32;
    let space = Space::new(input, tolerance)?;
    let anchors: Vec<u32> = (0..n as u32).filter(|&i| input.types[i as usize] == rarest).collect();
    let first = anchors[0] as usize;
    let origin = space.position(first);

    // Shortest candidates first: they are the likeliest generators.
    let mut candidates: Vec<(f64, u32)> = anchors[1..]
        .iter()
        .map(|&j| {
            let d = space.position(j as usize) - origin;
            ((space.matrix * (d - d.round())).length_squared(), j)
        })
        .collect();
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    // Atoms in a scrambled order, so that a wrong translation fails early.
    let mut order: Vec<u32> = (0..n as u32).collect();
    let mut random = SplitMix64::new(0x5EED_CE11);
    for i in (1..n).rev() {
        order.swap(i, random.below(i + 1));
    }
    let mut stamp = vec![0u32; n];
    let mut generation = 0;

    // The translations found, as the anchors they take the first one to.
    let mut reached = vec![false; n];
    reached[first] = true;
    let mut group = vec![DVec3::ZERO];
    let mut generators = Vec::new();
    for &(_, j) in &candidates {
        if reached[j as usize] {
            continue;
        }
        let t = (space.position(j as usize) - origin).map(wrap);
        generation += 1;
        if !space.maps_onto_itself(t, &order, &mut stamp, generation) {
            continue;
        }
        // The group grows by the multiples of t not in it yet.
        let mut multiples = Vec::new();
        let mut m = t;
        loop {
            let at = space.find((origin + m).map(wrap), rarest)? as usize;
            if reached[at] {
                break;
            }
            multiples.push(m);
            if multiples.len() > anchors.len() {
                return None;
            }
            m = (m + t).map(wrap);
        }
        let old = group.len();
        for &multiple in &multiples {
            for k in 0..old {
                let at = space.find((origin + group[k] + multiple).map(wrap), rarest)? as usize;
                if reached[at] {
                    return None;
                }
                reached[at] = true;
                group.push((space.position(at) - origin).map(wrap));
            }
        }
        generators.push(t);
    }
    let count = group.len();
    if count < 2 || counts.iter().any(|&c| c % count != 0) {
        return None;
    }

    // The primitive vectors: a basis of the lattice the translations and
    // the cell's own vectors generate, all scaled by `count` to integers.
    let m = count as i64;
    let mut columns = Vec::with_capacity(generators.len() + 3);
    for t in &generators {
        let scaled = *t * count as f64;
        let rounded = scaled.round();
        if (scaled - rounded).abs().max_element() > 0.01 {
            return None;
        }
        columns.push(rounded.to_array().map(|x| (x as i64).rem_euclid(m)));
    }
    columns.extend([[m, 0, 0], [0, m, 0], [0, 0, m]]);
    let [p, q, r] = lattice_basis(columns, m)?;
    let column = |v: [i64; 3]| DVec3::from_array(v.map(|x| x as f64 / count as f64));
    let basis = DMat3::from_cols(column(p), column(q), column(r));

    // One entry per orbit of the translations.
    let inverse = basis.inverse();
    let mut class = vec![u32::MAX; n];
    let mut positions = Vec::with_capacity(n / count);
    let mut types = Vec::with_capacity(n / count);
    for i in 0..n {
        if class[i] != u32::MAX {
            continue;
        }
        let entry = positions.len() as u32;
        let f = space.position(i);
        for &t in &group {
            let j = space.find((f + t).map(wrap), input.types[i])? as usize;
            if class[j] != u32::MAX {
                return None;
            }
            class[j] = entry;
        }
        positions.push((inverse * f).map(wrap).to_array());
        types.push(input.types[i]);
    }
    if positions.len() * count != n {
        return None;
    }
    let vectors = space.matrix * basis;
    let lattice = [0, 1, 2].map(|k| vectors.col(k).to_array());
    let atom_to_position = (0..positions.len() as u32).collect();
    Some(Primitive {
        input: SymmetryInput { lattice, positions, types, atom_to_position },
        class,
        basis,
        translations: group,
    })
}

/// About how many atom matches moyo's search of the cell as given takes:
/// each atom of the rarest type stands for a translation, checked atom by
/// atom until one fails. In a supercell with a few defects almost every
/// atom matches, and the search grows as the square of the atoms (a
/// vacancy in 6,144 atoms of rutile takes seconds).
pub(crate) fn search_cost(input: &SymmetryInput, tolerance: f64) -> f64 {
    let n = input.positions.len();
    let Some(space) = Space::new(input, tolerance) else {
        return 0.0;
    };
    let mut counts = std::collections::HashMap::new();
    for &t in &input.types {
        *counts.entry(t).or_insert(0usize) += 1;
    }
    let Some((&rarest, &k)) = counts.iter().min_by_key(|&(&t, &c)| (c, t)) else {
        return 0.0;
    };
    let anchors: Vec<usize> = (0..n).filter(|&i| input.types[i] == rarest).collect();
    let origin = space.position(anchors[0]);
    let mut candidates: Vec<(f64, DVec3)> = anchors[1..]
        .iter()
        .map(|&j| {
            let d = space.position(j) - origin;
            ((space.matrix * (d - d.round())).length_squared(), d.map(wrap))
        })
        .collect();
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut random = SplitMix64::new(0xC057);
    let sample: Vec<usize> = (0..32).map(|_| random.below(n)).collect();
    let maps = |i: usize, t: DVec3| space.find((space.position(i) + t).map(wrap), input.types[i]);
    // The short translation that matches most of a sample of atoms.
    let nearly = candidates
        .iter()
        .take(16)
        .map(|&(_, t)| (sample.iter().filter(|&&i| maps(i, t).is_some()).count(), t))
        .filter(|&(matched, _)| matched >= 30)
        .max_by_key(|&(matched, _)| matched);
    match nearly {
        // Wrong translations fail at once.
        None => 2.0 * k as f64,
        Some((_, t)) => {
            let failing = (0..n).filter(|&i| maps(i, t).is_none()).count();
            k as f64 * n as f64 / (failing + 1) as f64
        }
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// `(g, x, y)` with `g = gcd(a, b) ≥ 0` and `a·x + b·y = g`.
fn egcd(a: i64, b: i64) -> (i64, i64, i64) {
    let (mut r0, mut r1, mut x0, mut x1, mut y0, mut y1) = (a, b, 1, 0, 0, 1);
    while r1 != 0 {
        let q = r0 / r1;
        (r0, r1) = (r1, r0 - q * r1);
        (x0, x1) = (x1, x0 - q * x1);
        (y0, y1) = (y1, y0 - q * y1);
    }
    if r0 < 0 { (-r0, -x0, -y0) } else { (r0, x0, y0) }
}

/// A basis (columns, each with zeros above its diagonal entry) of the
/// lattice `columns` generate, which holds `m·ℤ³`; entries are kept below
/// `m` by adding multiples of `m`, which stay in the lattice.
fn lattice_basis(mut columns: Vec<[i64; 3]>, m: i64) -> Option<[[i64; 3]; 3]> {
    let mut basis = [[0; 3]; 3];
    for row in 0..3 {
        let reduce = |v: &mut [i64; 3]| {
            for x in &mut v[row + 1..] {
                *x = x.rem_euclid(m);
            }
        };
        let mut pivot = [0; 3];
        for column in &columns {
            let (g, x, y) = egcd(pivot[row], column[row]);
            if g != 0 {
                pivot = std::array::from_fn(|k| x * pivot[k] + y * column[k]);
                reduce(&mut pivot);
            }
        }
        let g = pivot[row];
        if g <= 0 {
            return None;
        }
        for column in &mut columns {
            let q = column[row] / g;
            for k in 0..3 {
                column[k] -= q * pivot[k];
            }
            reduce(column);
        }
        columns.retain(|c| c.iter().any(|&x| x != 0));
        columns.extend((row + 1..3).map(|k| std::array::from_fn(|i| if i == k { m } else { 0 })));
        basis[row] = pivot;
    }
    let volume = basis.iter().enumerate().map(|(k, c)| i128::from(c[k])).product::<i128>();
    (volume * i128::from(m) == i128::from(m).pow(3)).then_some(basis)
}

/// Positions binned in fractional space, to find the one at a point.
struct Space<'a> {
    input: &'a SymmetryInput,
    /// Columns a, b, c in Å.
    matrix: DMat3,
    tolerance: f64,
    bins: [usize; 3],
    /// Where each bin's positions start in `order`.
    start: Vec<u32>,
    order: Vec<u32>,
}

impl<'a> Space<'a> {
    fn new(input: &'a SymmetryInput, tolerance: f64) -> Option<Self> {
        let [a, b, c] = input.lattice.map(DVec3::from_array);
        let matrix = DMat3::from_cols(a, b, c);
        let volume = matrix.determinant().abs();
        let thickness = [b.cross(c), c.cross(a), a.cross(b)].map(|v| volume / v.length());
        // Positions within the tolerance must fall in neighbouring bins,
        // and the nearest image must be the rounded one.
        if !thickness.iter().all(|&t| t > 4.0 * tolerance) {
            return None;
        }
        let n = input.positions.len();
        let mut bins = thickness.map(|t| ((t / (2.0 * tolerance)) as usize).max(1));
        let total: f64 = bins.iter().map(|&b| b as f64).product();
        if total > n as f64 {
            let scale = (n as f64 / total).cbrt();
            bins = bins.map(|b| ((b as f64 * scale) as usize).max(1));
        }
        let mut space =
            Space { input, matrix, tolerance, bins, start: Vec::new(), order: Vec::new() };
        let keys: Vec<usize> = (0..n).map(|i| space.key(space.home(space.position(i)))).collect();
        let total = bins.iter().product::<usize>();
        let mut start = vec![0u32; total + 1];
        for &k in &keys {
            start[k + 1] += 1;
        }
        for k in 0..total {
            start[k + 1] += start[k];
        }
        let mut next = start.clone();
        let mut order = vec![0u32; n];
        for (i, &k) in keys.iter().enumerate() {
            order[next[k] as usize] = i as u32;
            next[k] += 1;
        }
        space.start = start;
        space.order = order;
        Some(space)
    }

    fn position(&self, i: usize) -> DVec3 {
        DVec3::from_array(self.input.positions[i])
    }

    fn home(&self, f: DVec3) -> [usize; 3] {
        std::array::from_fn(|k| ((f[k] * self.bins[k] as f64) as usize).min(self.bins[k] - 1))
    }

    fn key(&self, bin: [usize; 3]) -> usize {
        (bin[0] * self.bins[1] + bin[1]) * self.bins[2] + bin[2]
    }

    /// The position of type `kind` within the tolerance of `f` (wrapped).
    fn find(&self, f: DVec3, kind: i32) -> Option<u32> {
        let home = self.home(f);
        // A match is almost always in the home bin.
        if let Some(j) = self.scan(home, f, kind) {
            return Some(j);
        }
        // Steps of −1, 0, +1 bin, without repeats in a short axis.
        let steps = self.bins.map(|b| ([0, 1, b.saturating_sub(1)], b.min(3)));
        for &x in &steps[0].0[..steps[0].1] {
            for &y in &steps[1].0[..steps[1].1] {
                for &z in &steps[2].0[..steps[2].1] {
                    if (x, y, z) == (0, 0, 0) {
                        continue;
                    }
                    let bin = [
                        (home[0] + x) % self.bins[0],
                        (home[1] + y) % self.bins[1],
                        (home[2] + z) % self.bins[2],
                    ];
                    if let Some(j) = self.scan(bin, f, kind) {
                        return Some(j);
                    }
                }
            }
        }
        None
    }

    fn scan(&self, bin: [usize; 3], f: DVec3, kind: i32) -> Option<u32> {
        let k = self.key(bin);
        let members = &self.order[self.start[k] as usize..self.start[k + 1] as usize];
        members.iter().copied().find(|&j| {
            let d = self.position(j as usize) - f;
            self.input.types[j as usize] == kind
                && (self.matrix * (d - d.round())).length() < self.tolerance
        })
    }

    /// Whether `t` takes every position onto another of its type, each
    /// onto a different one.
    fn maps_onto_itself(
        &self,
        t: DVec3,
        order: &[u32],
        stamp: &mut [u32],
        generation: u32,
    ) -> bool {
        for &i in order {
            let i = i as usize;
            match self.find((self.position(i) + t).map(wrap), self.input.types[i]) {
                Some(j) if stamp[j as usize] != generation => stamp[j as usize] = generation,
                _ => return false,
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lattice_bases_come_out_triangular_with_the_right_volume() {
        // Translations of a 2 × 3 × 1 supercell, scaled by their number 6.
        let basis = lattice_basis(vec![[3, 0, 0], [0, 2, 0], [6, 0, 0], [0, 6, 0], [0, 0, 6]], 6);
        assert_eq!(basis, Some([[3, 0, 0], [0, 2, 0], [0, 0, 6]]));
        // Body centring: ½ ½ ½ with the cube, scaled by 2.
        let basis = lattice_basis(vec![[1, 1, 1], [2, 0, 0], [0, 2, 0], [0, 0, 2]], 2).unwrap();
        let volume: i64 = (0..3).map(|k| basis[k][k]).product();
        assert_eq!(volume, 2 * 2, "det of a basis of 2·L is 2³/2");
        assert!(basis.iter().enumerate().all(|(k, c)| c[..k].iter().all(|&x| x == 0)));
    }

    #[test]
    fn extended_gcd_combines() {
        for (a, b) in [(12, 18), (-4, 6), (0, 5), (7, 0), (35, -14)] {
            let (g, x, y) = egcd(a, b);
            assert_eq!(a * x + b * y, g);
            assert_eq!(g, gcd(a.unsigned_abs() as usize, b.unsigned_abs() as usize) as i64);
        }
    }
}
