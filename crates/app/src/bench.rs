//! Frame-time statistics and the windowless benchmark.

use std::fmt;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use mergen3d_geometry::{HydrogenBondCriteria, probability_scale};
use mergen3d_render::{
    ACCUMULATED_FRAMES, GpuContext, OrbitCamera, RenderSettings, Renderer, SphereInstance,
    ViewportTarget,
};

use crate::animation::CameraTrack;
use crate::calculation::CalculationPanel;
use crate::cli::{Args, SliceArgs};
use crate::export::{self, ExportJob, ExportOptions, ImageFormat, Progress, TraceJob};
use crate::isosurfaces::{self, ColorSource, IsosurfaceStyle};
use crate::measure::{self, MeasureKind, Measurement};
use crate::palette::Palette;
use crate::phases::{Overlay, Phase, PhaseSettings, Placement};
use crate::planes::{self, LatticePlane};
use crate::playback::{Drawing, FrameKey, HeadlessFrames, Recipe};
use crate::polyhedra::{self, PolyhedraStyle};
use crate::scene::{AtomStyle, BALL_AND_STICK_BOND, Scene, cell_color, group_thousands};
use crate::selection::{SphereSet, labelled};
use crate::slices;
use crate::ui::render::RenderOptions;
use crate::ui::timeline::{energy_text, fs_text, place_text};
use crate::ui::{BACKGROUND, UiState};
use crate::vector_image;
use crate::vectors::{self, VectorStyle};
use crate::video::{VideoSettings, VideoWriter, draw_label};
use mergen3d_pathtracer::{PathTracer, PtScene, SceneInput};

/// Frames rendered before measuring, so pipeline creation and first-use
/// costs don't skew the numbers.
pub const WARMUP_FRAMES: u32 = 30;
/// Camera yaw step per benchmark frame (one turn every ~630 frames).
pub const BENCH_YAW_STEP: f32 = 0.01;

#[derive(Clone, Debug, Default)]
pub struct FrameStats {
    samples_ms: Vec<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub frames: usize,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

impl Summary {
    pub fn fps(&self) -> f64 {
        1000.0 / self.mean_ms
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} frames: {:.1} FPS (mean {:.2} ms, p50 {:.2}, p95 {:.2}, p99 {:.2}, max {:.2} ms)",
            self.frames,
            self.fps(),
            self.mean_ms,
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.max_ms
        )
    }
}

impl FrameStats {
    pub fn push(&mut self, ms: f64) {
        self.samples_ms.push(ms);
    }

    pub fn len(&self) -> usize {
        self.samples_ms.len()
    }

    pub fn summary(&self) -> Option<Summary> {
        if self.samples_ms.is_empty() {
            return None;
        }
        let mut sorted = self.samples_ms.clone();
        sorted.sort_by(f64::total_cmp);
        let pick = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
        Some(Summary {
            frames: sorted.len(),
            mean_ms: sorted.iter().sum::<f64>() / sorted.len() as f64,
            p50_ms: pick(0.50),
            p95_ms: pick(0.95),
            p99_ms: pick(0.99),
            max_ms: sorted[sorted.len() - 1],
        })
    }
}

/// Saves tightly packed sRGB RGBA8 pixels as PNG.
pub fn save_png(path: &Path, pixels: &[u8], (width, height): (u32, u32)) -> Result<()> {
    image::save_buffer(path, pixels, width, height, image::ExtendedColorType::Rgba8)
        .with_context(|| format!("could not write {}", path.display()))
}

/// The measurements `--measure` asks for.
fn measurements(scene: &Scene, args: &Args) -> Vec<Measurement> {
    let measure = |spheres: &Vec<u32>| {
        let kind = MeasureKind::with_atoms(spheres.len())?;
        let label = |s| scene.sphere_label(s);
        let position = |a: measure::AtomImage| scene.image_position(a.atom, a.image);
        let m = Measurement::new(kind, spheres, position, &scene.display, label);
        if m.is_none() {
            tracing::warn!("--measure {spheres:?}: the spheres must be drawn and different");
        }
        m
    };
    args.measure.iter().filter_map(measure).collect()
}

