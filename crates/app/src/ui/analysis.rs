//! The ANALYSIS tab: the sites of the shown structure (coordination, bond
//! valence, oxidation states, polyhedron distortion), its radial
//! distributions and its Wulff shape, and the shown trajectory as a
//! molecular-dynamics run ([`super::md`]).

use std::collections::BTreeSet;

use egui::{Color32, PointerButton, Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use mergen3d_analysis::wulff::{EnergyUnit, SurfaceEnergy, miller_text};
use mergen3d_analysis::{Rdf, RdfSettings};

use super::theme::{
    ACCENT, BG, ERROR, LINE, LINE_SOFT, MEASURE, PANEL, RAISED, TEXT, TEXT_MUTED, TEXT_STRONG,
    WARN, caps, mono,
};
use super::widgets::{self, Segment};
use super::{Action, UiState, md};
use crate::analysis::rdf::{RdfLook, rdf_plot};
use crate::analysis::sites::{SiteTable, Source};
use crate::analysis::wulff::wulff_plot;
use crate::analysis::{Palette, SERIES_SCREEN, View};
use crate::plot::screen::ScreenCanvas;
use crate::plot::{self, Style};

/// What a file export writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalysisExport {
    SitesCsv,
    RdfCsv,
    RdfPlot,
    WulffPlot,
    WulffTable,
    WulffEnergies,
    /// The table and the plot of the MD page shown.
    MdCsv,
    MdPlot,
}

const SETTINGS_WIDTH: f32 = 248.0;
/// Width of the Wulff results beside the drawing.
const RESULTS_WIDTH: f32 = 300.0;

pub(super) fn color(c: Color32) -> plot::Color {
    c.to_srgba_unmultiplied()
}

/// Colors of the data in the window.
pub fn screen_palette() -> Palette {
    Palette {
        series: &SERIES_SCREEN,
        total: color(ACCENT),
        ink: color(BG),
        muted: color(TEXT_MUTED),
    }
}

pub(super) fn screen_style() -> Style {
    Style {
        background: None,
        frame: color(super::theme::LINE_STRONG),
        tick: color(super::theme::LINE_STRONG),
        text: color(TEXT_MUTED),
        tick_size: 9.5,
        label_size: 10.0,
        legend_fill: color(PANEL),
        legend_edge: color(LINE),
    }
}

pub(super) fn text(s: impl Into<String>) -> RichText {
    RichText::new(s).font(mono(11.0))
}

pub(super) fn note(ui: &mut Ui, s: impl Into<String>, color: Color32) {
    ui.label(RichText::new(s).font(mono(10.5)).color(color));
}

pub(super) fn caption(ui: &mut Ui, s: &str) {
    ui.add_space(6.0);
    ui.label(caps(s, 9.5, TEXT_MUTED));
}

