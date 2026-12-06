//! Symmetry operations in fractional coordinates, written the CIF way
//! (`-x+1/2,y,-z`), and orbits of positions under them.

use std::fmt;

use glam::{DMat3, DVec3};

use crate::lattice::Lattice;

/// An affine operation `x' = R·x + t` on fractional coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymOp {
    /// Rows of the integer rotation matrix.
    pub rotation: [[i32; 3]; 3],
    pub translation: DVec3,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SymOpError {
    #[error("expected three comma-separated components in {0:?}")]
    ComponentCount(String),
    #[error("cannot read {0:?} as a symmetry operation")]
    Syntax(String),
    #[error("{0:?} is not a rotation (determinant must be ±1)")]
    NotARotation(String),
}

impl SymOp {
    pub const IDENTITY: SymOp =
        SymOp { rotation: [[1, 0, 0], [0, 1, 0], [0, 0, 1]], translation: DVec3::ZERO };

    /// Parses `x,y,z`-style operations: `-y+1/2, x-y, z+0.25`, `1/2+X`,
    /// `x-y,x,z+1/6`. A fourth component (time reversal in magnetic CIFs)
    /// is accepted and ignored.
    pub fn parse(text: &str) -> Result<SymOp, SymOpError> {
        let cleaned = text.trim().trim_matches(|c| c == '\'' || c == '"');
        let parts: Vec<&str> = cleaned.split(',').map(str::trim).collect();
        let parts = match parts.len() {
            3 => &parts[..],
            4 if matches!(parts[3], "+1" | "-1" | "1") => &parts[..3],
            _ => return Err(SymOpError::ComponentCount(text.to_owned())),
        };
        let mut op = SymOp { rotation: [[0; 3]; 3], translation: DVec3::ZERO };
        for (row, part) in parts.iter().enumerate() {
            let (coefficients, shift) =
                parse_component(part).ok_or_else(|| SymOpError::Syntax(text.to_owned()))?;
            op.rotation[row] = coefficients;
            op.translation[row] = shift;
        }
        if op.determinant().abs() != 1 {
            return Err(SymOpError::NotARotation(text.to_owned()));
        }
        Ok(op)
    }

    pub fn determinant(&self) -> i32 {
        let [[a, b, c], [d, e, f], [g, h, i]] = self.rotation;
        a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g)
    }

    pub fn rotation_matrix(&self) -> DMat3 {
        let r = self.rotation.map(|row| row.map(f64::from));
        // DMat3 is column-major; transpose the rows.
        DMat3::from_cols_array_2d(&r).transpose()
    }

    pub fn apply(&self, fractional: DVec3) -> DVec3 {
        self.rotation_matrix() * fractional + self.translation
    }

    /// `self ∘ other`: apply `other` first.
    pub fn compose(&self, other: &SymOp) -> SymOp {
        let mut rotation = [[0; 3]; 3];
        for (i, row) in rotation.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = (0..3).map(|k| self.rotation[i][k] * other.rotation[k][j]).sum();
            }
        }
        SymOp { rotation, translation: self.apply(other.translation) }
    }

    /// The same operation with its translation reduced into [0, 1).
    pub fn normalized(&self) -> SymOp {
        SymOp { rotation: self.rotation, translation: self.translation.map(wrap) }
    }

    /// Equal rotations and translations equal modulo lattice vectors.
    pub fn equivalent(&self, other: &SymOp) -> bool {
        let d = self.translation - other.translation;
        self.rotation == other.rotation && (d - d.round()).abs().max_element() < 1e-6
    }

    pub fn is_identity(&self) -> bool {
        self.equivalent(&SymOp::IDENTITY)
    }
}

