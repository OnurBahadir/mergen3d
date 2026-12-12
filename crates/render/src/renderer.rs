//! One frame of the 3D view: shadow map, G-buffer, ambient occlusion,
//! lighting, translucent meshes, isosurfaces and volume rendering, and
//! temporal resolve.

use std::borrow::Cow;

use glam::camera::rh::view::look_to_mat4;
use glam::{Mat4, Vec3};

use crate::camera::{OrbitCamera, Projection, reversed_orthographic};
use crate::color::srgb_to_linear;
use crate::cull::{
    ARGS_BONDS_FIRST, ARGS_BONDS_SECOND, ARGS_SPHERES_FIRST, ARGS_SPHERES_SECOND, CullPipelines,
    Culler,
};
use crate::dvr::{VolumeRenderGrid, VolumeRenderStyle, VolumeRendering};
use crate::isosurface::{GridValues, IsosurfaceSpec, Isosurfaces, SurfaceVertex, VolumeUpload};
use crate::labels::{LabelLayer, LabelUniform};
use crate::pick::Picked;
use crate::scene::{
    ArrowInstance, BondInstance, LineInstance, SceneGeometry, SphereInstance, TriangleInstance,
};
use crate::slice::{Slice, SliceSpec, SliceStyle};

/// Arrow heads are this many shaft radii wide (as in `geometry.wgsl`).
const ARROW_HEAD_RADIUS: f32 = 2.2;
use crate::settings::RenderSettings;
use crate::target::{
    ACCUM_FORMAT, ALBEDO_FORMAT, AO_FORMAT, COLOR_FORMAT, DEPTH_FORMAT, EXPORT_FORMAT, HDR_FORMAT,
    ID_FORMAT, NORMAL_FORMAT, REVEAL_FORMAT, ViewportTarget,
};

const COMMON: &str = include_str!("common.wgsl");
const SHADING: &str = include_str!("shading.wgsl");
const GEOMETRY: &str = include_str!("geometry.wgsl");
const MESH: &str = include_str!("mesh.wgsl");
const SURFACE: &str = include_str!("surface.wgsl");
const SLICE: &str = include_str!("slice.wgsl");
const AO: &str = include_str!("ao.wgsl");
const LIGHTING: &str = include_str!("lighting.wgsl");
const OIT: &str = include_str!("oit.wgsl");
const TAA: &str = include_str!("taa.wgsl");

/// Every shader module, as compiled: the common part comes first. With
/// `conservative_depth`, impostors promise never to write a depth nearer
/// than their quad's, which lets the GPU skip hidden fragments early.
pub(crate) fn shader_sources(conservative_depth: bool) -> [(&'static str, String); 5] {
    let marker = "/*conservative depth*/";
    let attribute = if conservative_depth { "@early_depth_test(less_equal)" } else { "" };
    let geometry = format!("{SHADING}\n{GEOMETRY}\n{MESH}\n{SURFACE}\n{SLICE}");
    let lighting = format!("{SHADING}\n{LIGHTING}");
    [
        ("geometry", geometry.as_str()),
        ("ao", AO),
        ("lighting", lighting.as_str()),
        ("translucency", OIT),
        ("taa", TAA),
    ]
    .map(|(name, source)| (name, format!("{COMMON}\n{}", source.replace(marker, attribute))))
}

const SHADOW_SIZE: u32 = 2048;
/// Still frames averaged before the image counts as converged.
pub const ACCUMULATED_FRAMES: u32 = 32;
/// Weight of the new frame in the history while the camera moves.
const MOVING_WEIGHT: f32 = 0.12;
/// Toward the key light, in view space: above, left and in front.
const KEY_LIGHT_DIR: Vec3 = Vec3::new(-0.55, 0.68, 0.48);

/// Mirrors `View` in `common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniform {
    view: [[f32; 4]; 4],
    proj: [[f32; 4]; 4],
    inv_view: [[f32; 4]; 4],
    inv_proj: [[f32; 4]; 4],
    light_view_proj: [[f32; 4]; 4],
    prev_view_proj: [[f32; 4]; 4],
    light_dir: [f32; 4],
    viewport: [f32; 4],
    geometry: [f32; 4],
    shading: [f32; 4],
    temporal: [f32; 4],
    background: [f32; 4],
    extra: [f32; 4],
    flags: [f32; 4],
    highlight: [f32; 4],
    pick: [u32; 4],
    style: [f32; 4],
}

const _: () = assert!(size_of::<ViewUniform>() == 560);

#[derive(Debug)]
struct Pipelines {
    sphere: wgpu::RenderPipeline,
    bond: wgpu::RenderPipeline,
    bond_line: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
    arrow: wgpu::RenderPipeline,
    sphere_shadow: wgpu::RenderPipeline,
    arrow_shadow: wgpu::RenderPipeline,
    bond_shadow: wgpu::RenderPipeline,
    mesh_shadow: wgpu::RenderPipeline,
    mesh_translucent: wgpu::RenderPipeline,
    surface: wgpu::RenderPipeline,
    surface_shadow: wgpu::RenderPipeline,
    surface_translucent: wgpu::RenderPipeline,
    slice: wgpu::RenderPipeline,
    slice_translucent: wgpu::RenderPipeline,
    ao: wgpu::RenderPipeline,
    lighting: wgpu::RenderPipeline,
    translucent_composite: wgpu::RenderPipeline,
    taa: wgpu::RenderPipeline,
    /// The same into an export target's half-float color.
    taa_export: wgpu::RenderPipeline,
}

#[derive(Debug)]
struct Layouts {
    geometry: wgpu::BindGroupLayout,
    /// Group 1 of the isosurface pipelines.
    surface: wgpu::BindGroupLayout,
    /// Group 1 of the slice pipelines.
    slice: wgpu::BindGroupLayout,
    ao: wgpu::BindGroupLayout,
    lighting: wgpu::BindGroupLayout,
    translucency: wgpu::BindGroupLayout,
    taa: wgpu::BindGroupLayout,
}

/// Scene buffers on the GPU.
#[derive(Debug)]
struct SceneBuffers {
    spheres: wgpu::Buffer,
    bonds: wgpu::Buffer,
    pies: wgpu::Buffer,
    lines: wgpu::Buffer,
    /// Opaque triangles first, then translucent ones.
    triangles: wgpu::Buffer,
    arrows: wgpu::Buffer,
    sphere_count: u32,
    bond_count: u32,
    pie_words: u32,
    line_count: u32,
    opaque_triangles: u32,
    translucent_triangles: u32,
    arrow_count: u32,
}

/// A sphere around some of the scene's points (center, radius), if any.
type Extent = Option<(Vec3, f32)>;

/// Where the scene is, for fitting the shadow map. Spheres, lines and
/// meshes are kept apart, so each can be replaced alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bounds {
    spheres: Extent,
    lines: Extent,
    meshes: Extent,
    arrows: Extent,
    surfaces: Extent,
    slices: Extent,
    /// Largest unscaled sphere radius.
    max_radius: f32,
    /// Largest radius of ellipsoids and of spheres with a fixed radius.
    max_fixed_radius: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Temporal {
    /// Frames rendered, for jitter and noise.
    frame: u32,
    /// Frames since the view or anything else last changed.
    still: u32,
    /// Which history texture holds the latest result.
    history: usize,
    /// Unjittered view-projection of the last frame.
    last_view_proj: Option<Mat4>,
    size: (u32, u32),
    /// Set when the scene or settings change: start over.
    reset: bool,
}

/// Selected spheres and the object under the cursor, now and as last shown
/// (the lighting pass compares both to restart changed pixels).
#[derive(Debug)]
struct Highlight {
    /// One bit per sphere.
    current: wgpu::Buffer,
    shown: wgpu::Buffer,
    words: Vec<u32>,
    shown_words: Vec<u32>,
    any: bool,
    shown_any: bool,
    /// Id of the object under the cursor (0 = none).
    hovered: u32,
    shown_hovered: u32,
    /// Changed since the last frame.
    dirty: bool,
}

impl Highlight {
    fn new(device: &wgpu::Device, spheres: u32) -> Self {
        let words = spheres.div_ceil(32).max(4) as usize;
        let buffer = |label| storage_buffer(device, label, 4 * words as u64);
        Self {
            current: buffer("selection"),
            shown: buffer("shown selection"),
            words: vec![0; words],
            shown_words: vec![0; words],
            any: false,
            shown_any: false,
            hovered: 0,
            shown_hovered: 0,
            dirty: false,
        }
    }

    fn gpu_bytes(&self) -> u64 {
        self.current.size() + self.shown.size()
    }
}

