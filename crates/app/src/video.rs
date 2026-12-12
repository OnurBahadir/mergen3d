//! Video files from rendered frames: AV1 in MP4 (rav1e, with a small MP4
//! writer of our own), GIF (a palette per frame), a numbered PNG sequence,
//! and H.264 MP4 through ffmpeg when the system has it.
//!
//! Frames arrive as 8-bit sRGB rows of RGB. A [`VideoWriter`] encodes them
//! on a thread of its own; a few frames wait in between, so rendering and
//! encoding overlap while memory stays bounded.

use std::borrow::Cow;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::thread::JoinHandle;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};

use crate::playback::FrameKey;
use anyhow::{Context as _, Result, anyhow, bail, ensure};
use rayon::prelude::*;

/// Largest video side in pixels.
pub const MAX_SIDE: u32 = 8192;
/// Frames per second a video may have.
pub const FPS_RANGE: RangeInclusive<u32> = 1..=120;
/// GIF delays are whole hundredths of a second, and players slow down
/// delays under two: at most 50 frames per second.
pub const GIF_MAX_FPS: u32 = 50;
/// Frames waiting between rendering and encoding.
const QUEUE: usize = 3;
/// rav1e's speed preset (0 slowest, 10 fastest). Without the encoder's
/// assembly, 10 with a tile per thread takes about 0.2 s a 720p frame and
/// 0.45 s a 1080p frame on 8 cores (8 took 2.6 times as long, for files
/// about 40 % smaller).
const AV1_SPEED: u8 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoFormat {
    #[default]
    Av1,
    H264,
    Gif,
    Png,
}

impl VideoFormat {
    pub const ALL: [Self; 4] = [Self::Av1, Self::H264, Self::Gif, Self::Png];

    pub fn name(self) -> &'static str {
        match self {
            Self::Av1 => "AV1 MP4",
            Self::H264 => "H.264 MP4 (ffmpeg)",
            Self::Gif => "GIF",
            Self::Png => "PNG sequence",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Av1 | Self::H264 => "mp4",
            Self::Gif => "gif",
            Self::Png => "png",
        }
    }

    /// The format a file name asks for: `.mp4` is AV1, `.gif` GIF and
    /// `.png` a sequence.
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "mp4" | "m4v" => Some(Self::Av1),
            "gif" => Some(Self::Gif),
            "png" => Some(Self::Png),
            _ => None,
        }
    }

    /// 4:2:0 video needs even sides.
    pub fn even_sides(self) -> bool {
        matches!(self, Self::Av1 | Self::H264)
    }

    pub fn max_fps(self) -> u32 {
        if self == Self::Gif { GIF_MAX_FPS } else { *FPS_RANGE.end() }
    }

    /// Whether this system can write it: H.264 needs ffmpeg.
    pub fn available(self) -> bool {
        self != Self::H264 || ffmpeg().is_some()
    }
}

/// How frames are encoded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EncodeOptions {
    pub format: VideoFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// 0 (smallest file) to 100 (best picture).
    pub quality: u8,
}

impl EncodeOptions {
    pub fn check(&self) -> Result<()> {
        let Self { format, width, height, fps, quality } = *self;
        ensure!(
            (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height),
            "videos are 1 to {MAX_SIDE} pixels a side, not {width} × {height}"
        );
        ensure!(
            !format.even_sides() || (width % 2 == 0 && height % 2 == 0),
            "{} needs even sides, not {width} × {height}",
            format.name()
        );
        ensure!(
            (1..=format.max_fps()).contains(&fps),
            "{} plays 1 to {} frames per second, not {fps}",
            format.name(),
            format.max_fps()
        );
        ensure!(quality <= 100, "quality is 0 to 100, not {quality}");
        Ok(())
    }

    /// Bytes of one frame of RGB.
    pub fn frame_bytes(&self) -> usize {
        self.width as usize * self.height as usize * 3
    }
}

/// The video the Export Video window describes.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoSettings {
    pub format: VideoFormat,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub quality: u8,
    /// A trajectory's frames, from 1: the first, the last (inclusive) and
    /// every how many.
    pub first: usize,
    pub last: usize,
    pub every: usize,
    /// The frame, time and step in a corner.
    pub time_label: bool,
    /// The selection's rings drawn too.
    pub marks: bool,
}

impl Default for VideoSettings {
    fn default() -> Self {
        Self {
            format: VideoFormat::Av1,
            width: 1920,
            height: 1080,
            fps: 30,
            quality: 70,
            first: 1,
            last: usize::MAX,
            every: 1,
            time_label: false,
            marks: false,
        }
    }
}

impl VideoSettings {
    pub fn encode_options(&self) -> EncodeOptions {
        EncodeOptions {
            format: self.format,
            width: self.width,
            height: self.height,
            fps: self.fps,
            quality: self.quality,
        }
    }

    /// Sides made even where the format needs it, and the rate within its
    /// range.
    pub fn fitted(&self) -> Self {
        let mut fitted = self.clone();
        if self.format.even_sides() {
            fitted.width = (self.width & !1).max(2);
            fitted.height = (self.height & !1).max(2);
        }
        fitted.fps = self.fps.clamp(1, self.format.max_fps());
        fitted
    }

    /// The trajectory frames shown (from 0), with the steps drawn between
    /// neighbouring frames when every frame is taken.
    pub fn places(&self, frames: usize, between: u32) -> Vec<FrameKey> {
        if frames == 0 {
            return Vec::new();
        }
        let first = self.first.clamp(1, frames) - 1;
        let last = self.last.clamp(first + 1, frames) - 1;
        let every = self.every.max(1);
        let mut places = Vec::new();
        for frame in (first..=last).step_by(every) {
            places.push(FrameKey::frame(frame));
            if every == 1 && frame < last {
                places.extend((1..=between).map(|step| FrameKey { frame, step }));
            }
        }
        places
    }
}

