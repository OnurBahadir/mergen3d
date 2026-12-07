//! Adsorption: sites on the top face of a slab and molecules placed on them.
//!
//! The top face lies under the widest empty band along the normal of the
//! cell's a–b face (the vacuum). Atoms within a depth below the topmost
//! one are the surface. Top sites sit on those atoms; bridge and hollow
//! sites come from a periodic Delaunay triangulation of the surface seen
//! from above (edge midpoints and triangle centres). A triangle with an
//! atom of the next layer beneath it is an hcp hollow, otherwise fcc;
//! triangles that share a circle (a square of atoms) make one four-fold
//! hollow. Sites with the same surroundings form a class.
//!
//! Adsorbates are small molecules with the atom that binds at the origin,
//! pointing up (+z). Placing one turns +z onto the surface normal, raises
//! the binding atom by covalent radii and adds the atoms in new site
//! groups, after reducing a structure with a space group to P1. The atoms
//! placed are marked in the [`ADSORBATE`] column, and the search for sites
//! leaves marked atoms out, so that the sites stay those of the bare
//! surface while molecules are added.

use std::collections::HashMap;

use glam::{DQuat, DVec2, DVec3};

use crate::build::{self, BuildError};
use crate::edit::{Edit, ReplaceContents};
use crate::element::Element;
use crate::lattice::Lattice;
use crate::structure::{Column, ColumnData, Site, Structure};

/// The per-atom column marking atoms placed as adsorbates (one flag each).
pub const ADSORBATE: &str = "adsorbate";

/// Narrowest empty band (Å) taken as vacuum above a surface.
pub const MIN_VACUUM: f64 = 3.0;

/// Most surface atoms a search takes.
pub const MAX_SURFACE: usize = 1000;

/// Surface atoms closer than this (Å) seen from above are one point (the
/// higher one counts).
const SAME_POINT: f64 = 0.3;

/// An atom of the next layer within this distance (Å, seen from above) of
/// a three-fold hollow makes it hcp.
const UNDER: f64 = 0.6;

/// Bridges longer than this times the shorter of their atoms' nearest
/// distances are gaps, not bridges.
const LONG_BRIDGE: f64 = 1.5;

/// Atoms within this distance (Å) of a site describe its surroundings.
const SHELL: f64 = 3.5;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum SiteError {
    #[error("a molecule has no surface")]
    NotCrystal,
    #[error("there are no atoms")]
    NoAtoms,
    #[error("no vacuum above the a–b face (the widest empty band is {0:.2} Å); make a slab first")]
    NoVacuum(f64),
    #[error("the surface has {0} atoms, more than the {MAX_SURFACE} a site search takes")]
    TooMany(usize),
}

/// Kinds of adsorption site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SiteKind {
    Top,
    Bridge,
    /// Three-fold hollow with no atom beneath in the next layer.
    Fcc,
    /// Three-fold hollow over an atom of the next layer.
    Hcp,
    /// Four-fold (or larger) hollow.
    Hollow,
}

impl SiteKind {
    pub const ALL: [SiteKind; 5] =
        [SiteKind::Top, SiteKind::Bridge, SiteKind::Fcc, SiteKind::Hcp, SiteKind::Hollow];

    pub fn name(self) -> &'static str {
        match self {
            SiteKind::Top => "top",
            SiteKind::Bridge => "bridge",
            SiteKind::Fcc => "fcc",
            SiteKind::Hcp => "hcp",
            SiteKind::Hollow => "hollow",
        }
    }

    /// Whether `word` (`top`, `bridge`, `hollow`, `fcc`, `hcp`) names this
    /// kind; `hollow` takes every hollow.
    pub fn matches(self, word: &str) -> bool {
        match word.to_ascii_lowercase().as_str() {
            "hollow" => matches!(self, SiteKind::Fcc | SiteKind::Hcp | SiteKind::Hollow),
            other => self.name() == other,
        }
    }
}

/// A place on the surface where an adsorbate may bind.
#[derive(Clone, Debug, PartialEq)]
pub struct AdsorptionSite {
    pub kind: SiteKind,
    /// On the surface (Cartesian, Å): over the site's atoms, at their mean
    /// height.
    pub position: DVec3,
    /// The surface atoms that make the site.
    pub atoms: Vec<u32>,
    /// Index into [`SurfaceSites::classes`].
    pub class: usize,
}

/// Sites with the same kind and surroundings.
#[derive(Clone, Debug, PartialEq)]
pub struct SiteClass {
    pub kind: SiteKind,
    /// `top Ti`, `bridge O–Ti`, `fcc Pt3`; numbered when two classes would
    /// read the same (`top O (2)`).
    pub label: String,
    /// Sites in the class.
    pub count: usize,
    /// Its first site.
    pub first: usize,
}

/// How the surface is found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteOptions {
    /// Atoms within this depth (Å) below the topmost one are the surface.
    pub depth: f64,
}

impl Default for SiteOptions {
    fn default() -> Self {
        Self { depth: 1.5 }
    }
}

/// The top face of a slab and its sites.
#[derive(Clone, Debug)]
pub struct SurfaceSites {
    /// Outward normal (unit): along a × b.
    pub normal: DVec3,
    /// The surface atoms.
    pub surface: Vec<u32>,
    pub sites: Vec<AdsorptionSite>,
    /// Classes ordered by kind, then by label.
    pub classes: Vec<SiteClass>,
}

impl SurfaceSites {
    /// The `n`-th class (from 1) of sites whose kind `word` names.
    pub fn class_of(&self, word: &str, n: usize) -> Option<&SiteClass> {
        self.classes.iter().filter(|c| c.kind.matches(word)).nth(n.checked_sub(1)?)
    }
}

/// A slab's frame: its a–b face flattened (a along x), heights along the
/// normal unwrapped so that the vacuum lies above the top face.
struct Frame {
    /// The atoms of the slab: not marked as adsorbates.
    kept: Vec<bool>,
    lattice: Lattice,
    e1: DVec3,
    e2: DVec3,
    normal: DVec3,
    /// Each atom's position moved by whole c so that it lies with the
    /// slab, and its height above the slab's floor.
    lifted: Vec<DVec3>,
    height: Vec<f64>,
    top: f64,
}

