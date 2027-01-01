//! The Preferences window: what the program remembers, the look new
//! structures start with, and the shortcut editor.

use std::path::PathBuf;

use egui::{Frame, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use mergen3d_core::ColorScheme;
use mergen3d_render::{Lighting, Projection, Stylize};

use super::close::ShowWindow;
use super::commands::{COMMANDS, Cmd};
use super::shortcuts::{Shortcut, defaults};
use super::theme::{ACCENT, LINE_SOFT, RAISED, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono};
use super::widgets::{self, Segment};
use super::windows::{heading, note, place};
use super::{Look, UiState};
use crate::palette::Palette;
use crate::scene::AtomStyle;
use crate::settings::SCALES;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    NewStructures,
    Shortcuts,
}

impl Page {
    const ALL: [Page; 3] = [Page::General, Page::NewStructures, Page::Shortcuts];
}

/// The command the next key pressed is for, and which of its keys it
/// replaces; none is added to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recording {
    pub command: Cmd,
    pub replaces: Option<usize>,
}

/// Keys a command is to get that other commands have: asked first.
#[derive(Clone, Debug, PartialEq)]
struct Question {
    command: Cmd,
    keys: Vec<Shortcut>,
    taken: Vec<(Shortcut, Cmd)>,
}

#[derive(Debug, Default)]
pub struct Preferences {
    pub open: bool,
    pub page: Page,
    pub recording: Option<Recording>,
    /// What happened to the last key pressed, if it was not taken.
    pub note: String,
    /// The settings file, and what went wrong with it.
    pub file: Option<PathBuf>,
    pub problem: Option<String>,
    question: Option<Question>,
    filter: String,
}

/// A command's name where it stands alone.
fn title(command: Cmd) -> &'static str {
    command.info().label.trim_end_matches("...")
}

/// Gives the command being recorded the key pressed; if other commands have
/// it, asks first.
pub fn take_key(state: &mut UiState, recorded: Recording, key: Shortcut) {
    let mut keys = state.keymap.of(recorded.command).to_vec();
    if keys.contains(&key) {
        return;
    }
    match recorded.replaces.and_then(|i| keys.get_mut(i)) {
        Some(old) => *old = key,
        None => keys.push(key),
    }
    give(state, recorded.command, keys);
}

/// Gives a command these keys, or asks if that takes any from another.
fn give(state: &mut UiState, command: Cmd, keys: Vec<Shortcut>) {
    let mut taken = Vec::new();
    for &key in &keys {
        taken.extend(state.keymap.clashes(command, key).into_iter().map(|c| (key, c)));
    }
    let preferences = &mut state.preferences;
    preferences.note.clear();
    if taken.is_empty() {
        preferences.question = None;
        state.keymap.set(command, keys);
    } else {
        preferences.question = Some(Question { command, keys, taken });
    }
}

pub fn show(ctx: &egui::Context, state: &mut UiState) {
    if !state.preferences.open {
        state.preferences.recording = None;
        state.preferences.question = None;
        return;
    }
    let mut open = true;
    place(egui::Window::new("Preferences"), 60.0).open(&mut open).resizable(false).show_closable(
        ctx,
        |ui| {
            ui.set_width(600.0);
            let active = Page::ALL.iter().position(|p| *p == state.preferences.page).unwrap_or(0);
            let labels = ["General", "New structures", "Shortcuts"];
            if let Some(i) = widgets::underline_tabs(ui, "preferences_pages", &labels, active) {
                state.preferences.page = Page::ALL[i];
                state.preferences.recording = None;
            }
            ui.add_space(4.0);
            match state.preferences.page {
                Page::General => general(ui, state),
                Page::NewStructures => new_structures(ui, state),
                Page::Shortcuts => shortcut_editor(ui, state),
            }
        },
    );
    state.preferences.open = open;
}

