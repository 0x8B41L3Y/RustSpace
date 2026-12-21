//! Pooled minimap blip positioning, visibility updates, and camera viewport frame rendering.

use bevy::picking::Pickable;
use bevy::prelude::*;
use domain::fleet::FleetUnitKind;
use domain::industry::{AsteroidGrade, FactoryKind};
use domain::loot::LootKind;
use domain::models::{AlienType, Rect as DomainRect};
use domain::settings::{world_rect_to_minimap, world_to_minimap, world_to_minimap_blip};
use sim::{AmbientShipKind, PlayerInput, SimPaused, WorldConfig, from_bevy_vec2};

use crate::settings::AppSettings;

use super::super::theme::UiButtonStyle;
use super::spawn::{sync_minimap_container, sync_minimap_resize_controls, sync_minimap_safe_zone};
use super::{
    BlipSpec, MinimapBlipPool, MinimapBlipSlot, MinimapContainer, MinimapPlayerDot,
    MinimapResizeButton, MinimapResizeButtonText, MinimapSafeZoneBox, MinimapViewportBox,
    MinimapWaypointLine, MinimapWaypointMarker, MinimapWorldQueries,
};

#[derive(Default)]
pub(in super::super) struct MinimapScratch {
    specs: Vec<BlipSpec>,
    safe_zone: Option<(bool, [f32; 4])>,
    viewport: Option<Option<[f32; 4]>>,
    player_dot: Option<[f32; 3]>,
    waypoint_marker: Option<[f32; 4]>,
    waypoint_line: Option<[f32; 4]>,
}

#[inline]
fn floats_differ<const N: usize>(a: [f32; N], b: [f32; N]) -> bool {
    (0..N).any(|i| (a[i] - b[i]).abs() > 1e-3)
}

#[derive(bevy::ecs::system::SystemParam)]
pub(in super::super) struct MinimapUpdateResources<'w> {
    time: Res<'w, Time>,
    paused: Res<'w, SimPaused>,
    config: Res<'w, WorldConfig>,
    settings: Res<'w, AppSettings>,
    player_input: Res<'w, PlayerInput>,
    pool: ResMut<'w, MinimapBlipPool>,
}

type MinimapContainerQ<'w, 's> = Query<'w, 's, (Entity, &'static mut Node), With<MinimapContainer>>;
type MinimapSafeZoneQ<'w, 's> = Query<'w, 's, &'static mut Node, With<MinimapSafeZoneBox>>;
type MinimapViewportQ<'w, 's> = Query<'w, 's, &'static mut Node, With<MinimapViewportBox>>;
type MinimapPlayerDotQ<'w, 's> = Query<'w, 's, &'static mut Node, With<MinimapPlayerDot>>;
type MinimapBlipSlotQ<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
    ),
    With<MinimapBlipSlot>,
>;
type MinimapWaypointMarkerQ<'w, 's> =
    Query<'w, 's, (&'static mut Node, &'static mut BorderColor), With<MinimapWaypointMarker>>;
type MinimapWaypointLineQ<'w, 's> =
    Query<'w, 's, (&'static mut Node, &'static mut UiTransform), With<MinimapWaypointLine>>;

#[derive(bevy::ecs::system::SystemParam)]
pub(in super::super) struct MinimapAuxQueries<'w, 's> {
    camera_q: Query<'w, 's, (&'static Transform, &'static Projection), With<Camera2d>>,
    resize_btn_q: Query<'w, 's, (&'static MinimapResizeButton, &'static mut UiButtonStyle)>,
    resize_txt_q: Query<'w, 's, (&'static MinimapResizeButtonText, &'static mut TextColor)>,
}

