//! The output of ORCA.

use glam::DVec3;
use mergen3d_core::Element;

use super::{
    BOHR, CM_TO_THZ, Draft, Ending, HARTREE, Modes, Step, Task, after, mass_weighted, number_after,
    numbers, plain, vec3,
};
use crate::ReadError;
use crate::text::{Lines, real};

/// Hartree/bohr in eV/Å.
const FORCE: f64 = HARTREE / BOHR;

/// Methods as they are written, by the keyword that asks for them.
const METHODS: [&str; 62] = [
    "HF",
    "RHF",
    "UHF",
    "ROHF",
    "HFLD",
    "LDA",
    "BP86",
    "BP",
    "PBE",
    "RPBE",
    "revPBE",
    "PBEsol",
    "BLYP",
    "OLYP",
    "PW91",
    "B97-D",
    "B97-D3",
    "TPSS",
    "revTPSS",
    "M06L",
    "SCANfunc",
    "rSCAN",
    "r2SCAN",
    "B97M-V",
    "B3LYP",
    "B3LYP/G",
    "B3LYP_G",
    "B3PW91",
    "PBE0",
    "BHLYP",
    "X3LYP",
    "TPSSh",
    "TPSS0",
    "M06",
    "M062X",
    "PW6B95",
    "r2SCANh",
    "r2SCAN0",
    "CAM-B3LYP",
    "LC-BLYP",
    "wB97",
    "wB97X",
    "wB97X-D3",
    "wB97X-D3BJ",
    "wB97X-D4",
    "wB97X-V",
    "wB97M-V",
    "B2PLYP",
    "HF-3c",
    "PBEh-3c",
    "B97-3c",
    "r2SCAN-3c",
    "wB97X-3c",
    "MP2",
    "RI-MP2",
    "DLPNO-MP2",
    "CCSD",
    "CCSD(T)",
    "DLPNO-CCSD",
    "DLPNO-CCSD(T)",
    "GFN1-xTB",
    "GFN2-xTB",
];
/// Dispersion corrections by their keywords.
const DISPERSION: [&str; 6] = ["D2", "D3", "D3BJ", "D3ZERO", "D4", "NL"];

#[derive(Default)]
struct Reader {
    draft: Draft,
    positions: Vec<DVec3>,
    step: Step,
}

