//! Control mode (`Pilot` vs. `TacticalCommand`) and OS-to-simulation input bridging.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use bevy::window::PrimaryWindow;
use domain::models::{LaserAmmoType, WeaponArchetype};
use sim::{Player, PlayerInput, Position2D};

use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{ActiveModal, UiState, ui_blocks_world_input};

/// Active camera & control paradigm.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlMode {
    /// Direct flagship flight and weapon aiming (ARPG mode).
    #[default]
    Pilot,
    /// Zoomed-out strategic overview with free camera panning and suppressed flagship weapons (RTS mode).
    TacticalCommand,
}

/// Toggles between `Pilot` and `TacticalCommand`, snapping tactical focus onto the flagship
/// when entering Tactical mode, playing a crisp UI click, and showing a toast.
pub fn toggle_control_mode(
    mode: &mut ControlMode,
    live_cam: &mut LiveCameraState,
    player_pos: Option<Vec2>,
    sound_msgs: &mut MessageWriter<UiSoundEvent>,
    toast_msgs: &mut MessageWriter<UiToastMessage>,
) {
    match *mode {
        ControlMode::Pilot => {
            *mode = ControlMode::TacticalCommand;
            if let Some(pos) = player_pos {
                live_cam.tactical_focus = pos;
            }
            live_cam.is_panning = false;
            toast_msgs.write(UiToastMessage {
                kind: ToastKind::Info,
                text: "Tactical Command View".to_string(),
            });
        }
        ControlMode::TacticalCommand => {
            *mode = ControlMode::Pilot;
            live_cam.is_panning = false;
            toast_msgs.write(UiToastMessage {
                kind: ToastKind::Info,
                text: "Pilot Mode".to_string(),
            });
        }
    }
    sound_msgs.write(UiSoundEvent::Click);
}

/// Handles `Tab` keybind to toggle between `Pilot` and `TacticalCommand` when no modal is open.
pub fn toggle_control_mode_system(
    keys: Res<ButtonInput<KeyCode>>,
    ui_state: Res<UiState>,
    mut mode: ResMut<ControlMode>,
    mut live_cam: ResMut<LiveCameraState>,
    player_q: Query<&Position2D, With<Player>>,
    mut sound_msgs: MessageWriter<UiSoundEvent>,
    mut toast_msgs: MessageWriter<UiToastMessage>,
) {
    if ui_state.active_modal != ActiveModal::None {
        return;
    }

    if keys.just_pressed(KeyCode::Tab) {
        let player_pos = player_q.single().ok().map(|p| p.0);
        toggle_control_mode(
            &mut mode,
            &mut live_cam,
            player_pos,
            &mut sound_msgs,
            &mut toast_msgs,
        );
    }
}

/// Maps raw OS keyboard/mouse state into `sim::PlayerInput`, respecting UI blocks and `ControlMode`.
#[allow(clippy::too_many_arguments)]
pub fn bridge_os_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    control_mode: Res<ControlMode>,
    ui_state: Res<UiState>,
    ui_hovered: Query<(&Hovered, Has<Pressed>), With<UiButton>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut player_input: ResMut<PlayerInput>,
) {
    // Always keep aim_world_pos synced to cursor for world hover/reticle/tactical queries
    if let (Ok(window), Ok((camera, cam_transform))) = (window_q.single(), camera_q.single())
        && let Some(cursor_pos) = window.cursor_position()
        && let Ok(world_pos) = camera.viewport_to_world_2d(cam_transform, cursor_pos)
    {
        player_input.aim_world_pos = world_pos;
    }

    // Elemental Ammo selection: 1–5
    if keys.just_pressed(KeyCode::Digit1) {
        player_input.selected_ammo = LaserAmmoType::Plasma;
    } else if keys.just_pressed(KeyCode::Digit2) {
        player_input.selected_ammo = LaserAmmoType::Cryo;
    } else if keys.just_pressed(KeyCode::Digit3) {
        player_input.selected_ammo = LaserAmmoType::Acid;
    } else if keys.just_pressed(KeyCode::Digit4) {
        player_input.selected_ammo = LaserAmmoType::Arc;
    } else if keys.just_pressed(KeyCode::Digit5) {
        player_input.selected_ammo = LaserAmmoType::Sab;
    }

    // Quick-test weapon archetype hotkeys: F1–F4 (press same key again or F5 to reset to loadout)
    let hotkey_archetype = if keys.just_pressed(KeyCode::F1) {
        Some(WeaponArchetype::Pulse)
    } else if keys.just_pressed(KeyCode::F2) {
        Some(WeaponArchetype::Flak)
    } else if keys.just_pressed(KeyCode::F3) {
        Some(WeaponArchetype::Railgun)
    } else if keys.just_pressed(KeyCode::F4) {
        Some(WeaponArchetype::Mortar)
    } else {
        None
    };
    if let Some(arch) = hotkey_archetype {
        player_input.weapon_archetype_override =
            if player_input.weapon_archetype_override == Some(arch) {
                None
            } else {
                Some(arch)
            };
    } else if keys.just_pressed(KeyCode::F5) {
        player_input.weapon_archetype_override = None;
    }

    // In TacticalCommand mode, suppress flagship movement and weapon/ability firing so
    // WASD pans the tactical camera and LMB/RMB remain free for RTS selection & commands.
    if *control_mode == ControlMode::TacticalCommand {
        player_input.move_axis = Vec2::ZERO;
        player_input.fire_primary = false;
        player_input.launch_rockets_pressed = false;
        player_input.dash_pressed = false;
        player_input.emp_pressed = false;
        player_input.jump_gate_pressed = false;
        return;
    }

    let blocked_by_ui = ui_blocks_world_input(&ui_state, &ui_hovered);

    let up = keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp);
    let down = keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown);
    let left = keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft);
    let right = keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight);

    player_input.move_axis = if blocked_by_ui {
        Vec2::ZERO
    } else {
        Vec2::new(
            (i8::from(right) - i8::from(left)) as f32,
            (i8::from(up) - i8::from(down)) as f32,
        )
    };

    // Primary fire: Left Mouse Button only (suppressed when hovering/clicking UI or modal open)
    player_input.fire_primary = !blocked_by_ui && mouse_buttons.pressed(MouseButton::Left);

    // Homing Rocket Salvo: Spacebar, Right-Click, or F (suppressed when UI blocks input)
    if !blocked_by_ui
        && (keys.just_pressed(KeyCode::Space)
            || mouse_buttons.just_pressed(MouseButton::Right)
            || keys.just_pressed(KeyCode::KeyF))
    {
        player_input.launch_rockets_pressed = true;
    }

    // Micro-Warp Dash: Shift
    if !blocked_by_ui
        && (keys.just_pressed(KeyCode::ShiftLeft) || keys.just_pressed(KeyCode::ShiftRight))
    {
        player_input.dash_pressed = true;
    }

    // EMP Shockwave: E
    if !blocked_by_ui && keys.just_pressed(KeyCode::KeyE) {
        player_input.emp_pressed = true;
    }

    // Jump Gate Activation: J
    if !blocked_by_ui && keys.just_pressed(KeyCode::KeyJ) {
        player_input.jump_gate_pressed = true;
    }
}
