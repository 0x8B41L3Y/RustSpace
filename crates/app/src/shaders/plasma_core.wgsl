// Animated plasma reactor core and swirling jump-gate portal vortex shader.
// Self-contained WGSL for Bevy 0.20.1 Mesh2d (`MATERIAL_2D_BIND_GROUP_INDEX = 2`).

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) @interpolate(flat) instance_index: u32,
};

struct PlasmaCoreUniforms {
    // x = elapsed_secs, y = swirl_speed, z = mode (0 = reactor orb, 1 = portal vortex), w = hdr_intensity
    params: vec4<f32>,
    core_color: vec4<f32>,
    rim_color: vec4<f32>,
};

@group(2) @binding(0) var<uniform> u: PlasmaCoreUniforms;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = u.params.x;
    let speed = u.params.y;
    let mode = u.params.z;
    let intensity = u.params.w;

    let centered = in.uv - vec2<f32>(0.5, 0.5);
    let r = length(centered) * 2.0; // 0 at center, 1 at inscribed circle edge
    if (r >= 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    let angle = atan2(centered.y, centered.x);
    let edge_fade = 1.0 - smoothstep(0.62, 1.0, r);

    var rgb = vec3<f32>(0.0);
    var alpha = 0.0;

    if (mode < 0.5) {
        // Mode 0: Pulsing plasma reactor orb with bright white-hot nucleus & glowing rim
        let fil_a = 0.5 + 0.5 * sin(angle * 4.0 + r * 7.5 - t * speed * 2.2);
        let fil_b = 0.5 + 0.5 * cos(angle * 6.0 - r * 5.0 + t * speed * 1.6);
        let plasma = mix(fil_a, fil_b, 0.5);
        let pulse = 0.88 + 0.12 * sin(t * speed * 3.1);

        let nucleus = exp(-r * r * 7.5);
        let rim_d = (r - 0.68) / 0.16;
        let rim = exp(-(rim_d * rim_d));
        let body = 1.0 - smoothstep(0.20, 1.0, r);

        rgb = mix(u.rim_color.rgb, u.core_color.rgb, clamp(nucleus * 1.15 + plasma * 0.45, 0.0, 1.0));
        rgb += vec3<f32>(1.0, 0.98, 0.95) * (nucleus * 0.85);
        rgb *= (body * 0.62 + rim * 0.72 + nucleus * 0.90) * pulse * intensity;
        alpha = clamp((body * 0.72 + rim * 0.52) * edge_fade, 0.0, 1.0);
    } else {
        // Mode 1: Swirling logarithmic spiral jump-gate vortex
        let safe_r = max(r, 0.035);
        let spiral = angle + log(safe_r) * 3.8 - t * speed * 2.4;
        let arm_a = pow(max(0.5 + 0.5 * sin(spiral * 3.0), 0.0), 1.8);
        let arm_b = pow(max(0.5 + 0.5 * cos(spiral * 5.0 + t * speed * 1.3), 0.0), 2.2);
        let arms = clamp(arm_a * 0.75 + arm_b * 0.45, 0.0, 1.0);

        let event_horizon = smoothstep(0.10, 0.36, r);
        let rim_d = (r - 0.76) / 0.13;
        let rim = exp(-(rim_d * rim_d));
        let shimmer = 0.90 + 0.10 * sin(r * 18.0 - t * speed * 4.5);

        rgb = mix(u.core_color.rgb, u.rim_color.rgb, smoothstep(0.20, 0.82, r));
        rgb *= (0.30 + arms * 1.05 + rim * 0.90) * shimmer * intensity;
        rgb *= mix(0.28, 1.0, event_horizon);
        alpha = clamp((0.36 + arms * 0.48 + rim * 0.55) * edge_fade, 0.0, 1.0);
    }

    return vec4<f32>(rgb, alpha);
}
