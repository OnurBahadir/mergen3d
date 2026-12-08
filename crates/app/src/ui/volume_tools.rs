//! Windows for working with volumetric data beyond isosurfaces and
//! slices: Volume Arithmetic (fields made by a formula), Sphere Integrals
//! and Volume Rendering with its transfer function editor.

use egui::{Align, Button, Color32, Grid, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use mergen3d_core::Formula;

use super::close::ShowWindow;
use super::theme::{ACCENT, LINE, LINE_STRONG, RAISED, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono};
use super::widgets;
use super::windows::{gradient_bar, heading, level_text, note, place};
use super::{Action, UiState};
use crate::arithmetic::Operand;
use crate::integrals::{Centers, IntegralTable, default_radius};
use crate::isosurfaces::{FieldChoice, Gradient};
use crate::volume_render::{OpacityPoint, OpacityShape, VolumeRender};

pub fn show(ctx: &egui::Context, state: &mut UiState) {
    arithmetic_window(ctx, state);
    integrals_window(ctx, state);
    volume_render_window(ctx, state);
}

fn dims_text([x, y, z]: [usize; 3]) -> String {
    format!("{x}×{y}×{z}")
}

fn warn(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).font(mono(10.5)).color(WARN));
}

fn arithmetic_window(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.arithmetic;
    let window = place(egui::Window::new("Volume Arithmetic"), 140.0);
    window.open(&mut open).resizable(false).show_closable(ctx, |ui| {
        ui.set_width(440.0);
        let Some(info) = state.volume.clone() else {
            note(ui, "The open file has no volumetric data: open a CHGCAR,");
            note(ui, "LOCPOT, ELFCAR, cube or XSF file with a grid.");
            return;
        };
        let actions = &mut state.actions;
        let a = &mut state.arithmetic;
        let shown: Vec<String> = info.choices.iter().map(|(_, n)| n.clone()).collect();
        // Name, fields and grid of each file opened here.
        let files: Vec<(String, Vec<String>, [usize; 3])> = a
            .files
            .iter()
            .map(|f| {
                let names = FieldChoice::all(&f.volume).into_iter().map(|c| c.name(&f.volume));
                (f.name(), names.collect(), f.volume.dims)
            })
            .collect();
        let source_name = |source: Option<usize>| match source {
            None => "open data".to_owned(),
            Some(k) => files.get(k).map_or_else(|| "—".to_owned(), |f| f.0.clone()),
        };
        let fields_of = |source: Option<usize>| -> &[String] {
            match source {
                None => &shown,
                Some(k) => files.get(k).map_or(&[], |f| &f.1),
            }
        };

        heading(ui, "Operands");
        let mut remove = None;
        let count = a.operands.len();
        Grid::new("operands").num_columns(5).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
            for (i, operand) in a.operands.iter_mut().enumerate() {
                let letter =
                    RichText::new(operand.letter.to_string()).font(mono(12.0)).color(ACCENT);
                ui.label(letter);
                egui::ComboBox::from_id_salt(("operand_source", i))
                    .selected_text(source_name(operand.source))
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for source in std::iter::once(None).chain((0..files.len()).map(Some)) {
                            let selected = operand.source == source;
                            if ui.selectable_label(selected, source_name(source)).clicked()
                                && !selected
                            {
                                operand.source = source;
                                operand.field =
                                    fields_of(source).first().cloned().unwrap_or_default();
                            }
                        }
                    });
                egui::ComboBox::from_id_salt(("operand_field", i))
                    .selected_text(operand.field.as_str())
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for name in fields_of(operand.source) {
                            ui.selectable_value(&mut operand.field, name.clone(), name);
                        }
                    });
                let dims = match operand.source {
                    None => info.dims,
                    Some(k) => files.get(k).map_or([0; 3], |f| f.2),
                };
                ui.label(RichText::new(dims_text(dims)).font(mono(10.5)).color(TEXT_MUTED));
                if ui.add_enabled(count > 1, Button::new("Remove").small()).clicked() {
                    remove = Some(i);
                }
                ui.end_row();
            }
        });
        if let Some(i) = remove {
            a.operands.remove(i);
        }
        ui.horizontal(|ui| {
            let next = a.next_letter();
            if ui
                .add_enabled(next.is_some(), Button::new("Add operand"))
                .on_hover_text(
                    "Another letter, for a field of the open data or of a file opened here",
                )
                .clicked()
                && let Some(letter) = next
            {
                let field = shown.first().cloned().unwrap_or_default();
                a.operands.push(Operand { letter, source: None, field });
            }
            if ui
                .button("Open file…")
                .on_hover_text(
                    "A CHGCAR, cube or XSF file over the same box; it becomes the next operand",
                )
                .clicked()
            {
                actions.push(Action::OpenOperandFile);
            }
        });
        if !files.is_empty() {
            let mut forget = None;
            Grid::new("operand_files").num_columns(3).spacing(vec2(8.0, 2.0)).show(ui, |ui| {
                for (k, (name, _, dims)) in files.iter().enumerate() {
                    ui.label(RichText::new(name).font(mono(10.5)));
                    ui.label(RichText::new(dims_text(*dims)).font(mono(10.5)).color(TEXT_MUTED));
                    let used = a.file_in_use(k);
                    if ui
                        .add_enabled(!used, Button::new("Close").small())
                        .on_disabled_hover_text("A field made here comes from it")
                        .clicked()
                    {
                        forget = Some(k);
                    }
                    ui.end_row();
                }
            });
            if let Some(k) = forget {
                a.remove_file(k);
            }
        }

        heading(ui, "New field");
        Grid::new("formula").num_columns(2).spacing(vec2(12.0, 5.0)).show(ui, |ui| {
            ui.label(caps("Formula", 9.5, TEXT_MUTED));
            ui.add(
                egui::TextEdit::singleline(&mut a.formula)
                    .font(mono(12.0))
                    .desired_width(320.0)
                    .hint_text("A - B - C"),
            );
            ui.end_row();
            ui.label(caps("Name", 9.5, TEXT_MUTED));
            ui.add(egui::TextEdit::singleline(&mut a.name).desired_width(180.0));
            ui.end_row();
        });
        note(ui, "Letters stand for the operands; numbers, + − × ÷ ^ ( ),");
        note(ui, "abs, sqrt, exp, log, log10, min and max.");
        let ready = match Formula::parse(&a.formula) {
            Ok(formula) => {
                let missing: Vec<String> = formula
                    .variables()
                    .iter()
                    .filter(|l| !a.operands.iter().any(|o| o.letter == **l))
                    .map(char::to_string)
                    .collect();
                if missing.is_empty() {
                    true
                } else {
                    warn(ui, format!("No operand stands for {}", missing.join(", ")));
                    false
                }
            }
            Err(error) if a.formula.trim().is_empty() => {
                let _ = error;
                false
            }
            Err(error) => {
                warn(ui, error.to_string());
                false
            }
        };
        let name = a.name.trim();
        let replaces = a.is_derived(name);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let label = if replaces { "Compute again" } else { "Compute" };
            if ui
                .add_enabled(ready && !name.is_empty(), Button::new(label))
                .on_hover_text(if replaces {
                    "Make the field again with this formula, in place of the old one"
                } else {
                    "Add the result to the open data as a new field, and draw it"
                })
                .clicked()
            {
                actions.push(Action::ComputeField);
            }
        });
        if let Some(text) = &a.note {
            ui.add_space(2.0);
            note(ui, text.clone());
        }

        if !a.derived.is_empty() {
            heading(ui, "Fields made");
            let mut edit = None;
            Grid::new("derived_fields").num_columns(4).spacing(vec2(8.0, 3.0)).show(ui, |ui| {
                for (i, derived) in a.derived.iter().enumerate() {
                    ui.label(RichText::new(&derived.name).font(mono(11.0)).color(TEXT_STRONG));
                    let formula = format!("= {}", derived.formula);
                    ui.label(RichText::new(formula).font(mono(10.5)).color(TEXT_MUTED));
                    if ui.small_button("Edit").on_hover_text("Load its formula above").clicked() {
                        edit = Some(i);
                    }
                    if ui.small_button("Remove").clicked() {
                        actions.push(Action::RemoveDerivedField(i));
                    }
                    ui.end_row();
                }
            });
            if let Some(i) = edit {
                let derived = a.derived[i].clone();
                a.name = derived.name;
                a.formula = derived.formula;
                a.operands = derived.operands;
            }
        }
    });
    state.windows.arithmetic = open;
}

