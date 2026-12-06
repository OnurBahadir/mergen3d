//! Volume arithmetic: new fields of the shown data made by a formula from
//! its fields and from fields of other files over the same box, such as
//! `A - B - C` for the charge a bond moves. Operands on other grids are
//! interpolated onto the shown data's grid; the result is added to the
//! shown data as a field, kept in projects as its formula and the files it
//! came from.

use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use glam::DVec3;
use mergen3d_core::{Field, FieldStats, Formula, Volume};
use rayon::prelude::*;

use crate::cli::ArithArgs;
use crate::isosurfaces::{FieldChoice, VolumeFile, field_named, same_box};

/// A letter of a formula and the field it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct Operand {
    pub letter: char,
    /// The file it comes from, by index into [`Arithmetic::files`]; `None`:
    /// the shown data.
    pub source: Option<usize>,
    /// The field's name, as [`FieldChoice::name`] gives it.
    pub field: String,
}

/// A field made by a formula, as kept to make it again.
#[derive(Clone, Debug, PartialEq)]
pub struct DerivedField {
    pub name: String,
    pub formula: String,
    pub operands: Vec<Operand>,
}

/// The Volume Arithmetic window's state for one structure.
#[derive(Clone, Debug, Default)]
pub struct Arithmetic {
    /// Files opened for operands.
    pub files: Vec<VolumeFile>,
    /// The operands of the formula being written.
    pub operands: Vec<Operand>,
    pub formula: String,
    /// Name of the field the formula makes.
    pub name: String,
    /// Fields made so far, in the order they were added to the data.
    pub derived: Vec<DerivedField>,
    /// What the last computation said.
    pub note: Option<String>,
}

impl Arithmetic {
    /// The window's state for `volume`: operand A is its first field.
    pub fn for_volume(volume: &Volume) -> Self {
        let field = FieldChoice::Stored(0).name(volume);
        Self {
            operands: vec![Operand { letter: 'A', source: None, field }],
            formula: "A".to_owned(),
            name: "result".to_owned(),
            ..Self::default()
        }
    }

    /// The first letter no operand has yet.
    pub fn next_letter(&self) -> Option<char> {
        ('A'..='Z').find(|l| self.operands.iter().all(|o| o.letter != *l))
    }

    /// The recipe the window describes.
    pub fn draft(&self) -> DerivedField {
        DerivedField {
            name: self.name.trim().to_owned(),
            formula: self.formula.trim().to_owned(),
            operands: self.operands.clone(),
        }
    }

    /// Whether a made field needs file `index`.
    pub fn file_in_use(&self, index: usize) -> bool {
        self.derived.iter().flat_map(|d| &d.operands).any(|o| o.source == Some(index))
    }

    /// Forgets file `index`, which no made field needs.
    pub fn remove_file(&mut self, index: usize) {
        self.files.remove(index);
        let shift = |source: &mut Option<usize>| match *source {
            Some(i) if i == index => *source = None,
            Some(i) if i > index => *source = Some(i - 1),
            _ => {}
        };
        self.operands.iter_mut().for_each(|o| shift(&mut o.source));
        for derived in &mut self.derived {
            derived.operands.iter_mut().for_each(|o| shift(&mut o.source));
        }
    }

    /// Whether a field of the shown data was made here.
    pub fn is_derived(&self, name: &str) -> bool {
        self.derived.iter().any(|d| d.name == name)
    }
}

/// A field made, and what making it took.
#[derive(Debug)]
pub struct Computed {
    pub field: Field,
    pub stats: FieldStats,
    /// Operands interpolated from another grid.
    pub resampled: Vec<char>,
    pub elapsed_ms: f64,
}