fn general(ui: &mut Ui, state: &mut UiState) {
    heading(ui, "Interface size");
    let labels = SCALES.map(|s| format!("{:.0} %", s * 100.0));
    let segments: Vec<Segment<'_>> = labels.iter().map(|l| Segment::new(l)).collect();
    let scale = state.settings.scale();
    let selected = SCALES.iter().position(|s| (s - scale).abs() < 1e-3);
    let sizes = widgets::segmented(ui, "interface_scale", &segments, selected, 0.0);
    for (response, scale) in sizes.into_iter().zip(SCALES) {
        if response.clicked() {
            state.settings.set_scale(scale);
        }
    }
    note(ui, "Against the size Windows or the desktop sets for this screen.");

    heading(ui, "Recent files");
    let mut remember = state.settings.recent.remembers();
    if widgets::check(ui, &mut remember, "Remember the files opened and the last folder", true)
        .changed()
    {
        state.settings.recent.set_remembers(remember);
    }
    ui.horizontal(|ui| {
        let count = state.settings.recent.files().len();
        if ui.add_enabled(!state.settings.recent.is_empty(), egui::Button::new("Forget")).clicked()
        {
            state.settings.recent.clear();
        }
        let files = if count == 1 { "1 file" } else { &format!("{count} files") };
        note(ui, format!("{files} remembered"));
    });

    heading(ui, "Window");
    let label = "Open where it was closed, with the same size, panels and rulers";
    widgets::check(ui, &mut state.settings.keep_window, label, true);

    ui.add_space(8.0);
    match (&state.preferences.problem, &state.preferences.file) {
        (Some(problem), _) => {
            ui.label(RichText::new(problem).font(mono(10.5)).color(WARN));
        }
        (None, Some(file)) => note(ui, format!("Kept in {}", file.display())),
        (None, None) => note(ui, "Nothing is kept after this run."),
    }
}

fn new_structures(ui: &mut Ui, state: &mut UiState) {
    let shown = Look::of(state);
    let before = state.settings.look.clone();
    let look = &mut state.settings.look;
    note(ui, "How a structure looks when it is opened. Projects keep their own look.");
    ui.add_space(4.0);
    egui::Grid::new("new_structures").num_columns(2).spacing(vec2(14.0, 8.0)).show(ui, |ui| {
        ui.label("Style");
        let styles = [
            ("BALL", AtomStyle::BallAndStick),
            ("SPACE", AtomStyle::SpaceFilling),
            ("POLYHEDRAL", AtomStyle::Polyhedral),
            ("WIRE", AtomStyle::Wireframe),
            ("STICK", AtomStyle::Stick),
        ];
        choose(ui, "new_style", &styles, &mut look.style);
        ui.end_row();

        ui.label("Light");
        let lights = [
            ("REALISTIC", Lighting::Realistic),
            ("CLASSIC", Lighting::Classic),
            ("STYLIZED", Lighting::Stylized),
        ];
        let mut lighting = look.lighting;
        if choose(ui, "new_light", &lights, &mut lighting) {
            look.set_lighting(lighting);
        }
        ui.end_row();
        if look.lighting == Lighting::Stylized {
            ui.label("");
            let looks = [("TOON", Stylize::Toon), ("PASTEL", Stylize::Pastel)];
            choose(ui, "new_stylize", &looks, &mut look.shading.stylize);
            ui.end_row();
        }

        ui.label("Projection");
        let projections = [("PERSP", Projection::Perspective), ("ORTHO", Projection::Orthographic)];
        choose(ui, "new_projection", &projections, &mut look.projection);
        ui.end_row();

        ui.label("Background");
        ui.color_edit_button_srgb(&mut look.background);
        ui.end_row();

        ui.label("Element colors");
        ui.horizontal(|ui| {
            let schemes = [("JMOL", ColorScheme::Jmol), ("RASMOL", ColorScheme::Rasmol)];
            choose(ui, "new_colors", &schemes, &mut look.palette.scheme);
            let changes = look.palette.changes().len();
            if changes > 0 {
                ui.add_space(8.0);
                note(ui, format!("{changes} changed"));
                if ui.button("Reset").clicked() {
                    look.palette = Palette::new(look.palette.scheme);
                }
            }
        });
        ui.end_row();
    });
    ui.add_space(6.0);
    let mut use_it = false;
    ui.horizontal(|ui| {
        if ui
            .add_enabled(shown != *look, egui::Button::new("Take from the Shown Structure"))
            .on_hover_text(
                "Its style, sizes, light, shading, background, element colors and projection",
            )
            .on_disabled_hover_text("The shown structure looks like this already")
            .clicked()
        {
            *look = shown.clone();
        }
        use_it = ui
            .add_enabled(shown != *look, egui::Button::new("Use on the Shown Structure"))
            .on_disabled_hover_text("The shown structure looks like this already")
            .clicked();
        if ui.add_enabled(*look != Look::default(), egui::Button::new("Program Defaults")).clicked()
        {
            *look = Look::default();
        }
    });
    // The empty window shows the look its first structure will have.
    if use_it || state.info.blank && state.settings.look != before {
        state.use_default_look();
    }
    ui.add_space(6.0);
    let label = "A file opened in a new tab copies the look of the shown tab instead";
    widgets::check(ui, &mut state.settings.copy_look, label, true);
}

