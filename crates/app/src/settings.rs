//! What the program remembers between runs, in one JSON file: shortcuts,
//! recent files, the window, the look of new structures and the size of the
//! interface. A run writes only the sections it changed over what the file
//! then holds, so that two windows open at once keep each other's changes.

use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

use crate::ui::{Look, projection_name, projection_named};

/// Files the Open Recent menu keeps.
pub const MAX_RECENT: usize = 12;

/// Sizes of the interface, against the system's.
pub const SCALES: [f32; 9] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.4, 1.6, 1.8, 2.0];

/// The sections of the file.
pub const SHORTCUTS: &str = "shortcuts";
pub const RECENT: &str = "recent";
pub const WINDOW: &str = "window";
const NEW_STRUCTURES: &str = "new_structures";
const INTERFACE: &str = "interface";

/// The files opened last, the newest first, and the folder of the newest.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    remember: bool,
    files: Vec<PathBuf>,
    folder: Option<PathBuf>,
    /// Opened in this run, the newest first.
    opened: Vec<PathBuf>,
    /// Taken off the list in this run.
    dropped: Vec<PathBuf>,
    /// The list was cleared in this run: the file's is not taken back.
    cleared: bool,
}

impl Default for Recent {
    fn default() -> Self {
        Self {
            remember: true,
            files: Vec::new(),
            folder: None,
            opened: Vec::new(),
            dropped: Vec::new(),
            cleared: false,
        }
    }
}

impl Recent {
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Where file dialogs start when no file is open.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty() && self.folder.is_none()
    }

    pub fn remembers(&self) -> bool {
        self.remember
    }

    /// Turns remembering on or off; off forgets what was kept.
    pub fn set_remembers(&mut self, remember: bool) {
        self.remember = remember;
        if !remember {
            self.clear();
        }
    }

    /// Puts a file opened or saved first.
    pub fn add(&mut self, path: &Path) {
        if !self.remember {
            return;
        }
        for list in [&mut self.files, &mut self.opened] {
            list.retain(|p| !same_file(p, path));
            list.insert(0, path.to_path_buf());
            list.truncate(MAX_RECENT);
        }
        self.dropped.retain(|p| !same_file(p, path));
        if let Some(folder) = path.parent().filter(|f| !f.as_os_str().is_empty()) {
            self.folder = Some(folder.to_path_buf());
        }
    }

    /// Takes a file that is gone off the list.
    pub fn drop(&mut self, path: &Path) {
        self.files.retain(|p| !same_file(p, path));
        self.opened.retain(|p| !same_file(p, path));
        self.dropped.push(path.to_path_buf());
    }

    pub fn clear(&mut self) {
        *self = Self { remember: self.remember, cleared: true, ..Self::default() };
    }

    fn to_json(&self) -> Value {
        let text = |p: &PathBuf| p.to_str().map(str::to_owned);
        json!({
            "remember": self.remember,
            "files": self.files.iter().filter_map(text).collect::<Vec<_>>(),
            "folder": self.folder.as_ref().and_then(text),
        })
    }

    fn from_json(saved: &Value) -> Self {
        let remember = saved["remember"].as_bool().unwrap_or(true);
        let files = saved["files"].as_array().into_iter().flatten();
        let mut recent = Self {
            remember,
            files: files.filter_map(Value::as_str).map(PathBuf::from).collect(),
            folder: saved["folder"].as_str().map(PathBuf::from),
            ..Self::default()
        };
        recent.files.truncate(MAX_RECENT);
        recent
    }

    /// Takes in the files another window opened since this run read `saved`,
    /// the section as the settings file now holds it.
    fn merge(&mut self, saved: &Value) {
        if self.cleared || !self.remember || !saved.is_object() {
            return;
        }
        let theirs = Self::from_json(saved);
        let mut files = self.opened.clone();
        let more = theirs
            .files
            .into_iter()
            .filter(|p| !self.opened.iter().chain(&self.dropped).any(|known| same_file(known, p)));
        files.extend(more);
        files.truncate(MAX_RECENT);
        self.files = files;
        if self.opened.is_empty() {
            self.folder = theirs.folder.or_else(|| self.folder.take());
        }
    }
}

/// `x` with the fewest digits that are read back as the same `x`: 1.1, not
/// 1.10000002384.
pub fn decimal(x: f32) -> f64 {
    x.to_string().parse().unwrap_or(f64::from(x))
}

/// Whether two paths name one file, as far as the names tell: Windows does
/// not tell letters' case apart.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

