//! Collapsible top-right `[DEV ~]` developer toolbar.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use sim::DevCommandMessage;

use super::theme::{AMBER_BORDER, PANEL_BG, UiButtonStyle, panel_shadow};
use super::{UiAction, spawn_small_button};

#[derive(Component)]
pub(super) struct DevBarPanel;

pub(super) fn spawn_dev_bar(commands: &mut Commands) {
    let toggle_style = UiButtonStyle::amber();

    commands
        .spawn(Node {
            position_type: PositionType::Absolute,
            right: Val::Px(12.0),
            top: Val::Px(12.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexEnd,
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|col| {
            col.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|row| {
                let empire_style = UiButtonStyle::primary();
                row.spawn((
                    UiButton,
                    Hovered::default(),
                    UiAction::OpenEmpire,
                    empire_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(empire_style.normal_bg),
                    BorderColor::all(empire_style.normal_border),
                ))
                .with_children(|btn| {
                    btn.spawn((
                        Text::new("[EMPIRE • M]"),
                        TextFont {
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.45, 0.96, 1.0)),
                    ));
                });

                let settings_style = UiButtonStyle::primary();
                row.spawn((
                    UiButton,
                    Hovered::default(),
                    UiAction::OpenSettings,
                    settings_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(settings_style.normal_bg),
                    BorderColor::all(settings_style.normal_border),
                ))
                .with_children(|btn| {
                    btn.spawn((
                        Text::new("[⚙ SETTINGS]"),
                        TextFont {
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.45, 0.96, 1.0)),
                    ));
                });

                row.spawn((
                    UiButton,
                    Hovered::default(),
                    UiAction::ToggleDevBar,
                    toggle_style,
                    UiTransform::IDENTITY,
                    Node {
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(toggle_style.normal_bg),
                    BorderColor::all(toggle_style.normal_border),
                ))
                .with_children(|btn| {
                    btn.spawn((
                        Text::new("[DEV ~]"),
                        TextFont {
                            font_size: FontSize::Px(12.0),
                            ..default()
                        },
                        TextColor(Color::srgb(1.0, 0.8, 0.35)),
                    ));
                });
            });

            col.spawn((
                DevBarPanel,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(8.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(AMBER_BORDER),
                panel_shadow(),
            ))
            .with_children(|bar| {
                spawn_small_button(
                    bar,
                    "+100k C & +200 Scrap",
                    UiAction::Dev(DevCommandMessage::AddResources {
                        credits: 100_000,
                        scrap: 200,
                    }),
                );
                spawn_small_button(
                    bar,
                    "Refill All Ammo",
                    UiAction::Dev(DevCommandMessage::RefillAllAmmo),
                );
                spawn_small_button(bar, "Full Heal", UiAction::Dev(DevCommandMessage::FullHeal));
                spawn_small_button(
                    bar,
                    "Spawn Juggernaut",
                    UiAction::Dev(DevCommandMessage::SpawnJuggernautNearPlayer),
                );
                spawn_small_button(
                    bar,
                    "Spawn Boss",
                    UiAction::Dev(DevCommandMessage::SpawnBoss(None)),
                );
                spawn_small_button(
                    bar,
                    "Spawn Test Wing",
                    UiAction::Dev(DevCommandMessage::SpawnTestFleetWing),
                );
                spawn_small_button(
                    bar,
                    "+2,000 Ore",
                    UiAction::Dev(DevCommandMessage::GrantIndustryResources),
                );
                spawn_small_button(
                    bar,
                    "Spawn Garrison Army (+24)",
                    UiAction::Dev(DevCommandMessage::SpawnGarrisonArmy),
                );
            });
        });
}
