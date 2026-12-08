//! The Transform window (Edit › Transform…): a crystal's cell changed (a
//! supercell, any matrix, the Niggli-reduced or a standard cell) or
//! strained, the structure doped (atoms substituted or removed), cut into a
//! slab or topped with a film (see [`super::surfaces`]). Every change is an
//! edit the history can undo; the new cell is outlined in the 3D view
//! before it is applied.

use std::sync::Arc;

use egui::{
    Align2, Color32, ComboBox, Grid, Painter, Rect, RichText, Shape, Stroke, TextEdit, Ui, vec2,
};
use glam::DVec3;
use mergen3d_core::cell::{self, CellChange, MAX_ATOMS};
use mergen3d_core::doping::{self, Pick};
use mergen3d_core::{Element, Lattice, Structure};
use mergen3d_symmetry::DEFAULT_SYMPREC;
use mergen3d_symmetry::standard::{self, StandardCell, StandardOutline};

use super::close::ShowWindow;
use super::data::{number, short, warn};
use super::edit::{EditUi, Projector, TableFor};
use super::surfaces::{self, InterfaceUi, SlabUi};
use super::theme::{ACCENT, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, mono};
use super::widgets::{self, Segment};
use super::windows::{heading, note, place};
use super::{Action, UiState};
use crate::scene::group_thousands;

const WIDTH: f32 = 480.0;
/// Most copies along an axis the supercell fields allow.
const MAX_COPIES: u32 = 120;
const AXES: [&str; 3] = ["a", "b", "c"];
const NEW_AXES: [&str; 3] = ["a′", "b′", "c′"];
const VOIGT: [&str; 6] = ["εxx", "εyy", "εzz", "εyz", "εxz", "εxy"];
/// Matrices offered as buttons: name, hint, rows.
const PRESETS: [(&str, &str, [[&str; 3]; 3]); 5] = [
    ("Identity", "The cell as it is", [["1", "0", "0"], ["0", "1", "0"], ["0", "0", "1"]]),
    (
        "√2×√2 R45°",
        "Twice the cell, turned 45° about c",
        [["1", "-1", "0"], ["1", "1", "0"], ["0", "0", "1"]],
    ),
    (
        "Ortho-hex",
        "Orthohexagonal cell of a hexagonal one",
        [["1", "0", "0"], ["1", "2", "0"], ["0", "0", "1"]],
    ),
    (
        "F → P",
        "Primitive cell of a face-centred one",
        [["0", "1/2", "1/2"], ["1/2", "0", "1/2"], ["1/2", "1/2", "0"]],
    ),
    (
        "I → P",
        "Primitive cell of a body-centred one",
        [["-1/2", "1/2", "1/2"], ["1/2", "-1/2", "1/2"], ["1/2", "1/2", "-1/2"]],
    ),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Cell,
    Strain,
    Doping,
    Slab,
    Interface,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Cell, "Cell"),
    (Tab::Strain, "Strain"),
    (Tab::Doping, "Doping"),
    (Tab::Slab, "Slab"),
    (Tab::Interface, "Interface"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum CellMode {
    #[default]
    Supercell,
    Matrix,
    Reduce,
}

/// A reduction of a crystal's cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reduction {
    Niggli,
    Standard(StandardCell),
}

/// The atoms a doping chooses among.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DopeTarget {
    Selection,
    Element(Element),
    Site(u32),
}

/// How many atoms a doping changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Amount {
    Count(usize),
    Percent(f64),
}

impl Amount {
    /// The atoms it stands for among `candidates`.
    pub fn of(self, candidates: usize) -> usize {
        match self {
            Self::Count(n) => n.min(candidates),
            Self::Percent(p) => doping::count_of(p, candidates),
        }
    }
}

/// A doping: which atoms, how many, what they become (`None`: removed,
/// leaving vacancies) and how they are chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Doping {
    pub target: DopeTarget,
    pub amount: Amount,
    pub replace: Option<Element>,
    pub pick: Pick,
    pub seed: u64,
}

