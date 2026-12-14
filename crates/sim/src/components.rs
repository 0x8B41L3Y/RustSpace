//! Reflected ECS components for the headless Spacegame simulation.

use bevy::prelude::*;
use domain::boss::{BossPhase, BossProfileId};
use domain::defense::TurretKind;
pub use domain::fleet::FleetStance;
use domain::fleet::{FleetAssignment, FleetUnitKind};
use domain::industry::{
    AsteroidGrade, FactoryKind, ForgeRecipe, ShipyardOutputMode, ShipyardRecipe,
};
use domain::loot::{LootKind, LootReward};
use domain::models::{AlienBehavior, AlienType, Faction, LaserAmmoType};
use domain::sector::SectorId;
use domain::status_effects::ActiveStatusEffect;
use domain::stronghold::AlienTurretKind;

/// Marker component for the player ship entity.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Player;

/// Unified marker component attached to all non-player sector-scoped entities so sector transitions,
/// respawns, evacuations, and save/load resets share a single teardown query.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct SectorScoped;

/// Unified multi-faction combatant metadata for ships, allies, aliens, turrets, and structures.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Combatant {
    #[reflect(ignore)]
    pub faction: Faction,
    pub hit_radius: f32,
    pub is_targetable: bool,
}

impl Default for Combatant {
    fn default() -> Self {
        Self {
            faction: Faction::Neutral,
            hit_radius: 24.0,
            is_targetable: true,
        }
    }
}

/// Alien enemy identity and AI state.
#[derive(Component, Debug, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct Alien {
    pub id: u64,
    #[reflect(ignore)]
    pub alien_type: AlienType,
    #[reflect(ignore)]
    pub behavior: AlienBehavior,
    /// Strafe orbit direction (`+1.0` CCW, `-1.0` CW) for Skirmisher & Sniper.
    pub orbit_direction: f32,
    /// Facing angle in radians (`0.0` = `+X`), synced to `Transform::rotation`.
    pub heading: f32,
}

/// Marker component for the Base Safe Zone entity.
#[derive(Component, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Component)]
pub struct BaseSafeZone;

/// Authoritative 2D world position in Bevy Cartesian space (`+X` right, `+Y` up).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Position2D(pub Vec2);

/// Player aiming state (360° angle + hemisphere flip).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AimState {
    pub angle: f32,
    pub facing_left: bool,
    pub target_world: Vec2,
}

/// Entity hull hitpoints.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Health {
    pub current: f32,
    pub max: f32,
}

/// Entity shield pool.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Shield {
    pub current: f32,
    pub max: f32,
}

/// Simulation timestamp (seconds) of the last damage taken.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct LastHitTime(pub f64);

/// Elapsed seconds since an entity last took shield or hull damage (`99.0` at spawn = out-of-combat).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct CombatDamageTimer {
    pub secs_since_damage: f32,
}

impl Default for CombatDamageTimer {
    fn default() -> Self {
        Self {
            secs_since_damage: 99.0,
        }
    }
}

/// Micro-Warp Dash cooldown and active travel state.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct DashState {
    /// Elapsed simulation time (seconds) when the last dash started.
    pub last_dash_time: f64,
    /// Remaining active dash travel duration (seconds). `> 0.0` means currently dashing & invulnerable.
    pub active_timer: f32,
    pub start: Vec2,
    pub end: Vec2,
}

impl Default for DashState {
    fn default() -> Self {
        Self {
            last_dash_time: -100.0,
            active_timer: 0.0,
            start: Vec2::ZERO,
            end: Vec2::ZERO,
        }
    }
}

impl DashState {
    #[must_use]
    pub fn is_dashing(&self) -> bool {
        self.active_timer > 0.0
    }
}

/// Player secondary ability cooldowns (homing rocket salvo & EMP shockwave).
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AbilityCooldowns {
    pub rocket_remaining: f32,
    pub emp_remaining: f32,
}

/// Remaining primary weapon fire cooldown in seconds.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FireCooldown(pub f32);

/// Active laser or mortar projectile traveling through world space.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct LaserProjectile {
    #[reflect(ignore)]
    pub faction: Faction,
    pub owner_entity: Option<Entity>,
    #[reflect(ignore)]
    pub ammo_type: LaserAmmoType,
    pub angle: f32,
    pub speed: f32,
    pub traveled: f32,
    pub max_range: f32,
    pub damage: f32,
    /// When `true`, detonates on impact or max range for AoE splash damage (`Mortar`).
    pub is_mortar: bool,
    pub splash_radius: f32,
}

/// Active homing rocket projectile launched by a combatant.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct HomingRocket {
    #[reflect(ignore)]
    pub faction: Faction,
    pub angle: f32,
    pub speed: f32,
    pub turn_rate: f32,
    pub damage: f32,
    pub remaining_lifetime: f32,
    pub impact_radius: f32,
}

