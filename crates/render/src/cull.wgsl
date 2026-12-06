// Two-phase occlusion culling on the GPU (after Haar & Aaltonen, 2015).
//
// Phase 1 draws what was visible last frame. A depth pyramid (Hi-Z: the
// farthest depth of each 2^k × 2^k block) is built from that, and phase 2
// tests every atom and bond against it: what is visible now but was not
// drawn yet is drawn, and the visibility bits are updated for the next
// frame. Hidden interiors of large crystals then cost one compute thread
// per object instead of six vertices and their fragments.

// Six words per sphere and two indices per bond, as in geometry.wgsl.
@group(0) @binding(1) var<storage, read> spheres: array<u32>;
@group(0) @binding(2) var<storage, read> bonds: array<vec2<u32>>;
// Visible last frame: sphere bits, then bond bits from `bond_bit0`.
@group(0) @binding(3) var<storage, read_write> visible: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> sphere_list: array<u32>;
@group(0) @binding(5) var<storage, read_write> bond_list: array<u32>;
@group(0) @binding(6) var<storage, read_write> state: CullState;
@group(0) @binding(7) var<storage, read> hiz: array<f32>;
@group(0) @binding(8) var<uniform> params: CullParams;

struct CullState {
    // Spheres and bonds listed so far; the same after phase 1.
    counts: array<atomic<u32>, 4>,
    // Indirect draws: spheres and bonds of phase 1, then of phase 2.
    args: array<u32, 16>,
}

struct CullParams {
    sphere_count: u32,
    bond_count: u32,
    // Words of sphere bits before the bond bits.
    bond_word0: u32,
    // Workgroups along x of the dispatch.
    groups_x: u32,
    // 1 if spheres / bonds are drawn at all.
    draw_spheres: u32,
    draw_bonds: u32,
    hiz_levels: u32,
    // Extra screen margin in pixels (bond lines have no radius).
    margin_px: f32,
    // Per Hi-Z level k (index k - 1): offset into `hiz`, width, height.
    levels: array<vec4<u32>, 16>,
}

const SPHERE_WORDS: u32 = 6u;
const FLAG_HIDDEN: u32 = 0x40000000u;
const FLAG_ELLIPSOID: u32 = 0x20000000u;
const FLAG_FIXED_RADIUS: u32 = 0x10000000u;
const GROUP: u32 = 256u;

struct Bound {
    // View-space capsule (a sphere when a == b).
    a: vec3<f32>,
    b: vec3<f32>,
    r: f32,
    hidden: bool,
}

fn sphere_center(index: u32) -> vec3<f32> {
    let base = index * SPHERE_WORDS;
    return vec3(
        bitcast<f32>(spheres[base]),
        bitcast<f32>(spheres[base + 1u]),
        bitcast<f32>(spheres[base + 2u]),
    );
}

fn sphere_bound(index: u32) -> Bound {
    let base = index * SPHERE_WORDS;
    let c = (v.view * vec4(sphere_center(index), 1.0)).xyz;
    let flags = spheres[base + 5u];
    var r = bitcast<f32>(spheres[base + 3u]) * v.geometry.y;
    if v.geometry.z > 0.0 {
        r = v.geometry.z;
    }
    // Ellipsoids store the radius of the sphere around them, unscaled;
    // fixed radii are drawn as stored.
    if (flags & (FLAG_ELLIPSOID | FLAG_FIXED_RADIUS)) != 0u {
        r = bitcast<f32>(spheres[base + 3u]);
    }
    return Bound(c, c, r, (flags & FLAG_HIDDEN) != 0u);
}

fn bond_bound(index: u32) -> Bound {
    let ends = bonds[index];
    let a = (v.view * vec4(sphere_center(ends.x), 1.0)).xyz;
    let b = (v.view * vec4(sphere_center(ends.y), 1.0)).xyz;
    let flags = spheres[ends.x * SPHERE_WORDS + 5u] | spheres[ends.y * SPHERE_WORDS + 5u];
    return Bound(a, b, v.geometry.w, (flags & FLAG_HIDDEN) != 0u);
}

