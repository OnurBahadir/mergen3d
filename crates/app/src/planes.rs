//! Lattice planes (h k l) drawn across the boundary, and the dashed lines of
//! hydrogen bonds.

use glam::{DVec3, Vec3};
use mergen3d_core::Lattice;
use mergen3d_core::display::Boundary;
use mergen3d_geometry::{HydrogenBondCriteria, d_spacing, lattice_plane};
use mergen3d_render::{LineInstance, TriangleInstance};

/// Colors new planes take in turn (sRGB).
const PLANE_COLORS: [[u8; 3]; 6] = [
    [235, 160, 60],
    [90, 170, 235],
    [120, 200, 110],
    [225, 100, 140],
    [180, 140, 230],
    [220, 210, 90],
];

/// Default opacity of lattice planes.
pub const PLANE_OPACITY: f32 = 0.5;

/// One lattice plane as the user set it up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatticePlane {
    pub hkl: [i32; 3],
    /// Which plane of the family: h x + k y + l z = offset, in fractional
    /// coordinates, so 1 is one spacing d from the origin.
    pub offset: f64,
    pub color: [u8; 3],
    pub opacity: f32,
    pub visible: bool,
}

impl LatticePlane {
    /// The `count`-th plane added, one spacing from the origin.
    pub fn new(hkl: [i32; 3], count: usize) -> Self {
        Self {
            hkl,
            offset: 1.0,
            color: PLANE_COLORS[count % PLANE_COLORS.len()],
            opacity: PLANE_OPACITY,
            visible: true,
        }
    }

    /// `(1 1 -1)`.
    pub fn name(&self) -> String {
        let [h, k, l] = self.hkl;
        format!("({h} {k} {l})")
    }

    /// The plane's polygon as triangles inside `boundary`, with its outline
    /// as edges; picked as mesh `object`.
    pub fn triangles(
        &self,
        lattice: &Lattice,
        boundary: &Boundary,
        object: u32,
    ) -> Vec<TriangleInstance> {
        if !self.visible || self.opacity <= 0.0 {
            return Vec::new();
        }
        let corners = lattice_plane(lattice, self.hkl, self.offset, boundary.min, boundary.max);
        fan(&corners, self.color, self.opacity, object)
    }

    /// Text for the hover card.
    pub fn card_lines(&self, lattice: &Lattice) -> Vec<String> {
        vec![
            format!("d     {:.4} Å", d_spacing(lattice, self.hkl)),
            format!("at    {} d from the origin", trim(self.offset)),
        ]
    }
}

/// `1`, `1.5`, `0.25`.
fn trim(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A convex polygon (corners in order) as a fan of triangles whose outer
/// sides are edges.
fn fan(corners: &[DVec3], color: [u8; 3], opacity: f32, object: u32) -> Vec<TriangleInstance> {
    let n = corners.len();
    if n < 3 {
        return Vec::new();
    }
    let edge_color = color.map(|c| (f32::from(c) * 0.6) as u8);
    (1..n - 1)
        .map(|i| {
            let mut mask = TriangleInstance::EDGE_BC;
            if i == 1 {
                mask |= TriangleInstance::EDGE_AB;
            }
            if i + 1 == n - 1 {
                mask |= TriangleInstance::EDGE_CA;
            }
            let triangle = [corners[0], corners[i], corners[i + 1]].map(|p| p.as_vec3());
            TriangleInstance::new(triangle, color, opacity)
                .with_edges(mask, edge_color)
                .with_object(object)
        })
        .collect()
}

/// Whether and how hydrogen bonds are found and drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HydrogenBonds {
    pub show: bool,
    pub criteria: HydrogenBondCriteria,
}

/// Color of hydrogen bond dashes (sRGB).
const HYDROGEN_BOND_COLOR: [u8; 3] = [110, 170, 235];
/// Dash and gap length of hydrogen bonds, in points.
const HYDROGEN_BOND_DASH: f32 = 4.0;

/// Dashed lines from each hydrogen to its acceptor (`[hydrogen, acceptor]`
/// spheres at `position`), leaving out those `hidden` says are hidden.
pub fn hydrogen_bond_lines(
    bonds: &[[u32; 2]],
    position: impl Fn(u32) -> Option<Vec3>,
    hidden: impl Fn(u32) -> bool,
    pixels_per_point: f32,
) -> Vec<LineInstance> {
    let dash = HYDROGEN_BOND_DASH * pixels_per_point;
    bonds
        .iter()
        .filter(|&&[h, a]| !hidden(h) && !hidden(a))
        .filter_map(|&[h, a]| {
            Some(LineInstance::new(position(h)?, position(a)?, HYDROGEN_BOND_COLOR).dashed(dash))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    #[test]
    fn planes_become_fans_with_outlines() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let boundary = Boundary::default();
        let mut plane = LatticePlane::new([1, 1, 1], 0);
        plane.offset = 1.5;
        let hexagon = plane.triangles(&lattice, &boundary, 7);
        assert_eq!(hexagon.len(), 4);
        assert!(hexagon.iter().all(|t| t.object == 7 && !t.is_opaque()));
        // Six outline sides in all, no inner diagonals.
        let sides: u32 = hexagon.iter().map(|t| (t.edges & 7).count_ones()).sum();
        assert_eq!(sides, 6);
        plane.visible = false;
        assert!(plane.triangles(&lattice, &boundary, 7).is_empty());
        assert_eq!(plane.name(), "(1 1 1)");
        assert_eq!(plane.card_lines(&lattice)[1], "at    1.5 d from the origin");
        assert_ne!(LatticePlane::new([1, 0, 0], 1).color, LatticePlane::new([1, 0, 0], 0).color);
    }
}
