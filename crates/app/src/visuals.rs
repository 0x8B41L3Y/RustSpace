//! Procedural vector asset palettes, shared 2D material batching, entity visual attachment,
//! zero-allocation NPC nameplates, and fixed-rate thruster exhaust trails.

use bevy::prelude::*;
use bevy::text::FontSize;
use domain::config::{alien_display_name, is_sector_boss_or_elite, laser_ammo_stats};
use domain::defense::TurretKind;
use domain::fleet::{FleetUnitKind, fleet_unit_stats};
use domain::industry::{AsteroidGrade, FactoryKind, factory_stats};
use domain::loot::LootKind;
use domain::models::{AlienType, Faction};
use domain::progression::ShipHullId;
use domain::sector::SectorId;
use domain::status_effects::StatusEffectKind;
use sim::{
    AimState, Alien, AmbientShip, AmbientShipKind, AsteroidNode, DefenseTurret, FleetUnit,
    HomingRocket, JumpGate, LaserProjectile, LootPickup, MiningBot, MiningHub, OutpostFactory,
    Player, PlayerInput, PlayerLoadout, Position2D, ProximityMine, ShipHullChangedMessage,
    StatusEffects, WarpCore,
};

use crate::input::FleetSelection;
use crate::meshes;
use crate::vfx::{ExpandingRingVfx, HitFlash, ParticleVfx, alien_class_hdr_color};

const FIXED_TRAIL_INTERVAL_SECS: f32 = 1.0 / 60.0;

/// Shared procedural 2D vector meshes and pre-allocated HDR `ColorMaterial` palettes for 2D batching.
#[derive(Resource)]
pub struct VectorAssets {
    pub player_mesh: Handle<Mesh>,
    pub valkyrie_mesh: Handle<Mesh>,
    pub bastion_mesh: Handle<Mesh>,
    pub aegis_titan_mesh: Handle<Mesh>,
    pub player_core_mesh: Handle<Mesh>,
    pub bastion_bar_mesh: Handle<Mesh>,
    pub titan_core_mesh: Handle<Mesh>,
    pub swarmer_mesh: Handle<Mesh>,
    pub skirmisher_mesh: Handle<Mesh>,
    pub sniper_mesh: Handle<Mesh>,
    pub juggernaut_mesh: Handle<Mesh>,
    pub aegis_weaver_mesh: Handle<Mesh>,
    pub aegis_core_mesh: Handle<Mesh>,
    pub hive_carrier_mesh: Handle<Mesh>,
    pub mite_mesh: Handle<Mesh>,
    pub sapper_mesh: Handle<Mesh>,
    pub mine_mesh: Handle<Mesh>,
    pub freighter_mesh: Handle<Mesh>,
    pub patrol_drone_mesh: Handle<Mesh>,
    pub fleet_vanguard_mesh: Handle<Mesh>,
    pub fleet_aegis_outer_mesh: Handle<Mesh>,
    pub fleet_aegis_inner_mesh: Handle<Mesh>,
    pub fleet_siege_mesh: Handle<Mesh>,
    pub warp_core_mesh: Handle<Mesh>,
    pub warp_core_outer_ring_mesh: Handle<Mesh>,
    pub warp_core_inner_ring_mesh: Handle<Mesh>,
    pub turret_flak_mesh: Handle<Mesh>,
    pub turret_railgun_mesh: Handle<Mesh>,
    pub turret_cryo_mesh: Handle<Mesh>,
    pub turret_shield_mesh: Handle<Mesh>,
    pub turret_shield_ring_mesh: Handle<Mesh>,
    pub asteroid_mesh: Handle<Mesh>,
    pub asteroid_core_mesh: Handle<Mesh>,
    pub mining_hub_mesh: Handle<Mesh>,
    pub mining_hub_ring_mesh: Handle<Mesh>,
    pub mining_hub_core_mesh: Handle<Mesh>,
    pub mining_bot_mesh: Handle<Mesh>,
    pub factory_smelter_mesh: Handle<Mesh>,
    pub factory_forge_mesh: Handle<Mesh>,
    pub factory_shipyard_mesh: Handle<Mesh>,
    pub factory_core_mesh: Handle<Mesh>,
    pub rocket_mesh: Handle<Mesh>,
    pub mortar_mesh: Handle<Mesh>,
    pub bonus_box_mesh: Handle<Mesh>,
    pub cargo_drop_mesh: Handle<Mesh>,
    pub gate_outer_ring_mesh: Handle<Mesh>,
    pub gate_inner_ring_mesh: Handle<Mesh>,
    pub gate_core_mesh: Handle<Mesh>,

