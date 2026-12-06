//! Coordination polyhedra: the atoms bonded to each center, which elements
//! are centers, and the triangles that draw them.

use std::collections::BTreeSet;

use glam::{DVec3, Vec3};
use mergen3d_core::display::DisplayModel;
use mergen3d_core::{Element, FoundBond, Structure};
pub use mergen3d_geometry::Polyhedron;
use mergen3d_geometry::convex_hull;
use mergen3d_render::TriangleInstance;
use rayon::prelude::*;

use crate::palette::Palette;
use crate::scene::Scene;

/// Ligands closer than this to one another (in Å) are one: the atoms of a
/// mixed site.
const SAME_LIGAND: f32 = 1e-3;

/// Default opacity of polyhedron faces.
pub const DEFAULT_OPACITY: f32 = 0.6;

/// How polyhedra are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct PolyhedraStyle {
    /// Elements whose atoms are drawn as polyhedron centers.
    pub centers: BTreeSet<Element>,
    /// From 0 (invisible) to 1 (opaque).
    pub opacity: f32,
    /// Draw the edges of the faces.
    pub edges: bool,
}

impl Default for PolyhedraStyle {
    fn default() -> Self {
        Self { centers: BTreeSet::new(), opacity: DEFAULT_OPACITY, edges: true }
    }
}

/// Whether an atom of `ligand` bonded to one of `center` is a corner of its
/// polyhedron. In ionic solids polyhedra are cations among anions;
/// otherwise every bonded atom counts.
pub fn is_ligand(center: Element, ligand: Element, ionic: bool) -> bool {
    !ionic || (ligand.is_anion_former() && !center.is_anion_former())
}

/// The ligands of every stored atom: which atom, and where it lies from
/// the center (the bond's image applied).
#[derive(Clone, Debug, Default)]
pub struct Ligands {
    /// Where each atom's ligands start; one more entry than atoms.
    start: Vec<u32>,
    atoms: Vec<u32>,
    offsets: Vec<Vec3>,
}

impl Ligands {
    pub fn find(structure: &Structure, bonds: &[FoundBond]) -> Self {
        let elements = structure.atoms.elements();
        let positions = structure.atoms.positions();
        let ionic = elements.iter().any(|e| e.is_anion_former());
        let ok = |center: u32, ligand: u32| {
            is_ligand(elements[center as usize], elements[ligand as usize], ionic)
        };
        let mut start = vec![0u32; elements.len() + 1];
        for bond in bonds {
            if ok(bond.a, bond.b) {
                start[bond.a as usize + 1] += 1;
            }
            if ok(bond.b, bond.a) {
                start[bond.b as usize + 1] += 1;
            }
        }
        for i in 1..start.len() {
            start[i] += start[i - 1];
        }
        let total = start[elements.len()] as usize;
        let mut fill = start.clone();
        let mut atoms = vec![0u32; total];
        let mut offsets = vec![Vec3::ZERO; total];
        let mut push = |center: u32, ligand: u32, offset: Vec3| {
            let slot = &mut fill[center as usize];
            atoms[*slot as usize] = ligand;
            offsets[*slot as usize] = offset;
            *slot += 1;
        };
        for bond in bonds {
            let offset = (bond.far_end(structure) - positions[bond.a as usize]).as_vec3();
            if ok(bond.a, bond.b) {
                push(bond.a, bond.b, offset);
            }
            if ok(bond.b, bond.a) {
                push(bond.b, bond.a, -offset);
            }
        }
        // Atoms of a mixed site share a position: keep one of them.
        let mut ligands = Self { start: vec![0; start.len()], atoms, offsets };
        let mut kept = 0usize;
        for center in 0..elements.len() {
            let (from, to) = (start[center] as usize, start[center + 1] as usize);
            let first = ligands.start[center] as usize;
            for i in from..to {
                let offset = ligands.offsets[i];
                let seen =
                    ligands.offsets[first..kept].iter().any(|o| o.distance(offset) < SAME_LIGAND);
                if !seen {
                    ligands.atoms[kept] = ligands.atoms[i];
                    ligands.offsets[kept] = offset;
                    kept += 1;
                }
            }
            ligands.start[center + 1] = kept as u32;
        }
        ligands.atoms.truncate(kept);
        ligands.offsets.truncate(kept);
        ligands
    }

