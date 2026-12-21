//! HUD build bars (Defense Gate turrets, Open-Sector Outpost structures) and tactical
//! structure inspector card spawners (Mining Hub & Outpost Factory).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::defense::{ALL_TURRET_KINDS, TurretKind, turret_stats};
use domain::economy::format_credits_short;
use domain::fleet::SUPPLY_CAP_PER_MINING_HUB;
use domain::guide::{tooltip_for_factory, tooltip_for_turret};
use domain::industry::{
    ALL_FORGE_RECIPES, ALL_SHIPYARD_RECIPES, FactoryKind, MINING_HUB_TETHER_RADIUS, StructureKind,
    structure_stats,
};
use domain::settings::DisplaySettings;

use super::super::theme::{EMERALD_BORDER, PANEL_BG, UiButtonStyle, panel_shadow};
use super::super::tooltips::UiTooltip;
use super::super::widgets::{spawn_label, spawn_styled_button_with};
use super::super::{BlocksWorldInput, UiAction, UiScrollable};
use super::*;

pub(super) fn spawn_build_bars(commands: &mut Commands) {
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
                    BlocksWorldInput,
                    Hovered::default(),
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
                        let label = format!(
                            "{} ({}C/{}S)",
                            stats.short_label,
                            format_credits_short(stats.credit_cost),
                            stats.scrap_cost
                        );
                        spawn_marked_hud_btn(
                            bar,
                            (
                                DefenseTurretButton(kind),
                                UiTooltip::new(stats.display_name, tooltip_for_turret(kind)),
                            ),
                            HudButtonSpec {
                                action: UiAction::ArmTurretPlacement(kind),
                                style: UiButtonStyle::primary(),
                                label: &label,
                                font_size: 11.0,
                                padding: UiRect::axes(Val::Px(9.0), Val::Px(5.0)),
                                text_color: Color::srgb(0.92, 0.97, 1.0),
                                display: Display::Flex,
                            },
                        );
                    }
                    spawn_marked_hud_btn(
                        bar,
                        (
                            StartWaveEarlyButton,
                            UiTooltip::new(
                                "Start Wave Early",
                                "Skips remaining prep countdown and launches the next Defense Gate wave immediately.",
                            ),
                        ),
                        HudButtonSpec {
                            action: UiAction::StartDefenseWaveEarly,
                            style: UiButtonStyle::amber(),
                            label: "START WAVE NOW",
                            font_size: 11.0,
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                            text_color: Color::srgb(1.0, 0.92, 0.55),
                            display: Display::Flex,
                        },
                    );
                });
        });

    commands
        .spawn((
            OutpostBuildToggleWrap,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(74.0),
                left: Val::Px(12.0),
                display: Display::None,
                ..default()
            },
        ))
        .with_children(|wrap| {
            spawn_styled_button_with(
                wrap,
                "[OUTPOST BUILD]",
                UiButtonStyle::amber(),
                11.0,
                UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                Some(Color::srgb(1.0, 0.88, 0.42)),
                UiAction::ToggleOutpostBar,
            );
        });

    commands
        .spawn((
            OutpostBuildBar,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(74.0),
                left: Val::Px(148.0),
                right: Val::Px(148.0),
                justify_content: JustifyContent::Center,
                display: Display::None,
                ..default()
            },
        ))
        .with_children(|center| {
            center
                .spawn((
                    BlocksWorldInput,
                    Hovered::default(),
                    Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(6.0),
                        row_gap: Val::Px(4.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor::all(Color::srgba(1.0, 0.78, 0.25, 0.85)),
                    panel_shadow(),
                ))
                .with_children(|bar| {
                    let all_structures = [
                        StructureKind::MiningHub,
                        StructureKind::Factory(FactoryKind::ScrapSmelter),
                        StructureKind::Factory(FactoryKind::MunitionsForge),
                        StructureKind::Factory(FactoryKind::FleetShipyard),
                        StructureKind::Turret(TurretKind::FlakBattery),
                        StructureKind::Turret(TurretKind::RailgunPylon),
                        StructureKind::Turret(TurretKind::CryoBeacon),
                        StructureKind::Turret(TurretKind::ShieldDome),
                    ];
                    for kind in all_structures {
                        let stats = structure_stats(kind);
                        let style = match kind {
                            StructureKind::MiningHub => UiButtonStyle::amber(),
                            StructureKind::Factory(_) => UiButtonStyle::emerald(),
                            StructureKind::Turret(_) => UiButtonStyle::primary(),
                        };
                        let label = if stats.ore_cost > 0 {
                            format!(
                                "{} ({}C/{}S/{}O)",
                                stats.short_label,
                                format_credits_short(stats.credit_cost),
                                stats.scrap_cost,
                                stats.ore_cost
                            )
                        } else {
                            format!(
                                "{} ({}C/{}S)",
                                stats.short_label,
                                format_credits_short(stats.credit_cost),
                                stats.scrap_cost
                            )
                        };
                        let tip_body = match kind {
                            StructureKind::MiningHub => format!(
                                "Deploys Mining Bots within {:.0}px to harvest asteroids and raises Global Supply Cap by +{}.",
                                MINING_HUB_TETHER_RADIUS, SUPPLY_CAP_PER_MINING_HUB
                            ),
                            StructureKind::Factory(f) => tooltip_for_factory(f),
                            StructureKind::Turret(t) => tooltip_for_turret(t),
                        };
                        spawn_marked_hud_btn(
                            bar,
                            (
                                OutpostStructureButton(kind),
                                UiTooltip::new(stats.display_name, tip_body),
                            ),
                            HudButtonSpec {
                                action: UiAction::ArmOutpostPlacement(kind),
                                style,
                                label: &label,
                                font_size: 10.5,
                                padding: UiRect::axes(Val::Px(7.0), Val::Px(5.0)),
                                text_color: Color::srgb(0.95, 0.96, 1.0),
                                display: Display::Flex,
                            },
                        );
                    }
                });
        });
}

