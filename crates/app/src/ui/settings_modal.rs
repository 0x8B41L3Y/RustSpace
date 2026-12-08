//! Tabbed Settings Modal UI (`DISPLAY` | `AUDIO` | `SAVE / DATA`).

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use domain::settings::{
    BloomPreset, CAMERA_ZOOM_PRESETS, DisplaySettings, FpsLimit, MASTER_VOLUME_PRESETS,
    UI_SCALE_MAX, UI_SCALE_MIN, UI_SCALE_STEP,
};

use crate::audio::AudioCategory;
use crate::save_io::{AUTOSAVE_PATH, SAVES_DIR, SaveRuntimeState};

use super::theme::{
    BACKDROP_BG, CARD_BG, CYAN_BORDER, DIM_BORDER, FLASH_RED, MODAL_BG, UiButtonStyle,
    active_glow_shadow, modal_shadow,
};
use super::{ModalRoot, SettingsTab, UiAction, spawn_small_button};

pub(super) fn spawn_settings_modal(
    commands: &mut Commands,
    active_tab: SettingsTab,
    settings: &DisplaySettings,
    save_state: &SaveRuntimeState,
) {
    commands
        .spawn((
            ModalRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                bottom: Val::Px(0.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            BackgroundColor(BACKDROP_BG),
            GlobalZIndex(20),
        ))
        .with_children(|backdrop| {
            backdrop
                .spawn((
                    Node {
                        width: Val::Percent(88.0),
                        max_width: Val::Px(780.0),
                        max_height: Val::Percent(92.0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(18.0)),
                        row_gap: Val::Px(12.0),
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::all(Val::Px(8.0)),
                        ..default()
                    },
                    BackgroundColor(MODAL_BG),
                    BorderColor::all(CYAN_BORDER),
                    modal_shadow(),
                ))
                .with_children(|root| {
                    // Header bar
                    root.spawn((
                        Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::bottom(Val::Px(10.0)),
                            border: UiRect::bottom(Val::Px(1.0)),
                            ..default()
                        },
                        BorderColor {
                            bottom: DIM_BORDER,
                            ..default()
                        },
                    ))
                    .with_children(|hdr| {
                        hdr.spawn((
                            Text::new("SETTINGS & DATA"),
                            TextFont {
                                font_size: FontSize::Px(16.0),
                                ..default()
                            },
                            TextColor(Color::srgb(0.45, 0.96, 1.0)),
                        ));

                        spawn_small_button(hdr, "CLOSE [ESC]", UiAction::CloseModal);
                    });

                    // Clean tab bar: DISPLAY | AUDIO | SAVE / DATA
                    root.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(8.0),
                        ..default()
                    })
                    .with_children(|tabs| {
                        let tab_defs = [
                            (SettingsTab::Display, "DISPLAY"),
                            (SettingsTab::Audio, "AUDIO"),
                            (SettingsTab::SaveData, "SAVE / DATA"),
                        ];
                        for (tab, label) in tab_defs {
                            spawn_preset_pill(
                                tabs,
                                label,
                                active_tab == tab,
                                UiAction::SelectSettingsTab(tab),
                            );
                        }
                    });

                    match active_tab {
                        SettingsTab::Display => spawn_display_tab(root, settings),
                        SettingsTab::Audio => spawn_audio_tab(root, settings),
                        SettingsTab::SaveData => spawn_save_data_tab(root, save_state),
                    }
                });
        });
}

