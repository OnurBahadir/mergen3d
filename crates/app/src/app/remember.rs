//! What the window remembers between runs (see [`crate::settings`]): read
//! as it opens, written soon after a change, and its place and panels when
//! it closes.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

use super::Running;
use crate::cli::Args;
use crate::palette::Palette;
use crate::settings::{self, Settings, Store, WINDOW};
use crate::ui::{Keymap, Look, layout};

/// How long after a change it is written: a slider writes once.
const SETTLE: Duration = Duration::from_millis(700);

/// Of a title bar this wide and tall a part must lie on a screen (pixels),
/// else the window could not be reached.
const REACHABLE: (i64, i64) = (120, 24);

/// A screen: its corner and its size in pixels.
type Screen = ((i32, i32), (u32, u32));

/// Where the window lies while it is neither maximized nor minimized.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    /// Its corner in pixels, where the system tells (Wayland does not).
    corner: Option<(i32, i32)>,
    /// Inside its frame, in points.
    size: (f64, f64),
}

impl Place {
    fn of(window: &Window) -> Self {
        let size = window.inner_size().to_logical::<f64>(window.scale_factor());
        let corner = window.outer_position().ok().map(|p| (p.x, p.y));
        Self { corner, size: (size.width.round(), size.height.round()) }
    }

    fn from_json(saved: &Value) -> Option<Self> {
        let number = |key: &str| saved[key].as_f64().filter(|x| x.is_finite());
        let size = (number("width")?, number("height")?);
        let corner = number("x").zip(number("y")).map(|(x, y)| (x as i32, y as i32));
        Some(Self { corner, size: (size.0.clamp(800.0, 2e4), size.1.clamp(500.0, 2e4)) })
    }

    /// The corner if the title bar can be reached there on one of the
    /// `screens`.
    fn reachable(&self, screens: &[Screen]) -> Option<(i32, i32)> {
        let (x, y) = self.corner.map(|(x, y)| (i64::from(x), i64::from(y)))?;
        let width = self.size.0 as i64;
        let on = |&((left, top), (w, h)): &Screen| {
            let (left, top) = (i64::from(left), i64::from(top));
            let (right, bottom) = (left + i64::from(w), top + i64::from(h));
            let across = (x + width).min(right) - x.max(left);
            across >= REACHABLE.0 && y >= top - 8 && y + REACHABLE.1 <= bottom
        };
        screens.iter().any(on).then_some(self.corner).flatten()
    }
}

/// The settings file of this run, and what of it was seen changing.
pub(super) struct Memory {
    store: Store,
    /// The settings and shortcuts as last looked at.
    seen: (Settings, Keymap),
    /// When they last changed, if that is not written yet.
    changed: Option<Instant>,
    place: Option<Place>,
    /// Where it was closed last, for a window that opens maximized.
    restored: Option<Place>,
    /// The window's section is known: later changes of it count.
    opened: bool,
    /// What went wrong, for the Preferences window.
    problem: Option<String>,
}

/// What the file said when the window opened.
pub(super) struct Remembered {
    pub memory: Memory,
    window: Value,
}

/// Which settings file a run reads and writes: none without a window of
/// the user's own.
fn file_of(args: &Args) -> Option<std::path::PathBuf> {
    if args.no_settings {
        None
    } else if let Some(file) = &args.settings {
        Some(super::absolute(file))
    } else if args.benchmark_frames.is_some() {
        None
    } else {
        settings::usual_path()
    }
}

impl Remembered {
    pub(super) fn read(args: &Args) -> Self {
        let mut store = Store::new(file_of(args));
        let mut notes = Vec::new();
        let file = store.load(&mut notes);
        let problem = notes.first().cloned();
        let settings = Settings::from_json(&file, &mut notes);
        let keymap = Keymap::from_json(&file[settings::SHORTCUTS], &mut notes);
        for note in &notes {
            tracing::warn!("settings: {note}");
        }
        // What the file lacks is the default, which is not written.
        for (name, value) in settings.to_json() {
            store.expect(name, value);
        }
        store.expect(settings::SHORTCUTS, keymap.to_json());
        let window = if settings.keep_window { file[WINDOW].clone() } else { Value::Null };
        let memory = Memory {
            store,
            seen: (settings, keymap),
            changed: None,
            place: None,
            restored: Place::from_json(&window["place"]),
            opened: false,
            problem,
        };
        Self { memory, window }
    }

