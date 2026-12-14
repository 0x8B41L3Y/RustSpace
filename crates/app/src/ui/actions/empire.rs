//! Empire modal logistics, remote outpost management, reserves, and Sector Sweep click handlers.

use domain::economy::format_credits_short;
use domain::fleet::draft_sweep_composition_from_reserve;
use domain::sector::sector_definition;
use sim::{
    AssignUnitsToSweepMessage, CancelSectorSweepMessage, DeployFromReserveMessage,
    DispatchCrossSectorTransitMessage, LaunchReplaySiegeMessage, LaunchSectorSweepMessage,
    RecallToReserveMessage, RepairOutpostAllMessage, SetGlobalShipyardPauseMessage,
    ToggleSectorAutoReinforceMessage,
};

use crate::audio::UiSoundEvent;

use super::super::UiAction;
use super::super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED};
use super::super::toast::ToastKind;
use super::{ClickResult, UiActionMessages, UiActionResources, UiClickQueries, toast};

pub(super) fn handle_empire_and_sweep(
    action: &UiAction,
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
    queries: &UiClickQueries,
) -> ClickResult {
    let out = match action {
        UiAction::SelectRedeploySource { sector, hub_id } => {
            let key = (*sector, *hub_id);
            if res.ui_state.empire_redeploy_source == Some(key) {
                res.ui_state.empire_redeploy_source = None;
            } else {
                res.ui_state.empire_redeploy_source = Some(key);
                if res.ui_state.empire_redeploy_dest == Some(key) {
                    res.ui_state.empire_redeploy_dest = None;
                }
            }
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectRedeployDest { sector, hub_id } => {
            res.ui_state.empire_redeploy_dest = Some((*sector, *hub_id));
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::DispatchTroops {
            from_sector,
            from_hub_id,
            to_sector,
            to_hub_id,
            vanguards,
            aegis_drones,
            frigates,
        } => {
            if *vanguards + *aegis_drones + *frigates == 0 {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    "No garrison ships available to dispatch",
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.dispatch_transit
                    .write(DispatchCrossSectorTransitMessage {
                        from_sector: *from_sector,
                        from_hub_id: Some(*from_hub_id),
                        to_sector: *to_sector,
                        to_hub_id: *to_hub_id,
                        vanguards: *vanguards,
                        aegis_drones: *aegis_drones,
                        frigates: *frigates,
                    });
                let dest_name = sector_definition(*to_sector).name;
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    format!("Dispatched reinforcements → {dest_name} Hub #{to_hub_id}"),
                );
                res.ui_state.modal_dirty = true;
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::ToggleGlobalShipyardPause => {
            let next_paused = !res.reserve_state.shipyards_globally_paused;
            msgs.set_global_shipyard_pause
                .write(SetGlobalShipyardPauseMessage {
                    paused: next_paused,
                });
            res.ui_state.modal_dirty = true;
            toast(
                &mut msgs.toasts,
                if next_paused {
                    ToastKind::Warning
                } else {
                    ToastKind::Success
                },
                if next_paused {
                    "All Empire Shipyards Paused"
                } else {
                    "All Empire Shipyards Resumed"
                },
            );
            (
                if next_paused {
                    FLASH_AMBER
                } else {
                    FLASH_GREEN
                },
                Some(UiSoundEvent::Click),
            )
        }
        UiAction::DeployReserveToOutpost {
            sector,
            hub_id,
            vanguards,
            aegis_drones,
            frigates,
        } => {
            if res.reserve_state.pool.is_empty() {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    "No Ships Available in Empire Reserves",
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.deploy_reserve.write(DeployFromReserveMessage {
                    sector: *sector,
                    hub_id: *hub_id,
                    vanguards: *vanguards,
                    aegis_drones: *aegis_drones,
                    frigates: *frigates,
                });
                res.ui_state.modal_dirty = true;
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Deployed Reserves to Hub #{hub_id}"),
                );
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::RecallOutpostToReserve { sector, hub_id } => {
            msgs.recall_reserve.write(RecallToReserveMessage {
                sector: *sector,
                hub_id: Some(*hub_id),
                unit_ids: None,
                recall_all_garrison: true,
            });
            res.ui_state.modal_dirty = true;
            toast(
                &mut msgs.toasts,
                ToastKind::Info,
                format!("Recalled Hub #{hub_id} Garrison to Reserves"),
            );
            (FLASH_CYAN, Some(UiSoundEvent::Success))
        }
        UiAction::RepairOutpost { sector, hub_id } => {
            if let Some(outpost) = queries
                .empire_cache
                .outposts
                .iter()
                .find(|o| o.sector == *sector && o.hub_id == *hub_id)
            {
                let (c, s) = (outpost.repair_credits, outpost.repair_scrap);
                if c == 0 && s == 0 {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Info,
                        format!("Hub #{hub_id} Structures Are Already at Full Hull"),
                    );
                    (FLASH_CYAN, Some(UiSoundEvent::Click))
                } else if res.progression.credits >= c && res.progression.scrap >= s {
                    msgs.repair_outpost.write(RepairOutpostAllMessage {
                        sector: *sector,
                        hub_id: *hub_id,
                    });
                    res.ui_state.modal_dirty = true;
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!(
                            "Outpost Hub #{hub_id} Repaired (-{} C, -{} Scrap)",
                            format_credits_short(c),
                            s
                        ),
                    );
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Credits or Scrap for Outpost Repair",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::LaunchSectorSweep {
            sector,
            desired_total,
        } => {
            let (v, a, f) =
                draft_sweep_composition_from_reserve(&res.reserve_state.pool, *desired_total);
            if v == 0 && a == 0 && f == 0 {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    "No Ships Available in Empire Reserves",
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                let total = v + a + f;
                let sec_name = sector_definition(*sector).name;
                msgs.launch_sweep.write(LaunchSectorSweepMessage {
                    sector: *sector,
                    vanguards: v,
                    aegis_drones: a,
                    frigates: f,
                    auto_reinforce: true,
                });
                res.ui_state.modal_dirty = true;
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Launched {sec_name} Sector Sweep (+{total} ships)"),
                );
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::ToggleSectorAutoReinforce {
            sector,
            auto_reinforce,
        } => {
            msgs.toggle_sweep_auto
                .write(ToggleSectorAutoReinforceMessage {
                    sector: *sector,
                    auto_reinforce: *auto_reinforce,
                });
            res.ui_state.modal_dirty = true;
            let sec_name = sector_definition(*sector).name;
            toast(
                &mut msgs.toasts,
                ToastKind::Info,
                format!(
                    "{sec_name} 50% Auto-Reinforce {}",
                    if *auto_reinforce {
                        "ENABLED"
                    } else {
                        "DISABLED"
                    }
                ),
            );
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::CancelSectorSweep {
            sector,
            recall_to_reserve,
        } => {
            msgs.cancel_sweep.write(CancelSectorSweepMessage {
                sector: *sector,
                recall_to_reserve: *recall_to_reserve,
            });
            res.ui_state.modal_dirty = true;
            let sec_name = sector_definition(*sector).name;
            toast(
                &mut msgs.toasts,
                ToastKind::Info,
                format!("Recalled {sec_name} Sweep Task Force to Reserves"),
            );
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        UiAction::AssignSelectedToSweep => {
            if res.fleet_selection.selected_unit_ids.is_empty() {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    "Select Fleet Units First to Assign Sector Sweep",
                );
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                let count = res.fleet_selection.selected_unit_ids.len();
                msgs.assign_sweep.write(AssignUnitsToSweepMessage {
                    unit_ids: res.fleet_selection.selected_unit_ids.clone(),
                    auto_reinforce: true,
                });
                let noun = if count == 1 { "ship" } else { "ships" };
                toast(
                    &mut msgs.toasts,
                    ToastKind::Success,
                    format!("Assigned {count} {noun} to Sector Sweep (Auto-Reinforce ON)"),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::LaunchReplaySiege(sector) => {
            msgs.launch_replay_siege
                .write(LaunchReplaySiegeMessage { sector: *sector });
            res.ui_state.modal_dirty = true;
            let sec_name = sector_definition(*sector).name;
            toast(
                &mut msgs.toasts,
                ToastKind::Warning,
                format!("Counter-Offensive Siege Triggered in {sec_name}!"),
            );
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        _ => return None,
    };
    Some(out)
}
