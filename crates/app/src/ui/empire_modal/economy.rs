//! `ECONOMY TELEMETRY` tab for the Empire Command Dashboard.

use bevy::prelude::*;
use sim::{ConquestState, EmpireOverviewCache};

use super::super::theme::{AMBER_BORDER, CARD_BG, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER};
use super::super::widgets::spawn_label;

pub(super) fn spawn_economy_tab(
    parent: &mut ChildSpawnerCommands,
    cache: &EmpireOverviewCache,
    conquest_state: &ConquestState,
) {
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
                spawn_label(
                    card,
                    "ORE SUPPLY & DEMAND",
                    12.5,
                    Color::srgb(1.0, 0.88, 0.35),
                );

                let net_sign = if eco.net_ore_per_min >= 0.0 { "+" } else { "" };
                spawn_label(
                    card,
                    &format!(
                        "Produced: +{:.0} / min   •   Factory Demand: -{:.0} / min   •   Net: {net_sign}{:.0} / min",
                        eco.ore_produced_per_min, eco.ore_consumed_per_min, eco.net_ore_per_min
                    ),
                    12.0,
                    if eco.has_ore_bottleneck {
                        Color::srgb(1.0, 0.72, 0.30)
                    } else {
                        Color::srgb(0.45, 0.96, 0.68)
                    },
                );

                if eco.has_ore_bottleneck {
                    spawn_label(
                        card,
                        "⚠ ORE BOTTLENECK — BUILD OR UPGRADE MINING HUBS",
                        11.5,
                        Color::srgb(1.0, 0.80, 0.25),
                    );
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
                spawn_label(
                    card,
                    "INDUSTRIAL OUTPUT",
                    12.5,
                    Color::srgb(0.45, 0.96, 1.0),
                );
                spawn_label(
                    card,
                    &format!(
                        "Credits: +{:.0} / min   •   Scrap: +{:.0} / min   •   Active Shipyards: {}",
                        eco.credits_per_min, eco.scrap_per_min, eco.active_shipyards
                    ),
                    11.5,
                    Color::srgb(0.84, 0.94, 1.0),
                );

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
                spawn_label(card, &ammo_summary, 11.0, Color::srgb(0.72, 0.88, 0.96));
            });

            // Card 3: Empire Asset Totals & Conquest Bonuses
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
                spawn_label(
                    card,
                    "EMPIRE TOTALS & CONQUEST BONUSES",
                    12.5,
                    Color::srgb(0.84, 0.94, 1.0),
                );
                spawn_label(
                    card,
                    &format!(
                        "Mining Hubs: {}   •   Defense Turrets: {}   •   Factories: {}   •   Total Fleet Ships: {}   •   In Transit: {}",
                        eco.total_hubs,
                        eco.total_turrets,
                        eco.total_factories,
                        eco.total_fleet_ships,
                        eco.ships_in_transit
                    ),
                    11.5,
                    Color::srgb(0.78, 0.88, 0.95),
                );

                let mining_pct = (domain::stronghold::STRONGHOLD_MINING_BONUS * 100.0).round() as u32;
                let overclock_pct =
                    (domain::stronghold::CONQUEROR_WEAPON_DAMAGE_BONUS * 100.0).round() as u32;
                let per_stronghold_supply = domain::fleet::SUPPLY_CAP_PER_STRONGHOLD;
                let bonus_line = if conquest_state.liberated_count() == 0 {
                    format!(
                        "Conquest Bonuses: None yet — destroy sector Alien Strongholds to unlock +{per_stronghold_supply} Supply Cap, Raid Suppression & Mining/Weapon Buffs."
                    )
                } else {
                    let supply_bonus = conquest_state.liberated_count() * per_stronghold_supply;
                    let overclock = if conquest_state.has_conqueror_overclock() {
                        format!("  •  +{overclock_pct}% Flagship Primary DMG")
                    } else {
                        String::new()
                    };
                    format!(
                        "Active Conquest Bonuses: +{supply_bonus} Supply Cap  •  +{mining_pct}% Mining Ore in Liberated Sectors  •  Raids Suppressed{overclock}"
                    )
                };
                spawn_label(card, &bonus_line, 11.0, Color::srgb(0.45, 0.96, 0.72));
            });
        });
}
