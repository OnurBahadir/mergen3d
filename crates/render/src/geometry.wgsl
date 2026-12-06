// Atoms, bonds and lines into the G-buffer; atoms and bonds also into the
// shadow map (same shaders, with `v` describing the key light).
//
// Atoms and bonds are ray-cast impostors: each is one quad (six vertices
// pulled from storage buffers by vertex index) that covers the exact shape,
// and the fragment shader intersects the pixel's ray with the true sphere or
// capsule and writes the true depth. Quads are built in the view plane
// z = -1, where projected segments stay straight, so one oriented rectangle
// covers a whole bond.

// Six words per sphere: x, y, z, radius (f32 bits), RGBA8 sRGB color, flags.
@group(0) @binding(1) var<storage, read> spheres: array<u32>;
// The two sphere indices of each bond.
@group(0) @binding(2) var<storage, read> bonds: array<vec2<u32>>;
// Pie tables of partly occupied sites: count, then (color, end fraction)
// pairs; and ellipsoids: M00 M11 M22 M01 M02 M12 (f32) of x M xᵀ = 1.
@group(0) @binding(3) var<storage, read> pies: array<u32>;
// Eight words per line: a.xyz, color, b.xyz, dash length in pixels (f32).
@group(0) @binding(4) var<storage, read> lines: array<u32>;
// Eight words per arrow: tail.xyz, color, tip.xyz, shaft radius (f32).
@group(0) @binding(8) var<storage, read> arrows: array<u32>;
// The atoms and bonds to draw, as listed by occlusion culling (cull.wgsl).
@group(0) @binding(5) var<storage, read> sphere_list: array<u32>;
@group(0) @binding(6) var<storage, read> bond_list: array<u32>;

const SPHERE_WORDS: u32 = 6u;
const FLAG_PIE: u32 = 0x80000000u;
const FLAG_HIDDEN: u32 = 0x40000000u;
const FLAG_ELLIPSOID: u32 = 0x20000000u;
const FLAG_FIXED_RADIUS: u32 = 0x10000000u;
const PIE_OFFSET: u32 = 0x00ffffffu;
const BOND_ID: u32 = 0x80000000u;
const SPHERE_ROUGHNESS: f32 = 0.32;
const BOND_ROUGHNESS: f32 = 0.4;
// Outside the clip volume: the rasterizer drops the whole quad.
const CULLED: vec4<f32> = vec4(2.0, 2.0, 2.0, 1.0);

struct Sphere {
    center: vec3<f32>,
    radius: f32,
    color: u32,
    flags: u32,
}

fn load_sphere(index: u32) -> Sphere {
    let base = index * SPHERE_WORDS;
    let center = vec3(
        bitcast<f32>(spheres[base]),
        bitcast<f32>(spheres[base + 1u]),
        bitcast<f32>(spheres[base + 2u]),
    );
    return Sphere(center, bitcast<f32>(spheres[base + 3u]), spheres[base + 4u], spheres[base + 5u]);
}

fn atom_radius(base: f32) -> f32 {
    if v.geometry.z > 0.0 {
        return v.geometry.z;
    }
    return base * v.geometry.y;
}

// Radius as drawn: ellipsoids keep the radius of the sphere around them,
// atoms of a phase drawn in its own style their fixed radius, other atoms
// take the style's size.
fn sphere_radius(s: Sphere) -> f32 {
    if (s.flags & (FLAG_ELLIPSOID | FLAG_FIXED_RADIUS)) != 0u {
        return s.radius;
    }
    return atom_radius(s.radius);
}

// Corner of a two-triangle quad: (-1,-1) (1,-1) (1,1) / (-1,-1) (1,1) (-1,1).
fn quad_corner(vertex: u32) -> vec2<f32> {
    let i = vertex % 6u;
    let x = select(-1.0, 1.0, i == 1u || i == 2u || i == 4u);
    let y = select(-1.0, 1.0, i == 2u || i == 4u || i == 5u);
    return vec2(x, y);
}

