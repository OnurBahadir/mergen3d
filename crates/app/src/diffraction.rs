//! The DIFFRACTION tab's model (Phase 6a): settings, the patterns
//! computed in the background, the measured overlay, and the plots and
//! tables the screen, the files and the command line share.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Arc, mpsc};

use anyhow::{Context as _, Result};
use mergen3d_analysis::profile::{self, Shape};
use mergen3d_analysis::{
    Anode, Measured, Pattern, Probe, Radiation, SaedPattern, SaedSettings, Settings, hkl_text,
    powder_pattern, saed,
};
use mergen3d_core::Structure;

use crate::plot::{self, Color, Layer, Mark, Plot};

/// What the tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Powder,
    Table,
    Electron,
}

/// The beam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Anode(Anode),
    XRay(f64),
    Neutron(f64),
}

impl Source {
    pub fn radiation(self, doublet: bool) -> Radiation {
        match self {
            Source::Anode(anode) => Radiation::anode(anode, doublet),
            Source::XRay(wavelength) => Radiation::xray(wavelength),
            Source::Neutron(wavelength) => Radiation::neutron(wavelength),
        }
    }
}

/// Everything a computation depends on besides the structure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inputs {
    pub source: Source,
    /// Kα2 with an anode.
    pub doublet: bool,
    pub two_theta: [f64; 2],
    pub thermal: bool,
    pub saed: SaedSettings,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            source: Source::Anode(Anode::Cu),
            doublet: true,
            two_theta: [5.0, 90.0],
            thermal: true,
            saed: SaedSettings::default(),
        }
    }
}

impl Inputs {
    pub fn settings(&self, rotations: Vec<[[i32; 3]; 3]>) -> Settings {
        Settings {
            radiation: self.source.radiation(self.doublet),
            two_theta: self.two_theta,
            thermal: self.thermal,
            rotations,
        }
    }
}

/// A measured pattern and the file it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredFile {
    pub name: String,
    pub data: Measured,
}

impl MeasuredFile {
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let text = String::from_utf8_lossy(&bytes);
        let data = Measured::parse(&text).with_context(|| path.display().to_string())?;
        let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        Ok(Self { name, data })
    }
}

/// What a background computation returns.
#[derive(Debug)]
struct Output {
    pattern: Result<Pattern, String>,
    saed: Result<SaedPattern, String>,
}

/// Step of the broadened curve, degrees of 2θ.
pub const STEP: f64 = 0.01;

/// Identity of a structure: its allocation (edits make a new one).
fn identity(structure: &Arc<Structure>) -> usize {
    Arc::as_ptr(structure) as usize
}

/// The tab's state.
#[derive(Debug)]
pub struct Diffraction {
    pub view: View,
    pub inputs: Inputs,
    pub shape: Shape,
    /// Curve step, degrees.
    pub step: f64,
    pub show_curve: bool,
    pub show_sticks: bool,
    pub show_labels: bool,
    pub show_measured: bool,
    pub measured: Option<MeasuredFile>,
    /// Zoomed 2θ range of the powder plot.
    pub zoom: Option<[f64; 2]>,
    /// Half width of the electron pattern shown, Å⁻¹.
    pub saed_zoom: Option<f64>,
    /// Peak picked in the table or the plot.
    pub selected: Option<usize>,
    structure: Option<Arc<Structure>>,
    rotations: Vec<[[i32; 3]; 3]>,
    pub pattern: Option<Result<Arc<Pattern>, String>>,
    pub saed: Option<Result<Arc<SaedPattern>, String>>,
    curve: Arc<Vec<[f64; 2]>>,
    curve_for: Option<(Shape, f64, [f64; 2])>,
    computed_for: Option<(usize, Inputs)>,
    job: Option<((usize, Inputs), mpsc::Receiver<Output>)>,
}

