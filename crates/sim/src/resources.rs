//! Reflected ECS resources for the headless Spacegame simulation.

use std::collections::HashMap;

use bevy::prelude::*;
use domain::config::{
    ALIEN_BASE_DAMAGE, ALIEN_DETECTION_RANGE, ALIEN_INITIAL_COUNT, ALIEN_MAX_JUGGERNAUT_COUNT,
    ALIEN_RESPAWN_DELAY_MS, ALIEN_SHOOT_DELAY_MS, AUTO_REPAIR_DELAY_MS, AUTO_REPAIR_HP_REGEN_RATE,
    AUTO_REPAIR_SHIELD_REGEN_RATE, BASE_PLAYER_DAMAGE, BASE_SAFE_ZONE, EMP_COOLDOWN_MS, EMP_RADIUS,
    EMP_SHIELD_STRIP_RATIO, LASER_SPEED, MICRO_WARP_DASH_COOLDOWN_MS, MICRO_WARP_DASH_DISTANCE,
    MICRO_WARP_DASH_DURATION_MS, PLAYER_BASE_MOVEMENT_SPEED, PLAYER_BASE_REACTOR_POWER_MW,
    PLAYER_SHOOT_DELAY_MS, ROCKET_COOLDOWN_MS, ROCKET_DAMAGE, ROCKET_DEFAULT_COUNT,
    ROCKET_HIT_RADIUS, ROCKET_LIFETIME_SECS, ROCKET_MAX_CAPACITY, ROCKET_SPEED,
    ROCKET_TURN_RATE_RAD_PER_SEC, SHOOTING_RANGE, WORLD_BOUNDS, default_ammo_capacity,
    default_ammo_quantity, shield_modulator_def, weapon_emitter_def,
};
use domain::empire::{EconomyTelemetry, OutpostSnapshot, SectorSweepSnapshot};
use domain::equipment::{
    calculate_effective_max_shield, calculate_equipment_bonuses, can_equip_item,
};
use domain::fleet::{
    EmpireReservePool, SavedGarrisonUnit, SectorSweepOrder, TransitSquad, hull_command_capacity,
};
use domain::industry::{
    SavedOffscreenRaid, SavedSectorRaidState, SavedSectorState, SavedSectorStructure,
};
use domain::models::{
    AlienType, AmmoPackKind, CalculatedStats, InventoryItem, LaserAmmoType, Position, Rect,
    ShieldModulatorDef, ShieldModulatorId, WeaponEmitterDef, WeaponEmitterId, WorldBounds,
};
use domain::progression::{
    HullAndPerkStats, ShipHullDef, ShipHullId, ShipSystemUpgrades,
    calculate_effective_ammo_capacities, calculate_hull_and_perk_stats, calculate_tractor_params,
    ship_hull_def,
};
use domain::save::SavedFleetUnit;
use domain::sector::SectorId;
use domain::spatial::SpatialGrid;
use domain::stronghold::{
    flagship_conquest_damage_mult, sector_can_experience_raids, sector_is_conquerable,
    sector_mining_bonus_mult,
};

use crate::components::FleetStance;
use crate::from_bevy_vec2;

/// Pauses simulation ticks (movement, AI, cooldowns, combat) while Shop/Hangar modals are open.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct SimPaused(pub bool);

/// Abstract player input intent populated by `crates/app` or synthetic headless tests.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct PlayerInput {
    pub move_axis: Vec2,
    pub aim_world_pos: Vec2,
    pub fire_primary: bool,
    pub dash_pressed: bool,
    pub launch_rockets_pressed: bool,
    pub emp_pressed: bool,
    pub jump_gate_pressed: bool,
    /// Optional world-space autopilot destination set by clicking the minimap in Pilot mode.
    pub autopilot_target: Option<Vec2>,
    /// Suspends autopilot movement without clearing the waypoint (e.g., while in Tactical Command mode).
    pub autopilot_suspended: bool,
    #[reflect(ignore)]
    pub selected_ammo: LaserAmmoType,
}

