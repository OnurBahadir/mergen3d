//! Edit mode's Adsorb tool: the adsorption sites of a slab's top face
//! marked over the 3D view (a shape per kind, a colour per class). A click
//! on a mark puts the chosen molecule there, selected, for the gizmo or
//! G and R to adjust.

use egui::{
    Align2, Color32, ComboBox, Painter, Pos2, Rect, RichText, ScrollArea, Shape, Stroke,
    StrokeKind, Ui, pos2, vec2,
};
use glam::DVec3;
use mergen3d_core::Element;
use mergen3d_core::adsorption::{ADSORBATES, SiteKind, SiteOptions};

use super::edit::Projector;
use super::theme::{ACCENT, CHROME, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono};
use super::widgets;

/// How near (points) the pointer must come to a mark to pick its site.
const PICK: f32 = 9.0;

/// Colours of the site classes, in turn.
const CLASS_COLORS: [Color32; 8] = [
    Color32::from_rgb(63, 208, 201),
    Color32::from_rgb(255, 159, 69),
    Color32::from_rgb(180, 140, 255),
    Color32::from_rgb(139, 209, 124),
    Color32::from_rgb(240, 119, 107),
    Color32::from_rgb(111, 168, 255),
    Color32::from_rgb(240, 214, 92),
    Color32::from_rgb(232, 130, 200),
];

/// The molecule the tool puts down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Molecule {
    /// One of [`ADSORBATES`].
    Ready(usize),
    /// The structure of another tab (its document).
    Tab(usize),
}

/// A site as marked: where, what kind, which class.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SiteMark {
    pub position: DVec3,
    pub kind: SiteKind,
    pub class: usize,
}

/// A class of equivalent sites, for the legend.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassRow {
    pub kind: SiteKind,
    pub label: String,
    pub count: usize,
}

/// The Adsorb tool's settings and the sites the app found.
#[derive(Clone, Debug)]
pub struct AdsorbUi {
    pub molecule: Molecule,
    /// The atom a tab's molecule binds through.
    pub binding: usize,
    /// Raise the binding atom by the covalent radii; else by `height`.
    pub auto_height: bool,
    pub height: f64,
    /// Degrees about the normal.
    pub turn: f64,
    /// Surface atoms lie within this depth (Å) of the top.
    pub depth: f64,
    pub sites: Vec<SiteMark>,
    pub classes: Vec<ClassRow>,
    /// Why there are no sites.
    pub error: Option<String>,
    /// Small structures of other tabs: document, name, element of each atom.
    pub molecules: Vec<(usize, String, Vec<Element>)>,
    pub hovered: Option<usize>,
}

impl Default for AdsorbUi {
    fn default() -> Self {
        let co = ADSORBATES.iter().position(|&n| n == "CO").unwrap_or(0);
        Self {
            molecule: Molecule::Ready(co),
            binding: 0,
            auto_height: true,
            height: 2.0,
            turn: 0.0,
            depth: SiteOptions::default().depth,
            sites: Vec::new(),
            classes: Vec::new(),
            error: None,
            molecules: Vec::new(),
            hovered: None,
        }
    }
}

impl AdsorbUi {
    /// The site whose mark is nearest `pointer`, if near enough.
    pub fn site_at(&self, projector: &Projector, pointer: Pos2) -> Option<usize> {
        self.sites
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((i, projector.point(s.position)?.distance(pointer))))
            .filter(|&(_, d)| d <= PICK)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The molecule's name as listed.
    fn molecule_name(&self) -> String {
        match self.molecule {
            Molecule::Ready(i) => ADSORBATES.get(i).copied().unwrap_or("").to_owned(),
            Molecule::Tab(d) => self
                .molecules
                .iter()
                .find(|m| m.0 == d)
                .map_or_else(|| "(tab closed)".to_owned(), |m| format!("{} (tab)", m.1)),
        }
    }

