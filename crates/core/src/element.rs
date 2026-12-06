//! The periodic table: symbols, names, masses, default colors and radii.
//!
//! - Masses: IUPAC standard atomic weights, abridged; for elements without
//!   stable isotopes, the mass number of the longest-lived isotope.
//! - Colors: the Jmol CPK scheme (elements past Mt have no Jmol color and use
//!   the Jmol fallback pink). [`ColorScheme`] also offers RasMol's CPK
//!   scheme (R. Sayle, RasMol 2.7 manual, colour schemes: 15 colors shared
//!   by groups of elements, deep pink for the rest).
//! - Covalent radii: B. Cordero et al., Dalton Trans. 2008, 2832–2838
//!   (C sp³; Mn, Fe, Co low spin). Defined up to Cm.
//! - Van der Waals radii: S. Alvarez, Dalton Trans. 2013, 42, 8617–8636.
//!
//! The covalent radii were checked against a reproduction of Cordero's
//! table. The van der Waals radii were checked only where a reproduction
//! lists them (main-group and transition metals); the noble gases,
//! lanthanides and actinides still need a check against the paper itself.
//!
//! Ionic radii depend on charge and coordination and arrive with the display
//! styles in Phase 2.

use std::fmt;

/// A chemical element, by atomic number. `Element::DUMMY` (Z = 0) stands
/// for dummy atoms and unknown species (`X` in files).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Element(u8);

/// Reference data of one element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementData {
    pub symbol: &'static str,
    pub name: &'static str,
    /// Standard atomic weight in u.
    pub mass: f64,
    /// sRGB color, 8 bits per channel.
    pub color: [u8; 3],
    /// Covalent radius in Å.
    pub covalent_radius: Option<f32>,
    /// Van der Waals radius in Å.
    pub vdw_radius: Option<f32>,
}

impl Element {
    pub const DUMMY: Element = Element(0);
    pub const H: Element = Element(1);
    pub const C: Element = Element(6);
    pub const N: Element = Element(7);
    pub const O: Element = Element(8);
    /// Highest atomic number in the table (Og).
    pub const MAX_Z: u8 = 118;

    pub const fn new(z: u8) -> Option<Element> {
        if z <= Self::MAX_Z { Some(Element(z)) } else { None }
    }

    /// Every element, dummy excluded, in order of atomic number.
    pub fn all() -> impl Iterator<Item = Element> {
        (1..=Self::MAX_Z).map(Element)
    }

    pub const fn z(self) -> u8 {
        self.0
    }

