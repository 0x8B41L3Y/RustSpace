//! Pointer-click observer (`handle_ui_button_clicks`) decomposed into clean per-domain submodules:
//! navigation/fleet/defense (`mod.rs`), shop/hangar/settings (`shop_hangar.rs`),
//! hub/factory inspectors (`outpost.rs`), and empire logistics/sweeps (`empire.rs`).

mod empire;
mod outpost;
mod shop_hangar;

use bevy::ecs::system::SystemParam;
use bevy::picking::events::PointerClick;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::weapon_emitter_def;
use domain::defense::turret_stats;
use domain::equipment::next_unlocked_weapon_emitter;
use domain::fleet::{dismiss_credit_refund, fleet_unit_stats};
use domain::industry::structure_stats;
use sim::{
    ActiveSector, AmmoStock, AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage,
    CancelSectorSweepMessage, ConquestState, ContinueDefenseEndlessMessage,
    CycleWeaponEmitterMessage, DeployFromReserveMessage, DevCommandMessage,
    DismissFleetUnitMessage, DispatchCrossSectorTransitMessage, EmpireOverviewCache,
    EmpireReserveState, ExtractDefenseGateMessage, FleetOrderCommand, FleetStance,
    FleetTransitRegistry, FleetUnit, Health, IssueFleetOrderMessage, LastHitTime,
    LaunchReplaySiegeMessage, LaunchSectorSweepMessage, MiningHub, OutpostFactory, PlayerInput,
    PlayerLoadout, PlayerProgression, PurchaseAmmoPackMessage, PurchaseAutoRocketCpuMessage,
    PurchaseItemMessage, PurchaseReactorMessage, PurchaseShieldModulatorMessage,
    PurchaseShipHullMessage, PurchaseSystemUpgradeMessage, PurchaseWeaponEmitterMessage,
    RecallGarrisonToWingMessage, RecallToReserveMessage, RecruitFleetUnitMessage,
    RepairOutpostAllMessage, RepairStructureMessage, SectorRegistry, SelectShieldModulatorMessage,
    SelectShipHullMessage, SelectWeaponEmitterMessage, SellOutpostStructureMessage,
    SetFactoryPausedMessage, SetFactoryRecipeMessage, SetFleetStanceMessage,
    SetGlobalShipyardPauseMessage, SetShipyardOutputModeMessage, StartDefenseWaveEarlyMessage,
    ToggleAutoRocketCpuMessage, ToggleEquipMessage, ToggleSectorAutoReinforceMessage,
    UpgradeItemMessage, UpgradeMiningHubMessage, WorldConfig,
};

use crate::audio::UiSoundEvent;
use crate::camera::LiveCameraState;
use crate::input::{ControlMode, FleetSelection, toggle_control_mode};
use crate::save_io::{SaveRuntimeState, SaveUiCommand, list_save_files};
use crate::settings::AppSettings;

use super::alerts::HudAlertFeed;
use super::minimap::MinimapPanState;
use super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED, UiClickFlash};
use super::toast::{ToastKind, UiToastMessage};
use super::{
    ActiveModal, EmpireTab, UiAction, UiState, compute_live_empire_supply, flagship_wing_used_cmd,
    player_can_swap_loadout,
};

type ClickResult = Option<(Color, Option<UiSoundEvent>)>;

#[inline]
fn toast(writer: &mut MessageWriter<UiToastMessage>, kind: ToastKind, text: impl Into<String>) {
    writer.write(UiToastMessage {
        kind,
        text: text.into(),
    });
}

