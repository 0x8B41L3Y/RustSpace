//! Personal Fleet recruitment, dismissal, stance management, boid-flocking AI,
//! allied shield-tether support, Sector Sweep orchestration, cross-sector transit,
//! and destruction handling.

mod ai;
mod ai_goals;
mod commands;
mod sweep;
mod transit;

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats};
use domain::models::Faction;

use crate::components::{
    CombatDamageTimer, Combatant, FireCooldown, FleetOrder, FleetStance, FleetUnit, Health,
    Position2D, Shield,
};
use crate::messages::FleetUnitDestroyedMessage;
use crate::resources::FleetCommandState;

pub use ai::fleet_ai_system;
pub use commands::{FleetCommandMessages, process_fleet_commands_system};
pub use sweep::{
    SectorSweepCommandMessages, process_sector_sweep_commands_system, sector_sweep_reinforce_system,
};
pub use transit::fleet_transit_system;

pub const FLEET_SEPARATION_RADIUS: f32 = 65.0;
pub const FLEET_FORMATION_SPACING: f32 = 72.0;
pub const FLEET_ENGAGE_SCAN_RANGE: f32 = 500.0;
pub const FLEET_ARRIVAL_RADIUS: f32 = 18.0;
pub const GARRISON_INTERCEPT_RADIUS: f32 = 560.0;
pub const SWEEP_SCAN_RADIUS: f32 = 950.0;
pub const SWEEP_EXPANDED_SCAN_RADIUS: f32 = 2_200.0;
pub const SWEEP_WAYPOINT_ARRIVAL_RADIUS: f32 = 140.0;

/// Spawn configuration for [`spawn_fleet_unit`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct FleetSpawnParams {
    pub kind: FleetUnitKind,
    pub pos: Vec2,
    pub heading: f32,
    pub slot_index: usize,
    pub order: FleetOrder,
    pub assignment: FleetAssignment,
    pub hp_override: Option<f32>,
    pub shield_override: Option<f32>,
}

/// Spawns a single allied [`FleetUnit`] entity with unified `Faction::Player` [`Combatant`] components.
pub(crate) fn spawn_fleet_unit(
    commands: &mut Commands,
    fleet_state: &mut FleetCommandState,
    params: FleetSpawnParams,
) -> Entity {
    let stats = fleet_unit_stats(params.kind);
    let id = fleet_state.allocate_unit_id();
    let hp = params.hp_override.unwrap_or(stats.hp).clamp(1.0, stats.hp);
    let shield = params
        .shield_override
        .unwrap_or(stats.shield)
        .clamp(0.0, stats.shield);

    commands
        .spawn((
            FleetUnit {
                id,
                kind: params.kind,
                heading: params.heading,
                order: params.order,
                slot_index: params.slot_index,
                assignment: params.assignment,
                sweep_patrol_index: params.slot_index % 6,
            },
            Combatant {
                faction: Faction::Player,
                hit_radius: stats.hit_radius,
                is_targetable: true,
            },
            Position2D(params.pos),
            Transform::from_xyz(params.pos.x, params.pos.y, 7.0)
                .with_rotation(Quat::from_rotation_z(params.heading)),
            Health {
                current: hp,
                max: stats.hp,
            },
            Shield {
                current: shield,
                max: stats.shield,
            },
            CombatDamageTimer::default(),
            FireCooldown(0.0),
        ))
        .id()
}

/// Converts a [`FleetStance`] into the corresponding default [`FleetOrder`] for a unit at `pos`.
#[must_use]
pub const fn default_order_for_stance(stance: FleetStance, pos: Vec2) -> FleetOrder {
    match stance {
        FleetStance::Escort | FleetStance::Engage => FleetOrder::EscortFlagship,
        FleetStance::Hold => FleetOrder::HoldPosition(pos),
    }
}

/// Emits [`FleetUnitDestroyedMessage`] and despawns destroyed [`FleetUnit`] entities.
pub fn fleet_destruction_system(
    mut commands: Commands,
    mut destroyed_msgs: MessageWriter<FleetUnitDestroyedMessage>,
    fleet_q: Query<(Entity, &FleetUnit, &Position2D, &Health)>,
) {
    for (entity, unit, pos, health) in &fleet_q {
        if is_destroyed(health.current) {
            destroyed_msgs.write(FleetUnitDestroyedMessage {
                unit_id: unit.id,
                kind: unit.kind,
                position: pos.0,
            });
            commands.entity(entity).despawn();
        }
    }
}
