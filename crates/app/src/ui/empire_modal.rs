//! Tabbed `[M]` Empire Command Dashboard Modal (`OUTPOSTS & GARRISONS` | `ECONOMY TELEMETRY`).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::economy::format_credits_short;
use domain::empire::{DefenseRating, SectorSweepSnapshot};
use domain::fleet::SectorSweepOrder;
use domain::sector::{SectorId, sector_definition};
use sim::{
    DefenseWaveState, EmpireOverviewCache, EmpireReserveState, FleetTransitRegistry, SectorRegistry,
};

use super::theme::{AMBER_BORDER, CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, UiButtonStyle};
use super::widgets::{
    ModalShellConfig, spawn_label, spawn_modal_shell, spawn_small_button, spawn_styled_button_with,
    spawn_tab_pill,
};
use super::{EmpireTab, UiAction, UiState};

pub(super) fn spawn_empire_modal(
    commands: &mut Commands,
    ui_state: &UiState,
    cache: &EmpireOverviewCache,
    transit: &FleetTransitRegistry,
    reserve_state: &EmpireReserveState,
    sector_registry: &SectorRegistry,
    defense_state: &DefenseWaveState,
) {
    spawn_modal_shell(
        commands,
        ModalShellConfig::medium("EMPIRE COMMAND DASHBOARD", 90.0, 880.0),
        |hdr| {
            spawn_small_button(hdr, "CLOSE [ESC / M]", UiAction::CloseModal);
        },
        |root| {
            // Persistent Empire Supply & Docked Reserves Header Summary Strip
            let eco = &cache.economy;
            let supply_cap = eco.global_supply_cap;
            let total_supply = eco
                .total_fleet_ships
                .saturating_add(reserve_state.pool.total());
            let supply_full = total_supply >= supply_cap;
            let globally_paused = reserve_state.shipyards_globally_paused;

            root.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::Wrap,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(12.0),
                    row_gap: Val::Px(6.0),
                    padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.2)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(CARD_BG),
                BorderColor::all(if supply_full || globally_paused {
                    AMBER_BORDER
                } else {
                    CYAN_BORDER
                }),
            ))
            .with_children(|strip| {
                spawn_label(
                    strip,
                    &format!("EMPIRE SUPPLY: {total_supply} / {supply_cap}"),
                    12.0,
                    if supply_full {
                        Color::srgb(1.0, 0.80, 0.25)
                    } else {
                        Color::srgb(0.45, 0.96, 0.72)
                    },
                );

                spawn_label(
                    strip,
                    &format!(
                        "DOCKED RESERVES: {}V / {}A / {}F",
                        reserve_state.pool.vanguards,
                        reserve_state.pool.aegis_drones,
                        reserve_state.pool.frigates
                    ),
                    12.0,
                    Color::srgb(0.45, 0.96, 1.0),
                );

                if defense_state.has_mastery() {
                    spawn_label(
                        strip,
                        "MASTERY: +15% TURRET/FLEET",
                        11.5,
                        Color::srgb(1.0, 0.86, 0.34),
                    );
                }

                let pause_style = if globally_paused {
                    UiButtonStyle::amber()
                } else {
                    UiButtonStyle::subtle()
                };
                let pause_label = if globally_paused {
                    "[RESUME ALL SHIPYARDS]"
                } else {
                    "[PAUSE ALL SHIPYARDS]"
                };
                spawn_styled_button_with(
                    strip,
                    pause_label,
                    pause_style,
                    11.0,
                    UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                    Some(if globally_paused {
                        Color::srgb(1.0, 0.92, 0.55)
                    } else {
                        Color::srgb(0.92, 0.96, 1.0)
                    }),
                    UiAction::ToggleGlobalShipyardPause,
                );
            });

            // Tab bar
            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|tabs| {
                spawn_tab_pill(
                    tabs,
                    "OUTPOSTS & GARRISONS",
                    ui_state.empire_tab == EmpireTab::Outposts,
                    UiAction::SelectEmpireTab(EmpireTab::Outposts),
                );
                spawn_tab_pill(
                    tabs,
                    "ECONOMY TELEMETRY",
                    ui_state.empire_tab == EmpireTab::Economy,
                    UiAction::SelectEmpireTab(EmpireTab::Economy),
                );
                spawn_tab_pill(
                    tabs,
                    "OPERATIONS",
                    ui_state.empire_tab == EmpireTab::Operations,
                    UiAction::SelectEmpireTab(EmpireTab::Operations),
                );
            });

            match ui_state.empire_tab {
                EmpireTab::Outposts => {
                    spawn_outposts_tab(root, ui_state, cache, transit);
                }
                EmpireTab::Economy => {
                    spawn_economy_tab(root, cache);
                }
                EmpireTab::Operations => {
                    spawn_operations_tab(root, cache, sector_registry);
                }
            }
        },
    );
}