/// A number for the integrals table: fixed point, or with an exponent if
/// very large or small.
fn amount(value: f64) -> String {
    let size = value.abs();
    if value == 0.0 || (1e-3..1e5).contains(&size) {
        format!("{value:.4}")
    } else if value.is_finite() {
        format!("{value:.3e}")
    } else {
        "—".to_owned()
    }
}

/// A column heading of a fixed width: a name in capitals over its unit,
/// both at the right.
fn heading_cell(ui: &mut Ui, width: f32, name: &str, unit: &str) {
    ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::top_down(Align::Max), |ui| {
        ui.set_min_width(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.label(caps(name, 9.0, TEXT_MUTED));
        ui.label(RichText::new(unit).font(mono(9.5)).color(TEXT_MUTED));
    });
}

/// A cell of a fixed width, its text at the right for numbers.
fn cell(ui: &mut Ui, width: f32, text: RichText, right: bool) {
    let layout = if right {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    ui.allocate_ui_with_layout(vec2(width, 16.0), layout, |ui| {
        ui.set_min_width(width);
        ui.label(text);
    });
}

fn integrals_window(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.integrals;
    let window = place(egui::Window::new("Sphere Integrals"), 170.0);
    window.open(&mut open).resizable(true).default_width(640.0).show_closable(ctx, |ui| {
        if state.volume.is_none() {
            note(ui, "The open file has no volumetric data: open a CHGCAR,");
            note(ui, "LOCPOT, ELFCAR, cube or XSF file with a grid.");
            return;
        }
        let selected = state.status.selected;
        let actions = &mut state.actions;
        let it = &mut state.integrals;

        heading(ui, "Spheres");
        ui.horizontal(|ui| {
            for centers in Centers::ALL {
                ui.selectable_value(&mut it.centers, centers, centers.name());
            }
        });
        let ready = match it.centers {
            Centers::Cell => {
                note(ui, format!("One sphere around each of the {} atoms.", it.atoms));
                it.atoms > 0
            }
            Centers::Selected => {
                let text = match selected {
                    0 => "Select atoms in the 3D view first.".to_owned(),
                    1 => "One sphere around the selected atom.".to_owned(),
                    n => format!("One sphere around each of the {n} selected atoms."),
                };
                note(ui, text);
                selected > 0
            }
            Centers::Point => {
                Grid::new("integral_point").num_columns(2).spacing(vec2(12.0, 5.0)).show(
                    ui,
                    |ui| {
                        ui.label(caps("Point", 9.5, TEXT_MUTED));
                        ui.horizontal(|ui| {
                            for (axis, value) in ["x", "y", "z"].iter().zip(&mut it.point) {
                                ui.label(RichText::new(*axis).font(mono(10.5)).color(TEXT_MUTED));
                                ui.add(egui::DragValue::new(value).speed(0.005).max_decimals(4));
                            }
                        });
                        ui.end_row();
                        ui.label(caps("Radius", 9.5, TEXT_MUTED));
                        ui.add(
                            egui::DragValue::new(&mut it.point_radius)
                                .speed(0.01)
                                .range(0.05..=50.0)
                                .max_decimals(3)
                                .suffix(" Å"),
                        );
                        ui.end_row();
                    },
                );
                note(ui, "Fractional coordinates of the data's box.");
                true
            }
        };
        if it.centers != Centers::Point && !it.radii.is_empty() {
            heading(ui, "Radii");
            Grid::new("integral_radii").num_columns(8).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
                for (n, (element, radius)) in it.radii.iter_mut().enumerate() {
                    ui.label(RichText::new(element.symbol()).font(mono(11.0)).color(ACCENT));
                    ui.add(
                        egui::DragValue::new(radius)
                            .speed(0.01)
                            .range(0.05..=10.0)
                            .max_decimals(3)
                            .suffix(" Å"),
                    );
                    if n % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
            if ui
                .small_button("Covalent radii")
                .on_hover_text("Put every radius back to its element's covalent radius")
                .clicked()
            {
                for (element, radius) in &mut it.radii {
                    *radius = default_radius(*element);
                }
            }
        }
        ui.add_space(4.0);
        if ui
            .add_enabled(ready, Button::new("Integrate"))
            .on_hover_text("Sum every field of the data over the spheres")
            .clicked()
        {
            actions.push(Action::Integrate);
        }
        if let Some(text) = &it.note {
            note(ui, text.clone());
        }
        if let Some(table) = &it.table {
            results(ui, table);
        }
    });
    state.windows.integrals = open;
}

/// The integrals table, its sums and the whole box's.
fn results(ui: &mut Ui, table: &IntegralTable) {
    heading(ui, "Integrals");
    const NUMBER: f32 = 34.0;
    const LABEL: f32 = 64.0;
    const RADIUS: f32 = 46.0;
    const VOLUME: f32 = 64.0;
    // Wide enough for the heading in capitals.
    let widths: Vec<f32> = table
        .columns
        .iter()
        .map(|(name, _)| (name.chars().count() as f32 * 7.5 + 12.0).max(84.0))
        .collect();
    let row_height = 18.0;
    egui::ScrollArea::horizontal().id_salt("integrals_wide").show(ui, |ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                heading_cell(ui, NUMBER, "#", "");
                ui.allocate_ui_with_layout(vec2(LABEL, 28.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_min_width(LABEL);
                    ui.label(caps("Atom", 9.0, TEXT_MUTED));
                });
                heading_cell(ui, RADIUS, "r", "Å");
                for ((name, unit), width) in table.columns.iter().zip(&widths) {
                    heading_cell(ui, *width, name, unit);
                }
                heading_cell(ui, VOLUME, "V", "Å³");
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt("integrals_rows").max_height(260.0).show_rows(
                ui,
                row_height,
                table.rows.len(),
                |ui, range| {
                    for row in &table.rows[range] {
                        ui.horizontal(|ui| {
                            let number =
                                row.center.number.map_or_else(String::new, |n| n.to_string());
                            cell(
                                ui,
                                NUMBER,
                                RichText::new(number).font(mono(10.5)).color(TEXT_MUTED),
                                true,
                            );
                            cell(
                                ui,
                                LABEL,
                                RichText::new(&row.center.label).font(mono(11.0)),
                                false,
                            );
                            let r = format!("{:.3}", row.center.radius);
                            cell(
                                ui,
                                RADIUS,
                                RichText::new(r).font(mono(10.5)).color(TEXT_MUTED),
                                true,
                            );
                            for (value, width) in row.values.iter().zip(&widths) {
                                let text = RichText::new(amount(*value))
                                    .font(mono(11.0))
                                    .color(TEXT_STRONG);
                                cell(ui, *width, text, true);
                            }
                            let v = format!("{:.3}", row.volume);
                            cell(
                                ui,
                                VOLUME,
                                RichText::new(v).font(mono(10.5)).color(TEXT_MUTED),
                                true,
                            );
                        });
                    }
                },
            );
            ui.separator();
            let (sums, volume) = table.sums();
            let footer = |ui: &mut Ui, name: &str, values: &[f64], volume: f64| {
                ui.horizontal(|ui| {
                    cell(ui, NUMBER, RichText::new(""), true);
                    cell(
                        ui,
                        LABEL + RADIUS + ui.spacing().item_spacing.x,
                        caps(name, 9.0, TEXT_MUTED),
                        false,
                    );
                    for (value, width) in values.iter().zip(&widths) {
                        cell(
                            ui,
                            *width,
                            RichText::new(amount(*value)).font(mono(11.0)).color(ACCENT),
                            true,
                        );
                    }
                    let v = format!("{volume:.3}");
                    cell(ui, VOLUME, RichText::new(v).font(mono(10.5)).color(TEXT_MUTED), true);
                });
            };
            footer(ui, "Spheres", &sums, volume);
            footer(
                ui,
                if table.periodic { "Cell" } else { "Box" },
                &table.totals,
                table.box_volume,
            );
        });
    });
    let share =
        100.0 * table.rows.iter().map(|r| r.volume).sum::<f64>() / table.box_volume.max(1e-12);
    note(
        ui,
        format!(
            "The spheres hold {share:.1} % of the {}'s volume (counted twice where they overlap).",
            if table.periodic { "cell" } else { "box" }
        ),
    );
    ui.horizontal(|ui| {
        if ui.button("Copy").on_hover_text("Copy the table as tab-separated text").clicked() {
            ui.ctx().copy_text(table.text());
        }
        let rows = table.rows.len();
        let spheres = if rows == 1 { "1 sphere".to_owned() } else { format!("{rows} spheres") };
        note(ui, format!("{spheres} in {:.0} ms", table.elapsed_ms));
    });
}

