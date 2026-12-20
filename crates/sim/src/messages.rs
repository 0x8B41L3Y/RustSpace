//! Buffered Bevy 0.20.1 messages (`#[derive(Message)]`) for cross-system communication.

use bevy::prelude::*;
use domain::boss::{BossPhase, BossProfileId};
use domain::defense::TurretKind;
use domain::empire::AlertSeverity;
use domain::fleet::FleetUnitKind;
use domain::industry::{
    FactoryKind, ForgeRecipe, ShipyardOutputMode, ShipyardRecipe, StructureKind,
};
use domain::loot::{LootKind, LootReward};
use domain::models::{AlienType, AmmoPackKind, LaserAmmoType, ShieldModulatorId, WeaponEmitterId};
use domain::progression::{ShipHullId, ShipUpgradeKind};
use domain::quests::{ContextualHintId, QuestId, UiMilestoneKind};
use domain::save::SaveData;
use domain::sector::SectorId;

use crate::components::FleetStance;

/// Emitted whenever the player fires a primary laser shot.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerShotMessage {
    pub origin: Vec2,
    pub angle: f32,
    pub ammo_type: LaserAmmoType,
}

/// Emitted whenever an alien is hit by a player projectile or ability.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct AlienHitMessage {
    pub alien_entity: Entity,
    pub alien_id: u64,
    pub position: Vec2,
    /// Optional world-space origin/impact point of the incoming attack for directional VFX.
    pub hit_origin: Option<Vec2>,
    pub damage: f32,
    pub shield_damage: f32,
    pub hp_damage: f32,
    pub ammo_type: LaserAmmoType,
}

/// Emitted whenever an alien is destroyed.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct AlienDestroyedMessage {
    pub alien_entity: Entity,
    pub alien_id: u64,
    pub alien_type: AlienType,
    pub position: Vec2,
}

/// Emitted whenever the player takes damage from an enemy.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerHitMessage {
    pub position: Vec2,
    /// Optional world-space origin/impact point of the incoming attack for directional VFX.
    pub hit_origin: Option<Vec2>,
    pub damage: f32,
    pub shield_damage: f32,
    pub hp_damage: f32,
}

/// Emitted whenever the player's hull reaches 0 and they are respawned at the Base Safe Zone.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerDestroyedMessage {
    pub position: Vec2,
}

/// Emitted whenever the player triggers a Micro-Warp Dash.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlayerDashMessage {
    pub start: Vec2,
    pub end: Vec2,
}

/// Emitted when a homing rocket detonates on impact or lifetime expiry.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct RocketExplodedMessage {
    pub pos: Vec2,
}

/// Emitted when the player activates the EMP shockwave.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct EmpBurstMessage {
    pub pos: Vec2,
    pub radius: f32,
}

/// Emitted when the player fires an instant piercing Railgun beam.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct RailgunFiredMessage {
    pub start: Vec2,
    pub end: Vec2,
}

/// Emitted when a Mortar plasma orb detonates for AoE splash damage.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct MortarExplodedMessage {
    pub pos: Vec2,
    pub radius: f32,
}

/// Emitted for each Arc (`X4`) Chain Lightning jump between aliens.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ChainLightningMessage {
    pub from: Vec2,
    pub to: Vec2,
}

/// Emitted when SAB (`X5`) drains shield from an alien to the player.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ShieldDrainMessage {
    pub from: Vec2,
    pub to: Vec2,
    pub amount: f32,
}

/// Emitted when Reactive shields retaliate with a thorns arc against a nearby attacker.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct ThornsArcMessage {
    pub from: Vec2,
    pub to: Vec2,
}

/// Request to purchase an equipment item from the Station Shop catalog (auto-equips if valid).
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct PurchaseItemMessage {
    pub item_id: String,
}

/// Request to purchase a Reactor Core upgrade to permanently expand `max_power_capacity`.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct PurchaseReactorMessage {
    pub reactor_id: String,
}

