//! The DIFFRACTION tab: powder pattern, peak table and electron
//! diffraction of the shown crystal, with a measured pattern on top.

use egui::{Color32, PointerButton, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use mergen3d_analysis::profile::Width;
use mergen3d_analysis::{Anode, Probe, hkl_text};

use super::theme::{
    ACCENT, LINE, LINE_STRONG, MEASURE, PANEL, RAISED, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps,
    mono,
};
use super::widgets::{self, Segment};
use super::{Action, UiState};
use crate::diffraction::{
    Diffraction, Palette, PowderLook, Source, View, powder_plot, saed_half, saed_plot, table_text,
};
use crate::plot::screen::ScreenCanvas;
use crate::plot::{self, Frame, Style};

/// What a file export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffractionExport {
    /// The plot shown, as SVG, PDF or PNG.
    Plot,
    Peaks,
    Curve,
    Spots,
}

const SETTINGS_WIDTH: f32 = 236.0;

fn color(c: Color32) -> plot::Color {
    c.to_srgba_unmultiplied()
}

/// Colors of the data in the window.
fn screen_palette() -> Palette {
    Palette {
        calculated: color(ACCENT),
        second: [63, 208, 201, 110],
        measured: color(TEXT),
        ticks: color(TEXT_MUTED),
        labels: color(TEXT),
        selected: color(MEASURE),
    }
}

fn screen_style() -> Style {
    Style {
        background: None,
        frame: color(LINE_STRONG),
        tick: color(LINE_STRONG),
        text: color(TEXT_MUTED),
        tick_size: 9.5,
        label_size: 10.0,
        legend_fill: color(PANEL),
        legend_edge: color(LINE),
    }
}

pub fn show(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    if state.diffraction.update() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
    header(ui, state);
    let full = ui.available_rect_before_wrap();
    if !state.diffraction.has_crystal() {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            let text = "Diffraction needs a crystal: open a structure with a periodic cell.";
            ui.label(RichText::new(text).font(mono(11.0)).color(TEXT_MUTED));
        });
        return;
    }
    let settings = Rect::from_min_max(full.min, pos2(full.left() + SETTINGS_WIDTH, full.bottom()));
    let content = Rect::from_min_max(pos2(settings.right(), full.top()), full.max);
    ui.painter().vline(settings.right(), full.y_range(), Stroke::new(1.0, LINE));
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(settings.shrink2(vec2(12.0, 8.0))));
    ScrollArea::vertical().id_salt("diffraction_settings").auto_shrink(false).show(
        &mut left,
        |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            settings_column(ui, state);
        },
    );
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(content));
    match state.diffraction.view {
        View::Powder => powder(&mut right, state),
        View::Table => table(&mut right, state),
        View::Electron => electron(&mut right, state),
    }
    ui.allocate_rect(full, Sense::hover());
}

