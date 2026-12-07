//! MERGEN3D crystal symmetry, built on moyo:
//! - [`analyze`]: space group, operations and Wyckoff positions of a crystal.
//! - [`geometry`]: what an operation does in space, as International Tables
//!   write it (`2(0,0,1/2) 0,y,1/4`).
//! - [`tables`]: space-group operations from Hall or Hermann–Mauguin symbols
//!   and ITA numbers, for files that name a group without listing its
//!   operations.
//! - [`standard`]: the Niggli-reduced cell and the standard conventional and
//!   primitive cells.

mod detect;
pub mod geometry;
pub mod standard;
pub mod tables;
mod translations;

pub use detect::{
    Analysis, CrystalSystem, DEFAULT_SYMPREC, SymmetryError, SymmetryInput, analyze, point_group,
    symmetry_input,
};