/// Request to purchase a repeatable Ammo or Homing Rocket supply pack.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseAmmoPackMessage {
    pub pack: AmmoPackKind,
}

/// Request to equip or unequip an owned item in the Ship Hangar.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct ToggleEquipMessage {
    pub item_id: String,
}

/// Request to upgrade an owned item by +15% using Scrap + Credits (up to Tier 5).
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct UpgradeItemMessage {
    pub item_id: String,
}

/// Developer debug commands triggered from the collapsible Dev Bar or tests.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevCommandMessage {
    AddResources { credits: u32, scrap: u32 },
    RefillAllAmmo,
    FullHeal,
    SpawnJuggernautNearPlayer,
    SpawnTestFleetWing,
    GrantIndustryResources,
    SpawnGarrisonArmy,
    SpawnBoss(Option<BossProfileId>),
    SkipToDefenseWave10,
    WarpToStronghold,
}

/// Emitted whenever the player warps through a Jump Gate or respawns back to Frontier Bay.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct SectorChangedMessage {
    pub from: SectorId,
    pub to: SectorId,
    pub arrival_pos: Vec2,
}

/// Emitted whenever the player's tractor beam collects a Bonus Box or Enemy Cargo Drop.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct LootCollectedMessage {
    pub pos: Vec2,
    pub kind: LootKind,
    pub reward: LootReward,
}

/// Emitted whenever an armed `ProximityMine` detonates near the player.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct MineDetonatedMessage {
    pub pos: Vec2,
    pub radius: f32,
}

/// Request to purchase and immediately activate a permanent Weapon Emitter.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseWeaponEmitterMessage {
    pub emitter: WeaponEmitterId,
}

/// Request to activate an already-unlocked Weapon Emitter.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectWeaponEmitterMessage {
    pub emitter: WeaponEmitterId,
}

/// Request to cycle to the next unlocked Weapon Emitter (in-flight hot-swap).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleWeaponEmitterMessage;

/// Request to purchase a permanent Shield Modulator (auto-activates only if out of combat).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseShieldModulatorMessage {
    pub modulator: ShieldModulatorId,
}

/// Request to switch to an already-unlocked Shield Modulator (blocked while in combat).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectShieldModulatorMessage {
    pub modulator: ShieldModulatorId,
}

/// Request to purchase a new playable Ship Hull (auto-equips upon purchase).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseShipHullMessage {
    pub hull: ShipHullId,
}

/// Request to switch to an already-owned playable Ship Hull.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectShipHullMessage {
    pub hull: ShipHullId,
}

/// Request to upgrade one of the 5 permanent Ship System Upgrades by 1 tier (max tier 4).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseSystemUpgradeMessage {
    pub kind: ShipUpgradeKind,
}

/// Request to purchase the permanent one-time Auto-Rocket CPU tech module (auto-enables ON).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PurchaseAutoRocketCpuMessage;

/// Request to toggle the Auto-Rocket CPU ON/OFF (ignored if not yet unlocked).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleAutoRocketCpuMessage;

/// Emitted whenever the player's active ship hull changes (so `crates/app` swaps its procedural mesh).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShipHullChangedMessage {
    pub hull: ShipHullId,
}

/// Request to restore the entire simulation state from a validated [`SaveData`] snapshot.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct LoadSaveDataMessage {
    pub data: SaveData,
}

/// Request to reset all progression, loadout, ammo, and sector state back to a fresh start.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResetProgressMessage;

/// Request to recruit a new Personal Fleet unit (validates Command Capacity, Credits, and Scrap).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecruitFleetUnitMessage {
    pub kind: FleetUnitKind,
}

/// Request to dismiss an existing Personal Fleet unit by ID (refunds 50% Credits).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissFleetUnitMessage {
    pub unit_id: u64,
}

/// Request to update the global Personal Fleet stance and apply it to all active fleet units.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetFleetStanceMessage {
    pub stance: FleetStance,
}

