//! VASP's `OUTCAR`.

use glam::DVec3;
use mergen3d_core::Lattice;

use super::vasprun::{Tags, element};
use super::{Draft, Ending, Modes, Step, Task, after, number_after, numbers, vec3};
use crate::ReadError;
use crate::text::{Lines, real};

/// Tags taken from the list of settings, each the first on its line or
/// after a semicolon.
const TAGS: [&str; 24] = [
    "ENCUT",
    "EDIFF",
    "EDIFFG",
    "NSW",
    "IBRION",
    "ISIF",
    "POTIM",
    "TEBEG",
    "TEEND",
    "NELECT",
    "ISMEAR",
    "SIGMA",
    "ISPIN",
    "LNONCOLLINEAR",
    "LSORBIT",
    "NELM",
    "GGA",
    "METAGGA",
    "LHFCALC",
    "HFSCREEN",
    "AEXX",
    "LUSE_VDW",
    "IVDW",
    "LDAU",
];

/// What is gathered of the step being read.
#[derive(Default)]
struct Current {
    step: Step,
    lattice: Option<Lattice>,
    /// The ionic step's number, from `Iteration n( m)`.
    number: Option<u32>,
    has_energy: bool,
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut draft = Draft::default();
    let mut tags = Tags::default();
    let mut lines = Lines::new(text);
    let mut counts: Vec<usize> = Vec::new();
    let mut symbols: Vec<String> = Vec::new();
    let mut type_masses: Vec<f64> = Vec::new();
    let mut listed: Vec<String> = Vec::new();
    let mut current = Current::default();
    let (mut lattice, mut first_positions) = (None, None);
    let (mut met, mut modes) = (None, None);
    let mut finished = false;
    let mut ions = 0;
    // Settings end where the electronic iterations begin.
    let mut setup = true;

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim_start();
        if setup {
            if draft.version.is_none() && trimmed.starts_with("vasp.") {
                let version = trimmed["vasp.".len()..].split_whitespace().next().unwrap_or("");
                draft.version = Some(version.to_owned());
            } else if let Some(title) = after(trimmed, "TITEL  =") {
                tags.potentials.push(title.to_owned());
            } else if let Some(title) = trimmed.strip_prefix("POTCAR:") {
                listed.push(title.trim().to_owned());
            } else if let Some(shell) = trimmed.strip_prefix("VRHFIN") {
                let symbol = shell.trim_start_matches([' ', '=']);
                let end = symbol.find([':', ' ']).unwrap_or(symbol.len());
                symbols.push(symbol[..end].to_owned());
            } else if trimmed.starts_with("POMASS") && trimmed.contains("ZVAL") {
                type_masses.extend(number_after(trimmed, "POMASS"));
            } else if let Some(list) = trimmed.strip_prefix("ions per type =") {
                counts = ion_counts(list, ions);
            } else if trimmed.starts_with("k-points") && trimmed.contains("NKPTS") {
                tags.kpoints = number_after(trimmed, "NKPTS").map(|n| n as usize);
                if let Some(bands) = number_after(trimmed, "NBANDS") {
                    tags.insert("NBANDS", &bands.to_string());
                }
            } else if let Some(n) = number_after(trimmed, "NIONS") {
                ions = n as usize;
            } else if let Some(mesh) = trimmed.strip_prefix("generate k-points for:") {
                if let [a, b, c] = numbers(mesh)[..] {
                    tags.mesh = Some(([a, b, c].map(|n| n as u32), ""));
                }
            } else if trimmed.starts_with("LDA+U is selected") {
                tags.insert("LDAU", "T");
            } else if let Some(values) = after(trimmed, "LDAUU =") {
                tags.insert("LDAUU", values);
            } else {
                settings(trimmed, &mut tags);
            }
        }
        if trimmed.starts_with("direct lattice vectors") {
            let rows: Vec<DVec3> = (0..3)
                .filter_map(|_| lines.next_line())
                .filter_map(|l| vec3(&numbers(l)))
                .collect();
            if let [a, b, c] = rows[..] {
                let found = Lattice::new(a, b, c).ok();
                lattice = found.or(lattice);
                current.lattice = found;
            }
        } else if trimmed.starts_with("position of ions in cartesian coordinates") {
            let count: usize = counts.iter().sum();
            first_positions = vectors(&mut lines, count);
        } else if trimmed.contains("Iteration") && trimmed.starts_with("---") {
            setup = false;
            let rest = after(trimmed, "Iteration").unwrap_or("");
            let (ionic, electronic) = rest.split_once('(').unwrap_or((rest, ""));
            let ionic = ionic.trim().parse().ok();
            if current.number.is_some() && ionic != current.number {
                finish_step(&mut current, &mut draft, lattice);
            }
            current.number = ionic;
            let electronic: String =
                electronic.trim_start().chars().take_while(char::is_ascii_digit).collect();
            current.step.scf = electronic.parse().ok().or(current.step.scf);
        } else if trimmed.starts_with("number of electron") && trimmed.contains("magnetization") {
            let values = numbers(after(trimmed, "magnetization").unwrap_or(""));
            current.step.magnetization = match values[..] {
                [x, y, z] => Some(DVec3::new(x, y, z)),
                [z] => Some(DVec3::new(0.0, 0.0, z)),
                _ => None,
            };
        } else if trimmed.contains("aborting loop") {
            current.step.scf_converged = Some(trimmed.contains("EDIFF is reached"));
        } else if let Some(stress) = trimmed.strip_prefix("in kB") {
            // xx yy zz xy yz zx, the other way around.
            if let [xx, yy, zz, xy, yz, zx] = numbers(stress)[..] {
                current.step.stress = Some([xx, yy, zz, yz, zx, xy].map(|x| -0.1 * x));
            }
        } else if trimmed.starts_with("magnetization (") {
            let axis = trimmed.as_bytes().get("magnetization (".len()).copied();
            if let Some(values) = site_totals(&mut lines) {
                let moments = current.step.moments.get_or_insert_default();
                if axis == Some(b'x') {
                    *moments = vec![DVec3::ZERO; values.len()];
                }
                for (moment, value) in moments.iter_mut().zip(values) {
                    match axis {
                        Some(b'y') => moment.y = value,
                        Some(b'z') => moment.z = value,
                        _ => moment.x = value,
                    }
                }
            }
        } else if trimmed.starts_with("POSITION") && trimmed.contains("TOTAL-FORCE") {
            setup = false;
            // A step of learned forces has no iterations before it.
            if !current.step.positions.is_empty() {
                finish_step(&mut current, &mut draft, lattice);
            }
            lines.next_line();
            let mut positions = Vec::new();
            let mut forces = Some(Vec::new());
            while let Some(row) = lines.peek() {
                if row.trim_start().starts_with("---") {
                    break;
                }
                lines.next_line();
                let row = numbers(row);
                positions.extend(vec3(&row));
                match vec3(row.get(3..).unwrap_or(&[])) {
                    Some(force) => forces.as_mut().into_iter().for_each(|f| f.push(force)),
                    None => forces = None,
                }
            }
            current.step.positions = positions;
            current.step.forces = forces;
        } else if trimmed.starts_with("free  energy   TOTEN")
            || trimmed.starts_with("free  energy ML TOTEN")
        {
            if current.has_energy {
                finish_step(&mut current, &mut draft, lattice);
            }
            current.has_energy = true;
            current.step.free_energy = number_after(trimmed, "TOTEN");
            current.step.energy = current.step.free_energy;
        } else if trimmed.starts_with("energy  without entropy")
            || trimmed.starts_with("energy ML without entropy")
        {
            current.step.energy = number_after(trimmed, "energy(sigma->0)").or(current.step.energy);
        } else if let Some(at) = trimmed.find("(temperature").filter(|_| {
            trimmed.starts_with("kin. lattice")
                || trimmed.starts_with("% ion-electron")
                || trimmed.starts_with("kinetic")
        }) {
            current.step.temperature = number_after(&trimmed[at..], "(temperature");
        } else if trimmed.starts_with("reached required accuracy - stopping structural") {
            met = Some(true);
        } else if trimmed.starts_with("Eigenvectors and eigenvalues of the dynamical matrix") {
            modes = eigenvectors(&mut lines, counts.iter().sum());
        } else if trimmed.starts_with("General timing and accounting") {
            finished = true;
        }
    }
    finish_step(&mut current, &mut draft, lattice);
    draft.ending = if finished { Ending::Finished } else { Ending::CutShort };
    draft.task = tags.task();

    // Without the headers of the pseudopotentials, the list of their names:
    // each comes twice.
    if tags.potentials.len() < counts.len() && listed.len() >= counts.len() {
        listed.truncate(counts.len());
        tags.potentials = listed;
    }
    let mut masses = Vec::new();
    for (i, &count) in counts.iter().enumerate() {
        // The list of elements is the one of the pseudopotentials; VRHFIN
        // names the element, the title what it is called.
        let title = tags.potentials.get(i).and_then(|t| t.split_whitespace().nth(1));
        let found = title
            .and_then(element)
            .or_else(|| symbols.get(i).and_then(|s| element(s)))
            .ok_or_else(|| {
                ReadError::parse(format!("the element of atom type {} is not known", i + 1))
            })?;
        draft.elements.extend(std::iter::repeat_n(found, count));
        let mass = type_masses.get(i).copied().unwrap_or_else(|| found.mass());
        masses.extend(std::iter::repeat_n(mass, count));
    }
    if draft.steps.is_empty()
        && let Some(positions) = first_positions
    {
        draft.steps.push(Step { lattice, positions, ..Step::default() });
        draft
            .warnings
            .push("no step was finished; the structure is the one it started from".into());
    }
    tags.describe(&mut draft);
    draft.converged = match draft.task {
        Task::Relaxation => met.or(finished.then_some(false)),
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };
    draft.modes = modes.map(|(positions, frequencies, vectors)| Modes {
        positions,
        lattice,
        masses,
        frequencies,
        vectors,
    });
    Ok(draft)
}

