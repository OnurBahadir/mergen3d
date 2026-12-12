//! The scene as the path tracer sees it: the raster renderer's atoms,
//! bonds, arrows and triangles with their sizes resolved, the isosurfaces'
//! triangles, and a hierarchy over all of them.

use std::time::{Duration, Instant};

use glam::Vec3;
use mergen3d_render::{
    ArrowInstance, RenderSettings, SceneGeometry, SphereInstance, SurfaceVertex, TriangleInstance,
};
use rayon::prelude::*;

use crate::bvh::{self, Aabb, GpuNode};
use crate::material::ObjectKind;

/// What a scene is made of, as the raster renderer gets it.
#[derive(Clone, Copy, Debug)]
pub struct SceneInput<'a> {
    pub geometry: SceneGeometry<'a>,
    /// Isosurface triangles, three vertices each, as the GPU made them
    /// (only the parts drawn).
    pub surfaces: &'a [SurfaceVertex],
    /// What is shown and how large: atom scale, uniform radius, bond radius.
    pub settings: RenderSettings,
    /// The material slot of each sphere ([`crate::Materials::atom_slot`]);
    /// empty when all atoms share one.
    pub sphere_materials: &'a [u32],
}

/// Kinds of primitive, in the top bits of a reference.
pub(crate) const KIND_SHIFT: u32 = 29;
pub(crate) const SPHERE: u32 = 0;
pub(crate) const BOND: u32 = 1;
pub(crate) const MESH: u32 = 2;
pub(crate) const SURFACE: u32 = 3;
pub(crate) const ARROW: u32 = 4;
const INDEX_MASK: u32 = (1 << KIND_SHIFT) - 1;

/// An arrow's head: radius and longest length, in shaft radii (as the
/// raster view draws it).
pub(crate) const ARROW_HEAD_RADIUS: f32 = 2.2;

/// An atom as the shaders read it, its drawn radius resolved: 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuSphere {
    pub center: [f32; 3],
    pub radius: f32,
    /// sRGB, red in the lowest byte.
    pub color: u32,
    /// The raster flags: pie or ellipsoid, and its offset.
    pub flags: u32,
    pub material: u32,
    pad: u32,
}

const _: () = assert!(size_of::<GpuSphere>() == 32);

/// How the hierarchy came out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneStats {
    pub primitives: usize,
    pub nodes: usize,
    pub depth: u32,
    /// Gathering the primitives and building the hierarchy.
    pub build: Duration,
}

/// A scene ready to upload: built on any thread.
#[derive(Clone, Debug, Default)]
pub struct PtScene {
    pub(crate) nodes: Vec<GpuNode>,
    /// Primitive references (kind and index) in the order leaves name them.
    pub(crate) refs: Vec<u32>,
    pub(crate) spheres: Vec<GpuSphere>,
    pub(crate) bonds: Vec<[u32; 2]>,
    pub(crate) pies: Vec<u32>,
    pub(crate) meshes: Vec<TriangleInstance>,
    pub(crate) surfaces: Vec<SurfaceVertex>,
    pub(crate) arrows: Vec<ArrowInstance>,
    pub(crate) bond_radius: f32,
    /// Bond colors change between the atom surfaces (atoms are drawn),
    /// else halfway.
    pub(crate) split_at_surfaces: bool,
    /// Around everything traced.
    pub bounds: Aabb,
    pub stats: SceneStats,
}

