//! Pure Rust Galaxy Gate Tower Defense turret catalog, placement validation,
//! escalating wave generator, and wave-clear reward formulas.
//!
//! Zero `bevy` dependencies.

use serde::{Deserialize, Serialize};

use crate::math::distance;
use crate::models::{AlienType, Position, WorldBounds};

/// Compact arena dimensions for `SectorId::DefenseGate` (`3200 x 2400`).
pub const DEFENSE_ARENA_BOUNDS: WorldBounds = WorldBounds::new(0.0, 3_200.0, 0.0, 2_400.0);

/// Central Warp Core world position in `SectorId::DefenseGate`.
pub const WARP_CORE_POSITION: Position = Position::new(1_600.0, 1_200.0);

/// Warp Core combatant hit radius and initial pools.
pub const WARP_CORE_HIT_RADIUS: f32 = 58.0;
pub const WARP_CORE_MAX_HP: f32 = 40_000.0;
pub const WARP_CORE_MAX_SHIELD: f32 = 25_000.0;

/// Default turret placement constraints.
pub const TURRET_HIT_RADIUS: f32 = 26.0;
pub const TURRET_WORLD_MARGIN: f32 = 90.0;
pub const TURRET_MIN_CORE_DISTANCE: f32 = 130.0;
pub const TURRET_MAX_BUILD_RADIUS: f32 = 950.0;
pub const TURRET_MIN_SPACING: f32 = 85.0;

/// Refund ratio (70%) when selling a placed turret.
pub const TURRET_SELL_REFUND_RATIO: f32 = 0.70;

/// Default prep-phase countdown between defense waves (seconds).
pub const DEFENSE_PREP_DURATION_SECS: f32 = 20.0;

/// Wave number that unleashes the Galaxy Gate Warden boss and triggers Defense Gate Victory.
pub const DEFENSE_VICTORY_WAVE: u32 = 10;

/// One-time-per-run Gate Clear Victory bonus payout (on top of standard Wave 10 clear reward).
pub const GATE_VICTORY_CREDITS: u32 = 75_000;
pub const GATE_VICTORY_SCRAP: u32 = 250;
pub const GATE_VICTORY_ORE: u32 = 400;
pub const GATE_VICTORY_ROCKETS: u32 = 25;

/// Permanent Galaxy Gate Mastery bonus (+15% turret DMG/Shield & +15% fleet DMG).
pub const GALAXY_GATE_MASTERY_BONUS: f32 = 0.15;

/// Returns `true` when the player has permanently unlocked Galaxy Gate Mastery (`clears >= 1`).
#[must_use]
pub const fn has_defense_gate_mastery(clears: u32) -> bool {
    clears >= 1
}

/// Returns the permanent turret damage multiplier (`1.15` with Mastery, `1.0` otherwise).
#[must_use]
pub const fn turret_damage_mult(has_mastery: bool) -> f32 {
    if has_mastery {
        1.0 + GALAXY_GATE_MASTERY_BONUS
    } else {
        1.0
    }
}

/// Returns the permanent turret max shield multiplier (`1.15` with Mastery, `1.0` otherwise).
#[must_use]
pub const fn turret_shield_mult(has_mastery: bool) -> f32 {
    if has_mastery {
        1.0 + GALAXY_GATE_MASTERY_BONUS
    } else {
        1.0
    }
}

/// Returns the permanent allied fleet damage multiplier (`1.15` with Mastery, `1.0` otherwise).
#[must_use]
pub const fn fleet_damage_mult(has_mastery: bool) -> f32 {
    if has_mastery {
        1.0 + GALAXY_GATE_MASTERY_BONUS
    } else {
        1.0
    }
}

/// Returns `true` when 1-based `wave` spawns a 3-phase Galaxy Gate Warden boss (`10, 20, 30, ...`).
#[must_use]
pub const fn wave_spawns_warden_boss(wave: u32) -> bool {
    wave >= DEFENSE_VICTORY_WAVE && wave.is_multiple_of(DEFENSE_VICTORY_WAVE)
}