    /// The panel's height for what it shows.
    pub fn panel_height(&self) -> f32 {
        let binding = if matches!(self.molecule, Molecule::Tab(_)) { 26.0 } else { 0.0 };
        let legend = if self.classes.is_empty() { 20.0 } else { 100.0 };
        122.0 + binding + legend
    }
}

fn class_color(class: usize) -> Color32 {
    CLASS_COLORS[class % CLASS_COLORS.len()]
}

/// A kind's mark: a circle over an atom, a bar over a bond, a triangle
/// (pointing up for fcc, down for hcp) or a square over a hollow.
fn paint_mark(painter: &Painter, at: Pos2, kind: SiteKind, size: f32, color: Color32) {
    let halo = Stroke::new(3.0, Color32::from_black_alpha(170));
    let stroke = Stroke::new(1.5, color);
    let fill = color.gamma_multiply(0.35);
    match kind {
        SiteKind::Top => {
            painter.circle(at, size, fill, halo);
            painter.circle(at, size, fill, stroke);
        }
        SiteKind::Bridge => {
            let rect = Rect::from_center_size(at, vec2(size * 2.2, size * 0.9));
            painter.rect(rect, 1.0, fill, halo, StrokeKind::Middle);
            painter.rect(rect, 1.0, fill, stroke, StrokeKind::Middle);
        }
        SiteKind::Fcc | SiteKind::Hcp => {
            let flip = if kind == SiteKind::Fcc { 1.0 } else { -1.0 };
            let r = size * 1.25;
            let corners: Vec<Pos2> = (0..3)
                .map(|k| {
                    let a = std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / 3.0;
                    pos2(at.x + r * a.cos(), at.y - flip * r * a.sin())
                })
                .collect();
            painter.add(Shape::closed_line(corners.clone(), halo));
            painter.add(Shape::convex_polygon(corners, fill, stroke));
        }
        SiteKind::Hollow => {
            let rect = Rect::from_center_size(at, vec2(size * 1.8, size * 1.8));
            painter.rect(rect, 0.0, fill, halo, StrokeKind::Middle);
            painter.rect(rect, 0.0, fill, stroke, StrokeKind::Middle);
        }
    }
}

/// Marks every site over the 3D view; the one under the pointer is larger,
/// with its class named beside it.
pub fn draw(painter: &Painter, projector: &Projector, a: &AdsorbUi) {
    let clip = painter.clip_rect();
    for (i, site) in a.sites.iter().enumerate() {
        let Some(at) = projector.point(site.position) else { continue };
        if !clip.contains(at) || a.hovered == Some(i) {
            continue;
        }
        paint_mark(painter, at, site.kind, 4.5, class_color(site.class));
    }
    let Some(site) = a.hovered.and_then(|i| a.sites.get(i)) else { return };
    let Some(at) = projector.point(site.position) else { return };
    let color = class_color(site.class);
    paint_mark(painter, at, site.kind, 7.0, color);
    let Some(class) = a.classes.get(site.class) else { return };
    let text =
        format!("{} ×{} · click to put {} here", class.label, class.count, a.molecule_name());
    let galley = painter.layout_no_wrap(text, mono(10.5), TEXT_STRONG);
    let rect = Rect::from_min_size(at + vec2(14.0, -10.0), galley.size() + vec2(12.0, 6.0));
    painter.rect_filled(rect, 0.0, CHROME.gamma_multiply(0.92));
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), StrokeKind::Inside);
    painter.galley(rect.min + vec2(6.0, 3.0), galley, TEXT_STRONG);
}

