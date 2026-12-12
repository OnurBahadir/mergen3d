// Shades the G-buffer into display-referred linear color (shading.wgsl).
//
// Realistic: GGX specular and Lambert diffuse from a camera-relative key
// light with soft shadows, plus a procedural studio environment (sky above,
// warm floor bounce below, soft fill from the viewer) for ambient light and
// reflections, attenuated by ambient occlusion; then AgX tone mapping.
// Classic: Phong shading. Stylized: banded toon shading. All three can draw
// contour lines from depth and object-id edges.

@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var albedo_tex: texture_2d<f32>;
@group(0) @binding(3) var normal_tex: texture_2d<f32>;
@group(0) @binding(4) var id_tex: texture_2d<u32>;
@group(0) @binding(5) var ao_tex: texture_2d<f32>;
@group(0) @binding(6) var shadow_map: texture_depth_2d;
@group(0) @binding(7) var shadow_sampler: sampler_comparison;
// One bit per sphere: selected now, and as shown in the last frame.
@group(0) @binding(8) var<storage, read> selection: array<u32>;
@group(0) @binding(9) var<storage, read> shown_selection: array<u32>;
// The path traced image (premultiplied), used while v.flags.w is 1.
@group(0) @binding(10) var traced_tex: texture_2d<f32>;

const BOND_ID: u32 = 0x80000000u;
const MESH_ID: u32 = 0x40000000u;

const SHADOW_TAPS: u32 = 8u;
// Shadow penumbra width in Å (at least 1.5 shadow map texels).
const PENUMBRA: f32 = 0.12;

fn texture_size() -> vec2<i32> {
    return vec2<i32>(textureDimensions(depth_tex));
}

// Å covered by one pixel at view distance `distance`.
fn pixel_footprint(distance: f32) -> f32 {
    var f = 2.0 * v.viewport.w / abs(v.proj[1][1]);
    if !is_orthographic() {
        f *= distance;
    }
    return f;
}

// ------------------------------------------------------------ shadows ---

