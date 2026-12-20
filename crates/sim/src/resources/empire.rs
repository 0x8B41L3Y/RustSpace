use std::collections::HashMap;

use bevy::prelude::*;
use domain::empire::{EconomyTelemetry, OutpostSnapshot, SectorSweepSnapshot};
use domain::fleet::{EmpireReservePool, SavedGarrisonUnit, SectorSweepOrder, TransitSquad};
use domain::industry::{SavedSectorState, SavedSectorStructure};
use domain::save::SavedFleetUnit;
use domain::sector::SectorId;

use crate::components::FleetStance;

/// Global Personal Fleet stance and monotonically increasing fleet unit ID allocator.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct FleetCommandState {
    #[reflect(ignore)]
    pub default_stance: FleetStance,
    pub next_unit_id: u64,
}

impl FleetCommandState {
    pub fn allocate_unit_id(&mut self) -> u64 {
        self.next_unit_id += 1;
        self.next_unit_id
    }
}

/// Persistent per-sector outpost structures, stationed garrison units, sweep ops, and last simulated timestamp.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PersistentSectorData {
    pub structures: Vec<SavedSectorStructure>,
    pub last_sim_elapsed_secs: f64,
    pub out_of_combat_secs: f32,
    pub garrison_units: Vec<SavedGarrisonUnit>,
    pub sweep_order: SectorSweepOrder,
    pub sweep_units: Vec<SavedFleetUnit>,
    pub reinforce_cooldown_secs: f32,
    pub low_reserve_alert_cooldown: f32,
}

/// Persistent registry of player-built structures across all open sectors (`FrontierBay`, `AmberBelt`, `CrimsonRift`).
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct SectorRegistry {
    #[reflect(ignore)]
    pub sectors: HashMap<SectorId, PersistentSectorData>,
    pub next_structure_id: u64,
}

impl SectorRegistry {
    /// Allocates a new monotonically increasing structure ID (`>= 1`).
    pub fn allocate_structure_id(&mut self) -> u64 {
        self.next_structure_id = self.next_structure_id.saturating_add(1).max(1);
        self.next_structure_id
    }

    /// Removes a structure by ID from `sector`'s persistent registry entry.
    pub fn remove_structure(&mut self, sector: SectorId, structure_id: u64) {
        if let Some(entry) = self.sectors.get_mut(&sector) {
            entry.structures.retain(|s| s.structure_id != structure_id);
        }
    }

    /// Converts all non-empty sectors into a deterministically ordered `Vec<SavedSectorState>`.
    #[must_use]
    pub fn to_saved_sector_states(&self) -> Vec<SavedSectorState> {
        let mut states: Vec<SavedSectorState> = self
            .sectors
            .iter()
            .filter(|(_, data)| {
                !data.structures.is_empty()
                    || !data.garrison_units.is_empty()
                    || !data.sweep_units.is_empty()
                    || data.sweep_order.enabled
            })
            .map(|(&sector, data)| {
                let mut structures = data.structures.clone();
                structures.sort_by_key(|s| s.structure_id);
                SavedSectorState {
                    sector,
                    structures,
                    last_sim_elapsed_secs: data.last_sim_elapsed_secs,
                    garrison_units: data.garrison_units.clone(),
                    sweep_order: data.sweep_order,
                    sweep_units: data.sweep_units.clone(),
                }
            })
            .collect();
        states.sort_by_key(|s| s.sector.number());
        states
    }

    /// Replaces the registry contents from a validated list of [`SavedSectorState`]s,
    /// advances `next_structure_id` past the highest restored structure ID, and returns
    /// the highest restored `last_sim_elapsed_secs` for [`SimClockTimers`].
    pub fn load_from_saved_states(&mut self, states: Vec<SavedSectorState>) -> f64 {
        self.sectors.clear();
        let mut max_id = 0u64;
        let mut max_elapsed = 0.0_f64;
        for state in states {
            for st in &state.structures {
                max_id = max_id.max(st.structure_id);
            }
            max_elapsed = max_elapsed.max(state.last_sim_elapsed_secs);
            self.sectors.insert(
                state.sector,
                PersistentSectorData {
                    structures: state.structures,
                    last_sim_elapsed_secs: state.last_sim_elapsed_secs,
                    out_of_combat_secs: 0.0,
                    garrison_units: state.garrison_units,
                    sweep_order: state.sweep_order,
                    sweep_units: state.sweep_units,
                    reinforce_cooldown_secs: 0.0,
                    low_reserve_alert_cooldown: 0.0,
                },
            );
        }
        self.next_structure_id = max_id;
        max_elapsed
    }
}

/// Active cross-sector and intra-sector troop transit squads with monotonic ID allocation.
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct FleetTransitRegistry {
    #[reflect(ignore)]
    pub squads: Vec<TransitSquad>,
    pub next_transit_id: u64,
}

/// Off-map docked empire ship reserves and global shipyard pause toggle.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct EmpireReserveState {
    #[reflect(ignore)]
    pub pool: EmpireReservePool,
    pub shipyards_globally_paused: bool,
}

impl FleetTransitRegistry {
    pub fn allocate_transit_id(&mut self) -> u64 {
        self.next_transit_id = self.next_transit_id.saturating_add(1).max(1);
        self.next_transit_id
    }

    pub fn load_from_saved(&mut self, squads: Vec<TransitSquad>) {
        let max_id = squads.iter().map(|s| s.id).max().unwrap_or(0);
        self.squads = squads;
        self.next_transit_id = max_id;
    }
}

/// Cached empire-wide strategic overview of all outposts, sector sweep operations, and economy rates.
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct EmpireOverviewCache {
    #[reflect(ignore)]
    pub outposts: Vec<OutpostSnapshot>,
    #[reflect(ignore)]
    pub economy: EconomyTelemetry,
    #[reflect(ignore)]
    pub sweep_snapshots: Vec<SectorSweepSnapshot>,
    /// Monotonically incremented only when snapshot contents are actually refreshed.
    pub revision: u64,
}
