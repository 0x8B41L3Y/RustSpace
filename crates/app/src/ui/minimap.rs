//! Bottom-right live tactical minimap overlay backed by a reusable UI blip pool.
//!
//! Features live `-`/`+` resizing across 4 2:1 presets, a live camera viewport frame,
//! and Tactical Command click/drag-to-pan.

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::FontSize;
use bevy::ui_widgets::Button as UiButton;
use bevy::window::PrimaryWindow;
use domain::fleet::FleetUnitKind;
use domain::industry::{AsteroidGrade, FactoryKind};
use domain::loot::LootKind;
use domain::models::{AlienType, Rect as DomainRect};
use domain::settings::{
    DisplaySettings, minimap_top_left_to_world, world_rect_to_minimap, world_to_minimap,
    world_to_minimap_blip,
};
use sim::{
    Alien, AlienDefenseTurret, AmbientShip, AmbientShipKind, AsteroidNode, Boss, BossShieldPylon,
    DefenseTurret, FleetUnit, JumpGate, LootPickup, MiningBot, MiningHub, OutpostFactory, Player,
    PlayerInput, Position2D, StrongholdCore, StrongholdShieldPylon, WarpCore, WorldConfig,
    from_bevy_vec2, to_bevy_vec2,
};

use crate::camera::LiveCameraState;
use crate::input::ControlMode;
use crate::settings::AppSettings;

use super::theme::{CYAN_BORDER, UiButtonStyle, panel_shadow};
use super::{ActiveModal, BlocksWorldInput, UiAction, UiState};

#[derive(Component)]
pub(super) struct MinimapContainer;

#[derive(Component)]
pub(super) struct MinimapSafeZoneBox;

#[derive(Component)]
pub(super) struct MinimapViewportBox;

#[derive(Component)]
pub(super) struct MinimapPlayerDot;

#[derive(Component)]
pub(super) struct MinimapWaypointMarker;

#[derive(Component)]
pub(super) struct MinimapWaypointLine;

/// Marker on the compact `-` / `+` minimap corner buttons (`false` = shrink, `true` = grow).
#[derive(Component, Clone, Copy)]
pub(super) struct MinimapResizeButton(pub bool);

#[derive(Component, Clone, Copy)]
pub(super) struct MinimapResizeButtonText(pub bool);

/// Reusable pooled UI blip slot inside [`MinimapContainer`].
#[derive(Component)]
pub(super) struct MinimapBlipSlot;

/// Pool of reusable minimap blip UI entities (grown on demand, hidden via `Display::None` when unused).
#[derive(Resource, Default)]
pub(super) struct MinimapBlipPool {
    slots: Vec<Entity>,
}

/// Tracks whether the player is actively click-dragging inside the minimap to pan the tactical camera
/// or suppressing world clicks until LMB release after pressing a minimap resize button.
#[derive(Resource, Default)]
pub struct MinimapPanState {
    pub active: bool,
    pub suppress_world_click_until_lmb_release: bool,
}

impl MinimapPanState {
    /// Cancels any active minimap drag (e.g., on `Tab` mode switch, save import, or reset).
    pub fn cancel(&mut self) {
        self.active = false;
        self.suppress_world_click_until_lmb_release = false;
    }

    /// Returns `true` when minimap interaction should block world clicks/weapons/marquees.
    #[must_use]
    pub const fn blocks_world(&self) -> bool {
        self.active || self.suppress_world_click_until_lmb_release
    }
}

#[derive(Clone, Copy)]
pub(super) struct BlipSpec {
    left: f32,
    bottom: f32,
    size: f32,
    bg: Color,
    border_px: f32,
    border_color: Color,
    square: bool,
}

