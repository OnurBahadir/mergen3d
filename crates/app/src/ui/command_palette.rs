//! The command palette: a panel over the 3D view that finds commands, open
//! tabs, recent files and selections by what is typed, and runs them.

use std::path::PathBuf;

use egui::{
    Align2, Area, Context, Frame, Id, Key, Modifiers, Order, Rect, RichText, ScrollArea, Sense,
    Stroke, TextEdit, Ui, UiKind, pos2, vec2,
};

use super::commands::{COMMANDS, Cmd};
use super::shortcuts::Shortcut;
use super::theme::{
    ACCENT, CHROME, LINE, LINE_STRONG, RAISED, TEXT, TEXT_DISABLED, TEXT_MUTED, TEXT_STRONG, caps,
    mono,
};
use super::widgets::{self, ROW_HEIGHT};
use super::{Action, SelectBy, UiState};

/// Most matches listed.
const MAX_FOUND: usize = 200;
/// Sites searched: a molecular dynamics run has one per atom.
const MAX_SITES: usize = 20_000;
/// Commands run last that an empty search lists first.
const MAX_USED: usize = 6;
/// Name of the field typed into.
const QUERY: &str = "command_palette_query";
/// Rows shown without scrolling.
const ROWS: usize = 14;

#[derive(Clone, Debug, PartialEq)]
enum What {
    Command(Cmd),
    /// A tab of the document strip.
    Document(usize),
    Recent(PathBuf),
    Select(SelectBy),
}

/// A row of the palette.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    what: What,
    group: &'static str,
    label: String,
    /// Shown muted after the label.
    detail: String,
}

#[derive(Debug, Default)]
pub struct CommandPalette {
    pub open: bool,
    query: String,
    found: Vec<Entry>,
    /// The search `found` answers.
    answered: Option<String>,
    picked: usize,
    /// Commands run from the palette, the last first.
    used: Vec<Cmd>,
}

impl CommandPalette {
    /// Opens it empty, or closes it.
    pub fn toggle(&mut self) {
        let used = std::mem::take(&mut self.used);
        *self = Self { open: !self.open, used, ..Self::default() };
    }
}

/// `text` in lower case, the Turkish letters ı and İ as i: a keyboard that
/// types them still finds "Image".
fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| *c != '\u{307}')
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether `typed` is made of the beginnings of some of `label`'s words, in
/// order: "sela" of "select all".
fn initials(typed: &str, label: &[&str]) -> bool {
    if typed.is_empty() {
        return true;
    }
    label.iter().enumerate().any(|(i, word)| {
        let common = typed.bytes().zip(word.bytes()).take_while(|(a, b)| a == b).count();
        (1..=common)
            .rev()
            .any(|n| typed.is_char_boundary(n) && initials(&typed[n..], &label[i + 1..]))
    })
}

/// How well the words typed match an entry, if all of them do: its label
/// counts most, then its group, then `more`.
fn score(typed: &[&str], group: &str, label: &str, more: &str) -> Option<u32> {
    let label = folded(label);
    let label_words: Vec<&str> = words(&label).collect();
    let (group, more) = (folded(group), folded(more));
    let mut sum = 0;
    for word in typed {
        let starts = |words: &[&str]| words.iter().position(|w| w.starts_with(word));
        sum += if let Some(i) = starts(&label_words) {
            100 + if i == 0 { 20 } else { 0 } + if label_words[i] == *word { 30 } else { 0 }
        } else if label.contains(word) {
            60
        } else if words(&group).any(|w| w.starts_with(word)) {
            50
        } else if initials(word, &label_words) {
            45
        } else if words(&more).any(|w| w.starts_with(word)) {
            40
        } else if more.contains(word) && word.len() > 2 {
            15
        } else {
            return None;
        };
    }
    Some(sum)
}

