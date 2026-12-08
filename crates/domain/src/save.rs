//! Pure save file format, deterministic FNV-1a checksum, and strict corruption/schema validator.
//!
//! Zero `bevy` dependencies. Safe to call on untrusted or user-imported JSON files.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::config::{MAX_UPGRADE_TIER, item_catalog, reactor_core_catalog};
use crate::equipment::{calculate_equipment_bonuses, trim_loadout_for_hull};
use crate::fleet::{
    EmpireReservePool, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit, TransitSquad,
    calculate_transit_duration, fleet_unit_stats, hull_command_capacity,
};
use crate::industry::{
    MAX_MINING_HUB_TIER, SavedSectorRaidState, SavedSectorState, StructureKind,
    mining_hub_tier_stats, sector_is_contested_for_raids, sector_supports_outposts,
    structure_stats,
};
use crate::models::{InventoryItem, Position};
use crate::movement::clamp_to_world_bounds;
use crate::progression::{
    MAX_SHIP_UPGRADE_TIER, ShipHullId, ShipSystemUpgrades, calculate_hull_and_perk_stats,
    ship_hull_def,
};
use crate::sector::{SectorId, sector_definition};

/// Current save file schema version.
pub const SAVE_FORMAT_VERSION: u32 = 1;

/// Maximum accepted raw JSON size (1 MiB) to guard against oversized/corrupt inputs.
pub const MAX_SAVE_JSON_BYTES: usize = 1024 * 1024;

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
}

