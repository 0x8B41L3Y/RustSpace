//! Multi-toned vertex-colored procedural meshes for all 8 alien classes (`+X` forward).

use std::f32::consts::{FRAC_PI_3, TAU};

use bevy::prelude::*;

use super::{ColorMeshBuilder, Z_ACCENT, Z_ARMOR, Z_BEVEL, Z_RECESS};

const RECESS: [f32; 4] = [0.04, 0.04, 0.06, 1.0];

/// Swarmer: dark burnt-umber dart with blazing orange-amber leading edges and glowing eye slit.
#[must_use]
pub fn build_swarmer_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.19, 0.10, 0.06, 1.0];
    let bevel = [0.34, 0.18, 0.09, 1.0];
    let neon = [3.4, 1.05, 0.25, 1.0];
    let eye = [4.2, 2.2, 0.55, 1.0];

    b.push_convex_poly(
        &[[18.0, 0.0], [-14.0, 12.0], [-8.0, 0.0], [-14.0, -12.0]],
        Z_ARMOR,
        armor,
    );
    b.push_convex_poly(
        &[[12.5, 0.0], [-7.5, 5.5], [-4.5, 0.0], [-7.5, -5.5]],
        Z_BEVEL,
        bevel,
    );
    b.push_strip([17.5, 0.0], [-13.5, 11.5], 1.1, Z_ACCENT, neon);
    b.push_strip([17.5, 0.0], [-13.5, -11.5], 1.1, Z_ACCENT, neon);
    b.push_strip([7.0, -3.2], [7.0, 3.2], 1.0, Z_ACCENT, eye);
    b.build()
}

/// Skirmisher: dark bronze twin-pronged interceptor with glowing gold inner jaw blades and spine core.
#[must_use]
pub fn build_skirmisher_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.20, 0.16, 0.07, 1.0];
    let bevel = [0.36, 0.28, 0.11, 1.0];
    let neon = [3.6, 2.7, 0.40, 1.0];
    let bright = [4.2, 3.5, 0.90, 1.0];

    b.push_tri([22.0, 10.0], [0.0, 16.0], [8.0, 4.0], Z_ARMOR, armor);
    b.push_tri([22.0, -10.0], [8.0, -4.0], [0.0, -16.0], Z_ARMOR, armor);
    b.push_convex_poly(
        &[
            [8.0, 4.0],
            [0.0, 16.0],
            [-20.0, 0.0],
            [0.0, -16.0],
            [8.0, -4.0],
        ],
        Z_ARMOR,
        armor,
    );

    b.push_convex_poly(
        &[
            [5.0, 2.5],
            [-2.0, 9.5],
            [-14.0, 0.0],
            [-2.0, -9.5],
            [5.0, -2.5],
        ],
        Z_BEVEL,
        bevel,
    );
    b.push_strip([21.5, 9.6], [8.2, 4.2], 1.15, Z_ACCENT, neon);
    b.push_strip([21.5, -9.6], [8.2, -4.2], 1.15, Z_ACCENT, neon);
    b.push_strip([4.0, 0.0], [-11.0, 0.0], 1.25, Z_ACCENT, bright);
    b.push_strip([0.0, 15.2], [-18.5, 0.8], 0.8, Z_ACCENT, neon);
    b.push_strip([0.0, -15.2], [-18.5, -0.8], 0.8, Z_ACCENT, neon);
    b.build()
}

/// Sniper: dark obsidian needle craft with glowing crimson rail barrel stripe and stabilizer fin tips.
#[must_use]
pub fn build_sniper_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.16, 0.07, 0.10, 1.0];
    let bevel = [0.30, 0.13, 0.17, 1.0];
    let neon = [3.8, 0.30, 0.55, 1.0];
    let bright = [4.4, 0.85, 0.95, 1.0];

    b.push_convex_poly(
        &[[30.0, 0.0], [-4.0, 6.0], [-14.0, 0.0], [-4.0, -6.0]],
        Z_ARMOR,
        armor,
    );
    b.push_tri([-4.0, 6.0], [-18.0, 14.0], [-14.0, 0.0], Z_ARMOR, armor);
    b.push_tri([-4.0, -6.0], [-14.0, 0.0], [-18.0, -14.0], Z_ARMOR, armor);

    b.push_convex_poly(
        &[[22.0, 0.0], [-3.0, 3.6], [-10.0, 0.0], [-3.0, -3.6]],
        Z_BEVEL,
        bevel,
    );
    b.push_strip([29.5, 0.0], [1.0, 0.0], 1.0, Z_ACCENT, bright);
    b.push_strip([-10.0, 9.5], [-17.8, 13.8], 1.15, Z_ACCENT, neon);
    b.push_strip([-10.0, -9.5], [-17.8, -13.8], 1.15, Z_ACCENT, neon);
    b.push_strip([-12.5, -3.5], [-12.5, 3.5], 0.9, Z_ACCENT, neon);
    b.build()
}