// Same test as `may_be_visible` in geometry.wgsl.
fn in_view(a: vec3<f32>, b: vec3<f32>, r: f32) -> bool {
    let widen = 1.0 + 4.0 * max(v.viewport.z, v.viewport.w);
    let tx = widen / abs(v.proj[0][0]);
    let ty = widen / abs(v.proj[1][1]);
    var da: vec4<f32>;
    var db: vec4<f32>;
    if is_orthographic() {
        da = vec4(a.x - tx, -a.x - tx, a.y - ty, -a.y - ty);
        db = vec4(b.x - tx, -b.x - tx, b.y - ty, -b.y - ty);
    } else {
        let nx = inverseSqrt(1.0 + tx * tx);
        let ny = inverseSqrt(1.0 + ty * ty);
        let ka = -a.z;
        let kb = -b.z;
        da = vec4((a.x - tx * ka) * nx, (-a.x - tx * ka) * nx, (a.y - ty * ka) * ny, (-a.y - ty * ka) * ny);
        db = vec4((b.x - tx * kb) * nx, (-b.x - tx * kb) * nx, (b.y - ty * kb) * ny, (-b.y - ty * kb) * ny);
    }
    if any(min(da, db) > vec4(r)) {
        return false;
    }
    return is_orthographic() || min(a.z, b.z) < r;
}

fn plane_to_pixels(q: vec2<f32>) -> vec2<f32> {
    var p: vec4<f32>;
    if is_orthographic() {
        p = v.proj * vec4(q, 0.0, 1.0);
    } else {
        p = v.proj * vec4(q, -1.0, 1.0);
    }
    let ndc = p.xy / p.w;
    return vec2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * v.viewport.xy;
}

fn hiz_at(level: u32, texel: vec2<u32>) -> f32 {
    let l = params.levels[level - 1u];
    let t = min(texel, vec2(l.y, l.z) - 1u);
    return hiz[l.x + t.y * l.y + t.x];
}

// True if the bound is certainly behind what phase 1 drew.
fn occluded(bound: Bound) -> bool {
    if params.hiz_levels == 0u {
        return false;
    }
    var lo: vec2<f32>;
    var hi: vec2<f32>;
    if is_orthographic() {
        lo = min(bound.a.xy, bound.b.xy) - bound.r;
        hi = max(bound.a.xy, bound.b.xy) + bound.r;
    } else {
        let da = -bound.a.z;
        let db = -bound.b.z;
        let dmin = min(da, db);
        if dmin - bound.r <= 2.0 * v.extra.w {
            return false;
        }
        let qa = bound.a.xy / da;
        let qb = bound.b.xy / db;
        let rho = bound.r * max(length(bound.a), length(bound.b)) / (dmin * (dmin - bound.r));
        lo = min(qa, qb) - rho;
        hi = max(qa, qb) + rho;
    }
    let p0 = plane_to_pixels(lo);
    let p1 = plane_to_pixels(hi);
    let margin = 1.0 + params.margin_px;
    let size = v.viewport.xy;
    let mn = clamp(min(p0, p1) - margin, vec2(0.0), size - 1.0);
    let mx = clamp(max(p0, p1) + margin, vec2(0.0), size - 1.0);
    let extent = max(mx.x - mn.x, mx.y - mn.y);
    // At level k a texel spans 2^k pixels, so the box covers at most 2×2.
    let level = clamp(u32(ceil(log2(max(extent, 1.0)))), 1u, params.hiz_levels);
    let t0 = vec2<u32>(mn) >> vec2(level);
    let t1 = vec2<u32>(mx) >> vec2(level);
    let farthest = min(
        min(hiz_at(level, t0), hiz_at(level, vec2(t1.x, t0.y))),
        min(hiz_at(level, vec2(t0.x, t1.y)), hiz_at(level, t1)),
    );
    // Reversed Z: nearer is larger. Hidden if even the nearest point of the
    // bound lies behind the farthest depth drawn over its box.
    let front = max(bound.a.z, bound.b.z) + bound.r;
    var depth = 1.0;
    if is_orthographic() || front < -v.extra.w {
        depth = depth_of(vec3(0.0, 0.0, front));
    }
    return depth < farthest;
}

