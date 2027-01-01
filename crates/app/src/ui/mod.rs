//! Main window in the Enstrüman look: menu bar, document strip, toolbar, tool
//! strip and status bar around the docked panels (Style & Objects, 3D view,
//! Output, 2D map, Log). The panel arrangement follows VESTA; the styling is our own.

mod adsorb;
mod analysis;
mod atoms;
mod close;
mod data;
mod diffraction;
mod edit;
mod icons;
mod map;
mod md;
mod modes;
mod panels;
pub mod render;
mod saved;
mod surfaces;
pub mod theme;
pub mod timeline;
pub use analysis::AnalysisExport;
pub use diffraction::DiffractionExport;
mod transform;
mod video;
mod viewport;
mod volume_tools;
mod widgets;
mod windows;

pub use windows::level_text;

use egui::{
    Align, Button, Frame, Key, Layout, Margin, Modifiers, Rect, RichText, ScrollArea, Sense,
    Stroke, Ui, pos2, vec2,
};
use egui_dock::{DockArea, DockState, NodeIndex};
use glam::Vec3;
use icons::Icon;
use mergen3d_core::Element;
use mergen3d_core::demo::Cells;
use mergen3d_core::display::DisplayOptions;
use mergen3d_render::{Lighting, OrbitCamera, Projection, RenderSettings, Stylize, ViewPreset};
use theme::{
    ACCENT, BG, CHROME, LINE, LINE_SOFT, MEASURE, TEXT, TEXT_DISABLED, TEXT_MUTED, TEXT_STRONG,
};
use widgets::Segment;

pub use adsorb::{ClassRow, Molecule, SiteMark};
pub use data::{DataRow, DataUi, NewStructure};
pub use edit::EditUi;
pub use edit::{EditTool, Kind as EditKind};
pub use transform::{Amount, DopeTarget, Doping, Reduction, TransformUi};

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::arithmetic::Arithmetic;
use crate::export::{ExportOptions, MAX_SIDE};
use crate::integrals::Integrals;
use crate::isosurfaces::{ColorSource, FieldChoice, IsosurfaceStyle, VolumeFile, VolumeInfo};
use crate::logging::LogBuffer;
use crate::measure::{MeasureKind, Measurement};
use crate::palette::Palette;
use crate::phases::PhaseRow;
use crate::planes::{HydrogenBonds, LatticePlane};
use crate::polyhedra::{Coordination, PolyhedraStyle, default_centers};
use crate::scene::{
    AtomStyle, BALL_AND_STICK_BOND, BondSettings, InfoCard, PairStats, Scene, SceneInfo,
    group_thousands,
};
use crate::slices::{Slice, SliceSamples};
use crate::vectors::{self, VectorStyle};
use crate::volume_render::VolumeRender;

/// Default 3D background (sRGB).
pub const BACKGROUND: [u8; 3] = theme::VIEWPORT_BG;

/// Seconds a view change (preset, fit) takes to animate.
const VIEW_ANIMATION_SECS: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Objects,
    Viewport,
    Output,
    Atoms,
    Summary,
    Symmetry,
    Log,
    Map,
    Diffraction,
    Analysis,
    Modes,
}

/// Mouse tools of the left strip, as in VESTA.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Rotate,
    Magnify,
    Translate,
    Select,
    Distance,
    Angle,
    Dihedral,
    Hide,
}

impl Tool {
    const ALL: [Tool; 8] = [
        Tool::Rotate,
        Tool::Magnify,
        Tool::Translate,
        Tool::Select,
        Tool::Distance,
        Tool::Angle,
        Tool::Dihedral,
        Tool::Hide,
    ];

    fn icon(self) -> Icon {
        match self {
            Tool::Rotate => Icon::Rotate,
            Tool::Magnify => Icon::Magnify,
            Tool::Translate => Icon::Translate,
            Tool::Select => Icon::Select,
            Tool::Distance => Icon::Distance,
            Tool::Angle => Icon::Angle,
            Tool::Dihedral => Icon::Dihedral,
            Tool::Hide => Icon::Hide,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Tool::Rotate => "Rotate",
            Tool::Magnify => "Magnify",
            Tool::Translate => "Translate",
            Tool::Select => "Select",
            Tool::Distance => "Distance",
            Tool::Angle => "Angle",
            Tool::Dihedral => "Dihedral",
            Tool::Hide => "Hide",
        }
    }

    /// What the tool does, for tooltips and the status bar.
    fn hint(self) -> &'static str {
        match self {
            Tool::Rotate => "Drag to orbit · click to select · double-click to center",
            Tool::Magnify => "Drag up or down to zoom",
            Tool::Translate => "Drag to pan",
            Tool::Select => "Click to select · Shift+click to add · drag a box · Alt+drag a lasso",
            Tool::Distance => "Click two atoms to measure their distance",
            Tool::Angle => "Click three atoms to measure the angle at the second",
            Tool::Dihedral => "Click four atoms to measure the dihedral angle",
            Tool::Hide => "Click an atom to hide it · Ctrl+Shift+H shows all",
        }
    }

    /// Keyboard shortcut, also printed on the tool button.
    fn key(self) -> Key {
        match self {
            Tool::Rotate => Key::R,
            Tool::Magnify => Key::Z,
            Tool::Translate => Key::T,
            Tool::Select => Key::S,
            Tool::Distance => Key::D,
            Tool::Angle => Key::A,
            Tool::Dihedral => Key::E,
            Tool::Hide => Key::H,
        }
    }

    /// The phase a tool that is not available yet arrives in.
    fn phase(self) -> Option<u8> {
        None
    }

    /// What the tool measures, if it measures.
    pub fn measures(self) -> Option<MeasureKind> {
        match self {
            Tool::Distance => Some(MeasureKind::Distance),
            Tool::Angle => Some(MeasureKind::Angle),
            Tool::Dihedral => Some(MeasureKind::Dihedral),
            _ => None,
        }
    }

    fn available(self) -> bool {
        self.phase().is_none()
    }
}

/// Room kept beside the status bar's message for the tool and projection.
const STATUS_TOOL_WIDTH: f32 = 230.0;

/// Frames of a camera animation started without a trajectory: 4 s.
const CAMERA_ANIMATION_FRAMES: usize = 120;
const CAMERA_ANIMATION_FPS: f32 = 30.0;

/// How far a video got.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoProgress {
    pub done: usize,
    pub total: usize,
    pub seconds: f64,
    pub file: String,
    /// Every frame is made; the encoder is finishing the file.
    pub finishing: bool,
}

/// How the Save Trajectory window saves.
#[derive(Clone, Debug, PartialEq)]
pub struct TrajectorySave {
    pub format: crate::playback::TrajectoryOut,
    /// Frames from 1: the first, the last (inclusive) and every how many.
    pub first: usize,
    pub last: usize,
    pub every: usize,
    pub unwrap: bool,
    /// Share written, while saving.
    pub progress: Option<f32>,
}

impl TrajectorySave {
    /// The frames (from 0) saved from a trajectory of `total`.
    pub fn frames(&self, total: usize) -> Vec<usize> {
        if total == 0 {
            return Vec::new();
        }
        let last = self.last.clamp(1, total);
        let first = self.first.clamp(1, last);
        (first - 1..last).step_by(self.every.max(1)).collect()
    }
}

impl Default for TrajectorySave {
    fn default() -> Self {
        Self {
            format: crate::playback::TrajectoryOut::Xdatcar,
            first: 1,
            last: usize::MAX,
            every: 1,
            unwrap: false,
            progress: None,
        }
    }
}