impl Frame {
    fn of(structure: &Structure) -> Result<Self, SiteError> {
        let lattice = structure.lattice.ok_or(SiteError::NotCrystal)?;
        let positions = structure.atoms.positions();
        if positions.is_empty() {
            return Err(SiteError::NoAtoms);
        }
        let kept: Vec<bool> = match structure.column(ADSORBATE).map(|c| &c.data) {
            Some(ColumnData::Logical { width: 1, values }) if values.len() == positions.len() => {
                values.iter().map(|&marked| !marked).collect()
            }
            _ => vec![true; positions.len()],
        };
        if !kept.contains(&true) {
            return Err(SiteError::NoAtoms);
        }
        let [a, b, c] = lattice.vectors();
        let normal = a.cross(b).normalize();
        let period = c.dot(normal).abs();
        let raw: Vec<f64> = positions.iter().map(|p| p.dot(normal)).collect();
        let mut sorted: Vec<f64> =
            raw.iter().zip(&kept).filter(|k| *k.1).map(|(h, _)| h.rem_euclid(period)).collect();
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
        if widest < MIN_VACUUM {
            return Err(SiteError::NoVacuum(widest.max(0.0)));
        }
        let up = if c.dot(normal) > 0.0 { c } else { -c };
        let mut lifted = Vec::with_capacity(n);
        let mut height = Vec::with_capacity(n);
        for (&p, &h) in positions.iter().zip(&raw) {
            let z = (h - floor).rem_euclid(period);
            let z = if z > period - 1e-9 { 0.0 } else { z };
            let turns = ((z + floor - h) / period).round();
            lifted.push(p + up * turns);
            height.push(z);
        }
        let top = height
            .iter()
            .zip(&kept)
            .filter(|k| *k.1)
            .map(|(&h, _)| h)
            .fold(f64::NEG_INFINITY, f64::max);
        let e1 = a.normalize();
        let e2 = normal.cross(e1);
        Ok(Self { kept, lattice, e1, e2, normal, lifted, height, top })
    }

    fn flat(&self, p: DVec3) -> DVec2 {
        DVec2::new(p.dot(self.e1), p.dot(self.e2))
    }

    /// In-plane fractions of a flat point along a and b.
    fn fractions(&self, q: DVec2) -> DVec2 {
        let [a, b, _] = self.lattice.vectors();
        let (fa, fb) = (self.flat(a), self.flat(b));
        let det = fa.perp_dot(fb);
        DVec2::new(q.perp_dot(fb) / det, fa.perp_dot(q) / det)
    }
}

/// Finds the top face of `structure` (a slab with vacuum above its a–b
/// face) and its adsorption sites.
pub fn find_sites(structure: &Structure, options: &SiteOptions) -> Result<SurfaceSites, SiteError> {
    let frame = Frame::of(structure)?;
    let depth = options.depth.max(0.0);
    let mut surface: Vec<u32> = (0..structure.atoms.len() as u32)
        .filter(|&i| frame.kept[i as usize] && frame.height[i as usize] >= frame.top - depth - 1e-9)
        .collect();
    // Highest first, so that a covered atom gives way to the one above it.
    surface.sort_by(|&x, &y| frame.height[y as usize].total_cmp(&frame.height[x as usize]));
    let [a, b, _] = frame.lattice.vectors();
    let (fa, fb) = (frame.flat(a), frame.flat(b));
    // Each surface point: its atom, where it lies seen from above (moved
    // into the cell) and the whole cells it was moved by.
    let mut points: Vec<(u32, DVec2)> = Vec::new();
    let mut shifts: Vec<DVec3> = Vec::new();
    for &atom in &surface {
        let q = frame.flat(frame.lifted[atom as usize]);
        let f = frame.fractions(q);
        let q = q - fa * f.x.floor() - fb * f.y.floor();
        let covered = points.iter().any(|&(_, p)| {
            let d = frame.fractions(q - p);
            let d = d - d.round();
            (fa * d.x + fb * d.y).length() < SAME_POINT
        });
        if !covered {
            points.push((atom, q));
            shifts.push(-(a * f.x.floor() + b * f.y.floor()));
        }
        if points.len() > MAX_SURFACE {
            return Err(SiteError::TooMany(surface.len()));
        }
    }
    surface.sort_unstable();
    let elements = structure.atoms.elements();

    // Tile the points with enough images around the cell for the
    // triangles near its edges.
    let margin = |v: DVec2, w: DVec2| (8.0 * w.length() / v.perp_dot(w).abs()).min(1.0);
    let (ma, mb) = (margin(fa, fb), margin(fb, fa));
    let mut tiled: Vec<(usize, [i32; 2], DVec2)> = Vec::new();
    for (k, &(_, q)) in points.iter().enumerate() {
        let f = frame.fractions(q);
        for i in -1..=1 {
            for j in -1..=1 {
                let g = f + DVec2::new(f64::from(i), f64::from(j));
                if g.x >= -ma && g.x < 1.0 + ma && g.y >= -mb && g.y < 1.0 + mb {
                    tiled.push((k, [i, j], q + fa * f64::from(i) + fb * f64::from(j)));
                }
            }
        }
    }
    let flat_points: Vec<DVec2> = tiled.iter().map(|t| t.2).collect();
    let triangles = delaunay(&flat_points);

    // 3D position of a tiled point's atom image.
    let image = |t: usize| -> DVec3 {
        let (k, [i, j], _) = tiled[t];
        frame.lifted[points[k].0 as usize] + shifts[k] + a * f64::from(i) + b * f64::from(j)
    };
    let atom_of = |t: usize| points[tiled[t].0].0;
    let home = |q: DVec2| {
        let f = frame.fractions(q);
        f.x >= -1e-9 && f.x < 1.0 - 1e-9 && f.y >= -1e-9 && f.y < 1.0 - 1e-9
    };

    // Triangles sharing a circle merge into one polygon.
    let circles: Vec<(DVec2, f64)> = triangles
        .iter()
        .map(|t| circumcircle(flat_points[t[0]], flat_points[t[1]], flat_points[t[2]]))
        .collect();
    let mut edge_owner: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (index, t) in triangles.iter().enumerate() {
        for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edge_owner.entry((x.min(y), x.max(y))).or_default().push(index);
        }
    }
    let mut group: Vec<usize> = (0..triangles.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let mut interior = std::collections::HashSet::new();
    for (&edge, owners) in &edge_owner {
        if let [x, y] = owners[..] {
            let ((cx, rx), (cy, ry)) = (circles[x], circles[y]);
            if (cx - cy).length() < 0.05 && (rx - ry).abs() < 0.05 {
                let (gx, gy) = (root(&mut group, x), root(&mut group, y));
                group[gx] = gy;
                interior.insert(edge);
            }
        }
    }

    // Nearest neighbour distance of each surface point (over the
    // triangulation), to tell bridges from gaps.
    let mut nearest = vec![f64::INFINITY; points.len()];
    for &(x, y) in edge_owner.keys() {
        if interior.contains(&(x, y)) {
            continue;
        }
        let length = (flat_points[x] - flat_points[y]).length();
        for t in [x, y] {
            nearest[tiled[t].0] = nearest[tiled[t].0].min(length);
        }
    }
    let is_bridge = |x: usize, y: usize| {
        let length = (flat_points[x] - flat_points[y]).length();
        length <= LONG_BRIDGE * nearest[tiled[x].0].max(nearest[tiled[y].0]) + 1e-9
    };

    let mut sites: Vec<AdsorptionSite> = Vec::new();
    for (k, &(atom, _)) in points.iter().enumerate() {
        sites.push(AdsorptionSite {
            kind: SiteKind::Top,
            position: frame.lifted[atom as usize] + shifts[k],
            atoms: vec![atom],
            class: 0,
        });
    }
    let mut edges: Vec<(usize, usize)> = edge_owner.keys().copied().collect();
    edges.sort_unstable();
    for (x, y) in edges {
        if interior.contains(&(x, y)) || !is_bridge(x, y) {
            continue;
        }
        let middle = 0.5 * (flat_points[x] + flat_points[y]);
        if !home(middle) {
            continue;
        }
        sites.push(AdsorptionSite {
            kind: SiteKind::Bridge,
            position: 0.5 * (image(x) + image(y)),
            atoms: vec![atom_of(x), atom_of(y)],
            class: 0,
        });
    }
    // Next-layer atoms, for hcp hollows.
    let below: Vec<DVec2> = {
        let lower: Vec<usize> = (0..structure.atoms.len())
            .filter(|&i| frame.kept[i] && frame.height[i] < frame.top - depth - 1e-9)
            .collect();
        let second = lower.iter().map(|&i| frame.height[i]).fold(f64::NEG_INFINITY, f64::max);
        lower
            .into_iter()
            .filter(|&i| frame.height[i] >= second - depth.max(0.5) - 1e-9)
            .map(|i| frame.flat(frame.lifted[i]))
            .collect()
    };
    // Binned by fractions along a and b (bins at least UNDER wide).
    let area = fa.perp_dot(fb).abs();
    let bins_a = ((area / fb.length() / UNDER).floor() as i64).clamp(1, 512);
    let bins_b = ((area / fa.length() / UNDER).floor() as i64).clamp(1, 512);
    let bin_of = |q: DVec2| {
        let f = frame.fractions(q);
        let f = f - f.floor();
        (
            ((f.x * bins_a as f64) as i64).min(bins_a - 1),
            ((f.y * bins_b as f64) as i64).min(bins_b - 1),
        )
    };
    let mut beneath: HashMap<(i64, i64), Vec<DVec2>> = HashMap::new();
    for &p in &below {
        beneath.entry(bin_of(p)).or_default().push(p);
    }
    let over_atom = |q: DVec2| {
        let (i, j) = bin_of(q);
        (-1..=1).any(|di| {
            (-1..=1).any(|dj| {
                let cell = ((i + di).rem_euclid(bins_a), (j + dj).rem_euclid(bins_b));
                beneath.get(&cell).into_iter().flatten().any(|&p| {
                    let d = frame.fractions(q - p);
                    let d = d - d.round();
                    (fa * d.x + fb * d.y).length() < UNDER
                })
            })
        })
    };
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..triangles.len() {
        let g = root(&mut group, index);
        groups.entry(g).or_default().push(index);
    }
    let mut keys: Vec<usize> = groups.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let members = &groups[&key];
        // Every outer edge must be a bridge, or the hollow spans a gap.
        let mut corners: Vec<usize> = Vec::new();
        let mut whole = true;
        for &index in members {
            let t = triangles[index];
            for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let edge = (x.min(y), x.max(y));
                if !interior.contains(&edge) && !is_bridge(x, y) {
                    whole = false;
                }
            }
            for v in t {
                if !corners.contains(&v) {
                    corners.push(v);
                }
            }
        }
        if !whole {
            continue;
        }
        let (centre, kind) = if members.len() == 1 {
            let t = triangles[members[0]];
            let c = (flat_points[t[0]] + flat_points[t[1]] + flat_points[t[2]]) / 3.0;
            (c, if over_atom(c) { SiteKind::Hcp } else { SiteKind::Fcc })
        } else {
            (circles[members[0]].0, SiteKind::Hollow)
        };
        if !home(centre) {
            continue;
        }
        let mean = corners.iter().map(|&v| image(v)).sum::<DVec3>() / corners.len() as f64;
        let position = mean
            + frame.e1 * (centre.x - mean.dot(frame.e1))
            + frame.e2 * (centre.y - mean.dot(frame.e2));
        let mut atoms: Vec<u32> = corners.iter().map(|&v| atom_of(v)).collect();
        atoms.sort_unstable();
        sites.push(AdsorptionSite { kind, position, atoms, class: 0 });
    }

    let classes = classify(structure, &frame, &mut sites, elements);
    Ok(SurfaceSites { normal: frame.normal, surface, sites, classes })
}

