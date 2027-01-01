//! Trajectories: XDATCAR, LAMMPS dumps and data files, multi-frame XYZ,
//! NEB folders; indexing, decoding and the frames that end a run early.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use glam::DVec3;
use mergen3d_core::{Element, Lattice, Structure};
use mergen3d_io::lammps::{DumpWriter, element_from_mass, write_data};
use mergen3d_io::xdatcar::XdatcarWriter;
use mergen3d_io::{
    Compression, Format, ReadError, ReadOptions, Trajectory, TrajectoryFormat, VelocityUnit,
    compress, read_file, read_file_with,
};

/// A fresh folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mergen3d-traj-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(path: &std::path::Path) -> Trajectory {
    let trajectory = Trajectory::open(path, &ReadOptions::default()).unwrap();
    trajectory.index(&AtomicBool::new(false)).unwrap();
    trajectory
}

fn close(a: DVec3, b: DVec3) -> bool {
    (a - b).abs().max_element() < 1e-6
}

const XDATCAR: &str = "\
SiO test
           1
     4.000000    0.000000    0.000000
     0.000000    5.000000    0.000000
     0.000000    0.000000    6.000000
   Si   O
    1    2
Direct configuration=     1
  0.00000000  0.00000000  0.00000000
  0.50000000  0.50000000  0.50000000
  0.25000000  0.00000000  0.00000000
Direct configuration=     2
  0.10000000  0.00000000  0.00000000
  0.50000000  0.60000000  0.50000000
  0.25000000  0.00000000  0.10000000
Direct configuration=     3
  0.20000000  0.00000000  0.00000000
  0.50000000  0.70000000  0.50000000
  0.25000000  0.00000000  0.20000000
";

#[test]
fn xdatcar_frames_are_found_and_decoded() {
    let dir = scratch("xdatcar");
    let path = dir.join("XDATCAR");
    std::fs::write(&path, XDATCAR).unwrap();
    let trajectory = Trajectory::open(&path, &ReadOptions::default()).unwrap();
    assert_eq!(trajectory.format, TrajectoryFormat::Xdatcar);
    // Only the first frame is known before indexing.
    assert_eq!(trajectory.frame_count(), 1);
    assert_eq!(trajectory.first.formula(), "O2Si");
    trajectory.index(&AtomicBool::new(false)).unwrap();
    assert!(trajectory.is_indexed());
    assert_eq!(trajectory.frame_count(), 3);
    assert!(trajectory.stopped().is_none());
    let frame = trajectory.frame(2).unwrap();
    assert_eq!(frame.step, Some(3));
    assert!(frame.lattice.is_none());
    assert!(close(frame.positions[0], DVec3::new(0.8, 0.0, 0.0)));
    assert!(close(frame.positions[1], DVec3::new(2.0, 3.5, 3.0)));
    assert!(close(frame.positions[2], DVec3::new(1.0, 0.0, 1.2)));
    // The first frame decodes like the structure read on opening.
    let first = trajectory.frame(0).unwrap();
    assert_eq!(first.positions, trajectory.first.atoms.positions());
    let structure = trajectory.structure(&frame);
    assert_eq!(structure.atoms.elements(), trajectory.first.atoms.elements());
    assert_eq!(structure.atoms.positions()[0], frame.positions[0]);
}

#[test]
fn xdatcar_with_a_changing_cell_repeats_its_header() {
    let mut text = String::new();
    for (k, a) in [4.0, 4.4].iter().enumerate() {
        text.push_str(&format!(
            "NPT\n 1.0\n {a} 0 0\n 0 4 0\n 0 0 4\n Na\n 1\nDirect configuration= {}\n 0.5 0.5 0.5\n",
            k + 1
        ));
    }
    let dir = scratch("npt");
    let path = dir.join("XDATCAR");
    std::fs::write(&path, &text).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.frame_count(), 2);
    let frame = trajectory.frame(1).unwrap();
    assert_eq!(frame.lattice.unwrap().a(), DVec3::new(4.4, 0.0, 0.0));
    assert!(close(frame.positions[0], DVec3::new(2.2, 2.0, 2.0)));
    assert!(close(trajectory.frame(0).unwrap().positions[0], DVec3::splat(2.0)));
}

