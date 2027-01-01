//! WULFF: the face families and energies of the crystal shape, the shape
//! made from them, and its drawing turned by the mouse.

use std::sync::Arc;

use glam::{DMat3, DVec3};
use mergen3d_analysis::wulff::{EnergyUnit, SurfaceEnergy, WulffShape, miller_text, wulff_shape};
use mergen3d_core::Lattice;

use super::Palette;
use crate::plot::{Color, Layer, Mark, Plot};

/// The shape drawn from this side at first: c up, seen from a little
/// above, between a and b (a toward the viewer on the left, b on the
/// right).
fn initial_orientation() -> DMat3 {
    // World z (c) up on the screen, world y away from the viewer...
    let upright = DMat3::from_rotation_x(-std::f64::consts::FRAC_PI_2);
    // ...turned to bring a and b to the front, and tilted to show the top.
    DMat3::from_rotation_x(20f64.to_radians())
        * DMat3::from_rotation_y(-125f64.to_radians())
        * upright
}

/// What a shape was made from: the cell, its rotations and the table.
type Key = (Option<Lattice>, Vec<[[i32; 3]; 3]>, Vec<SurfaceEnergy>);

/// The WULFF view's state.
#[derive(Debug)]
pub struct WulffView {
    pub families: Vec<SurfaceEnergy>,
    pub unit: EnergyUnit,
    /// World to view: x right, y up, z toward the viewer.
    pub orientation: DMat3,
    pub labels: bool,
    /// Family picked in the table, drawn highlighted.
    pub selected: Option<usize>,
    lattice: Option<Lattice>,
    rotations: Vec<[[i32; 3]; 3]>,
    pub shape: Option<Result<Arc<WulffShape>, String>>,
    computed_for: Option<Key>,
}

impl Default for WulffView {
    fn default() -> Self {
        Self {
            families: Vec::new(),
            unit: EnergyUnit::default(),
            orientation: initial_orientation(),
            labels: true,
            selected: None,
            lattice: None,
            rotations: Vec::new(),
            shape: None,
            computed_for: None,
        }
    }
}

impl WulffView {
    /// The crystal's cell and the rotations of its space group; `None` for
    /// molecules.
    pub fn set_crystal(&mut self, lattice: Option<Lattice>, rotations: Vec<[[i32; 3]; 3]>) {
        self.lattice = lattice;
        self.rotations = rotations;
    }

    pub fn has_crystal(&self) -> bool {
        self.lattice.is_some()
    }

    pub fn lattice(&self) -> Option<&Lattice> {
        self.lattice.as_ref()
    }

    pub fn reset_orientation(&mut self) {
        self.orientation = initial_orientation();
    }

    /// Turns the drawing by a drag of `dx`, `dy` radians.
    pub fn turn(&mut self, dx: f64, dy: f64) {
        self.orientation =
            DMat3::from_rotation_x(-dy) * DMat3::from_rotation_y(dx) * self.orientation;
    }

    /// Makes the shape again when the crystal or the table changed.
    pub fn update(&mut self) {
        let key = (self.lattice, self.rotations.clone(), self.families.clone());
        if self.computed_for.as_ref() == Some(&key) {
            return;
        }
        self.shape = match self.lattice {
            None => None,
            Some(_) if self.families.is_empty() => None,
            Some(lattice) => Some(
                wulff_shape(&lattice, &self.families, &self.rotations)
                    .map(Arc::new)
                    .map_err(|e| e.to_string()),
            ),
        };
        self.computed_for = Some(key);
    }

    /// The shape, if the table makes one.
    pub fn shape(&self) -> Option<&Arc<WulffShape>> {
        self.shape.as_ref().and_then(|s| s.as_ref().ok())
    }

    /// Adds the symmetry-distinct families with indices up to 1 not in the
    /// table yet, at `energy`.
    pub fn add_low_index(&mut self, energy: f64) {
        let ops = laue(&self.rotations);
        for hkl in low_index_families(&self.rotations) {
            let known = self.families.iter().any(|f| ops.iter().any(|r| rotate(f.hkl, r) == hkl));
            if !known {
                self.families.push(SurfaceEnergy { hkl, energy });
            }
        }
    }

    /// Takes energies given in `unit` as the table's unit.
    pub fn set_unit(&mut self, unit: EnergyUnit) {
        if unit != self.unit {
            for family in &mut self.families {
                family.energy = self.unit.convert(family.energy, unit);
            }
            self.unit = unit;
        }
    }
}

