//! Control mode (`Pilot` vs. `TacticalCommand`) and OS-to-simulation input bridging.

use std::collections::HashSet;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use domain::combat::is_destroyed;
use domain::config::weapon_emitter_def;
use domain::defense::{TurretKind, turret_sell_refund};
use domain::equipment::next_unlocked_weapon_emitter;
use domain::fleet::rect_from_drag_points;
use domain::industry::{StructureKind, sector_supports_outposts};
use domain::models::{Faction, LaserAmmoType};
use domain::sector::SectorId;
use sim::{
    ActiveSector, AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage, Combatant,
    CycleWeaponEmitterMessage, DefenseTurret, FleetOrderCommand, FleetStance, FleetUnit,
    FleetUnitDestroyedMessage, Health, IssueFleetOrderMessage, MiningHub, OutpostFactory,
    PlaceOutpostStructureMessage, PlaceTurretMessage, Player, PlayerInput, PlayerLoadout,
    Position2D, SellTurretMessage, SetFleetStanceMessage, ToggleAutoRocketCpuMessage,
    from_bevy_vec2,
};

use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{ActiveModal, MinimapPanState, UiBlockQuery, UiState, ui_blocks_world_input};
use crate::vfx::ExpandingRingVfx;

const DRAG_SELECT_THRESHOLD_PX: f32 = 8.0;
const CLICK_PICK_PADDING_PX: f32 = 14.0;
const CONTROL_GROUP_DOUBLE_TAP_SECS: f64 = 0.38;

/// Persistent RTS selection state, marquee drag box, attack-move cursor arming, and control groups (`1`–`4`).
#[derive(Resource, Debug, Default, Clone)]
pub struct FleetSelection {
    pub selected_unit_ids: Vec<u64>,
    selected_set: HashSet<u64>,
    pub drag_start_world: Option<Vec2>,
    pub drag_current_world: Option<Vec2>,
    pub attack_move_armed: bool,
    pub pending_turret: Option<TurretKind>,
    pub pending_outpost_structure: Option<StructureKind>,
    pub selected_hub_id: Option<u64>,
    pub selected_factory_id: Option<u64>,
    pub control_groups: [Vec<u64>; 4],
    last_group_tap: Option<(usize, f64)>,
}

impl FleetSelection {
    /// Returns `true` when `unit_id` is currently selected (`O(1)` hash lookup).
    #[inline]
    #[must_use]
    pub fn is_selected(&self, unit_id: u64) -> bool {
        self.selected_set.contains(&unit_id)
    }

    /// Returns `true` if any unit is currently selected or bound to a control group.
    #[inline]
    #[must_use]
    pub fn has_any_tracked_units(&self) -> bool {
        !self.selected_unit_ids.is_empty() || self.control_groups.iter().any(|g| !g.is_empty())
    }

    /// Replaces the active selection, keeping `selected_set` synchronized.
    pub fn set_selected(&mut self, ids: Vec<u64>) {
        self.selected_unit_ids.clear();
        self.selected_set.clear();
        for id in ids {
            if self.selected_set.insert(id) {
                self.selected_unit_ids.push(id);
            }
        }
    }

    /// Adds `unit_id` to the active selection if not already present (`O(1)`).
    pub fn add_selected(&mut self, unit_id: u64) {
        if self.selected_set.insert(unit_id) {
            self.selected_unit_ids.push(unit_id);
        }
    }

    /// Toggles `unit_id` membership in the active selection.
    pub fn toggle_selected(&mut self, unit_id: u64) {
        if self.selected_set.remove(&unit_id) {
            self.selected_unit_ids.retain(|&id| id != unit_id);
        } else {
            self.selected_set.insert(unit_id);
            self.selected_unit_ids.push(unit_id);
        }
    }

    /// Clears the active unit selection.
    pub fn clear_selected(&mut self) {
        self.selected_unit_ids.clear();
        self.selected_set.clear();
    }

