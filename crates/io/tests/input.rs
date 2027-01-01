//! Input files of DFT and quantum-chemistry programs: what is read from
//! them, and that everything but the structure stays when they are written.

use glam::DVec3;
use mergen3d_core::{ColumnData, Element, Lattice, Structure};
use mergen3d_io::{Format, columns, read_str, write_string, write_string_like};

const ESPRESSO: &str = "! iron and nickel
&CONTROL
  calculation = 'relax'  ! nat = 7
  outdir = './a=b, c/'
/
&system
  ibrav = 7, celldm(1) = 6.0, celldm(3)=1.5,
  nat = 2
  ntyp = 2
  ecutwfc = 45.0, nspin = 2
  starting_magnetization(1) = 0.5
/
&ELECTRONS
  conv_thr = 1.d-9
/
ATOMIC_SPECIES
  Fe1  55.845  Fe.pbe.UPF
  NI   58.693  Ni.pbe.UPF
K_POINTS automatic
  6 6 4 1 1 1

ATOMIC_POSITIONS (crystal)
  Fe1  0.0  0.0  0.0  0 0 1
  NI   1/2  1/2*3^(-1/2)  -1/4
# the end
";

const CELL: &str = "%BLOCK LATTICE_ABC
  5.0 5.0 8.0   ! Angstrom
  90 90 120
%ENDBLOCK LATTICE_ABC

%BLOCK POSITIONS_FRAC
  Fe:up  0.0 0.0 0.0  SPIN= 2.5
  Fe:dn  0.5 0.5 0.5  SPIN=-2.5
  O      0.25 0.25 0.1
%ENDBLOCK POSITIONS_FRAC

%BLOCK SPECIES_POT
C19
%ENDBLOCK SPECIES_POT

%BLOCK IONIC_CONSTRAINTS
fix: Fe:dn
%ENDBLOCK IONIC_CONSTRAINTS
%BLOCK SYMMETRY_OPS
 1 0 0
 0 1 0
 0 0 1
 0 0 0
%ENDBLOCK SYMMETRY_OPS
KPOINT_MP_GRID 4 4 2
";

const GEOMETRY: &str = "# a slab
lattice_vector 3.0 0.0 0.0
  constrain_relaxation .true.
lattice_vector 0.0 3.0 0.0
lattice_vector 0.0 0.0 20.0
atom_frac 0.0 0.0 0.1 Cu1
  constrain_relaxation .true.
atom_frac 0.5 0.5 0.2 Cu2
  initial_moment 1.5
  initial_charge -0.5
# a field along z
homogeneous_field 0.0 0.0 0.1
";

const GAUSSIAN: &str = "%mem=1GB
#p M062X/Def2TZVP opt
  freq geom=connectivity

peroxide

0,1
H
O 1 r
O,2,1.45,1,a
H  3 r  2 a  1 d

r 0.97
a=100.0
d 120.0

 1 2 1.0
 2 3 1.0
 3 4 1.0
 4

H O 0
6-31G
****

";

const ORCA: &str = "! r2SCAN-3c Opt # method
%pal nprocs 4 end
* xyz -1 1
  O   0.0 0.0 0.0
  H:  0.0 0.0 3.0
  H(1)  0.96 0.0 0.0
*
%scf MaxIter 300 end
";

fn read(text: &str, format: Format) -> Structure {
    assert_eq!(Format::sniff(text), Some(format));
    read_str(text, format).expect("readable").structures.remove(0)
}

fn again(s: &Structure, format: Format, original: &str) -> String {
    write_string_like(std::slice::from_ref(s), format, Some(original)).expect("writable")
}

fn symbols(s: &Structure) -> Vec<&str> {
    s.atoms.elements().iter().map(|e| e.symbol()).collect()
}

fn free(s: &Structure) -> Vec<bool> {
    match &s.column(columns::SELECTIVE_DYNAMICS).expect("constraints").data {
        ColumnData::Logical { width: 3, values } => values.clone(),
        other => panic!("{other:?}"),
    }
}

/// Without the first atom, and with one of another element more.
fn changed(s: &Structure) -> Structure {
    let mut made = match s.lattice {
        Some(lattice) => Structure::crystal("changed", lattice),
        None => Structure::molecule("changed"),
    };
    for (&element, &at) in s.atoms.elements().iter().zip(s.atoms.positions()).skip(1) {
        let site = made.element_site(element);
        made.push_atom(at, site);
    }
    let site = made.element_site(Element::from_symbol("S").expect("sulfur"));
    made.push_atom(DVec3::new(0.5, 0.25, 0.125), site);
    made
}

