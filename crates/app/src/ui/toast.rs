//! Animated top-center sci-fi toast notification feed (non-blocking `Pickable::IGNORE`).

use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::config::laser_ammo_stats;
use domain::quests::quest_definition;
use domain::sector::sector_definition;
use sim::{
    LootCollectedMessage, PendingQuestToasts, PlayerDestroyedMessage, SectorChangedMessage,
    TransitSquadArrivedMessage,
};

use super::theme::{FLASH_AMBER, FLASH_CYAN, FLASH_GREEN, FLASH_RED, PANEL_BG};

const MAX_VISIBLE_TOASTS: usize = 4;
const TOAST_FADE_IN_SECS: f32 = 0.16;
const TOAST_HOLD_SECS: f32 = 2.2;
const TOAST_FADE_OUT_SECS: f32 = 0.28;
const TOAST_TOTAL_SECS: f32 = TOAST_FADE_IN_SECS + TOAST_HOLD_SECS + TOAST_FADE_OUT_SECS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Info,
    Warning,
    Error,
}

impl ToastKind {
    const fn accent_color(self) -> Color {
        match self {
            Self::Success => FLASH_GREEN,
            Self::Info => FLASH_CYAN,
            Self::Warning => FLASH_AMBER,
            Self::Error => FLASH_RED,
        }
    }
}

/// Buffered Bevy 0.20.1 message to enqueue a sci-fi toast notification pill.
#[derive(Message, Debug, Clone)]
pub struct UiToastMessage {
    pub kind: ToastKind,
    pub text: String,
}

#[derive(Component)]
pub(super) struct ToastContainer;

#[derive(Component)]
pub(super) struct ToastItem {
    elapsed: f32,
    accent: Color,
    seq: u64,
}

#[derive(Component)]
pub(super) struct ToastText;

#[derive(Resource, Default)]
pub(super) struct ToastSequence(u64);

pub(super) fn spawn_toast_container(mut commands: Commands) {
    commands.spawn((
        ToastContainer,
        Pickable::IGNORE,
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(14.0),
            left: Val::Px(0.0),
            right: Val::Px(0.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(6.0),
            ..default()
        },
        GlobalZIndex(40),
    ));
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ToastSources<'w, 's> {
    toast_msgs: MessageReader<'w, 's, UiToastMessage>,
    destroyed_msgs: MessageReader<'w, 's, PlayerDestroyedMessage>,
    sector_msgs: MessageReader<'w, 's, SectorChangedMessage>,
    loot_msgs: MessageReader<'w, 's, LootCollectedMessage>,
    transit_msgs: MessageReader<'w, 's, TransitSquadArrivedMessage>,
    pending_quest_toasts: ResMut<'w, PendingQuestToasts>,
}

pub(super) fn handle_toast_messages_system(
    mut commands: Commands,
    mut seq: ResMut<ToastSequence>,
    sources: ToastSources,
    container_q: Query<Entity, With<ToastContainer>>,
    existing_q: Query<(Entity, &ToastItem)>,
) {
    let ToastSources {
        mut toast_msgs,
        mut destroyed_msgs,
        mut sector_msgs,
        mut loot_msgs,
        mut transit_msgs,
        mut pending_quest_toasts,
    } = sources;
    let Ok(container) = container_q.single() else {
        return;
    };

    let mut incoming: Vec<(ToastKind, String)> = toast_msgs
        .read()
        .map(|m| (m.kind, m.text.clone()))
        .collect();

    if !pending_quest_toasts.queue.is_empty() {
        let count = pending_quest_toasts.queue.len();
        let text = if count == 1 {
            let title = quest_definition(pending_quest_toasts.queue[0]).title;
            format!("Quest Ready: {title}")
        } else {
            format!("{count} Quests Ready to Claim")
        };
        pending_quest_toasts.queue.clear();
        incoming.push((ToastKind::Success, text));
    }

    for _ in destroyed_msgs.read() {
        incoming.push((
            ToastKind::Warning,
            "Hull Breached — Respawned at Base Safe Zone".to_string(),
        ));
    }

    for msg in sector_msgs.read() {
        let def = sector_definition(msg.to);
        incoming.push((
            ToastKind::Success,
            format!("Entered Sector {}: {}", msg.to.number(), def.name),
        ));
    }

    for msg in loot_msgs.read() {
        let mut parts = Vec::new();
        if msg.reward.credits > 0 {
            parts.push(format!("+{} C", format_with_commas(msg.reward.credits)));
        }
        if msg.reward.scrap > 0 {
            parts.push(format!("+{} Scrap", msg.reward.scrap));
        }
        if let Some((ammo_type, qty)) = msg.reward.ammo
            && qty > 0
        {
            parts.push(format!("+{qty} {}", laser_ammo_stats(ammo_type).code));
        }
        if msg.reward.rockets > 0 {
            parts.push(format!("+{} Rockets", msg.reward.rockets));
        }
        if !parts.is_empty() {
            incoming.push((ToastKind::Success, parts.join("  ")));
        }
    }

    for msg in transit_msgs.read() {
        let def = sector_definition(msg.to_sector);
        let noun = if msg.unit_count == 1 { "ship" } else { "ships" };
        incoming.push((
            ToastKind::Info,
            format!(
                "Reinforcements Arrived in {}: {} {}",
                def.name, msg.unit_count, noun
            ),
        ));
    }

    if incoming.is_empty() {
        return;
    }

    let mut existing: Vec<(Entity, u64)> = existing_q.iter().map(|(e, t)| (e, t.seq)).collect();
    existing.sort_by_key(|&(_, s)| s);

    let total_after = existing.len() + incoming.len();
    let to_drop = total_after.saturating_sub(MAX_VISIBLE_TOASTS);
    for &(entity, _) in existing.iter().take(to_drop) {
        commands.entity(entity).despawn();
    }

    commands.entity(container).with_children(|parent| {
        for (kind, text) in incoming {
            seq.0 += 1;
            let accent = kind.accent_color();
            parent
                .spawn((
                    ToastItem {
                        elapsed: 0.0,
                        accent,
                        seq: seq.0,
                    },
                    Pickable::IGNORE,
                    Node {
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(7.0)),
                        border: UiRect {
                            left: Val::Px(3.5),
                            right: Val::Px(1.0),
                            top: Val::Px(1.0),
                            bottom: Val::Px(1.0),
                        },
                        border_radius: BorderRadius::all(Val::Px(5.0)),
                        ..default()
                    },
                    BackgroundColor(PANEL_BG.with_alpha(0.0)),
                    BorderColor {
                        left: accent.with_alpha(0.0),
                        right: accent.with_alpha(0.0),
                        top: accent.with_alpha(0.0),
                        bottom: accent.with_alpha(0.0),
                    },
                    BoxShadow::new(
                        accent.with_alpha(0.22),
                        Val::Px(0.0),
                        Val::Px(2.0),
                        Val::Px(0.0),
                        Val::Px(8.0),
                    ),
                    UiTransform::from_translation(Val2::px(0.0, -10.0)),
                ))
                .with_children(|pill| {
                    pill.spawn((
                        ToastText,
                        Pickable::IGNORE,
                        Text::new(text),
                        TextFont {
                            font_size: FontSize::Px(12.5),
                            ..default()
                        },
                        TextColor(Color::srgba(0.92, 0.97, 1.0, 0.0)),
                    ));
                });
        }
    });
}

