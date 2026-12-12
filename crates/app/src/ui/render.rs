//! The Render window: path tracing in the 3D view (the toolbar's RENDER),
//! the light and materials it uses, and images made with it.

use std::path::Path;
use std::sync::Arc;

use egui::{ComboBox, Grid, Slider, Ui, vec2};
use mergen3d_pathtracer::{
    EnvImage, Environment, Finish, Lighting, Material, Materials, ObjectKind, TraceSettings,
};
use serde_json::{Map, Value, json};

use super::theme::WARN;
use super::widgets;
use super::windows::{heading, note, place};
use super::{Action, UiState};

/// How path traced images look and are made.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    pub lighting: Lighting,
    pub materials: Materials,
    /// Surfaces a path bounces off at most.
    pub bounces: u32,
    pub denoise: bool,
    pub depth_of_field: bool,
    /// Lens radius in Å.
    pub aperture: f32,
    /// Distance in focus from the eye, Å; `None`: the camera's target.
    pub focus: Option<f32>,
    /// Samples per pixel of an image.
    pub samples: u32,
    /// The 3D view stops adding samples here.
    pub preview_samples: u32,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            lighting: Lighting::default(),
            materials: Materials::default(),
            bounces: 6,
            denoise: true,
            depth_of_field: false,
            aperture: 0.15,
            focus: None,
            samples: 256,
            preview_samples: 256,
        }
    }
}

impl RenderOptions {
    /// Most samples per pixel an image may take.
    pub const MAX_SAMPLES: u32 = 16_384;

    /// For a project file.
    pub fn to_json(&self) -> Value {
        let l = &self.lighting;
        let environment = match &l.environment {
            Environment::Image(image) => json!({ "image": image.path.display().to_string() }),
            other => json!(other.key()),
        };
        let material = |m: &Material| json!({ "finish": m.finish.key(), "roughness": m.roughness });
        let mut materials = Map::new();
        for kind in ObjectKind::ALL {
            materials.insert(kind.key().into(), material(&self.materials.get(kind)));
        }
        let elements: Map<String, Value> =
            self.materials.elements.iter().map(|(e, m)| (e.clone(), material(m))).collect();
        materials.insert("elements".into(), Value::Object(elements));
        json!({
            "environment": environment,
            "intensity": l.intensity,
            "rotation": l.rotation,
            "show_environment": l.show_environment,
            "materials": materials,
            "bounces": self.bounces,
            "denoise": self.denoise,
            "depth_of_field": self.depth_of_field,
            "aperture": self.aperture,
            "focus": self.focus,
            "samples": self.samples,
            "preview_samples": self.preview_samples,
        })
    }

    /// Takes what a project file saved; what is missing or wrong stays.
    pub fn apply_json(&mut self, saved: &Value, notes: &mut Vec<String>) {
        if !saved.is_object() {
            return;
        }
        let float = |v: &Value| v.as_f64().filter(|x| x.is_finite()).map(|x| x as f32);
        let count = |v: &Value, max: u32| v.as_u64().map(|n| (n as u32).clamp(1, max));
        match &saved["environment"] {
            Value::String(key) => match Environment::from_key(key) {
                Some(environment) => self.lighting.environment = environment,
                None => notes.push(format!("unknown environment {key:?}")),
            },
            Value::Object(image) => {
                if let Some(path) = image.get("image").and_then(Value::as_str) {
                    match EnvImage::open(Path::new(path)) {
                        Ok(image) => {
                            self.lighting.environment = Environment::Image(Arc::new(image));
                        }
                        Err(error) => notes.push(format!("the environment is the studio: {error}")),
                    }
                }
            }
            _ => {}
        }
        if let Some(x) = float(&saved["intensity"]) {
            self.lighting.intensity = x.clamp(0.0, 100.0);
        }
        if let Some(x) = float(&saved["rotation"]) {
            self.lighting.rotation = x.clamp(-180.0, 180.0);
        }
        if let Some(show) = saved["show_environment"].as_bool() {
            self.lighting.show_environment = show;
        }
        let material = |v: &Value| -> Option<Material> {
            let finish = Finish::from_key(v["finish"].as_str()?)?;
            Some(Material::new(finish, float(&v["roughness"]).unwrap_or(0.3).clamp(0.0, 1.0)))
        };
        let materials = &saved["materials"];
        for kind in ObjectKind::ALL {
            if let Some(m) = material(&materials[kind.key()]) {
                self.materials.set(kind, m);
            }
        }
        if let Some(elements) = materials["elements"].as_object() {
            self.materials.elements =
                elements.iter().filter_map(|(e, v)| Some((e.clone(), material(v)?))).collect();
        }
        if let Some(n) = count(&saved["bounces"], 32) {
            self.bounces = n;
        }
        if let Some(denoise) = saved["denoise"].as_bool() {
            self.denoise = denoise;
        }
        if let Some(on) = saved["depth_of_field"].as_bool() {
            self.depth_of_field = on;
        }
        if let Some(x) = float(&saved["aperture"]) {
            self.aperture = x.clamp(0.001, 100.0);
        }
        if saved.get("focus").is_some() {
            self.focus = float(&saved["focus"]).filter(|&f| f > 0.0);
        }
        if let Some(n) = count(&saved["samples"], Self::MAX_SAMPLES) {
            self.samples = n;
        }
        if let Some(n) = count(&saved["preview_samples"], 4096) {
            self.preview_samples = n;
        }
    }

