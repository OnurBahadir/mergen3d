//! Writes a synthetic CHGCAR of the SrTiO3 cell, to try isosurfaces and to
//! benchmark large grids:
//!
//! ```text
//! cargo run --release -p mergen3d-io --example synthetic_chgcar -- 300 out/CHGCAR [--spin]
//! ```

use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let spin = args.iter().any(|a| a == "--spin");
    let rest: Vec<&String> = args.iter().filter(|a| *a != "--spin").collect();
    let (Some(n), Some(path)) = (rest.first().and_then(|n| n.parse::<usize>().ok()), rest.get(1))
    else {
        eprintln!("usage: synthetic_chgcar <POINTS PER SIDE> <PATH> [--spin]");
        std::process::exit(2);
    };
    let path = PathBuf::from(path);
    let started = Instant::now();
    let (structure, volume) = mergen3d_core::demo::perovskite_density(n, spin);
    let made = started.elapsed().as_secs_f64();
    let started = Instant::now();
    let format = Some(mergen3d_io::VolumeFormat::Vasp);
    if let Err(error) = mergen3d_io::write_volume_file(&path, &structure, &volume, 0, format) {
        eprintln!("could not write {}: {error}", path.display());
        std::process::exit(1);
    }
    println!(
        "{}: {n}×{n}×{n}{} made in {made:.2} s, written in {:.2} s",
        path.display(),
        if spin { ", spin-polarized" } else { "" },
        started.elapsed().as_secs_f64()
    );
}