#[test]
fn a_cut_frame_ends_the_trajectory_before_it() {
    let cut = &XDATCAR[..XDATCAR.len() - 40];
    let dir = scratch("cut");
    let path = dir.join("XDATCAR");
    std::fs::write(&path, cut).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.frame_count(), 2);
    let note = trajectory.stopped().unwrap();
    assert!(note.starts_with("frame 3:"), "{note}");
}

#[test]
fn the_xdatcar_writer_round_trips() {
    let lattice = Lattice::new(
        DVec3::new(5.0, 0.0, 0.0),
        DVec3::new(1.0, 5.0, 0.0),
        DVec3::new(0.0, 0.5, 6.0),
    )
    .unwrap();
    let mut first = Structure::crystal("written", lattice);
    let ti = first.element_site(Element::new(22).unwrap());
    let o = first.element_site(Element::O);
    first.push_atom(DVec3::new(0.1, 0.2, 0.3), ti);
    first.push_atom(DVec3::new(2.0, 2.0, 2.0), o);
    let frames: Vec<Vec<DVec3>> = (0..4)
        .map(|k| {
            vec![
                DVec3::new(0.1 + 0.1 * f64::from(k), 0.2, 0.3),
                DVec3::new(2.0, 2.0, 2.0 + 0.2 * f64::from(k)),
            ]
        })
        .collect();
    let mut bytes = Vec::new();
    let mut writer = XdatcarWriter::new(&first, false, &mut bytes).unwrap();
    for frame in &frames {
        writer.frame(None, frame).unwrap();
    }
    writer.finish().unwrap();
    let dir = scratch("writer");
    let path = dir.join("XDATCAR");
    std::fs::write(&path, &bytes).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.frame_count(), 4);
    for (k, frame) in frames.iter().enumerate() {
        let read = trajectory.frame(k).unwrap();
        for (a, b) in read.positions.iter().zip(frame) {
            assert!((*a - *b).length() < 1e-6, "{a} vs {b}");
        }
    }
}

#[test]
fn compressed_trajectories_are_read_from_memory() {
    let dir = scratch("gz");
    let path = dir.join("XDATCAR.gz");
    std::fs::write(&path, compress::compress(XDATCAR.as_bytes(), Compression::Gzip).unwrap())
        .unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.compression, Compression::Gzip);
    assert_eq!(trajectory.frame_count(), 3);
    assert!(close(trajectory.frame(1).unwrap().positions[0], DVec3::new(0.4, 0.0, 0.0)));
}

const XYZ: &str = "\
3
Lattice=\"10 0 0 0 10 0 0 0 10\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-1.0
O 0 0 0 0.1 0 0
H 0.96 0 0 0 0 0
H -0.24 0.93 0 0 0 0

3
Lattice=\"11 0 0 0 10 0 0 0 10\" Properties=species:S:1:pos:R:3:forces:R:3 energy=-1.1
O 0.1 0 0 0.1 0 0
H 1.06 0 0 0 0 0
H -0.14 0.93 0 0 0 0
";

#[test]
fn multi_frame_xyz_streams_its_frames() {
    let dir = scratch("xyz");
    let path = dir.join("water.extxyz");
    std::fs::write(&path, XYZ).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.format, TrajectoryFormat::Xyz);
    assert_eq!(trajectory.frame_count(), 2);
    assert!(trajectory.has_more_frames().unwrap());
    // Forces belong to one frame and are not kept.
    assert!(trajectory.first.columns.is_empty());
    let frame = trajectory.frame(1).unwrap();
    assert_eq!(frame.lattice.unwrap().a().x, 11.0);
    assert!(close(frame.positions[1], DVec3::new(1.06, 0.0, 0.0)));

    // One frame, then blank lines: a structure rather than a trajectory.
    let one = format!("{}\n\n  \n", XYZ.split_inclusive('\n').take(5).collect::<String>());
    std::fs::write(&path, &one).unwrap();
    let single = Trajectory::open(&path, &ReadOptions::default()).unwrap();
    assert!(!single.has_more_frames().unwrap());

    // A frame with other atoms is an error when decoded; a frame with
    // another atom count ends the trajectory.
    let swapped = XYZ.replace("O 0.1 0 0", "N 0.1 0 0");
    std::fs::write(&path, &swapped).unwrap();
    let error = open(&path).frame(1).unwrap_err().to_string();
    assert!(error.contains("atom 1 is N, but O"), "{error}");
    let shorter = format!("{XYZ}2\n\nO 0 0 0\nH 1 0 0\n");
    std::fs::write(&path, &shorter).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.frame_count(), 2);
    assert!(trajectory.stopped().unwrap().contains("2 atoms, not 3"));
}

