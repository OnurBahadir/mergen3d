//! The Transform window's Slab and Interface tabs: a crystal cut into a
//! slab along a plane (with its terminations listed), and a film stacked on
//! it in matched supercells. Both outline what they will make in the 3D
//! view; the result replaces the crystal or opens in a new tab.

use std::sync::Arc;

use egui::{ComboBox, RichText, ScrollArea, TextEdit, Ui, vec2};
use glam::DVec3;
use mergen3d_core::cell::MAX_ATOMS;
use mergen3d_core::interface::{self, InterfaceSpec, Match, MatchOptions, StrainOn};
use mergen3d_core::surface::{self, SlabSpec, SurfaceCut, Thickness};
use mergen3d_core::{Lattice, Structure};

use super::Action;
use super::data::{short, warn};
use super::theme::{TEXT, TEXT_MUTED, TEXT_STRONG, WARN, mono};
use super::transform::{apply_row, parameters};
use super::widgets::{self, Segment};
use super::windows::{heading, note};
use crate::scene::group_thousands;

/// Largest slab whose details are worked out as the fields change.
const PREVIEW_ATOMS: usize = 200_000;
/// A dipole (e·Å per cell) worth a warning.
const DIPOLE_WARNING: f64 = 0.1;
/// Most copies of the slab's cell along a′ or b′.
const MAX_REPEAT: u32 = 40;
/// Most oriented unit cells stacked.
const MAX_LAYERS: u32 = 200;

/// Something worked out once for the fields as they are, or why not.
type Worked<T> = Result<Arc<T>, String>;

/// What a slab would be like, without its atoms.
#[derive(Clone, Debug)]
struct SlabPreview {
    atoms: usize,
    layers: u32,
    planes: usize,
    trimmed: usize,
    thickness: f64,
    vacuum: f64,
    area: f64,
    lattice: Lattice,
    bottom: String,
    top: String,
    stoichiometric: bool,
    dipole: Option<f64>,
    fixed: usize,
}

/// The Slab tab's fields and what they last gave.
#[derive(Debug)]
pub struct SlabUi {
    miller: String,
    by_angstrom: bool,
    layers: u32,
    angstrom: f64,
    spec: SlabSpec,
    /// The surface analysis for the indices last read.
    cut: Option<([i32; 3], Worked<SurfaceCut>)>,
    preview: Option<(SlabSpec, Result<SlabPreview, String>)>,
}

impl Default for SlabUi {
    fn default() -> Self {
        Self {
            miller: "1 0 0".into(),
            by_angstrom: false,
            layers: 4,
            angstrom: 10.0,
            spec: SlabSpec::default(),
            cut: None,
            preview: None,
        }
    }
}

impl SlabUi {
    /// Forgets what was worked out for the previous structure.
    pub fn forget(&mut self) {
        self.cut = None;
        self.preview = None;
    }
}

/// The Interface tab's fields and the matches last found.
#[derive(Debug)]
pub struct InterfaceUi {
    /// Crystals of the other tabs: document, tab name, structure.
    films: Vec<(usize, String, Arc<Structure>)>,
    /// The document the film comes from.
    film: Option<usize>,
    /// Length tolerance in %.
    length: f64,
    options: MatchOptions,
    spec: InterfaceSpec,
    /// Matches for a film (its address) and the options they were found with.
    found: Option<(usize, MatchOptions, Worked<Vec<Match>>)>,
    chosen: usize,
}

impl Default for InterfaceUi {
    fn default() -> Self {
        let options = MatchOptions::default();
        Self {
            films: Vec::new(),
            film: None,
            length: options.length_tolerance * 100.0,
            options,
            spec: InterfaceSpec::default(),
            found: None,
            chosen: 0,
        }
    }
}

impl InterfaceUi {
    pub fn forget(&mut self) {
        self.found = None;
    }

    /// The crystals of the other open tabs, offered as films.
    pub fn set_films(&mut self, films: Vec<(usize, String, Arc<Structure>)>) {
        self.films = films;
        if self.film.is_none_or(|d| !self.films.iter().any(|f| f.0 == d)) {
            self.film = self.films.first().map(|f| f.0);
        }
    }
}

