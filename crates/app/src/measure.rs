//! Distances, angles and dihedral angles measured between atoms. They stay
//! in the scene as dashed lines with their values until removed.

use glam::DVec3;
#[cfg(test)]
use mergen3d_core::Structure;
use mergen3d_core::display::DisplayModel;
use mergen3d_render::LineInstance;

/// What is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureKind {
    Distance,
    Angle,
    Dihedral,
}

impl MeasureKind {
    /// What `n` atoms measure: a distance, an angle or a dihedral angle.
    pub fn with_atoms(n: usize) -> Option<Self> {
        [Self::Distance, Self::Angle, Self::Dihedral].into_iter().find(|k| k.atoms() == n)
    }

    /// Atoms it takes.
    pub fn atoms(self) -> usize {
        match self {
            Self::Distance => 2,
            Self::Angle => 3,
            Self::Dihedral => 4,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Distance => "Distance",
            Self::Angle => "Angle",
            Self::Dihedral => "Dihedral",
        }
    }

    /// The value for the atoms at `points` (Å or degrees).
    pub fn value(self, points: &[DVec3]) -> f64 {
        match (self, points) {
            (Self::Distance, [a, b]) => a.distance(*b),
            (Self::Angle, [a, b, c]) => angle(*a, *b, *c),
            (Self::Dihedral, [a, b, c, d]) => dihedral(*a, *b, *c, *d),
            _ => f64::NAN,
        }
    }

    /// `2.105 Å`, `109.47°`.
    pub fn text(self, value: f64) -> String {
        match self {
            Self::Distance => format!("{value:.3} Å"),
            Self::Angle | Self::Dihedral => format!("{value:.2}°"),
        }
    }
}

/// An atom at one lattice image, as a drawn sphere shows it. Measurements
/// keep these, so they outlive rebuilds of the drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AtomImage {
    pub atom: u32,
    pub image: [i16; 3],
}

impl AtomImage {
    /// The atom and image a drawn sphere shows.
    pub fn of_sphere(display: &DisplayModel, sphere: u32) -> Option<Self> {
        let s = display.spheres.get(sphere as usize)?;
        Some(Self { atom: s.atom, image: s.image })
    }

    /// Cartesian position (Å) in a structure of one phase (see
    /// [`crate::scene::Scene::image_position`] for several).
    #[cfg(test)]
    pub fn position(self, structure: &Structure) -> Option<DVec3> {
        let stored = *structure.atoms.positions().get(self.atom as usize)?;
        let shift = structure
            .lattice
            .map_or(DVec3::ZERO, |l| l.to_cartesian(DVec3::from(self.image.map(f64::from))));
        Some(stored + shift)
    }
}

/// One measurement kept in the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    pub kind: MeasureKind,
    pub atoms: Vec<AtomImage>,
    /// Site labels in pick order, e.g. `Ti1 – O1 – Ti1`.
    pub label: String,
    /// Å or degrees.
    pub value: f64,
}

impl Measurement {
    /// Measures the atoms of `spheres`, in pick order, at the positions
    /// `position` gives (see [`AtomImage::position`]); `None` unless they
    /// are as many as `kind` takes, all drawn and all different.
    pub fn new(
        kind: MeasureKind,
        spheres: &[u32],
        position: impl Fn(AtomImage) -> Option<DVec3>,
        display: &DisplayModel,
        label: impl Fn(u32) -> String,
    ) -> Option<Self> {
        if spheres.len() != kind.atoms() {
            return None;
        }
        let atoms: Option<Vec<AtomImage>> =
            spheres.iter().map(|&s| AtomImage::of_sphere(display, s)).collect();
        let atoms = atoms?;
        if atoms.iter().enumerate().any(|(i, a)| atoms[..i].contains(a)) {
            return None;
        }
        let points: Option<Vec<DVec3>> = atoms.iter().map(|&a| position(a)).collect();
        let value = kind.value(&points?);
        let label = spheres.iter().map(|&s| label(s)).collect::<Vec<_>>().join(" – ");
        Some(Self { kind, atoms, label, value })
    }

