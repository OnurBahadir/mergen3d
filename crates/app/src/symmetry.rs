//! What the Symmetry panel shows: the space group, the Wyckoff positions
//! the atoms occupy and every operation with what it does in space.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use mergen3d_core::Structure;
use mergen3d_symmetry::Analysis;
use mergen3d_symmetry::geometry::geometry;

/// Site labels listed at most in a Wyckoff row.
const LISTED_SITES: usize = 6;

/// The Symmetry panel's content; cheap to clone (a few hundred rows).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SymmetryInfo {
    pub facts: Vec<(&'static str, String)>,
    pub wyckoff: Vec<WyckoffRow>,
    pub operations: Vec<OperationRow>,
    /// Why no space group is given, when none is.
    pub missing: Option<String>,
    /// Everything as plain text, for the clipboard.
    pub text: String,
}

/// The atoms on one Wyckoff position.
#[derive(Clone, Debug, PartialEq)]
pub struct WyckoffRow {
    /// Multiplicity in this cell and letter: `3c`.
    pub position: String,
    pub site_symmetry: String,
    /// Orbits (sets of equivalent atoms) on it.
    pub orbits: usize,
    pub atoms: usize,
    /// Site labels of the orbits, `O1 O2`, shortened when many.
    pub sites: String,
}

/// One operation of the group.
#[derive(Clone, Debug, PartialEq)]
pub struct OperationRow {
    /// `-y+1/2,x,z+1/4`.
    pub xyz: String,
    /// International Tables symbol and location: `4+(0,0,1/4) 0,1/2,z`.
    pub symbol: String,
    /// `fourfold screw`.
    pub name: String,
}

/// The panel for `structure` with the space group `analysis` found, or
/// `missing` saying why there is none. `note` follows the group's name
/// (e.g. `parent cell` for the demo); `declared` and `magnetic` are what
/// the file says.
pub fn symmetry_info(
    structure: &Structure,
    analysis: Option<&Analysis>,
    missing: Option<String>,
    note: Option<&str>,
    declared: Option<String>,
    magnetic: Option<String>,
) -> SymmetryInfo {
    let mut info = SymmetryInfo::default();
    let Some(a) = analysis else {
        info.missing = Some(missing.unwrap_or_else(|| "No space group was found.".to_owned()));
        if let Some(declared) = declared {
            info.facts.push(("Declared", declared));
        }
        if let Some(magnetic) = magnetic {
            info.facts.push(("Magnetic group", magnetic));
        }
        info.text = text(&info);
        return info;
    };
    let note = note.map(|n| format!(" · {n}")).unwrap_or_default();
    let facts = &mut info.facts;
    facts.push(("Space group", format!("{} (No. {}){note}", a.hm_compact(), a.number)));
    if a.hm_full.split_whitespace().collect::<String>() != a.hm_compact() {
        facts.push(("Full symbol", a.hm_full.clone()));
    }
    facts.push(("Hall symbol", a.hall_symbol.clone()));
    facts.push(("Crystal system", a.crystal_system().name().to_owned()));
    facts.push(("Crystal class", a.point_group().to_owned()));
    facts.push(("Bravais lattice", a.bravais_lattice()));
    facts.push(("Operations", format!("{} in this cell", a.operations.len())));
    let tolerance = format!("{:.6}", a.symprec);
    let tolerance = tolerance.trim_end_matches('0').trim_end_matches('.');
    facts.push(("Tolerance", format!("{tolerance} Å")));
    if let Some(declared) = declared {
        facts.push(("Declared", declared));
    }
    if let Some(magnetic) = magnetic {
        facts.push(("Magnetic group", magnetic));
    }

    info.wyckoff = wyckoff_rows(structure, a);
    info.operations = a
        .operations
        .iter()
        .map(|op| {
            let g = geometry(op);
            OperationRow { xyz: op.to_string(), symbol: g.text(), name: g.name() }
        })
        .collect();
    info.text = text(&info);
    info
}

