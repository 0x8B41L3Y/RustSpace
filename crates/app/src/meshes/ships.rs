//! Multi-toned vertex-colored procedural meshes for player hulls, fleet units, and ambient ships (`+X` forward).

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::{ColorMeshBuilder, Z_ACCENT, Z_ARMOR, Z_BEVEL, Z_RECESS};

const HULL_NAVY: [f32; 4] = [0.08, 0.14, 0.22, 1.0];
const HULL_SLATE: [f32; 4] = [0.11, 0.17, 0.25, 1.0];
const HULL_STEEL: [f32; 4] = [0.13, 0.19, 0.28, 1.0];
const HULL_IND: [f32; 4] = [0.14, 0.17, 0.21, 1.0];
const BEVEL_SILVER: [f32; 4] = [0.27, 0.34, 0.44, 1.0];
const BEVEL_BLUE: [f32; 4] = [0.23, 0.31, 0.43, 1.0];
const BEVEL_WARM: [f32; 4] = [0.28, 0.31, 0.36, 1.0];
const RECESS: [f32; 4] = [0.04, 0.06, 0.09, 1.0];
const NEON_CYAN: [f32; 4] = [0.35, 2.8, 3.8, 1.0];
const NEON_CYAN_WHITE: [f32; 4] = [1.8, 3.4, 4.2, 1.0];
const NEON_EMERALD: [f32; 4] = [0.25, 3.0, 2.2, 1.0];
const NEON_TEAL: [f32; 4] = [0.35, 2.4, 2.8, 1.0];
const NEON_AMBER: [f32; 4] = [3.2, 1.8, 0.35, 1.0];

/// Dart Mk-I: dark navy-slate delta wings, silver-blue spine, cyan leading edges, bright cockpit & thruster slit.
#[must_use]
pub fn build_player_ship_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    // Base armored delta silhouette
    let body = [
        [24.0, 0.0],
        [4.0, 9.0],
        [-10.0, 5.0],
        [-14.0, 0.0],
        [-10.0, -5.0],
        [4.0, -9.0],
    ];
    b.push_convex_poly(&body, Z_ARMOR, HULL_NAVY);
    b.push_tri([4.0, 9.0], [-18.0, 20.0], [-10.0, 5.0], Z_ARMOR, HULL_SLATE);
    b.push_tri(
        [4.0, -9.0],
        [-10.0, -5.0],
        [-18.0, -20.0],
        Z_ARMOR,
        HULL_SLATE,
    );

    // Beveled dorsal spine ridge
    let spine = [
        [19.0, 0.0],
        [2.0, 5.2],
        [-10.0, 3.2],
        [-10.0, -3.2],
        [2.0, -5.2],
    ];
    b.push_convex_poly(&spine, Z_BEVEL, BEVEL_SILVER);

    // Recessed twin engine bay notches
    b.push_quad(
        [-13.5, 4.6],
        [-8.5, 4.6],
        [-8.5, 1.6],
        [-13.5, 1.6],
        Z_RECESS,
        RECESS,
    );
    b.push_quad(
        [-13.5, -1.6],
        [-8.5, -1.6],
        [-8.5, -4.6],
        [-13.5, -4.6],
        Z_RECESS,
        RECESS,
    );

    // Glowing cyan leading wing edges & wingtip fins
    b.push_strip([4.0, 9.0], [-17.5, 19.6], 1.1, Z_ACCENT, NEON_CYAN);
    b.push_strip([4.0, -9.0], [-17.5, -19.6], 1.1, Z_ACCENT, NEON_CYAN);
    b.push_strip([23.0, 0.0], [4.0, 9.0], 0.85, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([23.0, 0.0], [4.0, -9.0], 0.85, Z_ACCENT, NEON_CYAN_WHITE);

    // Bright cyan-white cockpit diamond & rear thruster slit
    let canopy = [[12.0, 0.0], [4.5, 2.8], [-1.0, 0.0], [4.5, -2.8]];
    b.push_gradient_poly([5.0, 0.0], NEON_CYAN_WHITE, &canopy, NEON_CYAN, Z_ACCENT);
    b.push_strip([-12.5, -4.2], [-12.5, 4.2], 1.0, Z_ACCENT, NEON_CYAN);

    b.build()
}

