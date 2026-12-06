//! What a symmetry operation does in space, written the way International
//! Tables for Crystallography (Vol. A) lists them: `2(0,0,1/2) 0,y,1/4` is a
//! twofold screw along b through x = 0, z = 1/4; `c x,1/4,z` a c-glide
//! plane at y = 1/4; `-4+ 0,0,z; 0,0,0` a fourfold rotoinversion with its
//! inversion point at the origin.
//!
//! Operations are taken in the coordinates of their own cell. In a cell
//! other than the conventional one the symbols still describe the
//! operation, though the glide letters may differ from the tables'.

use glam::{DMat3, DVec3, IVec3};
use mergen3d_core::SymOp;

/// What kind of motion an operation is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Identity,
    /// A lattice translation not in the cell (e.g. a centering vector).
    Translation,
    Inversion,
    /// n-fold rotation, n = 2, 3, 4 or 6; a screw if it also moves along
    /// its axis.
    Rotation(u8),
    /// n-fold rotoinversion, n = 3, 4 or 6.
    Rotoinversion(u8),
    /// Mirror, or glide if it also moves within its plane.
    Reflection,
    /// Not a crystallographic operation (a file can list anything).
    Other,
}

/// An operation's geometric description.
#[derive(Clone, Debug, PartialEq)]
pub struct OpGeometry {
    pub kind: OpKind,
    /// `+` or `-` sense of a three-, four- or sixfold rotation (or
    /// rotoinversion): counterclockwise seen from the axis' positive end.
    pub sense: Option<char>,
    /// Translation along the axis (screws) or within the plane (glides),
    /// fractional; the whole translation for [`OpKind::Translation`]; zero
    /// otherwise.
    pub intrinsic: DVec3,
    /// Direction of a rotation axis; normal of a plane in the same
    /// coordinates (a row: the plane is `normal · x = constant`).
    pub direction: Option<IVec3>,
    /// The point, axis or plane it acts about: `0,0,0`, `x,x,0`,
    /// `x,1/4,z`, or `0,0,z; 0,0,0` for rotoinversions (axis; point).
    /// Empty for the identity and translations.
    pub location: String,
    /// A point of that location (fractional); for rotoinversions, the
    /// inversion point.
    pub point: Option<DVec3>,
}

impl OpGeometry {
    /// ITA symbol without the location: `1`, `t(1/2,1/2,0)`, `-1`, `2`,
    /// `3+`, `4-(0,0,3/4)`, `-6+`, `m`, `c`, `n(1/2,0,1/2)`.
    pub fn symbol(&self) -> String {
        let sense = self.sense.map(String::from).unwrap_or_default();
        let screw = if self.intrinsic.abs().max_element() > TOLERANCE {
            vector_text(self.intrinsic)
        } else {
            String::new()
        };
        match self.kind {
            OpKind::Identity => "1".to_owned(),
            OpKind::Translation => format!("t{}", vector_text(self.intrinsic)),
            OpKind::Inversion => "-1".to_owned(),
            OpKind::Rotation(n) => format!("{n}{sense}{screw}"),
            OpKind::Rotoinversion(n) => format!("-{n}{sense}"),
            OpKind::Reflection => match glide_letter(self.intrinsic) {
                letter @ ('m' | 'a' | 'b' | 'c') => letter.to_string(),
                letter => format!("{letter}{screw}"),
            },
            OpKind::Other => "?".to_owned(),
        }
    }

    /// The symbol and the location, as the tables list them.
    pub fn text(&self) -> String {
        if self.location.is_empty() {
            self.symbol()
        } else {
            format!("{} {}", self.symbol(), self.location)
        }
    }

    /// `twofold screw`, `c-glide`, `mirror`, `fourfold rotoinversion`.
    pub fn name(&self) -> String {
        let fold = |n: u8| match n {
            2 => "twofold",
            3 => "threefold",
            4 => "fourfold",
            _ => "sixfold",
        };
        let moves = self.intrinsic.abs().max_element() > TOLERANCE;
        match self.kind {
            OpKind::Identity => "identity".to_owned(),
            OpKind::Translation => "translation".to_owned(),
            OpKind::Inversion => "inversion".to_owned(),
            OpKind::Rotation(n) if moves => format!("{} screw", fold(n)),
            OpKind::Rotation(n) => format!("{} rotation", fold(n)),
            OpKind::Rotoinversion(n) => format!("{} rotoinversion", fold(n)),
            OpKind::Reflection if moves => format!("{}-glide", glide_letter(self.intrinsic)),
            OpKind::Reflection => "mirror".to_owned(),
            OpKind::Other => "not crystallographic".to_owned(),
        }
    }
}

