// Shared by every MERGEN3D shader: the per-view uniform and small helpers.
// Rust mirrors `View` in `renderer.rs` (ViewUniform). The shadow pass binds
// the same struct filled for the key light, so geometry shaders work for both.

struct View {
    view: mat4x4<f32>,
    // Jittered for temporal anti-aliasing.
    proj: mat4x4<f32>,
    inv_view: mat4x4<f32>,
    inv_proj: mat4x4<f32>,
    // World to the key light's clip space, for shadow lookups.
    light_view_proj: mat4x4<f32>,
    // Unjittered world to clip of the previous frame, for reprojection.
    prev_view_proj: mat4x4<f32>,
    // xyz: unit vector toward the key light, in view space; w: size of one
    // shadow map texel in Å.
    light_dir: vec4<f32>,
    // x, y: size in pixels; z, w: 1 / size.
    viewport: vec4<f32>,
    // x: 1 for orthographic; y: atom radius scale; z: radius for every atom
    // (0 = each atom's own); w: bond radius.
    geometry: vec4<f32>,
    // x: lighting (0 realistic, 1 classic, 2 stylized toon, 3 pastel); y: ambient
    // occlusion strength; z: shadow strength; w: outline strength.
    shading: vec4<f32>,
    // x: weight of the new frame in the history while the camera moves, 1
    // to start over, 0 while still (each pixel then averages its frames);
    // y: 1 while the camera is still; z: frame number; w: exposure.
    temporal: vec4<f32>,
    // rgb: background color, linear.
    background: vec4<f32>,
    // x: view-space z where orthographic rays start (also the orthographic
    // depth half-range); y: line width in pixels; z: ambient occlusion radius
    // in Å; w: near plane distance.
    extra: vec4<f32>,
    // x: 1 if atoms are drawn (bond colors then split between the atom
    // surfaces instead of at the middle); y: scale of sizes given in pixels
    // (1 on screen, more in images rendered larger); z: height in pixels of
    // the whole image (more than the target's when rendering a tile of it);
    // w: 1 when a path traced image replaces the lit surfaces.
    flags: vec4<f32>,
    // rgb: selection color, linear; w: width of the selection ring in pixels.
    highlight: vec4<f32>,
    // x: id of the object under the cursor (0 = none); y: the same as of
    // the last frame; z: bit 0 if any atom is selected, bit 1 if any was in
    // the last frame, bit 2 if selection or cursor object changed since.
    pick: vec4<u32>,
    // x: how far pastel colors are lightened toward white; y: share of the
    // light contour lines keep (0: black; in pastel 0.218, a shade that looks
    // half as bright); z: 1 when atoms, bonds, meshes and arrows are drawn
    // as background (they still hide what is behind them).
    style: vec4<f32>,
}

@group(0) @binding(0) var<uniform> v: View;

const PI: f32 = 3.14159265358979;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3(2.4));
    return select(hi, lo, c <= vec3(0.04045));
}

fn unpack_color(rgba8: u32) -> vec3<f32> {
    return srgb_to_linear(unpack4x8unorm(rgba8).rgb);
}

fn is_orthographic() -> bool {
    return v.geometry.x > 0.5;
}

// Normalized device coordinates of a framebuffer position.
fn ndc_of(pixel: vec2<f32>) -> vec2<f32> {
    return vec2(pixel.x * v.viewport.z * 2.0 - 1.0, 1.0 - pixel.y * v.viewport.w * 2.0);
}

// The view ray through a framebuffer position: perspective rays leave the
// eye, orthographic ones run along -z from in front of everything.
struct Ray {
    origin: vec3<f32>,
    dir: vec3<f32>,
}

fn pixel_ray(pixel: vec2<f32>) -> Ray {
    let p = v.inv_proj * vec4(ndc_of(pixel), 0.5, 1.0);
    if is_orthographic() {
        return Ray(vec3(p.xy / p.w, v.extra.x), vec3(0.0, 0.0, -1.0));
    }
    return Ray(vec3(0.0), normalize(p.xyz / p.w));
}

// Depth (reversed Z) of a view-space point.
fn depth_of(p: vec3<f32>) -> f32 {
    let clip = v.proj * vec4(p, 1.0);
    return clip.z / clip.w;
}

// View-space distance in front of the eye for a depth buffer value.
fn linear_depth(depth: f32) -> f32 {
    if is_orthographic() {
        return v.extra.x * (1.0 - 2.0 * depth);
    }
    return v.extra.w / max(depth, 1e-30);
}

// View-space position of the framebuffer position `pixel` at `depth`.
fn view_position(pixel: vec2<f32>, depth: f32) -> vec3<f32> {
    let p = v.inv_proj * vec4(ndc_of(pixel), depth, 1.0);
    return p.xyz / p.w;
}

// Direction from a view-space point toward the eye.
fn to_eye(p: vec3<f32>) -> vec3<f32> {
    if is_orthographic() {
        return vec3(0.0, 0.0, 1.0);
    }
    return normalize(-p);
}

// Per-pixel noise in [0, 1) (Jimenez 2014, interleaved gradient noise).
fn gradient_noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}

// Frame number for noise that should change every frame only while the
// result is being accumulated.
fn noise_frame() -> f32 {
    return v.temporal.z;
}

// Fullscreen triangle for the post passes.
struct ScreenIn {
    @builtin(position) pos: vec4<f32>,
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) index: u32) -> ScreenIn {
    let corner = vec2(f32((index << 1u) & 2u), f32(index & 2u));
    return ScreenIn(vec4(corner * 2.0 - 1.0, 0.0, 1.0));
}
