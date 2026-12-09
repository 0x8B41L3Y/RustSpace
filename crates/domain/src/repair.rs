//! Pure auto-repair logic for hull HP and shield regeneration.

/// Shared out-of-combat shield regeneration delay (seconds) for ships, aliens, bots, and structures.
pub const ENTITY_SHIELD_REGEN_DELAY_SECS: f32 = 6.0;
/// Shared out-of-combat shield regeneration rate (fraction of `max_shield` per second) for mobile ships/aliens/bots.
pub const SHIP_SHIELD_REGEN_RATE_PER_SEC: f32 = 0.08;
/// Shared out-of-combat shield regeneration rate (fraction of `max_shield` per second) for structures.
pub const STRUCTURE_SHIELD_REGEN_RATE_PER_SEC: f32 = 0.06;
/// Shared out-of-combat hull auto-repair delay (seconds) for allied fleet units.
pub const FLEET_HULL_REPAIR_DELAY_SECS: f32 = 8.0;
/// Shared out-of-combat hull auto-repair rate (fraction of `max_hp` per second) for allied fleet units.
pub const FLEET_HULL_REPAIR_RATE_PER_SEC: f32 = 0.05;

/// Output of a single auto-repair tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairState {
    pub is_repairing: bool,
    pub hp_gain: f32,
    pub shield_gain: f32,
}

/// Updated HP and shield values after applying a repair tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepairedValues {
    pub new_hp: f32,
    pub new_shield: f32,
}

/// Returns `true` if auto-repair should activate: the entity is damaged (HP or shield below max)
/// and strictly more than `effective_regen_delay_ms` has elapsed since `last_hit_time_ms`.
#[must_use]
pub fn should_start_repair(
    current_hp: f32,
    max_hp: f32,
    current_time_ms: f32,
    last_hit_time_ms: f32,
    effective_regen_delay_ms: f32,
    shield: Option<(f32, f32)>,
) -> bool {
    if !needs_repair(current_hp, max_hp, shield) {
        return false;
    }
    (current_time_ms - last_hit_time_ms) > effective_regen_delay_ms
}

/// Returns `true` if both HP and optional shield are at or above maximum.
#[must_use]
pub fn should_stop_repair(current_hp: f32, max_hp: f32, shield: Option<(f32, f32)>) -> bool {
    match shield {
        Some((cur, max)) => current_hp >= max_hp && cur >= max,
        None => current_hp >= max_hp,
    }
}

/// Returns `true` if HP or optional shield is below maximum.
#[must_use]
pub fn needs_repair(current_hp: f32, max_hp: f32, shield: Option<(f32, f32)>) -> bool {
    match shield {
        Some((cur, max)) => current_hp < max_hp || cur < max,
        None => current_hp < max_hp,
    }
}

/// Calculates HP and shield gains for one repair tick (clamped to remaining deficit).
/// `shield_regen_rate` is a fraction of `max_shield` per tick (e.g., `0.02` = 2%).
#[must_use]
pub fn calculate_repair_tick(
    current_hp: f32,
    current_shield: f32,
    max_hp: f32,
    max_shield: f32,
    hp_regen_rate: f32,
    shield_regen_rate: f32,
    is_repairing: bool,
) -> RepairState {
    if !is_repairing {
        return RepairState {
            is_repairing: false,
            hp_gain: 0.0,
            shield_gain: 0.0,
        };
    }

    let hp_gain = hp_regen_rate.min((max_hp - current_hp).max(0.0)).max(0.0);
    let shield_step = shield_regen_rate.max(0.0) * max_shield.max(0.0);
    let shield_gain = shield_step
        .min((max_shield - current_shield).max(0.0))
        .max(0.0);

    RepairState {
        is_repairing: true,
        hp_gain,
        shield_gain,
    }
}

/// Applies `hp_gain` and `shield_gain`, clamping to `max_hp` and `max_shield`.
#[must_use]
pub fn apply_repair(
    current_hp: f32,
    current_shield: f32,
    max_hp: f32,
    max_shield: f32,
    hp_gain: f32,
    shield_gain: f32,
) -> RepairedValues {
    RepairedValues {
        new_hp: (current_hp + hp_gain.max(0.0)).min(max_hp),
        new_shield: (current_shield + shield_gain.max(0.0)).min(max_shield),
    }
}

