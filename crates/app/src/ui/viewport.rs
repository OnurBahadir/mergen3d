//! The 3D view tab: shows the offscreen render, turns mouse input into camera
//! motion, clicks and selection boxes, and draws the instrument overlay (Å
//! rulers, axis compass, readouts, the card of the object under the cursor).

use egui::{
    Align2, Color32, Painter, PointerButton, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use glam::Vec3;
use mergen3d_render::{OrbitCamera, Projection};

use super::commands::Cmd;
use super::edit::{self, AXIS_COLORS};
use super::shortcuts::Keymap;
use super::theme::{
    ACCENT, BG, CHROME, LINE, LINE_STRONG, MEASURE, TEXT, TEXT_MUTED, TEXT_STRONG, mono,
};
use super::transform;
use super::{Action, EditTool, Tool, UiState, ViewClick};
use crate::scene::{AtomStyle, InfoCard, group_thousands};

const ORBIT_RADIANS_PER_POINT: f32 = 0.008;
const MAGNIFY_PER_POINT: f32 = 0.01;
const ZOOM_PER_SCROLL_POINT: f32 = 0.0015;
/// Points the lasso's cursor must move before it adds a corner.
const LASSO_STEP: f32 = 3.0;

/// Thickness of the rulers along the top and left edges.
const RULER: f32 = 18.0;

pub fn show(ui: &mut Ui, state: &mut UiState) {
    let mut outer = ui.available_rect_before_wrap();
    // The playback strip runs under the view while a trajectory is shown.
    if state.timeline.is_some() {
        let strip_top = outer.bottom() - super::timeline::STRIP_HEIGHT;
        let strip = Rect::from_min_max(pos2(outer.left(), strip_top), outer.max);
        outer.max.y = strip_top;
        super::timeline::strip(ui, strip, state);
    }
    let ruler = if state.show_rulers { RULER } else { 0.0 };
    let view = Rect::from_min_max(outer.min + vec2(ruler, ruler), outer.max);
    let ppp = ui.ctx().pixels_per_point();
    state.viewport_px = [
        (view.width() * ppp).round().max(1.0) as u32,
        (view.height() * ppp).round().max(1.0) as u32,
    ];

    let response = ui.allocate_rect(outer, Sense::click_and_drag());
    let painter = ui.painter_at(outer);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(state.viewport_texture, view, uv, Color32::WHITE);

    let to_pixels = |pos: egui::Pos2| {
        let p = (pos - view.min) * ppp;
        [p.x.max(0.0), p.y.max(0.0)]
    };
    let hover_pos = response.hover_pos().filter(|p| view.contains(*p));
    let dragging = response.dragged();
    state.pointer_px = hover_pos.filter(|_| !dragging).map(|p| to_pixels(p).map(|v| v as u32));
    let extend = ui.input(|i| i.modifiers.shift || i.modifiers.command);
    // The Add tool places atoms on the plane through the selection.
    let adding = state.edit.active && state.edit.tool == EditTool::Add;
    let projector = edit::Projector::new(&state.camera, view);
    let through = state.edit.center.unwrap_or(state.camera.target.as_dvec3());
    let click = |pos: egui::Pos2, double: bool| {
        let point = if adding { projector.on_plane(pos, through) } else { None };
        Action::Click(ViewClick { pixel: to_pixels(pos).map(|v| v as u32), double, extend, point })
    };
    // Edit mode's gizmo and transforms take the pointer first.
    let editing = edit::pointer(ui, &response, state, view, hover_pos);
    if let Some(pos) = response.interact_pointer_pos().filter(|p| view.contains(*p) && !editing) {
        if response.double_clicked() {
            state.actions.push(click(pos, true));
        } else if response.clicked() {
            state.actions.push(click(pos, false));
        }
    }
    let tool = state.mouse_tool();
    let picking = matches!(tool, Tool::Select | Tool::Hide) || tool.measures().is_some();
    if picking && hover_pos.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    // The select tool drags a box, or with Alt a lasso, instead of orbiting.
    let boxing = tool == Tool::Select && response.dragged_by(PointerButton::Primary) && !editing;
    let alt = ui.input(|i| i.modifiers.alt);
    if boxing && (alt || state.drag_lasso.is_some()) && state.drag_box.is_none() {
        let lasso = state.drag_lasso.get_or_insert_with(Vec::new);
        if lasso.is_empty()
            && let Some(start) = ui.input(|i| i.pointer.press_origin())
        {
            lasso.push(start);
        }
        if let Some(pos) = hover_pos
            && lasso.last().is_none_or(|last| last.distance(pos) >= LASSO_STEP)
        {
            lasso.push(pos);
        }
    } else if boxing {
        if let (Some(start), Some(end)) = (ui.input(|i| i.pointer.press_origin()), hover_pos) {
            state.drag_box = Some((start, end));
        }
    } else if let Some((a, b)) = state.drag_box.take() {
        let (lo, hi) = (to_pixels(a.min(b)), to_pixels(a.max(b)));
        state.actions.push(Action::BoxSelect { min: lo, max: hi, extend });
    } else if let Some(lasso) = state.drag_lasso.take()
        && lasso.len() >= 3
    {
        let points = lasso.into_iter().map(to_pixels).collect();
        state.actions.push(Action::LassoSelect { points, extend });
    }

    let drag = response.drag_delta();
    if drag != egui::Vec2::ZERO && !boxing && !editing {
        let primary = response.dragged_by(PointerButton::Primary);
        let pan = response.dragged_by(PointerButton::Secondary)
            || response.dragged_by(PointerButton::Middle)
            || (primary && tool == Tool::Translate);
        if pan {
            state.cancel_animation();
            state.camera.pan_pixels(drag.x, drag.y, view.height());
        } else if primary && tool == Tool::Magnify {
            state.cancel_animation();
            state.camera.zoom((drag.y * MAGNIFY_PER_POINT).exp());
        } else if primary {
            state.cancel_animation();
            state.camera.orbit(-drag.x * ORBIT_RADIANS_PER_POINT, drag.y * ORBIT_RADIANS_PER_POINT);
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            state.cancel_animation();
            state.camera.zoom((-scroll * ZOOM_PER_SCROLL_POINT).exp());
        }
    }

    if state.show_rulers {
        draw_rulers(&painter, outer, view, &state.camera);
    }
    if state.info.blank {
        draw_start_hint(&painter, view, &state.keymap);
    }
    draw_readouts(&painter, view, state);
    draw_compass(&painter, view, &state.camera, &state.axes);
    edit::draw(&painter, ui, state, view);
    transform::draw(&painter, state, view);
    if let Some((a, b)) = state.drag_box {
        let rect = Rect::from_two_pos(a, b).intersect(view);
        painter.rect_filled(rect, 0.0, ACCENT.gamma_multiply(0.08));
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    }
    if let Some(lasso) = &state.drag_lasso
        && lasso.len() >= 2
    {
        painter.add(egui::Shape::line(lasso.clone(), Stroke::new(1.0, ACCENT)));
        let closing = [*lasso.last().expect("two points"), lasso[0]];
        painter.add(egui::Shape::dashed_line(
            &closing,
            Stroke::new(1.0, ACCENT.gamma_multiply(0.6)),
            4.0,
            4.0,
        ));
    }
    if let (Some(card), Some(pos)) = (&state.hover, hover_pos)
        && state.edit.adsorb.hovered.is_none()
        && state.drag_box.is_none()
        && state.drag_lasso.is_none()
        && !dragging
    {
        draw_card(&painter, view, pos, card);
    }

    edit::panel(ui, state, view);

    let notice = if state.drop_hover { Some("DROP TO OPEN") } else { state.busy.as_deref() };
    if let Some(text) = notice {
        draw_notice(ui, &painter, view, text);
    }
}

/// A framed caption in the middle of the view (drop target, file in progress).
fn draw_notice(ui: &Ui, painter: &Painter, view: Rect, text: &str) {
    let galley = painter.layout_no_wrap(text.to_uppercase(), mono(11.0), ACCENT);
    let size = galley.size() + vec2(40.0, 24.0);
    let frame = Rect::from_center_size(view.center(), size);
    painter.rect_filled(frame, 0.0, BG.gamma_multiply(0.92));
    painter.rect_stroke(frame, 0.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    painter.galley(frame.center() - galley.size() / 2.0, galley, ACCENT);
    ui.ctx().request_repaint();
}

/// Ruler spacing for a scale: the minor tick step in Å and how many minor
/// ticks make a labelled major tick. Steps follow 1-2-5 so labels stay round.
fn ruler_step(points_per_angstrom: f32) -> (f32, i64) {
    const MIN_MINOR: f32 = 6.0;
    const MIN_MAJOR: f32 = 56.0;
    for exponent in -3..=6 {
        // `powi` keeps whole decades exact; repeated multiplication drifts.
        let decade = 10_f32.powi(exponent);
        for (mantissa, every) in [(1.0, 5), (2.0, 5), (5.0, 2)] {
            let step = decade * mantissa;
            let minor = step * points_per_angstrom;
            if minor >= MIN_MINOR && minor * every as f32 >= MIN_MAJOR {
                return (step, every);
            }
        }
    }
    (1e7, 5)
}

fn tick_label(value: f32, major_step: f32) -> String {
    if value.abs() < major_step * 1e-3 {
        return "0".into();
    }
    // The epsilon keeps a step a hair under 1, 10, … from gaining a decimal.
    let decimals = (-(major_step.log10() + 1e-4).floor()).max(0.0) as usize;
    format!("{value:.decimals$}")
}

/// Å rulers measured in the plane of the orbit target, which sits at the
/// center of the view; zero is that center.
fn draw_rulers(painter: &Painter, outer: Rect, view: Rect, camera: &OrbitCamera) {
    let top = Rect::from_min_max(pos2(view.left(), outer.top()), pos2(outer.right(), view.top()));
    let left =
        Rect::from_min_max(pos2(outer.left(), view.top()), pos2(view.left(), outer.bottom()));
    let corner = Rect::from_min_max(outer.min, view.min);
    for band in [top, left, corner] {
        painter.rect_filled(band, 0.0, CHROME);
    }
    painter.hline(outer.x_range(), view.top() - 0.5, Stroke::new(1.0, LINE));
    painter.vline(view.left() - 0.5, outer.y_range(), Stroke::new(1.0, LINE));
    painter.text(corner.center(), Align2::CENTER_CENTER, "Å", mono(9.5), ACCENT);

    let scale = 0.5 * view.height() / camera.view_half_height().max(1e-6);
    let (step, every) = ruler_step(scale);
    let major_step = step * every as f32;
    let spacing = step * scale;
    let center = view.center();
    let minor = Stroke::new(1.0, LINE_STRONG);
    let major = Stroke::new(1.0, Color32::from_rgb(84, 92, 102));

    let first = ((top.left() - center.x) / spacing).ceil() as i64;
    let last = ((top.right() - center.x) / spacing).floor() as i64;
    for k in first..=last {
        let x = center.x + k as f32 * spacing;
        let is_major = k % every == 0;
        let length = if is_major { 9.0 } else { 4.0 };
        painter.vline(
            x,
            (top.bottom() - length)..=top.bottom(),
            if is_major { major } else { minor },
        );
        if is_major {
            let label = tick_label(k as f32 * step, major_step);
            painter.text(
                pos2(x + 3.0, top.top() + 1.0),
                Align2::LEFT_TOP,
                label,
                mono(9.0),
                TEXT_MUTED,
            );
        }
    }

    // Up is positive, as in a plot.
    let first = ((left.top() - center.y) / spacing).ceil() as i64;
    let last = ((left.bottom() - center.y) / spacing).floor() as i64;
    for k in first..=last {
        let y = center.y + k as f32 * spacing;
        let is_major = k % every == 0;
        let length = if is_major { 9.0 } else { 4.0 };
        painter.hline(
            (left.right() - length)..=left.right(),
            y,
            if is_major { major } else { minor },
        );
        if is_major {
            let label = tick_label(-k as f32 * step, major_step);
            painter.text(
                pos2(left.left() + 1.0, y + 2.0),
                Align2::LEFT_TOP,
                label,
                mono(8.0),
                TEXT_MUTED,
            );
        }
    }
}

/// The empty start's note in the middle of the view: how to begin.
fn draw_start_hint(painter: &Painter, view: Rect, keymap: &Keymap) {
    let center = view.center();
    let title = egui::FontId::proportional(15.0);
    painter.text(center - vec2(0.0, 12.0), Align2::CENTER_CENTER, "No structure open", title, TEXT);
    let does = [(Cmd::Open, "opens a file"), (Cmd::NewStructure, "makes a new structure")];
    let hints: Vec<String> = does
        .into_iter()
        .map(|(command, does)| (keymap.text(command), does))
        .filter(|(keys, _)| !keys.is_empty())
        .map(|(keys, does)| format!("{keys} {does}"))
        .collect();
    let hint = if hints.is_empty() {
        "Drop a file here, or open one from the File menu".to_owned()
    } else {
        hints.join("  ·  ")
    };
    painter.text(center + vec2(0.0, 12.0), Align2::CENTER_CENTER, hint, mono(11.0), TEXT_MUTED);
}

/// Text readouts in the corners of the view.
fn draw_readouts(painter: &Painter, view: Rect, state: &UiState) {
    let projection = match state.camera.projection {
        Projection::Perspective => "Perspective",
        Projection::Orthographic => "Orthographic",
    };
    let style = match state.style {
        AtomStyle::BallAndStick => "Ball & stick",
        AtomStyle::SpaceFilling => "Space filling",
        AtomStyle::Wireframe => "Wireframe",
        AtomStyle::Stick => "Stick",
        AtomStyle::Polyhedral => "Polyhedral",
    };
    let lighting = state.lighting.label();
    let origin = view.left_top() + vec2(14.0, 12.0);
    let mode = format!("{projection}  ·  {style}  ·  {lighting}").to_uppercase();
    painter.text(origin, Align2::LEFT_TOP, mode, mono(10.0), TEXT_MUTED);
    let info = &state.info;
    let title = painter.text(
        origin + vec2(0.0, 17.0),
        Align2::LEFT_TOP,
        info.name.as_str(),
        egui::FontId::proportional(15.0),
        TEXT_STRONG,
    );
    let subtitle = match &info.space_group {
        Some(group) => format!("{group} · {}", info.meta),
        None => info.meta.clone(),
    };
    painter.text(
        pos2(title.right() + 8.0, title.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        subtitle,
        mono(10.5),
        TEXT_MUTED,
    );

    let bottom_left =
        format!("{}   ATOMS {}", info.cell_readout, group_thousands(state.status.atoms));
    let facts = painter.text(
        view.left_bottom() + vec2(14.0, -10.0),
        Align2::LEFT_BOTTOM,
        bottom_left,
        mono(10.0),
        TEXT_MUTED,
    );
    // The measurement under way, else the last one made.
    let (measure, color) = match (state.tool.measures(), state.measurements.last()) {
        (Some(kind), _) if !state.picks.is_empty() => (
            format!("{} {}/{}", kind.name().to_uppercase(), state.picks.len(), kind.atoms()),
            MEASURE,
        ),
        (_, Some(last)) => {
            (format!("{} {}", last.kind.name().to_uppercase(), last.text()), MEASURE)
        }
        (_, None) => ("MEASURE —".to_owned(), MEASURE.gamma_multiply(0.6)),
    };
    painter.text(
        pos2(facts.right() + 18.0, facts.bottom()),
        Align2::LEFT_BOTTOM,
        measure,
        mono(10.0),
        color,
    );
    let camera = &state.camera;
    let bottom_right = format!(
        "YAW {:.1}°   PITCH {:.1}°   DIST {:.1} Å",
        camera.yaw.to_degrees(),
        camera.pitch.to_degrees(),
        camera.distance
    );
    painter.text(
        view.right_bottom() + vec2(-12.0, -10.0),
        Align2::RIGHT_BOTTOM,
        bottom_right,
        mono(10.0),
        TEXT_MUTED,
    );
}

/// The card next to the cursor: what lies under it.
fn draw_card(painter: &Painter, view: Rect, pointer: egui::Pos2, card: &InfoCard) {
    let pad = vec2(10.0, 7.0);
    let title =
        painter.layout_no_wrap(card.title.clone(), egui::FontId::proportional(13.0), TEXT_STRONG);
    let lines: Vec<_> =
        card.lines.iter().map(|l| painter.layout_no_wrap(l.clone(), mono(10.5), TEXT)).collect();
    let line_height = 15.0;
    let width = lines.iter().map(|g| g.size().x).fold(title.size().x, f32::max);
    let height = title.size().y + 4.0 + line_height * lines.len() as f32;
    let size = vec2(width, height) + 2.0 * pad;
    // Below right of the cursor, flipped where the view ends.
    let mut min = pointer + vec2(18.0, 18.0);
    if min.x + size.x > view.right() - 4.0 {
        min.x = pointer.x - 12.0 - size.x;
    }
    if min.y + size.y > view.bottom() - 4.0 {
        min.y = pointer.y - 12.0 - size.y;
    }
    let frame = Rect::from_min_size(min, size);
    painter.rect_filled(frame, 0.0, BG.gamma_multiply(0.94));
    painter.rect_stroke(frame, 0.0, Stroke::new(1.0, LINE_STRONG), StrokeKind::Inside);
    let bar = Rect::from_min_size(frame.min, vec2(2.0, size.y));
    painter.rect_filled(bar, 0.0, ACCENT);
    let mut at = frame.min + pad;
    let title_height = title.size().y;
    painter.galley(at, title, TEXT_STRONG);
    at.y += title_height + 4.0;
    for line in lines {
        painter.galley(at, line, TEXT);
        at.y += line_height;
    }
}

/// Axis gizmo (a/b/c along the cell vectors, or x/y/z) in a framed square
/// at the top right, drawn back to front.
fn draw_compass(
    painter: &Painter,
    view: Rect,
    camera: &OrbitCamera,
    axes: &[(Vec3, &'static str); 3],
) {
    let size = 88.0;
    let frame = Rect::from_min_size(view.right_top() + vec2(-12.0 - size, 12.0), vec2(size, size));
    painter.rect_filled(frame, 0.0, CHROME.gamma_multiply(0.85));
    painter.rect_stroke(frame, 0.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    painter.text(
        frame.left_top() + vec2(6.0, 4.0),
        Align2::LEFT_TOP,
        "AXES",
        mono(8.0),
        TEXT_MUTED,
    );

    let (right, up, forward) = camera.basis();
    let origin = frame.center() + vec2(0.0, 4.0);
    let length = 28.0;
    let mut axes = [
        (axes[0].0, axes[0].1, AXIS_COLORS[0]),
        (axes[1].0, axes[1].1, AXIS_COLORS[1]),
        (axes[2].0, axes[2].1, AXIS_COLORS[2]),
    ];
    // Axes pointing away from the viewer first, so nearer ones paint on top.
    axes.sort_by(|a, b| b.0.dot(forward).total_cmp(&a.0.dot(forward)));
    painter.circle_filled(origin, 2.0, TEXT_MUTED);
    for (axis, label, color) in axes {
        let tip = origin + vec2(axis.dot(right), -axis.dot(up)) * length;
        painter.line_segment([origin, tip], Stroke::new(1.5, color));
        let label_pos = origin + (tip - origin) * 1.32;
        painter.text(label_pos, Align2::CENTER_CENTER, label, mono(11.0), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruler_steps_stay_readable_at_every_zoom() {
        for points_per_angstrom in [0.001, 0.05, 0.7, 3.0, 23.0, 180.0, 4000.0] {
            let (step, every) = ruler_step(points_per_angstrom);
            assert!(step * points_per_angstrom >= 6.0, "{points_per_angstrom}");
            assert!(step * every as f32 * points_per_angstrom >= 56.0, "{points_per_angstrom}");
            // The next smaller 1-2-5 step would break one of the limits.
            assert!(
                step * points_per_angstrom < 6.0 * 5.0
                    || step * every as f32 * points_per_angstrom < 56.0 * 5.0
            );
        }
    }

    #[test]
    fn major_ticks_land_on_round_values() {
        let (step, every) = ruler_step(23.0);
        assert_eq!((step, every), (1.0, 5));
        assert_eq!(tick_label(5.0, 5.0), "5");
        assert_eq!(tick_label(-10.0, 5.0), "-10");
        assert_eq!(tick_label(0.0, 5.0), "0");
        assert_eq!(tick_label(0.5, 0.5), "0.5");
    }
}
