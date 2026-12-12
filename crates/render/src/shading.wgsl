// Surface shading shared by the lighting pass (G-buffer pixels) and the
// translucent mesh pass (forward shaded): the three lighting models, the
// procedural studio environment and AgX tone mapping. Uses only `v`.

const KEY_LIGHT: f32 = 3.3;
const SKY: vec3<f32> = vec3(0.30, 0.32, 0.36);
const FLOOR: vec3<f32> = vec3(0.07, 0.065, 0.06);
const FILL: vec3<f32> = vec3(0.10, 0.10, 0.10);

// ------------------------------------------------------- environment ---

// Studio environment radiance in view-space direction `d`.
fn environment(d: vec3<f32>) -> vec3<f32> {
    let up = smoothstep(-0.35, 0.65, d.y);
    return mix(FLOOR, SKY, up) + FILL * max(d.z, 0.0);
}

// Cosine-weighted irradiance / π of the environment around normal `n`.
fn irradiance(n: vec3<f32>) -> vec3<f32> {
    return mix(FLOOR, SKY, 0.5 + 0.5 * n.y) + FILL * (0.25 + 0.5 * max(n.z, 0.0));
}

// Split-sum environment BRDF, analytic fit by Karis (2014).
fn env_brdf(f0: f32, roughness: f32, n_dot_v: f32) -> f32 {
    let c0 = vec4(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * n_dot_v)) * r.x + r.y;
    let ab = vec2(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

// ------------------------------------------------------------ shading ---

fn realistic(base: vec3<f32>, n: vec3<f32>, view_vec: vec3<f32>, roughness: f32, ao: f32, lit: f32) -> vec3<f32> {
    let l = v.light_dir.xyz;
    let h = normalize(l + view_vec);
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_v = max(dot(n, view_vec), 1e-4);
    let n_dot_h = max(dot(n, h), 0.0);
    let v_dot_h = max(dot(view_vec, h), 0.0);
    let a = roughness * roughness;
    let a2 = a * a;
    let f0 = 0.04;
    // GGX distribution, height-correlated Smith visibility, Schlick Fresnel.
    let dd = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    let distribution = a2 / (PI * dd * dd);
    let vis = 0.5 / (n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2)
        + n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2) + 1e-6);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - v_dot_h, 5.0);
    let specular = distribution * vis * fresnel;
    let diffuse = base / PI * (1.0 - fresnel);
    let direct = (diffuse + vec3(specular)) * (KEY_LIGHT * n_dot_l * lit);

    let reflection = reflect(-view_vec, n);
    let env_specular = mix(environment(reflection), irradiance(reflection), roughness)
        * env_brdf(f0, roughness, n_dot_v);
    let ambient = (base * irradiance(n) * (1.0 - f0) + env_specular) * ao;
    return direct + ambient;
}

fn classic(base: vec3<f32>, n: vec3<f32>, view_vec: vec3<f32>, ao: f32, lit: f32) -> vec3<f32> {
    let l = v.light_dir.xyz;
    let diffuse = max(dot(n, l), 0.0) * lit;
    let h = normalize(l + view_vec);
    let specular = pow(max(dot(n, h), 0.0), 50.0) * 0.35 * lit;
    return base * (0.3 * ao + 0.75 * diffuse) + vec3(specular);
}

fn stylized(base: vec3<f32>, n: vec3<f32>, view_vec: vec3<f32>, ao: f32, lit: f32) -> vec3<f32> {
    let l = v.light_dir.xyz;
    let d = max(dot(n, l), 0.0) * lit;
    let tone = 0.58 + 0.27 * smoothstep(0.18, 0.22, d) + 0.15 * smoothstep(0.62, 0.66, d);
    let h = normalize(l + view_vec);
    let highlight = smoothstep(0.955, 0.962, dot(n, h)) * 0.4 * lit;
    return base * tone * mix(1.0, ao, 0.6) + vec3(highlight);
}

// Soft colors lightened toward white (in display terms), barely shaded.
fn pastel(base: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let l = v.light_dir.xyz;
    let light = 0.94 + 0.06 * max(dot(n, l), 0.0);
    let soft = mix(pow(base, vec3(1.0 / 2.2)), vec3(1.0), v.style.x);
    return pow(soft * light, vec3(2.2));
}

// ---------------------------------------------------------------- AgX ---
// AgX tone mapping, minimal fit by Benjamin Wrensch (iolite, MIT), with the
// "punchy" look. Input is linear scene light, output linear display light.

fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2
        + 0.1191 * x - 0.00232;
}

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
    // Punchy look (ASC CDL power and saturation).
    let luma = dot(x, vec3(0.2126, 0.7152, 0.0722));
    x = pow(max(x, vec3(0.0)), vec3(1.35));
    x = luma + 1.4 * (x - luma);
    x = outset * x;
    // The curve's output is display-encoded (2.2 gamma); return light.
    return pow(clamp(x, vec3(0.0), vec3(1.0)), vec3(2.2));
}

// Display-referred linear color of a surface in the current lighting mode.
fn shade_surface(base: vec3<f32>, n: vec3<f32>, view_vec: vec3<f32>, roughness: f32, ao: f32, lit: f32) -> vec3<f32> {
    let mode = u32(v.shading.x + 0.5);
    if mode == 0u {
        return agx(v.temporal.w * realistic(base, n, view_vec, roughness, ao, lit));
    }
    if mode == 1u {
        return clamp(classic(base, n, view_vec, ao, lit), vec3(0.0), vec3(1.0));
    }
    if mode == 3u {
        return clamp(pastel(base, n), vec3(0.0), vec3(1.0));
    }
    return clamp(stylized(base, n, view_vec, ao, lit), vec3(0.0), vec3(1.0));
}
