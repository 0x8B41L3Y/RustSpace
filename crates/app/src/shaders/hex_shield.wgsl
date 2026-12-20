// Animated translucent Fresnel honeycomb energy shield shader with directional impact flare.
// Self-contained WGSL for Bevy 0.20.1 Mesh2d (`MATERIAL_2D_BIND_GROUP_INDEX = 2`).

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) @interpolate(flat) instance_index: u32,
};

struct HexShieldUniforms {
    // x = elapsed_secs, y = shield_ratio (0..1), z = hit_flare (0..1), w = hex_scale
    time_and_params: vec4<f32>,
    // xy = normalized impact direction in quad space, z = fresnel_power, w = base_alpha
    hit_dir_and_style: vec4<f32>,
    shield_color: vec4<f32>,
};

@group(2) @binding(0) var<uniform> u: HexShieldUniforms;

fn hex_edge_dist(p: vec2<f32>) -> f32 {
    let r = vec2<f32>(1.0, 1.7320508);
    let h = r * 0.5;
    let a = (p - r * floor(p / r)) - h;
    let q = p - h;
    let b = (q - r * floor(q / r)) - h;
    let gv = select(b, a, dot(a, a) < dot(b, b));
    let x = abs(gv.x);
    let y = abs(gv.y);
    return max(x * 0.8660254 + y * 0.5, y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let t = u.time_and_params.x;
    let shield_ratio = clamp(u.time_and_params.y, 0.0, 1.0);
    let hit_flare = clamp(u.time_and_params.z, 0.0, 1.0);
    let hex_scale = u.time_and_params.w;

    let hit_dir_raw = u.hit_dir_and_style.xy;
    let hit_dir_len = length(hit_dir_raw);
    let hit_dir = select(vec2<f32>(1.0, 0.0), hit_dir_raw / hit_dir_len, hit_dir_len > 0.001);
    let fresnel_power = u.hit_dir_and_style.z;
    let base_alpha = u.hit_dir_and_style.w;

    // Flip UV Y into Y-up local quad space matching Bevy 2D world/entity coordinates.
    let p = vec2<f32>(in.uv.x - 0.5, 0.5 - in.uv.y) * 2.0;
    let r = length(p);
    if (r >= 1.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }

    // Subtle spherical dome distortion before evaluating the scrolling hexagonal lattice.
    let z = sqrt(max(1.0 - r * r, 0.0));
    let dome_uv = p * (1.0 / (0.68 + 0.52 * z));
    let hex_p = dome_uv * hex_scale + vec2<f32>(t * 0.22, -t * 0.14);
    let hd = hex_edge_dist(hex_p);
    let hex_line = smoothstep(0.41, 0.49, hd);

    // Clean translucent interior with glowing Fresnel outer rim.
    let fresnel = pow(clamp(r, 0.0, 1.0), fresnel_power);
    let rim_d = (r - 0.91) / 0.085;
    let rim_ring = exp(-(rim_d * rim_d));
    let outer_aa = 1.0 - smoothstep(0.94, 1.0, r);
    let shimmer = 0.88 + 0.12 * sin(t * 2.4 + r * 6.0);

    // Directional white-hot impact flare when `hit_flare > 0.0`.
    let dir = select(vec2<f32>(1.0, 0.0), p / r, r > 0.001);
    let angular_prox = pow(max(dot(dir, hit_dir), 0.0), 3.5);
    let flare = hit_flare * (0.28 + 0.92 * angular_prox);

    let pattern = (fresnel * 0.82 + hex_line * (0.14 + 0.62 * fresnel + flare * 0.85) + rim_ring * 0.65) * shimmer;
    var rgb = u.shield_color.rgb * (0.58 + pattern * 0.92);
    rgb += vec3<f32>(2.8, 3.0, 3.4) * (flare * (0.55 + hex_line * 0.85 + rim_ring * 0.65));

    let strength = 0.38 + 0.62 * shield_ratio;
    let alpha = clamp((pattern * base_alpha * strength + flare * 0.55) * outer_aa, 0.0, 0.96);

    return vec4<f32>(rgb, alpha);
}
