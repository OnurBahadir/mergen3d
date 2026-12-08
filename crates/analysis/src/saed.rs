//! Kinematic selected-area electron diffraction along a zone axis.
//!
//! The spots of the zero-order Laue zone: reflections with h u + k v + l w =
//! 0 for the zone axis [u v w], intensity |F|² with electron scattering
//! factors (the Mott–Bethe counterpart of the X-ray factors) and no
//! dynamical effects, so forbidden spots that double diffraction lights up
//! in a real pattern stay dark here.

use std::fmt::Write as _;

use glam::DVec3;
use mergen3d_core::{Element, Structure};
use rayon::prelude::*;

use crate::diffraction::{Cell, DiffractionError, Factor, hexagonal_axes};

/// What to compute.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SaedSettings {
    /// Zone axis [u v w] in the cell's axes.
    pub zone: [i32; 3],
    /// Accelerating voltage, kV.
    pub voltage: f64,
    /// Camera length, mm.
    pub camera_length: f64,
    /// Largest |g| shown, Å⁻¹.
    pub g_max: f64,
    pub thermal: bool,
}

impl Default for SaedSettings {
    fn default() -> Self {
        Self { zone: [0, 0, 1], voltage: 200.0, camera_length: 1000.0, g_max: 1.5, thermal: true }
    }
}

/// A diffraction spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub hkl: [i32; 3],
    /// In the pattern's plane, Å⁻¹; x along [`SaedPattern::x_hkl`].
    pub position: [f64; 2],
    /// Å.
    pub d: f64,
    /// |F| in Å.
    pub f: f64,
    /// Strongest spot 100.
    pub intensity: f64,
}

/// A computed electron diffraction pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct SaedPattern {
    pub settings: SaedSettings,
    /// Relativistic electron wavelength, Å.
    pub wavelength: f64,
    /// λL in Å·mm: a spot of spacing d lies λL / d mm from the center.
    pub camera_constant: f64,
    /// Spots other than the direct beam, nearest first.
    pub spots: Vec<Spot>,
    /// The spot direction that points along +x.
    pub x_hkl: [i32; 3],
    pub hexagonal: bool,
    pub missing: Vec<Element>,
}

impl SaedPattern {
    /// The spot list as CSV.
    pub fn spots_csv(&self, title: &str) -> String {
        let mut out = String::new();
        let [u, v, w] = self.settings.zone;
        let _ = writeln!(out, "# MERGEN3D electron diffraction: {title}");
        let _ = writeln!(
            out,
            "# zone axis [{u} {v} {w}], {} kV (lambda {:.6} A), camera length {} mm",
            self.settings.voltage, self.wavelength, self.settings.camera_length
        );
        let _ = writeln!(out, "h,k,l,d,gx,gy,r_mm,F_angstrom,intensity");
        for spot in &self.spots {
            let [h, k, l] = spot.hkl;
            let [x, y] = spot.position;
            let _ = writeln!(
                out,
                "{h},{k},{l},{:.6},{x:.6},{y:.6},{:.4},{:.5},{:.5}",
                spot.d,
                self.camera_constant / spot.d,
                spot.f,
                spot.intensity
            );
        }
        out
    }
}

/// Relativistic electron wavelength in Å at `kv` kilovolts.
pub fn electron_wavelength(kv: f64) -> f64 {
    const H: f64 = 6.626_070_15e-34;
    const M: f64 = 9.109_383_701_5e-31;
    const E: f64 = 1.602_176_634e-19;
    const C: f64 = 299_792_458.0;
    let volts = kv * 1e3;
    let momentum = (2.0 * M * E * volts * (1.0 + E * volts / (2.0 * M * C * C))).sqrt();
    H / momentum * 1e10
}

/// Spots weaker than this (strongest 100) are absent.
const WEAKEST: f64 = 1e-4;

