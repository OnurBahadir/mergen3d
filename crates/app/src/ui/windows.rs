//! Floating windows: Properties (general and lighting, atoms, bonds),
//! Boundary, Bonds (search rules and hydrogen bonds), Polyhedra, Lattice
//! Planes, Vectors, Isosurfaces, Slices, Measurements, Orientation, Export
//! Image, About and error dialogs.

use egui::{Grid, RichText, ScrollArea, Slider, Ui, vec2};
use mergen3d_core::display::{Boundary, Completion, DisplayOptions};
use mergen3d_core::{BondRule, BondRules, ColorScheme, Element, default_pair};
use mergen3d_render::{Lighting, Stylize, ViewPreset};

use super::close::ShowWindow;
use super::theme::{ACCENT, TEXT, TEXT_DISABLED, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono};
use super::widgets::{self, Segment};
use super::{
    Action, LINE_WIDTH, PropertiesTab, Shading, UiState, VectorSource, projection_radios,
    view_along_buttons,
};
use crate::export::{ImageFormat, MAX_SIDE};
use crate::isosurfaces::{ColorSource, FieldChoice, Gradient, IsoLevel};
use crate::phases::Placement;
use crate::planes::{HydrogenBonds, LatticePlane};
use crate::polyhedra::{PolyhedraStyle, default_centers};
use crate::scene::{AtomStyle, BALL_AND_STICK_BOND, BondSettings, PairStats, group_thousands};
use crate::slices::SlicePlane;
use crate::vectors::{self, Anchor, MANUAL, VectorStyle};

/// Spheres a boundary may draw at most, as estimated before building.
pub const MAX_DRAWN: f64 = 10e6;

/// Widest boundary range along one axis, in cells.
const MAX_RANGE: f64 = 100.0;

pub fn show(ctx: &egui::Context, state: &mut UiState, now: f64) {
    error_dialog(ctx, state);
    properties(ctx, state);
    boundary(ctx, state);
    bonds(ctx, state);
    polyhedra(ctx, state);
    planes(ctx, state);
    vector_window(ctx, state);
    isosurface_window(ctx, state);
    slices_window(ctx, state);
    measurements(ctx, state);
    orientation(ctx, state, now);
    phase_window(ctx, state);
    export_window(ctx, state);
    super::render::render_window(ctx, state);
    export_progress(ctx, state);
    about(ctx, state);
    super::edit::table_window(ctx, state);
    super::data::show(ctx, state);
    super::transform::show(ctx, state);
}

/// Image sizes offered as buttons: a multiple of the 3D view, or a width.
const EXPORT_SIZES: [(&str, ExportSize); 6] = [
    ("View", ExportSize::Times(1)),
    ("×2", ExportSize::Times(2)),
    ("×4", ExportSize::Times(4)),
    ("4K", ExportSize::Wide(3840)),
    ("8K", ExportSize::Wide(7680)),
    ("16K", ExportSize::Wide(MAX_SIDE)),
];

#[derive(Clone, Copy)]
enum ExportSize {
    Times(u32),
    Wide(u32),
}

fn export_window(ctx: &egui::Context, state: &mut UiState) {
    if !state.windows.export || !state.export_size_known() {
        return;
    }
    let mut open = state.windows.export;
    let busy = state.export_progress.is_some();
    place(egui::Window::new("Export Image"), 165.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            let aspect = state.view_aspect();
            let options = &mut state.export;
            heading(ui, "Size");
            let (mut width, mut height) = (options.width, options.height);
            Grid::new("export_size").num_columns(4).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
                ui.label("Width");
                let w = widgets::number_field(ui, &mut width, 1..=MAX_SIDE, 4.0, 0, 72.0);
                ui.label("Height");
                let h = widgets::number_field(ui, &mut height, 1..=MAX_SIDE, 4.0, 0, 72.0);
                ui.end_row();
                if state.export_locked && w.changed() {
                    height =
                        (f64::from(width) / aspect).round().clamp(1.0, f64::from(MAX_SIDE)) as u32;
                } else if state.export_locked && h.changed() {
                    width =
                        (f64::from(height) * aspect).round().clamp(1.0, f64::from(MAX_SIDE)) as u32;
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (name, size) in EXPORT_SIZES {
                    if ui.button(name).clicked() {
                        let [vw, vh] = state.viewport_px.map(|v| v.max(1));
                        (width, height) = match size {
                            ExportSize::Times(n) => (vw * n, vh * n),
                            ExportSize::Wide(w) => (w, (f64::from(w) / aspect).round() as u32),
                        };
                        // Keep the shape when a side would pass the limit.
                        let over = f64::from(width.max(height)) / f64::from(MAX_SIDE);
                        if over > 1.0 {
                            width = (f64::from(width) / over).floor() as u32;
                            height = (f64::from(height) / over).floor() as u32;
                        }
                    }
                }
            });
            (options.width, options.height) = (width.max(1), height.max(1));
            widgets::check(ui, &mut state.export_locked, "Same shape as the 3D view", true);
            let scale = f64::from(options.height) / f64::from(state.viewport_px[1].max(1));
            note(ui, format!("Lines, labels and rings grow with it: ×{scale:.2} the view."));

            heading(ui, "Print size");
            ui.horizontal(|ui| {
                widgets::number_field(ui, &mut options.dpi, 1.0..=10_000.0, 1.0, 0, 64.0);
                ui.label("dpi");
            });
            let (w_cm, h_cm) = options.print_size_cm();
            let page = if options.format.is_vector() { "Page " } else { "" };
            note(
                ui,
                format!(
                    "{page}{w_cm:.1} × {h_cm:.1} cm ({:.2} × {:.2} in)",
                    w_cm / 2.54,
                    h_cm / 2.54
                ),
            );

            heading(ui, "File");
            for format in ImageFormat::ALL {
                ui.radio_value(&mut options.format, format, format.name());
            }
            let vector = options.format.is_vector();
            if options.format == ImageFormat::Exr {
                note(ui, "Linear light, premultiplied alpha.");
            }
            if vector {
                note(ui, "Atoms, bonds, lines and text stay shapes;");
                note(ui, "surfaces, slices and volumes go in as pictures.");
                note(ui, "No ambient occlusion, shadows or depth of field.");
            }
            let tip = if vector {
                "Leaves the background out"
            } else {
                "Renders twice, over black and over white"
            };
            widgets::check(ui, &mut options.transparent, "Transparent background", true)
                .on_hover_text(tip);
            let tip = if vector {
                "Vector images leave the selection rings out"
            } else {
                "Draw the selection rings into the image too"
            };
            widgets::check(ui, &mut options.marks, "Selection marks", !vector).on_hover_text(tip);
            let mb = options.memory() as f64 / 1e6;
            let unit = if vector { "units" } else { "pixels" };
            note(
                ui,
                format!(
                    "{} × {} {unit}, {mb:.0} MB while rendering",
                    options.width, options.height
                ),
            );
            ui.add_space(6.0);
            if ui.add_enabled(!busy, egui::Button::new("Export...")).clicked() {
                state.actions.push(Action::StartExport);
            }
        },
    );
    state.windows.export = open;
}

/// While an image renders: its progress, and a way to stop.
fn export_progress(ctx: &egui::Context, state: &mut UiState) {
    let Some(progress) = state.export_progress else { return };
    let modal = egui::Modal::new(egui::Id::unique("export_progress")).show(ctx, |ui| {
        ui.set_width(320.0);
        ui.label(caps("Rendering image", 10.0, TEXT_MUTED));
        ui.add_space(6.0);
        let (w, h) = (state.export.width, state.export.height);
        ui.label(RichText::new(format!("{w} × {h}, {}", state.export.format.name())).color(TEXT));
        ui.add_space(6.0);
        ui.add(egui::ProgressBar::new(progress).show_percentage());
        ui.add_space(6.0);
        if ui.button("Cancel").clicked() {
            state.actions.push(Action::CancelExport);
        }
    });
    // The modal stays until the export ends; Escape cancels it.
    if modal.should_close() {
        state.actions.push(Action::CancelExport);
    }
}

pub(super) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(caps(text, 10.0, TEXT_MUTED));
}

pub(super) fn note(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).font(mono(10.5)).color(TEXT_MUTED));
}

/// Where windows first open: below the toolbar, over the 3D view.
pub(super) fn place(window: egui::Window<'_>, offset: f32) -> egui::Window<'_> {
    window.default_pos(egui::pos2(380.0 + offset, 130.0 + offset))
}

fn error_dialog(ctx: &egui::Context, state: &mut UiState) {
    let Some((title, message)) = &state.error else { return };
    let mut dismissed = false;
    let mut open = true;
    egui::Window::new(title.as_str())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show_closable(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(RichText::new(message.as_str()).color(TEXT));
            ui.add_space(8.0);
            dismissed = ui.button("OK").clicked();
        });
    if dismissed || !open {
        state.error = None;
    }
}