    pub const fn data(self) -> &'static ElementData {
        &TABLE[self.0 as usize]
    }

    pub const fn symbol(self) -> &'static str {
        self.data().symbol
    }

    pub const fn name(self) -> &'static str {
        self.data().name
    }

    pub const fn mass(self) -> f64 {
        self.data().mass
    }

    pub const fn color(self) -> [u8; 3] {
        self.data().color
    }

    pub const fn covalent_radius(self) -> Option<f32> {
        self.data().covalent_radius
    }

    pub const fn vdw_radius(self) -> Option<f32> {
        self.data().vdw_radius
    }

    pub const fn is_dummy(self) -> bool {
        self.0 == 0
    }

    /// Metals, with the metalloids (B, Si, Ge, As, Sb, Te, At) counted as
    /// non-metals. False for the dummy element.
    pub const fn is_metal(self) -> bool {
        !matches!(
            self.0,
            0 | 1 | 2 | 5..=10 | 14..=18 | 32..=36 | 51..=54 | 85 | 86 | 117 | 118
        )
    }

    /// Elements that act as anions in ionic solids: N, O, the halogens and
    /// the chalcogens S, Se, Te.
    pub const fn is_anion_former(self) -> bool {
        matches!(self.0, 7 | 8 | 9 | 16 | 17 | 34 | 35 | 52 | 53)
    }

    /// Looks up an element symbol. Exact case is tried first (`Co` is cobalt),
    /// then any case (`FE`, `fe`). `D` and `T` map to hydrogen; `X`, `Xx` and
    /// `Du` to the dummy element.
    pub fn from_symbol(symbol: &str) -> Option<Element> {
        let symbol = symbol.trim();
        match symbol {
            "D" | "T" => return Some(Element::H),
            "X" | "Xx" | "XX" | "Du" | "DU" => return Some(Element::DUMMY),
            _ => {}
        }
        let exact = (1..=Self::MAX_Z).find(|&z| TABLE[z as usize].symbol == symbol);
        exact
            .or_else(|| {
                (1..=Self::MAX_Z).find(|&z| TABLE[z as usize].symbol.eq_ignore_ascii_case(symbol))
            })
            .map(Element)
    }

    /// Reads the element from the start of an atom label or type symbol such
    /// as `Fe1`, `O2-`, `Ti4+`, `Ow` or `C12a`: two letters (capital then
    /// lowercase) if they form a symbol, else one.
    pub fn from_label(label: &str) -> Option<Element> {
        let bytes = label.trim().as_bytes();
        let first = *bytes.first()?;
        if !first.is_ascii_alphabetic() {
            return None;
        }
        let one = (first as char).to_ascii_uppercase().to_string();
        if let Some(&second) = bytes.get(1)
            && second.is_ascii_lowercase()
        {
            let two = format!("{one}{}", second as char);
            if let Some(element) = Self::exact_symbol(&two) {
                return Some(element);
            }
        }
        if matches!(one.as_str(), "D" | "T") {
            return Some(Element::H);
        }
        if one == "X" {
            return Some(Element::DUMMY);
        }
        Self::exact_symbol(&one)
    }

    fn exact_symbol(symbol: &str) -> Option<Element> {
        (1..=Self::MAX_Z).find(|&z| TABLE[z as usize].symbol == symbol).map(Element)
    }
}

/// A table of element colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorScheme {
    /// Jmol's CPK colors: one per element.
    #[default]
    Jmol,
    /// RasMol's CPK colors: fewer, more saturated, shared by groups of
    /// elements.
    Rasmol,
}

/// RasMol's CPK scheme: the elements of each color.
const RASMOL: [(&[&str], [u8; 3]); 15] = [
    (&["C"], [200, 200, 200]),
    (&["O"], [240, 0, 0]),
    (&["H"], [255, 255, 255]),
    (&["N"], [143, 143, 255]),
    (&["S"], [255, 200, 50]),
    (&["Cl", "B"], [0, 255, 0]),
    (&["P", "Fe", "Ba"], [255, 165, 0]),
    (&["Na"], [0, 0, 255]),
    (&["Mg"], [34, 139, 34]),
    (&["Zn", "Cu", "Ni", "Br"], [165, 42, 42]),
    (&["Ca", "Mn", "Al", "Ti", "Cr", "Ag"], [128, 128, 144]),
    (&["F", "Si", "Au"], [218, 165, 32]),
    (&["I"], [160, 32, 240]),
    (&["Li"], [178, 34, 34]),
    (&["He"], [255, 192, 203]),
];

/// RasMol's color for elements it has no entry for.
const RASMOL_OTHER: [u8; 3] = [255, 20, 147];

impl ColorScheme {
    pub const ALL: [ColorScheme; 2] = [ColorScheme::Jmol, ColorScheme::Rasmol];

    pub fn label(self) -> &'static str {
        match self {
            ColorScheme::Jmol => "Jmol",
            ColorScheme::Rasmol => "RasMol CPK",
        }
    }

    /// The color of `element` in this scheme, sRGB.
    pub fn color(self, element: Element) -> [u8; 3] {
        match self {
            ColorScheme::Jmol => element.color(),
            ColorScheme::Rasmol => RASMOL
                .iter()
                .find(|(symbols, _)| symbols.contains(&element.symbol()))
                .map_or(RASMOL_OTHER, |&(_, color)| color),
        }
    }
}

