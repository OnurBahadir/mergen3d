//! The COD corpus in `tests/corpus/cod`: every file reads, every structure
//! survives being written and read again in each format that can hold it,
//! and the detected symmetry matches spglib's on the same cell.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use mergen3d_core::Structure;
use mergen3d_io::{Format, read_file, read_str, write_string};
use mergen3d_symmetry::{DEFAULT_SYMPREC, analyze, symmetry_input, tables};

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every structure of the corpus, keyed `file#block`, read once per test run.
fn corpus() -> &'static [(String, Structure)] {
    static CORPUS: OnceLock<Vec<(String, Structure)>> = OnceLock::new();
    CORPUS.get_or_init(|| {
        let dir = workspace().join("tests/corpus/cod");
        let fetch = "fetch it with `python -I tools/fetch_cod_corpus.py tests/corpus/cod`";
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}; {fetch}", dir.display()))
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "cif"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "the corpus is empty; {fetch}");

        let mut structures = Vec::new();
        let mut failures = String::new();
        for path in files {
            let name = path.file_name().expect("a file").to_string_lossy().into_owned();
            match read_file(&path) {
                Ok(output) => structures.extend(
                    output
                        .structures
                        .into_iter()
                        .enumerate()
                        .map(|(i, s)| (format!("{name}#{i}"), s)),
                ),
                Err(e) => {
                    let _ = writeln!(failures, "{name}: {e}");
                }
            }
        }
        assert!(failures.is_empty(), "files that could not be read:\n{failures}");
        structures
    })
}

#[test]
fn every_structure_survives_every_format() {
    let mut failures = String::new();
    for (key, structure) in corpus() {
        for format in Format::WRITABLE {
            if let Err(message) = round_trip(structure, format) {
                let _ = writeln!(failures, "{key} via {format}: {message}");
            }
        }
    }
    let partial =
        corpus().iter().filter(|(_, s)| s.atoms.occupancies().iter().any(|&o| o < 1.0)).count();
    let atoms = corpus().iter().map(|(_, s)| s.atoms.len()).max().unwrap_or(0);
    eprintln!(
        "{} structures through {} formats; {partial} with partial occupancy; \
         largest {atoms} atoms",
        corpus().len(),
        Format::WRITABLE.len()
    );
    assert!(failures.is_empty(), "{failures}");
}

fn round_trip(s: &Structure, format: Format) -> Result<(), String> {
    let partial = s.atoms.occupancies().iter().any(|&o| o < 1.0);
    let written = write_string(std::slice::from_ref(s), format);
    let whole = matches!(format, Format::Poscar | Format::Xsf | Format::LammpsData);
    if (whole || format.is_input()) && partial {
        // These cannot hold partial occupancy and must say so.
        return match written {
            Err(_) => Ok(()),
            Ok(_) => Err(format!("wrote partial occupancy to {format}")),
        };
    }
    let text = written.map_err(|e| format!("writing: {e}"))?;
    let again =
        read_str(&text, format).map_err(|e| format!("reading back: {e}"))?.structures.remove(0);
    if again.atoms.len() != s.atoms.len() {
        return Err(format!("{} atoms became {}", s.atoms.len(), again.atoms.len()));
    }
    if again.atoms.elements() != s.atoms.elements() {
        return Err("elements changed".into());
    }
    let (position_tolerance, occupancy_tolerance) = match format {
        Format::Cif => (1e-3, 1e-4),
        Format::Poscar | Format::Xyz | Format::Xsf => (1e-6, 1e-6),
        Format::Pdb => (1.5e-3, 5e-3),
        Format::Mol => (2e-4, f32::INFINITY),
        Format::LammpsData => (1e-6, 0.0),
        Format::EspressoInput
        | Format::CastepCell
        | Format::AimsGeometry
        | Format::GaussianInput
        | Format::OrcaInput => (1e-6, 0.0),
        Format::Cube => unreachable!("cube files are not written without a grid"),
    };
    let worst = s
        .atoms
        .positions()
        .iter()
        .zip(again.atoms.positions())
        .map(|(p, q)| match (format, s.lattice, again.lattice) {
            // LAMMPS turns the cell to put a along x: compare fractions.
            (Format::LammpsData, Some(before), Some(after)) => {
                before.to_cartesian(before.to_fractional(*p) - after.to_fractional(*q)).length()
            }
            _ => p.distance(*q),
        })
        .fold(0.0, f64::max);
    if worst > position_tolerance {
        return Err(format!("an atom moved by {worst:.2e} Å"));
    }
    let occupancy = s
        .atoms
        .occupancies()
        .iter()
        .zip(again.atoms.occupancies())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    if occupancy > occupancy_tolerance {
        return Err(format!("an occupancy changed by {occupancy:.2e}"));
    }
    Ok(())
}

