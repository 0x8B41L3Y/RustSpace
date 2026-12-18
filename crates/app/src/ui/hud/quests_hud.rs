//! HUD `QUESTS [L]` button badge, collapsible pinned quest tracker card,
//! and cached update system (zero text re-shaping on idle frames).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::quests::{QuestId, quest_definition};
use sim::QuestState;

use super::super::theme::{AMBER_BORDER, PANEL_BG, UiButtonStyle, panel_shadow};
use super::super::tooltips::UiTooltip;
use super::super::widgets::spawn_small_button;
use super::super::{BlocksWorldInput, UiAction, UiState};
use super::{
    PinnedQuestBody, PinnedQuestCard, PinnedQuestCollapseText, PinnedQuestStatusText,
    PinnedQuestTitleText, QuestsNavButton, QuestsNavLabel, set_text_if_changed,
};

/// Spawns the `QUESTS [L]` button with marker components for badge updates.
pub(super) fn spawn_quests_nav_button(parent: &mut ChildSpawnerCommands) {
    let style = UiButtonStyle::primary();
    parent
        .spawn((
            QuestsNavButton,
            bevy::ui_widgets::Button,
            Hovered::default(),
            UiAction::OpenQuests,
            UiTooltip::new(
                "Quests & Guide [L]",
                "Open the Teaching Quests log, claim rewards, and browse the Galactic Guide.",
            ),
            style,
            UiTransform::IDENTITY,
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                QuestsNavLabel,
                Pickable::IGNORE,
                Text::new("QUESTS [L]"),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));
        });
}

/// Spawns the collapsible pinned quest tracker card below the top-left HUD controls.
pub(super) fn spawn_pinned_quest_card(col: &mut ChildSpawnerCommands) {
    let collapse_style = UiButtonStyle::subtle();
    col.spawn((
        PinnedQuestCard,
        BlocksWorldInput,
        Hovered::default(),
        Node {
            display: Display::None,
            width: Val::Px(286.0),
            padding: UiRect::all(Val::Px(8.0)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(5.0),
            border: UiRect::all(Val::Px(1.2)),
            border_radius: BorderRadius::all(Val::Px(8.0)),
            ..default()
        },
        BackgroundColor(PANEL_BG),
        BorderColor::all(AMBER_BORDER),
        panel_shadow(),
    ))
    .with_children(|card| {
        card.spawn((
            Pickable::IGNORE,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .with_children(|hdr| {
            hdr.spawn((
                Pickable::IGNORE,
                Text::new("TRACKED QUEST"),
                TextFont {
                    font_size: FontSize::Px(11.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.80, 0.25)),
            ));

            hdr.spawn((
                Pickable::IGNORE,
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                },
            ))
            .with_children(|btns| {
                spawn_small_button(btns, "OPEN [L]", UiAction::OpenQuests);

                btns.spawn((
                    bevy::ui_widgets::Button,
                    Hovered::default(),
                    UiAction::TogglePinnedTracker,
                    collapse_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(collapse_style.normal_bg),
                    BorderColor::all(collapse_style.normal_border),
                ))
                .with_children(|b| {
                    b.spawn((
                        PinnedQuestCollapseText,
                        Pickable::IGNORE,
                        Text::new("[-]"),
                        TextFont {
                            font_size: FontSize::Px(11.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.84, 0.94, 1.0)),
                    ));
                });
            });
        });

        card.spawn((
            PinnedQuestBody,
            Pickable::IGNORE,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            },
        ))
        .with_children(|body| {
            body.spawn((
                PinnedQuestTitleText,
                Pickable::IGNORE,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(Color::srgb(0.95, 0.96, 1.0)),
            ));
            body.spawn((
                PinnedQuestStatusText,
                Pickable::IGNORE,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));
        });
    });
}

#[derive(Default)]
pub(in super::super) struct QuestHudCache {
    ready_count: Option<usize>,
    pinned_sig: Option<(Option<QuestId>, u8, bool, bool)>,
    collapsed: Option<bool>,
}

type QuestHudTextQueries<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<QuestsNavLabel>>,
        Query<'static, 'static, &'static mut Text, With<PinnedQuestCollapseText>>,
        Query<'static, 'static, &'static mut Text, With<PinnedQuestTitleText>>,
        Query<
            'static,
            'static,
            (&'static mut Text, &'static mut TextColor),
            With<PinnedQuestStatusText>,
        >,
    ),
