//! Atomic displacement parameters: anisotropic U as a Cartesian tensor, its
//! images under symmetry operations, and the probability ellipsoids drawn
//! from it (ORTEP-style).

use std::f64::consts::{FRAC_2_SQRT_PI, PI, SQRT_2};

use glam::{DMat3, DVec3};
use mergen3d_core::{Lattice, SymOp};

/// Cartesian U (Å²) from CIF's U11, U22, U33, U12, U13, U23, which refer to
/// the reciprocal-length-normalized cell axes: U = A N U* N Aᵀ with A the
/// cell vectors as columns and N = diag(|a*|, |b*|, |c*|)
/// (Grosse-Kunstleve & Adams 2002).
pub fn cartesian_u(lattice: &Lattice, [u11, u22, u33, u12, u13, u23]: [f64; 6]) -> DMat3 {
    let star = DMat3::from_cols(
        DVec3::new(u11, u12, u13),
        DVec3::new(u12, u22, u23),
        DVec3::new(u13, u23, u33),
    );
    let r = lattice.reciprocal();
    let n = DMat3::from_diagonal(DVec3::new(r.a().length(), r.b().length(), r.c().length()));
    let a = lattice.matrix();
    a * n * star * n * a.transpose()
}

/// Isotropic U (Å²) as a Cartesian tensor.
pub fn isotropic_u(u: f64) -> DMat3 {
    DMat3::from_diagonal(DVec3::splat(u))
}

/// The Cartesian U of an atom made by `op` from the atom with Cartesian U:
/// R U Rᵀ, with R the operation's rotation in Cartesian coordinates.
pub fn transform_u(lattice: &Lattice, op: &SymOp, u: DMat3) -> DMat3 {
    let a = lattice.matrix();
    let r = a * op.rotation_matrix() * a.inverse();
    r * u * r.transpose()
}

/// The operation among `ops` that takes the fractional position `site` to
/// `atom` (within `tolerance` Å, any lattice translation apart).
pub fn generating_op<'a>(
    ops: &'a [SymOp],
    site: DVec3,
    atom: DVec3,
    lattice: &Lattice,
    tolerance: f64,
) -> Option<&'a SymOp> {
    ops.iter().find(|op| lattice.periodic_distance(op.apply(site), atom) < tolerance)
}

/// Eigenvalues of a symmetric matrix, largest first (Smith 1961).
pub fn symmetric_eigenvalues(m: DMat3) -> [f64; 3] {
    let (a, b, c) = (m.x_axis, m.y_axis, m.z_axis);
    let off = b.x * b.x + c.x * c.x + c.y * c.y;
    let q = (a.x + b.y + c.z) / 3.0;
    if off <= 1e-30 * q.abs().max(1e-300) {
        let mut d = [a.x, b.y, c.z];
        d.sort_by(|x, y| y.total_cmp(x));
        return d;
    }
    let p2 = (a.x - q).powi(2) + (b.y - q).powi(2) + (c.z - q).powi(2) + 2.0 * off;
    let p = (p2 / 6.0).sqrt();
    let shifted = (m - DMat3::from_diagonal(DVec3::splat(q))) * (1.0 / p);
    let r = (shifted.determinant() / 2.0).clamp(-1.0, 1.0);
    let phi = r.acos() / 3.0;
    let largest = q + 2.0 * p * phi.cos();
    let smallest = q + 2.0 * p * (phi + 2.0 * PI / 3.0).cos();
    [largest, 3.0 * q - largest - smallest, smallest]
}

/// U_eq: a third of the trace (Fischer & Tillmanns 1988).
pub fn equivalent_u(u: DMat3) -> f64 {
    (u.x_axis.x + u.y_axis.y + u.z_axis.z) / 3.0
}

/// Error function, to 1.2e-7 (Numerical Recipes' erfc by Chebyshev fit).
fn erf(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.5 * z);
    let poly = -z * z - 1.265_512_23
        + t * (1.000_023_68
            + t * (0.374_091_96
                + t * (0.096_784_18
                    + t * (-0.186_288_06
                        + t * (0.278_868_07
                            + t * (-1.135_203_98
                                + t * (1.488_515_87 + t * (-0.822_152_23 + t * 0.170_872_77))))))));
    let erfc = t * poly.exp();
    if x >= 0.0 { 1.0 - erfc } else { erfc - 1.0 }
}

/// Probability that a displacement lies within the ellipsoid scaled by `k`
/// (the chi distribution with three degrees of freedom).
fn probability_within(k: f64) -> f64 {
    erf(k / SQRT_2) - FRAC_2_SQRT_PI / SQRT_2 * k * (-0.5 * k * k).exp()
}

