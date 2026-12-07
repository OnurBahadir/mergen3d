//! Structure builder operations: moving, adding, removing and changing
//! atoms, and fixing them for relaxations. Each computes an [`Edit`] from
//! the structure as it is, for [`History`](crate::edit::History) to apply
//! and undo.
//!
//! A crystal with a space group can keep it: operations then change the
//! sites of its asymmetric unit and the atoms of the cell are expanded from
//! them again, so equivalent atoms change together (a site leaving a
//! special position gains atoms). Otherwise, or when asked not to keep it,
//! the structure is reduced to P1 first, where every atom is free.

use glam::{DMat3, DVec3};

use crate::edit::{Edit, ReplaceContents, SetColumn, SetPositions, SetSpecies, SpeciesSite};
use crate::element::Element;
use crate::lattice::Lattice;
use crate::structure::{
    Atoms, Column, ColumnData, DeclaredSymmetry, ExpandOptions, Site, Structure, site_images,
};
use crate::symop::{SymOp, wrap};

/// The per-atom column of selective dynamics: three flags per atom, true
/// where it may move along x, y or z, as POSCAR writes them.
pub const FREE_AXES: &str = "selective_dynamics";

/// How far (Å) an atom may lie from the image of its site that made it:
/// positions snap when expanded.
const ORBIT_TOLERANCE: f64 = 0.05;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum BuildError {
    #[error("there is no atom {0}")]
    NoAtom(u32),
    #[error("no atoms were given")]
    Nothing,
    #[error("a molecule has no cell")]
    NotCrystal,
    #[error("there is no site {0}")]
    NoSite(usize),
    #[error("the sites have no positions to edit")]
    NoSitePositions,
    #[error("the matrix makes no cell (its determinant is zero)")]
    Singular,
    #[error("the new cell would hold {0} atoms, more than the limit of 10,000,000")]
    TooMany(usize),
    #[error(
        "the new cell holds {atoms} atoms where its volume asks for {expected:.2}: \
         the structure does not repeat with these translations"
    )]
    Mismatch { atoms: usize, expected: f64 },
    #[error("there are no atoms to choose from")]
    NoCandidates,
}

/// How close (Å) a site must come to an image of an earlier one of the
/// same element to merge into it when a new space group makes them
/// equivalent.
const MERGE_SITES: f64 = 0.1;

/// Whether edits can keep `structure`'s space group: a crystal whose
/// operations are more than the identity, every site with a position (as
/// a CIF's asymmetric unit gives).
pub fn has_space_group(structure: &Structure) -> bool {
    structure.lattice.is_some()
        && structure.symmetry.as_ref().is_some_and(|s| s.ops.iter().any(|op| !op.is_identity()))
        && structure.sites.iter().all(|s| s.fract.is_some())
}

/// The symmetry of a crystal in P1.
pub fn p1_symmetry() -> DeclaredSymmetry {
    DeclaredSymmetry {
        hm_symbol: Some("P 1".into()),
        hall_symbol: Some("P 1".into()),
        number: Some(1),
        ops: vec![SymOp::IDENTITY],
    }
}

/// Reduces a crystal with a space group to P1, if it has one.
pub fn reduce_to_p1(structure: &Structure) -> Option<Box<dyn Edit>> {
    has_space_group(structure).then(|| {
        Box::new(ReplaceContents::new("Reduce to P1", reduced(structure))) as Box<dyn Edit>
    })
}

/// `structure` in P1: every atom free, the symmetry only the identity.
/// Each site becomes a group of its atoms without a position, keeping its
/// label; a site with anisotropic displacements is split into one group per
/// atom (`O1_1`, `O1_2`, …), each turned by the operation that made it.
pub fn reduced(structure: &Structure) -> Structure {
    let ops = structure.operations();
    let per_site = atoms_per_site(structure);
    let mut sites = Vec::with_capacity(structure.sites.len());
    let mut atom_sites = vec![0u32; structure.atoms.len()];
    for (index, site) in structure.sites.iter().enumerate() {
        let atoms = &per_site[index];
        if atoms.is_empty() {
            continue;
        }
        let turned = match (site.u_aniso, site.fract, structure.lattice) {
            (Some(u), Some(from), Some(lattice)) if atoms.len() > 1 => Some((u, from, lattice)),
            _ => None,
        };
        if let Some((u, from, lattice)) = turned {
            for (k, &atom) in atoms.iter().enumerate() {
                let to = lattice.to_fractional(structure.atoms.positions()[atom]);
                let mut part = site.clone();
                part.label = format!("{}_{}", site.label, k + 1);
                part.fract = None;
                part.u_aniso = Some(match generating(&ops, from, to, &lattice) {
                    Some(op) => turned_u(&lattice, op, u),
                    None => u,
                });
                atom_sites[atom] = sites.len() as u32;
                sites.push(part);
            }
        } else {
            for &atom in atoms {
                atom_sites[atom] = sites.len() as u32;
            }
            sites.push(Site { fract: None, ..site.clone() });
        }
    }
    let mut out = structure.clone();
    for (atom, &site) in atom_sites.iter().enumerate() {
        let (element, occupancy, _) = out.atoms.species(atom);
        out.atoms.set_species(atom, element, occupancy, site);
    }
    out.sites = sites;
    if out.lattice.is_some() {
        out.symmetry = Some(p1_symmetry());
    }
    out
}

/// Moves atoms to new Cartesian positions (Å); `moves` pairs each atom with
/// where it goes. Keeping the space group, each site follows the first of
/// its atoms in `moves`, and its equivalent atoms move with it.
pub fn move_atoms(
    structure: &Structure,
    moves: &[(u32, DVec3)],
    keep: bool,
) -> Result<Box<dyn Edit>, BuildError> {
    place_atoms(structure, moves, keep, "Move")
}

/// [`move_atoms`], the edit named with `verb` ("Turn 3 atoms").
pub fn place_atoms(
    structure: &Structure,
    moves: &[(u32, DVec3)],
    keep: bool,
    verb: &str,
) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, moves.iter().map(|m| m.0))?;
    let description = format!("{verb} {}", noun(moves.len(), "atom"));
    Ok(match form(structure, keep) {
        Form::Free(_) => Box::new(SetPositions::new(
            description,
            moves.iter().map(|m| m.0).collect(),
            moves.iter().map(|m| m.1).collect(),
        )),
        Form::Reduced(mut reduced) => {
            let positions = reduced.atoms.positions_mut();
            for &(atom, to) in moves {
                positions[atom as usize] = to;
            }
            Box::new(ReplaceContents::new(description, *reduced))
        }
        Form::Symmetric(s) => {
            let lattice = s.lattice.expect("a crystal");
            let ops = s.operations();
            let mut sites = s.sites.clone();
            let mut moved = vec![false; sites.len()];
            for &(atom, to) in moves {
                let index = s.atoms.sites()[atom as usize] as usize;
                if std::mem::replace(&mut moved[index], true) {
                    continue;
                }
                let from = sites[index].fract.expect("sites have positions");
                let at = lattice.to_fractional(s.atoms.positions()[atom as usize]);
                // The site moves so that this atom, its image, goes to `to`.
                let rotation = generating(&ops, from, at, &lattice)
                    .map_or(DMat3::IDENTITY, SymOp::rotation_matrix);
                let delta = lattice.to_fractional(to) - at;
                sites[index].fract = Some((from + rotation.inverse() * delta).map(wrap));
            }
            let origin: Vec<Option<u32>> = (0..sites.len() as u32).map(Some).collect();
            Box::new(ReplaceContents::new(description, expanded(s, sites, &origin)))
        }
    })
}

