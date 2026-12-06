//! Slices through volumetric data, drawn by `slice.wgsl`: a polygon per
//! slice, colored from values sampled on a rectangle over it, with contour
//! lines.

use glam::Vec3;

use crate::color::srgb_to_linear;
use crate::isosurface::ColorMap;

/// Most corners a slice polygon may have (a plane cuts a box in at most six).
pub const MAX_SLICE_CORNERS: usize = 8;

/// How a slice is colored.
#[derive(Clone, Debug, PartialEq)]
pub struct SliceStyle {
    /// Colors over a range of values (positive ones for a logarithmic scale).
    pub color_map: ColorMap,
    pub logarithmic: bool,
    pub opacity: f32,
    /// Contour lines between the range's ends, evenly spaced in the scale
    /// and not counting the ends.
    pub contours: u32,
    /// sRGB color and opacity of the contour lines.
    pub contour_color: [u8; 4],
}

/// One slice to draw.
#[derive(Clone, Debug)]
pub struct SliceSpec<'a> {
    /// The polygon, Å: convex, in order around it, at most
    /// [`MAX_SLICE_CORNERS`] corners.
    pub corners: &'a [Vec3],
    /// Where sample (0, 0) lies, Å.
    pub origin: Vec3,
    /// From sample (0, 0) to the last sample along each axis, Å.
    pub sides: [Vec3; 2],
    /// Samples along each axis, at least 2.
    pub counts: [usize; 2],
    /// `counts[0]` × `counts[1]` values, the first axis fastest.
    pub values: &'a [f32],
    pub style: SliceStyle,
}

/// Mirrors `SliceDraw` in `slice.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct SliceParams {
    corners: [[f32; 4]; MAX_SLICE_CORNERS],
    origin: [f32; 4],
    u_axis: [f32; 4],
    v_axis: [f32; 4],
    scale: [f32; 4],
    contour: [f32; 4],
    colors: [u32; 256],
}

const _: () = assert!(size_of::<SliceParams>() == 1232);

impl SliceParams {
    fn new(spec: &SliceSpec) -> Self {
        let mut corners = [[0.0; 4]; MAX_SLICE_CORNERS];
        for (c, p) in corners.iter_mut().zip(spec.corners) {
            *c = [p.x, p.y, p.z, 0.0];
        }
        corners[0][3] = spec.corners.len().min(MAX_SLICE_CORNERS) as f32;
        let axis = |side: Vec3, count: usize| {
            let a = side / side.length_squared().max(1e-30);
            [a.x, a.y, a.z, count as f32]
        };
        let mut params = Self {
            corners,
            origin: [spec.origin.x, spec.origin.y, spec.origin.z, 0.0],
            u_axis: axis(spec.sides[0], spec.counts[0]),
            v_axis: axis(spec.sides[1], spec.counts[1]),
            scale: [0.0; 4],
            contour: [0.0; 4],
            colors: [0; 256],
        };
        params.set_style(&spec.style);
        params
    }

    fn set_style(&mut self, style: &SliceStyle) {
        let [lo, hi] = style.color_map.range;
        let (mut lo, mut hi) =
            if style.logarithmic { (lo.max(1e-30).ln(), hi.max(1e-30).ln()) } else { (lo, hi) };
        if hi.is_nan() || hi <= lo {
            hi = lo + 1e-6 * lo.abs().max(1e-6);
        }
        if !lo.is_finite() || !hi.is_finite() {
            (lo, hi) = (0.0, 1.0);
        }
        self.scale = [lo, hi, f32::from(style.logarithmic), style.contours as f32];
        let [r, g, b, a] = style.contour_color;
        let linear = |c: u8| srgb_to_linear(c) as f32;
        self.contour = [linear(r), linear(g), linear(b), f32::from(a) / 255.0];
        self.origin[3] = style.opacity.clamp(0.0, 1.0);
        self.colors = style.color_map.colors;
    }
}

/// A slice on the GPU.
#[derive(Debug)]
pub(crate) struct Slice {
    texture: wgpu::Texture,
    uniform: wgpu::Buffer,
    params: SliceParams,
    pub bind: wgpu::BindGroup,
    pub vertex_count: u32,
    pub opaque: bool,
    pub extent: Option<(Vec3, f32)>,
}

impl Slice {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        spec: &SliceSpec,
    ) -> Option<Self> {
        let [nu, nv] = spec.counts;
        if spec.corners.len() < 3 || nu < 2 || nv < 2 || spec.values.len() != nu * nv {
            return None;
        }
        let max = device.limits().max_texture_dimension_2d as usize;
        if nu > max || nv > max {
            tracing::warn!(nu, nv, "a slice has more samples than a GPU texture holds");
            return None;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("slice values"),
            size: wgpu::Extent3d { width: nu as u32, height: nv as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(spec.values),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(nu as u32 * 4),
                rows_per_image: Some(nv as u32),
            },
            wgpu::Extent3d { width: nu as u32, height: nv as u32, depth_or_array_layers: 1 },
        );
        let params = SliceParams::new(spec);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("slice"),
            size: size_of::<SliceParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&uniform, 0, bytemuck::bytes_of(&params));
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("slice"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 4, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        let corners = &spec.corners[..spec.corners.len().min(MAX_SLICE_CORNERS)];
        let (lo, hi) = corners
            .iter()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &p| (lo.min(p), hi.max(p)));
        let center = 0.5 * (lo + hi);
        let reach = corners.iter().map(|p| p.distance(center)).fold(0.0, f32::max);
        Some(Self {
            texture,
            uniform,
            params,
            bind,
            vertex_count: 3 * (corners.len() as u32 - 2),
            opaque: spec.style.opacity >= 1.0,
            extent: Some((center, reach)),
        })
    }

    pub fn gpu_bytes(&self) -> u64 {
        let size = self.texture.size();
        u64::from(size.width) * u64::from(size.height) * 4 + self.uniform.size()
    }

    /// Recolors the slice without sampling it again.
    pub fn set_style(&mut self, queue: &wgpu::Queue, style: &SliceStyle) {
        self.params.set_style(style);
        self.opaque = style.opacity >= 1.0;
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&self.params));
    }
}

/// Group 1 of the slice pipelines.
pub(crate) fn draw_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("slice"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<SliceParams>() as u64),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}
