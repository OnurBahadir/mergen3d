//! The calculation of a tab opened from a program's output file, as the
//! CALCULATION tab shows it: the values of every step, their plots, and the
//! table and plot saved.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;

use anyhow::Context as _;
use mergen3d_io::calculation::HARTREE;
use mergen3d_io::{Calculation, Trajectory};

use crate::analysis::Palette;
use crate::plot::{self, Layer, Mark, Plot};
use crate::project;

/// Steps up to which the plots mark each one with a dot.
const MARKED_STEPS: usize = 80;

/// A value of every step that is plotted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StepValue {
    Energy,
    Force,
    Pressure,
    Moment,
    Temperature,
}

impl StepValue {
    pub const ALL: [Self; 5] =
        [Self::Energy, Self::Force, Self::Pressure, Self::Moment, Self::Temperature];

    pub fn name(self) -> &'static str {
        match self {
            Self::Energy => "Energy",
            Self::Force => "Largest force",
            Self::Pressure => "Pressure",
            Self::Moment => "Moment",
            Self::Temperature => "Temperature",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Energy => "eV",
            Self::Force => "eV/Å",
            Self::Pressure => "GPa",
            Self::Moment => "µB",
            Self::Temperature => "K",
        }
    }

    /// For projects.
    pub fn key(self) -> &'static str {
        match self {
            Self::Energy => "energy",
            Self::Force => "force",
            Self::Pressure => "pressure",
            Self::Moment => "moment",
            Self::Temperature => "temperature",
        }
    }

    /// The value as the table writes it.
    pub fn format(self, value: f64) -> String {
        match self {
            Self::Energy => format!("{value:.6}"),
            Self::Force => format!("{value:.4}"),
            Self::Pressure => format!("{value:.3}"),
            Self::Moment => format!("{value:.3}"),
            Self::Temperature => format!("{value:.1}"),
        }
    }
}

/// The values of one step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row {
    pub energy: Option<f64>,
    /// The energy less that of the step before.
    pub change: Option<f64>,
    pub free_energy: Option<f64>,
    /// The largest force on an atom free to move, and the atom.
    pub force: Option<(f64, usize)>,
    pub pressure: Option<f64>,
    pub moment: Option<f64>,
    pub temperature: Option<f64>,
    pub scf: Option<u32>,
    pub scf_converged: Option<bool>,
}

impl Row {
    pub fn get(&self, value: StepValue) -> Option<f64> {
        match value {
            StepValue::Energy => self.energy,
            StepValue::Force => self.force.map(|f| f.0),
            StepValue::Pressure => self.pressure,
            StepValue::Moment => self.moment,
            StepValue::Temperature => self.temperature,
        }
    }
}

/// The values of every step of `calculation`.
pub fn rows(calculation: &Calculation) -> Vec<Row> {
    let mut before = None;
    calculation
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            let previous = std::mem::replace(&mut before, step.energy);
            Row {
                energy: step.energy,
                change: step.energy.zip(previous).map(|(e, p)| e - p),
                free_energy: step.free_energy,
                force: calculation.largest_force(i),
                pressure: step.pressure(),
                moment: step.moment(),
                temperature: step.temperature,
                scf: step.scf,
                scf_converged: step.scf_converged,
            }
        })
        .collect()
}

/// The calculation of a tab, as the CALCULATION tab shows it.
#[derive(Clone, Debug)]
pub struct CalculationPanel {
    pub calculation: Arc<Calculation>,
    /// The steps as a trajectory, when there are several.
    pub trajectory: Option<Arc<Trajectory>>,
    pub rows: Arc<Vec<Row>>,
    /// What is plotted, of what the file gives.
    pub plotted: BTreeSet<StepValue>,
    /// The step shown last, to come back to after a mode.
    pub step: usize,
    /// Steps of the plots shown; all if `None`.
    pub zoom: Option<[f64; 2]>,
    /// Points the plots keep for the numbers of their y axes.
    pub margin: f32,
    /// The step the table last moved into view.
    pub followed: Option<usize>,
}

impl CalculationPanel {
    pub fn new(calculation: Arc<Calculation>, trajectory: Option<Arc<Trajectory>>) -> Self {
        Self {
            rows: Arc::new(rows(&calculation)),
            step: calculation.opening_step(),
            plotted: BTreeSet::from([StepValue::Energy, StepValue::Force]),
            trajectory,
            calculation,
            zoom: None,
            margin: 0.0,
            followed: None,
        }
    }

    /// What the file gives for at least one step.
    pub fn given(&self) -> Vec<StepValue> {
        let has = |q: &StepValue| self.rows.iter().any(|row| row.get(*q).is_some());
        StepValue::ALL.into_iter().filter(has).collect()
    }

