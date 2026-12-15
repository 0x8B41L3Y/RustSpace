//! Pure save file format, deterministic FNV-1a checksum, and strict corruption/schema validator.
//!
//! Zero `bevy` dependencies. Safe to call on untrusted or user-imported JSON files.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::{BASE_SAFE_ZONE, MAX_UPGRADE_TIER, item_catalog, reactor_core_catalog};
use crate::defense::has_defense_gate_mastery;
use crate::equipment::{
    calculate_effective_max_shield, calculate_equipment_bonuses, trim_loadout_for_hull,
};
use crate::fleet::{
    EmpireReservePool, FleetStance, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit,
    TransitSquad, calculate_transit_duration, fleet_unit_stats, hull_command_capacity,
};
use crate::industry::{
    MAX_MINING_HUB_TIER, SavedOffscreenRaid, SavedSectorRaidState, SavedSectorState,
    sector_supports_outposts, structure_max_pools_with_mastery,
};
use crate::models::{
    InventoryItem, ItemType, LaserAmmoType, Position, ShieldModulatorId, WeaponEmitterId,
};
use crate::movement::clamp_to_world_bounds;
use crate::progression::{
    MAX_SHIP_UPGRADE_TIER, ShipHullId, ShipSystemUpgrades, calculate_effective_ammo_capacities,
    calculate_hull_and_perk_stats, ship_hull_def,
};
use crate::sector::{SectorId, sector_definition};
use crate::stronghold::{sector_can_experience_raids, sector_is_conquerable};

/// Current save file schema version.
pub const SAVE_FORMAT_VERSION: u32 = 6;

/// Maximum accepted raw JSON size (1 MiB) to guard against oversized/corrupt inputs.
pub const MAX_SAVE_JSON_BYTES: usize = 1024 * 1024;

/// Sanity ceiling for persisted outpost structures per sector.
pub const MAX_STRUCTURES_PER_SECTOR: usize = 128;

/// Sanity ceiling for docked ships per class in [`EmpireReservePool`].
pub const MAX_RESERVE_UNITS_PER_CLASS: u32 = 10_000;

const FNV1A_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Versioned, checksum-protected save file envelope written to disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveFileEnvelope {
    pub version: u32,
    pub checksum: u64,
    pub saved_at_unix: u64,
    pub data: SaveData,
}

/// Serialized persistent snapshot of a recruited Personal Fleet unit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SavedFleetUnit {
    pub kind: FleetUnitKind,
    pub hp: f32,
    pub shield: f32,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Complete persistent game state snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveData {
    pub sector: SectorId,
    pub player_pos: Position,
    pub player_hp: f32,
    pub player_shield: f32,
    pub xp: u32,
    pub credits: u32,
    pub scrap: u32,
    pub aliens_defeated: u32,
    pub active_hull: ShipHullId,
    pub owned_hulls: Vec<ShipHullId>,
    pub inventory: Vec<InventoryItem>,
    pub equipped_lasers: Vec<String>,
    pub equipped_generators: Vec<String>,
    pub purchased_reactors: Vec<String>,
    pub active_weapon_emitter: WeaponEmitterId,
    pub unlocked_weapon_emitters: Vec<WeaponEmitterId>,
    pub active_shield_modulator: ShieldModulatorId,
    pub unlocked_shield_modulators: Vec<ShieldModulatorId>,
    pub auto_rocket_cpu_unlocked: bool,
    pub auto_rocket_cpu_enabled: bool,
    pub system_upgrades: ShipSystemUpgrades,
    pub ammo_plasma: u32,
    pub ammo_cryo: u32,
    pub ammo_acid: u32,
    pub ammo_arc: u32,
    pub ammo_sab: u32,
    pub ammo_rockets: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fleet_units: Vec<SavedFleetUnit>,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub highest_defense_wave: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub defense_gate_clears: u32,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub ore: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sector_outposts: Vec<SavedSectorState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub raid_states: Vec<SavedSectorRaidState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transit_squads: Vec<TransitSquad>,
    #[serde(default, skip_serializing_if = "EmpireReservePool::is_empty")]
    pub reserve_pool: EmpireReservePool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub shipyards_globally_paused: bool,
    #[serde(default, skip_serializing_if = "FleetStance::is_default")]
    pub default_stance: FleetStance,
    #[serde(default, skip_serializing_if = "LaserAmmoType::is_default")]
    pub selected_ammo: LaserAmmoType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub offscreen_raids: Vec<SavedOffscreenRaid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub liberated_sectors: Vec<SectorId>,
}