/// Returns the HP/Shield scaling factor for a Galaxy Gate Warden spawned on 1-based `wave`
/// (`1.0` on Wave 10; `+35%` per subsequent Endless 10th wave).
#[must_use]
pub fn warden_boss_scale_for_wave(wave: u32) -> f32 {
    let tier = (wave / DEFENSE_VICTORY_WAVE).saturating_sub(1);
    1.0 + 0.35 * (tier as f32)
}

/// The 4 procedural Defense Turret types buildable in `SectorId::DefenseGate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TurretKind {
    #[default]
    FlakBattery,
    RailgunPylon,
    CryoBeacon,
    ShieldDome,
}

/// Ordered list of all 4 turret kinds for UI build bars.
pub const ALL_TURRET_KINDS: [TurretKind; 4] = [
    TurretKind::FlakBattery,
    TurretKind::RailgunPylon,
    TurretKind::CryoBeacon,
    TurretKind::ShieldDome,
];

/// Static balance, cost, and role definition for a [`TurretKind`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TurretStats {
    pub kind: TurretKind,
    pub display_name: &'static str,
    pub short_label: &'static str,
    pub description: &'static str,
    pub credit_cost: u32,
    pub scrap_cost: u32,
    pub hp: f32,
    pub shield: f32,
    pub range: f32,
    pub damage: f32,
    /// Fire / pulse interval in seconds.
    pub fire_delay_secs: f32,
    /// Shield heal rate per second (non-zero for `ShieldDome`).
    pub shield_heal_rate: f32,
    pub hit_radius: f32,
}

/// Returns the static balance & cost definition for `kind`.
#[must_use]
pub const fn turret_stats(kind: TurretKind) -> TurretStats {
    match kind {
        TurretKind::FlakBattery => TurretStats {
            kind,
            display_name: "FLAK BATTERY",
            short_label: "FLAK",
            description: "Fires 4-bolt Flak spread every 0.75s (anti-swarm).",
            credit_cost: 4_000,
            scrap_cost: 10,
            hp: 4_500.0,
            shield: 2_500.0,
            range: 380.0,
            damage: 520.0,
            fire_delay_secs: 0.75,
            shield_heal_rate: 0.0,
            hit_radius: TURRET_HIT_RADIUS,
        },
        TurretKind::RailgunPylon => TurretStats {
            kind,
            display_name: "RAILGUN PYLON",
            short_label: "RAILGUN",
            description: "Fires piercing high-damage Railgun beam every 2.2s (anti-boss).",
            credit_cost: 9_000,
            scrap_cost: 25,
            hp: 5_000.0,
            shield: 3_000.0,
            range: 680.0,
            damage: 3_600.0,
            fire_delay_secs: 2.2,
            shield_heal_rate: 0.0,
            hit_radius: TURRET_HIT_RADIUS,
        },
        TurretKind::CryoBeacon => TurretStats {
            kind,
            display_name: "CRYO BEACON",
            short_label: "CRYO",
            description: "Emits periodic Cryo pulse applying Chill slow & shield damage.",
            credit_cost: 6_500,
            scrap_cost: 15,
            hp: 4_000.0,
            shield: 4_000.0,
            range: 320.0,
            damage: 450.0,
            fire_delay_secs: 1.8,
            shield_heal_rate: 0.0,
            hit_radius: TURRET_HIT_RADIUS,
        },
        TurretKind::ShieldDome => TurretStats {
            kind,
            display_name: "SHIELD DOME",
            short_label: "SHIELD DOME",
            description: "Regenerates 400 shield/s on all allied units, turrets & Warp Core.",
            credit_cost: 8_000,
            scrap_cost: 20,
            hp: 6_000.0,
            shield: 7_500.0,
            range: 300.0,
            damage: 0.0,
            fire_delay_secs: 0.0,
            shield_heal_rate: 400.0,
            hit_radius: TURRET_HIT_RADIUS,
        },
    }
}