pub(super) fn spawn_hub_inspector_card(commands: &mut Commands, settings: &DisplaySettings) {
    commands
        .spawn((
            HubInspectorCard,
            BlocksWorldInput,
            UiScrollable,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(settings.hud.minimap_size.inspector_bottom_offset()),
                width: Val::Px(264.0),
                max_height: Val::Vh(46.0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(Val::Px(10.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(Color::srgba(1.0, 0.78, 0.25, 0.90)),
            panel_shadow(),
        ))
        .with_children(|card| {
            card.spawn((
                HubInspectorTitleText,
                Text::new("MINING HUB (TIER 1 / 3)"),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.88, 0.35)),
            ));
            card.spawn((
                HubInspectorStatsText,
                Text::new("Bots: 2 / 2  •  HP: 14000 / 14000"),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.84, 0.94, 1.0)),
            ));
            card.spawn((
                HubInspectorGarrisonText,
                Text::new("Garrison: 0 ships (0V / 0A / 0F)"),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));

            spawn_marked_hud_btn(
                card,
                HubInspectorAssignButton,
                HudButtonSpec {
                    action: UiAction::AssignSelectedToHub,
                    style: UiButtonStyle::primary(),
                    label: "ASSIGN SELECTED HERE",
                    font_size: 10.5,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    text_color: Color::srgb(0.45, 0.96, 1.0),
                    display: Display::None,
                },
            );
            spawn_marked_hud_btn(
                card,
                HubInspectorRecallButton,
                HudButtonSpec {
                    action: UiAction::RecallHubGarrisonToWing,
                    style: UiButtonStyle::subtle(),
                    label: "RECALL TO WING",
                    font_size: 10.5,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    text_color: Color::srgb(0.84, 0.96, 1.0),
                    display: Display::Flex,
                },
            );

            spawn_label(card, "RESERVES", 10.0, Color::srgb(0.45, 0.96, 1.0));
            card.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(4.0),
                row_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|row| {
                for (label, action) in [
                    (
                        "DEPLOY +5V",
                        UiAction::DeployReserveToSelectedHub {
                            vanguards: 5,
                            aegis_drones: 0,
                            frigates: 0,
                            deploy_all: false,
                        },
                    ),
                    (
                        "DEPLOY +2A",
                        UiAction::DeployReserveToSelectedHub {
                            vanguards: 0,
                            aegis_drones: 2,
                            frigates: 0,
                            deploy_all: false,
                        },
                    ),
                    (
                        "DEPLOY +2F",
                        UiAction::DeployReserveToSelectedHub {
                            vanguards: 0,
                            aegis_drones: 0,
                            frigates: 2,
                            deploy_all: false,
                        },
                    ),
                    (
                        "DEPLOY ALL",
                        UiAction::DeployReserveToSelectedHub {
                            vanguards: 0,
                            aegis_drones: 0,
                            frigates: 0,
                            deploy_all: true,
                        },
                    ),
                    (
                        "RECALL GARRISON TO RESERVE",
                        UiAction::RecallSelectedHubToReserve,
                    ),
                ] {
                    spawn_styled_button_with(
                        row,
                        label,
                        UiButtonStyle::subtle(),
                        9.5,
                        UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                        Some(Color::srgb(0.88, 0.96, 1.0)),
                        action,
                    );
                }
            });

            spawn_marked_text_btn(
                card,
                HubInspectorRepairButton,
                HubInspectorRepairText,
                HudButtonSpec {
                    action: UiAction::RepairSelectedHub,
                    style: UiButtonStyle::emerald(),
                    label: "REPAIR",
                    font_size: 10.5,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    text_color: Color::srgb(0.45, 1.0, 0.72),
                    display: Display::None,
                },
            );
            spawn_marked_text_btn(
                card,
                HubInspectorUpgradeButton,
                HubInspectorUpgradeText,
                HudButtonSpec {
                    action: UiAction::UpgradeSelectedHub,
                    style: UiButtonStyle::amber(),
                    label: "UPGRADE TO TIER 2",
                    font_size: 10.5,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    text_color: Color::srgb(1.0, 0.94, 0.65),
                    display: Display::Flex,
                },
            );
            spawn_styled_button_with(
                card,
                "SELL HUB (+70%)",
                UiButtonStyle::subtle(),
                10.5,
                UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                Some(Color::srgb(1.0, 0.55, 0.55)),
                UiAction::SellSelectedHub,
            );
        });
}

