//! The Structure Data window: the cell, space group and sites (or atoms)
//! of the structure being edited, as numbers to type; and the New
//! Structure window, which starts an empty molecule or crystal.

use std::sync::Arc;

use egui::{Button, Grid, Key, Rect, RichText, ScrollArea, Sense, TextEdit, Ui, pos2, vec2};
use glam::DVec3;
use mergen3d_core::build;
use mergen3d_core::{DeclaredSymmetry, Element, Lattice, LatticeParameters, Structure};
use mergen3d_symmetry::{CrystalSystem, tables};

use super::close::ShowWindow;
use super::theme::{ACCENT, ACCENT_TINT, HOVER, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono};
use super::widgets::{self, Segment};
use super::windows::{heading, note, place};
use super::{Action, UiState};
use crate::palette::Palette;
use crate::scene::{group_thousands, unsigned_zero};

const ROW_HEIGHT: f32 = 20.0;
/// How tall the table grows before it scrolls.
const TABLE_HEIGHT: f32 = 300.0;
const WIDTH: f32 = 560.0;
const PARAMETERS: [&str; 6] = ["a", "b", "c", "α", "β", "γ"];

/// A row of the Sites or Atoms table, as typed.
#[derive(Clone, Debug, PartialEq)]
pub struct DataRow {
    /// Site label; empty for the next free one. Atoms keep their site's.
    pub label: String,
    pub element: Element,
    /// Fractional in a crystal, Cartesian (Å) in a molecule.
    pub position: DVec3,
    pub occupancy: f64,
    /// Isotropic U of a site, Å².
    pub u_iso: Option<f64>,
}

/// An empty structure to start.
#[derive(Clone, Debug, PartialEq)]
pub struct NewStructure {
    pub name: String,
    /// A crystal's cell and space group; none for a molecule.
    pub crystal: Option<(LatticeParameters, DeclaredSymmetry)>,
}

/// A space group typed by number or symbol.
#[derive(Debug, Default)]
struct GroupField {
    text: String,
    /// The text last read (and whether the cell looked hexagonal), and the
    /// group it named.
    read: Option<((String, bool), Option<DeclaredSymmetry>)>,
}

impl GroupField {
    fn named(&mut self, parameters: Option<&LatticeParameters>) -> Option<&DeclaredSymmetry> {
        let key = (
            self.text.trim().to_owned(),
            parameters.is_some_and(|p| (p.gamma - 120.0).abs() < 0.5),
        );
        if self.read.as_ref().is_none_or(|(k, _)| *k != key) {
            let named =
                if key.0.is_empty() { None } else { tables::declared_symmetry(&key.0, parameters) };
            self.read = Some((key, named));
        }
        self.read.as_ref().and_then(|(_, s)| s.as_ref())
    }
}

/// A table row being typed into.
#[derive(Debug)]
struct RowEdit {
    /// The row edited; `None` for one being added.
    index: Option<usize>,
    /// Label, element, x, y, z, occupancy and U_iso as typed.
    fields: [String; 7],
    error: Option<String>,
    /// Put the cursor in its first field on the next frame.
    focus: bool,
}

impl RowEdit {
    fn of(structure: &Structure, sites: bool, index: usize) -> Option<Self> {
        let (label, element, position, occupancy, u_iso) = if sites {
            let site = structure.sites.get(index)?;
            (site.label.clone(), site.element, site.fract?, site.occupancy, site.u_iso)
        } else {
            let p = *structure.atoms.positions().get(index)?;
            let (element, occupancy, site) = structure.atoms.species(index);
            let label =
                structure.sites.get(site as usize).map_or_else(String::new, |s| s.label.clone());
            let position = structure.lattice.map_or(p, |l| l.to_fractional(p));
            (label, element, position, f64::from(occupancy), None)
        };
        let decimals = if structure.lattice.is_some() { 6 } else { 5 };
        let fields = [
            label,
            element.symbol().to_owned(),
            short(position.x, decimals),
            short(position.y, decimals),
            short(position.z, decimals),
            short(occupancy, 4),
            u_iso.map_or_else(String::new, |u| short(u, 5)),
        ];
        Some(Self { index: Some(index), fields, error: None, focus: true })
    }