/// A triclinic dump, atoms out of id order, with an element column and
/// image flags.
const DUMP: &str = "\
ITEM: TIMESTEP
100
ITEM: NUMBER OF ATOMS
3
ITEM: BOX BOUNDS xy xz yz pp pp pp
-1.0 11.0 1.0
0.0 10.0 0.0
0.0 10.0 0.0
ITEM: ATOMS id element x y z ix iy iz
3 O 2.0 1.0 1.0 0 0 0
1 Ti 0.0 0.0 0.0 1 0 0
2 O 5.0 5.0 5.0 0 -1 0
ITEM: TIMESTEP
200
ITEM: NUMBER OF ATOMS
3
ITEM: BOX BOUNDS xy xz yz pp pp pp
-1.0 11.0 1.0
0.0 10.0 0.0
0.0 10.0 0.0
ITEM: ATOMS id element x y z ix iy iz
1 Ti 0.5 0.0 0.0 1 0 0
2 O 5.0 5.5 5.0 0 -1 0
3 O 2.0 1.0 1.5 0 0 1
";

#[test]
fn lammps_dumps_keep_atoms_in_id_order() {
    let dir = scratch("dump");
    let path = dir.join("run.lammpstrj");
    std::fs::write(&path, DUMP).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.format, TrajectoryFormat::LammpsDump);
    assert_eq!(trajectory.frame_count(), 2);
    let ti = Element::new(22).unwrap();
    assert_eq!(trajectory.first.atoms.elements(), &[ti, Element::O, Element::O]);
    // xlo = -1 - min(0, xy) = -1: the box corner; positions are taken from it.
    let lattice = trajectory.first.lattice.unwrap();
    assert_eq!(lattice.a(), DVec3::new(11.0, 0.0, 0.0));
    assert_eq!(lattice.b(), DVec3::new(1.0, 10.0, 0.0));
    let first = trajectory.frame(0).unwrap();
    assert_eq!(first.step, Some(100));
    assert!(close(first.positions[0], DVec3::new(1.0, 0.0, 0.0)));
    assert!(close(first.positions[2], DVec3::new(3.0, 1.0, 1.0)));
    assert_eq!(first.images.as_ref().unwrap()[1], [0, -1, 0]);
    let second = trajectory.frame(1).unwrap();
    assert_eq!(second.step, Some(200));
    assert!(close(second.positions[0], DVec3::new(1.5, 0.0, 0.0)));
    assert_eq!(second.images.unwrap()[2], [0, 0, 1]);
}

#[test]
fn lammps_velocities_follow_the_atom_ids() {
    let dir = scratch("dump-velocities");
    let header = "ITEM: TIMESTEP\n0\nITEM: NUMBER OF ATOMS\n2\nITEM: BOX BOUNDS pp pp pp\n\
                  0 10\n0 10\n0 10\n";
    let atoms = "ITEM: ATOMS id element x y z vx vy vz mass\n\
                 2 O 1 1 1 0.5 0 -2e-1 15.999\n1 Ti 0 0 0 0 0.25 0 47.867\n";
    let frame = format!("{header}{atoms}");
    for (units, unit) in [
        ("", None),
        ("ITEM: UNITS\nmetal\n", Some(VelocityUnit::AngstromPerPs)),
        ("ITEM: UNITS\nreal\n", Some(VelocityUnit::AngstromPerFs)),
        ("ITEM: UNITS\nlj\n", None),
    ] {
        let path = dir.join("run.lammpstrj");
        std::fs::write(&path, format!("{units}{frame}{frame}")).unwrap();
        let trajectory = open(&path);
        assert_eq!(trajectory.frame_count(), 2);
        // LAMMPS writes the units once; they hold for every frame.
        for k in 0..2 {
            let (at, motion) = trajectory.frame_and_motion(k).unwrap();
            assert!(close(at.positions[1], DVec3::ONE));
            let motion = motion.unwrap();
            assert_eq!(motion.unit, unit);
            assert_eq!(motion.velocities, [DVec3::Y * 0.25, DVec3::new(0.5, 0.0, -0.2)]);
            assert_eq!(motion.masses, Some(vec![47.867, 15.999]));
        }
    }
    let path = dir.join("still.lammpstrj");
    std::fs::write(&path, DUMP).unwrap();
    assert_eq!(open(&path).frame_and_motion(1).unwrap().1, None);
}

