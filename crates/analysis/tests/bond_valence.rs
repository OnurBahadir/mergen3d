//! Bond-valence sums and oxidation states against pymatgen's `BVAnalyzer`.
//! The references in `tests/bond_valence/*.bv.ref` were made by
//! `tools/bond_valence_reference.py` from the same atoms (`*.cell`), with
//! pymatgen's groups of equivalent sites, so the comparison depends neither
//! on how the programs read CIF files nor on their symmetry searches.
//! Regenerate them with
//!
//! ```text
//! cargo test -p mergen3d-analysis --test bond_valence -- --ignored write_cells
//! python -I tools/bond_valence_reference.py crates/analysis/tests/bond_valence
//! ```

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_analysis::bond_valence::{
    EstimateSettings, estimate_oxidation_states, estimate_sums, has_parameters,
};
use mergen3d_core::{Element, Lattice, Site, Structure};
use mergen3d_io::read_file;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/bond_valence")
}

/// Most corpus files kept, smallest first.
const KEEP: usize = 60;
/// Largest cell kept, in atoms.
const MAX_ATOMS: usize = 120;

fn anion(element: Element) -> bool {
    matches!(element.symbol(), "N" | "O" | "F" | "S" | "Cl" | "Se" | "Br" | "Te" | "I")
}

/// Lattice rows, then `symbol occupancy x y z B` per atom (B unused).
fn cell_text(name: &str, s: &Structure) -> String {
    let lattice = s.lattice.unwrap();
    let mut out = format!("# {name}\nlattice\n");
    for v in lattice.vectors() {
        let _ = writeln!(out, "{:.10} {:.10} {:.10}", v.x, v.y, v.z);
    }
    let _ = writeln!(out, "atoms {}", s.atoms.len());
    for (i, &p) in s.atoms.positions().iter().enumerate() {
        let (element, occupancy, _) = s.atoms.species(i);
        let f = lattice.to_fractional(p);
        let _ = writeln!(
            out,
            "{} {:.6} {:.10} {:.10} {:.10} 0",
            element.symbol(),
            occupancy,
            f.x,
            f.y,
            f.z
        );
    }
    out
}

/// Whether the occupancies at some position add up to more than 1 (a slip
/// in the file, which pymatgen refuses).
fn overfilled(s: &Structure) -> bool {
    let lattice = s.lattice.unwrap();
    let mut totals: std::collections::HashMap<[i64; 3], f64> = Default::default();
    for (i, &p) in s.atoms.positions().iter().enumerate() {
        let key = lattice.to_fractional(p).to_array().map(|x| {
            let x = x - x.floor();
            ((x * 1e6).round() as i64).rem_euclid(1_000_000)
        });
        *totals.entry(key).or_default() += f64::from(s.atoms.occupancies()[i]);
    }
    totals.values().any(|&t| t > 1.001)
}

/// Writes `.cell` files of the corpus crystals with anions whose elements
/// all have bond-valence parameters.
#[test]
#[ignore = "a helper: writes tests/bond_valence/*.cell"]
fn write_cells() {
    let dir = data();
    std::fs::create_dir_all(&dir).unwrap();
    let mut chosen = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(workspace().join("tests/corpus/cod"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "cif"))
        .collect();
    files.sort();
    for path in files {
        let Ok(mut file) = read_file(&path) else { continue };
        let s = file.structures.remove(0);
        let elements = s.atoms.elements();
        let usable = s.is_periodic()
            && !s.atoms.is_empty()
            && s.atoms.len() <= MAX_ATOMS
            && elements.iter().any(|&e| anion(e))
            && elements.iter().all(|&e| has_parameters(e))
            && !overfilled(&s);
        if usable {
            chosen.push((
                s.atoms.len(),
                path.file_stem().unwrap().to_string_lossy().into_owned(),
                s,
            ));
        }
    }
    chosen.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let mut list = String::new();
    for (_, id, s) in chosen.into_iter().take(KEEP) {
        let name = format!("cod-{id}");
        std::fs::write(dir.join(format!("{name}.cell")), cell_text(&name, &s)).unwrap();
        list.push_str(&name);
        list.push('\n');
    }
    std::fs::write(dir.join("cells.txt"), list).unwrap();
}

