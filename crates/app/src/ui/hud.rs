//! Main HUD telemetry bars, collapsible controls guide, and animated bottom action bar.

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::combat::is_destroyed;
use domain::config::laser_ammo_stats;
use domain::defense::{ALL_TURRET_KINDS, TurretKind, turret_stats};
use domain::economy::format_credits_short;
use domain::fleet::fleet_unit_stats;
use domain::models::{LaserAmmoType, WeaponArchetype};
use domain::sector::{SectorId, sector_definition};
use sim::{
    AbilityCooldowns, ActiveSector, Alien, AmmoStock, DashState, DefensePhase, DefenseWaveState,
    FleetCommandState, FleetStance, FleetUnit, Health, JumpGate, Player, PlayerInput,
    PlayerLoadout, PlayerProgression, Position2D, Shield, WarpCore, WorldConfig, from_bevy_vec2,
};

use crate::input::{ControlMode, FleetSelection};

use super::theme::{
    CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, FLASH_AMBER, FLASH_CYAN, PANEL_BG,
    UiButtonStyle, UiClickFlash, UiTileBaseColors, active_glow_shadow, lerp_color, panel_shadow,
};
use super::{UiAction, dev_bar, hex_to_ui_color, minimap};

#[derive(Resource)]
pub(super) struct HudAnimationState {
    hp_ratio: f32,
    shield_ratio: f32,
    reactor_ratio: f32,
    last_selected_ammo: LaserAmmoType,
    dash_was_cooling: bool,
    rocket_was_cooling: bool,
    emp_was_cooling: bool,
}

impl Default for HudAnimationState {
    fn default() -> Self {
        Self {
            hp_ratio: 1.0,
            shield_ratio: 1.0,
            reactor_ratio: 0.0,
            last_selected_ammo: LaserAmmoType::Plasma,
            dash_was_cooling: false,
            rocket_was_cooling: false,
            emp_was_cooling: false,
        }
    }
}

#[derive(Component)]
pub(super) struct HudSectorText;

#[derive(Component)]
pub(super) struct HudStatusText;

#[derive(Component)]
pub(super) struct JumpGatePromptPill;

#[derive(Component)]
pub(super) struct JumpGatePromptText;

#[derive(Component)]
pub(super) struct HudHpBarFill;

#[derive(Component)]
pub(super) struct HudHpBarText;

#[derive(Component)]
pub(super) struct HudShieldBarFill;

#[derive(Component)]
pub(super) struct HudShieldBarText;

#[derive(Component)]
pub(super) struct HudReactorBarFill;

#[derive(Component)]
pub(super) struct HudReactorBarText;

#[derive(Component)]
pub(super) struct ControlsPanel;

#[derive(Component)]
pub(super) struct AmmoSlotButton(LaserAmmoType);

#[derive(Component)]
pub(super) struct AmmoSlotLabel(LaserAmmoType);

#[derive(Component)]
pub(super) struct DashCooldownTile;

#[derive(Component)]
pub(super) struct DashCooldownText;

#[derive(Component)]
pub(super) struct DashCooldownBar;

#[derive(Component)]
pub(super) struct RocketCooldownTile;

#[derive(Component)]
pub(super) struct RocketCooldownText;

#[derive(Component)]
pub(super) struct RocketCooldownBar;

#[derive(Component)]
pub(super) struct EmpCooldownTile;

#[derive(Component)]
pub(super) struct EmpCooldownText;

#[derive(Component)]
pub(super) struct EmpCooldownBar;

#[derive(Component)]
pub(super) struct ShopNavButton;

#[derive(Component)]
pub(super) struct ShopNavLabel;

#[derive(Component)]
pub(super) struct ControlModePillButton;

#[derive(Component)]
pub(super) struct ControlModePillText;

#[derive(Component)]
pub(super) struct FleetStanceButton(FleetStance);

#[derive(Component)]
pub(super) struct FleetSelectedBadgeText;

#[derive(Component)]
pub(super) struct DefenseWaveBanner;

#[derive(Component)]
pub(super) struct DefenseWaveBannerText;

#[derive(Component)]
pub(super) struct DefenseBuildBar;

#[derive(Component)]
pub(super) struct DefenseTurretButton(TurretKind);

#[derive(Component)]
pub(super) struct StartWaveEarlyButton;