/// Strict validation error returned when decoding or verifying a save file fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveValidationError {
    MalformedJson(String),
    UnsupportedVersion {
        found: u32,
        expected: u32,
    },
    ChecksumMismatch,
    NonFiniteOrNegativeStat(&'static str),
    UnknownItemId(String),
    DuplicateItemId(String),
    InvalidEquipmentSlot {
        item_id: String,
        expected_slot: &'static str,
    },
    UnknownReactorId(String),
    InvalidUpgradeTier {
        item_or_system: String,
        tier: u8,
    },
    ActiveHullNotOwned,
    ActiveWeaponEmitterNotUnlocked,
    ActiveShieldModulatorNotUnlocked,
    EquippedItemNotInInventory(String),
    DuplicateSectorOutpost(SectorId),
    InvalidTransitDestination(SectorId),
    InvalidLiberatedSector(SectorId),
}

impl fmt::Display for SaveValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MalformedJson(reason) => write!(f, "Malformed JSON: {reason}"),
            Self::UnsupportedVersion { found, expected } => {
                write!(f, "Unsupported save version {found} (expected {expected})")
            }
            Self::ChecksumMismatch => write!(f, "Checksum mismatch (file corrupted or tampered)"),
            Self::NonFiniteOrNegativeStat(field) => {
                write!(f, "Invalid non-finite or negative stat: {field}")
            }
            Self::UnknownItemId(id) => write!(f, "Unknown equipment item ID: {id}"),
            Self::DuplicateItemId(id) => write!(f, "Duplicate equipment item ID: {id}"),
            Self::InvalidEquipmentSlot {
                item_id,
                expected_slot,
            } => write!(
                f,
                "Equipment item '{item_id}' does not match {expected_slot} slot type"
            ),
            Self::UnknownReactorId(id) => write!(f, "Unknown reactor core ID: {id}"),
            Self::InvalidUpgradeTier {
                item_or_system,
                tier,
            } => write!(f, "Invalid upgrade tier {tier} for {item_or_system}"),
            Self::ActiveHullNotOwned => write!(f, "Active ship hull is not in owned hulls list"),
            Self::ActiveWeaponEmitterNotUnlocked => {
                write!(f, "Active weapon emitter is not in unlocked emitters list")
            }
            Self::ActiveShieldModulatorNotUnlocked => write!(
                f,
                "Active shield modulator is not in unlocked modulators list"
            ),
            Self::EquippedItemNotInInventory(id) => {
                write!(f, "Equipped item '{id}' is missing from inventory")
            }
            Self::DuplicateSectorOutpost(sector) => {
                write!(f, "Duplicate sector outpost entry for {sector:?}")
            }
            Self::InvalidTransitDestination(sector) => {
                write!(f, "Invalid transit squad destination sector: {sector:?}")
            }
            Self::InvalidLiberatedSector(sector) => {
                write!(f, "Sector {sector:?} cannot be liberated")
            }
        }
    }
}

impl std::error::Error for SaveValidationError {}

/// Deterministic 64-bit FNV-1a hash over raw bytes.
#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = FNV1A_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV1A_PRIME);
    }
    hash
}

/// Computes the canonical checksum for a [`SaveData`] payload.
fn compute_save_checksum(data: &SaveData) -> Result<u64, String> {
    let canonical = serde_json::to_vec(data).map_err(|e| e.to_string())?;
    Ok(fnv1a_64(&canonical))
}

/// Serializes `data` into a checksum-protected, pretty-printed [`SaveFileEnvelope`] JSON string.
pub fn encode_save(data: &SaveData, saved_at_unix: u64) -> Result<String, String> {
    let checksum = compute_save_checksum(data)?;
    let envelope = SaveFileEnvelope {
        version: SAVE_FORMAT_VERSION,
        checksum,
        saved_at_unix,
        data: data.clone(),
    };
    serde_json::to_string_pretty(&envelope).map_err(|e| e.to_string())
}