    fn adding(element: Element) -> Self {
        let fields = [
            String::new(),
            element.symbol().to_owned(),
            "0".into(),
            "0".into(),
            "0".into(),
            "1".into(),
            String::new(),
        ];
        Self { index: None, fields, error: None, focus: true }
    }

    fn read(&self) -> Result<DataRow, String> {
        let typed = self.fields[1].trim();
        let element = Element::from_symbol(typed)
            .ok_or_else(|| format!("“{typed}” is not an element symbol"))?;
        let mut position = [0.0; 3];
        for (k, value) in position.iter_mut().enumerate() {
            *value = number(&self.fields[2 + k])
                .ok_or_else(|| format!("{} is not a number", ["x", "y", "z"][k]))?;
        }
        let occupancy = number(&self.fields[5])
            .filter(|o| *o > 0.0 && *o <= 1.0)
            .ok_or("The occupancy is a number over 0, at most 1")?;
        let u = self.fields[6].trim();
        let u_iso = if u.is_empty() {
            None
        } else {
            Some(number(u).filter(|u| *u >= 0.0).ok_or("U_iso is a number, 0 or more")?)
        };
        Ok(DataRow {
            label: self.fields[0].trim().to_owned(),
            element,
            position: DVec3::from(position),
            occupancy,
            u_iso,
        })
    }
}

/// The New Structure window's form.
#[derive(Debug)]
pub struct NewForm {
    pub open: bool,
    name: String,
    crystal: bool,
    cell: [f64; 6],
    group: GroupField,
}

impl Default for NewForm {
    fn default() -> Self {
        Self {
            open: false,
            name: "untitled".into(),
            crystal: true,
            cell: [5.0, 5.0, 5.0, 90.0, 90.0, 90.0],
            group: GroupField { text: "1".into(), read: None },
        }
    }
}

/// The Structure Data and New Structure windows' state.
#[derive(Debug, Default)]
pub struct DataUi {
    pub open: bool,
    /// The structure edited (the first phase), as last shown.
    structure: Option<Arc<Structure>>,
    /// Cell values typed but not applied.
    cell: Option<[f64; 6]>,
    keep_cartesian: bool,
    group: GroupField,
    row: Option<RowEdit>,
    /// Atoms of each site, counted once per structure shown.
    counts: Option<Vec<usize>>,
    pub new: NewForm,
}

impl DataUi {
    /// Shows `structure`; typing not applied yet is dropped if it changed.
    pub fn set_structure(&mut self, structure: &Arc<Structure>) {
        if self.structure.as_ref().is_some_and(|s| Arc::ptr_eq(s, structure)) {
            return;
        }
        self.structure = Some(structure.clone());
        self.cell = None;
        self.row = None;
        self.counts = None;
    }
}

/// A number as typed: a decimal (with a point or a comma), or a fraction
/// such as `1/3` or `-2/3`.
pub(super) fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    let value = match text.split_once('/') {
        Some((p, q)) => p.trim().parse::<f64>().ok()? / q.trim().parse::<f64>().ok()?,
        None => text.parse().ok()?,
    };
    value.is_finite().then_some(value)
}

/// `value` with at most `decimals` digits, without trailing zeros.
pub(super) fn short(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    let text =
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".to_owned() } else { text.to_owned() }
}

pub(super) fn warn(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).font(mono(10.5)).color(WARN));
}

fn to_array(p: &LatticeParameters) -> [f64; 6] {
    [p.a, p.b, p.c, p.alpha, p.beta, p.gamma]
}

fn to_parameters([a, b, c, alpha, beta, gamma]: [f64; 6]) -> LatticeParameters {
    LatticeParameters { a, b, c, alpha, beta, gamma }
}

