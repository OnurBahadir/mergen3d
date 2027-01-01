//! What the 3D view shows of a structure: which atoms, at which periodic
//! images, joined by which bonds.
//!
//! - Crystals are shown inside a [`Boundary`], a range of fractional
//!   coordinates (0–1 along each axis by default). Atoms on the faces, edges
//!   and corners of the range appear on every side, as in crystallography
//!   textbooks.
//! - Atoms sharing a position (mixed sites, `Fe0.5Mg0.5`) become one sphere;
//!   [`DisplayModel::mixed_members`] lists them for pie-chart drawing.
//! - Bonds are drawn between shown spheres. [`Completion`] can add atoms
//!   beyond the boundary: bonded neighbours, or whole molecules.

use std::borrow::Cow;
use std::collections::HashMap;

use glam::DVec3;
use rayon::prelude::*;

use crate::bonds::FoundBond;
use crate::{Lattice, Structure};

/// Fractional coordinate range shown along a, b and c.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boundary {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Default for Boundary {
    fn default() -> Self {
        Self { min: [0.0; 3], max: [1.0; 3] }
    }
}

/// Atoms within this distance (in fractional units) outside the boundary
/// still count as inside, so 0.99999 shows at both faces.
const BOUNDARY_TOLERANCE: f64 = 1e-3;

/// Atoms added beyond the boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Completion {
    /// Only what lies inside the boundary.
    None,
    /// Also every atom bonded to an atom inside (one bond deep): complete
    /// coordination shells.
    Neighbours,
    /// Also the rest of every molecule that reaches inside. Extended
    /// frameworks, chains and layers are not grown.
    #[default]
    Molecules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DisplayOptions {
    pub boundary: Boundary,
    pub completion: Completion,
}

/// One drawn sphere: an atom (or the atoms of a mixed site) at one image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplaySphere {
    /// Cartesian position in Å.
    pub position: DVec3,
    /// The first atom at this position; see [`DisplayModel::mixed_members`].
    pub atom: u32,
    /// Lattice translation from the atom's stored position.
    pub image: [i16; 3],
    /// Inside the boundary, rather than added by completion.
    pub inside: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplayModel {
    pub spheres: Vec<DisplaySphere>,
    /// Pairs of indices into `spheres`.
    pub bonds: Vec<[u32; 2]>,
    /// For atoms sharing a position: the first atom and all of them.
    mixed: Vec<(u32, Vec<u32>)>,
}

impl DisplayModel {
    /// The atoms drawn by the sphere whose first atom is `atom`, if it
    /// holds more than one (a mixed site); `None` means `atom` alone.
    pub fn mixed_members(&self, atom: u32) -> Option<&[u32]> {
        let i = self.mixed.binary_search_by_key(&atom, |(first, _)| *first).ok()?;
        Some(&self.mixed[i].1)
    }

    /// Whether any sphere holds more than one atom.
    pub fn has_mixed_sites(&self) -> bool {
        !self.mixed.is_empty()
    }

    /// Adds the spheres and bonds of `other`, whose atoms are numbered
    /// from `atom_offset` here, with positions moved by `place`.
    pub fn append(
        &mut self,
        other: &DisplayModel,
        atom_offset: u32,
        place: impl Fn(DVec3) -> DVec3,
    ) {
        let sphere_offset = self.spheres.len() as u32;
        self.spheres.extend(other.spheres.iter().map(|s| DisplaySphere {
            position: place(s.position),
            atom: s.atom + atom_offset,
            ..*s
        }));
        self.bonds.extend(other.bonds.iter().map(|b| b.map(|i| i + sphere_offset)));
        self.mixed.extend(other.mixed.iter().map(|(first, members)| {
            (first + atom_offset, members.iter().map(|m| m + atom_offset).collect())
        }));
        self.mixed.sort_unstable_by_key(|(first, _)| *first);
    }
}

/// Builds the display model. `bonds` are the structure's bonds (found or
/// explicit) with images relative to the stored positions.
pub fn build(structure: &Structure, bonds: &[FoundBond], options: &DisplayOptions) -> DisplayModel {
    build_from_sites(structure, bonds, options, None)
}

