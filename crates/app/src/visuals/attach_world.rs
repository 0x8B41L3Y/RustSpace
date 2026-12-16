use bevy::prelude::*;
use domain::config::laser_ammo_stats;
use domain::defense::TurretKind;
use domain::industry::{AsteroidGrade, FactoryKind};
use domain::loot::LootKind;
use domain::models::Faction;
use domain::sector::SectorId;
use sim::{
    AsteroidNode, DefenseTurret, HomingRocket, JumpGate, LaserProjectile, LootPickup, MiningBot,
    MiningHub, OutpostFactory, ProximityMine, WarpCore,
};

use super::assets::VectorAssets;

pub fn attach_mine_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    mine_q: Query<Entity, (With<ProximityMine>, Without<Mesh2d>)>,
) {
    for entity in &mine_q {
        commands.entity(entity).insert((
            Mesh2d(assets.mine_mesh.clone()),
            MeshMaterial2d(assets.mine_unarmed_mat.clone()),
        ));
    }
}

#[allow(clippy::type_complexity)]
pub fn attach_projectile_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    proj_q: Query<(Entity, &LaserProjectile), (Without<Sprite>, Without<Mesh2d>)>,
) {
    for (entity, proj) in &proj_q {
        let base_color = if proj.faction == Faction::Player {
            hdr_hex_color(laser_ammo_stats(proj.ammo_type).color, 2.4)
        } else {
            Color::srgb(0.4, 2.4, 0.6)
        };

        if proj.is_mortar {
            commands.entity(entity).insert((
                Mesh2d(assets.mortar_mesh.clone()),
                MeshMaterial2d(assets.mortar_mat.clone()),
            ));
        } else {
            commands
                .entity(entity)
                .insert(Sprite::from_color(base_color, Vec2::new(36.0, 4.5)));
        }
    }
}

pub fn attach_rocket_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    rocket_q: Query<Entity, (With<HomingRocket>, Without<Mesh2d>)>,
) {
    for entity in &rocket_q {
        commands.entity(entity).insert((
            Mesh2d(assets.rocket_mesh.clone()),
            MeshMaterial2d(assets.rocket_mat.clone()),
        ));
    }
}

pub fn attach_warp_core_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    core_q: Query<Entity, (With<WarpCore>, Without<Mesh2d>)>,
) {
    for entity in &core_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.warp_core_mesh.clone()),
                MeshMaterial2d(assets.warp_core_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.warp_core_outer_ring_mesh.clone()),
                    MeshMaterial2d(assets.warp_core_ring_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                parent.spawn((
                    Mesh2d(assets.warp_core_inner_ring_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.8),
                ));
            });
    }
}

pub fn attach_asteroid_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    mut asteroid_q: Query<(Entity, &AsteroidNode, &mut Transform), Without<Mesh2d>>,
) {
    for (entity, node, mut tf) in &mut asteroid_q {
        let (outer_mat, core_mat) = match node.grade {
            AsteroidGrade::Standard => (
                assets.asteroid_standard_mat.clone(),
                assets.asteroid_standard_core_mat.clone(),
            ),
            AsteroidGrade::Rich => (
                assets.asteroid_rich_mat.clone(),
                assets.asteroid_rich_core_mat.clone(),
            ),
            AsteroidGrade::Pristine => (
                assets.asteroid_pristine_mat.clone(),
                assets.asteroid_pristine_core_mat.clone(),
            ),
        };
        // Deterministic rotation per node_id so each asteroid silhouette feels unique
        let rot = (node.node_id as f32) * 1.17;
        tf.scale = Vec3::splat(node.radius);
        tf.rotation = Quat::from_rotation_z(rot);
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.asteroid_mesh.clone()),
                MeshMaterial2d(outer_mat),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.asteroid_core_mesh.clone()),
                    MeshMaterial2d(core_mat),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                ));
            });
    }
}

pub fn attach_mining_hub_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    hub_q: Query<Entity, (With<MiningHub>, Without<Mesh2d>)>,
) {
    for entity in &hub_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.mining_hub_mesh.clone()),
                MeshMaterial2d(assets.mining_hub_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.mining_hub_ring_mesh.clone()),
                    MeshMaterial2d(assets.mining_hub_ring_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.4),
                ));
                parent.spawn((
                    Mesh2d(assets.mining_hub_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.7),
                ));
            });
    }
}