/// Groups sites by kind and surroundings (elements and distances, to
/// 0.05 Å, of the atoms within [`SHELL`]).
fn classify(
    structure: &Structure,
    frame: &Frame,
    sites: &mut [AdsorptionSite],
    elements: &[Element],
) -> Vec<SiteClass> {
    let [a, b, _] = frame.lattice.vectors();
    let near: Vec<usize> = (0..structure.atoms.len())
        .filter(|&i| frame.kept[i] && frame.height[i] >= frame.top - SHELL - 4.0)
        .collect();
    // Images of the nearby atoms around the cell, binned from above.
    let bin = SHELL;
    let mut grid: HashMap<(i64, i64), Vec<(Element, DVec3)>> = HashMap::new();
    let key = |q: DVec2| ((q.x / bin).floor() as i64, (q.y / bin).floor() as i64);
    let (fa, fb) = (frame.flat(a), frame.flat(b));
    let ra = (SHELL * fb.length() / fa.perp_dot(fb).abs()).ceil() as i32 + 1;
    let rb = (SHELL * fa.length() / fa.perp_dot(fb).abs()).ceil() as i32 + 1;
    // Only images within the shell of the cell matter.
    let (ma, mb) = (
        SHELL * fb.length() / fa.perp_dot(fb).abs() + 1e-6,
        SHELL * fa.length() / fa.perp_dot(fb).abs() + 1e-6,
    );
    for &i in &near {
        let p = frame.lifted[i];
        let f = frame.fractions(frame.flat(p));
        let (f, p) = (f - f.floor(), p - a * f.x.floor() - b * f.y.floor());
        for di in -ra..=ra {
            for dj in -rb..=rb {
                let g = f + DVec2::new(f64::from(di), f64::from(dj));
                if g.x < -ma || g.x > 1.0 + ma || g.y < -mb || g.y > 1.0 + mb {
                    continue;
                }
                let q = p + a * f64::from(di) + b * f64::from(dj);
                grid.entry(key(frame.flat(q))).or_default().push((elements[i], q));
            }
        }
    }
    let mut signatures: HashMap<(SiteKind, Vec<(u8, i64)>), usize> = HashMap::new();
    let mut classes: Vec<SiteClass> = Vec::new();
    for (index, site) in sites.iter_mut().enumerate() {
        let (kx, ky) = key(frame.flat(site.position));
        let mut shell: Vec<(u8, i64)> = Vec::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for &(e, q) in grid.get(&(kx + dx, ky + dy)).into_iter().flatten() {
                    let d = (q - site.position).length();
                    if d < SHELL {
                        shell.push((e.z(), (d / 0.05).round() as i64));
                    }
                }
            }
        }
        shell.sort_unstable();
        let class = *signatures.entry((site.kind, shell)).or_insert_with(|| {
            let mut names: Vec<&str> =
                site.atoms.iter().map(|&i| elements[i as usize].symbol()).collect();
            names.sort_unstable();
            let what = if site.kind == SiteKind::Bridge {
                names.join("–")
            } else {
                let mut counts: Vec<(&str, usize)> = Vec::new();
                for n in names {
                    match counts.iter_mut().find(|c| c.0 == n) {
                        Some(c) => c.1 += 1,
                        None => counts.push((n, 1)),
                    }
                }
                counts
                    .iter()
                    .map(|&(n, k)| if k == 1 { n.to_owned() } else { format!("{n}{k}") })
                    .collect()
            };
            classes.push(SiteClass {
                kind: site.kind,
                label: format!("{} {what}", site.kind.name()),
                count: 0,
                first: index,
            });
            classes.len() - 1
        });
        site.class = class;
        classes[class].count += 1;
    }
    // Order by kind, then label, the highest first; number labels that
    // repeat ("top O (1)" is the outermost).
    let height = |c: &SiteClass| sites[c.first].position.dot(frame.normal);
    let mut order: Vec<usize> = (0..classes.len()).collect();
    order.sort_by(|&x, &y| {
        let (cx, cy) = (&classes[x], &classes[y]);
        (cx.kind, &cx.label)
            .cmp(&(cy.kind, &cy.label))
            .then(height(cy).total_cmp(&height(cx)))
            .then(cx.first.cmp(&cy.first))
    });
    let mut renumber = vec![0; classes.len()];
    let mut sorted: Vec<SiteClass> = Vec::with_capacity(classes.len());
    for (new, &old) in order.iter().enumerate() {
        renumber[old] = new;
        sorted.push(classes[old].clone());
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for class in &sorted {
        *seen.entry(class.label.clone()).or_default() += 1;
    }
    let mut counter: HashMap<String, usize> = HashMap::new();
    for class in &mut sorted {
        if seen[&class.label] > 1 {
            let n = counter.entry(class.label.clone()).or_default();
            *n += 1;
            class.label = format!("{} ({n})", class.label);
        }
    }
    for site in sites.iter_mut() {
        site.class = renumber[site.class];
    }
    sorted
}

