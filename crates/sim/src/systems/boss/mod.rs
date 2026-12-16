//! Reusable 3-Phase Boss Engine: spawning, phase controller, telegraphed sweeping beams,
//! orbiting Shield Pylons, radial Overdrive barrages, and boss/pylon destruction & rewards.

mod ai;
mod destruction;

pub use ai::{BossAiScratch, BossEventMessages, boss_ai_and_phase_system};
pub use destruction::{BossDestructScratch, boss_and_pylon_destruction_system};

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::boss::{BossPhase, BossProfileId, boss_profile};
use domain::models::Faction;

use crate::components::{
    Boss, CombatDamageTimer, Combatant, Health, Position2D, SectorScoped, Shield, StatusEffects,
};
use crate::resources::{NextAlienId, SimRng};

/// Spawns a live 3-phase [`Boss`] entity for `profile` at `pos` with `1.0x` pool scale.
pub fn spawn_boss_entity(
    commands: &mut Commands,
    profile: BossProfileId,
    pos: Vec2,
    next_id: &mut NextAlienId,
    rng: &mut SimRng,
) -> Entity {
    spawn_boss_entity_scaled(commands, profile, pos, 1.0, next_id, rng)
}

/// Spawns a live 3-phase [`Boss`] entity for `profile` at `pos`, scaling max HP & shield by `pool_scale` (`>= 1.0`).
pub fn spawn_boss_entity_scaled(
    commands: &mut Commands,
    profile: BossProfileId,
    pos: Vec2,
    pool_scale: f32,
    next_id: &mut NextAlienId,
    rng: &mut SimRng,
) -> Entity {
    let prof = boss_profile(profile);
    let scale = if pool_scale.is_finite() {
        pool_scale.max(1.0)
    } else {
        1.0
    };
    let max_hp = prof.max_hp * scale;
    let max_shield = prof.max_shield * scale;
    let id = next_id.allocate();
    let heading = rng.next_f32() * TAU;
    let orbit_direction = if rng.next_f32() < 0.5 { 1.0 } else { -1.0 };

    commands
        .spawn((
            SectorScoped,
            Boss {
                id,
                profile,
                phase: BossPhase::Phase1Pressure,
                lockdown_completed: false,
                heading,
                orbit_direction,
                volley_cooldown: 1.4,
                beam_cooldown: 3.2,
                radial_cooldown: 2.0,
                phase3_spawn_cooldown: 4.5,
                radial_offset_toggle: false,
                pylon_orbit_angle: 0.0,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: prof.hit_radius,
                is_targetable: true,
            },
            Position2D(pos),
            Transform::from_xyz(pos.x, pos.y, 5.8).with_rotation(Quat::from_rotation_z(heading)),
            Health {
                current: max_hp,
                max: max_hp,
            },
            Shield {
                current: max_shield,
                max: max_shield,
            },
            CombatDamageTimer::default(),
            StatusEffects::default(),
        ))
        .id()
}
