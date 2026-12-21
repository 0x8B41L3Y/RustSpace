//! Pure Rust empire-wide telemetry, outpost defense ratings, and off-screen raid resolution math.
//!
//! Zero `bevy` dependencies.

use serde::{Deserialize, Serialize};

use crate::fleet::{
    BASE_EMPIRE_SUPPLY_CAP, EmpireReservePool, FleetUnitKind, SectorSweepOrder,
    calculate_global_supply_cap, fleet_unit_stats,
};
use crate::industry::{
    ALL_FORGE_RECIPES, AsteroidGrade, FactoryKind, ForgeRecipe, MINING_HUB_TURRET_PERIMETER_RADIUS,
    ShipyardRecipe, StructureKind, factory_stats, hub_ore_per_second_with_bonus,
};
use crate::math::distance;
use crate::models::{AlienType, Position};
use crate::sector::SectorId;

/// Strategic defense assessment for a player-built Mining Hub outpost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum DefenseRating {
    Fortified,
    #[default]
    Moderate,
    Vulnerable,
    UnderAttack,
}

impl DefenseRating {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fortified => "FORTIFIED",
            Self::Moderate => "MODERATE",
            Self::Vulnerable => "VULNERABLE",
            Self::UnderAttack => "UNDER ATTACK!",
        }
    }
}

/// Priority tier for clickable HUD & Empire alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AlertSeverity {
    Critical,
    Warning,
    Logistics,
}

/// Complete strategic snapshot of a single Mining Hub outpost and its attached assets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutpostSnapshot {
    pub sector: SectorId,
    pub hub_id: u64,
    pub tier: u8,
    pub hp: f32,
    pub max_hp: f32,
    pub shield: f32,
    pub max_shield: f32,
    pub lowest_structure_hp_ratio: f32,
    pub turret_count: usize,
    pub factory_count: usize,
    pub vanguards: u32,
    pub aegis_drones: u32,
    pub frigates: u32,
    pub defense_rating: DefenseRating,
    pub under_attack: bool,
    pub active_raiders: usize,
    #[serde(default)]
    pub repair_credits: u32,
    #[serde(default)]
    pub repair_scrap: u32,
}

impl OutpostSnapshot {
    /// Returns the outpost's stationed garrison counts as a kind-indexed [`EmpireReservePool`].
    #[must_use]
    pub const fn garrison_pool(&self) -> EmpireReservePool {
        EmpireReservePool::from_counts(self.vanguards, self.aegis_drones, self.frigates)
    }
}

/// Live strategic snapshot of an autonomous Sector Sweep operation in an open sector.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SectorSweepSnapshot {
    pub sector: SectorId,
    pub order: SectorSweepOrder,
    pub live_vanguards: u32,
    pub live_aegis: u32,
    pub live_frigates: u32,
}

impl SectorSweepSnapshot {
    /// Returns the live sweep task-force counts as a kind-indexed [`EmpireReservePool`].
    #[must_use]
    pub const fn live_pool(&self) -> EmpireReservePool {
        EmpireReservePool::from_counts(self.live_vanguards, self.live_aegis, self.live_frigates)
    }

    /// Total live ships currently participating in this sector's sweep operation.
    #[must_use]
    pub const fn live_total(&self) -> u32 {
        self.live_vanguards
            .saturating_add(self.live_aegis)
            .saturating_add(self.live_frigates)
    }
}

/// Empire-wide industrial production, consumption, bottleneck, and asset summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EconomyTelemetry {
    pub ore_produced_per_min: f32,
    pub ore_consumed_per_min: f32,
    pub net_ore_per_min: f32,
    pub credits_per_min: f32,
    pub scrap_per_min: f32,
    pub ammo_per_min: Vec<(ForgeRecipe, f32)>,
    pub active_shipyards: usize,
    pub has_ore_bottleneck: bool,
    pub total_hubs: usize,
    pub total_turrets: usize,
    pub total_factories: usize,
    pub total_fleet_ships: usize,
    pub ships_in_transit: usize,
    pub reserve_pool: EmpireReservePool,
    pub total_empire_ships: usize,
    pub global_supply_cap: usize,
    pub shipyards_globally_paused: bool,
}