/// Requests the UI makes of the application; handled after the UI pass.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Ask for a file, then open it.
    OpenDialog,
    Open(PathBuf),
    /// Ask for a folder of NEB images, then open it as a trajectory.
    OpenNebDialog,
    /// Open a LAMMPS file again with these elements for atom types 1, 2, …
    OpenWithTypes(PathBuf, Vec<mergen3d_core::Element>),
    /// Play, pause, step or seek the open trajectory.
    Playback(timeline::PlaybackAction),
    /// Ask for a file name, then write the structure there.
    SaveAsDialog,
    /// Save the structure's volumetric data as a CHGCAR, cube or XSF file.
    SaveVolumeDialog,
    /// Save the shown tab as its project file, asking for one if it has
    /// none.
    SaveProject,
    /// Ask for a file name, then save the shown tab as a project there.
    SaveProjectAs,
    /// Build the SrTiO3 demo with these unit cells along a, b and c.
    BuildDemo(Cells),
    /// Undo the last edit of the structure.
    Undo,
    /// Do the last undone edit again.
    Redo,
    /// Show the selected atoms moved or turned, before the edit is made.
    EditPreview(crate::editor::Transform),
    /// Make the edit previewed.
    EditCommit,
    /// Put back the atoms a preview moved.
    EditCancel,
    /// Move or turn the selected atoms.
    EditTransform(crate::editor::Transform),
    /// Delete the selected atoms.
    DeleteAtoms,
    /// Copy the selected atoms in place, then move the copies.
    DuplicateAtoms,
    /// Make the selected atoms this element.
    SetElement(Element),
    /// Add an atom of the element at a Cartesian position (Å).
    AddAtom {
        element: Element,
        at: glam::DVec3,
    },
    /// Give the structure edited this cell, its atoms keeping their
    /// fractional coordinates or else their Cartesian positions.
    SetCell {
        parameters: mergen3d_core::LatticeParameters,
        keep_fractional: bool,
    },
    /// Give the structure edited this space group, its atoms made again
    /// from its sites.
    SetSpaceGroup(mergen3d_core::DeclaredSymmetry),
    /// Reduce the structure edited to P1, keeping every atom.
    ReduceToP1,
    /// Set row `index` of the Structure Data table (a site, or an atom),
    /// or add one if `None`.
    SetDataRow {
        index: Option<usize>,
        row: DataRow,
    },
    /// Delete row `index` of the Structure Data table.
    DeleteDataRow(usize),
    /// Fix the selected atoms along the axes that are `Some(true)`, free
    /// them along those that are `Some(false)` (selective dynamics).
    SetFixed([Option<bool>; 3]),
    /// Open an empty structure in a new tab.
    NewStructure(NewStructure),
    /// Change the crystal's cell (Transform window); `description` names
    /// the edit. With `new_tab` the result opens in a new tab.
    ChangeCell {
        change: mergen3d_core::cell::CellChange,
        description: String,
        new_tab: bool,
    },
    /// Niggli-reduce the cell or make a standard cell.
    ReduceCell {
        reduction: Reduction,
        new_tab: bool,
    },
    /// Strain the cell to `lattice`, atoms keeping fractional coordinates.
    StrainCell {
        lattice: mergen3d_core::Lattice,
        description: String,
        new_tab: bool,
    },
    /// Select the atoms a doping would change.
    PreviewDoping(Doping),
    /// Substitute or remove the atoms a doping chooses.
    ApplyDoping {
        doping: Doping,
        new_tab: bool,
    },
    /// Put the atoms in one group per element (one POSCAR block each).
    SortAtoms,
    /// Cut the crystal into a slab along the plane `hkl`.
    MakeSlab {
        hkl: [i32; 3],
        spec: mergen3d_core::surface::SlabSpec,
        new_tab: bool,
    },
    /// Stack `film` on the crystal in the matched cells of `found`.
    MakeInterface {
        film: Arc<mergen3d_core::Structure>,
        found: mergen3d_core::interface::Match,
        spec: mergen3d_core::interface::InterfaceSpec,
        new_tab: bool,
    },
    /// Put the chosen molecule on adsorption site `site` (of those marked).
    Adsorb(usize),
    /// Select the atoms lower than this height (Å) along the normal of the
    /// a–b plane (z for a molecule).
    SelectBelow(f64),
    StyleChanged,
    /// Ask for a file name, then render the image the Export Image window
    /// describes.
    StartExport,
    /// Stop rendering the image.
    CancelExport,
    /// Ask for a file name, then path trace the image the Export Image
    /// window describes with the Render window's settings.
    StartRender,
    /// Ask for an HDR image of surroundings to light the scene with.
    OpenEnvironment,
    /// Ask for a file name, then make the video the Export Video window
    /// describes.
    StartVideo,
    /// Stop making the video; the frames so far are kept in the file.
    CancelVideo,
    /// Ask for a file name, then save the trajectory as the Save
    /// Trajectory window says.
    StartSaveTrajectory,
    ResetLayout,
    Quit,
    /// A click in the 3D view; what it hit is read back from the GPU.
    Click(ViewClick),
    /// Select the atoms whose centers lie in a box of the 3D view
    /// (physical pixels), adding to the selection if `extend`.
    BoxSelect {
        min: [f32; 2],
        max: [f32; 2],
        extend: bool,
    },
    SelectAll,
    SelectNone,
    InvertSelection,
    HideSelected,
    ShowAll,
    LabelsChanged,
    /// Element colors or radii changed: upload the scene again.
    PaletteChanged,
    /// Find bonds and build the drawing again with the edited bond settings
    /// and boundary ([`UiState::bond_draft`], [`UiState::display_draft`]).
    Rebuild,
    /// Polyhedra were turned on or off or restyled: build their mesh again.
    PolyhedraChanged,
    /// Lattice planes were added, removed or edited.
    PlanesChanged,
    /// Hydrogen bonds were turned on or off, or their criteria changed.
    HydrogenBondsChanged,
    /// The unit cell was shown or hidden.
    LinesChanged,
    /// Displacement ellipsoids were turned on or off, or their probability
    /// changed: upload the scene again.
    EllipsoidsChanged,
    /// Vector arrows were turned on or off or restyled.
    VectorsChanged,
    /// Isosurface levels, colors or options changed: compute them again.
    IsosurfacesChanged,
    /// Draw isosurfaces of this field, at its default level.
    IsosurfaceField(FieldChoice),
    /// Put the first isosurface level at the field's default.
    DefaultIsosurfaceLevel,
    /// Color isosurfaces by this, over the range seen on them.
    IsosurfaceColoring(ColorSource),
    /// Fit the isosurface colors' range to the values seen on them.
    FitIsosurfaceColors,
    /// Pick another file's volumetric data to color isosurfaces by.
    OpenColorVolume,
    /// Slices were added, removed, moved or shown or hidden: sample and
    /// draw them again.
    SlicesChanged,
    /// Slice colors, ranges, contour lines or opacity changed.
    SliceStylesChanged,
    /// Add a slice through the plane (h k l) at the middle of the
    /// boundary, colored to fit its values.
    AddLatticeSlice([i32; 3]),
    /// Add a slice through the three selected atoms.
    AddSliceThroughSelection,
    /// Show this field on slice `n`, colored to fit it.
    SliceField(usize, FieldChoice),
    /// Ask for a file name, then write the map shown as a PNG image.
    ExportMapImage,
    /// Ask for a file name, then write the map's values as text.
    ExportMapData,
    /// Bring the 2D map to the front.
    ShowMap,
    /// Bring the Diffraction panel to the front, showing this view.
    ShowDiffraction(crate::diffraction::View),
    /// Ask for a measured powder pattern to draw over the calculated one.
    OpenMeasuredPattern,
    /// Ask for a file name, then write the diffraction plot or table.
    ExportDiffraction(DiffractionExport),
    /// Bring the Analysis panel to the front, showing this view.
    ShowAnalysis(crate::analysis::View),
    /// Ask for a file name, then write a table or plot of the Analysis panel.
    ExportAnalysis(AnalysisExport),
    /// Show this vibrational mode of the tab's phonopy file, moving.
    ShowMode(crate::modes::ModeKey),
    /// Show the tab's primitive cell again, at rest.
    CloseMode,
    /// The MODES tab's amplitude, phase, frames or supercell changed:
    /// the mode shown is made again.
    ModeSettingsChanged,
    /// The mode's arrows were shown or hidden.
    ModeArrowsChanged,
    /// Ask for a file of face families and surface energies.
    OpenSurfaceEnergies,
    /// Ask for a file whose volumetric data becomes the next operand of
    /// the Volume Arithmetic window's formula.
    OpenOperandFile,
    /// Make the field the Volume Arithmetic window describes.
    ComputeField,
    /// Take this field made by a formula off the data.
    RemoveDerivedField(usize),
    /// Integrate the data over the spheres the Sphere Integrals window
    /// describes.
    Integrate,
    /// Volume rendering was shown or hidden or restyled.
    VolumeRenderChanged,
    /// Draw this field by volume rendering, styled to fit it.
    VolumeRenderField(FieldChoice),
    /// Fit the volume rendering's range to its field's values, and also
    /// its scale, colors and opacity curve if `all`.
    FitVolumeRender {
        all: bool,
    },
    /// Measurements were removed, or shown or hidden.
    MeasurementsChanged,
    /// Select the drawn atoms that match.
    SelectBy(SelectBy),
    /// Select the atoms whose centers lie in a polygon of the 3D view
    /// (physical pixels), adding to the selection if `extend`.
    LassoSelect {
        points: Vec<[f32; 2]>,
        extend: bool,
    },
    /// Give the selected atoms this Cartesian vector, drawn by hand.
    SetVectors(glam::DVec3),
    /// Take the vectors set by hand off the selected atoms, or off all.
    ClearVectors {
        all: bool,
    },
    /// Select the drawn spheres of these atoms (picked in the Atoms
    /// table), keeping the selection if `extend`.
    SelectAtoms {
        atoms: Vec<u32>,
        extend: bool,
    },
    /// Select the spheres of an atom, or take them out if selected.
    ToggleAtom(u32),
    /// Turn the view about an atom.
    CenterOnAtom(u32),
    /// Show the structure of this tab of the document strip.
    SwitchDocument(usize),
    /// Close this tab of the document strip.
    CloseDocument(usize),
    /// Ask for a structure file, then draw it over the shown one.
    AddPhaseDialog,
    /// Stop drawing this phase (1 is the first over the first structure).
    RemovePhase(usize),
    /// [`UiState::phases`] or [`UiState::first_phase_visible`] changed.
    PhasesChanged,
}

/// Which atoms [`Action::SelectBy`] selects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SelectBy {
    Element(Element),
    /// Atoms of a site of the file (an index into the site table).
    Site(u32),
    /// Atoms on Wyckoff positions with this letter.
    Wyckoff(char),
    /// Atoms equivalent by symmetry to a selected one.
    Equivalent,
}

/// One source of per-atom vectors, as the Vectors window lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorSource {
    pub name: String,
    /// Atoms with a vector that is not zero.
    pub atoms: usize,
    pub longest: f64,
}

/// Atoms drawn as displacement ellipsoids.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ellipsoids {
    pub show: bool,
    /// Probability that the atom lies inside, 0 to 1.
    pub probability: f32,
}

impl Default for Ellipsoids {
    fn default() -> Self {
        Self { show: false, probability: 0.5 }
    }
}

/// A click in the 3D view, at a physical pixel from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewClick {
    pub pixel: [u32; 2],
    pub double: bool,
    /// Shift or Ctrl held: add to the selection instead of replacing it.
    pub extend: bool,
    /// For edit mode's Add tool: where the click falls on the plane through
    /// the selection's middle (else the view's target) facing the view, Å.
    pub point: Option<glam::DVec3>,
}

/// Which atoms carry text labels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelMode {
    #[default]
    Off,
    Selected,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ObjectsTab {
    Phases,
    Objects,
}

#[derive(Debug, Default)]
pub struct Status {
    pub message: String,
    pub fps: f64,
    pub frame_ms: f64,
    pub atoms: usize,
    pub selected: usize,
    pub hidden: usize,
    pub gpu: String,
    pub gpu_mb: f64,
}

#[derive(Debug, Default)]
struct OpenWindows {
    properties: bool,
    properties_tab: PropertiesTab,
    orientation: bool,
    boundary: bool,
    bonds: bool,
    polyhedra: bool,
    planes: bool,
    vectors: bool,
    isosurfaces: bool,
    slices: bool,
    arithmetic: bool,
    integrals: bool,
    volume_render: bool,
    measurements: bool,
    export: bool,
    render: bool,
    video: bool,
    save_trajectory: bool,
    about: bool,
    /// The phase the Phase window shows (1 is the first over the first
    /// structure).
    phase: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PropertiesTab {
    #[default]
    General,
    Atoms,
    Bonds,
}

/// Shading options; changing the lighting model resets them to its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shading {
    /// The look of stylized lighting, and how far pastel colors are
    /// lightened; kept when the lighting changes.
    pub stylize: Stylize,
    pub pastel: f32,
    pub ambient_occlusion: f32,
    /// In Å.
    pub occlusion_radius: f32,
    pub shadows: f32,
    pub outlines: f32,
    pub exposure: f32,
    pub antialiasing: bool,
}

impl Shading {
    pub fn of(lighting: Lighting) -> Self {
        let s = RenderSettings::for_lighting(lighting);
        Self {
            stylize: s.stylize,
            pastel: s.pastel,
            ambient_occlusion: s.ambient_occlusion,
            occlusion_radius: s.occlusion_radius,
            shadows: s.shadows,
            outlines: s.outlines,
            exposure: s.exposure,
            antialiasing: s.antialiasing,
        }
    }
}

/// Unit cell edges and wireframe bonds, in points.
pub const LINE_WIDTH: f32 = 1.5;

/// What the Bonds and Boundary windows show about the scene as built.
#[derive(Clone, Debug, Default)]
struct SceneBuild {
    bond_settings: BondSettings,
    options: DisplayOptions,
    stats: Vec<PairStats>,
    elements: Vec<Element>,
    coordination: Vec<Coordination>,
    lattice: Option<mergen3d_core::Lattice>,
    displacements: bool,
    /// Columns of per-atom vectors in the file.
    vector_columns: Vec<VectorSource>,
    /// Wyckoff letters present, the elements on them and their atoms.
    wyckoff: Vec<(char, String, usize)>,
    ionic: bool,
    file_bonds: bool,
    periodic: bool,
    atoms: usize,
}

#[derive(Clone, Copy, Debug)]
struct CameraAnimation {
    from: OrbitCamera,
    to: OrbitCamera,
    start: f64,
}

/// Declares [`DocumentView`] with these fields of [`UiState`], and the
/// methods that copy them out of it and trade them with it.
macro_rules! document_view {
    ($($field:ident: $ty:ty,)*) => {
        /// What the UI keeps about one open structure: its view, display
        /// settings, objects and panels. The shown structure's lives in
        /// [`UiState`]; the others' in their tabs.
        #[derive(Clone, Debug)]
        pub struct DocumentView {
            $($field: $ty,)*
        }

        impl UiState {
            /// A copy of the shown structure's view, for a new tab to start
            /// from.
            pub fn view(&self) -> DocumentView {
                DocumentView { $($field: self.$field.clone(),)* }
            }

            /// Shows the structure whose view is `view`; `view` takes the
            /// one shown so far.
            pub fn swap_view(&mut self, view: &mut DocumentView) {
                $(std::mem::swap(&mut self.$field, &mut view.$field);)*
                if let Some(clock) = &mut view.camera_clock {
                    clock.pause();
                }
                self.phase_draft = None;
                self.hover = None;
                self.animation = None;
            }
        }
    };
}

