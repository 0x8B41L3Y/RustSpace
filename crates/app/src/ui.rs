//! Dark sci-fi Bevy 0.20.1 UI overlay: Main HUD, Controls Guide, Collapsible Dev Bar,
//! Bottom Action Bar, Live Minimap, Station Shop Modal, and Ship Hangar Modal.

use bevy::picking::events::PointerClick;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui::Pressed;
use bevy::ui_widgets::Button as UiButton;
use domain::config::{
    MAX_UPGRADE_TIER, ammo_pack_catalog, item_catalog, laser_ammo_stats, reactor_core_catalog,
};
use domain::economy::{calculate_upgrade_cost, can_upgrade_item, format_credits_short};
use domain::models::{AlienType, AmmoPackKind, ItemType, LaserAmmoType, WeaponArchetype};
use sim::{
    AbilityCooldowns, Alien, AmmoStock, DashState, DevCommandMessage, Health, Player, PlayerInput,
    PlayerLoadout, PlayerProgression, Position2D, PurchaseAmmoPackMessage, PurchaseItemMessage,
    PurchaseReactorMessage, Shield, SimPaused, ToggleEquipMessage, UpgradeItemMessage, WorldConfig,
    from_bevy_vec2,
};

const PANEL_BG: Color = Color::srgba(0.04, 0.06, 0.11, 0.88);
const CARD_BG: Color = Color::srgba(0.07, 0.10, 0.17, 0.94);
const MODAL_BG: Color = Color::srgba(0.02, 0.04, 0.08, 0.94);
const CYAN_BORDER: Color = Color::srgba(0.15, 0.85, 1.0, 0.75);
const DIM_BORDER: Color = Color::srgba(0.25, 0.35, 0.5, 0.55);
const BTN_NORMAL: Color = Color::srgba(0.10, 0.16, 0.26, 0.95);
const BTN_ACTIVE: Color = Color::srgba(0.12, 0.42, 0.55, 0.95);
const BTN_DISABLED: Color = Color::srgba(0.12, 0.12, 0.16, 0.65);

const MINIMAP_W: f32 = 200.0;
const MINIMAP_H: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveModal {
    #[default]
    None,
    Shop,
    Hangar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShopTab {
    #[default]
    All,
    Lasers,
    Shields,
    Engines,
    Reactors,
    Ammo,
}

#[derive(Resource, Default)]
pub struct UiState {
    pub active_modal: ActiveModal,
    pub shop_tab: ShopTab,
    pub show_controls: bool,
    pub show_dev_bar: bool,
    pub modal_dirty: bool,
}

#[derive(Component)]
enum UiAction {
    ToggleControls,
    ToggleDevBar,
    OpenShop,
    OpenHangar,
    CloseModal,
    SelectShopTab(ShopTab),
    SelectAmmo(LaserAmmoType),
    BuyItem(String),
    BuyReactor(String),
    BuyAmmo(AmmoPackKind),
    ToggleEquip(String),
    UpgradeItem(String),
    Dev(DevCommandMessage),
}

#[derive(Component)]
struct HudStatusText;

#[derive(Component)]
struct ControlsPanel;

#[derive(Component)]
struct DevBarPanel;

#[derive(Component)]
struct AmmoSlotButton(LaserAmmoType);

#[derive(Component)]
struct AmmoSlotLabel(LaserAmmoType);

#[derive(Component)]
struct DashCooldownText;

#[derive(Component)]
struct RocketCooldownText;

#[derive(Component)]
struct EmpCooldownText;

#[derive(Component)]
struct ShopNavButton;

#[derive(Component)]
struct MinimapContainer;

#[derive(Component)]
struct MinimapPlayerDot;

#[derive(Component)]
struct MinimapAlienBlip;

#[derive(Component)]
struct ModalRoot;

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
            .add_observer(handle_ui_button_clicks)
            .add_systems(Startup, spawn_main_hud)
            .add_systems(
                Update,
                (
                    handle_ui_hotkeys,
                    sync_sim_pause,
                    update_hud_text_and_bars,
                    update_minimap,
                    rebuild_modal_if_dirty,
                )
                    .chain(),
            );
    }
}

