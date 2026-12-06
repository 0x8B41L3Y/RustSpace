//! Pure combat calculations: damage distribution, SAB shield drain, kill rewards,
//! circle hit detection, and piercing line-segment-to-circle intersection.

use crate::math::{distance, distance_squared};
use crate::models::Position;

/// Result of distributing incoming damage across shield and hull HP.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageResult {
    pub hp_damage: f32,
    pub shield_damage: f32,
    pub remaining_shield: f32,
    pub remaining_hp: f32,
}

/// Result of a SAB (`X5`) shield-drain hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShieldDrainResult {
    pub drained_amount: f32,
    pub remaining_target_shield: f32,
    pub new_player_shield: f32,
}

/// Result of applying kill-reward HP/shield healing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RewardHealingResult {
    pub new_hp: f32,
    pub new_shield: f32,
}

/// Calculates total weapon damage `(base_damage + equipment_damage_bonus) * ammo_multiplier`.
#[must_use]
pub fn calculate_total_damage(
    base_damage: f32,
    ammo_multiplier: f32,
    equipment_damage_bonus: f32,
) -> f32 {
    (base_damage + equipment_damage_bonus) * ammo_multiplier
}

/// Distributes `total_damage` between shield and hull HP according to `shield_damage_ratio`.
#[must_use]
pub fn distribute_damage(
    total_damage: f32,
    current_shield: f32,
    current_hp: f32,
    shield_damage_ratio: f32,
) -> DamageResult {
    let damage = total_damage.max(0.0);
    let ratio = shield_damage_ratio.clamp(0.0, 1.0);

    let shield_damage = (damage * ratio).min(current_shield.max(0.0));
    let hp_damage = damage - shield_damage;

    let remaining_shield = (current_shield - shield_damage).max(0.0);
    let remaining_hp = (current_hp - hp_damage).max(0.0);

    DamageResult {
        hp_damage,
        shield_damage,
        remaining_shield,
        remaining_hp,
    }
}

/// Returns `true` if `target_pos` is within `max_range` of `source_pos`.
#[must_use]
pub fn is_in_shooting_range(source_pos: Position, target_pos: Position, max_range: f32) -> bool {
    distance(source_pos, target_pos) <= max_range
}

/// Calculates SAB (`X5`) shield drain from target to player, capped by available target shield
/// and player's `max_player_shield`.
#[must_use]
pub fn calculate_shield_drain(
    target_shield: f32,
    player_shield: f32,
    max_player_shield: f32,
    drain_damage: f32,
) -> ShieldDrainResult {
    let available = target_shield.max(0.0);
    let drained_amount = available.min(drain_damage.max(0.0));
    let remaining_target_shield = (available - drained_amount).max(0.0);
    let new_player_shield = (player_shield + drained_amount).min(max_player_shield);

    ShieldDrainResult {
        drained_amount,
        remaining_target_shield,
        new_player_shield,
    }
}

/// Ammo consumed per shot (always at least 1, even with no lasers equipped).
#[must_use]
pub fn calculate_ammo_consumption(equipped_laser_count: usize) -> u32 {
    equipped_laser_count.max(1) as u32
}

/// Returns `true` if `current_ammo >= ammo_consumption`.
#[must_use]
pub fn can_shoot(current_ammo: u32, ammo_consumption: u32) -> bool {
    current_ammo >= ammo_consumption
}

/// Returns `true` if `hitpoints <= 0.0`.
#[must_use]
pub fn is_destroyed(hitpoints: f32) -> bool {
    hitpoints <= 0.0
}

/// Applies kill-reward HP and shield gains, clamped to maximums.
#[must_use]
pub fn calculate_reward_healing(
    current_hp: f32,
    current_shield: f32,
    max_hp: f32,
    max_shield: f32,
    hp_reward: f32,
    shield_reward: f32,
) -> RewardHealingResult {
    RewardHealingResult {
        new_hp: (current_hp + hp_reward.max(0.0)).min(max_hp),
        new_shield: (current_shield + shield_reward.max(0.0)).min(max_shield),
    }
}

/// Computes the endpoint of a projectile traveling `range` units from `origin` along `angle_rad`.
#[must_use]
pub fn calculate_projectile_endpoint(origin: Position, angle_rad: f32, range: f32) -> Position {
    Position::new(
        origin.x + angle_rad.cos() * range,
        origin.y + angle_rad.sin() * range,
    )
}

/// Circle-to-circle overlap test.
#[must_use]
pub fn circle_hit_detection(
    pos_a: Position,
    radius_a: f32,
    pos_b: Position,
    radius_b: f32,
) -> bool {
    let combined = radius_a.max(0.0) + radius_b.max(0.0);
    distance_squared(pos_a, pos_b) <= combined * combined
}