pub(super) fn spawn_factory_inspector_card(commands: &mut Commands, settings: &DisplaySettings) {
    commands
        .spawn((
            FactoryInspectorCard,
            BlocksWorldInput,
            UiScrollable,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(settings.hud.minimap_size.inspector_bottom_offset()),
                width: Val::Px(286.0),
                max_height: Val::Vh(46.0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(Val::Px(10.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(EMERALD_BORDER),
            panel_shadow(),
        ))
        .with_children(|card| {
            card.spawn((
                FactoryInspectorTitleText,
                Text::new("OUTPOST FACTORY"),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));
            card.spawn((
                FactoryInspectorStatsText,
                Text::new("Progress: 0%"),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.84, 0.94, 1.0)),
            ));

            card.spawn((
                FactoryInspectorStatusPill,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.28, 0.18, 0.03, 0.92)),
                BorderColor::all(Color::srgba(1.0, 0.78, 0.22, 0.95)),
            ))
            .with_children(|pill| {
                pill.spawn((
                    FactoryInspectorStatusPillText,
                    Pickable::IGNORE,
                    Text::new("PAUSED"),
                    TextFont {
                        font_size: FontSize::Px(10.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.88, 0.35)),
                ));
            });

            card.spawn((
                FactoryForgeRecipeRow,
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(4.0),
                    row_gap: Val::Px(4.0),
                    display: Display::None,
                    ..default()
                },
            ))
            .with_children(|row| {
                for recipe in ALL_FORGE_RECIPES {
                    spawn_marked_hud_btn(
                        row,
                        FactoryForgeRecipeBtn(recipe),
                        HudButtonSpec {
                            action: UiAction::SetSelectedForgeRecipe(recipe),
                            style: UiButtonStyle::subtle(),
                            label: recipe.short_label(),
                            font_size: 10.0,
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                            text_color: Color::srgb(0.92, 0.96, 1.0),
                            display: Display::Flex,
                        },
                    );
                }
            });

            card.spawn((
                FactoryShipyardRecipeRow,
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(4.0),
                    row_gap: Val::Px(4.0),
                    display: Display::None,
                    ..default()
                },
            ))
            .with_children(|row| {
                for recipe in ALL_SHIPYARD_RECIPES {
                    spawn_marked_hud_btn(
                        row,
                        FactoryShipyardRecipeBtn(recipe),
                        HudButtonSpec {
                            action: UiAction::SetSelectedShipyardRecipe(recipe),
                            style: UiButtonStyle::subtle(),
                            label: recipe.short_label(),
                            font_size: 10.0,
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
                            text_color: Color::srgb(0.92, 0.96, 1.0),
                            display: Display::Flex,
                        },
                    );
                }
            });

            card.spawn((
                FactoryShipyardControlsRow,
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    column_gap: Val::Px(6.0),
                    row_gap: Val::Px(4.0),
                    display: Display::None,
                    ..default()
                },
            ))
            .with_children(|row| {
                spawn_marked_text_btn(
                    row,
                    FactoryPauseButton,
                    FactoryPauseButtonText,
                    HudButtonSpec {
                        action: UiAction::ToggleSelectedFactoryPaused,
                        style: UiButtonStyle::subtle(),
                        label: "[PAUSE]",
                        font_size: 10.0,
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        text_color: Color::srgb(1.0, 0.90, 0.55),
                        display: Display::Flex,
                    },
                );
                spawn_marked_text_btn(
                    row,
                    FactoryOutputModeButton,
                    FactoryOutputModeButtonText,
                    HudButtonSpec {
                        action: UiAction::ToggleSelectedShipyardOutputMode,
                        style: UiButtonStyle::primary(),
                        label: "[OUTPUT: RESERVE]",
                        font_size: 10.0,
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        text_color: Color::srgb(0.45, 0.96, 1.0),
                        display: Display::Flex,
                    },
                );
            });

            spawn_marked_text_btn(
                card,
                FactoryInspectorRepairButton,
                FactoryInspectorRepairText,
                HudButtonSpec {
                    action: UiAction::RepairSelectedFactory,
                    style: UiButtonStyle::emerald(),
                    label: "REPAIR",
                    font_size: 10.5,
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    text_color: Color::srgb(0.45, 1.0, 0.72),
                    display: Display::None,
                },
            );
            spawn_styled_button_with(
                card,
                "SELL FACTORY (+70%)",
                UiButtonStyle::subtle(),
                10.5,
                UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                Some(Color::srgb(1.0, 0.55, 0.55)),
                UiAction::SellSelectedFactory,
            );
        });
}

pub(super) struct HudButtonSpec<'a> {
    pub action: UiAction,
    pub style: UiButtonStyle,
    pub label: &'a str,
    pub font_size: f32,
    pub padding: UiRect,
    pub text_color: Color,
    pub display: Display,
}

pub(super) fn spawn_marked_hud_btn(
    parent: &mut ChildSpawnerCommands,
    marker: impl Bundle,
    spec: HudButtonSpec<'_>,
) {
    spawn_marked_text_btn(parent, marker, (), spec);
}

pub(super) fn spawn_marked_text_btn(
    parent: &mut ChildSpawnerCommands,
    btn_marker: impl Bundle,
    text_marker: impl Bundle,
    spec: HudButtonSpec<'_>,
) {
    let HudButtonSpec {
        action,
        style,
        label,
        font_size,
        padding,
        text_color,
        display,
    } = spec;
    parent
        .spawn((
            btn_marker,
            UiButton,
            Hovered::default(),
            action,
            style,
            UiTransform::IDENTITY,
            Node {
                padding,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                display,
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                text_marker,
                Pickable::IGNORE,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(font_size),
                    ..default()
                },
                TextColor(text_color),
            ));
        });
}