    // Shared hull & prop materials
    pub player_mat: Handle<ColorMaterial>,
    pub valkyrie_mat: Handle<ColorMaterial>,
    pub bastion_mat: Handle<ColorMaterial>,
    pub titan_mat: Handle<ColorMaterial>,
    pub player_core_mat: Handle<ColorMaterial>,
    pub aegis_core_mat: Handle<ColorMaterial>,
    pub freighter_mat: Handle<ColorMaterial>,
    pub freighter_glow_mat: Handle<ColorMaterial>,
    pub patrol_drone_mat: Handle<ColorMaterial>,
    pub rocket_mat: Handle<ColorMaterial>,
    pub mortar_mat: Handle<ColorMaterial>,
    pub bonus_box_mat: Handle<ColorMaterial>,
    pub cargo_drop_mat: Handle<ColorMaterial>,
    pub gate_outer_mat: Handle<ColorMaterial>,
    pub gate_inner_mat: Handle<ColorMaterial>,
    pub gate_core_mat: Handle<ColorMaterial>,

    // Shared per-AlienType base materials (eliminates per-entity materials.add churn)
    pub swarmer_mat: Handle<ColorMaterial>,
    pub skirmisher_mat: Handle<ColorMaterial>,
    pub sniper_mat: Handle<ColorMaterial>,
    pub juggernaut_mat: Handle<ColorMaterial>,
    pub aegis_weaver_mat: Handle<ColorMaterial>,
    pub hive_carrier_mat: Handle<ColorMaterial>,
    pub mite_mat: Handle<ColorMaterial>,
    pub sapper_mat: Handle<ColorMaterial>,

    // Shared combat state & mine materials
    pub hit_flash_mat: Handle<ColorMaterial>,
    pub chilled_mat: Handle<ColorMaterial>,
    pub corroded_mat: Handle<ColorMaterial>,
    pub mine_unarmed_mat: Handle<ColorMaterial>,
    pub mine_armed_mat: Handle<ColorMaterial>,
    pub debris_player_mat: Handle<ColorMaterial>,

    // Shared Personal Fleet unit materials
    pub fleet_vanguard_mat: Handle<ColorMaterial>,
    pub fleet_aegis_outer_mat: Handle<ColorMaterial>,
    pub fleet_aegis_inner_mat: Handle<ColorMaterial>,
    pub fleet_siege_mat: Handle<ColorMaterial>,

    // Shared Tower Defense Warp Core & Turret materials
    pub warp_core_mat: Handle<ColorMaterial>,
    pub warp_core_ring_mat: Handle<ColorMaterial>,
    pub defense_gate_outer_mat: Handle<ColorMaterial>,
    pub turret_flak_mat: Handle<ColorMaterial>,
    pub turret_railgun_mat: Handle<ColorMaterial>,
    pub turret_cryo_mat: Handle<ColorMaterial>,
    pub turret_shield_mat: Handle<ColorMaterial>,
    pub turret_shield_ring_mat: Handle<ColorMaterial>,

    // Shared Asteroid Resource Node & Mining Hub materials
    pub asteroid_standard_mat: Handle<ColorMaterial>,
    pub asteroid_standard_core_mat: Handle<ColorMaterial>,
    pub asteroid_rich_mat: Handle<ColorMaterial>,
    pub asteroid_rich_core_mat: Handle<ColorMaterial>,
    pub asteroid_pristine_mat: Handle<ColorMaterial>,
    pub asteroid_pristine_core_mat: Handle<ColorMaterial>,
    pub mining_hub_mat: Handle<ColorMaterial>,
    pub mining_hub_ring_mat: Handle<ColorMaterial>,
    pub mining_bot_mat: Handle<ColorMaterial>,
    pub factory_smelter_mat: Handle<ColorMaterial>,
    pub factory_smelter_core_mat: Handle<ColorMaterial>,
    pub factory_forge_mat: Handle<ColorMaterial>,
    pub factory_forge_core_mat: Handle<ColorMaterial>,
    pub factory_shipyard_mat: Handle<ColorMaterial>,
    pub factory_shipyard_core_mat: Handle<ColorMaterial>,
}

