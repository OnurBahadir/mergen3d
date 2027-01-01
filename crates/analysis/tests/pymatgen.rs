//! Powder patterns against pymatgen. The reference peak lists in
//! `tests/pymatgen/*.ref` were made by `tools/diffraction_reference.py` from
//! the same atoms (`*.cell`), so the comparison does not depend on how either
//! program reads CIF files. Regenerate them with
//!
//! ```text
//! cargo test -p mergen3d-analysis --test pymatgen -- --ignored write_cells
//! python -I tools/diffraction_reference.py crates/analysis/tests/pymatgen
//! ```

use std::collections::HashMap;
use std::f64::consts::PI;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_analysis::{Probe, Radiation, Settings, powder_pattern};
use mergen3d_core::{Element, Lattice, LatticeParameters, Site, Structure};
use mergen3d_io::read_file;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pymatgen")
}

/// Corpus files compared, by space group: triclinic to cubic, hexagonal and
/// rhombohedral axes, mixed and partial occupancies.
const CORPUS: [&str; 26] = [
    "4106130", // P1
    "9007474", // P-1
    "9001506", // C2/m, CuCl2
    "1510637", // Cc
    "9014859", // P2_1/c, partial
    "4335639", // Pnma, CsPbI3
    "1544551", // Cmcm
    "2107124", // Ibam, SiS2
    "1540083", // Pmmm, YBa2Cu3O7, partial
    "9014813", // P4_12_12
    "9009072", // P4/nmm, LaOF
    "1101039", // I4/mmm
    "1528856", // P-3m1
    "9007286", // R-3c on hexagonal axes, calcite
    "1534254", // R-3c on rhombohedral axes
    "9013305", // P6_3mc, ZnS
    "1008919", // P-62m
    "1524332", // P6/mmm, partial
    "9012470", // P6_3/mmc, graphite
    "1010334", // I2_13, Er2O3
    "9008393", // Pa-3, CoS2
    "9017489", // P4_332, partial
    "1533901", // Pm-3m
    "9012972", // Fm-3m, Ni
    "9011983", // Im-3m, K
    "1540775", // Fd-3m, MgAl2O4
];

fn crystal(name: &str, parameters: LatticeParameters, atoms: &[(&str, [f64; 3])]) -> Structure {
    let lattice = Lattice::from_parameters(parameters).unwrap();
    let mut s = Structure::crystal(name, lattice);
    s.sites.push(Site::new("X", Element::H));
    for &(symbol, f) in atoms {
        let element = Element::from_symbol(symbol).unwrap();
        s.atoms.push(lattice.to_cartesian(DVec3::from(f)), element, 1.0, 0);
    }
    s
}

fn fcc(symbol: &str, shift: f64) -> Vec<(&str, [f64; 3])> {
    [[0.0, 0.0, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.5, 0.5, 0.0]]
        .into_iter()
        .map(|p| (symbol, p.map(|x: f64| (x + shift) % 1.0)))
        .collect()
}

