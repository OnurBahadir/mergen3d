//! The shown tab's trajectory: starting and stopping its playback, showing
//! the frames it prepares (keeping the selection and hidden atoms by atom
//! and image), its trails, and the playback strip's readouts; a camera
//! animation's clock without one, and the camera following the keys.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::Vec3;
use mergen3d_io::{Trajectory, TrajectoryFormat};
use mergen3d_render::{LineInstance, Picked};
use rayon::prelude::*;

use super::{PlaybackAction, Running, Timeline};
use crate::cli::{AnalysisArgs, PlaybackArgs};
use crate::playback::{Drawing, FrameKey, Playback, PlaybackSettings, Prepared};
use crate::scene::group_thousands;
use crate::selection::SphereSet;

/// Most trail segments drawn.
const MAX_TRAIL_SEGMENTS: usize = 400_000;
/// How long the command line waits for the frame it asked for.
const STARTUP_WAIT: Duration = Duration::from_secs(600);

impl Running {
    /// The next trajectory started plays by `settings` (a project's).
    pub(super) fn playback_defaults_once(&mut self, settings: PlaybackSettings) {
        self.playback_once = Some(settings);
    }

    /// Plays `trajectory` in the shown tab, whose scene is its first frame.
    pub(super) fn start_playback(&mut self, trajectory: Arc<Trajectory>) {
        let settings = self.playback_once.take().unwrap_or_else(|| self.playback_defaults.clone());
        let started =
            Playback::start(trajectory, settings, &self.scene.bond_settings, self.scene.options);
        match started {
            Ok(playback) => {
                self.playback = Some(playback);
                self.frame_unsettled = false;
                self.sync_timeline();
                self.selection_changed();
            }
            Err(error) => tracing::error!("could not start reading the frames: {error}"),
        }
    }

    /// Closes the shown tab's trajectory, if any.
    pub(super) fn stop_playback(&mut self) {
        self.playback = None;
        self.ui.timeline = None;
        self.upload_lines();
    }

    /// Keeps the frame shown as a structure of its own; `why` is logged.
    pub(super) fn detach_trajectory(&mut self, why: &str) {
        let Some(playback) = &self.playback else { return };
        if playback.trajectory.format == TrajectoryFormat::Mode
            && let Some(modes) = &mut self.ui.modes
        {
            modes.shown = None;
        }
        let message = format!(
            "Frame {} of {} is kept as a structure: {why}",
            playback.shown.frame + 1,
            self.scene.info.name
        );
        tracing::info!("{message}");
        self.stop_playback();
        self.settle_frame();
        self.ui.status.message = message;
    }

    /// The command line's frame, settings and play.
    pub(super) fn apply_playback_args(&mut self, args: &PlaybackArgs) {
        let Some(playback) = &mut self.playback else { return };
        if let Some(frame) = args.frame {
            let started = Instant::now();
            // The frame must be found first.
            while playback.frame_count() <= frame
                && playback.indexing()
                && started.elapsed() < STARTUP_WAIT
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            if playback.frame_count() <= frame {
                tracing::warn!(
                    "--frame {}: the trajectory has {} frames; showing the last",
                    frame + 1,
                    playback.frame_count()
                );
            }
            playback.seek(frame);
            let wanted = playback.shown.frame.max(frame.min(playback.frame_count() - 1));
            while started.elapsed() < STARTUP_WAIT {
                let Some(playback) = &mut self.playback else { return };
                if let Some(prepared) = playback.tick(Instant::now()) {
                    let done = prepared.key.frame == wanted;
                    self.show_prepared(prepared);
                    if done {
                        break;
                    }
                }
                if self.playback.as_ref().is_some_and(|p| p.error.is_some()) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            self.settle_frame();
        }
        if args.play
            && let Some(playback) = &mut self.playback
        {
            playback.play(Instant::now());
        }
        self.sync_timeline();
    }

    /// Asks for a folder of NEB images and opens it.
    pub(super) fn open_neb_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("Open a folder of NEB images");
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        if let Some(folder) = dialog.pick_folder() {
            self.open(folder);
        }
    }