impl Default for EconomyTelemetry {
    fn default() -> Self {
        Self {
            ore_produced_per_min: 0.0,
            ore_consumed_per_min: 0.0,
            net_ore_per_min: 0.0,
            credits_per_min: 0.0,
            scrap_per_min: 0.0,
            ammo_per_min: Vec::new(),
            active_shipyards: 0,
            has_ore_bottleneck: false,
            total_hubs: 0,
            total_turrets: 0,
            total_factories: 0,
            total_fleet_ships: 0,
            ships_in_transit: 0,
            reserve_pool: EmpireReservePool::default(),
            total_empire_ships: 0,
            global_supply_cap: BASE_EMPIRE_SUPPLY_CAP,
            shipyards_globally_paused: false,
        }
    }
}

/// Returns `true` if a factory belongs to the outpost anchored at `hub_id`
/// (either explicitly linked or orphaned `parent_hub_id == 0` when `live_hub_count == 1`).
#[must_use]
pub const fn factory_belongs_to_hub(
    parent_hub_id: u64,
    hub_id: u64,
    live_hub_count: usize,
) -> bool {
    parent_hub_id == hub_id || (parent_hub_id == 0 && live_hub_count == 1)
}

/// Returns `true` if an open-sector turret at `turret_pos` falls within the defense perimeter of `hub_pos`.
#[must_use]
pub fn turret_belongs_to_hub(turret_pos: Position, hub_pos: Position) -> bool {
    distance(turret_pos, hub_pos) <= MINING_HUB_TURRET_PERIMETER_RADIUS
}

/// Unified single source of truth determining whether a structure belongs to the outpost
/// anchored at `(hub_id, hub_pos)` across active/off-screen repair and overview queries.
#[must_use]
pub fn structure_belongs_to_outpost(
    kind: StructureKind,
    structure_id: u64,
    parent_hub_id: u64,
    pos: Position,
    hub_id: u64,
    hub_pos: Position,
    live_hub_count: usize,
) -> bool {
    match kind {
        StructureKind::MiningHub => structure_id == hub_id,
        StructureKind::Factory(_) => factory_belongs_to_hub(parent_hub_id, hub_id, live_hub_count),
        StructureKind::Turret(_) => structure_id > 0 && turret_belongs_to_hub(pos, hub_pos),
    }
}

/// Lightweight input record for a single live or off-screen Mining Hub.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EconomyHubInput {
    pub tier: u8,
    pub best_grade: AsteroidGrade,
    pub ore_bonus_mult: f32,
}

/// Lightweight input record for a single live or off-screen Outpost Factory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EconomyFactoryInput {
    pub kind: FactoryKind,
    pub forge_recipe: ForgeRecipe,
    pub shipyard_recipe: ShipyardRecipe,
    pub has_power: bool,
}

/// Output of a single deterministic off-screen raid resolution step.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OffscreenRaidStep {
    pub raider_power_lost: f32,
    pub structure_damage: f32,
    pub garrison_attrition_damage: f32,
}

/// Counts `(vanguards, aegis_drones, frigates)` defending the outpost anchored at `target_hub_id`,
/// including units assigned to `target_hub_id`, unbound sector garrisons (`hub_id == 0`) only when
/// `live_hub_count == 1` (preventing cross-hub double-counting), and sector sweepers.
/// Shared between off-screen raid resolution and Empire Overview snapshots.
#[must_use]
pub fn count_outpost_defenders(
    target_hub_id: u64,
    live_hub_count: usize,
    garrison_units: impl IntoIterator<Item = (u64, FleetUnitKind)>,
    sweep_units: impl IntoIterator<Item = FleetUnitKind>,
) -> (u32, u32, u32) {
    let mut counts = EmpireReservePool::default();
    let include_unbound = live_hub_count == 1;
    for (hub_id, kind) in garrison_units {
        if (target_hub_id > 0 && hub_id == target_hub_id) || (include_unbound && hub_id == 0) {
            counts.add(kind, 1);
        }
    }
    for kind in sweep_units {
        counts.add(kind, 1);
    }
    counts.to_tuple()
}