/// Everything there is to run, with the words it is also found by.
fn entries(state: &UiState, sites: bool) -> Vec<(Entry, String)> {
    let mut all: Vec<(Entry, String)> = COMMANDS
        .iter()
        .filter(|c| c.id != Cmd::Palette)
        .map(|c| {
            let label = c.id.label(state);
            let entry = Entry {
                what: What::Command(c.id),
                group: c.group.name(),
                label: label.trim_end_matches("...").to_owned(),
                detail: String::new(),
            };
            (entry, format!("{} {}", c.words, c.tip))
        })
        .collect();
    for &element in &state.built.elements {
        let entry = Entry {
            what: What::Select(SelectBy::Element(element)),
            group: "Select",
            label: format!("Select Element {}", element.symbol()),
            detail: element.name().to_owned(),
        };
        all.push((entry, element.name().to_owned()));
    }
    for (letter, elements, atoms) in &state.built.wyckoff {
        let entry = Entry {
            what: What::Select(SelectBy::Wyckoff(*letter)),
            group: "Select",
            label: format!("Select Wyckoff Position {letter}"),
            detail: format!("{elements}, {atoms} atoms"),
        };
        all.push((entry, elements.clone()));
    }
    if sites {
        for (i, site) in state.info.sites.iter().enumerate().take(MAX_SITES) {
            let entry = Entry {
                what: What::Select(SelectBy::Site(i as u32)),
                group: "Select",
                label: format!("Select Site {}", site.label),
                detail: site.wyckoff.clone(),
            };
            all.push((entry, String::new()));
        }
    }
    for (i, tab) in state.documents.iter().enumerate() {
        if i != state.active_document {
            let entry = Entry {
                what: What::Document(i),
                group: "Tab",
                label: tab.name.clone(),
                detail: tab.meta.clone(),
            };
            all.push((entry, "switch open structure document".to_owned()));
        }
    }
    for path in state.settings.recent.files() {
        let folder = path.parent().map_or(String::new(), |f| f.display().to_string());
        let entry = Entry {
            what: What::Recent(path.clone()),
            group: "Recent",
            label: path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
            detail: folder.clone(),
        };
        all.push((entry, format!("open file {folder}")));
    }
    all
}

/// What matches `query`, best first; everything for an empty one, led by
/// the commands run last.
fn find(query: &str, state: &UiState) -> Vec<Entry> {
    let query = folded(query);
    let typed: Vec<&str> = words(&query).collect();
    let all = entries(state, !typed.is_empty());
    if typed.is_empty() {
        let used = &state.command_palette.used;
        let rank = |entry: &Entry| match entry.what {
            What::Command(c) => used.iter().position(|u| *u == c).unwrap_or(MAX_USED),
            _ => MAX_USED,
        };
        let mut found: Vec<Entry> = all.into_iter().map(|(entry, _)| entry).collect();
        found.sort_by_key(rank);
        return found;
    }
    let mut found: Vec<(u32, Entry)> = all
        .into_iter()
        .filter_map(|(entry, more)| {
            let score = score(&typed, entry.group, &entry.label, &more)?;
            // What cannot run now comes after what can.
            Some((2 * score + u32::from(why_not(&entry.what, state).is_none()), entry))
        })
        .collect();
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found.truncate(MAX_FOUND);
    found.into_iter().map(|(_, entry)| entry).collect()
}

fn why_not(what: &What, state: &UiState) -> Option<String> {
    match what {
        What::Command(command) => command.why_not(state).map(Into::into),
        What::Document(_) => state.documents_locked.clone(),
        What::Recent(_) => state.busy.as_ref().map(|job| format!("Wait for: {job}")),
        What::Select(_) => None,
    }
}

fn run(what: What, state: &mut UiState, now: f64) {
    match what {
        What::Command(command) => {
            let used = &mut state.command_palette.used;
            used.retain(|c| *c != command);
            used.insert(0, command);
            used.truncate(MAX_USED);
            command.run(state, now);
        }
        What::Document(index) => state.actions.push(Action::SwitchDocument(index)),
        What::Recent(path) => state.actions.push(Action::Open(path)),
        What::Select(by) => state.actions.push(Action::SelectBy(by)),
    }
}