/// Lighting models as a segmented control; also in the Style panel.
pub(super) fn lighting_segments(ui: &mut Ui, state: &mut UiState) {
    let selected = Lighting::ALL.iter().position(|&l| l == state.lighting);
    let segments = [Segment::new("REALISTIC"), Segment::new("CLASSIC"), Segment::new("STYLIZED")];
    let tips = [
        "Physically based light, ambient occlusion, soft shadows",
        "Flat Phong shading without shadows, like classic structure viewers",
        "Banded toon shading with contour lines",
    ];
    let responses = widgets::segmented(ui, "lighting", &segments, selected, 0.0);
    for ((response, lighting), tip) in responses.into_iter().zip(Lighting::ALL).zip(tips) {
        if response.on_hover_text(tip).clicked() && state.lighting != lighting {
            state.set_lighting(lighting);
        }
    }
}

/// The looks of stylized lighting, shown while it is picked; also in the
/// Style panel.
pub(super) fn stylize_segments(ui: &mut Ui, state: &mut UiState) {
    let selected = Stylize::ALL.iter().position(|&s| s == state.shading.stylize);
    let segments = [Segment::new("TOON"), Segment::new("PASTEL")];
    let tips = [
        "Banded shading with black contour lines",
        "Soft colors lightened toward white, without shadows, lines in a darker shade",
    ];
    let responses = widgets::segmented(ui, "stylize", &segments, selected, 0.0);
    for ((response, stylize), tip) in responses.into_iter().zip(Stylize::ALL).zip(tips) {
        if response.on_hover_text(tip).clicked() {
            state.shading.stylize = stylize;
        }
    }
}

fn properties(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.properties;
    place(egui::Window::new("Properties"), 0.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            let tabs = [PropertiesTab::General, PropertiesTab::Atoms, PropertiesTab::Bonds];
            let active = tabs.iter().position(|&t| t == state.windows.properties_tab);
            let labels = ["General", "Atoms", "Bonds"];
            if let Some(i) =
                widgets::underline_tabs(ui, "properties_tabs", &labels, active.unwrap_or(0))
            {
                state.windows.properties_tab = tabs[i];
            }
            ui.add_space(4.0);
            match state.windows.properties_tab {
                PropertiesTab::General => general_tab(ui, state),
                PropertiesTab::Atoms => atoms_tab(ui, state),
                PropertiesTab::Bonds => bond_style_tab(ui, state),
            }
        },
    );
    state.windows.properties = open;
}

fn general_tab(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Background");
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(&mut state.background);
        ui.label("3D view background");
    });
    heading(ui, "Lighting");
    lighting_segments(ui, state);
    let stylized = state.lighting == Lighting::Stylized;
    if stylized {
        ui.add_space(4.0);
        stylize_segments(ui, state);
    }
    ui.add_space(4.0);
    let realistic = state.lighting == Lighting::Realistic;
    let pastel = stylized && state.shading.stylize == Stylize::Pastel;
    Grid::new("shading").num_columns(2).spacing(vec2(14.0, 6.0)).show(ui, |ui| {
        let shading = &mut state.shading;
        if pastel {
            ui.label("Pastel");
            ui.add(Slider::new(&mut shading.pastel, 0.0..=1.0))
                .on_hover_text("How far the colors are lightened toward white");
            ui.end_row();
        }
        ui.label("Ambient occlusion");
        ui.add_enabled(!pastel, Slider::new(&mut shading.ambient_occlusion, 0.0..=1.0))
            .on_hover_text("Darkens creases and contacts between atoms")
            .on_disabled_hover_text("Pastel draws no shading");
        ui.end_row();
        ui.label("Occlusion reach");
        ui.add(Slider::new(&mut shading.occlusion_radius, 0.5..=8.0).suffix(" Å"))
            .on_hover_text("How far atoms shade each other");
        ui.end_row();
        ui.label("Shadows");
        ui.add_enabled(!pastel, Slider::new(&mut shading.shadows, 0.0..=1.0))
            .on_disabled_hover_text("Pastel draws no shadows");
        ui.end_row();
        ui.label("Outlines");
        ui.add(Slider::new(&mut shading.outlines, 0.0..=1.0))
            .on_hover_text("Contour lines along silhouettes");
        ui.end_row();
        ui.label("Exposure");
        ui.add_enabled(realistic, Slider::new(&mut shading.exposure, 0.25..=4.0).logarithmic(true))
            .on_disabled_hover_text("Realistic lighting only");
        ui.end_row();
        ui.label("Line width");
        ui.add(Slider::new(&mut state.line_width, 0.5..=4.0).suffix(" pt"))
            .on_hover_text("Unit cell edges and wireframe bonds; scales with the display");
        ui.end_row();
    });
    widgets::check(ui, &mut state.shading.antialiasing, "Temporal anti-aliasing", true)
        .on_hover_text("Smooths edges and refines still views over 32 frames");
    ui.add_space(4.0);
    if ui.button("Reset lighting").clicked() {
        let stylize = state.shading.stylize;
        state.shading = Shading { stylize, ..Shading::of(state.lighting) };
        state.line_width = LINE_WIDTH;
    }
}

fn atoms_tab(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Size");
    // Applied in the shader every frame; only the framing radius changes.
    if ui.add(Slider::new(&mut state.radius_scale, 0.2..=2.0).text("radius scale")).changed() {
        state.actions.push(Action::StyleChanged);
    }
    heading(ui, "Color scheme");
    let mut changed = false;
    let selected = ColorScheme::ALL.iter().position(|&s| s == state.palette.scheme);
    let segments = [Segment::new("JMOL"), Segment::new("RASMOL CPK")];
    let tips = ["One color per element (Jmol)", "RasMol's CPK colors, shared by element groups"];
    let responses = widgets::segmented(ui, "color_scheme", &segments, selected, 0.0);
    for ((response, scheme), tip) in responses.into_iter().zip(ColorScheme::ALL).zip(tips) {
        if response.on_hover_text(tip).clicked() && state.palette.scheme != scheme {
            state.palette.scheme = scheme;
            changed = true;
        }
    }
    heading(ui, "Elements");
    let elements = state.built.elements.clone();
    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        Grid::new("element_styles").num_columns(5).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
            ui.label(caps("Color", 9.5, TEXT_MUTED));
            ui.label(caps("El", 9.5, TEXT_MUTED));
            ui.label(caps("Name", 9.5, TEXT_MUTED));
            ui.label(caps("Radius Å", 9.5, TEXT_MUTED));
            ui.label("");
            ui.end_row();
            for element in elements {
                let palette = &mut state.palette;
                let mut color = palette.color(element);
                if ui.color_edit_button_srgb(&mut color).changed() {
                    palette.set_color(element, color);
                    changed = true;
                }
                ui.label(RichText::new(element.symbol()).font(mono(12.0)).color(TEXT_STRONG));
                ui.label(RichText::new(element.name()).color(TEXT_MUTED));
                let mut radius = palette.radius(element);
                if widgets::number_field(ui, &mut radius, 0.05..=5.0, 0.01, 2, 64.0).changed() {
                    palette.set_radius(element, radius);
                    changed = true;
                }
                if palette.is_changed(element) {
                    if ui.small_button("Reset").clicked() {
                        palette.reset(element);
                        changed = true;
                    }
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
    });
    note(ui, "Radius: van der Waals radius (Alvarez 2013).");
    note(ui, "Ball-and-stick draws 30 % of it.");
    if changed {
        state.actions.push(Action::PaletteChanged);
    }
    super::render::element_materials(ui, state);
    heading(ui, "Displacement ellipsoids");
    let adp = state.built.displacements;
    let ellipsoids = &mut state.ellipsoids;
    let mut redraw = widgets::check(ui, &mut ellipsoids.show, "Draw atoms as ellipsoids", adp)
        .on_disabled_hover_text("The file gives no displacement parameters")
        .changed();
    let mut percent = ellipsoids.probability * 100.0;
    let response = ui.add_enabled(
        adp && ellipsoids.show,
        Slider::new(&mut percent, 1.0..=99.0).step_by(1.0).suffix(" %").text("probability"),
    );
    ellipsoids.probability = percent / 100.0;
    redraw |= response.drag_stopped() || (response.changed() && !response.dragged());
    if adp {
        note(ui, "From the file's U or B; isotropic atoms are spheres.");
    }
    if state.flat_ellipsoids > 0 {
        ui.label(
            RichText::new(format!(
                "{} atoms have no ellipsoid: U is not positive definite",
                group_thousands(state.flat_ellipsoids)
            ))
            .font(mono(10.5))
            .color(WARN),
        );
    }
    if redraw {
        state.actions.push(Action::EllipsoidsChanged);
    }
}

fn bond_style_tab(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Ball-and-stick bonds");
    ui.add(Slider::new(&mut state.bond_radius, 0.03..=0.4).suffix(" Å").text("radius"));
    if ui.button("Default radius").clicked() {
        state.bond_radius = BALL_AND_STICK_BOND;
    }
    heading(ui, "Which atoms bond");
    note(ui, "Distance rules per element pair, and the boundary,");
    note(ui, "are set in their own windows.");
    ui.horizontal(|ui| {
        if ui.button("Bond rules...").clicked() {
            state.windows.bonds = true;
        }
        if ui.button("Boundary...").clicked() {
            state.windows.boundary = true;
        }
    });
}