/// Computes aggregate combat defense power for an outpost's stationed garrison and perimeter turrets,
/// applying Galaxy Gate Mastery's `+15%` turret and fleet damage multipliers when unlocked.
#[must_use]
pub fn calculate_defender_power(
    vanguards: u32,
    aegis_drones: u32,
    frigates: u32,
    turret_count: usize,
    has_mastery: bool,
) -> f32 {
    let fleet_mult = crate::defense::fleet_damage_mult(has_mastery);
    let turret_mult = crate::defense::turret_damage_mult(has_mastery);
    let pool = EmpireReservePool::from_counts(vanguards, aegis_drones, frigates);
    let base_fleet_power: f32 = pool
        .iter_counts()
        .into_iter()
        .map(|(kind, count)| (count as f32) * fleet_unit_stats(kind).defender_power)
        .sum();
    let fleet_power = base_fleet_power * fleet_mult;
    let turret_power = ((turret_count as f32) * 18.0) * turret_mult;
    fleet_power + turret_power
}

/// Computes aggregate offensive raid power for a generated alien raiding squad.
#[must_use]
pub fn calculate_raider_squad_power(enemies: &[AlienType]) -> f32 {
    enemies
        .iter()
        .map(|ty| match ty {
            AlienType::Mite => 4.0,
            AlienType::Swarmer => 6.0,
            AlienType::Skirmisher => 12.0,
            AlienType::Sapper => 15.0,
            AlienType::Sniper => 18.0,
            AlienType::AegisWeaver => 20.0,
            AlienType::HiveCarrier => 40.0,
            AlienType::Juggernaut => 45.0,
        })
        .sum()
}

/// Evaluates an outpost's strategic [`DefenseRating`] based on sector danger, liberation raid
/// suppression, local defense power, hull integrity, and active attack state.
#[must_use]
pub fn calculate_outpost_defense_rating(
    sector: SectorId,
    defender_power: f32,
    hub_hp_ratio: f32,
    under_attack: bool,
    is_liberated: bool,
) -> DefenseRating {
    if under_attack {
        return DefenseRating::UnderAttack;
    }
    if hub_hp_ratio < 0.45 {
        return DefenseRating::Vulnerable;
    }
    if is_liberated {
        return if defender_power >= 30.0 {
            DefenseRating::Fortified
        } else {
            DefenseRating::Moderate
        };
    }

    match sector {
        SectorId::FrontierBay => {
            if defender_power >= 30.0 {
                DefenseRating::Fortified
            } else {
                DefenseRating::Moderate
            }
        }
        SectorId::AmberBelt => {
            if defender_power >= 110.0 {
                DefenseRating::Fortified
            } else if defender_power >= 50.0 {
                DefenseRating::Moderate
            } else {
                DefenseRating::Vulnerable
            }
        }
        SectorId::CrimsonRift => {
            if defender_power >= 170.0 {
                DefenseRating::Fortified
            } else if defender_power >= 85.0 {
                DefenseRating::Moderate
            } else {
                DefenseRating::Vulnerable
            }
        }
        SectorId::DefenseGate => DefenseRating::Moderate,
    }
}

/// Resolves a single off-screen raid skirmish step over `dt_secs`.
///
/// Heavily fortified bases wear down `raider_power` rapidly while taking minimal chip damage;
/// undefended bases take steady hull/shield damage (~35–55s to destroy a full-HP hub) so the
/// player has a fair window to dispatch reinforcements or warp in personally.
#[must_use]
pub fn calculate_offscreen_raid_step(
    raider_power: f32,
    defender_power: f32,
    dt_secs: f32,
) -> OffscreenRaidStep {
    if !dt_secs.is_finite() || dt_secs <= 0.0 || !raider_power.is_finite() || raider_power <= 0.0 {
        return OffscreenRaidStep::default();
    }
    let safe_def = if defender_power.is_finite() && defender_power > 0.0 {
        defender_power
    } else {
        0.0
    };

    let raider_power_lost = (safe_def * 0.045 * dt_secs).min(raider_power);
    let mitigation = (safe_def / (safe_def + raider_power.max(1.0))).clamp(0.0, 0.90);
    let structure_damage = raider_power * 4.5 * (1.0 - mitigation) * dt_secs;
    let garrison_attrition_damage = if safe_def > 0.0 {
        raider_power * 2.2 * (1.0 - mitigation * 0.5) * dt_secs
    } else {
        0.0
    };

    OffscreenRaidStep {
        raider_power_lost,
        structure_damage,
        garrison_attrition_damage,
    }
}

