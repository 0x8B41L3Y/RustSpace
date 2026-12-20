use bevy::prelude::*;
use domain::config::{
    ALIEN_BASE_DAMAGE, ALIEN_DETECTION_RANGE, ALIEN_INITIAL_COUNT, ALIEN_MAX_JUGGERNAUT_COUNT,
    ALIEN_RESPAWN_DELAY_MS, ALIEN_SHOOT_DELAY_MS, AUTO_REPAIR_DELAY_MS, AUTO_REPAIR_HP_REGEN_RATE,
    AUTO_REPAIR_SHIELD_REGEN_RATE, BASE_PLAYER_DAMAGE, BASE_SAFE_ZONE, EMP_COOLDOWN_MS, EMP_RADIUS,
    EMP_SHIELD_STRIP_RATIO, LASER_SPEED, MICRO_WARP_DASH_COOLDOWN_MS, MICRO_WARP_DASH_DISTANCE,
    MICRO_WARP_DASH_DURATION_MS, PLAYER_BASE_MOVEMENT_SPEED, PLAYER_SHOOT_DELAY_MS,
    ROCKET_COOLDOWN_MS, ROCKET_DAMAGE, ROCKET_HIT_RADIUS, ROCKET_LIFETIME_SECS, ROCKET_SPEED,
    ROCKET_TURN_RATE_RAD_PER_SEC, SHOOTING_RANGE, WORLD_BOUNDS,
};
use domain::models::{Position, Rect, WorldBounds};
use domain::sector::SectorId;
use domain::spatial::SpatialGrid;

use crate::from_bevy_vec2;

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

/// High-frequency tick accumulators & cooldown timers isolated from strategic resources
/// (`SectorRegistry`, `SectorRaidState`, `EmpireOverviewCache`) so 60 Hz ticks do not trigger
/// spurious `is_changed()` notifications on gameplay state.
#[derive(Resource, Debug, Default, Clone, Reflect)]
#[reflect(Resource)]
pub struct SimClockTimers {
    pub sim_elapsed_secs: f64,
    pub background_prod_accumulator: f32,
    pub raid_threat_accumulator: f32,
    pub offscreen_raid_step_accumulator: f32,
    pub sweep_reinforce_accumulator: f32,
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