impl Reader {
    /// Ends the step being read: a structure whose energy is known.
    fn push(&mut self) {
        let mut step = std::mem::take(&mut self.step);
        if step.energy.is_some() && !self.positions.is_empty() {
            step.positions.clone_from(&self.positions);
            self.draft.steps.push(step);
        }
    }
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut r = Reader::default();
    let mut lines = Lines::new(text);
    let mut keywords: Vec<&str> = Vec::new();
    let (mut exchange, mut correlation, mut basis) = ("", "", "");
    let (mut charge, mut multiplicity, mut electrons) = (None, None, None);
    let mut masses: Vec<f64> = Vec::new();
    let mut modes: Option<Modes> = None;
    let (mut relaxing, mut met, mut ending) = (false, None, Ending::CutShort);

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("CARTESIAN COORDINATES (ANGSTROEM)") {
            lines.next_line();
            r.push();
            let (mut elements, mut positions) = (Vec::new(), Vec::new());
            while let Some(row) = lines.peek().filter(|l| !l.trim().is_empty()) {
                let label = row.split_whitespace().next().unwrap_or("");
                let at = vec3(&numbers(&row[row.find(label).unwrap_or(0) + label.len()..]));
                // Point charges and dummies have no element.
                let element = Element::from_label(label);
                if let (Some(element), Some(at)) = (element.filter(|_| label != "DA"), at) {
                    elements.push(element);
                    positions.push(at);
                }
                lines.next_line();
            }
            if r.draft.elements.is_empty() {
                r.draft.elements = elements;
            }
            r.positions = positions;
        } else if trimmed.starts_with("NO LB      ZA    FRAG     MASS") {
            masses.clear();
            while let Some(row) = lines.peek().filter(|l| !l.trim().is_empty()) {
                masses.extend(row.split_whitespace().nth(4).and_then(real));
                lines.next_line();
            }
        } else if trimmed.starts_with("FINAL SINGLE POINT ENERGY") {
            r.step.energy = numbers(trimmed).last().map(|e| e * HARTREE);
            if trimmed.contains("not fully converged") {
                r.step.scf_converged = Some(false);
            }
        } else if trimmed.contains("SCF CONVERGED AFTER") {
            r.step.scf = number_after(trimmed, "AFTER").map(|n| n as u32);
            r.step.scf_converged = Some(true);
        } else if trimmed.contains("SCF NOT CONVERGED AFTER") {
            r.step.scf = number_after(trimmed, "AFTER").map(|n| n as u32);
            r.step.scf_converged = Some(false);
        } else if trimmed.starts_with("CARTESIAN GRADIENT")
            || trimmed.starts_with("The final MP2 gradient")
        {
            // Rows of `1   C   :  x y z` or `1:  x y z`.
            let mut forces = Vec::new();
            while let Some(row) = lines.peek() {
                let values = row.split_once(':').map(|(_, v)| numbers(v));
                match values.and_then(|v| vec3(&v)) {
                    Some(gradient) => forces.push(-gradient * FORCE),
                    None if forces.is_empty() && (row.trim().is_empty() || row.contains("---")) => {
                    }
                    None => break,
                }
                lines.next_line();
            }
            r.step.forces = Some(forces);
        } else if trimmed.starts_with("MULLIKEN ATOMIC CHARGES AND SPIN POPULATIONS") {
            lines.next_line();
            let mut moments = Vec::new();
            while let Some((_, values)) = lines.peek().and_then(|l| l.split_once(':')) {
                let values = numbers(values);
                let [_, spin] = values[..] else { break };
                moments.push(DVec3::new(0.0, 0.0, spin));
                lines.next_line();
            }
            r.step.moments = Some(moments);
        } else if trimmed.starts_with("VIBRATIONAL FREQUENCIES") {
            let mut frequencies = Vec::new();
            while let Some(row) = lines.peek() {
                match row.split_once(':').filter(|(_, v)| v.contains("cm**-1")) {
                    Some((_, value)) => {
                        frequencies.push(numbers(value).first().copied().unwrap_or(0.0));
                    }
                    None if frequencies.is_empty() => {}
                    None => break,
                }
                lines.next_line();
            }
            modes = Some(Modes {
                positions: r.positions.clone(),
                lattice: None,
                masses: masses.clone(),
                frequencies,
                vectors: Vec::new(),
            });
        } else if trimmed.starts_with("NORMAL MODES") {
            if let Some(modes) = &mut modes {
                modes.vectors = vectors(&mut lines, modes.frequencies.len(), r.positions.len());
            }
        } else if let Some((_, rest)) = line.split_once("> !").filter(|_| line.starts_with('|')) {
            keywords.extend(rest.split('#').next().unwrap_or("").split_whitespace());
        } else if trimmed.contains("GEOMETRY OPTIMIZATION CYCLE") {
            relaxing = true;
        } else if trimmed.contains("THE OPTIMIZATION HAS CONVERGED") {
            met = Some(true);
        } else if trimmed.contains("The optimization did not converge") {
            met = Some(false);
        } else if trimmed.starts_with("****ORCA TERMINATED NORMALLY") {
            ending = Ending::Finished;
        } else if let Some(why) = after(trimmed, "ORCA finished by error termination") {
            let why = why.trim_start_matches("in ").trim();
            ending = Ending::Failed(format!("error termination in {why}"));
        } else if r.draft.version.is_none() && trimmed.starts_with("Program Version") {
            r.draft.version = trimmed.split_whitespace().nth(2).map(str::to_owned);
        } else if trimmed.starts_with("Your calculation utilizes the basis:") && basis.is_empty() {
            basis = after(trimmed, ":").unwrap_or("");
        } else if let Some((name, value)) = trimmed.split_once("....") {
            let value = value.trim();
            let name = name.trim();
            if name.starts_with("Exchange Functional") {
                exchange = value;
            } else if name.starts_with("Correlation Functional") {
                correlation = value;
            } else if name.starts_with("Total Charge") {
                charge = charge.or(real(value));
            } else if name.starts_with("Multiplicity") {
                multiplicity = multiplicity.or(real(value));
            } else if name.starts_with("Number of Electrons") {
                electrons = electrons.or(real(value));
            }
        }
    }
    r.push();
    if r.draft.steps.is_empty() && !r.positions.is_empty() {
        r.draft.steps.push(Step { positions: std::mem::take(&mut r.positions), ..Step::default() });
        let note = "no step was finished; the structure is the one it started from";
        r.draft.warnings.push(note.into());
    }

    let mut draft = r.draft;
    draft.task = if relaxing {
        Task::Relaxation
    } else if modes.is_some() {
        Task::Frequencies
    } else {
        Task::SinglePoint
    };
    draft.ending = ending;
    draft.converged = match draft.task {
        Task::Relaxation => met,
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };
    if let Some(mut found) = modes {
        // Moving and turning the whole molecule is listed first, at 0.
        let kept: Vec<usize> =
            (0..found.frequencies.len()).filter(|&i| found.frequencies[i] != 0.0).collect();
        found.vectors = match found.vectors.len() == found.frequencies.len() {
            true => kept.iter().map(|&i| mass_weighted(&found.vectors[i], &found.masses)).collect(),
            false => Vec::new(),
        };
        found.frequencies = kept.iter().map(|&i| found.frequencies[i] * CM_TO_THZ).collect();
        draft.modes = Some(found);
    }

    let listed = |names: &[&'static str]| {
        keywords.iter().find_map(|k| names.iter().copied().find(|n| n.eq_ignore_ascii_case(k)))
    };
    // A method beyond the SCF comes after the functional's name or alone.
    let level = match listed(&METHODS) {
        Some(name) => name.to_owned(),
        None if exchange.is_empty() => String::new(),
        None => format!("{exchange}–{correlation}"),
    };
    let dispersion = listed(&DISPERSION).map(|d| format!(" + {d}")).unwrap_or_default();
    draft.set("Method", format!("{level}{dispersion}"));
    draft.set("Basis set", basis);
    draft.set("Keywords", keywords.join(" "));
    draft.set("Charge", charge.map(plain).unwrap_or_default());
    draft.set("Multiplicity", multiplicity.map(plain).unwrap_or_default());
    draft.set("Electrons", electrons.map(plain).unwrap_or_default());
    Ok(draft)
}

/// The matrix of normal modes: blocks of columns, a row per coordinate.
fn vectors(lines: &mut Lines, modes: usize, atoms: usize) -> Vec<Vec<DVec3>> {
    let mut out = vec![vec![DVec3::ZERO; atoms]; modes];
    let mut columns: Vec<usize> = Vec::new();
    let mut filled = 0;
    while filled < modes * 3 * atoms {
        let Some(row) = lines.next_line() else { return Vec::new() };
        let words: Vec<&str> = row.split_whitespace().collect();
        if words.iter().any(|w| w.contains('.')) {
            let Some(coordinate) = words[0].parse::<usize>().ok().filter(|c| *c < 3 * atoms) else {
                continue;
            };
            for (&mode, value) in columns.iter().zip(&words[1..]) {
                let value = real(value).unwrap_or(0.0);
                out[mode][coordinate / 3][coordinate % 3] = value;
                filled += 1;
            }
        } else if !words.is_empty() {
            let numbers: Option<Vec<usize>> =
                words.iter().map(|w| w.parse().ok().filter(|m| *m < modes)).collect();
            // Else the names of the symmetries.
            columns = numbers.unwrap_or(columns);
        }
    }
    out
}