/// What is remembered and changed in the window, but for the shortcuts,
/// which are [`crate::ui::Keymap`]'s, and the window's own place.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub recent: Recent,
    /// Size of the interface against the system's.
    scale: f32,
    /// What new structures start with.
    pub look: Look,
    /// A file opened in a new tab takes the shown tab's look instead.
    pub copy_look: bool,
    /// The window opens again where it was closed, its panels as they were.
    pub keep_window: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent: Recent::default(),
            scale: 1.0,
            look: Look::default(),
            copy_look: false,
            keep_window: true,
        }
    }
}

impl Settings {
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(SCALES[0], SCALES[SCALES.len() - 1]);
    }

    /// The next larger (`1`) or smaller (`-1`) of [`SCALES`].
    pub fn next_scale(&self, by: i32) -> Option<f32> {
        let close = 1e-3;
        if by > 0 {
            SCALES.into_iter().find(|s| *s > self.scale + close)
        } else {
            SCALES.into_iter().rev().find(|s| *s < self.scale - close)
        }
    }

    pub fn step_scale(&mut self, by: i32) {
        if let Some(scale) = self.next_scale(by) {
            self.scale = scale;
        }
    }

    /// The sections of the file these make, but for the window's.
    pub fn to_json(&self) -> Vec<(&'static str, Value)> {
        let mut look = self.look.to_json();
        look.insert("projection".into(), projection_name(self.look.projection).into());
        vec![
            (RECENT, self.recent.to_json()),
            (NEW_STRUCTURES, json!({ "copy_shown_tab": self.copy_look, "look": look })),
            (INTERFACE, json!({ "scale": decimal(self.scale) })),
        ]
    }

    /// Reads the sections; what is missing or wrong is the default.
    pub fn from_json(file: &Value, notes: &mut Vec<String>) -> Self {
        let mut settings = Self { recent: Recent::from_json(&file[RECENT]), ..Self::default() };
        let new = &file[NEW_STRUCTURES];
        settings.copy_look = new["copy_shown_tab"].as_bool().unwrap_or(false);
        settings.look.read(&new["look"], notes);
        if let Some(projection) = projection_named(&new["look"]["projection"]) {
            settings.look.projection = projection;
        }
        if let Some(scale) = file[INTERFACE]["scale"].as_f64().filter(|s| s.is_finite()) {
            settings.set_scale(scale as f32);
        }
        settings.keep_window = file[WINDOW]["remember"].as_bool().unwrap_or(true);
        settings
    }
}

/// Where the settings are read and written.
#[derive(Debug, Default)]
pub struct Store {
    /// `None`: nothing is read or written.
    path: Option<PathBuf>,
    /// The sections as last read or written.
    known: Map<String, Value>,
}

impl Store {
    pub fn new(path: Option<PathBuf>) -> Self {
        Self { path, known: Map::new() }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Reads the file; an unreadable one is moved aside. `notes` takes what
    /// went wrong.
    pub fn load(&mut self, notes: &mut Vec<String>) -> Value {
        let Some(path) = &self.path else { return Value::Null };
        let file = match read(path, notes) {
            Ok(file) => file,
            Err(error) => {
                // A file that cannot be read is not written over either.
                notes.push(format!("{error:#}; settings are not kept in this run"));
                self.path = None;
                return Value::Null;
            }
        };
        self.known.clone_from(&file);
        Value::Object(file)
    }

    /// Takes `section` as it is now for what the file holds, so that only a
    /// later change is written.
    pub fn expect(&mut self, section: &str, value: Value) {
        self.known.insert(section.to_owned(), value);
    }

    fn is_changed(&self, section: &str, value: &Value) -> bool {
        self.path.is_some() && self.known.get(section) != Some(value)
    }

    /// Writes the sections that changed since they were last read or
    /// written, over what the file holds now. The recent files another
    /// window added are taken into `recent`.
    pub fn save(
        &mut self,
        mut sections: Vec<(&'static str, Value)>,
        recent: &mut Recent,
        notes: &mut Vec<String>,
    ) -> Result<()> {
        sections.retain(|(name, value)| self.is_changed(name, value));
        let Some(path) = self.path.as_deref().filter(|_| !sections.is_empty()) else {
            return Ok(());
        };
        let mut file = read(path, notes)?;
        for (name, value) in &mut sections {
            if *name == RECENT {
                recent.merge(file.get(RECENT).unwrap_or(&Value::Null));
                recent.cleared = false;
                *value = recent.to_json();
            }
            file.insert((*name).to_owned(), value.clone());
        }
        let text = serde_json::to_string_pretty(&file)? + "\n";
        write(path, &text).with_context(|| format!("could not write {}", path.display()))?;
        self.known.extend(sections.into_iter().map(|(name, value)| (name.to_owned(), value)));
        Ok(())
    }
}

/// The file's sections, empty if there is none. One that is not understood
/// is moved aside, never written over.
fn read(path: &Path, notes: &mut Vec<String>) -> Result<Map<String, Value>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("could not read {}", path.display()));
        }
    };
    // Notepad may start the file with a byte order mark.
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let why = match serde_json::from_slice(text) {
        Ok(Value::Object(file)) => return Ok(file),
        Ok(_) => "it is not a JSON object".to_owned(),
        Err(error) => error.to_string(),
    };
    let aside = free_name(path)?;
    fs::rename(path, &aside).with_context(|| format!("could not move {} aside", path.display()))?;
    notes.push(format!(
        "the settings in {} were not understood ({why}): the file is kept as {}, and the \
         defaults are used",
        path.display(),
        aside.file_name().unwrap_or_default().to_string_lossy()
    ));
    Ok(Map::new())
}

