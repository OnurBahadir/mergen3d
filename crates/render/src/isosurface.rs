//! Isosurfaces on the GPU: a grid as a 3D texture, marching cubes in a
//! compute pass (`isosurface.wgsl`) into one vertex buffer per surface, and
//! those drawn by `surface.wgsl`.

use std::borrow::Cow;
use std::sync::mpsc;

use glam::{Mat3, Mat4, Vec3};
use rayon::prelude::*;

const MARCH: &str = include_str!("isosurface.wgsl");

/// Bytes a grid may take on the GPU before it is stored as half floats,
/// then before it is thinned out.
pub const VOLUME_BUDGET: u64 = 1 << 30;

/// Cells per workgroup along each axis (as in `isosurface.wgsl`).
const GROUP: u32 = 4;

/// How a grid goes to the GPU: as half floats, and keeping every
/// `factor`-th point along each axis (1: all).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeFit {
    pub half: bool,
    pub factor: usize,
}

impl VolumeFit {
    /// How a grid of `dims` points fits in `budget` bytes with at most
    /// `max_dim` points along an axis: thinned by the smallest factor that
    /// fits, as full floats if they fit, else as half floats.
    pub fn new(dims: [usize; 3], periodic: bool, max_dim: u32, budget: u64) -> Self {
        let max_dim = max_dim as usize;
        let thinned = |factor: usize| -> [usize; 3] {
            dims.map(|n| {
                if factor == 1 {
                    n
                } else if periodic {
                    n.div_ceil(factor)
                } else {
                    n.saturating_sub(1).div_ceil(factor) + 1
                }
            })
        };
        let bytes =
            |d: [usize; 3], texel: u64| d.iter().map(|&n| n as u64).product::<u64>() * texel;
        let largest = dims.iter().copied().max().unwrap_or(1).max(1);
        for factor in 1..=largest {
            let d = thinned(factor);
            if d.iter().any(|&n| n > max_dim) {
                continue;
            }
            if bytes(d, 4) <= budget {
                return Self { half: false, factor };
            }
            if bytes(d, 2) <= budget {
                return Self { half: true, factor };
            }
        }
        Self { half: true, factor: largest }
    }
}

/// Values on a grid, x fastest.
#[derive(Clone, Copy, Debug)]
pub struct GridValues<'a> {
    pub dims: [usize; 3],
    pub values: &'a [f32],
    /// Points at i/n of the box (wrapping) rather than i/(n − 1).
    pub periodic: bool,
    /// Stored as half floats.
    pub half: bool,
}

/// The grid isosurfaces are made from, and where it lies.
#[derive(Clone, Copy, Debug)]
pub struct VolumeUpload<'a> {
    pub grid: GridValues<'a>,
    /// Grid point (0, 0, 0), Å.
    pub origin: Vec3,
    /// From one grid point to the next along each axis, Å.
    pub steps: [Vec3; 3],
    /// The marching cubes table: `mergen3d_geometry::case_table().words()`.
    pub table: &'a [u32],
}

/// Colors from a value: 256 sRGB colors with opacity (RGBA8, red in the
/// lowest byte) spread from `range[0]` to `range[1]`.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorMap {
    pub range: [f32; 2],
    pub colors: [u32; 256],
}

/// One isosurface.
#[derive(Clone, Debug, PartialEq)]
pub struct IsosurfaceSpec {
    pub level: f32,
    /// The surface of the values' negative at `level`: the negative lobe of
    /// a signed field at −`level`.
    pub negate: bool,
    /// sRGB color and opacity.
    pub color: [u8; 4],
    /// Cells by their lowest grid point, per axis from the first to one
    /// past the last; beyond a periodic grid they wrap.
    pub cells: [[i64; 2]; 3],
    /// Draws only the part inside this box of the grid's fractional
    /// coordinates.
    pub clip: Option<[Vec3; 2]>,
    /// Colors from the color grid (see [`crate::Renderer::set_color_grid`])
    /// rather than `color`; the opacity stays `color`'s.
    pub color_map: Option<ColorMap>,
}

