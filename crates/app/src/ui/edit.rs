//! Edit mode: its tools, the gizmo over the 3D view, Blender-style G and R
//! transforms (axis locks, typed values, Ctrl snapping) and the panel of
//! exact moves and turns. The Adsorb tool lives in [`super::adsorb`].

use std::f32::consts::{PI, TAU};

use egui::{
    Align2, Color32, Painter, PointerButton, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, pos2, vec2,
};
use glam::{DVec3, Mat4, Vec3};
use mergen3d_core::Element;
use mergen3d_render::OrbitCamera;

use super::adsorb::{self, AdsorbUi};
use super::close::{self, ShowWindow};
use super::commands::{Cmd, tip};
use super::icons::Icon;
use super::shortcuts::{Keymap, Shortcut};
use super::theme::{ACCENT, CHROME, LINE, TEXT, TEXT_MUTED, TEXT_STRONG, WARN, caps, mono};
use super::widgets::{self, Segment};
use super::{Action, UiState};
use crate::editor::Transform;

/// Axis colors of the gizmo and the compass: x or a, y or b, z or c.
pub const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(240, 119, 107),
    Color32::from_rgb(139, 209, 124),
    Color32::from_rgb(111, 168, 255),
];

/// Gizmo sizes, in points: arrow length, ring radii, the free handle's
/// half width and how near the pointer must come to grab a handle.
const ARROW: f32 = 72.0;
const RING: f32 = 58.0;
const VIEW_RING: f32 = 76.0;
const FREE_HANDLE: f32 = 6.0;
const GRAB: f32 = 7.0;

/// The dark rim under the gizmo's lines.
const HALO: Color32 = Color32::from_black_alpha(190);

/// Ctrl snaps moves to 0.1 Å (1/24 of a lattice vector along one) and
/// turns to 5°.
const SNAP_ANGSTROM: f64 = 0.1;
const SNAP_FRACTION: f64 = 24.0;
const SNAP_DEGREES: f64 = 5.0;

/// Radians a turn about an axis lying in the view plane takes per point of
/// sideways pointer motion.
const TURN_PER_POINT: f64 = 0.01;

/// The mouse tools of edit mode's strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditTool {
    Select,
    Move,
    Turn,
    Add,
    Adsorb,
}

impl EditTool {
    pub const ALL: [EditTool; 5] =
        [EditTool::Select, EditTool::Move, EditTool::Turn, EditTool::Add, EditTool::Adsorb];

    pub fn icon(self) -> Icon {
        match self {
            EditTool::Select => Icon::Select,
            EditTool::Move => Icon::Move,
            EditTool::Turn => Icon::Turn,
            EditTool::Add => Icon::AddAtom,
            EditTool::Adsorb => Icon::Adsorb,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            EditTool::Select => "Select",
            EditTool::Move => "Move",
            EditTool::Turn => "Turn",
            EditTool::Add => "Add",
            EditTool::Adsorb => "Adsorb",
        }
    }

    /// The command that starts the same thing from the keyboard: its key is
    /// printed on the tool's button.
    pub fn command(self) -> Option<Cmd> {
        match self {
            EditTool::Move => Some(Cmd::MoveAtoms),
            EditTool::Turn => Some(Cmd::TurnAtoms),
            EditTool::Add => Some(Cmd::AddElement),
            EditTool::Select | EditTool::Adsorb => None,
        }
    }

    pub fn hint(self, keymap: &Keymap) -> String {
        let (what, commands): (&str, &[(Cmd, &str)]) = match self {
            EditTool::Select => (
                "Click to select · drag a box",
                &[
                    (Cmd::MoveAtoms, "move"),
                    (Cmd::TurnAtoms, "turn"),
                    (Cmd::DeleteAtoms, "delete"),
                    (Cmd::DuplicateAtoms, "duplicate"),
                    (Cmd::ChangeElement, "element"),
                    (Cmd::EditMode, "leaves edit mode"),
                ],
            ),
            EditTool::Move => (
                "Drag an arrow along its axis or the square in the view plane · drag empty space to orbit",
                &[],
            ),
            EditTool::Turn => (
                "Drag a ring to turn about its axis or the outer ring about the view axis · drag empty space to orbit",
                &[],
            ),
            EditTool::Add => (
                "Click an atom to bond a new one to it, or empty space to place one there",
                &[(Cmd::AddElement, "picks the element")],
            ),
            EditTool::Adsorb => (
                "Click a marked site to put the molecule there; it stays selected · drag the arrows to adjust it",
                &[(Cmd::MoveAtoms, "moves it"), (Cmd::TurnAtoms, "turns it")],
            ),
        };
        let mut hint = what.to_owned();
        for (command, does) in commands {
            let keys = keymap.text(*command);
            if !keys.is_empty() {
                hint.push_str(&format!(" · {keys} {does}"));
            }
        }
        hint
    }
}

/// The axes the gizmo shows and the numeric panel uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisSet {
    /// x, y, z.
    Cartesian,
    /// a, b, c of the cell.
    Lattice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    Turn,
}

/// What a move or turn is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lock {
    /// Moves in the view plane; turns about the view axis.
    Free,
    /// Along or about axis 0, 1 or 2: x, y, z, or a, b, c if `lattice`.
    Axis { index: usize, lattice: bool },
}

impl Lock {
    fn name(self) -> &'static str {
        match self {
            Lock::Free => "view",
            Lock::Axis { index, lattice: false } => ["x", "y", "z"][index],
            Lock::Axis { index, lattice: true } => ["a", "b", "c"][index],
        }
    }

    fn color(self) -> Color32 {
        match self {
            Lock::Free => TEXT,
            Lock::Axis { index, .. } => AXIS_COLORS[index],
        }
    }
}

/// A move or turn following the mouse, started by G or R or by dragging
/// the gizmo.
#[derive(Clone, Debug)]
pub struct Drag {
    pub kind: Kind,
    pub lock: Lock,
    /// The middle of the selection when it started (Å).
    center: DVec3,
    /// Where the pointer was at the start, and is now (points).
    start: Pos2,
    pointer: Pos2,
    /// Turned so far by circling the pointer about the center (radians,
    /// counterclockwise on screen), and the pointer's last angle.
    circled: f64,
    last_angle: Option<f32>,
    /// A typed value: Å, a fraction of a lattice vector, or degrees.
    typed: String,
    /// Dragged from the gizmo: ends when the button is let go. Otherwise
    /// it ends with a click or Enter.
    held: bool,
    /// The transform last sent to the app.
    sent: Option<Transform>,
}

impl Drag {
    fn new(kind: Kind, lock: Lock, center: DVec3, pointer: Pos2, held: bool) -> Self {
        Self {
            kind,
            lock,
            center,
            start: pointer,
            pointer,
            circled: 0.0,
            last_angle: None,
            typed: String::new(),
            held,
            sent: None,
        }
    }