/// Apply and Reset buttons of the windows that rebuild the scene.
fn apply_row(ui: &mut Ui, state: &mut UiState, changed: bool, allowed: bool) -> bool {
    let mut reset = false;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        reset = ui.button("Defaults").clicked();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let busy = state.busy.is_some();
            let response = widgets::outline_button(ui, "Apply", changed && allowed && !busy, 96.0);
            let response = if busy {
                response.on_disabled_hover_text("Wait for the current job to finish")
            } else {
                response
            };
            if response.clicked() {
                state.actions.push(Action::Rebuild);
            }
            if changed {
                ui.label(RichText::new("not applied").font(mono(10.5)).color(WARN));
            }
        });
    });
    reset
}

/// Spheres a boundary shows, roughly: the atoms of a cell times the cells.
fn estimated_spheres(atoms: usize, boundary: &Boundary) -> f64 {
    let cells: f64 = (0..3).map(|i| (boundary.max[i] - boundary.min[i]).max(0.0)).product();
    atoms as f64 * cells.max(1.0)
}

fn boundary(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.boundary;
    place(egui::Window::new("Boundary"), 30.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            if !state.built.periodic {
                note(ui, "Without a unit cell every atom is shown once.");
                return;
            }
            heading(ui, "Range of fractional coordinates");
            let draft = &mut state.display_draft;
            Grid::new("boundary_range").num_columns(3).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                ui.label("");
                ui.label(caps("from", 9.5, TEXT_MUTED));
                ui.label(caps("to", 9.5, TEXT_MUTED));
                ui.end_row();
                for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                    ui.label(RichText::new(name).font(mono(12.0)).italics().color(TEXT_MUTED));
                    let b = &mut draft.boundary;
                    let range = -MAX_RANGE..=MAX_RANGE;
                    widgets::number_field(ui, &mut b.min[axis], range.clone(), 0.01, 3, 72.0);
                    widgets::number_field(ui, &mut b.max[axis], range, 0.01, 3, 72.0);
                    b.max[axis] = b.max[axis].clamp(b.min[axis], b.min[axis] + MAX_RANGE);
                    ui.end_row();
                }
            });
            ui.add_space(2.0);
            let presets: [(&str, f64, f64); 4] = [
                ("1×1×1", 0.0, 1.0),
                ("2×2×2", 0.0, 2.0),
                ("3×3×3", 0.0, 3.0),
                ("−1 → 2", -1.0, 2.0),
            ];
            let current = presets
                .iter()
                .position(|&(_, lo, hi)| draft.boundary == Boundary { min: [lo; 3], max: [hi; 3] });
            let segments = presets.map(|(label, ..)| Segment::new(label));
            let responses = widgets::segmented(ui, "boundary_presets", &segments, current, 0.0);
            for (response, (_, lo, hi)) in responses.into_iter().zip(presets) {
                if response.clicked() {
                    draft.boundary = Boundary { min: [lo; 3], max: [hi; 3] };
                }
            }

            heading(ui, "Beyond the boundary");
            let choices = [
                (Completion::None, "Nothing", "Only atoms inside the range"),
                (
                    Completion::Neighbours,
                    "Bonded neighbours",
                    "Atoms bonded to an atom inside: complete coordination shells",
                ),
                (
                    Completion::Molecules,
                    "Whole molecules",
                    "The rest of every molecule reaching inside; frameworks are not grown",
                ),
            ];
            for (completion, label, tip) in choices {
                ui.radio_value(&mut draft.completion, completion, label).on_hover_text(tip);
            }

            let estimate = estimated_spheres(state.built.atoms, &draft.boundary);
            let allowed = estimate <= MAX_DRAWN;
            ui.add_space(4.0);
            if allowed {
                note(ui, format!("≈ {} atoms inside", group_thousands(estimate as usize)));
            } else {
                ui.label(
                    RichText::new(format!(
                        "≈ {} atoms: more than the {} that can be drawn",
                        group_thousands(estimate as usize),
                        group_thousands(MAX_DRAWN as usize)
                    ))
                    .font(mono(10.5))
                    .color(WARN),
                );
            }
            let changed = state.display_draft != state.built.options;
            if apply_row(ui, state, changed, allowed) {
                state.display_draft = DisplayOptions::default();
            }
        },
    );
    state.windows.boundary = open;
}

/// Styles a phase may take, as the Phase window offers them.
const PHASE_STYLES: [(&str, AtomStyle); 5] = [
    ("Ball", AtomStyle::BallAndStick),
    ("Space", AtomStyle::SpaceFilling),
    ("Poly", AtomStyle::Polyhedral),
    ("Wire", AtomStyle::Wireframe),
    ("Stick", AtomStyle::Stick),
];

/// One phase drawn over the first structure: visibility, style, placement
/// and boundary.
fn phase_window(ctx: &egui::Context, state: &mut UiState) {
    let Some(k) = state.windows.phase else { return };
    if k == 0 || k > state.phases.len() {
        state.windows.phase = None;
        return;
    }
    let (mut open, mut changed, mut remove) = (true, false, false);
    let busy = state.busy.is_some();
    let periodic_first = state.built.periodic;
    let row = &mut state.phases[k - 1];
    // The boundary edited starts as the phase's when the window shows it.
    let draft = match &mut state.phase_draft {
        Some((shown, draft)) if *shown == k => draft,
        other => &mut other.insert((k, row.options)).1,
    };
    let window = egui::Window::new(format!("Phase {}", k + 1)).id(egui::Id::unique("phase_window"));
    place(window, 60.0).open(&mut open).resizable(false).show_closable(ctx, |ui| {
        ui.label(RichText::new(row.name.as_str()).color(TEXT_STRONG));
        note(ui, format!("{} atoms", group_thousands(row.atoms)));
        changed |= widgets::check(ui, &mut row.settings.visible, "Visible", true).changed();

        heading(ui, "Style");
        let current = PHASE_STYLES.iter().position(|&(_, s)| s == row.settings.style);
        let segments = PHASE_STYLES.map(|(label, _)| Segment::new(label));
        let responses = widgets::segmented(ui, "phase_style", &segments, current, 0.0);
        for (response, (_, style)) in responses.into_iter().zip(PHASE_STYLES) {
            if response.clicked() && row.settings.style != style {
                row.settings.style = style;
                changed = true;
            }
        }

        heading(ui, "Placement");
        let placement = &mut row.settings.placement;
        let unit = if periodic_first { "fractional, first cell" } else { "Å" };
        ui.horizontal(|ui| {
            ui.label("Origin").on_hover_text("Where this phase's origin goes");
            changed |= triple(ui, &mut placement.origin, 0.01, 4);
            note(ui, unit);
        });
        Grid::new("phase_axes").num_columns(4).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
            ui.label("");
            ui.label(caps("this phase [uvw]", 9.5, TEXT_MUTED));
            ui.label("");
            ui.label(caps("first phase [uvw]", 9.5, TEXT_MUTED));
            ui.end_row();
            ui.label("Along")
                .on_hover_text("This direction of the phase lies along that of the first");
            changed |= triple(ui, &mut placement.along[0], 0.05, 0);
            ui.label(RichText::new("||").font(mono(12.0)).color(TEXT_MUTED));
            changed |= triple(ui, &mut placement.along[1], 0.05, 0);
            ui.end_row();
            ui.label("Toward").on_hover_text(
                "This direction of the phase turns toward that of the first, in the plane they make with the pair above",
            );
            changed |= triple(ui, &mut placement.toward[0], 0.05, 0);
            ui.label(RichText::new("→").font(mono(12.0)).color(TEXT_MUTED));
            changed |= triple(ui, &mut placement.toward[1], 0.05, 0);
            ui.end_row();
        });
        if let Some(problem) = &row.problem {
            ui.label(RichText::new(format!("Not placed: {problem}")).font(mono(10.5)).color(WARN));
        }
        if ui.button("Reset placement").clicked() && *placement != Placement::default() {
            *placement = Placement::default();
            changed = true;
        }

        heading(ui, "Boundary");
        if row.periodic {
            Grid::new("phase_boundary").num_columns(3).spacing(vec2(12.0, 6.0)).show(ui, |ui| {
                ui.label("");
                ui.label(caps("from", 9.5, TEXT_MUTED));
                ui.label(caps("to", 9.5, TEXT_MUTED));
                ui.end_row();
                for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                    ui.label(RichText::new(name).font(mono(12.0)).italics().color(TEXT_MUTED));
                    let b = &mut draft.boundary;
                    let range = -MAX_RANGE..=MAX_RANGE;
                    widgets::number_field(ui, &mut b.min[axis], range.clone(), 0.01, 3, 72.0);
                    widgets::number_field(ui, &mut b.max[axis], range, 0.01, 3, 72.0);
                    b.max[axis] = b.max[axis].clamp(b.min[axis], b.min[axis] + MAX_RANGE);
                    ui.end_row();
                }
            });
            let estimate = estimated_spheres(row.atoms, &draft.boundary);
            let allowed = estimate <= MAX_DRAWN;
            note(ui, format!("≈ {} atoms inside, in this phase's cell", group_thousands(estimate as usize)));
            let edited = *draft != row.options;
            ui.horizontal(|ui| {
                let response = widgets::outline_button(ui, "Apply", edited && allowed && !busy, 96.0);
                if response.clicked() {
                    row.options = *draft;
                    changed = true;
                }
                if edited {
                    ui.label(RichText::new("not applied").font(mono(10.5)).color(WARN));
                }
            });
        } else {
            note(ui, "Without a unit cell every atom is shown once.");
        }

        ui.add_space(8.0);
        if ui.button("Remove phase").on_hover_text("Stop drawing this structure here").clicked() {
            remove = true;
        }
    });
    if changed {
        state.actions.push(Action::PhasesChanged);
    }
    if remove {
        state.actions.push(Action::RemovePhase(k));
        state.phase_draft = None;
        open = false;
    }
    state.windows.phase = open.then_some(k);
}