/// `P m -3 m · No. 221 · 48 operations`.
fn group_text(symmetry: &DeclaredSymmetry) -> String {
    let name = symmetry.hm_symbol.as_deref().unwrap_or("unnamed group");
    let ops = symmetry.ops.len();
    let ops = if ops == 1 { "1 operation".to_owned() } else { format!("{ops} operations") };
    match symmetry.number {
        Some(n) => format!("{name} · No. {n} · {ops}"),
        None => format!("{name} · {ops}"),
    }
}

/// Why a cell does not fit the crystal system of space group `number`.
fn misfit(number: u16, p: &LatticeParameters) -> Option<String> {
    let same = |x: f64, y: f64| (x - y).abs() <= 1e-4 * x.abs().max(y.abs()).max(1.0);
    let right = |x: f64| same(x, 90.0);
    let LatticeParameters { a, b, c, alpha, beta, gamma } = *p;
    let square = right(alpha) && right(beta) && right(gamma);
    let system = CrystalSystem::from_number(number)?;
    let fits = match system {
        CrystalSystem::Triclinic => true,
        CrystalSystem::Monoclinic => {
            [alpha, beta, gamma].into_iter().filter(|&x| right(x)).count() >= 2
        }
        CrystalSystem::Orthorhombic => square,
        CrystalSystem::Tetragonal => same(a, b) && square,
        CrystalSystem::Trigonal | CrystalSystem::Hexagonal => {
            let hexagonal = same(a, b) && right(alpha) && right(beta) && same(gamma, 120.0);
            let rhombohedral = system == CrystalSystem::Trigonal
                && same(a, b)
                && same(b, c)
                && same(alpha, beta)
                && same(beta, gamma);
            hexagonal || rhombohedral
        }
        CrystalSystem::Cubic => same(a, b) && same(b, c) && square,
    };
    (!fits).then(|| format!("This cell does not fit a {} group", system.name()))
}

/// Fields for a, b, c, α, β, γ; true if one changed.
fn cell_fields(ui: &mut Ui, values: &mut [f64; 6], id: &str) -> bool {
    let mut changed = false;
    Grid::new(id).num_columns(9).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
        for row in 0..2 {
            for k in 0..3 {
                let i = 3 * row + k;
                ui.label(RichText::new(PARAMETERS[i]).font(mono(12.0)).italics().color(TEXT_MUTED));
                let (range, speed, unit) =
                    if row == 0 { (0.1..=1000.0, 0.01, "Å") } else { (1.0..=179.0, 0.1, "°") };
                changed |=
                    widgets::number_field(ui, &mut values[i], range, speed, 4, 84.0).changed();
                ui.label(RichText::new(unit).font(mono(11.0)).color(TEXT_MUTED));
            }
            ui.end_row();
        }
    });
    changed
}

/// The space group field; the group it names, and whether Enter was
/// pressed in it.
fn group_field(
    ui: &mut Ui,
    field: &mut GroupField,
    parameters: Option<&LatticeParameters>,
    id: &str,
) -> (Option<DeclaredSymmetry>, bool) {
    let response = ui.add(
        TextEdit::singleline(&mut field.text)
            .id_salt(id)
            .hint_text("14, P 21/c or Fd-3m:1")
            .desired_width(200.0)
            .font(mono(11.5)),
    );
    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    (field.named(parameters).cloned(), enter)
}

/// What the space group field reads as.
fn group_note(ui: &mut Ui, field: &mut GroupField, parameters: Option<&LatticeParameters>) {
    let text = field.text.trim().to_owned();
    if text.is_empty() {
        return;
    }
    match field.named(parameters) {
        Some(symmetry) => note(ui, format!("→ {}", group_text(symmetry))),
        None => warn(ui, format!("No space group is called “{text}”")),
    }
}

pub fn show(ctx: &egui::Context, state: &mut UiState) {
    data_window(ctx, state);
    new_window(ctx, state);
}

