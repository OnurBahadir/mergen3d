//! Crystal structures and molecules.
//!
//! A [`Structure`] keeps two levels:
//! - [`Site`]s: labelled, crystallographically distinct entries such as the
//!   rows of a CIF asymmetric unit. Formats without labels group atoms by
//!   element into one site each.
//! - [`Atoms`]: every atom of the cell (or molecule) in struct-of-arrays
//!   form, each pointing at its site. This is what gets drawn.
//!
//! A disordered (mixed) position is several atoms at the same place, one
//! per species, each with its own occupancy, as in CIF.

use std::collections::BTreeMap;

use glam::DVec3;

use crate::element::Element;
use crate::lattice::Lattice;
use crate::symop::{SymOp, orbit, snap_fraction};

/// A labelled, crystallographically distinct site.
#[derive(Clone, Debug, PartialEq)]
pub struct Site {
    pub label: String,
    pub element: Element,
    pub occupancy: f64,
    /// Formal charge from the type symbol (`Fe3+` → 3).
    pub oxidation: Option<i8>,
    /// Fractional position as read from the file (asymmetric unit). `None`
    /// for sites that only group atoms, like the element sites of XYZ.
    pub fract: Option<DVec3>,
    /// Isotropic displacement parameter U in Å².
    pub u_iso: Option<f64>,
    /// Anisotropic U11, U22, U33, U12, U13, U23 in Å².
    pub u_aniso: Option<[f64; 6]>,
}

impl Site {
    pub fn new(label: impl Into<String>, element: Element) -> Self {
        Self {
            label: label.into(),
            element,
            occupancy: 1.0,
            oxidation: None,
            fract: None,
            u_iso: None,
            u_aniso: None,
        }
    }

    pub fn at(mut self, fract: DVec3) -> Self {
        self.fract = Some(fract);
        self
    }

    pub fn with_occupancy(mut self, occupancy: f64) -> Self {
        self.occupancy = occupancy;
        self
    }
}

/// All atoms, struct-of-arrays. The four arrays always have equal length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Atoms {
    positions: Vec<DVec3>,
    elements: Vec<Element>,
    occupancies: Vec<f32>,
    sites: Vec<u32>,
}

impl Atoms {
    pub fn with_capacity(n: usize) -> Self {
        Self {
            positions: Vec::with_capacity(n),
            elements: Vec::with_capacity(n),
            occupancies: Vec::with_capacity(n),
            sites: Vec::with_capacity(n),
        }
    }

    pub fn len(&self) -> usize {
        self.positions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    /// Cartesian positions in Å.
    pub fn positions(&self) -> &[DVec3] {
        &self.positions
    }

    pub fn positions_mut(&mut self) -> &mut [DVec3] {
        &mut self.positions
    }

    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    pub fn occupancies(&self) -> &[f32] {
        &self.occupancies
    }

    /// Index into [`Structure::sites`] for each atom.
    pub fn sites(&self) -> &[u32] {
        &self.sites
    }

    /// Appends an atom. Callers keep `site` a valid index into the
    /// structure's sites ([`Structure::validate`] checks).
    pub fn push(&mut self, position: DVec3, element: Element, occupancy: f32, site: u32) {
        self.positions.push(position);
        self.elements.push(element);
        self.occupancies.push(occupancy);
        self.sites.push(site);
    }

    /// Element, occupancy and site of atom `index`.
    pub fn species(&self, index: usize) -> (Element, f32, u32) {
        (self.elements[index], self.occupancies[index], self.sites[index])
    }

    /// Gives atom `index` another element, occupancy and site.
    pub fn set_species(&mut self, index: usize, element: Element, occupancy: f32, site: u32) {
        self.elements[index] = element;
        self.occupancies[index] = occupancy;
        self.sites[index] = site;
    }

    /// The atoms at `rows`, in that order.
    pub fn gather(&self, rows: &[usize]) -> Atoms {
        let mut atoms = Atoms::with_capacity(rows.len());
        for &i in rows {
            atoms.push(self.positions[i], self.elements[i], self.occupancies[i], self.sites[i]);
        }
        atoms
    }

    /// Renumbers sites: atom sites `s` become `map[s]`.
    pub fn remap_sites(&mut self, map: &[u32]) {
        for site in &mut self.sites {
            *site = map[*site as usize];
        }
    }
}

/// Bond order as files record it (MOL/SDF bond types).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BondOrder {
    Single,
    Double,
    Triple,
    Aromatic,
    /// Any other MOL bond type code.
    Other(u8),
}

