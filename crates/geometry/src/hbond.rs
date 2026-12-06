//! Hydrogen bonds D–H···A by geometry: a hydrogen covalently bonded to a
//! donor D, an acceptor A close to the hydrogen, and a nearly straight
//! D–H···A angle.

use std::collections::HashMap;

use glam::DVec3;
use mergen3d_core::Element;
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HydrogenBondCriteria {
    /// Longest H···A distance, in Å.
    pub max_distance: f64,
    /// Smallest D–H···A angle, in degrees.
    pub min_angle: f64,
}

impl Default for HydrogenBondCriteria {
    fn default() -> Self {
        Self { max_distance: 2.5, min_angle: 120.0 }
    }
}

/// Donors and acceptors: N, O and F.
pub fn is_donor_or_acceptor(element: Element) -> bool {
    matches!(element.z(), 7..=9)
}

/// Hydrogen bonds among points (`positions`, `elements`) whose covalent
/// bonds are `bonds` (index pairs): `[hydrogen, acceptor]` pairs, sorted.
pub fn hydrogen_bonds(
    positions: &[DVec3],
    elements: &[Element],
    bonds: &[[u32; 2]],
    criteria: &HydrogenBondCriteria,
) -> Vec<[u32; 2]> {
    let mut donors: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut bonded: HashMap<u32, Vec<u32>> = HashMap::new();
    for &[a, b] in bonds {
        for (h, d) in [(a, b), (b, a)] {
            if elements[h as usize] == Element::H {
                bonded.entry(h).or_default().push(d);
                if is_donor_or_acceptor(elements[d as usize]) {
                    donors.entry(h).or_default().push(d);
                }
            }
        }
    }
    if donors.is_empty() {
        return Vec::new();
    }
    let reach = criteria.max_distance;
    let cell = |p: DVec3| (p / reach).floor().as_ivec3();
    let mut grid: HashMap<glam::IVec3, Vec<u32>> = HashMap::new();
    for (i, (&p, &e)) in positions.iter().zip(elements).enumerate() {
        if is_donor_or_acceptor(e) {
            grid.entry(cell(p)).or_default().push(i as u32);
        }
    }
    let min_cos = criteria.min_angle.to_radians().cos();
    let mut found: Vec<[u32; 2]> = donors
        .par_iter()
        .flat_map_iter(|(&h, donor_list)| {
            let ph = positions[h as usize];
            let own = &bonded[&h];
            let home = cell(ph);
            let mut out = Vec::new();
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        let Some(candidates) = grid.get(&(home + glam::IVec3::new(dx, dy, dz)))
                        else {
                            continue;
                        };
                        for &a in candidates {
                            if own.contains(&a) {
                                continue;
                            }
                            let to_a = positions[a as usize] - ph;
                            let distance = to_a.length();
                            if distance > reach || distance == 0.0 {
                                continue;
                            }
                            // Straight enough for some donor of this hydrogen.
                            let straight = donor_list.iter().any(|&d| {
                                let to_d = positions[d as usize] - ph;
                                to_d.normalize().dot(to_a / distance) <= min_cos
                            });
                            if straight {
                                out.push([h, a]);
                            }
                        }
                    }
                }
            }
            out
        })
        .collect();
    found.sort_unstable();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_dimer_has_one_hydrogen_bond() {
        let o = Element::O;
        let h = Element::H;
        // Donor water: O0 with H1 pointing at the acceptor O3 (2.9 Å away)
        // and H2 elsewhere; acceptor water: O3 with H4, H5.
        let positions = [
            DVec3::ZERO,
            DVec3::new(0.96, 0.0, 0.0),
            DVec3::new(-0.24, 0.93, 0.0),
            DVec3::new(2.9, 0.0, 0.0),
            DVec3::new(3.2, 0.9, 0.0),
            DVec3::new(3.2, -0.45, 0.78),
        ];
        let elements = [o, h, h, o, h, h];
        let bonds = [[0, 1], [0, 2], [3, 4], [3, 5]];
        let found = hydrogen_bonds(&positions, &elements, &bonds, &HydrogenBondCriteria::default());
        assert_eq!(found, [[1, 3]]);
        // A strict angle rules it out only when the bond is bent.
        let strict = HydrogenBondCriteria { min_angle: 179.0, ..Default::default() };
        assert_eq!(hydrogen_bonds(&positions, &elements, &bonds, &strict), [[1, 3]]);
        let close = HydrogenBondCriteria { max_distance: 1.5, ..Default::default() };
        assert!(hydrogen_bonds(&positions, &elements, &bonds, &close).is_empty());
    }

    #[test]
    fn carbon_hydrogens_donate_nothing() {
        let positions = [DVec3::ZERO, DVec3::new(1.09, 0.0, 0.0), DVec3::new(3.0, 0.0, 0.0)];
        let elements = [Element::from_symbol("C").unwrap(), Element::H, Element::O];
        let found =
            hydrogen_bonds(&positions, &elements, &[[0, 1]], &HydrogenBondCriteria::default());
        assert!(found.is_empty());
    }
}