document_view! {
    camera: OrbitCamera,
    animation: Option<CameraAnimation>,
    style: AtomStyle,
    radius_scale: f32,
    background: [u8; 3],
    show_models: bool,
    show_bonds: bool,
    show_cell: bool,
    show_polyhedra: bool,
    polyhedra: PolyhedraStyle,
    polyhedra_drawn: usize,
    planes: Vec<LatticePlane>,
    hydrogen_bonds: HydrogenBonds,
    ellipsoids: Ellipsoids,
    flat_ellipsoids: usize,
    hydrogen_bonds_found: usize,
    vectors: VectorStyle,
    manual_vectors: BTreeMap<u32, glam::DVec3>,
    vectors_drawn: usize,
    measurements: Vec<Measurement>,
    show_measurements: bool,
    picks: Vec<u32>,
    lighting: Lighting,
    shading: Shading,
    line_width: f32,
    bond_radius: f32,
    palette: Palette,
    bond_draft: BondSettings,
    display_draft: DisplayOptions,
    built: SceneBuild,
    scene_center: Vec3,
    scene_radius: f32,
    info: SceneInfo,
    supercell_input: Cells,
    selection_rows: Vec<(String, String)>,
    atoms: atoms::AtomTable,
    labels: LabelMode,
    label_note: Option<String>,
    axes: [(Vec3, &'static str); 3],
    hover: Option<InfoCard>,
    phases: Vec<PhaseRow>,
    first_phase_visible: bool,
    project_path: Option<PathBuf>,
    isosurfaces: IsosurfaceStyle,
    volume: Option<VolumeInfo>,
    isosurface_triangles: u64,
    color_volume: Option<VolumeFile>,
    slices: Vec<Slice>,
    slice_samples: Vec<Option<Arc<SliceSamples>>>,
    map_slice: usize,
    arithmetic: Arithmetic,
    integrals: Integrals,
    volume_render: VolumeRender,
    volume_histogram: Vec<f32>,
    camera_track: crate::animation::CameraTrack,
    camera_clock: Option<crate::animation::CameraClock>,
    modes: Option<crate::modes::ModesPanel>,
}

impl DocumentView {
    /// The project file the tab was opened from or saved to, if any.
    pub fn project_path(&self) -> Option<&std::path::Path> {
        self.project_path.as_deref()
    }
}

/// A tab of the document strip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocumentTab {
    pub name: String,
    /// Format, or the demo's size.
    pub meta: String,
    pub tooltip: String,
}

#[derive(Debug)]
pub struct UiState {
    pub camera: OrbitCamera,
    animation: Option<CameraAnimation>,
    pub tool: Tool,
    pub style: AtomStyle,
    pub radius_scale: f32,
    pub background: [u8; 3],
    pub show_models: bool,
    pub show_bonds: bool,
    pub show_cell: bool,
    pub show_polyhedra: bool,
    pub polyhedra: PolyhedraStyle,
    /// Polyhedra in the uploaded mesh.
    pub polyhedra_drawn: usize,
    pub planes: Vec<LatticePlane>,
    pub hydrogen_bonds: HydrogenBonds,
    pub ellipsoids: Ellipsoids,
    /// Atoms that have displacement parameters but no ellipsoid (U not
    /// positive definite).
    pub flat_ellipsoids: usize,
    /// Hydrogen bonds found among the drawn atoms.
    pub hydrogen_bonds_found: usize,
    pub vectors: VectorStyle,
    /// Vectors set by hand, by atom (Cartesian).
    pub manual_vectors: BTreeMap<u32, glam::DVec3>,
    /// Arrows in the uploaded scene.
    pub vectors_drawn: usize,
    /// The vector the Vectors window sets on the selected atoms.
    vector_input: [f64; 3],
    /// `vector_input` is along a, b and c (unit vectors), not x, y and z.
    vector_along_axes: bool,
    /// Measurements kept in the scene.
    pub measurements: Vec<Measurement>,
    pub show_measurements: bool,
    /// Spheres clicked so far with a measuring tool, in order.
    pub picks: Vec<u32>,
    /// The image the Export Image window describes.
    pub export: ExportOptions,
    /// The image keeps the 3D view's shape.
    export_locked: bool,
    /// Share of the image rendered, while one is.
    pub export_progress: Option<f32>,
    /// Path traced images: light, materials, quality.
    pub render: render::RenderOptions,
    /// The 3D view is path traced (RENDER).
    pub path_traced: bool,
    pub render_status: render::RenderStatus,
    /// The video the Export Video window describes.
    pub video: crate::video::VideoSettings,
    /// While a video is made: how far it got.
    pub video_progress: Option<VideoProgress>,
    /// How the Save Trajectory window saves.
    pub trajectory_save: TrajectorySave,
    /// The shown tab's camera keys and turntable.
    pub camera_track: crate::animation::CameraTrack,
    /// The shown tab's camera animation without a trajectory, if started.
    pub camera_clock: Option<crate::animation::CameraClock>,
    /// Lattice direction [u v w] and plane (h k l) to view along.
    view_uvw: [i32; 3],
    view_hkl: [i32; 3],
    pub lighting: Lighting,
    pub shading: Shading,
    /// In points.
    pub line_width: f32,
    /// Ball-and-stick bond radius in Å.
    pub bond_radius: f32,
    pub palette: Palette,
    /// Bond settings as edited in the Bonds window.
    pub bond_draft: BondSettings,
    /// Boundary as edited in the Boundary window.
    pub display_draft: DisplayOptions,
    built: SceneBuild,
    /// Isosurfaces of the structure's volumetric data, as edited in the
    /// Isosurfaces window.
    pub isosurfaces: IsosurfaceStyle,
    /// The structure's volumetric data, if any.
    pub volume: Option<VolumeInfo>,
    /// Triangles of the isosurfaces drawn.
    pub isosurface_triangles: u64,
    /// Another file's volumetric data the isosurfaces may be colored by.
    pub color_volume: Option<VolumeFile>,
    /// Slices through the volumetric data, as edited in the Slices window.
    pub slices: Vec<Slice>,
    /// Their values, one entry per slice, sampled by the application
    /// (`None`: the plane misses the boundary).
    pub slice_samples: Vec<Option<Arc<SliceSamples>>>,
    /// The slice the Slices window edits and the 2D map shows.
    pub map_slice: usize,
    /// Fields made by formulas, and the Volume Arithmetic window.
    pub arithmetic: Arithmetic,
    /// The Sphere Integrals window's settings and last result.
    pub integrals: Integrals,
    /// Volume rendering, as edited in the Volume Rendering window.
    pub volume_render: VolumeRender,
    /// How the values of the field drawn spread over its scale, for the
    /// transfer function editor (see [`crate::volume_render::histogram`]).
    pub volume_histogram: Vec<f32>,
    /// Points per axis of the grid the GPU holds for volume rendering.
    pub volume_render_grid: Option<[usize; 3]>,
    /// (h k l) of the next slice added.
    slice_hkl: [i32; 3],
    /// The 2D map's zoom, profile line and texture.
    map: map::MapState,
    /// The Diffraction panel: settings, patterns, measured overlay.
    pub diffraction: crate::diffraction::Diffraction,
    /// The Analysis panel: sites, radial distributions, Wulff shape.
    pub analysis: crate::analysis::AnalysisTab,
    /// The vibrational modes of a tab opened from a phonopy file.
    pub modes: Option<crate::modes::ModesPanel>,
    /// The phases drawn over the first structure, if any, as edited in
    /// the Objects panel and the Phase window.
    pub phases: Vec<PhaseRow>,
    pub first_phase_visible: bool,
    /// The project file the shown tab was opened from or saved to.
    pub project_path: Option<PathBuf>,
    /// Boundary of the phase the Phase window shows (by number), as
    /// edited there.
    phase_draft: Option<(usize, DisplayOptions)>,
    pub continuous: bool,
    /// The 3D view's texture, registered with the egui renderer.
    pub viewport_texture: egui::TextureId,
    /// Size the 3D view wants, in physical pixels.
    pub viewport_px: [u32; 2],
    pub status: Status,
    pub actions: Vec<Action>,
    pub logs: LogBuffer,
    show_rulers: bool,
    /// Edit › Select › Below Height: the height (Å).
    select_below: f64,
    scene_center: Vec3,
    scene_radius: f32,
    /// What the panels show about the open structure.
    info: SceneInfo,
    /// Demo unit cells along a, b and c, as edited in the panel.
    supercell_input: Cells,
    /// Editing one count edits all three.
    supercell_linked: bool,
    /// A file is being read or written in the background.
    pub busy: Option<String>,
    /// Title and text of an error to show in a dialog.
    pub error: Option<(String, String)>,
    /// Files are dragged over the window.
    drop_hover: bool,
    windows: OpenWindows,
    objects_tab: ObjectsTab,
    /// The cursor over the 3D view, in physical pixels from its top left,
    /// while it is not dragging.
    pub pointer_px: Option<[u32; 2]>,
    /// What lies under the cursor, as last read back.
    pub hover: Option<InfoCard>,
    /// Output panel rows about the selection.
    pub selection_rows: Vec<(String, String)>,
    /// The Atoms panel.
    pub atoms: atoms::AtomTable,
    /// Tabs of the document strip, and which is shown.
    pub documents: Vec<DocumentTab>,
    pub active_document: usize,
    /// Why tabs cannot be switched now (a job or an image is running).
    pub documents_locked: Option<String>,
    pub labels: LabelMode,
    /// Shown under the label choice, e.g. when labels were capped.
    pub label_note: Option<String>,
    /// Corners of the selection box being dragged, in points.
    drag_box: Option<(egui::Pos2, egui::Pos2)>,
    /// Points of the selection lasso being drawn, in points.
    drag_lasso: Option<Vec<egui::Pos2>>,
    pub pixels_per_point: f32,
    /// Time of the current frame, for animations started by the app.
    now: f64,
    /// Compass axes: unit vectors and names (a b c, or x y z).
    axes: [(Vec3, &'static str); 3],
    /// Editing: undo, redo and how edits treat symmetry.
    pub edit: EditUi,
    /// The Structure Data and New Structure windows.
    pub data: DataUi,
    /// The Transform window: cell, strain and doping.
    pub transform: TransformUi,
    /// The playback strip, while the shown tab is a trajectory.
    pub timeline: Option<timeline::Timeline>,
    /// Elements asked for LAMMPS atom types, while the dialog is open.
    pub lammps_types: Option<timeline::LammpsTypesDialog>,
}

impl UiState {
    pub fn new(viewport_texture: egui::TextureId, logs: LogBuffer, gpu: String) -> Self {
        Self {
            camera: Self::initial_camera(),
            animation: None,
            tool: Tool::Rotate,
            style: AtomStyle::BallAndStick,
            radius_scale: 1.0,
            background: BACKGROUND,
            show_models: true,
            show_bonds: true,
            show_cell: true,
            show_polyhedra: false,
            polyhedra: PolyhedraStyle::default(),
            polyhedra_drawn: 0,
            planes: Vec::new(),
            hydrogen_bonds: HydrogenBonds::default(),
            ellipsoids: Ellipsoids::default(),
            flat_ellipsoids: 0,
            hydrogen_bonds_found: 0,
            vectors: VectorStyle::default(),
            manual_vectors: BTreeMap::new(),
            vectors_drawn: 0,
            vector_input: [0.0, 0.0, 1.0],
            vector_along_axes: false,
            measurements: Vec::new(),
            show_measurements: true,
            picks: Vec::new(),
            view_uvw: [1, 1, 0],
            view_hkl: [1, 1, 1],
            lighting: Lighting::default(),
            shading: Shading::of(Lighting::default()),
            line_width: LINE_WIDTH,
            bond_radius: BALL_AND_STICK_BOND,
            palette: Palette::default(),
            bond_draft: BondSettings::default(),
            display_draft: DisplayOptions::default(),
            built: SceneBuild::default(),
            continuous: false,
            viewport_texture,
            viewport_px: [1, 1],
            status: Status { message: "Ready".into(), gpu, ..Status::default() },
            actions: Vec::new(),
            logs,
            show_rulers: true,
            select_below: 5.0,
            scene_center: Vec3::ZERO,
            scene_radius: 1.0,
            info: SceneInfo::default(),
            supercell_input: [12; 3],
            supercell_linked: false,
            busy: None,
            error: None,
            drop_hover: false,
            windows: OpenWindows::default(),
            objects_tab: ObjectsTab::Objects,
            pointer_px: None,
            hover: None,
            selection_rows: Vec::new(),
            atoms: atoms::AtomTable::default(),
            documents: Vec::new(),
            active_document: 0,
            documents_locked: None,
            phases: Vec::new(),
            first_phase_visible: true,
            project_path: None,
            isosurfaces: IsosurfaceStyle::default(),
            volume: None,
            isosurface_triangles: 0,
            color_volume: None,
            slices: Vec::new(),
            slice_samples: Vec::new(),
            map_slice: 0,
            arithmetic: Arithmetic::default(),
            integrals: Integrals::default(),
            volume_render: VolumeRender::default(),
            volume_histogram: Vec::new(),
            volume_render_grid: None,
            slice_hkl: [0, 0, 1],
            map: map::MapState::default(),
            diffraction: crate::diffraction::Diffraction::default(),
            analysis: crate::analysis::AnalysisTab::default(),
            modes: None,
            phase_draft: None,
            labels: LabelMode::Off,
            label_note: None,
            drag_box: None,
            drag_lasso: None,
            pixels_per_point: 1.0,
            now: 0.0,
            axes: CARTESIAN_AXES,
            edit: EditUi::default(),
            data: DataUi::default(),
            transform: TransformUi::default(),
            timeline: None,
            lammps_types: None,
            export: ExportOptions { width: 0, height: 0, ..ExportOptions::default() },
            export_locked: true,
            export_progress: None,
            render: render::RenderOptions::default(),
            path_traced: false,
            render_status: render::RenderStatus::default(),
            video: crate::video::VideoSettings::default(),
            video_progress: None,
            trajectory_save: TrajectorySave::default(),
            camera_track: crate::animation::CameraTrack::default(),
            camera_clock: None,
        }
    }

    /// Opens the Export Video window; without a trajectory, a camera
    /// animation starts so the strip can set its keys.
    pub fn open_video(&mut self) {
        if self.timeline.is_none() && self.camera_clock.is_none() {
            self.camera_clock = Some(crate::animation::CameraClock::new(
                CAMERA_ANIMATION_FRAMES,
                CAMERA_ANIMATION_FPS,
            ));
        }
        self.windows.video = true;
    }

    /// Starts or ends the shown tab's camera animation (its keys stay).
    pub fn toggle_camera_animation(&mut self) {
        self.camera_clock = match self.camera_clock {
            Some(_) => None,
            None => Some(crate::animation::CameraClock::new(
                CAMERA_ANIMATION_FRAMES,
                CAMERA_ANIMATION_FPS,
            )),
        };
    }

    /// Closes the Save Trajectory window once its frames are saved.
    pub fn close_save_trajectory(&mut self) {
        self.windows.save_trajectory = false;
    }

    /// Keeps the view as a camera key at the frame shown.
    pub fn add_camera_key(&mut self) {
        let Some(timeline) = &self.timeline else { return };
        let at = timeline.place();
        let length = timeline.frames.max(1) as f64;
        self.camera_track.keep_view(at, &self.camera, length);
        self.status.message = format!(
            "Camera key at frame {} ({} keys)",
            timeline::place_text(at),
            self.camera_track.keys.len()
        );
    }

    /// Puts the camera where an animation says, at once.
    pub fn set_camera_now(&mut self, camera: OrbitCamera) {
        self.animation = None;
        self.camera = camera;
    }

    /// A new tab starts without the shown one's camera keys.
    pub fn clear_animation(&mut self) {
        self.camera_track = crate::animation::CameraTrack::default();
        self.camera_clock = None;
    }

    /// Opens the Export Image window.
    pub fn open_export(&mut self) {
        self.windows.export = true;
    }

    /// The first time the Export Image window shows, its image is twice
    /// the 3D view's size; `false` while that size is not known yet.
    pub fn export_size_known(&mut self) -> bool {
        if self.export.width == 0 {
            if self.viewport_px.iter().any(|&v| v < 2) {
                return false;
            }
            let [w, h] = self.viewport_px.map(|v| (2 * v).min(MAX_SIDE));
            (self.export.width, self.export.height) = (w, h);
        }
        true
    }

    /// Width over height of the 3D view.
    pub fn view_aspect(&self) -> f64 {
        let [w, h] = self.viewport_px.map(|v| f64::from(v.max(1)));
        w / h
    }

    /// Shows a new scene and frames it.
    pub fn set_scene(&mut self, scene: &Scene) {
        self.axes = match scene.structure.lattice {
            Some(lattice) => {
                let [a, b, c] = lattice.vectors().map(|v| v.normalize().as_vec3());
                [(a, "a"), (b, "b"), (c, "c")]
            }
            None => CARTESIAN_AXES,
        };
        self.scene_rebuilt(scene);
        self.atoms.set_structure(scene.structure.clone(), scene.wyckoff_letters().to_vec());
        self.polyhedra.centers = default_centers(&scene.coordination);
        // Planes, vectors and measurements belong to the structure they
        // were set up for.
        self.planes.clear();
        self.manual_vectors.clear();
        self.measurements.clear();
        self.picks.clear();
        // Magnetic moments and a mode's displacements show on opening;
        // other vectors wait to be asked.
        self.vectors = match self.built.vector_columns.first() {
            Some(first) => VectorStyle {
                show: [
                    mergen3d_io::columns::MAGNETIC_MOMENT,
                    mergen3d_io::columns::MODE_DISPLACEMENT,
                ]
                .contains(&first.name.as_str()),
                ..VectorStyle::for_source(&first.name, first.longest)
            },
            None => VectorStyle::default(),
        };
        self.bond_draft = scene.bond_settings.clone();
        self.display_draft = scene.options;
        (self.isosurfaces, self.volume) = match &scene.volume {
            Some(volume) => {
                let lattice = scene.structure.lattice;
                let (style, info) = IsosurfaceStyle::for_volume(volume, lattice.as_ref());
                (style, Some(info))
            }
            None => (IsosurfaceStyle::default(), None),
        };
        self.isosurface_triangles = 0;
        self.color_volume = None;
        self.slices.clear();
        self.slice_samples.clear();
        self.map_slice = 0;
        self.arithmetic =
            scene.volume.as_deref().map_or_else(Arithmetic::default, Arithmetic::for_volume);
        self.integrals = Integrals::for_structure(&scene.structure);
        self.volume_render = scene.volume.as_deref().map_or_else(VolumeRender::default, |v| {
            VolumeRender::for_field(v, FieldChoice::Stored(0))
        });
        self.volume_histogram.clear();
        if let Some(n) = self.info.demo_supercell {
            self.supercell_input = n;
        }
        self.status.atoms = scene.atom_count();
        self.animation = None;
        let aspect = self.viewport_aspect();
        self.camera.frame_sphere(self.scene_center, self.scene_radius, aspect);
    }

    /// Takes the facts and drawing of a scene whose bonds or boundary were
    /// built again; the view stays.
    pub fn scene_rebuilt(&mut self, scene: &Scene) {
        self.info = scene.info.clone();
        self.diffraction.set_structure(scene.structure.clone(), scene.rotations.clone());
        self.analysis.set_scene(scene);
        self.built = SceneBuild {
            bond_settings: scene.bond_settings.clone(),
            options: scene.options,
            stats: scene.stats.clone(),
            elements: scene.elements().to_vec(),
            coordination: scene.coordination.clone(),
            lattice: scene.structure.lattice,
            displacements: scene.has_displacements(),
            vector_columns: vector_sources(scene),
            wyckoff: scene.wyckoff_groups(),
            ionic: scene.is_ionic(),
            file_bonds: scene.has_file_bonds(),
            periodic: scene.structure.is_periodic(),
            atoms: scene.atom_count(),
        };
        // Centers the new bonds no longer coordinate are dropped.
        let centers = &mut self.polyhedra.centers;
        centers.retain(|e| scene.coordination.iter().any(|c| c.element == *e));
        if centers.is_empty() {
            *centers = default_centers(&scene.coordination);
        }
        self.hover = None;
        self.selection_rows.clear();
        self.scene_center = scene.center();
        self.update_scene_radius(scene);
    }

    /// The file's vector column named `name`, as last built.
    pub fn built_vector_source(&self, name: &str) -> Option<VectorSource> {
        self.built.vector_columns.iter().find(|s| s.name == name).cloned()
    }

    /// Opens a window by its `--show` name; false if there is none.
    pub fn show_window(&mut self, name: &str) -> bool {
        let w = &mut self.windows;
        match name {
            "properties" | "atoms" | "bond-style" => {
                w.properties = true;
                w.properties_tab = match name {
                    "atoms" => PropertiesTab::Atoms,
                    "bond-style" => PropertiesTab::Bonds,
                    _ => PropertiesTab::General,
                };
            }
            "boundary" => w.boundary = true,
            "bonds" => w.bonds = true,
            "polyhedra" => w.polyhedra = true,
            "planes" => w.planes = true,
            "vectors" => w.vectors = true,
            "isosurfaces" => w.isosurfaces = true,
            "slices" => w.slices = true,
            "arithmetic" => w.arithmetic = true,
            "integrals" => w.integrals = true,
            "volume" => w.volume_render = true,
            "measurements" => w.measurements = true,
            "orientation" => w.orientation = true,
            "elements" => self.edit.table = Some(edit::TableFor::Add),
            "data" => self.data.open = true,
            "new" => self.data.new.open = true,
            "transform" => self.transform.open = true,
            // The first phase over the first structure, once there is one.
            "phase" => {
                w.phase = Some(1);
                self.objects_tab = ObjectsTab::Phases;
            }
            "export" => {
                self.open_export();
                return true;
            }
            "render" => w.render = true,
            _ => return false,
        }
        true
    }

    /// Switches tools; atoms picked for a measurement are let go.
    pub fn set_tool(&mut self, tool: Tool) {
        if tool != self.tool {
            self.picks.clear();
        }
        self.tool = tool;
    }

    /// What a mouse drag or click in the 3D view does: the view tool, or
    /// in edit mode what its tool does besides editing.
    pub fn mouse_tool(&self) -> Tool {
        match (self.edit.active, self.edit.tool) {
            (false, _) => self.tool,
            (true, EditTool::Select) => Tool::Select,
            (true, EditTool::Move | EditTool::Turn | EditTool::Add | EditTool::Adsorb) => {
                Tool::Rotate
            }
        }
    }

    /// The tool named in the status bar.
    fn tool_name(&self) -> &'static str {
        if self.edit.active { self.edit.tool.name() } else { self.tool.name() }
    }

    /// The status line hint: the tool's, or how far a measurement got.
    fn tool_hint(&self) -> String {
        if self.edit.active {
            return self.edit.tool.hint().to_owned();
        }
        match self.tool.measures() {
            Some(kind) if !self.picks.is_empty() => format!(
                "{}: {} of {} atoms picked · click empty space or Esc to start over",
                kind.name(),
                self.picks.len(),
                kind.atoms()
            ),
            _ => self.tool.hint().to_owned(),
        }
    }

    /// Switches the lighting model and resets the shading to its defaults.
    pub fn set_lighting(&mut self, lighting: Lighting) {
        self.lighting = lighting;
        let Shading { stylize, pastel, .. } = self.shading;
        self.shading = Shading { stylize, pastel, ..Shading::of(lighting) };
    }

    /// The view direction a new window starts with.
    pub fn initial_camera() -> OrbitCamera {
        OrbitCamera { yaw: 0.55, pitch: 0.38, ..OrbitCamera::default() }
    }

    /// What the renderer draws, from the panels' choices.
    pub fn render_settings(&self) -> RenderSettings {
        let mut settings = RenderSettings::for_lighting(self.lighting);
        let shading = self.shading;
        settings.stylize = shading.stylize;
        settings.pastel = shading.pastel;
        settings.ambient_occlusion = shading.ambient_occlusion;
        settings.occlusion_radius = shading.occlusion_radius;
        settings.shadows = shading.shadows;
        settings.outlines = shading.outlines;
        settings.exposure = shading.exposure;
        settings.antialiasing = shading.antialiasing;
        settings.background = self.background;
        settings.show_atoms = self.show_models;
        settings.show_bonds = self.show_bonds;
        // Line content (cell edges, hydrogen bonds) follows the choices.
        settings.show_lines = true;
        // Sizes in points become physical pixels.
        let ppp = self.pixels_per_point;
        settings.line_width = self.line_width * ppp;
        settings.highlight = [ACCENT.r(), ACCENT.g(), ACCENT.b()];
        settings.highlight_width = (2.0 * ppp).round();
        settings.label_size = (14.0 * ppp).round();
        settings.point_label_color = [MEASURE.r(), MEASURE.g(), MEASURE.b()];
        if self.phases.is_empty() {
            self.style.apply(&mut settings, self.radius_scale, self.bond_radius);
        } else {
            self.style.apply_to_phases(&mut settings, self.bond_radius);
        }
        settings
    }

    /// Brings the Phases list of the Objects panel to the front.
    pub fn show_phase_list(&mut self) {
        self.objects_tab = ObjectsTab::Phases;
    }

    /// Frames the whole scene at once, without animation.
    pub fn frame_scene(&mut self) {
        self.animation = None;
        let aspect = self.viewport_aspect();
        self.camera.frame_sphere(self.scene_center, self.scene_radius, aspect);
    }

    /// Turns the view to orbit around `point` (an atom the user picked).
    pub fn center_on(&mut self, point: Vec3) {
        let mut to = self.camera;
        to.target = point;
        self.animate_to(self.now, to);
    }

    /// Frames the whole scene, animated.
    pub fn fit(&mut self) {
        self.fit_view(self.now);
    }

    pub fn update_scene_radius(&mut self, scene: &Scene) {
        self.scene_radius =
            scene.view_radius(self.style, &self.palette) * self.radius_scale.max(1.0);
    }

    pub fn viewport_aspect(&self) -> f32 {
        self.viewport_px[0] as f32 / self.viewport_px[1].max(1) as f32
    }

    pub fn is_animating(&self) -> bool {
        self.animation.is_some()
    }

    fn set_style(&mut self, style: AtomStyle) {
        if self.style == style {
            return;
        }
        // The polyhedral style brings its polyhedra and takes them along.
        let polyhedral = AtomStyle::Polyhedral;
        if (style == polyhedral) != (self.style == polyhedral) {
            self.show_polyhedra = style == polyhedral;
            self.actions.push(Action::PolyhedraChanged);
        }
        self.style = style;
        self.actions.push(Action::StyleChanged);
    }

    fn animate_to(&mut self, now: f64, to: OrbitCamera) {
        self.animation = Some(CameraAnimation { from: self.camera, to, start: now });
    }

    /// Turns the view so `direction` points at the viewer.
    pub fn view_toward(&mut self, now: f64, direction: Vec3) {
        if !direction.is_finite() || direction.length_squared() < 1e-12 {
            return;
        }
        let mut to = self.camera;
        to.look_along(direction);
        self.animate_to(now, to);
    }

    fn view_preset(&mut self, now: f64, preset: ViewPreset) {
        let mut to = self.camera;
        to.set_preset(preset);
        self.animate_to(now, to);
    }

    fn fit_view(&mut self, now: f64) {
        let mut to = self.camera;
        to.frame_sphere(self.scene_center, self.scene_radius, self.viewport_aspect());
        self.animate_to(now, to);
    }

    fn cancel_animation(&mut self) {
        if let Some(animation) = self.animation.take() {
            // Keep the projection the animation was heading to.
            self.camera.projection = animation.to.projection;
        }
    }

    fn advance_animation(&mut self, now: f64) {
        let Some(animation) = self.animation else { return };
        let t = ((now - animation.start) / VIEW_ANIMATION_SECS).clamp(0.0, 1.0) as f32;
        let eased = t * t * (3.0 - 2.0 * t);
        self.camera = OrbitCamera::lerp(&animation.from, &animation.to, eased);
        if t >= 1.0 {
            self.camera = animation.to;
            self.animation = None;
        }
    }
}

/// Compass axes of structures without a cell.
const CARTESIAN_AXES: [(Vec3, &str); 3] = [(Vec3::X, "x"), (Vec3::Y, "y"), (Vec3::Z, "z")];

/// The file's per-atom vector columns, magnetic moments first, with how
/// many atoms have a vector and the longest.
fn vector_sources(scene: &Scene) -> Vec<VectorSource> {
    let structure = &scene.structure;
    let none = BTreeMap::new();
    let n = structure.atoms.len();
    let mut sources: Vec<VectorSource> = vectors::vector_columns(structure)
        .into_iter()
        .filter_map(|name| {
            let v = vectors::vectors(structure, &name, &none)?;
            let atoms = (0..n as u32).filter(|&a| v.get(a).is_some_and(|x| x != glam::DVec3::ZERO));
            Some(VectorSource { atoms: atoms.count(), longest: v.longest(n), name })
        })
        .collect();
    sources.sort_by_key(|s| s.name != mergen3d_io::columns::MAGNETIC_MOMENT);
    sources
}

/// The panel `--tab` names: output, atoms, summary, symmetry, log, map,
/// diffraction, analysis or modes.
pub fn tab_named(name: &str) -> Option<Tab> {
    match name {
        "output" => Some(Tab::Output),
        "atoms" => Some(Tab::Atoms),
        "summary" => Some(Tab::Summary),
        "symmetry" => Some(Tab::Symmetry),
        "log" => Some(Tab::Log),
        "map" => Some(Tab::Map),
        "diffraction" => Some(Tab::Diffraction),
        "analysis" => Some(Tab::Analysis),
        "modes" => Some(Tab::Modes),
        _ => None,
    }
}

pub fn default_dock() -> DockState<Tab> {
    let mut dock = DockState::new(vec![Tab::Viewport]);
    let tree = dock.main_surface_mut();
    // The fraction is the share of the top (or left) node.
    let bottom = vec![
        Tab::Output,
        Tab::Atoms,
        Tab::Summary,
        Tab::Symmetry,
        Tab::Map,
        Tab::Diffraction,
        Tab::Analysis,
        Tab::Modes,
        Tab::Log,
    ];
    let [top, _output] = tree.split_below(NodeIndex::root(), 0.72, bottom);
    let [_viewport, _objects] = tree.split_left(top, 0.21, vec![Tab::Objects]);
    dock
}

/// Builds the whole window for one frame.
pub fn show(ui: &mut Ui, state: &mut UiState, dock: &mut DockState<Tab>) {
    let now = ui.input(|i| i.time);
    state.now = now;
    state.pixels_per_point = ui.ctx().pixels_per_point();
    state.advance_animation(now);
    if state.is_animating() {
        ui.ctx().request_repaint();
    }
    handle_shortcuts(ui.ctx(), state, now);
    // Files dropped on the window open; only the first if there are several.
    let (dropped, hovering) = ui.input(|i| {
        let dropped = i.raw.dropped_files.first().map(|f| f.path().to_path_buf());
        (dropped, !i.raw.hovered_files.is_empty())
    });
    if let Some(path) = dropped {
        state.actions.push(Action::Open(path));
    }
    state.drop_hover = hovering;

    let bar = |fill| Frame::new().fill(fill).inner_margin(Margin::symmetric(12, 0));
    egui::Panel::top("menu_bar")
        .resizable(false)
        .exact_size(36.0)
        .frame(bar(CHROME).inner_margin(Margin { left: 12, ..Margin::ZERO }))
        .show(ui, |ui| menu_bar(ui, state, now));
    egui::Panel::top("documents")
        .resizable(false)
        .exact_size(34.0)
        .frame(Frame::new().fill(BG))
        .show(ui, |ui| document_strip(ui, state));
    egui::Panel::top("toolbar")
        .resizable(false)
        .exact_size(40.0)
        .frame(bar(CHROME))
        .show(ui, |ui| toolbar(ui, state, now));
    egui::Panel::bottom("status_bar")
        .resizable(false)
        .exact_size(24.0)
        .frame(Frame::new().fill(CHROME))
        .show(ui, |ui| status_bar(ui, state));
    egui::Panel::left("tool_strip")
        .resizable(false)
        .exact_size(44.0)
        .frame(Frame::new().fill(CHROME))
        .show(ui, |ui| tool_strip(ui, state));
    egui::CentralPanel::default().frame(Frame::NONE.fill(BG)).show(ui, |ui| {
        let style = theme::dock_style(ui.style());
        // The tab bars underline the active tab of each leaf.
        let active_tabs: Vec<Tab> = dock
            .iter_leaves()
            .filter_map(|(_, leaf)| leaf.tabs.get(leaf.active.0).copied())
            .collect();
        DockArea::new(dock)
            .style(style)
            .show_close_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_leaf_collapse_buttons(false)
            .show_inside(ui, &mut Viewer { state, active_tabs });
        close::floating_windows(ui.ctx(), dock);
    });
    windows::show(ui.ctx(), state, now);
    volume_tools::show(ui.ctx(), state);
    timeline::lammps_types_window(ui.ctx(), state);
    video::show(ui.ctx(), state);
}

/// Tool and style shortcuts, ignored while a text field has focus.
fn handle_shortcuts(ctx: &egui::Context, state: &mut UiState, now: f64) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::COMMAND, Key::O) {
            state.actions.push(Action::OpenDialog);
        }
        if input.consume_key(Modifiers::COMMAND, Key::N) {
            state.data.new.open = true;
        }
        if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
            state.actions.push(Action::SaveAsDialog);
        }
        if input.consume_key(Modifiers::COMMAND, Key::S) {
            state.actions.push(Action::SaveProject);
        }
        // Next and previous tab, and closing one.
        let count = state.documents.len();
        if count > 1 {
            let active = state.active_document;
            let next = input.consume_key(Modifiers::COMMAND, Key::Tab)
                || input.consume_key(Modifiers::COMMAND, Key::PageDown);
            let previous = input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Tab)
                || input.consume_key(Modifiers::COMMAND, Key::PageUp);
            if next {
                state.actions.push(Action::SwitchDocument((active + 1) % count));
            } else if previous {
                state.actions.push(Action::SwitchDocument((active + count - 1) % count));
            }
            if input.consume_key(Modifiers::COMMAND, Key::W) {
                state.actions.push(Action::CloseDocument(active));
            }
        }
        // Ctrl+Shift+Z before Ctrl+Z, which would take it too.
        if input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || input.consume_key(Modifiers::COMMAND, Key::Y)
        {
            state.actions.push(Action::Redo);
        }
        if input.consume_key(Modifiers::COMMAND, Key::Z) {
            state.actions.push(Action::Undo);
        }
        // A move or turn under way takes the other keys.
        if edit::keys(input, state) {
            return;
        }
        let commands = [
            (Modifiers::COMMAND, Key::A, Action::SelectAll),
            (Modifiers::NONE, Key::Escape, Action::SelectNone),
            (Modifiers::COMMAND, Key::I, Action::InvertSelection),
            (Modifiers::COMMAND | Modifiers::SHIFT, Key::H, Action::ShowAll),
            (Modifiers::COMMAND, Key::H, Action::HideSelected),
        ];
        for (modifiers, key, action) in commands {
            if input.consume_key(modifiers, key) {
                state.actions.push(action);
            }
        }
        // Edit mode has its own keys for these letters.
        let viewing = !state.edit.active;
        for tool in Tool::ALL.into_iter().filter(|t| t.available() && viewing) {
            if input.consume_key(Modifiers::NONE, tool.key()) {
                state.set_tool(tool);
            }
        }
        for (key, style) in [
            (Key::Num1, AtomStyle::BallAndStick),
            (Key::Num2, AtomStyle::SpaceFilling),
            (Key::Num3, AtomStyle::Polyhedral),
            (Key::Num4, AtomStyle::Wireframe),
            (Key::Num5, AtomStyle::Stick),
        ] {
            if input.consume_key(Modifiers::NONE, key) {
                state.set_style(style);
            }
        }
        if input.consume_key(Modifiers::NONE, Key::Home) {
            state.fit_view(now);
        }
        // Playback, while a trajectory is shown.
        if state.timeline.is_some() {
            let keys = [
                (Modifiers::NONE, Key::Space, timeline::PlaybackAction::Toggle),
                (Modifiers::NONE, Key::ArrowLeft, timeline::PlaybackAction::Step(-1)),
                (Modifiers::NONE, Key::ArrowRight, timeline::PlaybackAction::Step(1)),
                (Modifiers::SHIFT, Key::ArrowLeft, timeline::PlaybackAction::Step(-10)),
                (Modifiers::SHIFT, Key::ArrowRight, timeline::PlaybackAction::Step(10)),
            ];
            for (modifiers, key, action) in keys {
                if input.consume_key(modifiers, key) {
                    state.actions.push(Action::Playback(action));
                }
            }
            if input.consume_key(Modifiers::NONE, Key::K) {
                state.add_camera_key();
            }
        }
    });
}