    /// Returns `true` when an active marquee selection drag exceeds the click threshold.
    #[must_use]
    pub fn active_drag_box(&self) -> Option<(Vec2, Vec2)> {
        let start = self.drag_start_world?;
        let current = self.drag_current_world?;
        if start.distance(current) > DRAG_SELECT_THRESHOLD_PX {
            Some((start, current))
        } else {
            None
        }
    }

    pub fn prune_id(&mut self, unit_id: u64) {
        if self.selected_set.remove(&unit_id) {
            self.selected_unit_ids.retain(|&id| id != unit_id);
        }
        for group in &mut self.control_groups {
            group.retain(|&id| id != unit_id);
        }
    }

    pub fn retain_live_ids(&mut self, live_ids: &HashSet<u64>) {
        if !self.selected_unit_ids.is_empty() {
            self.selected_unit_ids.retain(|id| live_ids.contains(id));
            self.selected_set.retain(|id| live_ids.contains(id));
        }
        for group in &mut self.control_groups {
            if !group.is_empty() {
                group.retain(|id| live_ids.contains(id));
            }
        }
    }
}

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
/// when entering Tactical mode, cancelling any active minimap drag, auto-opening the Outpost
/// Build Bar once on entering Tactical, playing a crisp UI click, and showing a toast.
pub fn toggle_control_mode(
    mode: &mut ControlMode,
    live_cam: &mut LiveCameraState,
    minimap_pan: &mut MinimapPanState,
    ui_state: &mut UiState,
    player_pos: Option<Vec2>,
    sound_msgs: &mut MessageWriter<UiSoundEvent>,
    toast_msgs: &mut MessageWriter<UiToastMessage>,
) {
    minimap_pan.cancel();
    match *mode {
        ControlMode::Pilot => {
            *mode = ControlMode::TacticalCommand;
            if let Some(pos) = player_pos {
                live_cam.tactical_focus = pos;
            }
            live_cam.is_panning = false;
            ui_state.show_outpost_bar = true;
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
#[allow(clippy::too_many_arguments)]
pub fn toggle_control_mode_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut mode: ResMut<ControlMode>,
    mut live_cam: ResMut<LiveCameraState>,
    mut minimap_pan: ResMut<MinimapPanState>,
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
            &mut minimap_pan,
            &mut ui_state,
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
    minimap_pan: Res<MinimapPanState>,
    loadout: Res<PlayerLoadout>,
    ui_hovered: UiBlockQuery,
    window_q: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera2d>>,
    mut player_input: ResMut<PlayerInput>,
    mut cycle_emitter_msgs: MessageWriter<CycleWeaponEmitterMessage>,
    mut toggle_auto_rocket_msgs: MessageWriter<ToggleAutoRocketCpuMessage>,
    mut toast_msgs: MessageWriter<UiToastMessage>,
    mut sound_msgs: MessageWriter<UiSoundEvent>,
) {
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
    }
}

#[derive(SystemParam)]
pub struct RtsInputMessages<'w, 's> {
    fleet_destroyed: MessageReader<'w, 's, FleetUnitDestroyedMessage>,
    order_msgs: MessageWriter<'w, IssueFleetOrderMessage>,
    stance_msgs: MessageWriter<'w, SetFleetStanceMessage>,
    assign_garrison_msgs: MessageWriter<'w, AssignFleetToGarrisonMessage>,
    assign_sweep_msgs: MessageWriter<'w, AssignUnitsToSweepMessage>,
    place_turret_msgs: MessageWriter<'w, PlaceTurretMessage>,
    sell_turret_msgs: MessageWriter<'w, SellTurretMessage>,
    place_outpost_msgs: MessageWriter<'w, PlaceOutpostStructureMessage>,
    toasts: MessageWriter<'w, UiToastMessage>,
    ui_sound: MessageWriter<'w, UiSoundEvent>,
}

type RtsHubQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MiningHub,
        &'static Position2D,
        &'static Combatant,
        &'static Health,
    ),
    (Without<FleetUnit>, Without<OutpostFactory>),
