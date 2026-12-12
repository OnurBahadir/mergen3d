//! The MODES tab: the q-points and bands of a phonopy file, and how the
//! mode picked is drawn (amplitude, phase, frames of a period, supercell,
//! arrows).

use egui::{Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};

use super::theme::{
    ACCENT, ERROR, LINE, PANEL, RAISED, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono,
};
use super::widgets::{self, Segment, table_row};
use super::{Action, UiState};
use crate::modes::{
    AMPLITUDE_RANGE, FRAMES_RANGE, FrequencyUnit, MAX_MULTIPLE, ModeKey, ModesPanel, mode_title,
    q_text,
};

const SETTINGS_WIDTH: f32 = 248.0;
const QPOINTS_WIDTH: f32 = 380.0;
const ROW_HEIGHT: f32 = 20.0;
/// Bands closer than this (THz) are one degenerate set.
const DEGENERATE_THZ: f64 = 1e-4;

fn text(s: impl Into<String>) -> RichText {
    RichText::new(s).font(mono(11.0))
}

fn note(ui: &mut Ui, s: impl Into<String>, color: egui::Color32) {
    ui.label(RichText::new(s).font(mono(10.5)).color(color));
}

fn caption(ui: &mut Ui, s: &str) {
    ui.add_space(6.0);
    ui.label(caps(s, 9.5, TEXT_MUTED));
}

pub fn show(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    let Some(panel) = &mut state.modes else {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(
                text(
                    "Open a phonopy band.yaml, mesh.yaml or qpoints.yaml to see its \
                     vibrational modes.",
                )
                .color(TEXT_MUTED),
            );
        });
        return;
    };
    let mut actions = Vec::new();
    header(ui, panel);
    let full = ui.available_rect_before_wrap();
    let settings = Rect::from_min_max(full.min, pos2(full.left() + SETTINGS_WIDTH, full.bottom()));
    let qpoints = Rect::from_min_max(
        pos2(settings.right(), full.top()),
        pos2((settings.right() + QPOINTS_WIDTH).min(full.right()), full.bottom()),
    );
    let bands = Rect::from_min_max(pos2(qpoints.right(), full.top()), full.max);
    let painter = ui.painter();
    painter.vline(settings.right(), full.y_range(), Stroke::new(1.0, LINE));
    painter.vline(qpoints.right(), full.y_range(), Stroke::new(1.0, LINE));
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(settings.shrink2(vec2(12.0, 8.0))));
    ScrollArea::vertical().id_salt("modes_settings").auto_shrink(false).show(&mut left, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        settings_column(ui, panel, &mut actions);
    });
    let mut middle = ui.new_child(egui::UiBuilder::new().max_rect(qpoints));
    qpoint_table(&mut middle, panel);
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(bands));
    band_table(&mut right, panel, &mut actions);
    ui.allocate_rect(full, Sense::hover());
    state.actions.extend(actions);
}

