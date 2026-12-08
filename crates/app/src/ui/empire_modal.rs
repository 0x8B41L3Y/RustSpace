//! Tabbed `[M]` Empire Command Dashboard Modal (`OUTPOSTS & GARRISONS` | `ECONOMY TELEMETRY`).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::empire::DefenseRating;
use domain::sector::sector_definition;
use sim::{EmpireOverviewCache, FleetTransitRegistry};

use super::theme::{
    AMBER_BORDER, BACKDROP_BG, CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, MODAL_BG,
    UiButtonStyle, active_glow_shadow, modal_shadow,
};
use super::{EmpireTab, ModalRoot, UiAction, UiState, spawn_small_button};

pub(super) fn spawn_empire_modal(
    commands: &mut Commands,
    ui_state: &UiState,
    cache: &EmpireOverviewCache,
    transit: &FleetTransitRegistry,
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
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            BackgroundColor(BACKDROP_BG),
            GlobalZIndex(20),
        ))
        .with_children(|backdrop| {
            backdrop
                .spawn((
                    Node {
                        width: Val::Percent(90.0),
                        max_width: Val::Px(880.0),
                        max_height: Val::Percent(92.0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(18.0)),
                        row_gap: Val::Px(12.0),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(MODAL_BG),
                    BorderColor::all(CYAN_BORDER),
                    modal_shadow(),
                ))
                .with_children(|root| {
                    // Header bar
                    root.spawn((
                        Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::bottom(Val::Px(10.0)),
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
                            Text::new("EMPIRE COMMAND DASHBOARD"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.45, 0.96, 1.0)),
                        ));

                        spawn_small_button(hdr, "CLOSE [ESC / M]", UiAction::CloseModal);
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
                    });

                    match ui_state.empire_tab {
                        EmpireTab::Outposts => {
                            spawn_outposts_tab(root, ui_state, cache, transit);
                        }
                        EmpireTab::Economy => {
                            spawn_economy_tab(root, cache);
                        }
                    }
                });
        });
}

fn spawn_tab_pill(parent: &mut ChildSpawnerCommands, label: &str, active: bool, action: UiAction) {
    let style = if active {
        UiButtonStyle::primary()
    } else {
        UiButtonStyle::subtle()
    };
    let mut cmd = parent.spawn((
        UiButton,
        Hovered::default(),
        action,
        style,
        UiTransform::IDENTITY,
        Node {
            padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.2)),
            border_radius: BorderRadius::all(Val::Px(5.0)),
            ..default()
        },
        BackgroundColor(style.normal_bg),
        BorderColor::all(style.normal_border),
    ));
    if active {
        cmd.insert(active_glow_shadow(Color::srgba(0.25, 0.85, 1.0, 0.45)));
    }
    cmd.with_children(|btn| {
        btn.spawn((
            Pickable::IGNORE,
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(12.0),
                ..default()
            },
            TextColor(if active {
                Color::srgb(0.45, 0.96, 1.0)
            } else {
                Color::srgb(0.78, 0.86, 0.94)
            }),
        ));
    });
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

                    // Redeploy controls row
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
