//! Procedural vector asset palettes, shared 2D material batching, entity visual attachment,
//! zero-allocation NPC nameplates, and fixed-rate thruster exhaust trails.

use bevy::prelude::*;

mod animate;
mod articulated;
mod assets;
mod attach_ships;
mod attach_world;
mod nameplates;

pub use animate::{
    animate_gates_and_loot_visuals, animate_mines_and_weavers,
    sync_player_orientation_and_thrusters, update_alien_materials_and_hit_flash,
};
pub use articulated::{
    ArticulatedTurret, attach_wing_bank_trackers_system, update_articulated_turrets_system,
    update_counter_spin_rings_system, update_engine_flame_cones_system, update_wing_banking_system,
};
pub use assets::{VectorAssets, init_vector_assets};
pub use attach_ships::{
    attach_alien_visuals, attach_ambient_ship_visuals, attach_fleet_unit_visuals,
    attach_player_visuals, swap_player_hull_visuals_on_change,
};
pub use attach_world::{
    attach_asteroid_visuals, attach_factory_visuals, attach_jump_gate_visuals, attach_loot_visuals,
    attach_mine_visuals, attach_mining_bot_visuals, attach_mining_hub_visuals,
    attach_projectile_visuals, attach_rocket_visuals, attach_turret_visuals,
    attach_warp_core_visuals,
};
pub use nameplates::{spawn_npc_nameplates, sync_npc_nameplates};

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
