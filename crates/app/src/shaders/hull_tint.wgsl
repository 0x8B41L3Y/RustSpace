// Opaque vertex-colored hull material with crisp additive/lerp hit-flash and status tinting.
// Self-contained WGSL for Bevy 0.20.1 Mesh2d (`MATERIAL_2D_BIND_GROUP_INDEX = 2`).

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
    @location(5) @interpolate(flat) instance_index: u32,
};

struct HullTintUniforms {
    // Linear HDR target tint color (xyz = linear RGB, w = unused)
    tint_color: vec4<f32>,
    // x = mix_strength (0..1), y = additive_lift, z = reserved, w = reserved
    params: vec4<f32>,
};

@group(2) @binding(0) var<uniform> u: HullTintUniforms;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let mix_strength = clamp(u.params.x, 0.0, 1.0);
    let lift = u.params.y;
    if (mix_strength <= 0.001 && lift <= 0.001) {
        return vec4<f32>(in.color.rgb, 1.0);
    }

    // Preserve subtle armor plate / bevel luminance variation without dimming dark hulls or blowing out neon trim.
    let luma = dot(in.color.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let detail_mod = clamp(0.78 + luma * 0.28, 0.78, 1.24);
    let base_clamped = min(in.color.rgb, vec3<f32>(4.2));
    let rgb = mix(base_clamped, u.tint_color.rgb * detail_mod, mix_strength)
        + u.tint_color.rgb * lift;
    return vec4<f32>(rgb, 1.0);
}
