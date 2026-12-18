//! Pure Rust programmatic guide sections, quest tips, contextual hints,
//! and item/unit/structure tooltips reading live `crates/domain` constants.
//!
//! Zero `bevy` dependencies.

use crate::config::{
    CHAIN_LIGHTNING_MAX_JUMPS, CHAIN_LIGHTNING_RADIUS, CHILL_DURATION_MS, CHILL_SLOW_FACTOR,
    CORRODE_DPS, CORRODE_DURATION_MS, EMP_COOLDOWN_MS, EMP_RADIUS, EMP_SHIELD_STRIP_RATIO,
    KILL_REWARD_HP_GAIN, MAX_UPGRADE_TIER, MICRO_WARP_DASH_COOLDOWN_MS, MICRO_WARP_DASH_DISTANCE,
    PLAYER_BASE_REACTOR_POWER_MW, ROCKET_COOLDOWN_MS, ROCKET_DAMAGE, ROCKET_MAX_CAPACITY,
    SHIELD_MODULATOR_COMBAT_LOCK_SECS, UPGRADE_STAT_MULTIPLIER, laser_ammo_stats,
    shield_modulator_def, weapon_emitter_def,
};
use crate::defense::{
    DEFENSE_PREP_DURATION_SECS, DEFENSE_VICTORY_WAVE, GALAXY_GATE_MASTERY_BONUS,
    GATE_VICTORY_CREDITS, TURRET_MAX_BUILD_RADIUS, TURRET_SELL_REFUND_RATIO, TurretKind,
    turret_stats,
};
use crate::fleet::{
    BASE_EMPIRE_SUPPLY_CAP, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, SUPPLY_CAP_PER_MINING_HUB,
    SUPPLY_CAP_PER_STRONGHOLD, fleet_unit_stats,
};
use crate::industry::{
    FactoryKind, MAX_MINING_HUB_TIER, MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST,
    MINING_HUB_TETHER_RADIUS, MINING_HUB_TURRET_PERIMETER_RADIUS, OFFSCREEN_CATCHUP_MAX_SECS,
    factory_stats,
};
use crate::models::{LaserAmmoType, ShieldModulatorId, WeaponEmitterId};
use crate::quests::{ContextualHintId, QuestId};
use crate::sector::{SectorId, sector_definition};
use crate::stronghold::{
    CONQUEROR_WEAPON_DAMAGE_BONUS, STRONGHOLD_EXCLUSION_RADIUS, STRONGHOLD_MINING_BONUS,
    STRONGHOLD_REPLAY_PAYOUT_RATIO,
};

/// A titled section of scannable reference lines for the in-game Guide modal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideSection {
    pub title: String,
    pub lines: Vec<String>,
}

/// Concise one-shot contextual hint content for key UI/world milestones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HintContent {
    pub id: ContextualHintId,
    pub title: String,
    pub body: String,
}