impl Default for Diffraction {
    fn default() -> Self {
        Self {
            view: View::Powder,
            inputs: Inputs::default(),
            shape: Shape::default(),
            step: STEP,
            show_curve: true,
            show_sticks: true,
            show_labels: true,
            show_measured: true,
            measured: None,
            zoom: None,
            saed_zoom: None,
            selected: None,
            structure: None,
            rotations: Vec::new(),
            pattern: None,
            saed: None,
            curve: Arc::new(Vec::new()),
            curve_for: None,
            computed_for: None,
            job: None,
        }
    }
}

impl Diffraction {
    /// The structure shown, with the rotations of its space group.
    pub fn set_structure(&mut self, structure: Arc<Structure>, rotations: Vec<[[i32; 3]; 3]>) {
        let same = self.structure.as_ref().is_some_and(|s| identity(s) == identity(&structure));
        self.structure = Some(structure);
        self.rotations = rotations;
        if !same {
            self.selected = None;
        }
    }

    pub fn has_crystal(&self) -> bool {
        self.structure.as_ref().is_some_and(|s| s.is_periodic())
    }

    /// Starts a computation when the structure or the inputs changed and
    /// takes a finished one; true while one runs.
    pub fn update(&mut self) -> bool {
        if let Some((key, receiver)) = &self.job {
            match receiver.try_recv() {
                Ok(output) => {
                    self.computed_for = Some(*key);
                    self.pattern = Some(output.pattern.map(Arc::new));
                    self.saed = Some(output.saed.map(Arc::new));
                    self.curve_for = None;
                    self.job = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        let Some(structure) = self.structure.clone() else { return false };
        let key = (identity(&structure), self.inputs);
        // One computation at a time: while a field is dragged, the newest
        // inputs start when the running one ends.
        if self.computed_for != Some(key) && self.job.is_none() {
            let settings = self.inputs.settings(self.rotations.clone());
            let electron = self.inputs.saed;
            let (sender, receiver) = mpsc::channel();
            let spawned =
                std::thread::Builder::new().name("mergen3d-diffraction".into()).spawn(move || {
                    let output = Output {
                        pattern: powder_pattern(&structure, &settings).map_err(|e| e.to_string()),
                        saed: saed(&structure, &electron).map_err(|e| e.to_string()),
                    };
                    let _ = sender.send(output);
                });
            match spawned {
                Ok(_) => self.job = Some((key, receiver)),
                Err(error) => {
                    self.pattern = Some(Err(error.to_string()));
                    self.computed_for = Some(key);
                }
            }
        }
        self.job.is_some()
    }

    pub fn job_running(&self) -> bool {
        self.job.is_some()
    }

    /// The computed pattern, if the last computation succeeded.
    pub fn powder(&self) -> Option<&Arc<Pattern>> {
        self.pattern.as_ref().and_then(|p| p.as_ref().ok())
    }

    /// The broadened curve over the computed range, made again when the
    /// shape changed.
    pub fn curve(&mut self) -> Arc<Vec<[f64; 2]>> {
        let Some(pattern) = self.powder().cloned() else { return Arc::new(Vec::new()) };
        let key = (self.shape, self.step, pattern.two_theta);
        if self.curve_for != Some(key) {
            self.curve =
                Arc::new(profile::curve(&pattern, &self.shape, pattern.two_theta, self.step));
            self.curve_for = Some(key);
        }
        self.curve.clone()
    }

    /// The 2θ range shown.
    pub fn shown_range(&self) -> [f64; 2] {
        self.zoom.unwrap_or(self.inputs.two_theta)
    }

    /// What the powder plot shows.
    pub fn look(&self) -> PowderLook {
        PowderLook {
            curve: self.show_curve,
            sticks: self.show_sticks,
            labels: self.show_labels,
            measured: self.show_measured,
            selected: self.selected,
        }
    }

    /// The plot of the view shown, colored for paper; none for the table
    /// or before a result.
    pub fn paper_plot(&mut self) -> Option<Plot> {
        match self.view {
            View::Powder => {
                let pattern = self.powder()?.clone();
                let curve = self.curve();
                let look = PowderLook { selected: None, ..self.look() };
                let range = self.shown_range();
                Some(powder_plot(
                    &pattern,
                    &curve,
                    self.measured.as_ref(),
                    range,
                    look,
                    &Palette::PAPER,
                ))
            }
            View::Electron => {
                let pattern = self.saed.as_ref()?.as_ref().ok()?.clone();
                let half = self.saed_zoom.unwrap_or_else(|| saed_half(&pattern, plot::FILE_SIZE));
                Some(saed_plot(&pattern, half, &Palette::PAPER, self.show_labels, plot::FILE_SIZE))
            }
            View::Table => None,
        }
    }
}

/// Writes the files the command line asks for, of `structure` (with the
/// rotations of its space group), and prints where.
pub fn write_requested(
    structure: &Structure,
    rotations: Vec<[[i32; 3]; 3]>,
    args: &crate::cli::DiffractionArgs,
) -> Result<()> {
    let write = |path: &Path, text: String| {
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    };
    let title = &structure.title;
    if args.writes_powder() {
        let measured = args.measured.as_deref().map(MeasuredFile::read).transpose()?;
        let started = std::time::Instant::now();
        let pattern = powder_pattern(structure, &args.inputs.settings(rotations))
            .context("powder diffraction")?;
        let ms = started.elapsed().as_secs_f64() * 1e3;
        if !pattern.missing.is_empty() {
            tracing::warn!("{}", missing_text(&pattern.missing));
        }
        println!(
            "  powder pattern: {} peaks from {} reflections, {}, 2θ {}–{}°, in {ms:.0} ms",
            pattern.peaks.len(),
            pattern.reflections,
            pattern.radiation.describe(),
            pattern.two_theta[0],
            pattern.two_theta[1]
        );
        if let Some(path) = &args.peaks {
            write(path, pattern.peaks_csv(title))?;
            println!("  peaks: {}", path.display());
        }
        let curve = profile::curve(&pattern, &args.shape, pattern.two_theta, args.step);
        if let Some(path) = &args.pattern {
            write(path, profile::curve_csv(&curve, title, &pattern.radiation.describe()))?;
            println!("  pattern: {}", path.display());
        }
        if let Some(path) = &args.powder_plot {
            let look = PowderLook {
                curve: true,
                sticks: true,
                labels: true,
                measured: measured.is_some(),
                selected: None,
            };
            let plot = powder_plot(
                &pattern,
                &curve,
                measured.as_ref(),
                pattern.two_theta,
                look,
                &Palette::PAPER,
            );
            crate::plot::write(&plot, path)?;
            println!("  powder plot: {}", path.display());
        }
    }
    if args.writes_electron() {
        let started = std::time::Instant::now();
        let pattern = saed(structure, &args.inputs.saed).context("electron diffraction")?;
        let ms = started.elapsed().as_secs_f64() * 1e3;
        if !pattern.missing.is_empty() {
            tracing::warn!("{}", missing_text(&pattern.missing));
        }
        let [u, v, w] = pattern.settings.zone;
        println!(
            "  electron diffraction: {} spots along [{u} {v} {w}], in {ms:.0} ms",
            pattern.spots.len()
        );
        if let Some(path) = &args.spots {
            write(path, pattern.spots_csv(title))?;
            println!("  spots: {}", path.display());
        }
        if let Some(path) = &args.saed_plot {
            crate::plot::write(
                &saed_plot(
                    &pattern,
                    saed_half(&pattern, plot::FILE_SIZE),
                    &Palette::PAPER,
                    true,
                    plot::FILE_SIZE,
                ),
                path,
            )?;
            println!("  electron diffraction plot: {}", path.display());
        }
    }
    Ok(())
}

/// The warning about elements without scattering data.
pub fn missing_text(missing: &[mergen3d_core::Element]) -> String {
    let names: Vec<&str> = missing.iter().map(|e| e.symbol()).collect();
    format!("Left out, no scattering data: {}", names.join(", "))
}

/// Colors of the data, on screen and on paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub calculated: Color,
    pub second: Color,
    pub measured: Color,
    pub ticks: Color,
    pub labels: Color,
    pub selected: Color,
}

impl Palette {
    pub const PAPER: Palette = Palette {
        calculated: [0, 120, 116, 255],
        second: [130, 190, 186, 255],
        measured: [30, 30, 30, 255],
        ticks: [90, 90, 90, 255],
        labels: [40, 40, 40, 255],
        selected: [214, 96, 0, 255],
    };
}

/// What the powder plot shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PowderLook {
    pub curve: bool,
    pub sticks: bool,
    pub labels: bool,
    pub measured: bool,
    pub selected: Option<usize>,
}

/// Bragg ticks sit below zero, between these intensities.
const TICK_ROW: [f64; 2] = [-9.0, -3.0];
/// Peaks labeled at most.
const LABELED: usize = 40;

/// The powder pattern as a plot over `range`.
pub fn powder_plot(
    pattern: &Pattern,
    curve: &[[f64; 2]],
    measured: Option<&MeasuredFile>,
    range: [f64; 2],
    look: PowderLook,
    palette: &Palette,
) -> Plot {
    let mut layers = Vec::new();
    if look.measured
        && let Some(m) = measured
    {
        let y = m.data.normalized();
        let points = m.data.x.iter().zip(y).map(|(&x, y)| [x, y]).collect();
        layers.push(Layer {
            mark: Mark::Line { points, width: 1.0 },
            color: palette.measured,
            name: format!("measured · {}", m.name),
        });
    }
    let sticks = pattern.sticks();
    if look.sticks {
        let second: Vec<[f64; 3]> =
            sticks.iter().filter(|s| s.second).map(|s| [s.two_theta, 0.0, s.intensity]).collect();
        if !second.is_empty() {
            layers.push(Layer {
                mark: Mark::Sticks { sticks: second, width: 1.0 },
                color: palette.second,
                name: String::new(),
            });
        }
        let first =
            sticks.iter().filter(|s| !s.second).map(|s| [s.two_theta, 0.0, s.intensity]).collect();
        layers.push(Layer {
            mark: Mark::Sticks { sticks: first, width: 1.5 },
            color: palette.calculated,
            name: String::new(),
        });
    }
    if look.curve && !curve.is_empty() {
        layers.push(Layer {
            mark: Mark::Line { points: curve.to_vec(), width: 1.2 },
            color: palette.calculated,
            name: if measured.is_some() && look.measured {
                "calculated".into()
            } else {
                String::new()
            },
        });
    }
    // Bragg positions of the first line.
    let ticks = pattern.peaks.iter().map(|p| [p.two_theta, TICK_ROW[0], TICK_ROW[1]]).collect();
    layers.push(Layer {
        mark: Mark::Sticks { sticks: ticks, width: 1.0 },
        color: palette.ticks,
        name: String::new(),
    });
    if let Some(peak) = look.selected.and_then(|i| pattern.peaks.get(i)) {
        layers.push(Layer {
            mark: Mark::Sticks {
                sticks: vec![[peak.two_theta, TICK_ROW[0], peak.intensity.max(0.0)]],
                width: 2.0,
            },
            color: palette.selected,
            name: String::new(),
        });
    }
    if look.labels {
        let height = |x: f64, intensity: f64| {
            let on_curve = if look.curve { curve_at(curve, x) } else { 0.0 };
            if look.sticks { intensity.max(on_curve) } else { on_curve.max(1.0) }
        };
        let mut order: Vec<usize> = (0..pattern.peaks.len()).collect();
        order.sort_by(|&a, &b| pattern.peaks[b].intensity.total_cmp(&pattern.peaks[a].intensity));
        let labels = order
            .into_iter()
            .filter(|&i| pattern.peaks[i].intensity >= 1.0)
            .filter(|&i| (range[0]..=range[1]).contains(&pattern.peaks[i].two_theta))
            .take(LABELED)
            .map(|i| {
                let peak = &pattern.peaks[i];
                let text = hkl_text(peak.families[0].hkl, pattern.hexagonal);
                ([peak.two_theta, height(peak.two_theta, peak.intensity)], text)
            })
            .collect();
        layers.push(Layer {
            mark: Mark::Labels { labels, above: 3.0 },
            color: palette.labels,
            name: String::new(),
        });
    }
    let probe = match pattern.radiation.probe {
        Probe::XRay => "X-ray",
        Probe::Neutron => "neutron",
    };
    Plot {
        x_label: "2θ (°)".into(),
        y_label: format!("{probe} intensity (largest peak 100)"),
        x: range,
        y: [TICK_ROW[0] - 3.0, 118.0],
        equal_aspect: false,
        whole_x: false,
        y_ticks: true,
        axes: true,
        layers,
    }
}

/// The curve's value at `x`, by linear interpolation.
fn curve_at(curve: &[[f64; 2]], x: f64) -> f64 {
    let i = curve.partition_point(|p| p[0] < x);
    match (i.checked_sub(1).and_then(|j| curve.get(j)), curve.get(i)) {
        (Some(a), Some(b)) if b[0] > a[0] => a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]),
        (_, Some(b)) => b[1],
        (Some(a), None) => a[1],
        _ => 0.0,
    }
}