// Clip position of a point of the view plane (z = -1 for perspective) at
// depth `depth`. Fragments write their true depth, never nearer than this
// one, so the GPU can reject hidden fragments before shading them when
// conservative depth is available. w = 1 keeps view-plane interpolation
// linear.
fn plane_to_clip(q: vec2<f32>, depth: f32) -> vec4<f32> {
    var p: vec4<f32>;
    if is_orthographic() {
        p = v.proj * vec4(q, 0.0, 1.0);
    } else {
        p = v.proj * vec4(q, -1.0, 1.0);
    }
    return vec4(p.xy / p.w, depth, 1.0);
}

// Depth of the view plane z = `front`, the nearest any part of a shape gets.
fn front_depth(front: f32) -> f32 {
    if !is_orthographic() && front >= -v.extra.w {
        return 1.0;
    }
    return clamp(depth_of(vec3(0.0, 0.0, front)), 0.0, 1.0);
}

// Signed distances of a view-space point beyond the four side planes of the
// view volume (positive = outside), widened a little for the jitter.
fn side_distances(c: vec3<f32>) -> vec4<f32> {
    let widen = 1.0 + 4.0 * max(v.viewport.z, v.viewport.w);
    let tx = widen / abs(v.proj[0][0]);
    let ty = widen / abs(v.proj[1][1]);
    if is_orthographic() {
        return vec4(c.x - tx, -c.x - tx, c.y - ty, -c.y - ty);
    }
    let depth = -c.z;
    let nx = inverseSqrt(1.0 + tx * tx);
    let ny = inverseSqrt(1.0 + ty * ty);
    return vec4(
        (c.x - tx * depth) * nx,
        (-c.x - tx * depth) * nx,
        (c.y - ty * depth) * ny,
        (-c.y - ty * depth) * ny,
    );
}

// False when the capsule from `a` to `b` (a sphere when a == b) of radius `r`
// is certainly outside the view.
fn may_be_visible(a: vec3<f32>, b: vec3<f32>, r: f32) -> bool {
    let outside = min(side_distances(a), side_distances(b));
    if any(outside > vec4(r)) {
        return false;
    }
    return is_orthographic() || min(a.z, b.z) < r;
}

// Quad corner covering the capsule from `a` to `b` of radius `r`.
//
// In perspective, a sphere of radius r at view-space center c (depth
// D = -c.z > r) projects within r·|c| / (D·(D − r)) of c.xy / D on the plane
// z = -1. Along a segment |c| is largest and D smallest at an end, so one
// bound with those extremes holds for every sphere of the capsule.
fn cover_capsule(a: vec3<f32>, b: vec3<f32>, r: f32, corner: vec2<f32>) -> vec4<f32> {
    var qa = a.xy;
    var qb = b.xy;
    var rho = r;
    if !is_orthographic() {
        let da = -a.z;
        let db = -b.z;
        let dmin = min(da, db);
        if dmin - r <= 2.0 * v.extra.w {
            // Reaches the eye plane: unbounded on screen, cover the view.
            return vec4(corner, 1.0, 1.0);
        }
        qa = a.xy / da;
        qb = b.xy / db;
        rho = r * max(length(a), length(b)) / (dmin * (dmin - r));
    }
    let along = qb - qa;
    let len = length(along);
    let u = select(vec2(1.0, 0.0), along / len, len > rho * 1e-6);
    let w = vec2(-u.y, u.x);
    let end = select(qa - u * rho, qb + u * rho, corner.x > 0.0);
    return plane_to_clip(end + w * (corner.y * rho), front_depth(max(a.z, b.z) + r));
}

struct GBuffer {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) id: u32,
    @builtin(frag_depth) depth: f32,
}

struct DepthOnly {
    @builtin(frag_depth) depth: f32,
}

// ---------------------------------------------------------------- atoms ---

struct SphereOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) center: vec3<f32>,
    @location(1) @interpolate(flat) radius: f32,
    @location(2) @interpolate(flat) index: u32,
    @location(3) @interpolate(flat) color: u32,
    @location(4) @interpolate(flat) flags: u32,
    // Ellipsoids: the view-space M as diagonal (M00 M11 M22) and the rest
    // (M01 M02 M12).
    @location(5) @interpolate(flat) diagonal: vec3<f32>,
    @location(6) @interpolate(flat) off_diagonal: vec3<f32>,
}

