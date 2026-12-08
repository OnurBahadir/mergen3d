//! The 2D map: the slice the Slices window edits, drawn flat with its
//! contour lines, Å axes and color bar. The cursor reads values off it,
//! dragging draws a line whose profile shows below, the wheel zooms and the
//! right button pans.

use std::fmt;
use std::sync::Arc;

use egui::{
    Align2, Color32, ColorImage, FontId, PointerButton, Pos2, Rect, RichText, Sense, Shape, Stroke,
    TextureHandle, TextureOptions, Ui, pos2, vec2,
};
use mergen3d_geometry::ContourSegment;

use super::theme::{ACCENT, BG, LINE, LINE_STRONG, MEASURE, PANEL, TEXT, TEXT_MUTED, caps, mono};
use super::windows::level_text;
use super::{Action, UiState};
use crate::isosurfaces::Gradient;
use crate::slices::{Slice, SliceSamples, scale_position};

/// Points of a profile.
const PROFILE_POINTS: usize = 400;
/// Height of the profile plot, points.
const PROFILE_HEIGHT: f32 = 130.0;
/// Room for the axes' labels, points.
const LEFT_AXIS: f32 = 48.0;
const BOTTOM_AXIS: f32 = 26.0;
/// Width of the color bar column, points.
const COLOR_BAR: f32 = 92.0;

/// The map's view and what it drew last.
#[derive(Default)]
pub struct MapState {
    cache: Option<MapCache>,
    /// 1 shows the whole slice.
    zoom: f64,
    /// The point of the slice at the middle of the view, Å along u and v.
    center: Option<[f64; 2]>,
    /// Ends of the profile line, Å along u and v.
    profile: Option<[[f64; 2]; 2]>,
    /// Where a drag that draws a profile line started.
    drag_start: Option<[f64; 2]>,
    /// Whether the profile plot has its room below the map. It changes
    /// only between drags: the map keeps its size under a line being drawn.
    plot_shown: bool,
}

impl fmt::Debug for MapState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MapState")
            .field("zoom", &self.zoom)
            .field("center", &self.center)
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

/// How a map was colored, to tell when to color it again.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    gradient: Gradient,
    range: [f32; 2],
    logarithmic: bool,
    contours: u32,
}

impl Look {
    fn of(slice: &Slice) -> Self {
        Self {
            gradient: slice.gradient,
            range: slice.range,
            logarithmic: slice.logarithmic,
            contours: slice.contours,
        }
    }
}

struct MapCache {
    samples: Arc<SliceSamples>,
    look: Look,
    texture: TextureHandle,
    /// Contour segments per level, in sample coordinates.
    contours: Vec<Vec<ContourSegment>>,
}

/// From Å along u and v to the screen and back.
#[derive(Clone, Copy)]
struct View {
    area: Rect,
    /// Points per Å.
    scale: f64,
    center: [f64; 2],
}

impl View {
    fn to_screen(self, [s, t]: [f64; 2]) -> Pos2 {
        let c = self.area.center();
        pos2(
            c.x + ((s - self.center[0]) * self.scale) as f32,
            c.y - ((t - self.center[1]) * self.scale) as f32,
        )
    }

    fn to_slice(self, p: Pos2) -> [f64; 2] {
        let c = self.area.center();
        [
            self.center[0] + f64::from(p.x - c.x) / self.scale,
            self.center[1] - f64::from(p.y - c.y) / self.scale,
        ]
    }
}