impl Default for PlayerInput {
    fn default() -> Self {
        Self {
            move_axis: Vec2::ZERO,
            aim_world_pos: Vec2::ZERO,
            fire_primary: false,
            dash_pressed: false,
            launch_rockets_pressed: false,
            emp_pressed: false,
            jump_gate_pressed: false,
            autopilot_target: None,
            autopilot_suspended: false,
            selected_ammo: LaserAmmoType::Plasma,
        }
    }
}

/// Active player ship hull, weapon emitter, shield modulator, permanent upgrades, inventory,
/// equipped slots, reactor cores, and derived pure hardware stats.
#[derive(Resource, Debug, Clone, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct PlayerLoadout {
    #[reflect(ignore)]
    pub active_hull: ShipHullId,
    #[reflect(ignore)]
    pub owned_hulls: Vec<ShipHullId>,
    #[reflect(ignore)]
    pub active_weapon_emitter: WeaponEmitterId,
    #[reflect(ignore)]
    pub unlocked_weapon_emitters: Vec<WeaponEmitterId>,
    #[reflect(ignore)]
    pub active_shield_modulator: ShieldModulatorId,
    #[reflect(ignore)]
    pub unlocked_shield_modulators: Vec<ShieldModulatorId>,
    pub auto_rocket_cpu_unlocked: bool,
    pub auto_rocket_cpu_enabled: bool,
    #[reflect(ignore)]
    pub system_upgrades: ShipSystemUpgrades,
    #[reflect(ignore)]
    pub inventory: Vec<InventoryItem>,
    pub equipped_lasers: Vec<String>,
    pub equipped_generators: Vec<String>,
    pub purchased_reactors: Vec<String>,
    pub reactor_bonus_mw: f32,
    #[reflect(ignore)]
    pub stats: CalculatedStats,
}

impl Default for PlayerLoadout {
    fn default() -> Self {
        let mut loadout = Self {
            active_hull: ShipHullId::DartMk1,
            owned_hulls: vec![ShipHullId::DartMk1],
            active_weapon_emitter: WeaponEmitterId::Pulse,
            unlocked_weapon_emitters: vec![WeaponEmitterId::Pulse],
            active_shield_modulator: ShieldModulatorId::Deflector,
            unlocked_shield_modulators: vec![ShieldModulatorId::Deflector],
            auto_rocket_cpu_unlocked: false,
            auto_rocket_cpu_enabled: false,
            system_upgrades: ShipSystemUpgrades::default(),
            inventory: Vec::new(),
            equipped_lasers: Vec::new(),
            equipped_generators: Vec::new(),
            purchased_reactors: Vec::new(),
            reactor_bonus_mw: 0.0,
            stats: CalculatedStats {
                total_damage_bonus: 0.0,
                total_shield_bonus: 0.0,
                total_speed_multiplier: 1.0,
                ammo_consumption: 1,
                total_power_draw: 0.0,
                max_power_capacity: PLAYER_BASE_REACTOR_POWER_MW,
            },
        };
        loadout.recalculate_stats();
        loadout
    }
}

impl PlayerLoadout {
    #[must_use]
    pub fn owns_hull(&self, hull: ShipHullId) -> bool {
        self.owned_hulls.contains(&hull)
    }

    #[must_use]
    pub fn owns_weapon_emitter(&self, emitter: WeaponEmitterId) -> bool {
        self.unlocked_weapon_emitters.contains(&emitter)
    }

    #[must_use]
    pub fn owns_shield_modulator(&self, modulator: ShieldModulatorId) -> bool {
        self.unlocked_shield_modulators.contains(&modulator)
    }

    #[must_use]
    pub const fn active_emitter_def(&self) -> WeaponEmitterDef {
        weapon_emitter_def(self.active_weapon_emitter)
    }

    #[must_use]
    pub const fn active_modulator_def(&self) -> ShieldModulatorDef {
        shield_modulator_def(self.active_shield_modulator)
    }

    #[must_use]
    pub fn effective_max_shield(&self) -> f32 {
        calculate_effective_max_shield(
            self.effective_base_shield(),
            self.stats.total_shield_bonus,
            self.active_shield_modulator,
        )
    }