    /// Starts over as `kind`, keeping the lock and the pointer's place.
    fn restart(&mut self, kind: Kind) {
        *self = Self::new(kind, self.lock, self.center, self.pointer, self.held);
    }

    /// The typed value, once it reads as a number.
    fn typed_value(&self) -> Option<f64> {
        let text = self.typed.trim_end_matches('.');
        if text.is_empty() || text == "-" { None } else { text.parse().ok() }
    }

    /// The move or turn the pointer, the typed value and the lock give.
    fn transform(&self, view: &Projector, snap: bool, lattice: Option<[DVec3; 3]>) -> Transform {
        match self.kind {
            Kind::Move => Transform::Move(self.shift(view, snap, lattice)),
            Kind::Turn => {
                let (axis, angle) = self.turn(view, snap, lattice);
                Transform::Turn { center: self.center, axis, angle }
            }
        }
    }

    fn shift(&self, view: &Projector, snap: bool, lattice: Option<[DVec3; 3]>) -> DVec3 {
        let axis = axis_vector(self.lock, lattice);
        if let Some(value) = self.typed_value() {
            return match (self.lock, axis) {
                (Lock::Axis { lattice: true, .. }, Some((_, vector))) => vector * value,
                (_, Some((unit, _))) => unit * value,
                // Typed without a lock: along x.
                (_, None) => DVec3::X * value,
            };
        }
        let moved = self.pointer - self.start;
        let per_point = view.angstrom_per_point(self.center);
        let Some((unit, vector)) = axis else {
            let (right, up) = (view.right.as_dvec3(), view.up.as_dvec3());
            let shift = (right * f64::from(moved.x) - up * f64::from(moved.y)) * per_point;
            return if snap { (shift / SNAP_ANGSTROM).round() * SNAP_ANGSTROM } else { shift };
        };
        // Along the axis by the pointer's motion along its picture; an axis
        // pointing at the viewer follows the pointer up and down.
        let along = view.direction(self.center, unit, per_point);
        let length = f64::from(moved.dot(along)) / f64::from(along.length_sq()).max(1e-12);
        let length = if f64::from(along.length()) * per_point > 0.15 {
            length
        } else {
            -f64::from(moved.y) * per_point
        };
        match self.lock {
            Lock::Axis { lattice: true, .. } => {
                let fraction = length / vector.length();
                let fraction = if snap {
                    (fraction * SNAP_FRACTION).round() / SNAP_FRACTION
                } else {
                    fraction
                };
                vector * fraction
            }
            _ => {
                let length =
                    if snap { (length / SNAP_ANGSTROM).round() * SNAP_ANGSTROM } else { length };
                unit * length
            }
        }
    }

    fn turn(&self, view: &Projector, snap: bool, lattice: Option<[DVec3; 3]>) -> (DVec3, f64) {
        let toward = -view.forward.as_dvec3();
        let (axis, facing) = match axis_vector(self.lock, lattice) {
            Some((unit, _)) => (unit, unit.dot(toward)),
            None => (toward, 1.0),
        };
        if let Some(degrees) = self.typed_value() {
            return (axis, degrees.to_radians());
        }
        // Circling counterclockwise turns right-handed about an axis that
        // points at the viewer; an axis in the view plane follows sideways
        // motion.
        let angle = if facing.abs() > 0.15 {
            self.circled * facing.signum()
        } else {
            f64::from(self.pointer.x - self.start.x) * TURN_PER_POINT
        };
        let angle = if snap {
            (angle.to_degrees() / SNAP_DEGREES).round() * SNAP_DEGREES.to_radians()
        } else {
            angle
        };
        (axis, angle)
    }

    /// Follows the pointer about the center's picture, for turns.
    fn circle(&mut self, view: &Projector) {
        let Some(center) = view.point(self.center) else { return };
        let offset = self.pointer - center;
        if offset.length() < 4.0 {
            return;
        }
        let angle = (-offset.y).atan2(offset.x);
        if let Some(last) = self.last_angle {
            let mut step = angle - last;
            if step > PI {
                step -= TAU;
            } else if step < -PI {
                step += TAU;
            }
            self.circled += f64::from(step);
        }
        self.last_angle = Some(angle);
    }

    /// The line at the top of the view saying what the drag does.
    fn readout(&self, view: &Projector, snap: bool, lattice: Option<[DVec3; 3]>) -> String {
        let typed =
            if self.typed.is_empty() { String::new() } else { format!("  [{}]", self.typed) };
        match self.transform(view, snap, lattice) {
            Transform::Move(shift) => match (self.lock, axis_vector(self.lock, lattice)) {
                (Lock::Axis { lattice: true, .. }, Some((_, vector))) => format!(
                    "MOVE  {:+.4} {}  ({:+.3} Å){typed}",
                    shift.dot(vector) / vector.length_squared(),
                    self.lock.name(),
                    shift.length() * shift.dot(vector).signum()
                ),
                (Lock::Axis { .. }, Some((unit, _))) => {
                    format!("MOVE  {:+.3} Å along {}{typed}", shift.dot(unit), self.lock.name())
                }
                _ => format!(
                    "MOVE  Δ {:+.3} {:+.3} {:+.3} Å  ({:.3} Å){typed}",
                    shift.x,
                    shift.y,
                    shift.z,
                    shift.length()
                ),
            },
            Transform::Turn { angle, .. } => {
                format!("TURN  {:+.1}° about {}{typed}", angle.to_degrees(), self.lock.name())
            }
        }
    }
}

/// The unit vector of a lock's axis and, along a lattice vector, the whole
/// vector (else the unit one); `None` without an axis.
fn axis_vector(lock: Lock, lattice: Option<[DVec3; 3]>) -> Option<(DVec3, DVec3)> {
    match lock {
        Lock::Free => None,
        Lock::Axis { index, lattice: true } => {
            let vector = lattice?[index];
            Some((vector.normalize(), vector))
        }
        Lock::Axis { index, lattice: false } => {
            let unit = [DVec3::X, DVec3::Y, DVec3::Z][index];
            Some((unit, unit))
        }
    }
}

