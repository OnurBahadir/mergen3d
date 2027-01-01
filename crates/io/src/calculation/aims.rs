//! The output of FHI-aims.

use glam::DVec3;
use mergen3d_core::{Element, Lattice};

use super::{
    Draft, EV_A3_TO_GPA, Ending, Step, Task, after, mesh_text, number_after, numbers, plain, vec3,
};
use crate::ReadError;
use crate::text::{Lines, real};

#[derive(Default)]
struct Reader {
    draft: Draft,
    lattice: Option<Lattice>,
    positions: Vec<DVec3>,
    step: Step,
}

impl Reader {
    /// Ends the step being read: a structure whose energy is known.
    fn push(&mut self) {
        let mut step = std::mem::take(&mut self.step);
        if step.energy.is_some() && !self.positions.is_empty() {
            step.positions.clone_from(&self.positions);
            step.lattice = self.lattice;
            self.draft.steps.push(step);
        }
    }

    fn named(&mut self, labels: Vec<String>) -> Result<(), ReadError> {
        if self.draft.labels.is_empty() {
            for label in &labels {
                let element = Element::from_label(label).ok_or_else(|| {
                    ReadError::parse(format!("the element of species {label:?} is not known"))
                })?;
                self.draft.elements.push(element);
            }
            self.draft.labels = labels;
        }
        Ok(())
    }
}

