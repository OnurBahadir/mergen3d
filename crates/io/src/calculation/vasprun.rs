//! VASP's `vasprun.xml`.

use std::collections::{HashMap, HashSet};

use glam::DVec3;
use mergen3d_core::{Element, Lattice};

use super::xml::{Event, Events, attribute};
use super::{Draft, EV_A3_TO_GPA, Ending, Modes, Step, Task, mesh_text, plain, small};
use crate::ReadError;
use crate::text::{logical, real};

/// √(eV/Å²/u) over 2π, in THz.
pub(super) const ROOT_TO_THZ: f64 = 15.633_302;
/// Boltzmann's constant in eV/K.
const BOLTZMANN: f64 = 8.617_333_262e-5;

/// VASP's settings by their names, as either of its files gives them.
#[derive(Default)]
pub(super) struct Tags {
    values: HashMap<String, String>,
    /// The names of the pseudopotentials: `PAW_PBE Li_sv 23Jan2001`.
    pub potentials: Vec<String>,
    /// The mesh, if it is one, and whether it is centered at Γ.
    pub mesh: Option<([u32; 3], &'static str)>,
    pub kpoints: Option<usize>,
}

impl Tags {
    /// Keeps the value of a tag; the last one given counts.
    pub fn insert(&mut self, name: &str, value: &str) {
        self.values.insert(name.to_owned(), value.trim().to_owned());
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        real(self.text(name)?.split_whitespace().next()?)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.text(name).and_then(logical).unwrap_or(false)
    }

    pub fn task(&self) -> Task {
        match self.number("IBRION").map_or(-1, |x| x as i64) {
            0 => Task::Dynamics,
            5..=8 => Task::Frequencies,
            _ if self.number("NSW").unwrap_or(0.0) > 0.0 => Task::Relaxation,
            _ => Task::SinglePoint,
        }
    }

    /// The exchange-correlation functional as far as the tags tell it.
    fn functional(&self) -> String {
        let gga = self.text("GGA").unwrap_or("--").to_ascii_uppercase();
        let named = match gga.as_str() {
            "PE" => "PBE",
            "PS" => "PBEsol",
            "91" => "PW91",
            "RP" => "RPBE",
            "RE" => "revPBE",
            "AM" => "AM05",
            "CA" | "PZ" => "LDA",
            "OR" => "optPBE",
            "BO" => "optB88",
            "MK" => "optB86b",
            "BF" => "BEEF",
            "--" | "" => match self.potentials.first().map(String::as_str) {
                Some(p) if p.contains("PBE") => "PBE",
                Some(p) if p.contains("GGA") => "PW91",
                Some(_) => "LDA",
                None => "",
            },
            other => other,
        };
        let meta = self.text("METAGGA").unwrap_or("--").to_ascii_uppercase();
        let mut text = if self.flag("LHFCALC") {
            let exact = self.number("AEXX").unwrap_or(0.25);
            let screening = self.number("HFSCREEN").unwrap_or(0.0);
            let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
            match named {
                "PBE" if near(exact, 0.25) && near(screening, 0.2) => "HSE06".to_owned(),
                "PBE" if near(exact, 0.25) && near(screening, 0.0) => "PBE0".to_owned(),
                "PBEsol" if near(exact, 0.25) && near(screening, 0.2) => "HSEsol".to_owned(),
                _ if near(exact, 1.0) && near(screening, 0.0) => "Hartree–Fock".to_owned(),
                _ => format!(
                    "hybrid of {named} (exact exchange {}, screening {} Å⁻¹)",
                    plain(exact),
                    plain(screening)
                ),
            }
        } else if matches!(meta.as_str(), "--" | "F" | "NONE" | "") {
            named.to_owned()
        } else {
            match meta.as_str() {
                "R2SCAN" | "R2SCA" => "r²SCAN".to_owned(),
                _ => meta,
            }
        };
        if self.flag("LUSE_VDW") {
            text.push_str(" + nonlocal vdW");
        }
        match self.number("IVDW").map_or(0, |x| x as i64) {
            1 | 10 => text.push_str(" + D2"),
            11 => text.push_str(" + D3"),
            12 => text.push_str(" + D3(BJ)"),
            13 => text.push_str(" + D4"),
            2 | 20 => text.push_str(" + TS"),
            21 => text.push_str(" + TS/HI"),
            202 => text.push_str(" + MBD"),
            0 => {}
            other => text.push_str(&format!(" + vdW (IVDW {other})")),
        }
        if self.flag("LDAU") {
            let u: Vec<String> = self
                .text("LDAUU")
                .unwrap_or("")
                .split_whitespace()
                .filter_map(real)
                .map(plain)
                .collect();
            text.push_str(" + U");
            if !u.is_empty() {
                text.push_str(&format!(" (U = {} eV)", u.join(", ")));
            }
        }
        text
    }

