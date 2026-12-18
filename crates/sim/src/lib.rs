//! Headless Bevy 0.20.1 ECS simulation crate.
//!
//! Contains all gameplay Components, Resources, Messages, and Systems.
//! Must remain 100% runnable headless inside `cargo test -p sim` without windowing or GPU rendering.

pub mod components;
pub mod messages;
pub mod resources;
pub mod systems;

use bevy::prelude::*;
use domain::Vec2d;

pub use components::{
    AbilityCooldowns, AimState, Alien, AlienDefenseTurret, AlienWander, AlliedShieldTether,
    AmbientShip, AmbientShipKind, AsteroidNode, BaseSafeZone, Boss, BossShieldPylon,
    BossSweepingBeam, CarrierSpawner, CombatDamageTimer, Combatant, DashState, DefenseTurret,
    FireCooldown, FleetOrder, FleetStance, FleetUnit, Health, HomingRocket, JuggernautBarrage,
    JumpGate, LaserProjectile, LastHitTime, LootPickup, MineLayerCooldown, MiningBot,
    MiningBotState, MiningHub, MiteOwner, OutpostFactory, Player, Position2D, ProximityMine,
    RaiderTarget, SectorScoped, Shield, ShieldTether, SniperTelegraph, SquadMember, StatusEffects,
    StrongholdCore, StrongholdGarrisonMember, StrongholdShieldPylon, SwarmerLunge, WarpCore,
};
pub use messages::{
    AlienDestroyedMessage, AlienHitMessage, AssignFleetToGarrisonMessage,
    AssignUnitsToSweepMessage, BossDefeatedMessage, BossLockdownBrokenMessage,
    BossPhaseChangedMessage, BossPylonDestroyedMessage, CancelSectorSweepMessage,
    ChainLightningMessage, ClaimAllQuestsMessage, ClaimQuestMessage, ContinueDefenseEndlessMessage,
    CycleWeaponEmitterMessage, DefenseCoreDestroyedMessage, DefenseGateVictoryMessage,
    DefenseWaveClearedMessage, DefenseWaveStartedMessage, DeployFromReserveMessage,
    DevCommandMessage, DismissFleetUnitMessage, DispatchCrossSectorTransitMessage, EmpBurstMessage,
    EmpireAlertMessage, ExtractDefenseGateMessage, FactoryCycleCompletedMessage, FleetOrderCommand,
    FleetOrderIssuedMessage, FleetUnitDestroyedMessage, IssueFleetOrderMessage,
    IssueStanceOrderMessage, LaunchReplaySiegeMessage, LaunchSectorSweepMessage,
    LoadSaveDataMessage, LootCollectedMessage, MarkHintSeenMessage, MineDetonatedMessage,
    MortarExplodedMessage, OffscreenOreDepositedMessage, OreDepositedMessage,
    OutpostRaidStartedMessage, OutpostStructureDestroyedMessage, OutpostStructurePlacedMessage,
    PinQuestMessage, PlaceOutpostStructureMessage, PlaceTurretMessage, PlayerDashMessage,
    PlayerDestroyedMessage, PlayerHitMessage, PlayerShotMessage, PurchaseAmmoPackMessage,
    PurchaseAutoRocketCpuMessage, PurchaseItemMessage, PurchaseReactorMessage,
    PurchaseShieldModulatorMessage, PurchaseShipHullMessage, PurchaseSystemUpgradeMessage,
    PurchaseWeaponEmitterMessage, RailgunFiredMessage, RecallGarrisonToWingMessage,
    RecallToReserveMessage, RecruitFleetUnitMessage, RepairOutpostAllMessage,
    RepairStructureMessage, ResetHintsMessage, ResetProgressMessage, RocketExplodedMessage,
    SectorChangedMessage, SectorLiberatedMessage, SelectShieldModulatorMessage,
    SelectShipHullMessage, SelectWeaponEmitterMessage, SellOutpostStructureMessage,
    SellTurretMessage, SetFactoryPausedMessage, SetFactoryRecipeMessage, SetFleetStanceMessage,
    SetGlobalShipyardPauseMessage, SetShipyardOutputModeMessage, ShieldDrainMessage,
    ShipHullChangedMessage, StartDefenseWaveEarlyMessage, StrongholdBarrierBrokenMessage,
    StrongholdCoreDestroyedMessage, StrongholdPylonDestroyedMessage, TelegraphCueKind,
    TelegraphCueMessage, ThornsArcMessage, ToggleAutoRocketCpuMessage, ToggleEquipMessage,
    ToggleSectorAutoReinforceMessage, TransitSquadArrivedMessage, UiMilestoneMessage,
    UpgradeItemMessage, UpgradeMiningHubMessage,
};
pub use resources::{
    ActiveOffscreenRaid, ActiveSector, ActiveStrongholdBoss, AmmoStock, ConquestState,
    DefensePhase, DefenseWaveState, EmpireOverviewCache, EmpireReserveState, FleetCommandState,
    FleetTransitRegistry, NextAlienId, NextSquadId, PendingAlienRespawns, PendingBonusBoxRespawns,
    PendingQuestToasts, PersistentSectorData, PlayerInput, PlayerLoadout, PlayerProgression,
    QuestState, SectorRaidEntry, SectorRaidState, SectorRegistry, SimClockTimers, SimPaused,
    SimRng, SimTickCounter, SpatialIndex, WorldConfig,
};
pub use systems::{
    SaveSnapshotInput, SimSet, SimUpdateSet, collect_offscreen_raids_for_save,
    collect_sector_outposts_for_save, extract_save_data, extract_save_data_from_world,
};