/// Renders the scene (the file given, a new one or the demo) into an offscreen
/// target and reports GPU throughput.
pub fn run_offscreen(args: &Args, (width, height): (u32, u32)) -> Result<()> {
    let ctx = pollster::block_on(GpuContext::headless())?;
    let info = ctx.adapter.get_info();
    tracing::info!("adapter: {} ({:?}, {:?})", info.name, info.backend, info.device_type);

    let build = Instant::now();
    // Time spent measuring playback, left out of the build time.
    let mut measured = Duration::ZERO;
    let mut trajectory = None;
    let mut calculation = None;
    let mut scene = match &args.open {
        Some(path) => {
            let options = mergen3d_io::ReadOptions { lammps_types: args.lammps_types.clone() };
            let frames = args.benchmark_frames.map(|n| n as usize);
            let opened =
                crate::playback::open_headless(path, &args.playback, &args.mode, &options, frames)?;
            measured = opened.measured;
            trajectory = opened.trajectory;
            calculation = opened.calculation;
            opened.scene
        }
        None if args.new.is_some() => {
            Scene::created(crate::command::empty_structure(args.new == Some(true)))
        }
        None if args.demo => Scene::demo(args.supercell),
        None => Scene::blank(),
    };
    if let Some(range) = args.boundary {
        crate::app::apply_boundary(&mut scene, range);
    }
    if args.analysis.writes_steps() {
        let calculation = calculation.clone().context("--steps needs a program's output file")?;
        crate::calculation::write_requested(
            &CalculationPanel::new(calculation, None),
            &args.analysis,
        )?;
    }
    if args.analysis.writes_md() {
        let run = trajectory.as_ref().context("the --md and --msd options need a trajectory")?;
        let mut md = crate::analysis::md::MdView::default();
        let dt = args.playback.settings.dt_for(run);
        md.set_source(Some((run, &scene.bond_settings, dt)));
        let measured = measurements(&scene, args);
        let shown = args.playback.frame.unwrap_or(0).min(run.frame_count().saturating_sub(1));
        md.watch(&measured, shown, |a| scene.image_position(a.atom, a.image));
        md.apply_args(&args.analysis);
        crate::analysis::md::write_requested(&mut md, &args.analysis)?;
    }
    // The command line's edits, as the window makes them: what is drawn
    // (and the cell of the volume) is the edited structure.
    let mut edited_selection = None;
    if !args.edits.is_empty() || args.save_structure.is_some() {
        let mut edited = crate::command::Headless::new(scene, args);
        crate::command::apply(&mut edited, args);
        edited_selection = Some(edited.selection.iter().collect::<Vec<u32>>());
        scene = edited.scene;
    }
    crate::diffraction::write_requested(
        &scene.structure,
        scene.rotations.clone(),
        &args.diffraction,
    )?;
    if args.analysis.writes() {
        crate::analysis::write_requested(&scene, &args.analysis)?;
    }
    // Isosurfaces are of the first structure's data, also under phases.
    let mut volume = scene.volume.clone();
    // The field the formulas made last, drawn unless another is asked for.
    let mut made = None;
    if let Some(shown) = &volume
        && args.arithmetic != crate::cli::ArithArgs::default()
    {
        let started = Instant::now();
        let (with, state) = crate::arithmetic::apply_args(&args.arithmetic, shown)?;
        let made_count = state.derived.len();
        println!(
            "  arithmetic: {made_count} field{} made in {:.0} ms",
            if made_count == 1 { "" } else { "s" },
            started.elapsed().as_secs_f64() * 1e3
        );
        if !state.derived.is_empty() && args.isosurfaces.field.is_none() {
            made = Some(isosurfaces::FieldChoice::Stored(with.fields.len() - 1));
        }
        volume = Some(with);
    }
    if let Some(shown) = &volume
        && let Some(settings) =
            crate::integrals::apply_args(&args.integrals, &scene.structure, shown)
        && let Some(table) = settings.table
    {
        println!("  sphere integrals: {} spheres in {:.0} ms", table.rows.len(), table.elapsed_ms);
        print!("{}", table.text());
    }
    let (volume_lattice, volume_boundary) = (scene.structure.lattice, scene.options.boundary);
    let structure = scene.structure.clone();
    let mut phase_centers = Vec::new();
    if !args.phases.is_empty() {
        let mut phases = Vec::new();
        for arg in &args.phases {
            let mut phase = Scene::open(&arg.path)?;
            if let Some(range) = args.boundary {
                crate::app::apply_boundary(&mut phase, range);
            }
            let placement = Placement { origin: arg.origin, ..Placement::default() };
            let style = arg.style.unwrap_or(args.style);
            let settings = PhaseSettings { style, placement, ..PhaseSettings::default() };
            phases.push(Phase { scene: phase, settings });
        }
        let overlay = Overlay { first: scene, first_visible: true, phases };
        let first = if args.style == AtomStyle::Polyhedral {
            polyhedra::default_centers(&overlay.first.coordination)
        } else {
            Default::default()
        };
        phase_centers = overlay.polyhedron_centers(first);
        scene = overlay.merged(args.style);
    }
    for warning in &scene.warnings {
        tracing::warn!("{warning}");
    }
    let background = args.background.unwrap_or(BACKGROUND);
    let palette = Palette::new(args.colors);
    let mut gpu = scene.gpu_scene(cell_color(background), &palette);
    scene.apply_phase_radii(&mut gpu, args.style, 1.0);
    gpu.lines.extend(scene.phase_bond_lines(&palette, |_| false));
    if let Some(probability) = args.ellipsoids {
        scene.apply_ellipsoids(&mut gpu, probability_scale(f64::from(probability)));
    }
    let mut renderer = Renderer::new(&ctx.device);
    let mut settings = RenderSettings::for_lighting(args.lighting);
    settings.stylize = args.stylize;
    settings.pastel = args.pastel;
    settings.background = background;
    if scene.phase_layout().is_some() {
        args.style.apply_to_phases(&mut settings, BALL_AND_STICK_BOND);
    } else {
        args.style.apply(&mut settings, 1.0, BALL_AND_STICK_BOND);
    }
    renderer.set_settings(settings);
    renderer.set_scene(&ctx.device, &ctx.queue, &gpu.geometry());
    drop(gpu);
    // Polyhedra of the default centers, then the planes asked for.
    let mut triangles = Vec::new();
    if scene.phase_layout().is_some() {
        let style = PolyhedraStyle::default();
        let mesh = polyhedra::phase_mesh(&scene, &phase_centers, &style, &palette, |_| false);
        tracing::info!("{} polyhedra", group_thousands(mesh.centers.len()));
        triangles = mesh.triangles;
    } else if args.style == AtomStyle::Polyhedral {
        let style = PolyhedraStyle {
            centers: polyhedra::default_centers(&scene.coordination),
            ..PolyhedraStyle::default()
        };
        let mesh = polyhedra::build_mesh(
            &scene.structure,
            &scene.display,
            &scene.ligands,
            &style,
            &palette,
            |_| false,
        );
        tracing::info!("{} polyhedra", group_thousands(mesh.centers.len()));
        triangles = mesh.triangles;
    }
    if let Some(lattice) = scene.structure.lattice {
        for (i, &(hkl, offset)) in args.planes.iter().enumerate() {
            let plane = LatticePlane { offset, ..LatticePlane::new(hkl, i) };
            // Nothing is picked here, so object numbers need not be unique.
            triangles.extend(plane.triangles(&lattice, &scene.options.boundary, i as u32));
        }
    }
    if !triangles.is_empty() {
        renderer.set_triangles(&ctx.device, &ctx.queue, &triangles);
    }
    if let Some(volume) = &volume {
        let lattice = volume_lattice.as_ref();
        let (mut style, mut info) = IsosurfaceStyle::for_volume(volume, lattice);
        if let Some(field) = made {
            info = style.choose_field(volume, lattice, field);
        }
        let other =
            isosurfaces::apply_args(&args.isosurfaces, volume, lattice, &mut style, &mut info)?;
        if style.show {
            let started = Instant::now();
            let (dev, queue) = (&ctx.device, &ctx.queue);
            let (fit, dims) =
                isosurfaces::upload_volume(&mut renderer, dev, queue, volume, style.field);
            info.stored = Some((fit, dims));
            match (style.coloring.source, &other) {
                (ColorSource::Field(c), _) => {
                    isosurfaces::upload_color_grid(&mut renderer, dev, queue, volume, c);
                }
                (ColorSource::Other(c), Some(other)) => {
                    isosurfaces::upload_color_grid(&mut renderer, dev, queue, &other.volume, c);
                }
                _ => {}
            }
            let uploaded = started.elapsed().as_secs_f64() * 1e3;
            let grid = isosurfaces::grid_of(volume, dims);
            let specs = isosurfaces::specs(&grid, &style, &info, &volume_boundary);
            let started = Instant::now();
            let counts = renderer.set_isosurfaces(dev, queue, &specs);
            let first = started.elapsed().as_secs_f64() * 1e3;
            let started = Instant::now();
            renderer.set_isosurfaces(dev, queue, &specs);
            let again = started.elapsed().as_secs_f64() * 1e3;
            let triangles: u64 = counts.iter().map(|&c| u64::from(c)).sum();
            println!(
                "  isosurfaces: {} on a {} grid, {} triangles; uploaded in {uploaded:.0} ms, computed in {first:.1} ms (again: {again:.1} ms)",
                specs.len(),
                info.stored_text().unwrap_or_default(),
                group_thousands(triangles as usize),
            );
        }
        if let Some(render) = crate::volume_render::from_args(&args.volume, volume)? {
            let started = Instant::now();
            let (dev, queue) = (&ctx.device, &ctx.queue);
            let (_, [x, y, z]) = crate::volume_render::upload_grid(
                &mut renderer,
                dev,
                queue,
                volume,
                render.field,
                render.logarithmic,
            );
            let draw = render.draw_style(volume, &volume_boundary, info.tiles);
            renderer.set_volume_render_style(queue, Some(&draw));
            println!(
                "  volume rendering: a {x}×{y}×{z} grid uploaded in {:.0} ms",
                started.elapsed().as_secs_f64() * 1e3
            );
        }
        let region = slices::Region::new(volume, lattice, &volume_boundary);
        if let (Some(region), true) = (region, args.slices != SliceArgs::default()) {
            let started = Instant::now();
            let made = slices::from_args(&args.slices, volume, &structure, &region, style.field)?;
            let sampled = started.elapsed().as_secs_f64() * 1e3;
            let corners: Vec<Vec<glam::Vec3>> = made
                .iter()
                .map(|(_, s)| {
                    s.iter().flat_map(|s| s.cut.corners.iter().map(|p| p.as_vec3())).collect()
                })
                .collect();
            let specs: Vec<_> = made
                .iter()
                .zip(&corners)
                .filter_map(|((slice, samples), corners)| {
                    samples.as_ref()?.draw_spec(corners, slice)
                })
                .collect();
            renderer.set_slices(&ctx.device, &ctx.queue, &specs);
            let points: usize = specs.iter().map(|s| s.counts[0] * s.counts[1]).sum();
            println!(
                "  slices: {} drawn of {}, {} samples, sampled in {sampled:.1} ms",
                specs.len(),
                made.len(),
                group_thousands(points)
            );
            if let Some(path) = &args.slices.map_image {
                match made.first() {
                    Some((slice, Some(samples))) => {
                        slices::write_map_png(samples, slice, path, 1600)?;
                        println!("  2D map saved to {}", path.display());
                    }
                    _ => tracing::warn!("--map-image: the first slice misses the boundary"),
                }
            }
        }
    }
    let measurements = measurements(&scene, args);
    if args.hydrogen_bonds || !measurements.is_empty() {
        let mut lines = scene.cell_lines(cell_color(background));
        lines.extend(scene.phase_bond_lines(&palette, |_| false));
        if args.hydrogen_bonds {
            let bonds = scene.hydrogen_bonds(&HydrogenBondCriteria::default());
            tracing::info!("{} hydrogen bonds", group_thousands(bonds.len()));
            lines.extend(planes::hydrogen_bond_lines(
                &bonds,
                |i| scene.sphere_position(i),
                |_| false,
                1.0,
            ));
        }
        let mut labels = Vec::new();
        for m in &measurements {
            tracing::info!("{} {}: {}", m.kind.name(), m.label, m.text());
            let Some(points) = m.points(|a| scene.image_position(a.atom, a.image)) else {
                continue;
            };
            lines.extend(measure::lines(&points, settings.point_label_color, 5.0));
            labels.push((measure::anchor(m.kind, &points).as_vec3(), m.text()));
        }
        renderer.set_lines(&ctx.device, &ctx.queue, &lines);
        let labels = labels.iter().map(|(p, text)| (*p, text.as_str()));
        renderer.set_point_labels(&ctx.device, &ctx.queue, labels);
    }
    // As in the window, magnetic moments (but for those a calculation found,
    // however small) and a mode's displacements show unless other vectors are
    // asked for.
    let shown_by_default =
        [mergen3d_io::columns::MAGNETIC_MOMENT, mergen3d_io::columns::MODE_DISPLACEMENT]
            .into_iter()
            .filter(|name| {
                calculation.is_none() || *name == mergen3d_io::columns::MODE_DISPLACEMENT
            })
            .find(|name| scene.structure.column(name).is_some())
            .map(|name| (name.to_owned(), None));
    let mut arrows = None;
    if let Some((source, scale)) = &args.vectors.clone().or(shown_by_default) {
        let none = std::collections::BTreeMap::new();
        match vectors::vectors(&scene.structure, source, &none) {
            Some(found) => {
                let mut style =
                    VectorStyle::for_source(source, found.longest(scene.structure.atoms.len()));
                if let Some(scale) = scale {
                    style.scale = *scale;
                }
                let mesh = vectors::build_arrows(&scene.display, &found, &style, |_| false);
                tracing::info!("{} arrows", group_thousands(mesh.arrows.len()));
                renderer.set_arrows(&ctx.device, &ctx.queue, &mesh.arrows);
                arrows = Some(style);
            }
            None => tracing::warn!("--vectors: no per-atom vectors named {source:?}"),
        }
    }
    let mut selection = SphereSet::new(scene.sphere_count());
    match &edited_selection {
        // The atoms the edits left selected, as the window shows them (the
        // first phase's spheres come first among those of all phases).
        Some(spheres) => {
            for &i in spheres {
                selection.insert(i);
            }
        }
        None => {
            if let Some(label) = &args.select {
                selection.assign(|i| scene.sphere_label(i) == *label);
            }
        }
    }
    renderer.set_selection(selection.words());
    let hidden = SphereSet::new(scene.sphere_count());
    let (labelled, _) = labelled(args.labels, &selection, &hidden);
    let texts: Vec<(u32, String)> = labelled.iter().map(|&i| (i, scene.sphere_label(i))).collect();
    renderer.set_labels(&ctx.device, &ctx.queue, texts.iter().map(|(i, t)| (*i, t.as_str())));
    tracing::info!(
        "scene: {} atoms, {} spheres, {} bonds built and uploaded in {:.0} ms ({:.1} MB on GPU)",
        group_thousands(scene.atom_count()),
        group_thousands(renderer.sphere_count() as usize),
        group_thousands(renderer.bond_count() as usize),
        (build.elapsed() - measured).as_secs_f64() * 1e3,
        renderer.gpu_bytes() as f64 / 1e6
    );

    let target = ViewportTarget::new(&ctx.device, width, height);
    let mut camera = UiState::initial_camera();
    if let Some(direction) = args.view_direction(scene.structure.lattice.as_ref()) {
        camera.look_along(direction);
    }
    camera.frame_sphere(scene.center(), scene.view_radius(args.style, &palette), target.aspect());
    camera.distance /= args.zoom;
    // The view a video starts from, before the benchmark turns it.
    let initial = camera;

    let mut draw = |camera: &OrbitCamera| {
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        renderer.render(&ctx.device, &ctx.queue, &mut encoder, &target, camera);
        ctx.queue.submit([encoder.finish()]);
    };
    let wait = || ctx.device.poll(wgpu::PollType::wait_indefinitely()).map(|_| ());

    for _ in 0..WARMUP_FRAMES {
        draw(&camera);
    }
    wait()?;

    // Throughput: frames queued back to back, as a real render loop does.
    let frames = args.benchmark_frames.unwrap_or(300);
    let start = Instant::now();
    for _ in 0..frames {
        camera.orbit(BENCH_YAW_STEP, 0.0);
        draw(&camera);
    }
    wait()?;
    let elapsed = start.elapsed().as_secs_f64();
    let fps = f64::from(frames) / elapsed;

    // Latency: each frame waited on individually.
    let mut stats = FrameStats::default();
    for _ in 0..frames.min(120) {
        camera.orbit(BENCH_YAW_STEP, 0.0);
        let t = Instant::now();
        draw(&camera);
        wait()?;
        stats.push(t.elapsed().as_secs_f64() * 1e3);
    }

    let atoms = group_thousands(scene.atom_count());
    println!("offscreen {width}x{height}, {atoms} atoms on {}", info.name);
    println!(
        "  throughput: {frames} frames in {elapsed:.2} s = {fps:.1} FPS ({:.2} ms/frame)",
        1e3 / fps
    );
    if let Some(summary) = stats.summary() {
        println!("  latency:    {summary}");
    }

    if let Some(path) = &args.screenshot {
        // A still view, accumulated to full quality.
        for _ in 0..=ACCUMULATED_FRAMES {
            draw(&camera);
        }
        let pixels = target.read_rgba8(&ctx.device, &ctx.queue);
        save_png(path, &pixels, target.size())?;
        println!("  screenshot: {}", path.display());
    }
    if let Some((path, options)) = args.image_request((width, height)) {
        let started = Instant::now();
        let settings = *renderer.settings();
        let mut tracer = None;
        let mut job = if args.render.on {
            let render = args.render_options(&RenderOptions::default())?;
            tracer = Some(path_tracer(&ctx, &renderer, &render)?);
            let trace = TraceJob {
                samples: render.samples,
                settings: render.trace_settings(settings.exposure),
            };
            ExportJob::path_traced(path.clone(), options, &camera, settings, height, trace)?
        } else {
            ExportJob::new(path.clone(), options, &camera, settings, height)?
        };
        let traced_from = Instant::now();
        while job.step(&ctx.device, &ctx.queue, &mut renderer, tracer.as_mut()) != Progress::Done {}
        job.restore(&mut renderer);
        if let Some(samples) =
            args.render.on.then(|| args.render_options(&RenderOptions::default()))
        {
            let samples = u64::from(samples?.samples);
            let seconds = traced_from.elapsed().as_secs_f64();
            let pixel_samples = u64::from(options.width) * u64::from(options.height) * samples;
            let rate = pixel_samples as f64 / seconds;
            println!(
                "  path traced: {samples} samples in {seconds:.1} s, {:.1} M samples/s \
                 ({:.1} samples/s at 1920 x 1080)",
                rate / 1e6,
                rate / (1920.0 * 1080.0)
            );
        }
        let captured = started.elapsed().as_secs_f64();
        let output = job.into_output()?;
        if let export::Output::Vector(scene) = &output {
            let stats = vector_image::write(scene, &path)?;
            println!(
                "  vector: {} shapes, {} texts, {} pictures; the scene taken in {captured:.2} s",
                group_thousands(stats.shapes),
                stats.texts,
                stats.pictures
            );
        } else {
            export::write_output(&output, &path, &options)?;
        }
        println!(
            "  image: {} ({} x {}, {}, {:.1} s)",
            path.display(),
            options.width,
            options.height,
            options.format.name(),
            started.elapsed().as_secs_f64()
        );
    }
    if let Some((path, settings)) = args.video.settings((width, height)) {
        if trajectory.is_some() && (!args.edits.is_empty() || !args.phases.is_empty()) {
            anyhow::bail!("--video of a trajectory draws its frames: give no edits or phases");
        }
        let look = Look {
            palette: &palette,
            background,
            style: args.style,
            planes: &args.planes,
            arrows: arrows.as_ref(),
        };
        let input = VideoInput { trajectory, camera: initial, screen_height: height };
        render_video(&ctx, &mut renderer, &mut scene, input, &look, args, path, &settings)?;
    }
    Ok(())
}