/// Returns a crisp 1-2 sentence explanation of why `id`'s mechanic matters,
/// interpolating live `domain` constants.
#[must_use]
pub fn quest_tip(id: QuestId) -> String {
    match id {
        QuestId::FlightCheck => format!(
            "Homing Rockets deal {} dmg and Micro-Warp Dash jumps {}px every {:.0}s. Combining lasers, rockets, and dash lets you burst targets and escape danger.",
            ROCKET_DAMAGE as u32,
            MICRO_WARP_DASH_DISTANCE as u32,
            MICRO_WARP_DASH_COOLDOWN_MS / 1_000.0
        ),
        QuestId::OutfittingAndGrid => format!(
            "Hardware upgrades scale stats by +{}% per tier up to Tier {}. Keep total equipped draw within your {} MW base reactor (or upgrade cores in the Shop).",
            ((UPGRADE_STAT_MULTIPLIER - 1.0) * 100.0).round() as u32,
            MAX_UPGRADE_TIER,
            PLAYER_BASE_REACTOR_POWER_MW as u32
        ),
        QuestId::ElementalAmmo => {
            let cryo = laser_ammo_stats(LaserAmmoType::Cryo);
            let acid = laser_ammo_stats(LaserAmmoType::Acid);
            let arc = laser_ammo_stats(LaserAmmoType::Arc);
            format!(
                "Hotkeys 1-5 swap ammo on the fly: Cryo {} ({:.0}% slow) and Acid {} ({} DPS) control tough packs, while {} deals {}x damage and chains {}x.",
                cryo.code,
                CHILL_SLOW_FACTOR * 100.0,
                acid.code,
                CORRODE_DPS as u32,
                arc.code,
                arc.damage_multiplier as u32,
                CHAIN_LIGHTNING_MAX_JUMPS
            )
        }
        QuestId::EmpShockwave => format!(
            "EMP Shockwave strips {}% of enemy shields within {}px on a {:.0}s cooldown. Trigger it before firing rockets or heavy ammo to crack shielded elites fast.",
            (EMP_SHIELD_STRIP_RATIO * 100.0).round() as u32,
            EMP_RADIUS as u32,
            EMP_COOLDOWN_MS / 1_000.0
        ),
        QuestId::LootAndSalvage => format!(
            "Collecting Bonus Boxes and Cargo Drops fuels upgrades, turrets, and fleet recruitment, while each kill restores {} HP.",
            KILL_REWARD_HP_GAIN as u32
        ),
        QuestId::FirstWingman => {
            let vanguard = fleet_unit_stats(FleetUnitKind::VanguardInterceptor);
            format!(
                "Recruited wingmen escort your flagship and share your Global Supply Cap (starting at {}, Vanguard costs {} cmd).",
                BASE_EMPIRE_SUPPLY_CAP, vanguard.command_cost
            )
        }
        QuestId::FleetCommand => format!(
            "Press Tab to switch between Pilot and Tactical RTS view to box-select and direct up to {} fleet units per sector.",
            MAX_SECTOR_FLEET_UNITS
        ),
        QuestId::GalaxyDefenseGate => format!(
            "Build turrets within {}px of the Warp Core and survive waves for escalating payouts. Clearing Wave {} wins {} credits and unlocks Gate Mastery.",
            TURRET_MAX_BUILD_RADIUS as u32, DEFENSE_VICTORY_WAVE, GATE_VICTORY_CREDITS
        ),
        QuestId::CombatModes => {
            let rail = weapon_emitter_def(WeaponEmitterId::Railgun);
            format!(
                "Weapon Emitters (like {}) reshape how your lasers fire, while Shield Modulators tune defense and can swap after {:.0}s out of combat.",
                rail.name, SHIELD_MODULATOR_COMBAT_LOCK_SECS
            )
        }
        QuestId::IntoAmberBelt => {
            let amber = sector_definition(SectorId::AmberBelt);
            format!(
                "{} hosts rich asteroids and a fortified Alien Stronghold. Warp in to scout the sector; liberation requires destroying the Stronghold Core and Boss and grants +{}% Mining Hub Ore output in that sector.",
                amber.name,
                (STRONGHOLD_MINING_BONUS * 100.0).round() as u32
            )
        }
        QuestId::FirstMiningHub => format!(
            "A Mining Hub ({} cr, {} scrap) deploys bots to harvest asteroids within {}px and raises Global Supply Cap by +{}.",
            MINING_HUB_CREDIT_COST,
            MINING_HUB_SCRAP_COST,
            MINING_HUB_TETHER_RADIUS as u32,
            SUPPLY_CAP_PER_MINING_HUB
        ),
        QuestId::IndustrialLoop => {
            let smelter = factory_stats(FactoryKind::ScrapSmelter);
            format!(
                "Factories refine {} Ore per cycle into credits, scrap, ammo, or ships - even off-screen up to {:.0} minutes of catch-up.",
                smelter.ore_per_cycle,
                OFFSCREEN_CATCHUP_MAX_SECS / 60.0
            )
        }
        QuestId::EmpireCommand => format!(
            "The Empire Dashboard tracks net Ore/min, raids, and Supply Cap ({} base, +{} per Hub, +{} per liberated Stronghold).",
            BASE_EMPIRE_SUPPLY_CAP, SUPPLY_CAP_PER_MINING_HUB, SUPPLY_CAP_PER_STRONGHOLD
        ),
        QuestId::GateMastery => {
            let bonus = (GALAXY_GATE_MASTERY_BONUS * 100.0).round() as u32;
            format!(
                "Clearing Wave {} permanently grants +{}% Turret DMG/Shield and +{}% Fleet DMG across all sectors.",
                DEFENSE_VICTORY_WAVE, bonus, bonus
            )
        }
        QuestId::SectorLiberation => format!(
            "Destroying a Stronghold Core and its Boss permanently liberates that sector: +{}% Mining Hub Ore output in that sector, +{} Supply Cap, and raids stop there. Liberating Crimson Rift also grants +{}% Flagship primary weapon DMG (Conqueror's Overclock).",
            (STRONGHOLD_MINING_BONUS * 100.0).round() as u32,
            SUPPLY_CAP_PER_STRONGHOLD,
            (CONQUEROR_WEAPON_DAMAGE_BONUS * 100.0).round() as u32
        ),
    }
}

