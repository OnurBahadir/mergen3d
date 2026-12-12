//! Where light comes from: an environment around the scene and a key light.
//!
//! Every environment becomes a latitude–longitude map (z up) with the
//! tables to pick directions in proportion to their light, so the path
//! tracer samples a studio, a sky and an HDR photograph the same way. The
//! studio and the gradient turn with the camera, as the raster view's light
//! does; the sky and images stay with the scene. The key light is a small
//! disk in the sky, traced and sampled on its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Mat3, Vec3};

/// An HDR image of the surroundings in latitude–longitude layout.
#[derive(Clone, PartialEq)]
pub struct EnvImage {
    pub width: usize,
    pub height: usize,
    /// Linear RGB, rows from the top (the zenith).
    pub pixels: Vec<[f32; 3]>,
    pub path: PathBuf,
}

impl std::fmt::Debug for EnvImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "EnvImage({} × {}, {})", self.width, self.height, self.path.display())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum EnvError {
    #[error("could not read {0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("{0} is not a Radiance HDR file: {1}")]
    Hdr(PathBuf, &'static str),
    #[error("could not read the OpenEXR file {0}: {1}")]
    Exr(PathBuf, String),
    #[error("{0}: environments are Radiance .hdr or OpenEXR .exr files")]
    Format(PathBuf),
}

/// Widest map kept: larger images are averaged down to this.
const MAX_WIDTH: usize = 2048;

impl EnvImage {
    /// Reads a Radiance `.hdr` or an OpenEXR `.exr` file.
    pub fn open(path: &Path) -> Result<Self, EnvError> {
        let extension =
            path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
        let image = match extension.as_str() {
            "hdr" | "pic" | "rgbe" => {
                let bytes = std::fs::read(path).map_err(|e| EnvError::Io(path.into(), e))?;
                crate::hdr::read(&bytes)
                    .map(|(width, height, pixels)| Self {
                        width,
                        height,
                        pixels,
                        path: path.into(),
                    })
                    .map_err(|why| EnvError::Hdr(path.into(), why))?
            }
            "exr" => read_exr(path)?,
            _ => return Err(EnvError::Format(path.into())),
        };
        Ok(image.shrunk())
    }

    /// Halved until it is at most `MAX_WIDTH` wide, each pixel the mean of
    /// four.
    fn shrunk(mut self) -> Self {
        while self.width > MAX_WIDTH && self.height >= 2 {
            let (w, h) = (self.width / 2, self.height / 2);
            let at = |x: usize, y: usize| self.pixels[y * self.width + x];
            let mut pixels = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let quad = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y)]
                        .into_iter()
                        .chain([at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)]);
                    let sum = quad.fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
                    pixels.push(sum.map(|c| c / 4.0));
                }
            }
            self.width = w;
            self.height = h;
            self.pixels = pixels;
        }
        self
    }
}

fn read_exr(path: &Path) -> Result<EnvImage, EnvError> {
    use exr::prelude::*;
    let image = read_first_rgba_layer_from_file(
        path,
        |resolution, _| (resolution.width(), vec![[0.0f32; 3]; resolution.area()]),
        |(width, pixels): &mut (usize, Vec<[f32; 3]>), at, (r, g, b, _): (f32, f32, f32, f32)| {
            pixels[at.y() * *width + at.x()] = [r, g, b];
        },
    )
    .map_err(|e| EnvError::Exr(path.into(), e.to_string()))?;
    let size = image.layer_data.size;
    let (_, pixels) = image.layer_data.channel_data.pixels;
    Ok(EnvImage { width: size.width(), height: size.height(), pixels, path: path.into() })
}

/// The surroundings the scene is lit by.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Environment {
    /// The raster view's studio: a bright sky over a dark floor and a key
    /// light from the upper left, turning with the camera.
    #[default]
    Studio,
    /// A blue sky over a grey ground, with the sun.
    Sky,
    /// Soft light from above and in front, without a key light, turning
    /// with the camera: even, shadowless figures.
    Gradient,
    /// An HDR photograph of surroundings.
    Image(Arc<EnvImage>),
}

impl Environment {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Studio => "Studio",
            Self::Sky => "Sky",
            Self::Gradient => "Gradient",
            Self::Image(_) => "HDR image",
        }
    }

    /// `studio`, `sky` or `gradient` (an image is a file path).
    pub fn key(&self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Sky => "sky",
            Self::Gradient => "gradient",
            Self::Image(_) => "image",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.to_ascii_lowercase().as_str() {
            "studio" => Some(Self::Studio),
            "sky" => Some(Self::Sky),
            "gradient" => Some(Self::Gradient),
            _ => None,
        }
    }

    /// Whether it turns with the camera.
    pub fn follows_camera(&self) -> bool {
        matches!(self, Self::Studio | Self::Gradient)
    }

    pub fn image_path(&self) -> Option<&Path> {
        match self {
            Self::Image(image) => Some(&image.path),
            _ => None,
        }
    }
}