pub fn show(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    let index = state.map_slice;
    let samples = state.slice_samples.get(index).cloned().flatten();
    let slice = state.slices.get(index).cloned();
    header(ui, state, samples.as_deref(), slice.as_ref());
    let (Some(samples), Some(slice)) = (samples, slice) else {
        let message = if state.volume.is_none() {
            "Open a file with volumetric data (CHGCAR, LOCPOT, ELFCAR, cube, XSF)."
        } else if state.slices.is_empty() {
            "No slices yet: add one in Objects › Slices."
        } else {
            "The slice misses the boundary."
        };
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            ui.label(RichText::new(message).font(mono(11.0)).color(TEXT_MUTED));
            if state.volume.is_some() && ui.button("Slices…").clicked() {
                state.windows.slices = true;
            }
        });
        return;
    };
    let map = &mut state.map;
    update_cache(ui.ctx(), map, &samples, &slice);
    let unit = samples.quantity.unit();

    let full = ui.available_rect_before_wrap();
    let profile_height = if map.plot_shown { PROFILE_HEIGHT } else { 0.0 };
    let map_rect = Rect::from_min_max(
        full.min,
        pos2(full.right() - COLOR_BAR, full.bottom() - profile_height),
    );
    let area = Rect::from_min_max(
        map_rect.min + vec2(LEFT_AXIS, 10.0),
        map_rect.max - vec2(12.0, BOTTOM_AXIS),
    );
    if area.width() < 40.0 || area.height() < 40.0 {
        return;
    }
    let response = ui.interact(area, ui.make_persistent_id("slice_map"), Sense::click_and_drag());
    let size = samples.frame().size;
    if map.zoom <= 0.0 {
        map.zoom = 1.0;
    }
    let fit = (f64::from(area.width()) / size[0]).min(f64::from(area.height()) / size[1]);
    let center = *map.center.get_or_insert([0.5 * size[0], 0.5 * size[1]]);
    let mut view = View { area, scale: fit * map.zoom, center };

    // Zoom about the cursor, pan with the right button, reset on a double click.
    if let Some(cursor) = response.hover_pos() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            let before = view.to_slice(cursor);
            map.zoom = (map.zoom * f64::from((scroll / 200.0).exp())).clamp(0.5, 200.0);
            view.scale = fit * map.zoom;
            let after = view.to_slice(cursor);
            view.center =
                [view.center[0] + before[0] - after[0], view.center[1] + before[1] - after[1]];
        }
    }
    if response.dragged_by(PointerButton::Secondary) || response.dragged_by(PointerButton::Middle) {
        let d = response.drag_delta();
        view.center[0] -= f64::from(d.x) / view.scale;
        view.center[1] += f64::from(d.y) / view.scale;
    }
    if response.double_clicked() {
        map.zoom = 1.0;
        view.scale = fit;
        view.center = [0.5 * size[0], 0.5 * size[1]];
    }
    map.center = Some(view.center);
    // A drag with the left button draws the profile line, from the press.
    if response.drag_started_by(PointerButton::Primary) {
        let origin = ui.input(|i| i.pointer.press_origin());
        map.drag_start = origin.or(response.interact_pointer_pos()).map(|p| view.to_slice(p));
    }
    if response.dragged_by(PointerButton::Primary)
        && let (Some(start), Some(p)) = (map.drag_start, response.interact_pointer_pos())
    {
        let end = view.to_slice(p);
        if (end[0] - start[0]).hypot(end[1] - start[1]) * view.scale > 3.0 {
            map.profile = Some([start, end]);
        }
    }
    if response.drag_stopped() {
        map.drag_start = None;
    }
    if response.clicked_by(PointerButton::Secondary) {
        map.profile = None;
    }
    if map.drag_start.is_none() {
        map.plot_shown = map.profile.is_some();
    }

    let painter = ui.painter_at(map_rect);
    painter.rect_filled(area, 0.0, BG);
    let clipped = painter.with_clip_rect(area);
    // The image: one texel per sample, centered on it.
    let [du, dv] = samples.spacing();
    let cache = map.cache.as_ref().expect("made above");
    let image = Rect::from_two_pos(
        view.to_screen([-0.5 * du, -0.5 * dv]),
        view.to_screen([size[0] + 0.5 * du, size[1] + 0.5 * dv]),
    );
    clipped.image(
        cache.texture.id(),
        image,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    // Contour lines and the slice's outline.
    let [r, g, b, a] = slice.contour_color;
    let contour = Stroke::new(1.0, Color32::from_rgba_unmultiplied(r, g, b, a));
    let mut shapes = Vec::new();
    for level in &cache.contours {
        for [p, q] in level {
            let at = |c: [f32; 2]| view.to_screen([f64::from(c[0]) * du, f64::from(c[1]) * dv]);
            shapes.push(Shape::line_segment([at(*p), at(*q)], contour));
        }
    }
    clipped.extend(shapes);
    let outline: Vec<Pos2> = samples.frame().outline.iter().map(|&c| view.to_screen(c)).collect();
    clipped.add(Shape::closed_line(outline, Stroke::new(1.0, LINE_STRONG)));
    axes(&painter, &view, size);

    // The profile line, and the cursor's readout.
    let profile = map.profile.map(|[a, b]| (a, b, samples.profile(a, b, PROFILE_POINTS)));
    if let Some((a, b, _)) = &profile {
        let (pa, pb) = (view.to_screen(*a), view.to_screen(*b));
        clipped.line_segment([pa, pb], Stroke::new(1.5, ACCENT));
        clipped.circle_filled(pa, 3.0, ACCENT);
        clipped.circle_stroke(pb, 3.5, Stroke::new(1.5, ACCENT));
    }
    let hovered = response.hover_pos().map(|p| view.to_slice(p));
    if let Some(st) = hovered {
        readout(ui, &painter, map_rect, &samples, st, unit);
    }
    color_bar(
        ui,
        Rect::from_min_max(pos2(map_rect.right(), area.top()), pos2(full.right(), area.bottom())),
        &slice,
        unit,
    );
    if let Some((a, b, values)) = profile {
        let rect = Rect::from_min_max(
            pos2(full.left(), map_rect.bottom()),
            pos2(full.right(), full.bottom()),
        );
        profile_plot(ui, rect, &values, unit, &view, (a, b));
    }
    ui.allocate_rect(full, Sense::hover());
}

