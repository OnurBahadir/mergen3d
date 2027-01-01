//! Custom widgets of the Enstrüman look. Each one paints itself with the
//! palette in [`super::theme`] and reports accessibility info like the
//! built-in egui widgets.

use std::sync::Arc;

use egui::{
    Align2, AsIdSalt, Color32, CornerRadius, Galley, Painter, Rect, Response, Role, Sense, Stroke,
    StrokeKind, TextWrapMode, Ui, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};

use super::icons::{self, Icon};
use super::theme::{
    ACCENT, ACCENT_INK, ACCENT_TINT, CHROME, HOVER, LINE, LINE_SOFT, LINE_STRONG, RAISED, TEXT,
    TEXT_DISABLED, TEXT_MUTED, TEXT_STRONG, caps, mono,
};

/// Height of list rows (styles, objects, table rows).
pub const ROW_HEIGHT: f32 = 26.0;

/// Border of an unchecked square indicator.
const INDICATOR_BORDER: Color32 = Color32::from_rgb(74, 82, 92);

fn galley(ui: &Ui, text: impl Into<WidgetText>) -> Arc<Galley> {
    text.into().into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body)
}

/// Paints `galley` at `x`, vertically centered in `rect`; returns its right edge.
fn text_at(painter: &Painter, rect: Rect, x: f32, galley: Arc<Galley>, color: Color32) -> f32 {
    let size = galley.size();
    painter.galley_with_override_text_color(pos2(x, rect.center().y - size.y / 2.0), galley, color);
    x + size.x
}

/// Paints `galley` so that it ends at `right`, vertically centered in `rect`.
fn text_right(painter: &Painter, rect: Rect, right: f32, galley: Arc<Galley>, color: Color32) {
    let size = galley.size();
    let pos = pos2(right - size.x, rect.center().y - size.y / 2.0);
    painter.galley_with_override_text_color(pos, galley, color);
}

/// Small filled (on) or outlined (off) square used by radio rows and checks.
pub fn indicator(painter: &Painter, center: egui::Pos2, on: bool, enabled: bool) {
    let rect = Rect::from_center_size(center, Vec2::splat(10.0));
    if on {
        painter.rect_filled(rect, 0.0, if enabled { ACCENT } else { TEXT_DISABLED });
    } else {
        let border = if enabled { INDICATOR_BORDER } else { LINE_STRONG };
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);
    }
}

fn sense(enabled: bool) -> Sense {
    // Disabled controls still sense hover so they can explain themselves.
    if enabled { Sense::click() } else { Sense::hover() }
}

/// Full-width header of a panel section: `01  STYLE`, with an optional hint
/// on the right.
pub fn section_header(ui: &mut Ui, number: u8, title: &str, hint: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, CHROME);
    painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, LINE));
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE));
    let x = text_at(
        painter,
        rect,
        rect.left() + 12.0,
        galley(ui, caps(&format!("{number:02}"), 10.5, ACCENT)),
        ACCENT,
    );
    text_at(painter, rect, x + 8.0, galley(ui, caps(title, 10.5, TEXT)), TEXT);
    if let Some(hint) = hint {
        let hint = galley(ui, caps(hint, 9.5, TEXT_MUTED));
        text_right(painter, rect, rect.right() - 12.0, hint, TEXT_MUTED);
    }
}

/// A full-width radio row with a square indicator and a key hint on the right.
pub fn radio_row(ui: &mut Ui, selected: bool, label: &str, key: &str, enabled: bool) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT + 2.0), sense(enabled));
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hovered = enabled && response.hovered();
        if selected {
            painter.rect_filled(rect, 0.0, RAISED);
        } else if hovered {
            painter.rect_filled(rect, 0.0, HOVER);
        }
        let color = match (enabled, selected || hovered) {
            (false, _) => TEXT_DISABLED,
            (true, true) => TEXT_STRONG,
            (true, false) => TEXT,
        };
        indicator(painter, pos2(rect.left() + 17.0, rect.center().y), selected, enabled);
        text_at(painter, rect, rect.left() + 32.0, galley(ui, label), color);
        let key = galley(ui, egui::RichText::new(key).font(mono(10.0)));
        text_right(painter, rect, rect.right() - 12.0, key, TEXT_MUTED);
    }
    response
}

