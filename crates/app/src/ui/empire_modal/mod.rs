//! Tabbed `[M]` Empire Command Dashboard Modal (`OUTPOSTS & GARRISONS` | `ECONOMY TELEMETRY` | `OPERATIONS`).

mod economy;
mod operations;
mod outposts;

use bevy::prelude::*;
use domain::sector::SectorId;
use domain::stronghold::CONQUERABLE_SECTORS;
use sim::{
    ConquestState, DefenseWaveState, EmpireOverviewCache, EmpireReserveState, FleetTransitRegistry,
    SectorRegistry,
};

use super::theme::{AMBER_BORDER, CARD_BG, CYAN_BORDER, UiButtonStyle};
use super::widgets::{
    ModalShellConfig, spawn_label, spawn_modal_shell, spawn_small_button, spawn_styled_button_with,
    spawn_tab_pill,
};
use super::{EmpireTab, UiAction, UiState};

pub(in super::super) struct EmpireModalData<'a> {
    pub ui_state: &'a UiState,
    pub cache: &'a EmpireOverviewCache,
    pub transit: &'a FleetTransitRegistry,
    pub reserve_state: &'a EmpireReserveState,
    pub sector_registry: &'a SectorRegistry,
    pub defense_state: &'a DefenseWaveState,
    pub conquest_state: &'a ConquestState,
    pub live_siege_sector: Option<SectorId>,
}

pub(in super::super) fn spawn_empire_modal(commands: &mut Commands, data: &EmpireModalData<'_>) {
    let EmpireModalData {
        ui_state,
        cache,
        transit,
        reserve_state,
        sector_registry,
        defense_state,
        conquest_state,
        live_siege_sector,
    } = *data;
    spawn_modal_shell(
        commands,
        ModalShellConfig::medium("EMPIRE COMMAND DASHBOARD", 90.0, 880.0),
        |hdr| {
            spawn_small_button(hdr, "CLOSE [ESC / M]", UiAction::CloseModal);
        },
        |root| {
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

                let lib_count = conquest_state.liberated_count();
                let total_conq = CONQUERABLE_SECTORS.len();
                spawn_label(
                    strip,
                    &format!("LIBERATED: {lib_count}/{total_conq}"),
                    11.5,
                    if lib_count == total_conq {
                        Color::srgb(0.38, 0.98, 0.65)
                    } else if lib_count > 0 {
                        Color::srgb(0.45, 0.96, 1.0)
                    } else {
                        Color::srgb(0.75, 0.82, 0.90)
                    },
                );

                if conquest_state.has_conqueror_overclock() {
                    let overclock_pct =
                        (domain::stronghold::CONQUEROR_WEAPON_DAMAGE_BONUS * 100.0).round() as u32;
                    spawn_label(
                        strip,
                        &format!("OVERCLOCK: +{overclock_pct}% PRIMARY DMG"),
                        11.5,
                        Color::srgb(1.0, 0.62, 0.35),
                    );
                }

                if defense_state.has_mastery() {
                    let mastery_pct =
                        (domain::defense::GALAXY_GATE_MASTERY_BONUS * 100.0).round() as u32;
                    spawn_label(
                        strip,
                        &format!("MASTERY: +{mastery_pct}% TURRET/FLEET"),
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
                    outposts::spawn_outposts_tab(root, ui_state, cache, transit);
                }
                EmpireTab::Economy => {
                    economy::spawn_economy_tab(root, cache, conquest_state);
                }
                EmpireTab::Operations => {
                    operations::spawn_operations_tab(
                        root,
                        cache,
                        sector_registry,
                        conquest_state,
                        live_siege_sector,
                    );
                }
            }
        },
    );
}