impl VectorAssets {
    #[must_use]
    pub fn alien_base_mat(&self, alien_type: AlienType) -> Handle<ColorMaterial> {
        match alien_type {
            AlienType::Swarmer => self.swarmer_mat.clone(),
            AlienType::Skirmisher => self.skirmisher_mat.clone(),
            AlienType::Sniper => self.sniper_mat.clone(),
            AlienType::Juggernaut => self.juggernaut_mat.clone(),
            AlienType::AegisWeaver => self.aegis_weaver_mat.clone(),
            AlienType::HiveCarrier => self.hive_carrier_mat.clone(),
            AlienType::Mite => self.mite_mat.clone(),
            AlienType::Sapper => self.sapper_mat.clone(),
        }
    }
}

#[derive(Component)]
pub struct PlayerHullAccent;

#[derive(Component)]
pub struct NpcNameplate {
    pub target: Entity,
    pub y_offset: f32,
}

/// Caches the status flags last written into an NPC nameplate's `Text2d` to avoid per-frame `String` allocations.
#[derive(Component, Default, Clone, Copy, PartialEq, Eq)]
pub struct NameplateCache {
    pub chilled: bool,
    pub corroded: bool,
}

#[derive(Component)]
pub struct HasNameplate;

pub fn init_vector_assets(
    mut commands: Commands,
    mut mesh_assets: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    commands.insert_resource(VectorAssets {
        player_mesh: mesh_assets.add(meshes::build_player_ship_mesh()),
        valkyrie_mesh: mesh_assets.add(meshes::build_valkyrie_ship_mesh()),
        bastion_mesh: mesh_assets.add(meshes::build_bastion_ship_mesh()),
        aegis_titan_mesh: mesh_assets.add(meshes::build_aegis_titan_ship_mesh()),
        player_core_mesh: mesh_assets.add(Circle::new(5.5)),
        bastion_bar_mesh: mesh_assets.add(Rectangle::new(5.0, 14.0)),
        titan_core_mesh: mesh_assets.add(Circle::new(10.0)),
        swarmer_mesh: mesh_assets.add(meshes::build_swarmer_mesh()),
        skirmisher_mesh: mesh_assets.add(meshes::build_skirmisher_mesh()),
        sniper_mesh: mesh_assets.add(meshes::build_sniper_mesh()),
        juggernaut_mesh: mesh_assets.add(meshes::build_juggernaut_mesh()),
        aegis_weaver_mesh: mesh_assets.add(meshes::build_aegis_weaver_mesh()),
        aegis_core_mesh: mesh_assets.add(Circle::new(6.5)),
        hive_carrier_mesh: mesh_assets.add(meshes::build_hive_carrier_mesh()),
        mite_mesh: mesh_assets.add(meshes::build_mite_mesh()),
        sapper_mesh: mesh_assets.add(meshes::build_sapper_mesh()),
        mine_mesh: mesh_assets.add(RegularPolygon::new(10.0, 8)),
        freighter_mesh: mesh_assets.add(meshes::build_cargo_freighter_mesh()),
        patrol_drone_mesh: mesh_assets.add(meshes::build_base_patrol_drone_mesh()),
        fleet_vanguard_mesh: mesh_assets.add(meshes::build_fleet_vanguard_mesh()),
        fleet_aegis_outer_mesh: mesh_assets.add(meshes::build_fleet_aegis_drone_mesh()),
        fleet_aegis_inner_mesh: mesh_assets.add(Annulus::new(5.5, 9.0)),
        fleet_siege_mesh: mesh_assets.add(meshes::build_fleet_siege_frigate_mesh()),
        warp_core_mesh: mesh_assets.add(meshes::build_warp_core_mesh()),
        warp_core_outer_ring_mesh: mesh_assets.add(Annulus::new(50.0, 58.0)),
        warp_core_inner_ring_mesh: mesh_assets.add(Annulus::new(26.0, 32.0)),
        turret_flak_mesh: mesh_assets.add(meshes::build_turret_flak_mesh()),
        turret_railgun_mesh: mesh_assets.add(meshes::build_turret_railgun_mesh()),
        turret_cryo_mesh: mesh_assets.add(meshes::build_turret_cryo_mesh()),
        turret_shield_mesh: mesh_assets.add(meshes::build_turret_shield_dome_mesh()),
        turret_shield_ring_mesh: mesh_assets.add(Annulus::new(24.0, 29.0)),
        asteroid_mesh: mesh_assets.add(meshes::build_asteroid_node_mesh()),
        asteroid_core_mesh: mesh_assets.add(meshes::build_asteroid_core_mesh()),
        mining_hub_mesh: mesh_assets.add(meshes::build_mining_hub_mesh()),
        mining_hub_ring_mesh: mesh_assets.add(Annulus::new(16.0, 23.0)),
        mining_hub_core_mesh: mesh_assets.add(Circle::new(9.5)),
        mining_bot_mesh: mesh_assets.add(meshes::build_mining_bot_mesh()),
        factory_smelter_mesh: mesh_assets.add(meshes::build_scrap_smelter_mesh()),
        factory_forge_mesh: mesh_assets.add(meshes::build_munitions_forge_mesh()),
        factory_shipyard_mesh: mesh_assets.add(meshes::build_fleet_shipyard_mesh()),
        factory_core_mesh: mesh_assets.add(Circle::new(8.5)),
        rocket_mesh: mesh_assets.add(meshes::build_rocket_mesh()),
        mortar_mesh: mesh_assets.add(Circle::new(9.0)),
        bonus_box_mesh: mesh_assets.add(meshes::build_bonus_box_mesh()),
        cargo_drop_mesh: mesh_assets.add(meshes::build_cargo_drop_mesh()),
        gate_outer_ring_mesh: mesh_assets.add(Annulus::new(94.0, 106.0)),
        gate_inner_ring_mesh: mesh_assets.add(Annulus::new(62.0, 72.0)),
        gate_core_mesh: mesh_assets.add(Circle::new(26.0)),

        player_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.1, 2.8))),
        valkyrie_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.4, 2.6, 3.2))),
        bastion_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.55, 1.8, 2.4))),
        titan_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 1.5, 2.9))),
        player_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.6, 3.2, 3.8))),
        aegis_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.4, 3.2, 3.2))),
        freighter_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.55, 0.85, 1.15))),
        freighter_glow_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.35, 1.8, 2.4))),
        patrol_drone_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.35, 1.9, 1.6))),
        rocket_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 1.4, 0.25))),
        mortar_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 1.3, 0.25))),
        bonus_box_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.8, 2.3, 0.45))),
        cargo_drop_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.7, 1.5))),
        gate_outer_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.30, 2.4, 3.2))),
        gate_inner_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.9, 0.45, 3.2))),
        gate_core_mat: materials.add(ColorMaterial::from_color(Color::srgba(
            0.35, 1.6, 2.4, 0.35,
        ))),

        swarmer_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::Swarmer,
        ))),
        skirmisher_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::Skirmisher,
        ))),
        sniper_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::Sniper,
        ))),
        juggernaut_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::Juggernaut,
        ))),
        aegis_weaver_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::AegisWeaver,
        ))),
        hive_carrier_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::HiveCarrier,
        ))),
        mite_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::Mite,
        ))),
        sapper_mat: materials.add(ColorMaterial::from_color(alien_class_hdr_color(
            AlienType::Sapper,
        ))),

        hit_flash_mat: materials.add(ColorMaterial::from_color(Color::srgb(4.0, 4.0, 4.0))),
        chilled_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.4, 2.4, 3.2))),
        corroded_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.6, 2.8, 0.4))),
        mine_unarmed_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.85, 0.14, 0.18))),
        mine_armed_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 0.28, 0.30))),
        debris_player_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.4, 3.2))),

        fleet_vanguard_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.85, 2.5, 3.2))),
        fleet_aegis_outer_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.25, 2.8, 2.1))),
        fleet_aegis_inner_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.85, 3.2, 2.9))),
        fleet_siege_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.42, 1.55, 2.65))),

        warp_core_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.55, 2.8, 3.4))),
        warp_core_ring_mat: materials.add(ColorMaterial::from_color(Color::srgb(3.2, 2.2, 0.45))),
        defense_gate_outer_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(3.1, 2.1, 0.45))),
        turret_flak_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.6, 1.75, 0.45))),
        turret_railgun_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 2.7, 3.4))),
        turret_cryo_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.55, 2.4, 3.6))),
        turret_shield_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.30, 2.6, 1.9))),
        turret_shield_ring_mat: materials.add(ColorMaterial::from_color(Color::srgba(
            0.25, 2.8, 2.2, 0.45,
        ))),

        asteroid_standard_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.55, 0.52, 0.46))),
        asteroid_standard_core_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(1.75, 1.25, 0.42))),
        asteroid_rich_mat: materials.add(ColorMaterial::from_color(Color::srgb(1.15, 0.82, 0.24))),
        asteroid_rich_core_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(2.9, 2.05, 0.35))),
        asteroid_pristine_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.72, 0.30, 1.25))),
        asteroid_pristine_core_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(3.0, 0.65, 3.2))),
        mining_hub_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.45, 1.45, 1.95))),
        mining_hub_ring_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.5, 1.85, 0.38))),
        mining_bot_mat: materials.add(ColorMaterial::from_color(Color::srgb(2.4, 2.0, 0.55))),
        factory_smelter_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(1.85, 0.72, 0.22))),
        factory_smelter_core_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(3.2, 1.55, 0.30))),
        factory_forge_mat: materials.add(ColorMaterial::from_color(Color::srgb(0.32, 1.35, 2.65))),
        factory_forge_core_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.65, 2.75, 3.4))),
        factory_shipyard_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.28, 1.95, 1.45))),
        factory_shipyard_core_mat: materials
            .add(ColorMaterial::from_color(Color::srgb(0.45, 3.0, 2.45))),
    });
}