/// A vertex of an isosurface as the GPU writes it: 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SurfaceVertex {
    pub position: [f32; 3],
    /// sRGB color and opacity, red in the lowest byte.
    pub color: u32,
    /// Unit normal out of the inside.
    pub normal: [f32; 3],
    /// The color grid's value here, if the surface is colored by it.
    pub value: f32,
}

const _: () = assert!(size_of::<SurfaceVertex>() == 32);

/// Mirrors `Params` in `isosurface.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MarchParams {
    to_world: [[f32; 4]; 4],
    normal_matrix: [[f32; 4]; 4],
    dims: [i32; 4],
    first: [i32; 4],
    count: [u32; 4],
    level: [f32; 4],
    color: [u32; 4],
    color_dims: [i32; 4],
    map: [[u32; 4]; 64],
}

const _: () = assert!(size_of::<MarchParams>() == 1248);

/// Mirrors `SurfaceDraw` in `surface.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct DrawParams {
    to_frac: [[f32; 4]; 4],
    clip_lo: [f32; 4],
    clip_hi: [f32; 4],
}

/// The layout of the draw bind group (group 1 of the surface pipelines).
pub(crate) fn draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("isosurface"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<DrawParams>() as u64),
                },
                count: None,
            },
        ],
    })
}

#[cfg(test)]
pub(crate) fn shader_source() -> (&'static str, String) {
    ("isosurfaces", MARCH.to_owned())
}

#[derive(Debug)]
struct Grid {
    view: wgpu::TextureView,
    dims: [u32; 3],
    periodic: bool,
    bytes: u64,
}

impl Grid {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, grid: &GridValues) -> Self {
        let [nx, ny, nz] = grid.dims.map(|n| u32::try_from(n).expect("grid fits the GPU"));
        assert_eq!(grid.values.len(), grid.dims.iter().product::<usize>(), "values fill the grid");
        let (format, texel) = if grid.half {
            (wgpu::TextureFormat::R16Float, 2)
        } else {
            (wgpu::TextureFormat::R32Float, 4)
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: nx, height: ny, depth_or_array_layers: nz },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // In slabs of about 64 MiB, each submitted, so staging memory stays small.
        let layer = u64::from(nx) * u64::from(ny) * texel;
        let slab = ((64u64 << 20) / layer).clamp(1, u64::from(nz)) as u32;
        let mut z = 0;
        while z < nz {
            let depth = slab.min(nz - z);
            let range =
                (z as usize * (nx * ny) as usize)..((z + depth) as usize * (nx * ny) as usize);
            let values = &grid.values[range];
            let bytes: Cow<[u8]> = if grid.half {
                let halves: Vec<u16> =
                    values.par_iter().map(|&v| half::f16::from_f32(v).to_bits()).collect();
                Cow::Owned(bytemuck::cast_slice(&halves).to_vec())
            } else {
                Cow::Borrowed(bytemuck::cast_slice(values))
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z },
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(nx * texel as u32),
                    rows_per_image: Some(ny),
                },
                wgpu::Extent3d { width: nx, height: ny, depth_or_array_layers: depth },
            );
            queue.submit([]);
            z += depth;
        }
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            dims: [nx, ny, nz],
            periodic: grid.periodic,
            bytes: layer * u64::from(nz),
        }
    }
}

/// An isosurface on the GPU.
#[derive(Debug)]
pub(crate) struct Surface {
    params: wgpu::Buffer,
    draw: wgpu::Buffer,
    counter: wgpu::Buffer,
    vertices: wgpu::Buffer,
    /// Vertices the buffer holds.
    capacity: u32,
    /// Vertices written (three per triangle).
    pub vertex_count: u32,
    pub opaque: bool,
    pub bind: wgpu::BindGroup,
    /// Center and radius of a sphere around it.
    pub extent: Option<(Vec3, f32)>,
    /// The drawn box in the grid's fractional coordinates.
    clip: Option<[Vec3; 2]>,
}

/// Grids and isosurfaces on the GPU.
#[derive(Debug)]
pub(crate) struct Isosurfaces {
    march: wgpu::ComputePipeline,
    march_layout: wgpu::BindGroupLayout,
    table: Option<wgpu::Buffer>,
    grid: Option<Grid>,
    color_grid: Option<Grid>,
    to_world: Mat4,
    normal_matrix: Mat4,
    to_frac: Mat4,
    pub surfaces: Vec<Surface>,
}

