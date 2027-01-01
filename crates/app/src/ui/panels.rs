//! Docked panels: Style & Objects, Output, Summary, Symmetry and Log (the
//! Atoms table has its own module).

use egui::{Frame, Margin, Rect, RichText, ScrollArea, Stroke, Ui, WidgetText, pos2, vec2};
use mergen3d_core::LatticeParameters;
use mergen3d_core::demo::{SRTIO3_A, perovskite_atom_count};
use tracing::Level;

use super::commands::Cmd;
use super::theme::{
    ACCENT, ERROR, HOVER, LINE_SOFT, RAISED, TEXT, TEXT_DISABLED, TEXT_MUTED, TEXT_STRONG, WARN,
    caps, mono,
};
use super::widgets::{self, ROW_HEIGHT, Segment};
use super::{Action, LabelMode, ObjectsTab, UiState, windows};
use crate::cli::MAX_SUPERCELL;
use crate::palette::Palette;
use crate::scene::{AtomStyle, SiteRow, fraction, group_thousands};

/// Site rows listed in the Objects panel; the Output panel lists them all.
const MAX_SITE_ROWS: usize = 200;

/// Display styles in VESTA's order; their keys start as 1 to 5.
pub(super) const STYLES: [(&str, AtomStyle); 5] = [
    ("Ball & stick", AtomStyle::BallAndStick),
    ("Space filling", AtomStyle::SpaceFilling),
    ("Polyhedral", AtomStyle::Polyhedral),
    ("Wireframe", AtomStyle::Wireframe),
    ("Stick", AtomStyle::Stick),
];

/// Supercell presets: label and cells per edge.
const PRESETS: [(&str, u32); 3] = [("8.6k", 12), ("122k", 29), ("1.0M", 59)];

fn mono_text(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(mono(size))
}

/// Content with the standard panel padding.
fn padded(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        add_contents(ui);
    });
}

