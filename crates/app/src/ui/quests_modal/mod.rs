//! Tabbed `[L]` Quests & Guide Modal (`QUESTS` | `GUIDE`).

mod guide_tab;
mod quests_tab;

use bevy::prelude::*;
use domain::quests::QuestStateData;

use super::widgets::{
    ModalShellConfig, spawn_label, spawn_modal_shell, spawn_small_button, spawn_tab_pill,
};
use super::{QuestsTab, UiAction, UiState};

pub(super) fn spawn_quests_modal(
    commands: &mut Commands,
    ui_state: &UiState,
    quest_data: &QuestStateData,
) {
    spawn_modal_shell(
        commands,
        ModalShellConfig::large("QUESTS & GUIDE"),
        |hdr| {
            spawn_label(
                hdr,
                "Scroll with mouse wheel",
                10.5,
                Color::srgb(0.60, 0.70, 0.80),
            );
            spawn_small_button(hdr, "CLOSE [ESC / L]", UiAction::CloseModal);
        },
        |root| {
            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|tabs| {
                spawn_tab_pill(
                    tabs,
                    "QUESTS",
                    ui_state.quests_tab == QuestsTab::Quests,
                    UiAction::SelectQuestsTab(QuestsTab::Quests),
                );
                spawn_tab_pill(
                    tabs,
                    "GUIDE",
                    ui_state.quests_tab == QuestsTab::Guide,
                    UiAction::SelectQuestsTab(QuestsTab::Guide),
                );
            });

            match ui_state.quests_tab {
                QuestsTab::Quests => {
                    quests_tab::spawn_quests_tab(root, ui_state.quests_page, quest_data);
                }
                QuestsTab::Guide => {
                    guide_tab::spawn_guide_tab(root);
                }
            }
        },
    );
}
