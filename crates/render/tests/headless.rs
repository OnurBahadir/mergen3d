//! Renders small scenes offscreen and checks pixels and object ids.
//!
//! Without a GPU adapter these tests skip, unless `MERGEN3D_REQUIRE_GPU` is
//! set (CI sets it and provides a software adapter: WARP or lavapipe).

use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use glam::Vec3;
use mergen3d_render::{
    ACCUMULATED_FRAMES, ArrowInstance, BondInstance, GpuContext, Lighting, LineInstance,
    OrbitCamera, Picked, Picker, PieTable, Projection, RenderSettings, Renderer, SceneGeometry,
    SphereInstance, TriangleInstance, ViewPreset, ViewWindow, ViewportTarget, srgb_to_linear,
};

const SIZE: u32 = 96;
const BACKGROUND: [u8; 3] = [20, 22, 26];
const RED: [u8; 3] = [230, 40, 40];
const BLUE: [u8; 3] = [40, 60, 230];
const GREEN: [u8; 3] = [40, 220, 60];
const BOND_ID: u32 = 0x8000_0000;
const MESH_ID: u32 = 0x4000_0000;

/// One device for all tests, used by one test at a time: drivers can stall
/// when many test threads drive devices of their own at once.
fn context() -> Option<MutexGuard<'static, GpuContext>> {
    static GPU: OnceLock<Result<Mutex<GpuContext>, String>> = OnceLock::new();
    let gpu = GPU.get_or_init(|| {
        pollster::block_on(GpuContext::headless()).map(Mutex::new).map_err(|e| e.to_string())
    });
    match gpu {
        // A failed test only poisons the lock; the device is still fine.
        Ok(ctx) => Some(ctx.lock().unwrap_or_else(PoisonError::into_inner)),
        Err(err) if std::env::var_os("MERGEN3D_REQUIRE_GPU").is_none() => {
            eprintln!("skipping GPU test: {err}");
            None
        }
        Err(err) => panic!("MERGEN3D_REQUIRE_GPU is set but no GPU is usable: {err}"),
    }
}

struct Frame {
    pixels: Vec<u8>,
    ids: Vec<u32>,
}

impl Frame {
    fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * SIZE + x) * 4) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    fn id(&self, x: u32, y: u32) -> u32 {
        self.ids[(y * SIZE + x) as usize]
    }

    fn center(&self) -> [u8; 3] {
        self.rgb(SIZE / 2, SIZE / 2)
    }
}

/// Settings without temporal effects, so one frame is the final image.
fn plain(lighting: Lighting) -> RenderSettings {
    RenderSettings {
        background: BACKGROUND,
        antialiasing: false,
        ..RenderSettings::for_lighting(lighting)
    }
}

type Scene<'a> = SceneGeometry<'a>;

fn atoms(spheres: &[SphereInstance]) -> Scene<'_> {
    Scene { spheres, ..Scene::default() }
}

fn render_frames(
    ctx: &GpuContext,
    scene: &Scene,
    camera: &OrbitCamera,
    settings: RenderSettings,
    frames: u32,
) -> (Frame, Renderer) {
    let target = ViewportTarget::new(&ctx.device, SIZE, SIZE);
    let mut renderer = Renderer::new(&ctx.device);
    renderer.set_settings(settings);
    renderer.set_scene(&ctx.device, &ctx.queue, scene);
    for _ in 0..frames {
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        renderer.render(&ctx.device, &ctx.queue, &mut encoder, &target, camera);
        ctx.queue.submit([encoder.finish()]);
    }
    let frame = Frame {
        pixels: target.read_rgba8(&ctx.device, &ctx.queue),
        ids: target.read_ids(&ctx.device, &ctx.queue),
    };
    (frame, renderer)
}

fn render(
    ctx: &GpuContext,
    scene: &Scene,
    camera: &OrbitCamera,
    settings: RenderSettings,
) -> Frame {
    render_frames(ctx, scene, camera, settings, 1).0
}

fn assert_near(actual: [u8; 3], expected: [u8; 3]) {
    let close = actual.iter().zip(expected).all(|(&a, e)| a.abs_diff(e) <= 1);
    assert!(close, "pixel {actual:?} != {expected:?}");
}

fn is_reddish([r, g, b]: [u8; 3]) -> bool {
    r > 80 && r > 2 * g && r > 2 * b
}

fn is_bluish([r, g, b]: [u8; 3]) -> bool {
    b > 80 && b > 2 * r && b > g + g / 2
}

fn framed_camera(projection: Projection) -> OrbitCamera {
    let mut camera = OrbitCamera { projection, ..OrbitCamera::default() };
    camera.set_preset(ViewPreset::Front);
    camera.frame_sphere(Vec3::ZERO, 2.0, 1.0);
    camera
}

const PROJECTIONS: [Projection; 2] = [Projection::Perspective, Projection::Orthographic];

#[test]
fn empty_scene_is_background() {
    let Some(ctx) = context() else { return };
    for lighting in Lighting::ALL {
        let frame = render(&ctx, &atoms(&[]), &OrbitCamera::default(), plain(lighting));
        assert_near(frame.center(), BACKGROUND);
        assert_near(frame.rgb(0, 0), BACKGROUND);
        assert!(frame.ids.iter().all(|&id| id == 0));
    }
}

