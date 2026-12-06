//! Demo structures for exercising the renderer before real file formats exist.

use glam::Vec3;

/// How one element of the demo is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementStyle {
    pub symbol: &'static str,
    pub atomic_number: u8,
    /// sRGB color, 8 bits per channel.
    pub color: [u8; 3],
    /// Sphere radius in the ball-and-stick style, in Å.
    pub ball_radius: f32,
    /// Sphere radius in the space-filling style, in Å (Shannon ionic radius).
    pub space_filling_radius: f32,
}

const STRONTIUM: ElementStyle = ElementStyle {
    symbol: "Sr",
    atomic_number: 38,
    color: [79, 191, 85],
    ball_radius: 0.70,
    // Sr2+, coordination number 12.
    space_filling_radius: 1.44,
};

const TITANIUM: ElementStyle = ElementStyle {
    symbol: "Ti",
    atomic_number: 22,
    color: [124, 196, 240],
    ball_radius: 0.50,
    // Ti4+, coordination number 6.
    space_filling_radius: 0.605,
};

const OXYGEN: ElementStyle = ElementStyle {
    symbol: "O",
    atomic_number: 8,
    color: [239, 75, 63],
    ball_radius: 0.45,
    // O2-, coordination number 6.
    space_filling_radius: 1.40,
};

/// Cubic SrTiO3 lattice constant, in Å.
pub const SRTIO3_A: f32 = 3.905;

/// Atoms in one SrTiO3 unit cell (Sr + Ti + 3 O).
pub const ATOMS_PER_CELL: usize = 5;

/// Element of an atom in the demo perovskite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DemoElement {
    Sr,
    Ti,
    O,
}

impl DemoElement {
    pub const ALL: [DemoElement; 3] = [DemoElement::Sr, DemoElement::Ti, DemoElement::O];

    pub fn style(self) -> &'static ElementStyle {
        match self {
            DemoElement::Sr => &STRONTIUM,
            DemoElement::Ti => &TITANIUM,
            DemoElement::O => &OXYGEN,
        }
    }

    /// Index into [`DemoElement::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DemoAtom {
    /// Cartesian position in Å.
    pub position: Vec3,
    pub element: DemoElement,
}

/// Fractional basis of cubic SrTiO3 (Pm-3m, origin on Sr):
/// Sr 1a (0,0,0), Ti 1b (½,½,½), O 3c (0,½,½).
const BASIS: [(DemoElement, [f32; 3]); ATOMS_PER_CELL] = [
    (DemoElement::Sr, [0.0, 0.0, 0.0]),
    (DemoElement::Ti, [0.5, 0.5, 0.5]),
    (DemoElement::O, [0.0, 0.5, 0.5]),
    (DemoElement::O, [0.5, 0.0, 0.5]),
    (DemoElement::O, [0.5, 0.5, 0.0]),
];

/// Unit cells of a supercell along a, b and c.
pub type Cells = [u32; 3];

/// Number of atoms in a SrTiO3 supercell of `cells`.
pub fn perovskite_atom_count(cells: Cells) -> usize {
    cells.iter().map(|&n| n as usize).product::<usize>() * ATOMS_PER_CELL
}

/// Bounding sphere `(center, radius)` of [`perovskite_supercell`]`(cells)`.
pub fn perovskite_bounds(cells: Cells) -> (Vec3, f32) {
    let edges = Vec3::from(cells.map(|n| n as f32)) * SRTIO3_A;
    (Vec3::ZERO, 0.5 * edges.length())
}

/// Builds a supercell of cubic SrTiO3, `cells[0]` × `cells[1]` × `cells[2]`
/// unit cells along a, b and c, centered on the origin.
///
/// `[59, 59, 59]` gives 1,026,895 atoms, the Phase 0 renderer stress test.
pub fn perovskite_supercell(cells: Cells) -> Vec<DemoAtom> {
    let mut atoms = Vec::with_capacity(perovskite_atom_count(cells));
    let offset = -0.5 * Vec3::from(cells.map(|n| n as f32)) * SRTIO3_A;
    let [na, nb, nc] = cells;
    for i in 0..na {
        for j in 0..nb {
            for k in 0..nc {
                let cell = Vec3::new(i as f32, j as f32, k as f32);
                for &(element, frac) in &BASIS {
                    let position = (cell + Vec3::from(frac)) * SRTIO3_A + offset;
                    atoms.push(DemoAtom { position, element });
                }
            }
        }
    }
    atoms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atom_count_matches_formula() {
        for cells in [[1, 1, 1], [2, 2, 2], [7, 7, 7], [2, 4, 3], [1, 1, 9]] {
            assert_eq!(perovskite_supercell(cells).len(), perovskite_atom_count(cells));
        }
        assert_eq!(perovskite_atom_count([59; 3]), 1_026_895);
        assert_eq!(perovskite_atom_count([2, 4, 3]), 120);
    }

    #[test]
    fn stoichiometry_is_srtio3() {
        let atoms = perovskite_supercell([3; 3]);
        let mut counts = [0usize; 3];
        for atom in &atoms {
            counts[atom.element.index()] += 1;
        }
        assert_eq!(counts, [27, 27, 81]);
    }

    #[test]
    fn atoms_lie_inside_bounding_sphere() {
        for cells in [[4, 4, 4], [2, 5, 3]] {
            let (center, radius) = perovskite_bounds(cells);
            for atom in perovskite_supercell(cells) {
                assert!(atom.position.distance(center) <= radius + 1e-4);
            }
        }
    }

    #[test]
    fn each_axis_has_its_own_count() {
        let atoms = perovskite_supercell([2, 4, 3]);
        let low = atoms.iter().fold(Vec3::INFINITY, |m, a| m.min(a.position));
        let high = atoms.iter().fold(Vec3::NEG_INFINITY, |m, a| m.max(a.position));
        // Atoms span n - ½ cells along each axis (the last O sits at ½).
        let spans = (high - low) / SRTIO3_A;
        assert!((spans - Vec3::new(1.5, 3.5, 2.5)).abs().max_element() < 1e-5, "{spans}");
    }

    #[test]
    fn ti_o_bond_is_half_the_lattice_constant() {
        let atoms = perovskite_supercell([2; 3]);
        let ti = atoms.iter().find(|a| a.element == DemoElement::Ti).unwrap();
        let nearest = atoms
            .iter()
            .filter(|a| a.element == DemoElement::O)
            .map(|o| o.position.distance(ti.position))
            .fold(f32::INFINITY, f32::min);
        assert!((nearest - SRTIO3_A / 2.0).abs() < 1e-5);
    }
}
