//! Close buttons. egui draws the window X as two bare strokes; here it lights
//! up under the pointer (a red square behind a white X), and the floating dock
//! windows, which have no title bar, get the same button.

use egui::{
    Context, CornerRadius, Id, InnerResponse, LayerId, Order, Painter, Rect, Response, Sense,
    Stroke, Ui, UiBuilder, Vec2, vec2,
};
use egui_dock::{DockState, NodeIndex, Surface, SurfaceIndex, Tree};

use super::Tab;
use super::theme::{CLOSE_HOVER, CLOSE_PRESSED, TAB_BAR_HEIGHT, TEXT_MUTED, TEXT_STRONG};

/// How far the red square reaches past the X.
const PAD: f32 = 3.0;

/// `egui::Window::show`, with the close button lit up under the pointer.
pub(super) trait ShowWindow {
    fn show_closable<R>(
        self,
        ctx: &Context,
        add_contents: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<Option<R>>>;
}

impl ShowWindow for egui::Window<'_> {
    fn show_closable<R>(
        self,
        ctx: &Context,
        add_contents: impl FnOnce(&mut Ui) -> R,
    ) -> Option<InnerResponse<Option<R>>> {
        let shown = self.show(ctx, add_contents);
        if let Some(window) = &shown
            && let Some(button) =
                window_close_button(ctx, window.response.layer_id, window.response.rect)
            && button.hovered()
        {
            paint(&ctx.layer_painter(button.layer_id), button.rect, look(&button));
        }
        shown
    }
}

