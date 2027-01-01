//! The ANALYSIS tab's model (Phase 6b): site measures, radial
//! distributions and Wulff shapes of the shown structure, and the shown
//! trajectory as a molecular-dynamics run (Phase 7e). Sites and
//! distributions are computed in the background and again after edits;
//! Wulff shapes are quick and follow their table at once.

pub mod md;
pub mod rdf;
pub mod sites;
pub mod wulff;

use std::sync::Arc;

use mergen3d_core::Structure;

use crate::plot;
use crate::scene::Scene;

/// What the tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Sites,
    Rdf,
    Wulff,
    Md,
}

/// Identity of a structure: its allocation (edits make a new one).
pub(crate) fn identity(structure: &Arc<Structure>) -> usize {
    Arc::as_ptr(structure) as usize
}

/// Distinct colors for curves and faces, in the order series take them:
/// light ones for the window, darker ones for white paper.
pub const SERIES_SCREEN: [plot::Color; 8] = [
    [255, 159, 69, 255],
    [122, 162, 247, 255],
    [158, 206, 106, 255],
    [247, 118, 142, 255],
    [224, 175, 104, 255],
    [187, 154, 247, 255],
    [125, 207, 255, 255],
    [230, 230, 120, 255],
];
pub const SERIES_PAPER: [plot::Color; 8] = [
    [214, 96, 23, 255],
    [44, 98, 196, 255],
    [72, 140, 40, 255],
    [196, 48, 84, 255],
    [150, 106, 20, 255],
    [124, 76, 188, 255],
    [24, 140, 170, 255],
    [120, 120, 30, 255],
];

/// Colors of the data: the window's or the paper's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub series: &'static [plot::Color; 8],
    /// The total distribution.
    pub total: plot::Color,
    /// Edges and labels of the crystal shape.
    pub ink: plot::Color,
    pub muted: plot::Color,
}

impl Palette {
    pub const PAPER: Palette = Palette {
        series: &SERIES_PAPER,
        total: [20, 20, 20, 255],
        ink: [30, 30, 30, 255],
        muted: [110, 110, 110, 255],
    };

    pub fn color(&self, index: usize) -> plot::Color {
        self.series[index % self.series.len()]
    }
}

/// The tab's state.
#[derive(Debug)]
pub struct AnalysisTab {
    pub view: View,
    pub sites: sites::Sites,
    pub rdf: rdf::RdfView,
    pub wulff: wulff::WulffView,
    pub md: md::MdView,
}

impl Default for AnalysisTab {
    fn default() -> Self {
        Self {
            view: View::Sites,
            sites: sites::Sites::default(),
            rdf: rdf::RdfView::default(),
            wulff: wulff::WulffView::default(),
            md: md::MdView::default(),
        }
    }
}

impl AnalysisTab {
    /// The scene shown: its structure, bonds and symmetry.
    pub fn set_scene(&mut self, scene: &Scene) {
        self.sites.set_scene(scene);
        self.rdf.set_structure(scene.structure.clone());
        self.wulff.set_crystal(scene.structure.lattice, scene.rotations.clone());
    }

    /// Starts and takes the background work of the view shown; true while
    /// some runs.
    pub fn update(&mut self) -> bool {
        match self.view {
            View::Sites => self.sites.update(),
            View::Rdf => self.rdf.update(),
            View::Wulff => {
                self.wulff.update();
                false
            }
            View::Md => self.md.update(),
        }
    }
}

/// Writes the files the command line asks for, of `scene` (the first
/// structure after the edits), and prints where.
pub fn write_requested(scene: &Scene, args: &crate::cli::AnalysisArgs) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let write = |path: &std::path::Path, text: String| {
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    };
    let title = &scene.structure.title;
    let ms = |start: std::time::Instant| start.elapsed().as_secs_f64() * 1e3;
    if let Some(path) = &args.sites {
        let start = std::time::Instant::now();
        let n = scene.atom_count() as u32;
        let classes: Vec<u32> = (0..n).map(|a| scene.equivalence_class(a)).collect();
        let wyckoff = sites::Wyckoff::of(scene);
        let table = sites::site_table(&scene.structure, &scene.bonds, &classes, &wyckoff, args.gga);
        if let Some(error) = &table.estimate_error {
            tracing::warn!("oxidation states not estimated: {error}");
        }
        let elapsed = ms(start);
        write(path, table.csv(title, &Default::default()))?;
        println!("  sites: {} rows in {elapsed:.0} ms, {}", table.rows.len(), path.display());
    }
    if args.rdf.is_some() || args.rdf_plot.is_some() {
        let start = std::time::Instant::now();
        let rdf = mergen3d_analysis::rdf(&scene.structure, &args.rdf_settings)
            .context("radial distribution")?;
        println!(
            "  radial distribution: {} partials to {} Å in {:.0} ms",
            rdf.partials.len(),
            rdf.settings.r_max,
            ms(start)
        );
        if let Some(path) = &args.rdf {
            write(path, rdf.csv(title))?;
            println!("  radial distribution table: {}", path.display());
        }
        if let Some(path) = &args.rdf_plot {
            let look = rdf::RdfLook {
                total: true,
                partials: rdf_partials(&rdf, &args.rdf_pairs),
                running: args.rdf_running,
            };
            let plot = rdf::rdf_plot(&rdf, &look, [0.0, rdf.settings.r_max], &Palette::PAPER);
            plot::write(&plot, path)?;
            println!("  radial distribution plot: {}", path.display());
        }
    }
    if args.wulff_plot.is_some() || args.wulff_table.is_some() {
        let lattice = scene.structure.lattice.context("a Wulff shape needs a crystal")?;
        let start = std::time::Instant::now();
        let shape = mergen3d_analysis::wulff_shape(&lattice, &args.wulff, &scene.rotations)
            .context("Wulff shape")?;
        println!(
            "  Wulff shape: {} faces in {:.1} ms, shape factor {:.4}, weighted energy {:.4}",
            shape.facets.len(),
            ms(start),
            shape.shape_factor,
            shape.weighted_energy
        );
        let unit = args.wulff_unit.unwrap_or_default();
        if let Some(path) = &args.wulff_table {
            write(path, shape.table_csv(title, unit))?;
            println!("  Wulff table: {}", path.display());
        }
        if let Some(path) = &args.wulff_plot {
            let view = wulff::WulffView::default();
            let plot = wulff::wulff_plot(
                &shape,
                Some(&lattice),
                view.orientation,
                &Palette::PAPER,
                true,
                None,
            );
            plot::write_sized(&plot, path, plot::SQUARE_FILE_SIZE)?;
            println!("  Wulff plot: {}", path.display());
        }
    }
    Ok(())
}

/// Indices of the partials named in `pairs` (either order), or the panel's
/// first choice when none are named.
pub fn rdf_partials(
    rdf: &mergen3d_analysis::Rdf,
    pairs: &[(mergen3d_core::Element, mergen3d_core::Element)],
) -> std::collections::BTreeSet<usize> {
    if pairs.is_empty() {
        return rdf::default_partials(rdf);
    }
    rdf.partials
        .iter()
        .enumerate()
        .filter(|(_, p)| pairs.iter().any(|&(a, b)| (p.a, p.b) == (a, b) || (p.a, p.b) == (b, a)))
        .map(|(i, _)| i)
        .collect()
}
