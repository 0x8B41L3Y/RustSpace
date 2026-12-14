//! Main HUD startup layout builders: telemetry panel, top banners, fleet stance strip,
//! and bottom action bar. Build bars and tactical structure inspector cards live in `spawn_panels.rs`.

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::laser_ammo_stats;
use domain::models::LaserAmmoType;
use domain::settings::DisplaySettings;
use sim::WorldConfig;

use crate::settings::AppSettings;

use super::super::theme::{
    CARD_BG, CYAN_BORDER, DIM_BORDER, PANEL_BG, UiButtonStyle, UiTileBaseColors, panel_shadow,
};
use super::super::widgets::{spawn_label, spawn_styled_button_with};
use super::super::{UiAction, dev_bar, hex_to_ui_color, minimap};
use super::bars::spawn_fleet_stance_strip;
use super::spawn_panels::{
    spawn_build_bars, spawn_factory_inspector_card, spawn_hub_inspector_card,
};
use super::*;

pub(in super::super) fn spawn_main_hud(
    mut commands: Commands,
    config: Res<WorldConfig>,
    settings: Res<AppSettings>,
) {
    spawn_telemetry_panel(&mut commands, &settings.0);
    spawn_top_banners(&mut commands, &settings.0);
    spawn_boss_hud_bar(&mut commands);
    spawn_build_bars(&mut commands);
    dev_bar::spawn_dev_bar(&mut commands);
    spawn_fleet_stance_strip(&mut commands, &settings.0);
    spawn_bottom_action_bar(&mut commands);
    minimap::spawn_minimap(&mut commands, &config, &settings.0);
    spawn_hub_inspector_card(&mut commands, &settings.0);
    spawn_factory_inspector_card(&mut commands, &settings.0);
}

fn spawn_telemetry_panel(commands: &mut Commands, settings: &DisplaySettings) {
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
                panel
                    .spawn((
                        HudShipBarsGroup,
                        Node {
                            width: Val::Percent(100.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(6.0),
                            display: if settings.hud.show_ship_bars {
                                Display::Flex
                            } else {
                                Display::None
                            },
                            ..default()
                        },
                    ))
                    .with_children(|bars| {
                        spawn_telemetry_bar(
                            bars,
                            "HULL",
                            HudHpBarFill,
                            HudHpBarText,
                            Color::srgb(0.22, 0.90, 0.45),
                        );
                        spawn_telemetry_bar(
                            bars,
                            "SHLD",
                            HudShieldBarFill,
                            HudShieldBarText,
                            Color::srgb(0.20, 0.85, 1.0),
                        );
                    });
                spawn_telemetry_bar(
                    panel,
                    "GRID",
                    HudReactorBarFill,
                    HudReactorBarText,
                    Color::srgb(0.55, 0.45, 1.0),
                );
                // Active Weapon Emitter (clickable to cycle) + Active Shield Modulator row
                panel
                    .spawn(Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(6.0),
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|row| {
                        let emitter_style = UiButtonStyle::primary();
                        row.spawn((
                            UiButton,
                            Hovered::default(),
                            UiAction::CycleWeaponEmitter,
                            emitter_style,
                            UiTransform::IDENTITY,
                            Node {
                                flex_grow: 1.0,
                                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(emitter_style.normal_bg),
                            BorderColor::all(emitter_style.normal_border),
                        ))
                        .with_children(|btn| {
                            btn.spawn((
                                HudEmitterText,
                                Pickable::IGNORE,
                                Text::new("EMIT: PULSE [Q]"),
                                TextFont {
                                    font_size: FontSize::Px(10.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.45, 0.96, 1.0)),
                            ));
                        });

                        row.spawn((
                            Pickable::IGNORE,
                            Node {
                                flex_grow: 1.0,
                                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(CARD_BG),
                            BorderColor::all(DIM_BORDER),
                        ))
                        .with_children(|pill| {
                            pill.spawn((
                                HudModulatorText,
                                Pickable::IGNORE,
                                Text::new("MOD: DEFLECTOR"),
                                TextFont {
                                    font_size: FontSize::Px(10.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.65, 0.88, 1.0)),
                            ));
                        });
                    });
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

            col.spawn((
                HudSweepBadge,
                Pickable::IGNORE,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.2)),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    align_self: AlignSelf::FlexStart,
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.16, 0.24, 0.92)),
                BorderColor::all(CYAN_BORDER),
                panel_shadow(),
            ))
            .with_children(|pill| {
                pill.spawn((
                    HudSweepBadgeText,
                    Pickable::IGNORE,
                    Text::new("SWEEP: 0/0 • AUTO-REINFORCE ON"),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));
            });

            col.spawn((
                ControlsToggleButton,
                Pickable::IGNORE,
                Node {
                    display: if settings.hud.show_controls_button {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..default()
                },
            ))
            .with_children(|wrap| {
                spawn_styled_button_with(
                    wrap,
                    "[? CONTROLS]",
                    UiButtonStyle::primary(),
                    12.0,
                    UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    Some(Color::srgb(0.4, 0.95, 1.0)),
                    UiAction::ToggleControls,
                );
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
                spawn_label(
                    p,
                    "WASD / Arrows: Move (Pilot) / Pan Camera (Tactical)\nTab: Toggle Pilot / Tactical Command View\nC / Home: Center Camera on Flagship (Tactical)\nLMB: Primary Fire (Pilot) | LMB Drag: Select Fleet (Tactical)\nRMB: Rockets (Pilot) | Move / Focus / Garrison Hub (Tactical)\nQ (Pilot): Cycle Weapon Emitter | R (Pilot): Toggle Auto-Rocket CPU\nQ (Tactical): Assign Selected to Sector Sweep | A+LMB: Attack-Move | S/H: Hold | G: Escort\nCtrl+1-4: Bind Control Groups | 1-4: Recall (2x: Center)\nZ / X / V: Fleet Stances (Escort / Engage / Hold)\nSpace / F: Rockets | Shift: Dash | E: EMP | J: Jump Gate\n1-5: Switch Elemental Ammo (Pilot) | Scroll: Live Zoom\nM / F2: Empire Command Dashboard | I: Hangar | B: Shop | O / F10: Settings | `: Dev",
                    11.5,
                    Color::srgb(0.78, 0.88, 0.95),
                );
            });
        });
}

