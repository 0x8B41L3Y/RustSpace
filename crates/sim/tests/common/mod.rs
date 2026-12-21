//! Shared headless simulation test scaffolding for `crates/sim` integration tests.

use std::time::Duration;

use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings, SingleThreadedExecutor};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use domain::sector::SectorId;
use sim::{
    ActiveSector, Alien, JumpGate, Player, PlayerInput, Position2D, SIM_FIXED_HZ, SimPlugin,
};

/// Builds a deterministic headless simulation `App` with Bevy 0.20 schedule
/// ambiguity detection (`LogLevel::Error`) and fixed-update shuffling enabled.
pub fn build_headless_sim_app(shuffle_seed: u64) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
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

    app.update();
    app
}

/// Advances the headless simulation by `ticks` fixed frames (each `1/60s`).
pub fn step_ticks(app: &mut App, ticks: usize) {
    for _ in 0..ticks {
        app.update();
    }
}

/// Despawns every live [`Alien`] entity in the active sector.
pub fn clear_all_aliens(app: &mut App) {
    let entities: Vec<Entity> = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Alien>>();
        q.iter(app.world()).collect()
    };
    for e in entities {
        app.world_mut().despawn(e);
    }
}

/// Moves the player onto the jump gate targeting `destination` and triggers a jump.
pub fn warp_to_sector(app: &mut App, destination: SectorId) {
    let gate_pos = {
        let mut q = app.world_mut().query::<(&Position2D, &JumpGate)>();
        q.iter(app.world())
            .find(|(_, g)| g.destination == destination)
            .unwrap_or_else(|| {
                panic!(
                    "Current sector {:?} must have a jump gate to {:?}",
                    app.world().resource::<ActiveSector>().current,
                    destination
                )
            })
            .0
            .0
    };
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Position2D, With<Player>>();
        q.single_mut(app.world_mut()).expect("player must exist").0 = gate_pos;
    }
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = true;
    step_ticks(app, 2);
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .jump_gate_pressed = false;
    assert_eq!(app.world().resource::<ActiveSector>().current, destination);
}
