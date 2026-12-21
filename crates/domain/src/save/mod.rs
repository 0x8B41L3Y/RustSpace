//! Pure save file format, deterministic FNV-1a checksum, and strict corruption/schema validator.
//!
//! Zero `bevy` dependencies. Safe to call on untrusted or user-imported JSON files.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::fleet::{EmpireReservePool, FleetStance, FleetUnitKind, TransitSquad};
use crate::industry::{SavedOffscreenRaid, SavedSectorRaidState, SavedSectorState};
use crate::models::{InventoryItem, LaserAmmoType, Position, ShieldModulatorId, WeaponEmitterId};
use crate::progression::{ShipHullId, ShipSystemUpgrades};
use crate::quests::QuestStateData;
use crate::sector::SectorId;

mod validate;

pub use validate::validate_and_normalize_save_data;

/// Current save file schema version.
pub const SAVE_FORMAT_VERSION: u32 = 8;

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
    #[serde(default)]
    pub quest_state: QuestStateData,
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

#[derive(Deserialize)]
struct SaveVersionHeader {
    version: u32,
}

/// Parses, checksum-verifies, validates, and normalizes a raw save JSON string.
pub fn decode_and_validate_save(raw_json: &str) -> Result<SaveData, SaveValidationError> {
    if raw_json.len() > MAX_SAVE_JSON_BYTES {
        return Err(SaveValidationError::MalformedJson(format!(
            "save file exceeds {} byte limit",
            MAX_SAVE_JSON_BYTES
        )));
    }
    if raw_json.trim().is_empty() {
        return Err(SaveValidationError::MalformedJson(
            "empty save file".to_string(),
        ));
    }

    let envelope: SaveFileEnvelope = match serde_json::from_str(raw_json) {
        Ok(env) => env,
        Err(err) => {
            if let Ok(header) = serde_json::from_str::<SaveVersionHeader>(raw_json)
                && header.version != SAVE_FORMAT_VERSION
            {
                return Err(SaveValidationError::UnsupportedVersion {
                    found: header.version,
                    expected: SAVE_FORMAT_VERSION,
                });
            }
            return Err(SaveValidationError::MalformedJson(err.to_string()));
        }
    };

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BASE_SAFE_ZONE, MAX_UPGRADE_TIER, PLAYER_SPAWN_POSITION, item_catalog};
    use crate::fleet::{MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit};
    use crate::progression::{
        MAX_SHIP_UPGRADE_TIER, calculate_effective_ammo_capacities, ship_hull_def,
    };
    use crate::sector::sector_definition;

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
            sector_outposts: vec![
                SavedSectorState {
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
                },
                SavedSectorState {
                    sector: SectorId::CrimsonRift,
                    structures: vec![crate::industry::SavedSectorStructure {
                        structure_id: 9,
                        kind: crate::industry::StructureKind::MiningHub,
                        position: Position::new(3_220.0, 3_120.0),
                        hp: 14_000.0,
                        shield: 8_000.0,
                        tier: 1,
                        parent_hub_id: 0,
                        forge_recipe: crate::industry::ForgeRecipe::default(),
                        shipyard_recipe: crate::industry::ShipyardRecipe::default(),
                        paused: false,
                        output_mode: crate::industry::ShipyardOutputMode::default(),
                        cycle_progress: 0.0,
                        ore_remainder: 0.0,
                    }],
                    last_sim_elapsed_secs: 42.5,
                    garrison_units: vec![],
                    sweep_order: crate::fleet::SectorSweepOrder::default(),
                    sweep_units: vec![],
                },
            ],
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
            quest_state: QuestStateData::default(),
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
            quest_state: QuestStateData::default(),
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
    fn quest_state_and_seen_hints_round_trip_and_normalize() {
        use crate::quests::{ContextualHintId, QuestEntryState, QuestId};

        let mut data = sample_save_data();
        data.quest_state.pinned_quest = Some(QuestId::OutfittingAndGrid);
        data.quest_state.complete_quest(QuestId::FlightCheck);
        data.quest_state.entries[QuestId::ElementalAmmo.index()] = QuestEntryState {
            sub_steps_mask: 0b1111,
            completed: false,
            claimed: false,
        };
        data.quest_state.entries[QuestId::EmpShockwave.index()] = QuestEntryState {
            sub_steps_mask: 0,
            completed: false,
            claimed: true,
        };
        data.quest_state.seen_hints = vec![
            ContextualHintId::Shop,
            ContextualHintId::Hangar,
            ContextualHintId::Shop,
        ];

        let encoded = encode_save(&data, 500).expect("encode");
        let decoded = decode_and_validate_save(&encoded).expect("decode");
        assert_eq!(
            decoded.quest_state.pinned_quest,
            Some(QuestId::OutfittingAndGrid)
        );
        assert!(decoded.quest_state.entry(QuestId::FlightCheck).completed);
        assert_eq!(
            decoded.quest_state.entry(QuestId::ElementalAmmo),
            &QuestEntryState {
                sub_steps_mask: 0b1,
                completed: true,
                claimed: false,
            }
        );
        assert_eq!(
            decoded.quest_state.entry(QuestId::EmpShockwave),
            &QuestEntryState {
                sub_steps_mask: 0,
                completed: false,
                claimed: false,
            }
        );
        assert_eq!(
            decoded.quest_state.seen_hints,
            vec![ContextualHintId::Shop, ContextualHintId::Hangar]
        );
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

    #[test]
    fn offscreen_raid_validation_clamps_bounds_sanitizes_non_finite_and_drops_missing_hubs() {
        use crate::industry::{MAX_OFFSCREEN_RAID_POWER, MAX_OFFSCREEN_RAIDERS};

        // 1. Absurd remaining_raiders & raider_power are clamped; raid targeting missing hub is dropped
        let mut data = sample_save_data();
        data.offscreen_raids = vec![
            SavedOffscreenRaid {
                sector: SectorId::AmberBelt,
                target_hub_id: 1, // Exists in sample_save_data()
                raider_power: 999_999.0,
                initial_raider_power: 500_000.0,
                remaining_raiders: 1_000_000,
                low_hp_alerted: false,
            },
            SavedOffscreenRaid {
                sector: SectorId::CrimsonRift,
                target_hub_id: 9_999, // Does NOT exist in CrimsonRift sector_outposts
                raider_power: 150.0,
                initial_raider_power: 150.0,
                remaining_raiders: 5,
                low_hp_alerted: false,
            },
        ];

        let encoded = encode_save(&data, 600).unwrap();
        let decoded = decode_and_validate_save(&encoded).expect("clamped save must decode");
        assert_eq!(
            decoded.offscreen_raids.len(),
            1,
            "Raid targeting missing hub must be dropped"
        );
        assert_eq!(decoded.offscreen_raids[0].sector, SectorId::AmberBelt);
        assert_eq!(
            decoded.offscreen_raids[0].remaining_raiders,
            MAX_OFFSCREEN_RAIDERS
        );
        assert_eq!(
            decoded.offscreen_raids[0].raider_power,
            MAX_OFFSCREEN_RAID_POWER
        );
        assert_eq!(
            decoded.offscreen_raids[0].initial_raider_power,
            MAX_OFFSCREEN_RAID_POWER
        );

        // 2. Non-finite raider_power is sanitized safely (dropped); non-finite initial_raider_power falls back cleanly
        let mut nan_raid = sample_save_data();
        nan_raid.offscreen_raids = vec![
            SavedOffscreenRaid {
                sector: SectorId::AmberBelt,
                target_hub_id: 1,
                raider_power: f32::NAN,
                initial_raider_power: f32::INFINITY,
                remaining_raiders: 50,
                low_hp_alerted: false,
            },
            SavedOffscreenRaid {
                sector: SectorId::CrimsonRift,
                target_hub_id: 9,
                raider_power: 250.0,
                initial_raider_power: f32::NAN,
                remaining_raiders: 0,
                low_hp_alerted: false,
            },
        ];
        let normalized = validate_and_normalize_save_data(nan_raid)
            .expect("non-finite raid power must sanitize safely");
        assert_eq!(normalized.offscreen_raids.len(), 1);
        assert_eq!(normalized.offscreen_raids[0].sector, SectorId::CrimsonRift);
        assert_eq!(normalized.offscreen_raids[0].raider_power, 250.0);
        assert_eq!(normalized.offscreen_raids[0].initial_raider_power, 250.0);
        assert_eq!(normalized.offscreen_raids[0].remaining_raiders, 1);

        // 3. Overflow fleet_units on a smaller hull are docked into reserve_pool instead of deleted
        let mut overflow = sample_save_data();
        overflow.active_hull = ShipHullId::DartMk1; // command cap = 4
        overflow.reserve_pool = EmpireReservePool::default();
        overflow.fleet_units = vec![
            SavedFleetUnit {
                kind: FleetUnitKind::SiegeFrigate, // cost 3 -> kept (used 3/4)
                hp: 8_500.0,
                shield: 6_500.0,
            },
            SavedFleetUnit {
                kind: FleetUnitKind::AegisSupportDrone, // cost 2 -> overflows cap 4 -> docked
                hp: 3_800.0,
                shield: 5_000.0,
            },
            SavedFleetUnit {
                kind: FleetUnitKind::VanguardInterceptor, // cost 1 -> kept (used 4/4)
                hp: 3_200.0,
                shield: 2_400.0,
            },
            SavedFleetUnit {
                kind: FleetUnitKind::VanguardInterceptor, // cost 1 -> overflows cap 4 -> docked
                hp: 3_200.0,
                shield: 2_400.0,
            },
        ];
        let decoded_overflow =
            decode_and_validate_save(&encode_save(&overflow, 601).unwrap()).unwrap();
        assert_eq!(decoded_overflow.fleet_units.len(), 2);
        assert_eq!(
            decoded_overflow.fleet_units[0].kind,
            FleetUnitKind::SiegeFrigate
        );
        assert_eq!(
            decoded_overflow.fleet_units[1].kind,
            FleetUnitKind::VanguardInterceptor
        );
        assert_eq!(decoded_overflow.reserve_pool.vanguards, 1);
        assert_eq!(decoded_overflow.reserve_pool.aegis_drones, 1);
        assert_eq!(decoded_overflow.reserve_pool.frigates, 0);
    }

    #[test]
    fn rejects_non_finite_or_negative_f64_last_sim_elapsed_secs() {
        let mut neg = sample_save_data();
        neg.sector_outposts[0].last_sim_elapsed_secs = -1.0;
        assert_eq!(
            validate_and_normalize_save_data(neg),
            Err(SaveValidationError::NonFiniteOrNegativeStat(
                "sector_outposts.last_sim_elapsed_secs"
            ))
        );

        let mut nan = sample_save_data();
        nan.sector_outposts[0].last_sim_elapsed_secs = f64::NAN;
        assert_eq!(
            validate_and_normalize_save_data(nan),
            Err(SaveValidationError::NonFiniteOrNegativeStat(
                "sector_outposts.last_sim_elapsed_secs"
            ))
        );

        // High-precision f64 timestamps (including > 524_288s and repeating 1/60s sums) must
        // round-trip through encode_save -> decode_and_validate_save with exact checksum match
        let stepped_60hz = (0..6).fold(0.0_f64, |acc, _| acc + 0.016_666_667_f64);
        let high_clock = 524_288.0_f64 + (7.0_f64 / 60.0_f64);
        let mut tricky = sample_save_data();
        tricky.sector_outposts[0].last_sim_elapsed_secs = stepped_60hz;
        tricky.sector_outposts[1].last_sim_elapsed_secs = high_clock;
        let encoded = encode_save(&tricky, 602).expect("encode f64 save");
        let decoded = decode_and_validate_save(&encoded).expect("f64 checksum must round-trip");
        assert_eq!(
            decoded.sector_outposts[0].last_sim_elapsed_secs,
            stepped_60hz
        );
        assert_eq!(decoded.sector_outposts[1].last_sim_elapsed_secs, high_clock);
    }

    #[test]
    fn crafted_inventory_item_stats_are_overwritten_from_authoritative_catalog_and_tier() {
        use crate::economy::calculate_item_stats_for_tier;

        let mut crafted = sample_save_data();
        crafted.inventory[0].tier = 3;
        crafted.inventory[0].stats.damage = Some(1.0e35);
        crafted.inventory[0].stats.power_draw = 0.0;
        crafted.inventory[1].tier = 2;
        crafted.inventory[1].stats.shield = Some(9.9e34);

        let encoded = encode_save(&crafted, 603).expect("encode crafted save");
        let decoded = decode_and_validate_save(&encoded).expect("decode crafted save");

        let catalog = item_catalog();
        let expected_las =
            calculate_item_stats_for_tier(catalog.iter().find(|c| c.id == "las_1").unwrap(), 3);
        let expected_shd =
            calculate_item_stats_for_tier(catalog.iter().find(|c| c.id == "shd_1").unwrap(), 2);
        assert_eq!(decoded.inventory[0].stats, expected_las);
        assert_eq!(decoded.inventory[1].stats, expected_shd);
    }

    #[test]
    fn rejects_oversized_payload_and_wrong_version_incompatible_schema() {
        let oversized = "a".repeat(MAX_SAVE_JSON_BYTES + 1);
        assert!(matches!(
            decode_and_validate_save(&oversized),
            Err(SaveValidationError::MalformedJson(msg)) if msg.contains("byte limit")
        ));

        let oversized_ws = " ".repeat(MAX_SAVE_JSON_BYTES + 1);
        assert!(matches!(
            decode_and_validate_save(&oversized_ws),
            Err(SaveValidationError::MalformedJson(msg)) if msg.contains("byte limit")
        ));

        let incompatible_old =
            r#"{"version": 1, "checksum": 0, "saved_at_unix": 0, "data": {"legacy_only": true}}"#;
        assert_eq!(
            decode_and_validate_save(incompatible_old),
            Err(SaveValidationError::UnsupportedVersion {
                found: 1,
                expected: SAVE_FORMAT_VERSION,
            })
        );
    }

    #[test]
    fn rejects_non_finite_numeric_fields_across_all_save_sections() {
        let non_finite_f32 = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];

        for bad in non_finite_f32 {
            let mut d = sample_save_data();
            d.player_pos.x = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat("player_pos.x"))
            );

            let mut d = sample_save_data();
            d.player_pos.y = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat("player_pos.y"))
            );

            let mut d = sample_save_data();
            d.fleet_units[0].hp = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "fleet_units.hp"
                ))
            );

            let mut d = sample_save_data();
            d.sector_outposts[0].structures[0].cycle_progress = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "sector_outposts.cycle_progress"
                ))
            );

            let mut d = sample_save_data();
            d.sector_outposts[0].structures[0].ore_remainder = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "sector_outposts.ore_remainder"
                ))
            );

            let mut d = sample_save_data();
            d.sector_outposts[0].structures[0].position.x = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "sector_outposts.position.x"
                ))
            );

            let mut d = sample_save_data();
            d.sector_outposts[0].garrison_units[0].shield = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "sector_outposts.garrison_units.shield"
                ))
            );

            let mut d = sample_save_data();
            d.sector_outposts[0].sweep_order.reinforce_threshold_ratio = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "sector_outposts.sweep_order.reinforce_threshold_ratio"
                ))
            );

            let mut d = sample_save_data();
            d.raid_states[0].threat = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "raid_states.threat"
                ))
            );

            let mut d = sample_save_data();
            d.transit_squads[0].remaining_secs = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "transit_squads.remaining_secs"
                ))
            );

            let mut d = sample_save_data();
            d.transit_squads[0].total_secs = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "transit_squads.total_secs"
                ))
            );

            let mut d = sample_save_data();
            d.inventory[0].stats.power_draw = bad;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "item.stats.power_draw"
                ))
            );
        }

        for bad_f64 in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut d = sample_save_data();
            d.sector_outposts[0].last_sim_elapsed_secs = bad_f64;
            assert_eq!(
                validate_and_normalize_save_data(d),
                Err(SaveValidationError::NonFiniteOrNegativeStat(
                    "sector_outposts.last_sim_elapsed_secs"
                ))
            );
        }
    }

    #[test]
    fn normalizes_out_of_range_progress_threat_transit_tier_and_sweep_targets() {
        let mut d = sample_save_data();
        d.sector_outposts[0].structures[0].tier = 0;
        d.sector_outposts[0].structures[0].cycle_progress = 9.5;
        d.sector_outposts[0].structures[0].ore_remainder = 4.2;
        d.sector_outposts[0].sweep_order.enabled = true;
        d.sector_outposts[0].sweep_order.target_vanguards = 9_999;
        d.sector_outposts[0].sweep_order.target_aegis = 9_999;
        d.sector_outposts[0].sweep_order.target_frigates = 9_999;
        d.sector_outposts[0].sweep_order.reinforce_threshold_ratio = 5.0;
        d.raid_states[0].threat = 250.0;
        d.transit_squads[0].remaining_secs = 999.0;
        d.transit_squads[0].total_secs = 8.0;

        let encoded = encode_save(&d, 604).expect("encode out-of-range save");
        let decoded = decode_and_validate_save(&encoded).expect("out-of-range save normalizes");
        let st = &decoded.sector_outposts[0].structures[0];
        assert_eq!(st.tier, 1);
        assert!(st.cycle_progress < 1.0 && st.cycle_progress >= 0.0);
        assert!(st.ore_remainder < 1.0 && st.ore_remainder >= 0.0);
        assert_eq!(
            decoded.sector_outposts[0].sweep_order.target_vanguards,
            MAX_SECTOR_FLEET_UNITS as u32
        );
        assert_eq!(
            decoded.sector_outposts[0].sweep_order.target_aegis,
            MAX_SECTOR_FLEET_UNITS as u32
        );
        assert_eq!(
            decoded.sector_outposts[0].sweep_order.target_frigates,
            MAX_SECTOR_FLEET_UNITS as u32
        );
        assert_eq!(
            decoded.sector_outposts[0]
                .sweep_order
                .reinforce_threshold_ratio,
            1.0
        );
        assert_eq!(decoded.raid_states[0].threat, 100.0);
        assert_eq!(decoded.transit_squads[0].remaining_secs, 8.0);
    }
}
