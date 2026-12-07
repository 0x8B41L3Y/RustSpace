//! Dark sci-fi Bevy 0.20.1 UI overlay: Main HUD, Controls Guide, Collapsible Dev Bar,
//! Bottom Action Bar, Live Minimap, Animated Toasts, Station Shop Modal, and Ship Hangar Modal.

mod dev_bar;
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
use domain::config::{MAX_UPGRADE_TIER, ammo_pack_for, item_catalog, reactor_core_catalog};
use domain::economy::{can_afford, can_purchase_item, can_upgrade_item};
use domain::equipment::can_equip_item;
use domain::models::{AmmoPackKind, InventoryItem, LaserAmmoType};
use domain::progression::{
    MAX_SHIP_UPGRADE_TIER, ShipHullId, ShipUpgradeKind, ship_hull_def, ship_upgrade_cost,
    ship_upgrade_name,
};
use domain::settings::{BloomPreset, DisplaySettings, FpsLimit};
use sim::{
    AmmoStock, DevCommandMessage, PlayerInput, PlayerLoadout, PlayerProgression,
    PurchaseAmmoPackMessage, PurchaseItemMessage, PurchaseReactorMessage, PurchaseShipHullMessage,
    PurchaseSystemUpgradeMessage, SelectShipHullMessage, SimPaused, ToggleEquipMessage,
    UpgradeItemMessage,
};

use crate::AppSet;
use crate::audio::{AudioCategory, UiSoundEvent};
use crate::camera::LiveCameraState;
use crate::input::{ControlMode, toggle_control_mode};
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShopTab {
    #[default]
    All,
    Ships,
    Systems,
    Lasers,
    Shields,
    Engines,
    Reactors,
    Ammo,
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
    pub show_controls: bool,
    pub show_dev_bar: bool,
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
    CloseModal,
    SelectShopTab(ShopTab),
    SelectAmmo(LaserAmmoType),
    BuyItem(String),
    BuyReactor(String),
    BuyAmmo(AmmoPackKind),
    BuyShipHull(ShipHullId),
    SelectShipHull(ShipHullId),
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
            .init_resource::<hud::HudAnimationState>()
            .init_resource::<minimap::MinimapBlipPool>()
            .add_message::<UiToastMessage>()
            .add_observer(handle_ui_button_clicks)
            .add_systems(Startup, (hud::spawn_main_hud, spawn_toast_container))
            .add_systems(
                Update,
                (
                    handle_ui_hotkeys,
                    sync_sim_pause,
                    hud::update_control_mode_pill_system,
                    hud::update_hud_telemetry_bars_system,
                    hud::update_hud_action_bar_system,
                    hud::update_jump_gate_prompt_system,
                    minimap::update_minimap,
                    rebuild_modal_if_dirty,
                    handle_toast_messages_system,
                    animate_toasts_system,
                    animate_ui_buttons_system,
                    play_ui_hover_sound_system,
                    sync_ui_cursor_system,
                )
                    .chain()
                    .after(sim::systems::process_economy_and_loadout_system)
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
    toggle_equip: MessageWriter<'w, ToggleEquipMessage>,
    upgrade_item: MessageWriter<'w, UpgradeItemMessage>,
    dev_cmd: MessageWriter<'w, DevCommandMessage>,
    save_cmd: MessageWriter<'w, SaveUiCommand>,
    toasts: MessageWriter<'w, UiToastMessage>,
    ui_sound: MessageWriter<'w, UiSoundEvent>,
}

#[allow(clippy::too_many_arguments)]
fn handle_ui_button_clicks(
    mut click: On<PointerClick>,
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    mut control_mode: ResMut<ControlMode>,
    mut live_cam: ResMut<LiveCameraState>,
    mut settings: ResMut<AppSettings>,
    mut save_state: ResMut<SaveRuntimeState>,
    mut player_input: ResMut<PlayerInput>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    mut msgs: UiActionMessages,
    player_q: Query<&sim::Position2D, With<sim::Player>>,
    action_q: Query<&UiAction>,
) {
    let Ok(action) = action_q.get(click.entity) else {
        return;
    };
    click.propagate(false);

    let (flash_color, sound_event) = match action {
        UiAction::ToggleControlMode => {
            let player_pos = player_q.single().ok().map(|p| p.0);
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
            settings.ui_scale = *scale;
            settings.0 = settings.0.sanitized();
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
    existing_modal_q: Query<Entity, With<ModalRoot>>,
) {
    if (matches!(
        ui_state.active_modal,
        ActiveModal::Shop | ActiveModal::Hangar
    ) && (progression.is_changed() || loadout.is_changed() || ammo.is_changed()))
        || (ui_state.active_modal == ActiveModal::Settings && settings.is_changed())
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
            );
        }
        ActiveModal::Hangar => {
            hangar::spawn_hangar_modal(&mut commands, &progression, &loadout);
        }
        ActiveModal::Settings => {
            settings_modal::spawn_settings_modal(
                &mut commands,
                ui_state.settings_tab,
                &settings.0,
                &save_state,
            );
        }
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
