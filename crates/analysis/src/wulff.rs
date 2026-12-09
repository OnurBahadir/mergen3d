//! Equilibrium crystal shapes by the Wulff construction.
//!
//! Each face family (hkl) with surface energy γ is spread over its
//! symmetry equivalents by the crystal's Laue group (its rotations and the
//! inversion), and every plane becomes the half-space n·x ≤ γ, n the unit
//! normal along the reciprocal-lattice vector h a* + k b* + l c*. The shape
//! is their intersection, found through the dual: the planes' points n/γ
//! span a convex hull whose corners are the planes on the shape and whose
//! triangles meet at the shape's vertices (a triangle with outward normal m
//! gives the vertex m / (m·p) for any of its corners p). Planes inside the
//! hull do not reach the shape.
//!
//! The measures follow pymatgen's `WulffShape`: areas per family and their
//! fractions, the area-weighted surface energy, the shape factor A/V^(2/3),
//! the anisotropy (the area-weighted standard deviation of γ over its mean)
//! and the radius of the sphere of equal volume. Lengths are in units of γ
//! (the shape of γ in J/m² is the shape of γ in eV/Å², scaled).

use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::Lattice;
use mergen3d_geometry::convex_hull;

/// J/m² in one eV/Å².
pub const JOULES_PER_SQUARE_METRE_PER_EV_PER_SQUARE_ANGSTROM: f64 = 16.021_766_34;

/// The unit surface energies are given in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnergyUnit {
    #[default]
    JoulesPerSquareMetre,
    ElectronVoltsPerSquareAngstrom,
}

impl EnergyUnit {
    pub fn symbol(self) -> &'static str {
        match self {
            EnergyUnit::JoulesPerSquareMetre => "J/m²",
            EnergyUnit::ElectronVoltsPerSquareAngstrom => "eV/Å²",
        }
    }

    /// The column title of energies in this unit.
    fn column(self) -> &'static str {
        match self {
            EnergyUnit::JoulesPerSquareMetre => "energy_J_m2",
            EnergyUnit::ElectronVoltsPerSquareAngstrom => "energy_eV_A2",
        }
    }

    /// `value` in this unit converted to `to`.
    pub fn convert(self, value: f64, to: EnergyUnit) -> f64 {
        use EnergyUnit::*;
        let factor = JOULES_PER_SQUARE_METRE_PER_EV_PER_SQUARE_ANGSTROM;
        match (self, to) {
            (JoulesPerSquareMetre, ElectronVoltsPerSquareAngstrom) => value / factor,
            (ElectronVoltsPerSquareAngstrom, JoulesPerSquareMetre) => value * factor,
            _ => value,
        }
    }
}

/// A face family and its surface energy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceEnergy {
    pub hkl: [i32; 3],
    pub energy: f64,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum WulffError {
    #[error("give at least one face family and its surface energy")]
    NoFamilies,
    #[error("({0}) is not a plane: its indices are all zero")]
    ZeroIndices(String),
    #[error("the surface energy of ({0}) must be positive")]
    BadEnergy(String),
    #[error("the faces do not enclose a shape; add families that close it")]
    Open,
}

/// One face of the shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Facet {
    /// The plane's own indices.
    pub hkl: [i32; 3],
    /// Index of its family in [`WulffShape::families`].
    pub family: usize,
    /// Outward unit normal, Cartesian.
    pub normal: DVec3,
    /// Corners counterclockwise seen from outside, indices into
    /// [`WulffShape::vertices`].
    pub corners: Vec<usize>,
    pub area: f64,
}

/// A family as given, with what it became on the shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub hkl: [i32; 3],
    pub energy: f64,
    /// Planes in the family.
    pub planes: usize,
    /// Faces of the family on the shape and their total area.
    pub facets: usize,
    pub area: f64,
    pub area_fraction: f64,
    /// An earlier family that already holds these planes; this one's
    /// energy is not used.
    pub duplicate_of: Option<usize>,
}

