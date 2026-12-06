//! What the renderer draws: atoms, bonds between them, partial-occupancy
//! pie tables and screen-space lines, in the layouts the shaders read.

use glam::Vec3;

/// One atom on the GPU: 24 bytes, read by the shaders from a storage buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SphereInstance {
    pub position: [f32; 3],
    /// Radius before the style's scale (e.g. the van der Waals radius).
    pub radius: f32,
    /// sRGB color as RGBA8, red in the lowest byte. For pie spheres, the
    /// color their bonds take.
    pub color: u32,
    /// [`SphereInstance::PIE`] or [`SphereInstance::ELLIPSOID`] with a table
    /// offset, [`SphereInstance::HIDDEN`].
    pub flags: u32,
}

const _: () = assert!(size_of::<SphereInstance>() == 24);

impl SphereInstance {
    /// Drawn as wedges whose table starts at `flags & PIE_OFFSET` in the pie buffer.
    pub const PIE: u32 = 1 << 31;
    /// Not drawn, and neither are its bonds.
    pub const HIDDEN: u32 = 1 << 30;
    /// Drawn as the ellipsoid at `flags & PIE_OFFSET` in the pie buffer.
    pub const ELLIPSOID: u32 = 1 << 29;
    /// `radius` is the drawn radius: the style's scale and uniform radius
    /// do not apply (a phase drawn in a style of its own).
    pub const FIXED_RADIUS: u32 = 1 << 28;
    pub const PIE_OFFSET: u32 = (1 << 24) - 1;

    pub fn new(position: Vec3, radius: f32, srgb: [u8; 3]) -> Self {
        Self { position: position.to_array(), radius, color: pack_srgb(srgb), flags: 0 }
    }

    /// Draws the sphere with the wedges of the pie table at `offset`
    /// (from [`PieTable::push`]).
    pub fn with_pie(mut self, offset: u32) -> Self {
        assert!(offset <= Self::PIE_OFFSET, "pie table offset {offset} out of range");
        self.flags =
            (self.flags & !(Self::PIE | Self::ELLIPSOID | Self::PIE_OFFSET)) | Self::PIE | offset;
        self
    }

    /// Draws the atom as the ellipsoid at `offset` (from
    /// [`PieTable::push_ellipsoid`]), which lies within `reach` Å of the
    /// center. Its size does not follow the style's atom scale.
    pub fn with_ellipsoid(mut self, offset: u32, reach: f32) -> Self {
        assert!(offset <= Self::PIE_OFFSET, "ellipsoid offset {offset} out of range");
        self.flags = (self.flags & !(Self::PIE | Self::ELLIPSOID | Self::PIE_OFFSET))
            | Self::ELLIPSOID
            | offset;
        self.radius = reach;
        self
    }

    /// Drawn with this radius whatever the style.
    pub fn with_fixed_radius(mut self, radius: f32) -> Self {
        self.radius = radius;
        self.flags |= Self::FIXED_RADIUS;
        self
    }

    pub fn hidden(mut self, hidden: bool) -> Self {
        if hidden {
            self.flags |= Self::HIDDEN;
        } else {
            self.flags &= !Self::HIDDEN;
        }
        self
    }
}

/// A bond: the indices of its two spheres. Each half takes its sphere's color.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BondInstance {
    pub spheres: [u32; 2],
}

/// A line of constant screen width, e.g. a unit cell edge: 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineInstance {
    pub a: [f32; 3],
    /// sRGB color as RGBA8.
    pub color: u32,
    pub b: [f32; 3],
    /// Length of the dashes and of the gaps between them, in pixels; 0 for
    /// a solid line.
    pub dash: f32,
}

const _: () = assert!(size_of::<LineInstance>() == 32);

impl LineInstance {
    pub fn new(a: Vec3, b: Vec3, srgb: [u8; 3]) -> Self {
        Self { a: a.to_array(), color: pack_srgb(srgb), b: b.to_array(), dash: 0.0 }
    }

