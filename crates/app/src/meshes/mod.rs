//! Procedural 2D vector ship, alien, structure, and projectile meshes pointing along `+X` (`0.0` rad).
//!
//! Craft and structures bake dark armored plates, lighter bevels, recessed bays, and selective
//! HDR neon accents into `Mesh::ATTRIBUTE_COLOR` (linear RGBA) so entities batch under a single
//! `Color::WHITE` material without bloom washout.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

mod aliens;
mod ships;
mod structures;

pub use aliens::{
    build_aegis_weaver_mesh, build_hive_carrier_mesh, build_juggernaut_mesh, build_mite_mesh,
    build_sapper_mesh, build_skirmisher_mesh, build_sniper_mesh, build_swarmer_mesh,
};
pub use ships::{
    build_aegis_titan_ship_mesh, build_base_patrol_drone_mesh, build_bastion_ship_mesh,
    build_cargo_freighter_mesh, build_engine_flame_cone_mesh, build_fleet_aegis_drone_mesh,
    build_fleet_siege_frigate_mesh, build_fleet_vanguard_mesh, build_player_ship_mesh,
    build_turret_dorsal_mesh, build_turret_heavy_alien_mesh, build_valkyrie_ship_mesh,
};
pub use structures::{
    build_asteroid_core_mesh, build_asteroid_node_mesh, build_asteroid_silhouette_mesh,
    build_bonus_box_mesh, build_cargo_drop_mesh, build_fleet_shipyard_mesh, build_laser_bolt_mesh,
    build_mining_bot_mesh, build_mining_hub_mesh, build_mortar_orb_mesh,
    build_munitions_forge_mesh, build_muzzle_star_mesh, build_radial_light_pool_mesh,
    build_rocket_mesh, build_scrap_smelter_mesh, build_turret_cryo_mesh, build_turret_flak_mesh,
    build_turret_railgun_mesh, build_turret_shield_dome_mesh, build_warp_core_mesh,
};

/// Z-layer convention preventing Z-fighting inside multi-toned vertex-colored 2D meshes.
pub const Z_ARMOR: f32 = 0.0;
pub const Z_BEVEL: f32 = 0.02;
pub const Z_RECESS: f32 = 0.04;
pub const Z_ACCENT: f32 = 0.06;

/// Builds a white vertex-colored 2D `TriangleList` mesh from raw positions and indices.
#[must_use]
pub fn build_2d_mesh(vertices: &[[f32; 3]], indices: &[u32]) -> Mesh {
    let count = vertices.len();
    let normals = vec![[0.0, 0.0, 1.0]; count];
    let uvs = vec![[0.0, 0.0]; count];
    let colors = vec![[1.0, 1.0, 1.0, 1.0]; count];

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vertices.to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices.to_vec()));
    mesh
}

