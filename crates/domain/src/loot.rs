//! Pure collectible loot tables (Bonus Boxes & Enemy Cargo Drops) and tractor-beam pull kinematics.

use serde::{Deserialize, Serialize};

use crate::models::{AlienType, LaserAmmoType, Position};
use crate::sector::{SectorId, sector_definition};

/// Category of world-space collectible pickup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum LootKind {
    #[default]
    BonusBox,
    CargoDrop,
}

/// Reward payload granted when a pickup is collected by the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LootReward {
    pub credits: u32,
    pub scrap: u32,
    pub ammo: Option<(LaserAmmoType, u32)>,
    pub rockets: u32,
}

/// Result of stepping a loot pickup under the player's tractor beam for `dt_secs`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TractorStepResult {
    pub position: Position,
    pub is_pulling: bool,
    pub collected: bool,
}

/// Rolls a scaled [`LootReward`] for a [`LootKind::BonusBox`] in `sector` using `roll` in `[0.0, 1.0)`.
///
/// Grants sector-scaled Credits and Scrap, occasional X2–X4 laser ammo packs,
/// and `+3` to `+8` Homing Rockets.
#[must_use]
pub fn roll_bonus_box_reward(sector: SectorId, roll: f32) -> LootReward {
    let r = roll.clamp(0.0, 0.999_999);
    let def = sector_definition(sector);

    let base_credits = 800.0 + r * 800.0;
    let base_scrap = 8.0 + r * 10.0;
    let credits = (base_credits * def.credit_multiplier).round() as u32;
    let scrap = (base_scrap * def.scrap_multiplier).round() as u32;

    // Rockets: +3 to +8 deterministically mapped across roll
    let rockets = 3 + ((r * 6.0).floor() as u32).min(5);

    // Occasional X2–X4 laser ammo packs (55% chance overall)
    let ammo = if r < 0.25 {
        Some((LaserAmmoType::Cryo, 20))
    } else if r < 0.45 {
        Some((LaserAmmoType::Acid, 12))
    } else if r < 0.55 {
        Some((LaserAmmoType::Arc, 6))
    } else {
        None
    };

    LootReward {
        credits,
        scrap,
        ammo,
        rockets,
    }
}

/// Rolls a scaled [`LootReward`] for an enemy [`LootKind::CargoDrop`] spawned on alien destruction.
#[must_use]
pub fn roll_enemy_cargo_drop(alien_type: AlienType, sector: SectorId, roll: f32) -> LootReward {
    let r = roll.clamp(0.0, 0.999_999);
    let def = sector_definition(sector);

    let (base_credits, base_scrap, ammo, rockets) = match alien_type {
        AlienType::Swarmer => {
            let ammo = if r < 0.20 {
                Some((LaserAmmoType::Cryo, 10))
            } else {
                None
            };
            let rockets = if r > 0.70 { 2 } else { 0 };
            (350.0, 6.0, ammo, rockets)
        }
        AlienType::Skirmisher => {
            let ammo = if r < 0.25 {
                Some((LaserAmmoType::Cryo, 15))
            } else if r < 0.40 {
                Some((LaserAmmoType::Acid, 8))
            } else {
                None
            };
            let rockets = if r > 0.55 { 3 } else { 1 };
            (650.0, 12.0, ammo, rockets)
        }
        AlienType::Sniper => {
            let ammo = if r < 0.30 {
                Some((LaserAmmoType::Acid, 12))
            } else if r < 0.50 {
                Some((LaserAmmoType::Arc, 5))
            } else {
                None
            };
            let rockets = if r > 0.45 { 4 } else { 2 };
            (950.0, 16.0, ammo, rockets)
        }
        AlienType::Juggernaut => {
            let ammo = if r < 0.50 {
                Some((LaserAmmoType::Arc, 15))
            } else {
                Some((LaserAmmoType::Sab, 60))
            };
            (4_500.0, 45.0, ammo, 6)
        }
        AlienType::AegisWeaver => {
            let ammo = if r < 0.45 {
                Some((LaserAmmoType::Sab, 35))
            } else if r < 0.70 {
                Some((LaserAmmoType::Cryo, 18))
            } else {
                None
            };
            let rockets = if r > 0.50 { 3 } else { 1 };
            (1_200.0, 20.0, ammo, rockets)
        }
        AlienType::HiveCarrier => {
            let ammo = if r < 0.50 {
                Some((LaserAmmoType::Arc, 12))
            } else {
                Some((LaserAmmoType::Acid, 25))
            };
            (3_800.0, 38.0, ammo, 5)
        }
        AlienType::Mite => (80.0, 1.0, None, 0),
        AlienType::Sapper => {
            let ammo = if r < 0.30 {
                Some((LaserAmmoType::Acid, 10))
            } else {
                None
            };
            let rockets = if r > 0.50 { 3 } else { 1 };
            (800.0, 14.0, ammo, rockets)
        }
    };

    LootReward {
        credits: (base_credits * def.credit_multiplier).round() as u32,
        scrap: (base_scrap * def.scrap_multiplier).round() as u32,
        ammo,
        rockets,
    }
}

