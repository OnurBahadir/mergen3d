//! The playback strip under the 3D view, shown while a trajectory is open
//! or a camera animation is started (transport buttons, the frame slider
//! with the camera keys on it, time, speed and repeat, and the options in
//! a pop-up), and the dialog asking for the elements of LAMMPS atom types.

use std::path::PathBuf;

use egui::{
    Align, Align2, Layout, Popup, PopupCloseBehavior, Rect, RectAlign, RichText, Sense, Stroke, Ui,
    UiBuilder, pos2, vec2,
};
use mergen3d_core::Element;

use super::commands::{Cmd, tip};
use super::icons::{self, Icon};
use super::theme::{
    ACCENT, CHROME, HOVER, LINE, LINE_STRONG, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono,
};
use super::widgets::{self, Segment};
use super::{Action, UiState};
use crate::animation::{CameraTrack, LENGTH_RANGE};
use crate::playback::{
    FPS_RANGE, FrameKey, MAX_BETWEEN, MAX_TRAIL_LENGTH, MAX_TRAILS, PlaybackSettings, Repeat,
};

/// Height of the strip, in points.
pub const STRIP_HEIGHT: f32 = 34.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackAction {
    /// Play or pause.
    Toggle,
    /// Pause and move this many frames.
    Step(i64),
    /// Show this frame (from 0).
    Seek(usize),
}

/// What the strip shows. The application fills it every frame and takes
/// `settings` back when the strip changed them.
#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub frames: usize,
    /// More frames are being looked for.
    pub indexing: bool,
    pub shown: FrameKey,
    /// The run's step at the frame shown, if the file says.
    pub file_step: Option<i64>,
    /// The energy of the frame shown in eV, if the file says.
    pub energy: Option<f64>,
    pub time_fs: Option<f64>,
    pub playing: bool,
    pub settings: PlaybackSettings,
    pub shown_fps: Option<f64>,
    /// Time the last frames took to prepare.
    pub prepare_ms: f64,
    /// Why frames stopped: a frame that could not be read.
    pub note: Option<String>,
    /// More atoms are selected than trails are drawn for.
    pub trails_capped: bool,
    /// A camera animation without a trajectory: only the camera moves.
    pub camera_only: bool,
    /// A camera animation's frames, as the strip edits them.
    pub length: usize,
    /// A vibrational mode's phase angle at the place shown, in degrees.
    pub phase: Option<f64>,
}

impl Timeline {
    /// The place shown, in frames from 0 (fractional between frames).
    pub fn place(&self) -> f64 {
        self.shown.frame as f64 + f64::from(self.shown.step) / f64::from(self.settings.between + 1)
    }
}

/// A place as the strip numbers frames, from 1: `12`, or `12.33` between.
pub fn place_text(at: f64) -> String {
    let frame = at + 1.0;
    if (frame - frame.round()).abs() < 1e-6 {
        format!("{}", frame.round() as i64)
    } else {
        format!("{frame:.2}")
    }
}

/// Width of the time and step readout: `12345.67 ps · step 12345678`.
const TIME_WIDTH: f32 = 176.0;
/// Room for `E -12345.678 eV`.
const ENERGY_WIDTH: f32 = 112.0;