/// The Transform window's state.
#[derive(Debug)]
pub struct TransformUi {
    pub open: bool,
    tab: Tab,
    /// The structure edited (the first phase), as last shown, with its
    /// atoms per element and per site.
    structure: Option<Arc<Structure>>,
    elements: Vec<(Element, usize)>,
    sites: Vec<usize>,
    mode: CellMode,
    counts: [u32; 3],
    linked: bool,
    matrix: [[String; 3]; 3],
    origin: [String; 3],
    reduce: usize,
    /// The Niggli change of the structure shown.
    niggli: Option<Result<CellChange, String>>,
    /// Its primitive and conventional standard cells, as outlines.
    standards: [Option<Result<StandardOutline, String>>; 2],
    tensor: bool,
    axes: [f64; 3],
    voigt: [f64; 6],
    target: DopeTarget,
    by_percent: bool,
    count: u32,
    percent: f64,
    vacancy: bool,
    /// The element chosen atoms become.
    pub element: Option<Element>,
    spread: bool,
    seed: u32,
    new_tab: bool,
    pub slab: SlabUi,
    pub interface: InterfaceUi,
    /// The cell to outline in the 3D view: its origin and edges (Å).
    pub outline: Option<[DVec3; 4]>,
}

impl Default for TransformUi {
    fn default() -> Self {
        Self {
            open: false,
            tab: Tab::Cell,
            structure: None,
            elements: Vec::new(),
            sites: Vec::new(),
            mode: CellMode::Supercell,
            counts: [2, 2, 1],
            linked: false,
            matrix: PRESETS[0].2.map(|row| row.map(str::to_owned)),
            origin: ["0", "0", "0"].map(str::to_owned),
            reduce: 0,
            niggli: None,
            standards: [None, None],
            tensor: false,
            axes: [0.0; 3],
            voigt: [0.0; 6],
            target: DopeTarget::Selection,
            by_percent: false,
            count: 1,
            percent: 10.0,
            vacancy: false,
            element: None,
            spread: false,
            seed: 1,
            new_tab: false,
            slab: SlabUi::default(),
            interface: InterfaceUi::default(),
            outline: None,
        }
    }
}

impl TransformUi {
    /// Shows `structure`, counting its atoms per element and site once.
    pub fn set_structure(&mut self, structure: &Arc<Structure>) {
        if self.structure.as_ref().is_some_and(|s| Arc::ptr_eq(s, structure)) {
            return;
        }
        self.structure = Some(structure.clone());
        self.niggli = None;
        self.standards = [None, None];
        self.slab.forget();
        self.interface.forget();
        let mut per_z = [0_usize; 256];
        let mut sites = vec![0_usize; structure.sites.len()];
        for (element, &site) in structure.atoms.elements().iter().zip(structure.atoms.sites()) {
            per_z[element.z() as usize] += 1;
            sites[site as usize] += 1;
        }
        self.elements = Element::all()
            .filter(|e| per_z[e.z() as usize] > 0)
            .map(|e| (e, per_z[e.z() as usize]))
            .collect();
        self.sites = sites;
        let present = match self.target {
            DopeTarget::Selection => true,
            DopeTarget::Element(e) => self.elements.iter().any(|&(x, _)| x == e),
            DopeTarget::Site(i) => (i as usize) < self.sites.len(),
        };
        if !present {
            self.target = DopeTarget::Selection;
        }
    }

    /// Whether the Interface tab is showing, so needs the other tabs'
    /// crystals (see [`InterfaceUi::set_films`]).
    pub fn wants_films(&self) -> bool {
        self.open && self.tab == Tab::Interface
    }
}

pub fn show(ctx: &egui::Context, state: &mut UiState) {
    state.transform.outline = None;
    if !state.transform.open {
        return;
    }
    let mut open = true;
    let selected = state.status.selected;
    let UiState { transform, actions, edit, .. } = state;
    place(egui::Window::new("Transform"), 150.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            ui.set_width(WIDTH);
            let Some(structure) = transform.structure.clone() else {
                note(ui, "No structure is open.");
                return;
            };
            let tabs = TABS.map(|(_, name)| name);
            let active = TABS.iter().position(|&(tab, _)| tab == transform.tab).unwrap_or(0);
            if let Some(i) = widgets::underline_tabs(ui, "transform_tabs", &tabs, active) {
                transform.tab = TABS[i].0;
            }
            ui.add_space(6.0);
            let t = &mut *transform;
            match t.tab {
                Tab::Cell => cell_tab(ui, t, actions, &structure),
                Tab::Strain => strain_tab(ui, t, actions, &structure),
                Tab::Doping => doping_tab(ui, t, actions, edit, &structure, selected),
                Tab::Slab => {
                    surfaces::slab_tab(
                        ui,
                        &mut t.slab,
                        &mut t.new_tab,
                        &mut t.outline,
                        actions,
                        &structure,
                    );
                }
                Tab::Interface => surfaces::interface_tab(
                    ui,
                    &mut t.interface,
                    &mut t.new_tab,
                    &mut t.outline,
                    actions,
                    &structure,
                ),
            }
        },
    );
    state.transform.open &= open;
    if !state.transform.open {
        state.transform.outline = None;
    }
}

