//! Window, GPU surface, egui integration and the per-frame loop.

mod analysis;
mod calculation;
mod diffraction;
mod editing;
mod modes;
mod path_trace;
mod remember;
mod surfaces;
mod trajectory;
mod transform;
mod video_job;

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, bail};
use egui_dock::DockState;
use glam::{DVec3, Vec3};
use mergen3d_core::Volume;
use mergen3d_core::edit::History;
use mergen3d_io::{Compression, Format, ReadOptions, TrajectoryFormat, VolumeFormat};
use mergen3d_render::{
    Picked, Picker, Renderer, SphereInstance, ViewportTarget, pick_adapter, read_texture_rgba8,
    request_device,
};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, OwnedDisplayHandle};
use winit::window::{Icon, Window, WindowId};

use crate::arithmetic;
use crate::bench::{BENCH_YAW_STEP, FrameStats, WARMUP_FRAMES, save_png};
use crate::cli::Args;
use crate::editor::sphere_atoms;
use crate::export::{self, ExportJob, Progress};
use crate::integrals::{self, Centers};
use crate::isosurfaces::{self, ColorSource, FieldChoice, VolumeFile, VolumeInfo};
use crate::logging::LogBuffer;
use crate::picking::{PickRouter, Routed};
use crate::volume_render::{self, VolumeRender};
use mergen3d_geometry::probability_scale;
use remember::Remembered;

use crate::measure::{self, AtomImage, MeasureKind, Measurement};
use crate::phases::{Overlay, Phase, PhaseSettings, Placement};
use crate::planes::{self, LatticePlane};
use crate::playback::{self, Opened, Playback, PlaybackSettings, Reopened};
use crate::polyhedra::{self, PolyhedraMesh};
use crate::project::{self, OpenedRest, Project, ProjectPhase};
use crate::scene::{
    self, AtomStyle, Built, GpuScene, InfoCard, Scene, cell_color, group_thousands,
};
use crate::selection::inside_polygon;
use crate::selection::{MAX_LABELS, SphereSet, labelled};
use crate::slices::{self, Region, Slice, SlicePlane, SliceSamples};
use crate::ui::timeline::{LammpsTypesDialog, PlaybackAction, Timeline};
use crate::ui::{
    self, Action, DocumentTab, DocumentView, LabelMode, Tab, Tool, UiState, ViewClick,
};
use crate::ui::{SelectBy, theme::MEASURE};
use crate::vectors::{self, ArrowMesh, VectorStyle};

/// Frame intervals averaged for the FPS readout.
const FPS_WINDOW: usize = 60;
/// How often a background job is checked while it runs.
const JOB_POLL: Duration = Duration::from_millis(40);
/// How often id readbacks are checked while they are on their way.
const PICK_POLL: Duration = Duration::from_millis(2);
/// Dash and gap length of measurement lines, in points.
const MEASURE_DASH: f32 = 5.0;
/// Longer side of map images, pixels, at least.
const MAP_IMAGE_SIDE: usize = 1600;

/// Reading or writing a file, or finding bonds, on a worker thread.
struct Job {
    receiver: mpsc::Receiver<JobResult>,
    started: Instant,
}

enum JobResult {
    /// The structures of a file, each for a tab of its own, or a
    /// trajectory; with the path opened.
    Opened(Result<Opened>, PathBuf),
    Saved(Result<PathBuf>),
    /// New bonds and drawing for the scene shown as `generation`.
    Rebuilt {
        built: Box<Built>,
        generation: u64,
    },
    /// A project file, for a tab of its own.
    ProjectOpened {
        result: Result<Box<project::Opened>>,
        path: PathBuf,
        reopened: Reopened,
    },
    /// A project written, with notes on what could not be kept as it was.
    ProjectSaved(Result<(PathBuf, Vec<String>)>),
    /// A structure to draw over the scene shown as `generation`.
    PhaseOpened {
        scene: Result<Box<Scene>>,
        generation: u64,
    },
    /// A new drawing (boundary) of phase `phase` (1 is the first over the
    /// first structure) of the scene shown as `generation`.
    PhaseRebuilt {
        built: Box<Built>,
        phase: usize,
        generation: u64,
    },
    /// Another file's volumetric data, to color the isosurfaces of the
    /// scene shown as `generation` by.
    ColorVolumeOpened {
        result: Result<(PathBuf, Volume)>,
        generation: u64,
    },
    /// Another file's volumetric data, an operand of the Volume
    /// Arithmetic window's formula for the scene shown as `generation`.
    OperandFileOpened {
        result: Result<(PathBuf, Volume)>,
        generation: u64,
    },
}

/// What a mesh object number stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MeshObject {
    /// The polyhedron around this sphere.
    Polyhedron(u32),
    /// This lattice plane of the UI.
    Plane(usize),
}

pub fn run(args: Args, logs: LogBuffer) -> Result<()> {
    let event_loop = EventLoop::new().context("could not create the window event loop")?;
    let mut app =
        App { display: event_loop.owned_display_handle(), args, logs, running: None, error: None };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    args: Args,
    logs: LogBuffer,
    display: OwnedDisplayHandle,
    running: Option<Running>,
    error: Option<anyhow::Error>,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: anyhow::Error) {
        self.error = Some(error);
        event_loop.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_some() {
            return;
        }
        match Running::new(event_loop, &self.args, self.logs.clone(), self.display.clone()) {
            Ok(running) => self.running = Some(running),
            Err(error) => self.fail(event_loop, error),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(running) = &mut self.running else { return };
        if let Err(error) = running.window_event(event_loop, event) {
            self.fail(event_loop, error);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.schedule(event_loop);
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.write_settings(true);
        }
        // Release GPU resources while the window still exists.
        self.running = None;
    }
}

struct Benchmark {
    frames: u32,
    warmup_left: u32,
    stats: FrameStats,
    screenshot: Option<PathBuf>,
    /// Saves the whole window, panels included.
    window_shot: Option<PathBuf>,
}

#[derive(Debug, Default)]
struct FrameClock {
    last: Option<Instant>,
    intervals_ms: VecDeque<f64>,
}

impl FrameClock {
    /// Records a frame start; returns the time since the previous one.
    fn tick(&mut self, now: Instant) -> Option<f64> {
        let interval = self.last.map(|last| (now - last).as_secs_f64() * 1e3);
        self.last = Some(now);
        if let Some(ms) = interval {
            if self.intervals_ms.len() == FPS_WINDOW {
                self.intervals_ms.pop_front();
            }
            self.intervals_ms.push_back(ms);
        }
        interval
    }

    fn mean_interval_ms(&self) -> Option<f64> {
        (!self.intervals_ms.is_empty())
            .then(|| self.intervals_ms.iter().sum::<f64>() / self.intervals_ms.len() as f64)
    }
}

/// An open structure not shown now: its scene and what the user did with
/// it stay on the CPU; showing it uploads it again.
struct Document {
    scene: Scene,
    overlay: Option<Overlay>,
    selection: SphereSet,
    hidden: SphereSet,
    view: DocumentView,
    history: History,
    playback: Option<Playback>,
}

struct Running {
    window: Arc<Window>,
    _instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    egui_ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    viewport: ViewportTarget,
    renderer: Renderer,
    /// Background the uploaded unit cell color contrasts with.
    cell_background: [u8; 3],
    scene: Scene,
    /// The phases `scene` draws, if more than one: then `scene` is made
    /// from them (see [`Overlay::merged`]).
    overlay: Option<Overlay>,
    /// The first phase's style `scene` was merged with.
    merged_style: AtomStyle,
    /// The tabs of the document strip; `None` at the shown one, whose
    /// parts are `scene`, `overlay`, `selection`, `hidden` and the view in
    /// `ui`.
    documents: Vec<Option<Document>>,
    active: usize,
    /// Counts the scenes shown, so a rebuild finishing late is not applied
    /// to another scene.
    generation: u64,
    /// The scene as uploaded, kept so single spheres can be rewritten.
    gpu: GpuScene,
    /// Save the next frame's whole window here, then exit.
    capture: Option<PathBuf>,
    picker: Picker,
    picks: PickRouter,
    hovered: Picked,
    /// The polyhedra drawn; mesh objects past them are lattice planes.
    polyhedra: PolyhedraMesh,
    /// Drawn hydrogen bonds: `[hydrogen, acceptor]` spheres.
    hydrogen_bonds: Vec<[u32; 2]>,
    /// The vector arrows drawn and their spheres.
    arrows: ArrowMesh,
    /// Over the drawn spheres.
    selection: SphereSet,
    /// The selection is being changed from the Atoms table, which then
    /// does not scroll to it.
    table_selecting: bool,
    hidden: SphereSet,
    /// Edits of the first phase's structure, to undo and redo.
    history: History,
    /// A move or turn of the selected atoms shown before it is made.
    preview: Option<editing::Preview>,
    /// What edit mode's marks of fixed atoms were found for.
    marks_for: Option<editing::MarksFor>,
    /// The atoms the last doping preview chose.
    doping_preview: Option<transform::DopingPreview>,
    /// The adsorption sites the Adsorb tool marks.
    found_sites: Option<surfaces::FoundSites>,
    job: Option<Job>,
    ui: UiState,
    dock: DockState<Tab>,
    clock: FrameClock,
    bench: Option<Benchmark>,
    next_repaint: Option<Instant>,
    /// An image being rendered; the 3D view waits meanwhile.
    export: Option<ExportJob>,
    /// The path tracer, for the 3D view and images.
    trace: path_trace::PathTracing,
    /// A finished image being written to its file.
    export_write: Option<mpsc::Receiver<Result<PathBuf>>>,
    /// The volume and field whose grid the GPU holds for isosurfaces.
    uploaded_volume: Option<(Arc<Volume>, FieldChoice)>,
    /// The volume and field whose grid the GPU colors isosurfaces by.
    uploaded_color: Option<(Arc<Volume>, FieldChoice)>,
    /// Slices the renderer draws, by index into the UI's, in its order.
    drawn_slices: Vec<usize>,
    /// The volume, field and scale whose grid the GPU holds for volume
    /// rendering.
    uploaded_render: Option<(Arc<Volume>, FieldChoice, bool)>,
    /// Up to a million evenly spaced values of the field volume rendering
    /// draws, for the transfer function editor's histogram.
    render_samples: Option<(Arc<Volume>, FieldChoice, Vec<f32>)>,
    /// The shown tab's trajectory, if it is one.
    playback: Option<Playback>,
    /// A frame was shown while playing; the panels take it once paused.
    frame_unsettled: bool,
    /// What reading files needs beyond them (LAMMPS atom types).
    read_options: ReadOptions,
    /// How trajectories opened from now on play (from the command line).
    playback_defaults: PlaybackSettings,
    /// How the next trajectory started plays, once (a project's).
    playback_once: Option<PlaybackSettings>,
    /// The place on the timeline the camera was last put for, so it
    /// follows the keys only as the place changes.
    camera_place: Option<f64>,
    /// A video being made; the 3D view waits meanwhile.
    video: Option<video_job::VideoJob>,
    /// A trajectory being saved to a file.
    trajectory_saving: Option<video_job::TrajectorySaving>,
    /// What goes into the settings file, and when.
    memory: remember::Memory,
}

/// Rendering an image takes at most this long a frame, so the window stays
/// responsive.
const EXPORT_SLICE: Duration = Duration::from_millis(30);