/// The strip in `rect`.
pub fn strip(ui: &mut Ui, rect: Rect, state: &mut UiState) {
    let Some(timeline) = state.timeline.as_mut() else { return };
    let track = &mut state.camera_track;
    let keymap = &state.keymap;
    let mut add_key = false;
    let mut open_video = false;
    let mut close = false;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, CHROME);
    painter.hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, LINE));
    let mut actions = Vec::new();
    let builder = UiBuilder::new()
        .max_rect(rect.shrink2(vec2(8.0, 0.0)))
        .layout(Layout::left_to_right(Align::Center));
    ui.scope_builder(builder, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let last = timeline.frames.saturating_sub(1);
        let enabled = timeline.frames > 1;
        let first = tip(keymap, Cmd::FirstFrame, "First frame");
        let previous = tip(keymap, Cmd::Step(-1), "Previous frame");
        let transport = [
            (Icon::First, first, PlaybackAction::Seek(0)),
            (Icon::StepBack, previous, PlaybackAction::Step(-1)),
        ];
        for (icon, tip, action) in transport {
            if icons::button(ui, icon, 24.0, false, enabled).on_hover_text(tip).clicked() {
                actions.push(action);
            }
        }
        let (icon, name) =
            if timeline.playing { (Icon::Pause, "Pause") } else { (Icon::Play, "Play") };
        let play_tip = tip(keymap, Cmd::Play, name);
        let response = icons::button(ui, icon, 26.0, timeline.playing, enabled);
        if response.on_hover_text(play_tip).clicked() {
            actions.push(PlaybackAction::Toggle);
        }
        let next = tip(keymap, Cmd::Step(1), "Next frame");
        let last_tip = tip(keymap, Cmd::LastFrame, "Last frame");
        let transport = [
            (Icon::StepForward, next, PlaybackAction::Step(1)),
            (Icon::Last, last_tip, PlaybackAction::Seek(last)),
        ];
        for (icon, tip, action) in transport {
            if icons::button(ui, icon, 24.0, false, enabled).on_hover_text(tip).clicked() {
                actions.push(action);
            }
        }
        ui.add_space(10.0);
        let count = if timeline.indexing {
            format!("{}…", timeline.frames)
        } else {
            timeline.frames.to_string()
        };
        let frame = format!("{:>width$} / {count}", timeline.shown.frame + 1, width = count.len());
        ui.label(RichText::new(frame).font(mono(11.5)).color(TEXT_STRONG)).on_hover_text(
            if timeline.camera_only {
                "Frame shown and frames of the camera animation"
            } else if timeline.indexing {
                "Frame shown and frames found so far (the file is still being read)"
            } else {
                "Frame shown and frames in the file"
            },
        );
        ui.add_space(10.0);
        // The slider takes what the controls on its right leave: their
        // width as measured last time (it does not change, so nothing
        // moves under the pointer).
        let right_id = egui::Id::unique("playback_strip_right");
        let right = ui.data(|d| d.get_temp::<f32>(right_id)).unwrap_or(460.0);
        let width = (ui.available_width() - right).max(80.0);
        if let Some(frame) = slider(ui, timeline, track, width) {
            actions.push(PlaybackAction::Seek(frame));
        }
        let start = ui.min_rect().right();
        ui.add_space(6.0);
        let keep =
            format!("Keep this view as a camera key at frame {}", place_text(timeline.place()));
        let tip = format!(
            "{}\n\
             Between keys the camera moves smoothly; drag a key on the slider to move it, \
             right-click it to delete it",
            tip(keymap, Cmd::CameraKey, &keep)
        );
        if text_button(ui, "◆ Key").on_hover_text(tip).clicked() {
            add_key = true;
        }
        ui.add_space(6.0);
        // The time and step in a slot of their own width.
        let (slot, _) = ui.allocate_exact_size(vec2(TIME_WIDTH, 24.0), Sense::hover());
        ui.painter_at(slot).text(
            slot.left_center(),
            Align2::LEFT_CENTER,
            time_text(timeline),
            mono(11.0),
            TEXT_MUTED,
        );
        // The frame's energy in a slot of its own, when the file gives it.
        if let Some(energy) = timeline.energy {
            let (slot, response) = ui.allocate_exact_size(vec2(ENERGY_WIDTH, 24.0), Sense::hover());
            ui.painter_at(slot).text(
                slot.left_center(),
                Align2::LEFT_CENTER,
                energy_text(energy),
                mono(11.0),
                TEXT_MUTED,
            );
            response.on_hover_text(format!("Energy of the frame shown: {energy} eV"));
        }
        widgets::number_field(ui, &mut timeline.settings.fps, FPS_RANGE, 0.1, 1, 44.0)
            .on_hover_text("Frames (or steps between frames) shown per second");
        ui.label(caps("fps", 9.5, TEXT_MUTED));
        ui.add_space(8.0);
        let segments = Repeat::ALL.map(|r| Segment::new(repeat_label(r)));
        let selected = Repeat::ALL.iter().position(|r| *r == timeline.settings.repeat);
        for (i, response) in
            widgets::segmented(ui, "playback_repeat", &segments, selected, 0.0).iter().enumerate()
        {
            let response = response.clone().on_hover_text(repeat_tip(Repeat::ALL[i]));
            if response.clicked() {
                timeline.settings.repeat = Repeat::ALL[i];
            }
        }
        ui.add_space(6.0);
        let options = text_button(ui, "Options ▴");
        Popup::from_toggle_button_response(&options)
            .align(RectAlign::TOP_END)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| options_popup(ui, timeline, track));
        ui.add_space(4.0);
        if text_button(ui, "Video…").on_hover_text("Export the timeline as a video").clicked() {
            open_video = true;
        }
        if timeline.camera_only {
            ui.add_space(4.0);
            let (slot, _) = ui.allocate_exact_size(vec2(22.0, 24.0), Sense::hover());
            let icon = Rect::from_center_size(slot.center(), vec2(10.0, 10.0));
            let id = egui::Id::unique("camera_animation_close");
            if super::close::button(ui, icon, id)
                .on_hover_text("Close the camera animation; its keys are kept")
                .clicked()
            {
                close = true;
            }
        }
        let used = ui.min_rect().right() - start;
        if (used - right).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(right_id, used));
            ui.ctx().request_repaint();
        }
    });
    for action in actions {
        state.actions.push(Action::Playback(action));
    }
    if add_key {
        state.add_camera_key();
    }
    if open_video {
        state.open_video();
    }
    if close {
        state.camera_clock = None;
    }
}

