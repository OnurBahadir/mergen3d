//! GPU occlusion culling: for each view (camera, key light), the lists of
//! atoms and bonds to draw, in two phases around a depth pyramid. See
//! `cull.wgsl`.

use std::borrow::Cow;

const CULL: &str = include_str!("cull.wgsl");
const HIZ: &str = include_str!("hiz.wgsl");

/// Threads per culling workgroup (matches `cull.wgsl`).
const GROUP: u32 = 256;
pub(crate) const MAX_HIZ_LEVELS: usize = 16;
/// Dynamic uniform offsets must be multiples of 256 bytes.
const LEVEL_STRIDE: u64 = 256;
/// Counters (16 bytes) and four indirect draws (64 bytes).
const STATE_SIZE: u64 = 80;
/// Byte offsets of the indirect draws in the state buffer.
pub(crate) const ARGS_SPHERES_FIRST: u64 = 16;
pub(crate) const ARGS_BONDS_FIRST: u64 = 32;
pub(crate) const ARGS_SPHERES_SECOND: u64 = 48;
pub(crate) const ARGS_BONDS_SECOND: u64 = 64;

/// Mirrors `CullParams` in `cull.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct CullParams {
    sphere_count: u32,
    bond_count: u32,
    bond_word0: u32,
    groups_x: u32,
    draw_spheres: u32,
    draw_bonds: u32,
    hiz_levels: u32,
    margin_px: f32,
    levels: [[u32; 4]; MAX_HIZ_LEVELS],
}

const _: () = assert!(size_of::<CullParams>() == 288);

/// Mirrors `Level` in `hiz.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
struct HizLevel {
    src_offset: u32,
    src_width: u32,
    src_height: u32,
    dst_offset: u32,
    dst_width: u32,
    dst_height: u32,
    _pad: [u32; 2],
}

/// Pyramid levels 1.. for a `width` × `height` depth buffer, and the floats
/// they need in all.
fn pyramid(width: u32, height: u32) -> (Vec<HizLevel>, u32) {
    let mut levels = Vec::new();
    let (mut src_w, mut src_h, mut src_offset, mut offset) = (width, height, 0, 0);
    while levels.len() < MAX_HIZ_LEVELS && (src_w, src_h) != (1, 1) {
        let (w, h) = ((src_w / 2).max(1), (src_h / 2).max(1));
        levels.push(HizLevel {
            src_offset,
            src_width: src_w,
            src_height: src_h,
            dst_offset: offset,
            dst_width: w,
            dst_height: h,
            _pad: [0; 2],
        });
        src_offset = offset;
        offset += w * h;
        (src_w, src_h) = (w, h);
    }
    (levels, offset)
}

/// Pipelines and layouts shared by every [`Culler`].
#[derive(Debug)]
pub(crate) struct CullPipelines {
    layout: wgpu::BindGroupLayout,
    hiz_layout: wgpu::BindGroupLayout,
    cull_first: wgpu::ComputePipeline,
    cull_second: wgpu::ComputePipeline,
    args_first: wgpu::ComputePipeline,
    args_second: wgpu::ComputePipeline,
    hiz_from_depth: wgpu::ComputePipeline,
    hiz_reduce: wgpu::ComputePipeline,
}

pub(crate) fn shader_sources(common: &str) -> [(&'static str, String); 2] {
    [("cull", format!("{common}\n{CULL}")), ("hiz", HIZ.to_owned())]
}

impl CullPipelines {
    pub fn new(device: &wgpu::Device, common: &str, view_size: u64) -> Self {
        use wgpu::ShaderStages as S;
        let buffer = |binding, ty, min_binding_size| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: S::COMPUTE,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size },
            count: None,
        };
        let uniform = wgpu::BufferBindingType::Uniform;
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let write = wgpu::BufferBindingType::Storage { read_only: false };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("culling"),
            entries: &[
                buffer(0, uniform, wgpu::BufferSize::new(view_size)),
                buffer(1, read, None),
                buffer(2, read, None),
                buffer(3, write, None),
                buffer(4, write, None),
                buffer(5, write, None),
                buffer(6, write, wgpu::BufferSize::new(STATE_SIZE)),
                buffer(7, read, None),
                buffer(8, uniform, wgpu::BufferSize::new(size_of::<CullParams>() as u64)),
            ],
        });
        let hiz_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("depth pyramid"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                buffer(1, write, None),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: S::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(size_of::<HizLevel>() as u64),
                    },
                    count: None,
                },
            ],
        });
        let [(_, cull_source), (_, hiz_source)] = shader_sources(common);
        let module = |label, source| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Owned(source)),
            })
        };
        let cull = module("culling", cull_source);
        let hiz = module("depth pyramid", hiz_source);
        let pipeline = |label, layout: &wgpu::BindGroupLayout, module, entry| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                module,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        Self {
            cull_first: pipeline("cull, phase 1", &layout, &cull, "cull_first"),
            cull_second: pipeline("cull, phase 2", &layout, &cull, "cull_second"),
            args_first: pipeline("draw counts, phase 1", &layout, &cull, "args_first"),
            args_second: pipeline("draw counts, phase 2", &layout, &cull, "args_second"),
            hiz_from_depth: pipeline("depth pyramid level 1", &hiz_layout, &hiz, "hiz_from_depth"),
            hiz_reduce: pipeline("depth pyramid", &hiz_layout, &hiz, "hiz_reduce"),
            layout,
            hiz_layout,
        }
    }
}

