use criterion::{Criterion, criterion_group, criterion_main};
use glam::DVec3;
use mergen3d_core::demo::{Cells, SRTIO3_A, perovskite_supercell};
use mergen3d_core::display::{DisplayOptions, build};
use mergen3d_core::{BondRules, Element, Lattice, LatticeParameters, Structure, find_bonds};

/// SrTiO3 supercell as a crystal with a periodic box.
fn supercell(cells: Cells) -> Structure {
    let [a, b, c] = cells.map(|n| f64::from(SRTIO3_A) * f64::from(n));
    let parameters = LatticeParameters { a, b, c, alpha: 90.0, beta: 90.0, gamma: 90.0 };
    let mut s = Structure::crystal("SrTiO3", Lattice::from_parameters(parameters).expect("a box"));
    let sites =
        ["Sr", "Ti", "O"].map(|e| s.element_site(Element::from_symbol(e).expect("element")));
    let half = DVec3::new(a, b, c) / 2.0;
    for atom in perovskite_supercell(cells) {
        s.push_atom(atom.position.as_dvec3() + half, sites[atom.element.index()]);
    }
    s
}

fn bench_bonds(c: &mut Criterion) {
    let mut group = c.benchmark_group("find_bonds");
    group.sample_size(10);
    let rules = BondRules::default();
    for n in [20_u32, 59] {
        let s = supercell([n; 3]);
        let bonds = find_bonds(&s, &rules).len();
        eprintln!("SrTiO3 {n}^3: {} atoms, {bonds} bonds", s.atoms.len());
        group.bench_function(format!("SrTiO3 {n}^3"), |b| {
            b.iter(|| find_bonds(std::hint::black_box(&s), &rules));
        });
    }
    group.finish();

    let mut group = c.benchmark_group("display_model");
    group.sample_size(10);
    for n in [20_u32, 59] {
        let s = supercell([n; 3]);
        let bonds = find_bonds(&s, &rules);
        let options = DisplayOptions::default();
        let model = build(&s, &bonds, &options);
        eprintln!(
            "SrTiO3 {n}^3: {} spheres, {} bonds drawn",
            model.spheres.len(),
            model.bonds.len()
        );
        group.bench_function(format!("SrTiO3 {n}^3"), |b| {
            b.iter(|| build(std::hint::black_box(&s), &bonds, &options));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_bonds);
criterion_main!(benches);