#[derive(SystemParam)]
pub(super) struct MinimapWorldQueries<'w, 's> {
    player_q: Query<'w, 's, &'static Position2D, With<Player>>,
    alien_q: Query<'w, 's, (&'static Alien, &'static Position2D)>,
    boss_q: Query<'w, 's, &'static Position2D, With<Boss>>,
    pylon_q: Query<'w, 's, &'static Position2D, With<BossShieldPylon>>,
    sh_core_q: Query<'w, 's, &'static Position2D, With<StrongholdCore>>,
    sh_pylon_q: Query<'w, 's, &'static Position2D, With<StrongholdShieldPylon>>,
    sh_turret_q: Query<'w, 's, &'static Position2D, With<AlienDefenseTurret>>,
    fleet_q: Query<'w, 's, (&'static FleetUnit, &'static Position2D)>,
    core_q: Query<'w, 's, &'static Position2D, With<WarpCore>>,
    turret_q: Query<'w, 's, &'static Position2D, With<DefenseTurret>>,
    hub_q: Query<'w, 's, &'static Position2D, With<MiningHub>>,
    factory_q: Query<'w, 's, (&'static OutpostFactory, &'static Position2D)>,
    bot_q: Query<'w, 's, &'static Position2D, With<MiningBot>>,
    asteroid_q: Query<'w, 's, (&'static AsteroidNode, &'static Position2D)>,
    ambient_q: Query<'w, 's, (&'static AmbientShip, &'static Position2D)>,
    gate_q: Query<'w, 's, &'static Position2D, With<JumpGate>>,
    loot_q: Query<'w, 's, (&'static LootPickup, &'static Position2D)>,
}

