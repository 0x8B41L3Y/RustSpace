//! Alien status effects, tactical AI movement/firing, per-archetype telegraphs,
//! coordinated squad aggro/respawns, and heading updates.

mod attacks;
mod movement;
mod respawn;
mod status_effects;

pub use movement::{AlienAiScratch, alien_ai_system};
pub use respawn::alien_respawn_system;
pub use status_effects::tick_status_effects_system;