pub fn objects(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

    widgets::section_header(ui, 1, "Style", Some("keys"));
    ui.add_space(4.0);
    for (label, style) in STYLES {
        let key = state.keymap.text(Cmd::Style(style));
        if widgets::radio_row(ui, style == state.style, label, &key, true).clicked() {
            state.set_style(style);
        }
    }
    ui.add_space(4.0);

    widgets::section_header(ui, 2, "Display", None);
    padded(ui, |ui| {
        egui::Grid::new("display_checks").num_columns(2).spacing(vec2(28.0, 0.0)).show(ui, |ui| {
            widgets::check(ui, &mut state.show_models, "Atoms", true);
            widgets::check(ui, &mut state.show_bonds, "Bonds", true);
            ui.end_row();
            if widgets::check(ui, &mut state.show_polyhedra, "Polyhedra", true)
                .on_hover_text("Coordination polyhedra; centers are chosen in Polyhedra")
                .changed()
            {
                state.actions.push(Action::PolyhedraChanged);
            }
            if widgets::check(ui, &mut state.show_cell, "Unit cell", true).changed() {
                state.actions.push(Action::LinesChanged);
            }
            ui.end_row();
            let adp = state.built.displacements;
            let percent = (state.ellipsoids.probability * 100.0).round();
            let response = widgets::check(ui, &mut state.ellipsoids.show, "Ellipsoids", adp);
            let response = if adp {
                response.on_hover_text(format!(
                    "Displacement ellipsoids at {percent} % probability (Properties › Atoms)"
                ))
            } else {
                response.on_disabled_hover_text("The file gives no displacement parameters")
            };
            if response.changed() {
                state.actions.push(Action::EllipsoidsChanged);
            }
            let any = !state.built.vector_columns.is_empty() || !state.manual_vectors.is_empty();
            let response = widgets::check(ui, &mut state.vectors.show, "Vectors", any);
            let response = if any {
                response.on_hover_text("Arrows of per-atom vectors (Objects › Vectors)")
            } else {
                response
                    .on_disabled_hover_text("No per-atom vectors: set some in Objects › Vectors")
            };
            if response.changed() {
                state.actions.push(Action::VectorsChanged);
            }
            ui.end_row();
            let grid = state.volume.is_some();
            let response = widgets::check(ui, &mut state.isosurfaces.show, "Isosurfaces", grid);
            let response = if grid {
                response.on_hover_text("Surfaces of the volumetric data (Objects › Isosurfaces)")
            } else {
                response.on_disabled_hover_text(
                    "The file has no grid: open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file",
                )
            };
            if response.changed() {
                state.actions.push(Action::IsosurfacesChanged);
            }
            if grid
                && ui
                    .small_button("Levels…")
                    .on_hover_text("Levels, colors and fields of the isosurfaces")
                    .clicked()
            {
                state.windows.isosurfaces = true;
            }
            ui.end_row();
            let response = widgets::check(ui, &mut state.volume_render.show, "Volume", grid);
            let response = if grid {
                response.on_hover_text(
                    "The volumetric data drawn as a glowing cloud (Objects › Volume Rendering)",
                )
            } else {
                response.on_disabled_hover_text(
                    "The file has no grid: open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file",
                )
            };
            if response.changed() {
                state.actions.push(Action::VolumeRenderChanged);
            }
            if grid
                && ui
                    .small_button("Look…")
                    .on_hover_text("Field, colors and opacity of the volume rendering")
                    .clicked()
            {
                state.windows.volume_render = true;
            }
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.label(caps("Labels", 10.0, TEXT_MUTED));
            ui.add_space(4.0);
            let modes = [LabelMode::Off, LabelMode::Selected, LabelMode::All];
            let selected = modes.iter().position(|&m| m == state.labels);
            let segments = [Segment::new("OFF"), Segment::new("SELECTED"), Segment::new("ALL")];
            let tips = ["No labels", "Label the selected atoms", "Label every atom shown"];
            let responses = widgets::segmented(ui, "labels", &segments, selected, 0.0);
            for ((response, mode), tip) in responses.into_iter().zip(modes).zip(tips) {
                if response.on_hover_text(tip).clicked() && state.labels != mode {
                    state.labels = mode;
                    state.actions.push(Action::LabelsChanged);
                }
            }
        });
        if let Some(note) = &state.label_note {
            ui.label(mono_text(note.as_str(), 10.5).color(TEXT_MUTED));
        }
        ui.horizontal(|ui| {
            ui.label(caps("Light", 10.0, TEXT_MUTED));
            ui.add_space(4.0);
            windows::lighting_segments(ui, state);
        });
        if state.lighting == mergen3d_render::Lighting::Stylized {
            ui.horizontal(|ui| {
                ui.label(caps("Look", 10.0, TEXT_MUTED));
                ui.add_space(4.0);
                windows::stylize_segments(ui, state);
            });
        }
        let segments =
            [Segment::new("PROPERTIES"), Segment::new("BOUNDARY"), Segment::new("ORIENTATION")];
        let responses = widgets::segmented(ui, "display_windows", &segments, None, 0.0);
        let [properties, boundary, orientation] =
            <[egui::Response; 3]>::try_from(responses).expect("three segments");
        if properties.on_hover_text("Lighting, colors, atom and bond sizes").clicked() {
            state.windows.properties = true;
        }
        if boundary.on_hover_text("Which cells are drawn, and what is added beyond").clicked() {
            state.windows.boundary = true;
        }
        if orientation.on_hover_text("Projection and view direction").clicked() {
            state.windows.orientation = true;
        }
    });

    widgets::section_header(ui, 3, "Objects", None);
    let active = match state.objects_tab {
        ObjectsTab::Phases => 0,
        ObjectsTab::Objects => 1,
    };
    match widgets::underline_tabs(ui, "objects_tabs", &["Phases", "Objects"], active) {
        Some(0) => state.objects_tab = ObjectsTab::Phases,
        Some(_) => state.objects_tab = ObjectsTab::Objects,
        None => {}
    }
    match state.objects_tab {
        ObjectsTab::Phases => phase_list(ui, state),
        ObjectsTab::Objects => site_table(ui, state),
    }
    ui.add_space(8.0);

    widgets::section_header(ui, 4, "Lattice", Some(state.info.lattice_note));
    lattice_grid(ui, state.info.lattice.as_ref());
    ui.add_space(8.0);

    widgets::section_header(ui, 5, "Demo supercell", Some("SrTiO3"));
    padded(ui, |ui| supercell(ui, state));
}