/// Removes atoms. Keeping the space group, the sites of the atoms go, with
/// all their equivalent atoms. Sites left without atoms are dropped.
pub fn delete_atoms(
    structure: &Structure,
    atoms: &[u32],
    keep: bool,
) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, atoms.iter().copied())?;
    if atoms.is_empty() {
        return Err(BuildError::Nothing);
    }
    let edited = match form(structure, keep) {
        Form::Symmetric(s) => {
            let mut gone = vec![false; s.sites.len()];
            for &atom in atoms {
                gone[s.atoms.sites()[atom as usize] as usize] = true;
            }
            let (sites, origin): (Vec<Site>, Vec<Option<u32>>) = s
                .sites
                .iter()
                .enumerate()
                .filter(|(i, _)| !gone[*i])
                .map(|(i, site)| (site.clone(), Some(i as u32)))
                .unzip();
            expanded(s, sites, &origin)
        }
        Form::Free(s) => without_atoms(s, atoms),
        Form::Reduced(reduced) => without_atoms(&reduced, atoms),
    };
    let removed = structure.atoms.len() - edited.atoms.len();
    Ok(Box::new(ReplaceContents::new(format!("Delete {}", noun(removed, "atom")), edited)))
}

/// Adds atoms of the given elements at Cartesian positions (Å). Keeping the
/// space group, each becomes a new site labelled after its element (`O3`)
/// and its equivalent atoms appear with it; otherwise each joins the group
/// of its element.
pub fn add_atoms(
    structure: &Structure,
    atoms: &[(Element, DVec3)],
    keep: bool,
) -> Result<Box<dyn Edit>, BuildError> {
    if atoms.is_empty() {
        return Err(BuildError::Nothing);
    }
    let edited = match form(structure, keep) {
        Form::Symmetric(s) => {
            let lattice = s.lattice.expect("a crystal");
            let mut sites = s.sites.clone();
            let mut origin: Vec<Option<u32>> = (0..sites.len() as u32).map(Some).collect();
            for &(element, position) in atoms {
                let label = next_label(&sites, element);
                let fract = lattice.to_fractional(position).map(wrap);
                sites.push(Site::new(label, element).at(fract));
                origin.push(None);
            }
            expanded(s, sites, &origin)
        }
        Form::Free(s) => with_atoms(s.clone(), atoms),
        Form::Reduced(reduced) => with_atoms(*reduced, atoms),
    };
    let added = edited.atoms.len() - structure.atoms.len();
    let first = atoms[0].0;
    let description = if atoms.iter().all(|a| a.0 == first) {
        match added {
            1 => format!("Add {}", first.symbol()),
            n => format!("Add {n} {}", first.symbol()),
        }
    } else {
        format!("Add {}", noun(added, "atom"))
    };
    Ok(Box::new(ReplaceContents::new(description, edited)))
}

/// Changes the element of atoms. Keeping the space group, their sites
/// change (and are relabelled, `Ti1` → `Zr1`), so equivalent atoms do too.
pub fn set_element(
    structure: &Structure,
    atoms: &[u32],
    element: Element,
    keep: bool,
) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, atoms.iter().copied())?;
    if atoms.is_empty() {
        return Err(BuildError::Nothing);
    }
    let description = format!("Change {} to {}", noun(atoms.len(), "atom"), element.symbol());
    Ok(match form(structure, keep) {
        Form::Symmetric(s) => {
            let mut edited = s.clone();
            let mut changed = vec![false; s.sites.len()];
            for &atom in atoms {
                changed[s.atoms.sites()[atom as usize] as usize] = true;
            }
            for index in (0..edited.sites.len()).filter(|&i| changed[i]) {
                let old = edited.sites[index].element;
                let suffix =
                    edited.sites[index].label.strip_prefix(old.symbol()).map(str::to_owned);
                let wanted = suffix.map(|rest| format!("{}{rest}", element.symbol()));
                let free = wanted.filter(|label| {
                    edited.sites.iter().enumerate().all(|(i, s)| i == index || &s.label != label)
                });
                let label = free.unwrap_or_else(|| next_label(&edited.sites, element));
                let site = &mut edited.sites[index];
                site.label = label;
                site.element = element;
                site.oxidation = None;
            }
            for atom in 0..edited.atoms.len() {
                let (_, occupancy, site) = edited.atoms.species(atom);
                if changed[site as usize] {
                    edited.atoms.set_species(atom, element, occupancy, site);
                }
            }
            Box::new(ReplaceContents::new(description, edited))
        }
        Form::Free(s) => {
            let site = match group_of(s, element) {
                Some(index) => SpeciesSite::Existing(index),
                None => SpeciesSite::New(Site::new(element.symbol(), element)),
            };
            Box::new(SetSpecies::new(description, atoms.to_vec(), element, site))
        }
        Form::Reduced(mut reduced) => {
            let site = reduced.element_site(element);
            for &atom in atoms {
                let (_, occupancy, _) = reduced.atoms.species(atom as usize);
                reduced.atoms.set_species(atom as usize, element, occupancy, site);
            }
            Box::new(ReplaceContents::new(description, *reduced))
        }
    })
}

/// Fixes atoms along the axes where `fixed` is `Some(true)` and frees them
/// along those where it is `Some(false)`; `None` leaves an axis as it is
/// for each atom (selective dynamics). The column goes when no atom stays
/// fixed.
pub fn set_fixed(
    structure: &Structure,
    atoms: &[u32],
    fixed: [Option<bool>; 3],
) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, atoms.iter().copied())?;
    if atoms.is_empty() || fixed == [None; 3] {
        return Err(BuildError::Nothing);
    }
    let mut flags = free_flags(structure).unwrap_or_else(|| vec![true; 3 * structure.atoms.len()]);
    for &atom in atoms {
        for (axis, fix) in fixed.iter().enumerate() {
            if let Some(fix) = fix {
                flags[3 * atom as usize + axis] = !fix;
            }
        }
    }
    let column = (!flags.iter().all(|&free| free)).then(|| Column {
        name: FREE_AXES.into(),
        data: ColumnData::Logical { width: 3, values: flags },
    });
    let axes = |want: bool| -> String {
        ["x", "y", "z"]
            .iter()
            .zip(fixed)
            .filter(|(_, f)| *f == Some(want))
            .map(|(n, _)| *n)
            .collect()
    };
    let (fix, free) = (axes(true), axes(false));
    let whole = fix.len() + free.len() == 3 && (fix.is_empty() || free.is_empty());
    let part =
        |verb: &str, axes: &str| if whole { verb.to_owned() } else { format!("{verb} {axes}") };
    let action = match (fix.is_empty(), free.is_empty()) {
        (false, true) => part("Fix", &fix),
        (true, false) => part("Free", &free),
        _ => format!("Fix {fix}, free {free}"),
    };
    let description = match atoms.len() {
        1 if !whole => format!("{action} of 1 atom"),
        n if whole => format!("{action} {}", noun(n, "atom")),
        n => format!("{action} of {}", noun(n, "atom")),
    };
    Ok(Box::new(SetColumn::new(description, FREE_AXES, column)))
}

