//! Interfaces: a film stacked on a substrate with matching surface cells
//! (Zur and McGill's lattice matching).
//!
//! Both structures are taken by their a–b face (make slabs first). The
//! search runs through supercells of both faces up to a largest area and
//! keeps pairs whose reduced cells agree in lengths and angle within the
//! tolerances. The interface is one P1 structure: the substrate, a gap,
//! the film, vacuum; the strain goes to the film, the substrate or both.

use std::collections::{HashMap, HashSet};

use glam::{DMat2, DVec2, DVec3};

use crate::build::{self, BuildError};
use crate::cell::{self, CellChange, MAX_ATOMS};
use crate::edit::{Edit, ReplaceContents};
use crate::lattice::Lattice;
use crate::structure::{Atoms, Column, ColumnData, Structure};

/// How a search for matching cells runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchOptions {
    /// Largest substrate supercell area (Å²).
    pub max_area: f64,
    /// Largest length mismatch (fraction, 0.03 = 3 %).
    pub length_tolerance: f64,
    /// Largest angle mismatch (degrees).
    pub angle_tolerance: f64,
    /// Most matches returned.
    pub max_results: usize,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self { max_area: 400.0, length_tolerance: 0.03, angle_tolerance: 1.0, max_results: 100 }
    }
}

/// A pair of supercells whose faces match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Match {
    /// Rows: the matched cell's a′ and b′ in the substrate's a and b.
    pub substrate: [[i32; 2]; 2],
    /// The same for the film.
    pub film: [[i32; 2]; 2],
    /// Area of the matched substrate cell (Å²).
    pub area: f64,
    /// Strain that brings the film onto the substrate: a′ and b′ lengths
    /// (fractions) and the angle between them (degrees).
    pub strain: [f64; 3],
    /// Angle (degrees) from the substrate's a to the film's a once matched.
    pub twist: f64,
    /// Atoms of the interface.
    pub atoms: usize,
}

impl Match {
    /// The larger length strain (fraction).
    pub fn max_strain(&self) -> f64 {
        self.strain[0].abs().max(self.strain[1].abs())
    }

    /// Supercells of each face in the substrate's and film's cells.
    pub fn multiples(&self) -> (i32, i32) {
        (det2(self.substrate), det2(self.film))
    }
}

fn det2(m: [[i32; 2]; 2]) -> i32 {
    m[0][0] * m[1][1] - m[0][1] * m[1][0]
}

/// A crystal's a–b face in its own plane: a along x, the normal (a × b)
/// along z.
#[derive(Clone, Copy, Debug)]
struct Face {
    a: DVec2,
    b: DVec2,
    e1: DVec3,
    e2: DVec3,
    normal: DVec3,
    area: f64,
}

impl Face {
    fn of(lattice: &Lattice) -> Self {
        let [a, b, _] = lattice.vectors();
        let normal = a.cross(b).normalize();
        let e1 = a.normalize();
        let e2 = normal.cross(e1);
        let flat = |v: DVec3| DVec2::new(v.dot(e1), v.dot(e2));
        Self { a: flat(a), b: flat(b), e1, e2, normal, area: a.cross(b).length() }
    }

    fn vector(&self, m: [i64; 2]) -> DVec2 {
        self.a * m[0] as f64 + self.b * m[1] as f64
    }
}

/// A supercell of a face, Lagrange-reduced: |u| ≤ |v|, γ in [90°, 120°],
/// right-handed.
#[derive(Clone, Copy, Debug)]
struct Reduced {
    m: [[i64; 2]; 2],
    u: DVec2,
    v: DVec2,
    lu: f64,
    lv: f64,
    gamma: f64,
}

