//! Reading large volumetric files. Ignored by default: run with
//! `cargo test --release -p mergen3d-io --test large_grids -- --ignored --nocapture`.

use std::time::Instant;

use mergen3d_core::demo::perovskite_density;
use mergen3d_io::{VolumeFormat, read_file, write_volume_string};

/// Writes a synthetic `n`³ CHGCAR, reads it back and returns the seconds
/// reading took.
fn time_reading(n: usize, spin: bool) -> f64 {
    let (structure, volume) = perovskite_density(n, spin);
    let text = write_volume_string(&structure, &volume, 0, VolumeFormat::Vasp).unwrap();
    let dir = std::env::temp_dir().join(format!("mergen3d-large-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("CHGCAR");
    std::fs::write(&path, &text).unwrap();
    let megabytes = text.len() as f64 / 1e6;
    drop(text);
    let started = Instant::now();
    let read = read_file(&path);
    let seconds = started.elapsed().as_secs_f64();
    std::fs::remove_dir_all(&dir).unwrap();
    let back = read.unwrap().volume.unwrap();
    assert_eq!(back.dims, [n; 3]);
    assert_eq!(back.fields.len(), volume.fields.len());
    // Values come back to the precision written (11 significant digits).
    for (a, b) in back.fields[0].values.iter().zip(&volume.fields[0].values).step_by(9973) {
        assert!((a - b).abs() <= 1e-5 * b.abs().max(1e-3), "{a} vs {b}");
    }
    println!(
        "{n}³ CHGCAR{}: {megabytes:.0} MB read in {seconds:.2} s ({:.0} MB/s)",
        if spin { " (spin)" } else { "" },
        megabytes / seconds
    );
    seconds
}

#[test]
#[ignore = "writes a 300³ CHGCAR of about 500 MB; run in release with --ignored"]
fn a_300_cubed_chgcar_opens_in_under_two_seconds() {
    let seconds = time_reading(300, false);
    if !cfg!(debug_assertions) {
        assert!(seconds < 2.0, "reading took {seconds:.2} s");
    }
}

#[test]
#[ignore = "writes a 256³ spin-polarized CHGCAR of about 600 MB; run in release with --ignored"]
fn a_spin_polarized_chgcar_reads_both_fields() {
    time_reading(256, true);
}
