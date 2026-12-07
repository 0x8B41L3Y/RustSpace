//! Procedural 2D vector ship & projectile meshes pointing along `+X` (`0.0` rad).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

fn build_2d_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> Mesh {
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