/// The cells compared, as `write_cells` listed them.
fn cells() -> Vec<PathBuf> {
    let list = std::fs::read_to_string(data().join("cells.txt")).unwrap();
    list.lines().map(|name| data().join(format!("{name}.cell"))).collect()
}

fn read_cell(text: &str) -> Structure {
    let mut lines = text.lines().filter(|l| !l.starts_with('#'));
    assert_eq!(lines.next(), Some("lattice"));
    let mut row = || {
        let v: Vec<f64> =
            lines.next().unwrap().split_whitespace().map(|x| x.parse().unwrap()).collect();
        DVec3::new(v[0], v[1], v[2])
    };
    let lattice = Lattice::new(row(), row(), row()).unwrap();
    let mut s = Structure::crystal("cell", lattice);
    let count: usize = lines.next().unwrap().strip_prefix("atoms ").unwrap().parse().unwrap();
    for (i, line) in lines.take(count).enumerate() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let element = Element::from_symbol(f[0]).unwrap();
        let n: Vec<f64> = f[1..].iter().map(|x| x.parse().unwrap()).collect();
        // One site per atom: no two atoms are alternatives of one site.
        s.sites.push(Site::new(format!("{}{i}", f[0]), element).with_occupancy(n[0]));
        let position = lattice.to_cartesian(DVec3::new(n[1], n[2], n[3]));
        s.atoms.push(position, element, n[0] as f32, i as u32);
    }
    assert_eq!(s.atoms.len(), count);
    s
}

/// Per atom: pymatgen's group, the sum of its site, and its state (or the
/// error pymatgen raised).
struct Reference {
    groups: Vec<u32>,
    sums: Vec<f64>,
    states: Result<Vec<i8>, String>,
}

fn read_reference(text: &str) -> Reference {
    let mut groups = Vec::new();
    let mut sums = Vec::new();
    let mut states = Vec::new();
    let mut error = None;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        if let Some(message) = line.strip_prefix("error ") {
            error = Some(message.to_owned());
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        groups.push(f[0].parse().unwrap());
        sums.push(f[1].parse().unwrap());
        states.push(f[2].parse().unwrap_or(0));
    }
    Reference { groups, sums, states: error.map_or(Ok(states), Err) }
}

#[test]
fn oxidation_states_match_pymatgen() {
    let cells = cells();
    assert!(cells.len() >= 40, "only {} cells", cells.len());
    let settings = EstimateSettings::default();
    let (mut assigned, mut refused, mut atoms) = (0, 0, 0);
    for cell in &cells {
        let name = cell.file_stem().unwrap().to_string_lossy();
        let s = read_cell(&std::fs::read_to_string(cell).unwrap());
        let reference =
            read_reference(&std::fs::read_to_string(cell.with_extension("bv.ref")).unwrap());
        assert_eq!(reference.sums.len(), s.atoms.len(), "{name}");

        for (i, (&ours, &theirs)) in
            estimate_sums(&s, settings).iter().zip(&reference.sums).enumerate()
        {
            assert!(
                (ours - theirs).abs() <= 1e-6 * theirs.abs().max(1.0),
                "{name} atom {i}: sum {ours} vs pymatgen {theirs}"
            );
        }
        let ours = estimate_oxidation_states(&s, &reference.groups, settings);
        match (&ours, &reference.states) {
            (Ok(ours), Ok(theirs)) => {
                assert_eq!(ours, theirs, "{name}");
                assigned += 1;
                atoms += ours.len();
            }
            (Err(_), Err(_)) => refused += 1,
            _ => panic!("{name}: ours {ours:?}, pymatgen {:?}", reference.states),
        }
    }
    assert!(assigned >= 30, "only {assigned} assignments compared ({refused} refused by both)");
    eprintln!("{assigned} structures ({atoms} atoms) assigned alike, {refused} refused by both");
}
