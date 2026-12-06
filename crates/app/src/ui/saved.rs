//! The view settings a project file keeps (see [`crate::project`]): camera,
//! style, colors, lighting, objects and measurements. What a file lacks or
//! gets wrong keeps its current value.

use glam::{DVec3, Vec3};
use mergen3d_core::{ColorScheme, Element};
use mergen3d_render::{Lighting, Projection};
use serde_json::{Value, json};

use super::{LabelMode, Shading, UiState};
use crate::measure::{AtomImage, MeasureKind, Measurement};
use crate::planes::LatticePlane;
use crate::project::{color_from, color_hex, numbers};
use crate::scene::AtomStyle;
use crate::vectors::Anchor;

impl UiState {
    /// The shown structure's view settings, for a project file.
    pub fn project_view(&self) -> Value {
        let c = &self.camera;
        let projection = match c.projection {
            Projection::Perspective => "perspective",
            Projection::Orthographic => "orthographic",
        };
        let lighting = match self.lighting {
            Lighting::Realistic => "realistic",
            Lighting::Classic => "classic",
            Lighting::Stylized => "stylized",
        };
        let s = &self.shading;
        let labels = match self.labels {
            LabelMode::Off => "off",
            LabelMode::Selected => "selected",
            LabelMode::All => "all",
        };
        let scheme = match self.palette.scheme {
            ColorScheme::Jmol => "jmol",
            ColorScheme::Rasmol => "rasmol",
        };
        let elements: Vec<Value> = self
            .palette
            .changes()
            .into_iter()
            .map(|(e, color, radius)| json!([e.symbol(), color.map(color_hex), radius]))
            .collect();
        let planes: Vec<Value> = self
            .planes
            .iter()
            .map(|p| {
                json!({
                    "hkl": p.hkl,
                    "offset": p.offset,
                    "color": color_hex(p.color),
                    "opacity": p.opacity,
                    "visible": p.visible,
                })
            })
            .collect();
        let v = &self.vectors;
        let anchor = match v.anchor {
            Anchor::Tail => "tail",
            Anchor::Center => "center",
        };
        let manual: Vec<Value> =
            self.manual_vectors.iter().map(|(atom, d)| json!([atom, d.x, d.y, d.z])).collect();
        let measurements: Vec<Value> = self
            .measurements
            .iter()
            .map(|m| {
                let atoms: Vec<Value> = m
                    .atoms
                    .iter()
                    .map(|a| json!([a.atom, a.image[0], a.image[1], a.image[2]]))
                    .collect();
                json!({ "atoms": atoms, "label": m.label })
            })
            .collect();
        json!({
            "camera": {
                "target": c.target.to_array(),
                "yaw": c.yaw,
                "pitch": c.pitch,
                "distance": c.distance,
                "fov_y": c.fov_y,
                "projection": projection,
            },
            "style": self.style.name(),
            "radius_scale": self.radius_scale,
            "bond_radius": self.bond_radius,
            "line_width": self.line_width,
            "background": color_hex(self.background),
            "show": {
                "atoms": self.show_models,
                "bonds": self.show_bonds,
                "cell": self.show_cell,
                "polyhedra": self.show_polyhedra,
                "measurements": self.show_measurements,
            },
            "labels": labels,
            "lighting": lighting,
            "shading": {
                "ambient_occlusion": s.ambient_occlusion,
                "occlusion_radius": s.occlusion_radius,
                "shadows": s.shadows,
                "outlines": s.outlines,
                "exposure": s.exposure,
                "antialiasing": s.antialiasing,
            },
            "colors": { "scheme": scheme, "elements": elements },
            "polyhedra": {
                "centers": self.polyhedra.centers.iter().map(|e| e.symbol()).collect::<Vec<_>>(),
                "opacity": self.polyhedra.opacity,
                "edges": self.polyhedra.edges,
            },
            "planes": planes,
            "hydrogen_bonds": {
                "show": self.hydrogen_bonds.show,
                "max_distance": self.hydrogen_bonds.criteria.max_distance,
                "min_angle": self.hydrogen_bonds.criteria.min_angle,
            },
            "ellipsoids": { "show": self.ellipsoids.show, "probability": self.ellipsoids.probability },
            "vectors": {
                "show": v.show,
                "source": v.source,
                "scale": v.scale,
                "radius": v.radius,
                "color": color_hex(v.color),
                "anchor": anchor,
            },
            "manual_vectors": manual,
            "measurements": measurements,
            "atoms_filter": self.atoms.filter,
        })
    }