/// Draws scenes into [`ViewportTarget`]s.
///
/// [`render`](Self::render) writes uniforms through the queue, so submit
/// each frame's encoder before rendering the next.
#[derive(Debug)]
pub struct Renderer {
    layouts: Layouts,
    pipelines: Pipelines,
    camera_uniform: wgpu::Buffer,
    light_uniform: wgpu::Buffer,
    buffers: SceneBuffers,
    camera_bind: wgpu::BindGroup,
    light_bind: wgpu::BindGroup,
    cull_pipelines: CullPipelines,
    camera_cull: Culler,
    light_cull: Culler,
    linear_sampler: wgpu::Sampler,
    shadow_sampler: wgpu::Sampler,
    shadow_view: wgpu::TextureView,
    /// Light transform the shadow map was rendered with, if it is current.
    shadow_key: Option<Mat4>,
    bounds: Bounds,
    settings: RenderSettings,
    temporal: Temporal,
    highlight: Highlight,
    /// Created with the first labels.
    labels: Option<LabelLayer>,
    /// Part of the view drawn, for images rendered in tiles.
    window: Option<ViewWindow>,
    /// Multiplies sizes given in pixels (lines, rings, labels, contours),
    /// so an image rendered larger than the screen looks the same.
    pixel_scale: f32,
    /// Background the label colors are chosen for, if not the one drawn.
    label_backdrop: Option<[u8; 3]>,
    /// The labels' texts, for vector images.
    label_texts: Vec<(u32, String)>,
    point_label_texts: Vec<(Vec3, String)>,
    /// Labels are left out (layers of vector images).
    labels_hidden: bool,
    /// Atoms, bonds, meshes and arrows only hide what lies behind them and
    /// are drawn as background (layers of vector images).
    holdout: bool,
    isosurfaces: Isosurfaces,
    slices: Vec<Slice>,
    volume_rendering: VolumeRendering,
    /// A path traced image shown in place of the lit surfaces.
    path_traced: Option<wgpu::TextureView>,
    /// Bound when there is none.
    no_trace: wgpu::TextureView,
    /// Counts changes of what is drawn.
    scene_version: u64,
}

/// What the renderer draws, read back from the GPU: spheres as they are
/// now (moved, hidden), bonds, pies, lines, triangles, arrows and the
/// isosurfaces' triangles inside their clip boxes.
#[derive(Clone, Debug, Default)]
pub struct SceneCopy {
    pub spheres: Vec<SphereInstance>,
    pub bonds: Vec<BondInstance>,
    pub pies: Vec<u32>,
    pub lines: Vec<LineInstance>,
    pub triangles: Vec<TriangleInstance>,
    pub arrows: Vec<ArrowInstance>,
    /// Three vertices per triangle.
    pub surfaces: Vec<SurfaceVertex>,
}

impl SceneCopy {
    pub fn geometry(&self) -> SceneGeometry<'_> {
        SceneGeometry {
            spheres: &self.spheres,
            bonds: &self.bonds,
            pies: &self.pies,
            lines: &self.lines,
            triangles: &self.triangles,
            arrows: &self.arrows,
        }
    }
}

/// A rectangle of a larger image, as one tile of it is rendered: the
/// image's aspect ratio and the tile's corners in its normalized device
/// coordinates (x right, y up, −1 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewWindow {
    pub aspect: f32,
    pub ndc: [f32; 4],
}

impl ViewWindow {
    /// The tile of `image` pixels (width, height) at pixel `x`, `y` (from
    /// the top left) of size `width` × `height`.
    pub fn tile(image: (u32, u32), x: i64, y: i64, width: u32, height: u32) -> Self {
        let (iw, ih) = (f64::from(image.0), f64::from(image.1));
        let x0 = 2.0 * x as f64 / iw - 1.0;
        let x1 = 2.0 * (x + i64::from(width)) as f64 / iw - 1.0;
        let y1 = 1.0 - 2.0 * y as f64 / ih;
        let y0 = 1.0 - 2.0 * (y + i64::from(height)) as f64 / ih;
        Self { aspect: (iw / ih) as f32, ndc: [x0, y0, x1, y1].map(|v| v as f32) }
    }

    /// Maps the window's clip space onto the whole target.
    pub fn matrix(&self) -> Mat4 {
        let [x0, y0, x1, y1] = self.ndc;
        let (sx, sy) = (2.0 / (x1 - x0), 2.0 / (y1 - y0));
        Mat4::from_cols(
            glam::Vec4::new(sx, 0.0, 0.0, 0.0),
            glam::Vec4::new(0.0, sy, 0.0, 0.0),
            glam::Vec4::Z,
            glam::Vec4::new(-sx * 0.5 * (x0 + x1), -sy * 0.5 * (y0 + y1), 0.0, 1.0),
        )
    }
}

