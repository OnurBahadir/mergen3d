//! The Analysis panel's files: surface energies in; site tables, radial
//! distributions and crystal shapes out.

use anyhow::Context as _;

use super::Running;
use crate::analysis::md::{MdView, Page};
use crate::analysis::{Palette, View, rdf, wulff};
use crate::cli::AnalysisArgs;
use crate::plot::{self, PlotFormat};
use crate::ui::{AnalysisExport, Tab};

/// Writes the plot of the MD page shown, as it is zoomed.
fn save_md_plot(md: &mut MdView, path: &std::path::Path) -> anyhow::Result<()> {
    let axis = md.axis().context("the run is not read yet")?;
    match md.page {
        Page::Time => {
            let shown = md.zoom.unwrap_or(axis.span());
            plot::write_stack(&md.time_plots(&axis, shown, &Palette::PAPER), path)
        }
        Page::Msd => {
            let plot = md.msd_plot(&axis, &Palette::PAPER).context("there is no plot yet")?;
            plot::write(&plot, path)
        }
        Page::Rdf => {
            let Some(Ok((mean, _))) = &md.rdf else { anyhow::bail!("there is no plot yet") };
            let range = md.rdf_zoom.unwrap_or([0.0, mean.settings.r_max]);
            plot::write(&rdf::rdf_plot(mean, &md.rdf_look, range, &Palette::PAPER), path)
        }
    }
}

impl Running {
    /// What the files of the MD page shown are named after.
    fn md_name(&self) -> &'static str {
        match self.ui.analysis.md.page {
            Page::Time => "md",
            Page::Msd => "msd",
            Page::Rdf => "md_rdf",
        }
    }

    /// Brings the Analysis panel to the front with `view`.
    pub(super) fn show_analysis(&mut self, view: View) {
        self.ui.analysis.view = view;
        self.show_panel(Tab::Analysis);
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
        if args.writes_steps() {
            let written = match &self.ui.calculation {
                Some(panel) => crate::calculation::write_requested(panel, args),
                None => Err(anyhow::anyhow!("--steps needs a program's output file")),
            };
            if let Err(error) = written {
                tracing::error!("{error:#}");
            }
        }
        self.sync_md();
        self.ui.analysis.md.apply_args(args);
        if args.writes_md()
            && let Err(error) = self.write_md_requested(args)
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
            AnalysisExport::MdCsv => dialog
                .set_title("Save the table as")
                .set_file_name(format!("{stem}_{}.csv", self.md_name()))
                .add_filter("CSV table", &["csv"]),
            AnalysisExport::MdPlot => plot_filters(
                dialog
                    .set_title("Save the plot as")
                    .set_file_name(format!("{stem}_{}.svg", self.md_name())),
            ),
        };
        if let Some(folder) = self.dialog_folder() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else { return };
        let is_plot = matches!(
            kind,
            AnalysisExport::RdfPlot | AnalysisExport::WulffPlot | AnalysisExport::MdPlot
        );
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
            AnalysisExport::MdCsv => {
                let text = match a.md.page {
                    Page::Time => a.md.time_csv(),
                    Page::Msd => a.md.msd_csv(),
                    Page::Rdf => a.md.rdf_csv(),
                };
                text.map_or_else(|| nothing("table"), write)
            }
            AnalysisExport::MdPlot => save_md_plot(&mut a.md, &path),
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
