//! Turntable orbit camera in a Z-up world (crystallographic c ∥ z).

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use glam::camera::rh::{proj::directx, view::look_to_mat4};
use glam::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Perspective,
    Orthographic,
}

/// Standard viewing directions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewPreset {
    /// Looking along +y (eye on −y), x to the right, z up.
    Front,
    Back,
    /// Looking along −x (eye on +x): a toward the viewer, b right, c up.
    Right,
    Left,
    /// Looking along −z (eye on +z): c toward the viewer, a right, b up.
    Top,
    Bottom,
}

impl ViewPreset {
    /// `(yaw, pitch)` in radians.
    fn angles(self) -> (f32, f32) {
        match self {
            ViewPreset::Front => (0.0, 0.0),
            ViewPreset::Back => (PI, 0.0),
            ViewPreset::Right => (FRAC_PI_2, 0.0),
            ViewPreset::Left => (-FRAC_PI_2, 0.0),
            ViewPreset::Top => (0.0, FRAC_PI_2),
            ViewPreset::Bottom => (0.0, -FRAC_PI_2),
        }
    }

    /// View along the a, b or c axis, with that axis pointing at the viewer.
    pub const ALONG_A: ViewPreset = ViewPreset::Right;
    pub const ALONG_B: ViewPreset = ViewPreset::Back;
    pub const ALONG_C: ViewPreset = ViewPreset::Top;
}

/// A turntable camera orbiting `target`.
///
/// `yaw` rotates around world z, `pitch` is the elevation above the xy plane.
/// The basis is built from yaw directly, so straight top/bottom views
/// (`pitch = ±π/2`) stay well defined.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Distance from the eye to `target`, in Å.
    pub distance: f32,
    /// Vertical field of view in radians; also sets the orthographic zoom.
    pub fov_y: f32,
    pub projection: Projection,
    /// Radius of the scene, used for orthographic depth range and near plane.
    pub scene_radius: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.35,
            pitch: 0.3,
            distance: 20.0,
            fov_y: 30f32.to_radians(),
            projection: Projection::Perspective,
            scene_radius: 10.0,
        }
    }
}

impl OrbitCamera {
    /// Unit vector from `target` toward the eye.
    pub fn eye_dir(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(cp * sy, -cp * cy, sp)
    }

    pub fn eye(&self) -> Vec3 {
        self.target + self.eye_dir() * self.distance
    }

