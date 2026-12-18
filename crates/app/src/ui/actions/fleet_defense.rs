//! Fleet and Defense Gate UI action handlers.

use domain::combat::is_destroyed;
use domain::defense::turret_stats;
use domain::fleet::{dismiss_credit_refund, fleet_unit_stats};
use domain::industry::structure_stats;
use domain::quests::UiMilestoneKind;
use sim::{
    ContinueDefenseEndlessMessage, DismissFleetUnitMessage, ExtractDefenseGateMessage,
    FleetOrderCommand, FleetStance, IssueStanceOrderMessage, RecruitFleetUnitMessage,
    SetFleetStanceMessage, StartDefenseWaveEarlyMessage, UiMilestoneMessage,
};

use super::super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED};
use super::super::toast::ToastKind;
use super::super::{ActiveModal, UiAction, compute_live_empire_supply, flagship_wing_used_cmd};
use super::{ClickResult, UiActionMessages, UiActionResources, UiClickQueries, toast};
use crate::audio::UiSoundEvent;
use crate::input::{ControlMode, toggle_control_mode};

pub(super) fn handle_fleet_and_defense(
    action: &UiAction,
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
    queries: &UiClickQueries,
) -> ClickResult {
    let out = match action {
        UiAction::RecruitFleetUnit(kind) => {
            let stats = fleet_unit_stats(*kind);
            let used_cmd = flagship_wing_used_cmd(queries.fleet.iter());
            let max_cmd = res.loadout.command_capacity();
            let live_fleet_count = queries
                .fleet
                .iter()
                .filter(|(_, hp)| !is_destroyed(hp.current))
                .count();
            let live_hub_count = queries
                .hubs
                .iter()
                .filter(|(_, hp)| !is_destroyed(hp.current))
                .count();
            let (total_supply, global_supply_cap) = compute_live_empire_supply(
                res.active_sector.current,
                live_fleet_count,
                live_hub_count,
                &queries.sector_registry,
                &queries.transit_registry,
                &res.reserve_state,
                &queries.conquest_state,
            );
            if total_supply >= global_supply_cap {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!(
                        "Global Supply Cap Reached ({total_supply}/{global_supply_cap}) — Build Mining Hubs",
                    ),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if used_cmd.saturating_add(stats.command_cost) > max_cmd {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!(
                        "Command Capacity Full ({used_cmd}/{max_cmd} CMD) for {}",
                        stats.display_name
                    ),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if res.progression.credits < stats.credit_cost
                || res.progression.scrap < stats.scrap_cost
            {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!("Insufficient Credits or Scrap for {}", stats.display_name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.recruit_fleet
                    .write(RecruitFleetUnitMessage { kind: *kind });
                res.ui_state.modal_dirty = true;
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!(
                        "Recruited {} ({} CMD)",
                        stats.display_name, stats.command_cost
                    ),
                );
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::DismissFleetUnit(unit_id) => {
            if let Some((unit, _)) = queries
                .fleet
                .iter()
                .find(|(u, hp)| u.id == *unit_id && !is_destroyed(hp.current))
            {
                let refund = dismiss_credit_refund(unit.kind);
                msgs.dismiss_fleet
                    .write(DismissFleetUnitMessage { unit_id: *unit_id });
                res.ui_state.modal_dirty = true;
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    format!(
                        "Dismissed {} (+{refund} C)",
                        fleet_unit_stats(unit.kind).display_name
                    ),
                );
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SetFleetStance(stance) => {
            msgs.set_fleet_stance
                .write(SetFleetStanceMessage { stance: *stance });
            let order_kind = match stance {
                FleetStance::Escort => FleetOrderCommand::EscortFlagship,
                FleetStance::Engage => {
                    let target = queries
                        .player
                        .single()
                        .ok()
                        .map_or(res.player_input.aim_world_pos, |(p, _)| p.0);
                    FleetOrderCommand::AttackMove(target)
                }
                FleetStance::Hold => FleetOrderCommand::HoldPosition,
            };
            msgs.issue_stance_order
                .write(IssueStanceOrderMessage { order_kind });
            let flash = match stance {
                FleetStance::Escort => FLASH_CYAN,
                FleetStance::Engage => FLASH_AMBER,
                FleetStance::Hold => FLASH_GREEN,
            };
            (flash, Some(UiSoundEvent::Click))
        }
        UiAction::ArmTurretPlacement(kind) => {
            let stats = turret_stats(*kind);
            if res.progression.credits < stats.credit_cost
                || res.progression.scrap < stats.scrap_cost
            {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!("Insufficient Credits/Scrap for {}", stats.display_name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                ensure_tactical_mode(res, msgs, queries);
                res.fleet_selection.pending_turret = Some(*kind);
                res.fleet_selection.pending_outpost_structure = None;
                res.fleet_selection.attack_move_armed = false;
                (FLASH_GREEN, Some(UiSoundEvent::Click))
            }
        }
        UiAction::ArmOutpostPlacement(kind) => {
            let stats = structure_stats(*kind);
            if res.progression.credits < stats.credit_cost
                || res.progression.scrap < stats.scrap_cost
                || res.progression.ore < stats.ore_cost
            {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Error,
                    format!("Insufficient Resources for {}", stats.display_name),
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                ensure_tactical_mode(res, msgs, queries);
                res.fleet_selection.pending_outpost_structure = Some(*kind);
                res.fleet_selection.pending_turret = None;
                res.fleet_selection.attack_move_armed = false;
                (FLASH_GREEN, Some(UiSoundEvent::Click))
            }
        }
        UiAction::StartDefenseWaveEarly => {
            msgs.start_defense_wave.write(StartDefenseWaveEarlyMessage);
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        UiAction::ExtractDefenseGate => {
            msgs.extract_defense.write(ExtractDefenseGateMessage);
            res.ui_state.active_modal = ActiveModal::None;
            res.ui_state.defense_victory_summary = None;
            res.ui_state.modal_dirty = true;
            toast(
                &mut msgs.toasts,
                ToastKind::Success,
                "Extracted safely to Frontier Bay with full rewards!",
            );
            (FLASH_CYAN, Some(UiSoundEvent::Success))
        }
        UiAction::ContinueDefenseEndless => {
            msgs.continue_endless.write(ContinueDefenseEndlessMessage);
            res.ui_state.active_modal = ActiveModal::None;
            res.ui_state.defense_victory_summary = None;
            res.ui_state.modal_dirty = true;
            toast(
                &mut msgs.toasts,
                ToastKind::Warning,
                "Endless Mode Engaged — Prepare for Wave 11!",
            );
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        _ => return None,
    };
    Some(out)
}

fn ensure_tactical_mode(
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
    queries: &UiClickQueries,
) {
    if *res.control_mode != ControlMode::TacticalCommand {
        let player_pos = queries.player.single().ok().map(|(p, _)| p.0);
        toggle_control_mode(
            &mut res.control_mode,
            &mut res.live_cam,
            &mut res.minimap_pan,
            &mut res.ui_state,
            player_pos,
            &mut msgs.ui_sound,
            &mut msgs.toasts,
        );
        msgs.ui_milestone
            .write(UiMilestoneMessage(UiMilestoneKind::TacticalViewOpened));
    }
}
