//! Every command of the interface in one table: what it is called, when it
//! can run and its default keys. The menus, the command palette, the
//! shortcuts and the tooltips that name them all read it.

use std::borrow::Cow;

use egui::{Atom, Button, Checkbox, RadioButton, Response, RichText, Ui};
use mergen3d_render::{Lighting, Projection, ViewPreset};

use super::shortcuts::Keymap;
use super::timeline::PlaybackAction;
use super::{
    Action, EditTool, LabelMode, PropertiesTab, SelectBy, Tab, Tool, UiState, edit, preferences,
};
use crate::scene::AtomStyle;
use crate::{analysis, diffraction};

/// When a command can be called. Two commands may share a key if their
/// contexts never hold at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Always,
    /// Outside edit mode.
    Viewing,
    /// In edit mode.
    Editing,
    /// While the playback strip shows.
    Playback,
}

impl Context {
    pub fn holds(self, state: &UiState) -> bool {
        match self {
            Context::Always => true,
            Context::Viewing => !state.edit.active,
            Context::Editing => state.edit.active,
            Context::Playback => state.timeline.is_some(),
        }
    }

    /// Whether both can hold at once.
    pub fn meets(self, other: Context) -> bool {
        !matches!(
            (self, other),
            (Context::Viewing, Context::Editing) | (Context::Editing, Context::Viewing)
        )
    }

    /// Where its keys work, for the shortcut editor.
    pub fn note(self) -> &'static str {
        match self {
            Context::Always => "",
            Context::Viewing => "outside edit mode",
            Context::Editing => "in edit mode",
            Context::Playback => "during playback",
        }
    }
}

/// Where the palette and the shortcut editor list a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    File,
    Edit,
    Select,
    View,
    Tool,
    Style,
    Objects,
    Utilities,
    Playback,
    EditMode,
    Panel,
    Help,
}

impl Group {
    pub fn name(self) -> &'static str {
        match self {
            Group::File => "File",
            Group::Edit => "Edit",
            Group::Select => "Select",
            Group::View => "View",
            Group::Tool => "Tool",
            Group::Style => "Style",
            Group::Objects => "Objects",
            Group::Utilities => "Utilities",
            Group::Playback => "Playback",
            Group::EditMode => "Edit mode",
            Group::Panel => "Panel",
            Group::Help => "Help",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    NewStructure,
    Open,
    OpenNeb,
    SaveProject,
    SaveProjectAs,
    SaveStructure,
    SaveVolume,
    ExportImage,
    RenderImage,
    ExportVideo,
    SaveTrajectory,
    NextTab,
    PreviousTab,
    CloseTab,
    ClearRecent,
    Exit,
    Undo,
    Redo,
    EditMode,
    StructureData,
    Transform,
    Preferences,
    Shortcuts,
    SelectAll,
    SelectNone,
    InvertSelection,
    SelectEquivalent,
    HideSelected,
    ShowHidden,
    Palette,
    View(Projection),
    /// One of [`ALONG`].
    Along(usize),
    Fit,
    PathTraced,
    CameraAnimation,
    Rulers,
    Continuous,
    ResetLayout,
    LargerInterface,
    SmallerInterface,
    ResetInterface,
    Tool(Tool),
    Style(AtomStyle),
    Light(Lighting),
    Labels(LabelMode),
    Show(Shown),
    Properties(PropertiesTab),
    Boundary,
    Bonds,
    Polyhedra,
    Planes,
    Vectors,
    Isosurfaces,
    Slices,
    VolumeRendering,
    Measurements,
    Orientation,
    AddPhase,
    Arithmetic,
    Integrals,
    Diffraction(diffraction::View),
    Analysis(analysis::View),
    Play,
    Step(i64),
    FirstFrame,
    LastFrame,
    CameraKey,
    EditTool(EditTool),
    MoveAtoms,
    TurnAtoms,
    DuplicateAtoms,
    DeleteAtoms,
    ChangeElement,
    AddElement,
    Panel(Tab),
    About,
}

/// What the Style & Objects panel shows or hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Atoms,
    Bonds,
    Cell,
    Polyhedra,
    Ellipsoids,
    Vectors,
    Isosurfaces,
    Volume,
}

/// View › View Along: each direction and the view it makes.
pub const ALONG: [(&str, ViewPreset); 6] = [
    ("a axis", ViewPreset::ALONG_A),
    ("b axis", ViewPreset::ALONG_B),
    ("c axis", ViewPreset::ALONG_C),
    ("-a axis", ViewPreset::Left),
    ("-b axis", ViewPreset::Front),
    ("-c axis", ViewPreset::Bottom),
];

/// A command as the table describes it.
#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub id: Cmd,
    /// What the settings file calls it; never changes.
    pub name: &'static str,
    pub group: Group,
    pub label: &'static str,
    /// What it does, where the label does not say.
    pub tip: &'static str,
    /// More words the palette finds it by.
    pub words: &'static str,
    pub context: Context,
    /// The keys it starts with, the first being the one menus print.
    pub keys: &'static [&'static str],
}

const fn cmd(id: Cmd, name: &'static str, group: Group, label: &'static str) -> Command {
    Command { id, name, group, label, tip: "", words: "", context: Context::Always, keys: &[] }
}

impl Command {
    const fn tip(self, tip: &'static str) -> Self {
        Self { tip, ..self }
    }

    const fn words(self, words: &'static str) -> Self {
        Self { words, ..self }
    }

    const fn when(self, context: Context) -> Self {
        Self { context, ..self }
    }

    const fn keys(self, keys: &'static [&'static str]) -> Self {
        Self { keys, ..self }
    }
}

