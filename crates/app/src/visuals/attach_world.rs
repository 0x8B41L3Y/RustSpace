use bevy::prelude::*;
use domain::defense::TurretKind;
use domain::industry::{AsteroidGrade, FactoryKind};
use domain::loot::LootKind;
use domain::sector::SectorId;
use domain::settings::LightPoolMode;
use sim::{
    AsteroidNode, DefenseTurret, HomingRocket, JumpGate, LaserProjectile, LootPickup, MiningBot,
    MiningHub, OutpostFactory, Position2D, ProximityMine, SectorScoped, WarpCore,
};

use crate::settings::AppSettings;
use crate::shaders::{PlasmaCoreAssets, spawn_plasma_core_child};
use crate::vfx::{MAX_ACTIVE_MUZZLE_FLASHES, MuzzleFlashVfx, spawn_ambient_light_pool_child};

use super::articulated::{ArticulatedTurret, CounterSpinRing};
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

type UnattachedProjectileQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static LaserProjectile, &'static Position2D),
    (Without<Sprite>, Without<Mesh2d>),
>;

pub fn attach_projectile_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    settings: Res<AppSettings>,
    proj_q: UnattachedProjectileQuery,
    flashes_q: Query<(), With<MuzzleFlashVfx>>,
) {
    let spawn_flashes = settings.graphics.light_pools != LightPoolMode::Off;
    let mut flash_budget = if spawn_flashes {
        settings
            .graphics
            .vfx_density
            .scaled_cap(MAX_ACTIVE_MUZZLE_FLASHES)
            .saturating_sub(flashes_q.iter().len())
    } else {
        0
    };

    for (entity, proj, pos) in &proj_q {
        let mesh = if proj.is_mortar {
            assets.mortar_mesh.clone()
        } else {
            assets.laser_bolt_mesh(proj.faction, proj.ammo_type)
        };
        commands
            .entity(entity)
            .insert((Mesh2d(mesh), MeshMaterial2d(assets.ribbon_mat.clone())));

        if flash_budget > 0 {
            flash_budget -= 1;
            let scale = if proj.is_mortar { 1.35 } else { 1.0 };
            commands.spawn((
                SectorScoped,
                MuzzleFlashVfx {
                    initial_scale: scale,
                    elapsed: 0.0,
                    duration: 0.055,
                },
                Mesh2d(assets.muzzle_star_mesh.clone()),
                MeshMaterial2d(assets.ribbon_mat.clone()),
                Transform::from_xyz(pos.0.x, pos.0.y, 12.0)
                    .with_rotation(Quat::from_rotation_z(proj.angle))
                    .with_scale(Vec3::splat(scale)),
            ));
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
            MeshMaterial2d(assets.vertex_color_mat.clone()),
        ));
    }
}

pub fn attach_warp_core_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    plasma_assets: Res<PlasmaCoreAssets>,
    settings: Res<AppSettings>,
    core_q: Query<Entity, (With<WarpCore>, Without<Mesh2d>)>,
) {
    let light_mode = settings.graphics.light_pools;
    let bg_quality = settings.graphics.backdrop_quality;
    for entity in &core_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.warp_core_mesh.clone()),
                MeshMaterial2d(assets.vertex_color_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    CounterSpinRing { speed_rad: 0.45 },
                    Mesh2d(assets.warp_core_outer_ring_mesh.clone()),
                    MeshMaterial2d(assets.warp_core_ring_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                parent.spawn((
                    CounterSpinRing { speed_rad: -0.95 },
                    Mesh2d(assets.warp_core_inner_ring_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.8),
                ));
                spawn_plasma_core_child(
                    parent,
                    &plasma_assets,
                    plasma_assets.warp_core_mat.clone(),
                    64.0,
                    0.9,
                    bg_quality,
                );
                spawn_ambient_light_pool_child(
                    parent,
                    &assets,
                    assets.light_pool_cyan_mat.clone(),
                    135.0,
                    2.2,
                    0.07,
                    light_mode,
                );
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
    settings: Res<AppSettings>,
    hub_q: Query<Entity, (With<MiningHub>, Without<Mesh2d>)>,
) {
    let light_mode = settings.graphics.light_pools;
    for entity in &hub_q {
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.mining_hub_mesh.clone()),
                MeshMaterial2d(assets.vertex_color_mat.clone()),
            ))
            .with_children(|parent| {
                parent.spawn((
                    CounterSpinRing { speed_rad: -0.65 },
                    Mesh2d(assets.mining_hub_ring_mesh.clone()),
                    MeshMaterial2d(assets.mining_hub_ring_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.4),
                ));
                parent.spawn((
                    Mesh2d(assets.mining_hub_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.7),
                ));
                spawn_ambient_light_pool_child(
                    parent,
                    &assets,
                    assets.light_pool_amber_mat.clone(),
                    105.0,
                    1.6,
                    0.06,
                    light_mode,
                );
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
            MeshMaterial2d(assets.vertex_color_mat.clone()),
        ));
    }
}