/// The axes along which atom `index` is fixed.
pub fn fixed_axes(structure: &Structure, index: usize) -> [bool; 3] {
    match structure.column(FREE_AXES) {
        Some(Column { data: ColumnData::Logical { width: 3, values }, .. })
            if values.len() >= 3 * (index + 1) =>
        {
            [0, 1, 2].map(|axis| !values[3 * index + axis])
        }
        _ => [false; 3],
    }
}

/// Whether a structure is edited by its sites (the asymmetric unit of a
/// CIF: every site has a position) rather than atom by atom. So is a
/// crystal without sites yet.
pub fn lists_sites(structure: &Structure) -> bool {
    structure.lattice.is_some() && structure.sites.iter().all(|s| s.fract.is_some())
}

/// Changes the cell. Keeping fractional coordinates, the atoms (and the
/// space group) follow it; keeping Cartesian positions, sites with
/// positions are reduced to P1 first, as they would no longer match.
pub fn set_lattice(
    structure: &Structure,
    lattice: Lattice,
    keep_fractional: bool,
) -> Result<Box<dyn Edit>, BuildError> {
    let old = structure.lattice.ok_or(BuildError::NotCrystal)?;
    let mut edited = if keep_fractional {
        let mut edited = structure.clone();
        for p in edited.atoms.positions_mut() {
            *p = lattice.to_cartesian(old.to_fractional(*p));
        }
        edited
    } else if structure.sites.iter().any(|s| s.fract.is_some()) {
        reduced(structure)
    } else {
        structure.clone()
    };
    edited.lattice = Some(lattice);
    Ok(Box::new(ReplaceContents::new("Change cell", edited)))
}

/// Gives a crystal another space group and expands its atoms from the
/// asymmetric unit again: its sites if they have positions, else one site
/// per atom. Sites the new operations make equivalent to an earlier one of
/// the same element merge into it.
pub fn set_space_group(
    structure: &Structure,
    symmetry: DeclaredSymmetry,
) -> Result<Box<dyn Edit>, BuildError> {
    let name = symmetry
        .hm_symbol
        .clone()
        .or_else(|| symmetry.number.map(|n| format!("No. {n}")))
        .unwrap_or_else(|| "with new operations".into());
    let edited = with_space_group(structure, symmetry)?;
    Ok(Box::new(ReplaceContents::new(format!("Set space group {name}"), edited)))
}

/// `structure` with another space group (see [`set_space_group`]).
pub fn with_space_group(
    structure: &Structure,
    symmetry: DeclaredSymmetry,
) -> Result<Structure, BuildError> {
    Ok(space_group_sites(structure, symmetry)?.0)
}

/// [`with_space_group`], also giving for each new site the atom of
/// `structure` it was made from, when the sites come from atoms (a P1
/// structure whose sites only group atoms). Atoms of the result that land
/// on atoms of `structure` take their per-atom columns; sites keep their
/// group's label (numbered anew for groups named after their element, and
/// where an old site splits) and displacements.
pub fn space_group_sites(
    structure: &Structure,
    symmetry: DeclaredSymmetry,
) -> Result<(Structure, Vec<Option<usize>>), BuildError> {
    let lattice = structure.lattice.ok_or(BuildError::NotCrystal)?;
    let (sites, origin, from_atoms) = asymmetric_unit(structure, &lattice);
    let mut base = structure.clone();
    base.symmetry = Some(symmetry);
    let ops = base.operations();
    let mut kept: Vec<Site> = Vec::new();
    let mut kept_origin = Vec::new();
    let mut kept_atoms = Vec::new();
    let mut orbits: Vec<(Element, Vec<DVec3>)> = Vec::new();
    for ((site, from), atom) in sites.into_iter().zip(origin).zip(from_atoms) {
        let fract = site.fract.expect("the asymmetric unit has positions");
        let merges = orbits.iter().any(|(element, orbit)| {
            *element == site.element
                && orbit.iter().any(|&p| lattice.periodic_distance(p, fract) < MERGE_SITES)
        });
        if merges {
            continue;
        }
        orbits.push((site.element, site_images(&ops, fract, &lattice, ExpandOptions::default())));
        kept.push(site);
        kept_origin.push(from);
        kept_atoms.push(atom);
    }
    // A label two kept sites share (an old site split in two) is numbered anew.
    let mut seen = std::collections::HashSet::new();
    for i in 0..kept.len() {
        if !seen.insert(kept[i].label.clone()) {
            kept[i].label = next_label(&kept, kept[i].element);
            seen.insert(kept[i].label.clone());
        }
    }
    Ok((expanded(&base, kept, &kept_origin), kept_atoms))
}

/// The sites to expand a crystal from: its own if all have positions (each
/// from itself), else one per atom at its place (none from an old site,
/// each from its atom). A per-atom site takes its group's label, or a new
/// number when the group is named after its element (as POSCAR's are).
fn asymmetric_unit(
    structure: &Structure,
    lattice: &Lattice,
) -> (Vec<Site>, Vec<Option<u32>>, Vec<Option<usize>>) {
    if lists_sites(structure) {
        let n = structure.sites.len() as u32;
        return (structure.sites.clone(), (0..n).map(Some).collect(), vec![None; n as usize]);
    }
    let per_site = atoms_per_site(structure);
    let mut sites: Vec<Site> = Vec::with_capacity(structure.atoms.len());
    for atom in 0..structure.atoms.len() {
        let (element, occupancy, index) = structure.atoms.species(atom);
        let group = &structure.sites[index as usize];
        let generic = group.label.is_empty() || group.label == element.symbol();
        let label = if per_site[index as usize].len() == 1 && !group.label.is_empty() {
            group.label.clone()
        } else if generic {
            next_label(&sites, element)
        } else {
            group.label.clone()
        };
        let fract = lattice.to_fractional(structure.atoms.positions()[atom]).map(wrap);
        sites.push(Site {
            label,
            element,
            occupancy: f64::from(occupancy),
            fract: Some(fract),
            ..group.clone()
        });
    }
    let origin = vec![None; sites.len()];
    let atoms = (0..sites.len()).map(Some).collect();
    (sites, origin, atoms)
}