    /// Dashes and gaps of `pixels` each.
    pub fn dashed(mut self, pixels: f32) -> Self {
        self.dash = pixels.max(0.0);
        self
    }
}

/// A triangle of a mesh, such as a polyhedron face or a lattice plane: 48
/// bytes. Opaque triangles are lit like atoms; translucent ones are blended
/// in any order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TriangleInstance {
    pub a: [f32; 3],
    /// sRGB color and opacity as RGBA8; alpha below 255 is translucent.
    pub color: u32,
    pub b: [f32; 3],
    /// Bits 0–2: which edges get a line ([`EDGE_AB`](Self::EDGE_AB),
    /// [`EDGE_BC`](Self::EDGE_BC), [`EDGE_CA`](Self::EDGE_CA)); bits 8–31:
    /// the lines' sRGB color.
    pub edges: u32,
    pub c: [f32; 3],
    /// Picked as [`Picked::Mesh`](crate::Picked::Mesh) with this number, or
    /// [`NOT_PICKABLE`](Self::NOT_PICKABLE).
    pub object: u32,
}

const _: () = assert!(size_of::<TriangleInstance>() == 48);

impl TriangleInstance {
    pub const EDGE_AB: u32 = 1;
    pub const EDGE_BC: u32 = 2;
    pub const EDGE_CA: u32 = 4;
    pub const NOT_PICKABLE: u32 = u32::MAX;
    /// Largest object number (ids keep two bits for their kind).
    pub const MAX_OBJECT: u32 = (1 << 30) - 1;

    /// A triangle without edge lines that cannot be picked. `opacity` runs
    /// from 0 (invisible) to 1 (opaque).
    pub fn new([a, b, c]: [Vec3; 3], srgb: [u8; 3], opacity: f32) -> Self {
        let [r, g, bl] = srgb;
        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self {
            a: a.to_array(),
            color: u32::from_le_bytes([r, g, bl, alpha]),
            b: b.to_array(),
            edges: 0,
            c: c.to_array(),
            object: Self::NOT_PICKABLE,
        }
    }

    /// Draws the edges in `mask` as lines of color `srgb`.
    pub fn with_edges(mut self, mask: u32, srgb: [u8; 3]) -> Self {
        let [r, g, b] = srgb;
        self.edges = u32::from_le_bytes([(mask & 7) as u8, r, g, b]);
        self
    }

    pub fn with_object(mut self, object: u32) -> Self {
        assert!(object <= Self::MAX_OBJECT, "mesh object {object} out of range");
        self.object = object;
        self
    }

    pub fn is_opaque(&self) -> bool {
        self.color >> 24 == 255
    }

    pub fn corners(&self) -> [Vec3; 3] {
        [self.a, self.b, self.c].map(Vec3::from_array)
    }
}

/// An arrow, such as a magnetic moment or a force: a round shaft from `tail`
/// with a cone at `tip`, lit like atoms; 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ArrowInstance {
    pub tail: [f32; 3],
    /// sRGB color as RGBA8.
    pub color: u32,
    pub tip: [f32; 3],
    /// Shaft radius in Å; the head is wider.
    pub radius: f32,
}

const _: () = assert!(size_of::<ArrowInstance>() == 32);

impl ArrowInstance {
    pub fn new(tail: Vec3, tip: Vec3, radius: f32, srgb: [u8; 3]) -> Self {
        Self { tail: tail.to_array(), color: pack_srgb(srgb), tip: tip.to_array(), radius }
    }
}

/// Wedge tables of spheres that show several species or a vacancy, and the
/// matrices of atoms drawn as ellipsoids.
///
/// Layout per table: the wedge count, then a (color, end fraction as f32
/// bits) pair per wedge; wedges run around the world z axis. Per ellipsoid:
/// M00, M11, M22, M01, M02, M12 as f32 bits, of the surface x M xᵀ = 1 in
/// world coordinates around the center.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieTable {
    words: Vec<u32>,
}