impl fmt::Display for Element {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

/// Builds one table row; a radius of 0 means "not defined".
const fn e(
    symbol: &'static str,
    name: &'static str,
    mass: f64,
    rgb: u32,
    covalent: f32,
    vdw: f32,
) -> ElementData {
    let color = [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8];
    let covalent_radius = if covalent > 0.0 { Some(covalent) } else { None };
    let vdw_radius = if vdw > 0.0 { Some(vdw) } else { None };
    ElementData { symbol, name, mass, color, covalent_radius, vdw_radius }
}

/// Jmol's color for elements it has no entry for.
const FALLBACK: u32 = 0xFF1493;

/// Indexed by atomic number; row 0 is the dummy element.
#[rustfmt::skip]
static TABLE: [ElementData; Element::MAX_Z as usize + 1] = [
    e("X",  "Dummy",          0.0,     FALLBACK, 0.0,  0.0),
    e("H",  "Hydrogen",       1.008,   0xFFFFFF, 0.31, 1.20),
    e("He", "Helium",         4.0026,  0xD9FFFF, 0.28, 1.43),
    e("Li", "Lithium",        6.94,    0xCC80FF, 1.28, 2.12),
    e("Be", "Beryllium",      9.0122,  0xC2FF00, 0.96, 1.98),
    e("B",  "Boron",          10.81,   0xFFB5B5, 0.84, 1.91),
    e("C",  "Carbon",         12.011,  0x909090, 0.76, 1.77),
    e("N",  "Nitrogen",       14.007,  0x3050F8, 0.71, 1.66),
    e("O",  "Oxygen",         15.999,  0xFF0D0D, 0.66, 1.50),
    e("F",  "Fluorine",       18.998,  0x90E050, 0.57, 1.46),
    e("Ne", "Neon",           20.180,  0xB3E3F5, 0.58, 1.58),
    e("Na", "Sodium",         22.990,  0xAB5CF2, 1.66, 2.50),
    e("Mg", "Magnesium",      24.305,  0x8AFF00, 1.41, 2.51),
    e("Al", "Aluminium",      26.982,  0xBFA6A6, 1.21, 2.25),
    e("Si", "Silicon",        28.085,  0xF0C8A0, 1.11, 2.19),
    e("P",  "Phosphorus",     30.974,  0xFF8000, 1.07, 1.90),
    e("S",  "Sulfur",         32.06,   0xFFFF30, 1.05, 1.89),
    e("Cl", "Chlorine",       35.45,   0x1FF01F, 1.02, 1.82),
    e("Ar", "Argon",          39.95,   0x80D1E3, 1.06, 1.83),
    e("K",  "Potassium",      39.098,  0x8F40D4, 2.03, 2.73),
    e("Ca", "Calcium",        40.078,  0x3DFF00, 1.76, 2.62),
    e("Sc", "Scandium",       44.956,  0xE6E6E6, 1.70, 2.58),
    e("Ti", "Titanium",       47.867,  0xBFC2C7, 1.60, 2.45),
    e("V",  "Vanadium",       50.942,  0xA6A6AB, 1.53, 2.42),
    e("Cr", "Chromium",       51.996,  0x8A99C7, 1.39, 2.45),
    e("Mn", "Manganese",      54.938,  0x9C7AC7, 1.39, 2.45),
    e("Fe", "Iron",           55.845,  0xE06633, 1.32, 2.44),
    e("Co", "Cobalt",         58.933,  0xF090A0, 1.26, 2.40),
    e("Ni", "Nickel",         58.693,  0x50D050, 1.24, 2.40),
    e("Cu", "Copper",         63.546,  0xC88033, 1.32, 2.38),
    e("Zn", "Zinc",           65.38,   0x7D80B0, 1.22, 2.39),
    e("Ga", "Gallium",        69.723,  0xC28F8F, 1.22, 2.32),
    e("Ge", "Germanium",      72.630,  0x668F8F, 1.20, 2.29),
    e("As", "Arsenic",        74.922,  0xBD80E3, 1.19, 1.88),
    e("Se", "Selenium",       78.971,  0xFFA100, 1.20, 1.82),
    e("Br", "Bromine",        79.904,  0xA62929, 1.20, 1.86),
    e("Kr", "Krypton",        83.798,  0x5CB8D1, 1.16, 2.25),
    e("Rb", "Rubidium",       85.468,  0x702EB0, 2.20, 3.21),
    e("Sr", "Strontium",      87.62,   0x00FF00, 1.95, 2.84),
    e("Y",  "Yttrium",        88.906,  0x94FFFF, 1.90, 2.75),
    e("Zr", "Zirconium",      91.224,  0x94E0E0, 1.75, 2.52),
    e("Nb", "Niobium",        92.906,  0x73C2C9, 1.64, 2.56),
    e("Mo", "Molybdenum",     95.95,   0x54B5B5, 1.54, 2.45),
    e("Tc", "Technetium",     98.0,    0x3B9E9E, 1.47, 2.44),
    e("Ru", "Ruthenium",      101.07,  0x248F8F, 1.46, 2.46),
    e("Rh", "Rhodium",        102.91,  0x0A7D8C, 1.42, 2.44),
    e("Pd", "Palladium",      106.42,  0x006985, 1.39, 2.15),
    e("Ag", "Silver",         107.87,  0xC0C0C0, 1.45, 2.53),
    e("Cd", "Cadmium",        112.41,  0xFFD98F, 1.44, 2.43),
    e("In", "Indium",         114.82,  0xA67573, 1.42, 2.43),
    e("Sn", "Tin",            118.71,  0x668080, 1.39, 2.42),
    e("Sb", "Antimony",       121.76,  0x9E63B5, 1.39, 2.47),
    e("Te", "Tellurium",      127.60,  0xD47A00, 1.38, 1.99),
    e("I",  "Iodine",         126.90,  0x940094, 1.39, 2.04),
    e("Xe", "Xenon",          131.29,  0x429EB0, 1.40, 2.06),
    e("Cs", "Caesium",        132.91,  0x57178F, 2.44, 3.48),
    e("Ba", "Barium",         137.33,  0x00C900, 2.15, 3.03),
    e("La", "Lanthanum",      138.91,  0x70D4FF, 2.07, 2.98),
    e("Ce", "Cerium",         140.12,  0xFFFFC7, 2.04, 2.88),
    e("Pr", "Praseodymium",   140.91,  0xD9FFC7, 2.03, 2.92),
    e("Nd", "Neodymium",      144.24,  0xC7FFC7, 2.01, 2.95),
    e("Pm", "Promethium",     145.0,   0xA3FFC7, 1.99, 0.0),
    e("Sm", "Samarium",       150.36,  0x8FFFC7, 1.98, 2.90),
    e("Eu", "Europium",       151.96,  0x61FFC7, 1.98, 2.87),
    e("Gd", "Gadolinium",     157.25,  0x45FFC7, 1.96, 2.83),
    e("Tb", "Terbium",        158.93,  0x30FFC7, 1.94, 2.79),
    e("Dy", "Dysprosium",     162.50,  0x1FFFC7, 1.92, 2.87),
    e("Ho", "Holmium",        164.93,  0x00FF9C, 1.92, 2.81),
    e("Er", "Erbium",         167.26,  0x00E675, 1.89, 2.83),
    e("Tm", "Thulium",        168.93,  0x00D452, 1.90, 2.79),
    e("Yb", "Ytterbium",      173.05,  0x00BF38, 1.87, 2.80),
    e("Lu", "Lutetium",       174.97,  0x00AB24, 1.87, 2.74),
    e("Hf", "Hafnium",        178.49,  0x4DC2FF, 1.75, 2.63),
    e("Ta", "Tantalum",       180.95,  0x4DA6FF, 1.70, 2.53),
    e("W",  "Tungsten",       183.84,  0x2194D6, 1.62, 2.57),
    e("Re", "Rhenium",        186.21,  0x267DAB, 1.51, 2.49),
    e("Os", "Osmium",         190.23,  0x266696, 1.44, 2.48),
    e("Ir", "Iridium",        192.22,  0x175487, 1.41, 2.41),
    e("Pt", "Platinum",       195.08,  0xD0D0E0, 1.36, 2.32),
    e("Au", "Gold",           196.97,  0xFFD123, 1.36, 2.32),
    e("Hg", "Mercury",        200.59,  0xB8B8D0, 1.32, 2.45),
    e("Tl", "Thallium",       204.38,  0xA6544D, 1.45, 2.47),
    e("Pb", "Lead",           207.2,   0x575961, 1.46, 2.60),
    e("Bi", "Bismuth",        208.98,  0x9E4FB5, 1.48, 2.54),
    e("Po", "Polonium",       209.0,   0xAB5C00, 1.40, 0.0),
    e("At", "Astatine",       210.0,   0x754F45, 1.50, 0.0),
    e("Rn", "Radon",          222.0,   0x428296, 1.50, 0.0),
    e("Fr", "Francium",       223.0,   0x420066, 2.60, 0.0),
    e("Ra", "Radium",         226.0,   0x007D00, 2.21, 0.0),
    e("Ac", "Actinium",       227.0,   0x70ABFA, 2.15, 2.80),
    e("Th", "Thorium",        232.04,  0x00BAFF, 2.06, 2.93),
    e("Pa", "Protactinium",   231.04,  0x00A1FF, 2.00, 2.88),
    e("U",  "Uranium",        238.03,  0x008FFF, 1.96, 2.71),
    e("Np", "Neptunium",      237.0,   0x0080FF, 1.90, 2.82),
    e("Pu", "Plutonium",      244.0,   0x006BFF, 1.87, 2.81),
    e("Am", "Americium",      243.0,   0x545CF2, 1.80, 2.83),
    e("Cm", "Curium",         247.0,   0x785CE3, 1.69, 3.05),
    e("Bk", "Berkelium",      247.0,   0x8A4FE3, 0.0,  3.40),
    e("Cf", "Californium",    251.0,   0xA136D4, 0.0,  3.05),
    e("Es", "Einsteinium",    252.0,   0xB31FD4, 0.0,  2.70),
    e("Fm", "Fermium",        257.0,   0xB31FBA, 0.0,  0.0),
    e("Md", "Mendelevium",    258.0,   0xB30DA6, 0.0,  0.0),
    e("No", "Nobelium",       259.0,   0xBD0D87, 0.0,  0.0),
    e("Lr", "Lawrencium",     262.0,   0xC70066, 0.0,  0.0),
    e("Rf", "Rutherfordium",  267.0,   0xCC0059, 0.0,  0.0),
    e("Db", "Dubnium",        268.0,   0xD1004F, 0.0,  0.0),
    e("Sg", "Seaborgium",     269.0,   0xD90045, 0.0,  0.0),
    e("Bh", "Bohrium",        270.0,   0xE00038, 0.0,  0.0),
    e("Hs", "Hassium",        277.0,   0xE6002E, 0.0,  0.0),
    e("Mt", "Meitnerium",     278.0,   0xEB0026, 0.0,  0.0),
    e("Ds", "Darmstadtium",   281.0,   FALLBACK, 0.0,  0.0),
    e("Rg", "Roentgenium",    282.0,   FALLBACK, 0.0,  0.0),
    e("Cn", "Copernicium",    285.0,   FALLBACK, 0.0,  0.0),
    e("Nh", "Nihonium",       286.0,   FALLBACK, 0.0,  0.0),
    e("Fl", "Flerovium",      289.0,   FALLBACK, 0.0,  0.0),
    e("Mc", "Moscovium",      290.0,   FALLBACK, 0.0,  0.0),
    e("Lv", "Livermorium",    293.0,   FALLBACK, 0.0,  0.0),
    e("Ts", "Tennessine",     294.0,   FALLBACK, 0.0,  0.0),
    e("Og", "Oganesson",      294.0,   FALLBACK, 0.0,  0.0),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for element in Element::all() {
            let symbol = element.symbol();
            assert!(seen.insert(symbol), "duplicate {symbol}");
            let mut chars = symbol.chars();
            assert!(chars.next().is_some_and(|c| c.is_ascii_uppercase()), "{symbol}");
            assert!(chars.all(|c| c.is_ascii_lowercase()), "{symbol}");
        }
        assert_eq!(seen.len(), 118);
    }

