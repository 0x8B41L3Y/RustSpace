//! Live clickable top-right HUD Alert Stack (max 4 visible cards, auto-expiring).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::empire::AlertSeverity;
use domain::sector::SectorId;
use sim::{EmpireAlertMessage, SimPaused};

use super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_RED, PANEL_BG, UiButtonStyle, panel_shadow};
use super::{UiAction, UiState};

const MAX_VISIBLE_ALERTS: usize = 4;

#[derive(Debug, Clone)]
pub(super) struct HudAlertEntry {
    pub id: u64,
    pub severity: AlertSeverity,
    pub sector: SectorId,
    pub hub_id: Option<u64>,
    pub title: String,
    pub detail: String,
    pub remaining_secs: f32,
}

#[derive(Resource, Default)]
pub struct HudAlertFeed {
    pub(super) entries: Vec<HudAlertEntry>,
    pub(super) next_id: u64,
    pub(super) dirty: bool,
}

impl HudAlertFeed {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn push(&mut self, msg: &EmpireAlertMessage) {
        self.next_id = self.next_id.saturating_add(1).max(1);
        let lifetime = match msg.severity {
            AlertSeverity::Critical => 24.0,
            AlertSeverity::Warning => 16.0,
            AlertSeverity::Logistics => 12.0,
        };
        self.entries.insert(
            0,
            HudAlertEntry {
                id: self.next_id,
                severity: msg.severity,
                sector: msg.sector,
                hub_id: msg.hub_id,
                title: msg.title.clone(),
                detail: msg.detail.clone(),
                remaining_secs: lifetime,
            },
        );
        if self.entries.len() > MAX_VISIBLE_ALERTS {
            self.entries.truncate(MAX_VISIBLE_ALERTS);
        }
        self.dirty = true;
    }

    pub fn dismiss(&mut self, id: u64) {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        if self.entries.len() != before {
            self.dirty = true;
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.next_id = 0;
        self.dirty = true;
    }
}

#[derive(Component)]
pub(super) struct AlertStackContainer;

pub(super) fn spawn_alert_stack_container(mut commands: Commands) {
    commands.spawn((
        AlertStackContainer,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            top: Val::Px(52.0),
            width: Val::Px(292.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            align_items: AlignItems::Stretch,
            ..default()
        },
        GlobalZIndex(10),
    ));
}

pub(super) fn update_hud_alert_stack_system(
    mut commands: Commands,
    time: Res<Time>,
    paused: Res<SimPaused>,
    ui_state: Res<UiState>,
    mut alert_msgs: MessageReader<EmpireAlertMessage>,
    mut feed: ResMut<HudAlertFeed>,
    mut container_q: Query<(Entity, &mut Node, Option<&Children>), With<AlertStackContainer>>,
) {
    for msg in alert_msgs.read() {
        feed.push(msg);
    }

    if !paused.0 {
        let dt = time.delta_secs();
        let before = feed.entries.len();
        for entry in &mut feed.entries {
            entry.remaining_secs -= dt;
        }
        feed.entries.retain(|e| e.remaining_secs > 0.0);
        if feed.entries.len() != before {
            feed.dirty = true;
        }
    }

    let Ok((container, mut container_node, children)) = container_q.single_mut() else {
        return;
    };
    let next_display = if ui_state.show_dev_bar {
        Display::None
    } else {
        Display::Flex
    };
    if container_node.display != next_display {
        container_node.display = next_display;
    }

    if !feed.dirty {
        return;
    }
    feed.dirty = false;

    if let Some(children) = children {
        for child in children.iter() {
            commands.entity(child).despawn();
        }
    }

    commands.entity(container).with_children(|stack| {
        for entry in &feed.entries {
            let accent = match entry.severity {
                AlertSeverity::Critical => FLASH_RED,
                AlertSeverity::Warning => FLASH_AMBER,
                AlertSeverity::Logistics => FLASH_CYAN,
            };
            let card_style = UiButtonStyle::subtle();
            stack
                .spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Stretch,
                        border: UiRect {
                            left: Val::Px(4.0),
                            right: Val::Px(1.0),
                            top: Val::Px(1.0),
                            bottom: Val::Px(1.0),
                        },
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG),
                    BorderColor {
                        left: accent,
                        right: accent.with_alpha(0.35),
                        top: accent.with_alpha(0.35),
                        bottom: accent.with_alpha(0.35),
                    },
                    panel_shadow(),
                ))
                .with_children(|row| {
                    // Main clickable body opens Empire Command Dashboard highlighting the outpost
                    row.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::OpenEmpireForAlert {
                            sector: entry.sector,
                            hub_id: entry.hub_id,
                            alert_id: entry.id,
                        },
                        card_style,
                        UiTransform::IDENTITY,
                        Node {
                            flex_grow: 1.0,
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(2.0),
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(7.0)),
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        BorderColor::all(Color::NONE),
                    ))
                    .with_children(|body| {
                        body.spawn((
                            Pickable::IGNORE,
                            Text::new(entry.title.clone()),
                            TextFont {
                                font_size: FontSize::Px(11.5),
                                ..default()
                            },
                            TextColor(accent),
                        ));
                        body.spawn((
                            Pickable::IGNORE,
                            Text::new(entry.detail.clone()),
                            TextFont {
                                font_size: FontSize::Px(10.5),
                                ..default()
                            },
                            TextColor(Color::srgb(0.86, 0.93, 1.0)),
                        ));
                    });

                    // Compact dismiss `×` button
                    row.spawn((
                        UiButton,
                        Hovered::default(),
                        UiAction::DismissAlert(entry.id),
                        card_style,
                        UiTransform::IDENTITY,
                        Node {
                            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(Color::NONE),
                        BorderColor::all(Color::NONE),
                    ))
                    .with_children(|btn| {
                        btn.spawn((
                            Pickable::IGNORE,
                            Text::new("×"),
                            TextFont {
                                font_size: FontSize::Px(13.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.65, 0.74, 0.84)),
                        ));
                    });
                });
        }
    });
}