const TOLERANCE: f64 = 1e-6;

/// Describes `op`.
pub fn geometry(op: &SymOp) -> OpGeometry {
    let det = op.determinant();
    let r = op.rotation;
    let trace = r[0][0] + r[1][1] + r[2][2];
    let w = op.translation;
    let mut out = OpGeometry {
        kind: OpKind::Other,
        sense: None,
        intrinsic: DVec3::ZERO,
        direction: None,
        location: String::new(),
        point: None,
    };
    // Kind and order from the determinant and trace (ITA Table 1.2.2.1).
    let (kind, order) = match (det, trace) {
        (1, 3) => (OpKind::Identity, 1),
        (1, -1) => (OpKind::Rotation(2), 2),
        (1, 0) => (OpKind::Rotation(3), 3),
        (1, 1) => (OpKind::Rotation(4), 4),
        (1, 2) => (OpKind::Rotation(6), 6),
        (-1, -3) => (OpKind::Inversion, 2),
        (-1, 1) => (OpKind::Reflection, 2),
        (-1, 0) => (OpKind::Rotoinversion(3), 6),
        (-1, -1) => (OpKind::Rotoinversion(4), 4),
        (-1, -2) => (OpKind::Rotoinversion(6), 6),
        _ => return out,
    };
    if power(&r, order) != IDENTITY {
        return out;
    }
    out.kind = kind;
    let m = op.rotation_matrix();
    let minus_identity = m - DMat3::IDENTITY;
    match kind {
        OpKind::Identity => {
            let t = w - w.round();
            if t.abs().max_element() > TOLERANCE {
                out.kind = OpKind::Translation;
                out.intrinsic = w.map(wrap);
            }
        }
        OpKind::Inversion => {
            out.point = Some(0.5 * w);
            out.location = point_text(0.5 * w);
        }
        OpKind::Rotation(n) => {
            let axis = rotation_axis(&r, i32::from(n));
            if n > 2 {
                out.sense = Some(sense(&r, axis));
            }
            // Screw part: the mean translation over one turn, along the axis.
            let along = sum_of_powers(&r, order) * w / f64::from(order);
            let u = axis.as_dvec3();
            let s = wrap(along.dot(u) / u.length_squared());
            let screw = if s.abs() > TOLERANCE { s * u } else { DVec3::ZERO };
            out.intrinsic = screw;
            out.direction = Some(axis);
            // The rest of the translation only moves the axis off the origin.
            let point = solve_pinned(minus_identity, -(w - along), first_nonzero(axis));
            out.point = Some(point);
            out.location = line_through(point, axis);
        }
        OpKind::Rotoinversion(n) => {
            let minus = r.map(|row| row.map(|v| -v));
            let axis = rotation_axis(&minus, i32::from(n));
            out.sense = Some(sense(&minus, axis));
            out.direction = Some(axis);
            let point = minus_identity.inverse() * -w;
            out.point = Some(point);
            let line = line_through(point, axis);
            out.location = format!("{line}; {}", point_text(point));
        }
        OpKind::Reflection => {
            let normal = plane_normal(&r);
            let along = 0.5 * (w + m * w);
            out.intrinsic = shortest_in_plane(along, normal);
            out.direction = Some(normal);
            let (location, point) = plane(minus_identity, -(w - along), normal);
            out.location = location;
            out.point = Some(point);
        }
        OpKind::Translation | OpKind::Other => {}
    }
    out
}