/// Valkyrie: sleek gunmetal forward-swept blades with white-cyan razor edge strips & twin nacelle vents.
#[must_use]
pub fn build_valkyrie_ship_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let spine_hull = [[24.0, 0.0], [-4.0, 7.0], [-14.0, 0.0], [-4.0, -7.0]];
    b.push_convex_poly(&spine_hull, Z_ARMOR, HULL_SLATE);
    b.push_tri([24.0, 0.0], [16.0, 14.0], [-4.0, 7.0], Z_ARMOR, HULL_NAVY);
    b.push_tri([-4.0, 7.0], [-18.0, 10.0], [-14.0, 0.0], Z_ARMOR, HULL_NAVY);
    b.push_tri([24.0, 0.0], [-4.0, -7.0], [16.0, -14.0], Z_ARMOR, HULL_NAVY);
    b.push_tri(
        [-4.0, -7.0],
        [-14.0, 0.0],
        [-18.0, -10.0],
        Z_ARMOR,
        HULL_NAVY,
    );

    // Beveled armored dorsal crest
    let crest = [
        [20.0, 0.0],
        [1.0, 4.5],
        [-10.0, 3.0],
        [-10.0, -3.0],
        [1.0, -4.5],
    ];
    b.push_convex_poly(&crest, Z_BEVEL, BEVEL_SILVER);

    // Recessed nacelle exhaust wells
    b.push_quad(
        [-17.5, 9.2],
        [-11.5, 8.0],
        [-11.5, 4.2],
        [-17.5, 4.6],
        Z_RECESS,
        RECESS,
    );
    b.push_quad(
        [-17.5, -4.6],
        [-11.5, -4.2],
        [-11.5, -8.0],
        [-17.5, -9.2],
        Z_RECESS,
        RECESS,
    );

    // White-cyan razor leading-edge strips
    b.push_strip([23.0, 0.0], [15.8, 13.8], 1.15, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([23.0, 0.0], [15.8, -13.8], 1.15, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([15.8, 13.8], [-3.5, 6.8], 0.9, Z_ACCENT, NEON_CYAN);
    b.push_strip([15.8, -13.8], [-3.5, -6.8], 0.9, Z_ACCENT, NEON_CYAN);

    // Cockpit needle & twin nacelle vent slits
    let canopy = [[14.0, 0.0], [4.0, 2.5], [-3.0, 0.0], [4.0, -2.5]];
    b.push_gradient_poly([5.5, 0.0], NEON_CYAN_WHITE, &canopy, NEON_CYAN, Z_ACCENT);
    b.push_strip([-16.8, 5.2], [-16.8, 8.6], 1.0, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([-16.8, -8.6], [-16.8, -5.2], 1.0, Z_ACCENT, NEON_CYAN_WHITE);

    b.build()
}

/// Bastion: armored heavy cruiser plates, twin reinforced wing nacelles, prow shield emitter bar & spine ribs.
#[must_use]
pub fn build_bastion_ship_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let core_hull = [
        [28.0, 6.0],
        [10.0, 14.0],
        [-20.0, 8.0],
        [-24.0, 0.0],
        [-20.0, -8.0],
        [10.0, -14.0],
        [28.0, -6.0],
    ];
    b.push_convex_poly(&core_hull, Z_ARMOR, HULL_NAVY);
    let upper_wing = [[10.0, 14.0], [-8.0, 28.0], [-24.0, 22.0], [-20.0, 8.0]];
    let lower_wing = [[10.0, -14.0], [-20.0, -8.0], [-24.0, -22.0], [-8.0, -28.0]];
    b.push_convex_poly(&upper_wing, Z_ARMOR, HULL_STEEL);
    b.push_convex_poly(&lower_wing, Z_ARMOR, HULL_STEEL);

    // Beveled armored dorsal plates & reinforced wing shoulder ridges
    let spine = [
        [22.0, 4.5],
        [8.0, 9.0],
        [-16.0, 5.5],
        [-16.0, -5.5],
        [8.0, -9.0],
        [22.0, -4.5],
    ];
    b.push_convex_poly(&spine, Z_BEVEL, BEVEL_SILVER);
    b.push_quad(
        [5.0, 13.5],
        [-7.0, 23.0],
        [-19.0, 18.5],
        [-15.0, 10.5],
        Z_BEVEL,
        BEVEL_BLUE,
    );
    b.push_quad(
        [5.0, -13.5],
        [-15.0, -10.5],
        [-19.0, -18.5],
        [-7.0, -23.0],
        Z_BEVEL,
        BEVEL_BLUE,
    );

    // Recessed prow bay & twin engine wells
    b.push_quad(
        [21.0, -5.5],
        [26.5, -5.5],
        [26.5, 5.5],
        [21.0, 5.5],
        Z_RECESS,
        RECESS,
    );
    b.push_quad(
        [-23.5, 19.0],
        [-18.5, 19.0],
        [-18.5, 11.5],
        [-23.5, 11.5],
        Z_RECESS,
        RECESS,
    );
    b.push_quad(
        [-23.5, -11.5],
        [-18.5, -11.5],
        [-18.5, -19.0],
        [-23.5, -19.0],
        Z_RECESS,
        RECESS,
    );

    // Armored spine ribs
    for x in [-10.0_f32, -2.0, 6.0, 14.0] {
        b.push_strip([x, -7.2], [x, 7.2], 0.75, Z_RECESS, RECESS);
    }

    // Selective HDR accents: bright prow shield emitter bar, wing edges, cockpit & engine vents
    b.push_strip([26.8, -5.8], [26.8, 5.8], 1.5, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([10.0, 14.0], [-8.0, 27.6], 1.2, Z_ACCENT, NEON_CYAN);
    b.push_strip([10.0, -14.0], [-8.0, -27.6], 1.2, Z_ACCENT, NEON_CYAN);
    let bridge = [[16.0, 0.0], [9.0, 3.2], [3.0, 0.0], [9.0, -3.2]];
    b.push_gradient_poly([9.5, 0.0], NEON_CYAN_WHITE, &bridge, NEON_CYAN, Z_ACCENT);
    b.push_strip([-22.5, 12.2], [-22.5, 18.6], 1.1, Z_ACCENT, NEON_CYAN);
    b.push_strip([-22.5, -18.6], [-22.5, -12.2], 1.1, Z_ACCENT, NEON_CYAN);

    b.build()
}

/// AegisTitan: multi-plate dreadnought hull, beveled sponsons, glowing cyan conduits & recessed broadside bays.
#[must_use]
pub fn build_aegis_titan_ship_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let hull = [
        [40.0, 0.0],
        [24.0, 18.0],
        [0.0, 34.0],
        [-24.0, 32.0],
        [-36.0, 14.0],
        [-30.0, 0.0],
        [-36.0, -14.0],
        [-24.0, -32.0],
        [0.0, -34.0],
        [24.0, -18.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, HULL_NAVY);

    // Beveled central command deck & armored port/starboard sponsons
    let deck = [
        [30.0, 0.0],
        [15.0, 13.0],
        [-22.0, 13.0],
        [-27.0, 0.0],
        [-22.0, -13.0],
        [15.0, -13.0],
    ];
    b.push_convex_poly(&deck, Z_BEVEL, BEVEL_SILVER);
    let upper_sp = [[18.0, 16.0], [1.0, 29.0], [-20.0, 27.0], [-26.0, 15.0]];
    let lower_sp = [[18.0, -16.0], [-26.0, -15.0], [-20.0, -27.0], [1.0, -29.0]];
    b.push_convex_poly(&upper_sp, Z_BEVEL, BEVEL_BLUE);
    b.push_convex_poly(&lower_sp, Z_BEVEL, BEVEL_BLUE);

    // Recessed broadside gun bays
    for y_sign in [-1.0_f32, 1.0_f32] {
        let y0 = 18.5 * y_sign;
        let y1 = 23.5 * y_sign;
        let (ya, yb) = (y0.min(y1), y0.max(y1));
        b.push_quad(
            [-14.0, ya],
            [10.0, ya],
            [10.0, yb],
            [-14.0, yb],
            Z_RECESS,
            RECESS,
        );
        b.push_strip(
            [-12.0, 21.0 * y_sign],
            [8.0, 21.0 * y_sign],
            0.9,
            Z_ACCENT,
            NEON_CYAN,
        );
    }

    // Recessed stern thruster bank
    b.push_quad(
        [-34.5, -13.0],
        [-29.0, -13.0],
        [-29.0, 13.0],
        [-34.5, 13.0],
        Z_RECESS,
        RECESS,
    );

    // Glowing cyan energy conduits & prow armor trim
    b.push_strip([39.0, 0.0], [23.5, 17.5], 1.4, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([39.0, 0.0], [23.5, -17.5], 1.4, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([23.5, 17.5], [0.0, 33.2], 1.2, Z_ACCENT, NEON_CYAN);
    b.push_strip([23.5, -17.5], [0.0, -33.2], 1.2, Z_ACCENT, NEON_CYAN);
    b.push_strip([27.0, 0.0], [-24.0, 0.0], 1.1, Z_ACCENT, NEON_CYAN);
    b.push_strip(
        [-33.0, -11.5],
        [-33.0, 11.5],
        1.4,
        Z_ACCENT,
        NEON_CYAN_WHITE,
    );

    b.build()
}

/// VanguardInterceptor: dark slate interceptor with crisp cyan-white wingtip stripes & glowing canopy.
#[must_use]
pub fn build_fleet_vanguard_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let body = [
        [16.0, 0.0],
        [4.0, 4.5],
        [-7.0, 3.5],
        [-11.0, 0.0],
        [-7.0, -3.5],
        [4.0, -4.5],
    ];
    b.push_convex_poly(&body, Z_ARMOR, HULL_NAVY);
    b.push_tri([4.0, 4.5], [-12.0, 14.0], [-7.0, 3.5], Z_ARMOR, HULL_SLATE);
    b.push_tri(
        [4.0, -4.5],
        [-7.0, -3.5],
        [-12.0, -14.0],
        Z_ARMOR,
        HULL_SLATE,
    );

    let spine = [
        [12.5, 0.0],
        [1.0, 2.8],
        [-7.5, 1.8],
        [-7.5, -1.8],
        [1.0, -2.8],
    ];
    b.push_convex_poly(&spine, Z_BEVEL, BEVEL_SILVER);

    b.push_strip([4.0, 4.5], [-11.8, 13.6], 0.9, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([4.0, -4.5], [-11.8, -13.6], 0.9, Z_ACCENT, NEON_CYAN_WHITE);
    let canopy = [[9.0, 0.0], [3.5, 1.9], [-1.0, 0.0], [3.5, -1.9]];
    b.push_gradient_poly([4.0, 0.0], NEON_CYAN_WHITE, &canopy, NEON_CYAN, Z_ACCENT);
    b.push_strip([-10.2, -2.6], [-10.2, 2.6], 0.8, Z_ACCENT, NEON_CYAN);

    b.build()
}

/// AegisSupportDrone: armored emerald-dark outer octagonal ring with 4 glowing emerald-cyan emitter nodes.
#[must_use]
pub fn build_fleet_aegis_drone_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let dark_emerald = [0.08, 0.19, 0.16, 1.0];
    let bevel_emerald = [0.18, 0.34, 0.30, 1.0];
    b.push_ring([0.0, 0.0], 11.5, 18.0, 8, Z_ARMOR, dark_emerald);
    b.push_ring([0.0, 0.0], 13.2, 16.4, 8, Z_BEVEL, bevel_emerald);
    // 4 cardinal glowing emerald-cyan emitter nodes
    for i in 0..4 {
        let a = (i as f32) * (TAU / 4.0);
        let (s, c) = a.sin_cos();
        let node_r = 15.0;
        let cx = c * node_r;
        let cy = s * node_r;
        let d = 2.8;
        let pts = [[cx + d, cy], [cx, cy + d], [cx - d, cy], [cx, cy - d]];
        b.push_gradient_poly([cx, cy], NEON_CYAN_WHITE, &pts, NEON_EMERALD, Z_ACCENT);
    }
    b.build()
}

/// SiegeFrigate: dark steel-blue gunship hull, beveled shoulder armor, recessed prow & glowing twin railgun coils.
#[must_use]
pub fn build_fleet_siege_frigate_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let hull = [
        [12.0, 10.0],
        [-6.0, 20.0],
        [-22.0, 14.0],
        [-18.0, 0.0],
        [-22.0, -14.0],
        [-6.0, -20.0],
        [12.0, -10.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, HULL_STEEL);
    // Twin forward railgun barrel housings
    b.push_quad(
        [8.0, 3.0],
        [26.0, 3.0],
        [26.0, 7.2],
        [8.0, 7.2],
        Z_ARMOR,
        HULL_NAVY,
    );
    b.push_quad(
        [8.0, -7.2],
        [26.0, -7.2],
        [26.0, -3.0],
        [8.0, -3.0],
        Z_ARMOR,
        HULL_NAVY,
    );

    // Beveled dorsal shoulder armor
    b.push_quad(
        [8.0, 11.0],
        [-5.0, 17.0],
        [-18.0, 12.0],
        [-14.0, 5.0],
        Z_BEVEL,
        BEVEL_SILVER,
    );
    b.push_quad(
        [8.0, -11.0],
        [-14.0, -5.0],
        [-18.0, -12.0],
        [-5.0, -17.0],
        Z_BEVEL,
        BEVEL_SILVER,
    );

    // Recessed prow gap & stern exhaust bay
    b.push_quad(
        [4.0, -3.0],
        [12.5, -3.0],
        [12.5, 3.0],
        [4.0, 3.0],
        Z_RECESS,
        RECESS,
    );
    b.push_quad(
        [-21.2, -9.0],
        [-16.8, -9.0],
        [-16.8, 9.0],
        [-21.2, 9.0],
        Z_RECESS,
        RECESS,
    );

    // Glowing twin railgun coils & trim
    b.push_strip([10.0, 5.1], [25.5, 5.1], 1.1, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([10.0, -5.1], [25.5, -5.1], 1.1, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([8.0, 12.0], [-6.0, 19.4], 0.95, Z_ACCENT, NEON_CYAN);
    b.push_strip([8.0, -12.0], [-6.0, -19.4], 0.95, Z_ACCENT, NEON_CYAN);
    b.push_strip([-20.4, -7.5], [-20.4, 7.5], 1.0, Z_ACCENT, NEON_CYAN);

    b.build()
}

/// CargoFreighter: dark industrial hull with segmented cargo container bays & teal bridge/nav lights.
#[must_use]
pub fn build_cargo_freighter_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let hull = [
        [34.0, 0.0],
        [20.0, 10.0],
        [-24.0, 11.0],
        [-30.0, 6.0],
        [-30.0, -6.0],
        [-24.0, -11.0],
        [20.0, -10.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, HULL_IND);

    // Segmented raised cargo container bays
    for x in [-18.0_f32, -6.0, 6.0] {
        b.push_quad(
            [x - 4.5, 2.0],
            [x + 4.5, 2.0],
            [x + 4.5, 8.2],
            [x - 4.5, 8.2],
            Z_BEVEL,
            BEVEL_WARM,
        );
        b.push_quad(
            [x - 4.5, -8.2],
            [x + 4.5, -8.2],
            [x + 4.5, -2.0],
            [x - 4.5, -2.0],
            Z_BEVEL,
            BEVEL_WARM,
        );
    }
    // Recessed central spine channel
    b.push_quad(
        [-25.0, -1.6],
        [19.0, -1.6],
        [19.0, 1.6],
        [-25.0, 1.6],
        Z_RECESS,
        RECESS,
    );

    // Teal bridge window & subtle amber/cyan navigation lights
    b.push_strip([22.0, -4.5], [22.0, 4.5], 1.2, Z_ACCENT, NEON_TEAL);
    b.push_strip([30.0, 0.0], [33.5, 0.0], 1.0, Z_ACCENT, NEON_CYAN);
    b.push_quad(
        [-22.0, 9.2],
        [-18.5, 9.2],
        [-18.5, 11.2],
        [-22.0, 11.2],
        Z_ACCENT,
        NEON_AMBER,
    );
    b.push_quad(
        [-22.0, -11.2],
        [-18.5, -11.2],
        [-18.5, -9.2],
        [-22.0, -9.2],
        Z_ACCENT,
        NEON_AMBER,
    );

    b.build()
}

/// BasePatrolDrone: dark chevron with emerald leading-edge trim.
#[must_use]
pub fn build_base_patrol_drone_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let body = [[15.0, 0.0], [-10.0, 11.0], [-4.0, 0.0], [-10.0, -11.0]];
    b.push_convex_poly(&body, Z_ARMOR, [0.09, 0.16, 0.15, 1.0]);
    let ridge = [[10.5, 0.0], [-5.5, 5.0], [-2.5, 0.0], [-5.5, -5.0]];
    b.push_convex_poly(&ridge, Z_BEVEL, [0.20, 0.30, 0.28, 1.0]);
    b.push_strip([14.5, 0.0], [-9.5, 10.6], 1.0, Z_ACCENT, NEON_EMERALD);
    b.push_strip([14.5, 0.0], [-9.5, -10.6], 1.0, Z_ACCENT, NEON_EMERALD);
    b.push_strip([6.5, 0.0], [1.5, 0.0], 1.1, Z_ACCENT, NEON_CYAN_WHITE);
    b.build()
}

/// Compact armored twin-barrel dorsal turret (`+X` forward) for Siege Frigates & Defense Turrets.
#[must_use]
pub fn build_turret_dorsal_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let breech = [
        [5.5, 4.5],
        [-4.5, 5.2],
        [-6.5, 0.0],
        [-4.5, -5.2],
        [5.5, -4.5],
    ];
    b.push_convex_poly(&breech, Z_ARMOR, HULL_SLATE);
    b.push_convex_poly(
        &[[3.5, 2.6], [-3.2, 3.0], [-3.2, -3.0], [3.5, -2.6]],
        Z_BEVEL,
        BEVEL_SILVER,
    );
    // Twin forward barrels
    b.push_quad(
        [4.0, 1.3],
        [14.5, 1.3],
        [14.5, 3.2],
        [4.0, 3.2],
        Z_ARMOR,
        HULL_NAVY,
    );
    b.push_quad(
        [4.0, -3.2],
        [14.5, -3.2],
        [14.5, -1.3],
        [4.0, -1.3],
        Z_ARMOR,
        HULL_NAVY,
    );
    b.push_strip([8.5, 2.25], [14.4, 2.25], 0.65, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([8.5, -2.25], [14.4, -2.25], 0.65, Z_ACCENT, NEON_CYAN_WHITE);
    b.build()
}

/// Heavy dark alien plasma cannon turret with crimson-magenta emitter coils (`+X` forward).
#[must_use]
pub fn build_turret_heavy_alien_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let breech = [
        [7.0, 6.2],
        [-5.5, 7.2],
        [-8.5, 0.0],
        [-5.5, -7.2],
        [7.0, -6.2],
    ];
    b.push_convex_poly(&breech, Z_ARMOR, [0.16, 0.07, 0.14, 1.0]);
    b.push_convex_poly(
        &[[4.2, 3.8], [-4.2, 4.2], [-4.2, -4.2], [4.2, -3.8]],
        Z_BEVEL,
        [0.31, 0.13, 0.25, 1.0],
    );
    b.push_quad(
        [4.5, -3.0],
        [17.0, -2.2],
        [17.0, 2.2],
        [4.5, 3.0],
        Z_ARMOR,
        [0.11, 0.05, 0.10, 1.0],
    );
    b.push_strip(
        [7.0, 0.0],
        [16.8, 0.0],
        0.95,
        Z_ACCENT,
        [4.2, 0.65, 1.4, 1.0],
    );
    b.push_strip(
        [3.5, 4.8],
        [-3.8, 5.2],
        0.75,
        Z_ACCENT,
        [3.4, 0.35, 0.95, 1.0],
    );
    b.push_strip(
        [3.5, -4.8],
        [-3.8, -5.2],
        0.75,
        Z_ACCENT,
        [3.4, 0.35, 0.95, 1.0],
    );
    b.build()
}

/// Sleek tapered plasma engine flame plume anchored at `[0, 0]` extending along `-X` (`0..-22px`).
#[must_use]
pub fn build_engine_flame_cone_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let root = [4.5, 4.8, 5.2, 1.0];
    let tip = [0.3, 2.2, 3.6, 0.0];
    let mid = [0.45, 2.6, 3.8, 0.65];

    // Outer tapered flame triangle
    b.push_gradient_poly(
        [-3.0, 0.0],
        mid,
        &[[0.0, 4.4], [-22.0, 0.0], [0.0, -4.4]],
        tip,
        Z_ARMOR,
    );
    // Bright white-hot inner nozzle core
    b.push_gradient_poly(
        [-1.0, 0.0],
        root,
        &[[0.0, 2.3], [-12.0, 0.0], [0.0, -2.3]],
        mid,
        Z_ACCENT,
    );
    b.build()
}