    /// The ligands of `atom`: their atoms and where they lie from it, in Å.
    pub fn of(&self, atom: u32) -> (&[u32], &[Vec3]) {
        let Some(&from) = self.start.get(atom as usize) else { return (&[], &[]) };
        let to = self.start[atom as usize + 1];
        let range = from as usize..to as usize;
        (&self.atoms[range.clone()], &self.offsets[range])
    }

    /// Number of ligands of `atom`.
    pub fn count(&self, atom: u32) -> usize {
        self.of(atom).0.len()
    }

    /// Adds the ligands of the `atoms` atoms of another structure, numbered
    /// from `atom_offset` here and turned by `rotation`; the atoms here are
    /// those before `atom_offset`, without ligands if this has none.
    pub fn append(
        &mut self,
        other: &Ligands,
        atom_offset: u32,
        atoms: usize,
        rotation: glam::Mat3,
    ) {
        if self.start.is_empty() {
            self.start.push(0);
        }
        let end = *self.start.last().expect("one entry");
        self.start.resize(atom_offset as usize + 1, end);
        for atom in 0..atoms as u32 {
            let (ligands, offsets) = other.of(atom);
            self.atoms.extend(ligands.iter().map(|&l| l + atom_offset));
            self.offsets.extend(offsets.iter().map(|&o| rotation * o));
            self.start.push(self.atoms.len() as u32);
        }
    }
}

/// How the atoms of one element are coordinated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coordination {
    pub element: Element,
    /// Median number of ligands.
    pub median: usize,
    /// Atoms of the element with at least one ligand.
    pub atoms: usize,
}

/// Coordination of every element whose atoms have ligands, in Hill order of
/// `elements`.
pub fn coordination(
    structure: &Structure,
    ligands: &Ligands,
    elements: &[Element],
) -> Vec<Coordination> {
    let atom_elements = structure.atoms.elements();
    elements
        .iter()
        .filter_map(|&element| {
            let mut counts: Vec<usize> = (0..atom_elements.len() as u32)
                .filter(|&a| atom_elements[a as usize] == element)
                .map(|a| ligands.count(a))
                .filter(|&n| n > 0)
                .collect();
            if counts.is_empty() {
                return None;
            }
            counts.sort_unstable();
            Some(Coordination { element, median: counts[counts.len() / 2], atoms: counts.len() })
        })
        .collect()
}

/// The elements drawn as centers until the user chooses: those coordinated
/// by three to six ligands (tetrahedra, octahedra), or, if none is, the one
/// with the fewest ligands from three up (e.g. the cubes of fluorite).
pub fn default_centers(coordination: &[Coordination]) -> BTreeSet<Element> {
    let usual: BTreeSet<Element> =
        coordination.iter().filter(|c| (3..=6).contains(&c.median)).map(|c| c.element).collect();
    if !usual.is_empty() {
        return usual;
    }
    coordination
        .iter()
        .filter(|c| c.median >= 3)
        .min_by_key(|c| c.median)
        .map(|c| c.element)
        .into_iter()
        .collect()
}