/// What a finished video holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub frames: usize,
    pub bytes: u64,
}

trait Encoder: Send {
    fn add(&mut self, rgb: Vec<u8>) -> Result<()>;
    fn finish(self: Box<Self>) -> Result<Written>;
}

/// A video being encoded on a thread of its own.
pub struct VideoWriter {
    pub path: PathBuf,
    pub options: EncodeOptions,
    sender: Option<SyncSender<Vec<u8>>>,
    thread: Option<JoinHandle<Result<Written>>>,
}

impl std::fmt::Debug for VideoWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoWriter")
            .field("path", &self.path)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

impl VideoWriter {
    /// Opens the file (or starts ffmpeg) now, so a wrong path fails at once.
    pub fn start(path: PathBuf, options: EncodeOptions) -> Result<Self> {
        options.check()?;
        let encoder: Box<dyn Encoder> = match options.format {
            VideoFormat::Av1 => Box::new(Av1::new(&path, &options)?),
            VideoFormat::H264 => Box::new(Ffmpeg::new(&path, &options)?),
            VideoFormat::Gif => Box::new(Gif::new(&path, &options)?),
            VideoFormat::Png => Box::new(PngSequence::new(&path, &options)),
        };
        let (sender, receiver) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let thread =
            std::thread::Builder::new().name("mergen3d-video".into()).spawn(move || {
                let mut encoder = encoder;
                for frame in receiver {
                    encoder.add(frame)?;
                }
                encoder.finish()
            })?;
        Ok(Self { path, options, sender: Some(sender), thread: Some(thread) })
    }

    /// Hands a frame to the encoder; gives it back if the queue is full.
    pub fn offer(&mut self, rgb: Vec<u8>) -> Result<Option<Vec<u8>>> {
        ensure!(rgb.len() == self.options.frame_bytes(), "a frame of the wrong size");
        let sender = self.sender.as_ref().context("the video is finished")?;
        match sender.try_send(rgb) {
            Ok(()) => Ok(None),
            Err(TrySendError::Full(rgb)) => Ok(Some(rgb)),
            Err(TrySendError::Disconnected(_)) => Err(self.failure()),
        }
    }

    /// Hands a frame to the encoder, waiting for room.
    pub fn send(&mut self, rgb: Vec<u8>) -> Result<()> {
        ensure!(rgb.len() == self.options.frame_bytes(), "a frame of the wrong size");
        let sender = self.sender.as_ref().context("the video is finished")?;
        if sender.send(rgb).is_err() {
            return Err(self.failure());
        }
        Ok(())
    }

    /// Why the encoder stopped.
    fn failure(&mut self) -> anyhow::Error {
        self.sender = None;
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(Err(error))) => error,
            Some(Err(_)) => anyhow!("the video encoder stopped unexpectedly"),
            _ => anyhow!("the video encoder stopped"),
        }
    }

    /// Encodes what is queued and closes the file.
    pub fn finish(mut self) -> Result<Written> {
        self.sender = None;
        let thread = self.thread.take().context("the video is finished")?;
        let written =
            thread.join().map_err(|_| anyhow!("the video encoder stopped unexpectedly"))?;
        written.with_context(|| format!("could not write {}", self.path.display()))
    }
}