/// Replaces site `index` of a structure edited by its sites
/// ([`lists_sites`]) and expands the atoms again.
pub fn set_site(
    structure: &Structure,
    index: usize,
    site: Site,
) -> Result<Box<dyn Edit>, BuildError> {
    if !lists_sites(structure) || site.fract.is_none() {
        return Err(BuildError::NoSitePositions);
    }
    if index >= structure.sites.len() {
        return Err(BuildError::NoSite(index));
    }
    let description = format!("Edit site {}", site.label);
    let mut sites = structure.sites.clone();
    sites[index] = site;
    let origin: Vec<Option<u32>> = (0..sites.len() as u32).map(Some).collect();
    Ok(Box::new(ReplaceContents::new(description, expanded(structure, sites, &origin))))
}

/// Removes site `index` and its atoms from a structure edited by its sites.
pub fn remove_site(structure: &Structure, index: usize) -> Result<Box<dyn Edit>, BuildError> {
    if !lists_sites(structure) {
        return Err(BuildError::NoSitePositions);
    }
    let Some(removed) = structure.sites.get(index) else {
        return Err(BuildError::NoSite(index));
    };
    let description = format!("Delete site {}", removed.label);
    let mut sites = structure.sites.clone();
    sites.remove(index);
    let origin: Vec<Option<u32>> =
        (0..structure.sites.len() as u32).filter(|&i| i as usize != index).map(Some).collect();
    Ok(Box::new(ReplaceContents::new(description, expanded(structure, sites, &origin))))
}

/// Appends a site (with a position) to a structure edited by its sites
/// and expands its atoms.
pub fn append_site(structure: &Structure, site: Site) -> Result<Box<dyn Edit>, BuildError> {
    if !lists_sites(structure) || site.fract.is_none() {
        return Err(BuildError::NoSitePositions);
    }
    let description = format!("Add site {}", site.label);
    let mut sites = structure.sites.clone();
    let mut origin: Vec<Option<u32>> = (0..sites.len() as u32).map(Some).collect();
    sites.push(site);
    origin.push(None);
    Ok(Box::new(ReplaceContents::new(description, expanded(structure, sites, &origin))))
}

/// Sets one atom of a structure edited atom by atom: its element,
/// occupancy and Cartesian position (Å).
pub fn set_atom(
    structure: &Structure,
    atom: u32,
    element: Element,
    occupancy: f32,
    position: DVec3,
) -> Result<Box<dyn Edit>, BuildError> {
    check(structure, std::iter::once(atom))?;
    let mut edited = match form(structure, false) {
        Form::Reduced(reduced) => *reduced,
        Form::Free(s) | Form::Symmetric(s) => s.clone(),
    };
    let index = atom as usize;
    edited.atoms.positions_mut()[index] = position;
    let (was, _, site) = edited.atoms.species(index);
    let site = if was == element {
        site
    } else {
        group_of(&edited, element).unwrap_or_else(|| {
            let label = if edited.lattice.is_some() {
                next_label(&edited.sites, element)
            } else {
                element.symbol().to_owned()
            };
            edited.add_site(Site::new(label, element))
        })
    };
    edited.atoms.set_species(index, element, occupancy, site);
    let mut atoms = edited.atoms.clone();
    edited.sites = prune_sites(&edited.sites, &mut atoms);
    edited.atoms = atoms;
    Ok(Box::new(ReplaceContents::new(format!("Edit atom {}", atom + 1), edited)))
}

/// The selective dynamics flags of every atom, if the structure has them.
fn free_flags(structure: &Structure) -> Option<Vec<bool>> {
    match structure.column(FREE_AXES) {
        Some(Column { data: ColumnData::Logical { width: 3, values }, .. })
            if values.len() == 3 * structure.atoms.len() =>
        {
            Some(values.clone())
        }
        _ => None,
    }
}

/// The form an operation works on.
enum Form<'a> {
    /// A crystal keeping its space group: operations change its sites.
    Symmetric(&'a Structure),
    /// Atoms grouped into sites without positions: operations change atoms.
    Free(&'a Structure),
    /// The structure reduced to P1 first.
    Reduced(Box<Structure>),
}

fn form(structure: &Structure, keep: bool) -> Form<'_> {
    if has_space_group(structure) {
        if keep { Form::Symmetric(structure) } else { Form::Reduced(Box::new(reduced(structure))) }
    } else if structure.sites.iter().any(|s| s.fract.is_some()) {
        // Sites with positions (a P1 CIF) would go stale as atoms move.
        Form::Reduced(Box::new(reduced(structure)))
    } else {
        Form::Free(structure)
    }
}

fn check(structure: &Structure, atoms: impl Iterator<Item = u32>) -> Result<(), BuildError> {
    let n = structure.atoms.len();
    for atom in atoms {
        if atom as usize >= n {
            return Err(BuildError::NoAtom(atom));
        }
    }
    Ok(())
}

/// `"atom"`, `"3 atoms"`.
pub(crate) fn noun(n: usize, word: &str) -> String {
    if n == 1 { word.to_owned() } else { format!("{n} {word}s") }
}

/// The atoms of each site.
pub(crate) fn atoms_per_site(structure: &Structure) -> Vec<Vec<usize>> {
    let mut per_site = vec![Vec::new(); structure.sites.len()];
    for (atom, &site) in structure.atoms.sites().iter().enumerate() {
        per_site[site as usize].push(atom);
    }
    per_site
}

/// The operation among `ops` that takes a site's position `from` to an
/// atom at `to` (fractional, any lattice translation apart).
fn generating<'a>(
    ops: &'a [SymOp],
    from: DVec3,
    to: DVec3,
    lattice: &Lattice,
) -> Option<&'a SymOp> {
    ops.iter().find(|op| lattice.periodic_distance(op.apply(from), to) < ORBIT_TOLERANCE)
}

/// CIF's U11, U22, U33, U12, U13, U23 of the image under `op` of a site
/// with displacements `u`: the Cartesian tensor turned, R U Rᵀ.
fn turned_u(lattice: &Lattice, op: &SymOp, u: [f64; 6]) -> [f64; 6] {
    let a = lattice.matrix();
    let rotation = a * op.rotation_matrix() * a.inverse();
    let cartesian = u_cartesian(lattice, u);
    u_in_cell(lattice, rotation * cartesian * rotation.transpose())
}

/// The Cartesian displacement tensor (Å²) of CIF's U11, U22, U33, U12,
/// U13, U23 in `lattice`: A N U* N Aᵀ, N the reciprocal lengths.
pub fn u_cartesian(lattice: &Lattice, u: [f64; 6]) -> DMat3 {
    let a = lattice.matrix();
    let r = lattice.reciprocal();
    let n = DMat3::from_diagonal(DVec3::new(r.a().length(), r.b().length(), r.c().length()));
    let [u11, u22, u33, u12, u13, u23] = u;
    let star = DMat3::from_cols(
        DVec3::new(u11, u12, u13),
        DVec3::new(u12, u22, u23),
        DVec3::new(u13, u23, u33),
    );
    a * n * star * n * a.transpose()
}