fn cell_tab(ui: &mut Ui, t: &mut TransformUi, actions: &mut Vec<Action>, structure: &Structure) {
    let Some(lattice) = structure.lattice else {
        note(ui, "A molecule has no cell.");
        return;
    };
    let modes = [CellMode::Supercell, CellMode::Matrix, CellMode::Reduce];
    let segments = [Segment::new("Supercell"), Segment::new("Matrix"), Segment::new("Reduce")];
    let active = modes.iter().position(|&m| m == t.mode);
    for (i, response) in
        widgets::segmented(ui, "transform_mode", &segments, active, 96.0).into_iter().enumerate()
    {
        if response.clicked() {
            t.mode = modes[i];
        }
    }
    ui.add_space(4.0);
    match t.mode {
        CellMode::Supercell => supercell_section(ui, t, actions, structure, &lattice),
        CellMode::Matrix => matrix_section(ui, t, actions, structure, &lattice),
        CellMode::Reduce => reduce_section(ui, t, actions, structure, &lattice),
    }
}

fn supercell_section(
    ui: &mut Ui,
    t: &mut TransformUi,
    actions: &mut Vec<Action>,
    structure: &Structure,
    lattice: &Lattice,
) {
    heading(ui, "Copies along a, b, c");
    ui.horizontal(|ui| {
        for axis in 0..3 {
            ui.label(RichText::new(AXES[axis]).font(mono(12.0)).italics().color(TEXT_MUTED));
            let response = widgets::count_field(ui, &mut t.counts[axis], 1..=MAX_COPIES, 52.0);
            if response.changed() && t.linked {
                t.counts = [t.counts[axis]; 3];
            }
            ui.add_space(6.0);
        }
        let link = widgets::check(ui, &mut t.linked, "a = b = c", true);
        if link.changed() && t.linked {
            t.counts = [t.counts.into_iter().max().unwrap_or(1); 3];
        }
    });
    let change = CellChange::supercell(t.counts);
    let description = cell::supercell_description(t.counts);
    if change_summary(ui, t, actions, structure, lattice, change, description) {
        t.counts = [1; 3];
    }
}

fn matrix_section(
    ui: &mut Ui,
    t: &mut TransformUi,
    actions: &mut Vec<Action>,
    structure: &Structure,
    lattice: &Lattice,
) {
    heading(ui, "New vectors in terms of a, b, c");
    let field = |ui: &mut Ui, text: &mut String| {
        let color = if number(text).is_some() { TEXT } else { WARN };
        ui.add(TextEdit::singleline(text).desired_width(64.0).font(mono(11.5)).text_color(color));
    };
    Grid::new("transform_matrix").num_columns(4).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        ui.label("");
        for axis in AXES {
            ui.label(RichText::new(axis).font(mono(12.0)).italics().color(TEXT_MUTED));
        }
        ui.end_row();
        for (row, name) in NEW_AXES.iter().enumerate() {
            ui.label(RichText::new(*name).font(mono(12.0)).italics().color(TEXT_STRONG));
            for value in &mut t.matrix[row] {
                field(ui, value);
            }
            ui.end_row();
        }
        ui.label(RichText::new("origin").font(mono(11.0)).color(TEXT_MUTED));
        for value in &mut t.origin {
            field(ui, value);
        }
        ui.end_row();
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        for (name, hint, rows) in PRESETS {
            // The monospace face has the arrow of F → P.
            let name = RichText::new(name).font(mono(11.0));
            if ui.small_button(name).on_hover_text(hint).clicked() {
                t.matrix = rows.map(|row| row.map(str::to_owned));
                t.origin = ["0", "0", "0"].map(str::to_owned);
            }
        }
    });
    note(ui, "Entries may be fractions (1/2); the origin is in fractions of a, b, c.");
    let rows: Option<Vec<f64>> = t.matrix.iter().flatten().map(|s| number(s)).collect();
    let origin: Option<Vec<f64>> = t.origin.iter().map(|s| number(s)).collect();
    let (Some(rows), Some(origin)) = (rows, origin) else {
        warn(ui, "Every entry must be a number or a fraction");
        return;
    };
    let change = CellChange {
        matrix: std::array::from_fn(|i| std::array::from_fn(|j| rows[3 * i + j])),
        origin: DVec3::from_slice(&origin),
    };
    if change_summary(ui, t, actions, structure, lattice, change, "Transform cell".into()) {
        t.matrix = PRESETS[0].2.map(|row| row.map(str::to_owned));
        t.origin = ["0", "0", "0"].map(str::to_owned);
    }
}

