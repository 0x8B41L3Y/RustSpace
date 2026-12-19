//! Multi-toned vertex-colored meshes for turrets, industrial buildings, pickups, rockets, and asteroids.

use std::f32::consts::{FRAC_PI_3, FRAC_PI_4, FRAC_PI_8, TAU};

use bevy::prelude::*;

use super::{ColorMeshBuilder, Z_ACCENT, Z_ARMOR, Z_BEVEL, Z_RECESS};

const IND_DARK: [f32; 4] = [0.11, 0.14, 0.19, 1.0];
const IND_PLATE: [f32; 4] = [0.14, 0.18, 0.24, 1.0];
const IND_BEVEL: [f32; 4] = [0.27, 0.33, 0.42, 1.0];
const RECESS: [f32; 4] = [0.04, 0.06, 0.09, 1.0];
const NEON_CYAN: [f32; 4] = [0.40, 2.9, 3.8, 1.0];
const NEON_CYAN_WHITE: [f32; 4] = [1.8, 3.4, 4.2, 1.0];
const NEON_AMBER: [f32; 4] = [3.4, 1.9, 0.35, 1.0];
const NEON_ORANGE: [f32; 4] = [3.8, 1.15, 0.25, 1.0];
const NEON_EMERALD: [f32; 4] = [0.30, 3.2, 2.2, 1.0];
const NEON_GOLD: [f32; 4] = [3.6, 2.7, 0.45, 1.0];

fn hex_ring(r: f32) -> Vec<[f32; 2]> {
    (0..6)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_3;
            [a.cos() * r, a.sin() * r]
        })
        .collect()
}

/// Compact dark-bodied rocket with bright white-orange nose and tail glow.
#[must_use]
pub fn build_rocket_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    b.push_convex_poly(
        &[[10.0, 0.0], [-7.0, 4.5], [-4.0, 0.0], [-7.0, -4.5]],
        Z_ARMOR,
        [0.18, 0.16, 0.20, 1.0],
    );
    b.push_convex_poly(
        &[[9.5, 0.0], [2.0, 2.6], [2.0, -2.6]],
        Z_ACCENT,
        [3.8, 2.6, 1.1, 1.0],
    );
    b.push_strip([-5.5, -2.5], [-5.5, 2.5], 1.2, Z_ACCENT, NEON_ORANGE);
    b.build()
}

/// Multi-faceted glowing gold crystal diamond pickup for `BonusBox`.
#[must_use]
pub fn build_bonus_box_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let outer = [[0.0, 14.0], [-11.0, 0.0], [0.0, -14.0], [11.0, 0.0]];
    b.push_convex_poly(&outer, Z_ARMOR, [0.22, 0.18, 0.08, 1.0]);
    let inner = [[0.0, 9.5], [-7.5, 0.0], [0.0, -9.5], [7.5, 0.0]];
    b.push_gradient_poly([0.0, 0.0], [4.2, 3.6, 1.4, 1.0], &inner, NEON_GOLD, Z_BEVEL);
    for i in 0..4 {
        b.push_strip(outer[i], outer[(i + 1) % 4], 0.9, Z_ACCENT, NEON_GOLD);
    }
    b.build()
}

/// Faceted emerald hexagonal crystal shard for physical `CargoDrop` pickups.
#[must_use]
pub fn build_cargo_drop_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let outer = hex_ring(11.0);
    b.push_convex_poly(&outer, Z_ARMOR, [0.08, 0.22, 0.14, 1.0]);
    let inner = hex_ring(7.2);
    b.push_gradient_poly(
        [0.0, 0.0],
        [1.6, 4.0, 2.8, 1.0],
        &inner,
        NEON_EMERALD,
        Z_BEVEL,
    );
    for i in 0..6 {
        b.push_strip(outer[i], outer[(i + 1) % 6], 0.75, Z_ACCENT, NEON_EMERALD);
    }
    b.build()
}