    pub fn text(&self) -> String {
        self.kind.text(self.value)
    }

    /// Positions of the atoms, in pick order, from `position`.
    pub fn points(&self, position: impl Fn(AtomImage) -> Option<DVec3>) -> Option<Vec<DVec3>> {
        self.atoms.iter().map(|&a| position(a)).collect()
    }
}

/// Which measurements have all their atoms drawn: one pass over the
/// drawing, so a boundary that no longer holds an atom hides its
/// measurements until it does again.
pub fn drawn(measurements: &[Measurement], display: &DisplayModel) -> Vec<bool> {
    let needed: std::collections::HashSet<AtomImage> =
        measurements.iter().flat_map(|m| m.atoms.iter().copied()).collect();
    if needed.is_empty() {
        return vec![true; measurements.len()];
    }
    let mut found = std::collections::HashSet::with_capacity(needed.len());
    for sphere in &display.spheres {
        let atom = AtomImage { atom: sphere.atom, image: sphere.image };
        if needed.contains(&atom) {
            found.insert(atom);
        }
    }
    measurements.iter().map(|m| m.atoms.iter().all(|a| found.contains(a))).collect()
}

/// Angle at `b` between `a` and `c`, in degrees.
pub fn angle(a: DVec3, b: DVec3, c: DVec3) -> f64 {
    let (u, v) = (a - b, c - b);
    let cos = u.dot(v) / (u.length() * v.length());
    cos.clamp(-1.0, 1.0).acos().to_degrees()
}

/// Dihedral angle a–b–c–d in degrees, (−180, 180]: positive if, looking
/// from b to c, the bond to a turns clockwise to cover the bond to d
/// (IUPAC).
pub fn dihedral(a: DVec3, b: DVec3, c: DVec3, d: DVec3) -> f64 {
    let (b1, b2, b3) = (b - a, c - b, d - c);
    let y = b2.length() * b1.dot(b2.cross(b3));
    let x = b1.cross(b2).dot(b2.cross(b3));
    let degrees = y.atan2(x).to_degrees();
    if degrees <= -180.0 { degrees + 360.0 } else { degrees }
}

/// Where the value is written: the middle of a distance; inside an angle
/// along its bisector; for a dihedral, off the middle of the central bond
/// toward the outer atoms, so it does not cover that bond's distance.
pub fn anchor(kind: MeasureKind, points: &[DVec3]) -> DVec3 {
    match (kind, points) {
        (MeasureKind::Angle, [a, b, c]) => {
            let (u, v) = (*a - *b, *c - *b);
            let bisector = (u.normalize_or_zero() + v.normalize_or_zero()).normalize_or_zero();
            *b + bisector * 0.45 * u.length().min(v.length())
        }
        (MeasureKind::Dihedral, [a, b, c, d]) => {
            let middle = 0.5 * (*b + *c);
            middle + 0.35 * (0.5 * (*a + *d) - middle)
        }
        _ => points.iter().copied().sum::<DVec3>() / points.len().max(1) as f64,
    }
}

/// Dashed lines between consecutive atoms, `dash` pixels long.
pub fn lines(points: &[DVec3], color: [u8; 3], dash: f32) -> Vec<LineInstance> {
    points
        .windows(2)
        .map(|pair| LineInstance::new(pair[0].as_vec3(), pair[1].as_vec3(), color).dashed(dash))
        .collect()
}

#[cfg(test)]
mod tests {
    use mergen3d_core::display::DisplaySphere;
    use mergen3d_core::{Lattice, LatticeParameters, Site};

    use super::*;

