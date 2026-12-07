//! Ship Hangar modal UI: reactor power grid gauge, equip/unequip controls, and Scrap upgrades.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::MAX_UPGRADE_TIER;
use domain::economy::{calculate_upgrade_cost, can_upgrade_item, format_credits_short};
use domain::fleet::{dismiss_credit_refund, fleet_unit_stats};
use domain::progression::ship_hull_def;
use sim::{PlayerLoadout, PlayerProgression};

use super::theme::{
    BACKDROP_BG, CARD_BG, CYAN_BORDER, DIM_BORDER, MODAL_BG, UiButtonStyle, modal_shadow,
};
use super::{FleetRosterEntry, ModalRoot, UiAction, format_item_stat_line, spawn_small_button};

pub(super) fn spawn_hangar_modal(
    commands: &mut Commands,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    fleet_roster: &[FleetRosterEntry],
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
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect {
                    left: Val::Px(32.0),
                    right: Val::Px(32.0),
                    top: Val::Px(32.0),
                    bottom: Val::Px(76.0),
                },
                ..default()
            },
            BackgroundColor(BACKDROP_BG),
            GlobalZIndex(20),
        ))
        .with_children(|backdrop| {
            backdrop
                .spawn((
                    Node {
                        width: Val::Percent(92.0),
                        max_width: Val::Px(1120.0),
                        height: Val::Percent(92.0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(16.0)),
                        row_gap: Val::Px(10.0),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(MODAL_BG),
                    BorderColor::all(CYAN_BORDER),
                    modal_shadow(),
                ))
                .with_children(|root| {
                    // Header with bottom divider
                    root.spawn((
                        Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::bottom(Val::Px(8.0)),
                            border: UiRect::bottom(Val::Px(1.0)),
                            ..default()
                        },
                        BorderColor {
                            bottom: DIM_BORDER,
                            ..default()
                        },
                    ))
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
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            overflow: Overflow::clip(),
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
                            BackgroundColor(if ratio >= 0.999 {
                                Color::srgb(1.0, 0.28, 0.25)
                            } else if ratio > 0.80 {
                                Color::srgb(1.0, 0.72, 0.20)
                            } else {
                                Color::srgb(0.2, 0.85, 1.0)
                            }),
                        ));
                    });

                    // Active Ship Hull info + Quick-Switch bar
                    let active_def = loadout.active_hull_def();
                    root.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            padding: UiRect::all(Val::Px(8.0)),
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            flex_wrap: FlexWrap::Wrap,
                            row_gap: Val::Px(6.0),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..default()
                        },
                        BackgroundColor(CARD_BG),
                        BorderColor::all(DIM_BORDER),
                    ))
                    .with_children(|hull_bar| {
                        hull_bar.spawn((
                            Text::new(format!(
                                "ACTIVE HULL: {}   |   Lasers: {}/{}   |   Generators: {}/{}\nPerk: {}",
                                active_def.name,
                                loadout.equipped_lasers.len(),
                                loadout.max_laser_slots(),
                                loadout.equipped_generators.len(),
                                loadout.max_generator_slots(),
                                active_def.perk_description
                            )),
                            TextFont {
                                font_size: FontSize::Px(11.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.80, 0.94, 1.0)),
                        ));

                        hull_bar
                            .spawn(Node {
                                column_gap: Val::Px(6.0),
                                flex_wrap: FlexWrap::Wrap,
                                ..default()
                            })
                            .with_children(|btns| {
                                for &owned_hull in &loadout.owned_hulls {
                                    let def = ship_hull_def(owned_hull);
                                    let is_active = owned_hull == loadout.active_hull;
                                    let style = if is_active {
                                        UiButtonStyle::active()
                                    } else {
                                        UiButtonStyle::subtle()
                                    };
                                    btns.spawn((
                                        UiButton,
                                        Hovered::default(),
                                        UiAction::SelectShipHull(owned_hull),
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
                                    .with_children(|b| {
                                        b.spawn((
                                            Text::new(if is_active {
                                                format!("{} ✓", def.name)
                                            } else {
                                                def.name.to_string()
                                            }),
                                            TextFont {
                                                font_size: FontSize::Px(11.0),
                                                ..default()
                                            },
                                            TextColor(Color::WHITE),
                                        ));
                                    });
                                }
                            });
                    });

                    // Owned items list
                    if loadout.inventory.is_empty() {
                        root.spawn((
                            Text::new(
                                "No equipment owned yet. Open STATION SHOP [B] to purchase gear.",
                            ),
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
                                        border_radius: BorderRadius::all(Val::Px(6.0)),
                                        ..default()
                                    },
                                    BackgroundColor(CARD_BG),
                                    BorderColor::all(if equipped {
                                        CYAN_BORDER
                                    } else {
                                        DIM_BORDER
                                    }),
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
                                        let (eq_label, eq_style) = if equipped {
                                            ("UNEQUIP", UiButtonStyle::active())
                                        } else if can_equip {
                                            ("EQUIP", UiButtonStyle::primary())
                                        } else {
                                            ("POWER LIMIT", UiButtonStyle::disabled())
                                        };
                                        row.spawn((
                                            UiButton,
                                            Hovered::default(),
                                            UiAction::ToggleEquip(item.id.clone()),
                                            eq_style,
                                            UiTransform::IDENTITY,
                                            Node {
                                                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                                border: UiRect::all(Val::Px(1.0)),
                                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                                ..default()
                                            },
                                            BackgroundColor(eq_style.normal_bg),
                                            BorderColor::all(eq_style.normal_border),
                                        ))
                                        .with_children(|b| {
                                            b.spawn((
                                                Text::new(eq_label),
                                                TextFont {
                                                    font_size: FontSize::Px(11.0),
                                                    ..default()
                                                },
                                                TextColor(if eq_style.disabled {
                                                    Color::srgb(0.62, 0.66, 0.72)
                                                } else {
                                                    Color::WHITE
                                                }),
                                            ));
                                        });

                                        let (upg_label, upg_style) = if item.tier >= MAX_UPGRADE_TIER
                                        {
                                            ("MAX T5".to_string(), UiButtonStyle::disabled())
                                        } else if can_upg {
                                            (
                                                format!(
                                                    "UPGRADE +15% ({}S + {}C)",
                                                    upgrade_cost.scrap,
                                                    format_credits_short(upgrade_cost.credits)
                                                ),
                                                UiButtonStyle::amber(),
                                            )
                                        } else {
                                            (
                                                format!(
                                                    "UPGRADE ({}S + {}C)",
                                                    upgrade_cost.scrap,
                                                    format_credits_short(upgrade_cost.credits)
                                                ),
                                                UiButtonStyle::disabled(),
                                            )
                                        };
                                        row.spawn((
                                            UiButton,
                                            Hovered::default(),
                                            UiAction::UpgradeItem(item.id.clone()),
                                            upg_style,
                                            UiTransform::IDENTITY,
                                            Node {
                                                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                                border: UiRect::all(Val::Px(1.0)),
                                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                                ..default()
                                            },
                                            BackgroundColor(upg_style.normal_bg),
                                            BorderColor::all(upg_style.normal_border),
                                        ))
                                        .with_children(|b| {
                                            b.spawn((
                                                Text::new(upg_label),
                                                TextFont {
                                                    font_size: FontSize::Px(10.5),
                                                    ..default()
                                                },
                                                TextColor(if upg_style.disabled {
                                                    Color::srgb(0.62, 0.66, 0.72)
                                                } else {
                                                    Color::WHITE
                                                }),
                                            ));
                                        });
                                    });
                                });
                            }
                        });
                    }

                    // Quick Personal Fleet Roster strip
                    let used_cmd: u32 = fleet_roster
                        .iter()
                        .map(|u| fleet_unit_stats(u.kind).command_cost)
                        .sum();
                    let max_cmd = loadout.command_capacity();
                    root.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            padding: UiRect::all(Val::Px(8.0)),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(5.0),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            ..default()
                        },
                        BackgroundColor(CARD_BG),
                        BorderColor::all(DIM_BORDER),
                    ))
                    .with_children(|fleet_box| {
                        fleet_box.spawn((
                            Text::new(format!(
                                "PERSONAL FLEET: {used_cmd} / {max_cmd} CMD ({} Active) — Recruit more in Shop [B] → FLEET",
                                fleet_roster.len()
                            )),
                            TextFont {
                                font_size: FontSize::Px(11.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.45, 0.96, 1.0)),
                        ));

                        if !fleet_roster.is_empty() {
                            fleet_box
                                .spawn(Node {
                                    flex_direction: FlexDirection::Row,
                                    flex_wrap: FlexWrap::Wrap,
                                    column_gap: Val::Px(8.0),
                                    row_gap: Val::Px(4.0),
                                    ..default()
                                })
                                .with_children(|row| {
                                    for entry in fleet_roster {
                                        let stats = fleet_unit_stats(entry.kind);
                                        let refund = dismiss_credit_refund(entry.kind);
                                        spawn_small_button(
                                            row,
                                            &format!(
                                                "#{} {} ({} CMD) • DISMISS +{}C",
                                                entry.id,
                                                stats.display_name,
                                                stats.command_cost,
                                                format_credits_short(refund)
                                            ),
                                            UiAction::DismissFleetUnit(entry.id),
                                        );
                                    }
                                });
                        }
                    });
                });
        });
}
