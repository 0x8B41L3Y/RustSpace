use std::collections::HashMap;

use bevy::prelude::*;
use domain::industry::{
    MAX_OFFSCREEN_RAID_POWER, MAX_OFFSCREEN_RAIDERS, SavedOffscreenRaid, SavedSectorRaidState,
};
use domain::models::AlienType;
use domain::sector::SectorId;
use domain::stronghold::{
    flagship_conquest_damage_mult, sector_can_experience_raids, sector_is_conquerable,
    sector_mining_bonus_mult,
};

/// High-level phase of the Galaxy Gate Tower Defense arena.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum DefensePhase {
    #[default]
    Inactive,
    Prep {
        remaining_secs: f32,
    },
    Combat,
    Victory,
    Defeated,
}

/// Runtime state of the Galaxy Gate Tower Defense wave director & persistent high-score counter.
#[derive(Resource, Debug, Default, Clone, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct DefenseWaveState {
    pub active: bool,
    pub wave_number: u32,
    #[reflect(ignore)]
    pub phase: DefensePhase,
    #[reflect(ignore)]
    pub enemies_remaining_to_spawn: Vec<AlienType>,
    pub spawn_timer: f32,
    pub spawn_interval_secs: f32,
    pub highest_wave_cleared: u32,
    pub defense_gate_clears: u32,
    pub endless_mode: bool,
    pub victory_claimed_this_run: bool,
}

impl DefenseWaveState {
    /// Returns `true` when Galaxy Gate Mastery (+15% turret DMG/Shield & +15% fleet DMG) is permanently unlocked.
    #[must_use]
    pub const fn has_mastery(&self) -> bool {
        domain::defense::has_defense_gate_mastery(self.defense_gate_clears)
    }

    /// Clears transient Defense Gate run flags when leaving or resetting the arena while
    /// preserving persistent progression (`highest_wave_cleared` and `defense_gate_clears`).
    pub fn reset_run_state(&mut self) {
        self.active = false;
        self.wave_number = 0;
        self.phase = DefensePhase::Inactive;
        self.enemies_remaining_to_spawn.clear();
        self.spawn_timer = 0.0;
        self.endless_mode = false;
        self.victory_claimed_this_run = false;
    }
}

/// Per-sector threat meter and raid counter for contested open sectors (`AmberBelt`, `CrimsonRift`).
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SectorRaidEntry {
    pub threat: f32,
    pub raid_count: u32,
}

/// Active off-screen alien raid currently skirmishing against a persisted outpost.
#[derive(Debug, Clone, PartialEq)]
pub struct ActiveOffscreenRaid {
    pub sector: SectorId,
    pub target_hub_id: u64,
    pub raider_power: f32,
    pub initial_raider_power: f32,
    pub remaining_raiders: usize,
    pub alert_cooldown: f32,
    pub low_hp_alerted: bool,
}

/// Runtime & persistent threat-driven base-raid tracker across contested sectors.
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct SectorRaidState {
    #[reflect(ignore)]
    pub sectors: HashMap<SectorId, SectorRaidEntry>,
    #[reflect(ignore)]
    pub active_raid_sector: Option<SectorId>,
    #[reflect(ignore)]
    pub offscreen_raids: Vec<ActiveOffscreenRaid>,
}

impl SectorRaidState {
    #[must_use]
    pub fn threat_for(&self, sector: SectorId) -> f32 {
        self.sectors.get(&sector).map_or(0.0, |e| e.threat)
    }

    #[must_use]
    pub fn to_saved_raid_states(&self) -> Vec<SavedSectorRaidState> {
        let mut out: Vec<SavedSectorRaidState> = self
            .sectors
            .iter()
            .filter(|(_, e)| e.threat > 0.0 || e.raid_count > 0)
            .map(|(&sector, e)| SavedSectorRaidState {
                sector,
                threat: e.threat.clamp(0.0, 100.0),
                raid_count: e.raid_count,
            })
            .collect();
        out.sort_by_key(|r| r.sector.number());
        out
    }

    #[must_use]
    pub fn to_saved_offscreen_raids(&self) -> Vec<SavedOffscreenRaid> {
        let mut out: Vec<SavedOffscreenRaid> = self
            .offscreen_raids
            .iter()
            .filter(|r| r.raider_power.is_finite() && r.raider_power > 0.0 && r.target_hub_id > 0)
            .map(|r| {
                let power = r.raider_power.min(MAX_OFFSCREEN_RAID_POWER);
                let init_power = if r.initial_raider_power.is_finite() {
                    r.initial_raider_power
                        .clamp(power, MAX_OFFSCREEN_RAID_POWER)
                } else {
                    power
                };
                SavedOffscreenRaid {
                    sector: r.sector,
                    target_hub_id: r.target_hub_id,
                    raider_power: power,
                    initial_raider_power: init_power,
                    remaining_raiders: r.remaining_raiders.clamp(1, MAX_OFFSCREEN_RAIDERS),
                    low_hp_alerted: r.low_hp_alerted,
                }
            })
            .collect();
        out.sort_by_key(|r| r.sector.number());
        out
    }

