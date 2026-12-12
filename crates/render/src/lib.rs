//! MERGEN3D GPU renderer built on wgpu.
//!
//! A deferred renderer for atoms and bonds: ray-cast sphere and capsule
//! impostors fill a G-buffer (no triangle meshes, so a million atoms fit in a
//! few dozen MB), then screen-space passes add ambient occlusion, shadows,
//! lighting, contours and temporal anti-aliasing; selection marks and text
//! labels go on top. Polyhedra and planes are triangle meshes: opaque ones
//! join the G-buffer, translucent ones are blended order-independently.
//! Isosurfaces of volumetric data are made by marching cubes in a compute
//! pass and drawn the same way; slices through it are polygons colored
//! from sampled values, with contour lines; volume rendering marches rays
//! through it with a transfer function. Cameras and offscreen targets are shared
//! with the GUI, which shows the result as a texture and reads object ids
//! back for picking.

mod camera;
mod color;
mod context;
mod cull;
mod dvr;
mod isosurface;
mod labels;
mod pick;
mod renderer;
mod scene;
mod settings;
mod slice;
mod target;
mod text;

pub use camera::{OrbitCamera, Projection, ViewPreset};
pub use color::srgb_to_linear;
pub use context::{GpuContext, GpuInitError, pick_adapter, request_device};
pub use dvr::{MAX_STEPS, VolumeRenderGrid, VolumeRenderStyle};
pub use isosurface::{
    ColorMap, GridValues, IsosurfaceSpec, SurfaceVertex, VOLUME_BUDGET, VolumeFit, VolumeUpload,
};
pub use pick::{Pick, Picked, Picker};
pub use renderer::{ACCUMULATED_FRAMES, Renderer, SceneCopy, ViewWindow};
pub use scene::{
    ArrowInstance, BondInstance, LineInstance, PieTable, SceneGeometry, SphereInstance,
    TriangleInstance,
};
pub use settings::{Lighting, PASTEL, RenderSettings, Stylize};
pub use slice::{MAX_SLICE_CORNERS, SliceSpec, SliceStyle};
pub use target::{
    COLOR_FORMAT, DEPTH_FORMAT, DISPLAY_FORMAT, EXPORT_FORMAT, ViewportTarget, read_texture,
    read_texture_rgba8,
};