>;

pub(in super::super) fn update_quest_hud_system(
    quest_state: Res<QuestState>,
    ui_state: Res<UiState>,
    mut cache: Local<QuestHudCache>,
    mut nav_btn_q: Query<(&mut UiButtonStyle, &mut BorderColor), With<QuestsNavButton>>,
    mut card_q: Query<&mut Node, (With<PinnedQuestCard>, Without<PinnedQuestBody>)>,
    mut body_q: Query<&mut Node, (With<PinnedQuestBody>, Without<PinnedQuestCard>)>,
    mut text_q: QuestHudTextQueries,
) {
    let ready_count = quest_state.data.ready_to_claim_count();
    if cache.ready_count != Some(ready_count) {
        cache.ready_count = Some(ready_count);
        let label = if ready_count > 0 {
            format!("QUESTS [L] • {ready_count}")
        } else {
            "QUESTS [L]".to_string()
        };
        if let Ok(mut text) = text_q.p0().single_mut() {
            set_text_if_changed(&mut text, &label);
        }
        if let Ok((mut style, mut border)) = nav_btn_q.single_mut() {
            let next_style = if ready_count > 0 {
                UiButtonStyle::amber()
            } else {
                UiButtonStyle::primary()
            };
            *style = next_style;
            *border = BorderColor::all(next_style.normal_border);
        }
    }

    let pinned = quest_state.data.pinned_quest;
    let (mask, completed, claimed) = pinned.map_or((0, false, false), |id| {
        let e = quest_state.data.entry(id);
        (e.sub_steps_mask, e.completed, e.claimed)
    });
    let sig = (pinned, mask, completed, claimed);
    let collapsed = ui_state.pinned_tracker_collapsed;

    if cache.pinned_sig != Some(sig) || cache.collapsed != Some(collapsed) {
        cache.pinned_sig = Some(sig);
        cache.collapsed = Some(collapsed);

        if let Ok(mut node) = card_q.single_mut() {
            let next = if pinned.is_some() {
                Display::Flex
            } else {
                Display::None
            };
            if node.display != next {
                node.display = next;
            }
        }

        if let Ok(mut body_node) = body_q.single_mut() {
            let next = if collapsed {
                Display::None
            } else {
                Display::Flex
            };
            if body_node.display != next {
                body_node.display = next;
            }
        }

        if let Ok(mut collapse_txt) = text_q.p1().single_mut() {
            set_text_if_changed(&mut collapse_txt, if collapsed { "[+]" } else { "[-]" });
        }

        if let Some(id) = pinned {
            let def = quest_definition(id);
            if let Ok(mut title_txt) = text_q.p2().single_mut() {
                set_text_if_changed(&mut title_txt, def.title);
            }
            if let Ok((mut status_txt, mut status_col)) = text_q.p3().single_mut() {
                let (status, color) = if claimed {
                    ("CLAIMED".to_string(), Color::srgb(0.55, 0.62, 0.72))
                } else if completed {
                    ("READY TO CLAIM".to_string(), Color::srgb(0.38, 0.98, 0.65))
                } else {
                    let done = (mask.count_ones() as u8).min(def.step_count);
                    (
                        format!("{done} / {}", def.step_count),
                        Color::srgb(0.45, 0.96, 1.0),
                    )
                };
                set_text_if_changed(&mut status_txt, &status);
                status_col.0 = color;
            }
        }
    }
}
