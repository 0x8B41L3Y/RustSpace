//! Station Shop modal UI: equipment catalog, reactor cores, and repeatable ammo packs.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::{ammo_pack_catalog, item_catalog, reactor_core_catalog};
use domain::economy::format_credits_short;
use domain::models::ItemType;
use sim::{AmmoStock, PlayerLoadout, PlayerProgression};

use super::{
    BTN_ACTIVE, BTN_DISABLED, BTN_NORMAL, CARD_BG, CYAN_BORDER, DIM_BORDER, MODAL_BG, ModalRoot,
    ShopTab, UiAction, format_item_stat_line, spawn_small_button,
};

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