/// The playback options: unwrapping, kept bonds, trails, steps between
/// frames and the time step.
fn options_popup(ui: &mut Ui, timeline: &mut Timeline, track: &mut CameraTrack) {
    ui.set_min_width(300.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    if timeline.camera_only {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Length").color(TEXT));
            widgets::number_field(ui, &mut timeline.length, LENGTH_RANGE, 1.0, 0, 64.0)
                .on_hover_text("Frames of the camera animation");
            let seconds = timeline.length as f32 / timeline.settings.fps.max(0.01);
            ui.label(RichText::new(format!("frames ({seconds:.1} s)")).color(TEXT_MUTED));
        });
        ui.separator();
        camera_options(ui, track);
        return;
    }
    trajectory_options(ui, timeline);
    ui.separator();
    camera_options(ui, track);
}

/// Following the keys, the turntable and clearing the keys.
fn camera_options(ui: &mut Ui, track: &mut CameraTrack) {
    ui.label(caps("Camera", 9.5, TEXT_MUTED));
    widgets::check(ui, &mut track.follow, "Camera follows the keys", true).on_hover_text(
        "Showing a frame puts the camera where the keys and the turntable say; \
         turn it off to look around while playing",
    );
    ui.horizontal(|ui| {
        let mut on = track.turntable != 0.0;
        if widgets::check(ui, &mut on, "Turntable", true)
            .on_hover_text(
                "Turns the view around the vertical over the whole timeline, so a loop closes",
            )
            .changed()
        {
            track.turntable = if on { 360.0 } else { 0.0 };
        }
        if on {
            widgets::number_field(ui, &mut track.turntable, -3600.0..=3600.0, 1.0, 0, 56.0)
                .on_hover_text("Degrees over the whole timeline; negative turns the other way");
            ui.label(RichText::new("°").color(TEXT_MUTED));
        }
    });
    ui.horizontal(|ui| {
        let count = track.keys.len();
        let text = match count {
            0 => "No camera keys: ◆ Key keeps the view".to_owned(),
            1 => "1 camera key".to_owned(),
            n => format!("{n} camera keys"),
        };
        ui.label(RichText::new(text).font(mono(10.5)).color(TEXT_MUTED));
        if count > 0 && text_button(ui, "Clear").on_hover_text("Delete every camera key").clicked()
        {
            track.keys.clear();
        }
    });
}

