//! Crystallographic Information File (CIF 1.1, and CIF 2.0 syntax).

mod read;
pub mod syntax;
mod write;

use mergen3d_core::Structure;

use crate::{ReadError, WriteError};

/// Every data block with atom sites becomes a structure.
pub fn read(text: &str, warnings: &mut Vec<String>) -> Result<Vec<Structure>, ReadError> {
    let blocks = syntax::parse(text)
        .map_err(|e| ReadError::Parse { line: Some(e.line), message: e.message })?;
    read::structures(&blocks, warnings)
}

/// One data block per structure.
pub fn write(structures: &[Structure]) -> Result<String, WriteError> {
    let mut out = String::new();
    for (i, structure) in structures.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&write::write(structure)?);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use mergen3d_core::Element;

    pub(crate) const PEROVSKITE: &str = "\
data_SrTiO3
_chemical_name_common 'Strontium titanate'
_cell_length_a 3.905(1)
_cell_length_b 3.905(1)
_cell_length_c 3.905(1)
_cell_angle_alpha 90
_cell_angle_beta 90
_cell_angle_gamma 90
_symmetry_space_group_name_H-M 'P m -3 m'
_space_group_IT_number 221
loop_
_atom_site_label
_atom_site_type_symbol
_atom_site_fract_x
_atom_site_fract_y
_atom_site_fract_z
_atom_site_occupancy
_atom_site_B_iso_or_equiv
Sr1 Sr2+ 0 0 0 1 0.55
Ti1 Ti4+ 0.5 0.5 0.5 1 0.30
O1 O2- 0 0.5 0.5 1 0.60
";

    #[test]
    fn hm_symbol_alone_expands_the_cell() {
        let mut warnings = Vec::new();
        let structures = read(PEROVSKITE, &mut warnings).unwrap();
        let s = &structures[0];
        assert_eq!(s.title, "Strontium titanate");
        assert_eq!(s.atoms.len(), 5);
        assert_eq!(s.reduced_formula(), ("O3SrTi".into(), 1));
        assert_eq!(s.sites[1].oxidation, Some(4));
        let b_to_u = s.sites[0].u_iso.unwrap() * 8.0 * std::f64::consts::PI.powi(2);
        assert!((b_to_u - 0.55).abs() < 1e-12);
        assert!(
            warnings.iter().any(|w| w.contains("Hall") || w.contains("Hermann")),
            "{warnings:?}"
        );
        assert_eq!(s.symmetry.as_ref().unwrap().ops.len(), 48);
    }

    #[test]
    fn written_cif_reads_back_identically() {
        let mut warnings = Vec::new();
        let original = read(PEROVSKITE, &mut warnings).unwrap();
        let text = write(&original).unwrap();
        let again = read(&text, &mut Vec::new()).unwrap();
        let (a, b) = (&original[0], &again[0]);
        assert_eq!(a.title, b.title);
        assert_eq!(a.atoms.len(), b.atoms.len());
        assert_eq!(a.formula(), b.formula());
        assert_eq!(a.sites.len(), b.sites.len());
        for (p, q) in a.atoms.positions().iter().zip(b.atoms.positions()) {
            assert!(p.distance(*q) < 1e-5, "{p} vs {q}\n{text}");
        }
        let (pa, pb) = (a.lattice.unwrap().parameters(), b.lattice.unwrap().parameters());
        assert!((pa.a - pb.a).abs() < 1e-6);
        assert_eq!(b.sites[2].oxidation, Some(-2));
        assert!(text.contains("_space_group_symop_operation_xyz"));
    }

    #[test]
    fn explicit_operations_and_mixed_sites() {
        let text = "\
data_mixed
_cell_length_a 4.2
_cell_length_b 4.2
_cell_length_c 4.2
loop_
_space_group_symop_operation_xyz
x,y,z
-x,-y,-z
loop_
_atom_site_label
_atom_site_fract_x
_atom_site_fract_y
_atom_site_fract_z
_atom_site_occupancy
Mg1 0.1 0.2 0.3 0.6(1)
Ni1 0.1 0.2 0.3 0.4
Q1 0.5 0.5 0.5 1
";
        let mut warnings = Vec::new();
        let s = read(text, &mut warnings).unwrap().remove(0);
        assert_eq!(s.atoms.len(), 4, "two species × inversion pair");
        assert_eq!(s.atoms.elements()[0], Element::from_symbol("Mg").unwrap());
        assert!(warnings.iter().any(|w| w.contains("unknown element")), "{warnings:?}");
    }
}
