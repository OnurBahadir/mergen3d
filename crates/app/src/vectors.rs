//! Arrows on atoms: per-atom vectors from the file (forces, magnetic
//! moments, any other three-component column) or set by hand on the
//! selected atoms.

use std::collections::BTreeMap;

use glam::{DMat3, DVec3};
use mergen3d_core::display::DisplayModel;
use mergen3d_core::{ColumnData, Lattice, Structure};
use mergen3d_io::columns;
use mergen3d_render::ArrowInstance;

use crate::scene::InfoCard;

/// Source name of the vectors set by hand.
pub const MANUAL: &str = "manual";

/// Length (Å) the longest vector gets from the automatic scale: arrows
/// centered on their atom are longer, so both ends clear the ball.
const AUTO_LENGTH: f64 = 1.5;
const AUTO_LENGTH_CENTERED: f64 = 3.0;
/// A mode's displacements start at the atom and are drawn longer, so the
/// longest clears the ball by about an ångström.
const AUTO_LENGTH_MODE: f64 = 2.5;
/// Arrows shorter than this (Å) are left out.
const SHORTEST: f64 = 1e-4;
/// Default shaft radius in Å.
pub const ARROW_RADIUS: f32 = 0.08;
const ARROW_COLOR: [u8; 3] = [235, 120, 50];
const MOMENT_COLOR: [u8; 3] = [220, 70, 150];

/// Where an arrow sits on its atom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    /// The arrow starts at the atom's center.
    #[default]
    Tail,
    /// The arrow's middle is at the atom's center.
    Center,
}

/// Which vectors are drawn and how.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorStyle {
    pub show: bool,
    /// The three-component column drawn, or [`MANUAL`].
    pub source: String,
    /// Arrow length in Å per unit of the vector.
    pub scale: f64,
    /// Shaft radius in Å; the head is wider.
    pub radius: f32,
    pub color: [u8; 3],
    pub anchor: Anchor,
}

impl Default for VectorStyle {
    fn default() -> Self {
        Self {
            show: false,
            source: MANUAL.to_owned(),
            scale: 1.0,
            radius: ARROW_RADIUS,
            color: ARROW_COLOR,
            anchor: Anchor::Tail,
        }
    }
}

impl VectorStyle {
    /// The style a source whose longest vector is `longest` starts with:
    /// moments sit centered on their atom, other vectors start there; the
    /// scale is automatic.
    pub fn for_source(name: &str, longest: f64) -> Self {
        let moment = name == columns::MAGNETIC_MOMENT;
        let anchor = if moment { Anchor::Center } else { Anchor::Tail };
        Self {
            show: true,
            source: name.to_owned(),
            scale: auto_scale(name, longest, anchor),
            radius: ARROW_RADIUS,
            color: if moment { MOMENT_COLOR } else { ARROW_COLOR },
            anchor,
        }
    }
}

/// The per-atom vectors of one source.
#[derive(Clone, Copy, Debug)]
pub enum Vectors<'a> {
    /// Three values per atom.
    Column(&'a [f64]),
    /// Set by hand, by atom.
    Manual(&'a BTreeMap<u32, DVec3>),
}

impl Vectors<'_> {
    /// The vector of an atom, if it has one.
    pub fn get(&self, atom: u32) -> Option<DVec3> {
        match self {
            Self::Column(values) => {
                let at = 3 * atom as usize;
                values.get(at..at + 3).map(DVec3::from_slice)
            }
            Self::Manual(map) => map.get(&atom).copied(),
        }
    }

    /// Length of the longest vector among `atoms` atoms.
    pub fn longest(&self, atoms: usize) -> f64 {
        match self {
            Self::Column(values) => values
                .as_chunks::<3>()
                .0
                .iter()
                .take(atoms)
                .map(|&v| DVec3::from_array(v).length())
                .fold(0.0, f64::max),
            Self::Manual(map) => map.values().map(|v| v.length()).fold(0.0, f64::max),
        }
    }
}