/// Parses, checksum-verifies, validates, and normalizes a raw save JSON string.
pub fn decode_and_validate_save(raw_json: &str) -> Result<SaveData, SaveValidationError> {
    if raw_json.trim().is_empty() {
        return Err(SaveValidationError::MalformedJson(
            "empty save file".to_string(),
        ));
    }
    if raw_json.len() > MAX_SAVE_JSON_BYTES {
        return Err(SaveValidationError::MalformedJson(format!(
            "save file exceeds {} byte limit",
            MAX_SAVE_JSON_BYTES
        )));
    }

    let envelope: SaveFileEnvelope = serde_json::from_str(raw_json)
        .map_err(|err| SaveValidationError::MalformedJson(err.to_string()))?;

    if envelope.version != SAVE_FORMAT_VERSION {
        return Err(SaveValidationError::UnsupportedVersion {
            found: envelope.version,
            expected: SAVE_FORMAT_VERSION,
        });
    }

    let expected_checksum =
        compute_save_checksum(&envelope.data).map_err(SaveValidationError::MalformedJson)?;
    if envelope.checksum != expected_checksum {
        return Err(SaveValidationError::ChecksumMismatch);
    }

    validate_and_normalize_save_data(envelope.data)
}

fn check_non_negative_finite(val: f32, field: &'static str) -> Result<(), SaveValidationError> {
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
        check_non_negative_finite(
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
    for raid in &data.offscreen_raids {
        check_non_negative_finite(raid.raider_power, "offscreen_raids.raider_power")?;
        check_non_negative_finite(
            raid.initial_raider_power,
            "offscreen_raids.initial_raider_power",
        )?;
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

    // 2. Validate catalog item IDs, uniqueness, item tiers, and item stats
    let catalog = item_catalog();
    let mut seen_inventory_ids: Vec<&str> = Vec::with_capacity(data.inventory.len());
    for item in &data.inventory {
        let Some(cat_item) = catalog.iter().find(|c| c.id == item.id) else {
            return Err(SaveValidationError::UnknownItemId(item.id.clone()));
        };
        if seen_inventory_ids.contains(&item.id.as_str()) {
            return Err(SaveValidationError::DuplicateItemId(item.id.clone()));
        }
        seen_inventory_ids.push(item.id.as_str());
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

    data.reserve_pool.vanguards = data.reserve_pool.vanguards.min(MAX_RESERVE_UNITS_PER_CLASS);
    data.reserve_pool.aegis_drones = data
        .reserve_pool
        .aegis_drones
        .min(MAX_RESERVE_UNITS_PER_CLASS);
    data.reserve_pool.frigates = data.reserve_pool.frigates.min(MAX_RESERVE_UNITS_PER_CLASS);

    // 8. Normalize fleet units: drop destroyed units, clamp HP/shield, enforce hull command capacity
    let max_cmd = hull_command_capacity(data.active_hull);
    let mut used_cmd = 0u32;
    let mut normalized_fleet = Vec::with_capacity(data.fleet_units.len());
    for mut unit in data.fleet_units {
        if unit.hp <= 0.0 {
            continue;
        }
        let stats = fleet_unit_stats(unit.kind);
        if used_cmd.saturating_add(stats.command_cost) > max_cmd {
            continue;
        }
        unit.hp = unit.hp.min(stats.hp);
        unit.shield = unit.shield.min(stats.shield);
        used_cmd += stats.command_cost;
        normalized_fleet.push(unit);
    }
    data.fleet_units = normalized_fleet;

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
        if !sector_can_experience_raids(raid.sector, &data.liberated_sectors)
            || raid.target_hub_id == 0
            || raid.raider_power <= 0.0
            || normalized_offscreen_raids
                .iter()
                .any(|r| r.sector == raid.sector)
        {
            continue;
        }
        raid.initial_raider_power = raid.initial_raider_power.max(raid.raider_power);
        raid.remaining_raiders = raid.remaining_raiders.max(1);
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

    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::PLAYER_SPAWN_POSITION;

    fn sample_save_data() -> SaveData {
        let catalog = item_catalog();
        let laser = InventoryItem::from(catalog.iter().find(|i| i.id == "las_1").unwrap().clone());
        let shield = InventoryItem::from(catalog.iter().find(|i| i.id == "shd_1").unwrap().clone());

        SaveData {
            sector: SectorId::AmberBelt,
            player_pos: Position::new(1_500.0, 2_200.0),
            player_hp: 18_500.0,
            player_shield: 9_200.0,
            xp: 12_340,
            credits: 85_000,
            scrap: 140,
            aliens_defeated: 42,
            active_hull: ShipHullId::Bastion,
            owned_hulls: vec![ShipHullId::DartMk1, ShipHullId::Bastion],
            inventory: vec![laser, shield],
            equipped_lasers: vec!["las_1".to_string()],
            equipped_generators: vec!["shd_1".to_string()],
            purchased_reactors: vec!["reactor_1".to_string()],
            active_weapon_emitter: WeaponEmitterId::Mortar,
            unlocked_weapon_emitters: vec![WeaponEmitterId::Pulse, WeaponEmitterId::Mortar],
            active_shield_modulator: ShieldModulatorId::Bulwark,
            unlocked_shield_modulators: vec![
                ShieldModulatorId::Deflector,
                ShieldModulatorId::Bulwark,
            ],
            auto_rocket_cpu_unlocked: true,
            auto_rocket_cpu_enabled: true,
            system_upgrades: ShipSystemUpgrades {
                munitions_bay: 2,
                missile_silo: 1,
                tractor_beam: 3,
                nanite_repair: 1,
                hull_plating: 2,
            },
            ammo_plasma: 1_800,
            ammo_cryo: 120,
            ammo_acid: 60,
            ammo_arc: 25,
            ammo_sab: 900,
            ammo_rockets: 45,
            fleet_units: vec![
                SavedFleetUnit {
                    kind: FleetUnitKind::VanguardInterceptor,
                    hp: 3_200.0,
                    shield: 2_400.0,
                },
                SavedFleetUnit {
                    kind: FleetUnitKind::AegisSupportDrone,
                    hp: 3_800.0,
                    shield: 5_000.0,
                },
            ],
            highest_defense_wave: 4,
            defense_gate_clears: 1,
            ore: 350,
            sector_outposts: vec![SavedSectorState {
                sector: SectorId::AmberBelt,
                structures: vec![crate::industry::SavedSectorStructure {
                    structure_id: 1,
                    kind: crate::industry::StructureKind::MiningHub,
                    position: Position::new(2_160.0, 2_860.0),
                    hp: 13_500.0,
                    shield: 7_200.0,
                    tier: 2,
                    parent_hub_id: 0,
                    forge_recipe: crate::industry::ForgeRecipe::default(),
                    shipyard_recipe: crate::industry::ShipyardRecipe::default(),
                    paused: false,
                    output_mode: crate::industry::ShipyardOutputMode::default(),
                    cycle_progress: 0.35,
                    ore_remainder: 0.42,
                }],
                last_sim_elapsed_secs: 42.5,
                garrison_units: vec![SavedGarrisonUnit {
                    kind: FleetUnitKind::SiegeFrigate,
                    hp: 8_500.0,
                    shield: 6_500.0,
                    hub_id: 1,
                }],
                sweep_order: crate::fleet::SectorSweepOrder::default(),
                sweep_units: vec![],
            }],
            raid_states: vec![SavedSectorRaidState {
                sector: SectorId::AmberBelt,
                threat: 45.0,
                raid_count: 1,
            }],
            transit_squads: vec![TransitSquad {
                id: 1,
                from_sector: SectorId::FrontierBay,
                to_sector: SectorId::AmberBelt,
                target_hub_id: Some(1),
                units: vec![SavedFleetUnit {
                    kind: FleetUnitKind::VanguardInterceptor,
                    hp: 3_200.0,
                    shield: 2_400.0,
                }],
                remaining_secs: 4.5,
                total_secs: 8.0,
            }],
            reserve_pool: EmpireReservePool {
                vanguards: 6,
                aegis_drones: 2,
                frigates: 1,
            },
            shipyards_globally_paused: true,
            default_stance: FleetStance::Engage,
            selected_ammo: LaserAmmoType::Arc,
            offscreen_raids: vec![SavedOffscreenRaid {
                sector: SectorId::CrimsonRift,
                target_hub_id: 9,
                raider_power: 75.0,
                initial_raider_power: 120.0,
                remaining_raiders: 4,
                low_hp_alerted: true,
            }],
            liberated_sectors: Vec::new(),
        }
    }

    #[test]
    fn encode_decode_round_trip_succeeds() {
        let mut original = sample_save_data();
        // Ensure equipped flags match normalized form
        for item in &mut original.inventory {
            item.equipped = true;
        }
        let encoded = encode_save(&original, 1_700_000_000).expect("encode must succeed");
        let decoded = decode_and_validate_save(&encoded).expect("decode must succeed");
        assert_eq!(decoded, original);
    }

    #[test]
    fn rejects_empty_and_truncated_json() {
        assert!(matches!(
            decode_and_validate_save(""),
            Err(SaveValidationError::MalformedJson(_))
        ));
        assert!(matches!(
            decode_and_validate_save("   \n\t "),
            Err(SaveValidationError::MalformedJson(_))
        ));

        let encoded = encode_save(&sample_save_data(), 100).unwrap();
        let truncated = &encoded[..encoded.len() / 2];
        assert!(matches!(
            decode_and_validate_save(truncated),
            Err(SaveValidationError::MalformedJson(_))
        ));
    }

    #[test]
    fn rejects_tampered_credits_via_checksum_mismatch() {
        let encoded = encode_save(&sample_save_data(), 100).unwrap();
        let tampered = encoded.replace("85000", "999999");
        assert_ne!(encoded, tampered);
        assert_eq!(
            decode_and_validate_save(&tampered),
            Err(SaveValidationError::ChecksumMismatch)
        );
    }

    #[test]
    fn rejects_unsupported_version() {
        let data = sample_save_data();
        let envelope = SaveFileEnvelope {
            version: SAVE_FORMAT_VERSION + 1,
            checksum: compute_save_checksum(&data).unwrap(),
            saved_at_unix: 100,
            data,
        };
        let raw = serde_json::to_string_pretty(&envelope).unwrap();
        assert_eq!(
            decode_and_validate_save(&raw),
            Err(SaveValidationError::UnsupportedVersion {
                found: SAVE_FORMAT_VERSION + 1,
                expected: SAVE_FORMAT_VERSION,
            })
        );
    }

    #[test]
    fn rejects_nan_and_negative_stats() {
        let mut nan_data = sample_save_data();
        nan_data.player_hp = f32::NAN;
        assert_eq!(
            validate_and_normalize_save_data(nan_data),
            Err(SaveValidationError::NonFiniteOrNegativeStat("player_hp"))
        );

        let mut neg_data = sample_save_data();
        neg_data.player_shield = -10.0;
        let encoded = encode_save(&neg_data, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::NonFiniteOrNegativeStat(
                "player_shield"
            ))
        );
    }

    #[test]
    fn rejects_unknown_item_and_reactor_ids() {
        let mut bad_item = sample_save_data();
        bad_item.inventory[0].id = "las_999_fake".to_string();
        bad_item.equipped_lasers = vec!["las_999_fake".to_string()];
        let encoded = encode_save(&bad_item, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::UnknownItemId(
                "las_999_fake".to_string()
            ))
        );

        let mut bad_reactor = sample_save_data();
        bad_reactor
            .purchased_reactors
            .push("reactor_illegal".to_string());
        let encoded = encode_save(&bad_reactor, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::UnknownReactorId(
                "reactor_illegal".to_string()
            ))
        );
    }

    #[test]
    fn rejects_unowned_active_hull_and_unowned_equipped_item() {
        let mut unowned_hull = sample_save_data();
        unowned_hull.active_hull = ShipHullId::AegisTitan;
        let encoded = encode_save(&unowned_hull, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::ActiveHullNotOwned)
        );

        let mut missing_eq = sample_save_data();
        missing_eq.equipped_lasers.push("las_4".to_string());
        let encoded = encode_save(&missing_eq, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::EquippedItemNotInInventory(
                "las_4".to_string()
            ))
        );

        let mut locked_emitter = sample_save_data();
        locked_emitter.active_weapon_emitter = WeaponEmitterId::Railgun;
        let encoded = encode_save(&locked_emitter, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::ActiveWeaponEmitterNotUnlocked)
        );

        let mut locked_modulator = sample_save_data();
        locked_modulator.active_shield_modulator = ShieldModulatorId::Reactive;
        let encoded = encode_save(&locked_modulator, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::ActiveShieldModulatorNotUnlocked)
        );
    }

    #[test]
    fn rejects_out_of_range_upgrade_tiers() {
        let mut bad_item_tier = sample_save_data();
        bad_item_tier.inventory[0].tier = MAX_UPGRADE_TIER + 1;
        let encoded = encode_save(&bad_item_tier, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::InvalidUpgradeTier {
                item_or_system: "las_1".to_string(),
                tier: MAX_UPGRADE_TIER + 1,
            })
        );

        let mut bad_sys_tier = sample_save_data();
        bad_sys_tier.system_upgrades.tractor_beam = MAX_SHIP_UPGRADE_TIER + 1;
        let encoded = encode_save(&bad_sys_tier, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::InvalidUpgradeTier {
                item_or_system: "tractor_beam".to_string(),
                tier: MAX_SHIP_UPGRADE_TIER + 1,
            })
        );
    }

    #[test]
    fn normalizes_out_of_bounds_position_and_overflow_loadout() {
        let catalog = item_catalog();
        let all_lasers: Vec<InventoryItem> = catalog
            .iter()
            .filter(|i| i.id.starts_with("las_"))
            .cloned()
            .map(InventoryItem::from)
            .collect();
        let laser_ids: Vec<String> = all_lasers.iter().map(|i| i.id.clone()).collect();

        let data = SaveData {
            sector: SectorId::FrontierBay,
            player_pos: Position::new(99_999.0, 99_999.0),
            player_hp: 999_999.0,
            player_shield: 999_999.0,
            xp: 0,
            credits: 0,
            scrap: 0,
            aliens_defeated: 0,
            active_hull: ShipHullId::DartMk1,
            owned_hulls: vec![ShipHullId::DartMk1],
            inventory: all_lasers,
            equipped_lasers: laser_ids,
            equipped_generators: vec![],
            purchased_reactors: vec![],
            active_weapon_emitter: WeaponEmitterId::Pulse,
            unlocked_weapon_emitters: vec![WeaponEmitterId::Pulse],
            active_shield_modulator: ShieldModulatorId::Deflector,
            unlocked_shield_modulators: vec![ShieldModulatorId::Deflector],
            auto_rocket_cpu_unlocked: false,
            auto_rocket_cpu_enabled: false,
            system_upgrades: ShipSystemUpgrades::default(),
            ammo_plasma: 500,
            ammo_cryo: 0,
            ammo_acid: 0,
            ammo_arc: 0,
            ammo_sab: 0,
            ammo_rockets: 10,
            fleet_units: vec![],
            highest_defense_wave: 0,
            defense_gate_clears: 0,
            ore: 0,
            sector_outposts: vec![],
            raid_states: vec![],
            transit_squads: vec![],
            reserve_pool: EmpireReservePool::default(),
            shipyards_globally_paused: false,
            default_stance: FleetStance::default(),
            selected_ammo: LaserAmmoType::default(),
            offscreen_raids: vec![],
            liberated_sectors: vec![],
        };

        let encoded = encode_save(&data, 123).unwrap();
        let decoded = decode_and_validate_save(&encoded).unwrap();
        let bounds = sector_definition(SectorId::FrontierBay).world_bounds;
        assert!(bounds.contains(decoded.player_pos));
        assert!(decoded.equipped_lasers.len() <= ship_hull_def(ShipHullId::DartMk1).laser_slots);
        assert!(decoded.player_hp <= ship_hull_def(ShipHullId::DartMk1).base_hp);
        assert_ne!(decoded.player_pos, PLAYER_SPAWN_POSITION);
    }

    #[test]
    fn rejects_old_v4_save_version_cleanly() {
        let data = sample_save_data();
        let envelope = SaveFileEnvelope {
            version: 4,
            checksum: compute_save_checksum(&data).unwrap(),
            saved_at_unix: 1_733_600_000,
            data,
        };
        let raw = serde_json::to_string_pretty(&envelope).unwrap();
        assert_eq!(
            decode_and_validate_save(&raw),
            Err(SaveValidationError::UnsupportedVersion {
                found: 4,
                expected: SAVE_FORMAT_VERSION,
            })
        );
    }

    #[test]
    fn validates_and_normalizes_liberated_sectors_and_strips_liberated_raids() {
        let mut bad = sample_save_data();
        bad.liberated_sectors = vec![SectorId::FrontierBay];
        assert_eq!(
            decode_and_validate_save(&encode_save(&bad, 400).unwrap()),
            Err(SaveValidationError::InvalidLiberatedSector(
                SectorId::FrontierBay
            ))
        );

        let mut dup = sample_save_data();
        dup.liberated_sectors = vec![
            SectorId::CrimsonRift,
            SectorId::AmberBelt,
            SectorId::CrimsonRift,
        ];
        let decoded = decode_and_validate_save(&encode_save(&dup, 400).unwrap()).unwrap();
        assert_eq!(
            decoded.liberated_sectors,
            vec![SectorId::AmberBelt, SectorId::CrimsonRift]
        );
        assert!(decoded.raid_states.is_empty());
        assert!(decoded.offscreen_raids.is_empty());
    }

    #[test]
    fn mastery_preserves_boosted_turret_shield_and_clamps_without_mastery() {
        let turret_kind = crate::defense::TurretKind::FlakBattery;
        let base_sh = crate::defense::turret_stats(turret_kind).shield;
        let boosted_sh = base_sh * 1.15;

        let mut with_mastery = sample_save_data();
        with_mastery.defense_gate_clears = 1;
        with_mastery.sector_outposts[0]
            .structures
            .push(crate::industry::SavedSectorStructure {
                structure_id: 99,
                kind: crate::industry::StructureKind::Turret(turret_kind),
                position: Position::new(2_220.0, 2_860.0),
                hp: 4_500.0,
                shield: boosted_sh,
                tier: 1,
                parent_hub_id: 0,
                forge_recipe: crate::industry::ForgeRecipe::default(),
                shipyard_recipe: crate::industry::ShipyardRecipe::default(),
                paused: false,
                output_mode: crate::industry::ShipyardOutputMode::default(),
                cycle_progress: 0.0,
                ore_remainder: 0.0,
            });

        let decoded_mastery =
            decode_and_validate_save(&encode_save(&with_mastery, 300).unwrap()).unwrap();
        let saved_turret = decoded_mastery.sector_outposts[0]
            .structures
            .iter()
            .find(|s| s.structure_id == 99)
            .unwrap();
        assert!((saved_turret.shield - boosted_sh).abs() < 1e-3);

        let mut without_mastery = with_mastery;
        without_mastery.defense_gate_clears = 0;
        let decoded_locked =
            decode_and_validate_save(&encode_save(&without_mastery, 300).unwrap()).unwrap();
        let locked_turret = decoded_locked.sector_outposts[0]
            .structures
            .iter()
            .find(|s| s.structure_id == 99)
            .unwrap();
        assert!((locked_turret.shield - base_sh).abs() < 1e-3);
    }

    #[test]
    fn normalizes_auto_rocket_enabled_false_when_locked() {
        let mut data = sample_save_data();
        data.auto_rocket_cpu_unlocked = false;
        data.auto_rocket_cpu_enabled = true;

        let encoded = encode_save(&data, 260).unwrap();
        let decoded = decode_and_validate_save(&encoded).expect("valid v3 save must decode");
        assert!(!decoded.auto_rocket_cpu_unlocked);
        assert!(!decoded.auto_rocket_cpu_enabled);
    }

    #[test]
    fn normalizes_missing_default_emitter_and_modulator_into_unlocked_sets() {
        let mut data = sample_save_data();
        data.unlocked_weapon_emitters = vec![WeaponEmitterId::Mortar, WeaponEmitterId::Mortar];
        data.active_weapon_emitter = WeaponEmitterId::Mortar;
        data.unlocked_shield_modulators =
            vec![ShieldModulatorId::Bulwark, ShieldModulatorId::Bulwark];
        data.active_shield_modulator = ShieldModulatorId::Bulwark;

        let encoded = encode_save(&data, 250).unwrap();
        let decoded = decode_and_validate_save(&encoded).expect("valid v2 save must decode");
        assert!(
            decoded
                .unlocked_weapon_emitters
                .contains(&WeaponEmitterId::Pulse)
        );
        assert_eq!(
            decoded.unlocked_weapon_emitters,
            vec![WeaponEmitterId::Pulse, WeaponEmitterId::Mortar]
        );
        assert!(
            decoded
                .unlocked_shield_modulators
                .contains(&ShieldModulatorId::Deflector)
        );
        assert_eq!(
            decoded.unlocked_shield_modulators,
            vec![ShieldModulatorId::Deflector, ShieldModulatorId::Bulwark]
        );
    }

    #[test]
    fn hardened_validator_rejects_duplicate_sectors_bad_transit_duplicate_items_and_slot_mismatch()
    {
        // 1. Duplicate SectorId in sector_outposts
        let mut dup_sec = sample_save_data();
        let clone_sec = dup_sec.sector_outposts[0].clone();
        dup_sec.sector_outposts.push(clone_sec);
        let encoded = encode_save(&dup_sec, 200).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::DuplicateSectorOutpost(
                SectorId::AmberBelt
            ))
        );

        // 2. TransitSquad targeting DefenseGate
        let mut bad_transit = sample_save_data();
        bad_transit.transit_squads[0].to_sector = SectorId::DefenseGate;
        let encoded = encode_save(&bad_transit, 200).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::InvalidTransitDestination(
                SectorId::DefenseGate
            ))
        );

        // 3. Duplicate equipment item ID in inventory
        let mut dup_item = sample_save_data();
        let dup = dup_item.inventory[0].clone();
        dup_item.inventory.push(dup);
        let encoded = encode_save(&dup_item, 200).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::DuplicateItemId("las_1".to_string()))
        );

        // 4. Slot-type mismatch: shield generator placed in equipped_lasers
        let mut bad_slot = sample_save_data();
        bad_slot.equipped_lasers = vec!["shd_1".to_string()];
        let encoded = encode_save(&bad_slot, 200).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::InvalidEquipmentSlot {
                item_id: "shd_1".to_string(),
                expected_slot: "laser",
            })
        );
    }

    #[test]
    fn hardened_validator_clamps_combined_sector_fleet_structures_reserve_ammo_and_hp() {
        let mut data = sample_save_data();
        data.player_hp = 0.0;
        data.ammo_plasma = u32::MAX;
        data.ammo_rockets = u32::MAX;
        data.reserve_pool = EmpireReservePool {
            vanguards: u32::MAX,
            aegis_drones: u32::MAX,
            frigates: u32::MAX,
        };

        // >200 combined garrison + sweep units in AmberBelt
        data.sector_outposts[0].garrison_units = vec![
            SavedGarrisonUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: 3_200.0,
                shield: 2_400.0,
                hub_id: 1,
            };
            150
        ];
        data.sector_outposts[0].sweep_units = vec![
            SavedFleetUnit {
                kind: FleetUnitKind::VanguardInterceptor,
                hp: 3_200.0,
                shield: 2_400.0,
            };
            120
        ];

        // >128 structures in AmberBelt
        data.sector_outposts[0].structures = (1..=160u64)
            .map(|id| crate::industry::SavedSectorStructure {
                structure_id: id,
                kind: crate::industry::StructureKind::MiningHub,
                position: Position::new(1_000.0, 1_000.0),
                hp: 10_000.0,
                shield: 5_000.0,
                tier: 1,
                parent_hub_id: 0,
                forge_recipe: crate::industry::ForgeRecipe::default(),
                shipyard_recipe: crate::industry::ShipyardRecipe::default(),
                paused: false,
                output_mode: crate::industry::ShipyardOutputMode::default(),
                cycle_progress: 0.0,
                ore_remainder: 0.0,
            })
            .collect();

        let encoded = encode_save(&data, 200).unwrap();
        let decoded = decode_and_validate_save(&encoded).expect("clamped save must succeed");

        assert!(decoded.player_hp >= 1.0);
        let caps = calculate_effective_ammo_capacities(&decoded.system_upgrades);
        assert_eq!(decoded.ammo_plasma, caps.plasma);
        assert_eq!(decoded.ammo_rockets, caps.rockets);
        assert_eq!(decoded.reserve_pool.vanguards, MAX_RESERVE_UNITS_PER_CLASS);
        assert_eq!(
            decoded.reserve_pool.aegis_drones,
            MAX_RESERVE_UNITS_PER_CLASS
        );
        assert_eq!(decoded.reserve_pool.frigates, MAX_RESERVE_UNITS_PER_CLASS);
        assert_eq!(
            decoded.sector_outposts[0].garrison_units.len()
                + decoded.sector_outposts[0].sweep_units.len(),
            MAX_SECTOR_FLEET_UNITS
        );
        assert_eq!(decoded.sector_outposts[0].garrison_units.len(), 150);
        assert_eq!(decoded.sector_outposts[0].sweep_units.len(), 50);
        assert_eq!(
            decoded.sector_outposts[0].structures.len(),
            MAX_STRUCTURES_PER_SECTOR
        );
    }

    #[test]
    fn imported_defense_gate_save_normalizes_to_frontier_bay_safe_zone_and_preserves_ore_remainder()
    {
        let mut data = sample_save_data();
        data.sector = SectorId::DefenseGate;
        data.player_pos = Position::new(1_600.0, 1_200.0);
        data.sector_outposts[0].structures[0].ore_remainder = 0.75;

        let encoded = encode_save(&data, 500).unwrap();
        let decoded = decode_and_validate_save(&encoded).expect("DefenseGate save must normalize");
        assert_eq!(decoded.sector, SectorId::FrontierBay);
        assert_eq!(decoded.player_pos, BASE_SAFE_ZONE.center());
        assert!((decoded.sector_outposts[0].structures[0].ore_remainder - 0.75).abs() < 1e-5);
    }
}
