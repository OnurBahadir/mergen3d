//! Vector images of the 3D scene (Phase 9b): SVG and PDF files in which
//! atoms, bonds, cell edges, polyhedra, lattice planes, arrows, labels and
//! measurements are shapes and text.
//!
//! What can be seen is found first: the view is drawn once at the image's
//! size (at most 4096 pixels a side) and the object ids it leaves are the
//! atoms, bonds, meshes and arrows written; lines and translucent faces,
//! which leave no ids, are written when they lie in the picture. The shapes
//! are then sorted by the depth of their centers and written far to near
//! (the painter's algorithm), shaded as the lighting model shades them
//! without ambient occlusion and shadows. Isosurfaces, slices and volume
//! rendering are pictures: one of them drawn alone goes under the shapes,
//! where shapes cover it, and one drawn with the shapes hiding but not
//! showing goes over them, so a surface in front of atoms stays in front.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use glam::{Mat3, Mat4, Vec2, Vec3, Vec4};
use mergen3d_render::{
    Lighting, OrbitCamera, Picked, Projection, RenderSettings, Renderer, SceneCopy, SphereInstance,
    Stylize, TriangleInstance, ViewportTarget,
};

use crate::export::{ExportJob, ExportOptions, ImageFormat, Progress};
use crate::plot::Color;
use crate::plot::paint::{Affine, Ramp, SceneCanvas, Shape, Stroke};
use crate::plot::pdf::PdfCanvas;
use crate::plot::svg::SvgCanvas;

/// Largest side of the picture that finds what is visible, and of the
/// surface pictures.
pub const MAX_PICTURE: u32 = 4096;
/// Toward the key light in view space, as the renderer has it.
const KEY_LIGHT_DIR: Vec3 = Vec3::new(-0.55, 0.68, 0.48);
const SPHERE_ROUGHNESS: f32 = 0.32;
const BOND_ROUGHNESS: f32 = 0.4;
const MESH_ROUGHNESS: f32 = 0.5;
/// Arrow head radius and longest head, in shaft radii (as `geometry.wgsl`).
const ARROW_HEAD_RADIUS: f32 = 2.2;
const ARROW_HEAD_LENGTH: f32 = 5.5;
/// Points around a disc when outlines of cylinders and cones are found.
const DISC_POINTS: usize = 16;

/// Everything a vector image is made of, taken from the renderer.
#[derive(Clone, Debug)]
pub struct VectorScene {
    pub scene: Arc<SceneCopy>,
    pub labels: Vec<(u32, String)>,
    pub point_labels: Vec<(Vec3, String)>,
    /// Object ids and depth (reversed Z, lines left out) of the visibility
    /// picture, row by row, and its size.
    pub ids: Vec<u32>,
    pub depth: Vec<f32>,
    pub picture: [u32; 2],
    /// Surfaces, slices and volumes: under the shapes, then over them
    /// (straight-alpha sRGB, the picture's size).
    pub layers: Option<[Vec<u8>; 2]>,
    pub camera: OrbitCamera,
    pub settings: RenderSettings,
    /// Image pixels per screen pixel, for sizes given in pixels.
    pub pixel_scale: f32,
    pub options: ExportOptions,
}

/// What was written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub shapes: usize,
    pub texts: usize,
    pub pictures: usize,
}

/// The size of the visibility and surface pictures for an image.
pub fn picture_size(width: u32, height: u32) -> [u32; 2] {
    let longest = width.max(height).max(1);
    if longest <= MAX_PICTURE {
        return [width.max(1), height.max(1)];
    }
    let scale = MAX_PICTURE as f32 / longest as f32;
    [
        ((width as f32 * scale).round() as u32).max(1),
        ((height as f32 * scale).round() as u32).max(1),
    ]
}

// ------------------------------------------------------------- capture ---

enum Stage {
    Ids,
    Under(Box<ExportJob>),
    Over(Box<ExportJob>),
    Done,
}

/// Takes what a vector image needs from the renderer, a frame at a time.
pub struct VectorCapture {
    camera: OrbitCamera,
    settings: RenderSettings,
    screen_height: u32,
    options: ExportOptions,
    stage: Stage,
    scene: Option<VectorScene>,
    under: Option<Vec<u8>>,
}

impl std::fmt::Debug for VectorCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VectorCapture({} × {})", self.options.width, self.options.height)
    }
}

impl VectorCapture {
    pub fn new(
        options: ExportOptions,
        camera: &OrbitCamera,
        settings: RenderSettings,
        screen_height: u32,
    ) -> Self {
        Self {
            camera: *camera,
            settings,
            screen_height,
            options,
            stage: Stage::Ids,
            scene: None,
            under: None,
        }
    }

    fn pixel_scale(&self) -> f32 {
        self.options.height as f32 / self.screen_height.max(1) as f32
    }

    /// A surface picture: transparent, at the picture's size.
    fn layer_job(&self, settings: RenderSettings) -> Result<ExportJob> {
        let [width, height] = picture_size(self.options.width, self.options.height);
        let options = ExportOptions {
            width,
            height,
            format: ImageFormat::Png8,
            transparent: true,
            dpi: self.options.dpi,
            marks: false,
        };
        // The same sizes in pixels relative to the picture as to the image.
        let screen = (self.screen_height as f32 * height as f32 / self.options.height as f32)
            .round()
            .max(1.0) as u32;
        ExportJob::new(std::path::PathBuf::new(), options, &self.camera, settings, screen)
    }

    pub fn step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
    ) -> Result<Progress> {
        match &mut self.stage {
            Stage::Ids => {
                let picture = picture_size(self.options.width, self.options.height);
                let target = ViewportTarget::new(device, picture[0], picture[1]);
                // Lines stay out of the depth: they are clipped against it.
                let ids =
                    RenderSettings { antialiasing: false, show_lines: false, ..self.settings };
                renderer.set_settings(ids);
                renderer.set_view_window(None);
                renderer.set_pixel_scale(
                    self.pixel_scale() * picture[1] as f32 / self.options.height as f32,
                );
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("vector image ids"),
                });
                renderer.render(device, queue, &mut encoder, &target, &self.camera);
                queue.submit([encoder.finish()]);
                let ids = target.read_ids(device, queue);
                let depth = target.read_depth(device, queue);
                self.scene = Some(VectorScene {
                    scene: Arc::new(renderer.read_scene(device, queue)),
                    labels: renderer.label_texts().to_vec(),
                    point_labels: renderer.point_label_texts().to_vec(),
                    ids,
                    depth,
                    picture,
                    layers: None,
                    camera: self.camera,
                    settings: self.settings,
                    pixel_scale: self.pixel_scale(),
                    options: self.options,
                });
                self.stage = if renderer.draws_surfaces() {
                    // Surfaces alone, for under the shapes.
                    renderer.set_labels_hidden(true);
                    let alone = RenderSettings {
                        show_atoms: false,
                        show_bonds: false,
                        show_lines: false,
                        show_meshes: false,
                        show_arrows: false,
                        ..self.settings
                    };
                    Stage::Under(Box::new(self.layer_job(alone)?))
                } else {
                    Stage::Done
                };
                Ok(self.progress())
            }
            Stage::Under(job) => {
                if let Progress::Working(_) = job.step(device, queue, renderer, None) {
                    return Ok(self.progress());
                }
                let Stage::Under(job) = std::mem::replace(&mut self.stage, Stage::Done) else {
                    unreachable!()
                };
                self.under = Some(job.into_image().rgba8());
                // Surfaces with the shapes hiding them but not drawn.
                renderer.set_holdout(true);
                let hidden = RenderSettings { show_lines: false, ..self.settings };
                self.stage = Stage::Over(Box::new(self.layer_job(hidden)?));
                Ok(self.progress())
            }
            Stage::Over(job) => {
                if let Progress::Working(_) = job.step(device, queue, renderer, None) {
                    return Ok(self.progress());
                }
                let Stage::Over(job) = std::mem::replace(&mut self.stage, Stage::Done) else {
                    unreachable!()
                };
                renderer.set_holdout(false);
                renderer.set_labels_hidden(false);
                let over = job.into_image().rgba8();
                let scene = self.scene.as_mut().expect("taken first");
                let mut under = self.under.take().expect("drawn before");
                // Under the shapes only where they cover the picture.
                for (pixel, &id) in under.as_chunks_mut::<4>().0.iter_mut().zip(&scene.ids) {
                    if id == 0 {
                        pixel[3] = 0;
                    }
                }
                scene.layers = Some([under, over]);
                Ok(Progress::Done)
            }
            Stage::Done => Ok(Progress::Done),
        }
    }

    fn progress(&self) -> Progress {
        Progress::Working(match &self.stage {
            Stage::Ids => 0.0,
            Stage::Under(job) => 0.1 + 0.4 * job.progress(),
            Stage::Over(job) => 0.5 + 0.45 * job.progress(),
            Stage::Done => return Progress::Done,
        })
    }

    /// Puts back how `renderer` draws the view on screen.
    pub fn restore(&self, renderer: &mut Renderer) {
        renderer.set_holdout(false);
        renderer.set_labels_hidden(false);
        renderer.set_view_window(None);
        renderer.set_pixel_scale(1.0);
        renderer.set_label_backdrop(None);
        renderer.set_settings(self.settings);
    }

    /// What was taken; `None` until done.
    pub fn into_scene(self) -> Option<VectorScene> {
        matches!(self.stage, Stage::Done).then_some(self.scene).flatten()
    }
}

// ------------------------------------------------------------- writing ---

/// Writes the image as SVG or PDF, as the format says.
pub fn write(scene: &VectorScene, path: &Path) -> Result<Stats> {
    let ExportOptions { width, height, dpi, format, .. } = scene.options;
    let size = [width as f32, height as f32];
    // Pixels become points at the chosen resolution.
    let scale = 72.0 / dpi.max(1.0);
    let (bytes, stats) = match format {
        ImageFormat::Pdf => {
            let mut canvas = PdfCanvas::with_scale(size, scale);
            let stats = draw(scene, &mut canvas)?;
            (canvas.finish(), stats)
        }
        _ => {
            let mut canvas = SvgCanvas::with_scale(size, scale);
            let stats = draw(scene, &mut canvas)?;
            (canvas.finish().into_bytes(), stats)
        }
    };
    std::fs::write(path, bytes).with_context(|| format!("could not write {}", path.display()))?;
    Ok(stats)
}

