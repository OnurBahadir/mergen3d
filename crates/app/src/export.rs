//! Images of the 3D view at any size up to 16,384 pixels a side.
//!
//! The image is rendered tile by tile into a half-float target. Each tile
//! is drawn with a margin that is cut off afterwards, so ambient occlusion
//! and contours see across tile edges. Sizes given in pixels (lines, rings,
//! labels, contours) grow with the image, so it looks like the view on
//! screen, only sharper. A transparent background comes from drawing each
//! tile over black and over white: how much the result changes is how much
//! background shows through. The image is then written as 8- or 16-bit PNG,
//! 16-bit TIFF or OpenEXR (linear, half float).
//!
//! A path traced image takes the light of each tile from the path tracer:
//! the tile's samples are traced first, then the view draws its lines,
//! labels and marks over them as on screen.
//!
//! SVG and PDF images are vector drawings of the scene (`vector.rs`).

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use half::f16;
use mergen3d_pathtracer::{DENOISE_REACH, PathTracer, TraceSettings, TraceView};
use mergen3d_render::{
    ACCUMULATED_FRAMES, OrbitCamera, RenderSettings, Renderer, ViewWindow, ViewportTarget,
};
use rayon::prelude::*;

use crate::vector_image::{VectorCapture, VectorScene};

/// Largest image side in pixels.
pub const MAX_SIDE: u32 = 16_384;
/// Largest tile side in pixels, margins excluded.
const TILE: u32 = 2048;
/// Tiles of path traced images: the tracer keeps 48 bytes per pixel.
const TRACE_TILE: u32 = 1024;
/// Time one dispatch of the path tracer should take while an image renders.
const TRACE_DISPATCH: f64 = 0.05;
/// Ambient occlusion reaches at most a quarter of the image height
/// (`ao.wgsl`); margins are capped here to keep tiles affordable.
const MAX_MARGIN: u32 = 1024;
/// Margin for contours and the ambient occlusion blur when there is no
/// ambient occlusion, in pixels of the screen.
const SMALL_MARGIN: f32 = 4.0;

/// File formats images are written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImageFormat {
    #[default]
    Png8,
    Png16,
    Tiff16,
    /// Linear light, half float, premultiplied alpha.
    Exr,
    /// Vector drawings: shapes and text, surfaces as pictures.
    Svg,
    Pdf,
}

impl ImageFormat {
    pub const ALL: [Self; 6] =
        [Self::Png8, Self::Png16, Self::Tiff16, Self::Exr, Self::Svg, Self::Pdf];

    pub fn name(self) -> &'static str {
        match self {
            Self::Png8 => "PNG, 8 bit",
            Self::Png16 => "PNG, 16 bit",
            Self::Tiff16 => "TIFF, 16 bit",
            Self::Exr => "OpenEXR, half float",
            Self::Svg => "SVG, vector",
            Self::Pdf => "PDF, vector",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png8 | Self::Png16 => "png",
            Self::Tiff16 => "tif",
            Self::Exr => "exr",
            Self::Svg => "svg",
            Self::Pdf => "pdf",
        }
    }

    /// Shapes and text rather than pixels.
    pub fn is_vector(self) -> bool {
        matches!(self, Self::Svg | Self::Pdf)
    }

    /// The format a file name asks for: `.png` (8 bit), `.tif`/`.tiff`,
    /// `.exr`, `.svg`, `.pdf`.
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "png" => Some(Self::Png8),
            "tif" | "tiff" => Some(Self::Tiff16),
            "exr" => Some(Self::Exr),
            "svg" => Some(Self::Svg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    /// `png8`, `png16`, `tiff16`, `exr`, `svg` or `pdf`, as the command line
    /// names them.
    pub fn parse(text: &str) -> Option<Self> {
        match text.to_ascii_lowercase().as_str() {
            "png" | "png8" => Some(Self::Png8),
            "png16" => Some(Self::Png16),
            "tif" | "tiff" | "tiff16" => Some(Self::Tiff16),
            "exr" => Some(Self::Exr),
            "svg" => Some(Self::Svg),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }
}

/// What image to make.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportOptions {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    pub transparent: bool,
    /// Pixels per inch, written into PNG and TIFF files.
    pub dpi: f32,
    /// Keep the selection marks in the image.
    pub marks: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            format: ImageFormat::Png8,
            transparent: false,
            dpi: 300.0,
            marks: false,
        }
    }
}