#[test]
fn extended_xyz_velocities_and_momenta_are_read() {
    let dir = scratch("xyz-velocities");
    let read = |name: &str, properties: &str, rows: [&str; 2]| {
        let path = dir.join(name);
        let frame =
            format!("2\nProperties=species:S:1:pos:R:3:{properties}\n{}\n{}\n", rows[0], rows[1]);
        std::fs::write(&path, format!("{frame}{frame}")).unwrap();
        open(&path).frame_and_motion(1).unwrap().1
    };
    let momenta = read(
        "a.xyz",
        "forces:R:3:momenta:R:3",
        ["O 0 0 0 9 9 9 15.999 0 0", "H 1 0 0 9 9 9 0 2.016 0"],
    )
    .unwrap();
    assert_eq!((momenta.unit, momenta.masses), (Some(VelocityUnit::Ase), None));
    assert!((momenta.velocities[0].x - 15.999 / Element::O.mass()).abs() < 1e-12);
    assert!((momenta.velocities[1].y - 2.016 / Element::H.mass()).abs() < 1e-12);
    let velocities =
        read("b.xyz", "mass:R:1:vel:R:3", ["O 0 0 0 16 0.1 0 0", "H 1 0 0 1 0 0.2 0"]).unwrap();
    assert_eq!((velocities.unit, velocities.masses), (None, Some(vec![16.0, 1.0])));
    assert_eq!(velocities.velocities, [DVec3::X * 0.1, DVec3::Y * 0.2]);
    assert_eq!(read("c.xyz", "forces:R:3", ["O 0 0 0 1 1 1", "H 1 0 0 1 1 1"]), None);
}

#[test]
fn unwrapped_coordinates_are_wrapped_with_their_images() {
    let dump = "\
ITEM: TIMESTEP
0
ITEM: NUMBER OF ATOMS
2
ITEM: BOX BOUNDS pp pp ff
0 10
0 10
0 10
ITEM: ATOMS id type xsu ysu zsu
1 1 1.25 -0.5 1.5
2 2 0.5 0.5 0.5
";
    let dir = scratch("unwrapped");
    let path = dir.join("dump.unwrapped");
    std::fs::write(&path, dump).unwrap();
    let options = ReadOptions { lammps_types: vec![Element::new(29).unwrap(), Element::H] };
    let trajectory = Trajectory::open(&path, &options).unwrap();
    assert_eq!(trajectory.first.pbc, [true, true, false]);
    let frame = trajectory.frame(0).unwrap();
    // z is not periodic: it stays where it is.
    assert!(close(frame.positions[0], DVec3::new(2.5, 5.0, 15.0)));
    assert_eq!(frame.images.unwrap()[0], [1, -1, 0]);
}

#[test]
fn lammps_types_come_from_a_data_file_or_the_user() {
    let dump = DUMP
        .replace("id element x y z ix iy iz", "id type x y z ix iy iz")
        .replace(" Ti ", " 1 ")
        .replace(" O ", " 2 ");
    let dir = scratch("types");
    let path = dir.join("run.lammpstrj");
    std::fs::write(&path, &dump).unwrap();
    // Nothing says what the types are: the user is asked.
    match Trajectory::open(&path, &ReadOptions::default()) {
        Err(ReadError::LammpsTypes { types, .. }) => assert_eq!(types, [1, 2]),
        other => panic!("expected a question about types, got {other:?}"),
    }
    // Types the user gave.
    let options = ReadOptions { lammps_types: vec![Element::new(26).unwrap(), Element::N] };
    let trajectory = Trajectory::open(&path, &options).unwrap();
    assert_eq!(trajectory.first.atoms.elements()[1], Element::N);
    // Masses of a data file next to it.
    let data = "\
from write_data

3 atoms
2 atom types

0 10 xlo xhi
0 10 ylo yhi
0 10 zlo zhi

Masses

1 47.867
2 15.9994

Atoms # atomic

1 1 0 0 0
2 2 1 1 1
3 2 2 2 2
";
    std::fs::write(dir.join("run.data"), data).unwrap();
    let trajectory = Trajectory::open(&path, &ReadOptions::default()).unwrap();
    assert_eq!(
        trajectory.first.atoms.elements(),
        &[Element::new(22).unwrap(), Element::O, Element::O]
    );
    assert!(trajectory.warnings[0].contains("1 = Ti, 2 = O"), "{:?}", trajectory.warnings);
}

