//! Dark sci-fi Bevy 0.20.1 UI overlay: Main HUD, Controls Guide, Collapsible Dev Bar,
//! Bottom Action Bar, Live Minimap, Animated Toasts, and Modals (Shop, Hangar, Settings, Empire).

mod actions;
pub mod alerts;
mod dev_bar;
mod empire_modal;
mod hangar;
mod hints;
pub mod hud;
pub mod minimap;
pub(crate) mod modals;
mod quests_modal;
mod settings_modal;
mod shop;
mod theme;
pub mod toast;
mod tooltips;
mod victory_modal;
mod widgets;

pub use alerts::HudAlertFeed;
pub use bevy::ui_widgets::Button as UiButton;
pub use hud::HudAnimationState;
pub use minimap::MinimapPanState;

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, Pressed, ScrollPosition};
use domain::combat::is_destroyed;
use domain::defense::TurretKind;
use domain::equipment::can_switch_shield_modulator;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, calculate_global_supply_cap, fleet_unit_stats,
};
use domain::industry::{ForgeRecipe, ShipyardRecipe, StructureKind, sector_supports_outposts};
use domain::models::{AmmoPackKind, LaserAmmoType, ShieldModulatorId, WeaponEmitterId};
use domain::progression::{ShipHullId, ShipUpgradeKind};
use domain::quests::{ContextualHintId, QuestId};
use domain::sector::SectorId;
use domain::settings::{
    BackdropQuality, BloomPreset, FpsLimit, GraphicsPreset, LightPoolMode, MinimapSize,
    RibbonQuality, ShieldShaderMode, VfxDensity,
};
use sim::{
    ConquestState, DevCommandMessage, EmpireReserveState, FleetStance, FleetTransitRegistry,
    FleetUnit, Health, LastHitTime, Position2D, SectorRegistry, WorldConfig, from_bevy_vec2,
};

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
    Quests,
    DefenseVictory,
    GraphicsFirstBoot,
}