fn reduce_section(
    ui: &mut Ui,
    t: &mut TransformUi,
    actions: &mut Vec<Action>,
    structure: &Structure,
    lattice: &Lattice,
) {
    let segments =
        [Segment::new("Niggli"), Segment::new("Primitive"), Segment::new("Conventional")];
    let hints = [
        "The cell with the shortest edges for the same lattice",
        "The primitive cell of the standard setting of the space group found",
        "The conventional cell of the standard setting of the space group found",
    ];
    let responses = widgets::segmented(ui, "transform_reduce", &segments, Some(t.reduce), 96.0);
    for (i, (response, hint)) in responses.into_iter().zip(hints).enumerate() {
        if response.on_hover_text(hint).clicked() {
            t.reduce = i;
        }
    }
    ui.add_space(4.0);
    match t.reduce {
        0 => {
            let niggli = t
                .niggli
                .get_or_insert_with(|| standard::niggli_change(lattice).map_err(|e| e.to_string()))
                .clone();
            match niggli {
                Ok(change) if change.is_identity() => {
                    note(ui, "The cell is Niggli-reduced already.");
                }
                Ok(change) => {
                    note(ui, "Same lattice, shortest edges; the result is P1.");
                    let description = "Niggli-reduce cell".to_owned();
                    change_summary(ui, t, actions, structure, lattice, change, description);
                }
                Err(error) => warn(ui, error),
            }
        }
        k => {
            let kind = if k == 1 { StandardCell::Primitive } else { StandardCell::Conventional };
            note(ui, format!("The {} cell of the standard setting, found with a", kind.name()));
            note(
                ui,
                format!(
                    "tolerance of {DEFAULT_SYMPREC} Å. It keeps the space group, with its sites;"
                ),
            );
            note(ui, "labels, per-atom columns and displacements come along.");
            let found = t.standards[k - 1]
                .get_or_insert_with(|| {
                    standard::standard_outline(structure, DEFAULT_SYMPREC, kind)
                        .map_err(|e| e.to_string())
                })
                .clone();
            ui.add_space(4.0);
            let ok = match found {
                Ok(found) => {
                    let [a, b, c] = found.edges;
                    match Lattice::new(a, b, c) {
                        Ok(new) => parameters(ui, &new),
                        Err(error) => warn(ui, error.to_string()),
                    }
                    note(
                        ui,
                        format!(
                            "Space group No. {} · atoms {} → {} (before refinement)",
                            found.number,
                            group_thousands(structure.atoms.len()),
                            group_thousands(found.atoms),
                        ),
                    );
                    t.outline = Some([found.origin, a, b, c]);
                    true
                }
                Err(error) => {
                    warn(ui, error);
                    false
                }
            };
            apply_row(ui, &mut t.new_tab, actions, ok, |new_tab| Action::ReduceCell {
                reduction: Reduction::Standard(kind),
                new_tab,
            });
        }
    }
}

