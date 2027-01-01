//! The shown tab's calculation: the steps of a program's output file on the
//! playback strip and in the CALCULATION tab, its modes in the MODES tab,
//! and the files written of it.

use std::path::Path;
use std::sync::Arc;

use mergen3d_io::{Calculation, Phonons, TrajectoryFormat, columns};

use super::{PlaybackAction, Running};
use crate::calculation::CalculationPanel;
use crate::modes::ModesPanel;
use crate::playback::{self, Reopened};
use crate::plot::PlotFormat;
use crate::project::OpenedRest;
use crate::ui::Tab;

impl Running {
    /// Gives the tab just opened from a program's output file its
    /// calculation: its steps play, its modes are listed, and the
    /// CALCULATION tab comes to the front.
    pub(super) fn start_calculation(&mut self, calculation: Arc<Calculation>) {
        let trajectory = playback::steps_of(&calculation);
        self.ui.modes = Phonons::of_calculation(&calculation).map(|p| ModesPanel::new(Arc::new(p)));
        self.ui.calculation = Some(CalculationPanel::new(calculation, trajectory.clone()));
        if let Some(trajectory) = trajectory {
            self.start_playback(trajectory);
        }
        self.hide_found_vectors();
        self.show_panel(Tab::Calculation);
    }

    /// The files a project's tab showed, as it saved them, for the tab just
    /// opened from it.
    pub(super) fn resume(&mut self, reopened: Reopened, rest: &OpenedRest) {
        let Reopened { calculation, trajectory, modes } = reopened;
        if let Some(calculation) = calculation {
            // The trajectory played is the one the tab goes back to.
            let steps = trajectory.clone().or_else(|| playback::steps_of(&calculation));
            let mut panel = CalculationPanel::new(calculation, steps);
            if let Some(saved) = &rest.calculation {
                panel.step = saved.step.min(panel.rows.len() - 1);
                panel.plotted.clone_from(&saved.plotted);
            }
            self.ui.calculation = Some(panel);
            self.hide_found_vectors();
        }
        if let (Some(trajectory), Some(saved)) = (trajectory, &rest.trajectory) {
            self.playback_defaults_once(saved.settings.clone());
            self.start_playback(trajectory);
            if let Some(playback) = &mut self.playback {
                playback.seek_when_found(saved.frame);
            }
        }
        let moving = modes.as_ref().is_some_and(|m| m.mode.is_some());
        if let Some(modes) = modes {
            self.restore_modes(*modes);
        }
        if self.ui.calculation.is_some() && !moving {
            self.show_panel(Tab::Calculation);
        }
    }

    /// Forces and moments a program found wait to be asked for: moments are
    /// printed for every atom, however small.
    fn hide_found_vectors(&mut self) {
        if self.ui.vectors.source != columns::MODE_DISPLACEMENT && self.ui.vectors.show {
            self.ui.vectors.show = false;
            self.upload_arrows();
        }
    }

    /// The step of the tab's calculation that plays, if its steps do.
    pub(super) fn step_shown(&self) -> Option<usize> {
        let steps = |p: &&playback::Playback| p.trajectory.format == TrajectoryFormat::Calculation;
        self.playback.as_ref().filter(steps).map(|p| p.shown.frame)
    }

    /// Notes the step shown, to come back to from a mode.
    pub(super) fn remember_step(&mut self) {
        if let Some(step) = self.step_shown()
            && let Some(panel) = &mut self.ui.calculation
        {
            panel.step = step;
        }
    }

    /// Goes to step `step` of the tab's calculation.
    pub(super) fn show_step(&mut self, step: usize) {
        if self.video.is_some() {
            return;
        }
        if self.step_shown().is_some() {
            self.playback_action(PlaybackAction::Seek(step));
            return;
        }
        let moving = self.ui.modes.as_ref().is_some_and(|m| m.shown.is_some());
        if !moving && (self.scene.edited || self.overlay.is_some()) {
            self.ui.status.message =
                "This structure was changed: open the file again to see its steps".into();
            return;
        }
        self.restore_steps(step);
    }

    /// Shows step `step` of the tab's calculation instead of a mode, and
    /// plays its steps again.
    pub(super) fn restore_steps(&mut self, step: usize) {
        let Some(panel) = &mut self.ui.calculation else { return };
        let step = step.min(panel.rows.len() - 1);
        panel.step = step;
        let trajectory = panel.trajectory.clone();
        let scene = playback::step_scene(&panel.calculation, step);
        if let Some(modes) = &mut self.ui.modes {
            modes.shown = None;
            modes.supercell = None;
            modes.error = None;
        }
        self.replace_scene(scene);
        self.hide_found_vectors();
        if let Some(trajectory) = trajectory {
            self.start_playback(trajectory);
            if let Some(playback) = &mut self.playback {
                playback.opened_at(step);
                // Drawn with the tab's own settings.
                playback.seek_when_found(step);
            }
            self.sync_timeline();
        }
        self.ui.status.message = format!("Showing step {} of the calculation", step + 1);
    }

    /// Asks for a file name, then writes the plot or the table of the steps.
    pub(super) fn export_calculation(&mut self, plot: bool) {
        let stem = self.file_stem();
        let Some(panel) = &self.ui.calculation else { return };
        let dialog = rfd::FileDialog::new();
        let mut dialog = if plot {
            dialog
                .set_title("Save the plot as")
                .set_file_name(format!("{stem}_steps.svg"))
                .add_filter("SVG image", &["svg"])
                .add_filter("PDF document", &["pdf"])
                .add_filter("PNG image", &["png"])
        } else {
            dialog
                .set_title("Save the steps as")
                .set_file_name(format!("{stem}_steps.csv"))
                .add_filter("CSV table", &["csv"])
        };
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else { return };
        if plot != PlotFormat::from_path(&path).is_some() {
            path.set_extension(if plot { "svg" } else { "csv" });
        }
        let written = panel.write(&path);
        self.saved_or_failed(&path, written);
    }

    fn saved_or_failed(&mut self, path: &Path, written: anyhow::Result<()>) {
        match written {
            Ok(()) => {
                let message = format!("Saved {}", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            Err(error) => self.fail_dialog("Could not save", &format!("{error:#}")),
        }
    }
}