/// Circumcentre and radius of a triangle.
fn circumcircle(a: DVec2, b: DVec2, c: DVec2) -> (DVec2, f64) {
    let (b, c) = (b - a, c - a);
    let d = 2.0 * b.perp_dot(c);
    if d.abs() < 1e-12 {
        return (a, f64::INFINITY);
    }
    let (bb, cc) = (b.length_squared(), c.length_squared());
    let centre = DVec2::new(c.y * bb - b.y * cc, b.x * cc - c.x * bb) / d;
    (a + centre, centre.length())
}

/// Delaunay triangles (indices, counter-clockwise) of `points`
/// (Bowyer–Watson).
fn delaunay(points: &[DVec2]) -> Vec<[usize; 3]> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    let (lo, hi) = points
        .iter()
        .fold((DVec2::splat(f64::INFINITY), DVec2::splat(f64::NEG_INFINITY)), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });
    let centre = 0.5 * (lo + hi);
    let size = (hi - lo).max_element().max(1.0) * 100.0;
    let mut all = points.to_vec();
    all.push(centre + DVec2::new(-size, -size));
    all.push(centre + DVec2::new(size, -size));
    all.push(centre + DVec2::new(0.0, size));
    struct Tri {
        v: [usize; 3],
        centre: DVec2,
        r2: f64,
    }
    let make = |v: [usize; 3], all: &[DVec2]| {
        let mut v = v;
        if (all[v[1]] - all[v[0]]).perp_dot(all[v[2]] - all[v[0]]) < 0.0 {
            v.swap(1, 2);
        }
        let (centre, r) = circumcircle(all[v[0]], all[v[1]], all[v[2]]);
        Tri { v, centre, r2: r * r }
    };
    let mut tris = vec![make([n, n + 1, n + 2], &all)];
    // Insert in a coherent order (rows of a coarse grid) for speed.
    let mut order: Vec<usize> = (0..n).collect();
    let cell = ((hi - lo).max_element() / (n as f64).sqrt()).max(1e-9);
    order.sort_by_key(|&i| {
        let q = (points[i] - lo) / cell;
        let row = q.y as i64;
        (row, if row % 2 == 0 { q.x as i64 } else { -(q.x as i64) })
    });
    let mut edges: Vec<(usize, usize)> = Vec::new();
    for i in order {
        let p = all[i];
        edges.clear();
        let mut k = 0;
        while k < tris.len() {
            let t = &tris[k];
            if (p - t.centre).length_squared() < t.r2 * (1.0 - 1e-12) - 1e-12 {
                let v = t.v;
                for e in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                    edges.push(e);
                }
                tris.swap_remove(k);
            } else {
                k += 1;
            }
        }
        // The cavity's boundary: edges of exactly one removed triangle.
        let mut boundary: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
        for &(x, y) in &edges {
            let shared =
                edges.iter().filter(|&&(u, v)| (u == y && v == x) || (u == x && v == y)).count();
            if shared == 1 {
                boundary.push((x, y));
            }
        }
        for (x, y) in boundary {
            tris.push(make([x, y, i], &all));
        }
    }
    tris.into_iter().filter(|t| t.v.iter().all(|&v| v < n)).map(|t| t.v).collect()
}

/// A small molecule to adsorb: the binding atom (or the middle of a
/// bidentate pair) at the origin, the rest above it (+z).
#[derive(Clone, Debug, PartialEq)]
pub struct Adsorbate {
    pub name: String,
    /// The element that binds to the surface (its radius sets the height).
    pub binding: Element,
    pub atoms: Vec<(Element, DVec3)>,
}

/// Names of the ready-made adsorbates (catalysis), in list order.
pub const ADSORBATES: [&str; 26] = [
    "H", "O", "N", "C", "OH", "H2O", "O2", "H2", "N2", "CO", "CO2", "NO", "NH3", "NH2", "NH",
    "CH4", "CH3", "CH2", "CH", "CH3OH", "OCH3", "OOH", "COOH", "CHO", "HCOO", "C2H4",
];

/// Covalent radius (Å) for heights, with a fallback for elements without one.
fn radius(element: Element) -> f64 {
    f64::from(element.covalent_radius().unwrap_or(1.5))
}

/// Unit vector at `polar` degrees from +z, `azimuth` degrees round it.
fn dir(polar: f64, azimuth: f64) -> DVec3 {
    let (t, p) = (polar.to_radians(), azimuth.to_radians());
    DVec3::new(t.sin() * p.cos(), t.sin() * p.sin(), t.cos())
}