impl Drop for VideoWriter {
    fn drop(&mut self) {
        // The file is closed properly with the frames so far.
        self.sender = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Quality 0–100 as rav1e's quantizer (255 is the coarsest).
fn av1_quantizer(quality: u8) -> usize {
    (230 - 2 * usize::from(quality.min(100))).max(10)
}

/// Quality 0–100 as x264's constant rate factor (lower is better).
fn h264_crf(quality: u8) -> u32 {
    (35.0 - f64::from(quality.min(100)) * 0.22).round() as u32
}

/// Quality 0–100 as the GIF palette's sampling speed (1 is the most careful).
fn gif_speed(quality: u8) -> i32 {
    1 + (100 - i32::from(quality.min(100))) * 29 / 100
}

struct Av1 {
    context: rav1e::Context<u8>,
    mp4: Mp4Writer<BufWriter<File>>,
    width: usize,
    height: usize,
    frames: usize,
}

impl Av1 {
    fn new(path: &Path, options: &EncodeOptions) -> Result<Self> {
        use rav1e::prelude::*;
        let mut config = EncoderConfig::with_speed_preset(AV1_SPEED);
        config.width = options.width as usize;
        config.height = options.height as usize;
        config.time_base = Rational::new(1, u64::from(options.fps));
        config.bit_depth = 8;
        config.chroma_sampling = ChromaSampling::Cs420;
        config.pixel_range = PixelRange::Limited;
        config.color_description = Some(ColorDescription {
            color_primaries: ColorPrimaries::BT709,
            transfer_characteristics: TransferCharacteristics::BT709,
            matrix_coefficients: MatrixCoefficients::BT709,
        });
        config.quantizer = av1_quantizer(options.quality);
        // A key frame at least every ten seconds, so seeking stays quick.
        config.max_key_frame_interval = u64::from(options.fps) * 10;
        // rav1e works on tiles in parallel: one per thread (it keeps tiles
        // at least 256 pixels wide, so small frames get fewer).
        let threads = rayon::current_num_threads();
        config.tiles = threads;
        let context: Context<u8> = Config::new()
            .with_encoder_config(config)
            .with_threads(threads)
            .new_context()
            .map_err(|e| anyhow!("the AV1 encoder: {e}"))?;
        let header = context.container_sequence_header();
        let file =
            File::create(path).with_context(|| format!("could not create {}", path.display()))?;
        let mp4 = Mp4Writer::new(
            BufWriter::new(file),
            options.width,
            options.height,
            options.fps,
            header,
        )?;
        Ok(Self {
            context,
            mp4,
            width: options.width as usize,
            height: options.height as usize,
            frames: 0,
        })
    }

    /// Writes the packets ready; true once the encoder has given all.
    fn drain(&mut self) -> Result<bool> {
        use rav1e::prelude::*;
        loop {
            match self.context.receive_packet() {
                Ok(packet) => {
                    let key = packet.frame_type == FrameType::KEY;
                    self.mp4.add(&without_temporal_delimiters(&packet.data), key)?;
                }
                Err(EncoderStatus::Encoded) => {}
                Err(EncoderStatus::NeedMoreData) => return Ok(false),
                Err(EncoderStatus::LimitReached) => return Ok(true),
                Err(error) => bail!("the AV1 encoder: {error}"),
            }
        }
    }
}

impl Encoder for Av1 {
    fn add(&mut self, rgb: Vec<u8>) -> Result<()> {
        let (y, u, v) = rgb_to_yuv420(&rgb, self.width, self.height);
        let chroma_width = self.width.div_ceil(2);
        let mut frame = self.context.new_frame();
        frame.planes[0].copy_from_raw_u8(&y, self.width, 1);
        frame.planes[1].copy_from_raw_u8(&u, chroma_width, 1);
        frame.planes[2].copy_from_raw_u8(&v, chroma_width, 1);
        self.context.send_frame(frame).map_err(|e| anyhow!("the AV1 encoder: {e}"))?;
        self.frames += 1;
        self.drain()?;
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<Written> {
        self.context.flush();
        // After a flush the encoder gives every packet, then says so.
        for _ in 0..=self.frames + 16 {
            if self.drain()? {
                break;
            }
        }
        let frames = self.mp4.samples();
        let bytes = self.mp4.finish()?;
        Ok(Written { frames, bytes })
    }
}

/// A packet's OBUs without temporal delimiters, which MP4 samples leave out.
fn without_temporal_delimiters(data: &[u8]) -> Cow<'_, [u8]> {
    const TEMPORAL_DELIMITER: u8 = 2;
    let mut kept = Vec::with_capacity(data.len());
    let mut at = 0;
    while at < data.len() {
        let header = data[at];
        let kind = (header >> 3) & 0x0f;
        let extension = usize::from(header & 0x04 != 0);
        if header & 0x02 == 0 {
            // Without a size the OBU runs to the end.
            kept.extend_from_slice(&data[at..]);
            break;
        }
        let Some((size, length)) = leb128(&data[(at + 1 + extension).min(data.len())..]) else {
            return Cow::Borrowed(data);
        };
        let end = at + 1 + extension + length + size as usize;
        if end > data.len() {
            return Cow::Borrowed(data);
        }
        if kind != TEMPORAL_DELIMITER {
            kept.extend_from_slice(&data[at..end]);
        }
        at = end;
    }
    if kept.len() == data.len() { Cow::Borrowed(data) } else { Cow::Owned(kept) }
}

/// An unsigned LEB128 number and the bytes it took.
fn leb128(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (i, &byte) in bytes.iter().take(8).enumerate() {
        value |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

/// BT.709 limited-range Y, Cb and Cr planes of sRGB rows; chroma from the
/// average of each 2 × 2 block.
fn rgb_to_yuv420(rgb: &[u8], width: usize, height: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    const KR: f32 = 0.2126;
    const KB: f32 = 0.0722;
    const KG: f32 = 1.0 - KR - KB;
    let luma = |r: f32, g: f32, b: f32| KR * r + KG * g + KB * b;
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    let mut y = vec![0u8; width * height];
    y.par_chunks_mut(width).enumerate().for_each(|(row, out)| {
        let line = &rgb[row * width * 3..(row + 1) * width * 3];
        for (x, o) in out.iter_mut().enumerate() {
            let p = &line[x * 3..x * 3 + 3];
            let l = luma(f32::from(p[0]), f32::from(p[1]), f32::from(p[2])) / 255.0;
            *o = (16.0 + 219.0 * l).round() as u8;
        }
    });
    let mut u = vec![0u8; cw * ch];
    let mut v = vec![0u8; cw * ch];
    u.par_chunks_mut(cw).zip(v.par_chunks_mut(cw)).enumerate().for_each(|(row, (us, vs))| {
        for (x, (uo, vo)) in us.iter_mut().zip(vs.iter_mut()).enumerate() {
            let mut sum = [0.0f32; 3];
            let mut n = 0.0;
            for dy in 0..2 {
                for dx in 0..2 {
                    let (px, py) = ((2 * x + dx).min(width - 1), (2 * row + dy).min(height - 1));
                    let p = &rgb[(py * width + px) * 3..(py * width + px) * 3 + 3];
                    for c in 0..3 {
                        sum[c] += f32::from(p[c]);
                    }
                    n += 1.0;
                }
            }
            let [r, g, b] = sum.map(|s| s / n / 255.0);
            let l = luma(r, g, b);
            let cb = (b - l) / (2.0 * (1.0 - KB));
            let cr = (r - l) / (2.0 * (1.0 - KR));
            *uo = (128.0 + 224.0 * cb).round().clamp(0.0, 255.0) as u8;
            *vo = (128.0 + 224.0 * cr).round().clamp(0.0, 255.0) as u8;
        }
    });
    (y, u, v)
}

/// An MP4 file of one AV1 track, written as samples come: the media data
/// first, the index (`moov`) at the end.
pub struct Mp4Writer<W: Write + Seek> {
    out: W,
    width: u32,
    height: u32,
    fps: u32,
    /// The `av1C` record: the codec configuration and sequence header.
    av1c: Vec<u8>,
    /// Where the `mdat` box starts.
    mdat_at: u64,
    sizes: Vec<u32>,
    /// Numbers (from 1) of the samples that are key frames.
    keys: Vec<u32>,
    written: u64,
}

impl<W: Write + Seek> Mp4Writer<W> {
    pub fn new(mut out: W, width: u32, height: u32, fps: u32, av1c: Vec<u8>) -> io::Result<Self> {
        let mut ftyp = Vec::new();
        mp4_box(&mut ftyp, b"ftyp", |b| {
            b.extend_from_slice(b"isom");
            b.extend_from_slice(&0x200u32.to_be_bytes());
            for brand in [b"isom", b"iso6", b"av01", b"mp41"] {
                b.extend_from_slice(brand);
            }
        });
        out.write_all(&ftyp)?;
        let mdat_at = ftyp.len() as u64;
        // A 64-bit size, filled in at the end.
        out.write_all(&1u32.to_be_bytes())?;
        out.write_all(b"mdat")?;
        out.write_all(&0u64.to_be_bytes())?;
        Ok(Self {
            out,
            width,
            height,
            fps,
            av1c,
            mdat_at,
            sizes: Vec::new(),
            keys: Vec::new(),
            written: 0,
        })
    }

    pub fn samples(&self) -> usize {
        self.sizes.len()
    }

    pub fn add(&mut self, sample: &[u8], key: bool) -> io::Result<()> {
        let size = u32::try_from(sample.len())
            .map_err(|_| io::Error::other("a video frame over 4 GiB"))?;
        self.out.write_all(sample)?;
        self.sizes.push(size);
        if key || self.sizes.len() == 1 {
            self.keys.push(self.sizes.len() as u32);
        }
        self.written += u64::from(size);
        Ok(())
    }

    /// Writes the index and closes the media data; returns the file's size.
    pub fn finish(mut self) -> io::Result<u64> {
        if self.sizes.is_empty() {
            return Err(io::Error::other("the video has no frames"));
        }
        let data_at = self.mdat_at + 16;
        let end = data_at + self.written;
        self.out.seek(SeekFrom::Start(self.mdat_at + 8))?;
        self.out.write_all(&(end - self.mdat_at).to_be_bytes())?;
        self.out.seek(SeekFrom::Start(end))?;
        let moov = self.moov(data_at);
        self.out.write_all(&moov)?;
        self.out.flush()?;
        Ok(end + moov.len() as u64)
    }

    fn moov(&self, data_at: u64) -> Vec<u8> {
        const MOVIE_SCALE: u32 = 1000;
        let count = self.sizes.len() as u32;
        let media_scale = self.fps * 1000;
        let media_duration = u64::from(count) * 1000;
        let movie_duration = u64::from(count) * u64::from(MOVIE_SCALE) / u64::from(self.fps);
        let as_u32 = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
        let matrix = |b: &mut Vec<u8>| {
            for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
                b.extend_from_slice(&v.to_be_bytes());
            }
        };
        let mut moov = Vec::new();
        mp4_box(&mut moov, b"moov", |moov| {
            mp4_full_box(moov, b"mvhd", 0, 0, |b| {
                put32(b, &[0, 0, MOVIE_SCALE, as_u32(movie_duration), 0x0001_0000]);
                b.extend_from_slice(&0x0100u16.to_be_bytes());
                b.extend_from_slice(&[0; 10]);
                matrix(b);
                b.extend_from_slice(&[0; 24]);
                put32(b, &[2]);
            });
            mp4_box(moov, b"trak", |trak| {
                mp4_full_box(trak, b"tkhd", 0, 3, |b| {
                    put32(b, &[0, 0, 1, 0, as_u32(movie_duration), 0, 0]);
                    // Layer, alternate group, volume, reserved.
                    b.extend_from_slice(&[0; 8]);
                    matrix(b);
                    put32(b, &[self.width << 16, self.height << 16]);
                });
                mp4_box(trak, b"mdia", |mdia| {
                    mp4_full_box(mdia, b"mdhd", 0, 0, |b| {
                        put32(b, &[0, 0, media_scale, as_u32(media_duration)]);
                        // Language "und", pre-defined.
                        b.extend_from_slice(&[0x55, 0xc4, 0, 0]);
                    });
                    mp4_full_box(mdia, b"hdlr", 0, 0, |b| {
                        put32(b, &[0]);
                        b.extend_from_slice(b"vide");
                        b.extend_from_slice(&[0; 12]);
                        b.extend_from_slice(b"MERGEN3D video\0");
                    });
                    mp4_box(mdia, b"minf", |minf| {
                        mp4_full_box(minf, b"vmhd", 0, 1, |b| b.extend_from_slice(&[0; 8]));
                        mp4_box(minf, b"dinf", |dinf| {
                            mp4_full_box(dinf, b"dref", 0, 0, |b| {
                                put32(b, &[1]);
                                mp4_full_box(b, b"url ", 0, 1, |_| {});
                            });
                        });
                        mp4_box(minf, b"stbl", |stbl| self.sample_table(stbl, data_at));
                    });
                });
            });
        });
        moov
    }

    fn sample_table(&self, stbl: &mut Vec<u8>, data_at: u64) {
        let count = self.sizes.len() as u32;
        mp4_full_box(stbl, b"stsd", 0, 0, |b| {
            put32(b, &[1]);
            mp4_box(b, b"av01", |e| {
                // Reserved, data reference index.
                e.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
                e.extend_from_slice(&[0; 16]);
                e.extend_from_slice(&(self.width as u16).to_be_bytes());
                e.extend_from_slice(&(self.height as u16).to_be_bytes());
                // 72 dpi, reserved, one frame per sample.
                put32(e, &[0x0048_0000, 0x0048_0000, 0]);
                e.extend_from_slice(&1u16.to_be_bytes());
                let mut name = [0u8; 32];
                let text = b"AOM Coding";
                name[0] = text.len() as u8;
                name[1..=text.len()].copy_from_slice(text);
                e.extend_from_slice(&name);
                e.extend_from_slice(&0x0018u16.to_be_bytes());
                e.extend_from_slice(&(-1i16).to_be_bytes());
                mp4_box(e, b"av1C", |c| c.extend_from_slice(&self.av1c));
                // BT.709, limited range.
                mp4_box(e, b"colr", |c| {
                    c.extend_from_slice(b"nclx");
                    for v in [1u16, 1, 1] {
                        c.extend_from_slice(&v.to_be_bytes());
                    }
                    c.push(0);
                });
            });
        });
        mp4_full_box(stbl, b"stts", 0, 0, |b| put32(b, &[1, count, 1000]));
        if self.keys.len() < self.sizes.len() {
            mp4_full_box(stbl, b"stss", 0, 0, |b| {
                put32(b, &[self.keys.len() as u32]);
                put32(b, &self.keys);
            });
        }
        mp4_full_box(stbl, b"stsc", 0, 0, |b| put32(b, &[1, 1, count, 1]));
        mp4_full_box(stbl, b"stsz", 0, 0, |b| {
            put32(b, &[0, count]);
            put32(b, &self.sizes);
        });
        match u32::try_from(data_at) {
            Ok(offset) => mp4_full_box(stbl, b"stco", 0, 0, |b| put32(b, &[1, offset])),
            Err(_) => mp4_full_box(stbl, b"co64", 0, 0, |b| {
                put32(b, &[1]);
                b.extend_from_slice(&data_at.to_be_bytes());
            }),
        }
    }
}

fn put32(out: &mut Vec<u8>, values: &[u32]) {
    for v in values {
        out.extend_from_slice(&v.to_be_bytes());
    }
}

/// An MP4 box: its size, type and what `body` writes.
fn mp4_box(out: &mut Vec<u8>, kind: &[u8; 4], body: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(kind);
    body(out);
    let size = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

/// An MP4 box with a version and flags.
fn mp4_full_box(
    out: &mut Vec<u8>,
    kind: &[u8; 4],
    version: u8,
    flags: u32,
    body: impl FnOnce(&mut Vec<u8>),
) {
    mp4_box(out, kind, |b| {
        b.extend_from_slice(&((u32::from(version) << 24) | flags).to_be_bytes());
        body(b);
    });
}

/// ffmpeg on the system's path, looked for once.
pub fn ffmpeg() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
            let paths = std::env::var_os("PATH")?;
            std::env::split_paths(&paths).map(|dir| dir.join(name)).find(|p| p.is_file())
        })
        .as_deref()
}

struct Ffmpeg {
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    errors: Option<JoinHandle<String>>,
    path: PathBuf,
    frames: usize,
}

impl Ffmpeg {
    fn new(path: &Path, options: &EncodeOptions) -> Result<Self> {
        let program = ffmpeg().context("H.264 needs ffmpeg, which is not on this system's path")?;
        let size = format!("{}x{}", options.width, options.height);
        let mut child = Command::new(program)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo"])
            .args(["-pix_fmt", "rgb24", "-s", &size, "-framerate", &options.fps.to_string()])
            .args(["-i", "-", "-vf", "scale=out_color_matrix=bt709:out_range=tv"])
            .args(["-c:v", "libx264", "-preset", "medium"])
            .args(["-crf", &h264_crf(options.quality).to_string(), "-pix_fmt", "yuv420p"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            .args(["-movflags", "+faststart"])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("could not start {}", program.display()))?;
        let stdin = child.stdin.take().map(BufWriter::new);
        let mut stderr = child.stderr.take();
        // Its messages are read meanwhile, so a full pipe cannot stall it.
        let errors =
            std::thread::Builder::new().name("mergen3d-ffmpeg".into()).spawn(move || {
                let mut text = String::new();
                if let Some(stderr) = &mut stderr {
                    let _ = stderr.read_to_string(&mut text);
                }
                text
            })?;
        Ok(Self { child, stdin, errors: Some(errors), path: path.to_owned(), frames: 0 })
    }

    fn messages(&mut self) -> String {
        let text = self.errors.take().and_then(|t| t.join().ok()).unwrap_or_default();
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        lines[lines.len().saturating_sub(4)..].join("; ")
    }
}

impl Encoder for Ffmpeg {
    fn add(&mut self, rgb: Vec<u8>) -> Result<()> {
        let stdin = self.stdin.as_mut().context("ffmpeg's input is closed")?;
        if let Err(error) = stdin.write_all(&rgb) {
            self.stdin = None;
            let _ = self.child.wait();
            bail!("ffmpeg stopped ({error}): {}", self.messages());
        }
        self.frames += 1;
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<Written> {
        if let Some(mut stdin) = self.stdin.take() {
            stdin.flush()?;
        }
        let status = self.child.wait()?;
        let messages = self.messages();
        ensure!(status.success(), "ffmpeg failed ({status}): {messages}");
        let bytes = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        Ok(Written { frames: self.frames, bytes })
    }
}

/// Frames encoded at once, in parallel.
fn batch() -> usize {
    rayon::current_num_threads().clamp(2, 16)
}

struct Gif {
    encoder: gif::Encoder<BufWriter<File>>,
    width: u16,
    height: u16,
    fps: u32,
    speed: i32,
    pending: Vec<Vec<u8>>,
    frames: usize,
}

impl Gif {
    fn new(path: &Path, options: &EncodeOptions) -> Result<Self> {
        let file =
            File::create(path).with_context(|| format!("could not create {}", path.display()))?;
        let (width, height) = (options.width as u16, options.height as u16);
        let mut encoder = gif::Encoder::new(BufWriter::new(file), width, height, &[])?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        Ok(Self {
            encoder,
            width,
            height,
            fps: options.fps,
            speed: gif_speed(options.quality),
            pending: Vec::new(),
            frames: 0,
        })
    }

