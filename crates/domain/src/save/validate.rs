//! Save payload invariant validation and normalization.

use crate::config::{BASE_SAFE_ZONE, MAX_UPGRADE_TIER, item_catalog, reactor_core_catalog};
use crate::defense::has_defense_gate_mastery;
use crate::economy::calculate_item_stats_for_tier;
use crate::equipment::{
    calculate_effective_max_shield, calculate_equipment_bonuses, trim_loadout_for_hull,
};
use crate::fleet::{
    MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit, TransitSquad, calculate_transit_duration,
    fleet_unit_stats, hull_command_capacity,
};
use crate::industry::{
    MAX_MINING_HUB_TIER, MAX_OFFSCREEN_RAID_POWER, MAX_OFFSCREEN_RAIDERS, SavedOffscreenRaid,
    SavedSectorRaidState, SavedSectorState, StructureKind, sector_supports_outposts,
    structure_max_pools_with_mastery,
};
use crate::models::{ItemType, ShieldModulatorId, WeaponEmitterId};
use crate::movement::clamp_to_world_bounds;
use crate::progression::{
    MAX_SHIP_UPGRADE_TIER, calculate_effective_ammo_capacities, calculate_hull_and_perk_stats,
    ship_hull_def,
};
use crate::sector::{SectorId, sector_definition};
use crate::stronghold::{sector_can_experience_raids, sector_is_conquerable};

use super::{
    MAX_RESERVE_UNITS_PER_CLASS, MAX_STRUCTURES_PER_SECTOR, SaveData, SaveValidationError,
    SavedFleetUnit,
};

fn check_non_negative_finite(val: f32, field: &'static str) -> Result<(), SaveValidationError> {
    if !val.is_finite() || val < 0.0 {
        return Err(SaveValidationError::NonFiniteOrNegativeStat(field));
    }
    Ok(())
}

fn check_non_negative_finite_f64(val: f64, field: &'static str) -> Result<(), SaveValidationError> {
    if !val.is_finite() || val < 0.0 {
        return Err(SaveValidationError::NonFiniteOrNegativeStat(field));
    }
    Ok(())
}