/// The cell and atoms of a block in the form of `geometry.in`: lines of
/// `lattice_vector` and `atom`, with others between them.
fn geometry(lines: &mut Lines) -> (Option<Lattice>, Vec<String>, Vec<DVec3>) {
    let (mut vectors, mut labels, mut positions) = (Vec::new(), Vec::new(), Vec::new());
    while let Some(line) = lines.peek() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("lattice_vector") => vectors.extend(vec3(&numbers(line))),
            Some("atom") => {
                let values: Vec<&str> = words.collect();
                if let (Some(at), Some(label)) = (vec3(&numbers(line)), values.get(3)) {
                    positions.push(at);
                    labels.push((*label).to_owned());
                }
            }
            // Headings and blank lines before and between, velocities.
            Some("x" | "velocity" | "L1") | None => {}
            _ => break,
        }
        lines.next_line();
        if positions.is_empty() && line.trim().is_empty() && vectors.is_empty() {
            continue;
        }
    }
    let lattice = match vectors[..] {
        [a, b, c] => Lattice::new(a, b, c).ok(),
        _ => None,
    };
    (lattice, labels, positions)
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut r = Reader::default();
    let mut lines = Lines::new(text);
    let (mut met, mut finished) = (None, false);
    let (mut dynamics, mut relaxing) = (false, false);
    let mut control: Vec<(&str, &str)> = Vec::new();
    let mut points = None;
    // In dynamics a step's own structure is written after its energy.
    let (mut structure_last, mut placed) = (false, true);

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("| Atomic structure:") {
            // The input geometry as the program lists it; the cell is above.
            lines.next_line();
            let (mut labels, mut positions) = (Vec::new(), Vec::new());
            while let Some((_, atom)) = lines.peek().and_then(|l| l.split_once("Species")) {
                lines.next_line();
                labels.push(atom.split_whitespace().next().unwrap_or("").to_owned());
                let values: Vec<f64> = atom.split_whitespace().skip(1).filter_map(real).collect();
                positions.extend(vec3(&values));
            }
            if r.positions.is_empty() {
                r.named(labels)?;
                r.positions = positions;
            }
        } else if trimmed.starts_with("| Unit cell:") {
            let rows: Vec<DVec3> = (0..3)
                .filter_map(|_| lines.next_line())
                .filter_map(|l| vec3(&numbers(l.trim_start().trim_start_matches('|'))))
                .collect();
            if let [a, b, c] = rows[..] {
                r.lattice = r.lattice.or(Lattice::new(a, b, c).ok());
            }
        } else if trimmed.starts_with("Updated atomic structure:") {
            r.push();
            let (lattice, labels, positions) = geometry(&mut lines);
            r.lattice = lattice.or(r.lattice);
            if !positions.is_empty() {
                r.named(labels)?;
                r.positions = positions;
            }
        } else if trimmed.contains("tomic structure (and velocities) as used in the preceding")
            || trimmed.starts_with("Atomic structure that was used in the preceding time step")
        {
            // The last one is the `Final atomic structure`; the other form is
            // that of runs driven by another program.
            let (lattice, labels, positions) = geometry(&mut lines);
            r.lattice = lattice.or(r.lattice);
            r.named(labels)?;
            r.positions = positions;
            r.push();
            (structure_last, placed) = (true, true);
        } else if trimmed.starts_with("| Total energy uncorrected") {
            // A cycle that did not converge is followed by another one for the
            // same atoms, which counts.
            r.step.energy = number_after(trimmed, ":");
            placed = !structure_last;
        } else if trimmed.starts_with("| Total energy corrected") {
            // To no broadening, which is only right in a crystal.
            if r.lattice.is_some() {
                r.step.energy = number_after(trimmed, ":").or(r.step.energy);
            }
        } else if trimmed.starts_with("| Electronic free energy        :")
            && r.step.energy.is_some()
        {
            // Among the parts of the energy it is given in hartree as well.
            r.step.free_energy = match trimmed.contains(" Ha ") {
                true => r.step.free_energy,
                false => number_after(trimmed, ":"),
            };
        } else if trimmed.starts_with("Total atomic forces") {
            let mut forces = Vec::new();
            while let Some(row) = lines.peek().and_then(|l| l.trim_start().strip_prefix('|')) {
                let values = numbers(row);
                lines.next_line();
                forces.extend(vec3(values.get(1..).unwrap_or(&[])));
            }
            r.step.forces = Some(forces);
        } else if trimmed.contains("stress tensor") && trimmed.starts_with('|') {
            let mut rows = Vec::new();
            for _ in 0..8 {
                let Some(row) = lines.peek().and_then(|l| l.trim_start().strip_prefix('|')) else {
                    // Its frame.
                    lines.next_line();
                    continue;
                };
                let row = row.trim_start();
                if rows.len() == 3 {
                    break;
                }
                if row.starts_with(['x', 'y', 'z']) {
                    rows.extend(vec3(&numbers(&row[1..])));
                }
                lines.next_line();
            }
            if let [x, y, z] = rows[..] {
                let stress = [x.x, y.y, z.z, y.z, x.z, x.y].map(|s| s * EV_A3_TO_GPA);
                r.step.stress = Some(stress);
            }
        } else if trimmed.starts_with("| N = N_up - N_down") {
            let last = trimmed.rsplit(':').next().and_then(|n| numbers(n).first().copied());
            r.step.magnetization = last.map(|m| DVec3::new(0.0, 0.0, m));
        } else if trimmed.starts_with("| Temperature (nuclei)") {
            r.step.temperature = number_after(trimmed, ":");
        } else if let Some(n) = trimmed.strip_prefix("Begin self-consistency iteration #") {
            r.step.scf = n.trim().parse().ok();
        } else if let Some((n, _)) =
            trimmed.strip_prefix("SCF ").and_then(|rest| rest.split_once(':'))
        {
            r.step.scf = n.trim().parse().ok().or(r.step.scf);
        } else if trimmed.starts_with("Self-consistency cycle converged") {
            r.step.scf_converged = Some(true);
        } else if trimmed.contains("Self-consistency cycle not")
            || trimmed.contains("cycle did not converge")
        {
            r.step.scf_converged = Some(false);
        } else if trimmed.starts_with("Present geometry is converged") {
            met = Some(true);
        } else if trimmed.starts_with("Present geometry is not yet converged")
            || trimmed.starts_with("Geometry optimization:")
        {
            relaxing = true;
        } else if trimmed.starts_with("Molecular dynamics time step =") {
            (dynamics, structure_last) = (true, true);
            r.draft.time_step_fs = number_after(trimmed, "=").map(|ps| 1000.0 * ps);
        } else if trimmed.starts_with("Advancing structure using Born-Oppenheimer") {
            dynamics = true;
        } else if trimmed.starts_with("Have a nice day") {
            finished = true;
        } else if r.draft.version.is_none() && trimmed.starts_with("Version ") {
            r.draft.version = trimmed.split_whitespace().nth(1).map(str::to_owned);
        } else if trimmed.starts_with("FHI-aims version") {
            r.draft.version = after(trimmed, ":").map(str::to_owned);
        } else if trimmed.starts_with("| Number of k-points") {
            points = points.or(number_after(trimmed, ":").map(|n| n as usize));
        } else if r.positions.is_empty()
            && let Some((name, value)) = trimmed.split_once(char::is_whitespace)
            && [
                "xc",
                "k_grid",
                "occupation_type",
                "spin",
                "charge",
                "relativistic",
                "MD_run",
                "relax_geometry",
                "many_body_dispersion",
                "many_body_dispersion_nl",
                "vdw_correction_hirshfeld",
                "include_spin_orbit",
            ]
            .contains(&name)
            && !control.iter().any(|(n, _)| *n == name)
        {
            control.push((name, value.split('#').next().unwrap_or("").trim()));
        }
    }
    if placed || r.step.energy.is_some() && r.draft.steps.is_empty() {
        r.push();
    }
    if r.draft.steps.is_empty() && !r.positions.is_empty() {
        r.draft.steps.push(Step {
            positions: std::mem::take(&mut r.positions),
            lattice: r.lattice,
            ..Step::default()
        });
        let note = "no step was finished; the structure is the one it started from";
        r.draft.warnings.push(note.into());
    }

    let mut draft = r.draft;
    let value = |name: &str| control.iter().find(|(n, _)| *n == name).map(|(_, v)| *v);
    draft.task = if dynamics {
        Task::Dynamics
    } else if relaxing || met.is_some() || value("relax_geometry").is_some_and(|v| v != "none") {
        Task::Relaxation
    } else {
        Task::SinglePoint
    };
    draft.ending = if finished { Ending::Finished } else { Ending::CutShort };
    draft.converged = match draft.task {
        Task::Relaxation => met.or(finished.then_some(false)),
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };
    if let Some(xc) = value("xc") {
        let name = match xc.to_ascii_lowercase().as_str() {
            "pw-lda" => "LDA (PW)".to_owned(),
            "pz-lda" => "LDA (PZ)".to_owned(),
            "pbesol" => "PBEsol".to_owned(),
            "revpbe" => "revPBE".to_owned(),
            other => other.to_ascii_uppercase(),
        };
        let dispersion = if value("vdw_correction_hirshfeld").is_some() {
            " + TS"
        } else if value("many_body_dispersion").or(value("many_body_dispersion_nl")).is_some() {
            " + MBD"
        } else {
            ""
        };
        draft.set("Functional", format!("{name}{dispersion}"));
    }
    if let Some(grid) = value("k_grid")
        && let [a, b, c] = numbers(grid)[..]
    {
        draft.set("k-points", mesh_text([a, b, c].map(|n| n as u32), "", points));
    }
    if let Some((kind, width)) = value("occupation_type").and_then(|o| o.split_once(' ')) {
        draft.set("Smearing", format!("{kind}, {} eV", width.trim()));
    }
    draft.set("Relativity", value("relativistic").unwrap_or("").replace('_', " "));
    let spin = match value("spin") {
        Some("collinear") => "polarized",
        _ => "not polarized",
    };
    let coupled = value("include_spin_orbit").map_or("", |_| ", with spin–orbit coupling");
    if !control.is_empty() {
        draft.set("Spin", format!("{spin}{coupled}"));
    }
    if let Some(charge) = value("charge").and_then(real).filter(|c| *c != 0.0) {
        draft.set("Charge", plain(charge));
    }
    if let Some(dt) = draft.time_step_fs {
        draft.set("Time step", format!("{} fs", plain(dt)));
    }
    Ok(draft)
}
