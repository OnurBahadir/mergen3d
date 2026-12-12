// The path tracer: one path per pixel and sample, from the camera through
// the scene's hierarchy, adding light at every surface by sampling the
// environment and the key light (next-event estimation) and continuing in a
// direction the material picks; both kinds of sample are weighted by the
// power heuristic. Per pixel it adds up radiance and coverage, and, for
// the denoiser, the color, normal and depth of the first surface.
// Rust mirrors `Params` in `tracer.rs`.

struct Params {
    // Clip space of the (tile of the) image to world space.
    inv_view_proj: mat4x4<f32>,
    // xyz: the eye; w: 1 for orthographic views.
    eye: vec4<f32>,
    // xyz: camera right; w: lens radius in Å (0: no depth of field).
    right: vec4<f32>,
    // xyz: camera up; w: distance in focus, in Å.
    up: vec4<f32>,
    // xyz: camera forward; w: unused.
    forward: vec4<f32>,
    // Rows of the turn from world directions into the environment map's.
    map_x: vec4<f32>,
    map_y: vec4<f32>,
    map_z: vec4<f32>,
    // xyz: toward the key light (map frame); w: cosine of its radius.
    key: vec4<f32>,
    // rgb: the key light's radiance; w: chance of sampling it (0: none).
    key_radiance: vec4<f32>,
    // x: environment intensity; y: 1 if the environment shows behind;
    // z: mean sampling weight of the map; w: 1 if the key light shows behind.
    env: vec4<f32>,
    // x, y: image size; z: first row; w: one past the last row.
    size: vec4<u32>,
    // x: index of the first sample; y: samples per pixel here; z: seed;
    // w: most bounces.
    frame: vec4<u32>,
    // x, y: environment map size.
    env_size: vec4<u32>,
    // x: bond radius; y: 1 if bond colors change at the atom surfaces;
    // z: ray offset per Å of coordinate; w: largest indirect luminance.
    scene: vec4<f32>,
    // Word offsets in `prims`: references, spheres, bonds, pies.
    offsets: vec4<u32>,
    // x: arrows in `prims`; y: meshes, z: surfaces in `tris`.
    more_offsets: vec4<u32>,
}

@group(0) @binding(0) var<uniform> p: Params;
// Four vec4 per node: left box min (w: left child), left box max (w:
// right child), right box min, right box max.
@group(0) @binding(1) var<storage, read> nodes: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> prims: array<u32>;
@group(0) @binding(3) var<storage, read> tris: array<u32>;
@group(0) @binding(4) var<storage, read> materials: array<vec4<u32>>;
// The marginal table (height + 1), then the rows' (width + 1 each).
@group(0) @binding(5) var<storage, read> env_cdf: array<f32>;
@group(0) @binding(6) var env_map: texture_2d<f32>;
@group(0) @binding(7) var env_sampler: sampler;
// rgb: radiance of the samples that hit something; a: their count.
@group(0) @binding(8) var<storage, read_write> accum: array<vec4<f32>>;
// rgb: first diffuse surface color; a: squared luminance.
@group(0) @binding(9) var<storage, read_write> guide_albedo: array<vec4<f32>>;
// xyz: first surface normal; w: its distance.
@group(0) @binding(10) var<storage, read_write> guide_normal: array<vec4<f32>>;

const PI: f32 = 3.14159265358979;
const INF: f32 = 3.0e38;
const KIND_SHIFT: u32 = 29u;
const INDEX_MASK: u32 = 0x1fffffffu;
const SPHERE: u32 = 0u;
const BOND: u32 = 1u;
const MESH: u32 = 2u;
const SURFACE: u32 = 3u;
const LEAF: u32 = 0x80000000u;
const NO_CHILD: u32 = 0xffffffffu;
const FIRST_MASK: u32 = 0x0fffffffu;
const FLAG_PIE: u32 = 0x80000000u;
const FLAG_ELLIPSOID: u32 = 0x20000000u;
const PIE_OFFSET: u32 = 0x00ffffffu;
const STACK: u32 = 64u;
const ARROW_HEAD_RADIUS: f32 = 2.2;
const ARROW_HEAD_LENGTH: f32 = 5.5;
// Material slots of the kinds (material.rs).
const SLOT_BONDS: u32 = 1u;
const SLOT_MESHES: u32 = 2u;
const SLOT_SURFACES: u32 = 3u;
const SLOT_ARROWS: u32 = 4u;
const MATTE: u32 = 0u;
const GLOSSY: u32 = 1u;
const METAL: u32 = 2u;
const GLASS: u32 = 3u;
// Chance a glossy surface samples its coat rather than its diffuse base.
const COAT_CHANCE: f32 = 0.35;

// ------------------------------------------------------------- random ---

var<private> rng: u32;

