//! Minimap UI container spawning, resize layout sync, and click-to-pan input handling.

use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use bevy::window::PrimaryWindow;
use domain::settings::{
    DisplaySettings, MinimapSize, minimap_top_left_to_world, world_rect_to_minimap,
};
use sim::{PlayerInput, WorldConfig, to_bevy_vec2};

use crate::camera::LiveCameraState;
use crate::input::ControlMode;
use crate::settings::AppSettings;

use super::super::theme::{CYAN_BORDER, UiButtonStyle, panel_shadow};
use super::super::{ActiveModal, BlocksWorldInput, UiAction, UiState};
use super::{
    MinimapContainer, MinimapPanState, MinimapPlayerDot, MinimapResizeButton,
    MinimapResizeButtonText, MinimapSafeZoneBox, MinimapViewportBox, MinimapWaypointLine,
    MinimapWaypointMarker,
};

pub(in super::super) fn spawn_minimap(
    commands: &mut Commands,
    config: &WorldConfig,
    settings: &DisplaySettings,
) {
    let size = settings.hud.minimap_size;
    let (map_w, map_h) = size.dimensions();
    let bounds = config.world_bounds();
    let (sz_left, sz_bottom, sz_w, sz_h) =
        world_rect_to_minimap(config.safe_zone_rect(), bounds, map_w, map_h);
    let dot_size = (5.0 * size.blip_scale()).round();

    commands
        .spawn((
            MinimapContainer,
            BlocksWorldInput,
            Hovered::default(),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(12.0),
                width: Val::Px(map_w),
                height: Val::Px(map_h),
                border: UiRect::all(Val::Px(1.5)),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.04, 0.08, 0.88)),
            BorderColor::all(CYAN_BORDER),
            panel_shadow(),
        ))
        .with_children(|map| {
            // Base Safe Zone box on minimap (hidden when sector has no safe zone)
            map.spawn((
                MinimapSafeZoneBox,
                Pickable::IGNORE,
                ZIndex(2),
                Node {
                    position_type: PositionType::Absolute,
                    display: if config.has_safe_zone {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    left: Val::Px(sz_left),
                    bottom: Val::Px(sz_bottom),
                    width: Val::Px(sz_w),
                    height: Val::Px(sz_h),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.1, 0.9, 0.45, 0.18)),
                BorderColor::all(Color::srgba(0.2, 1.0, 0.55, 0.8)),
            ));

            // Live camera viewport frame
            map.spawn((
                MinimapViewportBox,
                Pickable::IGNORE,
                ZIndex(10),
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(0.0),
                    height: Val::Px(0.0),
                    border: UiRect::all(Val::Px(1.0)),
                    border_radius: BorderRadius::all(Val::Px(1.5)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.40, 0.94, 1.0, 0.07)),
                BorderColor::all(Color::srgba(0.75, 0.98, 1.0, 0.82)),
            ));

            // Player cyan dot on minimap
            map.spawn((
                MinimapPlayerDot,
                Pickable::IGNORE,
                ZIndex(12),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(dot_size),
                    height: Val::Px(dot_size),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(Color::srgb(0.2, 1.0, 1.0)),
            ));

            // Faint autopilot route line from player dot to waypoint
            map.spawn((
                MinimapWaypointLine,
                Pickable::IGNORE,
                ZIndex(11),
                UiTransform::IDENTITY,
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(0.0),
                    height: Val::Px(1.5),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.30, 0.95, 1.0, 0.42)),
            ));

            // Pulsing cyan autopilot waypoint ring
            map.spawn((
                MinimapWaypointMarker,
                Pickable::IGNORE,
                ZIndex(13),
                Node {
                    position_type: PositionType::Absolute,
                    display: Display::None,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(8.0),
                    height: Val::Px(8.0),
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.25, 0.95, 1.0, 0.16)),
                BorderColor::all(Color::srgba(0.35, 0.98, 1.0, 0.95)),
            ));

            // Compact top-right `-` / `+` resize controls
            map.spawn((
                Pickable::IGNORE,
                ZIndex(20),
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(3.0),
                    right: Val::Px(3.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(3.0),
                    ..default()
                },
            ))
            .with_children(|row| {
                spawn_minimap_resize_button(
                    row,
                    false,
                    "-",
                    size.can_shrink(),
                    UiAction::ShrinkMinimap,
                );
                spawn_minimap_resize_button(row, true, "+", size.can_grow(), UiAction::GrowMinimap);
            });
        });
}

