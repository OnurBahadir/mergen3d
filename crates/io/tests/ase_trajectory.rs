//! ASE trajectories (`.traj`): files written here read back, files made by
//! hand in ASE's layout cover what ASE may write, and other files are
//! refused with a reason. `ase_reads_as_ase_does` compares a real file with
//! what ASE reads (run by hand, see `tools/ase_traj.py`).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use glam::DVec3;
use mergen3d_core::{Column, ColumnData, Element, Lattice, Site, Structure};
use mergen3d_io::ase::TrajWriter;
use mergen3d_io::columns::SELECTIVE_DYNAMICS;
use mergen3d_io::{ReadOptions, Trajectory, TrajectoryFormat, VelocityUnit, compress};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mergen3d-ase-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(path: &Path) -> Trajectory {
    let trajectory = Trajectory::open(path, &ReadOptions::default()).unwrap();
    trajectory.index(&AtomicBool::new(false)).unwrap();
    trajectory
}

fn error_of(path: &Path) -> String {
    Trajectory::open(path, &ReadOptions::default()).unwrap_err().to_string()
}

fn int_at(bytes: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// Ti, O, O in a monoclinic cell; atom 1 fixed, atom 2 fixed along z.
fn first() -> Structure {
    let lattice = Lattice::new(
        DVec3::new(4.0, 0.0, 0.0),
        DVec3::new(0.3, 5.0, 0.0),
        DVec3::new(0.0, 0.0, 6.0),
    )
    .unwrap();
    let mut s = Structure::crystal("TiO2", lattice);
    s.pbc = [true, true, false];
    let ti = s.add_site(Site::new("Ti", Element::new(22).unwrap()));
    let o = s.add_site(Site::new("O", Element::O));
    s.push_atom(DVec3::new(0.0, 0.0, 0.0), ti);
    s.push_atom(DVec3::new(1.0, 1.5, 2.0), o);
    s.push_atom(DVec3::new(2.0, 3.0, 4.0), o);
    s.columns.push(Column {
        name: SELECTIVE_DYNAMICS.into(),
        data: ColumnData::Logical {
            width: 3,
            values: vec![true, true, true, false, false, false, true, true, false],
        },
    });
    s
}

fn moved(k: usize) -> Vec<DVec3> {
    let t = k as f64;
    vec![
        DVec3::new(0.01 * t, 0.0, -0.0),
        DVec3::new(1.0 + 0.1 * t.sin(), 1.5, 2.0 + 1e-13 * t),
        DVec3::new(2.0, 3.0 - 0.02 * t, 4.0 + 0.1 / 3.0),
    ]
}

fn cell(k: usize) -> Lattice {
    let s = 1.0 + 0.001 * k as f64;
    Lattice::new(
        DVec3::new(4.0 * s, 0.0, 0.0),
        DVec3::new(0.3, 5.0, 0.0),
        DVec3::new(0.0, 0.0, 6.0),
    )
    .unwrap()
}

fn write(path: &Path, frames: usize, energy: bool) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut writer = TrajWriter::new(&first(), file).unwrap();
    for k in 0..frames {
        let e = energy.then_some(-705.925_920_286_434_8 + 0.1 * k as f64);
        writer.frame(Some(&cell(k)), &moved(k), e).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn written_trajectories_read_back_exactly() {
    let dir = scratch("round-trip");
    let path = dir.join("run.traj");
    write(&path, 50, true);
    let trajectory = open(&path);
    assert_eq!(trajectory.format, TrajectoryFormat::Ase);
    assert_eq!(trajectory.frame_count(), 50);
    assert_eq!(trajectory.stopped(), None);
    assert_eq!(trajectory.time_step_fs, None);
    let first = &trajectory.first;
    assert_eq!(first.atoms.elements(), first_elements().as_slice());
    assert_eq!(first.pbc, [true, true, false]);
    assert_eq!(first.column(SELECTIVE_DYNAMICS), self::first().column(SELECTIVE_DYNAMICS));
    for k in [0, 1, 41, 42, 49] {
        let frame = trajectory.frame(k).unwrap();
        // Bit for bit.
        assert_eq!(frame.positions, moved(k), "frame {k}");
        assert_eq!(frame.lattice.unwrap().vectors(), cell(k).vectors());
        assert_eq!(frame.energy, Some(-705.925_920_286_434_8 + 0.1 * k as f64));
        assert_eq!(frame.step, None);
    }
    // As ASE lays it out: the count, and a table with room for 42² offsets
    // after the frames, 8-byte aligned, so that ASE can append.
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..24], b"- of UlmASE-Trajectory  ");
    assert_eq!((int_at(&bytes, 24), int_at(&bytes, 32)), (3, 50));
    let table = int_at(&bytes, 40) as usize;
    assert_eq!(table % 8, 0);
    assert_eq!(bytes.len(), table + 42 * 42 * 8);
    assert_eq!(int_at(&bytes, table + 50 * 8), 0);

    // One frame: its offset in the header's own slot; no energy, no cell.
    let one = dir.join("one.traj");
    let file = std::fs::File::create(&one).unwrap();
    let mut molecule = Structure::molecule("water");
    let o = molecule.add_site(Site::new("O", Element::O));
    let h = molecule.add_site(Site::new("H", Element::H));
    for (p, site) in [(DVec3::ZERO, o), (DVec3::X, h), (DVec3::Y, h)] {
        molecule.push_atom(p, site);
    }
    let mut writer = TrajWriter::new(&molecule, file).unwrap();
    writer.frame(None, molecule.atoms.positions(), None).unwrap();
    writer.finish().unwrap();
    let bytes = std::fs::read(&one).unwrap();
    assert_eq!((int_at(&bytes, 32), int_at(&bytes, 40)), (1, 48));
    // The arrays come first, then the item: its length and JSON.
    let item = int_at(&bytes, 48) as usize;
    assert_eq!(item + 8 + int_at(&bytes, item) as usize, bytes.len());
    assert_eq!(bytes[item + 8], b'{');
    let trajectory = open(&one);
    assert_eq!(trajectory.frame_count(), 1);
    assert!(!trajectory.has_more_frames().unwrap());
    assert_eq!(trajectory.first.lattice, None);
    assert_eq!(trajectory.first.pbc, [false; 3]);
    let frame = trajectory.frame(0).unwrap();
    assert_eq!((frame.lattice, frame.energy), (None, None));
    assert_eq!(frame.positions, molecule.atoms.positions());
}