pub fn show(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    if state.analysis.update() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
    header(ui, state);
    let full = ui.available_rect_before_wrap();
    let view = state.analysis.view;
    let missing = match view {
        View::Sites if !state.analysis.sites.has_atoms() => {
            Some("Open a structure to see its sites.")
        }
        View::Rdf if !state.analysis.rdf.has_atoms() => {
            Some("Open a structure to see its radial distributions.")
        }
        View::Wulff if !state.analysis.wulff.has_crystal() => {
            Some("Crystal shapes need a crystal: open a structure with a periodic cell.")
        }
        View::Md if !state.analysis.md.has_source() => {
            Some("Open a trajectory to see its energies, temperature, distances and diffusion.")
        }
        _ => None,
    };
    if let Some(message) = missing {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(text(message).color(TEXT_MUTED));
        });
        return;
    }
    let settings = Rect::from_min_max(full.min, pos2(full.left() + SETTINGS_WIDTH, full.bottom()));
    let content = Rect::from_min_max(pos2(settings.right(), full.top()), full.max);
    ui.painter().vline(settings.right(), full.y_range(), Stroke::new(1.0, LINE));
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(settings.shrink2(vec2(12.0, 8.0))));
    ScrollArea::vertical().id_salt(("analysis_settings", view as u8)).auto_shrink(false).show(
        &mut left,
        |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            match view {
                View::Sites => sites_settings(ui, state),
                View::Rdf => rdf_settings(ui, state),
                View::Wulff => wulff_settings(ui, state),
                View::Md => md::settings(ui, state),
            }
        },
    );
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(content));
    match view {
        View::Sites => sites_table(&mut right, state),
        View::Rdf => rdf_view(&mut right, state),
        View::Wulff => wulff_view(&mut right, state),
        View::Md => md::view(&mut right, state),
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
    let a = &mut state.analysis;
    let views = [View::Sites, View::Rdf, View::Wulff, View::Md];
    let segments = ["SITES", "RDF", "WULFF", "MD"].map(Segment::new);
    let selected = views.iter().position(|v| *v == a.view);
    for (i, response) in
        widgets::segmented(ui, "analysis_view", &segments, selected, 64.0).into_iter().enumerate()
    {
        if response.clicked() {
            a.view = views[i];
        }
    }
    ui.add_space(8.0);
    ui.label(text(summary(state)).font(mono(10.5)).color(TEXT_MUTED));
    let a = &state.analysis;
    let view = a.view;
    let sites = a.sites.table.is_some();
    let rdf = a.rdf.rdf().is_some();
    let shape = a.wulff.shape().is_some();
    let families = !a.wulff.families.is_empty();
    let run = a.md.has_result();
    let mut export = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match view {
        View::Sites => {
            if ui
                .add_enabled(sites, egui::Button::new("CSV…"))
                .on_hover_text("Every site: neighbours, bond lengths, BVS, oxidation state and the polyhedron measures")
                .clicked()
            {
                export = Some(AnalysisExport::SitesCsv);
            }
        }
        View::Rdf => {
            if ui
                .add_enabled(rdf, egui::Button::new("CSV…"))
                .on_hover_text("r, the total and every partial, with the running coordination numbers")
                .clicked()
            {
                export = Some(AnalysisExport::RdfCsv);
            }
            if ui
                .add_enabled(rdf, egui::Button::new("Plot…"))
                .on_hover_text("The plot as shown, on white: SVG or PDF (vector) or PNG")
                .clicked()
            {
                export = Some(AnalysisExport::RdfPlot);
            }
        }
        View::Wulff => {
            if ui
                .add_enabled(shape, egui::Button::new("Table CSV…"))
                .on_hover_text("Each family's energy, faces, area and area fraction, with the shape's measures")
                .clicked()
            {
                export = Some(AnalysisExport::WulffTable);
            }
            if ui
                .add_enabled(families, egui::Button::new("Energies CSV…"))
                .on_hover_text("The families and energies, to open again later")
                .clicked()
            {
                export = Some(AnalysisExport::WulffEnergies);
            }
            if ui
                .add_enabled(shape, egui::Button::new("Plot…"))
                .on_hover_text("The shape as shown, on white: SVG or PDF (vector) or PNG")
                .clicked()
            {
                export = Some(AnalysisExport::WulffPlot);
            }
        }
        View::Md => {
            if ui
                .add_enabled(run, egui::Button::new("CSV…"))
                .on_hover_text("Every frame's values, or the curves of the page shown")
                .clicked()
            {
                export = Some(AnalysisExport::MdCsv);
            }
            if ui
                .add_enabled(run, egui::Button::new("Plot…"))
                .on_hover_text("The plots as shown, on white: SVG or PDF (vector) or PNG")
                .clicked()
            {
                export = Some(AnalysisExport::MdPlot);
            }
        }
    });
    if let Some(kind) = export {
        state.actions.push(Action::ExportAnalysis(kind));
    }
}