/// The Adsorb tool's settings, in edit mode's panel.
pub fn panel_contents(ui: &mut Ui, a: &mut AdsorbUi) {
    let sites = match a.sites.len() {
        0 => "NO SITES".to_owned(),
        1 => "1 SITE".to_owned(),
        n => format!("{n} SITES · {} KINDS", a.classes.len()),
    };
    ui.horizontal(|ui| {
        ui.label(caps("Adsorb", 10.0, ACCENT));
        ui.label(caps(&sites, 10.0, TEXT_MUTED));
    });
    let label = |ui: &mut Ui, text: &str| {
        ui.add_sized([52.0, 22.0], egui::Label::new(caps(text, 9.5, TEXT_MUTED)));
    };
    ui.horizontal(|ui| {
        label(ui, "Molecule");
        let mut chosen = a.molecule;
        ComboBox::from_id_salt("adsorb_molecule")
            .width(150.0)
            .selected_text(RichText::new(a.molecule_name()).font(mono(11.5)))
            .height(320.0)
            .show_ui(ui, |ui| {
                for (i, name) in ADSORBATES.iter().enumerate() {
                    let text = RichText::new(*name).font(mono(11.5));
                    ui.selectable_value(&mut chosen, Molecule::Ready(i), text);
                }
                if !a.molecules.is_empty() {
                    ui.separator();
                    for (document, name, atoms) in &a.molecules {
                        let text = format!("{name}  ({} atoms)", atoms.len());
                        ui.selectable_value(&mut chosen, Molecule::Tab(*document), text);
                    }
                }
            })
            .response
            .on_hover_text("A ready molecule, or a small structure open in another tab");
        if chosen != a.molecule {
            a.molecule = chosen;
            a.binding = 0;
        }
    });
    if let Molecule::Tab(document) = a.molecule {
        let atoms = a.molecules.iter().find(|m| m.0 == document).map(|m| m.2.clone());
        ui.horizontal(|ui| {
            label(ui, "Binds by");
            let Some(atoms) = atoms else { return };
            a.binding = a.binding.min(atoms.len().saturating_sub(1));
            let name = |i: usize| {
                atoms.get(i).map_or(String::new(), |e| format!("{} {}", i + 1, e.symbol()))
            };
            ComboBox::from_id_salt("adsorb_binding")
                .width(80.0)
                .selected_text(name(a.binding))
                .show_ui(ui, |ui| {
                    for i in 0..atoms.len() {
                        ui.selectable_value(&mut a.binding, i, name(i));
                    }
                })
                .response
                .on_hover_text("The atom that sits on the site; the rest stands above it");
        });
    }
    ui.horizontal(|ui| {
        label(ui, "Height");
        widgets::check(ui, &mut a.auto_height, "auto", true)
            .on_hover_text("As far up as the covalent radii of the bonds to the site's atoms");
        ui.add_enabled_ui(!a.auto_height, |ui| {
            widgets::number_field(ui, &mut a.height, 0.3..=10.0, 0.01, 2, 52.0)
                .on_hover_text("Height of the binding atom above the site (Å)");
        });
        ui.add_space(6.0);
        ui.label(caps("Turn", 9.5, TEXT_MUTED));
        widgets::number_field(ui, &mut a.turn, -360.0..=360.0, 1.0, 0, 46.0)
            .on_hover_text("Degrees about the surface normal");
    });
    ui.horizontal(|ui| {
        label(ui, "Depth");
        widgets::number_field(ui, &mut a.depth, 0.1..=5.0, 0.05, 2, 52.0)
            .on_hover_text("Surface atoms lie within this depth of the top atom (Å)");
        ui.label(RichText::new("Å of surface").font(mono(10.5)).color(TEXT_MUTED));
    });
    if let Some(error) = &a.error {
        ui.label(RichText::new(error).font(mono(10.5)).color(WARN));
        return;
    }
    ScrollArea::vertical().id_salt("adsorb_classes").max_height(92.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        for (i, class) in a.classes.iter().enumerate() {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(18.0, 16.0), egui::Sense::hover());
                paint_mark(ui.painter(), rect.center(), class.kind, 4.0, class_color(i));
                let text = format!("{}  ×{}", class.label, class.count);
                ui.label(RichText::new(text).font(mono(10.5)).color(TEXT));
            });
        }
    });
}

/// A caption under the badge while the tool finds no sites.
pub fn hint(painter: &Painter, top: Pos2, a: &AdsorbUi) {
    if let Some(error) = &a.error {
        let text = format!("No sites: {error}");
        painter.text(top, Align2::CENTER_TOP, text, mono(10.0), WARN);
    }
}
