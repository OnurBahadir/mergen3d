// Triangle meshes: polyhedron faces and lattice planes. Opaque triangles go
// into the G-buffer and the shadow map like atoms; translucent ones are
// forward shaded into weighted blended order-independent transparency
// (McGuire & Bavoil 2013), which oit.wgsl composites over the lit image
// before the temporal pass. Chosen edges of each triangle are drawn as
// lines of `line width` pixels, measured with barycentric derivatives, so
// polygon outlines need no extra geometry.

// Twelve words per triangle: a.xyz, color, b.xyz, edges, c.xyz, object.
@group(0) @binding(7) var<storage, read> triangles: array<u32>;

const TRIANGLE_WORDS: u32 = 12u;
const MESH_ID: u32 = 0x40000000u;
const NOT_PICKABLE: u32 = 0xffffffffu;
const MESH_ROUGHNESS: f32 = 0.5;
// Lowest opacity of edge lines on translucent faces.
const EDGE_OPACITY: f32 = 0.85;

struct MeshOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) view_pos: vec3<f32>,
    @location(1) bary: vec3<f32>,
    @location(2) @interpolate(flat) normal: vec3<f32>,
    @location(3) @interpolate(flat) color: u32,
    @location(4) @interpolate(flat) edges: u32,
    @location(5) @interpolate(flat) object: u32,
}

fn triangle_point(base: u32) -> vec3<f32> {
    let world = vec3(
        bitcast<f32>(triangles[base]),
        bitcast<f32>(triangles[base + 1u]),
        bitcast<f32>(triangles[base + 2u]),
    );
    return (v.view * vec4(world, 1.0)).xyz;
}

@vertex
fn vs_mesh(@builtin(vertex_index) vertex: u32) -> MeshOut {
    let base = (vertex / 3u) * TRIANGLE_WORDS;
    let corner = vertex % 3u;
    let a = triangle_point(base);
    let b = triangle_point(base + 4u);
    let c = triangle_point(base + 8u);
    let p = select(select(c, b, corner == 1u), a, corner == 0u);
    let n = cross(b - a, c - a);
    var out: MeshOut;
    out.pos = v.proj * vec4(p, 1.0);
    out.view_pos = p;
    out.bary = vec3(f32(corner == 0u), f32(corner == 1u), f32(corner == 2u));
    out.normal = select(vec3(0.0, 0.0, 1.0), normalize(n), dot(n, n) > 0.0);
    out.color = triangles[base + 3u];
    out.edges = triangles[base + 7u];
    out.object = triangles[base + 11u];
    return out;
}

// Pixels to the nearest drawn edge (bit 0: a–b, bit 1: b–c, bit 2: c–a), or
// a large value. Each barycentric coordinate is zero on the opposite edge.
fn edge_distance(bary: vec3<f32>, edges: u32) -> f32 {
    let px = bary / max(fwidth(bary), vec3(1e-6));
    var d = 1e9;
    if (edges & 1u) != 0u {
        d = min(d, px.z);
    }
    if (edges & 2u) != 0u {
        d = min(d, px.x);
    }
    if (edges & 4u) != 0u {
        d = min(d, px.y);
    }
    return d;
}

fn edge_color(edges: u32) -> vec3<f32> {
    return srgb_to_linear(unpack4x8unorm(edges).yzw);
}

// The face normal turned toward the eye: faces are seen from both sides.
fn facing(n: vec3<f32>, view_vec: vec3<f32>) -> vec3<f32> {
    return select(n, -n, dot(n, view_vec) < 0.0);
}

@fragment
fn fs_mesh(in: MeshOut) -> Flat {
    let edge = edge_distance(in.bary, in.edges) < 0.5 * v.extra.y;
    let id = select(MESH_ID | in.object, 0u, in.object == NOT_PICKABLE);
    if edge {
        // Unlit like lines (albedo alpha 0, normal w 0).
        return Flat(vec4(edge_color(in.edges), 0.0), vec4(0.0, 0.0, 1.0, 0.0), id);
    }
    let n = facing(in.normal, to_eye(in.view_pos));
    return Flat(vec4(unpack_color(in.color), 1.0), vec4(n, MESH_ROUGHNESS), id);
}

// Shadow map: depth only.
@fragment
fn fs_mesh_depth(in: MeshOut) {
}

struct Accumulated {
    // Premultiplied color and opacity, times the weight; summed.
    @location(0) accum: vec4<f32>,
    // Opacity; the target keeps the product of (1 − opacity).
    @location(1) reveal: f32,
}

@fragment
fn fs_mesh_translucent(in: MeshOut) -> Accumulated {
    let edge = edge_distance(in.bary, in.edges) < 0.5 * v.extra.y;
    var alpha = unpack4x8unorm(in.color).a;
    var color: vec3<f32>;
    if edge {
        color = edge_color(in.edges);
        alpha = max(alpha, EDGE_OPACITY);
    } else {
        let view_vec = to_eye(in.view_pos);
        let n = facing(in.normal, view_vec);
        color = shade_surface(unpack_color(in.color), n, view_vec, MESH_ROUGHNESS, 1.0, 1.0);
    }
    // Nearer surfaces weigh more (McGuire & Bavoil, eq. 9; distances in Å).
    let d = abs(in.view_pos.z);
    let weight = alpha * clamp(10.0 / (1e-5 + pow(d / 5.0, 2.0) + pow(d / 200.0, 6.0)), 1e-2, 3e3);
    return Accumulated(vec4(color * alpha, alpha) * weight, alpha);
}
