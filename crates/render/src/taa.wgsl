// Temporal anti-aliasing and accumulation.
//
// Every frame is rendered with a sub-pixel jitter. While the camera is still,
// each pixel averages its frames without resampling, which converges to a
// supersampled image (and averages the AO and shadow noise away); the
// history's alpha counts the frames, so a pixel whose selection mark changed
// can start over alone. While the camera moves, the history is reprojected
// through the depth buffer and clamped to the current pixel's 3×3
// neighbourhood so that nothing ghosts.

@group(0) @binding(1) var current: texture_2d<f32>;
@group(0) @binding(2) var history: texture_2d<f32>;
@group(0) @binding(3) var depth_tex: texture_depth_2d;
@group(0) @binding(4) var linear_sampler: sampler;

// Mirrors `ACCUMULATED_FRAMES` in renderer.rs.
const ACCUMULATED_FRAMES: f32 = 32.0;

struct Resolved {
    @location(0) history: vec4<f32>,
    @location(1) color: vec4<f32>,
}

@fragment
fn fs_taa(in: ScreenIn) -> Resolved {
    let px = vec2<i32>(in.pos.xy);
    let lit = textureLoad(current, px, 0);
    let now = lit.rgb;
    let weight = v.temporal.x;
    var result = now;
    var frames = 1.0;
    if weight < 1.0 && lit.a > 0.5 {
        if v.temporal.y > 0.5 {
            let past = textureLoad(history, px, 0);
            let n = clamp(past.a, 1.0, ACCUMULATED_FRAMES - 1.0);
            result = mix(past.rgb, now, 1.0 / (n + 1.0));
            frames = n + 1.0;
        } else {
            // Homogeneous all the way: background depth 0 is a point at
            // infinity in perspective and still reprojects by rotation.
            let depth = textureLoad(depth_tex, px, 0);
            let view_p = v.inv_proj * vec4(ndc_of(in.pos.xy), depth, 1.0);
            let prev = v.prev_view_proj * (v.inv_view * view_p);
            let uv = vec2(prev.x / prev.w * 0.5 + 0.5, 0.5 - prev.y / prev.w * 0.5);
            if prev.w > 0.0 && all(uv >= vec2(0.0)) && all(uv <= vec2(1.0)) {
                let size = vec2<i32>(textureDimensions(current));
                var lo = now;
                var hi = now;
                for (var y = -1; y <= 1; y++) {
                    for (var x = -1; x <= 1; x++) {
                        let c = textureLoad(current, clamp(px + vec2(x, y), vec2(0), size - 1), 0).rgb;
                        lo = min(lo, c);
                        hi = max(hi, c);
                    }
                }
                let past = clamp(textureSampleLevel(history, linear_sampler, uv, 0.0).rgb, lo, hi);
                result = mix(past, now, weight);
            }
        }
    }
    return Resolved(vec4(result, frames), vec4(result, 1.0));
}
