//! Headless Bevy 0.20.1 ECS simulation crate.
//!
//! Contains all gameplay Components, Resources, Messages/Events, States, and Systems.
//! Must remain 100% runnable headless inside `cargo test -p sim` without windowing or GPU rendering.

use bevy::prelude::*;

/// Top-level simulation plugin registered by both headless tests and the `app` shell.
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SimTickCounter>()
            .add_systems(Update, increment_sim_tick);
    }
}

/// Counts how many simulation `Update` frames have elapsed.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
pub struct SimTickCounter {
    pub ticks: u64,
}

fn increment_sim_tick(mut counter: ResMut<SimTickCounter>) {
    counter.ticks += 1;
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::schedule::{ExecutorKind, LogLevel, ScheduleBuildSettings};
    use bevy::input::InputPlugin;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimePlugin;
    use std::time::Duration;

    /// Builds a minimal headless `App` suitable for multi-frame simulation tests
    /// with Bevy 0.20 schedule randomization enabled.
    fn headless_test_app(shuffle_seed: u64) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TimePlugin, InputPlugin, StatesPlugin))
            .add_plugins(SimPlugin);

        // Randomize unconstrained system ordering to catch missing `.before()`/`.after()` constraints.
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor_kind(ExecutorKind::SingleThreaded);
            schedule.set_build_settings(ScheduleBuildSettings {
                ambiguity_detection: LogLevel::Error,
                shuffle_seed: Some(shuffle_seed),
                ..default()
            });
        });

        app
    }

    #[test]
    fn headless_app_steps_multiple_frames_with_input() {
        let mut app = headless_test_app(0x5EED_0020);

        // Inject synthetic keyboard input and advance time across 10 frames.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);

        for _ in 0..10 {
            app.world_mut()
                .resource_mut::<Time<()>>()
                .advance_by(Duration::from_secs_f64(1.0 / 60.0));
            app.update();
        }

        let counter = app.world().resource::<SimTickCounter>();
        assert_eq!(counter.ticks, 10);
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyW)
        );
    }
}