#[derive(SystemParam)]
pub(super) struct UiActionMessages<'w> {
    buy_item: MessageWriter<'w, PurchaseItemMessage>,
    buy_reactor: MessageWriter<'w, PurchaseReactorMessage>,
    buy_ammo: MessageWriter<'w, PurchaseAmmoPackMessage>,
    buy_emitter: MessageWriter<'w, PurchaseWeaponEmitterMessage>,
    select_emitter: MessageWriter<'w, SelectWeaponEmitterMessage>,
    cycle_emitter: MessageWriter<'w, CycleWeaponEmitterMessage>,
    buy_modulator: MessageWriter<'w, PurchaseShieldModulatorMessage>,
    select_modulator: MessageWriter<'w, SelectShieldModulatorMessage>,
    buy_hull: MessageWriter<'w, PurchaseShipHullMessage>,
    select_hull: MessageWriter<'w, SelectShipHullMessage>,
    buy_sys_upg: MessageWriter<'w, PurchaseSystemUpgradeMessage>,
    buy_auto_rocket: MessageWriter<'w, PurchaseAutoRocketCpuMessage>,
    toggle_auto_rocket: MessageWriter<'w, ToggleAutoRocketCpuMessage>,
    recruit_fleet: MessageWriter<'w, RecruitFleetUnitMessage>,
    dismiss_fleet: MessageWriter<'w, DismissFleetUnitMessage>,
    set_fleet_stance: MessageWriter<'w, SetFleetStanceMessage>,
    issue_fleet_order: MessageWriter<'w, IssueFleetOrderMessage>,
    assign_garrison: MessageWriter<'w, AssignFleetToGarrisonMessage>,
    recall_garrison: MessageWriter<'w, RecallGarrisonToWingMessage>,
    dispatch_transit: MessageWriter<'w, DispatchCrossSectorTransitMessage>,
    start_defense_wave: MessageWriter<'w, StartDefenseWaveEarlyMessage>,
    extract_defense: MessageWriter<'w, ExtractDefenseGateMessage>,
    continue_endless: MessageWriter<'w, ContinueDefenseEndlessMessage>,
    upgrade_hub: MessageWriter<'w, UpgradeMiningHubMessage>,
    repair_structure: MessageWriter<'w, RepairStructureMessage>,
    repair_outpost: MessageWriter<'w, RepairOutpostAllMessage>,
    sell_outpost: MessageWriter<'w, SellOutpostStructureMessage>,
    set_factory_recipe: MessageWriter<'w, SetFactoryRecipeMessage>,
    set_factory_paused: MessageWriter<'w, SetFactoryPausedMessage>,
    set_shipyard_output: MessageWriter<'w, SetShipyardOutputModeMessage>,
    set_global_shipyard_pause: MessageWriter<'w, SetGlobalShipyardPauseMessage>,
    deploy_reserve: MessageWriter<'w, DeployFromReserveMessage>,
    recall_reserve: MessageWriter<'w, RecallToReserveMessage>,
    launch_sweep: MessageWriter<'w, LaunchSectorSweepMessage>,
    launch_replay_siege: MessageWriter<'w, LaunchReplaySiegeMessage>,
    assign_sweep: MessageWriter<'w, AssignUnitsToSweepMessage>,
    toggle_sweep_auto: MessageWriter<'w, ToggleSectorAutoReinforceMessage>,
    cancel_sweep: MessageWriter<'w, CancelSectorSweepMessage>,
    toggle_equip: MessageWriter<'w, ToggleEquipMessage>,
    upgrade_item: MessageWriter<'w, UpgradeItemMessage>,
    dev_cmd: MessageWriter<'w, DevCommandMessage>,
    save_cmd: MessageWriter<'w, SaveUiCommand>,
    toasts: MessageWriter<'w, UiToastMessage>,
    ui_sound: MessageWriter<'w, UiSoundEvent>,
}

#[derive(SystemParam)]
pub(super) struct UiActionResources<'w> {
    ui_state: ResMut<'w, UiState>,
    alert_feed: ResMut<'w, HudAlertFeed>,
    control_mode: ResMut<'w, ControlMode>,
    fleet_selection: ResMut<'w, FleetSelection>,
    live_cam: ResMut<'w, LiveCameraState>,
    minimap_pan: ResMut<'w, MinimapPanState>,
    settings: ResMut<'w, AppSettings>,
    save_state: ResMut<'w, SaveRuntimeState>,
    player_input: ResMut<'w, PlayerInput>,
    sim_time: Res<'w, Time<Fixed>>,
    config: Res<'w, WorldConfig>,
    active_sector: Res<'w, ActiveSector>,
    reserve_state: Res<'w, EmpireReserveState>,
    progression: Res<'w, PlayerProgression>,
    loadout: Res<'w, PlayerLoadout>,
    ammo: Res<'w, AmmoStock>,
}

