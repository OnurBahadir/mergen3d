//! The output of Quantum ESPRESSO's `pw.x`.

use glam::DVec3;
use mergen3d_core::{Element, Lattice};

use super::{
    BOHR, Draft, EV_A3_TO_GPA, Ending, RYDBERG, Step, Task, after, number_after, numbers, plain,
    small, vec3,
};
use crate::ReadError;
use crate::text::Lines;

/// Ry/bohr in eV/Å.
const FORCE: f64 = RYDBERG / BOHR;
/// Ry/bohr³ in GPa.
const STRESS: f64 = RYDBERG / (BOHR * BOHR * BOHR) * EV_A3_TO_GPA;

/// Where the atoms of the next energy are.
#[derive(Clone, Default)]
struct Geometry {
    lattice: Option<Lattice>,
    positions: Vec<DVec3>,
}

#[derive(Default)]
struct Reader {
    draft: Draft,
    /// The length unit of the run, in Å.
    alat: f64,
    at: Geometry,
    /// The step whose energy has been read, if it is not done yet.
    current: Option<Step>,
    magnetization: Option<DVec3>,
    moments: Vec<DVec3>,
    scf: Option<u32>,
    scf_converged: Option<bool>,
}

impl Reader {
    /// Ends the step being read.
    fn push(&mut self) {
        if let Some(mut step) = self.current.take() {
            step.magnetization = self.magnetization.take();
            step.moments = Some(std::mem::take(&mut self.moments)).filter(|m| !m.is_empty());
            step.scf = self.scf.take();
            step.scf_converged = self.scf_converged.take();
            self.draft.steps.push(step);
        }
    }

    /// Atoms of a list: the names are those of the species.
    fn atoms(&mut self, labels: Vec<String>, positions: Vec<DVec3>) -> Result<(), ReadError> {
        if self.draft.labels.is_empty() {
            for label in &labels {
                let element = Element::from_label(label).ok_or_else(|| {
                    ReadError::parse(format!("the element of species {label:?} is not known"))
                })?;
                self.draft.elements.push(element);
            }
            self.draft.labels = labels;
        }
        self.at.positions = positions;
        Ok(())
    }
}

/// The unit after a card's name, `(angstrom)` or `{ angstrom }`, and the
/// number with it, if any: `(alat= 10.2)`.
fn unit(line: &str) -> (String, Option<f64>) {
    let rest = line.trim_start().trim_start_matches(|c: char| c.is_ascii_uppercase() || c == '_');
    let rest = rest.trim_matches(|c: char| c.is_whitespace() || "(){}=".contains(c));
    let end = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
    (rest[..end].to_ascii_lowercase(), numbers(&rest[end..].replace('=', " ")).first().copied())
}