/// Ergonomic builder for multi-toned 2D vector meshes writing linear RGBA directly into `ATTRIBUTE_COLOR`.
#[derive(Default)]
pub struct ColorMeshBuilder {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl ColorMeshBuilder {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_tri(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], z: f32, color: [f32; 4]) {
        let base = self.positions.len() as u32;
        self.positions
            .extend_from_slice(&[[a[0], a[1], z], [b[0], b[1], z], [c[0], c[1], z]]);
        self.colors.extend_from_slice(&[color, color, color]);
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    pub fn push_quad(
        &mut self,
        a: [f32; 2],
        b: [f32; 2],
        c: [f32; 2],
        d: [f32; 2],
        z: f32,
        color: [f32; 4],
    ) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&[
            [a[0], a[1], z],
            [b[0], b[1], z],
            [c[0], c[1], z],
            [d[0], d[1], z],
        ]);
        self.colors.extend_from_slice(&[color, color, color, color]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn push_convex_poly(&mut self, pts: &[[f32; 2]], z: f32, color: [f32; 4]) {
        if pts.len() < 3 {
            return;
        }
        let inv = 1.0 / (pts.len() as f32);
        let mut cx = 0.0_f32;
        let mut cy = 0.0_f32;
        for p in pts {
            cx += p[0];
            cy += p[1];
        }
        let center = [cx * inv, cy * inv];
        self.push_gradient_poly(center, color, pts, color, z);
    }

    pub fn push_gradient_poly(
        &mut self,
        center: [f32; 2],
        center_color: [f32; 4],
        ring: &[[f32; 2]],
        ring_color: [f32; 4],
        z: f32,
    ) {
        if ring.len() < 3 {
            return;
        }
        let base = self.positions.len() as u32;
        self.positions.push([center[0], center[1], z]);
        self.colors.push(center_color);
        for p in ring {
            self.positions.push([p[0], p[1], z]);
            self.colors.push(ring_color);
        }
        let count = ring.len() as u32;
        for i in 0..count {
            self.indices
                .extend_from_slice(&[base, base + 1 + i, base + 1 + ((i + 1) % count)]);
        }
    }

    pub fn push_strip(
        &mut self,
        p0: [f32; 2],
        p1: [f32; 2],
        half_width: f32,
        z: f32,
        color: [f32; 4],
    ) {
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 1e-4 {
            return;
        }
        let nx = (-dy / len) * half_width;
        let ny = (dx / len) * half_width;
        self.push_quad(
            [p0[0] - nx, p0[1] - ny],
            [p1[0] - nx, p1[1] - ny],
            [p1[0] + nx, p1[1] + ny],
            [p0[0] + nx, p0[1] + ny],
            z,
            color,
        );
    }

    pub fn push_ring(
        &mut self,
        center: [f32; 2],
        inner_r: f32,
        outer_r: f32,
        segments: usize,
        z: f32,
        color: [f32; 4],
    ) {
        if segments < 3 {
            return;
        }
        let base = self.positions.len() as u32;
        for i in 0..segments {
            let a = (i as f32 / segments as f32) * TAU;
            let (s, c) = a.sin_cos();
            self.positions
                .push([center[0] + c * outer_r, center[1] + s * outer_r, z]);
            self.positions
                .push([center[0] + c * inner_r, center[1] + s * inner_r, z]);
            self.colors.push(color);
            self.colors.push(color);
        }
        let seg = segments as u32;
        for i in 0..seg {
            let next = (i + 1) % seg;
            let o0 = base + i * 2;
            let i0 = o0 + 1;
            let o1 = base + next * 2;
            let i1 = o1 + 1;
            self.indices.extend_from_slice(&[o0, o1, i1, o0, i1, i0]);
        }
    }

    #[must_use]
    pub fn build(self) -> Mesh {
        let count = self.positions.len();
        let normals = vec![[0.0, 0.0, 1.0]; count];
        let uvs = vec![[0.0, 0.0]; count];

        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn assert_valid_vertex_colored_mesh(mesh: &Mesh, label: &str, expect_hdr_and_armor: bool) {
        let pos = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .expect("missing position attribute");
        let VertexAttributeValues::Float32x3(positions) = pos else {
            panic!("{label}: positions must be Float32x3");
        };
        let col = mesh
            .attribute(Mesh::ATTRIBUTE_COLOR)
            .expect("missing color attribute");
        let VertexAttributeValues::Float32x4(colors) = col else {
            panic!("{label}: colors must be Float32x4");
        };
        assert_eq!(
            positions.len(),
            colors.len(),
            "{label}: color count must match vertex count"
        );
        assert!(!positions.is_empty(), "{label}: mesh must contain vertices");

        let Some(Indices::U32(indices)) = mesh.indices() else {
            panic!("{label}: indices must be U32");
        };
        assert!(
            !indices.is_empty() && indices.len() % 3 == 0,
            "{label}: triangle index count must be a non-zero multiple of 3"
        );
        for &idx in indices {
            assert!(
                (idx as usize) < positions.len(),
                "{label}: index {idx} out of bounds ({})",
                positions.len()
            );
        }

        if expect_hdr_and_armor {
            let has_armor = colors.iter().any(|c| c[0].max(c[1]).max(c[2]) <= 1.0);
            let has_hdr = colors.iter().any(|c| c[0].max(c[1]).max(c[2]) > 1.5);
            assert!(
                has_armor,
                "{label}: expected non-blooming armor vertices (<= 1.0 max RGB)"
            );
            assert!(
                has_hdr,
                "{label}: expected selective HDR accent vertices (> 1.5 max RGB)"
            );
        }
    }

    #[test]
    fn color_mesh_builder_populates_attributes_and_bounds() {
        let mut b = ColorMeshBuilder::new();
        b.push_tri(
            [0.0, 0.0],
            [10.0, 0.0],
            [0.0, 10.0],
            Z_ARMOR,
            [0.1, 0.15, 0.2, 1.0],
        );
        b.push_quad(
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 4.0],
            [0.0, 4.0],
            Z_BEVEL,
            [0.3, 0.35, 0.4, 1.0],
        );
        b.push_strip([0.0, 0.0], [8.0, 0.0], 1.0, Z_ACCENT, [0.5, 3.2, 4.0, 1.0]);
        b.push_ring([0.0, 0.0], 4.0, 6.0, 6, Z_ACCENT, [0.4, 2.8, 3.5, 1.0]);
        // Degenerate inputs are safely ignored without panicking.
        b.push_strip([1.0, 1.0], [1.0, 1.0], 1.0, Z_ACCENT, [1.0, 1.0, 1.0, 1.0]);
        b.push_convex_poly(&[[0.0, 0.0], [1.0, 1.0]], Z_ARMOR, [0.2, 0.2, 0.2, 1.0]);
        b.push_ring([0.0, 0.0], 1.0, 2.0, 2, Z_ACCENT, [1.0, 1.0, 1.0, 1.0]);

        let mesh = b.build();
        assert_valid_vertex_colored_mesh(&mesh, "builder_smoke", true);

        let white_mesh = build_2d_mesh(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            &[0, 1, 2],
        );
        assert_valid_vertex_colored_mesh(&white_mesh, "build_2d_mesh", false);
    }

    #[test]
    fn upgraded_ships_aliens_and_structures_have_armor_and_hdr_accents() {
        let meshes = [
            ("player", build_player_ship_mesh()),
            ("valkyrie", build_valkyrie_ship_mesh()),
            ("bastion", build_bastion_ship_mesh()),
            ("aegis_titan", build_aegis_titan_ship_mesh()),
            ("fleet_vanguard", build_fleet_vanguard_mesh()),
            ("fleet_aegis", build_fleet_aegis_drone_mesh()),
            ("fleet_siege", build_fleet_siege_frigate_mesh()),
            ("freighter", build_cargo_freighter_mesh()),
            ("patrol_drone", build_base_patrol_drone_mesh()),
            ("swarmer", build_swarmer_mesh()),
            ("skirmisher", build_skirmisher_mesh()),
            ("sniper", build_sniper_mesh()),
            ("juggernaut", build_juggernaut_mesh()),
            ("aegis_weaver", build_aegis_weaver_mesh()),
            ("hive_carrier", build_hive_carrier_mesh()),
            ("mite", build_mite_mesh()),
            ("sapper", build_sapper_mesh()),
            ("warp_core", build_warp_core_mesh()),
            ("turret_flak", build_turret_flak_mesh()),
            ("turret_railgun", build_turret_railgun_mesh()),
            ("turret_cryo", build_turret_cryo_mesh()),
            ("turret_shield", build_turret_shield_dome_mesh()),
            ("mining_hub", build_mining_hub_mesh()),
            ("mining_bot", build_mining_bot_mesh()),
            ("scrap_smelter", build_scrap_smelter_mesh()),
            ("munitions_forge", build_munitions_forge_mesh()),
            ("fleet_shipyard", build_fleet_shipyard_mesh()),
            ("bonus_box", build_bonus_box_mesh()),
            ("cargo_drop", build_cargo_drop_mesh()),
            ("rocket", build_rocket_mesh()),
        ];
        for (label, mesh) in meshes {
            assert_valid_vertex_colored_mesh(&mesh, label, true);
        }
        assert_valid_vertex_colored_mesh(&build_asteroid_node_mesh(), "asteroid_node", false);
        assert_valid_vertex_colored_mesh(&build_asteroid_core_mesh(), "asteroid_core", false);
        assert_valid_vertex_colored_mesh(
            &build_asteroid_silhouette_mesh(40.0),
            "asteroid_silhouette",
            false,
        );
    }

    #[test]
    fn laser_bolt_muzzle_star_and_radial_light_pool_meshes_are_valid() {
        let bolt = build_laser_bolt_mesh([3.0, 0.4, 0.4]);
        assert_valid_vertex_colored_mesh(&bolt, "laser_bolt", false);

        let mortar = build_mortar_orb_mesh();
        assert_valid_vertex_colored_mesh(&mortar, "mortar_orb", false);

        let star = build_muzzle_star_mesh();
        assert_valid_vertex_colored_mesh(&star, "muzzle_star", false);

        let pool = build_radial_light_pool_mesh();
        assert_valid_vertex_colored_mesh(&pool, "radial_light_pool", false);
        let Some(VertexAttributeValues::Float32x4(colors)) = pool.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("radial_light_pool missing Float32x4 color attribute");
        };
        assert_eq!(colors.len(), 25, "1 center + 24 outer ring vertices");
        assert!(
            (colors[0][3] - 1.0).abs() < 1e-5,
            "center alpha must be 1.0"
        );
        for (i, c) in colors[1..].iter().enumerate() {
            assert!(
                c[3].abs() < 1e-5,
                "outer ring vertex {i} alpha must be 0.0, got {}",
                c[3]
            );
        }
    }
}