fn spawn_top_banners(commands: &mut Commands, settings: &DisplaySettings) {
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
                        display: if settings.hud.show_mode_pill {
                            Display::Flex
                        } else {
                            Display::None
                        },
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

    commands
        .spawn((
            RaidAlertBanner,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(52.0),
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
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.28, 0.04, 0.06, 0.94)),
                BorderColor::all(Color::srgb(1.0, 0.35, 0.25)),
                panel_shadow(),
            ))
            .with_children(|pill| {
                pill.spawn((
                    Pickable::IGNORE,
                    Text::new("⚠ ALIEN RAID INCOMING ON OUTPOST — DEFEND YOUR BASE! ⚠"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.85, 0.35)),
                ));
            });
        });
}

fn spawn_bottom_action_bar(commands: &mut Commands) {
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
                    for (ammo, title) in [
                        (LaserAmmoType::Plasma, "1 PLASMA"),
                        (LaserAmmoType::Cryo, "2 CRYO"),
                        (LaserAmmoType::Acid, "3 ACID"),
                        (LaserAmmoType::Arc, "4 ARC"),
                        (LaserAmmoType::Sab, "5 SAB"),
                    ] {
                        let accent = hex_to_ui_color(laser_ammo_stats(ammo).color);
                        let style = UiButtonStyle::ammo_slot(accent, ammo == LaserAmmoType::Plasma);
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
                                Pickable::IGNORE,
                                Text::new(format!("{title}\n0")),
                                TextFont {
                                    font_size: FontSize::Px(11.0),
                                    ..default()
                                },
                                TextColor(Color::WHITE),
                            ));
                        });
                    }

                    spawn_cooldown_tile(
                        bar,
                        DashCooldownTile,
                        DashCooldownText,
                        DashCooldownBar,
                        "DASH [Shift]",
                        Color::srgba(0.25, 0.85, 1.0, 0.85),
                    );
                    spawn_rocket_cooldown_tile(bar);
                    spawn_cooldown_tile(
                        bar,
                        EmpCooldownTile,
                        EmpCooldownText,
                        EmpCooldownBar,
                        "EMP [E]",
                        Color::srgba(0.45, 0.90, 1.0, 0.85),
                    );

                    spawn_hud_nav_button(
                        bar,
                        "HANGAR [I]",
                        UiButtonStyle::primary(),
                        Color::srgb(0.45, 0.95, 1.0),
                        UiAction::OpenHangar,
                        (),
                        (),
                    );

                    spawn_hud_nav_button(
                        bar,
                        "SHOP [B]",
                        UiButtonStyle::emerald(),
                        Color::srgb(0.35, 1.0, 0.65),
                        UiAction::OpenShop,
                        ShopNavButton,
                        ShopNavLabel,
                    );
                });
        });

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
                spawn_label(hdr, label, 10.5, Color::srgb(0.65, 0.80, 0.92));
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

fn spawn_rocket_cooldown_tile(parent: &mut ChildSpawnerCommands) {
    let locked_style = UiButtonStyle {
        normal_bg: CARD_BG,
        hover_bg: CARD_BG,
        pressed_bg: CARD_BG,
        normal_border: DIM_BORDER,
        hover_border: DIM_BORDER,
        disabled: true,
    };
    parent
        .spawn((
            RocketCooldownTile,
            UiButton,
            Hovered::default(),
            UiAction::ToggleAutoRocketCpu,
            locked_style,
            UiTransform::IDENTITY,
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
                RocketCooldownText,
                Pickable::IGNORE,
                Text::new("ROCKET [Space]"),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.84, 0.94, 1.0)),
            ));

            tile.spawn((
                Pickable::IGNORE,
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
                    RocketCooldownBar,
                    Pickable::IGNORE,
                    Node {
                        width: Val::Percent(0.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 0.62, 0.20, 0.85)),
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

fn spawn_hud_nav_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    style: UiButtonStyle,
    text_color: Color,
    action: UiAction,
    button_marker: impl Bundle,
    label_marker: impl Bundle,
) {
    parent
        .spawn((
            UiButton,
            Hovered::default(),
            action,
            button_marker,
            style,
            UiTransform::IDENTITY,
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
            BoxShadow::default(),
        ))
        .with_children(|b| {
            b.spawn((
                label_marker,
                Pickable::IGNORE,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(text_color),
            ));
        });
}