fn pcg(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn rand() -> f32 {
    rng = pcg(rng);
    return f32(rng >> 8u) * (1.0 / 16777216.0);
}

fn rand2() -> vec2<f32> {
    return vec2(rand(), rand());
}

fn hash01(v: u32) -> f32 {
    return f32(pcg(v) >> 8u) * (1.0 / 16777216.0);
}

// ---------------------------------------------------------------- data ---

fn pf(at: u32) -> f32 {
    return bitcast<f32>(prims[at]);
}

fn pv3(at: u32) -> vec3<f32> {
    return vec3(pf(at), pf(at + 1u), pf(at + 2u));
}

fn tf(at: u32) -> f32 {
    return bitcast<f32>(tris[at]);
}

fn tv3(at: u32) -> vec3<f32> {
    return vec3(tf(at), tf(at + 1u), tf(at + 2u));
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return select(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, c <= vec3(0.04045));
}

// Linear color and opacity from sRGB RGBA8.
fn unpack_color(rgba: u32) -> vec4<f32> {
    let c = unpack4x8unorm(rgba);
    return vec4(srgb_to_linear(c.rgb), c.a);
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

struct Sphere {
    center: vec3<f32>,
    radius: f32,
    color: u32,
    flags: u32,
    material: u32,
}

fn load_sphere(i: u32) -> Sphere {
    let at = p.offsets.y + i * 8u;
    return Sphere(pv3(at), pf(at + 3u), prims[at + 4u], prims[at + 5u], prims[at + 6u]);
}

fn bond_ends(i: u32) -> vec2<u32> {
    let at = p.offsets.z + i * 2u;
    return vec2(prims[at], prims[at + 1u]);
}

struct Material {
    finish: u32,
    roughness: f32,
    ior: f32,
}

fn load_material(slot: u32) -> Material {
    let m = materials[slot];
    return Material(m.x, bitcast<f32>(m.y), bitcast<f32>(m.z));
}

// --------------------------------------------------------- intersection ---

// Both distances along a unit ray to a sphere at `oc` = origin − center.
fn sphere_roots(oc: vec3<f32>, d: vec3<f32>, r: f32) -> vec2<f32> {
    let b = dot(oc, d);
    let q = oc - b * d;
    let h = r * r - dot(q, q);
    if h < 0.0 {
        return vec2(INF);
    }
    let s = sqrt(h);
    return vec2(-b - s, -b + s);
}

// The nearer of two distances that is ahead.
fn first_ahead(t: vec2<f32>) -> f32 {
    if t.x > 0.0 {
        return t.x;
    }
    return select(INF, t.y, t.y > 0.0 && t.y < INF);
}

fn hit_sphere(o: vec3<f32>, d: vec3<f32>, c: vec3<f32>, r: f32) -> f32 {
    return first_ahead(sphere_roots(o - c, d, r));
}

// The ellipsoid x M xᵀ = 1 around the center (pie table words M00, M11,
// M22, M01, M02, M12).
fn ellipsoid_matrix(offset: u32) -> mat3x3<f32> {
    let at = p.offsets.w + offset;
    let w0 = pf(at);
    let w1 = pf(at + 1u);
    let w2 = pf(at + 2u);
    let w3 = pf(at + 3u);
    let w4 = pf(at + 4u);
    let w5 = pf(at + 5u);
    return mat3x3<f32>(vec3(w0, w3, w4), vec3(w3, w1, w5), vec3(w4, w5, w2));
}

fn hit_ellipsoid(o: vec3<f32>, d: vec3<f32>, c: vec3<f32>, m: mat3x3<f32>) -> f32 {
    let oc = o - c;
    let md = m * d;
    let a = dot(d, md);
    let b = dot(oc, md);
    let cc = dot(oc, m * oc) - 1.0;
    let h = b * b - a * cc;
    if h < 0.0 || a <= 0.0 {
        return INF;
    }
    let s = sqrt(h);
    return first_ahead(vec2((-b - s) / a, (-b + s) / a));
}

// Ray against the capsule from `a` to `b` of radius `r`, from outside or
// inside: the cylinder's two roots within the segment, and each cap
// sphere's roots beyond its end (after Quílez, MIT). The ray starts again
// next to the capsule, so the quadratic stays well conditioned far away.
fn hit_capsule(o: vec3<f32>, d: vec3<f32>, a: vec3<f32>, b: vec3<f32>, r: f32) -> f32 {
    let ba = b - a;
    let reach = 0.5 * length(ba) + r;
    let shift = max(dot(0.5 * (a + b) - o, d) - reach, 0.0);
    let ro = o + shift * d;
    let oa = ro - a;
    let baba = dot(ba, ba);
    let bard = dot(ba, d);
    let baoa = dot(ba, oa);
    let qa = baba - bard * bard;
    let qb = baba * dot(d, oa) - baoa * bard;
    let qc = baba * dot(oa, oa) - baoa * baoa - r * r * baba;
    let h = qb * qb - qa * qc;
    if h < 0.0 {
        return INF;
    }
    var best = INF;
    if qa > 1e-7 * baba {
        let s = sqrt(h);
        let t0 = (-qb - s) / qa;
        let t1 = (-qb + s) / qa;
        let y0 = baoa + t0 * bard;
        let y1 = baoa + t1 * bard;
        if t0 > 0.0 && y0 > 0.0 && y0 < baba {
            best = t0;
        } else if t1 > 0.0 && y1 > 0.0 && y1 < baba {
            best = t1;
        }
    }
    let ca = sphere_roots(oa, d, r);
    let cb = sphere_roots(ro - b, d, r);
    let ends = array<f32, 4>(ca.x, ca.y, cb.x, cb.y);
    for (var k = 0u; k < 4u; k++) {
        let t = ends[k];
        if t > 0.0 && t < best {
            let y = baoa + t * bard;
            if (k < 2u && y <= 0.0) || (k >= 2u && y >= baba) {
                best = t;
            }
        }
    }
    return select(INF, best + shift, best < INF);
}

struct Hit {
    t: f32,
    n: vec3<f32>,
}

// Cylinder from `a` to `b` with flat caps, from outside (after Quílez).
fn hit_cylinder(ro: vec3<f32>, rd: vec3<f32>, a: vec3<f32>, b: vec3<f32>, r: f32) -> Hit {
    let ba = b - a;
    let oc = ro - a;
    let baba = dot(ba, ba);
    let bard = dot(ba, rd);
    let baoc = dot(ba, oc);
    let k2 = baba - bard * bard;
    if k2 <= 1e-6 * baba {
        let perp = oc - ba * (baoc / baba);
        if dot(perp, perp) > r * r {
            return Hit(INF, vec3(0.0));
        }
        let cap = select(baba, 0.0, bard > 0.0);
        return Hit((cap - baoc) / bard, -sign(bard) * ba * inverseSqrt(baba));
    }
    let k1 = baba * dot(oc, rd) - baoc * bard;
    let k0 = baba * dot(oc, oc) - baoc * baoc - r * r * baba;
    var h = k1 * k1 - k2 * k0;
    if h < 0.0 {
        return Hit(INF, vec3(0.0));
    }
    h = sqrt(h);
    var t = (-k1 - h) / k2;
    let y = baoc + t * bard;
    if y > 0.0 && y < baba {
        return Hit(t, (oc + t * rd - ba * (y / baba)) / r);
    }
    t = (select(baba, 0.0, y < 0.0) - baoc) / bard;
    if abs(k1 + k2 * t) < h {
        return Hit(t, ba * sign(y) * inverseSqrt(baba));
    }
    return Hit(INF, vec3(0.0));
}

// Cone from a base of radius `r` at `a` to its apex at `b`, base closed,
// from outside (after Quílez).
fn hit_cone(ro: vec3<f32>, rd: vec3<f32>, a: vec3<f32>, b: vec3<f32>, r: f32) -> Hit {
    let ba = b - a;
    let oa = ro - a;
    let m0 = dot(ba, ba);
    let m1 = dot(oa, ba);
    let m2 = dot(rd, ba);
    let m3 = dot(rd, oa);
    let m5 = dot(oa, oa);
    if m1 < 0.0 {
        let w = oa * m2 - rd * m1;
        if dot(w, w) < r * r * m2 * m2 {
            return Hit(-m1 / m2, -ba * inverseSqrt(m0));
        }
    }
    let hy = m0 + r * r;
    let k2 = m0 * m0 - m2 * m2 * hy;
    let k1 = m0 * m0 * m3 - m1 * m2 * hy + m0 * r * r * m2;
    let k0 = m0 * m0 * m5 - m1 * m1 * hy + m0 * r * (2.0 * r * m1 - m0 * r);
    let h = k1 * k1 - k2 * k0;
    if h < 0.0 {
        return Hit(INF, vec3(0.0));
    }
    let t = (-k1 - sqrt(h)) / k2;
    let y = m1 + t * m2;
    if y < 0.0 || y > m0 || t < 0.0 {
        return Hit(INF, vec3(0.0));
    }
    return Hit(t, normalize(m0 * (m0 * (oa + t * rd) + r * r * ba) - ba * hy * y));
}

// Shaft and head of arrow `i`; the ray restarts just outside it.
fn hit_arrow(o: vec3<f32>, d: vec3<f32>, i: u32) -> Hit {
    let at = p.more_offsets.x + i * 8u;
    let tail = pv3(at);
    let tip = pv3(at + 4u);
    let radius = pf(at + 7u);
    let axis = tip - tail;
    let len = max(length(axis), 1e-6);
    let head = min(ARROW_HEAD_LENGTH * radius, 0.5 * len);
    let neck = tip - axis * (head / len);
    let bound = 0.5 * len + ARROW_HEAD_RADIUS * radius;
    let t0 = max(dot(0.5 * (tail + tip) - o, d) - bound, 0.0);
    let ro = o + t0 * d;
    var best = hit_cylinder(ro, d, tail, neck, radius);
    if best.t < 0.0 {
        best.t = INF;
    }
    let cone = hit_cone(ro, d, neck, tip, ARROW_HEAD_RADIUS * radius);
    if cone.t >= 0.0 && cone.t < best.t {
        best = cone;
    }
    if best.t < INF {
        best.t += t0;
    }
    return best;
}

// Distance and barycentric u, v; both sides.
fn hit_triangle(o: vec3<f32>, d: vec3<f32>, a: vec3<f32>, b: vec3<f32>, c: vec3<f32>) -> vec3<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let pv = cross(d, e2);
    let det = dot(e1, pv);
    if det == 0.0 {
        return vec3(INF, 0.0, 0.0);
    }
    let inv = 1.0 / det;
    let tv = o - a;
    let u = dot(tv, pv) * inv;
    if u < 0.0 || u > 1.0 {
        return vec3(INF, 0.0, 0.0);
    }
    let qv = cross(tv, e1);
    let v = dot(d, qv) * inv;
    if v < 0.0 || u + v > 1.0 {
        return vec3(INF, 0.0, 0.0);
    }
    let t = dot(e2, qv) * inv;
    return vec3(select(INF, t, t > 0.0), u, v);
}

fn mesh_corners(i: u32) -> array<vec3<f32>, 3> {
    let at = p.more_offsets.y + i * 12u;
    return array<vec3<f32>, 3>(tv3(at), tv3(at + 4u), tv3(at + 8u));
}

fn surface_corner(i: u32, k: u32) -> vec3<f32> {
    return tv3(p.more_offsets.z + i * 24u + k * 8u);
}

// Opacity of a translucent triangle decides, per ray, whether it is hit.
fn passes_through(rgba: u32, reference: u32, seed: u32) -> bool {
    let alpha = f32(rgba >> 24u) / 255.0;
    return alpha < 1.0 && hash01(reference ^ seed) >= alpha;
}

// Distance to primitive `reference` along the ray, or INF.
fn intersect(reference: u32, o: vec3<f32>, d: vec3<f32>, seed: u32) -> f32 {
    let kind = reference >> KIND_SHIFT;
    let i = reference & INDEX_MASK;
    switch kind {
        case 0u: {
            let s = load_sphere(i);
            if (s.flags & FLAG_ELLIPSOID) != 0u {
                return hit_ellipsoid(o, d, s.center, ellipsoid_matrix(s.flags & PIE_OFFSET));
            }
            return hit_sphere(o, d, s.center, s.radius);
        }
        case 1u: {
            let ends = bond_ends(i);
            let a = pv3(p.offsets.y + ends.x * 8u);
            let b = pv3(p.offsets.y + ends.y * 8u);
            return hit_capsule(o, d, a, b, p.scene.x);
        }
        case 2u: {
            let at = p.more_offsets.y + i * 12u;
            if passes_through(tris[at + 3u], reference, seed) {
                return INF;
            }
            let c = mesh_corners(i);
            return hit_triangle(o, d, c[0], c[1], c[2]).x;
        }
        case 3u: {
            let at = p.more_offsets.z + i * 24u;
            if passes_through(tris[at + 3u], reference, seed) {
                return INF;
            }
            return hit_triangle(o, d, surface_corner(i, 0u), surface_corner(i, 1u), surface_corner(i, 2u)).x;
        }
        default: {
            return hit_arrow(o, d, i).t;
        }
    }
}

// Where a ray enters a box within `t_max`, or INF.
fn box_hit(lo: vec3<f32>, hi: vec3<f32>, o: vec3<f32>, inv: vec3<f32>, t_max: f32) -> f32 {
    let t0 = (lo - o) * inv;
    let t1 = (hi - o) * inv;
    let lo_t = min(t0, t1);
    let hi_t = max(t0, t1);
    let near = max(max(lo_t.x, lo_t.y), max(lo_t.z, 0.0));
    let far = min(min(hi_t.x, hi_t.y), min(hi_t.z, t_max));
    return select(INF, near, near <= far);
}

fn safe_inverse(d: vec3<f32>) -> vec3<f32> {
    let tiny = vec3(1e-20);
    return 1.0 / select(tiny * select(vec3(-1.0), vec3(1.0), d >= vec3(0.0)), d, abs(d) >= tiny);
}

struct Closest {
    t: f32,
    reference: u32,
}

// The nearest primitive along a ray: nodes nearer first, the farther child
// kept on a stack.
fn closest(o: vec3<f32>, d: vec3<f32>, seed: u32) -> Closest {
    let inv = safe_inverse(d);
    var best = Closest(INF, 0u);
    var stack: array<u32, STACK>;
    var sp = 0u;
    var node = 0u;
    loop {
        let base = node * 4u;
        let n0 = nodes[base];
        let n1 = nodes[base + 1u];
        let n2 = nodes[base + 2u];
        let n3 = nodes[base + 3u];
        let left = bitcast<u32>(n0.w);
        let right = bitcast<u32>(n1.w);
        let tl = select(INF, box_hit(n0.xyz, n1.xyz, o, inv, best.t), left != NO_CHILD);
        let tr = select(INF, box_hit(n2.xyz, n3.xyz, o, inv, best.t), right != NO_CHILD);
        var go_left = tl < INF;
        var go_right = tr < INF;
        if go_left && (left & LEAF) != 0u {
            let first = left & FIRST_MASK;
            let count = ((left >> 28u) & 7u) + 1u;
            for (var k = 0u; k < count; k++) {
                let r = prims[p.offsets.x + first + k];
                let t = intersect(r, o, d, seed);
                if t < best.t {
                    best = Closest(t, r);
                }
            }
            go_left = false;
        }
        if go_right && (right & LEAF) != 0u {
            let first = right & FIRST_MASK;
            let count = ((right >> 28u) & 7u) + 1u;
            for (var k = 0u; k < count; k++) {
                let r = prims[p.offsets.x + first + k];
                let t = intersect(r, o, d, seed);
                if t < best.t {
                    best = Closest(t, r);
                }
            }
            go_right = false;
        }
        if go_left && go_right {
            if tl <= tr {
                stack[sp] = right;
                node = left;
            } else {
                stack[sp] = left;
                node = right;
            }
            sp = min(sp + 1u, STACK - 1u);
        } else if go_left {
            node = left;
        } else if go_right {
            node = right;
        } else {
            if sp == 0u {
                break;
            }
            sp -= 1u;
            node = stack[sp];
        }
    }
    return best;
}

// How a primitive lets light through to a shadow ray: 0 if opaque, its
// tint if glass, its transparency if translucent.
fn passes_light(reference: u32) -> vec3<f32> {
    let kind = reference >> KIND_SHIFT;
    let i = reference & INDEX_MASK;
    var slot = SLOT_ARROWS;
    var color = vec4(1.0);
    var solid = false;
    switch kind {
        case 0u: {
            let s = load_sphere(i);
            slot = s.material;
            color = unpack_color(s.color);
            solid = true;
        }
        case 1u: {
            let ends = bond_ends(i);
            slot = SLOT_BONDS;
            color = 0.5 * (unpack_color(load_sphere(ends.x).color) + unpack_color(load_sphere(ends.y).color));
            solid = true;
        }
        case 2u: {
            slot = SLOT_MESHES;
            color = unpack_color(tris[p.more_offsets.y + i * 12u + 3u]);
        }
        case 3u: {
            slot = SLOT_SURFACES;
            color = unpack_color(tris[p.more_offsets.z + i * 24u + 3u]);
        }
        default: {
            color = unpack_color(prims[p.more_offsets.x + i * 8u + 3u]);
        }
    }
    let m = load_material(slot);
    var through = vec3(1.0 - color.a);
    if m.finish == GLASS {
        // Through both faces of a solid, once through a sheet.
        let tint = select(sqrt(color.rgb), color.rgb, solid);
        through = mix(tint * 0.92, through, 1.0 - color.a);
    }
    return through;
}

// Light that reaches `o + t d` for t up to `t_max` through everything
// in between.
fn transmittance(o: vec3<f32>, d: vec3<f32>, t_max: f32) -> vec3<f32> {
    let inv = safe_inverse(d);
    var through = vec3(1.0);
    var stack: array<u32, STACK>;
    var sp = 0u;
    var node = 0u;
    loop {
        let base = node * 4u;
        let n0 = nodes[base];
        let n1 = nodes[base + 1u];
        let n2 = nodes[base + 2u];
        let n3 = nodes[base + 3u];
        let children = array<u32, 2>(bitcast<u32>(n0.w), bitcast<u32>(n1.w));
        let near = array<f32, 2>(
            select(INF, box_hit(n0.xyz, n1.xyz, o, inv, t_max), children[0] != NO_CHILD),
            select(INF, box_hit(n2.xyz, n3.xyz, o, inv, t_max), children[1] != NO_CHILD),
        );
        var next = NO_CHILD;
        for (var c = 0u; c < 2u; c++) {
            let child = children[c];
            if near[c] >= INF {
                continue;
            }
            if (child & LEAF) != 0u {
                let first = child & FIRST_MASK;
                let count = ((child >> 28u) & 7u) + 1u;
                for (var k = 0u; k < count; k++) {
                    let r = prims[p.offsets.x + first + k];
                    // Translucency is weighed here, not decided per ray.
                    let kind = r >> KIND_SHIFT;
                    var crosses: bool;
                    if kind == MESH || kind == SURFACE {
                        crosses = hits_any_side(r, o, d, t_max);
                    } else {
                        crosses = intersect(r, o, d, 0u) < t_max;
                    }
                    if crosses {
                        through *= passes_light(r);
                        if max(through.x, max(through.y, through.z)) < 0.003 {
                            return vec3(0.0);
                        }
                    }
                }
            } else if next == NO_CHILD {
                next = child;
            } else {
                stack[sp] = child;
                sp = min(sp + 1u, STACK - 1u);
            }
        }
        if next != NO_CHILD {
            node = next;
        } else {
            if sp == 0u {
                break;
            }
            sp -= 1u;
            node = stack[sp];
        }
    }
    return through;
}

// Whether a triangle lies across the ray before `t_max`, translucent or not.
fn hits_any_side(reference: u32, o: vec3<f32>, d: vec3<f32>, t_max: f32) -> bool {
    let i = reference & INDEX_MASK;
    if (reference >> KIND_SHIFT) == MESH {
        let c = mesh_corners(i);
        return hit_triangle(o, d, c[0], c[1], c[2]).x < t_max;
    }
    return hit_triangle(o, d, surface_corner(i, 0u), surface_corner(i, 1u), surface_corner(i, 2u)).x < t_max;
}

// ------------------------------------------------------------- surfaces ---

struct Surface {
    position: vec3<f32>,
    // Shading normal: outward for solids, any side for sheets.
    normal: vec3<f32>,
    // Geometric normal, same side as `normal`.
    geometric: vec3<f32>,
    color: vec3<f32>,
    slot: u32,
    // A closed shape light can enter and leave.
    solid: bool,
}

fn pie_color(offset: u32, n: vec3<f32>) -> u32 {
    let f = atan2(n.y, n.x) / (2.0 * PI) + 0.5;
    let at = p.offsets.w + offset;
    let count = prims[at];
    var color = prims[at + 1u];
    for (var i = 0u; i < count; i++) {
        color = prims[at + 1u + 2u * i];
        if f <= pf(at + 2u + 2u * i) {
            break;
        }
    }
    return color;
}

fn surface_at(reference: u32, o: vec3<f32>, d: vec3<f32>, t: f32) -> Surface {
    let kind = reference >> KIND_SHIFT;
    let i = reference & INDEX_MASK;
    let position = o + t * d;
    var s = Surface(position, vec3(0.0, 0.0, 1.0), vec3(0.0, 0.0, 1.0), vec3(0.8), SLOT_ARROWS, true);
    switch kind {
        case 0u: {
            let sphere = load_sphere(i);
            var n = normalize(position - sphere.center);
            if (sphere.flags & FLAG_ELLIPSOID) != 0u {
                n = normalize(ellipsoid_matrix(sphere.flags & PIE_OFFSET) * (position - sphere.center));
            }
            var rgba = sphere.color;
            if (sphere.flags & FLAG_PIE) != 0u {
                rgba = pie_color(sphere.flags & PIE_OFFSET, n);
            }
            s.normal = n;
            s.geometric = n;
            s.color = unpack_color(rgba).rgb;
            s.slot = sphere.material;
        }
        case 1u: {
            let ends = bond_ends(i);
            let sa = load_sphere(ends.x);
            let sb = load_sphere(ends.y);
            let ba = sb.center - sa.center;
            let len2 = max(dot(ba, ba), 1e-12);
            let along = clamp(dot(position - sa.center, ba) / len2, 0.0, 1.0);
            let n = normalize(position - (sa.center + along * ba));
            var split = 0.5;
            let len = sqrt(len2);
            if p.scene.y > 0.5 {
                split = clamp(0.5 * (sa.radius + len - sb.radius) / len, 0.0, 1.0);
            }
            s.normal = n;
            s.geometric = n;
            s.color = unpack_color(select(sb.color, sa.color, along < split)).rgb;
            s.slot = SLOT_BONDS;
        }
        case 2u: {
            let c = mesh_corners(i);
            let n = normalize(cross(c[1] - c[0], c[2] - c[0]));
            s.normal = n;
            s.geometric = n;
            s.color = unpack_color(tris[p.more_offsets.y + i * 12u + 3u]).rgb;
            s.slot = SLOT_MESHES;
            s.solid = false;
        }
        case 3u: {
            let a = surface_corner(i, 0u);
            let b = surface_corner(i, 1u);
            let c = surface_corner(i, 2u);
            let uv = hit_triangle(o, d, a, b, c).yz;
            let w = vec3(1.0 - uv.x - uv.y, uv.x, uv.y);
            let at = p.more_offsets.z + i * 24u;
            let n = w.x * tv3(at + 4u) + w.y * tv3(at + 12u) + w.z * tv3(at + 20u);
            let color = w.x * unpack_color(tris[at + 3u]).rgb + w.y * unpack_color(tris[at + 11u]).rgb
                + w.z * unpack_color(tris[at + 19u]).rgb;
            let g = normalize(cross(b - a, c - a));
            s.normal = select(g, normalize(n), dot(n, n) > 1e-12);
            s.geometric = select(-g, g, dot(g, s.normal) >= 0.0);
            s.color = color;
            s.slot = SLOT_SURFACES;
            s.solid = false;
        }
        default: {
            let hit = hit_arrow(o, d, i);
            s.normal = normalize(hit.n);
            s.geometric = s.normal;
            s.color = unpack_color(prims[p.more_offsets.x + i * 8u + 3u]).rgb;
            s.slot = SLOT_ARROWS;
            s.solid = false;
        }
    }
    return s;
}

// ---------------------------------------------------------- environment ---

fn to_map(d: vec3<f32>) -> vec3<f32> {
    return vec3(dot(p.map_x.xyz, d), dot(p.map_y.xyz, d), dot(p.map_z.xyz, d));
}

fn from_map(e: vec3<f32>) -> vec3<f32> {
    return p.map_x.xyz * e.x + p.map_y.xyz * e.y + p.map_z.xyz * e.z;
}

fn map_uv(e: vec3<f32>) -> vec2<f32> {
    let u = atan2(e.y, e.x) / (2.0 * PI) + 0.5;
    let v = acos(clamp(e.z, -1.0, 1.0)) / PI;
    return vec2(u, v);
}

fn map_texel(uv: vec2<f32>) -> vec2<u32> {
    let size = vec2<f32>(p.env_size.xy);
    return vec2<u32>(clamp(uv * size, vec2(0.0), size - 1.0));
}

// Radiance of the environment and key light toward world direction `d`,
// as sampled (nearest texel).
fn light_radiance(d: vec3<f32>) -> vec3<f32> {
    let e = to_map(d);
    var light = textureLoad(env_map, map_texel(map_uv(e)), 0).rgb * p.env.x;
    if p.key_radiance.w > 0.0 && dot(e, p.key.xyz) >= p.key.w {
        light += p.key_radiance.rgb;
    }
    return light;
}

// The environment behind the scene, smoothly interpolated.
fn background(d: vec3<f32>) -> vec3<f32> {
    let e = to_map(d);
    var light = textureSampleLevel(env_map, env_sampler, map_uv(e), 0.0).rgb * p.env.x;
    if p.env.w > 0.5 && p.key_radiance.w > 0.0 && dot(e, p.key.xyz) >= p.key.w {
        light += p.key_radiance.rgb;
    }
    return light;
}

fn key_solid_angle() -> f32 {
    return 2.0 * PI * (1.0 - p.key.w);
}

// Density per solid angle of sampling world direction `d` as a light.
fn light_pdf(d: vec3<f32>) -> f32 {
    let e = to_map(d);
    let uv = map_uv(e);
    let texel = map_texel(uv);
    let lum = luminance(textureLoad(env_map, texel, 0).rgb);
    let sin_center = sin((f32(texel.y) + 0.5) / f32(p.env_size.y) * PI);
    let sin_actual = max(sqrt(max(1.0 - e.z * e.z, 0.0)), 1e-6);
    let env_pdf = lum * sin_center / (max(p.env.z, 1e-12) * 2.0 * PI * PI * sin_actual);
    let key_chance = p.key_radiance.w;
    var key_pdf = 0.0;
    if key_chance > 0.0 && dot(e, p.key.xyz) >= p.key.w {
        key_pdf = 1.0 / key_solid_angle();
    }
    return key_chance * key_pdf + (1.0 - key_chance) * env_pdf;
}

// First index i of `env_cdf[start..start + count + 1]` with cdf[i + 1] > x.
fn search(start: u32, count: u32, x: f32) -> u32 {
    var lo = 0u;
    var hi = count - 1u;
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if env_cdf[start + mid + 1u] <= x {
            lo = mid + 1u;
        } else {
            hi = mid;
        }
    }
    return lo;
}