type HubClickQuery<'w, 's> = Query<
    'w,
    's,
    (&'static MiningHub, &'static Health),
    (
        Without<sim::Player>,
        Without<FleetUnit>,
        Without<OutpostFactory>,
    ),
>;

type FactoryClickQuery<'w, 's> = Query<
    'w,
    's,
    (&'static OutpostFactory, &'static Health),
    (Without<sim::Player>, Without<FleetUnit>, Without<MiningHub>),
>;

#[derive(SystemParam)]
pub(super) struct UiClickQueries<'w, 's> {
    player: Query<'w, 's, (&'static sim::Position2D, &'static LastHitTime), With<sim::Player>>,
    fleet: Query<'w, 's, (&'static FleetUnit, &'static Health), Without<sim::Player>>,
    hubs: HubClickQuery<'w, 's>,
    factories: FactoryClickQuery<'w, 's>,
    actions: Query<'w, 's, &'static UiAction>,
    empire_cache: Res<'w, EmpireOverviewCache>,
    sector_registry: Res<'w, SectorRegistry>,
    transit_registry: Res<'w, FleetTransitRegistry>,
    conquest_state: Res<'w, ConquestState>,
}

pub(super) fn handle_ui_button_clicks(
    mut click: On<PointerClick>,
    mut commands: Commands,
    mut res: UiActionResources,
    mut msgs: UiActionMessages,
    queries: UiClickQueries,
) {
    let Ok(action) = queries.actions.get(click.entity) else {
        return;
    };
    click.propagate(false);

    let result = match action {
        UiAction::ToggleControlMode
        | UiAction::ToggleControls
        | UiAction::ToggleDevBar
        | UiAction::OpenShop
        | UiAction::OpenHangar
        | UiAction::OpenSettings
        | UiAction::OpenEmpire
        | UiAction::SelectEmpireTab(_)
        | UiAction::OpenEmpireForAlert { .. }
        | UiAction::DismissAlert(_)
        | UiAction::CloseModal
        | UiAction::SelectShopTab(_)
        | UiAction::SelectAmmo(_)
        | UiAction::CycleWeaponEmitter
        | UiAction::ToggleOutpostBar
        | UiAction::Dev(_) => handle_navigation_and_misc(action, &mut res, &mut msgs, &queries),

        UiAction::BuyItem(_)
        | UiAction::BuyReactor(_)
        | UiAction::BuyAmmo(_)
        | UiAction::BuyWeaponEmitter(_)
        | UiAction::SelectWeaponEmitter(_)
        | UiAction::BuyShieldModulator(_)
        | UiAction::SelectShieldModulator(_)
        | UiAction::BuyShipHull(_)
        | UiAction::SelectShipHull(_)
        | UiAction::BuySystemUpgrade(_)
        | UiAction::BuyAutoRocketCpu
        | UiAction::ToggleAutoRocketCpu
        | UiAction::ToggleEquip(_)
        | UiAction::UpgradeItem(_) => {
            let can_switch_modulator =
                player_can_swap_loadout(queries.player.single().ok(), &res.config, &res.sim_time);
            shop_hangar::handle_shop_and_hangar(action, &res, &mut msgs, can_switch_modulator)
        }

        UiAction::RecruitFleetUnit(_)
        | UiAction::DismissFleetUnit(_)
        | UiAction::SetFleetStance(_)
        | UiAction::ArmTurretPlacement(_)
        | UiAction::ArmOutpostPlacement(_)
        | UiAction::StartDefenseWaveEarly
        | UiAction::ExtractDefenseGate
        | UiAction::ContinueDefenseEndless => {
            handle_fleet_and_defense(action, &mut res, &mut msgs, &queries)
        }

        UiAction::UpgradeSelectedHub
        | UiAction::RepairSelectedHub
        | UiAction::SellSelectedHub
        | UiAction::AssignSelectedToHub
        | UiAction::RecallHubGarrisonToWing
        | UiAction::DeployReserveToSelectedHub { .. }
        | UiAction::RecallSelectedHubToReserve
        | UiAction::SetSelectedForgeRecipe(_)
        | UiAction::SetSelectedShipyardRecipe(_)
        | UiAction::ToggleSelectedFactoryPaused
        | UiAction::ToggleSelectedShipyardOutputMode
        | UiAction::RepairSelectedFactory
        | UiAction::SellSelectedFactory => {
            outpost::handle_outpost_inspectors(action, &mut res, &mut msgs, &queries)
        }

        UiAction::SelectRedeploySource { .. }
        | UiAction::SelectRedeployDest { .. }
        | UiAction::DispatchTroops { .. }
        | UiAction::ToggleGlobalShipyardPause
        | UiAction::DeployReserveToOutpost { .. }
        | UiAction::RecallOutpostToReserve { .. }
        | UiAction::RepairOutpost { .. }
        | UiAction::LaunchSectorSweep { .. }
        | UiAction::ToggleSectorAutoReinforce { .. }
        | UiAction::CancelSectorSweep { .. }
        | UiAction::LaunchReplaySiege(_)
        | UiAction::AssignSelectedToSweep => {
            empire::handle_empire_and_sweep(action, &mut res, &mut msgs, &queries)
        }

        UiAction::SetUiScale(_)
        | UiAction::SetCameraZoom(_)
        | UiAction::SetFpsLimit(_)
        | UiAction::SetBloomPreset(_)
        | UiAction::SetScreenShake(_)
        | UiAction::SetShowFpsOverlay(_)
        | UiAction::SetShowDamageNumbers(_)
        | UiAction::SetMinimapSize(_)
        | UiAction::ShrinkMinimap
        | UiAction::GrowMinimap
        | UiAction::SetShowShipBars(_)
        | UiAction::SetShowFleetStrip(_)
        | UiAction::SetShowModePill(_)
        | UiAction::SetShowControlsButton(_)
        | UiAction::SetAudioMasterEnabled(_)
        | UiAction::SetAudioMasterVolume(_)
        | UiAction::SetAudioCategory { .. }
        | UiAction::ResetSettings
        | UiAction::SelectSettingsTab(_)
        | UiAction::SaveNow
        | UiAction::ExportSave
        | UiAction::RefreshSaveList
        | UiAction::ImportSaveFile(_)
        | UiAction::ResetProgressClick => {
            shop_hangar::handle_settings_and_save(action, &mut res, &mut msgs)
        }
    };

    let Some((flash_color, sound_event)) = result else {
        return;
    };
    if let Some(ev) = sound_event {
        msgs.ui_sound.write(ev);
    }
    commands
        .entity(click.entity)
        .try_insert(UiClickFlash::new(flash_color));
}