const fn tool(
    tool: Tool,
    name: &'static str,
    words: &'static str,
    keys: &'static [&str],
) -> Command {
    cmd(Cmd::Tool(tool), name, Group::Tool, tool.name())
        .words(words)
        .when(Context::Viewing)
        .keys(keys)
}

const fn edit_tool(tool: EditTool, name: &'static str, label: &'static str) -> Command {
    cmd(Cmd::EditTool(tool), name, Group::EditMode, label).when(Context::Editing)
}

const fn panel(tab: Tab, name: &'static str, label: &'static str) -> Command {
    cmd(Cmd::Panel(tab), name, Group::Panel, label).words("show tab")
}

const fn show(what: Shown, name: &'static str, label: &'static str) -> Command {
    cmd(Cmd::Show(what), name, Group::Objects, label).words("hide display toggle")
}

const NEEDS_GRID: &str = "Open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file with a grid";
const NEEDS_CRYSTAL: &str = "Open a crystal: a structure with a periodic cell";
const NEEDS_ATOMS: &str = "Open a structure";
const NEEDS_TRAJECTORY: &str = "Open a trajectory";
const NEEDS_SELECTION: &str = "Select atoms first";

/// Every command, in the order the palette and the shortcut editor list
/// them.
pub static COMMANDS: &[Command] = &[
    cmd(Cmd::NewStructure, "new", Group::File, "New Structure...")
        .words("empty molecule crystal create")
        .keys(&["Ctrl+N"]),
    cmd(Cmd::Open, "open", Group::File, "Open...")
        .words("file load cif poscar xyz pdb trajectory project")
        .keys(&["Ctrl+O"]),
    cmd(Cmd::OpenNeb, "open-neb", Group::File, "Open NEB Folder...").tip(
        "A folder of VASP NEB images 00, 01, … (CONTCAR, else POSCAR in each) \
         opened as the frames of one trajectory",
    ),
    cmd(Cmd::SaveProject, "save-project", Group::File, "Save Project")
        .tip("Structures, phases and view in one .mergen file")
        .keys(&["Ctrl+S"]),
    cmd(Cmd::SaveProjectAs, "save-project-as", Group::File, "Save Project As..."),
    cmd(Cmd::SaveStructure, "save-structure", Group::File, "Save Structure As...")
        .words("export cif poscar xyz pdb sdf xsf")
        .keys(&["Ctrl+Shift+S"]),
    cmd(Cmd::SaveVolume, "save-volume", Group::File, "Save Volumetric Data As...")
        .words("export chgcar cube xsf"),
    cmd(Cmd::ExportImage, "export-image", Group::File, "Export Image...")
        .words("png tiff exr svg pdf picture screenshot save"),
    cmd(Cmd::RenderImage, "render-image", Group::File, "Render Image...")
        .tip("A path traced image: light, materials and samples")
        .words("ray trace picture"),
    cmd(Cmd::ExportVideo, "export-video", Group::File, "Export Video...")
        .tip("The trajectory's frames, or a camera animation, as an MP4, GIF or PNG sequence")
        .words("movie mp4 gif save"),
    cmd(Cmd::SaveTrajectory, "save-trajectory", Group::File, "Save Trajectory As...")
        .tip(
            "Frames of the open trajectory as an XDATCAR, extended XYZ, LAMMPS dump or ASE \
             trajectory",
        )
        .words("export xdatcar extxyz lammps traj"),
    cmd(Cmd::NextTab, "next-tab", Group::File, "Next Tab")
        .words("structure document switch")
        .keys(&["Ctrl+Tab", "Ctrl+PageDown"]),
    cmd(Cmd::PreviousTab, "previous-tab", Group::File, "Previous Tab")
        .words("structure document switch")
        .keys(&["Ctrl+Shift+Tab", "Ctrl+PageUp"]),
    cmd(Cmd::CloseTab, "close-tab", Group::File, "Close Tab")
        .words("structure document")
        .keys(&["Ctrl+W"]),
    cmd(Cmd::ClearRecent, "clear-recent", Group::File, "Clear Recent Files")
        .tip("Forget the files opened and the last folder")
        .words("forget history"),
    cmd(Cmd::Exit, "exit", Group::File, "Exit").words("quit close program"),
    // Edit.
    cmd(Cmd::Undo, "undo", Group::Edit, "Undo").keys(&["Ctrl+Z"]),
    cmd(Cmd::Redo, "redo", Group::Edit, "Redo").keys(&["Ctrl+Y", "Ctrl+Shift+Z"]),
    cmd(Cmd::EditMode, "edit-mode", Group::Edit, "Edit Mode")
        .tip("Move, turn, add and delete atoms in the 3D view")
        .words("edit data leave view mode")
        .keys(&["Tab"]),
    cmd(Cmd::StructureData, "structure-data", Group::Edit, "Edit Data...")
        .tip("Cell, space group and sites as numbers")
        .words("structure data table coordinates lattice parameters"),
    cmd(Cmd::Transform, "transform", Group::Edit, "Transform...")
        .tip("Supercell, cell matrix, Niggli or standard cell, strain, doping, slab, interface")
        .words("vacancy substitute surface primitive conventional"),
    cmd(Cmd::Preferences, "preferences", Group::Edit, "Preferences...")
        .words("settings options scale recent")
        .keys(&["Ctrl+Comma"]),
    // Selecting and hiding.
    cmd(Cmd::SelectAll, "select-all", Group::Select, "Select All").keys(&["Ctrl+A"]),
    cmd(Cmd::SelectNone, "select-none", Group::Select, "Select None")
        .words("deselect clear")
        .keys(&["Esc"]),
    cmd(Cmd::InvertSelection, "invert-selection", Group::Select, "Invert Selection")
        .keys(&["Ctrl+I"]),
    cmd(Cmd::SelectEquivalent, "select-equivalent", Group::Select, "Equivalent Atoms")
        .tip("Atoms equivalent by symmetry to a selected one")
        .words("select symmetry"),
    cmd(Cmd::HideSelected, "hide-selected", Group::Select, "Hide Selected").keys(&["Ctrl+H"]),
    cmd(Cmd::ShowHidden, "show-hidden", Group::Select, "Show Hidden")
        .words("unhide all")
        .keys(&["Ctrl+Shift+H"]),
    // View.
    cmd(Cmd::Palette, "palette", Group::View, "Command Palette")
        .tip("Find and run any command")
        .words("search")
        .keys(&["Ctrl+K"]),
    cmd(Cmd::View(Projection::Perspective), "perspective", Group::View, "Perspective")
        .words("projection camera"),
    cmd(Cmd::View(Projection::Orthographic), "orthographic", Group::View, "Orthographic")
        .words("projection camera parallel"),
    cmd(Cmd::Along(0), "along-a", Group::View, "View Along a").words("axis camera"),
    cmd(Cmd::Along(1), "along-b", Group::View, "View Along b").words("axis camera"),
    cmd(Cmd::Along(2), "along-c", Group::View, "View Along c").words("axis camera"),
    cmd(Cmd::Along(3), "along-minus-a", Group::View, "View Along -a").words("axis camera"),
    cmd(Cmd::Along(4), "along-minus-b", Group::View, "View Along -b").words("axis camera"),
    cmd(Cmd::Along(5), "along-minus-c", Group::View, "View Along -c").words("axis camera"),
    cmd(Cmd::Fit, "fit", Group::View, "Fit to Window")
        .words("zoom reset camera center")
        .keys(&["Home"]),
    cmd(Cmd::PathTraced, "path-traced", Group::View, "Path Traced View")
        .tip("Path trace the 3D view: real shadows, reflections and glass")
        .words("render ray trace"),
    cmd(Cmd::CameraAnimation, "camera-animation", Group::View, "Camera Animation")
        .tip("A timeline for camera keys and a turntable, for a video of the view"),
    cmd(Cmd::Rulers, "rulers", Group::View, "Rulers"),
    cmd(Cmd::Continuous, "continuous-redraw", Group::View, "Continuous Redraw")
        .tip("Redraw every frame to measure FPS"),
    cmd(Cmd::ResetLayout, "reset-layout", Group::View, "Reset Layout").words("panels tabs"),
    cmd(Cmd::LargerInterface, "larger-interface", Group::View, "Larger Interface")
        .words("zoom scale text size")
        .keys(&["Ctrl+Plus", "Ctrl+Equals", "Ctrl+Shift+Plus"]),
    cmd(Cmd::SmallerInterface, "smaller-interface", Group::View, "Smaller Interface")
        .words("zoom scale text size")
        .keys(&["Ctrl+Minus"]),
    cmd(Cmd::ResetInterface, "reset-interface", Group::View, "Interface at 100 %")
        .words("zoom scale text size reset")
        .keys(&["Ctrl+0"]),
    // Tools of the left strip.
    tool(Tool::Rotate, "tool-rotate", "orbit mouse", &["R"]),
    tool(Tool::Magnify, "tool-magnify", "zoom mouse", &["Z"]),
    tool(Tool::Translate, "tool-translate", "pan move mouse", &["T"]),
    tool(Tool::Select, "tool-select", "box lasso mouse", &["S"]),
    tool(Tool::Distance, "tool-distance", "measure length bond", &["D"]),
    tool(Tool::Angle, "tool-angle", "measure", &["A"]),
    tool(Tool::Dihedral, "tool-dihedral", "measure torsion", &["E"]),
    tool(Tool::Hide, "tool-hide", "atoms mouse", &["H"]),
    // Drawing styles, light and labels.
    cmd(Cmd::Style(AtomStyle::BallAndStick), "style-ball", Group::Style, "Ball & Stick")
        .words("and")
        .keys(&["1"]),
    cmd(Cmd::Style(AtomStyle::SpaceFilling), "style-space", Group::Style, "Space Filling")
        .words("cpk van der waals")
        .keys(&["2"]),
    cmd(Cmd::Style(AtomStyle::Polyhedral), "style-poly", Group::Style, "Polyhedral")
        .words("polyhedra")
        .keys(&["3"]),
    cmd(Cmd::Style(AtomStyle::Wireframe), "style-wire", Group::Style, "Wireframe")
        .words("lines")
        .keys(&["4"]),
    cmd(Cmd::Style(AtomStyle::Stick), "style-stick", Group::Style, "Stick")
        .words("licorice")
        .keys(&["5"]),
    cmd(Cmd::Light(Lighting::Realistic), "light-realistic", Group::Style, "Realistic Lighting"),
    cmd(Cmd::Light(Lighting::Classic), "light-classic", Group::Style, "Classic Lighting"),
    cmd(Cmd::Light(Lighting::Stylized), "light-stylized", Group::Style, "Stylized Lighting")
        .words("toon pastel"),
    cmd(Cmd::Labels(LabelMode::Off), "labels-off", Group::Style, "No Labels").words("names off"),
    cmd(Cmd::Labels(LabelMode::Selected), "labels-selected", Group::Style, "Label Selected Atoms")
        .words("names labels"),
    cmd(Cmd::Labels(LabelMode::All), "labels-all", Group::Style, "Label All Atoms")
        .words("names labels"),
    // Objects.
    show(Shown::Atoms, "show-atoms", "Show Atoms"),
    show(Shown::Bonds, "show-bonds", "Show Bonds"),
    show(Shown::Cell, "show-cell", "Show Unit Cell"),
    show(Shown::Polyhedra, "show-polyhedra", "Show Polyhedra"),
    show(Shown::Ellipsoids, "show-ellipsoids", "Show Ellipsoids"),
    show(Shown::Vectors, "show-vectors", "Show Vectors"),
    show(Shown::Isosurfaces, "show-isosurfaces", "Show Isosurfaces"),
    show(Shown::Volume, "show-volume", "Show Volume Rendering"),
    cmd(Cmd::Properties(PropertiesTab::General), "properties", Group::Objects, "Properties...")
        .words("general lighting background shading"),
    cmd(
        Cmd::Properties(PropertiesTab::Atoms),
        "atom-properties",
        Group::Objects,
        "Atom Properties...",
    )
    .words("colors radius element size"),
    cmd(
        Cmd::Properties(PropertiesTab::Bonds),
        "bond-properties",
        Group::Objects,
        "Bond Properties...",
    )
    .words("radius style"),
    cmd(Cmd::Boundary, "boundary", Group::Objects, "Boundary...").words("cells range supercell"),
    cmd(Cmd::Bonds, "bonds", Group::Objects, "Bonds...").words("search distance hydrogen"),
    cmd(Cmd::Polyhedra, "polyhedra", Group::Objects, "Polyhedra...").words("centers"),
    cmd(Cmd::Planes, "planes", Group::Objects, "Lattice Planes...").words("hkl miller"),
    cmd(Cmd::Vectors, "vectors", Group::Objects, "Vectors...").words("arrows forces moments"),
    cmd(Cmd::Isosurfaces, "isosurfaces", Group::Objects, "Isosurfaces...")
        .words("density levels volumetric"),
    cmd(Cmd::Slices, "slices", Group::Objects, "Slices...").words("plane contours volumetric"),
    cmd(Cmd::VolumeRendering, "volume-rendering", Group::Objects, "Volume Rendering...")
        .words("density cloud volumetric"),
    cmd(Cmd::Measurements, "measurements", Group::Objects, "Measurements...")
        .words("distance angle dihedral"),
    cmd(Cmd::Orientation, "orientation", Group::Objects, "Orientation...")
        .words("direction view uvw hkl"),
    cmd(Cmd::AddPhase, "add-phase", Group::Objects, "Add Phase...")
        .tip("Draw another structure over this one, with its own placement, style and boundary")
        .words("overlay structure"),
    // Utilities.
    cmd(Cmd::Arithmetic, "arithmetic", Group::Utilities, "Volume Arithmetic...")
        .tip("New fields from a formula over the data and other files, such as A - B - C")
        .words("charge difference density"),
    cmd(Cmd::Integrals, "integrals", Group::Utilities, "Sphere Integrals...")
        .tip("Charge, moment or any field summed over spheres around atoms or a point"),
    cmd(
        Cmd::Diffraction(diffraction::View::Powder),
        "powder",
        Group::Utilities,
        "Powder Diffraction Pattern...",
    )
    .tip("X-ray and neutron powder patterns, the peak table and a measured overlay")
    .words("xrd peaks"),
    cmd(
        Cmd::Diffraction(diffraction::View::Electron),
        "electron",
        Group::Utilities,
        "Electron Diffraction...",
    )
    .tip("The spots of a zone axis, kinematically (SAED)")
    .words("saed tem"),
    cmd(
        Cmd::Analysis(analysis::View::Sites),
        "coordination",
        Group::Utilities,
        "Coordination & Bond Valence...",
    )
    .tip("Each site's neighbours, bond-valence sum, oxidation state and polyhedron distortion")
    .words("bvs and"),
    cmd(Cmd::Analysis(analysis::View::Rdf), "rdf", Group::Utilities, "Radial Distribution...")
        .tip("Partial and total g(r), and running coordination numbers")
        .words("rdf pair"),
    cmd(
        Cmd::Analysis(analysis::View::Wulff),
        "wulff",
        Group::Utilities,
        "Crystal Shape (Wulff)...",
    )
    .tip("The equilibrium shape from surface energies of face families")
    .words("morphology"),
    cmd(
        Cmd::Analysis(analysis::View::Md),
        "molecular-dynamics",
        Group::Utilities,
        "Molecular Dynamics...",
    )
    .tip(
        "Energy, temperature, distances and bond lengths against time, mean squared \
         displacement and the radial distribution averaged over the run",
    )
    .words("md msd diffusion trajectory"),
    // Playback.
    cmd(Cmd::Play, "play", Group::Playback, "Play or Pause")
        .words("stop start trajectory")
        .when(Context::Playback)
        .keys(&["Space"]),
    cmd(Cmd::Step(-1), "previous-frame", Group::Playback, "Previous Frame")
        .words("step back")
        .when(Context::Playback)
        .keys(&["Left"]),
    cmd(Cmd::Step(1), "next-frame", Group::Playback, "Next Frame")
        .words("step forward")
        .when(Context::Playback)
        .keys(&["Right"]),
    cmd(Cmd::Step(-10), "back-10-frames", Group::Playback, "Back 10 Frames")
        .words("step")
        .when(Context::Playback)
        .keys(&["Shift+Left"]),
    cmd(Cmd::Step(10), "forward-10-frames", Group::Playback, "Forward 10 Frames")
        .words("step")
        .when(Context::Playback)
        .keys(&["Shift+Right"]),
    cmd(Cmd::FirstFrame, "first-frame", Group::Playback, "First Frame")
        .words("start")
        .when(Context::Playback),
    cmd(Cmd::LastFrame, "last-frame", Group::Playback, "Last Frame")
        .words("end")
        .when(Context::Playback),
    cmd(Cmd::CameraKey, "camera-key", Group::Playback, "Keep View as Camera Key")
        .words("animation")
        .when(Context::Playback)
        .keys(&["K"]),
    // Edit mode.
    edit_tool(EditTool::Select, "edit-tool-select", "Select Tool"),
    edit_tool(EditTool::Move, "edit-tool-move", "Move Tool"),
    edit_tool(EditTool::Turn, "edit-tool-turn", "Turn Tool"),
    edit_tool(EditTool::Add, "edit-tool-add", "Add Tool"),
    edit_tool(EditTool::Adsorb, "edit-tool-adsorb", "Adsorb Tool"),
    cmd(Cmd::MoveAtoms, "move-atoms", Group::EditMode, "Move Atoms")
        .tip("The selected atoms follow the mouse; X Y Z or A B C hold them to an axis")
        .words("grab translate")
        .when(Context::Editing)
        .keys(&["G"]),
    cmd(Cmd::TurnAtoms, "turn-atoms", Group::EditMode, "Turn Atoms")
        .tip("The selected atoms turn with the mouse; X Y Z or A B C pick the axis")
        .words("rotate")
        .when(Context::Editing)
        .keys(&["R"]),
    cmd(Cmd::DuplicateAtoms, "duplicate-atoms", Group::EditMode, "Duplicate Atoms")
        .words("copy")
        .when(Context::Editing)
        .keys(&["Shift+D"]),
    cmd(Cmd::DeleteAtoms, "delete-atoms", Group::EditMode, "Delete Atoms")
        .words("remove")
        .when(Context::Editing)
        .keys(&["X", "Delete"]),
    cmd(Cmd::ChangeElement, "change-element", Group::EditMode, "Change Element...")
        .words("substitute periodic table")
        .when(Context::Editing)
        .keys(&["E"]),
    cmd(Cmd::AddElement, "add-element", Group::EditMode, "Element to Add...")
        .words("periodic table atom")
        .when(Context::Editing)
        .keys(&["Shift+A"]),
    // Panels.
    panel(Tab::Objects, "panel-objects", "Style & Objects"),
    panel(Tab::Output, "panel-output", "Output"),
    panel(Tab::Atoms, "panel-atoms", "Atoms"),
    panel(Tab::Summary, "panel-summary", "Summary"),
    panel(Tab::Symmetry, "panel-symmetry", "Symmetry"),
    panel(Tab::Map, "panel-map", "2D Map"),
    panel(Tab::Diffraction, "panel-diffraction", "Diffraction"),
    panel(Tab::Analysis, "panel-analysis", "Analysis"),
    panel(Tab::Modes, "panel-modes", "Modes"),
    panel(Tab::Calculation, "panel-calculation", "Calculation"),
    panel(Tab::Log, "panel-log", "Log"),
    cmd(Cmd::Shortcuts, "shortcuts", Group::Help, "Keyboard Shortcuts...")
        .tip("See and change every shortcut")
        .words("keys bindings"),
    cmd(Cmd::About, "about", Group::Help, "About MERGEN3D").words("version license"),
];