/// View switch, what was computed, and the exports.
fn header(ui: &mut Ui, state: &mut UiState) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    ui.painter().rect_filled(row, 0.0, PANEL);
    ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, LINE));
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row.shrink2(vec2(12.0, 4.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let ui = &mut inner;
    let d = &mut state.diffraction;
    let views = [View::Powder, View::Table, View::Electron];
    let segments = [Segment::new("POWDER"), Segment::new("TABLE"), Segment::new("ELECTRON")];
    let selected = views.iter().position(|v| *v == d.view);
    for (i, response) in widgets::segmented(ui, "diffraction_view", &segments, selected, 74.0)
        .into_iter()
        .enumerate()
    {
        if response.clicked() {
            d.view = views[i];
        }
    }
    ui.add_space(8.0);
    ui.label(RichText::new(summary(d)).font(mono(10.5)).color(TEXT_MUTED));
    let crystal = d.has_crystal();
    let view = d.view;
    let powder = d.powder().is_some();
    let electron = d.saed.as_ref().is_some_and(Result::is_ok);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let plotted = match view {
            View::Electron => electron,
            _ => powder,
        };
        if view == View::Electron {
            if ui
                .add_enabled(electron && crystal, egui::Button::new("CSV…"))
                .on_hover_text(
                    "The spots: hkl, d, position, distance on the film, |F| and intensity",
                )
                .clicked()
            {
                state.actions.push(Action::ExportDiffraction(DiffractionExport::Spots));
            }
        } else {
            if ui
                .add_enabled(powder && crystal, egui::Button::new("Curve CSV…"))
                .on_hover_text("The broadened pattern, 2θ and intensity")
                .clicked()
            {
                state.actions.push(Action::ExportDiffraction(DiffractionExport::Curve));
            }
            if ui
                .add_enabled(powder && crystal, egui::Button::new("Peaks CSV…"))
                .on_hover_text(
                    "One row per reflection family: 2θ, d, hkl, multiplicity, |F|, intensity",
                )
                .clicked()
            {
                state.actions.push(Action::ExportDiffraction(DiffractionExport::Peaks));
            }
        }
        if ui
            .add_enabled(plotted && crystal && view != View::Table, egui::Button::new("Plot…"))
            .on_hover_text("The plot as shown, on white: SVG or PDF (vector) or PNG")
            .on_disabled_hover_text("Plots are written from the Powder and Electron views")
            .clicked()
        {
            state.actions.push(Action::ExportDiffraction(DiffractionExport::Plot));
        }
    });
}

fn summary(d: &Diffraction) -> String {
    let busy = if d.job_running() { " · computing…" } else { "" };
    match d.view {
        View::Electron => match &d.saed {
            Some(Ok(p)) => format!("{} spots · λ {:.5} Å{busy}", p.spots.len(), p.wavelength),
            Some(Err(e)) => e.clone(),
            None => busy.trim_start_matches(" · ").to_owned(),
        },
        _ => match &d.pattern {
            Some(Ok(p)) => format!(
                "{} · {} peaks from {} reflections{busy}",
                p.radiation.describe(),
                p.peaks.len(),
                p.reflections
            ),
            Some(Err(e)) => e.clone(),
            None => busy.trim_start_matches(" · ").to_owned(),
        },
    }
}

fn caption(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(caps(text, 9.5, TEXT_MUTED));
}

