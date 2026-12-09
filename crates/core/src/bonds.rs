//! Bonds between atoms, found by interatomic distance.
//!
//! [`BondRules`] decide which element pairs bond and over what distances;
//! [`find_bonds`] searches a structure with a cell list in O(N), across
//! periodic boundaries, in parallel.
//!
//! The default rules:
//! - An element-pair table. Covalent pairs of organic and main-group
//!   chemistry use typical bond-length ranges (F. H. Allen et al., J. Chem.
//!   Soc. Perkin Trans. 2, 1987, S1–S19), widened to span single to triple
//!   bonds. Metal–oxygen pairs come from bond-valence parameters R₀
//!   (N. E. Brese, M. O'Keeffe, Acta Cryst. B47, 1991, 192–197; common
//!   oxidation state): from R₀ − 0.45 Å to R₀ + 0.85 Å, which keeps every
//!   bond of at least 0.1 valence units (R = R₀ − 0.37 ln s).
//! - Other pairs bond when closer than r₁ + r₂ + 0.4 Å (covalent radii).
//! - In structures containing anion formers (N, O, halogens, S, Se, Te) the
//!   covalent fallback leaves metal–metal pairs unbonded, so the cations of
//!   ionic solids (Sr and Ti in SrTiO₃) are not joined to each other.
//! - Atoms closer than 0.4 Å never bond (mixed sites share a position), and
//!   two partially occupied atoms of the same site are alternative
//!   positions, not neighbours.

use glam::{DMat3, DVec3};
use rayon::prelude::*;

use crate::{Element, Structure};

/// Distance range of bonds between two elements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BondRule {
    pub a: Element,
    pub b: Element,
    /// Shortest bond in Å.
    pub min: f64,
    /// Longest bond in Å; `max <= min` keeps the pair unbonded.
    pub max: f64,
}

impl BondRule {
    pub const fn new(a: Element, b: Element, min: f64, max: f64) -> Self {
        Self { a, b, min, max }
    }

    /// Whether the rule is about this pair, in either order.
    pub fn matches(&self, a: Element, b: Element) -> bool {
        (self.a == a && self.b == b) || (self.a == b && self.b == a)
    }
}

/// Which atoms bond. See the [module docs](self) for the defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct BondRules {
    /// Pairs with their own distance range. They override everything else;
    /// when several match, the last wins.
    pub pairs: Vec<BondRule>,
    /// Bond the remaining pairs when closer than r₁ + r₂ + `tolerance`.
    pub covalent_fallback: bool,
    /// Added to the sum of covalent radii, in Å.
    pub tolerance: f64,
    /// Shortest bond of the covalent fallback, in Å.
    pub min_distance: f64,
    /// Skip metal–metal pairs in the fallback when anion formers are present.
    pub ionic_heuristic: bool,
}

impl Default for BondRules {
    fn default() -> Self {
        Self {
            pairs: default_pairs(),
            covalent_fallback: true,
            tolerance: 0.4,
            min_distance: 0.4,
            ionic_heuristic: true,
        }
    }
}

impl BondRules {
    /// The bond length range `(min, max)` in Å between `a` and `b`, or
    /// `None` if they do not bond. `ionic`: the structure contains anion
    /// formers (see [`Element::is_anion_former`]).
    pub fn range(&self, a: Element, b: Element, ionic: bool) -> Option<(f64, f64)> {
        if a.is_dummy() || b.is_dummy() {
            return None;
        }
        if let Some(rule) = self.pairs.iter().rev().find(|r| r.matches(a, b)) {
            return (rule.max > rule.min).then_some((rule.min.max(0.0), rule.max));
        }
        let skip_metals = ionic && self.ionic_heuristic && a.is_metal() && b.is_metal();
        if !self.covalent_fallback || skip_metals {
            return None;
        }
        let radii = f64::from(a.covalent_radius()?) + f64::from(b.covalent_radius()?);
        Some((self.min_distance, radii + self.tolerance))
    }

    /// The rule for a pair, if the table has one.
    pub fn pair(&self, a: Element, b: Element) -> Option<&BondRule> {
        self.pairs.iter().rev().find(|r| r.matches(a, b))
    }

    /// Makes `rule` the only rule about its pair.
    pub fn set_pair(&mut self, rule: BondRule) {
        self.pairs.retain(|r| !r.matches(rule.a, rule.b));
        self.pairs.push(rule);
    }

    /// Puts back the default rule about a pair, or none if the defaults
    /// have none.
    pub fn reset_pair(&mut self, a: Element, b: Element) {
        self.pairs.retain(|r| !r.matches(a, b));
        self.pairs.extend(default_pair(a, b));
    }

    /// Whether the rule about a pair is the default one (or both have none).
    pub fn is_default_pair(&self, a: Element, b: Element) -> bool {
        match (self.pair(a, b), default_pair(a, b)) {
            (Some(rule), Some(default)) => rule.min == default.min && rule.max == default.max,
            (None, None) => true,
            _ => false,
        }
    }
}