/// Returns `(credits_refund, scrap_refund)` (70%) when selling a turret of `kind`.
#[must_use]
pub fn turret_sell_refund(kind: TurretKind) -> (u32, u32) {
    let stats = turret_stats(kind);
    (
        ((stats.credit_cost as f32) * TURRET_SELL_REFUND_RATIO).round() as u32,
        ((stats.scrap_cost as f32) * TURRET_SELL_REFUND_RATIO).round() as u32,
    )
}

/// Reason why a turret cannot be placed at a candidate world coordinate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementError {
    OutOfBounds,
    TooCloseToCore,
    OutsideBuildRadius,
    TooCloseToTurret,
}

/// Pure validation check for placing a defense turret at `pos`.
pub fn can_place_turret(
    pos: Position,
    core_pos: Position,
    existing_turrets: &[Position],
    world_bounds: WorldBounds,
) -> Result<(), PlacementError> {
    if !pos.x.is_finite() || !pos.y.is_finite() {
        return Err(PlacementError::OutOfBounds);
    }
    if pos.x < world_bounds.min_x + TURRET_WORLD_MARGIN
        || pos.x > world_bounds.max_x - TURRET_WORLD_MARGIN
        || pos.y < world_bounds.min_y + TURRET_WORLD_MARGIN
        || pos.y > world_bounds.max_y - TURRET_WORLD_MARGIN
    {
        return Err(PlacementError::OutOfBounds);
    }

    let dist_to_core = distance(pos, core_pos);
    if dist_to_core < TURRET_MIN_CORE_DISTANCE {
        return Err(PlacementError::TooCloseToCore);
    }
    if dist_to_core > TURRET_MAX_BUILD_RADIUS {
        return Err(PlacementError::OutsideBuildRadius);
    }

    for &turret_pos in existing_turrets {
        if distance(pos, turret_pos) < TURRET_MIN_SPACING {
            return Err(PlacementError::TooCloseToTurret);
        }
    }

    Ok(())
}

/// Generated enemy composition and spawn pacing for a single Defense Gate wave.
#[derive(Debug, Clone, PartialEq)]
pub struct DefenseWavePlan {
    pub wave: u32,
    pub enemies: Vec<AlienType>,
    pub spawn_interval_secs: f32,
    pub is_boss_wave: bool,
    pub warden_boss: bool,
}

