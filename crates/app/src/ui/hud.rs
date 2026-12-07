//! Main HUD status panel, collapsible controls guide, and bottom action/cooldown bar.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::laser_ammo_stats;
use domain::models::{LaserAmmoType, WeaponArchetype};
use sim::{
    AbilityCooldowns, AmmoStock, DashState, Health, Player, PlayerInput, PlayerLoadout,
    PlayerProgression, Position2D, Shield, WorldConfig, from_bevy_vec2,
};

use super::{
    BTN_ACTIVE, BTN_NORMAL, CARD_BG, CYAN_BORDER, DIM_BORDER, PANEL_BG, UiAction, dev_bar,
    hex_to_ui_color, minimap,
};

#[derive(Component)]
pub(super) struct HudStatusText;

#[derive(Component)]
pub(super) struct ControlsPanel;

#[derive(Component)]
pub(super) struct AmmoSlotButton(LaserAmmoType);

#[derive(Component)]
pub(super) struct AmmoSlotLabel(LaserAmmoType);

#[derive(Component)]
pub(super) struct DashCooldownText;

#[derive(Component)]
pub(super) struct RocketCooldownText;

#[derive(Component)]
pub(super) struct EmpCooldownText;

#[derive(Component)]
pub(super) struct ShopNavButton;

pub(super) fn spawn_main_hud(mut commands: Commands, config: Res<WorldConfig>) {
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
                        "WASD / Arrows: Move\nLMB: Primary Fire\nSpace / RMB / F: Homing Rockets\nShift: Micro-Warp Dash\nE: EMP Shockwave\n1-5: Switch Elemental Ammo\nI: Ship Hangar | B: Station Shop (Base)\n`: Toggle Dev Bar | F1-F4: Test Archetypes (F5: Reset)",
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
    dev_bar::spawn_dev_bar(&mut commands);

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
    minimap::spawn_minimap(&mut commands, &config);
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_hud_text_and_bars(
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