#[test]
fn single_sphere_covers_center_only() {
    let Some(ctx) = context() else { return };
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, RED)];
    for lighting in Lighting::ALL {
        for projection in PROJECTIONS {
            let frame = render(&ctx, &atoms(&spheres), &framed_camera(projection), plain(lighting));
            let what = format!("{lighting:?} {projection:?}");
            assert!(is_reddish(frame.center()), "{what}: center {:?}", frame.center());
            assert_eq!(frame.id(SIZE / 2, SIZE / 2), 1, "{what}");
            assert_near(frame.rgb(1, 1), BACKGROUND);
            assert_near(frame.rgb(SIZE - 2, SIZE - 2), BACKGROUND);
            assert_eq!(frame.id(1, 1), 0);
        }
    }
}

#[test]
fn nearer_sphere_wins_regardless_of_draw_order() {
    let Some(ctx) = context() else { return };
    // Front view: the eye is on −y, so the blue sphere at y = −1.5 is nearer.
    let far = SphereInstance::new(Vec3::ZERO, 1.0, RED);
    let near = SphereInstance::new(Vec3::new(0.0, -1.5, 0.0), 0.4, BLUE);
    for projection in PROJECTIONS {
        let camera = framed_camera(projection);
        for (order, near_id) in [([far, near], 2), ([near, far], 1)] {
            let frame = render(&ctx, &atoms(&order), &camera, plain(Lighting::Classic));
            assert!(is_bluish(frame.center()), "{projection:?}: center {:?}", frame.center());
            assert_eq!(frame.id(SIZE / 2, SIZE / 2), near_id);
        }
    }
}

#[test]
fn intersecting_spheres_cut_each_other() {
    let Some(ctx) = context() else { return };
    // Two overlapping spheres side by side; the seam must show both colors
    // close to the middle instead of one sphere painting over the other.
    let left = SphereInstance::new(Vec3::new(-0.6, 0.0, 0.0), 1.0, RED);
    let right = SphereInstance::new(Vec3::new(0.6, 0.0, 0.0), 1.0, BLUE);
    let camera = framed_camera(Projection::Orthographic);
    let frame = render(&ctx, &atoms(&[left, right]), &camera, plain(Lighting::Classic));
    let mid = SIZE / 2;
    assert!(is_reddish(frame.rgb(mid - 6, mid)), "{:?}", frame.rgb(mid - 6, mid));
    assert!(is_bluish(frame.rgb(mid + 6, mid)), "{:?}", frame.rgb(mid + 6, mid));
}

#[test]
fn eye_inside_a_sphere_draws_nothing_for_it() {
    let Some(ctx) = context() else { return };
    let camera = framed_camera(Projection::Perspective);
    let around_eye = SphereInstance::new(camera.eye(), 0.5, RED);
    let frame = render(&ctx, &atoms(&[around_eye]), &camera, plain(Lighting::Classic));
    assert_near(frame.center(), BACKGROUND);
}

#[test]
fn hidden_spheres_hide_their_bonds() {
    let Some(ctx) = context() else { return };
    let spheres = [
        SphereInstance::new(Vec3::new(-1.0, 0.0, 0.0), 0.5, RED).hidden(true),
        SphereInstance::new(Vec3::new(1.0, 0.0, 0.0), 0.5, BLUE),
    ];
    let bonds = [BondInstance { spheres: [0, 1] }];
    let scene = Scene { spheres: &spheres, bonds: &bonds, ..Scene::default() };
    let frame =
        render(&ctx, &scene, &framed_camera(Projection::Perspective), plain(Lighting::Classic));
    assert!(frame.ids.iter().all(|&id| id == 0 || id == 2), "only the blue atom is drawn");
}

#[test]
fn bonds_take_each_atom_color_on_its_half() {
    let Some(ctx) = context() else { return };
    let spheres = [
        SphereInstance::new(Vec3::new(-1.5, 0.0, 0.0), 0.5, RED),
        SphereInstance::new(Vec3::new(1.5, 0.0, 0.0), 0.5, BLUE),
    ];
    let bonds = [BondInstance { spheres: [0, 1] }];
    let scene = Scene { spheres: &spheres, bonds: &bonds, ..Scene::default() };
    for projection in PROJECTIONS {
        for show_atoms in [true, false] {
            let settings =
                RenderSettings { show_atoms, bond_radius: 0.25, ..plain(Lighting::Classic) };
            let frame = render(&ctx, &scene, &framed_camera(projection), settings);
            let what = format!("{projection:?}, atoms {show_atoms}");
            let mid = SIZE / 2;
            // Between the atoms: bond pixels, red left of the middle, blue right.
            assert_eq!(frame.id(mid - 4, mid), BOND_ID, "{what}");
            assert_eq!(frame.id(mid + 4, mid), BOND_ID, "{what}");
            assert!(is_reddish(frame.rgb(mid - 4, mid)), "{what}: {:?}", frame.rgb(mid - 4, mid));
            assert!(is_bluish(frame.rgb(mid + 4, mid)), "{what}: {:?}", frame.rgb(mid + 4, mid));
            // Thin: nothing well above or below the axis.
            assert_eq!(frame.id(mid, mid - 12), 0, "{what}");
        }
    }
}

