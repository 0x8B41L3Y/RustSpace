//! Top-of-screen HUD banner shells (control-mode pill, defense wave & raid alert banners,
//! Boss HUD bar) plus the reusable telemetry bar track builder.

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::fleet::MAX_SECTOR_FLEET_UNITS;
use domain::settings::DisplaySettings;

use super::super::UiAction;
use super::super::theme::{CYAN_BORDER, DIM_BORDER, PANEL_BG, UiButtonStyle, panel_shadow};
use super::super::tooltips::UiTooltip;
use super::super::widgets::spawn_label;
use super::boss_bar::spawn_boss_hud_bar;
use super::*;

pub(super) fn spawn_top_banners(commands: &mut Commands, settings: &DisplaySettings) {
    let mode_style = UiButtonStyle::primary();
    commands
        .spawn((
            Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .with_children(|col| {
            col.spawn((
                ControlModePillButton,
                UiButton,
                Hovered::default(),
                UiAction::ToggleControlMode,
                UiTooltip::new(
                    "Control Mode [Tab]",
                    format!(
                        "Toggle between Pilot flight and Tactical RTS Command (max {} fleet units/sector).",
                        MAX_SECTOR_FLEET_UNITS
                    ),
                ),
                mode_style,
                UiTransform::IDENTITY,
                Node {
                    display: if settings.hud.show_mode_pill {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(mode_style.normal_bg),
                BorderColor::all(CYAN_BORDER),
                panel_shadow(),
            ))
            .with_children(|btn| {
                btn.spawn((
                    ControlModePillText,
                    Pickable::IGNORE,
                    Text::new("[PILOT • TAB]"),
                    TextFont {
                        font_size: FontSize::Px(12.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.45, 0.96, 1.0)),
                ));
            });

            col.spawn((
                DefenseWaveBanner,
                Pickable::IGNORE,
                Node {
                    display: Display::None,
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(Color::srgba(1.0, 0.78, 0.25, 0.90)),
                panel_shadow(),
            ))
            .with_children(|pill| {
                pill.spawn((
                    DefenseWaveBannerText,
                    Pickable::IGNORE,
                    Text::new("PREP PHASE: 20s — PLACE TURRETS  •  CORE: 100%"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.88, 0.42)),
                ));
            });

            col.spawn((
                RaidAlertBanner,
                Pickable::IGNORE,
                Node {
                    display: Display::None,
                    padding: UiRect::axes(Val::Px(16.0), Val::Px(6.0)),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.28, 0.04, 0.06, 0.94)),
                BorderColor::all(Color::srgb(1.0, 0.35, 0.25)),
                panel_shadow(),
            ))
            .with_children(|pill| {
                pill.spawn((
                    Pickable::IGNORE,
                    Text::new("⚠ ALIEN RAID INCOMING ON OUTPOST — DEFEND YOUR BASE! ⚠"),
                    TextFont {
                        font_size: FontSize::Px(12.5),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 0.85, 0.35)),
                ));
            });

            spawn_boss_hud_bar(col);
        });
}

pub(super) fn spawn_telemetry_bar<F: Component, T: Component>(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    fill_marker: F,
    text_marker: T,
    bar_color: Color,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            width: Val::Percent(100.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                justify_content: JustifyContent::SpaceBetween,
                width: Val::Percent(100.0),
                ..default()
            })
            .with_children(|hdr| {
                spawn_label(hdr, label, 10.5, Color::srgb(0.65, 0.80, 0.92));
                hdr.spawn((
                    text_marker,
                    Text::new("0 / 0"),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.90, 0.96, 1.0)),
                ));
            });

            row.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(7.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(3.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.08, 0.14, 0.95)),
                BorderColor::all(DIM_BORDER),
            ))
            .with_children(|track| {
                track.spawn((
                    fill_marker,
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        border_radius: BorderRadius::all(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(bar_color),
                ));
            });
        });
}

pub(super) struct HudButtonSpec<'a> {
    pub action: UiAction,
    pub style: UiButtonStyle,
    pub label: &'a str,
    pub font_size: f32,
    pub padding: UiRect,
    pub text_color: Color,
    pub display: Display,
}

pub(super) fn spawn_marked_hud_btn(
    parent: &mut ChildSpawnerCommands,
    marker: impl Bundle,
    spec: HudButtonSpec<'_>,
) {
    spawn_marked_text_btn(parent, marker, (), spec);
}

pub(super) fn spawn_marked_text_btn(
    parent: &mut ChildSpawnerCommands,
    btn_marker: impl Bundle,
    text_marker: impl Bundle,
    spec: HudButtonSpec<'_>,
) {
    let HudButtonSpec {
        action,
        style,
        label,
        font_size,
        padding,
        text_color,
        display,
    } = spec;
    parent
        .spawn((
            btn_marker,
            UiButton,
            Hovered::default(),
            action,
            style,
            UiTransform::IDENTITY,
            Node {
                padding,
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                justify_content: JustifyContent::Center,
                display,
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                text_marker,
                Pickable::IGNORE,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(font_size),
                    ..default()
                },
                TextColor(text_color),
            ));
        });
}
