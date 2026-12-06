//! Text labels on atoms and at points (see `labels.wgsl`): the glyph atlas,
//! the laid-out glyphs of every label and the pass that draws them over the
//! final image.

use std::borrow::Cow;

use glam::Vec3;

use crate::target::{COLOR_FORMAT, DEPTH_FORMAT, EXPORT_FORMAT, ViewportTarget};
use crate::text::{ATLAS_SCALE, FontAtlas, PlacedGlyph, SPREAD};

const SHADER: &str = include_str!("labels.wgsl");

pub(crate) fn shader_source() -> (&'static str, String) {
    ("labels", SHADER.to_owned())
}

/// Mirrors `LabelView` in `labels.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct LabelUniform {
    pub view: [[f32; 4]; 4],
    pub proj: [[f32; 4]; 4],
    pub viewport: [f32; 4],
    pub geometry: [f32; 4],
    pub style: [f32; 4],
    pub text: [f32; 4],
    pub halo: [f32; 4],
    pub accent: [f32; 4],
}

const _: () = assert!(size_of::<LabelUniform>() == 224);

/// Marks a label glyph anchored at a point rather than a sphere.
const POINT: u32 = 1 << 31;

impl LabelUniform {
    /// Font height in pixels and halo width, the latter limited to what the
    /// atlas stores around each glyph.
    pub fn style(size_px: f32, halo_px: f32, near: f32) -> [f32; 4] {
        let screen_per_texel = size_px / ATLAS_SCALE;
        // The halo must end inside the stored distances (bold strokes and
        // the half-pixel edge take their share).
        let halo = halo_px.min(SPREAD * screen_per_texel - 0.04 * size_px - 1.0).max(0.0);
        [size_px, halo, 2.0 * SPREAD * screen_per_texel, near]
    }
}

/// One glyph to draw: 16 bytes, read as `vec4<u32>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct LabelGlyph {
    sphere: u32,
    glyph: u32,
    offset: [f32; 2],
}

#[derive(Debug)]
pub(crate) struct LabelLayer {
    font: FontAtlas,
    pipeline: wgpu::RenderPipeline,
    /// The same into an export target's half-float color.
    pipeline_export: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    glyphs: wgpu::Buffer,
    instances: wgpu::Buffer,
    count: u32,
    /// Glyphs of the labels on spheres, then of those at points.
    on_spheres: Vec<LabelGlyph>,
    at_points: Vec<LabelGlyph>,
    points: wgpu::Buffer,
    atlas: wgpu::TextureView,
    sampler: wgpu::Sampler,
}

impl LabelLayer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let font = FontAtlas::new();
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: font.width,
                height: font.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            atlas.as_image_copy(),
            &font.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(font.width),
                rows_per_image: Some(font.height),
            },
            atlas.size(),
        );
        let glyph_bytes: &[u8] = bytemuck::cast_slice(&font.glyphs);
        let glyphs = storage(device, "glyphs", glyph_bytes.len() as u64);
        queue.write_buffer(&glyphs, 0, glyph_bytes);

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("labels"),
            entries: &[
                buffer_entry(0, wgpu::BufferBindingType::Uniform),
                buffer_entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
                buffer_entry(2, wgpu::BufferBindingType::Storage { read_only: true }),
                buffer_entry(3, wgpu::BufferBindingType::Storage { read_only: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                buffer_entry(6, wgpu::BufferBindingType::Storage { read_only: true }),
            ],
        });
        let (name, source) = shader_source();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(name),
            source: wgpu::ShaderSource::Wgsl(Cow::Owned(source)),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("labels"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make = |format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("labels"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_label"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                // Hidden behind nearer atoms; reversed Z.
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_label"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (pipeline, pipeline_export) = (make(COLOR_FORMAT), make(EXPORT_FORMAT));
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("label view"),
            size: size_of::<LabelUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glyph atlas"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            font,
            pipeline,
            pipeline_export,
            layout,
            uniform,
            glyphs,
            instances: storage(device, "label glyphs", 0),
            count: 0,
            on_spheres: Vec::new(),
            at_points: Vec::new(),
            points: storage(device, "label points", 0),
            atlas: atlas.create_view(&wgpu::TextureViewDescriptor::default()),
            sampler,
        }
    }

    /// Replaces the labels on spheres: text per sphere index. Spheres from
    /// `sphere_count` on are skipped.
    pub fn set<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        labels: impl IntoIterator<Item = (u32, &'a str)>,
        sphere_count: u32,
    ) {
        let mut glyphs = std::mem::take(&mut self.on_spheres);
        glyphs.clear();
        let mut placed: Vec<PlacedGlyph> = Vec::new();
        for (sphere, text) in labels {
            if sphere >= sphere_count || sphere & POINT != 0 {
                continue;
            }
            placed.clear();
            self.font.layout(text, &mut placed);
            glyphs.extend(placed.iter().map(|g| LabelGlyph {
                sphere,
                glyph: g.glyph,
                offset: g.offset,
            }));
        }
        self.on_spheres = glyphs;
        self.upload(device, queue);
    }

    /// Replaces the labels at points (world positions, Å).
    pub fn set_points<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        labels: impl IntoIterator<Item = (Vec3, &'a str)>,
    ) {
        let mut glyphs = std::mem::take(&mut self.at_points);
        glyphs.clear();
        let mut points: Vec<[f32; 4]> = Vec::new();
        let mut placed: Vec<PlacedGlyph> = Vec::new();
        for (point, text) in labels {
            let index = points.len() as u32 | POINT;
            points.push(point.extend(1.0).to_array());
            placed.clear();
            self.font.layout(text, &mut placed);
            glyphs.extend(placed.iter().map(|g| LabelGlyph {
                sphere: index,
                glyph: g.glyph,
                offset: g.offset,
            }));
        }
        let bytes: &[u8] = bytemuck::cast_slice(&points);
        if bytes.len() as u64 > self.points.size() {
            self.points = storage(device, "label points", bytes.len() as u64);
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.points, 0, bytes);
        }
        self.at_points = glyphs;
        self.upload(device, queue);
    }

    /// Writes the glyphs of both kinds of labels.
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let size = 16 * (self.on_spheres.len() + self.at_points.len()) as u64;
        if size > self.instances.size() {
            self.instances = storage(device, "label glyphs", size);
        }
        let first: &[u8] = bytemuck::cast_slice(&self.on_spheres);
        if !first.is_empty() {
            queue.write_buffer(&self.instances, 0, first);
        }
        let second: &[u8] = bytemuck::cast_slice(&self.at_points);
        if !second.is_empty() {
            queue.write_buffer(&self.instances, first.len() as u64, second);
        }
        let glyphs = self.on_spheres.len() + self.at_points.len();
        self.count = u32::try_from(glyphs).unwrap_or(u32::MAX / 6).min(u32::MAX / 6);
    }

    /// Glyphs to draw.
    pub fn count(&self) -> u32 {
        self.count
    }

    /// Draws the labels over `target`'s final color.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &ViewportTarget,
        spheres: &wgpu::Buffer,
        uniform: &LabelUniform,
    ) {
        if self.count == 0 {
            return;
        }
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(uniform));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("labels"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: spheres.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: self.glyphs.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: self.instances.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.atlas),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry { binding: 6, resource: self.points.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("labels"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.color_view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            // Read only: no depth operations.
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth.view,
                depth_ops: None,
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(if target.color_format() == EXPORT_FORMAT {
            &self.pipeline_export
        } else {
            &self.pipeline
        });
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..self.count * 6, 0..1);
    }
}

fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn storage(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(16).next_multiple_of(16),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