    #[must_use]
    pub const fn effective_regen_delay_ms(&self) -> f32 {
        self.active_modulator_def().regen_delay_ms
    }

    #[must_use]
    pub const fn shield_damage_ratio(&self) -> f32 {
        self.active_modulator_def().shield_damage_ratio
    }

    #[must_use]
    pub const fn thorns_damage_ratio(&self) -> f32 {
        self.active_modulator_def().thorns_ratio
    }

    #[must_use]
    pub const fn active_hull_def(&self) -> ShipHullDef {
        ship_hull_def(self.active_hull)
    }

    #[must_use]
    pub fn hull_and_perk_stats(&self) -> HullAndPerkStats {
        calculate_hull_and_perk_stats(self.active_hull, &self.system_upgrades)
    }

    #[must_use]
    pub const fn max_laser_slots(&self) -> usize {
        self.active_hull_def().laser_slots
    }

    #[must_use]
    pub const fn max_generator_slots(&self) -> usize {
        self.active_hull_def().generator_slots
    }

    #[must_use]
    pub fn max_power_capacity(&self) -> f32 {
        self.active_hull_def().base_reactor_mw + self.reactor_bonus_mw
    }

    #[must_use]
    pub fn effective_max_hp(&self) -> f32 {
        self.hull_and_perk_stats().max_hp
    }

    #[must_use]
    pub const fn effective_base_shield(&self) -> f32 {
        self.active_hull_def().base_shield
    }

    #[must_use]
    pub const fn speed_mult(&self) -> f32 {
        self.active_hull_def().speed_mult
    }

    #[must_use]
    pub const fn hit_radius(&self) -> f32 {
        self.active_hull_def().hit_radius
    }

    #[must_use]
    pub const fn dash_cooldown_mult(&self) -> f32 {
        self.active_hull_def().dash_cooldown_mult
    }

    #[must_use]
    pub const fn weapon_damage_mult(&self) -> f32 {
        self.active_hull_def().weapon_damage_mult
    }

    #[must_use]
    pub const fn rocket_salvo_count(&self) -> u32 {
        self.active_hull_def().rocket_salvo_count
    }

    #[must_use]
    pub fn rocket_cooldown_mult(&self) -> f32 {
        self.hull_and_perk_stats().rocket_cooldown_mult
    }

    #[must_use]
    pub fn tractor_pull_radius(&self) -> f32 {
        calculate_tractor_params(&self.system_upgrades).pull_radius
    }

    #[must_use]
    pub fn tractor_pull_speed(&self) -> f32 {
        calculate_tractor_params(&self.system_upgrades).pull_speed
    }

    #[must_use]
    pub fn repair_rate_mult(&self) -> f32 {
        self.hull_and_perk_stats().repair_rate_mult
    }

    #[must_use]
    pub const fn command_capacity(&self) -> u32 {
        hull_command_capacity(self.active_hull)
    }

    pub fn recalculate_stats(&mut self) {
        self.stats = calculate_equipment_bonuses(
            &self.inventory,
            &self.equipped_lasers,
            &self.equipped_generators,
            self.max_power_capacity(),
        );
        for item in &mut self.inventory {
            item.equipped = self.equipped_lasers.contains(&item.id)
                || self.equipped_generators.contains(&item.id);
        }
    }

    #[must_use]
    pub fn owns_item(&self, item_id: &str) -> bool {
        self.inventory.iter().any(|i| i.id == item_id)
    }

    #[must_use]
    pub fn is_equipped(&self, item_id: &str) -> bool {
        self.equipped_lasers.iter().any(|id| id == item_id)
            || self.equipped_generators.iter().any(|id| id == item_id)
    }

    #[must_use]
    pub fn can_equip_owned(&self, item_id: &str) -> bool {
        let Some(item) = self.inventory.iter().find(|i| i.id == item_id) else {
            return false;
        };
        can_equip_item(
            item,
            &self.inventory,
            &self.equipped_lasers,
            &self.equipped_generators,
            self.max_laser_slots(),
            self.max_generator_slots(),
            self.max_power_capacity(),
        )
    }
}