impl ExportOptions {
    /// Bytes the image takes in memory while it is rendered.
    pub fn memory(&self) -> u64 {
        if self.format.is_vector() {
            let [w, h] = crate::vector_image::picture_size(self.width, self.height);
            return u64::from(w) * u64::from(h) * 16;
        }
        u64::from(self.width) * u64::from(self.height) * 8
    }

    /// Size on paper at the chosen resolution, in centimeters.
    pub fn print_size_cm(&self) -> (f32, f32) {
        let per_cm = self.dpi.max(1.0) / 2.54;
        (self.width as f32 / per_cm, self.height as f32 / per_cm)
    }
}

/// A rendered image: linear light, color premultiplied by alpha.
#[derive(Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<[f16; 4]>,
}

impl Image {
    fn new(width: u32, height: u32) -> Result<Self> {
        let count = width as usize * height as usize;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count).with_context(|| {
            format!("not enough memory for a {width} × {height} image ({} MB)", (count * 8) >> 20)
        })?;
        pixels.resize(count, [f16::ZERO; 4]);
        Ok(Self { width, height, pixels })
    }

    /// The image as 8-bit sRGB rows of straight-alpha RGBA.
    pub fn rgba8(&self) -> Vec<u8> {
        self.pixels
            .par_iter()
            .flat_map_iter(|&pixel| straight_srgb(pixel).map(|c| (c * 255.0).round() as u8))
            .collect()
    }

    /// The image as 8-bit sRGB rows of RGB, over its background.
    pub fn rgb8(&self) -> Vec<u8> {
        self.pixels
            .par_iter()
            .flat_map_iter(|&pixel| {
                let [r, g, b, _] = straight_srgb(pixel);
                [r, g, b].map(|c| (c * 255.0).round() as u8)
            })
            .collect()
    }
}

/// One tile of the image, margins excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tile {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

/// Splits an image into tiles of at most `side` pixels a side, row by row.
fn tiles(width: u32, height: u32, side: u32) -> Vec<Tile> {
    let mut tiles = Vec::new();
    for y in (0..height).step_by(side as usize) {
        for x in (0..width).step_by(side as usize) {
            tiles.push(Tile { x, y, width: side.min(width - x), height: side.min(height - y) });
        }
    }
    tiles
}

/// How an image is path traced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceJob {
    /// Samples per pixel.
    pub samples: u32,
    pub settings: TraceSettings,
}

/// A path traced image under way: the job, whether the tile is traced,
/// and samples per dispatch.
#[derive(Clone, Copy, Debug)]
struct Tracing {
    job: TraceJob,
    traced: bool,
    budget: u64,
}

/// Where the export stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    /// Share done, 0 to 1.
    Working(f32),
    Done,
}

/// An image being rendered, a frame at a time, so a window stays
/// responsive meanwhile.
#[derive(Debug)]
pub struct ExportJob {
    pub path: PathBuf,
    pub options: ExportOptions,
    camera: OrbitCamera,
    /// The settings of the view, restored afterwards.
    settings: RenderSettings,
    pixel_scale: f32,
    tiles: Vec<Tile>,
    margin: u32,
    /// Tile and pass (over black, then over white) being rendered.
    current: usize,
    pass: usize,
    frames: u32,
    target: Option<ViewportTarget>,
    /// The current tile over black, until it is drawn over white.
    over_black: Vec<[f32; 4]>,
    image: Image,
    tracing: Option<Tracing>,
    /// Why the image could not be made.
    failed: Option<anyhow::Error>,
    /// SVG and PDF images: what the drawing is made of, taken in steps.
    vector: Option<Box<VectorCapture>>,
}

/// A finished image: pixels, or a vector drawing.
#[derive(Debug)]
pub enum Output {
    Raster(Image),
    Vector(Box<VectorScene>),
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({} × {})", self.width, self.height)
    }
}