/// Spot radii in points: the strongest is this wide (less where spots
/// crowd), the faintest drawn at least the minimum.
const SPOT_MAX: f32 = 7.0;
const SPOT_MIN: f32 = 1.2;
/// Spots labeled at most.
const SPOT_LABELS: usize = 24;
/// Labels need spots at least this far apart, in points.
const LABEL_SPACING: f32 = 34.0;

/// The electron pattern as a plot, `half` Å⁻¹ each way from the center,
/// for a canvas of `size` points.
pub fn saed_plot(
    pattern: &SaedPattern,
    half: f64,
    palette: &Palette,
    labels: bool,
    size: [f32; 2],
) -> Plot {
    // The plot is square in data, so its shorter side (less the axes'
    // room) sets the scale, and the nearest spot the spacing of the net.
    let [w, h] = plot_area(size);
    let side = w.min(h);
    let per_g = side / (2.0 * half) as f32;
    let nearest = pattern.spots.iter().map(|s| 1.0 / s.d).fold(f64::INFINITY, f64::min);
    let spacing = if nearest.is_finite() { nearest as f32 * per_g } else { f32::INFINITY };
    let largest = SPOT_MAX.min(0.38 * spacing).max(SPOT_MIN);
    let radius = |intensity: f64| (largest * (intensity / 100.0).sqrt() as f32).max(SPOT_MIN);
    let mut discs: Vec<([f64; 2], f32)> =
        pattern.spots.iter().map(|s| (s.position, radius(s.intensity))).collect();
    discs.push(([0.0, 0.0], largest + 1.5));
    let mut layers =
        vec![Layer { mark: Mark::Discs { discs }, color: palette.calculated, name: String::new() }];
    if labels && spacing >= LABEL_SPACING {
        let mut order: Vec<usize> = (0..pattern.spots.len()).collect();
        // Nearest first, then strongest: the small indices name the net.
        order.sort_by(|&a, &b| {
            let (sa, sb) = (&pattern.spots[a], &pattern.spots[b]);
            (1.0 / sa.d).total_cmp(&(1.0 / sb.d)).then(sb.intensity.total_cmp(&sa.intensity))
        });
        // The inner spots name the net; outer labels would only crowd it.
        let labels = order
            .into_iter()
            .filter(|&i| {
                pattern.spots[i].intensity >= 0.5 && 1.0 / pattern.spots[i].d <= 0.6 * half
            })
            .take(SPOT_LABELS)
            .map(|i| {
                let s = &pattern.spots[i];
                (s.position, hkl_text(s.hkl, pattern.hexagonal))
            })
            .collect();
        layers.push(Layer {
            mark: Mark::Labels { labels, above: largest + 2.0 },
            color: palette.labels,
            name: String::new(),
        });
    }
    let [u, v, w] = pattern.settings.zone;
    Plot {
        x_label: format!("g (Å⁻¹), x along {}", hkl_text(pattern.x_hkl, pattern.hexagonal)),
        y_label: format!(
            "zone [{u} {v} {w}] · {} kV · λL = {:.2} Å·mm",
            pattern.settings.voltage, pattern.camera_constant
        ),
        x: [-half, half],
        y: [-half, half],
        equal_aspect: true,
        whole_x: false,
        y_ticks: true,
        axes: true,
        layers,
    }
}

