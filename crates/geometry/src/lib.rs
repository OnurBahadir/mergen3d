//! MERGEN3D geometry on atom positions and grids: convex hulls and
//! coordination polyhedra, lattice planes, hydrogen bonds, measurements,
//! isosurfaces and slices. Positions are `f64` Cartesian Å (isosurface vertices, made
//! from `f32` grid values, are `f32`); nothing here knows about drawing.

pub mod adp;
pub mod hbond;
pub mod hull;
pub mod isosurface;
pub mod measure;
pub mod plane;
pub mod polyhedron;
pub mod slice;

pub use adp::{
    cartesian_u, ellipsoid, equivalent_u, generating_op, isotropic_u, probability_scale,
    symmetric_eigenvalues, transform_u,
};
pub use hbond::{HydrogenBondCriteria, hydrogen_bonds, is_donor_or_acceptor};
pub use hull::{Hull, HullTriangle, convex_hull};
pub use isosurface::{CaseTable, IsoMesh, case_table, cells_in_box, isosurface};
pub use plane::{box_plane, d_spacing, fractional_normal, lattice_plane, plane_normal};
pub use polyhedron::{Polyhedron, effective_coordination};
pub use slice::{
    ContourSegment, FractionalPlane, SliceFrame, contour_segments, in_plane_direction,
};
