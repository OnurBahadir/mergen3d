//! Output files of DFT and quantum-chemistry programs: real ones from
//! `tests/corpus/dft` where that folder is there (it is not part of the
//! repository, see `tools/fetch_dft_files.py`), and a dump of what is read
//! from them for `tools/compare_calculations.py`.

use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_io::calculation::{Calculation, OutputKind};
use mergen3d_io::{Format, Phonons, write_string, write_string_like};
use serde_json::{Value, json};

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/dft")
}

fn rows(v: &[DVec3]) -> Value {
    v.iter().map(|v| v.to_array()).collect::<Vec<_>>().into()
}

/// What `tools/compare_calculations.py` compares.
fn dump(made: &Calculation) -> Value {
    let steps: Vec<Value> = made
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "positions": rows(&s.positions),
                "cell": s.lattice.map(|l| rows(&l.vectors())),
                "energy": s.energy,
                "free_energy": s.free_energy,
                "forces": s.forces.as_deref().map(rows),
                "stress": s.stress,
                "pressure": s.pressure(),
                "magnetization": s.magnetization.map(|m| m.to_array()),
                "moments": s.moments.as_deref().map(rows),
                "scf": s.scf,
                "scf_converged": s.scf_converged,
                "temperature": s.temperature,
                "largest_force": made.largest_force(i).map(|f| f.0),
            })
        })
        .collect();
    let settings: Vec<Value> = made.settings.iter().map(|s| json!([s.name, s.value])).collect();
    json!({
        "kind": made.kind.name(),
        "version": made.version,
        "task": made.task.name(),
        "outcome": made.outcome(),
        "converged": made.converged,
        "settings": settings,
        "symbols": made.atoms.atoms.elements().iter().map(|e| e.symbol()).collect::<Vec<_>>(),
        "columns": made.atoms.columns.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        "steps": steps,
        "modes": made.modes.as_ref().map(|m| json!({
            "positions": rows(&m.positions),
            "masses": m.masses,
            "frequencies": m.frequencies,
            "vectors": m.vectors.iter().map(|v| rows(v)).collect::<Vec<_>>(),
        })),
        "time_step_fs": made.time_step_fs,
        "warnings": made.warnings,
    })
}

/// Every output file of the corpus is read, holds together and plays.
#[test]
fn real_outputs_are_read() {
    let Ok(folders) = std::fs::read_dir(corpus()) else {
        eprintln!("skipped: no {}", corpus().display());
        return;
    };
    let mut read = 0;
    for folder in folders {
        for entry in std::fs::read_dir(folder.unwrap().path()).unwrap() {
            let path = entry.unwrap().path();
            let Some(kind) = OutputKind::of_file(&path) else { continue };
            let made =
                Calculation::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(made.kind, kind);
            assert!(made.version.is_some(), "{}", path.display());
            for i in 0..made.steps.len() {
                made.structure(i).validate().unwrap();
                assert!(made.steps[i].energy.is_some(), "{} step {}", path.display(), i + 1);
            }
            if let Some(phonons) = Phonons::of_calculation(&made) {
                assert_eq!(phonons.cell.positions.len(), made.atoms.atoms.len());
                // Modes lie where the atoms are drawn.
                for (a, b) in phonons.cell.positions.iter().zip(&made.steps[0].positions) {
                    assert!(a.distance(*b) < 0.05, "{}: {a} {b}", path.display());
                }
            }
            read += 1;
        }
    }
    println!("{read} output files");
}

/// The real densities of the corpus hold the electrons VASP calculated.
#[test]
fn real_densities_hold_their_electrons() {
    let files = [
        ("CHGCAR.nospin.gz", &["total"][..], 1.0),
        ("CHGCAR.spin.gz", &["total", "magnetization"], 1.0),
        ("CHGCAR.NiO_SOC.gz", &["total", "m_x", "m_y", "m_z"], 44.0),
    ];
    for (name, fields, electrons) in files {
        let path = corpus().join("vasp").join(name);
        if !path.exists() {
            eprintln!("skipped: no {}", path.display());
            continue;
        }
        let volume = mergen3d_io::read_file(&path).unwrap().volume.unwrap();
        let names: Vec<&str> = volume.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, fields);
        let found = volume.box_integral(&volume.fields[0].values);
        assert!((found - electrons).abs() < 1e-4, "{name}: {found}");
    }
}

/// Writes what is read from the files of the folders in `MERGEN3D_DFT`
/// (separated by `;`) as JSON into the file `MERGEN3D_DUMP`.
#[test]
#[ignore = "a helper of tools/compare_calculations.py"]
fn dump_calculations() {
    let folders =
        std::env::var("MERGEN3D_DFT").unwrap_or_else(|_| corpus().to_string_lossy().into_owned());
    let out = std::env::var("MERGEN3D_DUMP").expect("MERGEN3D_DUMP names the file to write");
    let mut all = serde_json::Map::new();
    let mut queue: Vec<PathBuf> = folders.split(';').map(PathBuf::from).collect();
    while let Some(path) = queue.pop() {
        if path.is_dir() {
            queue.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
            continue;
        }
        if OutputKind::of_file(&path).is_none() {
            println!("not an output: {}", path.display());
            continue;
        }
        let value = match Calculation::open(&path) {
            Ok(made) => dump(&made),
            Err(error) => json!({ "error": error.to_string() }),
        };
        all.insert(path.to_string_lossy().replace('\\', "/"), value);
    }
    std::fs::write(&out, serde_json::to_string(&Value::Object(all)).unwrap()).unwrap();
}

/// Writes what is read from the input files in `MERGEN3D_DFT` to
/// `MERGEN3D_DUMP`, and the files written from them: in the same format with
/// the rest kept, and anew in every input format.
#[test]
#[ignore = "writes a file for tools/compare_calculations.py"]
fn dump_inputs() {
    let folders = std::env::var("MERGEN3D_DFT").expect("MERGEN3D_DFT names folders");
    let mut found = serde_json::Map::new();
    for folder in folders.split(';') {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let Ok(read) = mergen3d_io::read_file(&path).inspect_err(|e| println!("{path:?}: {e}"))
            else {
                continue;
            };
            let structure = &read.structures[0];
            let inputs = Format::WRITABLE.into_iter().filter(|f| f.is_input());
            let anew: serde_json::Map<String, Value> = inputs
                .map(|f| {
                    let text = write_string(&read.structures, f).map_err(|e| e.to_string());
                    (f.name().to_owned(), text.unwrap_or_else(|e| format!("error: {e}")).into())
                })
                .collect();
            let like = write_string_like(&read.structures, read.format, Some(&text));
            let value = json!({
                "format": read.format.name(),
                "warnings": read.warnings,
                "title": structure.title,
                "symbols": structure.atoms.elements().iter().map(|e| e.symbol()).collect::<Vec<_>>(),
                "positions": rows(structure.atoms.positions()),
                "cell": structure.lattice.map(|l| rows(&l.vectors())),
                "like": like.unwrap_or_else(|e| format!("error: {e}")),
                "anew": anew,
            });
            found.insert(path.display().to_string().replace('\\', "/"), value);
        }
    }
    let out = std::env::var("MERGEN3D_DUMP").expect("MERGEN3D_DUMP names the file to write");
    std::fs::write(out, serde_json::to_string(&Value::Object(found)).unwrap()).unwrap();
}
