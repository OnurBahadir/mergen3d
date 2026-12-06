//! Integrals of volumetric data over spheres around atoms or points: the
//! charge or moment near each atom, or the field's content near a point.

use std::time::Instant;

use glam::DVec3;
use mergen3d_core::{Element, Quantity, Structure, Volume};
use rayon::prelude::*;

use crate::cli::{IntegrateArgs, IntegrateOver};
use crate::isosurfaces::{FieldChoice, spin_pair};

/// What the spheres are centered on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Centers {
    /// Every atom of the structure (the unit cell's, for a crystal).
    #[default]
    Cell,
    /// The atoms selected in the 3D view.
    Selected,
    /// A point given in fractional coordinates of the data's box.
    Point,
}

impl Centers {
    pub const ALL: [Self; 3] = [Self::Cell, Self::Selected, Self::Point];

    pub fn name(self) -> &'static str {
        match self {
            Self::Cell => "Atoms in the cell",
            Self::Selected => "Selected atoms",
            Self::Point => "A point",
        }
    }

    /// For command lines and project files.
    pub fn key(self) -> &'static str {
        match self {
            Self::Cell => "cell",
            Self::Selected => "selected",
            Self::Point => "point",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }
}

/// A sphere to integrate over.
#[derive(Clone, Debug, PartialEq)]
pub struct Center {
    /// Site label, element symbol or "point".
    pub label: String,
    /// The atom's number in the structure, from 1.
    pub number: Option<usize>,
    /// Cartesian, Å.
    pub position: DVec3,
    /// Å.
    pub radius: f64,
}

/// One sphere's integrals.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub center: Center,
    /// The center in fractional coordinates of the data's box.
    pub fractional: DVec3,
    /// One per column.
    pub values: Vec<f64>,
    /// The sphere's volume inside the data, Å³.
    pub volume: f64,
}

/// Integrals of every field over a set of spheres.
#[derive(Clone, Debug, PartialEq)]
pub struct IntegralTable {
    /// Field name and the unit of its integral.
    pub columns: Vec<(String, &'static str)>,
    pub rows: Vec<Row>,
    /// Each field's integral over the whole box.
    pub totals: Vec<f64>,
    /// Å³.
    pub box_volume: f64,
    /// The box is a periodic cell.
    pub periodic: bool,
    pub elapsed_ms: f64,
}

impl IntegralTable {
    /// Sums of the rows' values per column, and of their volumes. A sum
    /// that cancels to rounding noise (moments of an antiferromagnet) is 0.
    pub fn sums(&self) -> (Vec<f64>, f64) {
        let mut sums = vec![0.0; self.columns.len()];
        let mut sizes = vec![0.0; self.columns.len()];
        for row in &self.rows {
            for ((s, size), v) in sums.iter_mut().zip(&mut sizes).zip(&row.values) {
                *s += v;
                *size += v.abs();
            }
        }
        for (s, size) in sums.iter_mut().zip(sizes) {
            if s.abs() <= 1e-9 * size {
                *s = 0.0;
            }
        }
        (sums, self.rows.iter().map(|r| r.volume).sum())
    }

    /// Tab-separated text with a header, for the clipboard or a file.
    pub fn text(&self) -> String {
        let mut out = String::from("#\tlabel\tx\ty\tz\tr (Å)");
        for (name, unit) in &self.columns {
            out.push_str(&format!("\t{name} ({unit})"));
        }
        out.push_str("\tV (Å³)\n");
        for row in &self.rows {
            let number = row.center.number.map_or_else(String::new, |n| n.to_string());
            let f = row.fractional;
            out.push_str(&format!(
                "{number}\t{}\t{:.6}\t{:.6}\t{:.6}\t{:.4}",
                row.center.label, f.x, f.y, f.z, row.center.radius
            ));
            for v in &row.values {
                out.push_str(&format!("\t{v:.6}"));
            }
            out.push_str(&format!("\t{:.4}\n", row.volume));
        }
        let (sums, volume) = self.sums();
        out.push_str("\tsum of spheres\t\t\t\t");
        for v in &sums {
            out.push_str(&format!("\t{v:.6}"));
        }
        out.push_str(&format!("\t{volume:.4}\n"));
        out.push_str(if self.periodic { "\tcell\t\t\t\t" } else { "\tbox\t\t\t\t" });
        for v in &self.totals {
            out.push_str(&format!("\t{v:.6}"));
        }
        out.push_str(&format!("\t{:.4}\n", self.box_volume));
        out
    }
}

/// The Sphere Integrals window's settings and last result.
#[derive(Clone, Debug, PartialEq)]
pub struct Integrals {
    pub centers: Centers,
    /// Fractional coordinates of the data's box.
    pub point: [f64; 3],
    /// Å.
    pub point_radius: f64,
    /// Sphere radius per element of the structure, Å.
    pub radii: Vec<(Element, f64)>,
    /// Atoms of the structure.
    pub atoms: usize,
    pub table: Option<IntegralTable>,
    pub note: Option<String>,
}

impl Default for Integrals {
    fn default() -> Self {
        Self {
            centers: Centers::Cell,
            point: [0.5; 3],
            point_radius: 1.0,
            radii: Vec::new(),
            atoms: 0,
            table: None,
            note: None,
        }
    }
}

impl Integrals {
    /// Covalent radii for the structure's elements.
    pub fn for_structure(structure: &Structure) -> Self {
        let mut elements = structure.atoms.elements().to_vec();
        elements.sort_unstable();
        elements.dedup();
        Self {
            radii: elements.into_iter().map(|e| (e, default_radius(e))).collect(),
            atoms: structure.atoms.len(),
            ..Self::default()
        }
    }

