//! Path traces small scenes on the GPU and checks the light that comes out.
//!
//! Without a GPU adapter these tests skip, unless `MERGEN3D_REQUIRE_GPU` is
//! set (CI sets it and provides a software adapter: WARP or lavapipe).

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use glam::Vec3;
use mergen3d_pathtracer::{
    EnvImage, Environment, Finish, Lighting, Material, Materials, ObjectKind, PathTracer, PtScene,
    SceneInput, TraceSettings, TraceView,
};
use mergen3d_render::{
    ArrowInstance, BondInstance, GpuContext, OrbitCamera, Projection, RenderSettings,
    SceneGeometry, SphereInstance, TriangleInstance,
};

fn context() -> Option<MutexGuard<'static, GpuContext>> {
    static GPU: OnceLock<Result<Mutex<GpuContext>, String>> = OnceLock::new();
    let gpu = GPU.get_or_init(|| {
        pollster::block_on(GpuContext::headless()).map(Mutex::new).map_err(|e| e.to_string())
    });
    match gpu {
        Ok(ctx) => Some(ctx.lock().unwrap_or_else(PoisonError::into_inner)),
        Err(err) if std::env::var_os("MERGEN3D_REQUIRE_GPU").is_none() => {
            eprintln!("skipping GPU test: {err}");
            None
        }
        Err(err) => panic!("no GPU adapter: {err}"),
    }
}

/// Light of the same radiance from every direction.
fn uniform_light(radiance: f32) -> Lighting {
    let image =
        EnvImage { width: 16, height: 8, pixels: vec![[radiance; 3]; 128], path: "uniform".into() };
    Lighting {
        environment: Environment::Image(Arc::new(image)),
        intensity: 1.0,
        rotation: 0.0,
        show_environment: true,
    }
}

fn front_camera(distance: f32, half_height: f32, projection: Projection) -> OrbitCamera {
    OrbitCamera {
        target: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
        distance,
        fov_y: 2.0 * (half_height / distance).atan(),
        projection,
        scene_radius: 3.0,
    }
}

struct Render {
    size: u32,
    camera: OrbitCamera,
    lighting: Lighting,
    materials: Materials,
    samples: u32,
    denoise: bool,
    linear: bool,
}

/// Traces until every pixel has `samples` and reads the image back.
fn render(ctx: &GpuContext, scene: &PtScene, r: &Render) -> Vec<[f32; 4]> {
    let (device, queue) = (&ctx.device, &ctx.queue);
    let mut tracer = PathTracer::new(device, queue);
    tracer.set_scene(device, scene).expect("the scene fits");
    tracer.set_materials(device, queue, &r.materials);
    tracer.set_lighting(device, queue, &r.lighting);
    let settings = TraceSettings { bounces: 8, denoise: r.denoise, ..TraceSettings::default() };
    let view = TraceView { camera: r.camera, width: r.size, height: r.size, window: None };
    tracer.set_view(device, &view, &settings);
    let pixels = u64::from(r.size * r.size);
    while tracer.samples() < r.samples {
        let left = u64::from(r.samples - tracer.samples());
        tracer.trace(device, queue, pixels * left.min(16));
    }
    assert_eq!(tracer.samples(), r.samples);
    assert!(tracer.resolve(device, queue, r.linear));
    let image = tracer.read_output(device, queue);
    assert_eq!(image.len(), (r.size * r.size) as usize);
    image
}

fn one_sphere(color: [u8; 3]) -> PtScene {
    let spheres = [SphereInstance::new(Vec3::ZERO, 1.0, color)];
    PtScene::build(&SceneInput {
        geometry: SceneGeometry { spheres: &spheres, ..Default::default() },
        surfaces: &[],
        settings: RenderSettings { atom_scale: 1.0, ..RenderSettings::default() },
        sphere_materials: &[],
    })
}

fn with_atoms(material: Material) -> Materials {
    let mut materials = Materials::default();
    materials.set(ObjectKind::Atoms, material);
    materials
}

fn mean(values: impl Iterator<Item = f32>) -> f32 {
    let (sum, n) = values.fold((0.0, 0), |(s, n), v| (s + v, n + 1));
    sum / n as f32
}

/// A white object in light that is the same from everywhere cannot be
/// seen: what it does not absorb it sends on, and the light around it
/// is the same. Each material must give back the light it gets.
#[test]
fn white_objects_vanish_in_a_white_furnace() {
    let Some(ctx) = context() else { return };
    let scene = one_sphere([255, 255, 255]);
    let size = 32;
    let center = |image: &[[f32; 4]]| {
        // Pixels well inside the sphere (radius 8 px at the center).
        let mut inside = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let (dx, dy) = (x as f32 + 0.5 - 16.0, y as f32 + 0.5 - 16.0);
                if dx * dx + dy * dy < 36.0 {
                    inside.push(image[(y * size + x) as usize]);
                }
            }
        }
        inside
    };
    for (material, tolerance) in [
        (Material::new(Finish::Matte, 0.5), 0.02),
        (Material::new(Finish::Metal, 0.2), 0.04),
        (Material::new(Finish::Glass, 0.0), 0.03),
        (Material::new(Finish::Glass, 0.3), 0.05),
    ] {
        let image = render(
            &ctx,
            &scene,
            &Render {
                size,
                // The sphere spans half the image.
                camera: front_camera(10.0, 2.0, Projection::Orthographic),
                lighting: uniform_light(0.5),
                materials: with_atoms(material),
                samples: 128,
                denoise: false,
                linear: true,
            },
        );
        let inside = center(&image);
        assert!(inside.len() > 100);
        let m = mean(inside.iter().map(|p| (p[0] + p[1] + p[2]) / 3.0));
        assert!((m - 0.5).abs() < 0.5 * tolerance, "{material:?}: mean {m}, should be 0.5");
        assert!(inside.iter().all(|p| p[3] == 1.0));
        let background = mean(image.iter().take(size as usize).map(|p| p[1]));
        assert!((background - 0.5).abs() < 0.01, "{material:?}: the background is {background}");
    }
}

