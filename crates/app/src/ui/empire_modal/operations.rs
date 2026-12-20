//! `OPERATIONS` tab for Sector Sweep task forces, Territorial Conquest status, and Replay Sieges.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use domain::empire::SectorSweepSnapshot;
use domain::fleet::SectorSweepOrder;
use domain::sector::{SectorId, sector_definition};
use domain::stronghold::{sector_is_conquerable, stronghold_profile};
use sim::{ConquestState, EmpireOverviewCache, SectorRegistry};

use super::super::theme::{
    AMBER_BORDER, CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, UiButtonStyle,
};
use super::super::widgets::{spawn_label, spawn_small_button, spawn_styled_button_with};
use super::super::{UiAction, UiScrollable};

pub(super) fn spawn_operations_tab(
    parent: &mut ChildSpawnerCommands,
    cache: &EmpireOverviewCache,
    sector_registry: &SectorRegistry,
    conquest_state: &ConquestState,
    live_siege_sector: Option<SectorId>,
) {
    parent
        .spawn((
            UiScrollable,
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                max_height: Val::Px(460.0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::right(Val::Px(4.0)),
                ..default()
            },
        ))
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

                let is_conquerable = sector_is_conquerable(sector);
                let is_liberated = conquest_state.is_liberated(sector);
                let siege_in_progress = is_conquerable
                    && (live_siege_sector == Some(sector)
                        || conquest_state.is_replay_active(sector)
                        || conquest_state
                            .active_stronghold_boss
                            .is_some_and(|b| b.sector == sector));

                let card_border = if is_liberated && !siege_in_progress {
                    EMERALD_BORDER
                } else if is_active || siege_in_progress {
                    CYAN_BORDER
                } else if is_conquerable {
                    AMBER_BORDER
                } else {
                    DIM_BORDER
                };

                col.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(6.0),
                        padding: UiRect::all(Val::Px(12.0)),
                        border: UiRect::all(Val::Px(if is_active || is_liberated { 1.5 } else { 1.0 })),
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
                            &format!("SECTOR {}: {}", sector.number(), sec_name.to_uppercase()),
                            13.0,
                            Color::srgb(0.92, 0.96, 1.0),
                        );

                        if is_conquerable {
                            let (conq_text, conq_color) = if siege_in_progress {
                                ("SIEGE IN PROGRESS", Color::srgb(1.0, 0.80, 0.28))
                            } else if is_liberated {
                                (
                                    "LIBERATED ✓ — RAIDS SUPPRESSED",
                                    Color::srgb(0.38, 0.98, 0.65),
                                )
                            } else {
                                ("HOSTILE STRONGHOLD", Color::srgb(1.0, 0.36, 0.42))
                            };
                            spawn_label(hdr, conq_text, 11.5, conq_color);
                        } else {
                            let status_text = if is_active {
                                format!("ACTIVE SWEEP: {live_total} / {target_total}")
                            } else {
                                "SAFE HOME SECTOR".to_string()
                            };
                            spawn_label(
                                hdr,
                                &status_text,
                                11.5,
                                if is_active {
                                    Color::srgb(0.45, 0.96, 1.0)
                                } else {
                                    Color::srgb(0.65, 0.74, 0.82)
                                },
                            );
                        }
                    });

                    if let Some(prof) = stronghold_profile(sector) {
                        let mining_pct =
                            (domain::stronghold::STRONGHOLD_MINING_BONUS * 100.0).round() as u32;
                        let overclock_pct =
                            (domain::stronghold::CONQUEROR_WEAPON_DAMAGE_BONUS * 100.0).round()
                                as u32;
                        let supply_bonus = domain::fleet::SUPPLY_CAP_PER_STRONGHOLD;
                        let extra = if sector == SectorId::CrimsonRift {
                            format!(" • +{overclock_pct}% Flagship DMG")
                        } else {
                            String::new()
                        };
                        let stronghold_line = if is_liberated {
                            format!(
                                "{} Cleared — Active: +{supply_bonus} Supply Cap • Raids Suppressed • +{mining_pct}% Sector Ore{extra}",
                                prof.name
                            )
                        } else {
                            format!(
                                "Stronghold: {} — Liberation grants +{supply_bonus} Supply Cap • Raid Immunity • +{mining_pct}% Ore{extra}",
                                prof.name
                            )
                        };
                        spawn_label(
                            card,
                            &stronghold_line,
                            11.0,
                            if is_liberated {
                                Color::srgb(0.45, 0.96, 0.72)
                            } else {
                                Color::srgb(1.0, 0.72, 0.42)
                            },
                        );
                    }

                    let sweep_badge = if is_active {
                        format!("Active Sweep: {live_total}/{target_total}")
                    } else {
                        "No Active Sweep".to_string()
                    };
                    spawn_label(
                        card,
                        &format!(
                            "{sweep_badge}  •  Task Force: {}V / {}A / {}F   •   Target: {}V / {}A / {}F",
                            snap.live_vanguards,
                            snap.live_aegis,
                            snap.live_frigates,
                            snap.order.target_vanguards,
                            snap.order.target_aegis,
                            snap.order.target_frigates,
                        ),
                        11.0,
                        Color::srgb(0.78, 0.88, 0.95),
                    );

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

                        if is_conquerable && is_liberated && !siege_in_progress {
                            spawn_styled_button_with(
                                row,
                                "[REPLAY SIEGE]",
                                UiButtonStyle::amber(),
                                11.0,
                                UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                Some(Color::srgb(1.0, 0.90, 0.45)),
                                UiAction::LaunchReplaySiege(sector),
                            );
                        }
                    });
                });
            }
        });
}