impl Isosurfaces {
    pub fn new(device: &wgpu::Device) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("isosurfaces"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(MARCH)),
        });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D3,
            multisampled: false,
        };
        let storage = |read_only| wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let march_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("marching cubes"),
            entries: &[
                entry(0, texture),
                entry(
                    1,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<MarchParams>() as u64),
                    },
                ),
                entry(2, storage(true)),
                entry(3, storage(false)),
                entry(4, storage(false)),
                entry(5, texture),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("marching cubes"),
            bind_group_layouts: &[Some(&march_layout)],
            immediate_size: 0,
        });
        let march = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("marching cubes"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("march"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        Self {
            march,
            march_layout,
            table: None,
            grid: None,
            color_grid: None,
            to_world: Mat4::IDENTITY,
            normal_matrix: Mat4::IDENTITY,
            to_frac: Mat4::IDENTITY,
            surfaces: Vec::new(),
        }
    }

    pub fn set_volume(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        upload: Option<&VolumeUpload>,
    ) {
        self.surfaces.clear();
        self.color_grid = None;
        let Some(upload) = upload else {
            self.grid = None;
            return;
        };
        if self.table.is_none() {
            let table = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("marching cubes table"),
                size: (upload.table.len() * 4) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&table, 0, bytemuck::cast_slice(upload.table));
            self.table = Some(table);
        }
        let grid = Grid::new(device, queue, "volume", &upload.grid);
        let steps = Mat3::from_cols(upload.steps[0], upload.steps[1], upload.steps[2]);
        self.to_world = Mat4::from_mat3_translation(steps, upload.origin);
        self.normal_matrix = Mat4::from_mat3(steps.inverse().transpose());
        let intervals =
            grid.dims.map(|n| if grid.periodic { n as f32 } else { (n.max(2) - 1) as f32 });
        self.to_frac =
            Mat4::from_scale(Vec3::from_array(intervals).recip()) * self.to_world.inverse();
        self.grid = Some(grid);
    }

    pub fn set_color_grid(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grid: Option<&GridValues>,
    ) {
        self.color_grid = grid.map(|g| Grid::new(device, queue, "color volume", g));
    }

    pub fn has_volume(&self) -> bool {
        self.grid.is_some()
    }

    /// Computes `specs`, replacing the surfaces; returns how many triangles
    /// each has. A surface too large for one buffer of `max_bytes` keeps
    /// what fits, with a warning.
    pub fn set_surfaces(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        draw_layout: &wgpu::BindGroupLayout,
        specs: &[IsosurfaceSpec],
        max_bytes: u64,
    ) -> Vec<u32> {
        let (Some(grid), Some(table)) = (&self.grid, &self.table) else {
            self.surfaces.clear();
            return vec![0; specs.len()];
        };
        let max_vertices =
            (max_bytes / size_of::<SurfaceVertex>() as u64).min(u64::from(u32::MAX / 3 * 3)) as u32;
        let mut old = std::mem::take(&mut self.surfaces).into_iter();
        let mut surfaces: Vec<Surface> = specs
            .iter()
            .map(|spec| {
                let reused = old.next();
                let wanted = reused
                    .as_ref()
                    .map_or_else(|| first_guess(spec), |s| s.capacity)
                    .clamp(3 * 1024, max_vertices.max(3));
                Surface::new(device, draw_layout, reused, wanted)
            })
            .collect();
        let counts = self.run(device, queue, grid, table, specs, &mut surfaces, None);
        // Surfaces that ran out of room run again in buffers of the right size.
        let short: Vec<usize> = (0..specs.len())
            .filter(|&i| counts[i] > surfaces[i].capacity && surfaces[i].capacity < max_vertices)
            .collect();
        let mut counts = counts;
        if !short.is_empty() {
            for &i in &short {
                let wanted = counts[i].saturating_add(counts[i] / 8).min(max_vertices);
                let old =
                    std::mem::replace(&mut surfaces[i], Surface::placeholder(device, draw_layout));
                surfaces[i] = Surface::new(device, draw_layout, Some(old), wanted);
            }
            let again = self.run(device, queue, grid, table, specs, &mut surfaces, Some(&short));
            for &i in &short {
                counts[i] = again[i];
            }
        }
        let mut triangles = Vec::with_capacity(specs.len());
        for ((surface, spec), count) in surfaces.iter_mut().zip(specs).zip(counts) {
            if count > surface.capacity {
                tracing::warn!(
                    needed = count / 3,
                    kept = surface.capacity / 3,
                    "an isosurface exceeds the GPU buffer limit"
                );
            }
            surface.vertex_count = count.min(surface.capacity) / 3 * 3;
            surface.opaque = spec.color[3] == 255;
            surface.extent = self.extent(spec);
            surface.clip = spec.clip;
            triangles.push(surface.vertex_count / 3);
        }
        self.surfaces = surfaces;
        triangles
    }

    /// A sphere around the cells of `spec`.
    fn extent(&self, spec: &IsosurfaceSpec) -> Option<(Vec3, f32)> {
        let [x, y, z] = spec.cells.map(|[a, b]| [a as f32, b as f32]);
        let corners = (0..8).map(|c: usize| {
            let p = Vec3::new(x[c & 1], y[c >> 1 & 1], z[c >> 2 & 1]);
            self.to_world.transform_point3(p)
        });
        let (lo, hi) = corners
            .clone()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let center = 0.5 * (lo + hi);
        let reach = corners.map(|p| p.distance(center)).fold(0.0, f32::max);
        Some((center, reach))
    }

    /// Runs marching cubes for the surfaces `only` (all if `None`) and
    /// returns the vertex count of each surface run (0 for the others).
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grid: &Grid,
        table: &wgpu::Buffer,
        specs: &[IsosurfaceSpec],
        surfaces: &mut [Surface],
        only: Option<&[usize]>,
    ) -> Vec<u32> {
        let chosen: Vec<usize> = only.map_or_else(|| (0..specs.len()).collect(), <[usize]>::to_vec);
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("isosurface counts"),
            size: (4 * specs.len().max(1)) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("isosurfaces") });
        let color_view = self.color_grid.as_ref().map_or(&grid.view, |g| &g.view);
        for &i in &chosen {
            let (spec, surface) = (&specs[i], &surfaces[i]);
            let params = self.params(grid, spec, surface.capacity);
            queue.write_buffer(&surface.params, 0, bytemuck::bytes_of(&params));
            queue.write_buffer(&surface.draw, 0, bytemuck::bytes_of(&self.draw_params(spec)));
            encoder.clear_buffer(&surface.counter, 0, None);
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("marching cubes"),
                layout: &self.march_layout,
                entries: &[
                    entry(0, wgpu::BindingResource::TextureView(&grid.view)),
                    entry(1, surface.params.as_entire_binding()),
                    entry(2, table.as_entire_binding()),
                    entry(3, surface.counter.as_entire_binding()),
                    entry(4, surface.vertices.as_entire_binding()),
                    entry(5, wgpu::BindingResource::TextureView(color_view)),
                ],
            });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("marching cubes"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.march);
                pass.set_bind_group(0, &bind, &[]);
                let [x, y, z, _] = params.count;
                if x > 0 && y > 0 && z > 0 {
                    pass.dispatch_workgroups(
                        x.div_ceil(GROUP),
                        y.div_ceil(GROUP),
                        z.div_ceil(GROUP),
                    );
                }
            }
            encoder.copy_buffer_to_buffer(&surface.counter, 0, &readback, 4 * i as u64, 4);
        }
        queue.submit([encoder.finish()]);
        let words = read_buffer(device, &readback);
        let counts: Vec<u32> = bytemuck::cast_slice(&words).to_vec();
        (0..specs.len()).map(|i| if chosen.contains(&i) { counts[i] } else { 0 }).collect()
    }

    fn params(&self, grid: &Grid, spec: &IsosurfaceSpec, capacity: u32) -> MarchParams {
        let dims = grid.dims.map(|n| n as i32);
        let cells = spec.cells.map(|[a, b]| {
            let first = i32::try_from(a).unwrap_or(0);
            let count = u32::try_from((b - a).max(0)).unwrap_or(0);
            (first, count)
        });
        // A grid that does not wrap has one cell fewer than points.
        let cells: [(i32, u32); 3] = std::array::from_fn(|a| {
            let (first, count) = cells[a];
            if grid.periodic {
                (first, count)
            } else {
                let lo = first.max(0);
                let hi = (first + count as i32).min(dims[a] - 1);
                (lo, (hi - lo).max(0) as u32)
            }
        });
        let mut map = [[0u32; 4]; 64];
        let (map_start, map_scale) = match &spec.color_map {
            Some(m) => {
                for (k, c) in m.colors.iter().enumerate() {
                    map[k / 4][k % 4] = c & 0x00ff_ffff | u32::from(spec.color[3]) << 24;
                }
                let width = m.range[1] - m.range[0];
                (m.range[0], if width != 0.0 { 255.0 / width } else { 0.0 })
            }
            None => (0.0, 0.0),
        };
        let color_grid = self.color_grid.as_ref().unwrap_or(grid);
        MarchParams {
            to_world: self.to_world.to_cols_array_2d(),
            normal_matrix: self.normal_matrix.to_cols_array_2d(),
            dims: [dims[0], dims[1], dims[2], i32::from(grid.periodic)],
            first: [cells[0].0, cells[1].0, cells[2].0, 0],
            count: [cells[0].1, cells[1].1, cells[2].1, capacity],
            level: [spec.level, if spec.negate { -1.0 } else { 1.0 }, map_start, map_scale],
            color: [
                u32::from_le_bytes(spec.color),
                u32::from(spec.color_map.is_some() && self.color_grid.is_some()),
                u32::from(color_grid.periodic),
                0,
            ],
            color_dims: {
                let d = color_grid.dims.map(|n| n as i32);
                [d[0], d[1], d[2], 0]
            },
            map,
        }
    }

    fn draw_params(&self, spec: &IsosurfaceSpec) -> DrawParams {
        let (lo, hi, on) = match spec.clip {
            // A hair of slack, so a box edge on the grid keeps its faces.
            Some([lo, hi]) => (lo - Vec3::splat(1e-5), hi + Vec3::splat(1e-5), 1.0),
            None => (Vec3::ZERO, Vec3::ONE, 0.0),
        };
        DrawParams {
            to_frac: self.to_frac.to_cols_array_2d(),
            clip_lo: lo.extend(on).to_array(),
            clip_hi: hi.extend(0.0).to_array(),
        }
    }

    /// Vertices of surface `index`, read back from the GPU.
    pub fn read_vertices(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        index: usize,
    ) -> Vec<SurfaceVertex> {
        let Some(surface) = self.surfaces.get(index) else { return Vec::new() };
        let size = u64::from(surface.vertex_count) * size_of::<SurfaceVertex>() as u64;
        if size == 0 {
            return Vec::new();
        }
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("isosurface readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("isosurface readback"),
        });
        encoder.copy_buffer_to_buffer(&surface.vertices, 0, &readback, 0, size);
        queue.submit([encoder.finish()]);
        bytemuck::pod_collect_to_vec(&read_buffer(device, &readback))
    }

    /// The triangles of all surfaces, read back, without those whose
    /// middle lies outside their clip box (the view cuts them by pixel).
    pub fn drawn_vertices(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<SurfaceVertex> {
        let mut all = Vec::new();
        for (i, surface) in self.surfaces.iter().enumerate() {
            let vertices = self.read_vertices(device, queue, i);
            match surface.clip {
                None => all.extend(vertices),
                Some([lo, hi]) => {
                    let (lo, hi) = (lo - Vec3::splat(1e-5), hi + Vec3::splat(1e-5));
                    for triangle in vertices.as_chunks::<3>().0 {
                        let middle =
                            triangle.iter().map(|v| Vec3::from(v.position)).sum::<Vec3>() / 3.0;
                        let frac = self.to_frac.transform_point3(middle);
                        if frac.cmpge(lo).all() && frac.cmple(hi).all() {
                            all.extend_from_slice(triangle);
                        }
                    }
                }
            }
        }
        all
    }

    pub fn gpu_bytes(&self) -> u64 {
        let grids = [&self.grid, &self.color_grid].into_iter().flatten().map(|g| g.bytes);
        grids.sum::<u64>() + self.surfaces.iter().map(|s| s.vertices.size()).sum::<u64>()
    }
}