// A frame around unit vector `n` (Duff et al. 2017).
fn basis(n: vec3<f32>) -> mat3x3<f32> {
    let s = select(-1.0, 1.0, n.z >= 0.0);
    let a = -1.0 / (s + n.z);
    let b = n.x * n.y * a;
    return mat3x3<f32>(
        vec3(1.0 + s * n.x * n.x * a, s * b, -s * n.x),
        vec3(b, s + n.y * n.y * a, -n.y),
        n,
    );
}

struct LightSample {
    dir: vec3<f32>,
    radiance: vec3<f32>,
    pdf: f32,
}

fn sample_light() -> LightSample {
    var e: vec3<f32>;
    let u = rand2();
    if rand() < p.key_radiance.w {
        let cos_t = 1.0 - u.x * (1.0 - p.key.w);
        let sin_t = sqrt(max(1.0 - cos_t * cos_t, 0.0));
        let phi = 2.0 * PI * u.y;
        e = basis(p.key.xyz) * vec3(sin_t * cos(phi), sin_t * sin(phi), cos_t);
    } else {
        let w = p.env_size.x;
        let h = p.env_size.y;
        let y = search(0u, h, u.x);
        let x = search(h + 1u + y * (w + 1u), w, u.y);
        let uv = (vec2(f32(x), f32(y)) + rand2()) / vec2(f32(w), f32(h));
        let phi = (2.0 * uv.x - 1.0) * PI;
        let theta = uv.y * PI;
        e = vec3(sin(theta) * cos(phi), sin(theta) * sin(phi), cos(theta));
    }
    let d = normalize(from_map(e));
    return LightSample(d, light_radiance(d), light_pdf(d));
}