impl Renderer {
    pub fn new(device: &wgpu::Device) -> Self {
        let layouts = Layouts::new(device);
        let pipelines = Pipelines::new(device, &layouts);
        let uniform = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<ViewUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let camera_uniform = uniform("camera view");
        let light_uniform = uniform("light view");
        let buffers = SceneBuffers {
            spheres: storage_buffer(device, "spheres", 0),
            bonds: storage_buffer(device, "bonds", 0),
            pies: storage_buffer(device, "pies", 0),
            lines: storage_buffer(device, "lines", 0),
            triangles: storage_buffer(device, "triangles", 0),
            arrows: storage_buffer(device, "arrows", 0),
            sphere_count: 0,
            bond_count: 0,
            pie_words: 0,
            line_count: 0,
            opaque_triangles: 0,
            translucent_triangles: 0,
            arrow_count: 0,
        };
        let camera_cull = Culler::new(device, "camera culling");
        let light_cull = Culler::new(device, "light culling");
        let camera_bind =
            geometry_bind_group(device, &layouts.geometry, &camera_uniform, &buffers, &camera_cull);
        let light_bind =
            geometry_bind_group(device, &layouts.geometry, &light_uniform, &buffers, &light_cull);
        let cull_pipelines = CullPipelines::new(device, COMMON, size_of::<ViewUniform>() as u64);
        let shadow_map = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow map"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            // Reversed Z: lit where the receiver is at least as near as the map.
            compare: Some(wgpu::CompareFunction::GreaterEqual),
            ..Default::default()
        });
        Self {
            layouts,
            pipelines,
            camera_uniform,
            light_uniform,
            buffers,
            camera_bind,
            light_bind,
            cull_pipelines,
            camera_cull,
            light_cull,
            linear_sampler,
            shadow_sampler,
            shadow_view: shadow_map.create_view(&wgpu::TextureViewDescriptor::default()),
            shadow_key: None,
            bounds: Bounds::default(),
            settings: RenderSettings::default(),
            temporal: Temporal { reset: true, ..Temporal::default() },
            highlight: Highlight::new(device, 0),
            labels: None,
            window: None,
            pixel_scale: 1.0,
            label_backdrop: None,
            label_texts: Vec::new(),
            point_label_texts: Vec::new(),
            labels_hidden: false,
            holdout: false,
            isosurfaces: Isosurfaces::new(device),
            slices: Vec::new(),
            volume_rendering: VolumeRendering::new(
                device,
                COMMON,
                size_of::<ViewUniform>() as u64,
                &translucent_targets(),
            ),
            path_traced: None,
            no_trace: device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("no path traced image"),
                    size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba16Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default()),
            scene_version: 0,
        }
    }

    /// Changes whenever what is drawn changes (not marks or settings).
    pub fn scene_version(&self) -> u64 {
        self.scene_version
    }

    /// Reads what is drawn back from the GPU. Waits for it.
    pub fn read_scene(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> SceneCopy {
        let b = &self.buffers;
        let read = |buffer: &wgpu::Buffer, count: u32, size: usize| {
            read_buffer(device, queue, buffer, u64::from(count) * size as u64)
        };
        let triangles = b.opaque_triangles + b.translucent_triangles;
        SceneCopy {
            spheres: bytemuck::pod_collect_to_vec(&read(
                &b.spheres,
                b.sphere_count,
                size_of::<SphereInstance>(),
            )),
            bonds: bytemuck::pod_collect_to_vec(&read(
                &b.bonds,
                b.bond_count,
                size_of::<BondInstance>(),
            )),
            pies: bytemuck::pod_collect_to_vec(&read(&b.pies, b.pie_words, 4)),
            lines: bytemuck::pod_collect_to_vec(&read(
                &b.lines,
                b.line_count,
                size_of::<LineInstance>(),
            )),
            triangles: bytemuck::pod_collect_to_vec(&read(
                &b.triangles,
                triangles,
                size_of::<TriangleInstance>(),
            )),
            arrows: bytemuck::pod_collect_to_vec(&read(
                &b.arrows,
                b.arrow_count,
                size_of::<ArrowInstance>(),
            )),
            surfaces: self.isosurfaces.drawn_vertices(device, queue),
        }
    }

    /// Shows a path traced image (premultiplied RGBA, tone mapped, the
    /// target's size) in place of the lit surfaces and the background.
    /// Lines, slices, volumes, labels and marks are still drawn on top;
    /// shadows, occlusion, translucent surfaces and temporal smoothing are
    /// left to the image. `None` goes back to raster lighting.
    pub fn set_path_traced(&mut self, image: Option<wgpu::TextureView>) {
        if image.is_some() != self.path_traced.is_some() {
            self.invalidate();
        }
        self.path_traced = image;
    }

    pub fn is_path_traced(&self) -> bool {
        self.path_traced.is_some()
    }

    /// Renders only `window` of the view from now on (`None`: all of it).
    pub fn set_view_window(&mut self, window: Option<ViewWindow>) {
        if window != self.window {
            self.window = window;
            self.invalidate();
        }
    }

    /// Scales every size given in pixels by `scale` (1 on screen).
    pub fn set_pixel_scale(&mut self, scale: f32) {
        if scale != self.pixel_scale {
            self.pixel_scale = scale;
            self.invalidate();
        }
    }

    /// Chooses label text and halo colors for `background` rather than the
    /// background drawn (`None`), so they stay the same while an image is
    /// rendered over black and white to find its transparency.
    pub fn set_label_backdrop(&mut self, background: Option<[u8; 3]>) {
        if background != self.label_backdrop {
            self.label_backdrop = background;
            self.invalidate();
        }
    }

    /// Uploads a scene, growing GPU buffers as needed. Anything past the
    /// device's storage buffer limit is dropped with a warning.
    pub fn set_scene(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &SceneGeometry) {
        let max_bytes = max_binding(device);
        let spheres = clamp_count(scene.spheres, max_bytes, "spheres");
        let kept = spheres.len() as u64;
        let filtered: Vec<BondInstance>;
        let mut bonds = clamp_count(scene.bonds, max_bytes, "bonds");
        if kept < scene.spheres.len() as u64 {
            filtered = bonds
                .iter()
                .filter(|b| b.spheres.iter().all(|&s| u64::from(s) < kept))
                .copied()
                .collect();
            bonds = &filtered;
        }
        let pies = clamp_count(scene.pies, max_bytes, "pie words");

        let b = &mut self.buffers;
        upload(device, queue, &mut b.spheres, "spheres", bytemuck::cast_slice(spheres));
        upload(device, queue, &mut b.bonds, "bonds", bytemuck::cast_slice(bonds));
        upload(device, queue, &mut b.pies, "pies", bytemuck::cast_slice(pies));
        b.sphere_count = count_u32(spheres.len());
        b.bond_count = count_u32(bonds.len());
        b.pie_words = count_u32(pies.len());
        self.scene_version += 1;
        self.camera_cull.set_counts(device, b.sphere_count, b.bond_count);
        self.light_cull.set_counts(device, b.sphere_count, b.bond_count);
        self.bounds.spheres = extent(spheres.iter().map(|s| Vec3::from_array(s.position)));
        let fixed = SphereInstance::ELLIPSOID | SphereInstance::FIXED_RADIUS;
        let (fixed, scaled): (Vec<&SphereInstance>, Vec<&SphereInstance>) =
            spheres.iter().partition(|s| s.flags & fixed != 0);
        self.bounds.max_radius = scaled.iter().map(|s| s.radius).fold(0.0, f32::max);
        self.bounds.max_fixed_radius = fixed.iter().map(|s| s.radius).fold(0.0, f32::max);
        self.highlight = Highlight::new(device, b.sphere_count);
        if let Some(labels) = &mut self.labels {
            labels.set(device, queue, [], 0);
        }
        // Also binds the new buffers.
        self.set_lines(device, queue, scene.lines);
        self.set_triangles(device, queue, scene.triangles);
        self.set_arrows(device, queue, scene.arrows);
    }

    /// Replaces the arrows (moments, forces) only.
    pub fn set_arrows(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        arrows: &[ArrowInstance],
    ) {
        let arrows = clamp_count(arrows, max_binding(device), "arrows");
        let b = &mut self.buffers;
        upload(device, queue, &mut b.arrows, "arrows", bytemuck::cast_slice(arrows));
        b.arrow_count = count_u32(arrows.len());
        self.scene_version += 1;
        self.bounds.arrows = arrows
            .iter()
            .map(|a| extent([a.tail, a.tip].map(Vec3::from_array).into_iter()))
            .fold(None, union)
            .map(|(center, reach)| {
                let widest = arrows.iter().map(|a| a.radius).fold(0.0, f32::max);
                (center, reach + ARROW_HEAD_RADIUS * widest)
            });
        self.rebind(device);
    }

    pub fn arrow_count(&self) -> u32 {
        self.buffers.arrow_count
    }

    /// Replaces the lines (cell edges, hydrogen bonds, measurements) only.
    pub fn set_lines(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lines: &[LineInstance],
    ) {
        let lines = clamp_count(lines, max_binding(device), "lines");
        let b = &mut self.buffers;
        upload(device, queue, &mut b.lines, "lines", bytemuck::cast_slice(lines));
        b.line_count = count_u32(lines.len());
        self.bounds.lines = extent(lines.iter().flat_map(|l| [l.a, l.b]).map(Vec3::from_array));
        self.rebind(device);
    }

    /// Replaces the triangle meshes (polyhedra, lattice planes) only.
    pub fn set_triangles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        triangles: &[TriangleInstance],
    ) {
        let triangles = clamp_count(triangles, max_binding(device), "triangles");
        let (opaque, translucent): (Vec<TriangleInstance>, Vec<TriangleInstance>) =
            triangles.iter().partition(|t| t.is_opaque());
        let opaque_count = opaque.len();
        let mut sorted = opaque;
        sorted.extend(translucent);
        let b = &mut self.buffers;
        upload(device, queue, &mut b.triangles, "triangles", bytemuck::cast_slice(&sorted));
        b.opaque_triangles = count_u32(opaque_count);
        self.scene_version += 1;
        b.translucent_triangles = count_u32(sorted.len() - opaque_count);
        self.bounds.meshes =
            extent(sorted.iter().flat_map(|t| [t.a, t.b, t.c]).map(Vec3::from_array));
        self.rebind(device);
    }

    pub fn triangle_count(&self) -> u32 {
        self.buffers.opaque_triangles + self.buffers.translucent_triangles
    }

    /// Uploads the grid isosurfaces are made from (`None`: none), dropping
    /// the surfaces and the color grid.
    pub fn set_volume(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        volume: Option<&VolumeUpload>,
    ) {
        self.isosurfaces.set_volume(device, queue, volume);
        self.bounds.surfaces = None;
        self.scene_version += 1;
        self.invalidate();
    }

    /// Whether a grid is uploaded.
    pub fn has_volume(&self) -> bool {
        self.isosurfaces.has_volume()
    }

    /// Uploads a second grid over the same box (`None`: none), which
    /// isosurfaces with a color map take their colors from. Takes effect
    /// with the next [`set_isosurfaces`](Self::set_isosurfaces).
    pub fn set_color_grid(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grid: Option<&GridValues>,
    ) {
        self.isosurfaces.set_color_grid(device, queue, grid);
    }

    /// Computes the isosurfaces of the grid and draws them from now on,
    /// replacing those drawn; returns each one's triangle count. Waits for
    /// the GPU.
    pub fn set_isosurfaces(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surfaces: &[IsosurfaceSpec],
    ) -> Vec<u32> {
        let max = max_binding(device);
        let counts =
            self.isosurfaces.set_surfaces(device, queue, &self.layouts.surface, surfaces, max);
        self.bounds.surfaces = self.isosurfaces.surfaces.iter().map(|s| s.extent).fold(None, union);
        self.scene_version += 1;
        self.invalidate();
        counts
    }

    /// Vertices of isosurface `index`, three per triangle, read back from
    /// the GPU (for tests and export).
    pub fn isosurface_vertices(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        index: usize,
    ) -> Vec<SurfaceVertex> {
        self.isosurfaces.read_vertices(device, queue, index)
    }

    /// Draws `slices` from now on, replacing those drawn.
    pub fn set_slices(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, slices: &[SliceSpec]) {
        self.slices = slices
            .iter()
            .filter_map(|spec| Slice::new(device, queue, &self.layouts.slice, spec))
            .collect();
        self.bounds.slices = self.slices.iter().map(|s| s.extent).fold(None, union);
        self.temporal.reset = true;
    }

    /// Recolors the slices drawn, one style each in the order they were
    /// set, without sampling them again.
    pub fn set_slice_styles(&mut self, queue: &wgpu::Queue, styles: &[SliceStyle]) {
        for (slice, style) in self.slices.iter_mut().zip(styles) {
            slice.set_style(queue, style);
        }
        self.temporal.reset = true;
    }

    /// Uploads the grid volume rendering marches through (`None`: none);
    /// the style stays.
    pub fn set_volume_rendering(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grid: Option<&VolumeRenderGrid>,
    ) {
        self.volume_rendering.set_grid(device, queue, grid);
        self.temporal.reset = true;
    }

    /// Draws the volume rendering grid with `style` from now on (`None`:
    /// not at all).
    pub fn set_volume_render_style(
        &mut self,
        queue: &wgpu::Queue,
        style: Option<&VolumeRenderStyle>,
    ) {
        self.volume_rendering.set_style(queue, style);
        self.temporal.reset = true;
    }

    /// Whether a grid for volume rendering is uploaded.
    pub fn has_volume_rendering(&self) -> bool {
        self.volume_rendering.has_grid()
    }

    /// Slices drawn.
    pub fn slice_count(&self) -> usize {
        self.slices.len()
    }

    fn has_slices(&self, opaque: bool) -> bool {
        self.slices.iter().any(|s| s.opaque == opaque)
    }

    /// Draws the opaque or the translucent slices with the pipeline set.
    fn draw_slices(&self, pass: &mut wgpu::RenderPass<'_>, opaque: bool) {
        for slice in self.slices.iter().filter(|s| s.opaque == opaque) {
            pass.set_bind_group(1, &slice.bind, &[]);
            pass.draw(0..slice.vertex_count, 0..1);
        }
    }

    /// Whether isosurfaces, slices or volume rendering are drawn.
    pub fn draws_surfaces(&self) -> bool {
        self.has_surfaces(true)
            || self.has_surfaces(false)
            || !self.slices.is_empty()
            || self.volume_rendering.visible()
    }

    fn has_surfaces(&self, opaque: bool) -> bool {
        self.isosurfaces.surfaces.iter().any(|s| s.opaque == opaque && s.vertex_count > 0)
    }

    /// Draws the opaque or the translucent isosurfaces with the pipeline set.
    fn draw_surfaces(&self, pass: &mut wgpu::RenderPass<'_>, opaque: bool) {
        for surface in &self.isosurfaces.surfaces {
            if surface.opaque == opaque && surface.vertex_count > 0 {
                pass.set_bind_group(1, &surface.bind, &[]);
                pass.draw(0..surface.vertex_count, 0..1);
            }
        }
    }

    /// Bind groups for the current buffers; starts the image over.
    fn rebind(&mut self, device: &wgpu::Device) {
        let (layout, b) = (&self.layouts.geometry, &self.buffers);
        self.camera_bind =
            geometry_bind_group(device, layout, &self.camera_uniform, b, &self.camera_cull);
        self.light_bind =
            geometry_bind_group(device, layout, &self.light_uniform, b, &self.light_cull);
        self.invalidate();
    }

    /// Rewrites the spheres from index `first` on, e.g. to hide or show
    /// some. Positions should stay close: the shadow bounds are not updated.
    pub fn update_spheres(&mut self, queue: &wgpu::Queue, first: u32, spheres: &[SphereInstance]) {
        let available = self.buffers.sphere_count.saturating_sub(first) as usize;
        let spheres = &spheres[..spheres.len().min(available)];
        if spheres.is_empty() {
            return;
        }
        let offset = u64::from(first) * size_of::<SphereInstance>() as u64;
        queue.write_buffer(&self.buffers.spheres, offset, bytemuck::cast_slice(spheres));
        self.scene_version += 1;
        self.invalidate();
    }

    /// Rewrites all the spheres of the scene, which may have moved (a
    /// trajectory frame with the same spheres and bonds); the shadow bounds
    /// follow. Bonds keep joining the same spheres.
    pub fn move_spheres(&mut self, queue: &wgpu::Queue, spheres: &[SphereInstance]) {
        let count = (self.buffers.sphere_count as usize).min(spheres.len());
        let spheres = &spheres[..count];
        if spheres.is_empty() {
            return;
        }
        queue.write_buffer(&self.buffers.spheres, 0, bytemuck::cast_slice(spheres));
        self.bounds.spheres = extent(spheres.iter().map(|s| Vec3::from_array(s.position)));
        self.scene_version += 1;
        self.invalidate();
    }

    /// Marks spheres as selected: bit `i % 32` of `words[i / 32]` is sphere
    /// `i`. Missing words count as zero.
    pub fn set_selection(&mut self, words: &[u32]) {
        let h = &mut self.highlight;
        let mut changed = false;
        for (i, slot) in h.words.iter_mut().enumerate() {
            let word = words.get(i).copied().unwrap_or(0);
            changed |= *slot != word;
            *slot = word;
        }
        if changed {
            h.any = h.words.iter().any(|&w| w != 0);
            h.dirty = true;
        }
    }

    /// The object under the cursor, which gets a faint outline.
    pub fn set_hovered(&mut self, hovered: Picked) {
        let id = match hovered {
            Picked::Sphere(i) if i >= self.buffers.sphere_count => 0,
            Picked::Bond(i) if i >= self.buffers.bond_count => 0,
            picked => picked.id(),
        };
        if id != self.highlight.hovered {
            self.highlight.hovered = id;
            self.highlight.dirty = true;
        }
    }

    /// Replaces the labels: text drawn on the sphere of each index (one
    /// line, centered). An empty list removes them.
    pub fn set_labels<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        labels: impl IntoIterator<Item = (u32, &'a str)>,
    ) {
        let labels: Vec<(u32, &str)> = labels.into_iter().collect();
        self.label_texts = labels.iter().map(|&(i, t)| (i, t.to_owned())).collect();
        if self.labels.is_none() && labels.is_empty() {
            return;
        }
        let count = self.buffers.sphere_count;
        let layer = self.labels.get_or_insert_with(|| LabelLayer::new(device, queue));
        layer.set(device, queue, labels, count);
    }

    /// Replaces the labels at points (world positions, Å), such as measured
    /// values: drawn over everything in their own color. An empty list
    /// removes them.
    pub fn set_point_labels<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        labels: impl IntoIterator<Item = (Vec3, &'a str)>,
    ) {
        let labels: Vec<(Vec3, &str)> = labels.into_iter().collect();
        self.point_label_texts = labels.iter().map(|&(p, t)| (p, t.to_owned())).collect();
        if self.labels.is_none() && labels.is_empty() {
            return;
        }
        let layer = self.labels.get_or_insert_with(|| LabelLayer::new(device, queue));
        layer.set_points(device, queue, labels);
    }

    /// The texts of the labels on spheres, by sphere index.
    pub fn label_texts(&self) -> &[(u32, String)] {
        &self.label_texts
    }

    /// The texts of the labels at points.
    pub fn point_label_texts(&self) -> &[(Vec3, String)] {
        &self.point_label_texts
    }

    /// Leaves the labels out of the image (or brings them back).
    pub fn set_labels_hidden(&mut self, hidden: bool) {
        self.labels_hidden = hidden;
    }

    /// Draws atoms, bonds, meshes and arrows as background that still hides
    /// what lies behind it, so only surfaces, slices and volumes in front of
    /// them show (or goes back to drawing them).
    pub fn set_holdout(&mut self, holdout: bool) {
        if holdout != self.holdout {
            self.holdout = holdout;
            self.invalidate();
        }
    }

    /// Glyphs of the current labels.
    pub fn label_glyph_count(&self) -> u32 {
        self.labels.as_ref().map_or(0, LabelLayer::count)
    }

    pub fn settings(&self) -> &RenderSettings {
        &self.settings
    }

    pub fn set_settings(&mut self, settings: RenderSettings) {
        if settings != self.settings {
            self.settings = settings;
            self.invalidate();
        }
    }

    /// Starts accumulating anew, e.g. after the target was redrawn by others.
    pub fn invalidate(&mut self) {
        self.temporal.reset = true;
        self.shadow_key = None;
    }

    /// True while still frames are being accumulated: keep rendering until
    /// this turns false for the final image quality.
    pub fn needs_more_frames(&self) -> bool {
        self.settings.antialiasing
            && self.path_traced.is_none()
            && self.temporal.still < ACCUMULATED_FRAMES
    }

    pub fn sphere_count(&self) -> u32 {
        self.buffers.sphere_count
    }

    pub fn bond_count(&self) -> u32 {
        self.buffers.bond_count
    }

    /// Bytes of GPU memory held for scene data and culling.
    pub fn gpu_bytes(&self) -> u64 {
        let b = &self.buffers;
        b.spheres.size()
            + b.bonds.size()
            + b.pies.size()
            + b.lines.size()
            + b.triangles.size()
            + self.isosurfaces.gpu_bytes()
            + self.slices.iter().map(|s| s.gpu_bytes()).sum::<u64>()
            + self.volume_rendering.gpu_bytes()
            + b.arrows.size()
            + self.camera_cull.gpu_bytes()
            + self.light_cull.gpu_bytes()
            + self.highlight.gpu_bytes()
    }

    /// Renders one frame of `camera`'s view into `target`.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
        camera: &OrbitCamera,
    ) {
        let (width, height) = target.size();
        let view = camera.view_matrix();
        let unjittered = match self.window {
            Some(window) => window.matrix() * camera.projection_matrix(window.aspect),
            None => camera.projection_matrix(target.aspect()),
        };
        let pixel_scale = self.pixel_scale;
        let view_proj = unjittered * view;
        let s = self.settings;

        let traced = self.path_traced.is_some();
        let t = &mut self.temporal;
        let reset = t.reset || t.size != (width, height) || t.last_view_proj.is_none();
        let moved = !reset && t.last_view_proj != Some(view_proj);
        if reset || moved {
            t.still = 0;
        }
        // While still, each pixel averages its own frames (taa.wgsl).
        let weight = if !s.antialiasing || reset || traced {
            1.0
        } else if moved {
            MOVING_WEIGHT
        } else {
            0.0
        };
        let (jx, jy) = if s.antialiasing && !traced { jitter(t.frame) } else { (0.0, 0.0) };
        let (w, h) = (width as f32, height as f32);
        let proj = Mat4::from_translation(Vec3::new(2.0 * jx / w, 2.0 * jy / h, 0.0)) * unjittered;
        let prev_view_proj = t.last_view_proj.unwrap_or(view_proj);
        let noise_frame = if s.antialiasing { (t.frame % 1024) as f32 } else { 0.0 };
        let (history_in, history_out) = (t.history, 1 - t.history);
        t.last_view_proj = Some(view_proj);
        t.size = (width, height);
        t.reset = false;
        t.frame = t.frame.wrapping_add(1);
        t.still = t.still.saturating_add(1);
        t.history = history_out;
        if self.highlight.dirty {
            // Pixels whose marks change start over and need their frames.
            t.still = t.still.min(1);
        }

        let inv_view = view.inverse();
        let light_view_dir = KEY_LIGHT_DIR.normalize();
        let (light_view, light_proj, light_extent) = self.light_transform(inv_view, light_view_dir);
        let light_view_proj = light_proj * light_view;
        let b = &self.buffers;
        let shadows = s.drawn_shadows() > 0.0
            && !traced
            && (s.show_atoms && b.sphere_count > 0
                || s.show_bonds && !s.bond_lines && b.bond_count > 0
                || s.show_meshes && b.opaque_triangles > 0
                || s.show_arrows && b.arrow_count > 0
                || self.has_surfaces(true));
        let texel = 2.0 * light_extent / SHADOW_SIZE as f32;
        let bg = s.background.map(|c| srgb_to_linear(c) as f32);
        let geometry = [
            f32::from(camera.projection == Projection::Orthographic),
            s.atom_scale,
            s.uniform_atom_radius.unwrap_or(0.0),
            s.bond_radius,
        ];
        // Height of the whole image in pixels: a tile's target is only part.
        let image_height =
            self.window.map_or(height as f32, |w| height as f32 * 2.0 / (w.ndc[3] - w.ndc[1]));
        let flags = [f32::from(s.show_atoms), pixel_scale, image_height, f32::from(traced)];
        let marks = &mut self.highlight;
        let marks_changed = marks.dirty;
        if marks_changed {
            queue.write_buffer(&marks.shown, 0, bytemuck::cast_slice(&marks.shown_words));
            queue.write_buffer(&marks.current, 0, bytemuck::cast_slice(&marks.words));
        }
        let pick = [
            marks.hovered,
            marks.shown_hovered,
            u32::from(marks.any) | u32::from(marks.shown_any) << 1 | u32::from(marks_changed) << 2,
            0,
        ];
        if marks_changed {
            marks.shown_words.clone_from(&marks.words);
            marks.shown_any = marks.any;
            marks.shown_hovered = marks.hovered;
            marks.dirty = false;
        }
        let accent = s.highlight.map(|c| srgb_to_linear(c) as f32);
        let uniform = ViewUniform {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            inv_view: inv_view.to_cols_array_2d(),
            inv_proj: proj.inverse().to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            prev_view_proj: prev_view_proj.to_cols_array_2d(),
            light_dir: light_view_dir.extend(texel).to_array(),
            viewport: [w, h, 1.0 / w, 1.0 / h],
            geometry,
            shading: [
                s.lighting_index(),
                if traced { 0.0 } else { s.drawn_occlusion() },
                if shadows { s.drawn_shadows() } else { 0.0 },
                s.outlines,
            ],
            temporal: [weight, f32::from(!moved), noise_frame, s.exposure],
            background: [bg[0], bg[1], bg[2], 1.0],
            extra: [
                camera.orthographic_extent(),
                s.line_width * pixel_scale,
                s.occlusion_radius,
                camera.near_plane(),
            ],
            flags,
            highlight: [accent[0], accent[1], accent[2], s.highlight_width * pixel_scale],
            pick,
            // Pastel lines keep half the color's brightness as seen (0.5^2.2 of its light).
            style: [
                s.pastel.clamp(0.0, 1.0),
                if s.is_pastel() { 0.218 } else { 0.0 },
                f32::from(self.holdout),
                0.0,
            ],
        };
        queue.write_buffer(&self.camera_uniform, 0, bytemuck::bytes_of(&uniform));

        if shadows && self.shadow_key != Some(light_view_proj) {
            let size = SHADOW_SIZE as f32;
            let light = ViewUniform {
                view: light_view.to_cols_array_2d(),
                proj: light_proj.to_cols_array_2d(),
                inv_view: light_view.inverse().to_cols_array_2d(),
                inv_proj: light_proj.inverse().to_cols_array_2d(),
                viewport: [size, size, 1.0 / size, 1.0 / size],
                geometry: [1.0, geometry[1], geometry[2], geometry[3]],
                extra: [light_extent, 0.0, 0.0, 0.0],
                flags,
                ..ViewUniform::default()
            };
            queue.write_buffer(&self.light_uniform, 0, bytemuck::bytes_of(&light));
            self.shadow_passes(device, queue, encoder);
            self.shadow_key = Some(light_view_proj);
        }
        self.geometry_passes(device, queue, encoder, target);
        self.ao_pass(device, encoder, target);
        self.lighting_pass(device, encoder, target);
        if !traced && (s.show_meshes && self.buffers.translucent_triangles > 0)
            || !traced && self.has_surfaces(false)
            || self.has_slices(false)
            || self.volume_rendering.visible()
        {
            self.translucent_passes(device, encoder, target);
        }
        self.taa_pass(device, encoder, target, history_in, history_out);
        if let Some(labels) = self.labels.as_ref().filter(|_| !self.labels_hidden) {
            let backdrop = self.label_backdrop.map_or(bg, |c| c.map(|v| srgb_to_linear(v) as f32));
            let uniform = self.label_uniform(camera, view, unjittered, [w, h], backdrop);
            labels.draw(device, queue, encoder, target, &self.buffers.spheres, &uniform);
        }
    }

    /// What the label pass needs: the unjittered view, so text holds still,
    /// and colors that stand out on the background.
    fn label_uniform(
        &self,
        camera: &OrbitCamera,
        view: Mat4,
        proj: Mat4,
        [w, h]: [f32; 2],
        background: [f32; 3],
    ) -> LabelUniform {
        let s = &self.settings;
        let luma = 0.2126 * background[0] + 0.7152 * background[1] + 0.0722 * background[2];
        let text: [u8; 3] = if luma < 0.2 { [238, 241, 245] } else { [14, 16, 20] };
        let text = text.map(|c| srgb_to_linear(c) as f32);
        let accent = s.point_label_color.map(|c| srgb_to_linear(c) as f32);
        LabelUniform {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            viewport: [w, h, 1.0 / w, 1.0 / h],
            geometry: [
                f32::from(camera.projection == Projection::Orthographic),
                s.atom_scale,
                s.uniform_atom_radius.unwrap_or(0.0),
                f32::from(s.show_atoms),
            ],
            style: {
                let size = s.label_size * self.pixel_scale;
                LabelUniform::style(size, 0.16 * size, camera.near_plane())
            },
            text: [text[0], text[1], text[2], 1.0],
            halo: [background[0], background[1], background[2], 0.85],
            accent: [accent[0], accent[1], accent[2], 1.0],
        }
    }

    /// Light view and orthographic projection around the scene, and the
    /// half-size of the light's view volume.
    fn light_transform(&self, inv_view: Mat4, light_view_dir: Vec3) -> (Mat4, Mat4, f32) {
        let s = &self.settings;
        let atom = s.uniform_atom_radius.unwrap_or(self.bounds.max_radius * s.atom_scale);
        let atom = atom.max(self.bounds.max_fixed_radius);
        let (center, reach) = self.bounds.sphere();
        let extent = (reach + atom.max(s.bond_radius)) * 1.02 + 1e-3;
        let light_dir = inv_view.transform_vector3(light_view_dir).normalize();
        let camera_up = inv_view.transform_vector3(Vec3::Y);
        let up = if light_dir.dot(camera_up).abs() < 0.99 {
            camera_up
        } else {
            inv_view.transform_vector3(Vec3::X)
        };
        let view = look_to_mat4(center, -light_dir, up);
        (view, reversed_orthographic(extent, extent, -extent, extent), extent)
    }

    /// Atoms and bonds into the shadow map, culled from the light's view.
    fn shadow_passes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        let s = self.settings;
        let (spheres, bonds) = (s.show_atoms, s.show_bonds && !s.bond_lines);
        let size = (SHADOW_SIZE, SHADOW_SIZE);
        self.light_cull.prepare(device, queue, encoder, size, spheres, bonds, 0.0);
        for second in [false, true] {
            let b = &self.buffers;
            let cull = &self.light_cull;
            if second {
                cull.build_pyramid(device, encoder, &self.cull_pipelines, &self.shadow_view);
            }
            cull.cull(
                device,
                encoder,
                &self.cull_pipelines,
                &self.light_uniform,
                &b.spheres,
                &b.bonds,
                second,
            );
            let load = if second { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(0.0) };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if second { "shadow map, phase 2" } else { "shadow map, phase 1" }),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth_attachment(&self.shadow_view, load)),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.light_bind, &[]);
            let [sphere_args, bond_args] = draw_args(second);
            if spheres {
                pass.set_pipeline(&self.pipelines.sphere_shadow);
                pass.draw_indirect(&cull.state, sphere_args);
            }
            if bonds {
                pass.set_pipeline(&self.pipelines.bond_shadow);
                pass.draw_indirect(&cull.state, bond_args);
            }
            if second && s.show_meshes && b.opaque_triangles > 0 {
                pass.set_pipeline(&self.pipelines.mesh_shadow);
                pass.draw(0..b.opaque_triangles * 3, 0..1);
            }
            if second && self.has_surfaces(true) {
                pass.set_pipeline(&self.pipelines.surface_shadow);
                self.draw_surfaces(&mut pass, true);
            }
            if second && s.show_arrows && b.arrow_count > 0 {
                pass.set_pipeline(&self.pipelines.arrow_shadow);
                pass.draw(0..b.arrow_count * 6, 0..1);
            }
        }
    }

    /// The G-buffer in two culling phases; lines go last.
    fn geometry_passes(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
    ) {
        let s = self.settings;
        let margin = if s.bond_lines { s.line_width } else { 0.0 };
        self.camera_cull.prepare(
            device,
            queue,
            encoder,
            target.size(),
            s.show_atoms,
            s.show_bonds,
            margin,
        );
        for second in [false, true] {
            let b = &self.buffers;
            let cull = &self.camera_cull;
            if second {
                cull.build_pyramid(device, encoder, &self.cull_pipelines, &target.depth.view);
            }
            cull.cull(
                device,
                encoder,
                &self.cull_pipelines,
                &self.camera_uniform,
                &b.spheres,
                &b.bonds,
                second,
            );
            let load = |clear| {
                if second { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(clear) }
            };
            let attachment = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: load(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let depth_load = if second { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(0.0) };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if second { "g-buffer, phase 2" } else { "g-buffer, phase 1" }),
                color_attachments: &[
                    attachment(&target.albedo.view),
                    attachment(&target.normal.view),
                    attachment(&target.id.view),
                ],
                depth_stencil_attachment: Some(depth_attachment(&target.depth.view, depth_load)),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.camera_bind, &[]);
            let [sphere_args, bond_args] = draw_args(second);
            if s.show_atoms {
                pass.set_pipeline(&self.pipelines.sphere);
                pass.draw_indirect(&cull.state, sphere_args);
            }
            if s.show_bonds {
                let p = &self.pipelines;
                pass.set_pipeline(if s.bond_lines { &p.bond_line } else { &p.bond });
                pass.draw_indirect(&cull.state, bond_args);
            }
            if second && s.show_meshes && b.opaque_triangles > 0 {
                pass.set_pipeline(&self.pipelines.mesh);
                pass.draw(0..b.opaque_triangles * 3, 0..1);
            }
            if second && self.has_surfaces(true) {
                pass.set_pipeline(&self.pipelines.surface);
                self.draw_surfaces(&mut pass, true);
            }
            if second && self.has_slices(true) {
                pass.set_pipeline(&self.pipelines.slice);
                self.draw_slices(&mut pass, true);
            }
            if second && s.show_arrows && b.arrow_count > 0 {
                pass.set_pipeline(&self.pipelines.arrow);
                pass.draw(0..b.arrow_count * 6, 0..1);
            }
            if second && s.show_lines && b.line_count > 0 {
                pass.set_pipeline(&self.pipelines.line);
                pass.draw(0..b.line_count * 6, 0..1);
            }
        }
    }

    fn ao_pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
    ) {
        let enabled = self.settings.drawn_occlusion() > 0.0 && self.path_traced.is_none();
        let mut pass = fullscreen_pass(encoder, "ambient occlusion", &[&target.ao.view], 1.0);
        if enabled {
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("ambient occlusion"),
                layout: &self.layouts.ao,
                entries: &[
                    entry(0, self.camera_uniform.as_entire_binding()),
                    entry(1, wgpu::BindingResource::TextureView(&target.depth.view)),
                    entry(2, wgpu::BindingResource::TextureView(&target.normal.view)),
                ],
            });
            pass.set_pipeline(&self.pipelines.ao);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    fn lighting_pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
    ) {
        let view = wgpu::BindingResource::TextureView;
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("lighting"),
            layout: &self.layouts.lighting,
            entries: &[
                entry(0, self.camera_uniform.as_entire_binding()),
                entry(1, view(&target.depth.view)),
                entry(2, view(&target.albedo.view)),
                entry(3, view(&target.normal.view)),
                entry(4, view(&target.id.view)),
                entry(5, view(&target.ao.view)),
                entry(6, view(&self.shadow_view)),
                entry(7, wgpu::BindingResource::Sampler(&self.shadow_sampler)),
                entry(8, self.highlight.current.as_entire_binding()),
                entry(9, self.highlight.shown.as_entire_binding()),
                entry(10, view(self.path_traced.as_ref().unwrap_or(&self.no_trace))),
            ],
        });
        let mut pass = fullscreen_pass(encoder, "lighting", &[&target.hdr.view], 0.0);
        pass.set_pipeline(&self.pipelines.lighting);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Translucent triangles into the weighted blend targets, tested against
    /// the opaque depth, then composited over the lit image.
    fn translucent_passes(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
    ) {
        let b = &self.buffers;
        let clear = |view, value: f64| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: value,
                        g: value,
                        b: value,
                        a: value,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("translucent meshes"),
                color_attachments: &[
                    clear(&target.accum.view, 0.0),
                    clear(&target.reveal.view, 1.0),
                ],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.camera_bind, &[]);
            let traced = self.path_traced.is_some();
            if !traced && !self.holdout && self.settings.show_meshes && b.translucent_triangles > 0
            {
                pass.set_pipeline(&self.pipelines.mesh_translucent);
                let first = b.opaque_triangles * 3;
                pass.draw(first..first + b.translucent_triangles * 3, 0..1);
            }
            if !traced && self.has_surfaces(false) {
                pass.set_pipeline(&self.pipelines.surface_translucent);
                self.draw_surfaces(&mut pass, false);
            }
            if self.has_slices(false) {
                pass.set_pipeline(&self.pipelines.slice_translucent);
                self.draw_slices(&mut pass, false);
            }
        }
        if self.volume_rendering.visible() {
            self.volume_rendering.draw(device, encoder, target, &self.camera_uniform);
        }
        let view = wgpu::BindingResource::TextureView;
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("translucent composite"),
            layout: &self.layouts.translucency,
            entries: &[
                entry(0, self.camera_uniform.as_entire_binding()),
                entry(1, view(&target.accum.view)),
                entry(2, view(&target.reveal.view)),
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("translucent composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.hdr.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipelines.translucent_composite);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }

    fn taa_pass(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
        history_in: usize,
        history_out: usize,
    ) {
        let view = wgpu::BindingResource::TextureView;
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("temporal resolve"),
            layout: &self.layouts.taa,
            entries: &[
                entry(0, self.camera_uniform.as_entire_binding()),
                entry(1, view(&target.hdr.view)),
                entry(2, view(&target.history[history_in].view)),
                entry(3, view(&target.depth.view)),
                entry(4, wgpu::BindingResource::Sampler(&self.linear_sampler)),
            ],
        });
        let outputs = [&target.history[history_out].view, target.color_view()];
        let mut pass = fullscreen_pass(encoder, "temporal resolve", &outputs, 0.0);
        pass.set_pipeline(if target.color_format() == EXPORT_FORMAT {
            &self.pipelines.taa_export
        } else {
            &self.pipelines.taa
        });
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl Bounds {
    /// Center and radius of a sphere around everything.
    fn sphere(&self) -> (Vec3, f32) {
        [self.lines, self.meshes, self.arrows, self.surfaces, self.slices]
            .into_iter()
            .fold(self.spheres, union)
            .unwrap_or((Vec3::ZERO, 0.0))
    }
}

/// A sphere around `points`: the middle of their box, and the farthest.
fn extent(points: impl Iterator<Item = Vec3> + Clone) -> Extent {
    let (min, max) = points.clone().fold(None, |acc: Option<(Vec3, Vec3)>, p| {
        Some(acc.map_or((p, p), |(lo, hi)| (lo.min(p), hi.max(p))))
    })?;
    let center = 0.5 * (min + max);
    let reach = points.map(|p| p.distance_squared(center)).fold(0.0, f32::max).sqrt();
    Some((center, reach))
}

/// The smallest sphere around two spheres.
fn union(a: Extent, b: Extent) -> Extent {
    let ((ca, ra), (cb, rb)) = match (a, b) {
        (Some(a), Some(b)) => (a, b),
        (a, None) => return a,
        (None, b) => return b,
    };
    let d = ca.distance(cb);
    if d + rb <= ra {
        return Some((ca, ra));
    }
    if d + ra <= rb {
        return Some((cb, rb));
    }
    let r = 0.5 * (d + ra + rb);
    Some((ca + (cb - ca) * ((r - ra) / d), r))
}

/// Largest storage buffer the device binds.
fn max_binding(device: &wgpu::Device) -> u64 {
    let limits = device.limits();
    limits.max_storage_buffer_binding_size.min(limits.max_buffer_size)
}

/// Halton (2, 3) sub-pixel offset in (-0.5, 0.5) pixels, 16 frames long.
fn jitter(frame: u32) -> (f32, f32) {
    let index = frame % 16 + 1;
    (halton(index, 2) - 0.5, halton(index, 3) - 0.5)
}

fn halton(mut index: u32, base: u32) -> f32 {
    let mut fraction = 1.0;
    let mut result = 0.0;
    while index > 0 {
        fraction /= base as f32;
        result += fraction * (index % base) as f32;
        index /= base;
    }
    result
}

fn count_u32(len: usize) -> u32 {
    // Draw calls need 6 × count vertices.
    u32::try_from(len).ok().filter(|&n| n <= u32::MAX / 6).expect("clamped to the buffer limit")
}

fn clamp_count<'a, T>(items: &'a [T], max_bytes: u64, what: &str) -> &'a [T] {
    let size = size_of::<T>() as u64;
    let max = (max_bytes / size).min(u64::from(u32::MAX / 6));
    match usize::try_from(max) {
        Ok(max) if items.len() > max => {
            tracing::warn!(
                requested = items.len(),
                kept = max,
                "{what} exceed the GPU buffer limit"
            );
            &items[..max]
        }
        _ => items,
    }
}

