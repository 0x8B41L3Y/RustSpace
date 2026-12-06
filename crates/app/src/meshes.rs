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