type Matrix = [[i32; 3]; 3];
const IDENTITY: Matrix = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [[0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            *value = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn power(a: &Matrix, n: u32) -> Matrix {
    (0..n).fold(IDENTITY, |p, _| multiply(&p, a))
}

/// I + W + W² + … + Wⁿ⁻¹, as reals (columns stored as glam expects).
fn sum_of_powers(a: &Matrix, n: u32) -> DMat3 {
    let mut sum = [[0; 3]; 3];
    let mut p = IDENTITY;
    for _ in 0..n {
        for i in 0..3 {
            for j in 0..3 {
                sum[i][j] += p[i][j];
            }
        }
        p = multiply(&p, a);
    }
    DMat3::from_cols_array_2d(&sum.map(|row| row.map(f64::from))).transpose()
}

fn gcd(a: i32, b: i32) -> i32 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// The shortest integer vector along `v`, its first nonzero component
/// positive.
fn primitive(v: IVec3) -> IVec3 {
    let g = gcd(gcd(v.x, v.y), v.z).max(1);
    let v = v / g;
    let first = [v.x, v.y, v.z].into_iter().find(|&c| c != 0).unwrap_or(1);
    if first < 0 { -v } else { v }
}

/// Axis of a proper rotation of order `n`: the columns of I + W + … + Wⁿ⁻¹
/// all lie along it.
fn rotation_axis(r: &Matrix, n: i32) -> IVec3 {
    let mut sum = [[0; 3]; 3];
    let mut p = IDENTITY;
    for _ in 0..n {
        for i in 0..3 {
            for j in 0..3 {
                sum[i][j] += p[i][j];
            }
        }
        p = multiply(&p, r);
    }
    let column = |j: usize| IVec3::new(sum[0][j], sum[1][j], sum[2][j]);
    let best = (0..3).max_by_key(|&j| column(j).abs().element_sum()).unwrap_or(0);
    primitive(column(best))
}

/// `+` if the rotation turns counterclockwise seen from the tip of `axis`.
fn sense(r: &Matrix, axis: IVec3) -> char {
    let x = [IVec3::X, IVec3::Y, IVec3::Z]
        .into_iter()
        .find(|e| axis.cross(*e) != IVec3::ZERO)
        .unwrap_or(IVec3::X);
    let rx = IVec3::new(
        r[0][0] * x.x + r[0][1] * x.y + r[0][2] * x.z,
        r[1][0] * x.x + r[1][1] * x.y + r[1][2] * x.z,
        r[2][0] * x.x + r[2][1] * x.y + r[2][2] * x.z,
    );
    if axis.dot(x.cross(rx)) > 0 { '+' } else { '-' }
}

/// Normal of a mirror's plane: the rows of W − I all lie along it.
fn plane_normal(r: &Matrix) -> IVec3 {
    let row = |i: usize| {
        IVec3::new(
            r[i][0] - i32::from(i == 0),
            r[i][1] - i32::from(i == 1),
            r[i][2] - i32::from(i == 2),
        )
    };
    let best = (0..3).max_by_key(|&i| row(i).abs().element_sum()).unwrap_or(0);
    primitive(row(best))
}

/// `t` less the lattice vector in the plane (`normal · v = 0`) that
/// leaves it shortest.
fn shortest_in_plane(t: DVec3, normal: IVec3) -> DVec3 {
    let mut best = t;
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let v = IVec3::new(x, y, z);
                if normal.dot(v) != 0 {
                    continue;
                }
                let candidate = t - v.as_dvec3();
                let shorter = candidate.length_squared() < best.length_squared() - TOLERANCE;
                // Of equal ones, prefer the one without negative components.
                let tie = (candidate.length_squared() - best.length_squared()).abs() <= TOLERANCE
                    && candidate.min_element() > best.min_element() + TOLERANCE;
                if shorter || tie {
                    best = candidate;
                }
            }
        }
    }
    if (best - best.round()).abs().max_element() < TOLERANCE { DVec3::ZERO } else { best }
}

/// Glide letter from the translation within the plane: `m` if none.
fn glide_letter(t: DVec3) -> char {
    let t = t.map(wrap).to_array();
    let is = |v: f64, target: f64| (v - target).abs() < TOLERANCE;
    let nonzero = t.iter().filter(|&&v| !is(v, 0.0)).count();
    if nonzero == 0 {
        return 'm';
    }
    if t.iter().all(|&v| is(v, 0.0) || is(v, 0.5)) {
        if nonzero == 1 {
            return ['a', 'b', 'c'][t.iter().position(|&v| is(v, 0.5)).unwrap_or(0)];
        }
        return 'n';
    }
    if t.iter().all(|&v| [0.0, 0.25, 0.5, 0.75].iter().any(|&q| is(v, q))) {
        return 'd';
    }
    'g'
}

/// Reduces into [0, 1), values a hair below 1 to 0.
fn wrap(x: f64) -> f64 {
    let y = x - x.floor();
    if y > 1.0 - TOLERANCE { 0.0 } else { y }
}

