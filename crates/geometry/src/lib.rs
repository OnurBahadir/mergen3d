//! MERGEN3D geometry on atom positions: convex hulls and coordination
//! polyhedra, lattice planes, hydrogen bonds and measurements. Positions are
//! `f64` Cartesian Å; nothing here knows about drawing.

pub mod adp;
pub mod hbond;
pub mod hull;
pub mod measure;
pub mod plane;
pub mod polyhedron;

pub use adp::{
    cartesian_u, ellipsoid, equivalent_u, generating_op, isotropic_u, probability_scale,
    symmetric_eigenvalues, transform_u,
};
pub use hbond::{HydrogenBondCriteria, hydrogen_bonds, is_donor_or_acceptor};
pub use hull::{Hull, HullTriangle, convex_hull};
pub use plane::{d_spacing, lattice_plane, plane_normal};
pub use polyhedron::Polyhedron;