/// CIF's U11, U22, U33, U12, U13, U23 in `lattice` of a Cartesian tensor.
pub fn u_in_cell(lattice: &Lattice, cartesian: DMat3) -> [f64; 6] {
    let a = lattice.matrix();
    let r = lattice.reciprocal();
    let n = DMat3::from_diagonal(DVec3::new(r.a().length(), r.b().length(), r.c().length()));
    let to_star = n.inverse() * a.inverse();
    let s = to_star * cartesian * to_star.transpose();
    [s.x_axis.x, s.y_axis.y, s.z_axis.z, s.y_axis.x, s.z_axis.x, s.z_axis.y]
}

/// `structure` with the atoms of the cell expanded again from `sites` by
/// its operations. `origin[i]` is the site of `structure` that new site `i`
/// comes from, if any: per-atom values (columns) carry over image by image.
/// Sites without a position keep their atoms. Bonds the file listed go.
fn expanded(structure: &Structure, sites: Vec<Site>, origin: &[Option<u32>]) -> Structure {
    let lattice = structure.lattice.expect("a crystal");
    let ops = structure.operations();
    let options = ExpandOptions::default();
    let per_site = atoms_per_site(structure);
    let mut atoms = Atoms::with_capacity(structure.atoms.len());
    let mut rows: Vec<Option<usize>> = Vec::with_capacity(structure.atoms.len());
    // Images of sites made from atoms take the columns of the atoms they
    // land on.
    let lookup = (!structure.columns.is_empty()
        && sites.iter().zip(origin).any(|(s, o)| s.fract.is_some() && o.is_none()))
    .then(|| AtomLookup::new(structure, &lattice));
    for (index, site) in sites.iter().enumerate() {
        let old: &[usize] = origin[index].map_or(&[], |o| &per_site[o as usize]);
        match site.fract {
            Some(fract) => {
                for (k, image) in
                    site_images(&ops, fract, &lattice, options).into_iter().enumerate()
                {
                    let position = lattice.to_cartesian(image);
                    atoms.push(position, site.element, site.occupancy as f32, index as u32);
                    let row = match (&lookup, origin[index]) {
                        (Some(lookup), None) => lookup.find(image, site.element),
                        _ => old.get(k).or(old.first()).copied(),
                    };
                    rows.push(row);
                }
            }
            None => {
                for &atom in old {
                    let (_, occupancy, _) = structure.atoms.species(atom);
                    let position = structure.atoms.positions()[atom];
                    atoms.push(position, site.element, occupancy, index as u32);
                    rows.push(Some(atom));
                }
            }
        }
    }
    Structure {
        title: structure.title.clone(),
        lattice: structure.lattice,
        pbc: structure.pbc,
        sites,
        atoms,
        bonds: Vec::new(),
        symmetry: structure.symmetry.clone(),
        columns: gather_columns(&structure.columns, &rows),
        info: structure.info.clone(),
    }
}

/// Atoms of a crystal found by position (binned fractional coordinates).
struct AtomLookup<'a> {
    structure: &'a Structure,
    lattice: Lattice,
    bins: [i64; 3],
    grid: std::collections::HashMap<[i64; 3], Vec<usize>>,
}

impl<'a> AtomLookup<'a> {
    fn new(structure: &'a Structure, lattice: &Lattice) -> Self {
        let bins = lattice.vectors().map(|v| ((v.length() / 1.0).floor() as i64).clamp(1, 1024));
        let mut lookup =
            Self { structure, lattice: *lattice, bins, grid: std::collections::HashMap::new() };
        for (atom, &p) in structure.atoms.positions().iter().enumerate() {
            let key = lookup.bin(lattice.to_fractional(p));
            lookup.grid.entry(key).or_default().push(atom);
        }
        lookup
    }

    fn bin(&self, f: DVec3) -> [i64; 3] {
        let f = f.to_array();
        std::array::from_fn(|k| {
            ((wrap(f[k]) * self.bins[k] as f64).floor() as i64).rem_euclid(self.bins[k])
        })
    }

    /// The atom of `element` within [`MERGE_SITES`] of fractional `f`.
    fn find(&self, f: DVec3, element: Element) -> Option<usize> {
        let key = self.bin(f);
        let mut best: Option<(f64, usize)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let cell = [
                        (key[0] + dx).rem_euclid(self.bins[0]),
                        (key[1] + dy).rem_euclid(self.bins[1]),
                        (key[2] + dz).rem_euclid(self.bins[2]),
                    ];
                    for &atom in self.grid.get(&cell).into_iter().flatten() {
                        if self.structure.atoms.elements()[atom] != element {
                            continue;
                        }
                        let g = self.lattice.to_fractional(self.structure.atoms.positions()[atom]);
                        let d = self.lattice.periodic_distance(f, g);
                        if d < MERGE_SITES && best.is_none_or(|(b, _)| d < b) {
                            best = Some((d, atom));
                        }
                    }
                }
            }
        }
        best.map(|(_, atom)| atom)
    }
}

/// `structure` without `atoms` (and without sites left empty); explicit
/// bonds between the atoms kept stay.
pub(crate) fn without_atoms(structure: &Structure, atoms: &[u32]) -> Structure {
    let n = structure.atoms.len();
    let mut keep = vec![true; n];
    for &atom in atoms {
        keep[atom as usize] = false;
    }
    let kept: Vec<usize> = (0..n).filter(|&i| keep[i]).collect();
    let mut new_index = vec![u32::MAX; n];
    for (new, &old) in kept.iter().enumerate() {
        new_index[old] = new as u32;
    }
    let mut remaining = structure.atoms.gather(&kept);
    let sites = prune_sites(&structure.sites, &mut remaining);
    let rows: Vec<Option<usize>> = kept.iter().map(|&i| Some(i)).collect();
    let bonds = structure
        .bonds
        .iter()
        .filter_map(|bond| {
            let (a, b) = (new_index[bond.a as usize], new_index[bond.b as usize]);
            (a != u32::MAX && b != u32::MAX).then_some(crate::structure::Bond { a, b, ..*bond })
        })
        .collect();
    Structure {
        title: structure.title.clone(),
        lattice: structure.lattice,
        pbc: structure.pbc,
        sites,
        atoms: remaining,
        bonds,
        symmetry: structure.symmetry.clone(),
        columns: gather_columns(&structure.columns, &rows),
        info: structure.info.clone(),
    }
}

/// `structure` with atoms appended, each in the group of its element.
fn with_atoms(mut structure: Structure, atoms: &[(Element, DVec3)]) -> Structure {
    let start = structure.atoms.len();
    for &(element, position) in atoms {
        let site = structure.element_site(element);
        structure.atoms.push(position, element, 1.0, site);
    }
    let rows: Vec<Option<usize>> =
        (0..start).map(Some).chain(std::iter::repeat_n(None, atoms.len())).collect();
    structure.columns = gather_columns(&structure.columns, &rows);
    structure
}