#[test]
fn bonds_along_the_view_direction_show_their_near_cap() {
    let Some(ctx) = context() else { return };
    // Front view looks along +y: the bond points straight at the eye.
    let spheres = [
        SphereInstance::new(Vec3::new(0.0, -1.0, 0.0), 0.5, RED),
        SphereInstance::new(Vec3::new(0.0, 1.0, 0.0), 0.5, BLUE),
    ];
    let bonds = [BondInstance { spheres: [0, 1] }];
    let scene = Scene { spheres: &spheres, bonds: &bonds, ..Scene::default() };
    for projection in PROJECTIONS {
        let settings =
            RenderSettings { show_atoms: false, bond_radius: 0.4, ..plain(Lighting::Classic) };
        let frame = render(&ctx, &scene, &framed_camera(projection), settings);
        assert_eq!(frame.id(SIZE / 2, SIZE / 2), BOND_ID, "{projection:?}");
        assert!(is_reddish(frame.center()), "{projection:?}: {:?}", frame.center());
    }
}

#[test]
fn lines_are_drawn_unlit_at_constant_width() {
    let Some(ctx) = context() else { return };
    let lines = [LineInstance::new(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0), GREEN)];
    let scene = Scene { lines: &lines, ..Scene::default() };
    for projection in PROJECTIONS {
        let settings = RenderSettings { line_width: 3.0, ..plain(Lighting::Realistic) };
        let frame = render(&ctx, &scene, &framed_camera(projection), settings);
        assert_near(frame.rgb(10, SIZE / 2), GREEN);
        assert_near(frame.rgb(10, SIZE / 2 + 6), BACKGROUND);
        assert_eq!(frame.id(10, SIZE / 2), 0);
    }
}

#[test]
fn pie_spheres_show_wedges_around_z() {
    let Some(ctx) = context() else { return };
    let mut pies = PieTable::default();
    let offset = pies.push(&[(RED, 0.5), (BLUE, 0.5)]);
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, RED).with_pie(offset)];
    let scene = Scene { spheres: &spheres, bonds: &[], pies: pies.words(), ..Scene::default() };
    // From the top, a points right and b up; the first half of the turn
    // (from −x through −y) is red, the second (through +y) blue.
    let mut camera = framed_camera(Projection::Orthographic);
    camera.set_preset(ViewPreset::Top);
    let frame = render(&ctx, &scene, &camera, plain(Lighting::Classic));
    let mid = SIZE / 2;
    assert!(is_reddish(frame.rgb(mid, mid + 12)), "{:?}", frame.rgb(mid, mid + 12));
    assert!(is_bluish(frame.rgb(mid, mid - 12)), "{:?}", frame.rgb(mid, mid - 12));
}

#[test]
fn ellipsoids_keep_their_shape_and_size_in_any_style() {
    let Some(ctx) = context() else { return };
    let mut table = PieTable::default();
    // Semi-axes 1.8 along x and 0.6 along y and z.
    let long = table.push_ellipsoid([1.0 / 3.24, 1.0 / 0.36, 1.0 / 0.36, 0.0, 0.0, 0.0]);
    // The same shape turned 45° about y, so its long axis runs along x + z.
    let (p, q) = (0.5 * (1.0 / 3.24 + 1.0 / 0.36), 0.5 * (1.0 / 3.24 - 1.0 / 0.36));
    let tilted = table.push_ellipsoid([p, 1.0 / 0.36, p, 0.0, q, 0.0]);
    let mid = SIZE / 2;
    for projection in PROJECTIONS {
        let camera = framed_camera(projection);
        let mut extents = Vec::new();
        for scale in [1.0, 0.3] {
            let spheres = [SphereInstance::new(Vec3::ZERO, 0.4, RED).with_ellipsoid(long, 1.8)];
            let scene = Scene { spheres: &spheres, pies: table.words(), ..Scene::default() };
            let settings = RenderSettings { atom_scale: scale, ..plain(Lighting::Classic) };
            let frame = render(&ctx, &scene, &camera, settings);
            assert!(is_reddish(frame.center()), "{projection:?}: {:?}", frame.center());
            let wide = (0..SIZE).filter(|&x| frame.id(x, mid) == 1).count();
            let tall = (0..SIZE).filter(|&y| frame.id(mid, y) == 1).count();
            assert!(wide > 2 * tall && tall > 4, "{projection:?}: {wide} × {tall}");
            extents.push((wide, tall));
        }
        assert_eq!(extents[0], extents[1], "{projection:?}: the style's scale is ignored");

        let spheres = [SphereInstance::new(Vec3::ZERO, 0.4, BLUE).with_ellipsoid(tilted, 1.8)];
        let scene = Scene { spheres: &spheres, pies: table.words(), ..Scene::default() };
        let frame = render(&ctx, &scene, &camera, plain(Lighting::Classic));
        // Seen from the front x points right and z up: one diagonal is long.
        let diagonal = |sign: i32| {
            (0..SIZE as i32 / 2)
                .filter(|&d| frame.id((mid as i32 + d) as u32, (mid as i32 - sign * d) as u32) == 1)
                .count()
        };
        assert!(diagonal(1) > 2 * diagonal(-1), "{projection:?}: {} {}", diagonal(1), diagonal(-1));
    }
}

