//! Status effects (Cryo Chill, Acid Corrode) and Arc Chain Lightning targeting.

use serde::{Deserialize, Serialize};

use crate::config::{CHILL_DURATION_MS, CHILL_SLOW_FACTOR, CORRODE_DPS, CORRODE_DURATION_MS};
use crate::math::distance_squared;
use crate::models::{LaserAmmoType, Position};

/// Status effect category applied to enemies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StatusEffectKind {
    /// Slows enemy movement speed (applied by Cryo / X2).
    Chill,
    /// Deals damage over time (applied by Acid / X3).
    Corrode,
}

/// Active status effect instance on an enemy.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ActiveStatusEffect {
    pub kind: StatusEffectKind,
    /// Remaining duration in milliseconds.
    pub remaining_ms: f32,
    /// Effect strength: slow ratio (0..1) for `Chill`, DPS for `Corrode`.
    pub magnitude: f32,
}

/// Candidate target for Arc (`X4`) Chain Lightning jumps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChainLightningCandidate {
    pub id: u64,
    pub position: Position,
}

/// Applies or refreshes the status effect associated with `ammo`.
/// - `LaserAmmoType::Cryo` applies/refreshes `Chill`.
/// - `LaserAmmoType::Acid` applies/refreshes `Corrode`.
/// - Other ammo types do not add status effects.
pub fn apply_ammo_status_effect(effects: &mut Vec<ActiveStatusEffect>, ammo: LaserAmmoType) {
    let incoming = match ammo {
        LaserAmmoType::Cryo => ActiveStatusEffect {
            kind: StatusEffectKind::Chill,
            remaining_ms: CHILL_DURATION_MS,
            magnitude: CHILL_SLOW_FACTOR,
        },
        LaserAmmoType::Acid => ActiveStatusEffect {
            kind: StatusEffectKind::Corrode,
            remaining_ms: CORRODE_DURATION_MS,
            magnitude: CORRODE_DPS,
        },
        LaserAmmoType::Plasma | LaserAmmoType::Arc | LaserAmmoType::Sab => return,
    };

    if let Some(existing) = effects.iter_mut().find(|e| e.kind == incoming.kind) {
        existing.remaining_ms = existing.remaining_ms.max(incoming.remaining_ms);
        existing.magnitude = existing.magnitude.max(incoming.magnitude);
    } else {
        effects.push(incoming);
    }
}

/// Advances all effect timers by `dt_ms` and prunes expired effects (`remaining_ms <= 0.0`).
pub fn prune_expired_effects(effects: &mut Vec<ActiveStatusEffect>, dt_ms: f32) {
    let delta = dt_ms.max(0.0);
    for effect in effects.iter_mut() {
        effect.remaining_ms -= delta;
    }
    effects.retain(|e| e.remaining_ms > 0.0);
}

/// Computes effective enemy movement speed after applying any active `Chill` slow.
#[must_use]
pub fn calculate_effective_enemy_speed(base_speed: f32, effects: &[ActiveStatusEffect]) -> f32 {
    let max_slow = effects
        .iter()
        .filter(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0)
        .map(|e| e.magnitude.clamp(0.0, 0.9))
        .fold(0.0_f32, f32::max);

    base_speed * (1.0 - max_slow)
}

/// Computes total `Corrode` damage-over-time dealt during `dt_secs`.
#[must_use]
pub fn calculate_corrosion_tick_damage(effects: &[ActiveStatusEffect], dt_secs: f32) -> f32 {
    let dt = dt_secs.max(0.0);
    effects
        .iter()
        .filter(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0)
        .map(|e| e.magnitude.max(0.0) * dt)
        .sum()
}

/// Greedily selects up to `max_jumps` secondary targets for Arc (`X4`) Chain Lightning,
/// bouncing from the current hit position to the nearest unvisited candidate within `jump_radius`.
#[must_use]
pub fn find_chain_lightning_targets(
    primary_id: u64,
    primary_pos: Position,
    candidates: &[ChainLightningCandidate],
    max_jumps: usize,
    jump_radius: f32,
) -> Vec<u64> {
    let radius_sq = jump_radius.max(0.0) * jump_radius.max(0.0);
    let mut visited = Vec::with_capacity(max_jumps + 1);
    visited.push(primary_id);

    let mut result = Vec::with_capacity(max_jumps);
    let mut current_pos = primary_pos;

    for _ in 0..max_jumps {
        let next = candidates
            .iter()
            .filter(|c| !visited.contains(&c.id))
            .filter_map(|c| {
                let d_sq = distance_squared(current_pos, c.position);
                (d_sq <= radius_sq).then_some((c, d_sq))
            })
            .min_by(|(_, a), (_, b)| a.total_cmp(b));

        match next {
            Some((target, _)) => {
                visited.push(target.id);
                result.push(target.id);
                current_pos = target.position;
            }
            None => break,
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;

    #[test]
    fn cryo_and_acid_apply_refresh_and_prune_when_expired() {
        let mut effects = Vec::new();
        apply_ammo_status_effect(&mut effects, LaserAmmoType::Plasma);
        assert!(effects.is_empty());

        apply_ammo_status_effect(&mut effects, LaserAmmoType::Cryo);
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].kind, StatusEffectKind::Chill);

        // Advance partially, then refresh
        prune_expired_effects(&mut effects, 1_500.0);
        assert!(approximately(
            effects[0].remaining_ms,
            CHILL_DURATION_MS - 1_500.0,
            1e-4
        ));

        apply_ammo_status_effect(&mut effects, LaserAmmoType::Cryo);
        assert_eq!(effects.len(), 1);
        assert!(approximately(
            effects[0].remaining_ms,
            CHILL_DURATION_MS,
            1e-4
        ));

        // Expire completely
        prune_expired_effects(&mut effects, CHILL_DURATION_MS + 1.0);
        assert!(effects.is_empty());
    }

    #[test]
    fn chill_slows_speed_and_corrode_deals_dot() {
        let mut effects = Vec::new();
        apply_ammo_status_effect(&mut effects, LaserAmmoType::Cryo);
        apply_ammo_status_effect(&mut effects, LaserAmmoType::Acid);

        let slowed = calculate_effective_enemy_speed(100.0, &effects);
        assert!(approximately(
            slowed,
            100.0 * (1.0 - CHILL_SLOW_FACTOR),
            1e-4
        ));

        let dot = calculate_corrosion_tick_damage(&effects, 0.5);
        assert!(approximately(dot, CORRODE_DPS * 0.5, 1e-4));

        // Expired effects do not apply slow or DoT
        let expired = vec![ActiveStatusEffect {
            kind: StatusEffectKind::Chill,
            remaining_ms: 0.0,
            magnitude: 0.5,
        }];
        assert!(approximately(
            calculate_effective_enemy_speed(100.0, &expired),
            100.0,
            1e-4
        ));
    }

    #[test]
    fn chain_lightning_bounces_to_nearest_unvisited_targets_within_radius() {
        let candidates = [
            ChainLightningCandidate {
                id: 1,
                position: Position::new(0.0, 0.0),
            },
            ChainLightningCandidate {
                id: 2,
                position: Position::new(100.0, 0.0),
            },
            ChainLightningCandidate {
                id: 3,
                position: Position::new(220.0, 0.0),
            },
            ChainLightningCandidate {
                id: 4,
                position: Position::new(900.0, 0.0),
            },
        ];

        let hits = find_chain_lightning_targets(1, Position::new(0.0, 0.0), &candidates, 3, 150.0);
        assert_eq!(hits, vec![2, 3]);
    }
}