fn storage_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(16).next_multiple_of(4),
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    })
}

/// The first `size` bytes of a storage buffer, read back. Waits for the GPU.
fn read_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    size: u64,
) -> Vec<u8> {
    if size == 0 {
        return Vec::new();
    }
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scene readback"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("scene readback") });
    encoder.copy_buffer_to_buffer(buffer, 0, &readback, 0, size);
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).expect("GPU poll failed during readback");
    rx.recv().expect("map callback dropped").expect("failed to map readback buffer");
    let bytes = readback.slice(..).get_mapped_range().expect("readback range not mapped").to_vec();
    readback.unmap();
    bytes
}

/// Writes `bytes`, replacing the buffer if it is too small.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    label: &str,
    bytes: &[u8],
) {
    if bytes.len() as u64 > buffer.size() {
        *buffer = storage_buffer(device, label, bytes.len() as u64);
    }
    if !bytes.is_empty() {
        queue.write_buffer(buffer, 0, bytes);
    }
}

fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

fn geometry_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    b: &SceneBuffers,
    cull: &Culler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("geometry"),
        layout,
        entries: &[
            entry(0, uniform.as_entire_binding()),
            entry(1, b.spheres.as_entire_binding()),
            entry(2, b.bonds.as_entire_binding()),
            entry(3, b.pies.as_entire_binding()),
            entry(4, b.lines.as_entire_binding()),
            entry(5, cull.sphere_list.as_entire_binding()),
            entry(6, cull.bond_list.as_entire_binding()),
            entry(7, b.triangles.as_entire_binding()),
            entry(8, b.arrows.as_entire_binding()),
        ],
    })
}