    /// The settings worth reading at a glance.
    pub fn describe(&self, draft: &mut Draft) {
        draft.set("Functional", self.functional());
        // ENMAX is the cutoff used, in the program's own list.
        if let Some(cutoff) = self.number("ENMAX").or(self.number("ENCUT")) {
            draft.set("Cutoff", format!("{} eV", plain(cutoff)));
        }
        match (self.mesh, self.kpoints) {
            (Some((mesh, note)), points) => draft.set("k-points", mesh_text(mesh, note, points)),
            (None, Some(points)) => draft.set("k-points", format!("{points} points")),
            (None, None) => {}
        }
        if let Some(smearing) = self.number("ISMEAR") {
            let name = match smearing as i64 {
                -5 => "tetrahedra with Blöchl's corrections".to_owned(),
                -4 => "tetrahedra".to_owned(),
                -1 => "Fermi".to_owned(),
                0 => "Gaussian".to_owned(),
                n if n > 0 => format!("Methfessel–Paxton, order {n}"),
                n => format!("ISMEAR {n}"),
            };
            let sigma = self.number("SIGMA").filter(|_| smearing > -4.0);
            draft.set(
                "Smearing",
                match sigma {
                    Some(sigma) => format!("{name}, {} eV", plain(sigma)),
                    None => name,
                },
            );
        }
        let spin = if self.flag("LSORBIT") {
            "noncollinear, with spin–orbit coupling"
        } else if self.flag("LNONCOLLINEAR") {
            "noncollinear"
        } else if self.number("ISPIN") == Some(2.0) {
            "polarized"
        } else {
            "not polarized"
        };
        draft.set("Spin", spin);
        if let Some(x) = self.number("EDIFF") {
            draft.set("Electronic criterion", format!("ΔE < {} eV", small(x)));
        }
        let task = self.task();
        if task == Task::Relaxation {
            let what = match self.number("ISIF").map_or(2, |x| x as i64) {
                0..=2 => "atoms",
                3 => "atoms and cell",
                4 => "atoms and cell shape",
                5 => "cell shape",
                6 => "cell",
                7 => "cell volume",
                8 => "atoms and cell volume",
                _ => "",
            };
            draft.set("Relaxed", what);
            if let Some(x) = self.number("EDIFFG").filter(|x| *x != 0.0) {
                draft.set(
                    "Relaxation criterion",
                    if x < 0.0 {
                        format!("forces < {} eV/Å", small(-x))
                    } else {
                        format!("ΔE < {} eV", small(x))
                    },
                );
            }
        }
        if task == Task::Dynamics {
            if let Some(dt) = self.number("POTIM") {
                draft.set("Time step", format!("{} fs", plain(dt)));
                draft.time_step_fs = Some(dt).filter(|dt| *dt > 0.0);
            }
            if let Some(start) = self.number("TEBEG") {
                let end = self.number("TEEND").filter(|t| *t >= 0.0 && *t != start);
                draft.set(
                    "Temperature set",
                    match end {
                        Some(end) => format!("{} → {} K", plain(start), plain(end)),
                        None => format!("{} K", plain(start)),
                    },
                );
            }
        }
        if let Some(n) = self.number("NELECT") {
            draft.set("Electrons", plain(n));
        }
        if let Some(n) = self.number("NBANDS") {
            draft.set("Bands", plain(n));
        }
        // `PAW_PBE Li_sv 23Jan2001` → `Li_sv`.
        let names: Vec<&str> = self
            .potentials
            .iter()
            .map(|p| {
                let mut words = p.split_whitespace();
                let first = words.next().unwrap_or("");
                words.next().unwrap_or(first)
            })
            .collect();
        draft.set("Pseudopotentials", names.join(", "));
    }
}

/// The element of a VASP symbol, which older versions cut: `r ` is Zr.
pub(super) fn element(symbol: &str) -> Option<Element> {
    let symbol = symbol.trim();
    match symbol {
        "r" => Element::from_symbol("Zr"),
        "X" => Element::from_symbol("Xe"),
        _ => Element::from_symbol(symbol)
            .or_else(|| Element::from_symbol(symbol.split(['_', '.']).next().unwrap_or(""))),
    }
}

/// The vectors of a `<varray>` whose start was the last event; `None` if
/// one is not three numbers.
fn vectors(events: &mut Events) -> Option<Vec<DVec3>> {
    rows(events)?
        .into_iter()
        .map(|r| (r.len() == 3).then(|| DVec3::new(r[0], r[1], r[2])))
        .collect()
}

/// The rows of numbers of a `<varray>` whose start was the last event.
fn rows(events: &mut Events) -> Option<Vec<Vec<f64>>> {
    let mut out = Vec::new();
    let mut good = true;
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "v", .. } => {
                let row: Option<Vec<f64>> = events.text().split_whitespace().map(real).collect();
                match row {
                    Some(row) => out.push(row),
                    None => good = false,
                }
            }
            Event::End("varray") => return good.then_some(out),
            _ => {}
        }
    }
    // The file ends within the array.
    None
}