/// How a scene is lit.
#[derive(Clone, Debug, PartialEq)]
pub struct Lighting {
    pub environment: Environment,
    /// Multiplies the environment and the key light.
    pub intensity: f32,
    /// Turn of a scene-fixed environment around the vertical, in degrees.
    pub rotation: f32,
    /// The environment shows behind the scene; otherwise the background
    /// color does (and images can be transparent there).
    pub show_environment: bool,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            environment: Environment::Studio,
            intensity: 1.0,
            rotation: 0.0,
            show_environment: false,
        }
    }
}

/// The raster view's key light, toward the light in view space
/// (`renderer.rs`), and its irradiance (`shading.wgsl`).
const STUDIO_KEY: Vec3 = Vec3::new(-0.55, 0.68, 0.48);
const STUDIO_KEY_IRRADIANCE: f32 = 3.3;
const SUN: Vec3 = Vec3::new(-0.45, -0.55, 0.7);
const SUN_IRRADIANCE: f32 = 3.0;
/// Angular radius of the key light: soft shadow edges.
const KEY_RADIUS_DEG: f32 = 3.0;
/// Size of the maps made in the program.
const MADE_WIDTH: usize = 512;
const MADE_HEIGHT: usize = 256;

/// A disk light far away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyLight {
    /// Toward the light, in the map's frame.
    pub direction: Vec3,
    pub cos_radius: f32,
    /// Radiance of the disk.
    pub radiance: Vec3,
}

/// An environment as the GPU takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedEnvironment {
    pub width: usize,
    pub height: usize,
    /// Linear RGB radiance, rows from the zenith.
    pub texels: Vec<[f32; 3]>,
    /// Cumulative share of light by row (height + 1 values, 0 to 1).
    pub marginal: Vec<f32>,
    /// Cumulative share within each row (width + 1 values per row).
    pub conditional: Vec<f32>,
    /// Mean of the sampling weight over the map (its pdf's normalization).
    pub mean_weight: f32,
    pub key: Option<KeyLight>,
    pub follows_camera: bool,
}

/// The map's direction of texel center (u, v), z up, u = 0.5 along +x.
pub fn direction(u: f32, v: f32) -> Vec3 {
    let phi = (2.0 * u - 1.0) * std::f32::consts::PI;
    let theta = v * std::f32::consts::PI;
    let (st, ct) = theta.sin_cos();
    let (sp, cp) = phi.sin_cos();
    Vec3::new(st * cp, st * sp, ct)
}

/// Map frame from view space (x right, y up, z toward the viewer): the
/// map's z is up.
pub fn view_to_map(d: Vec3) -> Vec3 {
    Vec3::new(d.x, -d.z, d.y)
}

