//! Property tests: random crystals survive every format.

use glam::DVec3;
use mergen3d_core::{Element, Lattice, LatticeParameters, Structure};
use mergen3d_io::{Format, read_str, write_string};
use proptest::prelude::*;

fn crystal() -> impl Strategy<Value = Structure> {
    let lengths = (3.0..25.0_f64, 3.0..25.0_f64, 3.0..25.0_f64);
    let angles = (60.0..120.0_f64, 60.0..120.0_f64, 60.0..120.0_f64);
    let atoms = prop::collection::vec((1..=96_u8, 0.0..1.0_f64, 0.0..1.0_f64, 0.0..1.0_f64), 1..60);
    (lengths, angles, atoms).prop_filter_map(
        "impossible cell",
        |((a, b, c), (alpha, beta, gamma), atoms)| {
            let lattice =
                Lattice::from_parameters(LatticeParameters { a, b, c, alpha, beta, gamma }).ok()?;
            // Keep away from cells too flat to be real.
            if lattice.volume() < 0.3 * a * b * c {
                return None;
            }
            let mut s = Structure::crystal("random crystal", lattice);
            for (z, x, y, w) in atoms {
                let site = s.element_site(Element::new(z).expect("1..=96"));
                s.push_atom(lattice.to_cartesian(DVec3::new(x, y, w)), site);
            }
            Some(s)
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    #[test]
    fn random_crystals_survive_every_format(s in crystal()) {
        for format in Format::WRITABLE {
            let text = write_string(std::slice::from_ref(&s), format).expect("writable");
            prop_assert_eq!(Format::sniff(&text), Some(format));
            let again = read_str(&text, format).expect("readable").structures.remove(0);
            prop_assert_eq!(again.atoms.elements(), s.atoms.elements(), "{}", format);
            let tolerance = match format {
                Format::Pdb => 1e-3,
                Format::Mol => 1e-4,
                Format::Cif => 1e-4,
                Format::Poscar | Format::Xyz | Format::Xsf | Format::LammpsData => 1e-8,
                Format::EspressoInput
                | Format::CastepCell
                | Format::AimsGeometry
                | Format::GaussianInput
                | Format::OrcaInput => 1e-8,
                Format::Cube => unreachable!("not writable alone"),
            };
            for (p, q) in s.atoms.positions().iter().zip(again.atoms.positions()) {
                let moved = match (format, s.lattice, again.lattice) {
                    // LAMMPS turns the cell to put a along x: compare fractions.
                    (Format::LammpsData, Some(before), Some(after)) => before
                        .to_cartesian(before.to_fractional(*p) - after.to_fractional(*q))
                        .length(),
                    _ => p.distance(*q),
                };
                prop_assert!(moved < tolerance, "{}: {} vs {}", format, p, q);
            }
            let crystal = !matches!(format, Format::Mol | Format::OrcaInput);
            prop_assert_eq!(again.lattice.is_some(), crystal);
        }
    }
}