/// The rows of `<rc><c>…</c></rc>` in an `<array>` whose start was the last
/// event.
fn cells<'a>(events: &mut Events<'a>) -> Vec<Vec<&'a str>> {
    let mut out: Vec<Vec<&str>> = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "rc", .. } => out.push(Vec::new()),
            Event::Start { name: "c", .. } => {
                let text = events.text().trim();
                if let Some(row) = out.last_mut() {
                    row.push(text);
                }
            }
            Event::End("array") => break,
            _ => {}
        }
    }
    out
}

/// The cell and positions of a `<structure>` whose start was the last
/// event, and its selective-dynamics flags.
struct Placed {
    lattice: Option<Lattice>,
    positions: Option<Vec<DVec3>>,
    free: Option<Vec<[bool; 3]>>,
}

fn structure(events: &mut Events) -> Placed {
    let mut lattice = None;
    let mut fractional = None;
    let mut free = None;
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "varray", attributes } => match attribute(attributes, "name") {
                Some("basis") => {
                    lattice = vectors(events)
                        .filter(|v| v.len() == 3)
                        .and_then(|v| Lattice::new(v[0], v[1], v[2]).ok());
                }
                Some("positions") => fractional = vectors(events),
                Some("selective") => free = Some(flags(events)),
                _ => events.pass("varray"),
            },
            Event::End("structure") => break,
            _ => {}
        }
    }
    let positions = lattice
        .zip(fractional)
        .map(|(l, f): (Lattice, Vec<DVec3>)| f.iter().map(|&f| l.to_cartesian(f)).collect());
    Placed { lattice, positions, free }
}