    /// The steps' numbers, from the first to the last, with a little room
    /// for their marks.
    pub fn span(&self) -> [f64; 2] {
        let last = self.rows.len().max(2) as f64;
        let room = 0.012 * (last - 1.0);
        [1.0 - room, last + room]
    }

    /// The plots of what is picked, one per value, over steps `shown`.
    pub fn plots(&self, shown: [f64; 2], palette: &Palette) -> Vec<Plot> {
        let picked = self.given().into_iter().filter(|q| self.plotted.contains(q));
        picked.map(|q| plot_of(&self.rows, q, shown, palette)).collect()
    }

    /// The table as CSV.
    pub fn csv(&self) -> String {
        let c = &self.calculation;
        let mut out = format!("# {}: {}\n", c.program_text(), c.atoms.title);
        for setting in &c.settings {
            let _ = writeln!(out, "# {}: {}", setting.name, setting.value);
        }
        let _ = writeln!(out, "# {}", c.outcome());
        let mut names = vec!["step".to_owned()];
        let given = self.given();
        for value in &given {
            names.push(format!("{}_{}", value.key(), ascii_unit(*value)));
            if *value == StepValue::Energy {
                names.push("energy_change_eV".into());
                names.push("free_energy_eV".into());
            }
        }
        names.push("scf_iterations".into());
        names.push("scf_converged".into());
        out.push_str(&names.join(","));
        out.push('\n');
        let number = |x: Option<f64>| x.map_or_else(String::new, |x| format!("{x}"));
        for (i, row) in self.rows.iter().enumerate() {
            let mut cells = vec![(i + 1).to_string()];
            for &value in &given {
                cells.push(number(row.get(value)));
                if value == StepValue::Energy {
                    // No digits the energies do not have.
                    cells.push(row.change.map_or_else(String::new, |x| format!("{x:.9}")));
                    cells.push(number(row.free_energy));
                }
            }
            cells.push(row.scf.map_or_else(String::new, |n| n.to_string()));
            cells.push(row.scf_converged.map_or_else(String::new, |c| c.to_string()));
            out.push_str(&cells.join(","));
            out.push('\n');
        }
        out
    }

    /// Writes the table (`.csv`) or the plots (`.svg`, `.pdf`, `.png`) to
    /// `path`.
    pub fn write(&self, path: &Path) -> anyhow::Result<()> {
        if plot::PlotFormat::from_path(path).is_none() {
            return std::fs::write(path, self.csv())
                .with_context(|| format!("writing {}", path.display()));
        }
        anyhow::ensure!(self.rows.len() > 1, "the file has one step, which makes no plot");
        let plots = self.plots(self.zoom.unwrap_or(self.span()), &Palette::PAPER);
        anyhow::ensure!(!plots.is_empty(), "the file gives nothing to plot");
        plot::write_stack(&plots, path)
    }
}

/// A unit in plain letters, for the names of columns.
fn ascii_unit(value: StepValue) -> &'static str {
    match value {
        StepValue::Energy => "eV",
        StepValue::Force => "eV_per_A",
        StepValue::Pressure => "GPa",
        StepValue::Moment => "muB",
        StepValue::Temperature => "K",
    }
}

fn plot_of(rows: &[Row], value: StepValue, shown: [f64; 2], palette: &Palette) -> Plot {
    let points: Vec<[f64; 2]> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| Some([(i + 1) as f64, row.get(value)?]))
        .collect();
    let inside = points.iter().filter(|p| p[0] >= shown[0] && p[0] <= shown[1]);
    let (mut low, mut high) =
        inside.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p[1]), b.max(p[1])));
    if low > high {
        (low, high) = (0.0, 1.0);
    }
    // A force counts from zero, which it is to come down to.
    if value == StepValue::Force {
        low = 0.0;
    }
    // A force that vanishes, as by symmetry, is no reason to look closer.
    if value == StepValue::Force {
        high = high.max(1e-3);
    }
    let room = if high > low { 0.06 * (high - low) } else { 1e-3 * high.abs().max(1e-3) };
    let bottom = if value == StepValue::Force { 0.0 } else { low - room };
    let color = match value {
        StepValue::Energy => palette.total,
        other => palette.color(other as usize - 1),
    };
    let mut layers = vec![Layer {
        mark: Mark::Line { points: points.clone(), width: 1.3 },
        color,
        name: String::new(),
    }];
    if rows.len() <= MARKED_STEPS {
        let discs = points.into_iter().map(|p| (p, 2.2)).collect();
        layers.push(Layer { mark: Mark::Discs { discs }, color, name: String::new() });
    }
    Plot {
        x_label: "Step".into(),
        y_label: format!("{} ({})", value.name(), value.unit()),
        x: shown,
        y: [bottom, high + room],
        equal_aspect: false,
        whole_x: true,
        y_ticks: true,
        axes: true,
        layers,
    }
}

