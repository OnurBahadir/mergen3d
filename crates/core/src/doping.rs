//! Doping: choosing which atoms of a set to substitute or remove, and the
//! edits that do it.
//!
//! Atoms are chosen at random (seeded, so the same structure and seed give
//! the same atoms on every machine) or spread: each next atom is the one
//! farthest from those chosen so far (periodic distances in a crystal),
//! which keeps dopants from clustering. Substituting and removing work in
//! P1: a crystal with a space group is reduced first, as one changed atom
//! breaks its symmetry.

use glam::{DMat3, DVec3};
use rayon::prelude::*;

use crate::build::{self, BuildError};
use crate::edit::{Edit, ReplaceContents};
use crate::element::Element;
use crate::structure::{Site, Structure};

/// How atoms are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Uniformly at random.
    Random,
    /// Farthest-point: the first at random, each next one farthest from
    /// all chosen before it (ties go to the lower atom number).
    Spread,
}

/// The SplitMix64 generator: small, fast and the same everywhere.
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n` (`n` > 0).
    pub fn below(&mut self, n: usize) -> usize {
        ((u128::from(self.next_u64()) * n as u128) >> 64) as usize
    }
}

/// How many of `candidates` atoms `percent` stands for, rounded.
pub fn count_of(percent: f64, candidates: usize) -> usize {
    (candidates as f64 * percent / 100.0).round().max(0.0) as usize
}

/// `count` of `candidates` (atom numbers) chosen by `pick`, in ascending
/// order. Asking for more than there are chooses them all.
pub fn choose(
    structure: &Structure,
    candidates: &[u32],
    count: usize,
    pick: Pick,
    seed: u64,
) -> Result<Vec<u32>, BuildError> {
    let mut pool = candidates.to_vec();
    pool.sort_unstable();
    pool.dedup();
    if let Some(&atom) = pool.iter().find(|&&a| a as usize >= structure.atoms.len()) {
        return Err(BuildError::NoAtom(atom));
    }
    if pool.is_empty() {
        return Err(BuildError::NoCandidates);
    }
    if count == 0 {
        return Err(BuildError::Nothing);
    }
    let count = count.min(pool.len());
    let mut rng = SplitMix64::new(seed);
    let mut chosen = match pick {
        Pick::Random => {
            for i in 0..count {
                let j = i + rng.below(pool.len() - i);
                pool.swap(i, j);
            }
            pool.truncate(count);
            pool
        }
        Pick::Spread => spread(structure, &pool, count, &mut rng),
    };
    chosen.sort_unstable();
    Ok(chosen)
}

/// Most cells of the grid spreading sorts atoms into.
const MAX_CELLS: usize = 32_768;

/// Farthest-point choice of `count` atoms among `pool`.
///
/// Every atom keeps its squared distance to the nearest chosen one. After
/// a pick at distance R from the others, no atom is farther than R from
/// its nearest, so only atoms within R of the new pick can come closer:
/// atoms are sorted into a grid of cells and only cells in reach are
/// updated. Picks get closer as they fill the cell, so later steps touch
/// few cells. The result is the same as comparing every atom each time.
fn spread(structure: &Structure, pool: &[u32], count: usize, rng: &mut SplitMix64) -> Vec<u32> {
    let frame = Frame::new(structure, pool);
    let positions = structure.atoms.positions();
    let points: Vec<DVec3> = pool.par_iter().map(|&a| frame.point(positions[a as usize])).collect();
    let n = points.len();
    let grid = Grid::new(&frame, n);
    let cell_of: Vec<usize> = points.iter().map(|&f| grid.cell(f)).collect();
    // Counting sort by cell; within a cell atoms keep the pool's order.
    let total = grid.total();
    let mut start = vec![0_usize; total + 1];
    for &c in &cell_of {
        start[c + 1] += 1;
    }
    for c in 0..total {
        start[c + 1] += start[c];
    }
    let mut fill = start.clone();
    let mut order = vec![0_usize; n];
    let mut rank = vec![0_usize; n];
    for (i, &c) in cell_of.iter().enumerate() {
        order[fill[c]] = i;
        rank[i] = fill[c];
        fill[c] += 1;
    }
    let sorted: Vec<DVec3> = order.iter().map(|&i| points[i]).collect();
    let mut nearest = vec![f64::INFINITY; n];
    let mut slots: Vec<Slot<'_>> = Vec::with_capacity(total);
    let mut rest: &mut [f64] = &mut nearest;
    for c in 0..total {
        let (head, tail) = std::mem::take(&mut rest).split_at_mut(start[c + 1] - start[c]);
        rest = tail;
        let best = if head.is_empty() { NONE } else { (f64::INFINITY, start[c]) };
        slots.push(Slot {
            first: start[c],
            points: &sorted[start[c]..start[c + 1]],
            nearest: head,
            best,
        });
    }
    // Farther wins; on a tie the lower atom number.
    let better = |a: (f64, usize), b: (f64, usize)| {
        a.0 > b.0
            || (a.0 == b.0 && a.1 != usize::MAX && (b.1 == usize::MAX || order[a.1] < order[b.1]))
    };
    let mut pick = rank[rng.below(n)];
    let mut chosen = Vec::with_capacity(count);
    loop {
        chosen.push(pool[order[pick]]);
        let slot = &mut slots[cell_of[order[pick]]];
        let at = pick - slot.first;
        let radius = slot.nearest[at].sqrt();
        slot.nearest[at] = f64::NEG_INFINITY;
        if chosen.len() == count {
            return chosen;
        }
        let from = sorted[pick];
        let reach = frame.reach(radius);
        let masks: [Vec<bool>; 3] = std::array::from_fn(|k| grid.axis_mask(k, from[k], reach[k]));
        let [_, ny, nz] = grid.dims;
        slots
            .par_iter_mut()
            .enumerate()
            .filter(|(c, _)| masks[0][c / (ny * nz)] && masks[1][c / nz % ny] && masks[2][c % nz])
            .for_each(|(_, slot)| slot.update(from, &frame));
        pick = slots.iter().map(|s| s.best).fold(NONE, |a, b| if better(b, a) { b } else { a }).1;
    }
}

/// No atom: the best of an empty cell.
const NONE: (f64, usize) = (f64::NEG_INFINITY, usize::MAX);

/// A cell of the grid: its atoms (sorted positions from `first`), their
/// squared distances to the nearest chosen atom (−∞ once chosen) and the
/// farthest of them.
struct Slot<'a> {
    first: usize,
    points: &'a [DVec3],
    nearest: &'a mut [f64],
    best: (f64, usize),
}

impl Slot<'_> {
    /// Brings the distances up to date with a new pick at `from`.
    fn update(&mut self, from: DVec3, frame: &Frame) {
        let mut best = NONE;
        for (i, (d, &p)) in self.nearest.iter_mut().zip(self.points).enumerate() {
            if *d != f64::NEG_INFINITY {
                *d = d.min(frame.squared(p, from));
            }
            if *d > best.0 {
                best = (*d, self.first + i);
            }
        }
        self.best = best;
    }
}

/// Where atoms are compared: in fractional coordinates of a crystal's cell
/// (through the nearest image along its periodic axes, found by wrapping
/// differences, exact unless the cell is very oblique) or of a molecule's
/// bounding box (straight).
struct Frame {
    matrix: DMat3,
    inverse: DMat3,
    origin: DVec3,
    periodic: [bool; 3],
}

impl Frame {
    fn new(structure: &Structure, pool: &[u32]) -> Self {
        if let Some(lattice) = structure.lattice {
            let matrix = lattice.matrix();
            return Self {
                matrix,
                inverse: matrix.inverse(),
                origin: DVec3::ZERO,
                periodic: structure.pbc,
            };
        }
        let positions = structure.atoms.positions();
        let (lo, hi) = pool.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), &a| {
            let p = positions[a as usize];
            (lo.min(p), hi.max(p))
        });
        let matrix = DMat3::from_diagonal((hi - lo).max(DVec3::splat(1e-3)));
        Self { matrix, inverse: matrix.inverse(), origin: lo, periodic: [false; 3] }
    }

    fn point(&self, position: DVec3) -> DVec3 {
        self.inverse * (position - self.origin)
    }

    fn squared(&self, a: DVec3, b: DVec3) -> f64 {
        let mut d = a - b;
        for k in 0..3 {
            if self.periodic[k] {
                d[k] -= d[k].round();
            }
        }
        (self.matrix * d).length_squared()
    }

    /// How far (fractional) along each axis a point within `r` Å can be.
    fn reach(&self, r: f64) -> DVec3 {
        let rows = [0, 1, 2].map(|k| self.inverse.row(k).length());
        DVec3::from_array(rows) * r
    }

    /// The distance (Å) between the frame's opposite faces along each axis.
    fn thickness(&self) -> DVec3 {
        self.reach(1.0).recip()
    }
}

/// Cells of a frame: `dims` along each axis, about 16 atoms each.
struct Grid {
    dims: [usize; 3],
    periodic: [bool; 3],
}

impl Grid {
    fn new(frame: &Frame, atoms: usize) -> Self {
        let thickness = frame.thickness();
        let target = (atoms as f64 / 16.0).clamp(1.0, MAX_CELLS as f64);
        let scale = (target / (thickness.x * thickness.y * thickness.z)).cbrt();
        let mut dims = [0, 1, 2].map(|k| ((thickness[k] * scale).round() as usize).max(1));
        while dims.iter().product::<usize>() > MAX_CELLS {
            let largest = (0..3).max_by_key(|&k| dims[k]).expect("three axes");
            dims[largest] -= 1;
        }
        Self { dims, periodic: frame.periodic }
    }

    fn total(&self) -> usize {
        self.dims.iter().product()
    }

    /// The cell along axis `k` of a fractional coordinate; points outside a
    /// non-periodic frame fall into its edge cells.
    fn coordinate(&self, k: usize, x: f64) -> usize {
        let x = if self.periodic[k] { x - x.floor() } else { x };
        let n = self.dims[k] as i64;
        ((x * n as f64).floor() as i64).clamp(0, n - 1) as usize
    }

    fn cell(&self, f: DVec3) -> usize {
        let [x, y, z] = [0, 1, 2].map(|k| self.coordinate(k, f[k]));
        (x * self.dims[1] + y) * self.dims[2] + z
    }

    /// Which cells along axis `k` hold points within `reach` (fractional)
    /// of the coordinate `x`.
    fn axis_mask(&self, k: usize, x: f64, reach: f64) -> Vec<bool> {
        let n = self.dims[k] as i64;
        let mut mask = vec![false; n as usize];
        let x = if self.periodic[k] { x - x.floor() } else { x };
        let lo = ((x - reach) * n as f64).floor();
        let hi = ((x + reach) * n as f64).floor();
        let span = hi - lo + 1.0;
        if span.is_nan() || span >= n as f64 {
            mask.fill(true);
        } else if self.periodic[k] {
            for c in lo as i64..=hi as i64 {
                mask[c.rem_euclid(n) as usize] = true;
            }
        } else {
            let [lo, hi] = [lo, hi].map(|v| (v as i64).clamp(0, n - 1));
            mask[lo as usize..=hi as usize].fill(true);
        }
        mask
    }
}

/// Changes `atoms` to `element`. They become a new site group labelled
/// after the element (`Nb1`); a crystal with a space group or with sites
/// at positions is reduced to P1 first. Atom numbers stay.
pub fn substitute(
    structure: &Structure,
    atoms: &[u32],
    element: Element,
) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, atoms)?;
    let old = common_element(structure, atoms);
    let mut edited = in_p1(structure);
    let label = build::next_label(&edited.sites, element);
    edited.sites.push(Site::new(label, element));
    let site = edited.sites.len() as u32 - 1;
    for &atom in atoms {
        let (_, occupancy, _) = edited.atoms.species(atom as usize);
        edited.atoms.set_species(atom as usize, element, occupancy, site);
    }
    let mut all = std::mem::take(&mut edited.atoms);
    edited.sites = build::prune_sites(&edited.sites, &mut all);
    edited.atoms = all;
    let what = match (old, atoms.len()) {
        (Some(old), 1) => old.symbol().to_owned(),
        (Some(old), n) => format!("{n} {}", old.symbol()),
        (None, n) => build::noun(n, "atom"),
    };
    Ok(Box::new(ReplaceContents::new(
        format!("Substitute {what} with {}", element.symbol()),
        edited,
    )))
}

/// Removes `atoms`, leaving vacancies; a crystal with a space group or
/// with sites at positions is reduced to P1 first.
pub fn vacancies(structure: &Structure, atoms: &[u32]) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, atoms)?;
    let old = common_element(structure, atoms);
    let edited = build::without_atoms(&in_p1(structure), atoms);
    let what = match (old, atoms.len()) {
        (Some(old), n) => format!("{n} {}", old.symbol()),
        (None, n) => n.to_string(),
    };
    let noun = if atoms.len() == 1 { "vacancy" } else { "vacancies" };
    Ok(Box::new(ReplaceContents::new(format!("Make {what} {noun}"), edited)))
}

/// Puts the atoms in one group per element, so that POSCAR writes one
/// block per element: elements in the order of their first sites (so
/// dopants, whose sites come last, go last), each element's atoms in their
/// order. `None` if they are grouped so already. Atom numbers change.
pub fn sort_by_element(structure: &Structure) -> Option<Box<dyn Edit>> {
    let elements = structure.atoms.elements();
    let sites = structure.atoms.sites();
    let mut rank = [u32::MAX; 256];
    for (element, &site) in elements.iter().zip(sites) {
        let r = &mut rank[element.z() as usize];
        *r = (*r).min(site);
    }
    let key = |i: usize| (rank[elements[i].z() as usize], elements[i].z());
    let mut order: Vec<usize> = (0..elements.len()).collect();
    order.sort_by_key(|&i| key(i));
    if order.iter().enumerate().all(|(new, &old)| new == old) {
        return None;
    }
    let mut new_index = vec![0_u32; order.len()];
    for (new, &old) in order.iter().enumerate() {
        new_index[old] = new as u32;
    }
    let mut edited = structure.clone();
    edited.atoms = structure.atoms.gather(&order);
    let rows: Vec<Option<usize>> = order.iter().map(|&i| Some(i)).collect();
    edited.columns = build::gather_columns(&structure.columns, &rows);
    for bond in &mut edited.bonds {
        bond.a = new_index[bond.a as usize];
        bond.b = new_index[bond.b as usize];
    }
    Some(Box::new(ReplaceContents::new("Sort atoms by element", edited)))
}

fn check(structure: &Structure, atoms: &[u32]) -> Result<(), BuildError> {
    if atoms.is_empty() {
        return Err(BuildError::Nothing);
    }
    match atoms.iter().find(|&&a| a as usize >= structure.atoms.len()) {
        Some(&atom) => Err(BuildError::NoAtom(atom)),
        None => Ok(()),
    }
}

/// The element all `atoms` share, if they do.
fn common_element(structure: &Structure, atoms: &[u32]) -> Option<Element> {
    let elements = structure.atoms.elements();
    let first = elements[atoms[0] as usize];
    atoms.iter().all(|&a| elements[a as usize] == first).then_some(first)
}

/// `structure` where every atom can change alone.
fn in_p1(structure: &Structure) -> Structure {
    if build::has_space_group(structure) || structure.sites.iter().any(|s| s.fract.is_some()) {
        build::reduced(structure)
    } else {
        structure.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::History;
    use crate::lattice::{Lattice, LatticeParameters};
    use crate::structure::DeclaredSymmetry;
    use crate::symop::SymOp;

    /// A simple cubic grid of 4 × 4 × 4 carbon atoms, 1 Å apart, periodic.
    fn grid() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let mut s = Structure::crystal("grid", lattice);
        let c = s.element_site(Element::C);
        for x in 0..4 {
            for y in 0..4 {
                for z in 0..4 {
                    s.push_atom(DVec3::new(f64::from(x), f64::from(y), f64::from(z)), c);
                }
            }
        }
        s
    }

    /// Rock salt from its F centring: 4 Na then 4 Cl, with a space group.
    fn rock_salt() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.64)).unwrap();
        let ops = ["x,y,z", "x,y+1/2,z+1/2", "x+1/2,y,z+1/2", "x+1/2,y+1/2,z"]
            .map(|t| SymOp::parse(t).unwrap())
            .to_vec();
        let symmetry = DeclaredSymmetry { number: Some(225), ops, ..Default::default() };
        let sites = vec![
            Site::new("Na1", Element::from_symbol("Na").unwrap()).at(DVec3::ZERO),
            Site::new("Cl1", Element::from_symbol("Cl").unwrap()).at(DVec3::splat(0.5)),
        ];
        Structure::from_asymmetric_unit("NaCl", lattice, sites, symmetry, Default::default())
    }

    fn periodic_distance(s: &Structure, a: u32, b: u32) -> f64 {
        let lattice = s.lattice.unwrap();
        let f = |i: u32| lattice.to_fractional(s.atoms.positions()[i as usize]);
        lattice.periodic_distance(f(a), f(b))
    }

    #[test]
    fn splitmix_matches_its_reference_output() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        let mut rng = SplitMix64::new(7);
        assert!((0..1000).all(|_| rng.below(10) < 10));
    }

    #[test]
    fn random_choices_repeat_with_their_seed() {
        let s = grid();
        let all: Vec<u32> = (0..64).collect();
        let a = choose(&s, &all, 10, Pick::Random, 42).unwrap();
        assert_eq!(a.len(), 10);
        assert!(a.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(a, choose(&s, &all, 10, Pick::Random, 42).unwrap());
        assert_ne!(a, choose(&s, &all, 10, Pick::Random, 43).unwrap());
        assert_eq!(choose(&s, &all, 100, Pick::Random, 1).unwrap(), all);
        assert_eq!(choose(&s, &[], 1, Pick::Random, 1).unwrap_err(), BuildError::NoCandidates);
        assert_eq!(choose(&s, &all, 0, Pick::Random, 1).unwrap_err(), BuildError::Nothing);
        assert_eq!(choose(&s, &[64], 1, Pick::Random, 1).unwrap_err(), BuildError::NoAtom(64));
        assert_eq!(count_of(10.0, 64), 6);
        assert_eq!(count_of(12.5, 64), 8);
    }

    #[test]
    fn spread_choices_keep_apart_across_the_cell() {
        let s = grid();
        let all: Vec<u32> = (0..64).collect();
        // The farthest atom is half the body diagonal away, through the
        // periodic images.
        let two = choose(&s, &all, 2, Pick::Spread, 5).unwrap();
        assert!((periodic_distance(&s, two[0], two[1]) - 12f64.sqrt()).abs() < 1e-9);
        // The third is √5 Å from both: no grid point is farther from the two.
        let three = choose(&s, &all, 3, Pick::Spread, 5).unwrap();
        let mut nearest = f64::INFINITY;
        for (i, &a) in three.iter().enumerate() {
            for &b in &three[i + 1..] {
                nearest = nearest.min(periodic_distance(&s, a, b));
            }
        }
        assert!((nearest - 5f64.sqrt()).abs() < 1e-9, "{nearest}");
        assert_eq!(three, choose(&s, &all, 3, Pick::Spread, 5).unwrap());
    }

    /// Farthest-point choice comparing every atom each time.
    fn brute_force(s: &Structure, count: usize, seed: u64) -> Vec<u32> {
        let pool: Vec<u32> = (0..s.atoms.len() as u32).collect();
        let frame = Frame::new(s, &pool);
        let points: Vec<DVec3> = s.atoms.positions().iter().map(|&p| frame.point(p)).collect();
        let mut nearest = vec![f64::INFINITY; points.len()];
        let mut best = SplitMix64::new(seed).below(points.len());
        let mut chosen = vec![];
        loop {
            chosen.push(best as u32);
            nearest[best] = f64::NEG_INFINITY;
            if chosen.len() == count {
                chosen.sort_unstable();
                return chosen;
            }
            let from = points[best];
            for (d, &p) in nearest.iter_mut().zip(&points) {
                if *d != f64::NEG_INFINITY {
                    *d = d.min(frame.squared(p, from));
                }
            }
            best = (0..points.len()).fold(0, |b, i| if nearest[i] > nearest[b] { i } else { b });
        }
    }

    /// `n` atoms at random places in an oblique cell (or a molecule).
    fn scattered(n: usize, crystal: bool, pbc: [bool; 3]) -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 9.0,
            b: 13.0,
            c: 21.0,
            alpha: 80.0,
            beta: 100.0,
            gamma: 115.0,
        })
        .unwrap();
        let mut s =
            if crystal { Structure::crystal("s", lattice) } else { Structure::molecule("s") };
        s.pbc = if crystal { pbc } else { [false; 3] };
        let site = s.element_site(Element::C);
        let mut rng = SplitMix64::new(99);
        let mut unit = || (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        for _ in 0..n {
            let f = DVec3::new(unit(), unit(), unit());
            s.push_atom(lattice.to_cartesian(f), site);
        }
        s
    }

    #[test]
    fn the_grid_chooses_as_comparing_every_atom_does() {
        for (crystal, pbc) in [(true, [true; 3]), (true, [true, true, false]), (false, [false; 3])]
        {
            let s = scattered(3000, crystal, pbc);
            let all: Vec<u32> = (0..3000).collect();
            for (count, seed) in [(1, 3), (40, 7), (300, 11)] {
                let fast = choose(&s, &all, count, Pick::Spread, seed).unwrap();
                assert_eq!(fast, brute_force(&s, count, seed), "{crystal} {pbc:?} {count}");
            }
        }
    }

    /// Timing on the reference machine; run with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn spreading_a_thousand_dopants_over_a_million_atoms_is_quick() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(100.0)).unwrap();
        let mut s = Structure::crystal("grid", lattice);
        let c = s.element_site(Element::C);
        for i in 0..1_000_000u32 {
            let [x, y, z] = [i / 10_000, i / 100 % 100, i % 100].map(f64::from);
            s.push_atom(DVec3::new(x, y, z), c);
        }
        let all: Vec<u32> = (0..1_000_000).collect();
        let started = std::time::Instant::now();
        let chosen = choose(&s, &all, 1000, Pick::Spread, 1).unwrap();
        let elapsed = started.elapsed();
        assert_eq!(chosen.len(), 1000);
        println!("spread 1000 of 1M: {:.0} ms", elapsed.as_secs_f64() * 1e3);
    }

    #[test]
    fn substitution_reduces_to_p1_and_undoes() {
        let mut s = rock_salt();
        let original = s.clone();
        let potassium = Element::from_symbol("K").unwrap();
        let mut history = History::default();
        let edit = substitute(&s, &[0], potassium).unwrap();
        assert_eq!(edit.description(), "Substitute Na with K");
        history.perform(edit, &mut s);
        assert_eq!(s.atoms.len(), 8);
        assert_eq!(s.atoms.elements()[0], potassium);
        assert_eq!(s.symmetry.as_ref().unwrap().number, Some(1));
        let site = &s.sites[s.atoms.sites()[0] as usize];
        assert_eq!((site.label.as_str(), site.element), ("K1", potassium));
        let na = s.sites.iter().position(|x| x.label == "Na1").unwrap() as u32;
        assert_eq!(s.atoms.sites().iter().filter(|&&x| x == na).count(), 3);
        history.undo(&mut s);
        assert_eq!(s, original);

        let both = substitute(&s, &[0, 4], potassium).unwrap();
        assert_eq!(both.description(), "Substitute 2 atoms with K");
    }

    #[test]
    fn sorting_groups_dopants_last_and_undoes() {
        let mut s = rock_salt();
        let potassium = Element::from_symbol("K").unwrap();
        substitute(&s, &[1], potassium).unwrap().apply(&mut s);
        let symbols =
            |s: &Structure| s.atoms.elements().iter().map(|e| e.symbol()).collect::<Vec<_>>();
        assert_eq!(symbols(&s), ["Na", "K", "Na", "Na", "Cl", "Cl", "Cl", "Cl"]);
        let before = s.clone();
        let mut edit = sort_by_element(&s).unwrap();
        edit.apply(&mut s);
        assert_eq!(symbols(&s), ["Na", "Na", "Na", "Cl", "Cl", "Cl", "Cl", "K"]);
        assert_eq!(s.atoms.positions()[7], before.atoms.positions()[1]);
        assert!(sort_by_element(&s).is_none());
        edit.revert(&mut s);
        assert_eq!(s, before);
    }

    #[test]
    fn vacancies_remove_atoms_in_p1() {
        let s = rock_salt();
        let mut edit = vacancies(&s, &[4, 5]).unwrap();
        assert_eq!(edit.description(), "Make 2 Cl vacancies");
        let mut t = s.clone();
        edit.apply(&mut t);
        assert_eq!(t.atoms.len(), 6);
        assert_eq!(t.symmetry.as_ref().unwrap().number, Some(1));
        assert_eq!(t.atoms.elements().iter().filter(|e| e.symbol() == "Cl").count(), 2);
        edit.revert(&mut t);
        assert_eq!(t, s);
        assert_eq!(vacancies(&s, &[]).unwrap_err(), BuildError::Nothing);
        assert_eq!(vacancies(&s, &[8]).unwrap_err(), BuildError::NoAtom(8));
    }
}
