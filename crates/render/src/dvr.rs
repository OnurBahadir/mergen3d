//! Direct volume rendering: rays marched through a grid in a fullscreen
//! pass (`dvr.wgsl`), with colors and opacities from a transfer function.
//! The grid is a half-float 3D texture of the values' logarithms (for a
//! logarithmic scale) or of the values scaled to at most 1, so densities
//! of any size fit; the range is a uniform, so changing it is free.

use std::borrow::Cow;

use glam::{Mat3, Mat4, Vec3};
use rayon::prelude::*;

use crate::isosurface::ColorMap;
use crate::target::ViewportTarget;

const SOURCE: &str = include_str!("dvr.wgsl");

/// Most samples along one ray: steps lengthen past this.
pub const MAX_STEPS: u32 = 640;

/// Steps per grid spacing along rays, at most.
const STEPS_PER_POINT: f32 = 1.5;

/// The grid volume rendering marches through.
#[derive(Clone, Copy, Debug)]
pub struct VolumeRenderGrid<'a> {
    /// Points per axis.
    pub dims: [usize; 3],
    /// One per point, x fastest.
    pub values: &'a [f32],
    /// Points at i/n of the box (repeating) rather than i/(n − 1).
    pub periodic: bool,
    /// The transfer function's scale is logarithmic.
    pub logarithmic: bool,
    /// Grid point (0, 0, 0), Å.
    pub origin: Vec3,
    /// The box's edges, Å.
    pub edges: [Vec3; 3],
}

/// How the grid is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct VolumeRenderStyle {
    /// Colors with opacity (alpha) over a range of values (positive ones
    /// for a logarithmic scale); beyond it, the ends'.
    pub color_map: ColorMap,
    /// Extinction per Å where the opacity is 1.
    pub extinction: f32,
    /// The part of the box drawn, in fractional coordinates: beyond 0 to 1
    /// a periodic grid repeats; one that does not is clamped to its box.
    pub region: [Vec3; 2],
}

/// Mirrors `VolumeDraw` in `dvr.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct VolumeParams {
    to_frac: [[f32; 4]; 4],
    lo: [f32; 4],
    hi: [f32; 4],
    dims: [f32; 4],
    scale: [f32; 4],
    colors: [u32; 256],
}

const _: () = assert!(size_of::<VolumeParams>() == 1152);

/// What the shader needs to know of a grid.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    dims: [u32; 3],
    periodic: bool,
    logarithmic: bool,
    /// Stored values are the values times this (linear scales).
    factor: f32,
    to_frac: Mat4,
    /// From fractional coordinates to Å (no translation).
    to_world: Mat3,
}

#[derive(Debug)]
struct Grid {
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    shape: Shape,
    bytes: u64,
}

/// Volume rendering's pipeline, grid and style.
#[derive(Debug)]
pub(crate) struct VolumeRendering {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    grid: Option<Grid>,
    style: Option<VolumeRenderStyle>,
}

