use bevy::prelude::*;
use domain::fleet::FleetUnitKind;
use domain::models::AlienType;
use domain::progression::ShipHullId;
use sim::{
    Alien, AmbientShip, AmbientShipKind, FleetUnit, Player, PlayerLoadout, Position2D,
    ShipHullChangedMessage,
};

use crate::settings::AppSettings;
use crate::shaders::HullTintAssets;
use crate::vfx::{ExpandingRingVfx, spawn_ambient_light_pool_child};

use super::PlayerHullAccent;
use super::articulated::{ArticulatedTurret, CounterSpinRing, EngineFlameCone};
use super::assets::VectorAssets;

fn apply_player_hull_visuals(
    commands: &mut Commands,
    entity: Entity,
    hull: ShipHullId,
    assets: &VectorAssets,
) {
    let mesh = match hull {
        ShipHullId::DartMk1 => assets.player_mesh.clone(),
        ShipHullId::Valkyrie => assets.valkyrie_mesh.clone(),
        ShipHullId::Bastion => assets.bastion_mesh.clone(),
        ShipHullId::AegisTitan => assets.aegis_titan_mesh.clone(),
    };
    let mat = assets.vertex_color_mat.clone();

    commands
        .entity(entity)
        .insert((Mesh2d(mesh), MeshMaterial2d(mat)))
        .with_children(|parent| match hull {
            ShipHullId::DartMk1 => {
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.player_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(-8.0, 0.0, 0.5),
                ));
                parent.spawn((
                    PlayerHullAccent,
                    EngineFlameCone::new(Vec2::new(-14.0, 0.0), 1.0, true),
                    Mesh2d(assets.engine_flame_cone_mesh.clone()),
                    MeshMaterial2d(assets.ribbon_mat.clone()),
                    Transform::from_xyz(-14.0, 0.0, -0.2)
                        .with_scale(EngineFlameCone::resting_scale(1.0)),
                    Visibility::Inherited,
                ));
            }
            ShipHullId::Valkyrie => {
                for y in [-8.0_f32, 8.0_f32] {
                    parent.spawn((
                        PlayerHullAccent,
                        Mesh2d(assets.player_core_mesh.clone()),
                        MeshMaterial2d(assets.player_core_mat.clone()),
                        Transform::from_xyz(-16.0, y, 0.5).with_scale(Vec3::splat(0.75)),
                    ));
                    parent.spawn((
                        PlayerHullAccent,
                        EngineFlameCone::new(Vec2::new(-18.0, y), 0.72, true),
                        Mesh2d(assets.engine_flame_cone_mesh.clone()),
                        MeshMaterial2d(assets.ribbon_mat.clone()),
                        Transform::from_xyz(-18.0, y, -0.2)
                            .with_scale(EngineFlameCone::resting_scale(0.72)),
                        Visibility::Inherited,
                    ));
                }
            }
            ShipHullId::Bastion => {
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.bastion_bar_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(24.0, 0.0, 0.5),
                ));
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.player_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(-16.0, 0.0, 0.5),
                ));
                parent.spawn((
                    PlayerHullAccent,
                    EngineFlameCone::new(Vec2::new(-24.0, 0.0), 1.25, true),
                    Mesh2d(assets.engine_flame_cone_mesh.clone()),
                    MeshMaterial2d(assets.ribbon_mat.clone()),
                    Transform::from_xyz(-24.0, 0.0, -0.2)
                        .with_scale(EngineFlameCone::resting_scale(1.25)),
                    Visibility::Inherited,
                ));
            }
            ShipHullId::AegisTitan => {
                parent.spawn((
                    PlayerHullAccent,
                    Mesh2d(assets.titan_core_mesh.clone()),
                    MeshMaterial2d(assets.player_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5),
                ));
                for y in [-24.0_f32, 24.0_f32] {
                    parent.spawn((
                        PlayerHullAccent,
                        Mesh2d(assets.player_core_mesh.clone()),
                        MeshMaterial2d(assets.aegis_core_mat.clone()),
                        Transform::from_xyz(-4.0, y, 0.5),
                    ));
                }
                parent.spawn((
                    PlayerHullAccent,
                    EngineFlameCone::new(Vec2::new(-32.0, 0.0), 1.55, true),
                    Mesh2d(assets.engine_flame_cone_mesh.clone()),
                    MeshMaterial2d(assets.ribbon_mat.clone()),
                    Transform::from_xyz(-32.0, 0.0, -0.2)
                        .with_scale(EngineFlameCone::resting_scale(1.55)),
                    Visibility::Inherited,
                ));
            }
        });
}

pub fn attach_player_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    loadout: Res<PlayerLoadout>,
    player_q: Query<Entity, (With<Player>, Without<Mesh2d>)>,
) {
    for entity in &player_q {
        apply_player_hull_visuals(&mut commands, entity, loadout.active_hull, &assets);
    }
}

pub fn swap_player_hull_visuals_on_change(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    mut hull_msgs: MessageReader<ShipHullChangedMessage>,
    player_q: Query<(Entity, &Position2D), With<Player>>,
    accents_q: Query<Entity, With<PlayerHullAccent>>,
) {
    let Some(last) = hull_msgs.read().last().copied() else {
        return;
    };
    let Ok((player_entity, pos)) = player_q.single() else {
        return;
    };
    for accent in &accents_q {
        commands.entity(accent).despawn();
    }
    apply_player_hull_visuals(&mut commands, player_entity, last.hull, &assets);

    commands.spawn((
        sim::SectorScoped,
        ExpandingRingVfx {
            origin: pos.0,
            max_radius: 130.0,
            elapsed: 0.0,
            duration: 0.36,
            color: Color::srgb(0.45, 2.8, 3.6),
        },
    ));
}

