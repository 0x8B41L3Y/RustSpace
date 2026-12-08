//! Dark sci-fi Bevy 0.20.1 UI overlay: Main HUD, Controls Guide, Collapsible Dev Bar,
//! Bottom Action Bar, Live Minimap, Animated Toasts, Station Shop Modal, and Ship Hangar Modal.

mod alerts;
mod dev_bar;
mod empire_modal;
mod hangar;
mod hud;
mod minimap;
mod settings_modal;
mod shop;
mod theme;
pub(crate) mod toast;

use bevy::ecs::system::SystemParam;
use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use domain::combat::is_destroyed;
use domain::config::{MAX_UPGRADE_TIER, ammo_pack_for, item_catalog, reactor_core_catalog};
use domain::defense::{TurretKind, turret_stats};
use domain::economy::{can_afford, can_purchase_item, can_upgrade_item, format_credits_short};
use domain::equipment::can_equip_item;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, dismiss_credit_refund, draft_sweep_composition_from_reserve,
    fleet_unit_stats,
};
use domain::industry::{
    ForgeRecipe, MAX_MINING_HUB_TIER, MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST,
    ShipyardOutputMode, ShipyardRecipe, StructureKind, calculate_structure_repair_cost,
    factory_stats, mining_hub_upgrade_cost, structure_sell_refund, structure_sell_refund_full,
    structure_stats,
};
use domain::models::{AmmoPackKind, InventoryItem, LaserAmmoType};
use domain::progression::{
    MAX_SHIP_UPGRADE_TIER, ShipHullId, ShipUpgradeKind, ship_hull_def, ship_upgrade_cost,
    ship_upgrade_name,
};
use domain::sector::{SectorId, sector_definition};
use domain::settings::{BloomPreset, DisplaySettings, FpsLimit};
use sim::{
    ActiveSector, AmmoStock, AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage,
    CancelSectorSweepMessage, DefenseCoreDestroyedMessage, DefenseWaveClearedMessage,
    DefenseWaveStartedMessage, DeployFromReserveMessage, DevCommandMessage,
    DismissFleetUnitMessage, DispatchCrossSectorTransitMessage, EmpireOverviewCache,
    EmpireReserveState, FleetOrderCommand, FleetStance, FleetTransitRegistry, FleetUnit, Health,
    IssueFleetOrderMessage, LaunchSectorSweepMessage, MiningHub, OutpostFactory,
    OutpostRaidStartedMessage, OutpostStructureDestroyedMessage, OutpostStructurePlacedMessage,
    PlayerInput, PlayerLoadout, PlayerProgression, PurchaseAmmoPackMessage, PurchaseItemMessage,
    PurchaseReactorMessage, PurchaseShipHullMessage, PurchaseSystemUpgradeMessage,
    RecallGarrisonToWingMessage, RecallToReserveMessage, RecruitFleetUnitMessage,
    RepairOutpostAllMessage, RepairStructureMessage, SectorRegistry, SelectShipHullMessage,
    SellOutpostStructureMessage, SetFactoryPausedMessage, SetFactoryRecipeMessage,
    SetFleetStanceMessage, SetGlobalShipyardPauseMessage, SetShipyardOutputModeMessage, Shield,
    SimPaused, StartDefenseWaveEarlyMessage, ToggleEquipMessage, ToggleSectorAutoReinforceMessage,
    UpgradeItemMessage, UpgradeMiningHubMessage,
};

use crate::AppSet;
use crate::audio::{AudioCategory, UiSoundEvent};
use crate::camera::LiveCameraState;
use crate::input::{ControlMode, FleetSelection, toggle_control_mode};
use crate::save_io::{SaveRuntimeState, SaveUiCommand, list_save_files};
use crate::settings::AppSettings;

use theme::{
    FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED, UiButtonStyle, UiClickFlash,
    animate_ui_buttons_system, sync_ui_cursor_system,
};
use toast::{
    ToastKind, ToastSequence, UiToastMessage, animate_toasts_system, handle_toast_messages_system,
    spawn_toast_container,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveModal {
    #[default]
    None,
    Shop,
    Hangar,
    Settings,
    Empire,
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

/// Lightweight snapshot of an active Personal Fleet unit for Shop/Hangar roster rendering.
#[derive(Debug, Clone, Copy)]
pub(super) struct FleetRosterEntry {
    pub id: u64,
    pub kind: FleetUnitKind,
    pub hp: f32,
    pub max_hp: f32,
    pub shield: f32,
    pub max_shield: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Display,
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
    AssignSelectedToSweep,
    RepairSelectedFactory,
    SellSelectedFactory,
    StartDefenseWaveEarly,
    BuySystemUpgrade(ShipUpgradeKind),
    ToggleEquip(String),
    UpgradeItem(String),
    SetUiScale(f32),
    SetCameraZoom(f32),
    SetFpsLimit(FpsLimit),
    SetBloomPreset(BloomPreset),
    SetScreenShake(bool),
    SetShowFpsOverlay(bool),
    SetShowDamageNumbers(bool),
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
            .add_message::<UiToastMessage>()
            .add_observer(handle_ui_button_clicks)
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
                (
                    (
                        handle_ui_hotkeys,
                        sync_sim_pause,
                        hud::update_control_mode_pill_system,
                        hud::update_hud_telemetry_bars_system,
                        hud::update_hud_action_bar_system,
                        hud::update_fleet_stance_bar_system,
                        hud::update_defense_hud_system,
                        hud::update_outpost_hud_system,
                        hud::update_hub_inspector_system,
                        hud::update_factory_inspector_and_raid_banner_system,
                        hud::update_jump_gate_prompt_system,
                    )
                        .chain(),
                    (
                        defense_wave_toasts_system,
                        outpost_toasts_system,
                        alerts::update_hud_alert_stack_system,
                        minimap::update_minimap,
                        rebuild_modal_if_dirty,
                        handle_toast_messages_system,
                        animate_toasts_system,
                        animate_ui_buttons_system,
                        play_ui_hover_sound_system,
                        sync_ui_cursor_system,
                    )
                        .chain(),
                )
                    .chain()
                    .after(sim::systems::process_economy_and_loadout_system)
                    .after(sim::systems::process_fleet_commands_system)
                    .in_set(AppSet::Ui),
            );
    }
}