/// Juggernaut: heavy dark violet-slate hexagonal dreadnought, 6 beveled armor plates, recessed glowing magenta vents & HDR seams.
#[must_use]
pub fn build_juggernaut_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let r = 34.0_f32;
    let outer = [
        [r * 1.15, 0.0],
        [r * 0.55, r * 0.90],
        [-r * 0.60, r * 0.95],
        [-r, 0.0],
        [-r * 0.60, -r * 0.95],
        [r * 0.55, -r * 0.90],
    ];
    let armor = [0.14, 0.09, 0.19, 1.0];
    let bevel = [0.28, 0.18, 0.36, 1.0];
    let neon = [3.2, 0.45, 3.8, 1.0];
    let core = [4.0, 1.1, 4.4, 1.0];

    b.push_convex_poly(&outer, Z_ARMOR, armor);

    // 6 distinct beveled radial armor plates
    for i in 0..6 {
        let p0 = outer[i];
        let p1 = outer[(i + 1) % 6];
        let inset = 0.72_f32;
        let inner = 0.34_f32;
        b.push_quad(
            [p0[0] * inner, p0[1] * inner],
            [p0[0] * inset, p0[1] * inset],
            [p1[0] * inset, p1[1] * inset],
            [p1[0] * inner, p1[1] * inner],
            Z_BEVEL,
            bevel,
        );
        // HDR outer bevel seam
        b.push_strip(
            [p0[0] * 0.96, p0[1] * 0.96],
            [p1[0] * 0.96, p1[1] * 0.96],
            1.25,
            Z_ACCENT,
            neon,
        );
        // Radial reactor vent slit
        let mx = (p0[0] + p1[0]) * 0.28;
        let my = (p0[1] + p1[1]) * 0.28;
        let ox = (p0[0] + p1[0]) * 0.42;
        let oy = (p0[1] + p1[1]) * 0.42;
        b.push_strip([mx, my], [ox, oy], 1.7, Z_RECESS, RECESS);
        b.push_strip([mx, my], [ox, oy], 0.9, Z_ACCENT, neon);
    }

    // Recessed central reactor ring with glowing magenta core
    let core_ring: Vec<[f32; 2]> = (0..6)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_3;
            [a.cos() * 10.5, a.sin() * 10.5]
        })
        .collect();
    b.push_convex_poly(&core_ring, Z_RECESS, RECESS);
    let inner_core: Vec<[f32; 2]> = (0..6)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_3;
            [a.cos() * 6.5, a.sin() * 6.5]
        })
        .collect();
    b.push_gradient_poly([0.0, 0.0], core, &inner_core, neon, Z_ACCENT);

    b.build()
}

/// AegisWeaver: dark teal-slate hollow hexagonal ring with 6 glowing cyan-teal energy nodes.
#[must_use]
pub fn build_aegis_weaver_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.07, 0.19, 0.21, 1.0];
    let bevel = [0.16, 0.34, 0.36, 1.0];
    let neon = [0.30, 3.3, 3.1, 1.0];
    let bright = [1.4, 4.0, 3.8, 1.0];

    b.push_ring([0.0, 0.0], 14.0, 22.0, 6, Z_ARMOR, armor);
    b.push_ring([0.0, 0.0], 15.8, 20.2, 6, Z_BEVEL, bevel);
    for i in 0..6 {
        let a = (i as f32) * FRAC_PI_3;
        let (s, c) = a.sin_cos();
        let (cx, cy) = (c * 18.0, s * 18.0);
        let d = 3.0;
        b.push_gradient_poly(
            [cx, cy],
            bright,
            &[[cx + d, cy], [cx, cy + d], [cx - d, cy], [cx, cy - d]],
            neon,
            Z_ACCENT,
        );
    }
    b.build()
}