/// A Wulff shape.
#[derive(Clone, Debug, PartialEq)]
pub struct WulffShape {
    pub families: Vec<Family>,
    pub facets: Vec<Facet>,
    pub vertices: Vec<DVec3>,
    /// Pairs of vertices joined by an edge of the shape.
    pub edges: Vec<[usize; 2]>,
    pub area: f64,
    pub volume: f64,
    /// Σ γ A / Σ A.
    pub weighted_energy: f64,
    /// A / V^(2/3): 4.84 for a sphere, 6 for a cube.
    pub shape_factor: f64,
    /// √(Σ (γ − γ̄)² A / Σ A) / γ̄: 0 when every face has one energy.
    pub anisotropy: f64,
    /// Radius of the sphere of equal volume.
    pub effective_radius: f64,
}

/// `1 -1 0` as `1-10`; indices beyond one digit are spaced.
pub fn miller_text(hkl: [i32; 3]) -> String {
    if hkl.iter().all(|i| (-9..=9).contains(i)) {
        hkl.iter().map(i32::to_string).collect()
    } else {
        hkl.map(|i| i.to_string()).join(" ")
    }
}

/// The plane's unit normal: along h a* + k b* + l c*.
pub fn plane_normal(lattice: &Lattice, hkl: [i32; 3]) -> DVec3 {
    let [h, k, l] = hkl.map(f64::from);
    lattice.reciprocal().to_cartesian(DVec3::new(h, k, l)).normalize()
}

/// `hkl` taken by a rotation of lattice coordinates (indices transform as a
/// row vector, h' = h R).
fn rotate(hkl: [i32; 3], rotation: &[[i32; 3]; 3]) -> [i32; 3] {
    std::array::from_fn(|j| (0..3).map(|k| hkl[k] * rotation[k][j]).sum())
}

/// One plane of the expanded families.
struct Plane {
    hkl: [i32; 3],
    family: usize,
    normal: DVec3,
    energy: f64,
}