    pub fn trace_settings(&self, exposure: f32) -> TraceSettings {
        TraceSettings {
            bounces: self.bounces.clamp(1, 32),
            aperture: if self.depth_of_field { self.aperture.max(0.0) } else { 0.0 },
            focus: self.focus,
            exposure,
            denoise: self.denoise,
        }
    }
}

/// How the path traced view is doing, as the app reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RenderStatus {
    pub samples: u32,
    pub samples_per_second: f64,
    /// The scene's hierarchy is being built.
    pub building: bool,
    /// Primitives traced and how long building took, in seconds.
    pub scene: Option<(usize, f64)>,
    pub error: Option<String>,
}

const ENVIRONMENTS: [&str; 4] = ["Studio", "Sky", "Gradient", "HDR image"];

pub(super) fn render_window(ctx: &egui::Context, state: &mut UiState) {
    if !state.windows.render {
        return;
    }
    let mut open = state.windows.render;
    place(egui::Window::new("Render"), 190.0)
        .open(&mut open)
        .resizable(false)
        .default_width(300.0)
        // As tall as it needs where the screen has room; scrolls where not.
        .default_height(760.0)
        .vscroll(true)
        .show(ctx, |ui| {
            view_section(ui, state);
            light_section(ui, state);
            materials_section(ui, &mut state.render.materials);
            camera_section(ui, state);
            image_section(ui, state);
        });
    state.windows.render = open;
}

fn view_section(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "3D view");
    widgets::check(ui, &mut state.path_traced, "Path trace the view", true)
        .on_hover_text("Same as RENDER on the toolbar");
    let status = &state.render_status;
    if let Some(error) = &status.error {
        ui.colored_label(WARN, error);
    } else if state.path_traced {
        let text = if status.building {
            "Building the scene's hierarchy…".to_string()
        } else if status.samples == 0 {
            "Tracing the first samples…".to_string()
        } else {
            format!(
                "{} / {} samples · {:.1} per second",
                status.samples, state.render.preview_samples, status.samples_per_second
            )
        };
        note(ui, text);
        if let Some((primitives, seconds)) = status.scene {
            note(
                ui,
                format!(
                    "{} shapes, hierarchy in {:.0} ms",
                    crate::scene::group_thousands(primitives),
                    seconds * 1e3
                ),
            );
        }
    }
    ui.horizontal(|ui| {
        ui.label("Stop at");
        widgets::number_field(ui, &mut state.render.preview_samples, 1..=4096, 8.0, 0, 56.0);
        ui.label("samples");
    });
    note(ui, "Lines, slices, volume rendering, labels and marks are drawn over it as in the view.");
}

