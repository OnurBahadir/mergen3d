// Direct volume rendering: a ray per pixel marched front to back through a
// grid (a half-float 3D texture, sampled trilinearly), from where it
// enters the region drawn to where it leaves it or meets an opaque
// surface. Unlit emission and absorption: each sample's color and
// opacity come from a transfer function over the value; the opacity scales
// the extinction per Å. Samples start at a per-pixel, per-frame offset so
// the temporal pass averages the steps away. The result joins the
// translucent layers' weighted blend (mesh.wgsl, oit.wgsl).

struct VolumeDraw {
    // World (Å) to fractional coordinates of the grid's box.
    to_frac: mat4x4<f32>,
    // xyz: low corner of the region drawn, fractional; w: 1 for a periodic
    // grid (points at i/n, repeating), 0 for one with points at i/(n − 1).
    lo: vec4<f32>,
    // xyz: high corner of the region; w: step along rays, Å.
    hi: vec4<f32>,
    // xyz: grid points per axis; w: most steps per ray.
    dims: vec4<f32>,
    // x, y: the range's ends as the texture stores values (logarithms, or
    // values times a scale); z: extinction per Å where the opacity is 1.
    scale: vec4<f32>,
    // 256 sRGB colors with opacity (RGBA8, red in the lowest byte), four
    // to an element.
    colors: array<vec4<u32>, 64>,
}

@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var grid_tex: texture_3d<f32>;
@group(0) @binding(3) var grid_sampler: sampler;
@group(0) @binding(4) var<uniform> vol: VolumeDraw;

struct VolumeOut {
    // Premultiplied color and opacity, times the weight; summed.
    @location(0) accum: vec4<f32>,
    // Opacity; the target keeps the product of (1 − opacity).
    @location(1) reveal: f32,
}

// Texture coordinates of a fractional position of the box.
fn grid_coord(f: vec3<f32>) -> vec3<f32> {
    let n = vol.dims.xyz;
    if vol.lo.w > 0.5 {
        // The sampler repeats.
        return f + 0.5 / n;
    }
    return (clamp(f, vec3(0.0), vec3(1.0)) * (n - 1.0) + 0.5) / n;
}

fn transfer_entry(i: u32) -> vec4<f32> {
    return unpack4x8unorm(vol.colors[i / 4u][i % 4u]);
}

// Linear color and opacity at `s` (0 at the range's low end, 1 at its
// high end; beyond them, the ends').
fn transfer(s: f32) -> vec4<f32> {
    let x = clamp(s, 0.0, 1.0) * 255.0;
    let i = min(u32(floor(x)), 254u);
    let c = mix(transfer_entry(i), transfer_entry(i + 1u), x - f32(i));
    return vec4(srgb_to_linear(c.rgb), c.a);
}

@fragment
fn fs_volume(in: ScreenIn) -> VolumeOut {
    let px = in.pos.xy;
    let ray = pixel_ray(px);
    // Rays stop at opaque surfaces.
    var far = 3.0e38;
    let depth = textureLoad(depth_tex, vec2<i32>(px), 0);
    if depth > 0.0 {
        far = dot(view_position(px, depth) - ray.origin, ray.dir);
    }
    // The ray in fractional coordinates; t stays in Å along it.
    let to_frac = vol.to_frac * v.inv_view;
    let o = (to_frac * vec4(ray.origin, 1.0)).xyz;
    var d = (to_frac * vec4(ray.dir, 0.0)).xyz;
    d = select(d, vec3(1e-12), abs(d) < vec3(1e-12));
    let a = (vol.lo.xyz - o) / d;
    let b = (vol.hi.xyz - o) / d;
    let low = min(a, b);
    let high = max(a, b);
    let near = max(max(low.x, low.y), max(low.z, 0.0));
    let exit = min(min(high.x, high.y), min(high.z, far));
    if exit <= near {
        discard;
    }
    let step = vol.hi.w;
    let steps = min(u32(ceil((exit - near) / step)) + 1u, u32(vol.dims.w));
    let span = max(vol.scale.y - vol.scale.x, 1e-20);
    let jitter = fract(gradient_noise(px) + 0.618034 * noise_frame());
    var color = vec3(0.0);
    var alpha = 0.0;
    var mean_t = 0.0;
    var t = near + jitter * step;
    for (var i = 0u; i < steps; i++) {
        if t >= exit {
            break;
        }
        let stored = textureSampleLevel(grid_tex, grid_sampler, grid_coord(o + d * t), 0.0).r;
        let c = transfer((stored - vol.scale.x) / span);
        let opacity = 1.0 - exp(-c.a * vol.scale.z * step);
        let w = (1.0 - alpha) * opacity;
        color += w * c.rgb;
        mean_t += w * t;
        alpha += w;
        if alpha > 0.995 {
            break;
        }
        t += step;
    }
    if alpha < 1e-4 {
        discard;
    }
    // Weighted like a translucent surface where the volume's light comes
    // from on average.
    let z = abs((ray.origin + ray.dir * (mean_t / alpha)).z);
    let weight = alpha * clamp(10.0 / (1e-5 + pow(z / 5.0, 2.0) + pow(z / 200.0, 6.0)), 1e-2, 3e3);
    // `color` is already premultiplied by the opacity.
    return VolumeOut(vec4(color, alpha) * weight, alpha);
}