pub(super) fn slab_tab(
    ui: &mut Ui,
    s: &mut SlabUi,
    new_tab: &mut bool,
    outline: &mut Option<[DVec3; 4]>,
    actions: &mut Vec<Action>,
    structure: &Structure,
) {
    if structure.lattice.is_none() {
        note(ui, "A molecule has no planes to cut along.");
        return;
    }
    heading(ui, "Plane");
    let hkl = ui
        .horizontal(|ui| {
            let parsed = surface::parse_miller(&s.miller);
            let color = if parsed.is_ok() { TEXT } else { WARN };
            ui.add(
                TextEdit::singleline(&mut s.miller)
                    .desired_width(110.0)
                    .font(mono(12.0))
                    .text_color(color)
                    .hint_text("h k l"),
            )
            .on_hover_text("Miller indices of the current cell: 1 1 0, 1-10, (111), or h k i l");
            for preset in ["1 0 0", "1 1 0", "1 1 1"] {
                let label =
                    RichText::new(format!("({})", preset.replace(' ', ""))).font(mono(11.0));
                if ui.small_button(label).clicked() {
                    s.miller = preset.into();
                }
            }
            parsed
        })
        .inner;
    let hkl = match hkl {
        Ok(hkl) => hkl,
        Err(_) if s.miller.trim().is_empty() => {
            note(ui, "Type the plane's Miller indices, or pick one.");
            return;
        }
        Err(error) => {
            warn(ui, capitalized(&error.to_string()));
            return;
        }
    };
    if s.cut.as_ref().is_none_or(|(h, _)| *h != hkl) {
        let made = surface::cut(structure, hkl).map(Arc::new).map_err(|e| e.to_string());
        if let Ok(cut) = &made {
            // A termination with matching faces first, if there is one.
            s.spec.termination = cut.terminations.iter().position(|t| !t.faces_differ).unwrap_or(0);
        }
        s.cut = Some((hkl, made));
        s.preview = None;
    }
    let cut = match &s.cut {
        Some((_, Ok(cut))) => cut.clone(),
        Some((_, Err(error))) => {
            warn(ui, capitalized(error));
            return;
        }
        None => return,
    };
    let orientation = &cut.orientation;
    let [u, v, _] = orientation.vectors(&structure.lattice.expect("a crystal"));
    let gamma = u.angle_between(v).to_degrees();
    note(
        ui,
        format!(
            "{} · d {} Å · {} atoms per layer · a′ {}  b′ {} Å  γ′ {}°",
            surface::miller_text(orientation.hkl),
            short(orientation.spacing, 4),
            group_thousands(cut.unit.atoms.len()),
            short(u.length(), 4),
            short(v.length(), 4),
            short(gamma, 2),
        ),
    );
    if orientation.hkl != hkl {
        note(ui, "The indices had a common factor; the plane is the same.");
    }

    heading(ui, "Thickness and vacuum");
    ui.horizontal(|ui| {
        let segments = [Segment::new("Layers"), Segment::new("Å")];
        let responses = widgets::segmented(
            ui,
            "slab_thickness",
            &segments,
            Some(usize::from(s.by_angstrom)),
            56.0,
        );
        for (i, response) in responses.into_iter().enumerate() {
            if response.clicked() {
                s.by_angstrom = i == 1;
            }
        }
        if s.by_angstrom {
            widgets::number_field(ui, &mut s.angstrom, 0.1..=500.0, 0.1, 2, 64.0)
                .on_hover_text("At least this thick: whole layers of d each");
            let n = cut.layers_for(Thickness::Angstrom(s.angstrom));
            muted(ui, format!("→ {n} {}", if n == 1 { "layer" } else { "layers" }));
        } else {
            widgets::count_field(ui, &mut s.layers, 1..=MAX_LAYERS, 52.0)
                .on_hover_text("Oriented unit cells, d thick each");
            muted(ui, format!("→ {} Å", short(f64::from(s.layers) * orientation.spacing, 2)));
        }
        ui.add_space(12.0);
        muted(ui, "vacuum".into());
        widgets::number_field(ui, &mut s.spec.vacuum, 0.0..=200.0, 0.1, 1, 60.0)
            .on_hover_text("Empty space between the top face and the image of the bottom one");
        muted(ui, "Å".into());
    });
    s.spec.thickness =
        if s.by_angstrom { Thickness::Angstrom(s.angstrom) } else { Thickness::Layers(s.layers) };

    heading(ui, "Termination  (top | bottom)");
    for (i, termination) in cut.terminations.iter().enumerate() {
        let hint = if termination.faces_differ { "faces differ" } else { "matching faces" };
        let row = widgets::radio_row(ui, s.spec.termination == i, &termination.label(), hint, true);
        if row.clicked() {
            s.spec.termination = i;
        }
    }
    ui.horizontal(|ui| {
        widgets::check(ui, &mut s.spec.same_faces, "Same faces", true)
            .on_hover_text("Trim planes off the top until it matches the bottom face");
        ui.add_space(10.0);
        widgets::check(ui, &mut s.spec.at_bottom, "At the bottom of the cell", true)
            .on_hover_text("Vacuum above the slab instead of on both sides");
    });

    heading(ui, "Size and fixed atoms");
    ui.horizontal(|ui| {
        muted(ui, "a′ × b′".into());
        widgets::count_field(ui, &mut s.spec.repeat[0], 1..=MAX_REPEAT, 44.0);
        muted(ui, "×".into());
        widgets::count_field(ui, &mut s.spec.repeat[1], 1..=MAX_REPEAT, 44.0);
        ui.add_space(12.0);
        muted(ui, "fix bottom".into());
        let most = cut.layers_for(s.spec.thickness);
        s.spec.fix_bottom = s.spec.fix_bottom.min(most);
        widgets::count_field(ui, &mut s.spec.fix_bottom, 0..=most, 44.0)
            .on_hover_text("Fix every atom of this many bottom layers (selective dynamics)");
        muted(ui, if s.spec.fix_bottom == 1 { "layer" } else { "layers" }.into());
    });

    let expected = cut.atom_count(&s.spec);
    *outline = Some(cut.outline(&s.spec));
    ui.add_space(4.0);
    let mut ok = true;
    if expected > MAX_ATOMS {
        warn(ui, format!("That is more than the limit of {} atoms", group_thousands(MAX_ATOMS)));
        ok = false;
    } else if expected > PREVIEW_ATOMS {
        note(ui, format!("{} atoms (worked out on Apply).", group_thousands(expected)));
    } else {
        if s.preview.as_ref().is_none_or(|(spec, _)| *spec != s.spec) {
            let made = cut.slab(&s.spec).map(|slab| preview_of(&slab)).map_err(|e| e.to_string());
            s.preview = Some((s.spec, made));
        }
        match &s.preview {
            Some((_, Ok(p))) => slab_summary(ui, p),
            Some((_, Err(error))) => {
                warn(ui, capitalized(error));
                ok = false;
            }
            None => {}
        }
    }
    let spec = s.spec;
    let in_place = !*new_tab;
    if apply_row(ui, new_tab, actions, ok, |new_tab| Action::MakeSlab { hkl, spec, new_tab })
        && in_place
    {
        // The crystal is now the slab: its cell has other planes.
        s.miller.clear();
    }
    note(ui, "The slab is P1, a′ along x and the normal along z; per-atom columns");
    note(ui, "come along.");
}