/// A path tracer holding what `renderer` draws, lit and made of what
/// `render` says.
fn path_tracer(
    ctx: &GpuContext,
    renderer: &Renderer,
    render: &RenderOptions,
) -> Result<PathTracer> {
    let copy = renderer.read_scene(&ctx.device, &ctx.queue);
    let input = SceneInput {
        geometry: copy.geometry(),
        surfaces: &copy.surfaces,
        settings: *renderer.settings(),
        sphere_materials: &[],
    };
    let scene = PtScene::build(&input);
    let stats = scene.stats;
    println!(
        "  path tracer: {} shapes, {} nodes, depth {}, hierarchy in {:.0} ms",
        group_thousands(stats.primitives),
        group_thousands(stats.nodes),
        stats.depth,
        stats.build.as_secs_f64() * 1e3
    );
    let mut tracer = PathTracer::new(&ctx.device, &ctx.queue);
    tracer.set_scene(&ctx.device, &scene)?;
    tracer.set_materials(&ctx.device, &ctx.queue, &render.materials);
    tracer.set_lighting(&ctx.device, &ctx.queue, &render.lighting);
    Ok(tracer)
}

/// How the offscreen scene is drawn, for drawing it again as frames change.
struct Look<'a> {
    palette: &'a Palette,
    background: [u8; 3],
    style: AtomStyle,
    planes: &'a [([i32; 3], f64)],
    /// Arrows drawn, which follow the atoms.
    arrows: Option<&'a VectorStyle>,
}