    /// The sphere radius for atoms of `element`, Å.
    pub fn radius(&self, element: Element) -> f64 {
        self.radii
            .iter()
            .find(|(e, _)| *e == element)
            .map_or_else(|| default_radius(element), |r| r.1)
    }

    /// Sets the radius of `element`; false if the structure has none.
    pub fn set_radius(&mut self, element: Element, radius: f64) -> bool {
        match self.radii.iter_mut().find(|(e, _)| *e == element) {
            Some(entry) => {
                entry.1 = radius.max(0.0);
                true
            }
            None => false,
        }
    }
}

/// An element's covalent radius, or 1 Å if it has none.
pub fn default_radius(element: Element) -> f64 {
    element.covalent_radius().map_or(1.0, f64::from)
}

/// Spheres around each atom of `structure`.
pub fn atom_centers(structure: &Structure, settings: &Integrals) -> Vec<Center> {
    let atoms = &structure.atoms;
    (0..atoms.len())
        .map(|a| {
            let element = atoms.elements()[a];
            let site = atoms.sites()[a] as usize;
            let label = match structure.sites.get(site) {
                Some(site) if !site.label.is_empty() => site.label.clone(),
                _ => element.symbol().to_owned(),
            };
            Center {
                label,
                number: Some(a + 1),
                position: atoms.positions()[a],
                radius: settings.radius(element),
            }
        })
        .collect()
}

/// The sphere around the point the settings give.
pub fn point_center(volume: &Volume, settings: &Integrals) -> Center {
    let [x, y, z] = settings.point;
    Center {
        label: "point".to_owned(),
        number: None,
        position: volume.origin + volume.matrix() * DVec3::new(x, y, z),
        radius: settings.point_radius.max(0.0),
    }
}

/// The unit of a field's integral over a volume.
pub fn unit(volume: &Volume, choice: FieldChoice) -> &'static str {
    let name = choice.name(volume);
    match volume.quantity {
        Quantity::ChargeDensity if name.starts_with("magnetization") || name.starts_with("m_") => {
            "μB"
        }
        Quantity::ChargeDensity => "e",
        Quantity::Potential => "eV·Å³",
        Quantity::Elf | Quantity::Orbital | Quantity::Other => "Å³",
    }
}

/// Integrals of every field of `volume` (spin up and down too, if it has
/// them) over each sphere, and over the whole box.
pub fn integrate(volume: &Volume, centers: &[Center]) -> IntegralTable {
    let start = Instant::now();
    let stored: Vec<&[f32]> = volume.fields.iter().map(|f| f.values.as_slice()).collect();
    let choices = FieldChoice::all(volume);
    let spin = spin_pair(volume);
    // Integrals are linear: spin up and down follow from the total's and
    // the magnetization's.
    let expand = |sums: &[f64]| -> Vec<f64> {
        choices
            .iter()
            .map(|c| match (c, spin) {
                (FieldChoice::Stored(i), _) => sums[*i],
                (FieldChoice::SpinUp, Some((t, m))) => 0.5 * (sums[t] + sums[m]),
                (FieldChoice::SpinDown, Some((t, m))) => 0.5 * (sums[t] - sums[m]),
                _ => f64::NAN,
            })
            .collect()
    };
    let rows = centers
        .par_iter()
        .map(|center| {
            let s = volume.sphere_integrals(&stored, center.position, center.radius);
            Row {
                center: center.clone(),
                fractional: volume.to_fractional(center.position),
                values: expand(&s.integrals),
                volume: s.volume,
            }
        })
        .collect();
    let totals: Vec<f64> = stored.iter().map(|v| volume.box_integral(v)).collect();
    IntegralTable {
        columns: choices.iter().map(|&c| (c.name(volume), unit(volume, c))).collect(),
        rows,
        totals: expand(&totals),
        box_volume: volume.box_volume().abs(),
        periodic: volume.periodic,
        elapsed_ms: start.elapsed().as_secs_f64() * 1e3,
    }
}

