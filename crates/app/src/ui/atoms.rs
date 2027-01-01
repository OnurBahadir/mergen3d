//! The Atoms panel: every atom of the structure in one table, millions of
//! rows if need be (only the rows in view are laid out). Any column sorts
//! it; a short query filters it. Picking rows selects those atoms in the 3D
//! view, and atoms selected there are marked in the table.

use std::sync::Arc;

use egui::{Rect, RichText, ScrollArea, Sense, Stroke, Ui, pos2, vec2};
use mergen3d_core::build;
use mergen3d_core::{ColumnData, Element, Structure};
use rayon::prelude::*;

use super::theme::{
    ACCENT, ACCENT_TINT, ERROR, HOVER, LINE, TEXT, TEXT_MUTED, TEXT_STRONG, caps, mono,
};
use super::{Action, UiState, widgets};
use crate::scene::{group_thousands, unsigned_zero};
use crate::selection::SphereSet;

const ROW_HEIGHT: f32 = 20.0;
/// File columns shown at most, after the built-in ones.
const MAX_EXTRAS: usize = 4;
/// Rows copied at most.
const MAX_COPIED: usize = 200_000;

/// A column of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Index,
    Site,
    Element,
    /// Fractional coordinate x, y or z.
    Fract(u8),
    /// Cartesian coordinate in Å.
    Cart(u8),
    Occupancy,
    Wyckoff,
    /// The axes along which the atom is fixed (selective dynamics).
    Fixed,
    /// A per-atom column of the file, by its place in [`AtomTable::extras`].
    Extra(u8),
}

/// A per-atom column of the file: one number per atom, or the length of a
/// vector.
#[derive(Clone, Debug, PartialEq)]
struct Extra {
    title: String,
    /// Index into the structure's columns.
    column: usize,
}