fn data_window(ctx: &egui::Context, state: &mut UiState) {
    if !state.data.open {
        return;
    }
    let mut open = true;
    let UiState { data, actions, palette, edit, .. } = state;
    let element = edit.element;
    place(egui::Window::new("Structure Data"), 120.0)
        .open(&mut open)
        .resizable(false)
        .show_closable(ctx, |ui| {
            ui.set_width(WIDTH);
            let Some(structure) = data.structure.clone() else {
                note(ui, "No structure is open.");
                return;
            };
            cell_section(ui, data, actions, &structure);
            group_section(ui, data, actions, &structure);
            rows_section(ui, data, actions, &structure, palette, element);
        });
    state.data.open &= open;
}

fn cell_section(ui: &mut Ui, data: &mut DataUi, actions: &mut Vec<Action>, structure: &Structure) {
    heading(ui, "Cell");
    let Some(lattice) = structure.lattice else {
        note(ui, "A molecule has no cell.");
        return;
    };
    let current = to_array(&lattice.parameters());
    let mut values = data.cell.unwrap_or(current);
    if cell_fields(ui, &mut values, "data_cell") {
        data.cell = Some(values);
    }
    let parameters = to_parameters(values);
    let made = Lattice::from_parameters(parameters);
    match &made {
        Ok(new) => note(ui, format!("Volume {:.3} Å³", new.volume())),
        Err(error) => warn(ui, error.to_string()),
    }
    if let Some(why) =
        structure.symmetry.as_ref().and_then(|s| s.number).and_then(|n| misfit(n, &parameters))
    {
        warn(ui, why);
    }
    let changed = values != current;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let keep = widgets::segmented(
            ui,
            "data_keep",
            &[Segment::new("Keep fractional"), Segment::new("Keep Cartesian")],
            Some(usize::from(data.keep_cartesian)),
            0.0,
        );
        let hints = [
            "Atoms move with the cell; sites and space group stay",
            "Atoms stay where they are; a crystal with sites becomes P1",
        ];
        for (i, (response, hint)) in keep.into_iter().zip(hints).enumerate() {
            if response.on_hover_text(hint).clicked() {
                data.keep_cartesian = i == 1;
            }
        }
        ui.add_space(8.0);
        if widgets::outline_button(ui, "Apply", changed && made.is_ok(), 76.0).clicked() {
            actions.push(Action::SetCell { parameters, keep_fractional: !data.keep_cartesian });
            data.cell = None;
        }
        if ui.add_enabled(changed, Button::new("Reset")).clicked() {
            data.cell = None;
        }
    });
}

fn group_section(ui: &mut Ui, data: &mut DataUi, actions: &mut Vec<Action>, structure: &Structure) {
    heading(ui, "Space group");
    let Some(lattice) = structure.lattice else {
        note(ui, "A molecule has none.");
        return;
    };
    let now = structure
        .symmetry
        .as_ref()
        .filter(|s| !s.ops.is_empty())
        .map_or_else(|| "P 1 (none given)".to_owned(), group_text);
    ui.label(RichText::new(now).font(mono(11.5)).color(TEXT_STRONG));
    let parameters = lattice.parameters();
    let mut picked = None;
    ui.horizontal(|ui| {
        let (named, enter) = group_field(ui, &mut data.group, Some(&parameters), "data_group");
        let apply = widgets::outline_button(ui, "Apply", named.is_some(), 76.0).clicked();
        if apply || enter {
            picked = named;
        }
        let symmetric = build::has_space_group(structure);
        if widgets::outline_button(ui, "Reduce to P1", symmetric, 0.0)
            .on_hover_text("Keep every atom, each free")
            .clicked()
        {
            actions.push(Action::ReduceToP1);
        }
    });
    group_note(ui, &mut data.group, Some(&parameters));
    if let Some(symmetry) = picked {
        actions.push(Action::SetSpaceGroup(symmetry));
        data.group.text.clear();
    }
    note(ui, "A new group makes the atoms again from the sites listed;");
    note(ui, "sites it makes equivalent merge.");
}