fn spawn_outposts_tab(
    parent: &mut ChildSpawnerCommands,
    ui_state: &UiState,
    cache: &EmpireOverviewCache,
    transit: &FleetTransitRegistry,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            max_height: Val::Px(460.0),
            overflow: Overflow::scroll_y(),
            padding: UiRect::right(Val::Px(4.0)),
            ..default()
        })
        .with_children(|list| {
            if cache.outposts.is_empty() {
                list.spawn((
                    Node {
                        padding: UiRect::all(Val::Px(14.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(CARD_BG),
                    BorderColor::all(DIM_BORDER),
                ))
                .with_children(|card| {
                    card.spawn((
                        Text::new("No Mining Hubs constructed yet. Enter Tactical Command [TAB] in an open sector to establish your first outpost."),
                        TextFont {
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.72, 0.82, 0.90)),
                    ));
                });
            }

            for outpost in &cache.outposts {
                let sec_name = sector_definition(outpost.sector).name;
                let (badge_color, border_color) = match outpost.defense_rating {
                    DefenseRating::Fortified => {
                        (Color::srgb(0.32, 0.95, 0.62), EMERALD_BORDER)
                    }
                    DefenseRating::Moderate => (Color::srgb(0.45, 0.96, 1.0), CYAN_BORDER),
                    DefenseRating::Vulnerable => (Color::srgb(1.0, 0.80, 0.28), AMBER_BORDER),
                    DefenseRating::UnderAttack => (
                        Color::srgb(1.0, 0.34, 0.38),
                        Color::srgba(1.0, 0.28, 0.34, 0.95),
                    ),
                };

                let is_highlighted =
                    ui_state.empire_highlight_hub == Some((outpost.sector, outpost.hub_id));
                let card_border = if outpost.under_attack {
                    Color::srgba(1.0, 0.28, 0.34, 0.95)
                } else if is_highlighted {
                    Color::srgba(0.45, 0.96, 1.0, 0.95)
                } else {
                    border_color
                };

                let hp_pct = ((outpost.hp / outpost.max_hp.max(1.0)) * 100.0).round() as u32;
                let shd_pct = ((outpost.shield / outpost.max_shield.max(1.0)) * 100.0).round() as u32;
                let low_pct = (outpost.lowest_structure_hp_ratio * 100.0).round() as u32;
                let total_gar = outpost.vanguards + outpost.aegis_drones + outpost.frigates;

                let is_redeploy_src =
                    ui_state.empire_redeploy_source == Some((outpost.sector, outpost.hub_id));

                list.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(6.0),
                        padding: UiRect::all(Val::Px(10.0)),
                        border: UiRect::all(Val::Px(if is_highlighted || outpost.under_attack {
                            1.8
                        } else {
                            1.0
                        })),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(CARD_BG),
                    BorderColor::all(card_border),
                ))
                .with_children(|card| {
                    // Header row: Sector + Hub ID + Tier + Defense Badge
                    card.spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|hdr| {
                        hdr.spawn((
                            Text::new(format!(
                                "{}  •  HUB #{} (TIER {})",
                                sec_name.to_uppercase(),
                                outpost.hub_id,
                                outpost.tier
                            )),
                            TextFont {
                                font_size: FontSize::Px(12.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.92, 0.96, 1.0)),
                        ));

                        let badge_label = if outpost.under_attack {
                            format!(
                                "{} ({} RAIDERS)",
                                outpost.defense_rating.label(),
                                outpost.active_raiders
                            )
                        } else {
                            outpost.defense_rating.label().to_string()
                        };
                        hdr.spawn((
                            Text::new(badge_label),
                            TextFont {
                                font_size: FontSize::Px(11.5),
                                ..default()
                            },
                            TextColor(badge_color),
                        ));
                    });

                    // Health & Assets telemetry row
                    card.spawn((
                        Text::new(format!(
                            "Hub HP: {hp_pct}%  •  Shield: {shd_pct}%  •  Lowest Bldg: {low_pct}%  •  Turrets: {}  •  Factories: {}  •  Garrison: {} ({}V / {}A / {}F)",
                            outpost.turret_count,
                            outpost.factory_count,
                            total_gar,
                            outpost.vanguards,
                            outpost.aegis_drones,
                            outpost.frigates
                        )),
                        TextFont {
                            font_size: FontSize::Px(11.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.78, 0.88, 0.95)),
                    ));

                    // Redeploy & Reserve Deploy/Recall controls row
                    card.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(6.0),
                        row_gap: Val::Px(4.0),
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|row| {
                        let btn_label = if is_redeploy_src {
                            "CANCEL REDEPLOY"
                        } else {
                            "REDEPLOY FROM HERE"
                        };
                        spawn_small_button(
                            row,
                            btn_label,
                            UiAction::SelectRedeploySource {
                                sector: outpost.sector,
                                hub_id: outpost.hub_id,
                            },
                        );
                        spawn_small_button(
                            row,
                            "DEPLOY +5V",
                            UiAction::DeployReserveToOutpost {
                                sector: outpost.sector,
                                hub_id: outpost.hub_id,
                                vanguards: 5,
                                aegis_drones: 0,
                                frigates: 0,
                            },
                        );
                        spawn_small_button(
                            row,
                            "DEPLOY +2A",
                            UiAction::DeployReserveToOutpost {
                                sector: outpost.sector,
                                hub_id: outpost.hub_id,
                                vanguards: 0,
                                aegis_drones: 2,
                                frigates: 0,
                            },
                        );
                        spawn_small_button(
                            row,
                            "DEPLOY +2F",
                            UiAction::DeployReserveToOutpost {
                                sector: outpost.sector,
                                hub_id: outpost.hub_id,
                                vanguards: 0,
                                aegis_drones: 0,
                                frigates: 2,
                            },
                        );
                        spawn_small_button(
                            row,
                            "RECALL TO RESERVE",
                            UiAction::RecallOutpostToReserve {
                                sector: outpost.sector,
                                hub_id: outpost.hub_id,
                            },
                        );

                        if (outpost.lowest_structure_hp_ratio < 0.999
                            || outpost.hp < outpost.max_hp - 0.5)
                            && (outpost.repair_credits > 0 || outpost.repair_scrap > 0)
                        {
                            let repair_style = UiButtonStyle::emerald();
                            row.spawn((
                                UiButton,
                                Hovered::default(),
                                UiAction::RepairOutpost {
                                    sector: outpost.sector,
                                    hub_id: outpost.hub_id,
                                },
                                repair_style,
                                UiTransform::IDENTITY,
                                Node {
                                    padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(4.0)),
                                    ..default()
                                },
                                BackgroundColor(repair_style.normal_bg),
                                BorderColor::all(repair_style.normal_border),
                            ))
                            .with_children(|btn| {
                                btn.spawn((
                                    Pickable::IGNORE,
                                    Text::new(format!(
                                        "REPAIR OUTPOST ({} C + {} Scrap)",
                                        format_credits_short(outpost.repair_credits),
                                        outpost.repair_scrap
                                    )),
                                    TextFont {
                                        font_size: FontSize::Px(11.0),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.45, 1.0, 0.72)),
                                ));
                            });
                        }
                    });

                    if is_redeploy_src {
                        let other_outposts: Vec<_> = cache
                            .outposts
                            .iter()
                            .filter(|o| !(o.sector == outpost.sector && o.hub_id == outpost.hub_id))
                            .collect();

                        if other_outposts.is_empty() {
                            card.spawn((
                                Text::new("Build a second Mining Hub in any sector to redeploy troops between outposts."),
                                TextFont {
                                    font_size: FontSize::Px(10.5),
                                    ..default()
                                },
                                TextColor(Color::srgb(1.0, 0.82, 0.45)),
                            ));
                        } else {
                            let active_dest = ui_state
                                .empire_redeploy_dest
                                .filter(|&(ds, dh)| {
                                    other_outposts
                                        .iter()
                                        .any(|o| o.sector == ds && o.hub_id == dh)
                                })
                                .unwrap_or((other_outposts[0].sector, other_outposts[0].hub_id));

                            card.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                column_gap: Val::Px(6.0),
                                row_gap: Val::Px(4.0),
                                align_items: AlignItems::Center,
                                ..default()
                            })
                            .with_children(|dest_row| {
                                dest_row.spawn((
                                    Text::new("DESTINATION:"),
                                    TextFont {
                                        font_size: FontSize::Px(10.5),
                                        ..default()
                                    },
                                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                                ));
                                for dest in &other_outposts {
                                    let dname = sector_definition(dest.sector).name;
                                    let selected = active_dest == (dest.sector, dest.hub_id);
                                    spawn_tab_pill(
                                        dest_row,
                                        &format!("{dname} Hub #{}", dest.hub_id),
                                        selected,
                                        UiAction::SelectRedeployDest {
                                            sector: dest.sector,
                                            hub_id: dest.hub_id,
                                        },
                                    );
                                }
                            });

                            let (to_sector, to_hub_id) = active_dest;
                            card.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                column_gap: Val::Px(6.0),
                                row_gap: Val::Px(4.0),
                                ..default()
                            })
                            .with_children(|dispatch_row| {
                                spawn_small_button(
                                    dispatch_row,
                                    "SEND 5 VANGUARDS",
                                    UiAction::DispatchTroops {
                                        from_sector: outpost.sector,
                                        from_hub_id: outpost.hub_id,
                                        to_sector,
                                        to_hub_id,
                                        vanguards: 5,
                                        aegis_drones: 0,
                                        frigates: 0,
                                    },
                                );
                                spawn_small_button(
                                    dispatch_row,
                                    "SEND 2 AEGIS",
                                    UiAction::DispatchTroops {
                                        from_sector: outpost.sector,
                                        from_hub_id: outpost.hub_id,
                                        to_sector,
                                        to_hub_id,
                                        vanguards: 0,
                                        aegis_drones: 2,
                                        frigates: 0,
                                    },
                                );
                                spawn_small_button(
                                    dispatch_row,
                                    "SEND 2 FRIGATES",
                                    UiAction::DispatchTroops {
                                        from_sector: outpost.sector,
                                        from_hub_id: outpost.hub_id,
                                        to_sector,
                                        to_hub_id,
                                        vanguards: 0,
                                        aegis_drones: 0,
                                        frigates: 2,
                                    },
                                );
                                spawn_small_button(
                                    dispatch_row,
                                    "SEND HALF",
                                    UiAction::DispatchTroops {
                                        from_sector: outpost.sector,
                                        from_hub_id: outpost.hub_id,
                                        to_sector,
                                        to_hub_id,
                                        vanguards: outpost.vanguards.div_ceil(2),
                                        aegis_drones: outpost.aegis_drones.div_ceil(2),
                                        frigates: outpost.frigates.div_ceil(2),
                                    },
                                );
                                spawn_small_button(
                                    dispatch_row,
                                    "SEND ALL",
                                    UiAction::DispatchTroops {
                                        from_sector: outpost.sector,
                                        from_hub_id: outpost.hub_id,
                                        to_sector,
                                        to_hub_id,
                                        vanguards: outpost.vanguards,
                                        aegis_drones: outpost.aegis_drones,
                                        frigates: outpost.frigates,
                                    },
                                );
                            });
                        }
                    }
                });
            }

            // Active Hyper-Transit Feed
            list.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(10.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(CARD_BG),
                BorderColor::all(CYAN_BORDER),
            ))
            .with_children(|feed| {
                feed.spawn((
                    Text::new(format!(
                        "ACTIVE HYPER-TRANSIT SQUADS ({})",
                        transit.squads.len()
                    )),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));

                if transit.squads.is_empty() {
                    feed.spawn((
                        Text::new("No squads currently in cross-sector transit."),
                        TextFont {
                            font_size: FontSize::Px(10.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.65, 0.74, 0.82)),
                    ));
                } else {
                    for squad in &transit.squads {
                        let from_name = sector_definition(squad.from_sector).name;
                        let to_name = sector_definition(squad.to_sector).name;
                        let hub_suffix = squad
                            .target_hub_id
                            .map_or(String::new(), |id| format!(" (Hub #{id})"));
                        feed.spawn((
                            Text::new(format!(
                                "• {from_name} → {to_name}{hub_suffix}  •  {} ships  •  {:.1}s remaining",
                                squad.units.len(),
                                squad.remaining_secs.max(0.0)
                            )),
                            TextFont {
                                font_size: FontSize::Px(11.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.84, 0.94, 1.0)),
                        ));
                    }
                }
            });
        });
}