/// The sites that still have atoms, with the atoms renumbered to them.
pub(crate) fn prune_sites(sites: &[Site], atoms: &mut Atoms) -> Vec<Site> {
    let mut used = vec![false; sites.len()];
    for &site in atoms.sites() {
        used[site as usize] = true;
    }
    let mut map = vec![0u32; sites.len()];
    let mut kept = Vec::new();
    for (index, site) in sites.iter().enumerate() {
        if used[index] {
            map[index] = kept.len() as u32;
            kept.push(site.clone());
        }
    }
    atoms.remap_sites(&map);
    kept
}

/// The group (site without a position) named after `element`.
fn group_of(structure: &Structure, element: Element) -> Option<u32> {
    structure
        .sites
        .iter()
        .position(|s| s.element == element && s.fract.is_none() && s.label == element.symbol())
        .map(|i| i as u32)
}

/// A label for a new site of `element`: its symbol and the next number
/// after those its sites use (`O3` after `O1` and `O2`).
pub fn next_label(sites: &[Site], element: Element) -> String {
    let symbol = element.symbol();
    let numbers = sites.iter().filter_map(|site| {
        let rest = site.label.strip_prefix(symbol)?;
        if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return None;
        }
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some(digits.parse::<u32>().unwrap_or(0))
    });
    let mut n = numbers.max().map_or(1, |m| m + 1);
    loop {
        let label = format!("{symbol}{n}");
        if sites.iter().all(|s| s.label != label) {
            return label;
        }
        n += 1;
    }
}

/// Per-atom columns for atoms taken from `rows` of the old ones (`None`:
/// a new atom, with zeros, empty text, or free axes).
pub fn gather_columns(columns: &[Column], rows: &[Option<usize>]) -> Vec<Column> {
    columns
        .iter()
        .map(|column| {
            let data = match &column.data {
                ColumnData::Real { width, values } => {
                    ColumnData::Real { width: *width, values: pick(values, *width, rows, 0.0) }
                }
                ColumnData::Integer { width, values } => {
                    ColumnData::Integer { width: *width, values: pick(values, *width, rows, 0) }
                }
                ColumnData::Logical { width, values } => {
                    let default = column.name == FREE_AXES;
                    ColumnData::Logical {
                        width: *width,
                        values: pick(values, *width, rows, default),
                    }
                }
                ColumnData::Text(values) => ColumnData::Text(pick(values, 1, rows, String::new())),
            };
            Column { name: column.name.clone(), data }
        })
        .collect()
}

