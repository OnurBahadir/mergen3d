//! Camera animation: views kept at places of the timeline (camera keys),
//! the views between them, a turntable, and the clock of a camera
//! animation that has no trajectory.
//!
//! A place on the timeline is a frame number from 0, fractional between
//! frames (the steps drawn between them). Between keys the view follows a
//! cubic curve through them (Catmull–Rom tangents, none at the first and
//! last key, so the camera eases in and out): the target, the turn, the
//! distance on a log scale and the field of view. A turntable adds its
//! share of a turn around the vertical, so that a loop closes.

use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::time::{Duration, Instant};

use glam::Vec3;
use mergen3d_render::OrbitCamera;

use crate::playback::{FPS_RANGE, Repeat};

/// Frames a camera animation without a trajectory may have.
pub const LENGTH_RANGE: std::ops::RangeInclusive<usize> = 2..=100_000;
/// Keys closer than this are at the same place.
const SAME_PLACE: f64 = 1e-6;
const POLL: Duration = Duration::from_millis(4);

/// What a camera key keeps of the view; the projection stays as set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub fov_y: f32,
}

impl CameraView {
    pub fn of(camera: &OrbitCamera) -> Self {
        Self {
            target: camera.target,
            yaw: camera.yaw,
            pitch: camera.pitch,
            distance: camera.distance,
            fov_y: camera.fov_y,
        }
    }