#[test]
fn arrows_have_a_shaft_and_a_wider_head_from_every_side() {
    let Some(ctx) = context() else { return };
    let arrows =
        [ArrowInstance::new(Vec3::new(-1.6, 0.0, 0.0), Vec3::new(1.6, 0.0, 0.0), 0.12, GREEN)];
    let scene = Scene { arrows: &arrows, ..Scene::default() };
    let arrow_id = Picked::Arrow(0).id();
    let mid = SIZE / 2;
    for projection in PROJECTIONS {
        let frame = render(&ctx, &scene, &framed_camera(projection), plain(Lighting::Classic));
        assert_eq!(frame.id(mid, mid), arrow_id, "{projection:?}");
        // Seen from the front the arrow points right: its head is wider.
        let thickness = |x: u32| (0..SIZE).filter(|&y| frame.id(x, y) == arrow_id).count();
        let shaft = thickness(mid - 20);
        let head = (mid..SIZE).map(thickness).max().unwrap();
        assert!(shaft >= 2 && head > shaft + 2, "{projection:?}: shaft {shaft}, head {head}");
        // Straight down the axis, from either end, it is a disk.
        for preset in [ViewPreset::ALONG_A, ViewPreset::Left] {
            let mut camera = framed_camera(projection);
            camera.set_preset(preset);
            let frame = render(&ctx, &scene, &camera, plain(Lighting::Classic));
            assert_eq!(frame.id(mid, mid), arrow_id, "{projection:?} {preset:?}");
            assert_eq!(frame.id(2, 2), 0);
        }
    }
}

#[test]
fn accumulation_converges_and_stops() {
    let Some(ctx) = context() else { return };
    let spheres = [
        SphereInstance::new(Vec3::new(-0.6, 0.0, 0.0), 1.0, RED),
        SphereInstance::new(Vec3::new(0.6, 0.3, 0.2), 0.8, BLUE),
    ];
    let settings = RenderSettings { background: BACKGROUND, ..RenderSettings::default() };
    let camera = framed_camera(Projection::Perspective);
    let (frame, renderer) =
        render_frames(&ctx, &atoms(&spheres), &camera, settings, ACCUMULATED_FRAMES);
    assert!(!renderer.needs_more_frames());
    assert_near(frame.rgb(1, 1), BACKGROUND);
    assert!(
        is_reddish(frame.rgb(SIZE / 2 - 20, SIZE / 2)),
        "{:?}",
        frame.rgb(SIZE / 2 - 20, SIZE / 2)
    );
}

#[test]
fn realistic_shading_darkens_contact_and_shadowed_areas() {
    let Some(ctx) = context() else { return };
    // A small sphere resting on a big one, lit from the upper left: the big
    // sphere is darker just below-right of the contact than far from it.
    let big = SphereInstance::new(Vec3::ZERO, 1.5, [200, 200, 200]);
    let lighting = plain(Lighting::Realistic);
    let alone = render(&ctx, &atoms(&[big]), &framed_camera(Projection::Perspective), lighting);
    let small = SphereInstance::new(Vec3::new(-0.9, -1.6, 0.9), 0.6, [200, 200, 200]);
    let together =
        render(&ctx, &atoms(&[big, small]), &framed_camera(Projection::Perspective), lighting);
    let luma = |[r, g, b]: [u8; 3]| u32::from(r) + u32::from(g) + u32::from(b);
    // Sum over the big sphere's pixels that the small one does not cover.
    let (mut before, mut after) = (0, 0);
    for y in 0..SIZE {
        for x in 0..SIZE {
            if alone.id(x, y) == 1 && together.id(x, y) == 1 {
                before += luma(alone.rgb(x, y));
                after += luma(together.rgb(x, y));
            }
        }
    }
    assert!(after < before, "occlusion and shadow should darken: {after} vs {before}");
}

#[test]
fn shadows_darken_what_lies_behind_an_occluder() {
    let Some(ctx) = context() else { return };
    // Front view; the key light comes from the upper left, in front. A small
    // sphere between it and a big one shades the big one's lit side.
    let light = Vec3::new(-0.55, -0.48, 0.68).normalize();
    let big = SphereInstance::new(Vec3::ZERO, 1.5, [200, 200, 200]);
    let small = SphereInstance::new(light * 2.6, 0.5, [200, 200, 200]);
    let spheres = [big, small];
    let scene = atoms(&spheres);
    let camera = framed_camera(Projection::Perspective);
    let render_with = |shadows| {
        let settings =
            RenderSettings { shadows, ambient_occlusion: 0.0, ..plain(Lighting::Realistic) };
        render(&ctx, &scene, &camera, settings)
    };
    let (lit, shaded) = (render_with(0.0), render_with(1.0));
    let luma = |[r, g, b]: [u8; 3]| u32::from(r) + u32::from(g) + u32::from(b);
    let (mut before, mut after) = (0, 0);
    for y in 0..SIZE {
        for x in 0..SIZE {
            if lit.id(x, y) == 1 {
                before += luma(lit.rgb(x, y));
                after += luma(shaded.rgb(x, y));
            }
        }
    }
    assert!(
        after * 100 < before * 97,
        "the shadow should darken the big sphere: {after} vs {before}"
    );
}