/// What the UI shows and keeps about editing.
#[derive(Clone, Debug)]
pub struct EditUi {
    /// In edit mode: the structure can change.
    pub active: bool,
    pub tool: EditTool,
    pub axes: AxisSet,
    /// What Undo and Redo would do ("Move 3 atoms"), if anything.
    pub undo: Option<String>,
    pub redo: Option<String>,
    /// The structure has a space group edits can keep.
    pub space_group: bool,
    /// Edits keep the space group: equivalent atoms change together.
    /// Otherwise the next edit reduces the structure to P1.
    pub keep_symmetry: bool,
    /// The selected atoms edits act on, their middle as drawn (Å) and the
    /// lattice vectors (Å), from the app.
    pub count: usize,
    pub center: Option<DVec3>,
    pub lattice: Option<[DVec3; 3]>,
    pub drag: Option<Drag>,
    /// The pointer over the 3D view (points), and the view's middle.
    pointer: Option<Pos2>,
    view_center: Pos2,
    /// The gizmo handle under the pointer.
    hovered: Option<(Kind, Lock)>,
    /// The numeric panel: a shift (Å, or fractions along a, b, c), an angle
    /// (degrees) and the axis turned about.
    pub shift: [f64; 3],
    pub angle: f64,
    pub turn_axis: usize,
    /// The element the Add tool and the panel place, and where the panel
    /// places it (Å, or fractions along a, b, c).
    pub element: Element,
    pub place: [f64; 3],
    /// The periodic table, open to pick an element for this.
    pub table: Option<TableFor>,
    /// A move or turn to start next frame (after duplicating).
    pub pending: Option<Kind>,
    /// Whether the selected atoms are fixed along each axis (selective
    /// dynamics): all, none, or `None` if some are.
    pub fixed: [Option<bool>; 3],
    /// Drawn atoms fixed along any axis (Å), and along which; edit mode
    /// marks them.
    pub marks: Vec<(DVec3, [bool; 3])>,
    pub adsorb: AdsorbUi,
}

/// What the periodic table's pick is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableFor {
    /// The element the Add tool places.
    Add,
    /// The new element of the selected atoms.
    Change,
    /// The element doped atoms become (Transform window).
    Dope,
}

impl Default for EditUi {
    fn default() -> Self {
        Self {
            active: false,
            tool: EditTool::Move,
            axes: AxisSet::Cartesian,
            undo: None,
            redo: None,
            space_group: false,
            keep_symmetry: true,
            count: 0,
            center: None,
            lattice: None,
            drag: None,
            pointer: None,
            view_center: Pos2::ZERO,
            hovered: None,
            shift: [0.0; 3],
            angle: 90.0,
            turn_axis: 2,
            element: Element::C,
            place: [0.0; 3],
            table: None,
            pending: None,
            fixed: [Some(false); 3],
            marks: Vec::new(),
            adsorb: AdsorbUi::default(),
        }
    }
}

impl EditUi {
    /// The axis set the gizmo uses: the lattice's only for a crystal.
    fn axis_set(&self) -> AxisSet {
        if self.lattice.is_some() { self.axes } else { AxisSet::Cartesian }
    }

    /// Starts a move or turn of the selection from the keyboard.
    pub(super) fn start(&mut self, kind: Kind) {
        if let Some(center) = self.center.filter(|_| self.count > 0) {
            let pointer = self.pointer.unwrap_or(self.view_center);
            self.drag = Some(Drag::new(kind, Lock::Free, center, pointer, false));
        }
    }
}

/// Turns edit mode on or off; a transform under way is dropped.
pub fn toggle(state: &mut UiState) {
    let edit = &mut state.edit;
    if edit.drag.take().is_some() {
        state.actions.push(Action::EditCancel);
    }
    edit.active = !edit.active;
    edit.hovered = None;
    state.status.message = if edit.active { "Edit mode" } else { "View mode" }.into();
}

/// The keys of a move or turn under way: what it is held to, the number
/// typed, and how it ends. These are fixed; only the keys that start a move
/// or turn, which start it over here, are the user's.
pub fn drag_keys(input: &mut egui::InputState, state: &mut UiState) {
    use egui::{Event, Key, Modifiers};
    let edit = &mut state.edit;
    let Some(drag) = edit.drag.as_mut().filter(|_| edit.active) else { return };
    if input.consume_key(Modifiers::NONE, Key::Escape) {
        edit.drag = None;
        state.actions.push(Action::EditCancel);
        return;
    }
    if input.consume_key(Modifiers::NONE, Key::Enter) {
        edit.drag = None;
        state.actions.push(Action::EditCommit);
        return;
    }
    let locks = [
        (Key::X, 0, false),
        (Key::Y, 1, false),
        (Key::Z, 2, false),
        (Key::A, 0, true),
        (Key::B, 1, true),
        (Key::C, 2, true),
    ];
    for (key, index, lattice) in locks {
        if input.consume_key(Modifiers::NONE, key) && (!lattice || edit.lattice.is_some()) {
            let lock = Lock::Axis { index, lattice };
            // The same key again frees it.
            drag.lock = if drag.lock == lock { Lock::Free } else { lock };
        }
    }
    if input.consume_key(Modifiers::NONE, Key::Backspace) {
        drag.typed.pop();
    }
    for (command, kind) in [(Cmd::MoveAtoms, Kind::Move), (Cmd::TurnAtoms, Kind::Turn)] {
        let keys = state.keymap.of(command);
        let count = input.events.len();
        input.events.retain(|event| match event {
            Event::Key { key, pressed: true, modifiers, .. } => {
                !keys.contains(&Shortcut::of(*key, *modifiers))
            }
            _ => true,
        });
        if input.events.len() < count {
            drag.restart(kind);
        }
    }
    for event in &input.events {
        if let Event::Text(text) = event {
            for c in text.chars() {
                match c {
                    '0'..='9' => drag.typed.push(c),
                    '.' | ',' if !drag.typed.contains('.') => drag.typed.push('.'),
                    '-' => match drag.typed.strip_prefix('-') {
                        Some(rest) => drag.typed = rest.to_owned(),
                        None => drag.typed.insert(0, '-'),
                    },
                    _ => {}
                }
            }
        }
    }
    // The keys of a number call nothing else.
    let number = Key::Num0..=Key::Num9;
    input.events.retain(|event| match event {
        Event::Key { key, modifiers, .. } if !modifiers.command && !modifiers.alt => {
            !(number.contains(key) || matches!(key, Key::Period | Key::Comma | Key::Minus))
        }
        _ => true,
    });
}

/// Projects world points into the 3D view's rectangle.
pub struct Projector {
    matrix: Mat4,
    view: Rect,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
}

impl Projector {
    pub fn new(camera: &OrbitCamera, view: Rect) -> Self {
        let aspect = view.width() / view.height().max(1.0);
        let (right, up, forward) = camera.basis();
        Self {
            matrix: camera.projection_matrix(aspect) * camera.view_matrix(),
            view,
            right,
            up,
            forward,
        }
    }

    /// Where `p` appears, if in front of the eye.
    pub fn point(&self, p: DVec3) -> Option<Pos2> {
        let clip = self.matrix * p.as_vec3().extend(1.0);
        if clip.w <= 1e-6 {
            return None;
        }
        let (x, y) = (clip.x / clip.w, clip.y / clip.w);
        Some(pos2(
            self.view.min.x + (x * 0.5 + 0.5) * self.view.width(),
            self.view.min.y + (0.5 - y * 0.5) * self.view.height(),
        ))
    }