/// Relabels a partition by first occurrence, so equal partitions compare equal.
fn canonical(labels: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut seen = HashMap::new();
    labels
        .into_iter()
        .map(|label| {
            let next = seen.len();
            *seen.entry(label).or_insert(next)
        })
        .collect()
}

#[test]
fn detected_symmetry_matches_spglib() {
    let path = workspace().join("tests/corpus/cod/spglib-reference.json");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("{}: {e}; see tools/spglib_reference.py for how to make it", path.display())
    });
    let reference: serde_json::Value = serde_json::from_str(&text).expect("valid JSON");
    let symprec = reference["symprec"].as_f64().expect("symprec");
    let results = reference["results"].as_object().expect("results");

    let mut failures = String::new();
    let mut same_letters = 0;
    for (key, s) in corpus() {
        let Some(expected) = results.get(key) else {
            let _ = writeln!(failures, "{key}: no reference entry (regenerate the reference)");
            continue;
        };
        let input = symmetry_input(s).expect("corpus structures are crystals");
        if expected["positions"].as_u64() != Some(input.positions.len() as u64) {
            let _ = writeln!(
                failures,
                "{key}: the reference was made from a different cell (regenerate it)"
            );
            continue;
        }
        let analysis = match analyze(s, symprec) {
            Ok(analysis) => analysis,
            Err(e) => {
                let _ = writeln!(failures, "{key}: {e}");
                continue;
            }
        };
        let number = expected["number"].as_u64().expect("number");
        if u64::from(analysis.number) != number {
            let _ = writeln!(
                failures,
                "{key}: space group {} ({}), spglib {number} ({})",
                analysis.number,
                analysis.hm_compact(),
                expected["international"]
            );
            continue;
        }
        // Per position, as spglib saw them.
        let mut first_atom = vec![usize::MAX; input.positions.len()];
        for (atom, &position) in input.atom_to_position.iter().enumerate().rev() {
            first_atom[position as usize] = atom;
        }
        // Wyckoff letters depend on the origin and setting each program picks:
        // spinel is 8a/16d/32e or, shifted by (1/2, 1/2, 1/2), 8b/16c/32e.
        // Such a change maps whole Wyckoff positions onto others of the same
        // kind, so require a consistent relabelling and the same site
        // symmetry up to orientation.
        let wyckoffs: String = first_atom.iter().map(|&a| analysis.wyckoff[a]).collect();
        let spglib_wyckoffs = expected["wyckoffs"].as_str().expect("wyckoffs");
        if wyckoffs == spglib_wyckoffs {
            same_letters += 1;
        } else if !relabelling(&wyckoffs, spglib_wyckoffs) {
            let _ =
                writeln!(failures, "{key}: Wyckoff letters {wyckoffs}, spglib {spglib_wyckoffs}");
        }
        let spglib_sites = expected["site_symmetry_symbols"].as_array().expect("site symmetry");
        for (position, (&a, theirs)) in first_atom.iter().zip(spglib_sites).enumerate() {
            let theirs = theirs.as_str().expect("symbol");
            if unoriented(&analysis.site_symmetry[a]) != unoriented(theirs) {
                let _ = writeln!(
                    failures,
                    "{key}: site symmetry {} at position {position}, spglib {theirs}",
                    analysis.site_symmetry[a]
                );
                break;
            }
        }
        let orbits = canonical(
            first_atom
                .iter()
                .map(|&a| input.atom_to_position[analysis.orbits[a] as usize] as usize),
        );
        let spglib_orbits = canonical(
            expected["crystallographic_orbits"]
                .as_array()
                .expect("orbits")
                .iter()
                .map(|v| v.as_u64().expect("index") as usize),
        );
        if orbits != spglib_orbits {
            let _ = writeln!(failures, "{key}: symmetry orbits differ from spglib's");
        }
    }
    eprintln!(
        "spglib: {} structures; Wyckoff letters identical for {same_letters}, \
         the rest under another origin choice",
        corpus().len()
    );
    assert!(failures.is_empty(), "{failures}");
}