    pub(super) fn playback_action(&mut self, action: PlaybackAction) {
        if self.video.is_some() {
            return;
        }
        let Some(playback) = &mut self.playback else {
            if let Some(clock) = &mut self.ui.camera_clock {
                match action {
                    PlaybackAction::Toggle => clock.toggle(Instant::now()),
                    PlaybackAction::Step(by) => clock.step(by),
                    PlaybackAction::Seek(frame) => clock.seek(frame),
                }
                self.sync_timeline();
                self.follow_camera();
                self.window.request_redraw();
            }
            return;
        };
        if self.ui.edit.active {
            self.ui.status.message = "Leave edit mode to play the trajectory".into();
            return;
        }
        match action {
            PlaybackAction::Toggle => playback.toggle(Instant::now()),
            PlaybackAction::Step(by) => playback.step(by),
            PlaybackAction::Seek(frame) => playback.seek(frame),
        }
        self.sync_timeline();
        self.window.request_redraw();
    }

    /// Takes the strip's settings and the frames the worker finished;
    /// returns when to look again.
    pub(super) fn poll_playback(&mut self) -> Option<Instant> {
        self.sync_md();
        if self.playback.is_none() {
            return self.poll_camera_clock();
        }
        let playback = self.playback.as_mut()?;
        if self.ui.edit.active && playback.playing {
            playback.pause();
        }
        if let Some(settings) = self.ui.timeline.as_ref().map(|t| t.settings.clone())
            && settings != playback.settings
        {
            playback.set_playback(settings);
        }
        let now = Instant::now();
        let prepared = playback.tick(now);
        let trails_changed = playback.take_trails_changed();
        let playing = playback.playing;
        if let Some(prepared) = prepared {
            self.show_prepared(prepared);
        } else if trails_changed {
            self.upload_lines();
        }
        if !playing && self.frame_unsettled {
            self.settle_frame();
        }
        let before = self.ui.timeline.as_ref().map(|t| (t.shown, t.frames, t.playing));
        self.sync_timeline();
        let after = self.ui.timeline.as_ref().map(|t| (t.shown, t.frames, t.playing));
        if before != after {
            self.follow_camera();
            self.window.request_redraw();
        }
        self.playback.as_ref()?.wake_at(Instant::now())
    }

    /// Runs a camera animation's clock: the strip's length, rate and
    /// repeat, and the frame due; returns when to look again.
    fn poll_camera_clock(&mut self) -> Option<Instant> {
        let Some(clock) = self.ui.camera_clock.as_mut() else {
            if self.ui.timeline.is_some() {
                self.sync_timeline();
                self.window.request_redraw();
            }
            return None;
        };
        if let Some(timeline) = self.ui.timeline.as_ref().filter(|t| t.camera_only) {
            clock.fps = timeline.settings.fps;
            clock.repeat = timeline.settings.repeat;
            if timeline.length != clock.length {
                clock.set_length(timeline.length);
            }
        }
        let now = Instant::now();
        let ticked = if self.video.is_none() { clock.tick(now) } else { None };
        let wake = clock.wake_at(now);
        let before = self.ui.timeline.as_ref().map(|t| (t.shown, t.frames, t.playing));
        self.sync_timeline();
        let after = self.ui.timeline.as_ref().map(|t| (t.shown, t.frames, t.playing));
        if ticked.is_some() || before != after {
            self.follow_camera();
            self.window.request_redraw();
        }
        wake
    }

    /// Puts the camera where the keys and the turntable say as the frame
    /// shown changes (not while a video is made, which places it itself).
    pub(super) fn follow_camera(&mut self) {
        let Some(timeline) = &self.ui.timeline else {
            self.camera_place = None;
            return;
        };
        if self.video.is_some() {
            return;
        }
        let at = timeline.place();
        let length = timeline.frames.max(1) as f64;
        let Some(previous) = self.camera_place.replace(at) else { return };
        let track = &self.ui.camera_track;
        if !track.moves_camera() || (previous - at).abs() < 1e-9 {
            return;
        }
        let camera = track.view_at(at, (&self.ui.camera, previous), length);
        self.ui.set_camera_now(camera);
        self.window.request_redraw();
    }

