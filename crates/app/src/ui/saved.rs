//! The view settings a project file keeps (see [`crate::project`]): camera,
//! style, colors, lighting, objects, isosurfaces and measurements. What a
//! file lacks or gets wrong keeps its current value.

use glam::{DVec3, Vec3};
use mergen3d_core::{ColorScheme, Element};
use mergen3d_render::{Lighting, Projection};
use serde_json::{Value, json};

use super::{LabelMode, Shading, UiState};
use crate::isosurfaces::{ColorSource, FieldChoice, Gradient, IsoLevel, field_named};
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
            "isosurfaces": self.isosurfaces_json(),
        })
    }

    /// The isosurface settings, fields by name.
    fn isosurfaces_json(&self) -> Value {
        let Some(info) = &self.volume else { return Value::Null };
        let name =
            |c: FieldChoice| info.choices.iter().find(|(f, _)| *f == c).map(|(_, n)| n.clone());
        let style = &self.isosurfaces;
        let levels: Vec<Value> = style
            .levels
            .iter()
            .map(|l| {
                json!({
                    "level": l.level,
                    "color": color_hex(l.color),
                    "negative": color_hex(l.negative),
                    "opacity": l.opacity,
                    "visible": l.visible,
                })
            })
            .collect();
        let coloring = &style.coloring;
        let color_by = match coloring.source {
            ColorSource::Levels => Value::Null,
            ColorSource::Field(c) => json!({ "field": name(c) }),
            ColorSource::Other(c) => {
                let field = self.color_volume.as_ref().map(|o| c.name(&o.volume));
                json!({ "other": field })
            }
        };
        json!({
            "show": style.show,
            "field": name(style.field),
            "levels": levels,
            "both_signs": style.both_signs,
            "follow_boundary": style.follow_boundary,
            "color_by": color_by,
            "color_scale": coloring.gradient.key(),
            "color_range": coloring.range,
        })
    }

    /// Takes saved isosurface settings, finding fields by name; the field
    /// drawn may change, so what the window shows about it must be
    /// recomputed.
    fn apply_isosurfaces(&mut self, saved: &Value, notes: &mut Vec<String>) {
        let Some(info) = &self.volume else { return };
        if !saved.is_object() {
            return;
        }
        let float = |v: &Value| v.as_f64().filter(|x| x.is_finite()).map(|x| x as f32);
        let find = |name: &str| info.choices.iter().find(|(_, n)| n == name).map(|(c, _)| *c);
        let style = &mut self.isosurfaces;
        if let Some(name) = saved["field"].as_str() {
            match find(name) {
                Some(field) => style.field = field,
                None => notes.push(format!("the data has no field {name:?} to draw")),
            }
        }
        if let Some(b) = saved["show"].as_bool() {
            style.show = b;
        }
        if let Some(levels) = saved["levels"].as_array() {
            style.levels = levels
                .iter()
                .enumerate()
                .filter_map(|(i, l)| {
                    let mut level = IsoLevel::new(float(&l["level"])?, i);
                    level.color = color_from(&l["color"]).unwrap_or(level.color);
                    level.negative = color_from(&l["negative"]).unwrap_or(level.negative);
                    level.opacity =
                        float(&l["opacity"]).map_or(level.opacity, |o| o.clamp(0.0, 1.0));
                    level.visible = l["visible"].as_bool().unwrap_or(true);
                    Some(level)
                })
                .collect();
        }
        for (field, key) in
            [(&mut style.both_signs, "both_signs"), (&mut style.follow_boundary, "follow_boundary")]
        {
            if let Some(b) = saved[key].as_bool() {
                *field = b;
            }
        }
        let coloring = &mut style.coloring;
        if let Some(gradient) = saved["color_scale"].as_str().and_then(Gradient::named) {
            coloring.gradient = gradient;
        }
        if let Some([lo, hi]) = numbers::<2>(&saved["color_range"]).map(|r| r.map(|x| x as f32))
            && lo < hi
        {
            coloring.range = [lo, hi];
        }
        let color_by = &saved["color_by"];
        coloring.source = if let Some(name) = color_by["field"].as_str() {
            find(name).map_or(ColorSource::Levels, ColorSource::Field)
        } else if let Some(name) = color_by["other"].as_str() {
            let other = self.color_volume.as_ref().and_then(|o| field_named(&o.volume, name));
            if other.is_none() {
                notes.push(format!("the isosurfaces' colors from {name:?} were left out"));
            }
            other.map_or(ColorSource::Levels, ColorSource::Other)
        } else {
            ColorSource::Levels
        };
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
        self.apply_isosurfaces(&view["isosurfaces"], notes);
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

    #[test]
    fn isosurfaces_round_trip_by_field_name() {
        use crate::isosurfaces::{self, ColorVolume, IsosurfaceStyle};
        use mergen3d_core::{Field, Quantity, Volume};
        use std::sync::Arc;
        let volume = |names: &[&str], quantity| {
            let edges = [DVec3::X * 3.0, DVec3::Y * 3.0, DVec3::Z * 3.0];
            let values: Vec<f32> = (0..8).map(|i| i as f32).collect();
            let fields =
                names.iter().map(|n| Field { name: (*n).into(), values: values.clone() }).collect();
            Volume::new(quantity, [2; 3], DVec3::ZERO, edges, true, fields).unwrap()
        };
        let density = volume(&["total", "magnetization"], Quantity::ChargeDensity);
        let potential = volume(&["potential"], Quantity::Potential);
        let new = || {
            let mut ui =
                UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
            let (style, info) = IsosurfaceStyle::for_volume(&density, None);
            (ui.isosurfaces, ui.volume) = (style, Some(info));
            ui.color_volume = Some(ColorVolume {
                path: "LOCPOT".into(),
                volume: Arc::new(potential.clone()),
                bytes: None,
            });
            ui
        };
        let mut ui = new();
        let style = &mut ui.isosurfaces;
        style.field = FieldChoice::SpinDown;
        style.levels = vec![IsoLevel::new(0.5, 0), IsoLevel::new(2.0, 1)];
        style.levels[1].visible = false;
        style.levels[1].opacity = 1.0;
        style.follow_boundary = false;
        style.coloring.source = ColorSource::Other(FieldChoice::Stored(0));
        style.coloring.gradient = Gradient::Heat;
        style.coloring.range = [-3.0, 0.5];
        let view = ui.project_view();
        assert_eq!(view["isosurfaces"]["field"], "spin down");
        assert_eq!(view["isosurfaces"]["color_by"]["other"], "potential");

        let mut back = new();
        let mut notes = Vec::new();
        back.apply_project_view(&view, 1, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.isosurfaces, ui.isosurfaces);

        // Colors by a field of the same data; a field the data lacks is noted.
        ui.isosurfaces.coloring.source = ColorSource::Field(FieldChoice::Stored(1));
        let mut view = ui.project_view();
        let mut back = new();
        back.apply_project_view(&view, 1, &mut notes);
        assert_eq!(back.isosurfaces.coloring.source, ui.isosurfaces.coloring.source);
        view["isosurfaces"]["field"] = json!("ELF");
        back.color_volume = None;
        view["isosurfaces"]["color_by"] = json!({ "other": "potential" });
        back.apply_project_view(&view, 1, &mut notes);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert_eq!(back.isosurfaces.coloring.source, ColorSource::Levels);
        // Without data, nothing is saved or taken.
        let mut plain =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        assert!(plain.project_view()["isosurfaces"].is_null());
        plain.apply_project_view(&view, 1, &mut notes);
        assert_eq!(plain.isosurfaces, isosurfaces::IsosurfaceStyle::default());
    }
}