/// Offsets of the indirect sphere and bond draws of a culling phase.
fn draw_args(second: bool) -> [u64; 2] {
    if second {
        [ARGS_SPHERES_SECOND, ARGS_BONDS_SECOND]
    } else {
        [ARGS_SPHERES_FIRST, ARGS_BONDS_FIRST]
    }
}

fn depth_attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<f32>,
) -> wgpu::RenderPassDepthStencilAttachment<'_> {
    wgpu::RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(wgpu::Operations { load, store: wgpu::StoreOp::Store }),
        stencil_ops: None,
    }
}

/// A pass over color targets cleared to `clear` (gray), no depth.
fn fullscreen_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    targets: &[&wgpu::TextureView],
    clear: f64,
) -> wgpu::RenderPass<'e> {
    let attachments: Vec<_> = targets
        .iter()
        .map(|&view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: clear, g: clear, b: clear, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })
        })
        .collect();
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &attachments,
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl Layouts {
    fn new(device: &wgpu::Device) -> Self {
        use wgpu::ShaderStages as S;
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: wgpu::BufferSize::new(size_of::<ViewUniform>() as u64),
            },
            count: None,
        };
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler = |binding, kind| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::FRAGMENT,
            ty: wgpu::BindingType::Sampler(kind),
            count: None,
        };
        let depth = wgpu::TextureSampleType::Depth;
        let float = wgpu::TextureSampleType::Float { filterable: false };
        let filterable = wgpu::TextureSampleType::Float { filterable: true };
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        Self {
            surface: crate::isosurface::draw_layout(device),
            slice: crate::slice::draw_layout(device),
            geometry: layout(
                "geometry",
                &[
                    uniform(0, S::VERTEX_FRAGMENT),
                    storage(1),
                    storage(2),
                    storage(3),
                    storage(4),
                    storage(5),
                    storage(6),
                    storage(7),
                    storage(8),
                ],
            ),
            ao: layout(
                "ambient occlusion",
                &[uniform(0, S::FRAGMENT), texture(1, depth), texture(2, float)],
            ),
            lighting: layout(
                "lighting",
                &[
                    uniform(0, S::FRAGMENT),
                    texture(1, depth),
                    texture(2, float),
                    texture(3, float),
                    texture(4, wgpu::TextureSampleType::Uint),
                    texture(5, float),
                    texture(6, depth),
                    sampler(7, wgpu::SamplerBindingType::Comparison),
                    storage(8),
                    storage(9),
                    texture(10, float),
                ],
            ),
            translucency: layout(
                "translucent composite",
                &[uniform(0, S::FRAGMENT), texture(1, float), texture(2, float)],
            ),
            taa: layout(
                "temporal resolve",
                &[
                    uniform(0, S::FRAGMENT),
                    texture(1, float),
                    texture(2, filterable),
                    texture(3, depth),
                    sampler(4, wgpu::SamplerBindingType::Filtering),
                ],
            ),
        }
    }
}