impl BondOrder {
    pub fn from_mol_code(code: u8) -> Self {
        match code {
            1 => Self::Single,
            2 => Self::Double,
            3 => Self::Triple,
            4 => Self::Aromatic,
            other => Self::Other(other),
        }
    }

    pub fn mol_code(self) -> u8 {
        match self {
            Self::Single => 1,
            Self::Double => 2,
            Self::Triple => 3,
            Self::Aromatic => 4,
            Self::Other(code) => code,
        }
    }
}

/// An explicit bond read from a file (MOL/SDF, PDB `CONECT`). Bonds found
/// by distance search arrive in Phase 2 and are not stored here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bond {
    pub a: u32,
    pub b: u32,
    pub order: BondOrder,
}

/// Symmetry as the file states it. Detected symmetry lives in the
/// `mergen3d-symmetry` crate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeclaredSymmetry {
    pub hm_symbol: Option<String>,
    pub hall_symbol: Option<String>,
    pub number: Option<u16>,
    /// The operations the atoms were expanded with.
    pub ops: Vec<SymOp>,
}

/// Values of an extra per-atom property, one row per atom.
#[derive(Clone, Debug, PartialEq)]
pub enum ColumnData {
    Real { width: usize, values: Vec<f64> },
    Integer { width: usize, values: Vec<i64> },
    Logical { width: usize, values: Vec<bool> },
    Text(Vec<String>),
}

impl ColumnData {
    pub fn width(&self) -> usize {
        match self {
            Self::Real { width, .. }
            | Self::Integer { width, .. }
            | Self::Logical { width, .. } => *width,
            Self::Text(_) => 1,
        }
    }

    pub fn rows(&self) -> usize {
        let len = match self {
            Self::Real { values, .. } => values.len(),
            Self::Integer { values, .. } => values.len(),
            Self::Logical { values, .. } => values.len(),
            Self::Text(values) => values.len(),
        };
        len / self.width().max(1)
    }
}

/// An extra per-atom property: selective dynamics, forces, PDB residue
/// fields, extXYZ arrays.
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    pub data: ColumnData,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum StructureError {
    #[error("atom {atom} points at site {site}, but there are {sites} sites")]
    SiteIndex { atom: usize, site: u32, sites: usize },
    #[error("column {name:?} has {rows} rows for {atoms} atoms")]
    ColumnLength { name: String, rows: usize, atoms: usize },
    #[error("bond {a}-{b} refers to a missing atom")]
    BondIndex { a: u32, b: u32 },
    #[error("atom {0} has a non-finite position")]
    NonFinite(usize),
}

/// Options for building the cell contents from an asymmetric unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpandOptions {
    /// Symmetry images closer than this (Å) are one atom.
    pub merge_tolerance: f64,
    /// Coordinates within this of a multiple of 1/12 snap onto it first.
    pub snap_tolerance: f64,
}

impl Default for ExpandOptions {
    fn default() -> Self {
        Self { merge_tolerance: 0.01, snap_tolerance: 5e-4 }
    }
}

/// A crystal (with a lattice) or a molecule (without).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Structure {
    pub title: String,
    pub lattice: Option<Lattice>,
    /// Periodic directions; all false for molecules.
    pub pbc: [bool; 3],
    pub sites: Vec<Site>,
    pub atoms: Atoms,
    pub bonds: Vec<Bond>,
    pub symmetry: Option<DeclaredSymmetry>,
    pub columns: Vec<Column>,
    /// Other key–value data from the file, kept for writing it back.
    pub info: Vec<(String, String)>,
}

impl Structure {
    /// An empty molecule.
    pub fn molecule(title: impl Into<String>) -> Self {
        Self { title: title.into(), ..Self::default() }
    }

    /// An empty crystal, periodic in all three directions.
    pub fn crystal(title: impl Into<String>, lattice: Lattice) -> Self {
        Self { title: title.into(), lattice: Some(lattice), pbc: [true; 3], ..Self::default() }
    }