/// Where points of the scene land in the image.
#[derive(Clone, Copy, Debug)]
struct Projector {
    view: Mat4,
    proj: Mat4,
    size: Vec2,
    /// Image pixels per Å at depth 1 (perspective) or anywhere (orthographic).
    focal: f32,
    orthographic: bool,
    near: f32,
    /// The eye, and the direction toward it (world).
    eye: Vec3,
    toward: Vec3,
}

impl Projector {
    fn new(camera: &OrbitCamera, width: u32, height: u32) -> Self {
        let aspect = width as f32 / height.max(1) as f32;
        let proj = camera.projection_matrix(aspect);
        let inverse = camera.view_matrix().inverse();
        Self {
            eye: inverse.transform_point3(Vec3::ZERO),
            toward: inverse.transform_vector3(Vec3::Z).normalize(),
            view: camera.view_matrix(),
            proj,
            size: Vec2::new(width as f32, height as f32),
            focal: proj.y_axis.y * 0.5 * height as f32,
            orthographic: camera.projection == Projection::Orthographic,
            near: camera.near_plane(),
        }
    }

    fn view_space(&self, world: Vec3) -> Vec3 {
        self.view.transform_point3(world)
    }

    /// Whether a point of view space is in front of the eye.
    fn in_front(&self, v: Vec3) -> bool {
        self.orthographic || v.z < -self.near
    }

    /// Reversed-Z depth, as the depth buffer holds it, at view depth `z`.
    fn depth(&self, z: f32) -> f32 {
        let clip = self.proj * Vec4::new(0.0, 0.0, z, 1.0);
        clip.z / clip.w.max(1e-12)
    }

    /// Image position of a point of view space.
    fn screen(&self, v: Vec3) -> Vec2 {
        let clip = self.proj * v.extend(1.0);
        let ndc = Vec2::new(clip.x, clip.y) / clip.w.max(1e-6);
        Vec2::new((ndc.x + 1.0) * 0.5 * self.size.x, (1.0 - ndc.y) * 0.5 * self.size.y)
    }

    /// Pixels per Å at a point of view space.
    fn scale_at(&self, v: Vec3) -> f32 {
        if self.orthographic { self.focal } else { self.focal / (-v.z).max(1e-4) }
    }

    /// Radius in pixels of a sphere around a point of view space; `None`
    /// if the eye is inside it.
    fn sphere_radius(&self, v: Vec3, radius: f32) -> Option<f32> {
        if self.orthographic {
            return Some(radius * self.focal);
        }
        let d2 = v.length_squared() - radius * radius;
        (d2 > 0.0).then(|| self.focal * radius / d2.sqrt())
    }

    /// Whether a box of the image (min, max) meets the picture.
    fn shows(&self, min: Vec2, max: Vec2) -> bool {
        max.x >= 0.0 && max.y >= 0.0 && min.x <= self.size.x && min.y <= self.size.y
    }
}

/// Which atoms, bonds, meshes and arrows the visibility picture shows.
#[derive(Debug, Default)]
struct Visible {
    spheres: Vec<bool>,
    bonds: Vec<bool>,
    arrows: Vec<bool>,
    meshes: HashSet<u32>,
}

impl Visible {
    fn new(ids: &[u32], scene: &SceneCopy) -> Self {
        let mut v = Visible {
            spheres: vec![false; scene.spheres.len()],
            bonds: vec![false; scene.bonds.len()],
            arrows: vec![false; scene.arrows.len()],
            meshes: HashSet::new(),
        };
        let mut last = 0;
        for &id in ids {
            if id == last {
                continue;
            }
            last = id;
            let mark = |list: &mut Vec<bool>, i: u32| {
                if let Some(seen) = list.get_mut(i as usize) {
                    *seen = true;
                }
            };
            match Picked::from_id(id) {
                Picked::Nothing => {}
                Picked::Sphere(i) => mark(&mut v.spheres, i),
                Picked::Bond(i) => mark(&mut v.bonds, i),
                Picked::Arrow(i) => mark(&mut v.arrows, i),
                Picked::Mesh(object) => {
                    v.meshes.insert(object);
                }
            }
        }
        v
    }
}

/// The lighting model as vector shapes draw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Mode {
    Realistic,
    Classic,
    Toon,
    Pastel,
}

#[derive(Clone, Copy, Debug)]
struct Look {
    mode: Mode,
    outlines: f32,
    pastel: f32,
    exposure: f32,
    light: Vec3,
    /// Width of contour lines in image pixels.
    outline_width: f32,
}

impl Look {
    fn new(s: &RenderSettings, pixel_scale: f32) -> Self {
        let mode = match (s.lighting, s.stylize) {
            (Lighting::Realistic, _) => Mode::Realistic,
            (Lighting::Classic, _) => Mode::Classic,
            (Lighting::Stylized, Stylize::Toon) => Mode::Toon,
            (Lighting::Stylized, Stylize::Pastel) => Mode::Pastel,
        };
        Self {
            mode,
            outlines: s.outlines.clamp(0.0, 1.0),
            pastel: s.pastel.clamp(0.0, 1.0),
            exposure: s.exposure,
            light: KEY_LIGHT_DIR.normalize(),
            outline_width: 0.9 * pixel_scale.max(1.0),
        }
    }

    /// Display color of a surface of sRGB color `base` facing `n` (view
    /// space, toward the eye along +z), lit as the lighting pass lights it
    /// without occlusion and shadows.
    fn shade(&self, base: [u8; 3], n: Vec3, roughness: f32) -> [u8; 3] {
        self.light_of(base, n, roughness).to_array().map(linear_to_srgb)
    }

    /// As [`Look::shade`], in linear display light.
    fn light_of(&self, base: [u8; 3], n: Vec3, roughness: f32) -> Vec3 {
        let base = Vec3::from(base.map(srgb_to_linear));
        let view = Vec3::Z;
        let l = self.light;
        let out = match self.mode {
            Mode::Realistic => agx(self.exposure * realistic(base, n, view, roughness, l)),
            Mode::Classic => {
                let diffuse = n.dot(l).max(0.0);
                let h = (l + view).normalize();
                let specular = n.dot(h).max(0.0).powf(50.0) * 0.35;
                base * (0.3 + 0.75 * diffuse) + Vec3::splat(specular)
            }
            Mode::Toon => {
                let d = n.dot(l).max(0.0);
                let tone =
                    0.58 + 0.27 * smoothstep(0.18, 0.22, d) + 0.15 * smoothstep(0.62, 0.66, d);
                let h = (l + view).normalize();
                let highlight = smoothstep(0.955, 0.962, n.dot(h)) * 0.4;
                base * tone + Vec3::splat(highlight)
            }
            Mode::Pastel => {
                let light = 0.94 + 0.06 * n.dot(l).max(0.0);
                let soft = base.powf(1.0 / 2.2).lerp(Vec3::ONE, self.pastel);
                (soft * light).powf(2.2)
            }
        };
        out.clamp(Vec3::ZERO, Vec3::ONE)
    }

    /// Flat fill of pastel shapes.
    fn flat(&self, base: [u8; 3]) -> [u8; 3] {
        self.shade(base, Vec3::Z, SPHERE_ROUGHNESS)
    }