    /// The settings file, and what went wrong reading it.
    pub(super) fn file(&self) -> (Option<std::path::PathBuf>, Option<String>) {
        let memory = &self.memory;
        (memory.store.path().map(Into::into), memory.problem.clone())
    }

    pub(super) fn settings(&self) -> &Settings {
        &self.memory.seen.0
    }

    pub(super) fn keymap(&self) -> &Keymap {
        &self.memory.seen.1
    }

    /// The window where it was closed, unless the command line gives its
    /// size.
    pub(super) fn place(
        &self,
        attributes: WindowAttributes,
        args: &Args,
        event_loop: &ActiveEventLoop,
    ) -> WindowAttributes {
        let (width, height) = args.window_size;
        let usual = LogicalSize::new(f64::from(width), f64::from(height));
        let place = self.memory.restored.filter(|_| !args.gave("--size"));
        let Some(place) = place else { return attributes.with_inner_size(usual) };
        let screens: Vec<((i32, i32), (u32, u32))> = event_loop
            .available_monitors()
            .map(|m| {
                let (PhysicalPosition { x, y }, PhysicalSize { width, height }) =
                    (m.position(), m.size());
                ((x, y), (width, height))
            })
            .collect();
        let maximized = self.window["place"]["maximized"].as_bool().unwrap_or(false);
        let attributes = attributes
            .with_inner_size(LogicalSize::new(place.size.0, place.size.1))
            .with_maximized(maximized);
        match place.reachable(&screens) {
            Some((x, y)) => attributes.with_position(PhysicalPosition::new(x, y)),
            None => attributes,
        }
    }

    /// The panels as they were, if they are remembered.
    pub(super) fn panels(&self) -> Option<egui_dock::DockState<crate::ui::Tab>> {
        let panels = &self.window["panels"];
        panels.is_object().then(|| layout::from_json(panels))
    }

    pub(super) fn rulers(&self) -> Option<bool> {
        self.window["rulers"].as_bool()
    }
}

/// The look the first structures start with: the one remembered, with what
/// the command line says over it.
pub(super) fn starting_look(settings: &Settings, args: &Args) -> Look {
    let mut look = settings.look.clone();
    if args.gave("--lighting") {
        look.set_lighting(args.lighting);
        look.shading.stylize = args.stylize;
    }
    if args.gave("--pastel") {
        look.shading.pastel = args.pastel;
    }
    if args.gave("--style") {
        look.style = args.style;
    }
    if args.gave("--colors") {
        look.palette = Palette::new(args.colors);
    }
    if let Some(background) = args.background {
        look.background = background;
    }
    look
}

impl Running {
    /// The window's section of the settings file.
    fn window_section(&self) -> Value {
        if !self.ui.settings.keep_window {
            return json!({ "remember": false });
        }
        let place = self.memory.place.map(|place| {
            json!({
                "x": place.corner.map(|c| c.0),
                "y": place.corner.map(|c| c.1),
                "width": place.size.0,
                "height": place.size.1,
                "maximized": self.window.is_maximized(),
            })
        });
        json!({
            "remember": true,
            "place": place,
            "rulers": self.ui.show_rulers,
            "panels": layout::to_json(&self.dock, &self.egui_ctx),
        })
    }

    /// Once a frame: notes where the window lies, and writes settings that
    /// changed a moment ago.
    pub(super) fn remember(&mut self) {
        if self.memory.store.path().is_none() {
            return;
        }
        if !self.window.is_maximized() && self.window.is_minimized() != Some(true) {
            self.memory.place = Some(Place::of(&self.window));
        } else if self.memory.place.is_none() {
            // Opened maximized: it goes back to the place remembered.
            self.memory.place = self.memory.restored;
        }
        if !self.memory.opened {
            self.memory.opened = true;
            let section = self.window_section();
            self.memory.store.expect(WINDOW, section);
        }
        let now = Instant::now();
        if self.memory.seen.0 != self.ui.settings || self.memory.seen.1 != self.ui.keymap {
            self.memory.seen = (self.ui.settings.clone(), self.ui.keymap.clone());
            self.memory.changed = Some(now);
        }
        match self.memory.changed {
            Some(at) if now - at >= SETTLE => self.write_settings(false),
            Some(at) => {
                let wake = at + SETTLE;
                self.next_repaint = Some(self.next_repaint.map_or(wake, |r| r.min(wake)));
            }
            None => {}
        }
    }