/// As [`build`], but with `sites`, each atom has the copies inside the
/// boundary that an atom at its site (fractional coordinates) would have,
/// wherever the atom itself is. An atom that vibrates about a face of the
/// cell so stays drawn on both sides.
pub fn build_from_sites(
    structure: &Structure,
    bonds: &[FoundBond],
    options: &DisplayOptions,
    sites: Option<&[DVec3]>,
) -> DisplayModel {
    let atoms = &structure.atoms;
    let n = atoms.len();
    let (leader, mixed) = shared_positions(structure);

    // Bonds between leaders, each once, forward (a < b, or a self-image
    // with a positive translation). Found bonds usually are already, and
    // are then used as they are.
    let ready = mixed.is_empty()
        && bonds.par_iter().all(|&b| orient(b) == b && !(b.a == b.b && b.image == [0; 3]));
    let forward: Cow<'_, [FoundBond]> = if ready {
        Cow::Borrowed(bonds)
    } else {
        let mut forward: Vec<FoundBond> = bonds
            .par_iter()
            .filter_map(|bond| {
                let (a, b) = (leader[bond.a as usize], leader[bond.b as usize]);
                if a == b && bond.image == [0; 3] {
                    return None;
                }
                Some(orient(FoundBond { a, b, image: bond.image }))
            })
            .collect();
        if !mixed.is_empty() {
            forward.par_sort_unstable_by_key(|b| (b.a, b.b, b.image));
            forward.dedup();
        }
        Cow::Owned(forward)
    };

    let Some(lattice) = structure.lattice.filter(|_| structure.is_periodic()) else {
        // Molecules: every atom once, every bond.
        let spheres: Vec<DisplaySphere> = (0..n as u32)
            .filter(|&i| leader[i as usize] == i)
            .map(|i| DisplaySphere {
                position: atoms.positions()[i as usize],
                atom: i,
                image: [0; 3],
                inside: true,
            })
            .collect();
        let mut index = vec![u32::MAX; n];
        for (s, sphere) in spheres.iter().enumerate() {
            index[sphere.atom as usize] = s as u32;
        }
        let bonds = forward
            .iter()
            .filter(|b| b.image == [0; 3])
            .map(|b| [index[b.a as usize], index[b.b as usize]])
            .collect();
        return DisplayModel { spheres, bonds, mixed };
    };

    // The images inside the boundary and the bond graph are independent.
    let molecules = options.completion == Completion::Molecules;
    let (mut spheres, (adjacency, components)) = rayon::join(
        || inside_boundary(structure, &lattice, &leader, &options.boundary, sites),
        || {
            rayon::join(
                || Adjacency::new(n, &forward),
                || molecules.then(|| Components::new(n, &forward)),
            )
        },
    );
    let inside = spheres.len();
    match (options.completion, components) {
        (Completion::Neighbours, _) => {
            add_neighbours(&mut spheres, &adjacency, structure, &lattice);
        }
        (Completion::Molecules, Some(components)) => {
            add_molecules(&mut spheres, components, &adjacency, structure, &lattice);
        }
        _ => {}
    }
    // Spheres inside come ordered by atom and image already; only spheres
    // added beyond the boundary need a sort.
    let spheres = if spheres.len() == inside { spheres } else { sort_by_atom(spheres, n) };
    let bonds = bonds_between(&spheres, &forward, n);
    DisplayModel { spheres, bonds, mixed }
}

/// Writes a bond so that it runs forward: `a < b`, or a positive image.
fn orient(bond: FoundBond) -> FoundBond {
    let flip = bond.a > bond.b
        || (bond.a == bond.b && bond.image.iter().find(|&&v| v != 0).is_some_and(|&v| v < 0));
    if flip { FoundBond { a: bond.b, b: bond.a, image: bond.image.map(|v| -v) } } else { bond }
}

/// For each atom, the first atom at the same position (itself if alone),
/// and the groups of atoms that share a position.
fn shared_positions(structure: &Structure) -> (Vec<u32>, Vec<(u32, Vec<u32>)>) {
    let atoms = &structure.atoms;
    let mut leader: Vec<u32> = (0..atoms.len() as u32).collect();
    // Only partly occupied atoms can share a position.
    let mut groups: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
    for (i, (&p, &occupancy)) in atoms.positions().iter().zip(atoms.occupancies()).enumerate() {
        if occupancy < 1.0 {
            let key = [p.x, p.y, p.z].map(|v| (v * 1e4).round() as i64);
            groups.entry(key).or_default().push(i as u32);
        }
    }
    let mut mixed: Vec<(u32, Vec<u32>)> =
        groups.into_values().filter(|g| g.len() > 1).map(|g| (g[0], g)).collect();
    mixed.sort_unstable_by_key(|(first, _)| *first);
    for (first, group) in &mixed {
        for &atom in group {
            leader[atom as usize] = *first;
        }
    }
    (leader, mixed)
}