fn settings_column(ui: &mut Ui, state: &mut UiState) {
    let d = &mut state.diffraction;
    if d.view == View::Electron {
        electron_settings(ui, d);
        return;
    }
    caption(ui, "Beam");
    let current = match d.inputs.source {
        Source::Anode(anode) => format!("{} Kα", anode.name()),
        Source::XRay(_) => "X-ray, wavelength".into(),
        Source::Neutron(_) => "Neutrons".into(),
    };
    egui::ComboBox::from_id_salt("diffraction_beam").selected_text(current).width(200.0).show_ui(
        ui,
        |ui| {
            for anode in Anode::ALL {
                let [a1, _] = anode.k_alpha();
                let on = d.inputs.source == Source::Anode(anode);
                if ui.selectable_label(on, format!("{} Kα  {a1:.5} Å", anode.name())).clicked() {
                    d.inputs.source = Source::Anode(anode);
                }
            }
            let on = matches!(d.inputs.source, Source::XRay(_));
            if ui.selectable_label(on, "X-ray, wavelength").clicked() && !on {
                d.inputs.source = Source::XRay(d.inputs.source.radiation(false).wavelength);
            }
            let on = matches!(d.inputs.source, Source::Neutron(_));
            if ui.selectable_label(on, "Neutrons").clicked() && !on {
                d.inputs.source = Source::Neutron(1.54);
            }
        },
    );
    match &mut d.inputs.source {
        Source::Anode(_) => {
            widgets::check(ui, &mut d.inputs.doublet, "Kα2 at half intensity", true).on_hover_text(
                "Each peak gets its Kα2 twin, as from a tube without a monochromator",
            );
        }
        Source::XRay(wavelength) | Source::Neutron(wavelength) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("λ").font(mono(11.0)).color(TEXT));
                widgets::number_field(ui, wavelength, 0.1..=10.0, 0.001, 5, 90.0);
                ui.label(RichText::new("Å").font(mono(11.0)).color(TEXT_MUTED));
            });
        }
    }
    caption(ui, "2θ range");
    ui.horizontal(|ui| {
        let [lo, hi] = &mut d.inputs.two_theta;
        widgets::number_field(ui, lo, 0.0..=179.0, 0.1, 2, 70.0);
        ui.label(RichText::new("to").font(mono(11.0)).color(TEXT_MUTED));
        widgets::number_field(ui, hi, 1.0..=180.0, 0.1, 2, 70.0);
        ui.label(RichText::new("°").font(mono(11.0)).color(TEXT_MUTED));
        if *hi <= *lo + 0.5 {
            *hi = (*lo + 0.5).min(180.0);
        }
    });
    widgets::check(ui, &mut d.inputs.thermal, "Thermal factors from the file", true)
        .on_hover_text("Debye–Waller factors from each site's U_iso or B_iso (U_eq of U_aniso)");

    caption(ui, "Peak shape");
    let mut caglioti = matches!(d.shape.width, Width::Caglioti { .. });
    ui.horizontal(|ui| {
        if ui.selectable_label(!caglioti, "Constant").clicked() && caglioti {
            d.shape.width = Width::Constant(0.1);
            caglioti = false;
        }
        if ui.selectable_label(caglioti, "Caglioti").clicked() && !caglioti {
            d.shape.width = Width::Caglioti { u: 0.004, v: -0.002, w: 0.004 };
            caglioti = true;
        }
    });
    match &mut d.shape.width {
        Width::Constant(h) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("FWHM").font(mono(11.0)).color(TEXT));
                widgets::number_field(ui, h, 0.001..=5.0, 0.002, 3, 80.0);
                ui.label(RichText::new("°").font(mono(11.0)).color(TEXT_MUTED));
            });
        }
        Width::Caglioti { u, v, w } => {
            for (name, value) in [("U", u), ("V", v), ("W", w)] {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name).font(mono(11.0)).color(TEXT));
                    widgets::number_field(ui, value, -1.0..=1.0, 0.0005, 4, 90.0);
                });
            }
        }
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Lorentzian η").font(mono(11.0)).color(TEXT));
        widgets::number_field(ui, &mut d.shape.eta, 0.0..=1.0, 0.01, 2, 60.0);
    });

    caption(ui, "Show");
    widgets::check(ui, &mut d.show_curve, "Curve", true);
    widgets::check(ui, &mut d.show_sticks, "Peaks as lines", true);
    widgets::check(ui, &mut d.show_labels, "hkl of the strongest", true);

    caption(ui, "Measured pattern");
    match &d.measured {
        Some(m) => {
            let text = format!("{} · {} points", m.name, m.data.len());
            ui.label(RichText::new(text).font(mono(10.5)).color(TEXT));
            widgets::check(ui, &mut d.show_measured, "Show over the calculated", true);
        }
        None => {
            ui.label(
                RichText::new("xy, xye or csv: 2θ and intensity")
                    .font(mono(10.5))
                    .color(TEXT_MUTED),
            );
        }
    }
    let has = d.measured.is_some();
    ui.horizontal(|ui| {
        if ui.button("Open…").clicked() {
            state.actions.push(Action::OpenMeasuredPattern);
        }
        if ui.add_enabled(has, egui::Button::new("Remove")).clicked() {
            state.diffraction.measured = None;
        }
    });
    let d = &state.diffraction;
    if let Some(pattern) = d.powder()
        && !pattern.missing.is_empty()
    {
        let text = crate::diffraction::missing_text(&pattern.missing);
        ui.add_space(8.0);
        ui.label(RichText::new(text).font(mono(10.5)).color(WARN));
    }
}

