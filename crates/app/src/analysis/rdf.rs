//! RDF: the radial distributions of the shown structure, computed in the
//! background, and their plot.

use std::collections::BTreeSet;
use std::sync::{Arc, mpsc};

use mergen3d_analysis::{Rdf, RdfSettings, rdf};
use mergen3d_core::Structure;

use super::{Palette, identity};
use crate::plot::{Color, Layer, Mark, Plot};

/// Partials shown at first when there are at most this many.
const SHOWN_AT_FIRST: usize = 6;

/// What a result was computed for: the structure and the settings.
type Key = (usize, RdfSettings);

/// Which curves the plot shows.
#[derive(Clone, Debug, PartialEq)]
pub struct RdfLook {
    pub total: bool,
    /// Indices into [`Rdf::partials`].
    pub partials: BTreeSet<usize>,
    /// Running coordination numbers instead of g(r).
    pub running: bool,
}

/// The RDF view's state.
#[derive(Debug)]
pub struct RdfView {
    pub settings: RdfSettings,
    pub look: RdfLook,
    /// Zoomed r range.
    pub zoom: Option<[f64; 2]>,
    pub result: Option<Result<Arc<Rdf>, String>>,
    structure: Option<Arc<Structure>>,
    computed_for: Option<Key>,
    job: Option<(Key, mpsc::Receiver<Result<Rdf, String>>)>,
}

impl Default for RdfView {
    fn default() -> Self {
        Self {
            settings: RdfSettings::default(),
            look: RdfLook { total: true, partials: BTreeSet::new(), running: false },
            zoom: None,
            result: None,
            structure: None,
            computed_for: None,
            job: None,
        }
    }
}

impl RdfView {
    pub fn set_structure(&mut self, structure: Arc<Structure>) {
        self.structure = Some(structure);
    }

    pub fn has_atoms(&self) -> bool {
        self.structure.as_ref().is_some_and(|s| !s.atoms.is_empty())
    }

    /// The computed distributions, if the last computation succeeded.
    pub fn rdf(&self) -> Option<&Arc<Rdf>> {
        self.result.as_ref().and_then(|r| r.as_ref().ok())
    }

    fn take(&mut self, result: Result<Rdf, String>) {
        if let Ok(new) = &result {
            // Keep the curves picked while the elements stay the same.
            let same = self.rdf().is_some_and(|old| {
                old.elements.iter().map(|e| e.0).eq(new.elements.iter().map(|e| e.0))
            });
            if !same {
                self.look.partials = default_partials(new);
                self.zoom = None;
            }
        }
        self.result = Some(result.map(Arc::new));
    }

