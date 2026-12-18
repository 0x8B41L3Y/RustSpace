//! One-shot non-blocking contextual hint card (`DisplaySettings::show_hints` + `QuestState::seen_hints`).
//!
//! Uses a single pooled `HintCardRoot` node (`BlocksWorldInput` on the card, `Pickable::IGNORE`
//! on non-interactive text) and only marks a hint seen when explicitly dismissed via `GOT IT`.

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::guide::hint_content;
use domain::quests::{ContextualHintId, UiMilestoneKind};
use domain::sector::SectorId;
use sim::{QuestState, SectorChangedMessage, UiMilestoneMessage};

use crate::settings::AppSettings;

use super::hud::set_text_if_changed;
use super::theme::{AMBER_BORDER, PANEL_BG, UiButtonStyle, panel_shadow};
use super::widgets::spawn_styled_button;
use super::{BlocksWorldInput, UiAction, UiState};

#[derive(Component)]
pub(super) struct HintCardRoot;

#[derive(Component)]
pub(super) struct HintTitleText;

#[derive(Component)]
pub(super) struct HintBodyText;

#[derive(Default)]
pub(super) struct HintCardCache {
    active: Option<Option<ContextualHintId>>,
    last_seen_suppress: Option<ContextualHintId>,
    candidates: Vec<ContextualHintId>,
}

pub(super) fn spawn_hint_card_overlay(mut commands: Commands) {
    commands
        .spawn((
            HintCardRoot,
            BlocksWorldInput,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(12.0),
                bottom: Val::Px(160.0),
                width: Val::Px(330.0),
                padding: UiRect::all(Val::Px(12.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(PANEL_BG),
            BorderColor::all(AMBER_BORDER),
            panel_shadow(),
            GlobalZIndex(55),
        ))
        .with_children(|card| {
            card.spawn((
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
            .with_children(|hdr| {
                hdr.spawn((
                    HintTitleText,
                    Pickable::IGNORE,
                    Text::new(""),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.84, 0.32)),
                ));

                spawn_styled_button(hdr, "GOT IT", UiButtonStyle::amber(), UiAction::DismissHint);
            });

            card.spawn((
                HintBodyText,
                Pickable::IGNORE,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.86, 0.92, 0.98)),
            ));
        });
}

#[derive(SystemParam)]
pub(super) struct HintCardEvents<'w, 's> {
    milestone_msgs: MessageReader<'w, 's, UiMilestoneMessage>,
    sector_msgs: MessageReader<'w, 's, SectorChangedMessage>,
}

type HintTextQueries<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<HintTitleText>>,
        Query<'static, 'static, &'static mut Text, With<HintBodyText>>,
    ),
>;

pub(super) fn update_contextual_hints_system(
    settings: Res<AppSettings>,
    quest_state: Res<QuestState>,
    mut ui_state: ResMut<UiState>,
    mut events: HintCardEvents,
    mut root_q: Query<&mut Node, With<HintCardRoot>>,
    mut text_q: HintTextQueries,
    mut cache: Local<HintCardCache>,
) {
    if !settings.0.show_hints {
        let _ = events.milestone_msgs.read().count();
        let _ = events.sector_msgs.read().count();
        ui_state.active_hint = None;
        ui_state.pending_hints.clear();
        cache.last_seen_suppress = None;
    } else {
        cache.candidates.clear();
        for msg in events.milestone_msgs.read() {
            let mapped = match msg.0 {
                UiMilestoneKind::ShopOpened => Some(ContextualHintId::Shop),
                UiMilestoneKind::HangarOpened => Some(ContextualHintId::Hangar),
                UiMilestoneKind::TacticalViewOpened => Some(ContextualHintId::TacticalView),
                UiMilestoneKind::JumpGateApproachedOrUsed => Some(ContextualHintId::JumpGate),
                UiMilestoneKind::DefenseGateEntered => Some(ContextualHintId::DefenseGate),
                UiMilestoneKind::EmpireDashboardOpened => Some(ContextualHintId::EmpireCommand),
            };
            if let Some(hint_id) = mapped {
                cache.candidates.push(hint_id);
            }
        }
        for msg in events.sector_msgs.read() {
            if msg.to == SectorId::DefenseGate {
                cache.candidates.push(ContextualHintId::DefenseGate);
            }
        }

        if quest_state.data.seen_hints.is_empty() {
            cache.last_seen_suppress = None;
        }

        if let Some(active_id) = ui_state.active_hint
            && quest_state.data.has_seen_hint(active_id)
        {
            ui_state.active_hint = None;
        }

        for idx in 0..cache.candidates.len() {
            let hint_id = cache.candidates[idx];
            if quest_state.data.has_seen_hint(hint_id)
                || cache.last_seen_suppress == Some(hint_id)
                || ui_state.active_hint == Some(hint_id)
                || ui_state.pending_hints.contains(&hint_id)
            {
                continue;
            }
            if ui_state.active_hint.is_none() {
                ui_state.active_hint = Some(hint_id);
            } else {
                ui_state.pending_hints.push(hint_id);
            }
        }

        while ui_state.active_hint.is_none() && !ui_state.pending_hints.is_empty() {
            let next = ui_state.pending_hints.remove(0);
            if quest_state.data.has_seen_hint(next) || cache.last_seen_suppress == Some(next) {
                continue;
            }
            ui_state.active_hint = Some(next);
        }
    }

    if let Some(suppressed) = cache.last_seen_suppress
        && quest_state.data.has_seen_hint(suppressed)
    {
        cache.last_seen_suppress = None;
    }

    let current_active = ui_state.active_hint;
    if cache.active == Some(current_active) {
        return;
    }
    if let Some(Some(prev)) = cache.active
        && current_active.is_none()
    {
        cache.last_seen_suppress = Some(prev);
    }
    cache.active = Some(current_active);
    if quest_state.data.seen_hints.is_empty() {
        cache.last_seen_suppress = None;
    }

    let Ok(mut root_node) = root_q.single_mut() else {
        return;
    };

    let Some(hint_id) = current_active else {
        root_node.display = Display::None;
        return;
    };

    let content = hint_content(hint_id);
    if let Ok(mut title) = text_q.p0().single_mut() {
        set_text_if_changed(&mut title, &content.title);
    }
    if let Ok(mut body) = text_q.p1().single_mut() {
        set_text_if_changed(&mut body, &content.body);
    }
    root_node.display = Display::Flex;
}