impl VolumeRendering {
    pub fn new(
        device: &wgpu::Device,
        common: &str,
        view_size: u64,
        targets: &[Option<wgpu::ColorTargetState>],
    ) -> Self {
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: fragment,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volume rendering"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(view_size),
                    },
                ),
                entry(
                    1,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                ),
                entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(
                    4,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<VolumeParams>() as u64),
                    },
                ),
            ],
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("volume rendering"),
            source: wgpu::ShaderSource::Wgsl(Cow::Owned(shader_source(common))),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("volume rendering"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("volume rendering"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_fullscreen"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_volume"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets,
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("volume rendering"),
            size: size_of::<VolumeParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { layout, pipeline, params, grid: None, style: None }
    }

    /// Whether anything is to be drawn.
    pub fn visible(&self) -> bool {
        self.grid.is_some() && self.style.is_some()
    }

    pub fn has_grid(&self) -> bool {
        self.grid.is_some()
    }

    pub fn gpu_bytes(&self) -> u64 {
        self.grid.as_ref().map_or(0, |g| g.bytes) + self.params.size()
    }

    /// Uploads `grid` (`None`: drops the grid); the style stays and is
    /// written again for it.
    pub fn set_grid(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        grid: Option<&VolumeRenderGrid>,
    ) {
        self.grid = grid.and_then(|g| Grid::new(device, queue, g));
        self.write_params(queue);
    }

    /// Draws with `style` from now on (`None`: hides the volume).
    pub fn set_style(&mut self, queue: &wgpu::Queue, style: Option<&VolumeRenderStyle>) {
        self.style = style.cloned();
        self.write_params(queue);
    }

    fn write_params(&self, queue: &wgpu::Queue) {
        let (Some(grid), Some(style)) = (&self.grid, &self.style) else { return };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params(&grid.shape, style)));
    }

    /// Marches the rays into the translucent layers' targets, which must
    /// hold this frame's translucent surfaces already.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
        view_uniform: &wgpu::Buffer,
    ) {
        let Some(grid) = &self.grid else { return };
        if self.style.is_none() {
            return;
        }
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("volume rendering"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: view_uniform.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&target.depth.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&grid.view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&grid.sampler),
                },
                wgpu::BindGroupEntry { binding: 4, resource: self.params.as_entire_binding() },
            ],
        });
        let load = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("volume rendering"),
            color_attachments: &[load(&target.accum.view), load(&target.reveal.view)],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// The shader as compiled: `common` (common.wgsl) first.
pub(crate) fn shader_source(common: &str) -> String {
    format!("{common}\n{SOURCE}")
}

/// What the stored values are: logarithms, or the values times `factor`.
fn stored(value: f32, logarithmic: bool, factor: f32) -> f32 {
    if logarithmic { value.max(1e-30).ln() } else { value * factor }
}

fn params(grid: &Shape, style: &VolumeRenderStyle) -> VolumeParams {
    let [lo, hi] = style.color_map.range;
    let (mut a, mut b) =
        (stored(lo, grid.logarithmic, grid.factor), stored(hi, grid.logarithmic, grid.factor));
    if !(a.is_finite() && b.is_finite()) {
        (a, b) = (0.0, 1.0);
    }
    if b <= a {
        b = a + 1e-6 * a.abs().max(1e-6);
    }
    let [mut low, mut high] = style.region;
    if !grid.periodic {
        (low, high) = (low.clamp(Vec3::ZERO, Vec3::ONE), high.clamp(Vec3::ZERO, Vec3::ONE));
    }
    let high = high.max(low);
    // Steps of about 1 / STEPS_PER_POINT grid spacings, longer where the
    // region's diagonal needs more than MAX_STEPS of them.
    let intervals = grid.dims.map(|n| if grid.periodic { n.max(1) } else { n.max(2) - 1 } as f32);
    let spacing = (0..3)
        .map(|a| grid.to_world.col(a).length() / intervals[a])
        .fold(f32::INFINITY, f32::min)
        .max(1e-4);
    let diagonal = (grid.to_world * (high - low)).length();
    let step = (spacing / STEPS_PER_POINT).max(diagonal / MAX_STEPS as f32);
    let [nx, ny, nz] = grid.dims.map(|n| n as f32);
    VolumeParams {
        to_frac: grid.to_frac.to_cols_array_2d(),
        lo: [low.x, low.y, low.z, f32::from(grid.periodic)],
        hi: [high.x, high.y, high.z, step],
        dims: [nx, ny, nz, MAX_STEPS as f32 + 2.0],
        scale: [a, b, style.extinction.max(0.0), 0.0],
        colors: style.color_map.colors,
    }
}