/// Returns the 5 scannable guide sections built from live `domain` constants.
#[must_use]
pub fn guide_sections() -> Vec<GuideSection> {
    let cryo = laser_ammo_stats(LaserAmmoType::Cryo);
    let acid = laser_ammo_stats(LaserAmmoType::Acid);
    let arc = laser_ammo_stats(LaserAmmoType::Arc);
    let sab = laser_ammo_stats(LaserAmmoType::Sab);
    let pulse = weapon_emitter_def(WeaponEmitterId::Pulse);
    let flak = weapon_emitter_def(WeaponEmitterId::Flak);
    let mortar = weapon_emitter_def(WeaponEmitterId::Mortar);
    let railgun = weapon_emitter_def(WeaponEmitterId::Railgun);
    let deflector = shield_modulator_def(ShieldModulatorId::Deflector);
    let reactive = shield_modulator_def(ShieldModulatorId::Reactive);
    let bulwark = shield_modulator_def(ShieldModulatorId::Bulwark);
    let smelter = factory_stats(FactoryKind::ScrapSmelter);
    let mastery_pct = (GALAXY_GATE_MASTERY_BONUS * 100.0).round() as u32;

    vec![
        GuideSection {
            title: "1. Combat, Controls & Elemental Ammo (1-5)".to_string(),
            lines: vec![
                format!(
                    "WASD/Arrows move; Mouse aims & fires; Space / RMB / F launches Homing Rockets ({} dmg, {:.1}s CD, max {}).",
                    ROCKET_DAMAGE as u32,
                    ROCKET_COOLDOWN_MS / 1_000.0,
                    ROCKET_MAX_CAPACITY
                ),
                format!(
                    "Shift triggers Micro-Warp Dash ({}px, {:.0}s CD); E triggers EMP Shockwave ({}px radius, strips {}% shields, {:.0}s CD); Q cycles Weapon Emitter (Pilot) or assigns Sector Sweep (Tactical).",
                    MICRO_WARP_DASH_DISTANCE as u32,
                    MICRO_WARP_DASH_COOLDOWN_MS / 1_000.0,
                    EMP_RADIUS as u32,
                    (EMP_SHIELD_STRIP_RATIO * 100.0).round() as u32,
                    EMP_COOLDOWN_MS / 1_000.0
                ),
                format!(
                    "1: X1 Plasma (1x) | 2: {} ({}x, {:.0}% slow {:.0}s) | 3: {} ({}x, {} DPS {:.0}s).",
                    cryo.code,
                    cryo.damage_multiplier as u32,
                    CHILL_SLOW_FACTOR * 100.0,
                    CHILL_DURATION_MS / 1_000.0,
                    acid.code,
                    acid.damage_multiplier as u32,
                    CORRODE_DPS as u32,
                    CORRODE_DURATION_MS / 1_000.0
                ),
                format!(
                    "4: {} ({}x, chains {} targets within {}px) | 5: {} ({}x, drains enemy shield to yours).",
                    arc.code,
                    arc.damage_multiplier as u32,
                    CHAIN_LIGHTNING_MAX_JUMPS,
                    CHAIN_LIGHTNING_RADIUS as u32,
                    sab.code,
                    sab.damage_multiplier as u32
                ),
            ],
        },
        GuideSection {
            title: "2. Loadout, Weapon Emitters, Shield Modulators & Reactor MW".to_string(),
            lines: vec![
                format!(
                    "Base Reactor supplies {} MW; upgrade Reactor Cores in the Shop to power higher-tier Lasers and Generators.",
                    PLAYER_BASE_REACTOR_POWER_MW as u32
                ),
                format!(
                    "Hardware upgrades scale stats by +{}% per tier up to Tier {} using Credits + Scrap.",
                    ((UPGRADE_STAT_MULTIPLIER - 1.0) * 100.0).round() as u32,
                    MAX_UPGRADE_TIER
                ),
                format!(
                    "Weapon Emitters: {}, {}, {}, {} - switch anytime in the Hangar or via emitter hotkeys.",
                    pulse.name, flak.name, mortar.name, railgun.name
                ),
                format!(
                    "Shield Modulators: {}, {}, {} - swap after {:.0}s out of combat.",
                    deflector.name, reactive.name, bulwark.name, SHIELD_MODULATOR_COMBAT_LOCK_SECS
                ),
            ],
        },
        GuideSection {
            title: "3. Fleet, Tactical Command (Tab), Stances & Sector Sweep".to_string(),
            lines: vec![
                format!(
                    "Recruit Vanguard, Aegis Drone, and Siege Frigate units up to your Hull Command Cap and Global Supply Cap ({} base).",
                    BASE_EMPIRE_SUPPLY_CAP
                ),
                format!(
                    "Press Tab to toggle Tactical RTS View: box-select ships, bind Ctrl+1-4 groups, and issue Move/Attack/Garrison orders (max {} units/sector).",
                    MAX_SECTOR_FLEET_UNITS
                ),
                "Fleet Stances - Escort [Z], Engage [X], Hold [V] - control engagement behavior when escorting or defending outposts.".to_string(),
                "Dispatch Sector Sweep task forces from the Empire modal to patrol contested sectors and auto-reinforce from Reserve.".to_string(),
            ],
        },
        GuideSection {
            title: "4. Outposts, Mining Hubs, Factories & Global Supply Cap".to_string(),
            lines: vec![
                format!(
                    "Place a Mining Hub ({} cr, {} scrap) near asteroids within {}px; upgrade up to Tier {} for more Mining Bots.",
                    MINING_HUB_CREDIT_COST,
                    MINING_HUB_SCRAP_COST,
                    MINING_HUB_TETHER_RADIUS as u32,
                    MAX_MINING_HUB_TIER
                ),
                format!(
                    "Build Factories within {}px of a Hub; {} refines {} Ore every {:.0}s.",
                    MINING_HUB_TETHER_RADIUS as u32,
                    smelter.display_name,
                    smelter.ore_per_cycle,
                    smelter.cycle_secs
                ),
                format!(
                    "Build Defense Turrets within {}px of a Hub.",
                    MINING_HUB_TURRET_PERIMETER_RADIUS as u32
                ),
                format!(
                    "Global Supply Cap = {} base + {} per Mining Hub + {} per liberated Stronghold.",
                    BASE_EMPIRE_SUPPLY_CAP, SUPPLY_CAP_PER_MINING_HUB, SUPPLY_CAP_PER_STRONGHOLD
                ),
                format!(
                    "Off-screen outposts continue mining and producing up to {:.0} minutes of catch-up between sector visits.",
                    OFFSCREEN_CATCHUP_MAX_SECS / 60.0
                ),
            ],
        },
        GuideSection {
            title: "5. Galaxy Defense Gate & Alien Strongholds".to_string(),
            lines: vec![
                format!(
                    "Defense Gate: {}s prep before waves; place turrets up to {}px from the Warp Core ({}% sell refund).",
                    DEFENSE_PREP_DURATION_SECS as u32,
                    TURRET_MAX_BUILD_RADIUS as u32,
                    (TURRET_SELL_REFUND_RATIO * 100.0).round() as u32
                ),
                format!(
                    "Clear Wave {} Warden Boss for {} cr + permanent Gate Mastery (+{}% Turret DMG/Shield & +{}% Fleet DMG).",
                    DEFENSE_VICTORY_WAVE, GATE_VICTORY_CREDITS, mastery_pct, mastery_pct
                ),
                format!(
                    "Alien Strongholds ({}px outpost exclusion) guard Amber Belt & Crimson Rift behind Shield Pylons and a Boss.",
                    STRONGHOLD_EXCLUSION_RADIUS as u32
                ),
                format!(
                    "Liberating a Stronghold permanently grants +{}% Mining Hub Ore output in that sector, +{} Supply Cap, stops raids there, and unlocks Replay Siege at {}% payout. Liberating Crimson Rift also grants +{}% Flagship primary weapon DMG (Conqueror's Overclock).",
                    (STRONGHOLD_MINING_BONUS * 100.0).round() as u32,
                    SUPPLY_CAP_PER_STRONGHOLD,
                    (STRONGHOLD_REPLAY_PAYOUT_RATIO * 100.0).round() as u32,
                    (CONQUEROR_WEAPON_DAMAGE_BONUS * 100.0).round() as u32
                ),
            ],
        },
    ]
}