    /// Where the line of sight through `pos` meets the plane through
    /// `through` facing the view.
    pub fn on_plane(&self, pos: Pos2, through: DVec3) -> Option<DVec3> {
        let x = (pos.x - self.view.min.x) / self.view.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - self.view.min.y) / self.view.height() * 2.0;
        let inverse = self.matrix.inverse();
        // Reversed depth: 1 is the near plane; 0.5 lies somewhere beyond.
        let point = |z: f32| {
            let p = inverse * glam::Vec4::new(x, y, z, 1.0);
            (p.w.abs() > 1e-12).then(|| (p.truncate() / p.w).as_dvec3())
        };
        let (near, far) = (point(1.0)?, point(0.5)?);
        let direction = (far - near).try_normalize()?;
        let normal = self.forward.as_dvec3();
        let facing = direction.dot(normal);
        if facing.abs() < 1e-9 {
            return None;
        }
        Some(near + direction * ((through - near).dot(normal) / facing))
    }

    /// Å per point at `p`'s depth.
    fn angstrom_per_point(&self, p: DVec3) -> f64 {
        match (self.point(p), self.point(p + self.right.as_dvec3())) {
            (Some(a), Some(b)) if a.distance(b) > 1e-6 => 1.0 / f64::from(a.distance(b)),
            _ => 0.01,
        }
    }

    /// How the picture of a step along `unit` from `p` moves, in points per
    /// Å (measured over some 40 points).
    fn direction(&self, p: DVec3, unit: DVec3, per_point: f64) -> egui::Vec2 {
        let step = 40.0 * per_point;
        match (self.point(p), self.point(p + unit * step)) {
            (Some(a), Some(b)) => (b - a) / step as f32,
            _ => egui::Vec2::ZERO,
        }
    }
}

/// A gizmo handle: what dragging it does and its outline on screen.
struct Handle {
    kind: Kind,
    lock: Lock,
    points: Vec<Pos2>,
    closed: bool,
    label: Option<(Pos2, &'static str)>,
}

impl Handle {
    fn distance(&self, p: Pos2) -> f32 {
        if self.closed && self.lock == Lock::Free && self.kind == Kind::Move {
            // The free square grabs anywhere inside.
            let rect = Rect::from_points(&self.points);
            if rect.expand(2.0).contains(p) {
                return 0.0;
            }
        }
        let mut best = f32::INFINITY;
        let segments = self.points.windows(2).map(|w| (w[0], w[1]));
        let closing = self.closed.then(|| (*self.points.last().unwrap_or(&p), self.points[0]));
        for (a, b) in segments.chain(closing) {
            best = best.min(segment_distance(p, a, b));
        }
        best
    }
}

fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The gizmo's handles about `center` for the tool.
fn handles(edit: &EditUi, view: &Projector, center: DVec3, kind: Kind) -> Vec<Handle> {
    let Some(c) = view.point(center) else { return Vec::new() };
    let per_point = view.angstrom_per_point(center);
    let lattice = edit.axis_set() == AxisSet::Lattice;
    let names = if lattice { ["a", "b", "c"] } else { ["x", "y", "z"] };
    let mut out = Vec::new();
    match kind {
        Kind::Move => {
            let h = FREE_HANDLE;
            out.push(Handle {
                kind,
                lock: Lock::Free,
                points: vec![c + vec2(-h, -h), c + vec2(h, -h), c + vec2(h, h), c + vec2(-h, h)],
                closed: true,
                label: None,
            });
            for (index, name) in names.into_iter().enumerate() {
                let lock = Lock::Axis { index, lattice };
                let Some((unit, _)) = axis_vector(lock, edit.lattice) else { continue };
                let Some(tip) = view.point(center + unit * f64::from(ARROW) * per_point) else {
                    continue;
                };
                let along = tip - c;
                if along.length() < 2.0 * FREE_HANDLE {
                    continue;
                }
                let base = c + along.normalized() * (FREE_HANDLE + 4.0);
                let label = tip + along.normalized() * 11.0;
                out.push(Handle {
                    kind,
                    lock,
                    points: vec![base, tip],
                    closed: false,
                    label: Some((label, name)),
                });
            }
        }
        Kind::Turn => {
            let ring: Vec<Pos2> = (0..64)
                .map(|i| {
                    let a = i as f32 / 64.0 * TAU;
                    c + vec2(a.cos(), a.sin()) * VIEW_RING
                })
                .collect();
            out.push(Handle { kind, lock: Lock::Free, points: ring, closed: true, label: None });
            for index in 0..3 {
                let lock = Lock::Axis { index, lattice };
                let Some((unit, _)) = axis_vector(lock, edit.lattice) else { continue };
                let u = unit.any_orthonormal_vector();
                let v = unit.cross(u);
                let radius = f64::from(RING) * per_point;
                let points: Option<Vec<Pos2>> = (0..64)
                    .map(|i| {
                        let a = f64::from(i) / 64.0 * std::f64::consts::TAU;
                        view.point(center + (u * a.cos() + v * a.sin()) * radius)
                    })
                    .collect();
                if let Some(points) = points {
                    out.push(Handle { kind, lock, points, closed: true, label: None });
                }
            }
        }
    }
    out
}

/// The gizmo handle nearest `p`, if near enough.
fn grabbed(handles: &[Handle], p: Pos2) -> Option<(Kind, Lock)> {
    handles
        .iter()
        .map(|h| (h.distance(p), h))
        .filter(|(d, _)| *d <= GRAB)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, h)| (h.kind, h.lock))
}

/// The gizmo the tool shows, if any.
fn gizmo_kind(edit: &EditUi) -> Option<Kind> {
    match edit.tool {
        // The Adsorb tool moves what it put down.
        EditTool::Move | EditTool::Adsorb => Some(Kind::Move),
        EditTool::Turn => Some(Kind::Turn),
        EditTool::Select | EditTool::Add => None,
    }
}