fn same(a: &Structure, b: &Structure) {
    assert_eq!(a.atoms.elements(), b.atoms.elements());
    for (p, q) in a.atoms.positions().iter().zip(b.atoms.positions()) {
        assert!(p.distance(*q) < 1e-8, "{p} {q}");
    }
    assert_eq!(a.lattice.is_some(), b.lattice.is_some());
    if let (Some(a), Some(b)) = (a.lattice, b.lattice) {
        for (v, w) in a.vectors().iter().zip(b.vectors()) {
            assert!(v.distance(w) < 1e-8, "{v} {w}");
        }
    }
}

/// The lines of `text` that are not in `other`.
fn missing<'a>(text: &'a str, other: &str) -> Vec<&'a str> {
    text.lines().filter(|l| !other.lines().any(|o| o == *l)).collect()
}

#[test]
fn espresso_inputs_are_read_and_keep_the_rest() {
    let s = read(ESPRESSO, Format::EspressoInput);
    assert_eq!(symbols(&s), ["Fe", "Ni"]);
    let (a, c) = (6.0 * 0.529_177_210_903, 9.0 * 0.529_177_210_903);
    let lattice = s.lattice.expect("a cell");
    let expected = DVec3::new(a / 2.0, -a / 2.0, c / 2.0);
    assert!(lattice.a().distance(expected) < 1e-9, "{}", lattice.a());
    let at = lattice.to_fractional(s.atoms.positions()[1]);
    assert!(at.distance(DVec3::new(0.5, 0.5 / 3_f64.sqrt(), -0.25)) < 1e-12, "{at}");
    assert_eq!(free(&s), [false, false, true, true, true, true]);

    // Nothing but the rows of the atoms is written anew.
    let text = again(&s, Format::EspressoInput, ESPRESSO);
    same(&read(&text, Format::EspressoInput), &s);
    assert_eq!(missing(ESPRESSO, &text).len(), 3, "{text}");
    assert!(text.contains("# the end"));

    // Another cell is written as vectors, and a new species gets a row.
    let mut made = changed(&s);
    made.lattice = Lattice::new(DVec3::X * 4.0, DVec3::Y * 5.0, DVec3::Z * 6.0).ok();
    let text = again(&made, Format::EspressoInput, ESPRESSO);
    same(&read(&text, Format::EspressoInput), &made);
    assert!(text.contains("ntyp = 3") && text.contains("S.UPF"), "{text}");
    assert!(text.contains("ibrav = 0") && !text.contains("celldm"), "{text}");
    for kept in ["outdir = './a=b, c/'", "! nat = 7", "6 6 4 1 1 1", "ecutwfc = 45.0, nspin = 2"] {
        assert!(text.contains(kept), "{kept}: {text}");
    }
    assert!(text.lines().any(|l| l.trim().starts_with("NI ") && !l.contains("UPF")), "{text}");
}

#[test]
fn espresso_cells_without_their_numbers_are_refused() {
    for (from, to) in
        [("celldm(3)=1.5,", ""), ("ibrav = 7", "ibrav = 42"), ("nat = 2\n", "space_group = 9\n")]
    {
        let text = ESPRESSO.replace(from, to);
        assert!(read_str(&text, Format::EspressoInput).is_err(), "{to}");
    }
}

#[test]
fn castep_cells_are_read_and_keep_the_rest() {
    let s = read(CELL, Format::CastepCell);
    assert_eq!(symbols(&s), ["Fe", "Fe", "O"]);
    let free = free(&s);
    assert_eq!(free, [[true; 3], [false; 3], [true; 3]].concat());
    match &s.column(columns::MAGNETIC_MOMENT).expect("moments").data {
        ColumnData::Real { width: 3, values } => assert_eq!(values[5], -2.5),
        other => panic!("{other:?}"),
    }
    let text = again(&s, Format::CastepCell, CELL);
    same(&read(&text, Format::CastepCell), &s);
    for kept in ["5.0 5.0 8.0   ! Angstrom", "C19", "fix: Fe:dn", "KPOINT_MP_GRID 4 4 2"] {
        assert!(text.contains(kept), "{kept}: {text}");
    }
    // The program finds the operations of the new structure itself.
    assert!(text.contains("SYMMETRY_GENERATE") && !text.contains("SYMMETRY_OPS"), "{text}");

    let made = changed(&s);
    let text = again(&made, Format::CastepCell, CELL);
    same(&read(&text, Format::CastepCell), &made);
    assert!(!text.contains("fix:"), "the constraint on an atom that is gone: {text}");
}