fn reduce(face: &Face, mut m: [[i64; 2]; 2]) -> Reduced {
    let sub = |a: [i64; 2], b: [i64; 2], k: i64| [a[0] - k * b[0], a[1] - k * b[1]];
    for _ in 0..10_000 {
        if face.vector(m[1]).length_squared() < face.vector(m[0]).length_squared() {
            m.swap(0, 1);
        }
        let (u, v) = (face.vector(m[0]), face.vector(m[1]));
        let k = (u.dot(v) / u.length_squared()).round();
        let next = sub(m[1], m[0], k as i64);
        // Stop once a step no longer shortens v (ties at |u·v| = |u|²/2
        // would swing back and forth).
        if k == 0.0 || face.vector(next).length_squared() >= v.length_squared() * (1.0 - 1e-12) {
            break;
        }
        m[1] = next;
    }
    let (u, v) = (face.vector(m[0]), face.vector(m[1]));
    if u.dot(v) > 1e-9 * u.length() * v.length() {
        m[0] = [-m[0][0], -m[0][1]];
    }
    if face.vector(m[0]).perp_dot(face.vector(m[1])) < 0.0 {
        m.swap(0, 1);
    }
    let (u, v) = (face.vector(m[0]), face.vector(m[1]));
    Reduced { m, u, v, lu: u.length(), lv: v.length(), gamma: u.angle_to(v).abs().to_degrees() }
}

/// Right-handed bases of the same lattice with the same lengths and angle
/// as `cell`'s (the cell itself first): its rotations.
fn same_metric(face: &Face, cell: &Reduced) -> Vec<[[i64; 2]; 2]> {
    let [u, v] = cell.m;
    let add = |a: [i64; 2], b: [i64; 2], k: i64| [a[0] + k * b[0], a[1] + k * b[1]];
    let neg = |a: [i64; 2]| [-a[0], -a[1]];
    let short = [u, v, add(u, v, 1), add(u, v, -1)];
    let short: Vec<[i64; 2]> = short.iter().flat_map(|&m| [m, neg(m)]).collect();
    let (lu, lv) = (cell.lu, cell.lv);
    let area = cell.u.perp_dot(cell.v);
    let close = |x: f64, y: f64| (x - y).abs() <= 1e-6 * y.max(1.0);
    let mut out = vec![cell.m];
    for &p in &short {
        for &q in &short {
            let (pv, qv) = (face.vector(p), face.vector(q));
            if close(pv.length(), lu)
                && close(qv.length(), lv)
                && close(pv.perp_dot(qv), area)
                && !out.contains(&[p, q])
            {
                out.push([p, q]);
            }
        }
    }
    out
}

/// Every sublattice of index `n` (Hermite form [[a, b], [0, d]], ad = n,
/// 0 ≤ b < d), reduced, shortest first.
fn supercells(face: &Face, n: i64) -> Vec<Reduced> {
    let mut out = Vec::new();
    for a in 1..=n {
        if n % a != 0 {
            continue;
        }
        let d = n / a;
        for b in 0..d {
            out.push(reduce(face, [[a, b], [0, d]]));
        }
    }
    out.sort_by(|x, y| x.lu.total_cmp(&y.lu));
    out
}