/// The vectors a source names: a column of three reals per atom, or those
/// set by hand.
pub fn vectors<'a>(
    structure: &'a Structure,
    source: &str,
    manual: &'a BTreeMap<u32, DVec3>,
) -> Option<Vectors<'a>> {
    if source == MANUAL {
        return Some(Vectors::Manual(manual));
    }
    match &structure.column(source)?.data {
        ColumnData::Real { width: 3, values } => Some(Vectors::Column(values)),
        _ => None,
    }
}

/// Names of the structure's columns that hold a vector per atom.
pub fn vector_columns(structure: &Structure) -> Vec<String> {
    structure
        .columns
        .iter()
        .filter(|c| matches!(c.data, ColumnData::Real { width: 3, .. }))
        .map(|c| c.name.clone())
        .collect()
}

/// Scale that draws the longest vector of `source` 1.5 Å long (a mode's
/// displacements 2.5 Å), or 3 Å if arrows are centered on their atoms.
pub fn auto_scale(source: &str, longest: f64, anchor: Anchor) -> f64 {
    let length = match anchor {
        Anchor::Tail if source == columns::MODE_DISPLACEMENT => AUTO_LENGTH_MODE,
        Anchor::Tail => AUTO_LENGTH,
        Anchor::Center => AUTO_LENGTH_CENTERED,
    };
    if longest > 1e-12 { length / longest } else { 1.0 }
}

/// How a source is named in the window.
pub fn source_name(source: &str) -> String {
    match source {
        columns::MAGNETIC_MOMENT => "Magnetic moments".to_owned(),
        columns::FORCES => "Forces".to_owned(),
        columns::MODE_DISPLACEMENT => "Mode displacement".to_owned(),
        MANUAL => "Set by hand".to_owned(),
        other => other.to_owned(),
    }
}

/// Unit of a source's vectors, if known.
pub fn unit(source: &str) -> &'static str {
    match source {
        columns::MAGNETIC_MOMENT => "μB",
        columns::FORCES => "eV/Å",
        columns::MODE_DISPLACEMENT => "Å",
        _ => "",
    }
}

/// The arrows drawn, and the sphere each stands on.
#[derive(Clone, Debug, Default)]
pub struct ArrowMesh {
    pub arrows: Vec<ArrowInstance>,
    pub spheres: Vec<u32>,
}

/// An arrow on every drawn sphere whose atom has a vector, leaving out
/// those `hidden` says are hidden.
pub fn build_arrows(
    display: &DisplayModel,
    vectors: &Vectors<'_>,
    style: &VectorStyle,
    hidden: impl Fn(u32) -> bool,
) -> ArrowMesh {
    let mut mesh = ArrowMesh::default();
    for (i, sphere) in display.spheres.iter().enumerate() {
        let i = i as u32;
        if hidden(i) {
            continue;
        }
        let Some(vector) = vectors.get(sphere.atom) else { continue };
        let arrow = vector * style.scale;
        // Zero (or not finite) vectors draw nothing.
        if arrow.length().partial_cmp(&SHORTEST) != Some(std::cmp::Ordering::Greater) {
            continue;
        }
        let tail = match style.anchor {
            Anchor::Tail => sphere.position,
            Anchor::Center => sphere.position - 0.5 * arrow,
        };
        let tip = tail + arrow;
        mesh.arrows.push(ArrowInstance::new(
            tail.as_vec3(),
            tip.as_vec3(),
            style.radius,
            style.color,
        ));
        mesh.spheres.push(i);
    }
    mesh
}

/// Unit vectors along a, b and c as columns: the frame magnetic CIF gives
/// moments in.
pub fn crystal_axes(lattice: &Lattice) -> DMat3 {
    let [a, b, c] = lattice.vectors().map(DVec3::normalize);
    DMat3::from_cols(a, b, c)
}