impl Running {
    fn new(
        event_loop: &ActiveEventLoop,
        args: &Args,
        logs: LogBuffer,
        display: OwnedDisplayHandle,
    ) -> Result<Self> {
        let remembered = Remembered::read(args);
        let attributes = Window::default_attributes()
            .with_title("MERGEN3D")
            .with_window_icon(icon(32))
            .with_min_inner_size(LogicalSize::new(800, 500));
        let attributes = remembered.place(attributes, args, event_loop);
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_taskbar_icon(icon(64))
        };
        let window = Arc::new(event_loop.create_window(attributes)?);

        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)),
        );
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(pick_adapter(&instance, Some(&surface)))
            .context("no GPU adapter can draw to this window")?;
        let info = adapter.get_info();
        tracing::info!(
            "adapter: {} ({:?}, {:?}, driver {})",
            info.name,
            info.backend,
            info.device_type,
            info.driver_info
        );
        let (device, queue) = pollster::block_on(request_device(&adapter))?;

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("the window surface is not supported by this adapter")?;
        config.format = egui_wgpu::preferred_framebuffer_format(&caps.formats)?;
        config.present_mode = choose_present_mode(&caps.present_modes, args.vsync);
        config.desired_maximum_frame_latency = 2;
        // Whole-window screenshots copy the surface texture.
        if args.window_shot.is_some() {
            if caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
                config.usage |= wgpu::TextureUsages::COPY_SRC;
            } else {
                bail!("--window-shot: this window surface cannot be copied");
            }
        }
        surface.configure(&device, &config);
        tracing::info!("surface: {:?}, {:?}", config.format, config.present_mode);

        let egui_ctx = egui::Context::default();
        ui::theme::apply(&egui_ctx);
        // The size of the interface is the user's, with keys of its own.
        egui_ctx.options_mut(|options| options.zoom_with_keyboard = false);
        egui_ctx.set_zoom_factor(remembered.settings().scale());
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let mut egui_renderer =
            egui_wgpu::Renderer::new(&device, config.format, egui_wgpu::RendererOptions::default());

        let viewport = ViewportTarget::new(&device, 16, 16);
        let viewport_texture = egui_renderer.register_native_texture(
            &device,
            viewport.display_view(),
            wgpu::FilterMode::Linear,
        );

        let mut ui =
            UiState::new(viewport_texture, logs, format!("{} ({:?})", info.name, info.backend));
        ui.settings = remembered.settings().clone();
        ui.keymap = remembered.keymap().clone();
        (ui.preferences.file, ui.preferences.problem) = remembered.file();
        if let Some(rulers) = remembered.rulers() {
            ui.show_rulers = rulers;
        }
        remember::starting_look(&ui.settings, args).put_on(&mut ui);
        ui.show_polyhedra = ui.style == AtomStyle::Polyhedral;
        if let Some(probability) = args.ellipsoids {
            ui.ellipsoids = ui::Ellipsoids { show: true, probability };
        }
        for window in &args.show {
            ui.show_window(window);
        }
        ui.render = args.render_options(&ui.render)?;
        ui.path_traced = args.render.on;
        // First guess until the UI reports the real 3D view size.
        ui.viewport_px = [size.width * 3 / 4, size.height * 3 / 4];

        let bench = args.benchmark_frames.map(|frames| Benchmark {
            frames,
            warmup_left: WARMUP_FRAMES,
            stats: FrameStats::default(),
            screenshot: args.screenshot.clone(),
            window_shot: args.window_shot.clone(),
        });

        // A file named on the command line opens before the first frame, so
        // benchmarks and screenshots can use it.
        let mut startup_project = None;
        let mut startup_trajectory = None;
        let mut startup_modes = None;
        let mut startup_calculation = None;
        let mut startup_reopened = Reopened::default();
        let (mut scenes, startup_error) = match &args.open {
            None if args.new.is_some() => (
                vec![Scene::created(crate::command::empty_structure(args.new == Some(true)))],
                None,
            ),
            Some(path) if project::is_project(path) => match project::open(path) {
                Ok(mut opened) => {
                    let options = ReadOptions { lammps_types: args.lammps_types.clone() };
                    startup_reopened = Reopened::of(&mut opened, &options);
                    startup_project = Some((opened.rest, path.clone()));
                    (vec![opened.first], None)
                }
                Err(error) => (vec![Scene::blank()], Some(error)),
            },
            Some(path) => {
                let options = ReadOptions { lammps_types: args.lammps_types.clone() };
                match playback::open_path(path, &options) {
                    Ok(Opened::Structures(scenes)) => (scenes, None),
                    Ok(Opened::Trajectory(scene, trajectory)) => {
                        startup_trajectory = Some(trajectory);
                        (vec![*scene], None)
                    }
                    Ok(Opened::Modes(scene, phonons)) => {
                        startup_modes = Some(phonons);
                        (vec![*scene], None)
                    }
                    Ok(Opened::Calculation(scene, calculation)) => {
                        startup_calculation = Some(calculation);
                        (vec![*scene], None)
                    }
                    Err(error) => (vec![Scene::blank()], Some(error)),
                }
            }
            None if args.demo => (vec![Scene::demo(args.supercell)], None),
            None => (vec![Scene::blank()], None),
        };
        if let Some(path) = args.open.as_ref().filter(|_| startup_error.is_none()) {
            ui.settings.recent.add(&absolute(path));
        }
        // More structures of the file open in tabs after the first.
        let later = scenes.split_off(1);
        let scene = scenes.pop().expect("one scene");
        if let Some(error) = &startup_error {
            tracing::error!("{error:#}");
            match (playback::missing_lammps_types(error), &args.open) {
                // Asked in the window instead.
                (Some((types, guesses)), Some(path)) => {
                    ui.lammps_types = Some(LammpsTypesDialog::new(path.clone(), types, &guesses));
                }
                _ => ui.error = Some(("Could not open the file".into(), format!("{error:#}"))),
            }
        }
        let mut scene = scene;
        if let Some(range) = args.boundary {
            apply_boundary(&mut scene, range);
        }

        let mut running = Self {
            renderer: Renderer::new(&device),
            cell_background: ui.background,
            scene,
            overlay: None,
            merged_style: ui.style,
            documents: vec![None],
            active: 0,
            generation: 0,
            gpu: GpuScene::default(),
            capture: None,
            picker: Picker::new(&device),
            picks: PickRouter::default(),
            hovered: Picked::Nothing,
            polyhedra: PolyhedraMesh::default(),
            hydrogen_bonds: Vec::new(),
            arrows: ArrowMesh::default(),
            selection: SphereSet::default(),
            table_selecting: false,
            hidden: SphereSet::default(),
            job: None,
            window,
            _instance: instance,
            surface,
            config,
            device,
            queue,
            egui_ctx,
            egui_state,
            egui_renderer,
            viewport,
            ui,
            dock: remembered.panels().unwrap_or_else(ui::default_dock),
            clock: FrameClock::default(),
            bench,
            next_repaint: None,
            export: None,
            trace: path_trace::PathTracing::default(),
            export_write: None,
            uploaded_volume: None,
            uploaded_render: None,
            render_samples: None,
            uploaded_color: None,
            drawn_slices: Vec::new(),
            history: History::default(),
            preview: None,
            marks_for: None,
            doping_preview: None,
            found_sites: None,
            playback: None,
            frame_unsettled: false,
            read_options: ReadOptions { lammps_types: args.lammps_types.clone() },
            playback_defaults: args.playback.settings.clone(),
            playback_once: None,
            camera_place: None,
            video: None,
            trajectory_saving: None,
            memory: remembered.memory,
        };
        running.ui.labels = args.labels;
        running.show_scene();
        if let Some(phonons) = startup_modes {
            running.start_modes(phonons);
            running.apply_mode_args(&args.mode);
        }
        if let Some(trajectory) = startup_trajectory {
            running.start_playback(trajectory);
            running.apply_playback_args(&args.playback);
        }
        if let Some(calculation) = startup_calculation {
            running.start_calculation(calculation);
            running.apply_playback_args(&args.playback);
            running.apply_mode_args(&args.mode);
        }
        if let Some((rest, _)) = &startup_project {
            running.resume(startup_reopened, rest);
            running.apply_playback_args(&args.playback);
        }
        running.apply_arithmetic_args(&args.arithmetic, args.isosurfaces.field.is_none());
        running.apply_integral_args(&args.integrals);
        running.apply_volume_render_args(&args.volume);
        running.apply_isosurface_args(&args.isosurfaces);
        running.apply_slice_args(&args.slices);
        if let Some((rest, path)) = startup_project {
            running.finish_project(rest, path);
        }
        for arg in &args.phases {
            match Scene::open(&arg.path) {
                Ok(mut phase) => {
                    if let Some(range) = args.boundary {
                        apply_boundary(&mut phase, range);
                    }
                    let placement = Placement { origin: arg.origin, ..Placement::default() };
                    running.push_phase(phase, placement, arg.style);
                }
                Err(error) => tracing::error!("{error:#}"),
            }
        }
        if !args.phases.is_empty() {
            running.ui.frame_scene();
        }
        if !args.planes.is_empty() || args.hydrogen_bonds {
            running.ui.planes = args
                .planes
                .iter()
                .enumerate()
                .map(|(i, &(hkl, offset))| LatticePlane { offset, ..LatticePlane::new(hkl, i) })
                .collect();
            running.ui.hydrogen_bonds.show = args.hydrogen_bonds;
            running.upload_meshes();
            running.find_hydrogen_bonds();
        }
        if let Some((source, scale)) = &args.vectors {
            running.show_vectors_from_cli(source, *scale);
        }
        for spheres in &args.measure {
            running.ui.picks.clear();
            if let Some(kind) = MeasureKind::with_atoms(spheres.len()) {
                for &sphere in spheres {
                    running.measure_pick(kind, Picked::Sphere(sphere));
                }
            }
        }
        if let Some(label) = &args.select {
            let scene = &running.scene;
            running.selection.assign(|i| scene.sphere_label(i) == *label);
            running.selection_changed();
        }
        running.apply_edit_args(args);
        running.apply_diffraction_args(&args.diffraction);
        running.apply_analysis_args(&args.analysis);
        // Directions are those of the edited cell (a slab's c is its normal).
        if let Some(direction) = args.view_direction(running.scene.structure.lattice.as_ref()) {
            running.ui.camera.look_along(direction);
        }
        if let Some(tab) = args.tab.as_deref().and_then(ui::tab_named)
            && let Some(path) = running.dock.find_tab(&tab)
        {
            let _ = running.dock.set_active_tab(path);
        }
        if let Some(filter) = &args.filter {
            running.ui.atoms.set_filter(filter);
        }
        if let Some(path) = &args.save_project {
            match project::write(path, &running.project()) {
                Ok(notes) => {
                    notes.iter().for_each(|n| tracing::warn!("{n}"));
                    println!("  project: {}", path.display());
                    running.ui.project_path = Some(path.clone());
                }
                Err(error) => tracing::error!("{error:#}"),
            }
        }
        // Further structures and files open in tabs; the first stays shown.
        // All of them look as the command line says.
        for scene in later {
            running.open_tab(scene, true);
        }
        for path in &args.more {
            if project::is_project(path) {
                match project::open(path) {
                    Ok(mut opened) => {
                        running.ui.settings.recent.add(&absolute(path));
                        let reopened = Reopened::of(&mut opened, &running.read_options);
                        running.open_tab(opened.first, true);
                        running.resume(reopened, &opened.rest);
                        running.finish_project(opened.rest, path.clone());
                    }
                    Err(error) => tracing::error!("{error:#}"),
                }
                continue;
            }
            let opened = playback::open_path(path, &running.read_options);
            if opened.is_ok() {
                running.ui.settings.recent.add(&absolute(path));
            }
            match opened {
                Ok(Opened::Structures(scenes)) => {
                    scenes.into_iter().for_each(|scene| running.open_tab(scene, true));
                }
                Ok(Opened::Trajectory(scene, trajectory)) => {
                    running.open_tab(*scene, true);
                    running.start_playback(trajectory);
                }
                Ok(Opened::Modes(scene, phonons)) => {
                    running.open_tab(*scene, true);
                    running.start_modes(phonons);
                }
                Ok(Opened::Calculation(scene, calculation)) => {
                    running.open_tab(*scene, true);
                    running.start_calculation(calculation);
                }
                Err(error) => tracing::error!("{error:#}"),
            }
        }
        running.switch_document(0);
        running.ui.camera.distance /= args.zoom;
        running.window.request_redraw();
        Ok(running)
    }

    /// Uploads the scene, hands its facts to the UI and frames it.
    fn show_scene(&mut self) {
        for warning in &self.scene.warnings {
            tracing::warn!("{}: {warning}", self.scene.info.name);
        }
        self.generation += 1;
        // The UI picks the polyhedron centers the upload draws.
        self.ui.set_scene(&self.scene);
        self.reset_spheres();
        self.selection_changed();
        self.update_title();
        self.upload_isosurfaces();
        self.upload_slices();
        self.upload_volume_render();
    }

    /// The window title: the project, else the structure.
    fn update_title(&self) {
        let title = match self.ui.project_path.as_deref() {
            Some(path) => format!("{} — MERGEN3D", file_name(path)),
            None if self.scene.info.blank => "MERGEN3D".to_owned(),
            None => format!("{} — MERGEN3D", self.scene.info.name),
        };
        self.window.set_title(&title);
    }

    /// Forgets the selection, hidden atoms and hover (sphere indices are
    /// about to change) and uploads the scene.
    fn reset_spheres(&mut self) {
        let spheres = self.scene.sphere_count();
        self.selection = SphereSet::new(spheres);
        self.hidden = SphereSet::new(spheres);
        self.ui.picks.clear();
        self.hovered = Picked::Nothing;
        self.picks.clear();
        self.ui.status.hidden = 0;
        self.upload_scene();
    }

    /// Finds bonds and builds the drawing again, on a worker thread, with
    /// the bond settings and boundary edited in the UI.
    fn rebuild(&mut self) {
        self.cancel_preview();
        let bond_settings = self.ui.bond_draft.clone();
        let options = self.ui.display_draft;
        // A trajectory's frames are drawn by its worker, with the new rules.
        if let Some(playback) = &mut self.playback
            && self.overlay.is_none()
        {
            let settings = playback.settings.clone();
            playback.set_settings(settings, &bond_settings, options);
            playback.redraw();
            self.ui.status.message = "Drawing the frame again…".into();
            return;
        }
        // Of several phases, the windows edit the first.
        let scene = self.overlay.as_ref().map_or(&self.scene, |o| &o.first);
        // The bonds stay if only the boundary changed.
        let bonds = (bond_settings == scene.bond_settings).then(|| scene.bonds.clone());
        let structure = scene.structure.clone();
        let generation = self.generation;
        let label = if bonds.is_some() { "Building the drawing…" } else { "Finding bonds…" };
        self.start_job(label.into(), move || {
            let built = scene::build(&structure, bonds, bond_settings, options);
            JobResult::Rebuilt { built: Box::new(built), generation }
        });
    }

    /// Shows a rebuilt drawing of the same scene; the view stays unless the
    /// boundary changed.
    fn apply_rebuilt(&mut self, built: Built, elapsed_ms: f64) {
        self.cancel_preview();
        let boundary_changed = built.options != self.scene.options;
        if let Some(overlay) = &mut self.overlay {
            overlay.first.apply(built);
            self.show_phases(false);
        } else {
            self.scene.apply(built);
            self.ui.scene_rebuilt(&self.scene);
            self.reset_spheres();
        }
        if boundary_changed {
            self.ui.fit();
            self.upload_isosurfaces();
            self.upload_slices();
            self.upload_volume_render();
        }
        self.selection_changed();
        let message = format!(
            "Rebuilt in {elapsed_ms:.0} ms: {} spheres, {} bonds",
            group_thousands(self.scene.sphere_count()),
            group_thousands(self.scene.display.bonds.len())
        );
        tracing::info!("{message}");
        self.ui.status.message = message;
    }

    /// Runs `work` on a worker thread unless another job is running.
    fn start_job(&mut self, label: String, work: impl FnOnce() -> JobResult + Send + 'static) {
        if self.job.is_some() {
            self.ui.status.message = "Busy: wait for the current job to finish".into();
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("mergen3d-file".into()).spawn(move || {
            // The window may have closed meanwhile; then nobody listens.
            let _ = sender.send(work());
        });
        if let Err(error) = spawned {
            tracing::error!("could not start a worker thread: {error}");
            return;
        }
        self.ui.status.message = label.clone();
        self.ui.busy = Some(label);
        self.job = Some(Job { receiver, started: Instant::now() });
    }

    fn open(&mut self, path: PathBuf) {
        let name = path
            .file_name()
            .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        tracing::info!("opening {}", path.display());
        let options = self.read_options.clone();
        if project::is_project(&path) {
            self.start_job(format!("Opening {name}…"), move || {
                let mut reopened = Reopened::default();
                let result = project::open(&path).map(|mut opened| {
                    reopened = Reopened::of(&mut opened, &options);
                    Box::new(opened)
                });
                JobResult::ProjectOpened { result, path, reopened }
            });
            return;
        }
        self.start_job(format!("Opening {name}…"), move || {
            JobResult::Opened(playback::open_path(&path, &options), path)
        });
    }

    /// Applies the result of a finished background job, if any.
    fn poll_job(&mut self) {
        let Some(job) = &self.job else { return };
        let result = match job.receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.job = None;
                self.ui.busy = None;
                self.fail_dialog("The file job stopped unexpectedly", "See the log for details.");
                return;
            }
        };
        let elapsed_ms = job.started.elapsed().as_secs_f64() * 1e3;
        self.job = None;
        self.ui.busy = None;
        self.remember_file(&result);
        match result {
            JobResult::Opened(Ok(Opened::Trajectory(scene, trajectory)), _) => {
                let atoms = scene.atom_count();
                self.open_document(*scene);
                self.start_playback(trajectory);
                let message = format!(
                    "Opened the trajectory {}: {} atoms, first frame in {elapsed_ms:.0} ms",
                    self.scene.info.name,
                    group_thousands(atoms)
                );
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::Opened(Ok(Opened::Modes(scene, phonons)), _) => {
                let (count, bands) = (phonons.qpoints.len(), phonons.band_count());
                self.open_document(*scene);
                self.start_modes(phonons);
                let message = format!(
                    "Opened the modes of {}: {count} q-points of {bands} bands in {elapsed_ms:.0} ms",
                    self.scene.info.name
                );
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::Opened(Ok(Opened::Calculation(scene, calculation)), _) => {
                let message = format!(
                    "Opened {}: {} in {elapsed_ms:.0} ms",
                    scene.info.name,
                    crate::calculation::summary(&calculation)
                );
                self.open_document(*scene);
                self.start_calculation(calculation);
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::Opened(Ok(Opened::Structures(scenes)), _) => {
                let count = scenes.len();
                let atoms: usize = scenes.iter().map(Scene::atom_count).sum();
                // The empty start gives its tab to the first structure.
                let first = if self.scene.info.blank { self.active } else { self.active + 1 };
                for scene in scenes {
                    self.open_document(scene);
                }
                self.switch_document(first);
                let what = if count > 1 {
                    format!("{count} structures of {}", self.scene.info.name)
                } else {
                    self.scene.info.name.clone()
                };
                let message = format!(
                    "Opened {what}: {} atoms in {elapsed_ms:.0} ms",
                    group_thousands(atoms)
                );
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::Opened(Err(error), path) => {
                if let Some((types, guesses)) = playback::missing_lammps_types(&error) {
                    tracing::info!("{error:#}");
                    self.ui.status.message = "Which elements are the LAMMPS atom types?".into();
                    self.ui.lammps_types = Some(LammpsTypesDialog::new(path, types, &guesses));
                } else {
                    self.fail_dialog("Could not open the file", &format!("{error:#}"));
                }
            }
            JobResult::Saved(Ok(path)) => {
                let message = format!("Saved {} in {elapsed_ms:.0} ms", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::Saved(Err(error)) => {
                self.fail_dialog("Could not save the file", &format!("{error:#}"));
            }
            JobResult::ProjectOpened { result: Ok(opened), path, reopened } => {
                let opened = *opened;
                self.open_document(opened.first);
                self.resume(reopened, &opened.rest);
                self.finish_project(opened.rest, path);
                let message = format!(
                    "Opened the project {} in {elapsed_ms:.0} ms",
                    self.ui.project_path.as_deref().map_or(String::new(), file_name)
                );
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::ProjectOpened { result: Err(error), .. } => {
                self.fail_dialog("Could not open the project", &format!("{error:#}"));
            }
            JobResult::ProjectSaved(Ok((path, notes))) => {
                for note in &notes {
                    tracing::warn!("{note}");
                }
                let message = format!("Saved the project {} in {elapsed_ms:.0} ms", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
                self.ui.project_path = Some(path);
                self.update_title();
                if !notes.is_empty() {
                    self.ui.error = Some(("The project was saved".into(), notes.join("\n")));
                }
            }
            JobResult::ProjectSaved(Err(error)) => {
                self.fail_dialog("Could not save the project", &format!("{error:#}"));
            }
            JobResult::Rebuilt { built, generation } if generation == self.generation => {
                self.apply_rebuilt(*built, elapsed_ms);
            }
            JobResult::Rebuilt { .. } => {
                tracing::info!("a rebuild for a scene no longer shown was dropped");
            }
            JobResult::PhaseOpened { scene: Ok(scene), generation }
                if generation == self.generation =>
            {
                let name = scene.info.name.clone();
                let atoms = scene.atom_count();
                self.push_phase(*scene, Placement::default(), None);
                self.ui.fit();
                let message = format!(
                    "Added {name} as phase {}: {} atoms in {elapsed_ms:.0} ms",
                    self.ui.phases.len() + 1,
                    group_thousands(atoms)
                );
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            JobResult::PhaseOpened { scene: Err(error), .. } => {
                self.fail_dialog("Could not open the phase", &format!("{error:#}"));
            }
            JobResult::PhaseRebuilt { built, phase, generation }
                if generation == self.generation =>
            {
                if let Some(p) = self.overlay.as_mut().and_then(|o| o.phases.get_mut(phase - 1)) {
                    p.scene.apply(*built);
                    self.show_phases(false);
                    self.ui.status.message =
                        format!("Phase {} rebuilt in {elapsed_ms:.0} ms", phase + 1);
                }
            }
            JobResult::PhaseOpened { .. } | JobResult::PhaseRebuilt { .. } => {
                tracing::info!("a phase for a scene no longer shown was dropped");
            }
            JobResult::ColorVolumeOpened { result: Ok((path, volume)), generation }
                if generation == self.generation =>
            {
                self.use_color_volume(path, volume);
            }
            JobResult::ColorVolumeOpened { result: Err(error), .. } => {
                self.fail_dialog("Could not open the data to color by", &format!("{error:#}"));
            }
            JobResult::ColorVolumeOpened { .. } => {
                tracing::info!("data to color a scene no longer shown by was dropped");
            }
            JobResult::OperandFileOpened { result: Ok((path, volume)), generation }
                if generation == self.generation =>
            {
                self.use_operand_file(path, volume);
            }
            JobResult::OperandFileOpened { result: Err(error), .. } => {
                self.fail_dialog("Could not open the data", &format!("{error:#}"));
            }
            JobResult::OperandFileOpened { .. } => {
                tracing::info!("an operand for a scene no longer shown was dropped");
            }
        }
    }

    fn fail_dialog(&mut self, title: &str, message: &str) {
        tracing::error!("{title}: {message}");
        self.ui.status.message = title.to_owned();
        self.ui.error = Some((title.to_owned(), message.to_owned()));
    }

    /// The recent files take in one opened or saved, and lose one that is
    /// gone.
    fn remember_file(&mut self, result: &JobResult) {
        let recent = &mut self.ui.settings.recent;
        match result {
            JobResult::Opened(Ok(_), path)
            | JobResult::ProjectOpened { result: Ok(_), path, .. }
            | JobResult::ProjectSaved(Ok((path, _))) => recent.add(&absolute(path)),
            JobResult::Opened(Err(_), path)
            | JobResult::ProjectOpened { result: Err(_), path, .. }
                if !path.exists() =>
            {
                recent.drop(path);
            }
            _ => {}
        }
    }

    /// Folder of the open file, where dialogs start; without one, that of
    /// the file opened last.
    fn dialog_folder(&self) -> Option<PathBuf> {
        let file = self.ui.project_path.as_deref().or(self.scene.path.as_deref());
        file.and_then(Path::parent)
            .filter(|f| f.is_dir())
            .or_else(|| self.ui.settings.recent.folder().filter(|f| f.is_dir()))
            .map(Path::to_path_buf)
    }

    /// Brings a panel to the front of the panels it shares a place with.
    fn show_panel(&mut self, tab: Tab) {
        if let Some(path) = self.dock.find_tab(&tab) {
            let _ = self.dock.set_active_tab(path);
        }
    }

    fn open_dialog(&mut self) {
        let mut all = structure_patterns();
        all.extend(trajectory_patterns());
        all.extend(PHONON_PATTERNS.map(str::to_owned));
        all.extend(output_patterns());
        all.push(project::EXTENSION.to_owned());
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open structure, trajectory, calculation, modes or project")
            .add_filter("All files MERGEN3D reads", &all)
            .add_filter("MERGEN3D projects", &[project::EXTENSION])
            .add_filter("Trajectories", &trajectory_patterns())
            .add_filter("Output files (VASP, QE, CASTEP, aims, Gaussian, ORCA)", &output_patterns())
            .add_filter("phonopy modes (band, mesh, qpoints)", &PHONON_PATTERNS);
        for format in Format::ALL {
            dialog = dialog.add_filter(format.name(), &dialog_patterns(format.extensions()));
        }
        dialog = dialog.add_filter("All files", &["*"]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        if let Some(path) = dialog.pick_file() {
            self.open(path);
        }
    }

    /// Asks for another file's volumetric data to color the isosurfaces by.
    fn color_volume_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Color isosurfaces by the data of")
            .add_filter("All files", &["*"]);
        for format in [Format::Cube, Format::Xsf] {
            dialog = dialog.add_filter(format.name(), &dialog_patterns(format.extensions()));
        }
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else { return };
        let generation = self.generation;
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        tracing::info!("opening {} to color isosurfaces by", path.display());
        self.start_job(format!("Opening {name}…"), move || {
            let result = read_volume_file(path);
            JobResult::ColorVolumeOpened { result, generation }
        });
    }

    /// Asks for another file's volumetric data, to be the next operand of
    /// the Volume Arithmetic window's formula.
    fn operand_file_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open volumetric data for the formula")
            .add_filter("All files", &["*"]);
        for format in [Format::Cube, Format::Xsf] {
            dialog = dialog.add_filter(format.name(), &dialog_patterns(format.extensions()));
        }
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else { return };
        self.open_operand_file(path);
    }

    /// Reads `path` in the background for the Volume Arithmetic window.
    fn open_operand_file(&mut self, path: PathBuf) {
        let generation = self.generation;
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        tracing::info!("opening {} for volume arithmetic", path.display());
        self.start_job(format!("Opening {name}…"), move || {
            let result = read_volume_file(path);
            JobResult::OperandFileOpened { result, generation }
        });
    }

    /// Makes `volume`, read from `path`, the next operand of the formula,
    /// if it spans the same box as the shown data.
    fn use_operand_file(&mut self, path: PathBuf, volume: Volume) {
        let Some(shown) = self.first_scene().volume.clone() else { return };
        let file = VolumeFile { path, volume: Arc::new(volume), bytes: None };
        let name = file.name();
        if !isosurfaces::same_box(&shown, &file.volume) {
            self.fail_dialog(
                "The data spans another box",
                &format!(
                    "The grid of {name} does not span the same box as the open file's, so it cannot take part in a formula with it."
                ),
            );
            return;
        }
        let a = &mut self.ui.arithmetic;
        let field = FieldChoice::Stored(0).name(&file.volume);
        a.files.push(file);
        let source = Some(a.files.len() - 1);
        if let Some(letter) = a.next_letter() {
            a.operands.push(arithmetic::Operand { letter, source, field });
        }
        self.ui.status.message = format!("Opened {name} for the formula");
        self.ui.show_window("arithmetic");
    }

    /// The first phase's scene (the structure itself if alone), to change
    /// its volumetric data.
    fn first_scene_mut(&mut self) -> &mut Scene {
        match &mut self.overlay {
            Some(overlay) => &mut overlay.first,
            None => &mut self.scene,
        }
    }

    /// Makes the field the Volume Arithmetic window describes, adds it to
    /// the shown data (in place of a field made before under its name) and
    /// draws its isosurfaces.
    fn compute_field(&mut self) {
        let Some(shown) = self.first_scene().volume.clone() else { return };
        let a = &self.ui.arithmetic;
        let recipe = a.draft();
        match arithmetic::compute(&recipe, &a.files, &shown, &a.derived) {
            Ok(computed) => {
                let stats = computed.stats;
                let points = computed.field.values.len();
                let (volume, index) = arithmetic::with_field(&shown, computed.field);
                self.first_scene_mut().volume = Some(volume);
                let a = &mut self.ui.arithmetic;
                match a.derived.iter_mut().find(|d| d.name == recipe.name) {
                    Some(old) => *old = recipe.clone(),
                    None => a.derived.push(recipe.clone()),
                }
                let unit = shown.quantity.unit();
                let mut note = format!(
                    "{}: {} … {} {unit}, {} points in {:.0} ms",
                    recipe.name,
                    ui::level_text(f64::from(stats.min)),
                    ui::level_text(f64::from(stats.max)),
                    group_thousands(points),
                    computed.elapsed_ms
                );
                if !computed.resampled.is_empty() {
                    let letters: Vec<String> =
                        computed.resampled.iter().map(char::to_string).collect();
                    note.push_str(&format!("; {} interpolated onto this grid", letters.join(", ")));
                }
                if stats.non_finite > 0 {
                    note.push_str(&format!(
                        "; {} points undefined (such as a log of 0)",
                        group_thousands(stats.non_finite)
                    ));
                }
                tracing::info!("made the field {note}");
                a.note = Some(note);
                self.ui.status.message = format!("Made the field {}", recipe.name);
                self.show_isosurface_field(FieldChoice::Stored(index));
                self.upload_slices();
                self.upload_volume_render();
            }
            Err(error) => {
                let text = format!("{error:#}");
                tracing::warn!("the field {} was not made: {text}", recipe.name);
                self.ui.arithmetic.note = Some(text);
                self.ui.status.message = "Could not make the field".to_owned();
            }
        }
    }

    /// Integrates the data over the spheres the Sphere Integrals window
    /// describes.
    fn integrate(&mut self) {
        let scene = self.first_scene();
        let Some(volume) = scene.volume.clone() else { return };
        let settings = &self.ui.integrals;
        let centers = match settings.centers {
            Centers::Cell => integrals::atom_centers(&scene.structure, settings),
            Centers::Selected => self
                .selection
                .iter()
                .filter_map(|s| {
                    let atom = AtomImage::of_sphere(&self.scene.display, s)?;
                    let element = *self.scene.structure.atoms.elements().get(atom.atom as usize)?;
                    Some(integrals::Center {
                        label: self.scene.sphere_label(s),
                        number: Some(atom.atom as usize + 1),
                        position: self.scene.image_position(atom.atom, atom.image)?,
                        radius: settings.radius(element),
                    })
                })
                .collect(),
            Centers::Point => vec![integrals::point_center(&volume, settings)],
        };
        if centers.is_empty() {
            self.ui.integrals.note = Some("No spheres: select atoms first".to_owned());
            return;
        }
        let table = integrals::integrate(&volume, &centers);
        let spheres = table.rows.len();
        tracing::info!(
            "integrated {} fields over {spheres} spheres in {:.0} ms",
            table.columns.len(),
            table.elapsed_ms
        );
        self.ui.status.message =
            format!("Integrated over {spheres} sphere{}", if spheres == 1 { "" } else { "s" });
        self.ui.integrals.note = None;
        self.ui.integrals.table = Some(table);
    }

    /// Takes field `index` of the Volume Arithmetic window's list off the
    /// data, unless a later one is made from it.
    fn remove_derived_field(&mut self, index: usize) {
        let Some(shown) = self.first_scene().volume.clone() else { return };
        let a = &self.ui.arithmetic;
        let Some(derived) = a.derived.get(index) else { return };
        let name = derived.name.clone();
        let users: Vec<&str> = a.derived[index + 1..]
            .iter()
            .filter(|d| d.operands.iter().any(|o| o.source.is_none() && o.field == name))
            .map(|d| d.name.as_str())
            .collect();
        if !users.is_empty() {
            self.ui.arithmetic.note =
                Some(format!("“{name}” is used by {}; remove that first", users.join(", ")));
            return;
        }
        let Some(position) = shown.fields.iter().position(|f| f.name == name) else { return };
        self.first_scene_mut().volume = Some(arithmetic::without_field(&shown, position));
        self.ui.arithmetic.derived.remove(index);
        let after = |c: FieldChoice| arithmetic::after_removal(c, position);
        let ui = &mut self.ui;
        ui.isosurfaces.field = after(ui.isosurfaces.field);
        if let ColorSource::Field(c) = ui.isosurfaces.coloring.source {
            ui.isosurfaces.coloring.source = ColorSource::Field(after(c));
        }
        for slice in &mut ui.slices {
            slice.field = after(slice.field);
        }
        ui.volume_render.field = after(ui.volume_render.field);
        ui.arithmetic.note = Some(format!("Removed the field {name}"));
        self.refresh_volume_info();
        self.upload_isosurfaces();
        self.upload_slices();
        self.upload_volume_render();
    }

    /// Draws isosurfaces of `field` at its default level.
    fn show_isosurface_field(&mut self, field: FieldChoice) {
        let scene = self.first_scene();
        if let Some(volume) = scene.volume.clone() {
            let lattice = scene.structure.lattice;
            let stored = self.ui.volume.as_ref().and_then(|v| v.stored);
            let info = self.ui.isosurfaces.choose_field(&volume, lattice.as_ref(), field);
            self.ui.volume = Some(VolumeInfo { stored, ..info });
            self.upload_isosurfaces();
        }
    }

    /// Colors the isosurfaces by the first field of `volume`, read from
    /// `path`, if it spans the same box as the shown data.
    fn use_color_volume(&mut self, path: PathBuf, volume: Volume) {
        let Some(shown) = self.first_scene().volume.clone() else { return };
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if !isosurfaces::same_box(&shown, &volume) {
            self.fail_dialog(
                "The data spans another box",
                &format!(
                    "The grid of {name} does not span the same box as the open file's, so it cannot color its isosurfaces."
                ),
            );
            return;
        }
        let [x, y, z] = volume.dims;
        self.ui.status.message = format!("Coloring isosurfaces by {name} ({x}×{y}×{z})");
        self.ui.color_volume = Some(VolumeFile { path, volume: Arc::new(volume), bytes: None });
        self.ui.isosurfaces.coloring.source = ColorSource::Other(FieldChoice::Stored(0));
        self.fit_color_range();
        self.upload_isosurfaces();
    }

    /// The volume and field the isosurfaces are colored by, if any.
    fn color_source(&self) -> Option<(Arc<Volume>, FieldChoice)> {
        match self.ui.isosurfaces.coloring.source {
            ColorSource::Levels => None,
            ColorSource::Field(c) => Some((self.first_scene().volume.clone()?, c)),
            ColorSource::Other(c) => Some((self.ui.color_volume.as_ref()?.volume.clone(), c)),
        }
    }

    /// Spans the isosurface colors over the values seen on the surfaces.
    fn fit_color_range(&mut self) {
        let Some(volume) = self.first_scene().volume.clone() else { return };
        let Some(info) = &self.ui.volume else { return };
        let started = Instant::now();
        let other = self.ui.color_volume.as_ref();
        if let Some(range) =
            isosurfaces::fitted_color_range(&volume, &self.ui.isosurfaces, info, other)
        {
            self.ui.isosurfaces.coloring.range = range;
            tracing::debug!(
                "isosurface colors span {range:?}, found in {:.0} ms",
                started.elapsed().as_secs_f64() * 1e3
            );
        }
    }

    /// Asks where to save the volumetric data, then saves it: every field
    /// in a CHGCAR or XSF file, the field drawn in a cube file.
    fn save_volume_dialog(&mut self) {
        let scene = self.first_scene();
        let Some(volume) = scene.volume.clone() else { return };
        let structure = scene.structure.clone();
        let stem = scene
            .path
            .as_deref()
            .and_then(|p| Path::new(p.file_stem()?).file_stem())
            .map_or_else(|| scene.info.name.clone(), |s| s.to_string_lossy().into_owned());
        let crystal = structure.lattice.is_some() && volume.periodic;
        let vasp_name = match volume.quantity {
            mergen3d_core::Quantity::Potential => "LOCPOT",
            mergen3d_core::Quantity::Elf => "ELFCAR",
            _ => "CHGCAR",
        };
        let (first, file_name) = if crystal {
            (VolumeFormat::Vasp, vasp_name.to_owned())
        } else {
            (VolumeFormat::Cube, format!("{stem}.cube"))
        };
        let mut dialog =
            rfd::FileDialog::new().set_title("Save volumetric data as").set_file_name(file_name);
        for format in
            std::iter::once(first).chain(VolumeFormat::ALL.into_iter().filter(|&f| f != first))
        {
            dialog = dialog.add_filter(format.name(), &dialog_patterns(format.extensions()));
        }
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else { return };
        let Some(format) = VolumeFormat::from_path(&path) else {
            self.fail_dialog(
                "Unknown file type",
                "Name the file CHGCAR, LOCPOT or ELFCAR, or give it one of .vasp, .cube or .xsf (optionally followed by .gz, .xz, .bz2 or .zst).",
            );
            return;
        };
        // A cube file holds one field: the one drawn, made if need be. A
        // CHGCAR holds the file's own fields, or the field made by a
        // formula that is drawn.
        let field = self.ui.isosurfaces.field;
        let derived = &self.ui.arithmetic;
        let made = |i: usize| volume.fields.get(i).is_some_and(|f| derived.is_derived(&f.name));
        let (volume, index) = match (format, field) {
            (VolumeFormat::Vasp, FieldChoice::Stored(i)) if made(i) => {
                let fields = vec![volume.fields[i].clone()];
                (Arc::new(Volume { fields, ..isosurfaces::grid_of(&volume, volume.dims) }), 0)
            }
            (VolumeFormat::Vasp, _)
                if volume.fields.iter().any(|f| derived.is_derived(&f.name)) =>
            {
                let fields = volume
                    .fields
                    .iter()
                    .filter(|f| !derived.is_derived(&f.name))
                    .cloned()
                    .collect();
                (Arc::new(Volume { fields, ..isosurfaces::grid_of(&volume, volume.dims) }), 0)
            }
            (VolumeFormat::Cube, FieldChoice::SpinUp | FieldChoice::SpinDown) => {
                let values = field.values(&volume).into_owned();
                let name = field.name(&volume);
                let fields = vec![mergen3d_core::Field { name, values }];
                (Arc::new(Volume { fields, ..isosurfaces::grid_of(&volume, volume.dims) }), 0)
            }
            (_, FieldChoice::Stored(i)) => (volume, i),
            _ => (volume, 0),
        };
        let label = format!("Saving {} as {}…", path.display(), format.name());
        tracing::info!("saving volumetric data to {} ({})", path.display(), format.name());
        self.start_job(label, move || {
            let result =
                mergen3d_io::write_volume_file(&path, &structure, &volume, index, Some(format))
                    .with_context(|| format!("could not write {}", path.display()))
                    .map(|()| path);
            JobResult::Saved(result)
        });
    }

    fn save_as_dialog(&mut self) {
        let crystal = self.scene.structure.lattice.is_some();
        let first = if crystal { Format::Cif } else { Format::Xyz };
        let stem = self
            .scene
            .path
            .as_deref()
            .and_then(|p| Path::new(p.file_stem()?).file_stem())
            .map_or_else(|| self.scene.info.name.clone(), |s| s.to_string_lossy().into_owned());
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save structure as")
            .set_file_name(format!("{stem}.{}", first.extensions()[0]));
        // The first filter is the default the dialog shows.
        for format in
            std::iter::once(first).chain(Format::WRITABLE.into_iter().filter(|&f| f != first))
        {
            dialog = dialog.add_filter(format.name(), &dialog_patterns(format.extensions()));
        }
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else { return };
        let Some(format) = Format::from_path(&path) else {
            self.fail_dialog(
                "Unknown file type",
                "Name the file with one of .cif, .vasp, .xyz, .pdb, .sdf, .xsf, .data, .in, .cell, .geometry.in, .gjf or .inp (optionally followed by .gz, .xz, .bz2 or .zst).",
            );
            return;
        };
        // Of several phases, the first is saved.
        let first = self.first_scene();
        let (structure, original) = (first.structure.clone(), first.original());
        let label = format!("Saving {} as {format}…", path.display());
        let compression = Compression::from_path(&path);
        tracing::info!("saving {} ({format}, {compression:?})", path.display());
        self.start_job(label, move || {
            let result = scene::save_structure(&path, &structure, Some(format), original.as_ref())
                .with_context(|| format!("could not write {}", path.display()))
                .map(|()| path);
            JobResult::Saved(result)
        });
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) -> Result<()> {
        if matches!(event, WindowEvent::RedrawRequested) {
            return self.redraw(event_loop);
        }
        let response = self.egui_state.on_window_event(&self.window, &event);
        if response.repaint {
            self.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    self.config.width = size.width;
                    self.config.height = size.height;
                    self.surface.configure(&self.device, &self.config);
                }
                self.window.request_redraw();
            }
            _ => {}
        }
        Ok(())
    }

    /// Decides when the next frame is drawn: every frame while benchmarking
    /// or in continuous mode, otherwise only when egui asks for it. Id
    /// readbacks are collected meanwhile.
    fn schedule(&mut self, event_loop: &ActiveEventLoop) {
        if self.picker.pending() {
            self.poll_picks();
        }
        let playback_at = self.poll_playback();
        // Still frames keep coming until the accumulated image converges.
        let saving = self.poll_save_trajectory();
        let continuous = self.bench.is_some()
            || self.ui.continuous
            || self.export.is_some()
            || self.video.is_some()
            || saving
            || self.path_tracing_busy()
            || self.renderer.needs_more_frames();
        let pick_at = self.picker.pending().then(|| Instant::now() + PICK_POLL);
        let poll_at = match (pick_at, playback_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        match self.next_repaint {
            _ if continuous => {
                self.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            Some(at) if at <= Instant::now() => {
                self.next_repaint = None;
                self.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            Some(at) => {
                let wake = poll_at.map_or(at, |poll| poll.min(at));
                event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
            }
            None => event_loop
                .set_control_flow(poll_at.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)),
        }
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let started = Instant::now();
        let interval = self.clock.tick(started);
        self.poll_job();
        self.poll_export_write();
        if self.bench.is_some() {
            self.ui.camera.orbit(BENCH_YAW_STEP, 0.0);
        }

        self.ui.documents = self.document_tabs();
        self.ui.active_document = self.active;
        self.ui.documents_locked = self.documents_locked();
        self.sync_edit_ui();
        let raw_input = self.egui_state.take_egui_input(&self.window);
        let mut full_output =
            self.egui_ctx.run_ui(raw_input, |root| ui::show(root, &mut self.ui, &mut self.dock));
        self.egui_state.handle_platform_output(&self.window, full_output.platform_output);
        self.next_repaint = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .and_then(|viewport| Instant::now().checked_add(viewport.repaint_delay));
        if self.job.is_some() || self.export_write.is_some() {
            let poll = Instant::now() + JOB_POLL;
            self.next_repaint = Some(self.next_repaint.map_or(poll, |at| at.min(poll)));
        }

        for action in std::mem::take(&mut self.ui.actions) {
            self.handle_action(action, event_loop);
        }

        let primitives = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        // egui asserts that every texture delta is consumed, so drain them.
        for (id, deltas) in full_output.textures_delta.set.drain() {
            for delta in &deltas {
                self.egui_renderer.update_texture(&self.device, &self.queue, id, delta);
            }
        }

        let [width, height] = self.ui.viewport_px;
        if self.viewport.resize(&self.device, width, height) {
            self.egui_renderer.update_egui_texture_from_wgpu_texture(
                &self.device,
                self.viewport.display_view(),
                wgpu::FilterMode::Linear,
                self.ui.viewport_texture,
            );
        }

        let mut reconfigure = false;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                reconfigure = true;
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => None,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                reconfigure = true;
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => bail!("surface validation error"),
        };

        if let Some(frame) = frame {
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
            // While an image or a video renders, the 3D view keeps its
            // last frame.
            if self.export.is_none() && self.video.is_none() {
                if self.ui.background != self.cell_background {
                    self.upload_scene();
                }
                self.renderer.set_settings(self.ui.render_settings());
                self.path_trace_view(interval);
                self.renderer.render(
                    &self.device,
                    &self.queue,
                    &mut encoder,
                    &self.viewport,
                    &self.ui.camera,
                );
                self.queue_picks(&mut encoder);
            }

            let screen = egui_wgpu::ScreenDescriptor {
                size_in_pixels: [self.config.width, self.config.height],
                pixels_per_point: full_output.pixels_per_point,
            };
            let mut commands = self.egui_renderer.update_buffers(
                &self.device,
                &self.queue,
                &mut encoder,
                &primitives,
                &screen,
            );
            {
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
                let mut pass = encoder
                    .begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("egui"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    })
                    .forget_lifetime();
                self.egui_renderer.render(&mut pass, &primitives, &screen);
            }
            commands.push(encoder.finish());
            self.queue.submit(commands);
            self.picker.submitted();
            if let Some(path) = self.capture.take() {
                self.save_window(&frame.texture, &path)?;
                println!("  window: {}", path.display());
                event_loop.exit();
            }
            self.window.pre_present_notify();
            self.queue.present(frame);
        }

        for id in full_output.textures_delta.free.drain() {
            self.egui_renderer.free_texture(&id);
        }
        if reconfigure {
            self.surface.configure(&self.device, &self.config);
            self.window.request_redraw();
        }

        self.step_export();
        self.step_video();
        self.update_status(started);
        if let Some(interval) = interval {
            self.record_benchmark_frame(interval, event_loop)?;
        }
        self.remember();
        Ok(())
    }

    /// Asks where to write the image the Export Image window describes,
    /// then starts rendering it.
    fn start_export(&mut self) {
        if self.export.is_some() || self.export_write.is_some() || self.video.is_some() {
            self.ui.status.message = "Busy: an image or a video is still being made".into();
            return;
        }
        let Some(path) = self.ask_image_path("Export image") else { return };
        let options = self.ui.export;
        let format = options.format;
        let height = self.viewport.size().1;
        let settings = self.ui.render_settings();
        match ExportJob::new(path, options, &self.ui.camera, settings, height) {
            Ok(job) => {
                tracing::info!(
                    "exporting {} × {} ({}) to {}",
                    options.width,
                    options.height,
                    format.name(),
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
            Err(error) => self.fail_dialog("Could not export the image", &format!("{error:#}")),
        }
    }

    /// Asks where to write the image the Export Image window describes;
    /// `None` if busy or cancelled.
    fn ask_image_path(&mut self, title: &str) -> Option<PathBuf> {
        if self.export.is_some() || self.export_write.is_some() || self.video.is_some() {
            self.ui.status.message = "Busy: an image or a video is still being made".into();
            return None;
        }
        let format = self.ui.export.format;
        let stem = self
            .scene
            .path
            .as_deref()
            .and_then(|p| Path::new(p.file_stem()?).file_stem())
            .map_or_else(|| self.scene.info.name.clone(), |s| s.to_string_lossy().into_owned());
        let extensions: &[&str] = if format == export::ImageFormat::Tiff16 {
            &["tif", "tiff"]
        } else {
            &[format.extension()]
        };
        let mut dialog = rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(format!("{stem}.{}", format.extension()))
            .add_filter(format.name(), extensions);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        dialog.save_file()
    }

    /// Stops rendering an image and draws the 3D view as before.
    fn end_export(&mut self) -> Option<ExportJob> {
        let job = self.export.take()?;
        job.restore(&mut self.renderer);
        self.renderer.set_selection(self.selection.words());
        self.renderer.set_hovered(self.hovered);
        self.ui.export_progress = None;
        self.window.request_redraw();
        Some(job)
    }

    /// Renders the image for a slice of time; once it is complete, writes
    /// it to its file on another thread.
    fn step_export(&mut self) {
        let traced = self.export.as_ref().is_some_and(ExportJob::is_traced);
        // A path traced image waits for its scene.
        if traced && !self.sync_traced_scene() {
            return;
        }
        let Some(job) = &mut self.export else { return };
        let started = Instant::now();
        loop {
            let tracer = if traced { self.trace.tracer_mut() } else { None };
            let Progress::Working(done) =
                job.step(&self.device, &self.queue, &mut self.renderer, tracer)
            else {
                break;
            };
            self.ui.export_progress = Some(done);
            if started.elapsed() > EXPORT_SLICE {
                return;
            }
        }
        let Some(job) = self.end_export() else { return };
        let (path, options) = (job.path.clone(), job.options);
        let output = match job.into_output() {
            Ok(output) => output,
            Err(error) => {
                self.fail_dialog("Could not export the image", &format!("{error:#}"));
                return;
            }
        };
        self.ui.status.message = format!("Writing {}…", path.display());
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("mergen3d-image".into()).spawn(move || {
            let _ = sender.send(export::write_output(&output, &path, &options).map(|()| path));
        });
        match spawned {
            Ok(_) => self.export_write = Some(receiver),
            Err(error) => tracing::error!("could not start a worker thread: {error}"),
        }
    }

    /// Reports an image written to its file.
    fn poll_export_write(&mut self) {
        let Some(receiver) = &self.export_write else { return };
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("the writer stopped")),
        };
        self.export_write = None;
        match result {
            Ok(path) => {
                let message = format!("Saved image {}", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            Err(error) => self.fail_dialog("Could not write the image", &format!("{error:#}")),
        }
    }

    fn update_status(&mut self, started: Instant) {
        let status = &mut self.ui.status;
        if self.bench.is_some() || self.ui.continuous {
            if let Some(mean) = self.clock.mean_interval_ms() {
                status.frame_ms = mean;
                status.fps = 1000.0 / mean;
            }
        } else {
            status.fps = 0.0;
            status.frame_ms = started.elapsed().as_secs_f64() * 1e3;
        }
    }

    fn record_benchmark_frame(
        &mut self,
        interval_ms: f64,
        event_loop: &ActiveEventLoop,
    ) -> Result<()> {
        let Some(bench) = &mut self.bench else { return Ok(()) };
        if bench.warmup_left > 0 {
            bench.warmup_left -= 1;
            self.ui.status.message = format!("Benchmark: warming up ({} left)", bench.warmup_left);
            return Ok(());
        }
        bench.stats.push(interval_ms);
        self.ui.status.message =
            format!("Benchmark: frame {} / {}", bench.stats.len(), bench.frames);
        if bench.stats.len() < bench.frames as usize {
            return Ok(());
        }

        let bench = self.bench.take().expect("checked above");
        let [vw, vh] = self.ui.viewport_px;
        println!(
            "windowed {}x{} (3D view {vw}x{vh}), {} atoms, {:?}",
            self.config.width,
            self.config.height,
            group_thousands(self.scene.atom_count()),
            self.config.present_mode
        );
        if let Some(summary) = bench.stats.summary() {
            println!("  {summary}");
            tracing::info!("benchmark: {summary}");
        }
        if let Some(path) = &bench.screenshot {
            self.save_screenshot(path)?;
            println!("  screenshot: {}", path.display());
        }
        match bench.window_shot {
            // The next frame is captured, then the app exits.
            Some(path) => {
                self.capture = Some(path);
                self.window.request_redraw();
            }
            None => event_loop.exit(),
        }
        Ok(())
    }

    fn handle_action(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::OpenDialog => self.open_dialog(),
            Action::Open(path) => self.open(path),
            Action::OpenNebDialog => self.open_neb_dialog(),
            Action::OpenWithTypes(path, elements) => {
                self.read_options.lammps_types = elements;
                self.open(path);
            }
            Action::Playback(action) => self.playback_action(action),
            Action::SaveAsDialog => self.save_as_dialog(),
            Action::SaveVolumeDialog => self.save_volume_dialog(),
            Action::ShowStep(step) => self.show_step(step),
            Action::ExportCalculation(plot) => self.export_calculation(plot),
            Action::ShowMode(key) => self.show_mode(key),
            Action::CloseMode => self.close_mode(),
            Action::ModeSettingsChanged => self.mode_settings_changed(),
            Action::ModeArrowsChanged => self.mode_arrows_changed(),
            Action::BuildDemo(n) => {
                self.cancel_preview();
                let started = Instant::now();
                self.ui.modes = None;
                self.ui.calculation = None;
                self.scene = Scene::demo(n);
                self.overlay = None;
                self.history.clear();
                self.stop_playback();
                self.ui.phases.clear();
                self.show_scene();
                self.ui.status.message = format!(
                    "Built {} atoms in {:.0} ms",
                    group_thousands(self.scene.atom_count()),
                    started.elapsed().as_secs_f64() * 1e3
                );
            }
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::EditPreview(transform) => self.preview_edit(transform),
            Action::EditCommit => self.commit_preview(),
            Action::EditCancel => self.cancel_preview(),
            Action::EditTransform(transform) => self.transform_selection(transform),
            Action::DeleteAtoms => self.delete_selected(),
            Action::DuplicateAtoms => self.duplicate_selected(),
            Action::SetElement(element) => self.set_selected_element(element),
            Action::AddAtom { element, at } => self.add_atom(element, at),
            Action::SetCell { parameters, keep_fractional } => {
                self.set_cell(parameters, keep_fractional);
            }
            Action::SetSpaceGroup(symmetry) => self.set_space_group(symmetry),
            Action::ReduceToP1 => self.reduce_to_p1(),
            Action::SetDataRow { index, row } => self.set_data_row(index, row),
            Action::DeleteDataRow(index) => self.delete_data_row(index),
            Action::SetFixed(fixed) => self.set_fixed(fixed),
            Action::NewStructure(new) => self.new_structure(new),
            Action::ChangeCell { change, description, new_tab } => {
                self.change_cell(change, description, new_tab);
            }
            Action::ReduceCell { reduction, new_tab } => self.reduce_cell(reduction, new_tab),
            Action::StrainCell { lattice, description, new_tab } => {
                self.strain_cell(lattice, description, new_tab);
            }
            Action::PreviewDoping(doping) => self.preview_doping(doping),
            Action::ApplyDoping { doping, new_tab } => self.apply_doping(doping, new_tab),
            Action::SortAtoms => self.sort_atoms(),
            Action::MakeSlab { hkl, spec, new_tab } => self.make_slab(hkl, spec, new_tab),
            Action::MakeInterface { film, found, spec, new_tab } => {
                self.make_interface(&film, &found, spec, new_tab);
            }
            Action::Adsorb(site) => self.adsorb_at(site),
            Action::SelectBelow(height) => self.select_below(height),
            Action::StyleChanged => {
                // Phases carry their drawn radii and the first's style
                // decides which of its bonds are drawn.
                if self.overlay.is_some() {
                    if self.ui.style == self.merged_style {
                        self.upload_scene();
                    } else {
                        self.show_phases(true);
                    }
                }
                self.ui.update_scene_radius(&self.scene);
            }
            Action::StartExport => self.start_export(),
            Action::StartRender => self.start_render(),
            Action::OpenEnvironment => self.open_environment(),
            Action::StartVideo => self.start_video(),
            Action::CancelVideo => self.cancel_video(),
            Action::StartSaveTrajectory => self.start_save_trajectory(),
            Action::CancelExport => {
                if self.end_export().is_some() {
                    self.ui.status.message = "Image export cancelled".into();
                }
            }
            Action::ResetLayout => self.dock = ui::default_dock(),
            Action::ShowPanel(tab) => self.show_panel(tab),
            Action::Quit => event_loop.exit(),
            Action::Click(click) => {
                self.picks.push_click(click);
                self.window.request_redraw();
            }
            Action::BoxSelect { min, max, extend } => self.box_select(min, max, extend),
            Action::SelectAll => {
                let hidden = &self.hidden;
                self.selection.assign(|i| !hidden.contains(i));
                self.selection_changed();
            }
            Action::SelectNone => {
                self.ui.picks.clear();
                if !self.selection.is_empty() {
                    self.selection.clear();
                    self.selection_changed();
                }
            }
            Action::InvertSelection => {
                let (was, hidden) = (self.selection.clone(), &self.hidden);
                self.selection.assign(|i| !hidden.contains(i) && !was.contains(i));
                self.selection_changed();
            }
            Action::HideSelected => {
                for sphere in self.selection.iter() {
                    self.hidden.insert(sphere);
                }
                self.selection.clear();
                self.apply_hidden();
                self.selection_changed();
            }
            Action::ShowAll => {
                self.hidden.clear();
                self.apply_hidden();
            }
            Action::LabelsChanged => self.update_labels(),
            Action::PaletteChanged => {
                self.upload_scene();
                self.ui.update_scene_radius(&self.scene);
            }
            Action::Rebuild => self.rebuild(),
            Action::PolyhedraChanged => self.rebuild_polyhedra(),
            Action::PlanesChanged => self.upload_meshes(),
            Action::HydrogenBondsChanged => self.find_hydrogen_bonds(),
            Action::LinesChanged => self.upload_lines(),
            Action::EllipsoidsChanged => self.upload_scene(),
            Action::VectorsChanged => self.upload_arrows(),
            Action::IsosurfacesChanged => self.upload_isosurfaces(),
            Action::IsosurfaceField(field) => self.show_isosurface_field(field),
            Action::IsosurfaceColoring(source) => {
                self.ui.isosurfaces.coloring.source = source;
                self.fit_color_range();
                self.upload_isosurfaces();
            }
            Action::FitIsosurfaceColors => {
                self.fit_color_range();
                self.upload_isosurfaces();
            }
            Action::OpenColorVolume => self.color_volume_dialog(),
            Action::OpenOperandFile => self.operand_file_dialog(),
            Action::ComputeField => self.compute_field(),
            Action::RemoveDerivedField(index) => self.remove_derived_field(index),
            Action::Integrate => self.integrate(),
            Action::VolumeRenderChanged => self.upload_volume_render(),
            Action::VolumeRenderField(field) => {
                if let Some(volume) = self.first_scene().volume.clone() {
                    let show = self.ui.volume_render.show;
                    self.ui.volume_render =
                        VolumeRender { show, ..VolumeRender::for_field(&volume, field) };
                    self.upload_volume_render();
                }
            }
            Action::FitVolumeRender { all } => {
                if let Some(volume) = self.first_scene().volume.clone() {
                    let style = &mut self.ui.volume_render;
                    style.fit(&style.field.values(&volume), volume.quantity, all);
                    self.upload_volume_render();
                }
            }
            Action::SlicesChanged => self.upload_slices(),
            Action::SliceStylesChanged => self.restyle_slices(),
            Action::AddLatticeSlice(hkl) => {
                if let Some(region) = self.slice_region() {
                    // Through the middle of the boundary.
                    let middle: f64 = (0..3)
                        .map(|a| f64::from(hkl[a]) * 0.5 * (region.min[a] + region.max[a]))
                        .sum();
                    self.add_slice(SlicePlane::Lattice { hkl, offset: middle });
                }
            }
            Action::AddSliceThroughSelection => match self.selected_plane() {
                Some(plane) => self.add_slice(plane),
                None => {
                    self.ui.status.message =
                        "Select three atoms that do not lie on one line".to_owned();
                }
            },
            Action::SliceField(index, field) => {
                if let Some(slice) = self.ui.slices.get_mut(index) {
                    slice.field = field;
                    self.upload_slices();
                    let samples = self.ui.slice_samples.get(index).cloned().flatten();
                    if let (Some(slice), Some(samples)) = (self.ui.slices.get_mut(index), samples) {
                        slice.fit(&samples);
                        self.restyle_slices();
                    }
                }
            }
            Action::ExportMapImage => self.export_map(false),
            Action::ExportMapData => self.export_map(true),
            Action::ShowDiffraction(view) => self.show_diffraction(view),
            Action::OpenMeasuredPattern => self.open_measured_pattern(),
            Action::ExportDiffraction(kind) => self.export_diffraction(kind),
            Action::ShowAnalysis(view) => self.show_analysis(view),
            Action::ExportAnalysis(kind) => self.export_analysis(kind),
            Action::OpenSurfaceEnergies => self.open_surface_energies(),
            Action::ShowMap => self.show_panel(Tab::Map),
            Action::DefaultIsosurfaceLevel => {
                if let Some(volume) = self.first_scene().volume.clone() {
                    self.ui.isosurfaces.default_levels(&volume);
                    if let Some(info) = &self.ui.volume {
                        for level in &mut self.ui.isosurfaces.levels {
                            level.level = info.range.clamp(level.level);
                        }
                    }
                    self.upload_isosurfaces();
                }
            }
            Action::MeasurementsChanged => self.upload_measurements(),
            Action::SelectBy(by) => self.select_by(by),
            Action::LassoSelect { points, extend } => {
                self.select_on_screen(|x, y| inside_polygon(&points, x, y), extend);
            }
            Action::SetVectors(vector) => self.set_vectors(Some(vector), false),
            Action::ClearVectors { all } => self.set_vectors(None, all),
            Action::SwitchDocument(index) => self.switch_document(index),
            Action::CloseDocument(index) => self.close_document(index),
            Action::SelectAtoms { atoms, extend } => self.select_atoms(&atoms, extend),
            Action::ToggleAtom(atom) => self.toggle_atom(atom),
            Action::CenterOnAtom(atom) => self.center_on_atom(atom),
            Action::AddPhaseDialog => self.add_phase_dialog(),
            Action::SaveProject => match self.ui.project_path.clone() {
                Some(path) => self.save_project(path),
                None => self.save_project_dialog(),
            },
            Action::SaveProjectAs => self.save_project_dialog(),
            Action::RemovePhase(index) => self.remove_phase(index),
            Action::PhasesChanged => self.phases_changed(),
        }
    }

    /// Asks for a structure file to draw over the shown one.
    fn add_phase_dialog(&mut self) {
        let all = structure_patterns();
        let mut dialog = rfd::FileDialog::new()
            .set_title("Add phase")
            .add_filter("Structure files", &all)
            .add_filter("All files", &["*"]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else { return };
        let name = path
            .file_name()
            .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
        let generation = self.generation;
        tracing::info!("adding the phase {}", path.display());
        self.start_job(format!("Opening {name}…"), move || JobResult::PhaseOpened {
            scene: Scene::open(&path).map(Box::new),
            generation,
        });
    }

    /// Draws `scene` over the shown structure, placed by `placement`, in
    /// `style` (by default the first phase's).
    fn push_phase(&mut self, scene: Scene, placement: Placement, style: Option<AtomStyle>) {
        self.cancel_preview();
        self.detach_trajectory("phases draw still structures");
        let mut overlay = self.overlay.take().unwrap_or_else(|| Overlay {
            first: std::mem::replace(&mut self.scene, Scene::empty()),
            first_visible: true,
            phases: Vec::new(),
        });
        let style = style.unwrap_or(self.ui.style);
        let settings = PhaseSettings { style, placement, ..PhaseSettings::default() };
        overlay.phases.push(Phase { scene, settings });
        self.overlay = Some(overlay);
        self.show_phases(false);
        self.ui.show_phase_list();
    }

    /// Stops drawing phase `index` (1 is the first over the first
    /// structure); without phases left, the first structure is shown alone.
    fn remove_phase(&mut self, index: usize) {
        self.cancel_preview();
        let Some(overlay) = &mut self.overlay else { return };
        if index == 0 || index > overlay.phases.len() {
            return;
        }
        // The atoms of the phases after it are numbered anew: what refers
        // to them goes.
        if let Some(layer) = self.scene.phase_layout().and_then(|l| l.layers.get(index)) {
            let start = layer.atoms.start;
            self.ui.measurements.retain(|m| m.atoms.iter().all(|a| a.atom < start));
            self.ui.manual_vectors.retain(|&atom, _| atom < start);
        }
        let removed = overlay.phases.remove(index - 1);
        if overlay.phases.is_empty() {
            let overlay = self.overlay.take().expect("an overlay");
            self.scene = overlay.first;
        }
        self.show_phases(false);
        self.ui.status.message = format!("Removed the phase {}", removed.scene.info.name);
    }

    /// Takes the phases' settings the UI changed: shows them again, or
    /// rebuilds a phase whose boundary changed.
    fn phases_changed(&mut self) {
        self.cancel_preview();
        let Some(overlay) = &mut self.overlay else { return };
        let (mut changed, mut keep) = (false, true);
        if overlay.first_visible != self.ui.first_phase_visible {
            overlay.first_visible = self.ui.first_phase_visible;
            (changed, keep) = (true, false);
        }
        let mut rebuild = None;
        for (k, (phase, row)) in overlay.phases.iter_mut().zip(&self.ui.phases).enumerate() {
            if phase.settings != row.settings {
                keep &= phase.settings.visible == row.settings.visible;
                phase.settings = row.settings;
                changed = true;
            }
            if phase.scene.options != row.options {
                rebuild = Some((k + 1, row.options));
            }
        }
        if changed {
            self.show_phases(keep);
        }
        let Some((phase, options)) = rebuild else { return };
        let Some(scene) = self.overlay.as_ref().and_then(|o| o.phases.get(phase - 1)) else {
            return;
        };
        let (structure, bonds) = (scene.scene.structure.clone(), scene.scene.bonds.clone());
        let bond_settings = scene.scene.bond_settings.clone();
        let generation = self.generation;
        self.start_job("Building the phase…".into(), move || {
            let built = scene::build(&structure, Some(bonds), bond_settings, options);
            JobResult::PhaseRebuilt { built: Box::new(built), phase, generation }
        });
    }

    /// Shows the phases again after they changed (or the first structure
    /// alone if none is left). Selection and hidden atoms stay if `keep`
    /// (the spheres kept their numbers) and the view stays.
    fn show_phases(&mut self, keep: bool) {
        self.cancel_preview();
        let started = Instant::now();
        if let Some(overlay) = &self.overlay {
            self.scene = overlay.merged(self.ui.style);
            self.merged_style = self.ui.style;
            self.ui.phases = overlay.rows();
            self.ui.first_phase_visible = overlay.first_visible;
        } else {
            self.ui.phases.clear();
            self.ui.first_phase_visible = true;
        }
        self.measure_again();
        self.ui.scene_rebuilt(&self.scene);
        self.ui
            .atoms
            .set_structure(self.scene.structure.clone(), self.scene.wyckoff_letters().to_vec());
        self.ui.status.atoms = self.scene.atom_count();
        self.update_title();
        if keep && self.selection.capacity() == self.scene.sphere_count() {
            self.upload_scene();
        } else {
            self.reset_spheres();
        }
        self.selection_changed();
        tracing::info!(
            "drew {} phases in {:.0} ms",
            self.ui.phases.len() + 1,
            started.elapsed().as_secs_f64() * 1e3
        );
    }

    /// Measures the kept measurements again (their atoms moved, or they
    /// were read from a project).
    fn measure_again(&mut self) {
        let scene = &self.scene;
        for m in &mut self.ui.measurements {
            if let Some(points) = m.points(|a| scene.image_position(a.atom, a.image)) {
                m.value = m.kind.value(&points);
            }
        }
    }

    /// Shows what a project adds to its first scene, which the shown tab
    /// has just opened: its phases and view.
    fn finish_project(&mut self, rest: OpenedRest, path: PathBuf) {
        let OpenedRest {
            first_visible,
            phases,
            view,
            color_volume,
            operand_files,
            derived,
            calculation: _,
            trajectory: _,
            modes: _,
            mut notes,
        } = rest;
        if !phases.is_empty() {
            self.overlay = Some(Overlay {
                first: std::mem::replace(&mut self.scene, Scene::empty()),
                first_visible,
                phases,
            });
        }
        // Fields made by formulas first, so the view can show them.
        if let Some(shown) = self.first_scene().volume.clone()
            && !(derived.is_empty() && operand_files.is_empty())
        {
            let (volume, made, failed) = arithmetic::rebuild(&shown, &operand_files, &derived);
            notes.extend(failed);
            self.first_scene_mut().volume = Some(volume);
            self.ui.arithmetic.files = operand_files;
            self.ui.arithmetic.derived = made;
            self.refresh_volume_info();
        }
        let atoms = self.overlay.as_ref().map_or(self.scene.atom_count(), |o| {
            o.first.atom_count() + o.phases.iter().map(|p| p.scene.atom_count()).sum::<usize>()
        });
        self.ui.color_volume = color_volume;
        self.ui.apply_project_view(&view, atoms, &mut notes);
        self.refresh_volume_info();
        self.ui.project_path = Some(path);
        if self.overlay.is_some() {
            self.show_phases(false);
            self.ui.show_phase_list();
        } else {
            self.measure_again();
            self.ui.update_scene_radius(&self.scene);
            self.upload_scene();
            self.update_title();
        }
        self.upload_isosurfaces();
        self.upload_slices();
        self.upload_volume_render();
        for note in &notes {
            tracing::warn!("{note}");
        }
        if !notes.is_empty() {
            self.ui.error = Some(("Parts of the project were left out".into(), notes.join("\n")));
        }
    }

    /// Recomputes what the Isosurfaces window shows about the field drawn.
    fn refresh_volume_info(&mut self) {
        let scene = self.first_scene();
        let (Some(volume), lattice) = (scene.volume.clone(), scene.structure.lattice) else {
            return;
        };
        let stored = self.ui.volume.as_ref().and_then(|v| v.stored);
        let values = self.ui.isosurfaces.field.values(&volume);
        let info = isosurfaces::info(&volume, lattice.as_ref(), &values);
        self.ui.volume = Some(VolumeInfo { stored, ..info });
    }

    /// The shown tab as a project.
    fn project(&self) -> Project {
        let phases = match &self.overlay {
            Some(overlay) => {
                let first =
                    PhaseSettings { visible: overlay.first_visible, ..PhaseSettings::default() };
                std::iter::once(ProjectPhase::of(&overlay.first, first))
                    .chain(overlay.phases.iter().map(|p| ProjectPhase::of(&p.scene, p.settings)))
                    .collect()
            }
            None => vec![ProjectPhase::of(&self.scene, PhaseSettings::default())],
        };
        // A mode is kept as the modes of its file, made again on opening.
        let mode = self.playback.as_ref().filter(|p| p.trajectory.format == TrajectoryFormat::Mode);
        let trajectory =
            self.playback.as_ref().filter(|p| p.trajectory.format != TrajectoryFormat::Mode).map(
                |playback| project::ProjectTrajectory {
                    path: absolute(&playback.trajectory.path),
                    frame: playback.shown.frame,
                    settings: playback.settings.clone(),
                },
            );
        let modes = self.ui.modes.as_ref().map(|panel| project::ProjectModes {
            path: absolute(&panel.phonons.path),
            selected_q: panel.selected_q,
            shown: panel.shown.filter(|_| mode.is_some()),
            settings: panel.settings.clone(),
            frame: mode.map_or(0, |p| p.shown.frame),
            playback: mode.map(|p| p.settings.clone()),
        });
        let calculation = self.ui.calculation.as_ref().map(|panel| project::ProjectCalculation {
            path: absolute(&panel.calculation.path),
            step: self.step_shown().unwrap_or(panel.step),
            plotted: panel.plotted.clone(),
        });
        Project {
            phases,
            view: self.ui.project_view(),
            color_volume: self.ui.color_volume.clone(),
            operand_files: self.ui.arithmetic.files.clone(),
            derived: self.ui.arithmetic.derived.clone(),
            calculation,
            trajectory,
            modes,
        }
    }

    /// Asks where to save the shown tab as a project, then saves it.
    fn save_project_dialog(&mut self) {
        let stem = match &self.ui.project_path {
            Some(path) => path.file_stem().map(|s| s.to_string_lossy().into_owned()),
            None => self
                .scene
                .path
                .as_deref()
                .and_then(|p| Path::new(p.file_stem()?).file_stem())
                .map(|s| s.to_string_lossy().into_owned()),
        }
        .unwrap_or_else(|| self.scene.info.name.clone());
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save project")
            .set_file_name(format!("{stem}.{}", project::EXTENSION))
            .add_filter("MERGEN3D project", &[project::EXTENSION]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else { return };
        if !project::is_project(&path) {
            path.as_mut_os_string().push(format!(".{}", project::EXTENSION));
        }
        self.save_project(path);
    }

    /// Saves the shown tab as the project `path`, in the background.
    fn save_project(&mut self, path: PathBuf) {
        let project = self.project();
        tracing::info!("saving the project {}", path.display());
        self.start_job(format!("Saving {}…", file_name(&path)), move || {
            JobResult::ProjectSaved(project::write(&path, &project).map(|notes| (path, notes)))
        });
    }

    /// Why tabs cannot be switched or closed now, if they cannot.
    fn documents_locked(&self) -> Option<String> {
        if self.export.is_some() {
            Some("An image is being rendered".to_owned())
        } else if self.video.is_some() {
            Some("A video is being made".to_owned())
        } else if self.trajectory_saving.is_some() {
            Some("A trajectory is being saved".to_owned())
        } else {
            self.ui.busy.as_ref().map(|job| format!("Wait for: {job}"))
        }
    }

    /// Opens `scene` in a new tab after the shown one, looking as new
    /// structures do.
    fn open_document(&mut self, scene: Scene) {
        self.open_tab(scene, self.ui.settings.copy_look);
    }

    /// Opens `scene` in a new tab after the shown one, which keeps its
    /// state; the new tab looks like it if `alike`, else as new structures
    /// do.
    fn open_tab(&mut self, scene: Scene, alike: bool) {
        self.cancel_preview();
        // The empty start gives its tab to the first structure.
        if self.scene.info.blank {
            self.ui.clear_animation();
            self.camera_place = None;
            self.scene = scene;
            self.overlay = None;
            self.history.clear();
            self.stop_playback();
            self.ui.phases.clear();
            self.ui.first_phase_visible = true;
            self.ui.modes = None;
            self.ui.calculation = None;
            self.show_scene();
            return;
        }
        if let Some(playback) = &mut self.playback {
            playback.pause();
        }
        let shown = Document {
            scene: std::mem::replace(&mut self.scene, scene),
            overlay: self.overlay.take(),
            selection: std::mem::take(&mut self.selection),
            hidden: std::mem::take(&mut self.hidden),
            view: self.ui.view(),
            history: std::mem::take(&mut self.history),
            playback: self.playback.take(),
        };
        self.ui.timeline = None;
        self.ui.clear_animation();
        self.ui.modes = None;
        self.ui.calculation = None;
        self.camera_place = None;
        self.documents[self.active] = Some(shown);
        self.active += 1;
        self.documents.insert(self.active, None);
        self.ui.phases.clear();
        self.ui.first_phase_visible = true;
        if !alike {
            self.ui.start_fresh();
        }
        self.show_scene();
    }

    /// Shows the structure of tab `index`; the shown one goes back to its
    /// tab with its view, selection and hidden atoms.
    fn switch_document(&mut self, index: usize) {
        if index == self.active || self.documents_locked().is_some() {
            return;
        }
        self.cancel_preview();
        let Some(mut document) = self.documents.get_mut(index).and_then(Option::take) else {
            return;
        };
        std::mem::swap(&mut self.scene, &mut document.scene);
        std::mem::swap(&mut self.overlay, &mut document.overlay);
        std::mem::swap(&mut self.selection, &mut document.selection);
        std::mem::swap(&mut self.hidden, &mut document.hidden);
        std::mem::swap(&mut self.history, &mut document.history);
        std::mem::swap(&mut self.playback, &mut document.playback);
        if let Some(playback) = &mut document.playback {
            playback.pause();
        }
        self.ui.timeline = None;
        self.ui.swap_view(&mut document.view);
        self.sync_timeline();
        // The camera follows the keys from the frame this tab shows.
        self.camera_place = self.ui.timeline.as_ref().map(Timeline::place);
        self.documents[self.active] = Some(document);
        self.active = index;
        // Rebuilds started for the other scene no longer apply.
        self.generation += 1;
        let started = Instant::now();
        self.hovered = Picked::Nothing;
        self.picks.clear();
        self.ui.status.atoms = self.scene.atom_count();
        self.ui.status.hidden = self.hidden.count();
        // The style may have changed since this tab's phases were merged.
        if self.overlay.is_some() && self.ui.style != self.merged_style {
            self.show_phases(true);
        } else {
            self.upload_scene();
            self.upload_lines();
        }
        self.upload_isosurfaces();
        self.upload_slices();
        self.upload_volume_render();
        self.selection_changed();
        self.update_title();
        self.ui.status.message = format!(
            "Showing {} ({} atoms, uploaded in {:.0} ms)",
            self.scene.info.name,
            group_thousands(self.scene.atom_count()),
            started.elapsed().as_secs_f64() * 1e3
        );
    }

    /// Closes tab `index`; closing the shown one shows its neighbor. The
    /// last tab stays.
    fn close_document(&mut self, index: usize) {
        if self.documents.len() < 2 || index >= self.documents.len() {
            return;
        }
        if index == self.active {
            if self.documents_locked().is_some() {
                return;
            }
            let neighbor = if index + 1 < self.documents.len() { index + 1 } else { index - 1 };
            self.switch_document(neighbor);
        }
        let closed = self.documents.remove(index);
        if index < self.active {
            self.active -= 1;
        }
        if let Some(document) = closed {
            tracing::info!("closed {}", document.scene.info.name);
        }
    }

    /// The document strip's tabs, from the shown scene and the others.
    fn document_tabs(&self) -> Vec<DocumentTab> {
        self.documents
            .iter()
            .map(|document| {
                let (info, project) = match document {
                    Some(d) => (&d.scene.info, d.view.project_path()),
                    None => (&self.scene.info, self.ui.project_path.as_deref()),
                };
                // A project's tab is named after it.
                match project {
                    Some(path) => DocumentTab {
                        name: file_name(path),
                        meta: info.meta.clone(),
                        tooltip: format!("{}\n{}", path.display(), info.tooltip),
                    },
                    None => DocumentTab {
                        name: info.name.clone(),
                        meta: info.meta.clone(),
                        tooltip: info.tooltip.clone(),
                    },
                }
            })
            .collect()
    }

    /// Selects the drawn spheres of `atoms`, picked in the Atoms table,
    /// adding to the selection if `extend`.
    fn select_atoms(&mut self, atoms: &[u32], extend: bool) {
        let mut wanted = SphereSet::new(self.scene.atom_count());
        for &atom in atoms {
            wanted.insert(atom);
        }
        let display = &self.scene.display;
        let hidden = &self.hidden;
        let before = extend.then(|| self.selection.clone());
        self.selection.assign(|i| {
            before.as_ref().is_some_and(|b| b.contains(i))
                || !hidden.contains(i)
                    && sphere_atoms(display, i).iter().any(|&a| wanted.contains(a))
        });
        self.table_selecting = true;
        self.selection_changed();
        self.table_selecting = false;
    }

    /// Selects the drawn spheres of an atom, or deselects them if any is
    /// selected.
    fn toggle_atom(&mut self, atom: u32) {
        let display = &self.scene.display;
        let spheres: Vec<u32> = (0..display.spheres.len() as u32)
            .filter(|&i| sphere_atoms(display, i).contains(&atom))
            .collect();
        let selected = spheres.iter().any(|&i| self.selection.contains(i));
        for i in spheres {
            if selected {
                self.selection.remove(i);
            } else if !self.hidden.contains(i) {
                self.selection.insert(i);
            }
        }
        self.table_selecting = true;
        self.selection_changed();
        self.table_selecting = false;
    }

    /// Turns the view about an atom: its sphere inside the cell if drawn,
    /// else any of its images, else its stored position.
    fn center_on_atom(&mut self, atom: u32) {
        let display = &self.scene.display;
        let mut drawn = (0..display.spheres.len() as u32)
            .filter(|&i| sphere_atoms(display, i).contains(&atom))
            .map(|i| &display.spheres[i as usize]);
        let first = drawn.next();
        let inside = first.filter(|s| s.inside).or_else(|| drawn.find(|s| s.inside)).or(first);
        let point = match inside {
            Some(sphere) => sphere.position,
            None => match self.scene.structure.atoms.positions().get(atom as usize) {
                Some(&p) => p,
                None => return,
            },
        };
        self.ui.center_on(point.as_vec3());
        self.window.request_redraw();
    }

    /// Adds a clicked atom to the measurement under way; the last one it
    /// takes completes it. A click on empty space starts over.
    fn measure_pick(&mut self, kind: MeasureKind, picked: Picked) {
        let Picked::Sphere(sphere) = picked else {
            if picked == Picked::Nothing && !self.ui.picks.is_empty() {
                self.ui.picks.clear();
                self.selection.clear();
                self.selection_changed();
            }
            return;
        };
        if self.ui.picks.contains(&sphere) || sphere as usize >= self.scene.sphere_count() {
            return;
        }
        self.ui.picks.push(sphere);
        self.selection.clear();
        for &s in &self.ui.picks {
            self.selection.insert(s);
        }
        if self.ui.picks.len() == kind.atoms() {
            let picks = std::mem::take(&mut self.ui.picks);
            let scene = &self.scene;
            let label = |s| scene.sphere_label(s);
            let position = |a: AtomImage| scene.image_position(a.atom, a.image);
            if let Some(m) = Measurement::new(kind, &picks, position, &scene.display, label) {
                let message = format!("{} {}: {}", kind.name(), m.label, m.text());
                tracing::info!("{message}");
                self.ui.status.message = message;
                self.ui.measurements.push(m);
                self.ui.show_measurements = true;
                self.upload_measurements();
            }
        }
        self.selection_changed();
    }

    /// Uploads the measurements' lines and values.
    fn upload_measurements(&mut self) {
        self.upload_lines();
        self.upload_measure_labels();
    }

    /// Writes each measured value in the view.
    fn upload_measure_labels(&mut self) {
        let scene = &self.scene;
        let labels: Vec<(Vec3, String)> = if self.ui.show_measurements {
            let drawn = measure::drawn(&self.ui.measurements, &self.scene.display);
            self.ui
                .measurements
                .iter()
                .zip(drawn)
                .filter(|(_, d)| *d)
                .filter_map(|(m, _)| {
                    let points = m.points(|a| scene.image_position(a.atom, a.image))?;
                    Some((measure::anchor(m.kind, &points).as_vec3(), m.text()))
                })
                .collect()
        } else {
            Vec::new()
        };
        let labels = labels.iter().map(|(p, text)| (*p, text.as_str()));
        self.renderer.set_point_labels(&self.device, &self.queue, labels);
        self.window.request_redraw();
    }

    /// Selects the drawn atoms that match `by`.
    fn select_by(&mut self, by: SelectBy) {
        let scene = &self.scene;
        let atoms = &scene.structure.atoms;
        let spheres = &scene.display.spheres;
        let classes: std::collections::HashSet<u32> = match by {
            SelectBy::Equivalent => self
                .selection
                .iter()
                .map(|i| scene.equivalence_class(spheres[i as usize].atom))
                .collect(),
            _ => std::collections::HashSet::new(),
        };
        let matches = |atom: u32| match by {
            SelectBy::Element(element) => atoms.elements()[atom as usize] == element,
            SelectBy::Site(site) => atoms.sites()[atom as usize] == site,
            SelectBy::Wyckoff(letter) => scene.wyckoff_letter(atom) == Some(letter),
            SelectBy::Equivalent => classes.contains(&scene.equivalence_class(atom)),
        };
        let display = &scene.display;
        let hidden = &self.hidden;
        self.selection.assign(|i| {
            let atom = spheres[i as usize].atom;
            let members = display.mixed_members(atom).unwrap_or(std::slice::from_ref(&atom));
            !hidden.contains(i) && members.iter().any(|&a| matches(a))
        });
        // Images of one atom across the boundary are spheres of their own.
        let count = self.selection.count();
        let distinct: std::collections::HashSet<u32> =
            self.selection.iter().map(|i| spheres[i as usize].atom).collect();
        self.ui.status.message = if distinct.len() == count {
            format!("Selected {} atoms", group_thousands(count))
        } else {
            format!(
                "Selected {} spheres ({} atoms)",
                group_thousands(count),
                group_thousands(distinct.len())
            )
        };
        self.selection_changed();
    }

    /// Draws the vectors `--vectors` names, if the structure has them.
    fn show_vectors_from_cli(&mut self, source: &str, scale: Option<f64>) {
        let found = self.ui.built_vector_source(source);
        let Some(found) = found else {
            tracing::warn!("--vectors: the structure has no per-atom vectors named {source:?}");
            return;
        };
        let mut style = VectorStyle::for_source(source, found.longest);
        if let Some(scale) = scale {
            style.scale = scale;
        }
        self.ui.vectors = style;
        self.upload_arrows();
    }

    /// Sets `vector` by hand on the selected atoms (every image of them),
    /// or clears the vectors set by hand there, or everywhere if `all`.
    fn set_vectors(&mut self, vector: Option<DVec3>, all: bool) {
        let spheres = &self.scene.display.spheres;
        let atoms: Vec<u32> =
            self.selection.iter().filter_map(|i| Some(spheres.get(i as usize)?.atom)).collect();
        let manual = &mut self.ui.manual_vectors;
        match vector {
            Some(vector) => {
                for &atom in &atoms {
                    manual.insert(atom, vector);
                }
                let count = manual.len();
                self.ui.status.message = format!(
                    "Set a vector on {} atoms ({} in all)",
                    group_thousands(atoms.len()),
                    group_thousands(count)
                );
                // Vectors set by hand are shown at once.
                if self.ui.vectors.source != vectors::MANUAL || !self.ui.vectors.show {
                    let longest = manual.values().map(|v| v.length()).fold(0.0, f64::max);
                    self.ui.vectors = VectorStyle::for_source(vectors::MANUAL, longest);
                }
            }
            None if all => manual.clear(),
            None => {
                for atom in &atoms {
                    manual.remove(atom);
                }
            }
        }
        self.upload_arrows();
    }

    /// Builds the arrows of the chosen vectors and uploads them.
    fn upload_arrows(&mut self) {
        let style = &self.ui.vectors;
        let structure = &self.scene.structure;
        let found = vectors::vectors(structure, &style.source, &self.ui.manual_vectors);
        let mesh = match found {
            Some(found) if style.show => {
                let hidden = &self.hidden;
                vectors::build_arrows(&self.scene.display, &found, style, |i| hidden.contains(i))
            }
            _ => ArrowMesh::default(),
        };
        self.renderer.set_arrows(&self.device, &self.queue, &mesh.arrows);
        self.ui.vectors_drawn = mesh.arrows.len();
        self.arrows = mesh;
        if let Picked::Arrow(_) = self.hovered {
            self.set_hovered(Picked::Nothing);
        }
        self.ui.status.gpu_mb = self.renderer.gpu_bytes() as f64 / 1e6;
        self.window.request_redraw();
    }

    /// The vector drawn on a sphere, if vectors are shown.
    fn sphere_vector(&self, sphere: u32) -> Option<DVec3> {
        let style = &self.ui.vectors;
        if !style.show {
            return None;
        }
        let atom = self.scene.display.spheres.get(sphere as usize)?.atom;
        let found = vectors::vectors(&self.scene.structure, &style.source, &self.ui.manual_vectors);
        found?.get(atom).filter(|v| *v != DVec3::ZERO)
    }

    fn upload_scene(&mut self) {
        let started = Instant::now();
        self.cell_background = self.ui.background;
        let mut gpu = self.scene.gpu_scene(cell_color(self.cell_background), &self.ui.palette);
        self.scene.apply_phase_radii(&mut gpu, self.ui.style, self.ui.radius_scale);
        self.ui.flat_ellipsoids = 0;
        if self.ui.ellipsoids.show && self.scene.has_displacements() {
            let k = probability_scale(f64::from(self.ui.ellipsoids.probability));
            self.ui.flat_ellipsoids = self.scene.apply_ellipsoids(&mut gpu, k);
            if self.ui.flat_ellipsoids > 0 {
                tracing::warn!(
                    "{} atoms are drawn as spheres: their U is not positive definite",
                    self.ui.flat_ellipsoids
                );
            }
        }
        for sphere in self.hidden.iter() {
            if let Some(s) = gpu.spheres.get_mut(sphere as usize) {
                *s = s.hidden(true);
            }
        }
        self.renderer.set_scene(&self.device, &self.queue, &gpu.geometry());
        self.renderer.set_selection(self.selection.words());
        self.renderer.set_hovered(self.hovered);
        self.ui.status.gpu_mb = self.renderer.gpu_bytes() as f64 / 1e6;
        tracing::info!(
            "uploaded {} spheres and {} bonds ({:.1} MB) in {:.0} ms",
            group_thousands(gpu.spheres.len()),
            group_thousands(gpu.bonds.len()),
            self.ui.status.gpu_mb,
            started.elapsed().as_secs_f64() * 1e3
        );
        self.gpu = gpu;
        self.rebuild_polyhedra();
        self.find_hydrogen_bonds();
        self.upload_measure_labels();
        self.upload_arrows();
        self.update_labels();
    }

    /// The first phase's scene: the structure itself if alone. Its
    /// volumetric data is drawn, and edits change it.
    fn first_scene(&self) -> &Scene {
        self.overlay.as_ref().map_or(&self.scene, |o| &o.first)
    }

    /// Computes the isosurfaces the UI asks for, first giving the GPU the
    /// grid of the field shown if it does not hold it yet.
    fn upload_isosurfaces(&mut self) {
        let volume = self.first_scene().volume.clone();
        let Some(volume) = volume.filter(|_| self.ui.volume.is_some()) else {
            if self.uploaded_volume.take().is_some() {
                self.renderer.set_volume(&self.device, &self.queue, None);
            }
            self.uploaded_color = None;
            self.ui.isosurface_triangles = 0;
            return;
        };
        let field = self.ui.isosurfaces.field;
        let wanted =
            self.ui.isosurfaces.show && self.ui.isosurfaces.levels.iter().any(|l| l.visible);
        let held =
            matches!(&self.uploaded_volume, Some((v, f)) if Arc::ptr_eq(v, &volume) && *f == field);
        if wanted && !held {
            let started = Instant::now();
            let (fit, dims) = isosurfaces::upload_volume(
                &mut self.renderer,
                &self.device,
                &self.queue,
                &volume,
                field,
            );
            self.uploaded_volume = Some((volume.clone(), field));
            // A new grid drops the one colors come from.
            self.uploaded_color = None;
            if let Some(info) = &mut self.ui.volume {
                info.stored = Some((fit, dims));
            }
            let [x, y, z] = dims;
            tracing::info!(
                "gave the GPU a {x}×{y}×{z} grid ({}{}) in {:.0} ms",
                if fit.half { "16-bit" } else { "32-bit" },
                if fit.factor > 1 {
                    format!(", every {}. point", fit.factor)
                } else {
                    String::new()
                },
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        self.upload_color_grid(wanted);
        let started = Instant::now();
        let specs = match (&self.ui.volume, wanted) {
            (Some(info), true) => {
                let dims = info.stored.map_or(volume.dims, |(_, d)| d);
                let grid = isosurfaces::grid_of(&volume, dims);
                let boundary = self.first_scene().options.boundary;
                isosurfaces::specs(&grid, &self.ui.isosurfaces, info, &boundary)
            }
            _ => Vec::new(),
        };
        let counts = self.renderer.set_isosurfaces(&self.device, &self.queue, &specs);
        self.ui.isosurface_triangles = counts.iter().map(|&c| u64::from(c)).sum();
        if !specs.is_empty() {
            tracing::debug!(
                "{} isosurfaces, {} triangles, in {:.1} ms",
                specs.len(),
                group_thousands(self.ui.isosurface_triangles as usize),
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        self.ui.status.gpu_mb = self.renderer.gpu_bytes() as f64 / 1e6;
        self.window.request_redraw();
    }

    /// Gives the GPU the grid volume rendering draws if it does not hold it
    /// yet (another field or scale), then the style; refreshes the transfer
    /// function editor's histogram.
    fn upload_volume_render(&mut self) {
        let volume = self.first_scene().volume.clone();
        let Some(volume) = volume.filter(|_| self.ui.volume.is_some()) else {
            if self.uploaded_render.take().is_some() {
                self.renderer.set_volume_rendering(&self.device, &self.queue, None);
            }
            self.renderer.set_volume_render_style(&self.queue, None);
            self.ui.volume_render_grid = None;
            self.render_samples = None;
            self.ui.volume_histogram.clear();
            return;
        };
        let style = self.ui.volume_render.clone();
        let sampled = matches!(&self.render_samples, Some((v, f, _)) if Arc::ptr_eq(v, &volume) && *f == style.field);
        if !sampled {
            let values = style.field.values(&volume);
            let stride = values.len().div_ceil(1_000_000).max(1);
            let samples = values.iter().step_by(stride).copied().collect();
            self.render_samples = Some((volume.clone(), style.field, samples));
        }
        if let Some((_, _, samples)) = &self.render_samples {
            self.ui.volume_histogram = volume_render::histogram(samples, &style);
        }
        if !style.show {
            // The grid stays, to show it again at once.
            self.renderer.set_volume_render_style(&self.queue, None);
            self.window.request_redraw();
            return;
        }
        let held = matches!(&self.uploaded_render, Some((v, f, log))
            if Arc::ptr_eq(v, &volume) && *f == style.field && *log == style.logarithmic);
        if !held {
            let started = Instant::now();
            let (fit, dims) = volume_render::upload_grid(
                &mut self.renderer,
                &self.device,
                &self.queue,
                &volume,
                style.field,
                style.logarithmic,
            );
            self.uploaded_render = Some((volume.clone(), style.field, style.logarithmic));
            self.ui.volume_render_grid = self.renderer.has_volume_rendering().then_some(dims);
            let [x, y, z] = dims;
            tracing::info!(
                "gave the GPU a {x}×{y}×{z} grid for volume rendering{} in {:.0} ms",
                if fit.factor > 1 {
                    format!(" (every {}. point)", fit.factor)
                } else {
                    String::new()
                },
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        let tiles = self.ui.volume.as_ref().is_some_and(|i| i.tiles);
        let draw = style.draw_style(&volume, &self.first_scene().options.boundary, tiles);
        self.renderer.set_volume_render_style(&self.queue, Some(&draw));
        self.ui.status.gpu_mb = self.renderer.gpu_bytes() as f64 / 1e6;
        self.window.request_redraw();
    }

    /// Where slices are cut: the boundary of the structure the volume
    /// belongs to (its grid's box without a cell).
    fn slice_region(&self) -> Option<Region> {
        let scene = self.first_scene();
        let volume = scene.volume.as_ref()?;
        Region::new(volume, scene.structure.lattice.as_ref(), &scene.options.boundary)
    }

    /// Samples the slices whose plane, field or boundary changed, then
    /// draws the visible ones.
    fn upload_slices(&mut self) {
        let volume = self.first_scene().volume.clone();
        let (Some(volume), Some(region)) = (volume, self.slice_region()) else {
            self.ui.slice_samples.clear();
            self.draw_slices();
            return;
        };
        let started = Instant::now();
        let ui = &mut self.ui;
        ui.slice_samples.resize(ui.slices.len(), None);
        let mut sampled = 0;
        for (slice, samples) in ui.slices.iter().zip(&mut ui.slice_samples) {
            let fresh = samples
                .as_ref()
                .is_some_and(|s| s.is_of(&volume, slice.field, &region, &slice.plane));
            if !fresh {
                *samples =
                    SliceSamples::new(&volume, slice.field, &region, &slice.plane).map(Arc::new);
                sampled += 1;
            }
        }
        if sampled > 0 {
            tracing::debug!(
                "sampled {sampled} slices in {:.1} ms",
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        self.draw_slices();
    }

    /// Gives the renderer the visible slices that meet the boundary.
    fn draw_slices(&mut self) {
        let ui = &self.ui;
        let drawn: Vec<(usize, &SliceSamples)> = ui
            .slices
            .iter()
            .zip(&ui.slice_samples)
            .enumerate()
            .filter(|(_, (slice, _))| slice.visible)
            .filter_map(|(i, (_, samples))| Some((i, samples.as_deref()?)))
            .collect();
        let corners: Vec<Vec<glam::Vec3>> = drawn
            .iter()
            .map(|(_, s)| s.cut.corners.iter().map(|p| p.as_vec3()).collect())
            .collect();
        let mut specs = Vec::new();
        let mut indices = Vec::new();
        for ((i, samples), corners) in drawn.iter().zip(&corners) {
            if let Some(spec) = samples.draw_spec(corners, &ui.slices[*i]) {
                specs.push(spec);
                indices.push(*i);
            }
        }
        self.renderer.set_slices(&self.device, &self.queue, &specs);
        self.drawn_slices = indices;
        self.ui.status.gpu_mb = self.renderer.gpu_bytes() as f64 / 1e6;
        self.window.request_redraw();
    }

    /// Recolors the slices drawn without sampling them again.
    fn restyle_slices(&mut self) {
        let styles: Vec<_> = self
            .drawn_slices
            .iter()
            .filter_map(|&i| self.ui.slices.get(i))
            .map(Slice::draw_style)
            .collect();
        if styles.len() == self.renderer.slice_count() {
            self.renderer.set_slice_styles(&self.queue, &styles);
            self.window.request_redraw();
        } else {
            self.draw_slices();
        }
    }

    /// Adds a slice of the field the isosurfaces show through `plane`,
    /// colored to fit it, and shows it on the 2D map.
    fn add_slice(&mut self, plane: SlicePlane) {
        let name = plane.name();
        self.ui.slices.push(Slice::new(plane, self.ui.isosurfaces.field));
        let index = self.ui.slices.len() - 1;
        self.ui.map_slice = index;
        self.upload_slices();
        match self.ui.slice_samples.get(index).cloned().flatten() {
            Some(samples) => {
                self.ui.slices[index].fit(&samples);
                self.restyle_slices();
                let [nu, nv] = samples.counts;
                self.ui.status.message = format!("Slice {name}: {nu} × {nv} samples");
            }
            None => self.ui.status.message = format!("The slice {name} misses the boundary"),
        }
    }

    /// The plane through the three selected atoms, if three are selected
    /// and they do not lie on one line.
    fn selected_plane(&self) -> Option<SlicePlane> {
        let spheres: Vec<u32> = self.selection.iter().take(4).collect();
        let scene = &self.scene;
        let [(pa, la), (pb, lb), (pc, lc)] = if let [a, b, c] = spheres.as_slice() {
            let at = |s: u32| -> Option<(DVec3, String)> {
                let atom = AtomImage::of_sphere(&scene.display, s)?;
                Some((scene.image_position(atom.atom, atom.image)?, scene.sphere_label(s)))
            };
            [at(*a)?, at(*b)?, at(*c)?]
        } else {
            // Three atoms selected with their images across the boundary
            // (from the Atoms table, say): the atoms where they are stored.
            let targets = self.edit_targets();
            let [a, b, c] = targets.as_slice() else { return None };
            let first = self.first_scene();
            [a, b, c].map(|t| (t.stored, first.atom_label(t.atom).to_owned()))
        };
        let plane = SlicePlane::Atoms { points: [pa, pb, pc], labels: [la, lb, lc] };
        self.slice_region()?.fractional_plane(&plane)?;
        Some(plane)
    }

    /// Asks for a file name, then writes the map the 2D map shows: as a
    /// PNG image, or its values as text.
    fn export_map(&mut self, as_text: bool) {
        let index = self.ui.map_slice;
        let (Some(slice), Some(samples)) = (
            self.ui.slices.get(index).cloned(),
            self.ui.slice_samples.get(index).cloned().flatten(),
        ) else {
            return;
        };
        let stem: String = slice
            .plane
            .name()
            .chars()
            .filter_map(|c| match c {
                '0'..='9' | 'a'..='z' | 'A'..='Z' => Some(c),
                '-' | '.' => Some(c),
                ' ' | '·' | '–' => Some('_'),
                _ => None,
            })
            .collect::<String>()
            .split('_')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("_");
        let (extension, filter) = if as_text { ("txt", "Text") } else { ("png", "PNG image") };
        let mut dialog = rfd::FileDialog::new()
            .set_title(if as_text { "Save the map's values as" } else { "Save the map as" })
            .set_file_name(format!("slice_{stem}.{extension}"))
            .add_filter(filter, &[extension]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else { return };
        let field = self
            .first_scene()
            .volume
            .as_ref()
            .map_or_else(|| "values".to_owned(), |v| slice.field.name(v));
        let result = if as_text {
            std::fs::write(&path, samples.text(&slice, &field))
                .with_context(|| format!("writing {}", path.display()))
        } else {
            slices::write_map_png(&samples, &slice, &path, MAP_IMAGE_SIDE)
        };
        match result {
            Ok(()) => {
                let message = format!("Saved the map to {}", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            Err(error) => self.fail_dialog("Could not save the map", &format!("{error:#}")),
        }
    }

    /// Adds the slices the command line asks for, and saves the first's
    /// map if it asks.
    fn apply_slice_args(&mut self, args: &crate::cli::SliceArgs) {
        if *args == crate::cli::SliceArgs::default() {
            return;
        }
        let scene = self.first_scene();
        let (Some(volume), Some(region)) = (scene.volume.clone(), self.slice_region()) else {
            tracing::warn!("slice options given, but the file has no volumetric data");
            return;
        };
        let structure = scene.structure.clone();
        let field = self.ui.isosurfaces.field;
        let slices = match slices::from_args(args, &volume, &structure, &region, field) {
            Ok(slices) => slices,
            Err(error) => {
                tracing::error!("{error:#}");
                self.ui.error = Some(("Slice options".into(), format!("{error:#}")));
                return;
            }
        };
        for (slice, samples) in slices {
            if samples.is_none() {
                tracing::warn!("the slice {} misses the boundary", slice.plane.name());
            }
            self.ui.slices.push(slice);
            self.ui.slice_samples.push(samples);
        }
        self.draw_slices();
        if let Some(path) = &args.map_image {
            let first =
                self.ui.slices.first().zip(self.ui.slice_samples.first().cloned().flatten());
            match first {
                Some((slice, samples)) => {
                    match slices::write_map_png(&samples, slice, path, MAP_IMAGE_SIDE) {
                        Ok(()) => tracing::info!("saved the 2D map to {}", path.display()),
                        Err(error) => tracing::error!("{error:#}"),
                    }
                }
                None => tracing::warn!("--map-image: there is no slice to draw"),
            }
        }
    }

    /// Makes the fields the command line asks for and, if `show`, draws
    /// the last one's isosurfaces.
    fn apply_arithmetic_args(&mut self, args: &crate::cli::ArithArgs, show: bool) {
        if *args == crate::cli::ArithArgs::default() {
            return;
        }
        let Some(shown) = self.first_scene().volume.clone() else {
            tracing::warn!("formula options given, but the file has no volumetric data");
            return;
        };
        match arithmetic::apply_args(args, &shown) {
            Ok((volume, state)) => {
                let last = volume.fields.len() - 1;
                self.first_scene_mut().volume = Some(volume);
                let made = !state.derived.is_empty();
                self.ui.arithmetic = state;
                self.refresh_volume_info();
                if made && show {
                    self.show_isosurface_field(FieldChoice::Stored(last));
                } else {
                    self.upload_isosurfaces();
                }
            }
            Err(error) => {
                tracing::error!("{error:#}");
                self.ui.error = Some(("Formula options".into(), format!("{error:#}")));
            }
        }
    }

    /// Sets up volume rendering as the command line asks.
    fn apply_volume_render_args(&mut self, args: &crate::cli::VolumeArgs) {
        if *args == crate::cli::VolumeArgs::default() {
            return;
        }
        let Some(volume) = self.first_scene().volume.clone() else {
            tracing::warn!("volume rendering options given, but the file has no volumetric data");
            return;
        };
        match volume_render::from_args(args, &volume) {
            Ok(Some(style)) => {
                self.ui.volume_render = style;
                self.upload_volume_render();
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!("{error:#}");
                self.ui.error = Some(("Volume rendering options".into(), format!("{error:#}")));
            }
        }
    }

    /// Integrates over spheres as the command line asks.
    fn apply_integral_args(&mut self, args: &crate::cli::IntegrateArgs) {
        if args.over.is_none() {
            for &(element, radius) in &args.radii {
                self.ui.integrals.set_radius(element, radius);
            }
            return;
        }
        let scene = self.first_scene();
        let Some(volume) = scene.volume.clone() else {
            tracing::warn!("--integrate given, but the file has no volumetric data");
            return;
        };
        if let Some(settings) = integrals::apply_args(args, &scene.structure, &volume) {
            if let Some(table) = &settings.table {
                tracing::info!(
                    "sphere integrals:
{}",
                    table.text()
                );
            }
            self.ui.integrals = settings;
            self.ui.show_window("integrals");
        }
    }

    /// Sets up the isosurfaces as the command line asks.
    fn apply_isosurface_args(&mut self, args: &crate::cli::IsoArgs) {
        if *args == crate::cli::IsoArgs::default() {
            return;
        }
        let scene = self.first_scene();
        let (volume, lattice) = (scene.volume.clone(), scene.structure.lattice);
        let (Some(volume), Some(info)) = (volume, self.ui.volume.as_mut()) else {
            tracing::warn!("isosurface options given, but the file has no volumetric data");
            return;
        };
        let stored = info.stored;
        match isosurfaces::apply_args(
            args,
            &volume,
            lattice.as_ref(),
            &mut self.ui.isosurfaces,
            info,
        ) {
            Ok(other) => {
                info.stored = stored;
                if other.is_some() {
                    self.ui.color_volume = other;
                }
                self.upload_isosurfaces();
            }
            Err(error) => {
                tracing::error!("{error:#}");
                self.ui.error = Some(("Isosurface options".into(), format!("{error:#}")));
            }
        }
    }

    /// Gives the GPU the grid the isosurfaces are colored by, if they are
    /// drawn (`wanted`) and it does not hold it yet.
    fn upload_color_grid(&mut self, wanted: bool) {
        let source = self.color_source().filter(|_| wanted && self.uploaded_volume.is_some());
        let held = match (&self.uploaded_color, &source) {
            (Some((v, f)), Some((w, g))) => Arc::ptr_eq(v, w) && f == g,
            (None, None) => true,
            _ => false,
        };
        if held {
            return;
        }
        let Some((volume, field)) = source else {
            self.renderer.set_color_grid(&self.device, &self.queue, None);
            self.uploaded_color = None;
            return;
        };
        let [x, y, z] = isosurfaces::upload_color_grid(
            &mut self.renderer,
            &self.device,
            &self.queue,
            &volume,
            field,
        );
        tracing::info!("gave the GPU a {x}×{y}×{z} grid to color isosurfaces by");
        self.uploaded_color = Some((volume, field));
    }

    /// Builds the polyhedra as the UI asks, then uploads the meshes.
    fn rebuild_polyhedra(&mut self) {
        let started = Instant::now();
        let hidden = &self.hidden;
        let mesh = match &self.overlay {
            // Of several phases, the first's polyhedra are the main ones.
            Some(overlay) => {
                let first = if self.ui.show_polyhedra {
                    self.ui.polyhedra.centers.clone()
                } else {
                    BTreeSet::new()
                };
                polyhedra::phase_mesh(
                    &self.scene,
                    &overlay.polyhedron_centers(first),
                    &self.ui.polyhedra,
                    &self.ui.palette,
                    |i| hidden.contains(i),
                )
            }
            _ if self.ui.show_polyhedra => polyhedra::build_mesh(
                &self.scene.structure,
                &self.scene.display,
                &self.scene.ligands,
                &self.ui.polyhedra,
                &self.ui.palette,
                |i| hidden.contains(i),
            ),
            _ => PolyhedraMesh::default(),
        };
        if !mesh.centers.is_empty() {
            tracing::info!(
                "built {} polyhedra ({} triangles) in {:.0} ms",
                group_thousands(mesh.centers.len()),
                group_thousands(mesh.triangles.len()),
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        self.ui.polyhedra_drawn = mesh.centers.len();
        self.polyhedra = mesh;
        self.upload_meshes();
    }

    /// Uploads the polyhedra and the lattice planes.
    fn upload_meshes(&mut self) {
        let mut triangles = self.polyhedra.triangles.clone();
        if let Some(lattice) = self.scene.structure.lattice {
            let first = self.polyhedra.centers.len() as u32;
            let boundary = &self.scene.options.boundary;
            for (i, plane) in self.ui.planes.iter().enumerate() {
                triangles.extend(plane.triangles(&lattice, boundary, first + i as u32));
            }
        }
        self.renderer.set_triangles(&self.device, &self.queue, &triangles);
        if let Picked::Mesh(_) = self.hovered {
            self.set_hovered(Picked::Nothing);
        }
        self.ui.status.gpu_mb = self.renderer.gpu_bytes() as f64 / 1e6;
        self.window.request_redraw();
    }

    /// What a mesh object number stands for.
    fn mesh_object(&self, object: u32) -> Option<MeshObject> {
        let object = object as usize;
        let centers = &self.polyhedra.centers;
        match centers.get(object) {
            Some(&sphere) => Some(MeshObject::Polyhedron(sphere)),
            None => {
                let plane = object - centers.len();
                (plane < self.ui.planes.len()).then_some(MeshObject::Plane(plane))
            }
        }
    }

    /// The sphere a polyhedron of the mesh is drawn around.
    fn mesh_center(&self, object: u32) -> Option<u32> {
        match self.mesh_object(object)? {
            MeshObject::Polyhedron(sphere) => Some(sphere),
            MeshObject::Plane(_) => None,
        }
    }

    /// Finds hydrogen bonds among the drawn atoms if they are shown.
    fn find_hydrogen_bonds(&mut self) {
        self.hydrogen_bonds = if self.ui.hydrogen_bonds.show {
            let started = Instant::now();
            let found = self.scene.hydrogen_bonds(&self.ui.hydrogen_bonds.criteria);
            tracing::info!(
                "found {} hydrogen bonds in {:.0} ms",
                group_thousands(found.len()),
                started.elapsed().as_secs_f64() * 1e3
            );
            found
        } else {
            Vec::new()
        };
        self.ui.hydrogen_bonds_found = self.hydrogen_bonds.len();
        self.upload_lines();
    }

    /// Uploads the unit cell edges, if shown, and the hydrogen bonds.
    fn upload_lines(&mut self) {
        let mut lines = if self.ui.show_cell {
            self.scene.cell_lines(cell_color(self.cell_background))
        } else {
            Vec::new()
        };
        lines.extend(planes::hydrogen_bond_lines(
            &self.hydrogen_bonds,
            |i| self.scene.sphere_position(i),
            |i| self.hidden.contains(i),
            self.ui.pixels_per_point,
        ));
        if self.ui.show_bonds {
            lines
                .extend(self.scene.phase_bond_lines(&self.ui.palette, |i| self.hidden.contains(i)));
        }
        lines.extend(self.trail_lines());
        if self.ui.show_measurements {
            let color = [MEASURE.r(), MEASURE.g(), MEASURE.b()];
            let dash = MEASURE_DASH * self.ui.pixels_per_point;
            let drawn = measure::drawn(&self.ui.measurements, &self.scene.display);
            for (m, _) in self.ui.measurements.iter().zip(drawn).filter(|(_, d)| *d) {
                if let Some(points) = m.points(|a| self.scene.image_position(a.atom, a.image)) {
                    lines.extend(measure::lines(&points, color, dash));
                }
            }
        }
        self.renderer.set_lines(&self.device, &self.queue, &lines);
        self.window.request_redraw();
    }

    /// Asks for the ids under pending clicks and under the cursor, after
    /// the frame's passes.
    fn queue_picks(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let (picker, viewport) = (&mut self.picker, &self.viewport);
        self.picks.request(self.ui.pointer_px, |pixel| picker.copy(encoder, viewport, pixel));
        if self.ui.pointer_px.is_none() {
            self.set_hovered(Picked::Nothing);
        }
    }

    /// Applies the readbacks that arrived.
    fn poll_picks(&mut self) {
        let picks = self.picker.poll(&self.device);
        for routed in self.picks.route(picks) {
            match routed {
                Routed::Click(click, picked) => self.apply_click(click, picked),
                Routed::Hover(picked) if self.ui.pointer_px.is_some() => self.set_hovered(picked),
                Routed::Hover(_) => {}
            }
        }
    }

    fn set_hovered(&mut self, picked: Picked) {
        if picked == self.hovered {
            return;
        }
        self.hovered = picked;
        self.renderer.set_hovered(picked);
        self.ui.hover = match picked {
            Picked::Sphere(i) => self.scene.sphere_card(i).map(|mut card| {
                // Centers of drawn polyhedra name theirs.
                if self.polyhedra.centers.binary_search(&i).is_ok()
                    && let Some(name) = self.scene.polyhedron_name(i)
                {
                    card.lines.push(format!("poly  {name}"));
                }
                if let Some(vector) = self.sphere_vector(i) {
                    let source = &self.ui.vectors.source;
                    card.lines
                        .extend(vectors::card_lines(source, vector, None).into_iter().take(2));
                }
                card
            }),
            Picked::Arrow(i) => self.arrows.spheres.get(i as usize).and_then(|&sphere| {
                let vector = self.sphere_vector(sphere)?;
                let lattice = self.scene.structure.lattice;
                let label = self.scene.sphere_label(sphere);
                Some(vectors::card(&self.ui.vectors.source, &label, vector, lattice.as_ref()))
            }),
            Picked::Bond(i) => self.scene.bond_card(i),
            Picked::Mesh(object) => match self.mesh_object(object) {
                Some(MeshObject::Polyhedron(sphere)) => self.scene.polyhedron_card(sphere),
                Some(MeshObject::Plane(i)) => {
                    let plane = &self.ui.planes[i];
                    self.scene.structure.lattice.map(|lattice| InfoCard {
                        title: format!("{} lattice plane", plane.name()),
                        lines: plane.card_lines(&lattice),
                    })
                }
                None => None,
            },
            Picked::Nothing => None,
        };
        self.window.request_redraw();
    }

    fn apply_click(&mut self, click: ViewClick, picked: Picked) {
        // A polyhedron stands for its center, an arrow for its atom.
        let picked = match picked {
            Picked::Mesh(object) => {
                self.mesh_center(object).map_or(Picked::Nothing, Picked::Sphere)
            }
            Picked::Arrow(i) => {
                self.arrows.spheres.get(i as usize).map_or(Picked::Nothing, |&s| Picked::Sphere(s))
            }
            other => other,
        };
        if !click.double && self.ui.edit.active && self.ui.edit.tool == ui::EditTool::Add {
            self.add_at_click(&click, picked);
            return;
        }
        let bond_ends = |i: u32| self.scene.display.bonds.get(i as usize).copied();
        if click.double {
            let center = match picked {
                Picked::Sphere(i) => self.scene.sphere_position(i),
                Picked::Bond(i) => bond_ends(i).and_then(|[a, b]| {
                    Some(0.5 * (self.scene.sphere_position(a)? + self.scene.sphere_position(b)?))
                }),
                Picked::Mesh(_) | Picked::Arrow(_) | Picked::Nothing => None,
            };
            match center {
                Some(point) => self.ui.center_on(point),
                None => self.ui.fit(),
            }
            self.window.request_redraw();
            return;
        }
        let spheres: Vec<u32> = match picked {
            Picked::Sphere(i) => vec![i],
            Picked::Bond(i) => bond_ends(i).map_or_else(Vec::new, Vec::from),
            Picked::Mesh(_) | Picked::Arrow(_) | Picked::Nothing => Vec::new(),
        };
        let tool = self.ui.mouse_tool();
        if let Some(kind) = tool.measures() {
            self.measure_pick(kind, picked);
            return;
        }
        match tool {
            Tool::Hide => {
                if let Picked::Sphere(i) = picked {
                    self.hidden.insert(i);
                    self.selection.remove(i);
                    self.apply_hidden();
                    self.selection_changed();
                }
            }
            Tool::Rotate | Tool::Select => {
                if click.extend {
                    for sphere in spheres {
                        self.selection.toggle(sphere);
                    }
                } else {
                    self.selection.clear();
                    for sphere in spheres {
                        self.selection.insert(sphere);
                    }
                }
                self.selection_changed();
            }
            _ => {}
        }
    }

    /// Selects the shown spheres whose centers project into a box of the
    /// 3D view (physical pixels), through the whole depth.
    fn box_select(&mut self, min: [f32; 2], max: [f32; 2], extend: bool) {
        let inside =
            |x: f32, y: f32| (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y);
        self.select_on_screen(inside, extend);
    }

    /// Selects the shown atoms whose centers fall `inside` a region of the
    /// 3D view (physical pixels), adding to the selection if `extend`.
    fn select_on_screen(&mut self, inside: impl Fn(f32, f32) -> bool, extend: bool) {
        let (width, height) = self.viewport.size();
        let camera = &self.ui.camera;
        let view_proj = camera.projection_matrix(self.viewport.aspect()) * camera.view_matrix();
        if !extend {
            self.selection.clear();
        }
        let (w, h) = (width as f32, height as f32);
        for (i, sphere) in self.scene.display.spheres.iter().enumerate() {
            let i = i as u32;
            if self.hidden.contains(i) {
                continue;
            }
            let clip = view_proj * sphere.position.as_vec3().extend(1.0);
            if clip.w <= 0.0 {
                continue;
            }
            let x = (clip.x / clip.w * 0.5 + 0.5) * w;
            let y = (0.5 - clip.y / clip.w * 0.5) * h;
            if inside(x, y) {
                self.selection.insert(i);
            }
        }
        self.selection_changed();
    }

    /// Hands the selection to the renderer, the panels and the labels.
    fn selection_changed(&mut self) {
        self.refresh_edit_targets();
        self.renderer.set_selection(self.selection.words());
        let count = self.selection.count();
        self.ui.status.selected = count;
        self.ui.selection_rows = if count == 0 {
            Vec::new()
        } else {
            let first: Vec<u32> = self.selection.iter().take(8).collect();
            self.scene.selection_rows(&first, count)
        };
        // The Atoms table marks the atoms drawn by selected spheres and
        // scrolls to a single one picked elsewhere.
        let display = &self.scene.display;
        let mut atoms = SphereSet::new(self.scene.atom_count());
        for i in self.selection.iter() {
            for &atom in sphere_atoms(display, i) {
                atoms.insert(atom);
            }
        }
        let scroll =
            if !self.table_selecting && atoms.count() == 1 { atoms.iter().next() } else { None };
        if let Some(playback) = &mut self.playback {
            if let Some(timeline) = &mut self.ui.timeline {
                timeline.trails_capped = atoms.count() > playback::MAX_TRAILS;
            }
            playback.track(atoms.iter().take(playback::MAX_TRAILS).collect());
        }
        self.ui.atoms.set_selected(atoms, scroll);
        if self.ui.labels == LabelMode::Selected {
            self.update_labels();
        }
        self.window.request_redraw();
    }

    /// Writes the hidden flags of the spheres that changed.
    fn apply_hidden(&mut self) {
        let mut changed: Option<(usize, usize)> = None;
        for (i, sphere) in self.gpu.spheres.iter_mut().enumerate() {
            let hide = self.hidden.contains(i as u32);
            if (sphere.flags & SphereInstance::HIDDEN != 0) != hide {
                *sphere = sphere.hidden(hide);
                changed = Some(changed.map_or((i, i), |(first, _)| (first, i)));
            }
        }
        if let Some((first, last)) = changed {
            let spheres = &self.gpu.spheres[first..=last];
            self.renderer.update_spheres(&self.queue, first as u32, spheres);
        }
        if let Picked::Sphere(i) = self.hovered
            && self.hidden.contains(i)
        {
            self.set_hovered(Picked::Nothing);
        }
        self.ui.status.hidden = self.hidden.count();
        if self.ui.labels == LabelMode::All {
            self.update_labels();
        }
        if self.ui.show_polyhedra && !self.ui.polyhedra.centers.is_empty() || self.overlay.is_some()
        {
            self.rebuild_polyhedra();
        }
        if !self.hydrogen_bonds.is_empty() {
            self.upload_lines();
        }
        if !self.arrows.arrows.is_empty() {
            self.upload_arrows();
        }
        self.window.request_redraw();
    }

    /// Labels the spheres the label mode asks for, up to [`MAX_LABELS`].
    fn update_labels(&mut self) {
        let (spheres, total) = labelled(self.ui.labels, &self.selection, &self.hidden);
        self.ui.label_note = (total > MAX_LABELS).then(|| {
            format!(
                "Labels on the first {} of {} atoms",
                group_thousands(MAX_LABELS),
                group_thousands(total)
            )
        });
        let texts: Vec<(u32, String)> =
            spheres.iter().map(|&i| (i, self.scene.sphere_label(i))).collect();
        self.renderer.set_labels(
            &self.device,
            &self.queue,
            texts.iter().map(|(i, text)| (*i, text.as_str())),
        );
        self.window.request_redraw();
    }

    /// Saves a window surface texture just drawn.
    fn save_window(&self, texture: &wgpu::Texture, path: &Path) -> Result<()> {
        let mut pixels = read_texture_rgba8(&self.device, &self.queue, texture);
        if matches!(
            self.config.format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            for texel in pixels.as_chunks_mut::<4>().0 {
                texel.swap(0, 2);
            }
        }
        save_png(path, &pixels, (texture.width(), texture.height()))
    }

    /// Saves the last rendered 3D view (without the UI).
    fn save_screenshot(&self, path: &Path) -> Result<()> {
        let pixels = self.viewport.read_rgba8(&self.device, &self.queue);
        save_png(path, &pixels, self.viewport.size())?;
        tracing::info!("saved {}", path.display());
        Ok(())
    }
}

/// The program's icon at `size` pixels, for the window and the taskbar.
fn icon(size: u32) -> Option<Icon> {
    Icon::from_rgba(crate::icon_art::icon_rgba(size), size, size).ok()
}

/// The last part of a path, for titles and messages.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// The extensions of the structure files the open dialogs show.
fn structure_patterns() -> Vec<String> {
    let all: Vec<&str> = Format::ALL
        .iter()
        .flat_map(|f| f.extensions().iter().copied())
        .chain(["gz", "xz", "bz2", "zst"])
        .collect();
    dialog_patterns(&all)
}

/// phonopy files of modes for the open dialog (`band.yaml`, compressed or
/// not, is matched by its `yaml` extension; `xz` etc. by the structures').
const PHONON_PATTERNS: [&str; 2] = ["yaml", "yml"];

/// Output files of programs for the open dialog: by extension, and on
/// Windows also VASP's by name (see [`dialog_patterns`]).
fn output_patterns() -> Vec<String> {
    let mut patterns: Vec<String> =
        mergen3d_io::OutputKind::EXTENSIONS.iter().map(|e| (*e).to_owned()).collect();
    if cfg!(windows) {
        patterns.push("outcar;OUTCAR*;vasprun*".to_owned());
    }
    patterns
}

/// Trajectory files for the open dialog: by extension, and on Windows also
/// by name (`XDATCAR`, `dump.*`; see [`dialog_patterns`]).
fn trajectory_patterns() -> Vec<String> {
    let mut patterns: Vec<String> = TrajectoryFormat::ALL
        .iter()
        .flat_map(|f| f.extensions().iter().map(|e| (*e).to_owned()))
        .collect();
    if cfg!(windows) {
        patterns.push("xdatcar;XDATCAR*;dump.*".to_owned());
    }
    patterns
}

/// What a file dialog's filter of `extensions` passes to rfd. VASP files are
/// usually named without an extension (POSCAR, CONTCAR, CHGCAR); on Windows
/// a filter with `vasp` also shows those names, and saving through it adds
/// no extension: rfd writes each extension as `*.{extension}`, the dialog
/// adds the first pattern's extension to a name typed without one (none for
/// `*.`), and Windows reads `;` as between patterns (`vasp;POSCAR*`).
fn dialog_patterns(extensions: &[&str]) -> Vec<String> {
    let mut patterns: Vec<String> = extensions.iter().map(|e| (*e).to_owned()).collect();
    if cfg!(windows) && extensions.contains(&"vasp") {
        let names: Vec<String> =
            mergen3d_io::VASP_NAMES.iter().map(|name| format!("{name}*")).collect();
        patterns.insert(0, String::new());
        patterns.push(format!("vasp;{}", names.join(";")));
    }
    patterns
}

/// `path` from the root, so a project finds the file wherever it is opened
/// from (a path given on the command line is relative to where that ran).
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Draws fractional coordinates `lo` to `hi` along every axis.
pub fn apply_boundary(scene: &mut Scene, (lo, hi): (f64, f64)) {
    let options = mergen3d_core::display::DisplayOptions {
        boundary: mergen3d_core::display::Boundary { min: [lo; 3], max: [hi; 3] },
        ..scene.options
    };
    let built = scene::build(
        &scene.structure,
        Some(scene.bonds.clone()),
        scene.bond_settings.clone(),
        options,
    );
    scene.apply(built);
}

fn choose_present_mode(available: &[wgpu::PresentMode], vsync: bool) -> wgpu::PresentMode {
    use wgpu::PresentMode;
    if vsync {
        return PresentMode::AutoVsync;
    }
    [PresentMode::Immediate, PresentMode::Mailbox]
        .into_iter()
        .find(|mode| available.contains(mode))
        .unwrap_or(PresentMode::AutoNoVsync)
}

/// The volumetric data of the file at `path`.
fn read_volume_file(path: PathBuf) -> Result<(PathBuf, Volume)> {
    let read = mergen3d_io::read_file(&path)
        .with_context(|| format!("could not read {}", path.display()))?;
    let volume =
        read.volume.with_context(|| format!("{} holds no volumetric data", path.display()))?;
    Ok((path, volume))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn present_mode_prefers_immediate_without_vsync() {
        use wgpu::PresentMode::*;
        assert_eq!(choose_present_mode(&[Fifo, Mailbox, Immediate], false), Immediate);
        assert_eq!(choose_present_mode(&[Fifo, Mailbox], false), Mailbox);
        assert_eq!(choose_present_mode(&[Fifo], false), AutoNoVsync);
        assert_eq!(choose_present_mode(&[Fifo, Immediate], true), AutoVsync);
    }

    #[test]
    fn frame_clock_averages_recent_intervals() {
        let mut clock = FrameClock::default();
        let t0 = Instant::now();
        assert_eq!(clock.tick(t0), None);
        for i in 1..=100u64 {
            clock.tick(t0 + std::time::Duration::from_millis(10 * i));
        }
        assert_eq!(clock.intervals_ms.len(), FPS_WINDOW);
        assert!((clock.mean_interval_ms().unwrap() - 10.0).abs() < 1e-6);
    }
}