/// The default rule about a pair, if any.
pub fn default_pair(a: Element, b: Element) -> Option<BondRule> {
    static DEFAULTS: std::sync::LazyLock<Vec<BondRule>> = std::sync::LazyLock::new(default_pairs);
    DEFAULTS.iter().rev().find(|r| r.matches(a, b)).copied()
}

/// Covalent pairs: element symbols and the bond length range in Å.
#[rustfmt::skip]
const COVALENT_PAIRS: [(&str, &str, f64, f64); 37] = [
    ("H", "H", 0.60, 0.85),   ("B", "H", 1.00, 1.40),   ("C", "H", 0.85, 1.20),
    ("N", "H", 0.80, 1.15),   ("O", "H", 0.70, 1.15),   ("S", "H", 1.15, 1.45),
    ("Si", "H", 1.35, 1.60),  ("P", "H", 1.25, 1.50),
    ("B", "C", 1.45, 1.75),   ("B", "N", 1.35, 1.65),   ("B", "O", 1.30, 1.60),
    ("B", "F", 1.25, 1.50),
    ("C", "C", 1.15, 1.75),   ("C", "N", 1.10, 1.65),   ("C", "O", 1.10, 1.55),
    ("C", "F", 1.25, 1.45),   ("C", "Si", 1.75, 2.00),  ("C", "P", 1.70, 1.95),
    ("C", "S", 1.55, 1.90),   ("C", "Cl", 1.60, 1.90),  ("C", "Se", 1.80, 2.05),
    ("C", "Br", 1.80, 2.05),  ("C", "I", 2.00, 2.25),
    ("N", "N", 1.05, 1.55),   ("N", "O", 1.10, 1.50),   ("N", "S", 1.45, 1.80),
    ("N", "P", 1.50, 1.80),
    ("O", "O", 1.20, 1.55),   ("O", "Si", 1.50, 1.75),  ("O", "P", 1.40, 1.70),
    ("O", "S", 1.38, 1.65),   ("O", "Se", 1.55, 1.85),  ("O", "As", 1.60, 1.85),
    ("O", "Ge", 1.65, 1.95),  ("F", "Si", 1.50, 1.75),  ("F", "P", 1.45, 1.65),
    ("F", "S", 1.50, 1.70),
];

/// Bond-valence R₀ of metal–oxygen bonds in Å (Brese & O'Keeffe 1991),
/// common oxidation state.
#[rustfmt::skip]
const METAL_OXYGEN_R0: [(&str, f64); 42] = [
    ("Li", 1.466), ("Be", 1.381), ("Na", 1.803), ("Mg", 1.693), ("Al", 1.651),
    ("K", 2.132),  ("Ca", 1.967), ("Sc", 1.849), ("Ti", 1.815), ("V", 1.803),
    ("Cr", 1.724), ("Mn", 1.790), ("Fe", 1.759), ("Co", 1.692), ("Ni", 1.654),
    ("Cu", 1.679), ("Zn", 1.704), ("Ga", 1.730), ("Rb", 2.263), ("Sr", 2.118),
    ("Y", 2.019),  ("Zr", 1.937), ("Nb", 1.911), ("Mo", 1.907), ("Ag", 1.842),
    ("Cd", 1.904), ("In", 1.902), ("Sn", 1.905), ("Cs", 2.417), ("Ba", 2.285),
    ("La", 2.172), ("Ce", 2.151), ("Nd", 2.117), ("Gd", 2.065), ("Hf", 1.923),
    ("Ta", 1.920), ("W", 1.917),  ("Pb", 2.112), ("Bi", 2.094), ("Th", 2.167),
    ("U", 2.075),  ("Hg", 1.972),
];

/// Below R₀ by more than this, a metal–oxygen distance is not a bond.
const BOND_VALENCE_BELOW: f64 = 0.45;
/// Above R₀ by this much, a bond carries 0.1 valence units.
const BOND_VALENCE_ABOVE: f64 = 0.85;

fn default_pairs() -> Vec<BondRule> {
    let element = |symbol| Element::from_symbol(symbol).expect("table symbols are elements");
    let covalent = COVALENT_PAIRS
        .iter()
        .map(|&(a, b, min, max)| BondRule::new(element(a), element(b), min, max));
    let oxides = METAL_OXYGEN_R0.iter().map(|&(metal, r0)| {
        BondRule::new(element(metal), Element::O, r0 - BOND_VALENCE_BELOW, r0 + BOND_VALENCE_ABOVE)
    });
    covalent.chain(oxides).collect()
}