/// What filters the rows: names (element symbols or site labels) and
/// index ranges, any of which may match, and conditions, which must all
/// hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    names: Vec<String>,
    /// Inclusive, 0-based.
    ranges: Vec<(u32, u32)>,
    conditions: Vec<Condition>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Condition {
    quantity: Quantity,
    compare: Compare,
    value: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Quantity {
    Fract(usize),
    Cart(usize),
    Occupancy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Compare {
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    Equal,
}

impl Compare {
    fn holds(self, a: f64, b: f64) -> bool {
        match self {
            Self::Less => a < b,
            Self::LessEqual => a <= b,
            Self::Greater => a > b,
            Self::GreaterEqual => a >= b,
            Self::Equal => (a - b).abs() < 1e-6,
        }
    }
}

/// Reads a filter: `Ti O1` (Ti atoms or site O1), `#1-100` (rows by
/// number), `z>0.5` (fractional), `Z<=3` (Cartesian Å), `occ<1`; names and
/// numbers widen it, conditions narrow it.
pub fn parse_query(text: &str) -> Result<Query, String> {
    let mut query = Query::default();
    for token in tokens(text) {
        if let Some(at) = token.find(['<', '>', '=']) {
            let (name, rest) = token.split_at(at);
            let (compare, value) = match rest {
                r if r.starts_with("<=") => (Compare::LessEqual, &r[2..]),
                r if r.starts_with(">=") => (Compare::GreaterEqual, &r[2..]),
                r if r.starts_with("==") => (Compare::Equal, &r[2..]),
                r if r.starts_with('<') => (Compare::Less, &r[1..]),
                r if r.starts_with('>') => (Compare::Greater, &r[1..]),
                r => (Compare::Equal, &r[1..]),
            };
            let quantity = match name {
                "x" => Quantity::Fract(0),
                "y" => Quantity::Fract(1),
                "z" => Quantity::Fract(2),
                "X" => Quantity::Cart(0),
                "Y" => Quantity::Cart(1),
                "Z" => Quantity::Cart(2),
                n if n.eq_ignore_ascii_case("occ") => Quantity::Occupancy,
                _ => return Err(format!("“{name}” is not x, y, z, X, Y, Z or occ")),
            };
            let value = parse_number(value).ok_or_else(|| format!("“{value}” is not a number"))?;
            query.conditions.push(Condition { quantity, compare, value });
        } else if let Some(range) = parse_range(&token) {
            query.ranges.push(range);
        } else {
            query.names.push(token);
        }
    }
    Ok(query)
}

/// Words of a query, with spaces around comparison signs removed so that
/// `z > 0.5` reads as `z>0.5`.
fn tokens(text: &str) -> Vec<String> {
    let mut joined = String::new();
    let mut pending_space = false;
    for c in text.chars() {
        if c.is_whitespace() || c == ',' || c == ';' {
            pending_space = true;
            continue;
        }
        let sign = matches!(c, '<' | '>' | '=');
        let last_sign = joined.ends_with(['<', '>', '=']);
        if pending_space && !sign && !last_sign && !joined.is_empty() {
            joined.push(' ');
        }
        pending_space = false;
        joined.push(c);
    }
    joined.split(' ').filter(|t| !t.is_empty()).map(str::to_owned).collect()
}

/// `1/2`, `0.25`, `-3`.
fn parse_number(text: &str) -> Option<f64> {
    match text.split_once('/') {
        Some((a, b)) => {
            let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
            (b != 0.0).then_some(a / b)
        }
        None => text.parse().ok(),
    }
}

/// `#12`, `12`, `#1-100`, `5-9`: 1-based row numbers, to 0-based.
fn parse_range(token: &str) -> Option<(u32, u32)> {
    let digits = token.strip_prefix('#').unwrap_or(token);
    let (a, b) = digits.split_once('-').unwrap_or((digits, digits));
    let (a, b) = (a.parse::<u32>().ok()?, b.parse::<u32>().ok()?);
    (a >= 1 && b >= a).then(|| (a - 1, b - 1))
}

/// The table and its sorting, filter and marks.
#[derive(Clone, Debug, Default)]
pub struct AtomTable {
    structure: Option<Arc<Structure>>,
    /// Wyckoff letter of each atom; empty without a space group.
    wyckoff: Arc<Vec<char>>,
    extras: Vec<Extra>,
    /// The structure fixes some atoms along some axes.
    fixed: bool,
    /// Sorted column, descending if true.
    pub sort: Option<(Column, bool)>,
    pub filter: String,
    pub selected_only: bool,
    /// Every atom, in sort order.
    order: Vec<u32>,
    /// The atoms shown, in sort order.
    rows: Vec<u32>,
    /// Atoms selected in the 3D view.
    selected: SphereSet,
    /// Atom a shift-click selects from.
    anchor: Option<u32>,
    /// Atom to bring into view on the next frame.
    scroll_to: Option<u32>,
    /// Why the filter could not be read, or names it does not know.
    note: Option<String>,
    order_stale: bool,
    rows_stale: bool,
}

impl AtomTable {
    /// Lists the atoms of a new structure; the sort stays if its column
    /// still exists, the filter stays.
    pub fn set_structure(&mut self, structure: Arc<Structure>, wyckoff: Vec<char>) {
        let n = structure.atoms.len();
        self.extras = structure
            .columns
            .iter()
            .enumerate()
            .filter_map(|(column, c)| {
                let title = match &c.data {
                    ColumnData::Real { width: 1, values } if values.len() >= n => c.name.clone(),
                    ColumnData::Integer { width: 1, values } if values.len() >= n => c.name.clone(),
                    ColumnData::Real { width: 3, values } if values.len() >= 3 * n => {
                        format!("|{}|", c.name)
                    }
                    _ => return None,
                };
                Some(Extra { title, column })
            })
            .take(MAX_EXTRAS)
            .collect();
        self.wyckoff = Arc::new(if wyckoff.len() == n { wyckoff } else { Vec::new() });
        self.fixed = structure.column(build::FREE_AXES).is_some();
        self.structure = Some(structure);
        if self.sort.is_some_and(|(c, _)| !self.columns().iter().any(|d| d.column == c)) {
            self.sort = None;
        }
        self.selected = SphereSet::new(n);
        self.anchor = None;
        self.scroll_to = None;
        self.order_stale = true;
        self.rows_stale = true;
    }

    /// Marks the atoms selected in the 3D view; brings `scroll_to` into
    /// view.
    pub fn set_selected(&mut self, selected: SphereSet, scroll_to: Option<u32>) {
        self.selected = selected;
        if scroll_to.is_some() {
            self.scroll_to = scroll_to;
        }
        if self.selected_only {
            self.rows_stale = true;
        }
    }

    /// Filters the rows with a query (see [`parse_query`]).
    pub fn set_filter(&mut self, filter: &str) {
        filter.clone_into(&mut self.filter);
        self.rows_stale = true;
    }

    pub fn atom_count(&self) -> usize {
        self.structure.as_ref().map_or(0, |s| s.atoms.len())
    }

    /// The atoms shown, in order (after [`Self::refresh`]).
    #[cfg(test)]
    pub fn rows(&self) -> &[u32] {
        &self.rows
    }

    /// Sorts and filters again if anything changed.
    pub fn refresh(&mut self) {
        let Some(structure) = self.structure.clone() else {
            self.order.clear();
            self.rows.clear();
            return;
        };
        if self.order_stale {
            self.order = self.sorted(&structure);
            self.order_stale = false;
            self.rows_stale = true;
        }
        if self.rows_stale {
            self.rows_stale = false;
            match parse_query(&self.filter) {
                Ok(query) => {
                    self.note = unknown_names(&structure, &query);
                    self.rows = self.filtered(&structure, &query);
                }
                Err(error) => {
                    self.note = Some(error);
                    self.rows = self.order.clone();
                }
            }
        }
    }

    fn sorted(&self, structure: &Structure) -> Vec<u32> {
        let n = structure.atoms.len() as u32;
        let Some((column, descending)) = self.sort else { return (0..n).collect() };
        if column == Column::Index {
            return if descending { (0..n).rev().collect() } else { (0..n).collect() };
        }
        // Sites sort by label: their rank among the sorted labels.
        let mut by_label: Vec<usize> = (0..structure.sites.len()).collect();
        by_label.sort_by(|&a, &b| structure.sites[a].label.cmp(&structure.sites[b].label));
        let mut site_rank = vec![0.0; by_label.len()];
        for (rank, &site) in by_label.iter().enumerate() {
            site_rank[site] = rank as f64;
        }
        let keys: Vec<f64> = (0..n)
            .into_par_iter()
            .map(|a| match column {
                Column::Site => {
                    let site = structure.atoms.sites()[a as usize] as usize;
                    site_rank.get(site).copied().unwrap_or(f64::MAX)
                }
                _ => self.key(structure, column, a),
            })
            .collect();
        let mut order: Vec<u32> = (0..n).collect();
        order.par_sort_unstable_by(|&a, &b| {
            let by_key = keys[a as usize].total_cmp(&keys[b as usize]);
            let by_key = if descending { by_key.reverse() } else { by_key };
            by_key.then(a.cmp(&b))
        });
        order
    }

    /// What `column` sorts atom `a` by.
    fn key(&self, structure: &Structure, column: Column, a: u32) -> f64 {
        let atoms = &structure.atoms;
        let i = a as usize;
        match column {
            Column::Index => f64::from(a),
            Column::Site => f64::from(atoms.sites()[i]),
            Column::Element => f64::from(atoms.elements()[i].z()),
            Column::Fract(axis) => fractional(structure, i)[usize::from(axis)],
            Column::Cart(axis) => atoms.positions()[i][usize::from(axis)],
            Column::Occupancy => occupancy(structure, i),
            Column::Wyckoff => self.wyckoff.get(i).map_or(0.0, |&c| f64::from(u32::from(c))),
            Column::Fixed => {
                let [x, y, z] = build::fixed_axes(structure, i);
                f64::from(u8::from(x) * 4 + u8::from(y) * 2 + u8::from(z))
            }
            Column::Extra(k) => self.extra_value(structure, k, i).unwrap_or(f64::NAN),
        }
    }

    fn extra_value(&self, structure: &Structure, k: u8, atom: usize) -> Option<f64> {
        let extra = self.extras.get(usize::from(k))?;
        match &structure.columns.get(extra.column)?.data {
            ColumnData::Real { width: 1, values } => values.get(atom).copied(),
            ColumnData::Integer { width: 1, values } => values.get(atom).map(|&v| v as f64),
            ColumnData::Real { width: 3, values } => {
                let v = values.get(3 * atom..3 * atom + 3)?;
                Some((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
            }
            _ => None,
        }
    }

    fn filtered(&self, structure: &Structure, query: &Query) -> Vec<u32> {
        let atoms = &structure.atoms;
        let site_named: Vec<bool> = structure
            .sites
            .iter()
            .map(|s| query.names.iter().any(|n| s.label.eq_ignore_ascii_case(n)))
            .collect();
        let mut element_named = [false; Element::MAX_Z as usize + 1];
        for element in Element::all() {
            element_named[usize::from(element.z())] =
                query.names.iter().any(|n| element.symbol().eq_ignore_ascii_case(n));
        }
        let any_name = !query.names.is_empty() || !query.ranges.is_empty();
        let selected_only = self.selected_only;
        let keep = |&a: &u32| {
            let i = a as usize;
            if selected_only && !self.selected.contains(a) {
                return false;
            }
            if any_name {
                let site = atoms.sites()[i] as usize;
                let named = site_named.get(site).copied().unwrap_or(false)
                    || element_named[usize::from(atoms.elements()[i].z())]
                    || query.ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&a));
                if !named {
                    return false;
                }
            }
            query.conditions.iter().all(|c| {
                let value = match c.quantity {
                    Quantity::Fract(axis) => fractional(structure, i)[axis],
                    Quantity::Cart(axis) => atoms.positions()[i][axis],
                    Quantity::Occupancy => occupancy(structure, i),
                };
                c.compare.holds(value, c.value)
            })
        };
        if !any_name && query.conditions.is_empty() && !selected_only {
            return self.order.clone();
        }
        self.order.par_iter().filter(|a| keep(a)).copied().collect()
    }

    /// The columns shown, with titles and widths.
    fn columns(&self) -> Vec<ColumnSpec> {
        let mut columns = vec![
            ColumnSpec::new(Column::Index, "#", 72.0, true),
            ColumnSpec::new(Column::Site, "Site", 72.0, false),
            ColumnSpec::new(Column::Element, "El", 52.0, false),
        ];
        let periodic = self.structure.as_ref().is_some_and(|s| s.lattice.is_some());
        if periodic {
            for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
                columns.push(ColumnSpec::new(Column::Fract(axis as u8), name, 84.0, true));
            }
        }
        for (axis, name) in ["X (Å)", "Y (Å)", "Z (Å)"].into_iter().enumerate() {
            columns.push(ColumnSpec::new(Column::Cart(axis as u8), name, 92.0, true));
        }
        columns.push(ColumnSpec::new(Column::Occupancy, "Occ.", 64.0, true));
        if !self.wyckoff.is_empty() {
            columns.push(ColumnSpec::new(Column::Wyckoff, "Wyck.", 60.0, false));
        }
        if self.fixed {
            columns.push(ColumnSpec::new(Column::Fixed, "Fixed", 60.0, false));
        }
        for (k, extra) in self.extras.iter().enumerate() {
            let spec = ColumnSpec {
                title: extra.title.clone(),
                ..ColumnSpec::new(Column::Extra(k as u8), "", 110.0, true)
            };
            columns.push(spec);
        }
        columns
    }

    /// Text of one cell.
    fn cell_text(&self, structure: &Structure, column: Column, atom: u32) -> String {
        let i = atom as usize;
        let atoms = &structure.atoms;
        match column {
            Column::Index => (atom + 1).to_string(),
            Column::Site => structure
                .sites
                .get(atoms.sites()[i] as usize)
                .map_or_else(String::new, |s| s.label.clone()),
            Column::Element => atoms.elements()[i].symbol().to_owned(),
            Column::Fract(axis) => {
                format!("{:.5}", unsigned_zero(fractional(structure, i)[usize::from(axis)], 5))
            }
            Column::Cart(axis) => {
                format!("{:.4}", unsigned_zero(atoms.positions()[i][usize::from(axis)], 4))
            }
            Column::Occupancy => format!("{:.3}", occupancy(structure, i)),
            Column::Wyckoff => self.wyckoff.get(i).map_or_else(String::new, char::to_string),
            Column::Fixed => fixed_text(build::fixed_axes(structure, i)),
            Column::Extra(k) => {
                let integer = self.extras.get(usize::from(k)).is_some_and(|e| {
                    matches!(
                        structure.columns.get(e.column).map(|c| &c.data),
                        Some(ColumnData::Integer { .. })
                    )
                });
                match self.extra_value(structure, k, i) {
                    Some(v) if integer => format!("{v:.0}"),
                    Some(v) => format!("{v:.4}"),
                    None => String::new(),
                }
            }
        }
    }

    /// The rows shown as tab-separated text with a header, at most
    /// [`MAX_COPIED`] rows.
    pub fn copy_text(&self) -> String {
        let Some(structure) = &self.structure else { return String::new() };
        let columns = self.columns();
        let mut text = columns.iter().map(|c| c.title.as_str()).collect::<Vec<_>>().join("\t");
        text.push('\n');
        for &atom in self.rows.iter().take(MAX_COPIED) {
            let cells: Vec<String> =
                columns.iter().map(|c| self.cell_text(structure, c.column, atom)).collect();
            text.push_str(&cells.join("\t"));
            text.push('\n');
        }
        text
    }

    /// Sorts by `column`; again on the same column reverses the order.
    fn sort_by(&mut self, column: Column) {
        self.sort = match self.sort {
            Some((c, descending)) if c == column => Some((column, !descending)),
            _ => Some((column, false)),
        };
        self.order_stale = true;
    }
}

#[derive(Clone, Debug)]
struct ColumnSpec {
    column: Column,
    title: String,
    width: f32,
    /// Numbers align right.
    right: bool,
}

impl ColumnSpec {
    fn new(column: Column, title: &str, width: f32, right: bool) -> Self {
        Self { column, title: title.to_owned(), width, right }
    }
}

fn fractional(structure: &Structure, atom: usize) -> glam::DVec3 {
    let p = structure.atoms.positions()[atom];
    structure.lattice.map_or(p, |l| l.to_fractional(p))
}

/// `x y z`, `· · z`, or `—` when the atom is free along every axis.
fn fixed_text(fixed: [bool; 3]) -> String {
    if fixed == [false; 3] {
        return "—".to_owned();
    }
    let names = ["x", "y", "z"];
    let axes: Vec<&str> = names.iter().zip(fixed).map(|(n, f)| if f { *n } else { "·" }).collect();
    axes.join(" ")
}

fn occupancy(structure: &Structure, atom: usize) -> f64 {
    let site = structure.atoms.sites()[atom] as usize;
    structure.sites.get(site).map_or(1.0, |s| s.occupancy)
}

/// A note naming the filter's names that are no element or site here.
fn unknown_names(structure: &Structure, query: &Query) -> Option<String> {
    let unknown: Vec<&str> = query
        .names
        .iter()
        .filter(|n| {
            !structure.sites.iter().any(|s| s.label.eq_ignore_ascii_case(n))
                && !Element::all().any(|e| e.symbol().eq_ignore_ascii_case(n))
        })
        .map(String::as_str)
        .collect();
    (!unknown.is_empty()).then(|| format!("no element or site named {}", unknown.join(", ")))
}

pub fn show(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    state.atoms.refresh();
    toolbar(ui, state);
    let table = &state.atoms;
    let Some(structure) = table.structure.clone() else {
        let row = widgets::table_row(ui, 30.0, None);
        widgets::cell(ui, row, row.left() + 14.0, "No structure is open", TEXT_MUTED);
        return;
    };
    let columns = table.columns();

    // Header: titles sort.
    let header = widgets::table_row(ui, 24.0, None);
    let mut x = header.left() + 8.0;
    let mut sort_by = None;
    for spec in &columns {
        let rect = Rect::from_min_size(pos2(x, header.top()), vec2(spec.width, header.height()));
        let response = ui.interact(
            rect,
            ui.make_persistent_id(("atoms_header", spec.title.as_str())),
            Sense::click(),
        );
        if response.hovered() {
            ui.painter().rect_filled(rect, 0.0, HOVER);
        }
        let arrow = match table.sort {
            Some((c, false)) if c == spec.column => " ▲",
            Some((c, true)) if c == spec.column => " ▼",
            _ => "",
        };
        // Fractional x y z stay lowercase italics, apart from Cartesian X Y Z.
        let title = match spec.column {
            Column::Fract(_) => {
                RichText::new(format!("{}{arrow}", spec.title)).font(mono(11.0)).italics()
            }
            _ => caps(&format!("{}{arrow}", spec.title), 9.5, TEXT_MUTED),
        };
        if spec.right {
            widgets::cell_right(ui, rect, rect.right() - 8.0, title, TEXT_MUTED);
        } else {
            widgets::cell(ui, rect, rect.left() + 4.0, title, TEXT_MUTED);
        }
        if response.on_hover_text("Sort by this column; again to reverse").clicked() {
            sort_by = Some(spec.column);
        }
        x += spec.width;
    }

    let rows = table.rows.len();
    let mut scroll = ScrollArea::vertical().auto_shrink(false).id_salt("atom_rows");
    let mut scrolled_to = false;
    if let Some(atom) = table.scroll_to
        && let Some(index) = table.rows.iter().position(|&a| a == atom)
    {
        let view = ui.available_height();
        let top = (index as f32 * ROW_HEIGHT - 0.4 * view).max(0.0);
        scroll = scroll.vertical_scroll_offset(top);
        scrolled_to = true;
    }
    let mut clicked: Option<(usize, egui::Modifiers, bool)> = None;
    let palette = &state.palette;
    scroll.show_rows(ui, ROW_HEIGHT, rows, |ui, range| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for index in range {
            let atom = table.rows[index];
            let selected = table.selected.contains(atom);
            let row = widgets::table_row(ui, ROW_HEIGHT, selected.then_some(ACCENT_TINT));
            let response =
                ui.interact(row, ui.make_persistent_id(("atom_row", atom)), Sense::click());
            if response.hovered() && !selected {
                ui.painter().rect_filled(row, 0.0, HOVER);
            }
            if selected {
                let bar = Rect::from_min_size(row.min, vec2(2.0, row.height()));
                ui.painter().rect_filled(bar, 0.0, ACCENT);
            }
            if response.clicked() || response.double_clicked() {
                let modifiers = ui.input(|i| i.modifiers);
                clicked = Some((index, modifiers, response.double_clicked()));
            }
            let mut x = row.left() + 8.0;
            for spec in &columns {
                let cell = Rect::from_min_size(pos2(x, row.top()), vec2(spec.width, row.height()));
                let text = table.cell_text(&structure, spec.column, atom);
                let color = match spec.column {
                    Column::Index => TEXT_MUTED,
                    Column::Site | Column::Element => TEXT_STRONG,
                    _ => TEXT,
                };
                if spec.column == Column::Element {
                    let [r, g, b] = palette.color(structure.atoms.elements()[atom as usize]);
                    let swatch = Rect::from_center_size(
                        pos2(cell.left() + 9.0, cell.center().y),
                        vec2(8.0, 8.0),
                    );
                    ui.painter().rect_filled(swatch, 0.0, egui::Color32::from_rgb(r, g, b));
                    widgets::cell(
                        ui,
                        cell,
                        cell.left() + 20.0,
                        RichText::new(text).font(mono(11.0)),
                        color,
                    );
                } else if spec.right {
                    widgets::cell_right(
                        ui,
                        cell,
                        cell.right() - 8.0,
                        RichText::new(text).font(mono(11.0)),
                        color,
                    );
                } else {
                    widgets::cell(
                        ui,
                        cell,
                        cell.left() + 4.0,
                        RichText::new(text).font(mono(11.0)),
                        color,
                    );
                }
                x += spec.width;
            }
            let end = x;
            ui.painter().vline(end, row.y_range(), Stroke::new(1.0, LINE));
        }
    });

    let table = &mut state.atoms;
    if scrolled_to {
        table.scroll_to = None;
    }
    if let Some(column) = sort_by {
        table.sort_by(column);
    }
    if let Some((index, modifiers, double)) = clicked {
        let atom = table.rows[index];
        if double {
            state.actions.push(Action::CenterOnAtom(atom));
        } else if modifiers.shift
            && let Some(anchor) = table.anchor.and_then(|a| table.rows.iter().position(|&r| r == a))
        {
            let (lo, hi) = (anchor.min(index), anchor.max(index));
            let atoms = table.rows[lo..=hi].to_vec();
            state.actions.push(Action::SelectAtoms { atoms, extend: modifiers.command });
        } else if modifiers.command {
            table.anchor = Some(atom);
            state.actions.push(Action::ToggleAtom(atom));
        } else {
            table.anchor = Some(atom);
            state.actions.push(Action::SelectAtoms { atoms: vec![atom], extend: false });
        }
    }
}

