//! `DISPLAY` and `HUD` tab builders for the Settings modal.

use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::settings::{
    ALL_MINIMAP_SIZES, CAMERA_ZOOM_PRESETS, DisplaySettings, FpsLimit, UI_SCALE_MAX, UI_SCALE_MIN,
    UI_SCALE_STEP,
};

use super::super::theme::{CYAN_BORDER, UiButtonStyle};
use super::super::widgets::spawn_styled_button;
use super::super::{UiAction, UiScrollable};
use super::{
    spawn_on_off_row, spawn_preset_pill, spawn_setting_row, spawn_settings_footer,
    spawn_stepper_button,
};

pub(super) fn spawn_display_tab(root: &mut ChildSpawnerCommands, settings: &DisplaySettings) {
    // Row 1: UI Scale 10% Stepper ([ - ]  100%  [ + ])
    let clean_scale = settings.sanitized().ui_scale;
    let at_min = clean_scale <= UI_SCALE_MIN + 0.01;
    let at_max = clean_scale >= UI_SCALE_MAX - 0.01;
    spawn_setting_row(
        root,
        &format!("UI Scale ({:.0}%)", clean_scale * 100.0),
        "Scales HUD and modal interfaces in 10% steps (80%–150%) without changing window resolution.",
        |controls| {
            controls
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::NoWrap,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|stepper| {
                    spawn_stepper_button(
                        stepper,
                        "-",
                        !at_min,
                        UiAction::SetUiScale((clean_scale - UI_SCALE_STEP).max(UI_SCALE_MIN)),
                    );
                    stepper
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
                        stepper,
                        "+",
                        !at_max,
                        UiAction::SetUiScale((clean_scale + UI_SCALE_STEP).min(UI_SCALE_MAX)),
                    );
                });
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

    spawn_settings_footer(root);
}

pub(super) fn spawn_hud_tab(root: &mut ChildSpawnerCommands, settings: &DisplaySettings) {
    let hud = &settings.hud;
    let (mw, mh) = hud.minimap_size.dimensions();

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
        // Row 1: Minimap Size
        spawn_setting_row(
            list,
            &format!("Minimap Size ({mw:.0} × {mh:.0})"),
            "Resizes the tactical minimap (also adjustable live via - / + in its top corner).",
            |pills| {
                for size in ALL_MINIMAP_SIZES {
                    let selected = hud.minimap_size == size;
                    spawn_preset_pill(
                        pills,
                        size.label(),
                        selected,
                        UiAction::SetMinimapSize(size),
                    );
                }
            },
        );

        // Row 2: Ship Hull & Shield Bars
        spawn_on_off_row(
            list,
            "Ship Hull & Shield Bars",
            "Shows HULL and SHLD bars in the top-left telemetry card (world bars over your ship stay active).",
            hud.show_ship_bars,
            UiAction::SetShowShipBars,
        );

        // Row 3: Fleet Command Strip
        spawn_on_off_row(
            list,
            "Fleet Command Strip",
            "Shows the bottom-left Fleet Stance & Selected Units panel (Z/X/V, Q, and 1–4 hotkeys still work).",
            hud.show_fleet_strip,
            UiAction::SetShowFleetStrip,
        );

        // Row 4: Mode Pill ([PILOT • TAB])
        spawn_on_off_row(
            list,
            "Mode Pill ([PILOT • TAB])",
            "Shows the top-center Pilot / Tactical Command mode button (Tab still toggles modes).",
            hud.show_mode_pill,
            UiAction::SetShowModePill,
        );

        // Row 5: Controls Button ([? CONTROLS])
        spawn_on_off_row(
            list,
            "Controls Button ([? CONTROLS])",
            "Shows the top-left controls reference toggle button.",
            hud.show_controls_button,
            UiAction::SetShowControlsButton,
        );

        // Row 6: FPS Counter (relocated from DISPLAY)
        spawn_on_off_row(
            list,
            "FPS Counter",
            "Shows a compact live FPS and frame-time telemetry pill on the HUD.",
            settings.show_fps_overlay,
            UiAction::SetShowFpsOverlay,
        );

        // Row 7: Floating Damage Numbers (relocated from DISPLAY)
        spawn_on_off_row(
            list,
            "Floating Damage Numbers",
            "Displays crisp world-space hit damage and loot pickup pop-ups during combat.",
            settings.show_damage_numbers,
            UiAction::SetShowDamageNumbers,
        );

        // Row 8: Hover Tooltips
        spawn_on_off_row(
            list,
            "Hover Tooltips",
            "Shows live stat tooltips when hovering Shop, Hangar, and HUD controls.",
            settings.show_tooltips,
            UiAction::SetShowTooltips,
        );

        // Row 9: Contextual Hints
        spawn_on_off_row(
            list,
            "Contextual Hints",
            "Shows one-shot contextual guidance banners when opening key screens.",
            settings.show_hints,
            UiAction::SetShowHints,
        );

        // Row 10: Reset Seen Hints
        spawn_setting_row(
            list,
            "Reset Contextual Hints",
            "Clears seen one-shot hints so they replay without resetting quest or save progress.",
            |btns| {
                spawn_styled_button(
                    btns,
                    "RESET HINTS",
                    UiButtonStyle::amber(),
                    UiAction::ResetHints,
                );
            },
        );
    });

    spawn_settings_footer(root);
}