/// Pairs of supercells of the two faces that match, smallest area first,
/// then least strain. Symmetry-equivalent pairs (same multiples and
/// strain) are listed once, with the smallest twist.
pub fn find_matches(
    substrate: &Structure,
    film: &Structure,
    options: &MatchOptions,
) -> Result<Vec<Match>, BuildError> {
    let (sl, fl) = (
        substrate.lattice.ok_or(BuildError::NotCrystal)?,
        film.lattice.ok_or(BuildError::NotCrystal)?,
    );
    if substrate.atoms.is_empty() || film.atoms.is_empty() {
        return Err(BuildError::Nothing);
    }
    let (sf, ff) = (Face::of(&sl), Face::of(&fl));
    let tolerance = options.length_tolerance.max(0.0);
    let area_slack = (1.0 + tolerance).powi(2) - 1.0 + 1e-9;
    let max_s = (options.max_area / sf.area + 1e-9).floor() as i64;
    let max_f = (options.max_area * (1.0 + area_slack) / ff.area + 1e-9).floor() as i64;
    if max_s < 1 || max_f < 1 {
        return Ok(Vec::new());
    }
    let mut film_cells: HashMap<i64, Vec<Reduced>> = HashMap::new();
    // Each match with the map taking the film's face onto the substrate's.
    let mut best: HashMap<(i64, i64, [i64; 3]), (Match, DMat2)> = HashMap::new();
    for i in 1..=max_s {
        let substrate_area = sf.area * i as f64;
        let lo = ((substrate_area * (1.0 - area_slack)) / ff.area).ceil().max(1.0) as i64;
        let hi = (((substrate_area * (1.0 + area_slack)) / ff.area).floor() as i64).min(max_f);
        if lo > hi {
            continue;
        }
        let substrate_cells = supercells(&sf, i);
        for j in lo..=hi {
            let cells = film_cells.entry(j).or_insert_with(|| supercells(&ff, j));
            for s in &substrate_cells {
                // Film cells whose shorter side is within the tolerance.
                let from = cells.partition_point(|f| f.lu < s.lu / (1.0 + tolerance) - 1e-9);
                let to =
                    cells.partition_point(|f| f.lu <= s.lu / (1.0 - tolerance).max(1e-9) + 1e-9);
                for f in &cells[from..to.max(from)] {
                    let strain = [s.lu / f.lu - 1.0, s.lv / f.lv - 1.0, s.gamma - f.gamma];
                    if strain[0].abs() > tolerance
                        || strain[1].abs() > tolerance
                        || strain[2].abs() > options.angle_tolerance
                    {
                        continue;
                    }
                    // Of the film cell's bases with the same metric (its
                    // lattice's rotations), the one turning it least.
                    let to = DMat2::from_cols(s.u, s.v);
                    let (film_m, twist, map) = same_metric(&ff, f)
                        .into_iter()
                        .map(|m| {
                            let from = DMat2::from_cols(ff.vector(m[0]), ff.vector(m[1]));
                            let map = to * from.inverse();
                            (m, sf.a.angle_to(map * ff.a).to_degrees(), map)
                        })
                        .min_by(|x, y| x.1.abs().total_cmp(&y.1.abs()).then(y.1.total_cmp(&x.1)))
                        .expect("the cell's own basis");
                    let found = Match {
                        substrate: s.m.map(|r| r.map(|x| x as i32)),
                        film: film_m.map(|r| r.map(|x| x as i32)),
                        area: substrate_area,
                        strain,
                        twist,
                        atoms: substrate.atoms.len() * i as usize + film.atoms.len() * j as usize,
                    };
                    let key = (i, j, strain.map(|x| (x * 1e5).round() as i64));
                    let keep = best.get(&key).is_none_or(|(old, _)| {
                        (twist.abs(), twist) < (old.twist.abs() - 1e-9, old.twist)
                    });
                    if keep {
                        best.insert(key, (found, map));
                    }
                }
            }
        }
    }
    let mut found: Vec<(Match, DMat2)> = best.into_values().collect();
    // A match with the same map as a smaller one is a supercell of it (both
    // lie in the one lattice of coinciding points): only the smallest stays.
    found.sort_by(|a, b| a.0.area.total_cmp(&b.0.area));
    let mut maps: HashSet<[i64; 4]> = HashSet::new();
    let mut out: Vec<Match> = found
        .into_iter()
        .filter(|(_, map)| maps.insert(map.to_cols_array().map(|x| (x * 1e5).round() as i64)))
        .map(|(m, _)| m)
        .collect();
    out.sort_by(|a, b| {
        a.atoms
            .cmp(&b.atoms)
            .then(a.max_strain().total_cmp(&b.max_strain()))
            .then(a.strain[2].abs().total_cmp(&b.strain[2].abs()))
            .then(a.twist.abs().total_cmp(&b.twist.abs()))
            .then(a.substrate.cmp(&b.substrate))
            .then(a.film.cmp(&b.film))
    });
    out.truncate(options.max_results);
    Ok(out)
}