impl ExportJob {
    /// An image of `camera`'s view as `settings` draw it on a screen
    /// `screen_height` pixels high.
    pub fn new(
        path: PathBuf,
        options: ExportOptions,
        camera: &OrbitCamera,
        settings: RenderSettings,
        screen_height: u32,
    ) -> Result<Self> {
        if options.format.is_vector() {
            let ExportOptions { width, height, .. } = options;
            ensure!(
                (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height),
                "images are 1 to {MAX_SIDE} pixels a side, not {width} × {height}"
            );
            let small = ExportOptions { width: 1, height: 1, ..options };
            let mut job = Self::with_margins(path, small, camera, settings, screen_height, false)?;
            job.options = options;
            job.tiles.clear();
            let capture = VectorCapture::new(options, camera, settings, screen_height);
            job.vector = Some(Box::new(capture));
            return Ok(job);
        }
        Self::with_margins(path, options, camera, settings, screen_height, true)
    }

    /// A frame of a video: as an image, but one tile needs no wide margin
    /// for ambient occlusion to match its neighbours, so less is drawn.
    pub fn video_frame(
        options: ExportOptions,
        camera: &OrbitCamera,
        settings: RenderSettings,
        screen_height: u32,
        target: Option<ViewportTarget>,
    ) -> Result<Self> {
        let single = tiles(options.width, options.height, TILE).len() == 1;
        let mut job =
            Self::with_margins(PathBuf::new(), options, camera, settings, screen_height, !single)?;
        job.target = target;
        Ok(job)
    }

    fn with_margins(
        path: PathBuf,
        options: ExportOptions,
        camera: &OrbitCamera,
        settings: RenderSettings,
        screen_height: u32,
        wide: bool,
    ) -> Result<Self> {
        let ExportOptions { width, height, .. } = options;
        ensure!(
            (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height),
            "images are 1 to {MAX_SIDE} pixels a side, not {width} × {height}"
        );
        let pixel_scale = height as f32 / screen_height.max(1) as f32;
        let small = (SMALL_MARGIN * pixel_scale.max(1.0)).ceil() as u32 + 2;
        let margin = if settings.ambient_occlusion > 0.0 && wide {
            (height / 4 + small).min(MAX_MARGIN)
        } else {
            small.min(MAX_MARGIN)
        };
        Ok(Self {
            image: Image::new(width, height)?,
            path,
            options,
            camera: *camera,
            settings,
            pixel_scale,
            tiles: tiles(width, height, TILE),
            margin,
            current: 0,
            pass: 0,
            frames: 0,
            target: None,
            over_black: Vec::new(),
            tracing: None,
            failed: None,
            vector: None,
        })
    }

    /// A path traced image: smaller tiles, with room for the denoiser.
    pub fn path_traced(
        path: PathBuf,
        options: ExportOptions,
        camera: &OrbitCamera,
        settings: RenderSettings,
        screen_height: u32,
        trace: TraceJob,
    ) -> Result<Self> {
        let mut job = Self::with_margins(path, options, camera, settings, screen_height, false)?;
        job.tiles = tiles(options.width, options.height, TRACE_TILE);
        if trace.settings.denoise && job.tiles.len() > 1 {
            job.margin = job.margin.max(DENOISE_REACH + 2);
        }
        job.tracing = Some(Tracing { job: trace, traced: false, budget: 1 << 20 });
        Ok(job)
    }

    fn passes(&self) -> usize {
        if self.options.transparent { 2 } else { 1 }
    }

    /// Share of the work done, 0 to 1.
    pub fn progress(&self) -> f32 {
        let steps = (self.tiles.len() * self.passes()) as f32;
        let tile = self.frames.min(ACCUMULATED_FRAMES) as f32 / ACCUMULATED_FRAMES as f32;
        ((self.current * self.passes() + self.pass) as f32 + tile) / steps
    }

    /// Share done of a path traced image, from the samples of its tile.
    fn trace_progress(&self, samples: u32) -> f32 {
        let Some(tracing) = &self.tracing else { return self.progress() };
        let tile = samples as f32 / tracing.job.samples.max(1) as f32;
        (self.current as f32 + 0.98 * tile.min(1.0)) / self.tiles.len() as f32
    }

