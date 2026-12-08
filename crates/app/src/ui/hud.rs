//! Main HUD telemetry bars, collapsible controls guide, and animated bottom action bar.

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::combat::is_destroyed;
use domain::config::laser_ammo_stats;
use domain::defense::{ALL_TURRET_KINDS, TurretKind, turret_stats};
use domain::economy::format_credits_short;
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats};
use domain::industry::{
    ALL_FORGE_RECIPES, ALL_SHIPYARD_RECIPES, FactoryKind, ForgeRecipe, MAX_MINING_HUB_TIER,
    MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST, MINING_HUB_TETHER_RADIUS, ShipyardRecipe,
    StructureKind, best_asteroid_grade_near, calculate_structure_repair_cost, factory_stats,
    hub_bot_cap, hub_ore_per_minute, mining_hub_upgrade_cost, sector_asteroid_nodes,
    sector_is_contested_for_raids, sector_supports_outposts, structure_stats,
};
use domain::models::{LaserAmmoType, WeaponArchetype};
use domain::sector::{SectorId, sector_definition};
use sim::{
    AbilityCooldowns, ActiveSector, Alien, AmmoStock, DashState, DefensePhase, DefenseWaveState,
    EmpireOverviewCache, EmpireReserveState, FleetCommandState, FleetStance, FleetUnit, Health,
    JumpGate, MiningBot, MiningHub, OutpostFactory, OutpostRaidStartedMessage, Player, PlayerInput,
    PlayerLoadout, PlayerProgression, Position2D, SectorRaidState, SectorRegistry, Shield,
    WarpCore, WorldConfig, from_bevy_vec2,
};

use crate::input::{ControlMode, FleetSelection};

use super::theme::{
    CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, FLASH_AMBER, FLASH_CYAN, PANEL_BG,
    UiButtonStyle, UiClickFlash, UiTileBaseColors, active_glow_shadow, lerp_color, panel_shadow,
};
use super::{UiAction, UiState, dev_bar, hex_to_ui_color, minimap};

#[derive(Resource)]
pub(super) struct HudAnimationState {
    hp_ratio: f32,
    shield_ratio: f32,
    reactor_ratio: f32,
    last_selected_ammo: LaserAmmoType,
    dash_was_cooling: bool,
    rocket_was_cooling: bool,
    emp_was_cooling: bool,
    raid_banner_timer: f32,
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
            raid_banner_timer: 0.0,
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
pub(super) struct FleetSweepButton;

#[derive(Component)]
pub(super) struct HudSweepBadge;

#[derive(Component)]
pub(super) struct HudSweepBadgeText;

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

#[derive(Component)]
pub(super) struct OutpostBuildToggleWrap;

#[derive(Component)]
pub(super) struct OutpostBuildBar;

#[derive(Component)]
pub(super) struct OutpostStructureButton(StructureKind);

#[derive(Component)]
pub(super) struct HubInspectorCard;

#[derive(Component)]
pub(super) struct HubInspectorTitleText;

#[derive(Component)]
pub(super) struct HubInspectorStatsText;

#[derive(Component)]
pub(super) struct HubInspectorGarrisonText;

#[derive(Component)]
pub(super) struct HubInspectorAssignButton;

#[derive(Component)]
pub(super) struct HubInspectorRecallButton;

#[derive(Component)]
pub(super) struct HubInspectorUpgradeButton;

#[derive(Component)]
pub(super) struct HubInspectorUpgradeText;

#[derive(Component)]
pub(super) struct HubInspectorRepairButton;

#[derive(Component)]
pub(super) struct HubInspectorRepairText;

#[derive(Component)]
pub(super) struct FactoryInspectorCard;

#[derive(Component)]
pub(super) struct FactoryInspectorTitleText;

#[derive(Component)]
pub(super) struct FactoryInspectorStatsText;

#[derive(Component)]
pub(super) struct FactoryInspectorRepairButton;

#[derive(Component)]
pub(super) struct FactoryInspectorRepairText;

#[derive(Component)]
pub(super) struct FactoryForgeRecipeRow;

#[derive(Component)]
pub(super) struct FactoryShipyardRecipeRow;

#[derive(Component)]
pub(super) struct FactoryForgeRecipeBtn(ForgeRecipe);

#[derive(Component)]
pub(super) struct FactoryShipyardRecipeBtn(ShipyardRecipe);

#[derive(Component)]
pub(super) struct FactoryInspectorStatusPill;

#[derive(Component)]
pub(super) struct FactoryInspectorStatusPillText;

#[derive(Component)]
pub(super) struct FactoryShipyardControlsRow;

#[derive(Component)]
pub(super) struct FactoryPauseButton;

#[derive(Component)]
pub(super) struct FactoryPauseButtonText;

#[derive(Component)]
pub(super) struct FactoryOutputModeButton;

#[derive(Component)]
pub(super) struct FactoryOutputModeButtonText;

#[derive(Component)]
pub(super) struct RaidAlertBanner;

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