/// Emitted whenever an allied Personal Fleet unit is destroyed in combat.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct FleetUnitDestroyedMessage {
    pub unit_id: u64,
    pub kind: FleetUnitKind,
    pub position: Vec2,
}

/// High-level RTS command issued to a group of Personal Fleet units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FleetOrderCommand {
    MoveTo(Vec2),
    AttackMove(Vec2),
    FocusTarget(Entity),
    HoldPosition,
    EscortFlagship,
}

/// Request to issue a tactical RTS order to specific Personal Fleet units (by `FleetUnit::id`).
/// If `unit_ids` is empty, applies to all living fleet units.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct IssueFleetOrderMessage {
    pub unit_ids: Vec<u64>,
    pub order_kind: FleetOrderCommand,
}

/// Request to issue a non-RTS order (e.g. stance order) to the full Flagship Wing.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct IssueStanceOrderMessage {
    pub order_kind: FleetOrderCommand,
}

/// Emitted whenever a tactical fleet order is successfully applied to one or more units.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct FleetOrderIssuedMessage {
    pub target_pos: Vec2,
    pub is_attack: bool,
    pub unit_count: usize,
}

/// Request to build a procedural Defense Turret at `position` inside `SectorId::DefenseGate`.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlaceTurretMessage {
    pub kind: TurretKind,
    pub position: Vec2,
}

/// Request to sell/dismantle an existing Defense Turret (refunds 70% Credits & Scrap).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SellTurretMessage {
    pub entity: Entity,
}

/// Request to skip the remaining Prep countdown and start the next defense wave immediately.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartDefenseWaveEarlyMessage;

/// Emitted when a Galaxy Gate Tower Defense wave begins spawning.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefenseWaveStartedMessage {
    pub wave: u32,
}

/// Emitted when all enemies of a Galaxy Gate Tower Defense wave are defeated.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefenseWaveClearedMessage {
    pub wave: u32,
    pub credits: u32,
    pub scrap: u32,
    pub rockets: u32,
}

/// Emitted when the central Warp Core reaches 0 HP and the player is evacuated to Frontier Bay.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefenseCoreDestroyedMessage {
    pub wave_reached: u32,
}

/// Emitted once when Wave 10 (Galaxy Gate Warden) is defeated to open the Gate Cleared modal.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct DefenseGateVictoryMessage {
    pub first_time_mastery: bool,
    pub total_clears: u32,
    pub core_hp_ratio: f32,
    pub credits: u32,
    pub scrap: u32,
    pub ore: u32,
    pub rockets: u32,
}

/// Request from the Gate Cleared modal to safely extract back to Frontier Bay with rewards.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractDefenseGateMessage;

/// Request from the Gate Cleared modal to continue into Endless Wave 11+.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContinueDefenseEndlessMessage;

/// Request from the `[M]` Operations panel to launch a Counter-Offensive Replay Siege in a liberated sector.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchReplaySiegeMessage {
    pub sector: SectorId,
}

/// Emitted when a Stronghold Shield Pylon is destroyed.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct StrongholdPylonDestroyedMessage {
    pub sector: SectorId,
    pub pos: Vec2,
    pub remaining_pylons: u8,
}

/// Emitted when the final Stronghold Shield Pylon falls and the Citadel Core becomes vulnerable.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct StrongholdBarrierBrokenMessage {
    pub sector: SectorId,
    pub core_pos: Vec2,
}

/// Emitted when a Stronghold Citadel Core explodes and spawns the Sector Boss.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct StrongholdCoreDestroyedMessage {
    pub sector: SectorId,
    pub core_pos: Vec2,
    pub boss_profile: BossProfileId,
}

/// Emitted when a Stronghold's Sector Boss is defeated (either first liberation or replay siege).
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct SectorLiberatedMessage {
    pub sector: SectorId,
    pub boss_profile: BossProfileId,
    pub is_first_liberation: bool,
    pub is_replay: bool,
    pub credits: u32,
    pub scrap: u32,
    pub ore: u32,
}