    /// A crystal built from an asymmetric unit: every site with a
    /// fractional position is expanded by `ops` into the full cell, wrapped
    /// into it. With only the identity (P1) positions are kept as given.
    pub fn from_asymmetric_unit(
        title: impl Into<String>,
        lattice: Lattice,
        sites: Vec<Site>,
        symmetry: DeclaredSymmetry,
        options: ExpandOptions,
    ) -> Self {
        let mut structure = Self::crystal(title, lattice);
        let ops =
            if symmetry.ops.is_empty() { vec![SymOp::IDENTITY] } else { symmetry.ops.clone() };
        for site in sites {
            let index = structure.sites.len() as u32;
            // Sites without a position carry no atoms but are kept.
            if let Some(fract) = site.fract {
                for image in site_images(&ops, fract, &lattice, options) {
                    structure.atoms.push(
                        lattice.to_cartesian(image),
                        site.element,
                        site.occupancy as f32,
                        index,
                    );
                }
            }
            structure.sites.push(site);
        }
        structure.symmetry = Some(symmetry);
        structure
    }

    /// The operations the atoms were expanded with; the identity alone if
    /// none are declared.
    pub fn operations(&self) -> Vec<SymOp> {
        match &self.symmetry {
            Some(symmetry) if !symmetry.ops.is_empty() => symmetry.ops.clone(),
            _ => vec![SymOp::IDENTITY],
        }
    }

    pub fn is_periodic(&self) -> bool {
        self.lattice.is_some() && self.pbc.iter().any(|&p| p)
    }

    pub fn add_site(&mut self, site: Site) -> u32 {
        self.sites.push(site);
        (self.sites.len() - 1) as u32
    }

    /// The site named after `element`, created on first use. Formats
    /// without labels (XYZ, POSCAR) group their atoms this way.
    pub fn element_site(&mut self, element: Element) -> u32 {
        let found = self
            .sites
            .iter()
            .position(|s| s.element == element && s.fract.is_none() && s.label == element.symbol());
        match found {
            Some(index) => index as u32,
            None => self.add_site(Site::new(element.symbol(), element)),
        }
    }

    /// Appends an atom at a Cartesian position (Å) on `site`, taking its
    /// element and occupancy from the site. Returns the atom index.
    ///
    /// # Panics
    /// If `site` is out of range.
    pub fn push_atom(&mut self, position: DVec3, site: u32) -> usize {
        let s = &self.sites[site as usize];
        self.atoms.push(position, s.element, s.occupancy as f32, site);
        self.atoms.len() - 1
    }

    /// Fractional position of atom `index`, for crystals.
    pub fn fractional(&self, index: usize) -> Option<DVec3> {
        Some(self.lattice?.to_fractional(self.atoms.positions[index]))
    }

    /// Occupancy-weighted atom count per element, in Hill order.
    pub fn composition(&self) -> Vec<(Element, f64)> {
        let mut counts: BTreeMap<Element, f64> = BTreeMap::new();
        for (&element, &occupancy) in self.atoms.elements.iter().zip(&self.atoms.occupancies) {
            *counts.entry(element).or_default() += f64::from(occupancy);
        }
        let mut list: Vec<(Element, f64)> = counts.into_iter().collect();
        hill_sort(&mut list);
        list
    }

    /// Hill-order formula of the cell contents, e.g. `O3SrTi`; counts that
    /// are not whole numbers print with up to three decimals.
    pub fn formula(&self) -> String {
        format_formula(&self.composition(), "")
    }

    /// The formula divided by the largest common factor of its counts, and
    /// that factor (formula units per cell). Non-integer compositions are
    /// returned unreduced with a factor of 1.
    pub fn reduced_formula(&self) -> (String, u32) {
        let composition = self.composition();
        let whole: Option<Vec<u64>> = composition
            .iter()
            .map(|&(_, n)| {
                let r = n.round();
                ((n - r).abs() < 1e-3 && r >= 1.0).then_some(r as u64)
            })
            .collect();
        let Some(counts) = whole else { return (format_formula(&composition, ""), 1) };
        let factor = counts.iter().copied().reduce(gcd).unwrap_or(1).max(1);
        let reduced: Vec<(Element, f64)> = composition
            .iter()
            .zip(&counts)
            .map(|(&(element, _), &n)| (element, (n / factor) as f64))
            .collect();
        (format_formula(&reduced, ""), factor as u32)
    }