impl Cmd {
    /// Its place in [`COMMANDS`].
    pub fn index(self) -> usize {
        COMMANDS.iter().position(|c| c.id == self).expect("every command is in the table")
    }

    pub fn info(self) -> &'static Command {
        &COMMANDS[self.index()]
    }

    /// The command the settings file calls `name`.
    pub fn named(name: &str) -> Option<Cmd> {
        COMMANDS.iter().find(|c| c.name == name).map(|c| c.id)
    }

    /// Its name now: Undo and Redo say what they would do.
    pub fn label(self, state: &UiState) -> Cow<'static, str> {
        let what = match self {
            Cmd::Undo => &state.edit.undo,
            Cmd::Redo => &state.edit.redo,
            _ => &None,
        };
        let label = self.info().label;
        match what {
            Some(what) => format!("{label} {what}").into(),
            None => label.into(),
        }
    }

    /// Whether what it switches is on, if it switches something.
    pub fn checked(self, state: &UiState) -> Option<bool> {
        Some(match self {
            Cmd::EditMode => state.edit.active,
            Cmd::View(projection) => state.camera.projection == projection,
            Cmd::PathTraced => state.path_traced,
            Cmd::CameraAnimation => state.camera_clock.is_some(),
            Cmd::Rulers => state.show_rulers,
            Cmd::Continuous => state.continuous,
            Cmd::Tool(tool) => state.tool == tool,
            Cmd::Style(style) => state.style == style,
            Cmd::Light(lighting) => state.lighting == lighting,
            Cmd::Labels(mode) => state.labels == mode,
            Cmd::EditTool(tool) => state.edit.tool == tool,
            Cmd::Show(what) => *shown(what, state),
            _ => return None,
        })
    }

    /// Whether it picks one of several, rather than switching on and off.
    fn is_choice(self) -> bool {
        matches!(
            self,
            Cmd::View(_)
                | Cmd::Tool(_)
                | Cmd::Style(_)
                | Cmd::Light(_)
                | Cmd::Labels(_)
                | Cmd::EditTool(_)
        )
    }

    /// Why it cannot run now, if it cannot.
    pub fn why_not(self, state: &UiState) -> Option<Cow<'static, str>> {
        if !self.info().context.holds(state) {
            return Some(match self.info().context {
                Context::Viewing => "Leave edit mode first".into(),
                Context::Editing => "Only in edit mode".into(),
                Context::Playback => "Open a trajectory, or start a camera animation".into(),
                Context::Always => unreachable!("always holds"),
            });
        }
        let trajectory = state.timeline.as_ref().is_some_and(|t| !t.camera_only);
        let selected = state.edit.count > 0;
        let (can, why) = match self {
            Cmd::SaveVolume => (state.volume.is_some(), "The open file has no volumetric data"),
            Cmd::SaveTrajectory => (trajectory, "No trajectory is open"),
            Cmd::NextTab | Cmd::PreviousTab | Cmd::CloseTab => {
                if let Some(why) = &state.documents_locked {
                    return Some(why.clone().into());
                }
                (state.documents.len() > 1, "Only one structure is open")
            }
            Cmd::ClearRecent => (!state.settings.recent.is_empty(), "No files are remembered"),
            Cmd::Undo => (state.edit.undo.is_some(), "Nothing to undo"),
            Cmd::Redo => (state.edit.redo.is_some(), "Nothing to redo"),
            Cmd::SelectEquivalent | Cmd::HideSelected => {
                (state.status.selected > 0, NEEDS_SELECTION)
            }
            Cmd::CameraAnimation => (!trajectory, "The trajectory's strip takes the camera keys"),
            Cmd::LargerInterface => {
                (state.settings.next_scale(1).is_some(), "The interface is at its largest")
            }
            Cmd::SmallerInterface => {
                (state.settings.next_scale(-1).is_some(), "The interface is at its smallest")
            }
            Cmd::Planes => (state.built.periodic, NEEDS_CRYSTAL),
            Cmd::Show(Shown::Ellipsoids) => {
                (state.built.displacements, "The file gives no displacement parameters")
            }
            Cmd::Show(Shown::Vectors) => (
                !state.built.vector_columns.is_empty() || !state.manual_vectors.is_empty(),
                "No per-atom vectors: set some in Objects › Vectors",
            ),
            Cmd::Show(Shown::Isosurfaces | Shown::Volume)
            | Cmd::Isosurfaces
            | Cmd::Slices
            | Cmd::VolumeRendering
            | Cmd::Arithmetic
            | Cmd::Integrals => (state.volume.is_some(), NEEDS_GRID),
            Cmd::AddPhase => (state.busy.is_none(), "Wait for the current job to finish"),
            Cmd::Diffraction(_) | Cmd::Analysis(analysis::View::Wulff) => {
                (state.diffraction.has_crystal(), NEEDS_CRYSTAL)
            }
            Cmd::Analysis(analysis::View::Sites | analysis::View::Rdf) => {
                (state.analysis.sites.has_atoms(), NEEDS_ATOMS)
            }
            Cmd::Analysis(analysis::View::Md) => (state.analysis.md.has_source(), NEEDS_TRAJECTORY),
            Cmd::MoveAtoms
            | Cmd::TurnAtoms
            | Cmd::DuplicateAtoms
            | Cmd::DeleteAtoms
            | Cmd::ChangeElement => (selected, NEEDS_SELECTION),
            _ => (true, ""),
        };
        (!can).then(|| why.into())
    }

    /// Whether its keys still work while atoms are being moved or turned.
    pub fn works_in_drag(self) -> bool {
        matches!(
            self,
            Cmd::NewStructure
                | Cmd::Open
                | Cmd::SaveProject
                | Cmd::SaveStructure
                | Cmd::NextTab
                | Cmd::PreviousTab
                | Cmd::CloseTab
                | Cmd::Undo
                | Cmd::Redo
                | Cmd::EditMode
                | Cmd::Palette
        )
    }

    /// Whether holding its keys down runs it again and again.
    pub fn repeats(self) -> bool {
        matches!(
            self,
            Cmd::Undo
                | Cmd::Redo
                | Cmd::NextTab
                | Cmd::PreviousTab
                | Cmd::Step(_)
                | Cmd::LargerInterface
                | Cmd::SmallerInterface
        )
    }

    pub fn run(self, state: &mut UiState, now: f64) {
        let push = |state: &mut UiState, action| state.actions.push(action);
        match self {
            Cmd::NewStructure => state.data.new.open = true,
            Cmd::Open => push(state, Action::OpenDialog),
            Cmd::OpenNeb => push(state, Action::OpenNebDialog),
            Cmd::SaveProject => push(state, Action::SaveProject),
            Cmd::SaveProjectAs => push(state, Action::SaveProjectAs),
            Cmd::SaveStructure => push(state, Action::SaveAsDialog),
            Cmd::SaveVolume => push(state, Action::SaveVolumeDialog),
            Cmd::ExportImage => state.open_export(),
            Cmd::RenderImage => state.windows.render = true,
            Cmd::ExportVideo => state.open_video(),
            Cmd::SaveTrajectory => state.windows.save_trajectory = true,
            Cmd::NextTab | Cmd::PreviousTab => {
                let count = state.documents.len().max(1);
                let by = if self == Cmd::NextTab { 1 } else { count - 1 };
                let index = (state.active_document + by) % count;
                push(state, Action::SwitchDocument(index));
            }
            Cmd::CloseTab => push(state, Action::CloseDocument(state.active_document)),
            Cmd::ClearRecent => {
                state.settings.recent.clear();
                state.status.message = "Recent files cleared".into();
            }
            Cmd::Exit => push(state, Action::Quit),
            Cmd::Undo => push(state, Action::Undo),
            Cmd::Redo => push(state, Action::Redo),
            Cmd::EditMode => edit::toggle(state),
            Cmd::StructureData => state.data.open = true,
            Cmd::Transform => state.transform.open = true,
            Cmd::Preferences => state.preferences.open = true,
            Cmd::Shortcuts => {
                state.preferences.open = true;
                state.preferences.page = preferences::Page::Shortcuts;
            }
            Cmd::SelectAll => push(state, Action::SelectAll),
            Cmd::SelectNone => push(state, Action::SelectNone),
            Cmd::InvertSelection => push(state, Action::InvertSelection),
            Cmd::SelectEquivalent => push(state, Action::SelectBy(SelectBy::Equivalent)),
            Cmd::HideSelected => push(state, Action::HideSelected),
            Cmd::ShowHidden => push(state, Action::ShowAll),
            Cmd::Palette => state.command_palette.toggle(),
            Cmd::View(projection) => super::set_projection(state, projection),
            Cmd::Along(i) => state.view_preset(now, ALONG[i].1),
            Cmd::Fit => state.fit_view(now),
            Cmd::PathTraced => {
                state.path_traced = !state.path_traced;
                if state.path_traced {
                    state.windows.render = true;
                }
            }
            Cmd::CameraAnimation => state.toggle_camera_animation(),
            Cmd::Rulers => state.show_rulers = !state.show_rulers,
            Cmd::Continuous => state.continuous = !state.continuous,
            Cmd::ResetLayout => push(state, Action::ResetLayout),
            Cmd::LargerInterface => state.settings.step_scale(1),
            Cmd::SmallerInterface => state.settings.step_scale(-1),
            Cmd::ResetInterface => state.settings.set_scale(1.0),
            Cmd::Tool(tool) => state.set_tool(tool),
            Cmd::Style(style) => state.set_style(style),
            Cmd::Light(lighting) => {
                if state.lighting != lighting {
                    state.set_lighting(lighting);
                }
            }
            Cmd::Labels(mode) => {
                if state.labels != mode {
                    state.labels = mode;
                    push(state, Action::LabelsChanged);
                }
            }
            Cmd::Show(what) => toggle_shown(what, state),
            Cmd::Properties(tab) => {
                state.windows.properties = true;
                state.windows.properties_tab = tab;
            }
            Cmd::Boundary => state.windows.boundary = true,
            Cmd::Bonds => state.windows.bonds = true,
            Cmd::Polyhedra => state.windows.polyhedra = true,
            Cmd::Planes => state.windows.planes = true,
            Cmd::Vectors => state.windows.vectors = true,
            Cmd::Isosurfaces => state.windows.isosurfaces = true,
            Cmd::Slices => state.windows.slices = true,
            Cmd::VolumeRendering => state.windows.volume_render = true,
            Cmd::Measurements => state.windows.measurements = true,
            Cmd::Orientation => state.windows.orientation = true,
            Cmd::AddPhase => push(state, Action::AddPhaseDialog),
            Cmd::Arithmetic => state.windows.arithmetic = true,
            Cmd::Integrals => state.windows.integrals = true,
            Cmd::Diffraction(view) => push(state, Action::ShowDiffraction(view)),
            Cmd::Analysis(view) => push(state, Action::ShowAnalysis(view)),
            Cmd::Play => push(state, Action::Playback(PlaybackAction::Toggle)),
            Cmd::Step(by) => push(state, Action::Playback(PlaybackAction::Step(by))),
            Cmd::FirstFrame => push(state, Action::Playback(PlaybackAction::Seek(0))),
            Cmd::LastFrame => {
                let last = state.timeline.as_ref().map_or(0, |t| t.frames.saturating_sub(1));
                push(state, Action::Playback(PlaybackAction::Seek(last)));
            }
            Cmd::CameraKey => state.add_camera_key(),
            Cmd::EditTool(tool) => state.edit.tool = tool,
            Cmd::MoveAtoms => state.edit.start(edit::Kind::Move),
            Cmd::TurnAtoms => state.edit.start(edit::Kind::Turn),
            Cmd::DuplicateAtoms => push(state, Action::DuplicateAtoms),
            Cmd::DeleteAtoms => push(state, Action::DeleteAtoms),
            Cmd::ChangeElement => state.edit.table = Some(edit::TableFor::Change),
            Cmd::AddElement => state.edit.table = Some(edit::TableFor::Add),
            Cmd::Panel(tab) => push(state, Action::ShowPanel(tab)),
            Cmd::About => state.windows.about = true,
        }
    }
}