fn electron_settings(ui: &mut Ui, d: &mut Diffraction) {
    caption(ui, "Zone axis [u v w]");
    ui.horizontal(|ui| {
        for value in &mut d.inputs.saed.zone {
            widgets::number_field(ui, value, -20..=20, 0.05, 0, 50.0);
        }
    });
    caption(ui, "Microscope");
    ui.horizontal(|ui| {
        widgets::number_field(ui, &mut d.inputs.saed.voltage, 1.0..=3000.0, 1.0, 0, 80.0);
        ui.label(RichText::new("kV").font(mono(11.0)).color(TEXT_MUTED));
    });
    ui.horizontal(|ui| {
        widgets::number_field(ui, &mut d.inputs.saed.camera_length, 1.0..=10000.0, 5.0, 0, 80.0);
        ui.label(RichText::new("mm camera length").font(mono(11.0)).color(TEXT_MUTED));
    });
    caption(ui, "Reach");
    ui.horizontal(|ui| {
        widgets::number_field(ui, &mut d.inputs.saed.g_max, 0.2..=5.0, 0.01, 2, 80.0);
        ui.label(RichText::new("Å⁻¹ largest |g|").font(mono(11.0)).color(TEXT_MUTED));
    });
    widgets::check(ui, &mut d.inputs.saed.thermal, "Thermal factors from the file", true);
    widgets::check(ui, &mut d.show_labels, "hkl of the inner spots", true);
    if let Some(Ok(p)) = &d.saed {
        ui.add_space(8.0);
        let text = format!(
            "λ = {:.5} Å\nλL = {:.3} Å·mm\nx points along {}",
            p.wavelength,
            p.camera_constant,
            hkl_text(p.x_hkl, p.hexagonal)
        );
        ui.label(RichText::new(text).font(mono(10.5)).color(TEXT_MUTED));
        ui.add_space(6.0);
        let text = "Kinematic: spots that only double diffraction lights up stay dark.";
        ui.label(RichText::new(text).font(mono(10.0)).color(TEXT_MUTED));
    }
}