impl Look<'_> {
    /// Uploads the whole scene; returns its spheres, for moving them.
    fn upload(
        &self,
        scene: &Scene,
        ctx: &GpuContext,
        renderer: &mut Renderer,
    ) -> Vec<SphereInstance> {
        let mut gpu = scene.gpu_scene(cell_color(self.background), self.palette);
        scene.apply_phase_radii(&mut gpu, self.style, 1.0);
        renderer.set_scene(&ctx.device, &ctx.queue, &gpu.geometry());
        self.upload_triangles(scene, ctx, renderer);
        gpu.spheres
    }

    /// The arrows at the atoms' places now.
    fn upload_arrows(&self, scene: &Scene, ctx: &GpuContext, renderer: &mut Renderer) {
        let Some(style) = self.arrows else { return };
        let none = std::collections::BTreeMap::new();
        if let Some(found) = vectors::vectors(&scene.structure, &style.source, &none) {
            let mesh = vectors::build_arrows(&scene.display, &found, style, |_| false);
            renderer.set_arrows(&ctx.device, &ctx.queue, &mesh.arrows);
        }
    }

    /// Polyhedra (in the polyhedral style) and lattice planes.
    fn upload_triangles(&self, scene: &Scene, ctx: &GpuContext, renderer: &mut Renderer) {
        if self.style != AtomStyle::Polyhedral && self.planes.is_empty() {
            return;
        }
        let mut triangles = Vec::new();
        if self.style == AtomStyle::Polyhedral {
            let style = PolyhedraStyle {
                centers: polyhedra::default_centers(&scene.coordination),
                ..PolyhedraStyle::default()
            };
            let s = &scene.structure;
            let mesh = polyhedra::build_mesh(
                s,
                &scene.display,
                &scene.ligands,
                &style,
                self.palette,
                |_| false,
            );
            triangles = mesh.triangles;
        }
        if let Some(lattice) = scene.structure.lattice {
            for (i, &(hkl, offset)) in self.planes.iter().enumerate() {
                let plane = LatticePlane { offset, ..LatticePlane::new(hkl, i) };
                triangles.extend(plane.triangles(&lattice, &scene.options.boundary, i as u32));
            }
        }
        renderer.set_triangles(&ctx.device, &ctx.queue, &triangles);
    }
}

