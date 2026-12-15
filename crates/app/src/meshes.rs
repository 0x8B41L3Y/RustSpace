//! Procedural 2D vector ship & projectile meshes pointing along `+X` (`0.0` rad).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

#[must_use]
pub fn build_2d_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> Mesh {
    let normals = vec![[0.0, 0.0, 1.0]; vertices.len()];
    let uvs = vec![[0.0, 0.0]; vertices.len()];

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices.to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(indices.to_vec()));
    mesh
}

/// Sleek swept-wing delta fighter pointing along `+X`.
#[must_use]
pub fn build_player_ship_mesh() -> Mesh {
    let vertices = [
        [24.0, 0.0, 0.0],    // 0: nose
        [4.0, 9.0, 0.0],     // 1: upper fuselage
        [-18.0, 20.0, 0.0],  // 2: upper swept wingtip
        [-10.0, 5.0, 0.0],   // 3: upper engine notch
        [-14.0, 0.0, 0.0],   // 4: tail center
        [-10.0, -5.0, 0.0],  // 5: lower engine notch
        [-18.0, -20.0, 0.0], // 6: lower swept wingtip
        [4.0, -9.0, 0.0],    // 7: lower fuselage
    ];
    let indices = [
        0, 1, 4, // upper body
        0, 4, 7, // lower body
        1, 2, 3, // upper wing
        1, 3, 4, // upper inner wing
        7, 5, 6, // lower wing
        7, 4, 5, // lower inner wing
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Fast sharp triangle dart for `Swarmer`.
#[must_use]
pub fn build_swarmer_mesh() -> Mesh {
    let vertices = [
        [18.0, 0.0, 0.0],
        [-14.0, 12.0, 0.0],
        [-8.0, 0.0, 0.0],
        [-14.0, -12.0, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3];
    build_2d_mesh(&vertices, &indices)
}

/// Twin-pronged diamond interceptor for `Skirmisher`.
#[must_use]
pub fn build_skirmisher_mesh() -> Mesh {
    let vertices = [
        [22.0, 10.0, 0.0],  // 0: upper prong tip
        [8.0, 4.0, 0.0],    // 1: upper inner jaw
        [22.0, -10.0, 0.0], // 2: lower prong tip
        [8.0, -4.0, 0.0],   // 3: lower inner jaw
        [0.0, 16.0, 0.0],   // 4: upper diamond corner
        [-20.0, 0.0, 0.0],  // 5: tail
        [0.0, -16.0, 0.0],  // 6: lower diamond corner
    ];
    let indices = [
        0, 4, 1, // upper prong
        2, 3, 6, // lower prong
        4, 5, 1, // upper core
        1, 5, 3, // center core
        3, 5, 6, // lower core
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Elongated needle craft for `Sniper`.
#[must_use]
pub fn build_sniper_mesh() -> Mesh {
    let vertices = [
        [30.0, 0.0, 0.0],    // 0: needle tip
        [-4.0, 6.0, 0.0],    // 1: upper mid
        [-18.0, 14.0, 0.0],  // 2: upper fin
        [-14.0, 0.0, 0.0],   // 3: tail
        [-18.0, -14.0, 0.0], // 4: lower fin
        [-4.0, -6.0, 0.0],   // 5: lower mid
    ];
    let indices = [0, 1, 3, 0, 3, 5, 1, 2, 3, 5, 3, 4];
    build_2d_mesh(&vertices, &indices)
}

/// Heavy hexagonal capital dreadnought for `Juggernaut`.
#[must_use]
pub fn build_juggernaut_mesh() -> Mesh {
    let r = 34.0;
    let vertices = [
        [0.0, 0.0, 0.0],
        [r * 1.15, 0.0, 0.0],
        [r * 0.55, r * 0.9, 0.0],
        [-r * 0.6, r * 0.95, 0.0],
        [-r, 0.0, 0.0],
        [-r * 0.6, -r * 0.95, 0.0],
        [r * 0.55, -r * 0.9, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 1];
    build_2d_mesh(&vertices, &indices)
}

/// Compact arrowhead silhouette for homing rockets.
#[must_use]
pub fn build_rocket_mesh() -> Mesh {
    let vertices = [
        [10.0, 0.0, 0.0],
        [-7.0, 4.5, 0.0],
        [-4.0, 0.0, 0.0],
        [-7.0, -4.5, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3];
    build_2d_mesh(&vertices, &indices)
}

/// Faceted diamond crystal mesh for collectible `BonusBox` pickups.
#[must_use]
pub fn build_bonus_box_mesh() -> Mesh {
    let vertices = [
        [0.0, 0.0, 0.0],
        [0.0, 14.0, 0.0],
        [11.0, 0.0, 0.0],
        [0.0, -14.0, 0.0],
        [-11.0, 0.0, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1];
    build_2d_mesh(&vertices, &indices)
}

/// Hexagonal crystal shard mesh for physical enemy `CargoDrop` pickups.
#[must_use]
pub fn build_cargo_drop_mesh() -> Mesh {
    let r = 10.5;
    let vertices = [
        [0.0, 0.0, 0.0],
        [r * 1.15, 0.0, 0.0],
        [r * 0.55, r * 0.9, 0.0],
        [-r * 0.55, r * 0.9, 0.0],
        [-r * 1.15, 0.0, 0.0],
        [-r * 0.55, -r * 0.9, 0.0],
        [r * 0.55, -r * 0.9, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 1];
    build_2d_mesh(&vertices, &indices)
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
    let mut vertices = Vec::with_capacity(angles.len() + 1);
    vertices.push([0.0, 0.0, 0.0]);
    for (angle, scale) in angles {
        vertices.push([
            angle.cos() * radius * scale,
            angle.sin() * radius * scale,
            0.0,
        ]);
    }
    let mut indices = Vec::with_capacity(angles.len() * 3);
    let count = angles.len() as u32;
    for i in 0..count {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % count));
    }
    build_2d_mesh(&vertices, &indices)
}

/// Hollow hexagonal ring for `AegisWeaver` support drone.
#[must_use]
pub fn build_aegis_weaver_mesh() -> Mesh {
    let outer_r = 22.0_f32;
    let inner_r = 14.0_f32;
    let mut vertices = Vec::with_capacity(12);
    for i in 0..6 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_3;
        vertices.push([a.cos() * outer_r, a.sin() * outer_r, 0.0]);
        vertices.push([a.cos() * inner_r, a.sin() * inner_r, 0.0]);
    }
    let mut indices = Vec::with_capacity(36);
    for i in 0..6u32 {
        let next = (i + 1) % 6;
        let o0 = i * 2;
        let i0 = o0 + 1;
        let o1 = next * 2;
        let i1 = o1 + 1;
        indices.extend_from_slice(&[o0, o1, i1, o0, i1, i0]);
    }
    build_2d_mesh(&vertices, &indices)
}

/// Heavy diamond-framed mothership with side drone bays for `HiveCarrier`.
#[must_use]
pub fn build_hive_carrier_mesh() -> Mesh {
    let vertices = [
        [44.0, 0.0, 0.0],    // 0: bow
        [8.0, 26.0, 0.0],    // 1: upper hull shoulder
        [-22.0, 38.0, 0.0],  // 2: upper bay wing
        [-38.0, 16.0, 0.0],  // 3: upper stern
        [-28.0, 0.0, 0.0],   // 4: stern center
        [-38.0, -16.0, 0.0], // 5: lower stern
        [-22.0, -38.0, 0.0], // 6: lower bay wing
        [8.0, -26.0, 0.0],   // 7: lower hull shoulder
        [0.0, 0.0, 0.0],     // 8: core center
    ];
    let indices = [
        8, 0, 1, 8, 1, 2, 8, 2, 3, 8, 3, 4, 8, 4, 5, 8, 5, 6, 8, 6, 7, 8, 7, 0,
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Tiny sharp triangle dart (`~10px`) for carrier-spawned `Mite` swarm drones.
#[must_use]
pub fn build_mite_mesh() -> Mesh {
    let vertices = [
        [10.0, 0.0, 0.0],
        [-7.5, 6.0, 0.0],
        [-4.0, 0.0, 0.0],
        [-7.5, -6.0, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3];
    build_2d_mesh(&vertices, &indices)
}

/// Bulky trapezoid hull with rear mine chute for `Sapper`.
#[must_use]
pub fn build_sapper_mesh() -> Mesh {
    let vertices = [
        [18.0, 8.0, 0.0],    // 0: upper prow
        [18.0, -8.0, 0.0],   // 1: lower prow
        [-10.0, -18.0, 0.0], // 2: lower wide flank
        [-20.0, -10.0, 0.0], // 3: lower chute lip
        [-14.0, 0.0, 0.0],   // 4: chute notch
        [-20.0, 10.0, 0.0],  // 5: upper chute lip
        [-10.0, 18.0, 0.0],  // 6: upper wide flank
    ];
    let indices = [0, 6, 4, 0, 4, 1, 1, 4, 2, 2, 4, 3, 6, 5, 4];
    build_2d_mesh(&vertices, &indices)
}

/// Elongated sleek industrial hull for neutral `CargoFreighter` ambient ships.
#[must_use]
pub fn build_cargo_freighter_mesh() -> Mesh {
    let vertices = [
        [34.0, 0.0, 0.0],    // 0: bow
        [20.0, 10.0, 0.0],   // 1: upper bow
        [-24.0, 11.0, 0.0],  // 2: upper cargo stern
        [-30.0, 6.0, 0.0],   // 3: upper thruster
        [-30.0, -6.0, 0.0],  // 4: lower thruster
        [-24.0, -11.0, 0.0], // 5: lower cargo stern
        [20.0, -10.0, 0.0],  // 6: lower bow
    ];
    let indices = [0, 1, 6, 1, 2, 5, 1, 5, 6, 2, 3, 4, 2, 4, 5];
    build_2d_mesh(&vertices, &indices)
}

/// Compact emerald-cyan chevron craft for neutral `BasePatrolDrone` ambient ships.
#[must_use]
pub fn build_base_patrol_drone_mesh() -> Mesh {
    let vertices = [
        [15.0, 0.0, 0.0],
        [-10.0, 11.0, 0.0],
        [-4.0, 0.0, 0.0],
        [-10.0, -11.0, 0.0],
    ];
    let indices = [0, 1, 2, 0, 2, 3];
    build_2d_mesh(&vertices, &indices)
}

/// Narrow forward-swept twin-blade interceptor mesh for `Valkyrie`.
#[must_use]
pub fn build_valkyrie_ship_mesh() -> Mesh {
    let vertices = [
        [24.0, 0.0, 0.0],    // 0: razor nose
        [16.0, 14.0, 0.0],   // 1: upper forward-swept blade tip
        [-4.0, 7.0, 0.0],    // 2: upper mid fuselage
        [-18.0, 10.0, 0.0],  // 3: upper thruster nacelle
        [-14.0, 0.0, 0.0],   // 4: tail center
        [-18.0, -10.0, 0.0], // 5: lower thruster nacelle
        [-4.0, -7.0, 0.0],   // 6: lower mid fuselage
        [16.0, -14.0, 0.0],  // 7: lower forward-swept blade tip
    ];
    let indices = [
        0, 2, 4, // upper spine
        0, 4, 6, // lower spine
        0, 1, 2, // upper forward blade
        2, 3, 4, // upper rear nacelle
        0, 6, 7, // lower forward blade
        6, 4, 5, // lower rear nacelle
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Broad angular heavy cruiser with twin armored wing nacelles for `Bastion`.
#[must_use]
pub fn build_bastion_ship_mesh() -> Mesh {
    let vertices = [
        [28.0, 6.0, 0.0],    // 0: upper prow
        [28.0, -6.0, 0.0],   // 1: lower prow
        [10.0, 14.0, 0.0],   // 2: upper shoulder
        [-8.0, 28.0, 0.0],   // 3: upper armored wingtip
        [-24.0, 22.0, 0.0],  // 4: upper wing nacelle rear
        [-20.0, 8.0, 0.0],   // 5: upper stern
        [-24.0, 0.0, 0.0],   // 6: stern core
        [-20.0, -8.0, 0.0],  // 7: lower stern
        [-24.0, -22.0, 0.0], // 8: lower wing nacelle rear
        [-8.0, -28.0, 0.0],  // 9: lower armored wingtip
        [10.0, -14.0, 0.0],  // 10: lower shoulder
    ];
    let indices = [
        0, 2, 6, 0, 6, 1, 1, 6, 10, // central hull
        2, 3, 4, 2, 4, 5, 2, 5, 6, // upper armored wing
        10, 6, 7, 10, 7, 8, 10, 8, 9, // lower armored wing
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Imposing multi-layered hexagonal capital dreadnought mesh for `AegisTitan`.
#[must_use]
pub fn build_aegis_titan_ship_mesh() -> Mesh {
    let vertices = [
        [40.0, 0.0, 0.0],    // 0: dreadnought prow
        [24.0, 18.0, 0.0],   // 1: upper bow bevel
        [0.0, 34.0, 0.0],    // 2: upper sponson crest
        [-24.0, 32.0, 0.0],  // 3: upper aft wing
        [-36.0, 14.0, 0.0],  // 4: upper stern
        [-30.0, 0.0, 0.0],   // 5: stern core
        [-36.0, -14.0, 0.0], // 6: lower stern
        [-24.0, -32.0, 0.0], // 7: lower aft wing
        [0.0, -34.0, 0.0],   // 8: lower sponson crest
        [24.0, -18.0, 0.0],  // 9: lower bow bevel
        [0.0, 0.0, 0.0],     // 10: center hub
    ];
    let indices = [
        10, 0, 1, 10, 1, 2, 10, 2, 3, 10, 3, 4, 10, 4, 5, 10, 5, 6, 10, 6, 7, 10, 7, 8, 10, 8, 9,
        10, 9, 0,
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Sleek sharp twin-wing cyan-white dart (~16px) for `FleetUnitKind::VanguardInterceptor`.
#[must_use]
pub fn build_fleet_vanguard_mesh() -> Mesh {
    let vertices = [
        [16.0, 0.0, 0.0],    // 0: needle nose
        [4.0, 4.5, 0.0],     // 1: upper fuselage
        [-12.0, 14.0, 0.0],  // 2: upper swept wingtip
        [-7.0, 3.5, 0.0],    // 3: upper notch
        [-11.0, 0.0, 0.0],   // 4: tail center
        [-7.0, -3.5, 0.0],   // 5: lower notch
        [-12.0, -14.0, 0.0], // 6: lower swept wingtip
        [4.0, -4.5, 0.0],    // 7: lower fuselage
    ];
    let indices = [
        0, 1, 4, // upper body
        0, 4, 7, // lower body
        1, 2, 3, // upper wing
        1, 3, 4, // upper inner wing
        7, 5, 6, // lower wing
        7, 4, 5, // lower inner wing
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Bright emerald-cyan spinning double-ring support drone (~18px) for `FleetUnitKind::AegisSupportDrone`.
#[must_use]
pub fn build_fleet_aegis_drone_mesh() -> Mesh {
    let outer_r = 18.0_f32;
    let inner_r = 12.0_f32;
    let segments = 8usize;
    let mut vertices = Vec::with_capacity(segments * 2);
    for i in 0..segments {
        let a = (i as f32) * (std::f32::consts::TAU / segments as f32);
        vertices.push([a.cos() * outer_r, a.sin() * outer_r, 0.0]);
        vertices.push([a.cos() * inner_r, a.sin() * inner_r, 0.0]);
    }
    let mut indices = Vec::with_capacity(segments * 6);
    for i in 0..segments as u32 {
        let next = (i + 1) % (segments as u32);
        let o0 = i * 2;
        let i0 = i * 2 + 1;
        let o1 = next * 2;
        let i1 = next * 2 + 1;
        indices.extend_from_slice(&[o0, o1, i0, i0, o1, i1]);
    }
    build_2d_mesh(&vertices, &indices)
}

/// Angular heavy steel-blue/cyan gunship with twin forward rail barrels (~26px) for `FleetUnitKind::SiegeFrigate`.
#[must_use]
pub fn build_fleet_siege_frigate_mesh() -> Mesh {
    let vertices = [
        [26.0, 7.0, 0.0],    // 0: upper rail barrel tip
        [26.0, 3.0, 0.0],    // 1: upper rail inner tip
        [12.0, 3.0, 0.0],    // 2: upper prow recess
        [12.0, -3.0, 0.0],   // 3: lower prow recess
        [26.0, -3.0, 0.0],   // 4: lower rail inner tip
        [26.0, -7.0, 0.0],   // 5: lower rail barrel tip
        [8.0, 12.0, 0.0],    // 6: upper shoulder
        [-6.0, 20.0, 0.0],   // 7: upper armored sponson
        [-22.0, 14.0, 0.0],  // 8: upper aft
        [-18.0, 0.0, 0.0],   // 9: stern core
        [-22.0, -14.0, 0.0], // 10: lower aft
        [-6.0, -20.0, 0.0],  // 11: lower armored sponson
        [8.0, -12.0, 0.0],   // 12: lower shoulder
    ];
    let indices = [
        0, 6, 1, 1, 6, 2, // upper rail barrel
        5, 4, 12, 4, 3, 12, // lower rail barrel
        2, 6, 9, 2, 9, 3, 3, 9, 12, // main central hull
        6, 7, 8, 6, 8, 9, // upper armored wing
        12, 9, 10, 12, 10, 11, // lower armored wing
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Large hexagonal crystal core (~44px) for `WarpCore`.
#[must_use]
pub fn build_warp_core_mesh() -> Mesh {
    let r = 44.0_f32;
    let mut vertices = Vec::with_capacity(7);
    vertices.push([0.0, 0.0, 0.0]);
    for i in 0..6 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_3;
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }
    let indices = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 1];
    build_2d_mesh(&vertices, &indices)
}

/// Compact octagonal base with twin stubby barrels (~24px) for `TurretKind::FlakBattery`.
#[must_use]
pub fn build_turret_flak_mesh() -> Mesh {
    let vertices = [
        [0.0, 0.0, 0.0],     // 0: center
        [14.0, 10.0, 0.0],   // 1: upper-right base
        [0.0, 16.0, 0.0],    // 2: top base
        [-14.0, 10.0, 0.0],  // 3: upper-left base
        [-16.0, 0.0, 0.0],   // 4: left base
        [-14.0, -10.0, 0.0], // 5: lower-left base
        [0.0, -16.0, 0.0],   // 6: bottom base
        [14.0, -10.0, 0.0],  // 7: lower-right base
        [24.0, 8.0, 0.0],    // 8: upper barrel outer tip
        [24.0, 3.0, 0.0],    // 9: upper barrel inner tip
        [12.0, 3.0, 0.0],    // 10: upper barrel inner root
        [12.0, -3.0, 0.0],   // 11: lower barrel inner root
        [24.0, -3.0, 0.0],   // 12: lower barrel inner tip
        [24.0, -8.0, 0.0],   // 13: lower barrel outer tip
    ];
    let indices = [
        0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 7, 0, 7, 1, // octagonal hull
        1, 8, 9, 1, 9, 10, // upper barrel
        7, 11, 12, 7, 12, 13, // lower barrel
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Elongated diamond turret with long bright-cyan rail barrel (~34px) for `TurretKind::RailgunPylon`.
#[must_use]
pub fn build_turret_railgun_mesh() -> Mesh {
    let vertices = [
        [34.0, 2.5, 0.0],  // 0: rail tip upper
        [34.0, -2.5, 0.0], // 1: rail tip lower
        [10.0, 4.0, 0.0],  // 2: rail root upper
        [10.0, -4.0, 0.0], // 3: rail root lower
        [0.0, 18.0, 0.0],  // 4: top diamond corner
        [-20.0, 0.0, 0.0], // 5: rear diamond corner
        [0.0, -18.0, 0.0], // 6: bottom diamond corner
    ];
    let indices = [
        0, 2, 1, 1, 2, 3, // long rail barrel
        2, 4, 5, 2, 5, 3, 3, 5, 6, // diamond chassis
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Crystalline 6-point star emitter (~24px) for `TurretKind::CryoBeacon`.
#[must_use]
pub fn build_turret_cryo_mesh() -> Mesh {
    let outer_r = 24.0_f32;
    let inner_r = 10.0_f32;
    let points = 6usize;
    let mut vertices = Vec::with_capacity(points * 2 + 1);
    vertices.push([0.0, 0.0, 0.0]);
    for i in 0..(points * 2) {
        let a = (i as f32) * (std::f32::consts::TAU / (points * 2) as f32);
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }
    let mut indices = Vec::with_capacity(points * 6);
    let ring_len = (points * 2) as u32;
    for i in 0..ring_len {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % ring_len));
    }
    build_2d_mesh(&vertices, &indices)
}

/// Hexagonal emitter base (~24px) for `TurretKind::ShieldDome`.
#[must_use]
pub fn build_turret_shield_dome_mesh() -> Mesh {
    let r = 22.0_f32;
    let mut vertices = Vec::with_capacity(7);
    vertices.push([0.0, 0.0, 0.0]);
    for i in 0..6 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_3;
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }
    let indices = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 1];
    build_2d_mesh(&vertices, &indices)
}

/// Unit-radius faceted irregular 9-sided polygon for harvestable `AsteroidNode` entities
/// (scaled per node via `Transform::scale`).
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
    let mut vertices = Vec::with_capacity(profile.len() + 1);
    vertices.push([0.0, 0.0, 0.0]);
    for (angle, scale) in profile {
        vertices.push([angle.cos() * scale, angle.sin() * scale, 0.0]);
    }
    let count = profile.len() as u32;
    let mut indices = Vec::with_capacity(profile.len() * 3);
    for i in 0..count {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % count));
    }
    build_2d_mesh(&vertices, &indices)
}

/// Unit-radius faceted mineral vein core placed inside harvestable `AsteroidNode` entities.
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
    let mut vertices = Vec::with_capacity(profile.len() + 1);
    vertices.push([0.0, 0.0, 0.0]);
    for (angle, scale) in profile {
        vertices.push([angle.cos() * scale, angle.sin() * scale, 0.0]);
    }
    let count = profile.len() as u32;
    let mut indices = Vec::with_capacity(profile.len() * 3);
    for i in 0..count {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % count));
    }
    build_2d_mesh(&vertices, &indices)
}

/// Heavy octagonal industrial station (~42px radius) with 4 cardinal docking pads for `MiningHub`.
#[must_use]
pub fn build_mining_hub_mesh() -> Mesh {
    let r = 34.0_f32;
    let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(25);
    vertices.push([0.0, 0.0, 0.0]);
    for i in 0..8 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_4 + std::f32::consts::FRAC_PI_8;
        vertices.push([a.cos() * r, a.sin() * r, 0.0]);
    }

    let mut indices: Vec<u32> = Vec::with_capacity(48);
    for i in 0..8u32 {
        indices.push(0);
        indices.push(1 + i);
        indices.push(1 + ((i + 1) % 8));
    }

    // 4 heavy cardinal docking pads extending to 44px
    let pads: [[f32; 4]; 4] = [
        [28.0, 44.0, -9.0, 9.0],
        [-44.0, -28.0, -9.0, 9.0],
        [-9.0, 9.0, 28.0, 44.0],
        [-9.0, 9.0, -44.0, -28.0],
    ];
    for [x0, x1, y0, y1] in pads {
        let base = vertices.len() as u32;
        vertices.push([x0, y0, 0.0]);
        vertices.push([x1, y0, 0.0]);
        vertices.push([x1, y1, 0.0]);
        vertices.push([x0, y1, 0.0]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    build_2d_mesh(&vertices, &indices)
}

/// Compact industrial golden-cyan utility drone with twin forward mining prongs (~12px) for `MiningBot`.
#[must_use]
pub fn build_mining_bot_mesh() -> Mesh {
    let vertices = [
        [13.0, 5.5, 0.0],  // 0: upper mining prong tip
        [4.0, 7.0, 0.0],   // 1: upper chassis shoulder
        [4.0, 2.5, 0.0],   // 2: upper inner jaw
        [13.0, -5.5, 0.0], // 3: lower mining prong tip
        [4.0, -2.5, 0.0],  // 4: lower inner jaw
        [4.0, -7.0, 0.0],  // 5: lower chassis shoulder
        [-9.0, 5.0, 0.0],  // 6: upper stern
        [-11.0, 0.0, 0.0], // 7: rear thruster hub
        [-9.0, -5.0, 0.0], // 8: lower stern
        [-1.0, 0.0, 0.0],  // 9: center core
    ];
    let indices = [
        0, 1, 2, // upper prong
        3, 4, 5, // lower prong
        9, 1, 6, // upper body
        9, 6, 7, // upper stern
        9, 7, 8, // lower stern
        9, 8, 5, // lower body
        9, 2, 1, // upper front hull
        9, 5, 4, // lower front hull
        9, 4, 2, // front bridge
    ];
    build_2d_mesh(&vertices, &indices)
}

/// Twin glowing furnace-orange hexagonal chambers (~32px) for `FactoryKind::ScrapSmelter`.
#[must_use]
pub fn build_scrap_smelter_mesh() -> Mesh {
    let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(20);
    let mut indices: Vec<u32> = Vec::with_capacity(48);

    // Twin hexagonal chambers at (-14, 0) and (+14, 0)
    for cx in [-14.0_f32, 14.0_f32] {
        let base = vertices.len() as u32;
        vertices.push([cx, 0.0, 0.0]);
        for i in 0..6 {
            let a = (i as f32) * std::f32::consts::FRAC_PI_3;
            vertices.push([cx + a.cos() * 17.0, a.sin() * 17.0, 0.0]);
        }
        for i in 0..6u32 {
            indices.push(base);
            indices.push(base + 1 + i);
            indices.push(base + 1 + ((i + 1) % 6));
        }
    }

    // Central connecting manifold bar
    let bar = vertices.len() as u32;
    vertices.extend_from_slice(&[
        [-14.0, -7.0, 0.0],
        [14.0, -7.0, 0.0],
        [14.0, 7.0, 0.0],
        [-14.0, 7.0, 0.0],
    ]);
    indices.extend_from_slice(&[bar, bar + 1, bar + 2, bar, bar + 2, bar + 3]);

    build_2d_mesh(&vertices, &indices)
}

/// Angular cobalt-cyan ordnance factory (~32px) for `FactoryKind::MunitionsForge`.
#[must_use]
pub fn build_munitions_forge_mesh() -> Mesh {
    let vertices = [
        [0.0, 0.0, 0.0],     // 0: center
        [32.0, 0.0, 0.0],    // 1: right ordnance bay
        [18.0, 24.0, 0.0],   // 2: top-right shoulder
        [-18.0, 24.0, 0.0],  // 3: top-left shoulder
        [-32.0, 0.0, 0.0],   // 4: left ordnance bay
        [-18.0, -24.0, 0.0], // 5: bottom-left shoulder
        [18.0, -24.0, 0.0],  // 6: bottom-right shoulder
    ];
    let indices = [0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 1];
    build_2d_mesh(&vertices, &indices)
}

/// Wide open U-shaped drydock gantry (~38px) for `FactoryKind::FleetShipyard`.
#[must_use]
pub fn build_fleet_shipyard_mesh() -> Mesh {
    let vertices = [
        // Rear spine (-36..-18, -32..32)
        [-36.0, -32.0, 0.0], // 0
        [-18.0, -32.0, 0.0], // 1
        [-18.0, 32.0, 0.0],  // 2
        [-36.0, 32.0, 0.0],  // 3
        // Upper drydock arm (-18..36, 16..32)
        [-18.0, 16.0, 0.0], // 4
        [36.0, 16.0, 0.0],  // 5
        [36.0, 32.0, 0.0],  // 6
        // Lower drydock arm (-18..36, -32..-16)
        [36.0, -32.0, 0.0],  // 7
        [36.0, -16.0, 0.0],  // 8
        [-18.0, -16.0, 0.0], // 9
    ];
    let indices = [
        0, 1, 2, 0, 2, 3, // spine
        4, 5, 6, 4, 6, 2, // upper arm
        1, 7, 8, 1, 8, 9, // lower arm
    ];
    build_2d_mesh(&vertices, &indices)
}