/// Elemental status effects attached to an alien entity.
#[derive(Component, Debug, Default, Clone, PartialEq, Reflect)]
#[reflect(Component)]
pub struct StatusEffects {
    #[reflect(ignore)]
    pub active: Vec<ActiveStatusEffect>,
    /// Accumulator (seconds) for periodic 1.0s Acid corrosion ticks.
    pub corrosion_tick_timer: f32,
}

/// Active charge/telegraph state on a `Sniper` alien before firing its high-damage shot.
/// Tracks target during the first `0.50s` and locks `locked_angle` for the final `0.25s`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct SniperTelegraph {
    pub target_pos: Vec2,
    pub locked_angle: f32,
    pub timer: f32,
    pub locked: bool,
}

/// Telegraphed burst lunge & 2-shot snap burst state for a `Swarmer`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct SwarmerLunge {
    pub target_pos: Vec2,
    pub lunge_angle: f32,
    pub telegraph_timer: f32,
    pub lunge_timer: f32,
    pub fired_burst: bool,
}

/// Tracks every-3rd-attack 5-bolt spread salvo telegraph on a `Juggernaut`.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct JuggernautBarrage {
    pub attack_count: u8,
    pub telegraph_timer: f32,
    pub aim_angle: f32,
}

/// Links coordinated enemies in Amber Belt and Crimson Rift for shared `900px` aggro.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Component)]
pub struct SquadMember {
    pub squad_id: u64,
}

/// Reusable 3-phase Boss entity state.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct Boss {
    pub id: u64,
    #[reflect(ignore)]
    pub profile: BossProfileId,
    #[reflect(ignore)]
    pub phase: BossPhase,
    pub lockdown_completed: bool,
    pub heading: f32,
    pub orbit_direction: f32,
    pub volley_cooldown: f32,
    pub beam_cooldown: f32,
    pub radial_cooldown: f32,
    pub phase3_spawn_cooldown: f32,
    pub radial_offset_toggle: bool,
    pub pylon_orbit_angle: f32,
}

impl Boss {
    /// Returns `true` while the boss is shielded by Phase 2 Lockdown and cannot take direct damage.
    #[must_use]
    pub const fn is_invulnerable(&self) -> bool {
        matches!(self.phase, BossPhase::Phase2ShieldLockdown) && !self.lockdown_completed
    }
}

/// Active telegraphed sweeping beam attack attached to a [`Boss`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct BossSweepingBeam {
    pub start_angle: f32,
    pub sweep_direction: f32,
    pub telegraph_timer: f32,
    pub sweep_elapsed: f32,
    pub tick_accumulator: f32,
}

/// Orbiting Shield Pylon protecting a [`Boss`] during Phase 2 Shield Lockdown.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct BossShieldPylon {
    pub boss_entity: Entity,
    pub pylon_index: usize,
}

/// Simple wandering state for idle aliens.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AlienWander {
    pub heading: f32,
    pub retarget_timer: f32,
}

/// Interactive Jump Gate connecting the active sector to a destination sector.
#[derive(Component, Debug, Clone, PartialEq, Reflect)]
#[reflect(Component)]
pub struct JumpGate {
    #[reflect(ignore)]
    pub destination: SectorId,
    pub arrival_pos: Vec2,
    pub radius: f32,
    pub label: String,
}

/// Collectible world-space Bonus Box or physical Enemy Cargo Drop pulled by the tractor beam.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct LootPickup {
    #[reflect(ignore)]
    pub kind: LootKind,
    #[reflect(ignore)]
    pub reward: LootReward,
    pub lifetime_secs: f32,
    pub is_being_pulled: bool,
}

/// Active shield-regeneration tether attached to an `AegisWeaver` while healing an ally.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct ShieldTether {
    pub target_entity: Entity,
    pub target_pos: Vec2,
}

/// Drone bay spawner state on a `HiveCarrier`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct CarrierSpawner {
    pub cooldown: f32,
    pub active_mites: u8,
}

/// Tracks the parent `HiveCarrier` entity that deployed a `Mite` drone.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Component)]
pub struct MiteOwner(pub Entity);

/// Remaining cooldown (seconds) before a `Sapper` drops another `ProximityMine`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct MineLayerCooldown(pub f32);

/// Armed proximity mine deployed by a kiting `Sapper` (or allied minelayer).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct ProximityMine {
    #[reflect(ignore)]
    pub faction: Faction,
    pub arm_timer: f32,
    pub lifetime: f32,
    pub trigger_radius: f32,
    pub blast_radius: f32,
    pub damage: f32,
}

/// Category of neutral ambient ship cruising in Frontier Bay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Reflect)]
pub enum AmbientShipKind {
    #[default]
    CargoFreighter,
    BasePatrolDrone,
}

/// Neutral ambient ship (untargetable, non-hostile) adding life to Frontier Bay.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AmbientShip {
    pub kind: AmbientShipKind,
    pub waypoint_a: Vec2,
    pub waypoint_b: Vec2,
    pub heading_to_b: bool,
    pub orbit_angle: f32,
    pub speed: f32,
    pub heading: f32,
}