/// A column of the Sites or Atoms table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Col {
    Index,
    Label,
    Element,
    Coord(usize),
    Occupancy,
    UIso,
    Count,
}

impl Col {
    /// The field of a [`RowEdit`] it is typed into, if any.
    fn field(self, sites: bool) -> Option<usize> {
        match self {
            Col::Label if sites => Some(0),
            Col::Element => Some(1),
            Col::Coord(k) => Some(2 + k),
            Col::Occupancy => Some(5),
            Col::UIso if sites => Some(6),
            _ => None,
        }
    }

    fn right(self) -> bool {
        !matches!(self, Col::Label | Col::Element)
    }
}

fn columns(sites: bool, periodic: bool) -> Vec<(Col, &'static str, f32)> {
    if sites {
        vec![
            (Col::Label, "Label", 76.0),
            (Col::Element, "El", 48.0),
            (Col::Coord(0), "x", 80.0),
            (Col::Coord(1), "y", 80.0),
            (Col::Coord(2), "z", 80.0),
            (Col::Occupancy, "Occ", 56.0),
            (Col::UIso, "Uiso", 64.0),
            (Col::Count, "Atoms", 52.0),
        ]
    } else {
        let [x, y, z] = if periodic { ["x", "y", "z"] } else { ["X Å", "Y Å", "Z Å"] };
        vec![
            (Col::Index, "#", 64.0),
            (Col::Label, "Site", 64.0),
            (Col::Element, "El", 48.0),
            (Col::Coord(0), x, 90.0),
            (Col::Coord(1), y, 90.0),
            (Col::Coord(2), z, 90.0),
            (Col::Occupancy, "Occ", 56.0),
        ]
    }
}

fn cell_text(
    structure: &Structure,
    sites: bool,
    counts: &[usize],
    col: Col,
    index: usize,
) -> String {
    if sites {
        let site = &structure.sites[index];
        return match col {
            Col::Index => (index + 1).to_string(),
            Col::Label => site.label.clone(),
            Col::Element => site.element.symbol().to_owned(),
            Col::Coord(k) => {
                site.fract.map_or_else(String::new, |f| format!("{:.5}", unsigned_zero(f[k], 5)))
            }
            Col::Occupancy => format!("{:.3}", site.occupancy),
            Col::UIso => site.u_iso.map_or_else(|| "—".to_owned(), |u| format!("{u:.4}")),
            Col::Count => counts.get(index).map_or_else(String::new, ToString::to_string),
        };
    }
    let (element, occupancy, site) = structure.atoms.species(index);
    let p = structure.atoms.positions()[index];
    match col {
        Col::Index => (index + 1).to_string(),
        Col::Label => {
            structure.sites.get(site as usize).map_or_else(String::new, |s| s.label.clone())
        }
        Col::Element => element.symbol().to_owned(),
        Col::Coord(k) => match structure.lattice {
            Some(lattice) => format!("{:.5}", unsigned_zero(lattice.to_fractional(p)[k], 5)),
            None => format!("{:.4}", unsigned_zero(p[k], 4)),
        },
        Col::Occupancy => format!("{occupancy:.3}"),
        Col::UIso | Col::Count => String::new(),
    }
}

/// The atoms of a row: a site's, or the atom.
fn row_atoms(structure: &Structure, sites: bool, index: usize) -> Vec<u32> {
    if !sites {
        return vec![index as u32];
    }
    let site = index as u32;
    let of = structure.atoms.sites();
    (0..of.len() as u32).filter(|&a| of[a as usize] == site).collect()
}

/// What typing in a row came to this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Typed {
    Typing,
    Apply,
    Cancel,
}