/// Least-squares solution of `a x = b` with `x[fixed] = 0` (the system is
/// consistent and of full rank once that coordinate is pinned).
fn solve_pinned(a: DMat3, b: DVec3, fixed: usize) -> DVec3 {
    let free: Vec<usize> = (0..3).filter(|&i| i != fixed).collect();
    let column = |j: usize| a.col(j);
    let (c0, c1) = (column(free[0]), column(free[1]));
    let (m00, m01, m11) = (c0.dot(c0), c0.dot(c1), c1.dot(c1));
    let (r0, r1) = (c0.dot(b), c1.dot(b));
    let det = m00 * m11 - m01 * m01;
    let mut x = DVec3::ZERO;
    if det.abs() > 1e-12 {
        x[free[0]] = (r0 * m11 - r1 * m01) / det;
        x[free[1]] = (m00 * r1 - m01 * r0) / det;
    } else if m00 > 1e-12 {
        x[free[0]] = r0 / m00;
    } else if m11 > 1e-12 {
        x[free[1]] = r1 / m11;
    }
    x
}

/// `x,x,0`, `2x,x,1/4`: the line through `point` along `axis`, written
/// with the coordinate of the axis' first nonzero component as parameter.
fn line_through(point: DVec3, axis: IVec3) -> String {
    let i = first_nonzero(axis);
    let point = point - axis.as_dvec3() * (point[i] / f64::from(axis[i]));
    (0..3)
        .map(|j| {
            let mut coefficients = [0.0; 3];
            coefficients[i] = f64::from(axis[j]);
            affine_text(coefficients, point[j])
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The plane solving `a x = b` (a = W − I, rank 1) whose normal is
/// `normal`: `x,y,1/4`, `x,x+1/2,z`; and a point of it.
fn plane(a: DMat3, b: DVec3, normal: IVec3) -> (String, DVec3) {
    // One nonzero row k·normal of a gives normal · x = b[row] / k.
    let rows = a.transpose();
    let n = normal.as_dvec3();
    let row = (0..3).max_by(|&i, &j| rows.col(i).length().total_cmp(&rows.col(j).length()));
    let row = row.unwrap_or(0);
    let k = rows.col(row).dot(n) / n.length_squared();
    let constant = if k.abs() > 1e-12 { b[row] / k } else { 0.0 };
    // Solve for the last coordinate with a unit coefficient.
    let pivot = (0..3)
        .rev()
        .find(|&j| normal[j].abs() == 1)
        .unwrap_or_else(|| (0..3).rev().find(|&j| normal[j] != 0).unwrap_or(2));
    let p = f64::from(normal[pivot]);
    let text = (0..3)
        .map(|j| {
            let mut coefficients = [0.0; 3];
            if j == pivot {
                for k in (0..3).filter(|&k| k != pivot) {
                    coefficients[k] = -f64::from(normal[k]) / p;
                }
                affine_text(coefficients, constant / p)
            } else {
                coefficients[j] = 1.0;
                affine_text(coefficients, 0.0)
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    (text, n * constant / n.length_squared())
}

fn first_nonzero(v: IVec3) -> usize {
    (0..3).find(|&i| v[i] != 0).unwrap_or(0)
}

/// `0,1/2,1/4`.
fn point_text(p: DVec3) -> String {
    p.to_array().map(|v| affine_text([0.0; 3], v)).join(",")
}

/// `(0,0,1/2)`.
fn vector_text(v: DVec3) -> String {
    format!("({})", point_text(v))
}

/// `x-y+1/2`, `-2x`, `1/4`, `0`.
fn affine_text(coefficients: [f64; 3], constant: f64) -> String {
    let mut out = String::new();
    for (c, name) in coefficients.into_iter().zip(['x', 'y', 'z']) {
        if c.abs() < TOLERANCE {
            continue;
        }
        let sign = if c < 0.0 {
            "-"
        } else if out.is_empty() {
            ""
        } else {
            "+"
        };
        let magnitude =
            if (c.abs() - 1.0).abs() < TOLERANCE { String::new() } else { fraction(c.abs()) };
        out.push_str(&format!("{sign}{magnitude}{name}"));
    }
    if constant.abs() > TOLERANCE || out.is_empty() {
        let value = if constant.abs() > TOLERANCE { constant } else { 0.0 };
        let sign = if value < 0.0 {
            "-"
        } else if out.is_empty() {
            ""
        } else {
            "+"
        };
        out.push_str(&format!("{sign}{}", fraction(value.abs())));
    }
    out
}

/// `0.5` → `1/2`; decimals if no small denominator fits.
fn fraction(v: f64) -> String {
    for den in [1, 2, 3, 4, 6, 8, 12, 24] {
        let num = (v * f64::from(den)).round();
        if (v - num / f64::from(den)).abs() < 1e-5 {
            return if den == 1 { format!("{num}") } else { format!("{num}/{den}") };
        }
    }
    format!("{v:.4}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(op: &str) -> String {
        geometry(&SymOp::parse(op).unwrap()).text()
    }

    #[test]
    fn rotations_and_screws() {
        assert_eq!(text("x,y,z"), "1");
        assert_eq!(text("x+1/2,y+1/2,z"), "t(1/2,1/2,0)");
        assert_eq!(text("x+1,y,z"), "1");
        assert_eq!(text("-x,-y,z"), "2 0,0,z");
        assert_eq!(text("-x,y+1/2,-z+1/2"), "2(0,1/2,0) 0,y,1/4");
        assert_eq!(text("-y,x,z"), "4+ 0,0,z");
        assert_eq!(text("y,-x,z+3/4"), "4-(0,0,3/4) 0,0,z");
        assert_eq!(text("z,x,y"), "3+ x,x,x");
        assert_eq!(text("y,x,-z"), "2 x,x,0");
        assert_eq!(text("-y+1/2,-x+1/2,-z"), "2 x,-x+1/2,0");
        // Hexagonal: 6₁ and a twofold along [210].
        assert_eq!(text("x-y,x,z+1/6"), "6+(0,0,1/6) 0,0,z");
        assert_eq!(text("x,x-y,-z"), "2 2x,x,0");
        assert_eq!(text("x-y,-y,-z"), "2 x,0,0");
        let g = geometry(&SymOp::parse("-x,y+1/2,-z+1/2").unwrap());
        assert_eq!(g.name(), "twofold screw");
        assert_eq!(g.direction, Some(IVec3::Y));
    }

    #[test]
    fn inversions_and_rotoinversions() {
        assert_eq!(text("-x,-y,-z"), "-1 0,0,0");
        assert_eq!(text("-x+1/2,-y,-z+1/2"), "-1 1/4,0,1/4");
        assert_eq!(text("y,-x,-z"), "-4+ 0,0,z; 0,0,0");
        assert_eq!(text("-z,-x,-y"), "-3+ x,x,x; 0,0,0");
        let g = geometry(&SymOp::parse("y,-x,-z").unwrap());
        assert_eq!(g.name(), "fourfold rotoinversion");
    }

    #[test]
    fn mirrors_and_glides() {
        assert_eq!(text("x,y,-z"), "m x,y,0");
        assert_eq!(text("x,-y+1/2,z"), "m x,1/4,z");
        assert_eq!(text("x,-y,z+1/2"), "c x,0,z");
        // P2₁/n: the n-glide.
        assert_eq!(text("x+1/2,-y+1/2,z+1/2"), "n(1/2,0,1/2) x,1/4,z");
        assert_eq!(text("y,x,z"), "m x,x,z");
        assert_eq!(text("y+1/4,x+1/4,z+1/4"), "d(1/4,1/4,1/4) x,x,z");
        let g = geometry(&SymOp::parse("x,-y,z+1/2").unwrap());
        assert_eq!(g.name(), "c-glide");
        assert_eq!(geometry(&SymOp::parse("x+1/2,y,-z").unwrap()).symbol(), "a");
    }

    /// Every operation of every space group is described, and acts about
    /// the point it names.
    #[test]
    fn every_space_group_operation() {
        for number in 1..=230 {
            for op in crate::tables::operations_for_number(number).unwrap() {
                let g = geometry(&op);
                assert_ne!(g.kind, OpKind::Other, "{op} in {number}");
                let Some(point) = g.point else { continue };
                let moved = op.apply(point) - g.intrinsic - point;
                let off = (moved - moved.round()).abs().max_element();
                assert!(off < 1e-9, "{op} in {number}: {} leaves {point}", g.text());
                match (g.kind, g.direction) {
                    (OpKind::Reflection, Some(n)) => {
                        assert!(n.as_dvec3().dot(g.intrinsic).abs() < 1e-9, "{op}");
                    }
                    (OpKind::Rotation(_), Some(u)) => {
                        assert!(u.as_dvec3().cross(g.intrinsic).length() < 1e-9, "{op}");
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn not_crystallographic() {
        let op = SymOp { rotation: [[1, 1, 0], [0, 1, 0], [0, 0, 1]], translation: DVec3::ZERO };
        assert_eq!(geometry(&op).kind, OpKind::Other);
        assert_eq!(geometry(&op).text(), "?");
    }
}
