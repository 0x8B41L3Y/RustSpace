//! Reusable dark sci-fi UI widget builders shared across modals and inspectors.
//!
//! All button builders attach `Pickable::IGNORE` on child `Text` labels so pointer clicks
//! and hover states consistently hit the parent `UiButton` entity.

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;

use super::theme::{
    BACKDROP_BG, CARD_BG, CYAN_BORDER, DIM_BORDER, MODAL_BG, UiButtonStyle, active_glow_shadow,
    modal_shadow,
};
use super::tooltips::UiTooltip;
use super::{ModalRoot, UiAction};

/// Font size and padding configuration for styled buttons.
#[derive(Clone, Copy)]
pub(super) struct ButtonLayout {
    pub font_size: f32,
    pub padding: UiRect,
}

impl ButtonLayout {
    #[must_use]
    pub const fn new(font_size: f32, padding: UiRect) -> Self {
        Self { font_size, padding }
    }
}

/// Layout configuration for [`spawn_modal_shell`].
pub(super) struct ModalShellConfig<'a> {
    pub title: &'a str,
    pub title_font_size: f32,
    pub width: Val,
    pub max_width: Val,
    pub height: Val,
    pub max_height: Val,
    pub card_padding: f32,
    pub row_gap: f32,
    pub backdrop_padding: UiRect,
    pub overflow_clip: bool,
}

impl<'a> ModalShellConfig<'a> {
    /// Wide tall modal shell used by Station Shop and Ship Hangar.
    pub fn large(title: &'a str) -> Self {
        Self {
            title,
            title_font_size: 16.0,
            width: Val::Percent(92.0),
            max_width: Val::Px(1120.0),
            height: Val::Percent(92.0),
            max_height: Val::Percent(92.0),
            card_padding: 16.0,
            row_gap: 10.0,
            backdrop_padding: UiRect {
                left: Val::Px(32.0),
                right: Val::Px(32.0),
                top: Val::Px(32.0),
                bottom: Val::Px(76.0),
            },
            overflow_clip: true,
        }
    }

    /// Medium auto-height modal shell used by Settings and Empire Command Dashboard.
    pub fn medium(title: &'a str, width_pct: f32, max_width_px: f32) -> Self {
        Self {
            title,
            title_font_size: 16.0,
            width: Val::Percent(width_pct),
            max_width: Val::Px(max_width_px),
            height: Val::Auto,
            max_height: Val::Percent(92.0),
            card_padding: 18.0,
            row_gap: 12.0,
            backdrop_padding: UiRect::all(Val::Px(24.0)),
            overflow_clip: false,
        }
    }
}

/// Spawns a full-screen dimmed [`ModalRoot`] backdrop, framed `MODAL_BG` card with cyan border
/// & drop shadow, title + header actions bar, and delegates the interior layout to `build_body`.
pub(super) fn spawn_modal_shell(
    commands: &mut Commands,
    cfg: ModalShellConfig<'_>,
    build_header_buttons: impl FnOnce(&mut ChildSpawnerCommands),
    build_body: impl FnOnce(&mut ChildSpawnerCommands),
) {
    commands
        .spawn((
            ModalRoot,
            Pickable::default(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: cfg.backdrop_padding,
                ..default()
            },
            BackgroundColor(BACKDROP_BG),
            GlobalZIndex(20),
        ))
        .with_children(|backdrop| {
            backdrop
                .spawn((
                    Node {
                        width: cfg.width,
                        max_width: cfg.max_width,
                        height: cfg.height,
                        max_height: cfg.max_height,
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(cfg.card_padding)),
                        row_gap: Val::Px(cfg.row_gap),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        overflow: if cfg.overflow_clip {
                            Overflow::clip()
                        } else {
                            Overflow::DEFAULT
                        },
                        ..default()
                    },
                    BackgroundColor(MODAL_BG),
                    BorderColor::all(CYAN_BORDER),
                    modal_shadow(),
                ))
                .with_children(|root| {
                    // Header bar with subtle bottom divider
                    root.spawn((
                        Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::bottom(Val::Px(8.0)),
                            border: UiRect::bottom(Val::Px(1.0)),
                            ..default()
                        },
                        BorderColor {
                            bottom: DIM_BORDER,
                            ..default()
                        },
                    ))
                    .with_children(|hdr| {
                        spawn_label(
                            hdr,
                            cfg.title,
                            cfg.title_font_size,
                            Color::srgb(0.45, 0.96, 1.0),
                        );

                        hdr.spawn(Node {
                            column_gap: Val::Px(8.0),
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(build_header_buttons);
                    });

                    build_body(root);
                });
        });
}

/// Spawns a styled interactive button with `Pickable::IGNORE` on its child `Text` label.
pub(super) fn spawn_styled_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    style: UiButtonStyle,
    action: UiAction,
) {
    spawn_styled_button_with(
        parent,
        label,
        style,
        11.5,
        UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
        None,
        action,
    );
}

