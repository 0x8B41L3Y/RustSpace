//! Station Shop modal UI: equipment catalog, reactor cores, and repeatable ammo packs.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::{ammo_pack_catalog, item_catalog, reactor_core_catalog};
use domain::economy::format_credits_short;
use domain::models::ItemType;
use sim::{AmmoStock, PlayerLoadout, PlayerProgression};

use super::theme::{
    BACKDROP_BG, CARD_BG, CYAN_BORDER, CYAN_BRIGHT, DIM_BORDER, MODAL_BG, UiButtonStyle,
    active_glow_shadow, modal_shadow,
};
use super::{ModalRoot, ShopTab, UiAction, format_item_stat_line, spawn_small_button};

pub(super) fn spawn_shop_modal(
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
                    // Header bar with subtle bottom divider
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

                    // Tabs row with active underline highlight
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
                            let is_active = tab == active_tab;
                            let style = if is_active {
                                UiButtonStyle::active()
                            } else {
                                UiButtonStyle::subtle()
                            };
                            tabs.spawn((
                                UiButton,
                                Hovered::default(),
                                UiAction::SelectShopTab(tab),
                                style,
                                UiTransform::IDENTITY,
                                Node {
                                    padding: UiRect {
                                        left: Val::Px(10.0),
                                        right: Val::Px(10.0),
                                        top: Val::Px(5.0),
                                        bottom: Val::Px(4.0),
                                    },
                                    flex_direction: FlexDirection::Column,
                                    align_items: AlignItems::Center,
                                    row_gap: Val::Px(3.0),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(4.0)),
                                    ..default()
                                },
                                BackgroundColor(style.normal_bg),
                                BorderColor::all(style.normal_border),
                                if is_active {
                                    active_glow_shadow(CYAN_BORDER)
                                } else {
                                    BoxShadow::default()
                                },
                            ))
                            .with_children(|b| {
                                b.spawn((
                                    Text::new(label),
                                    TextFont {
                                        font_size: FontSize::Px(12.0),
                                        ..default()
                                    },
                                    TextColor(if is_active {
                                        Color::WHITE
                                    } else {
                                        Color::srgb(0.76, 0.86, 0.95)
                                    }),
                                ));
                                if is_active {
                                    b.spawn((
                                        Node {
                                            width: Val::Percent(100.0),
                                            height: Val::Px(2.0),
                                            border_radius: BorderRadius::all(Val::Px(1.0)),
                                            ..default()
                                        },
                                        BackgroundColor(CYAN_BRIGHT),
                                    ));
                                }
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
                                let (btn_label, style) = if owned {
                                    ("INSTALLED".to_string(), UiButtonStyle::disabled())
                                } else if affordable {
                                    (
                                        format!("BUY ({} C)", format_credits_short(core.price)),
                                        UiButtonStyle::active(),
                                    )
                                } else {
                                    (
                                        format!("{} C", format_credits_short(core.price)),
                                        UiButtonStyle::disabled(),
                                    )
                                };
                                spawn_shop_card(
                                    grid,
                                    &core.name,
                                    &format!("+{} MW Capacity", core.bonus_mw as u32),
                                    &btn_label,
                                    style,
                                    UiAction::BuyReactor(core.id),
                                );
                            }
                        }
                        ShopTab::Ammo => {
                            for pack in ammo_pack_catalog() {
                                let (cur, cap) = ammo.pack_reserves(pack.kind);
                                let full = ammo.is_pack_full(pack.kind);
                                let affordable = progression.credits >= pack.price;
                                let (btn_label, style) = if full {
                                    ("FULL".to_string(), UiButtonStyle::disabled())
                                } else if affordable {
                                    (
                                        format!("BUY ({} C)", format_credits_short(pack.price)),
                                        UiButtonStyle::active(),
                                    )
                                } else {
                                    (
                                        format!("{} C", format_credits_short(pack.price)),
                                        UiButtonStyle::disabled(),
                                    )
                                };
                                spawn_shop_card(
                                    grid,
                                    pack.name,
                                    &format!("+{} rounds  ({}/{})", pack.amount, cur, cap),
                                    &btn_label,
                                    style,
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

                                let (btn_label, style, action) = if owned {
                                    if equipped {
                                        (
                                            "UNEQUIP".to_string(),
                                            UiButtonStyle::active(),
                                            UiAction::ToggleEquip(item.id.clone()),
                                        )
                                    } else if can_equip {
                                        (
                                            "EQUIP".to_string(),
                                            UiButtonStyle::primary(),
                                            UiAction::ToggleEquip(item.id.clone()),
                                        )
                                    } else {
                                        (
                                            "POWER LIMIT".to_string(),
                                            UiButtonStyle::disabled(),
                                            UiAction::ToggleEquip(item.id.clone()),
                                        )
                                    }
                                } else if affordable {
                                    (
                                        format!("BUY ({} C)", format_credits_short(item.price)),
                                        UiButtonStyle::active(),
                                        UiAction::BuyItem(item.id.clone()),
                                    )
                                } else {
                                    (
                                        format!("{} C", format_credits_short(item.price)),
                                        UiButtonStyle::disabled(),
                                        UiAction::BuyItem(item.id.clone()),
                                    )
                                };

                                spawn_shop_card(
                                    grid, &item.name, &stat_line, &btn_label, style, action,
                                );
                            }
                        }
                    });
                });
        });
}

fn spawn_shop_card(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    stats: &str,
    btn_label: &str,
    btn_style: UiButtonStyle,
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
                border_radius: BorderRadius::all(Val::Px(6.0)),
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
                btn_style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BackgroundColor(btn_style.normal_bg),
                BorderColor::all(btn_style.normal_border),
            ))
            .with_children(|b| {
                b.spawn((
                    Text::new(btn_label),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(if btn_style.disabled {
                        Color::srgb(0.62, 0.66, 0.72)
                    } else {
                        Color::WHITE
                    }),
                ));
            });
        });
}