/// The slice chooser, what the map shows, and the export buttons.
fn header(ui: &mut Ui, state: &mut UiState, samples: Option<&SliceSamples>, slice: Option<&Slice>) {
    let height = 30.0;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(row, 0.0, PANEL);
    ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, LINE));
    let mut inner = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row.shrink2(vec2(12.0, 3.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let ui = &mut inner;
    ui.label(caps("Slice", 9.5, TEXT_MUTED));
    let names: Vec<String> = state.slices.iter().map(|s| s.plane.name()).collect();
    let shown = names.get(state.map_slice).map_or("—", String::as_str);
    egui::ComboBox::from_id_salt("map_slice").selected_text(shown).width(170.0).show_ui(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            if ui.selectable_label(i == state.map_slice, name).clicked() {
                state.map_slice = i;
            }
        }
    });
    if let (Some(samples), Some(slice)) = (samples, slice) {
        let field = state
            .volume
            .as_ref()
            .and_then(|info| info.choices.iter().find(|(c, _)| *c == slice.field))
            .map_or_else(String::new, |(_, n)| n.clone());
        let [nu, nv] = samples.counts;
        let size = samples.frame().size;
        ui.label(
            RichText::new(format!(
                "{field} · {:.2} × {:.2} Å · {nu} × {nv} samples",
                size[0], size[1]
            ))
            .font(mono(10.5))
            .color(TEXT_MUTED),
        );
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let has_map = samples.is_some() && slice.is_some();
        if ui.button("Slices…").clicked() {
            state.windows.slices = true;
        }
        let profile = state.map.profile;
        if ui
            .add_enabled(profile.is_some() && has_map, egui::Button::new("Copy profile"))
            .on_hover_text("Distance and value along the line, as text")
            .on_disabled_hover_text("Drag across the map to draw a line")
            .clicked()
            && let (Some(samples), Some(slice), Some([a, b])) = (samples, slice, profile)
        {
            ui.ctx().copy_text(profile_text(samples, slice, a, b));
        }
        if ui
            .add_enabled(has_map, egui::Button::new("Data…"))
            .on_hover_text("The sampled values as text, one row per line")
            .clicked()
        {
            state.actions.push(Action::ExportMapData);
        }
        if ui
            .add_enabled(has_map, egui::Button::new("PNG…"))
            .on_hover_text("The map with its contour lines as an image")
            .clicked()
        {
            state.actions.push(Action::ExportMapImage);
        }
    });
}