// ------------------------------------------------------------ materials ---

fn fresnel_schlick(f0: vec3<f32>, cos_theta: f32) -> vec3<f32> {
    return f0 + (1.0 - f0) * pow(1.0 - clamp(cos_theta, 0.0, 1.0), 5.0);
}

// Reflectance of a dielectric interface; `eta` = n_incident / n_transmitted.
fn fresnel_dielectric(cos_i: f32, eta: f32) -> f32 {
    let sin2_t = eta * eta * max(1.0 - cos_i * cos_i, 0.0);
    if sin2_t >= 1.0 {
        return 1.0;
    }
    let cos_t = sqrt(1.0 - sin2_t);
    let rs = (eta * cos_i - cos_t) / (eta * cos_i + cos_t);
    let rp = (cos_i - eta * cos_t) / (cos_i + eta * cos_t);
    return 0.5 * (rs * rs + rp * rp);
}

fn ggx_d(n_h: f32, a2: f32) -> f32 {
    let d = n_h * n_h * (a2 - 1.0) + 1.0;
    return a2 / (PI * d * d);
}

fn smith_g1(n_x: f32, a2: f32) -> f32 {
    return 2.0 * n_x / (n_x + sqrt(a2 + (1.0 - a2) * n_x * n_x));
}

fn smith_g2(n_l: f32, n_v: f32, a2: f32) -> f32 {
    let gv = n_l * sqrt(a2 + (1.0 - a2) * n_v * n_v);
    let gl = n_v * sqrt(a2 + (1.0 - a2) * n_l * n_l);
    return 2.0 * n_l * n_v / (gv + gl);
}