/// Three number fields side by side; true if one changed.
fn triple(ui: &mut Ui, values: &mut [f64; 3], speed: f64, decimals: usize) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut changed = false;
        for v in values {
            changed |=
                widgets::number_field(ui, v, -100.0..=100.0, speed, decimals, 52.0).changed();
        }
        changed
    })
    .inner
}

/// What decides whether a pair bonds, for the rules table.
fn rule_source(rules: &BondRules, a: Element, b: Element, ionic: bool) -> &'static str {
    if rules.pair(a, b).is_some() {
        if rules.is_default_pair(a, b) { "table" } else { "edited" }
    } else if rules.range(a, b, ionic).is_some() {
        "radii"
    } else if a.covalent_radius().is_none() || b.covalent_radius().is_none() {
        "no radii"
    } else if rules.covalent_fallback && ionic && a.is_metal() && b.is_metal() {
        "cations"
    } else {
        "off"
    }
}

/// The range a pair gets when it is turned on.
fn default_range(rules: &BondRules, a: Element, b: Element) -> (f64, f64) {
    if let Some(rule) = default_pair(a, b).filter(|r| r.max > r.min) {
        return (rule.min, rule.max);
    }
    let radii = a.covalent_radius().zip(b.covalent_radius());
    let max = radii.map_or(3.0, |(ra, rb)| f64::from(ra) + f64::from(rb) + rules.tolerance);
    (rules.min_distance, max)
}

fn stats_text(stats: &[PairStats], a: Element, b: Element) -> String {
    let key = if a <= b { (a, b) } else { (b, a) };
    match stats.iter().find(|s| (s.a, s.b) == key) {
        Some(s) if (s.longest - s.shortest) < 5e-4 => {
            format!("{}  {:.3}", group_thousands(s.count), s.shortest)
        }
        Some(s) => format!("{}  {:.3}–{:.3}", group_thousands(s.count), s.shortest, s.longest),
        None => "0".into(),
    }
}

fn bonds(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.bonds;
    place(egui::Window::new("Bonds"), 60.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            let built = &state.built;
            let draft = &mut state.bond_draft;
            let from_file = built.file_bonds && draft.from_file;
            if built.file_bonds {
                widgets::check(ui, &mut draft.from_file, "Use the bonds listed in the file", true)
                    .on_hover_text("MOL/SDF bond blocks and PDB CONECT records");
            }
            heading(ui, "Element pairs");
            let ionic = built.ionic;
            let elements = &built.elements;
            let rules = &mut draft.rules;
            ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                ui.add_enabled_ui(!from_file, |ui| {
                    Grid::new("bond_pairs").num_columns(7).spacing(vec2(10.0, 4.0)).show(
                        ui,
                        |ui| {
                            for title in
                                ["", "Pair", "Rule", "Min Å", "Max Å", "Bonds  length Å", ""]
                            {
                                ui.label(caps(title, 9.5, TEXT_MUTED));
                            }
                            ui.end_row();
                            for (i, &a) in elements.iter().enumerate() {
                                for &b in &elements[i..] {
                                    pair_row(ui, rules, a, b, ionic, &built.stats);
                                    ui.end_row();
                                }
                            }
                        },
                    );
                });
            });
            heading(ui, "Pairs without a rule");
            ui.add_enabled_ui(!from_file, |ui| {
                widgets::check(
                    ui,
                    &mut rules.covalent_fallback,
                    "Bond when closer than r₁ + r₂ + tolerance",
                    true,
                )
                .on_hover_text("Covalent radii (Cordero et al. 2008)");
                ui.horizontal(|ui| {
                    ui.label("Tolerance");
                    widgets::number_field(ui, &mut rules.tolerance, 0.0..=2.0, 0.005, 2, 64.0);
                    ui.label(RichText::new("Å").color(TEXT_MUTED));
                });
                widgets::check(
                    ui,
                    &mut rules.ionic_heuristic,
                    "No metal–metal bonds when anions are present",
                    true,
                )
                .on_hover_text("Keeps the cations of ionic solids (Sr and Ti in SrTiO₃) apart");
            });
            note(ui, "Table: bond lengths (Allen et al. 1987); metal–oxygen");
            note(ui, "from bond valence R₀ − 0.45 to R₀ + 0.85 Å (Brese & O'Keeffe 1991).");
            let changed = state.bond_draft != state.built.bond_settings;
            if apply_row(ui, state, changed, true) {
                state.bond_draft = BondSettings::default();
            }
            ui.separator();
            hydrogen_bonds(ui, state);
        },
    );
    state.windows.bonds = open;
}

/// Hydrogen bonds D–H···A among the drawn atoms, applied at once.
fn hydrogen_bonds(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Hydrogen bonds");
    let settings = &mut state.hydrogen_bonds;
    let mut changed = widgets::check(ui, &mut settings.show, "Draw D–H···A as dashes", true)
        .on_hover_text("Donors and acceptors: N, O, F")
        .changed();
    ui.add_enabled_ui(settings.show, |ui| {
        Grid::new("hbond_criteria").num_columns(3).spacing(vec2(10.0, 4.0)).show(ui, |ui| {
            let criteria = &mut settings.criteria;
            ui.label("H···A at most");
            changed |=
                widgets::number_field(ui, &mut criteria.max_distance, 1.0..=4.0, 0.01, 2, 64.0)
                    .changed();
            ui.label(RichText::new("Å").color(TEXT_MUTED));
            ui.end_row();
            ui.label("D–H···A at least");
            changed |=
                widgets::number_field(ui, &mut criteria.min_angle, 90.0..=180.0, 0.5, 1, 64.0)
                    .changed();
            ui.label(RichText::new("°").color(TEXT_MUTED));
            ui.end_row();
        });
    });
    ui.horizontal(|ui| {
        if ui.button("Defaults").clicked() {
            *settings = HydrogenBonds { show: settings.show, ..HydrogenBonds::default() };
            changed = true;
        }
        if settings.show {
            note(ui, format!("{} found", group_thousands(state.hydrogen_bonds_found)));
        }
    });
    if changed {
        state.actions.push(Action::HydrogenBondsChanged);
    }
}

fn planes(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.planes;
    let mut changed = false;
    place(egui::Window::new("Lattice Planes"), 150.0)
        .open(&mut open)
        .resizable(false)
        .show_closable(ctx, |ui| {
            let Some(lattice) = state.built.lattice else {
                note(ui, "Molecules have no lattice planes.");
                return;
            };
            let mut remove = None;
            Grid::new("lattice_planes").num_columns(9).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                for title in ["", "h", "k", "l", "At", "d Å", "Color", "Opacity", ""] {
                    ui.label(caps(title, 9.5, TEXT_MUTED));
                }
                ui.end_row();
                for (i, plane) in state.planes.iter_mut().enumerate() {
                    changed |= widgets::check(ui, &mut plane.visible, "", true).changed();
                    for index in &mut plane.hkl {
                        changed |=
                            widgets::number_field(ui, index, -12..=12, 0.05, 0, 36.0).changed();
                    }
                    changed |=
                        widgets::number_field(ui, &mut plane.offset, -24.0..=24.0, 0.01, 2, 52.0)
                            .on_hover_text("h x + k y + l z = this, so 1 is one spacing d out")
                            .changed();
                    let d = mergen3d_geometry::d_spacing(&lattice, plane.hkl);
                    let d = if d.is_finite() { format!("{d:.4}") } else { "—".to_owned() };
                    ui.label(RichText::new(d).font(mono(11.0)).color(TEXT));
                    changed |= ui.color_edit_button_srgb(&mut plane.color).changed();
                    let response =
                        ui.add(Slider::new(&mut plane.opacity, 0.0..=1.0).show_value(false));
                    changed |= response.changed();
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = remove {
                state.planes.remove(i);
                changed = true;
            }
            if state.planes.is_empty() {
                note(ui, "No planes yet.");
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                for hkl in [[1, 0, 0], [1, 1, 0], [1, 1, 1]] {
                    let [h, k, l] = hkl;
                    if ui.button(format!("Add ({h}{k}{l})")).clicked() {
                        state.planes.push(LatticePlane::new(hkl, state.planes.len()));
                        changed = true;
                    }
                }
            });
            note(ui, "Planes are cut to the boundary.");
        });
    state.windows.planes = open;
    if changed {
        state.actions.push(Action::PlanesChanged);
    }
}

/// A level or value with four significant digits, or in scientific
/// notation when very small or large.
pub fn level_text(v: f64) -> String {
    let magnitude = v.abs();
    if v == 0.0 {
        "0".to_owned()
    } else if !(1e-3..1e4).contains(&magnitude) {
        format!("{v:.3e}")
    } else {
        let decimals = (3 - magnitude.log10().floor() as i32).clamp(0, 6) as usize;
        format!("{v:.decimals$}")
    }
}