/// The rotations and their inverted twins.
fn laue(rotations: &[[[i32; 3]; 3]]) -> Vec<[[i32; 3]; 3]> {
    let identity = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    let base: Vec<[[i32; 3]; 3]> =
        if rotations.is_empty() { vec![identity] } else { rotations.to_vec() };
    let mut out = base.clone();
    out.extend(base.iter().map(|r| r.map(|row| row.map(|x| -x))));
    out
}

fn rotate(hkl: [i32; 3], rotation: &[[i32; 3]; 3]) -> [i32; 3] {
    std::array::from_fn(|j| (0..3).map(|k| hkl[k] * rotation[k][j]).sum())
}

/// One family per symmetry class of the planes with indices −1 to 1,
/// lowest indices first; each named by its member with the most positive
/// indices, (100) before (010) before (001).
pub fn low_index_families(rotations: &[[[i32; 3]; 3]]) -> Vec<[i32; 3]> {
    let ops = laue(rotations);
    let mut grid: Vec<[i32; 3]> = Vec::new();
    for h in -1..=1 {
        for k in -1..=1 {
            for l in -1..=1 {
                if [h, k, l] != [0; 3] {
                    grid.push([h, k, l]);
                }
            }
        }
    }
    let mut seen = vec![false; grid.len()];
    let mut out = Vec::new();
    for i in 0..grid.len() {
        if seen[i] {
            continue;
        }
        let orbit: Vec<[i32; 3]> = ops.iter().map(|r| rotate(grid[i], r)).collect();
        let mut members = Vec::new();
        for (j, g) in grid.iter().enumerate() {
            if orbit.contains(g) {
                seen[j] = true;
                members.push(*g);
            }
        }
        let best = members
            .into_iter()
            .max_by_key(|m| (m.iter().filter(|&&x| x > 0).count(), *m))
            .unwrap_or(grid[i]);
        out.push(best);
    }
    out.sort_by_key(|m| (m.iter().map(|x| x.abs()).sum::<i32>(), std::cmp::Reverse(*m)));
    out
}

/// Faces drawn smaller than this, relative to the drawing's half width
/// squared, go without a label.
const LABELLED_AREA: f64 = 0.03;
/// Nor do faces turned further than about 75° from the viewer.
const LABELLED_FACING: f64 = 0.25;

/// The area of a polygon.
fn projected_area(points: &[[f64; 2]]) -> f64 {
    let n = points.len();
    let twice: f64 = (0..n)
        .map(|i| {
            let (p, q) = (points[i], points[(i + 1) % n]);
            p[0] * q[1] - q[0] * p[1]
        })
        .sum();
    twice.abs() / 2.0
}

/// Faces lit from the upper left, front.
fn shade(color: Color, normal: DVec3) -> Color {
    let light = DVec3::new(-0.45, 0.6, 0.66).normalize();
    let brightness = 0.5 + 0.5 * normal.dot(light).max(0.0);
    let [r, g, b, a] = color;
    let s = |c: u8| (f64::from(c) * brightness).round().clamp(0.0, 255.0) as u8;
    [s(r), s(g), s(b), a]
}