fn volume_render_window(ctx: &egui::Context, state: &mut UiState) {
    let mut open = state.windows.volume_render;
    let mut changed = false;
    let window = place(egui::Window::new("Volume Rendering"), 150.0);
    window.open(&mut open).resizable(false).show_closable(ctx, |ui| {
        ui.set_width(440.0);
        let Some(info) = state.volume.clone() else {
            note(ui, "The open file has no volumetric data: open a CHGCAR,");
            note(ui, "LOCPOT, ELFCAR, cube or XSF file with a grid.");
            return;
        };
        let actions = &mut state.actions;
        let style = &mut state.volume_render;
        ui.horizontal(|ui| {
            changed |= widgets::check(ui, &mut style.show, "Show the volume", true).changed();
        });
        heading(ui, "Field");
        let name =
            |c: FieldChoice| info.choices.iter().find(|(f, _)| *f == c).map(|(_, n)| n.clone());
        egui::ComboBox::from_id_salt("volume_render_field")
            .selected_text(name(style.field).unwrap_or_default())
            .width(200.0)
            .show_ui(ui, |ui| {
                for (choice, label) in &info.choices {
                    if ui.selectable_label(*choice == style.field, label).clicked()
                        && *choice != style.field
                    {
                        actions.push(Action::VolumeRenderField(*choice));
                    }
                }
            });

        heading(ui, "Transfer function");
        changed |= transfer_editor(ui, style, &state.volume_histogram);
        ui.add_space(2.0);
        gradient_bar(ui, style.gradient, vec2(ui.available_width(), 10.0));
        let unit = info.quantity.unit();
        ui.horizontal(|ui| {
            let ends = [0usize, 1];
            for end in ends {
                let label = if end == 0 { "Low" } else { "High" };
                ui.label(caps(label, 9.5, TEXT_MUTED));
                let value = &mut style.range[end];
                let speed = (value.abs() * 0.01).max(1e-6);
                changed |= ui
                    .add(
                        egui::DragValue::new(value)
                            .speed(speed)
                            .custom_formatter(|v, _| level_text(v)),
                    )
                    .changed();
                if end == 0 {
                    ui.add_space(8.0);
                }
            }
            ui.label(RichText::new(unit).font(mono(10.5)).color(TEXT_MUTED));
        });
        if style.logarithmic && style.range[0] <= 0.0 {
            warn(ui, "A logarithmic scale needs a low end above 0");
        }
        if style.range[1] <= style.range[0] {
            warn(ui, "The high end must lie above the low end");
        }
        ui.horizontal(|ui| {
            ui.label(caps("Scale", 9.5, TEXT_MUTED));
            changed |= ui.selectable_value(&mut style.logarithmic, false, "Linear").changed();
            changed |= ui.selectable_value(&mut style.logarithmic, true, "Logarithmic").changed();
            ui.add_space(8.0);
            ui.label(caps("Colors", 9.5, TEXT_MUTED));
            egui::ComboBox::from_id_salt("volume_render_gradient")
                .selected_text(style.gradient.name())
                .width(120.0)
                .show_ui(ui, |ui| {
                    for gradient in Gradient::ALL {
                        changed |= ui
                            .selectable_value(&mut style.gradient, gradient, gradient.name())
                            .changed();
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(caps("Opacity", 9.5, TEXT_MUTED));
            for shape in OpacityShape::ALL {
                if ui
                    .small_button(shape.name())
                    .on_hover_text("Start the opacity curve from this shape")
                    .clicked()
                {
                    style.points = shape.points();
                    changed = true;
                }
            }
            ui.add_space(8.0);
            if ui
                .small_button("Fit range")
                .on_hover_text("Set the range to the field's values")
                .clicked()
            {
                actions.push(Action::FitVolumeRender { all: false });
            }
            if ui
                .small_button("Fit all")
                .on_hover_text("Choose the scale, colors, range and opacity curve from the values")
                .clicked()
            {
                actions.push(Action::FitVolumeRender { all: true });
            }
        });
        note(ui, "Click to add a point, drag one to move it, right-click to remove it.");

        heading(ui, "Density");
        ui.horizontal(|ui| {
            changed |= ui
                .add(egui::Slider::new(&mut style.density, 0.0..=1.0).show_value(true))
                .on_hover_text("How much light the volume holds back where its opacity is full")
                .changed();
        });
        if let Some([x, y, z]) = state.volume_render_grid {
            note(ui, format!("The GPU marches rays through a {x}×{y}×{z} grid (16-bit)."));
        }
    });
    state.windows.volume_render = open;
    if changed {
        state.volume_render.tidy_points();
        state.actions.push(Action::VolumeRenderChanged);
    }
}

/// The opacity curve over the histogram of the field's values, its points
/// draggable; true if it changed.
fn transfer_editor(ui: &mut Ui, style: &mut VolumeRender, histogram: &[f32]) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 120.0), Sense::click_and_drag());
    let painter = ui.painter_at(rect.expand(4.0));
    painter.rect_filled(rect, 2.0, RAISED);
    let inner = rect.shrink(6.0);
    let to_screen = |p: OpacityPoint| {
        pos2(inner.left() + p.at * inner.width(), inner.bottom() - p.opacity * inner.height())
    };
    let from_screen = |pos: egui::Pos2| OpacityPoint {
        at: ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0),
        opacity: ((inner.bottom() - pos.y) / inner.height()).clamp(0.0, 1.0),
    };
    // The values' spread, behind.
    if !histogram.is_empty() {
        let bar = inner.width() / histogram.len() as f32;
        for (i, &h) in histogram.iter().enumerate() {
            if h <= 0.0 {
                continue;
            }
            let x = inner.left() + i as f32 * bar;
            let top = inner.bottom() - h * inner.height();
            painter.rect_filled(
                Rect::from_min_max(pos2(x, top), pos2(x + bar, inner.bottom())),
                0.0,
                LINE_STRONG,
            );
        }
    }
    // The transfer function itself: each color as opaque as the curve.
    let columns = 96;
    let column = inner.width() / columns as f32;
    for i in 0..columns {
        let t = (i as f32 + 0.5) / columns as f32;
        let opacity = style.opacity_at(t);
        let [r, g, b] = style.gradient.at(t);
        let x = inner.left() + i as f32 * column;
        let top = inner.bottom() - opacity * inner.height();
        let color = Color32::from_rgba_unmultiplied(r, g, b, 150);
        painter.rect_filled(
            Rect::from_min_max(pos2(x, top), pos2(x + column + 0.5, inner.bottom())),
            0.0,
            color,
        );
    }
    painter.line_segment([inner.left_bottom(), inner.right_bottom()], Stroke::new(1.0, LINE));
    let line: Vec<egui::Pos2> = style.points.iter().map(|&p| to_screen(p)).collect();
    painter.add(egui::Shape::line(line.clone(), Stroke::new(1.5, TEXT_STRONG)));

    let id = response.id.with("dragged");
    let nearest = |pos: egui::Pos2| {
        line.iter()
            .enumerate()
            .map(|(i, p)| (i, p.distance(pos)))
            .filter(|(_, d)| *d <= 9.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let mut changed = false;
    let pointer = response.interact_pointer_pos();
    // A drag starts once the pointer has moved a little: the point is the
    // one under the press, not under the pointer now.
    if response.drag_started()
        && let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(pointer)
    {
        let index = nearest(pos).unwrap_or_else(|| {
            let point = from_screen(pos);
            let at = style.points.partition_point(|p| p.at < point.at);
            style.points.insert(at, point);
            changed = true;
            at
        });
        ui.data_mut(|d| d.insert_temp(id, index));
    }
    if response.dragged()
        && let (Some(pos), Some(index)) = (pointer, ui.data(|d| d.get_temp::<usize>(id)))
        && index < style.points.len()
    {
        let mut point = from_screen(pos);
        let last = style.points.len() - 1;
        // The ends stay at the ends; others between their neighbors.
        point.at = match index {
            0 => 0.0,
            i if i == last => 1.0,
            i => point.at.clamp(style.points[i - 1].at, style.points[i + 1].at),
        };
        if style.points[index] != point {
            style.points[index] = point;
            changed = true;
        }
    }
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<usize>(id));
    }
    if response.clicked()
        && let Some(pos) = pointer
        && nearest(pos).is_none()
    {
        let point = from_screen(pos);
        let at = style.points.partition_point(|p| p.at < point.at);
        style.points.insert(at, point);
        changed = true;
    }
    if (response.secondary_clicked() || response.double_clicked())
        && let Some(index) = pointer.and_then(nearest)
        && index > 0
        && index + 1 < style.points.len()
    {
        style.points.remove(index);
        changed = true;
    }
    let held = ui.data(|d| d.get_temp::<usize>(id));
    let hover = response.hover_pos().and_then(nearest);
    for (i, p) in line.iter().enumerate() {
        let active = held == Some(i) || hover == Some(i);
        painter.circle(
            *p,
            if active { 5.0 } else { 3.5 },
            if active { ACCENT } else { TEXT_STRONG },
            Stroke::new(1.0, RAISED),
        );
    }
    // What the cursor points at.
    if let Some(pos) = response.hover_pos() {
        let t = ((pos.x - inner.left()) / inner.width()).clamp(0.0, 1.0);
        let text = format!(
            "{}  ·  {:.0} %",
            level_text(f64::from(style.value_at(t))),
            100.0 * style.opacity_at(t)
        );
        painter.text(
            inner.right_top() + vec2(-2.0, 2.0),
            egui::Align2::RIGHT_TOP,
            text,
            mono(10.0),
            TEXT_MUTED,
        );
    }
    changed
}