    /// Orthonormal `(right, up, forward)` basis in world space.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = -self.eye_dir();
        let (sy, cy) = self.yaw.sin_cos();
        let right = Vec3::new(cy, sy, 0.0);
        let up = right.cross(forward);
        (right, up, forward)
    }

    pub fn view_matrix(&self) -> Mat4 {
        let (_, up, forward) = self.basis();
        look_to_mat4(self.eye(), forward, up)
    }

    /// Reversed-Z projection (near → 1, far → 0) for a `Greater` depth test,
    /// in the WebGPU clip convention (z ∈ [0, 1], y up).
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(1e-4);
        match self.projection {
            Projection::Perspective => {
                directx::perspective_infinite_reverse(self.fov_y, aspect, self.near_plane())
            }
            Projection::Orthographic => {
                let half_h = self.view_half_height();
                let half_w = half_h * aspect;
                let extent = self.orthographic_extent();
                reversed_orthographic(half_w, half_h, -extent, extent)
            }
        }
    }

    /// Distance from the eye to the near plane (perspective).
    pub fn near_plane(&self) -> f32 {
        (self.distance * 1e-3).max(1e-3)
    }

    /// Orthographic views keep view-space z in `[-extent, extent]`, so
    /// everything around the target is visible, even behind the eye.
    pub fn orthographic_extent(&self) -> f32 {
        self.distance + 4.0 * self.scene_radius
    }

    /// Half the visible height at the target plane, in Å.
    pub fn view_half_height(&self) -> f32 {
        self.distance * (0.5 * self.fov_y).tan()
    }

    /// Rotates around the target. Positive `d_yaw` turns the view left,
    /// positive `d_pitch` raises the eye.
    pub fn orbit(&mut self, d_yaw: f32, d_pitch: f32) {
        self.yaw = wrap_angle(self.yaw + d_yaw);
        self.pitch = (self.pitch + d_pitch).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    /// Moves the target so the scene follows a cursor drag of `(dx, dy)` pixels.
    pub fn pan_pixels(&mut self, dx: f32, dy: f32, viewport_height_px: f32) {
        let (right, up, _) = self.basis();
        let units_per_px = 2.0 * self.view_half_height() / viewport_height_px.max(1.0);
        self.target += (-right * dx + up * dy) * units_per_px;
    }

    /// Multiplies the distance by `factor` (< 1 zooms in).
    pub fn zoom(&mut self, factor: f32) {
        let max = (self.scene_radius * 1e3).max(1e3);
        self.distance = (self.distance * factor).clamp(1e-2, max);
    }

    /// Centers and zooms so a sphere fits the viewport.
    pub fn frame_sphere(&mut self, center: Vec3, radius: f32, aspect: f32) {
        let radius = radius.max(1e-3);
        let half_fov_y = 0.5 * self.fov_y;
        let half_fov_x = (half_fov_y.tan() * aspect.max(1e-4)).atan();
        let half_fov = half_fov_y.min(half_fov_x);
        self.target = center;
        self.scene_radius = radius;
        self.distance = radius / half_fov.sin() * 1.05;
    }

    pub fn set_preset(&mut self, preset: ViewPreset) {
        (self.yaw, self.pitch) = preset.angles();
    }

    /// Turns the eye so `toward_viewer` points from the target at it: the
    /// view looks down that direction. Straight up or down keeps the yaw.
    pub fn look_along(&mut self, toward_viewer: Vec3) {
        let d = toward_viewer.normalize_or_zero();
        if d == Vec3::ZERO {
            return;
        }
        self.pitch = d.z.clamp(-1.0, 1.0).asin();
        if d.z.abs() < 1.0 - 1e-6 {
            self.yaw = d.x.atan2(-d.y);
        }
    }

    /// Interpolates between two cameras for smooth view transitions:
    /// shortest-path yaw, log-space distance.
    pub fn lerp(a: &OrbitCamera, b: &OrbitCamera, t: f32) -> OrbitCamera {
        let t = t.clamp(0.0, 1.0);
        let d_yaw = wrap_angle(b.yaw - a.yaw);
        let distance = (a.distance.ln() + (b.distance.ln() - a.distance.ln()) * t).exp();
        OrbitCamera {
            target: a.target.lerp(b.target, t),
            yaw: wrap_angle(a.yaw + d_yaw * t),
            pitch: a.pitch + (b.pitch - a.pitch) * t,
            distance,
            fov_y: a.fov_y + (b.fov_y - a.fov_y) * t,
            projection: b.projection,
            scene_radius: b.scene_radius,
        }
    }
}

/// Wraps an angle into `(-π, π]`.
fn wrap_angle(angle: f32) -> f32 {
    let wrapped = (angle + PI).rem_euclid(TAU) - PI;
    if wrapped <= -PI { wrapped + TAU } else { wrapped }
}