/// Steps a loot pickup toward `player_pos` if within `pull_radius`, collecting it when within `collect_radius`.
#[must_use]
pub fn calculate_tractor_pull_step(
    loot_pos: Position,
    player_pos: Position,
    pull_radius: f32,
    collect_radius: f32,
    pull_speed: f32,
    dt_secs: f32,
) -> TractorStepResult {
    let dx = player_pos.x - loot_pos.x;
    let dy = player_pos.y - loot_pos.y;
    let dist_sq = dx * dx + dy * dy;

    if dist_sq <= collect_radius * collect_radius {
        return TractorStepResult {
            position: player_pos,
            is_pulling: true,
            collected: true,
        };
    }

    if dist_sq > pull_radius * pull_radius {
        return TractorStepResult {
            position: loot_pos,
            is_pulling: false,
            collected: false,
        };
    }

    let dist = dist_sq.sqrt();
    let step = (pull_speed.max(0.0) * dt_secs.max(0.0)).min(dist);
    let next_pos = Position::new(
        loot_pos.x + (dx / dist) * step,
        loot_pos.y + (dy / dist) * step,
    );
    let remaining = dist - step;
    let collected = remaining <= collect_radius;

    TractorStepResult {
        position: if collected { player_pos } else { next_pos },
        is_pulling: true,
        collected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bonus_box_rewards_scale_by_sector_and_stay_within_rocket_bounds() {
        for roll in [0.0, 0.15, 0.35, 0.50, 0.75, 0.99] {
            let s1 = roll_bonus_box_reward(SectorId::FrontierBay, roll);
            let s2 = roll_bonus_box_reward(SectorId::AmberBelt, roll);
            let s3 = roll_bonus_box_reward(SectorId::CrimsonRift, roll);

            assert!(s1.credits > 0 && s2.credits > s1.credits && s3.credits > s2.credits);
            assert!(s1.scrap > 0 && s2.scrap > s1.scrap && s3.scrap > s2.scrap);
            assert!((3..=8).contains(&s1.rockets));
            assert!((3..=8).contains(&s3.rockets));
        }

        // Verify X2, X3, X4 ammo bands
        assert_eq!(
            roll_bonus_box_reward(SectorId::FrontierBay, 0.10)
                .ammo
                .map(|(t, _)| t),
            Some(LaserAmmoType::Cryo)
        );
        assert_eq!(
            roll_bonus_box_reward(SectorId::FrontierBay, 0.35)
                .ammo
                .map(|(t, _)| t),
            Some(LaserAmmoType::Acid)
        );
        assert_eq!(
            roll_bonus_box_reward(SectorId::FrontierBay, 0.50)
                .ammo
                .map(|(t, _)| t),
            Some(LaserAmmoType::Arc)
        );
        assert_eq!(
            roll_bonus_box_reward(SectorId::FrontierBay, 0.80).ammo,
            None
        );
    }

    #[test]
    fn enemy_cargo_drop_scales_with_alien_tier_and_sector() {
        let swarmer_s1 = roll_enemy_cargo_drop(AlienType::Swarmer, SectorId::FrontierBay, 0.5);
        let jugg_s3 = roll_enemy_cargo_drop(AlienType::Juggernaut, SectorId::CrimsonRift, 0.2);

        assert!(jugg_s3.credits > swarmer_s1.credits * 10);
        assert!(jugg_s3.scrap > swarmer_s1.scrap * 10);
        assert!(jugg_s3.ammo.is_some());
        assert_eq!(jugg_s3.rockets, 6);
    }

    #[test]
    fn tractor_pull_respects_outer_radius_pulls_inward_and_collects() {
        let player = Position::new(100.0, 100.0);

        // Outside pull radius (120px)
        let far = calculate_tractor_pull_step(
            Position::new(250.0, 100.0),
            player,
            120.0,
            32.0,
            380.0,
            0.1,
        );
        assert!(!far.is_pulling);
        assert!(!far.collected);
        assert_eq!(far.position, Position::new(250.0, 100.0));

        // Inside pull radius (100px away), moves 38px closer in 0.1s -> 62px away (not yet collected)
        let mid = calculate_tractor_pull_step(
            Position::new(200.0, 100.0),
            player,
            120.0,
            32.0,
            380.0,
            0.1,
        );
        assert!(mid.is_pulling);
        assert!(!mid.collected);
        assert!((mid.position.x - 162.0).abs() < 1e-3);

        // Within step of collect radius (50px away, moves 38px -> 12px <= 32px -> collected)
        let near = calculate_tractor_pull_step(
            Position::new(150.0, 100.0),
            player,
            120.0,
            32.0,
            380.0,
            0.1,
        );
        assert!(near.is_pulling);
        assert!(near.collected);
        assert_eq!(near.position, player);
    }
}
