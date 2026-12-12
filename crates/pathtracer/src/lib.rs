//! MERGEN3D path tracer.
//!
//! The scene the raster renderer draws (atoms, bonds, arrows, polyhedra,
//! lattice planes and isosurfaces) is gathered into one bounding volume
//! hierarchy, built on the CPU, and traced on the GPU in compute shaders:
//! spheres, ellipsoids, bonds and arrows are intersected exactly, surfaces
//! as triangles. Light comes from an environment (a studio or a sky made
//! in the program, or an HDR image) and a key light, sampled by importance
//! and mixed with the materials' own sampling. Samples add up per pixel;
//! a filter guided by the first surface's color, normal and depth removes
//! what noise remains. The result is tone mapped like the raster view's,
//! which then draws lines, labels and marks on top.

pub mod bvh;
mod environment;
mod hdr;
mod material;
mod scene;
mod tracer;

pub use bvh::{Aabb, Bvh};
pub use environment::{
    BakedEnvironment, EnvError, EnvImage, Environment, KeyLight, Lighting, direction, view_to_map,
};
pub use material::{Finish, Material, Materials, ObjectKind};
pub use scene::{PtScene, SceneInput, SceneStats};
pub use tracer::{
    DENOISE_REACH, OUTPUT_FORMAT, PathTracer, TraceError, TraceSettings, TraceStep, TraceView,
};