/// Unwrapping, kept bonds, trails, steps between frames and the time step.
fn trajectory_options(ui: &mut Ui, timeline: &mut Timeline) {
    let settings = &mut timeline.settings;
    widgets::check(ui, &mut settings.unwrap, "Unwrap: atoms leave the cell", true).on_hover_text(
        "Atoms follow continuous paths instead of folding back into the cell. \
         From the file's image flags where it has them; otherwise counted frame by frame.",
    );
    widgets::check(ui, &mut settings.keep_bonds, "Keep bonds: only move the atoms", true)
        .on_hover_text(
            "The first frame's bonds and drawing stay, and later frames only move the atoms: \
             much faster for large solids. Off, bonds are found for every frame.",
        );
    ui.horizontal(|ui| {
        widgets::check(ui, &mut settings.trails, "Trails of selected atoms", true).on_hover_text(
            format!(
                "Lines where the selected atoms were in the last frames, fading into the past \
                 (up to {MAX_TRAILS} atoms)"
            ),
        );
        widgets::count_field(ui, &mut settings.trail_length, 1..=MAX_TRAIL_LENGTH, 48.0)
            .on_hover_text("Frames back");
    });
    if timeline.trails_capped && settings.trails {
        ui.label(
            RichText::new(format!("Trails are drawn for the first {MAX_TRAILS} atoms selected."))
                .font(mono(10.5))
                .color(WARN),
        );
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Steps between frames").color(TEXT));
        widgets::count_field(ui, &mut settings.between, 0..=MAX_BETWEEN, 40.0).on_hover_text(
            "Positions drawn between neighbouring frames, by the shortest displacement; \
             smooths slow playback",
        );
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Δt").color(TEXT));
        widgets::number_field(ui, &mut settings.dt_fs, 0.0..=1.0e6, 0.05, 3, 72.0).on_hover_text(
            "Femtoseconds per step of the run (LAMMPS timestep, XDATCAR configuration, \
             ASE MD step), or per frame when the file numbers none; 0 shows no time. \
             An ASE trajectory of molecular dynamics fills in its own time step",
        );
        ui.label(RichText::new("fs per step").color(TEXT_MUTED));
    });
    ui.separator();
    let mut readout = format!("Frames prepared in {:.0} ms", timeline.prepare_ms);
    if let Some(fps) = timeline.shown_fps.filter(|_| timeline.playing) {
        readout.push_str(&format!(" · showing {fps:.1} per second"));
    }
    ui.label(RichText::new(readout).font(mono(10.5)).color(TEXT_MUTED));
    if let Some(note) = &timeline.note {
        ui.label(RichText::new(note).font(mono(10.5)).color(WARN));
    }
}