/// Irregular polygon silhouette for procedural Amber Belt backdrop asteroids.
#[must_use]
pub fn build_asteroid_silhouette_mesh(radius: f32) -> Mesh {
    let angles = [
        (0.0_f32, 1.00_f32),
        (0.85, 0.82),
        (1.65, 1.08),
        (2.55, 0.78),
        (3.45, 0.96),
        (4.35, 0.85),
        (5.30, 1.05),
    ];
    let mut b = ColorMeshBuilder::new();
    let ring: Vec<[f32; 2]> = angles
        .iter()
        .map(|(a, s)| [a.cos() * radius * s, a.sin() * radius * s])
        .collect();
    b.push_gradient_poly(
        [0.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
        &ring,
        [0.65, 0.65, 0.65, 1.0],
        Z_ARMOR,
    );
    b.build()
}

/// Faceted dark metallic crystal housing with glowing cyan-gold energy facets for `WarpCore`.
#[must_use]
pub fn build_warp_core_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let outer = hex_ring(44.0);
    b.push_convex_poly(&outer, Z_ARMOR, IND_DARK);
    let mid = hex_ring(34.0);
    b.push_convex_poly(&mid, Z_BEVEL, IND_BEVEL);
    let inner = hex_ring(20.0);
    b.push_gradient_poly([0.0, 0.0], NEON_CYAN_WHITE, &inner, NEON_CYAN, Z_ACCENT);
    for i in 0..6 {
        let color = if i % 2 == 0 { NEON_GOLD } else { NEON_CYAN };
        b.push_strip(outer[i], outer[(i + 1) % 6], 1.6, Z_ACCENT, color);
        b.push_strip(mid[i], outer[i], 1.1, Z_ACCENT, NEON_CYAN);
    }
    b.build()
}

/// Dark armored octagonal base with twin glowing amber flak barrels for `TurretKind::FlakBattery`.
#[must_use]
pub fn build_turret_flak_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let base: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_4;
            [a.cos() * 16.0, a.sin() * 16.0]
        })
        .collect();
    b.push_convex_poly(&base, Z_ARMOR, IND_DARK);
    let cap: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_4;
            [a.cos() * 10.5, a.sin() * 10.5]
        })
        .collect();
    b.push_convex_poly(&cap, Z_BEVEL, IND_BEVEL);
    b.push_quad(
        [10.0, 3.0],
        [24.0, 3.0],
        [24.0, 8.0],
        [10.0, 8.0],
        Z_ARMOR,
        IND_PLATE,
    );
    b.push_quad(
        [10.0, -8.0],
        [24.0, -8.0],
        [24.0, -3.0],
        [10.0, -3.0],
        Z_ARMOR,
        IND_PLATE,
    );
    b.push_strip([12.0, 5.5], [23.8, 5.5], 1.15, Z_ACCENT, NEON_AMBER);
    b.push_strip([12.0, -5.5], [23.8, -5.5], 1.15, Z_ACCENT, NEON_AMBER);
    b.push_ring([0.0, 0.0], 4.0, 6.2, 8, Z_ACCENT, NEON_AMBER);
    b.build()
}

/// Armored diamond chassis with long bright-cyan rail coil barrel for `TurretKind::RailgunPylon`.
#[must_use]
pub fn build_turret_railgun_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let chassis = [[12.0, 0.0], [0.0, 18.0], [-20.0, 0.0], [0.0, -18.0]];
    b.push_convex_poly(&chassis, Z_ARMOR, IND_DARK);
    let plate = [[8.0, 0.0], [-1.0, 11.5], [-13.5, 0.0], [-1.0, -11.5]];
    b.push_convex_poly(&plate, Z_BEVEL, IND_BEVEL);
    b.push_quad(
        [8.0, -3.8],
        [34.0, -2.5],
        [34.0, 2.5],
        [8.0, 3.8],
        Z_ARMOR,
        IND_PLATE,
    );
    b.push_strip([4.0, 0.0], [33.5, 0.0], 1.2, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip([0.0, 17.2], [-18.5, 1.0], 1.0, Z_ACCENT, NEON_CYAN);
    b.push_strip([0.0, -17.2], [-18.5, -1.0], 1.0, Z_ACCENT, NEON_CYAN);
    b.build()
}

