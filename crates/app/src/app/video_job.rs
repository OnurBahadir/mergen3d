//! A video being made: the timeline's frames shown one after another, each
//! rendered as an exported image is (accumulated to full quality), then
//! handed to the encoder on its own thread. Saving a trajectory's frames
//! to a file runs here too.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Instant;

use anyhow::{Context as _, Result, anyhow, bail};
use mergen3d_render::{OrbitCamera, Picked, ViewportTarget};

use super::{EXPORT_SLICE, Running};
use crate::animation::CameraTrack;
use crate::export::{ExportJob, ExportOptions, ImageFormat, Progress};
use crate::playback::{self, FrameKey};
use crate::ui::VideoProgress;
use crate::ui::timeline::{energy_text, fs_text, place_text};
use crate::video::{VideoFormat, VideoSettings, VideoWriter, Written, draw_label};

pub(super) struct VideoJob {
    path: PathBuf,
    settings: VideoSettings,
    /// What each frame of the video shows: a trajectory's frame (or a step
    /// after it), or a camera animation's frame.
    places: Vec<FrameKey>,
    camera_only: bool,
    /// Steps drawn between a trajectory's frames.
    between: u32,
    /// The next frame of the video.
    next: usize,
    stage: Stage,
    writer: Option<VideoWriter>,
    /// A frame made while the encoder's queue was full.
    held: Option<Vec<u8>>,
    track: CameraTrack,
    /// The view when the video started, and the place it was seen at.
    start: (OrbitCamera, f64),
    length: f64,
    target: Option<ViewportTarget>,
    started: Instant,
    /// The frame shown before, shown again afterwards.
    shown: FrameKey,
    label: Option<String>,
    stopped: bool,
}

enum Stage {
    /// Waiting for the frame to be shown (asked for it once).
    Seek {
        asked: bool,
    },
    Render(Box<ExportJob>),
    /// The encoder finishes the file on a thread of its own.
    Finish(mpsc::Receiver<Result<Written>>),
}

/// A trajectory being saved: frames written, and the outcome.
pub(super) struct TrajectorySaving {
    path: PathBuf,
    total: usize,
    done: Arc<AtomicUsize>,
    result: mpsc::Receiver<Result<usize>>,
}

impl VideoJob {
    fn place(&self, key: FrameKey) -> f64 {
        if self.camera_only {
            key.frame as f64
        } else {
            key.frame as f64 + f64::from(key.step) / f64::from(self.between + 1)
        }
    }

    fn progress(&self) -> VideoProgress {
        VideoProgress {
            done: self.next,
            total: self.places.len(),
            seconds: self.started.elapsed().as_secs_f64(),
            file: self.path.file_name().map_or_else(String::new, |n| {
                let name = n.to_string_lossy();
                if self.settings.format == VideoFormat::Png {
                    format!("{}_00001.png, …", name.trim_end_matches(".png"))
                } else {
                    name.into_owned()
                }
            }),
            finishing: matches!(self.stage, Stage::Finish(_)),
        }
    }

    /// Hands the writer to a thread that finishes the file.
    fn finish(&mut self) {
        let Some(writer) = self.writer.take() else { return };
        let (sender, receiver) = mpsc::channel();
        let spawned =
            std::thread::Builder::new().name("mergen3d-video-end".into()).spawn(move || {
                let _ = sender.send(writer.finish());
            });
        if let Err(error) = spawned {
            tracing::error!("could not start a worker thread: {error}");
        }
        self.stage = Stage::Finish(receiver);
    }
}