    #[test]
    fn masses_increase_roughly_with_z() {
        // Only a few known inversions (Ar/K, Co/Ni, Te/I, Th/Pa, U/Np, Pu/Am).
        let inversions = Element::all()
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|w| w[1].mass() < w[0].mass())
            .count();
        assert!(inversions <= 8, "{inversions}");
        assert!((Element::O.mass() - 15.999).abs() < 1e-9);
    }

    #[test]
    fn radii_are_physical() {
        for element in Element::all() {
            if let (Some(cov), Some(vdw)) = (element.covalent_radius(), element.vdw_radius()) {
                assert!(cov > 0.2 && cov < 3.0, "{element}");
                assert!(vdw > cov, "{element}: vdW {vdw} <= covalent {cov}");
            }
        }
        let defined = Element::all().filter(|e| e.covalent_radius().is_some()).count();
        assert_eq!(defined, 96, "Cordero covers H..Cm");
    }

    #[test]
    fn symbols_parse_in_any_case() {
        assert_eq!(Element::from_symbol("Fe").map(Element::z), Some(26));
        assert_eq!(Element::from_symbol("FE").map(Element::z), Some(26));
        assert_eq!(Element::from_symbol("co").map(Element::z), Some(27));
        assert_eq!(Element::from_symbol("Co").map(Element::z), Some(27));
        assert_eq!(Element::from_symbol("D"), Some(Element::H));
        assert_eq!(Element::from_symbol("X"), Some(Element::DUMMY));
        assert_eq!(Element::from_symbol("Qq"), None);
    }

    #[test]
    fn labels_yield_their_element() {
        let z = |label| Element::from_label(label).map(Element::z);
        assert_eq!(z("Fe1"), Some(26));
        assert_eq!(z("O2-"), Some(8));
        assert_eq!(z("Ti4+"), Some(22));
        assert_eq!(z("Ow"), Some(8), "O plus a suffix, not a symbol");
        assert_eq!(z("Sr"), Some(38));
        assert_eq!(z("C12a"), Some(6));
        assert_eq!(z("Cl1"), Some(17));
        assert_eq!(z("Hg"), Some(80));
        assert_eq!(z("H1A"), Some(1));
        assert_eq!(z("D2"), Some(1));
        assert_eq!(z("1C"), None);
        assert_eq!(z(""), None);
    }

    #[test]
    fn schemes_color_every_element() {
        let sym = |s| Element::from_symbol(s).unwrap();
        assert_eq!(ColorScheme::Jmol.color(sym("Ti")), sym("Ti").color());
        assert_eq!(ColorScheme::Rasmol.color(sym("Ti")), [128, 128, 144]);
        assert_eq!(ColorScheme::Rasmol.color(sym("Fe")), [255, 165, 0]);
        assert_eq!(ColorScheme::Rasmol.color(sym("Sr")), RASMOL_OTHER);
        // Every listed symbol is an element, listed once.
        let listed: Vec<&str> = RASMOL.iter().flat_map(|(s, _)| s.iter().copied()).collect();
        let unique: std::collections::HashSet<_> = listed.iter().collect();
        assert_eq!(unique.len(), listed.len());
        assert!(listed.iter().all(|s| Element::from_symbol(s).is_some()));
    }

    #[test]
    fn colors_unpack_from_hex() {
        assert_eq!(Element::O.color(), [0xFF, 0x0D, 0x0D]);
        assert_eq!(Element::C.color(), [0x90, 0x90, 0x90]);
        assert_eq!(Element::DUMMY.symbol(), "X");
    }
}
