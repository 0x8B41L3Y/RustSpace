//! Camera setup, decoupled live zoom (`Pilot` vs. `TacticalCommand`), tactical panning, and screen shake.

use bevy::camera::{Hdr, ScalingMode};
use bevy::input::mouse::{MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use domain::config::PLAYER_SPAWN_POSITION;
use sim::{Player, Position2D, SectorChangedMessage, SimPaused, WorldConfig, to_bevy_vec2};

use crate::input::ControlMode;
use crate::settings::{AppSettings, CAMERA_VIEWPORT_HEIGHT, bloom_for_preset};
use crate::ui::{ActiveModal, UiBlockQuery, UiState, ui_blocks_world_input};

pub const PILOT_ZOOM_MIN: f32 = 0.65;
pub const PILOT_ZOOM_MAX: f32 = 1.60;
pub const TACTICAL_ZOOM_DEFAULT: f32 = 2.10;
pub const TACTICAL_ZOOM_MIN: f32 = 1.20;
pub const TACTICAL_ZOOM_MAX: f32 = 3.20;
const TACTICAL_KEY_PAN_SPEED: f32 = 850.0;

/// Global camera shake intensity resource (decayed smoothly in `update_camera_transform_system`).
#[derive(Resource, Default)]
pub struct CameraShake {
    pub intensity: f32,
}

/// Live camera state decoupled from persisted `AppSettings.camera_zoom` so scrolling never triggers disk writes.
#[derive(Resource, Debug, Clone)]
pub struct LiveCameraState {
    pub pilot_zoom: f32,
    pub tactical_zoom: f32,
    pub tactical_focus: Vec2,
    pub is_panning: bool,
}

impl LiveCameraState {
    #[must_use]
    pub fn from_pilot_zoom(pilot_zoom: f32) -> Self {
        Self {
            pilot_zoom: pilot_zoom.clamp(PILOT_ZOOM_MIN, PILOT_ZOOM_MAX),
            tactical_zoom: TACTICAL_ZOOM_DEFAULT,
            tactical_focus: to_bevy_vec2(PLAYER_SPAWN_POSITION),
            is_panning: false,
        }
    }
}

/// Spawns the HDR Bloom `Camera2d` centered on the player's initial spawn position.
pub fn setup_camera(
    mut commands: Commands,
    settings: Res<AppSettings>,
    live_cam: Res<LiveCameraState>,
) {
    let spawn = to_bevy_vec2(PLAYER_SPAWN_POSITION);
    let projection = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::FixedVertical {
            viewport_height: CAMERA_VIEWPORT_HEIGHT,
        },
        scale: live_cam.pilot_zoom,
        ..OrthographicProjection::default_2d()
    });
    let mut cam = commands.spawn((
        Camera2d,
        Hdr,
        projection,
        Transform::from_xyz(spawn.x, spawn.y, 0.0),
    ));
    if let Some(bloom) = bloom_for_preset(settings.bloom_preset) {
        cam.insert(bloom);
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct CameraZoomPanInput<'w, 's> {
    time: Res<'w, Time>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse_buttons: Res<'w, ButtonInput<MouseButton>>,
    wheel_msgs: MessageReader<'w, 's, MouseWheel>,
    motion_msgs: MessageReader<'w, 's, MouseMotion>,
}

/// Handles mouse-wheel zoom (decoupled from disk settings) and Tactical Command panning (`WASD` / Arrows / MMB drag / `C` / `Home`).
pub fn handle_camera_zoom_and_pan_system(
    input: CameraZoomPanInput,
    ui_state: Res<UiState>,
    ui_hovered: UiBlockQuery,
    control_mode: Res<ControlMode>,
    config: Res<WorldConfig>,
    mut live_cam: ResMut<LiveCameraState>,
    player_q: Query<&Position2D, With<Player>>,
) {
    let CameraZoomPanInput {
        time,
        keys,
        mouse_buttons,
        mut wheel_msgs,
        mut motion_msgs,
    } = input;
    if ui_state.active_modal != ActiveModal::None {
        wheel_msgs.clear();
        motion_msgs.clear();
        live_cam.is_panning = false;
        return;
    }

    // 1. Live mouse-wheel zoom (Pilot: 0.65..=1.6, Tactical: 1.2..=3.2), gated on HUD panels
    if ui_blocks_world_input(&ui_state, &ui_hovered) {
        wheel_msgs.clear();
    } else {
        let mut delta_zoom = 0.0_f32;
        for msg in wheel_msgs.read() {
            let step = match msg.unit {
                MouseScrollUnit::Line => -msg.y * 0.08,
                MouseScrollUnit::Pixel => -msg.y * 0.002,
            };
            delta_zoom += step;
        }

        if delta_zoom.abs() > f32::EPSILON {
            match *control_mode {
                ControlMode::Pilot => {
                    live_cam.pilot_zoom =
                        (live_cam.pilot_zoom + delta_zoom).clamp(PILOT_ZOOM_MIN, PILOT_ZOOM_MAX);
                }
                ControlMode::TacticalCommand => {
                    live_cam.tactical_zoom = (live_cam.tactical_zoom + delta_zoom * 1.4)
                        .clamp(TACTICAL_ZOOM_MIN, TACTICAL_ZOOM_MAX);
                }
            }
        }
    }

    // 2. Tactical Command camera panning & recentering
    if *control_mode != ControlMode::TacticalCommand {
        motion_msgs.clear();
        live_cam.is_panning = false;
        return;
    }

    let dt = time.delta_secs();

    // Keyboard pan (WASD / Arrow keys scaled by zoom)
    let up = keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp);
    let down = keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown);
    let left = keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight);
    let pan_axis = Vec2::new(
        (i8::from(right) - i8::from(left)) as f32,
        (i8::from(up) - i8::from(down)) as f32,
    );
    if pan_axis.length_squared() > 0.0 {
        let dir = pan_axis.normalize();
        let zoom = live_cam.tactical_zoom;
        live_cam.tactical_focus += dir * (TACTICAL_KEY_PAN_SPEED * zoom * dt);
    }

    // Middle-mouse drag pan
    let mmb_held = mouse_buttons.pressed(MouseButton::Middle);
    live_cam.is_panning = mmb_held;
    if mmb_held {
        let mut drag = Vec2::ZERO;
        for motion in motion_msgs.read() {
            drag += motion.delta;
        }
        if drag.length_squared() > 0.0 {
            live_cam.tactical_focus.x -= drag.x * live_cam.tactical_zoom;
            live_cam.tactical_focus.y += drag.y * live_cam.tactical_zoom;
        }
    } else {
        motion_msgs.clear();
    }

    // Snap back to flagship on C or Home
    if (keys.just_pressed(KeyCode::KeyC) || keys.just_pressed(KeyCode::Home))
        && let Ok(player_pos) = player_q.single()
    {
        live_cam.tactical_focus = player_pos.0;
    }

    // Clamp tactical focus to active sector world bounds
    let bounds = config.world_bounds();
    live_cam.tactical_focus.x = live_cam.tactical_focus.x.clamp(bounds.min_x, bounds.max_x);
    live_cam.tactical_focus.y = live_cam.tactical_focus.y.clamp(bounds.min_y, bounds.max_y);
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct CameraTransformResources<'w, 's> {
    time: Res<'w, Time>,
    paused: Res<'w, SimPaused>,
    settings: Res<'w, AppSettings>,
    control_mode: Res<'w, ControlMode>,
    live_cam: ResMut<'w, LiveCameraState>,
    shake: ResMut<'w, CameraShake>,
    sector_msgs: MessageReader<'w, 's, SectorChangedMessage>,
}