/// The frequency unit and what the file holds.
fn header(ui: &mut Ui, panel: &mut ModesPanel) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().rect_filled(row, 0.0, PANEL);
    ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, LINE));
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row.shrink2(vec2(12.0, 4.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let ui = &mut inner;
    let segments = FrequencyUnit::ALL.map(|u| Segment::new(u.name()));
    let selected = FrequencyUnit::ALL.iter().position(|u| *u == panel.settings.unit);
    for (i, response) in
        widgets::segmented(ui, "modes_unit", &segments, selected, 56.0).into_iter().enumerate()
    {
        if response.clicked() {
            panel.settings.unit = FrequencyUnit::ALL[i];
        }
    }
    ui.add_space(8.0);
    let p = &panel.phonons;
    let mut summary = format!(
        "{} · {} q-points · {} bands · {} atoms in the primitive cell",
        p.kind.short_name(),
        p.qpoints.len(),
        p.band_count(),
        p.cell.symbols.len()
    );
    if let Some([a, b, c]) = p.mesh {
        summary.push_str(&format!(" · mesh {a} × {b} × {c}"));
    }
    ui.label(text(summary).font(mono(10.5)).color(TEXT_MUTED));
}

/// The mode shown and how it is drawn.
fn settings_column(ui: &mut Ui, panel: &mut ModesPanel, actions: &mut Vec<Action>) {
    caption(ui, "Mode shown");
    match panel.shown {
        Some(key) => {
            let title = mode_title(&panel.phonons, key, panel.settings.unit);
            ui.label(text(title).color(TEXT_STRONG));
            ui.add_space(4.0);
            if widgets::outline_button(ui, "Rest cell", true, 0.0)
                .on_hover_text("Show the primitive cell at rest")
                .clicked()
            {
                actions.push(Action::CloseMode);
            }
        }
        None => note(ui, "Pick a band to see it move.", TEXT_MUTED),
    }
    let s = &mut panel.settings;
    // Typed values apply at once, dragged ones when the drag ends.
    let settled = |r: &egui::Response| (r.changed() && !r.dragged()) || r.drag_stopped();
    let mut changed = false;
    caption(ui, "Largest displacement (Å)");
    let r = widgets::number_field(ui, &mut s.amplitude, AMPLITUDE_RANGE, 0.005, 3, 90.0)
        .on_hover_text("How far the atom that moves most goes from its place");
    changed |= settled(&r);
    caption(ui, "Phase (°)");
    let r = widgets::number_field(ui, &mut s.phase, -180.0..=180.0, 0.5, 1, 90.0)
        .on_hover_text("Phase of the mode's largest component, as phonopy's MODULATION sets it");
    changed |= settled(&r);
    caption(ui, "Frames of a period");
    let r = widgets::count_field(ui, &mut s.frames, FRAMES_RANGE, 90.0);
    changed |= settled(&r);
    caption(ui, "Supercell");
    ui.horizontal(|ui| {
        for (i, axis) in ["a", "b", "c"].iter().enumerate() {
            let r = widgets::count_field(ui, &mut s.multiples[i], 1..=MAX_MULTIPLE, 38.0)
                .on_hover_text(format!(
                    "The smallest supercell q fits, taken this many times along {axis}"
                ));
            changed |= settled(&r);
            ui.label(text(format!("× {axis}")).color(TEXT_MUTED));
        }
    });
    if let Some((counts, exact)) = panel.supercell {
        let atoms = counts.iter().map(|&n| n as usize).product::<usize>()
            * panel.phonons.cell.symbols.len();
        let fit = if exact { "" } else { " · q rounded to fit" };
        let color = if exact { TEXT_MUTED } else { WARN };
        note(
            ui,
            format!("{} × {} × {} cells, {atoms} atoms{fit}", counts[0], counts[1], counts[2]),
            color,
        );
    }
    ui.add_space(4.0);
    if widgets::check(ui, &mut panel.settings.arrows, "Arrows", true)
        .on_hover_text("Arrows along each atom's displacement")
        .changed()
    {
        actions.push(Action::ModeArrowsChanged);
    }
    if changed && panel.shown.is_some() {
        actions.push(Action::ModeSettingsChanged);
    }
    if let Some(error) = &panel.error {
        ui.add_space(6.0);
        note(ui, error.clone(), ERROR);
    }
    caption(ui, "File");
    let p = &panel.phonons;
    let name = p.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    note(ui, format!("{name} · {}", p.kind.name()), TEXT);
    if let Some(from) = &p.cell_from {
        let from = from.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        note(ui, format!("structure from {from}"), TEXT_MUTED);
    }
    for warning in &p.warnings {
        note(ui, warning.clone(), WARN);
    }
}

/// The q-points; the one clicked lists its bands.
fn qpoint_table(ui: &mut Ui, panel: &mut ModesPanel) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let p = panel.phonons.clone();
    let header = table_row(ui, 22.0, Some(RAISED));
    let left = header.left() + 8.0;
    let last = if p.mesh.is_some() || p.qpoints.iter().any(|q| q.weight.is_some()) {
        "weight"
    } else if p.qpoints.iter().any(|q| q.distance.is_some()) {
        "distance"
    } else {
        ""
    };
    widgets::cell_right(ui, header, left + 34.0, caps("#", 9.5, TEXT_MUTED), TEXT_MUTED);
    widgets::cell(ui, header, left + 46.0, caps("point", 9.5, TEXT_MUTED), TEXT_MUTED);
    widgets::cell(ui, header, left + 96.0, caps("q (reduced)", 9.5, TEXT_MUTED), TEXT_MUTED);
    widgets::cell_right(ui, header, left + 356.0, caps(last, 9.5, TEXT_MUTED), TEXT_MUTED);
    ScrollArea::vertical().id_salt("modes_qpoints").auto_shrink(false).show_rows(
        ui,
        ROW_HEIGHT,
        p.qpoints.len(),
        |ui, range| {
            for i in range {
                let point = &p.qpoints[i];
                let selected = panel.selected_q == i;
                let row = table_row(ui, ROW_HEIGHT, selected.then_some(RAISED));
                let response =
                    ui.interact(row, ui.make_persistent_id(("modes_q", i)), Sense::click());
                if response.clicked() {
                    panel.selected_q = i;
                }
                let shown = panel.shown.is_some_and(|k| k.q == i);
                let color = if selected { TEXT_STRONG } else { TEXT };
                if shown {
                    ui.painter().vline(row.left() + 1.0, row.y_range(), Stroke::new(2.0, ACCENT));
                }
                widgets::cell_right(ui, row, left + 34.0, text((i + 1).to_string()), TEXT_MUTED);
                if let Some(label) = &point.label {
                    widgets::cell(ui, row, left + 46.0, text(label.clone()), ACCENT);
                }
                widgets::cell(ui, row, left + 96.0, text(q_text(point.q)), color);
                let value = match (point.weight, point.distance) {
                    (Some(w), _) => w.to_string(),
                    (None, Some(d)) => format!("{d:.4}"),
                    (None, None) => String::new(),
                };
                widgets::cell_right(ui, row, left + 356.0, text(value), TEXT_MUTED);
            }
        },
    );
}