    /// Delay of frame `k` in hundredths of a second, rounded so the total
    /// keeps time.
    fn delay(&self, k: usize) -> u16 {
        let at = |k: usize| (k as f64 * 100.0 / f64::from(self.fps)).round() as u64;
        (at(k + 1) - at(k)).clamp(2, u64::from(u16::MAX)) as u16
    }

    fn flush(&mut self) -> Result<()> {
        let (width, height, speed) = (self.width, self.height, self.speed);
        let frames: Vec<gif::Frame<'static>> = std::mem::take(&mut self.pending)
            .into_par_iter()
            .map(|rgb| gif::Frame::from_rgb_speed(width, height, &rgb, speed))
            .collect();
        for mut frame in frames {
            frame.delay = self.delay(self.frames);
            self.encoder.write_frame(&frame)?;
            self.frames += 1;
        }
        Ok(())
    }
}

impl Encoder for Gif {
    fn add(&mut self, rgb: Vec<u8>) -> Result<()> {
        self.pending.push(rgb);
        if self.pending.len() >= batch() {
            self.flush()?;
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<Written> {
        self.flush()?;
        ensure!(self.frames > 0, "the video has no frames");
        let mut file = self.encoder.into_inner()?;
        file.flush()?;
        let bytes = file.get_ref().metadata().map(|m| m.len()).unwrap_or(0);
        Ok(Written { frames: self.frames, bytes })
    }
}

/// `frames.png` → `frames_00001.png`, `frames_00002.png`, ….
pub fn sequence_path(path: &Path, number: usize) -> PathBuf {
    let stem = path.file_stem().map_or_else(|| "frame".into(), |s| s.to_string_lossy());
    path.with_file_name(format!("{stem}_{number:05}.png"))
}

struct PngSequence {
    path: PathBuf,
    width: u32,
    height: u32,
    pending: Vec<Vec<u8>>,
    frames: usize,
    bytes: u64,
}

impl PngSequence {
    fn new(path: &Path, options: &EncodeOptions) -> Self {
        Self {
            path: path.to_owned(),
            width: options.width,
            height: options.height,
            pending: Vec::new(),
            frames: 0,
            bytes: 0,
        }
    }

    fn flush(&mut self) -> Result<()> {
        let first = self.frames + 1;
        let (width, height) = (self.width, self.height);
        let pending = std::mem::take(&mut self.pending);
        let count = pending.len();
        let sizes = pending
            .into_par_iter()
            .enumerate()
            .map(|(i, rgb)| {
                let path = sequence_path(&self.path, first + i);
                write_png(&path, &rgb, width, height)
                    .with_context(|| format!("could not write {}", path.display()))
            })
            .collect::<Result<Vec<u64>>>()?;
        self.frames += count;
        self.bytes += sizes.iter().sum::<u64>();
        Ok(())
    }
}

fn write_png(path: &Path, rgb: &[u8], width: u32, height: u32) -> Result<u64> {
    let mut out = BufWriter::new(File::create(path)?);
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgb)?;
    writer.finish()?;
    out.flush()?;
    Ok(out.get_ref().metadata().map(|m| m.len()).unwrap_or(0))
}

impl Encoder for PngSequence {
    fn add(&mut self, rgb: Vec<u8>) -> Result<()> {
        self.pending.push(rgb);
        if self.pending.len() >= batch() {
            self.flush()?;
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<Written> {
        self.flush()?;
        ensure!(self.frames > 0, "the video has no frames");
        Ok(Written { frames: self.frames, bytes: self.bytes })
    }
}

/// Writes `text` into the bottom left corner of an RGB frame, in egui's
/// Hack font, sized to the frame's height, on a backing that keeps it
/// readable over atoms.
pub fn draw_label(rgb: &mut [u8], width: u32, height: u32, text: &str, color: [u8; 3]) {
    let Ok(font) = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR) else { return };
    let (width, height) = (width as usize, height as usize);
    let size = (height as f32 / 30.0).max(12.0);
    let scale = PxScale::from(size);
    let scaled = font.as_scaled(scale);
    let margin = size * 0.7;
    let text_width: f32 = text.chars().map(|c| scaled.h_advance(font.glyph_id(c))).sum();
    let baseline = height as f32 - margin - scaled.descent().abs();
    // A backing of the opposite lightness, half covering.
    let light = u32::from(color[0]) + u32::from(color[1]) + u32::from(color[2]) > 384;
    let backing = if light { [0u8; 3] } else { [255u8; 3] };
    let pad = size * 0.35;
    let x0 = (margin - pad).max(0.0) as usize;
    let x1 = ((margin + text_width + pad) as usize).min(width);
    let y0 = (baseline - scaled.ascent() - pad).max(0.0) as usize;
    let y1 = ((baseline + scaled.descent().abs() + pad) as usize).min(height);
    let blend = |rgb: &mut [u8], x: usize, y: usize, c: [u8; 3], alpha: f32| {
        let at = (y * width + x) * 3;
        for k in 0..3 {
            let old = f32::from(rgb[at + k]);
            rgb[at + k] = (old + (f32::from(c[k]) - old) * alpha).round() as u8;
        }
    };
    for y in y0..y1 {
        for x in x0..x1 {
            blend(rgb, x, y, backing, 0.45);
        }
    }
    let mut x = margin;
    for c in text.chars() {
        let id = font.glyph_id(c);
        let glyph = id.with_scale_and_position(scale, point(x, baseline));
        if let Some(outline) = font.outline_glyph(glyph) {
            let bounds = outline.px_bounds();
            let (left, top) = (bounds.min.x.floor() as i64, bounds.min.y.floor() as i64);
            outline.draw(|gx, gy, coverage| {
                let (px, py) = (left + i64::from(gx), top + i64::from(gy));
                if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                    blend(rgb, px as usize, py as usize, color, coverage.clamp(0.0, 1.0));
                }
            });
        }
        x += scaled.h_advance(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame: a gradient with a square that moves with `k`.
    fn frame(width: u32, height: u32, k: usize) -> Vec<u8> {
        let (w, h) = (width as usize, height as usize);
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let at = (y * w + x) * 3;
                let inside = (x + w - (k * 3) % w) % w < w / 4 && y > h / 3 && y < 2 * h / 3;
                rgb[at] = (x * 255 / w) as u8;
                rgb[at + 1] = (y * 255 / h) as u8;
                rgb[at + 2] = if inside { 255 } else { 40 };
            }
        }
        rgb
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mergen3d-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// The boxes of an MP4 file, as (path, start, size), parents before
    /// children.
    fn boxes(bytes: &[u8]) -> Vec<(String, usize, usize)> {
        fn walk(
            bytes: &[u8],
            from: usize,
            to: usize,
            path: &str,
            out: &mut Vec<(String, usize, usize)>,
        ) {
            let containers = ["moov", "trak", "mdia", "minf", "stbl", "dinf"];
            let mut at = from;
            while at + 8 <= to {
                let mut size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
                let kind = String::from_utf8_lossy(&bytes[at + 4..at + 8]).into_owned();
                let mut header = 8;
                if size == 1 {
                    size = u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()) as usize;
                    header = 16;
                }
                assert!(
                    size >= header && at + size <= to,
                    "box {kind} at {at} runs past its parent"
                );
                let name = format!("{path}/{kind}");
                out.push((name.clone(), at, size));
                if containers.contains(&kind.as_str()) {
                    walk(bytes, at + header, at + size, &name, out);
                }
                at += size;
            }
            assert_eq!(at, to, "boxes under {path} do not fill it");
        }
        let mut out = Vec::new();
        walk(bytes, 0, bytes.len(), "", &mut out);
        out
    }