fn flags(events: &mut Events) -> Vec<[bool; 3]> {
    let mut out = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "v", .. } => {
                let mut row = [true; 3];
                for (flag, word) in row.iter_mut().zip(events.text().split_whitespace()) {
                    *flag = logical(word).unwrap_or(true);
                }
                out.push(row);
            }
            Event::End("varray") => break,
            _ => {}
        }
    }
    out
}

/// The energies of an `<energy>` whose start was the last event.
#[derive(Clone, Copy, Default)]
struct Energies {
    free: Option<f64>,
    zero: Option<f64>,
    kinetic: Option<f64>,
}

fn energies(events: &mut Events) -> Energies {
    let mut out = Energies::default();
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "i", attributes } => {
                let value = real(events.text().trim());
                match attribute(attributes, "name") {
                    Some("e_fr_energy") => out.free = value,
                    Some("e_0_energy") => out.zero = value,
                    Some("kinetic") => out.kinetic = value,
                    _ => {}
                }
            }
            Event::End("energy") => break,
            _ => {}
        }
    }
    out
}

/// Frequencies in THz of `eigenvalues`, negative where the mode is
/// unstable, given the unit the file names.
fn frequencies(eigenvalues: &[f64], unit: &str) -> Vec<f64> {
    let scale = if unit.contains("THz") { 1.0 } else { ROOT_TO_THZ };
    // Stable modes have negative eigenvalues.
    eigenvalues.iter().map(|&x| -x.signum() * x.abs().sqrt() * scale).collect()
}

/// The modes of a `<dynmat>` whose start was the last event: frequencies
/// and mass-weighted vectors.
fn dynmat(events: &mut Events) -> Option<(Vec<f64>, Vec<Vec<DVec3>>)> {
    let (mut eigenvalues, mut vectors, mut unit) = (Vec::new(), Vec::new(), "");
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "i", attributes }
                if attribute(attributes, "name") == Some("unit") =>
            {
                unit = events.text().trim();
            }
            Event::Start { name: "v", attributes }
                if attribute(attributes, "name") == Some("eigenvalues") =>
            {
                eigenvalues = events.text().split_whitespace().map(real).collect::<Option<_>>()?;
            }
            Event::Start { name: "varray", attributes } => match attribute(attributes, "name") {
                Some("eigenvectors") => {
                    vectors = rows(events)?
                        .iter()
                        .map(|row| {
                            row.as_chunks::<3>().0.iter().map(|&c| DVec3::from_array(c)).collect()
                        })
                        .collect();
                }
                _ => events.pass("varray"),
            },
            Event::End("dynmat") => break,
            _ => {}
        }
    }
    (!eigenvalues.is_empty()).then(|| (frequencies(&eigenvalues, unit), vectors))
}

/// What one `<calculation>` holds.
#[derive(Default)]
struct Ionic {
    step: Step,
    /// The ions' kinetic energy in eV.
    kinetic: Option<f64>,
    modes: Option<(Vec<f64>, Vec<Vec<DVec3>>)>,
}