    /// Traces the current tile a little further; true once it is resolved
    /// and handed to `renderer`.
    fn trace_tile(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        tracer: &mut PathTracer,
    ) -> bool {
        let Some(tracing) = &mut self.tracing else { return true };
        if tracing.traced {
            return true;
        }
        let wanted = tracing.job.samples.max(1);
        if tracer.samples() < wanted {
            let started = std::time::Instant::now();
            let left = u64::from(wanted - tracer.samples());
            let target = self.target.as_ref().map_or(1, |t| {
                let (w, h) = t.size();
                u64::from(w) * u64::from(h)
            });
            tracer.trace(device, queue, tracing.budget.min(left * target));
            // Wait, so a frame's time measures the GPU's work.
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let took = started.elapsed().as_secs_f64();
            let factor = if took < 0.6 * TRACE_DISPATCH {
                1.5
            } else if took > 1.6 * TRACE_DISPATCH {
                0.6
            } else {
                1.0
            };
            tracing.budget = ((tracing.budget as f64 * factor) as u64).clamp(1 << 14, 1 << 28);
            if tracer.samples() < wanted {
                return false;
            }
        }
        tracer.resolve(device, queue, false);
        renderer.set_path_traced(tracer.output().map(|(_, view)| view.clone()));
        tracing.traced = true;
        true
    }

    /// Renders the next frame; after the last one the image is complete.
    pub fn step(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &mut Renderer,
        mut tracer: Option<&mut PathTracer>,
    ) -> Progress {
        if let Some(vector) = &mut self.vector {
            return match vector.step(device, queue, renderer) {
                Ok(progress) => progress,
                Err(error) => {
                    self.failed = Some(error);
                    Progress::Done
                }
            };
        }
        let Some(&tile) = self.tiles.get(self.current) else { return Progress::Done };
        let m = self.margin;
        let size = (tile.width + 2 * m, tile.height + 2 * m);
        if self.frames == 0 {
            match &mut self.target {
                Some(target) => {
                    target.resize(device, size.0, size.1);
                }
                None => self.target = Some(ViewportTarget::for_export(device, size.0, size.1)),
            }
            let background = match (self.options.transparent, self.pass) {
                (false, _) => self.settings.background,
                (true, 0) => [0; 3],
                (true, _) => [255; 3],
            };
            renderer.set_settings(RenderSettings { background, ..self.settings });
            renderer.set_label_backdrop(Some(self.settings.background));
            renderer.set_pixel_scale(self.pixel_scale);
            let image = (self.options.width, self.options.height);
            let (x, y) = (i64::from(tile.x) - i64::from(m), i64::from(tile.y) - i64::from(m));
            let window = ViewWindow::tile(image, x, y, size.0, size.1);
            renderer.set_view_window(Some(window));
            // A new tile is traced; the pass over white reuses its light.
            if let Some(tracing) = self.tracing.as_mut().filter(|_| self.pass == 0) {
                tracing.traced = false;
            }
            if let (Some(tracing), Some(tracer)) = (&self.tracing, tracer.as_deref_mut())
                && !tracing.traced
            {
                let view = TraceView {
                    camera: self.camera,
                    width: size.0,
                    height: size.1,
                    window: Some(window),
                };
                tracer.set_view(device, &view, &tracing.job.settings);
            }
        }
        if let Some(tracer) = tracer
            && !self.trace_tile(device, queue, renderer, tracer)
        {
            // Not drawn yet: the next step comes back here.
            self.frames = 1;
            return Progress::Working(self.trace_progress(tracer.samples()));
        }
        let target = self.target.as_ref().expect("made above");
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("image export"),
        });
        renderer.render(device, queue, &mut encoder, target, &self.camera);
        queue.submit([encoder.finish()]);
        self.frames += 1;
        if renderer.needs_more_frames() {
            return Progress::Working(self.progress());
        }

        let rendered = target.read_rgba16f(device, queue);
        let inner = |row: u32, column: u32| {
            let at = ((row + m) * size.0 + column + m) as usize;
            rendered[at].map(|bits| f16::from_bits(bits).to_f32())
        };
        let last_pass = self.pass + 1 == self.passes();
        if !last_pass {
            self.over_black = (0..tile.height)
                .flat_map(|row| (0..tile.width).map(move |column| (row, column)))
                .map(|(row, column)| inner(row, column))
                .collect();
        }
        if last_pass {
            for row in 0..tile.height {
                for column in 0..tile.width {
                    let pixel = if self.options.transparent {
                        let black = self.over_black[(row * tile.width + column) as usize];
                        over_black_and_white(black, inner(row, column))
                    } else {
                        let [r, g, b, _] = inner(row, column);
                        [r, g, b, 1.0]
                    };
                    let at = (tile.y + row) as usize * self.options.width as usize
                        + (tile.x + column) as usize;
                    self.image.pixels[at] = pixel.map(f16::from_f32);
                }
            }
        }
        self.frames = 0;
        if last_pass {
            self.pass = 0;
            self.current += 1;
        } else {
            self.pass += 1;
        }
        if self.current == self.tiles.len() {
            Progress::Done
        } else {
            Progress::Working(self.progress())
        }
    }

    /// Whether the image is path traced.
    pub fn is_traced(&self) -> bool {
        self.tracing.is_some()
    }

    /// Puts back how `renderer` draws the view on screen.
    pub fn restore(&self, renderer: &mut Renderer) {
        if let Some(vector) = &self.vector {
            vector.restore(renderer);
        }
        renderer.set_path_traced(None);
        renderer.set_view_window(None);
        renderer.set_pixel_scale(1.0);
        renderer.set_label_backdrop(None);
        renderer.set_settings(self.settings);
    }

    /// The finished image.
    pub fn into_image(self) -> Image {
        self.image
    }

    /// The finished image or drawing.
    pub fn into_output(self) -> Result<Output> {
        if let Some(error) = self.failed {
            return Err(error);
        }
        match self.vector {
            Some(vector) => {
                let scene = vector.into_scene().context("the drawing was not finished")?;
                Ok(Output::Vector(Box::new(scene)))
            }
            None => Ok(Output::Raster(self.image)),
        }
    }

    /// The finished image, and the render target for the next frame.
    pub fn into_parts(self) -> (Image, Option<ViewportTarget>) {
        (self.image, self.target)
    }
}

