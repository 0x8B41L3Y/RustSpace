//! Station Shop modal UI: equipment catalog, reactor cores, and repeatable ammo packs.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::config::{
    ammo_pack_catalog, item_catalog, reactor_core_catalog, shield_modulator_catalog,
    weapon_emitter_catalog,
};
use domain::economy::format_credits_short;
use domain::fleet::{ALL_FLEET_UNIT_KINDS, dismiss_credit_refund, fleet_unit_stats};
use domain::guide::{
    tooltip_for_ammo, tooltip_for_fleet_unit, tooltip_for_shield_modulator,
    tooltip_for_weapon_emitter,
};
use domain::models::{AmmoPack, AmmoPackKind, ItemType, LaserAmmoType};
use domain::progression::{
    AUTO_ROCKET_CPU_DESCRIPTION, AUTO_ROCKET_CPU_NAME, MAX_SHIP_UPGRADE_TIER, ShipUpgradeKind,
    auto_rocket_cpu_cost, ship_hull_catalog, ship_upgrade_cost, ship_upgrade_effect_text,
    ship_upgrade_name,
};
use sim::{AmmoStock, PlayerLoadout, PlayerProgression};

mod cards;

use super::theme::{CARD_BG, CYAN_BORDER, DIM_BORDER, UiButtonStyle};
use super::tooltips::UiTooltip;
use super::widgets::{
    ModalShellConfig, spawn_modal_shell, spawn_small_button, spawn_tab_pill_with_tooltip,
};
use super::{
    FleetRosterEntry, ShopTab, UiAction, UiScrollable, fleet_roster_used_cmd, format_item_stat_line,
};
use cards::{ShopCardAction, spawn_section_header, spawn_shop_card, spawn_wide_shop_card};