pub(super) fn spawn_main_hud(mut commands: Commands, config: Res<WorldConfig>) {
    // --- Top-Left: Telemetry Panel with Animated Bars + [? CONTROLS] Toggle ---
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
                    width: Val::Px(286.0),
                    padding: UiRect::all(Val::Px(10.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(CYAN_BORDER),
                panel_shadow(),
            ))
            .with_children(|panel| {
                panel.spawn((
                    HudSectorText,
                    Text::new("SECTOR 1: FRONTIER BAY"),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.35, 0.92, 1.0)),
                ));

                spawn_telemetry_bar(
                    panel,
                    "HULL",
                    HudHpBarFill,
                    HudHpBarText,
                    Color::srgb(0.22, 0.90, 0.45),
                );
                spawn_telemetry_bar(
                    panel,
                    "SHLD",
                    HudShieldBarFill,
                    HudShieldBarText,
                    Color::srgb(0.20, 0.85, 1.0),
                );
                spawn_telemetry_bar(
                    panel,
                    "GRID",
                    HudReactorBarFill,
                    HudReactorBarText,
                    Color::srgb(0.55, 0.45, 1.0),
                );

                panel.spawn((
                    HudStatusText,
                    Text::new("Initializing telemetry..."),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.80, 0.92, 1.0)),
                ));
            });

            let ctrl_style = UiButtonStyle::primary();
            col.spawn((
                UiButton,
                Hovered::default(),
                UiAction::ToggleControls,
                ctrl_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BackgroundColor(ctrl_style.normal_bg),
                BorderColor::all(ctrl_style.normal_border),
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
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(DIM_BORDER),
                panel_shadow(),
            ))
            .with_children(|p| {
                p.spawn((
                    Text::new(
                        "WASD / Arrows: Move (Pilot) / Pan Camera (Tactical)\nTab: Toggle Pilot / Tactical Command View\nC / Home: Center Camera on Flagship (Tactical)\nLMB: Primary Fire (Pilot) | LMB Drag: Select Fleet (Tactical)\nRMB: Rockets (Pilot) | Move / Focus Fire (Tactical)\nA+LMB: Attack-Move | S/H: Hold | G: Escort (Tactical)\nCtrl+1-4: Bind Control Groups | 1-4: Recall (2x: Center)\nZ / X / V: Fleet Stances (Escort / Engage / Hold)\nSpace / F: Rockets | Shift: Dash | E: EMP | J: Jump Gate\n1-5: Switch Elemental Ammo (Pilot) | Scroll: Live Zoom\nI: Ship Hangar | B: Station Shop | O / F10: Settings | `: Dev",
                    ),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.78, 0.88, 0.95)),
                ));
            });
        });

    // --- Top-Center: Clickable Control Mode Pill ([PILOT • TAB] / [TACTICAL COMMAND • TAB]) ---
    let mode_style = UiButtonStyle::primary();
    commands
        .spawn((
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|center| {
            center
                .spawn((
                    ControlModePillButton,
                    UiButton,
                    Hovered::default(),
                    UiAction::ToggleControlMode,
                    mode_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(mode_style.normal_bg),
                    BorderColor::all(CYAN_BORDER),
                    panel_shadow(),
                ))
                .with_children(|btn| {
                    btn.spawn((
                        ControlModePillText,
                        Pickable::IGNORE,
                        Text::new("[PILOT • TAB]"),
                        TextFont {
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.45, 0.96, 1.0)),
                    ));
                });
        });

    // --- Top-Center (Below Mode Pill): Galaxy Gate Tower Defense Wave Banner ---
    commands
        .spawn((
            DefenseWaveBanner,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                top: Val::Px(50.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|center| {
            center
                .spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(Color::srgba(1.0, 0.78, 0.25, 0.90)),
                    panel_shadow(),
                ))
                .with_children(|pill| {
                    pill.spawn((
                        DefenseWaveBannerText,
                        Text::new("PREP PHASE: 20s — PLACE TURRETS  •  CORE: 100%"),
                        TextFont {
                            font_size: FontSize::Px(12.5),
                            ..default()
                        },
                        TextColor(Color::srgb(1.0, 0.88, 0.42)),
                    ));
                });
        });

    // --- Bottom-Center (Above Action Bar): Defense Turret Build Bar (DefenseGate only) ---
    commands
        .spawn((
            DefenseBuildBar,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                bottom: Val::Px(74.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
        ))
        .with_children(|center| {
            center
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(Color::srgba(1.0, 0.76, 0.25, 0.85)),
                    panel_shadow(),
                ))
                .with_children(|bar| {
                    for kind in ALL_TURRET_KINDS {
                        let stats = turret_stats(kind);
                        let style = UiButtonStyle::primary();
                        bar.spawn((
                            DefenseTurretButton(kind),
                            UiButton,
                            Hovered::default(),
                            UiAction::ArmTurretPlacement(kind),
                            style,
                            UiTransform::IDENTITY,
                            Node {
                                padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                ..default()
                            },
                            BackgroundColor(style.normal_bg),
                            BorderColor::all(style.normal_border),
                        ))
                        .with_children(|btn| {
                            btn.spawn((
                                Pickable::IGNORE,
                                Text::new(format!(
                                    "{} ({}C/{}S)",
                                    stats.short_label,
                                    format_credits_short(stats.credit_cost),
                                    stats.scrap_cost
                                )),
                                TextFont {
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.92, 0.97, 1.0)),
                            ));
                        });
                    }

                    let start_style = UiButtonStyle::amber();
                    bar.spawn((
                        StartWaveEarlyButton,
                        UiButton,
                        Hovered::default(),
                        UiAction::StartDefenseWaveEarly,
                        start_style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(start_style.normal_bg),
                        BorderColor::all(start_style.normal_border),
                    ))
                    .with_children(|btn| {
                        btn.spawn((
                            Pickable::IGNORE,
                            Text::new("START WAVE NOW"),
                            TextFont {
                                font_size: FontSize::Px(11.0),
                                ..default()
                            },
                            TextColor(Color::srgb(1.0, 0.92, 0.55)),
                        ));
                    });
                });
        });

    // --- Top-Right: [DEV ~] Collapsible Toolbar ---
    dev_bar::spawn_dev_bar(&mut commands);

    // --- Bottom-Left: Compact 3-Button Fleet Stance Strip + Selected Unit Badge ---
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                bottom: Val::Px(12.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::all(Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.2)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(CYAN_BORDER),
            panel_shadow(),
        ))
        .with_children(|strip| {
            strip.spawn((
                FleetSelectedBadgeText,
                Text::new("FLEET: 0  |  SELECTED: 0"),
                TextFont {
                    font_size: FontSize::Px(10.5),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));

            strip
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|row| {
                    let stances = [
                        (FleetStance::Escort, "[Z] ESCORT"),
                        (FleetStance::Engage, "[X] ENGAGE"),
                        (FleetStance::Hold, "[V] HOLD"),
                    ];
                    for (stance, label) in stances {
                        let style = UiButtonStyle::subtle();
                        row.spawn((
                            FleetStanceButton(stance),
                            UiButton,
                            Hovered::default(),
                            UiAction::SetFleetStance(stance),
                            style,
                            UiTransform::IDENTITY,
                            Node {
                                padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                ..default()
                            },
                            BackgroundColor(style.normal_bg),
                            BorderColor::all(style.normal_border),
                        ))
                        .with_children(|btn| {
                            btn.spawn((
                                Pickable::IGNORE,
                                Text::new(label),
                                TextFont {
                                    font_size: FontSize::Px(10.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.92, 0.96, 1.0)),
                            ));
                        });
                    }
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
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(CYAN_BORDER),
                    panel_shadow(),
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
                        let selected = ammo == LaserAmmoType::Plasma;
                        let style = UiButtonStyle::ammo_slot(accent, selected);
                        bar.spawn((
                            UiButton,
                            Hovered::default(),
                            UiAction::SelectAmmo(ammo),
                            AmmoSlotButton(ammo),
                            style,
                            UiTransform::IDENTITY,
                            Node {
                                padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                flex_direction: FlexDirection::Column,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(style.normal_bg),
                            BorderColor::all(style.normal_border),
                            BoxShadow::default(),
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

                    // Skill cooldown tiles with live shrinking sweep bars
                    spawn_cooldown_tile(
                        bar,
                        DashCooldownTile,
                        DashCooldownText,
                        DashCooldownBar,
                        "DASH [Shift]",
                        Color::srgba(0.25, 0.85, 1.0, 0.85),
                    );
                    spawn_cooldown_tile(
                        bar,
                        RocketCooldownTile,
                        RocketCooldownText,
                        RocketCooldownBar,
                        "ROCKET [Space]",
                        Color::srgba(1.0, 0.62, 0.20, 0.85),
                    );
                    spawn_cooldown_tile(
                        bar,
                        EmpCooldownTile,
                        EmpCooldownText,
                        EmpCooldownBar,
                        "EMP [E]",
                        Color::srgba(0.45, 0.90, 1.0, 0.85),
                    );

                    // Hangar & Shop buttons
                    let hangar_style = UiButtonStyle::primary();
                    bar.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::OpenHangar,
                        hangar_style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(hangar_style.normal_bg),
                        BorderColor::all(hangar_style.normal_border),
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

                    let shop_style = UiButtonStyle::emerald();
                    bar.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::OpenShop,
                        ShopNavButton,
                        shop_style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                            border: UiRect::all(Val::Px(1.5)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(shop_style.normal_bg),
                        BorderColor::all(shop_style.normal_border),
                        BoxShadow::default(),
                    ))
                    .with_children(|b| {
                        b.spawn((
                            ShopNavLabel,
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

    // --- Jump Gate Proximity Prompt Pill (above bottom action bar) ---
    commands
        .spawn((
            JumpGatePromptPill,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(82.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                display: Display::None,
                ..default()
            },
        ))
        .with_children(|wrap| {
            wrap.spawn((
                Pickable::IGNORE,
                Node {
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(7.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.04, 0.12, 0.22, 0.94)),
                BorderColor::all(Color::srgb(0.35, 0.95, 1.0)),
                panel_shadow(),
            ))
            .with_children(|pill| {
                pill.spawn((
                    JumpGatePromptText,
                    Pickable::IGNORE,
                    Text::new("[J] WARP"),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.75, 0.98, 1.0)),
                ));
            });
        });

    // --- Bottom-Right: Live Minimap ---
    minimap::spawn_minimap(&mut commands, &config);
}

fn spawn_telemetry_bar<F: Component, T: Component>(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    fill_marker: F,
    text_marker: T,
    bar_color: Color,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            width: Val::Percent(100.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                width: Val::Percent(100.0),
                ..default()
            })
            .with_children(|hdr| {
                hdr.spawn((
                    Text::new(label),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.65, 0.80, 0.92)),
                ));
                hdr.spawn((
                    text_marker,
                    Text::new("0 / 0"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.90, 0.96, 1.0)),
                ));
            });

            row.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(7.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(3.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.08, 0.14, 0.95)),
                BorderColor::all(DIM_BORDER),
            ))
            .with_children(|track| {
                track.spawn((
                    fill_marker,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(bar_color),
                ));
            });
        });
}

