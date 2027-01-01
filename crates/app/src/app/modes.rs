//! The shown tab's vibrational modes: the MODES tab of a phonopy file or of
//! a program's output, and a mode shown as one period of its supercell, looping on the playback
//! strip, with arrows along the displacements.

use std::sync::Arc;
use std::time::Instant;

use mergen3d_io::{Phonons, TrajectoryFormat, columns};

use super::Running;
use crate::cli::ModeArgs;
use crate::modes::{self, ModeKey, ModesPanel, ReopenedModes, mode_title, mode_trajectory};
use crate::scene::{self, Scene, group_thousands};
use crate::ui::Tab;
use crate::vectors::VectorStyle;

impl Running {
    /// Gives the tab just opened from a phonopy file its modes, and brings
    /// the MODES tab to the front.
    pub(super) fn start_modes(&mut self, phonons: Arc<Phonons>) {
        self.ui.modes = Some(ModesPanel::new(phonons));
        self.show_panel(Tab::Modes);
    }

    /// The modes of a project's tab just opened, as it saved them.
    pub(super) fn restore_modes(&mut self, reopened: ReopenedModes) {
        let ReopenedModes { phonons, saved, mode } = reopened;
        self.start_modes(phonons);
        let Some(panel) = &mut self.ui.modes else { return };
        panel.settings = saved.settings.clone();
        panel.selected_q = saved.selected_q.min(panel.phonons.qpoints.len().saturating_sub(1));
        let Some((trajectory, made)) = mode else { return };
        panel.shown = saved.shown;
        panel.supercell = Some((made.counts, made.exact));
        self.playback_defaults_once(saved.playback.unwrap_or_else(modes::playback));
        self.start_playback(trajectory);
        if let Some(playback) = &mut self.playback {
            playback.seek_when_found(saved.frame);
        }
    }

    /// The command line's mode, shown in the tab just opened.
    pub(super) fn apply_mode_args(&mut self, args: &ModeArgs) {
        let Some(key) = args.key else { return };
        let Some(panel) = &mut self.ui.modes else {
            tracing::error!(
                "--mode needs a phonopy band.yaml, mesh.yaml or qpoints.yaml, or an output file \
                 with vibrational modes"
            );
            return;
        };
        let p = &panel.phonons;
        if key.q >= p.qpoints.len() || key.band >= p.band_count() {
            tracing::error!(
                "--mode {}:{}: the file has {} q-points of {} bands",
                key.q + 1,
                key.band + 1,
                p.qpoints.len(),
                p.band_count()
            );
            return;
        }
        let unit = panel.settings.unit;
        panel.settings = modes::ModeSettings { unit, ..args.settings.clone() };
        panel.selected_q = key.q;
        self.show_mode(key);
        self.show_panel(Tab::Modes);
    }