/// Reads a `<calculation>` whose start was the last event. A run of
/// learned forces has steps without electronic iterations.
fn calculation(events: &mut Events) -> Ionic {
    let mut out = Ionic::default();
    let mut scf = 0;
    let (mut last, mut total) = (Energies::default(), Energies::default());
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "scstep", .. } => {
                scf += 1;
                while let Some(event) = events.next() {
                    match event {
                        Event::Start { name: "energy", .. } => last = energies(events),
                        Event::Start { name, .. } => events.pass(name),
                        Event::End("scstep") => break,
                        _ => {}
                    }
                }
            }
            Event::Start { name: "structure", .. } => {
                let placed = structure(events);
                out.step.lattice = placed.lattice;
                out.step.positions = placed.positions.unwrap_or_default();
            }
            Event::Start { name: "varray", attributes } => match attribute(attributes, "name") {
                Some("forces") => out.step.forces = vectors(events),
                Some("stress") => {
                    // In kB, the other way around.
                    let rows = vectors(events).filter(|v| v.len() == 3);
                    out.step.stress = rows.map(|s| {
                        [s[0].x, s[1].y, s[2].z, s[1].z, s[0].z, s[0].y].map(|x| -0.1 * x)
                    });
                }
                _ => events.pass("varray"),
            },
            Event::Start { name: "energy", .. } => total = energies(events),
            Event::Start { name: "dynmat", .. } => out.modes = dynmat(events).or(out.modes),
            Event::Start { name, .. } => events.pass(name),
            Event::End("calculation") => break,
            _ => {}
        }
    }
    out.step.scf = (scf > 0).then_some(scf);
    out.kinetic = total.kinetic;
    out.step.free_energy = total.free.or(last.free);
    // Some versions write 0 for the step's energy without smearing: the
    // last iteration's difference from its free energy is taken instead,
    // which also keeps what is added after it (dispersion).
    out.step.energy = match (total.free, last.zero.zip(last.free)) {
        (Some(free), Some((zero, last_free))) => Some(free + (zero - last_free)),
        (_, Some((zero, _))) => Some(zero),
        (free, None) => total.zero.filter(|e| *e != 0.0).or(free),
    };
    out
}

/// The `<kpoints>` whose start was the last event.
fn kpoints(events: &mut Events, tags: &mut Tags) {
    let mut note = "";
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "generation", attributes } => {
                note = match attribute(attributes, "param").unwrap_or("").get(..1) {
                    Some("G" | "g") => "Γ-centered",
                    Some("M" | "m") => "Monkhorst–Pack",
                    _ => "",
                };
            }
            Event::Start { name: "v", attributes }
                if attribute(attributes, "name") == Some("divisions") =>
            {
                let n: Vec<u32> =
                    events.text().split_whitespace().filter_map(|n| n.parse().ok()).collect();
                if let [a, b, c] = n[..] {
                    tags.mesh = Some(([a, b, c], note));
                }
            }
            Event::Start { name: "varray", attributes } => {
                if attribute(attributes, "name") == Some("kpointlist") {
                    tags.kpoints = rows(events).map(|r| r.len());
                } else {
                    events.pass("varray");
                }
            }
            Event::End("kpoints") => break,
            _ => {}
        }
    }
}