/// The default half width of the electron pattern on a canvas of `size`
/// points: the fifth nearest spot's distance × 2.6, so a few rings show;
/// less on a long canvas, so its long side does not run far past the
/// reach, but always past the nearest spots.
pub fn saed_half(pattern: &SaedPattern, size: [f32; 2]) -> f64 {
    // The spots come nearest first.
    let g: Vec<f64> = pattern.spots.iter().map(|s| 1.0 / s.d).collect();
    let near = g.get(4.min(g.len().saturating_sub(1))).copied().unwrap_or(1.0);
    let g_max = pattern.settings.g_max;
    let [w, h] = plot_area(size);
    let aspect = f64::from(w.max(h) / w.min(h));
    let first = g.first().copied().unwrap_or(1.0);
    (near * 2.6).min(g_max).min((g_max / aspect).max(1.3 * first))
}

/// The room a plot of `size` points leaves its data, about: less the
/// tick labels and the axis labels.
fn plot_area(size: [f32; 2]) -> [f32; 2] {
    [(size[0] - 70.0).max(20.0), (size[1] - 50.0).max(20.0)]
}

/// The peak table as tab-separated text, for the clipboard.
pub fn table_text(pattern: &Pattern) -> String {
    let mut out = String::from("2theta\td (A)\th k l\tm\t|F|\tI\n");
    for peak in &pattern.peaks {
        for family in &peak.families {
            let _ = writeln!(
                out,
                "{:.4}\t{:.5}\t{}\t{}\t{:.3}\t{:.3}",
                peak.two_theta,
                peak.d,
                hkl_text(family.hkl, pattern.hexagonal),
                family.multiplicity,
                family.f,
                family.intensity
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::{Element, Lattice, LatticeParameters};

    fn silicon() -> Arc<Structure> {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.431)).unwrap();
        let mut s = Structure::crystal("Si", lattice);
        s.sites.push(mergen3d_core::Site::new("Si", Element::from_symbol("Si").unwrap()));
        for base in [[0.0, 0.0, 0.0], [0.25, 0.25, 0.25]] {
            for f in [[0.0, 0.0, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]] {
                let p = glam::DVec3::from(std::array::from_fn::<f64, 3, _>(|i| base[i] + f[i]));
                s.atoms.push(lattice.to_cartesian(p), Element::from_symbol("Si").unwrap(), 1.0, 0);
            }
        }
        Arc::new(s)
    }

    #[test]
    fn a_structure_is_computed_in_the_background_once() {
        let mut d = Diffraction::default();
        assert!(!d.update(), "nothing to compute without a structure");
        d.set_structure(silicon(), Vec::new());
        while d.update() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let pattern = d.powder().unwrap().clone();
        assert_eq!(pattern.peaks[0].families[0].hkl, [1, 1, 1]);
        assert!(!d.update(), "the same inputs are not computed again");
        let curve = d.curve();
        assert!(curve.len() > 8000);
        d.inputs.source = Source::Neutron(1.54);
        assert!(d.update(), "new inputs start a computation");
    }

    #[test]
    fn the_powder_plot_labels_the_strongest_peaks() {
        let structure = silicon();
        let settings = Inputs::default().settings(Vec::new());
        let pattern = powder_pattern(&structure, &settings).unwrap();
        let curve = profile::curve(&pattern, &Shape::default(), pattern.two_theta, 0.01);
        let look = PowderLook {
            curve: true,
            sticks: true,
            labels: true,
            measured: false,
            selected: Some(0),
        };
        let plot = powder_plot(&pattern, &curve, None, [5.0, 90.0], look, &Palette::PAPER);
        let Some(Mark::Labels { labels, .. }) = plot.layers.iter().map(|l| &l.mark).next_back()
        else {
            panic!("labels come last");
        };
        assert_eq!(labels[0].1, "1 1 1");
        assert!((labels[0].0[1] - 100.0).abs() < 1.0);
    }
}