    /// Takes the view settings of a project file for the shown structure,
    /// of `atoms` atoms; notes what could not be used.
    pub fn apply_project_view(&mut self, view: &Value, atoms: usize, notes: &mut Vec<String>) {
        if !view.is_object() {
            return;
        }
        let real = |v: &Value| v.as_f64().filter(|x| x.is_finite());
        let float = |v: &Value| real(v).map(|x| x as f32);
        let camera = &view["camera"];
        if let Some(target) = numbers::<3>(&camera["target"]) {
            self.camera.target = Vec3::from_array(target.map(|x| x as f32));
        }
        let c = &mut self.camera;
        for (field, key) in [(&mut c.yaw, "yaw"), (&mut c.pitch, "pitch")] {
            if let Some(x) = float(&camera[key]) {
                *field = x;
            }
        }
        if let Some(x) = float(&camera["distance"]).filter(|&d| d > 0.0) {
            c.distance = x;
        }
        if let Some(x) = float(&camera["fov_y"]).filter(|&f| f > 0.0 && f < 3.0) {
            c.fov_y = x;
        }
        match camera["projection"].as_str() {
            Some("perspective") => c.projection = Projection::Perspective,
            Some("orthographic") => c.projection = Projection::Orthographic,
            _ => {}
        }
        self.animation = None;

        if let Some(style) = view["style"].as_str().and_then(AtomStyle::from_name) {
            self.style = style;
        }
        if let Some(x) = float(&view["radius_scale"]).filter(|&x| x > 0.0) {
            self.radius_scale = x;
        }
        if let Some(x) = float(&view["bond_radius"]).filter(|&x| x > 0.0) {
            self.bond_radius = x;
        }
        if let Some(x) = float(&view["line_width"]).filter(|&x| x > 0.0) {
            self.line_width = x;
        }
        if let Some(color) = color_from(&view["background"]) {
            self.background = color;
        }
        let show = &view["show"];
        for (field, key) in [
            (&mut self.show_models, "atoms"),
            (&mut self.show_bonds, "bonds"),
            (&mut self.show_cell, "cell"),
            (&mut self.show_polyhedra, "polyhedra"),
            (&mut self.show_measurements, "measurements"),
        ] {
            if let Some(b) = show[key].as_bool() {
                *field = b;
            }
        }
        match view["labels"].as_str() {
            Some("off") => self.labels = LabelMode::Off,
            Some("selected") => self.labels = LabelMode::Selected,
            Some("all") => self.labels = LabelMode::All,
            _ => {}
        }
        match view["lighting"].as_str() {
            Some("realistic") => self.set_lighting(Lighting::Realistic),
            Some("classic") => self.set_lighting(Lighting::Classic),
            Some("stylized") => self.set_lighting(Lighting::Stylized),
            _ => {}
        }
        let shading = &view["shading"];
        let s: &mut Shading = &mut self.shading;
        for (field, key) in [
            (&mut s.ambient_occlusion, "ambient_occlusion"),
            (&mut s.occlusion_radius, "occlusion_radius"),
            (&mut s.shadows, "shadows"),
            (&mut s.outlines, "outlines"),
            (&mut s.exposure, "exposure"),
        ] {
            if let Some(x) = float(&shading[key]) {
                *field = x;
            }
        }
        if let Some(b) = shading["antialiasing"].as_bool() {
            s.antialiasing = b;
        }

        let colors = &view["colors"];
        match colors["scheme"].as_str() {
            Some("jmol") => self.palette.scheme = ColorScheme::Jmol,
            Some("rasmol") => self.palette.scheme = ColorScheme::Rasmol,
            _ => {}
        }
        for change in colors["elements"].as_array().into_iter().flatten() {
            let Some(element) = change[0].as_str().and_then(Element::from_symbol) else {
                notes.push(format!("an element color was not understood: {change}"));
                continue;
            };
            if let Some(color) = color_from(&change[1]) {
                self.palette.set_color(element, color);
            }
            if let Some(radius) = float(&change[2]).filter(|&r| r > 0.0) {
                self.palette.set_radius(element, radius);
            }
        }

        let polyhedra = &view["polyhedra"];
        if let Some(centers) = polyhedra["centers"].as_array() {
            self.polyhedra.centers =
                centers.iter().filter_map(|c| c.as_str().and_then(Element::from_symbol)).collect();
        }
        if let Some(x) = float(&polyhedra["opacity"]) {
            self.polyhedra.opacity = x.clamp(0.0, 1.0);
        }
        if let Some(b) = polyhedra["edges"].as_bool() {
            self.polyhedra.edges = b;
        }

        if let Some(planes) = view["planes"].as_array() {
            self.planes = planes
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let hkl = numbers::<3>(&p["hkl"])?.map(|x| x as i32);
                    if hkl == [0; 3] {
                        return None;
                    }
                    let mut plane = LatticePlane::new(hkl, i);
                    plane.offset = real(&p["offset"]).unwrap_or(plane.offset);
                    plane.color = color_from(&p["color"]).unwrap_or(plane.color);
                    plane.opacity = float(&p["opacity"]).unwrap_or(plane.opacity);
                    plane.visible = p["visible"].as_bool().unwrap_or(true);
                    Some(plane)
                })
                .collect();
        }

        let h = &view["hydrogen_bonds"];
        if let Some(b) = h["show"].as_bool() {
            self.hydrogen_bonds.show = b;
        }
        let criteria = &mut self.hydrogen_bonds.criteria;
        criteria.max_distance = real(&h["max_distance"]).unwrap_or(criteria.max_distance);
        criteria.min_angle = real(&h["min_angle"]).unwrap_or(criteria.min_angle);
        let e = &view["ellipsoids"];
        if let Some(b) = e["show"].as_bool() {
            self.ellipsoids.show = b;
        }
        if let Some(p) = float(&e["probability"]).filter(|p| (0.01..=0.99).contains(p)) {
            self.ellipsoids.probability = p;
        }

        let v = &view["vectors"];
        let vectors = &mut self.vectors;
        if let Some(b) = v["show"].as_bool() {
            vectors.show = b;
        }
        if let Some(source) = v["source"].as_str() {
            source.clone_into(&mut vectors.source);
        }
        vectors.scale = real(&v["scale"]).filter(|&x| x > 0.0).unwrap_or(vectors.scale);
        vectors.radius = float(&v["radius"]).filter(|&x| x > 0.0).unwrap_or(vectors.radius);
        vectors.color = color_from(&v["color"]).unwrap_or(vectors.color);
        match v["anchor"].as_str() {
            Some("tail") => vectors.anchor = Anchor::Tail,
            Some("center") => vectors.anchor = Anchor::Center,
            _ => {}
        }
        if let Some(manual) = view["manual_vectors"].as_array() {
            self.manual_vectors = manual
                .iter()
                .filter_map(|m| {
                    let [atom, x, y, z] = numbers::<4>(m)?;
                    (atom >= 0.0 && (atom as usize) < atoms)
                        .then(|| (atom as u32, DVec3::new(x, y, z)))
                })
                .collect();
        }

        if let Some(measurements) = view["measurements"].as_array() {
            self.measurements = measurements
                .iter()
                .filter_map(|m| {
                    let atoms: Option<Vec<AtomImage>> = m["atoms"]
                        .as_array()?
                        .iter()
                        .map(|a| {
                            let [atom, i, j, k] = numbers::<4>(a)?;
                            let image = [i, j, k].map(|x| x as i16);
                            (atom >= 0.0 && (atom as usize) < atoms)
                                .then_some(AtomImage { atom: atom as u32, image })
                        })
                        .collect();
                    let atoms = atoms?;
                    let kind = MeasureKind::with_atoms(atoms.len())?;
                    let label = m["label"].as_str().unwrap_or_default().to_owned();
                    Some(Measurement { kind, atoms, label, value: f64::NAN })
                })
                .collect();
            if self.measurements.len() < measurements.len() {
                notes.push(format!(
                    "{} measurements did not fit the structure",
                    measurements.len() - self.measurements.len()
                ));
            }
        }
        if let Some(filter) = view["atoms_filter"].as_str() {
            self.atoms.set_filter(filter);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::LogBuffer;

    #[test]
    fn views_round_trip() {
        let new = || UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        let mut ui = new();
        ui.camera.yaw = 1.25;
        ui.camera.projection = Projection::Orthographic;
        ui.style = AtomStyle::Stick;
        ui.background = [255, 255, 255];
        ui.show_cell = false;
        ui.labels = LabelMode::All;
        ui.set_lighting(Lighting::Classic);
        ui.shading.outlines = 0.75;
        ui.palette.set_color(Element::O, [1, 2, 3]);
        ui.polyhedra.centers = [Element::from_symbol("Ti").unwrap()].into();
        ui.planes.push(LatticePlane::new([1, 1, 1], 0));
        ui.manual_vectors.insert(2, DVec3::new(0.0, 0.0, 1.5));
        ui.measurements.push(Measurement {
            kind: MeasureKind::Distance,
            atoms: vec![
                AtomImage { atom: 0, image: [0; 3] },
                AtomImage { atom: 1, image: [1, 0, 0] },
            ],
            label: "Ti1 – O1".into(),
            value: 1.95,
        });
        ui.atoms.set_filter("O z>0.5");
        let view = ui.project_view();

        let mut back = new();
        let mut notes = Vec::new();
        back.apply_project_view(&view, 6, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.project_view(), view);
        assert_eq!(back.camera.projection, Projection::Orthographic);
        assert_eq!(back.palette.color(Element::O), [1, 2, 3]);
        assert_eq!(back.measurements[0].atoms, ui.measurements[0].atoms);

        // Atoms the structure lacks are dropped, with a note.
        let mut small = new();
        small.apply_project_view(&view, 1, &mut notes);
        assert!(small.measurements.is_empty() && small.manual_vectors.is_empty());
        assert_eq!(notes.len(), 1);
    }
}