/// Filter, row count and commands above the table.
fn toolbar(ui: &mut Ui, state: &mut UiState) {
    let row = widgets::table_row(ui, 34.0, None);
    let builder = egui::UiBuilder::new().max_rect(row.shrink2(vec2(12.0, 4.0)));
    ui.scope_builder(builder, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let table = &mut state.atoms;
            let edit = egui::TextEdit::singleline(&mut table.filter)
                .hint_text("Filter: Ti  O1  z>0.5  #1-100")
                .font(mono(11.5))
                .desired_width(260.0);
            let response = ui.add(edit).on_hover_text(
                "Element symbols, site labels and row numbers (#1-100) pick rows; \
                 conditions on x y z (fractional), X Y Z (Å) or occ narrow them: O z>0.5",
            );
            if response.changed() {
                table.rows_stale = true;
            }
            if widgets::check(ui, &mut table.selected_only, "Selected only", true)
                .on_hover_text("Only the atoms selected in the 3D view")
                .changed()
            {
                table.rows_stale = true;
            }
            let total = table.atom_count();
            let shown = table.rows.len();
            let count = if shown == total {
                format!("{} atoms", group_thousands(total))
            } else {
                format!("{} of {} atoms", group_thousands(shown), group_thousands(total))
            };
            ui.label(RichText::new(count).font(mono(11.0)).color(TEXT_MUTED));
            if let Some(note) = &table.note {
                ui.label(RichText::new(note.as_str()).font(mono(11.0)).color(ERROR));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let segments = [widgets::Segment::new("COPY"), widgets::Segment::new("SELECT")];
                let responses = widgets::segmented(ui, "atom_commands", &segments, None, 0.0);
                let [copy, select] = <[egui::Response; 2]>::try_from(responses).expect("two");
                let table = &state.atoms;
                if select.on_hover_text("Select the atoms listed in the 3D view").clicked() {
                    let atoms = table.rows.clone();
                    state.actions.push(Action::SelectAtoms { atoms, extend: false });
                }
                let copied = table.rows.len().min(MAX_COPIED);
                if copy
                    .on_hover_text(format!(
                        "Copy the {} rows listed as tab-separated text",
                        group_thousands(copied)
                    ))
                    .clicked()
                {
                    ui.ctx().copy_text(table.copy_text());
                }
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use mergen3d_core::{Column as FileColumn, Lattice, LatticeParameters, Site};

    use super::*;

    fn table() -> AtomTable {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let mut s = Structure::crystal("t", lattice);
        let ti = s.add_site(Site::new("Ti1", Element::from_symbol("Ti").unwrap()));
        let o = s.add_site(Site::new("O1", Element::O));
        s.push_atom(DVec3::splat(2.0), ti);
        s.push_atom(DVec3::new(2.0, 2.0, 0.0), o);
        s.push_atom(DVec3::new(0.0, 2.0, 2.0), o);
        s.push_atom(DVec3::new(2.0, 0.0, 3.0), o);
        s.columns.push(FileColumn {
            name: "charge".into(),
            data: ColumnData::Real { width: 1, values: vec![2.0, -1.0, -0.5, -0.7] },
        });
        let mut table = AtomTable::default();
        table.set_structure(Arc::new(s), vec!['b', 'c', 'c', 'c']);
        table.refresh();
        table
    }

    #[test]
    fn queries_read_names_numbers_and_conditions() {
        let q = parse_query("Ti, O1  #2-3 z > 1/2 occ<=1").unwrap();
        assert_eq!(q.names, ["Ti", "O1"]);
        assert_eq!(q.ranges, [(1, 2)]);
        assert_eq!(q.conditions.len(), 2);
        assert_eq!(q.conditions[0].quantity, Quantity::Fract(2));
        assert_eq!(q.conditions[0].compare, Compare::Greater);
        assert_eq!(q.conditions[0].value, 0.5);
        assert_eq!(q.conditions[1].compare, Compare::LessEqual);
        assert!(parse_query("w<1").is_err());
        assert!(parse_query("z<half").is_err());
        assert_eq!(parse_query("").unwrap(), Query::default());
    }

    #[test]
    fn rows_filter_and_sort() {
        let mut t = table();
        assert_eq!(t.rows(), [0, 1, 2, 3]);
        t.filter = "O z>0.4".into();
        t.rows_stale = true;
        t.refresh();
        // Fractional z: 0.5, 0, 0.5, 0.75; only O atoms.
        assert_eq!(t.rows(), [2, 3]);
        t.filter = "Ti #4".into();
        t.rows_stale = true;
        t.refresh();
        assert_eq!(t.rows(), [0, 3]);
        t.filter = "Q1".into();
        t.rows_stale = true;
        t.refresh();
        assert!(t.rows().is_empty());
        assert!(t.note.as_deref().unwrap().contains("Q1"));
        t.filter.clear();
        t.rows_stale = true;
        t.sort_by(Column::Extra(0));
        t.refresh();
        assert_eq!(t.rows(), [1, 3, 2, 0]);
        t.sort_by(Column::Extra(0));
        t.refresh();
        assert_eq!(t.rows(), [0, 2, 3, 1]);
        t.sort_by(Column::Fract(2));
        t.refresh();
        assert_eq!(t.rows(), [1, 0, 2, 3]);
        let mut selected = SphereSet::new(4);
        selected.insert(2);
        t.set_selected(selected, Some(2));
        t.selected_only = true;
        t.rows_stale = true;
        t.refresh();
        assert_eq!(t.rows(), [2]);
        let text = t.copy_text();
        assert!(text.starts_with("#\tSite\tEl\tx\ty\tz\t"));
        assert!(text.contains("3\tO1\tO\t0.00000\t0.50000\t0.50000\t"));
        assert!(text.trim_end().ends_with("\tc\t-0.5000"));
    }
}