/// Request to build an open-sector outpost structure (`MiningHub` or `Turret`) at `position`.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct PlaceOutpostStructureMessage {
    pub kind: StructureKind,
    pub position: Vec2,
}

/// Request to sell/dismantle an open-sector outpost structure by `structure_id` (70% refund).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SellOutpostStructureMessage {
    pub structure_id: u64,
}

/// Emitted when an open-sector outpost structure is successfully placed.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct OutpostStructurePlacedMessage {
    pub kind: StructureKind,
    pub position: Vec2,
}

/// Emitted when an open-sector outpost structure is destroyed in combat.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct OutpostStructureDestroyedMessage {
    pub kind: StructureKind,
    pub position: Vec2,
}

/// Request to upgrade an existing [`crate::MiningHub`] to the next tier (`1 -> 2 -> 3`).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpgradeMiningHubMessage {
    pub structure_id: u64,
}

/// Emitted whenever a [`crate::MiningBot`] or off-screen catch-up deposits Ore into player reserves.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct OreDepositedMessage {
    pub hub_pos: Vec2,
    pub amount: u32,
    pub from_offscreen: bool,
}

/// Emitted when off-screen catch-up production deposits Ore into player reserves.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffscreenOreDepositedMessage {
    pub sector: SectorId,
    pub amount: u32,
}

/// Request to switch the active production recipe on an [`crate::OutpostFactory`].
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetFactoryRecipeMessage {
    pub structure_id: u64,
    pub forge_recipe: Option<ForgeRecipe>,
    pub shipyard_recipe: Option<ShipyardRecipe>,
}

/// Emitted whenever an [`crate::OutpostFactory`] completes a production cycle.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct FactoryCycleCompletedMessage {
    pub kind: FactoryKind,
    pub pos: Vec2,
    pub summary: String,
    pub from_offscreen: bool,
}

/// Emitted when threat reaches 100% in a contested sector and an alien raiding squad spawns.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct OutpostRaidStartedMessage {
    pub sector: SectorId,
    pub target_pos: Vec2,
    pub raider_count: usize,
}

/// Request to assign selected [`crate::FleetUnit`]s to a persistent Mining Hub garrison in the active sector.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct AssignFleetToGarrisonMessage {
    pub unit_ids: Vec<u64>,
    pub hub_id: u64,
}

/// Request to recall garrisoned [`crate::FleetUnit`]s back into the Flagship Wing (up to hull command capacity).
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct RecallGarrisonToWingMessage {
    pub unit_ids: Vec<u64>,
}

/// Request to dispatch troops from a sector/hub to another sector/hub with a transit timer.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchCrossSectorTransitMessage {
    pub from_sector: SectorId,
    pub from_hub_id: Option<u64>,
    pub to_sector: SectorId,
    pub to_hub_id: u64,
    pub vanguards: u32,
    pub aegis_drones: u32,
    pub frigates: u32,
}

/// Emitted whenever a cross-sector or intra-sector troop transit squad arrives at its destination.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransitSquadArrivedMessage {
    pub to_sector: SectorId,
    pub hub_id: Option<u64>,
    pub unit_count: usize,
}

/// Strategic empire-wide alert surfaced in the clickable HUD Alert Stack and procedural klaxon audio.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct EmpireAlertMessage {
    pub severity: AlertSeverity,
    pub sector: SectorId,
    pub hub_id: Option<u64>,
    pub title: String,
    pub detail: String,
}

/// Request to pause or resume an individual [`crate::OutpostFactory`] by `structure_id`.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetFactoryPausedMessage {
    pub structure_id: u64,
    pub paused: bool,
}

/// Request to switch a [`crate::OutpostFactory`] shipyard's output routing (`Reserve` vs `LocalGarrison`).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetShipyardOutputModeMessage {
    pub structure_id: u64,
    pub output_mode: ShipyardOutputMode,
}

/// Request to globally pause or resume all `FleetShipyard` production across the empire.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetGlobalShipyardPauseMessage {
    pub paused: bool,
}

