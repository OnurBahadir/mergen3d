//! The Analysis panel's files: surface energies in; site tables, radial
//! distributions and crystal shapes out.

use anyhow::Context as _;

use super::Running;
use crate::analysis::{Palette, View, rdf, wulff};
use crate::cli::AnalysisArgs;
use crate::plot::{self, PlotFormat};
use crate::ui::{AnalysisExport, Tab};

impl Running {
    /// Brings the Analysis panel to the front with `view`.
    pub(super) fn show_analysis(&mut self, view: View) {
        self.ui.analysis.view = view;
        if let Some(path) = self.dock.find_tab(&Tab::Analysis) {
            let _ = self.dock.set_active_tab(path);
        }
    }

    /// Takes the command line's analysis settings and writes the files it
    /// asks for, of the structure after the edits.
    pub(super) fn apply_analysis_args(&mut self, args: &AnalysisArgs) {
        let a = &mut self.ui.analysis;
        if let Some(view) = args.view() {
            a.view = view;
        }
        a.sites.gga = args.gga;
        a.rdf.settings = args.rdf_settings;
        a.rdf.look.running = args.rdf_running;
        if !args.wulff.is_empty() {
            a.wulff.families = args.wulff.clone();
            a.wulff.unit = args.wulff_unit.unwrap_or_default();
        }
        if args.writes()
            && let Err(error) = crate::analysis::write_requested(&self.scene, args)
        {
            tracing::error!("{error:#}");
        }
        if !args.rdf_pairs.is_empty()
            && let Some(Ok(rdf)) = self.ui.analysis.rdf.rdf_now()
        {
            self.ui.analysis.rdf.look.partials =
                crate::analysis::rdf_partials(&rdf, &args.rdf_pairs);
        }
    }

    pub(super) fn open_surface_energies(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open face families and surface energies")
            .add_filter("Surface energies (csv, txt)", &["csv", "txt", "dat"])
            .add_filter("All files", &["*"]);
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else { return };
        let read = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))
            .and_then(|text| {
                mergen3d_analysis::wulff::parse_energies(&text)
                    .with_context(|| path.display().to_string())
            });
        match read {
            Ok((families, unit)) => {
                let message =
                    format!("Read {} face families from {}", families.len(), path.display());
                tracing::info!("{message}");
                self.ui.status.message = message;
                let w = &mut self.ui.analysis.wulff;
                w.families = families;
                w.unit = unit;
                w.selected = None;
                self.show_analysis(View::Wulff);
            }
            Err(error) => self.fail_dialog("Could not read the energies", &format!("{error:#}")),
        }
    }

    pub(super) fn export_analysis(&mut self, kind: AnalysisExport) {
        let stem = self.file_stem();
        let mut dialog = rfd::FileDialog::new();
        let plot_filters = |d: rfd::FileDialog| {
            d.add_filter("SVG image", &["svg"])
                .add_filter("PDF document", &["pdf"])
                .add_filter("PNG image", &["png"])
        };
        dialog = match kind {
            AnalysisExport::SitesCsv => dialog
                .set_title("Save the site table as")
                .set_file_name(format!("{stem}_sites.csv"))
                .add_filter("CSV table", &["csv"]),
            AnalysisExport::RdfCsv => dialog
                .set_title("Save the radial distributions as")
                .set_file_name(format!("{stem}_rdf.csv"))
                .add_filter("CSV table", &["csv"]),
            AnalysisExport::RdfPlot => plot_filters(
                dialog.set_title("Save the plot as").set_file_name(format!("{stem}_rdf.svg")),
            ),
            AnalysisExport::WulffPlot => plot_filters(
                dialog
                    .set_title("Save the crystal shape as")
                    .set_file_name(format!("{stem}_wulff.svg")),
            ),
            AnalysisExport::WulffTable => dialog
                .set_title("Save the shape's table as")
                .set_file_name(format!("{stem}_wulff.csv"))
                .add_filter("CSV table", &["csv"]),
            AnalysisExport::WulffEnergies => dialog
                .set_title("Save the surface energies as")
                .set_file_name(format!("{stem}_energies.csv"))
                .add_filter("CSV table", &["csv"]),
        };
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else { return };
        let is_plot = matches!(kind, AnalysisExport::RdfPlot | AnalysisExport::WulffPlot);
        if is_plot && PlotFormat::from_path(&path).is_none() {
            path.set_extension("svg");
        }
        let title = self.scene.structure.title.clone();
        let a = &mut self.ui.analysis;
        let write = |text: String| {
            std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
        };
        let nothing = |what: &str| Err(anyhow::anyhow!("there is no {what} to save yet"));
        let result = match kind {
            AnalysisExport::SitesCsv => match a.sites.table.clone() {
                Some(table) => write(table.csv(&title, &a.sites.overrides)),
                None => nothing("site table"),
            },
            AnalysisExport::RdfCsv => match a.rdf.rdf().cloned() {
                Some(r) => write(r.csv(&title)),
                None => nothing("distribution"),
            },
            AnalysisExport::RdfPlot => match a.rdf.rdf().cloned() {
                Some(r) => {
                    let plot = rdf::rdf_plot(&r, &a.rdf.look, a.rdf.shown_range(), &Palette::PAPER);
                    plot::write(&plot, &path)
                }
                None => nothing("plot"),
            },
            AnalysisExport::WulffPlot => match a.wulff.shape().cloned() {
                Some(shape) => {
                    let w = &a.wulff;
                    let plot = wulff::wulff_plot(
                        &shape,
                        w.lattice(),
                        w.orientation,
                        &Palette::PAPER,
                        w.labels,
                        None,
                    );
                    plot::write_sized(&plot, &path, plot::SQUARE_FILE_SIZE)
                }
                None => nothing("shape"),
            },
            AnalysisExport::WulffTable => match a.wulff.shape().cloned() {
                Some(shape) => write(shape.table_csv(&title, a.wulff.unit)),
                None => nothing("shape"),
            },
            AnalysisExport::WulffEnergies => {
                write(mergen3d_analysis::wulff::energies_csv(&a.wulff.families, a.wulff.unit))
            }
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