fn shown(what: Shown, state: &UiState) -> &bool {
    match what {
        Shown::Atoms => &state.show_models,
        Shown::Bonds => &state.show_bonds,
        Shown::Cell => &state.show_cell,
        Shown::Polyhedra => &state.show_polyhedra,
        Shown::Ellipsoids => &state.ellipsoids.show,
        Shown::Vectors => &state.vectors.show,
        Shown::Isosurfaces => &state.isosurfaces.show,
        Shown::Volume => &state.volume_render.show,
    }
}

fn toggle_shown(what: Shown, state: &mut UiState) {
    let (value, action) = match what {
        Shown::Atoms => (&mut state.show_models, None),
        Shown::Bonds => (&mut state.show_bonds, None),
        Shown::Cell => (&mut state.show_cell, Some(Action::LinesChanged)),
        Shown::Polyhedra => (&mut state.show_polyhedra, Some(Action::PolyhedraChanged)),
        Shown::Ellipsoids => (&mut state.ellipsoids.show, Some(Action::EllipsoidsChanged)),
        Shown::Vectors => (&mut state.vectors.show, Some(Action::VectorsChanged)),
        Shown::Isosurfaces => (&mut state.isosurfaces.show, Some(Action::IsosurfacesChanged)),
        Shown::Volume => (&mut state.volume_render.show, Some(Action::VolumeRenderChanged)),
    };
    *value = !*value;
    state.actions.extend(action);
}