#[test]
fn culling_never_hides_what_a_fresh_render_shows() {
    let Some(ctx) = context() else { return };
    // A dense 8 × 8 × 8 block with bonds along x: from outside, most of it
    // is hidden. While the camera turns, each frame (culled with last
    // frame's visibility) must show exactly what a first frame shows.
    let mut spheres = Vec::new();
    let mut bonds = Vec::new();
    for i in 0..8 {
        for j in 0..8 {
            for k in 0..8 {
                let p = Vec3::new(i as f32, j as f32, k as f32) - 3.5;
                let color = if (i + j + k) % 2 == 0 { RED } else { BLUE };
                if i > 0 {
                    let n = spheres.len() as u32;
                    bonds.push(BondInstance { spheres: [n - 64, n] });
                }
                spheres.push(SphereInstance::new(p, 1.6, color));
            }
        }
    }
    let scene = Scene { spheres: &spheres, bonds: &bonds, ..Scene::default() };
    let settings =
        RenderSettings { atom_scale: 0.15, bond_radius: 0.1, ..plain(Lighting::Classic) };
    let target = ViewportTarget::new(&ctx.device, SIZE, SIZE);
    let mut turning = Renderer::new(&ctx.device);
    turning.set_settings(settings);
    turning.set_scene(&ctx.device, &ctx.queue, &scene);
    let mut camera = framed_camera(Projection::Perspective);
    camera.frame_sphere(Vec3::ZERO, 7.0, 1.0);
    for step in 0..12 {
        camera.orbit(0.13, 0.05);
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        turning.render(&ctx.device, &ctx.queue, &mut encoder, &target, &camera);
        ctx.queue.submit([encoder.finish()]);
        let culled = target.read_ids(&ctx.device, &ctx.queue);

        let mut fresh = Renderer::new(&ctx.device);
        fresh.set_settings(settings);
        fresh.set_scene(&ctx.device, &ctx.queue, &scene);
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        fresh.render(&ctx.device, &ctx.queue, &mut encoder, &target, &camera);
        ctx.queue.submit([encoder.finish()]);
        let reference = target.read_ids(&ctx.device, &ctx.queue);

        let differing = culled.iter().zip(&reference).filter(|(a, b)| a != b).count();
        assert_eq!(differing, 0, "step {step}: {differing} pixels differ");
        assert!(reference.iter().filter(|&&id| id & BOND_ID != 0).count() > 20, "bonds show");
    }
}

/// A renderer and its target kept across frames, for tests that change
/// selection or labels between frames.
struct Rig {
    target: ViewportTarget,
    renderer: Renderer,
}

impl Rig {
    fn new(ctx: &GpuContext, scene: &Scene, settings: RenderSettings) -> Self {
        let target = ViewportTarget::new(&ctx.device, SIZE, SIZE);
        let mut renderer = Renderer::new(&ctx.device);
        renderer.set_settings(settings);
        renderer.set_scene(&ctx.device, &ctx.queue, scene);
        Self { target, renderer }
    }

    fn draw(&mut self, ctx: &GpuContext, camera: &OrbitCamera, frames: u32) -> Frame {
        for _ in 0..frames {
            let mut encoder = ctx.device.create_command_encoder(&Default::default());
            self.renderer.render(&ctx.device, &ctx.queue, &mut encoder, &self.target, camera);
            ctx.queue.submit([encoder.finish()]);
        }
        Frame {
            pixels: self.target.read_rgba8(&ctx.device, &ctx.queue),
            ids: self.target.read_ids(&ctx.device, &ctx.queue),
        }
    }
}

/// Mean position of the pixels showing `id`.
fn centroid(frame: &Frame, id: u32) -> [u32; 2] {
    let (mut sx, mut sy, mut n) = (0u64, 0u64, 0u64);
    for y in 0..SIZE {
        for x in 0..SIZE {
            if frame.id(x, y) == id {
                sx += u64::from(x);
                sy += u64::from(y);
                n += 1;
            }
        }
    }
    assert!(n > 0, "id {id:#x} not drawn");
    [(sx / n) as u32, (sy / n) as u32]
}

#[test]
fn picking_finds_the_object_under_the_cursor() {
    let Some(ctx) = context() else { return };
    let spheres = [
        SphereInstance::new(Vec3::new(-1.0, 0.0, 0.0), 0.5, RED),
        SphereInstance::new(Vec3::new(1.0, 0.0, 0.0), 0.5, BLUE),
    ];
    let bonds = [BondInstance { spheres: [0, 1] }];
    let scene = Scene { spheres: &spheres, bonds: &bonds, ..Scene::default() };
    let settings = RenderSettings { bond_radius: 0.2, ..plain(Lighting::Classic) };
    let camera = framed_camera(Projection::Perspective);
    let mut rig = Rig::new(&ctx, &scene, settings);
    let frame = rig.draw(&ctx, &camera, 1);
    let mut picker = Picker::new(&ctx.device);
    let cases = [
        (centroid(&frame, 1), Picked::Sphere(0)),
        (centroid(&frame, 2), Picked::Sphere(1)),
        (centroid(&frame, BOND_ID), Picked::Bond(0)),
        ([2, 2], Picked::Nothing),
    ];
    for (pixel, expected) in cases {
        let mut encoder = ctx.device.create_command_encoder(&Default::default());
        let request = picker.copy(&mut encoder, &rig.target, pixel).expect("a free readback");
        ctx.queue.submit([encoder.finish()]);
        picker.submitted();
        assert!(picker.pending());
        ctx.device.poll(wgpu::PollType::wait_indefinitely()).expect("GPU poll");
        let picks = picker.poll(&ctx.device);
        let [pick] = picks.as_slice() else { panic!("one readback, got {picks:?}") };
        assert_eq!((pick.request, pick.pixel, pick.picked), (request, pixel, expected));
        assert!(!picker.pending());
    }
    // Outside the target nothing is asked.
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    assert_eq!(picker.copy(&mut encoder, &rig.target, [SIZE, 0]), None);
}

/// The selection color as the tests' settings have it.
fn accent() -> [u8; 3] {
    RenderSettings::default().highlight
}