struct Viewer<'a> {
    state: &'a mut UiState,
    active_tabs: Vec<Tab>,
}

impl egui_dock::TabViewer for Viewer<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::unique(("mergen3d_tab", *tab))
    }

    fn title(&mut self, tab: &mut Tab) -> egui::WidgetText {
        let title = match tab {
            Tab::Objects => "STYLE & OBJECTS",
            Tab::Viewport => "3D VIEW",
            Tab::Output => "OUTPUT",
            Tab::Atoms => "ATOMS",
            Tab::Summary => "SUMMARY",
            Tab::Symmetry => "SYMMETRY",
            Tab::Log => "LOG",
            Tab::Map => "2D MAP",
            Tab::Diffraction => "DIFFRACTION",
            Tab::Analysis => "ANALYSIS",
            Tab::Modes => "MODES",
        };
        // No color: the dock tints active and inactive titles.
        RichText::new(title).font(theme::mono(10.5)).extra_letter_spacing(1.2).into()
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        match tab {
            Tab::Objects => panels::objects(ui, self.state),
            Tab::Viewport => viewport::show(ui, self.state),
            Tab::Output => panels::output(ui, self.state),
            Tab::Atoms => atoms::show(ui, self.state),
            Tab::Summary => panels::summary(ui, self.state),
            Tab::Symmetry => panels::symmetry(ui, self.state),
            Tab::Log => panels::log(ui, self.state),
            Tab::Map => map::show(ui, self.state),
            Tab::Diffraction => diffraction::show(ui, self.state),
            Tab::Analysis => analysis::show(ui, self.state),
            Tab::Modes => modes::show(ui, self.state),
        }
    }

    fn on_tab_button(&mut self, tab: &mut Tab, response: &egui::Response) {
        if self.active_tabs.contains(tab) {
            theme::underline_active_tab(response);
        }
    }

    fn is_closeable(&self, _tab: &Tab) -> bool {
        false
    }

    fn clear_background(&self, tab: &Tab) -> bool {
        *tab != Tab::Viewport
    }

    fn scroll_bars(&self, tab: &Tab) -> [bool; 2] {
        match tab {
            Tab::Objects => [false, true],
            Tab::Viewport
            | Tab::Output
            | Tab::Atoms
            | Tab::Summary
            | Tab::Symmetry
            | Tab::Log
            | Tab::Map
            | Tab::Diffraction
            | Tab::Analysis
            | Tab::Modes => [false, false],
        }
    }
}