#[test]
fn masses_name_elements() {
    assert_eq!(element_from_mass(15.9994), Some(Element::O));
    assert_eq!(element_from_mass(58.69), Some(Element::new(28).unwrap()));
    assert_eq!(element_from_mass(1.008), Some(Element::H));
    // Reduced units, and masses of no element.
    assert_eq!(element_from_mass(1.0), None);
    assert_eq!(element_from_mass(39.5), None);
}

#[test]
fn lammps_data_files_read_and_write() {
    let data = "\
LAMMPS data file: water in a tilted box

3 atoms
2 atom types
2 bonds
1 bond types

-5.0 5.0 xlo xhi
-5.0 5.0 ylo yhi
-5.0 5.0 zlo zhi
1.0 0.0 0.0 xy xz yz

Masses

1 15.9994 # O
2 1.008 # H

Atoms # full

1 1 1 -0.8 0.0 0.0 0.0
3 1 2 0.4 -0.24 0.93 0.0
2 1 2 0.4 0.96 0.0 0.0

Velocities

1 0 0 0
2 0 0 0
3 0 0 0

Bonds

1 1 1 2
2 1 1 3
";
    let dir = scratch("data");
    let path = dir.join("water.data");
    std::fs::write(&path, data).unwrap();
    let structure = read_file(&path).unwrap().structures.remove(0);
    assert_eq!(structure.atoms.elements(), &[Element::O, Element::H, Element::H]);
    assert_eq!(structure.lattice.unwrap().b(), DVec3::new(1.0, 10.0, 0.0));
    // Positions are measured from the box corner; atoms sorted by id.
    assert!(close(structure.atoms.positions()[1], DVec3::new(5.96, 5.0, 5.0)));
    assert_eq!(structure.bonds.len(), 2);
    assert_eq!((structure.bonds[1].a, structure.bonds[1].b), (0, 2));

    let written = write_data(&structure).unwrap();
    std::fs::write(&path, &written).unwrap();
    let back = read_file(&path).unwrap().structures.remove(0);
    assert_eq!(back.atoms.elements(), structure.atoms.elements());
    let (a, b) = (structure.lattice.unwrap().parameters(), back.lattice.unwrap().parameters());
    assert!((a.a - b.a).abs() < 1e-8 && (a.gamma - b.gamma).abs() < 1e-8);
    let d = |s: &Structure| (s.atoms.positions()[0] - s.atoms.positions()[2]).length();
    assert!((d(&structure) - d(&back)).abs() < 1e-8);
    assert_eq!(back.bonds.len(), 2);

    // Without masses that name elements, the types are asked for, and then read.
    let bare = data.replace("1 15.9994 # O", "1 16.5").replace("2 1.008 # H", "2 1.0");
    std::fs::write(&path, &bare).unwrap();
    assert!(matches!(read_file(&path), Err(ReadError::LammpsTypes { .. })));
    let options = ReadOptions { lammps_types: vec![Element::O, Element::H] };
    assert_eq!(read_file_with(&path, &options).unwrap().structures[0].formula(), "H2O");
}

#[test]
fn neb_folders_are_trajectories_of_their_images() {
    let dir = scratch("neb");
    let poscar = |x: f64| format!("H2\n1.0\n5 0 0\n0 5 0\n0 0 5\nH\n2\nDirect\n0 0 0\n{x} 0 0\n");
    for (k, x) in [0.1, 0.2, 0.3].iter().enumerate() {
        let image = dir.join(format!("{k:02}"));
        std::fs::create_dir_all(&image).unwrap();
        let name = if k == 1 { "CONTCAR" } else { "POSCAR" };
        std::fs::write(image.join(name), poscar(*x)).unwrap();
    }
    // An empty CONTCAR is not used.
    std::fs::write(dir.join("02").join("CONTCAR"), "").unwrap();
    assert_eq!(TrajectoryFormat::from_path(&dir), Some(TrajectoryFormat::Neb));
    let trajectory = open(&dir);
    assert_eq!(trajectory.frame_count(), 3);
    assert!(close(trajectory.frame(2).unwrap().positions[1], DVec3::new(1.5, 0.0, 0.0)));
    assert_eq!(trajectory.frame(1).unwrap().step, Some(1));
    assert!(trajectory.warnings.iter().any(|w| w.contains("images 01 were read from CONTCAR")));
}