// A visible normal of the GGX distribution seen from local direction `v`
// (Dupuy and Benyoub 2023, spherical caps).
fn sample_vndf(v: vec3<f32>, alpha: f32, u: vec2<f32>) -> vec3<f32> {
    let vs = normalize(vec3(v.xy * alpha, v.z));
    let phi = 2.0 * PI * u.x;
    let z = (1.0 - u.y) * (1.0 + vs.z) - vs.z;
    let sin_t = sqrt(clamp(1.0 - z * z, 0.0, 1.0));
    let c = vec3(sin_t * cos(phi), sin_t * sin(phi), z);
    let h = c + vs;
    return normalize(vec3(h.xy * alpha, max(h.z, 1e-6)));
}

fn alpha_of(roughness: f32) -> f32 {
    return max(roughness * roughness, 0.002);
}

struct Eval {
    // BSDF × cosine.
    value: vec3<f32>,
    pdf: f32,
}

fn eval_bsdf(m: Material, color: vec3<f32>, n: vec3<f32>, v: vec3<f32>, l: vec3<f32>) -> Eval {
    let n_l = dot(n, l);
    let n_v = max(dot(n, v), 1e-4);
    if n_l <= 0.0 {
        return Eval(vec3(0.0), 0.0);
    }
    if m.finish == MATTE {
        return Eval(color * (n_l / PI), n_l / PI);
    }
    let a = alpha_of(m.roughness);
    let a2 = a * a;
    let h = normalize(v + l);
    let n_h = max(dot(n, h), 0.0);
    let v_h = max(dot(v, h), 0.0);
    let d = ggx_d(n_h, a2);
    let spec_pdf = d * smith_g1(n_v, a2) / (4.0 * n_v);
    let g2 = smith_g2(n_l, n_v, a2);
    if m.finish == METAL {
        let f = fresnel_schlick(color, v_h);
        return Eval(f * (d * g2 / (4.0 * n_v)), spec_pdf);
    }
    // Glossy: a clear coat over a diffuse base.
    let f = fresnel_schlick(vec3(0.04), v_h).x;
    let coat = d * g2 * f / (4.0 * n_v);
    let base = color * (n_l / PI) * (1.0 - fresnel_schlick(vec3(0.04), n_v).x);
    let pdf = COAT_CHANCE * spec_pdf + (1.0 - COAT_CHANCE) * n_l / PI;
    return Eval(base + vec3(coat), pdf);
}