/// Color with alpha from a pixel over black and the same over white: over
/// black it is α·color, over white α·color + (1 − α).
fn over_black_and_white(black: [f32; 4], white: [f32; 4]) -> [f32; 4] {
    let through = (0..3).map(|i| white[i] - black[i]).sum::<f32>() / 3.0;
    let alpha = (1.0 - through).clamp(0.0, 1.0);
    if alpha <= 1.0 / 4096.0 {
        return [0.0; 4];
    }
    // Premultiplied color can not exceed alpha.
    let [r, g, b] = [0, 1, 2].map(|i| black[i].clamp(0.0, alpha));
    [r, g, b, alpha]
}

/// sRGB encoding of linear light, 0 to 1.
fn srgb_encode(linear: f32) -> f32 {
    let c = linear.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// A pixel as sRGB values 0 to 1 with straight alpha.
fn straight_srgb(pixel: [f16; 4]) -> [f32; 4] {
    let [r, g, b, a] = pixel.map(f16::to_f32);
    let a = a.clamp(0.0, 1.0);
    let unpremultiply = |c: f32| if a > 0.0 { c / a } else { 0.0 };
    [srgb_encode(unpremultiply(r)), srgb_encode(unpremultiply(g)), srgb_encode(unpremultiply(b)), a]
}

/// Rows encoded at once (in parallel) before they are written.
const ROWS_PER_BLOCK: usize = 256;

/// The image's rows, a block at a time, as `channels` integer samples per
/// pixel scaled to `max`.
fn quantized_rows<T: Send>(
    image: &Image,
    channels: usize,
    max: f32,
    convert: impl Fn(f32) -> T + Sync,
    mut write: impl FnMut(&[T]) -> Result<()>,
) -> Result<()> {
    let width = image.width as usize;
    for block in image.pixels.chunks(width * ROWS_PER_BLOCK) {
        let samples: Vec<T> = block
            .par_iter()
            .flat_map_iter(|&pixel| {
                let values = straight_srgb(pixel);
                (0..channels).map(move |i| values[i])
            })
            .map(|v| convert((v * max).round()))
            .collect();
        write(&samples)?;
    }
    Ok(())
}

/// Writes `image` to `path` as `options` ask.
pub fn write(image: &Image, path: &Path, options: &ExportOptions) -> Result<()> {
    let result = match options.format {
        ImageFormat::Png8 | ImageFormat::Png16 => write_png(image, path, options),
        ImageFormat::Tiff16 => write_tiff(image, path, options),
        ImageFormat::Exr => write_exr(image, path, options),
        ImageFormat::Svg | ImageFormat::Pdf => {
            Err(anyhow::anyhow!("vector images are drawn from the scene, not from pixels"))
        }
    };
    result.with_context(|| format!("could not write {}", path.display()))
}

/// Writes a finished image or drawing to `path`.
pub fn write_output(output: &Output, path: &Path, options: &ExportOptions) -> Result<()> {
    match output {
        Output::Raster(image) => write(image, path, options),
        Output::Vector(scene) => crate::vector_image::write(scene, path).map(|_| ()),
    }
}

fn write_png(image: &Image, path: &Path, options: &ExportOptions) -> Result<()> {
    let file = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(file, image.width, image.height);
    let channels = if options.transparent { 4 } else { 3 };
    encoder.set_color(if options.transparent { png::ColorType::Rgba } else { png::ColorType::Rgb });
    let sixteen = options.format == ImageFormat::Png16;
    encoder.set_depth(if sixteen { png::BitDepth::Sixteen } else { png::BitDepth::Eight });
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let per_meter = (options.dpi.max(1.0) / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(png::PixelDimensions {
        xppu: per_meter,
        yppu: per_meter,
        unit: png::Unit::Meter,
    }));
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer()?;
    use std::io::Write;
    if sixteen {
        quantized_rows(
            image,
            channels,
            65535.0,
            |v| v as u16,
            |samples| {
                let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_be_bytes()).collect();
                stream.write_all(&bytes)?;
                Ok(())
            },
        )?;
    } else {
        quantized_rows(
            image,
            channels,
            255.0,
            |v| v as u8,
            |samples| {
                stream.write_all(samples)?;
                Ok(())
            },
        )?;
    }
    stream.finish()?;
    writer.finish()?;
    Ok(())
}

