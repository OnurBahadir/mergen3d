//! The textures one 3D view renders through: G-buffer, lighting, temporal
//! history and the final color the GUI shows.

use std::sync::mpsc;

/// Final output: linear rendering, sRGB storage.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The same bytes viewed without sRGB decoding, for GUIs that composite in
/// gamma space (egui expects native textures in this format).
pub const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Final output of image exports: linear, half float, so 16-bit and EXR
/// files keep the precision 8-bit sRGB loses.
pub const EXPORT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Reversed-Z depth (cleared to 0, `Greater` test).
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// G-buffer: base color and the lit flag.
pub(crate) const ALBEDO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// G-buffer: view-space normal and roughness.
pub(crate) const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// G-buffer: object id (0 = background).
pub(crate) const ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
/// Lit color before tone mapping, and the temporal history.
pub(crate) const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Ambient occlusion (1 = open).
pub(crate) const AO_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// Translucent layers: weighted premultiplied color and opacity, summed.
pub(crate) const ACCUM_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Translucent layers: the product of (1 − opacity), cleared to 1.
pub(crate) const REVEAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;

#[derive(Debug)]
pub(crate) struct Layer {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl Layer {
    fn new(
        device: &wgpu::Device,
        size: wgpu::Extent3d,
        format: wgpu::TextureFormat,
        label: &str,
        usage: wgpu::TextureUsages,
    ) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, view }
    }
}

#[derive(Debug)]
pub struct ViewportTarget {
    color: wgpu::Texture,
    color_view: wgpu::TextureView,
    display_view: wgpu::TextureView,
    pub(crate) depth: Layer,
    pub(crate) albedo: Layer,
    pub(crate) normal: Layer,
    pub(crate) id: Layer,
    pub(crate) hdr: Layer,
    pub(crate) ao: Layer,
    pub(crate) accum: Layer,
    pub(crate) reveal: Layer,
    /// Temporal accumulation, ping-ponged each frame.
    pub(crate) history: [Layer; 2],
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
}

impl ViewportTarget {
    /// A target the GUI shows: sRGB 8-bit color.
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        Self::with_format(device, width, height, COLOR_FORMAT)
    }

    /// A target for image exports: linear half-float color
    /// ([`EXPORT_FORMAT`]), read back with [`read_rgba16f`](Self::read_rgba16f).
    pub fn for_export(device: &wgpu::Device, width: u32, height: u32) -> Self {
        Self::with_format(device, width, height, EXPORT_FORMAT)
    }

    fn with_format(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
    ) -> Self {
        let max = device.limits().max_texture_dimension_2d;
        let width = width.clamp(1, max);
        let height = height.clamp(1, max);
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        use wgpu::TextureUsages as U;
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewport color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC,
            view_formats: if format == COLOR_FORMAT { &[DISPLAY_FORMAT] } else { &[] },
        });
        let attachment = U::RENDER_ATTACHMENT | U::TEXTURE_BINDING;
        let display_format = (format == COLOR_FORMAT).then_some(DISPLAY_FORMAT);
        Self {
            color_view: color.create_view(&wgpu::TextureViewDescriptor::default()),
            display_view: color.create_view(&wgpu::TextureViewDescriptor {
                label: Some("viewport display"),
                format: display_format,
                ..Default::default()
            }),
            color,
            depth: Layer::new(
                device,
                size,
                DEPTH_FORMAT,
                "viewport depth",
                attachment | U::COPY_SRC,
            ),
            albedo: Layer::new(device, size, ALBEDO_FORMAT, "gbuffer albedo", attachment),
            normal: Layer::new(device, size, NORMAL_FORMAT, "gbuffer normal", attachment),
            id: Layer::new(device, size, ID_FORMAT, "gbuffer id", attachment | U::COPY_SRC),
            hdr: Layer::new(device, size, HDR_FORMAT, "lit color", attachment),
            ao: Layer::new(device, size, AO_FORMAT, "ambient occlusion", attachment),
            accum: Layer::new(device, size, ACCUM_FORMAT, "translucent color", attachment),
            reveal: Layer::new(device, size, REVEAL_FORMAT, "translucent reveal", attachment),
            history: [
                Layer::new(device, size, HDR_FORMAT, "history a", attachment),
                Layer::new(device, size, HDR_FORMAT, "history b", attachment),
            ],
            format,
            width,
            height,
        }
    }

    /// Recreates the textures if the size changed. Returns `true` if it did.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) -> bool {
        if (width.max(1), height.max(1)) == (self.width, self.height) {
            return false;
        }
        *self = Self::with_format(device, width, height, self.format);
        true
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// [`COLOR_FORMAT`] or [`EXPORT_FORMAT`].
    pub fn color_format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height as f32
    }

    pub fn color_view(&self) -> &wgpu::TextureView {
        &self.color_view
    }

    /// The color texture as [`DISPLAY_FORMAT`]: sRGB-encoded values read raw.
    pub fn display_view(&self) -> &wgpu::TextureView {
        &self.display_view
    }

    pub fn depth_view(&self) -> &wgpu::TextureView {
        &self.depth.view
    }

    /// Copies the color texture back to the CPU as tightly packed sRGB RGBA8.
    /// Blocks until the GPU is done; meant for screenshots and tests.
    pub fn read_rgba8(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u8> {
        read_texture(device, queue, &self.color, self.width, self.height, 4)
    }

    /// Copies an export target's color back as linear RGBA half floats (raw
    /// bits), tightly packed. Blocks.
    pub fn read_rgba16f(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<[u16; 4]> {
        assert_eq!(self.format, EXPORT_FORMAT, "only export targets hold half floats");
        let bytes = read_texture(device, queue, &self.color, self.width, self.height, 8);
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| [0, 2, 4, 6].map(|i| u16::from_le_bytes([b[i], b[i + 1]])))
            .collect()
    }

    /// The object ids of the last frame (0 = background), row by row.
    /// Blocks; meant for tests. Interactive picking reads single pixels.
    pub fn read_ids(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<u32> {
        let bytes = read_texture(device, queue, &self.id.texture, self.width, self.height, 4);
        bytes.as_chunks::<4>().0.iter().map(|&b| u32::from_le_bytes(b)).collect()
    }

    /// The depth of the last frame, row by row: reversed Z, 0 where
    /// nothing opaque was drawn. Blocks.
    pub fn read_depth(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Vec<f32> {
        let bytes = read_texture(device, queue, &self.depth.texture, self.width, self.height, 4);
        bytes.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect()
    }
}

/// Reads a whole texture of 4-byte texels (such as a window's surface
/// texture, if it allows copies) back to the CPU, tightly packed. Blocks.
pub fn read_texture_rgba8(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Vec<u8> {
    read_texture(device, queue, texture, texture.width(), texture.height(), 4)
}

/// Reads a whole texture of `texel_bytes`-byte texels back to the CPU,
/// tightly packed.
pub fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
    texel_bytes: u32,
) -> Vec<u8> {
    let unpadded = width * texel_bytes;
    let padded =
        unpadded.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);

    let (tx, rx) = mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
        // The receiver only disappears if this function already panicked.
        let _ = tx.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).expect("GPU poll failed during readback");
    rx.recv().expect("map callback dropped").expect("failed to map readback buffer");

    let mapped = buffer.slice(..).get_mapped_range().expect("readback range not mapped");
    let mut pixels = Vec::with_capacity((unpadded * height) as usize);
    for row in mapped.chunks_exact(padded as usize) {
        pixels.extend_from_slice(&row[..unpadded as usize]);
    }
    drop(mapped);
    buffer.unmap();
    pixels
}