fn summary(state: &UiState) -> String {
    let a = &state.analysis;
    match a.view {
        View::Sites => {
            let busy = if a.sites.job_running() { " · computing…" } else { "" };
            match &a.sites.table {
                Some(t) => {
                    let atoms: usize = t.rows.iter().map(|r| r.atoms).sum();
                    let mut s = format!("{} sites, {atoms} atoms", t.rows.len());
                    if let Some(gii) = t.instability(&a.sites.overrides) {
                        s.push_str(&format!(" · GII {gii:.3} v.u."));
                    }
                    s + busy
                }
                None => busy.trim_start_matches(" · ").to_owned(),
            }
        }
        View::Rdf => {
            let busy = if a.rdf.job_running() { " · computing…" } else { "" };
            match &a.rdf.result {
                Some(Ok(r)) => {
                    let what = match r.density {
                        Some(d) => format!("g(r), ρ {d:.4} Å⁻³"),
                        None => "pair distances (not periodic)".into(),
                    };
                    format!("{what} · {} pairs of elements{busy}", r.partials.len())
                }
                Some(Err(e)) => e.clone(),
                None => busy.trim_start_matches(" · ").to_owned(),
            }
        }
        View::Wulff => match &a.wulff.shape {
            Some(Ok(s)) => format!(
                "{} faces · γ̄ {:.4} {} · shape factor {:.3}",
                s.facets.len(),
                s.weighted_energy,
                a.wulff.unit.symbol(),
                s.shape_factor
            ),
            Some(Err(e)) => e.clone(),
            None => "Add face families and their surface energies".into(),
        },
        View::Md => md::summary(&a.md),
    }
}

// ---------------------------------------------------------------- SITES

fn sites_settings(ui: &mut Ui, state: &mut UiState) {
    let s = &mut state.analysis.sites;
    caption(ui, "Oxidation states");
    match &s.table {
        Some(t) if t.file_states => note(ui, "From the file", TEXT),
        Some(t) => match &t.estimate_error {
            Some(error) => note(ui, format!("Not estimated: {error}"), WARN),
            None => note(ui, "Estimated from the bond-valence sums, charge-neutral", TEXT),
        },
        None => note(ui, "…", TEXT_MUTED),
    }
    widgets::check(ui, &mut s.gga, "GGA-relaxed (distances × 1.015)", true).on_hover_text(
        "GGA overestimates bond lengths; the estimate shortens them first, as pymatgen does",
    );
    if let Some(table) = s.table.clone() {
        ui.add_space(2.0);
        for element in table.elements() {
            let auto = table
                .rows
                .iter()
                .find(|r| r.element == element)
                .and_then(|r| table.oxidation(r, &Default::default()))
                .map(|(v, _)| v);
            ui.horizontal(|ui| {
                ui.add_sized(
                    [28.0, 22.0],
                    egui::Label::new(text(element.symbol()).color(TEXT_STRONG)),
                );
                let mut set = s.overrides.contains_key(&element);
                if widgets::check(ui, &mut set, "set", true)
                    .on_hover_text("Use your own state for this element")
                    .changed()
                {
                    if set {
                        s.overrides.insert(element, auto.unwrap_or(0));
                    } else {
                        s.overrides.remove(&element);
                    }
                }
                match s.overrides.get_mut(&element) {
                    Some(value) => {
                        widgets::number_field(ui, value, -8..=9, 0.05, 0, 48.0);
                    }
                    None => {
                        let shown = auto.map_or("—".into(), signed);
                        ui.label(text(shown).color(TEXT_MUTED));
                    }
                }
            });
        }
    }
    caption(ui, "Coordination");
    note(
        ui,
        "Neighbours are the bonds of the 3D view: change them under Edit › Bonds.",
        TEXT_MUTED,
    );
    note(ui, "BVS: b = 0.37 Å, pairs within 4 Å.", TEXT_MUTED);

    let Some(table) = s.table.clone() else { return };
    let Some(row) = s.selected.and_then(|i| table.rows.get(i)) else { return };
    caption(ui, &format!("Bonds of {}", row.label));
    for (k, length) in row.lengths.iter().enumerate() {
        if k == 24 {
            note(ui, format!("… {} more", row.lengths.len() - k), TEXT_MUTED);
            break;
        }
        note(ui, format!("{length:.4} Å"), TEXT);
    }
    if row.lengths.is_empty() {
        note(ui, "No bonds", TEXT_MUTED);
    }
}

fn signed(v: i8) -> String {
    if v > 0 { format!("+{v}") } else { v.to_string() }
}

