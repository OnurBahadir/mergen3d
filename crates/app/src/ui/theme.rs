//! The "Enstrüman" look: graphite surfaces, 1 px hairlines, nearly square
//! corners, cyan accent and monospace captions. Every color of the UI comes
//! from the palette below.

use egui::style::ScrollStyle;
use egui::{Color32, CornerRadius, FontId, Margin, RichText, Shadow, Stroke, Visuals, vec2};

/// Window background behind everything.
pub const BG: Color32 = Color32::from_rgb(11, 13, 15);
/// Menu bar, toolbar, tool strip, status bar and section headers.
pub const CHROME: Color32 = Color32::from_rgb(15, 18, 21);
/// Docked panel bodies.
pub const PANEL: Color32 = Color32::from_rgb(18, 21, 25);
/// Selected rows.
pub const RAISED: Color32 = Color32::from_rgb(23, 27, 32);
/// Hovered controls.
pub const HOVER: Color32 = Color32::from_rgb(26, 30, 36);
/// Hairlines between regions.
pub const LINE: Color32 = Color32::from_rgb(34, 39, 46);
/// Hairlines between table rows.
pub const LINE_SOFT: Color32 = Color32::from_rgb(26, 30, 35);
/// Borders of segmented controls and buttons.
pub const LINE_STRONG: Color32 = Color32::from_rgb(42, 48, 56);

pub const TEXT: Color32 = Color32::from_rgb(200, 205, 212);
pub const TEXT_STRONG: Color32 = Color32::from_rgb(232, 236, 240);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(138, 146, 156);
/// Text of disabled controls.
pub const TEXT_DISABLED: Color32 = Color32::from_rgb(88, 96, 106);

pub const ACCENT: Color32 = Color32::from_rgb(63, 208, 201);
/// Text drawn on an accent fill.
pub const ACCENT_INK: Color32 = Color32::from_rgb(4, 32, 30);
/// Accent at low opacity, for selected backgrounds.
pub const ACCENT_TINT: Color32 = Color32::from_rgba_premultiplied(8, 27, 26, 31);
/// Measurements (distances, angles) in the 3D view.
pub const MEASURE: Color32 = Color32::from_rgb(255, 159, 69);
pub const WARN: Color32 = Color32::from_rgb(232, 176, 75);
pub const ERROR: Color32 = Color32::from_rgb(240, 96, 84);
/// Close button square under the pointer, and while it is pressed.
pub const CLOSE_HOVER: Color32 = Color32::from_rgb(196, 54, 46);
pub const CLOSE_PRESSED: Color32 = Color32::from_rgb(150, 40, 34);

/// Default 3D background (sRGB): a shade darker than the panels.
pub const VIEWPORT_BG: [u8; 3] = [8, 9, 11];

/// Height of the dock tab bars.
pub const TAB_BAR_HEIGHT: f32 = 30.0;

/// Corner radius of buttons and frames: square, softened by one pixel.
const RADIUS: u8 = 2;

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

/// Monospace caps label with tracking, as used for captions and headers.
pub fn caps(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text.to_uppercase())
        .font(mono(size))
        .color(color)
        .extra_letter_spacing(size * 0.12)
}

/// Installs the theme on the dark egui style.
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        style.visuals = visuals();
        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(6.0, 4.0);
        spacing.button_padding = vec2(8.0, 3.0);
        spacing.menu_margin = Margin::same(4);
        spacing.window_margin = Margin::same(10);
        spacing.interact_size.y = 22.0;
        spacing.scroll = ScrollStyle::thin();
    });
}

fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    let radius = CornerRadius::same(RADIUS);
    let widget = |bg: Color32, border: Color32, fg: Color32| egui::style::WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: Stroke::new(1.0, border),
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, fg),
        expansion: 0.0,
    };
    v.widgets.noninteractive = widget(PANEL, LINE, TEXT);
    v.widgets.inactive = widget(Color32::from_rgb(21, 25, 30), LINE_STRONG, TEXT);
    v.widgets.hovered = widget(HOVER, Color32::from_rgb(60, 68, 78), TEXT_STRONG);
    v.widgets.active = widget(Color32::from_rgb(30, 36, 43), ACCENT, TEXT_STRONG);
    v.widgets.open = widget(HOVER, LINE_STRONG, TEXT_STRONG);

    v.selection.bg_fill = Color32::from_rgba_unmultiplied(63, 208, 201, 60);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.weak_text_color = Some(TEXT_MUTED);
    v.warn_fg_color = WARN;
    v.error_fg_color = ERROR;

    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.faint_bg_color = RAISED;
    v.extreme_bg_color = BG;
    v.window_stroke = Stroke::new(1.0, LINE_STRONG);
    v.window_corner_radius = radius;
    v.menu_corner_radius = radius;
    let shadow =
        Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(140) };
    v.window_shadow = shadow;
    v.popup_shadow = shadow;
    v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.5 };
    v
}