/// The first background pixel right of the sphere drawn at the center row.
fn just_outside(frame: &Frame) -> [u32; 2] {
    let y = SIZE / 2;
    let x = (SIZE / 2..SIZE).find(|&x| frame.id(x, y) == 0).expect("the sphere ends");
    [x, y]
}

#[test]
fn selected_atoms_get_a_ring_and_the_hovered_one_a_paler_one() {
    let Some(ctx) = context() else { return };
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, RED)];
    let camera = framed_camera(Projection::Orthographic);
    let mut rig = Rig::new(&ctx, &atoms(&spheres), plain(Lighting::Classic));
    let before = rig.draw(&ctx, &camera, 1);
    let [x, y] = just_outside(&before);
    assert_near(before.rgb(x, y), BACKGROUND);

    rig.renderer.set_selection(&[1]);
    let selected = rig.draw(&ctx, &camera, 1);
    assert_near(selected.rgb(x, y), accent());
    // Inside, a tint toward the selection color; far away, nothing.
    assert_ne!(selected.center(), before.center());
    assert_near(selected.rgb(1, 1), BACKGROUND);

    rig.renderer.set_selection(&[]);
    rig.renderer.set_hovered(Picked::Sphere(0));
    let hovered = rig.draw(&ctx, &camera, 1);
    let ring = hovered.rgb(x, y);
    assert!(ring != BACKGROUND && ring != accent(), "hover ring {ring:?}");
    assert!(ring.iter().all(|&c| c > 100), "a pale ring, got {ring:?}");

    rig.renderer.set_hovered(Picked::Nothing);
    assert_eq!(rig.draw(&ctx, &camera, 1).pixels, before.pixels);
}

#[test]
fn changed_marks_restart_only_their_pixels() {
    let Some(ctx) = context() else { return };
    let spheres = [
        SphereInstance::new(Vec3::new(-1.2, 0.0, 0.0), 0.6, RED),
        SphereInstance::new(Vec3::new(1.2, 0.0, 0.0), 0.6, BLUE),
    ];
    let settings = RenderSettings { background: BACKGROUND, ..RenderSettings::default() };
    let camera = framed_camera(Projection::Orthographic);
    let mut rig = Rig::new(&ctx, &atoms(&spheres), settings);
    let converged = rig.draw(&ctx, &camera, ACCUMULATED_FRAMES + 2);
    assert!(!rig.renderer.needs_more_frames());

    // Select the right sphere: its ring shows at once, while the left one
    // keeps its accumulated pixels.
    rig.renderer.set_selection(&[0b10]);
    let next = rig.draw(&ctx, &camera, 1);
    assert!(rig.renderer.needs_more_frames());
    let right = centroid(&converged, 2);
    let y = right[1];
    let ring_x = (right[0]..SIZE).find(|&x| converged.id(x, y) == 0).expect("edge") + 1;
    let ring = next.rgb(ring_x, y);
    let target = accent();
    assert!(
        ring.iter().zip(target).all(|(&a, b)| a.abs_diff(b) <= 24),
        "ring {ring:?}, expected about {target:?}"
    );
    let [lx, ly] = centroid(&converged, 1);
    for (dx, dy) in [(0, 0), (3, 2), (-4, 1)] {
        let (px, py) = (lx.wrapping_add_signed(dx), ly.wrapping_add_signed(dy));
        assert_near(next.rgb(px, py), converged.rgb(px, py));
    }
}

#[test]
fn labels_at_points_draw_over_everything_in_their_color() {
    let Some(ctx) = context() else { return };
    let camera = framed_camera(Projection::Perspective);
    let settings = RenderSettings {
        label_size: 40.0,
        point_label_color: [255, 0, 255],
        ..plain(Lighting::Classic)
    };
    // The point is inside the sphere, where a label on an atom would hide.
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, BLUE)];
    let mut rig = Rig::new(&ctx, &atoms(&spheres), settings);
    let plain_frame = rig.draw(&ctx, &camera, 1);
    rig.renderer.set_point_labels(&ctx.device, &ctx.queue, [(Vec3::ZERO, "W")]);
    assert_eq!(rig.renderer.label_glyph_count(), 1);
    let labelled = rig.draw(&ctx, &camera, 1);
    let magenta = labelled
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 200 && p[1] < 90 && p[2] > 200)
        .count();
    assert!(magenta > 30, "only {magenta} pixels in the label color");
    assert_eq!(labelled.ids, plain_frame.ids);
    // Both kinds of labels live together; clearing one keeps the other.
    rig.renderer.set_labels(&ctx.device, &ctx.queue, [(0, "W")]);
    assert_eq!(rig.renderer.label_glyph_count(), 2);
    rig.renderer.set_point_labels(&ctx.device, &ctx.queue, []);
    assert_eq!(rig.renderer.label_glyph_count(), 1);
    rig.renderer.set_labels(&ctx.device, &ctx.queue, []);
    assert_eq!(rig.draw(&ctx, &camera, 1).pixels, plain_frame.pixels);
}