/// Which side takes the strain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StrainOn {
    /// The film is strained onto the substrate.
    #[default]
    Film,
    /// The substrate is strained onto the film.
    Substrate,
    /// Both meet halfway.
    Both,
}

/// How an interface is stacked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InterfaceSpec {
    /// From the top substrate atom to the bottom film atom (Å).
    pub gap: f64,
    /// Empty space above the film, up to the image of the substrate (Å).
    pub vacuum: f64,
    pub strain: StrainOn,
}

impl Default for InterfaceSpec {
    fn default() -> Self {
        Self { gap: 2.5, vacuum: 15.0, strain: StrainOn::Film }
    }
}

/// An interface and the strain each side took (lengths as fractions, angle
/// in degrees).
#[derive(Clone, Debug)]
pub struct Interface {
    pub structure: Structure,
    pub film_strain: [f64; 3],
    pub substrate_strain: [f64; 3],
}

/// Stacks `film` on `substrate` in the matched cells of `found`.
pub fn build_interface(
    substrate: &Structure,
    film: &Structure,
    found: &Match,
    spec: &InterfaceSpec,
) -> Result<Interface, BuildError> {
    if found.atoms > MAX_ATOMS {
        return Err(BuildError::TooMany(found.atoms));
    }
    let lift = |m: [[i32; 2]; 2]| [[m[0][0], m[0][1], 0], [m[1][0], m[1][1], 0], [0, 0, 1]];
    let bottom = cell::changed(substrate, &CellChange::integral(lift(found.substrate)))?;
    let top = cell::changed(film, &CellChange::integral(lift(found.film)))?;
    let (bf, tf) =
        (Face::of(&bottom.lattice.expect("a crystal")), Face::of(&top.lattice.expect("a crystal")));
    // Each face's matched cell in its own plane, a′ along x.
    let (su, sv, fu, fv) = (bf.a, bf.b, tf.a, tf.b);
    let (u, v) = match spec.strain {
        StrainOn::Film => (su, sv),
        StrainOn::Substrate => (fu, fv),
        StrainOn::Both => ((su + fu) * 0.5, (sv + fv) * 0.5),
    };
    let strain_of = |a: DVec2, b: DVec2| {
        [
            u.length() / a.length() - 1.0,
            v.length() / b.length() - 1.0,
            u.angle_to(v).abs().to_degrees() - a.angle_to(b).abs().to_degrees(),
        ]
    };
    let (sub_layer, sub_thick) = layer(&bottom, &bf);
    let (film_layer, film_thick) = layer(&top, &tf);
    let gap = spec.gap.max(0.0);
    let vacuum = spec.vacuum.max(0.0);
    let height = sub_thick + gap + film_thick + vacuum;
    let lattice = Lattice::new(
        DVec3::new(u.x, u.y, 0.0),
        DVec3::new(v.x, v.y, 0.0),
        DVec3::new(0.0, 0.0, height),
    )
    .map_err(|_| BuildError::Singular)?;
    let floor = 0.5 * vacuum;
    let mut atoms = Atoms::with_capacity(bottom.atoms.len() + top.atoms.len());
    for (index, &(fa, fb, z)) in sub_layer.iter().enumerate() {
        let (element, occupancy, site) = bottom.atoms.species(index);
        let position = lattice.to_cartesian(DVec3::new(fa, fb, 0.0)) + DVec3::Z * (floor + z);
        atoms.push(position, element, occupancy, site);
    }
    // Film sites follow the substrate's; clashing labels get new numbers.
    let mut sites = bottom.sites.clone();
    let offset = sites.len() as u32;
    for site in &top.sites {
        let mut site = site.clone();
        if sites.iter().any(|s| s.label == site.label) {
            site.label = build::next_label(&sites, site.element);
        }
        sites.push(site);
    }
    let base = floor + sub_thick + gap;
    for (index, &(fa, fb, z)) in film_layer.iter().enumerate() {
        let (element, occupancy, site) = top.atoms.species(index);
        let position = lattice.to_cartesian(DVec3::new(fa, fb, 0.0)) + DVec3::Z * (base + z);
        atoms.push(position, element, occupancy, site + offset);
    }
    // Displacement tensors turn with each face into the new cell.
    let substrate_sites = bottom.sites.len();
    for (index, site) in sites.iter_mut().enumerate() {
        if let Some(u) = site.u_aniso {
            let (face, from) = if index < substrate_sites {
                (&bf, bottom.lattice.expect("a crystal"))
            } else {
                (&tf, top.lattice.expect("a crystal"))
            };
            let turn = glam::DMat3::from_cols(face.e1, face.e2, face.normal).transpose();
            let cartesian = turn * build::u_cartesian(&from, u) * turn.transpose();
            site.u_aniso = Some(build::u_in_cell(&lattice, cartesian));
        }
    }
    let sites = build::prune_sites(&sites, &mut atoms);
    let columns =
        merged_columns(&bottom.columns, bottom.atoms.len(), &top.columns, top.atoms.len());
    let title = match (substrate.title.is_empty(), film.title.is_empty()) {
        (false, false) => format!("{} / {}", substrate.title, film.title),
        _ => substrate.title.clone(),
    };
    let structure = Structure {
        title,
        lattice: Some(lattice),
        pbc: [true; 3],
        sites,
        atoms,
        bonds: Vec::new(),
        symmetry: Some(build::p1_symmetry()),
        columns,
        info: substrate.info.clone(),
    };
    Ok(Interface { structure, film_strain: strain_of(fu, fv), substrate_strain: strain_of(su, sv) })
}