fn phase_row(ui: &mut Ui, state: &UiState) {
    let row = widgets::table_row(ui, ROW_HEIGHT, Some(RAISED));
    let x = widgets::cell(ui, row, row.left() + 12.0, mono_text("1", 11.0), TEXT_MUTED);
    widgets::cell(ui, row, x + 12.0, state.info.name.as_str(), TEXT_STRONG);
    let group = state.info.space_group.as_deref().unwrap_or("—");
    widgets::cell_right(ui, row, row.right() - 12.0, mono_text(group, 11.0), TEXT_MUTED);
}

/// Name of a display style.
pub fn style_name(style: AtomStyle) -> &'static str {
    STYLES.iter().find(|(_, s)| *s == style).map_or("", |(name, _)| name)
}

/// The phases: the structure the tab opened and those drawn over it, each
/// with its visibility; a phase's row opens its Phase window.
fn phase_list(ui: &mut Ui, state: &mut UiState) {
    if state.phases.is_empty() {
        phase_row(ui, state);
    } else {
        let group = state.info.space_group.clone().unwrap_or_else(|| "—".to_owned());
        let name = state.info.name.clone();
        let tip = "The structure this tab opened: Bonds, Boundary and Symmetry are about it";
        let first = phase_entry(ui, 1, &name, &group, &mut state.first_phase_visible, false);
        if first.toggled {
            state.actions.push(Action::PhasesChanged);
        }
        first.row.on_hover_text(tip);
        for k in 0..state.phases.len() {
            let open = state.windows.phase == Some(k + 1);
            let row = &mut state.phases[k];
            let detail =
                if row.problem.is_some() { "placement?" } else { style_name(row.settings.style) };
            let entry = phase_entry(ui, k + 2, &row.name, detail, &mut row.settings.visible, open);
            if entry.toggled {
                state.actions.push(Action::PhasesChanged);
            }
            let tip = format!(
                "{} atoms · click to place, style and bound it",
                group_thousands(row.atoms)
            );
            if entry.row.on_hover_text(tip).clicked() {
                state.windows.phase = Some(k + 1);
            }
        }
    }
    padded(ui, |ui| {
        let idle = state.busy.is_none();
        let response = widgets::outline_button(ui, "Add phase…", idle, 120.0);
        let response = if idle {
            response.on_hover_text(
                "Draw another structure over this one, with its own placement, style and boundary",
            )
        } else {
            response.on_disabled_hover_text("Wait for the current job to finish")
        };
        if response.clicked() {
            state.actions.push(Action::AddPhaseDialog);
        }
    });
}

/// A phase's row as [`phase_entry`] draws it.
struct PhaseEntry {
    /// The row, for clicks and tooltips.
    row: egui::Response,
    /// The visibility was switched.
    toggled: bool,
}