    /// Center and radius (Å) of a sphere holding all atom centers.
    pub fn bounding_sphere(&self) -> (DVec3, f64) {
        let positions = &self.atoms.positions;
        if positions.is_empty() {
            return (DVec3::ZERO, 0.0);
        }
        let (min, max) = positions.iter().fold(
            (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY)),
            |(lo, hi), &p| (lo.min(p), hi.max(p)),
        );
        let center = 0.5 * (min + max);
        let radius = positions.iter().map(|p| p.distance(center)).fold(0.0, f64::max);
        (center, radius)
    }

    /// Checks the internal invariants; readers call this before returning.
    pub fn validate(&self) -> Result<(), StructureError> {
        let n = self.atoms.len();
        for (atom, &site) in self.atoms.sites.iter().enumerate() {
            if site as usize >= self.sites.len() {
                return Err(StructureError::SiteIndex { atom, site, sites: self.sites.len() });
            }
        }
        if let Some(atom) = self.atoms.positions.iter().position(|p| !p.is_finite()) {
            return Err(StructureError::NonFinite(atom));
        }
        for column in &self.columns {
            let rows = column.data.rows();
            if rows != n {
                return Err(StructureError::ColumnLength {
                    name: column.name.clone(),
                    rows,
                    atoms: n,
                });
            }
        }
        if let Some(bond) = self.bonds.iter().find(|b| b.a as usize >= n || b.b as usize >= n) {
            return Err(StructureError::BondIndex { a: bond.a, b: bond.b });
        }
        Ok(())
    }

    pub fn column(&self, name: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.name == name)
    }
}

/// The fractional positions of a site's atoms in the cell: its images under
/// `ops`, wrapped into the cell, images closer than the merge tolerance
/// counted once. Positions near multiples of 1/12 snap onto them first.
/// With only the identity (P1) the position is kept as given.
pub fn site_images(
    ops: &[SymOp],
    fract: DVec3,
    lattice: &Lattice,
    options: ExpandOptions,
) -> Vec<DVec3> {
    if ops.iter().all(SymOp::is_identity) {
        return vec![fract];
    }
    let snapped = fract.map(|x| snap_fraction(x, options.snap_tolerance));
    orbit(ops, snapped, lattice, options.merge_tolerance)
}

/// Hill order: C, then H, then the rest alphabetically; without carbon,
/// everything alphabetically.
pub(crate) fn hill_sort(list: &mut [(Element, f64)]) {
    let has_carbon = list.iter().any(|&(e, _)| e == Element::C);
    let rank = |e: Element| -> (u8, &'static str) {
        match e {
            Element::C if has_carbon => (0, ""),
            Element::H if has_carbon => (1, ""),
            _ => (2, e.symbol()),
        }
    };
    list.sort_by(|a, b| rank(a.0).cmp(&rank(b.0)));
}