/// A bond from atom `a` to atom `b` shifted by `image` lattice vectors: the
/// far end sits at `positions[b] + image · (a, b, c)`. Molecules and bonds
/// inside one cell have a zero image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct FoundBond {
    pub a: u32,
    pub b: u32,
    pub image: [i16; 3],
}

impl FoundBond {
    /// The far end of the bond, in Å.
    pub fn far_end(&self, structure: &Structure) -> DVec3 {
        let position = structure.atoms.positions()[self.b as usize];
        match structure.lattice {
            Some(lattice) => position + lattice.matrix() * image_vector(self.image),
            None => position,
        }
    }
}

fn image_vector(image: [i16; 3]) -> DVec3 {
    DVec3::new(f64::from(image[0]), f64::from(image[1]), f64::from(image[2]))
}

/// The explicit bonds a file listed (MOL/SDF, PDB `CONECT`), as found bonds
/// between the atoms where they are.
pub fn explicit_bonds(structure: &Structure) -> Vec<FoundBond> {
    let n = structure.atoms.len() as u32;
    structure
        .bonds
        .iter()
        .filter(|b| b.a < n && b.b < n && b.a != b.b)
        .map(|b| FoundBond { a: b.a.min(b.b), b: b.a.max(b.b), image: [0; 3] })
        .collect()
}

/// Finds every bond allowed by `rules`, each once, across the periodic
/// boundaries of crystals. Runs in parallel; the result is deterministic.
pub fn find_bonds(structure: &Structure, rules: &BondRules) -> Vec<FoundBond> {
    let atoms = &structure.atoms;
    if atoms.is_empty() {
        return Vec::new();
    }

    // Squared distance ranges between the elements present.
    let mut local = [u8::MAX; Element::MAX_Z as usize + 1];
    let mut present: Vec<Element> = Vec::new();
    for &element in atoms.elements() {
        let slot = &mut local[element.z() as usize];
        if *slot == u8::MAX {
            *slot = present.len() as u8;
            present.push(element);
        }
    }
    let ionic = present.iter().any(|e| e.is_anion_former());
    let k = present.len();
    let mut ranges = vec![None; k * k];
    let mut cutoff: f64 = 0.0;
    for (i, &a) in present.iter().enumerate() {
        for (j, &b) in present.iter().enumerate() {
            if let Some((lo, hi)) = rules.range(a, b, ionic) {
                ranges[i * k + j] = Some((lo * lo, hi * hi));
                cutoff = cutoff.max(hi);
            }
        }
    }
    if cutoff <= 0.0 {
        return Vec::new();
    }
    let species: Vec<u8> = atoms.elements().iter().map(|e| local[e.z() as usize]).collect();

    let grid = Grid::new(structure, cutoff);
    let search = Search {
        grid: &grid,
        ranges: &ranges,
        k,
        species: &species,
        sites: atoms.sites(),
        occupancies: atoms.occupancies(),
    };
    let chunks: Vec<Vec<FoundBond>> = grid
        .order
        .par_chunks(1024)
        .map(|chunk| {
            let mut found = Vec::new();
            for &i in chunk {
                search.around(i as usize, &mut found);
            }
            found
        })
        .collect();
    let mut bonds = Vec::with_capacity(chunks.iter().map(Vec::len).sum());
    for chunk in chunks {
        bonds.extend(chunk);
    }
    bonds
}

/// Two atoms at most a cutoff apart: atom `b` shifted by `image` lattice
/// vectors (relative to the positions as given) lies `distance` Å from `a`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub a: u32,
    pub b: u32,
    pub image: [i32; 3],
    pub distance: f64,
}

/// Visits every pair of atoms at most `cutoff` Å apart, each once (`a < b`,
/// or an atom and one of each two opposite images of itself), across the
/// periodic boundaries of crystals. Atoms at one position (mixed sites) are
/// no pair; alternative positions of one site are, and callers may skip
/// them. Runs in parallel: each worker folds pairs into its own accumulator
/// from `identity`, and `merge` combines the accumulators.
pub fn fold_pairs<T: Send>(
    structure: &Structure,
    cutoff: f64,
    identity: impl Fn() -> T + Sync + Send,
    visit: impl Fn(&mut T, Pair) + Sync + Send,
    merge: impl Fn(T, T) -> T + Sync + Send,
) -> T {
    if structure.atoms.is_empty() || !(cutoff > 0.0 && cutoff.is_finite()) {
        return identity();
    }
    let grid = Grid::new(structure, cutoff);
    let limit = cutoff * cutoff;
    grid.order
        .par_chunks(256)
        .fold(&identity, |mut accumulator, chunk| {
            for &i in chunk {
                grid.pairs_from(i as usize, limit, |pair| visit(&mut accumulator, pair));
            }
            accumulator
        })
        .reduce(&identity, &merge)
}