pub fn attach_mining_bot_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    bot_q: Query<Entity, (With<MiningBot>, Without<Mesh2d>)>,
) {
    for entity in &bot_q {
        commands.entity(entity).insert((
            Mesh2d(assets.mining_bot_mesh.clone()),
            MeshMaterial2d(assets.mining_bot_mat.clone()),
        ));
    }
}

pub fn attach_factory_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    factory_q: Query<(Entity, &OutpostFactory), Without<Mesh2d>>,
) {
    for (entity, factory) in &factory_q {
        let (mesh, mat, core_mat) = match factory.kind {
            FactoryKind::ScrapSmelter => (
                assets.factory_smelter_mesh.clone(),
                assets.factory_smelter_mat.clone(),
                assets.factory_smelter_core_mat.clone(),
            ),
            FactoryKind::MunitionsForge => (
                assets.factory_forge_mesh.clone(),
                assets.factory_forge_mat.clone(),
                assets.factory_forge_core_mat.clone(),
            ),
            FactoryKind::FleetShipyard => (
                assets.factory_shipyard_mesh.clone(),
                assets.factory_shipyard_mat.clone(),
                assets.factory_shipyard_core_mat.clone(),
            ),
        };
        commands
            .entity(entity)
            .insert((Mesh2d(mesh), MeshMaterial2d(mat)))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.factory_core_mesh.clone()),
                    MeshMaterial2d(core_mat),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
            });
    }
}

pub fn attach_turret_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    turret_q: Query<(Entity, &DefenseTurret), Without<Mesh2d>>,
) {
    for (entity, turret) in &turret_q {
        match turret.kind {
            TurretKind::FlakBattery => {
                commands.entity(entity).insert((
                    Mesh2d(assets.turret_flak_mesh.clone()),
                    MeshMaterial2d(assets.turret_flak_mat.clone()),
                ));
            }
            TurretKind::RailgunPylon => {
                commands.entity(entity).insert((
                    Mesh2d(assets.turret_railgun_mesh.clone()),
                    MeshMaterial2d(assets.turret_railgun_mat.clone()),
                ));
            }
            TurretKind::CryoBeacon => {
                commands.entity(entity).insert((
                    Mesh2d(assets.turret_cryo_mesh.clone()),
                    MeshMaterial2d(assets.turret_cryo_mat.clone()),
                ));
            }
            TurretKind::ShieldDome => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.turret_shield_mesh.clone()),
                        MeshMaterial2d(assets.turret_shield_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            Mesh2d(assets.turret_shield_ring_mesh.clone()),
                            MeshMaterial2d(assets.turret_shield_ring_mat.clone()),
                            Transform::from_xyz(0.0, 0.0, 0.4),
                        ));
                    });
            }
        }
    }
}

pub fn attach_jump_gate_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    gate_q: Query<(Entity, &JumpGate), Without<Mesh2d>>,
) {
    for (entity, gate) in &gate_q {
        let outer_mat = if gate.destination == SectorId::DefenseGate {
            assets.defense_gate_outer_mat.clone()
        } else {
            assets.gate_outer_mat.clone()
        };
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.gate_outer_ring_mesh.clone()),
                MeshMaterial2d(outer_mat),
            ))
            .with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.gate_inner_ring_mesh.clone()),
                    MeshMaterial2d(assets.gate_inner_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                parent.spawn((
                    Mesh2d(assets.gate_core_mesh.clone()),
                    MeshMaterial2d(assets.gate_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                ));
            });
    }
}

pub fn attach_loot_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    loot_q: Query<(Entity, &LootPickup), Without<Mesh2d>>,
) {
    for (entity, pickup) in &loot_q {
        let (mesh, mat) = match pickup.kind {
            LootKind::BonusBox => (assets.bonus_box_mesh.clone(), assets.bonus_box_mat.clone()),
            LootKind::CargoDrop => (
                assets.cargo_drop_mesh.clone(),
                assets.cargo_drop_mat.clone(),
            ),
        };
        commands
            .entity(entity)
            .insert((Mesh2d(mesh), MeshMaterial2d(mat)));
    }
}

fn hdr_hex_color(hex: u32, boost: f32) -> Color {
    let r = (((hex >> 16) & 0xff) as f32 / 255.0) * boost;
    let g = (((hex >> 8) & 0xff) as f32 / 255.0) * boost;
    let b = ((hex & 0xff) as f32 / 255.0) * boost;
    Color::srgb(r, g, b)
}
