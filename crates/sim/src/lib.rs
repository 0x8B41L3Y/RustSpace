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
    AbilityCooldowns, AimState, Alien, AlienWander, BaseSafeZone, DashState, FireCooldown, Health,
    HomingRocket, LaserProjectile, LastHitTime, Player, Position2D, Shield, SniperTelegraph,
    StatusEffects,
};
pub use messages::{
    AlienDestroyedMessage, AlienHitMessage, ChainLightningMessage, DevCommandMessage,
    EmpBurstMessage, MortarExplodedMessage, PlayerDashMessage, PlayerDestroyedMessage,
    PlayerHitMessage, PlayerShotMessage, PurchaseAmmoPackMessage, PurchaseItemMessage,
    PurchaseReactorMessage, RailgunFiredMessage, RocketExplodedMessage, ShieldDrainMessage,
    ThornsArcMessage, ToggleEquipMessage, UpgradeItemMessage,
};
pub use resources::{
    AmmoStock, NextAlienId, PendingAlienRespawns, PlayerInput, PlayerLoadout, PlayerProgression,
    SimPaused, SimRng, SimTickCounter, WorldConfig,
};
pub use systems::SimSet;

/// Fixed simulation timestep rate (60 Hz).
pub const SIM_FIXED_HZ: f64 = 60.0;

/// Top-level simulation plugin registered by both headless tests and the `app` shell.
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(SIM_FIXED_HZ))
            .init_resource::<SimPaused>()
            .init_resource::<PlayerInput>()
            .init_resource::<PlayerLoadout>()
            .init_resource::<PlayerProgression>()
            .init_resource::<AmmoStock>()
            .init_resource::<WorldConfig>()
            .init_resource::<SimRng>()
            .init_resource::<NextAlienId>()
            .init_resource::<PendingAlienRespawns>()
            .init_resource::<SimTickCounter>()
            // Register reflected types for Bevy Remote Protocol (BRP) inspection
            .register_type::<Player>()
            .register_type::<Alien>()
            .register_type::<BaseSafeZone>()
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
            .register_type::<AlienWander>()
            .register_type::<SimPaused>()
            .register_type::<PlayerInput>()
            .register_type::<PlayerLoadout>()
            .register_type::<PlayerProgression>()
            .register_type::<AmmoStock>()
            .register_type::<WorldConfig>()
            .register_type::<SimRng>()
            .register_type::<NextAlienId>()
            .register_type::<PendingAlienRespawns>()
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
            .add_message::<ToggleEquipMessage>()
            .add_message::<UpgradeItemMessage>()
            .add_message::<DevCommandMessage>()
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
            .add_systems(Update, systems::process_economy_and_loadout_system)
            .add_systems(
                FixedUpdate,
                (
                    systems::increment_sim_tick
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Input),
                    systems::player_movement_and_dash_system
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Movement),
                    systems::player_aiming_system
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Aiming),
                    systems::player_weapons_and_abilities_system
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
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Ai),
                    (
                        systems::alien_destruction_system,
                        systems::player_death_and_respawn_system,
                    )
                        .chain()
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Combat),
                    systems::player_auto_repair_system
                        .run_if(systems::sim_is_playing)
                        .in_set(SimSet::Repair),
                    (
                        systems::alien_respawn_system,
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
