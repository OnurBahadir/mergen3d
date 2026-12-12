//! phonopy files and modulations: the references in `tests/phonopy` were
//! written by phonopy itself (`tools/phonopy_reference.py`), for rock salt
//! (fcc), wurtzite (hexagonal, degenerate modes) and an unstable CsCl
//! (imaginary modes; a band structure without eigenvectors, and q-points
//! whose structure comes from phonopy.yaml).

use std::path::{Path, PathBuf};

use glam::DVec3;
use mergen3d_core::modes::{Amplitude, commensurate, modulation};
use mergen3d_io::{PhononKind, Phonons};

fn data(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/phonopy").join(path)
}

fn open(path: &str) -> Phonons {
    Phonons::open(&data(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A mode phonopy modulated: its q, band (from 0), amplitude, phase and
/// supercell, and each supercell atom's position and complex displacement.
struct Reference {
    q: DVec3,
    band: usize,
    amplitude: f64,
    phase: f64,
    counts: [u32; 3],
    atoms: Vec<(DVec3, DVec3, DVec3)>,
}

fn references(crystal: &str) -> Vec<Reference> {
    let text = std::fs::read_to_string(data(&format!("{crystal}/modulations.ref"))).unwrap();
    let mut lines = text.lines().filter(|l| !l.starts_with('#'));
    let mut out = Vec::new();
    while let Some(head) = lines.next() {
        let t: Vec<&str> = head.split_whitespace().collect();
        assert_eq!(t[0], "mode");
        let f = |i: usize| t[i].parse::<f64>().unwrap();
        let n: usize = lines.next().unwrap().trim().parse().unwrap();
        let atoms = (0..n)
            .map(|_| {
                let v: Vec<f64> =
                    lines.next().unwrap().split_whitespace().map(|x| x.parse().unwrap()).collect();
                (
                    DVec3::new(v[0], v[1], v[2]),
                    DVec3::new(v[3], v[5], v[7]),
                    DVec3::new(v[4], v[6], v[8]),
                )
            })
            .collect();
        out.push(Reference {
            q: DVec3::new(f(1), f(2), f(3)),
            band: t[4].parse::<usize>().unwrap() - 1,
            amplitude: f(5),
            phase: f(6),
            counts: [t[7].parse().unwrap(), t[8].parse().unwrap(), t[9].parse().unwrap()],
            atoms,
        });
    }
    out
}

/// MERGEN3D's displacements of every reference mode of `crystal`, with the
/// eigenvectors of its qpoints.yaml, against phonopy's: the same complex
/// displacement for the atom at the same place, within 1e-6 Å.
fn modulations_match(crystal: &str) {
    let phonons = open(&format!("{crystal}/qpoints.yaml"));
    let primitive = phonons.structure();
    for (k, reference) in references(crystal).iter().enumerate() {
        let index = phonons
            .qpoints
            .iter()
            .position(|p| (p.q - reference.q).abs().max_element() < 1e-6)
            .expect("the q-point is in qpoints.yaml");
        // The supercell chosen automatically is phonopy's.
        let fit = commensurate(phonons.qpoints[index].q);
        assert!(fit.exact);
        assert_eq!(fit.counts, reference.counts, "{crystal} mode {k}");
        let eigenvectors = phonons.eigenvectors(index).unwrap();
        let m = modulation(
            &primitive,
            &phonons.cell.masses,
            fit.q,
            &eigenvectors[reference.band],
            fit.counts,
            reference.phase,
            Amplitude::Phonopy(reference.amplitude),
        )
        .unwrap();
        assert_eq!(m.supercell.atoms.len(), reference.atoms.len());
        let lattice = m.supercell.lattice.unwrap();
        let positions = m.supercell.atoms.positions();
        let mut largest = 0.0f64;
        for (position, re, im) in &reference.atoms {
            let at = positions
                .iter()
                .position(|&p| {
                    let d = lattice.to_fractional(p - *position);
                    (d - d.round()).abs().max_element() < 1e-8
                })
                .unwrap_or_else(|| panic!("{crystal} mode {k}: no atom at {position}"));
            let error = (m.displacement.re[at] - *re)
                .abs()
                .max_element()
                .max((m.displacement.im[at] - *im).abs().max_element());
            largest = largest.max(error);
        }
        assert!(largest < 1e-6, "{crystal} mode {k}: displacements differ by {largest:e} Å");
        assert!(m.largest() > 1e-3, "{crystal} mode {k} moves the atoms");
    }
}

#[test]
fn rock_salt_modulations_match_phonopy() {
    modulations_match("nacl");
}

#[test]
fn wurtzite_modulations_match_phonopy() {
    modulations_match("zno");
}

#[test]
fn imaginary_modulations_match_phonopy() {
    modulations_match("cscl");
}

#[test]
fn band_structures_read_with_their_path() {
    let band = open("nacl/band.yaml");
    assert_eq!(band.kind, PhononKind::Band);
    assert_eq!(band.cell.len(), 2);
    assert_eq!(band.cell.symbols, ["Na", "Cl"]);
    assert!((band.cell.masses[0] - 22.989769).abs() < 1e-9);
    assert_eq!(band.qpoints.len(), 36);
    assert!(band.has_eigenvectors);
    assert!(band.cell_from.is_none());
    let labels: Vec<_> =
        band.qpoints.iter().enumerate().filter_map(|(i, q)| Some((i, q.label.clone()?))).collect();
    let names: Vec<&str> = labels.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(names, ["Γ", "X", "X", "K", "K", "Γ", "Γ", "L"]);
    assert_eq!(labels[1].0, 8);
    assert!(band.qpoints[8].distance.unwrap() > 0.17);
    // X in the band structure is X of the q-points file.
    let qpoints = open("nacl/qpoints.yaml");
    let x = &qpoints.qpoints[1];
    assert_eq!(x.q, DVec3::new(0.5, 0.0, 0.5));
    for (a, b) in band.qpoints[8].frequencies.iter().zip(&x.frequencies) {
        assert!((a - b).abs() < 1e-8, "{a} {b}");
    }
    let e = band.eigenvectors(8).unwrap();
    assert_eq!(e.len(), 6);
    let norm: f64 = e[5].re.iter().chain(&e[5].im).map(|v| v.length_squared()).sum();
    assert!((norm - 1.0).abs() < 1e-10, "eigenvectors are normalized: {norm}");
    // The structure is the primitive cell.
    let s = band.structure();
    assert!((s.lattice.unwrap().volume() - 5.64f64.powi(3) / 4.0).abs() < 1e-9);
}

#[test]
fn meshes_read_with_their_weights() {
    let mesh = open("nacl/mesh.yaml");
    assert_eq!(mesh.kind, PhononKind::Mesh);
    assert_eq!(mesh.mesh, Some([4, 4, 4]));
    let weights: u32 = mesh.qpoints.iter().map(|q| q.weight.unwrap()).sum();
    assert_eq!(weights, 64);
    let zno = open("zno/mesh.yaml");
    assert_eq!(zno.mesh, Some([3, 3, 2]));
    assert_eq!(zno.qpoints.iter().map(|q| q.weight.unwrap()).sum::<u32>(), 18);
    assert_eq!(zno.band_count(), 12);
    let last = zno.qpoints.len() - 1;
    assert_eq!(zno.eigenvectors(last).unwrap().len(), 12);
}

#[test]
fn compressed_band_structures_read() {
    let band = open("zno/band.yaml.xz");
    assert_eq!(band.kind, PhononKind::Band);
    assert_eq!(band.compression, mergen3d_io::Compression::Xz);
    assert_eq!(band.cell.symbols, ["Zn", "Zn", "O", "O"]);
    let k = band.qpoints.iter().position(|q| q.label.as_deref() == Some("K")).unwrap();
    assert!((band.qpoints[k].q - DVec3::new(1.0 / 3.0, 1.0 / 3.0, 0.0)).length() < 1e-6);
    assert_eq!(band.eigenvectors(k).unwrap().len(), 12);
}

#[test]
fn files_without_eigenvectors_list_frequencies() {
    let band = open("cscl/band.yaml");
    assert!(!band.has_eigenvectors);
    let error = band.eigenvectors(0).unwrap_err().to_string();
    assert!(error.contains("--eigvecs"), "{error}");
    // M is unstable: two imaginary modes, written as negative frequencies.
    let m = band.qpoints.iter().find(|q| q.label.as_deref() == Some("M")).unwrap();
    assert_eq!(m.frequencies.iter().filter(|&&f| f < 0.0).count(), 2);
}

#[test]
fn qpoints_take_their_structure_from_beside_them() {
    let qpoints = open("cscl/qpoints.yaml");
    assert_eq!(qpoints.kind, PhononKind::Qpoints);
    let from = qpoints.cell_from.as_deref().and_then(Path::file_name).unwrap();
    assert_eq!(from, "phonopy.yaml");
    assert_eq!(qpoints.cell.symbols, ["Cs", "Cl"]);
    assert!(qpoints.warnings.iter().any(|w| w.contains("phonopy.yaml")));

    // Alone, it cannot be read, and the error says what is missing.
    let dir = std::env::temp_dir().join(format!("mergen3d-phonopy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let alone = dir.join("qpoints.yaml");
    std::fs::copy(data("cscl/qpoints.yaml"), &alone).unwrap();
    let error = Phonons::open(&alone).unwrap_err().to_string();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(error.contains("phonopy.yaml"), "{error}");
}