    /// `camera` looking as this view does.
    fn applied(&self, camera: &OrbitCamera) -> OrbitCamera {
        OrbitCamera {
            target: self.target,
            yaw: wrap(self.yaw),
            pitch: self.pitch.clamp(-FRAC_PI_2, FRAC_PI_2),
            distance: self.distance.max(1e-4),
            fov_y: self.fov_y.clamp(1f32.to_radians(), 170f32.to_radians()),
            ..*camera
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraKey {
    /// Place on the timeline, in frames from 0.
    pub at: f64,
    pub view: CameraView,
}

/// The camera keys of a tab, and its turntable.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraTrack {
    /// In timeline order.
    pub keys: Vec<CameraKey>,
    /// Degrees turned around the vertical over the whole timeline; 0 for
    /// none. Positive turns the view left, like dragging to the right.
    pub turntable: f32,
    /// The camera follows the keys and the turntable as frames are shown.
    pub follow: bool,
}

impl Default for CameraTrack {
    fn default() -> Self {
        Self { keys: Vec::new(), turntable: 0.0, follow: true }
    }
}

impl CameraTrack {
    /// Whether keys or the turntable move the camera (a video follows
    /// them even while the view does not).
    pub fn animates(&self) -> bool {
        !self.keys.is_empty() || self.turntable != 0.0
    }

    /// Whether showing a frame moves the camera.
    pub fn moves_camera(&self) -> bool {
        self.follow && self.animates()
    }

    /// Keeps the view `camera` shows at `at` of a timeline `length` frames
    /// long, less the turntable's turn there, so the view comes back
    /// exactly; returns the key's index.
    pub fn keep_view(&mut self, at: f64, camera: &OrbitCamera, length: f64) -> usize {
        let mut base = *camera;
        base.yaw = wrap(camera.yaw - self.turn(at, length));
        self.set_key(at, &base)
    }

    /// Keeps `camera`'s view at `at`, replacing a key there; returns its
    /// index.
    pub fn set_key(&mut self, at: f64, camera: &OrbitCamera) -> usize {
        let key = CameraKey { at, view: CameraView::of(camera) };
        if let Some(i) = self.keys.iter().position(|k| (k.at - at).abs() < SAME_PLACE) {
            self.keys[i] = key;
            return i;
        }
        let i = self.keys.partition_point(|k| k.at < at);
        self.keys.insert(i, key);
        i
    }

    pub fn remove_key(&mut self, index: usize) {
        if index < self.keys.len() {
            self.keys.remove(index);
        }
    }

    /// Moves a key to `to`; a key already there gives way.
    pub fn move_key(&mut self, index: usize, to: f64) {
        let Some(mut key) = self.keys.get(index).copied() else { return };
        self.keys.remove(index);
        self.keys.retain(|k| (k.at - to).abs() >= SAME_PLACE);
        key.at = to;
        let i = self.keys.partition_point(|k| k.at < to);
        self.keys.insert(i, key);
    }

    /// Radians the turntable has turned at `at` of a timeline `length`
    /// frames long.
    fn turn(&self, at: f64, length: f64) -> f32 {
        if self.turntable == 0.0 || length <= 0.0 {
            return 0.0;
        }
        (f64::from(self.turntable.to_radians()) * at / length) as f32
    }

    /// The view at `at` of a timeline `length` frames long. Without keys it
    /// is `from`'s camera (seen at place `from.1`) turned by the turntable
    /// since.
    pub fn view_at(&self, at: f64, from: (&OrbitCamera, f64), length: f64) -> OrbitCamera {
        let (camera, from_at) = from;
        if self.keys.is_empty() {
            let mut moved = *camera;
            moved.yaw = wrap(camera.yaw + self.turn(at, length) - self.turn(from_at, length));
            return moved;
        }
        let mut view = self.interpolated(at);
        view.yaw += self.turn(at, length);
        view.applied(camera)
    }

    fn interpolated(&self, at: f64) -> CameraView {
        let keys = &self.keys;
        let first = keys[0];
        if keys.len() == 1 || at <= first.at {
            return first.view;
        }
        let last = keys[keys.len() - 1];
        if at >= last.at {
            return self.unwrapped(keys.len() - 1);
        }
        let i = keys.partition_point(|k| k.at <= at).saturating_sub(1).min(keys.len() - 2);
        let (a0, a1) = (keys[i].at, keys[i + 1].at);
        let span = a1 - a0;
        let u = ((at - a0) / span.max(1e-12)).clamp(0.0, 1.0) as f32;
        let p = |k: usize| components(&self.unwrapped(k));
        // Tangents per frame; none at the ends, so the camera eases there.
        let tangent = |k: usize| -> [f32; 7] {
            if k == 0 || k + 1 == keys.len() {
                return [0.0; 7];
            }
            let (before, after) = (p(k - 1), p(k + 1));
            let width = (keys[k + 1].at - keys[k - 1].at).max(1e-12) as f32;
            std::array::from_fn(|c| (after[c] - before[c]) / width)
        };
        let (p0, p1, m0, m1) = (p(i), p(i + 1), tangent(i), tangent(i + 1));
        let (u2, u3) = (u * u, u * u * u);
        let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
        let h10 = u3 - 2.0 * u2 + u;
        let h01 = -2.0 * u3 + 3.0 * u2;
        let h11 = u3 - u2;
        let span = span as f32;
        let c: [f32; 7] = std::array::from_fn(|k| {
            h00 * p0[k] + h10 * span * m0[k] + h01 * p1[k] + h11 * span * m1[k]
        });
        CameraView {
            target: Vec3::new(c[0], c[1], c[2]),
            yaw: c[3],
            pitch: c[4],
            distance: c[5].exp(),
            fov_y: c[6],
        }
    }

    /// Key `k`'s view with its yaw carried on from the first key's by the
    /// shortest turns, so the curve never spins the long way round.
    fn unwrapped(&self, k: usize) -> CameraView {
        let mut yaw = self.keys[0].view.yaw;
        for pair in self.keys[..=k].windows(2) {
            yaw += wrap(pair[1].view.yaw - pair[0].view.yaw);
        }
        CameraView { yaw, ..self.keys[k].view }
    }

    /// As projects keep it.
    pub fn to_json(&self) -> serde_json::Value {
        let keys: Vec<serde_json::Value> = self
            .keys
            .iter()
            .map(|k| {
                let v = &k.view;
                serde_json::json!({
                    "at": k.at,
                    "target": v.target.to_array(),
                    "yaw": v.yaw,
                    "pitch": v.pitch,
                    "distance": v.distance,
                    "fov": v.fov_y,
                })
            })
            .collect();
        serde_json::json!({ "keys": keys, "turntable": self.turntable, "follow": self.follow })
    }

    /// From a project; keys that make no sense are left out.
    pub fn from_json(value: &serde_json::Value) -> Self {
        let number = |v: &serde_json::Value| v.as_f64().filter(|x| x.is_finite());
        let mut track = Self {
            turntable: number(&value["turntable"])
                .map_or(0.0, |t| t.clamp(-36_000.0, 36_000.0) as f32),
            follow: value["follow"].as_bool().unwrap_or(true),
            keys: Vec::new(),
        };
        for key in value["keys"].as_array().into_iter().flatten() {
            let target = key["target"].as_array().filter(|a| a.len() == 3);
            let parts = (
                number(&key["at"]).filter(|a| *a >= 0.0),
                target.and_then(|t| Some([number(&t[0])?, number(&t[1])?, number(&t[2])?])),
                number(&key["yaw"]),
                number(&key["pitch"]),
                number(&key["distance"]).filter(|d| *d > 0.0),
                number(&key["fov"]).filter(|f| *f > 0.0 && *f < f64::from(PI)),
            );
            if let (Some(at), Some(t), Some(yaw), Some(pitch), Some(distance), Some(fov)) = parts {
                let view = CameraView {
                    target: Vec3::new(t[0] as f32, t[1] as f32, t[2] as f32),
                    yaw: yaw as f32,
                    pitch: pitch as f32,
                    distance: distance as f32,
                    fov_y: fov as f32,
                };
                let i = track.keys.partition_point(|k| k.at < at);
                if track.keys.get(i).is_none_or(|k| (k.at - at).abs() >= SAME_PLACE) {
                    track.keys.insert(i, CameraKey { at, view });
                }
            }
        }
        track
    }
}

/// A view as numbers to interpolate.
fn components(view: &CameraView) -> [f32; 7] {
    let t = view.target;
    [t.x, t.y, t.z, view.yaw, view.pitch, view.distance.max(1e-6).ln(), view.fov_y]
}

/// Wraps an angle into `(-π, π]`.
fn wrap(angle: f32) -> f32 {
    let wrapped = (angle + PI).rem_euclid(TAU) - PI;
    if wrapped <= -PI { wrapped + TAU } else { wrapped }
}

/// The clock of a camera animation without a trajectory: a number of frames
/// played at a rate, as a trajectory's are.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraClock {
    pub length: usize,
    pub shown: usize,
    pub fps: f32,
    pub repeat: Repeat,
    pub playing: bool,
    forward: bool,
    due: Option<Instant>,
}

impl CameraClock {
    pub fn new(length: usize, fps: f32) -> Self {
        Self {
            length: length.clamp(*LENGTH_RANGE.start(), *LENGTH_RANGE.end()),
            shown: 0,
            fps: fps.clamp(*FPS_RANGE.start(), *FPS_RANGE.end()),
            repeat: Repeat::Loop,
            playing: false,
            forward: true,
            due: None,
        }
    }