fn spawn_cooldown_tile<Tile: Component, Txt: Component, Bar: Component>(
    parent: &mut ChildSpawnerCommands,
    tile_marker: Tile,
    text_marker: Txt,
    bar_marker: Bar,
    label: &str,
    bar_color: Color,
) {
    parent
        .spawn((
            tile_marker,
            UiTileBaseColors {
                base_bg: CARD_BG,
                base_border: DIM_BORDER,
            },
            Node {
                padding: UiRect {
                    left: Val::Px(8.0),
                    right: Val::Px(8.0),
                    top: Val::Px(5.0),
                    bottom: Val::Px(6.0),
                },
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(DIM_BORDER),
        ))
        .with_children(|tile| {
            tile.spawn((
                text_marker,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.84, 0.94, 1.0)),
            ));

            tile.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(3.0),
                    border_radius: BorderRadius::all(Val::Px(2.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.08, 0.12, 0.20, 0.9)),
            ))
            .with_children(|track| {
                track.spawn((
                    bar_marker,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(bar_color),
                ));
            });
        });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_hud_telemetry_bars_system(
    real_time: Res<Time>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    input: Res<PlayerInput>,
    progression: Res<PlayerProgression>,
    loadout: Res<PlayerLoadout>,
    mut anim: ResMut<HudAnimationState>,
    player_q: Query<(&Position2D, &Health, &Shield), With<Player>>,
    fleet_q: Query<(&FleetUnit, &Health), Without<Player>>,
    mut text_q: ParamSet<(
        Query<&mut Text, With<HudStatusText>>,
        Query<&mut Text, With<HudHpBarText>>,
        Query<&mut Text, With<HudShieldBarText>>,
        Query<&mut Text, With<HudReactorBarText>>,
        Query<&mut Text, With<ShopNavLabel>>,
        Query<(&mut Text, &mut TextColor), With<HudSectorText>>,
    )>,
    mut bar_q: ParamSet<(
        Query<(&mut Node, &mut BackgroundColor), With<HudHpBarFill>>,
        Query<&mut Node, With<HudShieldBarFill>>,
        Query<(&mut Node, &mut BackgroundColor), With<HudReactorBarFill>>,
    )>,
    mut shop_btn_q: Query<
        (&mut UiButtonStyle, &mut BoxShadow),
        (With<ShopNavButton>, Without<AmmoSlotButton>),
    >,
) {
    let dt = real_time.delta_secs();
    let elapsed = real_time.elapsed_secs();
    let bar_smooth = 1.0 - (-12.0 * dt).exp();

    let Ok((pos, hp, shield)) = player_q.single() else {
        return;
    };

    let target_hp = if hp.max > 0.0 {
        (hp.current / hp.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let target_sh = if shield.max > 0.0 {
        (shield.current / shield.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cap = loadout.max_power_capacity();
    let target_mw = if cap > 0.0 {
        (loadout.stats.total_power_draw / cap).clamp(0.0, 1.0)
    } else {
        0.0
    };

    anim.hp_ratio += (target_hp - anim.hp_ratio) * bar_smooth;
    anim.shield_ratio += (target_sh - anim.shield_ratio) * bar_smooth;
    anim.reactor_ratio += (target_mw - anim.reactor_ratio) * bar_smooth;

    // Hull HP bar (flashes red below 25%)
    if let Ok((mut node, mut bg)) = bar_q.p0().single_mut() {
        node.width = Val::Percent(anim.hp_ratio * 100.0);
        bg.0 = if target_hp < 0.25 {
            let pulse = 0.5 + 0.5 * (elapsed * 12.0).sin();
            lerp_color(
                Color::srgb(0.85, 0.14, 0.16),
                Color::srgb(1.0, 0.38, 0.35),
                pulse,
            )
        } else {
            Color::srgb(0.22, 0.90, 0.45)
        };
    }
    if let Ok(mut text) = text_q.p1().single_mut() {
        text.0 = format!("{:.0} / {:.0}", hp.current, hp.max);
    }

    // Shield bar
    if let Ok(mut node) = bar_q.p1().single_mut() {
        node.width = Val::Percent(anim.shield_ratio * 100.0);
    }
    if let Ok(mut text) = text_q.p2().single_mut() {
        text.0 = format!("{:.0} / {:.0}", shield.current, shield.max);
    }

    // Reactor Grid MW bar (amber >80%, red at 100%)
    if let Ok((mut node, mut bg)) = bar_q.p2().single_mut() {
        node.width = Val::Percent(anim.reactor_ratio * 100.0);
        bg.0 = if target_mw >= 0.999 {
            Color::srgb(1.0, 0.26, 0.28)
        } else if target_mw > 0.80 {
            Color::srgb(1.0, 0.72, 0.20)
        } else {
            Color::srgb(0.55, 0.45, 1.0)
        };
    }
    if let Ok(mut text) = text_q.p3().single_mut() {
        text.0 = format!("{:.0} / {:.0} MW", loadout.stats.total_power_draw, cap);
    }

    // Telemetry footer line
    let archetype = input
        .weapon_archetype_override
        .unwrap_or(loadout.stats.dominant_weapon_archetype);
    let archetype_label = match archetype {
        WeaponArchetype::Pulse => "Pulse",
        WeaponArchetype::Flak => "Flak",
        WeaponArchetype::Railgun => "Railgun",
        WeaponArchetype::Mortar => "Mortar",
    };
    let in_base = config.is_in_safe_zone(from_bevy_vec2(pos.0));

    let sector_def = sector_definition(active_sector.current);
    let sector_header = format!(
        "SECTOR {}: {}",
        active_sector.current.number(),
        sector_def.name.to_uppercase()
    );
    let sector_color = match active_sector.current {
        SectorId::FrontierBay => Color::srgb(0.35, 0.92, 1.0),
        SectorId::AmberBelt => Color::srgb(1.0, 0.76, 0.30),
        SectorId::CrimsonRift => Color::srgb(1.0, 0.35, 0.62),
        SectorId::DefenseGate => Color::srgb(1.0, 0.85, 0.38),
    };
    if let Ok((mut text, mut color)) = text_q.p5().single_mut() {
        if text.0 != sector_header {
            text.0 = sector_header;
        }
        color.0 = sector_color;
    }

    if let Ok(mut text) = text_q.p0().single_mut() {
        let used_cmd: u32 = fleet_q
            .iter()
            .filter(|(_, fhp)| !is_destroyed(fhp.current))
            .map(|(u, _)| fleet_unit_stats(u.kind).command_cost)
            .sum();
        let max_cmd = loadout.command_capacity();
        text.0 = format!(
            "Hull: {}  |  Weapon: {}{}\nXP: {}  |  {} C  |  Scrap: {}  |  Fleet: {} / {} CMD",
            loadout.active_hull_def().name,
            archetype_label,
            if in_base { "  |  [DOCKED]" } else { "" },
            progression.xp,
            progression.credits,
            progression.scrap,
            used_cmd,
            max_cmd,
        );
    }

    // SHOP [B] pulsing emerald dock indicator
    if let Ok(mut label) = text_q.p4().single_mut() {
        let expected = if in_base {
            "SHOP [B] • DOCKED"
        } else {
            "SHOP [B]"
        };
        if label.0 != expected {
            label.0 = expected.to_string();
        }
    }
    if let Ok((mut style, mut shadow)) = shop_btn_q.single_mut() {
        if in_base {
            let pulse = 0.55 + 0.45 * (elapsed * 4.5).sin();
            style.normal_bg = Color::srgba(0.08, 0.28 + 0.08 * pulse, 0.18 + 0.06 * pulse, 0.96);
            style.normal_border =
                Color::srgba(0.20, 0.90 + 0.10 * pulse, 0.55, 0.70 + 0.30 * pulse);
            *shadow = BoxShadow::new(
                Color::srgba(0.20, 1.0, 0.60, 0.25 + 0.30 * pulse),
                Val::Px(0.0),
                Val::Px(0.0),
                Val::Px(1.0),
                Val::Px(10.0),
            );
        } else {
            *style = UiButtonStyle::emerald();
            style.normal_border = EMERALD_BORDER.with_alpha(0.65);
            *shadow = BoxShadow::default();
        }
    }
}

pub(super) fn update_jump_gate_prompt_system(
    player_q: Query<&Position2D, With<Player>>,
    gates_q: Query<(&Position2D, &JumpGate), Without<Player>>,
    mut pill_q: Query<&mut Node, With<JumpGatePromptPill>>,
    mut text_q: Query<&mut Text, With<JumpGatePromptText>>,
) {
    let Ok(mut pill_node) = pill_q.single_mut() else {
        return;
    };

    let nearby_label = player_q.single().ok().and_then(|p_pos| {
        gates_q
            .iter()
            .find(|(g_pos, gate)| p_pos.0.distance(g_pos.0) <= gate.radius)
            .map(|(_, gate)| format!("[J] {}", gate.label))
    });

    if let Some(label) = nearby_label {
        pill_node.display = Display::Flex;
        if let Ok(mut text) = text_q.single_mut()
            && text.0 != label
        {
            text.0 = label;
        }
    } else {
        pill_node.display = Display::None;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_hud_action_bar_system(
    mut commands: Commands,
    sim_time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    input: Res<PlayerInput>,
    loadout: Res<PlayerLoadout>,
    ammo: Res<AmmoStock>,
    mut anim: ResMut<HudAnimationState>,
    player_q: Query<(&DashState, &AbilityCooldowns), With<Player>>,
    mut cd_text_q: ParamSet<(
        Query<&mut Text, With<DashCooldownText>>,
        Query<&mut Text, With<RocketCooldownText>>,
        Query<&mut Text, With<EmpCooldownText>>,
        Query<(&AmmoSlotLabel, &mut Text)>,
    )>,
    mut cd_bar_q: ParamSet<(
        Query<&mut Node, With<DashCooldownBar>>,
        Query<&mut Node, With<RocketCooldownBar>>,
        Query<&mut Node, With<EmpCooldownBar>>,
    )>,
    dash_tile_q: Query<Entity, With<DashCooldownTile>>,
    rocket_tile_q: Query<Entity, With<RocketCooldownTile>>,
    emp_tile_q: Query<Entity, With<EmpCooldownTile>>,
    mut ammo_btn_q: Query<(
        Entity,
        &AmmoSlotButton,
        &mut UiButtonStyle,
        &mut UiTransform,
        &mut BoxShadow,
    )>,
) {
    if let Ok((dash, abilities)) = player_q.single() {
        // Dash cooldown sweep + ready flash
        let effective_dash_cd = config.dash_cooldown_secs * loadout.dash_cooldown_mult();
        let dash_cd = (effective_dash_cd
            - (sim_time.elapsed_secs_f64() - dash.last_dash_time) as f32)
            .max(0.0);
        let dash_cooling = dash_cd > 0.05;
        if anim.dash_was_cooling
            && !dash_cooling
            && let Ok(tile) = dash_tile_q.single()
        {
            commands
                .entity(tile)
                .try_insert(UiClickFlash::new(FLASH_CYAN));
        }
        anim.dash_was_cooling = dash_cooling;
        if let Ok(mut bar) = cd_bar_q.p0().single_mut() {
            let ratio = if effective_dash_cd > 0.0 {
                (dash_cd / effective_dash_cd).clamp(0.0, 1.0)
            } else {
                0.0
            };
            bar.width = Val::Percent(ratio * 100.0);
        }
        if let Ok(mut text) = cd_text_q.p0().single_mut() {
            text.0 = if !dash_cooling {
                "DASH [Shift]\nREADY".to_string()
            } else {
                format!("DASH [Shift]\n{dash_cd:.1}s")
            };
        }

        // Rocket cooldown sweep + ready flash
        let rocket_cooling = abilities.rocket_remaining > 0.05;
        if anim.rocket_was_cooling
            && !rocket_cooling
            && let Ok(tile) = rocket_tile_q.single()
        {
            commands
                .entity(tile)
                .try_insert(UiClickFlash::new(FLASH_AMBER));
        }
        anim.rocket_was_cooling = rocket_cooling;
        if let Ok(mut bar) = cd_bar_q.p1().single_mut() {
            let effective_rocket_cd = config.rocket_cooldown_secs * loadout.rocket_cooldown_mult();
            let ratio = if effective_rocket_cd > 0.0 {
                (abilities.rocket_remaining / effective_rocket_cd).clamp(0.0, 1.0)
            } else {
                0.0
            };
            bar.width = Val::Percent(ratio * 100.0);
        }
        if let Ok(mut text) = cd_text_q.p1().single_mut() {
            text.0 = if !rocket_cooling {
                format!("ROCKET [Space]\n{} READY", ammo.rockets)
            } else {
                format!(
                    "ROCKET [Space]\n{} ({:.1}s)",
                    ammo.rockets, abilities.rocket_remaining
                )
            };
        }

        // EMP cooldown sweep + ready flash
        let emp_cooling = abilities.emp_remaining > 0.05;
        if anim.emp_was_cooling
            && !emp_cooling
            && let Ok(tile) = emp_tile_q.single()
        {
            commands
                .entity(tile)
                .try_insert(UiClickFlash::new(FLASH_CYAN));
        }
        anim.emp_was_cooling = emp_cooling;
        if let Ok(mut bar) = cd_bar_q.p2().single_mut() {
            let ratio = if config.emp_cooldown_secs > 0.0 {
                (abilities.emp_remaining / config.emp_cooldown_secs).clamp(0.0, 1.0)
            } else {
                0.0
            };
            bar.width = Val::Percent(ratio * 100.0);
        }
        if let Ok(mut text) = cd_text_q.p2().single_mut() {
            text.0 = if !emp_cooling {
                "EMP [E]\nREADY".to_string()
            } else {
                format!("EMP [E]\n{:.1}s", abilities.emp_remaining)
            };
        }
    }

    // Ammo 1–5 glowing selected border, slight upward lift, and switch flash
    let ammo_switched = input.selected_ammo != anim.last_selected_ammo;
    anim.last_selected_ammo = input.selected_ammo;

    for (entity, slot, mut style, mut transform, mut shadow) in &mut ammo_btn_q {
        let selected = slot.0 == input.selected_ammo;
        let accent = hex_to_ui_color(laser_ammo_stats(slot.0).color);
        *style = UiButtonStyle::ammo_slot(accent, selected);
        transform.translation = if selected {
            Val2::px(0.0, -3.0)
        } else {
            Val2::ZERO
        };
        *shadow = if selected {
            active_glow_shadow(accent)
        } else {
            BoxShadow::default()
        };
        if ammo_switched && selected {
            commands
                .entity(entity)
                .try_insert(UiClickFlash::new(accent));
        }
    }

    for (slot, mut text) in &mut cd_text_q.p3() {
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

/// Syncs the top-center clickable Control Mode pill whenever `ControlMode` changes.
#[allow(clippy::type_complexity)]
pub(super) fn update_control_mode_pill_system(
    control_mode: Res<ControlMode>,
    mut btn_q: Query<
        (&mut UiButtonStyle, &mut BackgroundColor, &mut BorderColor),
        With<ControlModePillButton>,
    >,
    mut text_q: Query<(&mut Text, &mut TextColor), With<ControlModePillText>>,
) {
    if !control_mode.is_changed() {
        return;
    }

    let (label, text_color, style, border_color) = match *control_mode {
        ControlMode::Pilot => (
            "[PILOT • TAB]",
            Color::srgb(0.45, 0.96, 1.0),
            UiButtonStyle::primary(),
            CYAN_BORDER,
        ),
        ControlMode::TacticalCommand => (
            "[TACTICAL COMMAND • TAB]",
            Color::srgb(1.0, 0.88, 0.35),
            UiButtonStyle::amber(),
            Color::srgba(1.0, 0.78, 0.22, 0.95),
        ),
    };

    if let Ok((mut btn_style, mut bg, mut border)) = btn_q.single_mut() {
        *btn_style = style;
        bg.0 = style.normal_bg;
        *border = BorderColor::all(border_color);
    }

    if let Ok((mut text, mut color)) = text_q.single_mut() {
        text.0 = label.to_string();
        color.0 = text_color;
    }
}

/// Keeps the bottom-left Fleet Stance strip active highlight and `SELECTED: N` badge in sync.
pub(super) fn update_fleet_stance_bar_system(
    fleet_state: Res<FleetCommandState>,
    fleet_selection: Res<FleetSelection>,
    fleet_q: Query<&Health, With<FleetUnit>>,
    mut badge_q: Query<&mut Text, With<FleetSelectedBadgeText>>,
    mut btn_q: Query<(&FleetStanceButton, &mut UiButtonStyle, &mut BoxShadow)>,
) {
    let total_units = fleet_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();
    let selected = fleet_selection.selected_unit_ids.len();

    if let Ok(mut text) = badge_q.single_mut() {
        let next = if fleet_selection.attack_move_armed {
            format!("FLEET: {total_units}  |  SELECTED: {selected}  |  [A-MOVE]")
        } else {
            format!("FLEET: {total_units}  |  SELECTED: {selected}")
        };
        if text.0 != next {
            text.0 = next;
        }
    }

    for (btn, mut style, mut shadow) in &mut btn_q {
        let is_active = btn.0 == fleet_state.default_stance;
        if is_active {
            let active_style = match btn.0 {
                FleetStance::Escort => UiButtonStyle::active(),
                FleetStance::Engage => UiButtonStyle::amber(),
                FleetStance::Hold => UiButtonStyle::emerald(),
            };
            let glow = match btn.0 {
                FleetStance::Escort => CYAN_BORDER,
                FleetStance::Engage => Color::srgba(1.0, 0.72, 0.20, 0.85),
                FleetStance::Hold => EMERALD_BORDER,
            };
            *style = active_style;
            *shadow = active_glow_shadow(glow);
        } else {
            *style = UiButtonStyle::subtle();
            *shadow = BoxShadow::default();
        }
    }
}

/// Shows/hides the Galaxy Gate Defense Wave Banner & Turret Build Bar and keeps their live text/highlights updated.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_defense_hud_system(
    active_sector: Res<ActiveSector>,
    defense_state: Res<DefenseWaveState>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    core_q: Query<&Health, With<WarpCore>>,
    aliens_q: Query<&Health, (With<Alien>, Without<WarpCore>)>,
    mut banner_q: Query<
        &mut Node,
        (
            With<DefenseWaveBanner>,
            Without<DefenseBuildBar>,
            Without<StartWaveEarlyButton>,
        ),
    >,
    mut banner_text_q: Query<&mut Text, With<DefenseWaveBannerText>>,
    mut build_bar_q: Query<
        &mut Node,
        (
            With<DefenseBuildBar>,
            Without<DefenseWaveBanner>,
            Without<StartWaveEarlyButton>,
        ),
    >,
    mut start_btn_q: Query<
        &mut Node,
        (
            With<StartWaveEarlyButton>,
            Without<DefenseWaveBanner>,
            Without<DefenseBuildBar>,
        ),
    >,
    mut turret_btns_q: Query<(&DefenseTurretButton, &mut UiButtonStyle, &mut BoxShadow)>,
) {
    let in_defense = active_sector.current == SectorId::DefenseGate;
    let display = if in_defense {
        Display::Flex
    } else {
        Display::None
    };

    if let Ok(mut node) = banner_q.single_mut() {
        node.display = display;
    }
    if let Ok(mut node) = build_bar_q.single_mut() {
        node.display = display;
    }

    if !in_defense {
        return;
    }

    let core_pct = core_q.single().ok().map_or(0.0, |hp| {
        if hp.max > 0.0 {
            ((hp.current / hp.max) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        }
    });

    if let Ok(mut text) = banner_text_q.single_mut() {
        let next = match defense_state.phase {
            DefensePhase::Prep { remaining_secs } => format!(
                "PREP PHASE: {:.0}s — PLACE TURRETS  •  NEXT: WAVE {}  •  CORE: {:.0}%",
                remaining_secs.ceil(),
                defense_state.wave_number.max(1),
                core_pct
            ),
            DefensePhase::Combat => {
                let live_aliens = aliens_q
                    .iter()
                    .filter(|hp| !is_destroyed(hp.current))
                    .count();
                let remaining = live_aliens + defense_state.enemies_remaining_to_spawn.len();
                format!(
                    "WAVE {}  •  HOSTILES: {}  •  CORE: {:.0}%  •  BEST: W{}",
                    defense_state.wave_number,
                    remaining,
                    core_pct,
                    defense_state.highest_wave_cleared
                )
            }
            DefensePhase::Inactive | DefensePhase::Defeated => {
                format!("GALAXY DEFENSE GATE  •  CORE: {:.0}%", core_pct)
            }
        };
        if text.0 != next {
            text.0 = next;
        }
    }

    if let Ok(mut start_node) = start_btn_q.single_mut() {
        start_node.display = if matches!(defense_state.phase, DefensePhase::Prep { .. }) {
            Display::Flex
        } else {
            Display::None
        };
    }

    for (btn, mut style, mut shadow) in &mut turret_btns_q {
        let stats = turret_stats(btn.0);
        let affordable =
            progression.credits >= stats.credit_cost && progression.scrap >= stats.scrap_cost;
        let armed = fleet_selection.pending_turret == Some(btn.0);
        if armed {
            *style = UiButtonStyle::emerald();
            *shadow = active_glow_shadow(EMERALD_BORDER);
        } else if affordable {
            *style = UiButtonStyle::primary();
            *shadow = BoxShadow::default();
        } else {
            *style = UiButtonStyle::disabled();
            *shadow = BoxShadow::default();
        }
    }
}