/// Spawns a styled button with custom font size, padding, and optional explicit text color.
pub(super) fn spawn_styled_button_with(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    style: UiButtonStyle,
    font_size: f32,
    padding: UiRect,
    text_color: Option<Color>,
    action: UiAction,
) {
    spawn_styled_button_with_tooltip(
        parent,
        label,
        style,
        ButtonLayout::new(font_size, padding),
        text_color,
        action,
        None,
    );
}

/// Spawns a styled button with an optional [`UiTooltip`] and `Pickable::IGNORE` on its label.
pub(super) fn spawn_styled_button_with_tooltip(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    style: UiButtonStyle,
    layout: ButtonLayout,
    text_color: Option<Color>,
    action: UiAction,
    tooltip: Option<UiTooltip>,
) {
    let resolved_color = text_color.unwrap_or_else(|| {
        if style.disabled {
            Color::srgb(0.62, 0.66, 0.72)
        } else {
            Color::srgb(0.95, 0.96, 1.0)
        }
    });
    let mut cmd = parent.spawn((
        UiButton,
        Hovered::default(),
        action,
        style,
        UiTransform::IDENTITY,
        Node {
            padding: layout.padding,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            align_self: AlignSelf::FlexStart,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(style.normal_bg),
        BorderColor::all(style.normal_border),
    ));
    if let Some(tt) = tooltip {
        cmd.insert(tt);
    }
    cmd.with_children(|btn| {
        btn.spawn((
            Pickable::IGNORE,
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(layout.font_size),
                ..default()
            },
            TextColor(resolved_color),
        ));
    });
}

/// Compact subtle-styled button helper used in modal headers, quick-actions, and HUD bars.
pub(super) fn spawn_small_button(parent: &mut ChildSpawnerCommands, label: &str, action: UiAction) {
    spawn_styled_button(parent, label, UiButtonStyle::subtle(), action);
}

/// Spawns a tab / preset selector pill with active cyan glow and `Pickable::IGNORE` on its label.
pub(super) fn spawn_tab_pill(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    selected: bool,
    action: UiAction,
) {
    spawn_tab_pill_with_tooltip(parent, label, selected, action, None);
}

/// Spawns a tab pill with an optional hover tooltip (`UiTooltip`) and `Pickable::IGNORE` on its label.
pub(super) fn spawn_tab_pill_with_tooltip(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    selected: bool,
    action: UiAction,
    tooltip: Option<UiTooltip>,
) {
    let style = if selected {
        UiButtonStyle::active()
    } else {
        UiButtonStyle::subtle()
    };
    let mut cmd = parent.spawn((
        UiButton,
        Hovered::default(),
        action,
        style,
        UiTransform::IDENTITY,
        Node {
            padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
            border: UiRect::all(Val::Px(if selected { 1.5 } else { 1.0 })),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            ..default()
        },
        BackgroundColor(style.normal_bg),
        BorderColor::all(style.normal_border),
    ));
    if let Some(tt) = tooltip {
        cmd.insert(tt);
    }
    if selected {
        cmd.insert(active_glow_shadow(CYAN_BORDER));
    }
    cmd.with_children(|btn| {
        btn.spawn((
            Pickable::IGNORE,
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(if selected {
                Color::srgb(0.95, 1.0, 1.0)
            } else {
                Color::srgb(0.78, 0.88, 0.96)
            }),
        ));
    });
}

/// Spawns a framed `CARD_BG` vertical container card.
pub(super) fn spawn_card(
    parent: &mut ChildSpawnerCommands,
    width: Val,
    padding: f32,
    row_gap: f32,
    border_color: Color,
    build: impl FnOnce(&mut ChildSpawnerCommands),
) {
    spawn_card_with_tooltip(parent, width, padding, row_gap, border_color, None, build);
}

/// Spawns a framed `CARD_BG` vertical container card with an optional hover [`UiTooltip`].
pub(super) fn spawn_card_with_tooltip(
    parent: &mut ChildSpawnerCommands,
    width: Val,
    padding: f32,
    row_gap: f32,
    border_color: Color,
    tooltip: Option<UiTooltip>,
    build: impl FnOnce(&mut ChildSpawnerCommands),
) {
    let mut cmd = parent.spawn((
        Node {
            width,
            padding: UiRect::all(Val::Px(padding)),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(row_gap),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(CARD_BG),
        BorderColor::all(border_color),
    ));
    if let Some(tt) = tooltip {
        cmd.insert((Hovered::default(), tt));
    }
    cmd.with_children(build);
}

/// Spawns a plain text label with explicit font size and color.
pub(super) fn spawn_label(
    parent: &mut ChildSpawnerCommands,
    text: &str,
    font_size: f32,
    color: Color,
) {
    parent.spawn((
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(font_size),
            ..default()
        },
        TextColor(color),
    ));
}

/// Spawns a horizontal `SpaceBetween` key-value telemetry / stat row.
pub(super) fn spawn_stat_row(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    value: &str,
    value_color: Color,
) {
    parent
        .spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            column_gap: Val::Px(10.0),
            ..default()
        })
        .with_children(|row| {
            spawn_label(row, label, 11.5, Color::srgb(0.70, 0.82, 0.92));
            spawn_label(row, value, 11.5, value_color);
        });
}
