//! Reading and writing large files. The Phase 1 target: a 1M-atom extended
//! XYZ file opens in under 2 s.

use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec3;
use mergen3d_core::demo::{SRTIO3_A, perovskite_supercell};
use mergen3d_core::{Element, Lattice, LatticeParameters, Structure};
use mergen3d_io::{Format, read_str, write_string};

/// SrTiO3, 59 × 59 × 59 cells: 1,026,895 atoms.
fn million_atoms() -> Structure {
    let n = 59;
    let edge = f64::from(SRTIO3_A) * f64::from(n);
    let lattice = Lattice::from_parameters(LatticeParameters::cubic(edge)).expect("a cube");
    let mut s = Structure::crystal("SrTiO3 59x59x59", lattice);
    let sites =
        ["Sr", "Ti", "O"].map(|e| s.element_site(Element::from_symbol(e).expect("element")));
    for atom in perovskite_supercell([n; 3]) {
        s.push_atom(
            atom.position.as_dvec3() + DVec3::splat(edge / 2.0),
            sites[atom.element.index()],
        );
    }
    s
}

fn large_files(c: &mut Criterion) {
    let structure = million_atoms();
    let mut group = c.benchmark_group("1M atoms");
    group.sample_size(10).measurement_time(Duration::from_secs(20));
    for format in [Format::Xyz, Format::Poscar, Format::Cif] {
        let text = write_string(std::slice::from_ref(&structure), format).expect("writable");
        println!("{format}: {:.1} MB", text.len() as f64 / 1e6);
        group.bench_function(format!("read {format}"), |b| {
            b.iter(|| read_str(black_box(&text), format).expect("readable"));
        });
    }
    group.bench_function("write extended XYZ", |b| {
        b.iter(|| {
            write_string(std::slice::from_ref(black_box(&structure)), Format::Xyz)
                .expect("writable")
        });
    });
    group.finish();
}

criterion_group!(benches, large_files);
criterion_main!(benches);
