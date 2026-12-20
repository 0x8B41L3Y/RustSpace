// Procedural 4-sector nebula, accretion vortex, and hexagonal energy-lattice backdrop shader.
// Self-contained WGSL for Bevy 0.20.1 Mesh2d (`MATERIAL_2D_BIND_GROUP_INDEX = 2`).

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) @interpolate(flat) instance_index: u32,
};

struct NebulaUniforms {
    // x = elapsed_secs, y = sector_id (0..3), z = detail_level (0 = Simplified, 1 = Full), w = camera_scale
    time_and_mode: vec4<f32>,
    // xy = camera_world_pos, zw = sector_size
    camera_and_sector: vec4<f32>,
    color_primary: vec4<f32>,
    color_secondary: vec4<f32>,
    color_accent: vec4<f32>,
};

@group(2) @binding(0) var<uniform> u: NebulaUniforms;

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

fn fbm(p_in: vec2<f32>, octaves: i32) -> f32 {
    var p = p_in;
    var value = 0.0;
    var amp = 0.52;
    let rot = mat2x2<f32>(0.80, -0.60, 0.60, 0.80);
    for (var i = 0; i < 4; i = i + 1) {
        if (i >= octaves) {
            break;
        }
        value += amp * noise2(p);
        p = rot * p * 2.03 + vec2<f32>(17.1, 31.7);
        amp *= 0.50;
    }
    return value;
}

fn hex_grid_dist(p: vec2<f32>) -> f32 {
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
    let t = u.time_and_mode.x;
    let sector_id = u.time_and_mode.y;
    let octaves = select(2, 4, u.time_and_mode.z >= 0.5);
    let cam_pos = u.camera_and_sector.xy;
    let sector_center = u.camera_and_sector.zw * 0.5;

    // Seamless 0.12x parallax world-space coordinates (zoom- and aspect-invariant)
    let world_xy = in.world_position.xy;
    let parallax_xy = (world_xy - cam_pos) + cam_pos * 0.12;
    let uv_n = parallax_xy * 0.00145;

    var col = u.color_primary.rgb * 0.16;

    if (sector_id < 0.5) {
        // Frontier Bay: Deep cosmic navy-cyan layered nebula clouds & soft teal wisps
        let n1 = fbm(uv_n + vec2<f32>(t * 0.012, -t * 0.008), octaves);
        let n2 = fbm(uv_n * 1.9 + vec2<f32>(-t * 0.016, t * 0.010) + vec2<f32>(n1 * 0.8, 0.0), octaves);
        let cloud = smoothstep(0.28, 0.84, n1);
        let wisp = smoothstep(0.46, 0.88, n2);
        col += u.color_primary.rgb * (cloud * 0.55);
        col += u.color_secondary.rgb * (wisp * 0.42);
        col += u.color_accent.rgb * pow(max(n1 * n2, 0.0), 2.1) * 0.55;
    } else if (sector_id < 1.5) {
        // Amber Belt: Warm golden-rust mineral dust lanes & drifting amber haze bands
        let lane_uv = vec2<f32>(uv_n.x * 0.72 + uv_n.y * 0.32, uv_n.y * 1.35 - uv_n.x * 0.28);
        let n1 = fbm(lane_uv + vec2<f32>(t * 0.014, t * 0.006), octaves);
        let band = 0.5 + 0.5 * sin(lane_uv.y * 3.2 + n1 * 4.2 + t * 0.08);
        let dust = fbm(lane_uv * 2.1 + vec2<f32>(-t * 0.018, 0.0), octaves);
        col += u.color_primary.rgb * (0.35 + 0.55 * n1);
        col += u.color_secondary.rgb * (band * 0.42 * smoothstep(0.25, 0.85, n1));
        col += u.color_accent.rgb * (smoothstep(0.50, 0.90, dust) * 0.45);
    } else if (sector_id < 2.5) {
        // Crimson Rift: Deep violet-crimson void + swirling accretion vortex on sector center
        let n_bg = fbm(uv_n * 1.15 + vec2<f32>(t * 0.010, -t * 0.014), octaves);
        col += u.color_primary.rgb * (0.28 + 0.48 * n_bg);

        let d = (world_xy - sector_center) * 0.0011;
        let dist = length(d);
        let angle = atan2(d.y, d.x);
        let swirl = angle + 2.6 / (dist + 0.32) - t * 0.35;
        let arms = 0.5 + 0.5 * sin(swirl * 3.0 + n_bg * 2.8);
        let ring_d = (dist - 0.52) / 0.24;
        let ring = exp(-(ring_d * ring_d));
        let lens_d = (dist - 0.28) / 0.11;
        let lens = exp(-(lens_d * lens_d));
        let core_void = smoothstep(0.14, 0.34, dist);

        col += u.color_secondary.rgb * (ring * (0.38 + 0.52 * arms));
        col += u.color_accent.rgb * (lens * 0.58 + smoothstep(0.55, 0.90, n_bg) * 0.18);
        col *= mix(0.22, 1.0, core_void);
    } else {
        // Defense Gate: Deep indigo-gold space + pulsing hex energy lattice & harmonic rings
        let n_bg = fbm(uv_n + vec2<f32>(t * 0.008, t * 0.008), octaves);
        col += u.color_primary.rgb * (0.32 + 0.45 * n_bg);

        let hex_p = parallax_xy * 0.0042;
        let hd = hex_grid_dist(hex_p);
        let hex_line = smoothstep(0.455, 0.495, hd);
        let hex_pulse = 0.55 + 0.45 * sin(t * 1.15 - length(world_xy - sector_center) * 0.0032);
        col += u.color_secondary.rgb * (hex_line * 0.24 * hex_pulse);

        let dist = length(world_xy - sector_center) * 0.0011;
        let wave = 0.5 + 0.5 * sin(dist * 12.0 - t * 1.4);
        let halo = exp(-dist * 1.35);
        col += u.color_accent.rgb * (halo * (0.14 + 0.22 * wave));
    }

    // Clamp well below HDR bloom threshold so ships, lasers, and HUD stay razor-sharp.
    let safe_rgb = clamp(col, vec3<f32>(0.0), vec3<f32>(0.58));
    return vec4<f32>(safe_rgb, 1.0);
}