/// The row being typed into: fields where it can be edited.
fn edit_row(
    ui: &mut Ui,
    row: &mut RowEdit,
    columns: &[(Col, &str, f32)],
    sites: bool,
    fixed: impl Fn(Col) -> String,
) -> Typed {
    let rect = widgets::table_row(ui, ROW_HEIGHT, Some(ACCENT_TINT));
    ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(2.0, rect.height())), 0.0, ACCENT);
    let mut typed = Typed::Typing;
    let mut x = rect.left() + 8.0;
    let mut first = true;
    for &(col, _, width) in columns {
        let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
        x += width;
        let Some(field) = col.field(sites) else {
            let text = RichText::new(fixed(col)).font(mono(11.0));
            widgets::cell(ui, cell, cell.left() + 4.0, text, TEXT_MUTED);
            continue;
        };
        let edit = TextEdit::singleline(&mut row.fields[field])
            .id_salt(("data_field", field))
            .font(mono(11.0))
            .margin(vec2(3.0, 1.0));
        let response = ui.put(cell.shrink2(vec2(2.0, 1.0)), edit);
        if std::mem::take(&mut first) && row.focus {
            response.request_focus();
            row.focus = false;
        }
        if response.lost_focus() {
            ui.input(|i| {
                if i.key_pressed(Key::Enter) {
                    typed = Typed::Apply;
                } else if i.key_pressed(Key::Escape) {
                    typed = Typed::Cancel;
                }
            });
        }
    }
    typed
}

/// Sends the row typed, or says why it cannot be read.
fn apply_row(data: &mut DataUi, actions: &mut Vec<Action>) {
    let Some(row) = data.row.as_mut() else { return };
    match row.read() {
        Ok(read) => {
            actions.push(Action::SetDataRow { index: row.index, row: read });
            data.row = None;
        }
        Err(error) => row.error = Some(error),
    }
}

