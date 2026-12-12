//! The path tracer on the GPU: the scene, its materials and the light in
//! buffers; samples added up per pixel, a band of rows at a time so a
//! frame stays short; and the resolve into an image the raster view can
//! show or an export can read back.

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Vec3};
use mergen3d_render::{OrbitCamera, Projection, ViewWindow};
use wgpu::util::DeviceExt;

use crate::environment::{BakedEnvironment, Environment, Lighting};
use crate::material::Materials;
use crate::scene::PtScene;

/// The image the resolve writes: premultiplied, tone mapped (or linear).
pub const OUTPUT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// How a render is traced and resolved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceSettings {
    /// Surfaces a path bounces off at most.
    pub bounces: u32,
    /// Radius of the lens in Å; 0 keeps everything sharp (perspective only).
    pub aperture: f32,
    /// Distance from the eye that is sharp, in Å; `None`: the camera target.
    pub focus: Option<f32>,
    /// Multiplies the light before the tone curve, as in the raster view.
    pub exposure: f32,
    /// Filter the remaining noise.
    pub denoise: bool,
}

impl Default for TraceSettings {
    fn default() -> Self {
        Self { bounces: 6, aperture: 0.0, focus: None, exposure: 1.0, denoise: true }
    }
}

/// What the camera sees and which pixels are traced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceView {
    pub camera: OrbitCamera,
    pub width: u32,
    pub height: u32,
    /// A tile of a larger image ([`ViewWindow::tile`]); `None`: all of it.
    pub window: Option<ViewWindow>,
}

#[derive(Debug, thiserror::Error)]
pub enum TraceError {
    #[error(
        "the path tracer needs {needed} MB in one GPU buffer; this GPU allows {limit} MB \
         (hide some of the scene or use the raster view)"
    )]
    TooLarge { needed: u64, limit: u64 },
}

/// After a dispatch: the samples every pixel has, and whether this one
/// finished a pass over the image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TraceStep {
    pub samples: u32,
    pub pass_done: bool,
}

/// Mirrors `Params` in `pathtrace.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct Params {
    inv_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    map_x: [f32; 4],
    map_y: [f32; 4],
    map_z: [f32; 4],
    key: [f32; 4],
    key_radiance: [f32; 4],
    env: [f32; 4],
    size: [u32; 4],
    frame: [u32; 4],
    env_size: [u32; 4],
    scene: [f32; 4],
    offsets: [u32; 4],
    more_offsets: [u32; 4],
}

/// Mirrors `Resolve` in `resolve.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
struct Resolve {
    size: [u32; 4],
    values: [f32; 4],
    extra: [f32; 4],
}

/// À-trous passes, taps 1, 2, 4, 8 and 16 pixels apart: they reach 62
/// pixels, which tiles must overlap by.
pub const DENOISE_PASSES: u32 = 5;
pub const DENOISE_REACH: u32 = 2 * ((1 << DENOISE_PASSES) - 1);
/// How far luminance may differ between pixels that are blended, in
/// standard deviations of the noise; and depth, as a share per pixel.
const SIGMA_LUMINANCE: f32 = 4.0;
const SIGMA_DEPTH: f32 = 0.02;
/// Most samples per pixel in one dispatch.
const MOST_PER_DISPATCH: u32 = 16;
/// Ray offsets: this much per Å of coordinate.
const OFFSET_PER_COORDINATE: f32 = 3e-5;
/// Light after the first surface is capped at this luminance: fewer
/// fireflies, a little less light in bright caustics.
const FIREFLY_LIMIT: f32 = 16.0;

struct SceneBuffers {
    nodes: wgpu::Buffer,
    prims: wgpu::Buffer,
    tris: wgpu::Buffer,
    offsets: [u32; 4],
    more_offsets: [u32; 4],
    bond_radius: f32,
    split_at_surfaces: bool,
}

struct EnvBuffers {
    view: wgpu::TextureView,
    cdf: wgpu::Buffer,
    width: u32,
    height: u32,
    mean_weight: f32,
    key: Option<crate::KeyLight>,
}

