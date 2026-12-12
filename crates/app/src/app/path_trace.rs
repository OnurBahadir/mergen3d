//! Path tracing in the window: the 3D view traced while RENDER is on, and
//! images rendered with the Render window's settings. The traced scene is
//! read back from what the view draws, so moved, hidden and edited atoms
//! come along; its hierarchy is built on another thread.

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use mergen3d_pathtracer::{
    EnvImage, Environment, Materials, PathTracer, PtScene, SceneInput, TraceView,
};
use mergen3d_render::{Picked, RenderSettings};

use super::Running;
use crate::export::{ExportJob, TraceJob};

/// Samples per frame at first (pixels × samples per pixel).
const FIRST_BUDGET: u64 = 1 << 18;
const LEAST_BUDGET: u64 = 1 << 15;
const MOST_BUDGET: u64 = 1 << 27;
/// Frame times the preview aims between, in milliseconds.
const FAST_FRAME: f64 = 26.0;
const SLOW_FRAME: f64 = 45.0;

/// The parts of the view's settings a traced scene depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SceneSettings {
    show_atoms: bool,
    show_bonds: bool,
    bond_lines: bool,
    show_meshes: bool,
    show_arrows: bool,
    atom_scale: f32,
    uniform_atom_radius: Option<f32>,
    bond_radius: f32,
}

impl SceneSettings {
    fn of(s: &RenderSettings) -> Self {
        Self {
            show_atoms: s.show_atoms,
            show_bonds: s.show_bonds,
            bond_lines: s.bond_lines,
            show_meshes: s.show_meshes,
            show_arrows: s.show_arrows,
            atom_scale: s.atom_scale,
            uniform_atom_radius: s.uniform_atom_radius,
            bond_radius: s.bond_radius,
        }
    }
}

/// What a traced scene was built from.
#[derive(Clone, Debug, PartialEq)]
struct SceneKey {
    version: u64,
    settings: SceneSettings,
    /// Elements with materials of their own, in slot order.
    elements: Vec<String>,
}

/// The path tracer and what it holds.
#[derive(Debug)]
pub(crate) struct PathTracing {
    /// Made the first time it is needed.
    tracer: Option<PathTracer>,
    built: Option<SceneKey>,
    building: Option<(SceneKey, mpsc::Receiver<PtScene>)>,
    /// The materials the tracer has.
    materials: Option<Materials>,
    budget: u64,
    /// Generation, samples, exposure and denoising of the image shown.
    resolved: Option<(u64, u32, f32, bool)>,
    /// When the last pass ended, and the samples then.
    last_pass: Option<(Instant, u32)>,
}

impl Default for PathTracing {
    fn default() -> Self {
        Self {
            tracer: None,
            built: None,
            building: None,
            materials: None,
            budget: FIRST_BUDGET,
            resolved: None,
            last_pass: None,
        }
    }
}

impl PathTracing {
    pub(super) fn tracer_mut(&mut self) -> Option<&mut PathTracer> {
        self.tracer.as_mut()
    }
}

impl Running {
    fn tracer(&mut self) -> &mut PathTracer {
        let (device, queue) = (&self.device, &self.queue);
        self.trace.tracer.get_or_insert_with(|| PathTracer::new(device, queue))
    }

    /// Material slots of the drawn spheres, if some elements have their own.
    fn sphere_slots(&self) -> Vec<u32> {
        let materials = &self.ui.render.materials;
        if materials.elements.is_empty() {
            return Vec::new();
        }
        let elements = self.scene.structure.atoms.elements();
        self.scene
            .display
            .spheres
            .iter()
            .map(|sphere| {
                let element = elements.get(sphere.atom as usize).map_or("", |e| e.symbol());
                materials.atom_slot(element)
            })
            .collect()
    }

    /// Brings the traced scene and its materials and light up to date;
    /// true once the tracer holds the scene the view draws.
    pub(super) fn sync_traced_scene(&mut self) -> bool {
        let settings = self.ui.render_settings();
        let key = SceneKey {
            version: self.renderer.scene_version(),
            settings: SceneSettings::of(&settings),
            elements: self.ui.render.materials.elements.iter().map(|(e, _)| e.clone()).collect(),
        };
        if let Some((built, receiver)) = &self.trace.building {
            match receiver.try_recv() {
                Ok(scene) => {
                    let built = built.clone();
                    self.trace.building = None;
                    let stats = scene.stats;
                    tracing::info!(
                        "path tracer: {} shapes, {} nodes, depth {}, built in {:.0} ms",
                        stats.primitives,
                        stats.nodes,
                        stats.depth,
                        stats.build.as_secs_f64() * 1e3
                    );
                    let device = self.device.clone();
                    let result = self.tracer().set_scene(&device, &scene);
                    let status = &mut self.ui.render_status;
                    status.scene = Some((stats.primitives, stats.build.as_secs_f64()));
                    status.error = result.err().map(|e| e.to_string());
                    self.trace.built = Some(built);
                    self.trace.resolved = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.trace.building = None;
                    self.ui.render_status.error = Some("Building the traced scene failed".into());
                    self.trace.built = Some(key.clone());
                }
            }
        }
        self.ui.render_status.building = self.trace.building.is_some();
        if self.trace.building.is_some() {
            return false;
        }
        if self.trace.built.as_ref() != Some(&key) {
            let copy = self.renderer.read_scene(&self.device, &self.queue);
            let slots = self.sphere_slots();
            let (sender, receiver) = mpsc::channel();
            let spawned =
                std::thread::Builder::new().name("mergen3d-bvh".into()).spawn(move || {
                    let input = SceneInput {
                        geometry: copy.geometry(),
                        surfaces: &copy.surfaces,
                        settings,
                        sphere_materials: &slots,
                    };
                    let _ = sender.send(PtScene::build(&input));
                });
            if let Err(error) = spawned {
                tracing::error!("could not start a worker thread: {error}");
                return false;
            }
            self.trace.building = Some((key, receiver));
            self.ui.render_status.building = true;
            return false;
        }
        let materials = self.ui.render.materials.clone();
        let lighting = self.ui.render.lighting.clone();
        let (device, queue) = (self.device.clone(), self.queue.clone());
        if self.trace.materials.as_ref() != Some(&materials) {
            self.tracer().set_materials(&device, &queue, &materials);
            self.trace.materials = Some(materials);
        }
        self.tracer().set_lighting(&device, &queue, &lighting);
        self.ui.render_status.error.is_none()
    }