/// Edit mode's handling of the pointer over the 3D view: grabbing the
/// gizmo, following a transform and ending it. Returns whether it took the
/// pointer this frame, so the view neither orbits nor selects.
pub fn pointer(
    ui: &Ui,
    response: &Response,
    state: &mut UiState,
    view: Rect,
    hover: Option<Pos2>,
) -> bool {
    let projector = Projector::new(&state.camera, view);
    let edit = &mut state.edit;
    edit.pointer = hover;
    edit.view_center = view.center();
    if !edit.active {
        edit.hovered = None;
        return false;
    }
    edit.adsorb.hovered = None;
    if let Some(kind) = edit.pending.take() {
        edit.start(kind);
    }
    let snap = ui.input(|i| i.modifiers.command);
    if let Some(drag) = &mut edit.drag {
        if let Some(p) = hover.or_else(|| response.interact_pointer_pos()) {
            drag.pointer = p;
        }
        drag.circle(&projector);
        let transform = drag.transform(&projector, snap, edit.lattice);
        // Nothing is previewed until the selection leaves its place.
        if drag.sent != Some(transform) && (drag.sent.is_some() || !transform.is_identity()) {
            drag.sent = Some(transform);
            state.actions.push(Action::EditPreview(transform));
        }
        let (released, cancelled) = ui.input(|i| {
            (!i.pointer.primary_down(), i.pointer.button_pressed(PointerButton::Secondary))
        });
        let ended = if drag.held { released } else { response.clicked_by(PointerButton::Primary) };
        if cancelled || response.secondary_clicked() {
            edit.drag = None;
            state.actions.push(Action::EditCancel);
        } else if ended {
            edit.drag = None;
            state.actions.push(Action::EditCommit);
        }
        return true;
    }
    let gizmo = gizmo_kind(edit).zip(edit.center).filter(|_| edit.count > 0);
    let handles = gizmo.map(|(kind, center)| handles(edit, &projector, center, kind));
    edit.hovered = hover.zip(handles.as_ref()).and_then(|(p, h)| grabbed(h, p));
    // A click on a site's mark (not on the gizmo) puts the molecule there.
    if edit.tool == EditTool::Adsorb && edit.hovered.is_none() {
        edit.adsorb.hovered = hover.and_then(|p| edit.adsorb.site_at(&projector, p));
        if let Some(site) = edit.adsorb.hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked_by(PointerButton::Primary) {
                state.actions.push(Action::Adsorb(site));
                return true;
            }
        }
    }
    let Some(((_, center), handles)) = gizmo.zip(handles) else {
        return false;
    };
    if response.drag_started_by(PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        && let Some((kind, lock)) = grabbed(&handles, origin)
    {
        let mut drag = Drag::new(kind, lock, center, origin, true);
        drag.pointer = hover.unwrap_or(origin);
        edit.drag = Some(drag);
        edit.hovered = None;
        return true;
    }
    edit.hovered.is_some() && response.drag_started_by(PointerButton::Primary)
}

/// Draws edit mode over the 3D view: a frame, the gizmo, and what a
/// transform under way does.
pub fn draw(painter: &Painter, ui: &Ui, state: &UiState, view: Rect) {
    let edit = &state.edit;
    if !edit.active {
        return;
    }
    painter.rect_stroke(
        view.shrink(0.5),
        0.0,
        Stroke::new(1.0, ACCENT.gamma_multiply(0.55)),
        StrokeKind::Inside,
    );
    let projector = Projector::new(&state.camera, view);
    paint_marks(painter, &projector, &edit.marks);
    let snap = ui.input(|i| i.modifiers.command);
    let top = view.center_top() + vec2(0.0, 12.0);
    if edit.tool == EditTool::Adsorb && edit.drag.is_none() {
        adsorb::draw(painter, &projector, &edit.adsorb);
        adsorb::hint(painter, top + vec2(0.0, 28.0), &edit.adsorb);
    }
    let Some(drag) = &edit.drag else {
        badge(painter, top, "EDIT MODE", ACCENT);
        if let Some((kind, center)) = gizmo_kind(edit).zip(edit.center).filter(|_| edit.count > 0) {
            paint_gizmo(painter, &handles(edit, &projector, center, kind), edit.hovered, None);
        }
        return;
    };
    badge(painter, top, &drag.readout(&projector, snap, edit.lattice), TEXT_STRONG);
    painter.text(
        top + vec2(0.0, 24.0),
        Align2::CENTER_TOP,
        "X Y Z / A B C lock an axis · type a value · Ctrl snaps · Enter or click applies · Esc or right-click cancels",
        mono(9.5),
        TEXT_MUTED,
    );
    // The locked axis through where the selection started.
    if let Some((unit, _)) = axis_vector(drag.lock, edit.lattice) {
        let reach = f64::from(view.size().length()) * projector.angstrom_per_point(drag.center);
        let ends = [1.0, 0.25, 0.0625].iter().find_map(|&f| {
            Some([
                projector.point(drag.center - unit * reach * f)?,
                projector.point(drag.center + unit * reach * f)?,
            ])
        });
        if let Some(ends) = ends {
            painter.line_segment(ends, Stroke::new(1.0, drag.lock.color().gamma_multiply(0.8)));
        }
    }
    let shown = match drag.sent {
        Some(t @ Transform::Move(_)) => t.apply(drag.center),
        _ => drag.center,
    };
    if let Some(c) = projector.point(shown) {
        if drag.kind == Kind::Turn {
            painter.add(Shape::dashed_line(
                &[c, drag.pointer],
                Stroke::new(1.0, TEXT_MUTED),
                4.0,
                4.0,
            ));
        }
        if drag.held {
            let handles = handles(edit, &projector, shown, drag.kind);
            let only: Vec<Handle> = handles.into_iter().filter(|h| h.lock == drag.lock).collect();
            paint_gizmo(painter, &only, None, Some(drag.lock));
        }
        painter.circle_filled(c, 2.5, TEXT_STRONG);
    }
}

fn paint_gizmo(
    painter: &Painter,
    handles: &[Handle],
    hovered: Option<(Kind, Lock)>,
    active: Option<Lock>,
) {
    // A dark rim under every line keeps the gizmo readable over bonds and
    // atoms of the same colors.
    let rim = |width: f32| Stroke::new(width + 2.0, HALO);
    for handle in handles {
        let lit = hovered == Some((handle.kind, handle.lock)) || active == Some(handle.lock);
        let color = match (handle.lock, lit) {
            (Lock::Free, true) => TEXT_STRONG,
            (Lock::Free, false) => TEXT_MUTED,
            (lock, true) => lock.color(),
            (lock, false) => lock.color().gamma_multiply(0.8),
        };
        let stroke = Stroke::new(if lit { 2.5 } else { 1.5 }, color);
        if handle.closed {
            painter.add(Shape::closed_line(handle.points.clone(), rim(stroke.width)));
            if handle.kind == Kind::Move {
                painter.add(Shape::convex_polygon(
                    handle.points.clone(),
                    color.gamma_multiply(if lit { 0.5 } else { 0.2 }),
                    stroke,
                ));
            } else {
                painter.add(Shape::closed_line(handle.points.clone(), stroke));
            }
        } else if let [base, tip] = handle.points[..] {
            let along = (tip - base).normalized();
            let side = along.rot90() * 4.5;
            let head = vec![tip + along * 9.0, tip + side, tip - side];
            painter.line_segment([base, tip], rim(stroke.width));
            painter.add(Shape::closed_line(head.clone(), rim(0.0)));
            painter.line_segment([base, tip], stroke);
            painter.add(Shape::convex_polygon(head, color, Stroke::NONE));
        }
        if let Some((at, name)) = handle.label {
            painter.text(at + vec2(1.0, 1.0), Align2::CENTER_CENTER, name, mono(11.0), HALO);
            painter.text(at, Align2::CENTER_CENTER, name, mono(11.0), color);
        }
    }
}