/// The polyhedra of a scene of several phases: around atoms of
/// `centers[k]` in phase `k`, drawn as `style` says otherwise, skipping
/// spheres `hidden` says are hidden. A scene of one phase takes `centers[0]`.
pub fn phase_mesh(
    scene: &Scene,
    centers: &[BTreeSet<Element>],
    style: &PolyhedraStyle,
    palette: &Palette,
    hidden: impl Fn(u32) -> bool + Sync,
) -> PolyhedraMesh {
    let all =
        PolyhedraStyle { centers: centers.iter().flatten().copied().collect(), ..style.clone() };
    let (structure, display) = (&scene.structure, &scene.display);
    let Some(layout) = scene.phase_layout() else {
        let first = PolyhedraStyle { centers: centers.first().cloned().unwrap_or_default(), ..all };
        return build_mesh(structure, display, &scene.ligands, &first, palette, hidden);
    };
    let elements = structure.atoms.elements();
    let skip = |i: u32| {
        hidden(i)
            || layout.phase_of_sphere(i).is_none_or(|k| {
                let element = elements[display.spheres[i as usize].atom as usize];
                centers.get(k).is_none_or(|c| !c.contains(&element))
            })
    };
    build_mesh(structure, display, &scene.ligands, &all, palette, skip)
}

/// Polyhedra as triangles, and the sphere each mesh object is drawn around.
#[derive(Clone, Debug, Default)]
pub struct PolyhedraMesh {
    pub triangles: Vec<TriangleInstance>,
    /// Sphere index of each polyhedron, by mesh object number.
    pub centers: Vec<u32>,
}

/// The polyhedra around the drawn spheres inside the boundary whose atoms
/// are centers of `style`, skipping spheres `hidden` says are hidden.
pub fn build_mesh(
    structure: &Structure,
    display: &DisplayModel,
    ligands: &Ligands,
    style: &PolyhedraStyle,
    palette: &Palette,
    hidden: impl Fn(u32) -> bool + Sync,
) -> PolyhedraMesh {
    if style.centers.is_empty() {
        return PolyhedraMesh::default();
    }
    let elements = structure.atoms.elements();
    let polyhedra: Vec<(u32, Vec<TriangleInstance>)> = display
        .spheres
        .par_iter()
        .enumerate()
        .filter_map(|(i, sphere)| {
            let i = i as u32;
            let element = elements[sphere.atom as usize];
            if !sphere.inside || !style.centers.contains(&element) || hidden(i) {
                return None;
            }
            let (_, offsets) = ligands.of(sphere.atom);
            if offsets.len() < 3 {
                return None;
            }
            let points: Vec<DVec3> = offsets.iter().map(|o| o.as_dvec3()).collect();
            let hull = convex_hull(&points)?;
            let center = sphere.position;
            let color = palette.color(element);
            let edge_color = color.map(|c| (f32::from(c) * 0.5) as u8);
            let corner = |k: u32| (center + points[k as usize]).as_vec3();
            let triangles = hull
                .triangles
                .iter()
                .map(|t| {
                    let corners = t.corners.map(corner);
                    let triangle = TriangleInstance::new(corners, color, style.opacity);
                    if style.edges {
                        let [ab, bc, ca] = t.edges;
                        let mask = (u32::from(ab) * TriangleInstance::EDGE_AB)
                            | (u32::from(bc) * TriangleInstance::EDGE_BC)
                            | (u32::from(ca) * TriangleInstance::EDGE_CA);
                        triangle.with_edges(mask, edge_color)
                    } else {
                        triangle
                    }
                })
                .collect();
            Some((i, triangles))
        })
        .collect();
    let mut mesh = PolyhedraMesh {
        triangles: Vec::with_capacity(polyhedra.iter().map(|(_, t)| t.len()).sum()),
        centers: Vec::with_capacity(polyhedra.len()),
    };
    for (sphere, triangles) in polyhedra {
        let Ok(object) = u32::try_from(mesh.centers.len()) else { break };
        if object > TriangleInstance::MAX_OBJECT {
            break;
        }
        mesh.centers.push(sphere);
        mesh.triangles.extend(triangles.into_iter().map(|t| t.with_object(object)));
    }
    mesh
}

/// The polyhedron around the atom of a drawn sphere.
pub fn polyhedron(ligands: &Ligands, atom: u32) -> Option<Polyhedron> {
    let (_, offsets) = ligands.of(atom);
    Polyhedron::new(offsets.iter().map(|o| o.as_dvec3()).collect())
}