fn shadow(px: vec2<i32>, p: vec3<f32>, n: vec3<f32>) -> f32 {
    if v.shading.z <= 0.0 {
        return 1.0;
    }
    let l = v.light_dir.xyz;
    let n_dot_l = dot(n, l);
    if n_dot_l <= 0.0 {
        return 1.0 - v.shading.z;
    }
    let texel = v.light_dir.w;
    // Normal offset against self-shadowing, larger at grazing light.
    let offset = n * texel * (1.0 + 2.0 * (1.0 - n_dot_l));
    let world = v.inv_view * vec4(p + offset, 1.0);
    let clip = v.light_view_proj * world;
    let uv = vec2(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
    if any(uv < vec2(0.0)) || any(uv > vec2(1.0)) {
        return 1.0;
    }
    let size = vec2<f32>(textureDimensions(shadow_map));
    let radius = max(1.5, PENUMBRA / texel) / size;
    let rotation = 2.0 * PI * fract(gradient_noise(vec2<f32>(px)) + 0.381966 * noise_frame());
    var lit = 0.0;
    for (var i = 0u; i < SHADOW_TAPS; i++) {
        // Vogel disk.
        let r = sqrt((f32(i) + 0.5) / f32(SHADOW_TAPS));
        let theta = f32(i) * 2.3999632 + rotation;
        let tap = uv + vec2(cos(theta), sin(theta)) * r * radius;
        lit += textureSampleCompareLevel(shadow_map, shadow_sampler, tap, clip.z);
    }
    return mix(1.0, lit / f32(SHADOW_TAPS), v.shading.z);
}

// ------------------------------------------------------------ helpers ---

// Ambient occlusion blurred over the 4×4 noise pattern, within one surface.
fn blurred_ao(px: vec2<i32>, distance: f32) -> f32 {
    let size = texture_size();
    let tolerance = 0.25 * v.extra.z + 0.01 * distance;
    var sum = 0.0;
    var weight = 0.0;
    for (var y = -1; y <= 2; y++) {
        for (var x = -1; x <= 2; x++) {
            let q = clamp(px + vec2(x, y), vec2(0), size - 1);
            let depth = textureLoad(depth_tex, q, 0);
            if depth <= 0.0 || abs(linear_depth(depth) - distance) > tolerance {
                continue;
            }
            sum += textureLoad(ao_tex, q, 0).r;
            weight += 1.0;
        }
    }
    return select(1.0, sum / weight, weight > 0.0);
}

// Contour strength: 1 on silhouettes against farther objects or the
// background, 0.6 where different objects meet, faded out once atoms are
// only a few pixels wide.
fn outline(px: vec2<i32>, distance: f32) -> f32 {
    let footprint = pixel_footprint(distance);
    let fade = 1.0 - smoothstep(0.08, 0.3, footprint);
    if fade <= 0.0 {
        return 0.0;
    }
    let size = texture_size();
    let own = textureLoad(id_tex, px, 0).x;
    let gap_limit = 0.3 + 2.0 * footprint;
    // One pixel on screen; as many as the image is scaled up (flags.y).
    let step = i32(max(round(v.flags.y), 1.0));
    let offsets = array(vec2(step, 0), vec2(-step, 0), vec2(0, step), vec2(0, -step));
    var edge = 0.0;
    for (var i = 0; i < 4; i++) {
        let q = clamp(px + offsets[i], vec2(0), size - 1);
        if textureLoad(id_tex, q, 0).x == own {
            continue;
        }
        let depth = textureLoad(depth_tex, q, 0);
        if depth <= 0.0 {
            edge = 1.0;
            continue;
        }
        let gap = linear_depth(depth) - distance;
        if gap > gap_limit {
            edge = 1.0;
        } else if gap > -gap_limit {
            edge = max(edge, 0.6);
        }
    }
    return edge * fade;
}

// ------------------------------------------------- selection and hover ---

const MARK_NONE: u32 = 0u;
const MARK_SELECTED: u32 = 1u;
const MARK_SELECTION_RING: u32 = 2u;
const MARK_HOVERED: u32 = 3u;
const MARK_HOVER_RING: u32 = 4u;

// Whether the sphere with this id is selected now, or was in the last frame.
fn is_selected(id: u32, before: bool) -> bool {
    let any = (v.pick.z & select(1u, 2u, before)) != 0u;
    if !any || id == 0u || (id & (BOND_ID | MESH_ID)) != 0u {
        return false;
    }
    let i = id - 1u;
    var word: u32;
    if before {
        word = shown_selection[i >> 5u];
    } else {
        word = selection[i >> 5u];
    }
    return (word & (1u << (i & 31u))) != 0u;
}

// How a pixel is marked: selected atoms are tinted and get a ring in the
// selection color just outside their visible outline; the object under the
// cursor gets a paler ring. Rings come from the id buffer, so they follow
// exactly what is visible.
fn mark(px: vec2<i32>, before: bool) -> u32 {
    let hovered = select(v.pick.x, v.pick.y, before);
    let any = (v.pick.z & select(1u, 2u, before)) != 0u;
    if !any && hovered == 0u {
        return MARK_NONE;
    }
    let own = textureLoad(id_tex, px, 0).x;
    if is_selected(own, before) {
        return MARK_SELECTED;
    }
    let size = texture_size();
    let reach = max(i32(round(v.highlight.w)), 1);
    var near_hovered = false;
    for (var y = -reach; y <= reach; y++) {
        for (var x = -reach; x <= reach; x++) {
            if x * x + y * y > reach * reach {
                continue;
            }
            let id = textureLoad(id_tex, clamp(px + vec2(x, y), vec2(0), size - 1), 0).x;
            if is_selected(id, before) {
                return MARK_SELECTION_RING;
            }
            near_hovered = near_hovered || (hovered != 0u && id == hovered);
        }
    }
    if hovered != 0u && own == hovered {
        return MARK_HOVERED;
    }
    return select(MARK_NONE, MARK_HOVER_RING, near_hovered);
}

fn apply_mark(kind: u32, color: vec3<f32>) -> vec3<f32> {
    let accent = v.highlight.rgb;
    switch kind {
        case MARK_SELECTED: {
            return mix(color, accent, 0.2);
        }
        case MARK_SELECTION_RING: {
            return accent;
        }
        case MARK_HOVERED: {
            return color + 0.06;
        }
        case MARK_HOVER_RING: {
            return mix(color, mix(accent, vec3(1.0), 0.6), 0.85);
        }
        default: {
            return color;
        }
    }
}

@fragment
fn fs_lighting(in: ScreenIn) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let now = mark(px, false);
    // Where the marks changed, the temporal pass starts the pixel's average
    // anew (alpha 0) instead of fading the old mark out over many frames.
    var restart = false;
    if (v.pick.z & 4u) != 0u {
        restart = mark(px, true) != now;
    }
    return vec4(apply_mark(now, shade(in)), select(1.0, 0.0, restart));
}

fn shade(in: ScreenIn) -> vec3<f32> {
    let px = vec2<i32>(in.pos.xy);
    let depth = textureLoad(depth_tex, px, 0);
    if v.flags.w > 0.5 {
        // Lines and slices stay flat; the rest is the traced image over
        // the background.
        if depth > 0.0 {
            let albedo = textureLoad(albedo_tex, px, 0);
            if albedo.a < 0.5 {
                return albedo.rgb;
            }
        }
        let traced = textureLoad(traced_tex, px, 0);
        return traced.rgb + (1.0 - traced.a) * v.background.rgb;
    }
    if depth <= 0.0 {
        return v.background.rgb;
    }
    if v.style.z > 0.5 && textureLoad(id_tex, px, 0).x != 0u {
        return v.background.rgb;
    }
    let albedo = textureLoad(albedo_tex, px, 0);
    if albedo.a < 0.5 {
        return albedo.rgb;
    }
    let normal = textureLoad(normal_tex, px, 0);
    let n = normalize(normal.xyz);
    let p = view_position(in.pos.xy, depth);
    let distance = linear_depth(depth);
    let view_vec = to_eye(p);
    var ao = 1.0;
    if v.shading.y > 0.0 {
        ao = mix(1.0, blurred_ao(px, distance), v.shading.y);
    }
    let lit = shadow(px, p, n);

    var color = shade_surface(albedo.rgb, n, view_vec, normal.w, ao, lit);
    if v.shading.w > 0.0 {
        // Black lines, or in pastel a darker shade of the surface's color.
        color *= 1.0 - v.shading.w * outline(px, distance) * (1.0 - v.style.y);
    }
    return color;
}