/// Whether one letter string turns into the other by renaming letters
/// one-to-one.
fn relabelling(ours: &str, theirs: &str) -> bool {
    let (mut forward, mut backward) = (HashMap::new(), HashMap::new());
    ours.chars().count() == theirs.chars().count()
        && ours.chars().zip(theirs.chars()).all(|(a, b)| {
            *forward.entry(a).or_insert(b) == b && *backward.entry(b).or_insert(a) == a
        })
}

/// A site-symmetry symbol without its orientation: "m.." and ".m." alike.
fn unoriented(symbol: &str) -> String {
    symbol.chars().filter(|&c| c != '.').collect()
}

/// The group a file declares (by number or symbol) against the one found.
/// Disagreement is allowed (pseudo-symmetry, disorder modelled in a
/// subgroup), but must stay rare.
#[test]
fn detected_symmetry_mostly_agrees_with_declared() {
    let (mut compared, mut agreed) = (0, 0);
    let mut report = String::new();
    for (key, s) in corpus() {
        let Some(declared) = s.symmetry.as_ref() else { continue };
        let lattice = s.lattice.map(|l| l.parameters());
        let number = declared.number.or_else(|| {
            let hm = declared.hm_symbol.as_deref()?;
            tables::find_hm(hm, lattice.as_ref()).map(|entry| entry.number as u16)
        });
        let Some(number) = number else { continue };
        let Ok(analysis) = analyze(s, DEFAULT_SYMPREC) else { continue };
        compared += 1;
        if analysis.number == number {
            agreed += 1;
        } else {
            let _ = writeln!(
                report,
                "{key}: declared {number}, found {} ({})",
                analysis.number,
                analysis.hm_compact()
            );
        }
    }
    eprintln!("declared space group confirmed for {agreed} of {compared} structures\n{report}");
    assert!(compared > 0);
    assert!(
        f64::from(agreed) >= 0.95 * f64::from(compared),
        "{agreed}/{compared} agree:\n{report}"
    );
}

#[test]
#[ignore = "writes the input of tools/spglib_reference.py"]
fn dump_symmetry_inputs() {
    let structures: Vec<serde_json::Value> = corpus()
        .iter()
        .map(|(key, s)| {
            let input = symmetry_input(s).expect("corpus structures are crystals");
            serde_json::json!({
                "key": key,
                "lattice": input.lattice,
                "positions": input.positions,
                "types": input.types,
            })
        })
        .collect();
    let output = serde_json::json!({ "symprec": DEFAULT_SYMPREC, "structures": structures });
    let path = workspace().join("target/corpus-symmetry-inputs.json");
    std::fs::create_dir_all(path.parent().expect("a directory")).expect("target directory");
    std::fs::write(&path, serde_json::to_string(&output).expect("serializable")).expect("writable");
    eprintln!("{} structures -> {}", structures.len(), path.display());
}

/// Bonds and the default display model for every structure: bonds must lie
/// in their rule's range, and completion must not run away.
#[test]
fn every_structure_gets_sane_bonds_and_display() {
    use mergen3d_core::display::{DisplayOptions, build};
    use mergen3d_core::{BondRules, find_bonds};

    let rules = BondRules::default();
    let mut failures = String::new();
    let (mut bonded, mut total_bonds) = (0, 0);
    let mut lonely = Vec::new();
    for (key, s) in corpus() {
        let bonds = find_bonds(s, &rules);
        let ionic = s.atoms.elements().iter().any(|e| e.is_anion_former());
        for bond in &bonds {
            let (a, b) = (s.atoms.elements()[bond.a as usize], s.atoms.elements()[bond.b as usize]);
            let d = bond.far_end(s).distance(s.atoms.positions()[bond.a as usize]);
            let (lo, hi) = rules.range(a, b, ionic).expect("found bonds have a rule");
            if d <= lo || d > hi + 1e-9 {
                let _ = writeln!(failures, "{key}: {a}–{b} bond of {d:.3} Å outside {lo}–{hi}");
                break;
            }
        }
        let model = build(s, &bonds, &DisplayOptions::default());
        let ratio = model.spheres.len() as f64 / s.atoms.len().max(1) as f64;
        if ratio > 12.0 {
            let _ = writeln!(
                failures,
                "{key}: {} spheres for {} atoms",
                model.spheres.len(),
                s.atoms.len()
            );
        }
        if bonds.is_empty() {
            lonely.push(key.as_str());
        } else {
            bonded += 1;
        }
        total_bonds += model.bonds.len();
    }
    eprintln!(
        "bonds in {bonded} of {} structures ({total_bonds} drawn); none in: {lonely:?}",
        corpus().len()
    );
    assert!(failures.is_empty(), "{failures}");
}