fn isosurface_window(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.isosurfaces;
    let mut changed = false;
    place(egui::Window::new("Isosurfaces"), 105.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            ui.set_width(390.0);
            let Some(info) = state.volume.clone() else {
                note(ui, "The open file has no volumetric data: open a CHGCAR,");
                note(ui, "LOCPOT, ELFCAR, cube or XSF file with a grid.");
                return;
            };
            let style = &mut state.isosurfaces;
            changed |= widgets::check(ui, &mut style.show, "Show isosurfaces", true).changed();
            let unit = info.quantity.unit();
            let with_unit = |v: f64| {
                if unit.is_empty() { level_text(v) } else { format!("{} {unit}", level_text(v)) }
            };
            heading(ui, "Data");
            Grid::new("isosurface_data").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                let key = |ui: &mut Ui, text: &str| {
                    ui.label(caps(text, 9.5, TEXT_MUTED));
                };
                let value = |ui: &mut Ui, text: String| {
                    ui.label(RichText::new(text).font(mono(11.0)).color(TEXT));
                };
                key(ui, "Quantity");
                let name = info.quantity.name();
                value(ui, if unit.is_empty() { name.to_owned() } else { format!("{name} ({unit})") });
                ui.end_row();
                key(ui, "Grid");
                let [x, y, z] = info.dims;
                let wraps = if info.periodic { "periodic" } else { "not periodic" };
                value(ui, format!("{x} × {y} × {z} points, {wraps}"));
                ui.end_row();
                key(ui, "Field");
                let current = info.choices.iter().find(|(c, _)| *c == style.field);
                let shown = current.map_or("—", |(_, n)| n.as_str());
                egui::ComboBox::from_id_salt("isosurface_field").selected_text(shown).show_ui(
                    ui,
                    |ui| {
                        for (choice, name) in &info.choices {
                            let selected = *choice == style.field;
                            if ui.selectable_label(selected, name).clicked() && !selected {
                                state.actions.push(Action::IsosurfaceField(*choice));
                            }
                        }
                    },
                );
                ui.end_row();
                key(ui, "Range");
                let stats = &info.stats;
                value(
                    ui,
                    format!(
                        "{} … {}",
                        level_text(f64::from(stats.min)),
                        with_unit(f64::from(stats.max))
                    ),
                );
                ui.end_row();
                key(ui, "Mean");
                value(ui, with_unit(stats.mean));
                ui.end_row();
            });
            heading(ui, "Levels");
            let range = info.range;
            let lobes = range.signed && style.both_signs;
            let own_colors = style.coloring.source == ColorSource::Levels;
            let mut remove = None;
            Grid::new("isosurface_levels").num_columns(6).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                let level_title = if range.signed { "± level" } else { "Level" };
                let titles = ["", level_title, "+", if lobes { "−" } else { "" }, "Opacity", ""];
                for title in titles {
                    ui.label(caps(title, 9.5, TEXT_MUTED));
                }
                ui.end_row();
                for (i, level) in style.levels.iter_mut().enumerate() {
                    changed |= widgets::check(ui, &mut level.visible, "", true).changed();
                    let [lo, hi] = range.range;
                    let slider = Slider::new(&mut level.level, lo..=hi)
                        .logarithmic(range.logarithmic)
                        .custom_formatter(|v, _| level_text(v));
                    // Room for the widest value (-1.234e-5), so that the
                    // window does not widen under a slider being dragged.
                    let width = ui.spacing().interact_size.x;
                    ui.spacing_mut().interact_size.x = 72.0;
                    changed |= ui.add(slider).changed();
                    ui.spacing_mut().interact_size.x = width;
                    // Colors from data replace the levels' own.
                    ui.add_enabled_ui(own_colors, |ui| {
                        changed |= ui.color_edit_button_srgb(&mut level.color).changed();
                    });
                    if lobes {
                        ui.add_enabled_ui(own_colors, |ui| {
                            changed |= ui.color_edit_button_srgb(&mut level.negative).changed();
                        });
                    } else {
                        ui.label("");
                    }
                    let opacity = Slider::new(&mut level.opacity, 0.0..=1.0).show_value(false);
                    changed |= ui.add(opacity).changed();
                    if ui.small_button("Remove").clicked() {
                        remove = Some(i);
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = remove {
                style.levels.remove(i);
                changed = true;
            }
            if style.levels.is_empty() {
                note(ui, "No levels: add one.");
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Add level").clicked() {
                    // Halfway (on the slider's scale) between the last level
                    // and the top.
                    let [lo, hi] = range.range;
                    let last = style.levels.last().map_or(lo, |l| l.level);
                    let level = if range.logarithmic && last > 0.0 {
                        (last * hi).sqrt()
                    } else {
                        0.5 * (last + hi)
                    };
                    style.levels.push(IsoLevel::new(range.clamp(level), style.levels.len()));
                    changed = true;
                }
                if ui
                    .button("Default level")
                    .on_hover_text("Put the first level where it shows the field well")
                    .clicked()
                {
                    state.actions.push(Action::DefaultIsosurfaceLevel);
                }
            });
            heading(ui, "Colors");
            changed |= coloring_controls(ui, state.color_volume.as_ref(), &info, style, &mut state.actions);
            heading(ui, "Options");
            if range.signed {
                changed |= widgets::check(ui, &mut style.both_signs, "Negative lobes too", true)
                    .on_hover_text("Also draw where the values fall below −level")
                    .changed();
            }
            let tiles = info.tiles;
            let response =
                widgets::check(ui, &mut style.follow_boundary, "Fill the boundary", tiles);
            let response = if tiles {
                response.on_hover_text("Repeat the cell's surfaces over the boundary, cut at its faces")
            } else {
                response.on_disabled_hover_text("The grid does not span the unit cell")
            };
            changed |= response.changed();
            ui.add_space(4.0);
            note(ui, format!("{} triangles", group_thousands(state.isosurface_triangles as usize)));
            if let Some((fit, [x, y, z])) = info.stored {
                let precision = if fit.half { "16-bit" } else { "32-bit" };
                note(ui, format!("GPU: {x} × {y} × {z} points, {precision} floats"));
                if fit.half || fit.factor > 1 {
                    let thinned = if fit.factor > 1 {
                        format!(", every {}. point", fit.factor)
                    } else {
                        String::new()
                    };
                    ui.label(
                        RichText::new(format!(
                            "The grid is too large for the GPU: reduced{thinned}. Files keep every value."
                        ))
                        .font(mono(10.5))
                        .color(WARN),
                    );
                }
            }
        },
    );
    state.windows.isosurfaces = open;
    if changed {
        state.actions.push(Action::IsosurfacesChanged);
    }
}