/// Every image of every leader atom inside the boundary, going by `sites` if
/// given.
fn inside_boundary(
    structure: &Structure,
    lattice: &Lattice,
    leader: &[u32],
    boundary: &Boundary,
    sites: Option<&[DVec3]>,
) -> Vec<DisplaySphere> {
    let positions = structure.atoms.positions();
    let periodic = structure.pbc;
    let translations = [lattice.a(), lattice.b(), lattice.c()];
    (0..positions.len() as u32)
        .into_par_iter()
        .filter(|&i| leader[i as usize] == i)
        .flat_map_iter(|i| {
            let p = positions[i as usize];
            let f = sites.map_or_else(|| lattice.to_fractional(p), |s| s[i as usize]);
            // Images along each axis whose coordinate falls in the range.
            let ranges = [0, 1, 2].map(|axis| {
                if !periodic[axis] {
                    return 0..=0;
                }
                let lo = (boundary.min[axis] - BOUNDARY_TOLERANCE - f[axis]).ceil();
                let hi = (boundary.max[axis] + BOUNDARY_TOLERANCE - f[axis]).floor();
                let clamp = |v: f64| v.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
                clamp(lo)..=clamp(hi)
            });
            let mut out = Vec::new();
            for x in ranges[0].clone() {
                for y in ranges[1].clone() {
                    for z in ranges[2].clone() {
                        let image = [x, y, z];
                        out.push(DisplaySphere {
                            position: p + translate(&translations, image),
                            atom: i,
                            image,
                            inside: true,
                        });
                    }
                }
            }
            out
        })
        .collect()
}

fn translate(translations: &[DVec3; 3], image: [i16; 3]) -> DVec3 {
    translations[0] * f64::from(image[0])
        + translations[1] * f64::from(image[1])
        + translations[2] * f64::from(image[2])
}

fn add(image: [i16; 3], delta: [i16; 3]) -> [i16; 3] {
    [0, 1, 2].map(|i| image[i].saturating_add(delta[i]))
}

/// Bonds of each atom in both directions: `(neighbour, image)` with the
/// neighbour at its stored position plus `image`.
#[derive(Debug)]
struct Adjacency {
    start: Vec<u32>,
    links: Vec<(u32, [i16; 3])>,
}

