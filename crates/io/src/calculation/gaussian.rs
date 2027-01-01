//! The output of Gaussian.

use glam::{DMat3, DQuat, DVec3};
use mergen3d_core::{Element, Lattice};

use super::{
    BOHR, CM_TO_THZ, Draft, Ending, HARTREE, Modes, Step, Task, after, mass_weighted, number_after,
    numbers, plain, vec3,
};
use crate::ReadError;
use crate::text::Lines;

/// Hartree/bohr in eV/Å.
const FORCE: f64 = HARTREE / BOHR;

/// The atoms of one `… orientation:` table.
#[derive(Clone, Default)]
struct Frame {
    elements: Vec<Element>,
    positions: Vec<DVec3>,
    lattice: Option<Lattice>,
}

/// One table of normal modes: displacements per atom for each frequency.
struct Table {
    /// With five decimals (`freq=hpmodes`), not two.
    precise: bool,
    at: Frame,
    frequencies: Vec<f64>,
    displacements: Vec<Vec<DVec3>>,
}

#[derive(Default)]
struct Reader {
    draft: Draft,
    /// The atoms as the input has them, where forces are given.
    input: Option<Frame>,
    /// The atoms turned to their principal axes, where modes are given.
    standard: Option<Frame>,
    step: Step,
    /// Forces were given along axes the file does not show.
    turned: bool,
}

impl Reader {
    /// Ends the step being read: a structure whose energy is known.
    fn push(&mut self) {
        let mut step = std::mem::take(&mut self.step);
        let frame = self.input.as_ref().or(self.standard.as_ref());
        let (Some(frame), Some(_)) = (frame, step.energy) else { return };
        step.positions.clone_from(&frame.positions);
        step.lattice = frame.lattice;
        if self.input.is_none() && step.forces.as_ref().is_some_and(|f| !fits(frame, f)) {
            step.forces = None;
            self.turned = true;
        }
        if self.draft.elements.is_empty() {
            self.draft.elements.clone_from(&frame.elements);
        }
        self.draft.steps.push(step);
    }

    /// Forgets the atoms of the step before.
    fn clear(&mut self) {
        self.push();
        self.input = None;
        self.standard = None;
    }
}

/// The rotation and the shift after it that bring `from` onto `to`, if they
/// are one molecule: Horn's quaternion, the eigenvector of the largest
/// eigenvalue of a 4 × 4 matrix.
fn superpose(from: &[DVec3], to: &[DVec3]) -> Option<(DMat3, DVec3)> {
    /// Å: the positions have six decimals.
    const CLOSE: f64 = 1e-3;
    if from.is_empty() || from.len() != to.len() {
        return None;
    }
    let middle = |points: &[DVec3]| points.iter().sum::<DVec3>() / points.len() as f64;
    let (a, b) = (middle(from), middle(to));
    let mut s = [[0.0; 3]; 3];
    for (p, q) in from.iter().zip(to) {
        let (p, q) = ((*p - a).to_array(), (*q - b).to_array());
        for (i, row) in s.iter_mut().enumerate() {
            row.iter_mut().zip(q).for_each(|(x, q)| *x += p[i] * q);
        }
    }
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = s;
    let mut m = [
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, yy - xx - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, zz - xx - yy],
    ];
    // Jacobi: turn pairs of axes until the matrix is diagonal.
    let mut v = [[0.0; 4]; 4];
    (0..4).for_each(|i| v[i][i] = 1.0);
    for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)].repeat(20) {
        if m[i][j] == 0.0 {
            continue;
        }
        let (sin, cos) = (0.5 * (2.0 * m[i][j]).atan2(m[i][i] - m[j][j])).sin_cos();
        for row in m.iter_mut().chain(&mut v) {
            (row[i], row[j]) = (cos * row[i] + sin * row[j], cos * row[j] - sin * row[i]);
        }
        for k in 0..4 {
            (m[i][k], m[j][k]) = (cos * m[i][k] + sin * m[j][k], cos * m[j][k] - sin * m[i][k]);
        }
    }
    let best = (0..4).max_by(|&i, &j| m[i][i].total_cmp(&m[j][j]))?;
    let [w, x, y, z] = v.map(|row| row[best]);
    let turn = DMat3::from_quat(DQuat::from_xyzw(x, y, z, w).normalize());
    let shift = b - turn * a;
    let close = |(p, q): (&DVec3, &DVec3)| (turn * *p + shift).distance(*q) < CLOSE;
    from.iter().zip(to).all(close).then_some((turn, shift))
}