    pub fn set_length(&mut self, length: usize) {
        self.length = length.clamp(*LENGTH_RANGE.start(), *LENGTH_RANGE.end());
        self.shown = self.shown.min(self.length - 1);
    }

    pub fn play(&mut self, now: Instant) {
        if self.repeat == Repeat::Once && self.shown + 1 >= self.length {
            self.shown = 0;
        }
        self.playing = true;
        self.due = Some(now);
    }

    pub fn pause(&mut self) {
        self.playing = false;
        self.due = None;
    }

    pub fn toggle(&mut self, now: Instant) {
        if self.playing { self.pause() } else { self.play(now) }
    }

    /// Pauses and moves `by` frames.
    pub fn step(&mut self, by: i64) {
        self.pause();
        self.seek((self.shown as i64 + by).clamp(0, self.length as i64 - 1) as usize);
    }

    pub fn seek(&mut self, frame: usize) {
        self.shown = frame.min(self.length - 1);
        self.due = None;
    }

    /// The frame to show now, if playing moved on.
    pub fn tick(&mut self, now: Instant) -> Option<usize> {
        if !self.playing || self.due.is_some_and(|due| now < due) {
            return None;
        }
        let last = self.length - 1;
        let next = match (self.forward, self.repeat) {
            (true, _) if self.shown < last => Some((self.shown + 1, true)),
            (false, _) if self.shown > 0 => Some((self.shown - 1, false)),
            (true, Repeat::Loop) => Some((0, true)),
            (false, Repeat::Loop) => Some((last, false)),
            (true, Repeat::Bounce) => Some((last.saturating_sub(1), false)),
            (false, Repeat::Bounce) => Some((1.min(last), true)),
            (_, Repeat::Once) => None,
        };
        let Some((frame, forward)) = next else {
            self.pause();
            return None;
        };
        let period = Duration::from_secs_f32(1.0 / self.fps.max(0.01));
        let due = self.due.unwrap_or(now) + period;
        self.due = Some(if due < now { now + period } else { due });
        self.shown = frame;
        self.forward = forward;
        Some(frame)
    }

