//! Thin Bevy 0.20.1 application shell for Spacegame.
//!
//! Responsible ONLY for windowing, HDR Bloom camera, procedural neon vector meshes,
//! starfield, Gizmos overlays, transient combat VFX, audio, UI, and mapping raw OS input
//! into `sim::PlayerInput`.

mod audio;
mod backdrop;
mod boss_visuals;
mod camera;
mod gizmos;
mod input;
mod meshes;
mod save_io;
mod settings;
mod shaders;
mod stronghold_visuals;
mod ui;
mod vfx;
mod visuals;

use bevy::prelude::*;
use bevy::remote::{RemotePlugin, http::RemoteHttpPlugin};
use bevy::window::WindowResolution;
use sim::{SimPlugin, SimUpdateSet};

use camera::LiveCameraState;
use input::{ControlMode, FleetSelection};
use settings::{DisplaySettingsPlugin, load_settings, present_mode_for};
use ui::GameUiPlugin;
use vfx::CombatVfxPlugin;

/// Explicit cross-plugin `Update` execution order preventing camera/cursor/VFX jitter.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppSet {
    Input,
    Camera,
    VisualSync,
    Vfx,
    Audio,
    Ui,
}

fn main() {
    let initial_settings = load_settings();

    App::new()
        .insert_resource(ClearColor(Color::srgb(0.015, 0.02, 0.05)))
        .init_resource::<ControlMode>()
        .init_resource::<FleetSelection>()
        .insert_resource(LiveCameraState::from_pilot_zoom(
            initial_settings.camera_zoom,
        ))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Spacegame — Bevy 0.20 HDR".to_string(),
                resolution: WindowResolution::new(1600, 900),
                present_mode: present_mode_for(initial_settings.fps_limit),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((RemotePlugin::default(), RemoteHttpPlugin::default()))
        .configure_sets(
            Update,
            (
                AppSet::Input,
                SimUpdateSet,
                AppSet::Camera,
                AppSet::VisualSync,
                AppSet::Vfx,
                AppSet::Ui,
                AppSet::Audio,
            )
                .chain(),
        )
        .add_plugins((
            SimPlugin,
            DisplaySettingsPlugin {
                initial: initial_settings,
            },
            shaders::CustomShadersPlugin,
            audio::ProceduralAudioPlugin,
            CombatVfxPlugin,
            save_io::SavePersistencePlugin,
            GameUiPlugin,
        ))
        .add_systems(
            Startup,
            (
                camera::setup_camera,
                visuals::init_vector_assets,
                boss_visuals::init_boss_vector_assets,
                stronghold_visuals::init_stronghold_vector_assets,
                backdrop::spawn_parallax_starfield,
                backdrop::spawn_initial_sector_backdrop,
            ),
        )
        .add_systems(
            Update,
            (
                (
                    input::toggle_control_mode_system,
                    input::bridge_os_input,
                    input::tactical_rts_input_system,
                )
                    .chain()
                    .in_set(AppSet::Input),
                (
                    camera::handle_camera_zoom_and_pan_system,
                    camera::update_camera_transform_system,
                )
                    .chain()
                    .in_set(AppSet::Camera),
                (
                    backdrop::update_parallax_starfield,
                    backdrop::rebuild_backdrop_on_sector_change,
                    backdrop::animate_sector_backdrops.run_if(sim::systems::sim_is_playing),
                    (
                        visuals::attach_player_visuals,
                        visuals::swap_player_hull_visuals_on_change,
                        visuals::attach_alien_visuals,
                        boss_visuals::attach_boss_and_pylon_visuals,
                        stronghold_visuals::attach_stronghold_visuals,
                        visuals::attach_fleet_unit_visuals,
                        visuals::attach_warp_core_visuals,
                        visuals::attach_turret_visuals,
                        visuals::attach_asteroid_visuals,
                        visuals::attach_mining_hub_visuals,
                        visuals::attach_mining_bot_visuals,
                        visuals::attach_factory_visuals,
                        visuals::attach_mine_visuals,
                        visuals::attach_ambient_ship_visuals,
                        visuals::attach_projectile_visuals,
                        visuals::attach_rocket_visuals,
                        visuals::attach_jump_gate_visuals,
                        visuals::attach_loot_visuals,
                        visuals::spawn_npc_nameplates,
                    ),
                    visuals::sync_player_orientation_and_thrusters
                        .run_if(sim::systems::sim_is_playing),
                    visuals::attach_wing_bank_trackers_system,
                    visuals::update_articulated_turrets_system,
                    visuals::update_counter_spin_rings_system,
                    visuals::update_wing_banking_system,
                    visuals::update_engine_flame_cones_system,
                    visuals::animate_gates_and_loot_visuals.run_if(sim::systems::sim_is_playing),
                    visuals::animate_mines_and_weavers.run_if(sim::systems::sim_is_playing),
                    visuals::sync_npc_nameplates,
                    vfx::sync_ambient_light_pools_system,
                    visuals::update_alien_materials_and_hit_flash
                        .run_if(sim::systems::sim_is_playing),
                    boss_visuals::animate_boss_and_pylons_and_hit_flash
                        .run_if(sim::systems::sim_is_playing),
                    (
                        backdrop::draw_sector_grid_gizmos,
                        gizmos::draw_world_gizmos,
                        boss_visuals::draw_boss_and_telegraph_gizmos,
                        stronghold_visuals::animate_stronghold_and_draw_gizmos,
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(AppSet::VisualSync),
            ),
        )
        .run();
}