/// Columns of the site table: title, right edge (or left edge when the
/// column is text), and whether it is text.
const SITE_COLUMNS: [(&str, f32, bool); 15] = [
    ("Site", 0.0, true),
    ("Wyck", 120.0, false),
    ("CN", 152.0, false),
    ("Neighbours", 164.0, true),
    ("⟨d⟩ Å", 336.0, false),
    ("BVS", 392.0, false),
    ("Ox", 432.0, false),
    ("ΔV", 484.0, false),
    ("ECoN", 540.0, false),
    ("Δ", 604.0, false),
    ("λ", 670.0, false),
    ("σ² °²", 734.0, false),
    ("V Å³", 798.0, false),
    ("Shape", 812.0, true),
    ("", 960.0, false),
];
const TABLE_WIDTH: f32 = 964.0;

fn table_row(ui: &mut Ui, height: f32, fill: Option<Color32>) -> Rect {
    let width = TABLE_WIDTH.max(ui.available_width());
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 0.0, fill);
    }
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE_SOFT));
    rect
}

fn sites_table(ui: &mut Ui, state: &mut UiState) {
    let rect = ui.available_rect_before_wrap();
    let s = &mut state.analysis.sites;
    let Some(table) = s.table.clone() else {
        ui.painter().text(
            rect.left_top() + vec2(16.0, 16.0),
            egui::Align2::LEFT_TOP,
            "Computing…",
            mono(11.0),
            TEXT_MUTED,
        );
        return;
    };
    let overrides = s.overrides.clone();
    ScrollArea::horizontal().id_salt("analysis_sites_h").auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(4.0);
        let header = table_row(ui, 22.0, Some(RAISED));
        let left = header.left() + 12.0;
        for (name, x, is_text) in SITE_COLUMNS {
            let label = caps(name, 9.5, TEXT_MUTED);
            if is_text {
                widgets::cell(ui, header, left + x, label, TEXT_MUTED);
            } else {
                widgets::cell_right(ui, header, left + x, label, TEXT_MUTED);
            }
        }
        let height = 20.0;
        ScrollArea::vertical().id_salt("analysis_sites_v").auto_shrink(false).show_rows(
            ui,
            height,
            table.rows.len(),
            |ui, range| {
                for i in range {
                    site_row(ui, &table, i, &overrides, height, state);
                }
            },
        );
    });
}

fn site_row(
    ui: &mut Ui,
    table: &SiteTable,
    i: usize,
    overrides: &std::collections::BTreeMap<mergen3d_core::Element, i8>,
    height: f32,
    state: &mut UiState,
) {
    let row = &table.rows[i];
    let s = &mut state.analysis.sites;
    let fill = (s.selected == Some(i)).then_some(RAISED);
    let rect = table_row(ui, height, fill);
    let response = ui
        .interact(rect, ui.make_persistent_id(("analysis_site", i)), Sense::click())
        .on_hover_text(
            "Click: its bonds in the left column · double-click: center the 3D view on it",
        );
    if response.clicked() {
        s.selected = Some(i);
    }
    if response.double_clicked() {
        state.actions.push(Action::CenterOnAtom(row.atom));
    }
    let left = rect.left() + 12.0;
    let opt = |v: Option<f64>, d: usize| v.map_or("—".to_owned(), |v| format!("{v:.d$}"));
    let state_now = table.oxidation(row, overrides);
    let effective = row.effective();
    let p = row.polyhedron.as_ref();
    let deviation = row.bvs.zip(state_now).map(|(b, (v, _))| b - f64::from(v));
    let site = if row.occupancy < 0.999 {
        format!("{} {} ({:.2})", row.label, row.element.symbol(), row.occupancy)
    } else {
        format!("{} {}", row.label, row.element.symbol())
    };
    widgets::cell(ui, rect, left, text(site), TEXT_STRONG);
    let cells: [(f32, String, Color32); 12] = [
        (120.0, row.wyckoff.clone(), TEXT),
        (152.0, row.coordination().to_string(), TEXT_STRONG),
        (336.0, opt(row.mean_length(), 4), TEXT),
        (392.0, opt(row.bvs, 3), TEXT),
        (
            432.0,
            state_now.map_or("—".into(), |(v, _)| signed(v)),
            match state_now.map(|(_, s)| s) {
                Some(Source::Manual) => MEASURE,
                Some(Source::Estimate) => ACCENT,
                _ => TEXT,
            },
        ),
        (
            484.0,
            opt(deviation, 2),
            if deviation.is_some_and(|d| d.abs() > 0.5) { WARN } else { TEXT },
        ),
        (540.0, opt(effective.map(|e| e.0), 2), TEXT),
        (604.0, opt(p.map(|p| p.distortion), 4), TEXT),
        (670.0, opt(p.and_then(|p| p.elongation), 4), TEXT),
        (734.0, opt(p.and_then(|p| p.angle_variance), 2), TEXT),
        (798.0, opt(p.map(|p| p.volume), 3), TEXT),
        (0.0, String::new(), TEXT),
    ];
    for (x, value, color) in cells {
        if x > 0.0 {
            widgets::cell_right(ui, rect, left + x, text(value), color);
        }
    }
    widgets::cell(ui, rect, left + 164.0, text(row.neighbour_text()), ACCENT);
    widgets::cell(ui, rect, left + 812.0, text(p.map_or("—", |p| p.shape)), TEXT_MUTED);
}