fn handle_navigation_and_misc(
    action: &UiAction,
    res: &mut UiActionResources,
    msgs: &mut UiActionMessages,
    queries: &UiClickQueries,
) -> ClickResult {
    let out = match action {
        UiAction::ToggleControlMode => {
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
            let flash = if *res.control_mode == ControlMode::TacticalCommand {
                FLASH_AMBER
            } else {
                FLASH_CYAN
            };
            (flash, None)
        }
        UiAction::ToggleControls => {
            res.ui_state.show_controls = !res.ui_state.show_controls;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ToggleDevBar => {
            res.ui_state.show_dev_bar = !res.ui_state.show_dev_bar;
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::ToggleOutpostBar => {
            res.ui_state.show_outpost_bar = !res.ui_state.show_outpost_bar;
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::OpenShop => {
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
                return None;
            }
            res.ui_state.active_modal = ActiveModal::Shop;
            res.ui_state.modal_dirty = true;
            (FLASH_GREEN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenHangar => {
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
                return None;
            }
            res.ui_state.active_modal = ActiveModal::Hangar;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenSettings => {
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
                return None;
            }
            res.ui_state.active_modal = if res.ui_state.active_modal == ActiveModal::Settings {
                ActiveModal::None
            } else {
                res.save_state.cached_save_files = list_save_files();
                ActiveModal::Settings
            };
            res.save_state.reset_confirm_armed = false;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenEmpire => {
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
                return None;
            }
            res.ui_state.active_modal = if res.ui_state.active_modal == ActiveModal::Empire {
                ActiveModal::None
            } else {
                ActiveModal::Empire
            };
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectEmpireTab(tab) => {
            res.ui_state.empire_tab = *tab;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenEmpireForAlert {
            sector,
            hub_id,
            alert_id,
        } => {
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
                return None;
            }
            res.ui_state.active_modal = ActiveModal::Empire;
            res.ui_state.empire_tab = EmpireTab::Outposts;
            res.ui_state.empire_highlight_hub = hub_id.map(|id| (*sector, id));
            res.ui_state.modal_dirty = true;
            res.alert_feed.dismiss(*alert_id);
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::DismissAlert(alert_id) => {
            res.alert_feed.dismiss(*alert_id);
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::CloseModal => {
            if res.ui_state.active_modal == ActiveModal::DefenseVictory {
                return None;
            }
            res.ui_state.active_modal = ActiveModal::None;
            res.save_state.reset_confirm_armed = false;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectShopTab(tab) => {
            res.ui_state.shop_tab = *tab;
            res.ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectAmmo(ammo_type) => {
            res.player_input.selected_ammo = *ammo_type;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::CycleWeaponEmitter => {
            if res.loadout.unlocked_weapon_emitters.len() > 1 {
                let next = next_unlocked_weapon_emitter(
                    res.loadout.active_weapon_emitter,
                    &res.loadout.unlocked_weapon_emitters,
                );
                msgs.cycle_emitter.write(CycleWeaponEmitterMessage);
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    format!("Weapon Emitter: {}", weapon_emitter_def(next).name),
                );
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else {
                toast(
                    &mut msgs.toasts,
                    ToastKind::Info,
                    "Only Pulse Emitter unlocked (Unlock more in Shop [B])",
                );
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            }
        }
        UiAction::Dev(cmd) => {
            msgs.dev_cmd.write(*cmd);
            let msg = match *cmd {
                DevCommandMessage::AddResources { .. } => "+100k Credits & +200 Scrap",
                DevCommandMessage::RefillAllAmmo => "All Ammo Refilled",
                DevCommandMessage::FullHeal => "Hull & Shields Restored",
                DevCommandMessage::SpawnJuggernautNearPlayer => "Juggernaut Spawned",
                DevCommandMessage::SpawnTestFleetWing => "Test Fleet Wing Deployed",
                DevCommandMessage::GrantIndustryResources => "+2,000 Ore Granted",
                DevCommandMessage::SpawnGarrisonArmy => "Garrison Army (+24) Deployed",
                DevCommandMessage::SpawnBoss(_) => "Boss Threat Spawned",
                DevCommandMessage::SkipToDefenseWave10 => {
                    if res.active_sector.current == domain::sector::SectorId::DefenseGate {
                        "Skipped to Wave 10 Prep (Warden Boss)"
                    } else {
                        "Enter Galaxy Defense Gate first"
                    }
                }
                DevCommandMessage::WarpToStronghold => {
                    if domain::stronghold::sector_is_conquerable(res.active_sector.current) {
                        "Warped near Sector Stronghold"
                    } else {
                        "Enter Amber Belt or Crimson Rift first"
                    }
                }
            };
            toast(&mut msgs.toasts, ToastKind::Success, msg);
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        _ => return None,
    };
    Some(out)
}

fn handle_fleet_and_defense(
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
                        "Dismissed {} (+{} C)",
                        fleet_unit_stats(unit.kind).display_name,
                        refund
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
            let order_kind = match *stance {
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
            msgs.issue_fleet_order.write(IssueFleetOrderMessage {
                unit_ids: Vec::new(),
                order_kind,
            });
            let flash = match *stance {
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
    }
}