/// The frame slider with the camera keys on it; returns the frame clicked
/// or dragged to. Keys are clicked (go there), dragged (move) or
/// right-clicked (delete).
fn slider(ui: &mut Ui, timeline: &Timeline, track: &mut CameraTrack, width: f32) -> Option<usize> {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    let last = timeline.frames.saturating_sub(1);
    let (left, right) = (rect.left() + 6.0, rect.right() - 6.0);
    let x_of = |frame: f64| left + (right - left) * (frame / last.max(1) as f64) as f32;
    let position = timeline.shown.frame as f64
        + f64::from(timeline.shown.step) / f64::from(timeline.settings.between + 1);
    let x = x_of(position.min(last as f64));
    let y = rect.center().y;
    let painter = ui.painter().clone();
    painter.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(2.0, LINE_STRONG));
    painter.line_segment([pos2(left, y), pos2(x, y)], Stroke::new(2.0, ACCENT));
    let active = response.hovered() || response.dragged();
    let handle = Rect::from_center_size(pos2(x, y), vec2(4.0, 14.0));
    painter.rect_filled(handle, 1.0, if active { TEXT_STRONG } else { ACCENT });
    let pointed = |p: egui::Pos2| {
        let t = ((p.x - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
        (t * last as f32).round() as usize
    };
    // Camera keys, over the slider so they take the pointer first.
    let mut seek = None;
    let mut moved = None;
    let mut deleted = None;
    for (i, key) in track.keys.iter().enumerate() {
        let id = egui::Id::unique(("camera_key", i));
        let kx = x_of(key.at.min(last as f64));
        let hit = Rect::from_center_size(pos2(kx, y), vec2(12.0, 16.0));
        let key_response = ui.interact(hit, id, Sense::click_and_drag());
        let dragging = key_response.dragged();
        let shown_x = match key_response.interact_pointer_pos().filter(|_| dragging) {
            Some(p) => x_of(pointed(p) as f64),
            None => kx,
        };
        let hot = key_response.hovered() || dragging;
        let r = if hot { 6.0 } else { 5.0 };
        let diamond = vec![
            pos2(shown_x, y - r),
            pos2(shown_x + r, y),
            pos2(shown_x, y + r),
            pos2(shown_x - r, y),
        ];
        painter.add(egui::Shape::convex_polygon(
            diamond,
            if hot { TEXT_STRONG } else { WARN },
            Stroke::new(1.0, CHROME),
        ));
        let key_response = key_response.on_hover_text(format!(
            "Camera key at frame {}: click to go there, drag to move, right-click to delete",
            place_text(key.at)
        ));
        if key_response.drag_stopped()
            && let Some(p) = key_response.interact_pointer_pos()
        {
            moved = Some((i, pointed(p) as f64));
        } else if key_response.clicked() {
            seek = Some(key.at.round() as usize);
        } else if key_response.secondary_clicked() {
            deleted = Some(i);
        }
    }
    if let Some((i, to)) = moved {
        track.move_key(i, to);
    } else if let Some(i) = deleted {
        track.remove_key(i);
    }
    if seek.is_some() {
        return seek;
    }
    if let Some(p) = response.hover_pos()
        && !response.dragged()
    {
        response.clone().on_hover_text_at_pointer(format!("Frame {}", pointed(p) + 1));
    }
    if (response.dragged() || response.clicked()) && timeline.frames > 1 {
        let frame = pointed(response.interact_pointer_pos()?);
        return (frame != timeline.shown.frame || response.clicked()).then_some(frame);
    }
    None
}

/// `12.5 ps · step 12500`.
fn time_text(timeline: &Timeline) -> String {
    if timeline.camera_only {
        let seconds = timeline.shown.frame as f32 / timeline.settings.fps.max(0.01);
        return format!("{seconds:.2} s");
    }
    let mut parts = Vec::new();
    if let Some(phase) = timeline.phase {
        parts.push(format!("phase {phase:.0}°"));
    }
    if let Some(fs) = timeline.time_fs {
        parts.push(fs_text(fs));
    }
    if let Some(step) = timeline.file_step {
        parts.push(format!("step {step}"));
    }
    parts.join(" · ")
}

/// A frame's energy: `E -705.926 eV`.
pub fn energy_text(ev: f64) -> String {
    format!("E {ev:.3} eV")
}

/// A run's time: femtoseconds, or picoseconds past 10 ps.
pub fn fs_text(fs: f64) -> String {
    if fs.abs() >= 10_000.0 { format!("{:.2} ps", fs / 1000.0) } else { format!("{fs:.1} fs") }
}

fn repeat_label(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Loop => "LOOP",
        Repeat::Once => "ONCE",
        Repeat::Bounce => "BOUNCE",
    }
}

fn repeat_tip(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Loop => "After the last frame, start again from the first",
        Repeat::Once => "Stop at the last frame",
        Repeat::Bounce => "Play back and forth",
    }
}

/// A small caps text button.
fn text_button(ui: &mut Ui, label: &str) -> egui::Response {
    let text = egui::WidgetText::from(caps(label, 10.0, TEXT)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let size = vec2(text.size().x + 16.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, 2.0, HOVER);
    }
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, LINE_STRONG), egui::StrokeKind::Inside);
    let color = if response.hovered() { TEXT_STRONG } else { TEXT };
    painter.galley_with_override_text_color(rect.center() - text.size() / 2.0, text, color);
    response
}

/// Elements asked for the atom types of a LAMMPS file that names none.
#[derive(Clone, Debug)]
pub struct LammpsTypesDialog {
    pub path: PathBuf,
    /// The types the file uses.
    pub types: Vec<u32>,
    /// Element symbols typed for types 1, 2, …
    pub entries: Vec<String>,
}