/// What one view culls with: visibility bits from the last frame, the
/// lists and indirect draws of this frame, and its depth pyramid.
#[derive(Debug)]
pub(crate) struct Culler {
    visible: wgpu::Buffer,
    pub sphere_list: wgpu::Buffer,
    pub bond_list: wgpu::Buffer,
    /// Counters, then the indirect draws (see the `ARGS_*` offsets).
    pub state: wgpu::Buffer,
    params: wgpu::Buffer,
    level_params: wgpu::Buffer,
    hiz: wgpu::Buffer,
    levels: Vec<HizLevel>,
    size: (u32, u32),
    sphere_count: u32,
    bond_count: u32,
}

fn storage(
    device: &wgpu::Device,
    label: &str,
    bytes: u64,
    extra: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.max(16).next_multiple_of(4),
        usage: wgpu::BufferUsages::STORAGE | extra,
        mapped_at_creation: false,
    })
}

impl Culler {
    pub fn new(device: &wgpu::Device, label: &str) -> Self {
        let uniform = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
        Self {
            visible: storage(device, label, 0, wgpu::BufferUsages::empty()),
            sphere_list: storage(device, label, 0, wgpu::BufferUsages::empty()),
            bond_list: storage(device, label, 0, wgpu::BufferUsages::empty()),
            state: storage(
                device,
                label,
                STATE_SIZE,
                wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
            ),
            params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size_of::<CullParams>() as u64,
                usage: uniform,
                mapped_at_creation: false,
            }),
            level_params: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: LEVEL_STRIDE * MAX_HIZ_LEVELS as u64,
                usage: uniform,
                mapped_at_creation: false,
            }),
            hiz: storage(device, label, 0, wgpu::BufferUsages::empty()),
            levels: Vec::new(),
            size: (0, 0),
            sphere_count: 0,
            bond_count: 0,
        }
    }

    /// Sizes the lists for a new scene; nothing counts as visible yet.
    pub fn set_counts(&mut self, device: &wgpu::Device, spheres: u32, bonds: u32) {
        let words = u64::from(spheres.div_ceil(32)) + u64::from(bonds.div_ceil(32));
        let none = wgpu::BufferUsages::empty();
        self.visible = storage(device, "visibility", 4 * words, none);
        self.sphere_list = storage(device, "sphere list", 4 * u64::from(spheres), none);
        self.bond_list = storage(device, "bond list", 4 * u64::from(bonds), none);
        self.sphere_count = spheres;
        self.bond_count = bonds;
    }

    /// Bytes of GPU memory held.
    pub fn gpu_bytes(&self) -> u64 {
        self.visible.size() + self.sphere_list.size() + self.bond_list.size() + self.hiz.size()
    }

    /// Fits the depth pyramid to a `width` × `height` depth buffer.
    fn set_size(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, width: u32, height: u32) {
        if self.size == (width, height) {
            return;
        }
        let (levels, floats) = pyramid(width, height);
        self.hiz =
            storage(device, "depth pyramid", 4 * u64::from(floats), wgpu::BufferUsages::empty());
        for (k, level) in levels.iter().enumerate() {
            queue.write_buffer(
                &self.level_params,
                k as u64 * LEVEL_STRIDE,
                bytemuck::bytes_of(level),
            );
        }
        self.levels = levels;
        self.size = (width, height);
    }

    /// Writes this frame's parameters and resets the counters. Call before
    /// [`cull`](Self::cull) for the frame.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        (width, height): (u32, u32),
        draw_spheres: bool,
        draw_bonds: bool,
        margin_px: f32,
    ) {
        self.set_size(device, queue, width, height);
        let total = self.sphere_count + self.bond_count;
        let groups = total.div_ceil(GROUP).max(1);
        let mut levels = [[0; 4]; MAX_HIZ_LEVELS];
        for (slot, level) in levels.iter_mut().zip(&self.levels) {
            *slot = [level.dst_offset, level.dst_width, level.dst_height, 0];
        }
        let params = CullParams {
            sphere_count: self.sphere_count,
            bond_count: self.bond_count,
            bond_word0: self.sphere_count.div_ceil(32),
            groups_x: groups.min(65_535),
            draw_spheres: u32::from(draw_spheres),
            draw_bonds: u32::from(draw_bonds),
            hiz_levels: self.levels.len() as u32,
            margin_px,
            levels,
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        encoder.clear_buffer(&self.state, 0, Some(16));
    }

    /// Phase 1 (`second == false`): lists what was visible last frame.
    /// Phase 2: tests everything against the pyramid, lists what phase 1
    /// missed and updates the visibility bits.
    #[allow(clippy::too_many_arguments)]
    pub fn cull(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pipelines: &CullPipelines,
        view: &wgpu::Buffer,
        spheres: &wgpu::Buffer,
        bonds: &wgpu::Buffer,
        second: bool,
    ) {
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("culling"),
            layout: &pipelines.layout,
            entries: &[
                entry(0, view),
                entry(1, spheres),
                entry(2, bonds),
                entry(3, &self.visible),
                entry(4, &self.sphere_list),
                entry(5, &self.bond_list),
                entry(6, &self.state),
                entry(7, &self.hiz),
                entry(8, &self.params),
            ],
        });
        let total = self.sphere_count + self.bond_count;
        let groups = total.div_ceil(GROUP).max(1);
        let groups_x = groups.min(65_535);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(if second { "cull, phase 2" } else { "cull, phase 1" }),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &bind, &[]);
        pass.set_pipeline(if second { &pipelines.cull_second } else { &pipelines.cull_first });
        pass.dispatch_workgroups(groups_x, groups.div_ceil(groups_x), 1);
        pass.set_pipeline(if second { &pipelines.args_second } else { &pipelines.args_first });
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// Builds the depth pyramid from `depth` (the phase 1 result).
    pub fn build_pyramid(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        pipelines: &CullPipelines,
        depth: &wgpu::TextureView,
    ) {
        if self.levels.is_empty() {
            return;
        }
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("depth pyramid"),
            layout: &pipelines.hiz_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry { binding: 1, resource: self.hiz.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.level_params,
                        offset: 0,
                        size: wgpu::BufferSize::new(size_of::<HizLevel>() as u64),
                    }),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("depth pyramid"),
            timestamp_writes: None,
        });
        for (k, level) in self.levels.iter().enumerate() {
            pass.set_pipeline(if k == 0 {
                &pipelines.hiz_from_depth
            } else {
                &pipelines.hiz_reduce
            });
            pass.set_bind_group(0, &bind, &[(k as u64 * LEVEL_STRIDE) as u32]);
            pass.dispatch_workgroups(level.dst_width.div_ceil(8), level.dst_height.div_ceil(8), 1);
        }
    }
}

fn entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource: buffer.as_entire_binding() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pyramid_halves_down_to_one_texel() {
        let (levels, floats) = pyramid(5, 3);
        let sizes: Vec<_> = levels.iter().map(|l| (l.dst_width, l.dst_height)).collect();
        assert_eq!(sizes, [(2, 1), (1, 1)]);
        assert_eq!(levels[1].src_offset, levels[0].dst_offset);
        assert_eq!(levels[1].dst_offset, 2);
        assert_eq!(floats, 3);
        let (levels, _) = pyramid(1920, 1080);
        // 960×540, 480×270, … 3×2, 1×1.
        assert_eq!(levels.len(), 10);
        assert_eq!((levels[0].dst_width, levels[0].dst_height), (960, 540));
        assert_eq!(pyramid(1, 1).0.len(), 0);
    }
}