impl Surface {
    /// A surface with room for `capacity` vertices, reusing `old`'s buffers
    /// where they are large enough.
    fn new(
        device: &wgpu::Device,
        draw_layout: &wgpu::BindGroupLayout,
        old: Option<Surface>,
        capacity: u32,
    ) -> Self {
        let buffer = |label, size: u64, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };
        let (params, draw, counter, old_vertices) = match old {
            Some(s) => (s.params, s.draw, s.counter, Some((s.vertices, s.capacity))),
            None => {
                use wgpu::BufferUsages as U;
                (
                    buffer(
                        "marching cubes",
                        size_of::<MarchParams>() as u64,
                        U::UNIFORM | U::COPY_DST,
                    ),
                    buffer("isosurface", size_of::<DrawParams>() as u64, U::UNIFORM | U::COPY_DST),
                    buffer("isosurface count", 4, U::STORAGE | U::COPY_SRC | U::COPY_DST),
                    None,
                )
            }
        };
        let (vertices, capacity) = match old_vertices {
            Some((vertices, have)) if have >= capacity => (vertices, have),
            _ => (
                buffer(
                    "isosurface vertices",
                    u64::from(capacity) * size_of::<SurfaceVertex>() as u64,
                    wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                ),
                capacity,
            ),
        };
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("isosurface"),
            layout: draw_layout,
            entries: &[entry(0, vertices.as_entire_binding()), entry(1, draw.as_entire_binding())],
        });
        Self {
            params,
            draw,
            counter,
            vertices,
            capacity,
            vertex_count: 0,
            opaque: true,
            bind,
            extent: None,
            clip: None,
        }
    }

    /// Stands in while a surface is rebuilt.
    fn placeholder(device: &wgpu::Device, draw_layout: &wgpu::BindGroupLayout) -> Self {
        Self::new(device, draw_layout, None, 3)
    }
}