fn spawn_economy_tab(parent: &mut ChildSpawnerCommands, cache: &EmpireOverviewCache) {
    let eco = &cache.economy;
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(10.0),
            ..default()
        })
        .with_children(|col| {
            // Card 1: Ore Balance
            col.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(1.2)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(CARD_BG),
                BorderColor::all(if eco.has_ore_bottleneck {
                    AMBER_BORDER
                } else {
                    EMERALD_BORDER
                }),
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new("ORE SUPPLY & DEMAND"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.88, 0.35)),
                ));

                let net_sign = if eco.net_ore_per_min >= 0.0 { "+" } else { "" };
                card.spawn((
                    Text::new(format!(
                        "Produced: +{:.0} / min   •   Factory Demand: -{:.0} / min   •   Net: {net_sign}{:.0} / min",
                        eco.ore_produced_per_min, eco.ore_consumed_per_min, eco.net_ore_per_min
                    )),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(if eco.has_ore_bottleneck {
                        Color::srgb(1.0, 0.72, 0.30)
                    } else {
                        Color::srgb(0.45, 0.96, 0.68)
                    }),
                ));

                if eco.has_ore_bottleneck {
                    card.spawn((
                        Text::new("⚠ ORE BOTTLENECK — BUILD OR UPGRADE MINING HUBS"),
                        TextFont {
                            font_size: FontSize::Px(11.5),
                            ..default()
                        },
                        TextColor(Color::srgb(1.0, 0.80, 0.25)),
                    ));
                }
            });

            // Card 2: Industrial Output
            col.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(CARD_BG),
                BorderColor::all(CYAN_BORDER),
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new("INDUSTRIAL OUTPUT"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));
                card.spawn((
                    Text::new(format!(
                        "Credits: +{:.0} / min   •   Scrap: +{:.0} / min   •   Active Shipyards: {}",
                        eco.credits_per_min, eco.scrap_per_min, eco.active_shipyards
                    )),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.84, 0.94, 1.0)),
                ));

                let ammo_summary = if eco.ammo_per_min.is_empty() {
                    "Munitions Forges: None active".to_string()
                } else {
                    let parts: Vec<String> = eco
                        .ammo_per_min
                        .iter()
                        .map(|(recipe, rate)| format!("{}: +{:.0}/min", recipe.short_label(), rate))
                        .collect();
                    format!("Munitions Output: {}", parts.join("  •  "))
                };
                card.spawn((
                    Text::new(ammo_summary),
                    TextFont {
                        font_size: FontSize::Px(11.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.72, 0.88, 0.96)),
                ));
            });

            // Card 3: Empire Asset Totals
            col.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(CARD_BG),
                BorderColor::all(DIM_BORDER),
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new("EMPIRE TOTALS"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.84, 0.94, 1.0)),
                ));
                card.spawn((
                    Text::new(format!(
                        "Mining Hubs: {}   •   Defense Turrets: {}   •   Factories: {}   •   Total Fleet Ships: {}   •   In Transit: {}",
                        eco.total_hubs,
                        eco.total_turrets,
                        eco.total_factories,
                        eco.total_fleet_ships,
                        eco.ships_in_transit
                    )),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.78, 0.88, 0.95)),
                ));
            });
        });
}