    fn find<'a>(all: &'a [(String, usize, usize)], path: &str) -> &'a (String, usize, usize) {
        all.iter().find(|b| b.0 == path).unwrap_or_else(|| panic!("no {path}"))
    }

    fn be32(bytes: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn av1_mp4_holds_every_frame() {
        let path = scratch("moving.mp4");
        let options =
            EncodeOptions { format: VideoFormat::Av1, width: 96, height: 64, fps: 24, quality: 70 };
        let mut writer = VideoWriter::start(path.clone(), options).unwrap();
        for k in 0..30 {
            writer.send(frame(96, 64, k)).unwrap();
        }
        let written = writer.finish().unwrap();
        assert_eq!(written.frames, 30);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(written.bytes, bytes.len() as u64);
        let all = boxes(&bytes);
        let names: Vec<&str> = all.iter().map(|b| b.0.as_str()).collect();
        for wanted in ["/ftyp", "/mdat", "/moov/mvhd", "/moov/trak/tkhd", "/moov/trak/mdia/mdhd"] {
            assert!(names.contains(&wanted), "{wanted} missing from {names:?}");
        }
        // Sample sizes add up to the media data, which starts where stco says.
        let stsz = find(&all, "/moov/trak/mdia/minf/stbl/stsz");
        assert_eq!(be32(&bytes, stsz.1 + 16), 30);
        let total: u64 = (0..30).map(|i| u64::from(be32(&bytes, stsz.1 + 20 + 4 * i))).sum();
        let mdat = find(&all, "/mdat");
        assert_eq!(mdat.2 as u64, total + 16);
        let stco = find(&all, "/moov/trak/mdia/minf/stbl/stco");
        assert_eq!(be32(&bytes, stco.1 + 16) as usize, mdat.1 + 16);
        // The sample entry carries the AV1 configuration record.
        let stsd = find(&all, "/moov/trak/mdia/minf/stbl/stsd");
        let entry = &bytes[stsd.1..stsd.1 + stsd.2];
        let at = entry.windows(4).position(|w| w == b"av1C").expect("an av1C box");
        assert_eq!(entry[at + 4], 0x81, "av1C marker and version");
        // Samples start with an OBU that is not a temporal delimiter.
        let first = bytes[mdat.1 + 16];
        assert_ne!((first >> 3) & 0x0f, 2);
        // 1.25 s at 24 fps.
        let mvhd = find(&all, "/moov/mvhd");
        assert_eq!(be32(&bytes, mvhd.1 + 24), 1250);
    }

    #[test]
    fn temporal_delimiters_are_left_out() {
        // A temporal delimiter (type 2, size 0), then a frame OBU (type 6).
        let data = [0x12, 0x00, 0x32, 0x03, 1, 2, 3];
        assert_eq!(without_temporal_delimiters(&data).as_ref(), &[0x32, 0x03, 1, 2, 3]);
        let kept = [0x32, 0x01, 9];
        assert!(matches!(without_temporal_delimiters(&kept), Cow::Borrowed(_)));
        assert_eq!(leb128(&[0xe5, 0x8e, 0x26]), Some((624_485, 3)));
    }

    #[test]
    fn white_and_black_map_to_video_levels() {
        let rgb = [255u8, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0];
        let (y, u, v) = rgb_to_yuv420(&rgb, 2, 2);
        assert_eq!(y, vec![235, 235, 16, 16]);
        assert_eq!((u[0], v[0]), (128, 128));
        let red = [255u8, 0, 0].repeat(4);
        let (y, _, v) = rgb_to_yuv420(&red, 2, 2);
        assert_eq!(y[0], (16.0f32 + 219.0 * 0.2126).round() as u8);
        assert_eq!(v[0], 240);
    }

    #[test]
    fn gif_keeps_time_and_loops() {
        let path = scratch("moving.gif");
        let options =
            EncodeOptions { format: VideoFormat::Gif, width: 40, height: 30, fps: 30, quality: 70 };
        let mut writer = VideoWriter::start(path.clone(), options).unwrap();
        for k in 0..9 {
            writer.send(frame(40, 30, k)).unwrap();
        }
        assert_eq!(writer.finish().unwrap().frames, 9);
        let mut decoder = gif::DecodeOptions::new().read_info(File::open(&path).unwrap()).unwrap();
        assert_eq!((decoder.width(), decoder.height()), (40, 30));
        let mut delays = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            delays.push(frame.delay);
        }
        assert_eq!(delays.len(), 9);
        // 9 frames at 30 fps: 0.30 s.
        assert_eq!(delays.iter().map(|&d| u32::from(d)).sum::<u32>(), 30);
        assert!(delays.iter().all(|&d| d == 3 || d == 4));
    }