/// Parses one component such as `-x+y+1/2` into rotation coefficients and
/// a translation.
fn parse_component(text: &str) -> Option<([i32; 3], f64)> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.is_empty() {
        return None;
    }
    let mut coefficients = [0; 3];
    let mut shift = 0.0;
    let mut i = 0;
    while i < chars.len() {
        let mut sign = 1.0;
        while i < chars.len() && matches!(chars[i], '+' | '-') {
            if chars[i] == '-' {
                sign = -sign;
            }
            i += 1;
        }
        // Optional number: integer, decimal or fraction.
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
            i += 1;
        }
        let mut number: Option<f64> = if i > start {
            Some(chars[start..i].iter().collect::<String>().parse().ok()?)
        } else {
            None
        };
        if i < chars.len() && chars[i] == '/' {
            i += 1;
            let den_start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let den: f64 = chars[den_start..i].iter().collect::<String>().parse().ok()?;
            if den == 0.0 {
                return None;
            }
            number = Some(number? / den);
        }
        if i < chars.len() && chars[i] == '*' {
            i += 1;
        }
        let axis = chars.get(i).and_then(|c| match c.to_ascii_lowercase() {
            'x' => Some(0),
            'y' => Some(1),
            'z' => Some(2),
            _ => None,
        });
        match (number, axis) {
            (_, Some(axis)) => {
                let coefficient = number.unwrap_or(1.0) * sign;
                if coefficient.fract() != 0.0 {
                    return None;
                }
                coefficients[axis] += coefficient as i32;
                i += 1;
            }
            (Some(value), None) => shift += sign * value,
            (None, None) => return None,
        }
    }
    Some((coefficients, shift))
}

/// Reduces a fractional coordinate into [0, 1), mapping values a hair
/// below 1 to 0.
pub fn wrap(x: f64) -> f64 {
    let w = x - x.floor();
    if w >= 1.0 - 1e-10 { 0.0 } else { w }
}

/// Moves a coordinate written with a few decimals (`0.3333`, `0.667`) onto
/// the multiple of 1/12 it stands for, when within `tolerance`. Thirds,
/// sixths and twelfths are the special positions decimals cannot write.
pub fn snap_fraction(x: f64, tolerance: f64) -> f64 {
    let k = (x * 12.0).round();
    if (x - k / 12.0).abs() < tolerance { k / 12.0 } else { x }
}

impl fmt::Display for SymOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for row in 0..3 {
            if row > 0 {
                f.write_str(",")?;
            }
            let mut out = String::new();
            for (axis, name) in ['x', 'y', 'z'].into_iter().enumerate() {
                match self.rotation[row][axis] {
                    0 => {}
                    1 => out.push_str(&format!("+{name}")),
                    -1 => out.push_str(&format!("-{name}")),
                    c => out.push_str(&format!("{c:+}{name}")),
                }
            }
            let t = self.translation[row];
            if t.abs() > 1e-9 {
                out.push_str(&fraction_text(t));
            }
            if out.is_empty() {
                out.push('0');
            }
            f.write_str(out.strip_prefix('+').unwrap_or(&out))?;
        }
        Ok(())
    }
}

/// `0.5` → `+1/2`, `-0.25` → `-1/4`; falls back to decimals.
fn fraction_text(t: f64) -> String {
    for den in [1, 2, 3, 4, 6, 8, 12, 24] {
        let num = (t * f64::from(den)).round();
        if (t - num / f64::from(den)).abs() < 1e-6 {
            return if den == 1 { format!("{num:+}") } else { format!("{num:+}/{den}") };
        }
    }
    format!("{t:+.6}")
}