/// A menu's item for a command: its name, keys and whether it is on; dimmed
/// with the reason while it cannot run. A click runs it.
pub fn item(ui: &mut Ui, state: &mut UiState, now: f64, command: Cmd) -> Response {
    item_called(ui, state, now, command, command.label(state))
}

/// [`item`] under another name.
pub fn item_called(
    ui: &mut Ui,
    state: &mut UiState,
    now: f64,
    command: Cmd,
    label: Cow<'static, str>,
) -> Response {
    let why = command.why_not(state);
    let keys = state.keymap.text(command);
    let enabled = why.is_none();
    let response = match command.checked(state) {
        Some(mut on) => {
            let keys = RichText::new(keys).weak();
            let content = (label.into_owned(), Atom::grow(), keys);
            if command.is_choice() {
                ui.add_enabled(enabled, RadioButton::new(on, content))
            } else {
                ui.add_enabled(enabled, Checkbox::new(&mut on, content))
            }
        }
        None => {
            let mut button = Button::new(label.into_owned());
            if !keys.is_empty() {
                button = button.shortcut_text(keys);
            }
            ui.add_enabled(enabled, button)
        }
    };
    if response.clicked() {
        command.run(state, now);
    }
    let response = match command.info().tip {
        "" => response,
        tip => response.on_hover_text(tip),
    };
    match why {
        Some(why) => response.on_disabled_hover_text(why),
        None => response,
    }
}

