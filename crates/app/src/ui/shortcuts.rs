//! Keyboard shortcuts: the keys of every command of [`super::commands`], as
//! the user changed them, and what the keys pressed in a frame run.

use std::fmt;

use egui::{Event, Key, Modifiers};
use serde_json::{Map, Value, json};

use super::commands::{COMMANDS, Cmd};
use super::{UiState, edit, preferences};

/// A key with the modifiers held, all of them: Ctrl+Z is not pressed by
/// Ctrl+Shift+Z.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

/// Ctrl, Shift, Alt, the Windows key and the locks are reported as keys too,
/// but only ever change what another key does.
fn is_modifier(key: Key) -> bool {
    use Key::{
        AltLeft, AltRight, CapsLock, ControlLeft, ControlRight, NumLock, ShiftLeft, ShiftRight,
        SuperLeft, SuperRight,
    };
    matches!(key, ShiftLeft | ShiftRight | ControlLeft | ControlRight)
        || matches!(key, AltLeft | AltRight | SuperLeft | SuperRight | CapsLock | NumLock)
}

impl Shortcut {
    pub fn of(key: Key, modifiers: Modifiers) -> Self {
        Self { ctrl: modifiers.command, shift: modifiers.shift, alt: modifiers.alt, key }
    }

    /// Reads what [`Shortcut::name`] writes, any case; `Esc` too.
    pub fn parse(text: &str) -> Option<Self> {
        let mut shortcut = Self { ctrl: false, shift: false, alt: false, key: Key::Escape };
        let mut rest = text.trim();
        // The key itself may be written "+".
        while let Some((modifier, after)) = rest.split_once('+').filter(|(m, _)| !m.is_empty()) {
            match modifier.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "cmd" => shortcut.ctrl = true,
                "shift" => shortcut.shift = true,
                "alt" => shortcut.alt = true,
                _ => return None,
            }
            rest = after.trim();
        }
        let named = Key::from_name(rest).or(match rest.to_ascii_lowercase().as_str() {
            "esc" => Some(Key::Escape),
            "+" => Some(Key::Plus),
            _ => None,
        });
        let key = named
            .or_else(|| Key::ALL.iter().copied().find(|k| k.name().eq_ignore_ascii_case(rest)))
            .filter(|key| !is_modifier(*key))?;
        Some(Self { key, ..shortcut })
    }

    fn with_key(self, key: &str) -> String {
        let mut text = String::new();
        for (held, name) in [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+")] {
            if held {
                text.push_str(name);
            }
        }
        text.push_str(key);
        text
    }

    /// As the settings file writes it: `Ctrl+Shift+Left`.
    pub fn name(self) -> String {
        self.with_key(self.key.name())
    }

    /// Whether it types nothing, so that it works in a text field too.
    pub fn types_nothing(self) -> bool {
        let number = self.key.name().strip_prefix('F');
        let function = number.is_some_and(|n| n.parse::<u8>().is_ok());
        self.ctrl || self.alt || function
    }
}

/// As menus and tooltips print it: `Ctrl+Shift+←`.
impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = match self.key {
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::Escape => "Esc",
            Key::PageUp => "Page Up",
            Key::PageDown => "Page Down",
            key => key.symbol_or_name(),
        };
        f.write_str(&self.with_key(key))
    }
}

/// The keys of every command.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    /// By [`Cmd::index`].
    keys: Vec<Vec<Shortcut>>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self { keys: COMMANDS.iter().map(|c| defaults(c.id)).collect() }
    }
}

/// The keys a command starts with.
pub fn defaults(command: Cmd) -> Vec<Shortcut> {
    command.info().keys.iter().filter_map(|k| Shortcut::parse(k)).collect()
}

impl Keymap {
    pub fn of(&self, command: Cmd) -> &[Shortcut] {
        &self.keys[command.index()]
    }

    /// The command's first key as printed, empty if it has none.
    pub fn text(&self, command: Cmd) -> String {
        self.of(command).first().map_or_else(String::new, Shortcut::to_string)
    }

    /// The command's first key for a small button: `⇧A`, `^K`.
    pub fn short(&self, command: Cmd) -> String {
        self.text(command)
            .replace("Ctrl+", "^")
            .replace("Shift+", "⇧")
            .replace("Alt+", "⌥")
            .replace("Delete", "Del")
            .replace("Page Up", "PgU")
            .replace("Page Down", "PgD")
    }

    pub fn is_changed(&self, command: Cmd) -> bool {
        self.of(command) != defaults(command)
    }