/// The Wulff shape of the `families` in a crystal with `lattice`, each
/// spread over its equivalents by `rotations` (the rotation parts of the
/// space group, in lattice coordinates) and the inversion. A family met
/// again later (for instance (010) after (100) in a cubic crystal) keeps
/// the first energy.
pub fn wulff_shape(
    lattice: &Lattice,
    families: &[SurfaceEnergy],
    rotations: &[[[i32; 3]; 3]],
) -> Result<WulffShape, WulffError> {
    if families.is_empty() {
        return Err(WulffError::NoFamilies);
    }
    let identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    let mut laue: Vec<[[i32; 3]; 3]> = rotations.to_vec();
    if laue.is_empty() {
        laue.push(identity);
    }
    let inverted: Vec<[[i32; 3]; 3]> = laue.iter().map(|r| r.map(|row| row.map(|x| -x))).collect();
    laue.extend(inverted);

    let mut planes: Vec<Plane> = Vec::new();
    let mut out: Vec<Family> = Vec::new();
    for (index, family) in families.iter().enumerate() {
        let text = miller_text(family.hkl);
        if family.hkl == [0; 3] {
            return Err(WulffError::ZeroIndices(text));
        }
        if !(family.energy.is_finite() && family.energy > 0.0) {
            return Err(WulffError::BadEnergy(text));
        }
        let duplicate_of = planes.iter().find(|p| p.hkl == family.hkl).map(|p| p.family);
        let mut members: Vec<[i32; 3]> = laue.iter().map(|r| rotate(family.hkl, r)).collect();
        members.sort_unstable();
        members.dedup();
        for hkl in &members {
            if planes.iter().any(|p| p.hkl == *hkl) {
                continue;
            }
            planes.push(Plane {
                hkl: *hkl,
                family: index,
                normal: plane_normal(lattice, *hkl),
                energy: family.energy,
            });
        }
        out.push(Family {
            hkl: family.hkl,
            energy: family.energy,
            planes: members.len(),
            facets: 0,
            area: 0.0,
            area_fraction: 0.0,
            duplicate_of,
        });
    }

    // Parallel planes, such as (100) and (200): the nearer one bounds.
    let mut kept: Vec<Plane> = Vec::with_capacity(planes.len());
    for plane in planes {
        match kept.iter_mut().find(|k| k.normal.dot(plane.normal) > 1.0 - 1e-12) {
            Some(k) if plane.energy < k.energy => *k = plane,
            Some(_) => {}
            None => kept.push(plane),
        }
    }
    let planes = kept;
    if planes.len() < 4 {
        return Err(WulffError::Open);
    }

    let dual: Vec<DVec3> = planes.iter().map(|p| p.normal / p.energy).collect();
    let hull = convex_hull(&dual).ok_or(WulffError::Open)?;
    if hull.flat {
        return Err(WulffError::Open);
    }
    let size = dual.iter().map(|p| p.length()).fold(0.0, f64::max);
    // A vertex for each triangle; the origin must lie strictly inside.
    let mut corners_of: Vec<DVec3> = Vec::with_capacity(hull.triangles.len());
    for triangle in &hull.triangles {
        let [a, b, c] = triangle.corners.map(|i| dual[i as usize]);
        let m = (b - a).cross(c - a);
        let offset = m.dot(a);
        if offset <= 1e-9 * m.length() * size {
            return Err(WulffError::Open);
        }
        corners_of.push(m / offset);
    }
    let extent = corners_of.iter().map(|v| v.length()).fold(0.0, f64::max);
    let tolerance = 1e-7 * extent;
    let mut vertices: Vec<DVec3> = Vec::new();
    let vertex_of: Vec<usize> = corners_of
        .iter()
        .map(|v| match vertices.iter().position(|u| u.distance(*v) <= tolerance) {
            Some(i) => i,
            None => {
                vertices.push(*v);
                vertices.len() - 1
            }
        })
        .collect();

    // Each plane on the hull is a face: the vertices of its triangles,
    // ordered around its normal.
    let mut facets = Vec::new();
    for (index, plane) in planes.iter().enumerate() {
        let mut ids: Vec<usize> = hull
            .triangles
            .iter()
            .zip(&vertex_of)
            .filter(|(t, _)| t.corners.contains(&(index as u32)))
            .map(|(_, &v)| v)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() < 3 {
            continue;
        }
        let center = ids.iter().map(|&i| vertices[i]).sum::<DVec3>() / ids.len() as f64;
        let n = plane.normal;
        let u = (vertices[ids[0]] - center)
            .reject_from(n)
            .try_normalize()
            .unwrap_or_else(|| n.any_orthonormal_vector());
        let w = n.cross(u);
        let angle = |i: usize| {
            let d = vertices[i] - center;
            d.dot(w).atan2(d.dot(u))
        };
        ids.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
        let area = 0.5
            * ids
                .iter()
                .zip(ids.iter().cycle().skip(1))
                .map(|(&a, &b)| vertices[a].cross(vertices[b]).dot(n))
                .sum::<f64>();
        if area <= 1e-12 * extent * extent {
            continue;
        }
        facets.push(Facet { hkl: plane.hkl, family: plane.family, normal: n, corners: ids, area });
    }

    // Keep only the vertices the faces use, renumbered.
    let mut used = vec![usize::MAX; vertices.len()];
    let mut kept_vertices = Vec::new();
    for facet in &mut facets {
        for corner in &mut facet.corners {
            if used[*corner] == usize::MAX {
                used[*corner] = kept_vertices.len();
                kept_vertices.push(vertices[*corner]);
            }
            *corner = used[*corner];
        }
    }
    let mut edges: Vec<[usize; 2]> = facets
        .iter()
        .flat_map(|f| {
            f.corners
                .iter()
                .zip(f.corners.iter().cycle().skip(1))
                .map(|(&a, &b)| [a.min(b), a.max(b)])
        })
        .collect();
    edges.sort_unstable();
    edges.dedup();

    let area: f64 = facets.iter().map(|f| f.area).sum();
    // Pyramids from the center to each face, of height γ.
    let volume: f64 = facets.iter().map(|f| f.area * out[f.family].energy / 3.0).sum();
    for facet in &facets {
        let family = &mut out[facet.family];
        family.facets += 1;
        family.area += facet.area;
    }
    for family in &mut out {
        family.area_fraction = family.area / area;
    }
    let weighted_energy = out.iter().map(|f| f.energy * f.area).sum::<f64>() / area;
    let variance =
        out.iter().map(|f| (f.energy - weighted_energy).powi(2) * f.area_fraction).sum::<f64>();
    Ok(WulffShape {
        families: out,
        facets,
        vertices: kept_vertices,
        edges,
        area,
        volume,
        weighted_energy,
        shape_factor: area / volume.powf(2.0 / 3.0),
        anisotropy: variance.sqrt() / weighted_energy,
        effective_radius: (3.0 * volume / (4.0 * std::f64::consts::PI)).cbrt(),
    })
}