fn phase_entry(
    ui: &mut Ui,
    number: usize,
    name: &str,
    detail: &str,
    visible: &mut bool,
    open: bool,
) -> PhaseEntry {
    let row = widgets::table_row(ui, ROW_HEIGHT, open.then_some(RAISED));
    let check = Rect::from_min_max(row.min, pos2(row.left() + 30.0, row.bottom()));
    let toggle =
        ui.interact(check, ui.make_persistent_id(("phase_visible", number)), egui::Sense::click());
    let rest = Rect::from_min_max(pos2(check.right(), row.top()), row.max);
    let response =
        ui.interact(rest, ui.make_persistent_id(("phase_row", number)), egui::Sense::click());
    if response.hovered() && !open {
        ui.painter().rect_filled(rest, 0.0, HOVER);
    }
    let toggled = toggle.clicked();
    if toggled {
        *visible = !*visible;
    }
    let toggle_tip = if *visible { "Hide this phase" } else { "Show this phase" };
    toggle.on_hover_text(toggle_tip);
    widgets::indicator(ui.painter(), pos2(row.left() + 17.0, row.center().y), *visible, true);
    let x =
        widgets::cell(ui, row, row.left() + 32.0, mono_text(number.to_string(), 11.0), TEXT_MUTED);
    let color = if *visible { TEXT_STRONG } else { TEXT_DISABLED };
    widgets::cell(ui, row, x + 10.0, name, color);
    widgets::cell_right(ui, row, row.right() - 12.0, mono_text(detail, 11.0), TEXT_MUTED);
    PhaseEntry { row: response, toggled }
}

/// Column offsets of the site table, from the row's left edge.
const SITE_COLUMNS: [f32; 4] = [12.0, 32.0, 60.0, 98.0];

fn site_table(ui: &mut Ui, state: &mut UiState) {
    let header = widgets::table_row(ui, 24.0, None);
    for (x, title) in SITE_COLUMNS.iter().zip(["", "El", "Site", "x   y   z"]) {
        widgets::cell(ui, header, header.left() + x, caps(title, 9.5, TEXT_MUTED), TEXT_MUTED);
    }
    widgets::cell_right(ui, header, header.right() - 12.0, caps("N", 9.5, TEXT_MUTED), TEXT_MUTED);
    phase_row(ui, state);

    let sites = &state.info.sites;
    for (index, site) in sites.iter().take(MAX_SITE_ROWS).enumerate() {
        site_row(ui, index, site, &state.palette);
    }
    if sites.len() > MAX_SITE_ROWS {
        let row = widgets::table_row(ui, ROW_HEIGHT, None);
        let more = format!("{} more sites in Output", sites.len() - MAX_SITE_ROWS);
        widgets::cell(ui, row, row.left() + SITE_COLUMNS[1], mono_text(more, 11.0), TEXT_MUTED);
    }

    // Rows that open the bond rules and the polyhedra.
    let drawn = state.info.facts.iter().find(|(k, _)| *k == "Drawn");
    let bonds = drawn.and_then(|(_, v)| v.split(" · ").nth(1)).unwrap_or("").to_owned();
    if link_row(ui, "bonds_row", "Bonds", &bonds)
        .on_hover_text("Bond rules per element pair")
        .clicked()
    {
        state.windows.bonds = true;
    }
    let drawn = if state.show_polyhedra {
        group_thousands(state.polyhedra_drawn)
    } else {
        "off".to_owned()
    };
    if link_row(ui, "polyhedra_row", "Polyhedra", &drawn)
        .on_hover_text("Coordination polyhedra: centers, opacity, edges")
        .clicked()
    {
        state.windows.polyhedra = true;
    }
    if state.built.periodic {
        let shown = state.planes.iter().filter(|p| p.visible).count();
        if link_row(ui, "planes_row", "Lattice planes", &shown.to_string())
            .on_hover_text("(h k l) planes across the boundary")
            .clicked()
        {
            state.windows.planes = true;
        }
    }
    if state.hydrogen_bonds.show {
        let found = group_thousands(state.hydrogen_bonds_found);
        if link_row(ui, "hbonds_row", "H-bonds", &found)
            .on_hover_text("Hydrogen bond criteria, in Bonds")
            .clicked()
        {
            state.windows.bonds = true;
        }
    }
    if state.vectors.show {
        let drawn = group_thousands(state.vectors_drawn);
        if link_row(ui, "vectors_row", "Vectors", &drawn)
            .on_hover_text("Arrows of per-atom vectors: source, length, color")
            .clicked()
        {
            state.windows.vectors = true;
        }
    }
    if !state.measurements.is_empty() {
        let count = state.measurements.len().to_string();
        if link_row(ui, "measurements_row", "Measurements", &count)
            .on_hover_text("Distances and angles kept in the view")
            .clicked()
        {
            state.windows.measurements = true;
        }
    }
    if state.volume.is_some() {
        let shown = state.isosurfaces.show && state.isosurfaces.levels.iter().any(|l| l.visible);
        let triangles =
            if shown { group_thousands(state.isosurface_triangles as usize) } else { "off".into() };
        if link_row(ui, "isosurfaces_row", "Isosurfaces", &triangles)
            .on_hover_text("Isosurfaces of the volumetric data: field, levels, colors (triangles)")
            .clicked()
        {
            state.windows.isosurfaces = true;
        }
        let shown = state.slices.iter().filter(|s| s.visible).count();
        let count = if state.slices.is_empty() { "none".to_owned() } else { shown.to_string() };
        if link_row(ui, "slices_row", "Slices", &count)
            .on_hover_text("Slices through the volumetric data and the 2D map (slices shown)")
            .clicked()
        {
            state.windows.slices = true;
        }
        let shown = if state.volume_render.show { "on" } else { "off" };
        if link_row(ui, "volume_render_row", "Volume rendering", shown)
            .on_hover_text("The volumetric data drawn as a glowing cloud: field, colors, opacity")
            .clicked()
        {
            state.windows.volume_render = true;
        }
    }
}

