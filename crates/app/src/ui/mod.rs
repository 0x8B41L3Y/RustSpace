//! Dark sci-fi Bevy 0.20.1 UI overlay: Main HUD, Controls Guide, Collapsible Dev Bar,
//! Bottom Action Bar, Live Minimap, Animated Toasts, and Modals (Shop, Hangar, Settings, Empire).

mod actions;
pub(crate) mod alerts;
mod dev_bar;
mod empire_modal;
mod hangar;
mod hud;
mod minimap;
mod modals;
mod settings_modal;
mod shop;
mod theme;
pub(crate) mod toast;
mod victory_modal;
mod widgets;

pub(crate) use alerts::HudAlertFeed;
pub(crate) use minimap::MinimapPanState;

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use domain::combat::is_destroyed;
use domain::defense::TurretKind;
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats};
use domain::industry::{ForgeRecipe, ShipyardRecipe, StructureKind};
use domain::models::{AmmoPackKind, LaserAmmoType, ShieldModulatorId, WeaponEmitterId};
use domain::progression::{ShipHullId, ShipUpgradeKind};
use domain::sector::SectorId;
use domain::settings::{BloomPreset, FpsLimit, MinimapSize};
use sim::{DevCommandMessage, FleetStance, FleetUnit, Health};

use crate::AppSet;
use crate::audio::AudioCategory;

