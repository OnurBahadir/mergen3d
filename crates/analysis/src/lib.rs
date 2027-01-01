//! MERGEN3D scientific analysis (Phase 6). No user-interface code.
//! - [`bond_valence`]: bond-valence sums and oxidation states estimated
//!   from them.
//! - [`diffraction`]: powder X-ray and neutron patterns: reflections,
//!   structure factors, families and peaks.
//! - [`dynamics`]: molecular-dynamics runs: temperature, bond lengths,
//!   mean squared displacement and diffusion.
//! - [`profile`]: peak shapes and the pattern as a curve.
//! - [`rdf`]: radial distribution functions, partial and total.
//! - [`saed`]: kinematic electron diffraction along a zone axis.
//! - [`measured`]: experimental patterns from xy, xye and csv files.
//! - [`scattering`]: X-ray and electron form factors, neutron scattering
//!   lengths.
//! - [`wulff`]: equilibrium crystal shapes from surface energies.

pub mod bond_valence;
mod bv_tables;
pub mod diffraction;
pub mod dynamics;
pub mod measured;
pub mod profile;
pub mod rdf;
pub mod saed;
pub mod scattering;
mod tables;
pub mod wulff;

pub use diffraction::{
    ALPHA2_RATIO, Anode, DiffractionError, Family, Pattern, Peak, Probe, Radiation, Settings,
    Stick, hkl_text, powder_pattern,
};
pub use measured::{Measured, MeasuredError};
pub use profile::{Shape, Width};
pub use rdf::{Partial, Rdf, RdfError, RdfMean, RdfSettings, rdf};
pub use saed::{SaedPattern, SaedSettings, Spot, electron_wavelength, saed};
pub use wulff::{EnergyUnit, SurfaceEnergy, WulffError, WulffShape, wulff_shape};