// The ellipsoid's world matrix turned into view space: R M Rᵀ.
fn view_ellipsoid(offset: u32) -> mat3x3<f32> {
    let w = array<f32, 6>(
        bitcast<f32>(pies[offset]),
        bitcast<f32>(pies[offset + 1u]),
        bitcast<f32>(pies[offset + 2u]),
        bitcast<f32>(pies[offset + 3u]),
        bitcast<f32>(pies[offset + 4u]),
        bitcast<f32>(pies[offset + 5u]),
    );
    let m = mat3x3<f32>(vec3(w[0], w[3], w[4]), vec3(w[3], w[1], w[5]), vec3(w[4], w[5], w[2]));
    let r = mat3x3<f32>(v.view[0].xyz, v.view[1].xyz, v.view[2].xyz);
    return r * m * transpose(r);
}

@vertex
fn vs_sphere(@builtin(vertex_index) vertex: u32) -> SphereOut {
    let index = sphere_list[vertex / 6u];
    let s = load_sphere(index);
    var out: SphereOut;
    out.center = (v.view * vec4(s.center, 1.0)).xyz;
    out.radius = sphere_radius(s);
    out.index = index;
    out.color = s.color;
    out.flags = s.flags;
    out.diagonal = vec3(0.0);
    out.off_diagonal = vec3(0.0);
    if (s.flags & FLAG_ELLIPSOID) != 0u {
        let m = view_ellipsoid(s.flags & PIE_OFFSET);
        out.diagonal = vec3(m[0][0], m[1][1], m[2][2]);
        out.off_diagonal = vec3(m[0][1], m[0][2], m[1][2]);
    }
    out.pos = CULLED;
    let eye_inside = !is_orthographic() && dot(out.center, out.center) <= out.radius * out.radius;
    if (s.flags & FLAG_HIDDEN) != 0u || eye_inside
        || !may_be_visible(out.center, out.center, out.radius) {
        return out;
    }
    out.pos = cover_capsule(out.center, out.center, out.radius, quad_corner(vertex));
    return out;
}

// Distance along the ray to the front of the sphere, or -1 on a miss. The
// squared distance from the center to the ray is computed directly, not as
// a difference of large squares, so distant atoms keep clean edges.
fn hit_sphere(ray: Ray, center: vec3<f32>, radius: f32) -> f32 {
    let oc = ray.origin - center;
    let b = dot(oc, ray.dir);
    let perp = oc - b * ray.dir;
    let h = radius * radius - dot(perp, perp);
    if h < 0.0 {
        return -1.0;
    }
    return -b - sqrt(h);
}

// Distance along the ray to the front of the ellipsoid x M xᵀ = 1 around
// `center`, or -1 on a miss. Solved from the ray's point nearest the center,
// so distant atoms keep clean edges as with spheres.
fn hit_ellipsoid(ray: Ray, center: vec3<f32>, m: mat3x3<f32>) -> f32 {
    let t0 = dot(center - ray.origin, ray.dir);
    let oc = ray.origin + t0 * ray.dir - center;
    let md = m * ray.dir;
    let a = dot(ray.dir, md);
    let b = dot(oc, md);
    let c = dot(oc, m * oc) - 1.0;
    let h = b * b - a * c;
    if h < 0.0 || a <= 0.0 {
        return -1.0;
    }
    return t0 + (-b - sqrt(h)) / a;
}

fn ellipsoid_matrix(in: SphereOut) -> mat3x3<f32> {
    let d = in.diagonal;
    let o = in.off_diagonal;
    return mat3x3<f32>(vec3(d.x, o.x, o.y), vec3(o.x, d.y, o.z), vec3(o.y, o.z, d.z));
}

// Distance to the atom's surface along the ray, or -1 on a miss.
fn hit_atom(ray: Ray, in: SphereOut) -> f32 {
    if (in.flags & FLAG_ELLIPSOID) != 0u {
        return hit_ellipsoid(ray, in.center, ellipsoid_matrix(in));
    }
    return hit_sphere(ray, in.center, in.radius);
}