/// An energy in hartree, for the programs whose users count in it.
pub fn hartree(ev: f64) -> String {
    format!("{:.8} Eh", ev / HARTREE)
}

/// Writes the files of the steps the command line asks for.
pub fn write_requested(
    panel: &CalculationPanel,
    args: &crate::cli::AnalysisArgs,
) -> anyhow::Result<()> {
    for (path, what) in [(&args.steps, "table"), (&args.steps_plot, "plot")] {
        if let Some(path) = path {
            panel.write(path)?;
            println!("  {what} of the steps: {}", path.display());
        }
    }
    Ok(())
}

/// The calculation in a few words, for the command line.
pub fn summary(calculation: &Calculation) -> String {
    let steps = calculation.steps.len();
    let mut out = format!(
        "{}, {}, {steps} step{}; {}",
        calculation.program_text(),
        calculation.task.name().to_lowercase(),
        if steps == 1 { "" } else { "s" },
        calculation.outcome()
    );
    if let Some(energy) = calculation.steps[calculation.opening_step()].energy {
        let _ = write!(out, "; E = {energy:.6} eV");
    }
    if let Some(modes) = &calculation.modes {
        let _ = write!(out, "; {} vibrational modes", modes.frequencies.len());
    }
    out
}

/// Opens again the output file a project's tab shows; what fails is noted.
pub fn reopen(opened: &mut project::Opened) -> Option<Arc<Calculation>> {
    let path = opened.rest.calculation.as_ref()?.path.clone();
    match Calculation::open(&path) {
        Ok(calculation) => Some(Arc::new(calculation)),
        Err(error) => {
            opened.rest.notes.push(format!(
                "the output file {} could not be opened ({error}): the structure is shown as saved",
                path.display()
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Calculation {
        Calculation::read_str(&sample_text()).expect("the sample is read")
    }

    /// A relaxation of H2 by FHI-aims in three steps, the second without
    /// forces, as its output tells it.
    fn sample_text() -> String {
        let mut text = String::from(
            "          Invoking FHI-aims ...\n\
             \x20         FHI-aims version      : 240507\n\
             \x20 The structure contains        2 atoms,  and a total of          2.000 electrons.\n\
             \x20 Input geometry:\n\
             \x20 | No unit cell requested.\n\
             \x20 | Atomic structure:\n\
             \x20 |       Atom                x [A]            y [A]            z [A]\n\
             \x20 |    1: Species H             0.00000000        0.00000000        0.00000000\n\
             \x20 |    2: Species H             0.00000000        0.00000000        0.80000000\n",
        );
        for (k, (z, energy, force)) in
            [(0.80, -31.0, Some(1.5)), (0.76, -31.5, None), (0.74, -31.6, Some(0.004))]
                .into_iter()
                .enumerate()
        {
            if k > 0 {
                let _ = write!(
                    text,
                    "  Updated atomic structure:\n\
                     \x20                        x [A]             y [A]             z [A]\n\
                     \x20           atom         0.00000000        0.00000000        0.00000000  H\n\
                     \x20           atom         0.00000000        0.00000000        {z:.8}  H\n\n"
                );
            }
            let _ = writeln!(text, "  | Total energy uncorrected      :  {energy:>30.15E} eV");
            if let Some(f) = force {
                let _ = write!(
                    text,
                    "  Total atomic forces (unitary forces cleaned) [eV/Ang]:\n\
                     \x20 |    1          0.000000000000000E+00          0.000000000000000E+00 {f:>30.15E}\n\
                     \x20 |    2          0.000000000000000E+00          0.000000000000000E+00 {:>30.15E}\n",
                    -f
                );
            }
        }
        text.push_str("          Have a nice day.\n");
        text
    }

    fn panel() -> CalculationPanel {
        CalculationPanel::new(Arc::new(sample()), None)
    }

    #[test]
    fn projects_open_the_output_file_again() {
        use crate::playback::{self, PlaybackSettings, Reopened};
        use crate::scene::Scene;
        let dir = std::env::temp_dir().join(format!("mergen3d-steps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("h2.out");
        std::fs::write(&file, sample_text()).unwrap();
        let options = mergen3d_io::ReadOptions::default();
        let playback::Opened::Calculation(scene, calculation) =
            playback::open_path(&file, &options).unwrap()
        else {
            panic!("an output file opens as a calculation")
        };
        // Opened at the last step.
        assert!((scene.structure.atoms.positions()[1].z - 0.74).abs() < 1e-12);
        let steps = playback::steps_of(&calculation).unwrap();
        assert_eq!(steps.frame_count(), 3);

        let saved = project::ProjectCalculation {
            path: file.clone(),
            step: 1,
            plotted: [StepValue::Force].into(),
        };
        let shown = Scene::from_calculation(&calculation, 1);
        let project = project::Project {
            phases: vec![project::ProjectPhase::of(&shown, Default::default())],
            view: serde_json::json!({}),
            color_volume: None,
            operand_files: Vec::new(),
            derived: Vec::new(),
            calculation: Some(saved.clone()),
            trajectory: Some(project::ProjectTrajectory {
                path: file.clone(),
                frame: 1,
                settings: PlaybackSettings::default(),
            }),
            modes: None,
        };
        let path = dir.join("h2.mergen");
        assert!(project::write(&path, &project).unwrap().is_empty());
        let mut opened = project::open(&path).unwrap();
        assert_eq!(opened.rest.calculation.as_ref(), Some(&saved));
        let again = Reopened::of(&mut opened, &options);
        assert_eq!(again.calculation.unwrap().steps.len(), 3);
        assert_eq!(again.trajectory.unwrap().frame_count(), 3);
        assert!(again.modes.is_none() && opened.rest.notes.is_empty());

        // Without the file, the structure saved is shown, and it is said
        // once.
        std::fs::remove_file(&file).unwrap();
        let mut opened = project::open(&path).unwrap();
        let again = Reopened::of(&mut opened, &options);
        assert!(again.calculation.is_none() && again.trajectory.is_none());
        assert_eq!(opened.rest.notes.len(), 1, "{:?}", opened.rest.notes);
        assert!((opened.first.structure.atoms.positions()[1].z - 0.76).abs() < 1e-9);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An atom at a corner that moves a little aside keeps its copies at
    /// the others, in the step a file opens at as when its steps play.
    #[test]
    fn the_opening_step_is_drawn_as_it_plays() {
        let cell = "  lattice_vector  4.0  0.0  0.0\n  lattice_vector  0.0  4.0  0.0\n  \
                    lattice_vector  0.0  0.0  4.0\n";
        let text = format!(
            "  Invoking FHI-aims ...\n  | Unit cell:\n  | 4.0 0.0 0.0\n  | 0.0 4.0 0.0\n  \
             | 0.0 0.0 4.0\n  | Atomic structure:\n  |  Atom  x [A]  y [A]  z [A]\n  \
             |    1: Species Po   0.0 0.0 0.0\n\n  | Total energy uncorrected  :  -1.0 eV\n  \
             Updated atomic structure:\n{cell}  atom 0.05 0.05 0.05 Po\n\n  \
             | Total energy uncorrected  :  -2.0 eV\n"
        );
        let calculation = Arc::new(Calculation::read_str(&text).unwrap());
        assert_eq!(calculation.steps.len(), 2);
        let alone = crate::scene::Scene::from_calculation(&calculation, 1);
        assert_eq!(alone.display.spheres.len(), 1);
        for step in 0..2 {
            let drawn = crate::playback::step_scene(&calculation, step);
            assert_eq!(drawn.display.spheres.len(), 8, "step {step}");
        }
    }

    #[test]
    fn rows_tell_the_change_and_the_largest_force() {
        let panel = panel();
        assert_eq!(panel.rows.len(), 3);
        assert_eq!(panel.rows[0].change, None);
        assert!((panel.rows[1].change.unwrap() + 0.5).abs() < 1e-9);
        assert_eq!(panel.rows[1].force, None);
        assert!((panel.rows[2].force.unwrap().0 - 0.004).abs() < 1e-9);
        assert_eq!(panel.given(), [StepValue::Energy, StepValue::Force]);
        assert_eq!(panel.step, 2);
    }

    #[test]
    fn plots_skip_steps_without_a_value() {
        let panel = panel();
        let plots = panel.plots(panel.span(), &Palette::PAPER);
        assert_eq!(plots.len(), 2);
        let Mark::Line { points, .. } = &plots[1].layers[0].mark else { panic!("a line") };
        assert_eq!(points.iter().map(|p| p[0]).collect::<Vec<_>>(), [1.0, 3.0]);
        assert_eq!(plots[1].y[0], 0.0);
        assert!(plots[0].y[0] < -31.6 && plots[0].y[1] > -31.0);
    }

    #[test]
    fn the_table_is_saved_with_empty_cells() {
        let csv = panel().csv();
        let lines: Vec<&str> = csv.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(
            lines[0],
            "step,energy_eV,energy_change_eV,free_energy_eV,force_eV_per_A,scf_iterations,\
             scf_converged"
        );
        assert!(lines[1].starts_with("1,-31,,,1.5,"), "{}", lines[1]);
        assert!(lines[2].starts_with("2,-31.5,-0.500000000,,,"), "{}", lines[2]);
    }
}