pub(in super::super) fn update_minimap(
    mut commands: Commands,
    res: MinimapUpdateResources,
    mut sim_time: Local<f32>,
    mut scratch: Local<MinimapScratch>,
    world_q: MinimapWorldQueries,
    aux_q: MinimapAuxQueries,
    mut ui_nodes_q: ParamSet<(
        MinimapContainerQ,
        MinimapSafeZoneQ,
        MinimapViewportQ,
        MinimapPlayerDotQ,
        MinimapBlipSlotQ,
        MinimapWaypointMarkerQ,
        MinimapWaypointLineQ,
    )>,
) {
    let MinimapUpdateResources {
        time,
        paused,
        config,
        settings,
        player_input,
        mut pool,
    } = res;
    let MinimapAuxQueries {
        camera_q,
        mut resize_btn_q,
        mut resize_txt_q,
    } = aux_q;
    if !paused.0 {
        *sim_time += time.delta_secs();
    }
    let size = settings.hud.minimap_size;
    let (map_w, map_h) = size.dimensions();
    let blip_scale = size.blip_scale();
    let bounds = config.world_bounds();

    // Sync minimap container dimensions & corner `-`/`+` button enabled states
    let map_entity = if let Ok((entity, mut node)) = ui_nodes_q.p0().single_mut() {
        sync_minimap_container(&mut node, map_w, map_h);
        Some(entity)
    } else {
        None
    };

    sync_minimap_resize_controls(
        settings.is_changed(),
        size,
        &mut resize_btn_q,
        &mut resize_txt_q,
    );

    // Safe Zone rectangle (cached to skip redundant Node writes on idle frames)
    if let Ok(mut sz_node) = ui_nodes_q.p1().single_mut() {
        sync_minimap_safe_zone(&mut sz_node, &config, map_w, map_h, &mut scratch.safe_zone);
    }

    // Live camera viewport frame (cached with 1e-3 tolerance)
    let desired_vp = if let Ok((cam_tf, Projection::Orthographic(ortho))) = camera_q.single()
        && ortho.area.width() > 1.0
        && ortho.area.height() > 1.0
    {
        let center = cam_tf.translation.truncate();
        let min = center + ortho.area.min;
        let max = center + ortho.area.max;
        let world_vp = DomainRect::new(min.x, min.y, max.x - min.x, max.y - min.y);
        let (l, b, w, h) = world_rect_to_minimap(world_vp, bounds, map_w, map_h);
        Some([l, b, w.max(4.0), h.max(4.0)])
    } else {
        None
    };
    let vp_changed = match (scratch.viewport, desired_vp) {
        (Some(Some(prev)), Some(next)) => floats_differ(prev, next),
        (Some(None), None) => false,
        _ => true,
    };
    if vp_changed && let Ok(mut vp_node) = ui_nodes_q.p2().single_mut() {
        scratch.viewport = Some(desired_vp);
        if let Some([l, b, w, h]) = desired_vp {
            if vp_node.display != Display::Flex {
                vp_node.display = Display::Flex;
            }
            vp_node.left = Val::Px(l);
            vp_node.bottom = Val::Px(b);
            vp_node.width = Val::Px(w);
            vp_node.height = Val::Px(h);
        } else if vp_node.display != Display::None {
            vp_node.display = Display::None;
        }
    }

    // Player cyan dot (cached with 1e-3 tolerance)
    let player_world_pos = world_q.player_q.single().ok().map(|p| p.0);
    if let Some(p_pos) = player_world_pos {
        let dot_size = (5.0 * blip_scale).round();
        let (left, bottom) =
            world_to_minimap_blip(from_bevy_vec2(p_pos), bounds, map_w, map_h, dot_size);
        let desired_dot = [left, bottom, dot_size];
        if scratch
            .player_dot
            .is_none_or(|prev| floats_differ(prev, desired_dot))
            && let Ok(mut dot_node) = ui_nodes_q.p3().single_mut()
        {
            scratch.player_dot = Some(desired_dot);
            dot_node.left = Val::Px(left);
            dot_node.bottom = Val::Px(bottom);
            dot_node.width = Val::Px(dot_size);
            dot_node.height = Val::Px(dot_size);
        }
    }

    // Pulsing autopilot waypoint ring & faint route line on minimap (hidden while suspended in Tactical)
    if !player_input.autopilot_suspended
        && let Some(wp) = player_input.autopilot_target
    {
        let pulse = 0.5 + 0.5 * (*sim_time * 5.0).sin();
        let marker_size = ((7.5 + 2.0 * pulse) * blip_scale).round();
        let (wp_left, wp_bottom) =
            world_to_minimap_blip(from_bevy_vec2(wp), bounds, map_w, map_h, marker_size);
        let marker_alpha = 0.55 + 0.45 * pulse;
        let desired_marker = [wp_left, wp_bottom, marker_size, marker_alpha];
        if scratch
            .waypoint_marker
            .is_none_or(|prev| floats_differ(prev, desired_marker))
            && let Ok((mut m_node, mut m_border)) = ui_nodes_q.p5().single_mut()
        {
            scratch.waypoint_marker = Some(desired_marker);
            if m_node.display != Display::Flex {
                m_node.display = Display::Flex;
            }
            m_node.left = Val::Px(wp_left);
            m_node.bottom = Val::Px(wp_bottom);
            m_node.width = Val::Px(marker_size);
            m_node.height = Val::Px(marker_size);
            *m_border = BorderColor::all(Color::srgba(0.35, 0.98, 1.0, marker_alpha));
        }

        if let Some(p_pos) = player_world_pos {
            let (px, py) = world_to_minimap(from_bevy_vec2(p_pos), bounds, map_w, map_h);
            let (wx, wy) = world_to_minimap(from_bevy_vec2(wp), bounds, map_w, map_h);
            let dx = wx - px;
            let dy = wy - py;
            let len = (dx * dx + dy * dy).sqrt();
            if len > 3.0 {
                let mid_x = (px + wx) * 0.5;
                let mid_y = (py + wy) * 0.5;
                let desired_line = [mid_x - len * 0.5, mid_y - 0.75, len, (-dy).atan2(dx)];
                if scratch
                    .waypoint_line
                    .is_none_or(|prev| floats_differ(prev, desired_line))
                    && let Ok((mut l_node, mut l_tf)) = ui_nodes_q.p6().single_mut()
                {
                    scratch.waypoint_line = Some(desired_line);
                    if l_node.display != Display::Flex {
                        l_node.display = Display::Flex;
                    }
                    l_node.left = Val::Px(desired_line[0]);
                    l_node.bottom = Val::Px(desired_line[1]);
                    l_node.width = Val::Px(desired_line[2]);
                    l_tf.rotation = Rot2::radians(desired_line[3]);
                }
            } else {
                scratch.waypoint_line = None;
                if let Ok((mut l_node, _)) = ui_nodes_q.p6().single_mut()
                    && l_node.display != Display::None
                {
                    l_node.display = Display::None;
                }
            }
        }
    } else {
        scratch.waypoint_marker = None;
        scratch.waypoint_line = None;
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

    let specs = &mut scratch.specs;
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
            specs,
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
        push_blip(specs, pos.0, 4.0, bg, 0.0, Color::NONE, true);
    }

    // Mining Hub bright gold-cyan square markers
    for pos in &world_q.hub_q {
        push_blip(
            specs,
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
            specs,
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
            specs,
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
            specs,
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
        push_blip(specs, pos.0, base_size, color, 0.0, Color::NONE, false);
    }

    // Boss & Shield Pylon blips
    for pos in &world_q.pylon_q {
        push_blip(
            specs,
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
            specs,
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
            specs,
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
            specs,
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
            specs,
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
            specs,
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
            specs,
            pos.0,
            3.5,
            Color::srgb(0.30, 0.95, 0.85),
            0.0,
            Color::NONE,
            false,
        );
    }

    // Personal Fleet emerald-cyan blips (indexed by canonical FleetUnitKind order)
    const FLEET_MINIMAP_BLIPS: [(Color, f32); FleetUnitKind::COUNT] = [
        (Color::srgb(0.35, 0.95, 1.0), 3.5),
        (Color::srgb(0.25, 1.0, 0.72), 3.5),
        (Color::srgb(0.40, 0.82, 1.0), 4.5),
    ];
    for (unit, pos) in &world_q.fleet_q {
        let (color, base_size) = FLEET_MINIMAP_BLIPS[unit.kind.index()];
        push_blip(specs, pos.0, base_size, color, 0.0, Color::NONE, false);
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
        push_blip(specs, pos.0, base_size, color, 0.0, Color::NONE, false);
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
