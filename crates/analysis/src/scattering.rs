//! How strongly an atom scatters: X-ray and electron form factors of
//! neutral atoms and coherent neutron scattering lengths.
//!
//! All three take `s = sin θ / λ = 1 / (2d)` in Å⁻¹. The X-ray factor comes
//! from the electron factor by the Mott–Bethe formula, as in pymatgen, so
//! the two agree by construction; see [`crate::tables`] for the sources.

use mergen3d_core::Element;

use crate::tables::{NEUTRON, XRAY};

/// 1 / (8π² a₀) with a₀ in Å, the Mott–Bethe constant: f_e = C (Z − f_x) / s²
/// with C = 0.023934 Å.
pub const MOTT_BETHE: f64 = 41.78214;

fn coefficients(element: Element) -> Option<&'static [[f64; 2]; 4]> {
    let z = usize::from(element.z());
    if element.is_dummy() || z == 0 {
        return None;
    }
    XRAY.get(z - 1)
}

/// Electron scattering factor in Å at `s`: Σ aᵢ exp(−bᵢ s²).
pub fn electron(element: Element, s: f64) -> Option<f64> {
    let s2 = s * s;
    coefficients(element).map(|c| c.iter().map(|[a, b]| a * (-b * s2).exp()).sum())
}

/// X-ray form factor in electrons at `s`: Z − 41.78214 s² Σ aᵢ exp(−bᵢ s²).
pub fn xray(element: Element, s: f64) -> Option<f64> {
    electron(element, s).map(|fe| f64::from(element.z()) - MOTT_BETHE * s * s * fe)
}

/// Bound coherent scattering length in fm, natural isotopic mixture.
pub fn neutron(element: Element) -> Option<f64> {
    let z = usize::from(element.z());
    if element.is_dummy() || z == 0 {
        return None;
    }
    NEUTRON.get(z - 1).copied().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(symbol: &str) -> Element {
        Element::from_symbol(symbol).unwrap()
    }

    #[test]
    fn xray_factors_start_at_the_electron_count_and_fall() {
        for element in ["H", "O", "Si", "Fe", "U"].map(el) {
            let z = f64::from(element.z());
            assert!((xray(element, 0.0).unwrap() - z).abs() < 1e-12);
            // The fits hold to s ≈ 0.65 Å⁻¹ (2θ = 180° with Cu); beyond, the
            // Mott–Bethe difference turns up again for hydrogen.
            let mut last = z;
            for i in 1..=6 {
                let f = xray(element, f64::from(i) * 0.1).unwrap();
                assert!(f < last, "{element:?} at s = {}", f64::from(i) * 0.1);
                last = f;
            }
        }
        // Si at sin θ / λ = 0.5 Å⁻¹: International Tables give about 6.2.
        let si = xray(el("Si"), 0.5).unwrap();
        assert!((si - 6.2).abs() < 0.3, "{si}");
    }

    #[test]
    fn neutron_lengths_include_negative_ones() {
        assert_eq!(neutron(Element::H), Some(-3.739));
        assert_eq!(neutron(el("Si")), Some(4.1491));
        assert!(neutron(el("Ti")).unwrap() < 0.0);
        assert_eq!(neutron(Element::new(94).unwrap()), None);
    }
}
