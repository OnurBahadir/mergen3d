//! VASP POSCAR / CONTCAR (VASP 4 and 5 layouts).

use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Column, ColumnData, Element, Lattice, Structure, Volume};

use crate::columns::SELECTIVE_DYNAMICS;
use crate::text::{ElementSites, Lines, logical, one_line, real};
use crate::volume::VaspKind;
use crate::{Format, ReadError, WriteError};

pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    Ok(vec![read_parts(text, warnings)?.0])
}

/// The structure and, for CHGCAR-like files, the grids after it.
pub fn read_with_grids(
    text: &str,
    kind: VaspKind,
    warnings: &mut Vec<String>,
) -> Result<(Structure, Option<Volume>), ReadError> {
    let (structure, rest) = read_parts(text, warnings)?;
    let Some(lattice) = structure.lattice else { return Ok((structure, None)) };
    let volume = crate::volume::read_vasp_grids(rest, &lattice, kind, warnings)?;
    Ok((structure, volume))
}

/// The structure and the text after its atom positions.
pub(crate) fn read_parts<'a>(
    text: &'a str,
    warnings: &mut Vec<String>,
) -> Result<(Structure, &'a str), ReadError> {
    let mut lines = Lines::new(text);
    let title = lines.expect("the title line")?.trim().to_owned();

    let (lattice, stretch) = read_cell(&mut lines)?;

    // VASP 5 has a line of species names before the counts; VASP 4 does not.
    let mut line = lines.expect("the atom counts")?;
    let mut names: Option<Vec<String>> = None;
    if line.split_whitespace().next().is_some_and(|t| t.parse::<f64>().is_err()) {
        names = Some(line.split_whitespace().map(str::to_owned).collect());
        line = lines.expect("the atom counts")?;
    }
    let counts: Vec<usize> = line
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| lines.error("the atom counts must be whole numbers"))?;
    if counts.is_empty() {
        return Err(lines.error("no atom counts"));
    }
    if let Some(names) = &names
        && names.len() != counts.len()
    {
        return Err(lines.error(format!(
            "{} species names but {} atom counts",
            names.len(),
            counts.len()
        )));
    }
    let total: usize = counts.iter().sum();

    let mut line = lines.expect("the coordinate mode")?;
    let selective = line.trim_start().starts_with(['s', 'S']);
    if selective {
        line = lines.expect("the coordinate mode")?;
    }
    let cartesian = line.trim_start().starts_with(['c', 'C', 'k', 'K']);

    let mut positions = Vec::with_capacity(total);
    let mut flags = Vec::with_capacity(if selective { 3 * total } else { 0 });
    let mut trailing_labels = Vec::new();
    for _ in 0..total {
        let line = lines.expect("an atom position")?;
        let mut tokens = line.split_whitespace();
        let mut xyz = [0.0; 3];
        for value in &mut xyz {
            *value = tokens
                .next()
                .and_then(real)
                .ok_or_else(|| lines.error("an atom position needs three numbers"))?;
        }
        let xyz = DVec3::from_array(xyz);
        positions.push(if cartesian { xyz * stretch } else { lattice.to_cartesian(xyz) });
        if selective {
            for _ in 0..3 {
                let flag = tokens.next().and_then(logical);
                flags.push(flag.ok_or_else(|| {
                    lines.error("selective dynamics needs T or F for x, y and z")
                })?);
            }
        }
        trailing_labels.push(tokens.next().map(str::to_owned));
    }
    let rest = lines.rest();

    let species = species(names, &counts, &title, &trailing_labels, warnings)?;
    let mut structure = Structure::crystal(title, lattice);
    let mut sites = ElementSites::default();
    let mut atom = 0;
    for (&element, &count) in species.iter().zip(&counts) {
        let site = sites.get(&mut structure, element, 1.0);
        for _ in 0..count {
            structure.push_atom(positions[atom], site);
            atom += 1;
        }
    }
    if selective {
        structure.columns.push(Column {
            name: SELECTIVE_DYNAMICS.into(),
            data: ColumnData::Logical { width: 3, values: flags },
        });
    }
    Ok((structure, rest))
}