// Color of a pie sphere at view-space normal `n`: wedges around world z.
fn pie_color(offset: u32, n: vec3<f32>) -> u32 {
    let world = (v.inv_view * vec4(n, 0.0)).xyz;
    let f = atan2(world.y, world.x) / (2.0 * PI) + 0.5;
    let count = pies[offset];
    var color = pies[offset + 1u];
    for (var i = 0u; i < count; i++) {
        color = pies[offset + 1u + 2u * i];
        if f <= bitcast<f32>(pies[offset + 2u + 2u * i]) {
            break;
        }
    }
    return color;
}

@fragment /*conservative depth*/
fn fs_sphere(in: SphereOut) -> GBuffer {
    let ray = pixel_ray(in.pos.xy);
    let t = hit_atom(ray, in);
    if t < 0.0 {
        discard;
    }
    let hit = ray.origin + t * ray.dir;
    let depth = depth_of(hit);
    if depth > 1.0 {
        discard;
    }
    var n = (hit - in.center) / in.radius;
    if (in.flags & FLAG_ELLIPSOID) != 0u {
        n = normalize(ellipsoid_matrix(in) * (hit - in.center));
    }
    var color = in.color;
    if (in.flags & FLAG_PIE) != 0u {
        color = pie_color(in.flags & PIE_OFFSET, n);
    }
    var out: GBuffer;
    out.albedo = vec4(unpack_color(color), 1.0);
    out.normal = vec4(n, SPHERE_ROUGHNESS);
    out.id = in.index + 1u;
    out.depth = depth;
    return out;
}

@fragment /*conservative depth*/
fn fs_sphere_depth(in: SphereOut) -> DepthOnly {
    let ray = pixel_ray(in.pos.xy);
    let t = hit_atom(ray, in);
    if t < 0.0 {
        discard;
    }
    return DepthOnly(depth_of(ray.origin + t * ray.dir));
}

// ---------------------------------------------------------------- bonds ---

struct BondOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) a: vec3<f32>,
    @location(1) @interpolate(flat) b: vec3<f32>,
    @location(2) @interpolate(flat) colors: vec2<u32>,
    // Fraction along a → b where the color changes.
    @location(3) @interpolate(flat) split: f32,
    @location(4) @interpolate(flat) index: u32,
}

@vertex
fn vs_bond(@builtin(vertex_index) vertex: u32) -> BondOut {
    let index = bond_list[vertex / 6u];
    let ends = bonds[index];
    let sa = load_sphere(ends.x);
    let sb = load_sphere(ends.y);
    let r = v.geometry.w;
    var out: BondOut;
    out.a = (v.view * vec4(sa.center, 1.0)).xyz;
    out.b = (v.view * vec4(sb.center, 1.0)).xyz;
    out.colors = vec2(sa.color, sb.color);
    out.index = index;
    out.split = 0.5;
    out.pos = CULLED;
    if ((sa.flags | sb.flags) & FLAG_HIDDEN) != 0u || !may_be_visible(out.a, out.b, r) {
        return out;
    }
    let len = distance(out.a, out.b);
    if v.flags.x > 0.5 && len > 0.0 {
        // Equal visible lengths of both colors between the atom surfaces.
        let ra = sphere_radius(sa);
        let rb = sphere_radius(sb);
        out.split = clamp(0.5 * (ra + len - rb) / len, 0.0, 1.0);
    }
    out.pos = cover_capsule(out.a, out.b, r, quad_corner(vertex));
    return out;
}

struct CapsuleHit {
    // Distance along the ray, or -1 on a miss.
    t: f32,
    normal: vec3<f32>,
    // Position along the axis, 0 at a and 1 at b.
    along: f32,
}

// Front distance of a sphere at `oc` = origin − center, or a large value.
fn cap_distance(oc: vec3<f32>, dir: vec3<f32>, r: f32) -> f32 {
    let b = dot(oc, dir);
    let perp = oc - b * dir;
    let h = r * r - dot(perp, perp);
    return select(3.4e38, -b - sqrt(max(h, 0.0)), h >= 0.0);
}

