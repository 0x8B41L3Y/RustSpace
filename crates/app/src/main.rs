//! Thin Bevy 0.20.1 application shell.
//!
//! Responsible ONLY for windowing, cameras, sprites, 2D materials/bloom, particle visuals,
//! audio, UI overlays, and mapping raw OS input into `sim` intents.

use bevy::prelude::*;
use bevy::remote::{RemotePlugin, http::RemoteHttpPlugin};
use sim::SimPlugin;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Spacegame".to_string(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((RemotePlugin::default(), RemoteHttpPlugin::default()))
        .add_plugins(SimPlugin)
        .add_systems(Startup, setup_camera)
        .run();
}

fn setup_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}