/// The powder plot with zoom (wheel), pan (drag), reset (double click),
/// and the peak under the pointer.
fn powder(ui: &mut Ui, state: &mut UiState) {
    let rect = ui.available_rect_before_wrap();
    let d = &mut state.diffraction;
    let Some(pattern) = d.powder().cloned() else {
        message(ui, rect, d);
        return;
    };
    let curve = d.curve();
    let range = d.shown_range();
    let look = PowderLook {
        curve: d.show_curve,
        sticks: d.show_sticks,
        labels: d.show_labels,
        measured: d.show_measured,
        selected: d.selected,
    };
    let plot = powder_plot(&pattern, &curve, d.measured.as_ref(), range, look, &screen_palette());
    let response =
        ui.interact(rect, ui.make_persistent_id("diffraction_powder"), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut canvas = ScreenCanvas::new(&painter, rect.min);
    let frame = plot::draw(&plot, &screen_style(), &mut canvas, rect.size().into());
    let full = pattern.two_theta;

    // The peak nearest the pointer, within a few points.
    let at = |frame: &Frame, x: f64| rect.left() + frame.to_canvas([x, 0.0])[0];
    let hovered = response.hover_pos().and_then(|p| {
        pattern
            .peaks
            .iter()
            .enumerate()
            .filter(|(_, peak)| (range[0]..=range[1]).contains(&peak.two_theta))
            .map(|(i, peak)| (i, (at(&frame, peak.two_theta) - p.x).abs()))
            .filter(|(_, distance)| *distance <= 6.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    if let Some(i) = hovered {
        let peak = &pattern.peaks[i];
        let x = at(&frame, peak.two_theta);
        painter.vline(
            x,
            rect.top() + frame.min[1]..=rect.top() + frame.max[1],
            Stroke::new(1.0, MEASURE.gamma_multiply(0.5)),
        );
        let mut text =
            format!("2θ {:.4}°   d {:.5} Å   I {:.2}", peak.two_theta, peak.d, peak.intensity);
        for family in &peak.families {
            text.push_str(&format!(
                "\n({})  m {}  |F| {:.3}  I {:.2}",
                hkl_text(family.hkl, pattern.hexagonal),
                family.multiplicity,
                family.f,
                family.intensity
            ));
        }
        response.clone().on_hover_ui_at_pointer(|ui| {
            ui.label(RichText::new(text).font(mono(10.5)).color(TEXT_STRONG));
        });
        if response.clicked() {
            d.selected = Some(i);
        }
    } else if response.clicked() {
        d.selected = None;
    }

    // Zoom about the pointer, pan with a drag, reset on a double click.
    let mut shown = range;
    if let Some(p) = response.hover_pos() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let x = frame.to_data([p.x - rect.left(), p.y - rect.top()])[0];
            let factor = f64::from((-scroll / 200.0).exp());
            shown = [x + (shown[0] - x) * factor, x + (shown[1] - x) * factor];
        }
    }
    if response.dragged_by(PointerButton::Primary) {
        let dx = f64::from(response.drag_delta().x) * frame.x_per_point();
        shown = [shown[0] - dx, shown[1] - dx];
    }
    if response.double_clicked() {
        d.zoom = None;
    } else if shown != range {
        let width = (shown[1] - shown[0]).clamp(0.05, full[1] - full[0]);
        let lo = shown[0].clamp(full[0], full[1] - width);
        d.zoom = Some([lo, lo + width]);
        if (width - (full[1] - full[0])).abs() < 1e-9 {
            d.zoom = None;
        }
    }
    if d.zoom.is_some_and(|z| z[0] < full[0] - 1e-9 || z[1] > full[1] + 1e-9) {
        d.zoom = None;
    }
    if d.zoom.is_some() {
        painter.text(
            rect.right_top() + vec2(-14.0, 8.0),
            egui::Align2::RIGHT_TOP,
            "double-click: whole range",
            mono(9.5),
            TEXT_MUTED,
        );
    }
}

fn message(ui: &mut Ui, rect: Rect, d: &Diffraction) {
    let text = match (&d.pattern, d.view) {
        (_, View::Electron) => match &d.saed {
            Some(Err(e)) => e.clone(),
            _ => "Computing…".into(),
        },
        (Some(Err(e)), _) => e.clone(),
        _ => "Computing…".into(),
    };
    ui.painter().text(
        rect.left_top() + vec2(16.0, 16.0),
        egui::Align2::LEFT_TOP,
        text,
        mono(11.0),
        TEXT_MUTED,
    );
}

/// One row per family; clicking a row picks its peak.
/// Left edge of the table's h k l column.
const HKL_LEFT: f32 = 194.0;

fn table(ui: &mut Ui, state: &mut UiState) {
    let rect = ui.available_rect_before_wrap();
    let d = &mut state.diffraction;
    let Some(pattern) = d.powder().cloned() else {
        message(ui, rect, d);
        return;
    };
    let rows: Vec<(usize, usize)> = pattern
        .peaks
        .iter()
        .enumerate()
        .flat_map(|(i, p)| (0..p.families.len()).map(move |j| (i, j)))
        .collect();
    // Right edges, but the left edge of h k l: four indices of a
    // hexagonal cell are wide.
    let columns: [(&str, f32); 6] = [
        ("2θ (°)", 80.0),
        ("d (Å)", 170.0),
        ("h k l", HKL_LEFT),
        ("m", 320.0),
        ("|F|", 390.0),
        ("I", 470.0),
    ];
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(12.0);
        let probe = match pattern.radiation.probe {
            Probe::XRay => "|F| in electrons",
            Probe::Neutron => "|F| in fm",
        };
        ui.label(
            RichText::new(format!("{} rows · {probe}", rows.len()))
                .font(mono(10.5))
                .color(TEXT_MUTED),
        );
        if ui.button("Copy").on_hover_text("The table as tab-separated text").clicked() {
            ui.ctx().copy_text(table_text(&pattern));
        }
    });
    ui.add_space(4.0);
    let header = widgets::table_row(ui, 22.0, Some(RAISED));
    let left = header.left() + 4.0;
    for (name, x) in columns {
        let text = caps(name, 9.5, TEXT_MUTED);
        if x == HKL_LEFT {
            widgets::cell(ui, header, left + x, text, TEXT_MUTED);
        } else {
            widgets::cell_right(ui, header, left + x, text, TEXT_MUTED);
        }
    }
    let height = 20.0;
    ScrollArea::vertical().id_salt("diffraction_table").auto_shrink(false).show_rows(
        ui,
        height,
        rows.len(),
        |ui, range| {
            for &(i, j) in &rows[range] {
                let peak = &pattern.peaks[i];
                let family = &peak.families[j];
                let fill = (d.selected == Some(i)).then_some(RAISED);
                let row = widgets::table_row(ui, height, fill);
                let response = ui.interact(
                    row,
                    ui.make_persistent_id(("diffraction_row", i, j)),
                    Sense::click(),
                );
                if response.clicked() {
                    d.selected = Some(i);
                }
                let first = j == 0;
                let text = |s: String| RichText::new(s).font(mono(11.0));
                let color = if first { TEXT_STRONG } else { TEXT };
                let left = row.left() + 4.0;
                if first {
                    widgets::cell_right(
                        ui,
                        row,
                        left + 80.0,
                        text(format!("{:.4}", peak.two_theta)),
                        color,
                    );
                    widgets::cell_right(
                        ui,
                        row,
                        left + 170.0,
                        text(format!("{:.5}", peak.d)),
                        color,
                    );
                }
                let hkl = text(hkl_text(family.hkl, pattern.hexagonal));
                widgets::cell(ui, row, left + HKL_LEFT, hkl, ACCENT);
                widgets::cell_right(
                    ui,
                    row,
                    left + 320.0,
                    text(family.multiplicity.to_string()),
                    TEXT,
                );
                widgets::cell_right(ui, row, left + 390.0, text(format!("{:.3}", family.f)), TEXT);
                widgets::cell_right(
                    ui,
                    row,
                    left + 470.0,
                    text(format!("{:.2}", family.intensity)),
                    TEXT,
                );
            }
        },
    );
}