impl WulffShape {
    /// The families with their areas and the shape's measures, as
    /// comma-separated values with a commented header.
    pub fn table_csv(&self, title: &str, unit: EnergyUnit) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Wulff shape of {title}");
        let _ = writeln!(
            out,
            "# Area {:.6}, volume {:.6} (lengths in units of the energies); weighted energy \
             {:.6} {}; shape factor {:.6}; anisotropy {:.6}; {} faces, {} edges, {} vertices",
            self.area,
            self.volume,
            self.weighted_energy,
            unit.symbol(),
            self.shape_factor,
            self.anisotropy,
            self.facets.len(),
            self.edges.len(),
            self.vertices.len()
        );
        let _ = writeln!(out, "h,k,l,{},planes,faces,area,area_fraction", unit.column());
        for f in &self.families {
            let [h, k, l] = f.hkl;
            let _ = writeln!(
                out,
                "{h},{k},{l},{},{},{},{:.6},{:.6}",
                f.energy, f.planes, f.facets, f.area, f.area_fraction
            );
        }
        out
    }
}

/// Face families and energies as comma-separated values that
/// [`parse_energies`] reads back.
pub fn energies_csv(families: &[SurfaceEnergy], unit: EnergyUnit) -> String {
    let mut out = format!("h,k,l,{}\n", unit.column());
    for f in families {
        let [h, k, l] = f.hkl;
        let _ = writeln!(out, "{h},{k},{l},{}", f.energy);
    }
    out
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum EnergiesError {
    #[error("line {0}: expected h k l and an energy")]
    Line(usize),
    #[error("no face families found")]
    Empty,
}

/// Face families from text: one `h k l energy` per line, separated by
/// spaces, commas, semicolons or tabs; `#` starts a comment; a header line
/// may name the unit (`eV` for eV/Å², otherwise J/m²).
pub fn parse_energies(text: &str) -> Result<(Vec<SurfaceEnergy>, EnergyUnit), EnergiesError> {
    let mut families = Vec::new();
    let mut unit = EnergyUnit::JoulesPerSquareMetre;
    for (number, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&str> = line
            .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
            .filter(|f| !f.is_empty())
            .collect();
        let parsed = (fields.len() == 4)
            .then(|| {
                let hkl: Option<Vec<i32>> = fields[..3].iter().map(|f| f.parse().ok()).collect();
                let energy: Option<f64> = fields[3].parse().ok();
                Some(SurfaceEnergy { hkl: hkl?.try_into().ok()?, energy: energy? })
            })
            .flatten();
        match parsed {
            Some(family) => families.push(family),
            // A header before any data.
            None if families.is_empty() && !line.starts_with(|c: char| c.is_ascii_digit()) => {
                if line.to_ascii_lowercase().contains("ev") {
                    unit = EnergyUnit::ElectronVoltsPerSquareAngstrom;
                }
            }
            None => return Err(EnergiesError::Line(number + 1)),
        }
    }
    if families.is_empty() {
        return Err(EnergiesError::Empty);
    }
    Ok((families, unit))
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    /// The 48 rotations of m-3m: signed permutation matrices.
    fn cubic() -> Vec<[[i32; 3]; 3]> {
        let mut out = Vec::new();
        for p in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            for signs in 0..8 {
                let mut m = [[0; 3]; 3];
                for row in 0..3 {
                    m[row][p[row]] = if signs >> row & 1 == 1 { -1 } else { 1 };
                }
                out.push(m);
            }
        }
        out
    }

    fn cubic_lattice() -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(3.6)).unwrap()
    }

    fn family(hkl: [i32; 3], energy: f64) -> SurfaceEnergy {
        SurfaceEnergy { hkl, energy }
    }

    #[test]
    fn one_cubic_family_makes_a_cube() {
        let shape = wulff_shape(&cubic_lattice(), &[family([1, 0, 0], 1.0)], &cubic()).unwrap();
        assert_eq!((shape.facets.len(), shape.edges.len(), shape.vertices.len()), (6, 12, 8));
        assert!((shape.volume - 8.0).abs() < 1e-9);
        assert!((shape.area - 24.0).abs() < 1e-9);
        assert!((shape.shape_factor - 6.0).abs() < 1e-9);
        assert!(shape.anisotropy.abs() < 1e-12);
        assert_eq!(shape.families[0].planes, 6);
        assert!((shape.families[0].area_fraction - 1.0).abs() < 1e-12);
        // Faces wind counterclockwise seen from outside.
        for facet in &shape.facets {
            let [a, b, c] = [0, 1, 2].map(|k| shape.vertices[facet.corners[k]]);
            assert!((b - a).cross(c - b).dot(facet.normal) > 0.0);
        }
    }

    #[test]
    fn octahedral_faces_meet_four_at_a_vertex() {
        // |x| + |y| + |z| ≤ √3: volume 4·3√3/3.
        let shape = wulff_shape(&cubic_lattice(), &[family([1, 1, 1], 1.0)], &cubic()).unwrap();
        assert_eq!((shape.facets.len(), shape.edges.len(), shape.vertices.len()), (8, 12, 6));
        assert!((shape.volume - 4.0 * 3f64.sqrt()).abs() < 1e-9);
    }

    #[test]
    fn truncated_cube_areas_are_exact() {
        // Planes x + y + z = 1.5√3 cut each corner of the cube of side 2 at
        // t = 3 − 1.5√3 along its edges.
        let g = 1.5;
        let families = [family([1, 0, 0], 1.0), family([1, 1, 1], g)];
        let shape = wulff_shape(&cubic_lattice(), &families, &cubic()).unwrap();
        let t = 3.0 - g * 3f64.sqrt();
        let cube_faces = 6.0 * (4.0 - 2.0 * t * t);
        let corners = 8.0 * 3f64.sqrt() / 2.0 * t * t;
        assert!((shape.families[0].area - cube_faces).abs() < 1e-9);
        assert!((shape.families[1].area - corners).abs() < 1e-9);
        assert!((shape.volume - (8.0 - 8.0 * t.powi(3) / 6.0)).abs() < 1e-9);
        assert_eq!((shape.facets.len(), shape.vertices.len()), (14, 24));
        let weighted = (cube_faces + g * corners) / (cube_faces + corners);
        assert!((shape.weighted_energy - weighted).abs() < 1e-12);
        // Too costly: the corners stay sharp.
        let families = [family([1, 0, 0], 1.0), family([1, 1, 1], 1.8)];
        let shape = wulff_shape(&cubic_lattice(), &families, &cubic()).unwrap();
        assert_eq!((shape.families[1].facets, shape.families[1].area), (0, 0.0));
        assert_eq!(shape.vertices.len(), 8);
    }

    #[test]
    fn hexagonal_prism_without_symmetry() {
        // The six {10-10} planes and the two basal ones, given one by one.
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 3.2,
            b: 3.2,
            c: 5.2,
            alpha: 90.0,
            beta: 90.0,
            gamma: 120.0,
        })
        .unwrap();
        let (side, basal) = (1.0, 0.5);
        let families = [
            family([1, 0, 0], side),
            family([0, 1, 0], side),
            family([-1, 1, 0], side),
            family([0, 0, 1], basal),
        ];
        let shape = wulff_shape(&lattice, &families, &[]).unwrap();
        // Hexagon of inradius 1 (area 2√3), height 2·0.5.
        assert!((shape.volume - 2.0 * 3f64.sqrt()).abs() < 1e-9);
        assert_eq!((shape.facets.len(), shape.vertices.len()), (8, 12));
        let fractions: Vec<f64> = shape.families.iter().map(|f| f.area_fraction).collect();
        let total = 4.0 * 3f64.sqrt() + 6.0 * (2.0 / 3f64.sqrt());
        assert!((fractions[3] - 4.0 * 3f64.sqrt() / total).abs() < 1e-9);
    }

    #[test]
    fn repeated_and_parallel_families() {
        let lattice = cubic_lattice();
        let families = [family([1, 0, 0], 1.0), family([0, 1, 0], 0.5), family([2, 0, 0], 0.9)];
        let shape = wulff_shape(&lattice, &families, &cubic()).unwrap();
        // (010) is (100) again; (200) lies nearer and bounds instead.
        assert_eq!(shape.families[1].duplicate_of, Some(0));
        assert_eq!(shape.families[0].facets, 0);
        assert_eq!(shape.families[2].facets, 6);
        assert!((shape.volume - 8.0 * 0.9f64.powi(3)).abs() < 1e-9);
    }

    #[test]
    fn shapes_that_do_not_close_are_refused() {
        let tetragonal = Lattice::from_parameters(LatticeParameters {
            a: 4.0,
            b: 4.0,
            c: 6.0,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let four_fold: Vec<[[i32; 3]; 3]> = vec![
            [[1, 0, 0], [0, 1, 0], [0, 0, 1]],
            [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
            [[-1, 0, 0], [0, -1, 0], [0, 0, 1]],
            [[0, 1, 0], [-1, 0, 0], [0, 0, 1]],
        ];
        let open = wulff_shape(&tetragonal, &[family([1, 0, 0], 1.0)], &four_fold);
        assert_eq!(open.unwrap_err(), WulffError::Open);
        let one = wulff_shape(&cubic_lattice(), &[family([1, 1, 0], 1.0)], &[]);
        assert_eq!(one.unwrap_err(), WulffError::Open);
        assert_eq!(wulff_shape(&cubic_lattice(), &[], &[]).unwrap_err(), WulffError::NoFamilies);
        let zero = wulff_shape(&cubic_lattice(), &[family([0, 0, 0], 1.0)], &[]);
        assert!(matches!(zero, Err(WulffError::ZeroIndices(_))));
        let negative = wulff_shape(&cubic_lattice(), &[family([1, 0, 0], -1.0)], &[]);
        assert!(matches!(negative, Err(WulffError::BadEnergy(_))));
    }

    #[test]
    fn energies_read_back() {
        let families = vec![family([1, 0, 0], 1.25), family([1, -1, 1], 0.875)];
        let text = energies_csv(&families, EnergyUnit::ElectronVoltsPerSquareAngstrom);
        assert_eq!(
            parse_energies(&text).unwrap(),
            (families, EnergyUnit::ElectronVoltsPerSquareAngstrom)
        );
        let (read, unit) = parse_energies("# Cu\n1 0 0 1.47\n1;1;1;1.31\n\n1\t1\t0\t1.56").unwrap();
        assert_eq!(read.len(), 3);
        assert_eq!(unit, EnergyUnit::JoulesPerSquareMetre);
        assert_eq!(parse_energies("1 0 0").unwrap_err(), EnergiesError::Line(1));
        assert_eq!(parse_energies("# nothing").unwrap_err(), EnergiesError::Empty);
        let ev = EnergyUnit::ElectronVoltsPerSquareAngstrom;
        assert!((ev.convert(0.1, EnergyUnit::JoulesPerSquareMetre) - 1.602_176_634).abs() < 1e-12);
        assert_eq!(miller_text([1, -1, 0]), "1-10");
        assert_eq!(miller_text([10, 0, 1]), "10 0 1");
    }
}