/// Ends the step being read: it counts once it has its positions.
fn finish_step(current: &mut Current, draft: &mut Draft, lattice: Option<Lattice>) {
    let done = std::mem::take(current);
    if done.step.positions.is_empty() {
        // Energies printed before the next table belong to it.
        if done.number.is_none() {
            *current = done;
        }
        return;
    }
    let mut step = done.step;
    step.lattice = done.lattice.or(lattice);
    // One direction only: collinear spins, which are drawn along z.
    if let Some(moments) = &mut step.moments
        && !step.magnetization.is_some_and(|m| m.x != 0.0 || m.y != 0.0)
        && moments.iter().all(|m| m.y == 0.0 && m.z == 0.0)
    {
        moments.iter_mut().for_each(|m| *m = DVec3::new(0.0, 0.0, m.x));
    }
    draft.steps.push(step);
}

/// How many ions of each type there are, `ions` in all. The numbers are four
/// characters wide and run together from 1000 on.
fn ion_counts(list: &str, ions: usize) -> Vec<usize> {
    let apart: Vec<usize> = list.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    if ions == 0 || apart.iter().sum::<usize>() == ions {
        return apart;
    }
    let digits = list.trim_end().as_bytes();
    let fields: Vec<usize> = digits
        .rchunks(4)
        .filter_map(|f| std::str::from_utf8(f).ok()?.trim().parse().ok())
        .collect();
    if fields.iter().sum::<usize>() == ions { fields.into_iter().rev().collect() } else { apart }
}