    /// Shows a frame the worker prepared.
    pub(super) fn show_prepared(&mut self, prepared: Prepared) {
        let started = Instant::now();
        let Prepared { structure, drawing, millis, .. } = prepared;
        let full = matches!(drawing, Drawing::Built(_));
        match drawing {
            Drawing::Built(built) => {
                let selected = self.sphere_keys(&self.selection);
                let hidden = self.sphere_keys(&self.hidden);
                self.scene.show_frame(structure, *built);
                self.selection = self.spheres_with_atom_keys(&selected);
                self.hidden = self.spheres_with_atom_keys(&hidden);
                self.ui.status.hidden = self.hidden.count();
                self.ui.picks.clear();
                self.hovered = Picked::Nothing;
                self.picks.clear();
                self.upload_scene();
            }
            Drawing::Moved(positions) => {
                self.scene.move_frame(structure, &positions);
                self.gpu
                    .spheres
                    .par_iter_mut()
                    .zip(&positions)
                    .for_each(|(sphere, p)| sphere.position = p.as_vec3().to_array());
                self.renderer.move_spheres(&self.queue, &self.gpu.spheres);
                if self.ui.show_polyhedra {
                    self.rebuild_polyhedra();
                }
                if self.ui.hydrogen_bonds.show {
                    self.find_hydrogen_bonds();
                } else {
                    self.upload_lines();
                }
                if self.ui.vectors.show {
                    self.upload_arrows();
                }
                self.upload_measure_labels();
            }
        }
        // A video settles its frames once it ends.
        let playing = self.playback.as_ref().is_some_and(|p| p.playing) || self.video.is_some();
        if playing {
            self.frame_unsettled = true;
            // The selection's sphere numbers may have changed.
            self.renderer.set_selection(self.selection.words());
        } else {
            self.settle_frame();
        }
        tracing::debug!(
            "frame prepared in {millis:.0} ms, shown in {:.0} ms ({})",
            started.elapsed().as_secs_f64() * 1e3,
            if full { "drawn" } else { "moved" }
        );
        self.window.request_redraw();
    }

    /// The panels take the frame shown: facts, the Atoms table, the
    /// selection's rows, diffraction and analysis.
    pub(super) fn settle_frame(&mut self) {
        self.frame_unsettled = false;
        self.ui.scene_rebuilt(&self.scene);
        self.ui
            .atoms
            .set_structure(self.scene.structure.clone(), self.scene.wyckoff_letters().to_vec());
        self.ui.status.atoms = self.scene.atom_count();
        self.measure_again();
        self.selection_changed();
    }

    /// Atom and image of each sphere of `set`.
    fn sphere_keys(&self, set: &SphereSet) -> Vec<(u32, [i16; 3])> {
        let drawn = &self.scene.display.spheres;
        set.iter().filter_map(|i| drawn.get(i as usize)).map(|s| (s.atom, s.image)).collect()
    }

    /// The spheres with these atoms and images. An atom no longer drawn at
    /// its image (it crossed the cell's face) keeps its first sphere.
    fn spheres_with_atom_keys(&self, keys: &[(u32, [i16; 3])]) -> SphereSet {
        let drawn = &self.scene.display.spheres;
        let mut set = SphereSet::new(drawn.len());
        if keys.is_empty() {
            return set;
        }
        let mut wanted = vec![false; self.scene.atom_count()];
        for &(atom, _) in keys {
            if let Some(w) = wanted.get_mut(atom as usize) {
                *w = true;
            }
        }
        let exact: std::collections::HashSet<(u32, [i16; 3])> = keys.iter().copied().collect();
        let mut first: HashMap<u32, u32> = HashMap::new();
        let mut found = vec![false; wanted.len()];
        for (i, s) in drawn.iter().enumerate() {
            if !wanted[s.atom as usize] {
                continue;
            }
            first.entry(s.atom).or_insert(i as u32);
            if exact.contains(&(s.atom, s.image)) {
                set.insert(i as u32);
                found[s.atom as usize] = true;
            }
        }
        for (atom, sphere) in first {
            if !found[atom as usize] {
                set.insert(sphere);
            }
        }
        set
    }