    /// Writes the sections that changed; the window's only as it closes.
    pub(super) fn write_settings(&mut self, closing: bool) {
        self.memory.changed = None;
        let mut sections = self.ui.settings.to_json();
        sections.push((settings::SHORTCUTS, self.ui.keymap.to_json()));
        if closing && self.memory.opened {
            sections.push((WINDOW, self.window_section()));
        }
        let mut notes = Vec::new();
        let written = self.memory.store.save(sections, &mut self.ui.settings.recent, &mut notes);
        self.memory.seen.0 = self.ui.settings.clone();
        match written {
            Ok(()) => self.ui.preferences.problem = self.memory.problem.clone(),
            Err(error) => {
                let problem = format!("The settings could not be kept: {error:#}");
                if self.ui.preferences.problem.as_ref() != Some(&problem) {
                    tracing::error!("{problem}");
                    self.ui.status.message.clone_from(&problem);
                }
                self.ui.preferences.problem = Some(problem);
            }
        }
        for note in notes {
            tracing::warn!("settings: {note}");
            self.memory.problem = Some(note.clone());
            self.ui.preferences.problem = Some(note);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{self, Command};
    use crate::scene::AtomStyle;
    use mergen3d_render::{Lighting, Stylize};

    fn args(list: &[&str]) -> Args {
        match cli::parse(list.iter().map(|a| (*a).to_owned())).unwrap() {
            Command::Run(args) => args,
            Command::Help => panic!("help"),
        }
    }

    #[test]
    fn a_window_off_every_screen_is_not_put_there() {
        let place = |x, y| Place { corner: Some((x, y)), size: (1600.0, 900.0) };
        let screens = [((0, 0), (1920, 1080)), ((1920, -200), (2560, 1440))];
        // On one screen, across two, and partly off the left.
        for (x, y) in [(100, 100), (1000, 50), (-1400, 0), (3000, -200), (-8, -8)] {
            assert_eq!(place(x, y).reachable(&screens), Some((x, y)), "{x} {y}");
        }
        // Off the left, the title bar above the screen, below it, on a
        // screen that is gone, and nowhere known.
        for (x, y) in [(-1550, 0), (100, -60), (100, 1070), (6000, 0)] {
            assert_eq!(place(x, y).reachable(&screens), None, "{x} {y}");
        }
        assert_eq!(place(100, 100).reachable(&[]), None);
        let saved = json!({ "x": 5, "y": 6, "width": 10, "height": 1e9 });
        let place = Place::from_json(&saved).unwrap();
        assert_eq!(place, Place { corner: Some((5, 6)), size: (800.0, 2e4) });
        assert_eq!(Place::from_json(&json!({ "x": 5 })), None);
    }

    #[test]
    fn the_command_line_wins_over_the_look_remembered() {
        let mut settings = Settings::default();
        settings.look.style = AtomStyle::Stick;
        settings.look.set_lighting(Lighting::Classic);
        settings.look.background = [1, 2, 3];
        assert_eq!(starting_look(&settings, &args(&[])), settings.look);
        let given = args(&["--style", "ball", "--lighting", "pastel"]);
        let look = starting_look(&settings, &given);
        assert_eq!(look.style, AtomStyle::BallAndStick);
        assert_eq!((look.lighting, look.shading.stylize), (Lighting::Stylized, Stylize::Pastel));
        assert_eq!(look.background, [1, 2, 3]);
        let look = starting_look(&settings, &args(&["--background", "ffffff"]));
        assert_eq!((look.background, look.style), ([255; 3], AtomStyle::Stick));
        // Without settings the options give what they always did.
        let look = starting_look(&Settings::default(), &args(&["--lighting", "stylized"]));
        let mut expected = Look::default();
        expected.set_lighting(Lighting::Stylized);
        assert_eq!(look, expected);
    }

    #[test]
    fn runs_without_a_window_of_the_users_read_no_settings() {
        assert_eq!(file_of(&args(&["--no-settings"])), None);
        assert_eq!(file_of(&args(&["--benchmark", "5"])), None);
        let named = file_of(&args(&["--benchmark", "5", "--settings", "s.json"])).unwrap();
        assert!(named.is_absolute() && named.ends_with("s.json"));
    }
}
