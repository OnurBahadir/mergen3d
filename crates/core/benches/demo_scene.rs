use criterion::{Criterion, criterion_group, criterion_main};
use mergen3d_core::demo::perovskite_supercell;

fn bench_supercell(c: &mut Criterion) {
    let mut group = c.benchmark_group("perovskite_supercell");
    group.sample_size(20);
    for n in [20u32, 59] {
        group.bench_function(format!("n={n}"), |b| {
            b.iter(|| perovskite_supercell(std::hint::black_box([n; 3])));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_supercell);
criterion_main!(benches);