/// Monospace caps caption in front of a toolbar group.
fn caption(ui: &mut Ui, text: &str) {
    ui.label(theme::caps(text, 10.0, TEXT_MUTED));
}

fn menu_bar(ui: &mut Ui, state: &mut UiState, now: f64) {
    ui.horizontal_centered(|ui| {
        widgets::logo(ui, 18.0);
        ui.add_space(4.0);
        ui.label(theme::caps("MERGEN3D", 12.0, TEXT_STRONG).extra_letter_spacing(3.0));
        ui.label(
            RichText::new(concat!("v", env!("CARGO_PKG_VERSION")))
                .font(theme::mono(10.0))
                .color(TEXT_MUTED),
        );
        ui.add_space(10.0);
        egui::MenuBar::new().ui(ui, |ui| menus(ui, state, now));
        ui.with_layout(Layout::right_to_left(Align::Center), command_field);
    });
}

/// Undo and Redo, named after what they would do.
fn undo_redo_items(ui: &mut Ui, state: &mut UiState) {
    let items = [
        ("Undo", "Ctrl+Z", state.edit.undo.clone(), Action::Undo),
        ("Redo", "Ctrl+Y", state.edit.redo.clone(), Action::Redo),
    ];
    for (verb, shortcut, what, action) in items {
        let label = what.as_deref().map_or_else(|| verb.to_owned(), |d| format!("{verb} {d}"));
        if ui.add_enabled(what.is_some(), Button::new(label).shortcut_text(shortcut)).clicked() {
            state.actions.push(action);
        }
    }
}

