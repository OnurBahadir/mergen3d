// Text labels on atoms, drawn after the temporal resolve straight into the
// final color so they never smear or shimmer. Each glyph is one quad pulled
// from storage buffers by vertex index; its anchor is the front of its atom,
// so atoms in front hide the label but its own atom does not. Labels at
// points (measured values) are drawn over everything, in the accent color.
// The glyphs are signed distance fields (text.rs): the edge and a halo in
// the background color come out of one texture lookup at any size.

struct LabelView {
    view: mat4x4<f32>,
    // Without the anti-aliasing jitter.
    proj: mat4x4<f32>,
    // x, y: size in pixels; z, w: 1 / size.
    viewport: vec4<f32>,
    // x: 1 for orthographic; y: atom radius scale; z: radius for every atom
    // (0 = each atom's own); w: 1 if atoms are drawn.
    geometry: vec4<f32>,
    // x: font height in pixels; y: halo width in pixels; z: screen pixels
    // per unit of stored distance; w: near plane distance.
    style: vec4<f32>,
    // Linear, premultiplied by nothing; a: opacity.
    text: vec4<f32>,
    halo: vec4<f32>,
    // Text of labels at points.
    accent: vec4<f32>,
}

struct Glyph {
    // Left, bottom, right, top in font heights from the pen position.
    plane: vec4<f32>,
    // Left, top, right, bottom in the atlas.
    uv: vec4<f32>,
}

@group(0) @binding(0) var<uniform> lv: LabelView;
// Six words per sphere, as in geometry.wgsl.
@group(0) @binding(1) var<storage, read> spheres: array<u32>;
@group(0) @binding(2) var<storage, read> glyphs: array<Glyph>;
// Per glyph: sphere index (or POINT | point index), glyph index, pen
// offset x and y (f32 bits).
@group(0) @binding(3) var<storage, read> labels: array<vec4<u32>>;
@group(0) @binding(4) var atlas: texture_2d<f32>;
@group(0) @binding(5) var atlas_sampler: sampler;
// World positions of labels at points (w unused).
@group(0) @binding(6) var<storage, read> points: array<vec4<f32>>;

// Extra stroke weight, in font heights: thin strokes read poorly over atoms.
const BOLD: f32 = 0.035;
const SPHERE_WORDS: u32 = 6u;
const FLAG_HIDDEN: u32 = 0x40000000u;
const FLAG_ELLIPSOID: u32 = 0x20000000u;
const FLAG_FIXED_RADIUS: u32 = 0x10000000u;
const CULLED: vec4<f32> = vec4(2.0, 2.0, 2.0, 1.0);
const POINT: u32 = 0x80000000u;

struct LabelOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // 1 for labels at points.
    @location(1) @interpolate(flat) at_point: u32,
}

@vertex
fn vs_label(@builtin(vertex_index) vertex: u32) -> LabelOut {
    let label = labels[vertex / 6u];
    var out: LabelOut;
    out.pos = CULLED;
    out.uv = vec2(0.0);
    let at_point = (label.x & POINT) != 0u;
    out.at_point = select(0u, 1u, at_point);
    var center: vec3<f32>;
    var radius = 0.0;
    if at_point {
        center = points[label.x & ~POINT].xyz;
    } else {
        let base = label.x * SPHERE_WORDS;
        if (spheres[base + 5u] & FLAG_HIDDEN) != 0u {
            return out;
        }
        center = vec3(
            bitcast<f32>(spheres[base]),
            bitcast<f32>(spheres[base + 1u]),
            bitcast<f32>(spheres[base + 2u]),
        );
        radius = bitcast<f32>(spheres[base + 3u]) * lv.geometry.y;
        if lv.geometry.z > 0.0 {
            radius = lv.geometry.z;
        }
        if (spheres[base + 5u] & (FLAG_ELLIPSOID | FLAG_FIXED_RADIUS)) != 0u {
            radius = bitcast<f32>(spheres[base + 3u]);
        }
        radius *= lv.geometry.w;
    }
    let orthographic = lv.geometry.x > 0.5;
    let c = (lv.view * vec4(center, 1.0)).xyz;
    var toward_eye = vec3(0.0, 0.0, 1.0);
    if !orthographic {
        toward_eye = normalize(-c);
    }
    // Just in front of the atom's nearest point.
    let front = c + toward_eye * (1.02 * radius + 0.02);
    if !orthographic && front.z > -lv.style.w {
        return out;
    }
    let clip = lv.proj * vec4(front, 1.0);
    // The anchor snaps to whole pixels so text keeps its shape as it moves.
    let half = 0.5 * lv.viewport.xy;
    let anchor = round(clip.xy / clip.w * half + half) - half;

    let glyph = glyphs[label.y];
    let i = vertex % 6u;
    let corner = vec2(
        select(0.0, 1.0, i == 1u || i == 4u || i == 5u),
        select(0.0, 1.0, i == 2u || i == 3u || i == 5u),
    );
    let pen = vec2(bitcast<f32>(label.z), bitcast<f32>(label.w));
    let local = mix(glyph.plane.xy, glyph.plane.zw, corner) + pen;
    let px = anchor + local * lv.style.x;
    // Labels at points sit on the near plane: nothing hides them.
    let depth = select(clip.z, clip.w, at_point);
    out.pos = vec4(px / half * clip.w, depth, clip.w);
    out.uv = vec2(mix(glyph.uv.x, glyph.uv.z, corner.x), mix(glyph.uv.w, glyph.uv.y, corner.y));
    return out;
}

@fragment
fn fs_label(in: LabelOut) -> @location(0) vec4<f32> {
    let stored = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0).r;
    // Distance to the outline in screen pixels, positive inside.
    let d = (stored - 0.5) * lv.style.z + BOLD * lv.style.x;
    let ink = select(lv.text, lv.accent, in.at_point != 0u);
    let text = clamp(d + 0.5, 0.0, 1.0) * ink.a;
    let halo = clamp(d + 0.5 + lv.style.y, 0.0, 1.0) * lv.halo.a;
    // Text over halo, premultiplied.
    let alpha = text + halo * (1.0 - text);
    let color = ink.rgb * text + lv.halo.rgb * halo * (1.0 - text);
    if alpha <= 0.0 {
        discard;
    }
    return vec4(color, alpha);
}