/// A checkbox with a square indicator.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str, enabled: bool) -> Response {
    let text = galley(ui, label);
    let size = vec2(19.0 + text.size().x, ROW_HEIGHT);
    let (rect, mut response) = ui.allocate_exact_size(size, sense(enabled));
    if enabled && response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, *value, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        indicator(painter, pos2(rect.left() + 5.0, rect.center().y), *value, enabled);
        let color = match (enabled, response.hovered()) {
            (false, _) => TEXT_DISABLED,
            (true, true) => TEXT_STRONG,
            (true, false) => TEXT,
        };
        text_at(painter, rect, rect.left() + 19.0, text, color);
    }
    response
}

/// One entry of a [`segmented`] control.
#[derive(Clone, Copy, Debug)]
pub struct Segment<'a> {
    pub label: &'a str,
    pub enabled: bool,
}

impl<'a> Segment<'a> {
    pub fn new(label: &'a str) -> Self {
        Self { label, enabled: true }
    }
}

/// A row of joined, bordered buttons. The selected one is filled with the
/// accent. Returns one response per segment; `min_width` widens short ones.
pub fn segmented(
    ui: &mut Ui,
    id_salt: impl AsIdSalt,
    segments: &[Segment<'_>],
    selected: Option<usize>,
    min_width: f32,
) -> Vec<Response> {
    let galleys: Vec<_> = segments
        .iter()
        .map(|s| galley(ui, egui::RichText::new(s.label).font(mono(11.0))))
        .collect();
    let widths: Vec<f32> = galleys.iter().map(|g| (g.size().x + 20.0).max(min_width)).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), 26.0), Sense::hover());
    let id = ui.make_persistent_id(id_salt);
    let mut responses = Vec::with_capacity(segments.len());
    let mut x = rect.left();
    for (i, ((segment, galley), width)) in segments.iter().zip(galleys).zip(widths).enumerate() {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        let response = ui.interact(cell, id.with(i), sense(segment.enabled));
        let on = selected == Some(i);
        response
            .widget_info(|| WidgetInfo::selected(Role::Button, segment.enabled, on, segment.label));
        let painter = ui.painter();
        let hovered = segment.enabled && response.hovered();
        if on {
            painter.rect_filled(cell, 0.0, ACCENT);
        } else if hovered {
            painter.rect_filled(cell, 0.0, HOVER);
        }
        let color = match (on, segment.enabled, hovered) {
            (true, _, _) => ACCENT_INK,
            (false, false, _) => TEXT_DISABLED,
            (false, true, true) => TEXT_STRONG,
            (false, true, false) => TEXT,
        };
        let pos = cell.center() - galley.size() / 2.0;
        painter.galley_with_override_text_color(pos, galley, color);
        if i > 0 {
            painter.vline(x, rect.y_range(), Stroke::new(1.0, LINE_STRONG));
        }
        x += width;
        responses.push(response);
    }
    let border = Stroke::new(1.0, LINE_STRONG);
    ui.painter().rect_stroke(rect, CornerRadius::same(2), border, StrokeKind::Inside);
    responses
}

/// A bordered integer field, `width` wide: drag sideways to change it, or
/// click and type. Arrow keys step it while it has focus.
pub fn count_field(
    ui: &mut Ui,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    width: f32,
) -> Response {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.override_font_id = Some(mono(11.5));
        style.spacing.interact_size = vec2(width, 26.0);
        ui.add(egui::DragValue::new(value).range(range).speed(0.12))
    })
    .inner
}

/// A bordered decimal field like [`count_field`], `width` wide, showing
/// `decimals` digits.
pub fn number_field<N: egui::emath::Numeric>(
    ui: &mut Ui,
    value: &mut N,
    range: std::ops::RangeInclusive<N>,
    speed: f64,
    decimals: usize,
    width: f32,
) -> Response {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.override_font_id = Some(mono(11.5));
        style.spacing.interact_size = vec2(width, 22.0);
        ui.add(egui::DragValue::new(value).range(range).speed(speed).fixed_decimals(decimals))
    })
    .inner
}