/// Inputs for [`calculate_economy_telemetry`] aggregated across active and off-screen sectors.
#[derive(Debug, Clone, Copy)]
pub struct EconomyTelemetryInput<'a> {
    pub hubs: &'a [EconomyHubInput],
    pub factories: &'a [EconomyFactoryInput],
    pub total_turrets: usize,
    pub total_fleet_ships: usize,
    pub ships_in_transit: usize,
    pub reserve_pool: EmpireReservePool,
    pub conquered_strongholds: usize,
    pub shipyards_globally_paused: bool,
}

/// Aggregates empire-wide production, consumption, bottleneck status, and asset totals across
/// all active and off-screen sectors.
#[must_use]
pub fn calculate_economy_telemetry(input: &EconomyTelemetryInput<'_>) -> EconomyTelemetry {
    let EconomyTelemetryInput {
        hubs,
        factories,
        total_turrets,
        total_fleet_ships,
        ships_in_transit,
        reserve_pool,
        conquered_strongholds,
        shipyards_globally_paused,
    } = *input;
    let mut ore_produced_per_min = 0.0_f32;
    for hub in hubs {
        ore_produced_per_min +=
            hub_ore_per_second_with_bonus(hub.tier, hub.best_grade, hub.ore_bonus_mult) * 60.0;
    }

    let mut ore_consumed_per_min = 0.0_f32;
    let mut credits_per_min = 0.0_f32;
    let mut scrap_per_min = 0.0_f32;
    let mut active_shipyards = 0usize;
    let mut ammo_totals = [0.0_f32; ALL_FORGE_RECIPES.len()];

    for factory in factories {
        if !factory.has_power {
            continue;
        }
        let stats = factory_stats(factory.kind);
        match factory.kind {
            FactoryKind::ScrapSmelter => {
                let cycles_per_min = 60.0 / stats.cycle_secs.max(0.1);
                ore_consumed_per_min += (stats.ore_per_cycle as f32) * cycles_per_min;
                credits_per_min += (stats.smelter_credits_output as f32) * cycles_per_min;
                scrap_per_min += (stats.smelter_scrap_output as f32) * cycles_per_min;
            }
            FactoryKind::MunitionsForge => {
                let cycles_per_min = 60.0 / stats.cycle_secs.max(0.1);
                ore_consumed_per_min += (stats.ore_per_cycle as f32) * cycles_per_min;
                if let Some(idx) = ALL_FORGE_RECIPES
                    .iter()
                    .position(|&r| r == factory.forge_recipe)
                {
                    ammo_totals[idx] +=
                        (factory.forge_recipe.output_amount() as f32) * cycles_per_min;
                }
            }
            FactoryKind::FleetShipyard => {
                active_shipyards += 1;
                let cycles_per_min = 60.0 / factory.shipyard_recipe.cycle_secs().max(0.1);
                ore_consumed_per_min +=
                    (factory.shipyard_recipe.ore_cost() as f32) * cycles_per_min;
            }
        }
    }

    let ammo_per_min: Vec<(ForgeRecipe, f32)> = ALL_FORGE_RECIPES
        .into_iter()
        .zip(ammo_totals)
        .filter(|&(_, rate)| rate > 0.0)
        .collect();

    let net_ore_per_min = ore_produced_per_min - ore_consumed_per_min;
    let has_ore_bottleneck = ore_consumed_per_min > ore_produced_per_min + 0.1;

    let total_empire_ships = total_fleet_ships.saturating_add(reserve_pool.total());
    let global_supply_cap =
        calculate_global_supply_cap(hubs.len(), conquered_strongholds).max(BASE_EMPIRE_SUPPLY_CAP);

    EconomyTelemetry {
        ore_produced_per_min,
        ore_consumed_per_min,
        net_ore_per_min,
        credits_per_min,
        scrap_per_min,
        ammo_per_min,
        active_shipyards,
        has_ore_bottleneck,
        total_hubs: hubs.len(),
        total_turrets,
        total_factories: factories.len(),
        total_fleet_ships,
        ships_in_transit,
        reserve_pool,
        total_empire_ships,
        global_supply_cap,
        shipyards_globally_paused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defense_ratings_grade_safe_and_contested_sectors() {
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::FrontierBay, 0.0, 1.0, false, false),
            DefenseRating::Moderate
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::FrontierBay, 40.0, 1.0, false, false),
            DefenseRating::Fortified
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::AmberBelt, 10.0, 1.0, false, false),
            DefenseRating::Vulnerable
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::AmberBelt, 70.0, 1.0, false, false),
            DefenseRating::Moderate
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::AmberBelt, 140.0, 1.0, false, false),
            DefenseRating::Fortified
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::CrimsonRift, 140.0, 1.0, false, false),
            DefenseRating::Moderate
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::CrimsonRift, 200.0, 1.0, false, false),
            DefenseRating::Fortified
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::AmberBelt, 200.0, 1.0, true, false),
            DefenseRating::UnderAttack
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::FrontierBay, 100.0, 0.30, false, false),
            DefenseRating::Vulnerable
        );
        // Liberated sectors suppress raids and use safe-sector thresholds
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::AmberBelt, 0.0, 1.0, false, true),
            DefenseRating::Moderate
        );
        assert_eq!(
            calculate_outpost_defense_rating(SectorId::CrimsonRift, 36.0, 1.0, false, true),
            DefenseRating::Fortified
        );
    }

    #[test]
    fn offscreen_raid_step_repels_when_fortified_and_damages_when_undefended() {
        let base_power = calculate_defender_power(4, 2, 2, 4, false);
        let mastery_power = calculate_defender_power(4, 2, 2, 4, true);
        assert!(base_power > 150.0);
        assert!((mastery_power - base_power * 1.15).abs() < 1e-3);

        let mut raider_power = 90.0_f32;
        let mut total_struct_dmg = 0.0_f32;
        for _ in 0..20 {
            let step = calculate_offscreen_raid_step(raider_power, base_power, 2.0);
            raider_power = (raider_power - step.raider_power_lost).max(0.0);
            total_struct_dmg += step.structure_damage;
        }
        assert_eq!(
            raider_power, 0.0,
            "Fortified outpost must wipe out the off-screen raid"
        );
        assert!(
            total_struct_dmg < 5_000.0,
            "Fortified outpost should only take light chip damage (got {total_struct_dmg})"
        );

        // Undefended outpost takes steady hull damage and never reduces raider power
        let undefended_step = calculate_offscreen_raid_step(90.0, 0.0, 2.0);
        assert_eq!(undefended_step.raider_power_lost, 0.0);
        assert_eq!(undefended_step.garrison_attrition_damage, 0.0);
        assert!(undefended_step.structure_damage > 500.0);
    }

    #[test]
    fn economy_telemetry_computes_net_ore_and_detects_bottlenecks() {
        // 1 Tier-1 Standard hub produces ~461 Ore/min; 3 Smelters consume 3 * (25 * 7.5) = 562.5 Ore/min -> bottleneck!
        let hubs = [EconomyHubInput {
            tier: 1,
            best_grade: AsteroidGrade::Standard,
            ore_bonus_mult: 1.0,
        }];
        let factories = [
            EconomyFactoryInput {
                kind: FactoryKind::ScrapSmelter,
                forge_recipe: ForgeRecipe::default(),
                shipyard_recipe: ShipyardRecipe::default(),
                has_power: true,
            },
            EconomyFactoryInput {
                kind: FactoryKind::ScrapSmelter,
                forge_recipe: ForgeRecipe::default(),
                shipyard_recipe: ShipyardRecipe::default(),
                has_power: true,
            },
            EconomyFactoryInput {
                kind: FactoryKind::ScrapSmelter,
                forge_recipe: ForgeRecipe::default(),
                shipyard_recipe: ShipyardRecipe::default(),
                has_power: true,
            },
        ];

        let tele = calculate_economy_telemetry(&EconomyTelemetryInput {
            hubs: &hubs,
            factories: &factories,
            total_turrets: 2,
            total_fleet_ships: 12,
            ships_in_transit: 4,
            reserve_pool: EmpireReservePool::default(),
            conquered_strongholds: 0,
            shipyards_globally_paused: false,
        });
        assert!(tele.has_ore_bottleneck);
        assert!(tele.net_ore_per_min < 0.0);
        assert!(tele.credits_per_min > 0.0);
        assert!(tele.scrap_per_min > 0.0);
        assert_eq!(tele.total_hubs, 1);
        assert_eq!(tele.total_turrets, 2);
        assert_eq!(tele.total_factories, 3);
        assert_eq!(tele.total_fleet_ships, 12);
        assert_eq!(tele.ships_in_transit, 4);
        assert_eq!(tele.total_empire_ships, 12);
        assert_eq!(tele.global_supply_cap, 55);

        // With 1 Tier-3 Pristine hub + 1 MunitionsForge + 1 Shipyard -> positive net Ore, no bottleneck
        let rich_hubs = [EconomyHubInput {
            tier: 3,
            best_grade: AsteroidGrade::Pristine,
            ore_bonus_mult: 1.0,
        }];
        let balanced_factories = [
            EconomyFactoryInput {
                kind: FactoryKind::MunitionsForge,
                forge_recipe: ForgeRecipe::AcidX3,
                shipyard_recipe: ShipyardRecipe::default(),
                has_power: true,
            },
            EconomyFactoryInput {
                kind: FactoryKind::FleetShipyard,
                forge_recipe: ForgeRecipe::default(),
                shipyard_recipe: ShipyardRecipe::VanguardInterceptor,
                has_power: true,
            },
        ];
        let reserve = EmpireReservePool {
            vanguards: 5,
            aegis_drones: 2,
            frigates: 1,
        };
        let tele_ok = calculate_economy_telemetry(&EconomyTelemetryInput {
            hubs: &rich_hubs,
            factories: &balanced_factories,
            total_turrets: 4,
            total_fleet_ships: 20,
            ships_in_transit: 0,
            reserve_pool: reserve,
            conquered_strongholds: 0,
            shipyards_globally_paused: true,
        });
        assert!(!tele_ok.has_ore_bottleneck);
        assert!(tele_ok.net_ore_per_min > 0.0);
        assert_eq!(tele_ok.active_shipyards, 1);
        assert_eq!(tele_ok.ammo_per_min.len(), 1);
        assert_eq!(tele_ok.ammo_per_min[0].0, ForgeRecipe::AcidX3);
        assert_eq!(tele_ok.reserve_pool, reserve);
        assert_eq!(tele_ok.total_empire_ships, 28);
        assert_eq!(tele_ok.global_supply_cap, 55);
        assert!(tele_ok.shipyards_globally_paused);
    }

    #[test]
    fn default_economy_telemetry_uses_base_supply_cap_and_outpost_grouping() {
        let def = EconomyTelemetry::default();
        assert_eq!(def.global_supply_cap, BASE_EMPIRE_SUPPLY_CAP);

        let hub_pos = Position::new(1_000.0, 1_000.0);
        assert!(structure_belongs_to_outpost(
            StructureKind::MiningHub,
            10,
            0,
            hub_pos,
            10,
            hub_pos,
            2,
        ));
        assert!(!structure_belongs_to_outpost(
            StructureKind::MiningHub,
            11,
            0,
            hub_pos,
            10,
            hub_pos,
            2,
        ));
        assert!(structure_belongs_to_outpost(
            StructureKind::Factory(FactoryKind::ScrapSmelter),
            20,
            0,
            hub_pos,
            10,
            hub_pos,
            1,
        ));
        assert!(!structure_belongs_to_outpost(
            StructureKind::Factory(FactoryKind::ScrapSmelter),
            20,
            0,
            hub_pos,
            10,
            hub_pos,
            2,
        ));
        assert!(structure_belongs_to_outpost(
            StructureKind::Turret(crate::defense::TurretKind::FlakBattery),
            30,
            0,
            Position::new(1_400.0, 1_000.0),
            10,
            hub_pos,
            2,
        ));
        assert!(!structure_belongs_to_outpost(
            StructureKind::Turret(crate::defense::TurretKind::FlakBattery),
            30,
            0,
            Position::new(1_800.0, 1_000.0),
            10,
            hub_pos,
            2,
        ));

        let counts_single_hub = count_outpost_defenders(
            10,
            1,
            [
                (10, FleetUnitKind::VanguardInterceptor),
                (0, FleetUnitKind::AegisSupportDrone),
                (99, FleetUnitKind::SiegeFrigate),
            ],
            [
                FleetUnitKind::SiegeFrigate,
                FleetUnitKind::VanguardInterceptor,
            ],
        );
        assert_eq!(counts_single_hub, (2, 1, 1));

        // Multiple hubs must never double-count unbound hub_id == 0 garrisons
        let counts_multi_hub = count_outpost_defenders(
            10,
            2,
            [
                (10, FleetUnitKind::VanguardInterceptor),
                (0, FleetUnitKind::AegisSupportDrone),
                (99, FleetUnitKind::SiegeFrigate),
            ],
            [FleetUnitKind::SiegeFrigate],
        );
        assert_eq!(counts_multi_hub, (1, 0, 1));
    }
}