/// Alias for [`circle_hit_detection`].
#[must_use]
pub fn check_circle_hit(pos_a: Position, radius_a: f32, pos_b: Position, radius_b: f32) -> bool {
    circle_hit_detection(pos_a, radius_a, pos_b, radius_b)
}

/// Line-segment-to-circle intersection test (used for piercing Gauss Railgun shots).
#[must_use]
pub fn line_segment_intersects_circle(
    seg_start: Position,
    seg_end: Position,
    circle_center: Position,
    circle_radius: f32,
) -> bool {
    let r = circle_radius.max(0.0);
    let r_sq = r * r;

    let ab_x = seg_end.x - seg_start.x;
    let ab_y = seg_end.y - seg_start.y;
    let ab_len_sq = ab_x * ab_x + ab_y * ab_y;

    if ab_len_sq <= f32::EPSILON * f32::EPSILON {
        return distance_squared(seg_start, circle_center) <= r_sq;
    }

    let ac_x = circle_center.x - seg_start.x;
    let ac_y = circle_center.y - seg_start.y;
    let t = ((ac_x * ab_x + ac_y * ab_y) / ab_len_sq).clamp(0.0, 1.0);

    let closest = Position::new(seg_start.x + ab_x * t, seg_start.y + ab_y * t);
    distance_squared(closest, circle_center) <= r_sq
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::approximately;

    #[test]
    fn distribute_damage_splits_60_40_and_overflows_to_hp() {
        let full_shield = distribute_damage(1_000.0, 3_000.0, 3_000.0, 0.6);
        assert!(approximately(full_shield.shield_damage, 600.0, 1e-4));
        assert!(approximately(full_shield.hp_damage, 400.0, 1e-4));
        assert!(approximately(full_shield.remaining_shield, 2_400.0, 1e-4));
        assert!(approximately(full_shield.remaining_hp, 2_600.0, 1e-4));

        let low_shield = distribute_damage(1_000.0, 200.0, 3_000.0, 0.6);
        assert!(approximately(low_shield.shield_damage, 200.0, 1e-4));
        assert!(approximately(low_shield.hp_damage, 800.0, 1e-4));
        assert!(approximately(low_shield.remaining_shield, 0.0, 1e-4));
        assert!(approximately(low_shield.remaining_hp, 2_200.0, 1e-4));
    }

    #[test]
    fn sab_shield_drain_handles_zero_shield_and_caps_player_shield() {
        let zero = calculate_shield_drain(0.0, 1_000.0, 6_000.0, 2_000.0);
        assert_eq!(zero.drained_amount, 0.0);
        assert_eq!(zero.remaining_target_shield, 0.0);
        assert_eq!(zero.new_player_shield, 1_000.0);

        let capped = calculate_shield_drain(3_000.0, 5_500.0, 6_000.0, 2_000.0);
        assert_eq!(capped.drained_amount, 2_000.0);
        assert_eq!(capped.remaining_target_shield, 1_000.0);
        assert_eq!(capped.new_player_shield, 6_000.0);
    }

    #[test]
    fn reward_healing_caps_at_max() {
        let res = calculate_reward_healing(9_500.0, 5_990.0, 10_000.0, 6_000.0, 2_000.0, 20.0);
        assert_eq!(res.new_hp, 10_000.0);
        assert_eq!(res.new_shield, 6_000.0);
    }

    #[test]
    fn circle_and_railgun_segment_hit_detection() {
        assert!(circle_hit_detection(
            Position::new(0.0, 0.0),
            10.0,
            Position::new(15.0, 0.0),
            5.0
        ));
        assert!(!circle_hit_detection(
            Position::new(0.0, 0.0),
            10.0,
            Position::new(16.0, 0.0),
            5.0
        ));

        let seg_start = Position::new(0.0, 0.0);
        let seg_end = Position::new(100.0, 0.0);
        // Directly on beam
        assert!(line_segment_intersects_circle(
            seg_start,
            seg_end,
            Position::new(50.0, 10.0),
            10.0
        ));
        // Misses above beam
        assert!(!line_segment_intersects_circle(
            seg_start,
            seg_end,
            Position::new(50.0, 11.0),
            10.0
        ));
        // Beyond segment end
        assert!(!line_segment_intersects_circle(
            seg_start,
            seg_end,
            Position::new(120.0, 0.0),
            10.0
        ));
        // Zero-length segment fallback
        assert!(line_segment_intersects_circle(
            seg_start,
            seg_start,
            Position::new(3.0, 4.0),
            5.0
        ));
    }
}
