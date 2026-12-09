//! Mining Hub & Outpost Factory inspector click handlers.

use domain::combat::is_destroyed;
use domain::economy::format_credits_short;
use domain::fleet::FleetAssignment;
use domain::industry::{
    MAX_MINING_HUB_TIER, MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST, ShipyardOutputMode,
    StructureKind, calculate_structure_repair_cost, factory_stats, mining_hub_upgrade_cost,
    structure_sell_refund, structure_sell_refund_full,
};
use sim::{
    AssignFleetToGarrisonMessage, DeployFromReserveMessage, RecallGarrisonToWingMessage,
    RecallToReserveMessage, RepairStructureMessage, SellOutpostStructureMessage,
    SetFactoryPausedMessage, SetFactoryRecipeMessage, SetShipyardOutputModeMessage,
    UpgradeMiningHubMessage,
};

use crate::audio::UiSoundEvent;

use super::super::UiAction;
use super::super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED};
use super::super::toast::ToastKind;
use super::{ClickResult, UiActionMessages, UiActionResources, UiClickQueries, toast};

pub(super) fn handle_outpost_inspectors(
    action: &UiAction,
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
    queries: &UiClickQueries,
) -> ClickResult {
    let out = match action {
        UiAction::UpgradeSelectedHub => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id
                && let Some((hub, _)) = queries
                    .hubs
                    .iter()
                    .find(|(h, hp)| h.structure_id == hub_id && !is_destroyed(hp.current))
            {
                if hub.tier >= MAX_MINING_HUB_TIER {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Warning,
                        "Mining Hub is Already Max Tier",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if let Some(cost) = mining_hub_upgrade_cost(hub.tier + 1)
                    && res.progression.credits >= cost.credits
                    && res.progression.scrap >= cost.scrap
                    && res.progression.ore >= cost.ore
                {
                    msgs.upgrade_hub.write(UpgradeMiningHubMessage {
                        structure_id: hub_id,
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!("Mining Hub Upgraded to Tier {}!", hub.tier + 1),
                    );
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Credits, Scrap, or Ore for Upgrade",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RepairSelectedHub => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id
                && let Some((_, hp)) = queries
                    .hubs
                    .iter()
                    .find(|(h, hp)| h.structure_id == hub_id && !is_destroyed(hp.current))
            {
                let (c, s) = calculate_structure_repair_cost(
                    hp.current,
                    hp.max,
                    MINING_HUB_CREDIT_COST,
                    MINING_HUB_SCRAP_COST,
                );
                if c == 0 && s == 0 {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Info,
                        "Mining Hub is Already at Full Hull",
                    );
                    (FLASH_CYAN, Some(UiSoundEvent::Click))
                } else if res.progression.credits >= c && res.progression.scrap >= s {
                    msgs.repair_structure.write(RepairStructureMessage {
                        structure_id: hub_id,
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!(
                            "Mining Hub Repaired (-{} C, -{} Scrap)",
                            format_credits_short(c),
                            s
                        ),
                    );
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Credits or Scrap for Repair",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SellSelectedHub => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id.take() {
                let (c_ref, s_ref) = structure_sell_refund(StructureKind::MiningHub);
                msgs.sell_outpost.write(SellOutpostStructureMessage {
                    structure_id: hub_id,
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    format!("Mining Hub Dismantled (+{c_ref} C, +{s_ref} Scrap)"),
                );
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::AssignSelectedToHub => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id
                && !res.fleet_selection.selected_unit_ids.is_empty()
            {
                let count = res.fleet_selection.selected_unit_ids.len();
                msgs.assign_garrison.write(AssignFleetToGarrisonMessage {
                    unit_ids: res.fleet_selection.selected_unit_ids.clone(),
                    hub_id,
                });
                let noun = if count == 1 { "ship" } else { "ships" };
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    format!("Assigned {count} {noun} to Mining Hub Garrison"),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RecallHubGarrisonToWing => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id {
                let garrison_ids: Vec<u64> = queries
                    .fleet
                    .iter()
                    .filter(|(u, hp)| {
                        !is_destroyed(hp.current)
                            && matches!(
                                u.assignment,
                                FleetAssignment::Garrison { hub_id: hid, .. } if hid == hub_id
                            )
                    })
                    .map(|(u, _)| u.id)
                    .collect();
                if garrison_ids.is_empty() {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Warning,
                        "No Garrison Ships Stationed at Hub",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.recall_garrison.write(RecallGarrisonToWingMessage {
                        unit_ids: garrison_ids,
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Info,
                        "Recalled Garrison Ships to Flagship Wing",
                    );
                    (FLASH_CYAN, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::DeployReserveToSelectedHub {
            vanguards,
            aegis_drones,
            frigates,
            deploy_all,
        } => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id {
                let (v, a, f) = if *deploy_all {
                    (
                        res.reserve_state.pool.vanguards,
                        res.reserve_state.pool.aegis_drones,
                        res.reserve_state.pool.frigates,
                    )
                } else {
                    (*vanguards, *aegis_drones, *frigates)
                };
                if res.reserve_state.pool.is_empty() || (v == 0 && a == 0 && f == 0) {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Warning,
                        "No Ships Available in Empire Reserves",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.deploy_reserve.write(DeployFromReserveMessage {
                        sector: res.active_sector.current,
                        hub_id,
                        vanguards: v,
                        aegis_drones: a,
                        frigates: f,
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        "Deploying Ships from Empire Reserves",
                    );
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RecallSelectedHubToReserve => {
            if let Some(hub_id) = res.fleet_selection.selected_hub_id {
                msgs.recall_reserve.write(RecallToReserveMessage {
                    sector: res.active_sector.current,
                    hub_id: Some(hub_id),
                    unit_ids: None,
                    recall_all_garrison: true,
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    "Recalled Hub Garrison to Empire Reserves",
                );
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SetSelectedForgeRecipe(recipe) => {
            if let Some(fac_id) = res.fleet_selection.selected_factory_id {
                msgs.set_factory_recipe.write(SetFactoryRecipeMessage {
                    structure_id: fac_id,
                    forge_recipe: Some(*recipe),
                    shipyard_recipe: None,
                });
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SetSelectedShipyardRecipe(recipe) => {
            if let Some(fac_id) = res.fleet_selection.selected_factory_id {
                msgs.set_factory_recipe.write(SetFactoryRecipeMessage {
                    structure_id: fac_id,
                    forge_recipe: None,
                    shipyard_recipe: Some(*recipe),
                });
                (FLASH_GREEN, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::ToggleSelectedFactoryPaused => {
            if let Some(fac_id) = res.fleet_selection.selected_factory_id
                && let Some((factory, _)) = queries
                    .factories
                    .iter()
                    .find(|(f, hp)| f.structure_id == fac_id && !is_destroyed(hp.current))
            {
                let next_paused = !factory.paused;
                msgs.set_factory_paused.write(SetFactoryPausedMessage {
                    structure_id: fac_id,
                    paused: next_paused,
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    if next_paused {
                        "Shipyard Production Paused"
                    } else {
                        "Shipyard Production Resumed"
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
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::ToggleSelectedShipyardOutputMode => {
            if let Some(fac_id) = res.fleet_selection.selected_factory_id
                && let Some((factory, _)) = queries
                    .factories
                    .iter()
                    .find(|(f, hp)| f.structure_id == fac_id && !is_destroyed(hp.current))
            {
                let next_mode = match factory.output_mode {
                    ShipyardOutputMode::Reserve => ShipyardOutputMode::LocalGarrison,
                    ShipyardOutputMode::LocalGarrison => ShipyardOutputMode::Reserve,
                };
                msgs.set_shipyard_output
                    .write(SetShipyardOutputModeMessage {
                        structure_id: fac_id,
                        output_mode: next_mode,
                    });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    format!("Shipyard Output Routed to {}", next_mode.short_label()),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RepairSelectedFactory => {
            if let Some(fac_id) = res.fleet_selection.selected_factory_id
                && let Some((factory, hp)) = queries
                    .factories
                    .iter()
                    .find(|(f, hp)| f.structure_id == fac_id && !is_destroyed(hp.current))
            {
                let fstats = factory_stats(factory.kind);
                let (c, s) = calculate_structure_repair_cost(
                    hp.current,
                    hp.max,
                    fstats.credit_cost,
                    fstats.scrap_cost,
                );
                if c == 0 && s == 0 {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Info,
                        format!("{} is Already at Full Hull", fstats.display_name),
                    );
                    (FLASH_CYAN, Some(UiSoundEvent::Click))
                } else if res.progression.credits >= c && res.progression.scrap >= s {
                    msgs.repair_structure.write(RepairStructureMessage {
                        structure_id: fac_id,
                    });
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Success,
                        format!(
                            "{} Repaired (-{} C, -{} Scrap)",
                            fstats.display_name,
                            format_credits_short(c),
                            s
                        ),
                    );
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    toast(
                        &mut msgs.toasts,
                        ToastKind::Error,
                        "Insufficient Credits or Scrap for Repair",
                    );
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SellSelectedFactory => {
            if let Some(fac_id) = res.fleet_selection.selected_factory_id.take() {
                let kind = queries
                    .factories
                    .iter()
                    .find(|(f, _)| f.structure_id == fac_id)
                    .map_or(StructureKind::MiningHub, |(f, _)| {
                        StructureKind::Factory(f.kind)
                    });
                let (c_ref, s_ref, o_ref) = structure_sell_refund_full(kind);
                msgs.sell_outpost.write(SellOutpostStructureMessage {
                    structure_id: fac_id,
                });
                toast(
                    &mut msgs.toasts,
                    ToastKind::Warning,
                    format!("Factory Dismantled (+{c_ref} C, +{s_ref} Scrap, +{o_ref} Ore)"),
                );
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        _ => return None,
    };
    Some(out)
}