/// Remaining milliseconds before auto-repair can begin (`0.0` when ready).
#[must_use]
pub fn time_until_repair(
    current_time_ms: f32,
    last_hit_time_ms: f32,
    effective_regen_delay_ms: f32,
) -> f32 {
    (effective_regen_delay_ms - (current_time_ms - last_hit_time_ms)).max(0.0)
}

/// Computes out-of-combat shield or hull regeneration over `dt_secs`.
///
/// Returns `current` unchanged if `secs_since_damage < delay_secs`, `current >= max`,
/// or any numerical input is invalid/non-positive; otherwise returns `(current + gain).min(max)`.
#[must_use]
pub fn calculate_out_of_combat_regen(
    current: f32,
    max: f32,
    secs_since_damage: f32,
    delay_secs: f32,
    rate_ratio_per_sec: f32,
    dt_secs: f32,
) -> f32 {
    if !current.is_finite()
        || !max.is_finite()
        || !secs_since_damage.is_finite()
        || !delay_secs.is_finite()
        || !rate_ratio_per_sec.is_finite()
        || !dt_secs.is_finite()
        || max <= 0.0
        || current >= max
        || secs_since_damage < delay_secs
        || rate_ratio_per_sec <= 0.0
        || dt_secs <= 0.0
    {
        return current;
    }

    let gain = max * rate_ratio_per_sec * dt_secs;
    (current.max(0.0) + gain).min(max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;

    #[test]
    fn repair_respects_effective_regen_delay_and_full_health_check() {
        // Full HP + Full Shield -> false
        assert!(!should_start_repair(
            10_000.0,
            10_000.0,
            20_000.0,
            0.0,
            5_000.0,
            Some((6_000.0, 6_000.0))
        ));

        // Damaged shield, Deflector reduced delay (4_000 ms)
        assert!(!should_start_repair(
            10_000.0,
            10_000.0,
            4_000.0,
            0.0,
            4_000.0,
            Some((5_000.0, 6_000.0))
        ));
        assert!(should_start_repair(
            10_000.0,
            10_000.0,
            4_001.0,
            0.0,
            4_000.0,
            Some((5_000.0, 6_000.0))
        ));
    }

    #[test]
    fn repair_tick_clamps_gains_to_max_and_stops_when_full() {
        let tick = calculate_repair_tick(9_950.0, 5_950.0, 10_000.0, 6_000.0, 100.0, 0.02, true);
        assert!(tick.is_repairing);
        assert!(approximately(tick.hp_gain, 50.0, 1e-4));
        assert!(approximately(tick.shield_gain, 50.0, 1e-4));

        let applied = apply_repair(
            9_950.0,
            5_950.0,
            10_000.0,
            6_000.0,
            tick.hp_gain,
            tick.shield_gain,
        );
        assert!(should_stop_repair(
            applied.new_hp,
            10_000.0,
            Some((applied.new_shield, 6_000.0))
        ));
        assert_eq!(time_until_repair(6_000.0, 1_000.0, 5_000.0), 0.0);
        assert_eq!(time_until_repair(3_000.0, 1_000.0, 5_000.0), 3_000.0);
    }

    #[test]
    fn out_of_combat_regen_respects_delay_rate_and_max_clamp() {
        // Before delay expires -> unchanged
        assert_eq!(
            calculate_out_of_combat_regen(200.0, 1_000.0, 5.9, 6.0, 0.08, 1.0),
            200.0
        );
        // At/after delay -> regenerates rate * max * dt
        let after = calculate_out_of_combat_regen(200.0, 1_000.0, 6.0, 6.0, 0.08, 1.0);
        assert!(approximately(after, 280.0, 1e-4));
        // Clamped to max
        let capped = calculate_out_of_combat_regen(980.0, 1_000.0, 10.0, 6.0, 0.08, 1.0);
        assert_eq!(capped, 1_000.0);
        // Already at or above max -> unchanged
        assert_eq!(
            calculate_out_of_combat_regen(1_000.0, 1_000.0, 10.0, 6.0, 0.08, 1.0),
            1_000.0
        );
    }
}
