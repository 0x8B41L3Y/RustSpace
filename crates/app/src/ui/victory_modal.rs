//! Galaxy Defense Gate Victory modal (`GALAXY DEFENSE GATE CLEARED!`) offering
//! `EXTRACT WITH REWARDS` vs `CONTINUE ENDLESS` after defeating Wave 10's Warden Boss.

use bevy::prelude::*;
use domain::economy::format_credits_short;
use sim::DefenseGateVictoryMessage;

use super::UiAction;
use super::theme::{AMBER_BORDER, EMERALD_BORDER, UiButtonStyle};
use super::widgets::{
    ModalShellConfig, spawn_card, spawn_label, spawn_modal_shell, spawn_stat_row,
    spawn_styled_button_with,
};

pub(super) fn spawn_defense_victory_modal(
    commands: &mut Commands,
    summary: &DefenseGateVictoryMessage,
) {
    spawn_modal_shell(
        commands,
        ModalShellConfig::medium("GALAXY DEFENSE GATE CLEARED!", 74.0, 620.0),
        |_| {},
        |root| {
            let core_pct = (summary.core_hp_ratio * 100.0).round().clamp(0.0, 100.0);
            spawn_label(
                root,
                &format!(
                    "FINAL WAVE 10 DEFEATED  •  WARP CORE INTEGRITY: {core_pct:.0}%  •  TOTAL GATE CLEARS: {}",
                    summary.total_clears
                ),
                12.5,
                Color::srgb(0.84, 0.94, 1.0),
            );

            spawn_card(
                root,
                Val::Percent(100.0),
                12.0,
                6.0,
                EMERALD_BORDER,
                |card| {
                    spawn_label(
                        card,
                        "GATE CLEAR BONUS PAYOUT",
                        12.0,
                        Color::srgb(0.42, 0.98, 0.68),
                    );
                    spawn_stat_row(
                        card,
                        "Credits Awarded",
                        &format!("+{} C", format_credits_short(summary.credits)),
                        Color::srgb(1.0, 0.88, 0.35),
                    );
                    spawn_stat_row(
                        card,
                        "Alloy Scrap",
                        &format!("+{}", summary.scrap),
                        Color::srgb(0.65, 0.95, 1.0),
                    );
                    spawn_stat_row(
                        card,
                        "Refined Ore",
                        &format!("+{}", summary.ore),
                        Color::srgb(1.0, 0.72, 0.35),
                    );
                    spawn_stat_row(
                        card,
                        "Homing Rockets",
                        &format!("+{}", summary.rockets),
                        Color::srgb(0.95, 0.62, 0.35),
                    );
                },
            );

            spawn_card(root, Val::Percent(100.0), 12.0, 5.0, AMBER_BORDER, |card| {
                let mastery_pct =
                    (domain::defense::GALAXY_GATE_MASTERY_BONUS * 100.0).round() as u32;
                if summary.first_time_mastery {
                    spawn_label(
                        card,
                        "NEW PERMANENT UNLOCK: GALAXY GATE MASTERY!",
                        13.0,
                        Color::srgb(1.0, 0.88, 0.32),
                    );
                    spawn_label(
                        card,
                        &format!(
                            "+{mastery_pct}% Defense Turret Damage & Shield (Defense Gate & Outposts)\n+{mastery_pct}% Allied Fleet Unit Damage (Active & Off-Screen Combat)"
                        ),
                        11.5,
                        Color::srgb(0.88, 0.96, 1.0),
                    );
                } else {
                    spawn_label(
                        card,
                        "GALAXY GATE MASTERY: UNLOCKED ✓",
                        12.5,
                        Color::srgb(0.45, 0.98, 0.68),
                    );
                    spawn_label(
                        card,
                        &format!(
                            "+{mastery_pct}% Turret DMG/Shield & +{mastery_pct}% Allied Fleet DMG permanently active."
                        ),
                        11.5,
                        Color::srgb(0.82, 0.92, 0.98),
                    );
                }
            });

            root.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(12.0),
                padding: UiRect::top(Val::Px(4.0)),
                ..default()
            })
            .with_children(|row| {
                spawn_styled_button_with(
                    row,
                    "EXTRACT WITH REWARDS",
                    UiButtonStyle::primary(),
                    12.5,
                    UiRect::axes(Val::Px(16.0), Val::Px(9.0)),
                    Some(Color::srgb(0.45, 0.98, 1.0)),
                    UiAction::ExtractDefenseGate,
                );
                spawn_styled_button_with(
                    row,
                    "CONTINUE ENDLESS (WAVE 11+)",
                    UiButtonStyle::amber(),
                    12.5,
                    UiRect::axes(Val::Px(16.0), Val::Px(9.0)),
                    Some(Color::srgb(1.0, 0.88, 0.35)),
                    UiAction::ContinueDefenseEndless,
                );
            });
        },
    );
}