/// A caption in a dark box, centered under `top`.
fn badge(painter: &Painter, top: Pos2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), mono(10.5), color);
    let rect = Rect::from_min_size(
        top - vec2(galley.size().x / 2.0 + 8.0, 0.0),
        galley.size() + vec2(16.0, 8.0),
    );
    painter.rect_filled(rect, 0.0, CHROME.gamma_multiply(0.9));
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0, LINE), StrokeKind::Inside);
    painter.galley(rect.min + vec2(8.0, 4.0), galley, color);
}

/// The panel of exact moves and turns at the lower left of the 3D view.
pub fn panel(ui: &mut Ui, state: &mut UiState, view: Rect) {
    if !state.edit.active {
        return;
    }
    let adsorbing = state.edit.tool == EditTool::Adsorb;
    let size = match (adsorbing, state.edit.space_group) {
        (true, _) => vec2(320.0, state.edit.adsorb.panel_height()),
        (false, true) => vec2(300.0, 208.0),
        (false, false) => vec2(300.0, 182.0),
    };
    let rect = Rect::from_min_size(view.left_bottom() + vec2(12.0, -34.0 - size.y), size);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let margin = vec2(10.0, 8.0);
    let frame = egui::Frame::new()
        .fill(CHROME.gamma_multiply(0.92))
        .stroke(Stroke::new(1.0, LINE))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(&mut child, |ui| {
            if adsorbing {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                adsorb::panel_contents(ui, &mut state.edit.adsorb);
            } else {
                panel_contents(ui, state);
            }
        });
    // Closing the panel leaves edit mode, as Tab does. The X sits in the
    // header row, which is one interact height tall.
    let icon = ui.spacing().icon_width;
    let header = ui.spacing().interact_size.y;
    let corner =
        frame.response.rect.right_top() + vec2(-margin.x - icon / 2.0, margin.y + header / 2.0);
    let close = Rect::from_center_size(corner, Vec2::splat(icon));
    if close::button(ui, close, egui::Id::unique("edit_panel_close"))
        .on_hover_text(tip(&state.keymap, Cmd::EditMode, "Leave edit mode"))
        .clicked()
    {
        toggle(state);
    }
}

fn panel_contents(ui: &mut Ui, state: &mut UiState) {
    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
    let edit = &mut state.edit;
    let atoms = match edit.count {
        0 => "NO ATOMS SELECTED".to_owned(),
        1 => "1 ATOM".to_owned(),
        n => format!("{n} ATOMS"),
    };
    ui.horizontal(|ui| {
        ui.label(caps("Edit", 10.0, ACCENT));
        ui.label(caps(&atoms, 10.0, TEXT_MUTED));
    });
    if edit.space_group {
        widgets::check(ui, &mut edit.keep_symmetry, "Keep symmetry", true).on_hover_text(
            "On: an edit changes a site of the asymmetric unit and its equivalent atoms follow.\n\
             Off: the next edit reduces the crystal to P1 and each atom changes alone.",
        );
    }
    let lattice = edit.lattice.is_some();
    ui.horizontal(|ui| {
        ui.add_sized([40.0, 22.0], egui::Label::new(caps("Axes", 9.5, TEXT_MUTED)));
        let segments = [Segment::new("x y z"), Segment { label: "a b c", enabled: lattice }];
        let selected = if edit.axis_set() == AxisSet::Lattice { 1 } else { 0 };
        for (i, response) in widgets::segmented(ui, "edit_axes", &segments, Some(selected), 0.0)
            .into_iter()
            .enumerate()
        {
            if response.clicked() {
                edit.axes = if i == 0 { AxisSet::Cartesian } else { AxisSet::Lattice };
            }
        }
    });
    let can = edit.count > 0 && edit.drag.is_none();
    let fractional = edit.axis_set() == AxisSet::Lattice;
    let names = if fractional { ["a", "b", "c"] } else { ["x", "y", "z"] };
    let mut action = None;
    ui.horizontal(|ui| {
        ui.add_sized([40.0, 22.0], egui::Label::new(caps("Move", 9.5, TEXT_MUTED)));
        for (value, name) in edit.shift.iter_mut().zip(names) {
            widgets::number_field(
                ui,
                value,
                -1e4..=1e4,
                0.01,
                if fractional { 4 } else { 3 },
                54.0,
            )
            .on_hover_text(if fractional {
                format!("Shift along {name}, in fractions of it")
            } else {
                format!("Shift along {name} (Å)")
            });
        }
        if widgets::outline_button(ui, "Apply", can, 0.0).clicked() {
            let shift = match edit.lattice.filter(|_| fractional) {
                Some(l) => l[0] * edit.shift[0] + l[1] * edit.shift[1] + l[2] * edit.shift[2],
                None => DVec3::from(edit.shift),
            };
            action = Some(Transform::Move(shift));
        }
    });
    ui.horizontal(|ui| {
        ui.add_sized([40.0, 22.0], egui::Label::new(caps("Turn", 9.5, TEXT_MUTED)));
        widgets::number_field(ui, &mut edit.angle, -360.0..=360.0, 0.5, 1, 54.0)
            .on_hover_text("Angle (degrees), right-handed about the axis");
        let segments = names.map(Segment::new);
        for (i, response) in
            widgets::segmented(ui, "edit_turn_axis", &segments, Some(edit.turn_axis), 22.0)
                .into_iter()
                .enumerate()
        {
            if response
                .on_hover_text("Turn about this axis, through the selection's middle")
                .clicked()
            {
                edit.turn_axis = i;
            }
        }
        if widgets::outline_button(ui, "Apply", can, 0.0).clicked()
            && let Some(center) = edit.center
        {
            let lock = Lock::Axis { index: edit.turn_axis, lattice: fractional };
            if let Some((axis, _)) = axis_vector(lock, edit.lattice) {
                action = Some(Transform::Turn { center, axis, angle: edit.angle.to_radians() });
            }
        }
    });
    let mut added = None;
    ui.horizontal(|ui| {
        ui.add_sized([40.0, 22.0], egui::Label::new(caps("Add", 9.5, TEXT_MUTED)));
        if ui
            .add_sized(
                [30.0, 22.0],
                egui::Button::new(egui::RichText::new(edit.element.symbol()).font(mono(11.5))),
            )
            .on_hover_text(tip(&state.keymap, Cmd::AddElement, "Pick the element"))
            .clicked()
        {
            edit.table = Some(TableFor::Add);
        }
        for (value, name) in edit.place.iter_mut().zip(names) {
            widgets::number_field(
                ui,
                value,
                -1e4..=1e4,
                0.01,
                if fractional { 4 } else { 3 },
                54.0,
            )
            .on_hover_text(if fractional {
                format!("Fractional coordinate {name}")
            } else {
                format!("Coordinate {name} (Å)")
            });
        }
        if widgets::outline_button(ui, "Apply", edit.drag.is_none(), 0.0)
            .on_hover_text("Add an atom of the element here")
            .clicked()
        {
            let at = match edit.lattice.filter(|_| fractional) {
                Some(l) => l[0] * edit.place[0] + l[1] * edit.place[1] + l[2] * edit.place[2],
                None => DVec3::from(edit.place),
            };
            added = Some(Action::AddAtom { element: edit.element, at });
        }
    });
    let mut fix = None;
    ui.horizontal(|ui| {
        ui.add_sized([40.0, 22.0], egui::Label::new(caps("Fix", 9.5, TEXT_MUTED)));
        for (axis, name) in ["x", "y", "z"].into_iter().enumerate() {
            let now = edit.fixed[axis];
            let text = if now.is_none() { format!("{name}~") } else { name.to_owned() };
            let button = egui::Button::selectable(
                now == Some(true),
                egui::RichText::new(text).font(mono(11.5)),
            )
            .min_size(vec2(26.0, 22.0));
            let hint = match now {
                Some(true) => format!("Fixed along {name}: click to free (selective dynamics)"),
                Some(false) => format!("Free along {name}: click to fix (selective dynamics)"),
                None => format!("Some are fixed along {name}: click to fix all"),
            };
            if ui.add_enabled(can, button).on_hover_text(hint).clicked() {
                let mut axes = [None; 3];
                axes[axis] = Some(now != Some(true));
                fix = Some(axes);
            }
        }
        if widgets::outline_button(ui, "All", can && edit.fixed != [Some(true); 3], 0.0)
            .on_hover_text("Fix the selected atoms along x, y and z")
            .clicked()
        {
            fix = Some([Some(true); 3]);
        }
        if widgets::outline_button(ui, "Free", can && edit.fixed != [Some(false); 3], 0.0)
            .on_hover_text("Free the selected atoms along every axis")
            .clicked()
        {
            fix = Some([Some(false); 3]);
        }
    });
    if let Some(transform) = action.filter(|t| !t.is_identity()) {
        state.actions.push(Action::EditTransform(transform));
    }
    state.actions.extend(added);
    state.actions.extend(fix.map(Action::SetFixed));
}