/// Dark crystalline 6-point star base with glowing frost-cyan emitter core for `TurretKind::CryoBeacon`.
#[must_use]
pub fn build_turret_cryo_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let points = 6usize;
    let ring: Vec<[f32; 2]> = (0..points * 2)
        .map(|i| {
            let a = (i as f32) * (TAU / (points * 2) as f32);
            let r = if i % 2 == 0 { 24.0 } else { 10.0 };
            [a.cos() * r, a.sin() * r]
        })
        .collect();
    b.push_convex_poly(&ring, Z_ARMOR, [0.09, 0.16, 0.24, 1.0]);
    for i in 0..points {
        let tip = ring[i * 2];
        b.push_strip(
            [tip[0] * 0.32, tip[1] * 0.32],
            tip,
            1.25,
            Z_ACCENT,
            [0.55, 3.0, 4.2, 1.0],
        );
    }
    let core = hex_ring(8.0);
    b.push_gradient_poly([0.0, 0.0], NEON_CYAN_WHITE, &core, NEON_CYAN, Z_ACCENT);
    b.build()
}

/// Dark armored hexagonal base with glowing emerald shield emitter ring for `TurretKind::ShieldDome`.
#[must_use]
pub fn build_turret_shield_dome_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let outer = hex_ring(22.0);
    b.push_convex_poly(&outer, Z_ARMOR, [0.08, 0.17, 0.15, 1.0]);
    let inner = hex_ring(14.5);
    b.push_convex_poly(&inner, Z_BEVEL, [0.18, 0.32, 0.28, 1.0]);
    b.push_ring([0.0, 0.0], 7.0, 10.5, 6, Z_ACCENT, NEON_EMERALD);
    for i in 0..6 {
        b.push_strip(outer[i], outer[(i + 1) % 6], 1.1, Z_ACCENT, NEON_EMERALD);
    }
    b.build()
}

/// Unit-radius faceted irregular 9-sided rock polygon with dark-edge to lighter-center shading.
#[must_use]
pub fn build_asteroid_node_mesh() -> Mesh {
    let profile: [(f32, f32); 9] = [
        (0.00, 1.02),
        (0.68, 0.84),
        (1.38, 1.06),
        (2.08, 0.80),
        (2.76, 0.98),
        (3.48, 0.86),
        (4.18, 1.05),
        (4.88, 0.78),
        (5.58, 0.94),
    ];
    let mut b = ColorMeshBuilder::new();
    let ring: Vec<[f32; 2]> = profile
        .iter()
        .map(|(a, s)| [a.cos() * s, a.sin() * s])
        .collect();
    b.push_gradient_poly(
        [0.0, 0.0],
        [1.0, 0.98, 0.95, 1.0],
        &ring,
        [0.42, 0.40, 0.38, 1.0],
        Z_ARMOR,
    );
    let inner: Vec<[f32; 2]> = profile
        .iter()
        .map(|(a, s)| [a.cos() * s * 0.62, a.sin() * s * 0.62])
        .collect();
    b.push_gradient_poly(
        [0.08, 0.06],
        [1.0, 1.0, 1.0, 1.0],
        &inner,
        [0.68, 0.66, 0.64, 1.0],
        Z_BEVEL,
    );
    b.build()
}

