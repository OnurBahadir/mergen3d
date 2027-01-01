//! The arrangement of the panels, as the settings file keeps it: which tabs
//! share a leaf, how the leaves split the window, and floating windows.

use egui::{Context, Rect, pos2, vec2};
use egui_dock::{DockState, Node, NodeIndex, Split, Surface, Tree};
use serde_json::{Value, json};

use super::{Tab, close, default_dock, tab_named};
use crate::project::numbers;

/// Splits inside splits a file may ask for.
const MAX_DEPTH: usize = 8;

impl Tab {
    pub const ALL: [Tab; 12] = [
        Tab::Objects,
        Tab::Viewport,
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

    /// What the command line and the settings file call it.
    pub fn name(self) -> &'static str {
        match self {
            Tab::Objects => "objects",
            Tab::Viewport => "view",
            Tab::Output => "output",
            Tab::Atoms => "atoms",
            Tab::Summary => "summary",
            Tab::Symmetry => "symmetry",
            Tab::Log => "log",
            Tab::Map => "map",
            Tab::Diffraction => "diffraction",
            Tab::Analysis => "analysis",
            Tab::Modes => "modes",
            Tab::Calculation => "calculation",
        }
    }
}

fn node_json(tree: &Tree<Tab>, index: NodeIndex) -> Option<Value> {
    let (split, kind) = match tree.iter().nth(index.0)? {
        Node::Empty => return None,
        Node::Leaf(leaf) => {
            let tabs: Vec<&str> = leaf.tabs.iter().map(|tab| tab.name()).collect();
            return Some(json!({ "tabs": tabs, "shown": leaf.active.0 }));
        }
        Node::Horizontal(split) => (split, "right"),
        Node::Vertical(split) => (split, "below"),
    };
    let share = (f64::from(split.fraction) * 1e4).round() / 1e4;
    let (first, second) = (node_json(tree, index.left()), node_json(tree, index.right()));
    Some(json!({ "split": kind, "share": share, "first": first?, "second": second? }))
}

/// The arrangement of `dock`, as shown in `ctx`.
pub fn to_json(dock: &DockState<Tab>, ctx: &Context) -> Value {
    let mut floating = Vec::new();
    for (index, surface) in dock.iter_surfaces_indexed() {
        if let Surface::Window(tree, _) = surface
            && let Some(node) = node_json(tree, NodeIndex::root())
        {
            let place = close::floating_place(ctx, index)
                .map(|r| [r.min.x, r.min.y, r.width(), r.height()].map(f32::round));
            floating.push(json!({ "panels": node, "place": place }));
        }
    }
    json!({ "main": node_json(dock.main_surface(), NodeIndex::root()), "floating": floating })
}

/// The tabs of the first leaf of `node` that are not taken yet.
fn first_tabs(node: &Value, taken: &[Tab]) -> Vec<Tab> {
    if node["split"].is_string() {
        let first = first_tabs(&node["first"], taken);
        return if first.is_empty() { first_tabs(&node["second"], taken) } else { first };
    }
    let mut tabs = Vec::new();
    for tab in node["tabs"].as_array().into_iter().flatten() {
        if let Some(tab) = tab.as_str().and_then(tab_named)
            && !taken.contains(&tab)
            && !tabs.contains(&tab)
        {
            tabs.push(tab);
        }
    }
    tabs
}

/// Splits the leaf at `index`, which holds the first tabs of `node`, as
/// `node` says. `taken` are the tabs the tree holds so far.
fn arrange(
    tree: &mut Tree<Tab>,
    index: NodeIndex,
    node: &Value,
    depth: usize,
    taken: &mut Vec<Tab>,
) {
    let Some(kind) = node["split"].as_str().filter(|_| depth < MAX_DEPTH) else {
        let active = node["shown"].as_u64().unwrap_or(0) as usize;
        if let Ok(leaf) = tree.leaf_mut(index)
            && active < leaf.tabs.len()
        {
            leaf.active = active.into();
        }
        return;
    };
    let (first, second) = (&node["first"], &node["second"]);
    // A side without tabs of its own gives the other all the room.
    let mine = tree.leaf(index).map_or(Vec::new(), |leaf| leaf.tabs.clone());
    let before: Vec<Tab> = taken.iter().copied().filter(|tab| !mine.contains(tab)).collect();
    if first_tabs(first, &before).is_empty() {
        return arrange(tree, index, second, depth + 1, taken);
    }
    // The second side's tabs: those no leaf of the first side asks for.
    let mut claimed = taken.clone();
    claim(first, &mut claimed);
    let tabs = first_tabs(second, &claimed);
    if tabs.is_empty() {
        return arrange(tree, index, first, depth + 1, taken);
    }
    let split = if kind == "below" { Split::Below } else { Split::Right };
    let share = node["share"].as_f64().filter(|s| s.is_finite()).unwrap_or(0.5).clamp(0.05, 0.95);
    taken.extend(&tabs);
    let sides = tree.split(index, split, share as f32, Node::leaf_with(tabs));
    // The second side first: splitting the first must not take its tabs.
    arrange(tree, sides[1], second, depth + 1, taken);
    arrange(tree, sides[0], first, depth + 1, taken);
}