/// Tactical order executed by a Personal Fleet unit.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum FleetOrder {
    #[default]
    EscortFlagship,
    MoveTo(Vec2),
    AttackMove(Vec2),
    FocusTarget(Entity),
    HoldPosition(Vec2),
}

/// Recruitable allied Personal Fleet ship entity (`Faction::Player` combatant).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct FleetUnit {
    pub id: u64,
    #[reflect(ignore)]
    pub kind: FleetUnitKind,
    pub heading: f32,
    #[reflect(ignore)]
    pub order: FleetOrder,
    pub slot_index: usize,
    #[reflect(ignore)]
    pub assignment: FleetAssignment,
    pub sweep_patrol_index: usize,
}

/// Active shield-regeneration tether attached to an allied `AegisSupportDrone`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AlliedShieldTether {
    pub target_entity: Entity,
    pub target_pos: Vec2,
}

/// Marker component for the central Warp Core structure defended in `SectorId::DefenseGate`.
#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Component)]
pub struct WarpCore;

/// Player-built procedural Defense Turret (`Faction::Player` combatant).
/// `structure_id == 0` for ephemeral `DefenseGate` arena turrets; `> 0` for persistent open-sector turrets.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct DefenseTurret {
    pub structure_id: u64,
    #[reflect(ignore)]
    pub kind: TurretKind,
    pub aim_angle: f32,
    pub pulse_timer: f32,
}

/// Harvestable Asteroid Resource Node spawned deterministically in open sectors.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AsteroidNode {
    pub node_id: u32,
    #[reflect(ignore)]
    pub grade: AsteroidGrade,
    pub radius: f32,
}

/// Player-built persistent industrial Mining Hub (`Faction::Player` combatant).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct MiningHub {
    pub structure_id: u64,
    pub tier: u8,
    pub tether_radius: f32,
    pub harvest_progress: f32,
    pub bot_rebuild_timer: f32,
}

/// Finite state machine phase for an autonomous [`MiningBot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MiningBotState {
    #[default]
    MovingToAsteroid,
    Mining,
    ReturningToHub,
}

/// Autonomous industrial Mining Bot spawned and maintained by a parent [`MiningHub`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct MiningBot {
    pub hub_structure_id: u64,
    pub target_asteroid_id: Option<u32>,
    pub target_pos: Vec2,
    #[reflect(ignore)]
    pub state: MiningBotState,
    pub cargo_ore: u32,
    pub mine_timer: f32,
    pub heading: f32,
}

/// Modular industrial factory snapped within a parent [`MiningHub`]'s tether radius.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct OutpostFactory {
    pub structure_id: u64,
    pub parent_hub_id: u64,
    #[reflect(ignore)]
    pub kind: FactoryKind,
    /// Normalized production progress (`0.0..=1.0`).
    pub cycle_progress: f32,
    #[reflect(ignore)]
    pub forge_recipe: ForgeRecipe,
    #[reflect(ignore)]
    pub shipyard_recipe: ShipyardRecipe,
    pub paused: bool,
    #[reflect(ignore)]
    pub output_mode: ShipyardOutputMode,
}

/// Attached to threat-driven base-raid aliens so they march toward a contested-sector outpost.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct RaiderTarget(pub Vec2);

/// Central fortress core of a contested sector's Alien Stronghold.
/// Invulnerable while `barrier_active` is true (any linked [`StrongholdShieldPylon`] lives).
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct StrongholdCore {
    #[reflect(ignore)]
    pub sector: SectorId,
    pub barrier_active: bool,
    pub initial_pylons: u8,
    pub aggro_triggered: bool,
    pub reinforce_cooldown: f32,
    pub reinforce_waves_remaining: u8,
    pub is_replay: bool,
}

impl StrongholdCore {
    pub const fn is_invulnerable(&self) -> bool {
        self.barrier_active
    }
}

/// Shield Pylon anchoring an Alien Stronghold's barrier; must be destroyed before the Core takes damage.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct StrongholdShieldPylon {
    #[reflect(ignore)]
    pub sector: SectorId,
    pub slot_index: u8,
    pub orbit_angle: f32,
    pub core_pos: Vec2,
}

/// Hostile Alien Defense Turret guarding a Stronghold perimeter.
#[derive(Component, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Component)]
pub struct AlienDefenseTurret {
    #[reflect(ignore)]
    pub sector: SectorId,
    #[reflect(ignore)]
    pub kind: AlienTurretKind,
    pub aim_angle: f32,
    pub fire_cooldown: f32,
    pub beam_flash_timer: f32,
    pub beam_target: Option<Vec2>,
}

/// Marks an alien belonging to a Stronghold's defending garrison (for reinforcement cap tracking).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Component)]
pub struct StrongholdGarrisonMember {
    #[reflect(ignore)]
    pub sector: SectorId,
}