            // Compact Cyan Sweep Status Badge (visible when active sector has an active SectorSweepOrder)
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
                        "WASD / Arrows: Move (Pilot) / Pan Camera (Tactical)\nTab: Toggle Pilot / Tactical Command View\nC / Home: Center Camera on Flagship (Tactical)\nLMB: Primary Fire (Pilot) | LMB Drag: Select Fleet (Tactical)\nRMB: Rockets (Pilot) | Move / Focus / Garrison Hub (Tactical)\nA+LMB: Attack-Move | S/H: Hold | G: Escort | Q (Tactical): Assign Selected to Sector Sweep\nCtrl+1-4: Bind Control Groups | 1-4: Recall (2x: Center)\nZ / X / V: Fleet Stances (Escort / Engage / Hold)\nSpace / F: Rockets | Shift: Dash | E: EMP | J: Jump Gate\n1-5: Switch Elemental Ammo (Pilot) | Scroll: Live Zoom\nM / F2: Empire Command Dashboard | I: Hangar | B: Shop | O / F10: Settings | `: Dev",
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

    // --- Open-Sector Outpost Build Toggle Pill & Build Bar (FrontierBay / AmberBelt / CrimsonRift) ---
    let outpost_toggle_style = UiButtonStyle::amber();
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
            wrap.spawn((
                UiButton,
                Hovered::default(),
                UiAction::ToggleOutpostBar,
                outpost_toggle_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.2)),
                    border_radius: BorderRadius::all(Val::Px(5.0)),
                    ..default()
                },
                BackgroundColor(outpost_toggle_style.normal_bg),
                BorderColor::all(outpost_toggle_style.normal_border),
                panel_shadow(),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Pickable::IGNORE,
                    Text::new("[OUTPOST BUILD]"),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.88, 0.42)),
                ));
            });
        });

    commands
        .spawn((
            OutpostBuildBar,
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
                        bar.spawn((
                            OutpostStructureButton(kind),
                            UiButton,
                            Hovered::default(),
                            UiAction::ArmOutpostPlacement(kind),
                            style,
                            UiTransform::IDENTITY,
                            Node {
                                padding: UiRect::axes(Val::Px(7.0), Val::Px(5.0)),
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
                                TextColor(Color::srgb(0.95, 0.96, 1.0)),
                            ));
                        });
                    }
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

                    // Tactical View Quick Sweep button ([Q] CLEAR SECTOR)
                    let sweep_style = UiButtonStyle::primary();
                    row.spawn((
                        FleetSweepButton,
                        UiButton,
                        Hovered::default(),
                        UiAction::AssignSelectedToSweep,
                        sweep_style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            display: Display::None,
                            ..default()
                        },
                        BackgroundColor(sweep_style.normal_bg),
                        BorderColor::all(sweep_style.normal_border),
                    ))
                    .with_children(|btn| {
                        btn.spawn((
                            Pickable::IGNORE,
                            Text::new("[Q] CLEAR SECTOR"),
                            TextFont {
                                font_size: FontSize::Px(10.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.45, 0.96, 1.0)),
                        ));
                    });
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

    // --- Bottom-Right (above Minimap): Tactical Mining Hub Inspector Card ---
    commands
        .spawn((
            HubInspectorCard,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(122.0),
                width: Val::Px(264.0),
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

            let assign_style = UiButtonStyle::primary();
            card.spawn((
                HubInspectorAssignButton,
                UiButton,
                Hovered::default(),
                UiAction::AssignSelectedToHub,
                assign_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(assign_style.normal_bg),
                BorderColor::all(assign_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Pickable::IGNORE,
                    Text::new("ASSIGN SELECTED HERE"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));
            });

            let recall_style = UiButtonStyle::subtle();
            card.spawn((
                HubInspectorRecallButton,
                UiButton,
                Hovered::default(),
                UiAction::RecallHubGarrisonToWing,
                recall_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(recall_style.normal_bg),
                BorderColor::all(recall_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Pickable::IGNORE,
                    Text::new("RECALL TO WING"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.84, 0.96, 1.0)),
                ));
            });

            // Compact RESERVES action row (Deploy +5V / +2A / +2F / ALL & Recall Garrison to Reserve)
            card.spawn((
                Text::new("RESERVES"),
                TextFont {
                    font_size: FontSize::Px(10.0),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));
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
                    let style = UiButtonStyle::subtle();
                    row.spawn((
                        UiButton,
                        Hovered::default(),
                        action,
                        style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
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
                                font_size: FontSize::Px(9.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.88, 0.96, 1.0)),
                        ));
                    });
                }
            });

            let repair_style = UiButtonStyle::emerald();
            card.spawn((
                HubInspectorRepairButton,
                UiButton,
                Hovered::default(),
                UiAction::RepairSelectedHub,
                repair_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(repair_style.normal_bg),
                BorderColor::all(repair_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    HubInspectorRepairText,
                    Pickable::IGNORE,
                    Text::new("REPAIR"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 1.0, 0.72)),
                ));
            });

            let upg_style = UiButtonStyle::amber();
            card.spawn((
                HubInspectorUpgradeButton,
                UiButton,
                Hovered::default(),
                UiAction::UpgradeSelectedHub,
                upg_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(upg_style.normal_bg),
                BorderColor::all(upg_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    HubInspectorUpgradeText,
                    Pickable::IGNORE,
                    Text::new("UPGRADE TO TIER 2"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.94, 0.65)),
                ));
            });

            let repair_style = UiButtonStyle::emerald();
            card.spawn((
                FactoryInspectorRepairButton,
                UiButton,
                Hovered::default(),
                UiAction::RepairSelectedFactory,
                repair_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(repair_style.normal_bg),
                BorderColor::all(repair_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    FactoryInspectorRepairText,
                    Pickable::IGNORE,
                    Text::new("REPAIR"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 1.0, 0.72)),
                ));
            });

            let sell_style = UiButtonStyle::subtle();
            card.spawn((
                UiButton,
                Hovered::default(),
                UiAction::SellSelectedHub,
                sell_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(sell_style.normal_bg),
                BorderColor::all(sell_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Pickable::IGNORE,
                    Text::new("SELL HUB (+70%)"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.55, 0.55)),
                ));
            });
        });

    // --- Bottom-Right (above Minimap): Tactical Factory Inspector Card ---
    commands
        .spawn((
            FactoryInspectorCard,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(122.0),
                width: Val::Px(286.0),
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

            // Amber status pill (shown when PAUSED or GLOBAL SUPPLY CAP REACHED)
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

            // Munitions Forge recipe switcher row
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
                    let style = UiButtonStyle::subtle();
                    row.spawn((
                        FactoryForgeRecipeBtn(recipe),
                        UiButton,
                        Hovered::default(),
                        UiAction::SetSelectedForgeRecipe(recipe),
                        style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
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
                            Text::new(recipe.short_label()),
                            TextFont {
                                font_size: FontSize::Px(10.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.92, 0.96, 1.0)),
                        ));
                    });
                }
            });

            // Fleet Shipyard recipe switcher row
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
                    let style = UiButtonStyle::subtle();
                    row.spawn((
                        FactoryShipyardRecipeBtn(recipe),
                        UiButton,
                        Hovered::default(),
                        UiAction::SetSelectedShipyardRecipe(recipe),
                        style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(3.0)),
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
                            Text::new(recipe.short_label()),
                            TextFont {
                                font_size: FontSize::Px(10.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.92, 0.96, 1.0)),
                        ));
                    });
                }
            });

            // Fleet Shipyard Pause & Output Routing controls row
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
                let pause_style = UiButtonStyle::subtle();
                row.spawn((
                    FactoryPauseButton,
                    UiButton,
                    Hovered::default(),
                    UiAction::ToggleSelectedFactoryPaused,
                    pause_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(pause_style.normal_bg),
                    BorderColor::all(pause_style.normal_border),
                ))
                .with_children(|btn| {
                    btn.spawn((
                        FactoryPauseButtonText,
                        Pickable::IGNORE,
                        Text::new("[PAUSE]"),
                        TextFont {
                            font_size: FontSize::Px(10.0),
                            ..default()
                        },
                        TextColor(Color::srgb(1.0, 0.90, 0.55)),
                    ));
                });

                let out_style = UiButtonStyle::primary();
                row.spawn((
                    FactoryOutputModeButton,
                    UiButton,
                    Hovered::default(),
                    UiAction::ToggleSelectedShipyardOutputMode,
                    out_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(out_style.normal_bg),
                    BorderColor::all(out_style.normal_border),
                ))
                .with_children(|btn| {
                    btn.spawn((
                        FactoryOutputModeButtonText,
                        Pickable::IGNORE,
                        Text::new("[OUTPUT: RESERVE]"),
                        TextFont {
                            font_size: FontSize::Px(10.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.45, 0.96, 1.0)),
                    ));
                });
            });

            let repair_style = UiButtonStyle::emerald();
            card.spawn((
                FactoryInspectorRepairButton,
                UiButton,
                Hovered::default(),
                UiAction::RepairSelectedFactory,
                repair_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    display: Display::None,
                    ..default()
                },
                BackgroundColor(repair_style.normal_bg),
                BorderColor::all(repair_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    FactoryInspectorRepairText,
                    Pickable::IGNORE,
                    Text::new("REPAIR"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 1.0, 0.72)),
                ));
            });

            let sell_style = UiButtonStyle::subtle();
            card.spawn((
                UiButton,
                Hovered::default(),
                UiAction::SellSelectedFactory,
                sell_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    justify_content: JustifyContent::Center,
                    ..default()
                },
                BackgroundColor(sell_style.normal_bg),
                BorderColor::all(sell_style.normal_border),
            ))
            .with_children(|btn| {
                btn.spawn((
                    Pickable::IGNORE,
                    Text::new("SELL FACTORY (+70%)"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.55, 0.55)),
                ));
            });
        });

    // --- Top-Center: Pulsing Base Raid Warning Banner ---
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