pub(super) fn spawn_minimap(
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

/// Handles minimap pointer interaction in both modes:
/// - **Tactical Command:** click/drag pans the tactical camera focus.
/// - **Pilot Mode:** click/drag sets the flagship autopilot waypoint.
///
/// Runs in `AppSet::Input` before `bridge_os_input` so world clicks/weapons/drags are blocked cleanly.
#[allow(clippy::too_many_arguments)]
pub(super) fn minimap_click_to_pan_system(
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    control_mode: Res<ControlMode>,
    ui_state: Res<UiState>,
    settings: Res<AppSettings>,
    config: Res<WorldConfig>,
    mut pan_state: ResMut<MinimapPanState>,
    mut live_cam: ResMut<LiveCameraState>,
    mut player_input: ResMut<PlayerInput>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    map_q: Query<(&ComputedNode, &UiGlobalTransform, &Hovered), With<MinimapContainer>>,
    resize_btn_q: Query<&Hovered, With<MinimapResizeButton>>,
) {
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_minimap(
    mut commands: Commands,
    time: Res<Time>,
    config: Res<WorldConfig>,
    settings: Res<AppSettings>,
    player_input: Res<PlayerInput>,
    mut pool: ResMut<MinimapBlipPool>,
    mut specs: Local<Vec<BlipSpec>>,
    world_q: MinimapWorldQueries,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    mut resize_btn_q: Query<(&MinimapResizeButton, &mut UiButtonStyle)>,
    mut resize_txt_q: Query<(&MinimapResizeButtonText, &mut TextColor)>,
    mut ui_nodes_q: ParamSet<(
        Query<(Entity, &mut Node), With<MinimapContainer>>,
        Query<&mut Node, With<MinimapSafeZoneBox>>,
        Query<&mut Node, With<MinimapViewportBox>>,
        Query<&mut Node, With<MinimapPlayerDot>>,
        Query<(&mut Node, &mut BackgroundColor, &mut BorderColor), With<MinimapBlipSlot>>,
        Query<(&mut Node, &mut BorderColor), With<MinimapWaypointMarker>>,
        Query<(&mut Node, &mut UiTransform), With<MinimapWaypointLine>>,
    )>,
) {
    let size = settings.hud.minimap_size;
    let (map_w, map_h) = size.dimensions();
    let blip_scale = size.blip_scale();
    let bounds = config.world_bounds();

    // Sync minimap container dimensions & corner `-`/`+` button enabled states
    let map_entity = if let Ok((entity, mut node)) = ui_nodes_q.p0().single_mut() {
        let target_w = Val::Px(map_w);
        let target_h = Val::Px(map_h);
        if node.width != target_w {
            node.width = target_w;
        }
        if node.height != target_h {
            node.height = target_h;
        }
        Some(entity)
    } else {
        None
    };

    if settings.is_changed() {
        for (btn, mut style) in &mut resize_btn_q {
            let enabled = if btn.0 {
                size.can_grow()
            } else {
                size.can_shrink()
            };
            *style = minimap_resize_btn_style(enabled);
        }
        for (txt, mut color) in &mut resize_txt_q {
            let enabled = if txt.0 {
                size.can_grow()
            } else {
                size.can_shrink()
            };
            color.0 = minimap_resize_text_color(enabled);
        }
    }

    // Safe Zone rectangle (dynamically scaled to current minimap size and active sector bounds)
    if let Ok(mut sz_node) = ui_nodes_q.p1().single_mut() {
        let next_display = if config.has_safe_zone {
            Display::Flex
        } else {
            Display::None
        };
        if sz_node.display != next_display {
            sz_node.display = next_display;
        }
        if config.has_safe_zone {
            let (l, b, w, h) = world_rect_to_minimap(config.safe_zone_rect(), bounds, map_w, map_h);
            sz_node.left = Val::Px(l);
            sz_node.bottom = Val::Px(b);
            sz_node.width = Val::Px(w);
            sz_node.height = Val::Px(h);
        }
    }

    // Live camera viewport frame
    if let Ok(mut vp_node) = ui_nodes_q.p2().single_mut() {
        if let Ok((cam_tf, Projection::Orthographic(ortho))) = camera_q.single()
            && ortho.area.width() > 1.0
            && ortho.area.height() > 1.0
        {
            let center = cam_tf.translation.truncate();
            let min = center + ortho.area.min;
            let max = center + ortho.area.max;
            let world_vp = DomainRect::new(min.x, min.y, max.x - min.x, max.y - min.y);
            let (l, b, w, h) = world_rect_to_minimap(world_vp, bounds, map_w, map_h);
            vp_node.display = Display::Flex;
            vp_node.left = Val::Px(l);
            vp_node.bottom = Val::Px(b);
            vp_node.width = Val::Px(w.max(4.0));
            vp_node.height = Val::Px(h.max(4.0));
        } else {
            vp_node.display = Display::None;
        }
    }

    // Player cyan dot
    let player_world_pos = world_q.player_q.single().ok().map(|p| p.0);
    if let (Some(p_pos), Ok(mut dot_node)) = (player_world_pos, ui_nodes_q.p3().single_mut()) {
        let dot_size = (5.0 * blip_scale).round();
        let (left, bottom) =
            world_to_minimap_blip(from_bevy_vec2(p_pos), bounds, map_w, map_h, dot_size);
        dot_node.left = Val::Px(left);
        dot_node.bottom = Val::Px(bottom);
        dot_node.width = Val::Px(dot_size);
        dot_node.height = Val::Px(dot_size);
    }

    // Pulsing autopilot waypoint ring & faint route line on minimap (hidden while suspended in Tactical)
    if !player_input.autopilot_suspended
        && let Some(wp) = player_input.autopilot_target
    {
        let pulse = 0.5 + 0.5 * (time.elapsed_secs() * 5.0).sin();
        let marker_size = ((7.5 + 2.0 * pulse) * blip_scale).round();
        let (wp_left, wp_bottom) =
            world_to_minimap_blip(from_bevy_vec2(wp), bounds, map_w, map_h, marker_size);
        if let Ok((mut m_node, mut m_border)) = ui_nodes_q.p5().single_mut() {
            m_node.display = Display::Flex;
            m_node.left = Val::Px(wp_left);
            m_node.bottom = Val::Px(wp_bottom);
            m_node.width = Val::Px(marker_size);
            m_node.height = Val::Px(marker_size);
            *m_border = BorderColor::all(Color::srgba(0.35, 0.98, 1.0, 0.55 + 0.45 * pulse));
        }

        if let (Some(p_pos), Ok((mut l_node, mut l_tf))) =
            (player_world_pos, ui_nodes_q.p6().single_mut())
        {
            let (px, py) = world_to_minimap(from_bevy_vec2(p_pos), bounds, map_w, map_h);
            let (wx, wy) = world_to_minimap(from_bevy_vec2(wp), bounds, map_w, map_h);
            let dx = wx - px;
            let dy = wy - py;
            let len = (dx * dx + dy * dy).sqrt();
            if len > 3.0 {
                let mid_x = (px + wx) * 0.5;
                let mid_y = (py + wy) * 0.5;
                l_node.display = Display::Flex;
                l_node.left = Val::Px(mid_x - len * 0.5);
                l_node.bottom = Val::Px(mid_y - 0.75);
                l_node.width = Val::Px(len);
                l_tf.rotation = Rot2::radians((-dy).atan2(dx));
            } else {
                l_node.display = Display::None;
            }
        }
    } else {
        if let Ok((mut m_node, _)) = ui_nodes_q.p5().single_mut()
            && m_node.display != Display::None
        {
            m_node.display = Display::None;
        }
        if let Ok((mut l_node, _)) = ui_nodes_q.p6().single_mut()
            && l_node.display != Display::None
        {
            l_node.display = Display::None;
        }
    }

    specs.clear();
    let push_blip = |specs: &mut Vec<BlipSpec>,
                     pos: Vec2,
                     base_size: f32,
                     bg: Color,
                     border_px: f32,
                     border_color: Color,
                     square: bool| {
        let scaled = (base_size * blip_scale).max(2.0);
        let (left, bottom) =
            world_to_minimap_blip(from_bevy_vec2(pos), bounds, map_w, map_h, scaled);
        specs.push(BlipSpec {
            left,
            bottom,
            size: scaled,
            bg,
            border_px,
            border_color,
            square,
        });
    };

    // Jump Gate cyan/violet ring markers
    for pos in &world_q.gate_q {
        push_blip(
            &mut specs,
            pos.0,
            8.0,
            Color::srgba(0.45, 0.15, 0.85, 0.35),
            1.5,
            Color::srgb(0.35, 0.95, 1.0),
            false,
        );
    }

    // Asteroid Resource Node dim amber markers
    for (node, pos) in &world_q.asteroid_q {
        let bg = match node.grade {
            AsteroidGrade::Standard => Color::srgba(0.72, 0.60, 0.32, 0.78),
            AsteroidGrade::Rich => Color::srgba(0.95, 0.72, 0.20, 0.88),
            AsteroidGrade::Pristine => Color::srgba(0.85, 0.38, 0.95, 0.90),
        };
        push_blip(&mut specs, pos.0, 4.0, bg, 0.0, Color::NONE, true);
    }

    // Mining Hub bright gold-cyan square markers
    for pos in &world_q.hub_q {
        push_blip(
            &mut specs,
            pos.0,
            6.5,
            Color::srgb(1.0, 0.85, 0.25),
            1.2,
            Color::srgb(0.30, 1.0, 1.0),
            true,
        );
    }

    // Modular Outpost Factory square markers
    for (factory, pos) in &world_q.factory_q {
        let bg = match factory.kind {
            FactoryKind::ScrapSmelter => Color::srgb(1.0, 0.58, 0.22),
            FactoryKind::MunitionsForge => Color::srgb(0.32, 0.85, 1.0),
            FactoryKind::FleetShipyard => Color::srgb(0.28, 1.0, 0.65),
        };
        push_blip(
            &mut specs,
            pos.0,
            5.0,
            bg,
            0.8,
            Color::srgb(0.95, 0.95, 1.0),
            true,
        );
    }

    // Tiny gold-cyan MiningBot blips
    for pos in &world_q.bot_q {
        push_blip(
            &mut specs,
            pos.0,
            2.5,
            Color::srgb(0.95, 0.90, 0.35),
            0.0,
            Color::NONE,
            false,
        );
    }

    // Tiny gold dots for Bonus Boxes
    for (pickup, pos) in &world_q.loot_q {
        if pickup.kind != LootKind::BonusBox {
            continue;
        }
        push_blip(
            &mut specs,
            pos.0,
            2.5,
            Color::srgb(1.0, 0.85, 0.25),
            0.0,
            Color::NONE,
            false,
        );
    }

    // Neutral ambient ship blips
    for (ship, pos) in &world_q.ambient_q {
        let (color, base_size) = match ship.kind {
            AmbientShipKind::CargoFreighter => (Color::srgb(0.45, 0.62, 0.72), 3.5),
            AmbientShipKind::BasePatrolDrone => (Color::srgb(0.38, 0.72, 0.68), 2.5),
        };
        push_blip(&mut specs, pos.0, base_size, color, 0.0, Color::NONE, false);
    }

    // Boss & Shield Pylon blips
    for pos in &world_q.pylon_q {
        push_blip(
            &mut specs,
            pos.0,
            4.0,
            Color::srgb(0.35, 0.95, 1.0),
            0.8,
            Color::srgb(1.0, 0.85, 0.30),
            false,
        );
    }
    for pos in &world_q.boss_q {
        push_blip(
            &mut specs,
            pos.0,
            8.5,
            Color::srgb(1.0, 0.18, 0.35),
            1.5,
            Color::srgb(1.0, 0.82, 0.25),
            false,
        );
    }

    // Alien Stronghold fortress, Shield Pylon, and Alien Defense Turret blips
    for pos in &world_q.sh_turret_q {
        push_blip(
            &mut specs,
            pos.0,
            4.2,
            Color::srgb(0.95, 0.22, 0.55),
            0.0,
            Color::NONE,
            true,
        );
    }
    for pos in &world_q.sh_pylon_q {
        push_blip(
            &mut specs,
            pos.0,
            4.5,
            Color::srgb(0.35, 0.95, 1.0),
            0.8,
            Color::srgb(1.0, 0.78, 0.28),
            false,
        );
    }
    for pos in &world_q.sh_core_q {
        push_blip(
            &mut specs,
            pos.0,
            10.5,
            Color::srgb(0.92, 0.15, 0.48),
            1.8,
            Color::srgb(1.0, 0.75, 0.28),
            true,
        );
    }

    // Warp Core & Defense Turret blips
    for pos in &world_q.core_q {
        push_blip(
            &mut specs,
            pos.0,
            7.5,
            Color::srgb(1.0, 0.85, 0.25),
            1.5,
            Color::srgb(0.35, 1.0, 1.0),
            false,
        );
    }
    for pos in &world_q.turret_q {
        push_blip(
            &mut specs,
            pos.0,
            3.5,
            Color::srgb(0.30, 0.95, 0.85),
            0.0,
            Color::NONE,
            false,
        );
    }

    // Personal Fleet emerald-cyan blips
    for (unit, pos) in &world_q.fleet_q {
        let (color, base_size) = match unit.kind {
            FleetUnitKind::VanguardInterceptor => (Color::srgb(0.35, 0.95, 1.0), 3.5),
            FleetUnitKind::AegisSupportDrone => (Color::srgb(0.25, 1.0, 0.72), 3.5),
            FleetUnitKind::SiegeFrigate => (Color::srgb(0.40, 0.82, 1.0), 4.5),
        };
        push_blip(&mut specs, pos.0, base_size, color, 0.0, Color::NONE, false);
    }

    // Alien enemy blips
    for (alien, pos) in &world_q.alien_q {
        let (color, base_size) = match alien.alien_type {
            AlienType::Swarmer => (Color::srgb(1.0, 0.45, 0.15), 3.0),
            AlienType::Skirmisher => (Color::srgb(1.0, 0.9, 0.2), 3.5),
            AlienType::Sniper => (Color::srgb(1.0, 0.2, 0.35), 3.5),
            AlienType::Juggernaut => (Color::srgb(0.95, 0.25, 1.0), 5.0),
            AlienType::AegisWeaver => (Color::srgb(0.2, 0.95, 0.90), 4.0),
            AlienType::HiveCarrier => (Color::srgb(0.85, 0.30, 1.0), 5.5),
            AlienType::Mite => (Color::srgb(1.0, 0.35, 0.15), 2.0),
            AlienType::Sapper => (Color::srgb(1.0, 0.62, 0.15), 3.5),
        };
        push_blip(&mut specs, pos.0, base_size, color, 0.0, Color::NONE, false);
    }

    // Grow pool on demand if active blips exceed current pool capacity
    if specs.len() > pool.slots.len()
        && let Some(map_entity) = map_entity
    {
        let start_idx = pool.slots.len();
        let mut new_entities = Vec::with_capacity(specs.len() - start_idx);
        commands.entity(map_entity).with_children(|map| {
            for spec in &specs[start_idx..] {
                let id = map
                    .spawn((
                        MinimapBlipSlot,
                        Pickable::IGNORE,
                        ZIndex(5),
                        Node {
                            position_type: PositionType::Absolute,
                            display: Display::Flex,
                            left: Val::Px(spec.left),
                            bottom: Val::Px(spec.bottom),
                            width: Val::Px(spec.size),
                            height: Val::Px(spec.size),
                            border: UiRect::all(Val::Px(spec.border_px)),
                            border_radius: if spec.square {
                                BorderRadius::all(Val::Px(1.0))
                            } else {
                                BorderRadius::MAX
                            },
                            ..default()
                        },
                        BackgroundColor(spec.bg),
                        BorderColor::all(spec.border_color),
                    ))
                    .id();
                new_entities.push(id);
            }
        });
        pool.slots.extend(new_entities);
    }

    // Update active pooled slots in place and hide unused slots via Display::None (change-guarded)
    let mut slot_q = ui_nodes_q.p4();
    for (idx, &slot_entity) in pool.slots.iter().enumerate() {
        let Ok((mut node, mut bg, mut border)) = slot_q.get_mut(slot_entity) else {
            continue;
        };
        if let Some(spec) = specs.get(idx) {
            let next_left = Val::Px((spec.left * 2.0).round() * 0.5);
            let next_bottom = Val::Px((spec.bottom * 2.0).round() * 0.5);
            let next_size = Val::Px(spec.size);
            let next_border = UiRect::all(Val::Px(spec.border_px));
            let next_radius = if spec.square {
                BorderRadius::all(Val::Px(1.0))
            } else {
                BorderRadius::MAX
            };
            if node.display != Display::Flex {
                node.display = Display::Flex;
            }
            if node.left != next_left {
                node.left = next_left;
            }
            if node.bottom != next_bottom {
                node.bottom = next_bottom;
            }
            if node.width != next_size {
                node.width = next_size;
            }
            if node.height != next_size {
                node.height = next_size;
            }
            if node.border != next_border {
                node.border = next_border;
            }
            if node.border_radius != next_radius {
                node.border_radius = next_radius;
            }
            if bg.0 != spec.bg {
                bg.0 = spec.bg;
            }
            let next_border_color = BorderColor::all(spec.border_color);
            if *border != next_border_color {
                *border = next_border_color;
            }
        } else if node.display != Display::None {
            node.display = Display::None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::UiSoundEvent;
    use crate::input::FleetSelection;
    use crate::save_io::{SaveRuntimeState, SaveUiCommand};
    use crate::ui::GameUiPlugin;
    use domain::settings::MinimapSize;
    use sim::SimPlugin;

    #[test]
    fn ui_and_minimap_systems_initialize_and_step_without_query_conflicts() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, SimPlugin, GameUiPlugin))
            .insert_resource(AppSettings(DisplaySettings::default()))
            .init_resource::<ControlMode>()
            .init_resource::<FleetSelection>()
            .insert_resource(LiveCameraState::from_pilot_zoom(1.0))
            .init_resource::<SaveRuntimeState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<UiSoundEvent>()
            .add_message::<SaveUiCommand>();

        // First update runs Startup + Update, catching any B0001 query conflict immediately.
        app.update();

        // Mutate minimap size, HUD visibility & active autopilot waypoint and step again.
        {
            let mut settings = app.world_mut().resource_mut::<AppSettings>();
            settings.hud.minimap_size = MinimapSize::Large;
            settings.hud.show_ship_bars = false;
            settings.hud.show_controls_button = false;
        }
        app.world_mut()
            .resource_mut::<PlayerInput>()
            .autopilot_target = Some(Vec2::new(2400.0, 1200.0));
        app.update();

        let container_node = app
            .world_mut()
            .query_filtered::<&Node, With<MinimapContainer>>()
            .single(app.world())
            .expect("minimap container spawned");
        assert_eq!(container_node.width, Val::Px(300.0));
        assert_eq!(container_node.height, Val::Px(150.0));

        let marker_node = app
            .world_mut()
            .query_filtered::<&Node, With<MinimapWaypointMarker>>()
            .single(app.world())
            .expect("waypoint marker spawned");
        assert_eq!(marker_node.display, Display::Flex);
    }

    #[test]
    fn minimap_pan_state_cancel_clears_drag_and_resize_latch() {
        let mut pan = MinimapPanState {
            active: true,
            suppress_world_click_until_lmb_release: true,
        };
        assert!(pan.blocks_world());

        pan.cancel();
        assert!(!pan.active);
        assert!(!pan.suppress_world_click_until_lmb_release);
        assert!(!pan.blocks_world());

        pan.suppress_world_click_until_lmb_release = true;
        assert!(pan.blocks_world());
    }
}