/// Wyckoff positions by letter, with their orbits and atoms.
fn wyckoff_rows(structure: &Structure, a: &Analysis) -> Vec<WyckoffRow> {
    if a.orbits.len() != structure.atoms.len() {
        return Vec::new();
    }
    // Atoms per orbit, by its first atom.
    let mut orbit_size: BTreeMap<u32, usize> = BTreeMap::new();
    for &first in &a.orbits {
        *orbit_size.entry(first).or_default() += 1;
    }
    struct Letter {
        multiplicity: usize,
        site_symmetry: String,
        orbits: usize,
        atoms: usize,
        labels: Vec<String>,
    }
    let mut letters: BTreeMap<char, Letter> = BTreeMap::new();
    for (&first, &size) in &orbit_size {
        let atom = first as usize;
        let letter = a.wyckoff[atom];
        let site = structure.atoms.sites()[atom] as usize;
        let label = structure.sites.get(site).map_or_else(String::new, |s| s.label.clone());
        let entry = letters.entry(letter).or_insert_with(|| Letter {
            multiplicity: a.multiplicity(size),
            site_symmetry: a.site_symmetry[atom].clone(),
            orbits: 0,
            atoms: 0,
            labels: Vec::new(),
        });
        entry.orbits += 1;
        entry.atoms += size;
        if !entry.labels.contains(&label) {
            entry.labels.push(label);
        }
    }
    letters
        .into_iter()
        .map(|(letter, l)| {
            let mut sites =
                l.labels.iter().take(LISTED_SITES).cloned().collect::<Vec<_>>().join(" ");
            if l.labels.len() > LISTED_SITES {
                let _ = write!(sites, " … +{}", l.labels.len() - LISTED_SITES);
            }
            WyckoffRow {
                position: format!("{}{letter}", l.multiplicity),
                site_symmetry: l.site_symmetry,
                orbits: l.orbits,
                atoms: l.atoms,
                sites,
            }
        })
        .collect()
}

fn text(info: &SymmetryInfo) -> String {
    let mut out = String::new();
    if let Some(missing) = &info.missing {
        let _ = writeln!(out, "{missing}");
    }
    for (key, value) in &info.facts {
        let _ = writeln!(out, "{key:<16}{value}");
    }
    if !info.wyckoff.is_empty() {
        let _ = writeln!(out, "\nWyckoff  Site sym.  Orbits  Atoms  Sites");
        for w in &info.wyckoff {
            let _ = writeln!(
                out,
                "{:<8} {:<10} {:>6} {:>6}  {}",
                w.position, w.site_symmetry, w.orbits, w.atoms, w.sites
            );
        }
    }
    if !info.operations.is_empty() {
        let _ = writeln!(out, "\n  #  Operation              Symbol");
        for (i, op) in info.operations.iter().enumerate() {
            let _ = writeln!(out, "{:>3}  {:<22} {}", i + 1, op.xyz, op.symbol);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use mergen3d_core::{
        DeclaredSymmetry, Element, ExpandOptions, Lattice, LatticeParameters, Site,
    };
    use mergen3d_symmetry::{DEFAULT_SYMPREC, analyze, tables};

    use super::*;

    #[test]
    fn rutile_lists_group_positions_and_operations() {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 4.594,
            b: 4.594,
            c: 2.959,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let mut ti = Site::new("Ti1", Element::from_symbol("Ti").unwrap());
        ti.fract = Some(glam::DVec3::ZERO);
        let mut o = Site::new("O1", Element::O);
        o.fract = Some(glam::DVec3::new(0.3048, 0.3048, 0.0));
        let ops = tables::operations_for_number(136).unwrap();
        let symmetry = DeclaredSymmetry { number: Some(136), ops, ..Default::default() };
        let structure = Structure::from_asymmetric_unit(
            "rutile",
            lattice,
            vec![ti, o],
            symmetry,
            ExpandOptions::default(),
        );
        let analysis = analyze(&structure, DEFAULT_SYMPREC).unwrap();
        let info = symmetry_info(&structure, Some(&analysis), None, None, None, None);
        assert_eq!(info.facts[0], ("Space group", "P4_2/mnm (No. 136)".to_owned()));
        let class = info.facts.iter().find(|(k, _)| *k == "Crystal class").unwrap();
        assert_eq!(class.1, "4/mmm");
        let positions: Vec<&str> = info.wyckoff.iter().map(|w| w.position.as_str()).collect();
        assert_eq!(positions, ["2a", "4f"]);
        assert_eq!(info.wyckoff[1].sites, "O1");
        assert_eq!(info.operations.len(), 16);
        assert_eq!(info.operations[0].symbol, "1");
        // P4₂/mnm has fourfold screws 4₂ and n-glides.
        assert!(info.operations.iter().any(|o| o.symbol.starts_with("4+(0,0,1/2)")));
        assert!(info.operations.iter().any(|o| o.name == "n-glide"));
        assert!(info.text.contains("4f"));

        let none = symmetry_info(&structure, None, Some("why".into()), None, None, None);
        assert_eq!(none.missing.as_deref(), Some("why"));
        assert!(none.operations.is_empty());
    }
}