/// Everything sized by the image.
struct Frame {
    width: u32,
    height: u32,
    accum: wgpu::Buffer,
    albedo: wgpu::Buffer,
    normal: wgpu::Buffer,
    output: wgpu::Texture,
    output_view: wgpu::TextureView,
    /// [t0 → t1, t1 → t0], both writing the output in `finish`.
    resolve_groups: [wgpu::BindGroup; 2],
}

pub struct PathTracer {
    trace_pipeline: wgpu::ComputePipeline,
    prepare_pipeline: wgpu::ComputePipeline,
    atrous_pipeline: wgpu::ComputePipeline,
    finish_pipeline: wgpu::ComputePipeline,
    trace_layout: wgpu::BindGroupLayout,
    resolve_layout: wgpu::BindGroupLayout,
    params: wgpu::Buffer,
    resolve_params: wgpu::Buffer,
    resolve_stride: u64,
    sampler: wgpu::Sampler,
    scene: SceneBuffers,
    materials: wgpu::Buffer,
    material_count: usize,
    env: EnvBuffers,
    environment: Environment,
    lighting: Lighting,
    frame: Option<Frame>,
    trace_group: Option<wgpu::BindGroup>,
    /// The parameters of the samples added up so far (without the band).
    base: Params,
    settings: TraceSettings,
    samples: u32,
    /// Next row of the pass under way (0: none under way).
    row: u32,
    clear: bool,
    /// Counts the times samples started over.
    generation: u64,
}

impl std::fmt::Debug for PathTracer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathTracer")
            .field("size", &self.frame.as_ref().map(|f| (f.width, f.height)))
            .field("samples", &self.samples)
            .field("settings", &self.settings)
            .field("lighting", &self.lighting)
            .finish_non_exhaustive()
    }
}

fn storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_texture(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: OUTPUT_FORMAT,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

fn texture(binding: u32, filterable: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn words_buffer(device: &wgpu::Device, label: &str, parts: &[&[u8]]) -> wgpu::Buffer {
    let size: usize = parts.iter().map(|p| p.len()).sum();
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: (size.max(16) as u64).next_multiple_of(4),
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: true,
    });
    {
        let mut mapped = buffer.slice(..).get_mapped_range_mut().expect("a new buffer is mapped");
        let mut at = 0;
        for part in parts {
            mapped.slice(at..at + part.len()).copy_from_slice(part);
            at += part.len();
        }
    }
    buffer.unmap();
    buffer
}

fn words(bytes: usize) -> u32 {
    u32::try_from(bytes / 4).expect("GPU buffers are under 16 GB")
}

