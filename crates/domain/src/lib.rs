//! Pure Rust game rules, math, formulas, equipment/reactor logic, AI, economy, and config.
//!
//! Strict rule: ZERO `bevy` dependencies.

pub mod ai;
pub mod boss;
pub mod combat;
pub mod config;
pub mod defense;
pub mod economy;
pub mod empire;
pub mod equipment;
pub mod fleet;
pub mod guide;
pub mod industry;
pub mod loot;
pub mod math;
pub mod models;
pub mod movement;
pub mod progression;
pub mod projectile;
pub mod quests;
pub mod repair;
pub mod save;
pub mod sector;
pub mod settings;
pub mod spatial;
pub mod spawn;
pub mod status_effects;
pub mod stronghold;

pub use math::clamp as clamp_f32;
pub use models::{Faction, Position, Rect, Vec2D, Vec2d, Velocity, WorldBounds};
pub use spatial::{DEFAULT_SPATIAL_CELL_SIZE, SpatialGrid};