/// `text` with the command's first key after it, for a tooltip.
pub fn tip(keymap: &Keymap, command: Cmd, text: &str) -> String {
    match keymap.text(command).as_str() {
        "" => text.to_owned(),
        keys => format!("{text} ({keys})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::LogBuffer;

    fn state() -> UiState {
        UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new())
    }

    #[test]
    fn every_command_is_listed_once_under_its_own_name() {
        for (i, a) in COMMANDS.iter().enumerate() {
            assert_eq!(a.id.index(), i, "{} twice", a.name);
            assert_eq!(Cmd::named(a.name), Some(a.id));
            assert!(
                a.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            );
            for b in &COMMANDS[i + 1..] {
                // The palette shows the group and the label: together they
                // tell every command apart.
                assert!((a.group, a.label) != (b.group, b.label), "{} and {}", a.name, b.name);
            }
        }
        // Every tool, style, light, label mode and panel has a command.
        for tool in Tool::ALL {
            Cmd::Tool(tool).index();
        }
        for tool in EditTool::ALL {
            Cmd::EditTool(tool).index();
        }
        for (_, style) in super::super::panels::STYLES {
            Cmd::Style(style).index();
        }
        for lighting in Lighting::ALL {
            Cmd::Light(lighting).index();
        }
        for mode in [LabelMode::Off, LabelMode::Selected, LabelMode::All] {
            Cmd::Labels(mode).index();
        }
        for tab in Tab::ALL.into_iter().filter(|t| *t != Tab::Viewport) {
            Cmd::Panel(tab).index();
        }
        for (i, along) in ALONG.iter().enumerate() {
            assert!(Cmd::Along(i).info().label.ends_with(along.0.trim_end_matches(" axis")));
        }
    }

    #[test]
    fn commands_say_why_they_cannot_run() {
        let mut state = state();
        assert_eq!(Cmd::Undo.why_not(&state).as_deref(), Some("Nothing to undo"));
        assert_eq!(Cmd::Isosurfaces.why_not(&state).as_deref(), Some(NEEDS_GRID));
        assert_eq!(Cmd::DeleteAtoms.why_not(&state).as_deref(), Some("Only in edit mode"));
        assert!(Cmd::Play.why_not(&state).is_some());
        assert_eq!(Cmd::Tool(Tool::Angle).why_not(&state), None);
        state.edit.active = true;
        assert!(Cmd::Tool(Tool::Angle).why_not(&state).is_some());
        assert_eq!(Cmd::DeleteAtoms.why_not(&state).as_deref(), Some(NEEDS_SELECTION));
        state.edit.undo = Some("Move 2 atoms".into());
        assert_eq!(Cmd::Undo.why_not(&state), None);
        assert_eq!(Cmd::Undo.label(&state), "Undo Move 2 atoms");
        assert_eq!(Cmd::Redo.label(&state), "Redo");
    }

    #[test]
    fn running_a_switch_turns_it_over() {
        let mut state = state();
        for command in COMMANDS {
            let id = command.id;
            if id.why_not(&state).is_some() || id.checked(&state).is_none() {
                continue;
            }
            let before = id.checked(&state).unwrap();
            id.run(&mut state, 0.0);
            let after = id.checked(&state).unwrap();
            assert!(if id.is_choice() { after } else { after != before }, "{}", command.name);
            // Back as it was, so the next is tried from the same state.
            if !id.is_choice() {
                id.run(&mut state, 0.0);
            }
        }
    }

    #[test]
    fn keys_may_be_shared_only_where_contexts_never_meet() {
        use Context::{Always, Editing, Playback, Viewing};
        assert!(!Viewing.meets(Editing) && !Editing.meets(Viewing));
        for other in [Always, Viewing, Editing, Playback] {
            assert!(Always.meets(other) && other.meets(Always));
            assert!(Playback.meets(other) && other.meets(other));
        }
    }
}