fn slices_window(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.slices;
    // Planes or visibility changed: sample again; or only the colors.
    let (mut changed, mut restyled) = (false, false);
    place(egui::Window::new("Slices"), 120.0).open(&mut open).resizable(false).show_closable(ctx, |ui| {
        ui.set_width(410.0);
        let Some(info) = state.volume.clone() else {
            note(ui, "The open file has no volumetric data: open a CHGCAR,");
            note(ui, "LOCPOT, ELFCAR, cube or XSF file with a grid.");
            return;
        };
        let field_name = |field: FieldChoice| {
            info.choices.iter().find(|(c, _)| *c == field).map_or("—", |(_, n)| n.as_str())
        };
        let mut remove = None;
        Grid::new("slices").num_columns(4).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            for (i, slice) in state.slices.iter_mut().enumerate() {
                changed |= widgets::check(ui, &mut slice.visible, "", true).changed();
                let outside = matches!(state.slice_samples.get(i), Some(None));
                let mut name = slice.plane.name();
                if outside {
                    name.push_str("  (outside)");
                }
                let text = RichText::new(name).font(mono(11.0));
                if ui
                    .selectable_label(state.map_slice == i, text)
                    .on_hover_text("Edit this slice below and show it on the 2D map")
                    .clicked()
                {
                    state.map_slice = i;
                }
                ui.label(RichText::new(field_name(slice.field)).font(mono(10.5)).color(TEXT_MUTED));
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            state.slices.remove(i);
            if i < state.slice_samples.len() {
                state.slice_samples.remove(i);
            }
            if state.map_slice >= i && state.map_slice > 0 {
                state.map_slice -= 1;
            }
            changed = true;
        }
        if state.slices.is_empty() {
            note(ui, "No slices yet: add a lattice plane or a plane through three atoms.");
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(caps("h k l", 9.5, TEXT_MUTED));
            for index in &mut state.slice_hkl {
                widgets::number_field(ui, index, -12..=12, 0.05, 0, 36.0);
            }
            let hkl = state.slice_hkl;
            if ui
                .add_enabled(hkl != [0; 3], egui::Button::new("Add plane"))
                .on_hover_text("The plane (h k l) through the middle of the boundary")
                .clicked()
            {
                state.actions.push(Action::AddLatticeSlice(hkl));
            }
            // Three spheres, or three atoms with their images.
            let three = state.status.selected == 3 || state.edit.count == 3;
            if ui
                .add_enabled(three, egui::Button::new("Through 3 atoms"))
                .on_hover_text("The plane through the three selected atoms; the map runs from the first to the second")
                .on_disabled_hover_text("Select exactly three atoms")
                .clicked()
            {
                state.actions.push(Action::AddSliceThroughSelection);
            }
        });
        let index = state.map_slice;
        let samples = state.slice_samples.get(index).cloned().flatten();
        let Some(slice) = state.slices.get_mut(index) else { return };
        heading(ui, "Selected slice");
        let unit = info.quantity.unit();
        Grid::new("slice_settings").num_columns(2).spacing(vec2(12.0, 5.0)).show(ui, |ui| {
            let key = |ui: &mut Ui, text: &str| {
                ui.label(caps(text, 9.5, TEXT_MUTED));
            };
            key(ui, "Plane");
            match &mut slice.plane {
                SlicePlane::Lattice { hkl, offset } => {
                    ui.horizontal(|ui| {
                        for index in hkl.iter_mut() {
                            changed |=
                                widgets::number_field(ui, index, -12..=12, 0.05, 0, 36.0).changed();
                        }
                        if *hkl == [0; 3] {
                            hkl[2] = 1;
                        }
                    });
                    ui.end_row();
                    key(ui, "At");
                    let boundary = state.built.options.boundary;
                    let (min, max) = if state.built.lattice.is_some() {
                        (boundary.min, boundary.max)
                    } else {
                        ([0.0; 3], [1.0; 3])
                    };
                    let reach = |pick: fn(f64, f64) -> f64| -> f64 {
                        (0..3).map(|a| pick(f64::from(hkl[a]) * min[a], f64::from(hkl[a]) * max[a])).sum()
                    };
                    let (lo, hi) = (reach(f64::min), reach(f64::max));
                    ui.horizontal(|ui| {
                        let slider = Slider::new(offset, lo..=hi.max(lo + 1e-6))
                            .step_by(0.0)
                            .custom_formatter(|v, _| format!("{v:.3}"));
                        changed |= ui
                            .add(slider)
                            .on_hover_text("h x + k y + l z = this, so 1 is one spacing d from the origin")
                            .changed();
                        if let Some(lattice) = state.built.lattice {
                            let d = mergen3d_geometry::d_spacing(&lattice, *hkl);
                            if d.is_finite() {
                                note(
                                    ui,
                                    format!("d = {d:.4} Å · {:.3} Å from the origin", *offset * d),
                                );
                            }
                        }
                    });
                }
                SlicePlane::Atoms { labels, .. } => {
                    ui.label(RichText::new(labels.join(" – ")).font(mono(11.0)).color(TEXT));
                }
            }
            ui.end_row();
            key(ui, "Field");
            egui::ComboBox::from_id_salt("slice_field")
                .selected_text(field_name(slice.field))
                .show_ui(ui, |ui| {
                    for (choice, name) in &info.choices {
                        let selected = *choice == slice.field;
                        if ui.selectable_label(selected, name).clicked() && !selected {
                            state.actions.push(Action::SliceField(index, *choice));
                        }
                    }
                });
            ui.end_row();
            key(ui, "Scale");
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("slice_gradient")
                    .selected_text(slice.gradient.name())
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for gradient in Gradient::ALL {
                            restyled |= ui
                                .selectable_value(&mut slice.gradient, gradient, gradient.name())
                                .changed();
                        }
                    });
                gradient_bar(ui, slice.gradient, vec2(110.0, 12.0));
            });
            ui.end_row();
            key(ui, "Range");
            ui.horizontal(|ui| {
                let [lo, hi] = &mut slice.range;
                let speed = f64::from((*hi - *lo).abs().max(1e-12)) * 0.005;
                fn drag(v: &mut f32, speed: f64) -> egui::DragValue<'_> {
                    egui::DragValue::new(v).speed(speed).custom_formatter(|v, _| level_text(v))
                }
                restyled |= ui.add(drag(lo, speed)).changed();
                ui.label("…");
                restyled |= ui.add(drag(hi, speed)).changed();
                if ui.button("Fit").on_hover_text("Span the values on the slice").clicked()
                    && let Some(samples) = &samples
                {
                    slice.fit_range(samples);
                    restyled = true;
                }
                let log = widgets::check(ui, &mut slice.logarithmic, "Log", true)
                    .on_hover_text("A logarithmic scale, for densities spanning decades");
                if log.changed() {
                    if let Some(samples) = &samples {
                        slice.fit_range(samples);
                    }
                    restyled = true;
                }
            });
            ui.end_row();
            key(ui, "Contours");
            ui.horizontal(|ui| {
                restyled |= widgets::number_field(ui, &mut slice.contours, 0..=64, 0.1, 0, 40.0)
                    .on_hover_text("Lines evenly spaced in the scale between the range's ends")
                    .changed();
                let [r, g, b, a] = slice.contour_color;
                let mut color = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
                let response = egui::widgets::color_picker::color_edit_button_srgba(
                    ui,
                    &mut color,
                    egui::widgets::color_picker::Alpha::OnlyBlend,
                );
                if response.changed() {
                    slice.contour_color = color.to_srgba_unmultiplied();
                    restyled = true;
                }
            });
            ui.end_row();
            key(ui, "Opacity");
            restyled |= ui.add(Slider::new(&mut slice.opacity, 0.0..=1.0).show_value(false)).changed();
            ui.end_row();
        });
        ui.add_space(4.0);
        match &samples {
            Some(samples) => {
                let range = format!(
                    "{} … {}",
                    level_text(f64::from(samples.min)),
                    level_text(f64::from(samples.max))
                );
                let [nu, nv] = samples.counts;
                note(ui, format!("Values on the slice: {range} {unit}; {nu} × {nv} samples"));
            }
            None => note(ui, "The plane misses the boundary."),
        }
        ui.add_space(2.0);
        if ui.button("Show the 2D map").clicked() {
            state.actions.push(Action::ShowMap);
        }
    });
    state.windows.slices = open;
    if changed {
        state.actions.push(Action::SlicesChanged);
    } else if restyled {
        state.actions.push(Action::SliceStylesChanged);
    }
}

/// What the isosurfaces are colored by, the gradient and its range;
/// whether a setting the surfaces show changed.
fn coloring_controls(
    ui: &mut Ui,
    other: Option<&crate::isosurfaces::VolumeFile>,
    info: &crate::isosurfaces::VolumeInfo,
    style: &mut crate::isosurfaces::IsosurfaceStyle,
    actions: &mut Vec<Action>,
) -> bool {
    let mut changed = false;
    let mut sources: Vec<(ColorSource, String)> =
        vec![(ColorSource::Levels, "Level colors".into())];
    sources.extend(info.choices.iter().map(|(c, n)| (ColorSource::Field(*c), n.clone())));
    if let Some(other) = other {
        let file = other.name();
        sources.extend(
            FieldChoice::all(&other.volume)
                .into_iter()
                .map(|c| (ColorSource::Other(c), format!("{file}: {}", c.name(&other.volume)))),
        );
    }
    let coloring = &mut style.coloring;
    Grid::new("isosurface_colors").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
        ui.label(caps("Color by", 9.5, TEXT_MUTED));
        ui.horizontal(|ui| {
            let shown = sources
                .iter()
                .find(|(s, _)| *s == coloring.source)
                .map_or("—", |(_, n)| n.as_str());
            egui::ComboBox::from_id_salt("isosurface_color_source")
                .selected_text(shown)
                .width(190.0)
                .show_ui(ui, |ui| {
                    for (source, name) in &sources {
                        let selected = *source == coloring.source;
                        if ui.selectable_label(selected, name).clicked() && !selected {
                            actions.push(Action::IsosurfaceColoring(*source));
                        }
                    }
                });
            if ui
                .button("Other file…")
                .on_hover_text(
                    "Color by the values of another file over the same box, such as a LOCPOT",
                )
                .clicked()
            {
                actions.push(Action::OpenColorVolume);
            }
        });
        ui.end_row();
        if coloring.source == ColorSource::Levels {
            return;
        }
        ui.label(caps("Scale", 9.5, TEXT_MUTED));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("isosurface_gradient")
                .selected_text(coloring.gradient.name())
                .width(130.0)
                .show_ui(ui, |ui| {
                    for gradient in Gradient::ALL {
                        changed |= ui
                            .selectable_value(&mut coloring.gradient, gradient, gradient.name())
                            .changed();
                    }
                });
            gradient_bar(ui, coloring.gradient, vec2(120.0, 12.0));
        });
        ui.end_row();
        ui.label(caps("Range", 9.5, TEXT_MUTED));
        ui.horizontal(|ui| {
            let [lo, hi] = &mut coloring.range;
            let speed = f64::from((*hi - *lo).abs().max(1e-12)) * 0.005;
            fn drag(v: &mut f32, speed: f64) -> egui::DragValue<'_> {
                egui::DragValue::new(v).speed(speed).custom_formatter(|v, _| level_text(v))
            }
            changed |= ui.add(drag(lo, speed)).changed();
            ui.label("…");
            changed |= ui.add(drag(hi, speed)).changed();
            if ui.button("Fit").on_hover_text("Span the values seen on the surfaces").clicked() {
                actions.push(Action::FitIsosurfaceColors);
            }
        });
        ui.end_row();
    });
    changed
}