// Ray-capsule intersection after Inigo Quilez (MIT), with the ray restarted
// next to the bond so the quadratic stays well conditioned far from the eye.
fn hit_capsule(ray: Ray, pa: vec3<f32>, pb: vec3<f32>, r: f32) -> CapsuleHit {
    var out = CapsuleHit(-1.0, vec3(0.0), 0.0);
    let rd = ray.dir;
    let shift = dot(0.5 * (pa + pb) - ray.origin, rd);
    let ro = ray.origin + shift * rd;
    let ba = pb - pa;
    let oa = ro - pa;
    let baba = dot(ba, ba);
    let bard = dot(ba, rd);
    let baoa = dot(ba, oa);
    let rdoa = dot(rd, oa);
    let oaoa = dot(oa, oa);
    let a = baba - bard * bard;
    let b = baba * rdoa - baoa * bard;
    let c = baba * oaoa - baoa * baoa - r * r * baba;
    let h = b * b - a * c;
    if h < 0.0 {
        // Misses the infinite cylinder, so the whole capsule.
        return out;
    }
    if a > 1e-6 * baba {
        let t = (-b - sqrt(h)) / a;
        let y = baoa + t * bard;
        if y > 0.0 && y < baba {
            let p = oa + t * rd;
            out.t = t + shift;
            out.normal = (p - ba * (y / baba)) / r;
            out.along = y / baba;
            return out;
        }
    }
    // The nearer of the two end caps.
    let ta = cap_distance(oa, rd, r);
    let tb = cap_distance(ro - pb, rd, r);
    let t = min(ta, tb);
    if t > 3e38 {
        return out;
    }
    let at_b = tb < ta;
    let end = select(oa, ro - pb, at_b);
    out.t = t + shift;
    out.normal = (end + t * rd) / r;
    out.along = select(0.0, 1.0, at_b);
    return out;
}

@fragment /*conservative depth*/
fn fs_bond(in: BondOut) -> GBuffer {
    let ray = pixel_ray(in.pos.xy);
    let hit = hit_capsule(ray, in.a, in.b, v.geometry.w);
    if hit.t < 0.0 {
        discard;
    }
    let p = ray.origin + hit.t * ray.dir;
    let depth = depth_of(p);
    if depth > 1.0 {
        discard;
    }
    let color = select(in.colors.x, in.colors.y, hit.along > in.split);
    var out: GBuffer;
    out.albedo = vec4(unpack_color(color), 1.0);
    out.normal = vec4(hit.normal, BOND_ROUGHNESS);
    out.id = BOND_ID | in.index;
    out.depth = depth;
    return out;
}

@fragment /*conservative depth*/
fn fs_bond_depth(in: BondOut) -> DepthOnly {
    let ray = pixel_ray(in.pos.xy);
    let hit = hit_capsule(ray, in.a, in.b, v.geometry.w);
    if hit.t < 0.0 {
        discard;
    }
    return DepthOnly(depth_of(ray.origin + hit.t * ray.dir));
}

// ---------------------------------------------------------------- lines ---

struct LineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) color: u32,
    // Pixels along the line from its first end.
    @location(1) @interpolate(linear) along: f32,
    @location(2) @interpolate(flat) dash: f32,
}

struct Flat {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) id: u32,
}

fn line_point(base: u32) -> vec3<f32> {
    let world = vec3(
        bitcast<f32>(lines[base]),
        bitcast<f32>(lines[base + 1u]),
        bitcast<f32>(lines[base + 2u]),
    );
    return (v.view * vec4(world, 1.0)).xyz;
}

// Screen-space lines of constant pixel width (unit cell edges, axes).
@vertex
fn vs_line(@builtin(vertex_index) vertex: u32) -> LineOut {
    let base = (vertex / 6u) * 8u;
    var out: LineOut;
    out.color = lines[base + 3u];
    out.dash = bitcast<f32>(lines[base + 7u]);
    let corner = line_quad(line_point(base), line_point(base + 4u), vertex);
    out.pos = corner.pos;
    out.along = corner.along;
    return out;
}

// Bonds as lines between atom centers (wireframe style): the same quads
// as `vs_line`, with each half in its atom's color.
struct BondLineOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) colors: vec2<u32>,
    @location(1) along: f32,
    @location(2) @interpolate(flat) index: u32,
}

struct LineCorner {
    pos: vec4<f32>,
    // Pixels from the first end along the line.
    along: f32,
}