fn bit_get(bit: u32) -> bool {
    return (atomicLoad(&visible[bit >> 5u]) & (1u << (bit & 31u))) != 0u;
}

fn bit_set(bit: u32, on: bool) {
    let mask = 1u << (bit & 31u);
    if on {
        atomicOr(&visible[bit >> 5u], mask);
    } else {
        atomicAnd(&visible[bit >> 5u], ~mask);
    }
}

var<workgroup> group_counts: array<atomic<u32>, 2>;
var<workgroup> group_base: array<u32, 2>;

// Appends `index` to the sphere (kind 0) or bond (kind 1) list if `keep`,
// with one global atomic per workgroup. Every thread must call it.
fn append(kind: u32, keep: bool, index: u32, local: u32) {
    var slot = 0u;
    if keep {
        slot = atomicAdd(&group_counts[kind], 1u);
    }
    workgroupBarrier();
    if local == 0u {
        let n = atomicLoad(&group_counts[kind]);
        group_base[kind] = atomicAdd(&state.counts[kind], n);
    }
    let base = workgroupUniformLoad(&group_base[kind]);
    if keep {
        if kind == 0u {
            sphere_list[base + slot] = index;
        } else {
            bond_list[base + slot] = index;
        }
    }
}

struct Item {
    kind: u32,
    index: u32,
    bit: u32,
    valid: bool,
}

fn item(gid: vec3<u32>) -> Item {
    let i = gid.y * params.groups_x * GROUP + gid.x;
    if i < params.sphere_count {
        return Item(0u, i, i, params.draw_spheres != 0u);
    }
    let j = i - params.sphere_count;
    return Item(1u, j, params.bond_word0 * 32u + j, j < params.bond_count && params.draw_bonds != 0u);
}

fn bound_of(it: Item) -> Bound {
    if it.kind == 0u {
        return sphere_bound(it.index);
    }
    return bond_bound(it.index);
}

@compute @workgroup_size(256)
fn cull_first(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) local: u32) {
    let it = item(gid);
    var keep = false;
    if it.valid && bit_get(it.bit) {
        let bound = bound_of(it);
        keep = !bound.hidden && in_view(bound.a, bound.b, bound.r);
    }
    append(0u, keep && it.kind == 0u, it.index, local);
    append(1u, keep && it.kind == 1u, it.index, local);
}

@compute @workgroup_size(256)
fn cull_second(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) local: u32) {
    let it = item(gid);
    var keep = false;
    if it.valid {
        let bound = bound_of(it);
        let seen = !bound.hidden && in_view(bound.a, bound.b, bound.r) && !occluded(bound);
        // Drawn in phase 1 if it was visible and is in view: not again.
        keep = seen && !bit_get(it.bit);
        bit_set(it.bit, seen);
    }
    append(0u, keep && it.kind == 0u, it.index, local);
    append(1u, keep && it.kind == 1u, it.index, local);
}

@compute @workgroup_size(1)
fn args_first() {
    let spheres_drawn = atomicLoad(&state.counts[0]);
    let bonds_drawn = atomicLoad(&state.counts[1]);
    atomicStore(&state.counts[2], spheres_drawn);
    atomicStore(&state.counts[3], bonds_drawn);
    state.args[0] = 6u * spheres_drawn;
    state.args[1] = 1u;
    state.args[2] = 0u;
    state.args[3] = 0u;
    state.args[4] = 6u * bonds_drawn;
    state.args[5] = 1u;
    state.args[6] = 0u;
    state.args[7] = 0u;
}

@compute @workgroup_size(1)
fn args_second() {
    let spheres_first = atomicLoad(&state.counts[2]);
    let bonds_first = atomicLoad(&state.counts[3]);
    state.args[8] = 6u * (atomicLoad(&state.counts[0]) - spheres_first);
    state.args[9] = 1u;
    state.args[10] = 6u * spheres_first;
    state.args[11] = 0u;
    state.args[12] = 6u * (atomicLoad(&state.counts[1]) - bonds_first);
    state.args[13] = 1u;
    state.args[14] = 6u * bonds_first;
    state.args[15] = 0u;
}