struct Bounce {
    dir: vec3<f32>,
    // BSDF × cosine / pdf.
    weight: vec3<f32>,
    pdf: f32,
}

fn sample_bsdf(m: Material, color: vec3<f32>, n: vec3<f32>, v: vec3<f32>) -> Bounce {
    let frame = basis(n);
    let local_v = transpose(frame) * v;
    let u = rand2();
    var l: vec3<f32>;
    if m.finish == MATTE || (m.finish == GLOSSY && rand() >= COAT_CHANCE) {
        // Cosine-weighted.
        let r = sqrt(u.x);
        let phi = 2.0 * PI * u.y;
        l = frame * vec3(r * cos(phi), r * sin(phi), sqrt(max(1.0 - u.x, 0.0)));
    } else {
        let h = frame * sample_vndf(select(vec3(local_v.xy, 1e-4), local_v, local_v.z > 1e-4), alpha_of(m.roughness), u);
        l = reflect(-v, h);
    }
    let e = eval_bsdf(m, color, n, v, l);
    if e.pdf <= 0.0 {
        return Bounce(l, vec3(0.0), 0.0);
    }
    return Bounce(l, e.value / e.pdf, e.pdf);
}

// ---------------------------------------------------------------- paths ---

struct Ray {
    origin: vec3<f32>,
    dir: vec3<f32>,
}

fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
    let c = p.inv_view_proj * vec4(ndc, z, 1.0);
    return c.xyz / c.w;
}

// Point in the unit disk, area-uniform (Shirley's concentric map).
fn disk(u: vec2<f32>) -> vec2<f32> {
    let a = 2.0 * u - 1.0;
    if a.x == 0.0 && a.y == 0.0 {
        return vec2(0.0);
    }
    if abs(a.x) > abs(a.y) {
        let phi = (PI / 4.0) * (a.y / a.x);
        return a.x * vec2(cos(phi), sin(phi));
    }
    let phi = PI / 2.0 - (PI / 4.0) * (a.x / a.y);
    return a.y * vec2(cos(phi), sin(phi));
}

fn camera_ray(pixel: vec2<f32>) -> Ray {
    let size = vec2<f32>(p.size.xy);
    let ndc = vec2(2.0 * pixel.x / size.x - 1.0, 1.0 - 2.0 * pixel.y / size.y);
    // Reversed depth: the near plane at 1.
    let near = unproject(ndc, 1.0);
    let dir = normalize(unproject(ndc, 0.5) - near);
    if p.eye.w > 0.5 {
        return Ray(near, dir);
    }
    var ray = Ray(p.eye.xyz, dir);
    if p.right.w > 0.0 {
        let focus = ray.origin + dir * (p.up.w / max(dot(dir, p.forward.xyz), 1e-4));
        let lens = disk(rand2()) * p.right.w;
        ray.origin += p.right.xyz * lens.x + p.up.xyz * lens.y;
        ray.dir = normalize(focus - ray.origin);
    }
    return ray;
}

// A point just off a surface, on the side `dir` leaves toward.
fn offset(position: vec3<f32>, normal: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let scale = p.scene.z * (1.0 + max(abs(position.x), max(abs(position.y), abs(position.z))));
    return position + normal * select(-scale, scale, dot(dir, normal) >= 0.0);
}