    /// Starts a computation when the structure or the settings changed and
    /// takes a finished one; true while one runs.
    pub fn update(&mut self) -> bool {
        if let Some((key, receiver)) = &self.job {
            match receiver.try_recv() {
                Ok(result) => {
                    self.computed_for = Some(*key);
                    self.job = None;
                    self.take(result);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        let Some(structure) = self.structure.clone() else { return false };
        let key = (identity(&structure), self.settings);
        if self.computed_for != Some(key) && self.job.is_none() {
            let settings = self.settings;
            let (sender, receiver) = mpsc::channel();
            let spawned =
                std::thread::Builder::new().name("mergen3d-rdf".into()).spawn(move || {
                    let _ = sender.send(rdf(&structure, &settings).map_err(|e| e.to_string()));
                });
            match spawned {
                Ok(_) => self.job = Some((key, receiver)),
                Err(error) => {
                    self.result = Some(Err(error.to_string()));
                    self.computed_for = Some(key);
                }
            }
        }
        self.job.is_some()
    }

    pub fn job_running(&self) -> bool {
        self.job.is_some()
    }

    /// The distributions now, computed here if none is ready: for the
    /// command line.
    pub fn rdf_now(&mut self) -> Option<Result<Arc<Rdf>, String>> {
        let structure = self.structure.clone()?;
        let key = (identity(&structure), self.settings);
        if self.computed_for != Some(key) {
            self.job = None;
            self.take(rdf(&structure, &self.settings).map_err(|e| e.to_string()));
            self.computed_for = Some(key);
        }
        self.result.clone()
    }

    /// The r range shown.
    pub fn shown_range(&self) -> [f64; 2] {
        self.zoom.unwrap_or([0.0, self.settings.r_max])
    }
}

/// The partials shown at first: all of them when they are few.
pub fn default_partials(rdf: &Rdf) -> BTreeSet<usize> {
    if rdf.partials.len() <= SHOWN_AT_FIRST {
        (0..rdf.partials.len()).collect()
    } else {
        BTreeSet::new()
    }
}

/// The plot of the curves `look` picks over `range`.
pub fn rdf_plot(rdf: &Rdf, look: &RdfLook, range: [f64; 2], palette: &Palette) -> Plot {
    let mut layers = Vec::new();
    let line = |values: &[f64]| -> Vec<[f64; 2]> {
        rdf.r.iter().zip(values).map(|(&r, &v)| [r, v]).collect()
    };
    let mut push = |values: &[f64], color: Color, name: String, width: f32| {
        layers.push(Layer { mark: Mark::Line { points: line(values), width }, color, name });
    };
    if look.running {
        let mut k = 0;
        for &i in &look.partials {
            let Some(p) = rdf.partials.get(i) else { continue };
            let (a, b) = (p.a.symbol(), p.b.symbol());
            push(&p.n_ab, palette.color(k), format!("{b} around {a}"), 1.5);
            k += 1;
            if p.a != p.b {
                push(&p.n_ba, palette.color(k), format!("{a} around {b}"), 1.5);
                k += 1;
            }
        }
    } else {
        for &i in &look.partials {
            let Some(p) = rdf.partials.get(i) else { continue };
            push(&p.g, palette.color(i), p.name(), 1.5);
        }
        if look.total {
            push(&rdf.total, palette.total, "total".into(), 1.8);
        }
    }
    // Room above the highest point shown.
    let top = layers
        .iter()
        .filter_map(|l| match &l.mark {
            Mark::Line { points, .. } => Some(points),
            _ => None,
        })
        .flatten()
        .filter(|p| p[0] >= range[0] && p[0] <= range[1])
        .map(|p| p[1])
        .fold(0.0, f64::max);
    let y_label = if look.running {
        "n(r), neighbours within r".to_owned()
    } else {
        rdf.quantity().to_owned()
    };
    Plot {
        x_label: "r (Å)".into(),
        y_label,
        x: range,
        y: [0.0, if top > 0.0 { top * 1.08 } else { 1.0 }],
        equal_aspect: false,
        whole_x: false,
        y_ticks: true,
        axes: true,
        layers,
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec3;
    use mergen3d_core::{Element, Lattice, LatticeParameters, Site};

    use super::*;

    fn rock_salt() -> Structure {
        let lattice = Lattice::from_parameters(LatticeParameters::cubic(5.64)).unwrap();
        let mut sites = Vec::new();
        for f in [[0.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.5, 0.0, 0.5], [0.0, 0.5, 0.5]] {
            let na = Element::from_symbol("Na").unwrap();
            let cl = Element::from_symbol("Cl").unwrap();
            sites.push(Site::new("Na", na).at(DVec3::from(f)));
            sites.push(Site::new("Cl", cl).at(DVec3::new(f[0] + 0.5, f[1], f[2])));
        }
        Structure::from_asymmetric_unit(
            "NaCl",
            lattice,
            sites,
            Default::default(),
            Default::default(),
        )
    }

    #[test]
    fn the_plot_shows_the_picked_curves() {
        let mut view = RdfView::default();
        view.set_structure(Arc::new(rock_salt()));
        let rdf = view.rdf_now().unwrap().unwrap();
        // Three partials: all shown at first.
        assert_eq!(view.look.partials.len(), 3);
        let plot = rdf_plot(&rdf, &view.look, view.shown_range(), &Palette::PAPER);
        let names: Vec<&str> = plot.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Na–Na", "Na–Cl", "Cl–Cl", "total"]);
        assert!(plot.y[1] > 1.0);
        view.look.running = true;
        view.look.partials = BTreeSet::from([1]);
        let plot = rdf_plot(&rdf, &view.look, view.shown_range(), &Palette::PAPER);
        let names: Vec<&str> = plot.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Cl around Na", "Na around Cl"]);
        // n(r) reaches 6 Cl around each Na by the first shell, 2.82 Å.
        assert!(plot.y[1] > 6.0);
    }
}
