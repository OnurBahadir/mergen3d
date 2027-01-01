//! The CALCULATION tab: what the program of an output file calculated and
//! how it ended, the values of its steps as a table, and their plots. A
//! click on a step, in either, shows it.

use egui::{Align, Color32, Layout, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use mergen3d_io::calculation::Ending;

use super::analysis::{
    caption, message, note, pan_and_zoom, readout, screen_palette, screen_style, text,
};
use super::theme::{
    ACCENT, ERROR, LINE, MEASURE, PANEL, RAISED, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono,
};
use super::widgets::{self, table_row};
use super::{Action, Tab, UiState};
use crate::calculation::{CalculationPanel, Row, StepValue, hartree};
use crate::plot;
use crate::plot::screen::ScreenCanvas;

const FACTS_WIDTH: f32 = 300.0;
const ROW_HEIGHT: f32 = 20.0;
const HEADER_HEIGHT: f32 = 22.0;
/// Least width of the plots; with less room the table alone is shown.
const PLOT_WIDTH: f32 = 220.0;
/// Least height of one plot of the stack; more scroll.
const LEAST_HEIGHT: f32 = 90.0;

/// A column of the table.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Column {
    Value(StepValue),
    /// The change of the energy since the step before.
    Change,
    /// Electronic iterations.
    Scf,
}

impl Column {
    fn width(self) -> f32 {
        match self {
            Self::Value(StepValue::Energy) => 116.0,
            Self::Change => 92.0,
            Self::Value(StepValue::Force) => 84.0,
            Self::Value(StepValue::Pressure) => 84.0,
            Self::Value(StepValue::Moment) => 70.0,
            Self::Value(StepValue::Temperature) => 64.0,
            Self::Scf => 48.0,
        }
    }

    fn title(self) -> String {
        match self {
            Self::Value(StepValue::Energy) => "ENERGY (eV)".into(),
            Self::Change => "CHANGE (eV)".into(),
            Self::Value(StepValue::Force) => "MAX F (eV/Å)".into(),
            Self::Value(StepValue::Pressure) => "P (GPa)".into(),
            Self::Value(StepValue::Moment) => "M (µB)".into(),
            Self::Value(StepValue::Temperature) => "T (K)".into(),
            Self::Scf => "SCF".into(),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Value(StepValue::Energy) => {
                "The energy, extrapolated to zero smearing where the program gives it so"
            }
            Self::Change => "The energy less that of the step before",
            Self::Value(StepValue::Force) => {
                "The largest force on an atom, along the directions it may move in"
            }
            Self::Value(StepValue::Pressure) => "Positive when the cell wants to grow",
            Self::Value(StepValue::Moment) => "The magnetic moment of the cell",
            Self::Value(StepValue::Temperature) => "The temperature of the atoms",
            Self::Scf => "Electronic iterations; marked when they did not converge",
        }
    }

    /// The value of `row`, and its color unless the usual.
    fn cell(self, row: &Row) -> Option<(String, Option<Color32>)> {
        match self {
            Self::Value(value) => Some((value.format(row.get(value)?), None)),
            Self::Change => Some((format!("{:+.6}", row.change?), None)),
            Self::Scf => {
                let failed = row.scf_converged == Some(false);
                let count = row.scf.map_or_else(|| "?".to_owned(), |n| n.to_string());
                if row.scf.is_none() && !failed {
                    return None;
                }
                Some(if failed { (format!("{count} !"), Some(ERROR)) } else { (count, None) })
            }
        }
    }
}

/// The columns the file has something for.
fn columns(panel: &CalculationPanel) -> Vec<Column> {
    let mut out = Vec::new();
    for value in panel.given() {
        out.push(Column::Value(value));
        if value == StepValue::Energy && panel.rows.len() > 1 {
            out.push(Column::Change);
        }
    }
    if panel.rows.iter().any(|r| r.scf.is_some() || r.scf_converged.is_some()) {
        out.push(Column::Scf);
    }
    out
}

/// The step of the calculation that is shown, if one is: not while a mode
/// moves or after an edit.
fn step_shown(state: &UiState) -> Option<usize> {
    let panel = state.calculation.as_ref()?;
    let moving = state.modes.as_ref().is_some_and(|m| m.shown.is_some());
    match &state.timeline {
        Some(t) if !t.camera_only && t.phase.is_none() => Some(t.shown.frame),
        _ if panel.rows.len() == 1 && !moving => Some(0),
        _ => None,
    }
}

