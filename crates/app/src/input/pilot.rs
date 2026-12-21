//! Pilot-mode controls: mode toggle (`Tab`) and OS keyboard/mouse to `sim::PlayerInput` bridging.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use domain::config::weapon_emitter_def;
use domain::equipment::next_unlocked_weapon_emitter;
use domain::models::LaserAmmoType;
use domain::quests::UiMilestoneKind;
use sim::{
    CycleWeaponEmitterMessage, Player, PlayerInput, PlayerLoadout, Position2D,
    ToggleAutoRocketCpuMessage, UiMilestoneMessage,
};

use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{ActiveModal, MinimapPanState, UiBlockQuery, UiState, ui_blocks_world_input};

use super::{ControlMode, toggle_control_mode};

#[derive(bevy::ecs::system::SystemParam)]
pub struct ToggleModeMessages<'w> {
    sound_msgs: MessageWriter<'w, UiSoundEvent>,
    toast_msgs: MessageWriter<'w, UiToastMessage>,
    milestone_msgs: MessageWriter<'w, UiMilestoneMessage>,
}

/// Handles `Tab` keybind to toggle between `Pilot` and `TacticalCommand` when no modal is open.
pub fn toggle_control_mode_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut mode: ResMut<ControlMode>,
    mut live_cam: ResMut<LiveCameraState>,
    mut minimap_pan: ResMut<MinimapPanState>,
    player_q: Query<&Position2D, With<Player>>,
    mut msgs: ToggleModeMessages,
) {
    if ui_state.active_modal != ActiveModal::None {
        return;
    }

    if keys.just_pressed(KeyCode::Tab) {
        let player_pos = player_q.single().ok().map(|p| p.0);
        toggle_control_mode(
            &mut mode,
            &mut live_cam,
            &mut minimap_pan,
            &mut ui_state,
            player_pos,
            &mut msgs.sound_msgs,
            &mut msgs.toast_msgs,
        );
        if *mode == ControlMode::TacticalCommand {
            msgs.milestone_msgs
                .write(UiMilestoneMessage(UiMilestoneKind::TacticalViewOpened));
        }
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct BridgeInputResources<'w> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse_buttons: Res<'w, ButtonInput<MouseButton>>,
    control_mode: Res<'w, ControlMode>,
    ui_state: Res<'w, UiState>,
    minimap_pan: Res<'w, MinimapPanState>,
    loadout: Res<'w, PlayerLoadout>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct BridgeInputMessages<'w> {
    cycle_emitter_msgs: MessageWriter<'w, CycleWeaponEmitterMessage>,
    toggle_auto_rocket_msgs: MessageWriter<'w, ToggleAutoRocketCpuMessage>,
    milestone_msgs: MessageWriter<'w, UiMilestoneMessage>,
    toast_msgs: MessageWriter<'w, UiToastMessage>,
    sound_msgs: MessageWriter<'w, UiSoundEvent>,
}

/// Maps raw OS keyboard/mouse state into `sim::PlayerInput`, respecting UI blocks and `ControlMode`.
pub fn bridge_os_input(
    res: BridgeInputResources,
    ui_hovered: UiBlockQuery,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut player_input: ResMut<PlayerInput>,
    msgs: BridgeInputMessages,
) {
    let BridgeInputResources {
        keys,
        mouse_buttons,
        control_mode,
        ui_state,
        minimap_pan,
        loadout,
    } = res;
    let BridgeInputMessages {
        mut cycle_emitter_msgs,
        mut toggle_auto_rocket_msgs,
        mut milestone_msgs,
        mut toast_msgs,
        mut sound_msgs,
    } = msgs;
    // Always keep aim_world_pos synced to cursor for world hover/reticle/tactical queries
    if let (Ok(window), Ok((camera, cam_transform))) = (window_q.single(), camera_q.single())
        && let Some(cursor_pos) = window.cursor_position()
        && let Ok(world_pos) = camera.viewport_to_world_2d(cam_transform, cursor_pos)
    {
        player_input.aim_world_pos = world_pos;
    }

    // Elemental Ammo selection: 1–5 (Pilot mode only, and never while any modal is open)
    if *control_mode == ControlMode::Pilot && ui_state.active_modal == ActiveModal::None {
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
        player_input.autopilot_suspended = true;
        return;
    }

    player_input.autopilot_suspended = false;
    let blocked_by_ui = ui_blocks_world_input(&ui_state, &ui_hovered) || minimap_pan.blocks_world();

    // In-flight Weapon Emitter hot-swap: Q (Pilot mode only; Q in Tactical assigns Sector Sweep)
    if !blocked_by_ui && keys.just_pressed(KeyCode::KeyQ) {
        if loadout.unlocked_weapon_emitters.len() > 1 {
            let next = next_unlocked_weapon_emitter(
                loadout.active_weapon_emitter,
                &loadout.unlocked_weapon_emitters,
            );
            cycle_emitter_msgs.write(CycleWeaponEmitterMessage);
            toast_msgs.write(UiToastMessage {
                kind: ToastKind::Info,
                text: format!("Weapon Emitter: {}", weapon_emitter_def(next).name),
            });
            sound_msgs.write(UiSoundEvent::Click);
        } else {
            toast_msgs.write(UiToastMessage {
                kind: ToastKind::Info,
                text: "Only Pulse Emitter unlocked (Unlock more in Shop [B])".to_string(),
            });
        }
    }

    // In-flight Auto-Rocket CPU toggle: R (Pilot mode only, when unlocked)
    if !blocked_by_ui && keys.just_pressed(KeyCode::KeyR) && loadout.auto_rocket_cpu_unlocked {
        let next_enabled = !loadout.auto_rocket_cpu_enabled;
        toggle_auto_rocket_msgs.write(ToggleAutoRocketCpuMessage);
        toast_msgs.write(UiToastMessage {
            kind: ToastKind::Info,
            text: if next_enabled {
                "Auto-Rocket CPU: ON".to_string()
            } else {
                "Auto-Rocket CPU: OFF".to_string()
            },
        });
        sound_msgs.write(UiSoundEvent::Click);
    }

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
        milestone_msgs.write(UiMilestoneMessage(
            UiMilestoneKind::JumpGateApproachedOrUsed,
        ));
    }
}
