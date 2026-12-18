//! `QUESTS` tab content: pagination, bulk Claim All, and 5-per-page quest cards.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::ScrollPosition;
use domain::guide::quest_tip;
use domain::quests::{QuestReward, QuestStateData, quest_definition};

use super::super::UiScrollable;
use super::super::theme::{AMBER_BORDER, CYAN_BORDER, DIM_BORDER, EMERALD_BORDER, UiButtonStyle};
use super::super::widgets::{spawn_card, spawn_label, spawn_small_button, spawn_styled_button};
use super::UiAction;

const TEXT_PRIMARY: Color = Color::srgb(0.95, 0.96, 1.0);
const TEXT_SECONDARY: Color = Color::srgb(0.78, 0.85, 0.94);
const TEXT_DIM: Color = Color::srgb(0.55, 0.62, 0.72);

fn format_reward(reward: &QuestReward) -> String {
    let mut parts: Vec<String> = Vec::new();
    if reward.credits > 0 {
        parts.push(format!("+{} C", reward.credits));
    }
    if reward.scrap > 0 {
        parts.push(format!("+{} Scrap", reward.scrap));
    }
    if reward.ore > 0 {
        parts.push(format!("+{} Ore", reward.ore));
    }
    if reward.rockets > 0 {
        parts.push(format!("+{} Rockets", reward.rockets));
    }
    if let Some((ammo_type, amount)) = reward.ammo {
        parts.push(format!("+{amount} {ammo_type:?}"));
    }
    if parts.is_empty() {
        "No reward".to_string()
    } else {
        parts.join("  |  ")
    }
}

pub(super) fn spawn_quests_tab(
    parent: &mut ChildSpawnerCommands,
    page_index: usize,
    quest_data: &QuestStateData,
) {
    let (page_ids, clamped_page, total_pages) = quest_data.page_slice(page_index);
    let ready_count = quest_data.ready_to_claim_count();

    // Pagination + Claim All bar
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: Val::Px(12.0),
            ..default()
        })
        .with_children(|bar| {
            bar.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|pager| {
                spawn_styled_button(
                    pager,
                    "< PREV",
                    if clamped_page > 0 {
                        UiButtonStyle::primary()
                    } else {
                        UiButtonStyle::disabled()
                    },
                    UiAction::QuestsPagePrev,
                );
                spawn_label(
                    pager,
                    &format!("PAGE {} / {}", clamped_page + 1, total_pages),
                    12.5,
                    TEXT_PRIMARY,
                );
                spawn_styled_button(
                    pager,
                    "NEXT >",
                    if clamped_page + 1 < total_pages {
                        UiButtonStyle::primary()
                    } else {
                        UiButtonStyle::disabled()
                    },
                    UiAction::QuestsPageNext,
                );
            });

            spawn_styled_button(
                bar,
                &format!("CLAIM ALL ({ready_count})"),
                if ready_count > 0 {
                    UiButtonStyle::active()
                } else {
                    UiButtonStyle::disabled()
                },
                UiAction::ClaimAllQuests,
            );
        });

    // Scrollable 5-card list
    parent
        .spawn((
            UiScrollable,
            ScrollPosition::default(),
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.0,
                min_height: Val::Px(0.0),
                row_gap: Val::Px(8.0),
                overflow: Overflow::scroll_y(),
                padding: UiRect::right(Val::Px(4.0)),
                ..default()
            },
        ))
        .with_children(|list| {
            for id in page_ids {
                let def = quest_definition(id);
                let entry = quest_data.entry(id);
                let is_pinned = quest_data.pinned_quest == Some(id);

                let (border_color, status_text, status_color) = if entry.claimed {
                    (DIM_BORDER, "CLAIMED".to_string(), TEXT_DIM)
                } else if entry.completed {
                    (
                        EMERALD_BORDER,
                        "READY TO CLAIM".to_string(),
                        Color::srgb(0.38, 0.98, 0.65),
                    )
                } else {
                    let done_steps = (entry.sub_steps_mask.count_ones() as u8).min(def.step_count);
                    let border = if is_pinned { AMBER_BORDER } else { CYAN_BORDER };
                    (
                        border,
                        format!("{done_steps} / {}", def.step_count),
                        Color::srgb(0.45, 0.96, 1.0),
                    )
                };

                spawn_card(list, Val::Percent(100.0), 10.0, 6.0, border_color, |card| {
                    card.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        ..default()
                    })
                    .with_children(|top| {
                        spawn_label(
                            top,
                            def.title,
                            13.5,
                            if entry.claimed {
                                TEXT_DIM
                            } else {
                                TEXT_PRIMARY
                            },
                        );
                        spawn_label(top, &status_text, 12.0, status_color);
                    });

                    spawn_label(
                        card,
                        &quest_tip(id),
                        11.5,
                        if entry.claimed {
                            TEXT_DIM
                        } else {
                            TEXT_SECONDARY
                        },
                    );

                    card.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        ..default()
                    })
                    .with_children(|bottom| {
                        spawn_label(
                            bottom,
                            &format!("Reward: {}", format_reward(&def.reward)),
                            11.5,
                            if entry.claimed {
                                TEXT_DIM
                            } else {
                                Color::srgb(1.0, 0.86, 0.40)
                            },
                        );

                        if entry.completed && !entry.claimed {
                            spawn_styled_button(
                                bottom,
                                "CLAIM",
                                UiButtonStyle::active(),
                                UiAction::ClaimQuest(id),
                            );
                        } else if !entry.completed {
                            if is_pinned {
                                spawn_small_button(bottom, "TRACKING", UiAction::PinQuest(None));
                            } else {
                                spawn_small_button(bottom, "TRACK", UiAction::PinQuest(Some(id)));
                            }
                        } else {
                            spawn_label(bottom, "COMPLETED", 11.0, TEXT_DIM);
                        }
                    });
                });
            }
        });
}
