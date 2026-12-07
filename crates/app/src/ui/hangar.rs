//! Ship Hangar modal UI: reactor power grid gauge, equip/unequip controls, and Scrap upgrades.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::MAX_UPGRADE_TIER;
use domain::economy::{calculate_upgrade_cost, can_upgrade_item, format_credits_short};
use sim::{PlayerLoadout, PlayerProgression};

use super::{
    BTN_ACTIVE, BTN_DISABLED, BTN_NORMAL, CARD_BG, CYAN_BORDER, DIM_BORDER, MODAL_BG, ModalRoot,
    UiAction, format_item_stat_line, spawn_small_button,
};

pub(super) fn spawn_hangar_modal(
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