fn preview_of(slab: &surface::Slab) -> SlabPreview {
    SlabPreview {
        atoms: slab.structure.atoms.len(),
        layers: slab.layers,
        planes: slab.planes,
        trimmed: slab.trimmed,
        thickness: slab.thickness,
        vacuum: slab.vacuum,
        area: slab.area,
        lattice: slab.structure.lattice.expect("a slab has a cell"),
        bottom: slab.bottom.clone(),
        top: slab.top.clone(),
        stoichiometric: slab.stoichiometric,
        dipole: slab.dipole,
        fixed: slab.fixed,
    }
}

fn slab_summary(ui: &mut Ui, p: &SlabPreview) {
    parameters(ui, &p.lattice);
    note(
        ui,
        format!(
            "{} atoms · {} layers, {} planes · {} Å thick · vacuum {} Å · area {} Å²",
            group_thousands(p.atoms),
            p.layers,
            p.planes,
            short(p.thickness, 2),
            short(p.vacuum, 2),
            short(p.area, 2),
        ),
    );
    let faces = format!("Faces: top {} | bottom {}", p.top, p.bottom);
    ui.label(RichText::new(faces).font(mono(11.0)).color(TEXT_STRONG));
    let mut facts = Vec::new();
    if p.trimmed > 0 {
        let unit = if p.trimmed == 1 { "plane" } else { "planes" };
        facts.push(format!("{} {unit} trimmed off the top", p.trimmed));
    }
    if p.fixed > 0 {
        facts.push(format!("{} atoms fixed", group_thousands(p.fixed)));
    }
    if !facts.is_empty() {
        note(ui, facts.join(" · "));
    }
    if !p.stoichiometric {
        warn(ui, "Not stoichiometric: the composition differs from the bulk's");
    }
    match p.dipole {
        Some(dipole) if dipole.abs() > DIPOLE_WARNING => {
            warn(
                ui,
                format!("Polar: a dipole of {} e·Å per cell along the normal.", short(dipole, 2)),
            );
            warn(ui, "Try Same faces, another termination, or a dipole correction.");
        }
        Some(_) => note(ui, "No dipole across the slab (from the oxidation states)."),
        None => note(ui, "The dipole needs an oxidation state on every site."),
    }
}