fn write_tiff(image: &Image, path: &Path, options: &ExportOptions) -> Result<()> {
    use tiff::encoder::{Compression, DeflateLevel, Rational, TiffEncoder, colortype};
    use tiff::tags::{ExtraSamples, ResolutionUnit};
    let file = BufWriter::new(File::create(path)?);
    let mut encoder =
        TiffEncoder::new(file)?.with_compression(Compression::Deflate(DeflateLevel::Fast));
    let mut tiff = encoder.new_image::<colortype::RGB16>(image.width, image.height)?;
    let channels = if options.transparent {
        tiff.extra_samples(&[ExtraSamples::UnassociatedAlpha])?;
        4
    } else {
        3
    };
    tiff.resolution(
        ResolutionUnit::Inch,
        Rational { n: options.dpi.max(1.0).round() as u32, d: 1 },
    );
    tiff.rows_per_strip(ROWS_PER_BLOCK as u32)?;
    quantized_rows(
        image,
        channels,
        65535.0,
        |v| v as u16,
        |samples| {
            tiff.write_strip(samples)?;
            Ok(())
        },
    )?;
    tiff.finish()?;
    Ok(())
}

fn write_exr(image: &Image, path: &Path, options: &ExportOptions) -> Result<()> {
    let (width, height) = (image.width as usize, image.height as usize);
    let pixel = |x: usize, y: usize| image.pixels[y * width + x];
    let result = if options.transparent {
        exr::prelude::write_rgba_file(path, width, height, |x, y| {
            let [r, g, b, a] = pixel(x, y);
            (r, g, b, a)
        })
    } else {
        exr::prelude::write_rgb_file(path, width, height, |x, y| {
            let [r, g, b, _] = pixel(x, y);
            (r, g, b)
        })
    };
    if let Err(error) = result {
        bail!("{error}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_split_into_tiles_that_cover_them_once() {
        let all = tiles(5000, 2100, TILE);
        assert_eq!(all.len(), 3 * 2);
        let area: u64 = all.iter().map(|t| u64::from(t.width) * u64::from(t.height)).sum();
        assert_eq!(area, 5000 * 2100);
        assert_eq!(all[2], Tile { x: 4096, y: 0, width: 904, height: 2048 });
        assert_eq!(all[5], Tile { x: 4096, y: 2048, width: 904, height: 52 });
    }

    #[test]
    fn transparency_comes_from_black_and_white_backgrounds() {
        // Half covered by a red surface (linear 0.8).
        let color = 0.8 * 0.5;
        let pixel = over_black_and_white([color, 0.0, 0.0, 1.0], [color + 0.5, 0.5, 0.5, 1.0]);
        assert!((pixel[3] - 0.5).abs() < 1e-6 && (pixel[0] - 0.4).abs() < 1e-6);
        assert_eq!(over_black_and_white([0.0; 4], [1.0; 4]), [0.0; 4]);
        let opaque = over_black_and_white([0.2, 0.3, 0.4, 1.0], [0.2, 0.3, 0.4, 1.0]);
        assert_eq!(opaque, [0.2, 0.3, 0.4, 1.0]);
        // Straight sRGB undoes the premultiplication.
        let straight = straight_srgb(pixel.map(f16::from_f32));
        assert!((straight[0] - srgb_encode(0.8)).abs() < 2e-3);
    }

    #[test]
    fn formats_follow_file_names() {
        assert_eq!(ImageFormat::from_path(Path::new("a.PNG")), Some(ImageFormat::Png8));
        assert_eq!(ImageFormat::from_path(Path::new("a.tiff")), Some(ImageFormat::Tiff16));
        assert_eq!(ImageFormat::from_path(Path::new("a.exr")), Some(ImageFormat::Exr));
        assert_eq!(ImageFormat::from_path(Path::new("a.jpg")), None);
        assert_eq!(ImageFormat::parse("png16"), Some(ImageFormat::Png16));
        let options = ExportOptions { width: 3000, height: 1500, dpi: 300.0, ..Default::default() };
        let (w, h) = options.print_size_cm();
        assert!((w - 25.4).abs() < 1e-3 && (h - 12.7).abs() < 1e-3);
        assert_eq!(options.memory(), 3000 * 1500 * 8);
    }

    #[test]
    fn every_format_writes_a_file_that_reads_back() {
        let dir = std::env::temp_dir().join(format!("mergen3d-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut image = Image::new(5, 3).unwrap();
        image.pixels[7] = [0.5, 0.25, 0.0, 0.5].map(f16::from_f32);
        for format in ImageFormat::ALL {
            for transparent in [false, true] {
                let options = ExportOptions { format, transparent, ..Default::default() };
                let path = dir.join(format!("test-{transparent}.{}", format.extension()));
                if format.is_vector() {
                    // Vector images come from the scene, not from pixels
                    // (`vector_image` tests them).
                    assert!(write(&image, &path, &options).is_err());
                    continue;
                }
                write(&image, &path, &options).unwrap();
                let size = std::fs::metadata(&path).unwrap().len();
                assert!(size > 40, "{format:?}: {size} bytes");
                if format == ImageFormat::Png8 {
                    let decoded = image::open(&path).unwrap();
                    assert_eq!((decoded.width(), decoded.height()), (5, 3));
                    let rgba = decoded.to_rgba8();
                    let pixel = rgba.get_pixel(2, 1).0;
                    assert_eq!(pixel[3], if transparent { 128 } else { 255 });
                    // Straight color: premultiplied 0.5 red over alpha 0.5.
                    assert_eq!(pixel[0], 255);
                }
            }
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