    pub fn load_from_saved_states(
        &mut self,
        states: Vec<SavedSectorRaidState>,
        offscreen_raids: Vec<SavedOffscreenRaid>,
    ) {
        self.sectors.clear();
        self.active_raid_sector = None;
        self.offscreen_raids = offscreen_raids
            .into_iter()
            .filter(|r| r.raider_power.is_finite() && r.raider_power > 0.0 && r.target_hub_id > 0)
            .map(|r| {
                let power = r.raider_power.min(MAX_OFFSCREEN_RAID_POWER);
                let init_power = if r.initial_raider_power.is_finite() {
                    r.initial_raider_power
                        .clamp(power, MAX_OFFSCREEN_RAID_POWER)
                } else {
                    power
                };
                ActiveOffscreenRaid {
                    sector: r.sector,
                    target_hub_id: r.target_hub_id,
                    raider_power: power,
                    initial_raider_power: init_power,
                    remaining_raiders: r.remaining_raiders.clamp(1, MAX_OFFSCREEN_RAIDERS),
                    alert_cooldown: 10.0,
                    low_hp_alerted: r.low_hp_alerted,
                }
            })
            .collect();
        for st in states {
            self.sectors.insert(
                st.sector,
                SectorRaidEntry {
                    threat: st.threat.clamp(0.0, 100.0),
                    raid_count: st.raid_count,
                },
            );
        }
    }
}

/// Identifies a live Sector Boss spawned by a contested sector's destroyed Stronghold Core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveStrongholdBoss {
    pub sector: SectorId,
    pub boss_id: u64,
    pub is_replay: bool,
}

/// Empire-wide Alien Stronghold & Territorial Conquest state.
#[derive(Resource, Debug, Default, Clone, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct ConquestState {
    #[reflect(ignore)]
    pub liberated_sectors: Vec<SectorId>,
    #[reflect(ignore)]
    pub replay_siege_sector: Option<SectorId>,
    #[reflect(ignore)]
    pub active_stronghold_boss: Option<ActiveStrongholdBoss>,
}

impl ConquestState {
    pub fn is_liberated(&self, sector: SectorId) -> bool {
        self.liberated_sectors.contains(&sector)
    }

    pub fn liberated_count(&self) -> usize {
        self.liberated_sectors.len()
    }

    pub fn is_replay_active(&self, sector: SectorId) -> bool {
        self.replay_siege_sector == Some(sector)
    }

    pub fn should_spawn_stronghold(&self, sector: SectorId) -> bool {
        sector_is_conquerable(sector)
            && (!self.is_liberated(sector) || self.is_replay_active(sector))
    }

    /// Marks `sector` as permanently liberated. Returns `true` if this is the first liberation.
    pub fn mark_liberated(&mut self, sector: SectorId) -> bool {
        if self.replay_siege_sector == Some(sector) {
            self.replay_siege_sector = None;
        }
        if sector_is_conquerable(sector) && !self.is_liberated(sector) {
            self.liberated_sectors.push(sector);
            true
        } else {
            false
        }
    }

    pub fn has_conqueror_overclock(&self) -> bool {
        self.is_liberated(SectorId::CrimsonRift)
    }

    pub fn mining_bonus_mult(&self, sector: SectorId) -> f32 {
        sector_mining_bonus_mult(sector, &self.liberated_sectors)
    }

    pub fn flagship_damage_mult(&self) -> f32 {
        flagship_conquest_damage_mult(&self.liberated_sectors)
    }

    pub fn can_experience_raids(&self, sector: SectorId) -> bool {
        sector_can_experience_raids(sector, &self.liberated_sectors)
    }

    /// Clears transient siege boss / replay state scoped strictly to `departed_sector`,
    /// never wiping a Replay Siege armed for a different sector.
    pub fn clear_transient_siege_for_sector(&mut self, departed_sector: SectorId) {
        if self
            .active_stronghold_boss
            .is_some_and(|b| b.sector == departed_sector)
        {
            self.active_stronghold_boss = None;
        }
        if self.replay_siege_sector == Some(departed_sector) {
            self.replay_siege_sector = None;
        }
    }
}