/// A row of the objects table that opens a window: name and a count.
fn link_row(ui: &mut Ui, id: &str, name: &str, value: &str) -> egui::Response {
    let row = widgets::table_row(ui, ROW_HEIGHT, None);
    let response = ui.interact(row, ui.make_persistent_id(id), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(row, 0.0, HOVER);
    }
    widgets::cell(ui, row, row.left() + SITE_COLUMNS[1], name, TEXT_STRONG);
    widgets::cell_right(ui, row, row.right() - 12.0, mono_text(value, 11.0), TEXT_MUTED);
    response
}

fn site_row(ui: &mut Ui, index: usize, site: &SiteRow, palette: &Palette) {
    let row = widgets::table_row(ui, ROW_HEIGHT, None);
    let [r, g, b] = palette.color(site.element);
    let swatch = Rect::from_center_size(
        pos2(row.left() + SITE_COLUMNS[0] + 5.0, row.center().y),
        vec2(10.0, 10.0),
    );
    ui.painter().rect_filled(swatch, 0.0, egui::Color32::from_rgb(r, g, b));
    let response =
        ui.interact(row, ui.make_persistent_id(("site_row", index)), egui::Sense::hover());
    response.on_hover_text(format!(
        "{}  {}  occupancy {:.3}{}",
        site.label,
        site.element.name(),
        site.occupancy,
        if site.site_symmetry.is_empty() {
            String::new()
        } else {
            format!("  site symmetry {}", site.site_symmetry)
        }
    ));
    widgets::cell(ui, row, row.left() + SITE_COLUMNS[1], site.element.symbol(), TEXT_STRONG);
    let wyckoff = if site.wyckoff.is_empty() { "—" } else { site.wyckoff.as_str() };
    widgets::cell(ui, row, row.left() + SITE_COLUMNS[2], mono_text(wyckoff, 11.0), TEXT_MUTED);
    let coords = match site.fract {
        Some(f) => {
            let [x, y, z] = f.to_array().map(fraction);
            format!("{x:<3} {y:<3} {z}")
        }
        None => "—".to_owned(),
    };
    widgets::cell(ui, row, row.left() + SITE_COLUMNS[3], mono_text(coords, 11.5), TEXT);
    let count = group_thousands(site.count);
    widgets::cell_right(ui, row, row.right() - 12.0, mono_text(count, 11.5), TEXT);
}