/// One axis of the cell list.
#[derive(Clone, Copy, Debug)]
struct Axis {
    periodic: bool,
    /// Coordinate of the first bin's lower edge.
    origin: f64,
    /// Bin width in coordinate units.
    width: f64,
    bins: i32,
    /// Bins to look at on each side.
    reach: i32,
}

impl Axis {
    fn bin(&self, coordinate: f64) -> i32 {
        let bin = ((coordinate - self.origin) / self.width).floor();
        (bin as i32).clamp(0, self.bins - 1)
    }

    /// Bin `from + offset` and the lattice image it lies in, or `None` past
    /// the edge of a non-periodic axis.
    fn step(&self, from: i32, offset: i32) -> Option<(i32, i32)> {
        let unrolled = from + offset;
        if self.periodic {
            Some((unrolled.rem_euclid(self.bins), unrolled.div_euclid(self.bins)))
        } else {
            (0..self.bins).contains(&unrolled).then_some((unrolled, 0))
        }
    }
}

/// Atoms binned by position, in lattice coordinates for crystals and
/// Cartesian ones for molecules.
#[derive(Debug)]
struct Grid {
    /// Coordinates to Cartesian.
    frame: DMat3,
    axes: [Axis; 3],
    /// Cartesian positions after wrapping into the cell.
    cartesian: Vec<DVec3>,
    /// Lattice vectors removed by wrapping, per atom.
    shifts: Vec<[i32; 3]>,
    bins: Vec<[i32; 3]>,
    /// `order[start[b]..start[b + 1]]` are the atoms of bin `b`.
    start: Vec<u32>,
    order: Vec<u32>,
}

impl Grid {
    fn new(structure: &Structure, cutoff: f64) -> Self {
        let positions = structure.atoms.positions();
        let n = positions.len();
        let (frame, inverse, periodic) = match structure.lattice {
            Some(lattice) => (lattice.matrix(), lattice.matrix().inverse(), structure.pbc),
            None => (DMat3::IDENTITY, DMat3::IDENTITY, [false; 3]),
        };
        // Distance between lattice planes per unit coordinate: a pair closer
        // than `cutoff` differs by at most `cutoff / spacing` along an axis.
        let spacing = [0, 1, 2].map(|i| {
            let row = inverse.row(i);
            if structure.lattice.is_some() { 1.0 / row.length() } else { 1.0 }
        });

        let mut coordinates = Vec::with_capacity(n);
        let mut shifts = Vec::with_capacity(n);
        for &p in positions {
            let mut c = inverse * p;
            let mut shift = [0_i32; 3];
            for axis in 0..3 {
                if periodic[axis] {
                    let whole = c[axis].floor();
                    shift[axis] = whole.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
                    c[axis] -= whole;
                    // Rounding can leave exactly 1.0.
                    if c[axis] >= 1.0 {
                        c[axis] = 0.0;
                        shift[axis] += 1;
                    }
                }
            }
            coordinates.push(c);
            shifts.push(shift);
        }

        let mut axes = [0, 1, 2].map(|axis| {
            if periodic[axis] {
                let bins = ((spacing[axis] / cutoff).floor() as i32).max(1);
                Axis { periodic: true, origin: 0.0, width: 1.0 / f64::from(bins), bins, reach: 1 }
            } else {
                let (lo, hi) = coordinates
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c: &DVec3| {
                        (lo.min(c[axis]), hi.max(c[axis]))
                    });
                let min_width = cutoff / spacing[axis];
                let bins = (((hi - lo) / min_width).floor() as i32).clamp(1, 1 << 20);
                let width = ((hi - lo) / f64::from(bins)).max(min_width);
                Axis { periodic: false, origin: lo, width, bins, reach: 1 }
            }
        });
        // Sparse structures (a few atoms far apart) would make huge grids.
        let limit = 4 * n as i64 + 64;
        while axes.iter().map(|a| i64::from(a.bins)).product::<i64>() > limit {
            let widest = (0..3).max_by_key(|&i| axes[i].bins).expect("three axes");
            let axis = &mut axes[widest];
            axis.bins = (axis.bins / 2).max(1);
            axis.width = if axis.periodic { 1.0 / f64::from(axis.bins) } else { axis.width * 2.0 };
        }
        for (axis, spacing) in axes.iter_mut().zip(spacing) {
            // Bins narrower than the cutoff (cells thinner than a bond) need
            // more than one neighbour bin per side.
            let bin_extent = axis.width * spacing;
            axis.reach = ((cutoff / bin_extent).ceil() as i32).max(1);
            if !axis.periodic {
                axis.reach = 1;
            }
        }