use theme::{animate_ui_buttons_system, sync_ui_cursor_system};
use toast::{
    ToastSequence, UiToastMessage, animate_toasts_system, handle_toast_messages_system,
    spawn_toast_container,
};
use widgets::spawn_small_button;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveModal {
    #[default]
    None,
    Shop,
    Hangar,
    Settings,
    Empire,
    DefenseVictory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmpireTab {
    #[default]
    Outposts,
    Economy,
    Operations,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShopTab {
    #[default]
    All,
    Ships,
    Fleet,
    Systems,
    Lasers,
    Shields,
    Engines,
    Reactors,
    Ammo,
}

/// Lightweight snapshot of an active Personal Fleet (`FlagshipWing`) unit for Shop/Hangar roster rendering.
#[derive(Debug, Clone, Copy)]
pub(super) struct FleetRosterEntry {
    pub id: u64,
    pub kind: FleetUnitKind,
    pub hp: f32,
    pub max_hp: f32,
    pub shield: f32,
    pub max_shield: f32,
}

/// Shared helper: computes total Personal Fleet (`FlagshipWing`) command capacity used by live units.
/// Strictly excludes `Garrison` and `SectorSweep` units so base defenders never inflate personal CMD.
#[must_use]
pub(super) fn flagship_wing_used_cmd<'a>(
    units: impl IntoIterator<Item = (&'a FleetUnit, &'a Health)>,
) -> u32 {
    units
        .into_iter()
        .filter(|(u, hp)| {
            !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
        })
        .map(|(u, _)| fleet_unit_stats(u.kind).command_cost)
        .sum()
}

/// Shared helper: computes total CMD used by an already-filtered `FlagshipWing` roster slice.
#[must_use]
pub(super) fn fleet_roster_used_cmd(roster: &[FleetRosterEntry]) -> u32 {
    roster
        .iter()
        .map(|u| fleet_unit_stats(u.kind).command_cost)
        .sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Display,
    Hud,
    Audio,
    SaveData,
}

#[derive(Resource, Default)]
pub struct UiState {
    pub active_modal: ActiveModal,
    pub shop_tab: ShopTab,
    pub settings_tab: SettingsTab,
    pub empire_tab: EmpireTab,
    pub empire_redeploy_source: Option<(SectorId, u64)>,
    pub empire_redeploy_dest: Option<(SectorId, u64)>,
    pub empire_highlight_hub: Option<(SectorId, u64)>,
    pub show_controls: bool,
    pub show_dev_bar: bool,
    pub show_outpost_bar: bool,
    pub modal_dirty: bool,
    pub defense_victory_summary: Option<sim::DefenseGateVictoryMessage>,
}

impl UiState {
    /// Clears transient modal, redeploy, highlight, and build-bar UI state on reset/import.
    pub(crate) fn clear_transient_state(&mut self) {
        self.active_modal = ActiveModal::None;
        self.empire_redeploy_source = None;
        self.empire_redeploy_dest = None;
        self.empire_highlight_hub = None;
        self.show_outpost_bar = false;
        self.defense_victory_summary = None;
        self.modal_dirty = true;
    }
}

#[derive(Component)]
pub(super) enum UiAction {
    ToggleControlMode,
    ToggleControls,
    ToggleDevBar,
    OpenShop,
    OpenHangar,
    OpenSettings,
    OpenEmpire,
    SelectEmpireTab(EmpireTab),
    SelectRedeploySource {
        sector: SectorId,
        hub_id: u64,
    },
    SelectRedeployDest {
        sector: SectorId,
        hub_id: u64,
    },
    DispatchTroops {
        from_sector: SectorId,
        from_hub_id: u64,
        to_sector: SectorId,
        to_hub_id: u64,
        vanguards: u32,
        aegis_drones: u32,
        frigates: u32,
    },
    OpenEmpireForAlert {
        sector: SectorId,
        hub_id: Option<u64>,
        alert_id: u64,
    },
    DismissAlert(u64),
    CloseModal,
    SelectShopTab(ShopTab),
    SelectAmmo(LaserAmmoType),
    CycleWeaponEmitter,
    BuyWeaponEmitter(WeaponEmitterId),
    SelectWeaponEmitter(WeaponEmitterId),
    BuyShieldModulator(ShieldModulatorId),
    SelectShieldModulator(ShieldModulatorId),
    BuyItem(String),
    BuyReactor(String),
    BuyAmmo(AmmoPackKind),
    BuyShipHull(ShipHullId),
    SelectShipHull(ShipHullId),
    RecruitFleetUnit(FleetUnitKind),
    DismissFleetUnit(u64),
    SetFleetStance(FleetStance),
    ArmTurretPlacement(TurretKind),
    ToggleOutpostBar,
    ArmOutpostPlacement(StructureKind),
    UpgradeSelectedHub,
    RepairSelectedHub,
    SellSelectedHub,
    AssignSelectedToHub,
    RecallHubGarrisonToWing,
    DeployReserveToSelectedHub {
        vanguards: u32,
        aegis_drones: u32,
        frigates: u32,
        deploy_all: bool,
    },
    RecallSelectedHubToReserve,
    SetSelectedForgeRecipe(ForgeRecipe),
    SetSelectedShipyardRecipe(ShipyardRecipe),
    ToggleSelectedFactoryPaused,
    ToggleSelectedShipyardOutputMode,
    ToggleGlobalShipyardPause,
    DeployReserveToOutpost {
        sector: SectorId,
        hub_id: u64,
        vanguards: u32,
        aegis_drones: u32,
        frigates: u32,
    },
    RecallOutpostToReserve {
        sector: SectorId,
        hub_id: u64,
    },
    RepairOutpost {
        sector: SectorId,
        hub_id: u64,
    },
    LaunchSectorSweep {
        sector: SectorId,
        desired_total: u32,
    },
    ToggleSectorAutoReinforce {
        sector: SectorId,
        auto_reinforce: bool,
    },
    CancelSectorSweep {
        sector: SectorId,
        recall_to_reserve: bool,
    },
    LaunchReplaySiege(SectorId),
    AssignSelectedToSweep,
    RepairSelectedFactory,
    SellSelectedFactory,
    StartDefenseWaveEarly,
    ExtractDefenseGate,
    ContinueDefenseEndless,
    BuySystemUpgrade(ShipUpgradeKind),
    BuyAutoRocketCpu,
    ToggleAutoRocketCpu,
    ToggleEquip(String),
    UpgradeItem(String),
    SetUiScale(f32),
    SetCameraZoom(f32),
    SetFpsLimit(FpsLimit),
    SetBloomPreset(BloomPreset),
    SetScreenShake(bool),
    SetShowFpsOverlay(bool),
    SetShowDamageNumbers(bool),
    SetMinimapSize(MinimapSize),
    ShrinkMinimap,
    GrowMinimap,
    SetShowShipBars(bool),
    SetShowFleetStrip(bool),
    SetShowModePill(bool),
    SetShowControlsButton(bool),
    SetAudioMasterEnabled(bool),
    SetAudioMasterVolume(f32),
    SetAudioCategory {
        category: AudioCategory,
        enabled: bool,
    },
    ResetSettings,
    SelectSettingsTab(SettingsTab),
    SaveNow,
    ExportSave,
    RefreshSaveList,
    ImportSaveFile(String),
    ResetProgressClick,
    Dev(DevCommandMessage),
}

#[derive(Component)]
pub(super) struct ModalRoot;

/// Returns `true` when any modal is open or the pointer is hovering/pressing a UI button.
#[must_use]
pub fn ui_blocks_world_input(
    ui_state: &UiState,
    hovered_q: &Query<(&Hovered, Has<Pressed>), With<UiButton>>,
) -> bool {
    if ui_state.active_modal != ActiveModal::None {
        return true;
    }
    hovered_q
        .iter()
        .any(|(hovered, pressed)| hovered.get() || pressed)
}

pub struct GameUiPlugin;

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiState>()
            .init_resource::<ToastSequence>()
            .init_resource::<alerts::HudAlertFeed>()
            .init_resource::<hud::HudAnimationState>()
            .init_resource::<minimap::MinimapBlipPool>()
            .init_resource::<MinimapPanState>()
            .add_message::<UiToastMessage>()
            .add_observer(actions::handle_ui_button_clicks)
            .add_systems(
                Startup,
                (
                    hud::spawn_main_hud,
                    spawn_toast_container,
                    alerts::spawn_alert_stack_container,
                ),
            )
            .add_systems(
                Update,
                minimap::minimap_click_to_pan_system
                    .in_set(AppSet::Input)
                    .before(crate::input::bridge_os_input),
            )
            .add_systems(
                Update,
                (
                    (
                        modals::handle_defense_victory_system,
                        modals::handle_ui_hotkeys,
                        modals::sync_sim_pause,
                        hud::sync_hud_visibility_system,
                        hud::update_control_mode_pill_system,
                        hud::update_hud_telemetry_bars_system,
                        hud::update_hud_action_bar_system,
                        hud::update_fleet_stance_bar_system,
                        hud::update_defense_hud_system,
                        hud::update_outpost_hud_system,
                        hud::update_hub_inspector_system,
                        hud::update_factory_inspector_and_raid_banner_system,
                        hud::update_boss_hud_bar_system,
                        hud::update_jump_gate_prompt_system,
                    )
                        .chain(),
                    (
                        modals::defense_wave_toasts_system,
                        modals::outpost_toasts_system,
                        alerts::update_hud_alert_stack_system,
                        minimap::update_minimap,
                        modals::rebuild_modal_if_dirty,
                        handle_toast_messages_system,
                        animate_toasts_system,
                        animate_ui_buttons_system,
                        modals::play_ui_hover_sound_system,
                        sync_ui_cursor_system,
                    )
                        .chain(),
                )
                    .chain()
                    .in_set(AppSet::Ui),
            );
    }
}

pub(super) fn format_item_stat_line(stats: &domain::models::ItemStats) -> String {
    let mut parts = Vec::new();
    if let Some(dmg) = stats.damage {
        parts.push(format!("DMG +{dmg:.0}"));
    }
    if let Some(sh) = stats.shield {
        parts.push(format!("SHD +{sh:.0}"));
    }
    if let Some(spd) = stats.speed_bonus {
        parts.push(format!("SPD +{:.1}%", spd * 100.0));
    }
    parts.push(format!("⚡ {:.0} MW", stats.power_draw));
    parts.join("  |  ")
}

pub(super) fn hex_to_ui_color(hex: u32) -> Color {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    Color::srgb(r, g, b)
}