#[test]
fn trajectory_formats_are_recognized() {
    let name = |n: &str| TrajectoryFormat::from_path(std::path::Path::new(n));
    assert_eq!(name("XDATCAR"), Some(TrajectoryFormat::Xdatcar));
    assert_eq!(name("XDATCAR_300K.gz"), Some(TrajectoryFormat::Xdatcar));
    assert_eq!(name("run.lammpstrj"), Some(TrajectoryFormat::LammpsDump));
    assert_eq!(name("dump.melt"), Some(TrajectoryFormat::LammpsDump));
    assert_eq!(name("md.extxyz"), Some(TrajectoryFormat::Xyz));
    assert_eq!(name("quartz.cif"), None);
    assert_eq!(TrajectoryFormat::sniff(DUMP), Some(TrajectoryFormat::LammpsDump));
    assert_eq!(TrajectoryFormat::sniff(XDATCAR), Some(TrajectoryFormat::Xdatcar));
    assert_eq!(
        TrajectoryFormat::sniff("SiO\n1.0\n4 0 0\n0 4 0\n0 0 4\nSi\n1\nDirect\n0 0 0\n"),
        None
    );
    assert_eq!(Format::from_path(std::path::Path::new("data.melt")), Some(Format::LammpsData));
    assert_eq!(Format::sniff("title\n\n8 atoms\n2 atom types\n"), Some(Format::LammpsData));
}

#[test]
fn the_lammps_dump_writer_round_trips() {
    let dir = scratch("dump-writer");
    // A tilted cell that is not in LAMMPS's form: a is not along x.
    let lattice = Lattice::new(
        DVec3::new(3.0, 1.0, 0.0),
        DVec3::new(-1.0, 4.0, 0.5),
        DVec3::new(0.5, 0.3, 5.0),
    )
    .unwrap();
    let elements = [Element::new(22).unwrap(), Element::O];
    let fractions = [DVec3::new(0.1, 0.2, 0.3), DVec3::new(0.6, 0.5, 0.9)];
    let positions: Vec<DVec3> = fractions.iter().map(|&f| lattice.to_cartesian(f)).collect();
    let mut first = Structure::crystal("TiO", lattice);
    for (&element, &p) in elements.iter().zip(&positions) {
        let site = first.element_site(element);
        first.push_atom(p, site);
    }
    let path = dir.join("run.lammpstrj");
    let mut writer = DumpWriter::new(&first, false, std::fs::File::create(&path).unwrap());
    writer.frame(0, Some(&lattice), &positions).unwrap();
    let moved: Vec<DVec3> = positions.iter().map(|p| *p + DVec3::new(0.1, 0.0, 0.0)).collect();
    writer.frame(500, Some(&lattice), &moved).unwrap();
    writer.finish().unwrap();

    let trajectory = open(&path);
    assert_eq!(trajectory.format, TrajectoryFormat::LammpsDump);
    assert_eq!(trajectory.frame_count(), 2);
    assert_eq!(trajectory.first.atoms.elements(), &elements);
    let read = trajectory.first.lattice.unwrap();
    let lengths = |l: &Lattice| l.vectors().map(|v| v.length());
    for (x, y) in lengths(&read).iter().zip(lengths(&lattice)) {
        assert!((x - y).abs() < 1e-8, "{x} {y}");
    }
    let frame = trajectory.frame(1).unwrap();
    assert_eq!(frame.step, Some(500));
    let cell = frame.lattice.unwrap_or(read);
    for (p, q) in frame.positions.iter().zip(&moved) {
        let (a, b) = (cell.to_fractional(*p), lattice.to_fractional(*q));
        let d = a - b;
        let wrapped = d - d.round();
        assert!(wrapped.abs().max_element() < 1e-7, "{a} {b}");
    }
}