fn line_quad(a_in: vec3<f32>, b_in: vec3<f32>, vertex: u32) -> LineCorner {
    var a = a_in;
    var b = b_in;
    if !is_orthographic() {
        // Clip to the near plane before projecting.
        let near = -1.01 * v.extra.w;
        if a.z > near && b.z > near {
            return LineCorner(CULLED, 0.0);
        }
        if a.z > near {
            a = mix(a, b, (a.z - near) / (a.z - b.z));
        } else if b.z > near {
            b = mix(b, a, (b.z - near) / (b.z - a.z));
        }
    }
    let ca = v.proj * vec4(a, 1.0);
    let cb = v.proj * vec4(b, 1.0);
    let half_px = 0.5 * v.viewport.xy;
    let sa = ca.xy / ca.w * half_px;
    let sb = cb.xy / cb.w * half_px;
    let along = sb - sa;
    let len = length(along);
    let u = select(vec2(1.0, 0.0), along / len, len > 1e-4);
    let n = vec2(-u.y, u.x);
    let corner = quad_corner(vertex);
    let end = select(ca, cb, corner.x > 0.0);
    // Half the width sideways, and as much past each end for square caps.
    let offset_px = (n * corner.y + u * corner.x) * (0.5 * v.extra.y);
    let ndc = end.xy / end.w + offset_px / half_px;
    let distance = select(0.0, len, corner.x > 0.0) + corner.x * 0.5 * v.extra.y;
    return LineCorner(vec4(ndc * end.w, end.z, end.w), distance);
}

@vertex
fn vs_bond_line(@builtin(vertex_index) vertex: u32) -> BondLineOut {
    let index = bond_list[vertex / 6u];
    let ends = bonds[index];
    let sa = load_sphere(ends.x);
    let sb = load_sphere(ends.y);
    var out: BondLineOut;
    out.colors = vec2(sa.color, sb.color);
    out.index = index;
    out.along = select(0.0, 1.0, quad_corner(vertex).x > 0.0);
    out.pos = CULLED;
    if ((sa.flags | sb.flags) & FLAG_HIDDEN) != 0u {
        return out;
    }
    let a = (v.view * vec4(sa.center, 1.0)).xyz;
    let b = (v.view * vec4(sb.center, 1.0)).xyz;
    out.pos = line_quad(a, b, vertex).pos;
    return out;
}

@fragment
fn fs_bond_line(in: BondLineOut) -> Flat {
    let color = select(in.colors.x, in.colors.y, in.along > 0.5);
    return Flat(vec4(unpack_color(color), 0.0), vec4(0.0, 0.0, 1.0, 0.0), BOND_ID | in.index);
}

@fragment
fn fs_line(in: LineOut) -> Flat {
    // Dashes are in pixels: images rendered larger scale them (flags.y).
    let dash = in.dash * select(1.0, v.flags.y, v.flags.y > 0.0);
    if dash > 0.0 && fract(in.along / (2.0 * dash)) > 0.5 {
        discard;
    }
    // Albedo alpha 0 marks unlit pixels for the lighting pass; normal w 0
    // keeps them out of ambient occlusion.
    return Flat(vec4(unpack_color(in.color), 0.0), vec4(0.0, 0.0, 1.0, 0.0), 0u);
}

// --------------------------------------------------------------- arrows ---

const ARROW_WORDS: u32 = 8u;
const ARROW_ID: u32 = 0xc0000000u;
const ARROW_ROUGHNESS: f32 = 0.35;
// Head radius and longest head, in shaft radii; the head takes at most half
// of a short arrow.
const ARROW_HEAD_RADIUS: f32 = 2.2;
const ARROW_HEAD_LENGTH: f32 = 5.5;

struct ArrowOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) tail: vec3<f32>,
    @location(1) @interpolate(flat) tip: vec3<f32>,
    @location(2) @interpolate(flat) radius: f32,
    @location(3) @interpolate(flat) color: u32,
    @location(4) @interpolate(flat) index: u32,
}

fn arrow_point(base: u32) -> vec3<f32> {
    return vec3(
        bitcast<f32>(arrows[base]),
        bitcast<f32>(arrows[base + 1u]),
        bitcast<f32>(arrows[base + 2u]),
    );
}