/// How the keys pressed move the row picked among `count`; whether Enter
/// ran it, and whether the palette's own key closed it.
fn keys(ctx: &Context, state: &mut UiState, count: usize) -> (bool, bool) {
    let own = state.keymap.of(Cmd::Palette).to_vec();
    let palette = &mut state.command_palette;
    ctx.input_mut(|input| {
        let mut close = false;
        input.events.retain(|event| match event {
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                let pressed = Shortcut::of(*key, *modifiers);
                let its = pressed.types_nothing() && own.contains(&pressed);
                close |= its;
                !its
            }
            _ => true,
        });
        let mut steps = |key| input.count_and_consume_key(Modifiers::NONE, key) as isize;
        let by = steps(Key::ArrowDown) - steps(Key::ArrowUp);
        let pages = steps(Key::PageDown) - steps(Key::PageUp);
        let ran = steps(Key::Enter) > 0;
        if count > 0 {
            let last = count as isize - 1;
            let picked = palette.picked as isize;
            // The arrows go around the ends, pages stop there.
            let picked = (picked + by).rem_euclid(last + 1);
            palette.picked = (picked + pages * ROWS as isize).clamp(0, last) as usize;
        }
        (ran, close)
    })
}

pub fn show(ctx: &Context, state: &mut UiState, now: f64) {
    if !state.command_palette.open {
        return;
    }
    if state.command_palette.answered.as_ref() != Some(&state.command_palette.query) {
        let query = state.command_palette.query.clone();
        state.command_palette.found = find(&query, state);
        state.command_palette.answered = Some(query);
        state.command_palette.picked = 0;
    }
    let before = state.command_palette.picked;
    let count = state.command_palette.found.len();
    let (mut ran, close) = keys(ctx, state, count);
    let moved = state.command_palette.picked != before;
    let width = (ctx.content_rect().width() - 40.0).clamp(200.0, 760.0);
    let area = Area::new(Id::unique("command_palette"))
        .kind(UiKind::Modal)
        .sense(Sense::hover())
        .anchor(Align2::CENTER_TOP, vec2(0.0, 44.0))
        .order(Order::Foreground)
        .interactable(true);
    let modal = egui::Modal::new(Id::unique("command_palette"))
        .area(area)
        .backdrop_color(egui::Color32::from_black_alpha(60))
        .frame(Frame::new().fill(CHROME).stroke(Stroke::new(1.0, LINE_STRONG)))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            search_field(ui, state);
            ran |= list(ui, state, moved);
        });
    if ran && let Some(entry) = state.command_palette.found.get(state.command_palette.picked) {
        let what = entry.what.clone();
        // What cannot run stays, with its reason in the row.
        if why_not(&what, state).is_none() {
            close_it(ctx, state);
            run(what, state, now);
            return;
        }
    }
    if close || modal.should_close() {
        close_it(ctx, state);
    }
}

/// Closes the palette; the keys go back to the shortcuts at once.
fn close_it(ctx: &Context, state: &mut UiState) {
    state.command_palette.open = false;
    ctx.memory_mut(|memory| memory.surrender_focus(Id::unique(QUERY)));
}

fn search_field(ui: &mut Ui, state: &mut UiState) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, LINE));
    let prompt = RichText::new(">").font(mono(13.0));
    let x = widgets::cell(ui, rect, rect.left() + 14.0, prompt, ACCENT);
    let field = Rect::from_min_max(pos2(x + 8.0, rect.top() + 9.0), rect.max - vec2(14.0, 9.0));
    let edit = TextEdit::singleline(&mut state.command_palette.query)
        .id(Id::unique(QUERY))
        .frame(Frame::NONE)
        .font(mono(13.0))
        .align(Align2::LEFT_CENTER)
        .text_color(TEXT_STRONG)
        .hint_text("Command, open tab, recent file or selection");
    let response = ui.put(field, edit);
    if !response.has_focus() {
        response.request_focus();
    }
}