/// Each atom's in-plane fractions and height above the layer's lowest
/// atom, and the layer's thickness. Heights wrap across the cell so that a
/// slab cut by the boundary stays whole: the widest empty band is taken as
/// the vacuum.
fn layer(structure: &Structure, face: &Face) -> (Vec<(f64, f64, f64)>, f64) {
    let lattice = structure.lattice.expect("a crystal");
    let period = lattice.volume() / face.area;
    let (a3, b3) =
        (face.e1 * face.a.x + face.e2 * face.a.y, face.e1 * face.b.x + face.e2 * face.b.y);
    let positions = structure.atoms.positions();
    let heights: Vec<f64> =
        positions.iter().map(|p| p.dot(face.normal).rem_euclid(period)).collect();
    let mut sorted = heights.clone();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let (mut widest, mut floor) = (f64::NEG_INFINITY, sorted[0]);
    for i in 0..n {
        let next = if i + 1 < n { sorted[i + 1] } else { sorted[0] + period };
        if next - sorted[i] > widest {
            widest = next - sorted[i];
            floor = next.rem_euclid(period);
        }
    }
    let flat = DMat2::from_cols(
        DVec2::new(a3.dot(face.e1), a3.dot(face.e2)),
        DVec2::new(b3.dot(face.e1), b3.dot(face.e2)),
    );
    let to_fraction = flat.inverse();
    let mut thickness: f64 = 0.0;
    let out = positions
        .iter()
        .zip(&heights)
        .map(|(&p, &h)| {
            let z = (h - floor).rem_euclid(period);
            let z = if z > period - 1e-9 { 0.0 } else { z };
            thickness = thickness.max(z);
            let f = to_fraction * DVec2::new(p.dot(face.e1), p.dot(face.e2));
            (f.x.rem_euclid(1.0), f.y.rem_euclid(1.0), z)
        })
        .collect();
    (out, thickness)
}

