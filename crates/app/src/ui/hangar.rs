//! Ship Hangar modal UI: reactor power grid gauge, equip/unequip controls, and Scrap upgrades.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use domain::config::{
    MAX_UPGRADE_TIER, UPGRADE_STAT_MULTIPLIER, shield_modulator_def, weapon_emitter_def,
};
use domain::economy::{calculate_upgrade_cost, can_upgrade_item, format_credits_short};
use domain::fleet::{dismiss_credit_refund, fleet_unit_stats};
use domain::guide::{tooltip_for_shield_modulator, tooltip_for_weapon_emitter};
use domain::models::{ShieldModulatorId, WeaponEmitterId};
use domain::progression::ship_hull_def;
use sim::{PlayerLoadout, PlayerProgression};

use super::theme::{CARD_BG, CYAN_BORDER, DIM_BORDER, UiButtonStyle};
use super::tooltips::UiTooltip;
use super::widgets::{
    ButtonLayout, ModalShellConfig, spawn_card, spawn_label, spawn_modal_shell, spawn_small_button,
    spawn_styled_button_with, spawn_styled_button_with_tooltip,
};
use super::{
    FleetRosterEntry, UiAction, UiScrollable, fleet_roster_used_cmd, format_item_stat_line,
};

pub(super) fn spawn_hangar_modal(
    commands: &mut Commands,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    fleet_roster: &[FleetRosterEntry],
    can_switch_modulator: bool,
) {
    let draw = loadout.stats.total_power_draw;
    let cap = loadout.max_power_capacity();
    let ratio = if cap > 0.0 {
        (draw / cap).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let title = format!(
        "SHIP HANGAR   |   Credits: {} C   |   Scrap: {}   |   Reactor: {:.0} / {:.0} MW",
        progression.credits, progression.scrap, draw, cap
    );
    let mut shell_cfg = ModalShellConfig::large(&title);
    shell_cfg.title_font_size = 15.5;

    spawn_modal_shell(
        commands,
        shell_cfg,
        |btns| {
            spawn_small_button(btns, "SHOP [B]", UiAction::OpenShop);
            spawn_small_button(btns, "CLOSE [ESC]", UiAction::CloseModal);
        },
        |root| {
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
                spawn_label(
                    hull_bar,
                    &format!(
                        "ACTIVE HULL: {}   |   Lasers: {}/{}   |   Generators: {}/{}\nPerk: {}",
                        active_def.name,
                        loadout.equipped_lasers.len(),
                        loadout.max_laser_slots(),
                        loadout.equipped_generators.len(),
                        loadout.max_generator_slots(),
                        active_def.perk_description
                    ),
                    11.5,
                    Color::srgb(0.80, 0.94, 1.0),
                );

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
                            let label = if is_active {
                                format!("{} ✓", def.name)
                            } else {
                                def.name.to_string()
                            };
                            spawn_styled_button_with(
                                btns,
                                &label,
                                style,
                                11.0,
                                UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                Some(Color::WHITE),
                                UiAction::SelectShipHull(owned_hull),
                            );
                        }
                    });
            });

            // Compact Weapon Emitter & Shield Modulator selector bar
            root.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                column_gap: Val::Px(8.0),
                row_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|row| {
                // Weapon Emitter selector
                row.spawn((
                    Node {
                        flex_grow: 1.0,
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
                .with_children(|box_node| {
                    let active_em = loadout.active_emitter_def();
                    spawn_label(
                        box_node,
                        &format!("WEAPON EMITTER: {}  [Hot-swap: Q]", active_em.name),
                        11.5,
                        Color::srgb(0.45, 0.96, 1.0),
                    );
                    box_node
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: Val::Px(6.0),
                            row_gap: Val::Px(4.0),
                            ..default()
                        })
                        .with_children(|btns| {
                            for id in WeaponEmitterId::all() {
                                if !loadout.owns_weapon_emitter(id) {
                                    continue;
                                }
                                let def = weapon_emitter_def(id);
                                let is_active = loadout.active_weapon_emitter == id;
                                let label = if is_active {
                                    format!("{} ✓", def.name)
                                } else {
                                    def.name.to_string()
                                };
                                let style = if is_active {
                                    UiButtonStyle::active()
                                } else {
                                    UiButtonStyle::subtle()
                                };
                                spawn_styled_button_with_tooltip(
                                    btns,
                                    &label,
                                    style,
                                    ButtonLayout::new(
                                        11.0,
                                        UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                    ),
                                    None,
                                    UiAction::SelectWeaponEmitter(id),
                                    Some(UiTooltip::new(def.name, tooltip_for_weapon_emitter(id))),
                                );
                            }
                        });
                });

                // Shield Modulator selector (locked while in combat)
                row.spawn((
                    Node {
                        flex_grow: 1.0,
                        padding: UiRect::all(Val::Px(8.0)),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(5.0),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(CARD_BG),
                    BorderColor::all(if can_switch_modulator {
                        DIM_BORDER
                    } else {
                        Color::srgba(1.0, 0.35, 0.25, 0.8)
                    }),
                ))
                .with_children(|box_node| {
                    let active_mod = loadout.active_modulator_def();
                    let header = if can_switch_modulator {
                        format!("SHIELD MODULATOR: {}", active_mod.name)
                    } else {
                        format!("SHIELD MODULATOR: {}  [IN COMBAT]", active_mod.name)
                    };
                    spawn_label(
                        box_node,
                        &header,
                        11.5,
                        if can_switch_modulator {
                            Color::srgb(0.65, 0.88, 1.0)
                        } else {
                            Color::srgb(1.0, 0.55, 0.38)
                        },
                    );
                    box_node
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            flex_wrap: FlexWrap::Wrap,
                            column_gap: Val::Px(6.0),
                            row_gap: Val::Px(4.0),
                            ..default()
                        })
                        .with_children(|btns| {
                            for id in ShieldModulatorId::all() {
                                if !loadout.owns_shield_modulator(id) {
                                    continue;
                                }
                                let def = shield_modulator_def(id);
                                let is_active = loadout.active_shield_modulator == id;
                                let (label, style) = if is_active {
                                    (format!("{} ✓", def.name), UiButtonStyle::active())
                                } else if can_switch_modulator {
                                    (def.name.to_string(), UiButtonStyle::subtle())
                                } else {
                                    (
                                        format!("{} (IN COMBAT)", def.name),
                                        UiButtonStyle::disabled(),
                                    )
                                };
                                let mut mod_tip = tooltip_for_shield_modulator(id);
                                if !can_switch_modulator && !is_active {
                                    mod_tip.push_str(" [Locked while in combat]");
                                }
                                spawn_styled_button_with_tooltip(
                                    btns,
                                    &label,
                                    style,
                                    ButtonLayout::new(
                                        11.0,
                                        UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                    ),
                                    None,
                                    UiAction::SelectShieldModulator(id),
                                    Some(UiTooltip::new(def.name, mod_tip)),
                                );
                            }
                        });
                });
            });

            if loadout.auto_rocket_cpu_unlocked {
                root.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(6.0)),
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(CARD_BG),
                    BorderColor::all(if loadout.auto_rocket_cpu_enabled {
                        CYAN_BORDER
                    } else {
                        DIM_BORDER
                    }),
                ))
                .with_children(|cpu_row| {
                    spawn_label(
                        cpu_row,
                        "AUTO-ROCKET CPU  •  Auto-fires Homing Rocket salvos while firing lasers [R]",
                        11.5,
                        Color::srgb(0.80, 0.94, 1.0),
                    );
                    let (btn_label, btn_style) = if loadout.auto_rocket_cpu_enabled {
                        ("AUTO: ON ✓", UiButtonStyle::emerald())
                    } else {
                        ("AUTO: OFF", UiButtonStyle::subtle())
                    };
                    spawn_styled_button_with(
                        cpu_row,
                        btn_label,
                        btn_style,
                        11.0,
                        UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                        Some(Color::WHITE),
                        UiAction::ToggleAutoRocketCpu,
                    );
                });
            }

            // Owned items list
            if loadout.inventory.is_empty() {
                spawn_label(
                    root,
                    "No equipment owned yet. Open STATION SHOP [B] to purchase gear.",
                    13.0,
                    Color::srgb(0.7, 0.8, 0.9),
                );
            } else {
                root.spawn((
                    UiScrollable,
                    Hovered::default(),
                    Node {
                        flex_grow: 1.0,
                        min_height: Val::Px(0.0),
                        flex_wrap: FlexWrap::Wrap,
                        align_content: AlignContent::FlexStart,
                        column_gap: Val::Px(8.0),
                        row_gap: Val::Px(8.0),
                        overflow: Overflow::scroll_y(),
                        padding: UiRect::right(Val::Px(4.0)),
                        ..default()
                    },
                ))
                .with_children(|grid| {
                    for item in &loadout.inventory {
                        let equipped = loadout.is_equipped(&item.id);
                        let can_equip = loadout.can_equip_owned(&item.id);
                        let upgrade_cost = calculate_upgrade_cost(item);
                        let can_upg =
                            can_upgrade_item(item, progression.credits, progression.scrap);
                        let border = if equipped { CYAN_BORDER } else { DIM_BORDER };

                        spawn_card(grid, Val::Px(260.0), 8.0, 5.0, border, |card| {
                            spawn_label(
                                card,
                                &format!("{} [T{}]", item.name, item.tier),
                                12.0,
                                Color::WHITE,
                            );
                            spawn_label(
                                card,
                                &format_item_stat_line(&item.stats),
                                11.0,
                                Color::srgb(0.65, 0.85, 0.95),
                            );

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
                                spawn_styled_button_with_tooltip(
                                    row,
                                    eq_label,
                                    eq_style,
                                    ButtonLayout::new(
                                        11.0,
                                        UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                    ),
                                    None,
                                    UiAction::ToggleEquip(item.id.clone()),
                                    Some(UiTooltip::new(
                                        &item.name,
                                        format_item_stat_line(&item.stats),
                                    )),
                                );

                                let (upg_label, upg_style) = if item.tier >= MAX_UPGRADE_TIER {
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
                                spawn_styled_button_with_tooltip(
                                    row,
                                    &upg_label,
                                    upg_style,
                                    ButtonLayout::new(
                                        10.5,
                                        UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                    ),
                                    None,
                                    UiAction::UpgradeItem(item.id.clone()),
                                    Some(UiTooltip::new(
                                        format!("Upgrade {}", item.name),
                                        format!(
                                            "Scales hardware stats by +{}% per tier up to Tier {} using Scrap and Credits.",
                                            ((UPGRADE_STAT_MULTIPLIER - 1.0) * 100.0).round() as u32,
                                            MAX_UPGRADE_TIER
                                        ),
                                    )),
                                );
                            });
                        });
                    }
                });
            }

            // Quick Personal Fleet Roster strip
            let used_cmd = fleet_roster_used_cmd(fleet_roster);
            let max_cmd = loadout.command_capacity();
            spawn_card(
                root,
                Val::Percent(100.0),
                8.0,
                5.0,
                DIM_BORDER,
                |fleet_box| {
                    spawn_label(
                        fleet_box,
                        &format!(
                            "PERSONAL FLEET: {used_cmd} / {max_cmd} CMD ({} Active) — Recruit more in Shop [B] → FLEET",
                            fleet_roster.len()
                        ),
                        11.5,
                        Color::srgb(0.45, 0.96, 1.0),
                    );

                    if !fleet_roster.is_empty() {
                        fleet_box
                            .spawn((
                                UiScrollable,
                                Hovered::default(),
                                Node {
                                    flex_direction: FlexDirection::Row,
                                    flex_wrap: FlexWrap::Wrap,
                                    column_gap: Val::Px(8.0),
                                    row_gap: Val::Px(4.0),
                                    max_height: Val::Px(120.0),
                                    overflow: Overflow::scroll_y(),
                                    ..default()
                                },
                            ))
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
                },
            );
        },
    );
}