#[test]
fn labels_draw_text_on_their_atom_unless_something_is_in_front() {
    let Some(ctx) = context() else { return };
    let camera = framed_camera(Projection::Perspective);
    let (_, _, forward) = camera.basis();
    let settings = RenderSettings { label_size: 40.0, ..plain(Lighting::Classic) };
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, BLUE)];
    let mut rig = Rig::new(&ctx, &atoms(&spheres), settings);
    let plain_frame = rig.draw(&ctx, &camera, 1);
    rig.renderer.set_labels(&ctx.device, &ctx.queue, [(0, "W")]);
    assert_eq!(rig.renderer.label_glyph_count(), 1);
    let labelled = rig.draw(&ctx, &camera, 1);
    let changed = |a: &Frame, b: &Frame| {
        a.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.pixels.as_chunks::<4>().0)
            .filter(|(p, q)| p != q)
            .count()
    };
    let text_pixels = changed(&plain_frame, &labelled);
    assert!(text_pixels > 100, "only {text_pixels} pixels of text");
    // Labels stay out of the id buffer.
    assert_eq!(labelled.ids, plain_frame.ids);
    // Text near the center, none in the corners.
    assert_near(labelled.rgb(1, 1), BACKGROUND);
    rig.renderer.set_labels(&ctx.device, &ctx.queue, []);
    assert_eq!(rig.draw(&ctx, &camera, 1).pixels, plain_frame.pixels);

    // A sphere between the eye and the labelled one hides the text.
    let spheres =
        [SphereInstance::new(Vec3::ZERO, 0.6, BLUE), SphereInstance::new(-2.0 * forward, 0.9, RED)];
    let mut rig = Rig::new(&ctx, &atoms(&spheres), settings);
    let hidden_plain = rig.draw(&ctx, &camera, 1);
    rig.renderer.set_labels(&ctx.device, &ctx.queue, [(0, "W")]);
    let hidden = rig.draw(&ctx, &camera, 1);
    assert_eq!(changed(&hidden_plain, &hidden), 0);
}

/// A square of two triangles in the plane y = `y` (facing the front view),
/// from −`half` to `half` in x and z, with only its outline drawn as edges.
fn square(y: f32, half: f32, color: [u8; 3], opacity: f32) -> [TriangleInstance; 2] {
    let p = |x: f32, z: f32| Vec3::new(x * half, y, z * half);
    let (ab, bc, ca) =
        (TriangleInstance::EDGE_AB, TriangleInstance::EDGE_BC, TriangleInstance::EDGE_CA);
    [
        TriangleInstance::new([p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)], color, opacity)
            .with_edges(ab | bc, GREEN),
        TriangleInstance::new([p(-1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)], color, opacity)
            .with_edges(bc | ca, GREEN),
    ]
}

#[test]
fn opaque_meshes_are_lit_picked_and_outlined() {
    let Some(ctx) = context() else { return };
    let triangles = square(0.0, 1.5, RED, 1.0).map(|t| t.with_object(5));
    let scene = Scene { triangles: &triangles, ..Scene::default() };
    let settings = RenderSettings { line_width: 3.0, ..plain(Lighting::Classic) };
    for projection in PROJECTIONS {
        let frame = render(&ctx, &scene, &framed_camera(projection), settings);
        let mid = SIZE / 2;
        // The diagonal between the two triangles is not an edge.
        assert!(is_reddish(frame.center()), "{projection:?}: {:?}", frame.center());
        assert_eq!(frame.id(mid, mid), MESH_ID | 5, "{projection:?}");
        assert_eq!(Picked::from_id(MESH_ID | 5), Picked::Mesh(5));
        let first = (0..SIZE).find(|&x| frame.id(x, mid) != 0).expect("the square shows");
        assert_near(frame.rgb(first, mid), GREEN);
        assert!(is_reddish(frame.rgb(first + 4, mid)), "{projection:?}: inside the outline");

        let hidden = RenderSettings { show_meshes: false, ..settings };
        let frame = render(&ctx, &scene, &framed_camera(projection), hidden);
        assert!(frame.ids.iter().all(|&id| id == 0));
    }
}

#[test]
fn translucent_meshes_tint_what_lies_behind_and_let_clicks_through() {
    let Some(ctx) = context() else { return };
    // The eye looks along +y: the red square at y = −1.6 is in front of the atom.
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, BLUE)];
    let triangles = square(-1.6, 1.8, RED, 0.5).map(|t| t.with_edges(0, GREEN).with_object(3));
    let alone = render(
        &ctx,
        &atoms(&spheres),
        &framed_camera(Projection::Perspective),
        plain(Lighting::Classic),
    );
    for projection in PROJECTIONS {
        let scene = Scene { spheres: &spheres, triangles: &triangles, ..Scene::default() };
        let frame = render(&ctx, &scene, &framed_camera(projection), plain(Lighting::Classic));
        let [r, _, b] = frame.center();
        let [r0, _, b0] = alone.center();
        assert!(
            r > r0 + 40 && b + 20 < b0,
            "{projection:?}: {:?} over {:?}",
            frame.center(),
            alone.center()
        );
        assert_eq!(frame.id(SIZE / 2, SIZE / 2), 1, "{projection:?}: clicks reach the atom");
        let tinted = (0..SIZE * SIZE)
            .map(|i| (i % SIZE, i / SIZE))
            .filter(|&(x, y)| frame.id(x, y) == 0 && frame.rgb(x, y) != BACKGROUND)
            .count();
        assert!(tinted > 100, "{projection:?}: the square tints the background ({tinted} px)");
    }
}