pub(super) fn spawn_small_button(parent: &mut ChildSpawnerCommands, label: &str, action: UiAction) {
    let style = UiButtonStyle::subtle();
    parent
        .spawn((
            UiButton,
            Hovered::default(),
            action,
            style,
            UiTransform::IDENTITY,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.95, 0.95, 1.0)),
            ));
        });
}

fn handle_ui_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut save_state: ResMut<SaveRuntimeState>,
    mut controls_q: Query<&mut Node, (With<hud::ControlsPanel>, Without<dev_bar::DevBarPanel>)>,
    mut dev_q: Query<&mut Node, (With<dev_bar::DevBarPanel>, Without<hud::ControlsPanel>)>,
) {
    if keys.just_pressed(KeyCode::Escape) && ui_state.active_modal != ActiveModal::None {
        ui_state.active_modal = ActiveModal::None;
        save_state.reset_confirm_armed = false;
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::KeyB) {
        ui_state.active_modal = if ui_state.active_modal == ActiveModal::Shop {
            ActiveModal::None
        } else {
            ActiveModal::Shop
        };
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::KeyI) {
        ui_state.active_modal = if ui_state.active_modal == ActiveModal::Hangar {
            ActiveModal::None
        } else {
            ActiveModal::Hangar
        };
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::KeyO) || keys.just_pressed(KeyCode::F10) {
        ui_state.active_modal = if ui_state.active_modal == ActiveModal::Settings {
            ActiveModal::None
        } else {
            save_state.cached_save_files = list_save_files();
            ActiveModal::Settings
        };
        save_state.reset_confirm_armed = false;
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::KeyM) || keys.just_pressed(KeyCode::F2) {
        ui_state.active_modal = if ui_state.active_modal == ActiveModal::Empire {
            ActiveModal::None
        } else {
            ActiveModal::Empire
        };
        ui_state.modal_dirty = true;
    }

    if keys.just_pressed(KeyCode::Backquote) {
        ui_state.show_dev_bar = !ui_state.show_dev_bar;
    }

    if let Ok(mut node) = controls_q.single_mut() {
        node.display = if ui_state.show_controls {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok(mut node) = dev_q.single_mut() {
        node.display = if ui_state.show_dev_bar {
            Display::Flex
        } else {
            Display::None
        };
    }
}

#[derive(SystemParam)]
struct UiActionMessages<'w> {
    buy_item: MessageWriter<'w, PurchaseItemMessage>,
    buy_reactor: MessageWriter<'w, PurchaseReactorMessage>,
    buy_ammo: MessageWriter<'w, PurchaseAmmoPackMessage>,
    buy_hull: MessageWriter<'w, PurchaseShipHullMessage>,
    select_hull: MessageWriter<'w, SelectShipHullMessage>,
    buy_sys_upg: MessageWriter<'w, PurchaseSystemUpgradeMessage>,
    recruit_fleet: MessageWriter<'w, RecruitFleetUnitMessage>,
    dismiss_fleet: MessageWriter<'w, DismissFleetUnitMessage>,
    set_fleet_stance: MessageWriter<'w, SetFleetStanceMessage>,
    issue_fleet_order: MessageWriter<'w, IssueFleetOrderMessage>,
    assign_garrison: MessageWriter<'w, AssignFleetToGarrisonMessage>,
    recall_garrison: MessageWriter<'w, RecallGarrisonToWingMessage>,
    dispatch_transit: MessageWriter<'w, DispatchCrossSectorTransitMessage>,
    start_defense_wave: MessageWriter<'w, StartDefenseWaveEarlyMessage>,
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
struct UiClickQueries<'w, 's> {
    player: Query<'w, 's, &'static sim::Position2D, With<sim::Player>>,
    fleet: Query<'w, 's, (&'static FleetUnit, &'static Health), Without<sim::Player>>,
    hubs: HubClickQuery<'w, 's>,
    factories: FactoryClickQuery<'w, 's>,
    actions: Query<'w, 's, &'static UiAction>,
    empire_cache: Res<'w, EmpireOverviewCache>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn handle_ui_button_clicks(
    mut click: On<PointerClick>,
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    mut alert_feed: ResMut<alerts::HudAlertFeed>,
    mut control_mode: ResMut<ControlMode>,
    mut fleet_selection: ResMut<FleetSelection>,
    mut live_cam: ResMut<LiveCameraState>,
    mut settings: ResMut<AppSettings>,
    mut save_state: ResMut<SaveRuntimeState>,
    mut player_input: ResMut<PlayerInput>,
    active_sector: Res<ActiveSector>,
    reserve_state: Res<EmpireReserveState>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    mut msgs: UiActionMessages,
    queries: UiClickQueries,
) {
    let Ok(action) = queries.actions.get(click.entity) else {
        return;
    };
    click.propagate(false);

    let (flash_color, sound_event) = match action {
        UiAction::ToggleControlMode => {
            let player_pos = queries.player.single().ok().map(|p| p.0);
            toggle_control_mode(
                &mut control_mode,
                &mut live_cam,
                player_pos,
                &mut msgs.ui_sound,
                &mut msgs.toasts,
            );
            let flash = if *control_mode == ControlMode::TacticalCommand {
                FLASH_AMBER
            } else {
                FLASH_CYAN
            };
            (flash, None)
        }
        UiAction::ToggleControls => {
            ui_state.show_controls = !ui_state.show_controls;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ToggleDevBar => {
            ui_state.show_dev_bar = !ui_state.show_dev_bar;
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::OpenShop => {
            ui_state.active_modal = ActiveModal::Shop;
            ui_state.modal_dirty = true;
            (FLASH_GREEN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenHangar => {
            ui_state.active_modal = ActiveModal::Hangar;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenSettings => {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Settings {
                ActiveModal::None
            } else {
                save_state.cached_save_files = list_save_files();
                ActiveModal::Settings
            };
            save_state.reset_confirm_armed = false;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::OpenEmpire => {
            ui_state.active_modal = if ui_state.active_modal == ActiveModal::Empire {
                ActiveModal::None
            } else {
                ActiveModal::Empire
            };
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectEmpireTab(tab) => {
            ui_state.empire_tab = *tab;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectRedeploySource { sector, hub_id } => {
            let key = (*sector, *hub_id);
            if ui_state.empire_redeploy_source == Some(key) {
                ui_state.empire_redeploy_source = None;
            } else {
                ui_state.empire_redeploy_source = Some(key);
                if ui_state.empire_redeploy_dest == Some(key) {
                    ui_state.empire_redeploy_dest = None;
                }
            }
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectRedeployDest { sector, hub_id } => {
            ui_state.empire_redeploy_dest = Some((*sector, *hub_id));
            ui_state.modal_dirty = true;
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
            let total = *vanguards + *aegis_drones + *frigates;
            if total == 0 {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: "No garrison ships available to dispatch".to_string(),
                });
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
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Info,
                    text: format!("Dispatched reinforcements → {dest_name} Hub #{to_hub_id}"),
                });
                ui_state.modal_dirty = true;
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::OpenEmpireForAlert {
            sector,
            hub_id,
            alert_id,
        } => {
            ui_state.active_modal = ActiveModal::Empire;
            ui_state.empire_tab = EmpireTab::Outposts;
            ui_state.empire_highlight_hub = hub_id.map(|id| (*sector, id));
            ui_state.modal_dirty = true;
            alert_feed.dismiss(*alert_id);
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::DismissAlert(alert_id) => {
            alert_feed.dismiss(*alert_id);
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::CloseModal => {
            ui_state.active_modal = ActiveModal::None;
            save_state.reset_confirm_armed = false;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectShopTab(tab) => {
            ui_state.shop_tab = *tab;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SelectAmmo(ammo_type) => {
            player_input.selected_ammo = *ammo_type;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::BuyItem(id) => {
            let catalog = item_catalog();
            if let Some(shop_item) = catalog.iter().find(|i| &i.id == id) {
                let owned_ids: Vec<String> =
                    loadout.inventory.iter().map(|i| i.id.clone()).collect();
                if owned_ids.iter().any(|o| o == id) {
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if !can_purchase_item(progression.credits, shop_item, &owned_ids) {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: format!("Insufficient Credits for {}", shop_item.name),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.buy_item.write(PurchaseItemMessage {
                        item_id: id.clone(),
                    });
                    let candidate = InventoryItem::from(shop_item.clone());
                    let mut preview_inv = loadout.inventory.clone();
                    preview_inv.push(candidate.clone());
                    let will_equip = can_equip_item(
                        &candidate,
                        &preview_inv,
                        &loadout.equipped_lasers,
                        &loadout.equipped_generators,
                        loadout.max_laser_slots(),
                        loadout.max_generator_slots(),
                        loadout.max_power_capacity(),
                    );
                    if will_equip {
                        msgs.toasts.write(UiToastMessage {
                            kind: ToastKind::Success,
                            text: format!("Bought {} (Equipped)", shop_item.name),
                        });
                    } else {
                        msgs.toasts.write(UiToastMessage {
                            kind: ToastKind::Warning,
                            text: format!(
                                "Bought {} (Sent to Hangar — Power/Slot Limit)",
                                shop_item.name
                            ),
                        });
                    }
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::BuyReactor(id) => {
            let reactors = reactor_core_catalog();
            if let Some(core) = reactors.iter().find(|r| &r.id == id) {
                if loadout.purchased_reactors.contains(&core.id) {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Warning,
                        text: format!("{} Already Installed", core.name),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if !can_afford(progression.credits, core.price) {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: format!("Insufficient Credits for {}", core.name),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.buy_reactor.write(PurchaseReactorMessage {
                        reactor_id: id.clone(),
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!("Reactor Expanded: +{} MW", core.bonus_mw as u32),
                    });
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::BuyAmmo(pack_kind) => {
            let pack = ammo_pack_for(*pack_kind);
            if ammo.is_pack_full(*pack_kind) {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: format!("{} Ammo Full", pack.name),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if !can_afford(progression.credits, pack.price) {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: "Insufficient Credits".to_string(),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.buy_ammo
                    .write(PurchaseAmmoPackMessage { pack: *pack_kind });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("+{} {}", pack.amount, pack.name),
                });
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::BuyShipHull(hull) => {
            let def = ship_hull_def(*hull);
            if loadout.owns_hull(*hull) {
                if loadout.active_hull != *hull {
                    msgs.select_hull
                        .write(SelectShipHullMessage { hull: *hull });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!("Switched Hull: {}", def.name),
                    });
                    (FLASH_CYAN, Some(UiSoundEvent::Success))
                } else {
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else if !can_afford(progression.credits, def.price) {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: format!("Insufficient Credits for {}", def.name),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.buy_hull.write(PurchaseShipHullMessage { hull: *hull });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Commissioned: {}", def.name),
                });
                (FLASH_GREEN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::SelectShipHull(hull) => {
            let def = ship_hull_def(*hull);
            if loadout.owns_hull(*hull) && loadout.active_hull != *hull {
                msgs.select_hull
                    .write(SelectShipHullMessage { hull: *hull });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Switched Hull: {}", def.name),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RecruitFleetUnit(kind) => {
            let stats = fleet_unit_stats(*kind);
            let used_cmd: u32 = queries
                .fleet
                .iter()
                .filter(|(_, hp)| !is_destroyed(hp.current))
                .map(|(u, _)| fleet_unit_stats(u.kind).command_cost)
                .sum();
            let max_cmd = loadout.command_capacity();
            if used_cmd.saturating_add(stats.command_cost) > max_cmd {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: format!(
                        "Command Capacity Full ({used_cmd}/{max_cmd} CMD) for {}",
                        stats.display_name
                    ),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else if progression.credits < stats.credit_cost
                || progression.scrap < stats.scrap_cost
            {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: format!("Insufficient Credits or Scrap for {}", stats.display_name),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.recruit_fleet
                    .write(RecruitFleetUnitMessage { kind: *kind });
                ui_state.modal_dirty = true;
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!(
                        "Recruited {} ({} CMD)",
                        stats.display_name, stats.command_cost
                    ),
                });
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
                ui_state.modal_dirty = true;
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: format!(
                        "Dismissed {} (+{} C)",
                        fleet_unit_stats(unit.kind).display_name,
                        refund
                    ),
                });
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
                        .map_or(player_input.aim_world_pos, |p| p.0);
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
            if progression.credits < stats.credit_cost || progression.scrap < stats.scrap_cost {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: format!("Insufficient Credits/Scrap for {}", stats.display_name),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                if *control_mode != ControlMode::TacticalCommand {
                    let player_pos = queries.player.single().ok().map(|p| p.0);
                    toggle_control_mode(
                        &mut control_mode,
                        &mut live_cam,
                        player_pos,
                        &mut msgs.ui_sound,
                        &mut msgs.toasts,
                    );
                }
                fleet_selection.pending_turret = Some(*kind);
                fleet_selection.pending_outpost_structure = None;
                fleet_selection.attack_move_armed = false;
                (FLASH_GREEN, Some(UiSoundEvent::Click))
            }
        }
        UiAction::ToggleOutpostBar => {
            ui_state.show_outpost_bar = !ui_state.show_outpost_bar;
            (FLASH_AMBER, Some(UiSoundEvent::Click))
        }
        UiAction::ArmOutpostPlacement(kind) => {
            let stats = structure_stats(*kind);
            if progression.credits < stats.credit_cost
                || progression.scrap < stats.scrap_cost
                || progression.ore < stats.ore_cost
            {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: format!("Insufficient Resources for {}", stats.display_name),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                if *control_mode != ControlMode::TacticalCommand {
                    let player_pos = queries.player.single().ok().map(|p| p.0);
                    toggle_control_mode(
                        &mut control_mode,
                        &mut live_cam,
                        player_pos,
                        &mut msgs.ui_sound,
                        &mut msgs.toasts,
                    );
                }
                fleet_selection.pending_outpost_structure = Some(*kind);
                fleet_selection.pending_turret = None;
                fleet_selection.attack_move_armed = false;
                (FLASH_GREEN, Some(UiSoundEvent::Click))
            }
        }
        UiAction::UpgradeSelectedHub => {
            if let Some(hub_id) = fleet_selection.selected_hub_id
                && let Some((hub, _)) = queries
                    .hubs
                    .iter()
                    .find(|(h, hp)| h.structure_id == hub_id && !is_destroyed(hp.current))
            {
                if hub.tier >= MAX_MINING_HUB_TIER {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Warning,
                        text: "Mining Hub is Already Max Tier".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if let Some(cost) = mining_hub_upgrade_cost(hub.tier + 1)
                    && progression.credits >= cost.credits
                    && progression.scrap >= cost.scrap
                    && progression.ore >= cost.ore
                {
                    msgs.upgrade_hub.write(UpgradeMiningHubMessage {
                        structure_id: hub_id,
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!("Mining Hub Upgraded to Tier {}!", hub.tier + 1),
                    });
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                } else {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: "Insufficient Credits, Scrap, or Ore for Upgrade".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RepairSelectedHub => {
            if let Some(hub_id) = fleet_selection.selected_hub_id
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
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Info,
                        text: "Mining Hub is Already at Full Hull".to_string(),
                    });
                    (FLASH_CYAN, Some(UiSoundEvent::Click))
                } else if progression.credits >= c && progression.scrap >= s {
                    msgs.repair_structure.write(RepairStructureMessage {
                        structure_id: hub_id,
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!(
                            "Mining Hub Repaired (-{} C, -{} Scrap)",
                            format_credits_short(c),
                            s
                        ),
                    });
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: "Insufficient Credits or Scrap for Repair".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SellSelectedHub => {
            if let Some(hub_id) = fleet_selection.selected_hub_id.take() {
                let (c_ref, s_ref) = structure_sell_refund(StructureKind::MiningHub);
                msgs.sell_outpost.write(SellOutpostStructureMessage {
                    structure_id: hub_id,
                });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: format!("Mining Hub Dismantled (+{c_ref} C, +{s_ref} Scrap)"),
                });
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::AssignSelectedToHub => {
            if let Some(hub_id) = fleet_selection.selected_hub_id
                && !fleet_selection.selected_unit_ids.is_empty()
            {
                let count = fleet_selection.selected_unit_ids.len();
                msgs.assign_garrison.write(AssignFleetToGarrisonMessage {
                    unit_ids: fleet_selection.selected_unit_ids.clone(),
                    hub_id,
                });
                let noun = if count == 1 { "ship" } else { "ships" };
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Info,
                    text: format!("Assigned {count} {noun} to Mining Hub Garrison"),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RecallHubGarrisonToWing => {
            if let Some(hub_id) = fleet_selection.selected_hub_id {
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
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Warning,
                        text: "No Garrison Ships Stationed at Hub".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.recall_garrison.write(RecallGarrisonToWingMessage {
                        unit_ids: garrison_ids,
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Info,
                        text: "Recalled Garrison Ships to Flagship Wing".to_string(),
                    });
                    (FLASH_CYAN, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SetSelectedForgeRecipe(recipe) => {
            if let Some(fac_id) = fleet_selection.selected_factory_id {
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
            if let Some(fac_id) = fleet_selection.selected_factory_id {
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
            if let Some(fac_id) = fleet_selection.selected_factory_id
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
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Info,
                    text: if next_paused {
                        "Shipyard Production Paused".to_string()
                    } else {
                        "Shipyard Production Resumed".to_string()
                    },
                });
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
            if let Some(fac_id) = fleet_selection.selected_factory_id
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
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Info,
                    text: format!("Shipyard Output Routed to {}", next_mode.short_label()),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::ToggleGlobalShipyardPause => {
            let next_paused = !reserve_state.shipyards_globally_paused;
            msgs.set_global_shipyard_pause
                .write(SetGlobalShipyardPauseMessage {
                    paused: next_paused,
                });
            ui_state.modal_dirty = true;
            msgs.toasts.write(UiToastMessage {
                kind: if next_paused {
                    ToastKind::Warning
                } else {
                    ToastKind::Success
                },
                text: if next_paused {
                    "All Empire Shipyards Paused".to_string()
                } else {
                    "All Empire Shipyards Resumed".to_string()
                },
            });
            (
                if next_paused {
                    FLASH_AMBER
                } else {
                    FLASH_GREEN
                },
                Some(UiSoundEvent::Click),
            )
        }
        UiAction::DeployReserveToSelectedHub {
            vanguards,
            aegis_drones,
            frigates,
            deploy_all,
        } => {
            if let Some(hub_id) = fleet_selection.selected_hub_id {
                let (v, a, f) = if *deploy_all {
                    (
                        reserve_state.pool.vanguards,
                        reserve_state.pool.aegis_drones,
                        reserve_state.pool.frigates,
                    )
                } else {
                    (*vanguards, *aegis_drones, *frigates)
                };
                if reserve_state.pool.is_empty() || (v == 0 && a == 0 && f == 0) {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Warning,
                        text: "No Ships Available in Empire Reserves".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else {
                    msgs.deploy_reserve.write(DeployFromReserveMessage {
                        sector: active_sector.current,
                        hub_id,
                        vanguards: v,
                        aegis_drones: a,
                        frigates: f,
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: "Deploying Ships from Empire Reserves".to_string(),
                    });
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::RecallSelectedHubToReserve => {
            if let Some(hub_id) = fleet_selection.selected_hub_id {
                msgs.recall_reserve.write(RecallToReserveMessage {
                    sector: active_sector.current,
                    hub_id: Some(hub_id),
                    unit_ids: None,
                    recall_all_garrison: true,
                });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Info,
                    text: "Recalled Hub Garrison to Empire Reserves".to_string(),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::DeployReserveToOutpost {
            sector,
            hub_id,
            vanguards,
            aegis_drones,
            frigates,
        } => {
            if reserve_state.pool.is_empty() {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: "No Ships Available in Empire Reserves".to_string(),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                msgs.deploy_reserve.write(DeployFromReserveMessage {
                    sector: *sector,
                    hub_id: *hub_id,
                    vanguards: *vanguards,
                    aegis_drones: *aegis_drones,
                    frigates: *frigates,
                });
                ui_state.modal_dirty = true;
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Deployed Reserves to Hub #{hub_id}"),
                });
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
            ui_state.modal_dirty = true;
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Info,
                text: format!("Recalled Hub #{hub_id} Garrison to Reserves"),
            });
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
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Info,
                        text: format!("Hub #{hub_id} Structures Are Already at Full Hull"),
                    });
                    (FLASH_CYAN, Some(UiSoundEvent::Click))
                } else if progression.credits >= c && progression.scrap >= s {
                    msgs.repair_outpost.write(RepairOutpostAllMessage {
                        sector: *sector,
                        hub_id: *hub_id,
                    });
                    ui_state.modal_dirty = true;
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!(
                            "Outpost Hub #{hub_id} Repaired (-{} C, -{} Scrap)",
                            format_credits_short(c),
                            s
                        ),
                    });
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: "Insufficient Credits or Scrap for Outpost Repair".to_string(),
                    });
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
                draft_sweep_composition_from_reserve(&reserve_state.pool, *desired_total);
            if v == 0 && a == 0 && f == 0 {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: "No Ships Available in Empire Reserves".to_string(),
                });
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
                ui_state.modal_dirty = true;
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Launched {sec_name} Sector Sweep (+{total} ships)"),
                });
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
            ui_state.modal_dirty = true;
            let sec_name = sector_definition(*sector).name;
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Info,
                text: format!(
                    "{sec_name} 50% Auto-Reinforce {}",
                    if *auto_reinforce {
                        "ENABLED"
                    } else {
                        "DISABLED"
                    }
                ),
            });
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
            ui_state.modal_dirty = true;
            let sec_name = sector_definition(*sector).name;
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Info,
                text: format!("Recalled {sec_name} Sweep Task Force to Reserves"),
            });
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        UiAction::AssignSelectedToSweep => {
            if fleet_selection.selected_unit_ids.is_empty() {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: "Select Fleet Units First to Assign Sector Sweep".to_string(),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                let count = fleet_selection.selected_unit_ids.len();
                msgs.assign_sweep.write(AssignUnitsToSweepMessage {
                    unit_ids: fleet_selection.selected_unit_ids.clone(),
                    auto_reinforce: true,
                });
                let noun = if count == 1 { "ship" } else { "ships" };
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Assigned {count} {noun} to Sector Sweep (Auto-Reinforce ON)"),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            }
        }
        UiAction::RepairSelectedFactory => {
            if let Some(fac_id) = fleet_selection.selected_factory_id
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
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Info,
                        text: format!("{} is Already at Full Hull", fstats.display_name),
                    });
                    (FLASH_CYAN, Some(UiSoundEvent::Click))
                } else if progression.credits >= c && progression.scrap >= s {
                    msgs.repair_structure.write(RepairStructureMessage {
                        structure_id: fac_id,
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!(
                            "{} Repaired (-{} C, -{} Scrap)",
                            fstats.display_name,
                            format_credits_short(c),
                            s
                        ),
                    });
                    (FLASH_GREEN, Some(UiSoundEvent::Success))
                } else {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: "Insufficient Credits or Scrap for Repair".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SellSelectedFactory => {
            if let Some(fac_id) = fleet_selection.selected_factory_id.take() {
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
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: format!("Factory Dismantled (+{c_ref} C, +{s_ref} Scrap, +{o_ref} Ore)"),
                });
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::StartDefenseWaveEarly => {
            msgs.start_defense_wave.write(StartDefenseWaveEarlyMessage);
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        UiAction::BuySystemUpgrade(kind) => {
            let cur = loadout.system_upgrades.tier(*kind);
            let name = ship_upgrade_name(*kind);
            if cur >= MAX_SHIP_UPGRADE_TIER {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Warning,
                    text: format!("{name} is Already Max Tier"),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            } else {
                let next_tier = cur + 1;
                let cost = ship_upgrade_cost(*kind, next_tier);
                if progression.credits >= cost.credits && progression.scrap >= cost.scrap {
                    msgs.buy_sys_upg
                        .write(PurchaseSystemUpgradeMessage { kind: *kind });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!("{name} Upgraded (Tier {next_tier}/{MAX_SHIP_UPGRADE_TIER})"),
                    });
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                } else {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: "Insufficient Credits or Scrap".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            }
        }
        UiAction::ToggleEquip(id) => {
            let name = loadout
                .inventory
                .iter()
                .find(|i| &i.id == id)
                .map_or("Item", |i| i.name.as_str());
            if loadout.is_equipped(id) {
                msgs.toggle_equip.write(ToggleEquipMessage {
                    item_id: id.clone(),
                });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Unequipped {name}"),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Click))
            } else if loadout.can_equip_owned(id) {
                msgs.toggle_equip.write(ToggleEquipMessage {
                    item_id: id.clone(),
                });
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Success,
                    text: format!("Equipped {name}"),
                });
                (FLASH_CYAN, Some(UiSoundEvent::Success))
            } else {
                msgs.toasts.write(UiToastMessage {
                    kind: ToastKind::Error,
                    text: "Reactor Power or Slot Limit Exceeded".to_string(),
                });
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::UpgradeItem(id) => {
            if let Some(item) = loadout.inventory.iter().find(|i| &i.id == id) {
                if item.tier >= MAX_UPGRADE_TIER {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Warning,
                        text: format!("{} is Already Max Tier", item.name),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                } else if can_upgrade_item(item, progression.credits, progression.scrap) {
                    msgs.upgrade_item.write(UpgradeItemMessage {
                        item_id: id.clone(),
                    });
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Success,
                        text: format!("Upgraded {} to Tier {} (+15%)", item.name, item.tier + 1),
                    });
                    (FLASH_AMBER, Some(UiSoundEvent::Success))
                } else {
                    msgs.toasts.write(UiToastMessage {
                        kind: ToastKind::Error,
                        text: "Insufficient Scrap or Credits".to_string(),
                    });
                    (FLASH_RED, Some(UiSoundEvent::Error))
                }
            } else {
                (FLASH_RED, Some(UiSoundEvent::Error))
            }
        }
        UiAction::SetUiScale(scale) => {
            let prev = settings.0.sanitized().ui_scale;
            settings.ui_scale = *scale;
            settings.0 = settings.0.sanitized();
            if (settings.ui_scale - prev).abs() < 0.001 {
                return;
            }
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetCameraZoom(zoom) => {
            settings.camera_zoom = *zoom;
            settings.0 = settings.0.sanitized();
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetFpsLimit(limit) => {
            settings.fps_limit = *limit;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetBloomPreset(preset) => {
            settings.bloom_preset = *preset;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetScreenShake(enabled) => {
            settings.screen_shake = *enabled;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowFpsOverlay(enabled) => {
            settings.show_fps_overlay = *enabled;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetShowDamageNumbers(enabled) => {
            settings.show_damage_numbers = *enabled;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SetAudioMasterEnabled(enabled) => {
            settings.audio.master_enabled = *enabled;
            ui_state.modal_dirty = true;
            (FLASH_CYAN, (*enabled).then_some(UiSoundEvent::Success))
        }
        UiAction::SetAudioMasterVolume(vol) => {
            settings.audio.master_volume = *vol;
            settings.0 = settings.0.sanitized();
            ui_state.modal_dirty = true;
            (FLASH_CYAN, (*vol > 0.0).then_some(UiSoundEvent::Success))
        }
        UiAction::SetAudioCategory { category, enabled } => {
            match *category {
                AudioCategory::Weapons => settings.audio.weapons_sfx = *enabled,
                AudioCategory::Explosions => settings.audio.explosions_sfx = *enabled,
                AudioCategory::Abilities => settings.audio.abilities_sfx = *enabled,
                AudioCategory::LootAndWarp => settings.audio.loot_and_warp_sfx = *enabled,
                AudioCategory::DamageAlerts => settings.audio.damage_alerts_sfx = *enabled,
                AudioCategory::Ui => settings.audio.ui_sfx = *enabled,
            }
            ui_state.modal_dirty = true;
            let sound = if *enabled {
                Some(UiSoundEvent::PreviewCategory(*category))
            } else {
                Some(UiSoundEvent::Click)
            };
            (FLASH_CYAN, sound)
        }
        UiAction::ResetSettings => {
            settings.0 = DisplaySettings::default();
            ui_state.modal_dirty = true;
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Success,
                text: "Settings Reset to Defaults".to_string(),
            });
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
        UiAction::SelectSettingsTab(tab) => {
            ui_state.settings_tab = *tab;
            save_state.reset_confirm_armed = false;
            if *tab == SettingsTab::SaveData {
                save_state.cached_save_files = list_save_files();
            }
            ui_state.modal_dirty = true;
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::SaveNow => {
            msgs.save_cmd.write(SaveUiCommand::SaveNow);
            (FLASH_GREEN, None)
        }
        UiAction::ExportSave => {
            msgs.save_cmd.write(SaveUiCommand::ExportSave);
            (FLASH_CYAN, None)
        }
        UiAction::RefreshSaveList => {
            msgs.save_cmd.write(SaveUiCommand::RefreshList);
            (FLASH_CYAN, Some(UiSoundEvent::Click))
        }
        UiAction::ImportSaveFile(filename) => {
            msgs.save_cmd
                .write(SaveUiCommand::ImportFile(filename.clone()));
            (FLASH_CYAN, None)
        }
        UiAction::ResetProgressClick => {
            if !save_state.reset_confirm_armed {
                save_state.reset_confirm_armed = true;
                ui_state.modal_dirty = true;
                (FLASH_AMBER, Some(UiSoundEvent::Click))
            } else {
                msgs.save_cmd.write(SaveUiCommand::ConfirmResetProgress);
                (FLASH_RED, Some(UiSoundEvent::Success))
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
            };
            msgs.toasts.write(UiToastMessage {
                kind: ToastKind::Success,
                text: msg.to_string(),
            });
            (FLASH_AMBER, Some(UiSoundEvent::Success))
        }
    };

    if let Some(ev) = sound_event {
        msgs.ui_sound.write(ev);
    }

    commands
        .entity(click.entity)
        .try_insert(UiClickFlash::new(flash_color));
}

/// Emits a soft UI hover tick only on the newly-hovered rising edge of enabled buttons.
#[allow(clippy::type_complexity)]
fn play_ui_hover_sound_system(
    hovered_q: Query<(Ref<Hovered>, &UiButtonStyle), (Changed<Hovered>, With<UiButton>)>,
    mut ui_sound: MessageWriter<UiSoundEvent>,
) {
    if hovered_q
        .iter()
        .any(|(hovered, style)| hovered.get() && !hovered.is_added() && !style.disabled)
    {
        ui_sound.write(UiSoundEvent::Hover);
    }
}

fn sync_sim_pause(ui_state: Res<UiState>, mut paused: ResMut<SimPaused>) {
    let should_pause = ui_state.active_modal != ActiveModal::None;
    if paused.0 != should_pause {
        paused.0 = should_pause;
    }
}

#[allow(clippy::too_many_arguments)]
fn rebuild_modal_if_dirty(
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    settings: Res<AppSettings>,
    save_state: Res<SaveRuntimeState>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    empire_cache: Res<EmpireOverviewCache>,
    transit_registry: Res<FleetTransitRegistry>,
    reserve_state: Res<EmpireReserveState>,
    sector_registry: Res<SectorRegistry>,
    fleet_q: Query<(&FleetUnit, &Health, &Shield)>,
    mut last_fleet_count: Local<usize>,
    existing_modal_q: Query<Entity, With<ModalRoot>>,
) {
    let mut roster: Vec<FleetRosterEntry> = fleet_q
        .iter()
        .filter(|(_, hp, _)| !is_destroyed(hp.current))
        .map(|(u, hp, sh)| FleetRosterEntry {
            id: u.id,
            kind: u.kind,
            hp: hp.current,
            max_hp: hp.max,
            shield: sh.current,
            max_shield: sh.max,
        })
        .collect();
    roster.sort_by_key(|e| e.id);

    let fleet_changed = roster.len() != *last_fleet_count;
    *last_fleet_count = roster.len();

    if (matches!(
        ui_state.active_modal,
        ActiveModal::Shop | ActiveModal::Hangar
    ) && (progression.is_changed()
        || loadout.is_changed()
        || ammo.is_changed()
        || fleet_changed))
        || (ui_state.active_modal == ActiveModal::Settings && settings.is_changed())
        || (ui_state.active_modal == ActiveModal::Empire
            && (empire_cache.is_changed()
                || transit_registry.is_changed()
                || reserve_state.is_changed()
                || sector_registry.is_changed()))
    {
        ui_state.modal_dirty = true;
    }

    if !ui_state.modal_dirty {
        return;
    }
    ui_state.modal_dirty = false;

    for entity in &existing_modal_q {
        commands.entity(entity).despawn();
    }

    match ui_state.active_modal {
        ActiveModal::None => {}
        ActiveModal::Shop => {
            shop::spawn_shop_modal(
                &mut commands,
                ui_state.shop_tab,
                &progression,
                &loadout,
                &ammo,
                &roster,
            );
        }
        ActiveModal::Hangar => {
            hangar::spawn_hangar_modal(&mut commands, &progression, &loadout, &roster);
        }
        ActiveModal::Settings => {
            settings_modal::spawn_settings_modal(
                &mut commands,
                ui_state.settings_tab,
                &settings.0,
                &save_state,
            );
        }
        ActiveModal::Empire => {
            empire_modal::spawn_empire_modal(
                &mut commands,
                &ui_state,
                &empire_cache,
                &transit_registry,
                &reserve_state,
                &sector_registry,
            );
        }
    }
}

fn defense_wave_toasts_system(
    mut started: MessageReader<DefenseWaveStartedMessage>,
    mut cleared: MessageReader<DefenseWaveClearedMessage>,
    mut core_destroyed: MessageReader<DefenseCoreDestroyedMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    for msg in started.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Warning,
            text: format!("WAVE {} INCOMING — DEFEND THE WARP CORE!", msg.wave),
        });
    }
    for msg in cleared.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text: format!(
                "WAVE {} CLEARED! +{} C  +{} Scrap  +{} Rockets",
                msg.wave, msg.credits, msg.scrap, msg.rockets
            ),
        });
    }
    for msg in core_destroyed.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Error,
            text: format!(
                "WARP CORE BREACHED AT WAVE {} — EVACUATED TO FRONTIER BAY",
                msg.wave_reached
            ),
        });
    }
}

fn outpost_toasts_system(
    mut placed: MessageReader<OutpostStructurePlacedMessage>,
    mut destroyed: MessageReader<OutpostStructureDestroyedMessage>,
    mut raids: MessageReader<OutpostRaidStartedMessage>,
    mut toasts: MessageWriter<UiToastMessage>,
) {
    for msg in placed.read() {
        let stats = structure_stats(msg.kind);
        toasts.write(UiToastMessage {
            kind: ToastKind::Success,
            text: format!("Deployed {}", stats.display_name),
        });
    }
    for msg in destroyed.read() {
        let stats = structure_stats(msg.kind);
        toasts.write(UiToastMessage {
            kind: ToastKind::Error,
            text: format!("OUTPOST STRUCTURE DESTROYED: {}", stats.display_name),
        });
    }
    for _ in raids.read() {
        toasts.write(UiToastMessage {
            kind: ToastKind::Error,
            text: "WARNING: ALIEN RAID INCOMING ON OUTPOST!".to_string(),
        });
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
    if let Some(arch) = stats.weapon_archetype {
        parts.push(format!("{arch:?}"));
    }
    if let Some(sh_arch) = stats.shield_archetype {
        parts.push(format!("{sh_arch:?}"));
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