/// Colors the map again, and finds its contour lines, when the slice or
/// its look changed; starts the view over for another slice.
fn update_cache(
    ctx: &egui::Context,
    map: &mut MapState,
    samples: &Arc<SliceSamples>,
    slice: &Slice,
) {
    let look = Look::of(slice);
    if let Some(cache) = &map.cache
        && Arc::ptr_eq(&cache.samples, samples)
        && cache.look == look
    {
        return;
    }
    let moved = map.cache.as_ref().is_none_or(|c| c.samples.frame() != samples.frame());
    if moved {
        map.zoom = 1.0;
        map.center = None;
        map.profile = None;
    }
    let [nu, nv] = samples.counts;
    let pixels: Vec<u8> = samples.pixels(slice).into_iter().flatten().collect();
    let image = ColorImage::from_rgba_unmultiplied([nu, nv], &pixels);
    let contours = samples.contours(&slice.contour_levels()).into_iter().map(|(_, s)| s).collect();
    let texture = match map.cache.take() {
        Some(mut cache) => {
            cache.texture.set(image, TextureOptions::LINEAR);
            cache.texture
        }
        None => ctx.load_texture("slice map", image, TextureOptions::LINEAR),
    };
    map.cache = Some(MapCache { samples: samples.clone(), look, texture, contours });
}

/// A step of 1, 2 or 5 times a power of ten giving about `count` ticks
/// over `span`.
fn nice_step(span: f64, count: f64) -> f64 {
    let raw = (span / count.max(1.0)).max(1e-12);
    let power = 10f64.powf(raw.log10().floor());
    let mantissa = raw / power;
    let nice = if mantissa < 1.5 {
        1.0
    } else if mantissa < 3.5 {
        2.0
    } else if mantissa < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * power
}

/// A tick's value with as many decimals as its step has (one for 0.2), so
/// that 3 × 0.2 reads 0.6 and not 0.6000000000000001.
fn tick_text(value: f64, step: f64) -> String {
    let decimals = (-step.log10().floor()).clamp(0.0, 12.0) as usize;
    // Adding 0 turns −0 into 0.
    let value = (value / step).round() * step + 0.0;
    format!("{value:.decimals$}")
}