pub fn attach_alien_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    hull_tint: Res<HullTintAssets>,
    settings: Res<AppSettings>,
    alien_q: Query<(Entity, &Alien), Without<Mesh2d>>,
) {
    let light_mode = settings.graphics.light_pools;
    for (entity, alien) in &alien_q {
        let mesh = match alien.alien_type {
            AlienType::Swarmer => assets.swarmer_mesh.clone(),
            AlienType::Skirmisher => assets.skirmisher_mesh.clone(),
            AlienType::Sniper => assets.sniper_mesh.clone(),
            AlienType::Juggernaut => assets.juggernaut_mesh.clone(),
            AlienType::AegisWeaver => assets.aegis_weaver_mesh.clone(),
            AlienType::HiveCarrier => assets.hive_carrier_mesh.clone(),
            AlienType::Mite => assets.mite_mesh.clone(),
            AlienType::Sapper => assets.sapper_mesh.clone(),
        };
        let mat = hull_tint.normal_mat.clone();

        let mut cmd = commands.entity(entity);
        cmd.insert((Mesh2d(mesh), MeshMaterial2d(mat)));
        match alien.alien_type {
            AlienType::AegisWeaver => {
                cmd.with_children(|parent| {
                    parent.spawn((
                        Mesh2d(assets.aegis_core_mesh.clone()),
                        MeshMaterial2d(assets.aegis_core_mat.clone()),
                        Transform::from_xyz(0.0, 0.0, 0.4),
                    ));
                });
            }
            AlienType::Juggernaut => {
                cmd.with_children(|parent| {
                    parent.spawn((
                        ArticulatedTurret::new(Vec2::new(4.0, 0.0), 0.7, false, 560.0),
                        Mesh2d(assets.turret_heavy_alien_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                        Transform::from_xyz(4.0, 0.0, 0.7),
                    ));
                    spawn_ambient_light_pool_child(
                        parent,
                        &assets,
                        assets.light_pool_purple_mat.clone(),
                        85.0,
                        2.1,
                        0.08,
                        light_mode,
                    );
                });
            }
            AlienType::HiveCarrier => {
                cmd.with_children(|parent| {
                    spawn_ambient_light_pool_child(
                        parent,
                        &assets,
                        assets.light_pool_purple_mat.clone(),
                        95.0,
                        1.8,
                        0.08,
                        light_mode,
                    );
                });
            }
            _ => {}
        }
    }
}

pub fn attach_ambient_ship_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    ship_q: Query<(Entity, &AmbientShip), Without<Mesh2d>>,
) {
    for (entity, ship) in &ship_q {
        match ship.kind {
            AmbientShipKind::CargoFreighter => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.freighter_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            Mesh2d(assets.player_core_mesh.clone()),
                            MeshMaterial2d(assets.freighter_glow_mat.clone()),
                            Transform::from_xyz(-30.0, 0.0, 0.3),
                        ));
                    });
            }
            AmbientShipKind::BasePatrolDrone => {
                commands.entity(entity).insert((
                    Mesh2d(assets.patrol_drone_mesh.clone()),
                    MeshMaterial2d(assets.vertex_color_mat.clone()),
                ));
            }
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn attach_fleet_unit_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    settings: Res<AppSettings>,
    fleet_q: Query<(Entity, &FleetUnit), Without<Mesh2d>>,
) {
    let flame_vis = if settings.graphics.articulated_parts {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for (entity, unit) in &fleet_q {
        match unit.kind {
            FleetUnitKind::VanguardInterceptor => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.fleet_vanguard_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            EngineFlameCone::new(Vec2::new(-11.0, 0.0), 0.65, false),
                            Mesh2d(assets.engine_flame_cone_mesh.clone()),
                            MeshMaterial2d(assets.ribbon_mat.clone()),
                            Transform::from_xyz(-11.0, 0.0, -0.2)
                                .with_scale(EngineFlameCone::resting_scale(0.65)),
                            flame_vis,
                        ));
                    });
            }
            FleetUnitKind::AegisSupportDrone => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.fleet_aegis_outer_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            CounterSpinRing { speed_rad: -1.6 },
                            Mesh2d(assets.fleet_aegis_inner_mesh.clone()),
                            MeshMaterial2d(assets.fleet_aegis_inner_mat.clone()),
                            Transform::from_xyz(0.0, 0.0, 0.5),
                        ));
                    });
            }
            FleetUnitKind::SiegeFrigate => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.fleet_siege_mesh.clone()),
                        MeshMaterial2d(assets.vertex_color_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            Mesh2d(assets.player_core_mesh.clone()),
                            MeshMaterial2d(assets.player_core_mat.clone()),
                            Transform::from_xyz(-4.0, 0.0, 0.5),
                        ));
                        parent.spawn((
                            ArticulatedTurret::new(Vec2::new(2.0, 0.0), 0.7, true, 620.0),
                            Mesh2d(assets.turret_dorsal_mesh.clone()),
                            MeshMaterial2d(assets.vertex_color_mat.clone()),
                            Transform::from_xyz(2.0, 0.0, 0.7),
                        ));
                        parent.spawn((
                            EngineFlameCone::new(Vec2::new(-21.0, 0.0), 0.95, false),
                            Mesh2d(assets.engine_flame_cone_mesh.clone()),
                            MeshMaterial2d(assets.ribbon_mat.clone()),
                            Transform::from_xyz(-21.0, 0.0, -0.2)
                                .with_scale(EngineFlameCone::resting_scale(0.95)),
                            flame_vis,
                        ));
                    });
            }
        }
    }
}
