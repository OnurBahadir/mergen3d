//! MERGEN3D scientific analysis (Phase 6). No user-interface code.
//! - [`diffraction`]: powder X-ray and neutron patterns: reflections,
//!   structure factors, families and peaks.
//! - [`profile`]: peak shapes and the pattern as a curve.
//! - [`saed`]: kinematic electron diffraction along a zone axis.
//! - [`measured`]: experimental patterns from xy, xye and csv files.
//! - [`scattering`]: X-ray and electron form factors, neutron scattering
//!   lengths.

pub mod diffraction;
pub mod measured;
pub mod profile;
pub mod saed;
pub mod scattering;
mod tables;

pub use diffraction::{
    ALPHA2_RATIO, Anode, DiffractionError, Family, Pattern, Peak, Probe, Radiation, Settings,
    Stick, hkl_text, powder_pattern,
};
pub use measured::{Measured, MeasuredError};
pub use profile::{Shape, Width};
pub use saed::{SaedPattern, SaedSettings, Spot, electron_wavelength, saed};