/// Returns concise title + 1-2 sentence contextual hint for `id`.
#[must_use]
pub fn hint_content(id: ContextualHintId) -> HintContent {
    match id {
        ContextualHintId::Shop => HintContent {
            id,
            title: "Galactic Shop".to_string(),
            body: format!(
                "Buy Lasers, Shield/Speed Generators, Reactor Cores, and Ammo Packs. Upgrades scale stats +{}% per tier up to Tier {}.",
                ((UPGRADE_STAT_MULTIPLIER - 1.0) * 100.0).round() as u32,
                MAX_UPGRADE_TIER
            ),
        },
        ContextualHintId::Hangar => HintContent {
            id,
            title: "Ship Hangar & Reactor Grid".to_string(),
            body: format!(
                "Equip hardware within your Reactor MW budget and swap Ship Hulls, Weapon Emitters, or Shield Modulators ({:.0}s combat lock).",
                SHIELD_MODULATOR_COMBAT_LOCK_SECS
            ),
        },
        ContextualHintId::TacticalView => HintContent {
            id,
            title: "Tactical RTS Command (Tab)".to_string(),
            body: format!(
                "Box-select fleet units, assign Ctrl+1-4 groups, right-click to issue Move/Attack/Garrison orders, or place Mining Hubs and Turrets (up to {} units/sector).",
                MAX_SECTOR_FLEET_UNITS
            ),
        },
        ContextualHintId::JumpGate => HintContent {
            id,
            title: "Sector Jump Gates".to_string(),
            body: "Approach a Jump Gate and press J (or click Warp) to travel between Frontier Bay, Amber Belt, Crimson Rift, and the Defense Gate.".to_string(),
        },
        ContextualHintId::DefenseGate => HintContent {
            id,
            title: "Galaxy Defense Gate".to_string(),
            body: format!(
                "Protect the central Warp Core with turrets within {}px. Clear Wave {} to earn Gate Mastery (+{}% Turret & Fleet power).",
                TURRET_MAX_BUILD_RADIUS as u32,
                DEFENSE_VICTORY_WAVE,
                (GALAXY_GATE_MASTERY_BONUS * 100.0).round() as u32
            ),
        },
        ContextualHintId::EmpireCommand => HintContent {
            id,
            title: "Empire Command Dashboard".to_string(),
            body: format!(
                "Monitor Mining Hubs, Factories, Reserve Fleet, and Supply Cap ({} base + {} per Hub + {} per Stronghold), and launch Sector Sweeps.",
                BASE_EMPIRE_SUPPLY_CAP,
                SUPPLY_CAP_PER_MINING_HUB,
                SUPPLY_CAP_PER_STRONGHOLD
            ),
        },
    }
}