    /// Shows mode `key` moving: one period of the supercell its q needs,
    /// looping. Made again with new settings, it keeps the frame, the
    /// playing and the camera.
    pub(super) fn show_mode(&mut self, key: ModeKey) {
        if self.video.is_some() {
            self.ui.status.message = "Wait for the video to be made".into();
            return;
        }
        let Some(panel) = &mut self.ui.modes else { return };
        let started = Instant::now();
        let (trajectory, made) = match mode_trajectory(&panel.phonons, key, &panel.settings) {
            Ok(made) => made,
            Err(error) => {
                let message = format!("{error:#}");
                tracing::warn!("could not show the mode: {message}");
                panel.error = Some(message);
                return;
            }
        };
        let title = mode_title(&panel.phonons, key, panel.settings.unit);
        let molecule = panel.phonons.is_molecule();
        let again = panel.shown.is_some();
        let same_cells = again && panel.supercell.map(|(c, _)| c) == Some(made.counts);
        panel.shown = Some(key);
        panel.selected_q = key.q;
        panel.supercell = Some((made.counts, made.exact));
        panel.error = None;
        let arrows = panel.settings.arrows;
        // The playback as it was, if a mode was playing.
        let previous = self
            .playback
            .as_ref()
            .filter(|p| p.trajectory.format == TrajectoryFormat::Mode)
            .map(|p| (p.settings.clone(), p.shown.frame, p.frame_count(), p.playing));
        self.remember_step();
        let camera = self.ui.camera;
        let vectors = self.ui.vectors.clone();
        let old_longest =
            self.ui.built_vector_source(columns::MODE_DISPLACEMENT).map(|s| s.longest);
        self.replace_scene(Scene::from_trajectory(&trajectory));
        if same_cells {
            self.ui.set_camera_now(camera);
        }
        if !arrows {
            self.ui.vectors.show = false;
        } else if same_cells
            && vectors.source == columns::MODE_DISPLACEMENT
            && let Some(old) = old_longest
            && let Some(new) = self.ui.built_vector_source(columns::MODE_DISPLACEMENT)
            && new.longest > 1e-12
        {
            // The arrows keep their style, and the longest its drawn length:
            // a larger amplitude moves the atoms further, not the arrows.
            let scale = vectors.scale * old / new.longest;
            self.ui.vectors = VectorStyle { show: true, scale, ..vectors };
        }
        self.upload_arrows();
        let settings = previous.as_ref().map_or_else(modes::playback, |p| p.0.clone());
        self.playback_defaults_once(settings);
        self.start_playback(trajectory);
        if let Some(playback) = &mut self.playback {
            match previous {
                // The same place in the period, if the frames changed.
                Some((_, frame, count, playing)) => {
                    let frames = playback.frame_count();
                    playback.seek(frame * frames / count.max(1));
                    if playing {
                        playback.play(Instant::now());
                    }
                }
                None => playback.play(Instant::now()),
            }
        }
        self.sync_timeline();
        let [a, b, c] = made.counts;
        let cells = if molecule { String::new() } else { format!(" in {a} × {b} × {c} cells") };
        self.ui.status.message = format!(
            "Showing {title}{cells} ({} atoms) in {:.0} ms",
            group_thousands(self.scene.atom_count()),
            started.elapsed().as_secs_f64() * 1e3
        );
        tracing::info!("{}", self.ui.status.message);
    }

    /// Shows `scene` in the tab instead of its structure, with the tab's bond
    /// rules and boundary.
    pub(super) fn replace_scene(&mut self, mut scene: Scene) {
        self.cancel_preview();
        let (bonds, boundary) = (self.scene.bond_settings.clone(), self.scene.options);
        if bonds != scene.bond_settings || boundary != scene.options {
            let built = scene::build(&scene.structure, None, bonds, boundary);
            scene.apply(built);
        }
        self.scene = scene;
        self.overlay = None;
        self.history.clear();
        self.stop_playback();
        self.ui.phases.clear();
        self.show_scene();
    }

    /// The mode shown made again with the MODES tab's settings.
    pub(super) fn mode_settings_changed(&mut self) {
        if let Some(key) = self.ui.modes.as_ref().and_then(|p| p.shown) {
            self.show_mode(key);
        }
    }

    /// Shows or hides the arrows of the mode shown.
    pub(super) fn mode_arrows_changed(&mut self) {
        let Some(panel) = &self.ui.modes else { return };
        if panel.shown.is_none() {
            return;
        }
        if panel.settings.arrows {
            if self.ui.vectors.source == columns::MODE_DISPLACEMENT {
                self.ui.vectors.show = true;
            } else if let Some(found) = self.ui.built_vector_source(columns::MODE_DISPLACEMENT) {
                self.ui.vectors =
                    VectorStyle::for_source(columns::MODE_DISPLACEMENT, found.longest);
            }
        } else if self.ui.vectors.source == columns::MODE_DISPLACEMENT {
            self.ui.vectors.show = false;
        }
        self.upload_arrows();
    }

    /// Shows the tab's primitive cell at rest again, or the step of its
    /// calculation shown before.
    pub(super) fn close_mode(&mut self) {
        if self.video.is_some() {
            return;
        }
        let Some(panel) = &mut self.ui.modes else { return };
        panel.shown = None;
        panel.supercell = None;
        panel.error = None;
        if let Some(calculation) = &self.ui.calculation {
            let step = calculation.step;
            self.restore_steps(step);
            return;
        }
        let scene = Scene::from_phonons(&panel.phonons);
        self.replace_scene(scene);
        self.ui.status.message = "Showing the primitive cell at rest".into();
    }
}