pub fn attach_factory_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    factory_q: Query<(Entity, &OutpostFactory), Without<Mesh2d>>,
) {
    for (entity, factory) in &factory_q {
        let (mesh, core_mat) = match factory.kind {
            FactoryKind::ScrapSmelter => (
                assets.factory_smelter_mesh.clone(),
                assets.factory_smelter_core_mat.clone(),
            ),
            FactoryKind::MunitionsForge => (
                assets.factory_forge_mesh.clone(),
                assets.factory_forge_core_mat.clone(),
            ),
            FactoryKind::FleetShipyard => (
                assets.factory_shipyard_mesh.clone(),
                assets.factory_shipyard_core_mat.clone(),
            ),
        };
        commands
            .entity(entity)
            .insert((
                Mesh2d(mesh),
                MeshMaterial2d(assets.vertex_color_mat.clone()),
            ))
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
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.turret_flak_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            ArticulatedTurret::new(Vec2::ZERO, 0.6, true, 540.0),
                            Mesh2d(assets.turret_dorsal_mesh.clone()),
                            MeshMaterial2d(assets.vertex_color_mat.clone()),
                            Transform::from_xyz(0.0, 0.0, 0.6),
                        ));
                    });
            }
            TurretKind::RailgunPylon => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.turret_railgun_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            ArticulatedTurret::new(Vec2::ZERO, 0.6, true, 680.0),
                            Mesh2d(assets.turret_dorsal_mesh.clone()),
                            MeshMaterial2d(assets.vertex_color_mat.clone()),
                            Transform::from_xyz(0.0, 0.0, 0.6),
                        ));
                    });
            }
            TurretKind::CryoBeacon => {
                commands.entity(entity).insert((
                    Mesh2d(assets.turret_cryo_mesh.clone()),
                    MeshMaterial2d(assets.vertex_color_mat.clone()),
                ));
            }
            TurretKind::ShieldDome => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.turret_shield_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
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
    plasma_assets: Res<PlasmaCoreAssets>,
    settings: Res<AppSettings>,
    gate_q: Query<(Entity, &JumpGate), Without<Mesh2d>>,
) {
    let light_mode = settings.graphics.light_pools;
    let bg_quality = settings.graphics.backdrop_quality;
    for (entity, gate) in &gate_q {
        let (outer_mat, pool_mat, portal_mat) = if gate.destination == SectorId::DefenseGate {
            (
                assets.defense_gate_outer_mat.clone(),
                assets.light_pool_amber_mat.clone(),
                plasma_assets.defense_gate_portal_mat.clone(),
            )
        } else {
            (
                assets.gate_outer_mat.clone(),
                assets.light_pool_cyan_mat.clone(),
                plasma_assets.gate_portal_mat.clone(),
            )
        };
        commands
            .entity(entity)
            .insert((
                Mesh2d(assets.gate_outer_ring_mesh.clone()),
                MeshMaterial2d(outer_mat),
            ))
            .with_children(|parent| {
                parent.spawn((
                    CounterSpinRing { speed_rad: -1.2 },
                    Mesh2d(assets.gate_inner_ring_mesh.clone()),
                    MeshMaterial2d(assets.gate_inner_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                parent.spawn((
                    Mesh2d(assets.gate_core_mesh.clone()),
                    MeshMaterial2d(assets.gate_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.2),
                ));
                spawn_plasma_core_child(
                    parent,
                    &plasma_assets,
                    portal_mat,
                    130.0,
                    0.35,
                    bg_quality,
                );
                spawn_ambient_light_pool_child(
                    parent, &assets, pool_mat, 165.0, 1.5, 0.07, light_mode,
                );
            });
    }
}

pub fn attach_loot_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    loot_q: Query<(Entity, &LootPickup), Without<Mesh2d>>,
) {
    for (entity, pickup) in &loot_q {
        let mesh = match pickup.kind {
            LootKind::BonusBox => assets.bonus_box_mesh.clone(),
            LootKind::CargoDrop => assets.cargo_drop_mesh.clone(),
        };
        commands.entity(entity).insert((
            Mesh2d(mesh),
            MeshMaterial2d(assets.vertex_color_mat.clone()),
        ));
    }
}
