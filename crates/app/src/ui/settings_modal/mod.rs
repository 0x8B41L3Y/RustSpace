//! Tabbed Settings Modal UI (`DISPLAY` | `GRAPHICS` | `HUD` | `AUDIO` | `SAVE / DATA`)
//! and mandatory first-boot Graphics Preset picker.

mod audio_save;
mod display_hud;
mod first_boot;
mod graphics;

pub(crate) use first_boot::spawn_first_boot_graphics_modal;

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::settings::DisplaySettings;

use crate::save_io::SaveRuntimeState;

use super::theme::{CARD_BG, DIM_BORDER, UiButtonStyle};
use super::widgets::{
    ModalShellConfig, spawn_label, spawn_modal_shell, spawn_small_button, spawn_styled_button_with,
    spawn_tab_pill,
};
use super::{SettingsTab, UiAction};

pub(super) fn spawn_settings_modal(
    commands: &mut Commands,
    active_tab: SettingsTab,
    settings: &DisplaySettings,
    save_state: &SaveRuntimeState,
) {
    spawn_modal_shell(
        commands,
        ModalShellConfig::medium("SETTINGS & DATA", 88.0, 780.0),
        |hdr| {
            spawn_small_button(hdr, "CLOSE [ESC]", UiAction::CloseModal);
        },
        |root| {
            // Clean tab bar: DISPLAY | GRAPHICS | HUD | AUDIO | SAVE / DATA
            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|tabs| {
                let tab_defs = [
                    (SettingsTab::Display, "DISPLAY"),
                    (SettingsTab::Graphics, "GRAPHICS"),
                    (SettingsTab::Hud, "HUD"),
                    (SettingsTab::Audio, "AUDIO"),
                    (SettingsTab::SaveData, "SAVE / DATA"),
                ];
                for (tab, label) in tab_defs {
                    spawn_tab_pill(
                        tabs,
                        label,
                        active_tab == tab,
                        UiAction::SelectSettingsTab(tab),
                    );
                }
            });

            match active_tab {
                SettingsTab::Display => display_hud::spawn_display_tab(root, settings),
                SettingsTab::Graphics => graphics::spawn_graphics_tab(root, settings),
                SettingsTab::Hud => display_hud::spawn_hud_tab(root, settings),
                SettingsTab::Audio => audio_save::spawn_audio_tab(root, settings),
                SettingsTab::SaveData => audio_save::spawn_save_data_tab(root, save_state),
            }
        },
    );
}

pub(super) fn spawn_settings_footer(root: &mut ChildSpawnerCommands) {
    root.spawn((
        Node {
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            padding: UiRect::top(Val::Px(10.0)),
            border: UiRect::top(Val::Px(1.0)),
            ..default()
        },
        BorderColor {
            top: DIM_BORDER,
            ..default()
        },
    ))
    .with_children(|footer| {
        spawn_action_button(
            footer,
            "RESET DEFAULTS",
            UiButtonStyle::amber(),
            Color::srgb(1.0, 0.85, 0.45),
            UiAction::ResetSettings,
        );
        spawn_action_button(
            footer,
            "CLOSE [ESC]",
            UiButtonStyle::primary(),
            Color::srgb(0.45, 0.96, 1.0),
            UiAction::CloseModal,
        );
    });
}

pub(super) fn spawn_action_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    style: UiButtonStyle,
    text_color: Color,
    action: UiAction,
) {
    spawn_styled_button_with(
        parent,
        label,
        style,
        12.0,
        UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
        Some(text_color),
        action,
    );
}

pub(super) fn spawn_setting_row(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    subtitle: &str,
    build_pills: impl FnOnce(&mut ChildSpawnerCommands),
) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(16.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(6.0)),
                ..default()
            },
            BackgroundColor(CARD_BG),
            BorderColor::all(DIM_BORDER),
        ))
        .with_children(|row| {
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                flex_shrink: 1.0,
                ..default()
            })
            .with_children(|left| {
                spawn_label(left, title, 13.0, Color::srgb(0.92, 0.97, 1.0));
                spawn_label(left, subtitle, 10.5, Color::srgb(0.60, 0.72, 0.84));
            });

            row.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::FlexEnd,
                column_gap: Val::Px(6.0),
                row_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(build_pills);
        });
}

pub(super) fn spawn_on_off_row(
    parent: &mut ChildSpawnerCommands,
    title: &str,
    subtitle: &str,
    enabled: bool,
    make_action: impl Fn(bool) -> UiAction,
) {
    spawn_setting_row(parent, title, subtitle, |pills| {
        spawn_preset_pill(pills, "ON", enabled, make_action(true));
        spawn_preset_pill(pills, "OFF", !enabled, make_action(false));
    });
}

pub(super) fn spawn_preset_pill(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    selected: bool,
    action: UiAction,
) {
    spawn_tab_pill(parent, label, selected, action);
}

pub(super) fn spawn_stepper_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    enabled: bool,
    action: UiAction,
) {
    let style = if enabled {
        UiButtonStyle::primary()
    } else {
        UiButtonStyle::disabled()
    };
    parent
        .spawn((
            UiButton,
            Hovered::default(),
            action,
            style,
            UiTransform::IDENTITY,
            Node {
                min_width: Val::Px(30.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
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
                Pickable::IGNORE,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(if enabled {
                    Color::srgb(0.95, 1.0, 1.0)
                } else {
                    Color::srgb(0.45, 0.52, 0.62)
                }),
            ));
        });
}