fn apply_player_hull_visuals(
    commands: &mut Commands,
    entity: Entity,
    hull: ShipHullId,
    assets: &VectorAssets,
) {
    let (mesh, mat) = match hull {
        ShipHullId::DartMk1 => (assets.player_mesh.clone(), assets.player_mat.clone()),
        ShipHullId::Valkyrie => (assets.valkyrie_mesh.clone(), assets.valkyrie_mat.clone()),
        ShipHullId::Bastion => (assets.bastion_mesh.clone(), assets.bastion_mat.clone()),
        ShipHullId::AegisTitan => (assets.aegis_titan_mesh.clone(), assets.titan_mat.clone()),
    };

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
            }
            ShipHullId::Valkyrie => {
                for y in [-8.0_f32, 8.0_f32] {
                    parent.spawn((
                        PlayerHullAccent,
                        Mesh2d(assets.player_core_mesh.clone()),
                        MeshMaterial2d(assets.player_core_mat.clone()),
                        Transform::from_xyz(-16.0, y, 0.5).with_scale(Vec3::splat(0.75)),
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

    commands.spawn(ExpandingRingVfx {
        origin: pos.0,
        max_radius: 130.0,
        elapsed: 0.0,
        duration: 0.36,
        color: Color::srgb(0.45, 2.8, 3.6),
    });
}

pub fn attach_alien_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    alien_q: Query<(Entity, &Alien), Without<Mesh2d>>,
) {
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
        let mat = assets.alien_base_mat(alien.alien_type);

        let mut cmd = commands.entity(entity);
        cmd.insert((Mesh2d(mesh), MeshMaterial2d(mat)));
        if alien.alien_type == AlienType::AegisWeaver {
            cmd.with_children(|parent| {
                parent.spawn((
                    Mesh2d(assets.aegis_core_mesh.clone()),
                    MeshMaterial2d(assets.aegis_core_mat.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.4),
                ));
            });
        }
    }
}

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
                        MeshMaterial2d(assets.freighter_mat.clone()),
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
                    MeshMaterial2d(assets.patrol_drone_mat.clone()),
                ));
            }
        }
    }
}