/// Whether forces can belong to atoms in these axes: nothing turns a free
/// molecule as a whole.
fn fits(frame: &Frame, forces: &[DVec3]) -> bool {
    let middle = frame.positions.iter().sum::<DVec3>() / frame.positions.len().max(1) as f64;
    let pairs = frame.positions.iter().zip(forces);
    let arms = pairs.map(|(p, f)| ((*p - middle).cross(*f), (*p - middle).length() * f.length()));
    let (torque, size) = arms.fold((DVec3::ZERO, 0.0), |(t, s), (a, b)| (t + a, s + b));
    torque.length() <= 1e-3 * size + 1e-4
}

/// Reads a table of centers after its `… orientation:` line.
fn frame(lines: &mut Lines) -> Frame {
    for _ in 0..4 {
        lines.next_line();
    }
    let mut frame = Frame::default();
    let mut vectors = Vec::new();
    while let Some(line) = lines.peek() {
        let values = numbers(line);
        let [_, number, _, x, y, z] = values[..] else { break };
        lines.next_line();
        let at = DVec3::new(x, y, z);
        // -2 marks translation vectors; 0 and -1 atoms that are not there.
        if number == -2.0 {
            vectors.push(at);
        } else if let Some(element) = Element::new(number as u8).filter(|_| number >= 1.0) {
            frame.elements.push(element);
            frame.positions.push(at);
        }
    }
    if let [a, b, c] = vectors[..] {
        frame.lattice = Lattice::new(a, b, c).ok();
    }
    frame
}

/// `E(UB3LYP)` → `B3LYP`.
fn method(label: &str) -> &str {
    let name = ["RO", "R", "U"].iter().find_map(|p| label.strip_prefix(p)).unwrap_or(label);
    if name.is_empty() { label } else { name }
}