    /// The commands whose keys are not the default ones.
    pub fn changed(&self) -> impl Iterator<Item = Cmd> + '_ {
        COMMANDS.iter().map(|c| c.id).filter(|c| self.is_changed(*c))
    }

    /// Other commands called by `shortcut` in a context that can hold along
    /// with that of `command`.
    pub fn clashes(&self, command: Cmd, shortcut: Shortcut) -> Vec<Cmd> {
        let context = command.info().context;
        COMMANDS
            .iter()
            .filter(|c| c.id != command && c.context.meets(context))
            .map(|c| c.id)
            .filter(|c| self.of(*c).contains(&shortcut))
            .collect()
    }

    /// Gives the command these keys, taking them off every command they
    /// clash with.
    pub fn set(&mut self, command: Cmd, keys: Vec<Shortcut>) {
        for &key in &keys {
            for other in self.clashes(command, key) {
                self.keys[other.index()].retain(|k| *k != key);
            }
        }
        self.keys[command.index()] = keys;
    }

    /// The command `pressed` calls among those `may` allows. A command
    /// whose keys were changed comes before one that has them by default.
    fn called(&self, pressed: Shortcut, may: impl Fn(Cmd) -> bool) -> Option<Cmd> {
        let calls =
            COMMANDS.iter().map(|c| c.id).filter(|c| self.of(*c).contains(&pressed) && may(*c));
        let mut first = None;
        for command in calls {
            if self.is_changed(command) {
                return Some(command);
            }
            first = first.or(Some(command));
        }
        first
    }

    /// The changed commands' keys, for the settings file.
    pub fn to_json(&self) -> Value {
        let changed: Map<String, Value> = self
            .changed()
            .map(|c| {
                let keys: Vec<String> = self.of(c).iter().map(|k| k.name()).collect();
                (c.info().name.to_owned(), json!(keys))
            })
            .collect();
        Value::Object(changed)
    }

    /// The default keys with the changes of a settings file; notes what was
    /// not understood.
    pub fn from_json(saved: &Value, notes: &mut Vec<String>) -> Self {
        let mut keymap = Self::default();
        for (name, keys) in saved.as_object().into_iter().flatten() {
            let Some(command) = Cmd::named(name) else {
                notes.push(format!("no command is called {name:?}"));
                continue;
            };
            let mut read = Vec::new();
            for key in keys.as_array().into_iter().flatten() {
                match key.as_str().and_then(Shortcut::parse) {
                    Some(key) if !read.contains(&key) => read.push(key),
                    Some(_) => {}
                    None => notes.push(format!("the key {key} of {name} was not understood")),
                }
            }
            keymap.keys[command.index()] = read;
        }
        keymap
    }
}

/// Keys that reach the program as Copy, Cut and Paste, in text fields and
/// outside them.
fn is_clipboard(event: &Event) -> bool {
    matches!(event, Event::Copy | Event::Cut | Event::Paste(_))
}

/// Runs what the keys pressed since the last frame call, unless a text field
/// or a dialog takes them.
pub fn handle(ctx: &egui::Context, state: &mut UiState, now: f64) {
    if let Some(recorded) = state.preferences.recording {
        record(ctx, state, recorded);
        return;
    }
    // Dialogs keep their own Esc and hold everything else back.
    let dialog = state.export_progress.is_some()
        || state.video_progress.is_some()
        || state.command_palette.open;
    if dialog {
        return;
    }
    let typing = ctx.egui_wants_keyboard_input();
    // Esc closes an open menu first.
    let menu = ctx.any_popup_open();
    ctx.input_mut(|input| {
        if !typing {
            edit::drag_keys(input, state);
        }
        let mut i = 0;
        while i < input.events.len() {
            let Event::Key { key, pressed: true, repeat, modifiers, .. } = input.events[i] else {
                i += 1;
                continue;
            };
            let pressed = Shortcut::of(key, modifiers);
            let dragging = state.edit.drag.is_some();
            let called = state.keymap.called(pressed, |c| {
                c.info().context.holds(state)
                    && (!dragging || c.works_in_drag())
                    && (!typing || c == Cmd::Palette && pressed.types_nothing())
            });
            match called {
                Some(_) if menu && key == Key::Escape => i += 1,
                Some(command) => {
                    input.events.remove(i);
                    // The letter it would type is spent too.
                    if matches!(input.events.get(i), Some(Event::Text(_))) {
                        input.events.remove(i);
                    }
                    if repeat && !command.repeats() {
                        continue;
                    }
                    match command.why_not(state) {
                        None => command.run(state, now),
                        Some(why) => {
                            let label = command.info().label.trim_end_matches("...");
                            state.status.message = format!("{label}: {why}");
                        }
                    }
                }
                None => i += 1,
            }
        }
    });
}