/// The shape seen through `orientation`: the faces toward the viewer,
/// shaded, in their family's color; a legend of the families; the lattice
/// axes in a corner.
pub fn wulff_plot(
    shape: &WulffShape,
    lattice: Option<&Lattice>,
    orientation: DMat3,
    palette: &Palette,
    labels: bool,
    selected: Option<usize>,
) -> Plot {
    let view: Vec<DVec3> = shape.vertices.iter().map(|&v| orientation * v).collect();
    let extent = view.iter().map(|v| v.truncate().length()).fold(0.0, f64::max).max(1e-9);
    let mut layers = Vec::new();
    let mut names = Vec::new();
    for facet in &shape.facets {
        let normal = orientation * facet.normal;
        if normal.z <= 1e-9 {
            continue;
        }
        let points: Vec<[f64; 2]> = facet.corners.iter().map(|&c| [view[c].x, view[c].y]).collect();
        let base = palette.color(facet.family);
        let outline = if selected == Some(facet.family) {
            (2.0, palette.ink)
        } else {
            (0.8, [palette.ink[0], palette.ink[1], palette.ink[2], 150])
        };
        layers.push(Layer {
            mark: Mark::Polygon { points: points.clone(), outline: Some(outline) },
            color: shade(base, normal),
            name: String::new(),
        });
        // Faces seen nearly edge-on are too small to name.
        if labels
            && normal.z > LABELLED_FACING
            && projected_area(&points) > LABELLED_AREA * extent * extent
        {
            let center = points.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0], a[1] + p[1]]);
            let n = points.len() as f64;
            names.push(([center[0] / n, center[1] / n], format!("({})", miller_text(facet.hkl))));
        }
    }
    if !names.is_empty() {
        layers.push(Layer {
            mark: Mark::Labels { labels: names, above: -4.0 },
            color: palette.ink,
            name: String::new(),
        });
    }
    // The lattice axes, from the lower left corner.
    if let Some(lattice) = lattice {
        let origin = [-extent, -extent];
        let length = 0.18 * extent;
        let m = lattice.matrix();
        let mut tips = Vec::new();
        for (axis, name) in [(m.x_axis, "a"), (m.y_axis, "b"), (m.z_axis, "c")] {
            let d = orientation * axis.normalize() * length;
            let tip = [origin[0] + d.x, origin[1] + d.y];
            layers.push(Layer {
                mark: Mark::Line { points: vec![origin, tip], width: 1.2 },
                color: palette.muted,
                name: String::new(),
            });
            tips.push(([origin[0] + d.x * 1.3, origin[1] + d.y * 1.3], name.to_owned()));
        }
        layers.push(Layer {
            mark: Mark::Labels { labels: tips, above: -4.0 },
            color: palette.muted,
            name: String::new(),
        });
    }
    // Legend entries for the families on the shape.
    for (i, family) in shape.families.iter().enumerate() {
        if family.facets > 0 {
            layers.push(Layer {
                mark: Mark::Polygon { points: Vec::new(), outline: None },
                color: palette.color(i),
                name: format!("({}) {:.1}%", miller_text(family.hkl), 100.0 * family.area_fraction),
            });
        }
    }
    let half = extent * 1.12;
    Plot {
        x_label: String::new(),
        y_label: String::new(),
        x: [-half, half],
        y: [-half, half],
        equal_aspect: true,
        whole_x: false,
        y_ticks: false,
        axes: false,
        layers,
    }
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    fn cubic() -> Vec<[[i32; 3]; 3]> {
        let mut out = Vec::new();
        for p in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            for signs in 0..8 {
                let mut m = [[0; 3]; 3];
                for row in 0..3 {
                    m[row][p[row]] = if signs >> row & 1 == 1 { -1 } else { 1 };
                }
                out.push(m);
            }
        }
        out
    }

    #[test]
    fn low_index_families_by_symmetry() {
        assert_eq!(low_index_families(&cubic()), [[1, 0, 0], [1, 1, 0], [1, 1, 1]]);
        // Without symmetry only the inversion relates planes: 13 families.
        let all = low_index_families(&[]);
        assert_eq!(all.len(), 13);
        assert_eq!(&all[..3], &[[1, 0, 0], [0, 1, 0], [0, 0, 1]]);
    }

    #[test]
    fn the_drawing_shows_the_front_faces() {
        let mut view = WulffView::default();
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        view.set_crystal(Some(lattice), cubic());
        view.add_low_index(1.0);
        view.families[2].energy = 0.9;
        view.update();
        let shape = view.shape().unwrap().clone();
        assert_eq!(shape.families.len(), 3);
        let plot =
            wulff_plot(&shape, Some(&lattice), view.orientation, &Palette::PAPER, true, None);
        let faces = plot
            .layers
            .iter()
            .filter(|l| matches!(&l.mark, Mark::Polygon { points, .. } if !points.is_empty()))
            .count();
        // A convex solid shows less than all of its faces, more than one.
        assert!(faces > 1 && faces < shape.facets.len(), "{faces} of {}", shape.facets.len());
        let legend: Vec<&str> =
            plot.layers.iter().filter(|l| !l.name.is_empty()).map(|l| l.name.as_str()).collect();
        assert_eq!(legend.len(), 3);
        assert!(legend[2].starts_with("(111) "));
        // Changing the unit converts the energies, not the shape.
        view.set_unit(EnergyUnit::ElectronVoltsPerSquareAngstrom);
        view.update();
        assert!((view.shape().unwrap().shape_factor - shape.shape_factor).abs() < 1e-9);
        assert!(view.families[0].energy < 0.1);
        // A molecule has no shape.
        view.set_crystal(None, Vec::new());
        view.update();
        assert!(view.shape.is_none());
    }
}
