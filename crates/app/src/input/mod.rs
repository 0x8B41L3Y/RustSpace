//! Control mode (`Pilot` vs. `TacticalCommand`) and OS-to-simulation input bridging.

mod pilot;
mod rts;

use std::collections::HashSet;

use bevy::prelude::*;
use domain::defense::TurretKind;
use domain::industry::StructureKind;

use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::ui::toast::{ToastKind, UiToastMessage};
use crate::ui::{MinimapPanState, UiState};

pub use pilot::{bridge_os_input, toggle_control_mode_system};
pub use rts::{RtsInputMessages, RtsWorldQueries, tactical_rts_input_system};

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