#[test]
fn aims_geometries_are_read_and_keep_the_rest() {
    let s = read(GEOMETRY, Format::AimsGeometry);
    assert_eq!(symbols(&s), ["Cu", "Cu"]);
    assert!(s.atoms.positions()[1].distance(DVec3::new(1.5, 1.5, 4.0)) < 1e-12);
    assert_eq!(free(&s), [[false; 3], [true; 3]].concat());
    let text = again(&s, Format::AimsGeometry, GEOMETRY);
    same(&read(&text, Format::AimsGeometry), &s);
    let order = [
        "# a slab",
        "constrain_relaxation .true.",
        "atom_frac",
        "Cu2",
        "initial_charge -0.5",
        "homogeneous_field",
    ];
    let mut at = 0;
    for word in order {
        at += text[at..].find(word).unwrap_or_else(|| panic!("{word}: {text}"));
    }
    // A charge belongs to the atom that was there.
    let text = again(&changed(&s), Format::AimsGeometry, GEOMETRY);
    assert!(!text.contains("initial_charge") && text.contains("homogeneous_field"), "{text}");
}

#[test]
fn gaussian_z_matrices_become_positions() {
    let s = read(GAUSSIAN, Format::GaussianInput);
    assert_eq!(symbols(&s), ["H", "O", "O", "H"]);
    let p = s.atoms.positions();
    assert!((p[0].distance(p[1]) - 0.97).abs() < 1e-12);
    assert!((p[1].distance(p[2]) - 1.45).abs() < 1e-12);
    let angle = (p[1] - p[2]).angle_between(p[3] - p[2]).to_degrees();
    assert!((angle - 100.0).abs() < 1e-9, "{angle}");
    assert_eq!(s.title, "peroxide");

    let text = again(&s, Format::GaussianInput, GAUSSIAN);
    same(&read(&text, Format::GaussianInput), &s);
    // The values of the matrix are gone, the bonds and basis sets stay.
    assert!(!text.contains("a=100.0"), "{text}");
    assert!(text.contains("geom=connectivity") && text.contains(" 2 3 1.0\n"), "{text}");
    assert!(text.ends_with("\n\nH O 0\n6-31G\n****\n\n"), "{text}");

    let text = again(&changed(&s), Format::GaussianInput, GAUSSIAN);
    assert!(!text.contains("geom=connectivity") && !text.contains(" 2 3 1.0\n"), "{text}");
    assert!(text.contains("  freq") && text.contains("6-31G"), "{text}");
}

#[test]
fn gaussian_inputs_without_atoms_say_so() {
    let text = "#p hf/3-21g geom=check\n\nnext\n\n0 1\n\n";
    let error = read_str(text, Format::GaussianInput).expect_err("no atoms").to_string();
    assert!(error.contains("checkpoint"), "{error}");
}

#[test]
fn orca_inputs_are_read_and_keep_the_rest() {
    let found = read_str(ORCA, Format::OrcaInput).expect("readable");
    assert_eq!(found.warnings.len(), 1, "a ghost atom: {:?}", found.warnings);
    let s = read(ORCA, Format::OrcaInput);
    assert_eq!(symbols(&s), ["O", "H"]);
    let text = again(&s, Format::OrcaInput, ORCA);
    same(&read(&text, Format::OrcaInput), &s);
    for kept in
        ["! r2SCAN-3c Opt # method", "%pal nprocs 4 end", "* xyz -1 1", "%scf MaxIter 300 end"]
    {
        assert!(text.contains(kept), "{kept}: {text}");
    }
    // The charge goes along into another program's input.
    let text = write_string(std::slice::from_ref(&s), Format::GaussianInput).expect("writable");
    assert!(text.contains("\n-1 1\n"), "{text}");

    let error = read_str("! HF\n* xyzfile 0 1 water.xyz\n", Format::OrcaInput);
    assert!(error.expect_err("another file").to_string().contains("water.xyz"));
}

#[test]
fn what_a_program_cannot_take_is_refused() {
    let water = read(ORCA, Format::OrcaInput);
    for format in [Format::EspressoInput, Format::CastepCell] {
        assert!(write_string(std::slice::from_ref(&water), format).is_err(), "{format}");
    }
}

/// Labels that tell atoms of an element apart take the form each program
/// knows.
#[test]
fn species_keep_apart() {
    let s = read(CELL, Format::CastepCell);
    let write = |f| write_string(std::slice::from_ref(&s), f).expect("writable");
    let text = write(Format::EspressoInput);
    assert!(text.contains("ntyp = 3"), "{text}");
    let text = write(Format::AimsGeometry);
    assert!(text.contains(" Feup\n") && text.contains(" Fedn\n"), "{text}");
}