fn spawn_main_hud(mut commands: Commands, config: Res<WorldConfig>) {
    // --- Top-Left: Status Panel + [? CONTROLS] Toggle ---
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            left: Val::Px(12.0),
            top: Val::Px(12.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                Node {
                    padding: UiRect::all(Val::Px(10.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(CYAN_BORDER),
            ))
            .with_children(|panel| {
                panel.spawn((
                    HudStatusText,
                    Text::new("Initializing telemetry..."),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.85, 0.96, 1.0)),
                ));
            });

            col.spawn((
                UiButton,
                Hovered::default(),
                UiAction::ToggleControls,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BackgroundColor(BTN_NORMAL),
                BorderColor::all(CYAN_BORDER),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Text::new("[? CONTROLS]"),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.4, 0.95, 1.0)),
                ));
            });

            col.spawn((
                ControlsPanel,
                Node {
                    display: Display::None,
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(DIM_BORDER),
            ))
            .with_children(|p| {
                p.spawn((
                    Text::new(
                        "WASD / Arrows: Move\nLMB: Primary Fire\nSpace / RMB / F: Homing Rockets\nShift: Micro-Warp Dash\nE: EMP Shockwave\n1-5: Switch Elemental Ammo\nI: Ship Hangar | B: Station Shop (Base)\n`: Toggle Dev Bar | F1-F4: Test Archetypes",
                    ),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.78, 0.88, 0.95)),
                ));
            });
        });

    // --- Top-Right: [DEV ~] Collapsible Toolbar ---
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            top: Val::Px(12.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|col| {
            col.spawn((
                UiButton,
                Hovered::default(),
                UiAction::ToggleDevBar,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(BTN_NORMAL),
                BorderColor::all(Color::srgb(1.0, 0.65, 0.2)),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Text::new("[DEV ~]"),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.8, 0.35)),
                ));
            });

            col.spawn((
                DevBarPanel,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(Color::srgb(1.0, 0.65, 0.2)),
            ))
            .with_children(|bar| {
                spawn_small_button(
                    bar,
                    "+100k C & +200 Scrap",
                    UiAction::Dev(DevCommandMessage::AddResources {
                        credits: 100_000,
                        scrap: 200,
                    }),
                );
                spawn_small_button(
                    bar,
                    "Refill All Ammo",
                    UiAction::Dev(DevCommandMessage::RefillAllAmmo),
                );
                spawn_small_button(bar, "Full Heal", UiAction::Dev(DevCommandMessage::FullHeal));
                spawn_small_button(
                    bar,
                    "Spawn Juggernaut",
                    UiAction::Dev(DevCommandMessage::SpawnJuggernautNearPlayer),
                );
            });
        });

    // --- Bottom-Center: Elemental Ammo Slots + Cooldowns + Hangar/Shop Buttons ---
    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            bottom: Val::Px(12.0),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            justify_content: JustifyContent::Center,
            ..default()
        })
        .with_children(|center| {
            center
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(6.0),
                        padding: UiRect::all(Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(CYAN_BORDER),
                ))
                .with_children(|bar| {
                    let ammo_list = [
                        (LaserAmmoType::Plasma, "1 PLASMA"),
                        (LaserAmmoType::Cryo, "2 CRYO"),
                        (LaserAmmoType::Acid, "3 ACID"),
                        (LaserAmmoType::Arc, "4 ARC"),
                        (LaserAmmoType::Sab, "5 SAB"),
                    ];
                    for (ammo, title) in ammo_list {
                        let accent = hex_to_ui_color(laser_ammo_stats(ammo).color);
                        bar.spawn((
                            UiButton,
                            Hovered::default(),
                            UiAction::SelectAmmo(ammo),
                            AmmoSlotButton(ammo),
                            Node {
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(BTN_NORMAL),
                            BorderColor::all(accent),
                        ))
                        .with_children(|slot| {
                            slot.spawn((
                                AmmoSlotLabel(ammo),
                                Text::new(format!("{title}\n0")),
                                TextFont {
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                            ));
                        });
                    }

                    // Skill cooldown tiles
                    spawn_cooldown_tile(bar, DashCooldownText, "DASH [Shift]");
                    spawn_cooldown_tile(bar, RocketCooldownText, "ROCKET [Space]");
                    spawn_cooldown_tile(bar, EmpCooldownText, "EMP [E]");

                    // Hangar & Shop buttons
                    bar.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::OpenHangar,
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            ..default()
                        },
                        BackgroundColor(BTN_NORMAL),
                        BorderColor::all(CYAN_BORDER),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("HANGAR [I]"),
                            TextFont {
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.45, 0.95, 1.0)),
                        ));
                    });

                    bar.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::OpenShop,
                        ShopNavButton,
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            ..default()
                        },
                        BackgroundColor(BTN_NORMAL),
                        BorderColor::all(Color::srgb(0.2, 0.95, 0.55)),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new("SHOP [B]"),
                            TextFont {
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.35, 1.0, 0.65)),
                        ));
                    });
                });
        });

    // --- Bottom-Right: Live Minimap ---
    let safe_zone = config.safe_zone_rect();
    let sz_left = (safe_zone.x / config.width) * MINIMAP_W;
    let sz_bottom = (safe_zone.y / config.height) * MINIMAP_H;
    let sz_w = (safe_zone.width / config.width) * MINIMAP_W;
    let sz_h = (safe_zone.height / config.height) * MINIMAP_H;

    commands
        .spawn((
            MinimapContainer,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(12.0),
                width: Val::Px(MINIMAP_W),
                height: Val::Px(MINIMAP_H),
                border: UiRect::all(Val::Px(1.5)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.04, 0.08, 0.85)),
            BorderColor::all(CYAN_BORDER),
        ))
        .with_children(|map| {
            // Base Safe Zone box on minimap
            map.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(sz_left),
                    bottom: Val::Px(sz_bottom),
                    width: Val::Px(sz_w),
                    height: Val::Px(sz_h),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.1, 0.9, 0.45, 0.18)),
                BorderColor::all(Color::srgba(0.2, 1.0, 0.55, 0.8)),
            ));

            // Player cyan dot on minimap
            map.spawn((
                MinimapPlayerDot,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(5.0),
                    height: Val::Px(5.0),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.2, 1.0, 1.0)),
            ));
        });
}