pub(super) fn interface_tab(
    ui: &mut Ui,
    f: &mut InterfaceUi,
    new_tab: &mut bool,
    outline: &mut Option<[DVec3; 4]>,
    actions: &mut Vec<Action>,
    structure: &Structure,
) {
    let Some(lattice) = structure.lattice else {
        note(ui, "A molecule has no face to grow a film on.");
        return;
    };
    note(ui, "The crystal shown is the substrate; the film comes from another tab.");
    note(ui, "Both faces are the a–b planes of their cells: make slabs first.");
    heading(ui, "Film");
    if f.films.is_empty() {
        warn(ui, "Open the film's crystal in another tab");
        return;
    }
    let name = |d: Option<usize>| {
        f.films.iter().find(|x| Some(x.0) == d).map_or(String::new(), |x| x.1.clone())
    };
    let mut film = f.film;
    ComboBox::from_id_salt("interface_film").width(260.0).selected_text(name(film)).show_ui(
        ui,
        |ui| {
            for (document, name, _) in &f.films {
                ui.selectable_value(&mut film, Some(*document), name);
            }
        },
    );
    f.film = film;
    let Some((_, _, film)) = f.films.iter().find(|x| Some(x.0) == f.film).cloned() else {
        return;
    };

    heading(ui, "Search");
    ui.horizontal(|ui| {
        muted(ui, "area ≤".into());
        widgets::number_field(ui, &mut f.options.max_area, 1.0..=10_000.0, 1.0, 0, 64.0)
            .on_hover_text("Largest matched substrate cell");
        muted(ui, "Å²".into());
        ui.add_space(8.0);
        muted(ui, "lengths".into());
        widgets::number_field(ui, &mut f.length, 0.0..=20.0, 0.05, 2, 56.0)
            .on_hover_text("Largest length mismatch");
        muted(ui, "%".into());
        ui.add_space(8.0);
        muted(ui, "angle".into());
        widgets::number_field(ui, &mut f.options.angle_tolerance, 0.0..=20.0, 0.05, 2, 52.0)
            .on_hover_text("Largest angle mismatch");
        muted(ui, "°".into());
    });
    f.options.length_tolerance = f.length / 100.0;
    let address = Arc::as_ptr(&film) as usize;
    let stale = f.found.as_ref().is_none_or(|(a, o, _)| *a != address || *o != f.options);
    if stale {
        let found = interface::find_matches(structure, &film, &f.options)
            .map(Arc::new)
            .map_err(|e| e.to_string());
        f.found = Some((address, f.options, found));
        f.chosen = 0;
    }
    let matches = match &f.found {
        Some((_, _, Ok(matches))) => matches.clone(),
        Some((_, _, Err(error))) => {
            warn(ui, capitalized(error));
            return;
        }
        None => return,
    };
    if matches.is_empty() {
        warn(ui, "No match: allow a larger area or more strain");
        return;
    }
    f.chosen = f.chosen.min(matches.len() - 1);
    let header = format!(
        "{:>7} {:>8} {:>7} {:>7} {:>6} {:>6}  {}",
        "atoms", "area Å²", "εa′ %", "εb′ %", "Δγ °", "twist", "cells"
    );
    ui.label(RichText::new(header).font(mono(10.5)).color(TEXT_MUTED));
    ScrollArea::vertical().id_salt("interface_matches").max_height(150.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        for (i, m) in matches.iter().enumerate() {
            let (sub, film) = m.multiples();
            let row = format!(
                "{:>7} {:>8} {:>7} {:>7} {:>6} {:>6}  {sub} : {film}",
                group_thousands(m.atoms),
                format!("{:.1}", m.area),
                signed(m.strain[0] * 100.0),
                signed(m.strain[1] * 100.0),
                signed(m.strain[2]),
                format!("{:.1}", m.twist),
            );
            let text = RichText::new(row).font(mono(10.5));
            if ui.selectable_label(i == f.chosen, text).clicked() {
                f.chosen = i;
            }
        }
    });
    let found = matches[f.chosen];
    let [a, b, c] = lattice.vectors();
    let m = found.substrate;
    let along = |row: [i32; 2]| a * f64::from(row[0]) + b * f64::from(row[1]);
    *outline = Some([DVec3::ZERO, along(m[0]), along(m[1]), c]);

    heading(ui, "Stacking");
    ui.horizontal(|ui| {
        muted(ui, "strain".into());
        let sides = [StrainOn::Film, StrainOn::Substrate, StrainOn::Both];
        let segments = [Segment::new("Film"), Segment::new("Substrate"), Segment::new("Both")];
        let active = sides.iter().position(|&x| x == f.spec.strain);
        let hints = [
            "The film takes the substrate's cell",
            "The substrate takes the film's cell",
            "Both meet halfway",
        ];
        let responses = widgets::segmented(ui, "interface_strain", &segments, active, 64.0);
        for (i, (response, hint)) in responses.into_iter().zip(hints).enumerate() {
            if response.on_hover_text(hint).clicked() {
                f.spec.strain = sides[i];
            }
        }
    });
    ui.horizontal(|ui| {
        muted(ui, "gap".into());
        widgets::number_field(ui, &mut f.spec.gap, 0.5..=20.0, 0.05, 2, 56.0)
            .on_hover_text("From the top substrate atom to the bottom film atom");
        muted(ui, "Å".into());
        ui.add_space(12.0);
        muted(ui, "vacuum".into());
        widgets::number_field(ui, &mut f.spec.vacuum, 0.0..=200.0, 0.1, 1, 60.0)
            .on_hover_text("Empty space above the film");
        muted(ui, "Å".into());
    });
    let (sub, cells) = found.multiples();
    note(
        ui,
        format!(
            "{} atoms · {sub} substrate and {cells} film cells · area {} Å² · twist {}°",
            group_thousands(found.atoms),
            short(found.area, 2),
            short(found.twist, 2),
        ),
    );
    let ok = found.atoms <= MAX_ATOMS;
    if !ok {
        warn(ui, format!("That is more than the limit of {} atoms", group_thousands(MAX_ATOMS)));
    }
    let spec = f.spec;
    apply_row(ui, new_tab, actions, ok, |new_tab| Action::MakeInterface {
        film: film.clone(),
        found,
        spec,
        new_tab,
    });
    note(ui, "One P1 structure: substrate, gap, film, vacuum. Clashing site labels");
    note(ui, "of the film are numbered on.");
}

fn muted(ui: &mut Ui, text: String) {
    ui.label(RichText::new(text).font(mono(11.0)).color(TEXT_MUTED));
}

/// `+0.42`, `−0.31`, `0`.
fn signed(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 {
        "0".into()
    } else if rounded > 0.0 {
        format!("+{rounded:.2}")
    } else {
        format!("−{:.2}", -rounded)
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strains_read_with_their_signs() {
        assert_eq!(signed(0.4249), "+0.42");
        assert_eq!(signed(-0.311), "−0.31");
        assert_eq!(signed(0.001), "0");
        assert_eq!(capitalized("write the plane"), "Write the plane");
    }
}
