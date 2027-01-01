//! CASTEP's output, `.castep`.

use glam::DVec3;
use mergen3d_core::{Element, Lattice};

use super::{
    BOHR, Draft, Ending, HARTREE, RYDBERG, Step, Task, after, mesh_text, number_after, numbers,
    plain, small, vec3,
};
use crate::ReadError;
use crate::text::Lines;

/// The energies of one structure, each with the dispersion correction where
/// the file gives one.
#[derive(Clone, Copy, Default)]
struct Energies {
    total: Option<f64>,
    free: Option<f64>,
    /// At 0 K, for metals.
    zero: Option<f64>,
}

#[derive(Default)]
struct Reader {
    draft: Draft,
    lattice: Option<Lattice>,
    fractional: Vec<DVec3>,
    energies: Energies,
    step: Step,
    /// The electronic cycles still run; they did not end well.
    unconverged: bool,
}

impl Reader {
    /// Ends the step being read: a structure whose energy is known.
    fn push(&mut self) {
        let mut step = std::mem::take(&mut self.step);
        let energies = std::mem::take(&mut self.energies);
        let unconverged = std::mem::take(&mut self.unconverged);
        let Some(total) = energies.total else { return };
        let Some(lattice) = self.lattice else { return };
        step.energy = energies.zero.or(Some(total));
        step.free_energy = energies.free;
        step.scf_converged = Some(!unconverged);
        step.lattice = Some(lattice);
        step.positions = self.fractional.iter().map(|&f| lattice.to_cartesian(f)).collect();
        self.draft.steps.push(step);
    }
}

/// An energy at the end of a line, `=  -214.0557465433     eV`, in eV.
fn energy(line: &str) -> Option<f64> {
    let value = number_after(&line[line.rfind('=')?..], "=")?;
    let unit = line.split_whitespace().last().unwrap_or("eV").to_ascii_lowercase();
    Some(match unit.as_str() {
        "ha" | "hartree" => value * HARTREE,
        "ry" | "rydberg" => value * RYDBERG,
        _ => value,
    })
}