/// Marks atoms fixed along some axis: a small square beside each, with the
/// axes unless all three.
fn paint_marks(painter: &Painter, projector: &Projector, marks: &[(DVec3, [bool; 3])]) {
    let clip = painter.clip_rect();
    for &(position, fixed) in marks {
        let Some(at) = projector.point(position) else { continue };
        if !clip.contains(at) {
            continue;
        }
        let center = at + vec2(8.0, 8.0);
        painter.rect_filled(Rect::from_center_size(center, vec2(6.0, 6.0)), 0.0, WARN);
        if fixed != [true; 3] {
            let axes: String =
                ["x", "y", "z"].iter().zip(fixed).filter(|(_, f)| *f).map(|(n, _)| *n).collect();
            painter.text(center + vec2(5.0, 0.0), Align2::LEFT_CENTER, axes, mono(9.0), WARN);
        }
    }
}

/// Where element `z` sits in the periodic table: row and column, with the
/// lanthanides and actinides in rows 8 and 9 under a gap.
fn table_cell(z: u8) -> (usize, usize) {
    let z = usize::from(z);
    match z {
        1 => (0, 0),
        2 => (0, 17),
        3..=4 => (1, z - 3),
        5..=10 => (1, z - 5 + 12),
        11..=12 => (2, z - 11),
        13..=18 => (2, z - 13 + 12),
        19..=36 => (3, z - 19),
        37..=54 => (4, z - 37),
        55..=56 => (5, z - 55),
        57..=71 => (8, z - 57 + 2),
        72..=86 => (5, z - 72 + 3),
        87..=88 => (6, z - 87),
        89..=103 => (9, z - 89 + 2),
        _ => (6, z - 104 + 3),
    }
}