/// Validates every invariant on a [`SaveData`] payload and normalizes/clamps coordinates & loadout.
pub fn validate_and_normalize_save_data(
    mut data: SaveData,
) -> Result<SaveData, SaveValidationError> {
    // 1. Validate floats are finite and non-negative
    check_non_negative_finite(data.player_hp, "player_hp")?;
    check_non_negative_finite(data.player_shield, "player_shield")?;
    check_non_negative_finite(data.player_pos.x, "player_pos.x")?;
    check_non_negative_finite(data.player_pos.y, "player_pos.y")?;
    for unit in &data.fleet_units {
        check_non_negative_finite(unit.hp, "fleet_units.hp")?;
        check_non_negative_finite(unit.shield, "fleet_units.shield")?;
    }
    for sector_state in &data.sector_outposts {
        check_non_negative_finite_f64(
            sector_state.last_sim_elapsed_secs,
            "sector_outposts.last_sim_elapsed_secs",
        )?;
        for structure in &sector_state.structures {
            check_non_negative_finite(structure.position.x, "sector_outposts.position.x")?;
            check_non_negative_finite(structure.position.y, "sector_outposts.position.y")?;
            check_non_negative_finite(structure.hp, "sector_outposts.hp")?;
            check_non_negative_finite(structure.shield, "sector_outposts.shield")?;
            check_non_negative_finite(structure.cycle_progress, "sector_outposts.cycle_progress")?;
            check_non_negative_finite(structure.ore_remainder, "sector_outposts.ore_remainder")?;
        }
        for unit in &sector_state.garrison_units {
            check_non_negative_finite(unit.hp, "sector_outposts.garrison_units.hp")?;
            check_non_negative_finite(unit.shield, "sector_outposts.garrison_units.shield")?;
        }
        check_non_negative_finite(
            sector_state.sweep_order.reinforce_threshold_ratio,
            "sector_outposts.sweep_order.reinforce_threshold_ratio",
        )?;
        for unit in &sector_state.sweep_units {
            check_non_negative_finite(unit.hp, "sector_outposts.sweep_units.hp")?;
            check_non_negative_finite(unit.shield, "sector_outposts.sweep_units.shield")?;
        }
    }
    for raid in &data.raid_states {
        check_non_negative_finite(raid.threat, "raid_states.threat")?;
    }
    for squad in &data.transit_squads {
        if !sector_supports_outposts(squad.to_sector) {
            return Err(SaveValidationError::InvalidTransitDestination(
                squad.to_sector,
            ));
        }
        check_non_negative_finite(squad.remaining_secs, "transit_squads.remaining_secs")?;
        check_non_negative_finite(squad.total_secs, "transit_squads.total_secs")?;
        for unit in &squad.units {
            check_non_negative_finite(unit.hp, "transit_squads.units.hp")?;
            check_non_negative_finite(unit.shield, "transit_squads.units.shield")?;
        }
    }

    // 2. Validate catalog item IDs, uniqueness, item tiers, and re-derive authoritative item stats
    let catalog = item_catalog();
    let mut seen_inventory_ids: Vec<&str> = Vec::with_capacity(data.inventory.len());
    for item in &mut data.inventory {
        let Some(cat_item) = catalog.iter().find(|c| c.id == item.id) else {
            return Err(SaveValidationError::UnknownItemId(item.id.clone()));
        };
        if seen_inventory_ids.contains(&item.id.as_str()) {
            return Err(SaveValidationError::DuplicateItemId(item.id.clone()));
        }
        seen_inventory_ids.push(cat_item.id.as_str());
        if item.item_type != cat_item.item_type {
            return Err(SaveValidationError::InvalidEquipmentSlot {
                item_id: item.id.clone(),
                expected_slot: match cat_item.item_type {
                    ItemType::Laser => "laser",
                    ItemType::ShieldGenerator | ItemType::SpeedGenerator => "generator",
                },
            });
        }
        if item.tier < 1 || item.tier > MAX_UPGRADE_TIER {
            return Err(SaveValidationError::InvalidUpgradeTier {
                item_or_system: item.id.clone(),
                tier: item.tier,
            });
        }
        check_non_negative_finite(item.stats.power_draw, "item.stats.power_draw")?;
        if let Some(dmg) = item.stats.damage {
            check_non_negative_finite(dmg, "item.stats.damage")?;
        }
        if let Some(shield) = item.stats.shield {
            check_non_negative_finite(shield, "item.stats.shield")?;
        }
        if let Some(speed) = item.stats.speed_bonus {
            check_non_negative_finite(speed, "item.stats.speed_bonus")?;
        }
        item.stats = calculate_item_stats_for_tier(cat_item, item.tier);
    }

    // 3. Validate purchased reactor core IDs
    let reactors = reactor_core_catalog();
    for reactor_id in &data.purchased_reactors {
        if !reactors.iter().any(|r| r.id == *reactor_id) {
            return Err(SaveValidationError::UnknownReactorId(reactor_id.clone()));
        }
    }

    // 4. Validate permanent system upgrade tiers (0..=4)
    let system_tiers = [
        ("munitions_bay", data.system_upgrades.munitions_bay),
        ("missile_silo", data.system_upgrades.missile_silo),
        ("tractor_beam", data.system_upgrades.tractor_beam),
        ("nanite_repair", data.system_upgrades.nanite_repair),
        ("hull_plating", data.system_upgrades.hull_plating),
    ];
    for (name, tier) in system_tiers {
        if tier > MAX_SHIP_UPGRADE_TIER {
            return Err(SaveValidationError::InvalidUpgradeTier {
                item_or_system: name.to_string(),
                tier,
            });
        }
    }

    // 5. Validate hull, weapon emitter, and shield modulator ownership
    if !data.owned_hulls.contains(&data.active_hull) {
        return Err(SaveValidationError::ActiveHullNotOwned);
    }
    if !data
        .unlocked_weapon_emitters
        .contains(&data.active_weapon_emitter)
    {
        return Err(SaveValidationError::ActiveWeaponEmitterNotUnlocked);
    }
    if !data
        .unlocked_shield_modulators
        .contains(&data.active_shield_modulator)
    {
        return Err(SaveValidationError::ActiveShieldModulatorNotUnlocked);
    }

    // 6. Validate every equipped laser/generator exists in inventory, is unique, and matches slot type
    let mut seen_equipped_lasers: Vec<&str> = Vec::with_capacity(data.equipped_lasers.len());
    for id in &data.equipped_lasers {
        if seen_equipped_lasers.contains(&id.as_str()) {
            return Err(SaveValidationError::DuplicateItemId(id.clone()));
        }
        seen_equipped_lasers.push(id.as_str());
        let Some(item) = data.inventory.iter().find(|item| item.id == *id) else {
            return Err(SaveValidationError::EquippedItemNotInInventory(id.clone()));
        };
        if item.item_type != ItemType::Laser {
            return Err(SaveValidationError::InvalidEquipmentSlot {
                item_id: id.clone(),
                expected_slot: "laser",
            });
        }
    }
    let mut seen_equipped_gens: Vec<&str> = Vec::with_capacity(data.equipped_generators.len());
    for id in &data.equipped_generators {
        if seen_equipped_gens.contains(&id.as_str()) {
            return Err(SaveValidationError::DuplicateItemId(id.clone()));
        }
        seen_equipped_gens.push(id.as_str());
        let Some(item) = data.inventory.iter().find(|item| item.id == *id) else {
            return Err(SaveValidationError::EquippedItemNotInInventory(id.clone()));
        };
        if !matches!(
            item.item_type,
            ItemType::ShieldGenerator | ItemType::SpeedGenerator
        ) {
            return Err(SaveValidationError::InvalidEquipmentSlot {
                item_id: id.clone(),
                expected_slot: "generator",
            });
        }
    }

    // 7. Normalize: redirect imported DefenseGate saves cleanly to FrontierBay Base Safe Zone,
    // clamp player_pos to sector bounds, deduplicate reactors/hulls, trim loadout
    if data.sector == SectorId::DefenseGate {
        data.sector = SectorId::FrontierBay;
        data.player_pos = BASE_SAFE_ZONE.center();
    }
    let sector_def = sector_definition(data.sector);
    data.player_pos = clamp_to_world_bounds(data.player_pos, sector_def.world_bounds);

    let mut unique_hulls = Vec::with_capacity(data.owned_hulls.len());
    for hull in data.owned_hulls {
        if !unique_hulls.contains(&hull) {
            unique_hulls.push(hull);
        }
    }
    data.owned_hulls = unique_hulls;

    let mut unique_emitters = Vec::with_capacity(data.unlocked_weapon_emitters.len().max(1));
    if !data
        .unlocked_weapon_emitters
        .contains(&WeaponEmitterId::Pulse)
    {
        unique_emitters.push(WeaponEmitterId::Pulse);
    }
    for emitter in data.unlocked_weapon_emitters {
        if !unique_emitters.contains(&emitter) {
            unique_emitters.push(emitter);
        }
    }
    data.unlocked_weapon_emitters = unique_emitters;

    let mut unique_modulators = Vec::with_capacity(data.unlocked_shield_modulators.len().max(1));
    if !data
        .unlocked_shield_modulators
        .contains(&ShieldModulatorId::Deflector)
    {
        unique_modulators.push(ShieldModulatorId::Deflector);
    }
    for modulator in data.unlocked_shield_modulators {
        if !unique_modulators.contains(&modulator) {
            unique_modulators.push(modulator);
        }
    }
    data.unlocked_shield_modulators = unique_modulators;

    if !data.auto_rocket_cpu_unlocked {
        data.auto_rocket_cpu_enabled = false;
    }

    let mut unique_reactors = Vec::with_capacity(data.purchased_reactors.len());
    let mut reactor_bonus_mw = 0.0_f32;
    for reactor_id in data.purchased_reactors {
        if !unique_reactors.contains(&reactor_id) {
            if let Some(core) = reactors.iter().find(|r| r.id == reactor_id) {
                reactor_bonus_mw += core.bonus_mw;
            }
            unique_reactors.push(reactor_id);
        }
    }
    data.purchased_reactors = unique_reactors;

    let hull_def = ship_hull_def(data.active_hull);
    let max_power_mw = hull_def.base_reactor_mw + reactor_bonus_mw;
    trim_loadout_for_hull(
        &data.inventory,
        &mut data.equipped_lasers,
        &mut data.equipped_generators,
        hull_def.laser_slots,
        hull_def.generator_slots,
        max_power_mw,
    );

    for item in &mut data.inventory {
        item.equipped =
            data.equipped_lasers.contains(&item.id) || data.equipped_generators.contains(&item.id);
    }

    let hull_stats = calculate_hull_and_perk_stats(data.active_hull, &data.system_upgrades);
    let eq_stats = calculate_equipment_bonuses(
        &data.inventory,
        &data.equipped_lasers,
        &data.equipped_generators,
        max_power_mw,
    );
    data.player_hp = data.player_hp.clamp(1.0, hull_stats.max_hp);
    data.player_shield = data.player_shield.min(calculate_effective_max_shield(
        hull_stats.base_shield,
        eq_stats.total_shield_bonus,
        data.active_shield_modulator,
    ));

    // Clamp ammo & rocket stocks to effective upgraded capacities and reserve pool to sanity ceiling
    let ammo_caps = calculate_effective_ammo_capacities(&data.system_upgrades);
    data.ammo_plasma = data.ammo_plasma.min(ammo_caps.plasma);
    data.ammo_cryo = data.ammo_cryo.min(ammo_caps.cryo);
    data.ammo_acid = data.ammo_acid.min(ammo_caps.acid);
    data.ammo_arc = data.ammo_arc.min(ammo_caps.arc);
    data.ammo_sab = data.ammo_sab.min(ammo_caps.sab);
    data.ammo_rockets = data.ammo_rockets.min(ammo_caps.rockets);

    // 8. Normalize fleet units: drop destroyed units, clamp HP/shield, and auto-dock any
    // hull-command overflow into EmpireReservePool instead of silently losing ships
    let max_cmd = hull_command_capacity(data.active_hull);
    let mut used_cmd = 0u32;
    let mut normalized_fleet = Vec::with_capacity(data.fleet_units.len());
    for mut unit in data.fleet_units {
        if unit.hp <= 0.0 {
            continue;
        }
        let stats = fleet_unit_stats(unit.kind);
        if used_cmd.saturating_add(stats.command_cost) > max_cmd {
            data.reserve_pool.add(unit.kind, 1);
            continue;
        }
        unit.hp = unit.hp.min(stats.hp);
        unit.shield = unit.shield.min(stats.shield);
        used_cmd += stats.command_cost;
        normalized_fleet.push(unit);
    }
    data.fleet_units = normalized_fleet;

    data.reserve_pool.vanguards = data.reserve_pool.vanguards.min(MAX_RESERVE_UNITS_PER_CLASS);
    data.reserve_pool.aegis_drones = data
        .reserve_pool
        .aegis_drones
        .min(MAX_RESERVE_UNITS_PER_CLASS);
    data.reserve_pool.frigates = data.reserve_pool.frigates.min(MAX_RESERVE_UNITS_PER_CLASS);

    // 9. Normalize persistent sector outposts: reject duplicate sectors, keep only open sectors,
    // deduplicate IDs, cap structures & combined garrison+sweep units, clamp coords/HP/shield/progress
    let has_mastery = has_defense_gate_mastery(data.defense_gate_clears);
    let mut seen_outpost_sectors: Vec<SectorId> = Vec::with_capacity(data.sector_outposts.len());
    let mut seen_structure_ids: Vec<u64> = Vec::new();
    let mut normalized_outposts: Vec<SavedSectorState> =
        Vec::with_capacity(data.sector_outposts.len());
    for mut sector_state in data.sector_outposts {
        if seen_outpost_sectors.contains(&sector_state.sector) {
            return Err(SaveValidationError::DuplicateSectorOutpost(
                sector_state.sector,
            ));
        }
        seen_outpost_sectors.push(sector_state.sector);
        if !sector_supports_outposts(sector_state.sector) {
            continue;
        }
        let sec_bounds = sector_definition(sector_state.sector).world_bounds;
        let mut valid_structures =
            Vec::with_capacity(sector_state.structures.len().min(MAX_STRUCTURES_PER_SECTOR));
        for mut st in sector_state.structures {
            if valid_structures.len() >= MAX_STRUCTURES_PER_SECTOR {
                break;
            }
            if st.structure_id == 0 || st.hp <= 0.0 || seen_structure_ids.contains(&st.structure_id)
            {
                continue;
            }
            st.tier = st.tier.clamp(1, MAX_MINING_HUB_TIER);
            let (max_hp, max_shield) =
                structure_max_pools_with_mastery(st.kind, st.tier, has_mastery);
            st.position = clamp_to_world_bounds(st.position, sec_bounds);
            st.hp = st.hp.min(max_hp);
            st.shield = st.shield.min(max_shield);
            st.cycle_progress = st.cycle_progress.clamp(0.0, 0.999_999);
            st.ore_remainder = st.ore_remainder.clamp(0.0, 0.999_999);
            seen_structure_ids.push(st.structure_id);
            valid_structures.push(st);
        }
        let mut valid_garrison: Vec<SavedGarrisonUnit> = Vec::with_capacity(
            sector_state
                .garrison_units
                .len()
                .min(MAX_SECTOR_FLEET_UNITS),
        );
        for mut unit in sector_state.garrison_units {
            if unit.hp <= 0.0 || valid_garrison.len() >= MAX_SECTOR_FLEET_UNITS {
                continue;
            }
            let stats = fleet_unit_stats(unit.kind);
            unit.hp = unit.hp.min(stats.hp);
            unit.shield = unit.shield.min(stats.shield);
            valid_garrison.push(unit);
        }
        let remaining_sector_slots = MAX_SECTOR_FLEET_UNITS.saturating_sub(valid_garrison.len());
        let mut valid_sweep: Vec<SavedFleetUnit> =
            Vec::with_capacity(sector_state.sweep_units.len().min(remaining_sector_slots));
        for mut unit in sector_state.sweep_units {
            if unit.hp <= 0.0 || valid_sweep.len() >= remaining_sector_slots {
                continue;
            }
            let stats = fleet_unit_stats(unit.kind);
            unit.hp = unit.hp.min(stats.hp);
            unit.shield = unit.shield.min(stats.shield);
            valid_sweep.push(unit);
        }
        let max_sweep_target = MAX_SECTOR_FLEET_UNITS as u32;
        sector_state.sweep_order.target_vanguards = sector_state
            .sweep_order
            .target_vanguards
            .min(max_sweep_target);
        sector_state.sweep_order.target_aegis =
            sector_state.sweep_order.target_aegis.min(max_sweep_target);
        sector_state.sweep_order.target_frigates = sector_state
            .sweep_order
            .target_frigates
            .min(max_sweep_target);
        sector_state.sweep_order.reinforce_threshold_ratio = sector_state
            .sweep_order
            .reinforce_threshold_ratio
            .clamp(0.0, 1.0);
        if !valid_structures.is_empty()
            || !valid_garrison.is_empty()
            || !valid_sweep.is_empty()
            || sector_state.sweep_order.enabled
        {
            sector_state.structures = valid_structures;
            sector_state.garrison_units = valid_garrison;
            sector_state.sweep_units = valid_sweep;
            normalized_outposts.push(sector_state);
        }
    }
    data.sector_outposts = normalized_outposts;

    // 10. Validate & normalize liberated sectors, and filter out raids in liberated sectors
    let mut normalized_liberated: Vec<SectorId> = Vec::with_capacity(data.liberated_sectors.len());
    for sector in data.liberated_sectors {
        if !sector_is_conquerable(sector) {
            return Err(SaveValidationError::InvalidLiberatedSector(sector));
        }
        if !normalized_liberated.contains(&sector) {
            normalized_liberated.push(sector);
        }
    }
    normalized_liberated.sort_by_key(|s| s.number());
    data.liberated_sectors = normalized_liberated;

    let mut normalized_raids: Vec<SavedSectorRaidState> =
        Vec::with_capacity(data.raid_states.len());
    for mut raid in data.raid_states {
        if !sector_can_experience_raids(raid.sector, &data.liberated_sectors) {
            continue;
        }
        if normalized_raids.iter().any(|r| r.sector == raid.sector) {
            continue;
        }
        raid.threat = raid.threat.clamp(0.0, 100.0);
        normalized_raids.push(raid);
    }
    data.raid_states = normalized_raids;

    let mut normalized_offscreen_raids: Vec<SavedOffscreenRaid> =
        Vec::with_capacity(data.offscreen_raids.len());
    for mut raid in data.offscreen_raids {
        raid.raider_power = if raid.raider_power.is_finite() {
            raid.raider_power.clamp(0.0, MAX_OFFSCREEN_RAID_POWER)
        } else {
            0.0
        };
        let target_hub_exists = raid.target_hub_id > 0
            && data.sector_outposts.iter().any(|sec| {
                sec.sector == raid.sector
                    && sec.structures.iter().any(|st| {
                        st.kind == StructureKind::MiningHub
                            && st.structure_id == raid.target_hub_id
                            && st.hp > 0.0
                    })
            });
        if !sector_can_experience_raids(raid.sector, &data.liberated_sectors)
            || !target_hub_exists
            || raid.raider_power <= 0.0
            || normalized_offscreen_raids
                .iter()
                .any(|r| r.sector == raid.sector)
        {
            continue;
        }
        let sanitized_initial = if raid.initial_raider_power.is_finite() {
            raid.initial_raider_power
                .clamp(0.0, MAX_OFFSCREEN_RAID_POWER)
        } else {
            raid.raider_power
        };
        raid.initial_raider_power = sanitized_initial
            .max(raid.raider_power)
            .min(MAX_OFFSCREEN_RAID_POWER);
        raid.remaining_raiders = raid.remaining_raiders.clamp(1, MAX_OFFSCREEN_RAIDERS);
        normalized_offscreen_raids.push(raid);
    }
    data.offscreen_raids = normalized_offscreen_raids;

    // 11. Normalize cross-sector troop transit squads
    let mut seen_transit_ids: Vec<u64> = Vec::new();
    let mut normalized_transit: Vec<TransitSquad> = Vec::with_capacity(data.transit_squads.len());
    for mut squad in data.transit_squads {
        if squad.id == 0 || seen_transit_ids.contains(&squad.id) {
            continue;
        }
        let mut valid_units = Vec::with_capacity(squad.units.len().min(MAX_SECTOR_FLEET_UNITS));
        for mut unit in squad.units {
            if unit.hp <= 0.0 || valid_units.len() >= MAX_SECTOR_FLEET_UNITS {
                continue;
            }
            let stats = fleet_unit_stats(unit.kind);
            unit.hp = unit.hp.min(stats.hp);
            unit.shield = unit.shield.min(stats.shield);
            valid_units.push(unit);
        }
        if valid_units.is_empty() {
            continue;
        }
        if squad.total_secs <= 0.0 {
            squad.total_secs = calculate_transit_duration(squad.from_sector, squad.to_sector);
        }
        squad.remaining_secs = squad.remaining_secs.clamp(0.0, squad.total_secs);
        squad.units = valid_units;
        seen_transit_ids.push(squad.id);
        normalized_transit.push(squad);
    }
    data.transit_squads = normalized_transit;
    data.quest_state.validate_and_normalize();

    Ok(data)
}
