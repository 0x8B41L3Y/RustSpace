//! Test Group B: Compile-time exhaustive coverage of every `UiAction` variant.
//!
//! ZERO wildcard `_` arms exist in `verify_ui_action`: adding any new `UiAction` variant
//! fails compilation in `cargo test -p app` until wired and asserted here.

use std::collections::HashSet;
use std::mem::discriminant;

use app::input::{ControlMode, FleetSelection};
use app::save_io::{SaveRuntimeState, SaveUiCommand};
use app::settings::AppSettings;
use app::ui::{ActiveModal, HudAlertFeed, UiAction, UiState};
use bevy::prelude::*;
use domain::empire::AlertSeverity;
use domain::quests::{ContextualHintId, QuestId};
use domain::sector::SectorId;
use domain::settings::{BloomPreset, MinimapSize};
use sim::{
    AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage, CancelSectorSweepMessage,
    ClaimAllQuestsMessage, ClaimQuestMessage, ContinueDefenseEndlessMessage,
    CycleWeaponEmitterMessage, DeployFromReserveMessage, DevCommandMessage,
    DismissFleetUnitMessage, DispatchCrossSectorTransitMessage, EmpireAlertMessage,
    ExtractDefenseGateMessage, IssueStanceOrderMessage, LaunchReplaySiegeMessage,
    LaunchSectorSweepMessage, MarkHintSeenMessage, PinQuestMessage, PlayerInput, PlayerLoadout,
    PurchaseAmmoPackMessage, PurchaseAutoRocketCpuMessage, PurchaseItemMessage,
    PurchaseReactorMessage, PurchaseShieldModulatorMessage, PurchaseShipHullMessage,
    PurchaseSystemUpgradeMessage, PurchaseWeaponEmitterMessage, QuestState,
    RecallGarrisonToWingMessage, RecallToReserveMessage, RecruitFleetUnitMessage,
    RepairOutpostAllMessage, RepairStructureMessage, ResetHintsMessage,
    SelectShieldModulatorMessage, SelectShipHullMessage, SelectWeaponEmitterMessage,
    SellOutpostStructureMessage, SetFactoryPausedMessage, SetFactoryRecipeMessage,
    SetFleetStanceMessage, SetGlobalShipyardPauseMessage, SetShipyardOutputModeMessage,
    StartDefenseWaveEarlyMessage, ToggleAutoRocketCpuMessage, ToggleEquipMessage,
    ToggleSectorAutoReinforceMessage, UpgradeItemMessage, UpgradeMiningHubMessage,
};

use super::actions_setup::{
    TEST_FACTORY_ID, TEST_HUB_ID, TEST_WING_UNIT_ID, all_ui_actions, seed_rich_action_world,
};
use super::harness::HeadlessClientHarness;

fn assert_click_emits<M: Message>(h: &mut HeadlessClientHarness, action: UiAction) {
    h.clear_messages::<M>();
    h.click_action(action);
    assert_eq!(h.message_count::<M>(), 1);
}