/// The first of `settings-unread.json`, `settings-unread-2.json`, … that is
/// free.
fn free_name(path: &Path) -> Result<PathBuf> {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let extension =
        path.extension().map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    (1..1000)
        .map(|n| match n {
            1 => path.with_file_name(format!("{stem}-unread{extension}")),
            n => path.with_file_name(format!("{stem}-unread-{n}{extension}")),
        })
        .find(|p| !p.exists())
        .with_context(|| format!("{} could not be read nor kept", path.display()))
}

/// Writes a file whole or not at all.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut name = path.file_name().map_or_else(OsString::new, OsString::from);
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// The settings file without one being named: `settings.json` next to the
/// program if it is there, else in the user's folder for settings.
pub fn usual_path() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().map(|exe| exe.with_file_name("settings.json"));
    beside.filter(|p| p.is_file()).or_else(|| user_path(|name| std::env::var_os(name)))
}

fn user_path(variable: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let folder =
        |name: &str| variable(name).map(PathBuf::from).filter(|folder| folder.is_absolute());
    let folder = if cfg!(windows) {
        folder("APPDATA")?.join("MERGEN3D")
    } else {
        folder("XDG_CONFIG_HOME")
            .or_else(|| Some(folder("HOME")?.join(".config")))?
            .join("mergen3d")
    };
    Some(folder.join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::AtomStyle;

    /// A folder of its own for one test, removed with it.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir()
                .join(format!("mergen3d-settings-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn store(&self) -> Store {
            Store::new(Some(self.0.join("settings.json")))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn load(store: &mut Store) -> Settings {
        let mut notes = Vec::new();
        let settings = Settings::from_json(&store.load(&mut notes), &mut notes);
        assert_eq!(notes, Vec::<String>::new());
        settings
    }

    fn save(store: &mut Store, settings: &mut Settings) {
        let sections = settings.to_json();
        store.save(sections, &mut settings.recent, &mut Vec::new()).unwrap();
    }

    #[test]
    fn settings_are_written_and_read_back() {
        let folder = Folder::new("roundtrip");
        let mut store = folder.store();
        let mut settings = load(&mut store);
        assert_eq!(settings, Settings::default());
        settings.recent.add(Path::new("/data/a.cif"));
        settings.recent.add(Path::new("/data/b.cif"));
        settings.recent.add(Path::new("/data/a.cif"));
        settings.set_scale(1.25);
        settings.look.style = AtomStyle::Stick;
        settings.look.projection = mergen3d_render::Projection::Orthographic;
        settings.copy_look = true;
        save(&mut store, &mut settings);
        let read = load(&mut folder.store());
        assert_eq!(read.recent.files(), [Path::new("/data/a.cif"), Path::new("/data/b.cif")]);
        assert_eq!(read.recent.folder(), Some(Path::new("/data")));
        assert_eq!((read.scale(), read.copy_look), (1.25, true));
        assert_eq!(read.look, settings.look);
    }

    #[test]
    fn a_run_writes_only_what_it_changed() {
        let folder = Folder::new("two-runs");
        let (mut first, mut second) = (folder.store(), folder.store());
        let (mut a, mut b) = (load(&mut first), load(&mut second));
        // The defaults count as read: nothing is written yet.
        for (store, settings) in [(&mut first, &a), (&mut second, &b)] {
            for (name, value) in settings.to_json() {
                store.expect(name, value);
            }
        }
        save(&mut first, &mut a);
        assert!(!first.path().unwrap().exists());
        a.set_scale(1.6);
        a.recent.add(Path::new("/data/a.cif"));
        save(&mut first, &mut a);
        b.copy_look = true;
        b.recent.add(Path::new("/other/b.cif"));
        save(&mut second, &mut b);
        let both = load(&mut folder.store());
        assert_eq!((both.scale(), both.copy_look), (1.6, true));
        assert_eq!(both.recent.files(), [Path::new("/other/b.cif"), Path::new("/data/a.cif")]);
        // Cleared means cleared, whatever the other window opened before.
        a.recent.clear();
        save(&mut first, &mut a);
        assert!(load(&mut folder.store()).recent.is_empty());
        // A section this version does not know stays.
        let path = first.path().unwrap().to_path_buf();
        let mut file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        file["later"] = json!([1, 2]);
        fs::write(&path, file.to_string()).unwrap();
        a.set_scale(2.0);
        save(&mut first, &mut a);
        let file: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            (&file["later"], file["interface"]["scale"].as_f64()),
            (&json!([1, 2]), Some(2.0))
        );
    }

    #[test]
    fn an_unreadable_file_is_kept_aside() {
        let folder = Folder::new("unreadable");
        fs::create_dir_all(&folder.0).unwrap();
        let path = folder.0.join("settings.json");
        for (i, text) in ["{ broken", "[1]"].into_iter().enumerate() {
            fs::write(&path, text).unwrap();
            let mut notes = Vec::new();
            assert_eq!(folder.store().load(&mut notes), json!({}));
            assert_eq!(notes.len(), 1);
            assert!(!path.exists());
            let name = ["settings-unread.json", "settings-unread-2.json"][i];
            assert!(notes[0].contains(name), "{}", notes[0]);
            assert_eq!(fs::read_to_string(folder.0.join(name)).unwrap(), text);
        }
        // Notepad's byte order mark is no reason.
        fs::write(&path, "\u{FEFF}{\"interface\": {\"scale\": 9}}").unwrap();
        assert_eq!(load(&mut folder.store()).scale(), 2.0);
        // A folder in its place cannot be read: nothing is kept.
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        let (mut store, mut notes) = (folder.store(), Vec::new());
        assert_eq!(store.load(&mut notes), Value::Null);
        assert!(store.path().is_none() && notes.len() == 1);
    }

    #[test]
    fn recent_files_are_few_and_can_be_forgotten() {
        let mut recent = Recent::default();
        for i in 0..20 {
            recent.add(&PathBuf::from(format!("/data/{i}.cif")));
        }
        assert_eq!(recent.files().len(), MAX_RECENT);
        assert_eq!(recent.files()[0], Path::new("/data/19.cif"));
        recent.drop(Path::new("/data/19.cif"));
        assert_eq!(recent.files()[0], Path::new("/data/18.cif"));
        // The file still lists it; it does not come back.
        recent.merge(&json!({ "files": ["/data/19.cif", "/data/3.cif"] }));
        assert!(!recent.files().contains(&PathBuf::from("/data/19.cif")));
        recent.set_remembers(false);
        recent.add(Path::new("/data/1.cif"));
        assert!(recent.is_empty());
        // Windows names one file by either case.
        let same = same_file(Path::new("C:/A.cif"), Path::new("c:/a.CIF"));
        assert_eq!(same, cfg!(windows));
    }

    #[test]
    fn numbers_are_short_and_exact() {
        assert_eq!(
            json!([decimal(1.1), decimal(0.12), decimal(2.0)]).to_string(),
            "[1.1,0.12,2.0]"
        );
        for x in [0.1_f32, 1.0 / 3.0, 16_777_216.0, 1.0e-7, f32::MIN_POSITIVE] {
            assert_eq!(decimal(x) as f32, x);
        }
    }

    #[test]
    fn the_interface_has_steps_of_size() {
        let mut settings = Settings::default();
        settings.step_scale(1);
        assert_eq!(settings.scale(), 1.1);
        for _ in 0..20 {
            settings.step_scale(1);
        }
        assert_eq!((settings.scale(), settings.next_scale(1)), (2.0, None));
        settings.set_scale(0.1);
        assert_eq!((settings.scale(), settings.next_scale(-1)), (0.8, None));
    }

    #[test]
    fn settings_live_in_the_users_folder() {
        let absolute = if cfg!(windows) { "C:\\Users\\me" } else { "/home/me" };
        let path = user_path(|_| Some(absolute.into())).unwrap();
        assert!(path.starts_with(absolute) && path.ends_with("settings.json"));
        assert_eq!(user_path(|_| None), None);
        assert_eq!(user_path(|_| Some("here".into())), None);
    }
}