/// The settings a line holds: `ISMEAR =    -5;   SIGMA  =   0.20  text`.
fn settings(line: &str, tags: &mut Tags) {
    for part in line.split(';') {
        let Some((name, value)) = part.split_once('=') else { continue };
        let name = name.trim();
        let value = value.split_whitespace().next().unwrap_or("");
        // The list says F for a functional it names further up.
        let known = name == "METAGGA" && value == "F" && tags.text(name).is_some();
        if TAGS.contains(&name) && !known {
            tags.insert(name, value);
        }
    }
}

/// `count` rows of three numbers.
fn vectors(lines: &mut Lines, count: usize) -> Option<Vec<DVec3>> {
    (0..count).map(|_| vec3(&numbers(lines.next_line()?))).collect()
}

/// The last column of a table of charges or moments per ion, whose heading
/// was the last line read.
fn site_totals(lines: &mut Lines) -> Option<Vec<f64>> {
    // A blank line, the columns' names and a rule.
    loop {
        let line = lines.next_line()?;
        if line.trim_start().starts_with("---") {
            break;
        }
    }
    let mut out = Vec::new();
    while let Some(line) = lines.peek() {
        let row = numbers(line);
        if line.trim_start().starts_with("---") || row.len() < 2 {
            break;
        }
        lines.next_line();
        out.extend(row.last().copied());
    }
    Some(out)
}

type Vibrations = (Vec<DVec3>, Vec<f64>, Vec<Vec<DVec3>>);

/// The modes after the heading of the dynamical matrix: each a line of its
/// frequency in several units, a heading, and position and vector of every
/// atom.
fn eigenvectors(lines: &mut Lines, atoms: usize) -> Option<Vibrations> {
    let (mut positions, mut frequencies, mut vectors) = (Vec::new(), Vec::new(), Vec::new());
    let count = 3 * atoms;
    while frequencies.len() < count {
        let line = lines.next_line()?;
        let Some(at) = line.find("THz") else {
            if line.trim_start().starts_with("Eigenvectors after") {
                break;
            }
            continue;
        };
        // `f  =` or, for an unstable mode, `f/i=`.
        let value = real(line[..at].rsplit(['=', ' ']).find(|w| !w.is_empty())?)?;
        frequencies.push(if line.contains("f/i") { -value } else { value });
        lines.next_line();
        let rows: Vec<Vec<f64>> =
            (0..atoms).map(|_| lines.next_line().map(numbers)).collect::<Option<_>>()?;
        if positions.is_empty() {
            positions = rows.iter().map(|r| vec3(r)).collect::<Option<_>>()?;
        }
        vectors.push(rows.iter().map(|r| vec3(r.get(3..).unwrap_or(&[]))).collect::<Option<_>>()?);
    }
    (!frequencies.is_empty()).then_some((positions, frequencies, vectors))
}