/// HiveCarrier: dark purple-charcoal mothership, beveled flight decks, recessed launch bays & magenta conduits.
#[must_use]
pub fn build_hive_carrier_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let hull = [
        [44.0, 0.0],
        [8.0, 26.0],
        [-22.0, 38.0],
        [-38.0, 16.0],
        [-28.0, 0.0],
        [-38.0, -16.0],
        [-22.0, -38.0],
        [8.0, -26.0],
    ];
    let armor = [0.14, 0.08, 0.17, 1.0];
    let bevel = [0.27, 0.16, 0.33, 1.0];
    let neon = [3.2, 0.45, 3.4, 1.0];
    let bright = [4.0, 1.1, 4.2, 1.0];

    b.push_convex_poly(&hull, Z_ARMOR, armor);

    // Beveled central spine flight deck
    let deck = [
        [34.0, 0.0],
        [10.0, 12.0],
        [-26.0, 12.0],
        [-26.0, -12.0],
        [10.0, -12.0],
    ];
    b.push_convex_poly(&deck, Z_BEVEL, bevel);

    // Recessed drone launch bays on port/starboard wings
    for sign in [-1.0_f32, 1.0_f32] {
        let ya = 17.0 * sign;
        let yb = 29.0 * sign;
        let (y0, y1) = (ya.min(yb), ya.max(yb));
        b.push_quad(
            [-25.0, y0],
            [-4.0, y0],
            [-4.0, y1],
            [-25.0, y1],
            Z_RECESS,
            RECESS,
        );
        b.push_strip(
            [-23.0, 23.0 * sign],
            [-6.0, 23.0 * sign],
            1.15,
            Z_ACCENT,
            neon,
        );
        // Leading wing edge conduit
        b.push_strip([43.0, 0.0], [8.0, 25.5 * sign], 1.35, Z_ACCENT, bright);
        b.push_strip(
            [8.0, 25.5 * sign],
            [-21.5, 37.2 * sign],
            1.25,
            Z_ACCENT,
            neon,
        );
    }

    // Central glowing conduit spine
    b.push_strip([28.0, 0.0], [-24.0, 0.0], 1.3, Z_ACCENT, neon);
    let core: Vec<[f32; 2]> = (0..6)
        .map(|i| {
            let a = (i as f32 / 6.0) * TAU;
            [a.cos() * 7.5, a.sin() * 7.5]
        })
        .collect();
    b.push_gradient_poly([0.0, 0.0], bright, &core, neon, Z_ACCENT);

    b.build()
}

/// Mite: dark carapace micro-dart with bright orange-red nose chevron.
#[must_use]
pub fn build_mite_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.20, 0.08, 0.06, 1.0];
    let neon = [3.8, 0.70, 0.25, 1.0];

    b.push_convex_poly(
        &[[10.0, 0.0], [-7.5, 6.0], [-4.0, 0.0], [-7.5, -6.0]],
        Z_ARMOR,
        armor,
    );
    b.push_strip([9.5, 0.0], [1.0, 4.2], 0.95, Z_ACCENT, neon);
    b.push_strip([9.5, 0.0], [1.0, -4.2], 0.95, Z_ACCENT, neon);
    b.build()
}

/// Sapper: bulky dark slate minelayer with amber hazard stripes and glowing red-orange rear mine chute.
#[must_use]
pub fn build_sapper_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let armor = [0.15, 0.14, 0.17, 1.0];
    let bevel = [0.27, 0.25, 0.30, 1.0];
    let hazard = [3.6, 1.9, 0.25, 1.0];
    let chute = [4.0, 0.55, 0.25, 1.0];

    let hull = [
        [18.0, 8.0],
        [-10.0, 18.0],
        [-20.0, 10.0],
        [-14.0, 0.0],
        [-20.0, -10.0],
        [-10.0, -18.0],
        [18.0, -8.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, armor);
    let top = [
        [12.0, 5.5],
        [-8.0, 12.0],
        [-11.0, 0.0],
        [-8.0, -12.0],
        [12.0, -5.5],
    ];
    b.push_convex_poly(&top, Z_BEVEL, bevel);

    // Amber hazard stripes on flanks
    for sign in [-1.0_f32, 1.0_f32] {
        b.push_strip(
            [12.0, 9.5 * sign],
            [2.0, 13.0 * sign],
            1.2,
            Z_ACCENT,
            hazard,
        );
        b.push_strip(
            [-2.0, 14.2 * sign],
            [-11.0, 16.8 * sign],
            1.2,
            Z_ACCENT,
            hazard,
        );
    }

    // Recessed glowing red-orange rear mine chute
    b.push_quad(
        [-19.0, -6.5],
        [-12.5, -6.5],
        [-12.5, 6.5],
        [-19.0, 6.5],
        Z_RECESS,
        RECESS,
    );
    b.push_strip([-16.2, -5.2], [-16.2, 5.2], 1.6, Z_ACCENT, chute);
    b.build()
}
