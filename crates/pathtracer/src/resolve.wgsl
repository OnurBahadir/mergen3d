// From summed samples to an image: the mean of each pixel, divided by the
// color of its first surface so that only lighting is left; then, if
// asked, an edge-stopping à-trous filter (five passes, the taps twice as
// far apart each time) guided by normals, depth, coverage and the noise
// each pixel still has; at last the surface colors multiplied back in and
// the tone curve of the raster view. Rust mirrors `Resolve` in `tracer.rs`.

struct Resolve {
    // x, y: image size; z: tap spacing; w: 1 to write linear light.
    size: vec4<u32>,
    // x: 1 / samples; y: exposure; z: how much luminance may differ, in
    // standard deviations; w: how much depth may differ, as a share.
    values: vec4<f32>,
    // x: 1 / samples of the rows above y, which a pass under way reached.
    extra: vec4<f32>,
}

@group(0) @binding(0) var<uniform> r: Resolve;
@group(0) @binding(1) var<storage, read> accum: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> guide_albedo: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read> guide_normal: array<vec4<f32>>;
// rgb: lighting without surface color; a: its variance.
@group(0) @binding(4) var lighting_in: texture_2d<f32>;
@group(0) @binding(5) var lighting_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(6) var image: texture_storage_2d<rgba16float, write>;

const ALBEDO_FLOOR: f32 = 0.01;

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

struct Guide {
    normal: vec3<f32>,
    depth: f32,
    alpha: f32,
    albedo: vec3<f32>,
}

// 1 / samples in row `y`.
fn inv_count(y: u32) -> f32 {
    return select(r.values.x, r.extra.x, f32(y) < r.extra.y);
}

fn guide(at: vec2<i32>) -> Guide {
    let i = u32(at.y) * r.size.x + u32(at.x);
    let inv = inv_count(u32(at.y));
    let a = accum[i];
    let n = guide_normal[i];
    let hits = a.a;
    var normal = vec3(0.0);
    if dot(n.xyz, n.xyz) > 1e-12 {
        normal = normalize(n.xyz);
    }
    let depth = select(0.0, n.w / hits, hits > 0.0);
    return Guide(normal, depth, hits * inv, guide_albedo[i].rgb * inv);
}

fn divisor(albedo: vec3<f32>) -> vec3<f32> {
    return max(albedo, vec3(ALBEDO_FLOOR));
}

@compute @workgroup_size(8, 8)
fn prepare(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= r.size.x || id.y >= r.size.y {
        return;
    }
    let i = id.y * r.size.x + id.x;
    let inv = inv_count(id.y);
    let mean = accum[i].rgb * inv;
    let albedo = guide_albedo[i].rgb * inv;
    let lum = luminance(mean);
    // Variance of the mean, of lighting alone.
    let spread = max(guide_albedo[i].a * inv - lum * lum, 0.0) * inv;
    let scale = max(luminance(albedo), ALBEDO_FLOOR);
    textureStore(lighting_out, id.xy, vec4(mean / divisor(albedo), spread / (scale * scale)));
}

// One à-trous pass.
@compute @workgroup_size(8, 8)
fn atrous(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= r.size.x || id.y >= r.size.y {
        return;
    }
    let size = vec2<i32>(r.size.xy);
    let at = vec2<i32>(id.xy);
    let step = i32(r.size.z);
    let center = textureLoad(lighting_in, at, 0);
    let g = guide(at);
    // The noise left here, smoothed over the nearest pixels.
    var spread = 0.0;
    var spread_weight = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let q = clamp(at + vec2(dx, dy), vec2(0), size - 1);
            let w = select(0.5, 1.0, dx == 0 && dy == 0) * select(0.5, 1.0, dx == 0 || dy == 0);
            spread += w * textureLoad(lighting_in, q, 0).a;
            spread_weight += w;
        }
    }
    let sigma_l = r.values.z * sqrt(max(spread / spread_weight, 0.0)) + 1e-4;
    let lum = luminance(center.rgb);
    let kernel = array<f32, 3>(0.375, 0.25, 0.0625);
    var sum = vec4(0.0);
    var weights = 0.0;
    for (var dy = -2; dy <= 2; dy++) {
        for (var dx = -2; dx <= 2; dx++) {
            let q = at + vec2(dx, dy) * step;
            if any(q < vec2(0)) || any(q >= size) {
                continue;
            }
            let s = textureLoad(lighting_in, q, 0);
            let h = kernel[abs(dx)] * kernel[abs(dy)];
            var w = h;
            if dx != 0 || dy != 0 {
                let gq = guide(q);
                let both_empty = dot(g.normal, g.normal) < 0.5 && dot(gq.normal, gq.normal) < 0.5;
                let w_n = select(pow(max(dot(g.normal, gq.normal), 0.0), 32.0), 1.0, both_empty);
                let reach = r.values.w * max(g.depth, 1e-3) * length(vec2<f32>(vec2(dx, dy) * step));
                let w_z = exp(-abs(g.depth - gq.depth) / (reach + 1e-4));
                let w_a = exp(-8.0 * abs(g.alpha - gq.alpha));
                let w_l = exp(-abs(lum - luminance(s.rgb)) / sigma_l);
                w = h * w_n * w_z * w_a * w_l;
            }
            sum += vec4(w * s.rgb, w * w * s.a);
            weights += w;
        }
    }
    let rgb = sum.rgb / weights;
    let variance = sum.a / (weights * weights);
    textureStore(lighting_out, id.xy, vec4(rgb, variance));
}

fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2
        + 0.1191 * x - 0.00232;
}

// The raster view's tone curve (shading.wgsl): display-referred light.
fn agx(color: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        0.842479062253094, 0.0423282422610123, 0.0423756549057051,
        0.0784335999999992, 0.878468636469772, 0.0784336,
        0.0792237451477643, 0.0791661274605434, 0.879142973793104,
    );
    let outset = mat3x3<f32>(
        1.19687900512017, -0.0528968517574562, -0.0529716355144438,
        -0.0980208811401368, 1.15190312990417, -0.0980434501171241,
        -0.0990297440797205, -0.0989611768448433, 1.15107367264116,
    );
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    var x = inset * max(color, vec3(1e-10));
    x = clamp(log2(x), vec3(min_ev), vec3(max_ev));
    x = (x - min_ev) / (max_ev - min_ev);
    x = agx_contrast(x);
    let luma = dot(x, vec3(0.2126, 0.7152, 0.0722));
    x = pow(max(x, vec3(0.0)), vec3(1.35));
    x = luma + 1.4 * (x - luma);
    x = outset * x;
    return pow(clamp(x, vec3(0.0), vec3(1.0)), vec3(2.2));
}

// Surface colors back in; tone mapped, or linear for OpenEXR files.
// Both premultiplied by coverage.
@compute @workgroup_size(8, 8)
fn finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= r.size.x || id.y >= r.size.y {
        return;
    }
    let g = guide(vec2<i32>(id.xy));
    let light = max(textureLoad(lighting_in, vec2<i32>(id.xy), 0).rgb, vec3(0.0)) * divisor(g.albedo);
    let alpha = clamp(g.alpha, 0.0, 1.0);
    var out = vec4(0.0);
    if r.size.w == 1u {
        out = vec4(r.values.y * light, alpha);
    } else if alpha > 0.0 {
        out = vec4(agx(r.values.y * light / alpha) * alpha, alpha);
    }
    textureStore(image, id.xy, out);
}