    #[test]
    fn png_sequence_is_numbered() {
        let path = scratch("seq.png");
        let options =
            EncodeOptions { format: VideoFormat::Png, width: 20, height: 10, fps: 10, quality: 50 };
        let mut writer = VideoWriter::start(path.clone(), options).unwrap();
        for k in 0..3 {
            writer.send(frame(20, 10, k)).unwrap();
        }
        assert_eq!(writer.finish().unwrap().frames, 3);
        for n in 1..=3 {
            let file = sequence_path(&path, n);
            assert!(file.ends_with(format!("seq_{n:05}.png")));
            let decoder = png::Decoder::new(io::BufReader::new(File::open(&file).unwrap()));
            let info = decoder.read_info().unwrap();
            assert_eq!((info.info().width, info.info().height), (20, 10));
        }
    }

    #[test]
    fn options_are_checked() {
        let good = EncodeOptions {
            format: VideoFormat::Av1,
            width: 1920,
            height: 1080,
            fps: 30,
            quality: 70,
        };
        assert!(good.check().is_ok());
        assert!(EncodeOptions { width: 1921, ..good }.check().is_err());
        assert!(EncodeOptions { format: VideoFormat::Gif, width: 1921, ..good }.check().is_ok());
        assert!(EncodeOptions { format: VideoFormat::Gif, fps: 60, ..good }.check().is_err());
        assert!(EncodeOptions { width: MAX_SIDE + 2, ..good }.check().is_err());
        assert_eq!(VideoFormat::from_path(Path::new("a/run.MP4")), Some(VideoFormat::Av1));
        assert_eq!(VideoFormat::from_path(Path::new("run.txt")), None);
        assert!(av1_quantizer(0) > av1_quantizer(100));
        assert!(h264_crf(0) > h264_crf(100));
        assert!(gif_speed(0) > gif_speed(100));
    }