    /// Contour line along a shape of display color `fill`, `fade` as strong
    /// as the contours of the view where the shape lies.
    fn outline(&self, fill: [u8; 3], fade: f32) -> Option<Stroke> {
        let strength = self.outlines * fade;
        if strength < 0.02 {
            return None;
        }
        let color = if self.mode == Mode::Pastel {
            // A darker shade of the color: 0.218 of its light, half as bright.
            let keep = 1.0 - strength * (1.0 - 0.218);
            let [r, g, b] = fill.map(|c| linear_to_srgb(srgb_to_linear(c) * keep));
            [r, g, b, 255]
        } else {
            [0, 0, 0, (strength * 255.0).round() as u8]
        };
        Some(Stroke::solid(self.outline_width, color))
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn srgb_to_linear(c: u8) -> f32 {
    mergen3d_render::srgb_to_linear(c) as f32
}

fn linear_to_srgb(x: f32) -> u8 {
    let x = x.clamp(0.0, 1.0);
    let s = if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

// The realistic model of `shading.wgsl`, with the studio environment.
const KEY_LIGHT: f32 = 3.3;
const SKY: Vec3 = Vec3::new(0.30, 0.32, 0.36);
const FLOOR: Vec3 = Vec3::new(0.07, 0.065, 0.06);
const FILL: Vec3 = Vec3::new(0.10, 0.10, 0.10);

fn environment(d: Vec3) -> Vec3 {
    FLOOR.lerp(SKY, smoothstep(-0.35, 0.65, d.y)) + FILL * d.z.max(0.0)
}

fn irradiance(n: Vec3) -> Vec3 {
    FLOOR.lerp(SKY, 0.5 + 0.5 * n.y) + FILL * (0.25 + 0.5 * n.z.max(0.0))
}

fn env_brdf(f0: f32, roughness: f32, n_dot_v: f32) -> f32 {
    let c0 = [-1.0, -0.0275, -0.572, 0.022];
    let c1 = [1.0, 0.0425, 1.04, -0.04];
    let r: [f32; 4] = std::array::from_fn(|i| roughness * c0[i] + c1[i]);
    let a004 = (r[0] * r[0]).min((-9.28 * n_dot_v).exp2()) * r[0] + r[1];
    let ab = [-1.04 * a004 + r[2], 1.04 * a004 + r[3]];
    f0 * ab[0] + ab[1]
}

fn realistic(base: Vec3, n: Vec3, view: Vec3, roughness: f32, l: Vec3) -> Vec3 {
    use std::f32::consts::PI;
    let h = (l + view).normalize();
    let n_dot_l = n.dot(l).max(0.0);
    let n_dot_v = n.dot(view).max(1e-4);
    let n_dot_h = n.dot(h).max(0.0);
    let v_dot_h = view.dot(h).max(0.0);
    let a = roughness * roughness;
    let a2 = a * a;
    let f0 = 0.04;
    let dd = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let distribution = a2 / (PI * dd * dd);
    let vis = 0.5
        / (n_dot_l * (n_dot_v * n_dot_v * (1.0 - a2) + a2).sqrt()
            + n_dot_v * (n_dot_l * n_dot_l * (1.0 - a2) + a2).sqrt()
            + 1e-6);
    let fresnel = f0 + (1.0 - f0) * (1.0 - v_dot_h).powi(5);
    let specular = distribution * vis * fresnel;
    let diffuse = base / PI * (1.0 - fresnel);
    let direct = (diffuse + Vec3::splat(specular)) * (KEY_LIGHT * n_dot_l);
    let reflection = (-view) - 2.0 * (-view).dot(n) * n;
    let env_specular = environment(reflection).lerp(irradiance(reflection), roughness)
        * env_brdf(f0, roughness, n_dot_v);
    let ambient = base * irradiance(n) * (1.0 - f0) + env_specular;
    direct + ambient
}

fn agx(color: Vec3) -> Vec3 {
    let inset = Mat3::from_cols_array(&[
        0.842_479_06,
        0.042_328_242,
        0.042_375_655,
        0.078_433_6,
        0.878_468_6,
        0.078_433_6,
        0.079_223_745,
        0.079_166_13,
        0.879_143,
    ]);
    let outset = Mat3::from_cols_array(&[
        1.196_879,
        -0.052_896_85,
        -0.052_971_635,
        -0.098_020_88,
        1.151_903_1,
        -0.098_043_45,
        -0.099_029_74,
        -0.098_961_18,
        1.151_073_7,
    ]);
    let (min_ev, max_ev) = (-12.473_93, 4.026_069);
    let mut x = inset * color.max(Vec3::splat(1e-10));
    x = Vec3::new(x.x.log2(), x.y.log2(), x.z.log2())
        .clamp(Vec3::splat(min_ev), Vec3::splat(max_ev));
    x = (x - min_ev) / (max_ev - min_ev);
    let x2 = x * x;
    let x4 = x2 * x2;
    x = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x
        - Vec3::splat(0.00232);
    let luma = x.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    x = x.max(Vec3::ZERO).powf(1.35);
    x = Vec3::splat(luma) + 1.4 * (x - Vec3::splat(luma));
    x = outset * x;
    x.clamp(Vec3::ZERO, Vec3::ONE).powf(2.2)
}

/// Gradients shared by shapes of one color and orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum RampKey {
    /// A sphere lit from the key light.
    Sphere([u8; 3]),
    /// A cylinder across its width, by the quantized direction of its axis
    /// on the screen (tens of degrees) and toward the eye (tenths).
    Cylinder([u8; 3], u8, i8),
}

/// Samples along a ramp, reduced to the stops a straight blend between
/// them reproduces within 2 levels.
fn reduce(samples: &[[u8; 3]]) -> Vec<(f32, [u8; 3])> {
    let last = samples.len() - 1;
    let offset = |i: usize| i as f32 / last.max(1) as f32;
    let mut stops = vec![(0.0, samples[0])];
    let mut anchor = 0;
    while anchor < last {
        let mut reach = anchor + 1;
        for end in anchor + 2..=last {
            let fits = (anchor + 1..end).all(|k| {
                let t = (k - anchor) as f32 / (end - anchor) as f32;
                (0..3).all(|c| {
                    let a = f32::from(samples[anchor][c]);
                    let b = f32::from(samples[end][c]);
                    (a + t * (b - a) - f32::from(samples[k][c])).abs() <= 2.0
                })
            });
            if !fits {
                break;
            }
            reach = end;
        }
        stops.push((offset(reach), samples[reach]));
        anchor = reach;
    }
    stops
}

/// The canonical axis of a cylinder ramp key.
fn cylinder_axis(angle: u8, tilt: i8) -> Vec3 {
    let a = f32::from(angle) * 10f32.to_radians();
    let z = f32::from(tilt) / 10.0;
    let flat = (1.0 - z * z).max(0.0).sqrt();
    Vec3::new(flat * a.cos(), flat * a.sin(), z)
}

/// Quantizes a view-space axis, turned to point up the screen; returns the
/// key and the turned axis.
fn cylinder_key(color: [u8; 3], axis: Vec3) -> (RampKey, Vec3) {
    let axis = if axis.y < 0.0 || (axis.y == 0.0 && axis.x < 0.0) { -axis } else { axis };
    let angle = axis.y.atan2(axis.x).to_degrees().rem_euclid(180.0);
    let angle = ((angle / 10.0).round() as u8) % 18;
    let tilt = (axis.z * 10.0).round().clamp(-9.0, 9.0) as i8;
    (RampKey::Cylinder(color, angle, tilt), axis)
}

/// Across a cylinder: the side direction (+1 of the ramp) and the
/// direction toward the eye, both normal to the axis.
fn cylinder_frame(axis: Vec3) -> (Vec3, Vec3) {
    let side = axis.cross(Vec3::Z);
    let side = if side.length_squared() < 1e-8 { Vec3::X } else { side.normalize() };
    let toward = side.cross(axis).normalize_or(Vec3::Z);
    let toward = if toward.z < 0.0 { -toward } else { toward };
    (side, toward)
}

fn make_ramp(look: &Look, key: RampKey) -> Ramp {
    const SAMPLES: usize = 97;
    match key {
        RampKey::Sphere(color) => {
            // From the highlight (where the normal is halfway between light
            // and eye) to the rim on the side away from the light.
            let h = (look.light + Vec3::Z).normalize();
            let focus = Vec2::new(h.x, -h.y);
            let away = if focus.length() < 1e-4 { Vec2::Y } else { -focus.normalize() };
            // Where the ray from the focus leaves the unit circle.
            let b = focus.dot(away);
            let t = -b + (b * b - focus.length_squared() + 1.0).sqrt();
            let rim = focus + away * t;
            let normal = |p: Vec2| {
                let p = p.clamp_length_max(1.0);
                Vec3::new(p.x, -p.y, (1.0 - p.length_squared()).max(0.0).sqrt()).normalize()
            };
            let samples: Vec<[u8; 3]> = (0..SAMPLES)
                .map(|k| {
                    let t = k as f32 / (SAMPLES - 1) as f32;
                    if look.mode == Mode::Toon {
                        // Bands as rings around the highlight.
                        return look.shade(color, normal(focus.lerp(rim, t)), SPHERE_ROUGHNESS);
                    }
                    // Smooth light: each ring of the gradient takes the mean
                    // of the sphere's light around it, so lit and shaded
                    // sides of the rim balance.
                    const AROUND: usize = 32;
                    let center = focus * (1.0 - t);
                    let sum: Vec3 = (0..AROUND)
                        .map(|i| {
                            let a = std::f32::consts::TAU * i as f32 / AROUND as f32;
                            let p = center + t * Vec2::from_angle(a);
                            look.light_of(color, normal(p), SPHERE_ROUGHNESS)
                        })
                        .sum();
                    (sum / AROUND as f32).to_array().map(linear_to_srgb)
                })
                .collect();
            Ramp { stops: reduce(&samples), radial: Some(focus.to_array()) }
        }
        RampKey::Cylinder(color, angle, tilt) => {
            let (side, toward) = cylinder_frame(cylinder_axis(angle, tilt));
            let samples: Vec<[u8; 3]> = (0..SAMPLES)
                .map(|k| {
                    let s = -1.0 + 2.0 * k as f32 / (SAMPLES - 1) as f32;
                    let n = s * side + (1.0 - s * s).max(0.0).sqrt() * toward;
                    look.shade(color, n.normalize_or(Vec3::Z), BOND_ROUGHNESS)
                })
                .collect();
            Ramp { stops: reduce(&samples), radial: None }
        }
    }
}

/// A shape to draw, at the depth of its center.
#[derive(Clone, Debug)]
enum Item {
    Sphere {
        center: Vec2,
        radius: f32,
        color: [u8; 3],
    },
    /// An atom drawn as an ellipsoid: the unit circle's image.
    Ellipse {
        frame: Affine,
        color: [u8; 3],
    },
    /// An atom of several species: the largest share's color under the
    /// visible part of each wedge.
    Pie {
        frame: Affine,
        base: [u8; 3],
        wedges: Vec<([u8; 3], Vec<[f32; 2]>)>,
    },
    /// A bond a few pixels wide: a line in its mean color.
    Rod {
        a: [f32; 2],
        b: [f32; 2],
        width: f32,
        color: [u8; 3],
        key: RampKey,
    },
    /// A bond half, an arrow's shaft or head: a filled outline shaded
    /// across `frame` (ramp space to image) and the contour line drawn.
    Solid {
        hull: Vec<[f32; 2]>,
        contour: Vec<[f32; 2]>,
        color: [u8; 3],
        key: RampKey,
        frame: Affine,
    },
    Face {
        points: Vec<[f32; 2]>,
        color: Color,
        edges: Vec<([[f32; 2]; 2], [u8; 3])>,
    },
    Line {
        a: [f32; 2],
        b: [f32; 2],
        color: [u8; 3],
        dash: Option<[f32; 3]>,
    },
}

/// The convex hull of points, counterclockwise on the image (y down);
/// each point keeps its tag.
fn hull<T: Copy>(mut points: Vec<(Vec2, T)>) -> Vec<(Vec2, T)> {
    points.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.0.y.total_cmp(&b.0.y)));
    points.dedup_by(|a, b| (a.0 - b.0).length_squared() < 1e-8);
    if points.len() < 3 {
        return points;
    }
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut lower: Vec<(Vec2, T)> = Vec::new();
    for &p in &points {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2].0, lower[lower.len() - 1].0, p.0) <= 0.0
        {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(Vec2, T)> = Vec::new();
    for &p in points.iter().rev() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2].0, upper[upper.len() - 1].0, p.0) <= 0.0
        {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Points of a disc of `radius` around `center` normal to `axis` (view space).
fn disc(center: Vec3, axis: Vec3, radius: f32) -> impl Iterator<Item = Vec3> {
    let (u, w) = axis.normalize_or(Vec3::Z).any_orthonormal_pair();
    (0..DISC_POINTS).map(move |i| {
        let t = std::f32::consts::TAU * i as f32 / DISC_POINTS as f32;
        center + radius * (t.cos() * u + t.sin() * w)
    })
}

/// Points on the image.
type Points = Vec<[f32; 2]>;

/// The outline of a solid made of discs (and points), with the contour
/// left open across the discs tagged `false` (a bond's middle).
fn solid_outline(
    p: &Projector,
    parts: &[(Vec3, f32, bool)],
    axis: Vec3,
) -> Option<(Points, Points)> {
    let mut points = Vec::with_capacity(parts.len() * DISC_POINTS);
    for &(center, radius, closed) in parts {
        if !p.in_front(center) {
            return None;
        }
        if radius > 0.0 {
            points.extend(disc(center, axis, radius).map(|q| (p.screen(q), closed)));
        } else {
            points.push((p.screen(center), closed));
        }
    }
    let outline = hull(points);
    if outline.len() < 3 {
        return None;
    }
    let shape: Vec<[f32; 2]> = outline.iter().map(|(q, _)| q.to_array()).collect();
    // The contour starts after the open part and runs around to it.
    let contour = match outline.iter().position(|o| !o.1) {
        Some(_) => {
            let n = outline.len();
            let start = (0..n).find(|&i| !outline[i].1 && outline[(i + 1) % n].1);
            match start {
                Some(start) => {
                    let mut line = vec![outline[start].0.to_array()];
                    let mut i = (start + 1) % n;
                    while outline[i].1 {
                        line.push(outline[i].0.to_array());
                        i = (i + 1) % n;
                    }
                    line.push(outline[i].0.to_array());
                    line
                }
                None => Vec::new(),
            }
        }
        None => {
            let mut line = shape.clone();
            line.push(shape[0]);
            line
        }
    };
    Some((shape, contour))
}

/// Ramp key and frame shading a cylinder of view-space `axis` from `start`
/// on the image, `radius` pixels wide.
fn cylinder_shading(color: [u8; 3], axis: Vec3, start: Vec2, radius: f32) -> (RampKey, Affine) {
    let (key, turned) = cylinder_key(color, axis);
    let (side, _) = cylinder_frame(turned);
    // Image direction of the ramp's +1 side (y down).
    let across = Vec2::new(side.x, -side.y).normalize_or(Vec2::X);
    let along = Vec2::new(-across.y, across.x);
    let r = radius.max(1e-3);
    (key, [along.x, along.y, across.x * r, across.y * r, start.x, start.y])
}

struct Builder<'a> {
    p: Projector,
    s: &'a RenderSettings,
    scene: &'a SceneCopy,
    pixel_scale: f32,
    /// Depth of the center, how strong contours are there, the shape.
    items: Vec<(f32, f32, Item)>,
    /// Visible atoms by position (to 0.01 Å; view space) with their drawn
    /// radii, for the arrows on them.
    atoms: HashMap<[i32; 3], (Vec3, f32)>,
    /// The depth of the visibility picture, to clip lines against.
    depth: DepthPicture<'a>,
}

