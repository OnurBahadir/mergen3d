// Marching cubes on the GPU: one invocation per cell. A cell crossed by
// the level reserves room for its triangles with an atomic counter and
// writes their vertices, with normals from the field's gradient and colors
// either flat or from a second grid through a color map. The case table is
// built by mergen3d-geometry (whose CPU version is the reference): 257
// offsets, then three edge indices per triangle.

struct Params {
    // Grid index space to world (Å).
    to_world: mat4x4<f32>,
    // Gradient in index space to a world normal.
    normal_matrix: mat4x4<f32>,
    // Grid points per axis; w: 1 if periodic.
    dims: vec4<i32>,
    // Lowest corner of the first cell; w unused.
    first: vec4<i32>,
    // Cells per axis; w: room in the vertex buffer.
    count: vec4<u32>,
    // x: level, y: sign the values are multiplied by, z: value at the
    // start of the color map, w: color map entries per unit value.
    level: vec4<f32>,
    // x: flat sRGB color and opacity, y: 1 to color from the second grid,
    // z: 1 if that grid is periodic.
    color: vec4<u32>,
    // Second grid's points per axis.
    color_dims: vec4<i32>,
    // 256 sRGB colors (alpha: opacity), four per element.
    map: array<vec4<u32>, 64>,
}

struct SurfaceVertex {
    pos: vec3<f32>,
    color: u32,
    normal: vec3<f32>,
    value: f32,
}

@group(0) @binding(0) var grid: texture_3d<f32>;
@group(0) @binding(1) var<uniform> p: Params;
@group(0) @binding(2) var<storage, read> table: array<u32>;
@group(0) @binding(3) var<storage, read_write> counter: atomic<u32>;
@group(0) @binding(4) var<storage, read_write> vertices: array<SurfaceVertex>;
@group(0) @binding(5) var color_grid: texture_3d<f32>;

fn wrap(q: vec3<i32>, n: vec3<i32>, periodic: bool) -> vec3<i32> {
    if periodic {
        return ((q % n) + n) % n;
    }
    return clamp(q, vec3(0), n - 1);
}

fn value(q: vec3<i32>) -> f32 {
    return p.level.y * textureLoad(grid, wrap(q, p.dims.xyz, p.dims.w != 0), 0).r;
}

fn corner(c: u32) -> vec3<i32> {
    return vec3<i32>(vec3(c & 1u, (c >> 1u) & 1u, (c >> 2u) & 1u));
}

// The corners of edge `e` (as in mergen3d-geometry): four edges along x,
// four along y, four along z; the first corner nearer the origin.
fn edge_corners(e: u32) -> vec2<u32> {
    let axis = e / 4u;
    let k = e % 4u;
    var a: u32;
    if axis == 0u {
        a = k << 1u;
    } else if axis == 1u {
        a = (k & 1u) | ((k >> 1u) << 2u);
    } else {
        a = k;
    }
    return vec2(a, a | (1u << axis));
}

fn gradient(q: vec3<i32>) -> vec3<f32> {
    let x = vec3(1, 0, 0);
    let y = vec3(0, 1, 0);
    let z = vec3(0, 0, 1);
    return 0.5 * vec3(
        value(q + x) - value(q - x),
        value(q + y) - value(q - y),
        value(q + z) - value(q - z),
    );
}

// The second grid's value at a point of the first grid's index space
// (both span the same box), interpolated trilinearly.
fn color_value(at: vec3<f32>) -> f32 {
    let n = vec3<f32>(p.dims.xyz);
    let periodic = p.dims.w != 0;
    let frac = at / select(n - 1.0, n, periodic);
    let cn = p.color_dims.xyz;
    let color_periodic = p.color.z != 0u;
    let g = frac * select(vec3<f32>(cn) - 1.0, vec3<f32>(cn), color_periodic);
    let base = floor(g);
    let t = g - base;
    let b = vec3<i32>(base);
    var sum = 0.0;
    for (var c = 0u; c < 8u; c++) {
        let o = corner(c);
        let w = select(1.0 - t, t, vec3<f32>(o) > vec3(0.5));
        let q = wrap(b + o, cn, color_periodic);
        sum += w.x * w.y * w.z * textureLoad(color_grid, q, 0).r;
    }
    return sum;
}

fn mapped_color(x: f32) -> u32 {
    let at = (x - p.level.z) * p.level.w;
    let i = u32(clamp(at, 0.0, 255.0));
    return p.map[i / 4u][i % 4u];
}

@compute @workgroup_size(4, 4, 4)
fn march(@builtin(global_invocation_id) id: vec3<u32>) {
    if any(id >= p.count.xyz) {
        return;
    }
    let cell = p.first.xyz + vec3<i32>(id);
    var v: array<f32, 8>;
    var case_index = 0u;
    for (var c = 0u; c < 8u; c++) {
        v[c] = value(cell + corner(c));
        if v[c] > p.level.x {
            case_index |= 1u << c;
        }
    }
    let start = table[case_index];
    let n = table[case_index + 1u] - start;
    if n == 0u {
        return;
    }
    let base = atomicAdd(&counter, n);
    if base + n > p.count.w {
        // Out of room: the counter still tells how much is needed.
        return;
    }
    var g: array<vec3<f32>, 8>;
    for (var c = 0u; c < 8u; c++) {
        g[c] = gradient(cell + corner(c));
    }
    for (var k = 0u; k < n; k++) {
        let ends = edge_corners(table[start + k]);
        let a = ends.x;
        let b = ends.y;
        let t = (p.level.x - v[a]) / (v[b] - v[a]);
        let local = vec3<f32>(corner(a)) + t * vec3<f32>(corner(b) - corner(a));
        let at = vec3<f32>(cell) + local;
        let world = (p.to_world * vec4(at, 1.0)).xyz;
        let n_world = (p.normal_matrix * vec4(mix(g[a], g[b], t), 0.0)).xyz;
        let len = length(n_world);
        // Out of the inside: down the gradient.
        let normal = select(vec3(0.0, 0.0, 1.0), -n_world / len, len > 0.0);
        var color = p.color.x;
        var shown = 0.0;
        if p.color.y != 0u {
            shown = color_value(at);
            color = mapped_color(shown);
        }
        vertices[base + k] = SurfaceVertex(world, color, normal, shown);
    }
}