impl Adjacency {
    fn new(n: usize, forward: &[FoundBond]) -> Self {
        let mut start = vec![0_u32; n + 1];
        for bond in forward {
            start[bond.a as usize + 1] += 1;
            start[bond.b as usize + 1] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut links = vec![(0, [0; 3]); start[n] as usize];
        for bond in forward {
            let slot = &mut fill[bond.a as usize];
            links[*slot as usize] = (bond.b, bond.image);
            *slot += 1;
            let slot = &mut fill[bond.b as usize];
            links[*slot as usize] = (bond.a, bond.image.map(|v| -v));
            *slot += 1;
        }
        Self { start, links }
    }

    fn of(&self, atom: u32) -> &[(u32, [i16; 3])] {
        &self.links[self.start[atom as usize] as usize..self.start[atom as usize + 1] as usize]
    }
}

/// Spheres keyed by `(atom, image)`, for checking what is already shown.
fn shown(spheres: &[DisplaySphere]) -> std::collections::HashSet<(u32, [i16; 3])> {
    spheres.iter().map(|s| (s.atom, s.image)).collect()
}

/// Adds every bonded neighbour of the spheres inside that is not shown yet.
///
/// The spheres inside come grouped by atom (see [`inside_boundary`]), so
/// "is it shown?" is a look through the few images of one atom; the work
/// runs in parallel and only the new spheres, found near the boundary,
/// are sorted and deduplicated.
fn add_neighbours(
    spheres: &mut Vec<DisplaySphere>,
    adjacency: &Adjacency,
    structure: &Structure,
    lattice: &Lattice,
) {
    let n = structure.atoms.len();
    debug_assert!(spheres.windows(2).all(|w| w[0].atom <= w[1].atom));
    let mut first = vec![0_u32; n + 1];
    for s in spheres.iter() {
        first[s.atom as usize + 1] += 1;
    }
    for i in 0..n {
        first[i + 1] += first[i];
    }
    let inside: &[DisplaySphere] = spheres;
    let is_shown = |atom: u32, image: [i16; 3]| {
        inside[first[atom as usize] as usize..first[atom as usize + 1] as usize]
            .iter()
            .any(|s| s.image == image)
    };
    let mut new: Vec<(u32, [i16; 3])> = inside
        .par_iter()
        .flat_map_iter(|s| {
            adjacency.of(s.atom).iter().filter_map(move |&(neighbour, delta)| {
                let at = add(s.image, delta);
                (!is_shown(neighbour, at)).then_some((neighbour, at))
            })
        })
        .collect();
    new.par_sort_unstable();
    new.dedup();
    let translations = [lattice.a(), lattice.b(), lattice.c()];
    let positions = structure.atoms.positions();
    spheres.extend(new.into_iter().map(|(atom, image)| DisplaySphere {
        position: positions[atom as usize] + translate(&translations, image),
        atom,
        image,
        inside: false,
    }));
}

/// Union–find over atoms that also tracks each atom's lattice translation
/// relative to its component's root, to tell molecules from frameworks.
#[derive(Debug)]
struct Components {
    parent: Vec<u32>,
    /// Image of the atom relative to its parent.
    offset: Vec<[i32; 3]>,
    /// Per root: the component connects to its own translated copy.
    extended: Vec<bool>,
    /// Per root: the number of atoms under it, to keep trees shallow.
    size: Vec<u32>,
    /// Scratch space for `find`.
    path: Vec<u32>,
}

impl Components {
    fn new(n: usize, forward: &[FoundBond]) -> Self {
        let mut c = Self {
            parent: (0..n as u32).collect(),
            offset: vec![[0; 3]; n],
            extended: vec![false; n],
            size: vec![1; n],
            path: Vec::new(),
        };
        for bond in forward {
            c.join(bond.a, bond.b, bond.image.map(i32::from));
        }
        c
    }

    /// Root of `x` and the image of `x` relative to it.
    fn find(&mut self, x: u32) -> (u32, [i32; 3]) {
        // Walk up, then point the whole path at the root.
        self.path.clear();
        let mut node = x;
        while self.parent[node as usize] != node {
            self.path.push(node);
            node = self.parent[node as usize];
        }
        let root = node;
        // Offsets accumulate from the root downwards.
        let mut total = [0_i32; 3];
        for &step in self.path.iter().rev() {
            let o = self.offset[step as usize];
            total = [0, 1, 2].map(|i| total[i] + o[i]);
            self.parent[step as usize] = root;
            self.offset[step as usize] = total;
        }
        (root, if root == x { [0; 3] } else { self.offset[x as usize] })
    }