/// Strict validation error returned when decoding or verifying a save file fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SaveValidationError {
    MalformedJson(String),
    UnsupportedVersion { found: u32, expected: u32 },
    ChecksumMismatch,
    NonFiniteOrNegativeStat(&'static str),
    UnknownItemId(String),
    UnknownReactorId(String),
    InvalidUpgradeTier { item_or_system: String, tier: u8 },
    ActiveHullNotOwned,
    EquippedItemNotInInventory(String),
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
            Self::UnknownReactorId(id) => write!(f, "Unknown reactor core ID: {id}"),
            Self::InvalidUpgradeTier {
                item_or_system,
                tier,
            } => write!(f, "Invalid upgrade tier {tier} for {item_or_system}"),
            Self::ActiveHullNotOwned => write!(f, "Active ship hull is not in owned hulls list"),
            Self::EquippedItemNotInInventory(id) => {
                write!(f, "Equipped item '{id}' is missing from inventory")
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
        check_non_negative_finite(squad.remaining_secs, "transit_squads.remaining_secs")?;
        check_non_negative_finite(squad.total_secs, "transit_squads.total_secs")?;
        for unit in &squad.units {
            check_non_negative_finite(unit.hp, "transit_squads.units.hp")?;
            check_non_negative_finite(unit.shield, "transit_squads.units.shield")?;
        }
    }

    // 2. Validate catalog item IDs, item tiers, and item stats
    let catalog = item_catalog();
    for item in &data.inventory {
        if !catalog.iter().any(|c| c.id == item.id) {
            return Err(SaveValidationError::UnknownItemId(item.id.clone()));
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
        if let Some(regen_red) = item.stats.regen_delay_reduction_ms {
            check_non_negative_finite(regen_red, "item.stats.regen_delay_reduction_ms")?;
        }
        if let Some(thorns) = item.stats.thorns_ratio {
            check_non_negative_finite(thorns, "item.stats.thorns_ratio")?;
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

    // 5. Validate hull ownership
    if !data.owned_hulls.contains(&data.active_hull) {
        return Err(SaveValidationError::ActiveHullNotOwned);
    }

    // 6. Validate every equipped laser/generator exists in inventory
    for id in data
        .equipped_lasers
        .iter()
        .chain(data.equipped_generators.iter())
    {
        if !data.inventory.iter().any(|item| item.id == *id) {
            return Err(SaveValidationError::EquippedItemNotInInventory(id.clone()));
        }
    }

    // 7. Normalize: clamp player_pos to sector bounds, deduplicate reactors/hulls, trim loadout
    let sector_def = sector_definition(data.sector);
    data.player_pos = clamp_to_world_bounds(data.player_pos, sector_def.world_bounds);

    let mut unique_hulls = Vec::with_capacity(data.owned_hulls.len());
    for hull in data.owned_hulls {
        if !unique_hulls.contains(&hull) {
            unique_hulls.push(hull);
        }
    }
    data.owned_hulls = unique_hulls;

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
    data.player_hp = data.player_hp.min(hull_stats.max_hp);
    data.player_shield = data
        .player_shield
        .min(hull_stats.base_shield + eq_stats.total_shield_bonus);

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

    // 9. Normalize persistent sector outposts: keep only open sectors, deduplicate IDs, clamp coords/HP/shield
    let mut seen_structure_ids: Vec<u64> = Vec::new();
    let mut normalized_outposts: Vec<SavedSectorState> =
        Vec::with_capacity(data.sector_outposts.len());
    for mut sector_state in data.sector_outposts {
        if !sector_supports_outposts(sector_state.sector) {
            continue;
        }
        let sec_bounds = sector_definition(sector_state.sector).world_bounds;
        let mut valid_structures = Vec::with_capacity(sector_state.structures.len());
        for mut st in sector_state.structures {
            if st.structure_id == 0 || st.hp <= 0.0 || seen_structure_ids.contains(&st.structure_id)
            {
                continue;
            }
            st.tier = st.tier.clamp(1, MAX_MINING_HUB_TIER);
            let (max_hp, max_shield) = match st.kind {
                StructureKind::MiningHub => {
                    let tier_stats = mining_hub_tier_stats(st.tier);
                    (tier_stats.max_hp, tier_stats.max_shield)
                }
                StructureKind::Turret(_) | StructureKind::Factory(_) => {
                    let stats = structure_stats(st.kind);
                    (stats.hp, stats.shield)
                }
            };
            st.position = clamp_to_world_bounds(st.position, sec_bounds);
            st.hp = st.hp.min(max_hp);
            st.shield = st.shield.min(max_shield);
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
        let mut valid_sweep: Vec<SavedFleetUnit> =
            Vec::with_capacity(sector_state.sweep_units.len().min(MAX_SECTOR_FLEET_UNITS));
        for mut unit in sector_state.sweep_units {
            if unit.hp <= 0.0 || valid_sweep.len() >= MAX_SECTOR_FLEET_UNITS {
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

    // 10. Normalize contested-sector raid threat states
    let mut normalized_raids: Vec<SavedSectorRaidState> =
        Vec::with_capacity(data.raid_states.len());
    for mut raid in data.raid_states {
        if !sector_is_contested_for_raids(raid.sector) {
            continue;
        }
        if normalized_raids.iter().any(|r| r.sector == raid.sector) {
            continue;
        }
        raid.threat = raid.threat.clamp(0.0, 100.0);
        normalized_raids.push(raid);
    }
    data.raid_states = normalized_raids;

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
        missing_eq.equipped_lasers.push("las_9".to_string());
        let encoded = encode_save(&missing_eq, 100).unwrap();
        assert_eq!(
            decode_and_validate_save(&encoded),
            Err(SaveValidationError::EquippedItemNotInInventory(
                "las_9".to_string()
            ))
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
            system_upgrades: ShipSystemUpgrades::default(),
            ammo_plasma: 500,
            ammo_cryo: 0,
            ammo_acid: 0,
            ammo_arc: 0,
            ammo_sab: 0,
            ammo_rockets: 10,
            fleet_units: vec![],
            highest_defense_wave: 0,
            ore: 0,
            sector_outposts: vec![],
            raid_states: vec![],
            transit_squads: vec![],
            reserve_pool: EmpireReservePool::default(),
            shipyards_globally_paused: false,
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
    fn golden_v1_save_remains_loadable() {
        // Frozen v1 SaveFileEnvelope JSON fixture — DO NOT regenerate unless bumping
        // SAVE_FORMAT_VERSION with a verified migration path in `decode_and_validate_save`.
        const FROZEN_V1_SAVE_JSON: &str = r#"{
  "version": 1,
  "checksum": 3946468669727667133,
  "saved_at_unix": 1733600000,
  "data": {
    "sector": "AmberBelt",
    "player_pos": {
      "x": 1500.0,
      "y": 2200.0
    },
    "player_hp": 18500.0,
    "player_shield": 9200.0,
    "xp": 12340,
    "credits": 85000,
    "scrap": 140,
    "aliens_defeated": 42,
    "active_hull": "Bastion",
    "owned_hulls": [
      "DartMk1",
      "Bastion"
    ],
    "inventory": [
      {
        "id": "las_1",
        "name": "Pulse Laser Mk-I",
        "item_type": "Laser",
        "tier": 1,
        "price": 10000,
        "description": "Entry-level rapid pulse cannon",
        "stats": {
          "damage": 100.0,
          "shield": null,
          "speed_bonus": null,
          "power_draw": 6.0,
          "weapon_archetype": "Pulse",
          "shield_archetype": null,
          "regen_delay_reduction_ms": null,
          "thorns_ratio": null
        },
        "equipped": true
      }
    ],
    "equipped_lasers": [
      "las_1"
    ],
    "equipped_generators": [],
    "purchased_reactors": [
      "reactor_1"
    ],
    "system_upgrades": {
      "munitions_bay": 2,
      "missile_silo": 1,
      "tractor_beam": 3,
      "nanite_repair": 1,
      "hull_plating": 2
    },
    "ammo_plasma": 1800,
    "ammo_cryo": 120,
    "ammo_acid": 60,
    "ammo_arc": 25,
    "ammo_sab": 900,
    "ammo_rockets": 45
  }
}"#;

        let decoded = decode_and_validate_save(FROZEN_V1_SAVE_JSON)
            .expect("frozen v1 golden save must remain loadable");
        assert_eq!(decoded.sector, SectorId::AmberBelt);
        assert_eq!(decoded.active_hull, ShipHullId::Bastion);
        assert_eq!(decoded.credits, 85_000);
        assert_eq!(decoded.scrap, 140);
        assert_eq!(decoded.equipped_lasers, vec!["las_1".to_string()]);
        assert_eq!(decoded.purchased_reactors, vec!["reactor_1".to_string()]);
        assert_eq!(decoded.system_upgrades.munitions_bay, 2);
        assert_eq!(decoded.ammo_rockets, 45);
    }
}