pub(super) fn read(text: &str) -> Result<Draft, ReadError> {
    let mut r = Reader::default();
    let mut lines = Lines::new(text);
    let mut route = String::new();
    let (mut level, mut basis, mut solvent) = (String::new(), String::new(), String::new());
    let (mut charge, mut multiplicity, mut electrons) = (None, None, None);
    let mut masses: Vec<f64> = Vec::new();
    let mut tables: Vec<Table> = Vec::new();
    let (mut met, mut ending) = (None, Ending::CutShort);

    while let Some(line) = lines.next_line() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("Input orientation:") || trimmed.starts_with("Z-Matrix orientation:")
        {
            r.clear();
            r.input = Some(frame(&mut lines));
        } else if trimmed.starts_with("Standard orientation:") {
            if r.standard.is_some() {
                r.clear();
            }
            r.standard = Some(frame(&mut lines));
        } else if let Some(rest) = trimmed.strip_prefix("SCF Done:") {
            r.step.energy = number_after(rest, "=").map(|e| e * HARTREE);
            r.step.scf = number_after(rest, "after").map(|n| n as u32);
            r.step.scf_converged = Some(r.step.scf_converged != Some(false));
            if let Some(name) = after(rest, "E(").and_then(|l| l.split(')').next()) {
                method(name).clone_into(&mut level);
            }
        } else if trimmed.starts_with("Convergence failure") {
            r.step.scf_converged = Some(false);
        } else if let Some((energy, name)) = correlated(trimmed) {
            r.step.energy = Some(energy * HARTREE);
            level = name;
        } else if trimmed.starts_with("Center     Atomic                   Forces") {
            lines.next_line();
            lines.next_line();
            let mut forces = Vec::new();
            while let Some([_, number, x, y, z]) = lines.peek().map(numbers).as_deref() {
                if *number >= 1.0 {
                    forces.push(DVec3::new(*x, *y, *z) * FORCE);
                }
                lines.next_line();
            }
            r.step.forces = Some(forces);
        } else if trimmed.starts_with("Mulliken charges and spin densities:")
            || trimmed.starts_with("Mulliken atomic spin densities:")
        {
            lines.next_line();
            let mut moments = Vec::new();
            while let Some(row) = lines.peek() {
                let words: Vec<&str> = row.split_whitespace().collect();
                let [_, symbol, .., spin] = words[..] else { break };
                let (true, Some(spin)) =
                    (Element::from_symbol(symbol).is_some(), crate::text::real(spin))
                else {
                    break;
                };
                moments.push(DVec3::new(0.0, 0.0, spin));
                lines.next_line();
            }
            // After a relaxation they come behind a repeat of the atoms.
            match (r.step.energy, r.draft.steps.last_mut()) {
                (None, Some(step)) => step.moments = Some(moments),
                _ => r.step.moments = Some(moments),
            }
        } else if trimmed.starts_with("AtmWgt=") {
            masses.extend(numbers(trimmed.trim_start_matches("AtmWgt=")));
        } else if trimmed.starts_with("Harmonic frequencies (cm**-1)") {
            let at = r.standard.clone().or(r.input.clone()).unwrap_or_default();
            tables.push(Table {
                precise: false,
                at,
                frequencies: Vec::new(),
                displacements: Vec::new(),
            });
        } else if let Some(table) =
            tables.last_mut().filter(|_| trimmed.starts_with("Frequencies --"))
        {
            let values = numbers(trimmed["Frequencies --".len()..].trim_start_matches('-'));
            table.precise = trimmed.starts_with("Frequencies ---");
            let (count, atoms) = (values.len(), table.at.positions.len());
            table.frequencies.extend(values);
            let first = table.displacements.len();
            table.displacements.resize(first + count, vec![DVec3::ZERO; atoms]);
            // Reduced masses, force constants, intensities, then the table.
            while let Some(row) = lines.peek() {
                let row = row.trim_start();
                let done = row.starts_with("Atom") || row.starts_with("Coord Atom");
                if !done && !row.contains("--") {
                    break;
                }
                lines.next_line();
                if done {
                    read_modes(&mut lines, table, first, count);
                    break;
                }
            }
        } else if trimmed.starts_with("Charge =") && charge.is_none() {
            charge = number_after(trimmed, "Charge =");
            multiplicity = number_after(trimmed, "Multiplicity =");
        } else if route.is_empty() && trimmed.starts_with('#') {
            // Wrapped at 70 characters, without regard to words.
            route.push_str(trimmed);
            while let Some(more) = lines.peek().filter(|l| !l.trim_start().starts_with("---")) {
                route.push_str(more.strip_prefix(' ').unwrap_or(more));
                lines.next_line();
            }
        } else if let Some(name) = trimmed.strip_prefix("Standard basis:") {
            if basis.is_empty() {
                // `6-31G(d) (6D, 7F)`.
                let name = name.split(" (").next().unwrap_or("").trim();
                name.clone_into(&mut basis);
            }
        } else if trimmed.starts_with("General basis read from") && basis.is_empty() {
            "read from the input".clone_into(&mut basis);
        } else if trimmed.contains("alpha electrons") && electrons.is_none() {
            let values = numbers(trimmed);
            electrons = Some(values.iter().take(2).sum::<f64>());
        } else if trimmed.starts_with("Solvent  ") && solvent.is_empty() {
            let name = after(trimmed, ":").unwrap_or("");
            name.split(',').next().unwrap_or("").clone_into(&mut solvent);
        } else if trimmed.starts_with("Optimization completed") {
            met = Some(true);
        } else if trimmed.starts_with("Optimization stopped")
            || trimmed.contains("Number of steps exceeded")
        {
            met = Some(false);
        } else if trimmed.starts_with("Normal termination of Gaussian") {
            ending = Ending::Finished;
        } else if trimmed.starts_with("Entering Gaussian System")
            || trimmed.starts_with("Link1:  Proceeding to internal job step")
        {
            ending = Ending::CutShort;
        } else if trimmed.starts_with("Error termination") {
            // The program's part that stopped: `… via Lnk1e in /…/l502.exe at …`.
            let part = trimmed.split_whitespace().find(|w| w.ends_with(".exe"));
            let part = part.and_then(|p| p.rsplit(['/', '\\']).next()).unwrap_or("");
            ending =
                Ending::Failed(format!("error termination in {}", part.trim_end_matches(".exe")));
        } else if r.draft.version.is_none() && trimmed.starts_with("Gaussian ") {
            // `Gaussian 16:  ES64L-G16RevA.03 25-Dec-2016`.
            if let Some((name, rest)) = trimmed["Gaussian ".len()..].split_once(':') {
                let revision = after(rest, "Rev").and_then(|v| v.split_whitespace().next());
                let revision = revision.map(|v| format!(", revision {v}")).unwrap_or_default();
                r.draft.version = Some(format!("{}{revision}", name.trim()));
            }
        }
    }
    r.push();
    if r.draft.steps.is_empty()
        && let Some(at) = r.input.take().or(r.standard.take())
    {
        r.draft.elements = at.elements;
        r.draft.steps.push(Step {
            positions: at.positions,
            lattice: at.lattice,
            ..Step::default()
        });
        let note = "no step was finished; the structure is the one it started from";
        r.draft.warnings.push(note.into());
    }
    let mut draft = r.draft;
    if r.turned {
        let note = "the forces are given along other axes than the atoms and were left out";
        draft.warnings.push(note.into());
    }

    let words = route.to_ascii_lowercase();
    let asks = |name: &str| {
        words.split([' ', ',', '#']).any(|w| {
            w.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(['=', '(']))
        })
    };
    draft.task = if asks("opt") || asks("fopt") || asks("popt") {
        Task::Relaxation
    } else if asks("freq") || !tables.is_empty() {
        Task::Frequencies
    } else if asks("admp") || asks("bomd") {
        Task::Dynamics
    } else if asks("irc") || asks("scan") {
        Task::Relaxation
    } else {
        Task::SinglePoint
    };
    draft.ending = ending;
    draft.converged = match draft.task {
        Task::Relaxation => met,
        _ => draft.steps.last().and_then(|s| s.scf_converged),
    };

    // The last table, but the more precise one where both were asked for.
    let last = tables.pop();
    let precise = tables.pop().filter(|t| {
        t.precise && last.as_ref().is_some_and(|l| l.frequencies.len() == t.frequencies.len())
    });
    if let Some(mut table) = precise.or(last) {
        let atoms = table.at.positions.len();
        // The modes are given along the principal axes, the steps are not.
        if let Some(step) = draft.steps.last()
            && let Some((turn, shift)) = superpose(&table.at.positions, &step.positions)
        {
            table.at.positions.iter_mut().for_each(|p| *p = turn * *p + shift);
            table.displacements.iter_mut().flatten().for_each(|d| *d = turn * *d);
        }
        let masses = match masses.len() >= atoms {
            true => masses[..atoms].to_vec(),
            false => table.at.elements.iter().map(|e| e.mass()).collect(),
        };
        draft.modes = Some(Modes {
            vectors: table.displacements.iter().map(|d| mass_weighted(d, &masses)).collect(),
            frequencies: table.frequencies.iter().map(|f| f * CM_TO_THZ).collect(),
            positions: table.at.positions,
            lattice: table.at.lattice,
            masses,
        });
    }

    draft.set("Method", level);
    draft.set("Basis set", basis);
    draft.set("Route", route);
    draft.set("Charge", charge.map(plain).unwrap_or_default());
    draft.set("Multiplicity", multiplicity.map(plain).unwrap_or_default());
    draft.set("Solvent", solvent);
    draft.set("Electrons", electrons.map(plain).unwrap_or_default());
    Ok(draft)
}