/// The new cell a change makes, outlined in the 3D view, and the Apply row;
/// whether Apply was pressed.
fn change_summary(
    ui: &mut Ui,
    t: &mut TransformUi,
    actions: &mut Vec<Action>,
    structure: &Structure,
    lattice: &Lattice,
    change: CellChange,
    description: String,
) -> bool {
    let det = change.determinant();
    let expected = change.expected_atoms(structure.atoms.len());
    let mut ok = !change.is_identity();
    ui.add_space(4.0);
    match change.lattice(lattice) {
        Ok(new) if det > 1e-9 => {
            parameters(ui, &new);
            note(
                ui,
                format!(
                    "Volume {:.3} Å³ (× {}) · atoms {} → {}",
                    new.volume(),
                    short(det, 4),
                    group_thousands(structure.atoms.len()),
                    group_thousands(expected.round() as usize),
                ),
            );
            t.outline = Some(outline(lattice.to_cartesian(change.origin), &new));
        }
        _ => {
            warn(ui, "The determinant must be positive: a right-handed cell with a volume");
            ok = false;
        }
    }
    if expected > MAX_ATOMS as f64 + 0.5 {
        warn(ui, format!("That is more than the limit of {} atoms", group_thousands(MAX_ATOMS)));
        ok = false;
    }
    if !change.is_integral() {
        note(ui, "A fractional matrix: copies that land on each other merge, and the");
        note(ui, "structure must repeat with the new translations.");
    }
    apply_row(ui, &mut t.new_tab, actions, ok, |new_tab| Action::ChangeCell {
        change,
        description,
        new_tab,
    })
}

fn strain_tab(ui: &mut Ui, t: &mut TransformUi, actions: &mut Vec<Action>, structure: &Structure) {
    let Some(lattice) = structure.lattice else {
        note(ui, "A molecule has no cell.");
        return;
    };
    let segments = [Segment::new("Along a, b, c"), Segment::new("Tensor")];
    let responses =
        widgets::segmented(ui, "transform_strain", &segments, Some(usize::from(t.tensor)), 120.0);
    for (i, response) in responses.into_iter().enumerate() {
        if response.clicked() {
            t.tensor = i == 1;
        }
    }
    ui.add_space(4.0);
    let (made, description, zero) = if t.tensor {
        heading(ui, "Cartesian strain tensor, %");
        Grid::new("transform_voigt").num_columns(9).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
            for row in 0..2 {
                for k in 0..3 {
                    let i = 3 * row + k;
                    ui.label(RichText::new(VOIGT[i]).font(mono(11.5)).italics().color(TEXT_MUTED));
                    widgets::number_field(ui, &mut t.voigt[i], -50.0..=50.0, 0.05, 3, 72.0);
                    ui.label(RichText::new("%").font(mono(11.0)).color(TEXT_MUTED));
                }
                ui.end_row();
            }
        });
        note(ui, "Tensor components: a shear angle γ needs γ/2. Each cell vector v");
        note(ui, "becomes (I + ε) v.");
        let zero = t.voigt.iter().all(|&v| v == 0.0);
        (cell::strained_tensor(&lattice, t.voigt), "Strain cell (tensor)".to_owned(), zero)
    } else {
        heading(ui, "Lengthen a, b, c by, %");
        ui.horizontal(|ui| {
            for axis in 0..3 {
                ui.label(
                    RichText::new(format!("ε{}", AXES[axis]))
                        .font(mono(11.5))
                        .italics()
                        .color(TEXT_MUTED),
                );
                widgets::number_field(ui, &mut t.axes[axis], -50.0..=50.0, 0.05, 3, 72.0);
                ui.label(RichText::new("%").font(mono(11.0)).color(TEXT_MUTED));
                ui.add_space(6.0);
            }
        });
        note(ui, "Angles stay.");
        let zero = t.axes.iter().all(|&v| v == 0.0);
        (cell::strained_axes(&lattice, t.axes), cell::strain_description(t.axes), zero)
    };
    note(ui, "Atoms keep their fractional coordinates; a space group the new");
    note(ui, "cell no longer fits becomes P1.");
    ui.add_space(4.0);
    match made {
        Ok(new) => {
            parameters(ui, &new);
            let change = (new.volume() / lattice.volume() - 1.0) * 100.0;
            let sign = if change >= 0.0 { "+" } else { "−" };
            note(ui, format!("Volume {:.3} Å³ ({sign}{}%)", new.volume(), short(change.abs(), 3)));
            t.outline = Some(outline(DVec3::ZERO, &new));
            if ui.add_enabled(!zero, egui::Button::new("Reset")).clicked() {
                t.axes = [0.0; 3];
                t.voigt = [0.0; 6];
            }
            let applied = apply_row(ui, &mut t.new_tab, actions, !zero, |new_tab| {
                Action::StrainCell { lattice: new, description, new_tab }
            });
            if applied {
                t.axes = [0.0; 3];
                t.voigt = [0.0; 6];
            }
        }
        Err(error) => warn(ui, error.to_string()),
    }
}