impl Running {
    /// Asks where to write the video the Export Video window describes,
    /// then starts making it.
    pub(super) fn start_video(&mut self) {
        if let Some(why) = self.documents_locked() {
            self.ui.status.message = format!("Busy: {why}");
            return;
        }
        if self.ui.edit.active {
            self.ui.status.message = "Leave edit mode to make a video".into();
            return;
        }
        let Some(timeline) = &self.ui.timeline else { return };
        let camera_only = timeline.camera_only;
        let shown = timeline.shown;
        let at = timeline.place();
        let length = timeline.frames.max(1) as f64;
        let settings = self.ui.video.fitted();
        let between = self.playback.as_ref().map_or(0, playback::Playback::between);
        let places: Vec<FrameKey> = if camera_only {
            (0..timeline.frames).map(FrameKey::frame).collect()
        } else {
            settings.places(timeline.frames, between)
        };
        if places.is_empty() {
            return;
        }
        let format = settings.format;
        let mut dialog = rfd::FileDialog::new()
            .set_title("Export video")
            .set_file_name(format!("{}.{}", self.file_stem(), format.extension()))
            .add_filter(format.name(), &[format.extension()]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else { return };
        let writer = match VideoWriter::start(path.clone(), settings.encode_options()) {
            Ok(writer) => writer,
            Err(error) => {
                self.fail_dialog("Could not start the video", &format!("{error:#}"));
                return;
            }
        };
        if let Some(playback) = &mut self.playback {
            playback.pause();
        }
        if let Some(clock) = &mut self.ui.camera_clock {
            clock.pause();
        }
        tracing::info!(
            "making a video of {} frames, {} × {} at {} fps ({}), to {}",
            places.len(),
            settings.width,
            settings.height,
            settings.fps,
            format.name(),
            path.display()
        );
        self.renderer.set_hovered(Picked::Nothing);
        if !settings.marks {
            self.renderer.set_selection(&[]);
        }
        let job = VideoJob {
            path,
            settings,
            places,
            camera_only,
            between,
            next: 0,
            stage: Stage::Seek { asked: false },
            writer: Some(writer),
            held: None,
            track: self.ui.camera_track.clone(),
            start: (self.ui.camera, at),
            length,
            target: None,
            started: Instant::now(),
            shown,
            label: None,
            stopped: false,
        };
        self.ui.video_progress = Some(job.progress());
        self.video = Some(job);
        self.window.request_redraw();
    }

    /// Makes the video for a slice of time.
    pub(super) fn step_video(&mut self) {
        if self.video.is_none() {
            return;
        }
        match self.advance_video() {
            Ok(Some(result)) => self.end_video(result),
            Ok(None) => {
                if let Some(job) = &self.video {
                    self.ui.video_progress = Some(job.progress());
                }
            }
            Err(error) => {
                if let Some(job) = &mut self.video {
                    job.stopped = true;
                }
                self.end_video(Err(error));
            }
        }
    }

    /// Shows, renders and hands on frames until the slice is spent; the
    /// outcome once the file is finished.
    fn advance_video(&mut self) -> Result<Option<Result<Written>>> {
        let slice = Instant::now();
        let Some(job) = &mut self.video else { return Ok(None) };
        if let Stage::Finish(receiver) = &job.stage {
            return match receiver.try_recv() {
                Ok(result) => Ok(Some(result)),
                Err(mpsc::TryRecvError::Empty) => Ok(None),
                Err(mpsc::TryRecvError::Disconnected) => Err(anyhow!("the encoder stopped")),
            };
        }
        if let Some(frame) = job.held.take() {
            let writer = job.writer.as_mut().context("the encoder is gone")?;
            if let Some(frame) = writer.offer(frame)? {
                job.held = Some(frame);
                return Ok(None);
            }
        }
        loop {
            match &mut job.stage {
                Stage::Finish(_) => return Ok(None),
                Stage::Seek { asked } => {
                    let Some(&key) = job.places.get(job.next) else {
                        job.finish();
                        return Ok(None);
                    };
                    let mut label = None;
                    if !job.camera_only {
                        let playback =
                            self.playback.as_mut().context("the trajectory was closed")?;
                        if !playback.showing(key) {
                            if !*asked {
                                playback.seek_key(key);
                                *asked = true;
                                return Ok(None);
                            }
                            if playback.seeking() {
                                return Ok(None);
                            }
                            let why = playback.error.clone().unwrap_or_else(|| "not shown".into());
                            bail!("frame {} could not be shown: {why}", key.frame + 1);
                        }
                        if job.settings.time_label {
                            let mut parts = vec![format!("frame {}", place_text(job.place(key)))];
                            parts.extend(playback.time_fs().map(fs_text));
                            parts.extend(playback.shown_stamp.step.map(|s| format!("step {s}")));
                            parts.extend(playback.shown_stamp.energy.map(energy_text));
                            label = Some(parts.join(" · "));
                        }
                    }
                    job.label = label;
                    let at = job.place(key);
                    let camera = if job.track.animates() {
                        job.track.view_at(at, (&job.start.0, job.start.1), job.length)
                    } else {
                        job.start.0
                    };
                    if !job.settings.marks {
                        // Showing a frame put the selection back.
                        self.renderer.set_selection(&[]);
                    }
                    let options = ExportOptions {
                        width: job.settings.width,
                        height: job.settings.height,
                        format: ImageFormat::Png8,
                        transparent: false,
                        dpi: 72.0,
                        marks: job.settings.marks,
                    };
                    let height = self.viewport.size().1;
                    let settings = self.ui.render_settings();
                    let frame = ExportJob::video_frame(
                        options,
                        &camera,
                        settings,
                        height,
                        job.target.take(),
                    )?;
                    job.stage = Stage::Render(Box::new(frame));
                }
                Stage::Render(frame) => {
                    while let Progress::Working(_) =
                        frame.step(&self.device, &self.queue, &mut self.renderer, None)
                    {
                        if slice.elapsed() > EXPORT_SLICE {
                            return Ok(None);
                        }
                    }
                    frame.restore(&mut self.renderer);
                    let Stage::Render(frame) =
                        std::mem::replace(&mut job.stage, Stage::Seek { asked: false })
                    else {
                        unreachable!()
                    };
                    let (image, target) = frame.into_parts();
                    job.target = target;
                    let mut rgb = image.rgb8();
                    if let Some(label) = &job.label {
                        let light =
                            self.ui.background.iter().map(|&c| u32::from(c)).sum::<u32>() > 384;
                        let color = if light { [20; 3] } else { [240; 3] };
                        draw_label(&mut rgb, image.width, image.height, label, color);
                    }
                    job.next += 1;
                    let writer = job.writer.as_mut().context("the encoder is gone")?;
                    if let Some(frame) = writer.offer(rgb)? {
                        job.held = Some(frame);
                        return Ok(None);
                    }
                    if slice.elapsed() > EXPORT_SLICE {
                        return Ok(None);
                    }
                }
            }
        }
    }

    /// Stops making the video; the frames so far are kept in the file.
    pub(super) fn cancel_video(&mut self) {
        let Some(job) = &mut self.video else { return };
        if matches!(job.stage, Stage::Finish(_)) {
            return;
        }
        if let Stage::Render(frame) = &job.stage {
            frame.restore(&mut self.renderer);
        }
        job.stopped = true;
        job.held = None;
        job.finish();
        self.ui.video_progress = Some(job.progress());
    }

    /// Puts the view and the timeline back as they were and reports.
    fn end_video(&mut self, result: Result<Written>) {
        let Some(job) = self.video.take() else { return };
        if let Stage::Render(frame) = &job.stage {
            frame.restore(&mut self.renderer);
        }
        // A writer still open finishes what it has when dropped, which may
        // take a moment: not on this thread.
        if let Some(writer) = job.writer {
            let dropped = std::thread::Builder::new().name("mergen3d-video-end".into());
            if let Err(error) = dropped.spawn(move || drop(writer)) {
                tracing::error!("could not start a worker thread: {error}");
            }
        }
        self.ui.video_progress = None;
        self.renderer.set_selection(self.selection.words());
        self.renderer.set_hovered(self.hovered);
        self.camera_place = Some(job.start.1);
        if job.camera_only {
            if let Some(clock) = &mut self.ui.camera_clock {
                clock.seek(job.shown.frame);
            }
        } else if let Some(playback) = &mut self.playback {
            if !playback.showing(job.shown) {
                playback.seek_key(job.shown);
            }
            self.frame_unsettled = true;
        }
        self.sync_timeline();
        let seconds = job.started.elapsed().as_secs_f64();
        match result {
            Ok(written) => {
                let size = written.bytes as f64 / 1e6;
                let message = format!(
                    "{} video {} ({} frames, {size:.1} MB, made in {seconds:.0} s)",
                    if job.stopped { "Stopped; kept" } else { "Saved" },
                    job.path.display(),
                    written.frames
                );
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            Err(error) if job.stopped && job.next == 0 => {
                tracing::info!("video stopped before its first frame: {error:#}");
                self.ui.status.message = "Video stopped before its first frame".into();
            }
            Err(error) => self.fail_dialog("Could not make the video", &format!("{error:#}")),
        }
        self.window.request_redraw();
    }

    /// Asks where to save the trajectory as the Save Trajectory window
    /// says, then writes it on a thread of its own.
    pub(super) fn start_save_trajectory(&mut self) {
        if self.trajectory_saving.is_some() {
            return;
        }
        let Some(playback) = &self.playback else { return };
        let save = self.ui.trajectory_save.clone();
        let frames = save.frames(playback.frame_count());
        if frames.is_empty() {
            return;
        }
        let format = save.format;
        let stem = self.file_stem();
        let mut dialog = rfd::FileDialog::new()
            .set_title("Save trajectory")
            .set_file_name(format.file_name(&stem))
            .add_filter(format.name(), format.extensions());
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.save_file() else { return };
        let trajectory = playback.trajectory.clone();
        let done = Arc::new(AtomicUsize::new(0));
        let (sender, receiver) = mpsc::channel();
        let (target, counter, total) = (path.clone(), done.clone(), frames.len());
        let spawned =
            std::thread::Builder::new().name("mergen3d-save-trajectory".into()).spawn(move || {
                let written = playback::save_trajectory(
                    trajectory,
                    &target,
                    format,
                    &frames,
                    save.unwrap,
                    &counter,
                );
                let _ = sender.send(written);
            });
        match spawned {
            Ok(_) => {
                self.ui.trajectory_save.progress = Some(0.0);
                self.trajectory_saving =
                    Some(TrajectorySaving { path, total, done, result: receiver });
            }
            Err(error) => tracing::error!("could not start a worker thread: {error}"),
        }
    }

    /// Follows a trajectory being saved; true while it is.
    pub(super) fn poll_save_trajectory(&mut self) -> bool {
        let Some(saving) = &self.trajectory_saving else { return false };
        let share = saving.done.load(Ordering::Relaxed) as f32 / saving.total.max(1) as f32;
        self.ui.trajectory_save.progress = Some(share);
        let result = match saving.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return true,
            Err(mpsc::TryRecvError::Disconnected) => Err(anyhow!("the writer stopped")),
        };
        let path = saving.path.clone();
        self.trajectory_saving = None;
        self.ui.trajectory_save.progress = None;
        match result {
            Ok(frames) => {
                let message = format!("Saved {frames} frames to {}", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
                self.ui.close_save_trajectory();
            }
            Err(error) => self.fail_dialog("Could not save the trajectory", &format!("{error:#}")),
        }
        self.window.request_redraw();
        false
    }
}