/// Smoothly updates camera position, zoom scale, sector-warp snaps, and screen shake.
pub fn update_camera_transform_system(
    res: CameraTransformResources,
    mut shake_time: Local<f32>,
    player_q: Query<&Position2D, With<Player>>,
    mut camera_q: Query<(&mut Transform, &mut Projection), With<Camera2d>>,
) {
    let CameraTransformResources {
        time,
        paused,
        settings,
        control_mode,
        mut live_cam,
        mut shake,
        mut sector_msgs,
    } = res;
    let Ok((mut cam_transform, mut projection)) = camera_q.single_mut() else {
        return;
    };

    if let Some(last_warp) = sector_msgs.read().last() {
        cam_transform.translation.x = last_warp.arrival_pos.x;
        cam_transform.translation.y = last_warp.arrival_pos.y;
        live_cam.tactical_focus = last_warp.arrival_pos;
        return;
    }

    let dt = time.delta_secs();
    let target_pos = match *control_mode {
        ControlMode::Pilot => {
            let Ok(player_pos) = player_q.single() else {
                return;
            };
            player_pos.0
        }
        ControlMode::TacticalCommand => live_cam.tactical_focus,
    };

    let follow_rate = match *control_mode {
        ControlMode::Pilot => 10.0,
        ControlMode::TacticalCommand => 16.0,
    };
    let smoothing = 1.0 - (-follow_rate * dt).exp();
    let current = cam_transform.translation.truncate();
    let mut next = current.lerp(target_pos, smoothing);

    if !settings.screen_shake {
        shake.intensity = 0.0;
    } else if !paused.0 && shake.intensity > 0.05 {
        *shake_time += dt;
        let phase = *shake_time * 55.0;
        let damp = if *control_mode == ControlMode::TacticalCommand {
            0.35
        } else {
            1.0
        };
        next.x += phase.sin() * shake.intensity * damp;
        next.y += (phase * 1.37).cos() * shake.intensity * damp;
        shake.intensity = (shake.intensity - dt * 35.0).max(0.0);
    }

    cam_transform.translation.x = next.x;
    cam_transform.translation.y = next.y;

    // Smoothly interpolate orthographic zoom scale toward active mode target zoom
    let target_zoom = match *control_mode {
        ControlMode::Pilot => live_cam.pilot_zoom,
        ControlMode::TacticalCommand => live_cam.tactical_zoom,
    };
    if let Projection::Orthographic(ref mut ortho) = *projection {
        let zoom_smoothing = 1.0 - (-10.0 * dt).exp();
        ortho.scale += (target_zoom - ortho.scale) * zoom_smoothing;
    }
}