#[test]
fn translucent_layers_blend_in_any_order_behind_opaque_atoms() {
    let Some(ctx) = context() else { return };
    let red = square(-1.4, 1.8, RED, 0.5);
    let green = square(-1.2, 1.8, GREEN, 0.5).map(|t| t.with_edges(0, GREEN));
    let red = red.map(|t| t.with_edges(0, GREEN));
    let one: Vec<_> = red.iter().chain(&green).copied().collect();
    let other: Vec<_> = green.iter().chain(&red).copied().collect();
    let camera = framed_camera(Projection::Perspective);
    let settings = plain(Lighting::Classic);
    let a = render(&ctx, &Scene { triangles: &one, ..Scene::default() }, &camera, settings);
    let b = render(&ctx, &Scene { triangles: &other, ..Scene::default() }, &camera, settings);
    for (pa, pb) in a.pixels.iter().zip(&b.pixels) {
        assert!(pa.abs_diff(*pb) <= 2, "draw order changes the image: {pa} vs {pb}");
    }
    // An atom in front hides squares behind it entirely.
    let spheres = [SphereInstance::new(Vec3::new(0.0, -3.0, 0.0), 0.8, BLUE)];
    let alone = render(&ctx, &atoms(&spheres), &camera, settings);
    let front = render(
        &ctx,
        &Scene { spheres: &spheres, triangles: &one, ..Scene::default() },
        &camera,
        settings,
    );
    assert_near(front.center(), alone.center());
}

/// A half float's value (no NaNs or infinities here).
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    sign * if exponent == 0 {
        mantissa * 2f32.powi(-24)
    } else {
        (1.0 + mantissa / 1024.0) * 2f32.powi(exponent - 15)
    }
}

/// Renders one frame into a half-float export target, or into `window` of
/// a larger image.
fn render_export(
    ctx: &GpuContext,
    renderer: &mut Renderer,
    camera: &OrbitCamera,
    size: (u32, u32),
    window: Option<ViewWindow>,
) -> Vec<[f32; 4]> {
    let target = ViewportTarget::for_export(&ctx.device, size.0, size.1);
    renderer.set_view_window(window);
    let mut encoder = ctx.device.create_command_encoder(&Default::default());
    renderer.render(&ctx.device, &ctx.queue, &mut encoder, &target, camera);
    ctx.queue.submit([encoder.finish()]);
    target.read_rgba16f(&ctx.device, &ctx.queue).into_iter().map(|p| p.map(half)).collect()
}

#[test]
fn tiles_put_together_the_whole_image() {
    let Some(ctx) = context() else { return };
    let spheres = [
        SphereInstance::new(Vec3::new(-0.8, 0.3, 0.0), 0.9, RED),
        SphereInstance::new(Vec3::new(0.9, -0.4, 0.2), 0.7, BLUE),
    ];
    let lines =
        [LineInstance::new(Vec3::new(-2.0, -1.2, 0.0), Vec3::new(2.0, 1.4, 0.0), GREEN)
            .dashed(4.0)];
    let scene = Scene { spheres: &spheres, lines: &lines, ..Scene::default() };
    for projection in PROJECTIONS {
        let camera = framed_camera(projection);
        let mut renderer = Renderer::new(&ctx.device);
        renderer.set_settings(plain(Lighting::Classic));
        renderer.set_scene(&ctx.device, &ctx.queue, &scene);
        let whole = render_export(&ctx, &mut renderer, &camera, (SIZE, SIZE), None);
        // The export target holds linear color.
        let bg = srgb_to_linear(BACKGROUND[0]) as f32;
        assert!((whole[0][0] - bg).abs() < 2e-3, "{} != {bg}", whole[0][0]);
        assert!(whole.iter().any(|p| p[0] > 0.3 && p[2] < 0.1), "no red sphere");
        let half_size = SIZE / 2;
        let mut stitched = vec![[0.0; 4]; (SIZE * SIZE) as usize];
        for (tx, ty) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let (x, y) = (tx * half_size, ty * half_size);
            let window = ViewWindow::tile((SIZE, SIZE), x.into(), y.into(), half_size, half_size);
            let tile =
                render_export(&ctx, &mut renderer, &camera, (half_size, half_size), Some(window));
            for row in 0..half_size {
                for column in 0..half_size {
                    stitched[((y + row) * SIZE + x + column) as usize] =
                        tile[(row * half_size + column) as usize];
                }
            }
        }
        let differ = whole
            .iter()
            .zip(&stitched)
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| (a - b).abs() > 0.02))
            .count();
        // Only pixels whose centers sit on an edge may come out either way.
        assert!(differ <= (SIZE * SIZE / 200) as usize, "{differ} pixels differ ({projection:?})");
    }
}

#[test]
fn larger_images_draw_pixel_sizes_larger() {
    let Some(ctx) = context() else { return };
    let lines = [LineInstance::new(Vec3::new(-10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0), GREEN)];
    let scene = Scene { lines: &lines, ..Scene::default() };
    let camera = framed_camera(Projection::Orthographic);
    let mut renderer = Renderer::new(&ctx.device);
    renderer.set_settings(RenderSettings { line_width: 3.0, ..plain(Lighting::Classic) });
    renderer.set_scene(&ctx.device, &ctx.queue, &scene);
    let green_rows = |renderer: &mut Renderer| {
        let image = render_export(&ctx, renderer, &camera, (SIZE, SIZE), None);
        (0..SIZE).filter(|&y| image[(y * SIZE + 10) as usize][1] > 0.3).count()
    };
    let thin = green_rows(&mut renderer);
    renderer.set_pixel_scale(3.0);
    let thick = green_rows(&mut renderer);
    assert!((2..=4).contains(&thin), "{thin} rows");
    assert!((3 * thin - 2..=3 * thin + 2).contains(&thick), "{thin} rows, then {thick}");
}