/// A strip showing `gradient` from its low end (left) to its high one.
pub(super) fn gradient_bar(ui: &mut Ui, gradient: Gradient, size: egui::Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let steps = 48;
    let width = rect.width() / steps as f32;
    for i in 0..steps {
        let [r, g, b] = gradient.at((i as f32 + 0.5) / steps as f32);
        let x = rect.left() + i as f32 * width;
        let part = egui::Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(x + width + 0.5, rect.bottom()),
        );
        ui.painter().rect_filled(part, 0.0, egui::Color32::from_rgb(r, g, b));
    }
}

fn vector_window(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.vectors;
    let mut changed = false;
    place(egui::Window::new("Vectors"), 120.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            ui.set_width(330.0);
            changed |= widgets::check(ui, &mut state.vectors.show, "Show vectors", true).changed();
            heading(ui, "Source");
            let manual = VectorSource {
                name: MANUAL.to_owned(),
                atoms: state.manual_vectors.len(),
                longest: state.manual_vectors.values().map(|v| v.length()).fold(0.0, f64::max),
            };
            let sources: Vec<VectorSource> =
                state.built.vector_columns.iter().cloned().chain([manual]).collect();
            for source in &sources {
                let unit = vectors::unit(&source.name);
                let facts = format!(
                    "{} atoms · {:.3}{}{unit}",
                    group_thousands(source.atoms),
                    source.longest,
                    if unit.is_empty() { "" } else { " " }
                );
                let selected = state.vectors.source == source.name;
                let name = vectors::source_name(&source.name);
                if widgets::radio_row(ui, selected, &name, &facts, true).clicked() && !selected {
                    state.vectors = VectorStyle::for_source(&source.name, source.longest);
                    changed = true;
                }
            }
            if state.built.vector_columns.is_empty() {
                note(ui, "The file gives no per-atom vectors.");
            }

            heading(ui, "Arrows");
            let current = sources.iter().find(|s| s.name == state.vectors.source);
            let longest = current.map_or(0.0, |s| s.longest);
            let unit = vectors::unit(&state.vectors.source);
            let style = &mut state.vectors;
            Grid::new("vector_style").num_columns(3).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                ui.label(RichText::new("Length").color(TEXT));
                let speed = (style.scale * 0.01).max(1e-4);
                changed |= widgets::number_field(ui, &mut style.scale, 1e-4..=1e4, speed, 3, 72.0)
                    .on_hover_text("Arrow length in Å per unit of the vector")
                    .changed();
                ui.horizontal(|ui| {
                    let per = if unit.is_empty() { "unit" } else { unit };
                    ui.label(RichText::new(format!("Å per {per}")).color(TEXT_MUTED));
                    let tip = "The longest vector 1.5 Å long (a mode's 2.5 Å), or 3 Å if centered";
                    if ui.small_button("Auto").on_hover_text(tip).clicked() {
                        style.scale = vectors::auto_scale(&style.source, longest, style.anchor);
                        changed = true;
                    }
                });
                ui.end_row();
                ui.label(RichText::new("Radius").color(TEXT));
                changed |= widgets::number_field(ui, &mut style.radius, 0.01..=1.0, 0.002, 3, 72.0)
                    .changed();
                ui.label(RichText::new("Å").color(TEXT_MUTED));
                ui.end_row();
                ui.label(RichText::new("Color").color(TEXT));
                changed |= ui.color_edit_button_srgb(&mut style.color).changed();
                ui.label("");
                ui.end_row();
                ui.label(RichText::new("On atom").color(TEXT));
                let anchors = [Anchor::Tail, Anchor::Center];
                let selected = anchors.iter().position(|&a| a == style.anchor);
                let segments = [Segment::new("TAIL"), Segment::new("MIDDLE")];
                let tips = ["The arrow starts at the atom", "The atom is at the arrow's middle"];
                let responses = widgets::segmented(ui, "vector_anchor", &segments, selected, 0.0);
                for ((response, anchor), tip) in responses.into_iter().zip(anchors).zip(tips) {
                    if response.on_hover_text(tip).clicked() && style.anchor != anchor {
                        style.anchor = anchor;
                        changed = true;
                    }
                }
                ui.end_row();
            });

            heading(ui, "Set by hand");
            let lattice = state.built.lattice;
            if lattice.is_none() {
                state.vector_along_axes = false;
            }
            ui.horizontal(|ui| {
                for value in &mut state.vector_input {
                    widgets::number_field(ui, value, -1e3..=1e3, 0.01, 3, 64.0);
                }
                let frames =
                    [Segment::new("XYZ"), Segment { label: "ABC", enabled: lattice.is_some() }];
                let selected = Some(usize::from(state.vector_along_axes));
                let tips = ["Cartesian x, y, z", "Along unit vectors parallel to a, b, c"];
                let responses = widgets::segmented(ui, "vector_frame", &frames, selected, 0.0);
                for (i, (response, tip)) in responses.into_iter().zip(tips).enumerate() {
                    if response.on_hover_text(tip).clicked() {
                        state.vector_along_axes = i == 1;
                    }
                }
            });
            let selected = state.status.selected;
            ui.horizontal(|ui| {
                let set = ui.add_enabled(
                    selected > 0,
                    egui::Button::new(format!("Set on {} selected", group_thousands(selected))),
                );
                if set.on_disabled_hover_text("Select atoms first").clicked() {
                    let input = glam::DVec3::from_array(state.vector_input);
                    let cartesian = match lattice {
                        Some(lattice) if state.vector_along_axes => {
                            vectors::crystal_axes(&lattice) * input
                        }
                        _ => input,
                    };
                    state.actions.push(Action::SetVectors(cartesian));
                }
                let any = !state.manual_vectors.is_empty();
                if ui
                    .add_enabled(any && selected > 0, egui::Button::new("Clear selected"))
                    .clicked()
                {
                    state.actions.push(Action::ClearVectors { all: false });
                }
                if ui.add_enabled(any, egui::Button::new("Clear all")).clicked() {
                    state.actions.push(Action::ClearVectors { all: true });
                }
            });
            note(ui, "Every image of a selected atom gets the vector.");
            ui.add_space(4.0);
            note(ui, format!("{} arrows drawn", group_thousands(state.vectors_drawn)));
        },
    );
    state.windows.vectors = open;
    if changed {
        state.actions.push(Action::VectorsChanged);
    }
}

fn measurements(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.measurements;
    let mut changed = false;
    place(egui::Window::new("Measurements"), 135.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            changed |= widgets::check(ui, &mut state.show_measurements, "Show in the view", true)
                .changed();
            let mut remove = None;
            if state.measurements.is_empty() {
                note(ui, "None yet.");
            } else {
                ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    Grid::new("measurements").num_columns(4).spacing(vec2(12.0, 4.0)).show(
                        ui,
                        |ui| {
                            for title in ["", "Atoms", "Value", ""] {
                                ui.label(caps(title, 9.5, TEXT_MUTED));
                            }
                            ui.end_row();
                            for (i, m) in state.measurements.iter().enumerate() {
                                ui.label(caps(m.kind.name(), 9.5, TEXT_MUTED));
                                ui.label(RichText::new(&m.label).font(mono(11.0)).color(TEXT));
                                ui.label(
                                    RichText::new(m.text()).font(mono(12.0)).color(TEXT_STRONG),
                                );
                                if ui.small_button("Remove").clicked() {
                                    remove = Some(i);
                                }
                                ui.end_row();
                            }
                        },
                    );
                });
            }
            if let Some(i) = remove {
                state.measurements.remove(i);
                changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let any = !state.measurements.is_empty();
                if ui.add_enabled(any, egui::Button::new("Clear all")).clicked() {
                    state.measurements.clear();
                    changed = true;
                }
                if any && ui.button("Copy").on_hover_text("Copy the list as text").clicked() {
                    let text: String = state
                        .measurements
                        .iter()
                        .map(|m| format!("{}\t{}\t{}\n", m.kind.name(), m.label, m.text()))
                        .collect();
                    ui.ctx().copy_text(text);
                }
            });
            note(ui, "Measure with the Distance (D), Angle (A)");
            note(ui, "and Dihedral (E) tools: click the atoms in turn.");
        },
    );
    state.windows.measurements = open;
    if changed {
        state.actions.push(Action::MeasurementsChanged);
    }
}