/// `[(O, 3), (Sr, 1), (Ti, 1)]` → `O3SrTi` (with `separator` between
/// elements, e.g. `" "` for CIF's `O3 Sr Ti`).
pub fn format_formula(composition: &[(Element, f64)], separator: &str) -> String {
    composition
        .iter()
        .map(|&(element, n)| {
            let count = if (n - 1.0).abs() < 1e-6 {
                String::new()
            } else if (n - n.round()).abs() < 1e-6 {
                format!("{}", n.round() as i64)
            } else {
                let text = format!("{n:.3}");
                text.trim_end_matches('0').trim_end_matches('.').to_owned()
            };
            format!("{element}{count}")
        })
        .collect::<Vec<_>>()
        .join(separator)
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lattice::LatticeParameters;

    pub(crate) fn srtio3() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(3.905)).unwrap();
        let el = |s| Element::from_symbol(s).unwrap();
        let sites = vec![
            Site::new("Sr1", el("Sr")).at(DVec3::ZERO),
            Site::new("Ti1", el("Ti")).at(DVec3::splat(0.5)),
            Site::new("O1", el("O")).at(DVec3::new(0.0, 0.5, 0.5)),
        ];
        // The rotations of m-3m that matter for these sites: the 3-fold axis.
        let ops = ["x,y,z", "z,x,y", "y,z,x", "-x,-y,-z"]
            .iter()
            .map(|s| SymOp::parse(s).unwrap())
            .collect();
        let symmetry = DeclaredSymmetry { number: Some(221), ops, ..Default::default() };
        Structure::from_asymmetric_unit(
            "SrTiO3",
            lattice,
            sites,
            symmetry,
            ExpandOptions::default(),
        )
    }

    #[test]
    fn asymmetric_unit_expands() {
        let s = srtio3();
        assert_eq!(s.atoms.len(), 5);
        assert_eq!(s.sites.len(), 3);
        assert_eq!(s.atoms.sites(), &[0, 1, 2, 2, 2]);
        s.validate().unwrap();
        assert_eq!(s.formula(), "O3SrTi");
        assert_eq!(s.reduced_formula(), ("O3SrTi".into(), 1));
    }

    #[test]
    fn thirds_written_as_decimals_merge() {
        // 2b of P6_3/mmc-like ops: (1/3, 2/3, 1/4) given as 0.333, 0.667.
        let p =
            LatticeParameters { a: 30.0, b: 30.0, c: 5.0, alpha: 90.0, beta: 90.0, gamma: 120.0 };
        let lattice = Lattice::from_parameters(p).unwrap();
        let ops =
            ["x,y,z", "-y,x-y,z", "-x+y,-x,z"].iter().map(|s| SymOp::parse(s).unwrap()).collect();
        let symmetry = DeclaredSymmetry { ops, ..Default::default() };
        let site = Site::new("Ga1", Element::from_symbol("Ga").unwrap())
            .at(DVec3::new(0.333, 0.667, 0.25));
        let s = Structure::from_asymmetric_unit(
            "t",
            lattice,
            vec![site],
            symmetry,
            ExpandOptions::default(),
        );
        assert_eq!(s.atoms.len(), 1, "on the 3-fold axis");
    }

    #[test]
    fn element_sites_are_shared() {
        let mut s = Structure::molecule("water");
        let o = s.element_site(Element::O);
        let h = s.element_site(Element::H);
        assert_eq!(s.element_site(Element::H), h);
        s.push_atom(DVec3::ZERO, o);
        s.push_atom(DVec3::new(0.96, 0.0, 0.0), h);
        s.push_atom(DVec3::new(-0.24, 0.93, 0.0), h);
        assert_eq!(s.formula(), "H2O");
        assert!(!s.is_periodic());
        s.validate().unwrap();
    }

    #[test]
    fn hill_order_puts_carbon_first() {
        let mut s = Structure::molecule("ethanol");
        for (symbol, n) in [("O", 1), ("H", 6), ("C", 2)] {
            let site = s.element_site(Element::from_symbol(symbol).unwrap());
            for _ in 0..n {
                s.push_atom(DVec3::ZERO, site);
            }
        }
        assert_eq!(s.formula(), "C2H6O");
    }

    #[test]
    fn partial_occupancy_counts_fractionally() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let sites = vec![
            Site::new("Fe1", Element::from_symbol("Fe").unwrap())
                .at(DVec3::ZERO)
                .with_occupancy(0.75),
            Site::new("Co1", Element::from_symbol("Co").unwrap())
                .at(DVec3::ZERO)
                .with_occupancy(0.25),
            Site::new("O1", Element::O).at(DVec3::splat(0.5)),
        ];
        let s = Structure::from_asymmetric_unit(
            "t",
            lattice,
            sites,
            DeclaredSymmetry::default(),
            ExpandOptions::default(),
        );
        assert_eq!(s.atoms.len(), 3, "mixed site keeps one atom per species");
        assert_eq!(s.formula(), "Co0.25Fe0.75O");
        assert_eq!(s.reduced_formula().1, 1);
    }

    #[test]
    fn reduced_formula_finds_z() {
        let mut s = srtio3();
        // Double the cell contents by hand.
        let positions: Vec<DVec3> = s.atoms.positions().to_vec();
        let sites: Vec<u32> = s.atoms.sites().to_vec();
        for (p, site) in positions.into_iter().zip(sites) {
            s.push_atom(p + DVec3::X * 3.905, site);
        }
        assert_eq!(s.reduced_formula(), ("O3SrTi".into(), 2));
    }

    #[test]
    fn validation_catches_bad_columns_and_bonds() {
        let mut s = srtio3();
        s.columns.push(Column {
            name: "forces".into(),
            data: ColumnData::Real { width: 3, values: vec![0.0; 3 * 4] },
        });
        assert!(matches!(s.validate(), Err(StructureError::ColumnLength { rows: 4, .. })));
        s.columns.clear();
        s.bonds.push(Bond { a: 0, b: 9, order: BondOrder::Single });
        assert!(matches!(s.validate(), Err(StructureError::BondIndex { .. })));
    }

    #[test]
    fn bounding_sphere_holds_every_atom() {
        let s = srtio3();
        let (center, radius) = s.bounding_sphere();
        for p in s.atoms.positions() {
            assert!(p.distance(center) <= radius + 1e-12);
        }
    }
}