/// Player progression counters.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct PlayerProgression {
    pub xp: u32,
    pub credits: u32,
    pub scrap: u32,
    pub ore: u32,
    pub aliens_defeated: u32,
}

/// Player ammunition stock and capacities for X1–X5 lasers and rockets.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct AmmoStock {
    pub plasma: u32,
    pub cryo: u32,
    pub acid: u32,
    pub arc: u32,
    pub sab: u32,
    pub rockets: u32,

    pub plasma_capacity: u32,
    pub cryo_capacity: u32,
    pub acid_capacity: u32,
    pub arc_capacity: u32,
    pub sab_capacity: u32,
    pub rockets_capacity: u32,
}

impl Default for AmmoStock {
    fn default() -> Self {
        Self {
            plasma: default_ammo_quantity(LaserAmmoType::Plasma),
            cryo: default_ammo_quantity(LaserAmmoType::Cryo),
            acid: default_ammo_quantity(LaserAmmoType::Acid),
            arc: default_ammo_quantity(LaserAmmoType::Arc),
            sab: default_ammo_quantity(LaserAmmoType::Sab),
            rockets: ROCKET_DEFAULT_COUNT,

            plasma_capacity: default_ammo_capacity(LaserAmmoType::Plasma),
            cryo_capacity: default_ammo_capacity(LaserAmmoType::Cryo),
            acid_capacity: default_ammo_capacity(LaserAmmoType::Acid),
            arc_capacity: default_ammo_capacity(LaserAmmoType::Arc),
            sab_capacity: default_ammo_capacity(LaserAmmoType::Sab),
            rockets_capacity: ROCKET_MAX_CAPACITY,
        }
    }
}

impl AmmoStock {
    #[must_use]
    pub const fn quantity(&self, ammo: LaserAmmoType) -> u32 {
        match ammo {
            LaserAmmoType::Plasma => self.plasma,
            LaserAmmoType::Cryo => self.cryo,
            LaserAmmoType::Acid => self.acid,
            LaserAmmoType::Arc => self.arc,
            LaserAmmoType::Sab => self.sab,
        }
    }

    #[must_use]
    pub const fn capacity(&self, ammo: LaserAmmoType) -> u32 {
        match ammo {
            LaserAmmoType::Plasma => self.plasma_capacity,
            LaserAmmoType::Cryo => self.cryo_capacity,
            LaserAmmoType::Acid => self.acid_capacity,
            LaserAmmoType::Arc => self.arc_capacity,
            LaserAmmoType::Sab => self.sab_capacity,
        }
    }

    /// Consumes `amount` rounds of `ammo` if available. Returns `true` on success.
    pub fn consume(&mut self, ammo: LaserAmmoType, amount: u32) -> bool {
        let slot = match ammo {
            LaserAmmoType::Plasma => &mut self.plasma,
            LaserAmmoType::Cryo => &mut self.cryo,
            LaserAmmoType::Acid => &mut self.acid,
            LaserAmmoType::Arc => &mut self.arc,
            LaserAmmoType::Sab => &mut self.sab,
        };
        if *slot >= amount {
            *slot -= amount;
            true
        } else {
            false
        }
    }

    /// Consumes up to `max_count` rockets and returns the actual count consumed (`0..=max_count`).
    pub fn consume_rockets_up_to(&mut self, max_count: u32) -> u32 {
        let taken = self.rockets.min(max_count);
        self.rockets -= taken;
        taken
    }

    /// Adds `amount` rounds of `ammo`, clamped to capacity.
    pub fn add(&mut self, ammo: LaserAmmoType, amount: u32) {
        let cap = self.capacity(ammo);
        let slot = match ammo {
            LaserAmmoType::Plasma => &mut self.plasma,
            LaserAmmoType::Cryo => &mut self.cryo,
            LaserAmmoType::Acid => &mut self.acid,
            LaserAmmoType::Arc => &mut self.arc,
            LaserAmmoType::Sab => &mut self.sab,
        };
        *slot = slot.saturating_add(amount).min(cap);
    }

