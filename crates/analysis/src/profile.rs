//! Peak shapes: the stick pattern broadened into a curve.
//!
//! Each line is a pseudo-Voigt of unit area, η Lorentzian and 1 − η
//! Gaussian with one full width at half maximum, times the line's
//! integrated intensity. The width is constant or follows Caglioti,
//! H² = U tan² θ + V tan θ + W (degrees²).

use std::f64::consts::{LN_2, PI};
use std::fmt::Write as _;

use crate::diffraction::Pattern;

/// Full width at half maximum, degrees of 2θ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    Constant(f64),
    Caglioti { u: f64, v: f64, w: f64 },
}

impl Width {
    /// The width at `two_theta` (degrees); never below 10⁻⁴°.
    pub fn at(self, two_theta: f64) -> f64 {
        let h = match self {
            Width::Constant(h) => h,
            Width::Caglioti { u, v, w } => {
                let t = (two_theta / 2.0).to_radians().tan();
                (u * t * t + v * t + w).max(0.0).sqrt()
            }
        };
        if h.is_finite() { h.max(1e-4) } else { 1e-4 }
    }
}

/// A peak shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub width: Width,
    /// Lorentzian fraction η, 0–1.
    pub eta: f64,
}

impl Default for Shape {
    fn default() -> Self {
        Self { width: Width::Constant(0.1), eta: 0.5 }
    }
}

/// Pseudo-Voigt of unit area and full width `fwhm` at offset `x`.
pub fn pseudo_voigt(x: f64, fwhm: f64, eta: f64) -> f64 {
    let t = 4.0 * x * x / (fwhm * fwhm);
    let gauss = 2.0 / fwhm * (LN_2 / PI).sqrt() * (-LN_2 * t).exp();
    let lorentz = 2.0 / (PI * fwhm) / (1.0 + t);
    eta * lorentz + (1.0 - eta) * gauss
}

/// Lines reach this many widths each way; the Lorentzian tail beyond holds
/// about 0.5 % of its area.
const REACH: f64 = 60.0;
/// Points of a curve at most.
pub const MAX_POINTS: usize = 200_000;

/// The pattern as a curve from `range[0]` to `range[1]` in steps of `step`
/// (degrees, made coarser past [`MAX_POINTS`]), both lines included; the
/// highest point is 100.
pub fn curve(pattern: &Pattern, shape: &Shape, range: [f64; 2], step: f64) -> Vec<[f64; 2]> {
    let [lo, hi] = range;
    if !(lo.is_finite() && hi.is_finite() && hi > lo) {
        return Vec::new();
    }
    let step = if step.is_finite() && step > 0.0 { step } else { 0.01 };
    let n = (((hi - lo) / step).ceil() as usize + 1).clamp(2, MAX_POINTS);
    let dx = (hi - lo) / (n - 1) as f64;
    let mut y = vec![0.0; n];
    let eta = shape.eta.clamp(0.0, 1.0);
    for stick in pattern.sticks() {
        let width = shape.width.at(stick.two_theta);
        let from = ((stick.two_theta - REACH * width - lo) / dx).floor().max(0.0) as usize;
        let to =
            (((stick.two_theta + REACH * width - lo) / dx).ceil().max(0.0) as usize).min(n - 1);
        for (i, value) in y.iter_mut().enumerate().take(to + 1).skip(from) {
            let x = lo + i as f64 * dx;
            *value += stick.intensity * pseudo_voigt(x - stick.two_theta, width, eta);
        }
    }
    let top = y.iter().copied().fold(0.0, f64::max);
    let scale = if top > 0.0 { 100.0 / top } else { 0.0 };
    y.into_iter().enumerate().map(|(i, v)| [lo + i as f64 * dx, v * scale]).collect()
}

/// A curve as CSV: `two_theta,intensity`.
pub fn curve_csv(points: &[[f64; 2]], title: &str, radiation: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# MERGEN3D powder pattern: {title}");
    let _ = writeln!(out, "# {radiation}; intensity: highest point 100");
    let _ = writeln!(out, "two_theta,intensity");
    for [x, y] in points {
        let _ = writeln!(out, "{x:.4},{y:.5}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diffraction::tests::{cubic_rotations, silicon};
    use crate::diffraction::{Anode, Radiation, Settings, powder_pattern};

    #[test]
    fn pseudo_voigt_has_unit_area_and_its_width() {
        for eta in [0.0, 0.3, 1.0] {
            let h = 0.2;
            let dx = 1e-4;
            let area: f64 =
                (-200_000..=200_000).map(|i| pseudo_voigt(f64::from(i) * dx, h, eta) * dx).sum();
            // The Lorentzian's tails beyond ±20° hold about 0.3 % of its area.
            assert!((area - 1.0).abs() < 0.004 * eta + 1e-6, "η {eta}: {area}");
            let peak = pseudo_voigt(0.0, h, eta);
            assert!((pseudo_voigt(h / 2.0, h, eta) - peak / 2.0).abs() < 1e-12);
        }
    }

    #[test]
    fn caglioti_widths_grow_with_angle() {
        let width = Width::Caglioti { u: 0.01, v: -0.005, w: 0.005 };
        assert!(width.at(80.0) > width.at(20.0));
        assert_eq!(Width::Constant(0.0).at(30.0), 1e-4);
    }

    #[test]
    fn the_curve_peaks_where_the_sticks_are() {
        let settings = Settings {
            radiation: Radiation::anode(Anode::Cu, false),
            two_theta: [20.0, 60.0],
            thermal: false,
            rotations: cubic_rotations(),
        };
        let pattern = powder_pattern(&silicon(), &settings).unwrap();
        let points = curve(&pattern, &Shape::default(), [20.0, 60.0], 0.002);
        let top = points.iter().max_by(|a, b| a[1].total_cmp(&b[1])).unwrap();
        assert!((top[0] - pattern.peaks[0].two_theta).abs() < 0.002);
        assert!((top[1] - 100.0).abs() < 1e-9);
        // Halfway between (111) and (220) the curve is almost flat.
        let middle = points.iter().find(|p| p[0] >= 38.0).unwrap();
        assert!(middle[1] < 0.5, "{}", middle[1]);
    }
}