// ------------------------------------------------------------------ RDF

fn rdf_settings(ui: &mut Ui, state: &mut UiState) {
    let r = &mut state.analysis.rdf;
    let rdf = r.rdf().cloned();
    rdf_controls(ui, &mut r.settings, &mut r.look, rdf.as_deref());
}

/// The range, the quantity and the curves of a radial distribution.
pub(super) fn rdf_controls(
    ui: &mut Ui,
    settings: &mut RdfSettings,
    look: &mut RdfLook,
    rdf: Option<&Rdf>,
) {
    caption(ui, "Range");
    let row = |ui: &mut Ui, name: &str, value: &mut f64, range, speed, decimals, unit: &str| {
        ui.horizontal(|ui| {
            ui.add_sized([70.0, 22.0], egui::Label::new(text(name).color(TEXT)));
            widgets::number_field(ui, value, range, speed, decimals, 70.0);
            ui.label(text(unit).color(TEXT_MUTED));
        });
    };
    row(ui, "r max", &mut settings.r_max, 1.0..=50.0, 0.05, 2, "Å");
    row(ui, "Step", &mut settings.step, 0.002..=0.5, 0.001, 3, "Å");
    row(ui, "Smoothing", &mut settings.sigma, 0.0..=1.0, 0.002, 3, "Å σ");
    if settings.step >= settings.r_max {
        settings.step = settings.r_max / 10.0;
    }
    caption(ui, "Show");
    ui.horizontal(|ui| {
        let running = look.running;
        let segments = [Segment::new("g(r)"), Segment::new("n(r)")];
        let picked =
            widgets::segmented(ui, "rdf_quantity", &segments, Some(usize::from(running)), 60.0);
        if picked[0].clicked() {
            look.running = false;
        }
        if picked[1].clone().on_hover_text("Running coordination: neighbours within r").clicked() {
            look.running = true;
        }
    });
    if !look.running {
        widgets::check(ui, &mut look.total, "Total", true);
    }
    let Some(rdf) = rdf else { return };
    caption(ui, "Pairs");
    ui.horizontal(|ui| {
        if ui.small_button("All").clicked() {
            look.partials = (0..rdf.partials.len()).collect();
        }
        if ui.small_button("None").clicked() {
            look.partials = BTreeSet::new();
        }
    });
    let palette = screen_palette();
    for (i, partial) in rdf.partials.iter().enumerate() {
        let mut on = look.partials.contains(&i);
        if swatch_check(ui, &mut on, &partial.name(), palette.color(i)) {
            if on {
                look.partials.insert(i);
            } else {
                look.partials.remove(&i);
            }
        }
    }
    if !rdf.normalized() {
        ui.add_space(6.0);
        note(ui, "Not periodic: curves count pairs per Å, not normalized by density.", TEXT_MUTED);
    }
}

/// A check box behind the color of its curve; true when it changed.
pub(super) fn swatch_check(ui: &mut Ui, on: &mut bool, name: &str, c: plot::Color) -> bool {
    ui.horizontal(|ui| {
        let (swatch, _) = ui.allocate_exact_size(vec2(10.0, 22.0), Sense::hover());
        ui.painter().rect_filled(
            Rect::from_center_size(swatch.center(), vec2(10.0, 3.0)),
            0.0,
            Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]),
        );
        widgets::check(ui, on, name, true).changed()
    })
    .inner
}