/// Three atoms of `element` `length` from `centre`, at the tetrahedral
/// angle from the bond back to `parent` (a methyl cap).
fn cap(centre: DVec3, parent: DVec3, element: Element, length: f64) -> Vec<(Element, DVec3)> {
    let back = (parent - centre).normalize();
    let turn = DQuat::from_rotation_arc(DVec3::NEG_Z, back);
    (0..3)
        .map(|k| {
            let d = dir(180.0 - 109.47, 120.0 * f64::from(k));
            (element, centre + turn * d * length)
        })
        .collect()
}

/// The ready-made adsorbate called `name` (as in [`ADSORBATES`], case
/// ignored).
pub fn adsorbate(name: &str) -> Option<Adsorbate> {
    let name = ADSORBATES.iter().find(|n| n.eq_ignore_ascii_case(name.trim()))?;
    let (h, c, n, o) = (Element::H, Element::C, Element::N, Element::O);
    let at = |e: Element, x: f64, y: f64, z: f64| (e, DVec3::new(x, y, z));
    let along = |e: Element, d: DVec3, l: f64| (e, d * l);
    let (binding, atoms): (Element, Vec<(Element, DVec3)>) = match *name {
        "H" => (h, vec![at(h, 0.0, 0.0, 0.0)]),
        "O" => (o, vec![at(o, 0.0, 0.0, 0.0)]),
        "N" => (n, vec![at(n, 0.0, 0.0, 0.0)]),
        "C" => (c, vec![at(c, 0.0, 0.0, 0.0)]),
        "OH" => (o, vec![at(o, 0.0, 0.0, 0.0), at(h, 0.0, 0.0, 0.97)]),
        "H2O" => (
            o,
            vec![
                at(o, 0.0, 0.0, 0.0),
                along(h, dir(52.25, 0.0), 0.96),
                along(h, dir(52.25, 180.0), 0.96),
            ],
        ),
        "O2" => (o, vec![at(o, 0.0, 0.0, 0.0), at(o, 0.0, 0.0, 1.21)]),
        "H2" => (h, vec![at(h, 0.0, 0.0, 0.0), at(h, 0.0, 0.0, 0.74)]),
        "N2" => (n, vec![at(n, 0.0, 0.0, 0.0), at(n, 0.0, 0.0, 1.10)]),
        "CO" => (c, vec![at(c, 0.0, 0.0, 0.0), at(o, 0.0, 0.0, 1.13)]),
        "CO2" => (o, vec![at(o, 0.0, 0.0, 0.0), at(c, 0.0, 0.0, 1.16), at(o, 0.0, 0.0, 2.32)]),
        "NO" => (n, vec![at(n, 0.0, 0.0, 0.0), at(o, 0.0, 0.0, 1.15)]),
        "NH3" => {
            let mut v = vec![at(n, 0.0, 0.0, 0.0)];
            v.extend((0..3).map(|k| along(h, dir(67.9, 120.0 * f64::from(k)), 1.01)));
            (n, v)
        }
        "NH2" => (
            n,
            vec![
                at(n, 0.0, 0.0, 0.0),
                along(h, dir(51.5, 0.0), 1.02),
                along(h, dir(51.5, 180.0), 1.02),
            ],
        ),
        "NH" => (n, vec![at(n, 0.0, 0.0, 0.0), at(h, 0.0, 0.0, 1.04)]),
        "CH4" => {
            let carbon = DVec3::new(0.0, 0.0, 1.09);
            let mut v = vec![at(h, 0.0, 0.0, 0.0), (c, carbon)];
            v.extend(cap(carbon, DVec3::ZERO, h, 1.09));
            (h, v)
        }
        "CH3" => {
            let mut v = vec![at(c, 0.0, 0.0, 0.0)];
            v.extend(cap(DVec3::ZERO, DVec3::NEG_Z, h, 1.09));
            (c, v)
        }
        "CH2" => (
            c,
            vec![
                at(c, 0.0, 0.0, 0.0),
                along(h, dir(55.0, 0.0), 1.09),
                along(h, dir(55.0, 180.0), 1.09),
            ],
        ),
        "CH" => (c, vec![at(c, 0.0, 0.0, 0.0), at(h, 0.0, 0.0, 1.09)]),
        "CH3OH" => {
            let carbon = dir(54.0, 0.0) * 1.43;
            let mut v = vec![at(o, 0.0, 0.0, 0.0), (c, carbon), along(h, dir(54.5, 180.0), 0.96)];
            v.extend(cap(carbon, DVec3::ZERO, h, 1.09));
            (o, v)
        }
        "OCH3" => {
            let carbon = DVec3::new(0.0, 0.0, 1.42);
            let mut v = vec![at(o, 0.0, 0.0, 0.0), (c, carbon)];
            v.extend(cap(carbon, DVec3::ZERO, h, 1.09));
            (o, v)
        }
        "OOH" => {
            let second = dir(30.0, 0.0) * 1.45;
            // O–O–H 100°, the H turned away from the first O.
            let back = (DVec3::ZERO - second).normalize();
            let hydrogen = second + DQuat::from_rotation_y(100f64.to_radians()) * back * 0.97;
            (o, vec![at(o, 0.0, 0.0, 0.0), (o, second), (h, hydrogen)])
        }
        "COOH" => {
            let hydroxyl = dir(60.0, 180.0) * 1.36;
            let hydrogen = hydroxyl + dir(0.0, 0.0) * 0.97;
            (
                c,
                vec![
                    at(c, 0.0, 0.0, 0.0),
                    along(o, dir(60.0, 0.0), 1.21),
                    (o, hydroxyl),
                    (h, hydrogen),
                ],
            )
        }
        "CHO" => (
            c,
            vec![
                at(c, 0.0, 0.0, 0.0),
                along(o, dir(60.0, 0.0), 1.20),
                along(h, dir(60.0, 180.0), 1.11),
            ],
        ),
        "HCOO" => {
            // Bidentate: both O at the surface, the middle of the pair at the origin.
            let half = 1.27 * 63f64.to_radians().sin();
            let up = 1.27 * 63f64.to_radians().cos();
            (
                o,
                vec![
                    at(o, -half, 0.0, 0.0),
                    at(o, half, 0.0, 0.0),
                    at(c, 0.0, 0.0, up),
                    at(h, 0.0, 0.0, up + 1.10),
                ],
            )
        }
        "C2H4" => {
            let (x, hx, hy) =
                (0.67, 0.67 + 1.09 * 58.5f64.to_radians().cos(), 1.09 * 58.5f64.to_radians().sin());
            (
                c,
                vec![
                    at(c, -x, 0.0, 0.0),
                    at(c, x, 0.0, 0.0),
                    at(h, -hx, hy, 0.0),
                    at(h, -hx, -hy, 0.0),
                    at(h, hx, hy, 0.0),
                    at(h, hx, -hy, 0.0),
                ],
            )
        }
        _ => return None,
    };
    Some(Adsorbate { name: (*name).to_owned(), binding, atoms })
}