/// The energy of a method beyond the SCF, in hartree, and its name.
fn correlated(line: &str) -> Option<(f64, String)> {
    let value = |mark: &str| number_after(line, mark).filter(|e| *e != 0.0);
    if let Some(e) = value("EUMP2 =") {
        return Some((e, "MP2".to_owned()));
    }
    if let Some(rest) = line.strip_prefix("E2(") {
        // Double hybrids: `E2(B2PLYP) = -0.1D+00 E(B2PLYP) = -0.7D+02`.
        let name = rest.split(')').next()?;
        return Some((value(&format!(" E({name}) ="))?, name.to_owned()));
    }
    for (mark, name) in [
        ("UMP4(SDTQ)=", "MP4"),
        ("UMP4(SDQ)=", "MP4(SDQ)"),
        ("CCSD(T)=", "CCSD(T)"),
        ("QCISD(T)=", "QCISD(T)"),
        ("E(CORR)=", "CCSD"),
        ("E(TD-HF/TD-DFT) =", "TD"),
    ] {
        if let Some(e) = value(mark) {
            return Some((e, name.to_owned()));
        }
    }
    None
}

/// The rows of one block of modes: an atom per line (`Atom AN X Y Z …`) or a
/// coordinate per line (`Coord Atom Element:`).
fn read_modes(lines: &mut Lines, table: &mut Table, first: usize, count: usize) {
    while let Some(row) = lines.peek() {
        let values = numbers(row);
        if table.precise && values.len() == 3 + count {
            let (axis, atom) = (values[0] as usize, values[1] as usize);
            for (mode, value) in values[3..].iter().enumerate() {
                let vector = &mut table.displacements[first + mode];
                if let (1..=3, Some(v)) = (axis, vector.get_mut(atom.wrapping_sub(1))) {
                    v[axis - 1] = *value;
                }
            }
        } else if !table.precise && values.len() == 2 + 3 * count {
            let atom = values[0] as usize;
            for (mode, value) in values[2..].chunks(3).enumerate() {
                let vector = &mut table.displacements[first + mode];
                if let (Some(v), Some(at)) = (vector.get_mut(atom.wrapping_sub(1)), vec3(value)) {
                    *v = at;
                }
            }
        } else {
            break;
        }
        lines.next_line();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_molecule_is_laid_on_itself() {
        let atoms = [
            DVec3::new(0.0, 0.0, 0.117),
            DVec3::new(0.0, 0.757, -0.471),
            DVec3::new(0.3, -0.757, -0.471),
            DVec3::new(1.2, 0.4, 0.9),
        ];
        for (axis, angle) in [(DVec3::X, 0.4), (DVec3::ONE, 2.9), (DVec3::NEG_Z, 3.1)] {
            let turn = DMat3::from_axis_angle(axis.normalize(), angle);
            let shift = DVec3::new(0.5, -2.0, 7.0);
            let moved = atoms.map(|p| turn * p + shift);
            let (t, s) = superpose(&atoms, &moved).unwrap();
            assert!(t.abs_diff_eq(turn, 1e-9), "{t} {turn}");
            assert!(s.abs_diff_eq(shift, 1e-9));
        }
        // A mirror image or another shape is not.
        let mirrored = atoms.map(|p| DVec3::new(-p.x, p.y, p.z));
        assert!(superpose(&atoms, &mirrored).is_none());
        assert!(superpose(&atoms, &atoms.map(|p| 1.1 * p)).is_none());
        // The turn of a linear molecule about itself is open, its axis not.
        let line = [-1.16, 0.0, 1.16].map(|z| DVec3::new(0.0, 0.0, z));
        let (t, _) = superpose(&line, &line.map(|p| DVec3::new(p.z, 0.0, 0.0))).unwrap();
        assert!((t * DVec3::Z).abs_diff_eq(DVec3::X, 1e-9));
    }
}