fn menus(ui: &mut Ui, state: &mut UiState, now: f64) {
    ui.menu_button("File", |ui| {
        if ui.add(Button::new("New Structure...").shortcut_text("Ctrl+N")).clicked() {
            state.data.new.open = true;
        }
        if ui.add(Button::new("Open...").shortcut_text("Ctrl+O")).clicked() {
            state.actions.push(Action::OpenDialog);
        }
        if ui
            .button("Open NEB Folder...")
            .on_hover_text(
                "A folder of VASP NEB images 00, 01, … (CONTCAR, else POSCAR in each) \
                 opened as the frames of one trajectory",
            )
            .clicked()
        {
            state.actions.push(Action::OpenNebDialog);
        }
        if ui
            .add(Button::new("Save Project").shortcut_text("Ctrl+S"))
            .on_hover_text("Structures, phases and view in one .mergen file")
            .clicked()
        {
            state.actions.push(Action::SaveProject);
        }
        if ui.button("Save Project As...").clicked() {
            state.actions.push(Action::SaveProjectAs);
        }
        if ui.add(Button::new("Save Structure As...").shortcut_text("Ctrl+Shift+S")).clicked() {
            state.actions.push(Action::SaveAsDialog);
        }
        let volume = state.volume.is_some();
        if ui
            .add_enabled(volume, Button::new("Save Volumetric Data As..."))
            .on_disabled_hover_text("The open file has no volumetric data")
            .clicked()
        {
            state.actions.push(Action::SaveVolumeDialog);
        }
        ui.separator();
        if ui.button("Export Image...").clicked() {
            state.open_export();
        }
        if ui
            .button("Render Image...")
            .on_hover_text("A path traced image: light, materials and samples")
            .clicked()
        {
            state.windows.render = true;
        }
        if ui
            .button("Export Video...")
            .on_hover_text(
                "The trajectory's frames, or a camera animation, as an MP4, GIF or PNG sequence",
            )
            .clicked()
        {
            state.open_video();
        }
        let trajectory = state.timeline.as_ref().is_some_and(|t| !t.camera_only);
        if ui
            .add_enabled(trajectory, Button::new("Save Trajectory As..."))
            .on_hover_text(
                "Frames of the open trajectory as an XDATCAR, extended XYZ, LAMMPS dump or ASE trajectory",
            )
            .on_disabled_hover_text("No trajectory is open")
            .clicked()
        {
            state.windows.save_trajectory = true;
        }
        ui.separator();
        if ui.button("Exit").clicked() {
            state.actions.push(Action::Quit);
        }
    });
    ui.menu_button("Edit", |ui| {
        undo_redo_items(ui, state);
        ui.separator();
        let items = [
            ("Select All", "Ctrl+A", Action::SelectAll),
            ("Select None", "Esc", Action::SelectNone),
            ("Invert Selection", "Ctrl+I", Action::InvertSelection),
            ("Hide Selected", "Ctrl+H", Action::HideSelected),
            ("Show Hidden", "Ctrl+Shift+H", Action::ShowAll),
        ];
        for (i, (label, shortcut, action)) in items.into_iter().enumerate() {
            if i == 3 {
                ui.separator();
            }
            if ui.add(Button::new(label).shortcut_text(shortcut)).clicked() {
                state.actions.push(action);
            }
        }
        ui.menu_button("Select", |ui| select_menu(ui, state));
        ui.separator();
        if ui.button("Bonds...").clicked() {
            state.windows.bonds = true;
        }
        if ui
            .button("Edit Data...")
            .on_hover_text("Cell, space group and sites as numbers")
            .clicked()
        {
            state.data.open = true;
        }
        if ui
            .button("Transform...")
            .on_hover_text(
                "Supercell, cell matrix, Niggli or standard cell, strain, doping, slab, interface",
            )
            .clicked()
        {
            state.transform.open = true;
        }
    });
    ui.menu_button("View", |ui| {
        projection_radios(ui, state);
        ui.separator();
        ui.menu_button("View Along", |ui| view_along_buttons(ui, state, now));
        if ui.button("Fit to Window    Home").clicked() {
            state.fit_view(now);
        }
        ui.separator();
        let trajectory = state.timeline.as_ref().is_some_and(|t| !t.camera_only);
        let mut animating = state.camera_clock.is_some();
        if ui
            .add_enabled(!trajectory, egui::Checkbox::new(&mut animating, "Camera Animation"))
            .on_hover_text("A timeline for camera keys and a turntable, for a video of the view")
            .on_disabled_hover_text("The trajectory's strip takes the camera keys")
            .changed()
        {
            state.toggle_camera_animation();
        }
        ui.checkbox(&mut state.show_rulers, "Rulers");
        ui.checkbox(&mut state.continuous, "Continuous Redraw")
            .on_hover_text("Redraw every frame to measure FPS");
        if ui.button("Reset Layout").clicked() {
            state.actions.push(Action::ResetLayout);
        }
    });
    ui.menu_button("Objects", |ui| {
        if ui.button("Properties...").clicked() {
            state.windows.properties = true;
        }
        if ui.button("Boundary...").clicked() {
            state.windows.boundary = true;
        }
        if ui.button("Bonds...").clicked() {
            state.windows.bonds = true;
        }
        if ui.button("Polyhedra...").clicked() {
            state.windows.polyhedra = true;
        }
        if ui.add_enabled(state.built.periodic, Button::new("Lattice Planes...")).clicked() {
            state.windows.planes = true;
        }
        if ui.button("Vectors...").clicked() {
            state.windows.vectors = true;
        }
        if ui
            .add_enabled(state.volume.is_some(), Button::new("Isosurfaces..."))
            .on_disabled_hover_text("Open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file with a grid")
            .clicked()
        {
            state.windows.isosurfaces = true;
        }
        if ui
            .add_enabled(state.volume.is_some(), Button::new("Slices..."))
            .on_disabled_hover_text("Open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file with a grid")
            .clicked()
        {
            state.windows.slices = true;
        }
        if ui
            .add_enabled(state.volume.is_some(), Button::new("Volume Rendering..."))
            .on_disabled_hover_text("Open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file with a grid")
            .clicked()
        {
            state.windows.volume_render = true;
        }
        if ui.button("Measurements...").clicked() {
            state.windows.measurements = true;
        }
        if ui.button("Orientation...").clicked() {
            state.windows.orientation = true;
        }
    });
    ui.menu_button("Utilities", |ui| utilities_items(ui, state));
    ui.menu_button("Help", |ui| {
        if ui.button("About MERGEN3D").clicked() {
            state.windows.about = true;
        }
    });
}