/// The bands of the q-point picked; a click shows one.
fn band_table(ui: &mut Ui, panel: &mut ModesPanel, actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let p = panel.phonons.clone();
    let Some(point) = p.qpoints.get(panel.selected_q) else { return };
    let unit = panel.settings.unit;
    let header = table_row(ui, 22.0, Some(RAISED));
    let left = header.left() + 8.0;
    widgets::cell_right(ui, header, left + 44.0, caps("band", 9.5, TEXT_MUTED), TEXT_MUTED);
    // The unit keeps its case: THz, not THZ.
    let frequency = RichText::new(format!("FREQUENCY ({})", unit.name())).font(mono(9.5));
    widgets::cell_right(ui, header, left + 190.0, frequency, TEXT_MUTED);
    widgets::cell(ui, header, left + 206.0, caps("set", 9.5, TEXT_MUTED), TEXT_MUTED);
    if !p.has_eigenvectors {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            note(
                ui,
                "Frequencies only: run phonopy with --eigvecs (EIGENVECTORS = .TRUE.) to see \
                 the modes move.",
                WARN,
            );
        });
        ui.add_space(4.0);
    }
    let f = &point.frequencies;
    // The size of each band's degenerate set.
    let sets: Vec<usize> = (0..f.len())
        .map(|i| f.iter().filter(|&&g| (g - f[i]).abs() < DEGENERATE_THZ).count())
        .collect();
    let hint = if p.has_eigenvectors { "Click: show this mode moving" } else { "" };
    ScrollArea::vertical().id_salt(("modes_bands", panel.selected_q)).auto_shrink(false).show_rows(
        ui,
        ROW_HEIGHT,
        f.len(),
        |ui, range| {
            for band in range {
                let key = ModeKey { q: panel.selected_q, band };
                let shown = panel.shown == Some(key);
                let row = table_row(ui, ROW_HEIGHT, shown.then_some(RAISED));
                let sense = if p.has_eigenvectors { Sense::click() } else { Sense::hover() };
                let mut response =
                    ui.interact(row, ui.make_persistent_id(("modes_band", band)), sense);
                if !hint.is_empty() {
                    response = response.on_hover_text(hint);
                }
                if response.clicked() {
                    actions.push(Action::ShowMode(key));
                }
                if shown {
                    ui.painter().vline(row.left() + 1.0, row.y_range(), Stroke::new(2.0, ACCENT));
                }
                let color = if shown { TEXT_STRONG } else { TEXT };
                widgets::cell_right(ui, row, left + 44.0, text((band + 1).to_string()), TEXT_MUTED);
                // phonopy writes imaginary frequencies as negative ones.
                let (value, color) = if f[band] < -DEGENERATE_THZ {
                    (format!("{}i", unit.format(-f[band])), WARN)
                } else {
                    (unit.format(f[band]), color)
                };
                widgets::cell_right(ui, row, left + 190.0, text(value), color);
                if sets[band] > 1 {
                    let set = text(format!("×{}", sets[band]));
                    widgets::cell(ui, row, left + 206.0, set, TEXT_MUTED);
                }
            }
        },
    );
}
