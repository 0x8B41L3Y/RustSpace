//! Tactical RTS selection, context orders, control groups, and structure/turret build placement.

use std::collections::HashSet;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::defense::turret_sell_refund;
use domain::fleet::rect_from_drag_points;
use domain::industry::sector_supports_outposts;
use domain::models::Faction;
use domain::sector::SectorId;
use sim::{
    ActiveSector, AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage, Combatant,
    DefenseTurret, FleetOrderCommand, FleetStance, FleetUnit, FleetUnitDestroyedMessage, Health,
    IssueFleetOrderMessage, IssueStanceOrderMessage, MiningHub, OutpostFactory,
    PlaceOutpostStructureMessage, PlaceTurretMessage, PlayerInput, Position2D, SectorScoped,
    SellTurretMessage, SetFleetStanceMessage, from_bevy_vec2,
};

use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{ActiveModal, MinimapPanState, UiBlockQuery, UiState, ui_blocks_world_input};
use crate::vfx::ExpandingRingVfx;

use super::{
    CLICK_PICK_PADDING_PX, CONTROL_GROUP_DOUBLE_TAP_SECS, ControlMode, DRAG_SELECT_THRESHOLD_PX,
    FleetSelection,
};

#[derive(SystemParam)]
pub struct RtsInputMessages<'w, 's> {
    fleet_destroyed: MessageReader<'w, 's, FleetUnitDestroyedMessage>,
    order_msgs: MessageWriter<'w, IssueFleetOrderMessage>,
    stance_msgs: MessageWriter<'w, SetFleetStanceMessage>,
    stance_order_msgs: MessageWriter<'w, IssueStanceOrderMessage>,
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

#[derive(SystemParam)]
pub struct RtsInputResources<'w> {
    time: Res<'w, Time>,
    keys: Res<'w, ButtonInput<KeyCode>>,
    mouse_buttons: Res<'w, ButtonInput<MouseButton>>,
    control_mode: Res<'w, ControlMode>,
    active_sector: Res<'w, ActiveSector>,
    ui_state: Res<'w, UiState>,
    minimap_pan: Res<'w, MinimapPanState>,
    player_input: Res<'w, PlayerInput>,
}

/// Age-of-Empires RTS selection, context orders, control groups (`Ctrl+1..4` / `1..4`),
/// and Pilot Mode quick stance hotkeys (`Z` / `X` / `V`).
pub fn tactical_rts_input_system(
    mut commands: Commands,
    res: RtsInputResources,
    mut selection: ResMut<FleetSelection>,
    mut live_cam: ResMut<LiveCameraState>,
    mut msgs: RtsInputMessages,
    queries: RtsWorldQueries,
    mut live_ids_scratch: Local<HashSet<u64>>,
) {
    let RtsInputResources {
        time,
        keys,
        mouse_buttons,
        control_mode,
        active_sector,
        ui_state,
        minimap_pan,
        player_input,
    } = res;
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
            msgs.stance_order_msgs.write(IssueStanceOrderMessage {
                order_kind: FleetOrderCommand::EscortFlagship,
            });
        } else if keys.just_pressed(KeyCode::KeyX) {
            msgs.stance_msgs.write(SetFleetStanceMessage {
                stance: FleetStance::Engage,
            });
            msgs.stance_order_msgs.write(IssueStanceOrderMessage {
                order_kind: FleetOrderCommand::AttackMove(world_pos),
            });
        } else if keys.just_pressed(KeyCode::KeyV) {
            msgs.stance_msgs.write(SetFleetStanceMessage {
                stance: FleetStance::Hold,
            });
            msgs.stance_order_msgs.write(IssueStanceOrderMessage {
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
        msgs.stance_order_msgs.write(IssueStanceOrderMessage {
            order_kind: FleetOrderCommand::EscortFlagship,
        });
    } else if keys.just_pressed(KeyCode::KeyX) {
        msgs.stance_msgs.write(SetFleetStanceMessage {
            stance: FleetStance::Engage,
        });
        msgs.stance_order_msgs.write(IssueStanceOrderMessage {
            order_kind: FleetOrderCommand::AttackMove(world_pos),
        });
    } else if keys.just_pressed(KeyCode::KeyV) {
        msgs.stance_msgs.write(SetFleetStanceMessage {
            stance: FleetStance::Hold,
        });
        msgs.stance_order_msgs.write(IssueStanceOrderMessage {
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
            commands.spawn((
                SectorScoped,
                ExpandingRingVfx {
                    origin: hub_pos,
                    max_radius: 120.0,
                    elapsed: 0.0,
                    duration: 0.36,
                    color: Color::srgb(0.35, 2.6, 3.4),
                },
            ));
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