impl Pipelines {
    fn new(device: &wgpu::Device, layouts: &Layouts) -> Self {
        let conservative = device.features().contains(wgpu::Features::SHADER_EARLY_DEPTH_TEST);
        tracing::debug!(conservative, "impostor depth");
        let [geometry, ao, lighting, translucency, taa] =
            shader_sources(conservative).map(|(name, source)| {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(name),
                    source: wgpu::ShaderSource::Wgsl(Cow::Owned(source)),
                })
            });
        let pipeline_layout = |label: &str, layout: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            })
        };
        let geometry_layout = pipeline_layout("geometry", &layouts.geometry);
        let surface_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("isosurfaces"),
            bind_group_layouts: &[Some(&layouts.geometry), Some(&layouts.surface)],
            immediate_size: 0,
        });
        let slice_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("slices"),
            bind_group_layouts: &[Some(&layouts.geometry), Some(&layouts.slice)],
            immediate_size: 0,
        });
        let target = |format| {
            Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
        };
        let gbuffer = [target(ALBEDO_FORMAT), target(NORMAL_FORMAT), target(ID_FORMAT)];
        let depth_state = wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        };
        let depth = Some(depth_state.clone());
        let make = |label: &str,
                    layout: &wgpu::PipelineLayout,
                    module: &wgpu::ShaderModule,
                    (vs, fs): (&str, &str),
                    targets: &[Option<wgpu::ColorTargetState>],
                    depth: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some(vs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: depth,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(fs),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let g = &geometry_layout;
        let fullscreen = |label, layout: &wgpu::BindGroupLayout, module, fs, targets: &[_]| {
            make(
                label,
                &pipeline_layout(label, layout),
                module,
                ("vs_fullscreen", fs),
                targets,
                None,
            )
        };
        Self {
            sphere: make(
                "atoms",
                g,
                &geometry,
                ("vs_sphere", "fs_sphere"),
                &gbuffer,
                depth.clone(),
            ),
            bond: make("bonds", g, &geometry, ("vs_bond", "fs_bond"), &gbuffer, depth.clone()),
            bond_line: make(
                "bond lines",
                g,
                &geometry,
                ("vs_bond_line", "fs_bond_line"),
                &gbuffer,
                depth.clone(),
            ),
            line: make("lines", g, &geometry, ("vs_line", "fs_line"), &gbuffer, depth.clone()),
            mesh: make("meshes", g, &geometry, ("vs_mesh", "fs_mesh"), &gbuffer, depth.clone()),
            arrow: make("arrows", g, &geometry, ("vs_arrow", "fs_arrow"), &gbuffer, depth.clone()),
            arrow_shadow: make(
                "arrow shadows",
                g,
                &geometry,
                ("vs_arrow", "fs_arrow_depth"),
                &[],
                depth.clone(),
            ),
            sphere_shadow: make(
                "atom shadows",
                g,
                &geometry,
                ("vs_sphere", "fs_sphere_depth"),
                &[],
                depth.clone(),
            ),
            bond_shadow: make(
                "bond shadows",
                g,
                &geometry,
                ("vs_bond", "fs_bond_depth"),
                &[],
                depth.clone(),
            ),
            mesh_shadow: make(
                "mesh shadows",
                g,
                &geometry,
                ("vs_mesh", "fs_mesh_depth"),
                &[],
                depth.clone(),
            ),
            mesh_translucent: make(
                "translucent meshes",
                g,
                &geometry,
                ("vs_mesh", "fs_mesh_translucent"),
                &translucent_targets(),
                Some(wgpu::DepthStencilState {
                    depth_write_enabled: Some(false),
                    ..depth_state.clone()
                }),
            ),
            surface: make(
                "isosurfaces",
                &surface_layout,
                &geometry,
                ("vs_surface", "fs_surface"),
                &gbuffer,
                depth.clone(),
            ),
            surface_shadow: make(
                "isosurface shadows",
                &surface_layout,
                &geometry,
                ("vs_surface", "fs_surface_depth"),
                &[],
                depth.clone(),
            ),
            surface_translucent: make(
                "translucent isosurfaces",
                &surface_layout,
                &geometry,
                ("vs_surface", "fs_surface_translucent"),
                &translucent_targets(),
                Some(wgpu::DepthStencilState {
                    depth_write_enabled: Some(false),
                    ..depth_state.clone()
                }),
            ),
            slice: make(
                "slices",
                &slice_layout,
                &geometry,
                ("vs_slice", "fs_slice"),
                &gbuffer,
                depth.clone(),
            ),
            slice_translucent: make(
                "translucent slices",
                &slice_layout,
                &geometry,
                ("vs_slice", "fs_slice_translucent"),
                &translucent_targets(),
                Some(wgpu::DepthStencilState {
                    depth_write_enabled: Some(false),
                    ..depth_state.clone()
                }),
            ),
            ao: fullscreen("ambient occlusion", &layouts.ao, &ao, "fs_ao", &[target(AO_FORMAT)]),
            lighting: fullscreen(
                "lighting",
                &layouts.lighting,
                &lighting,
                "fs_lighting",
                &[target(HDR_FORMAT)],
            ),
            translucent_composite: fullscreen(
                "translucent composite",
                &layouts.translucency,
                &translucency,
                "fs_oit_composite",
                &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    // Over the lit color; the alpha channel (restart flag) stays.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::SrcAlpha,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            ),
            taa: fullscreen(
                "temporal resolve",
                &layouts.taa,
                &taa,
                "fs_taa",
                &[target(HDR_FORMAT), target(COLOR_FORMAT)],
            ),
            taa_export: fullscreen(
                "temporal resolve, export",
                &layouts.taa,
                &taa,
                "fs_taa",
                &[target(HDR_FORMAT), target(EXPORT_FORMAT)],
            ),
        }
    }
}