/// Spins mines/weavers, swaps mine material handle when armed, and pulses the single shared armed material.
pub fn animate_mines_and_weavers(
    time: Res<Time>,
    assets: Res<VectorAssets>,
    mut materials: ResMut<Assets<ColorMaterial>>,
    mut mine_q: Query<(
        &ProximityMine,
        &mut MeshMaterial2d<ColorMaterial>,
        &mut Transform,
    )>,
    mut weaver_q: Query<(&Alien, &mut Transform), Without<ProximityMine>>,
) {
    let elapsed = time.elapsed_secs();
    let dt = time.delta_secs();

    // Pulse the single shared armed-mine ColorMaterial once per frame for full 2D batching
    if let Some(mut armed_mat) = materials.get_mut(&assets.mine_armed_mat) {
        let flash = 0.5 + 0.5 * (elapsed * 14.0).sin();
        armed_mat.color = Color::srgb(1.6 + 2.2 * flash, 0.12 + 0.25 * flash, 0.16 + 0.2 * flash);
    }

    for (mine, mut mat_handle, mut transform) in &mut mine_q {
        transform.rotate_z(1.4 * dt);
        let desired = if mine.arm_timer <= 0.0 {
            &assets.mine_armed_mat
        } else {
            &assets.mine_unarmed_mat
        };
        if mat_handle.0 != *desired {
            mat_handle.0 = desired.clone();
        }
    }

    for (alien, mut transform) in &mut weaver_q {
        if alien.alien_type == AlienType::AegisWeaver {
            transform.rotation = Quat::from_rotation_z(elapsed * 1.8);
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn spawn_npc_nameplates(
    mut commands: Commands,
    alien_q: Query<(Entity, &Alien, &Position2D), Without<HasNameplate>>,
    ambient_q: Query<(Entity, &AmbientShip, &Position2D), Without<HasNameplate>>,
    fleet_q: Query<(Entity, &FleetUnit, &Position2D), Without<HasNameplate>>,
    hub_q: Query<(Entity, &MiningHub, &Position2D), Without<HasNameplate>>,
    factory_q: Query<(Entity, &OutpostFactory, &Position2D), Without<HasNameplate>>,
    asteroid_q: Query<(Entity, &AsteroidNode, &Position2D), Without<HasNameplate>>,
) {
    for (entity, alien, pos) in &alien_q {
        commands.entity(entity).insert(HasNameplate);
        let label = alien_display_name(alien.alien_type);
        let color = if is_sector_boss_or_elite(alien.alien_type) {
            Color::srgb(0.95, 0.38, 0.52)
        } else {
            Color::srgb(0.95, 0.72, 0.35)
        };
        let y_offset = match alien.alien_type {
            AlienType::Mite => 20.0,
            AlienType::Juggernaut | AlienType::HiveCarrier => 52.0,
            _ => 34.0,
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, ship, pos) in &ambient_q {
        commands.entity(entity).insert(HasNameplate);
        let (label, y_offset) = match ship.kind {
            AmbientShipKind::CargoFreighter => ("CARGO FREIGHTER", 28.0),
            AmbientShipKind::BasePatrolDrone => ("BASE PATROL", 24.0),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgb(0.62, 0.78, 0.85)),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, unit, pos) in &fleet_q {
        commands.entity(entity).insert(HasNameplate);
        let y_offset = match unit.kind {
            FleetUnitKind::SiegeFrigate => 36.0,
            _ => 28.0,
        };
        let label = fleet_unit_stats(unit.kind).display_name;
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgb(0.55, 0.92, 1.0)),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, _, pos) in &hub_q {
        commands.entity(entity).insert(HasNameplate);
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset: 54.0,
            },
            NameplateCache::default(),
            Text2d::new("MINING HUB"),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.88, 0.35)),
            Transform::from_xyz(pos.0.x, pos.0.y - 54.0, 12.0),
        ));
    }

    for (entity, factory, pos) in &factory_q {
        commands.entity(entity).insert(HasNameplate);
        let stats = factory_stats(factory.kind);
        let y_offset = stats.hit_radius + 14.0;
        let color = match factory.kind {
            FactoryKind::ScrapSmelter => Color::srgb(1.0, 0.68, 0.30),
            FactoryKind::MunitionsForge => Color::srgb(0.45, 0.88, 1.0),
            FactoryKind::FleetShipyard => Color::srgb(0.35, 1.0, 0.72),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(stats.display_name),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, node, pos) in &asteroid_q {
        commands.entity(entity).insert(HasNameplate);
        let y_offset = node.radius + 14.0;
        let color = match node.grade {
            AsteroidGrade::Standard => Color::srgb(0.75, 0.72, 0.58),
            AsteroidGrade::Rich => Color::srgb(1.0, 0.82, 0.32),
            AsteroidGrade::Pristine => Color::srgb(0.95, 0.52, 1.0),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(node.grade.display_name()),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 11.0),
        ));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_npc_nameplates(
    mut commands: Commands,
    fleet_selection: Res<FleetSelection>,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    alien_q: Query<(&Alien, &Position2D, &StatusEffects), Without<NpcNameplate>>,
    ambient_q: Query<&Position2D, (With<AmbientShip>, Without<NpcNameplate>)>,
    fleet_q: Query<(&FleetUnit, &Position2D), Without<NpcNameplate>>,
    hub_q: Query<&Position2D, (With<MiningHub>, Without<NpcNameplate>)>,
    factory_q: Query<&Position2D, (With<OutpostFactory>, Without<NpcNameplate>)>,
    asteroid_q: Query<&Position2D, (With<AsteroidNode>, Without<NpcNameplate>)>,
    mut plates_q: Query<
        (
            Entity,
            &NpcNameplate,
            &mut NameplateCache,
            &mut Transform,
            &mut Text2d,
            &mut Visibility,
        ),
        Without<Camera2d>,
    >,
) {
    let (cam_scale, viewport) = camera_q.single().ok().map_or((1.0, None), |(tf, proj)| {
        let scale = match proj {
            Projection::Orthographic(ortho) => ortho.scale,
            _ => 1.0,
        };
        (
            scale,
            Some(crate::gizmos::compute_visible_aabb_with_margin(
                tf, proj, 140.0,
            )),
        )
    });
    let in_view = |p: Vec2| viewport.is_none_or(|v| v.contains(p));
    let total_fleet = fleet_q.iter().count();
    let hide_mass_fleet_plates = total_fleet > 24 || cam_scale > 1.8;

    for (plate_entity, plate, mut cache, mut transform, mut text, mut vis) in &mut plates_q {
        if let Ok((alien, pos, status)) = alien_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis == Visibility::Hidden {
                continue;
            }
            transform.translation.x = pos.0.x;
            transform.translation.y = pos.0.y - plate.y_offset;
            transform.rotation = Quat::IDENTITY;

            let chilled = status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0);
            let corroded = status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0);

            if chilled != cache.chilled || corroded != cache.corroded {
                cache.chilled = chilled;
                cache.corroded = corroded;
                let base = alien_display_name(alien.alien_type);
                text.0 = match (chilled, corroded) {
                    (true, true) => format!("{base} [CHILL][ACID]"),
                    (true, false) => format!("{base} [CHILL]"),
                    (false, true) => format!("{base} [ACID]"),
                    (false, false) => base.to_string(),
                };
            }
        } else if let Ok(pos) = ambient_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                transform.translation.x = pos.0.x;
                transform.translation.y = pos.0.y - plate.y_offset;
                transform.rotation = Quat::IDENTITY;
            }
        } else if let Ok((unit, pos)) = fleet_q.get(plate.target) {
            let is_selected = fleet_selection.is_selected(unit.id);
            let desired_vis = if !in_view(pos.0) || (hide_mass_fleet_plates && !is_selected) {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                transform.translation.x = pos.0.x;
                transform.translation.y = pos.0.y - plate.y_offset;
                transform.rotation = Quat::IDENTITY;
            }
        } else if let Ok(pos) = hub_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                transform.translation.x = pos.0.x;
                transform.translation.y = pos.0.y - plate.y_offset;
                transform.rotation = Quat::IDENTITY;
            }
        } else if let Ok(pos) = factory_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                transform.translation.x = pos.0.x;
                transform.translation.y = pos.0.y - plate.y_offset;
                transform.rotation = Quat::IDENTITY;
            }
        } else if let Ok(pos) = asteroid_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                transform.translation.x = pos.0.x;
                transform.translation.y = pos.0.y - plate.y_offset;
                transform.rotation = Quat::IDENTITY;
            }
        } else {
            commands.entity(plate_entity).despawn();
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn attach_fleet_unit_visuals(
    mut commands: Commands,
    assets: Res<VectorAssets>,
    fleet_q: Query<(Entity, &FleetUnit), Without<Mesh2d>>,
) {
    for (entity, unit) in &fleet_q {
        match unit.kind {
            FleetUnitKind::VanguardInterceptor => {
                commands.entity(entity).insert((
                    Mesh2d(assets.fleet_vanguard_mesh.clone()),
                    MeshMaterial2d(assets.fleet_vanguard_mat.clone()),
                ));
            }
            FleetUnitKind::AegisSupportDrone => {
                commands
                    .entity(entity)
                    .insert((
                        Mesh2d(assets.fleet_aegis_outer_mesh.clone()),
                        MeshMaterial2d(assets.fleet_aegis_outer_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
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
                        MeshMaterial2d(assets.fleet_siege_mat.clone()),
                    ))
                    .with_children(|parent| {
                        parent.spawn((
                            Mesh2d(assets.player_core_mesh.clone()),
                            MeshMaterial2d(assets.player_core_mat.clone()),
                            Transform::from_xyz(-4.0, 0.0, 0.5),
                        ));
                    });
            }
        }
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

pub fn animate_gates_and_loot_visuals(
    time: Res<Time>,
    mut loot_q: Query<(&LootPickup, &mut Transform), Without<JumpGate>>,
    mut gate_q: Query<&mut Transform, With<JumpGate>>,
) {
    let dt = time.delta_secs();
    let elapsed = time.elapsed_secs();

    for (pickup, mut transform) in &mut loot_q {
        let spin_speed = match pickup.kind {
            LootKind::BonusBox => 1.8,
            LootKind::CargoDrop => 2.6,
        };
        transform.rotate_z(spin_speed * dt);
        let pulse = 1.0 + 0.10 * (elapsed * 4.0).sin();
        transform.scale = Vec3::splat(pulse);
    }

    for mut transform in &mut gate_q {
        transform.rotate_z(0.55 * dt);
    }
}

/// Syncs flagship heading and spawns thruster exhaust particles at a fixed 60 Hz cadence.
pub fn sync_player_orientation_and_thrusters(
    mut commands: Commands,
    time: Res<Time>,
    input: Res<PlayerInput>,
    mut exhaust_timer: Local<f32>,
    mut player_q: Query<(&Position2D, &AimState, &mut Transform), With<Player>>,
) {
    let Ok((pos, aim, mut transform)) = player_q.single_mut() else {
        return;
    };
    transform.rotation = Quat::from_rotation_z(aim.angle);

    if input.move_axis.length_squared() > 0.01 {
        *exhaust_timer += time.delta_secs();
        if *exhaust_timer >= FIXED_TRAIL_INTERVAL_SECS {
            *exhaust_timer =
                (*exhaust_timer - FIXED_TRAIL_INTERVAL_SECS).min(FIXED_TRAIL_INTERVAL_SECS);
            let back = Vec2::new(-aim.angle.cos(), -aim.angle.sin());
            let spawn = pos.0 + back * 18.0;
            commands.spawn((
                Sprite::from_color(Color::srgb(0.4, 2.2, 3.2), Vec2::splat(4.5)),
                Transform::from_xyz(spawn.x, spawn.y, 7.0),
                ParticleVfx {
                    velocity: back * 90.0,
                    elapsed: 0.0,
                    duration: 0.16,
                    base_color: Color::srgb(0.4, 2.2, 3.2),
                },
            ));
        }
    } else {
        *exhaust_timer = 0.0;
    }
}

/// Swaps shared `MeshMaterial2d<ColorMaterial>` handles on aliens for hit-flash and status effects.
#[allow(clippy::type_complexity)]
pub fn update_alien_materials_and_hit_flash(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<VectorAssets>,
    mut alien_q: Query<(
        Entity,
        &Alien,
        &mut MeshMaterial2d<ColorMaterial>,
        &StatusEffects,
        Option<&mut HitFlash>,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, alien, mut mat_handle, status, hit_flash) in &mut alien_q {
        let mut is_flashing = false;
        if let Some(mut flash) = hit_flash {
            flash.0 -= dt;
            if flash.0 <= 0.0 {
                commands.entity(entity).remove::<HitFlash>();
            } else {
                is_flashing = true;
            }
        }

        let desired = if is_flashing {
            assets.hit_flash_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
        {
            assets.chilled_mat.clone()
        } else if status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
        {
            assets.corroded_mat.clone()
        } else {
            assets.alien_base_mat(alien.alien_type)
        };

        if mat_handle.0 != desired {
            mat_handle.0 = desired;
        }
    }
}

fn hdr_hex_color(hex: u32, boost: f32) -> Color {
    let r = (((hex >> 16) & 0xff) as f32 / 255.0) * boost;
    let g = (((hex >> 8) & 0xff) as f32 / 255.0) * boost;
    let b = ((hex & 0xff) as f32 / 255.0) * boost;
    Color::srgb(r, g, b)
}