pub fn show(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    let shown = step_shown(state);
    let modes = state.modes.as_ref().map(|m| m.phonons.band_count());
    let Some(panel) = &mut state.calculation else {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(
                text(
                    "Open the output file of VASP (OUTCAR, vasprun.xml), Quantum ESPRESSO, \
                     CASTEP, FHI-aims, Gaussian or ORCA to see its steps.",
                )
                .color(TEXT_MUTED),
            );
        });
        return;
    };
    let mut actions = Vec::new();
    header(ui, panel, &mut actions);
    let full = ui.available_rect_before_wrap();
    let facts = Rect::from_min_max(full.min, pos2(full.left() + FACTS_WIDTH, full.bottom()));
    let columns = columns(panel);
    let wanted = 58.0 + columns.iter().map(|c| c.width()).sum::<f32>() + 16.0;
    let several = panel.rows.len() > 1;
    let room = (full.right() - facts.right()).max(0.0);
    let plotted = several && room >= wanted + PLOT_WIDTH;
    let table = Rect::from_min_max(
        pos2(facts.right(), full.top()),
        pos2(if plotted { facts.right() + wanted } else { full.right() }, full.bottom()),
    );
    let painter = ui.painter();
    painter.vline(facts.right(), full.y_range(), Stroke::new(1.0, LINE));
    if plotted {
        painter.vline(table.right(), full.y_range(), Stroke::new(1.0, LINE));
    }
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(facts.shrink2(vec2(12.0, 8.0))));
    ScrollArea::vertical().id_salt("calculation_facts").auto_shrink(false).show(&mut left, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        facts_column(ui, panel, shown, modes, &mut actions);
    });
    let mut middle = ui.new_child(egui::UiBuilder::new().max_rect(table));
    step_table(&mut middle, panel, &columns, shown, &mut actions);
    if plotted {
        let rect = Rect::from_min_max(pos2(table.right() + 6.0, full.top() + 4.0), full.max);
        let mut right = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        plots(&mut right, panel, shown, &mut actions);
    }
    ui.allocate_rect(full, Sense::hover());
    state.actions.extend(actions);
}

/// The program, the task and how the run ended, and the files to save.
fn header(ui: &mut Ui, panel: &CalculationPanel, actions: &mut Vec<Action>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().rect_filled(row, 0.0, PANEL);
    ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, LINE));
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row.shrink2(vec2(12.0, 4.0)))
            .layout(Layout::left_to_right(Align::Center)),
    );
    let ui = &mut inner;
    let c = &panel.calculation;
    ui.label(text(c.program_text()).color(TEXT_STRONG));
    let steps = panel.rows.len();
    let count = format!("{steps} step{}", if steps == 1 { "" } else { "s" });
    let small = |s: String, color| RichText::new(s).font(mono(10.5)).color(color);
    ui.label(small(format!("· {} · {count} ·", c.task.name()), TEXT_MUTED));
    let color = match c.ending {
        Ending::Failed(_) => ERROR,
        _ if c.is_sound() => ACCENT,
        _ => WARN,
    };
    ui.label(small(c.outcome(), color));
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui
            .button("CSV…")
            .on_hover_text("The steps' values, with what was calculated above them")
            .clicked()
        {
            actions.push(Action::ExportCalculation(false));
        }
        if ui
            .add_enabled(steps > 1, egui::Button::new("Plot…"))
            .on_hover_text("The plots as shown, on white: SVG or PDF (vector) or PNG")
            .clicked()
        {
            actions.push(Action::ExportCalculation(true));
        }
    });
}

/// A name and its value, which wraps beside it.
fn fact(ui: &mut Ui, name: &str, value: &str, color: Color32) {
    const NAME_WIDTH: f32 = 104.0;
    ui.horizontal_top(|ui| {
        let width = ui.available_width();
        ui.allocate_ui_with_layout(vec2(NAME_WIDTH, 14.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(NAME_WIDTH);
            ui.label(RichText::new(name).font(mono(10.5)).color(TEXT_MUTED));
        });
        let rest = (width - NAME_WIDTH - 8.0).max(60.0);
        ui.allocate_ui_with_layout(vec2(rest, 14.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(rest);
            let value = RichText::new(value).font(mono(10.5)).color(color);
            ui.add(egui::Label::new(value).wrap());
        });
    });
}