    /// When the window should look at the clock again.
    pub fn wake_at(&self, now: Instant) -> Option<Instant> {
        if !self.playing {
            return None;
        }
        Some(self.due.map_or(now + POLL, |due| due.max(now)))
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({ "length": self.length, "fps": self.fps, "repeat": self.repeat.name() })
    }

    pub fn from_json(value: &serde_json::Value) -> Self {
        let length = value["length"].as_u64().map_or(120, |l| l as usize);
        let fps = value["fps"].as_f64().map_or(30.0, |f| f as f32);
        let mut clock = Self::new(length, fps);
        clock.repeat = value["repeat"].as_str().and_then(Repeat::from_name).unwrap_or_default();
        clock
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(yaw: f32, distance: f32) -> OrbitCamera {
        OrbitCamera { yaw, distance, ..OrbitCamera::default() }
    }

    #[test]
    fn kept_views_come_back_with_the_turntable_on() {
        let mut track = CameraTrack { turntable: 90.0, ..CameraTrack::default() };
        let seen = camera(0.4, 12.0);
        track.keep_view(5.0, &seen, 10.0);
        let back = track.view_at(5.0, (&camera(2.0, 3.0), 0.0), 10.0);
        assert!((wrap(back.yaw - seen.yaw)).abs() < 1e-5, "{} {}", back.yaw, seen.yaw);
        assert!((back.distance - seen.distance).abs() < 1e-4);
        assert!(track.animates() && track.moves_camera());
        track.follow = false;
        assert!(track.animates() && !track.moves_camera());
    }

    #[test]
    fn keys_are_kept_in_order_and_replaced() {
        let mut track = CameraTrack::default();
        assert!(!track.moves_camera());
        track.set_key(10.0, &camera(0.0, 10.0));
        track.set_key(0.0, &camera(1.0, 10.0));
        assert_eq!(track.set_key(10.0, &camera(2.0, 10.0)), 1);
        assert_eq!(track.keys.iter().map(|k| k.at).collect::<Vec<_>>(), [0.0, 10.0]);
        assert_eq!(track.keys[1].view.yaw, 2.0);
        track.move_key(0, 10.0);
        assert_eq!(track.keys.len(), 1, "the key moved onto takes the other's place");
        assert_eq!(track.keys[0].view.yaw, 1.0);
        assert!(track.moves_camera());
        track.follow = false;
        assert!(!track.moves_camera());
    }

    #[test]
    fn views_pass_through_the_keys_and_ease_at_the_ends() {
        let mut track = CameraTrack::default();
        track.set_key(0.0, &camera(0.0, 10.0));
        track.set_key(10.0, &camera(1.0, 40.0));
        track.set_key(20.0, &camera(0.5, 10.0));
        let base = OrbitCamera::default();
        let at = |p: f64| track.view_at(p, (&base, 0.0), 100.0);
        for k in &track.keys {
            let view = at(k.at);
            assert!((view.yaw - k.view.yaw).abs() < 1e-5);
            assert!((view.distance - k.view.distance).abs() < 1e-3);
        }
        // Before the first and after the last key the view holds.
        assert_eq!(at(-5.0).yaw, 0.0);
        assert!((at(30.0).yaw - 0.5).abs() < 1e-6);
        // Easing: little moves just after the first key.
        assert!(at(0.5).yaw < 0.5 * at(5.0).yaw);
        // The distance moves on a log scale: halfway is the geometric mean.
        let mut two = CameraTrack::default();
        two.set_key(0.0, &camera(0.0, 10.0));
        two.set_key(10.0, &camera(0.0, 40.0));
        assert!((two.view_at(5.0, (&base, 0.0), 100.0).distance - 20.0).abs() < 1e-3);
    }

    #[test]
    fn yaw_turns_the_short_way() {
        let mut track = CameraTrack::default();
        track.set_key(0.0, &camera(3.0, 10.0));
        track.set_key(10.0, &camera(-3.0, 10.0));
        let base = OrbitCamera::default();
        // From 3 to -3 radians the short way passes π, not 0.
        let middle = track.view_at(5.0, (&base, 0.0), 100.0).yaw;
        assert!(middle.abs() > 3.0, "{middle}");
    }

    #[test]
    fn turntables_close_a_loop() {
        let track = CameraTrack { turntable: 360.0, ..CameraTrack::default() };
        let start = camera(0.25, 10.0);
        let length = 120.0;
        // Without keys the turn adds to the camera as seen at place 30.
        let view = track.view_at(60.0, (&start, 30.0), length);
        assert!((wrap(view.yaw - 0.25) - wrap(TAU * 30.0 / 120.0)).abs() < 1e-5);
        // A whole timeline turns once: the frame after the last is the first.
        let end = track.view_at(length, (&start, 0.0), length);
        assert!(wrap(end.yaw - start.yaw).abs() < 1e-5);
        // With keys, the turn adds to the keys' view.
        let mut keyed = track.clone();
        keyed.set_key(0.0, &camera(0.0, 10.0));
        let quarter = keyed.view_at(30.0, (&start, 0.0), length).yaw;
        assert!((quarter - FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn tracks_round_trip_through_json() {
        let mut track = CameraTrack { turntable: -90.0, follow: false, keys: Vec::new() };
        track.set_key(3.5, &camera(0.7, 12.0));
        track.set_key(1.0, &OrbitCamera { target: Vec3::new(1.0, 2.0, 3.0), ..camera(0.1, 5.0) });
        let back = CameraTrack::from_json(&track.to_json());
        assert_eq!(back, track);
        let bad = serde_json::json!({ "keys": [{ "at": 1.0, "yaw": 0.0 }], "turntable": "x" });
        assert_eq!(CameraTrack::from_json(&bad), CameraTrack::default());
    }

    #[test]
    fn clocks_loop_and_bounce() {
        let start = Instant::now();
        let mut clock = CameraClock::new(3, 10.0);
        clock.play(start);
        let mut shown = Vec::new();
        for k in 0..5 {
            if let Some(frame) = clock.tick(start + Duration::from_millis(100 * k + 1)) {
                shown.push(frame);
            }
        }
        assert_eq!(shown, [1, 2, 0, 1, 2]);
        let mut bounce = CameraClock { repeat: Repeat::Bounce, ..CameraClock::new(3, 10.0) };
        bounce.play(start);
        let frames: Vec<usize> = (0..6)
            .filter_map(|k| bounce.tick(start + Duration::from_millis(100 * k + 1)))
            .collect();
        assert_eq!(frames, [1, 2, 1, 0, 1, 2]);
        let mut once = CameraClock { repeat: Repeat::Once, ..CameraClock::new(2, 10.0) };
        once.play(start);
        assert_eq!(once.tick(start), Some(1));
        assert_eq!(once.tick(start + Duration::from_millis(101)), None);
        assert!(!once.playing);
        let back = CameraClock::from_json(&bounce.to_json());
        assert_eq!((back.length, back.fps, back.repeat), (3, 10.0, Repeat::Bounce));
    }
}