/// A segmented control for one of `choices`; whether another was picked.
fn choose<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    choices: &[(&str, T)],
    value: &mut T,
) -> bool {
    let segments: Vec<Segment<'_>> = choices.iter().map(|(l, _)| Segment::new(l)).collect();
    let selected = choices.iter().position(|(_, v)| v == value);
    let mut changed = false;
    for (response, (_, choice)) in
        widgets::segmented(ui, id, &segments, selected, 0.0).into_iter().zip(choices)
    {
        if response.clicked() && value != choice {
            *value = *choice;
            changed = true;
        }
    }
    changed
}

/// What a click in the shortcut list asks for.
enum Asked {
    Record(Recording),
    Remove(Cmd, usize),
    Reset(Cmd),
}

fn shortcut_editor(ui: &mut Ui, state: &mut UiState) {
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut state.preferences.filter)
                .desired_width(260.0)
                .font(mono(11.5))
                .hint_text("Command or key"),
        );
        let changed = state.keymap.changed().count();
        if ui.add_enabled(changed > 0, egui::Button::new("Restore All Defaults")).clicked() {
            state.keymap = super::Keymap::default();
            state.preferences.question = None;
            state.preferences.recording = None;
            state.preferences.note.clear();
        }
        if changed > 0 {
            note(ui, format!("{changed} changed"));
        }
    });
    notice(ui, state);
    ui.add_space(4.0);
    let filter = state.preferences.filter.trim().to_lowercase();
    let mut asked = None;
    ScrollArea::vertical().max_height(420.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut group = None;
        for command in COMMANDS {
            let keys: Vec<String> =
                state.keymap.of(command.id).iter().map(Shortcut::to_string).collect();
            let matches = filter.split_whitespace().all(|word| {
                command.label.to_lowercase().contains(word)
                    || command.group.name().to_lowercase().contains(word)
                    || keys.iter().any(|k| k.to_lowercase().contains(word))
            });
            if !matches {
                continue;
            }
            if group != Some(command.group) {
                group = Some(command.group);
                ui.add_space(8.0);
                ui.label(caps(command.group.name(), 10.0, TEXT_MUTED));
                ui.add_space(2.0);
            }
            asked = command_row(ui, state, command.id, &keys).or(asked.take());
        }
        if group.is_none() {
            ui.add_space(8.0);
            note(ui, "No command or key matches.");
        }
        ui.add_space(10.0);
        note(ui, "While atoms are moved or turned, X Y Z and A B C hold them to an axis,");
        note(ui, "digits type the amount, Enter keeps it and Esc takes it back: these stay.");
    });
    match asked {
        Some(Asked::Record(recording)) => {
            state.preferences.recording = Some(recording);
            state.preferences.question = None;
            state.preferences.note.clear();
        }
        Some(Asked::Remove(command, index)) => {
            let mut keys = state.keymap.of(command).to_vec();
            keys.remove(index);
            state.keymap.set(command, keys);
        }
        Some(Asked::Reset(command)) => give(state, command, defaults(command)),
        None => {}
    }
}