/// Adds every tab named under `node` to `taken`.
fn claim(node: &Value, taken: &mut Vec<Tab>) {
    if node["split"].is_string() {
        claim(&node["first"], taken);
        claim(&node["second"], taken);
    } else {
        taken.extend(first_tabs(node, &taken.clone()));
    }
}

/// The panels as `saved` arranges them. Tabs it leaves out are put where
/// they start; without the 3D view, the default arrangement is returned.
pub fn from_json(saved: &Value) -> DockState<Tab> {
    let main = &saved["main"];
    let mut taken = first_tabs(main, &[]);
    let mut everywhere = Vec::new();
    claim(main, &mut everywhere);
    if !everywhere.contains(&Tab::Viewport) {
        return default_dock();
    }
    let mut dock = DockState::new(taken.clone());
    arrange(dock.main_surface_mut(), NodeIndex::root(), main, 0, &mut taken);
    for window in saved["floating"].as_array().into_iter().flatten() {
        let panels = &window["panels"];
        let tabs = first_tabs(panels, &taken);
        if tabs.is_empty() {
            continue;
        }
        taken.extend(&tabs);
        let surface = dock.add_window(tabs);
        arrange(&mut dock[surface], NodeIndex::root(), panels, 0, &mut taken);
        if let (Some([x, y, w, h]), Some(state)) =
            (numbers::<4>(&window["place"]), dock.get_window_state_mut(surface))
        {
            let place = Rect::from_min_size(
                pos2(x.clamp(0.0, 1e4) as f32, y.clamp(0.0, 1e4) as f32),
                vec2(w.clamp(80.0, 1e4) as f32, h.clamp(60.0, 1e4) as f32),
            );
            state.set_position(place.min).set_size(place.size());
        }
    }
    let missing: Vec<Tab> =
        Tab::ALL.into_iter().filter(|tab| dock.find_tab(tab).is_none()).collect();
    close::dock_tabs(&mut dock, missing);
    dock
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tab is there once.
    fn complete(dock: &DockState<Tab>) -> bool {
        let tabs: Vec<Tab> = dock.iter_all_tabs().map(|(_, tab)| *tab).collect();
        tabs.len() == Tab::ALL.len() && Tab::ALL.iter().all(|tab| tabs.contains(tab))
    }

    #[test]
    fn panels_come_back_as_they_were() {
        let mut dock = default_dock();
        let json = |dock: &DockState<Tab>| to_json(dock, &Context::default());
        assert_eq!(json(&from_json(&json(&dock))), json(&dock));
        assert!(complete(&dock));
        // Atoms beside the 3D view, the log and the map floating, and the
        // summary in front.
        dock.retain_tabs(|tab| !matches!(tab, Tab::Atoms | Tab::Log | Tab::Map));
        let (view, _) = dock.find_main_surface_tab(&Tab::Viewport).unwrap();
        dock.main_surface_mut().split_right(view, 0.6, vec![Tab::Atoms]);
        let window = dock.add_window(vec![Tab::Log]);
        dock[window].split_below(NodeIndex::root(), 0.3, vec![Tab::Map]);
        let summary = dock.find_tab(&Tab::Summary).unwrap();
        dock.set_active_tab(summary).unwrap();
        let saved = json(&dock);
        let read = from_json(&saved);
        assert!(complete(&read));
        assert_eq!(json(&read), saved);
        assert_eq!(saved["floating"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_layout_of_another_version_keeps_every_tab() {
        // Output twice, a tab that does not exist, most tabs missing.
        let saved = json!({
            "main": {
                "split": "right", "share": 7,
                "first": { "tabs": ["view", "output", "holograms"], "shown": 9 },
                "second": {
                    "split": "below", "share": "much",
                    "first": { "tabs": ["output"] },
                    "second": { "tabs": ["objects"] },
                },
            },
            "floating": [{ "panels": { "tabs": ["view"] }, "place": [1, 2, 3] }],
        });
        let dock = from_json(&saved);
        assert!(complete(&dock));
        for wrong in [json!(null), json!({ "main": { "tabs": ["output"] } }), json!([])] {
            let ctx = Context::default();
            assert_eq!(to_json(&from_json(&wrong), &ctx), to_json(&default_dock(), &ctx));
        }
    }

    #[test]
    fn a_layout_split_without_end_is_cut_off() {
        let mut node = json!({ "tabs": ["view"] });
        for _ in 0..40 {
            node = json!({
                "split": "right", "share": 0.5, "first": node, "second": { "tabs": ["log"] },
            });
        }
        assert!(complete(&from_json(&json!({ "main": node }))));
    }
}