/// Accent-outlined command button with a caps label (RENDER, REBUILD).
pub fn outline_button(ui: &mut Ui, label: &str, enabled: bool, width: f32) -> Response {
    let text = galley(ui, caps(label, 10.5, ACCENT));
    let size = vec2((text.size().x + 24.0).max(width), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, sense(enabled));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if enabled && response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(2), ACCENT_TINT);
        }
        let color = if enabled { ACCENT } else { TEXT_DISABLED };
        let border = if enabled { ACCENT } else { LINE_STRONG };
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let pos = rect.center() - text.size() / 2.0;
        painter.galley_with_override_text_color(pos, text, color);
    }
    response
}

/// An accent-outlined button that stays tinted while `on` (RENDER).
pub fn outline_toggle(ui: &mut Ui, label: &str, on: bool, width: f32) -> Response {
    let text = galley(ui, caps(label, 10.5, if on { TEXT_STRONG } else { ACCENT }));
    let size = vec2((text.size().x + 24.0).max(width), 28.0);
    let (rect, response) = ui.allocate_exact_size(size, sense(true));
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if on {
            painter.rect_filled(rect, CornerRadius::same(2), ACCENT.gamma_multiply(0.35));
        } else if response.hovered() {
            painter.rect_filled(rect, CornerRadius::same(2), ACCENT_TINT);
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0, ACCENT),
            StrokeKind::Inside,
        );
        let pos = rect.center() - text.size() / 2.0;
        let color = if on { TEXT_STRONG } else { ACCENT };
        painter.galley_with_override_text_color(pos, text, color);
    }
    response
}

/// Underlined tabs inside a panel. Returns the index clicked this frame.
pub fn underline_tabs(
    ui: &mut Ui,
    id_salt: impl AsIdSalt,
    labels: &[&str],
    active: usize,
) -> Option<usize> {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().hline(row.x_range(), row.bottom() - 0.5, Stroke::new(1.0, LINE));
    let id = ui.make_persistent_id(id_salt);
    let mut clicked = None;
    let mut x = row.left() + 4.0;
    for (i, label) in labels.iter().enumerate() {
        let text = galley(ui, caps(label, 10.0, TEXT));
        let rect =
            Rect::from_min_size(pos2(x, row.top()), vec2(text.size().x + 24.0, row.height()));
        let response = ui.interact(rect, id.with(i), Sense::click());
        let on = i == active;
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, on, *label));
        let color = if on {
            TEXT_STRONG
        } else if response.hovered() {
            TEXT
        } else {
            TEXT_MUTED
        };
        let painter = ui.painter();
        painter.galley_with_override_text_color(rect.center() - text.size() / 2.0, text, color);
        if on {
            let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max);
            painter.rect_filled(bar, 0.0, ACCENT);
        }
        if response.clicked() {
            clicked = Some(i);
        }
        x = rect.right();
    }
    clicked
}

/// Square icon button for the tool strip: accent bar on the left when
/// selected, keyboard shortcut in the lower-right corner.
pub fn tool_button(ui: &mut Ui, icon: Icon, key: &str, selected: bool, enabled: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), sense(enabled));
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 0.0, ACCENT_TINT);
            let bar = Rect::from_min_max(rect.min, pos2(rect.left() + 2.0, rect.bottom()));
            painter.rect_filled(bar, 0.0, ACCENT);
        } else if enabled && response.hovered() {
            painter.rect_filled(rect, 0.0, HOVER);
        }
        let color = match (enabled, selected) {
            (false, _) => TEXT_DISABLED,
            (true, true) => ACCENT,
            (true, false) => TEXT,
        };
        let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
        icons::paint(painter, icon_rect, icon, Stroke::new(1.5, color));
        let key_color = if enabled { TEXT_MUTED } else { TEXT_DISABLED };
        painter.text(
            rect.right_bottom() + vec2(-4.0, -2.0),
            Align2::RIGHT_BOTTOM,
            key,
            mono(8.5),
            key_color,
        );
    }
    response
}

/// Width of `text` on one line.
pub fn width(ui: &Ui, text: impl Into<WidgetText>) -> f32 {
    galley(ui, text).size().x
}