fn first_elements() -> Vec<Element> {
    vec![Element::new(22).unwrap(), Element::O, Element::O]
}

/// A ULM file made by hand, as ASE lays it out.
struct Ulm {
    bytes: Vec<u8>,
    offsets: Vec<u64>,
}

impl Ulm {
    fn new(magic: &[u8; 8], tag: &str) -> Self {
        let mut bytes = magic.to_vec();
        bytes.extend_from_slice(format!("{tag:16}").as_bytes());
        for v in [3i64, 0, 48, -1] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        Self { bytes, offsets: Vec::new() }
    }

    fn array(&mut self, data: &[u8]) -> usize {
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(b'#');
        }
        let at = self.bytes.len();
        self.bytes.extend_from_slice(data);
        at
    }

    fn item(&mut self, json: &str) {
        self.offsets.push(self.bytes.len() as u64);
        self.bytes.extend_from_slice(&(json.len() as i64).to_le_bytes());
        self.bytes.extend_from_slice(json.as_bytes());
    }

    fn save(mut self, path: &Path) {
        let table = self.array(&[]);
        for o in &self.offsets {
            self.bytes.extend_from_slice(&(*o as i64).to_le_bytes());
        }
        self.bytes[32..40].copy_from_slice(&(self.offsets.len() as i64).to_le_bytes());
        self.bytes[40..48].copy_from_slice(&(table as i64).to_le_bytes());
        std::fs::write(path, self.bytes).unwrap();
    }
}