fn spawn_small_button(parent: &mut ChildSpawnerCommands, label: &str, action: UiAction) {
    parent
        .spawn((
            UiButton,
            Hovered::default(),
            action,
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(BTN_NORMAL),
            BorderColor::all(DIM_BORDER),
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

fn spawn_cooldown_tile<C: Component>(parent: &mut ChildSpawnerCommands, marker: C, label: &str) {
    parent
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(DIM_BORDER),
        ))
        .with_children(|tile| {
            tile.spawn((
                marker,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.8, 0.92, 1.0)),
            ));
        });
}

fn handle_ui_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui_state: ResMut<UiState>,
    mut controls_q: Query<&mut Node, (With<ControlsPanel>, Without<DevBarPanel>)>,
    mut dev_q: Query<&mut Node, (With<DevBarPanel>, Without<ControlsPanel>)>,
) {
    if keys.just_pressed(KeyCode::Escape) && ui_state.active_modal != ActiveModal::None {
        ui_state.active_modal = ActiveModal::None;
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

#[allow(clippy::too_many_arguments)]
fn handle_ui_button_clicks(
    mut click: On<PointerClick>,
    mut ui_state: ResMut<UiState>,
    mut player_input: ResMut<PlayerInput>,
    mut buy_item: MessageWriter<PurchaseItemMessage>,
    mut buy_reactor: MessageWriter<PurchaseReactorMessage>,
    mut buy_ammo: MessageWriter<PurchaseAmmoPackMessage>,
    mut toggle_equip: MessageWriter<ToggleEquipMessage>,
    mut upgrade_item: MessageWriter<UpgradeItemMessage>,
    mut dev_cmd: MessageWriter<DevCommandMessage>,
    action_q: Query<&UiAction>,
) {
    let Ok(action) = action_q.get(click.entity) else {
        return;
    };
    click.propagate(false);
    match action {
        UiAction::ToggleControls => {
            ui_state.show_controls = !ui_state.show_controls;
        }
        UiAction::ToggleDevBar => {
            ui_state.show_dev_bar = !ui_state.show_dev_bar;
        }
        UiAction::OpenShop => {
            ui_state.active_modal = ActiveModal::Shop;
            ui_state.modal_dirty = true;
        }
        UiAction::OpenHangar => {
            ui_state.active_modal = ActiveModal::Hangar;
            ui_state.modal_dirty = true;
        }
        UiAction::CloseModal => {
            ui_state.active_modal = ActiveModal::None;
            ui_state.modal_dirty = true;
        }
        UiAction::SelectShopTab(tab) => {
            ui_state.shop_tab = *tab;
            ui_state.modal_dirty = true;
        }
        UiAction::SelectAmmo(ammo) => {
            player_input.selected_ammo = *ammo;
        }
        UiAction::BuyItem(id) => {
            buy_item.write(PurchaseItemMessage {
                item_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::BuyReactor(id) => {
            buy_reactor.write(PurchaseReactorMessage {
                reactor_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::BuyAmmo(pack) => {
            buy_ammo.write(PurchaseAmmoPackMessage { pack: *pack });
            ui_state.modal_dirty = true;
        }
        UiAction::ToggleEquip(id) => {
            toggle_equip.write(ToggleEquipMessage {
                item_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::UpgradeItem(id) => {
            upgrade_item.write(UpgradeItemMessage {
                item_id: id.clone(),
            });
            ui_state.modal_dirty = true;
        }
        UiAction::Dev(cmd) => {
            dev_cmd.write(*cmd);
            ui_state.modal_dirty = true;
        }
    }
}

fn sync_sim_pause(ui_state: Res<UiState>, mut paused: ResMut<SimPaused>) {
    let should_pause = ui_state.active_modal != ActiveModal::None;
    if paused.0 != should_pause {
        paused.0 = should_pause;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud_text_and_bars(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    input: Res<PlayerInput>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    player_q: Query<(&Position2D, &Health, &Shield, &DashState, &AbilityCooldowns), With<Player>>,
    mut status_q: Query<&mut Text, With<HudStatusText>>,
    mut ammo_btn_q: Query<(&AmmoSlotButton, &mut BackgroundColor)>,
    mut ammo_label_q: Query<
        (&AmmoSlotLabel, &mut Text),
        (
            Without<HudStatusText>,
            Without<DashCooldownText>,
            Without<RocketCooldownText>,
            Without<EmpCooldownText>,
        ),
    >,
    mut dash_q: Query<
        &mut Text,
        (
            With<DashCooldownText>,
            Without<HudStatusText>,
            Without<RocketCooldownText>,
            Without<EmpCooldownText>,
        ),
    >,
    mut rocket_q: Query<
        &mut Text,
        (
            With<RocketCooldownText>,
            Without<HudStatusText>,
            Without<DashCooldownText>,
            Without<EmpCooldownText>,
        ),
    >,
    mut emp_q: Query<
        &mut Text,
        (
            With<EmpCooldownText>,
            Without<HudStatusText>,
            Without<DashCooldownText>,
            Without<RocketCooldownText>,
        ),
    >,
    mut shop_btn_q: Query<&mut BackgroundColor, (With<ShopNavButton>, Without<AmmoSlotButton>)>,
) {
    if let Ok((pos, hp, shield, dash, abilities)) = player_q.single() {
        let archetype = input
            .weapon_archetype_override
            .unwrap_or(loadout.stats.dominant_weapon_archetype);
        let archetype_label = match archetype {
            WeaponArchetype::Pulse => "Pulse",
            WeaponArchetype::Flak => "Flak",
            WeaponArchetype::Railgun => "Railgun",
            WeaponArchetype::Mortar => "Mortar",
        };
        let in_base = config.safe_zone_rect().contains(from_bevy_vec2(pos.0));

        if let Ok(mut text) = status_q.single_mut() {
            text.0 = format!(
                "HP: {:.0} / {:.0}   SHD: {:.0} / {:.0}\nXP: {}   Credits: {} C   Scrap: {}\nWeapon: {}   Reactor: {:.0} / {:.0} MW{}",
                hp.current,
                hp.max,
                shield.current,
                shield.max,
                progression.xp,
                progression.credits,
                progression.scrap,
                archetype_label,
                loadout.stats.total_power_draw,
                loadout.max_power_capacity(),
                if in_base { "   [BASE SAFE ZONE]" } else { "" }
            );
        }

        if let Ok(mut bg) = shop_btn_q.single_mut() {
            bg.0 = if in_base {
                Color::srgba(0.10, 0.36, 0.22, 0.95)
            } else {
                BTN_NORMAL
            };
        }

        let dash_cd = (config.dash_cooldown_secs
            - (time.elapsed_secs_f64() - dash.last_dash_time) as f32)
            .max(0.0);
        if let Ok(mut text) = dash_q.single_mut() {
            text.0 = if dash_cd <= 0.05 {
                "DASH [Shift]\nREADY".to_string()
            } else {
                format!("DASH [Shift]\n{dash_cd:.1}s")
            };
        }

        if let Ok(mut text) = rocket_q.single_mut() {
            text.0 = if abilities.rocket_remaining <= 0.05 {
                format!("ROCKET [Space]\n{} READY", ammo.rockets)
            } else {
                format!(
                    "ROCKET [Space]\n{} ({:.1}s)",
                    ammo.rockets, abilities.rocket_remaining
                )
            };
        }

        if let Ok(mut text) = emp_q.single_mut() {
            text.0 = if abilities.emp_remaining <= 0.05 {
                "EMP [E]\nREADY".to_string()
            } else {
                format!("EMP [E]\n{:.1}s", abilities.emp_remaining)
            };
        }
    }

    for (slot, mut bg) in &mut ammo_btn_q {
        bg.0 = if slot.0 == input.selected_ammo {
            BTN_ACTIVE
        } else {
            BTN_NORMAL
        };
    }

    for (slot, mut text) in &mut ammo_label_q {
        let label = match slot.0 {
            LaserAmmoType::Plasma => "1 PLASMA",
            LaserAmmoType::Cryo => "2 CRYO",
            LaserAmmoType::Acid => "3 ACID",
            LaserAmmoType::Arc => "4 ARC",
            LaserAmmoType::Sab => "5 SAB",
        };
        text.0 = format!("{label}\n{}", ammo.quantity(slot.0));
    }
}

fn update_minimap(
    mut commands: Commands,
    config: Res<WorldConfig>,
    player_q: Query<&Position2D, With<Player>>,
    alien_q: Query<(&Alien, &Position2D)>,
    map_q: Query<Entity, With<MinimapContainer>>,
    mut player_dot_q: Query<&mut Node, With<MinimapPlayerDot>>,
    existing_blips_q: Query<Entity, With<MinimapAlienBlip>>,
) {
    if let (Ok(p_pos), Ok(mut dot_node)) = (player_q.single(), player_dot_q.single_mut()) {
        dot_node.left =
            Val::Px(((p_pos.0.x / config.width) * MINIMAP_W - 2.5).clamp(0.0, MINIMAP_W - 5.0));
        dot_node.bottom =
            Val::Px(((p_pos.0.y / config.height) * MINIMAP_H - 2.5).clamp(0.0, MINIMAP_H - 5.0));
    }

    for blip in &existing_blips_q {
        commands.entity(blip).despawn();
    }

    if let Ok(map_entity) = map_q.single() {
        commands.entity(map_entity).with_children(|map| {
            for (alien, pos) in &alien_q {
                let (color, size) = match alien.alien_type {
                    AlienType::Swarmer => (Color::srgb(1.0, 0.45, 0.15), 3.0),
                    AlienType::Skirmisher => (Color::srgb(1.0, 0.9, 0.2), 3.5),
                    AlienType::Sniper => (Color::srgb(1.0, 0.2, 0.35), 3.5),
                    AlienType::Juggernaut => (Color::srgb(0.95, 0.25, 1.0), 5.0),
                };
                let left = ((pos.0.x / config.width) * MINIMAP_W - size * 0.5)
                    .clamp(0.0, MINIMAP_W - size);
                let bottom = ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                    .clamp(0.0, MINIMAP_H - size);
                map.spawn((
                    MinimapAlienBlip,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        bottom: Val::Px(bottom),
                        width: Val::Px(size),
                        height: Val::Px(size),
                        ..default()
                    },
                    BackgroundColor(color),
                ));
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn rebuild_modal_if_dirty(
    mut commands: Commands,
    mut ui_state: ResMut<UiState>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    existing_modal_q: Query<Entity, With<ModalRoot>>,
) {
    let should_rebuild = ui_state.modal_dirty
        || (ui_state.active_modal != ActiveModal::None
            && (progression.is_changed() || loadout.is_changed() || ammo.is_changed()));

    if !should_rebuild {
        return;
    }
    ui_state.modal_dirty = false;

    for entity in &existing_modal_q {
        commands.entity(entity).despawn();
    }

    match ui_state.active_modal {
        ActiveModal::None => {}
        ActiveModal::Shop => {
            spawn_shop_modal(
                &mut commands,
                ui_state.shop_tab,
                &progression,
                &loadout,
                &ammo,
            );
        }
        ActiveModal::Hangar => {
            spawn_hangar_modal(&mut commands, &progression, &loadout);
        }
    }
}

fn spawn_shop_modal(
    commands: &mut Commands,
    active_tab: ShopTab,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    ammo: &AmmoStock,
) {
    commands
        .spawn((
            ModalRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(48.0),
                right: Val::Px(48.0),
                top: Val::Px(48.0),
                bottom: Val::Px(84.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(14.0)),
                row_gap: Val::Px(10.0),
                border: UiRect::all(Val::Px(2.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor::all(CYAN_BORDER),
            GlobalZIndex(20),
        ))
        .with_children(|root| {
            // Header row
            root.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|hdr| {
                hdr.spawn((
                    Text::new(format!(
                        "STATION SHOP   |   Credits: {} C   |   Reactor: {:.0} / {:.0} MW",
                        progression.credits,
                        loadout.stats.total_power_draw,
                        loadout.max_power_capacity()
                    )),
                    TextFont {
                        font_size: FontSize::Px(16.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));

                hdr.spawn(Node {
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|btns| {
                    spawn_small_button(btns, "HANGAR [I]", UiAction::OpenHangar);
                    spawn_small_button(btns, "CLOSE [ESC]", UiAction::CloseModal);
                });
            });

            // Tabs row
            root.spawn(Node {
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|tabs| {
                let list = [
                    (ShopTab::All, "ALL"),
                    (ShopTab::Lasers, "LASERS"),
                    (ShopTab::Shields, "SHIELDS"),
                    (ShopTab::Engines, "ENGINES"),
                    (ShopTab::Reactors, "REACTORS"),
                    (ShopTab::Ammo, "AMMO"),
                ];
                for (tab, label) in list {
                    tabs.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::SelectShopTab(tab),
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(if tab == active_tab {
                            BTN_ACTIVE
                        } else {
                            BTN_NORMAL
                        }),
                        BorderColor::all(if tab == active_tab {
                            CYAN_BORDER
                        } else {
                            DIM_BORDER
                        }),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            Text::new(label),
                            TextFont {
                                font_size: FontSize::Px(12.0),
                                ..default()
                            },
                            TextColor(Color::WHITE),
                        ));
                    });
                }
            });

            // Cards grid
            root.spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(8.0),
                row_gap: Val::Px(8.0),
                overflow: Overflow::clip(),
                ..default()
            })
            .with_children(|grid| match active_tab {
                ShopTab::Reactors => {
                    for core in reactor_core_catalog() {
                        let owned = loadout.purchased_reactors.contains(&core.id);
                        let affordable = progression.credits >= core.price;
                        let (btn_label, bg) = if owned {
                            ("INSTALLED".to_string(), BTN_DISABLED)
                        } else if affordable {
                            (
                                format!("BUY ({} C)", format_credits_short(core.price)),
                                BTN_ACTIVE,
                            )
                        } else {
                            (
                                format!("{} C", format_credits_short(core.price)),
                                BTN_DISABLED,
                            )
                        };
                        spawn_shop_card(
                            grid,
                            &core.name,
                            &format!("+{} MW Capacity", core.bonus_mw as u32),
                            &btn_label,
                            bg,
                            UiAction::BuyReactor(core.id),
                        );
                    }
                }
                ShopTab::Ammo => {
                    for pack in ammo_pack_catalog() {
                        let (cur, cap) = ammo.pack_reserves(pack.kind);
                        let full = ammo.is_pack_full(pack.kind);
                        let affordable = progression.credits >= pack.price;
                        let (btn_label, bg) = if full {
                            ("FULL".to_string(), BTN_DISABLED)
                        } else if affordable {
                            (
                                format!("BUY ({} C)", format_credits_short(pack.price)),
                                BTN_ACTIVE,
                            )
                        } else {
                            (
                                format!("{} C", format_credits_short(pack.price)),
                                BTN_DISABLED,
                            )
                        };
                        spawn_shop_card(
                            grid,
                            pack.name,
                            &format!("+{} rounds  ({}/{})", pack.amount, cur, cap),
                            &btn_label,
                            bg,
                            UiAction::BuyAmmo(pack.kind),
                        );
                    }
                }
                _ => {
                    for item in item_catalog() {
                        let matches_tab = match active_tab {
                            ShopTab::All => true,
                            ShopTab::Lasers => item.item_type == ItemType::Laser,
                            ShopTab::Shields => item.item_type == ItemType::ShieldGenerator,
                            ShopTab::Engines => item.item_type == ItemType::SpeedGenerator,
                            ShopTab::Reactors | ShopTab::Ammo => false,
                        };
                        if !matches_tab {
                            continue;
                        }

                        let stat_line = format_item_stat_line(&item.stats);
                        let owned = loadout.owns_item(&item.id);
                        let equipped = loadout.is_equipped(&item.id);
                        let can_equip = loadout.can_equip_owned(&item.id);
                        let affordable = progression.credits >= item.price;

                        let (btn_label, bg, action) = if owned {
                            if equipped {
                                (
                                    "UNEQUIP".to_string(),
                                    BTN_ACTIVE,
                                    UiAction::ToggleEquip(item.id.clone()),
                                )
                            } else if can_equip {
                                (
                                    "EQUIP".to_string(),
                                    BTN_NORMAL,
                                    UiAction::ToggleEquip(item.id.clone()),
                                )
                            } else {
                                (
                                    "POWER LIMIT".to_string(),
                                    BTN_DISABLED,
                                    UiAction::ToggleEquip(item.id.clone()),
                                )
                            }
                        } else if affordable {
                            (
                                format!("BUY ({} C)", format_credits_short(item.price)),
                                BTN_ACTIVE,
                                UiAction::BuyItem(item.id.clone()),
                            )
                        } else {
                            (
                                format!("{} C", format_credits_short(item.price)),
                                BTN_DISABLED,
                                UiAction::BuyItem(item.id.clone()),
                            )
                        };

                        spawn_shop_card(grid, &item.name, &stat_line, &btn_label, bg, action);
                    }
                }
            });
        });
}

fn spawn_shop_card(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    stats: &str,
    btn_label: &str,
    btn_bg: Color,
    action: UiAction,
) {
    parent
        .spawn((
            Node {
                width: Val::Px(215.0),
                padding: UiRect::all(Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(5.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(DIM_BORDER),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new(title),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgb(0.92, 0.97, 1.0)),
            ));
            card.spawn((
                Text::new(stats),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.65, 0.85, 0.95)),
            ));
            card.spawn((
                UiButton,
                Hovered::default(),
                action,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BackgroundColor(btn_bg),
                BorderColor::all(CYAN_BORDER),
            ))
            .with_children(|b| {
                b.spawn((
                    Text::new(btn_label),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(Color::WHITE),
                ));
            });
        });
}

fn spawn_hangar_modal(
    commands: &mut Commands,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
) {
    let draw = loadout.stats.total_power_draw;
    let cap = loadout.max_power_capacity();
    let ratio = if cap > 0.0 {
        (draw / cap).clamp(0.0, 1.0)
    } else {
        0.0
    };

    commands
        .spawn((
            ModalRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(48.0),
                right: Val::Px(48.0),
                top: Val::Px(48.0),
                bottom: Val::Px(84.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(14.0)),
                row_gap: Val::Px(10.0),
                border: UiRect::all(Val::Px(2.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor::all(CYAN_BORDER),
            GlobalZIndex(20),
        ))
        .with_children(|root| {
            // Header
            root.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|hdr| {
                hdr.spawn((
                    Text::new(format!(
                        "SHIP HANGAR   |   Credits: {} C   |   Scrap: {}   |   Reactor: {:.0} / {:.0} MW",
                        progression.credits, progression.scrap, draw, cap
                    )),
                    TextFont {
                        font_size: FontSize::Px(15.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));

                hdr.spawn(Node {
                    column_gap: Val::Px(8.0),
                    ..default()
                })
                .with_children(|btns| {
                    spawn_small_button(btns, "SHOP [B]", UiAction::OpenShop);
                    spawn_small_button(btns, "CLOSE [ESC]", UiAction::CloseModal);
                });
            });

            // Reactor Power Grid bar
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(12.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.08, 0.12, 0.18, 1.0)),
                BorderColor::all(DIM_BORDER),
            ))
            .with_children(|bar_bg| {
                bar_bg.spawn((
                    Node {
                        width: Val::Percent(ratio * 100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(if ratio > 0.9 {
                        Color::srgb(1.0, 0.35, 0.2)
                    } else {
                        Color::srgb(0.2, 0.85, 1.0)
                    }),
                ));
            });

            // Owned items list
            if loadout.inventory.is_empty() {
                root.spawn((
                    Text::new("No equipment owned yet. Open STATION SHOP [B] to purchase gear."),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.7, 0.8, 0.9)),
                ));
            } else {
                root.spawn(Node {
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(8.0),
                    row_gap: Val::Px(8.0),
                    overflow: Overflow::clip(),
                    ..default()
                })
                .with_children(|grid| {
                    for item in &loadout.inventory {
                        let equipped = loadout.is_equipped(&item.id);
                        let can_equip = loadout.can_equip_owned(&item.id);
                        let upgrade_cost = calculate_upgrade_cost(item);
                        let can_upg =
                            can_upgrade_item(item, progression.credits, progression.scrap);

                        grid.spawn((
                            Node {
                                width: Val::Px(260.0),
                                padding: UiRect::all(Val::Px(8.0)),
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(5.0),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(CARD_BG),
                            BorderColor::all(if equipped { CYAN_BORDER } else { DIM_BORDER }),
                        ))
                        .with_children(|card| {
                            card.spawn((
                                Text::new(format!("{} [T{}]", item.name, item.tier)),
                                TextFont {
                                    font_size: FontSize::Px(12.0),
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                            ));
                            card.spawn((
                                Text::new(format_item_stat_line(&item.stats)),
                                TextFont {
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.65, 0.85, 0.95)),
                            ));

                            card.spawn(Node {
                                column_gap: Val::Px(6.0),
                                ..default()
                            })
                            .with_children(|row| {
                                let (eq_label, eq_bg) = if equipped {
                                    ("UNEQUIP", BTN_ACTIVE)
                                } else if can_equip {
                                    ("EQUIP", BTN_NORMAL)
                                } else {
                                    ("POWER LIMIT", BTN_DISABLED)
                                };
                                row.spawn((
                                    UiButton,
                Hovered::default(),
                                    UiAction::ToggleEquip(item.id.clone()),
                                    Node {
                                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                        border: UiRect::all(Val::Px(1.0)),
                                        ..default()
                                    },
                                    BackgroundColor(eq_bg),
                                    BorderColor::all(CYAN_BORDER),
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(eq_label),
                                        TextFont {
                                            font_size: FontSize::Px(11.0),
                                            ..default()
                                        },
                                        TextColor(Color::WHITE),
                                    ));
                                });

                                let (upg_label, upg_bg) = if item.tier >= MAX_UPGRADE_TIER {
                                    ("MAX T5".to_string(), BTN_DISABLED)
                                } else if can_upg {
                                    (
                                        format!(
                                            "UPGRADE +15% ({}S + {}C)",
                                            upgrade_cost.scrap,
                                            format_credits_short(upgrade_cost.credits)
                                        ),
                                        BTN_ACTIVE,
                                    )
                                } else {
                                    (
                                        format!(
                                            "UPGRADE ({}S + {}C)",
                                            upgrade_cost.scrap,
                                            format_credits_short(upgrade_cost.credits)
                                        ),
                                        BTN_DISABLED,
                                    )
                                };
                                row.spawn((
                                    UiButton,
                Hovered::default(),
                                    UiAction::UpgradeItem(item.id.clone()),
                                    Node {
                                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                        border: UiRect::all(Val::Px(1.0)),
                                        ..default()
                                    },
                                    BackgroundColor(upg_bg),
                                    BorderColor::all(Color::srgb(1.0, 0.75, 0.25)),
                                ))
                                .with_children(|b| {
                                    b.spawn((
                                        Text::new(upg_label),
                                        TextFont {
                                            font_size: FontSize::Px(10.5),
                                            ..default()
                                        },
                                        TextColor(Color::WHITE),
                                    ));
                                });
                            });
                        });
                    }
                });
            }
        });
}

fn format_item_stat_line(stats: &domain::models::ItemStats) -> String {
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

fn hex_to_ui_color(hex: u32) -> Color {
    let r = ((hex >> 16) & 0xff) as f32 / 255.0;
    let g = ((hex >> 8) & 0xff) as f32 / 255.0;
    let b = (hex & 0xff) as f32 / 255.0;
    Color::srgb(r, g, b)
}
