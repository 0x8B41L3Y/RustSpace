//! Collapsible top-right `[DEV ~]` developer toolbar.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use sim::DevCommandMessage;

use super::{BTN_NORMAL, PANEL_BG, UiAction, spawn_small_button};

#[derive(Component)]
pub(super) struct DevBarPanel;

pub(super) fn spawn_dev_bar(commands: &mut Commands) {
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
            col.spawn((
                UiButton,
                Hovered::default(),
                UiAction::ToggleDevBar,
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(BTN_NORMAL),
                BorderColor::all(Color::srgb(1.0, 0.65, 0.2)),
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

            col.spawn((
                DevBarPanel,
                Node {
                    display: Display::None,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.0),
                    padding: UiRect::all(Val::Px(8.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(PANEL_BG),
                BorderColor::all(Color::srgb(1.0, 0.65, 0.2)),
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
            });
        });
}