/// Generates an escalating enemy wave plan for 1-based `wave`.
///
/// - Wave 1: approachable (`6 Swarmers`, `2 Skirmishers`).
/// - Waves 2–4: adds `Sapper`s, `Sniper`s, and `AegisWeaver`s.
/// - Wave 5 (and 15, 25, ...): Mini-boss wave with `HiveCarrier`s & multi-`Juggernaut`s.
/// - Every 10th wave (`10, 20, 30, ...`): `warden_boss = true` spawning the 3-phase `GalaxyGateWarden`
///   alongside a curated escort squad.
#[must_use]
pub fn generate_defense_wave(wave: u32) -> DefenseWavePlan {
    let w = wave.max(1);
    let is_boss_wave = w.is_multiple_of(5);
    let warden_boss = wave_spawns_warden_boss(w);
    let mut enemies = Vec::new();

    if w == 1 {
        for _ in 0..6 {
            enemies.push(AlienType::Swarmer);
        }
        for _ in 0..2 {
            enemies.push(AlienType::Skirmisher);
        }
        return DefenseWavePlan {
            wave: w,
            enemies,
            spawn_interval_secs: 1.15,
            is_boss_wave: false,
            warden_boss: false,
        };
    }

    if warden_boss {
        let endless_tier = (w / DEFENSE_VICTORY_WAVE).saturating_sub(1) as usize;
        let swarmers = (2 + endless_tier * 2).min(6);
        let skirmishers = (3 + endless_tier * 2).min(7);
        let snipers = (2 + endless_tier).min(4);
        let juggernauts = (1 + endless_tier).min(3);
        for _ in 0..swarmers {
            enemies.push(AlienType::Swarmer);
        }
        for _ in 0..skirmishers {
            enemies.push(AlienType::Skirmisher);
        }
        for _ in 0..snipers {
            enemies.push(AlienType::Sniper);
        }
        enemies.push(AlienType::AegisWeaver);
        for _ in 0..juggernauts {
            enemies.push(AlienType::Juggernaut);
        }
        return DefenseWavePlan {
            wave: w,
            enemies,
            spawn_interval_secs: 0.75,
            is_boss_wave: true,
            warden_boss: true,
        };
    }

    let swarmers = (5 + w * 2).min(24) as usize;
    let skirmishers = (2 + w).min(14) as usize;
    let sappers = if w >= 2 {
        ((w - 1) / 2).min(6) as usize
    } else {
        0
    };
    let snipers = if w >= 3 {
        ((w - 1) / 2).min(6) as usize
    } else {
        0
    };
    let weavers = if w >= 4 {
        ((w - 2) / 2).min(4) as usize
    } else {
        0
    };
    let carriers = if w >= 5 {
        ((w - 2) / 3).min(3) as usize
    } else {
        0
    };
    let juggernauts = if is_boss_wave {
        ((w / 5) + 1).min(5) as usize
    } else if w >= 7 {
        ((w - 5) / 3).min(2) as usize
    } else {
        0
    };

    for _ in 0..swarmers {
        enemies.push(AlienType::Swarmer);
    }
    for _ in 0..skirmishers {
        enemies.push(AlienType::Skirmisher);
    }
    for _ in 0..sappers {
        enemies.push(AlienType::Sapper);
    }
    for _ in 0..snipers {
        enemies.push(AlienType::Sniper);
    }
    for _ in 0..weavers {
        enemies.push(AlienType::AegisWeaver);
    }
    for _ in 0..carriers {
        enemies.push(AlienType::HiveCarrier);
    }
    for _ in 0..juggernauts {
        enemies.push(AlienType::Juggernaut);
    }

    let spawn_interval_secs = (1.15 - (w as f32 - 1.0) * 0.06).clamp(0.45, 1.15);

    DefenseWavePlan {
        wave: w,
        enemies,
        spawn_interval_secs,
        is_boss_wave,
        warden_boss: false,
    }
}