/// a, b, c, α, β, γ in a 3 × 2 grid of hairline cells.
fn lattice_grid(ui: &mut Ui, lattice: Option<&LatticeParameters>) {
    let length = |v: f64| lattice.map_or_else(|| "—".to_owned(), |_| format!("{v:.3} Å"));
    let angle = |v: f64| lattice.map_or_else(|| "—".to_owned(), |_| format!("{v:.2}°"));
    let p = lattice.copied().unwrap_or(LatticeParameters::cubic(0.0));
    let cells = [
        ("a", length(p.a)),
        ("b", length(p.b)),
        ("c", length(p.c)),
        ("α", angle(p.alpha)),
        ("β", angle(p.beta)),
        ("γ", angle(p.gamma)),
    ];
    let size = vec2(ui.available_width(), 2.0 * 40.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let cell_w = rect.width() / 3.0;
    let stroke = Stroke::new(1.0, LINE_SOFT);
    for (i, (key, value)) in cells.into_iter().enumerate() {
        let (col, row) = ((i % 3) as f32, (i / 3) as f32);
        let cell = Rect::from_min_size(
            pos2(rect.left() + col * cell_w, rect.top() + row * 40.0),
            vec2(cell_w, 40.0),
        );
        let painter = ui.painter();
        painter.vline(cell.right() - 0.5, cell.y_range(), stroke);
        painter.hline(cell.x_range(), cell.bottom() - 0.5, stroke);
        let key_text = WidgetText::from(mono_text(key, 10.0).italics());
        let top = Rect::from_min_max(cell.min, pos2(cell.right(), cell.center().y + 1.0));
        let bottom = Rect::from_min_max(pos2(cell.left(), cell.center().y - 1.0), cell.max);
        widgets::cell(ui, top, cell.left() + 12.0, key_text, TEXT_MUTED);
        widgets::cell(ui, bottom, cell.left() + 12.0, mono_text(value, 12.0), TEXT_STRONG);
    }
}

fn supercell(ui: &mut Ui, state: &mut UiState) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for axis in 0..3 {
            if axis > 0 {
                ui.add_space(6.0);
            }
            let name = ["a", "b", "c"][axis];
            ui.label(mono_text(name, 11.5).italics().color(TEXT_MUTED));
            let response =
                widgets::count_field(ui, &mut state.supercell_input[axis], 1..=MAX_SUPERCELL, 52.0);
            let response = response.on_hover_text(format!(
                "Unit cells along {name} (1–{MAX_SUPERCELL}): drag sideways, or click and type"
            ));
            if response.changed() && state.supercell_linked {
                state.supercell_input = [state.supercell_input[axis]; 3];
            }
        }
    });
    ui.horizontal(|ui| {
        let cells = state.supercell_input;
        let selected = PRESETS.iter().position(|&(_, n)| cells == [n; 3]);
        let segments = PRESETS.map(|(label, _)| Segment::new(label));
        let responses = widgets::segmented(ui, "presets", &segments, selected, 52.0);
        for (response, (_, n)) in responses.into_iter().zip(PRESETS) {
            if response.on_hover_text(format!("{n}×{n}×{n} cells")).clicked() {
                state.supercell_input = [n; 3];
            }
        }
        ui.add_space(4.0);
        let link = widgets::check(ui, &mut state.supercell_linked, "a = b = c", true)
            .on_hover_text("Change all three counts together");
        if link.changed() && state.supercell_linked {
            let largest = state.supercell_input.into_iter().max().unwrap_or(1);
            state.supercell_input = [largest; 3];
        }
    });
    let cells = state.supercell_input;
    let [a, b, c] = cells.map(|n| f64::from(SRTIO3_A) * f64::from(n));
    let count = group_thousands(perovskite_atom_count(cells));
    let size = format!("{count} atoms · {a:.1} × {b:.1} × {c:.1} Å");
    ui.label(mono_text(size, 11.0).color(TEXT_MUTED));
    let changed = state.info.demo_supercell != Some(state.supercell_input);
    let width = ui.available_width();
    let label = if state.info.demo_supercell.is_some() { "Rebuild" } else { "Show demo" };
    let response = widgets::outline_button(ui, label, changed, width);
    let response = if state.info.demo_supercell.is_none() {
        response.on_hover_text("Replaces the open structure with the demo")
    } else {
        response
    };
    if response.clicked() {
        state.actions.push(Action::BuildDemo(state.supercell_input));
    }
}

