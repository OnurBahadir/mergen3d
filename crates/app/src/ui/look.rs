//! How a structure looks, apart from what is drawn of it: drawing style,
//! sizes, light, background, colors and projection. Project files keep each
//! structure's; the settings file keeps the one new structures start with.

use mergen3d_core::{ColorScheme, Element};
use mergen3d_render::{Lighting, Projection, Stylize};
use serde_json::{Map, Value, json};

use super::{Action, BACKGROUND, LINE_WIDTH, LabelMode, Shading, UiState};
use crate::palette::Palette;
use crate::planes::HydrogenBonds;
use crate::project::{color_from, color_hex};
use crate::scene::{AtomStyle, BALL_AND_STICK_BOND};
use crate::settings::decimal;

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub style: AtomStyle,
    pub radius_scale: f32,
    pub bond_radius: f32,
    pub line_width: f32,
    pub background: [u8; 3],
    pub lighting: Lighting,
    pub shading: Shading,
    pub palette: Palette,
    pub projection: Projection,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            style: AtomStyle::BallAndStick,
            radius_scale: 1.0,
            bond_radius: BALL_AND_STICK_BOND,
            line_width: LINE_WIDTH,
            background: BACKGROUND,
            lighting: Lighting::default(),
            shading: Shading::of(Lighting::default()),
            palette: Palette::default(),
            projection: UiState::initial_camera().projection,
        }
    }
}

impl Look {
    /// The look of the shown structure.
    pub fn of(state: &UiState) -> Self {
        Self {
            style: state.style,
            radius_scale: state.radius_scale,
            bond_radius: state.bond_radius,
            line_width: state.line_width,
            background: state.background,
            lighting: state.lighting,
            shading: state.shading,
            palette: state.palette.clone(),
            projection: state.camera.projection,
        }
    }

    /// Gives the shown structure this look; what it draws stays.
    pub fn put_on(self, state: &mut UiState) {
        state.style = self.style;
        state.radius_scale = self.radius_scale;
        state.bond_radius = self.bond_radius;
        state.line_width = self.line_width;
        state.background = self.background;
        state.lighting = self.lighting;
        state.shading = self.shading;
        state.palette = self.palette;
        state.camera.projection = self.projection;
    }

    /// Switches the lighting model and resets the shading to its defaults.
    pub fn set_lighting(&mut self, lighting: Lighting) {
        self.lighting = lighting;
        let Shading { stylize, pastel, .. } = self.shading;
        self.shading = Shading { stylize, pastel, ..Shading::of(lighting) };
    }

    /// The entries of a project file's view this is kept in, but for the
    /// camera's projection.
    pub fn to_json(&self) -> Map<String, Value> {
        let lighting = match self.lighting {
            Lighting::Realistic => "realistic",
            Lighting::Classic => "classic",
            Lighting::Stylized => "stylized",
        };
        let s = &self.shading;
        let scheme = match self.palette.scheme {
            ColorScheme::Jmol => "jmol",
            ColorScheme::Rasmol => "rasmol",
        };
        let elements: Vec<Value> = self
            .palette
            .changes()
            .into_iter()
            .map(|(e, color, r)| json!([e.symbol(), color.map(color_hex), r.map(decimal)]))
            .collect();
        let entries = [
            ("style", json!(self.style.name())),
            ("radius_scale", json!(decimal(self.radius_scale))),
            ("bond_radius", json!(decimal(self.bond_radius))),
            ("line_width", json!(decimal(self.line_width))),
            ("background", json!(color_hex(self.background))),
            ("lighting", json!(lighting)),
            (
                "shading",
                json!({
                    "ambient_occlusion": decimal(s.ambient_occlusion),
                    "occlusion_radius": decimal(s.occlusion_radius),
                    "shadows": decimal(s.shadows),
                    "outlines": decimal(s.outlines),
                    "exposure": decimal(s.exposure),
                    "antialiasing": s.antialiasing,
                    "stylize": s.stylize.key(),
                    "pastel": decimal(s.pastel),
                }),
            ),
            ("colors", json!({ "scheme": scheme, "elements": elements })),
        ];
        entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
    }