/// Dock tabs as underline tabs: flat bar, hairline below, and an accent bar
/// under the active tab (painted by the tab viewer, see `underline_active_tab`).
pub fn dock_style(style: &egui::Style) -> egui_dock::Style {
    let mut dock = egui_dock::Style::from_egui(style);
    dock.main_surface_border_stroke = Stroke::NONE;

    dock.tab_bar.bg_fill = CHROME;
    dock.tab_bar.height = TAB_BAR_HEIGHT;
    dock.tab_bar.corner_radius = CornerRadius::ZERO;
    dock.tab_bar.hline_color = LINE;

    let tab = |bg: Color32, text: Color32| egui_dock::TabInteractionStyle {
        outline_color: Color32::TRANSPARENT,
        corner_radius: CornerRadius::ZERO,
        bg_fill: bg,
        text_color: text,
    };
    dock.tab.active = tab(CHROME, TEXT_STRONG);
    dock.tab.active_with_kb_focus = tab(CHROME, TEXT_STRONG);
    dock.tab.focused = tab(CHROME, TEXT_STRONG);
    dock.tab.focused_with_kb_focus = tab(CHROME, TEXT_STRONG);
    dock.tab.inactive = tab(CHROME, TEXT_MUTED);
    dock.tab.inactive_with_kb_focus = tab(CHROME, TEXT);
    dock.tab.hovered = tab(HOVER, TEXT);
    dock.tab.hline_below_active_tab_name = true;
    dock.tab.minimum_width = Some(72.0);
    dock.tab.tab_body.inner_margin = Margin::ZERO;
    dock.tab.tab_body.stroke = Stroke::NONE;
    dock.tab.tab_body.corner_radius = CornerRadius::ZERO;
    dock.tab.tab_body.bg_fill = PANEL;

    dock.separator.width = 1.0;
    dock.separator.extra_interact_width = 4.0;
    dock.separator.color_idle = LINE;
    dock.separator.color_hovered = Color32::from_rgb(70, 140, 136);
    dock.separator.color_dragged = ACCENT;

    dock.overlay.selection_color = Color32::from_rgba_unmultiplied(63, 208, 201, 48);
    dock.overlay.button_color = TEXT_MUTED;
    dock.overlay.button_border_stroke = Stroke::new(1.0, LINE_STRONG);
    dock
}

/// Draws the accent bar under a dock tab button.
pub fn underline_active_tab(response: &egui::Response) {
    let rect = response.rect;
    let bar = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 2.0), rect.max);
    response.ctx.layer_painter(response.layer_id).rect_filled(bar, 0.0, ACCENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative luminance per WCAG 2.
    fn luminance(c: Color32) -> f32 {
        let channel = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (hi, lo) = {
            let (la, lb) = (luminance(a), luminance(b));
            if la > lb { (la, lb) } else { (lb, la) }
        };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn text_stays_readable_on_every_surface() {
        for surface in [BG, CHROME, PANEL, RAISED, HOVER] {
            for text in [TEXT, TEXT_STRONG, TEXT_MUTED, ACCENT] {
                assert!(contrast(text, surface) >= 4.5, "{text:?} on {surface:?}");
            }
        }
        assert!(contrast(ACCENT_INK, ACCENT) >= 4.5);
    }

    #[test]
    fn the_lit_close_button_stands_out() {
        for fill in [CLOSE_HOVER, CLOSE_PRESSED] {
            assert!(contrast(TEXT_STRONG, fill) >= 4.5, "X on {fill:?}");
            assert!(contrast(fill, PANEL) >= 2.0, "{fill:?} on the window");
        }
    }
}