fn light_section(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Light");
    let lighting = &mut state.render.lighting;
    let current = match lighting.environment {
        Environment::Studio => 0,
        Environment::Sky => 1,
        Environment::Gradient => 2,
        Environment::Image(_) => 3,
    };
    ui.horizontal_wrapped(|ui| {
        for (i, name) in ENVIRONMENTS.iter().enumerate() {
            if ui.radio(current == i, *name).clicked() && current != i {
                match i {
                    0 => lighting.environment = Environment::Studio,
                    1 => lighting.environment = Environment::Sky,
                    2 => lighting.environment = Environment::Gradient,
                    _ => state.actions.push(Action::OpenEnvironment),
                }
            }
        }
    });
    if let Environment::Image(image) = &lighting.environment {
        let name = image.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into());
        ui.horizontal(|ui| {
            note(ui, format!("{name}, {} × {}", image.width, image.height));
            if ui.small_button("Open...").clicked() {
                state.actions.push(Action::OpenEnvironment);
            }
        });
    }
    let note_text = match lighting.environment {
        Environment::Studio => "The 3D view's light, with soft shadows; turns with the camera.",
        Environment::Sky => "Sky and sun; stays with the scene.",
        Environment::Gradient => "Even light without a sun; turns with the camera.",
        Environment::Image(_) => "Your HDR photograph; stays with the scene.",
    };
    note(ui, note_text);
    Grid::new("render_light").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label("Intensity");
        ui.add(Slider::new(&mut lighting.intensity, 0.0..=4.0));
        ui.end_row();
        ui.label("Turn");
        let fixed = !lighting.environment.follows_camera();
        ui.add_enabled(fixed, Slider::new(&mut lighting.rotation, -180.0..=180.0).suffix("°"));
        ui.end_row();
    });
    widgets::check(ui, &mut lighting.show_environment, "Show it behind the scene", true)
        .on_hover_text("Otherwise the background color, or transparency in images");
}

fn materials_section(ui: &mut Ui, materials: &mut Materials) {
    heading(ui, "Materials");
    Grid::new("render_materials").num_columns(3).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        for kind in ObjectKind::ALL {
            ui.label(kind.label());
            let mut material = materials.get(kind);
            finish_picker(ui, kind.key(), &mut material);
            ui.add(Slider::new(&mut material.roughness, 0.0..=1.0).text("rough"));
            materials.set(kind, material);
            ui.end_row();
        }
    });
    note(ui, "Atoms of one element: Properties › Atoms.");
}

/// A finish chosen from a list; returns whether it changed.
pub(super) fn finish_picker(ui: &mut Ui, id: &str, material: &mut Material) -> bool {
    let before = material.finish;
    ComboBox::from_id_salt(("finish", id))
        .width(78.0)
        .selected_text(material.finish.label())
        .show_ui(ui, |ui| {
            for finish in Finish::ALL {
                ui.selectable_value(&mut material.finish, finish, finish.label());
            }
        });
    material.finish != before
}

/// Path traced materials of single elements (Properties › Atoms).
pub(super) fn element_materials(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Path traced material");
    let elements = state.built.elements.clone();
    let materials = &mut state.render.materials;
    Grid::new("element_materials").num_columns(4).spacing(vec2(8.0, 4.0)).show(ui, |ui| {
        for element in elements {
            let symbol = element.symbol();
            ui.label(egui::RichText::new(symbol).font(super::theme::mono(12.0)));
            let at = materials.elements.iter().position(|(e, _)| e == symbol);
            let mut own = at.is_some();
            if widgets::check(ui, &mut own, "Own", true)
                .on_hover_text("Otherwise the atoms' material in the Render window")
                .changed()
            {
                match at {
                    None => {
                        let all = materials.get(ObjectKind::Atoms);
                        materials.elements.push((symbol.to_string(), all));
                    }
                    Some(i) => {
                        materials.elements.remove(i);
                    }
                }
            }
            match materials.elements.iter_mut().find(|(e, _)| e == symbol) {
                Some((_, material)) => {
                    finish_picker(ui, symbol, material);
                    ui.add(Slider::new(&mut material.roughness, 0.0..=1.0).text("rough"));
                }
                None => {
                    ui.label("");
                    ui.label("");
                }
            }
            ui.end_row();
        }
    });
}

