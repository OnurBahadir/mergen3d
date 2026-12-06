// Composites the translucent layers (mesh.wgsl) over the lit image: the
// weighted average of their colors, covering 1 − Π(1 − opacity). The
// target's alpha (the temporal restart flag) is kept by the blend state.

@group(0) @binding(1) var accum_tex: texture_2d<f32>;
@group(0) @binding(2) var reveal_tex: texture_2d<f32>;

@fragment
fn fs_oit_composite(in: ScreenIn) -> @location(0) vec4<f32> {
    let px = vec2<i32>(in.pos.xy);
    let reveal = textureLoad(reveal_tex, px, 0).r;
    if reveal >= 1.0 {
        discard;
    }
    let accum = textureLoad(accum_tex, px, 0);
    return vec4(accum.rgb / clamp(accum.a, 1e-4, 5e4), 1.0 - reveal);
}
