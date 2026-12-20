//! `AUDIO` and `SAVE / DATA` tab builders for the Settings modal.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::settings::{DisplaySettings, MASTER_VOLUME_PRESETS};

use crate::audio::AudioCategory;
use crate::save_io::{AUTOSAVE_PATH, SAVES_DIR, SaveRuntimeState};

use super::super::theme::{CARD_BG, DIM_BORDER, FLASH_RED, UiButtonStyle};
use super::super::widgets::spawn_small_button;
use super::super::{UiAction, UiScrollable};
use super::{
    spawn_action_button, spawn_on_off_row, spawn_preset_pill, spawn_setting_row,
    spawn_settings_footer,
};

pub(super) fn spawn_audio_tab(root: &mut ChildSpawnerCommands, settings: &DisplaySettings) {
    let audio = &settings.audio;

    root.spawn((
        UiScrollable,
        Hovered::default(),
        Node {
            width: Val::Percent(100.0),
            max_height: Val::Px(500.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ))
    .with_children(|list| {
        // Row 1: Master Audio ON/OFF
        spawn_on_off_row(
            list,
            "Master Audio",
            "Global mute switch for all procedurally synthesized sci-fi sound effects.",
            audio.master_enabled,
            UiAction::SetAudioMasterEnabled,
        );

        // Row 2: Master Volume presets
        spawn_setting_row(
            list,
            &format!("Master Volume ({:.0}%)", audio.master_volume * 100.0),
            "Scales playback gain for all enabled audio categories.",
            |pills| {
                for vol in MASTER_VOLUME_PRESETS {
                    let selected = (audio.master_volume - vol).abs() < 0.01;
                    let label = format!("{:.0}%", vol * 100.0);
                    spawn_preset_pill(pills, &label, selected, UiAction::SetAudioMasterVolume(vol));
                }
            },
        );

        // Per-category ON/OFF rows (toggling ON plays a representative sample sound)
        let category_rows = [
            (
                AudioCategory::Weapons,
                "Weapons & Lasers",
                "Pulse, Flak, Railgun, and Mortar primary weapon discharges.",
                audio.weapons_sfx,
            ),
            (
                AudioCategory::Explosions,
                "Explosions & Detonations",
                "Alien destruction, Homing Rocket, Mortar, and Proximity Mine blasts.",
                audio.explosions_sfx,
            ),
            (
                AudioCategory::Abilities,
                "Abilities (Dash / EMP / Rockets / Zaps)",
                "Rocket launches, Micro-Warp Dash, EMP shockwave, Chain Lightning, SAB, Thorns.",
                audio.abilities_sfx,
            ),
            (
                AudioCategory::LootAndWarp,
                "Loot Pickups & Jump Gates",
                "Bonus Box / Cargo chimes and Jump Gate sector warp sweeps.",
                audio.loot_and_warp_sfx,
            ),
            (
                AudioCategory::DamageAlerts,
                "Damage & Respawn Alerts",
                "Player shield/hull hit feedback and base respawn boot-up chime.",
                audio.damage_alerts_sfx,
            ),
            (
                AudioCategory::Ui,
                "UI Hover, Clicks & Chimes",
                "Button hover ticks, tactile clicks, purchase chimes, and error buzzes.",
                audio.ui_sfx,
            ),
        ];

        for (category, title, subtitle, enabled) in category_rows {
            spawn_on_off_row(list, title, subtitle, enabled, move |flag| {
                UiAction::SetAudioCategory {
                    category,
                    enabled: flag,
                }
            });
        }
    });

    spawn_settings_footer(root);
}

pub(super) fn spawn_save_data_tab(root: &mut ChildSpawnerCommands, save_state: &SaveRuntimeState) {
    // 1. Manual Save & Export Row
    spawn_setting_row(
        root,
        "Save & Export",
        &format!("Auto-saves to ./{AUTOSAVE_PATH} on warp, hull swap, shop exit, and every 60s."),
        |actions| {
            spawn_action_button(
                actions,
                "SAVE NOW",
                UiButtonStyle::emerald(),
                Color::srgb(0.45, 1.0, 0.72),
                UiAction::SaveNow,
            );
            spawn_action_button(
                actions,
                "EXPORT SAVE",
                UiButtonStyle::primary(),
                Color::srgb(0.45, 0.96, 1.0),
                UiAction::ExportSave,
            );
        },
    );

    // 2. Import Save List Card
    root.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(10.0)),
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(CARD_BG),
        BorderColor::all(DIM_BORDER),
    ))
    .with_children(|card| {
        card.spawn(Node {
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|hdr| {
            hdr.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            })
            .with_children(|left| {
                left.spawn((
                    Text::new("IMPORT SAVE"),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.92, 0.97, 1.0)),
                ));
                left.spawn((
                    Text::new(format!(
                        "Validated checksum & schema scan of ./{SAVES_DIR}/*.json"
                    )),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.60, 0.72, 0.84)),
                ));
            });

            spawn_small_button(hdr, "REFRESH LIST", UiAction::RefreshSaveList);
        });

        // File listing container (capped height so modal stays compact)
        card.spawn((
            UiScrollable,
            Hovered::default(),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                max_height: Val::Px(230.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|list| {
            if save_state.cached_save_files.is_empty() {
                list.spawn((
                    Text::new(format!(
                        "No save files found in ./{SAVES_DIR}/. Click SAVE NOW or drop a .json save file into ./{SAVES_DIR}/ and click REFRESH LIST."
                    )),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.62, 0.72, 0.82)),
                ));
            } else {
                for entry in &save_state.cached_save_files {
                    let kb = (entry.size_bytes as f32 / 1024.0).max(0.1);
                    list.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            border_radius: BorderRadius::all(Val::Px(4.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.05, 0.08, 0.14, 0.92)),
                        BorderColor::all(DIM_BORDER),
                    ))
                    .with_children(|row| {
                        row.spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(1.0),
                            ..default()
                        })
                        .with_children(|info| {
                            info.spawn((
                                Text::new(entry.filename.clone()),
                                TextFont {
                                    font_size: FontSize::Px(12.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.90, 0.97, 1.0)),
                            ));
                            info.spawn((
                                Text::new(format!("{kb:.1} KB")),
                                TextFont {
                                    font_size: FontSize::Px(10.0),
                                    ..default()
                                },
                                TextColor(Color::srgb(0.55, 0.68, 0.80)),
                            ));
                        });

                        spawn_action_button(
                            row,
                            "IMPORT",
                            UiButtonStyle::primary(),
                            Color::srgb(0.45, 0.96, 1.0),
                            UiAction::ImportSaveFile(entry.filename.clone()),
                        );
                    });
                }
            }
        });
    });

    // 3. Danger Zone: 2-click Reset Progress
    root.spawn((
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
        BackgroundColor(Color::srgba(0.14, 0.05, 0.07, 0.85)),
        BorderColor::all(FLASH_RED.with_alpha(0.55)),
    ))
    .with_children(|row| {
        row.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            flex_shrink: 1.0,
            ..default()
        })
        .with_children(|left| {
            left.spawn((
                Text::new("Reset Progress"),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.72, 0.74)),
            ));
            left.spawn((
                Text::new(if save_state.reset_confirm_armed {
                    "Click CONFIRM RESET? again to wipe progress and overwrite autosave.json."
                } else {
                    "Resets credits, scrap, ship hulls, equipment, and returns to Frontier Bay."
                }),
                TextFont {
                    font_size: FontSize::Px(10.5),
                    ..default()
                },
                TextColor(Color::srgb(0.86, 0.62, 0.66)),
            ));
        });

        let (label, style, text_color) = if save_state.reset_confirm_armed {
            (
                "CONFIRM RESET?",
                UiButtonStyle::danger(),
                Color::srgb(1.0, 0.92, 0.92),
            )
        } else {
            (
                "RESET PROGRESS",
                UiButtonStyle::amber(),
                Color::srgb(1.0, 0.85, 0.45),
            )
        };
        spawn_action_button(row, label, style, text_color, UiAction::ResetProgressClick);
    });

    // Footer
    root.spawn((
        Node {
            justify_content: JustifyContent::FlexEnd,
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
            "CLOSE [ESC]",
            UiButtonStyle::primary(),
            Color::srgb(0.45, 0.96, 1.0),
            UiAction::CloseModal,
        );
    });
}