/// A shortcut in a bordered box whose right edge is centered at `right`;
/// returns the x of its left edge.
pub fn keycap(ui: &Ui, right: egui::Pos2, keys: &str) -> f32 {
    let text = galley(ui, egui::RichText::new(keys).font(mono(9.5)));
    let size = vec2(text.size().x + 12.0, 18.0);
    let rect = Rect::from_min_size(pos2(right.x - size.x, right.y - size.y / 2.0), size);
    let painter = ui.painter();
    let stroke = Stroke::new(1.0, LINE_STRONG);
    painter.rect_stroke(rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
    let at = rect.center() - text.size() / 2.0;
    painter.galley_with_override_text_color(at, text, TEXT_MUTED);
    rect.left()
}

/// A 1 px vertical divider between toolbar groups.
pub fn divider(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, height), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, LINE));
}

/// One `KEY value` cell of the status bar, closed by a hairline on its right
/// (or left, for cells laid out right to left).
/// `text` as a status bar value at most `width` wide: cut short with an
/// ellipsis if it is wider (the font is monospaced).
pub fn shortened(ui: &Ui, text: &str, width: f32) -> String {
    let full = galley(ui, egui::RichText::new(text).font(mono(10.5)));
    let chars = text.chars().count();
    if full.size().x <= width || chars == 0 {
        return text.to_owned();
    }
    let per_char = full.size().x / chars as f32;
    let keep = ((width / per_char).floor() as usize).saturating_sub(1).max(8);
    let mut short: String = text.chars().take(keep).collect();
    short.push('…');
    short
}

pub fn status_cell(ui: &mut Ui, key: &str, value: &str, line_on_left: bool) {
    let key = (!key.is_empty()).then(|| galley(ui, caps(key, 9.5, TEXT_MUTED)));
    let value = galley(ui, egui::RichText::new(value).font(mono(10.5)));
    let key_width = key.as_ref().map_or(0.0, |k| k.size().x + 7.0);
    let width = 24.0 + key_width + value.size().x;
    let (rect, _) = ui.allocate_exact_size(vec2(width, ui.available_height()), Sense::hover());
    let painter = ui.painter();
    let mut x = rect.left() + 12.0;
    if let Some(key) = key {
        x = text_at(painter, rect, x, key, TEXT_MUTED) + 7.0;
    }
    text_at(painter, rect, x, value, TEXT);
    let line_x = if line_on_left { rect.left() + 0.5 } else { rect.right() - 0.5 };
    painter.vline(line_x, rect.y_range(), Stroke::new(1.0, LINE));
}

/// The MERGEN3D mark: a square with crosshair ticks and a center dot.
pub fn logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let stroke = Stroke::new(1.4, ACCENT);
    let inner = rect.shrink(size * 0.125);
    painter.rect_stroke(inner, 0.0, stroke, StrokeKind::Middle);
    let c = rect.center();
    let tick = size * 0.3;
    for (from, dir) in [
        (rect.center_top(), vec2(0.0, 1.0)),
        (rect.center_bottom(), vec2(0.0, -1.0)),
        (rect.left_center(), vec2(1.0, 0.0)),
        (rect.right_center(), vec2(-1.0, 0.0)),
    ] {
        painter.line_segment([from, from + dir * tick], stroke);
    }
    painter.circle_filled(c, size * 0.08, ACCENT);
}

/// A table row with a hairline under it; returns the row rect for painting cells.
pub fn table_row(ui: &mut Ui, height: f32, fill: Option<Color32>) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter();
    if let Some(fill) = fill {
        painter.rect_filled(rect, 0.0, fill);
    }
    painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE_SOFT));
    rect
}

/// Paints left-aligned text at `x` in a row rect.
pub fn cell(ui: &Ui, row: Rect, x: f32, text: impl Into<WidgetText>, color: Color32) -> f32 {
    text_at(ui.painter(), row, x, galley(ui, text), color)
}

/// Paints right-aligned text ending at `right` in a row rect.
pub fn cell_right(ui: &Ui, row: Rect, right: f32, text: impl Into<WidgetText>, color: Color32) {
    text_right(ui.painter(), row, right, galley(ui, text), color);
}