    #[test]
    fn videos_take_the_frames_asked_for() {
        let settings = VideoSettings { first: 2, last: 4, ..VideoSettings::default() };
        let keys = |s: &VideoSettings, frames, between| -> Vec<(usize, u32)> {
            s.places(frames, between).iter().map(|k| (k.frame, k.step)).collect()
        };
        assert_eq!(keys(&settings, 10, 0), [(1, 0), (2, 0), (3, 0)]);
        // Steps between frames, but none after the last.
        assert_eq!(keys(&settings, 10, 1), [(1, 0), (1, 1), (2, 0), (2, 1), (3, 0)]);
        // Every second frame: no steps between.
        let every = VideoSettings { every: 2, ..VideoSettings::default() };
        assert_eq!(keys(&every, 5, 3), [(0, 0), (2, 0), (4, 0)]);
        // The last frame past the end is the end; a single frame is one.
        assert_eq!(VideoSettings::default().places(3, 0).len(), 3);
        let one = VideoSettings { first: 9, last: 9, ..VideoSettings::default() };
        assert_eq!(keys(&one, 4, 0), [(3, 0)]);
        assert!(VideoSettings::default().places(0, 0).is_empty());
        let odd = VideoSettings { width: 1281, height: 721, fps: 200, ..VideoSettings::default() };
        let fitted = odd.fitted();
        assert_eq!((fitted.width, fitted.height, fitted.fps), (1280, 720, 120));
        let gif = VideoSettings { format: VideoFormat::Gif, ..odd }.fitted();
        assert_eq!((gif.width, gif.fps), (1281, GIF_MAX_FPS));
    }

    #[test]
    fn labels_draw_in_the_corner() {
        let (w, h) = (200u32, 100u32);
        let mut rgb = vec![30u8; (w * h * 3) as usize];
        draw_label(&mut rgb, w, h, "12.5 ps", [255, 255, 255]);
        let changed = |x0: u32, x1: u32, y0: u32, y1: u32| {
            (y0..y1).any(|y| (x0..x1).any(|x| rgb[((y * w + x) * 3) as usize] != 30))
        };
        assert!(changed(0, 100, 60, 100), "the bottom left has the label");
        assert!(!changed(120, 200, 0, 50), "the top right is untouched");
    }
}