fn rows_section(
    ui: &mut Ui,
    data: &mut DataUi,
    actions: &mut Vec<Action>,
    structure: &Structure,
    palette: &Palette,
    element: Element,
) {
    let sites = build::lists_sites(structure);
    let periodic = structure.lattice.is_some();
    let n = if sites { structure.sites.len() } else { structure.atoms.len() };
    let title = if sites { "Sites" } else { "Atoms" };
    heading(ui, &format!("{title} · {}", group_thousands(n)));
    if sites && data.counts.is_none() {
        let mut counts = vec![0; n];
        for &site in structure.atoms.sites() {
            if let Some(count) = counts.get_mut(site as usize) {
                *count += 1;
            }
        }
        data.counts = Some(counts);
    }
    let counts = data.counts.clone().unwrap_or_default();
    let columns = columns(sites, periodic);
    let adding = data.row.as_ref().is_some_and(|r| r.index.is_none());
    let total = n + usize::from(adding);
    let mut typed = Typed::Typing;
    let mut start = None;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let header = widgets::table_row(ui, 22.0, None);
        let mut x = header.left() + 8.0;
        for &(col, title, width) in &columns {
            let rect = Rect::from_min_size(pos2(x, header.top()), vec2(width, header.height()));
            x += width;
            let text = match col {
                Col::Coord(_) if periodic => RichText::new(title).font(mono(11.0)).italics(),
                _ => caps(title, 9.5, TEXT_MUTED),
            };
            if col.right() {
                widgets::cell_right(ui, rect, rect.right() - 6.0, text, TEXT_MUTED);
            } else {
                widgets::cell(ui, rect, rect.left() + 4.0, text, TEXT_MUTED);
            }
        }
        let mut scroll = ScrollArea::vertical()
            .max_height(TABLE_HEIGHT)
            .auto_shrink([false, true])
            .id_salt("data_rows");
        if adding && data.row.as_ref().is_some_and(|r| r.focus) {
            scroll =
                scroll.vertical_scroll_offset((total as f32 * ROW_HEIGHT - TABLE_HEIGHT).max(0.0));
        }
        scroll.show_rows(ui, ROW_HEIGHT, total, |ui, range| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for index in range {
                if let Some(row) = data.row.as_mut()
                    && row.index.unwrap_or(n) == index
                {
                    let shown = row.index;
                    let text = |col: Col| match shown {
                        None => "new".to_owned(),
                        Some(i) => cell_text(structure, sites, &counts, col, i),
                    };
                    typed = edit_row(ui, row, &columns, sites, text);
                    continue;
                }
                let rect = widgets::table_row(ui, ROW_HEIGHT, None);
                let response =
                    ui.interact(rect, ui.make_persistent_id(("data_row", index)), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(rect, 0.0, HOVER);
                }
                if response.on_hover_text("Click to edit").clicked() {
                    start = Some(index);
                }
                let mut x = rect.left() + 8.0;
                for &(col, _, width) in &columns {
                    let cell = Rect::from_min_size(pos2(x, rect.top()), vec2(width, rect.height()));
                    x += width;
                    let text = RichText::new(cell_text(structure, sites, &counts, col, index))
                        .font(mono(11.0));
                    let color = match col {
                        Col::Index | Col::Count => TEXT_MUTED,
                        Col::Label | Col::Element => TEXT_STRONG,
                        _ => TEXT,
                    };
                    if col == Col::Element {
                        let element = if sites {
                            structure.sites[index].element
                        } else {
                            structure.atoms.elements()[index]
                        };
                        let [r, g, b] = palette.color(element);
                        let swatch = Rect::from_center_size(
                            pos2(cell.left() + 9.0, cell.center().y),
                            vec2(8.0, 8.0),
                        );
                        ui.painter().rect_filled(swatch, 0.0, egui::Color32::from_rgb(r, g, b));
                        widgets::cell(ui, cell, cell.left() + 20.0, text, color);
                    } else if col.right() {
                        widgets::cell_right(ui, cell, cell.right() - 6.0, text, color);
                    } else {
                        widgets::cell(ui, cell, cell.left() + 4.0, text, color);
                    }
                }
            }
        });
    });
    if let Some(index) = start {
        data.row = RowEdit::of(structure, sites, index);
        actions
            .push(Action::SelectAtoms { atoms: row_atoms(structure, sites, index), extend: false });
    }
    match typed {
        Typed::Apply => apply_row(data, actions),
        Typed::Cancel => data.row = None,
        Typed::Typing => {}
    }

    ui.add_space(6.0);
    if let Some(error) = data.row.as_ref().and_then(|r| r.error.clone()) {
        warn(ui, error);
    }
    let what = if sites { "site" } else { "atom" };
    ui.horizontal(|ui| {
        if ui.button(format!("+ Add {what}")).clicked() {
            data.row = Some(RowEdit::adding(element));
        }
        let editing = data.row.is_some();
        if ui.add_enabled(editing, Button::new("Apply")).clicked() {
            apply_row(data, actions);
        }
        if ui.add_enabled(editing, Button::new("Cancel")).clicked() {
            data.row = None;
        }
        let index = data.row.as_ref().and_then(|r| r.index);
        if ui.add_enabled(index.is_some(), Button::new(format!("Delete {what}"))).clicked()
            && let Some(index) = index
        {
            actions.push(Action::DeleteDataRow(index));
            data.row = None;
        }
    });
    note(ui, "Click a row to edit it: Enter applies, Esc cancels.");
    if periodic {
        note(ui, "Coordinates are fractional; fractions such as 1/3 work.");
    } else {
        note(ui, "Coordinates are Cartesian, in Å.");
    }
}