/// The values of `<incar>` or `<parameters>` whose start was the last event.
fn settings(events: &mut Events, element: &str, tags: &mut Tags) {
    // VASP 5.2 lists some names twice, later with what its GW part would
    // take (`NELM` 1): the first is the run's.
    let mut listed = HashSet::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "i" | "v", attributes } => {
                let value = events.text();
                let Some(tag) = attribute(attributes, "name") else { continue };
                // What the user wrote says more than the program's own
                // list, which cuts names and leaves METAGGA out.
                let known = element == "parameters"
                    && matches!(tag, "METAGGA" | "GGA" | "LDAUU")
                    && tags.text(tag).is_some();
                if listed.insert(tag) && !known {
                    tags.insert(tag, value);
                }
            }
            Event::End(end) if end == element => break,
            _ => {}
        }
    }
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut draft = Draft { flags_along_cell: true, ..Draft::default() };
    let mut tags = Tags::default();
    let mut events = Events::new(text);
    let mut masses = Vec::new();
    let mut initial: Option<Placed> = None;
    let mut modes = None;
    let mut kinetic = Vec::new();
    while let Some(event) = events.next() {
        match event {
            Event::Start { name: "i", attributes }
                if draft.version.is_none() && attribute(attributes, "name") == Some("version") =>
            {
                draft.version = events.text().split_whitespace().next().map(str::to_owned);
            }
            Event::Start { name: name @ ("incar" | "parameters"), .. } => {
                settings(&mut events, name, &mut tags);
            }
            Event::Start { name: "kpoints", .. } => kpoints(&mut events, &mut tags),
            Event::Start { name: "array", attributes } => match attribute(attributes, "name") {
                Some("atoms") => {
                    for row in cells(&mut events) {
                        let symbol = row.first().copied().unwrap_or("");
                        draft.elements.push(element(symbol).ok_or_else(|| {
                            ReadError::parse(format!("{symbol:?} is not an element"))
                        })?);
                    }
                }
                Some("atomtypes") => {
                    for row in cells(&mut events) {
                        let count = row.first().and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
                        let mass = row.get(2).copied().and_then(real).unwrap_or(0.0);
                        let left = draft.elements.len().saturating_sub(masses.len());
                        masses.extend(std::iter::repeat_n(mass, count.min(left)));
                        if let Some(potential) = row.get(4) {
                            tags.potentials.push((*potential).to_owned());
                        }
                    }
                }
                _ => events.pass("array"),
            },
            Event::Start { name: "structure", attributes } => {
                let placed = structure(&mut events);
                if attribute(attributes, "name") == Some("initialpos") {
                    draft.free.clone_from(&placed.free);
                    initial = Some(placed);
                }
            }
            Event::Start { name: "calculation", .. } => {
                let ionic = calculation(&mut events);
                // One cut off before its structure says nothing.
                if !ionic.step.positions.is_empty() {
                    draft.steps.push(ionic.step);
                    kinetic.push(ionic.kinetic);
                    modes = ionic.modes.or(modes);
                }
            }
            Event::End("modeling") => draft.ending = Ending::Finished,
            _ => {}
        }
    }
    draft.task = tags.task();
    if draft.steps.is_empty()
        && let Some(Placed { lattice, positions: Some(positions), .. }) = initial
    {
        draft.steps.push(Step { lattice, positions, ..Step::default() });
        draft
            .warnings
            .push("no step was finished; the structure is the one it started from".into());
    }
    let most = tags.number("NELM").unwrap_or(60.0);
    for step in &mut draft.steps {
        step.scf_converged = step.scf.map(|n| f64::from(n) < most);
    }
    // Degrees of freedom as VASP counts them: without the motion of the
    // whole, or without the fixed ones.
    let fixed = draft.free.iter().flatten().flatten().filter(|may| !**may).count();
    let freedoms = (3 * draft.elements.len()).saturating_sub(if fixed > 0 { fixed } else { 3 });
    for (step, kinetic) in draft.steps.iter_mut().zip(kinetic) {
        step.temperature = kinetic
            .filter(|_| draft.task == Task::Dynamics && freedoms > 0)
            .map(|k| 2.0 * k / (freedoms as f64 * BOLTZMANN));
    }
    // With an outside pressure the file's energies are enthalpies; the
    // OUTCAR's are not.
    if let Some(pressure) = tags.number("PSTRESS").filter(|p| *p != 0.0) {
        for step in &mut draft.steps {
            let volume = step.lattice.map_or(0.0, |l| l.volume());
            let work = 0.1 * pressure * volume / EV_A3_TO_GPA;
            step.energy = step.energy.map(|e| e - work);
            step.free_energy = step.free_energy.map(|e| e - work);
        }
        draft.set("Outside pressure", format!("{} GPa", plain(0.1 * pressure)));
    }
    tags.describe(&mut draft);
    draft.converged = match draft.task {
        // The file does not say it: VASP stops before NSW steps only once
        // the criterion is met.
        Task::Relaxation => (draft.ending == Ending::Finished)
            .then(|| (draft.steps.len() as f64) < tags.number("NSW").unwrap_or(0.0)),
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };
    if let Some((frequencies, vectors)) = modes
        && let Some(step) = draft.steps.first()
    {
        draft.modes = Some(Modes {
            positions: step.positions.clone(),
            lattice: step.lattice,
            masses,
            frequencies,
            vectors,
        });
    }
    Ok(draft)
}