fn pick<T: Clone>(values: &[T], width: usize, rows: &[Option<usize>], default: T) -> Vec<T> {
    let mut out = Vec::with_capacity(rows.len() * width);
    for row in rows {
        match row {
            Some(r) if (r + 1) * width <= values.len() => {
                out.extend_from_slice(&values[r * width..(r + 1) * width]);
            }
            _ => out.extend(std::iter::repeat_n(default.clone(), width)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::History;
    use crate::lattice::LatticeParameters;
    use crate::structure::Bond;

    fn cubic(a: f64) -> Lattice {
        Lattice::from_parameters(LatticeParameters::cubic(a)).unwrap()
    }

    /// P-1 in a 10 Å cube: an O site at a general position (two atoms) and
    /// a Ti site on the inversion center (one atom).
    fn inverted() -> Structure {
        let ops = ["x,y,z", "-x,-y,-z"].map(|t| SymOp::parse(t).unwrap()).to_vec();
        let symmetry = DeclaredSymmetry {
            hm_symbol: Some("P -1".into()),
            hall_symbol: Some("-P 1".into()),
            number: Some(2),
            ops,
        };
        let sites = vec![
            Site::new("O1", Element::O).at(DVec3::new(0.1, 0.2, 0.3)),
            Site::new("Ti1", Element::from_symbol("Ti").unwrap()).at(DVec3::ZERO),
        ];
        Structure::from_asymmetric_unit("P-1", cubic(10.0), sites, symmetry, Default::default())
    }

    /// Three atoms of an XYZ-like molecule grouped by element, with a
    /// column and a bond.
    fn molecule() -> Structure {
        let mut s = Structure::molecule("water");
        let o = s.element_site(Element::O);
        let h = s.element_site(Element::H);
        s.push_atom(DVec3::ZERO, o);
        s.push_atom(DVec3::new(0.96, 0.0, 0.0), h);
        s.push_atom(DVec3::new(-0.24, 0.93, 0.0), h);
        s.bonds = vec![
            Bond { a: 0, b: 1, order: crate::BondOrder::Single },
            Bond { a: 0, b: 2, order: crate::BondOrder::Single },
        ];
        s.columns.push(Column {
            name: "charge".into(),
            data: ColumnData::Real { width: 1, values: vec![-0.8, 0.4, 0.4] },
        });
        s
    }

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn free_atoms_move_alone_and_back() {
        let mut s = molecule();
        let original = s.clone();
        let mut history = History::default();
        let edit = move_atoms(&s, &[(1, DVec3::new(1.0, 0.1, 0.0))], true).unwrap();
        assert_eq!(edit.description(), "Move atom");
        history.perform(edit, &mut s);
        assert!(close(s.atoms.positions()[1], DVec3::new(1.0, 0.1, 0.0)));
        assert!(close(s.atoms.positions()[2], original.atoms.positions()[2]));
        history.undo(&mut s);
        assert_eq!(s, original);
        assert_eq!(move_atoms(&s, &[(3, DVec3::ZERO)], true).unwrap_err(), BuildError::NoAtom(3));
    }

    #[test]
    fn equivalent_atoms_move_together() {
        let mut s = inverted();
        assert!(has_space_group(&s));
        assert_eq!(s.atoms.len(), 3);
        // Atom 1 is O1's inverted image at (-0.1, -0.2, -0.3) → (0.9, 0.8, 0.7).
        let image = s.atoms.positions()[1];
        assert!(close(image, DVec3::new(9.0, 8.0, 7.0)));
        let step = DVec3::new(0.5, 0.0, 0.0);
        let mut edit = move_atoms(&s, &[(1, image + step)], true).unwrap();
        edit.apply(&mut s);
        // The dragged image follows; the site moves the other way.
        assert!(close(s.sites[0].fract.unwrap(), DVec3::new(0.05, 0.2, 0.3)));
        let positions: Vec<DVec3> = s.atoms.positions().to_vec();
        assert!(positions.iter().any(|&p| close(p, image + step)));
        assert!(positions.iter().any(|&p| close(p, DVec3::new(0.5, 2.0, 3.0))));
        edit.revert(&mut s);
        assert_eq!(s, inverted());
    }

    #[test]
    fn a_site_leaving_a_special_position_gains_atoms() {
        let mut s = inverted();
        let ti = 2;
        assert_eq!(s.atoms.sites()[ti], 1);
        let mut edit = move_atoms(&s, &[(ti as u32, DVec3::new(1.0, 0.0, 0.0))], true).unwrap();
        edit.apply(&mut s);
        assert_eq!(s.atoms.len(), 4);
        assert_eq!(s.atoms.sites().iter().filter(|&&site| site == 1).count(), 2);
        // A small step stays on the center: images closer than the merge
        // tolerance are one atom.
        let mut s = inverted();
        move_atoms(&s, &[(2, DVec3::new(0.004, 0.0, 0.0))], true).unwrap().apply(&mut s);
        assert_eq!(s.atoms.len(), 3);
    }

    #[test]
    fn without_the_space_group_atoms_are_free() {
        let mut s = inverted();
        let image = s.atoms.positions()[1];
        let mut edit = move_atoms(&s, &[(1, image + DVec3::X)], false).unwrap();
        edit.apply(&mut s);
        assert!(!has_space_group(&s));
        assert_eq!(s.symmetry.as_ref().unwrap().number, Some(1));
        assert!(close(s.atoms.positions()[0], DVec3::new(1.0, 2.0, 3.0)));
        assert!(close(s.atoms.positions()[1], image + DVec3::X));
        assert!(s.sites.iter().all(|site| site.fract.is_none()));
        assert_eq!(s.sites[0].label, "O1");
        edit.revert(&mut s);
        assert_eq!(s, inverted());
    }

    #[test]
    fn deleting_takes_sites_or_atoms() {
        let s = inverted();
        let mut kept = s.clone();
        delete_atoms(&s, &[1], true).unwrap().apply(&mut kept);
        assert_eq!(kept.atoms.len(), 1);
        assert_eq!(kept.sites.len(), 1);
        assert_eq!(kept.sites[0].label, "Ti1");
        assert_eq!(kept.atoms.sites(), &[0]);

        let mut free = s.clone();
        let edit = delete_atoms(&s, &[1], false).unwrap();
        assert_eq!(edit.description(), "Delete atom");
        let mut edit = edit;
        edit.apply(&mut free);
        assert_eq!(free.atoms.len(), 2);
        free.validate().unwrap();

        let mut m = molecule();
        delete_atoms(&m.clone(), &[1], true).unwrap().apply(&mut m);
        m.validate().unwrap();
        assert_eq!(m.atoms.len(), 2);
        assert_eq!(m.bonds, vec![Bond { a: 0, b: 1, order: crate::BondOrder::Single }]);
        assert_eq!(m.columns[0].data, ColumnData::Real { width: 1, values: vec![-0.8, 0.4] });
        // Deleting both hydrogens drops their group.
        let mut m = molecule();
        delete_atoms(&m.clone(), &[1, 2], true).unwrap().apply(&mut m);
        assert_eq!(m.sites.len(), 1);
        assert_eq!(m.atoms.sites(), &[0]);
    }

    #[test]
    fn added_atoms_become_sites_or_join_groups() {
        let s = inverted();
        let mut edited = s.clone();
        let edit = add_atoms(&s, &[(Element::O, DVec3::new(2.0, 3.0, 4.0))], true).unwrap();
        assert_eq!(edit.description(), "Add 2 O");
        let mut edit = edit;
        edit.apply(&mut edited);
        assert_eq!(edited.atoms.len(), 5);
        assert_eq!(edited.sites[2].label, "O2");
        assert!(close(edited.sites[2].fract.unwrap(), DVec3::new(0.2, 0.3, 0.4)));

        let mut m = molecule();
        let n = Element::N;
        add_atoms(&m.clone(), &[(n, DVec3::new(0.0, 0.0, 1.0))], true).unwrap().apply(&mut m);
        m.validate().unwrap();
        assert_eq!(m.atoms.len(), 4);
        assert_eq!(m.sites.last().unwrap().label, "N");
        assert_eq!(
            m.columns[0].data,
            ColumnData::Real { width: 1, values: vec![-0.8, 0.4, 0.4, 0.0] }
        );
    }

    #[test]
    fn elements_change_by_site_or_by_atom() {
        let s = inverted();
        let zr = Element::from_symbol("Zr").unwrap();
        let mut edited = s.clone();
        set_element(&s, &[2], zr, true).unwrap().apply(&mut edited);
        assert_eq!(edited.sites[1].label, "Zr1");
        assert_eq!(edited.atoms.elements()[2], zr);
        assert_eq!(edited.atoms.elements()[0], Element::O);

        let mut m = molecule();
        let original = m.clone();
        let mut edit = set_element(&m, &[2], Element::from_symbol("F").unwrap(), true).unwrap();
        assert_eq!(edit.description(), "Change atom to F");
        edit.apply(&mut m);
        m.validate().unwrap();
        assert_eq!(m.atoms.elements()[2].symbol(), "F");
        assert_eq!(m.sites[m.atoms.sites()[2] as usize].label, "F");
        edit.revert(&mut m);
        assert_eq!(m, original);
    }

    #[test]
    fn fixing_atoms_writes_selective_dynamics() {
        let mut m = molecule();
        let mut history = History::default();
        let edit = set_fixed(&m, &[0], [Some(true), Some(true), Some(false)]).unwrap();
        assert_eq!(edit.description(), "Fix xy, free z of 1 atom");
        history.perform(edit, &mut m);
        assert_eq!(fixed_axes(&m, 0), [true, true, false]);
        assert_eq!(fixed_axes(&m, 1), [false; 3]);
        // One axis changes; the others stay as each atom has them.
        let edit = set_fixed(&m, &[0, 1], [None, None, Some(true)]).unwrap();
        assert_eq!(edit.description(), "Fix z of 2 atoms");
        history.perform(edit, &mut m);
        assert_eq!(fixed_axes(&m, 0), [true; 3]);
        assert_eq!(fixed_axes(&m, 1), [false, false, true]);
        let edit = set_fixed(&m, &[0, 1], [Some(false); 3]).unwrap();
        assert_eq!(edit.description(), "Free 2 atoms");
        history.perform(edit, &mut m);
        assert!(m.column(FREE_AXES).is_none(), "nothing fixed, no column");
        history.undo(&mut m);
        history.undo(&mut m);
        assert_eq!(fixed_axes(&m, 0), [true, true, false]);
        history.undo(&mut m);
        assert_eq!(m, molecule());
        assert_eq!(set_fixed(&m, &[0], [None; 3]).err(), Some(BuildError::Nothing));
    }

    #[test]
    fn reducing_turns_displacements_and_keeps_labels() {
        // P2 in a cube: a two-fold axis along b.
        let ops = ["x,y,z", "-x,y,-z"].map(|t| SymOp::parse(t).unwrap()).to_vec();
        let symmetry = DeclaredSymmetry { ops, ..Default::default() };
        let mut site = Site::new("O1", Element::O).at(DVec3::new(0.1, 0.2, 0.3));
        site.u_aniso = Some([0.01, 0.02, 0.03, 0.004, 0.005, 0.006]);
        let s = Structure::from_asymmetric_unit(
            "P2",
            cubic(5.0),
            vec![site],
            symmetry,
            Default::default(),
        );
        let p1 = reduced(&s);
        assert_eq!(p1.sites.len(), 2);
        assert_eq!(p1.sites[0].label, "O1_1");
        let u0 = p1.sites[0].u_aniso.unwrap();
        let u1 = p1.sites[1].u_aniso.unwrap();
        for (a, b) in u0.iter().zip([0.01, 0.02, 0.03, 0.004, 0.005, 0.006]) {
            assert!((a - b).abs() < 1e-12);
        }
        // The two-fold turns U12 and U23 over, keeps U13.
        for (a, b) in u1.iter().zip([0.01, 0.02, 0.03, -0.004, 0.005, -0.006]) {
            assert!((a - b).abs() < 1e-12, "{u1:?}");
        }
        assert!(reduce_to_p1(&p1).is_none());
        assert!(reduce_to_p1(&s).is_some());
    }

    #[test]
    fn p1_sites_with_positions_become_groups_before_moving() {
        let sites = vec![
            Site::new("Si1", Element::from_symbol("Si").unwrap()).at(DVec3::ZERO),
            Site::new("Si2", Element::from_symbol("Si").unwrap()).at(DVec3::splat(0.25)),
        ];
        let p1 = DeclaredSymmetry { ops: vec![SymOp::IDENTITY], ..Default::default() };
        let mut s =
            Structure::from_asymmetric_unit("Si", cubic(5.43), sites, p1, Default::default());
        move_atoms(&s.clone(), &[(1, DVec3::splat(1.5))], true).unwrap().apply(&mut s);
        assert!(s.sites.iter().all(|site| site.fract.is_none()));
        assert_eq!(s.sites[1].label, "Si2");
        assert!(close(s.atoms.positions()[1], DVec3::splat(1.5)));
    }

    #[test]
    fn cells_change_keeping_fractional_or_cartesian_positions() {
        let s = inverted();
        let bigger = Lattice::from_parameters(LatticeParameters::cubic(12.0)).unwrap();
        let mut edited = s.clone();
        set_lattice(&s, bigger, true).unwrap().apply(&mut edited);
        let f =
            |st: &Structure, i: usize| st.lattice.unwrap().to_fractional(st.atoms.positions()[i]);
        assert!(close(f(&edited, 0), f(&s, 0)));
        assert_eq!(edited.sites, s.sites);
        let mut kept = s.clone();
        set_lattice(&s, bigger, false).unwrap().apply(&mut kept);
        assert_eq!(kept.atoms.positions(), s.atoms.positions());
        // The sites would no longer match: P1.
        assert!(kept.sites.iter().all(|site| site.fract.is_none()));
        assert_eq!(set_lattice(&molecule(), bigger, true).err(), Some(BuildError::NotCrystal));
    }

    #[test]
    fn a_new_space_group_expands_and_merges_sites() {
        // P1 with two atoms related by inversion through the origin.
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(10.0)).unwrap();
        let mut s = Structure::crystal("pair", lattice);
        let o = s.element_site(Element::O);
        s.push_atom(lattice.to_cartesian(DVec3::new(0.1, 0.2, 0.3)), o);
        s.push_atom(lattice.to_cartesian(DVec3::new(0.9, 0.8, 0.7)), o);
        let inversion =
            SymOp { rotation: [[-1, 0, 0], [0, -1, 0], [0, 0, -1]], translation: DVec3::ZERO };
        let symmetry = DeclaredSymmetry {
            hm_symbol: Some("P -1".into()),
            hall_symbol: Some("-P 1".into()),
            number: Some(2),
            ops: vec![SymOp::IDENTITY, inversion],
        };
        let edit = set_space_group(&s, symmetry).unwrap();
        assert_eq!(edit.description(), "Set space group P -1");
        let mut edited = s.clone();
        let mut edit = edit;
        edit.apply(&mut edited);
        edited.validate().unwrap();
        // The second atom is the first's image: one site, two atoms.
        assert_eq!(edited.sites.len(), 1);
        assert_eq!(edited.atoms.len(), 2);
        assert!(has_space_group(&edited));
        edit.revert(&mut edited);
        assert_eq!(edited, s);
    }

    #[test]
    fn site_rows_edit_add_and_remove_sites() {
        let s = inverted();
        let mut site = s.sites[0].clone();
        site.fract = Some(DVec3::new(0.25, 0.25, 0.25));
        let mut edited = s.clone();
        set_site(&s, 0, site.clone()).unwrap().apply(&mut edited);
        edited.validate().unwrap();
        assert_eq!(edited.sites[0].fract, Some(DVec3::new(0.25, 0.25, 0.25)));
        let before = edited.clone();
        let mut added = before.clone();
        let mut new = Site::new("N1", Element::N);
        new.fract = Some(DVec3::new(0.5, 0.5, 0.5));
        append_site(&before, new).unwrap().apply(&mut added);
        // On the inversion center: one atom.
        assert_eq!(added.atoms.len(), before.atoms.len() + 1);
        let mut removed = added.clone();
        remove_site(&added, added.sites.len() - 1).unwrap().apply(&mut removed);
        assert_eq!(removed.atoms.len(), before.atoms.len());
        assert_eq!(set_site(&molecule(), 0, site).err(), Some(BuildError::NoSitePositions));
        // A new crystal starts from its first site.
        let mut empty = Structure::crystal("new", cubic(10.0));
        empty.symmetry = inverted().symmetry;
        assert!(lists_sites(&empty));
        let mut first = empty.clone();
        let o = Site::new("O1", Element::O).at(DVec3::new(0.1, 0.2, 0.3));
        append_site(&empty, o).unwrap().apply(&mut first);
        first.validate().unwrap();
        assert_eq!(first.atoms.len(), 2);
    }

    #[test]
    fn atoms_are_set_one_by_one() {
        let m = molecule();
        let mut edited = m.clone();
        let at = DVec3::new(0.0, 0.0, 2.0);
        set_atom(&m, 0, Element::N, 0.5, at).unwrap().apply(&mut edited);
        edited.validate().unwrap();
        assert_eq!(edited.atoms.positions()[0], at);
        assert_eq!(edited.atoms.species(0).0, Element::N);
        assert_eq!(edited.atoms.species(0).1, 0.5);
        assert_eq!(set_atom(&m, 9, Element::N, 1.0, at).err(), Some(BuildError::NoAtom(9)));
    }

    #[test]
    fn labels_count_up_per_element() {
        let sites = vec![
            Site::new("O1", Element::O),
            Site::new("O3", Element::O),
            Site::new("Os1", Element::from_symbol("Os").unwrap()),
        ];
        assert_eq!(next_label(&sites, Element::O), "O4");
        assert_eq!(next_label(&sites, Element::N), "N1");
    }
}