    /// Records that `b` sits at `a`'s image plus `image`.
    fn join(&mut self, a: u32, b: u32, image: [i32; 3]) {
        let (ra, oa) = self.find(a);
        let (rb, ob) = self.find(b);
        let want = [0, 1, 2].map(|i| oa[i] + image[i]);
        if ra == rb {
            if want != ob {
                self.extended[ra as usize] = true;
            }
            return;
        }
        // rb sits at `want - ob` relative to ra; hang the smaller tree
        // under the larger one.
        let shift = [0, 1, 2].map(|i| want[i] - ob[i]);
        let (root, child, offset) = if self.size[ra as usize] >= self.size[rb as usize] {
            (ra, rb, shift)
        } else {
            (rb, ra, shift.map(|v| -v))
        };
        self.parent[child as usize] = root;
        self.offset[child as usize] = offset;
        self.size[root as usize] += self.size[child as usize];
        self.extended[root as usize] |= self.extended[child as usize];
    }
}

fn add_molecules(
    spheres: &mut Vec<DisplaySphere>,
    mut components: Components,
    adjacency: &Adjacency,
    structure: &Structure,
    lattice: &Lattice,
) {
    let n = structure.atoms.len();
    // Members of each component, with their image relative to the root.
    let mut members: HashMap<u32, Vec<(u32, [i32; 3])>> = HashMap::new();
    for atom in 0..n as u32 {
        if adjacency.of(atom).is_empty() {
            continue; // isolated atoms have nothing to complete
        }
        let (root, offset) = components.find(atom);
        if !components.extended[root as usize] {
            members.entry(root).or_default().push((atom, offset));
        }
    }
    if members.is_empty() {
        return;
    }
    // Each molecule copy reaching inside, as (root, image of the root).
    let mut copies = std::collections::HashSet::new();
    for sphere in spheres.iter() {
        let (root, offset) = components.find(sphere.atom);
        if members.contains_key(&root) {
            let root_image = [0, 1, 2].map(|i| i32::from(sphere.image[i]) - offset[i]);
            copies.insert((root, root_image));
        }
    }
    let translations = [lattice.a(), lattice.b(), lattice.c()];
    let positions = structure.atoms.positions();
    let mut seen = shown(spheres);
    let mut copies: Vec<_> = copies.into_iter().collect();
    copies.sort_unstable();
    for (root, root_image) in copies {
        for &(atom, offset) in &members[&root] {
            let image = [0, 1, 2].map(|i| {
                (root_image[i] + offset[i]).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
            });
            if seen.insert((atom, image)) {
                spheres.push(DisplaySphere {
                    position: positions[atom as usize] + translate(&translations, image),
                    atom,
                    image,
                    inside: false,
                });
            }
        }
    }
}

/// Orders spheres by atom (then image) with a counting sort.
fn sort_by_atom(spheres: Vec<DisplaySphere>, n: usize) -> Vec<DisplaySphere> {
    let mut start = vec![0_usize; n + 1];
    for s in &spheres {
        start[s.atom as usize + 1] += 1;
    }
    for i in 0..n {
        start[i + 1] += start[i];
    }
    let mut out: Vec<Option<DisplaySphere>> = vec![None; spheres.len()];
    for s in spheres {
        let slot = &mut start[s.atom as usize];
        out[*slot] = Some(s);
        *slot += 1;
    }
    let mut out: Vec<DisplaySphere> =
        out.into_iter().map(|s| s.expect("every slot filled")).collect();
    // Images of one atom are few; order them for deterministic output.
    let mut begin = 0;
    while begin < out.len() {
        let atom = out[begin].atom;
        let end = begin + out[begin..].iter().take_while(|s| s.atom == atom).count();
        out[begin..end].sort_unstable_by_key(|s| s.image);
        begin = end;
    }
    out
}

/// Bonds whose both ends are shown, as sphere index pairs.
fn bonds_between(spheres: &[DisplaySphere], forward: &[FoundBond], n: usize) -> Vec<[u32; 2]> {
    // spheres are sorted by atom: first[atom]..first[atom + 1].
    let mut first = vec![0_u32; n + 1];
    for s in spheres {
        first[s.atom as usize + 1] += 1;
    }
    for i in 0..n {
        first[i + 1] += first[i];
    }
    let of = |atom: u32| first[atom as usize] as usize..first[atom as usize + 1] as usize;
    forward
        .par_iter()
        .flat_map_iter(|bond| {
            let ends = of(bond.b);
            of(bond.a).filter_map(move |s| {
                let want = add(spheres[s].image, bond.image);
                ends.clone().find(|&t| spheres[t].image == want).map(|t| [s as u32, t as u32])
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bonds::{BondRules, find_bonds};
    use crate::{Element, LatticeParameters, Site};

    fn crystal(a: f64, atoms: &[(&str, [f64; 3])]) -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap();
        let mut s = Structure::crystal("test", lattice);
        for &(symbol, fract) in atoms {
            let site = s.element_site(Element::from_symbol(symbol).unwrap());
            s.push_atom(lattice.to_cartesian(DVec3::from(fract)), site);
        }
        s
    }

    fn srtio3() -> Structure {
        crystal(
            3.905,
            &[
                ("Sr", [0.0, 0.0, 0.0]),
                ("Ti", [0.5, 0.5, 0.5]),
                ("O", [0.0, 0.5, 0.5]),
                ("O", [0.5, 0.0, 0.5]),
                ("O", [0.5, 0.5, 0.0]),
            ],
        )
    }

    fn model(s: &Structure, completion: Completion) -> DisplayModel {
        let bonds = find_bonds(s, &BondRules::default());
        build(s, &bonds, &DisplayOptions { completion, ..DisplayOptions::default() })
    }

    fn count(model: &DisplayModel, s: &Structure, symbol: &str) -> usize {
        let element = Element::from_symbol(symbol).unwrap();
        model.spheres.iter().filter(|sp| s.atoms.elements()[sp.atom as usize] == element).count()
    }

    #[test]
    fn unit_cell_shows_atoms_on_every_face() {
        let s = srtio3();
        let m = model(&s, Completion::None);
        assert_eq!(count(&m, &s, "Sr"), 8, "corners");
        assert_eq!(count(&m, &s, "Ti"), 1, "body center");
        assert_eq!(count(&m, &s, "O"), 6, "face centers");
        // Ti–O: 6. Each corner Sr reaches the 3 face-center O around it: 24.
        assert_eq!(m.bonds.len(), 30);
        for &[a, b] in &m.bonds {
            let d = m.spheres[a as usize].position.distance(m.spheres[b as usize].position);
            assert!(d < 2.8, "{d}");
        }
    }

    #[test]
    fn atoms_keep_the_copies_of_their_sites() {
        let rest = srtio3();
        let at_rest = model(&rest, Completion::None);
        // Every atom a little off: those on faces are in or out of the cell.
        let mut moved = rest.clone();
        let sites: Vec<DVec3> = {
            let lattice = rest.lattice.unwrap();
            rest.atoms.positions().iter().map(|&p| lattice.to_fractional(p)).collect()
        };
        for (i, p) in moved.atoms.positions_mut().iter_mut().enumerate() {
            *p += DVec3::new(0.1, -0.08, 0.06) * if i % 2 == 0 { 1.0 } else { -1.0 };
        }
        let bonds = find_bonds(&moved, &BondRules::default());
        let options = DisplayOptions { completion: Completion::None, ..DisplayOptions::default() };
        assert!(build(&moved, &bonds, &options).spheres.len() < at_rest.spheres.len());
        let held = build_from_sites(&moved, &bonds, &options, Some(&sites));
        let keys = |m: &DisplayModel| -> Vec<(u32, [i16; 3])> {
            m.spheres.iter().map(|s| (s.atom, s.image)).collect()
        };
        assert_eq!(keys(&held), keys(&at_rest));
        // Drawn where the atoms are, not at their sites.
        for (s, r) in held.spheres.iter().zip(&at_rest.spheres) {
            assert!((s.position.distance(r.position) - 0.1414).abs() < 1e-3);
        }
    }

    #[test]
    fn frameworks_are_not_grown_by_molecule_completion() {
        let s = srtio3();
        assert_eq!(model(&s, Completion::Molecules), model(&s, Completion::None));
    }

    #[test]
    fn neighbour_completion_fills_coordination_shells() {
        let s = srtio3();
        let m = model(&s, Completion::Neighbours);
        // Each of the 8 corner Sr now has all 12 O neighbours.
        let sr = Element::from_symbol("Sr").unwrap();
        for (index, sphere) in m.spheres.iter().enumerate() {
            if s.atoms.elements()[sphere.atom as usize] == sr {
                let bonds = m.bonds.iter().filter(|b| b.contains(&(index as u32))).count();
                assert_eq!(bonds, 12);
            }
        }
        assert!(m.spheres.iter().any(|sp| !sp.inside));
    }

    #[test]
    fn spheres_come_ordered_by_atom_and_image() {
        // Unsorted spheres are taken as they come when nothing is added,
        // so every completion must give the order of a full sort.
        let molecules = crystal(10.0, &[("O", [0.95, 0.5, 0.5]), ("H", [0.04, 0.5, 0.5])]);
        for s in [srtio3(), molecules] {
            for completion in [Completion::None, Completion::Neighbours, Completion::Molecules] {
                let m = model(&s, completion);
                let keys: Vec<_> = m.spheres.iter().map(|s| (s.atom, s.image)).collect();
                let mut sorted = keys.clone();
                sorted.sort_unstable();
                sorted.dedup();
                assert_eq!(keys, sorted, "{completion:?}");
            }
        }
    }

    #[test]
    fn molecules_crossing_the_cell_are_made_whole() {
        // An O–H pair (a hydroxide "molecule") split across the a face.
        let s = crystal(10.0, &[("O", [0.95, 0.5, 0.5]), ("H", [0.04, 0.5, 0.5])]);
        let whole = model(&s, Completion::Molecules);
        let cut = model(&s, Completion::None);
        assert_eq!(cut.bonds.len(), 0, "the halves lie on opposite faces");
        // Both copies (the one reaching in at x≈0.95 and at x≈0.04) appear whole.
        assert_eq!(whole.bonds.len(), 2);
        assert_eq!(whole.spheres.len(), 4);
        for &[a, b] in &whole.bonds {
            let d = whole.spheres[a as usize].position.distance(whole.spheres[b as usize].position);
            assert!((d - 0.9).abs() < 1e-9);
        }
    }

    #[test]
    fn appended_models_keep_their_own_numbers() {
        let sphere = |x: f64, atom: u32| DisplaySphere {
            position: DVec3::new(x, 0.0, 0.0),
            atom,
            image: [0; 3],
            inside: true,
        };
        let mut a = DisplayModel {
            spheres: vec![sphere(0.0, 0), sphere(1.0, 1)],
            bonds: vec![[0, 1]],
            mixed: Vec::new(),
        };
        let b = DisplayModel {
            spheres: vec![sphere(0.0, 0), sphere(2.0, 2)],
            bonds: vec![[0, 1]],
            mixed: vec![(0, vec![0, 1])],
        };
        a.append(&b, 5, |p| p + DVec3::Z);
        assert_eq!(a.spheres.len(), 4);
        assert_eq!(a.spheres[3].atom, 7);
        assert_eq!(a.spheres[3].position, DVec3::new(2.0, 0.0, 1.0));
        assert_eq!(a.bonds, [[0, 1], [2, 3]]);
        assert_eq!(a.mixed_members(5), Some(&[5, 6][..]));
        assert_eq!(a.mixed_members(0), None);
    }

    #[test]
    fn mixed_sites_draw_one_sphere_with_all_members() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let mut s = Structure::crystal("mixed", lattice);
        let fe =
            s.add_site(Site::new("Fe1", Element::from_symbol("Fe").unwrap()).with_occupancy(0.6));
        let mg =
            s.add_site(Site::new("Mg1", Element::from_symbol("Mg").unwrap()).with_occupancy(0.4));
        let o = s.add_site(Site::new("O1", Element::O));
        s.push_atom(DVec3::new(2.0, 2.0, 2.0), fe);
        s.push_atom(DVec3::new(2.0, 2.0, 2.0), mg);
        s.push_atom(DVec3::new(2.0, 2.0, 0.0), o);
        let m = model(&s, Completion::None);
        // One sphere for Fe/Mg; O at z = 0 and z = 1 (two faces).
        assert_eq!(m.spheres.len(), 3);
        assert_eq!(m.mixed_members(0), Some(&[0, 1][..]));
        assert_eq!(m.mixed_members(2), None);
        assert!(m.has_mixed_sites());
        // Fe–O and Mg–O to each O merge into one bond per O.
        assert_eq!(m.bonds.len(), 2);
    }

    #[test]
    fn molecules_without_cells_keep_every_bond() {
        let mut water = Structure::molecule("water");
        for (symbol, p) in
            [("O", [0.0, 0.0, 0.0]), ("H", [0.757, 0.586, 0.0]), ("H", [-0.757, 0.586, 0.0])]
        {
            let site = water.element_site(Element::from_symbol(symbol).unwrap());
            water.push_atom(DVec3::from(p), site);
        }
        let m = model(&water, Completion::Molecules);
        assert_eq!(m.spheres.len(), 3);
        assert_eq!(m.bonds.len(), 2);
    }

    #[test]
    fn larger_boundaries_show_more_cells() {
        let s = srtio3();
        let bonds = find_bonds(&s, &BondRules::default());
        let options = DisplayOptions {
            boundary: Boundary { min: [0.0; 3], max: [2.0; 3] },
            completion: Completion::None,
        };
        let m = build(&s, &bonds, &options);
        assert_eq!(m.spheres.iter().filter(|sp| sp.atom == 1).count(), 8, "Ti in 2×2×2 cells");
        assert_eq!(m.spheres.iter().filter(|sp| sp.atom == 0).count(), 27, "Sr on the 3×3×3 grid");
    }
}