/// Fixed simulation timestep rate (60 Hz).
pub const SIM_FIXED_HZ: f64 = 60.0;

/// Top-level simulation plugin registered by both headless tests and the `app` shell.
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(SIM_FIXED_HZ))
            .init_resource::<SimPaused>()
            .init_resource::<ActiveSector>()
            .init_resource::<PlayerInput>()
            .init_resource::<PlayerLoadout>()
            .init_resource::<PlayerProgression>()
            .init_resource::<AmmoStock>()
            .init_resource::<WorldConfig>()
            .init_resource::<SimRng>()
            .init_resource::<NextAlienId>()
            .init_resource::<NextSquadId>()
            .init_resource::<PendingAlienRespawns>()
            .init_resource::<PendingBonusBoxRespawns>()
            .init_resource::<SimTickCounter>()
            .init_resource::<SpatialIndex>()
            .init_resource::<FleetCommandState>()
            .init_resource::<FleetTransitRegistry>()
            .init_resource::<EmpireReserveState>()
            .init_resource::<DefenseWaveState>()
            .init_resource::<SectorRegistry>()
            .init_resource::<SectorRaidState>()
            .init_resource::<EmpireOverviewCache>()
            .init_resource::<SimClockTimers>()
            .init_resource::<ConquestState>()
            .init_resource::<QuestState>()
            .init_resource::<PendingQuestToasts>()
            // Register reflected types for Bevy Remote Protocol (BRP) inspection
            .register_type::<Player>()
            .register_type::<Combatant>()
            .register_type::<CombatDamageTimer>()
            .register_type::<Alien>()
            .register_type::<BaseSafeZone>()
            .register_type::<JumpGate>()
            .register_type::<LootPickup>()
            .register_type::<ShieldTether>()
            .register_type::<CarrierSpawner>()
            .register_type::<MiteOwner>()
            .register_type::<MineLayerCooldown>()
            .register_type::<ProximityMine>()
            .register_type::<AmbientShipKind>()
            .register_type::<AmbientShip>()
            .register_type::<SectorScoped>()
            .register_type::<FleetUnit>()
            .register_type::<AlliedShieldTether>()
            .register_type::<FleetCommandState>()
            .register_type::<FleetTransitRegistry>()
            .register_type::<EmpireReserveState>()
            .register_type::<WarpCore>()
            .register_type::<DefenseTurret>()
            .register_type::<AlienDefenseTurret>()
            .register_type::<StrongholdCore>()
            .register_type::<StrongholdShieldPylon>()
            .register_type::<StrongholdGarrisonMember>()
            .register_type::<ConquestState>()
            .register_type::<QuestState>()
            .register_type::<PendingQuestToasts>()
            .register_type::<DefenseWaveState>()
            .register_type::<AsteroidNode>()
            .register_type::<MiningHub>()
            .register_type::<MiningBot>()
            .register_type::<OutpostFactory>()
            .register_type::<RaiderTarget>()
            .register_type::<SectorRegistry>()
            .register_type::<SectorRaidState>()
            .register_type::<EmpireOverviewCache>()
            .register_type::<SimClockTimers>()
            .register_type::<Position2D>()
            .register_type::<AimState>()
            .register_type::<Health>()
            .register_type::<Shield>()
            .register_type::<LastHitTime>()
            .register_type::<DashState>()
            .register_type::<AbilityCooldowns>()
            .register_type::<FireCooldown>()
            .register_type::<LaserProjectile>()
            .register_type::<HomingRocket>()
            .register_type::<StatusEffects>()
            .register_type::<SniperTelegraph>()
            .register_type::<SwarmerLunge>()
            .register_type::<JuggernautBarrage>()
            .register_type::<SquadMember>()
            .register_type::<Boss>()
            .register_type::<BossSweepingBeam>()
            .register_type::<BossShieldPylon>()
            .register_type::<AlienWander>()
            .register_type::<SimPaused>()
            .register_type::<ActiveSector>()
            .register_type::<PlayerInput>()
            .register_type::<PlayerLoadout>()
            .register_type::<PlayerProgression>()
            .register_type::<AmmoStock>()
            .register_type::<WorldConfig>()
            .register_type::<SimRng>()
            .register_type::<NextAlienId>()
            .register_type::<NextSquadId>()
            .register_type::<PendingAlienRespawns>()
            .register_type::<PendingBonusBoxRespawns>()
            .register_type::<SimTickCounter>()
            // Buffered Bevy 0.20.1 messages
            .add_message::<PlayerShotMessage>()
            .add_message::<AlienHitMessage>()
            .add_message::<AlienDestroyedMessage>()
            .add_message::<PlayerHitMessage>()
            .add_message::<PlayerDestroyedMessage>()
            .add_message::<PlayerDashMessage>()
            .add_message::<RocketExplodedMessage>()
            .add_message::<EmpBurstMessage>()
            .add_message::<RailgunFiredMessage>()
            .add_message::<MortarExplodedMessage>()
            .add_message::<ChainLightningMessage>()
            .add_message::<ShieldDrainMessage>()
            .add_message::<ThornsArcMessage>()
            .add_message::<PurchaseItemMessage>()
            .add_message::<PurchaseReactorMessage>()
            .add_message::<PurchaseAmmoPackMessage>()
            .add_message::<PurchaseWeaponEmitterMessage>()
            .add_message::<SelectWeaponEmitterMessage>()
            .add_message::<CycleWeaponEmitterMessage>()
            .add_message::<PurchaseShieldModulatorMessage>()
            .add_message::<SelectShieldModulatorMessage>()
            .add_message::<ToggleEquipMessage>()
            .add_message::<UpgradeItemMessage>()
            .add_message::<DevCommandMessage>()
            .add_message::<SectorChangedMessage>()
            .add_message::<LootCollectedMessage>()
            .add_message::<MineDetonatedMessage>()
            .add_message::<PurchaseShipHullMessage>()
            .add_message::<SelectShipHullMessage>()
            .add_message::<PurchaseSystemUpgradeMessage>()
            .add_message::<PurchaseAutoRocketCpuMessage>()
            .add_message::<ToggleAutoRocketCpuMessage>()
            .add_message::<ShipHullChangedMessage>()
            .add_message::<LoadSaveDataMessage>()
            .add_message::<ResetProgressMessage>()
            .add_message::<RecruitFleetUnitMessage>()
            .add_message::<DismissFleetUnitMessage>()
            .add_message::<SetFleetStanceMessage>()
            .add_message::<FleetUnitDestroyedMessage>()
            .add_message::<IssueFleetOrderMessage>()
            .add_message::<IssueStanceOrderMessage>()
            .add_message::<FleetOrderIssuedMessage>()
            .add_message::<PlaceTurretMessage>()
            .add_message::<SellTurretMessage>()
            .add_message::<StartDefenseWaveEarlyMessage>()
            .add_message::<DefenseWaveStartedMessage>()
            .add_message::<DefenseWaveClearedMessage>()
            .add_message::<DefenseCoreDestroyedMessage>()
            .add_message::<DefenseGateVictoryMessage>()
            .add_message::<ExtractDefenseGateMessage>()
            .add_message::<ContinueDefenseEndlessMessage>()
            .add_message::<PlaceOutpostStructureMessage>()
            .add_message::<SellOutpostStructureMessage>()
            .add_message::<OutpostStructurePlacedMessage>()
            .add_message::<OutpostStructureDestroyedMessage>()
            .add_message::<UpgradeMiningHubMessage>()
            .add_message::<OreDepositedMessage>()
            .add_message::<OffscreenOreDepositedMessage>()
            .add_message::<SetFactoryRecipeMessage>()
            .add_message::<FactoryCycleCompletedMessage>()
            .add_message::<OutpostRaidStartedMessage>()
            .add_message::<AssignFleetToGarrisonMessage>()
            .add_message::<RecallGarrisonToWingMessage>()
            .add_message::<DispatchCrossSectorTransitMessage>()
            .add_message::<TransitSquadArrivedMessage>()
            .add_message::<EmpireAlertMessage>()
            .add_message::<SetFactoryPausedMessage>()
            .add_message::<SetShipyardOutputModeMessage>()
            .add_message::<SetGlobalShipyardPauseMessage>()
            .add_message::<DeployFromReserveMessage>()
            .add_message::<RecallToReserveMessage>()
            .add_message::<LaunchSectorSweepMessage>()
            .add_message::<AssignUnitsToSweepMessage>()
            .add_message::<ToggleSectorAutoReinforceMessage>()
            .add_message::<CancelSectorSweepMessage>()
            .add_message::<RepairStructureMessage>()
            .add_message::<RepairOutpostAllMessage>()
            .add_message::<TelegraphCueMessage>()
            .add_message::<BossPhaseChangedMessage>()
            .add_message::<BossPylonDestroyedMessage>()
            .add_message::<BossLockdownBrokenMessage>()
            .add_message::<BossDefeatedMessage>()
            .add_message::<LaunchReplaySiegeMessage>()
            .add_message::<StrongholdPylonDestroyedMessage>()
            .add_message::<StrongholdBarrierBrokenMessage>()
            .add_message::<StrongholdCoreDestroyedMessage>()
            .add_message::<SectorLiberatedMessage>()
            .add_message::<UiMilestoneMessage>()
            .add_message::<ClaimQuestMessage>()
            .add_message::<ClaimAllQuestsMessage>()
            .add_message::<PinQuestMessage>()
            .add_message::<MarkHintSeenMessage>()
            .add_message::<ResetHintsMessage>()
            // Explicit deterministic system set chain in FixedUpdate
            .configure_sets(
                FixedUpdate,
                (
                    SimSet::Input,
                    SimSet::Movement,
                    SimSet::Aiming,
                    SimSet::Weapons,
                    SimSet::Projectiles,
                    SimSet::Ai,
                    SimSet::Combat,
                    SimSet::Repair,
                    SimSet::Cleanup,
                )
                    .chain(),
            )
            .add_systems(Startup, systems::spawn_initial_world)
            .add_systems(
                Update,
                (
                    systems::process_economy_and_loadout_system,
                    systems::process_fleet_commands_system,
                    systems::process_sector_sweep_commands_system,
                    systems::process_defense_commands_system,
                    systems::process_outpost_commands_system,
                    systems::process_conquest_commands_system,
                    systems::process_quest_commands_system,
                    systems::save_load_system,
                )
                    .chain()
                    .in_set(SimUpdateSet),
            )
            .add_systems(
                FixedUpdate,
                (
                    (
                        systems::increment_sim_tick,
                        systems::tick_sector_registry_clock_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Input),
                    (
                        systems::player_movement_and_dash_system,
                        systems::jump_gate_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Movement),
                    systems::player_aiming_system
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Aiming),
                    (
                        systems::rebuild_spatial_index_system,
                        systems::player_weapons_and_abilities_system,
                        systems::defense_turret_system,
                        systems::alien_defense_turret_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Weapons),
                    (
                        systems::step_projectiles_system,
                        systems::step_homing_rockets_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Projectiles),
                    (
                        systems::tick_status_effects_system,
                        systems::alien_ai_system,
                        systems::aegis_weaver_support_system,
                        systems::hive_carrier_spawn_system,
                        systems::sapper_mine_system,
                        systems::boss_ai_and_phase_system,
                        systems::stronghold_director_system,
                        systems::fleet_ai_system,
                        systems::fleet_transit_system,
                        systems::sector_sweep_reinforce_system,
                        systems::mining_hub_and_bots_system,
                        systems::outpost_factory_production_system,
                        systems::background_sector_production_system,
                        systems::sector_base_raid_system,
                        systems::refresh_empire_overview_system,
                        systems::defense_wave_director_system,
                        systems::ambient_ships_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Ai),
                    (
                        systems::alien_destruction_system,
                        systems::boss_and_pylon_destruction_system,
                        systems::stronghold_destruction_and_liberation_system,
                        systems::fleet_destruction_system,
                        systems::defense_turret_destruction_system,
                        systems::outpost_destruction_system,
                        systems::mining_bot_destruction_system,
                        systems::player_death_and_respawn_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Combat),
                    (
                        systems::player_auto_repair_system,
                        systems::entity_shield_and_fleet_repair_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Repair),
                    (
                        systems::alien_respawn_system,
                        systems::step_loot_and_tractor_system,
                        systems::sync_position_to_transform_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Cleanup),
                ),
            );
    }
}