/// Functionals by the four names `pw.x` gives their parts.
fn functional(text: &str) -> String {
    let words: Vec<&str> = text.split('(').next().unwrap_or("").split_whitespace().collect();
    let name = match words[..] {
        ["SLA", "PW", "PBE" | "PBX", "PBE" | "PBC"] => "PBE",
        ["SLA", "PW", "PSX", "PSC"] | ["PBESOL"] => "PBEsol",
        ["SLA", "PZ", "NOGX", "NOGC"] | ["PZ"] => "LDA (PZ)",
        ["SLA", "PW", "NOGX", "NOGC"] => "LDA (PW)",
        ["SLA", "PW", "GGX", "GGC"] => "PW91",
        ["SLA", "LYP", "B88", "BLYP"] => "BLYP",
        ["SLA", "PW", "RPB", "PBC"] => "RPBE",
        ["SLA", "PW", "REVX", "PBC"] => "revPBE",
        _ => return words.join(" "),
    };
    name.to_owned()
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut r = Reader::default();
    let mut lines = Lines::new(text);
    let mut spin = "not polarized";
    let (mut hubbard, mut dispersion, mut relaxing, mut met) = (false, "", false, None);
    let (mut finished, mut failed) = (false, None);
    let mut pseudopotentials: Vec<String> = Vec::new();
    // What the header says, in the order it is shown in.
    let mut said: Vec<(&'static str, String)> = Vec::new();

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim_start();
        let header = r.draft.steps.is_empty() && r.current.is_none();
        if let Some(rest) = trimmed.strip_prefix("Program PWSCF") {
            let version = rest.split_whitespace().next().unwrap_or("");
            r.draft.version.get_or_insert(version.trim_start_matches("v.").to_owned());
        } else if let Some(x) = trimmed.strip_prefix("celldm(1)=") {
            r.alat = numbers(x).first().map_or(r.alat, |a| a * BOHR);
        } else if trimmed.starts_with("lattice parameter (alat)") {
            r.alat = number_after(trimmed, "=").map_or(r.alat, |a| a * BOHR);
        } else if trimmed.starts_with("crystal axes:") {
            let rows: Vec<DVec3> = (0..3)
                .filter_map(|_| vec3(&numbers(after(lines.next_line()?, "= (")?)))
                .map(|v| v * r.alat)
                .collect();
            if let [a, b, c] = rows[..] {
                // A new header: the last run over the relaxed cell.
                r.push();
                r.at.lattice = Lattice::new(a, b, c).ok();
            }
        } else if trimmed.starts_with("site n.") && trimmed.contains("(alat units)") {
            let (mut labels, mut positions) = (Vec::new(), Vec::new());
            while let Some((head, place)) = lines.peek().and_then(|l| l.split_once("tau(")) {
                lines.next_line();
                labels.push(head.split_whitespace().nth(1).unwrap_or("").to_owned());
                let at = after(place, "= (").and_then(|p| vec3(&numbers(p)));
                positions.extend(at.map(|p| p * r.alat));
            }
            r.push();
            r.atoms(labels, positions)?;
        } else if trimmed.starts_with("CELL_PARAMETERS") {
            let (unit, number) = unit(trimmed);
            let scale = match unit.as_str() {
                "alat" => number.map_or(r.alat, |a| a * BOHR),
                "bohr" => BOHR,
                _ => 1.0,
            };
            let rows: Vec<DVec3> =
                (0..3).filter_map(|_| vec3(&numbers(lines.next_line()?))).collect();
            if let [a, b, c] = rows[..] {
                r.push();
                r.at.lattice = Lattice::new(a * scale, b * scale, c * scale).ok();
            }
        } else if trimmed.starts_with("ATOMIC_POSITIONS") {
            let (unit, number) = unit(trimmed);
            let (mut labels, mut positions, mut free) = (Vec::new(), Vec::new(), Vec::new());
            while let Some(row) = lines.peek() {
                let mut words = row.split_whitespace();
                let label = words.next().unwrap_or("");
                let values = numbers(row.trim_start().strip_prefix(label).unwrap_or(""));
                let Some(at) = vec3(&values).filter(|_| Element::from_label(label).is_some())
                else {
                    break;
                };
                lines.next_line();
                labels.push(label.to_owned());
                positions.push(at);
                free.push(match values.get(3..6) {
                    Some(f) => [f[0] != 0.0, f[1] != 0.0, f[2] != 0.0],
                    None => [true; 3],
                });
            }
            r.push();
            let lattice = r.at.lattice;
            let scale = match unit.as_str() {
                "alat" => number.map_or(r.alat, |a| a * BOHR),
                "bohr" => BOHR,
                _ => 1.0,
            };
            for p in &mut positions {
                *p = match lattice.filter(|_| unit == "crystal") {
                    Some(lattice) => lattice.to_cartesian(*p),
                    None => *p * scale,
                };
            }
            r.draft.free.get_or_insert(free);
            r.atoms(labels, positions)?;
        } else if trimmed.starts_with("Self-consistent Calculation") {
            r.push();
            r.moments.clear();
            r.magnetization = None;
        } else if let Some(rest) = trimmed.strip_prefix('!') {
            if let Some(energy) = number_after(rest, "=").filter(|_| rest.contains("total energy"))
            {
                let energy = Some(energy * RYDBERG);
                match &mut r.current {
                    // Printed again for the same atoms (hybrids).
                    Some(step) => step.energy = energy,
                    None => {
                        r.current = Some(Step {
                            positions: r.at.positions.clone(),
                            lattice: r.at.lattice,
                            energy,
                            ..Step::default()
                        });
                    }
                }
            }
        } else if trimmed.starts_with("total magnetization") {
            let values =
                numbers(after(trimmed, "=").unwrap_or("").split("Bohr").next().unwrap_or(""));
            r.magnetization = match values[..] {
                [x, y, z] => Some(DVec3::new(x, y, z)),
                [z] => Some(DVec3::new(0.0, 0.0, z)),
                _ => None,
            };
        } else if trimmed.starts_with("Magnetic moment per site") {
            r.moments.clear();
            while let Some(row) = lines.peek().filter(|l| l.trim_start().starts_with("atom")) {
                lines.next_line();
                let moment = number_after(row, "magn").unwrap_or(0.0);
                r.moments.push(DVec3::new(0.0, 0.0, moment));
            }
        } else if trimmed.starts_with("atom number") && trimmed.contains("relative position") {
            if number_after(trimmed, "atom number") == Some(1.0) {
                r.moments.clear();
            }
        } else if let Some(moment) = trimmed.strip_prefix("magnetization :") {
            r.moments.extend(vec3(&numbers(moment)));
        } else if trimmed.starts_with("convergence has been achieved in") {
            r.scf = number_after(trimmed, "achieved in").map(|n| n as u32);
            r.scf_converged = Some(true);
        } else if trimmed.starts_with("convergence NOT achieved") {
            r.scf = number_after(trimmed, "after").map(|n| n as u32);
            r.scf_converged = Some(false);
        } else if trimmed.starts_with("Forces acting on atoms") {
            let unit = if trimmed.contains("Ry/au") { FORCE } else { 1.0 };
            let mut forces = Vec::new();
            while let Some(row) = lines.peek() {
                match after(row, "force =").and_then(|f| vec3(&numbers(f))) {
                    Some(force) => forces.push(force * unit),
                    None if row.trim().is_empty() && forces.is_empty() => {}
                    None => break,
                }
                lines.next_line();
            }
            if let Some(step) = &mut r.current {
                step.forces = Some(forces);
            }
        } else if trimmed.starts_with("total")
            && trimmed.contains("stress")
            && trimmed.contains("P=")
        {
            let rows: Vec<Vec<f64>> =
                (0..3).filter_map(|_| lines.next_line()).map(numbers).collect();
            if let (Some(step), [x, y, z]) = (&mut r.current, &rows[..])
                && [x, y, z].iter().all(|row| row.len() >= 3)
            {
                // Positive where the cell wants to grow.
                step.stress = Some([x[0], y[1], z[2], y[2], x[2], x[1]].map(|s| -s * STRESS));
            }
        } else if trimmed.starts_with("temperature") && trimmed.contains('=') {
            // After the next positions, but of the step before them.
            let temperature = number_after(trimmed, "=");
            match (&mut r.current, r.draft.steps.last_mut()) {
                (Some(step), _) | (None, Some(step)) => step.temperature = temperature,
                _ => {}
            }
        } else if trimmed.starts_with("Time step") && trimmed.contains("femto-seconds") {
            r.draft.time_step_fs = numbers(after(trimmed, "a.u.,").unwrap_or("")).first().copied();
            r.draft.task = Task::Dynamics;
        } else if trimmed.starts_with("nstep") {
            relaxing = true;
        } else if trimmed.starts_with("bfgs converged in")
            || trimmed.starts_with("Damped dynamics: convergence achieved")
        {
            met = Some(true);
        } else if trimmed.starts_with("The maximum number of steps has been reached")
            || trimmed.starts_with("bfgs failed")
        {
            met = Some(false);
        } else if trimmed.starts_with("JOB DONE") {
            finished = true;
        } else if trimmed.starts_with("Error in routine") {
            let why = lines.next_line().unwrap_or("").trim();
            failed = Some(format!("{}: {why}", trimmed.trim_end().trim_end_matches(':')));
        } else if header {
            let value = || after(trimmed, "=").unwrap_or("").to_owned();
            if trimmed.starts_with("Exchange-correlation") {
                said.push(("Functional", functional(&value())));
            } else if trimmed.starts_with("kinetic-energy cutoff") {
                let ry = number_after(trimmed, "=").unwrap_or(0.0);
                said.push(("Cutoff", format!("{} Ry ({:.0} eV)", plain(ry), ry * RYDBERG)));
            } else if trimmed.starts_with("charge density cutoff") {
                let ry = number_after(trimmed, "=").unwrap_or(0.0);
                said.push(("Density cutoff", format!("{} Ry", plain(ry))));
            } else if trimmed.starts_with("scf convergence threshold") {
                let ry = number_after(trimmed, "=").unwrap_or(0.0);
                said.push(("Electronic criterion", format!("ΔE < {} Ry", small(ry))));
            } else if trimmed.starts_with("number of k points=") {
                let n = number_after(trimmed, "=").unwrap_or(0.0);
                said.push(("k-points", format!("{n} point{}", if n == 1.0 { "" } else { "s" })));
                // `126  Marzari-Vanderbilt smearing, width (Ry)=  0.0200`
                if let (Some(at), Some(width)) =
                    (trimmed.find("smearing"), number_after(trimmed, "width (Ry)"))
                {
                    let name = trimmed["number of k points=".len()..at]
                        .trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ')
                        .trim();
                    let text = format!("{name}, {} Ry", plain(width));
                    said.push(("Smearing", text.replace('-', "–")));
                } else if trimmed.contains("tetrahedron") {
                    said.push(("Smearing", "tetrahedra".to_owned()));
                }
            } else if trimmed.starts_with("number of electrons") {
                said.push(("Electrons", plain(number_after(trimmed, "=").unwrap_or(0.0))));
            } else if trimmed.starts_with("number of Kohn-Sham states") {
                said.push(("Bands", plain(number_after(trimmed, "=").unwrap_or(0.0))));
            } else if trimmed.starts_with("Starting magnetic structure") {
                spin = "polarized";
            } else if trimmed.starts_with("Noncollinear calculation") {
                spin = if trimmed.contains("without") {
                    "noncollinear"
                } else {
                    "noncollinear, with spin–orbit coupling"
                };
            } else if trimmed.starts_with("Non magnetic calculation with spin-orbit") {
                spin = "not polarized, with spin–orbit coupling";
            } else if trimmed.contains("LDA+U calculation")
                || trimmed.contains("DFT+U")
                || trimmed.contains("Hubbard projectors")
            {
                hubbard = true;
            } else if trimmed.starts_with("DFT-D3 Dispersion") {
                dispersion = " + D3";
            } else if trimmed.starts_with("Atomic parameters") && trimmed.contains("vdw") {
                dispersion = " + D2";
            } else if trimmed.starts_with("PseudoPot. #") {
                let next = lines.peek().unwrap_or("").trim();
                let name = next.rsplit(['/', '\\']).next().unwrap_or("").to_owned();
                if name.contains('.') && !pseudopotentials.contains(&name) {
                    pseudopotentials.push(name);
                }
            }
        }
    }
    r.push();
    if r.draft.steps.is_empty() && !r.at.positions.is_empty() {
        r.draft.steps.push(Step {
            positions: std::mem::take(&mut r.at.positions),
            lattice: r.at.lattice,
            ..Step::default()
        });
        let note = "no step was finished; the structure is the one it started from";
        r.draft.warnings.push(note.into());
    }

    let mut draft = r.draft;
    if draft.task != Task::Dynamics && (relaxing || met.is_some()) {
        draft.task = Task::Relaxation;
    }
    draft.ending = match failed {
        Some(why) => Ending::Failed(why),
        None if finished => Ending::Finished,
        None => Ending::CutShort,
    };
    draft.converged = match draft.task {
        Task::Relaxation => met.or(finished.then_some(false)),
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };
    // Named twice where the program checks its input first.
    let once = |name: &str| said.iter().rev().find(|(n, _)| *n == name).map(|(_, v)| v.clone());
    let plus_u = if hubbard { " + U" } else { "" };
    if let Some(name) = once("Functional") {
        draft.set("Functional", format!("{name}{dispersion}{plus_u}"));
    }
    for name in ["Cutoff", "Density cutoff", "k-points", "Smearing"] {
        draft.set(name, once(name).unwrap_or_default());
    }
    draft.set("Spin", spin);
    if let Some(dt) = draft.time_step_fs {
        draft.set("Time step", format!("{} fs", plain(dt)));
    }
    for name in ["Electronic criterion", "Electrons", "Bands"] {
        draft.set(name, once(name).unwrap_or_default());
    }
    draft.set("Pseudopotentials", pseudopotentials.join(", "));
    Ok(draft)
}