/// The close button egui put in a window's title bar: the icon-sized click
/// target in its top right corner.
fn window_close_button(ctx: &Context, layer: LayerId, window: Rect) -> Option<Response> {
    let spacing = ctx.global_style().spacing.clone();
    let icon = spacing.icon_width;
    let reach =
        2.0 * (icon + f32::from(spacing.window_margin.right.max(spacing.window_margin.top)));
    let corner = Rect::from_min_max(
        window.right_top() - vec2(reach, 0.0),
        window.right_top() + vec2(0.0, reach),
    );
    let id = ctx.viewport(|viewport| {
        viewport
            .this_pass
            .widgets
            .get_layer(layer)
            .filter(|widget| {
                widget.sense.senses_click()
                    && corner.contains_rect(widget.rect)
                    && (widget.rect.size() - Vec2::splat(icon)).abs().max_elem() < 0.5
            })
            .last()
            .map(|widget| widget.id)
    })?;
    ctx.read_response(id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Idle,
    Hovered,
    Pressed,
}

fn look(response: &Response) -> Look {
    if response.is_pointer_button_down_on() {
        Look::Pressed
    } else if response.hovered() {
        Look::Hovered
    } else {
        Look::Idle
    }
}

/// Paints a close button in an icon-sized rect: a bare X, on a red square
/// while the pointer is over it.
fn paint(painter: &Painter, rect: Rect, look: Look) {
    let fill = match look {
        Look::Idle => None,
        Look::Hovered => Some(CLOSE_HOVER),
        Look::Pressed => Some(CLOSE_PRESSED),
    };
    let stroke = match fill {
        Some(fill) => {
            painter.rect_filled(rect.expand(PAD), CornerRadius::same(2), fill);
            Stroke::new(1.5, TEXT_STRONG)
        }
        None => Stroke::new(1.0, TEXT_MUTED),
    };
    let cross = rect.shrink(2.5);
    painter.line_segment([cross.left_top(), cross.right_bottom()], stroke);
    painter.line_segment([cross.right_top(), cross.left_bottom()], stroke);
}

/// A close button in an icon-sized rect, lit up like the window ones; the
/// click target reaches over the red square.
pub(super) fn button(ui: &Ui, rect: Rect, id: Id) -> Response {
    let response = ui.interact(rect.expand(PAD), id, Sense::click());
    paint(ui.painter(), rect, look(&response));
    response
}

/// Floating dock windows (tabs dragged out of the main window) have no title
/// bar, so their close button sits at the right end of the top tab bar; it
/// puts the tabs back in the main window.
pub(super) fn floating_windows(ctx: &Context, dock: &mut DockState<Tab>) {
    let icon = ctx.global_style().spacing.icon_width;
    let mut closed = Vec::new();
    for (surface, tree) in dock.iter_surfaces_indexed().filter_map(|(index, surface)| match surface
    {
        Surface::Window(tree, _) => Some((index, tree)),
        Surface::Main(_) | Surface::Empty => None,
    }) {
        let Some(bar) = top_right_tab_bar(tree) else { continue };
        let layer = window_layer(surface);
        if ctx.memory(|memory| memory.area_rect(layer.id)).is_none() {
            continue;
        }
        let rect = Rect::from_center_size(
            bar.right_center() - vec2(bar.height() / 2.0, 0.0),
            Vec2::splat(icon),
        );
        let id = Id::unique(("dock_window_close", surface));
        let ui =
            Ui::new(ctx.clone(), id, UiBuilder::new().layer_id(layer).max_rect(rect.expand(PAD)));
        if button(&ui, rect, id.with("button")).on_hover_text("Back to the main window").clicked() {
            closed.push(surface);
        }
    }
    for surface in closed {
        redock(dock, surface);
    }
}

/// The layer of a floating dock window: egui_dock names the window after its
/// surface (`show_window_surface`), and windows live in the middle order.
fn window_layer(surface: SurfaceIndex) -> LayerId {
    LayerId::new(Order::Middle, Id::unique(format!("window {surface:?}")))
}

/// Where a floating dock window lies, as `WindowState` takes its place and
/// size (which egui_dock itself does not tell).
pub(super) fn floating_place(ctx: &Context, surface: SurfaceIndex) -> Option<Rect> {
    let place = ctx.memory(|memory| memory.area_rect(window_layer(surface).id))?;
    (place.is_finite() && place.is_positive()).then_some(place)
}

/// The tab bar in the top right corner of a floating window.
fn top_right_tab_bar(tree: &Tree<Tab>) -> Option<Rect> {
    let leaf = tree
        .iter()
        .filter_map(|node| node.get_leaf())
        .map(|leaf| leaf.rect)
        .filter(|rect| rect.is_positive() && rect.is_finite())
        .min_by(|a, b| {
            (a.top(), -a.right())
                .partial_cmp(&(b.top(), -b.right()))
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
    Some(Rect::from_min_size(leaf.min, vec2(leaf.width(), TAB_BAR_HEIGHT)))
}

/// Where a tab sits in the default layout, in the order the parts are rebuilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Viewport,
    Objects,
    Bottom,
}

fn part(tab: Tab) -> Part {
    match tab {
        Tab::Viewport => Part::Viewport,
        Tab::Objects => Part::Objects,
        Tab::Output
        | Tab::Atoms
        | Tab::Summary
        | Tab::Symmetry
        | Tab::Log
        | Tab::Map
        | Tab::Diffraction
        | Tab::Analysis
        | Tab::Modes
        | Tab::Calculation => Part::Bottom,
    }
}

/// Moves the tabs of a floating window back into the main window, each next to
/// the tabs it opens with. A part that is gone from the main window (all its
/// tabs dragged out) is split off again where the default layout has it.
fn redock(dock: &mut DockState<Tab>, surface: SurfaceIndex) {
    let Some(Surface::Window(tree, _)) = dock.remove_surface(surface) else { return };
    dock_tabs(dock, tree.iter().filter_map(|node| node.tabs()).flatten().copied().collect());
}

/// Puts tabs the main window lacks where they start (see [`redock`]).
pub(super) fn dock_tabs(dock: &mut DockState<Tab>, mut tabs: Vec<Tab>) {
    tabs.sort_by_key(|tab| part(*tab));
    let main = dock.main_surface_mut();
    for tab in tabs {
        if let Some(node) = leaf_of(main, part(tab)) {
            main[node].append_tab(tab);
        } else if !main.iter().any(|node| node.is_leaf()) {
            main.push_to_first_leaf(tab);
        } else {
            match (part(tab), leaf_of(main, Part::Objects), leaf_of(main, Part::Viewport)) {
                (Part::Viewport, Some(objects), _) => {
                    main.split_right(objects, 0.21, vec![tab]);
                }
                (Part::Viewport, None, _) => {
                    main.split_above(NodeIndex::root(), 0.72, vec![tab]);
                }
                (Part::Objects, _, Some(viewport)) => {
                    main.split_left(viewport, 0.21, vec![tab]);
                }
                (Part::Objects, _, None) => main.push_to_first_leaf(tab),
                (Part::Bottom, _, _) => {
                    main.split_below(NodeIndex::root(), 0.72, vec![tab]);
                }
            }
        }
    }
}

/// The main window leaf that holds tabs of a part.
fn leaf_of(main: &Tree<Tab>, wanted: Part) -> Option<NodeIndex> {
    main.iter()
        .position(|node| {
            node.tabs().is_some_and(|tabs| tabs.iter().any(|tab| part(*tab) == wanted))
        })
        .map(NodeIndex)
}

#[cfg(test)]
mod tests {
    use egui::{Event, PointerButton, RawInput, pos2};

    use super::*;
    use crate::ui::{default_dock, layout};

    const BOTTOM: [Tab; 10] = [
        Tab::Output,
        Tab::Atoms,
        Tab::Summary,
        Tab::Symmetry,
        Tab::Map,
        Tab::Diffraction,
        Tab::Analysis,
        Tab::Modes,
        Tab::Calculation,
        Tab::Log,
    ];

    fn main_leaves(dock: &DockState<Tab>) -> Vec<Vec<Tab>> {
        dock.main_surface().iter().filter_map(|node| node.tabs()).map(<[Tab]>::to_vec).collect()
    }

    fn floating(dock: &mut DockState<Tab>, tabs: &[Tab]) -> SurfaceIndex {
        dock.retain_tabs(|tab| !tabs.contains(tab));
        dock.add_window(tabs.to_vec())
    }

    #[test]
    fn closing_a_floating_window_puts_its_tabs_back() {
        let mut dock = default_dock();
        let surface = floating(&mut dock, &[Tab::Diffraction, Tab::Map]);
        redock(&mut dock, surface);
        assert_eq!(dock.iter_surfaces().filter(|s| matches!(s, Surface::Window(..))).count(), 0);
        let leaves = main_leaves(&dock);
        let bottom = leaves.iter().find(|tabs| tabs.contains(&Tab::Output)).unwrap();
        assert!(bottom.contains(&Tab::Diffraction) && bottom.contains(&Tab::Map));
        assert_eq!(leaves.len(), 3);
    }

    #[test]
    fn lost_parts_are_split_off_again() {
        let mut dock = default_dock();
        let mut all = vec![Tab::Objects, Tab::Viewport];
        all.extend(BOTTOM);
        let surface = floating(&mut dock, &all);
        redock(&mut dock, surface);
        let leaves = main_leaves(&dock);
        assert_eq!(leaves.len(), 3, "{leaves:?}");
        assert!(leaves.contains(&vec![Tab::Viewport]));
        assert!(leaves.contains(&vec![Tab::Objects]));
        assert!(leaves.iter().any(|tabs| BOTTOM.iter().all(|tab| tabs.contains(tab))));

        let mut dock = default_dock();
        let surface = floating(&mut dock, &BOTTOM);
        redock(&mut dock, surface);
        assert_eq!(main_leaves(&dock).len(), 3);
    }

    /// One frame of a window with a close button, the pointer at `pointer`.
    fn frame(ctx: &Context, pointer: Option<egui::Pos2>, down: bool) -> Option<Response> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            ..RawInput::default()
        };
        if let Some(pos) = pointer {
            input.events.push(Event::PointerMoved(pos));
            if down {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        let mut button = None;
        let mut output = ctx.run_ui(input, |ui| {
            let mut open = true;
            let shown = egui::Window::new("Bonds")
                .open(&mut open)
                .default_pos(pos2(100.0, 100.0))
                .show_closable(ui.ctx(), |ui| ui.label("bond rules"))
                .unwrap();
            button = window_close_button(ui.ctx(), shown.response.layer_id, shown.response.rect);
        });
        output.textures_delta.clear();
        button
    }

    #[test]
    fn the_window_close_button_is_found_and_lights_up() {
        let ctx = Context::default();
        super::super::theme::apply(&ctx);
        let _ = frame(&ctx, None, false);
        let button = frame(&ctx, None, false).expect("close button");
        assert_eq!(look(&button), Look::Idle);
        let center = button.rect.center();
        let hovered = frame(&ctx, Some(center), false).unwrap();
        assert_eq!(look(&hovered), Look::Hovered);
        let pressed = frame(&ctx, Some(center), true).unwrap();
        assert_eq!(look(&pressed), Look::Pressed);
    }

    #[test]
    fn floating_windows_are_named_as_egui_dock_names_them() {
        let ctx = Context::default();
        let mut dock = default_dock();
        let surface = floating(&mut dock, &[Tab::Log]);
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            egui_dock::DockArea::new(&mut dock).show_inside(ui, &mut Blank);
        });
        output.textures_delta.clear();
        assert!(ctx.memory(|memory| memory.area_rect(window_layer(surface).id)).is_some());
    }

    #[test]
    fn a_floating_window_opens_again_where_it_was() {
        let show = |ctx: &Context, dock: &mut DockState<Tab>| {
            for _ in 0..3 {
                let size = vec2(1400.0, 900.0);
                let screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), size));
                let mut output =
                    ctx.run_ui(RawInput { screen_rect, ..RawInput::default() }, |ui| {
                        egui_dock::DockArea::new(dock).show_inside(ui, &mut Blank);
                    });
                output.textures_delta.clear();
            }
        };
        let ctx = Context::default();
        let mut dock = default_dock();
        let surface = floating(&mut dock, &[Tab::Log]);
        let state = dock.get_window_state_mut(surface).unwrap();
        state.set_position(pos2(300.0, 200.0)).set_size(vec2(640.0, 180.0));
        show(&ctx, &mut dock);
        let place = floating_place(&ctx, surface).unwrap();
        assert!((place.min - pos2(300.0, 200.0)).length() < 1.0, "{place:?}");
        assert!((place.size() - vec2(640.0, 180.0)).length() < 2.0, "{place:?}");
        let saved = layout::to_json(&dock, &ctx);
        // In another run, and once more.
        let ctx = Context::default();
        let mut dock = layout::from_json(&saved);
        show(&ctx, &mut dock);
        assert_eq!(layout::to_json(&dock, &ctx), saved);
    }

    struct Blank;

    impl egui_dock::TabViewer for Blank {
        type Tab = Tab;

        fn id(&mut self, tab: &mut Tab) -> egui::Id {
            egui::Id::unique(("blank_tab", *tab))
        }

        fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
            format!("{tab:?}").into()
        }

        fn ui(&mut self, _ui: &mut Ui, _tab: &mut Tab) {}
    }
}