impl Adsorbate {
    /// A molecule from a structure, binding through atom `binding`: that
    /// atom at the origin, the centre of mass of the others straight above
    /// it. Atoms of a periodic structure are taken at their images nearest
    /// to the binding atom.
    pub fn from_structure(structure: &Structure, binding: usize) -> Result<Self, BuildError> {
        let positions = structure.atoms.positions();
        let origin = *positions.get(binding).ok_or(BuildError::NoAtom(binding as u32))?;
        let elements = structure.atoms.elements();
        let relative: Vec<DVec3> = positions
            .iter()
            .map(|&p| match structure.lattice {
                Some(lattice) => {
                    let d = lattice.to_fractional(p - origin);
                    lattice.to_cartesian(d - d.round())
                }
                None => p - origin,
            })
            .collect();
        let (mut mass, mut moment) = (0.0, DVec3::ZERO);
        for (i, (&e, &r)) in elements.iter().zip(&relative).enumerate() {
            if i != binding {
                mass += e.mass();
                moment += r * e.mass();
            }
        }
        let up = if mass > 0.0 { moment / mass } else { DVec3::Z };
        let turn = if up.length() > 1e-6 {
            DQuat::from_rotation_arc(up.normalize(), DVec3::Z)
        } else {
            DQuat::IDENTITY
        };
        let atoms = elements.iter().zip(&relative).map(|(&e, &r)| (e, turn * r)).collect();
        let name =
            if structure.title.is_empty() { structure.formula() } else { structure.title.clone() };
        Ok(Self { name, binding: elements[binding], atoms })
    }

    /// The atoms placed with the origin at `at` (Cartesian), +z along
    /// `normal`, turned `turn` degrees round it.
    pub fn placed(&self, at: DVec3, normal: DVec3, turn: f64) -> Vec<(Element, DVec3)> {
        let spin = DQuat::from_rotation_z(turn.to_radians());
        let tilt = DQuat::from_rotation_arc(DVec3::Z, normal.normalize());
        let rotation = tilt * spin;
        self.atoms.iter().map(|&(e, r)| (e, at + rotation * r)).collect()
    }
}

/// Where the binding atom of an adsorbate binding through `element` goes
/// over `site`: raised along the normal by the covalent radii (over a
/// bridge or hollow, as far as the bonds to the site's atoms allow), or by
/// `height` Å above the site when given.
pub fn binding_position(
    structure: &Structure,
    sites: &SurfaceSites,
    site: &AdsorptionSite,
    element: Element,
    height: Option<f64>,
) -> DVec3 {
    let n = sites.normal;
    if let Some(h) = height {
        return site.position + n * h;
    }
    let positions = structure.atoms.positions();
    let flat = |v: DVec3| v - n * v.dot(n);
    let [a, b] = match structure.lattice {
        Some(lattice) => [flat(lattice.a()), flat(lattice.b())],
        None => [DVec3::ZERO; 2],
    };
    let mut sum = 0.0;
    for &atom in &site.atoms {
        let d = radius(element) + radius(structure.atoms.elements()[atom as usize]);
        // Horizontal distance to the atom's nearest image.
        let mut offset = flat(site.position - positions[atom as usize]);
        if let Some(lattice) = structure.lattice {
            let f = lattice.to_fractional(offset);
            offset -= a * f.x.round() + b * f.y.round();
        }
        let mut r = offset.length();
        for i in -1..=1 {
            for j in -1..=1 {
                r = r.min((offset + a * f64::from(i) + b * f64::from(j)).length());
            }
        }
        // The site sits at the mean height of its atoms.
        sum += (d * d - r * r).max((0.3 * d).powi(2)).sqrt();
    }
    site.position + n * (sum / site.atoms.len().max(1) as f64)
}

/// Marks atoms `start..end` in the [`ADSORBATE`] column, adding it (all
/// others unmarked) if there is none.
fn mark_adsorbate(columns: &mut Vec<Column>, start: usize, end: usize) {
    let index = match columns.iter().position(|c| c.name == ADSORBATE) {
        Some(i) => i,
        None => {
            columns.push(Column {
                name: ADSORBATE.into(),
                data: ColumnData::Logical { width: 1, values: vec![false; end] },
            });
            columns.len() - 1
        }
    };
    if let ColumnData::Logical { width: 1, values } = &mut columns[index].data {
        values.resize(end, false);
        values[start..end].fill(true);
    }
}