/// Text in the corner of an empty view.
pub(super) fn message(ui: &Ui, text: impl ToString, color: Color32) {
    ui.painter().text(
        ui.available_rect_before_wrap().left_top() + vec2(16.0, 16.0),
        egui::Align2::LEFT_TOP,
        text,
        mono(11.0),
        color,
    );
}

fn rdf_view(ui: &mut Ui, state: &mut UiState) {
    let r = &mut state.analysis.rdf;
    match (&r.result, r.rdf().cloned()) {
        (_, Some(rdf)) => rdf_curves(ui, "analysis_rdf", &rdf, &r.look, &mut r.zoom),
        (Some(Err(e)), _) => message(ui, e, TEXT_MUTED),
        _ => message(ui, "Computing…", TEXT_MUTED),
    }
}

/// The curves of a radial distribution with their readout and zoom.
pub(super) fn rdf_curves(
    ui: &mut Ui,
    id: &str,
    rdf: &Rdf,
    look: &RdfLook,
    zoom: &mut Option<[f64; 2]>,
) {
    let rect = ui.available_rect_before_wrap();
    let full = [0.0, rdf.settings.r_max];
    let range = zoom.unwrap_or(full);
    let plot = rdf_plot(rdf, look, range, &screen_palette());
    let response = ui.interact(rect, ui.make_persistent_id(id), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    let mut canvas = ScreenCanvas::new(&painter, rect.min);
    let frame = plot::draw(&plot, &screen_style(), &mut canvas, rect.size().into());

    if let Some(p) = response.hover_pos() {
        let local = [p.x - rect.left(), p.y - rect.top()];
        let x = frame.to_data(local)[0];
        let inside = local[0] >= frame.min[0] && local[0] <= frame.max[0];
        if inside && x >= 0.0 {
            let k = ((x / rdf.settings.step).round() as usize).min(rdf.r.len() - 1);
            let mut lines = format!("r {:.3} Å", rdf.r[k]);
            for layer in &plot.layers {
                if let plot::Mark::Line { points, .. } = &layer.mark
                    && let Some(point) = points.get(k)
                {
                    lines.push_str(&format!("\n{}  {:.3}", layer.name, point[1]));
                }
            }
            let at = rect.left() + frame.to_canvas([rdf.r[k], 0.0])[0];
            painter.vline(
                at,
                rect.top() + frame.min[1]..=rect.top() + frame.max[1],
                Stroke::new(1.0, MEASURE.gamma_multiply(0.5)),
            );
            readout(&response, lines);
        }
    }
    let wheel = f64::from(ui.input(|i| i.smooth_scroll_delta.y));
    pan_and_zoom(&response, rect, &frame, wheel, full, 0.2, zoom);
    if zoom.is_some() {
        painter.text(
            rect.right_top() + vec2(-14.0, 8.0),
            egui::Align2::RIGHT_TOP,
            "double-click: whole range",
            mono(9.5),
            TEXT_MUTED,
        );
    }
}

/// Lines of text beside the pointer.
pub(super) fn readout(response: &egui::Response, lines: String) {
    response.clone().on_hover_ui_at_pointer(|ui| {
        ui.label(RichText::new(lines).font(mono(10.5)).color(TEXT_STRONG));
    });
}

/// Zooms the x range about the pointer with `wheel`, pans it with a drag
/// and resets it with a double click; it stays inside `full` and at least
/// `least` wide.
pub(super) fn pan_and_zoom(
    response: &egui::Response,
    rect: Rect,
    frame: &plot::Frame,
    wheel: f64,
    full: [f64; 2],
    least: f64,
    zoom: &mut Option<[f64; 2]>,
) {
    let range = zoom.unwrap_or(full);
    let mut shown = range;
    if let Some(p) = response.hover_pos()
        && wheel != 0.0
    {
        let x = frame.to_data([p.x - rect.left(), p.y - rect.top()])[0];
        let factor = (-wheel / 200.0).exp();
        shown = [x + (shown[0] - x) * factor, x + (shown[1] - x) * factor];
    }
    if response.dragged_by(PointerButton::Primary) {
        let dx = f64::from(response.drag_delta().x) * frame.x_per_point();
        shown = [shown[0] - dx, shown[1] - dx];
    }
    if response.double_clicked() {
        *zoom = None;
    } else if shown != range {
        let whole = full[1] - full[0];
        let width = (shown[1] - shown[0]).clamp(least.min(whole), whole);
        let lo = shown[0].clamp(full[0], full[1] - width);
        *zoom = ((width - whole).abs() > 1e-9 * whole).then_some([lo, lo + width]);
    }
}

// ---------------------------------------------------------------- WULFF

fn wulff_settings(ui: &mut Ui, state: &mut UiState) {
    let w = &mut state.analysis.wulff;
    caption(ui, "Unit");
    let units = [EnergyUnit::JoulesPerSquareMetre, EnergyUnit::ElectronVoltsPerSquareAngstrom];
    let segments = [Segment::new("J/m²"), Segment::new("eV/Å²")];
    let picked = units.iter().position(|u| *u == w.unit);
    for (i, response) in
        widgets::segmented(ui, "wulff_unit", &segments, picked, 70.0).into_iter().enumerate()
    {
        if response.on_hover_text("The energies are converted").clicked() {
            w.set_unit(units[i]);
        }
    }
    caption(ui, "Face families · h k l · γ");
    let mut remove = None;
    let decimals = if w.unit == EnergyUnit::JoulesPerSquareMetre { 3 } else { 4 };
    let speed = if w.unit == EnergyUnit::JoulesPerSquareMetre { 0.005 } else { 0.0003 };
    let duplicates: Vec<Option<usize>> = match w.shape() {
        Some(shape) => shape.families.iter().map(|f| f.duplicate_of).collect(),
        None => Vec::new(),
    };
    for (i, family) in w.families.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            let swatch = SERIES_SCREEN[i % SERIES_SCREEN.len()];
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 22.0), Sense::hover());
            ui.painter().rect_filled(
                Rect::from_center_size(dot.center(), vec2(8.0, 8.0)),
                1.0,
                Color32::from_rgb(swatch[0], swatch[1], swatch[2]),
            );
            for index in &mut family.hkl {
                widgets::number_field(ui, index, -9..=9, 0.05, 0, 30.0);
            }
            widgets::number_field(ui, &mut family.energy, 0.0001..=100.0, speed, decimals, 64.0);
            if ui.small_button("×").on_hover_text("Remove this family").clicked() {
                remove = Some(i);
            }
            if let Some(Some(first)) = duplicates.get(i) {
                ui.label(text("=").color(WARN)).on_hover_text(format!(
                    "Equivalent to family {} by symmetry: its energy is used",
                    first + 1
                ));
            }
        });
    }
    if let Some(i) = remove {
        w.families.remove(i);
        w.selected = None;
    }
    ui.horizontal(|ui| {
        if ui.button("+ Add").on_hover_text("A family to fill in").clicked() {
            let energy = w.families.last().map_or(1.0, |f| f.energy);
            w.families.push(SurfaceEnergy { hkl: [1, 0, 0], energy });
        }
        if ui
            .button("Low-index")
            .on_hover_text("The families with indices up to 1 that symmetry tells apart, at γ = 1")
            .clicked()
        {
            let energy = match w.unit {
                EnergyUnit::JoulesPerSquareMetre => 1.0,
                EnergyUnit::ElectronVoltsPerSquareAngstrom => 0.0624,
            };
            w.add_low_index(energy);
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Open…").on_hover_text("h k l γ per line, CSV or spaces").clicked() {
            state.actions.push(Action::OpenSurfaceEnergies);
        }
        let w = &mut state.analysis.wulff;
        if ui.add_enabled(!w.families.is_empty(), egui::Button::new("Clear")).clicked() {
            w.families.clear();
            w.selected = None;
        }
    });
    let w = &mut state.analysis.wulff;
    caption(ui, "Drawing");
    widgets::check(ui, &mut w.labels, "hkl on the faces", true);
    if ui.button("Reset view").on_hover_text("c up, seen between a and b").clicked() {
        w.reset_orientation();
    }
    note(ui, "Drag to turn; families spread by the Laue group of the space group.", TEXT_MUTED);
}