/// Converts a pure [`domain::Vec2d`] into a Bevy [`Vec2`].
#[must_use]
pub const fn to_bevy_vec2(v: Vec2d) -> Vec2 {
    Vec2::new(v.x, v.y)
}

/// Converts a Bevy [`Vec2`] into a pure [`domain::Vec2d`].
#[must_use]
pub const fn from_bevy_vec2(v: Vec2) -> Vec2d {
    Vec2d::new(v.x, v.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
    use bevy::input::InputPlugin;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn headless_test_app(shuffle_seed: u64) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin, StatesPlugin))
            .add_plugins(SimPlugin)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
                1.0 / SIM_FIXED_HZ,
            )));

        app.edit_schedule(FixedUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
            schedule.set_build_settings(ScheduleBuildSettings {
                ambiguity_detection: LogLevel::Error,
                shuffle_seed: Some(shuffle_seed),
                ..default()
            });
        });

        app
    }

    #[test]
    fn headless_app_steps_fixed_ticks_with_randomized_schedule() {
        let mut app = headless_test_app(0x5EED_0020);
        assert_eq!(to_bevy_vec2(Vec2d::ZERO), Vec2::ZERO);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);

        // Prime Startup, then advance 10 fixed 60 Hz ticks
        for _ in 0..11 {
            app.update();
        }

        let counter = app.world().resource::<SimTickCounter>();
        assert!(counter.ticks >= 9);
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }
}
