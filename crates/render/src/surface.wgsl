// Isosurfaces, from the vertices isosurface.wgsl writes: smooth normals,
// per-vertex colors, and a box of the grid's fractional coordinates beyond
// which nothing is drawn, so a surface is cut cleanly at the boundary the
// atoms are drawn to. Opaque surfaces join the G-buffer and the shadow map;
// translucent ones are blended like translucent meshes (mesh.wgsl).

struct SurfaceVertex {
    pos: vec3<f32>,
    color: u32,
    normal: vec3<f32>,
    value: f32,
}

struct SurfaceDraw {
    // World (Å) to the grid box's fractional coordinates.
    to_frac: mat4x4<f32>,
    // Drawn part of the box; w of `clip_lo`: 1 to cut.
    clip_lo: vec4<f32>,
    clip_hi: vec4<f32>,
}

@group(1) @binding(0) var<storage, read> surface_vertices: array<SurfaceVertex>;
@group(1) @binding(1) var<uniform> surface: SurfaceDraw;

const SURFACE_ROUGHNESS: f32 = 0.35;

struct SurfaceOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) view_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Linear color and opacity.
    @location(2) color: vec4<f32>,
    @location(3) frac: vec3<f32>,
}

@vertex
fn vs_surface(@builtin(vertex_index) index: u32) -> SurfaceOut {
    let vertex = surface_vertices[index];
    let view_pos = (v.view * vec4(vertex.pos, 1.0)).xyz;
    var out: SurfaceOut;
    out.pos = v.proj * vec4(view_pos, 1.0);
    out.view_pos = view_pos;
    out.normal = (v.view * vec4(vertex.normal, 0.0)).xyz;
    let color = unpack4x8unorm(vertex.color);
    out.color = vec4(srgb_to_linear(color.rgb), color.a);
    out.frac = (surface.to_frac * vec4(vertex.pos, 1.0)).xyz;
    return out;
}

fn cut_away(frac: vec3<f32>) -> bool {
    return surface.clip_lo.w > 0.5
        && (any(frac < surface.clip_lo.xyz) || any(frac > surface.clip_hi.xyz));
}

// The normal of the side in view: the outside of a surface faces out of
// the screen, its inside shows where the surface is cut open.
fn seen_normal(n: vec3<f32>, front: bool) -> vec3<f32> {
    let unit = normalize(n);
    return select(-unit, unit, front);
}

@fragment
fn fs_surface(in: SurfaceOut, @builtin(front_facing) front: bool) -> Flat {
    if cut_away(in.frac) {
        discard;
    }
    let n = seen_normal(in.normal, front);
    return Flat(vec4(in.color.rgb, 1.0), vec4(n, SURFACE_ROUGHNESS), 0u);
}

@fragment
fn fs_surface_depth(in: SurfaceOut) {
    if cut_away(in.frac) {
        discard;
    }
}

@fragment
fn fs_surface_translucent(in: SurfaceOut, @builtin(front_facing) front: bool) -> Accumulated {
    if cut_away(in.frac) {
        discard;
    }
    let view_vec = to_eye(in.view_pos);
    let n = seen_normal(in.normal, front);
    let color = shade_surface(in.color.rgb, n, view_vec, SURFACE_ROUGHNESS, 1.0, 1.0);
    let alpha = in.color.a;
    let d = abs(in.view_pos.z);
    let weight = alpha * clamp(10.0 / (1e-5 + pow(d / 5.0, 2.0) + pow(d / 200.0, 6.0)), 1e-2, 3e3);
    return Accumulated(vec4(color * alpha, alpha) * weight, alpha);
}
