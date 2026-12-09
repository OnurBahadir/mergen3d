//! The Diffraction panel's files: a measured pattern in; plots and tables
//! out.

use anyhow::Context as _;

use super::Running;
use crate::cli::DiffractionArgs;
use crate::diffraction::{MeasuredFile, View};
use crate::plot::{self, PlotFormat};
use crate::ui::{DiffractionExport, Tab};

impl Running {
    /// Brings the Diffraction panel to the front with `view`.
    pub(super) fn show_diffraction(&mut self, view: View) {
        self.ui.diffraction.view = view;
        if let Some(path) = self.dock.find_tab(&Tab::Diffraction) {
            let _ = self.dock.set_active_tab(path);
        }
    }

    /// Takes the command line's diffraction settings and writes the files
    /// it asks for, of the structure after the edits.
    pub(super) fn apply_diffraction_args(&mut self, args: &DiffractionArgs) {
        let d = &mut self.ui.diffraction;
        d.inputs = args.inputs;
        d.shape = args.shape;
        d.step = args.step;
        if let Some(path) = &args.measured {
            match MeasuredFile::read(path) {
                Ok(file) => {
                    d.measured = Some(file);
                    d.show_measured = true;
                }
                Err(error) => tracing::error!("{error:#}"),
            }
        }
        if args.writes_powder() || args.writes_electron() {
            let (structure, rotations) = (&self.scene.structure, self.scene.rotations.clone());
            if let Err(error) = crate::diffraction::write_requested(structure, rotations, args) {
                tracing::error!("{error:#}");
            }
        }
    }

    pub(super) fn open_measured_pattern(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open a measured powder pattern")
            .add_filter("Powder pattern (xy, xye, csv)", &["xy", "xye", "csv", "txt", "dat"])
            .add_filter("All files", &["*"]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else { return };
        match MeasuredFile::read(&path) {
            Ok(file) => {
                let message = format!("Read {} points from {}", file.data.len(), path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
                self.ui.diffraction.measured = Some(file);
                self.ui.diffraction.show_measured = true;
                self.show_diffraction(View::Powder);
            }
            Err(error) => self.fail_dialog("Could not read the pattern", &format!("{error:#}")),
        }
    }

    /// The open file's name without its extension, for file names.
    pub(super) fn file_stem(&self) -> String {
        let stem =
            self.scene.path.as_deref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy());
        let stem = stem.map_or_else(|| self.scene.structure.title.clone(), |s| s.into_owned());
        let clean: String = stem
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' })
            .collect();
        let clean = clean.trim_matches('_').to_owned();
        if clean.is_empty() { "structure".into() } else { clean }
    }

    pub(super) fn export_diffraction(&mut self, kind: DiffractionExport) {
        let stem = self.file_stem();
        let electron = self.ui.diffraction.view == View::Electron;
        let suffix = if electron { "saed" } else { "powder" };
        let mut dialog = rfd::FileDialog::new();
        dialog = match kind {
            DiffractionExport::Plot => dialog
                .set_title("Save the plot as")
                .set_file_name(format!("{stem}_{suffix}.svg"))
                .add_filter("SVG image", &["svg"])
                .add_filter("PDF document", &["pdf"])
                .add_filter("PNG image", &["png"]),
            DiffractionExport::Peaks => dialog
                .set_title("Save the peak table as")
                .set_file_name(format!("{stem}_peaks.csv"))
                .add_filter("CSV table", &["csv"]),
            DiffractionExport::Curve => dialog
                .set_title("Save the pattern as")
                .set_file_name(format!("{stem}_pattern.csv"))
                .add_filter("CSV table", &["csv"]),
            DiffractionExport::Spots => dialog
                .set_title("Save the spots as")
                .set_file_name(format!("{stem}_spots.csv"))
                .add_filter("CSV table", &["csv"]),
        };
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else { return };
        let title = self.scene.structure.title.clone();
        let d = &mut self.ui.diffraction;
        let result = match kind {
            DiffractionExport::Plot => {
                if PlotFormat::from_path(&path).is_none() {
                    path.set_extension("svg");
                }
                match d.paper_plot() {
                    Some(plot) => plot::write(&plot, &path),
                    None => Err(anyhow::anyhow!("there is no plot to save yet")),
                }
            }
            DiffractionExport::Peaks | DiffractionExport::Curve => match d.powder().cloned() {
                Some(pattern) => {
                    let text = if kind == DiffractionExport::Peaks {
                        pattern.peaks_csv(&title)
                    } else {
                        let curve = d.curve();
                        mergen3d_analysis::profile::curve_csv(
                            &curve,
                            &title,
                            &pattern.radiation.describe(),
                        )
                    };
                    std::fs::write(&path, text)
                        .with_context(|| format!("writing {}", path.display()))
                }
                None => Err(anyhow::anyhow!("there is no pattern to save yet")),
            },
            DiffractionExport::Spots => match d.saed.as_ref().and_then(|s| s.as_ref().ok()) {
                Some(pattern) => std::fs::write(&path, pattern.spots_csv(&title))
                    .with_context(|| format!("writing {}", path.display())),
                None => Err(anyhow::anyhow!("there is no electron pattern to save yet")),
            },
        };
        match result {
            Ok(()) => {
                let message = format!("Saved {}", path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
            }
            Err(error) => self.fail_dialog("Could not save", &format!("{error:#}")),
        }
    }
}