/// Distinct images of `fractional` under `ops`, wrapped into the unit cell.
/// Images closer than `tolerance` Å (periodically) count as one.
pub fn orbit(ops: &[SymOp], fractional: DVec3, lattice: &Lattice, tolerance: f64) -> Vec<DVec3> {
    let mut images: Vec<DVec3> = Vec::with_capacity(ops.len());
    for op in ops {
        let image = op.apply(fractional).map(wrap);
        if !images.iter().any(|&p| lattice.periodic_distance(p, image) < tolerance) {
            images.push(image);
        }
    }
    images
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lattice::LatticeParameters;

    #[test]
    fn parses_common_forms() {
        let op = SymOp::parse("-x+1/2, y, -z").unwrap();
        assert_eq!(op.rotation, [[-1, 0, 0], [0, 1, 0], [0, 0, -1]]);
        assert_eq!(op.translation, DVec3::new(0.5, 0.0, 0.0));

        let op = SymOp::parse("x-y,x,z+1/6").unwrap();
        assert_eq!(op.rotation, [[1, -1, 0], [1, 0, 0], [0, 0, 1]]);
        assert!((op.translation.z - 1.0 / 6.0).abs() < 1e-15);

        let op = SymOp::parse("'1/2+X,1/2-Y,-Z'").unwrap();
        assert_eq!(op.rotation, [[1, 0, 0], [0, -1, 0], [0, 0, -1]]);
        assert_eq!(op.translation, DVec3::new(0.5, 0.5, 0.0));

        let op = SymOp::parse("y+0.25,-x+0.75,z,+1").unwrap();
        assert_eq!(op.translation, DVec3::new(0.25, 0.75, 0.0));
        assert_eq!(SymOp::parse("x,y,z").unwrap(), SymOp::IDENTITY);
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(SymOp::parse("x,y"), Err(SymOpError::ComponentCount(_))));
        assert!(matches!(SymOp::parse("x,y,q"), Err(SymOpError::Syntax(_))));
        assert!(matches!(SymOp::parse("x,x,z"), Err(SymOpError::NotARotation(_))));
        assert!(matches!(SymOp::parse("x/2,y,z"), Err(SymOpError::Syntax(_))));
    }

    #[test]
    fn displays_in_cif_style() {
        for text in ["-x+1/2,y,-z", "x-y,x,z+1/6", "-y+3/4,x+1/4,z", "x,y,z"] {
            assert_eq!(SymOp::parse(text).unwrap().to_string(), text);
        }
        assert_eq!(SymOp::parse("1/2+x,y,z").unwrap().to_string(), "x+1/2,y,z");
    }

    #[test]
    fn composition_matches_sequential_application() {
        let a = SymOp::parse("-y,x-y,z+1/3").unwrap();
        let b = SymOp::parse("-x+1/2,-y,z+1/2").unwrap();
        let p = DVec3::new(0.1, 0.27, 0.6);
        let direct = a.apply(b.apply(p));
        assert!((a.compose(&b).apply(p) - direct).length() < 1e-12);
    }

    #[test]
    fn threefold_axis_closes() {
        let op = SymOp::parse("-y,x-y,z").unwrap();
        let cube = op.compose(&op).compose(&op);
        assert!(cube.is_identity());
    }

    #[test]
    fn orbit_respects_special_positions() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.0)).unwrap();
        // Point group 4/mmm-like subset: inversion and a mirror.
        let ops: Vec<SymOp> = ["x,y,z", "-x,-y,-z", "-x,y,z", "x,-y,-z"]
            .iter()
            .map(|s| SymOp::parse(s).unwrap())
            .collect();
        assert_eq!(orbit(&ops, DVec3::new(0.1, 0.2, 0.3), &lattice, 0.01).len(), 4);
        assert_eq!(orbit(&ops, DVec3::new(0.0, 0.2, 0.3), &lattice, 0.01).len(), 2);
        assert_eq!(orbit(&ops, DVec3::new(0.5, 0.0, 0.0), &lattice, 0.01).len(), 1);
    }

    #[test]
    fn wrapping_and_snapping() {
        assert_eq!(wrap(-0.25), 0.75);
        assert_eq!(wrap(1.0), 0.0);
        assert_eq!(wrap(-1e-17), 0.0);
        assert_eq!(snap_fraction(0.3333, 5e-4), 1.0 / 3.0);
        assert_eq!(snap_fraction(0.667, 5e-4), 8.0 / 12.0);
        assert_eq!(snap_fraction(0.1253, 5e-4), 0.1253);
    }
}