/// Integrates as the command line asks: the window's settings with the
/// table, or `None` if it asks for nothing.
pub fn apply_args(
    args: &IntegrateArgs,
    structure: &Structure,
    volume: &Volume,
) -> Option<Integrals> {
    let over = args.over?;
    let mut settings = Integrals::for_structure(structure);
    for &(element, radius) in &args.radii {
        if !settings.set_radius(element, radius) {
            tracing::warn!("--radii: the structure has no {}", element.symbol());
        }
    }
    let centers = match over {
        IntegrateOver::Atoms => {
            settings.centers = Centers::Cell;
            atom_centers(structure, &settings)
        }
        IntegrateOver::Point(point, radius) => {
            settings.centers = Centers::Point;
            settings.point = point;
            if let Some(radius) = radius {
                settings.point_radius = radius;
            }
            vec![point_center(volume, &settings)]
        }
    };
    settings.table = Some(integrate(volume, &centers));
    Some(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_core::{Field, Lattice, Site};

    /// A 4 Å cubic cell with an atom at its center and a Gaussian of 2
    /// electrons (total) and 1 μB (magnetization) on it.
    fn cell() -> (Structure, Volume) {
        let lattice = Lattice::new(DVec3::X * 4.0, DVec3::Y * 4.0, DVec3::Z * 4.0).unwrap();
        let mut structure = Structure::crystal("Fe", lattice);
        let site = structure.add_site(Site::new("Fe1", Element::from_symbol("Fe").unwrap()));
        structure.push_atom(DVec3::splat(2.0), site);
        let n = 40;
        let sigma: f64 = 0.3;
        let norm = (2.0 * std::f64::consts::PI).powf(1.5) * sigma.powi(3);
        let mut total = Vec::with_capacity(n * n * n);
        for k in 0..n {
            for j in 0..n {
                for i in 0..n {
                    let p = DVec3::new(i as f64, j as f64, k as f64) * (4.0 / n as f64);
                    let r2 = (p - DVec3::splat(2.0)).length_squared();
                    total.push((2.0 * (-r2 / (2.0 * sigma * sigma)).exp() / norm) as f32);
                }
            }
        }
        let magnetization = total.iter().map(|v| 0.5 * v).collect();
        let volume = Volume {
            origin: DVec3::ZERO,
            edges: [DVec3::X * 4.0, DVec3::Y * 4.0, DVec3::Z * 4.0],
            dims: [n; 3],
            periodic: true,
            quantity: Quantity::ChargeDensity,
            fields: vec![
                Field { name: "total".into(), values: total },
                Field { name: "magnetization".into(), values: magnetization },
            ],
        };
        (structure, volume)
    }

    #[test]
    fn charge_and_moment_around_atoms() {
        let (structure, volume) = cell();
        let mut settings = Integrals::for_structure(&structure);
        assert_eq!(settings.radii.len(), 1);
        assert!(settings.set_radius(Element::from_symbol("Fe").unwrap(), 1.5));
        let centers = atom_centers(&structure, &settings);
        assert_eq!(centers[0].label, "Fe1");
        assert_eq!(centers[0].number, Some(1));
        let table = integrate(&volume, &centers);
        let names: Vec<&str> = table.columns.iter().map(|c| c.0.as_str()).collect();
        assert_eq!(names, ["total", "magnetization", "spin up", "spin down"]);
        assert_eq!(table.columns[1].1, "μB");
        let row = &table.rows[0];
        // 5σ holds all of the Gaussian.
        assert!((row.values[0] - 2.0).abs() < 1e-3, "{row:?}");
        assert!((row.values[1] - 1.0).abs() < 1e-3);
        assert!((row.values[2] - 1.5).abs() < 1e-3);
        assert!((row.values[3] - 0.5).abs() < 1e-3);
        assert!((table.totals[0] - 2.0).abs() < 1e-3);
        assert!((table.box_volume - 64.0).abs() < 1e-9);
        // A point sphere away from the atom holds almost nothing.
        settings.point = [0.0; 3];
        let point = integrate(&volume, &[point_center(&volume, &settings)]);
        assert!(point.rows[0].values[0].abs() < 1e-6);
        let text = table.text();
        assert!(text.starts_with("#\tlabel\tx\ty\tz\tr (Å)\ttotal (e)\tmagnetization (μB)"));
        assert_eq!(text.lines().count(), 4);
    }
}