/// The zero-order Laue zone along `settings.zone`.
pub fn saed(
    structure: &Structure,
    settings: &SaedSettings,
) -> Result<SaedPattern, DiffractionError> {
    let [u, v, w] = settings.zone;
    if settings.zone == [0, 0, 0] {
        return Err(DiffractionError::Zone);
    }
    if !(settings.voltage.is_finite() && settings.voltage > 0.0) {
        return Err(DiffractionError::Voltage);
    }
    let cell = Cell::new(structure, Factor::Electron, settings.thermal)?;
    let g_max =
        if settings.g_max.is_finite() && settings.g_max > 0.0 { settings.g_max } else { 1.5 };
    let in_zone = |[h, k, l]: [i32; 3]| h * u + k * v + l * w == 0;
    let half = cell.half_sphere(1e-9, g_max, in_zone)?;
    let mut spots: Vec<([i32; 3], f64, f64)> = half
        .par_iter()
        .map(|&(hkl, g)| {
            let (re, im) = cell.structure_factor(hkl, g / 2.0);
            (hkl, g, re * re + im * im)
        })
        .collect();
    let mates: Vec<_> = spots.iter().map(|&(hkl, g, f2)| (hkl.map(|i| -i), g, f2)).collect();
    spots.extend(mates);
    let strongest = spots.iter().map(|s| s.2).fold(0.0, f64::max);
    let scale = if strongest > 0.0 { 100.0 / strongest } else { 0.0 };
    spots.retain(|s| s.2 * scale > WEAKEST);
    spots.sort_by(|a, b| a.1.total_cmp(&b.1).then(b.2.total_cmp(&a.2)).then(b.0.cmp(&a.0)));

    // x along the nearest strong spot, y = zone × x: the view down the axis.
    let cartesian = |[h, k, l]: [i32; 3]| {
        cell.reciprocal.to_cartesian(DVec3::new(f64::from(h), f64::from(k), f64::from(l)))
    };
    let zone = cell.lattice.to_cartesian(DVec3::new(f64::from(u), f64::from(v), f64::from(w)));
    let zone = zone.normalize();
    let x_hkl = spots
        .first()
        .map(|first| {
            let g0 = first.1;
            let near = spots.iter().take_while(|s| s.1 - g0 <= 1e-6 * g0);
            let best = near.max_by_key(|s| (s.0.iter().filter(|&&i| i >= 0).count(), s.0));
            best.map_or(first.0, |s| s.0)
        })
        .unwrap_or([1, 0, 0]);
    let x_axis =
        if spots.is_empty() { zone.any_orthonormal_vector() } else { cartesian(x_hkl).normalize() };
    let y_axis = zone.cross(x_axis);
    let spots = spots
        .into_iter()
        .map(|(hkl, g, f2)| {
            let p = cartesian(hkl);
            Spot {
                hkl,
                position: [p.dot(x_axis), p.dot(y_axis)],
                d: 1.0 / g,
                f: f2.sqrt(),
                intensity: f2 * scale,
            }
        })
        .collect();
    let wavelength = electron_wavelength(settings.voltage);
    Ok(SaedPattern {
        settings: *settings,
        wavelength,
        camera_constant: wavelength * settings.camera_length,
        spots,
        x_hkl,
        hexagonal: hexagonal_axes(&cell.lattice),
        missing: cell.missing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diffraction::tests::silicon;

    #[test]
    fn the_wavelength_at_200_kv_is_2_5_pm() {
        assert!((electron_wavelength(200.0) - 0.025079).abs() < 1e-6);
        assert!((electron_wavelength(300.0) - 0.019687).abs() < 1e-6);
    }

    #[test]
    fn silicon_along_001_shows_a_square_net_of_220_spots() {
        let pattern = saed(&silicon(), &SaedSettings::default()).unwrap();
        // Kinematically (200) is forbidden: the nearest spots are {220}.
        let nearest: Vec<[i32; 3]> = pattern.spots.iter().take(4).map(|s| s.hkl).collect();
        assert!(
            nearest.iter().all(|h| h[0].abs() == 2 && h[1].abs() == 2 && h[2] == 0),
            "{nearest:?}"
        );
        assert_eq!(pattern.x_hkl, [2, 2, 0]);
        let first = pattern.spots[0];
        assert!((first.position[1]).abs() < 1e-12 && first.position[0] > 0.0);
        assert!((first.d - 5.431 / 8f64.sqrt()).abs() < 1e-9);
        // Every spot is in the zone.
        assert!(pattern.spots.iter().all(|s| s.hkl[2] == 0));
        // Spots at 90° to each other.
        let other = pattern.spots[1..4].iter().find(|s| s.position[0].abs() < 1e-9).unwrap();
        assert!((other.position[1].abs() - first.position[0]).abs() < 1e-12);
    }

    #[test]
    fn a_zero_zone_is_refused() {
        let settings = SaedSettings { zone: [0, 0, 0], ..SaedSettings::default() };
        assert_eq!(saed(&silicon(), &settings), Err(DiffractionError::Zone));
    }
}