/// Edit › Select: atoms by element, site, Wyckoff position or symmetry.
fn select_menu(ui: &mut Ui, state: &mut UiState) {
    let mut chosen = None;
    ui.menu_button("Element", |ui| {
        for &element in &state.built.elements {
            if ui.button(format!("{}  {}", element.symbol(), element.name())).clicked() {
                chosen = Some(SelectBy::Element(element));
            }
        }
    });
    ui.menu_button("Site", |ui| {
        ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
            for (i, site) in state.info.sites.iter().enumerate() {
                let text = if site.wyckoff.is_empty() {
                    site.label.clone()
                } else {
                    format!("{}  {}", site.label, site.wyckoff)
                };
                if ui.button(text).clicked() {
                    chosen = Some(SelectBy::Site(i as u32));
                }
            }
        });
    });
    let wyckoff = &state.built.wyckoff;
    ui.add_enabled_ui(!wyckoff.is_empty(), |ui| {
        ui.menu_button("Wyckoff Position", |ui| {
            for (letter, elements, atoms) in wyckoff {
                let text = format!("{letter}  {elements}  ({} atoms)", group_thousands(*atoms));
                if ui.button(text).clicked() {
                    chosen = Some(SelectBy::Wyckoff(*letter));
                }
            }
        });
    })
    .response
    .on_disabled_hover_text("No space group was found for this structure");
    let any = state.status.selected > 0;
    if ui
        .add_enabled(any, Button::new("Equivalent Atoms"))
        .on_hover_text("Atoms equivalent by symmetry to a selected one")
        .on_disabled_hover_text("Select atoms first")
        .clicked()
    {
        chosen = Some(SelectBy::Equivalent);
    }
    // A click in the height field must not close the menu, as any click
    // in a menu does by default.
    let config = egui::containers::menu::MenuConfig::new()
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    egui::containers::menu::SubMenuButton::new("Below Height")
        .config(config)
        .ui(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Below");
                widgets::number_field(ui, &mut state.select_below, -1e4..=1e4, 0.05, 2, 72.0)
                    .on_hover_text(
                        "Along the normal of the a–b plane (z for a molecule), from the origin",
                    );
                ui.label("Å");
                if ui.button("Select").clicked() {
                    state.actions.push(Action::SelectBelow(state.select_below));
                    ui.close();
                }
            });
            ui.label(
                RichText::new("Then Fix in the edit panel holds them (selective dynamics).")
                    .font(theme::mono(10.5))
                    .color(TEXT_MUTED),
            );
        })
        .0
        .on_hover_text("Atoms lower than a height: a slab's bottom layers");
    if let Some(by) = chosen {
        state.actions.push(Action::SelectBy(by));
    }
}

fn utilities_items(ui: &mut Ui, state: &mut UiState) {
    let volume = state.volume.is_some();
    let needs_grid = "Open a CHGCAR, LOCPOT, ELFCAR, cube or XSF file with a grid";
    if ui
        .add_enabled(volume, Button::new("Volume Arithmetic..."))
        .on_hover_text("New fields from a formula over the data and other files, such as A - B - C")
        .on_disabled_hover_text(needs_grid)
        .clicked()
    {
        state.windows.arithmetic = true;
    }
    if ui
        .add_enabled(volume, Button::new("Sphere Integrals..."))
        .on_hover_text("Charge, moment or any field summed over spheres around atoms or a point")
        .on_disabled_hover_text(needs_grid)
        .clicked()
    {
        state.windows.integrals = true;
    }
    ui.separator();
    let crystal = state.diffraction.has_crystal();
    let needs_crystal = "Open a crystal: a structure with a periodic cell";
    if ui
        .add_enabled(crystal, Button::new("Powder Diffraction Pattern..."))
        .on_hover_text("X-ray and neutron powder patterns, the peak table and a measured overlay")
        .on_disabled_hover_text(needs_crystal)
        .clicked()
    {
        state.actions.push(Action::ShowDiffraction(crate::diffraction::View::Powder));
    }
    if ui
        .add_enabled(crystal, Button::new("Electron Diffraction..."))
        .on_hover_text("The spots of a zone axis, kinematically (SAED)")
        .on_disabled_hover_text(needs_crystal)
        .clicked()
    {
        state.actions.push(Action::ShowDiffraction(crate::diffraction::View::Electron));
    }
    ui.separator();
    let atoms = state.analysis.sites.has_atoms();
    let needs_atoms = "Open a structure";
    if ui
        .add_enabled(atoms, Button::new("Coordination & Bond Valence..."))
        .on_hover_text(
            "Each site's neighbours, bond-valence sum, oxidation state and polyhedron distortion",
        )
        .on_disabled_hover_text(needs_atoms)
        .clicked()
    {
        state.actions.push(Action::ShowAnalysis(crate::analysis::View::Sites));
    }
    if ui
        .add_enabled(atoms, Button::new("Radial Distribution..."))
        .on_hover_text("Partial and total g(r), and running coordination numbers")
        .on_disabled_hover_text(needs_atoms)
        .clicked()
    {
        state.actions.push(Action::ShowAnalysis(crate::analysis::View::Rdf));
    }
    if ui
        .add_enabled(crystal, Button::new("Crystal Shape (Wulff)..."))
        .on_hover_text("The equilibrium shape from surface energies of face families")
        .on_disabled_hover_text(needs_crystal)
        .clicked()
    {
        state.actions.push(Action::ShowAnalysis(crate::analysis::View::Wulff));
    }
    if ui
        .add_enabled(state.analysis.md.has_source(), Button::new("Molecular Dynamics..."))
        .on_hover_text(
            "Energy, temperature, distances and bond lengths against time, mean squared \
             displacement and the radial distribution averaged over the run",
        )
        .on_disabled_hover_text("Open a trajectory")
        .clicked()
    {
        state.actions.push(Action::ShowAnalysis(crate::analysis::View::Md));
    }
    ui.add_enabled(false, Button::new("Symmetry...")).on_disabled_hover_text(
        "The symmetry panel with its tolerances is planned for a later phase",
    );
}

/// Placeholder for the command palette (Phase 10).
fn command_field(ui: &mut Ui) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(280.0, ui.available_height()), Sense::hover());
    let painter = ui.painter();
    painter.vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, LINE));
    let x = widgets::cell(
        ui,
        rect,
        rect.left() + 12.0,
        RichText::new(">").font(theme::mono(11.0)),
        TEXT_DISABLED,
    );
    widgets::cell(
        ui,
        rect,
        x + 8.0,
        RichText::new("Run command…").font(theme::mono(11.0)),
        TEXT_DISABLED,
    );
    let kbd = Rect::from_center_size(pos2(rect.right() - 40.0, rect.center().y), vec2(52.0, 18.0));
    painter.rect_stroke(kbd, 2.0, Stroke::new(1.0, theme::LINE_STRONG), egui::StrokeKind::Inside);
    painter.text(kbd.center(), egui::Align2::CENTER_CENTER, "CTRL K", theme::mono(9.5), TEXT_MUTED);
    response.on_hover_text("The command palette arrives in Phase 10");
}

fn document_strip(ui: &mut Ui, state: &mut UiState) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(4.0);
        let closable = state.documents.len() > 1;
        let mut clicked = None;
        let mut closed = None;
        for (i, tab) in state.documents.iter().enumerate() {
            let active = i == state.active_document;
            let response = document_tab(ui, i + 1, tab, active, closable);
            let tip = match (&state.documents_locked, active) {
                (Some(why), false) => format!(
                    "{}
{why}",
                    tab.tooltip
                ),
                _ => tab.tooltip.clone(),
            };
            if response.close || response.tab.middle_clicked() && closable {
                closed = Some(i);
            } else if response.tab.on_hover_text(tip).clicked() && !active {
                clicked = Some(i);
            }
        }
        if let Some(i) = closed {
            state.actions.push(Action::CloseDocument(i));
        } else if let Some(i) = clicked {
            state.actions.push(Action::SwitchDocument(i));
        }
        ui.add_space(4.0);
        if icons::button(ui, Icon::Plus, 26.0, false, true)
            .on_hover_text("Open a structure in a new tab (Ctrl+O)")
            .clicked()
        {
            state.actions.push(Action::OpenDialog);
        }
    });
}

/// What a document tab was clicked for.
struct TabResponse {
    tab: egui::Response,
    /// Its close button was clicked.
    close: bool,
}

/// The tab of an open structure: index, name and size, underlined when
/// active; a close button shows on the active or hovered tab.
fn document_tab(
    ui: &mut Ui,
    index: usize,
    tab: &DocumentTab,
    active: bool,
    closable: bool,
) -> TabResponse {
    let index_text = RichText::new(format!("{index:02}")).font(theme::mono(10.0));
    let name_text = RichText::new(tab.name.as_str()).size(13.0);
    let meta_text = RichText::new(tab.meta.as_str()).font(theme::mono(10.0));
    let widths: Vec<f32> = [index_text.clone(), name_text.clone(), meta_text.clone()]
        .into_iter()
        .map(|t| {
            egui::WidgetText::from(t)
                .into_galley(
                    ui,
                    Some(egui::TextWrapMode::Extend),
                    f32::INFINITY,
                    egui::TextStyle::Body,
                )
                .size()
                .x
        })
        .collect();
    let close_width = if closable { 18.0 } else { 0.0 };
    let width = 14.0 + widths.iter().sum::<f32>() + 16.0 + 16.0 + close_width;
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, ui.available_height()), Sense::click());
    let painter = ui.painter();
    if response.hovered() && !active {
        painter.rect_filled(rect, 0.0, theme::HOVER);
    }
    let (strong, muted) =
        if active { (TEXT_STRONG, TEXT_MUTED) } else { (TEXT_MUTED, theme::TEXT_DISABLED) };
    let mut x = rect.left() + 14.0;
    x = widgets::cell(ui, rect, x, index_text, muted) + 8.0;
    x = widgets::cell(ui, rect, x, name_text, strong) + 8.0;
    widgets::cell(ui, rect, x, meta_text, muted);
    let painter = ui.painter();
    painter.vline(rect.right() - 0.5, rect.y_range(), Stroke::new(1.0, LINE_SOFT));
    if active {
        let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max);
        painter.rect_filled(bar, 0.0, ACCENT);
    }
    let mut close = false;
    if closable && (active || response.hovered()) {
        let center = pos2(rect.right() - 16.0, rect.center().y);
        let button = Rect::from_center_size(center, vec2(16.0, 16.0));
        let id = ui.make_persistent_id(("close_document", index));
        let hit = ui.interact(button, id, Sense::click());
        let color = if hit.hovered() { TEXT_STRONG } else { TEXT_MUTED };
        if hit.hovered() {
            ui.painter().rect_filled(button, 2.0, theme::RAISED);
        }
        let d = 3.5;
        let stroke = Stroke::new(1.2, color);
        let painter = ui.painter();
        painter.line_segment([center + vec2(-d, -d), center + vec2(d, d)], stroke);
        painter.line_segment([center + vec2(-d, d), center + vec2(d, -d)], stroke);
        close = hit.on_hover_text("Close (Ctrl+W)").clicked();
    }
    TabResponse { tab: response, close }
}

fn projection_radios(ui: &mut Ui, state: &mut UiState) {
    let mut projection = state.camera.projection;
    ui.radio_value(&mut projection, Projection::Perspective, "Perspective");
    ui.radio_value(&mut projection, Projection::Orthographic, "Orthographic");
    set_projection(state, projection);
}

fn set_projection(state: &mut UiState, projection: Projection) {
    if projection != state.camera.projection {
        state.cancel_animation();
        state.camera.projection = projection;
    }
}

