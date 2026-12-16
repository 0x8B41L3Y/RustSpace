use bevy::prelude::*;
use domain::config::{
    PLAYER_BASE_REACTOR_POWER_MW, ROCKET_DEFAULT_COUNT, ROCKET_MAX_CAPACITY, default_ammo_capacity,
    default_ammo_quantity, shield_modulator_def, weapon_emitter_def,
};
use domain::equipment::{
    calculate_effective_max_shield, calculate_equipment_bonuses, can_equip_item,
};
use domain::fleet::hull_command_capacity;
use domain::models::{
    AmmoPackKind, CalculatedStats, InventoryItem, LaserAmmoType, ShieldModulatorDef,
    ShieldModulatorId, WeaponEmitterDef, WeaponEmitterId,
};
use domain::progression::{
    HullAndPerkStats, ShipHullDef, ShipHullId, ShipSystemUpgrades,
    calculate_effective_ammo_capacities, calculate_hull_and_perk_stats, calculate_tractor_params,
    ship_hull_def,
};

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
