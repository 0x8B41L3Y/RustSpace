//! Combat damage application, alien destruction rewards, and player death/respawn handling.

mod damage;
mod destruction;
mod repair;

pub(crate) use damage::{CombatHitContext, CombatHitParams, apply_combat_hit};
pub use damage::{CombatHitMessages, CombatHitScratch, CombatantHitQuery};
pub use destruction::{
    PlayerRespawnResources, alien_destruction_system, player_death_and_respawn_system,
};
pub use repair::entity_shield_and_fleet_repair_system;