/// Vertices to make room for at first: a few triangles per cell over an
/// area like a sphere's through the cells.
fn first_guess(spec: &IsosurfaceSpec) -> u32 {
    let cells: f64 = spec.cells.iter().map(|[a, b]| (b - a).max(1) as f64).product();
    (24.0 * cells.powf(2.0 / 3.0)).min(f64::from(u32::MAX)) as u32
}

fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

/// Maps `buffer` (MAP_READ, its copies submitted) and returns its bytes.
fn read_buffer(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let (tx, rx) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).expect("GPU poll failed during readback");
    rx.recv().expect("map callback dropped").expect("failed to map readback buffer");
    let bytes = buffer.slice(..).get_mapped_range().expect("readback range not mapped").to_vec();
    buffer.unmap();
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_fit_by_halving_then_thinning() {
        let gib = 1 << 30;
        assert_eq!(VolumeFit::new([300; 3], true, 2048, gib), VolumeFit { half: false, factor: 1 });
        // 700³ floats take 1.4 GB, as halves 0.7 GB.
        assert_eq!(VolumeFit::new([700; 3], true, 2048, gib), VolumeFit { half: true, factor: 1 });
        // 1000³ halves take 2 GB; every other point, 250 MB as halves... or
        // 500 MB as floats, which fit.
        assert_eq!(
            VolumeFit::new([1000; 3], true, 2048, gib),
            VolumeFit { half: false, factor: 2 }
        );
        assert_eq!(VolumeFit::new([1600; 3], true, 2048, gib), VolumeFit { half: true, factor: 2 });
        // Too many points along one axis for the device.
        assert_eq!(
            VolumeFit::new([3000, 10, 10], true, 2048, gib),
            VolumeFit { half: false, factor: 2 }
        );
        assert_eq!(VolumeFit::new([9, 9, 9], false, 4, gib), VolumeFit { half: false, factor: 3 });
    }
}