        let bins: Vec<[i32; 3]> =
            coordinates.iter().map(|c| [0, 1, 2].map(|i| axes[i].bin(c[i]))).collect();
        let linear = |b: [i32; 3]| {
            ((b[0] as usize * axes[1].bins as usize) + b[1] as usize) * axes[2].bins as usize
                + b[2] as usize
        };
        let total = axes.iter().map(|a| a.bins as usize).product::<usize>();
        let mut start = vec![0_u32; total + 1];
        for &b in &bins {
            start[linear(b) + 1] += 1;
        }
        for i in 0..total {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut order = vec![0_u32; n];
        for (atom, &b) in bins.iter().enumerate() {
            let slot = &mut fill[linear(b)];
            order[*slot as usize] = atom as u32;
            *slot += 1;
        }
        let cartesian = coordinates.iter().map(|&c| frame * c).collect();
        Self { frame, axes, cartesian, shifts, bins, start, order }
    }

    fn linear(&self, b: [i32; 3]) -> usize {
        ((b[0] as usize * self.axes[1].bins as usize) + b[1] as usize) * self.axes[2].bins as usize
            + b[2] as usize
    }

    /// Pairs of atom `i` with atoms `j > i` and with its own images, at
    /// most `√limit` apart and not at one position.
    fn pairs_from(&self, i: usize, limit: f64, mut visit: impl FnMut(Pair)) {
        let [ax, ay, az] = self.axes;
        let home = self.bins[i];
        let here = self.cartesian[i];
        for ox in -ax.reach..=ax.reach {
            let Some((bx, ix)) = ax.step(home[0], ox) else { continue };
            for oy in -ay.reach..=ay.reach {
                let Some((by, iy)) = ay.step(home[1], oy) else { continue };
                for oz in -az.reach..=az.reach {
                    let Some((bz, iz)) = az.step(home[2], oz) else { continue };
                    let image = [ix, iy, iz];
                    let offset = self.frame * DVec3::new(ix.into(), iy.into(), iz.into());
                    let bin = self.linear([bx, by, bz]);
                    let atoms = &self.order[self.start[bin] as usize..self.start[bin + 1] as usize];
                    for &j in atoms {
                        let j = j as usize;
                        if j < i || (j == i && !lexicographically_positive(image)) {
                            continue;
                        }
                        let d2 = (self.cartesian[j] + offset - here).length_squared();
                        if d2 > limit || d2 < 1e-12 {
                            continue;
                        }
                        let (si, sj) = (self.shifts[i], self.shifts[j]);
                        let image = [0, 1, 2].map(|k| image[k] - sj[k] + si[k]);
                        visit(Pair { a: i as u32, b: j as u32, image, distance: d2.sqrt() });
                    }
                }
            }
        }
    }
}

struct Search<'a> {
    grid: &'a Grid,
    /// Squared `(min, max)` per species pair.
    ranges: &'a [Option<(f64, f64)>],
    k: usize,
    species: &'a [u8],
    sites: &'a [u32],
    occupancies: &'a [f32],
}

impl Search<'_> {
    /// Bonds from atom `i` to atoms `j > i`, and to its own images.
    fn around(&self, i: usize, found: &mut Vec<FoundBond>) {
        let grid = self.grid;
        let [ax, ay, az] = grid.axes;
        let home = grid.bins[i];
        let here = grid.cartesian[i];
        let row = self.species[i] as usize * self.k;
        for ox in -ax.reach..=ax.reach {
            let Some((bx, ix)) = ax.step(home[0], ox) else { continue };
            for oy in -ay.reach..=ay.reach {
                let Some((by, iy)) = ay.step(home[1], oy) else { continue };
                for oz in -az.reach..=az.reach {
                    let Some((bz, iz)) = az.step(home[2], oz) else { continue };
                    let image = [ix, iy, iz];
                    let offset = grid.frame * DVec3::new(ix.into(), iy.into(), iz.into());
                    let bin = grid.linear([bx, by, bz]);
                    let atoms = &grid.order[grid.start[bin] as usize..grid.start[bin + 1] as usize];
                    for &j in atoms {
                        let j = j as usize;
                        if j < i || (j == i && !lexicographically_positive(image)) {
                            continue;
                        }
                        let Some((lo, hi)) = self.ranges[row + self.species[j] as usize] else {
                            continue;
                        };
                        let d2 = (grid.cartesian[j] + offset - here).length_squared();
                        if d2 <= lo || d2 > hi || self.alternatives(i, j) {
                            continue;
                        }
                        if let Some(image) = self.original_image(i, j, image) {
                            found.push(FoundBond { a: i as u32, b: j as u32, image });
                        }
                    }
                }
            }
        }
    }

    /// Two partially occupied atoms of one site: alternative positions.
    fn alternatives(&self, i: usize, j: usize) -> bool {
        self.sites[i] == self.sites[j] && self.occupancies[i] < 1.0 && self.occupancies[j] < 1.0
    }

    /// The image relative to the atoms' positions as given, not wrapped.
    fn original_image(&self, i: usize, j: usize, image: [i32; 3]) -> Option<[i16; 3]> {
        let (si, sj) = (self.grid.shifts[i], self.grid.shifts[j]);
        let mut out = [0_i16; 3];
        for axis in 0..3 {
            let value = i64::from(image[axis]) - i64::from(sj[axis]) + i64::from(si[axis]);
            out[axis] = i16::try_from(value).ok()?;
        }
        Some(out)
    }
}