    /// Takes what [`Look::to_json`] wrote; what is missing or wrong stays.
    pub fn read(&mut self, view: &Value, notes: &mut Vec<String>) {
        let float = |v: &Value| v.as_f64().filter(|x| x.is_finite()).map(|x| x as f32);
        if let Some(style) = view["style"].as_str().and_then(AtomStyle::from_name) {
            self.style = style;
        }
        for (field, key) in [
            (&mut self.radius_scale, "radius_scale"),
            (&mut self.bond_radius, "bond_radius"),
            (&mut self.line_width, "line_width"),
        ] {
            if let Some(x) = float(&view[key]).filter(|&x| x > 0.0) {
                *field = x;
            }
        }
        if let Some(color) = color_from(&view["background"]) {
            self.background = color;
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
        let changes = colors["elements"].as_array();
        if changes.is_some() {
            self.palette = Palette::new(self.palette.scheme);
        }
        for change in changes.into_iter().flatten() {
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
    }
}

/// How the settings and project files write a projection.
pub fn projection_name(projection: Projection) -> &'static str {
    match projection {
        Projection::Perspective => "perspective",
        Projection::Orthographic => "orthographic",
    }
}

pub fn projection_named(name: &Value) -> Option<Projection> {
    match name.as_str()? {
        "perspective" => Some(Projection::Perspective),
        "orthographic" => Some(Projection::Orthographic),
        _ => None,
    }
}

impl UiState {
    /// Gives a structure about to be shown in a new tab the look new
    /// structures start with, with nothing but the usual drawn.
    pub fn start_fresh(&mut self) {
        self.camera = Self::initial_camera();
        self.settings.look.clone().put_on(self);
        self.show_models = true;
        self.show_bonds = true;
        self.show_cell = true;
        self.show_measurements = true;
        self.show_polyhedra = self.style == AtomStyle::Polyhedral;
        self.hydrogen_bonds = HydrogenBonds::default();
        self.ellipsoids.show = false;
        self.labels = LabelMode::Off;
        self.label_note = None;
    }

    /// Gives the shown structure the look new structures start with.
    pub fn use_default_look(&mut self) {
        let polyhedral = self.style == AtomStyle::Polyhedral;
        self.settings.look.clone().put_on(self);
        let now = self.style == AtomStyle::Polyhedral;
        if now != polyhedral {
            self.show_polyhedra = now;
            self.actions.push(Action::PolyhedraChanged);
        }
        self.actions.extend([Action::PaletteChanged, Action::StyleChanged]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::LogBuffer;

    #[test]
    fn a_look_is_taken_written_and_put_on_again() {
        let mut state =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        assert_eq!(Look::of(&state), Look::default());
        let fe = Element::from_symbol("Fe").unwrap();
        state.style = AtomStyle::Stick;
        state.set_lighting(Lighting::Stylized);
        state.shading.stylize = Stylize::Pastel;
        state.shading.outlines = 0.25;
        state.background = [255, 254, 253];
        state.bond_radius = 0.2;
        state.palette.scheme = ColorScheme::Rasmol;
        state.palette.set_color(fe, [1, 2, 3]);
        let look = Look::of(&state);

        let mut read = Look::default();
        let mut notes = Vec::new();
        read.read(&Value::Object(look.to_json()), &mut notes);
        assert_eq!(read, look);
        assert!(notes.is_empty());

        let mut other =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        other.labels = LabelMode::All;
        other.show_bonds = false;
        other.settings.look = look.clone();
        other.start_fresh();
        assert_eq!(Look::of(&other), look);
        assert!(other.show_bonds && other.labels == LabelMode::Off);

        // What a file gets wrong keeps its value.
        read.read(&json!({ "style": "glass", "bond_radius": -1, "shading": 3 }), &mut notes);
        assert_eq!(read, look);
        read.read(&json!({ "colors": { "elements": [["Qq", "#000000"]] } }), &mut notes);
        assert_eq!(notes.len(), 1);
    }
}