/// Exhaustive compile-time + runtime verification of EVERY `UiAction` variant (ZERO `_` wildcard!).
fn verify_ui_action(h: &mut HeadlessClientHarness, action: UiAction) {
    {
        let mut ui = h.app.world_mut().resource_mut::<UiState>();
        ui.active_modal = ActiveModal::None;
        ui.modal_dirty = false;
    }
    {
        let mut sel = h.app.world_mut().resource_mut::<FleetSelection>();
        sel.selected_hub_id = Some(TEST_HUB_ID);
        sel.selected_factory_id = Some(TEST_FACTORY_ID);
        sel.set_selected(vec![TEST_WING_UNIT_ID]);
    }

    match action {
        UiAction::ToggleControlMode => {
            *h.app.world_mut().resource_mut::<ControlMode>() = ControlMode::Pilot;
            h.click_action(UiAction::ToggleControlMode);
            assert_eq!(
                *h.app.world().resource::<ControlMode>(),
                ControlMode::TacticalCommand
            );
        }
        UiAction::ToggleControls => {
            let before = h.app.world().resource::<UiState>().show_controls;
            h.click_action(UiAction::ToggleControls);
            assert_ne!(h.app.world().resource::<UiState>().show_controls, before);
        }
        UiAction::ToggleDevBar => {
            let before = h.app.world().resource::<UiState>().show_dev_bar;
            h.click_action(UiAction::ToggleDevBar);
            assert_ne!(h.app.world().resource::<UiState>().show_dev_bar, before);
        }
        UiAction::OpenShop => {
            h.click_action(UiAction::OpenShop);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::Shop
            );
        }
        UiAction::OpenHangar => {
            h.click_action(UiAction::OpenHangar);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::Hangar
            );
        }
        UiAction::OpenSettings => {
            h.click_action(UiAction::OpenSettings);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::Settings
            );
        }
        UiAction::OpenEmpire => {
            h.click_action(UiAction::OpenEmpire);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::Empire
            );
        }
        UiAction::OpenQuests => {
            h.click_action(UiAction::OpenQuests);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::Quests
            );
        }
        UiAction::TogglePinnedTracker => {
            let before = h.app.world().resource::<UiState>().pinned_tracker_collapsed;
            h.click_action(UiAction::TogglePinnedTracker);
            assert_ne!(
                h.app.world().resource::<UiState>().pinned_tracker_collapsed,
                before
            );
        }
        UiAction::DismissHint => {
            h.app.world_mut().resource_mut::<UiState>().active_hint = Some(ContextualHintId::Shop);
            assert_click_emits::<MarkHintSeenMessage>(h, UiAction::DismissHint);
            assert!(h.app.world().resource::<UiState>().active_hint.is_none());
        }
        UiAction::SelectQuestsTab(tab) => {
            h.click_action(UiAction::SelectQuestsTab(tab));
            assert_eq!(h.app.world().resource::<UiState>().quests_tab, tab);
        }
        UiAction::QuestsPagePrev => {
            h.app.world_mut().resource_mut::<UiState>().quests_page = 1;
            h.click_action(UiAction::QuestsPagePrev);
            assert_eq!(h.app.world().resource::<UiState>().quests_page, 0);
        }
        UiAction::QuestsPageNext => {
            h.app.world_mut().resource_mut::<UiState>().quests_page = 0;
            h.click_action(UiAction::QuestsPageNext);
            assert_eq!(h.app.world().resource::<UiState>().quests_page, 1);
        }
        UiAction::ClaimQuest(id) => {
            assert_click_emits::<ClaimQuestMessage>(h, UiAction::ClaimQuest(id));
        }
        UiAction::ClaimAllQuests => {
            h.app
                .world_mut()
                .resource_mut::<QuestState>()
                .data
                .complete_quest(QuestId::FlightCheck);
            assert_click_emits::<ClaimAllQuestsMessage>(h, UiAction::ClaimAllQuests);
        }
        UiAction::PinQuest(id) => {
            assert_click_emits::<PinQuestMessage>(h, UiAction::PinQuest(id));
        }
        UiAction::SelectEmpireTab(tab) => {
            h.click_action(UiAction::SelectEmpireTab(tab));
            assert_eq!(h.app.world().resource::<UiState>().empire_tab, tab);
        }
        UiAction::SelectRedeploySource { sector, hub_id } => {
            h.app
                .world_mut()
                .resource_mut::<UiState>()
                .empire_redeploy_source = None;
            h.click_action(UiAction::SelectRedeploySource { sector, hub_id });
            assert_eq!(
                h.app.world().resource::<UiState>().empire_redeploy_source,
                Some((sector, hub_id))
            );
        }
        UiAction::SelectRedeployDest { sector, hub_id } => {
            h.click_action(UiAction::SelectRedeployDest { sector, hub_id });
            assert_eq!(
                h.app.world().resource::<UiState>().empire_redeploy_dest,
                Some((sector, hub_id))
            );
        }
        a @ UiAction::DispatchTroops { .. } => {
            assert_click_emits::<DispatchCrossSectorTransitMessage>(h, a);
        }
        UiAction::OpenEmpireForAlert {
            sector,
            hub_id,
            alert_id,
        } => {
            h.app
                .world_mut()
                .resource_mut::<HudAlertFeed>()
                .push(&EmpireAlertMessage {
                    severity: AlertSeverity::Warning,
                    sector,
                    hub_id,
                    title: "Alert".to_string(),
                    detail: "Test".to_string(),
                });
            h.click_action(UiAction::OpenEmpireForAlert {
                sector,
                hub_id,
                alert_id,
            });
            let ui = h.app.world().resource::<UiState>();
            assert_eq!(ui.active_modal, ActiveModal::Empire);
            assert_eq!(ui.empire_highlight_hub, hub_id.map(|id| (sector, id)));
        }
        UiAction::DismissAlert(alert_id) => {
            {
                let mut feed = h.app.world_mut().resource_mut::<HudAlertFeed>();
                feed.clear();
                feed.push(&EmpireAlertMessage {
                    severity: AlertSeverity::Logistics,
                    sector: SectorId::AmberBelt,
                    hub_id: None,
                    title: "Dismiss Me".to_string(),
                    detail: "Test".to_string(),
                });
            }
            h.click_action(UiAction::DismissAlert(alert_id));
            assert!(h.app.world().resource::<HudAlertFeed>().is_empty());
        }
        UiAction::CloseModal => {
            h.app.world_mut().resource_mut::<UiState>().active_modal = ActiveModal::Shop;
            h.click_action(UiAction::CloseModal);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::None
            );
        }
        UiAction::SelectShopTab(tab) => {
            h.click_action(UiAction::SelectShopTab(tab));
            assert_eq!(h.app.world().resource::<UiState>().shop_tab, tab);
        }
        UiAction::SelectAmmo(ammo) => {
            h.click_action(UiAction::SelectAmmo(ammo));
            assert_eq!(h.app.world().resource::<PlayerInput>().selected_ammo, ammo);
        }
        a @ UiAction::CycleWeaponEmitter => assert_click_emits::<CycleWeaponEmitterMessage>(h, a),
        a @ UiAction::BuyWeaponEmitter(_) => {
            assert_click_emits::<PurchaseWeaponEmitterMessage>(h, a)
        }
        a @ UiAction::SelectWeaponEmitter(_) => {
            assert_click_emits::<SelectWeaponEmitterMessage>(h, a)
        }
        a @ UiAction::BuyShieldModulator(_) => {
            assert_click_emits::<PurchaseShieldModulatorMessage>(h, a)
        }
        a @ UiAction::SelectShieldModulator(_) => {
            assert_click_emits::<SelectShieldModulatorMessage>(h, a)
        }
        a @ UiAction::BuyItem(_) => assert_click_emits::<PurchaseItemMessage>(h, a),
        a @ UiAction::BuyReactor(_) => assert_click_emits::<PurchaseReactorMessage>(h, a),
        a @ UiAction::BuyAmmo(_) => assert_click_emits::<PurchaseAmmoPackMessage>(h, a),
        a @ UiAction::BuyShipHull(_) => assert_click_emits::<PurchaseShipHullMessage>(h, a),
        a @ UiAction::SelectShipHull(_) => assert_click_emits::<SelectShipHullMessage>(h, a),
        a @ UiAction::RecruitFleetUnit(_) => assert_click_emits::<RecruitFleetUnitMessage>(h, a),
        a @ UiAction::DismissFleetUnit(_) => assert_click_emits::<DismissFleetUnitMessage>(h, a),
        a @ UiAction::SetFleetStance(_) => {
            h.clear_messages::<SetFleetStanceMessage>();
            h.clear_messages::<IssueStanceOrderMessage>();
            h.click_action(a);
            assert_eq!(h.message_count::<SetFleetStanceMessage>(), 1);
            assert_eq!(h.message_count::<IssueStanceOrderMessage>(), 1);
        }
        UiAction::ArmTurretPlacement(kind) => {
            h.click_action(UiAction::ArmTurretPlacement(kind));
            assert_eq!(
                h.app.world().resource::<FleetSelection>().pending_turret,
                Some(kind)
            );
        }
        UiAction::ToggleOutpostBar => {
            let before = h.app.world().resource::<UiState>().show_outpost_bar;
            h.click_action(UiAction::ToggleOutpostBar);
            assert_ne!(h.app.world().resource::<UiState>().show_outpost_bar, before);
        }
        UiAction::ArmOutpostPlacement(kind) => {
            h.click_action(UiAction::ArmOutpostPlacement(kind));
            assert_eq!(
                h.app
                    .world()
                    .resource::<FleetSelection>()
                    .pending_outpost_structure,
                Some(kind)
            );
        }
        a @ UiAction::UpgradeSelectedHub => assert_click_emits::<UpgradeMiningHubMessage>(h, a),
        a @ UiAction::RepairSelectedHub => assert_click_emits::<RepairStructureMessage>(h, a),
        a @ UiAction::SellSelectedHub => {
            assert_click_emits::<SellOutpostStructureMessage>(h, a);
            assert!(
                h.app
                    .world()
                    .resource::<FleetSelection>()
                    .selected_hub_id
                    .is_none()
            );
        }
        a @ UiAction::AssignSelectedToHub => {
            assert_click_emits::<AssignFleetToGarrisonMessage>(h, a)
        }
        a @ UiAction::RecallHubGarrisonToWing => {
            assert_click_emits::<RecallGarrisonToWingMessage>(h, a)
        }
        a @ UiAction::DeployReserveToSelectedHub { .. } => {
            assert_click_emits::<DeployFromReserveMessage>(h, a)
        }
        a @ UiAction::RecallSelectedHubToReserve => {
            assert_click_emits::<RecallToReserveMessage>(h, a)
        }
        a @ UiAction::SetSelectedForgeRecipe(_) => {
            assert_click_emits::<SetFactoryRecipeMessage>(h, a)
        }
        a @ UiAction::SetSelectedShipyardRecipe(_) => {
            assert_click_emits::<SetFactoryRecipeMessage>(h, a)
        }
        a @ UiAction::ToggleSelectedFactoryPaused => {
            assert_click_emits::<SetFactoryPausedMessage>(h, a)
        }
        a @ UiAction::ToggleSelectedShipyardOutputMode => {
            assert_click_emits::<SetShipyardOutputModeMessage>(h, a)
        }
        a @ UiAction::ToggleGlobalShipyardPause => {
            assert_click_emits::<SetGlobalShipyardPauseMessage>(h, a)
        }
        a @ UiAction::DeployReserveToOutpost { .. } => {
            assert_click_emits::<DeployFromReserveMessage>(h, a)
        }
        a @ UiAction::RecallOutpostToReserve { .. } => {
            assert_click_emits::<RecallToReserveMessage>(h, a)
        }
        a @ UiAction::RepairOutpost { .. } => assert_click_emits::<RepairOutpostAllMessage>(h, a),
        a @ UiAction::LaunchSectorSweep { .. } => {
            assert_click_emits::<LaunchSectorSweepMessage>(h, a)
        }
        a @ UiAction::ToggleSectorAutoReinforce { .. } => {
            assert_click_emits::<ToggleSectorAutoReinforceMessage>(h, a)
        }
        a @ UiAction::CancelSectorSweep { .. } => {
            assert_click_emits::<CancelSectorSweepMessage>(h, a)
        }
        a @ UiAction::LaunchReplaySiege(_) => assert_click_emits::<LaunchReplaySiegeMessage>(h, a),
        a @ UiAction::AssignSelectedToSweep => {
            assert_click_emits::<AssignUnitsToSweepMessage>(h, a)
        }
        a @ UiAction::RepairSelectedFactory => assert_click_emits::<RepairStructureMessage>(h, a),
        a @ UiAction::SellSelectedFactory => {
            assert_click_emits::<SellOutpostStructureMessage>(h, a);
            assert!(
                h.app
                    .world()
                    .resource::<FleetSelection>()
                    .selected_factory_id
                    .is_none()
            );
        }
        a @ UiAction::StartDefenseWaveEarly => {
            assert_click_emits::<StartDefenseWaveEarlyMessage>(h, a)
        }
        a @ UiAction::ExtractDefenseGate => {
            h.app.world_mut().resource_mut::<UiState>().active_modal = ActiveModal::DefenseVictory;
            assert_click_emits::<ExtractDefenseGateMessage>(h, a);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::None
            );
        }
        a @ UiAction::ContinueDefenseEndless => {
            h.app.world_mut().resource_mut::<UiState>().active_modal = ActiveModal::DefenseVictory;
            assert_click_emits::<ContinueDefenseEndlessMessage>(h, a);
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::None
            );
        }
        a @ UiAction::BuySystemUpgrade(_) => {
            assert_click_emits::<PurchaseSystemUpgradeMessage>(h, a)
        }
        a @ UiAction::BuyAutoRocketCpu => assert_click_emits::<PurchaseAutoRocketCpuMessage>(h, a),
        a @ UiAction::ToggleAutoRocketCpu => {
            h.app
                .world_mut()
                .resource_mut::<PlayerLoadout>()
                .auto_rocket_cpu_unlocked = true;
            assert_click_emits::<ToggleAutoRocketCpuMessage>(h, a);
        }
        a @ UiAction::ToggleEquip(_) => assert_click_emits::<ToggleEquipMessage>(h, a),
        a @ UiAction::UpgradeItem(_) => assert_click_emits::<UpgradeItemMessage>(h, a),
        UiAction::SetUiScale(scale) => {
            h.click_action(UiAction::SetUiScale(scale));
            assert!((h.app.world().resource::<AppSettings>().ui_scale - scale).abs() < 0.01);
        }
        UiAction::SetCameraZoom(zoom) => {
            h.click_action(UiAction::SetCameraZoom(zoom));
            assert!((h.app.world().resource::<AppSettings>().camera_zoom - zoom).abs() < 0.01);
        }
        UiAction::SetFpsLimit(limit) => {
            h.click_action(UiAction::SetFpsLimit(limit));
            assert_eq!(h.app.world().resource::<AppSettings>().fps_limit, limit);
        }
        UiAction::SetBloomPreset(preset) => {
            h.click_action(UiAction::SetBloomPreset(preset));
            assert_eq!(h.app.world().resource::<AppSettings>().bloom_preset, preset);
        }
        UiAction::ChooseFirstBootGraphicsPreset(preset) => {
            h.app.world_mut().resource_mut::<UiState>().active_modal =
                ActiveModal::GraphicsFirstBoot;
            h.click_action(UiAction::ChooseFirstBootGraphicsPreset(preset));
            assert!(
                h.app
                    .world()
                    .resource::<AppSettings>()
                    .graphics_preset_chosen
            );
            assert_eq!(
                h.app.world().resource::<UiState>().active_modal,
                ActiveModal::None
            );
        }
        UiAction::ApplyGraphicsPreset(preset) => {
            h.click_action(UiAction::ApplyGraphicsPreset(preset));
            assert_eq!(
                h.app.world().resource::<AppSettings>().bloom_preset,
                BloomPreset::Off
            );
        }
        UiAction::SetBackdropQuality(q) => {
            h.click_action(UiAction::SetBackdropQuality(q));
            assert_eq!(
                h.app
                    .world()
                    .resource::<AppSettings>()
                    .graphics
                    .backdrop_quality,
                q
            );
        }
        UiAction::SetShieldShaderMode(m) => {
            h.click_action(UiAction::SetShieldShaderMode(m));
            assert_eq!(
                h.app
                    .world()
                    .resource::<AppSettings>()
                    .graphics
                    .shield_shaders,
                m
            );
        }
        UiAction::SetRibbonQuality(q) => {
            h.click_action(UiAction::SetRibbonQuality(q));
            assert_eq!(
                h.app
                    .world()
                    .resource::<AppSettings>()
                    .graphics
                    .engine_ribbons,
                q
            );
        }
        UiAction::SetLightPoolMode(m) => {
            h.click_action(UiAction::SetLightPoolMode(m));
            assert_eq!(
                h.app.world().resource::<AppSettings>().graphics.light_pools,
                m
            );
        }
        UiAction::SetArticulatedParts(enabled) => {
            h.click_action(UiAction::SetArticulatedParts(enabled));
            assert_eq!(
                h.app
                    .world()
                    .resource::<AppSettings>()
                    .graphics
                    .articulated_parts,
                enabled
            );
        }
        UiAction::SetVfxDensity(d) => {
            h.click_action(UiAction::SetVfxDensity(d));
            assert_eq!(
                h.app.world().resource::<AppSettings>().graphics.vfx_density,
                d
            );
        }
        UiAction::SetScreenShake(enabled) => {
            h.click_action(UiAction::SetScreenShake(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().screen_shake,
                enabled
            );
        }
        UiAction::SetShowFpsOverlay(enabled) => {
            h.click_action(UiAction::SetShowFpsOverlay(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().show_fps_overlay,
                enabled
            );
        }
        UiAction::SetShowDamageNumbers(enabled) => {
            h.click_action(UiAction::SetShowDamageNumbers(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().show_damage_numbers,
                enabled
            );
        }
        UiAction::SetShowTooltips(enabled) => {
            h.click_action(UiAction::SetShowTooltips(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().show_tooltips,
                enabled
            );
        }
        UiAction::SetShowHints(enabled) => {
            h.click_action(UiAction::SetShowHints(enabled));
            assert_eq!(h.app.world().resource::<AppSettings>().show_hints, enabled);
        }
        a @ UiAction::ResetHints => assert_click_emits::<ResetHintsMessage>(h, a),
        UiAction::SetMinimapSize(size) => {
            h.app
                .world_mut()
                .resource_mut::<AppSettings>()
                .hud
                .minimap_size = MinimapSize::Normal;
            h.click_action(UiAction::SetMinimapSize(size));
            assert_eq!(
                h.app.world().resource::<AppSettings>().hud.minimap_size,
                size
            );
        }
        UiAction::ShrinkMinimap => {
            h.app
                .world_mut()
                .resource_mut::<AppSettings>()
                .hud
                .minimap_size = MinimapSize::Large;
            h.click_action(UiAction::ShrinkMinimap);
            assert_eq!(
                h.app.world().resource::<AppSettings>().hud.minimap_size,
                MinimapSize::Normal
            );
        }
        UiAction::GrowMinimap => {
            h.app
                .world_mut()
                .resource_mut::<AppSettings>()
                .hud
                .minimap_size = MinimapSize::Normal;
            h.click_action(UiAction::GrowMinimap);
            assert_eq!(
                h.app.world().resource::<AppSettings>().hud.minimap_size,
                MinimapSize::Large
            );
        }
        UiAction::SetShowShipBars(enabled) => {
            h.click_action(UiAction::SetShowShipBars(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().hud.show_ship_bars,
                enabled
            );
        }
        UiAction::SetShowFleetStrip(enabled) => {
            h.click_action(UiAction::SetShowFleetStrip(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().hud.show_fleet_strip,
                enabled
            );
        }
        UiAction::SetShowModePill(enabled) => {
            h.click_action(UiAction::SetShowModePill(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().hud.show_mode_pill,
                enabled
            );
        }
        UiAction::SetShowControlsButton(enabled) => {
            h.click_action(UiAction::SetShowControlsButton(enabled));
            assert_eq!(
                h.app
                    .world()
                    .resource::<AppSettings>()
                    .hud
                    .show_controls_button,
                enabled
            );
        }
        UiAction::SetAudioMasterEnabled(enabled) => {
            h.click_action(UiAction::SetAudioMasterEnabled(enabled));
            assert_eq!(
                h.app.world().resource::<AppSettings>().audio.master_enabled,
                enabled
            );
        }
        UiAction::SetAudioMasterVolume(vol) => {
            h.click_action(UiAction::SetAudioMasterVolume(vol));
            assert!(
                (h.app.world().resource::<AppSettings>().audio.master_volume - vol).abs() < 0.01
            );
        }
        UiAction::SetAudioCategory { category, enabled } => {
            h.click_action(UiAction::SetAudioCategory { category, enabled });
            assert_eq!(
                h.app.world().resource::<AppSettings>().audio.weapons_sfx,
                enabled
            );
        }
        UiAction::ResetSettings => {
            h.app.world_mut().resource_mut::<AppSettings>().screen_shake = false;
            h.click_action(UiAction::ResetSettings);
            let s = h.app.world().resource::<AppSettings>();
            assert!(s.screen_shake && s.graphics_preset_chosen);
        }
        UiAction::SelectSettingsTab(tab) => {
            h.click_action(UiAction::SelectSettingsTab(tab));
            assert_eq!(h.app.world().resource::<UiState>().settings_tab, tab);
        }
        a @ UiAction::SaveNow => assert_click_emits::<SaveUiCommand>(h, a),
        a @ UiAction::ExportSave => assert_click_emits::<SaveUiCommand>(h, a),
        a @ UiAction::RefreshSaveList => assert_click_emits::<SaveUiCommand>(h, a),
        a @ UiAction::ImportSaveFile(_) => assert_click_emits::<SaveUiCommand>(h, a),
        UiAction::ResetProgressClick => {
            h.clear_messages::<SaveUiCommand>();
            h.app
                .world_mut()
                .resource_mut::<SaveRuntimeState>()
                .reset_confirm_armed = false;
            h.click_action(UiAction::ResetProgressClick);
            assert!(
                h.app
                    .world()
                    .resource::<SaveRuntimeState>()
                    .reset_confirm_armed
            );
            assert_eq!(h.message_count::<SaveUiCommand>(), 0);
            h.click_action(UiAction::ResetProgressClick);
            assert_eq!(h.message_count::<SaveUiCommand>(), 1);
        }
        a @ UiAction::Dev(_) => assert_click_emits::<DevCommandMessage>(h, a),
    }
}

#[test]
fn exhaustive_ui_action_observer_dispatches_every_variant() {
    let mut h = HeadlessClientHarness::build("actions_exhaustive");
    seed_rich_action_world(&mut h);

    let actions: [UiAction; UiAction::VARIANT_COUNT] = all_ui_actions();
    let unique_discriminants: HashSet<_> = actions.iter().map(discriminant).collect();
    assert_eq!(
        unique_discriminants.len(),
        UiAction::VARIANT_COUNT,
        "all_ui_actions() must contain every unique UiAction variant exactly once (no duplicates or omissions)"
    );

    for action in actions {
        verify_ui_action(&mut h, action);
    }
}