#[derive(SystemParam)]
pub(super) struct HudTelemetryRes<'w> {
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    input: Res<'w, PlayerInput>,
    progression: Res<'w, PlayerProgression>,
    loadout: Res<'w, PlayerLoadout>,
    sector_registry: Res<'w, SectorRegistry>,
    raid_state: Res<'w, SectorRaidState>,
    empire_cache: Res<'w, EmpireOverviewCache>,
    reserve_state: Res<'w, EmpireReserveState>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_hud_telemetry_bars_system(
    real_time: Res<Time>,
    res: HudTelemetryRes,
    mut anim: ResMut<HudAnimationState>,
    player_q: Query<(&Position2D, &Health, &Shield), With<Player>>,
    fleet_q: Query<(&FleetUnit, &Health), Without<Player>>,
    hubs_q: Query<(&MiningHub, &Position2D, &Health), (Without<Player>, Without<FleetUnit>)>,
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
    let active_sector = &res.active_sector;
    let config = &res.config;
    let input = &res.input;
    let progression = &res.progression;
    let loadout = &res.loadout;
    let sector_registry = &res.sector_registry;
    let raid_state = &res.raid_state;
    let empire_cache = &res.empire_cache;
    let reserve_state = &res.reserve_state;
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
        // Sum universe-wide passive Ore/min across active sector + all off-screen persisted hubs
        let mut total_ore_per_min = 0u32;
        if sector_supports_outposts(active_sector.current) {
            let active_asteroids = sector_asteroid_nodes(active_sector.current);
            for (hub, hpos, hhp) in &hubs_q {
                if !is_destroyed(hhp.current) {
                    let grade = best_asteroid_grade_near(
                        from_bevy_vec2(hpos.0),
                        hub.tether_radius,
                        &active_asteroids,
                    );
                    total_ore_per_min =
                        total_ore_per_min.saturating_add(hub_ore_per_minute(hub.tier, grade));
                }
            }
        }
        for (&sec_id, data) in &sector_registry.sectors {
            if sec_id == active_sector.current || !sector_supports_outposts(sec_id) {
                continue;
            }
            let sec_asteroids = sector_asteroid_nodes(sec_id);
            for st in &data.structures {
                if st.kind == StructureKind::MiningHub && st.hp > 0.0 {
                    let grade = best_asteroid_grade_near(
                        st.position,
                        MINING_HUB_TETHER_RADIUS,
                        &sec_asteroids,
                    );
                    total_ore_per_min =
                        total_ore_per_min.saturating_add(hub_ore_per_minute(st.tier, grade));
                }
            }
        }

        let ore_rate_suffix = if total_ore_per_min > 0 {
            format!(" (+{} ORE/min)", total_ore_per_min)
        } else {
            String::new()
        };

        let has_active_outpost = hubs_q.iter().any(|(_, _, hhp)| !is_destroyed(hhp.current));
        let threat_line =
            if sector_is_contested_for_raids(active_sector.current) && has_active_outpost {
                format!(
                    "\nOUTPOST THREAT: {:.0}%",
                    raid_state
                        .threat_for(active_sector.current)
                        .clamp(0.0, 100.0)
                )
            } else {
                String::new()
            };

        let eco = &empire_cache.economy;
        let total_empire_ships = eco
            .total_fleet_ships
            .saturating_add(reserve_state.pool.total());
        let supply_cap = eco
            .global_supply_cap
            .max(domain::fleet::BASE_EMPIRE_SUPPLY_CAP);
        let res_total = reserve_state.pool.total();
        let supply_suffix = if total_empire_ships > 0 || eco.total_hubs > 0 {
            format!("  |  Supply: {total_empire_ships}/{supply_cap} (Res: {res_total})")
        } else {
            String::new()
        };

        text.0 = format!(
            "Hull: {}  |  Weapon: {}{}\nXP: {}  |  {} C  |  Scrap: {}  |  Ore: {}{}\nFleet: {} / {} CMD{}{}",
            loadout.active_hull_def().name,
            archetype_label,
            if in_base { "  |  [DOCKED]" } else { "" },
            progression.xp,
            progression.credits,
            progression.scrap,
            progression.ore,
            ore_rate_suffix,
            used_cmd,
            max_cmd,
            supply_suffix,
            threat_line,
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

/// Keeps the bottom-left Fleet Stance strip active highlight, `[Q] CLEAR SECTOR` tactical button,
/// top-left HUD Sweep Status Badge, and `SELECTED: N` badge in sync.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_fleet_stance_bar_system(
    active_sector: Res<ActiveSector>,
    control_mode: Res<ControlMode>,
    fleet_state: Res<FleetCommandState>,
    fleet_selection: Res<FleetSelection>,
    sector_registry: Res<SectorRegistry>,
    fleet_q: Query<(&FleetUnit, &Health)>,
    mut text_q: ParamSet<(
        Query<&mut Text, With<FleetSelectedBadgeText>>,
        Query<&mut Text, With<HudSweepBadgeText>>,
    )>,
    mut btn_q: Query<(&FleetStanceButton, &mut UiButtonStyle, &mut BoxShadow)>,
    mut sweep_nodes_q: ParamSet<(
        Query<&mut Node, With<FleetSweepButton>>,
        Query<&mut Node, With<HudSweepBadge>>,
    )>,
) {
    let mut total_units = 0usize;
    let mut live_sweepers = 0u32;
    for (u, hp) in &fleet_q {
        if !is_destroyed(hp.current) {
            total_units += 1;
            if matches!(u.assignment, FleetAssignment::SectorSweep { .. }) {
                live_sweepers += 1;
            }
        }
    }
    let selected = fleet_selection.selected_unit_ids.len();

    if let Ok(mut text) = text_q.p0().single_mut() {
        let next = if fleet_selection.attack_move_armed {
            format!("FLEET: {total_units}  |  SELECTED: {selected}  |  [A-MOVE]")
        } else {
            format!("FLEET: {total_units}  |  SELECTED: {selected}")
        };
        if text.0 != next {
            text.0 = next;
        }
    }

    if let Ok(mut sweep_btn_node) = sweep_nodes_q.p0().single_mut() {
        sweep_btn_node.display = if *control_mode == ControlMode::TacticalCommand {
            Display::Flex
        } else {
            Display::None
        };
    }

    let active_order = sector_registry
        .sectors
        .get(&active_sector.current)
        .map(|d| d.sweep_order)
        .filter(|o| o.enabled);
    if let Ok(mut badge_node) = sweep_nodes_q.p1().single_mut() {
        badge_node.display = if active_order.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Some(order) = active_order
        && let Ok(mut badge_text) = text_q.p1().single_mut()
    {
        let next = format!(
            "SWEEP: {}/{} • AUTO-REINFORCE {}",
            live_sweepers,
            order.target_total(),
            if order.auto_reinforce { "ON" } else { "OFF" }
        );
        if badge_text.0 != next {
            badge_text.0 = next;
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

/// Shows/hides the open-sector `[OUTPOST BUILD]` toggle and Mining Hub / Turret Build Bar.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_outpost_hud_system(
    active_sector: Res<ActiveSector>,
    control_mode: Res<ControlMode>,
    ui_state: Res<UiState>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    mut toggle_q: Query<&mut Node, (With<OutpostBuildToggleWrap>, Without<OutpostBuildBar>)>,
    mut bar_q: Query<&mut Node, (With<OutpostBuildBar>, Without<OutpostBuildToggleWrap>)>,
    mut btns_q: Query<(&OutpostStructureButton, &mut UiButtonStyle, &mut BoxShadow)>,
) {
    let supports_outposts = sector_supports_outposts(active_sector.current);

    if let Ok(mut toggle_node) = toggle_q.single_mut() {
        toggle_node.display = if supports_outposts {
            Display::Flex
        } else {
            Display::None
        };
    }

    let show_bar = supports_outposts
        && (*control_mode == ControlMode::TacticalCommand || ui_state.show_outpost_bar);
    if let Ok(mut bar_node) = bar_q.single_mut() {
        bar_node.display = if show_bar {
            Display::Flex
        } else {
            Display::None
        };
    }

    if !show_bar {
        return;
    }

    for (btn, mut style, mut shadow) in &mut btns_q {
        let stats = structure_stats(btn.0);
        let affordable = progression.credits >= stats.credit_cost
            && progression.scrap >= stats.scrap_cost
            && progression.ore >= stats.ore_cost;
        let armed = fleet_selection.pending_outpost_structure == Some(btn.0);
        if armed {
            *style = UiButtonStyle::emerald();
            *shadow = active_glow_shadow(EMERALD_BORDER);
        } else if affordable {
            *style = match btn.0 {
                StructureKind::MiningHub => UiButtonStyle::amber(),
                StructureKind::Factory(_) => UiButtonStyle::emerald(),
                StructureKind::Turret(_) => UiButtonStyle::primary(),
            };
            *shadow = BoxShadow::default();
        } else {
            *style = UiButtonStyle::disabled();
            *shadow = BoxShadow::default();
        }
    }
}

/// Keeps the Tactical Factory Inspector card and pulsing Base Raid Warning Banner synced.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_factory_inspector_and_raid_banner_system(
    time: Res<Time>,
    control_mode: Res<ControlMode>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    empire_cache: Res<EmpireOverviewCache>,
    reserve_state: Res<EmpireReserveState>,
    mut anim: ResMut<HudAnimationState>,
    mut raid_msgs: MessageReader<OutpostRaidStartedMessage>,
    factories_q: Query<(&OutpostFactory, &Health, &Shield)>,
    mut nodes_q: ParamSet<(
        Query<&mut Node, With<FactoryInspectorCard>>,
        Query<&mut Node, With<FactoryForgeRecipeRow>>,
        Query<&mut Node, With<FactoryShipyardRecipeRow>>,
        Query<&mut Node, With<FactoryShipyardControlsRow>>,
        Query<&mut Node, With<FactoryInspectorStatusPill>>,
        Query<&mut Node, With<RaidAlertBanner>>,
        Query<&mut Node, With<FactoryInspectorRepairButton>>,
    )>,
    mut text_q: ParamSet<(
        Query<&mut Text, With<FactoryInspectorTitleText>>,
        Query<&mut Text, With<FactoryInspectorStatsText>>,
        Query<&mut Text, With<FactoryInspectorStatusPillText>>,
        Query<&mut Text, With<FactoryPauseButtonText>>,
        Query<&mut Text, With<FactoryOutputModeButtonText>>,
        Query<&mut Text, With<FactoryInspectorRepairText>>,
    )>,
    mut btns_q: ParamSet<(
        Query<(&FactoryForgeRecipeBtn, &mut UiButtonStyle)>,
        Query<(&FactoryShipyardRecipeBtn, &mut UiButtonStyle)>,
        Query<&mut UiButtonStyle, With<FactoryPauseButton>>,
        Query<&mut UiButtonStyle, With<FactoryOutputModeButton>>,
        Query<&mut UiButtonStyle, With<FactoryInspectorRepairButton>>,
    )>,
) {
    if raid_msgs.read().next().is_some() {
        anim.raid_banner_timer = 6.0;
    }
    if anim.raid_banner_timer > 0.0 {
        anim.raid_banner_timer = (anim.raid_banner_timer - time.delta_secs()).max(0.0);
    }
    if let Ok(mut bnode) = nodes_q.p5().single_mut() {
        bnode.display = if anim.raid_banner_timer > 0.0 {
            Display::Flex
        } else {
            Display::None
        };
    }

    let selected_factory = if *control_mode == ControlMode::TacticalCommand {
        fleet_selection.selected_factory_id.and_then(|id| {
            factories_q
                .iter()
                .find(|(f, hp, _)| f.structure_id == id && !is_destroyed(hp.current))
        })
    } else {
        None
    };

    let Some((factory, hp, sh)) = selected_factory else {
        if let Ok(mut card_node) = nodes_q.p0().single_mut() {
            card_node.display = Display::None;
        }
        return;
    };

    if let Ok(mut card_node) = nodes_q.p0().single_mut() {
        card_node.display = Display::Flex;
    }
    let fstats = factory_stats(factory.kind);

    if let Ok(mut title) = text_q.p0().single_mut() {
        let next = fstats.display_name.to_string();
        if title.0 != next {
            title.0 = next;
        }
    }
    if let Ok(mut stats) = text_q.p1().single_mut() {
        let pct = (factory.cycle_progress * 100.0).clamp(0.0, 100.0);
        let recipe_str = match factory.kind {
            FactoryKind::ScrapSmelter => "25 Ore → +1.8K C / +12 Scrap".to_string(),
            FactoryKind::MunitionsForge => {
                format!("Recipe: {}", factory.forge_recipe.short_label())
            }
            FactoryKind::FleetShipyard => {
                format!("Recipe: {}", factory.shipyard_recipe.short_label())
            }
        };
        let next = format!(
            "Progress: {:.0}%  •  {}\nHP: {:.0}/{:.0}  •  SHD: {:.0}/{:.0}",
            pct, recipe_str, hp.current, hp.max, sh.current, sh.max
        );
        if stats.0 != next {
            stats.0 = next;
        }
    }

    let eco = &empire_cache.economy;
    let supply_cap = eco
        .global_supply_cap
        .max(domain::fleet::BASE_EMPIRE_SUPPLY_CAP);
    let total_supply = eco
        .total_fleet_ships
        .saturating_add(reserve_state.pool.total());
    let status_pill_label: Option<&'static str> = if factory.paused {
        Some("PAUSED")
    } else if factory.kind == FactoryKind::FleetShipyard && reserve_state.shipyards_globally_paused
    {
        Some("ALL SHIPYARDS PAUSED")
    } else if factory.kind == FactoryKind::FleetShipyard && total_supply >= supply_cap {
        Some("GLOBAL SUPPLY CAP REACHED")
    } else {
        None
    };

    if let Ok(mut pill_node) = nodes_q.p4().single_mut() {
        pill_node.display = if status_pill_label.is_some() {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Some(label) = status_pill_label
        && let Ok(mut ptext) = text_q.p2().single_mut()
        && ptext.0 != label
    {
        ptext.0 = label.to_string();
    }

    if let Ok(mut frow) = nodes_q.p1().single_mut() {
        frow.display = if factory.kind == FactoryKind::MunitionsForge {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok(mut srow) = nodes_q.p2().single_mut() {
        srow.display = if factory.kind == FactoryKind::FleetShipyard {
            Display::Flex
        } else {
            Display::None
        };
    }
    if let Ok(mut crow) = nodes_q.p3().single_mut() {
        crow.display = if factory.kind == FactoryKind::FleetShipyard {
            Display::Flex
        } else {
            Display::None
        };
    }

    if factory.kind == FactoryKind::FleetShipyard {
        let pause_label = if factory.paused {
            "[RESUME]"
        } else {
            "[PAUSE]"
        };
        if let Ok(mut t) = text_q.p3().single_mut()
            && t.0 != pause_label
        {
            t.0 = pause_label.to_string();
        }
        let out_label = format!("[OUTPUT: {}]", factory.output_mode.short_label());
        if let Ok(mut t) = text_q.p4().single_mut()
            && t.0 != out_label
        {
            t.0 = out_label;
        }
        if let Ok(mut style) = btns_q.p2().single_mut() {
            *style = if factory.paused {
                UiButtonStyle::amber()
            } else {
                UiButtonStyle::subtle()
            };
        }
        if let Ok(mut style) = btns_q.p3().single_mut() {
            *style = UiButtonStyle::primary();
        }
    }

    for (btn, mut style) in &mut btns_q.p0() {
        *style = if btn.0 == factory.forge_recipe {
            UiButtonStyle::active()
        } else {
            UiButtonStyle::subtle()
        };
    }
    for (btn, mut style) in &mut btns_q.p1() {
        *style = if btn.0 == factory.shipyard_recipe {
            UiButtonStyle::emerald()
        } else {
            UiButtonStyle::subtle()
        };
    }

    let damaged = hp.current < hp.max - 1.0;
    if let Ok(mut rnode) = nodes_q.p6().single_mut() {
        rnode.display = if damaged {
            Display::Flex
        } else {
            Display::None
        };
    }
    if damaged {
        let (r_credits, r_scrap) = calculate_structure_repair_cost(
            hp.current,
            hp.max,
            fstats.credit_cost,
            fstats.scrap_cost,
        );
        let affordable = progression.credits >= r_credits && progression.scrap >= r_scrap;
        let label = format!(
            "REPAIR ({} C + {} Scrap)",
            format_credits_short(r_credits),
            r_scrap
        );
        if let Ok(mut rtext) = text_q.p5().single_mut()
            && rtext.0 != label
        {
            rtext.0 = label;
        }
        if let Ok(mut rstyle) = btns_q.p4().single_mut() {
            *rstyle = if affordable {
                UiButtonStyle::emerald()
            } else {
                UiButtonStyle::disabled()
            };
        }
    }
}

/// Keeps the Tactical Mining Hub Inspector card synced to the currently selected [`MiningHub`].
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_hub_inspector_system(
    control_mode: Res<ControlMode>,
    progression: Res<PlayerProgression>,
    fleet_selection: Res<FleetSelection>,
    hubs_q: Query<(&MiningHub, &Health, &Shield)>,
    bots_q: Query<(&MiningBot, &Health), Without<MiningHub>>,
    fleet_q: Query<(&FleetUnit, &Health), (Without<MiningHub>, Without<MiningBot>)>,
    mut card_q: Query<
        &mut Node,
        (
            With<HubInspectorCard>,
            Without<HubInspectorAssignButton>,
            Without<HubInspectorRepairButton>,
        ),
    >,
    mut text_q: ParamSet<(
        Query<&mut Text, With<HubInspectorTitleText>>,
        Query<&mut Text, With<HubInspectorStatsText>>,
        Query<&mut Text, With<HubInspectorGarrisonText>>,
        Query<&mut Text, With<HubInspectorUpgradeText>>,
        Query<&mut Text, With<HubInspectorRepairText>>,
    )>,
    mut btn_q: ParamSet<(
        Query<&mut UiButtonStyle, With<HubInspectorUpgradeButton>>,
        Query<(&mut UiButtonStyle, &mut Node), With<HubInspectorAssignButton>>,
        Query<&mut UiButtonStyle, With<HubInspectorRecallButton>>,
        Query<
            (&mut UiButtonStyle, &mut Node),
            (
                With<HubInspectorRepairButton>,
                Without<HubInspectorCard>,
                Without<HubInspectorAssignButton>,
            ),
        >,
    )>,
) {
    let selected_hub = if *control_mode == ControlMode::TacticalCommand {
        fleet_selection.selected_hub_id.and_then(|id| {
            hubs_q
                .iter()
                .find(|(h, hp, _)| h.structure_id == id && !is_destroyed(hp.current))
        })
    } else {
        None
    };

    let Ok(mut card_node) = card_q.single_mut() else {
        return;
    };

    let Some((hub, hp, sh)) = selected_hub else {
        card_node.display = Display::None;
        return;
    };

    card_node.display = Display::Flex;

    let bot_cap = hub_bot_cap(hub.tier);
    let active_bots = bots_q
        .iter()
        .filter(|(b, bhp)| b.hub_structure_id == hub.structure_id && !is_destroyed(bhp.current))
        .count();

    let mut gar_v = 0u32;
    let mut gar_a = 0u32;
    let mut gar_f = 0u32;
    for (unit, uhp) in &fleet_q {
        if is_destroyed(uhp.current) {
            continue;
        }
        if matches!(
            unit.assignment,
            FleetAssignment::Garrison { hub_id, .. } if hub_id == hub.structure_id
        ) {
            match unit.kind {
                FleetUnitKind::VanguardInterceptor => gar_v += 1,
                FleetUnitKind::AegisSupportDrone => gar_a += 1,
                FleetUnitKind::SiegeFrigate => gar_f += 1,
            }
        }
    }
    let gar_total = gar_v + gar_a + gar_f;

    if let Ok(mut title) = text_q.p0().single_mut() {
        let next = format!("MINING HUB (TIER {} / {})", hub.tier, MAX_MINING_HUB_TIER);
        if title.0 != next {
            title.0 = next;
        }
    }
    if let Ok(mut stats) = text_q.p1().single_mut() {
        let next = format!(
            "Bots: {} / {}  •  HP: {:.0}/{:.0}  •  SHD: {:.0}/{:.0}",
            active_bots, bot_cap, hp.current, hp.max, sh.current, sh.max
        );
        if stats.0 != next {
            stats.0 = next;
        }
    }
    if let Ok(mut gtext) = text_q.p2().single_mut() {
        let noun = if gar_total == 1 { "ship" } else { "ships" };
        let next = format!("Garrison: {gar_total} {noun} ({gar_v}V / {gar_a}A / {gar_f}F)");
        if gtext.0 != next {
            gtext.0 = next;
        }
    }

    let (upg_label, can_upgrade) = if hub.tier >= MAX_MINING_HUB_TIER {
        ("MAX TIER".to_string(), false)
    } else if let Some(cost) = mining_hub_upgrade_cost(hub.tier + 1) {
        let affordable = progression.credits >= cost.credits
            && progression.scrap >= cost.scrap
            && progression.ore >= cost.ore;
        (
            format!(
                "UPGRADE TO TIER {} ({}C / {}S / {} Ore)",
                hub.tier + 1,
                format_credits_short(cost.credits),
                cost.scrap,
                cost.ore
            ),
            affordable,
        )
    } else {
        ("MAX TIER".to_string(), false)
    };

    if let Ok(mut utext) = text_q.p3().single_mut()
        && utext.0 != upg_label
    {
        utext.0 = upg_label;
    }
    if let Ok(mut style) = btn_q.p0().single_mut() {
        *style = if can_upgrade {
            UiButtonStyle::amber()
        } else {
            UiButtonStyle::disabled()
        };
    }
    if let Ok((mut style, mut node)) = btn_q.p1().single_mut() {
        let has_selected = !fleet_selection.selected_unit_ids.is_empty();
        node.display = if has_selected {
            Display::Flex
        } else {
            Display::None
        };
        *style = if has_selected {
            UiButtonStyle::primary()
        } else {
            UiButtonStyle::disabled()
        };
    }
    if let Ok(mut style) = btn_q.p2().single_mut() {
        *style = if gar_total > 0 {
            UiButtonStyle::subtle()
        } else {
            UiButtonStyle::disabled()
        };
    }

    let damaged = hp.current < hp.max - 1.0;
    let (r_credits, r_scrap) = if damaged {
        calculate_structure_repair_cost(
            hp.current,
            hp.max,
            MINING_HUB_CREDIT_COST,
            MINING_HUB_SCRAP_COST,
        )
    } else {
        (0, 0)
    };
    if let Ok((mut rstyle, mut rnode)) = btn_q.p3().single_mut() {
        rnode.display = if damaged {
            Display::Flex
        } else {
            Display::None
        };
        let affordable = progression.credits >= r_credits && progression.scrap >= r_scrap;
        *rstyle = if affordable {
            UiButtonStyle::emerald()
        } else {
            UiButtonStyle::disabled()
        };
    }
    if damaged {
        let label = format!(
            "REPAIR ({} C + {} Scrap)",
            format_credits_short(r_credits),
            r_scrap
        );
        if let Ok(mut rtext) = text_q.p4().single_mut()
            && rtext.0 != label
        {
            rtext.0 = label;
        }
    }
}