impl PieTable {
    /// Adds a table of `(sRGB color, fraction)` wedges and returns its offset.
    /// Fractions are normalized; with fewer than two wedges the sphere is
    /// better drawn plain, but the table is still valid.
    pub fn push(&mut self, wedges: &[([u8; 3], f32)]) -> u32 {
        let offset = u32::try_from(self.words.len()).expect("pie table too large");
        let total: f32 = wedges.iter().map(|&(_, f)| f.max(0.0)).sum();
        self.words.push(u32::try_from(wedges.len()).expect("too many wedges"));
        let mut end = 0.0;
        for (i, &(color, fraction)) in wedges.iter().enumerate() {
            end += fraction.max(0.0) / total.max(f32::MIN_POSITIVE);
            let end = if i + 1 == wedges.len() { 1.0 } else { end.min(1.0) };
            self.words.push(pack_srgb(color));
            self.words.push(end.to_bits());
        }
        offset
    }

    /// Adds the ellipsoid x M xᵀ = 1 (M00, M11, M22, M01, M02, M12) and
    /// returns its offset.
    pub fn push_ellipsoid(&mut self, m: [f32; 6]) -> u32 {
        let offset = u32::try_from(self.words.len()).expect("pie table too large");
        self.words.extend(m.map(f32::to_bits));
        offset
    }

    pub fn words(&self) -> &[u32] {
        &self.words
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

/// Everything one scene uploads, borrowed for [`Renderer::set_scene`](crate::Renderer::set_scene).
#[derive(Clone, Copy, Debug, Default)]
pub struct SceneGeometry<'a> {
    pub spheres: &'a [SphereInstance],
    pub bonds: &'a [BondInstance],
    pub pies: &'a [u32],
    pub lines: &'a [LineInstance],
    pub triangles: &'a [TriangleInstance],
    pub arrows: &'a [ArrowInstance],
}

pub(crate) fn pack_srgb([r, g, b]: [u8; 3]) -> u32 {
    u32::from_le_bytes([r, g, b, 255])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_is_packed_red_first() {
        let s = SphereInstance::new(Vec3::ONE, 0.5, [0x11, 0x22, 0x33]);
        assert_eq!(s.color.to_le_bytes(), [0x11, 0x22, 0x33, 0xff]);
    }

    #[test]
    fn flags_combine() {
        let s = SphereInstance::new(Vec3::ZERO, 1.0, [0; 3]).with_pie(42).hidden(true);
        assert_eq!(s.flags, SphereInstance::PIE | SphereInstance::HIDDEN | 42);
        assert_eq!(s.hidden(false).flags, SphereInstance::PIE | 42);
    }

    #[test]
    fn triangles_pack_opacity_edges_and_object() {
        let corners = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let t = TriangleInstance::new(corners, [1, 2, 3], 0.5);
        assert_eq!(t.color.to_le_bytes(), [1, 2, 3, 128]);
        assert!(!t.is_opaque() && TriangleInstance::new(corners, [0; 3], 1.0).is_opaque());
        assert_eq!(t.object, TriangleInstance::NOT_PICKABLE);
        let t = t.with_edges(TriangleInstance::EDGE_AB | TriangleInstance::EDGE_CA, [9, 8, 7]);
        assert_eq!(t.edges.to_le_bytes(), [5, 9, 8, 7]);
        assert_eq!(t.with_object(12).object, 12);
        assert_eq!(t.corners(), corners);
    }

    #[test]
    fn pie_fractions_are_normalized_and_end_at_one() {
        let mut table = PieTable::default();
        assert_eq!(table.push(&[([255, 0, 0], 0.5)]), 0);
        let offset = table.push(&[([1, 2, 3], 0.3), ([4, 5, 6], 0.3)]);
        assert_eq!(offset, 3);
        let words = &table.words()[offset as usize..];
        assert_eq!(words[0], 2);
        assert!((f32::from_bits(words[2]) - 0.5).abs() < 1e-6);
        assert_eq!(f32::from_bits(words[4]), 1.0);
    }
}