/// The step's values in full, what was calculated, and what is plotted.
fn facts_column(
    ui: &mut Ui,
    panel: &mut CalculationPanel,
    shown: Option<usize>,
    modes: Option<usize>,
    actions: &mut Vec<Action>,
) {
    let c = panel.calculation.clone();
    let step = shown.unwrap_or(panel.step).min(panel.rows.len() - 1);
    let row = panel.rows[step];
    caption(ui, &format!("Step {}", step + 1));
    if let Some(energy) = row.energy {
        fact(ui, "Energy", &format!("{energy:.6} eV"), TEXT_STRONG);
        if c.program().in_hartree() {
            fact(ui, "", &hartree(energy), TEXT);
        }
        let atoms = c.atoms.atoms.len();
        if atoms > 1 {
            fact(ui, "Per atom", &format!("{:.6} eV", energy / atoms as f64), TEXT);
        }
    }
    if let Some(free) = row.free_energy {
        fact(ui, "Free energy", &format!("{free:.6} eV"), TEXT);
    }
    if let Some((force, atom)) = row.force {
        let label = c
            .atoms
            .atoms
            .sites()
            .get(atom)
            .and_then(|&s| c.atoms.sites.get(s as usize))
            .map_or_else(String::new, |s| s.label.clone());
        fact(ui, "Largest force", &format!("{force:.4} eV/Å on atom {} {label}", atom + 1), TEXT);
    }
    for value in [StepValue::Pressure, StepValue::Moment, StepValue::Temperature] {
        if let Some(x) = row.get(value) {
            fact(ui, value.name(), &format!("{} {}", value.format(x), value.unit()), TEXT);
        }
    }
    caption(ui, "Calculation");
    for setting in &c.settings {
        fact(ui, setting.name, &setting.value, TEXT);
    }
    if let Some(modes) = modes {
        fact(ui, "Vibrations", &format!("{modes} modes"), TEXT);
        if widgets::outline_button(ui, "Modes", true, 0.0)
            .on_hover_text("List the vibrational modes in the MODES tab, and see them move")
            .clicked()
        {
            actions.push(Action::ShowPanel(Tab::Modes));
        }
    }
    if panel.rows.len() > 1 {
        caption(ui, "Plot");
        for value in panel.given() {
            let mut on = panel.plotted.contains(&value);
            if widgets::check(ui, &mut on, value.name(), true).changed() {
                if on {
                    panel.plotted.insert(value);
                } else {
                    panel.plotted.remove(&value);
                }
            }
        }
    }
    caption(ui, "File");
    let name = c.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    note(ui, format!("{name} · {}", c.kind.name()), TEXT);
    for warning in &c.warnings {
        note(ui, warning.clone(), WARN);
    }
}

/// The steps; a click shows one.
fn step_table(
    ui: &mut Ui,
    panel: &mut CalculationPanel,
    columns: &[Column],
    shown: Option<usize>,
    actions: &mut Vec<Action>,
) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let header = table_row(ui, HEADER_HEIGHT, Some(RAISED));
    let number_right = header.left() + 46.0;
    widgets::cell_right(ui, header, number_right, caps("step", 9.5, TEXT_MUTED), TEXT_MUTED);
    let mut right = number_right + 8.0;
    for &column in columns {
        // The units keep their case.
        let title = RichText::new(column.title()).font(mono(9.5));
        let place = Rect::from_min_max(
            pos2(right, header.top()),
            pos2(right + column.width(), header.bottom()),
        );
        right += column.width();
        widgets::cell_right(ui, header, right, title, TEXT_MUTED);
        ui.interact(
            place,
            ui.make_persistent_id(("calculation_head", place.left() as i32)),
            Sense::hover(),
        )
        .on_hover_text(column.hint());
    }
    let rows = panel.rows.clone();
    let mut area =
        ScrollArea::vertical().id_salt("calculation_steps").auto_shrink(false).animated(false);
    // The step shown comes into view when it changes.
    if let Some(step) = shown.filter(|s| panel.followed != Some(*s)) {
        let first = panel.followed.is_none();
        panel.followed = Some(step);
        let top = step as f32 * ROW_HEIGHT;
        let height = ui.available_height();
        let id = ui.make_persistent_id("calculation_offset");
        let offset: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
        let least = (top + ROW_HEIGHT - height).max(0.0);
        if first || offset > top || offset < least {
            area = area.vertical_scroll_offset(offset.clamp(least, top));
        }
    }
    let output = area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
        for i in range {
            let row = &rows[i];
            let current = shown == Some(i);
            let place = table_row(ui, ROW_HEIGHT, current.then_some(RAISED));
            let response =
                ui.interact(place, ui.make_persistent_id(("calculation_step", i)), Sense::click());
            if current {
                ui.painter().vline(place.left() + 1.0, place.y_range(), Stroke::new(2.0, ACCENT));
            }
            if response.clicked() && !current {
                actions.push(Action::ShowStep(i));
            }
            if rows.len() > 1 && !current {
                response.on_hover_text("Click: show this step");
            }
            let color = if current { TEXT_STRONG } else { TEXT };
            widgets::cell_right(ui, place, number_right, text((i + 1).to_string()), TEXT_MUTED);
            let mut right = number_right + 8.0;
            for column in columns {
                right += column.width();
                if let Some((value, own)) = column.cell(row) {
                    widgets::cell_right(ui, place, right, text(value), own.unwrap_or(color));
                }
            }
        }
    });
    let id = ui.make_persistent_id("calculation_offset");
    ui.data_mut(|d| d.insert_temp(id, output.state.clamped_offset().y));
}