fn map_to_view(d: Vec3) -> Vec3 {
    Vec3::new(d.x, d.z, -d.y)
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Lighting {
    /// The map and tables for the GPU.
    pub fn bake(&self) -> BakedEnvironment {
        let (width, height, texels) = match &self.environment {
            Environment::Image(image) => (image.width, image.height, image.pixels.clone()),
            other => {
                let mut texels = Vec::with_capacity(MADE_WIDTH * MADE_HEIGHT);
                for y in 0..MADE_HEIGHT {
                    for x in 0..MADE_WIDTH {
                        let u = (x as f32 + 0.5) / MADE_WIDTH as f32;
                        let v = (y as f32 + 0.5) / MADE_HEIGHT as f32;
                        texels.push(made_radiance(other, direction(u, v)));
                    }
                }
                (MADE_WIDTH, MADE_HEIGHT, texels)
            }
        };
        // Weights: luminance on the sphere (rows shrink toward the poles).
        let mut conditional = Vec::with_capacity((width + 1) * height);
        let mut row_sums = Vec::with_capacity(height);
        for y in 0..height {
            let sin = ((y as f32 + 0.5) / height as f32 * std::f32::consts::PI).sin();
            let mut sum = 0.0f64;
            let start = conditional.len();
            conditional.push(0.0);
            for x in 0..width {
                sum += f64::from(luminance(texels[y * width + x]).max(0.0) * sin);
                conditional.push(sum as f32);
            }
            let row = &mut conditional[start..];
            if sum > 0.0 {
                row.iter_mut().for_each(|c| *c = (f64::from(*c) / sum) as f32);
            } else {
                row.iter_mut().enumerate().for_each(|(i, c)| *c = i as f32 / width as f32);
            }
            row_sums.push(sum);
        }
        let total: f64 = row_sums.iter().sum();
        let mut marginal = Vec::with_capacity(height + 1);
        marginal.push(0.0);
        let mut running = 0.0f64;
        for (y, sum) in row_sums.iter().enumerate() {
            running += sum;
            marginal.push(if total > 0.0 {
                (running / total) as f32
            } else {
                (y + 1) as f32 / height as f32
            });
        }
        let mean_weight = (total / (width * height) as f64) as f32;
        BakedEnvironment {
            width,
            height,
            texels,
            marginal,
            conditional,
            mean_weight,
            key: self.key_light(),
            follows_camera: self.environment.follows_camera(),
        }
    }

    fn key_light(&self) -> Option<KeyLight> {
        let (direction, irradiance) = match self.environment {
            Environment::Studio => (view_to_map(STUDIO_KEY.normalize()), STUDIO_KEY_IRRADIANCE),
            Environment::Sky => (SUN.normalize(), SUN_IRRADIANCE),
            _ => return None,
        };
        let cos_radius = KEY_RADIUS_DEG.to_radians().cos();
        let solid_angle = 2.0 * std::f32::consts::PI * (1.0 - cos_radius);
        let radiance = Vec3::splat(irradiance / solid_angle);
        let radiance = match self.environment {
            Environment::Sky => radiance * Vec3::new(1.0, 0.95, 0.88),
            _ => radiance,
        };
        Some(KeyLight { direction, cos_radius, radiance })
    }

    /// World directions into the map's frame, for a camera whose view
    /// matrix turns world into view space by `view_rotation`.
    pub fn map_from_world(&self, view_rotation: Mat3) -> Mat3 {
        if self.environment.follows_camera() {
            Mat3::from_cols(
                view_to_map(view_rotation.x_axis),
                view_to_map(view_rotation.y_axis),
                view_to_map(view_rotation.z_axis),
            )
        } else {
            Mat3::from_rotation_z(-self.rotation.to_radians())
        }
    }
}

/// Radiance of an environment made in the program, toward map direction `d`.
fn made_radiance(environment: &Environment, d: Vec3) -> [f32; 3] {
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mix = |a: Vec3, b: Vec3, t: f32| a + (b - a) * t;
    let color = match environment {
        Environment::Studio => {
            // shading.wgsl's environment(), in view space.
            let v = map_to_view(d);
            let sky = Vec3::new(0.30, 0.32, 0.36);
            let floor = Vec3::new(0.07, 0.065, 0.06);
            let fill = Vec3::splat(0.10);
            mix(floor, sky, smooth(-0.35, 0.65, v.y)) + fill * v.z.max(0.0)
        }
        Environment::Gradient => {
            let v = map_to_view(d);
            let low = Vec3::new(0.16, 0.16, 0.17);
            let high = Vec3::new(1.15, 1.15, 1.18);
            mix(low, high, smooth(-0.55, 0.95, v.y)) + Vec3::splat(0.35) * v.z.max(0.0)
        }
        Environment::Sky => {
            let zenith = Vec3::new(0.16, 0.30, 0.68);
            let horizon = Vec3::new(0.62, 0.70, 0.80);
            let ground = Vec3::new(0.11, 0.10, 0.09);
            if d.z >= 0.0 {
                mix(horizon, zenith, d.z.sqrt())
            } else {
                mix(horizon * 0.45, ground, smooth(0.0, 0.25, -d.z))
            }
        }
        Environment::Image(_) => Vec3::ZERO,
    };
    color.to_array()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_cover_the_sphere_with_z_up() {
        assert!((direction(0.5, 0.0) - Vec3::Z).length() < 1e-6);
        assert!((direction(0.5, 0.5) - Vec3::X).length() < 1e-6);
        assert!((direction(0.75, 0.5) - Vec3::Y).length() < 1e-6);
        assert!((direction(0.0, 1.0) + Vec3::Z).length() < 1e-6);
        for d in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::new(0.3, -0.5, 0.8).normalize()] {
            assert!((map_to_view(view_to_map(d)) - d).length() < 1e-6);
        }
    }

    #[test]
    fn tables_follow_the_light() {
        let baked = Lighting::default().bake();
        assert_eq!(baked.texels.len(), baked.width * baked.height);
        assert_eq!(baked.marginal.len(), baked.height + 1);
        assert_eq!(baked.conditional.len(), (baked.width + 1) * baked.height);
        assert_eq!(*baked.marginal.last().unwrap(), 1.0);
        assert!(baked.marginal.windows(2).all(|w| w[1] >= w[0]));
        // The studio is brighter above: the upper half takes most samples.
        assert!(baked.marginal[baked.height / 2] > 0.6);
        let key = baked.key.unwrap();
        assert!(key.direction.z > 0.5, "the key light is above");
        // Its disk gives the raster view's irradiance.
        let solid_angle = 2.0 * std::f32::consts::PI * (1.0 - key.cos_radius);
        assert!((key.radiance.x * solid_angle - STUDIO_KEY_IRRADIANCE).abs() < 1e-3);
        assert!(
            Lighting { environment: Environment::Gradient, ..Lighting::default() }
                .bake()
                .key
                .is_none()
        );
    }

    #[test]
    fn camera_environments_turn_with_the_view() {
        let lighting = Lighting::default();
        // A camera looking down −y (view −z = world +y): world up is view up.
        let view = Mat3::from_cols(Vec3::X, Vec3::Z, -Vec3::Y).transpose();
        let m = lighting.map_from_world(view);
        assert!((m * Vec3::Z - Vec3::Z).length() < 1e-6, "world up is the map's up");
        let sky = Lighting { environment: Environment::Sky, rotation: 90.0, ..lighting };
        assert!((sky.map_from_world(view) * Vec3::Y - Vec3::X).length() < 1e-6);
    }
}