/// Unit-radius faceted mineral vein core inside harvestable `AsteroidNode` entities.
#[must_use]
pub fn build_asteroid_core_mesh() -> Mesh {
    let profile: [(f32, f32); 6] = [
        (0.20, 0.44),
        (1.25, 0.30),
        (2.30, 0.46),
        (3.35, 0.32),
        (4.40, 0.45),
        (5.45, 0.31),
    ];
    let mut b = ColorMeshBuilder::new();
    let ring: Vec<[f32; 2]> = profile
        .iter()
        .map(|(a, s)| [a.cos() * s, a.sin() * s])
        .collect();
    b.push_gradient_poly(
        [0.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
        &ring,
        [0.70, 0.70, 0.70, 1.0],
        Z_ARMOR,
    );
    b.build()
}

/// Heavy octagonal industrial station with 4 cardinal docking pads & glowing pad strips for `MiningHub`.
#[must_use]
pub fn build_mining_hub_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let oct: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_4 + FRAC_PI_8;
            [a.cos() * 34.0, a.sin() * 34.0]
        })
        .collect();
    b.push_convex_poly(&oct, Z_ARMOR, IND_DARK);
    let deck: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_4 + FRAC_PI_8;
            [a.cos() * 25.5, a.sin() * 25.5]
        })
        .collect();
    b.push_convex_poly(&deck, Z_BEVEL, IND_BEVEL);

    // 4 heavy cardinal docking pads with amber/cyan approach strips
    let pads: [[f32; 4]; 4] = [
        [28.0, 44.0, -9.0, 9.0],
        [-44.0, -28.0, -9.0, 9.0],
        [-9.0, 9.0, 28.0, 44.0],
        [-9.0, 9.0, -44.0, -28.0],
    ];
    for [x0, x1, y0, y1] in pads {
        b.push_quad([x0, y0], [x1, y0], [x1, y1], [x0, y1], Z_ARMOR, IND_PLATE);
        b.push_quad(
            [x0 + 2.5, y0 + 2.5],
            [x1 - 2.5, y0 + 2.5],
            [x1 - 2.5, y1 - 2.5],
            [x0 + 2.5, y1 - 2.5],
            Z_RECESS,
            RECESS,
        );
    }
    b.push_strip([41.5, -7.0], [41.5, 7.0], 1.25, Z_ACCENT, NEON_AMBER);
    b.push_strip([-41.5, -7.0], [-41.5, 7.0], 1.25, Z_ACCENT, NEON_AMBER);
    b.push_strip([-7.0, 41.5], [7.0, 41.5], 1.25, Z_ACCENT, NEON_AMBER);
    b.push_strip([-7.0, -41.5], [7.0, -41.5], 1.25, Z_ACCENT, NEON_AMBER);
    for i in 0..8 {
        b.push_strip(oct[i], oct[(i + 1) % 8], 1.0, Z_ACCENT, NEON_CYAN);
    }
    b.build()
}

/// Compact dark industrial utility drone with twin forward glowing mining prongs for `MiningBot`.
#[must_use]
pub fn build_mining_bot_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let body = [
        [4.0, 7.0],
        [-9.0, 5.0],
        [-11.0, 0.0],
        [-9.0, -5.0],
        [4.0, -7.0],
    ];
    b.push_convex_poly(&body, Z_ARMOR, IND_PLATE);
    b.push_convex_poly(
        &[[2.5, 4.2], [-6.5, 3.0], [-6.5, -3.0], [2.5, -4.2]],
        Z_BEVEL,
        IND_BEVEL,
    );
    b.push_tri([13.0, 5.5], [4.0, 7.0], [4.0, 2.5], Z_ARMOR, IND_DARK);
    b.push_tri([13.0, -5.5], [4.0, -2.5], [4.0, -7.0], Z_ARMOR, IND_DARK);
    b.push_strip([4.5, 4.6], [12.8, 5.4], 0.9, Z_ACCENT, NEON_AMBER);
    b.push_strip([4.5, -4.6], [12.8, -5.4], 0.9, Z_ACCENT, NEON_AMBER);
    b.push_strip([-10.2, -2.8], [-10.2, 2.8], 0.9, Z_ACCENT, NEON_CYAN);
    b.build()
}