    #[test]
    fn angles_and_dihedrals() {
        let (a, b, c) = (DVec3::X, DVec3::ZERO, DVec3::Y);
        assert!((angle(a, b, c) - 90.0).abs() < 1e-12);
        assert!((angle(a, b, -a) - 180.0).abs() < 1e-12);
        let tetrahedral = angle(DVec3::new(1.0, 1.0, 1.0), b, DVec3::new(1.0, -1.0, -1.0));
        assert!((tetrahedral - 109.471_220_634).abs() < 1e-6);
        // Front bond along x, back bond along y, looking up z: clockwise.
        let (c, d) = (DVec3::Z, DVec3::new(0.0, 1.0, 1.0));
        assert!((dihedral(a, b, c, d) - 90.0).abs() < 1e-9);
        assert!((dihedral(a, b, c, DVec3::new(0.0, -1.0, 1.0)) + 90.0).abs() < 1e-9);
        assert!((dihedral(a, b, c, DVec3::new(-1.0, 0.0, 1.0)) - 180.0).abs() < 1e-9);
        assert!(dihedral(a, b, c, DVec3::new(1.0, 0.0, 1.0)).abs() < 1e-9);
        assert_eq!(MeasureKind::Angle.text(109.4712), "109.47°");
        assert_eq!(MeasureKind::with_atoms(4), Some(MeasureKind::Dihedral));
        assert_eq!(MeasureKind::with_atoms(5), None);
        assert_eq!(MeasureKind::Distance.text(1.95255), "1.953 Å");
    }

    #[test]
    fn measurements_follow_atoms_and_images() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let mut structure = Structure::crystal("test", lattice);
        let site = structure.add_site(Site::new("Ti1", mergen3d_core::Element::new(22).unwrap()));
        structure.push_atom(DVec3::new(1.0, 0.0, 0.0), site);
        let mut display = DisplayModel::default();
        let sphere = |image: [i16; 3]| DisplaySphere {
            position: DVec3::new(1.0, 0.0, 0.0) + DVec3::from(image.map(f64::from)) * 4.0,
            atom: 0,
            image,
            inside: true,
        };
        display.spheres = vec![sphere([0, 0, 0]), sphere([1, 0, 0]), sphere([1, 1, 0])];
        let label = |_| "Ti1".to_owned();
        let d = Measurement::new(
            MeasureKind::Distance,
            &[0, 1],
            |a: AtomImage| a.position(&structure),
            &display,
            label,
        )
        .unwrap();
        assert_eq!(d.value, 4.0);
        assert_eq!(d.label, "Ti1 – Ti1");
        assert_eq!(d.text(), "4.000 Å");
        let a = Measurement::new(
            MeasureKind::Angle,
            &[0, 1, 2],
            |a: AtomImage| a.position(&structure),
            &display,
            label,
        )
        .unwrap();
        assert!((a.value - 90.0).abs() < 1e-12);
        let points = a.points(|a| a.position(&structure)).unwrap();
        assert_eq!(points[2], DVec3::new(5.0, 4.0, 0.0));
        // The label sits inside the angle, off the vertex.
        let at = anchor(MeasureKind::Angle, &points);
        assert!(at.x < 5.0 && at.y > 0.0 && at.distance(points[1]) > 1.0);
        assert_eq!(lines(&points, [1, 2, 3], 4.0).len(), 2);
        let dihedral = [DVec3::Y, DVec3::ZERO, DVec3::X, DVec3::new(1.0, 1.0, 0.0)];
        let at = anchor(MeasureKind::Dihedral, &dihedral);
        assert!((at - DVec3::new(0.5, 0.35, 0.0)).length() < 1e-12);
        assert!(
            Measurement::new(
                MeasureKind::Angle,
                &[0, 1],
                |a: AtomImage| a.position(&structure),
                &display,
                label
            )
            .is_none()
        );
        assert!(
            Measurement::new(
                MeasureKind::Distance,
                &[0, 9],
                |a: AtomImage| a.position(&structure),
                &display,
                label
            )
            .is_none()
        );
        // The same atom twice measures nothing.
        assert!(
            Measurement::new(
                MeasureKind::Angle,
                &[0, 1, 0],
                |a: AtomImage| a.position(&structure),
                &display,
                label
            )
            .is_none()
        );
        // A drawing without the third sphere hides the angle, not the distance.
        assert_eq!(drawn(&[d.clone(), a.clone()], &display), [true, true]);
        display.spheres.pop();
        assert_eq!(drawn(&[d, a], &display), [true, false]);
    }
}