/// Above the list: the key waited for, or the question whether a key may
/// move from one command to another.
fn notice(ui: &mut Ui, state: &mut UiState) {
    let frame = Frame::new()
        .fill(RAISED)
        .stroke(Stroke::new(1.0, LINE_SOFT))
        .inner_margin(Margin::symmetric(10, 6));
    let mut answer = None;
    ui.add_space(6.0);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.set_min_height(24.0);
            if let Some(question) = &state.preferences.question {
                let taken: Vec<String> = question
                    .taken
                    .iter()
                    .map(|(key, command)| format!("{key} is {}", title(*command)))
                    .collect();
                let text = format!("{}. Move to {}?", taken.join(", "), title(question.command));
                ui.label(RichText::new(text).color(TEXT_STRONG));
                if ui.button("Move").clicked() {
                    answer = Some(true);
                }
                if ui.button("Leave").clicked() {
                    answer = Some(false);
                }
            } else if let Some(recording) = state.preferences.recording {
                let text = format!("Press the keys for {}; Esc gives up", title(recording.command));
                ui.label(RichText::new(text).color(ACCENT));
            } else if state.preferences.note.is_empty() {
                let text = "Click a key to change it, + to add one, × to take one off";
                ui.label(RichText::new(text).color(TEXT_MUTED));
            } else {
                ui.label(RichText::new(&state.preferences.note).color(WARN));
            }
        });
    });
    if let Some(moves) = answer
        && let Some(question) = state.preferences.question.take()
        && moves
    {
        state.keymap.set(question.command, question.keys);
    }
}