fn view_along_buttons(ui: &mut Ui, state: &mut UiState, now: f64) {
    let presets = [
        ("a axis", ViewPreset::ALONG_A),
        ("b axis", ViewPreset::ALONG_B),
        ("c axis", ViewPreset::ALONG_C),
        ("-a axis", ViewPreset::Left),
        ("-b axis", ViewPreset::Front),
        ("-c axis", ViewPreset::Bottom),
    ];
    for (label, preset) in presets {
        if ui.button(label).clicked() {
            state.view_preset(now, preset);
        }
    }
}

fn toolbar(ui: &mut Ui, state: &mut UiState, now: f64) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let size = 30.0;
        caption(ui, "File");
        if icons::button(ui, Icon::New, size, false, true)
            .on_hover_text("New structure: an empty molecule or crystal (Ctrl+N)")
            .clicked()
        {
            state.data.new.open = true;
        }
        if icons::button(ui, Icon::Open, size, false, true)
            .on_hover_text("Open a structure file (Ctrl+O), or drop one on the window")
            .clicked()
        {
            state.actions.push(Action::OpenDialog);
        }
        if icons::button(ui, Icon::Save, size, false, true)
            .on_hover_text(
                "Save the project: structures, phases and view in one .mergen file (Ctrl+S)",
            )
            .clicked()
        {
            state.actions.push(Action::SaveProject);
        }
        if icons::button(ui, Icon::Export, size, false, true)
            .on_hover_text("Export an image of the 3D view")
            .clicked()
        {
            state.open_export();
        }
        group_gap(ui);
        caption(ui, "Edit");
        let undo = state.edit.undo.as_deref();
        if icons::button(ui, Icon::Undo, size, false, undo.is_some())
            .on_hover_text(undo.map_or("Nothing to undo".into(), |d| format!("Undo {d} (Ctrl+Z)")))
            .clicked()
        {
            state.actions.push(Action::Undo);
        }
        let redo = state.edit.redo.as_deref();
        if icons::button(ui, Icon::Redo, size, false, redo.is_some())
            .on_hover_text(redo.map_or("Nothing to redo".into(), |d| format!("Redo {d} (Ctrl+Y)")))
            .clicked()
        {
            state.actions.push(Action::Redo);
        }
        group_gap(ui);
        caption(ui, "View");
        let axes = [Segment::new("a"), Segment::new("b"), Segment::new("c")];
        let presets = [ViewPreset::ALONG_A, ViewPreset::ALONG_B, ViewPreset::ALONG_C];
        for ((response, preset), axis) in widgets::segmented(ui, "axes", &axes, None, 30.0)
            .into_iter()
            .zip(presets)
            .zip(["a", "b", "c"])
        {
            if response.on_hover_text(format!("View along {axis}")).clicked() {
                state.view_preset(now, preset);
            }
        }
        if icons::button(ui, Icon::Fit, size, false, true)
            .on_hover_text("Fit to window (Home)")
            .clicked()
        {
            state.fit_view(now);
        }
        group_gap(ui);
        caption(ui, "Proj");
        let projections = [Projection::Perspective, Projection::Orthographic];
        let selected = projections.iter().position(|&p| p == state.camera.projection);
        let segments = [Segment::new("PERSP"), Segment::new("ORTHO")];
        for (response, projection) in widgets::segmented(ui, "projection", &segments, selected, 0.0)
            .into_iter()
            .zip(projections)
        {
            if response.clicked() {
                set_projection(state, projection);
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let response = widgets::outline_toggle(ui, "Render", state.path_traced, 0.0)
                .on_hover_text("Path trace the 3D view: real shadows, reflections and glass");
            if response.clicked() {
                state.path_traced = !state.path_traced;
                if state.path_traced {
                    state.windows.render = true;
                }
            }
            group_gap(ui);
            egui::MenuBar::new().ui(ui, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let label = |text: &str| theme::caps(text, 10.5, TEXT);
                    ui.menu_button(label("Utilities"), |ui| utilities_items(ui, state));
                    ui.menu_button(label("Properties"), |ui| {
                        let tabs = [
                            ("General & Lighting...", PropertiesTab::General),
                            ("Atoms...", PropertiesTab::Atoms),
                            ("Bonds...", PropertiesTab::Bonds),
                        ];
                        for (text, tab) in tabs {
                            if ui.button(text).clicked() {
                                state.windows.properties = true;
                                state.windows.properties_tab = tab;
                            }
                        }
                        ui.separator();
                        if ui.button("Boundary...").clicked() {
                            state.windows.boundary = true;
                        }
                        if ui.button("Orientation...").clicked() {
                            state.windows.orientation = true;
                        }
                    });
                    let color = if state.edit.active { ACCENT } else { TEXT };
                    if ui
                        .add(
                            Button::new(theme::caps("Edit Data", 10.5, color))
                                .selected(state.edit.active),
                        )
                        .on_hover_text(if state.edit.active {
                            "Leave edit mode (Tab)"
                        } else {
                            "Edit the structure: move, turn, add and delete atoms (Tab)"
                        })
                        .clicked()
                    {
                        edit::toggle(state);
                    }
                });
            });
        });
    });
}

fn group_gap(ui: &mut Ui) {
    ui.add_space(6.0);
    widgets::divider(ui, 22.0);
    ui.add_space(6.0);
}

fn tool_strip(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(6.0);
    if state.edit.active {
        edit_strip(ui, state);
        return;
    }
    for tool in Tool::ALL {
        let available = tool.available();
        let key = format!("{:?}", tool.key());
        let response = widgets::tool_button(ui, tool.icon(), &key, state.tool == tool, available);
        let tip = match tool.phase() {
            None => format!("{}  ({key})\n{}", tool.name(), tool.hint()),
            Some(phase) => format!("{}: {} (Phase {phase})", tool.name(), tool.hint()),
        };
        if response.on_hover_text(tip).clicked() {
            state.set_tool(tool);
        }
        if tool == Tool::Translate {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().hline(
                rect.shrink2(vec2(10.0, 0.0)).x_range(),
                rect.center().y,
                Stroke::new(1.0, LINE),
            );
        }
    }
}

/// Edit mode's tools, and the way back to viewing.
fn edit_strip(ui: &mut Ui, state: &mut UiState) {
    for tool in EditTool::ALL {
        let selected = state.edit.tool == tool;
        let response = widgets::tool_button(ui, tool.icon(), tool.key(), selected, true);
        if response
            .on_hover_text(format!(
                "{}
{}",
                tool.name(),
                tool.hint()
            ))
            .clicked()
        {
            state.edit.tool = tool;
        }
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(
        rect.shrink2(vec2(10.0, 0.0)).x_range(),
        rect.center().y,
        Stroke::new(1.0, LINE),
    );
    if widgets::tool_button(ui, Icon::Rotate, "Tab", false, true)
        .on_hover_text("Leave edit mode (Tab): back to the view tools")
        .clicked()
    {
        edit::toggle(state);
    }
}

fn status_bar(ui: &mut Ui, state: &UiState) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        // Ready marker: a small accent square in front of the message.
        let (rect, _) = ui.allocate_exact_size(vec2(19.0, ui.available_height()), Sense::hover());
        let marker =
            Rect::from_center_size(pos2(rect.right() - 3.5, rect.center().y), vec2(7.0, 7.0));
        ui.painter().rect_filled(marker, 0.0, ACCENT);
        // The message, the tool and the projection share what the readouts
        // on the right leave (their width as measured last time); a long
        // message is shortened.
        let right_id = egui::Id::unique("status_bar_right");
        let right = ui.data(|d| d.get_temp::<f32>(right_id)).unwrap_or(0.0);
        let room = ui.available_width() - right - STATUS_TOOL_WIDTH;
        let message = widgets::shortened(ui, &state.status.message.to_uppercase(), room - 24.0);
        widgets::status_cell(ui, "", &message, false);
        widgets::status_cell(ui, "Tool", &state.tool_name().to_uppercase(), false);
        let projection = match state.camera.projection {
            Projection::Perspective => "PERSP",
            Projection::Orthographic => "ORTHO",
        };
        widgets::status_cell(ui, "Proj", projection, false);
        // The hint takes what is left, shortened if need be.
        let room = ui.available_width() - right - 24.0;
        if room > 60.0 {
            ui.add_space(12.0);
            let size = vec2(room, ui.available_height());
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                let hint = RichText::new(state.tool_hint()).size(11.5).color(TEXT_MUTED);
                ui.add(egui::Label::new(hint).truncate());
            });
        }

        let readouts = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            widgets::status_cell(ui, "Atoms", &group_thousands(state.status.atoms), true);
            if state.status.hidden > 0 {
                widgets::status_cell(ui, "Hidden", &group_thousands(state.status.hidden), true);
            }
            if state.status.selected > 0 {
                widgets::status_cell(ui, "Sel", &group_thousands(state.status.selected), true);
            }
            if let Some(grid) = state.volume.as_ref().and_then(|v| v.stored_text()) {
                widgets::status_cell(ui, "Grid", &grid, true);
            }
            let frame = if state.status.fps > 0.0 {
                format!("{:.0} FPS · {:.2} ms", state.status.fps, state.status.frame_ms)
            } else {
                format!("{:.2} ms", state.status.frame_ms)
            };
            widgets::status_cell(ui, "Frame", &frame, true);
            let [w, h] = state.viewport_px;
            widgets::status_cell(ui, "View", &format!("{w}×{h}"), true);
            let gpu = format!("{} · {:.1} MB", state.status.gpu, state.status.gpu_mb);
            widgets::status_cell(ui, "GPU", &gpu, true);
            ui.min_rect().width()
        });
        // No repaint for it: the readouts change with every frame.
        ui.data_mut(|d| d.insert_temp(right_id, readouts.inner));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_shortcuts_are_unique() {
        let mut keys: Vec<Key> = Tool::ALL.iter().map(|t| t.key()).collect();
        keys.sort_by_key(|k| format!("{k:?}"));
        keys.dedup();
        assert_eq!(keys.len(), Tool::ALL.len());
        // Style shortcuts use digits, so they never clash with tool letters.
        assert!(!keys.contains(&Key::Num1) && !keys.contains(&Key::Num2));
    }

    #[test]
    fn measuring_tools_take_their_atoms_and_let_go_on_switching() {
        assert!(Tool::ALL.into_iter().all(Tool::available));
        let kinds: Vec<usize> =
            Tool::ALL.into_iter().filter_map(Tool::measures).map(MeasureKind::atoms).collect();
        assert_eq!(kinds, [2, 3, 4]);
        let mut state =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        state.set_tool(Tool::Angle);
        state.picks = vec![3, 7];
        assert!(state.tool_hint().starts_with("Angle: 2 of 3 atoms picked"));
        state.set_tool(Tool::Angle);
        assert_eq!(state.picks, [3, 7]);
        state.set_tool(Tool::Distance);
        assert!(state.picks.is_empty());
        assert_eq!(state.tool_hint(), Tool::Distance.hint());
    }

    #[test]
    fn every_window_name_opens_a_window() {
        let mut state =
            UiState::new(egui::TextureId::default(), LogBuffer::default(), String::new());
        for name in crate::cli::WINDOWS {
            assert!(state.show_window(name), "{name}");
        }
        assert!(!state.show_window("nothing"));
        let w = &state.windows;
        assert!(w.properties && w.boundary && w.bonds && w.polyhedra && w.planes);
        assert!(w.orientation && w.isosurfaces);
    }

    #[test]
    fn tab_text_colors_are_theme_colors() {
        let style = theme::dock_style(&egui::Style::default());
        assert_eq!(style.tab.active.text_color, TEXT_STRONG);
        assert_eq!(style.tab.inactive.text_color, TEXT_MUTED);
        assert_eq!(style.tab_bar.bg_fill, CHROME);
    }
}