/// Scale of the ellipsoid that holds the atom with `probability` (0 to 1):
/// 1.5382 for the usual 50 %.
pub fn probability_scale(probability: f64) -> f64 {
    let p = probability.clamp(1e-6, 0.999_999);
    let (mut lo, mut hi) = (0.0, 10.0);
    for _ in 0..80 {
        let mid = 0.5 * (lo + hi);
        if probability_within(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// The surface x M xᵀ = 1 of the ellipsoid of `u` at scale `k`, and the
/// radius of the sphere that holds it; `None` unless U is positive definite.
pub fn ellipsoid(u: DMat3, k: f64) -> Option<(DMat3, f64)> {
    let [largest, _, smallest] = symmetric_eigenvalues(u);
    if smallest.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !largest.is_finite() {
        return None;
    }
    Some((u.inverse() * (1.0 / (k * k)), k * largest.sqrt()))
}

#[cfg(test)]
mod tests {
    use mergen3d_core::LatticeParameters;

    use super::*;

    fn close(a: DMat3, b: DMat3) -> bool {
        a.abs_diff_eq(b, 1e-12)
    }

    #[test]
    fn orthogonal_cells_keep_their_u() {
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 4.0,
            b: 5.0,
            c: 6.0,
            alpha: 90.0,
            beta: 90.0,
            gamma: 90.0,
        })
        .unwrap();
        let u = cartesian_u(&lattice, [0.01, 0.02, 0.03, 0.004, 0.005, 0.006]);
        let expected = DMat3::from_cols(
            DVec3::new(0.01, 0.004, 0.005),
            DVec3::new(0.004, 0.02, 0.006),
            DVec3::new(0.005, 0.006, 0.03),
        );
        assert!(close(u, expected), "{u}");
        assert!((equivalent_u(u) - 0.02).abs() < 1e-15);
    }

    #[test]
    fn oblique_cells_keep_the_equivalent_u_of_isotropic_atoms() {
        // An isotropic atom has U_ij = U_iso cos(a*_i, a*_j); in a
        // monoclinic cell the angle between a* and c* is 180° − β.
        let lattice = Lattice::from_parameters(LatticeParameters {
            a: 5.0,
            b: 6.0,
            c: 7.0,
            alpha: 90.0,
            beta: 110.0,
            gamma: 90.0,
        })
        .unwrap();
        let beta = 110f64.to_radians();
        let u_iso = 0.02;
        let u13 = -u_iso * beta.cos();
        let u = cartesian_u(&lattice, [u_iso, u_iso, u_iso, 0.0, u13, 0.0]);
        assert!(close(u, isotropic_u(u_iso)), "{u}");
    }

    #[test]
    fn symmetry_rotates_the_tensor() {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(4.0)).unwrap();
        let u = cartesian_u(&lattice, [0.01, 0.02, 0.03, 0.004, 0.005, 0.006]);
        let two_fold = SymOp::parse("-x,-y,z").unwrap();
        let turned = transform_u(&lattice, &two_fold, u);
        assert!((turned.y_axis.x - 0.004).abs() < 1e-15, "U12 keeps its sign");
        assert!((turned.z_axis.x + 0.005).abs() < 1e-15, "U13 changes sign");
        let four_fold = SymOp::parse("-y,x,z").unwrap();
        let turned = transform_u(&lattice, &four_fold, u);
        assert!((turned.x_axis.x - 0.02).abs() < 1e-15 && (turned.y_axis.y - 0.01).abs() < 1e-15);
        let ops: Vec<SymOp> =
            ["x,y,z", "-y,x,z", "-x,-y,z"].iter().map(|s| SymOp::parse(s).unwrap()).collect();
        let site = DVec3::new(0.1, 0.2, 0.3);
        let atom = DVec3::new(0.8, 0.1, 1.3);
        assert_eq!(generating_op(&ops, site, atom, &lattice, 1e-3), Some(&ops[1]));
    }

    #[test]
    fn eigenvalues_of_symmetric_matrices() {
        let m = DMat3::from_cols(
            DVec3::new(2.0, 1.0, 0.0),
            DVec3::new(1.0, 2.0, 0.0),
            DVec3::new(0.0, 0.0, 5.0),
        );
        let [a, b, c] = symmetric_eigenvalues(m);
        assert!((a - 5.0).abs() < 1e-12 && (b - 3.0).abs() < 1e-12 && (c - 1.0).abs() < 1e-12);
        assert_eq!(symmetric_eigenvalues(isotropic_u(0.5)), [0.5; 3]);
    }

    #[test]
    fn probability_scales_match_ortep() {
        assert!((probability_scale(0.5) - 1.5382).abs() < 1e-4);
        assert!((probability_scale(0.9) - 2.5003).abs() < 1e-3);
        assert!((probability_scale(0.99) - 3.3682).abs() < 1e-3);
        assert!(probability_within(1.0) < probability_within(2.0));
    }

    #[test]
    fn ellipsoids_need_positive_definite_tensors() {
        let k = probability_scale(0.5);
        let (m, reach) = ellipsoid(isotropic_u(0.04), k).unwrap();
        assert!((reach - 0.2 * k).abs() < 1e-12);
        // A point on the surface along x.
        let p = DVec3::X * reach;
        assert!((p.dot(m * p) - 1.0).abs() < 1e-12);
        let flat = DMat3::from_diagonal(DVec3::new(0.01, 0.02, -0.001));
        assert!(ellipsoid(flat, k).is_none());
    }
}