@vertex
fn vs_arrow(@builtin(vertex_index) vertex: u32) -> ArrowOut {
    let index = vertex / 6u;
    let base = index * ARROW_WORDS;
    var out: ArrowOut;
    out.tail = (v.view * vec4(arrow_point(base), 1.0)).xyz;
    out.tip = (v.view * vec4(arrow_point(base + 4u), 1.0)).xyz;
    out.color = arrows[base + 3u];
    out.radius = bitcast<f32>(arrows[base + 7u]);
    out.index = index;
    out.pos = CULLED;
    let reach = ARROW_HEAD_RADIUS * out.radius;
    if out.radius <= 0.0 || !may_be_visible(out.tail, out.tip, reach) {
        return out;
    }
    out.pos = cover_capsule(out.tail, out.tip, reach, quad_corner(vertex));
    return out;
}

// A ray's hit: distance along it (MISS for none) and the surface normal.
struct Hit {
    t: f32,
    n: vec3<f32>,
}

const MISS: f32 = -1.0;

// Ray against the cylinder from `a` to `b` of radius `r`, with flat caps
// (after Quílez). The ray starts outside it. Rays along the axis, which the
// general case divides by zero for, enter through a cap.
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
            return Hit(MISS, vec3(0.0));
        }
        let cap = select(baba, 0.0, bard > 0.0);
        return Hit((cap - baoc) / bard, -sign(bard) * ba * inverseSqrt(baba));
    }
    let k1 = baba * dot(oc, rd) - baoc * bard;
    let k0 = baba * dot(oc, oc) - baoc * baoc - r * r * baba;
    var h = k1 * k1 - k2 * k0;
    if h < 0.0 {
        return Hit(MISS, vec3(0.0));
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
    return Hit(MISS, vec3(0.0));
}

// Ray against the cone from a base of radius `r` at `a` to its apex at `b`,
// base closed (after Quílez). The ray starts outside it.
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
        return Hit(MISS, vec3(0.0));
    }
    let t = (-k1 - sqrt(h)) / k2;
    let y = m1 + t * m2;
    if y < 0.0 || y > m0 || t < 0.0 {
        return Hit(MISS, vec3(0.0));
    }
    return Hit(t, normalize(m0 * (m0 * (oa + t * rd) + r * r * ba) - ba * hy * y));
}

// The nearer of shaft and head. The ray is restarted just outside the
// arrow's bounding sphere, so distant arrows keep clean edges.
fn hit_arrow(ray: Ray, in: ArrowOut) -> Hit {
    let axis = in.tip - in.tail;
    let len = max(length(axis), 1e-6);
    let head = min(ARROW_HEAD_LENGTH * in.radius, 0.5 * len);
    let neck = in.tip - axis * (head / len);
    let bound = 0.5 * len + ARROW_HEAD_RADIUS * in.radius;
    let t0 = dot(0.5 * (in.tail + in.tip) - ray.origin, ray.dir) - bound;
    let ro = ray.origin + t0 * ray.dir;
    var best = hit_cylinder(ro, ray.dir, in.tail, neck, in.radius);
    if best.t < 0.0 {
        best.t = MISS;
    }
    let cone = hit_cone(ro, ray.dir, neck, in.tip, ARROW_HEAD_RADIUS * in.radius);
    if cone.t >= 0.0 && (best.t < 0.0 || cone.t < best.t) {
        best = cone;
    }
    if best.t >= 0.0 {
        best.t += t0;
    }
    return best;
}

@fragment
fn fs_arrow(in: ArrowOut) -> GBuffer {
    let ray = pixel_ray(in.pos.xy);
    let hit = hit_arrow(ray, in);
    if hit.t == MISS {
        discard;
    }
    let p = ray.origin + hit.t * ray.dir;
    let depth = depth_of(p);
    if depth > 1.0 || depth < 0.0 {
        discard;
    }
    var out: GBuffer;
    out.albedo = vec4(unpack_color(in.color), 1.0);
    out.normal = vec4(normalize(hit.n), ARROW_ROUGHNESS);
    out.id = ARROW_ID | in.index;
    out.depth = depth;
    return out;
}

@fragment
fn fs_arrow_depth(in: ArrowOut) -> DepthOnly {
    let ray = pixel_ray(in.pos.xy);
    let hit = hit_arrow(ray, in);
    if hit.t == MISS {
        discard;
    }
    return DepthOnly(depth_of(ray.origin + hit.t * ray.dir));
}