/// Returns `(credits, scrap, rockets)` awarded upon clearing 1-based `wave`.
#[must_use]
pub const fn wave_clear_reward(wave: u32) -> (u32, u32, u32) {
    let w = if wave == 0 { 1 } else { wave };
    let boss_bonus_credits = if w.is_multiple_of(5) { 10_000 } else { 0 };
    let boss_bonus_scrap = if w.is_multiple_of(5) { 25 } else { 0 };
    let credits = 6_000 + w * 3_500 + boss_bonus_credits;
    let scrap = 15 + w * 8 + boss_bonus_scrap;
    let rockets = 4 + w;
    (credits, scrap, rockets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turret_catalog_and_sell_refunds_match_spec() {
        let flak = turret_stats(TurretKind::FlakBattery);
        assert_eq!(flak.credit_cost, 4_000);
        assert_eq!(flak.scrap_cost, 10);
        assert_eq!(flak.hp, 4_500.0);
        assert_eq!(flak.shield, 2_500.0);
        assert_eq!(flak.range, 380.0);
        assert_eq!(turret_sell_refund(TurretKind::FlakBattery), (2_800, 7));

        let rail = turret_stats(TurretKind::RailgunPylon);
        assert_eq!(rail.credit_cost, 9_000);
        assert_eq!(rail.scrap_cost, 25);
        assert_eq!(rail.range, 680.0);

        let cryo = turret_stats(TurretKind::CryoBeacon);
        assert_eq!(cryo.credit_cost, 6_500);
        assert_eq!(cryo.scrap_cost, 15);
        assert_eq!(cryo.range, 320.0);

        let dome = turret_stats(TurretKind::ShieldDome);
        assert_eq!(dome.credit_cost, 8_000);
        assert_eq!(dome.scrap_cost, 20);
        assert_eq!(dome.range, 300.0);
        assert_eq!(dome.shield_heal_rate, 400.0);
    }

    #[test]
    fn placement_validation_enforces_margin_core_radius_and_turret_spacing() {
        let core = WARP_CORE_POSITION;
        let bounds = DEFENSE_ARENA_BOUNDS;
        let existing = [Position::new(core.x + 220.0, core.y)];

        // Valid spot
        assert_eq!(
            can_place_turret(
                Position::new(core.x - 220.0, core.y),
                core,
                &existing,
                bounds
            ),
            Ok(())
        );

        // Out of world margin
        assert_eq!(
            can_place_turret(Position::new(40.0, 40.0), core, &existing, bounds),
            Err(PlacementError::OutOfBounds)
        );

        // Too close to Warp Core (< 130px)
        assert_eq!(
            can_place_turret(
                Position::new(core.x + 80.0, core.y),
                core,
                &existing,
                bounds
            ),
            Err(PlacementError::TooCloseToCore)
        );

        // Outside max build radius (> 950px)
        assert_eq!(
            can_place_turret(
                Position::new(core.x + 1_050.0, core.y),
                core,
                &existing,
                bounds
            ),
            Err(PlacementError::OutsideBuildRadius)
        );

        // Too close to existing turret (< 85px)
        assert_eq!(
            can_place_turret(
                Position::new(core.x + 260.0, core.y),
                core,
                &existing,
                bounds
            ),
            Err(PlacementError::TooCloseToTurret)
        );
    }

    #[test]
    fn wave_generator_and_rewards_scale_smoothly_with_boss_waves() {
        let w1 = generate_defense_wave(1);
        assert_eq!(w1.enemies.len(), 8);
        assert_eq!(
            w1.enemies
                .iter()
                .filter(|&&t| t == AlienType::Swarmer)
                .count(),
            6
        );
        assert_eq!(
            w1.enemies
                .iter()
                .filter(|&&t| t == AlienType::Skirmisher)
                .count(),
            2
        );
        assert!(!w1.is_boss_wave);

        let w5 = generate_defense_wave(5);
        assert!(w5.is_boss_wave);
        assert!(
            w5.enemies
                .iter()
                .filter(|&&t| t == AlienType::Juggernaut)
                .count()
                >= 2
        );
        assert!(w5.enemies.contains(&AlienType::HiveCarrier));
        assert!(w5.enemies.contains(&AlienType::AegisWeaver));

        let (c1, s1, r1) = wave_clear_reward(1);
        let (c5, s5, r5) = wave_clear_reward(5);
        assert!(c5 > c1 * 2);
        assert!(s5 > s1 * 2);
        assert!(r5 > r1);
    }

    #[test]
    fn wave_10_warden_boss_and_mastery_multipliers_match_spec() {
        assert!(!has_defense_gate_mastery(0));
        assert!(has_defense_gate_mastery(1));
        assert!(has_defense_gate_mastery(3));
        assert_eq!(turret_damage_mult(false), 1.0);
        assert!((turret_damage_mult(true) - 1.15).abs() < 1e-6);
        assert_eq!(turret_shield_mult(false), 1.0);
        assert!((turret_shield_mult(true) - 1.15).abs() < 1e-6);
        assert_eq!(fleet_damage_mult(false), 1.0);
        assert!((fleet_damage_mult(true) - 1.15).abs() < 1e-6);

        assert!(!wave_spawns_warden_boss(5));
        assert!(wave_spawns_warden_boss(10));
        assert!(!wave_spawns_warden_boss(11));
        assert!(wave_spawns_warden_boss(20));

        assert!((warden_boss_scale_for_wave(10) - 1.0).abs() < 1e-6);
        assert!((warden_boss_scale_for_wave(20) - 1.35).abs() < 1e-6);

        let w5 = generate_defense_wave(5);
        assert!(w5.is_boss_wave);
        assert!(!w5.warden_boss);

        let w10 = generate_defense_wave(10);
        assert!(w10.is_boss_wave);
        assert!(w10.warden_boss);
        assert!(!w10.enemies.is_empty());
        assert!(w10.enemies.contains(&AlienType::Juggernaut));

        let w20 = generate_defense_wave(20);
        assert!(w20.warden_boss);
        assert!(w20.enemies.len() > w10.enemies.len());
    }
}