    /// Adds `amount` homing rockets, clamped to rocket capacity.
    pub fn add_rockets(&mut self, amount: u32) {
        self.rockets = self
            .rockets
            .saturating_add(amount)
            .min(self.rockets_capacity);
    }

    /// Refills X1–X5 laser ammo and homing rockets to maximum capacity.
    pub fn refill_all(&mut self) {
        self.plasma = self.plasma_capacity;
        self.cryo = self.cryo_capacity;
        self.acid = self.acid_capacity;
        self.arc = self.arc_capacity;
        self.sab = self.sab_capacity;
        self.rockets = self.rockets_capacity;
    }

    /// Synchronizes all 6 ammo & rocket capacities from permanent [`ShipSystemUpgrades`].
    pub fn sync_capacities(&mut self, upgrades: &ShipSystemUpgrades) {
        let caps = calculate_effective_ammo_capacities(upgrades);
        self.plasma_capacity = caps.plasma;
        self.cryo_capacity = caps.cryo;
        self.acid_capacity = caps.acid;
        self.arc_capacity = caps.arc;
        self.sab_capacity = caps.sab;
        self.rockets_capacity = caps.rockets;
    }

    /// Returns `true` if the reserve for `kind` is already at maximum capacity.
    #[must_use]
    pub const fn is_pack_full(&self, kind: AmmoPackKind) -> bool {
        match kind {
            AmmoPackKind::Plasma => self.plasma >= self.plasma_capacity,
            AmmoPackKind::Cryo => self.cryo >= self.cryo_capacity,
            AmmoPackKind::Acid => self.acid >= self.acid_capacity,
            AmmoPackKind::Arc => self.arc >= self.arc_capacity,
            AmmoPackKind::Sab => self.sab >= self.sab_capacity,
            AmmoPackKind::Rockets => self.rockets >= self.rockets_capacity,
        }
    }

    /// Returns `(current, capacity)` for `kind`.
    #[must_use]
    pub const fn pack_reserves(&self, kind: AmmoPackKind) -> (u32, u32) {
        match kind {
            AmmoPackKind::Plasma => (self.plasma, self.plasma_capacity),
            AmmoPackKind::Cryo => (self.cryo, self.cryo_capacity),
            AmmoPackKind::Acid => (self.acid, self.acid_capacity),
            AmmoPackKind::Arc => (self.arc, self.arc_capacity),
            AmmoPackKind::Sab => (self.sab, self.sab_capacity),
            AmmoPackKind::Rockets => (self.rockets, self.rockets_capacity),
        }
    }
}

/// Runtime world & balance configuration resource.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Reflect)]
#[reflect(Resource)]
pub struct WorldConfig {
    pub width: f32,
    pub height: f32,
    pub has_safe_zone: bool,
    pub safe_zone_x: f32,
    pub safe_zone_y: f32,
    pub safe_zone_width: f32,
    pub safe_zone_height: f32,
    pub player_speed_per_60hz: f32,
    pub dash_distance: f32,
    pub dash_duration_secs: f32,
    pub dash_cooldown_secs: f32,
    pub shooting_range: f32,
    pub laser_speed: f32,
    pub base_player_damage: f32,
    pub alien_damage: f32,
    pub player_shoot_delay_secs: f32,
    pub alien_shoot_delay_secs: f32,
    pub rocket_cooldown_secs: f32,
    pub rocket_damage: f32,
    pub rocket_speed: f32,
    pub rocket_turn_rate: f32,
    pub rocket_lifetime_secs: f32,
    pub rocket_impact_radius: f32,
    pub emp_cooldown_secs: f32,
    pub emp_radius: f32,
    pub emp_strip_ratio: f32,
    pub alien_detection_range: f32,
    pub alien_initial_count: usize,
    pub alien_max_juggernauts: usize,
    pub alien_respawn_delay_secs: f32,
    pub auto_repair_delay_secs: f32,
    pub auto_repair_hp_per_tick: f32,
    pub auto_repair_shield_rate: f32,
}