/// Request to deploy docked ships from [`crate::EmpireReserveState`] to a target Mining Hub garrison.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeployFromReserveMessage {
    pub sector: SectorId,
    pub hub_id: u64,
    pub vanguards: u32,
    pub aegis_drones: u32,
    pub frigates: u32,
}

/// Request to recall stationed garrison ships back into [`crate::EmpireReserveState`].
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct RecallToReserveMessage {
    pub sector: SectorId,
    pub hub_id: Option<u64>,
    pub unit_ids: Option<Vec<u64>>,
    pub recall_all_garrison: bool,
}

/// Request to launch an autonomous Sector Sweep task force from [`crate::EmpireReserveState`].
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchSectorSweepMessage {
    pub sector: SectorId,
    pub vanguards: u32,
    pub aegis_drones: u32,
    pub frigates: u32,
    pub auto_reinforce: bool,
}

/// Request to convert selected live [`crate::FleetUnit`]s in the active sector into a Sector Sweep task force.
#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct AssignUnitsToSweepMessage {
    pub unit_ids: Vec<u64>,
    pub auto_reinforce: bool,
}

/// Request to toggle the 50% Auto-Reinforce setting on a sector's Sweep operation.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToggleSectorAutoReinforceMessage {
    pub sector: SectorId,
    pub auto_reinforce: bool,
}

/// Request to cancel a Sector Sweep operation and optionally recall all sweepers back into Reserves.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelSectorSweepMessage {
    pub sector: SectorId,
    pub recall_to_reserve: bool,
}

/// Request to repair a single damaged open-sector structure (`MiningHub`, `OutpostFactory`, or `DefenseTurret`) in the active sector.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairStructureMessage {
    pub structure_id: u64,
}

/// Request to repair an entire outpost (hub + linked factories + nearby turrets) in any active or persisted sector.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairOutpostAllMessage {
    pub sector: SectorId,
    pub hub_id: u64,
}

/// Category of enemy/boss attack telegraph cue for procedural audio/VFX feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TelegraphCueKind {
    SwarmerLunge,
    SniperLock,
    JuggernautBarrage,
    BossBeamCharge,
}

/// Emitted when an enemy or boss enters a high-danger telegraphed attack wind-up.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct TelegraphCueMessage {
    pub kind: TelegraphCueKind,
    pub pos: Vec2,
}

/// Emitted when a [`crate::Boss`] transitions between phases.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct BossPhaseChangedMessage {
    pub boss_entity: Entity,
    pub profile: BossProfileId,
    pub phase: BossPhase,
    pub pos: Vec2,
}

/// Emitted when a [`crate::BossShieldPylon`] is destroyed.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct BossPylonDestroyedMessage {
    pub boss_entity: Entity,
    pub pos: Vec2,
    pub remaining_pylons: usize,
}

/// Emitted when the last Shield Pylon falls and a Boss's Phase 2 Lockdown shatters.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct BossLockdownBrokenMessage {
    pub boss_entity: Entity,
    pub pos: Vec2,
}

/// Emitted when a [`crate::Boss`] is defeated.
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct BossDefeatedMessage {
    pub boss_entity: Entity,
    pub boss_id: u64,
    pub profile: BossProfileId,
    pub pos: Vec2,
    pub credits: u32,
    pub scrap: u32,
    pub xp: u32,
}

/// Emitted when the player opens or approaches a key UI/world milestone.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiMilestoneMessage(pub UiMilestoneKind);

/// Request to claim the reward for a completed teaching quest.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimQuestMessage(pub QuestId);

/// Request to claim all ready-to-claim teaching quests across all pages.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimAllQuestsMessage;

/// Request to pin or unpin a teaching quest in the HUD tracker.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinQuestMessage(pub Option<QuestId>);

/// Request to mark a contextual hint as seen.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkHintSeenMessage(pub ContextualHintId);

/// Request to clear all seen contextual hints without resetting quest progress.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResetHintsMessage;