/// Si, NaCl and rutile by hand, and Si and NaCl again with B per element.
fn handmade() -> Vec<(String, Structure)> {
    let mut si = fcc("Si", 0.0);
    si.extend(fcc("Si", 0.25));
    let si = crystal("Si", LatticeParameters::cubic(5.431), &si);
    let mut nacl = fcc("Na", 0.0);
    nacl.extend(fcc("Cl", 0.5));
    let nacl = crystal("NaCl", LatticeParameters::cubic(5.640), &nacl);
    let u = 0.3053;
    let tetragonal =
        LatticeParameters { a: 4.594, b: 4.594, c: 2.959, alpha: 90.0, beta: 90.0, gamma: 90.0 };
    let rutile = crystal(
        "TiO2 rutile",
        tetragonal,
        &[
            ("Ti", [0.0, 0.0, 0.0]),
            ("Ti", [0.5, 0.5, 0.5]),
            ("O", [u, u, 0.0]),
            ("O", [1.0 - u, 1.0 - u, 0.0]),
            ("O", [0.5 + u, 0.5 - u, 0.5]),
            ("O", [0.5 - u, 0.5 + u, 0.5]),
        ],
    );
    // B per element: one site per element carrying U = B / 8π².
    let thermal = |s: &Structure, b: &[(&str, f64)]| {
        let mut s = s.clone();
        s.sites = b
            .iter()
            .map(|&(symbol, b)| {
                let mut site = Site::new(symbol, Element::from_symbol(symbol).unwrap());
                site.u_iso = Some(b / (8.0 * PI * PI));
                site
            })
            .collect();
        for i in 0..s.atoms.len() {
            let (element, occupancy, _) = s.atoms.species(i);
            let site = b.iter().position(|(sym, _)| *sym == element.symbol()).unwrap();
            s.atoms.set_species(i, element, occupancy, site as u32);
        }
        s
    };
    let si_b = thermal(&si, &[("Si", 0.47)]);
    let nacl_b = thermal(&nacl, &[("Na", 1.6), ("Cl", 1.1)]);
    vec![
        ("si".into(), si),
        ("nacl".into(), nacl),
        ("rutile".into(), rutile),
        ("si-thermal".into(), si_b),
        ("nacl-thermal".into(), nacl_b),
    ]
}

/// B = 8π²U_iso of each atom's site, 0 without one.
fn atom_b(s: &Structure, i: usize) -> f64 {
    let site = s.atoms.sites()[i] as usize;
    s.sites.get(site).and_then(|x| x.u_iso).map_or(0.0, |u| 8.0 * PI * PI * u)
}

/// Lattice rows, then `symbol occupancy x y z B` per atom.
fn cell_text(name: &str, s: &Structure, thermal: bool) -> String {
    let lattice = s.lattice.unwrap();
    let mut out = format!("# {name}\nlattice\n");
    for v in lattice.vectors() {
        let _ = writeln!(out, "{:.10} {:.10} {:.10}", v.x, v.y, v.z);
    }
    let _ = writeln!(out, "atoms {}", s.atoms.len());
    for (i, &p) in s.atoms.positions().iter().enumerate() {
        let (element, occupancy, _) = s.atoms.species(i);
        let f = lattice.to_fractional(p);
        let b = if thermal { atom_b(s, i) } else { 0.0 };
        let _ = writeln!(
            out,
            "{} {:.6} {:.10} {:.10} {:.10} {:.6}",
            element.symbol(),
            occupancy,
            f.x,
            f.y,
            f.z,
            b
        );
    }
    out
}

/// Writes the `.cell` files the references are made from.
#[test]
#[ignore = "a helper: writes tests/pymatgen/*.cell"]
fn write_cells() {
    let dir = data();
    std::fs::create_dir_all(&dir).unwrap();
    for (name, s) in handmade() {
        let thermal = name.ends_with("-thermal");
        std::fs::write(dir.join(format!("{name}.cell")), cell_text(&name, &s, thermal)).unwrap();
    }
    for id in CORPUS {
        let path = workspace().join(format!("tests/corpus/cod/{id}.cif"));
        let s = read_file(&path).unwrap().structures.remove(0);
        let name = format!("cod-{id}");
        std::fs::write(dir.join(format!("{name}.cell")), cell_text(&name, &s, false)).unwrap();
    }
}

/// A `.cell` file as a structure: one site per element and B.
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
    let mut sites: HashMap<(String, u64), u32> = HashMap::new();
    for line in lines.take(count) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let element = Element::from_symbol(f[0]).unwrap();
        let n: Vec<f64> = f[1..].iter().map(|x| x.parse().unwrap()).collect();
        let b = n[4];
        let site = *sites.entry((f[0].to_owned(), b.to_bits())).or_insert_with(|| {
            let mut site = Site::new(f[0], element);
            site.u_iso = (b > 0.0).then_some(b / (8.0 * PI * PI));
            s.sites.push(site);
            s.sites.len() as u32 - 1
        });
        let position = lattice.to_cartesian(DVec3::new(n[1], n[2], n[3]));
        s.atoms.push(position, element, n[0] as f32, site);
    }
    assert_eq!(s.atoms.len(), count);
    s
}

