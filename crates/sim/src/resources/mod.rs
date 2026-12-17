//! Reflected ECS resources for the headless Spacegame simulation.

mod conquest;
mod empire;
mod player;
mod quests;
mod world;

pub use conquest::{
    ActiveOffscreenRaid, ActiveStrongholdBoss, ConquestState, DefensePhase, DefenseWaveState,
    SectorRaidEntry, SectorRaidState,
};
pub use empire::{
    EmpireOverviewCache, EmpireReserveState, FleetCommandState, FleetTransitRegistry,
    PersistentSectorData, SectorRegistry,
};
pub use player::{AmmoStock, PlayerInput, PlayerLoadout, PlayerProgression, SimPaused};
pub use quests::{PendingQuestToasts, QuestState};
pub use world::{
    ActiveSector, NextAlienId, NextSquadId, PendingAlienRespawns, PendingBonusBoxRespawns,
    SimClockTimers, SimRng, SimTickCounter, SpatialIndex, WorldConfig,
};