/// Right-handed orthographic projection with reversed depth: view-space
/// `z = -near` maps to 1 and `z = -far` to 0.
pub(crate) fn reversed_orthographic(half_w: f32, half_h: f32, near: f32, far: f32) -> Mat4 {
    let depth = far - near;
    Mat4::from_cols(
        Vec4::new(1.0 / half_w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / half_h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0 / depth, 0.0),
        Vec4::new(0.0, 0.0, far / depth, 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_vec_eq(a: Vec3, b: Vec3) {
        assert!(a.abs_diff_eq(b, 1e-5), "{a} != {b}");
    }

    #[test]
    fn presets_put_the_eye_on_the_expected_axis() {
        let mut cam = OrbitCamera::default();
        let cases = [
            (ViewPreset::Front, -Vec3::Y),
            (ViewPreset::Back, Vec3::Y),
            (ViewPreset::Right, Vec3::X),
            (ViewPreset::Left, -Vec3::X),
            (ViewPreset::Top, Vec3::Z),
            (ViewPreset::Bottom, -Vec3::Z),
        ];
        for (preset, eye_dir) in cases {
            cam.set_preset(preset);
            assert_vec_eq(cam.eye_dir(), eye_dir);
        }
    }

    #[test]
    fn looking_along_a_direction_puts_the_eye_on_it() {
        let mut cam = OrbitCamera::default();
        for direction in [Vec3::X, Vec3::new(1.0, 1.0, 0.0), Vec3::new(-1.0, 2.0, 3.0), -Vec3::Y] {
            cam.look_along(direction);
            assert_vec_eq(cam.eye_dir(), direction.normalize());
        }
        // Straight down keeps the yaw.
        cam.look_along(Vec3::new(1.0, 0.0, 0.0));
        cam.look_along(-Vec3::Z);
        assert_vec_eq(cam.eye_dir(), -Vec3::Z);
        assert!((cam.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
        cam.look_along(Vec3::ZERO);
        assert_vec_eq(cam.eye_dir(), -Vec3::Z);
    }

    #[test]
    fn basis_is_orthonormal_including_top_view() {
        let mut cam = OrbitCamera::default();
        for preset in [ViewPreset::Top, ViewPreset::Bottom, ViewPreset::Front] {
            cam.set_preset(preset);
            let (r, u, f) = cam.basis();
            assert!((r.length() - 1.0).abs() < 1e-5);
            assert!((u.length() - 1.0).abs() < 1e-5);
            assert!(r.dot(u).abs() < 1e-5 && r.dot(f).abs() < 1e-5 && u.dot(f).abs() < 1e-5);
            // Right-handed: right × up = backward.
            assert_vec_eq(r.cross(u), -f);
        }
        cam.set_preset(ViewPreset::Top);
        let (r, u, _) = cam.basis();
        assert_vec_eq(r, Vec3::X);
        assert_vec_eq(u, Vec3::Y);
    }

    #[test]
    fn target_projects_to_screen_center_with_reversed_depth() {
        for projection in [Projection::Perspective, Projection::Orthographic] {
            let cam = OrbitCamera { projection, ..OrbitCamera::default() };
            let clip = cam.projection_matrix(1.5) * cam.view_matrix() * cam.target.extend(1.0);
            let ndc = clip.truncate() / clip.w;
            assert!(ndc.x.abs() < 1e-5 && ndc.y.abs() < 1e-5);
            assert!(ndc.z > 0.0 && ndc.z < 1.0, "{projection:?} depth {}", ndc.z);

            // A point closer to the eye must get a larger (reversed) depth.
            let near_point = cam.target + cam.eye_dir() * 1.0;
            let clip_near = cam.projection_matrix(1.5) * cam.view_matrix() * near_point.extend(1.0);
            assert!(clip_near.z / clip_near.w > ndc.z);
        }
    }

    #[test]
    fn framed_sphere_fits_in_view() {
        let mut cam = OrbitCamera::default();
        cam.frame_sphere(Vec3::new(1.0, 2.0, 3.0), 50.0, 0.5);
        assert_vec_eq(cam.target, Vec3::new(1.0, 2.0, 3.0));
        // Narrow viewport: horizontal half-FOV limits the fit.
        let half_fov_x = ((0.5 * cam.fov_y).tan() * 0.5).atan();
        assert!(cam.distance * half_fov_x.sin() >= 50.0);
    }

    #[test]
    fn yaw_lerp_takes_the_short_way_round() {
        let a = OrbitCamera { yaw: PI - 0.1, ..OrbitCamera::default() };
        let b = OrbitCamera { yaw: -PI + 0.1, ..OrbitCamera::default() };
        let mid = OrbitCamera::lerp(&a, &b, 0.5);
        assert!((mid.yaw.abs() - PI).abs() < 1e-4, "yaw {}", mid.yaw);
    }
}