    /// Traces the 3D view a little further while RENDER is on, and hands
    /// the image to the renderer once a pass covers it.
    pub(super) fn path_trace_view(&mut self, frame_ms: Option<f64>) {
        if !self.ui.path_traced {
            if self.renderer.is_path_traced() {
                self.renderer.set_path_traced(None);
            }
            self.trace.resolved = None;
            self.ui.render_status.samples = 0;
            return;
        }
        if !self.sync_traced_scene() {
            self.renderer.set_path_traced(None);
            self.ui.render_status.samples = 0;
            return;
        }
        let (width, height) = self.viewport.size();
        let exposure = self.ui.render_settings().exposure;
        let settings = self.ui.render.trace_settings(exposure);
        let view = TraceView { camera: self.ui.camera, width, height, window: None };
        let wanted = self.ui.render.preview_samples.max(1);
        if let Some(ms) = frame_ms {
            let factor = if ms < FAST_FRAME {
                1.25
            } else if ms > SLOW_FRAME {
                0.75
            } else {
                1.0
            };
            let budget = (self.trace.budget as f64 * factor) as u64;
            self.trace.budget = budget.clamp(LEAST_BUDGET, MOST_BUDGET);
        }
        let budget = self.trace.budget;
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let tracer = self.tracer();
        tracer.set_view(&device, &view, &settings);
        if tracer.samples() < wanted {
            let pixels = u64::from(width) * u64::from(height);
            let left = u64::from(wanted - tracer.samples());
            tracer.trace(&device, &queue, budget.min(left * pixels));
        }
        let samples = tracer.samples();
        let shown = (tracer.generation(), samples, exposure, settings.denoise);
        if samples > 0 && self.trace.resolved != Some(shown) {
            let tracer = self.trace.tracer.as_ref().expect("made above");
            tracer.resolve(&device, &queue, false);
            self.trace.resolved = Some(shown);
            let now = Instant::now();
            if let Some((then, before)) = self.trace.last_pass
                && samples > before
            {
                let seconds = (now - then).as_secs_f64().max(1e-6);
                let rate = f64::from(samples - before) / seconds;
                let status = &mut self.ui.render_status;
                status.samples_per_second = if status.samples_per_second > 0.0 {
                    0.7 * status.samples_per_second + 0.3 * rate
                } else {
                    rate
                };
            }
            self.trace.last_pass = Some((now, samples));
        }
        if samples == 0 {
            self.trace.last_pass = Some((Instant::now(), 0));
        }
        let output = self.trace.tracer.as_ref().and_then(|t| t.output()).map(|(_, v)| v.clone());
        self.renderer.set_path_traced(if samples > 0 { output } else { None });
        self.ui.render_status.samples = samples;
    }

    /// The 3D view still has samples to add (or a scene to build).
    pub(super) fn path_tracing_busy(&self) -> bool {
        self.ui.path_traced
            && self.export.is_none()
            && (self.trace.building.is_some()
                || self.ui.render_status.samples < self.ui.render.preview_samples)
    }

    /// Asks where to write a path traced image, then starts it.
    pub(super) fn start_render(&mut self) {
        if self.ui.export.format.is_vector() {
            // Traced light is a picture: the Export Image window's vector
            // format gives way to 8-bit PNG.
            self.ui.export.format = crate::export::ImageFormat::Png8;
        }
        let Some(path) = self.ask_image_path("Render image") else { return };
        let options = self.ui.export;
        let height = self.viewport.size().1;
        let settings = self.ui.render_settings();
        let trace = TraceJob {
            samples: self.ui.render.samples.max(1),
            settings: self.ui.render.trace_settings(settings.exposure),
        };
        match ExportJob::path_traced(path, options, &self.ui.camera, settings, height, trace) {
            Ok(job) => {
                tracing::info!(
                    "path tracing {} × {} at {} samples to {}",
                    options.width,
                    options.height,
                    trace.samples,
                    job.path.display()
                );
                self.renderer.set_hovered(Picked::Nothing);
                if !options.marks {
                    self.renderer.set_selection(&[]);
                }
                self.ui.export_progress = Some(0.0);
                self.export = Some(job);
                self.window.request_redraw();
            }
            Err(error) => self.fail_dialog("Could not render the image", &format!("{error:#}")),
        }
    }

    /// Asks for an HDR image of surroundings and lights the scene with it.
    pub(super) fn open_environment(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open an HDR environment")
            .add_filter("HDR images", &["hdr", "exr"]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else { return };
        self.load_environment(&path);
    }

    pub(super) fn load_environment(&mut self, path: &Path) {
        match EnvImage::open(path) {
            Ok(image) => {
                tracing::info!(
                    "environment {} ({} × {})",
                    path.display(),
                    image.width,
                    image.height
                );
                self.ui.render.lighting.environment = Environment::Image(Arc::new(image));
                self.window.request_redraw();
            }
            Err(error) => self.fail_dialog("Could not open the environment", &error.to_string()),
        }
    }
}