/// Per-atom columns of two stacked structures (`na` atoms, then `nb`).
/// A column only one side has gets defaults on the other; same-named
/// columns of different kinds keep the first side's.
fn merged_columns(a: &[Column], na: usize, b: &[Column], nb: usize) -> Vec<Column> {
    let rows_a: Vec<Option<usize>> = (0..na).map(Some).chain((0..nb).map(|_| None)).collect();
    let rows_b: Vec<Option<usize>> = (0..na).map(|_| None).chain((0..nb).map(Some)).collect();
    let mut out = build::gather_columns(a, &rows_a);
    for column in build::gather_columns(b, &rows_b) {
        match out.iter_mut().find(|c| c.name == column.name) {
            Some(existing) => splice(existing, &column, na),
            None => out.push(column),
        }
    }
    out
}

/// Takes the rows from `na` on of `from` into `into`, if they are alike.
fn splice(into: &mut Column, from: &Column, na: usize) {
    match (&mut into.data, &from.data) {
        (ColumnData::Real { width: w, values }, ColumnData::Real { width, values: v })
            if w == width =>
        {
            values[na * *w..].clone_from_slice(&v[na * *w..]);
        }
        (ColumnData::Integer { width: w, values }, ColumnData::Integer { width, values: v })
            if w == width =>
        {
            values[na * *w..].clone_from_slice(&v[na * *w..]);
        }
        (ColumnData::Logical { width: w, values }, ColumnData::Logical { width, values: v })
            if w == width =>
        {
            values[na * *w..].clone_from_slice(&v[na * *w..]);
        }
        (ColumnData::Text(values), ColumnData::Text(v)) => {
            values[na..].clone_from_slice(&v[na..]);
        }
        _ => {}
    }
}

/// The edit's name: "Make interface, 3 × 2 substrate cells".
pub fn interface_description(found: &Match) -> String {
    let (s, f) = found.multiples();
    format!("Make interface ({s} substrate, {f} film cells)")
}