/// Makes the field `recipe` describes on the grid of `shown`, from it and
/// from `files`. A name taken by a field of the file itself (not one made
/// here, listed in `derived`) is refused.
pub fn compute(
    recipe: &DerivedField,
    files: &[VolumeFile],
    shown: &Volume,
    derived: &[DerivedField],
) -> Result<Computed> {
    let started = Instant::now();
    let formula = Formula::parse(&recipe.formula).context("the formula cannot be read")?;
    if recipe.name.is_empty() {
        bail!("the new field needs a name");
    }
    let taken = shown.fields.iter().any(|f| f.name == recipe.name)
        && !derived.iter().any(|d| d.name == recipe.name);
    if taken || ["spin up", "spin down"].contains(&recipe.name.as_str()) {
        bail!("the data already has a field named “{}”", recipe.name);
    }
    let mut columns: Vec<std::borrow::Cow<'_, [f32]>> = Vec::new();
    let mut resampled = Vec::new();
    for &letter in formula.variables() {
        let operand = recipe
            .operands
            .iter()
            .find(|o| o.letter == letter)
            .with_context(|| format!("the formula uses {letter}, which stands for no field"))?;
        let (volume, origin) = match operand.source {
            None => (shown, "the open data".to_owned()),
            Some(i) => {
                let file = files.get(i).with_context(|| format!("{letter}: the file is gone"))?;
                (&*file.volume, file.name())
            }
        };
        let choice = field_named(volume, &operand.field)
            .with_context(|| format!("{letter}: {origin} has no field “{}”", operand.field))?;
        if !same_box(shown, volume) {
            bail!("{letter}: the grid of {origin} does not span the open data's box");
        }
        let values = choice.values(volume);
        if volume.dims == shown.dims {
            columns.push(values);
        } else {
            resampled.push(letter);
            columns.push(std::borrow::Cow::Owned(on_grid(shown, volume, &values)));
        }
    }
    let operands: Vec<&[f32]> = columns.iter().map(|c| &**c).collect();
    let values = formula.evaluate(shown.len(), &operands)?;
    let stats = FieldStats::of(&values);
    Ok(Computed {
        field: Field { name: recipe.name.clone(), values },
        stats,
        resampled,
        elapsed_ms: started.elapsed().as_secs_f64() * 1e3,
    })
}

/// `values` (over `other`'s grid, which spans `shown`'s box) at the points
/// of `shown`'s grid, interpolated trilinearly.
fn on_grid(shown: &Volume, other: &Volume, values: &[f32]) -> Vec<f32> {
    let n = shown.intervals().map(|n| n.max(1) as f64);
    let [nx, ny, _] = shown.dims;
    (0..shown.len())
        .into_par_iter()
        .map(|index| {
            let (i, j, k) = (index % nx, (index / nx) % ny, index / (nx * ny));
            let fractional = DVec3::new(i as f64 / n[0], j as f64 / n[1], k as f64 / n[2]);
            other.interpolate(values, fractional)
        })
        .collect()
}

/// `volume` with `field` added, or put in place of the field of its name;
/// returns its index.
pub fn with_field(volume: &Volume, field: Field) -> (Arc<Volume>, usize) {
    let mut volume = volume.clone();
    let index = match volume.fields.iter().position(|f| f.name == field.name) {
        Some(i) => {
            volume.fields[i] = field;
            i
        }
        None => {
            volume.fields.push(field);
            volume.fields.len() - 1
        }
    };
    (Arc::new(volume), index)
}

/// `volume` without field `index` (never its only one).
pub fn without_field(volume: &Volume, index: usize) -> Arc<Volume> {
    let mut volume = volume.clone();
    if volume.fields.len() > 1 && index < volume.fields.len() {
        volume.fields.remove(index);
    }
    Arc::new(volume)
}

/// What `choice` becomes once field `removed` is gone: the first field if
/// it was that one, the same field otherwise.
pub fn after_removal(choice: FieldChoice, removed: usize) -> FieldChoice {
    match choice {
        FieldChoice::Stored(i) if i == removed => FieldChoice::Stored(0),
        FieldChoice::Stored(i) if i > removed => FieldChoice::Stored(i - 1),
        other => other,
    }
}

/// Makes `derived` again over `shown` (a project just opened), in order,
/// so later ones may use earlier ones; returns the data with them and
/// notes on those that failed.
pub fn rebuild(
    shown: &Arc<Volume>,
    files: &[VolumeFile],
    derived: &[DerivedField],
) -> (Arc<Volume>, Vec<DerivedField>, Vec<String>) {
    let mut volume = shown.clone();
    let mut made = Vec::new();
    let mut notes = Vec::new();
    for recipe in derived {
        match compute(recipe, files, &volume, &made) {
            Ok(computed) => {
                volume = with_field(&volume, computed.field).0;
                made.push(recipe.clone());
            }
            Err(error) => {
                notes.push(format!("the field “{}” was not made: {error:#}", recipe.name));
            }
        }
    }
    (volume, made, notes)
}