/// The name of a functional as the rest of the world writes it.
fn functional(name: &str) -> &str {
    match name {
        "Perdew Burke Ernzerhof" => "PBE",
        "PBE for solids (2008)" => "PBEsol",
        "Local Density Approximation" => "LDA",
        "Perdew Wang (1991)" => "PW91",
        "revised Perdew Burke Ernzerhof" => "RPBE",
        other => other.strip_prefix("hybrid ").unwrap_or(other),
    }
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut r = Reader::default();
    let mut lines = Lines::new(text);
    let mut calculation = String::new();
    let (mut met, mut finished) = (None, false);
    let (mut named, mut scheme) = (String::new(), String::new());
    let mut mesh: Option<[u32; 3]> = None;
    let mut points = None;
    let mut said: Vec<(&'static str, String)> = Vec::new();
    let (mut smearing, mut width) = (String::new(), None);
    let mut polarized = false;
    let mut basis = None;

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("Real Lattice(") {
            let scale = if trimmed.starts_with("Real Lattice(A)") { 1.0 } else { BOHR };
            let rows: Vec<DVec3> =
                (0..3).filter_map(|_| vec3(&numbers(lines.next_line()?))).collect();
            if let [a, b, c] = rows[..] {
                r.push();
                r.lattice = Lattice::new(a * scale, b * scale, c * scale).ok();
            }
        } else if trimmed.starts_with("x") && trimmed.contains("Fractional coordinates of atoms") {
            // Two more lines of heading.
            lines.next_line();
            lines.next_line();
            let (mut labels, mut places) = (Vec::new(), Vec::new());
            while let Some(row) = lines.peek().map(str::trim) {
                let Some(row) = row.strip_prefix('x').and_then(|r| r.strip_suffix('x')) else {
                    break;
                };
                let mut words = row.split_whitespace();
                let Some(label) = words.next() else { break };
                let rest: Vec<f64> = words.filter_map(crate::text::real).collect();
                // The atom's number comes before its place.
                let Some(place) = rest.len().checked_sub(3).and_then(|at| vec3(&rest[at..])) else {
                    break;
                };
                lines.next_line();
                labels.push(label.to_owned());
                places.push(place);
            }
            r.push();
            if r.draft.labels.is_empty() {
                for label in &labels {
                    let element = Element::from_label(label).ok_or_else(|| {
                        ReadError::parse(format!("the element of species {label:?} is not known"))
                    })?;
                    r.draft.elements.push(element);
                }
                r.draft.labels = labels;
            }
            r.fractional = places;
        } else if trimmed.starts_with("Final energy") {
            // Printed again for the same structure with other cutoffs (the
            // finite basis correction); the last one counts.
            r.energies = Energies { total: energy(trimmed), ..Energies::default() };
        } else if trimmed.starts_with("Final free energy (E-TS)") {
            r.energies.free = energy(trimmed);
        } else if trimmed.starts_with("NB est. 0K energy") {
            r.energies.zero = energy(trimmed);
        } else if let Some(rest) = trimmed.strip_prefix("Dispersion corrected final ") {
            if rest.starts_with("energy") {
                r.energies.total = energy(trimmed);
            } else if rest.starts_with("free energy") {
                r.energies.free = energy(trimmed);
            }
        } else if trimmed.starts_with("NB dispersion corrected est. 0K energy") {
            r.energies.zero = energy(trimmed);
        } else if trimmed.starts_with("Total energy corrected for finite basis set") {
            basis = basis.or(energy(trimmed).zip(r.energies.total).map(|(a, b)| a - b));
        } else if trimmed.ends_with("<-- SCF") {
            if let Some(n) = trimmed.split_whitespace().next().and_then(|n| n.parse().ok()) {
                r.step.scf = Some(n);
            }
        } else if trimmed.contains("max. SCF cycles performed") {
            r.unconverged = true;
        } else if trimmed.starts_with("Integrated Spin Density") {
            r.step.magnetization =
                number_after(trimmed, "=").map(|m| DVec3::new(0.0, 0.0, m)).filter(|_| polarized);
        } else if trimmed.starts_with("***") && trimmed.contains(" Forces ") {
            let mut forces = Vec::new();
            let mut free = Vec::new();
            while let Some(row) = lines.next_line() {
                if row.trim_start().starts_with("***") {
                    break;
                }
                let words: Vec<&str> = row.trim().trim_matches('*').split_whitespace().collect();
                let [_, number, xyz @ ..] = &words[..] else { continue };
                if xyz.len() < 3 || number.parse::<u32>().is_err() {
                    continue;
                }
                // `0.00000(cons'd)`: fixed along that direction.
                let value = |w: &str| crate::text::real(w.split('(').next().unwrap_or(""));
                if let (Some(x), Some(y), Some(z)) = (value(xyz[0]), value(xyz[1]), value(xyz[2])) {
                    forces.push(DVec3::new(x, y, z));
                    free.push([0, 1, 2].map(|k| !xyz[k].contains("(cons")));
                }
            }
            r.draft.free.get_or_insert(free);
            r.step.forces = Some(forces);
        } else if trimmed.starts_with("***") && trimmed.contains(" Stress Tensor ") {
            let mut rows = Vec::new();
            while let Some(row) = lines.next_line() {
                let row = row.trim();
                if row.starts_with("***") {
                    break;
                }
                let inner = row.trim_matches('*').trim_start();
                if inner.starts_with(['x', 'y', 'z']) {
                    let values = numbers(&inner[1..]);
                    rows.extend(vec3(&values));
                }
            }
            if let [x, y, z] = rows[..] {
                r.step.stress = Some([x.x, y.y, z.z, y.z, x.z, x.y]);
            }
        } else if trimmed.starts_with("x") && trimmed.contains("Temperature:") {
            r.step.temperature = number_after(trimmed, "Temperature:");
        } else if trimmed.starts_with("Species") && trimmed.contains("Spin (hbar/2)") {
            // One row per atom, or two for its spins.
            lines.next_line();
            let mut moments = Vec::new();
            while let Some(row) = lines.next_line() {
                if row.trim_start().starts_with("===") {
                    break;
                }
                let mut words = row.split_whitespace();
                if words.next().is_some_and(|w| Element::from_label(w).is_some()) {
                    let last = words.next_back().and_then(crate::text::real);
                    moments.push(DVec3::new(0.0, 0.0, last.unwrap_or(0.0)));
                }
            }
            match (r.energies.total, r.draft.steps.last_mut()) {
                (None, Some(step)) => step.moments = Some(moments),
                _ => r.step.moments = Some(moments),
            }
        } else if trimmed.contains("Geometry optimization completed successfully") {
            met = Some(true);
        } else if trimmed.contains("Geometry optimization failed to converge") {
            met = Some(false);
        } else if trimmed.starts_with("Total time  ") {
            finished = true;
        } else if let Some((name, value)) = trimmed.split_once(" : ") {
            let (name, value) = (name.trim(), value.trim());
            let number = || numbers(value).first().copied();
            match name {
                "type of calculation" => value.clone_into(&mut calculation),
                "using functional" => functional(value).clone_into(&mut named),
                "Dispersion-correction scheme" => value.clone_into(&mut scheme),
                "plane wave basis set cut-off" => {
                    let text = number().map(|x| format!("{} eV", plain(x)));
                    said.push(("Cutoff", text.unwrap_or_default()));
                }
                "smearing scheme" => value.clone_into(&mut smearing),
                "smearing width" => width = number(),
                "number of  electrons" | "number of electrons" => {
                    said.push(("Electrons", number().map(plain).unwrap_or_default()));
                }
                "number of bands" => said.push(("Bands", value.to_owned())),
                "net charge of system" if number().is_some_and(|x| x != 0.0) => {
                    said.push(("Charge", number().map(plain).unwrap_or_default()));
                }
                "total energy / atom convergence tol." => {
                    let text = number().map(|x| format!("ΔE < {} eV/atom", small(x)));
                    said.push(("Electronic criterion", text.unwrap_or_default()));
                }
                "max ionic |force| tolerance" => {
                    let text = number().map(|x| format!("forces < {} eV/Å", small(x)));
                    said.push(("Relaxation criterion", text.unwrap_or_default()));
                }
                "ensemble" => said.push(("Ensemble", value.to_owned())),
                "temperature" => {
                    let text = number().map(|t| format!("{} K", plain(t)));
                    said.push(("Temperature set", text.unwrap_or_default()));
                }
                "time step" => r.draft.time_step_fs = number().map(|ps| 1000.0 * ps),
                _ => {}
            }
        } else if trimmed.starts_with("treating system as spin-polarized") {
            polarized = true;
        } else if let Some(at) = trimmed.find("CASTEP version") {
            let version = trimmed[at + "CASTEP version".len()..].split_whitespace().next();
            r.draft.version = r.draft.version.take().or(version.map(str::to_owned));
        } else if trimmed.starts_with("MP grid size for SCF calculation is") {
            if let [a, b, c] = numbers(after(trimmed, "is").unwrap_or(""))[..] {
                mesh = Some([a, b, c].map(|n| n as u32));
            }
        } else if trimmed.starts_with("Number of kpoints used") {
            points = points.or(number_after(trimmed, "=").map(|n| n as usize));
        }
    }
    r.push();
    if r.draft.steps.is_empty()
        && let Some(lattice) = r.lattice
        && !r.fractional.is_empty()
    {
        r.draft.steps.push(Step {
            positions: r.fractional.iter().map(|&f| lattice.to_cartesian(f)).collect(),
            lattice: Some(lattice),
            ..Step::default()
        });
        let note = "no step was finished; the structure is the one it started from";
        r.draft.warnings.push(note.into());
    }

    let mut draft = r.draft;
    draft.task = match calculation.as_str() {
        "geometry optimization" => Task::Relaxation,
        "molecular dynamics" => Task::Dynamics,
        _ => Task::SinglePoint,
    };
    draft.ending = if finished { Ending::Finished } else { Ending::CutShort };
    draft.converged = match draft.task {
        Task::Relaxation => met,
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };
    if draft.task == Task::SinglePoint && calculation != "single point energy" {
        draft.set("Calculation", calculation);
    }
    let dispersion = if scheme.is_empty() { String::new() } else { format!(" + {scheme}") };
    draft.set("Functional", format!("{named}{dispersion}"));
    let take = |draft: &mut Draft, name: &'static str| {
        if let Some((_, value)) = said.iter().find(|(n, _)| *n == name) {
            draft.set(name, value.clone());
        }
    };
    take(&mut draft, "Cutoff");
    match (mesh, points) {
        (Some(mesh), points) => draft.set("k-points", mesh_text(mesh, "", points)),
        (None, Some(1)) => draft.set("k-points", "1 point"),
        (None, Some(n)) => draft.set("k-points", format!("{n} points")),
        (None, None) => {}
    }
    if let (false, Some(width)) = (smearing.is_empty(), width) {
        draft.set("Smearing", format!("{smearing}, {} eV", plain(width)));
    }
    draft.set("Spin", if polarized { "polarized" } else { "not polarized" });
    for name in ["Charge", "Electronic criterion"] {
        take(&mut draft, name);
    }
    if draft.task == Task::Relaxation {
        take(&mut draft, "Relaxation criterion");
    }
    if draft.task == Task::Dynamics {
        if let Some(dt) = draft.time_step_fs {
            draft.set("Time step", format!("{} fs", plain(dt)));
        }
        take(&mut draft, "Ensemble");
        take(&mut draft, "Temperature set");
    } else {
        draft.time_step_fs = None;
    }
    if let Some(basis) = basis {
        let basis = plain(basis).replace('-', "−");
        draft.set("Finite-basis correction", format!("{basis} eV, not added"));
    }
    take(&mut draft, "Electrons");
    take(&mut draft, "Bands");
    Ok(draft)
}