/// What a video starts from.
struct VideoInput {
    trajectory: Option<std::sync::Arc<mergen3d_io::Trajectory>>,
    camera: OrbitCamera,
    screen_height: u32,
}

/// `--video`: the trajectory's frames (or, without one, the view alone),
/// each rendered at full quality, turned by `--turntable`, and encoded.
#[allow(clippy::too_many_arguments)]
fn render_video(
    ctx: &GpuContext,
    renderer: &mut Renderer,
    scene: &mut Scene,
    input: VideoInput,
    look: &Look,
    args: &Args,
    path: std::path::PathBuf,
    settings: &VideoSettings,
) -> Result<()> {
    let started = Instant::now();
    let between = args.playback.settings.between;
    let (places, length) = match &input.trajectory {
        Some(t) => (settings.places(t.frame_count(), between), t.frame_count()),
        None => ((0..args.video.length).map(FrameKey::frame).collect(), args.video.length),
    };
    // A vibrational mode's frames are one period.
    let mode_period = input
        .trajectory
        .as_ref()
        .filter(|t| t.format == mergen3d_io::TrajectoryFormat::Mode)
        .map(|t| t.frame_count());
    // Δt as set, or the file's time step.
    let dt = input
        .trajectory
        .as_ref()
        .map_or(args.playback.settings.dt_fs, |t| args.playback.settings.dt_for(t));
    let mut frames = input.trajectory.map(|t| {
        let recipe = Recipe::new(&args.playback.settings, &scene.bond_settings, scene.options);
        HeadlessFrames::new(t, recipe)
    });
    let track = CameraTrack { turntable: args.video.turntable, ..CameraTrack::default() };
    let mut writer = VideoWriter::start(path.clone(), settings.encode_options())?;
    renderer.set_selection(&[]);
    let mut spheres = Vec::new();
    let mut target = None;
    let light = look.background.iter().map(|&c| u32::from(c)).sum::<u32>() > 384;
    let label_color = if light { [20; 3] } else { [240; 3] };
    let mut drawing = Duration::ZERO;
    for &key in &places {
        let at = key.frame as f64 + f64::from(key.step) / f64::from(between + 1);
        let mut label = None;
        if let Some(frames) = &mut frames {
            let prepared = frames.prepare(key)?;
            match prepared.drawing {
                Drawing::Built(built) => {
                    scene.show_frame(prepared.structure, *built);
                    spheres = look.upload(scene, ctx, renderer);
                }
                Drawing::Moved(positions) => {
                    let new_cell = prepared.structure.lattice != scene.structure.lattice;
                    scene.move_frame(prepared.structure, &positions);
                    if new_cell || spheres.len() != positions.len() {
                        spheres = look.upload(scene, ctx, renderer);
                    } else {
                        for (sphere, p) in spheres.iter_mut().zip(&positions) {
                            sphere.position = p.as_vec3().to_array();
                        }
                        renderer.move_spheres(&ctx.queue, &spheres);
                        if look.style == AtomStyle::Polyhedral {
                            look.upload_triangles(scene, ctx, renderer);
                        }
                    }
                }
            }
            look.upload_arrows(scene, ctx, renderer);
            if settings.time_label {
                let mut parts = vec![format!("frame {}", place_text(at))];
                if let Some(period) = mode_period {
                    parts.push(format!("phase {:.0}°", 360.0 * at / period as f64));
                }
                if dt > 0.0 {
                    let base = prepared.stamp.step.map_or(key.frame as f64, |s| s as f64);
                    parts.push(fs_text(base * dt));
                }
                parts.extend(prepared.stamp.step.map(|s| format!("step {s}")));
                parts.extend(prepared.stamp.energy.map(energy_text));
                label = Some(parts.join(" · "));
            }
        }
        let view = track.view_at(at, (&input.camera, 0.0), length as f64);
        let options = ExportOptions {
            width: settings.width,
            height: settings.height,
            format: ImageFormat::Png8,
            transparent: false,
            dpi: 72.0,
            marks: false,
        };
        let drawn = Instant::now();
        let render = *renderer.settings();
        let mut job =
            ExportJob::video_frame(options, &view, render, input.screen_height, target.take())?;
        while job.step(&ctx.device, &ctx.queue, renderer, None) != Progress::Done {}
        job.restore(renderer);
        let (image, kept) = job.into_parts();
        drawing += drawn.elapsed();
        target = kept;
        let mut rgb = image.rgb8();
        if let Some(label) = &label {
            draw_label(&mut rgb, image.width, image.height, label, label_color);
        }
        writer.send(rgb)?;
    }
    let written = writer.finish()?;
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "  video: {} ({} frames, {} x {} at {} fps, {}, {:.1} MB) in {seconds:.1} s = \
         {:.0} ms a frame, of which rendering {:.0} ms",
        path.display(),
        written.frames,
        settings.width,
        settings.height,
        settings.fps,
        settings.format.name(),
        written.bytes as f64 / 1e6,
        seconds * 1e3 / written.frames.max(1) as f64,
        drawing.as_secs_f64() * 1e3 / written.frames.max(1) as f64,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_percentiles() {
        let mut stats = FrameStats::default();
        for ms in 1..=100 {
            stats.push(f64::from(ms));
        }
        let s = stats.summary().unwrap();
        assert_eq!(s.frames, 100);
        assert!((s.mean_ms - 50.5).abs() < 1e-9);
        assert_eq!(s.p50_ms, 51.0);
        assert_eq!(s.p99_ms, 99.0);
        assert_eq!(s.max_ms, 100.0);
        assert!((s.fps() - 1000.0 / 50.5).abs() < 1e-9);
    }

    #[test]
    fn empty_stats_have_no_summary() {
        assert!(FrameStats::default().summary().is_none());
    }
}