impl PathTracer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let trace_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("path trace"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<Params>() as u64),
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, true),
                storage(3, true),
                storage(4, true),
                storage(5, true),
                texture(6, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                storage(8, false),
                storage(9, false),
                storage(10, false),
            ],
        });
        let resolve_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("path trace resolve"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(size_of::<Resolve>() as u64),
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, true),
                storage(3, true),
                texture(4, false),
                storage_texture(5),
                storage_texture(6),
            ],
        });
        let pipeline = |layout: &wgpu::BindGroupLayout, module: &wgpu::ShaderModule, entry| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let trace_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pathtrace.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("pathtrace.wgsl").into()),
        });
        let resolve_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("resolve.wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("resolve.wgsl").into()),
        });
        let alignment = u64::from(device.limits().min_uniform_buffer_offset_alignment);
        let resolve_stride = (size_of::<Resolve>() as u64).next_multiple_of(alignment);
        let empty = PtScene::default();
        let mut tracer = Self {
            trace_pipeline: pipeline(&trace_layout, &trace_module, "trace"),
            prepare_pipeline: pipeline(&resolve_layout, &resolve_module, "prepare"),
            atrous_pipeline: pipeline(&resolve_layout, &resolve_module, "atrous"),
            finish_pipeline: pipeline(&resolve_layout, &resolve_module, "finish"),
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("path trace params"),
                size: size_of::<Params>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            resolve_params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("path trace resolve params"),
                size: resolve_stride * u64::from(DENOISE_PASSES + 1),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            resolve_stride,
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("environment"),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            scene: Self::upload_scene(device, &empty),
            materials: Self::material_buffer(device, &Materials::default()),
            material_count: Materials::default().table().len(),
            env: Self::upload_environment(device, queue, &Lighting::default().bake()),
            environment: Environment::Studio,
            lighting: Lighting::default(),
            frame: None,
            trace_group: None,
            base: Params::default(),
            settings: TraceSettings::default(),
            samples: 0,
            row: 0,
            clear: true,
            generation: 0,
            trace_layout,
            resolve_layout,
        };
        tracer.reset();
        tracer
    }

    fn upload_scene(device: &wgpu::Device, scene: &PtScene) -> SceneBuffers {
        let refs: &[u8] = bytemuck::cast_slice(&scene.refs);
        let spheres: &[u8] = bytemuck::cast_slice(&scene.spheres);
        let bonds: &[u8] = bytemuck::cast_slice(&scene.bonds);
        let pies: &[u8] = bytemuck::cast_slice(&scene.pies);
        let arrows: &[u8] = bytemuck::cast_slice(&scene.arrows);
        let meshes: &[u8] = bytemuck::cast_slice(&scene.meshes);
        let surfaces: &[u8] = bytemuck::cast_slice(&scene.surfaces);
        let mut at = 0;
        let mut next = |len: usize| {
            let start = at;
            at += len;
            words(start)
        };
        let offsets = [next(refs.len()), next(spheres.len()), next(bonds.len()), next(pies.len())];
        let arrows_at = next(arrows.len());
        let more_offsets = [arrows_at, 0, words(meshes.len()), 0];
        let nodes = if scene.nodes.is_empty() {
            vec![crate::bvh::GpuNode::empty()]
        } else {
            scene.nodes.clone()
        };
        SceneBuffers {
            nodes: words_buffer(device, "path trace nodes", &[bytemuck::cast_slice(&nodes)]),
            prims: words_buffer(
                device,
                "path trace primitives",
                &[refs, spheres, bonds, pies, arrows],
            ),
            tris: words_buffer(device, "path trace triangles", &[meshes, surfaces]),
            offsets,
            more_offsets,
            bond_radius: scene.bond_radius,
            split_at_surfaces: scene.split_at_surfaces,
        }
    }

    fn material_buffer(device: &wgpu::Device, materials: &Materials) -> wgpu::Buffer {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("path trace materials"),
            contents: bytemuck::cast_slice(&materials.table()),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        })
    }

    fn upload_environment(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        baked: &BakedEnvironment,
    ) -> EnvBuffers {
        let size = wgpu::Extent3d {
            width: baked.width as u32,
            height: baked.height as u32,
            depth_or_array_layers: 1,
        };
        let texels: Vec<[u16; 4]> = baked
            .texels
            .iter()
            .map(|c| {
                let h = |v: f32| half::f16::from_f32(v.clamp(0.0, 65000.0)).to_bits();
                [h(c[0]), h(c[1]), h(c[2]), half::f16::ONE.to_bits()]
            })
            .collect();
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("environment"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::cast_slice(&texels),
        );
        let cdf: Vec<f32> = baked.marginal.iter().chain(&baked.conditional).copied().collect();
        EnvBuffers {
            view: texture.create_view(&Default::default()),
            cdf: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("environment tables"),
                contents: bytemuck::cast_slice(&cdf),
                usage: wgpu::BufferUsages::STORAGE,
            }),
            width: size.width,
            height: size.height,
            mean_weight: baked.mean_weight,
            key: baked.key,
        }
    }

    /// Takes a new scene; samples start over.
    pub fn set_scene(&mut self, device: &wgpu::Device, scene: &PtScene) -> Result<(), TraceError> {
        let limit =
            device.limits().max_storage_buffer_binding_size.min(device.limits().max_buffer_size);
        let prims = 4 * (scene.refs.len() + 2 * scene.bonds.len() + scene.pies.len())
            + 32 * (scene.spheres.len() + scene.arrows.len());
        let tris = 48 * scene.meshes.len() + 32 * scene.surfaces.len();
        let needed = [64 * scene.nodes.len(), prims, tris].into_iter().max().unwrap_or(0) as u64;
        if needed > limit {
            return Err(TraceError::TooLarge {
                needed: needed.div_ceil(1 << 20),
                limit: limit >> 20,
            });
        }
        self.scene = Self::upload_scene(device, scene);
        self.trace_group = None;
        self.reset();
        Ok(())
    }

    /// Materials of the kinds and elements; samples start over if they changed.
    pub fn set_materials(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        materials: &Materials,
    ) {
        let table = materials.table();
        if table.len() > self.material_count {
            self.materials = Self::material_buffer(device, materials);
            self.trace_group = None;
        } else {
            queue.write_buffer(&self.materials, 0, bytemuck::cast_slice(&table));
        }
        self.material_count = self.material_count.max(table.len());
        self.reset();
    }

    pub fn lighting(&self) -> &Lighting {
        &self.lighting
    }

    /// Light; the environment is baked again only if it changed.
    pub fn set_lighting(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lighting: &Lighting,
    ) {
        if *lighting == self.lighting {
            return;
        }
        if lighting.environment != self.environment {
            self.env = Self::upload_environment(device, queue, &lighting.bake());
            self.environment = lighting.environment.clone();
            self.trace_group = None;
        }
        self.lighting = lighting.clone();
        self.reset();
    }

    /// Adds up samples again from none.
    pub fn reset(&mut self) {
        self.samples = 0;
        self.row = 0;
        self.clear = true;
        self.generation += 1;
    }

    /// Changes each time samples start over: an image resolved with the
    /// same generation and samples is still current.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Samples every pixel has.
    pub fn samples(&self) -> u32 {
        self.samples
    }

    pub fn settings(&self) -> TraceSettings {
        self.settings
    }

    /// The resolved image, once [`resolve`](Self::resolve) has run.
    pub fn output(&self) -> Option<(&wgpu::Texture, &wgpu::TextureView)> {
        self.frame.as_ref().map(|f| (&f.output, &f.output_view))
    }

    /// Sets the camera, image size and settings; samples start over if
    /// anything but exposure or denoising changed.
    pub fn set_view(&mut self, device: &wgpu::Device, view: &TraceView, settings: &TraceSettings) {
        let (width, height) = (view.width.max(1), view.height.max(1));
        if self.frame.as_ref().is_none_or(|f| (f.width, f.height) != (width, height)) {
            self.frame = Some(self.make_frame(device, width, height));
            self.trace_group = None;
            self.reset();
        }
        let base = self.params(view, settings, width, height);
        if base != self.base {
            self.base = base;
            self.reset();
        }
        self.settings = *settings;
    }

    fn params(
        &self,
        view: &TraceView,
        settings: &TraceSettings,
        width: u32,
        height: u32,
    ) -> Params {
        let camera = &view.camera;
        let aspect = view.window.map_or(width as f32 / height as f32, |w| w.aspect);
        let mut projection = camera.projection_matrix(aspect);
        if let Some(window) = view.window {
            projection = window.matrix() * projection;
        }
        let world_to_view = camera.view_matrix();
        let inv_view_proj = (projection * world_to_view).inverse();
        let (right, up, forward) = camera.basis();
        let orthographic = camera.projection == Projection::Orthographic;
        let lens = if orthographic { 0.0 } else { settings.aperture.max(0.0) };
        let focus = settings.focus.unwrap_or(camera.distance).max(1e-3);
        let map = self.lighting.map_from_world(Mat3::from_mat4(world_to_view));
        let row = |v: Vec3| [v.x, v.y, v.z, 0.0];
        let intensity = self.lighting.intensity.max(0.0);
        let env_light = std::f32::consts::PI * self.env.mean_weight * std::f32::consts::FRAC_PI_2;
        let (key, key_radiance) = match self.env.key {
            Some(key) => {
                let solid_angle = 2.0 * std::f32::consts::PI * (1.0 - key.cos_radius);
                let power = key.radiance.dot(Vec3::new(0.2126, 0.7152, 0.0722)) * solid_angle;
                let chance = (power / (power + env_light)).clamp(0.1, 0.9);
                let k = key.direction;
                let r = key.radiance * intensity;
                ([k.x, k.y, k.z, key.cos_radius], [r.x, r.y, r.z, chance])
            }
            None => ([0.0, 0.0, 1.0, 1.0], [0.0; 4]),
        };
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        Params {
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            eye: {
                let e = camera.eye();
                [e.x, e.y, e.z, flag(orthographic)]
            },
            right: [right.x, right.y, right.z, lens],
            up: [up.x, up.y, up.z, focus],
            forward: row(forward),
            map_x: row(map.row(0)),
            map_y: row(map.row(1)),
            map_z: row(map.row(2)),
            key,
            key_radiance,
            env: [
                intensity,
                flag(self.lighting.show_environment),
                self.env.mean_weight,
                flag(!self.lighting.environment.follows_camera()),
            ],
            size: [width, height, 0, 0],
            frame: [0, 0, 0, settings.bounces.clamp(1, 64)],
            env_size: [self.env.width, self.env.height, 0, 0],
            scene: [
                self.scene.bond_radius,
                flag(self.scene.split_at_surfaces),
                OFFSET_PER_COORDINATE,
                FIREFLY_LIMIT,
            ],
            offsets: self.scene.offsets,
            more_offsets: self.scene.more_offsets,
        }
    }

    fn make_frame(&self, device: &wgpu::Device, width: u32, height: u32) -> Frame {
        let pixels = u64::from(width) * u64::from(height);
        let buffer = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: pixels * 16,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let image = |label, extra| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: OUTPUT_FORMAT,
                usage: wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | extra,
                view_formats: &[],
            })
        };
        let accum = buffer("path trace samples");
        let albedo = buffer("path trace albedo");
        let normal = buffer("path trace normals");
        let lighting = [
            image("lighting 0", wgpu::TextureUsages::empty()),
            image("lighting 1", wgpu::TextureUsages::empty()),
        ];
        let lighting_views = lighting.each_ref().map(|t| t.create_view(&Default::default()));
        let output = image("path traced", wgpu::TextureUsages::COPY_SRC);
        let output_view = output.create_view(&Default::default());
        let group = |input: &wgpu::TextureView, out: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("path trace resolve"),
                layout: &self.resolve_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &self.resolve_params,
                            offset: 0,
                            size: wgpu::BufferSize::new(size_of::<Resolve>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry { binding: 1, resource: accum.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: albedo.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 3, resource: normal.as_entire_binding() },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(input),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(out),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                ],
            })
        };
        let resolve_groups = [
            group(&lighting_views[0], &lighting_views[1]),
            group(&lighting_views[1], &lighting_views[0]),
        ];
        Frame { width, height, accum, albedo, normal, output, output_view, resolve_groups }
    }

    fn trace_group(&mut self, device: &wgpu::Device) -> Option<&wgpu::BindGroup> {
        let frame = self.frame.as_ref()?;
        if self.trace_group.is_none() {
            let entries = [
                self.params.as_entire_binding(),
                self.scene.nodes.as_entire_binding(),
                self.scene.prims.as_entire_binding(),
                self.scene.tris.as_entire_binding(),
                self.materials.as_entire_binding(),
                self.env.cdf.as_entire_binding(),
                wgpu::BindingResource::TextureView(&self.env.view),
                wgpu::BindingResource::Sampler(&self.sampler),
                frame.accum.as_entire_binding(),
                frame.albedo.as_entire_binding(),
                frame.normal.as_entire_binding(),
            ];
            let entries: Vec<wgpu::BindGroupEntry> = entries
                .into_iter()
                .enumerate()
                .map(|(binding, resource)| wgpu::BindGroupEntry {
                    binding: binding as u32,
                    resource,
                })
                .collect();
            self.trace_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("path trace"),
                layout: &self.trace_layout,
                entries: &entries,
            }));
        }
        self.trace_group.as_ref()
    }

    /// Traces about `budget` samples (pixels × samples per pixel): a band of
    /// rows, or, for small images, the whole image several times. Submits
    /// its own commands.
    pub fn trace(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, budget: u64) -> TraceStep {
        let Some(frame) = self.frame.as_ref() else {
            return TraceStep::default();
        };
        let (width, height) = (frame.width, frame.height);
        let pixels = u64::from(width) * u64::from(height);
        let (first, last, per_pixel) = if self.row == 0 && budget >= 2 * pixels {
            let per_pixel = (budget / pixels).min(u64::from(MOST_PER_DISPATCH)) as u32;
            (0, height, per_pixel)
        } else {
            let rows = (budget / u64::from(width)).clamp(8, u64::from(height)) as u32;
            let rows = rows.next_multiple_of(8).min(height - self.row);
            (self.row, self.row + rows, 1)
        };
        let mut params = self.base;
        params.size[2] = first;
        params.size[3] = last;
        params.frame[0] = self.samples;
        params.frame[1] = per_pixel;
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let clear = std::mem::take(&mut self.clear);
        let mut encoder = device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("path trace") });
        if clear {
            let frame = self.frame.as_ref().expect("checked above");
            for buffer in [&frame.accum, &frame.albedo, &frame.normal] {
                encoder.clear_buffer(buffer, 0, None);
            }
        }
        let group = self.trace_group(device).expect("a frame exists").clone();
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("path trace"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.trace_pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), (last - first).div_ceil(8), 1);
        }
        queue.submit([encoder.finish()]);
        let pass_done = last >= height;
        if pass_done {
            self.samples += per_pixel;
            self.row = 0;
        } else {
            self.row = last;
        }
        TraceStep { samples: self.samples, pass_done }
    }

    /// Turns the samples so far into the output image: tone mapped, or
    /// linear light for OpenEXR files. Needs one full pass.
    pub fn resolve(&self, device: &wgpu::Device, queue: &wgpu::Queue, linear: bool) -> bool {
        let Some(frame) = self.frame.as_ref() else {
            return false;
        };
        if self.samples == 0 {
            return false;
        }
        let denoise = self.settings.denoise;
        let inv = 1.0 / self.samples as f32;
        let slot = |step: u32| Resolve {
            size: [frame.width, frame.height, step, u32::from(linear)],
            values: [inv, self.settings.exposure, SIGMA_LUMINANCE, SIGMA_DEPTH],
            extra: [1.0 / (self.samples + 1) as f32, self.row as f32, 0.0, 0.0],
        };
        let mut bytes = vec![0u8; self.resolve_stride as usize * (DENOISE_PASSES as usize + 1)];
        for i in 0..=DENOISE_PASSES {
            let at = self.resolve_stride as usize * i as usize;
            let value = slot(if i == 0 { 0 } else { 1 << (i - 1) });
            bytes[at..at + size_of::<Resolve>()].copy_from_slice(bytemuck::bytes_of(&value));
        }
        queue.write_buffer(&self.resolve_params, 0, &bytes);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("path trace resolve"),
        });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("path trace resolve"),
                timestamp_writes: None,
            });
            let groups = (frame.width.div_ceil(8), frame.height.div_ceil(8));
            let offset = |i: u32| (self.resolve_stride * u64::from(i)) as u32;
            // Prepare writes lighting 0 (group 1: t1 → t0).
            pass.set_pipeline(&self.prepare_pipeline);
            pass.set_bind_group(0, &frame.resolve_groups[1], &[offset(0)]);
            pass.dispatch_workgroups(groups.0, groups.1, 1);
            let mut current = 0;
            if denoise {
                pass.set_pipeline(&self.atrous_pipeline);
                for i in 1..=DENOISE_PASSES {
                    pass.set_bind_group(0, &frame.resolve_groups[current], &[offset(i)]);
                    pass.dispatch_workgroups(groups.0, groups.1, 1);
                    current = 1 - current;
                }
            }
            // Finish reads the latest lighting.
            pass.set_pipeline(&self.finish_pipeline);
            pass.set_bind_group(0, &frame.resolve_groups[current], &[offset(0)]);
            pass.dispatch_workgroups(groups.0, groups.1, 1);
        }
        queue.submit([encoder.finish()]);
        true
    }

    /// Reads the output image back: RGBA, premultiplied, from the top row.
    pub fn read_output(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<[f32; 4]> {
        let Some(frame) = self.frame.as_ref() else {
            return Vec::new();
        };
        let bytes = mergen3d_render::read_texture(
            device,
            queue,
            &frame.output,
            frame.width,
            frame.height,
            8,
        );
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|t| {
                let h = |i: usize| half::f16::from_le_bytes([t[i], t[i + 1]]).to_f32();
                [h(0), h(2), h(4), h(6)]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shaders_pass_naga_validation() {
        for (name, source) in [
            ("pathtrace.wgsl", include_str!("pathtrace.wgsl")),
            ("resolve.wgsl", include_str!("resolve.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
        }
    }
}