/// Returns a concise programmatic tooltip for a [`WeaponEmitterId`].
#[must_use]
pub fn tooltip_for_weapon_emitter(id: WeaponEmitterId) -> String {
    let d = weapon_emitter_def(id);
    format!(
        "{}: {:.2}x DMG, {:.2}x CD, {} bolt(s). {}",
        d.name, d.damage_mult, d.cooldown_mult, d.bolt_count, d.description
    )
}

/// Returns a concise programmatic tooltip for a [`ShieldModulatorId`].
#[must_use]
pub fn tooltip_for_shield_modulator(id: ShieldModulatorId) -> String {
    let d = shield_modulator_def(id);
    format!(
        "{}: {:.0}% shield absorb, {:.2}x max shield ({:.0}s combat lock). {}",
        d.name,
        d.shield_damage_ratio * 100.0,
        d.max_shield_mult,
        SHIELD_MODULATOR_COMBAT_LOCK_SECS,
        d.description
    )
}

/// Returns a concise programmatic tooltip for a [`LaserAmmoType`].
#[must_use]
pub fn tooltip_for_ammo(ammo: LaserAmmoType) -> String {
    let s = laser_ammo_stats(ammo);
    format!(
        "{} ({}): {}x DMG. {}",
        s.code, s.name, s.damage_multiplier as u32, s.description
    )
}

/// Returns a concise programmatic tooltip for a [`TurretKind`].
#[must_use]
pub fn tooltip_for_turret(kind: TurretKind) -> String {
    let s = turret_stats(kind);
    format!(
        "{} ({} cr, {} scrap): {} HP / {} SH, {}px range. {}",
        s.display_name,
        s.credit_cost,
        s.scrap_cost,
        s.hp as u32,
        s.shield as u32,
        s.range as u32,
        s.description
    )
}