/// The scale line and the three lattice vectors after the title; also how
/// Cartesian positions are stretched.
pub(crate) fn read_cell(lines: &mut Lines) -> Result<(Lattice, DVec3), ReadError> {
    let scale_line = lines.expect("the scale factor")?;
    let scales: Vec<f64> = scale_line.split_whitespace().map_while(real).take(3).collect();
    if scales.is_empty() || scales.len() == 2 {
        return Err(lines.error("expected one scale factor, or three (x, y, z)"));
    }

    let mut vectors = [DVec3::ZERO; 3];
    for (i, vector) in vectors.iter_mut().enumerate() {
        let line = lines.expect("a lattice vector")?;
        *vector = three_numbers(line)
            .ok_or_else(|| lines.error(format!("lattice vector {} needs three numbers", i + 1)))?;
    }
    // A negative scale is the cell volume; three scales stretch x, y and z.
    let stretch = match scales[..] {
        [s] if s < 0.0 => {
            let volume = vectors[0].dot(vectors[1].cross(vectors[2])).abs();
            DVec3::splat((-s / volume).cbrt())
        }
        [s] => DVec3::splat(s),
        [x, y, z] => DVec3::new(x, y, z),
        _ => unreachable!("checked above"),
    };
    for vector in &mut vectors {
        *vector *= stretch;
    }
    let lattice = Lattice::new(vectors[0], vectors[1], vectors[2])
        .map_err(|e| lines.error(format!("the cell is invalid: {e}")))?;
    Ok((lattice, stretch))
}

/// Species names from the VASP 5 line, else (VASP 4) from the title or the
/// labels after the first coordinates of each group.
fn species(
    names: Option<Vec<String>>,
    counts: &[usize],
    title: &str,
    trailing_labels: &[Option<String>],
    warnings: &mut Vec<String>,
) -> Result<Vec<Element>, ReadError> {
    if let Some(names) = names {
        return names
            .iter()
            .map(|n| {
                potcar_element(n).ok_or_else(|| ReadError::parse(format!("unknown species {n:?}")))
            })
            .collect();
    }
    let from_title: Option<Vec<Element>> = title.split_whitespace().map(potcar_element).collect();
    if let Some(elements) = from_title.filter(|e| e.len() == counts.len()) {
        warnings.push("no species line (VASP 4); took the species from the title".into());
        return Ok(elements);
    }
    let mut first = 0;
    let mut from_labels = Vec::with_capacity(counts.len());
    for &count in counts {
        let label = trailing_labels.get(first).cloned().flatten();
        from_labels.push(label.as_deref().and_then(potcar_element));
        first += count;
    }
    if let Some(elements) = from_labels.into_iter().collect::<Option<Vec<_>>>() {
        warnings.push("no species line (VASP 4); took the species from the atom labels".into());
        return Ok(elements);
    }
    warnings.push(
        "no species line (VASP 4) and no species in the title; atoms are shown as dummies".into(),
    );
    Ok(vec![Element::DUMMY; counts.len()])
}

/// `Fe`, `Fe_pv`, `Fe/2c0d…` (VASP 6 POTCAR hashes) → iron.
fn potcar_element(name: &str) -> Option<Element> {
    let symbol = name.split(['_', '/', '.']).next()?;
    Element::from_symbol(symbol)
}

fn three_numbers(line: &str) -> Option<DVec3> {
    let mut tokens = line.split_whitespace().map(real);
    Some(DVec3::new(tokens.next()??, tokens.next()??, tokens.next()??))
}