impl Grid {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, grid: &VolumeRenderGrid) -> Option<Self> {
        let max = device.limits().max_texture_dimension_3d as usize;
        if grid.dims.iter().any(|&n| n < 2 || n > max)
            || grid.values.len() != grid.dims.iter().product::<usize>()
        {
            tracing::warn!(dims = ?grid.dims, "a grid volume rendering cannot use");
            return None;
        }
        let matrix = Mat3::from_cols(grid.edges[0], grid.edges[1], grid.edges[2]);
        if matrix.determinant().abs() < 1e-12 {
            return None;
        }
        let factor = if grid.logarithmic {
            1.0
        } else {
            let top = grid
                .values
                .par_iter()
                .map(|v| v.abs())
                .filter(|v| v.is_finite())
                .reduce(|| 0.0, f32::max);
            if top > 0.0 { 1.0 / top } else { 1.0 }
        };
        let [nx, ny, nz] = grid.dims.map(|n| n as u32);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("volume rendering grid"),
            size: wgpu::Extent3d { width: nx, height: ny, depth_or_array_layers: nz },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // In slabs of about 32 MiB, each submitted, so staging memory stays small.
        let layer = u64::from(nx) * u64::from(ny) * 2;
        let slab = ((32u64 << 20) / layer).clamp(1, u64::from(nz)) as u32;
        let mut z = 0;
        while z < nz {
            let depth = slab.min(nz - z);
            let range =
                (z as usize * (nx * ny) as usize)..((z + depth) as usize * (nx * ny) as usize);
            let halves: Vec<u16> = grid.values[range]
                .par_iter()
                .map(|&v| {
                    let s = stored(v, grid.logarithmic, factor);
                    half::f16::from_f32(if s.is_finite() { s } else { 0.0 }).to_bits()
                })
                .collect();
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: 0, z },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&halves),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(nx * 2),
                    rows_per_image: Some(ny),
                },
                wgpu::Extent3d { width: nx, height: ny, depth_or_array_layers: depth },
            );
            queue.submit([]);
            z += depth;
        }
        let address =
            if grid.periodic { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("volume rendering grid"),
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let to_world = Mat4::from_translation(grid.origin) * Mat4::from_mat3(matrix);
        Some(Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            sampler,
            shape: Shape {
                dims: [nx, ny, nz],
                periodic: grid.periodic,
                logarithmic: grid.logarithmic,
                factor,
                to_frac: to_world.inverse(),
                to_world: matrix,
            },
            bytes: layer * u64::from(nz),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(periodic: bool, logarithmic: bool) -> Shape {
        let matrix = Mat3::from_diagonal(Vec3::new(4.0, 4.0, 8.0));
        Shape {
            dims: [40, 40, 80],
            periodic,
            logarithmic,
            factor: 0.5,
            to_frac: Mat4::from_mat3(matrix).inverse(),
            to_world: matrix,
        }
    }

    #[test]
    fn params_follow_the_scale_and_region() {
        let style = VolumeRenderStyle {
            color_map: ColorMap { range: [0.01, 100.0], colors: [0; 256] },
            extinction: 2.0,
            region: [Vec3::splat(-0.5), Vec3::splat(1.5)],
        };
        let p = params(&grid(true, true), &style);
        assert!(
            (p.scale[0] - 0.01f32.ln()).abs() < 1e-5 && (p.scale[1] - 100f32.ln()).abs() < 1e-4
        );
        assert_eq!(p.lo[..3], [-0.5; 3]);
        assert_eq!(p.lo[3], 1.0);
        // 0.1 Å spacing, 1.5 steps per spacing; the diagonal is short enough.
        assert!((p.hi[3] - 0.1 / 1.5).abs() < 1e-6, "{}", p.hi[3]);
        // Linear scales store values times the factor; a grid that does not
        // repeat is clamped to its box.
        let p = params(&grid(false, false), &style);
        assert!((p.scale[0] - 0.005).abs() < 1e-7 && (p.scale[1] - 50.0).abs() < 1e-4);
        assert_eq!((&p.lo[..3], &p.hi[..3]), (&[0.0; 3][..], &[1.0; 3][..]));
        // A long diagonal lengthens the steps.
        let wide = VolumeRenderStyle { region: [Vec3::ZERO, Vec3::splat(40.0)], ..style };
        let p = params(&grid(true, true), &wide);
        let diagonal = Vec3::new(160.0, 160.0, 320.0).length();
        assert!((p.hi[3] - diagonal / MAX_STEPS as f32).abs() < 1e-3);
    }
}