fn camera_section(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Camera and quality");
    let perspective = state.camera.projection == mergen3d_render::Projection::Perspective;
    let options = &mut state.render;
    widgets::check(ui, &mut options.depth_of_field, "Depth of field", perspective)
        .on_disabled_hover_text("Perspective views only");
    if options.depth_of_field && perspective {
        Grid::new("render_lens").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
            ui.label("Aperture");
            ui.add(Slider::new(&mut options.aperture, 0.01..=2.0).logarithmic(true).suffix(" Å"));
            ui.end_row();
            ui.label("Focus");
            let mut on_target = options.focus.is_none();
            ui.horizontal(|ui| {
                widgets::check(ui, &mut on_target, "Target", true)
                    .on_hover_text("Sharp at the point the camera turns around");
                let mut distance = options.focus.unwrap_or(state.camera.distance);
                if !on_target {
                    widgets::number_field(ui, &mut distance, 0.1..=10_000.0, 0.1, 1, 64.0);
                    ui.label("Å");
                }
                options.focus = (!on_target).then_some(distance);
            });
            ui.end_row();
        });
    }
    Grid::new("render_quality").num_columns(2).spacing(vec2(8.0, 6.0)).show(ui, |ui| {
        ui.label("Bounces");
        ui.add(Slider::new(&mut options.bounces, 1..=16));
        ui.end_row();
    });
    widgets::check(ui, &mut options.denoise, "Remove noise", true)
        .on_hover_text("A filter guided by the surfaces' colors, normals and depth");
}

fn image_section(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Image");
    // Twice the 3D view's size until the Export Image window sets another.
    let sized = state.export_size_known();
    let export = state.export;
    if sized {
        note(ui, format!("{} × {}, {}", export.width, export.height, export.format.name()));
    }
    if ui.small_button("Size and file...").clicked() {
        state.open_export();
    }
    ui.horizontal(|ui| {
        ui.label("Samples");
        widgets::number_field(
            ui,
            &mut state.render.samples,
            1..=RenderOptions::MAX_SAMPLES,
            16.0,
            0,
            64.0,
        );
        ui.label("per pixel");
    });
    ui.add_space(6.0);
    let busy = state.export_progress.is_some();
    if ui.add_enabled(!busy && sized, egui::Button::new("Render image...")).clicked() {
        state.actions.push(Action::StartRender);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_settings_survive_a_project_file() {
        let mut options = RenderOptions {
            bounces: 9,
            denoise: false,
            depth_of_field: true,
            aperture: 0.3,
            focus: Some(25.0),
            samples: 1024,
            ..RenderOptions::default()
        };
        options.lighting.environment = Environment::Sky;
        options.lighting.rotation = 40.0;
        options.materials.set(ObjectKind::Bonds, Material::new(Finish::Metal, 0.2));
        options.materials.elements.push(("O".into(), Material::new(Finish::Glass, 0.0)));
        let saved = options.to_json();
        let mut opened = RenderOptions::default();
        let mut notes = Vec::new();
        opened.apply_json(&saved, &mut notes);
        assert_eq!(opened, options);
        assert!(notes.is_empty());
        // A missing file falls back to the studio with a note.
        let mut broken = saved.clone();
        broken["environment"] = json!({ "image": "no/such/file.hdr" });
        let mut opened = RenderOptions::default();
        opened.apply_json(&broken, &mut notes);
        assert_eq!(opened.lighting.environment, Environment::Studio);
        assert_eq!(notes.len(), 1);
    }

    #[test]
    fn depth_of_field_needs_its_box_ticked() {
        let mut options = RenderOptions { aperture: 0.4, ..RenderOptions::default() };
        assert_eq!(options.trace_settings(1.0).aperture, 0.0);
        options.depth_of_field = true;
        assert_eq!(options.trace_settings(1.2).aperture, 0.4);
        assert_eq!(options.trace_settings(1.2).exposure, 1.2);
    }
}