impl Builder<'_> {
    /// The atom at `q` (view space, within 0.005 Å): its center and radius.
    fn atom_at(&self, q: Vec3) -> Option<(Vec3, f32)> {
        if self.atoms.is_empty() {
            return None;
        }
        let scaled = q * 100.0;
        let (low, high) = (scaled.floor().as_ivec3(), scaled.ceil().as_ivec3());
        (0..8).find_map(|k: i32| {
            let pick = |axis: usize| if k >> axis & 1 == 0 { low[axis] } else { high[axis] };
            let &(center, radius) = self.atoms.get(&[pick(0), pick(1), pick(2)])?;
            (center.distance(q) < 0.005).then_some((center, radius))
        })
    }
}

/// Bonds narrower than this many pixels are drawn as lines.
const ROD_WIDTH: f32 = 3.0;

impl Builder<'_> {
    /// How strong contours are at a point of view space: they fade out
    /// where a pixel spans 0.08 to 0.3 Å, as in the view (`lighting.wgsl`).
    fn fade(&self, v: Vec3) -> f32 {
        1.0 - smoothstep(0.08, 0.3, 1.0 / self.p.scale_at(v).max(1e-6))
    }

    /// Drawn radius of a sphere, as `geometry.wgsl` has it.
    fn radius(&self, sphere: &SphereInstance) -> f32 {
        if sphere.flags & (SphereInstance::ELLIPSOID | SphereInstance::FIXED_RADIUS) != 0 {
            sphere.radius
        } else {
            self.s.uniform_atom_radius.unwrap_or(sphere.radius * self.s.atom_scale)
        }
    }

    fn color(packed: u32) -> [u8; 3] {
        let [r, g, b, _] = packed.to_le_bytes();
        [r, g, b]
    }

    fn sphere(&mut self, sphere: &SphereInstance) {
        let v = self.p.view_space(Vec3::from(sphere.position));
        if !self.p.in_front(v) {
            return;
        }
        let center = self.p.screen(v);
        let color = Self::color(sphere.color);
        let offset = (sphere.flags & SphereInstance::PIE_OFFSET) as usize;
        let words = &self.scene.pies;
        if sphere.flags & SphereInstance::ELLIPSOID != 0 {
            let Some(m) = words.get(offset..offset + 6) else { return };
            let m: Vec<f32> = m.iter().map(|&w| f32::from_bits(w)).collect();
            let matrix =
                Mat3::from_cols_array(&[m[0], m[3], m[4], m[3], m[1], m[5], m[4], m[5], m[2]]);
            if matrix.determinant().abs() < 1e-12 {
                return;
            }
            // The shadow of x M xᵀ = 1 along the view: the 2 × 2 corner of
            // the view's turn of M⁻¹.
            let turn = Mat3::from_mat4(self.p.view);
            let shape = turn * matrix.inverse() * turn.transpose();
            let (a, b, c) = (shape.x_axis.x, shape.y_axis.x, shape.y_axis.y);
            let mean = 0.5 * (a + c);
            let spread = (0.25 * (a - c) * (a - c) + b * b).sqrt();
            let (big, small) = ((mean + spread).max(0.0).sqrt(), (mean - spread).max(0.0).sqrt());
            let angle = if b.abs() < 1e-9 && a >= c { 0.0 } else { (mean + spread - a).atan2(b) };
            let scale = self.p.scale_at(v);
            // View y is up; the image's is down.
            let (sin, cos) = (-angle).sin_cos();
            let frame = [
                cos * big * scale,
                sin * big * scale,
                -sin * small * scale,
                cos * small * scale,
                center.x,
                center.y,
            ];
            let reach = big * scale;
            if self.p.shows(center - Vec2::splat(reach), center + Vec2::splat(reach)) {
                self.items.push((-v.z, self.fade(v), Item::Ellipse { frame, color }));
            }
            return;
        }
        let Some(radius) = self.p.sphere_radius(v, self.radius(sphere)) else { return };
        if !self.p.shows(center - Vec2::splat(radius), center + Vec2::splat(radius)) {
            return;
        }
        if sphere.flags & SphereInstance::PIE != 0 {
            let Some(&count) = words.get(offset) else { return };
            let frame = [radius, 0.0, 0.0, radius, center.x, center.y];
            let world = Vec3::from(sphere.position);
            let drawn = self.radius(sphere);
            let mut wedges = Vec::new();
            let mut base = (0.0, color);
            let mut from = 0.0f32;
            for i in 0..count as usize {
                let (Some(&c), Some(&end)) =
                    (words.get(offset + 1 + 2 * i), words.get(offset + 2 + 2 * i))
                else {
                    break;
                };
                let to = f32::from_bits(end).clamp(from, 1.0);
                let c = Self::color(c);
                if to - from > base.0 {
                    base = (to - from, c);
                }
                // Wedges run around world z from azimuth −π (`pie_color`).
                let phi = |f: f32| std::f32::consts::TAU * f - std::f32::consts::PI;
                wedges.push((c, phi(from), phi(to)));
                from = to;
            }
            // The largest share fills the disc; the others, each at most
            // half the sphere and so one piece, are drawn on it.
            let wedges = wedges
                .into_iter()
                .filter(|&(c, a, b)| c != base.1 || b - a < base.0 * std::f32::consts::TAU - 1e-6)
                .filter_map(|(c, a, b)| Some((c, self.lune(world, drawn, a, b)?)))
                .collect();
            let item = Item::Pie { frame, base: base.1, wedges };
            self.items.push((-v.z, self.fade(v), item));
            return;
        }
        self.items.push((-v.z, self.fade(v), Item::Sphere { center, radius, color }));
    }

    /// The visible part of a sphere's slice between azimuths `from` and
    /// `to` around world z, as an outline on the image.
    fn lune(&self, center: Vec3, radius: f32, from: f32, to: f32) -> Option<Vec<[f32; 2]>> {
        use std::f32::consts::{PI, TAU};
        if to - from <= 1e-6 || radius <= 0.0 {
            return None;
        }
        // Visible points q have (q − c)·t ≥ h: half the sphere in an
        // orthographic view, a little less in perspective.
        let (t, h) = if self.p.orthographic {
            (self.p.toward, 0.0)
        } else {
            let d = self.p.eye - center;
            let distance = d.length();
            if distance <= radius {
                return None;
            }
            (d / distance, radius * radius / distance)
        };
        let k = h / radius;
        let point = |theta: f32, phi: f32| {
            let q = center
                + radius * Vec3::new(theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos());
            self.p.screen(self.p.view_space(q)).to_array()
        };
        let steps = ((to - from) / TAU * 96.0).ceil().max(4.0) as usize;
        let (mut near, mut far) = (Vec::new(), Vec::new());
        let mut ends: [Option<(f32, f32, f32)>; 2] = [None; 2];
        for i in 0..=steps {
            let phi = from + (to - from) * i as f32 / steps as f32;
            // Along the meridian: A sin θ + B cos θ = R cos(θ − δ) ≥ k.
            let (a, b) = (phi.cos() * t.x + phi.sin() * t.y, t.z);
            let r = a.hypot(b);
            let span = if r < 1e-6 {
                if k <= 0.0 { Some((0.0, PI)) } else { None }
            } else if k / r > 1.0 {
                None
            } else {
                let half = (k / r).max(-1.0).acos();
                let delta = a.atan2(b);
                (-1..=1)
                    .map(|n| {
                        let shift = TAU * n as f32;
                        ((delta - half + shift).max(0.0), (delta + half + shift).min(PI))
                    })
                    .filter(|(lo, hi)| hi > lo)
                    .max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)))
            };
            if let Some((lo, hi)) = span {
                near.push(point(lo, phi));
                far.push(point(hi, phi));
                ends[0].get_or_insert((phi, lo, hi));
                ends[1] = Some((phi, lo, hi));
            }
        }
        let ([Some(first), Some(last)], true) = (ends, near.len() >= 2) else { return None };
        // The wedge's edges are meridians, curved on the image.
        let meridian = |(phi, lo, hi): (f32, f32, f32), out: &mut Vec<[f32; 2]>, down: bool| {
            for j in 1..12 {
                let f = j as f32 / 12.0;
                let f = if down { f } else { 1.0 - f };
                out.push(point(lo + (hi - lo) * f, phi));
            }
        };
        meridian(last, &mut near, true);
        far.reverse();
        near.extend(far);
        meridian(first, &mut near, false);
        Some(near)
    }

    fn bond(&mut self, index: usize) {
        let s = self.s;
        let bond = self.scene.bonds[index];
        let spheres = &self.scene.spheres;
        let (Some(a), Some(b)) =
            (spheres.get(bond.spheres[0] as usize), spheres.get(bond.spheres[1] as usize))
        else {
            return;
        };
        if (a.flags | b.flags) & SphereInstance::HIDDEN != 0 {
            return;
        }
        let (va, vb) =
            (self.p.view_space(Vec3::from(a.position)), self.p.view_space(Vec3::from(b.position)));
        let length = va.distance(vb);
        if length <= 0.0 {
            return;
        }
        let axis = (vb - va) / length;
        let (ra, rb) = if s.show_atoms { (self.radius(a), self.radius(b)) } else { (0.0, 0.0) };
        // Equal visible lengths of both colors between the atom surfaces.
        let split =
            if s.show_atoms { (0.5 * (ra + length - rb) / length).clamp(0.0, 1.0) } else { 0.5 };
        let middle = va + axis * (split * length);
        if s.bond_lines {
            for (from, color) in [(va, a.color), (vb, b.color)] {
                if self.p.in_front(from) && self.p.in_front(middle) {
                    let item = Item::Line {
                        a: self.p.screen(from).to_array(),
                        b: self.p.screen(middle).to_array(),
                        color: Self::color(color),
                        dash: None,
                    };
                    self.items.push((-0.5 * (from.z + middle.z), 0.0, item));
                }
            }
            return;
        }
        let r = s.bond_radius;
        for (center, toward, atom_radius, color) in
            [(va, axis, ra, a.color), (vb, -axis, rb, b.color)]
        {
            // From where the cylinder leaves the atom's surface.
            let start = center + toward * (atom_radius * atom_radius - r * r).max(0.0).sqrt();
            if (middle - center).dot(toward) <= (start - center).dot(toward) {
                continue;
            }
            // Without atoms the bond ends in a round cap.
            let mut parts = vec![(start, r, true), (middle, r, false)];
            if atom_radius <= r {
                for q in disc(center, Vec3::Z, r) {
                    parts.push((q, 0.0, true));
                }
            }
            let color = Self::color(color);
            let width = r * self.p.scale_at(start);
            let depth = -0.5 * (start.z + middle.z);
            if 2.0 * width < ROD_WIDTH {
                if !self.p.in_front(start) || !self.p.in_front(middle) {
                    continue;
                }
                let (key, _) = cylinder_key(color, toward);
                let (a, b) = (self.p.screen(start), self.p.screen(middle));
                let item =
                    Item::Rod { a: a.to_array(), b: b.to_array(), width: 2.0 * width, color, key };
                self.items.push((depth - 1e-4, 0.0, item));
                continue;
            }
            let Some((outline, contour)) = solid_outline(&self.p, &parts, toward) else {
                continue;
            };
            let (key, frame) = cylinder_shading(color, toward, self.p.screen(start), width);
            // Bonds lose ties with their atoms: they start at the surface.
            let item = Item::Solid { hull: outline, contour, color, key, frame };
            self.items.push((depth - 1e-4, self.fade(start), item));
        }
    }

    fn arrow(&mut self, index: usize) {
        let arrow = self.scene.arrows[index];
        let (tail, tip) =
            (self.p.view_space(Vec3::from(arrow.tail)), self.p.view_space(Vec3::from(arrow.tip)));
        let length = tail.distance(tip);
        if length <= 0.0 {
            return;
        }
        let axis = (tip - tail) / length;
        let r = arrow.radius;
        let head = (ARROW_HEAD_LENGTH * r).min(0.5 * length);
        let neck = tip - axis * head;
        let color = Self::color(arrow.color);
        // An arrow on an atom (from its center, or through it) is drawn
        // only outside the atom, each piece sorted on its own.
        let shafts: Vec<(f32, f32)> =
            match self.atom_at(tail).or_else(|| self.atom_at(tail.lerp(tip, 0.5))) {
                Some((center, radius)) => {
                    let t = (center - tail).dot(axis);
                    let half = (radius * radius - r * r).max(0.0).sqrt();
                    [(0.0, (t - half).min(length - head)), ((t + half).max(0.0), length - head)]
                        .into_iter()
                        .filter(|(a, b)| b - a > 1e-4)
                        .collect()
                }
                None => vec![(0.0, length - head)],
            };
        let at = |t: f32| tail + axis * t;
        let mut pieces = Vec::new();
        for (a, b) in shafts {
            pieces.push(([(at(a), r, true), (at(b), r, b < length - head)], r));
        }
        pieces
            .push(([(neck, ARROW_HEAD_RADIUS * r, true), (tip, 0.0, true)], ARROW_HEAD_RADIUS * r));
        for (parts, radius) in &pieces {
            let (parts, radius) = (&parts[..], *radius);
            let Some((outline, contour)) = solid_outline(&self.p, parts, axis) else { continue };
            let start = parts[0].0;
            let width = radius * self.p.scale_at(start);
            let (key, frame) = cylinder_shading(color, axis, self.p.screen(start), width);
            let depth = -0.5 * (parts[0].0.z + parts[1].0.z);
            let fade = self.fade(start);
            self.items.push((
                depth,
                fade,
                Item::Solid { hull: outline, contour, color, key, frame },
            ));
        }
    }

    /// Faces of one mesh object, one color and one plane, merged into
    /// polygons where their outlines join up.
    fn faces(&mut self, triangles: &[&TriangleInstance], look: &Look) {
        let first = triangles[0];
        let corners = first.corners().map(|c| self.p.view_space(c));
        if corners.iter().any(|&c| !self.p.in_front(c)) {
            return;
        }
        let mut n = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Z);
        let centroid = (corners[0] + corners[1] + corners[2]) / 3.0;
        let toward_eye = if self.p.orthographic { Vec3::Z } else { -centroid };
        if n.dot(toward_eye) < 0.0 {
            n = -n;
        }
        let [r, g, b, alpha] = first.color.to_le_bytes();
        let [r, g, b] = if look.mode == Mode::Pastel {
            look.flat([r, g, b])
        } else {
            look.shade([r, g, b], n, MESH_ROUGHNESS)
        };
        let color = [r, g, b, alpha];
        // Edges of the triangles: shared ones cancel, the rest outline them.
        let key = |q: Vec3| (q * 1e4).round().as_ivec3().to_array();
        let mut boundary: HashMap<([i32; 3], [i32; 3]), (Vec3, Vec3)> = HashMap::new();
        let mut lines = Vec::new();
        for t in triangles {
            let c = t.corners();
            let mask = t.edges & 7;
            let [_, er, eg, eb] = t.edges.to_le_bytes();
            for (i, bit) in
                [TriangleInstance::EDGE_AB, TriangleInstance::EDGE_BC, TriangleInstance::EDGE_CA]
                    .into_iter()
                    .enumerate()
            {
                let (p, q) = (c[i], c[(i + 1) % 3]);
                if mask & bit != 0 {
                    lines.push((p, q, [er, eg, eb]));
                }
                if boundary.remove(&(key(q), key(p))).is_none() {
                    boundary.insert((key(p), key(q)), (p, q));
                }
            }
        }
        let loops = chain(boundary.into_values().collect());
        let to_screen = |q: Vec3| self.p.screen(self.p.view_space(q)).to_array();
        let edges: Vec<([[f32; 2]; 2], [u8; 3])> =
            lines.iter().map(|&(p, q, c)| ([to_screen(p), to_screen(q)], c)).collect();
        let polygons: Vec<Vec<Vec3>> = match loops {
            Some(loops) => loops,
            None => triangles.iter().map(|t| t.corners().to_vec()).collect(),
        };
        let count = polygons.len();
        for (i, polygon) in polygons.into_iter().enumerate() {
            let views: Vec<Vec3> = polygon.iter().map(|&q| self.p.view_space(q)).collect();
            if views.iter().any(|&q| !self.p.in_front(q)) {
                continue;
            }
            let depth = -views.iter().map(|q| q.z).sum::<f32>() / views.len() as f32;
            let points: Vec<[f32; 2]> =
                views.iter().map(|&q| self.p.screen(q).to_array()).collect();
            let (min, max) = points.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), &q| {
                (lo.min(Vec2::from(q)), hi.max(Vec2::from(q)))
            });
            if !self.p.shows(min, max) {
                continue;
            }
            // The edge lines go with the last piece.
            let edges = if i + 1 == count { edges.clone() } else { Vec::new() };
            self.items.push((depth, 0.0, Item::Face { points, color, edges }));
        }
    }

    /// A line of the scene: its parts not hidden by opaque shapes, in pieces
    /// about 1 Å long that sort among the shapes by their nearer end.
    fn line(&mut self, a: Vec3, b: Vec3, color: [u8; 3], dash: f32) {
        let (mut va, mut vb) = (self.p.view_space(a), self.p.view_space(b));
        if !self.p.orthographic {
            let z = -1.001 * self.p.near;
            if va.z > z && vb.z > z {
                return;
            }
            if va.z > z {
                va = va.lerp(vb, (z - va.z) / (vb.z - va.z));
            } else if vb.z > z {
                vb = vb.lerp(va, (z - vb.z) / (va.z - vb.z));
            }
        }
        let origin = self.p.screen(va);
        let span = origin.distance(self.p.screen(vb));
        // One sample per pixel of the depth picture.
        let samples = (span * self.depth.scale).ceil().clamp(1.0, 1e5) as usize;
        let mut runs = Vec::new();
        let mut open = None;
        for i in 0..=samples {
            let shown = self.depth.unhidden(&self.p, va.lerp(vb, i as f32 / samples as f32));
            match (shown, open) {
                (true, None) => open = Some(i),
                (false, Some(first)) => {
                    runs.push((first, i - 1));
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(first) = open {
            runs.push((first, samples));
        }
        let half = 0.5 / samples as f32;
        for (i, j) in runs {
            let t0 = (i as f32 / samples as f32 - half).max(0.0);
            let t1 = (j as f32 / samples as f32 + half).min(1.0);
            let (start, end) = (va.lerp(vb, t0), va.lerp(vb, t1));
            let pieces = (start.distance(end).ceil() as usize).clamp(1, 64);
            for k in 0..pieces {
                let p = start.lerp(end, k as f32 / pieces as f32);
                let q = start.lerp(end, (k + 1) as f32 / pieces as f32);
                let (sp, sq) = (self.p.screen(p), self.p.screen(q));
                if !self.p.shows(sp.min(sq), sp.max(sq)) {
                    continue;
                }
                let dash = (dash > 0.0).then(|| {
                    let d = dash * self.pixel_scale;
                    [d, d, origin.distance(sp) % (2.0 * d)]
                });
                let item = Item::Line { a: sp.to_array(), b: sq.to_array(), color, dash };
                self.items.push((-p.z.max(q.z), 0.0, item));
            }
        }
    }
}

/// The depth of the visibility picture (lines left out), to hide lines and
/// labels behind shapes.
struct DepthPicture<'a> {
    depth: &'a [f32],
    size: [u32; 2],
    /// Picture pixels per image pixel.
    scale: f32,
}

impl<'a> DepthPicture<'a> {
    fn of(scene: &'a VectorScene) -> Self {
        let scale = scene.picture[1] as f32 / scene.options.height.max(1) as f32;
        Self { depth: &scene.depth, size: scene.picture, scale }
    }

    /// Whether a point of view space is in front of what the picture holds
    /// there, within a pixel's depth (as lines pass the depth test).
    fn unhidden(&self, p: &Projector, v: Vec3) -> bool {
        let [width, height] = self.size;
        let at = p.screen(v) * self.scale;
        if !(at.x >= 0.0 && at.y >= 0.0 && at.x < width as f32 && at.y < height as f32) {
            return true;
        }
        let Some(&stored) = self.depth.get(at.y as usize * width as usize + at.x as usize) else {
            return true;
        };
        if stored <= 0.0 {
            return true;
        }
        let slack = 0.02 + 1.0 / (p.scale_at(v) * self.scale).max(1e-6);
        p.depth(v.z + slack) >= stored
    }
}

/// Joins edges (each once, as from → to) into closed loops; `None` if they
/// do not make clean loops.
fn chain(edges: Vec<(Vec3, Vec3)>) -> Option<Vec<Vec<Vec3>>> {
    let key = |q: Vec3| (q * 1e4).round().as_ivec3().to_array();
    let mut next: HashMap<[i32; 3], (Vec3, Vec3)> = HashMap::new();
    for (p, q) in edges {
        if next.insert(key(p), (p, q)).is_some() {
            return None;
        }
    }
    let mut loops = Vec::new();
    while let Some(&start) = next.keys().next() {
        let mut polygon = Vec::new();
        let mut at = start;
        loop {
            let (p, q) = next.remove(&at)?;
            polygon.push(p);
            at = key(q);
            if at == start {
                break;
            }
        }
        if polygon.len() < 3 {
            return None;
        }
        loops.push(polygon);
    }
    Some(loops)
}

/// Draws the scene on a canvas the image's size in pixels.
pub fn draw(scene: &VectorScene, canvas: &mut dyn SceneCanvas) -> Result<Stats> {
    let ExportOptions { width, height, transparent, .. } = scene.options;
    let s = &scene.settings;
    let look = Look::new(s, scene.pixel_scale);
    let p = Projector::new(&scene.camera, width, height);
    let copy = &*scene.scene;
    let visible = Visible::new(&scene.ids, copy);
    let mut stats = Stats::default();
    let size = [width as f32, height as f32];
    if !transparent {
        let [r, g, b] = s.background;
        canvas.fill_rect([0.0, 0.0], size, [r, g, b, 255]);
    }
    if let Some([under, _]) = &scene.layers {
        canvas.image([0.0, 0.0], size, scene.picture, under)?;
        stats.pictures += 1;
    }

    let mut b = Builder {
        p,
        s,
        scene: copy,
        pixel_scale: scene.pixel_scale,
        items: Vec::new(),
        atoms: HashMap::new(),
        depth: DepthPicture::of(scene),
    };
    if s.show_atoms {
        for (i, sphere) in copy.spheres.iter().enumerate() {
            if visible.spheres[i] && sphere.flags & SphereInstance::HIDDEN == 0 {
                b.sphere(sphere);
            }
        }
    }
    if s.show_bonds {
        for (i, &shown) in visible.bonds.iter().enumerate() {
            if shown {
                b.bond(i);
            }
        }
    }
    if s.show_arrows && s.show_atoms && !copy.arrows.is_empty() {
        for sphere in &copy.spheres {
            if sphere.flags & SphereInstance::HIDDEN == 0 {
                let center = b.p.view_space(Vec3::from(sphere.position));
                let key = (center * 100.0).round().as_ivec3().to_array();
                b.atoms.insert(key, (center, b.radius(sphere)));
            }
        }
    }
    if s.show_arrows {
        for (i, &shown) in visible.arrows.iter().enumerate() {
            if shown {
                b.arrow(i);
            }
        }
    }
    if s.show_meshes {
        // Faces grouped by object, color and plane.
        let mut groups: HashMap<(u32, u32, [i32; 4]), Vec<&TriangleInstance>> = HashMap::new();
        for t in &copy.triangles {
            let pickable = t.object != TriangleInstance::NOT_PICKABLE;
            if t.is_opaque() && pickable && !visible.meshes.contains(&t.object) {
                continue;
            }
            let [a, b, c] = t.corners();
            let n = (b - a).cross(c - a);
            if n.length_squared() < 1e-12 {
                continue;
            }
            let n = n.normalize();
            let n = if n.x < 0.0 || (n.x == 0.0 && (n.y < 0.0 || (n.y == 0.0 && n.z < 0.0))) {
                -n
            } else {
                n
            };
            let plane = [
                (n.x * 1e3).round() as i32,
                (n.y * 1e3).round() as i32,
                (n.z * 1e3).round() as i32,
                (n.dot(a) * 1e3).round() as i32,
            ];
            groups.entry((t.object, t.color, plane)).or_default().push(t);
        }
        let mut groups: Vec<_> = groups.into_values().collect();
        groups.sort_by_key(|g| g[0] as *const TriangleInstance as usize);
        for group in groups {
            b.faces(&group, &look);
        }
    }
    if s.show_lines {
        for line in &copy.lines {
            let [r, g, bl, _] = line.color.to_le_bytes();
            b.line(Vec3::from(line.a), Vec3::from(line.b), [r, g, bl], line.dash);
        }
    }
    let mut items = b.items;
    // Far to near.
    items.sort_by(|x, y| y.0.total_cmp(&x.0));
    stats.shapes = items.len();

    let mut ramps = Ramps { look, ids: HashMap::new(), means: HashMap::new() };
    let line_width = s.line_width * scene.pixel_scale;
    for (_, fade, item) in &items {
        let fade = *fade;
        match item {
            Item::Sphere { center, radius, color } => {
                let shape = Shape::Circle { center: center.to_array(), radius: *radius };
                draw_round(canvas, &shape, *color, fade, &mut ramps);
            }
            Item::Ellipse { frame, color } => {
                draw_round(canvas, &ellipse_of(*frame), *color, fade, &mut ramps);
            }
            Item::Rod { a, b, width, color, key } => {
                let line = Shape::Poly { points: vec![*a, *b], closed: false };
                let [r, g, bl] = ramps.mean(*key, *color);
                let stroke =
                    Stroke { width: *width, color: [r, g, bl, 255], dash: None, round: false };
                canvas.stroke(&line, &stroke);
            }
            Item::Pie { frame, base, wedges } => {
                let circle = Shape::Circle { center: [frame[4], frame[5]], radius: frame[0] };
                let parts =
                    std::iter::once((*base, circle.clone())).chain(wedges.iter().map(
                        |(c, points)| (*c, Shape::Poly { points: points.clone(), closed: true }),
                    ));
                for (color, shape) in parts {
                    if look.mode == Mode::Pastel {
                        let flat = look.flat(color);
                        canvas.fill(&shape, [flat[0], flat[1], flat[2], 255], None);
                    } else {
                        let id = ramps.get(canvas, RampKey::Sphere(color));
                        canvas.fill_ramp(&shape, id, *frame, None);
                    }
                }
                let fill = look.flat(*base);
                if let Some(stroke) = look.outline(fill, fade) {
                    canvas.stroke(&circle, &stroke);
                }
            }
            Item::Solid { hull, contour, color, key, frame } => {
                let shape = Shape::Poly { points: hull.clone(), closed: true };
                let fill = look.flat(*color);
                if look.mode == Mode::Pastel {
                    canvas.fill(&shape, [fill[0], fill[1], fill[2], 255], None);
                } else {
                    let id = ramps.get(canvas, *key);
                    canvas.fill_ramp(&shape, id, *frame, None);
                }
                if let Some(stroke) = look.outline(fill, fade).filter(|_| contour.len() >= 2) {
                    canvas.stroke(&Shape::Poly { points: contour.clone(), closed: false }, &stroke);
                }
            }
            Item::Face { points, color, edges } => {
                canvas.fill(&Shape::Poly { points: points.clone(), closed: true }, *color, None);
                for &(segment, [r, g, b]) in edges {
                    let line = Shape::Poly { points: segment.to_vec(), closed: false };
                    canvas.stroke(&line, &Stroke::solid(line_width, [r, g, b, 255]));
                }
            }
            Item::Line { a, b, color: [r, g, bl], dash } => {
                let line = Shape::Poly { points: vec![*a, *b], closed: false };
                let stroke = Stroke {
                    width: line_width,
                    color: [*r, *g, *bl, 255],
                    dash: *dash,
                    round: dash.is_none(),
                };
                canvas.stroke(&line, &stroke);
            }
        }
    }

    if let Some([_, over]) = &scene.layers {
        canvas.image([0.0, 0.0], size, scene.picture, over)?;
        stats.pictures += 1;
    }
    stats.texts = labels(scene, &p, &visible, canvas);
    Ok(stats)
}

/// The ellipse an affine map makes of the unit circle.
fn ellipse_of(frame: Affine) -> Shape {
    let [a, b, c, d, e, f] = frame;
    let first = Vec2::new(a, b);
    let second = Vec2::new(c, d);
    Shape::Ellipse {
        center: [e, f],
        axes: [first.length(), second.length()],
        angle: first.y.atan2(first.x),
    }
}

/// Gradients made as shapes need them, once each.
struct Ramps {
    look: Look,
    ids: HashMap<RampKey, usize>,
    means: HashMap<RampKey, [u8; 3]>,
}

impl Ramps {
    fn get(&mut self, canvas: &mut dyn SceneCanvas, key: RampKey) -> usize {
        let look = &self.look;
        *self.ids.entry(key).or_insert_with(|| canvas.add_ramp(&make_ramp(look, key)))
    }

    /// The mean color of a sphere or a cylinder, for shapes too small to
    /// show a gradient.
    fn mean(&mut self, key: RampKey, color: [u8; 3]) -> [u8; 3] {
        let look = self.look;
        if look.mode == Mode::Pastel {
            return look.flat(color);
        }
        *self.means.entry(key).or_insert_with(|| {
            let mut sum = Vec3::ZERO;
            let mut count = 0.0;
            match key {
                RampKey::Sphere(color) => {
                    for i in 0..16 {
                        for j in 0..16 {
                            let p = Vec2::new(i as f32 + 0.5, j as f32 + 0.5) / 8.0 - Vec2::ONE;
                            if p.length_squared() < 1.0 {
                                let n = Vec3::new(p.x, -p.y, (1.0 - p.length_squared()).sqrt());
                                sum += look.light_of(color, n, SPHERE_ROUGHNESS);
                                count += 1.0;
                            }
                        }
                    }
                }
                RampKey::Cylinder(color, angle, tilt) => {
                    let (side, toward) = cylinder_frame(cylinder_axis(angle, tilt));
                    for k in 0..16 {
                        let s = -1.0 + (k as f32 + 0.5) / 8.0;
                        let n = s * side + (1.0 - s * s).max(0.0).sqrt() * toward;
                        sum += look.light_of(color, n.normalize_or(Vec3::Z), BOND_ROUGHNESS);
                        count += 1.0;
                    }
                }
            }
            (sum / count).to_array().map(linear_to_srgb)
        })
    }
}

/// Spheres narrower than this many pixels are drawn in their mean color.
const FLAT_RADIUS: f32 = 2.0;

/// A sphere or an ellipsoid in the style.
fn draw_round(
    canvas: &mut dyn SceneCanvas,
    shape: &Shape,
    color: [u8; 3],
    fade: f32,
    ramps: &mut Ramps,
) {
    let look = ramps.look;
    let fill = look.flat(color);
    let stroke = look.outline(fill, fade);
    let small = matches!(shape, Shape::Circle { radius, .. } if *radius < FLAT_RADIUS);
    if look.mode == Mode::Pastel {
        canvas.fill(shape, [fill[0], fill[1], fill[2], 255], stroke.as_ref());
    } else if small {
        let [r, g, b] = ramps.mean(RampKey::Sphere(color), color);
        canvas.fill(shape, [r, g, b, 255], stroke.as_ref());
    } else {
        let id = ramps.get(canvas, RampKey::Sphere(color));
        let frame = shape.unit_frame().expect("round shapes have a frame");
        canvas.fill_ramp(shape, id, frame, stroke.as_ref());
    }
}

/// Labels on visible atoms, then labels at points; returns how many.
fn labels(
    scene: &VectorScene,
    p: &Projector,
    visible: &Visible,
    canvas: &mut dyn SceneCanvas,
) -> usize {
    let depth = DepthPicture::of(scene);
    let s = &scene.settings;
    // Label sizes are the font's em (Hack's typographic height is one em).
    let size = s.label_size * scene.pixel_scale;
    let font = size;
    let halo = 0.16 * size;
    let [br, bg, bb] = s.background;
    let luma =
        0.2126 * srgb_to_linear(br) + 0.7152 * srgb_to_linear(bg) + 0.0722 * srgb_to_linear(bb);
    let ink: Color = if luma < 0.2 { [238, 241, 245, 255] } else { [14, 16, 20, 255] };
    let backdrop: Color = [br, bg, bb, 217];
    let mut count = 0;
    let spheres = &scene.scene.spheres;
    for (index, text) in &scene.labels {
        let Some(sphere) = spheres.get(*index as usize) else { continue };
        if !visible.spheres.get(*index as usize).copied().unwrap_or(false)
            || sphere.flags & SphereInstance::HIDDEN != 0
        {
            continue;
        }
        let c = p.view_space(Vec3::from(sphere.position));
        let radius = if s.show_atoms {
            if sphere.flags & (SphereInstance::ELLIPSOID | SphereInstance::FIXED_RADIUS) != 0 {
                sphere.radius
            } else {
                s.uniform_atom_radius.unwrap_or(sphere.radius * s.atom_scale)
            }
        } else {
            0.0
        };
        let toward_eye = if p.orthographic { Vec3::Z } else { (-c).normalize_or(Vec3::Z) };
        let front = c + toward_eye * (1.02 * radius + 0.02);
        // Hidden where other shapes cover the point it hangs at, as in the view.
        if !p.in_front(front) || !depth.unhidden(p, front) {
            continue;
        }
        canvas.halo_text(p.screen(front).to_array(), text, font, ink, halo, backdrop);
        count += 1;
    }
    let [ar, ag, ab] = s.point_label_color;
    for (point, text) in &scene.point_labels {
        let v = p.view_space(*point);
        if !p.in_front(v) {
            continue;
        }
        canvas.halo_text(p.screen(v).to_array(), text, font, [ar, ag, ab, 255], halo, backdrop);
        count += 1;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_the_aspect_and_stay_small() {
        assert_eq!(picture_size(1920, 1080), [1920, 1080]);
        assert_eq!(picture_size(16_384, 8192), [4096, 2048]);
        assert_eq!(picture_size(100, 16_000), [26, 4096]);
    }

    #[test]
    fn hulls_go_around_the_points() {
        let points: Vec<(Vec2, u8)> = [[0.0, 0.0], [2.0, 0.0], [1.0, 1.0], [2.0, 2.0], [0.0, 2.0]]
            .into_iter()
            .map(|p| (Vec2::from(p), 0))
            .collect();
        let h = hull(points);
        assert_eq!(h.len(), 4);
        assert!(!h.iter().any(|(p, _)| *p == Vec2::new(1.0, 1.0)));
    }

    #[test]
    fn stops_follow_steps_and_straight_blends() {
        let straight: Vec<[u8; 3]> = (0..=100).map(|i| [i as u8, 0, 0]).collect();
        assert_eq!(reduce(&straight).len(), 2);
        let mut step = vec![[10, 10, 10]; 50];
        step.extend(vec![[200, 200, 200]; 51]);
        let stops = reduce(&step);
        assert!(stops.len() <= 4, "{stops:?}");
        let jump = stops.windows(2).find(|w| w[0].1 != w[1].1).unwrap();
        assert!(jump[1].0 - jump[0].0 < 0.011);
    }

    #[test]
    fn edges_join_into_loops() {
        let corners = [Vec3::ZERO, Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::Y];
        // A square as two triangles: the shared diagonal cancels.
        let mut boundary: HashMap<([i32; 3], [i32; 3]), (Vec3, Vec3)> = HashMap::new();
        let key = |q: Vec3| (q * 1e4).round().as_ivec3().to_array();
        for t in [[0, 1, 2], [0, 2, 3]] {
            for i in 0..3 {
                let (p, q) = (corners[t[i]], corners[t[(i + 1) % 3]]);
                if boundary.remove(&(key(q), key(p))).is_none() {
                    boundary.insert((key(p), key(q)), (p, q));
                }
            }
        }
        let loops = chain(boundary.into_values().collect()).unwrap();
        assert_eq!(loops.len(), 1);
        assert_eq!(loops[0].len(), 4);
    }

    #[test]
    fn shading_follows_the_lighting_models() {
        let mut settings = RenderSettings::for_lighting(Lighting::Stylized);
        settings.stylize = Stylize::Pastel;
        let pastel = Look::new(&settings, 1.0);
        // Halfway to white in display terms, barely shaded.
        let [r, g, b] = pastel.flat([230, 40, 40]);
        assert!(r >= 235 && (130..=165).contains(&g) && g.abs_diff(b) <= 1, "{r} {g} {b}");
        let line = pastel.outline([200, 100, 100], 1.0).unwrap();
        assert_eq!(line.color[3], 255);
        assert!(line.color[0] < 120 && line.color[0] > 80, "{:?}", line.color);
        let toon = Look::new(&RenderSettings::for_lighting(Lighting::Stylized), 1.0);
        assert_eq!(toon.outline([1, 2, 3], 1.0).unwrap().color, [0, 0, 0, 255]);
        // Lit sides are brighter than the side away from the light.
        for lighting in Lighting::ALL {
            let look = Look::new(&RenderSettings::for_lighting(lighting), 1.0);
            let lit = look.shade([150, 150, 150], look.light, 0.4);
            let dark = look.shade([150, 150, 150], -look.light + 2.0 * Vec3::Z, 0.4);
            assert!(lit[0] > dark[0], "{lighting:?}: {lit:?} {dark:?}");
        }
        let classic = Look::new(&RenderSettings::for_lighting(Lighting::Classic), 1.0);
        assert!(classic.outline([1, 2, 3], 1.0).is_none());
    }

    const PICTURE: [u32; 2] = [64, 48];

    /// A scene of `copy` in which the objects `shown` are visible, drawn
    /// flat (pastel) so shapes can be told apart by their fill.
    fn scene_of(copy: SceneCopy, shown: &[Picked], format: ImageFormat) -> VectorScene {
        let mut ids = vec![0; (PICTURE[0] * PICTURE[1]) as usize];
        for (slot, picked) in ids.iter_mut().zip(shown) {
            *slot = picked.id();
        }
        let mut settings = RenderSettings::for_lighting(Lighting::Stylized);
        settings.stylize = Stylize::Pastel;
        VectorScene {
            scene: Arc::new(copy),
            labels: Vec::new(),
            point_labels: Vec::new(),
            ids,
            depth: vec![0.0; (PICTURE[0] * PICTURE[1]) as usize],
            picture: PICTURE,
            layers: None,
            camera: OrbitCamera::default(),
            settings,
            pixel_scale: 1.0,
            options: ExportOptions {
                width: 640,
                height: 480,
                format,
                transparent: false,
                dpi: 72.0,
                marks: false,
            },
        }
    }

    fn svg_of(scene: &VectorScene) -> String {
        let mut canvas = SvgCanvas::with_scale([640.0, 480.0], 1.0);
        draw(scene, &mut canvas).unwrap();
        canvas.finish()
    }

    fn hex(scene: &VectorScene, color: [u8; 3]) -> String {
        let [r, g, b] = Look::new(&scene.settings, 1.0).flat(color);
        format!("fill=\"#{r:02x}{g:02x}{b:02x}\"")
    }

    /// Two overlapping atoms, the near one listed first, and one hidden.
    fn three_atoms() -> SceneCopy {
        let toward = OrbitCamera::default().eye_dir();
        let side = toward.cross(Vec3::Z).normalize();
        let near = SphereInstance::new(toward * 3.0 + side * 0.8, 1.0, [30, 30, 200]);
        let far = SphereInstance::new(Vec3::ZERO, 1.0, [200, 30, 30]);
        let hidden = SphereInstance::new(-toward * 6.0, 1.0, [30, 200, 30]);
        SceneCopy { spheres: vec![near, far, hidden], ..Default::default() }
    }

    /// Checks that `text` is well-formed XML: tags nest, attributes are
    /// quoted, and `&` only starts entities.
    fn well_formed(text: &str) -> Result<(), String> {
        let mut open: Vec<&str> = Vec::new();
        let mut roots = 0;
        let mut rest = text;
        let entity = |s: &str| {
            ["amp;", "lt;", "gt;", "quot;", "apos;", "#"].iter().any(|e| s.starts_with(e))
        };
        while let Some(start) = rest.find('<') {
            let between = &rest[..start];
            if between.match_indices('&').any(|(at, _)| !entity(&between[at + 1..])) {
                return Err(format!("bare & in {between:?}"));
            }
            rest = &rest[start..];
            if let Some(body) = rest.strip_prefix("<?") {
                rest = &body[body.find("?>").ok_or("open <?")? + 2..];
                continue;
            }
            if let Some(body) = rest.strip_prefix("<!--") {
                rest = &body[body.find("-->").ok_or("open comment")? + 3..];
                continue;
            }
            // The tag's end: the first `>` outside quotes.
            let mut quoted = false;
            let end = rest
                .char_indices()
                .find(|&(_, c)| {
                    if c == '"' {
                        quoted = !quoted;
                    }
                    c == '>' && !quoted
                })
                .ok_or("open tag")?
                .0;
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            if let Some(name) = tag.strip_prefix('/') {
                if open.pop() != Some(name.trim()) {
                    return Err(format!("</{name}> closes nothing"));
                }
                continue;
            }
            let closed = tag.ends_with('/');
            let tag = tag.trim_end_matches('/');
            let name = tag.split_whitespace().next().ok_or("empty tag")?;
            let mut attributes = tag[name.len()..].trim();
            while !attributes.is_empty() {
                let eq = attributes.find("=\"").ok_or(format!("unquoted in <{tag}>"))?;
                let value = &attributes[eq + 2..];
                let close = value.find('"').ok_or("open attribute")?;
                if value[..close].contains('<') {
                    return Err(format!("< in an attribute of <{name}>"));
                }
                attributes = value[close + 1..].trim_start();
            }
            if open.is_empty() {
                roots += 1;
            }
            if !closed {
                open.push(name);
            }
        }
        match (open.is_empty(), roots) {
            (true, 1) => Ok(()),
            _ => Err(format!("{} open at the end, {roots} roots", open.len())),
        }
    }

    #[test]
    fn the_visible_set_is_what_the_ids_show() {
        let mut copy = three_atoms();
        copy.bonds = vec![mergen3d_render::BondInstance { spheres: [0, 1] }; 3];
        copy.arrows =
            vec![mergen3d_render::ArrowInstance::new(Vec3::ZERO, Vec3::X, 0.1, [1; 3]); 2];
        let ids = [
            Picked::Sphere(2).id(),
            Picked::Sphere(2).id(),
            Picked::Bond(1).id(),
            0,
            Picked::Arrow(1).id(),
            Picked::Mesh(7).id(),
            Picked::Sphere(99).id(),
        ];
        let v = Visible::new(&ids, &copy);
        assert_eq!(v.spheres, [false, false, true]);
        assert_eq!(v.bonds, [false, true, false]);
        assert_eq!(v.arrows, [false, true]);
        assert_eq!(v.meshes, HashSet::from([7]));
    }

    #[test]
    fn nearer_shapes_are_painted_later_and_hidden_ones_left_out() {
        let scene =
            scene_of(three_atoms(), &[Picked::Sphere(0), Picked::Sphere(1)], ImageFormat::Svg);
        let svg = svg_of(&scene);
        let near = svg.find(&hex(&scene, [30, 30, 200])).expect("the near atom");
        let far = svg.find(&hex(&scene, [200, 30, 30])).expect("the far atom");
        assert!(far < near, "the far atom first");
        assert!(!svg.contains(&hex(&scene, [30, 200, 30])), "the hidden atom is left out");
        assert_eq!(svg.matches("<circle").count(), 2);
    }

    #[test]
    fn svg_files_are_well_formed_and_keep_text_as_text() {
        let mut scene = scene_of(three_atoms(), &[Picked::Sphere(0)], ImageFormat::Svg);
        scene.labels = vec![(0, "Sr<1>&".into()), (2, "hidden".into())];
        scene.point_labels = vec![(Vec3::ZERO, "2.5 Å".into())];
        let svg = svg_of(&scene);
        well_formed(&svg).unwrap();
        assert!(svg.contains(">Sr&lt;1&gt;&amp;</text>"));
        assert!(svg.contains(">2.5 Å</text>"));
        assert!(!svg.contains("hidden"), "labels of hidden atoms are left out");
        assert!(well_formed("<svg><g></svg>").is_err());
        assert!(well_formed("<svg>a & b</svg>").is_err());
    }

    #[test]
    fn surface_pictures_go_under_and_over_the_shapes() {
        let mut scene = scene_of(three_atoms(), &[Picked::Sphere(0)], ImageFormat::Svg);
        let picture = vec![0; (PICTURE[0] * PICTURE[1] * 4) as usize];
        scene.layers = Some([picture.clone(), picture]);
        let svg = svg_of(&scene);
        well_formed(&svg).unwrap();
        let images: Vec<usize> = svg.match_indices("<image").map(|(i, _)| i).collect();
        let atom = svg.find("<circle").unwrap();
        assert_eq!(images.len(), 2);
        assert!(images[0] < atom && atom < images[1]);
    }

    #[test]
    fn pdf_scenes_have_text_and_sound_cross_references() {
        let mut scene = scene_of(three_atoms(), &[Picked::Sphere(0)], ImageFormat::Pdf);
        scene.labels = vec![(0, "Sr1".into())];
        scene.layers = Some([vec![0; (PICTURE[0] * PICTURE[1] * 4) as usize], Vec::new()]);
        // At 1 pt a unit the content stays readable.
        let mut canvas = PdfCanvas::with_scale([640.0, 480.0], 1.0);
        draw(&scene, &mut canvas).unwrap();
        let plain = String::from_utf8_lossy(&canvas.finish()).into_owned();
        assert!(plain.contains("(Sr1) Tj"));
        // At other scales it is compressed: the offsets must still hold.
        let mut canvas = PdfCanvas::with_scale([640.0, 480.0], 0.75);
        draw(&scene, &mut canvas).unwrap();
        let bytes = canvas.finish();
        let last = |pattern: &[u8]| bytes.windows(pattern.len()).rposition(|w| w == pattern);
        let after = last(b"startxref\n").unwrap() + 10;
        let digits: String =
            bytes[after..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
        let xref: usize = digits.parse().unwrap();
        assert!(bytes[xref..].starts_with(b"xref\n"));
        let table = String::from_utf8_lossy(&bytes[xref..]).into_owned();
        let mut lines = table.lines().skip(1);
        let count: usize =
            lines.next().unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
        let entries: Vec<&str> = lines.skip(1).take(count - 1).collect();
        assert!(entries.len() >= 8, "the scene adds a picture object");
        for (i, entry) in entries.iter().enumerate() {
            let offset: usize = entry[..10].parse().unwrap();
            assert!(
                bytes[offset..].starts_with(format!("{} 0 obj", i + 1).as_bytes()),
                "object {}",
                i + 1
            );
        }
        assert!(bytes.windows(12).any(|w| w == b"/FlateDecode"));
    }
}
