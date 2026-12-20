//! Mandatory first-launch graphics preset picker modal (`SELECT GRAPHICS PRESET`).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::settings::{ALL_GRAPHICS_PRESETS, GraphicsPreset, GraphicsSettings};

use super::super::UiAction;
use super::super::theme::{
    AMBER_BORDER, CARD_BG, CYAN_BORDER, EMERALD_BORDER, UiButtonStyle, active_glow_shadow,
};
use super::super::widgets::{ModalShellConfig, spawn_label, spawn_modal_shell, spawn_stat_row};

pub(crate) fn spawn_first_boot_graphics_modal(commands: &mut Commands) {
    spawn_modal_shell(
        commands,
        ModalShellConfig::medium("SELECT GRAPHICS PRESET", 96.0, 860.0),
        |_| {},
        |root| {
            spawn_label(
                root,
                "Choose a visual preset for this machine. Your choice is saved automatically and every effect can be toggled anytime in Settings [O] -> Graphics.",
                12.5,
                Color::srgb(0.80, 0.90, 0.98),
            );

            root.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(12.0),
                align_items: AlignItems::Stretch,
                ..default()
            })
            .with_children(|row| {
                for preset in ALL_GRAPHICS_PRESETS {
                    spawn_preset_card(row, preset);
                }
            });
        },
    );
}

fn spawn_preset_card(parent: &mut ChildSpawnerCommands, preset: GraphicsPreset) {
    let (border_color, accent_color, badge_text, btn_style, btn_label) = match preset {
        GraphicsPreset::Quality => (
            CYAN_BORDER,
            Color::srgb(0.45, 0.96, 1.0),
            "MAX EYE-CANDY",
            UiButtonStyle::primary(),
            "USE QUALITY",
        ),
        GraphicsPreset::Balanced => (
            EMERALD_BORDER,
            Color::srgb(0.42, 0.98, 0.68),
            "RECOMMENDED",
            UiButtonStyle::emerald(),
            "USE BALANCED",
        ),
        GraphicsPreset::Performance => (
            AMBER_BORDER,
            Color::srgb(1.0, 0.85, 0.40),
            "MAX FPS / LARGE BATTLES",
            UiButtonStyle::amber(),
            "USE PERFORMANCE",
        ),
    };

    let bloom = preset.default_bloom_preset();
    let gfx = GraphicsSettings::from_preset(preset);

    let mut card_cmd = parent.spawn((
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            padding: UiRect::all(Val::Px(14.0)),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceBetween,
            row_gap: Val::Px(12.0),
            border: UiRect::all(Val::Px(if preset == GraphicsPreset::Balanced {
                2.0
            } else {
                1.0
            })),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(CARD_BG),
        BorderColor::all(border_color),
    ));
    if preset == GraphicsPreset::Balanced {
        card_cmd.insert(active_glow_shadow(EMERALD_BORDER));
    }

    card_cmd.with_children(|card| {
        // Upper section: badge, title, summary, and live derived effect specs
        card.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            ..default()
        })
        .with_children(|top| {
            top.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            })
            .with_children(|hdr| {
                spawn_label(hdr, badge_text, 10.5, accent_color);
                spawn_label(
                    hdr,
                    &preset.label().to_uppercase(),
                    16.0,
                    Color::srgb(0.95, 0.98, 1.0),
                );
            });

            spawn_label(top, preset.summary(), 11.5, Color::srgb(0.74, 0.85, 0.94));

            top.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                padding: UiRect::top(Val::Px(4.0)),
                ..default()
            })
            .with_children(|specs| {
                let value_color = Color::srgb(0.92, 0.97, 1.0);
                spawn_stat_row(specs, "Bloom", bloom.label(), value_color);
                spawn_stat_row(
                    specs,
                    "Backdrops",
                    gfx.backdrop_quality.label(),
                    value_color,
                );
                spawn_stat_row(
                    specs,
                    "Hex Shields",
                    gfx.shield_shaders.label(),
                    value_color,
                );
                spawn_stat_row(specs, "Trails", gfx.engine_ribbons.label(), value_color);
                spawn_stat_row(specs, "Light Pools", gfx.light_pools.label(), value_color);
                spawn_stat_row(
                    specs,
                    "Articulated Parts",
                    if gfx.articulated_parts { "ON" } else { "OFF" },
                    value_color,
                );
                spawn_stat_row(specs, "VFX Density", gfx.vfx_density.label(), value_color);
            });
        });

        // Full-width bottom CTA button
        card.spawn((
            UiButton,
            Hovered::default(),
            UiAction::ChooseFirstBootGraphicsPreset(preset),
            btn_style,
            UiTransform::IDENTITY,
            Node {
                width: Val::Percent(100.0),
                align_self: AlignSelf::Stretch,
                padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(btn_style.normal_bg),
            BorderColor::all(btn_style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                Pickable::IGNORE,
                Text::new(btn_label),
                TextFont {
                    font_size: FontSize::Px(12.5),
                    ..default()
                },
                TextColor(accent_color),
            ));
        });
    });
}
