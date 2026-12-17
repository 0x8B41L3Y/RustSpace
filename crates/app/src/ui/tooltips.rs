//! Single-instance floating hover tooltip overlay controlled by `DisplaySettings::show_tooltips`.
//!
//! Uses one pooled `TooltipRoot` node (hidden when idle or disabled) with `Pickable::IGNORE`
//! so it never steals clicks or flickers under the cursor.

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::window::PrimaryWindow;

use crate::settings::AppSettings;

use super::hud::set_text_if_changed;
use super::theme::{CYAN_BORDER, MODAL_BG, panel_shadow};

const TOOLTIP_MAX_WIDTH: f32 = 320.0;
const TOOLTIP_FALLBACK_HEIGHT: f32 = 120.0;
const TOOLTIP_CURSOR_OFFSET: Vec2 = Vec2::new(14.0, 16.0);
const TOOLTIP_EDGE_MARGIN: f32 = 8.0;

/// Attach alongside `Hovered` on any interactive UI button or card to show a floating tooltip.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct UiTooltip {
    pub title: String,
    pub body: String,
}

impl UiTooltip {
    #[must_use]
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
        }
    }
}

#[derive(Component)]
pub(super) struct TooltipRoot;

#[derive(Component)]
pub(super) struct TooltipTitleText;

#[derive(Component)]
pub(super) struct TooltipBodyText;

#[derive(Default)]
pub(super) struct TooltipCache {
    visible: Option<bool>,
    last_title: String,
    last_body: String,
}

pub(super) fn spawn_tooltip_overlay(mut commands: Commands) {
    commands
        .spawn((
            TooltipRoot,
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                max_width: Val::Px(TOOLTIP_MAX_WIDTH),
                padding: UiRect::all(Val::Px(10.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                display: Display::None,
                ..default()
            },
            BackgroundColor(MODAL_BG),
            BorderColor::all(CYAN_BORDER),
            panel_shadow(),
            GlobalZIndex(60),
        ))
        .with_children(|card| {
            card.spawn((
                TooltipTitleText,
                Pickable::IGNORE,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(Color::srgb(0.45, 0.96, 1.0)),
            ));
            card.spawn((
                TooltipBodyText,
                Pickable::IGNORE,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(11.5),
                    ..default()
                },
                TextColor(Color::srgb(0.84, 0.90, 0.98)),
            ));
        });
}

type TooltipTextQueries<'w, 's> = ParamSet<
    'w,
    's,
    (
        Query<'static, 'static, &'static mut Text, With<TooltipTitleText>>,
        Query<'static, 'static, &'static mut Text, With<TooltipBodyText>>,
    ),
>;

pub(super) fn update_tooltip_overlay_system(
    settings: Res<AppSettings>,
    ui_scale: Option<Res<UiScale>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    hovered_q: Query<(&Hovered, &UiTooltip)>,
    mut root_q: Query<(&mut Node, &ComputedNode), With<TooltipRoot>>,
    mut text_q: TooltipTextQueries,
    mut cache: Local<TooltipCache>,
) {
    let Ok((mut root_node, root_computed)) = root_q.single_mut() else {
        return;
    };

    let window_info = window_q
        .single()
        .ok()
        .filter(|w| w.focused)
        .and_then(|w| w.cursor_position().map(|pos| (pos, w.width(), w.height())));

    let active_tooltip = if settings.0.show_tooltips && window_info.is_some() {
        hovered_q
            .iter()
            .find_map(|(hovered, tooltip)| hovered.get().then_some(tooltip))
    } else {
        None
    };

    let Some(tooltip) = active_tooltip else {
        if cache.visible != Some(false) {
            cache.visible = Some(false);
            root_node.display = Display::None;
        }
        return;
    };

    if cache.visible != Some(true) {
        cache.visible = Some(true);
        root_node.display = Display::Flex;
    }

    if cache.last_title != tooltip.title {
        cache.last_title.clone_from(&tooltip.title);
        if let Ok(mut title_text) = text_q.p0().single_mut() {
            set_text_if_changed(&mut title_text, &tooltip.title);
        }
    }
    if cache.last_body != tooltip.body {
        cache.last_body.clone_from(&tooltip.body);
        if let Ok(mut body_text) = text_q.p1().single_mut() {
            set_text_if_changed(&mut body_text, &tooltip.body);
        }
    }

    if let Some((cursor, win_w, win_h)) = window_info {
        let scale = ui_scale.map_or(1.0, |s| s.0).max(0.1);
        let ui_w = win_w / scale;
        let ui_h = win_h / scale;
        let cursor_ui = cursor / scale;

        let computed_size = root_computed.size() * root_computed.inverse_scale_factor();
        let tip_w = if computed_size.x > 8.0 {
            computed_size.x
        } else {
            TOOLTIP_MAX_WIDTH
        };
        let tip_h = if computed_size.y > 8.0 {
            computed_size.y
        } else {
            TOOLTIP_FALLBACK_HEIGHT
        };

        let right_x = cursor_ui.x + TOOLTIP_CURSOR_OFFSET.x;
        let left_x = if right_x + tip_w > ui_w - TOOLTIP_EDGE_MARGIN {
            cursor_ui.x - tip_w - TOOLTIP_CURSOR_OFFSET.x
        } else {
            right_x
        };
        let max_left = (ui_w - tip_w - TOOLTIP_EDGE_MARGIN).max(TOOLTIP_EDGE_MARGIN);
        let left = left_x.clamp(TOOLTIP_EDGE_MARGIN, max_left);

        let below_y = cursor_ui.y + TOOLTIP_CURSOR_OFFSET.y;
        let top_y = if below_y + tip_h > ui_h - TOOLTIP_EDGE_MARGIN {
            cursor_ui.y - tip_h - TOOLTIP_CURSOR_OFFSET.y
        } else {
            below_y
        };
        let max_top = (ui_h - tip_h - TOOLTIP_EDGE_MARGIN).max(TOOLTIP_EDGE_MARGIN);
        let top = top_y.clamp(TOOLTIP_EDGE_MARGIN, max_top);

        root_node.left = Val::Px(left);
        root_node.top = Val::Px(top);
    }
}