/// A caption on the left and an optional small command on the right.
fn panel_header(ui: &mut Ui, title: &str, command: Option<&str>) -> bool {
    let row = widgets::table_row(ui, 30.0, None);
    widgets::cell(ui, row, row.left() + 14.0, caps(title, 9.5, TEXT_MUTED), TEXT_MUTED);
    let Some(command) = command else { return false };
    let width = 64.0;
    let rect =
        Rect::from_min_size(pos2(row.right() - 12.0 - width, row.top() + 3.0), vec2(width, 24.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        widgets::segmented(ui, command, &[Segment::new(command)], None, width)[0].clicked()
    })
    .inner
}

/// A key in the first column and its value at `VALUE_X`.
const VALUE_X: f32 = 150.0;

fn fact_row(ui: &mut Ui, key: &str, value: &str, key_color: egui::Color32) {
    let row = widgets::table_row(ui, 23.0, None);
    widgets::cell(ui, row, row.left() + 14.0, mono_text(key, 11.5), key_color);
    widgets::cell(ui, row, row.left() + VALUE_X, mono_text(value, 11.5), TEXT_STRONG);
}

/// Cells of a header row at the given offsets.
fn header_row(ui: &mut Ui, columns: &[f32], titles: &[&str]) {
    let header = widgets::table_row(ui, 23.0, None);
    for (x, title) in columns.iter().zip(titles) {
        widgets::cell(ui, header, header.left() + x, caps(title, 9.5, TEXT_MUTED), TEXT_MUTED);
    }
}

/// What is selected: positions of the first atoms and a distance.
pub fn output(ui: &mut Ui, state: &UiState) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let copy = panel_header(ui, "Selection", Some("COPY"));
    if copy {
        let text: String = state
            .selection_rows
            .iter()
            .map(|(k, v)| {
                format!(
                    "{k:<16}{v}
"
                )
            })
            .collect();
        ui.ctx().copy_text(text);
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if state.selection_rows.is_empty() {
            let row = widgets::table_row(ui, 23.0, None);
            let hint = "Nothing selected: click atoms in the 3D view, or rows in Atoms";
            widgets::cell(ui, row, row.left() + 14.0, mono_text(hint, 11.5), TEXT_MUTED);
        }
        for (key, value) in &state.selection_rows {
            fact_row(ui, key, value, ACCENT);
        }
    });
}

/// The structure: title, formula, cell, counts and the sites of the file.
pub fn summary(ui: &mut Ui, state: &UiState) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let title = format!("Summary · {}", state.info.name);
    if panel_header(ui, &title, Some("COPY")) {
        ui.ctx().copy_text(state.info.summary.clone());
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (key, value) in &state.info.facts {
            fact_row(ui, key, value, TEXT_MUTED);
        }
        ui.add_space(10.0);
        let columns = [14.0, 74.0, 124.0, 204.0, 284.0, 364.0, 424.0, 484.0, 580.0];
        let titles = ["Label", "Elem", "x", "y", "z", "Occ.", "Site", "Sym.", "Atoms"];
        header_row(ui, &columns, &titles);
        for site in &state.info.sites {
            let row = widgets::table_row(ui, 23.0, None);
            let [x, y, z] = site.fract.map_or_else(
                || ["—".to_owned(), "—".into(), "—".into()],
                |f| f.to_array().map(|v| format!("{v:.5}")),
            );
            let values = [
                site.label.clone(),
                site.element.symbol().to_owned(),
                x,
                y,
                z,
                format!("{:.3}", site.occupancy),
                site.wyckoff.clone(),
                site.site_symmetry.clone(),
                group_thousands(site.count),
            ];
            for (column, value) in columns.iter().zip(values) {
                widgets::cell(ui, row, row.left() + column, mono_text(value, 11.5), TEXT);
            }
        }
    });
}