fn f64s(values: &[f64], big: bool) -> Vec<u8> {
    values.iter().flat_map(|v| if big { v.to_be_bytes() } else { v.to_le_bytes() }).collect()
}

#[test]
fn the_variants_ase_writes_are_read() {
    let dir = scratch("variants");

    // The older magic, int32 numbers, float32 positions, a molecule (zero
    // cell), a FixAtoms constraint, NaN in the info, and the description of
    // an MD run: 2 fs steps, every 5th written.
    let mut ulm = Ulm::new(b"AFFormat", "ASE-Trajectory");
    let numbers: Vec<u8> = [8i32, 1, 1].iter().flat_map(|z| z.to_le_bytes()).collect();
    let n = ulm.array(&numbers);
    let p32: Vec<u8> = [0.0f32, 0.0, 0.0, 0.96, 0.0, 0.0, -0.24, 0.93, 0.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let p = ulm.array(&p32);
    let timestep = 2.0 * 0.098_226_947_884_640_63;
    ulm.item(&format!(
        r#"{{"version": 1, "ase_version": "3.22.1", "description": {{"type": "molecular-dynamics", "md-type": "VelocityVerlet", "timestep": {timestep}, "interval": 5}}, "pbc": [false, false, false], "numbers.": {{"ndarray": [[3], "int32", {n}]}}, "constraints": "[{{\"name\": \"FixAtoms\", \"kwargs\": {{\"indices\": [0]}}}}, {{\"name\": \"Hookean\", \"kwargs\": {{}}}}]", "positions.": {{"ndarray": [[3, 3], "float32", {p}]}}, "cell": [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]], "calculator.": {{"name": "emt", "energy": -1.5, "forces.": {{"ndarray": [[3, 3], "float64", {p}]}}}}, "info": {{"bad": NaN, "u": "é😀"}}}}"#
    ));
    // A big-endian frame with a cell given as ASE's encoded array.
    let big = f64s(&[0.0, 0.0, 0.1, 0.96, 0.0, 0.1, -0.24, 0.93, 0.1], true);
    let p = ulm.array(&big);
    ulm.item(&format!(
        r#"{{"_little_endian": false, "positions.": {{"ndarray": [[3, 3], "float64", {p}]}}, "cell": {{"__ndarray__": [[3, 3], "float64", [10, 0, 0, 0, 10, 0, 0, 0, 10]]}}, "calculator.": {{"name": "emt", "energy": -1.25}}}}"#
    ));
    // The header again (pbc changed), with the same atoms.
    let n = ulm.array(&numbers);
    let p = ulm.array(&f64s(&[0.0; 9], false));
    ulm.item(&format!(
        r#"{{"pbc": [true, true, true], "numbers.": {{"ndarray": [[3], "int32", {n}]}}, "positions.": {{"ndarray": [[3, 3], "float64", {p}]}}, "cell": [10, 10, 10]}}"#
    ));
    // Other atoms: the trajectory ends before this frame.
    let n = ulm.array(&[1i64, 1].iter().flat_map(|z| z.to_le_bytes()).collect::<Vec<_>>());
    let p = ulm.array(&f64s(&[0.0; 6], false));
    ulm.item(&format!(
        r#"{{"numbers.": {{"ndarray": [[2], "int64", {n}]}}, "positions.": {{"ndarray": [[2, 3], "float64", {p}]}}, "cell": [0, 0, 0]}}"#
    ));
    let path = dir.join("water.traj");
    ulm.save(&path);

    let trajectory = open(&path);
    assert_eq!(trajectory.first.atoms.elements(), [Element::O, Element::H, Element::H]);
    assert_eq!(trajectory.first.lattice, None);
    assert_eq!(trajectory.first.pbc, [false; 3]);
    assert!(trajectory.warnings.iter().any(|w| w.contains("Hookean")), "{:?}", trajectory.warnings);
    let flags = trajectory.first.column(SELECTIVE_DYNAMICS).map(|c| c.data.clone());
    let mut expected = vec![false; 3];
    expected.extend([true; 6]);
    assert_eq!(flags, Some(ColumnData::Logical { width: 3, values: expected }));
    let time_step = trajectory.time_step_fs.unwrap();
    assert!((time_step - 2.0).abs() < 1e-12, "{time_step}");
    assert_eq!(trajectory.frame_count(), 3);
    let stopped = trajectory.stopped().unwrap();
    assert!(stopped.contains("frame 4") && stopped.contains("other atoms"), "{stopped}");

    let frame = trajectory.frame(0).unwrap();
    assert_eq!(frame.positions[1], DVec3::new(f64::from(0.96f32), 0.0, 0.0));
    assert_eq!((frame.lattice, frame.energy, frame.step), (None, Some(-1.5), Some(0)));
    let frame = trajectory.frame(1).unwrap();
    assert_eq!(frame.positions[2], DVec3::new(-0.24, 0.93, 0.1));
    assert_eq!(frame.lattice.unwrap().vectors()[1], DVec3::new(0.0, 10.0, 0.0));
    assert_eq!((frame.energy, frame.step), (Some(-1.25), Some(5)));
    let frame = trajectory.frame(2).unwrap();
    assert_eq!(frame.lattice.unwrap().vectors()[2], DVec3::new(0.0, 0.0, 10.0));
    assert_eq!((frame.energy, frame.step), (None, Some(10)));

    // Compressed files are read too.
    let gz = dir.join("water.traj.gz");
    std::fs::write(
        &gz,
        compress::compress(&std::fs::read(&path).unwrap(), mergen3d_io::Compression::Gzip).unwrap(),
    )
    .unwrap();
    let trajectory = open(&gz);
    assert_eq!(trajectory.frame_count(), 3);
    assert_eq!(trajectory.frame(1).unwrap().energy, Some(-1.25));
}

#[test]
fn momenta_become_velocities() {
    let dir = scratch("momenta");
    for own_masses in [false, true] {
        let mut ulm = Ulm::new(b"- of Ulm", "ASE-Trajectory");
        let n = ulm.array(&[8i64, 1].iter().flat_map(|z| z.to_le_bytes()).collect::<Vec<_>>());
        let p = ulm.array(&f64s(&[0.0, 0.0, 0.0, 0.96, 0.0, 0.0], false));
        // Deuterium: a mass of its own.
        let m = ulm.array(&f64s(&[16.0, 2.0], false));
        let v = ulm.array(&f64s(&[1.6, 0.0, 0.0, 0.0, 0.4, 0.0], false));
        let masses = if own_masses {
            format!(r#""masses.": {{"ndarray": [[2], "float64", {m}]}}, "#)
        } else {
            String::new()
        };
        ulm.item(&format!(
            r#"{{"version": 1, "pbc": [false, false, false], "numbers.": {{"ndarray": [[2], "int64", {n}]}}, {masses}"positions.": {{"ndarray": [[2, 3], "float64", {p}]}}, "momenta.": {{"ndarray": [[2, 3], "float64", {v}]}}, "cell": [0, 0, 0]}}"#
        ));
        // A frame without momenta, and one whose array has the wrong shape.
        ulm.item(&format!(
            r#"{{"positions.": {{"ndarray": [[2, 3], "float64", {p}]}}, "cell": [0, 0, 0]}}"#
        ));
        ulm.item(&format!(
            r#"{{"positions.": {{"ndarray": [[2, 3], "float64", {p}]}}, "momenta.": {{"ndarray": [[1, 3], "float64", {v}]}}, "cell": [0, 0, 0]}}"#
        ));
        let path = dir.join(format!("own-{own_masses}.traj"));
        ulm.save(&path);
        let trajectory = open(&path);
        let (frame, motion) = trajectory.frame_and_motion(0).unwrap();
        assert_eq!(frame, trajectory.frame(0).unwrap());
        let motion = motion.unwrap();
        assert_eq!(motion.unit, Some(VelocityUnit::Ase));
        let (o, h) = if own_masses { (16.0, 2.0) } else { (Element::O.mass(), Element::H.mass()) };
        assert!((motion.velocities[0] - DVec3::X * 1.6 / o).length() < 1e-15);
        assert!((motion.velocities[1] - DVec3::Y * 0.4 / h).length() < 1e-15);
        assert_eq!(motion.masses, own_masses.then(|| vec![16.0, 2.0]));
        assert_eq!(trajectory.frame_and_motion(1).unwrap().1, None);
        let error = trajectory.frame_and_motion(2).unwrap_err().to_string();
        assert!(error.contains("frame 3") && error.contains("momentum"), "{error}");
    }
    // 1 Å/fs is 1 / 0.0982 of ASE's units.
    assert!((VelocityUnit::Ase.angstrom_per_fs() - 0.098_226_947_884_640_63).abs() < 1e-18);
}

#[test]
fn other_files_are_refused_with_a_reason() {
    let dir = scratch("refused");
    let gpaw = dir.join("calc.traj");
    let mut ulm = Ulm::new(b"- of Ulm", "GPAW");
    ulm.item(r#"{"version": 4}"#);
    ulm.save(&gpaw);
    assert!(error_of(&gpaw).contains("\"GPAW\", not an ASE trajectory"), "{}", error_of(&gpaw));

    let pickle = dir.join("old.traj");
    std::fs::write(&pickle, b"PickleTrajectory\x80\x02}q\x00(U\x03pbc").unwrap();
    assert!(error_of(&pickle).contains("pickle"), "{}", error_of(&pickle));

    let empty = dir.join("empty.traj");
    Ulm::new(b"- of Ulm", "ASE-Trajectory").save(&empty);
    assert!(error_of(&empty).contains("no frames"), "{}", error_of(&empty));

    // A count that would overflow the table's size.
    let huge = dir.join("huge.traj");
    let mut ulm = Ulm::new(b"- of Ulm", "ASE-Trajectory");
    ulm.item(r#"{"version": 1}"#);
    ulm.save(&huge);
    let mut bytes = std::fs::read(&huge).unwrap();
    bytes[32..40].copy_from_slice(&(i64::MAX / 2).to_le_bytes());
    std::fs::write(&huge, &bytes).unwrap();
    assert!(error_of(&huge).contains("runs past the end"), "{}", error_of(&huge));

    let text = dir.join("notes.traj");
    std::fs::write(&text, "these are not frames\n".repeat(4)).unwrap();
    assert!(error_of(&text).contains("ULM header"), "{}", error_of(&text));

    // A frame whose offset points past the end: the frames before it are kept.
    let cut = dir.join("cut.traj");
    write(&cut, 5, false);
    let mut bytes = std::fs::read(&cut).unwrap();
    let table = int_at(&bytes, 40) as usize;
    let past = (bytes.len() + 100) as i64;
    bytes[table + 4 * 8..table + 5 * 8].copy_from_slice(&past.to_le_bytes());
    std::fs::write(&cut, &bytes).unwrap();
    let trajectory = open(&cut);
    assert_eq!(trajectory.frame_count(), 4);
    assert!(trajectory.stopped().unwrap().contains("frame 5"), "{:?}", trajectory.stopped());
}

#[test]
fn traj_files_are_recognized() {
    let name = |n: &str| TrajectoryFormat::from_path(Path::new(n));
    assert_eq!(name("relax.traj"), Some(TrajectoryFormat::Ase));
    assert_eq!(name("md.TRAJ.gz"), Some(TrajectoryFormat::Ase));
    let head = String::from_utf8_lossy(b"- of UlmASE-Trajectory  \x03\0\0\0\0\0\0\0\n\0");
    assert_eq!(TrajectoryFormat::sniff(&head), Some(TrajectoryFormat::Ase));
    assert_eq!(TrajectoryFormat::sniff("PickleTrajectory..."), Some(TrajectoryFormat::Ase));
}

#[test]
fn extended_xyz_frames_carry_their_energy() {
    let dir = scratch("xyz-energy");
    let path = dir.join("md.extxyz");
    let frame = |e: &str, x: f64| {
        format!(
            "2\nLattice=\"5 0 0 0 5 0 0 0 5\" Properties=species:S:1:pos:R:3 {e}pbc=\"T T T\"\nH {x} 0 0\nH 0.7 0 0\n"
        )
    };
    let text = [frame("energy=-3.25 ", 0.0), frame("", 0.1), frame("energy=-3.5 ", 0.2)].concat();
    std::fs::write(&path, text).unwrap();
    let trajectory = open(&path);
    assert_eq!(trajectory.frame_count(), 3);
    let energies: Vec<Option<f64>> = (0..3).map(|k| trajectory.frame(k).unwrap().energy).collect();
    assert_eq!(energies, [Some(-3.25), None, Some(-3.5)]);
}

/// Every frame of a real file against what ASE reads, written by
/// `python tools/ase_traj.py reference FILE.traj OUT.json`:
/// `MERGEN3D_ASE_TRAJ=FILE.traj MERGEN3D_ASE_REFERENCE=OUT.json cargo test
/// --release -p mergen3d-io --test ase_trajectory -- --ignored`.
#[test]
#[ignore = "needs a .traj file and ASE's reading of it"]
fn ase_reads_as_ase_does() {
    let (Ok(path), Ok(reference)) =
        (std::env::var("MERGEN3D_ASE_TRAJ"), std::env::var("MERGEN3D_ASE_REFERENCE"))
    else {
        panic!("set MERGEN3D_ASE_TRAJ and MERGEN3D_ASE_REFERENCE");
    };
    let reference: serde_json::Value =
        serde_json::from_slice(&std::fs::read(reference).unwrap()).unwrap();
    let started = std::time::Instant::now();
    let trajectory = open(Path::new(&path));
    let opened = started.elapsed();
    let frames = reference["frames"].as_array().unwrap();
    assert_eq!(trajectory.frame_count(), frames.len());
    let numbers: Vec<i64> =
        reference["numbers"].as_array().unwrap().iter().map(|z| z.as_i64().unwrap()).collect();
    let ours: Vec<i64> =
        trajectory.first.atoms.elements().iter().map(|e| i64::from(e.z())).collect();
    assert_eq!(ours, numbers);
    let pbc: Vec<bool> =
        reference["pbc"].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
    assert_eq!(trajectory.first.pbc.to_vec(), pbc);
    let reals = |v: &serde_json::Value| -> Vec<f64> {
        v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
    };
    let started = std::time::Instant::now();
    for (k, expected) in frames.iter().enumerate() {
        let frame = trajectory.frame(k).unwrap();
        let positions: Vec<f64> = frame.positions.iter().flat_map(|p| p.to_array()).collect();
        assert_eq!(positions, reals(&expected["positions"]), "frame {k}");
        let cell = reals(&expected["cell"]);
        let ours = frame
            .lattice
            .map_or(vec![0.0; 9], |l| l.vectors().iter().flat_map(|v| v.to_array()).collect());
        assert_eq!(ours, cell, "frame {k}");
        assert_eq!(frame.energy, expected["energy"].as_f64(), "frame {k}");
    }
    println!(
        "{} frames of {} atoms: opened and indexed in {:.1} ms, all frames read in {:.1} ms; \
         time step {:?} fs",
        frames.len(),
        numbers.len(),
        opened.as_secs_f64() * 1e3,
        started.elapsed().as_secs_f64() * 1e3,
        trajectory.time_step_fs
    );
}