type ToastAnimRow = (
    Entity,
    &'static mut ToastItem,
    &'static mut BackgroundColor,
    &'static mut BorderColor,
    &'static mut UiTransform,
    &'static Children,
);

pub(super) fn animate_toasts_system(
    mut commands: Commands,
    time: Res<Time>,
    mut toasts_q: Query<ToastAnimRow>,
    mut text_q: Query<&mut TextColor, With<ToastText>>,
) {
    let dt = time.delta_secs();

    for (entity, mut item, mut bg, mut border, mut transform, children) in &mut toasts_q {
        item.elapsed += dt;
        if item.elapsed >= TOAST_TOTAL_SECS {
            commands.entity(entity).despawn();
            continue;
        }

        let (alpha, y_offset) = if item.elapsed < TOAST_FADE_IN_SECS {
            let t = (item.elapsed / TOAST_FADE_IN_SECS).clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - t) * (1.0 - t);
            (eased, -10.0 * (1.0 - eased))
        } else if item.elapsed < TOAST_FADE_IN_SECS + TOAST_HOLD_SECS {
            (1.0, 0.0)
        } else {
            let t = ((item.elapsed - TOAST_FADE_IN_SECS - TOAST_HOLD_SECS) / TOAST_FADE_OUT_SECS)
                .clamp(0.0, 1.0);
            let eased = 1.0 - t * t;
            (eased, -8.0 * t)
        };

        bg.0 = PANEL_BG.with_alpha(0.92 * alpha);
        border.left = item.accent.with_alpha(alpha);
        border.right = item.accent.with_alpha(0.32 * alpha);
        border.top = item.accent.with_alpha(0.32 * alpha);
        border.bottom = item.accent.with_alpha(0.32 * alpha);
        transform.translation = Val2::px(0.0, y_offset);

        for child in children.iter() {
            if let Ok(mut color) = text_q.get_mut(child) {
                color.0 = Color::srgba(0.92, 0.97, 1.0, alpha);
            }
        }
    }
}

fn format_with_commas(value: u32) -> String {
    let s = value.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}