fn new_window(ctx: &egui::Context, state: &mut UiState) {
    if !state.data.new.open {
        return;
    }
    let mut open = true;
    let mut created = None;
    let form = &mut state.data.new;
    place(egui::Window::new("New Structure"), 100.0)
        .open(&mut open)
        .resizable(false)
        .show_closable(ctx, |ui| {
            ui.set_width(380.0);
            heading(ui, "Name");
            ui.add(TextEdit::singleline(&mut form.name).desired_width(240.0).font(mono(11.5)));
            heading(ui, "Kind");
            let kinds = widgets::segmented(
                ui,
                "new_kind",
                &[Segment::new("Molecule"), Segment::new("Crystal")],
                Some(usize::from(form.crystal)),
                96.0,
            );
            for (i, response) in kinds.into_iter().enumerate() {
                if response.clicked() {
                    form.crystal = i == 1;
                }
            }
            let mut crystal = None;
            if form.crystal {
                heading(ui, "Cell");
                cell_fields(ui, &mut form.cell, "new_cell");
                let parameters = to_parameters(form.cell);
                let lattice = Lattice::from_parameters(parameters);
                if let Err(error) = &lattice {
                    warn(ui, error.to_string());
                }
                heading(ui, "Space group");
                let (named, _) = group_field(ui, &mut form.group, Some(&parameters), "new_group");
                group_note(ui, &mut form.group, Some(&parameters));
                if let Some(why) =
                    named.as_ref().and_then(|s| s.number).and_then(|n| misfit(n, &parameters))
                {
                    warn(ui, why);
                }
                crystal = named.filter(|_| lattice.is_ok()).map(|s| (parameters, s));
                note(ui, "It starts empty: add its sites in Structure Data.");
            } else {
                note(ui, "It starts empty, with the Add tool: click in the");
                note(ui, "3D view to place atoms.");
            }
            ui.add_space(8.0);
            let ready = !form.crystal || crystal.is_some();
            if widgets::outline_button(ui, "Create", ready, 96.0).clicked() {
                let name = form.name.trim();
                let name = if name.is_empty() { "untitled" } else { name };
                created = Some(NewStructure { name: name.to_owned(), crystal });
            }
        });
    if let Some(new) = created {
        state.actions.push(Action::NewStructure(new));
        open = false;
    }
    state.data.new.open &= open;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_decimals_commas_and_fractions() {
        assert_eq!(number(" 0.25 "), Some(0.25));
        assert_eq!(number("0,5"), Some(0.5));
        assert_eq!(number("-2/3"), Some(-2.0 / 3.0));
        assert_eq!(number("1/0"), None);
        assert_eq!(number("x"), None);
        assert_eq!(short(0.250_000_1, 6), "0.25");
        assert_eq!(short(-0.000_000_1, 6), "0");
        assert_eq!(short(3.0, 4), "3");
    }

    #[test]
    fn rows_read_back_what_they_show() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let mut s = Structure::crystal("t", lattice);
        let mut site = mergen3d_core::Site::new("Fe1", Element::from_symbol("Fe").unwrap());
        site.fract = Some(DVec3::new(0.5, 0.25, 0.0));
        site.u_iso = Some(0.01);
        s.sites.push(site);
        let mut row = RowEdit::of(&s, true, 0).unwrap();
        let read = row.read().unwrap();
        assert_eq!(read.label, "Fe1");
        assert_eq!(read.position, DVec3::new(0.5, 0.25, 0.0));
        assert_eq!(read.u_iso, Some(0.01));
        row.fields[1] = "Qq".into();
        assert!(row.read().is_err());
        row.fields[1] = "fe".into();
        row.fields[5] = "1.5".into();
        assert!(row.read().is_err());
        let added = RowEdit::adding(Element::O).read().unwrap();
        assert_eq!((added.element, added.occupancy, added.u_iso), (Element::O, 1.0, None));
    }

    #[test]
    fn cells_are_checked_against_the_group() {
        let cube = LatticeParameters::cubic(4.0);
        assert!(misfit(221, &cube).is_none());
        let long = LatticeParameters { c: 6.0, ..cube };
        assert!(misfit(221, &long).is_some());
        assert!(misfit(123, &long).is_none());
        let hexagonal = LatticeParameters { gamma: 120.0, ..long };
        assert!(misfit(194, &hexagonal).is_none());
        let rhombohedral = LatticeParameters { alpha: 60.0, beta: 60.0, gamma: 60.0, ..cube };
        assert!(misfit(166, &rhombohedral).is_none());
        assert!(misfit(194, &rhombohedral).is_some());
        let monoclinic = LatticeParameters { beta: 100.0, ..long };
        assert!(misfit(14, &monoclinic).is_none());
        assert!(misfit(62, &monoclinic).is_some());
    }
}