/// The periodic table, to pick the element to add or the selected atoms'
/// new element.
pub fn table_window(ctx: &egui::Context, state: &mut UiState) {
    let Some(purpose) = state.edit.table else { return };
    let title = match purpose {
        TableFor::Add => "Add Atom",
        TableFor::Change => "Change Element",
        TableFor::Dope => "Dopant Element",
    };
    let mut open = true;
    let mut picked = None;
    egui::Window::new(title)
        .id(egui::Id::unique("periodic_table"))
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .default_pos(egui::pos2(420.0, 160.0))
        .show_closable(ctx, |ui| {
            let cell = 30.0;
            let gap = 2.0;
            let (rect, _) = ui.allocate_exact_size(
                vec2(18.0 * (cell + gap), 10.0 * (cell + gap)),
                egui::Sense::hover(),
            );
            for element in Element::all() {
                let (row, column) = table_cell(element.z());
                let min = rect.min + vec2(column as f32, row as f32) * (cell + gap);
                let r = Rect::from_min_size(min, vec2(cell, cell));
                let response = ui.interact(
                    r,
                    ui.make_persistent_id(("element", element.z())),
                    egui::Sense::click(),
                );
                let current = match purpose {
                    TableFor::Add => element == state.edit.element,
                    TableFor::Change => false,
                    TableFor::Dope => Some(element) == state.transform.element,
                };
                let [red, green, blue] = state.palette.color(element);
                let painter = ui.painter();
                let fill = if response.hovered() {
                    super::theme::HOVER
                } else if current {
                    super::theme::ACCENT_TINT
                } else {
                    super::theme::RAISED
                };
                painter.rect_filled(r, 0.0, fill);
                let border = if current { ACCENT } else { LINE };
                painter.rect_stroke(r, 0.0, Stroke::new(1.0, border), StrokeKind::Inside);
                // The element's color as a bar along the bottom.
                let bar = Rect::from_min_max(
                    pos2(r.left() + 1.0, r.bottom() - 4.0),
                    r.right_bottom() - vec2(1.0, 1.0),
                );
                painter.rect_filled(bar, 0.0, Color32::from_rgb(red, green, blue));
                painter.text(
                    r.center() - vec2(0.0, 2.0),
                    Align2::CENTER_CENTER,
                    element.symbol(),
                    mono(11.0),
                    if response.hovered() { TEXT_STRONG } else { TEXT },
                );
                let radius = element
                    .covalent_radius()
                    .map_or_else(String::new, |r| format!("\ncovalent radius {r:.2} Å"));
                if response
                    .on_hover_text(format!(
                        "{} {}  (Z = {}){radius}",
                        element.symbol(),
                        element.name(),
                        element.z()
                    ))
                    .clicked()
                {
                    picked = Some(element);
                }
            }
            let hint = match purpose {
                TableFor::Add => {
                    "Then click in the 3D view: on an atom to bond to it, or anywhere else"
                }
                TableFor::Change => "The selected atoms become this element",
                TableFor::Dope => "The atoms the doping chooses become this element",
            };
            ui.label(egui::RichText::new(hint).font(mono(10.5)).color(TEXT_MUTED));
        });
    if let Some(element) = picked {
        open = false;
        match purpose {
            TableFor::Add => {
                state.edit.element = element;
                state.edit.tool = EditTool::Add;
                state.status.message = format!("Click to place {}", element.symbol());
            }
            TableFor::Change => state.actions.push(Action::SetElement(element)),
            TableFor::Dope => state.transform.element = Some(element),
        }
    }
    if !open {
        state.edit.table = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mergen3d_render::Projection;

    fn front_view() -> (Projector, Rect) {
        let camera = OrbitCamera {
            target: Vec3::ZERO,
            projection: Projection::Orthographic,
            ..OrbitCamera::default()
        };
        let view = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0));
        (Projector::new(&camera, view), view)
    }

    #[test]
    fn the_target_projects_to_the_middle() {
        let (view, rect) = front_view();
        let c = view.point(DVec3::ZERO).expect("in front");
        assert!(c.distance(rect.center()) < 1e-3);
        // A step to the right appears to the right, up appears higher.
        let right = view.point(view.right.as_dvec3()).expect("in front");
        let up = view.point(view.up.as_dvec3()).expect("in front");
        assert!(right.x > c.x && (right.y - c.y).abs() < 1e-3);
        assert!(up.y < c.y);
    }

    #[test]
    fn free_moves_follow_the_pointer_and_snap() {
        let (view, rect) = front_view();
        let per_point = view.angstrom_per_point(DVec3::ZERO);
        let mut drag = Drag::new(Kind::Move, Lock::Free, DVec3::ZERO, rect.center(), true);
        drag.pointer = rect.center() + vec2(100.0, 0.0);
        let Transform::Move(shift) = drag.transform(&view, false, None) else { panic!() };
        let expected = view.right.as_dvec3() * 100.0 * per_point;
        assert!((shift - expected).length() < 1e-6);
        let Transform::Move(snapped) = drag.transform(&view, true, None) else { panic!() };
        for v in snapped.to_array() {
            assert!(((v / SNAP_ANGSTROM) - (v / SNAP_ANGSTROM).round()).abs() < 1e-9);
        }
    }

    #[test]
    fn typed_values_move_along_the_lock() {
        let (view, rect) = front_view();
        let lattice =
            [DVec3::new(4.0, 0.0, 0.0), DVec3::new(0.0, 5.0, 0.0), DVec3::new(0.0, 0.0, 6.0)];
        let mut drag = Drag::new(
            Kind::Move,
            Lock::Axis { index: 2, lattice: false },
            DVec3::ZERO,
            rect.center(),
            false,
        );
        drag.typed = "-1.5".into();
        assert_eq!(
            drag.transform(&view, false, Some(lattice)),
            Transform::Move(DVec3::new(0.0, 0.0, -1.5))
        );
        // Along b, a fraction of it.
        drag.lock = Lock::Axis { index: 1, lattice: true };
        drag.typed = "0.5".into();
        assert_eq!(
            drag.transform(&view, false, Some(lattice)),
            Transform::Move(DVec3::new(0.0, 2.5, 0.0))
        );
        // Degrees about the lock.
        drag.restart(Kind::Turn);
        drag.typed = "90".into();
        let Transform::Turn { axis, angle, .. } = drag.transform(&view, false, Some(lattice))
        else {
            panic!()
        };
        assert_eq!(axis, DVec3::Y);
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
    }

    #[test]
    fn moves_along_an_axis_keep_to_it() {
        let (view, rect) = front_view();
        let lock = Lock::Axis { index: 0, lattice: false };
        let mut drag = Drag::new(Kind::Move, lock, DVec3::ZERO, rect.center(), true);
        drag.pointer = rect.center() + vec2(60.0, -35.0);
        let Transform::Move(shift) = drag.transform(&view, false, None) else { panic!() };
        assert!(shift.y.abs() < 1e-9 && shift.z.abs() < 1e-9);
        // Snapped to 1/24 of a lattice vector.
        let lattice = [DVec3::new(4.0, 0.0, 0.0), DVec3::Y * 4.0, DVec3::Z * 4.0];
        drag.lock = Lock::Axis { index: 0, lattice: true };
        let Transform::Move(shift) = drag.transform(&view, true, Some(lattice)) else { panic!() };
        let steps = shift.x / 4.0 * SNAP_FRACTION;
        assert!((steps - steps.round()).abs() < 1e-9);
    }

    #[test]
    fn circling_counterclockwise_turns_about_the_view_axis() {
        let (view, rect) = front_view();
        let c = rect.center();
        let mut drag = Drag::new(Kind::Turn, Lock::Free, DVec3::ZERO, c + vec2(50.0, 0.0), false);
        drag.circle(&view);
        // A quarter circle up (counterclockwise on screen), in steps.
        for i in 1..=9 {
            let a = i as f32 / 9.0 * std::f32::consts::FRAC_PI_2;
            drag.pointer = c + vec2(a.cos(), -a.sin()) * 50.0;
            drag.circle(&view);
        }
        let Transform::Turn { axis, angle, .. } = drag.transform(&view, false, None) else {
            panic!()
        };
        assert!((angle - std::f64::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((axis + view.forward.as_dvec3()).length() < 1e-6);
    }

    #[test]
    fn every_element_has_its_own_table_cell() {
        let mut seen = std::collections::HashSet::new();
        for element in Element::all() {
            let (row, column) = table_cell(element.z());
            assert!(row < 10 && column < 18, "{element:?}");
            assert!(seen.insert((row, column)), "{element:?} shares a cell");
        }
        assert_eq!(table_cell(26), (3, 7)); // Fe
        assert_eq!(table_cell(118), (6, 17)); // Og
    }

    #[test]
    fn clicks_land_on_the_plane_through_the_selection() {
        let (view, _) = front_view();
        let through = DVec3::new(1.0, 2.0, 3.0);
        let at = view.point(through).expect("in front");
        let back = view.on_plane(at, through).expect("meets the plane");
        assert!((back - through).length() < 1e-3, "{back}");
    }

    #[test]
    fn handles_are_grabbed_near_their_outline() {
        let (view, rect) = front_view();
        let mut edit =
            EditUi { active: true, count: 1, center: Some(DVec3::ZERO), ..EditUi::default() };
        let move_handles = handles(&edit, &view, DVec3::ZERO, Kind::Move);
        assert_eq!(grabbed(&move_handles, rect.center()), Some((Kind::Move, Lock::Free)));
        assert_eq!(grabbed(&move_handles, rect.center() + vec2(200.0, 200.0)), None);
        edit.tool = EditTool::Turn;
        let rings = handles(&edit, &view, DVec3::ZERO, Kind::Turn);
        let on_outer = rect.center() + vec2(VIEW_RING, 0.0);
        assert_eq!(grabbed(&rings, on_outer), Some((Kind::Turn, Lock::Free)));
    }
}