fn spawn_display_tab(root: &mut ChildSpawnerCommands, settings: &DisplaySettings) {
    // Row 1: UI Scale 10% Stepper ([ - ]  100%  [ + ])
    let clean_scale = settings.sanitized().ui_scale;
    let at_min = clean_scale <= UI_SCALE_MIN + 0.01;
    let at_max = clean_scale >= UI_SCALE_MAX - 0.01;
    spawn_setting_row(
        root,
        &format!("UI Scale ({:.0}%)", clean_scale * 100.0),
        "Scales HUD and modal interfaces in 10% steps (80%–150%) without changing window resolution.",
        |controls| {
            spawn_stepper_button(
                controls,
                "-",
                !at_min,
                UiAction::SetUiScale((clean_scale - UI_SCALE_STEP).max(UI_SCALE_MIN)),
            );
            controls
                .spawn((
                    Node {
                        min_width: Val::Px(56.0),
                        padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.05, 0.09, 0.16, 0.95)),
                    BorderColor::all(CYAN_BORDER),
                ))
                .with_children(|pill| {
                    pill.spawn((
                        Text::new(format!("{:.0}%", clean_scale * 100.0)),
                        TextFont {
                            font_size: FontSize::Px(11.5),
                            ..default()
                        },
                        TextColor(Color::srgb(0.95, 1.0, 1.0)),
                    ));
                });
            spawn_stepper_button(
                controls,
                "+",
                !at_max,
                UiAction::SetUiScale((clean_scale + UI_SCALE_STEP).min(UI_SCALE_MAX)),
            );
        },
    );

    // Row 2: Camera Zoom
    spawn_setting_row(
        root,
        &format!("Camera Zoom ({:.2}x)", settings.camera_zoom),
        "Adjusts battlefield view distance (also controllable with Mouse Wheel).",
        |pills| {
            let zoom_labels = [
                (CAMERA_ZOOM_PRESETS[0], "Close (0.75x)"),
                (CAMERA_ZOOM_PRESETS[1], "Normal (1.0x)"),
                (CAMERA_ZOOM_PRESETS[2], "Wide (1.25x)"),
                (CAMERA_ZOOM_PRESETS[3], "Tactical (1.5x)"),
            ];
            for (zoom, label) in zoom_labels {
                let selected = (settings.camera_zoom - zoom).abs() < 0.02;
                spawn_preset_pill(pills, label, selected, UiAction::SetCameraZoom(zoom));
            }
        },
    );

    // Row 3: Framerate Limit
    spawn_setting_row(
        root,
        "Framerate Limit",
        "VSync locks to monitor refresh; explicit caps reduce power & fan noise.",
        |pills| {
            let limits = [
                FpsLimit::Vsync,
                FpsLimit::Cap30,
                FpsLimit::Cap60,
                FpsLimit::Cap90,
                FpsLimit::Cap120,
                FpsLimit::Uncapped,
            ];
            for limit in limits {
                let selected = settings.fps_limit == limit;
                spawn_preset_pill(pills, limit.label(), selected, UiAction::SetFpsLimit(limit));
            }
        },
    );

    // Row 4: HDR Bloom
    spawn_setting_row(
        root,
        "HDR Bloom",
        "Controls neon glow intensity around ships, beams, and explosions.",
        |pills| {
            let presets = [
                BloomPreset::Off,
                BloomPreset::Subtle,
                BloomPreset::Normal,
                BloomPreset::High,
            ];
            for preset in presets {
                let selected = settings.bloom_preset == preset;
                spawn_preset_pill(
                    pills,
                    preset.label(),
                    selected,
                    UiAction::SetBloomPreset(preset),
                );
            }
        },
    );

    // Row 5: Screen Shake
    spawn_setting_row(
        root,
        "Screen Shake",
        "Camera recoil impulse on heavy weapon discharges such as Railgun shots.",
        |pills| {
            spawn_preset_pill(
                pills,
                "ON",
                settings.screen_shake,
                UiAction::SetScreenShake(true),
            );
            spawn_preset_pill(
                pills,
                "OFF",
                !settings.screen_shake,
                UiAction::SetScreenShake(false),
            );
        },
    );

    // Row 6: FPS Counter
    spawn_setting_row(
        root,
        "FPS Counter",
        "Shows a compact live FPS and frame-time telemetry pill on the HUD.",
        |pills| {
            spawn_preset_pill(
                pills,
                "ON",
                settings.show_fps_overlay,
                UiAction::SetShowFpsOverlay(true),
            );
            spawn_preset_pill(
                pills,
                "OFF",
                !settings.show_fps_overlay,
                UiAction::SetShowFpsOverlay(false),
            );
        },
    );

    // Row 7: Floating Damage Numbers
    spawn_setting_row(
        root,
        "Floating Damage Numbers",
        "Displays crisp world-space hit damage and loot pickup pop-ups during combat.",
        |pills| {
            spawn_preset_pill(
                pills,
                "ON",
                settings.show_damage_numbers,
                UiAction::SetShowDamageNumbers(true),
            );
            spawn_preset_pill(
                pills,
                "OFF",
                !settings.show_damage_numbers,
                UiAction::SetShowDamageNumbers(false),
            );
        },
    );

    // Footer actions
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

fn spawn_audio_tab(root: &mut ChildSpawnerCommands, settings: &DisplaySettings) {
    let audio = &settings.audio;

    // Row 1: Master Audio ON/OFF
    spawn_setting_row(
        root,
        "Master Audio",
        "Global mute switch for all procedurally synthesized sci-fi sound effects.",
        |pills| {
            spawn_preset_pill(
                pills,
                "ON",
                audio.master_enabled,
                UiAction::SetAudioMasterEnabled(true),
            );
            spawn_preset_pill(
                pills,
                "OFF",
                !audio.master_enabled,
                UiAction::SetAudioMasterEnabled(false),
            );
        },
    );

    // Row 2: Master Volume presets
    spawn_setting_row(
        root,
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
        spawn_setting_row(root, title, subtitle, |pills| {
            spawn_preset_pill(
                pills,
                "ON",
                enabled,
                UiAction::SetAudioCategory {
                    category,
                    enabled: true,
                },
            );
            spawn_preset_pill(
                pills,
                "OFF",
                !enabled,
                UiAction::SetAudioCategory {
                    category,
                    enabled: false,
                },
            );
        });
    }

    // Footer actions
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

fn spawn_save_data_tab(root: &mut ChildSpawnerCommands, save_state: &SaveRuntimeState) {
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
        card.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            max_height: Val::Px(230.0),
            overflow: Overflow::scroll_y(),
            ..default()
        })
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

fn spawn_action_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    style: UiButtonStyle,
    text_color: Color,
    action: UiAction,
) {
    parent
        .spawn((
            UiButton,
            Hovered::default(),
            action,
            style,
            UiTransform::IDENTITY,
            Node {
                padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextColor(text_color),
            ));
        });
}

fn spawn_setting_row(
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
                left.spawn((
                    Text::new(title),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextColor(Color::srgb(0.92, 0.97, 1.0)),
                ));
                left.spawn((
                    Text::new(subtitle),
                    TextFont {
                        font_size: FontSize::Px(10.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.60, 0.72, 0.84)),
                ));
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

fn spawn_preset_pill(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    selected: bool,
    action: UiAction,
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
    if selected {
        cmd.insert(active_glow_shadow(CYAN_BORDER));
    }
    cmd.with_children(|btn| {
        btn.spawn((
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

fn spawn_stepper_button(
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