fn spawn_operations_tab(
    parent: &mut ChildSpawnerCommands,
    cache: &EmpireOverviewCache,
    sector_registry: &SectorRegistry,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(10.0),
            max_height: Val::Px(460.0),
            overflow: Overflow::scroll_y(),
            padding: UiRect::right(Val::Px(4.0)),
            ..default()
        })
        .with_children(|col| {
            for sector in [
                SectorId::FrontierBay,
                SectorId::AmberBelt,
                SectorId::CrimsonRift,
            ] {
                let mut snap = cache
                    .sweep_snapshots
                    .iter()
                    .find(|s| s.sector == sector)
                    .copied()
                    .unwrap_or(SectorSweepSnapshot {
                        sector,
                        order: SectorSweepOrder::default(),
                        live_vanguards: 0,
                        live_aegis: 0,
                        live_frigates: 0,
                    });
                if let Some(live_data) = sector_registry.sectors.get(&sector) {
                    snap.order = live_data.sweep_order;
                }

                let sec_name = sector_definition(sector).name;
                let live_total = snap.live_total();
                let target_total = snap.order.target_total();
                let is_active = snap.order.enabled || live_total > 0;
                let auto_on = snap.order.auto_reinforce;

                col.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(6.0),
                        padding: UiRect::all(Val::Px(12.0)),
                        border: UiRect::all(Val::Px(if is_active { 1.5 } else { 1.0 })),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(CARD_BG),
                    BorderColor::all(if is_active { CYAN_BORDER } else { DIM_BORDER }),
                ))
                .with_children(|card| {
                    // Header row: Sector name + Sweep status
                    card.spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|hdr| {
                        hdr.spawn((
                            Text::new(format!(
                                "SECTOR {}: {}",
                                sector.number(),
                                sec_name.to_uppercase()
                            )),
                            TextFont {
                                font_size: FontSize::Px(13.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.92, 0.96, 1.0)),
                        ));

                        let status_text = if is_active {
                            format!("ACTIVE SWEEP: {live_total} / {target_total}")
                        } else {
                            "NO ACTIVE OPERATION".to_string()
                        };
                        hdr.spawn((
                            Text::new(status_text),
                            TextFont {
                                font_size: FontSize::Px(11.5),
                                ..default()
                            },
                            TextColor(if is_active {
                                Color::srgb(0.45, 0.96, 1.0)
                            } else {
                                Color::srgb(0.65, 0.74, 0.82)
                            }),
                        ));
                    });

                    // Breakdown row
                    card.spawn((
                        Text::new(format!(
                            "Active Task Force: {}V / {}A / {}F   •   Target: {}V / {}A / {}F",
                            snap.live_vanguards,
                            snap.live_aegis,
                            snap.live_frigates,
                            snap.order.target_vanguards,
                            snap.order.target_aegis,
                            snap.order.target_frigates,
                        )),
                        TextFont {
                            font_size: FontSize::Px(11.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.78, 0.88, 0.95)),
                    ));

                    // Controls row: DEPLOY 15 / 30 / 50, Auto-Reinforce Checkbox, Recall Sweep
                    card.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(6.0),
                        row_gap: Val::Px(6.0),
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|row| {
                        for desired in [15u32, 30, 50] {
                            spawn_small_button(
                                row,
                                &format!("DEPLOY {desired}"),
                                UiAction::LaunchSectorSweep {
                                    sector,
                                    desired_total: desired,
                                },
                            );
                        }

                        let chk_style = if auto_on {
                            UiButtonStyle::emerald()
                        } else {
                            UiButtonStyle::subtle()
                        };
                        let chk_label = if auto_on {
                            "[✓] AUTO-REINFORCE AT 50%"
                        } else {
                            "[ ] AUTO-REINFORCE AT 50%"
                        };
                        spawn_styled_button_with(
                            row,
                            chk_label,
                            chk_style,
                            11.0,
                            UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                            Some(if auto_on {
                                Color::srgb(0.45, 0.98, 0.70)
                            } else {
                                Color::srgb(0.84, 0.90, 0.96)
                            }),
                            UiAction::ToggleSectorAutoReinforce {
                                sector,
                                auto_reinforce: !auto_on,
                            },
                        );

                        if is_active {
                            spawn_small_button(
                                row,
                                "[RECALL SWEEP TO RESERVE]",
                                UiAction::CancelSectorSweep {
                                    sector,
                                    recall_to_reserve: true,
                                },
                            );
                        }
                    });
                });
            }
        });
}