/// Dark twin industrial chambers with glowing orange furnace vents for `FactoryKind::ScrapSmelter`.
#[must_use]
pub fn build_scrap_smelter_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    b.push_quad(
        [-14.0, -7.5],
        [14.0, -7.5],
        [14.0, 7.5],
        [-14.0, 7.5],
        Z_ARMOR,
        IND_DARK,
    );
    for cx in [-14.0_f32, 14.0_f32] {
        let outer: Vec<[f32; 2]> = hex_ring(17.0)
            .into_iter()
            .map(|[x, y]| [cx + x, y])
            .collect();
        b.push_convex_poly(&outer, Z_ARMOR, IND_PLATE);
        let deck: Vec<[f32; 2]> = hex_ring(12.0)
            .into_iter()
            .map(|[x, y]| [cx + x, y])
            .collect();
        b.push_convex_poly(&deck, Z_BEVEL, IND_BEVEL);
        let vent: Vec<[f32; 2]> = hex_ring(6.8)
            .into_iter()
            .map(|[x, y]| [cx + x, y])
            .collect();
        b.push_gradient_poly(
            [cx, 0.0],
            [4.0, 2.2, 0.6, 1.0],
            &vent,
            NEON_ORANGE,
            Z_ACCENT,
        );
        for i in 0..6 {
            b.push_strip(outer[i], outer[(i + 1) % 6], 1.0, Z_ACCENT, NEON_AMBER);
        }
    }
    b.push_strip([-7.0, 0.0], [7.0, 0.0], 1.3, Z_ACCENT, NEON_ORANGE);
    b.build()
}

/// Dark armored ordnance foundry with glowing cyan gantry rails for `FactoryKind::MunitionsForge`.
#[must_use]
pub fn build_munitions_forge_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let hull = [
        [32.0, 0.0],
        [18.0, 24.0],
        [-18.0, 24.0],
        [-32.0, 0.0],
        [-18.0, -24.0],
        [18.0, -24.0],
    ];
    b.push_convex_poly(&hull, Z_ARMOR, IND_DARK);
    let top = [
        [22.0, 0.0],
        [12.0, 16.0],
        [-12.0, 16.0],
        [-22.0, 0.0],
        [-12.0, -16.0],
        [12.0, -16.0],
    ];
    b.push_convex_poly(&top, Z_BEVEL, IND_BEVEL);
    b.push_quad(
        [-16.0, -4.5],
        [16.0, -4.5],
        [16.0, 4.5],
        [-16.0, 4.5],
        Z_RECESS,
        RECESS,
    );
    b.push_strip([-28.0, 0.0], [28.0, 0.0], 1.3, Z_ACCENT, NEON_CYAN);
    for i in 0..6 {
        b.push_strip(hull[i], hull[(i + 1) % 6], 1.15, Z_ACCENT, NEON_CYAN);
    }
    b.build()
}

/// Wide dark U-shaped drydock gantry with glowing emerald docking pad strips for `FactoryKind::FleetShipyard`.
#[must_use]
pub fn build_fleet_shipyard_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    // Rear spine + upper/lower arms
    b.push_quad(
        [-36.0, -32.0],
        [-18.0, -32.0],
        [-18.0, 32.0],
        [-36.0, 32.0],
        Z_ARMOR,
        IND_DARK,
    );
    b.push_quad(
        [-18.0, 16.0],
        [36.0, 16.0],
        [36.0, 32.0],
        [-18.0, 32.0],
        Z_ARMOR,
        IND_PLATE,
    );
    b.push_quad(
        [-18.0, -32.0],
        [36.0, -32.0],
        [36.0, -16.0],
        [-18.0, -16.0],
        Z_ARMOR,
        IND_PLATE,
    );

    // Beveled gantry catwalks
    b.push_quad(
        [-32.5, -26.0],
        [-21.5, -26.0],
        [-21.5, 26.0],
        [-32.5, 26.0],
        Z_BEVEL,
        IND_BEVEL,
    );
    b.push_quad(
        [-15.0, 20.0],
        [31.0, 20.0],
        [31.0, 28.0],
        [-15.0, 28.0],
        Z_BEVEL,
        IND_BEVEL,
    );
    b.push_quad(
        [-15.0, -28.0],
        [31.0, -28.0],
        [31.0, -20.0],
        [-15.0, -20.0],
        Z_BEVEL,
        IND_BEVEL,
    );

    // Glowing emerald drydock guide strips & spine conduit
    b.push_strip([-16.0, 17.5], [35.0, 17.5], 1.25, Z_ACCENT, NEON_EMERALD);
    b.push_strip([-16.0, -17.5], [35.0, -17.5], 1.25, Z_ACCENT, NEON_EMERALD);
    b.push_strip([34.0, 17.5], [34.0, 30.5], 1.25, Z_ACCENT, NEON_CYAN_WHITE);
    b.push_strip(
        [34.0, -30.5],
        [34.0, -17.5],
        1.25,
        Z_ACCENT,
        NEON_CYAN_WHITE,
    );
    b.push_strip([-27.0, -22.0], [-27.0, 22.0], 1.3, Z_ACCENT, NEON_EMERALD);
    b.build()
}