>;

type RtsFactoryQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static OutpostFactory,
        &'static Position2D,
        &'static Combatant,
        &'static Health,
    ),
    (Without<FleetUnit>, Without<MiningHub>),
>;

type RtsTurretQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static DefenseTurret,
        &'static Position2D,
        &'static Combatant,
        &'static Health,
    ),
    (
        Without<FleetUnit>,
        Without<MiningHub>,
        Without<OutpostFactory>,
    ),
>;

type RtsHostileQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Position2D,
        &'static Combatant,
        &'static Health,
    ),
    (
        Without<FleetUnit>,
        Without<MiningHub>,
        Without<OutpostFactory>,
        Without<DefenseTurret>,
    ),
>;

#[derive(SystemParam)]
pub struct RtsWorldQueries<'w, 's> {
    ui_hovered: UiBlockQuery<'w, 's>,
    fleet: Query<
        'w,
        's,
        (
            &'static FleetUnit,
            &'static Position2D,
            &'static Combatant,
            &'static Health,
        ),
    >,
    hubs: RtsHubQuery<'w, 's>,
    factories: RtsFactoryQuery<'w, 's>,
    turrets: RtsTurretQuery<'w, 's>,
    hostiles: RtsHostileQuery<'w, 's>,
}

/// Age-of-Empires RTS selection, context orders, control groups (`Ctrl+1..4` / `1..4`),
/// and Pilot Mode quick stance hotkeys (`Z` / `X` / `V`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn tactical_rts_input_system(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    control_mode: Res<ControlMode>,
    active_sector: Res<ActiveSector>,
    ui_state: Res<UiState>,
    minimap_pan: Res<MinimapPanState>,
    player_input: Res<PlayerInput>,
    mut selection: ResMut<FleetSelection>,
    mut live_cam: ResMut<LiveCameraState>,
    mut msgs: RtsInputMessages,
    queries: RtsWorldQueries,
    mut live_ids_scratch: Local<HashSet<u64>>,
) {
    // Always prune destroyed or missing fleet unit IDs from selection & control groups
    for msg in msgs.fleet_destroyed.read() {
        selection.prune_id(msg.unit_id);
    }
    if selection.has_any_tracked_units() {
        live_ids_scratch.clear();
        for (u, _, _, hp) in &queries.fleet {
            if !is_destroyed(hp.current) {
                live_ids_scratch.insert(u.id);
            }
        }
        selection.retain_live_ids(&live_ids_scratch);
    }

    if let Some(hub_id) = selection.selected_hub_id {
        let hub_alive = queries
            .hubs
            .iter()
            .any(|(h, _, _, hp)| h.structure_id == hub_id && !is_destroyed(hp.current));
        if !hub_alive {
            selection.selected_hub_id = None;
        }
    }
    if let Some(fac_id) = selection.selected_factory_id {
        let fac_alive = queries
            .factories
            .iter()
            .any(|(f, _, _, hp)| f.structure_id == fac_id && !is_destroyed(hp.current));
        if !fac_alive {
            selection.selected_factory_id = None;
        }
    }

    if ui_state.active_modal != ActiveModal::None {
        selection.drag_start_world = None;
        selection.drag_current_world = None;
        selection.attack_move_armed = false;
        selection.pending_turret = None;
        selection.pending_outpost_structure = None;
        return;
    }

    if active_sector.current != SectorId::DefenseGate {
        selection.pending_turret = None;
    }
    if !sector_supports_outposts(active_sector.current) {
        selection.pending_outpost_structure = None;
        selection.selected_hub_id = None;
        selection.selected_factory_id = None;
    }

    let blocked_by_ui =
        ui_blocks_world_input(&ui_state, &queries.ui_hovered) || minimap_pan.blocks_world();
    let world_pos = player_input.aim_world_pos;

    // Pilot Mode: 1-tap Fleet Stance Hotkeys (Z = Escort, X = Engage, V = Hold)
    if *control_mode == ControlMode::Pilot {
        selection.drag_start_world = None;
        selection.drag_current_world = None;
        selection.attack_move_armed = false;
        selection.pending_turret = None;
        selection.pending_outpost_structure = None;
        selection.selected_hub_id = None;
        selection.selected_factory_id = None;

        if blocked_by_ui {
            return;
        }

        if keys.just_pressed(KeyCode::KeyZ) {
            msgs.stance_msgs.write(SetFleetStanceMessage {
                stance: FleetStance::Escort,
            });
            msgs.order_msgs.write(IssueFleetOrderMessage {
                unit_ids: Vec::new(),
                order_kind: FleetOrderCommand::EscortFlagship,
            });
        } else if keys.just_pressed(KeyCode::KeyX) {
            msgs.stance_msgs.write(SetFleetStanceMessage {
                stance: FleetStance::Engage,
            });
            msgs.order_msgs.write(IssueFleetOrderMessage {
                unit_ids: Vec::new(),
                order_kind: FleetOrderCommand::AttackMove(world_pos),
            });
        } else if keys.just_pressed(KeyCode::KeyV) {
            msgs.stance_msgs.write(SetFleetStanceMessage {
                stance: FleetStance::Hold,
            });
            msgs.order_msgs.write(IssueFleetOrderMessage {
                unit_ids: Vec::new(),
                order_kind: FleetOrderCommand::HoldPosition,
            });
        }
        return;
    }

    // TacticalCommand Mode: suppress world clicks when pointer is over UI
    if blocked_by_ui {
        if !mouse_buttons.pressed(MouseButton::Left) {
            selection.drag_start_world = None;
            selection.drag_current_world = None;
        }
        return;
    }

    // 0. Tower Defense Turret Placement Mode (when armed inside DefenseGate)
    if let Some(turret_kind) = selection.pending_turret {
        if keys.just_pressed(KeyCode::Escape) || mouse_buttons.just_pressed(MouseButton::Right) {
            selection.pending_turret = None;
            msgs.ui_sound.write(UiSoundEvent::Click);
            return;
        }
        if mouse_buttons.just_pressed(MouseButton::Left) {
            msgs.place_turret_msgs.write(PlaceTurretMessage {
                kind: turret_kind,
                position: world_pos,
            });
            let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            if !shift_held {
                selection.pending_turret = None;
            }
            return;
        }
        return;
    }

    // 0b. Open-Sector Outpost Placement Mode (MiningHub or Defense Turret)
    if let Some(structure_kind) = selection.pending_outpost_structure {
        if keys.just_pressed(KeyCode::Escape) || mouse_buttons.just_pressed(MouseButton::Right) {
            selection.pending_outpost_structure = None;
            msgs.ui_sound.write(UiSoundEvent::Click);
            return;
        }
        if mouse_buttons.just_pressed(MouseButton::Left) {
            msgs.place_outpost_msgs.write(PlaceOutpostStructureMessage {
                kind: structure_kind,
                position: world_pos,
            });
            let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            if !shift_held {
                selection.pending_outpost_structure = None;
            }
            return;
        }
        return;
    }

    // 1. Control Groups: Ctrl+1..4 binds, 1..4 recalls, double-tap centers tactical camera
    let ctrl_held = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let now = time.elapsed_secs_f64();
    let group_keys = [
        (0usize, KeyCode::Digit1),
        (1usize, KeyCode::Digit2),
        (2usize, KeyCode::Digit3),
        (3usize, KeyCode::Digit4),
    ];
    for (group_idx, key) in group_keys {
        if !keys.just_pressed(key) {
            continue;
        }
        if ctrl_held {
            selection.control_groups[group_idx] = selection.selected_unit_ids.clone();
            msgs.ui_sound.write(UiSoundEvent::Click);
        } else {
            let group_ids = selection.control_groups[group_idx].clone();
            selection.set_selected(group_ids.clone());
            msgs.ui_sound.write(UiSoundEvent::Click);

            let is_double_tap = selection.last_group_tap.is_some_and(|(prev_idx, prev_t)| {
                prev_idx == group_idx && (now - prev_t) <= CONTROL_GROUP_DOUBLE_TAP_SECS
            });
            selection.last_group_tap = Some((group_idx, now));

            if is_double_tap && !group_ids.is_empty() {
                let mut centroid = Vec2::ZERO;
                let mut count = 0u32;
                for (u, pos, _, hp) in &queries.fleet {
                    if !is_destroyed(hp.current) && group_ids.contains(&u.id) {
                        centroid += pos.0;
                        count += 1;
                    }
                }
                if count > 0 {
                    live_cam.tactical_focus = centroid / (count as f32);
                }
            }
        }
    }

    // 2. Tactical Hotkeys: A = arm Attack-Move, Esc = cancel, S/H = Hold, G = Escort, Z/X/V = Stances
    if keys.just_pressed(KeyCode::Escape) && selection.attack_move_armed {
        selection.attack_move_armed = false;
    }
    if keys.just_pressed(KeyCode::KeyA) {
        selection.attack_move_armed = true;
        selection.drag_start_world = None;
        selection.drag_current_world = None;
    }
    if keys.just_pressed(KeyCode::KeyS) || keys.just_pressed(KeyCode::KeyH) {
        selection.attack_move_armed = false;
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: selection.selected_unit_ids.clone(),
            order_kind: FleetOrderCommand::HoldPosition,
        });
    }
    if keys.just_pressed(KeyCode::KeyG) {
        selection.attack_move_armed = false;
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: selection.selected_unit_ids.clone(),
            order_kind: FleetOrderCommand::EscortFlagship,
        });
    }
    if keys.just_pressed(KeyCode::KeyQ) && !selection.selected_unit_ids.is_empty() {
        selection.attack_move_armed = false;
        let count = selection.selected_unit_ids.len();
        msgs.assign_sweep_msgs.write(AssignUnitsToSweepMessage {
            unit_ids: selection.selected_unit_ids.clone(),
            auto_reinforce: true,
        });
        let noun = if count == 1 { "ship" } else { "ships" };
        msgs.toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text: format!("Assigned {count} {noun} to Sector Sweep (Auto-Reinforce ON)"),
        });
        msgs.ui_sound.write(UiSoundEvent::Success);
    }
    if keys.just_pressed(KeyCode::KeyZ) {
        msgs.stance_msgs.write(SetFleetStanceMessage {
            stance: FleetStance::Escort,
        });
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: Vec::new(),
            order_kind: FleetOrderCommand::EscortFlagship,
        });
    } else if keys.just_pressed(KeyCode::KeyX) {
        msgs.stance_msgs.write(SetFleetStanceMessage {
            stance: FleetStance::Engage,
        });
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: Vec::new(),
            order_kind: FleetOrderCommand::AttackMove(world_pos),
        });
    } else if keys.just_pressed(KeyCode::KeyV) {
        msgs.stance_msgs.write(SetFleetStanceMessage {
            stance: FleetStance::Hold,
        });
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: Vec::new(),
            order_kind: FleetOrderCommand::HoldPosition,
        });
    }

    // 3. LMB: Attack-Move confirmation OR Click / Box-Drag Selection
    if selection.attack_move_armed && mouse_buttons.just_pressed(MouseButton::Left) {
        selection.attack_move_armed = false;
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: selection.selected_unit_ids.clone(),
            order_kind: FleetOrderCommand::AttackMove(world_pos),
        });
        return;
    }

    if mouse_buttons.just_pressed(MouseButton::Left) {
        selection.drag_start_world = Some(world_pos);
        selection.drag_current_world = Some(world_pos);
    } else if mouse_buttons.pressed(MouseButton::Left) && selection.drag_start_world.is_some() {
        selection.drag_current_world = Some(world_pos);
    }

    if mouse_buttons.just_released(MouseButton::Left)
        && let Some(start) = selection.drag_start_world.take()
    {
        let end = selection.drag_current_world.take().unwrap_or(world_pos);
        let shift_held = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);

        if start.distance(end) > DRAG_SELECT_THRESHOLD_PX {
            let box_rect = rect_from_drag_points(from_bevy_vec2(start), from_bevy_vec2(end));
            let mut boxed: Vec<u64> = Vec::new();
            for (unit, pos, _, hp) in &queries.fleet {
                if !is_destroyed(hp.current) && box_rect.contains(from_bevy_vec2(pos.0)) {
                    boxed.push(unit.id);
                }
            }
            if shift_held {
                for id in boxed {
                    selection.add_selected(id);
                }
            } else {
                selection.set_selected(boxed);
            }
            if !selection.selected_unit_ids.is_empty() {
                msgs.ui_sound.write(UiSoundEvent::Click);
            }
        } else {
            let picked = queries
                .fleet
                .iter()
                .filter(|(_, pos, combatant, hp)| {
                    !is_destroyed(hp.current)
                        && pos.0.distance(world_pos) <= combatant.hit_radius + CLICK_PICK_PADDING_PX
                })
                .min_by(|(_, a, _, _), (_, b, _, _)| {
                    a.0.distance_squared(world_pos)
                        .total_cmp(&b.0.distance_squared(world_pos))
                })
                .map(|(u, _, _, _)| u.id);

            match picked {
                Some(unit_id) => {
                    selection.selected_hub_id = None;
                    selection.selected_factory_id = None;
                    if shift_held {
                        selection.toggle_selected(unit_id);
                    } else {
                        selection.set_selected(vec![unit_id]);
                    }
                    msgs.ui_sound.write(UiSoundEvent::Click);
                }
                None => {
                    // Check if the player clicked a MiningHub or OutpostFactory
                    let picked_hub = queries
                        .hubs
                        .iter()
                        .filter(|(_, pos, combatant, hp)| {
                            !is_destroyed(hp.current)
                                && pos.0.distance(world_pos)
                                    <= combatant.hit_radius + CLICK_PICK_PADDING_PX
                        })
                        .min_by(|(_, a, _, _), (_, b, _, _)| {
                            a.0.distance_squared(world_pos)
                                .total_cmp(&b.0.distance_squared(world_pos))
                        })
                        .map(|(h, _, _, _)| h.structure_id);

                    let picked_factory = if picked_hub.is_none() {
                        queries
                            .factories
                            .iter()
                            .filter(|(_, pos, combatant, hp)| {
                                !is_destroyed(hp.current)
                                    && pos.0.distance(world_pos)
                                        <= combatant.hit_radius + CLICK_PICK_PADDING_PX
                            })
                            .min_by(|(_, a, _, _), (_, b, _, _)| {
                                a.0.distance_squared(world_pos)
                                    .total_cmp(&b.0.distance_squared(world_pos))
                            })
                            .map(|(f, _, _, _)| f.structure_id)
                    } else {
                        None
                    };

                    if let Some(hub_id) = picked_hub {
                        selection.selected_hub_id = Some(hub_id);
                        selection.selected_factory_id = None;
                        selection.clear_selected();
                        msgs.ui_sound.write(UiSoundEvent::Click);
                    } else if let Some(fac_id) = picked_factory {
                        selection.selected_factory_id = Some(fac_id);
                        selection.selected_hub_id = None;
                        selection.clear_selected();
                        msgs.ui_sound.write(UiSoundEvent::Click);
                    } else if !shift_held {
                        selection.clear_selected();
                        selection.selected_hub_id = None;
                        selection.selected_factory_id = None;
                    }
                }
            }
        }
    }

    // 4. RMB Context Click: cancel Attack-Move OR Garrison onto MiningHub OR FocusTarget hostile OR MoveTo point
    if mouse_buttons.just_pressed(MouseButton::Right) {
        if selection.attack_move_armed {
            selection.attack_move_armed = false;
            return;
        }

        // RMB-clicking an ephemeral DefenseGate turret with no fleet units selected sells it (70% refund)
        if active_sector.current == SectorId::DefenseGate
            && selection.selected_unit_ids.is_empty()
            && let Some((turret_entity, turret_kind)) = queries
                .turrets
                .iter()
                .filter(|(_, t, pos, combatant, hp)| {
                    t.structure_id == 0
                        && !is_destroyed(hp.current)
                        && pos.0.distance(world_pos) <= combatant.hit_radius + CLICK_PICK_PADDING_PX
                })
                .min_by(|(_, _, a, _, _), (_, _, b, _, _)| {
                    a.0.distance_squared(world_pos)
                        .total_cmp(&b.0.distance_squared(world_pos))
                })
                .map(|(e, t, ..)| (e, t.kind))
        {
            let (c_ref, s_ref) = turret_sell_refund(turret_kind);
            msgs.sell_turret_msgs.write(SellTurretMessage {
                entity: turret_entity,
            });
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Warning,
                text: format!("Turret Dismantled (+{c_ref} C, +{s_ref} Scrap)"),
            });
            msgs.ui_sound.write(UiSoundEvent::Click);
            return;
        }

        // RMB-clicking a friendly MiningHub with fleet units selected assigns them to its Garrison
        if !selection.selected_unit_ids.is_empty()
            && let Some((hub_id, hub_pos)) = queries
                .hubs
                .iter()
                .filter(|(_, pos, combatant, hp)| {
                    !is_destroyed(hp.current)
                        && pos.0.distance(world_pos) <= combatant.hit_radius + CLICK_PICK_PADDING_PX
                })
                .min_by(|(_, a, _, _), (_, b, _, _)| {
                    a.0.distance_squared(world_pos)
                        .total_cmp(&b.0.distance_squared(world_pos))
                })
                .map(|(h, pos, _, _)| (h.structure_id, pos.0))
        {
            let count = selection.selected_unit_ids.len();
            msgs.assign_garrison_msgs
                .write(AssignFleetToGarrisonMessage {
                    unit_ids: selection.selected_unit_ids.clone(),
                    hub_id,
                });
            commands.spawn(ExpandingRingVfx {
                origin: hub_pos,
                max_radius: 120.0,
                elapsed: 0.0,
                duration: 0.36,
                color: Color::srgb(0.35, 2.6, 3.4),
            });
            let noun = if count == 1 { "ship" } else { "ships" };
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Info,
                text: format!("Assigned {count} {noun} to Mining Hub Garrison"),
            });
            msgs.ui_sound.write(UiSoundEvent::Success);
            return;
        }

        let hovered_hostile = queries
            .hostiles
            .iter()
            .filter(|(_, pos, combatant, hp)| {
                combatant.is_targetable
                    && !is_destroyed(hp.current)
                    && combatant.faction == Faction::Enemy
                    && pos.0.distance(world_pos) <= combatant.hit_radius + CLICK_PICK_PADDING_PX
            })
            .min_by(|(_, a, _, _), (_, b, _, _)| {
                a.0.distance_squared(world_pos)
                    .total_cmp(&b.0.distance_squared(world_pos))
            })
            .map(|(e, _, _, _)| e);

        let order_kind = match hovered_hostile {
            Some(enemy_entity) => FleetOrderCommand::FocusTarget(enemy_entity),
            None => FleetOrderCommand::MoveTo(world_pos),
        };
        msgs.order_msgs.write(IssueFleetOrderMessage {
            unit_ids: selection.selected_unit_ids.clone(),
            order_kind,
        });
    }
}