fn spawn_minimap_resize_button(
    parent: &mut ChildSpawnerCommands,
    is_grow: bool,
    label: &str,
    enabled: bool,
    action: UiAction,
) {
    let style = minimap_resize_btn_style(enabled);
    parent
        .spawn((
            MinimapResizeButton(is_grow),
            UiButton,
            Hovered::default(),
            action,
            style,
            UiTransform::IDENTITY,
            Node {
                width: Val::Px(17.0),
                height: Val::Px(15.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(3.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(style.normal_bg),
            BorderColor::all(style.normal_border),
        ))
        .with_children(|btn| {
            btn.spawn((
                MinimapResizeButtonText(is_grow),
                Pickable::IGNORE,
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(10.5),
                    ..default()
                },
                TextColor(minimap_resize_text_color(enabled)),
            ));
        });
}

const fn minimap_resize_btn_style(enabled: bool) -> UiButtonStyle {
    if enabled {
        UiButtonStyle {
            normal_bg: Color::srgba(0.05, 0.10, 0.18, 0.72),
            hover_bg: Color::srgba(0.12, 0.24, 0.38, 0.94),
            pressed_bg: Color::srgba(0.18, 0.42, 0.60, 0.98),
            normal_border: Color::srgba(0.20, 0.78, 0.95, 0.55),
            hover_border: Color::srgba(0.45, 0.96, 1.0, 0.95),
            disabled: false,
        }
    } else {
        UiButtonStyle {
            normal_bg: Color::srgba(0.04, 0.06, 0.10, 0.35),
            hover_bg: Color::srgba(0.04, 0.06, 0.10, 0.35),
            pressed_bg: Color::srgba(0.04, 0.06, 0.10, 0.35),
            normal_border: Color::srgba(0.22, 0.30, 0.42, 0.28),
            hover_border: Color::srgba(0.22, 0.30, 0.42, 0.28),
            disabled: true,
        }
    }
}

const fn minimap_resize_text_color(enabled: bool) -> Color {
    if enabled {
        Color::srgba(0.72, 0.96, 1.0, 0.95)
    } else {
        Color::srgba(0.42, 0.50, 0.60, 0.45)
    }
}

pub(super) fn sync_minimap_container(node: &mut Node, map_w: f32, map_h: f32) {
    let target_w = Val::Px(map_w);
    let target_h = Val::Px(map_h);
    if node.width != target_w {
        node.width = target_w;
    }
    if node.height != target_h {
        node.height = target_h;
    }
}

pub(super) fn sync_minimap_resize_controls(
    settings_changed: bool,
    size: MinimapSize,
    resize_btn_q: &mut Query<(&MinimapResizeButton, &mut UiButtonStyle)>,
    resize_txt_q: &mut Query<(&MinimapResizeButtonText, &mut TextColor)>,
) {
    if !settings_changed {
        return;
    }
    for (btn, mut style) in resize_btn_q.iter_mut() {
        let enabled = if btn.0 {
            size.can_grow()
        } else {
            size.can_shrink()
        };
        *style = minimap_resize_btn_style(enabled);
    }
    for (txt, mut color) in resize_txt_q.iter_mut() {
        let enabled = if txt.0 {
            size.can_grow()
        } else {
            size.can_shrink()
        };
        color.0 = minimap_resize_text_color(enabled);
    }
}

pub(super) fn sync_minimap_safe_zone(
    sz_node: &mut Node,
    config: &WorldConfig,
    map_w: f32,
    map_h: f32,
    cached: &mut Option<(bool, [f32; 4])>,
) {
    let geom = if config.has_safe_zone {
        let bounds = config.world_bounds();
        let (l, b, w, h) = world_rect_to_minimap(config.safe_zone_rect(), bounds, map_w, map_h);
        [l, b, w, h]
    } else {
        [0.0; 4]
    };
    if let Some((prev_has, prev_geom)) = *cached
        && prev_has == config.has_safe_zone
        && (!config.has_safe_zone || (0..4).all(|i| (prev_geom[i] - geom[i]).abs() <= 1e-3))
    {
        return;
    }
    *cached = Some((config.has_safe_zone, geom));

    let next_display = if config.has_safe_zone {
        Display::Flex
    } else {
        Display::None
    };
    if sz_node.display != next_display {
        sz_node.display = next_display;
    }
    if config.has_safe_zone {
        sz_node.left = Val::Px(geom[0]);
        sz_node.bottom = Val::Px(geom[1]);
        sz_node.width = Val::Px(geom[2]);
        sz_node.height = Val::Px(geom[3]);
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(in super::super) struct MinimapPanResources<'w> {
    mouse_buttons: Res<'w, ButtonInput<MouseButton>>,
    control_mode: Res<'w, ControlMode>,
    ui_state: Res<'w, UiState>,
    settings: Res<'w, AppSettings>,
    config: Res<'w, WorldConfig>,
    pan_state: ResMut<'w, MinimapPanState>,
    live_cam: ResMut<'w, LiveCameraState>,
    player_input: ResMut<'w, PlayerInput>,
}

/// Handles minimap pointer interaction in both modes:
/// - **Tactical Command:** click/drag pans the tactical camera focus.
/// - **Pilot Mode:** click/drag sets the flagship autopilot waypoint.
///
/// Runs in `AppSet::Input` before `bridge_os_input` so world clicks/weapons/drags are blocked cleanly.
pub(in super::super) fn minimap_click_to_pan_system(
    res: MinimapPanResources,
    window_q: Query<&Window, With<PrimaryWindow>>,
    map_q: Query<(&ComputedNode, &UiGlobalTransform, &Hovered), With<MinimapContainer>>,
    resize_btn_q: Query<&Hovered, With<MinimapResizeButton>>,
) {
    let MinimapPanResources {
        mouse_buttons,
        control_mode,
        ui_state,
        settings,
        config,
        mut pan_state,
        mut live_cam,
        mut player_input,
    } = res;
    if ui_state.active_modal != ActiveModal::None {
        pan_state.cancel();
        return;
    }

    let Ok((computed, ui_transform, hovered)) = map_q.single() else {
        pan_state.cancel();
        return;
    };

    let hovering_resize = resize_btn_q.iter().any(Hovered::get);

    if mouse_buttons.just_pressed(MouseButton::Left) {
        if hovering_resize {
            pan_state.suppress_world_click_until_lmb_release = true;
        } else if hovered.get() {
            pan_state.active = true;
        }
    }
    if !mouse_buttons.pressed(MouseButton::Left) {
        pan_state.cancel();
        return;
    }
    if !pan_state.active {
        return;
    }

    let Ok(window) = window_q.single() else {
        return;
    };
    let Some(cursor_phys) = window.physical_cursor_position() else {
        return;
    };
    let Some(norm) = computed.normalize_point(*ui_transform, cursor_phys) else {
        return;
    };

    let (map_w, map_h) = settings.hud.minimap_size.dimensions();
    let nx = (norm.x + 0.5).clamp(0.0, 1.0);
    let ny_top = (norm.y + 0.5).clamp(0.0, 1.0);
    let world_pt = minimap_top_left_to_world(
        nx * map_w,
        ny_top * map_h,
        map_w,
        map_h,
        config.world_bounds(),
    );
    let world_vec = to_bevy_vec2(world_pt);
    match *control_mode {
        ControlMode::TacticalCommand => {
            live_cam.tactical_focus = world_vec;
        }
        ControlMode::Pilot => {
            player_input.autopilot_target = Some(world_vec);
        }
    }
}