/// Elongated spear/diamond energy bolt (~36px long, 7.5px wide) with white-hot core and colored HDR sheath.
#[must_use]
pub fn build_laser_bolt_mesh(outer_linear_rgb: [f32; 3]) -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let sheath = [
        outer_linear_rgb[0],
        outer_linear_rgb[1],
        outer_linear_rgb[2],
        0.85,
    ];
    let core = [5.5, 5.5, 5.5, 1.0];

    let outer = [[18.0, 0.0], [3.0, 3.75], [-18.0, 0.0], [3.0, -3.75]];
    b.push_convex_poly(&outer, Z_ARMOR, sheath);

    let inner = [[11.0, 0.0], [1.5, 1.3], [-11.0, 0.0], [1.5, -1.3]];
    b.push_convex_poly(&inner, Z_RECESS, core);
    b.build()
}

/// Two-layer octagonal plasma mortar orb (~11px outer orange-red shell + 5.5px white-hot center core).
#[must_use]
pub fn build_mortar_orb_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let outer: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_4;
            [a.cos() * 11.0, a.sin() * 11.0]
        })
        .collect();
    b.push_gradient_poly(
        [0.0, 0.0],
        [3.8, 1.8, 0.4, 1.0],
        &outer,
        [3.2, 0.75, 0.15, 0.90],
        Z_ARMOR,
    );

    let inner: Vec<[f32; 2]> = (0..8)
        .map(|i| {
            let a = (i as f32) * FRAC_PI_4;
            [a.cos() * 5.5, a.sin() * 5.5]
        })
        .collect();
    b.push_gradient_poly(
        [0.0, 0.0],
        [5.8, 5.6, 5.0, 1.0],
        &inner,
        [4.2, 3.0, 1.2, 1.0],
        Z_ACCENT,
    );
    b.build()
}

/// Crisp 4-point asymmetric vector muzzle flash star (~18px forward spike, ~9px side spikes).
#[must_use]
pub fn build_muzzle_star_mesh() -> Mesh {
    let mut b = ColorMeshBuilder::new();
    let star = [
        [18.0, 0.0],
        [2.2, 2.2],
        [0.0, 9.0],
        [-2.2, 2.2],
        [-7.5, 0.0],
        [-2.2, -2.2],
        [0.0, -9.0],
        [2.2, -2.2],
    ];
    b.push_gradient_poly(
        [0.0, 0.0],
        [5.5, 5.2, 4.4, 1.0],
        &star,
        [2.8, 2.6, 1.8, 0.25],
        Z_ARMOR,
    );
    b.build()
}

/// Unit-radius (`1.0`) 24-segment radial light-pool fan fading smoothly from alpha `1.0` to `0.0`.
#[must_use]
pub fn build_radial_light_pool_mesh() -> Mesh {
    const SEGMENTS: usize = 24;
    let mut b = ColorMeshBuilder::new();
    let ring: Vec<[f32; 2]> = (0..SEGMENTS)
        .map(|i| {
            let a = (i as f32 / SEGMENTS as f32) * TAU;
            [a.cos(), a.sin()]
        })
        .collect();
    b.push_gradient_poly(
        [0.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
        &ring,
        [1.0, 1.0, 1.0, 0.0],
        Z_ARMOR,
    );
    b.build()
}