impl ActiveModal {
    /// Returns `true` for blocking modals that require an explicit button choice (no Esc/hotkey close).
    #[must_use]
    pub const fn is_mandatory_choice(self) -> bool {
        matches!(self, Self::DefenseVictory | Self::GraphicsFirstBoot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QuestsTab {
    #[default]
    Quests,
    Guide,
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

/// Shared helper: returns `true` if the player is currently allowed to swap combat-locked loadout
/// items (inside Base Safe Zone or out of combat for `SHIELD_MODULATOR_COMBAT_LOCK_SECS`).
#[must_use]
pub(super) fn player_can_swap_loadout(
    player: Option<(&Position2D, &LastHitTime)>,
    config: &WorldConfig,
    sim_time: &Time<Fixed>,
) -> bool {
    player.is_some_and(|(pos, last_hit)| {
        let in_safe_zone = config.is_in_safe_zone(from_bevy_vec2(pos.0));
        let secs_since_damage = (sim_time.elapsed_secs_f64() - last_hit.0) as f32;
        can_switch_shield_modulator(in_safe_zone, secs_since_damage)
    })
}

/// Shared helper: computes live `(total_supply, global_supply_cap)` directly from live ECS counts,
/// off-screen sector snapshots, transit squads, and reserves, without relying on
/// `EmpireOverviewCache` (which freezes while `SimPaused` is true during open modals).
#[must_use]
pub(super) fn compute_live_empire_supply(
    active_sector: SectorId,
    live_fleet_count: usize,
    live_hub_count: usize,
    sector_registry: &SectorRegistry,
    transit_registry: &FleetTransitRegistry,
    reserve_state: &EmpireReserveState,
    conquest_state: &ConquestState,
) -> (usize, usize) {
    let mut offscreen_ships = 0usize;
    let mut offscreen_hubs = 0usize;
    for (&sector_id, state) in &sector_registry.sectors {
        if sector_id == active_sector {
            continue;
        }
        offscreen_ships = offscreen_ships
            .saturating_add(state.garrison_units.len())
            .saturating_add(state.sweep_units.len());
        if sector_supports_outposts(sector_id) {
            offscreen_hubs = offscreen_hubs.saturating_add(
                state
                    .structures
                    .iter()
                    .filter(|s| s.kind == StructureKind::MiningHub)
                    .count(),
            );
        }
    }
    let in_transit: usize = transit_registry.squads.iter().map(|s| s.units.len()).sum();
    let total_supply = live_fleet_count
        .saturating_add(offscreen_ships)
        .saturating_add(in_transit)
        .saturating_add(reserve_state.pool.total());
    let total_hubs = live_hub_count.saturating_add(offscreen_hubs);
    let global_supply_cap =
        calculate_global_supply_cap(total_hubs, conquest_state.liberated_count());
    (total_supply, global_supply_cap)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Display,
    Graphics,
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
    pub quests_tab: QuestsTab,
    pub quests_page: usize,
    pub empire_redeploy_source: Option<(SectorId, u64)>,
    pub empire_redeploy_dest: Option<(SectorId, u64)>,
    pub empire_highlight_hub: Option<(SectorId, u64)>,
    pub show_controls: bool,
    pub show_dev_bar: bool,
    pub show_outpost_bar: bool,
    pub pinned_tracker_collapsed: bool,
    pub active_hint: Option<ContextualHintId>,
    pub pending_hints: Vec<ContextualHintId>,
    pub(super) last_seen_suppress: Option<ContextualHintId>,
    pub modal_dirty: bool,
    pub defense_victory_summary: Option<sim::DefenseGateVictoryMessage>,
}

impl UiState {
    /// Clears transient modal, redeploy, highlight, and build-bar UI state on reset/import.
    pub fn clear_transient_state(&mut self) {
        self.active_modal = ActiveModal::None;
        self.quests_tab = QuestsTab::Quests;
        self.quests_page = 0;
        self.empire_redeploy_source = None;
        self.empire_redeploy_dest = None;
        self.empire_highlight_hub = None;
        self.show_outpost_bar = false;
        self.pinned_tracker_collapsed = false;
        self.active_hint = None;
        self.pending_hints.clear();
        self.last_seen_suppress = None;
        self.defense_victory_summary = None;
        self.modal_dirty = true;
    }
}

macro_rules! define_ui_action_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $(
                $variant:ident
                $( ( $($tuple:ty),* $(,)? ) )?
                $( { $($field:ident : $ftype:ty),* $(,)? } )?
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        pub enum $name {
            $(
                $variant
                $( ( $($tuple),* ) )?
                $( { $($field : $ftype),* } )?
            ),*
        }

        impl $name {
            /// Exact number of variants in [`UiAction`], kept in compile-time lockstep with the enum.
            pub const VARIANT_COUNT: usize = [$(stringify!($variant)),*].len();
        }
    };
}

define_ui_action_enum! {
#[derive(Component)]
pub enum UiAction {
    ToggleControlMode,
    ToggleControls,
    ToggleDevBar,
    OpenShop,
    OpenHangar,
    OpenSettings,
    OpenEmpire,
    OpenQuests,
    TogglePinnedTracker,
    DismissHint,
    SelectQuestsTab(QuestsTab),
    QuestsPagePrev,
    QuestsPageNext,
    ClaimQuest(QuestId),
    ClaimAllQuests,
    PinQuest(Option<QuestId>),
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
    ChooseFirstBootGraphicsPreset(GraphicsPreset),
    ApplyGraphicsPreset(GraphicsPreset),
    SetBackdropQuality(BackdropQuality),
    SetShieldShaderMode(ShieldShaderMode),
    SetRibbonQuality(RibbonQuality),
    SetLightPoolMode(LightPoolMode),
    SetArticulatedParts(bool),
    SetVfxDensity(VfxDensity),
    SetScreenShake(bool),
    SetShowFpsOverlay(bool),
    SetShowDamageNumbers(bool),
    SetShowTooltips(bool),
    SetShowHints(bool),
    ResetHints,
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
}

#[derive(Component)]
pub struct ModalRoot;

/// Marker on non-button opaque HUD panels (inspectors, telemetry, stance strip, minimap frame, etc.)
/// so hovering or clicking inside their padding blocks world weapon fire and RTS selection.
#[derive(Component)]
pub struct BlocksWorldInput;

/// Marker on vertically scrollable modal list containers driven by [`scroll_ui_containers_system`].
#[derive(Component)]
pub struct UiScrollable;

type ScrollableQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Hovered,
        &'static Node,
        &'static ComputedNode,
        &'static mut ScrollPosition,
        Has<BlocksWorldInput>,
    ),
    With<UiScrollable>,
>;

/// Scrolls hovered [`UiScrollable`] containers with the mouse wheel, falling back to the active
/// modal's scrollable list so wheel input never leaks into camera zoom.
fn scroll_ui_containers_system(
    mut wheel_msgs: MessageReader<MouseWheel>,
    ui_state: Res<UiState>,
    mut scroll_q: ScrollableQuery,
) {
    let mut delta_y = 0.0_f32;
    for msg in wheel_msgs.read() {
        let step = match msg.unit {
            MouseScrollUnit::Line => -msg.y * 28.0,
            MouseScrollUnit::Pixel => -msg.y,
        };
        delta_y += step;
    }
    if delta_y.abs() <= f32::EPSILON {
        return;
    }

    let modal_open = ui_state.active_modal != ActiveModal::None;
    let mut hovered_target = None;
    let mut modal_target = None;
    for (entity, hovered, node, _, _, is_hud_panel) in &mut scroll_q {
        if node.display == Display::None || (modal_open && is_hud_panel) {
            continue;
        }
        if hovered.get() {
            hovered_target = Some(entity);
            break;
        }
        if !is_hud_panel && modal_target.is_none() {
            modal_target = Some(entity);
        }
    }
    let target = hovered_target.or(if modal_open { modal_target } else { None });
    let Some(target) = target else {
        return;
    };
    let Ok((_, _, _, computed, mut scroll_pos, _)) = scroll_q.get_mut(target) else {
        return;
    };
    let inv_scale = computed.inverse_scale_factor();
    let max_scroll =
        (computed.content_size().y * inv_scale - computed.size().y * inv_scale).max(0.0);
    scroll_pos.y = (scroll_pos.y + delta_y).clamp(0.0, max_scroll);
}

type UiBlockFilter = Or<(With<UiButton>, With<BlocksWorldInput>)>;

/// Shared query type used by [`ui_blocks_world_input`] across `input/{mod,pilot,rts}.rs` and UI systems.
pub type UiBlockQuery<'w, 's> = Query<'w, 's, (&'static Hovered, Has<Pressed>), UiBlockFilter>;

/// Returns `true` when any modal is open or the pointer is hovering/pressing a UI button or opaque HUD panel.
#[must_use]
pub fn ui_blocks_world_input(ui_state: &UiState, hovered_q: &UiBlockQuery) -> bool {
    if ui_state.active_modal != ActiveModal::None {
        return true;
    }
    hovered_q
        .iter()
        .any(|(hovered, pressed)| hovered.get() || pressed)
}

pub struct GameUiPlugin;

fn init_first_boot_graphics_modal_system(
    settings: Res<crate::settings::AppSettings>,
    mut ui_state: ResMut<UiState>,
    mut paused: ResMut<sim::SimPaused>,
) {
    if !settings.graphics_preset_chosen {
        ui_state.active_modal = ActiveModal::GraphicsFirstBoot;
        ui_state.modal_dirty = true;
        paused.0 = true;
    }
}

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiState>()
            .init_resource::<ToastSequence>()
            .init_resource::<alerts::HudAlertFeed>()
            .init_resource::<hud::HudAnimationState>()
            .init_resource::<minimap::MinimapBlipPool>()
            .init_resource::<MinimapPanState>()
            .add_message::<UiToastMessage>()
            .add_message::<MouseWheel>()
            .add_observer(actions::handle_ui_button_clicks)
            .add_systems(
                Startup,
                (
                    hud::spawn_main_hud,
                    spawn_toast_container,
                    alerts::spawn_alert_stack_container,
                    tooltips::spawn_tooltip_overlay,
                    hints::spawn_hint_card_overlay,
                    init_first_boot_graphics_modal_system,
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
                        hud::update_quest_hud_system,
                    )
                        .chain(),
                    (
                        modals::defense_wave_toasts_system,
                        modals::outpost_toasts_system,
                        alerts::update_hud_alert_stack_system,
                        minimap::update_minimap,
                        modals::rebuild_modal_if_dirty,
                        scroll_ui_containers_system,
                        handle_toast_messages_system,
                        animate_toasts_system,
                        animate_ui_buttons_system,
                        modals::play_ui_hover_sound_system,
                        sync_ui_cursor_system,
                        tooltips::update_tooltip_overlay_system,
                        hints::update_contextual_hints_system,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::AppSettings;
    use domain::settings::DisplaySettings;
    use sim::SimPaused;

    #[test]
    fn first_boot_graphics_modal_sets_sim_paused_on_startup() {
        let mut app = App::new();
        let initial = DisplaySettings {
            graphics_preset_chosen: false,
            ..Default::default()
        };
        app.insert_resource(AppSettings(initial))
            .init_resource::<UiState>()
            .insert_resource(SimPaused(false))
            .add_systems(Startup, init_first_boot_graphics_modal_system);

        app.update();

        assert_eq!(
            app.world().resource::<UiState>().active_modal,
            ActiveModal::GraphicsFirstBoot
        );
        assert!(app.world().resource::<UiState>().modal_dirty);
        assert!(
            app.world().resource::<SimPaused>().0,
            "first-boot modal must pause simulation during Startup before Frame 1 FixedUpdate"
        );
    }

    #[test]
    fn chosen_graphics_preset_does_not_pause_on_startup() {
        let mut app = App::new();
        let initial = DisplaySettings {
            graphics_preset_chosen: true,
            ..Default::default()
        };
        app.insert_resource(AppSettings(initial))
            .init_resource::<UiState>()
            .insert_resource(SimPaused(false))
            .add_systems(Startup, init_first_boot_graphics_modal_system);

        app.update();

        assert_eq!(
            app.world().resource::<UiState>().active_modal,
            ActiveModal::None
        );
        assert!(!app.world().resource::<SimPaused>().0);
    }
}