fn doping_tab(
    ui: &mut Ui,
    t: &mut TransformUi,
    actions: &mut Vec<Action>,
    edit: &mut EditUi,
    structure: &Structure,
    selected: usize,
) {
    heading(ui, "Choose among");
    let mut options: Vec<(DopeTarget, String, usize)> = vec![(
        DopeTarget::Selection,
        format!("Selected atoms ({})", group_thousands(selected)),
        selected,
    )];
    for &(element, n) in &t.elements {
        options.push((
            DopeTarget::Element(element),
            format!("All {} ({})", element.symbol(), group_thousands(n)),
            n,
        ));
    }
    // Sites, when some element has several.
    if structure.sites.len() > t.elements.len() {
        for (i, site) in structure.sites.iter().enumerate() {
            let n = t.sites.get(i).copied().unwrap_or(0);
            if n > 0 {
                options.push((
                    DopeTarget::Site(i as u32),
                    format!("Site {} ({})", site.label, group_thousands(n)),
                    n,
                ));
            }
        }
    }
    let (label, candidates) =
        options.iter().find(|o| o.0 == t.target).map_or((String::new(), 0), |o| (o.1.clone(), o.2));
    ComboBox::from_id_salt("transform_target").width(240.0).selected_text(label).show_ui(
        ui,
        |ui| {
            for (target, label, _) in &options {
                ui.selectable_value(&mut t.target, *target, label);
            }
        },
    );

    heading(ui, "How many");
    let amount = ui
        .horizontal(|ui| {
            let segments = [Segment::new("Count"), Segment::new("Percent")];
            let responses = widgets::segmented(
                ui,
                "transform_amount",
                &segments,
                Some(usize::from(t.by_percent)),
                72.0,
            );
            for (i, response) in responses.into_iter().enumerate() {
                if response.clicked() {
                    t.by_percent = i == 1;
                }
            }
            ui.add_space(6.0);
            let amount = if t.by_percent {
                widgets::number_field(ui, &mut t.percent, 0.0..=100.0, 0.1, 2, 72.0);
                ui.label(RichText::new("%").font(mono(11.0)).color(TEXT_MUTED));
                Amount::Percent(t.percent)
            } else {
                widgets::count_field(ui, &mut t.count, 1..=MAX_ATOMS as u32, 72.0);
                Amount::Count(t.count as usize)
            };
            let n = amount.of(candidates);
            ui.label(
                RichText::new(format!(
                    "→ {} of {}",
                    group_thousands(n),
                    group_thousands(candidates)
                ))
                .font(mono(11.0))
                .color(TEXT_MUTED),
            );
            amount
        })
        .inner;

    heading(ui, "They become");
    ui.horizontal(|ui| {
        let segments = [Segment::new("Element"), Segment::new("Vacancy")];
        let responses = widgets::segmented(
            ui,
            "transform_become",
            &segments,
            Some(usize::from(t.vacancy)),
            72.0,
        );
        for (i, response) in responses.into_iter().enumerate() {
            if response.clicked() {
                t.vacancy = i == 1;
            }
        }
        ui.add_space(6.0);
        if !t.vacancy {
            let text = t
                .element
                .map_or_else(|| "Pick…".to_owned(), |e| format!("{}  ({})", e.symbol(), e.name()));
            if ui
                .button(RichText::new(text).font(mono(11.5)))
                .on_hover_text("Pick from the periodic table")
                .clicked()
            {
                edit.table = Some(TableFor::Dope);
            }
        }
    });

    heading(ui, "Chosen");
    ui.horizontal(|ui| {
        let segments = [Segment::new("Random"), Segment::new("Spread")];
        let hints = [
            "At random; the same seed picks the same atoms",
            "Each next atom farthest from those picked (through the periodic images)",
        ];
        let responses =
            widgets::segmented(ui, "transform_pick", &segments, Some(usize::from(t.spread)), 72.0);
        for (i, (response, hint)) in responses.into_iter().zip(hints).enumerate() {
            if response.on_hover_text(hint).clicked() {
                t.spread = i == 1;
            }
        }
        ui.add_space(10.0);
        ui.label(RichText::new("seed").font(mono(11.0)).color(TEXT_MUTED));
        widgets::count_field(ui, &mut t.seed, 0..=u32::MAX, 92.0);
        if ui.small_button("New").on_hover_text("Another seed").clicked() {
            let mut rng = doping::SplitMix64::new(u64::from(t.seed));
            t.seed = (rng.next_u64() >> 32) as u32;
        }
    });
    if t.spread {
        note(ui, "The first atom comes from the seed; ties go to the lower number.");
    }

    let doping = Doping {
        target: t.target,
        amount,
        replace: if t.vacancy { None } else { t.element },
        pick: if t.spread { Pick::Spread } else { Pick::Random },
        seed: u64::from(t.seed),
    };
    let n = amount.of(candidates);
    let ready = n > 0 && (t.vacancy || t.element.is_some());
    if candidates == 0 {
        warn(ui, "Select the atoms to choose among, or pick an element or site");
    } else if !t.vacancy && t.element.is_none() {
        warn(ui, "Pick the element they become");
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if widgets::outline_button(ui, "Preview", n > 0, 84.0)
            .on_hover_text("Select the atoms this would change")
            .clicked()
        {
            actions.push(Action::PreviewDoping(doping));
        }
        if widgets::outline_button(ui, "Apply", ready, 84.0).clicked() {
            actions.push(Action::ApplyDoping { doping, new_tab: t.new_tab });
        }
        widgets::check(ui, &mut t.new_tab, "New tab", true)
            .on_hover_text("Open the result in a new tab");
    });
    note(ui, "A crystal with a space group becomes P1; changed atoms form a new site.");
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .button("Sort atoms by element")
            .on_hover_text("One POSCAR block per element, dopants last; atom numbers change")
            .clicked()
        {
            actions.push(Action::SortAtoms);
        }
        note(ui, "POSCAR writes atoms in their order.");
    });
}