/// Adds `adsorbate` with its origin at `at` (+z along `normal`, turned
/// `turn` degrees), each element in a new site group; a structure with a
/// space group is reduced to P1 first. Returns the edit and the new atoms.
pub fn adsorb(
    structure: &Structure,
    adsorbate: &Adsorbate,
    at: DVec3,
    normal: DVec3,
    turn: f64,
    description: impl Into<String>,
) -> Result<(Box<dyn Edit>, std::ops::Range<u32>), BuildError> {
    if adsorbate.atoms.is_empty() {
        return Err(BuildError::Nothing);
    }
    let mut edited =
        if build::has_space_group(structure) || structure.sites.iter().any(|s| s.fract.is_some()) {
            build::reduced(structure)
        } else {
            structure.clone()
        };
    // Keep the binding atom in the cell: move the molecule by whole cells.
    let mut at = at;
    if let Some(lattice) = edited.lattice {
        at -= lattice.to_cartesian(lattice.to_fractional(at).floor());
    }
    let start = edited.atoms.len();
    let mut groups: Vec<(Element, u32)> = Vec::new();
    for (element, position) in adsorbate.placed(at, normal, turn) {
        let site = match groups.iter().find(|g| g.0 == element) {
            Some(&(_, s)) => s,
            None => {
                let label = build::next_label(&edited.sites, element);
                let s = edited.add_site(Site::new(label, element));
                groups.push((element, s));
                s
            }
        };
        edited.atoms.push(position, element, 1.0, site);
    }
    let rows: Vec<Option<usize>> =
        (0..start).map(Some).chain(std::iter::repeat_n(None, edited.atoms.len() - start)).collect();
    edited.columns = build::gather_columns(&edited.columns, &rows);
    mark_adsorbate(&mut edited.columns, start, edited.atoms.len());
    let end = edited.atoms.len() as u32;
    Ok((Box::new(ReplaceContents::new(description, edited)), start as u32..end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lattice::LatticeParameters;
    use crate::structure::DeclaredSymmetry;
    use crate::surface::{self, SlabSpec, Thickness};
    use crate::symop::SymOp;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    fn fcc(symbol: &str, a: f64) -> Structure {
        let ops: Vec<SymOp> = ["x,y,z", "x,y+1/2,z+1/2", "x+1/2,y,z+1/2", "x+1/2,y+1/2,z"]
            .iter()
            .map(|t| SymOp::parse(t).unwrap())
            .collect();
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap();
        Structure::from_asymmetric_unit(
            symbol,
            lattice,
            vec![Site::new(format!("{symbol}1"), el(symbol)).at(DVec3::ZERO)],
            DeclaredSymmetry { ops, ..Default::default() },
            Default::default(),
        )
    }

    fn slab(bulk: &Structure, hkl: [i32; 3], repeat: [u32; 2]) -> Structure {
        let spec = SlabSpec { repeat, thickness: Thickness::Layers(4), ..SlabSpec::default() };
        surface::cut(bulk, hkl).unwrap().slab(&spec).unwrap().structure
    }

    fn kinds(sites: &SurfaceSites) -> Vec<(SiteKind, usize)> {
        let mut out: Vec<(SiteKind, usize)> = Vec::new();
        for s in &sites.sites {
            match out.iter_mut().find(|k| k.0 == s.kind) {
                Some(k) => k.1 += 1,
                None => out.push((s.kind, 1)),
            }
        }
        out.sort();
        out
    }

    #[test]
    fn fcc_111_has_top_bridge_fcc_and_hcp_sites() {
        let s = slab(&fcc("Pt", 3.92), [1, 1, 1], [1, 1]);
        let sites = find_sites(&s, &SiteOptions::default()).unwrap();
        // The (111) cell from the conventional cube holds 4 surface atoms:
        // 4 top, 12 bridge, 4 fcc and 4 hcp sites, one class each.
        assert_eq!(sites.surface.len(), 4);
        assert_eq!(
            kinds(&sites),
            [(SiteKind::Top, 4), (SiteKind::Bridge, 12), (SiteKind::Fcc, 4), (SiteKind::Hcp, 4)]
        );
        let labels: Vec<&str> = sites.classes.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["top Pt", "bridge Pt–Pt", "fcc Pt3", "hcp Pt3"]);
        assert_eq!(sites.class_of("hollow", 2).unwrap().label, "hcp Pt3");
        assert_eq!(sites.class_of("top", 1).unwrap().count, 4);
        // An hcp hollow has a second-layer atom right beneath it.
        let hcp = &sites.sites[sites.class_of("hcp", 1).unwrap().first];
        let beneath = s.atoms.positions().iter().any(|p| {
            let d = *p - hcp.position;
            (d.x * d.x + d.y * d.y).sqrt() < 0.2 && d.z < -1.0 && d.z > -3.0
        });
        assert!(beneath);
    }

    #[test]
    fn fcc_100_hollows_are_four_fold() {
        let s = slab(&fcc("Cu", 3.615), [1, 0, 0], [2, 2]);
        let sites = find_sites(&s, &SiteOptions::default()).unwrap();
        let k = kinds(&sites);
        let atoms = sites.surface.len();
        assert_eq!(atoms, 8);
        assert_eq!(
            k,
            [(SiteKind::Top, atoms), (SiteKind::Bridge, 2 * atoms), (SiteKind::Hollow, atoms)]
        );
        // The hollow lies at the centre of four atoms 2.556 Å apart.
        let hollow = sites.sites.iter().find(|x| x.kind == SiteKind::Hollow).unwrap();
        assert_eq!(hollow.atoms.len(), 4);
        for &atom in &hollow.atoms {
            let d = s.atoms.positions()[atom as usize] - hollow.position;
            let r = (d.x * d.x + d.y * d.y).sqrt();
            let lattice = s.lattice.unwrap();
            let f = lattice.to_fractional(d);
            let near = lattice.to_cartesian(f - f.round());
            assert!(((near.x.powi(2) + near.y.powi(2)).sqrt() - 3.615 / 2.0).abs() < 1e-6, "{r}");
        }
    }

    #[test]
    fn bulk_has_no_surface() {
        assert!(matches!(
            find_sites(&fcc("Cu", 3.615), &SiteOptions::default()),
            Err(SiteError::NoVacuum(_))
        ));
        assert_eq!(
            find_sites(&Structure::molecule("m"), &SiteOptions::default()).unwrap_err(),
            SiteError::NotCrystal
        );
    }

    #[test]
    fn templates_point_up_from_the_binding_atom() {
        for name in ADSORBATES {
            let m = adsorbate(name).unwrap();
            assert!(m.atoms.iter().any(|(e, _)| *e == m.binding), "{name}");
            assert!(m.atoms.iter().all(|(_, p)| p.z > -1e-9), "{name} points up");
            // No two atoms closer than 0.7 Å.
            for (i, (_, p)) in m.atoms.iter().enumerate() {
                for (_, q) in &m.atoms[i + 1..] {
                    assert!((*p - *q).length() > 0.7, "{name}");
                }
            }
            // Atoms as the name says (C2H4: 2 C and 4 H; CH3OH: 4 H).
            let mut expected: Vec<(char, usize)> = Vec::new();
            let chars: Vec<char> = name.chars().collect();
            for (i, &ch) in chars.iter().enumerate() {
                if ch.is_ascii_uppercase() {
                    let k = chars.get(i + 1).and_then(|c| c.to_digit(10)).unwrap_or(1) as usize;
                    match expected.iter_mut().find(|e| e.0 == ch) {
                        Some(e) => e.1 += k,
                        None => expected.push((ch, k)),
                    }
                }
            }
            for (symbol, k) in expected {
                let e = el(&symbol.to_string());
                assert_eq!(m.atoms.iter().filter(|a| a.0 == e).count(), k, "{name}: {symbol}");
            }
        }
        assert_eq!(adsorbate("co").unwrap().binding, Element::C);
        assert!(adsorbate("XeF6").is_none());
        // Methyl: C–H 1.09 Å, H–C–H 109.5°.
        let m = adsorbate("CH3").unwrap();
        let hs: Vec<DVec3> = m.atoms.iter().filter(|a| a.0 == Element::H).map(|a| a.1).collect();
        assert!(hs.iter().all(|h| (h.length() - 1.09).abs() < 1e-9));
        assert!((hs[0].angle_between(hs[1]).to_degrees() - 109.47).abs() < 0.1);
    }

    #[test]
    fn molecules_from_structures_bind_through_the_chosen_atom() {
        let mut water = Structure::molecule("water");
        let o = water.element_site(Element::O);
        let h = water.element_site(Element::H);
        water.push_atom(DVec3::new(5.0, 5.0, 5.0), o);
        water.push_atom(DVec3::new(5.76, 5.59, 5.0), h);
        water.push_atom(DVec3::new(4.24, 5.59, 5.0), h);
        let m = Adsorbate::from_structure(&water, 0).unwrap();
        assert_eq!(m.binding, Element::O);
        assert!(m.atoms[0].1.length() < 1e-12);
        assert!(m.atoms[1].1.z > 0.5 && m.atoms[2].1.z > 0.5);
        assert!((m.atoms[1].1.z - m.atoms[2].1.z).abs() < 1e-9);
        assert_eq!(Adsorbate::from_structure(&water, 7), Err(BuildError::NoAtom(7)));
    }

    #[test]
    fn co_on_top_of_pt_sits_at_bond_length_and_is_undoable() {
        let s = slab(&fcc("Pt", 3.92), [1, 1, 1], [2, 2]);
        let sites = find_sites(&s, &SiteOptions::default()).unwrap();
        let top = &sites.sites[sites.class_of("top", 1).unwrap().first];
        let co = adsorbate("CO").unwrap();
        let at = binding_position(&s, &sites, top, co.binding, None);
        let pt = s.atoms.positions()[top.atoms[0] as usize];
        let bond = f64::from(Element::C.covalent_radius().unwrap())
            + f64::from(el("Pt").covalent_radius().unwrap());
        // Straight above the atom (or its image in the cell) at bond length.
        let lattice = s.lattice.unwrap();
        let d = lattice.to_fractional(at - pt);
        let d = lattice.to_cartesian(d - d.round());
        assert!((d.length() - bond).abs() < 1e-9 && (d.z - bond).abs() < 1e-9);
        let (edit, added) = adsorb(&s, &co, at, sites.normal, 0.0, "Add CO at top Pt").unwrap();
        assert_eq!(added, s.atoms.len() as u32..s.atoms.len() as u32 + 2);
        let mut edited = s.clone();
        let mut history = crate::edit::History::new(10);
        history.perform(edit, &mut edited);
        assert_eq!(edited.atoms.len(), s.atoms.len() + 2);
        let c = edited.atoms.positions()[added.start as usize];
        let o = edited.atoms.positions()[added.start as usize + 1];
        assert!((o - c).normalize().dot(DVec3::Z) > 1.0 - 1e-9, "C–O along the normal");
        // New groups C1 and O1 after Pt1.
        let labels: Vec<&str> = edited.sites.iter().map(|x| x.label.as_str()).collect();
        assert_eq!(labels, ["Pt1", "C1", "O1"]);
        history.undo(&mut edited);
        assert_eq!(edited, s);
    }

    #[test]
    fn sites_stay_those_of_the_bare_surface_as_molecules_are_added() {
        let s = slab(&fcc("Pt", 3.92), [1, 1, 1], [2, 2]);
        let bare = find_sites(&s, &SiteOptions::default()).unwrap();
        let co = adsorbate("CO").unwrap();
        let mut edited = s.clone();
        for (word, n) in [("top", 1), ("fcc", 1)] {
            let site = &bare.sites[bare.class_of(word, n).unwrap().first];
            let at = binding_position(&edited, &bare, site, co.binding, None);
            let (mut edit, _) = adsorb(&edited, &co, at, bare.normal, 0.0, "Add CO").unwrap();
            edit.apply(&mut edited);
        }
        assert_eq!(edited.atoms.len(), s.atoms.len() + 4);
        let ColumnData::Logical { values, .. } = &edited.column(ADSORBATE).unwrap().data else {
            panic!("a logical column")
        };
        assert_eq!(values.iter().filter(|&&m| m).count(), 4);
        assert!(values[..s.atoms.len()].iter().all(|&m| !m));
        let again = find_sites(&edited, &SiteOptions::default()).unwrap();
        assert_eq!(again.surface, bare.surface);
        assert_eq!(again.classes, bare.classes);
        assert_eq!(again.sites.len(), bare.sites.len());
        // Unmarked, the molecules are the surface.
        let mut plain = edited.clone();
        plain.columns.retain(|c| c.name != ADSORBATE);
        let covered = find_sites(&plain, &SiteOptions::default()).unwrap();
        assert!(covered.surface.iter().all(|&i| i as usize >= s.atoms.len()));
    }

    #[test]
    fn hollow_heights_follow_the_bonds() {
        let s = slab(&fcc("Pt", 3.92), [1, 1, 1], [1, 1]);
        let sites = find_sites(&s, &SiteOptions::default()).unwrap();
        let fcc_site = &sites.sites[sites.class_of("fcc", 1).unwrap().first];
        let at = binding_position(&s, &sites, fcc_site, Element::O, None);
        let bond =
            f64::from(Element::O.covalent_radius().unwrap() + el("Pt").covalent_radius().unwrap());
        let lattice = s.lattice.unwrap();
        for &atom in &fcc_site.atoms {
            let d = lattice.to_fractional(s.atoms.positions()[atom as usize] - at);
            let d = lattice.to_cartesian(d - d.round());
            assert!((d.length() - bond).abs() < 1e-6, "{}", d.length());
        }
        // An explicit height wins.
        let at = binding_position(&s, &sites, fcc_site, Element::O, Some(1.0));
        assert!(((at - fcc_site.position).length() - 1.0).abs() < 1e-12);
    }

    #[test]
    #[ignore = "timing"]
    fn sites_on_a_thousand_atom_surface_are_fast() {
        let s = slab(&fcc("Pt", 3.92), [1, 1, 1], [15, 16]);
        let start = std::time::Instant::now();
        let sites = find_sites(&s, &SiteOptions::default()).unwrap();
        let elapsed = start.elapsed();
        println!(
            "{} surface atoms, {} sites in {elapsed:?}",
            sites.surface.len(),
            sites.sites.len()
        );
        assert_eq!(sites.surface.len(), 960);
        assert_eq!(sites.classes.len(), 4);
        assert!(elapsed.as_secs_f64() < 0.02);
    }

    #[test]
    fn rutile_110_sites_sit_on_the_bridging_rows_and_titanium() {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let ops: Vec<SymOp> = [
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
        ]
        .iter()
        .map(|t| SymOp::parse(t).unwrap())
        .collect();
        let bulk = Structure::from_asymmetric_unit(
            "TiO2",
            lattice,
            vec![
                Site::new("Ti1", el("Ti")).at(DVec3::ZERO),
                Site::new("O1", el("O")).at(DVec3::new(0.3053, 0.3053, 0.0)),
            ],
            DeclaredSymmetry { ops, ..Default::default() },
            Default::default(),
        );
        let cut = surface::cut(&bulk, [1, 1, 0]).unwrap();
        let termination = cut.terminations.iter().position(|t| !t.faces_differ).unwrap();
        let spec = SlabSpec { termination, repeat: [2, 1], ..SlabSpec::default() };
        let s = cut.slab(&spec).unwrap().structure;
        let sites = find_sites(&s, &SiteOptions::default()).unwrap();
        let labels: Vec<String> =
            sites.classes.iter().map(|c| format!("{} ×{}", c.label, c.count)).collect();
        assert_eq!(labels.len(), sites.classes.len());
        // Per 2 × 1 cell: 2 bridging O above 4 in-plane O; 2 five-fold Ti
        // above... at the height of the 2 six-fold ones under the rows.
        let top = |label: &str| sites.classes.iter().find(|c| c.label == label).map(|c| c.count);
        assert_eq!(top("top O (1)"), Some(2));
        assert_eq!(top("top O (2)"), Some(4));
        assert_eq!(top("top Ti (1)").unwrap() + top("top Ti (2)").unwrap(), 4);
        let bridging =
            &sites.sites[sites.classes.iter().find(|c| c.label == "top O (1)").unwrap().first];
        let in_plane =
            &sites.sites[sites.classes.iter().find(|c| c.label == "top O (2)").unwrap().first];
        assert!(bridging.position.z - in_plane.position.z > 1.0);
    }
}