/// The spots of the zone; the wheel zooms, a double click resets.
fn electron(ui: &mut Ui, state: &mut UiState) {
    let rect = ui.available_rect_before_wrap();
    let d = &mut state.diffraction;
    let Some(Ok(pattern)) = d.saed.clone() else {
        message(ui, rect, d);
        return;
    };
    let half = d.saed_zoom.unwrap_or_else(|| saed_half(&pattern, rect.size().into()));
    let plot = saed_plot(&pattern, half, &screen_palette(), d.show_labels, rect.size().into());
    let response =
        ui.interact(rect, ui.make_persistent_id("diffraction_saed"), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut canvas = ScreenCanvas::new(&painter, rect.min);
    let frame = plot::draw(&plot, &screen_style(), &mut canvas, rect.size().into());
    if let Some(p) = response.hover_pos() {
        let local = [p.x - rect.left(), p.y - rect.top()];
        let nearest = pattern
            .spots
            .iter()
            .map(|s| {
                let c = frame.to_canvas(s.position);
                (s, (c[0] - local[0]).hypot(c[1] - local[1]))
            })
            .filter(|(_, distance)| *distance <= 9.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((spot, _)) = nearest {
            let text = format!(
                "({})  d {:.4} Å  |g| {:.4} Å⁻¹\nr {:.2} mm  |F| {:.3} Å  I {:.2}",
                hkl_text(spot.hkl, pattern.hexagonal),
                spot.d,
                1.0 / spot.d,
                pattern.camera_constant / spot.d,
                spot.f,
                spot.intensity
            );
            response.clone().on_hover_ui_at_pointer(|ui| {
                ui.label(RichText::new(text).font(mono(10.5)).color(TEXT_STRONG));
            });
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let factor = f64::from((-scroll / 200.0).exp());
            d.saed_zoom = Some((half * factor).clamp(0.05, pattern.settings.g_max * 1.2));
        }
    }
    if response.double_clicked() {
        d.saed_zoom = None;
    }
}