/// A command with its keys: a click on one records another in its place.
fn command_row(ui: &mut Ui, state: &UiState, command: Cmd, keys: &[String]) -> Option<Asked> {
    let mut asked = None;
    let row = widgets::table_row(ui, 28.0, None);
    let x = widgets::cell(ui, row, row.left() + 4.0, title(command), TEXT);
    let context = command.info().context.note();
    if !context.is_empty() {
        let text = RichText::new(context).font(mono(9.5));
        widgets::cell(ui, row, x + 10.0, text, TEXT_MUTED);
    }
    let mut right = row.right() - 8.0;
    let y = row.center().y;
    let id = ui.scope_id().with(command.info().name);
    let small = |ui: &Ui, right: f32, what: &str, tip: &str| {
        let text = RichText::new(what).font(mono(11.0));
        let width = widgets::width(ui, text.clone()) + 10.0;
        let rect = egui::Rect::from_min_max(pos2(right - width, y - 10.0), pos2(right, y + 10.0));
        let response = ui.interact(rect, id.with((what, right as i32)), Sense::click());
        let color = if response.hovered() { ACCENT } else { TEXT_MUTED };
        widgets::cell_right(ui, rect, right - 5.0, text, color);
        (rect.left(), response.on_hover_text(tip).clicked())
    };
    // Its place stays free in rows that were not changed: the keys line up.
    let reset_width = widgets::width(ui, RichText::new("reset").font(mono(11.0))) + 12.0;
    if state.keymap.is_changed(command) {
        let default: Vec<String> = defaults(command).iter().map(Shortcut::to_string).collect();
        let default = if default.is_empty() { "no key".to_owned() } else { default.join(", ") };
        let (_, clicked) = small(ui, right, "reset", &format!("Back to {default}"));
        if clicked {
            asked = Some(Asked::Reset(command));
        }
    }
    right -= reset_width;
    let recording = state.preferences.recording.filter(|r| r.command == command);
    let (left, clicked) = small(ui, right, "+", "Add a key");
    right = left - 2.0;
    if clicked {
        asked = Some(Asked::Record(Recording { command, replaces: None }));
    }
    if recording.is_some_and(|r| r.replaces.is_none()) {
        right = widgets::keycap(ui, pos2(right, y), "press keys…") - 4.0;
    }
    for (i, key) in keys.iter().enumerate().rev() {
        let (left, clicked) = small(ui, right, "×", "Take this key off");
        right = left;
        if clicked {
            asked = Some(Asked::Remove(command, i));
        }
        let waiting = recording.is_some_and(|r| r.replaces == Some(i));
        let text = if waiting { "press keys…" } else { key };
        let left = widgets::keycap(ui, pos2(right, y), text);
        let rect = egui::Rect::from_min_max(pos2(left, y - 10.0), pos2(right, y + 10.0));
        let response = ui.interact(rect, id.with(("key", i)), Sense::click());
        if response.hovered() {
            ui.painter().rect_stroke(rect, 2.0, Stroke::new(1.0, ACCENT), egui::StrokeKind::Inside);
        }
        let others = state.keymap.clashes(command, state.keymap.of(command)[i]);
        let tip = match others.first() {
            Some(other) => format!("Also {}: click to change it", title(*other)),
            None => "Click, then press the new keys".to_owned(),
        };
        if !others.is_empty() {
            let text = RichText::new("!").font(mono(11.0)).strong();
            widgets::cell_right(ui, row, left - 4.0, text, WARN);
        }
        if response.on_hover_text(tip).clicked() {
            asked = Some(Asked::Record(Recording { command, replaces: Some(i) }));
        }
        right = left - 14.0;
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::LogBuffer;
    use crate::ui::shortcuts;

    fn key(name: &str) -> Shortcut {
        Shortcut::parse(name).unwrap()
    }

    #[test]
    fn a_key_of_another_command_is_asked_for() {
        let mut state =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        let first = Recording { command: Cmd::Fit, replaces: Some(0) };
        take_key(&mut state, first, key("F"));
        assert_eq!(state.keymap.of(Cmd::Fit), [key("F")]);
        assert_eq!(state.preferences.question, None);
        take_key(&mut state, Recording { command: Cmd::Fit, replaces: None }, key("Ctrl+O"));
        // Nothing moves before the answer.
        assert_eq!(state.keymap.of(Cmd::Fit), [key("F")]);
        let question = state.preferences.question.take().unwrap();
        assert_eq!(question.taken, [(key("Ctrl+O"), Cmd::Open)]);
        state.keymap.set(question.command, question.keys);
        assert_eq!(state.keymap.of(Cmd::Fit), [key("F"), key("Ctrl+O")]);
        assert!(state.keymap.of(Cmd::Open).is_empty());
        // The default key has to be asked for as well.
        give(&mut state, Cmd::Open, defaults(Cmd::Open));
        assert_eq!(state.preferences.question.take().unwrap().taken, [(key("Ctrl+O"), Cmd::Fit)]);
    }

    #[test]
    fn the_editor_records_the_next_key() {
        let ctx = egui::Context::default();
        let mut state =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        state.preferences.open = true;
        state.preferences.page = Page::Shortcuts;
        let frame = |state: &mut UiState, events: Vec<egui::Event>| {
            let input = egui::RawInput { events, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| {
                shortcuts::handle(ui.ctx(), state, 0.0);
                show(ui.ctx(), state);
            });
            output.textures_delta.clear();
        };
        let event = |key, shift, pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers { shift, ..Default::default() },
        };
        let press = |key, shift| event(key, shift, true);
        let release = |key| event(key, false, false);
        let recording = Some(Recording { command: Cmd::Rulers, replaces: None });
        state.preferences.recording = recording;
        // The modifier comes first, as a key of its own.
        frame(&mut state, vec![press(egui::Key::ShiftLeft, true)]);
        assert_eq!(state.preferences.recording, recording);
        frame(&mut state, vec![press(egui::Key::R, true), egui::Event::Text("R".into())]);
        assert_eq!(state.keymap.of(Cmd::Rulers), [key("Shift+R")]);
        assert_eq!(state.preferences.recording, None);
        frame(&mut state, vec![release(egui::Key::R)]);
        frame(&mut state, vec![press(egui::Key::R, true)]);
        assert!(!state.show_rulers, "the new key works");
        // Esc gives up, and the clipboard's keys are refused.
        state.preferences.recording = recording;
        frame(&mut state, vec![press(egui::Key::Escape, false)]);
        assert_eq!(state.preferences.recording, None);
        assert_eq!(state.keymap.of(Cmd::Rulers).len(), 1);
        state.preferences.recording = recording;
        frame(&mut state, vec![egui::Event::Copy]);
        assert!(state.preferences.note.contains("Ctrl+C"));
        assert_eq!(state.keymap.of(Cmd::Rulers).len(), 1);
        // Closing the window stops waiting for a key.
        state.preferences.recording = recording;
        state.preferences.open = false;
        frame(&mut state, Vec::new());
        assert_eq!(state.preferences.recording, None);
    }

    #[test]
    fn every_page_draws() {
        let ctx = egui::Context::default();
        let mut state =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        state.preferences.open = true;
        for page in Page::ALL {
            state.preferences.page = page;
            for _ in 0..2 {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    show(ui.ctx(), &mut state);
                });
                output.textures_delta.clear();
            }
        }
        assert!(state.preferences.open);
    }
}