/// Takes the next key pressed for the command the shortcut editor asks it
/// for; Esc gives up.
fn record(ctx: &egui::Context, state: &mut UiState, recorded: preferences::Recording) {
    let mut pressed = None;
    ctx.input_mut(|input| {
        input.events.retain(|event| match event {
            Event::Key { key, pressed: down, modifiers, .. } => {
                if *down && !is_modifier(*key) && pressed.is_none() {
                    pressed = Some(Some(Shortcut::of(*key, *modifiers)));
                }
                false
            }
            Event::Text(_) => false,
            event if is_clipboard(event) => {
                pressed = pressed.or(Some(None));
                false
            }
            _ => true,
        });
    });
    match pressed {
        None => {}
        Some(None) => {
            state.preferences.recording = None;
            state.preferences.note =
                "Ctrl+C, Ctrl+X and Ctrl+V belong to text fields and cannot be used".into();
        }
        Some(Some(Shortcut { key: Key::Escape, ctrl: false, shift: false, alt: false })) => {
            state.preferences.recording = None;
        }
        Some(Some(shortcut)) => {
            state.preferences.recording = None;
            preferences::take_key(state, recorded, shortcut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::LogBuffer;
    use crate::scene::AtomStyle;
    use crate::ui::{Action, Tool, timeline};

    fn state() -> UiState {
        UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new())
    }

    fn key(name: &str) -> Shortcut {
        Shortcut::parse(name).unwrap_or_else(|| panic!("{name}"))
    }

    fn event(shortcut: Shortcut, repeat: bool) -> Event {
        let modifiers = Modifiers {
            alt: shortcut.alt,
            ctrl: shortcut.ctrl,
            shift: shortcut.shift,
            mac_cmd: false,
            command: shortcut.ctrl,
        };
        Event::Key { key: shortcut.key, physical_key: None, pressed: true, repeat, modifiers }
    }

    /// Presses keys in one frame, and returns the events left over.
    fn press_events(state: &mut UiState, events: Vec<Event>) -> Vec<Event> {
        let ctx = egui::Context::default();
        let mut left = Vec::new();
        let input = egui::RawInput { events, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            handle(ui.ctx(), state, 0.0);
            left = ui.ctx().input(|i| i.events.clone());
        });
        output.textures_delta.clear();
        left
    }

    fn press(state: &mut UiState, keys: &[&str]) {
        press_events(state, keys.iter().map(|k| event(key(k), false)).collect());
    }

    #[test]
    fn shortcuts_are_written_and_read_back() {
        for text in ["Ctrl+Shift+S", "Left", "Shift+Alt+F5", "Ctrl+Plus", "0", "Escape"] {
            assert_eq!(key(text).name(), text);
        }
        assert_eq!(key("esc"), key("Escape"));
        assert_eq!(key("ctrl + page down".replace(' ', "").as_str()), key("Ctrl+PageDown"));
        assert_eq!(key("Ctrl++"), key("Ctrl+Plus"));
        assert_eq!(key("+").key, Key::Plus);
        assert_eq!(key("Shift+Left").to_string(), "Shift+←");
        assert_eq!(key("Ctrl+Comma").to_string(), "Ctrl+,");
        assert!(key("F5").types_nothing() && key("Ctrl+F").types_nothing());
        assert!(!key("F").types_nothing() && !key("Shift+A").types_nothing());
        for wrong in ["", "Ctrl+", "Hyper+A", "Ctrl+Nothing", "Ctrl+ControlLeft", "ShiftRight"] {
            assert_eq!(Shortcut::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn default_keys_are_understood_and_never_clash() {
        let keymap = Keymap::default();
        for command in COMMANDS {
            let keys = keymap.of(command.id);
            assert_eq!(keys.len(), command.keys.len(), "{}", command.name);
            for &key in keys {
                assert_eq!(keymap.clashes(command.id, key), [], "{} of {}", key, command.name);
                // Never a key the clipboard takes.
                assert!(!(key.ctrl && matches!(key.key, Key::C | Key::X | Key::V)));
            }
        }
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let mut state = state();
        state.edit.undo = Some("Move".into());
        state.edit.redo = Some("Move".into());
        press(&mut state, &["Ctrl+Shift+Z"]);
        assert_eq!(std::mem::take(&mut state.actions), [Action::Redo]);
        press(&mut state, &["Ctrl+Z"]);
        assert_eq!(std::mem::take(&mut state.actions), [Action::Undo]);
        press(&mut state, &["Ctrl+Alt+Z", "Shift+R", "Ctrl+Shift+O"]);
        assert!(state.actions.is_empty());
        assert_eq!(state.tool, Tool::Rotate);
    }

    #[test]
    fn letters_call_other_commands_in_edit_mode() {
        let mut state = state();
        press(&mut state, &["E"]);
        assert_eq!(state.tool, Tool::Dihedral);
        press(&mut state, &["Tab"]);
        assert!(state.edit.active);
        press(&mut state, &["A"]);
        assert_eq!(state.tool, Tool::Dihedral, "tools rest in edit mode");
        press(&mut state, &["Shift+A"]);
        assert!(state.edit.table.is_some());
        // Nothing is selected: the command says so instead of running.
        press(&mut state, &["X"]);
        assert!(state.actions.is_empty());
        assert_eq!(state.status.message, "Delete Atoms: Select atoms first");
        press(&mut state, &["Tab", "2"]);
        assert!(!state.edit.active);
        assert_eq!(state.style, AtomStyle::SpaceFilling);
    }

    #[test]
    fn held_keys_repeat_steps_only() {
        let mut state = state();
        state.timeline = Some(timeline::Timeline { frames: 9, ..Default::default() });
        press_events(
            &mut state,
            ["Right", "Right", "Space", "Space"].map(|k| event(key(k), false)).into(),
        );
        // egui takes a second press without a release for a repeat.
        let step = Action::Playback(timeline::PlaybackAction::Step(1));
        let toggle = Action::Playback(timeline::PlaybackAction::Toggle);
        assert_eq!(state.actions, [step.clone(), step, toggle]);
    }

    #[test]
    fn a_key_spent_types_nothing() {
        let mut state = state();
        let events = vec![event(key("D"), false), Event::Text("d".into())];
        assert!(press_events(&mut state, events).is_empty());
        assert_eq!(state.tool, Tool::Distance);
        // A key that calls nothing is left to the widgets.
        let events = vec![event(key("Q"), false), Event::Text("q".into())];
        assert_eq!(press_events(&mut state, events).len(), 2);
    }

    #[test]
    fn a_key_moves_from_one_command_to_another() {
        let mut keymap = Keymap::default();
        let o = key("Ctrl+O");
        assert_eq!(keymap.clashes(Cmd::Fit, o), [Cmd::Open]);
        keymap.set(Cmd::Fit, vec![key("Home"), o]);
        assert_eq!(keymap.of(Cmd::Open), []);
        assert_eq!(keymap.called(o, |_| true), Some(Cmd::Fit));
        assert_eq!(keymap.text(Cmd::Open), "");
        assert!(keymap.changed().eq([Cmd::Open, Cmd::Fit]));
        // Saved and read back.
        let mut notes = Vec::new();
        assert_eq!(Keymap::from_json(&keymap.to_json(), &mut notes), keymap);
        // The default takes it back.
        keymap.set(Cmd::Open, defaults(Cmd::Open));
        assert_eq!(keymap.of(Cmd::Fit), [key("Home")]);
        assert_eq!(keymap, Keymap::default());
        assert_eq!(keymap.to_json(), json!({}));
        // R turns atoms in edit mode and the view outside it: no clash.
        assert_eq!(keymap.clashes(Cmd::TurnAtoms, key("R")), []);
        assert!(notes.is_empty());
        let saved = json!({ "open": ["Ctrl+Q", "Hyper+Q", "Ctrl+Q"], "fly": ["F"] });
        let keymap = Keymap::from_json(&saved, &mut notes);
        assert_eq!(keymap.of(Cmd::Open), [key("Ctrl+Q")]);
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn a_changed_key_comes_before_a_default_one() {
        // A settings file may give a key that a later version uses too.
        let saved = json!({ "about": ["Ctrl+O"] });
        let keymap = Keymap::from_json(&saved, &mut Vec::new());
        assert_eq!(keymap.called(key("Ctrl+O"), |_| true), Some(Cmd::About));
        assert_eq!(keymap.clashes(Cmd::About, key("Ctrl+O")), [Cmd::Open]);
    }
}