/// The matches, the one picked lit up; whether one was clicked (it is then
/// the one picked).
fn list(ui: &mut Ui, state: &mut UiState, scroll: bool) -> bool {
    let count = state.command_palette.found.len();
    if count == 0 {
        let row = widgets::table_row(ui, ROW_HEIGHT + 6.0, None);
        widgets::cell(ui, row, row.left() + 14.0, "Nothing is called that", TEXT_MUTED);
        return false;
    }
    let mut clicked = false;
    let room = (ui.ctx().content_rect().height() - 120.0).max(4.0 * ROW_HEIGHT);
    let height = (ROWS.min(count) as f32 * ROW_HEIGHT).min(room);
    // The pointer picks a row by moving over it, not by lying where the
    // list opens or scrolls under it.
    let pointer_moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    // As high as its own rows: the room egui offers is that of the list shown
    // before, which may have been a short one.
    let mut area = ScrollArea::vertical()
        .max_height(height)
        .min_scrolled_height(height)
        .auto_shrink([false, true]);
    if scroll {
        let id = ui.make_persistent_id("command_palette_offset");
        let offset = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        let top = state.command_palette.picked as f32 * ROW_HEIGHT;
        area = area.vertical_scroll_offset(offset.clamp((top + ROW_HEIGHT - height).max(0.0), top));
    }
    let shown = area.show_rows(ui, ROW_HEIGHT, count, |ui, range| {
        for i in range {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
            if response.hovered() && pointer_moved {
                state.command_palette.picked = i;
            }
            if response.clicked() {
                state.command_palette.picked = i;
                clicked = true;
            }
            row(ui, rect, state, i);
        }
    });
    let id = ui.make_persistent_id("command_palette_offset");
    ui.data_mut(|d| d.insert_temp(id, shown.state.clamped_offset().y));
    clicked
}