/// Weighted blended transparency: summed weighted color, and the product
/// of (1 − opacity).
fn translucent_targets() -> [Option<wgpu::ColorTargetState>; 2] {
    let add = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    let reveal = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::OneMinusSrc,
        operation: wgpu::BlendOperation::Add,
    };
    [
        Some(wgpu::ColorTargetState {
            format: ACCUM_FORMAT,
            blend: Some(wgpu::BlendState { color: add, alpha: add }),
            write_mask: wgpu::ColorWrites::ALL,
        }),
        Some(wgpu::ColorTargetState {
            format: REVEAL_FORMAT,
            blend: Some(wgpu::BlendState { color: reveal, alpha: reveal }),
            write_mask: wgpu::ColorWrites::ALL,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaders_pass_naga_validation() {
        use naga::valid::Capabilities;
        for (conservative, capabilities) in
            [(false, Capabilities::empty()), (true, Capabilities::EARLY_DEPTH_TEST)]
        {
            let culling = crate::cull::shader_sources(COMMON);
            let labels = crate::labels::shader_source();
            let isosurfaces = crate::isosurface::shader_source();
            let volumes = ("volume rendering", crate::dvr::shader_source(COMMON));
            for (name, source) in shader_sources(conservative).into_iter().chain(culling).chain([
                labels,
                isosurfaces,
                volumes,
            ]) {
                let module = naga::front::wgsl::parse_str(&source)
                    .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), capabilities)
                    .validate(&module)
                    .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&source)));
            }
        }
    }

    #[test]
    fn the_temporal_shader_caps_frames_like_the_renderer() {
        let declaration = format!("const ACCUMULATED_FRAMES: f32 = {ACCUMULATED_FRAMES}.0;");
        assert!(TAA.contains(&declaration), "taa.wgsl should declare `{declaration}`");
    }

    #[test]
    fn jitter_stays_inside_the_pixel_and_averages_out() {
        let offsets: Vec<_> = (0..16).map(jitter).collect();
        assert!(offsets.iter().all(|&(x, y)| x.abs() < 0.5 && y.abs() < 0.5));
        let mean_x = offsets.iter().map(|o| o.0).sum::<f32>() / 16.0;
        let mean_y = offsets.iter().map(|o| o.1).sum::<f32>() / 16.0;
        assert!(mean_x.abs() < 0.05 && mean_y.abs() < 0.05, "{mean_x} {mean_y}");
    }

    #[test]
    fn bounds_hold_spheres_lines_and_meshes() {
        let points = [Vec3::new(-1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)];
        let lines = [Vec3::ZERO, Vec3::new(1.0, 4.0, 0.0)];
        let mesh = [Vec3::new(0.0, 0.0, 9.0)];
        let bounds = Bounds {
            spheres: extent(points.iter().copied()),
            lines: extent(lines.iter().copied()),
            meshes: extent(mesh.iter().copied()),
            arrows: extent([Vec3::new(0.0, -7.0, 0.0)].into_iter()),
            surfaces: None,
            slices: None,
            max_radius: 1.5,
            max_fixed_radius: 0.0,
        };
        let (center, reach) = bounds.sphere();
        for p in points.iter().chain(&lines).chain(&mesh).chain(&[Vec3::new(0.0, -7.0, 0.0)]) {
            assert!(p.distance(center) <= reach + 1e-5, "{p} outside");
        }
        assert_eq!(extent([].into_iter()), None);
        assert_eq!(Bounds::default().sphere(), (Vec3::ZERO, 0.0));
        let inner = Some((Vec3::ZERO, 1.0));
        assert_eq!(union(Some((Vec3::ZERO, 5.0)), inner), Some((Vec3::ZERO, 5.0)));
        assert_eq!(union(None, inner), inner);
    }
}