impl Default for WorldConfig {
    fn default() -> Self {
        Self {
            width: WORLD_BOUNDS.max_x,
            height: WORLD_BOUNDS.max_y,
            has_safe_zone: true,
            safe_zone_x: BASE_SAFE_ZONE.x,
            safe_zone_y: BASE_SAFE_ZONE.y,
            safe_zone_width: BASE_SAFE_ZONE.width,
            safe_zone_height: BASE_SAFE_ZONE.height,
            player_speed_per_60hz: PLAYER_BASE_MOVEMENT_SPEED,
            dash_distance: MICRO_WARP_DASH_DISTANCE,
            dash_duration_secs: MICRO_WARP_DASH_DURATION_MS / 1000.0,
            dash_cooldown_secs: MICRO_WARP_DASH_COOLDOWN_MS / 1000.0,
            shooting_range: SHOOTING_RANGE,
            laser_speed: LASER_SPEED,
            base_player_damage: BASE_PLAYER_DAMAGE,
            alien_damage: ALIEN_BASE_DAMAGE,
            player_shoot_delay_secs: PLAYER_SHOOT_DELAY_MS / 1000.0,
            alien_shoot_delay_secs: ALIEN_SHOOT_DELAY_MS / 1000.0,
            rocket_cooldown_secs: ROCKET_COOLDOWN_MS / 1000.0,
            rocket_damage: ROCKET_DAMAGE,
            rocket_speed: ROCKET_SPEED,
            rocket_turn_rate: ROCKET_TURN_RATE_RAD_PER_SEC,
            rocket_lifetime_secs: ROCKET_LIFETIME_SECS,
            rocket_impact_radius: ROCKET_HIT_RADIUS,
            emp_cooldown_secs: EMP_COOLDOWN_MS / 1000.0,
            emp_radius: EMP_RADIUS,
            emp_strip_ratio: EMP_SHIELD_STRIP_RATIO,
            alien_detection_range: ALIEN_DETECTION_RANGE,
            alien_initial_count: ALIEN_INITIAL_COUNT,
            alien_max_juggernauts: ALIEN_MAX_JUGGERNAUT_COUNT,
            alien_respawn_delay_secs: ALIEN_RESPAWN_DELAY_MS / 1000.0,
            auto_repair_delay_secs: AUTO_REPAIR_DELAY_MS / 1000.0,
            auto_repair_hp_per_tick: AUTO_REPAIR_HP_REGEN_RATE,
            auto_repair_shield_rate: AUTO_REPAIR_SHIELD_REGEN_RATE,
        }
    }
}

impl WorldConfig {
    #[must_use]
    pub const fn world_bounds(&self) -> WorldBounds {
        WorldBounds::new(0.0, self.width, 0.0, self.height)
    }

    #[must_use]
    pub const fn safe_zone_rect(&self) -> Rect {
        Rect::new(
            self.safe_zone_x,
            self.safe_zone_y,
            self.safe_zone_width,
            self.safe_zone_height,
        )
    }

    /// Returns `Some(Rect)` only when the active sector has a Base Safe Zone.
    #[must_use]
    pub const fn active_safe_zone(&self) -> Option<Rect> {
        if self.has_safe_zone {
            Some(self.safe_zone_rect())
        } else {
            None
        }
    }

    /// Returns `true` when the active sector has a Base Safe Zone and `pos` is inside it.
    #[must_use]
    pub fn is_in_safe_zone(&self, pos: Position) -> bool {
        self.has_safe_zone && self.safe_zone_rect().contains(pos)
    }
}

/// Deterministic lightweight PRNG (SplitMix64) for reproducible headless tests.
#[derive(Resource, Debug, Clone, Copy, Reflect)]
#[reflect(Resource)]
pub struct SimRng {
    state: u64,
}

impl Default for SimRng {
    fn default() -> Self {
        Self::new(0x5A6E_C0DE_2026_0001)
    }
}