/// `TiO6`: the center's symbol and its ligands per element, the most
/// common first.
pub fn formula(center: Element, ligand_elements: impl Iterator<Item = Element>) -> String {
    let mut counts: Vec<(Element, usize)> = Vec::new();
    for element in ligand_elements {
        match counts.iter_mut().find(|(e, _)| *e == element) {
            Some((_, n)) => *n += 1,
            None => counts.push((element, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut text = center.symbol().to_owned();
    for (element, n) in counts {
        text.push_str(element.symbol());
        if n > 1 {
            text.push_str(&n.to_string());
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    #[test]
    fn perovskite_draws_titanium_octahedra() {
        let scene = Scene::demo([2; 3]);
        let ligands = Ligands::find(&scene.structure, &scene.bonds);
        let coordination = coordination(&scene.structure, &ligands, scene.elements());
        let by_element: Vec<(&str, usize)> =
            coordination.iter().map(|c| (c.element.symbol(), c.median)).collect();
        assert_eq!(by_element, [("Sr", 12), ("Ti", 6)], "O is a ligand, not a center");
        let centers = default_centers(&coordination);
        assert_eq!(centers.into_iter().collect::<Vec<_>>(), [element("Ti")]);

        let style = PolyhedraStyle { centers: [element("Ti")].into(), ..PolyhedraStyle::default() };
        let mesh = build_mesh(
            &scene.structure,
            &scene.display,
            &ligands,
            &style,
            &Palette::default(),
            |_| false,
        );
        assert_eq!(mesh.centers.len(), 8, "one octahedron per Ti in 2×2×2 cells");
        assert_eq!(mesh.triangles.len(), 8 * 8);
        assert!(mesh.triangles.iter().all(|t| !t.is_opaque() && t.edges & 7 == 7));
        let objects: BTreeSet<u32> = mesh.triangles.iter().map(|t| t.object).collect();
        assert_eq!(objects.len(), 8);

        let ti = mesh.centers[0];
        let atom = scene.display.spheres[ti as usize].atom;
        let octahedron = polyhedron(&ligands, atom).unwrap();
        assert_eq!(octahedron.shape_name(), "octahedron");
        let (atoms, _) = ligands.of(atom);
        let elements = scene.structure.atoms.elements();
        assert_eq!(formula(element("Ti"), atoms.iter().map(|&a| elements[a as usize])), "TiO6");

        let hidden = build_mesh(
            &scene.structure,
            &scene.display,
            &ligands,
            &style,
            &Palette::default(),
            |i| i == ti,
        );
        assert_eq!(hidden.centers.len(), 7, "hidden centers lose their polyhedra");
    }

    #[test]
    fn default_centers_fall_back_to_the_fewest_ligands() {
        let c = |symbol, median| Coordination { element: element(symbol), median, atoms: 1 };
        let fluorite = [c("Ca", 8)];
        assert_eq!(default_centers(&fluorite).into_iter().collect::<Vec<_>>(), [element("Ca")]);
        let spinel = [c("Al", 6), c("Mg", 4), c("Sr", 12)];
        assert_eq!(default_centers(&spinel).len(), 2);
        assert!(default_centers(&[c("H", 1)]).is_empty());
    }

    #[test]
    fn ionic_polyhedra_are_cations_among_anions() {
        let (ti, o, c) = (element("Ti"), element("O"), element("C"));
        assert!(is_ligand(ti, o, true));
        assert!(!is_ligand(o, ti, true) && !is_ligand(ti, c, true));
        assert!(is_ligand(c, c, false));
    }

    #[test]
    fn formulas_list_the_most_common_ligand_first() {
        let ligands = ["O", "N", "O", "O"].map(element);
        assert_eq!(formula(element("Cu"), ligands.into_iter()), "CuO3N");
    }
}