/// `derived` as a project keeps it.
pub fn recipes_json(derived: &[DerivedField]) -> serde_json::Value {
    let operand = |o: &Operand| serde_json::json!({ "letter": o.letter.to_string(), "file": o.source, "field": o.field });
    derived
        .iter()
        .map(|d| {
            serde_json::json!({
                "name": d.name,
                "formula": d.formula,
                "operands": d.operands.iter().map(operand).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// The fields a project keeps, their files renumbered by `files` (the
/// saved file at each index, as read; `None` if it could not be).
pub fn read_recipes(
    saved: &serde_json::Value,
    files: &[Option<usize>],
    notes: &mut Vec<String>,
) -> Vec<DerivedField> {
    let Some(list) = saved.as_array() else { return Vec::new() };
    let mut derived = Vec::new();
    for entry in list {
        let (Some(name), Some(formula)) = (entry["name"].as_str(), entry["formula"].as_str())
        else {
            notes.push("a field made by a formula has no name or formula".to_owned());
            continue;
        };
        let mut operands = Vec::new();
        for o in entry["operands"].as_array().into_iter().flatten() {
            let letter = o["letter"].as_str().and_then(|l| l.chars().next());
            let (Some(letter), Some(field)) = (letter, o["field"].as_str()) else { continue };
            // A file that could not be read leaves an index past the
            // files, so making the field says the file is gone.
            let source = o["file"]
                .as_u64()
                .map(|k| files.get(k as usize).copied().flatten().unwrap_or(usize::MAX));
            operands.push(Operand { letter, source, field: field.to_owned() });
        }
        derived.push(DerivedField { name: name.to_owned(), formula: formula.to_owned(), operands });
    }
    derived
}

/// Sets up the operands and makes the fields the command line asks for
/// over `shown`; returns the data with them and the window's state.
pub fn apply_args(args: &ArithArgs, shown: &Arc<Volume>) -> Result<(Arc<Volume>, Arithmetic)> {
    let mut state = Arithmetic::for_volume(shown);
    for (letter, file, field) in &args.operands {
        let source = match file {
            None => None,
            Some(path) => {
                let read = mergen3d_io::read_file(path).with_context(|| {
                    format!("--operand {letter}: could not read {}", path.display())
                })?;
                let volume = read.volume.with_context(|| {
                    format!("--operand {letter}: {} holds no volumetric data", path.display())
                })?;
                if !same_box(shown, &volume) {
                    bail!(
                        "--operand {letter}: the grid of {} does not span the open data's box",
                        path.display()
                    );
                }
                state.files.push(VolumeFile {
                    path: path.clone(),
                    volume: Arc::new(volume),
                    bytes: None,
                });
                Some(state.files.len() - 1)
            }
        };
        let volume = source.map_or(&**shown, |k| &*state.files[k].volume);
        let field = field.clone().unwrap_or_else(|| FieldChoice::Stored(0).name(volume));
        state.operands.retain(|o| o.letter != *letter);
        state.operands.push(Operand { letter: *letter, source, field });
    }
    state.operands.sort_by_key(|o| o.letter);
    let mut volume = shown.clone();
    for (name, formula) in &args.formulas {
        let recipe = DerivedField {
            name: name.clone(),
            formula: formula.clone(),
            operands: state.operands.clone(),
        };
        let computed = compute(&recipe, &state.files, &volume, &state.derived)
            .with_context(|| format!("--formula {name}"))?;
        tracing::info!(
            "made the field {name} = {formula}: {} … {} in {:.0} ms",
            computed.stats.min,
            computed.stats.max,
            computed.elapsed_ms
        );
        state.note = Some(format!(
            "{name}: {} … {} {}",
            crate::ui::level_text(f64::from(computed.stats.min)),
            crate::ui::level_text(f64::from(computed.stats.max)),
            shown.quantity.unit()
        ));
        volume = with_field(&volume, computed.field).0;
        match state.derived.iter_mut().find(|d| d.name == *name) {
            Some(old) => *old = recipe,
            None => state.derived.push(recipe),
        }
        state.name.clone_from(name);
        state.formula.clone_from(formula);
    }
    Ok((volume, state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::Quantity;
    use std::path::PathBuf;

    fn cube(n: usize, names: &[&str], f: impl Fn(usize, DVec3) -> f32) -> Volume {
        let edges = [DVec3::X * 4.0, DVec3::Y * 4.0, DVec3::Z * 4.0];
        let mut volume = Volume::new(
            Quantity::ChargeDensity,
            [n; 3],
            DVec3::ZERO,
            edges,
            true,
            names
                .iter()
                .map(|&name| Field { name: name.into(), values: vec![0.0; n * n * n] })
                .collect(),
        )
        .unwrap();
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let p = volume.position([i as i64, j as i64, k as i64]);
                    let index = volume.index([i, j, k]);
                    for (number, field) in volume.fields.iter_mut().enumerate() {
                        field.values[index] = f(number, p);
                    }
                }
            }
        }
        volume
    }

    fn file(volume: Volume) -> VolumeFile {
        VolumeFile { path: PathBuf::from("CHGCAR_part"), volume: Arc::new(volume), bytes: None }
    }

    fn operand(letter: char, source: Option<usize>, field: &str) -> Operand {
        Operand { letter, source, field: field.into() }
    }

    #[test]
    fn differences_of_files_and_fields() {
        let shown = cube(4, &["total", "magnetization"], |f, p| (p.x + 10.0 * f as f64) as f32);
        let part = cube(4, &["total"], |_, p| p.y as f32);
        let recipe = DerivedField {
            name: "difference".into(),
            formula: "A - B - 2*C".into(),
            operands: vec![
                operand('A', None, "total"),
                operand('B', Some(0), "total"),
                operand('C', None, "up"),
            ],
        };
        let computed = compute(&recipe, &[file(part)], &shown, &[]).unwrap();
        assert!(computed.resampled.is_empty());
        let at = |p: [usize; 3]| computed.field.values[shown.index(p)];
        // Spin up is (total + magnetization) / 2 = x + 5.
        let expect = |[i, j, _]: [usize; 3]| i as f32 - j as f32 - 2.0 * (i as f32 + 5.0);
        for p in [[0, 0, 0], [1, 2, 3], [3, 1, 0]] {
            assert!((at(p) - expect(p)).abs() < 1e-5, "{p:?}");
        }
        let (volume, index) = with_field(&shown, computed.field);
        assert_eq!((index, volume.fields.len()), (2, 3));
        assert_eq!(field_named(&volume, "difference"), Some(FieldChoice::Stored(2)));
        let fewer = without_field(&volume, 1);
        assert_eq!(
            fewer.fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["total", "difference"]
        );
        assert_eq!(after_removal(FieldChoice::Stored(2), 1), FieldChoice::Stored(1));
        assert_eq!(after_removal(FieldChoice::Stored(1), 1), FieldChoice::Stored(0));
        assert_eq!(after_removal(FieldChoice::SpinUp, 1), FieldChoice::SpinUp);
    }

    #[test]
    fn other_grids_are_interpolated() {
        // A linear ramp along x, periodic: exact between points, except
        // where it wraps from the last point to the first.
        let shown = cube(8, &["total"], |_, _| 0.0);
        let coarse = cube(4, &["total"], |_, p| p.x as f32);
        let recipe = DerivedField {
            name: "ramp".into(),
            formula: "B".into(),
            operands: vec![operand('B', Some(0), "total")],
        };
        let computed = compute(&recipe, &[file(coarse)], &shown, &[]).unwrap();
        assert_eq!(computed.resampled, ['B']);
        for i in 0..7 {
            let v = computed.field.values[shown.index([i, 3, 5])];
            assert!((v - 0.5 * i as f32).abs() < 1e-5, "{i}: {v}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        let shown = cube(4, &["total"], |_, _| 1.0);
        let elsewhere = Volume { origin: DVec3::X, ..cube(4, &["total"], |_, _| 1.0) };
        let files = [file(elsewhere)];
        let error = |name: &str, formula: &str, operands: Vec<Operand>| {
            let recipe = DerivedField { name: name.into(), formula: formula.into(), operands };
            format!("{:#}", compute(&recipe, &files, &shown, &[]).unwrap_err())
        };
        let a = || vec![operand('A', None, "total")];
        assert!(error("x", "A +", a()).contains("cannot be read"));
        assert!(error("", "A", a()).contains("needs a name"));
        assert!(error("total", "A", a()).contains("already has a field"));
        assert!(error("x", "A - B", a()).contains("B, which stands for no field"));
        assert!(error("x", "A", vec![operand('A', None, "charge")]).contains("no field “charge”"));
        assert!(error("x", "B", vec![operand('B', Some(0), "total")]).contains("box"));
        assert!(error("x", "B", vec![operand('B', Some(3), "total")]).contains("gone"));
    }

    #[test]
    fn made_fields_are_made_again_in_order() {
        let shown = Arc::new(cube(4, &["total"], |_, p| p.z as f32));
        let first = DerivedField {
            name: "double".into(),
            formula: "2*A".into(),
            operands: vec![operand('A', None, "total")],
        };
        let second = DerivedField {
            name: "quadruple".into(),
            formula: "D + D".into(),
            operands: vec![operand('D', None, "double")],
        };
        let broken = DerivedField {
            name: "broken".into(),
            formula: "B".into(),
            operands: vec![operand('B', Some(0), "total")],
        };
        let (volume, made, notes) = rebuild(&shown, &[], &[first, second, broken]);
        assert_eq!(made.len(), 2);
        assert_eq!(notes.len(), 1);
        let index = volume.index([0, 0, 3]);
        assert_eq!(volume.fields[2].values[index], 12.0);
        // Making a field again replaces it.
        let mut state = Arithmetic::for_volume(&volume);
        state.derived = made;
        let again = DerivedField { formula: "3*A".into(), ..state.derived[0].clone() };
        let computed = compute(&again, &[], &volume, &state.derived).unwrap();
        let (volume, index) = with_field(&volume, computed.field);
        assert_eq!((index, volume.fields.len()), (1, 3));
        assert_eq!(state.next_letter(), Some('B'));
    }
}
