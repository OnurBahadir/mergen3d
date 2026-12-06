//! Element colors and radii as drawn: a color scheme with the user's
//! changes to single elements on top.

use std::collections::BTreeMap;

use mergen3d_core::{ColorScheme, Element};

/// Radius of elements without a van der Waals radius, in Å.
const FALLBACK_RADIUS: f32 = 1.6;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Palette {
    pub scheme: ColorScheme,
    colors: BTreeMap<Element, [u8; 3]>,
    radii: BTreeMap<Element, f32>,
}

impl Palette {
    pub fn new(scheme: ColorScheme) -> Self {
        Self { scheme, ..Self::default() }
    }

    /// sRGB color of `element`.
    pub fn color(&self, element: Element) -> [u8; 3] {
        self.colors.get(&element).copied().unwrap_or_else(|| self.scheme.color(element))
    }

    /// Unscaled sphere radius in Å: the van der Waals radius unless changed.
    pub fn radius(&self, element: Element) -> f32 {
        self.radii.get(&element).copied().unwrap_or_else(|| default_radius(element))
    }

    pub fn set_color(&mut self, element: Element, color: [u8; 3]) {
        if color == self.scheme.color(element) {
            self.colors.remove(&element);
        } else {
            self.colors.insert(element, color);
        }
    }

    pub fn set_radius(&mut self, element: Element, radius: f32) {
        if radius == default_radius(element) {
            self.radii.remove(&element);
        } else {
            self.radii.insert(element, radius);
        }
    }

    /// The elements whose color or radius was changed, with the changes.
    pub fn changes(&self) -> Vec<(Element, Option<[u8; 3]>, Option<f32>)> {
        let elements: std::collections::BTreeSet<Element> =
            self.colors.keys().chain(self.radii.keys()).copied().collect();
        elements
            .into_iter()
            .map(|e| (e, self.colors.get(&e).copied(), self.radii.get(&e).copied()))
            .collect()
    }

    /// Whether the color or radius of `element` was changed.
    pub fn is_changed(&self, element: Element) -> bool {
        self.colors.contains_key(&element) || self.radii.contains_key(&element)
    }

    /// Back to the scheme's color and the default radius.
    pub fn reset(&mut self, element: Element) {
        self.colors.remove(&element);
        self.radii.remove(&element);
    }
}

/// The van der Waals radius, else the covalent radius plus 0.8 Å.
pub fn default_radius(element: Element) -> f32 {
    element
        .vdw_radius()
        .or_else(|| element.covalent_radius().map(|r| r + 0.8))
        .unwrap_or(FALLBACK_RADIUS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_override_the_scheme_until_reset() {
        let fe = Element::from_symbol("Fe").unwrap();
        let mut palette = Palette::default();
        assert_eq!(palette.color(fe), fe.color());
        assert_eq!(palette.radius(fe), fe.vdw_radius().unwrap());
        palette.scheme = ColorScheme::Rasmol;
        assert_eq!(palette.color(fe), [255, 165, 0]);
        palette.set_color(fe, [1, 2, 3]);
        palette.set_radius(fe, 0.5);
        assert!(palette.is_changed(fe));
        assert_eq!((palette.color(fe), palette.radius(fe)), ([1, 2, 3], 0.5));
        // Setting the scheme's own values counts as no change.
        palette.set_color(fe, [255, 165, 0]);
        palette.set_radius(fe, fe.vdw_radius().unwrap());
        assert!(!palette.is_changed(fe));
        palette.set_color(fe, [1, 2, 3]);
        palette.reset(fe);
        assert_eq!(palette, Palette::new(ColorScheme::Rasmol));
        assert_eq!(default_radius(Element::DUMMY), FALLBACK_RADIUS);
    }
}
