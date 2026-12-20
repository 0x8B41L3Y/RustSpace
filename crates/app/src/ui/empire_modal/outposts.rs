//! `OUTPOSTS & GARRISONS` tab for the Empire Command Dashboard.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use domain::economy::format_credits_short;
use domain::empire::DefenseRating;
use domain::sector::sector_definition;
use sim::{EmpireOverviewCache, FleetTransitRegistry};

use super::super::theme::{
    AMBER_BORDER, CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, UiButtonStyle,
};
use super::super::widgets::{
    spawn_label, spawn_small_button, spawn_styled_button_with, spawn_tab_pill,
};
use super::super::{UiAction, UiScrollable, UiState};

pub(super) fn spawn_outposts_tab(
    parent: &mut ChildSpawnerCommands,
    ui_state: &UiState,
    cache: &EmpireOverviewCache,
    transit: &FleetTransitRegistry,
) {
    parent
        .spawn((
            UiScrollable,
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                max_height: Val::Px(460.0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::right(Val::Px(4.0)),
                ..default()
            },
        ))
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
                    spawn_label(
                        card,
                        "No Mining Hubs constructed yet. Enter Tactical Command [TAB] in an open sector to establish your first outpost.",
                        12.0,
                        Color::srgb(0.72, 0.82, 0.90),
                    );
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
                    card.spawn(Node {
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|hdr| {
                        spawn_label(
                            hdr,
                            &format!(
                                "{}  •  HUB #{} (TIER {})",
                                sec_name.to_uppercase(),
                                outpost.hub_id,
                                outpost.tier
                            ),
                            12.5,
                            Color::srgb(0.92, 0.96, 1.0),
                        );

                        let badge_label = if outpost.under_attack {
                            format!(
                                "{} ({} RAIDERS)",
                                outpost.defense_rating.label(),
                                outpost.active_raiders
                            )
                        } else {
                            outpost.defense_rating.label().to_string()
                        };
                        spawn_label(hdr, &badge_label, 11.5, badge_color);
                    });

                    spawn_label(
                        card,
                        &format!(
                            "Hub HP: {hp_pct}%  •  Shield: {shd_pct}%  •  Lowest Bldg: {low_pct}%  •  Turrets: {}  •  Factories: {}  •  Garrison: {} ({}V / {}A / {}F)",
                            outpost.turret_count,
                            outpost.factory_count,
                            total_gar,
                            outpost.vanguards,
                            outpost.aegis_drones,
                            outpost.frigates
                        ),
                        11.0,
                        Color::srgb(0.78, 0.88, 0.95),
                    );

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
                            spawn_styled_button_with(
                                row,
                                &format!(
                                    "REPAIR OUTPOST ({} C + {} Scrap)",
                                    format_credits_short(outpost.repair_credits),
                                    outpost.repair_scrap
                                ),
                                UiButtonStyle::emerald(),
                                11.0,
                                UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                Some(Color::srgb(0.45, 1.0, 0.72)),
                                UiAction::RepairOutpost {
                                    sector: outpost.sector,
                                    hub_id: outpost.hub_id,
                                },
                            );
                        }
                    });

                    if is_redeploy_src {
                        let other_outposts: Vec<_> = cache
                            .outposts
                            .iter()
                            .filter(|o| !(o.sector == outpost.sector && o.hub_id == outpost.hub_id))
                            .collect();

                        if other_outposts.is_empty() {
                            spawn_label(
                                card,
                                "Build a second Mining Hub in any sector to redeploy troops between outposts.",
                                10.5,
                                Color::srgb(1.0, 0.82, 0.45),
                            );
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
                                spawn_label(
                                    dest_row,
                                    "DESTINATION:",
                                    10.5,
                                    Color::srgb(0.45, 0.96, 1.0),
                                );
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
                spawn_label(
                    feed,
                    &format!("ACTIVE HYPER-TRANSIT SQUADS ({})", transit.squads.len()),
                    11.5,
                    Color::srgb(0.45, 0.96, 1.0),
                );

                if transit.squads.is_empty() {
                    spawn_label(
                        feed,
                        "No squads currently in cross-sector transit.",
                        10.5,
                        Color::srgb(0.65, 0.74, 0.82),
                    );
                } else {
                    for squad in &transit.squads {
                        let from_name = sector_definition(squad.from_sector).name;
                        let to_name = sector_definition(squad.to_sector).name;
                        let hub_suffix = squad
                            .target_hub_id
                            .map_or(String::new(), |id| format!(" (Hub #{id})"));
                        spawn_label(
                            feed,
                            &format!(
                                "• {from_name} → {to_name}{hub_suffix}  •  {} ships  •  {:.1}s remaining",
                                squad.units.len(),
                                squad.remaining_secs.max(0.0)
                            ),
                            11.0,
                            Color::srgb(0.84, 0.94, 1.0),
                        );
                    }
                }
            });
        });
}