/// A reference: settings and (2θ, intensity) peaks.
struct Reference {
    probe: Probe,
    wavelength: f64,
    range: [f64; 2],
    thermal: bool,
    peaks: Vec<(f64, f64)>,
}

fn read_reference(text: &str) -> Reference {
    let mut fields = HashMap::new();
    let mut peaks = Vec::new();
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let parts: Vec<&str> = line.split_whitespace().collect();
        match parts[0].parse::<f64>() {
            Ok(two_theta) => peaks.push((two_theta, parts[1].parse().unwrap())),
            Err(_) => {
                fields.insert(parts[0].to_owned(), parts[1..].join(" "));
            }
        }
    }
    let range: Vec<f64> = fields["range"].split(' ').map(|x| x.parse().unwrap()).collect();
    Reference {
        probe: if fields["probe"] == "neutron" { Probe::Neutron } else { Probe::XRay },
        wavelength: fields["wavelength"].parse().unwrap(),
        range: [range[0], range[1]],
        thermal: fields["thermal"] == "1",
        peaks,
    }
}

/// Peaks closer than 10⁻⁴° become one: pymatgen bins 2θ at 10⁻⁵°, so one
/// d can straddle two bins.
fn merged(mut peaks: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    peaks.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<(f64, f64)> = Vec::new();
    for (x, y) in peaks {
        match out.last_mut() {
            Some(last) if x - last.0 < 1e-4 => last.1 += y,
            _ => out.push((x, y)),
        }
    }
    out
}

#[test]
fn powder_patterns_match_pymatgen() {
    let mut files: Vec<PathBuf> = std::fs::read_dir(data())
        .unwrap()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "ref"))
        .collect();
    files.sort();
    assert!(files.len() >= 60, "only {} references", files.len());
    let mut report = String::new();
    let mut compared = 0;
    for path in &files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let cell = name.split('.').next().unwrap();
        let structure =
            read_cell(&std::fs::read_to_string(data().join(format!("{cell}.cell"))).unwrap());
        let reference = read_reference(&std::fs::read_to_string(path).unwrap());
        let radiation = match reference.probe {
            Probe::XRay => Radiation::xray(reference.wavelength),
            Probe::Neutron => Radiation::neutron(reference.wavelength),
        };
        let settings = Settings {
            radiation,
            two_theta: reference.range,
            thermal: reference.thermal,
            rotations: vec![],
        };
        let pattern = powder_pattern(&structure, &settings).unwrap();
        let ours = merged(pattern.peaks.iter().map(|p| (p.two_theta, p.intensity)).collect());
        let theirs = merged(reference.peaks);
        // Peaks of 0.01 and more must pair up, in position and intensity.
        let find =
            |list: &[(f64, f64)], x: f64| list.iter().copied().find(|p| (p.0 - x).abs() < 1e-5);
        for &(x, y) in theirs.iter().filter(|p| p.1 >= 0.01) {
            match find(&ours, x) {
                Some((_, mine)) if (mine - y).abs() <= 1e-6 * y.max(1.0) => compared += 1,
                Some((_, mine)) => {
                    let _ = writeln!(report, "{name}: {x:.5}° pymatgen {y:.6}, ours {mine:.6}");
                }
                None => {
                    let _ = writeln!(report, "{name}: {x:.5}° ({y:.6}) missing from ours");
                }
            }
        }
        for &(x, y) in ours.iter().filter(|p| p.1 >= 0.01) {
            if find(&theirs, x).is_none() {
                let _ = writeln!(report, "{name}: {x:.5}° ({y:.6}) not in pymatgen's");
            }
        }
    }
    assert!(report.is_empty(), "{report}");
    assert!(compared > 2000, "only {compared} peaks compared");
}