/// One match: its group, its name, and on the right its keys, whether it is
/// on, or why it cannot run.
fn row(ui: &Ui, rect: Rect, state: &UiState, index: usize) {
    let entry = &state.command_palette.found[index];
    let picked = index == state.command_palette.picked;
    let painter = ui.painter();
    if picked {
        painter.rect_filled(rect, 0.0, RAISED);
        let bar = Rect::from_min_max(rect.min, pos2(rect.left() + 2.0, rect.bottom()));
        painter.rect_filled(bar, 0.0, ACCENT);
    }
    let why = why_not(&entry.what, state);
    let color = match (&why, picked) {
        (Some(_), _) => TEXT_DISABLED,
        (None, true) => TEXT_STRONG,
        (None, false) => TEXT,
    };
    let group = caps(entry.group, 9.5, TEXT_MUTED);
    widgets::cell(ui, rect, rect.left() + 14.0, group, TEXT_MUTED);
    let mut right = rect.right() - 14.0;
    let mut note = |text: &str, color| {
        let text = RichText::new(text).font(mono(10.5));
        let width = widgets::width(ui, text.clone());
        widgets::cell_right(ui, rect, right, text, color);
        right -= width + 12.0;
    };
    if let What::Command(command) = entry.what {
        if let Some(why) = &why {
            note(why, TEXT_MUTED);
        } else if command.checked(state) == Some(true) {
            note("on", ACCENT);
        }
        let keys = state.keymap.text(command);
        if !keys.is_empty() && why.is_none() {
            right = widgets::keycap(ui, pos2(right, rect.center().y), &keys) - 12.0;
        }
    } else if let Some(why) = &why {
        note(why, TEXT_MUTED);
    }
    // Long names and folders are cut off before what stands on the right.
    let clipped = Rect::from_min_max(rect.min, pos2(right, rect.bottom()));
    let painter = ui.painter_at(clipped);
    let x = rect.left() + 110.0;
    let label =
        painter.layout_no_wrap(entry.label.clone(), egui::FontId::proportional(13.0), color);
    let width = label.size().x;
    painter.galley(pos2(x, rect.center().y - label.size().y / 2.0), label, color);
    if !entry.detail.is_empty() {
        let detail = painter.layout_no_wrap(entry.detail.clone(), mono(10.5), TEXT_MUTED);
        let at = pos2(x + width + 12.0, rect.center().y - detail.size().y / 2.0);
        painter.galley(at, detail, TEXT_MUTED);
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event, RawInput};

    use super::*;
    use crate::logging::LogBuffer;
    use crate::scene::AtomStyle;
    use crate::ui::{DocumentTab, shortcuts};

    fn state() -> UiState {
        UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new())
    }

    fn best(query: &str, state: &UiState) -> String {
        find(query, state).first().map_or(String::new(), |e| e.label.clone())
    }

    #[test]
    fn words_typed_find_what_they_begin() {
        let state = state();
        for (query, label) in [
            ("open", "Open"),
            ("save proj", "Save Project"),
            ("export im", "Export Image"),
            ("exp im", "Export Image"),
            ("IMAGE EXPORT", "Export Image"),
            ("ımage export", "Export Image"),
            ("sela", "Select All"),
            ("niggli", "Transform"),
            ("xrd", "Powder Diffraction Pattern"),
            ("settings", "Preferences"),
            ("space fill", "Space Filling"),
            ("panel log", "Log"),
            ("tool angle", "Angle"),
            ("fit", "Fit to Window"),
            ("quit", "Exit"),
            ("isosurfaces", "Isosurfaces"),
        ] {
            assert_eq!(best(query, &state), label, "{query}");
        }
        assert!(find("teleport", &state).is_empty());
        // Every command is found by its own name, and first by all of it.
        for command in COMMANDS.iter().filter(|c| c.id != Cmd::Palette) {
            let found = find(&format!("{} {}", command.group.name(), command.label), &state);
            let entry = found.iter().find(|e| e.what == What::Command(command.id));
            assert!(entry.is_some(), "{}", command.name);
        }
    }

    #[test]
    fn what_cannot_run_comes_after_what_can() {
        let mut state = state();
        let order = |state: &UiState| {
            let found = find("show is", state);
            found.iter().position(|e| e.what == What::Command(Cmd::Isosurfaces))
        };
        assert!(order(&state).is_some() || find("isosurfaces", &state).len() > 1);
        state.edit.redo = Some("Move".into());
        let found = find("do", &state);
        let at = |cmd| found.iter().position(|e| e.what == What::Command(cmd)).unwrap();
        assert!(at(Cmd::Redo) < at(Cmd::Undo));
    }

    #[test]
    fn tabs_files_and_atoms_are_found_too() {
        let mut state = state();
        let tab = |name: &str| DocumentTab { name: name.into(), ..DocumentTab::default() };
        state.documents = vec![tab("SrTiO3"), tab("Quartz")];
        state.built.elements = vec![mergen3d_core::Element::from_symbol("Ti").unwrap()];
        state.settings.recent.add(std::path::Path::new("/data/run 7/ScSI.traj"));
        assert_eq!(find("quartz", &state)[0].what, What::Document(1));
        // The tab shown is not offered.
        assert!(find("srtio3", &state).is_empty());
        let titanium = What::Select(SelectBy::Element(state.built.elements[0]));
        assert_eq!(find("select ti", &state)[0].what, titanium);
        assert_eq!(find("sel ti", &state)[0].what, titanium);
        assert_eq!(find("titanium", &state)[0].what, titanium);
        let what = find("scsi", &state)[0].what.clone();
        assert_eq!(what, What::Recent("/data/run 7/ScSI.traj".into()));
        run(what, &mut state, 0.0);
        assert_eq!(state.actions, [Action::Open("/data/run 7/ScSI.traj".into())]);
    }

    /// One frame of a window with the shortcuts and the palette; the keys
    /// pressed in it are let go again.
    fn frame(ctx: &Context, state: &mut UiState, mut events: Vec<Event>) {
        let released: Vec<Event> = events
            .iter()
            .filter_map(|event| match event {
                Event::Key { key, modifiers, .. } => Some(Event::Key {
                    key: *key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: *modifiers,
                }),
                _ => None,
            })
            .collect();
        events.extend(released);
        let size = vec2(1200.0, 800.0);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
            events,
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            shortcuts::handle(ui.ctx(), state, 0.0);
            show(ui.ctx(), state, 0.0);
        });
        output.textures_delta.clear();
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn it_opens_finds_and_runs_by_keyboard() {
        let ctx = Context::default();
        let mut state = state();
        let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        frame(&ctx, &mut state, vec![key(Key::K, ctrl)]);
        assert!(state.command_palette.open);
        frame(&ctx, &mut state, Vec::new());
        // Letters are typed, and call no tools.
        frame(&ctx, &mut state, vec![key(Key::W, Modifiers::NONE), Event::Text("wire".into())]);
        frame(&ctx, &mut state, Vec::new());
        assert_eq!(state.command_palette.query, "wire");
        assert_eq!(state.command_palette.found[0].label, "Wireframe");
        frame(&ctx, &mut state, vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(!state.command_palette.open);
        assert_eq!(state.style, AtomStyle::Wireframe);

        // It opens empty again, led by the command run last.
        frame(&ctx, &mut state, vec![key(Key::K, ctrl)]);
        assert_eq!(state.command_palette.query, "");
        assert_eq!(state.command_palette.found[0].label, "Wireframe");
        // The arrows go around the ends.
        let last = state.command_palette.found.len() - 1;
        frame(&ctx, &mut state, vec![key(Key::ArrowUp, Modifiers::NONE)]);
        assert_eq!(state.command_palette.picked, last);
        frame(&ctx, &mut state, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert_eq!(state.command_palette.picked, 0);
        // Its own key closes it, and so does Esc, which selects nothing then.
        frame(&ctx, &mut state, vec![key(Key::K, ctrl)]);
        assert!(!state.command_palette.open);
        frame(&ctx, &mut state, vec![key(Key::K, ctrl)]);
        frame(&ctx, &mut state, Vec::new());
        state.actions.clear();
        frame(&ctx, &mut state, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!state.command_palette.open && state.actions.is_empty());
    }

    #[test]
    fn a_short_list_leaves_room_for_the_next_one() {
        let ctx = Context::default();
        let mut state = state();
        state.command_palette.toggle();
        let mut height = |query: &str| {
            state.command_palette.query = query.into();
            for _ in 0..3 {
                frame(&ctx, &mut state, Vec::new());
            }
            let area = ctx.memory(|memory| memory.area_rect(Id::unique("command_palette")));
            area.unwrap().height()
        };
        let full = height("");
        assert!(full > ROWS as f32 * ROW_HEIGHT, "{full}");
        assert!(height("wireframe") < 0.5 * full);
        assert_eq!(height(""), full);
    }

    #[test]
    fn what_cannot_run_stays_open() {
        let ctx = Context::default();
        let mut state = state();
        state.command_palette.toggle();
        state.command_palette.query = "undo".into();
        frame(&ctx, &mut state, Vec::new());
        frame(&ctx, &mut state, vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(state.command_palette.open && state.actions.is_empty());
        state.edit.undo = Some("Move".into());
        frame(&ctx, &mut state, vec![key(Key::Enter, Modifiers::NONE)]);
        assert!(!state.command_palette.open);
        assert_eq!(state.actions, [Action::Undo]);
    }
}