/// Space group, occupied Wyckoff positions and every operation.
pub fn symmetry(ui: &mut Ui, state: &UiState) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let info = &state.info.symmetry;
    let title = match info.facts.first() {
        Some((_, group)) if info.missing.is_none() => format!("Symmetry · {group}"),
        _ => "Symmetry".to_owned(),
    };
    if panel_header(ui, &title, Some("COPY")) {
        ui.ctx().copy_text(info.text.clone());
    }
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        if let Some(missing) = &info.missing {
            let row = widgets::table_row(ui, 23.0, None);
            widgets::cell(ui, row, row.left() + 14.0, mono_text(missing.as_str(), 11.5), WARN);
        }
        for (key, value) in &info.facts {
            fact_row(ui, key, value, TEXT_MUTED);
        }
        if !info.wyckoff.is_empty() {
            ui.add_space(10.0);
            let columns = [14.0, 94.0, 204.0, 284.0, 364.0];
            header_row(ui, &columns, &["Wyckoff", "Site sym.", "Orbits", "Atoms", "Sites"]);
            for w in &info.wyckoff {
                let row = widgets::table_row(ui, 23.0, None);
                let values = [
                    (w.position.clone(), ACCENT),
                    (w.site_symmetry.clone(), TEXT_STRONG),
                    (w.orbits.to_string(), TEXT),
                    (group_thousands(w.atoms), TEXT),
                    (w.sites.clone(), TEXT),
                ];
                for (x, (value, color)) in columns.iter().zip(values) {
                    widgets::cell(ui, row, row.left() + x, mono_text(value, 11.5), color);
                }
            }
        }
        if !info.operations.is_empty() {
            ui.add_space(10.0);
            let columns = [14.0, 54.0, 254.0, 484.0];
            header_row(ui, &columns, &["#", "Operation", "Symbol", "Kind"]);
            for (i, op) in info.operations.iter().enumerate() {
                let row = widgets::table_row(ui, 22.0, None);
                let values = [
                    ((i + 1).to_string(), TEXT_MUTED),
                    (op.xyz.clone(), TEXT_STRONG),
                    (op.symbol.clone(), ACCENT),
                    (op.name.clone(), TEXT),
                ];
                for (x, (value, color)) in columns.iter().zip(values) {
                    widgets::cell(ui, row, row.left() + x, mono_text(value, 11.5), color);
                }
            }
        }
    });
}

pub fn log(ui: &mut Ui, state: &UiState) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let count = state.logs.with_lines(|lines| lines.len());
    if panel_header(ui, &format!("{count} lines"), Some("CLEAR")) {
        state.logs.clear();
    }
    let row_height = 20.0;
    state.logs.with_lines(|lines| {
        ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show_rows(
            ui,
            row_height,
            lines.len(),
            |ui, range| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                for line in lines.range(range) {
                    let row = widgets::table_row(ui, row_height, None);
                    let x = row.left() + 14.0;
                    let time = mono_text(format!("{:9.3}", line.time), 11.0);
                    widgets::cell(ui, row, x, time, TEXT_MUTED);
                    let level = mono_text(line.level.to_string(), 11.0);
                    widgets::cell(ui, row, x + 76.0, level, level_color(line.level));
                    let target = mono_text(line.target.as_str(), 11.0);
                    let end = widgets::cell(ui, row, x + 124.0, target, TEXT_MUTED);
                    widgets::cell(
                        ui,
                        row,
                        end + 12.0,
                        mono_text(line.message.as_str(), 11.0),
                        TEXT,
                    );
                }
            },
        );
    });
}

fn level_color(level: Level) -> egui::Color32 {
    match level {
        Level::ERROR => ERROR,
        Level::WARN => WARN,
        Level::INFO => ACCENT,
        Level::DEBUG | Level::TRACE => TEXT_MUTED,
    }
}
