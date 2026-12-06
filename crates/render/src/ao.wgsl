// Ground-truth ambient occlusion (Jimenez et al. 2016), after the structure
// of Intel's XeGTAO (MIT): per pixel, a few screen-space slices around the
// view vector; in each, the highest horizon on both sides bounds the
// cosine-weighted visible arc. Noise varies per pixel in a 4×4 pattern (the
// lighting pass blurs it out) and per frame while the image accumulates.

@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var normal_tex: texture_2d<f32>;

const SLICES: u32 = 2u;
const STEPS: u32 = 4u;
const HALF_PI: f32 = 1.5707963;
// The outer part of the radius where occluders fade out.
const FALLOFF: f32 = 0.615;

fn fast_acos(x: f32) -> f32 {
    let a = abs(x);
    let r = (-0.156583 * a + HALF_PI) * sqrt(1.0 - a);
    return select(PI - r, r, x >= 0.0);
}

// Ordered 4×4 pattern in [0, 1): every 4×4 block sees each value once.
fn pattern(px: vec2<i32>) -> f32 {
    let x = u32(px.x) & 3u;
    let y = u32(px.y) & 3u;
    let bayer = array(0u, 8u, 2u, 10u, 12u, 4u, 14u, 6u, 3u, 11u, 1u, 9u, 15u, 7u, 13u, 5u);
    return (f32(bayer[y * 4u + x]) + 0.5) / 16.0;
}

fn sample_position(pixel: vec2<f32>, size: vec2<i32>) -> vec3<f32> {
    let px = clamp(vec2<i32>(pixel), vec2(0), size - 1);
    let depth = textureLoad(depth_tex, px, 0);
    return view_position(vec2<f32>(px) + 0.5, depth);
}

@fragment
fn fs_ao(in: ScreenIn) -> @location(0) f32 {
    let px = vec2<i32>(in.pos.xy);
    let size = vec2<i32>(textureDimensions(depth_tex));
    let depth = textureLoad(depth_tex, px, 0);
    let normal = textureLoad(normal_tex, px, 0);
    if depth <= 0.0 || normal.w <= 0.0 {
        return 1.0;
    }
    let p = view_position(in.pos.xy, depth);
    let n = normalize(normal.xyz);
    let view_vec = to_eye(p);

    let radius = v.extra.z;
    var px_per_unit = 0.5 * v.viewport.y * abs(v.proj[1][1]);
    if !is_orthographic() {
        px_per_unit /= -p.z;
    }
    // Capped by the whole image's height, so tiles match one render.
    let radius_px = min(radius * px_per_unit, 0.25 * v.flags.z);
    if radius_px < 1.5 {
        return 1.0;
    }
    let falloff_range = FALLOFF * radius;
    let falloff_mul = -1.0 / falloff_range;
    let falloff_add = (radius - falloff_range) / falloff_range + 1.0;

    let frame = noise_frame();
    let slice_noise = fract(pattern(px) + 0.6180340 * frame);
    let step_noise = fract(gradient_noise(in.pos.xy) + 0.7548777 * frame);

    var visibility = 0.0;
    for (var slice = 0u; slice < SLICES; slice++) {
        let phi = (f32(slice) + slice_noise) * PI / f32(SLICES);
        let dir = vec3(cos(phi), sin(phi), 0.0);
        // Screen y points down, view y up.
        let omega = vec2(dir.x, -dir.y);
        let ortho = dir - dot(dir, view_vec) * view_vec;
        let axis = normalize(cross(ortho, view_vec));
        let projected = n - axis * dot(n, axis);
        let projected_len = length(projected);
        let sign_n = select(-1.0, 1.0, dot(ortho, projected) >= 0.0);
        let cos_n = clamp(dot(projected, view_vec) / max(projected_len, 1e-6), 0.0, 1.0);
        let angle_n = sign_n * fast_acos(cos_n);
        let low0 = cos(angle_n + HALF_PI);
        let low1 = cos(angle_n - HALF_PI);
        var horizon0 = low0;
        var horizon1 = low1;
        for (var step = 0u; step < STEPS; step++) {
            let s = (f32(step) + step_noise) / f32(STEPS);
            let offset = omega * max(s * s * radius_px, 1.0 + f32(step));
            let d0 = sample_position(in.pos.xy + offset, size) - p;
            let d1 = sample_position(in.pos.xy - offset, size) - p;
            let len0 = length(d0);
            let len1 = length(d1);
            let w0 = clamp(len0 * falloff_mul + falloff_add, 0.0, 1.0);
            let w1 = clamp(len1 * falloff_mul + falloff_add, 0.0, 1.0);
            horizon0 = max(horizon0, mix(low0, dot(d0, view_vec) / max(len0, 1e-6), w0));
            horizon1 = max(horizon1, mix(low1, dot(d1, view_vec) / max(len1, 1e-6), w1));
        }
        var h0 = -fast_acos(horizon1);
        var h1 = fast_acos(horizon0);
        h0 = angle_n + clamp(h0 - angle_n, -HALF_PI, HALF_PI);
        h1 = angle_n + clamp(h1 - angle_n, -HALF_PI, HALF_PI);
        let sin_n = sin(angle_n);
        let arc0 = (cos_n + 2.0 * h0 * sin_n - cos(2.0 * h0 - angle_n)) / 4.0;
        let arc1 = (cos_n + 2.0 * h1 * sin_n - cos(2.0 * h1 - angle_n)) / 4.0;
        visibility += projected_len * (arc0 + arc1);
    }
    return clamp(visibility / f32(SLICES), 0.0, 1.0);
}