/// Writes one structure. Atoms keep their order: consecutive atoms of one
/// element form a group, so an element may appear in more than one group.
pub fn write(structures: &[Structure]) -> Result<String, WriteError> {
    let [structure] = structures else {
        return Err(WriteError::Unsupported {
            format: Format::Poscar,
            what: "more than one structure".into(),
        });
    };
    let lattice = structure.lattice.ok_or(WriteError::NeedsLattice("POSCAR"))?;
    if structure.atoms.occupancies().iter().any(|&o| o < 1.0) {
        return Err(WriteError::Unsupported {
            format: Format::Poscar,
            what: "partially occupied sites".into(),
        });
    }
    let elements = structure.atoms.elements();
    let mut groups: Vec<(Element, usize)> = Vec::new();
    for &element in elements {
        match groups.last_mut() {
            Some((last, count)) if *last == element => *count += 1,
            _ => groups.push((element, 1)),
        }
    }

    let mut out = String::new();
    let title = one_line(&structure.title);
    let _ = writeln!(out, "{}", if title.is_empty() { structure.formula() } else { title });
    out.push_str("   1.0\n");
    for vector in lattice.vectors() {
        let _ = writeln!(out, " {:>21.16} {:>21.16} {:>21.16}", vector.x, vector.y, vector.z);
    }
    for (element, _) in &groups {
        let _ = write!(out, " {:>4}", element.symbol());
    }
    out.push('\n');
    for (_, count) in &groups {
        let _ = write!(out, " {count:>4}");
    }
    out.push('\n');

    let flags = match structure.column(SELECTIVE_DYNAMICS).map(|c| &c.data) {
        Some(ColumnData::Logical { width: 3, values }) => Some(values),
        _ => None,
    };
    if flags.is_some() {
        out.push_str("Selective dynamics\n");
    }
    out.push_str("Direct\n");
    for (i, &position) in structure.atoms.positions().iter().enumerate() {
        let f = lattice.to_fractional(position);
        let _ = write!(out, " {:>20.16} {:>20.16} {:>20.16}", f.x, f.y, f.z);
        if let Some(flags) = flags {
            for &flag in &flags[3 * i..3 * i + 3] {
                out.push_str(if flag { "   T" } else { "   F" });
            }
        }
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VASP5: &str = "\
SrTiO3 cubic
   1.0
     3.905 0.0 0.0
     0.0 3.905 0.0
     0.0 0.0 3.905
   Sr   Ti   O
    1    1    3
Selective dynamics
Direct
  0.0 0.0 0.0 F F F
  0.5 0.5 0.5 T T T
  0.0 0.5 0.5 T T F
  0.5 0.0 0.5 T T F
  0.5 0.5 0.0 T T F

  0.0 0.0 0.0
";

    #[test]
    fn vasp5_with_selective_dynamics() {
        let s = read(VASP5, &mut Vec::new()).unwrap().remove(0);
        assert_eq!(s.title, "SrTiO3 cubic");
        assert_eq!(s.atoms.len(), 5);
        assert_eq!(s.formula(), "O3SrTi");
        assert!((s.atoms.positions()[1] - DVec3::splat(1.9525)).length() < 1e-12);
        let Some(ColumnData::Logical { values, .. }) =
            s.column(SELECTIVE_DYNAMICS).map(|c| &c.data)
        else {
            panic!("no selective dynamics");
        };
        assert_eq!(&values[6..9], &[true, true, false]);
        s.validate().unwrap();
    }

    #[test]
    fn written_poscar_reads_back() {
        let original = read(VASP5, &mut Vec::new()).unwrap();
        let text = write(&original).unwrap();
        let again = read(&text, &mut Vec::new()).unwrap().remove(0);
        assert_eq!(again.formula(), original[0].formula());
        for (p, q) in original[0].atoms.positions().iter().zip(again.atoms.positions()) {
            assert!(p.distance(*q) < 1e-12);
        }
        assert_eq!(again.column(SELECTIVE_DYNAMICS), original[0].column(SELECTIVE_DYNAMICS));
    }

    #[test]
    fn vasp4_negative_scale_and_cartesian() {
        let text = "\
Si
  -40.0
  2.0 0.0 0.0
  0.0 2.0 0.0
  0.0 0.0 2.0
  2
Cartesian
  0.0 0.0 0.0
  1.0 1.0 1.0
";
        let mut warnings = Vec::new();
        let s = read(text, &mut warnings).unwrap().remove(0);
        let lattice = s.lattice.unwrap();
        assert!((lattice.volume() - 40.0).abs() < 1e-9);
        assert_eq!(s.atoms.elements()[0], Element::from_symbol("Si").unwrap());
        let expected = (40.0_f64 / 8.0).cbrt();
        assert!((s.atoms.positions()[1].x - expected).abs() < 1e-12);
        assert!(warnings[0].contains("title"));
    }

    #[test]
    fn interleaved_elements_keep_their_order() {
        let text = "\
mixed
1
4 0 0
0 4 0
0 0 4
O Fe O
1 1 1
Direct
0 0 0
0.5 0.5 0.5
0.25 0.25 0.25
";
        let s = read(text, &mut Vec::new()).unwrap();
        let written = write(&s).unwrap();
        assert!(written.contains("    O   Fe    O"), "{written}");
        assert_eq!(potcar_element("Fe_pv/2c0d"), Element::from_symbol("Fe"));
    }
}
