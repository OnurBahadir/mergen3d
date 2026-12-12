//! MERGEN3D core data model: elements, lattices, symmetry operations,
//! structures, volumetric data and undoable edits. Has no GUI or GPU dependencies.

pub mod adsorption;
pub mod bonds;
pub mod build;
pub mod cell;
pub mod demo;
pub mod display;
pub mod doping;
pub mod edit;
pub mod element;
pub mod formula;
pub mod interface;
pub mod lattice;
pub mod modes;
pub mod structure;
pub mod surface;
pub mod symop;
pub mod volume;

pub use bonds::{
    BondRule, BondRules, FoundBond, Pair, default_pair, explicit_bonds, find_bonds, fold_pairs,
};
pub use element::{ColorScheme, Element};
pub use formula::{Formula, FormulaError};
pub use lattice::{Lattice, LatticeError, LatticeParameters};
pub use structure::{
    Atoms, Bond, BondOrder, Column, ColumnData, DeclaredSymmetry, ExpandOptions, Site, Structure,
    StructureError,
};
pub use symop::SymOp;
pub use volume::{
    Field, FieldStats, Quantity, SphereIntegral, Volume, VolumeError, default_level, quantile,
};