/// Atoms, a bond, an arrow and a triangle cover the pixels they should.
#[test]
fn shapes_cover_their_outlines() {
    let Some(ctx) = context() else { return };
    // Front view: x right, z up; 64 pixels across 4 Å, 16 per Å.
    let spheres = [
        SphereInstance::new(Vec3::new(-1.2, 0.0, 0.0), 0.5, [230, 40, 40]),
        SphereInstance::new(Vec3::new(1.2, 0.0, 0.0), 0.5, [40, 60, 230]),
    ];
    let bonds = [BondInstance { spheres: [0, 1] }];
    let arrows = [ArrowInstance::new(
        Vec3::new(-1.5, 0.0, -1.2),
        Vec3::new(0.5, 0.0, -1.2),
        0.08,
        [40, 220, 60],
    )];
    let triangles = [TriangleInstance::new(
        [Vec3::new(0.6, 0.0, 0.8), Vec3::new(1.8, 0.0, 0.8), Vec3::new(0.6, 0.0, 1.8)],
        [200, 200, 200],
        1.0,
    )];
    let scene = PtScene::build(&SceneInput {
        geometry: SceneGeometry {
            spheres: &spheres,
            bonds: &bonds,
            arrows: &arrows,
            triangles: &triangles,
            ..Default::default()
        },
        surfaces: &[],
        settings: RenderSettings {
            atom_scale: 1.0,
            bond_radius: 0.15,
            ..RenderSettings::default()
        },
        sphere_materials: &[],
    });
    assert_eq!(scene.stats.primitives, 5);
    let size = 64;
    let image = render(
        &ctx,
        &scene,
        &Render {
            size,
            camera: front_camera(10.0, 2.0, Projection::Orthographic),
            lighting: Lighting::default(),
            materials: Materials::default(),
            samples: 16,
            denoise: false,
            linear: false,
        },
    );
    let alpha = |x: f32, z: f32| {
        let px = ((x + 2.0) * 16.0) as usize;
        let py = ((2.0 - z) * 16.0) as usize;
        image[py * size as usize + px][3]
    };
    let covered = [
        ("left atom", -1.2, 0.0),
        ("right atom edge", 1.2 + 0.45, 0.0),
        ("bond middle", 0.0, 0.1),
        ("arrow shaft", -1.0, -1.2),
        // Past the neck (x 0.06), wider than the shaft.
        ("arrow head", 0.1, -1.2 + 0.06),
        ("arrow head below", 0.1, -1.2 - 0.06),
        ("triangle", 0.8, 1.0),
    ];
    for (name, x, z) in covered {
        assert!(alpha(x, z) > 0.99, "{name} at ({x}, {z}) is not covered: {}", alpha(x, z));
    }
    let empty = [
        ("above the bond", 0.0, 0.25),
        ("beside the left atom", -1.2 - 0.6, 0.0),
        ("beyond the arrow tip", 0.6, -1.2),
        ("past the triangle's slope", 1.5, 1.5),
        ("corner", -1.9, 1.9),
    ];
    for (name, x, z) in empty {
        assert!(alpha(x, z) < 0.01, "{name} at ({x}, {z}) is covered: {}", alpha(x, z));
    }
    // Lit: the red atom is red, and nothing is blown out.
    let p = image[32 * size as usize + ((-1.2f32 + 2.0) * 16.0) as usize];
    assert!(p[0] > 2.0 * p[1] && p[0] > 0.05, "the left atom should be red: {p:?}");
    assert!(image.iter().all(|p| p.iter().all(|c| c.is_finite() && *c <= 1.0)));
}

/// With few samples, the filtered image is closer to a converged one than
/// the raw samples are.
#[test]
fn the_denoiser_brings_few_samples_near_many() {
    let Some(ctx) = context() else { return };
    let scene = one_sphere([200, 180, 120]);
    let base = Render {
        size: 48,
        camera: front_camera(8.0, 1.6, Projection::Perspective),
        lighting: Lighting::default(),
        materials: with_atoms(Material::new(Finish::Matte, 0.5)),
        samples: 256,
        denoise: false,
        linear: true,
    };
    let reference = render(&ctx, &scene, &base);
    let raw = render(&ctx, &scene, &Render { samples: 4, ..base.clone() });
    let filtered = render(&ctx, &scene, &Render { samples: 4, denoise: true, ..base.clone() });
    let error = |image: &[[f32; 4]]| {
        let sum: f32 = image
            .iter()
            .zip(&reference)
            .map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f32>())
            .sum();
        (sum / image.len() as f32).sqrt()
    };
    let (raw_error, filtered_error) = (error(&raw), error(&filtered));
    assert!(
        filtered_error < 0.6 * raw_error,
        "denoised error {filtered_error} should be well under the raw {raw_error}"
    );
    // Coverage is kept: the background stays empty and the sphere solid.
    let at = |image: &[[f32; 4]], x: usize, y: usize| image[y * 48 + x][3];
    assert_eq!(at(&filtered, 1, 1), 0.0);
    assert_eq!(at(&filtered, 24, 24), 1.0);
}

impl Clone for Render {
    fn clone(&self) -> Self {
        Self {
            size: self.size,
            camera: self.camera,
            lighting: self.lighting.clone(),
            materials: self.materials.clone(),
            samples: self.samples,
            denoise: self.denoise,
            linear: self.linear,
        }
    }
}