fn ammo_pack_tooltip(pack: AmmoPack) -> UiTooltip {
    let body = match pack.kind {
        AmmoPackKind::Plasma => tooltip_for_ammo(LaserAmmoType::Plasma),
        AmmoPackKind::Cryo => tooltip_for_ammo(LaserAmmoType::Cryo),
        AmmoPackKind::Acid => tooltip_for_ammo(LaserAmmoType::Acid),
        AmmoPackKind::Arc => tooltip_for_ammo(LaserAmmoType::Arc),
        AmmoPackKind::Sab => tooltip_for_ammo(LaserAmmoType::Sab),
        AmmoPackKind::Rockets => format!(
            "Homing Rockets: +{} secondary rockets per pack.",
            pack.amount
        ),
    };
    UiTooltip::new(pack.name, body)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_shop_modal(
    commands: &mut Commands,
    active_tab: ShopTab,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    ammo: &AmmoStock,
    fleet_roster: &[FleetRosterEntry],
    live_supply: (usize, usize),
    can_switch_modulator: bool,
) {
    let title = format!(
        "STATION SHOP   |   Credits: {} C   |   Scrap: {}   |   Reactor: {:.0} / {:.0} MW",
        progression.credits,
        progression.scrap,
        loadout.stats.total_power_draw,
        loadout.max_power_capacity()
    );
    spawn_modal_shell(
        commands,
        ModalShellConfig::large(&title),
        |btns| {
            spawn_small_button(btns, "HANGAR [I]", UiAction::OpenHangar);
            spawn_small_button(btns, "CLOSE [ESC]", UiAction::CloseModal);
        },
        |root| {
            // Tabs row
            root.spawn(Node {
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|tabs| {
                let list = [
                    (
                        ShopTab::All,
                        "ALL",
                        "Browse all shop hardware, ships, fleet, and ammo.",
                    ),
                    (
                        ShopTab::Ships,
                        "SHIPS",
                        "Unlock and equip stronger Ship Hulls with more slots and perks.",
                    ),
                    (
                        ShopTab::Fleet,
                        "FLEET",
                        "Recruit Personal Fleet wingmen up to Command & Supply caps.",
                    ),
                    (
                        ShopTab::Systems,
                        "SYSTEMS",
                        "Permanent ship system upgrades and Auto-Rocket CPU.",
                    ),
                    (
                        ShopTab::Lasers,
                        "LASERS",
                        "Primary laser cannons and Weapon Emitters.",
                    ),
                    (
                        ShopTab::Shields,
                        "SHIELDS",
                        "Shield Generators and Shield Modulators.",
                    ),
                    (
                        ShopTab::Engines,
                        "ENGINES",
                        "Speed Generators that boost flagship thrust.",
                    ),
                    (
                        ShopTab::Reactors,
                        "REACTORS",
                        "Expand your Reactor MW capacity for heavier gear.",
                    ),
                    (
                        ShopTab::Ammo,
                        "AMMO",
                        "Stock up on elemental X1-X5 laser ammo and Homing Rockets.",
                    ),
                ];
                for (tab, label, tip) in list {
                    spawn_tab_pill_with_tooltip(
                        tabs,
                        label,
                        tab == active_tab,
                        UiAction::SelectShopTab(tab),
                        Some(UiTooltip::new(label, tip)),
                    );
                }
            });

            // Cards grid (scrollable for large Fleet rosters and 140-150% UI scale)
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
                                    ShopCardAction {
                                        label: &btn_label,
                                        style,
                                        highlight_border: is_active,
                                        action,
                                    },
                                    None,
                                );
                            }
                        }
                        ShopTab::Fleet => {
                            let used_cmd = fleet_roster_used_cmd(fleet_roster);
                            let max_cmd = loadout.command_capacity();
                            let (total_supply, global_supply_cap) = live_supply;
                            let fits_supply = total_supply < global_supply_cap;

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
                                        "COMMAND CAPACITY: {used_cmd} / {max_cmd} CMD   |   EMPIRE SUPPLY: {total_supply} / {global_supply_cap}   |   Escort Units: {}",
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
                                let can_recruit = fits_supply && fits_cmd && affordable;

                                let btn_label = if !fits_supply {
                                    format!("SUPPLY FULL ({total_supply}/{global_supply_cap})")
                                } else if !fits_cmd {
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
                                    ShopCardAction {
                                        label: &btn_label,
                                        style: btn_style,
                                        highlight_border: false,
                                        action: UiAction::RecruitFleetUnit(kind),
                                    },
                                    Some(UiTooltip::new(
                                        stats.display_name,
                                        tooltip_for_fleet_unit(kind),
                                    )),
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
                                    ShopCardAction {
                                        label: &btn_label,
                                        style,
                                        highlight_border: cur_tier >= MAX_SHIP_UPGRADE_TIER,
                                        action: UiAction::BuySystemUpgrade(kind),
                                    },
                                    None,
                                );
                            }

                            // Permanent one-time Auto-Rocket CPU tech module
                            let cpu_cost = auto_rocket_cpu_cost();
                            let cpu_installed = loadout.auto_rocket_cpu_unlocked;
                            let cpu_affordable = progression.credits >= cpu_cost.credits
                                && progression.scrap >= cpu_cost.scrap;
                            let (cpu_title, cpu_btn, cpu_style) = if cpu_installed {
                                (
                                    format!("{AUTO_ROCKET_CPU_NAME}   [INSTALLED]"),
                                    "INSTALLED".to_string(),
                                    UiButtonStyle::disabled(),
                                )
                            } else {
                                (
                                    AUTO_ROCKET_CPU_NAME.to_string(),
                                    format!(
                                        "BUY ({} C + {} Scrap)",
                                        format_credits_short(cpu_cost.credits),
                                        cpu_cost.scrap
                                    ),
                                    if cpu_affordable {
                                        UiButtonStyle::emerald()
                                    } else {
                                        UiButtonStyle::disabled()
                                    },
                                )
                            };
                            spawn_wide_shop_card(
                                grid,
                                &cpu_title,
                                AUTO_ROCKET_CPU_DESCRIPTION,
                                ShopCardAction {
                                    label: &cpu_btn,
                                    style: cpu_style,
                                    highlight_border: cpu_installed,
                                    action: UiAction::BuyAutoRocketCpu,
                                },
                                None,
                            );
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
                                    None,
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
                                    Some(ammo_pack_tooltip(pack)),
                                );
                            }
                        }
                        _ => {
                            if active_tab == ShopTab::Lasers {
                                spawn_section_header(
                                    grid,
                                    "WEAPON EMITTERS (Permanent Primary Firing Modes • Hot-Swap: [Q])",
                                );
                                for def in weapon_emitter_catalog() {
                                    let is_active = loadout.active_weapon_emitter == def.id;
                                    let unlocked = loadout.owns_weapon_emitter(def.id);
                                    let affordable = progression.credits >= def.price;
                                    let (btn_label, style, action) = if is_active {
                                        (
                                            "ACTIVE ✓".to_string(),
                                            UiButtonStyle::disabled(),
                                            UiAction::SelectWeaponEmitter(def.id),
                                        )
                                    } else if unlocked {
                                        (
                                            "SELECT".to_string(),
                                            UiButtonStyle::active(),
                                            UiAction::SelectWeaponEmitter(def.id),
                                        )
                                    } else if affordable {
                                        (
                                            format!("UNLOCK ({} C)", format_credits_short(def.price)),
                                            UiButtonStyle::emerald(),
                                            UiAction::BuyWeaponEmitter(def.id),
                                        )
                                    } else {
                                        (
                                            format!("{} C", format_credits_short(def.price)),
                                            UiButtonStyle::disabled(),
                                            UiAction::BuyWeaponEmitter(def.id),
                                        )
                                    };
                                    spawn_shop_card(
                                        grid,
                                        def.name,
                                        def.description,
                                        &btn_label,
                                        style,
                                        action,
                                        Some(UiTooltip::new(
                                            def.name,
                                            tooltip_for_weapon_emitter(def.id),
                                        )),
                                    );
                                }
                                spawn_section_header(
                                    grid,
                                    "LASER HARDPOINTS (Pure Primary Damage + Reactor MW)",
                                );
                            } else if active_tab == ShopTab::Shields {
                                let mod_hdr = if can_switch_modulator {
                                    "SHIELD MODULATORS (Permanent Shield Behaviors • Out-of-Combat Swap)"
                                } else {
                                    "SHIELD MODULATORS (Permanent Shield Behaviors • IN COMBAT — Swap Locked)"
                                };
                                spawn_section_header(grid, mod_hdr);
                                for def in shield_modulator_catalog() {
                                    let is_active = loadout.active_shield_modulator == def.id;
                                    let unlocked = loadout.owns_shield_modulator(def.id);
                                    let affordable = progression.credits >= def.price;
                                    let (btn_label, style, action) = if is_active {
                                        (
                                            "ACTIVE ✓".to_string(),
                                            UiButtonStyle::disabled(),
                                            UiAction::SelectShieldModulator(def.id),
                                        )
                                    } else if unlocked {
                                        if can_switch_modulator {
                                            (
                                                "SELECT".to_string(),
                                                UiButtonStyle::active(),
                                                UiAction::SelectShieldModulator(def.id),
                                            )
                                        } else {
                                            (
                                                "IN COMBAT".to_string(),
                                                UiButtonStyle::disabled(),
                                                UiAction::SelectShieldModulator(def.id),
                                            )
                                        }
                                    } else if affordable {
                                        (
                                            format!("UNLOCK ({} C)", format_credits_short(def.price)),
                                            UiButtonStyle::emerald(),
                                            UiAction::BuyShieldModulator(def.id),
                                        )
                                    } else {
                                        (
                                            format!("{} C", format_credits_short(def.price)),
                                            UiButtonStyle::disabled(),
                                            UiAction::BuyShieldModulator(def.id),
                                        )
                                    };
                                    spawn_shop_card(
                                        grid,
                                        def.name,
                                        def.description,
                                        &btn_label,
                                        style,
                                        action,
                                        Some(UiTooltip::new(
                                            def.name,
                                            tooltip_for_shield_modulator(def.id),
                                        )),
                                    );
                                }
                                spawn_section_header(
                                    grid,
                                    "SHIELD GENERATORS (Pure Shield Capacity + Reactor MW)",
                                );
                            }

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
                                    grid,
                                    &item.name,
                                    &stat_line,
                                    &btn_label,
                                    style,
                                    action,
                                    None,
                                );
                            }
                        }
                    });
        },
    );
}