impl SimRng {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform `f32` in `[0.0, 1.0)`.
    pub fn next_f32(&mut self) -> f32 {
        let bits = (self.next_u64() >> 40) as u32;
        (bits as f32) / ((1u32 << 24) as f32)
    }
}

/// Monotonically increasing alien ID allocator.
#[derive(Resource, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Resource)]
pub struct NextAlienId(pub u64);

impl NextAlienId {
    pub fn allocate(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Monotonically increasing tactical squad ID allocator.
#[derive(Resource, Debug, Default, Clone, Copy, Reflect)]
#[reflect(Resource)]
pub struct NextSquadId(pub u64);

impl NextSquadId {
    pub fn allocate(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Queue of pending alien respawn countdown timers (seconds).
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct PendingAlienRespawns {
    pub timers: Vec<f32>,
}

/// Queue of pending Bonus Box respawn countdown timers (seconds).
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct PendingBonusBoxRespawns {
    pub timers: Vec<f32>,
}

/// Currently active sector in the 3-sector connected universe.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct ActiveSector {
    #[reflect(ignore)]
    pub current: SectorId,
}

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

/// Persistent per-sector outpost structures, stationed garrison units, sweep ops, and last simulated timestamp.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PersistentSectorData {
    pub structures: Vec<SavedSectorStructure>,
    pub last_sim_elapsed_secs: f32,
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
    pub fn load_from_saved_states(&mut self, states: Vec<SavedSectorState>) -> f32 {
        self.sectors.clear();
        let mut max_id = 0u64;
        let mut max_elapsed = 0.0_f32;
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
            .filter(|r| r.raider_power > 0.0 && r.target_hub_id > 0)
            .map(|r| SavedOffscreenRaid {
                sector: r.sector,
                target_hub_id: r.target_hub_id,
                raider_power: r.raider_power,
                initial_raider_power: r.initial_raider_power.max(r.raider_power),
                remaining_raiders: r.remaining_raiders.max(1),
                low_hp_alerted: r.low_hp_alerted,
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
            .filter(|r| r.raider_power > 0.0 && r.target_hub_id > 0)
            .map(|r| ActiveOffscreenRaid {
                sector: r.sector,
                target_hub_id: r.target_hub_id,
                raider_power: r.raider_power,
                initial_raider_power: r.initial_raider_power.max(r.raider_power),
                remaining_raiders: r.remaining_raiders.max(1),
                alert_cooldown: 10.0,
                low_hp_alerted: r.low_hp_alerted,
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

/// High-frequency tick accumulators & cooldown timers isolated from strategic resources
/// (`SectorRegistry`, `SectorRaidState`, `EmpireOverviewCache`) so 60 Hz ticks do not trigger
/// spurious `is_changed()` notifications on gameplay state.
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct SimClockTimers {
    pub sim_elapsed_secs: f32,
    pub background_prod_accumulator: f32,
    pub offscreen_raid_step_accumulator: f32,
    pub bottleneck_alert_cooldown: f32,
    pub overview_refresh_timer: f32,
}

/// Counts how many simulation `FixedUpdate` ticks have elapsed.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct SimTickCounter {
    pub ticks: u64,
}

/// Per-tick 2D uniform spatial hash index of all live, targetable [`crate::Combatant`] entities.
#[derive(Resource, Debug, Default, Clone)]
pub struct SpatialIndex {
    pub grid: SpatialGrid<Entity>,
}

impl SpatialIndex {
    pub fn clear(&mut self) {
        self.grid.clear();
    }

    pub fn insert(&mut self, entity: Entity, pos: Vec2, radius: f32) {
        self.grid.insert(entity, from_bevy_vec2(pos), radius);
    }

    pub fn query_radius(&self, center: Vec2, radius: f32, out: &mut Vec<Entity>) {
        self.grid.query_radius(from_bevy_vec2(center), radius, out);
    }

    pub fn query_segment(&self, start: Vec2, end: Vec2, padding: f32, out: &mut Vec<Entity>) {
        self.grid
            .query_segment(from_bevy_vec2(start), from_bevy_vec2(end), padding, out);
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