/// Returns a concise programmatic tooltip for a [`FactoryKind`].
#[must_use]
pub fn tooltip_for_factory(kind: FactoryKind) -> String {
    let s = factory_stats(kind);
    format!(
        "{} ({} cr, {} scrap, {} ore): {} Ore / {:.0}s cycle, {} HP / {} SH.",
        s.display_name,
        s.credit_cost,
        s.scrap_cost,
        s.ore_cost,
        s.ore_per_cycle,
        s.cycle_secs,
        s.hp as u32,
        s.shield as u32
    )
}

/// Returns a concise programmatic tooltip for a [`FleetUnitKind`].
#[must_use]
pub fn tooltip_for_fleet_unit(kind: FleetUnitKind) -> String {
    let s = fleet_unit_stats(kind);
    format!(
        "{} ({} cr, {} scrap, {} cmd): {} HP / {} SH, {}px range. {}",
        s.display_name,
        s.credit_cost,
        s.scrap_cost,
        s.command_cost,
        s.hp as u32,
        s.shield as u32,
        s.range as u32,
        s.description
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defense::ALL_TURRET_KINDS;
    use crate::fleet::ALL_FLEET_UNIT_KINDS;
    use crate::industry::ALL_FACTORY_KINDS;

    #[test]
    fn quest_tips_and_hints_are_non_empty_and_include_live_constants() {
        for id in QuestId::ALL {
            let tip = quest_tip(id);
            assert!(!tip.trim().is_empty(), "empty tip for {id:?}");
        }
        assert!(quest_tip(QuestId::FlightCheck).contains(&ROCKET_DAMAGE.to_string()));
        assert!(quest_tip(QuestId::GalaxyDefenseGate).contains(&GATE_VICTORY_CREDITS.to_string()));
        assert!(quest_tip(QuestId::FirstMiningHub).contains(&MINING_HUB_CREDIT_COST.to_string()));

        for hint_id in ContextualHintId::ALL {
            let hint = hint_content(hint_id);
            assert!(!hint.title.trim().is_empty());
            assert!(!hint.body.trim().is_empty());
        }
        assert!(
            hint_content(ContextualHintId::EmpireCommand)
                .body
                .contains(&BASE_EMPIRE_SUPPLY_CAP.to_string())
        );
    }

    #[test]
    fn guide_sections_and_tooltips_are_populated_with_live_numbers() {
        let sections = guide_sections();
        assert_eq!(sections.len(), 5);
        for section in &sections {
            assert!(!section.title.trim().is_empty());
            assert!(
                section.title.is_ascii(),
                "non-ASCII guide title: {}",
                section.title
            );
            assert!(!section.lines.is_empty());
            for line in &section.lines {
                assert!(!line.trim().is_empty());
                assert!(line.is_ascii(), "non-ASCII guide line: {line}");
            }
        }
        assert!(sections[0].lines[0].contains(&ROCKET_MAX_CAPACITY.to_string()));
        assert!(sections[4].lines[1].contains(&DEFENSE_VICTORY_WAVE.to_string()));

        for emitter in WeaponEmitterId::all() {
            assert!(!tooltip_for_weapon_emitter(emitter).is_empty());
        }
        for modulator in ShieldModulatorId::all() {
            assert!(!tooltip_for_shield_modulator(modulator).is_empty());
        }
        for ammo in [
            LaserAmmoType::Plasma,
            LaserAmmoType::Cryo,
            LaserAmmoType::Acid,
            LaserAmmoType::Arc,
            LaserAmmoType::Sab,
        ] {
            assert!(!tooltip_for_ammo(ammo).is_empty());
        }
        for turret in ALL_TURRET_KINDS {
            let tt = tooltip_for_turret(turret);
            assert!(tt.contains(&turret_stats(turret).credit_cost.to_string()));
        }
        for factory in ALL_FACTORY_KINDS {
            let tt = tooltip_for_factory(factory);
            assert!(tt.contains(&factory_stats(factory).ore_per_cycle.to_string()));
        }
        for unit in ALL_FLEET_UNIT_KINDS {
            let tt = tooltip_for_fleet_unit(unit);
            assert!(tt.contains(&fleet_unit_stats(unit).credit_cost.to_string()));
        }
    }
}
