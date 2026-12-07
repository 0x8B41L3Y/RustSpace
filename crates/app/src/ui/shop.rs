//! Station Shop modal UI: equipment catalog, reactor cores, and repeatable ammo packs.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::config::{ammo_pack_catalog, item_catalog, reactor_core_catalog};
use domain::economy::format_credits_short;
use domain::fleet::{ALL_FLEET_UNIT_KINDS, dismiss_credit_refund, fleet_unit_stats};
use domain::models::ItemType;
use domain::progression::{
    MAX_SHIP_UPGRADE_TIER, ShipUpgradeKind, ship_hull_catalog, ship_upgrade_cost,
    ship_upgrade_effect_text, ship_upgrade_name,
};
use sim::{AmmoStock, PlayerLoadout, PlayerProgression};

use super::theme::{
    BACKDROP_BG, CARD_BG, CYAN_BORDER, CYAN_BRIGHT, DIM_BORDER, MODAL_BG, UiButtonStyle,
    active_glow_shadow, modal_shadow,
};
use super::{
    FleetRosterEntry, ModalRoot, ShopTab, UiAction, format_item_stat_line, spawn_small_button,
};

pub(super) fn spawn_shop_modal(
    commands: &mut Commands,
    active_tab: ShopTab,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    ammo: &AmmoStock,
    fleet_roster: &[FleetRosterEntry],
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
                                "STATION SHOP   |   Credits: {} C   |   Scrap: {}   |   Reactor: {:.0} / {:.0} MW",
                                progression.credits,
                                progression.scrap,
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
                            (ShopTab::Ships, "SHIPS"),
                            (ShopTab::Fleet, "FLEET"),
                            (ShopTab::Systems, "SYSTEMS"),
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
                        ShopTab::Ships => {
                            for hull in ship_hull_catalog() {
                                let is_active = loadout.active_hull == hull.id;
                                let owned = loadout.owns_hull(hull.id);
                                let affordable = progression.credits >= hull.price;
                                let (btn_label, style, action) = if is_active {
                                    (
                                        "ACTIVE ✓".to_string(),
                                        UiButtonStyle::disabled(),
                                        UiAction::SelectShipHull(hull.id),
                                    )
                                } else if owned {
                                    (
                                        "EQUIP HULL".to_string(),
                                        UiButtonStyle::active(),
                                        UiAction::SelectShipHull(hull.id),
                                    )
                                } else if affordable {
                                    (
                                        format!("BUY ({} C)", format_credits_short(hull.price)),
                                        UiButtonStyle::emerald(),
                                        UiAction::BuyShipHull(hull.id),
                                    )
                                } else {
                                    (
                                        format!("{} C", format_credits_short(hull.price)),
                                        UiButtonStyle::disabled(),
                                        UiAction::BuyShipHull(hull.id),
                                    )
                                };
                                let subtitle = format!(
                                    "{}L/{}G  |  HP {:.0}  |  SHD {:.0}  |  {:.0} MW  |  {:.2}x SPD\nPerk: {}",
                                    hull.laser_slots,
                                    hull.generator_slots,
                                    hull.base_hp,
                                    hull.base_shield,
                                    hull.base_reactor_mw,
                                    hull.speed_mult,
                                    hull.perk_description,
                                );
                                spawn_wide_shop_card(
                                    grid,
                                    &format!("{}  •  {}", hull.name, hull.class_label),
                                    &subtitle,
                                    &btn_label,
                                    style,
                                    is_active,
                                    action,
                                );
                            }
                        }
                        ShopTab::Fleet => {
                            let used_cmd: u32 = fleet_roster
                                .iter()
                                .map(|u| fleet_unit_stats(u.kind).command_cost)
                                .sum();
                            let max_cmd = loadout.command_capacity();

                            grid.spawn((
                                Node {
                                    width: Val::Percent(100.0),
                                    padding: UiRect::all(Val::Px(8.0)),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(6.0)),
                                    ..default()
                                },
                                BackgroundColor(CARD_BG),
                                BorderColor::all(CYAN_BORDER),
                            ))
                            .with_children(|hdr| {
                                hdr.spawn((
                                    Text::new(format!(
                                        "COMMAND CAPACITY: {used_cmd} / {max_cmd} CMD   |   Active Escort Units: {}   (Upgrade hull for higher capacity)",
                                        fleet_roster.len()
                                    )),
                                    TextFont {
                                        font_size: FontSize::Px(12.5),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                                ));
                            });

                            for kind in ALL_FLEET_UNIT_KINDS {
                                let stats = fleet_unit_stats(kind);
                                let fits_cmd = used_cmd.saturating_add(stats.command_cost) <= max_cmd;
                                let affordable = progression.credits >= stats.credit_cost
                                    && progression.scrap >= stats.scrap_cost;
                                let can_recruit = fits_cmd && affordable;

                                let btn_label = if !fits_cmd {
                                    format!("CAP FULL ({} CMD)", stats.command_cost)
                                } else {
                                    format!(
                                        "RECRUIT ({} C + {} S • {} CMD)",
                                        format_credits_short(stats.credit_cost),
                                        stats.scrap_cost,
                                        stats.command_cost
                                    )
                                };
                                let btn_style = if can_recruit {
                                    UiButtonStyle::emerald()
                                } else {
                                    UiButtonStyle::disabled()
                                };
                                let role_line = if stats.shield_heal_rate > 0.0 {
                                    format!(
                                        "HP {:.0}  |  SHD {:.0}  |  HEAL {:.0}/s  |  RNG {:.0}px\n{}",
                                        stats.hp,
                                        stats.shield,
                                        stats.shield_heal_rate,
                                        stats.range,
                                        stats.description
                                    )
                                } else {
                                    format!(
                                        "HP {:.0}  |  SHD {:.0}  |  DMG {:.0}  |  RNG {:.0}px\n{}",
                                        stats.hp,
                                        stats.shield,
                                        stats.damage,
                                        stats.range,
                                        stats.description
                                    )
                                };
                                spawn_wide_shop_card(
                                    grid,
                                    &format!("{}  •  {} CMD", stats.display_name, stats.command_cost),
                                    &role_line,
                                    &btn_label,
                                    btn_style,
                                    false,
                                    UiAction::RecruitFleetUnit(kind),
                                );
                            }

                            // Active Fleet Roster with DISMISS (+50% C)
                            grid.spawn((
                                Node {
                                    width: Val::Percent(100.0),
                                    flex_direction: FlexDirection::Column,
                                    row_gap: Val::Px(6.0),
                                    padding: UiRect::all(Val::Px(8.0)),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(6.0)),
                                    ..default()
                                },
                                BackgroundColor(CARD_BG),
                                BorderColor::all(DIM_BORDER),
                            ))
                            .with_children(|roster_box| {
                                roster_box.spawn((
                                    Text::new(if fleet_roster.is_empty() {
                                        "ACTIVE FLEET ROSTER — No units recruited yet.".to_string()
                                    } else {
                                        format!("ACTIVE FLEET ROSTER ({})", fleet_roster.len())
                                    }),
                                    TextFont {
                                        font_size: FontSize::Px(12.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.76, 0.90, 0.98)),
                                ));

                                for entry in fleet_roster {
                                    let stats = fleet_unit_stats(entry.kind);
                                    let refund = dismiss_credit_refund(entry.kind);
                                    roster_box
                                        .spawn(Node {
                                            width: Val::Percent(100.0),
                                            justify_content: JustifyContent::SpaceBetween,
                                            align_items: AlignItems::Center,
                                            padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                                            ..default()
                                        })
                                        .with_children(|row| {
                                            row.spawn((
                                                Text::new(format!(
                                                    "#{} {}  |  {} CMD  |  HP {:.0}/{:.0}  |  SHD {:.0}/{:.0}",
                                                    entry.id,
                                                    stats.display_name,
                                                    stats.command_cost,
                                                    entry.hp,
                                                    entry.max_hp,
                                                    entry.shield,
                                                    entry.max_shield,
                                                )),
                                                TextFont {
                                                    font_size: FontSize::Px(11.0),
                                                    ..default()
                                                },
                                                TextColor(Color::srgb(0.84, 0.95, 1.0)),
                                            ));
                                            spawn_small_button(
                                                row,
                                                &format!("DISMISS (+{} C)", format_credits_short(refund)),
                                                UiAction::DismissFleetUnit(entry.id),
                                            );
                                        });
                                }
                            });
                        }
                        ShopTab::Systems => {
                            for kind in ShipUpgradeKind::all() {
                                let cur_tier = loadout.system_upgrades.tier(kind);
                                let name = ship_upgrade_name(kind);
                                let cur_fx = ship_upgrade_effect_text(kind, cur_tier);
                                let (subtitle, btn_label, style) =
                                    if cur_tier >= MAX_SHIP_UPGRADE_TIER {
                                        (
                                            format!("Current: {cur_fx}\nMaximum tier reached"),
                                            "MAX TIER".to_string(),
                                            UiButtonStyle::disabled(),
                                        )
                                    } else {
                                        let next_tier = cur_tier + 1;
                                        let next_fx = ship_upgrade_effect_text(kind, next_tier);
                                        let cost = ship_upgrade_cost(kind, next_tier);
                                        let affordable = progression.credits >= cost.credits
                                            && progression.scrap >= cost.scrap;
                                        let btn = format!(
                                            "UPGRADE ({} C + {} Scrap)",
                                            format_credits_short(cost.credits),
                                            cost.scrap
                                        );
                                        (
                                            format!("Current: {cur_fx}\nNext: {next_fx}"),
                                            btn,
                                            if affordable {
                                                UiButtonStyle::active()
                                            } else {
                                                UiButtonStyle::disabled()
                                            },
                                        )
                                    };
                                spawn_wide_shop_card(
                                    grid,
                                    &format!("{name}   [TIER {cur_tier} / {MAX_SHIP_UPGRADE_TIER}]"),
                                    &subtitle,
                                    &btn_label,
                                    style,
                                    cur_tier >= MAX_SHIP_UPGRADE_TIER,
                                    UiAction::BuySystemUpgrade(kind),
                                );
                            }
                        }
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
                                    ShopTab::Reactors
                                    | ShopTab::Ammo
                                    | ShopTab::Ships
                                    | ShopTab::Fleet
                                    | ShopTab::Systems => false,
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

fn spawn_wide_shop_card(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    subtitle: &str,
    btn_label: &str,
    style: UiButtonStyle,
    highlight_border: bool,
    action: UiAction,
) {
    parent
        .spawn((
            Node {
                width: Val::Px(340.0),
                padding: UiRect::all(Val::Px(10.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(if highlight_border {
                CYAN_BORDER
            } else {
                DIM_BORDER
            }),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new(title),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(Color::WHITE),
            ));
            card.spawn((
                Text::new(subtitle),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(0.68, 0.86, 0.96)),
            ));
            card.spawn((
                UiButton,
                Hovered::default(),
                action,
                style,
                UiTransform::IDENTITY,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(4.0)),
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
                BackgroundColor(style.normal_bg),
                BorderColor::all(style.normal_border),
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