impl PtScene {
    pub fn build(input: &SceneInput) -> Self {
        let started = Instant::now();
        let s = &input.settings;
        let g = &input.geometry;
        let spheres: Vec<GpuSphere> = g
            .spheres
            .par_iter()
            .enumerate()
            .map(|(i, sphere)| GpuSphere {
                center: sphere.position,
                radius: drawn_radius(sphere, s),
                color: sphere.color,
                flags: sphere.flags & !SphereInstance::HIDDEN,
                material: input
                    .sphere_materials
                    .get(i)
                    .copied()
                    .unwrap_or(ObjectKind::Atoms.slot()),
                pad: 0,
            })
            .collect();
        let hidden = |i: u32| g.spheres[i as usize].flags & SphereInstance::HIDDEN != 0;

        let mut parts: Vec<Vec<(u32, Aabb)>> = Vec::new();
        if s.show_atoms {
            parts.push(
                (0..spheres.len() as u32)
                    .into_par_iter()
                    .filter(|&i| !hidden(i) && spheres[i as usize].radius > 0.0)
                    .map(|i| {
                        let sphere = &spheres[i as usize];
                        (reference(SPHERE, i), Aabb::around(sphere.center.into(), sphere.radius))
                    })
                    .collect(),
            );
        }
        let bonds: Vec<[u32; 2]> = g.bonds.iter().map(|b| b.spheres).collect();
        if s.show_bonds && !s.bond_lines && s.bond_radius > 0.0 {
            parts.push(
                bonds
                    .par_iter()
                    .enumerate()
                    .filter(|(_, [a, b])| {
                        (*a as usize) < spheres.len()
                            && (*b as usize) < spheres.len()
                            && !hidden(*a)
                            && !hidden(*b)
                    })
                    .map(|(i, &[a, b])| {
                        let (a, b) = (center(&spheres[a as usize]), center(&spheres[b as usize]));
                        (reference(BOND, i as u32), Aabb::of_points([a, b]).padded(s.bond_radius))
                    })
                    .collect(),
            );
        }
        if s.show_meshes {
            parts.push(
                g.triangles
                    .par_iter()
                    .enumerate()
                    .filter(|(_, t)| t.color >> 24 > 0)
                    .map(|(i, t)| (reference(MESH, i as u32), Aabb::of_points(t.corners())))
                    .collect(),
            );
        }
        parts.push(
            input
                .surfaces
                .par_chunks_exact(3)
                .enumerate()
                .filter(|(_, v)| v[0].color >> 24 > 0)
                .map(|(i, v)| {
                    let corners = v.iter().map(|v| Vec3::from(v.position));
                    (reference(SURFACE, i as u32), Aabb::of_points(corners))
                })
                .collect(),
        );
        if s.show_arrows {
            parts.push(
                g.arrows
                    .par_iter()
                    .enumerate()
                    .filter(|(_, a)| a.radius > 0.0)
                    .map(|(i, a)| {
                        let ends = [Vec3::from(a.tail), Vec3::from(a.tip)];
                        let reach = ARROW_HEAD_RADIUS * a.radius;
                        (reference(ARROW, i as u32), Aabb::of_points(ends).padded(reach))
                    })
                    .collect(),
            );
        }
        let (refs, boxes): (Vec<u32>, Vec<Aabb>) = parts.into_iter().flatten().unzip();
        let bvh = bvh::build(&boxes);
        let bounds = boxes.par_iter().copied().reduce(|| Aabb::EMPTY, Aabb::union);
        let refs: Vec<u32> = bvh.order.par_iter().map(|&i| refs[i as usize]).collect();
        let stats = SceneStats {
            primitives: refs.len(),
            nodes: bvh.nodes.len(),
            depth: bvh.depth,
            build: started.elapsed(),
        };
        Self {
            nodes: bvh.nodes,
            refs,
            spheres,
            bonds,
            pies: g.pies.to_vec(),
            meshes: g.triangles.to_vec(),
            surfaces: input.surfaces.to_vec(),
            arrows: g.arrows.to_vec(),
            bond_radius: s.bond_radius,
            split_at_surfaces: s.show_atoms,
            bounds,
            stats,
        }
    }

    /// Bytes the scene takes on the GPU.
    pub fn gpu_bytes(&self) -> u64 {
        let bytes = |n: usize, size: usize| (n * size) as u64;
        bytes(self.nodes.len(), 64)
            + bytes(self.refs.len(), 4)
            + bytes(self.spheres.len(), 32)
            + bytes(self.bonds.len(), 8)
            + bytes(self.pies.len(), 4)
            + bytes(self.meshes.len(), 48)
            + bytes(self.surfaces.len(), 32)
            + bytes(self.arrows.len(), 32)
    }

    pub fn is_empty(&self) -> bool {
        self.refs.is_empty()
    }
}

fn reference(kind: u32, index: u32) -> u32 {
    assert!(index <= INDEX_MASK, "too many primitives of one kind");
    kind << KIND_SHIFT | index
}

fn center(sphere: &GpuSphere) -> Vec3 {
    Vec3::from(sphere.center)
}

/// The radius an atom is drawn with, as `geometry.wgsl` works it out.
fn drawn_radius(sphere: &SphereInstance, s: &RenderSettings) -> f32 {
    if sphere.flags & (SphereInstance::ELLIPSOID | SphereInstance::FIXED_RADIUS) != 0 {
        return sphere.radius;
    }
    s.uniform_atom_radius.unwrap_or(sphere.radius * s.atom_scale)
}

#[cfg(test)]
mod tests {
    use mergen3d_render::BondInstance;

    use super::*;

    #[test]
    fn hidden_atoms_and_their_bonds_are_left_out() {
        let spheres = [
            SphereInstance::new(Vec3::ZERO, 1.0, [255, 0, 0]),
            SphereInstance::new(Vec3::X * 2.0, 1.0, [0, 255, 0]),
            SphereInstance::new(Vec3::X * 4.0, 1.0, [0, 0, 255]).hidden(true),
        ];
        let bonds = [BondInstance { spheres: [0, 1] }, BondInstance { spheres: [1, 2] }];
        let settings = RenderSettings { atom_scale: 0.5, ..RenderSettings::default() };
        let input = SceneInput {
            geometry: SceneGeometry { spheres: &spheres, bonds: &bonds, ..Default::default() },
            surfaces: &[],
            settings,
            sphere_materials: &[7, 5, 5],
        };
        let scene = PtScene::build(&input);
        assert_eq!(scene.stats.primitives, 3, "two atoms and one bond");
        let kinds: Vec<u32> = scene.refs.iter().map(|r| r >> KIND_SHIFT).collect();
        assert_eq!(kinds.iter().filter(|&&k| k == SPHERE).count(), 2);
        assert_eq!(kinds.iter().filter(|&&k| k == BOND).count(), 1);
        assert_eq!(scene.spheres[0].radius, 0.5);
        assert_eq!(scene.spheres[0].material, 7);
        assert_eq!(scene.spheres[2].flags & SphereInstance::HIDDEN, 0);
        assert!(scene.bounds.contains(Aabb::around(Vec3::X * 2.0, 0.5)));

        let wire = RenderSettings { bond_lines: true, show_atoms: false, ..settings };
        let scene = PtScene::build(&SceneInput { settings: wire, ..input });
        assert!(scene.is_empty(), "wireframe bonds are lines, drawn by the raster view");
    }
}