fn power_heuristic(a: f32, b: f32) -> f32 {
    let a2 = a * a;
    return a2 / max(a2 + b * b, 1e-30);
}

// Indirect light brighter than the limit is scaled down: fewer fireflies.
fn clamped(light: vec3<f32>, indirect: bool) -> vec3<f32> {
    let lum = luminance(light);
    if indirect && lum > p.scene.w {
        return light * (p.scene.w / lum);
    }
    return light;
}

struct Sample {
    radiance: vec3<f32>,
    alpha: f32,
    albedo: vec3<f32>,
    normal: vec3<f32>,
    depth: f32,
}

fn trace_path(pixel: vec2<u32>, index: u32) -> Sample {
    var out = Sample(vec3(0.0), 0.0, vec3(0.0), vec3(0.0), 0.0);
    // Pixel positions from the R2 sequence, shifted per pixel.
    let shift = vec2(hash01(pixel.x * 7919u + pixel.y * 104729u), hash01(pixel.y * 15485863u + pixel.x));
    let jitter = fract(shift + f32(index) * vec2(0.7548776662466927, 0.5698402909980532));
    var ray = camera_ray(vec2<f32>(pixel) + jitter);
    var throughput = vec3(1.0);
    var specular = true;
    var last_pdf = 0.0;
    var guides = false;
    let most = p.frame.w;
    for (var bounce = 0u; bounce <= most; bounce++) {
        let seed = pcg(rng ^ 0x9e3779b9u);
        rng = pcg(rng);
        let hit = closest(ray.origin, ray.dir, seed);
        if hit.t >= INF {
            if bounce == 0u {
                if p.env.y > 0.5 {
                    out.radiance = background(ray.dir);
                    out.alpha = 1.0;
                    out.albedo = vec3(1.0);
                }
                return out;
            }
            var light = light_radiance(ray.dir);
            if !specular {
                light *= power_heuristic(last_pdf, light_pdf(ray.dir));
            }
            out.radiance += clamped(throughput * light, bounce > 1u);
            break;
        }
        let s = surface_at(hit.reference, ray.origin, ray.dir, hit.t);
        let m = load_material(s.slot);
        let v = -ray.dir;
        // Normals toward the side the ray came from.
        let facing = dot(s.geometric, v) >= 0.0;
        let ng = select(-s.geometric, s.geometric, facing);
        var n = select(-s.normal, s.normal, facing);
        if dot(n, v) <= 0.0 {
            n = ng;
        }
        if bounce == 0u {
            out.alpha = 1.0;
            out.depth = hit.t;
            out.normal = n;
        }
        if !guides && (m.finish != GLASS && !(m.finish == METAL && m.roughness < 0.15)) {
            out.albedo = s.color;
            guides = true;
        }
        if bounce == most {
            break;
        }

        if m.finish == GLASS {
            var h = n;
            if m.roughness > 0.02 {
                let frame = basis(n);
                h = frame * sample_vndf(transpose(frame) * v, alpha_of(m.roughness), rand2());
            }
            let entering = !s.solid || facing;
            let eta = select(m.ior, 1.0 / m.ior, entering);
            let cos_i = clamp(dot(v, h), 0.0, 1.0);
            let reflectance = fresnel_dielectric(cos_i, eta);
            var dir: vec3<f32>;
            if rand() < reflectance {
                dir = reflect(-v, h);
            } else if !s.solid {
                // A sheet: straight through, tinted.
                dir = ray.dir;
                throughput *= s.color;
            } else {
                dir = refract(-v, h, eta);
                if dot(dir, dir) < 0.5 {
                    dir = reflect(-v, h);
                } else {
                    throughput *= sqrt(s.color);
                }
            }
            specular = true;
            ray = Ray(offset(s.position, ng, dir), normalize(dir));
            continue;
        }

        // Light sampled toward the environment and the key light.
        let light = sample_light();
        if light.pdf > 0.0 && dot(light.dir, ng) > 0.0 {
            let e = eval_bsdf(m, s.color, n, v, light.dir);
            if e.pdf > 0.0 {
                let through = transmittance(offset(s.position, ng, light.dir), light.dir, INF);
                let w = power_heuristic(light.pdf, e.pdf);
                out.radiance += clamped(throughput * e.value * light.radiance * through * (w / light.pdf), bounce > 0u);
            }
        }

        let next = sample_bsdf(m, s.color, n, v);
        if next.pdf <= 0.0 || dot(next.dir, ng) <= 0.0 {
            break;
        }
        throughput *= next.weight;
        last_pdf = next.pdf;
        specular = false;
        ray = Ray(offset(s.position, ng, next.dir), next.dir);
        if bounce >= 3u {
            let keep = clamp(max(throughput.x, max(throughput.y, throughput.z)), 0.05, 0.95);
            if rand() > keep {
                break;
            }
            throughput /= keep;
        }
    }
    if !guides {
        out.albedo = vec3(1.0);
    }
    return out;
}

@compute @workgroup_size(8, 8)
fn trace(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = id.x;
    let y = id.y + p.size.z;
    if x >= p.size.x || y >= p.size.w {
        return;
    }
    let index = y * p.size.x + x;
    var sum = vec4(0.0);
    var albedo = vec4(0.0);
    var normal = vec4(0.0);
    for (var k = 0u; k < p.frame.y; k++) {
        let sample_index = p.frame.x + k;
        rng = pcg(x ^ pcg(y ^ pcg(sample_index ^ pcg(p.frame.z))));
        let s = trace_path(vec2(x, y), sample_index);
        sum += vec4(s.radiance, s.alpha);
        let lum = luminance(s.radiance);
        albedo += vec4(s.albedo, lum * lum);
        normal += vec4(s.normal, s.depth);
    }
    accum[index] += sum;
    guide_albedo[index] += albedo;
    guide_normal[index] += normal;
}