/// Replaces the substrate with the interface (see [`build_interface`]).
pub fn make_interface(
    substrate: &Structure,
    film: &Structure,
    found: &Match,
    spec: &InterfaceSpec,
) -> Result<(Box<dyn Edit>, Interface), BuildError> {
    let interface = build_interface(substrate, film, found, spec)?;
    let edit = ReplaceContents::new(interface_description(found), interface.structure.clone());
    Ok((Box::new(edit), interface))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Element;
    use crate::lattice::LatticeParameters;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    /// A one-atom-thick sheet with the given in-plane cell, in a 20 Å box.
    fn sheet(a: f64, b: f64, gamma: f64, atoms: &[(&str, [f64; 2])], z: f64) -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a,
            b,
            c: 20.0,
            alpha: 90.0,
            beta: 90.0,
            gamma,
        })
        .unwrap();
        let mut s = Structure::crystal("sheet", lattice);
        for &(symbol, [x, y]) in atoms {
            let site = s.element_site(el(symbol));
            s.push_atom(lattice.to_cartesian(DVec3::new(x, y, z)), site);
        }
        s
    }

    fn graphene() -> Structure {
        let mut s =
            sheet(2.46, 2.46, 120.0, &[("C", [0.0, 0.0]), ("C", [1.0 / 3.0, 2.0 / 3.0])], 0.5);
        s.title = "graphene".into();
        s
    }

    fn hbn() -> Structure {
        let mut s =
            sheet(2.504, 2.504, 120.0, &[("B", [0.0, 0.0]), ("N", [1.0 / 3.0, 2.0 / 3.0])], 0.5);
        s.title = "hBN".into();
        s
    }

    #[test]
    fn identical_faces_match_one_to_one() {
        let g = graphene();
        let matches = find_matches(&g, &g, &MatchOptions::default()).unwrap();
        let first = matches[0];
        assert_eq!(first.multiples(), (1, 1));
        assert!(first.max_strain() < 1e-12 && first.strain[2].abs() < 1e-9);
        assert!(first.twist.abs() < 1e-9);
        assert_eq!(first.atoms, 4);
        // Larger cells follow, sorted by size.
        assert!(matches.windows(2).all(|w| w[0].atoms <= w[1].atoms));
    }

    #[test]
    fn graphene_on_boron_nitride_strains_the_film() {
        let options = MatchOptions { length_tolerance: 0.03, ..MatchOptions::default() };
        let matches = find_matches(&hbn(), &graphene(), &options).unwrap();
        let first = matches[0];
        // 1:1 with +1.8 % strain on graphene.
        assert_eq!(first.multiples(), (1, 1));
        assert!((first.strain[0] - (2.504 / 2.46 - 1.0)).abs() < 1e-9);
        // Its supercells (2:2, 3:3…, the same map) are not listed again.
        let same = |m: &Match| {
            (m.strain[0] - first.strain[0]).abs() < 1e-9
                && (m.strain[1] - first.strain[1]).abs() < 1e-9
                && (m.twist - first.twist).abs() < 1e-9
        };
        assert_eq!(matches.iter().filter(|m| same(m)).count(), 1);
        // A tighter tolerance needs a bigger cell (≈ 56 × 55).
        let tight =
            MatchOptions { length_tolerance: 0.002, max_area: 400.0, ..MatchOptions::default() };
        let matches = find_matches(&hbn(), &graphene(), &tight).unwrap();
        assert!(matches.iter().all(|m| m.max_strain() <= 0.002 && m.area <= 400.0 + 1e-9));
        assert!(matches.iter().all(|m| m.multiples().0 > 1));
    }

    #[test]
    fn square_on_hexagonal_finds_a_rectangular_match() {
        // A 3 Å square sheet on a 2.5 Å hexagonal one: hexagonal cells
        // contain rectangles a × a√3; 5 × 3 (12.5 × 12.99) ≈ 4 × 4 (12 × 12)?
        // Not within 3 %; but 6 × 2√3·... let the search tell.
        let square = sheet(3.0, 3.0, 90.0, &[("Cu", [0.0, 0.0])], 0.5);
        let hexagonal = sheet(2.5, 2.5, 120.0, &[("Zn", [0.0, 0.0])], 0.5);
        let options = MatchOptions { max_area: 200.0, ..MatchOptions::default() };
        let matches = find_matches(&hexagonal, &square, &options).unwrap();
        assert!(!matches.is_empty());
        for m in &matches {
            assert!(m.max_strain() <= 0.03 + 1e-12 && m.strain[2].abs() <= 1.0 + 1e-9);
            assert!(m.area <= 200.0 + 1e-9);
            // The matched cells really have these strains.
            let (s, f) =
                (Face::of(&hexagonal.lattice.unwrap()), Face::of(&square.lattice.unwrap()));
            let su = s.vector(m.substrate[0].map(i64::from));
            let fu = f.vector(m.film[0].map(i64::from));
            assert!((su.length() / fu.length() - 1.0 - m.strain[0]).abs() < 1e-9);
        }
    }

    #[test]
    fn interfaces_stack_substrate_gap_film_and_vacuum() {
        let sub = hbn();
        let film = graphene();
        let matches = find_matches(&sub, &film, &MatchOptions::default()).unwrap();
        let spec = InterfaceSpec { gap: 3.3, vacuum: 15.0, strain: StrainOn::Film };
        let made = build_interface(&sub, &film, &matches[0], &spec).unwrap();
        let s = &made.structure;
        assert_eq!(s.atoms.len(), 4);
        assert_eq!(s.title, "hBN / graphene");
        let lattice = s.lattice.unwrap();
        assert!((lattice.c().z - (3.3 + 15.0)).abs() < 1e-9);
        assert!((lattice.a().length() - 2.504).abs() < 1e-9, "the substrate keeps its cell");
        let z: Vec<f64> = s.atoms.positions().iter().map(|p| p.z).collect();
        assert!((z[2] - z[0] - 3.3).abs() < 1e-9 && (z[1] - z[0]).abs() < 1e-9);
        assert!((made.film_strain[0] - (2.504 / 2.46 - 1.0)).abs() < 1e-9);
        assert!(made.substrate_strain[0].abs() < 1e-12);
        // Sites from both, labels unique.
        let labels: Vec<&str> = s.sites.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["B", "N", "C"]);
        // Shared strain meets halfway.
        let both = build_interface(
            &sub,
            &film,
            &matches[0],
            &InterfaceSpec { strain: StrainOn::Both, ..spec },
        )
        .unwrap();
        let a = both.structure.lattice.unwrap().a().length();
        assert!((a - (2.504 + 2.46) / 2.0).abs() < 1e-9);
        assert!(both.film_strain[0] > 0.0 && both.substrate_strain[0] < 0.0);
    }

    #[test]
    fn clashing_labels_are_renumbered_and_columns_merge() {
        let mut sub = sheet(3.0, 3.0, 90.0, &[("O", [0.0, 0.0]), ("O", [0.5, 0.5])], 0.95);
        sub.sites[0].label = "O1".into();
        sub.columns.push(Column {
            name: "forces".into(),
            data: ColumnData::Real { width: 1, values: vec![1.0, 2.0] },
        });
        let mut film = sheet(3.0, 3.0, 90.0, &[("O", [0.0, 0.0])], 0.02);
        film.sites[0].label = "O1".into();
        film.columns.push(Column {
            name: "forces".into(),
            data: ColumnData::Real { width: 1, values: vec![7.0] },
        });
        film.columns.push(Column { name: "tag".into(), data: ColumnData::Text(vec!["x".into()]) });
        let found = find_matches(&sub, &film, &MatchOptions::default()).unwrap()[0];
        let made = build_interface(&sub, &film, &found, &InterfaceSpec::default()).unwrap();
        let s = &made.structure;
        let labels: Vec<&str> = s.sites.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["O1", "O2"]);
        match &s.column("forces").unwrap().data {
            ColumnData::Real { values, .. } => assert_eq!(values, &[1.0, 2.0, 7.0]),
            other => panic!("{other:?}"),
        }
        match &s.column("tag").unwrap().data {
            ColumnData::Text(values) => assert_eq!(values, &["", "", "x"]),
            other => panic!("{other:?}"),
        }
        // The substrate sheet sat at the top of its box (z = 0.95) and the
        // film at the bottom (0.02): each is still one thin layer.
        let z: Vec<f64> = s.atoms.positions().iter().map(|p| p.z).collect();
        assert!((z[0] - z[1]).abs() < 1e-9);
        assert!((z[2] - z[0] - InterfaceSpec::default().gap).abs() < 1e-9);
    }

    #[test]
    fn rotated_film_cell_reports_the_twist() {
        // The same hexagonal sheet, its cell turned by 30° and scaled √3: the
        // √3 × √3 R30° cell of the substrate matches it.
        let sub = graphene();
        let big = sheet(2.46 * 3f64.sqrt(), 2.46 * 3f64.sqrt(), 120.0, &[("C", [0.0, 0.0])], 0.5);
        let matches = find_matches(&sub, &big, &MatchOptions::default()).unwrap();
        let first = matches[0];
        assert_eq!(first.multiples(), (3, 1));
        assert!(first.max_strain() < 1e-9);
        assert!((first.twist.abs() - 30.0).abs() < 1e-6, "{}", first.twist);
        // The film cell is a real basis of the matched lattice.
        assert_eq!(det2(first.film), 1);
    }

    #[test]
    #[ignore = "timing"]
    fn search_is_fast() {
        let sub = hbn();
        let film = graphene();
        let start = std::time::Instant::now();
        let matches = find_matches(
            &sub,
            &film,
            &MatchOptions { length_tolerance: 0.005, ..MatchOptions::default() },
        )
        .unwrap();
        let elapsed = start.elapsed();
        println!("{} matches in {elapsed:?}", matches.len());
        assert!(elapsed.as_secs_f64() < 0.05);
    }
}