/// a′ b′ c′ and α′ β′ γ′ of a new cell.
pub(super) fn parameters(ui: &mut Ui, lattice: &Lattice) {
    let p = lattice.parameters();
    let text = format!(
        "a′ {}  b′ {}  c′ {} Å   α′ {}  β′ {}  γ′ {}°",
        short(p.a, 4),
        short(p.b, 4),
        short(p.c, 4),
        short(p.alpha, 3),
        short(p.beta, 3),
        short(p.gamma, 3)
    );
    ui.label(RichText::new(text).font(mono(11.0)).color(TEXT_STRONG));
}

/// The Apply button, enabled if `ok`, and the New tab switch; whether
/// Apply was pressed.
pub(super) fn apply_row(
    ui: &mut Ui,
    new_tab: &mut bool,
    actions: &mut Vec<Action>,
    ok: bool,
    action: impl FnOnce(bool) -> Action,
) -> bool {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let applied = widgets::outline_button(ui, "Apply", ok, 84.0).clicked();
        if applied {
            actions.push(action(*new_tab));
        }
        widgets::check(ui, new_tab, "New tab", true).on_hover_text("Open the result in a new tab");
        applied
    })
    .inner
}

fn outline(origin: DVec3, lattice: &Lattice) -> [DVec3; 4] {
    let [a, b, c] = lattice.vectors();
    [origin, a, b, c]
}

/// Outlines the new cell of the open Transform window with dashed edges.
pub fn draw(painter: &Painter, state: &UiState, view: Rect) {
    let Some([origin, a, b, c]) = state.transform.outline else { return };
    let projector = Projector::new(&state.camera, view);
    let corner =
        |i: usize| origin + a * (i & 1) as f64 + b * (i >> 1 & 1) as f64 + c * (i >> 2 & 1) as f64;
    let halo = Stroke::new(3.5, Color32::from_black_alpha(170));
    let line = Stroke::new(1.5, ACCENT);
    for i in 0..8 {
        for bit in [1, 2, 4] {
            if i & bit != 0 {
                continue;
            }
            let (Some(p), Some(q)) = (projector.point(corner(i)), projector.point(corner(i | bit)))
            else {
                continue;
            };
            painter.extend(Shape::dashed_line(&[p, q], halo, 7.0, 4.0));
            painter.extend(Shape::dashed_line(&[p, q], line, 7.0, 4.0));
        }
    }
    for (k, edge) in [a, b, c].into_iter().enumerate() {
        if let Some(tip) = projector.point(origin + edge * 1.04) {
            painter.text(tip, Align2::CENTER_CENTER, NEW_AXES[k], mono(12.0), ACCENT);
        }
    }
}