    /// Lines of the trails of the selected spheres' atoms, fading into the
    /// background toward the past.
    pub(super) fn trail_lines(&self) -> Vec<LineInstance> {
        let Some(playback) = &self.playback else { return Vec::new() };
        if !playback.settings.trails || playback.trails.atoms.is_empty() {
            return Vec::new();
        }
        let trails: HashMap<u32, &Vec<Vec3>> =
            playback.trails.atoms.iter().map(|(atom, points)| (*atom, points)).collect();
        let elements = self.scene.structure.atoms.elements();
        let background = self.ui.background.map(f32::from);
        let mut lines = Vec::new();
        for sphere in self.selection.iter() {
            if self.hidden.contains(sphere) {
                continue;
            }
            let Some(drawn) = self.scene.display.spheres.get(sphere as usize) else { continue };
            let Some(points) = trails.get(&drawn.atom) else { continue };
            let color = self.ui.palette.color(elements[drawn.atom as usize]).map(f32::from);
            let start = drawn.position.as_vec3();
            let segments = points.len().saturating_sub(1);
            for (j, pair) in points.windows(2).enumerate() {
                // Full color at the atom, the background at the oldest end.
                let keep = 1.0 - j as f32 / segments.max(1) as f32;
                let mix = |k: usize| (background[k] + (color[k] - background[k]) * keep) as u8;
                let rgb = [mix(0), mix(1), mix(2)];
                lines.push(LineInstance::new(start + pair[0], start + pair[1], rgb));
            }
            if lines.len() > MAX_TRAIL_SEGMENTS {
                break;
            }
        }
        lines
    }

    /// The MD view follows the shown tab's trajectory (not a mode's, which
    /// is no run) and the measurements.
    pub(super) fn sync_md(&mut self) {
        let md = &mut self.ui.analysis.md;
        let Some(playback) =
            self.playback.as_ref().filter(|p| p.trajectory.format != TrajectoryFormat::Mode)
        else {
            md.set_source(None);
            return;
        };
        let dt = playback.settings.dt_fs;
        md.set_source(Some((&playback.trajectory, &self.scene.bond_settings, dt)));
        let scene = &self.scene;
        md.watch(&self.ui.measurements, playback.shown.frame, |a| {
            scene.image_position(a.atom, a.image)
        });
    }

    /// Writes the files of the run the command line asks for, once every
    /// frame is found.
    pub(super) fn write_md_requested(&mut self, args: &AnalysisArgs) -> anyhow::Result<()> {
        let Some(playback) = &self.playback else {
            anyhow::bail!("the --md and --msd options need a trajectory");
        };
        let started = Instant::now();
        while playback.indexing() && started.elapsed() < STARTUP_WAIT {
            std::thread::sleep(Duration::from_millis(5));
        }
        crate::analysis::md::write_requested(&mut self.ui.analysis.md, args)
    }

    /// The playback strip's readouts, from the shown tab's trajectory.
    pub(super) fn sync_timeline(&mut self) {
        let Some(playback) = &self.playback else {
            self.ui.timeline = self.ui.camera_clock.as_ref().map(|clock| Timeline {
                frames: clock.length,
                indexing: false,
                shown: FrameKey::frame(clock.shown),
                file_step: None,
                energy: None,
                time_fs: None,
                playing: clock.playing,
                settings: PlaybackSettings {
                    fps: clock.fps,
                    repeat: clock.repeat,
                    ..PlaybackSettings::default()
                },
                shown_fps: None,
                prepare_ms: 0.0,
                note: None,
                trails_capped: false,
                camera_only: true,
                length: clock.length,
                phase: None,
            });
            return;
        };
        let note = playback.error.clone().or_else(|| playback.index_note());
        let capped = self.ui.timeline.as_ref().is_some_and(|t| t.trails_capped);
        // A mode's frames are one period.
        let phase = (playback.trajectory.format == TrajectoryFormat::Mode).then(|| {
            let at = playback.shown.frame as f64
                + f64::from(playback.shown.step) / f64::from(playback.settings.between + 1);
            360.0 * at / playback.frame_count().max(1) as f64
        });
        self.ui.timeline = Some(Timeline {
            frames: playback.frame_count(),
            indexing: playback.indexing(),
            shown: playback.shown,
            file_step: playback.shown_stamp.step,
            energy: playback.shown_stamp.energy,
            time_fs: playback.time_fs(),
            playing: playback.playing,
            settings: playback.settings.clone(),
            shown_fps: playback.shown_fps(),
            prepare_ms: playback.prepare_ms,
            note,
            trails_capped: capped,
            camera_only: false,
            length: playback.frame_count(),
            phase,
        });
        let (frame, count) = (playback.shown.frame + 1, playback.frame_count());
        if playback.playing {
            self.ui.status.message = format!(
                "Playing frame {frame} of {count} ({} atoms)",
                group_thousands(self.scene.atom_count())
            );
        } else if self.ui.status.message.starts_with("Playing frame") {
            self.ui.status.message = format!("Paused at frame {frame} of {count}");
        }
    }
}
