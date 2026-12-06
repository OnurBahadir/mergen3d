// Slices through volumetric data: a convex polygon colored by values
// sampled on a rectangle over it (an r32float texture, interpolated here
// between its four nearest samples), through a color map over a linear or
// logarithmic range, with contour lines evenly spaced in that scale drawn
// over it. Slices are unlit, so their colors read like the map's; opaque
// ones go into the G-buffer, translucent ones are blended like translucent
// meshes (mesh.wgsl). Bindings 4 and 5 of group 1 keep clear of the
// isosurfaces' (surface.wgsl) in this module.

struct SliceDraw {
    // Polygon corners, Å; w of the first: how many.
    corners: array<vec4<f32>, 8>,
    // xyz: the corner of the sample rectangle; w: opacity.
    origin: vec4<f32>,
    // xyz: a side of the rectangle over its length squared, so that a dot
    // product runs from 0 to 1 across it; w: samples along that side.
    u_axis: vec4<f32>,
    v_axis: vec4<f32>,
    // x, y: the range's ends in the scale; z: 1 for a logarithmic scale;
    // w: number of contour lines.
    scale: vec4<f32>,
    // Linear color and opacity of the contour lines.
    contour: vec4<f32>,
    // 256 sRGB colors (RGBA8, red in the lowest byte), four to an element.
    colors: array<vec4<u32>, 64>,
}

@group(1) @binding(4) var<uniform> slice: SliceDraw;
@group(1) @binding(5) var slice_values: texture_2d<f32>;

struct SliceOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) view_pos: vec3<f32>,
}

// A fan of triangles from the first corner.
@vertex
fn vs_slice(@builtin(vertex_index) index: u32) -> SliceOut {
    let corner = index % 3u;
    let k = select(index / 3u + corner, 0u, corner == 0u);
    let world = slice.corners[k].xyz;
    let view_pos = (v.view * vec4(world, 1.0)).xyz;
    var out: SliceOut;
    out.pos = v.proj * vec4(view_pos, 1.0);
    out.world = world;
    out.view_pos = view_pos;
    return out;
}

// The sampled values at `uv` (0 to 1 across the rectangle), bilinearly.
fn slice_value(uv: vec2<f32>) -> f32 {
    let size = vec2(slice.u_axis.w, slice.v_axis.w);
    let g = clamp(uv, vec2(0.0), vec2(1.0)) * (size - 1.0);
    let base = clamp(vec2<i32>(floor(g)), vec2(0), vec2<i32>(size) - 2);
    let t = g - vec2<f32>(base);
    let a = textureLoad(slice_values, base, 0).r;
    let b = textureLoad(slice_values, base + vec2(1, 0), 0).r;
    let c = textureLoad(slice_values, base + vec2(0, 1), 0).r;
    let d = textureLoad(slice_values, base + vec2(1, 1), 0).r;
    return mix(mix(a, b, t.x), mix(c, d, t.x), t.y);
}

// Where a value lies in the scale: 0 at the range's low end, 1 at its high.
fn slice_position(value: f32) -> f32 {
    var s = value;
    if slice.scale.z > 0.5 {
        s = log(max(value, 1e-30));
    }
    return (s - slice.scale.x) / (slice.scale.y - slice.scale.x);
}

fn slice_map_color(i: u32) -> vec3<f32> {
    return unpack_color(slice.colors[i / 4u][i % 4u]);
}

fn slice_color(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.0) * 255.0;
    let i = min(u32(floor(x)), 254u);
    return mix(slice_map_color(i), slice_map_color(i + 1u), x - f32(i));
}

// The slice's linear color at a point, and how much of a contour line
// covers the pixel there: lines are measured in pixels from how fast the
// scale changes across the screen, so they keep their width at any zoom.
fn slice_shade(world: vec3<f32>) -> vec4<f32> {
    let d = world - slice.origin.xyz;
    let uv = vec2(dot(d, slice.u_axis.xyz), dot(d, slice.v_axis.xyz));
    let t = slice_position(slice_value(uv));
    let count = slice.scale.w;
    let c = t * (count + 1.0);
    let per_pixel = fwidth(c);
    var color = slice_color(t);
    var coverage = 0.0;
    let nearest = round(c);
    if count > 0.0 && nearest >= 1.0 && nearest <= count {
        let pixels = abs(c - nearest) / max(per_pixel, 1e-6);
        let half_width = max(0.4 * v.extra.y, 0.5);
        coverage = clamp(half_width + 0.5 - pixels, 0.0, 1.0) * slice.contour.a;
        color = mix(color, slice.contour.rgb, coverage);
    }
    return vec4(color, coverage);
}

@fragment
fn fs_slice(in: SliceOut) -> Flat {
    // Unlit like lines (albedo alpha 0, normal w 0).
    return Flat(vec4(slice_shade(in.world).rgb, 0.0), vec4(0.0, 0.0, 1.0, 0.0), 0u);
}

@fragment
fn fs_slice_translucent(in: SliceOut) -> Accumulated {
    let shaded = slice_shade(in.world);
    let alpha = max(slice.origin.w, shaded.a);
    let d = abs(in.view_pos.z);
    let weight = alpha * clamp(10.0 / (1e-5 + pow(d / 5.0, 2.0) + pow(d / 200.0, 6.0)), 1e-2, 3e3);
    return Accumulated(vec4(shaded.rgb * alpha, alpha) * weight, alpha);
}