impl LammpsTypesDialog {
    pub fn new(path: PathBuf, types: Vec<u32>, guesses: &[Option<Element>]) -> Self {
        let highest = types.iter().copied().max().unwrap_or(0) as usize;
        let entries = (0..highest)
            .map(|i| {
                guesses.get(i).copied().flatten().map_or_else(String::new, |e| e.symbol().into())
            })
            .collect();
        Self { path, types, entries }
    }

    /// The elements of types 1, 2, …, if every type used has one. Types
    /// the file does not use are not drawn; they take the first element.
    pub fn elements(&self) -> Option<Vec<Element>> {
        let parsed: Vec<Option<Element>> =
            self.entries.iter().map(|e| Element::from_symbol(e.trim())).collect();
        if self.types.iter().any(|&t| parsed.get(t as usize - 1).copied().flatten().is_none()) {
            return None;
        }
        let filler = parsed.iter().flatten().copied().next()?;
        Some(parsed.into_iter().map(|e| e.unwrap_or(filler)).collect())
    }
}

/// The LAMMPS atom types dialog, while one is open.
pub fn lammps_types_window(ctx: &egui::Context, state: &mut UiState) {
    let Some(dialog) = state.lammps_types.as_mut() else { return };
    let mut open = true;
    let mut done = None;
    let name = dialog
        .path
        .file_name()
        .map_or_else(|| dialog.path.display().to_string(), |n| n.to_string_lossy().into_owned());
    egui::Window::new("LAMMPS atom types")
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(format!("{name} does not say which element each atom type is."));
            ui.label(
                RichText::new("Type an element symbol for each (on the command line: --lammps-types 1=Ti,2=O).")
                    .color(TEXT_MUTED),
            );
            ui.add_space(6.0);
            egui::Grid::new("lammps_types").num_columns(2).spacing(vec2(12.0, 4.0)).show(ui, |ui| {
                for &t in &dialog.types {
                    let Some(entry) = dialog.entries.get_mut(t as usize - 1) else { continue };
                    ui.label(RichText::new(format!("Type {t}")).font(mono(11.5)));
                    let valid = Element::from_symbol(entry.trim()).is_some();
                    let edit = egui::TextEdit::singleline(entry).desired_width(60.0).font(mono(11.5));
                    let response = ui.add(edit);
                    if !valid && !entry.is_empty() {
                        response.on_hover_text("Not an element symbol");
                    }
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            let elements = dialog.elements();
            ui.horizontal(|ui| {
                if widgets::outline_button(ui, "Open", elements.is_some(), 80.0).clicked() {
                    done = elements.map(|e| (dialog.path.clone(), e));
                }
            });
        });
    if let Some((path, elements)) = done {
        state.actions.push(Action::OpenWithTypes(path, elements));
        state.lammps_types = None;
    } else if !open {
        state.lammps_types = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_entries_start_from_the_guesses() {
        let ti = Element::from_symbol("Ti");
        let dialog = LammpsTypesDialog::new("dump.atom".into(), vec![1, 3], &[ti, None, None]);
        assert_eq!(dialog.entries, ["Ti", "", ""]);
        assert!(dialog.elements().is_none(), "type 3 has no element yet");
        let mut dialog = dialog;
        dialog.entries[2] = " o ".into();
        let elements = dialog.elements().unwrap();
        let symbols: Vec<&str> = elements.iter().map(|e| e.symbol()).collect();
        assert_eq!(symbols, ["Ti", "Ti", "O"], "the unused type 2 takes the first");
    }

    #[test]
    fn time_reads_in_fs_or_ps() {
        let mut timeline = Timeline { time_fs: Some(12.5), ..Timeline::default() };
        assert_eq!(time_text(&timeline), "12.5 fs");
        timeline.time_fs = Some(25_000.0);
        timeline.file_step = Some(25_000);
        assert_eq!(time_text(&timeline), "25.00 ps · step 25000");
        assert_eq!(energy_text(-705.925_920_286_434_8), "E -705.926 eV");
    }
}