/// Ticks in Å along the bottom (u) and left (v) of the map.
fn axes(painter: &egui::Painter, view: &View, size: [f64; 2]) {
    let area = view.area;
    let font = FontId::new(9.5, egui::FontFamily::Monospace);
    let tick = Stroke::new(1.0, LINE_STRONG);
    painter.rect_stroke(area, 0.0, Stroke::new(1.0, LINE), egui::StrokeKind::Outside);
    let lo = view.to_slice(area.left_bottom());
    let hi = view.to_slice(area.right_top());
    for axis in 0..2 {
        let (from, to) = (lo[axis].max(0.0), hi[axis].min(size[axis]));
        if to <= from {
            continue;
        }
        // About one label per 70 points of the slice shown.
        let pixels = (to - from) * view.scale;
        let step = nice_step(to - from, pixels / if axis == 0 { 70.0 } else { 40.0 });
        let mut value = (from / step).ceil() * step;
        while value <= to + 1e-9 * step {
            let text = tick_text(value, step);
            if axis == 0 {
                let x = view.to_screen([value, 0.0]).x;
                painter.vline(x, area.bottom()..=area.bottom() + 4.0, tick);
                painter.text(
                    pos2(x, area.bottom() + 6.0),
                    Align2::CENTER_TOP,
                    text,
                    font.clone(),
                    TEXT_MUTED,
                );
            } else {
                let y = view.to_screen([0.0, value]).y;
                painter.hline(area.left() - 4.0..=area.left(), y, tick);
                painter.text(
                    pos2(area.left() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    text,
                    font.clone(),
                    TEXT_MUTED,
                );
            }
            value += step;
        }
    }
    // Axis names in the corner below the v labels and above them.
    painter.text(
        area.left_bottom() + vec2(-6.0, 6.0),
        Align2::RIGHT_TOP,
        "u Å",
        font.clone(),
        TEXT_MUTED,
    );
    painter.text(area.left_top() + vec2(-6.0, -10.0), Align2::RIGHT_TOP, "v Å", font, TEXT_MUTED);
}

/// Where the cursor is and the value there, along the map's top.
fn readout(
    ui: &Ui,
    painter: &egui::Painter,
    map_rect: Rect,
    samples: &SliceSamples,
    st: [f64; 2],
    unit: &str,
) {
    let frame = samples.frame();
    let point = frame.point(st);
    let value = if frame.contains(st, 1e-6 * frame.size[0].max(frame.size[1])) {
        samples.volume_value(point)
    } else {
        None
    };
    let f = samples.fractional(point);
    let mut text =
        format!("u {:.3}  v {:.3} Å   frac {:.4} {:.4} {:.4}", st[0], st[1], f.x, f.y, f.z);
    if let Some(v) = value {
        text.push_str(&format!("   {} {unit}", level_text(f64::from(v))));
    }
    let font = FontId::new(10.5, egui::FontFamily::Monospace);
    let galley = ui.fonts_mut(|fonts| fonts.layout_no_wrap(text, font, TEXT));
    let pos = pos2(map_rect.left() + LEFT_AXIS + 6.0, map_rect.top() + 14.0);
    let back = Rect::from_min_size(pos - vec2(4.0, 2.0), galley.size() + vec2(8.0, 4.0));
    painter.rect_filled(back, 2.0, Color32::from_black_alpha(170));
    painter.galley(pos, galley, TEXT);
}

/// The color scale from its low end (bottom) to its high end, with ticks
/// and the contour levels.
fn color_bar(ui: &Ui, rect: Rect, slice: &Slice, unit: &str) {
    let painter = ui.painter_at(rect.expand2(vec2(0.0, 12.0)));
    let bar = Rect::from_min_max(
        rect.left_top() + vec2(4.0, 12.0),
        pos2(rect.left() + 18.0, rect.bottom()),
    );
    let steps = 96;
    let height = bar.height() / steps as f32;
    for i in 0..steps {
        let [r, g, b] = slice.gradient.at((i as f32 + 0.5) / steps as f32);
        let y = bar.bottom() - (i + 1) as f32 * height;
        let part = Rect::from_min_max(pos2(bar.left(), y), pos2(bar.right(), y + height + 0.5));
        painter.rect_filled(part, 0.0, Color32::from_rgb(r, g, b));
    }
    painter.rect_stroke(bar, 0.0, Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Outside);
    let at = |v: f32| {
        let t = scale_position(v, slice.range, slice.logarithmic);
        bar.bottom() - t.clamp(0.0, 1.0) * bar.height()
    };
    let [r, g, b, _] = slice.contour_color;
    for level in slice.contour_levels() {
        painter.hline(bar.x_range(), at(level), Stroke::new(1.0, Color32::from_rgb(r, g, b)));
    }
    let font = FontId::new(9.5, egui::FontFamily::Monospace);
    for v in bar_ticks(slice) {
        let y = at(v);
        painter.hline(bar.right()..=bar.right() + 4.0, y, Stroke::new(1.0, LINE_STRONG));
        painter.text(
            pos2(bar.right() + 6.0, y),
            Align2::LEFT_CENTER,
            level_text(f64::from(v)),
            font.clone(),
            TEXT_MUTED,
        );
    }
    let scale = if slice.logarithmic { "log" } else { "linear" };
    let caption = if unit.is_empty() { scale.to_owned() } else { format!("{unit}, {scale}") };
    painter.text(rect.left_top() + vec2(4.0, -8.0), Align2::LEFT_TOP, caption, font, TEXT_MUTED);
}

/// Values labeled on the color bar: its ends and round values between.
fn bar_ticks(slice: &Slice) -> Vec<f32> {
    let [lo, hi] = slice.range;
    let mut ticks = vec![lo, hi];
    if slice.logarithmic && lo > 0.0 {
        let (a, b) = (lo.log10().ceil() as i32, hi.log10().floor() as i32);
        ticks.extend((a..=b).map(|e| 10f32.powi(e)));
    } else {
        let step = nice_step(f64::from(hi - lo), 4.0) as f32;
        let mut v = (lo / step).ceil() * step;
        while v < hi {
            ticks.push(v);
            v += step;
        }
    }
    // Leave out ticks crowding the ends.
    let near = |a: f32, b: f32| (slice.position(a) - slice.position(b)).abs() < 0.06;
    let mut kept: Vec<f32> = Vec::new();
    for v in ticks {
        if !kept.iter().any(|&k| near(k, v)) {
            kept.push(v);
        }
    }
    kept
}

/// Values along the profile line, with the cursor's reading.
fn profile_plot(
    ui: &Ui,
    rect: Rect,
    values: &[(f64, f32)],
    unit: &str,
    view: &View,
    (a, b): ([f64; 2], [f64; 2]),
) {
    let painter = ui.painter_at(rect);
    painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, LINE));
    let plot = Rect::from_min_max(
        rect.min + vec2(LEFT_AXIS + 16.0, 14.0),
        rect.max - vec2(COLOR_BAR + 12.0, BOTTOM_AXIS - 4.0),
    );
    if plot.width() < 20.0 || plot.height() < 20.0 || values.len() < 2 {
        return;
    }
    painter.rect_filled(plot, 0.0, BG);
    painter.rect_stroke(plot, 0.0, Stroke::new(1.0, LINE), egui::StrokeKind::Outside);
    let length = values.last().map_or(1.0, |v| v.0).max(1e-9);
    let finite = values.iter().map(|v| v.1).filter(|v| v.is_finite());
    let (lo, hi) =
        finite.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), v| (l.min(v), h.max(v)));
    let (lo, hi) = if hi > lo { (lo, hi) } else { (lo - 1.0, lo + 1.0) };
    let pad = 0.06 * (hi - lo);
    let (lo, hi) = (lo - pad, hi + pad);
    let to_screen = |d: f64, v: f32| {
        pos2(
            plot.left() + (d / length) as f32 * plot.width(),
            plot.bottom() - (v - lo) / (hi - lo) * plot.height(),
        )
    };
    let font = FontId::new(9.5, egui::FontFamily::Monospace);
    let tick = Stroke::new(1.0, LINE_STRONG);
    let d_step = nice_step(length, f64::from(plot.width()) / 80.0);
    let mut d = 0.0;
    while d <= length + 1e-9 {
        let x = to_screen(d, lo).x;
        painter.vline(x, plot.bottom()..=plot.bottom() + 4.0, tick);
        painter.text(
            pos2(x, plot.bottom() + 5.0),
            Align2::CENTER_TOP,
            tick_text(d, d_step),
            font.clone(),
            TEXT_MUTED,
        );
        d += d_step;
    }
    let step = nice_step(f64::from(hi - lo), 3.0);
    let mut v = (f64::from(lo) / step).ceil() * step;
    while v <= f64::from(hi) {
        let y = to_screen(0.0, v as f32).y;
        painter.hline(plot.left() - 4.0..=plot.left(), y, tick);
        // Decimals as the step has them, where that stays short.
        let text = if (1e-3..1e4).contains(&step) { tick_text(v, step) } else { level_text(v) };
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            text,
            font.clone(),
            TEXT_MUTED,
        );
        v += step;
    }
    // The distance's name in the corner below the value labels, as on the
    // map (below the ticks the panel may end), clear of the first tick's.
    let first = painter.layout_no_wrap(tick_text(0.0, d_step), font.clone(), TEXT_MUTED);
    painter.text(
        plot.left_bottom() + vec2(-0.5 * first.size().x - 5.0, 5.0),
        Align2::RIGHT_TOP,
        "d Å",
        font.clone(),
        TEXT_MUTED,
    );
    painter.text(
        plot.left_top() + vec2(-6.0, -12.0),
        Align2::RIGHT_TOP,
        unit,
        font.clone(),
        TEXT_MUTED,
    );
    let line: Vec<Pos2> =
        values.iter().filter(|v| v.1.is_finite()).map(|&(d, v)| to_screen(d, v)).collect();
    painter.add(Shape::line(line, Stroke::new(1.5, ACCENT)));
    // The value under the cursor, and where it lies on the map.
    let hover = ui.ctx().pointer_hover_pos().filter(|p| plot.contains(*p));
    if let Some(p) = hover {
        let t = f64::from((p.x - plot.left()) / plot.width()).clamp(0.0, 1.0);
        let k = (t * (values.len() - 1) as f64).round() as usize;
        let (d, v) = values[k];
        let at = to_screen(d, v);
        painter.vline(at.x, plot.y_range(), Stroke::new(1.0, LINE_STRONG));
        painter.circle_filled(at, 3.0, MEASURE);
        let text = format!("{d:.3} Å   {} {unit}", level_text(f64::from(v)));
        painter.text(plot.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, text, font, TEXT);
        let on_map = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
        ui.painter_at(view.area).circle_filled(view.to_screen(on_map), 3.5, MEASURE);
    }
}