fn lexicographically_positive(image: [i32; 3]) -> bool {
    image.iter().find(|&&v| v != 0).is_some_and(|&v| v > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Lattice, LatticeParameters, Site};

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn crystal(parameters: LatticeParameters, atoms: &[(&str, [f64; 3])]) -> Structure {
        let lattice = Lattice::from_parameters(parameters).unwrap();
        let mut s = Structure::crystal("test", lattice);
        for &(symbol, fract) in atoms {
            let site = s.element_site(el(symbol));
            s.push_atom(lattice.to_cartesian(DVec3::from(fract)), site);
        }
        s
    }

    fn srtio3() -> Structure {
        crystal(
            LatticeParameters::cubic(3.905),
            &[
                ("Sr", [0.0, 0.0, 0.0]),
                ("Ti", [0.5, 0.5, 0.5]),
                ("O", [0.0, 0.5, 0.5]),
                ("O", [0.5, 0.0, 0.5]),
                ("O", [0.5, 0.5, 0.0]),
            ],
        )
    }

    /// Every bond twice (once from each end), by brute force over images.
    fn brute_force(s: &Structure, rules: &BondRules, reach: i16) -> Vec<FoundBond> {
        let ionic = s.atoms.elements().iter().any(|e| e.is_anion_former());
        let positions = s.atoms.positions();
        let elements = s.atoms.elements();
        let mut out = Vec::new();
        for i in 0..positions.len() {
            for j in i..positions.len() {
                let Some((lo, hi)) = rules.range(elements[i], elements[j], ionic) else {
                    continue;
                };
                let range = if s.lattice.is_some() { -reach..=reach } else { 0..=0 };
                for x in range.clone() {
                    for y in range.clone() {
                        for z in range.clone() {
                            let image = [x, y, z];
                            if j == i && !lexicographically_positive(image.map(i32::from)) {
                                continue;
                            }
                            let bond = FoundBond { a: i as u32, b: j as u32, image };
                            let d = bond.far_end(s).distance(positions[i]);
                            if d > lo && d <= hi {
                                out.push(bond);
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn sorted(mut bonds: Vec<FoundBond>) -> Vec<FoundBond> {
        bonds.sort_by_key(|b| (b.a, b.b, b.image));
        bonds
    }

    #[test]
    fn srtio3_bonds_titanium_and_strontium_to_oxygen_only() {
        let s = srtio3();
        let bonds = find_bonds(&s, &BondRules::default());
        let pair_count = |a: &str, b: &str| {
            bonds
                .iter()
                .filter(|bond| {
                    let (x, y) =
                        (s.atoms.elements()[bond.a as usize], s.atoms.elements()[bond.b as usize]);
                    (x == el(a) && y == el(b)) || (x == el(b) && y == el(a))
                })
                .count()
        };
        assert_eq!(pair_count("Ti", "O"), 6, "TiO6 octahedron");
        assert_eq!(pair_count("Sr", "O"), 12, "SrO12 cuboctahedron");
        assert_eq!(bonds.len(), 18, "no Sr–Ti or O–O bonds");
        for bond in &bonds {
            let d = bond.far_end(&s).distance(s.atoms.positions()[bond.a as usize]);
            assert!(d > 1.9 && d < 2.8, "{bond:?} is {d} Å");
        }
    }

    #[test]
    fn a_chain_bonds_to_its_own_image_once() {
        // H2 chain along a: one atom per cell, 0.74 Å apart.
        let s = crystal(
            LatticeParameters { a: 0.74, b: 5.0, c: 5.0, alpha: 90.0, beta: 90.0, gamma: 90.0 },
            &[("H", [0.0, 0.0, 0.0])],
        );
        let bonds = find_bonds(&s, &BondRules::default());
        assert_eq!(bonds, [FoundBond { a: 0, b: 0, image: [1, 0, 0] }]);
    }

    #[test]
    fn thin_cells_reach_several_images() {
        // bcc Fe: a = 2.87 Å is shorter than the Fe–Fe cutoff (3.04 Å), so
        // the search must look two cells away: 8 + 6 neighbours per atom.
        let s = crystal(
            LatticeParameters::cubic(2.87),
            &[("Fe", [0.0, 0.0, 0.0]), ("Fe", [0.5, 0.5, 0.5])],
        );
        let bonds = find_bonds(&s, &BondRules::default());
        assert_eq!(bonds.len(), 14);
        assert_eq!(sorted(bonds), sorted(brute_force(&s, &BondRules::default(), 2)));
    }

    #[test]
    fn molecules_bond_without_images() {
        let mut water = Structure::molecule("water");
        for (symbol, p) in
            [("O", [0.0, 0.0, 0.0]), ("H", [0.757, 0.586, 0.0]), ("H", [-0.757, 0.586, 0.0])]
        {
            let site = water.element_site(el(symbol));
            water.push_atom(DVec3::from(p), site);
        }
        let bonds = find_bonds(&water, &BondRules::default());
        assert_eq!(
            sorted(bonds),
            [FoundBond { a: 0, b: 1, image: [0; 3] }, FoundBond { a: 0, b: 2, image: [0; 3] }]
        );
    }

    #[test]
    fn images_refer_to_positions_as_given() {
        // The O sits one cell over (fractional x = 1.48); its bond to Ti
        // must still come out 1.95 Å long.
        let s = crystal(
            LatticeParameters::cubic(3.905),
            &[("Ti", [0.5, 0.5, 0.5]), ("O", [1.0, 0.5, 0.5])],
        );
        let bonds = find_bonds(&s, &BondRules::default());
        assert_eq!(bonds.len(), 2);
        for bond in &bonds {
            let d = bond.far_end(&s).distance(s.atoms.positions()[bond.a as usize]);
            assert!((d - 1.9525).abs() < 1e-9, "{bond:?}: {d}");
        }
    }

    #[test]
    fn alternatives_and_mixed_sites_do_not_bond() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(10.0)).unwrap();
        let mut s = Structure::crystal("disorder", lattice);
        // A split carbon site: two half-occupied positions 1.3 Å apart.
        let split = s.add_site(Site::new("C1", Element::C).with_occupancy(0.5));
        s.push_atom(DVec3::new(1.0, 1.0, 1.0), split);
        s.push_atom(DVec3::new(2.3, 1.0, 1.0), split);
        // A mixed Fe/Mg site: two atoms at one position.
        let fe = s.add_site(Site::new("Fe1", el("Fe")).with_occupancy(0.5));
        let mg = s.add_site(Site::new("Mg1", el("Mg")).with_occupancy(0.5));
        s.push_atom(DVec3::new(5.0, 5.0, 5.0), fe);
        s.push_atom(DVec3::new(5.0, 5.0, 5.0), mg);
        assert!(find_bonds(&s, &BondRules::default()).is_empty());
    }

    #[test]
    fn rules_can_switch_pairs_off_and_on() {
        let mut rules = BondRules::default();
        assert!(rules.range(el("Sr"), el("Ti"), true).is_none(), "ionic heuristic");
        assert!(rules.range(el("Cu"), el("Cu"), false).is_some(), "metals bond in metals");
        rules.pairs.push(BondRule::new(el("Ti"), el("O"), 0.0, 0.0));
        assert!(rules.range(el("O"), el("Ti"), true).is_none(), "a later rule wins");
        rules.pairs.push(BondRule::new(el("Sr"), el("Ti"), 3.0, 3.5));
        assert_eq!(rules.range(el("Ti"), el("Sr"), true), Some((3.0, 3.5)));
    }

    /// A small deterministic random generator for the comparison test.
    fn lcg(state: &mut u64) -> f64 {
        *state =
            state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (*state >> 11) as f64 / (1_u64 << 53) as f64
    }

    #[test]
    fn cell_list_matches_brute_force_in_oblique_cells() {
        let mut state = 7_u64;
        let elements = ["C", "O", "H", "N", "Si", "Fe", "Na"];
        let mut compared = 0;
        for case in 0..12 {
            let parameters = LatticeParameters {
                a: 3.0 + 6.0 * lcg(&mut state),
                b: 3.0 + 6.0 * lcg(&mut state),
                c: 3.0 + 6.0 * lcg(&mut state),
                alpha: 70.0 + 40.0 * lcg(&mut state),
                beta: 70.0 + 40.0 * lcg(&mut state),
                gamma: 70.0 + 40.0 * lcg(&mut state),
            };
            let Ok(lattice) = Lattice::from_parameters(parameters) else { continue };
            let mut s = Structure::crystal("random", lattice);
            for _ in 0..(5 + case * 3) {
                let symbol = elements[(lcg(&mut state) * elements.len() as f64) as usize];
                let site = s.element_site(el(symbol));
                // Some atoms outside the cell, to exercise wrapping.
                let f = DVec3::new(lcg(&mut state), lcg(&mut state), lcg(&mut state)) * 3.0 - 1.0;
                s.push_atom(lattice.to_cartesian(f), site);
            }
            let rules = BondRules::default();
            let found = sorted(find_bonds(&s, &rules));
            // Cells are at least ~2.8 Å thick and bonds under 3.4 Å, so
            // images up to ±4 cover every bond of atoms within ±2 cells.
            let expected = sorted(brute_force(&s, &rules, 5));
            assert_eq!(found, expected, "case {case}: {parameters:?}");
            compared += found.len();
        }
        assert!(compared > 100, "only {compared} bonds compared");
    }

    #[test]
    fn pairs_within_a_long_cutoff_match_brute_force() {
        let mut state = 11_u64;
        let mut compared = 0;
        for case in 0..6 {
            let parameters = LatticeParameters {
                a: 3.0 + 4.0 * lcg(&mut state),
                b: 3.0 + 4.0 * lcg(&mut state),
                c: 3.0 + 4.0 * lcg(&mut state),
                alpha: 70.0 + 40.0 * lcg(&mut state),
                beta: 70.0 + 40.0 * lcg(&mut state),
                gamma: 70.0 + 40.0 * lcg(&mut state),
            };
            let Ok(lattice) = Lattice::from_parameters(parameters) else { continue };
            let mut s = Structure::crystal("random", lattice);
            for _ in 0..(3 + case) {
                let site = s.element_site(el("O"));
                let f = DVec3::new(lcg(&mut state), lcg(&mut state), lcg(&mut state)) * 3.0 - 1.0;
                s.push_atom(lattice.to_cartesian(f), site);
            }
            // A cutoff two or three times the cell, as the RDF uses.
            let cutoff = 9.0;
            let mut found = fold_pairs(
                &s,
                cutoff,
                Vec::new,
                |found: &mut Vec<_>, pair: Pair| found.push((pair.a, pair.b, pair.image)),
                |mut a, b| {
                    a.extend(b);
                    a
                },
            );
            found.sort_unstable();
            let positions = s.atoms.positions();
            let mut expected = Vec::new();
            let reach = 9;
            for i in 0..positions.len() {
                for j in i..positions.len() {
                    for x in -reach..=reach {
                        for y in -reach..=reach {
                            for z in -reach..=reach {
                                let image = [x, y, z];
                                if j == i && !lexicographically_positive(image) {
                                    continue;
                                }
                                let shift =
                                    lattice.matrix() * DVec3::new(x.into(), y.into(), z.into());
                                let d = (positions[j] + shift).distance(positions[i]);
                                if d <= cutoff && d > 1e-6 {
                                    expected.push((i as u32, j as u32, image));
                                }
                            }
                        }
                    }
                }
            }
            expected.sort_unstable();
            assert_eq!(found, expected, "case {case}: {parameters:?}");
            compared += found.len();
        }
        assert!(compared > 1000, "only {compared} pairs compared");
    }

    #[test]
    fn slabs_wrap_only_periodic_axes() {
        let mut s = crystal(LatticeParameters::cubic(3.905), &[("Ti", [0.5, 0.5, 0.5])]);
        s.pbc = [true, true, false];
        let site = s.element_site(Element::O);
        let lattice = s.lattice.unwrap();
        // O above and below the Ti along c; the one at z = -0.5 would be the
        // periodic image of z = 0.5 but c is not periodic.
        s.push_atom(lattice.to_cartesian(DVec3::new(0.5, 0.5, 1.0)), site);
        s.push_atom(lattice.to_cartesian(DVec3::new(0.5, 0.5, 0.0)), site);
        s.push_atom(lattice.to_cartesian(DVec3::new(1.0, 0.5, 0.5)), site);
        let bonds = find_bonds(&s, &BondRules::default());
        // Ti to both O along c (no images), and to the O along a and its
        // image at x = 0.
        assert_eq!(bonds.len(), 4, "{bonds:?}");
        assert!(bonds.iter().all(|b| b.image[2] == 0));
    }

    #[test]
    fn pair_rules_can_be_edited_and_reset() {
        let sr = Element::from_symbol("Sr").unwrap();
        let ti = Element::from_symbol("Ti").unwrap();
        let mut rules = BondRules::default();
        assert!(rules.is_default_pair(sr, Element::O) && rules.is_default_pair(sr, ti));
        rules.set_pair(BondRule::new(Element::O, sr, 2.0, 3.0));
        assert_eq!(rules.range(sr, Element::O, true), Some((2.0, 3.0)));
        assert!(!rules.is_default_pair(sr, Element::O));
        assert_eq!(rules.pairs.iter().filter(|r| r.matches(sr, Element::O)).count(), 1);
        // A pair without a default rule: bonded now, unbonded again after a reset.
        rules.set_pair(BondRule::new(sr, ti, 0.4, 3.5));
        assert_eq!(rules.range(sr, ti, true), Some((0.4, 3.5)));
        rules.reset_pair(sr, ti);
        assert_eq!(rules.range(sr, ti, true), None);
        rules.reset_pair(sr, Element::O);
        assert_eq!(rules, BondRules { pairs: rules.pairs.clone(), ..BondRules::default() });
        assert!(rules.is_default_pair(sr, Element::O));
        assert_eq!(default_pair(ti, Element::O).map(|r| r.max), Some(1.815 + 0.85));
    }
}
