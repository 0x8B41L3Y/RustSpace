//! Bottom-right live tactical minimap overlay backed by a reusable UI blip pool.
//!
//! Features live `-`/`+` resizing across 4 2:1 presets, a live camera viewport frame,
//! and Tactical Command click/drag-to-pan.

mod blips;
mod spawn;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use sim::{
    Alien, AlienDefenseTurret, AmbientShip, AsteroidNode, Boss, BossShieldPylon, DefenseTurret,
    FleetUnit, JumpGate, LootPickup, MiningBot, MiningHub, OutpostFactory, Player, Position2D,
    StrongholdCore, StrongholdShieldPylon, WarpCore,
};

pub(super) use blips::update_minimap;
pub(super) use spawn::{minimap_click_to_pan_system, spawn_minimap};

#[derive(Component)]
pub(super) struct MinimapContainer;

#[derive(Component)]
pub(super) struct MinimapSafeZoneBox;

#[derive(Component)]
pub(super) struct MinimapViewportBox;

#[derive(Component)]
pub(super) struct MinimapPlayerDot;

#[derive(Component)]
pub(super) struct MinimapWaypointMarker;

#[derive(Component)]
pub(super) struct MinimapWaypointLine;

/// Marker on the compact `-` / `+` minimap corner buttons (`false` = shrink, `true` = grow).
#[derive(Component, Clone, Copy)]
pub(super) struct MinimapResizeButton(pub bool);

#[derive(Component, Clone, Copy)]
pub(super) struct MinimapResizeButtonText(pub bool);

/// Reusable pooled UI blip slot inside [`MinimapContainer`].
#[derive(Component)]
pub(super) struct MinimapBlipSlot;

/// Pool of reusable minimap blip UI entities (grown on demand, hidden via `Display::None` when unused).
#[derive(Resource, Default)]
pub(super) struct MinimapBlipPool {
    slots: Vec<Entity>,
}

/// Tracks whether the player is actively click-dragging inside the minimap to pan the tactical camera
/// or suppressing world clicks until LMB release after pressing a minimap resize button.
#[derive(Resource, Default)]
pub struct MinimapPanState {
    pub active: bool,
    pub suppress_world_click_until_lmb_release: bool,
}

impl MinimapPanState {
    /// Cancels any active minimap drag (e.g., on `Tab` mode switch, save import, or reset).
    pub fn cancel(&mut self) {
        self.active = false;
        self.suppress_world_click_until_lmb_release = false;
    }

    /// Returns `true` when minimap interaction should block world clicks/weapons/marquees.
    #[must_use]
    pub const fn blocks_world(&self) -> bool {
        self.active || self.suppress_world_click_until_lmb_release
    }
}

#[derive(Clone, Copy)]
pub(super) struct BlipSpec {
    left: f32,
    bottom: f32,
    size: f32,
    bg: Color,
    border_px: f32,
    border_color: Color,
    square: bool,
}

#[derive(SystemParam)]
pub(super) struct MinimapWorldQueries<'w, 's> {
    player_q: Query<'w, 's, &'static Position2D, With<Player>>,
    alien_q: Query<'w, 's, (&'static Alien, &'static Position2D)>,
    boss_q: Query<'w, 's, &'static Position2D, With<Boss>>,
    pylon_q: Query<'w, 's, &'static Position2D, With<BossShieldPylon>>,
    sh_core_q: Query<'w, 's, &'static Position2D, With<StrongholdCore>>,
    sh_pylon_q: Query<'w, 's, &'static Position2D, With<StrongholdShieldPylon>>,
    sh_turret_q: Query<'w, 's, &'static Position2D, With<AlienDefenseTurret>>,
    fleet_q: Query<'w, 's, (&'static FleetUnit, &'static Position2D)>,
    core_q: Query<'w, 's, &'static Position2D, With<WarpCore>>,
    turret_q: Query<'w, 's, &'static Position2D, With<DefenseTurret>>,
    hub_q: Query<'w, 's, &'static Position2D, With<MiningHub>>,
    factory_q: Query<'w, 's, (&'static OutpostFactory, &'static Position2D)>,
    bot_q: Query<'w, 's, &'static Position2D, With<MiningBot>>,
    asteroid_q: Query<'w, 's, (&'static AsteroidNode, &'static Position2D)>,
    ambient_q: Query<'w, 's, (&'static AmbientShip, &'static Position2D)>,
    gate_q: Query<'w, 's, &'static Position2D, With<JumpGate>>,
    loot_q: Query<'w, 's, (&'static LootPickup, &'static Position2D)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::settings::{DisplaySettings, MinimapSize};
    use sim::{PlayerInput, SimPlugin};

    use crate::audio::UiSoundEvent;
    use crate::camera::LiveCameraState;
    use crate::input::{ControlMode, FleetSelection};
    use crate::save_io::{SaveRuntimeState, SaveUiCommand};
    use crate::settings::AppSettings;
    use crate::ui::GameUiPlugin;

    #[test]
    fn ui_and_minimap_systems_initialize_and_step_without_query_conflicts() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, SimPlugin, GameUiPlugin))
            .insert_resource(AppSettings(DisplaySettings::default()))
            .init_resource::<ControlMode>()
            .init_resource::<FleetSelection>()
            .insert_resource(LiveCameraState::from_pilot_zoom(1.0))
            .init_resource::<SaveRuntimeState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<UiSoundEvent>()
            .add_message::<SaveUiCommand>();

        // First update runs Startup + Update, catching any B0001 query conflict immediately.
        app.update();

        // Mutate minimap size, HUD visibility & active autopilot waypoint and step again.
        {
            let mut settings = app.world_mut().resource_mut::<AppSettings>();
            settings.hud.minimap_size = MinimapSize::Large;
            settings.hud.show_ship_bars = false;
            settings.hud.show_controls_button = false;
        }
        app.world_mut()
            .resource_mut::<PlayerInput>()
            .autopilot_target = Some(Vec2::new(2400.0, 1200.0));
        app.update();

        let container_node = app
            .world_mut()
            .query_filtered::<&Node, With<MinimapContainer>>()
            .single(app.world())
            .expect("minimap container spawned");
        assert_eq!(container_node.width, Val::Px(300.0));
        assert_eq!(container_node.height, Val::Px(150.0));

        let marker_node = app
            .world_mut()
            .query_filtered::<&Node, With<MinimapWaypointMarker>>()
            .single(app.world())
            .expect("waypoint marker spawned");
        assert_eq!(marker_node.display, Display::Flex);
    }

    #[test]
    fn minimap_pan_state_cancel_clears_drag_and_resize_latch() {
        let mut pan = MinimapPanState {
            active: true,
            suppress_world_click_until_lmb_release: true,
        };
        assert!(pan.blocks_world());

        pan.cancel();
        assert!(!pan.active);
        assert!(!pan.suppress_world_click_until_lmb_release);
        assert!(!pan.blocks_world());

        pan.suppress_world_click_until_lmb_release = true;
        assert!(pan.blocks_world());
    }
}