/// The profile as text: distance and value per line.
fn profile_text(samples: &SliceSamples, slice: &Slice, a: [f64; 2], b: [f64; 2]) -> String {
    let unit = samples.quantity.unit();
    let (pa, pb) = (samples.frame().point(a), samples.frame().point(b));
    let mut text = format!(
        "# profile on slice {} from ({:.4}, {:.4}, {:.4}) to ({:.4}, {:.4}, {:.4}) Å\n# distance (Å)\tvalue ({unit})\n",
        slice.plane.name(),
        pa.x,
        pa.y,
        pa.z,
        pb.x,
        pb.y,
        pb.z
    );
    for (d, v) in samples.profile(a, b, PROFILE_POINTS) {
        text.push_str(&format!("{d:.6}\t{v:.6e}\n"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_have_the_decimals_of_their_step() {
        let texts: Vec<String> = (0..6).map(|i| tick_text(f64::from(i) * 0.2, 0.2)).collect();
        assert_eq!(texts, ["0.0", "0.2", "0.4", "0.6", "0.8", "1.0"]);
        assert_eq!(tick_text(2.4000000000000004, 0.2), "2.4");
        assert_eq!(tick_text(15.0, 5.0), "15");
        assert_eq!(tick_text(0.15, 0.05), "0.15");
        assert_eq!(tick_text(-0.0, 0.5), "0.0");
    }

    #[test]
    fn steps_are_round() {
        assert_eq!(nice_step(10.0, 5.0), 2.0);
        assert_eq!(nice_step(7.8, 4.0), 2.0);
        assert_eq!(nice_step(0.03, 3.0), 0.01);
        assert_eq!(nice_step(100.0, 2.0), 50.0);
    }

    #[test]
    fn views_map_the_slice_to_the_screen_and_back() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0));
        let view = View { area, scale: 10.0, center: [5.0, 2.0] };
        assert_eq!(view.to_screen([5.0, 2.0]), area.center());
        // v runs up the screen.
        assert!(view.to_screen([5.0, 3.0]).y < area.center().y);
        let back = view.to_slice(view.to_screen([1.5, -0.5]));
        assert!((back[0] - 1.5).abs() < 1e-4 && (back[1] + 0.5).abs() < 1e-4);
    }
}
