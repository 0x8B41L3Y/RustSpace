use bevy::prelude::*;
use domain::models::AlienType;

use crate::meshes;
use crate::vfx::alien_class_hdr_color;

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