/// The plots against the step, one above the other; a click goes to a step.
fn plots(
    ui: &mut Ui,
    panel: &mut CalculationPanel,
    shown: Option<usize>,
    actions: &mut Vec<Action>,
) {
    let full = panel.span();
    let range = panel.zoom.unwrap_or(full);
    let plots = panel.plots(range, &screen_palette());
    if plots.is_empty() {
        message(ui, "Pick what to plot on the left.", TEXT_MUTED);
        return;
    }
    let room = ui.available_rect_before_wrap();
    let needed = plots.len() as f32 * LEAST_HEIGHT + 30.0;
    if needed <= room.height() {
        stack(ui, panel, &plots, room, true, shown, actions);
        return;
    }
    ScrollArea::vertical().id_salt("calculation_plots").auto_shrink(false).show(ui, |ui| {
        let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), needed));
        stack(ui, panel, &plots, rect, false, shown, actions);
    });
}

fn stack(
    ui: &mut Ui,
    panel: &mut CalculationPanel,
    plots: &[plot::Plot],
    rect: Rect,
    wheel_zooms: bool,
    shown: Option<usize>,
    actions: &mut Vec<Action>,
) {
    let full = panel.span();
    let range = panel.zoom.unwrap_or(full);
    let response = ui.allocate_rect(rect, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut canvas = ScreenCanvas::new(&painter, rect.min);
    let margin = if panel.zoom.is_some() { panel.margin } else { 0.0 };
    let frames = plot::draw_stack(plots, &screen_style(), &mut canvas, rect.size().into(), margin);
    let (Some(first), Some(last)) = (frames.first(), frames.last()) else { return };
    panel.margin = first.min[0];
    let across = rect.top() + first.min[1]..=rect.top() + last.max[1];
    let at = |x: f64| rect.left() + first.to_canvas([x, 0.0])[0];
    if let Some(x) = shown.map(|s| (s + 1) as f64).filter(|x| (range[0]..=range[1]).contains(x)) {
        painter.vline(at(x), across.clone(), Stroke::new(1.0, ACCENT));
    }
    let wheel = ui.input(|i| {
        let zoom = f64::from(i.zoom_delta().ln()) * 200.0;
        if wheel_zooms { zoom + f64::from(i.smooth_scroll_delta.y) } else { zoom }
    });
    // At least four steps wide.
    pan_and_zoom(&response, rect, first, wheel, full, 3.0, &mut panel.zoom);
    let pointed = response
        .hover_pos()
        .filter(|p| (first.min[0]..=first.max[0]).contains(&(p.x - rect.left())));
    if let Some(p) = pointed {
        let x = first.to_data([p.x - rect.left(), p.y - rect.top()])[0];
        let step = (x.round().clamp(1.0, panel.rows.len() as f64) as usize) - 1;
        painter.vline(at((step + 1) as f64), across, Stroke::new(1.0, MEASURE.gamma_multiply(0.5)));
        let row = &panel.rows[step];
        let mut lines = format!("step {}", step + 1);
        for value in panel.given() {
            if let Some(x) = row.get(value) {
                let (name, unit) = (value.name().to_lowercase(), value.unit());
                lines.push_str(&format!("\n{name}  {} {unit}", value.format(x)));
            }
        }
        lines.push_str("\nclick: show this step");
        readout(&response, lines);
        if response.clicked() {
            actions.push(Action::ShowStep(step));
        }
    }
    if panel.zoom.is_some() {
        painter.text(
            rect.right_top() + vec2(-14.0, 6.0),
            egui::Align2::RIGHT_TOP,
            "double-click: all steps",
            mono(9.5),
            TEXT_MUTED,
        );
    }
}
