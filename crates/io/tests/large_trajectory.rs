//! Speed of reading a large trajectory. Ignored by default: run with
//! `cargo test --release -p mergen3d-io --test large_trajectory -- --ignored --nocapture`.
//! `MERGEN3D_FRAMES` sets the number of frames (8 by default); `MERGEN3D_KEEP_IN`
//! names a folder to keep the files in, for the app.

use std::io::BufWriter;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use glam::DVec3;
use mergen3d_core::demo::{DemoElement, perovskite_supercell};
use mergen3d_core::{Element, Lattice, LatticeParameters, Structure};
use mergen3d_io::ase::TrajWriter;
use mergen3d_io::xdatcar::XdatcarWriter;
use mergen3d_io::{ReadOptions, Trajectory};

/// The 59 × 59 × 59 SrTiO₃ supercell (1,026,895 atoms), atoms grouped by
/// element as VASP wants them.
fn supercell() -> Structure {
    let cells = [59; 3];
    let a = 3.905 * 59.0;
    let lattice = Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap();
    let mut structure = Structure::crystal("SrTiO3 59x59x59", lattice);
    let mut atoms = perovskite_supercell(cells);
    atoms.sort_by_key(|atom| atom.element.index());
    let sites = DemoElement::ALL
        .map(|e| structure.element_site(Element::new(e.style().atomic_number).unwrap()));
    for atom in &atoms {
        let position = atom.position.as_dvec3() + DVec3::splat(0.5 * a);
        structure.push_atom(position, sites[atom.element.index()]);
    }
    structure
}

#[test]
#[ignore = "writes a large file; run by hand"]
fn million_atom_xdatcar() {
    let frames: usize =
        std::env::var("MERGEN3D_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(8);
    let structure = supercell();
    let atoms = structure.atoms.len();
    // MERGEN3D_KEEP_IN names a folder to keep the file in, for the app.
    let kept = std::env::var_os("MERGEN3D_KEEP_IN").map(std::path::PathBuf::from);
    let dir = kept.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("mergen3d-large-traj-{}", std::process::id()))
    });
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("XDATCAR");

    let started = Instant::now();
    let file = BufWriter::with_capacity(1 << 22, std::fs::File::create(&path).unwrap());
    let mut writer = XdatcarWriter::new(&structure, false, file).unwrap();
    let base = structure.atoms.positions();
    for k in 0..frames {
        let phase = k as f64 * 0.3;
        let positions: Vec<DVec3> = base
            .iter()
            .enumerate()
            .map(|(i, p)| {
                *p + 0.05 * DVec3::new((phase + i as f64).sin(), (phase * 2.0).cos(), 0.0)
            })
            .collect();
        writer.frame(None, &positions).unwrap();
    }
    writer.finish().unwrap();
    let bytes = std::fs::metadata(&path).unwrap().len();
    eprintln!(
        "wrote {frames} frames of {atoms} atoms ({:.0} MB) in {:.1} s",
        bytes as f64 / 1e6,
        started.elapsed().as_secs_f64()
    );

    let started = Instant::now();
    let trajectory = Trajectory::open(&path, &ReadOptions::default()).unwrap();
    let opened = started.elapsed().as_secs_f64();
    let started = Instant::now();
    trajectory.index(&AtomicBool::new(false)).unwrap();
    let indexed = started.elapsed().as_secs_f64();
    assert_eq!(trajectory.frame_count(), frames);
    eprintln!(
        "opened (first frame) in {:.0} ms; indexed in {:.0} ms ({:.2} GB/s)",
        opened * 1e3,
        indexed * 1e3,
        bytes as f64 / indexed / 1e9
    );

    let mut times = Vec::new();
    for k in 0..frames {
        let started = Instant::now();
        let frame = trajectory.frame(k).unwrap();
        times.push(started.elapsed().as_secs_f64() * 1e3);
        assert_eq!(frame.positions.len(), atoms);
    }
    let started = Instant::now();
    let frame = trajectory.frame(frames - 1).unwrap();
    let structure = trajectory.structure(&frame);
    let built = started.elapsed().as_secs_f64() * 1e3;
    assert_eq!(structure.atoms.len(), atoms);
    times.sort_by(f64::total_cmp);
    eprintln!(
        "decoding a frame: median {:.1} ms, fastest {:.1} ms; with the structure {built:.1} ms",
        times[times.len() / 2],
        times[0]
    );
    if kept.is_none() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[test]
#[ignore = "writes a large file; run by hand"]
fn million_atom_ase_trajectory() {
    let frames: usize =
        std::env::var("MERGEN3D_FRAMES").ok().and_then(|n| n.parse().ok()).unwrap_or(8);
    let structure = supercell();
    let atoms = structure.atoms.len();
    let kept = std::env::var_os("MERGEN3D_KEEP_IN").map(std::path::PathBuf::from);
    let dir = kept.clone().unwrap_or_else(|| {
        std::env::temp_dir().join(format!("mergen3d-large-ase-{}", std::process::id()))
    });
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("run.traj");

    let started = Instant::now();
    let file = BufWriter::with_capacity(1 << 22, std::fs::File::create(&path).unwrap());
    let mut writer = TrajWriter::new(&structure, file).unwrap();
    let base = structure.atoms.positions();
    for k in 0..frames {
        let phase = k as f64 * 0.3;
        let positions: Vec<DVec3> = base
            .iter()
            .enumerate()
            .map(|(i, p)| {
                *p + 0.05 * DVec3::new((phase + i as f64).sin(), (phase * 2.0).cos(), 0.0)
            })
            .collect();
        writer.frame(structure.lattice.as_ref(), &positions, Some(-1.0e6 + k as f64)).unwrap();
    }
    writer.finish().unwrap();
    let bytes = std::fs::metadata(&path).unwrap().len();
    eprintln!(
        "wrote {frames} frames of {atoms} atoms ({:.0} MB) in {:.1} s",
        bytes as f64 / 1e6,
        started.elapsed().as_secs_f64()
    );

    let started = Instant::now();
    let trajectory = Trajectory::open(&path, &ReadOptions::default()).unwrap();
    let opened = started.elapsed().as_secs_f64();
    let started = Instant::now();
    trajectory.index(&AtomicBool::new(false)).unwrap();
    let indexed = started.elapsed().as_secs_f64();
    assert_eq!(trajectory.frame_count(), frames);
    eprintln!("opened (first frame) in {:.0} ms; indexed in {:.1} ms", opened * 1e3, indexed * 1e3);

    let mut times = Vec::new();
    for k in 0..frames {
        let started = Instant::now();
        let frame = trajectory.frame(k).unwrap();
        times.push(started.elapsed().as_secs_f64() * 1e3);
        assert_eq!(frame.positions.len(), atoms);
        assert_eq!(frame.energy, Some(-1.0e6 + k as f64));
    }
    times.sort_by(f64::total_cmp);
    eprintln!(
        "decoding a frame: median {:.1} ms, fastest {:.1} ms",
        times[times.len() / 2],
        times[0]
    );
    if kept.is_none() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