fn wulff_view(ui: &mut Ui, state: &mut UiState) {
    let full = ui.available_rect_before_wrap();
    let w = &mut state.analysis.wulff;
    let Some(shape) = w.shape().cloned() else {
        let (message, color) = match &w.shape {
            Some(Err(e)) => (e.clone(), ERROR),
            _ => (
                "Add face families and their surface energies on the left, or Low-index to start."
                    .to_owned(),
                TEXT_MUTED,
            ),
        };
        ui.painter().text(
            full.left_top() + vec2(16.0, 16.0),
            egui::Align2::LEFT_TOP,
            message,
            mono(11.0),
            color,
        );
        return;
    };
    let split = (full.right() - RESULTS_WIDTH).max(full.left() + 120.0);
    let drawing = Rect::from_min_max(full.min, pos2(split, full.bottom()));
    let results = Rect::from_min_max(pos2(split, full.top()), full.max);
    let response =
        ui.interact(drawing, ui.make_persistent_id("analysis_wulff"), Sense::click_and_drag());
    if response.dragged_by(PointerButton::Primary) {
        let d = response.drag_delta();
        w.turn(f64::from(d.x) * 0.01, f64::from(d.y) * 0.01);
    }
    if response.double_clicked() {
        w.reset_orientation();
    }
    let w = &state.analysis.wulff;
    let plot =
        wulff_plot(&shape, w.lattice(), w.orientation, &screen_palette(), w.labels, w.selected);
    let painter = ui.painter_at(drawing);
    let mut canvas = ScreenCanvas::new(&painter, drawing.min);
    plot::draw(&plot, &screen_style(), &mut canvas, drawing.size().into());

    ui.painter().vline(split, full.y_range(), Stroke::new(1.0, LINE));
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(results.shrink2(vec2(12.0, 8.0))));
    ScrollArea::vertical().id_salt("analysis_wulff_results").auto_shrink(false).show(&mut right, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
        let unit = state.analysis.wulff.unit.symbol();
        caption(ui, "Families on the shape");
        for (i, family) in shape.families.iter().enumerate() {
            let selected = state.analysis.wulff.selected == Some(i);
            let line = format!(
                "{:<8} {:>7.4}  {:>2}/{:<2} {:>6.2}%",
                format!("({})", miller_text(family.hkl)),
                family.energy,
                family.facets,
                family.planes,
                100.0 * family.area_fraction
            );
            let c = SERIES_SCREEN[i % SERIES_SCREEN.len()];
            let color = if family.facets > 0 { Color32::from_rgb(c[0], c[1], c[2]) } else { TEXT_MUTED };
            let response = ui
                .selectable_label(selected, RichText::new(line).font(mono(10.5)).color(color))
                .on_hover_text("faces on the shape / planes in the family · share of the area; click to outline");
            if response.clicked() {
                state.analysis.wulff.selected = if selected { None } else { Some(i) };
            }
        }
        caption(ui, "Shape");
        let rows = [
            ("Weighted γ", format!("{:.4} {unit}", shape.weighted_energy)),
            ("Shape factor", format!("{:.4}", shape.shape_factor)),
            ("Anisotropy", format!("{:.4}", shape.anisotropy)),
            ("Faces", shape.facets.len().to_string()),
            ("Edges", shape.edges.len().to_string()),
            ("Vertices", shape.vertices.len().to_string()),
            ("Area", format!("{:.4}", shape.area)),
            ("Volume", format!("{:.4}", shape.volume)),
            ("R of equal volume", format!("{:.4}", shape.effective_radius)),
        ];
        for (name, value) in rows {
            ui.horizontal(|ui| {
                ui.add_sized([130.0, 18.0], egui::Label::new(text(name).color(TEXT_MUTED)));
                ui.label(text(value).color(TEXT_STRONG));
            });
        }
        note(ui, "Lengths in units of γ (the center to a face is its γ).", TEXT_MUTED);
    });
}