fn pair_row(
    ui: &mut Ui,
    rules: &mut BondRules,
    a: Element,
    b: Element,
    ionic: bool,
    stats: &[PairStats],
) {
    let range = rules.range(a, b, ionic);
    let mut on = range.is_some();
    if widgets::check(ui, &mut on, "", true).changed() {
        let (lo, hi) = if on { default_range(rules, a, b) } else { (0.0, 0.0) };
        rules.set_pair(BondRule::new(a, b, lo, hi));
    }
    let pair = format!("{}–{}", a.symbol(), b.symbol());
    ui.label(RichText::new(pair).font(mono(12.0)).color(if on { TEXT_STRONG } else { TEXT }));
    let source = rule_source(rules, a, b, ionic);
    let color = if source == "edited" { ACCENT } else { TEXT_MUTED };
    ui.label(RichText::new(source).font(mono(10.5)).color(color));
    let (mut lo, mut hi) = range.unwrap_or((0.0, 0.0));
    // One grid cell each.
    let field = |ui: &mut Ui, value: &mut f64| {
        ui.add_enabled_ui(on, |ui| {
            widgets::number_field(ui, value, 0.0..=10.0, 0.005, 3, 64.0).changed()
        })
        .inner
    };
    let min = field(ui, &mut lo);
    let max = field(ui, &mut hi);
    if min || max {
        rules.set_pair(BondRule::new(a, b, lo, hi.max(lo + 0.01)));
    }
    let found = stats_text(stats, a, b);
    let color = if found == "0" { TEXT_DISABLED } else { TEXT };
    ui.label(RichText::new(found).font(mono(11.0)).color(color));
    if rules.is_default_pair(a, b) {
        ui.label("");
    } else if ui.small_button("Reset").clicked() {
        rules.reset_pair(a, b);
    }
}

fn polyhedra(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.polyhedra;
    let mut changed = false;
    place(egui::Window::new("Polyhedra"), 75.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            changed |=
                widgets::check(ui, &mut state.show_polyhedra, "Show polyhedra", true).changed();
            heading(ui, "Centers");
            let coordination = &state.built.coordination;
            if coordination.is_empty() {
                note(ui, "No atom has bonded ligands: find bonds first.");
            }
            let style = &mut state.polyhedra;
            Grid::new("polyhedra_centers").num_columns(4).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                for title in ["", "El", "CN", "Atoms"] {
                    ui.label(caps(title, 9.5, TEXT_MUTED));
                }
                ui.end_row();
                for c in coordination {
                    let mut on = style.centers.contains(&c.element);
                    if widgets::check(ui, &mut on, "", true).changed() {
                        if on {
                            style.centers.insert(c.element);
                        } else {
                            style.centers.remove(&c.element);
                        }
                        changed = true;
                    }
                    let color = if on { TEXT_STRONG } else { TEXT };
                    ui.label(RichText::new(c.element.symbol()).font(mono(12.0)).color(color));
                    ui.label(RichText::new(c.median.to_string()).font(mono(11.0)).color(TEXT))
                        .on_hover_text("Median number of ligands");
                    ui.label(
                        RichText::new(group_thousands(c.atoms)).font(mono(11.0)).color(TEXT_MUTED),
                    );
                    ui.end_row();
                }
            });
            if state.built.ionic {
                note(ui, "Ligands: anions (N, O, S, Se, Te, halogens)");
                note(ui, "bonded to the center.");
            } else {
                note(ui, "Ligands: every atom bonded to the center.");
            }
            heading(ui, "Faces");
            let response = ui.add(Slider::new(&mut style.opacity, 0.0..=1.0).text("opacity"));
            // Large scenes rebuild their mesh once the slider is let go.
            changed |= response.drag_stopped() || (response.changed() && !response.dragged());
            changed |= widgets::check(ui, &mut style.edges, "Edges", true).changed();
            ui.add_space(4.0);
            note(ui, format!("{} polyhedra drawn", group_thousands(state.polyhedra_drawn)));
            ui.add_space(4.0);
            if ui.button("Defaults").clicked() {
                *style = PolyhedraStyle {
                    centers: default_centers(coordination),
                    ..PolyhedraStyle::default()
                };
                changed = true;
            }
        },
    );
    state.windows.polyhedra = open;
    if changed {
        state.actions.push(Action::PolyhedraChanged);
    }
}

fn orientation(ctx: &egui::Context, state: &mut UiState, now: f64) {
    let mut open = state.windows.orientation;
    place(egui::Window::new("Orientation"), 90.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            ui.label(caps("Projection", 10.0, TEXT_MUTED));
            projection_radios(ui, state);
            ui.separator();
            ui.label(caps("View along", 10.0, TEXT_MUTED));
            ui.horizontal_wrapped(|ui| view_along_buttons(ui, state, now));
            if let Some(lattice) = state.built.lattice {
                Grid::new("view_directions").num_columns(5).spacing(vec2(6.0, 6.0)).show(
                    ui,
                    |ui| {
                        ui.label(RichText::new("[u v w]").font(mono(11.0)).color(TEXT));
                        for index in &mut state.view_uvw {
                            widgets::number_field(ui, index, -12..=12, 0.05, 0, 36.0);
                        }
                        if ui.button("View").on_hover_text("Look along u a + v b + w c").clicked() {
                            let [u, v, w] = state.view_uvw.map(f64::from);
                            let direction = lattice.to_cartesian(glam::DVec3::new(u, v, w));
                            state.view_toward(now, direction.as_vec3());
                        }
                        ui.end_row();
                        ui.label(RichText::new("(h k l)").font(mono(11.0)).color(TEXT));
                        for index in &mut state.view_hkl {
                            widgets::number_field(ui, index, -12..=12, 0.05, 0, 36.0);
                        }
                        if ui
                            .button("View")
                            .on_hover_text("Look along the plane normal, onto the plane")
                            .clicked()
                        {
                            let [h, k, l] = state.view_hkl.map(f64::from);
                            let normal =
                                lattice.reciprocal().to_cartesian(glam::DVec3::new(h, k, l));
                            state.view_toward(now, normal.as_vec3());
                        }
                        ui.end_row();
                    },
                );
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Fit to window").clicked() {
                    state.fit_view(now);
                }
                if ui.button("Standard").clicked() {
                    let mut to = state.camera;
                    to.set_preset(ViewPreset::Front);
                    to.orbit(0.55, 0.38);
                    state.animate_to(now, to);
                }
            });
            ui.label(
                RichText::new(format!(
                    "yaw {:.1}°  pitch {:.1}°  distance {:.1} Å",
                    state.camera.yaw.to_degrees(),
                    state.camera.pitch.to_degrees(),
                    state.camera.distance
                ))
                .font(mono(11.0))
                .color(TEXT_MUTED),
            );
        },
    );
    state.windows.orientation = open;
}

fn about(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.about;
    egui::Window::new("About MERGEN3D")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show_closable(ctx, |ui| {
            ui.label(caps("MERGEN3D", 16.0, TEXT_STRONG).extra_letter_spacing(4.0));
            ui.label("Molecular & Electronic Rendering Graphics Engine");
            ui.label(
                RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .font(mono(11.0))
                    .color(ACCENT),
            );
            ui.add_space(6.0);
            ui.label("3D visualization of crystal structures, molecules,");
            ui.label("volumetric data and crystal morphologies.");
            ui.add_space(6.0);
            ui.label(RichText::new("License: MIT OR Apache-2.0").color(TEXT_MUTED));
        });
    state.windows.about = open;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    #[test]
    fn rule_sources_name_what_decides() {
        let mut rules = BondRules::default();
        let (sr, ti, o, c) = (element("Sr"), element("Ti"), element("O"), element("C"));
        assert_eq!(rule_source(&rules, sr, o, true), "table");
        assert_eq!(rule_source(&rules, sr, ti, true), "cations");
        assert_eq!(rule_source(&rules, sr, ti, false), "radii");
        assert_eq!(rule_source(&rules, c, element("Og"), false), "no radii");
        rules.set_pair(BondRule::new(o, sr, 2.0, 3.0));
        assert_eq!(rule_source(&rules, sr, o, true), "edited");
        rules.covalent_fallback = false;
        assert_eq!(rule_source(&rules, sr, ti, true), "off");
    }

    #[test]
    fn pairs_turned_on_get_a_sensible_range() {
        let rules = BondRules::default();
        let (lo, hi) = default_range(&rules, element("Ti"), element("O"));
        assert!((lo - (1.815 - 0.45)).abs() < 1e-9 && (hi - (1.815 + 0.85)).abs() < 1e-9);
        let (lo, hi) = default_range(&rules, element("Sr"), element("Ti"));
        let radii = f64::from(element("Sr").covalent_radius().unwrap())
            + f64::from(element("Ti").covalent_radius().unwrap());
        assert_eq!(lo, rules.min_distance);
        assert!((hi - radii - 0.4).abs() < 1e-6);
    }

    #[test]
    fn boundaries_are_estimated_by_cells() {
        let one = Boundary::default();
        assert_eq!(estimated_spheres(5, &one), 5.0);
        let big = Boundary { min: [-1.0; 3], max: [2.0; 3] };
        assert_eq!(estimated_spheres(5, &big), 135.0);
        let flat = Boundary { min: [0.0; 3], max: [1.0, 1.0, 0.0] };
        assert_eq!(estimated_spheres(5, &flat), 5.0, "at least one cell");
    }

    #[test]
    fn found_bonds_read_as_count_and_lengths() {
        let (o, ti) = (element("O"), element("Ti"));
        let stats = [PairStats { a: o, b: ti, count: 1200, shortest: 1.9526, longest: 1.9527 }];
        assert_eq!(stats_text(&stats, ti, o), "1,200  1.953");
        let spread = [PairStats { longest: 2.1, ..stats[0] }];
        assert_eq!(stats_text(&spread, o, ti), "1,200  1.953–2.100");
        assert_eq!(stats_text(&stats, o, o), "0");
    }
}
