//! Wulff shapes against pymatgen's `WulffShape`. `tests/wulff/cases.txt`
//! lists the face families of cells from `tests/pymatgen`; the references
//! `tests/wulff/*.ref` were made by `tools/wulff_reference.py`:
//!
//! ```text
//! python -I tools/wulff_reference.py crates/analysis/tests/wulff
//! ```
//!
//! pymatgen spreads the families with the point group of the lattice; here
//! the crystal's own Laue group does, found from the atoms, so the cases are
//! crystals whose Laue group is their lattice's holohedry.

use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_analysis::{SurfaceEnergy, wulff_shape};
use mergen3d_core::{Element, Lattice, Site, Structure};
use mergen3d_symmetry::{DEFAULT_SYMPREC, analyze};

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests")
}

/// The atoms of a `tests/pymatgen` cell, one site per atom.
fn read_cell(name: &str) -> Structure {
    let text =
        std::fs::read_to_string(data().join("pymatgen").join(format!("{name}.cell"))).unwrap();
    let mut lines = text.lines().filter(|l| !l.starts_with('#'));
    assert_eq!(lines.next(), Some("lattice"));
    let mut row = || {
        let v: Vec<f64> =
            lines.next().unwrap().split_whitespace().map(|x| x.parse().unwrap()).collect();
        DVec3::new(v[0], v[1], v[2])
    };
    let lattice = Lattice::new(row(), row(), row()).unwrap();
    let mut s = Structure::crystal(name, lattice);
    let count: usize = lines.next().unwrap().strip_prefix("atoms ").unwrap().parse().unwrap();
    for line in lines.take(count) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let element = Element::from_symbol(f[0]).unwrap();
        let n: Vec<f64> = f[1..].iter().map(|x| x.parse().unwrap()).collect();
        s.sites.push(Site::new(f[0], element).with_occupancy(n[0]));
        let site = s.sites.len() as u32 - 1;
        s.atoms.push(
            lattice.to_cartesian(DVec3::new(n[1], n[2], n[3])),
            element,
            n[0] as f32,
            site,
        );
    }
    s
}

/// pymatgen's measures of one case.
#[derive(Debug, Default)]
struct Reference {
    values: Vec<(String, f64)>,
    fractions: Vec<([i32; 3], f64)>,
}

fn read_reference(name: &str) -> Reference {
    let text = std::fs::read_to_string(data().join("wulff").join(format!("{name}.ref"))).unwrap();
    let mut reference = Reference::default();
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f[0] == "family" {
            let hkl = [1, 2, 3].map(|i| f[i].parse().unwrap());
            reference.fractions.push((hkl, f[4].parse().unwrap()));
        } else {
            reference.values.push((f[0].to_owned(), f[1].parse().unwrap()));
        }
    }
    reference
}

#[test]
fn wulff_shapes_match_pymatgen() {
    let cases = std::fs::read_to_string(data().join("wulff/cases.txt")).unwrap();
    let mut compared = 0;
    for line in cases.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let numbers: Vec<&str> = fields.collect();
        let families: Vec<SurfaceEnergy> = numbers
            .chunks(4)
            .map(|c| SurfaceEnergy {
                hkl: [0, 1, 2].map(|i| c[i].parse().unwrap()),
                energy: c[3].parse().unwrap(),
            })
            .collect();
        let structure = read_cell(name);
        let analysis = analyze(&structure, DEFAULT_SYMPREC).unwrap();
        let mut rotations: Vec<[[i32; 3]; 3]> =
            analysis.operations.iter().map(|op| op.rotation).collect();
        rotations.sort_unstable();
        rotations.dedup();
        let lattice = structure.lattice.unwrap();
        let shape = wulff_shape(&lattice, &families, &rotations).unwrap();
        let reference = read_reference(name);
        for (key, expected) in &reference.values {
            let actual = match key.as_str() {
                "volume" => shape.volume,
                "area" => shape.area,
                "weighted_energy" => shape.weighted_energy,
                "shape_factor" => shape.shape_factor,
                "anisotropy" => shape.anisotropy,
                "effective_radius" => shape.effective_radius,
                "vertices" => shape.vertices.len() as f64,
                other => panic!("{name}: unknown measure {other}"),
            };
            let tolerance = 1e-8 * expected.abs().max(1e-3);
            assert!(
                (actual - expected).abs() <= tolerance,
                "{name} ({}): {key} {actual}, pymatgen {expected}",
                analysis.hm_symbol
            );
        }
        for ((hkl, expected), family) in reference.fractions.iter().zip(&shape.families) {
            assert_eq!(*hkl, family.hkl);
            assert!(
                (family.area_fraction - expected).abs() < 1e-8,
                "{name}: ({hkl:?}) covers {}, pymatgen {expected}",
                family.area_fraction
            );
        }
        compared += 1;
    }
    assert_eq!(compared, 9);
}