/// Hover-card lines about a vector: Cartesian components, length and,
/// in crystals, components along a, b and c.
pub fn card_lines(source: &str, vector: DVec3, lattice: Option<&Lattice>) -> Vec<String> {
    let unit = unit(source);
    let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    let mut lines = vec![
        format!("vec   {:>8.4} {:>8.4} {:>8.4}{unit}", vector.x, vector.y, vector.z),
        format!("|v|   {:>8.4}{unit}", vector.length()),
    ];
    if let Some(lattice) = lattice {
        let along = crystal_axes(lattice).inverse() * vector;
        lines.push(format!("abc   {:>8.4} {:>8.4} {:>8.4}", along.x, along.y, along.z));
    }
    lines
}

/// The hover card of an arrow on the sphere labelled `label`.
pub fn card(source: &str, label: &str, vector: DVec3, lattice: Option<&Lattice>) -> InfoCard {
    InfoCard {
        title: format!("{} on {label}", source_name(source)),
        lines: card_lines(source, vector, lattice),
    }
}

#[cfg(test)]
mod tests {
    use mergen3d_core::display::DisplaySphere;
    use mergen3d_core::{Column, LatticeParameters};

    use super::*;

    fn sphere(atom: u32, x: f64) -> DisplaySphere {
        DisplaySphere { position: DVec3::new(x, 0.0, 0.0), atom, image: [0; 3], inside: true }
    }

    #[test]
    fn arrows_stand_on_atoms_with_vectors() {
        let mut display = DisplayModel::default();
        display.spheres = vec![sphere(0, 0.0), sphere(1, 2.0), sphere(0, 4.0)];
        let mut structure = Structure::molecule("test");
        structure.columns.push(Column {
            name: columns::FORCES.into(),
            data: ColumnData::Real { width: 3, values: vec![0.0, 0.0, 2.0, 0.0, 0.0, 0.0] },
        });
        assert_eq!(vector_columns(&structure), [columns::FORCES]);
        let manual = BTreeMap::new();
        let forces = vectors(&structure, columns::FORCES, &manual).unwrap();
        assert_eq!(forces.longest(2), 2.0);
        let style = VectorStyle::for_source(columns::FORCES, forces.longest(2));
        assert_eq!(style.scale, 0.75);
        // Atom 1 has a zero force; sphere 2 is atom 0 one cell over.
        let mesh = build_arrows(&display, &forces, &style, |_| false);
        assert_eq!(mesh.spheres, [0, 2]);
        assert_eq!(mesh.arrows[1].tail, [4.0, 0.0, 0.0]);
        assert_eq!(mesh.arrows[1].tip, [4.0, 0.0, 1.5]);
        let centered = VectorStyle { anchor: Anchor::Center, ..style.clone() };
        let mesh = build_arrows(&display, &forces, &centered, |i| i == 0);
        assert_eq!(mesh.spheres, [2]);
        assert_eq!(mesh.arrows[0].tail, [4.0, 0.0, -0.75]);
        assert!(vectors(&structure, "missing", &manual).is_none());
    }

    #[test]
    fn manual_vectors_and_cards() {
        let mut manual = BTreeMap::new();
        manual.insert(1, DVec3::new(0.0, 3.0, 4.0));
        let structure = Structure::molecule("test");
        let set = vectors(&structure, MANUAL, &manual).unwrap();
        assert_eq!(set.get(1), Some(DVec3::new(0.0, 3.0, 4.0)));
        assert_eq!(set.get(0), None);
        assert_eq!(set.longest(2), 5.0);
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let card = card(columns::MAGNETIC_MOMENT, "Fe1", DVec3::Z * 2.0, Some(&lattice));
        assert_eq!(card.title, "Magnetic moments on Fe1");
        assert_eq!(card.lines[1], "|v|     2.0000 μB");
        assert_eq!(card.lines[2], "abc     0.0000   0.0000   2.0000");
    }
}
