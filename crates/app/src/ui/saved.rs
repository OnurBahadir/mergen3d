//! The view settings a project file keeps (see [`crate::project`]): camera,
//! style, colors, lighting, objects, isosurfaces, slices, volume rendering,
//! sphere integral settings and measurements.
//! What a file lacks or gets wrong keeps its current value.

use glam::{DVec3, Vec3};
use mergen3d_core::{ColorScheme, Element};
use mergen3d_render::{Lighting, Projection, Stylize};
use serde_json::{Value, json};

use super::{LabelMode, Shading, UiState};
use crate::animation::{CameraClock, CameraTrack};
use crate::integrals::Centers;
use crate::isosurfaces::{ColorSource, FieldChoice, Gradient, IsoLevel, field_named};
use crate::measure::{AtomImage, MeasureKind, Measurement};
use crate::planes::LatticePlane;
use crate::project::{color_from, color_hex, numbers};
use crate::scene::AtomStyle;
use crate::slices::{Slice, SlicePlane};
use crate::vectors::Anchor;
use crate::volume_render::OpacityPoint;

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
                "stylize": s.stylize.key(),
                "pastel": s.pastel,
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
            "slices": self.slices_json(),
            "map_slice": self.map_slice,
            "integrals": self.integrals_json(),
            "volume_render": self.volume_render_json(),
            "render": self.render.to_json(),
            "camera_track": self.camera_track.to_json(),
            "camera_animation": self.camera_clock.as_ref().map(CameraClock::to_json),
        })
    }

    /// Volume rendering, its field by name.
    fn volume_render_json(&self) -> Value {
        let Some(info) = &self.volume else { return Value::Null };
        let r = &self.volume_render;
        let field = info.choices.iter().find(|(f, _)| *f == r.field).map(|(_, n)| n.clone());
        json!({
            "show": r.show,
            "field": field,
            "colors": r.gradient.key(),
            "logarithmic": r.logarithmic,
            "range": r.range,
            "opacity": r.points.iter().map(|p| [p.at, p.opacity]).collect::<Vec<_>>(),
            "density": r.density,
        })
    }

    fn apply_volume_render(&mut self, saved: &Value, notes: &mut Vec<String>) {
        let Some(info) = &self.volume else { return };
        if !saved.is_object() {
            return;
        }
        let float = |v: &Value| v.as_f64().filter(|x| x.is_finite()).map(|x| x as f32);
        let r = &mut self.volume_render;
        if let Some(name) = saved["field"].as_str() {
            match info.choices.iter().find(|(_, n)| n == name) {
                Some((field, _)) => r.field = *field,
                None => notes.push(format!("the data has no field {name:?} to render")),
            }
        }
        if let Some(show) = saved["show"].as_bool() {
            r.show = show;
        }
        if let Some(gradient) = saved["colors"].as_str().and_then(Gradient::named) {
            r.gradient = gradient;
        }
        if let Some(logarithmic) = saved["logarithmic"].as_bool() {
            r.logarithmic = logarithmic;
        }
        if let Some([lo, hi]) = numbers::<2>(&saved["range"]).filter(|[lo, hi]| lo < hi) {
            r.range = [lo as f32, hi as f32];
        }
        if let Some(points) = saved["opacity"].as_array() {
            let points: Vec<OpacityPoint> = points
                .iter()
                .filter_map(|p| {
                    numbers::<2>(p).map(|[at, o]| OpacityPoint::new(at as f32, o as f32))
                })
                .collect();
            if points.len() >= 2 {
                r.points = points;
            }
        }
        if let Some(density) = float(&saved["density"]) {
            r.density = density.clamp(0.0, 1.0);
        }
        r.tidy_points();
    }

    /// The Sphere Integrals window's settings (not its result, which is
    /// quick to make again).
    fn integrals_json(&self) -> Value {
        if self.volume.is_none() {
            return Value::Null;
        }
        let it = &self.integrals;
        let radii: serde_json::Map<String, Value> =
            it.radii.iter().map(|(e, r)| (e.symbol().to_owned(), json!(r))).collect();
        json!({
            "centers": it.centers.key(),
            "point": it.point,
            "point_radius": it.point_radius,
            "radii": radii,
        })
    }

    fn apply_integrals(&mut self, saved: &Value) {
        if self.volume.is_none() || !saved.is_object() {
            return;
        }
        let positive = |v: &Value| v.as_f64().filter(|r| r.is_finite() && *r > 0.0);
        let it = &mut self.integrals;
        if let Some(centers) = saved["centers"].as_str().and_then(Centers::from_key) {
            it.centers = centers;
        }
        if let Some(point) = numbers::<3>(&saved["point"]) {
            it.point = point;
        }
        if let Some(radius) = positive(&saved["point_radius"]) {
            it.point_radius = radius;
        }
        for (symbol, radius) in saved["radii"].as_object().into_iter().flatten() {
            if let (Some(element), Some(radius)) = (Element::from_symbol(symbol), positive(radius))
            {
                it.set_radius(element, radius);
            }
        }
    }

    /// The slices, fields by name; planes through atoms by the atoms'
    /// positions.
    fn slices_json(&self) -> Value {
        let Some(info) = &self.volume else { return Value::Null };
        let name =
            |c: FieldChoice| info.choices.iter().find(|(f, _)| *f == c).map(|(_, n)| n.clone());
        let slices: Vec<Value> = self
            .slices
            .iter()
            .map(|slice| {
                let plane = match &slice.plane {
                    SlicePlane::Lattice { hkl, offset } => json!({ "hkl": hkl, "offset": offset }),
                    SlicePlane::Atoms { points, labels } => json!({
                        "atoms": points.map(|p| [p.x, p.y, p.z]),
                        "labels": labels,
                    }),
                };
                let [r, g, b, a] = slice.contour_color;
                json!({
                    "plane": plane,
                    "field": name(slice.field),
                    "color_scale": slice.gradient.key(),
                    "range": slice.range,
                    "logarithmic": slice.logarithmic,
                    "contours": slice.contours,
                    "contour_color": color_hex([r, g, b]),
                    "contour_opacity": f32::from(a) / 255.0,
                    "opacity": slice.opacity,
                    "visible": slice.visible,
                })
            })
            .collect();
        Value::Array(slices)
    }

    /// Takes saved slices, finding fields by name; their values are sampled
    /// when the view is drawn.
    fn apply_slices(&mut self, saved: &Value, map_slice: &Value, notes: &mut Vec<String>) {
        let Some(info) = &self.volume else { return };
        let Some(saved) = saved.as_array() else { return };
        let float = |v: &Value| v.as_f64().filter(|x| x.is_finite());
        let mut slices = Vec::new();
        for item in saved {
            let p = &item["plane"];
            let plane = if let Some(hkl) = numbers::<3>(&p["hkl"]) {
                let hkl = hkl.map(|x| x.round() as i32);
                let Some(offset) = float(&p["offset"]).filter(|_| hkl != [0; 3]) else { continue };
                SlicePlane::Lattice { hkl, offset }
            } else if let Some(atoms) = p["atoms"].as_array().filter(|a| a.len() == 3) {
                let points: Option<Vec<DVec3>> =
                    atoms.iter().map(|a| numbers::<3>(a).map(DVec3::from_array)).collect();
                let Some(points) = points else { continue };
                let labels: [String; 3] = std::array::from_fn(|i| {
                    p["labels"][i].as_str().map_or_else(|| format!("#{}", i + 1), str::to_owned)
                });
                SlicePlane::Atoms { points: [points[0], points[1], points[2]], labels }
            } else {
                notes.push("a slice without a plane was left out".to_owned());
                continue;
            };
            let field = match item["field"].as_str() {
                Some(name) => match info.choices.iter().find(|(_, n)| n == name) {
                    Some((c, _)) => *c,
                    None => {
                        notes.push(format!("the data has no field {name:?} for a slice"));
                        continue;
                    }
                },
                None => FieldChoice::Stored(0),
            };
            let mut slice = Slice::new(plane, field);
            if let Some(gradient) = item["color_scale"].as_str().and_then(Gradient::named) {
                slice.gradient = gradient;
            }
            slice.logarithmic = item["logarithmic"].as_bool().unwrap_or(false);
            if let Some([lo, hi]) = numbers::<2>(&item["range"]).map(|r| r.map(|x| x as f32))
                && lo < hi
                && (!slice.logarithmic || lo > 0.0)
            {
                slice.range = [lo, hi];
            }
            if let Some(n) = item["contours"].as_u64() {
                slice.contours = n.min(64) as u32;
            }
            let [_, _, _, alpha] = slice.contour_color;
            let [r, g, b] = color_from(&item["contour_color"]).unwrap_or([16, 16, 20]);
            let alpha = float(&item["contour_opacity"])
                .map_or(alpha, |a| (a.clamp(0.0, 1.0) * 255.0).round() as u8);
            slice.contour_color = [r, g, b, alpha];
            if let Some(o) = float(&item["opacity"]) {
                slice.opacity = o.clamp(0.0, 1.0) as f32;
            }
            slice.visible = item["visible"].as_bool().unwrap_or(true);
            slices.push(slice);
        }
        self.slices = slices;
        self.slice_samples.clear();
        self.map_slice =
            map_slice.as_u64().map_or(0, |i| i as usize).min(self.slices.len().saturating_sub(1));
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
        if let Some(stylize) = shading["stylize"].as_str().and_then(Stylize::from_key) {
            s.stylize = stylize;
        }
        if let Some(x) = float(&shading["pastel"]) {
            s.pastel = x.clamp(0.0, 1.0);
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
        self.apply_slices(&view["slices"], &view["map_slice"], notes);
        self.apply_integrals(&view["integrals"]);
        self.apply_volume_render(&view["volume_render"], notes);
        self.render.apply_json(&view["render"], notes);
        if view["camera_track"].is_object() {
            self.camera_track = CameraTrack::from_json(&view["camera_track"]);
        }
        let animation = &view["camera_animation"];
        self.camera_clock = animation.is_object().then(|| CameraClock::from_json(animation));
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
        ui.shading.stylize = Stylize::Pastel;
        ui.shading.pastel = 0.7;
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
        ui.camera_track.turntable = 180.0;
        ui.camera_track.keep_view(3.0, &ui.camera.clone(), 10.0);
        ui.camera_clock = Some(CameraClock::new(48, 24.0));
        let view = ui.project_view();

        let mut back = new();
        let mut notes = Vec::new();
        back.apply_project_view(&view, 6, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.project_view(), view);
        assert_eq!(back.camera.projection, Projection::Orthographic);
        // The pastel look is kept across lighting changes and in the file.
        assert_eq!((back.shading.stylize, back.shading.pastel), (Stylize::Pastel, 0.7));
        assert_eq!(back.palette.color(Element::O), [1, 2, 3]);
        assert_eq!(back.measurements[0].atoms, ui.measurements[0].atoms);
        assert_eq!(back.camera_track.keys.len(), 1);
        assert_eq!(back.camera_clock.map(|c| c.length), Some(48));

        // Atoms the structure lacks are dropped, with a note.
        let mut small = new();
        small.apply_project_view(&view, 1, &mut notes);
        assert!(small.measurements.is_empty() && small.manual_vectors.is_empty());
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn isosurfaces_round_trip_by_field_name() {
        use crate::isosurfaces::{self, IsosurfaceStyle, VolumeFile};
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
            ui.integrals.radii = vec![(Element::O, 0.66)];
            ui.color_volume = Some(VolumeFile {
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
        ui.integrals.centers = crate::integrals::Centers::Point;
        ui.integrals.point = [0.25, 0.5, 0.75];
        ui.integrals.point_radius = 1.7;
        assert!(ui.integrals.set_radius(Element::O, 1.1));
        let r = &mut ui.volume_render;
        r.show = true;
        r.field = FieldChoice::SpinUp;
        r.gradient = Gradient::Viridis;
        r.logarithmic = true;
        r.range = [0.01, 30.0];
        r.points = crate::volume_render::OpacityShape::Band.points();
        r.density = 0.7;
        let view = ui.project_view();
        assert_eq!(view["volume_render"]["field"], "spin up");
        assert_eq!(view["isosurfaces"]["field"], "spin down");
        assert_eq!(view["isosurfaces"]["color_by"]["other"], "potential");
        assert_eq!(view["integrals"]["radii"]["O"], 1.1);

        let mut back = new();
        let mut notes = Vec::new();
        back.apply_project_view(&view, 1, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.isosurfaces, ui.isosurfaces);
        assert_eq!(back.integrals, ui.integrals);
        assert_eq!(back.volume_render, ui.volume_render);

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

    #[test]
    fn slices_round_trip_with_their_planes_and_colors() {
        use crate::isosurfaces::IsosurfaceStyle;
        let (_, density) = mergen3d_core::demo::perovskite_density(8, true);
        let new = || {
            let mut ui =
                UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
            let (style, info) = IsosurfaceStyle::for_volume(&density, None);
            (ui.isosurfaces, ui.volume) = (style, Some(info));
            ui
        };
        let mut ui = new();
        let mut lattice =
            Slice::new(SlicePlane::Lattice { hkl: [1, 1, 0], offset: 0.75 }, FieldChoice::SpinUp);
        lattice.gradient = Gradient::Spectrum;
        lattice.range = [0.01, 5.0];
        lattice.logarithmic = true;
        lattice.contours = 12;
        lattice.contour_color = [250, 250, 250, 128];
        lattice.opacity = 0.5;
        let mut atoms = Slice::new(
            SlicePlane::Atoms {
                points: [DVec3::ZERO, DVec3::X, DVec3::new(0.5, 2.0, 0.25)],
                labels: ["Sr1".into(), "Ti1".into(), "O2".into()],
            },
            FieldChoice::Stored(1),
        );
        atoms.visible = false;
        atoms.range = [-0.2, 0.2];
        ui.slices = vec![lattice, atoms];
        ui.map_slice = 1;
        let view = ui.project_view();
        assert_eq!(view["slices"][0]["field"], "spin up");
        assert_eq!(view["slices"][1]["plane"]["labels"][2], "O2");

        let mut back = new();
        let mut notes = Vec::new();
        back.apply_project_view(&view, 5, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back.slices, ui.slices);
        assert_eq!(back.map_slice, 1);
        // A slice of a field the data lacks is left out, with a note.
        let mut view = view;
        view["slices"][0]["field"] = json!("ELF");
        let mut back = new();
        back.apply_project_view(&view, 5, &mut notes);
        assert_eq!(back.slices.len(), 1);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert_eq!(back.map_slice, 0);
    }
}
