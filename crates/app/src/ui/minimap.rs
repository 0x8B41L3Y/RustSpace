//! Bottom-right live tactical minimap overlay backed by a reusable UI blip pool.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::fleet::FleetUnitKind;
use domain::industry::{AsteroidGrade, FactoryKind};
use domain::loot::LootKind;
use domain::models::AlienType;
use sim::{
    Alien, AmbientShip, AmbientShipKind, AsteroidNode, DefenseTurret, FleetUnit, JumpGate,
    LootPickup, MiningBot, MiningHub, OutpostFactory, Player, Position2D, WarpCore, WorldConfig,
};

use super::theme::{CYAN_BORDER, panel_shadow};

const MINIMAP_W: f32 = 200.0;
const MINIMAP_H: f32 = 100.0;

#[derive(Component)]
pub(super) struct MinimapContainer;

#[derive(Component)]
pub(super) struct MinimapSafeZoneBox;

#[derive(Component)]
pub(super) struct MinimapPlayerDot;

/// Reusable pooled UI blip slot inside [`MinimapContainer`].
#[derive(Component)]
pub(super) struct MinimapBlipSlot;

/// Pool of reusable minimap blip UI entities (grown on demand, hidden via `Display::None` when unused).
#[derive(Resource, Default)]
pub(super) struct MinimapBlipPool {
    slots: Vec<Entity>,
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

pub(super) fn spawn_minimap(commands: &mut Commands, config: &WorldConfig) {
    let safe_zone = config.safe_zone_rect();
    let sz_left = (safe_zone.x / config.width) * MINIMAP_W;
    let sz_bottom = (safe_zone.y / config.height) * MINIMAP_H;
    let sz_w = (safe_zone.width / config.width) * MINIMAP_W;
    let sz_h = (safe_zone.height / config.height) * MINIMAP_H;

    commands
        .spawn((
            MinimapContainer,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(12.0),
                width: Val::Px(MINIMAP_W),
                height: Val::Px(MINIMAP_H),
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

            // Player cyan dot on minimap
            map.spawn((
                MinimapPlayerDot,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(5.0),
                    height: Val::Px(5.0),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(Color::srgb(0.2, 1.0, 1.0)),
            ));
        });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn update_minimap(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut pool: ResMut<MinimapBlipPool>,
    mut specs: Local<Vec<BlipSpec>>,
    world_q: MinimapWorldQueries,
    map_q: Query<Entity, With<MinimapContainer>>,
    mut safe_zone_q: Query<
        &mut Node,
        (
            With<MinimapSafeZoneBox>,
            Without<MinimapPlayerDot>,
            Without<MinimapBlipSlot>,
        ),
    >,
    mut player_dot_q: Query<
        &mut Node,
        (
            With<MinimapPlayerDot>,
            Without<MinimapSafeZoneBox>,
            Without<MinimapBlipSlot>,
        ),
    >,
    mut slot_q: Query<
        (&mut Node, &mut BackgroundColor, &mut BorderColor),
        (
            With<MinimapBlipSlot>,
            Without<MinimapSafeZoneBox>,
            Without<MinimapPlayerDot>,
        ),
    >,
) {
    if let Ok(mut sz_node) = safe_zone_q.single_mut() {
        sz_node.display = if config.has_safe_zone {
            Display::Flex
        } else {
            Display::None
        };
    }

    if let (Ok(p_pos), Ok(mut dot_node)) = (world_q.player_q.single(), player_dot_q.single_mut()) {
        dot_node.left =
            Val::Px(((p_pos.0.x / config.width) * MINIMAP_W - 2.5).clamp(0.0, MINIMAP_W - 5.0));
        dot_node.bottom =
            Val::Px(((p_pos.0.y / config.height) * MINIMAP_H - 2.5).clamp(0.0, MINIMAP_H - 5.0));
    }

    specs.clear();

    // Jump Gate cyan/violet ring markers
    for pos in &world_q.gate_q {
        let size = 8.0;
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: Color::srgba(0.45, 0.15, 0.85, 0.35),
            border_px: 1.5,
            border_color: Color::srgb(0.35, 0.95, 1.0),
            square: false,
        });
    }

    // Asteroid Resource Node dim amber markers
    for (node, pos) in &world_q.asteroid_q {
        let size = 4.0;
        let bg = match node.grade {
            AsteroidGrade::Standard => Color::srgba(0.72, 0.60, 0.32, 0.78),
            AsteroidGrade::Rich => Color::srgba(0.95, 0.72, 0.20, 0.88),
            AsteroidGrade::Pristine => Color::srgba(0.85, 0.38, 0.95, 0.90),
        };
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg,
            border_px: 0.0,
            border_color: Color::NONE,
            square: true,
        });
    }

    // Mining Hub bright gold-cyan square markers
    for pos in &world_q.hub_q {
        let size = 6.5;
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: Color::srgb(1.0, 0.85, 0.25),
            border_px: 1.2,
            border_color: Color::srgb(0.30, 1.0, 1.0),
            square: true,
        });
    }

    // Modular Outpost Factory square markers
    for (factory, pos) in &world_q.factory_q {
        let size = 5.0;
        let bg = match factory.kind {
            FactoryKind::ScrapSmelter => Color::srgb(1.0, 0.58, 0.22),
            FactoryKind::MunitionsForge => Color::srgb(0.32, 0.85, 1.0),
            FactoryKind::FleetShipyard => Color::srgb(0.28, 1.0, 0.65),
        };
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg,
            border_px: 0.8,
            border_color: Color::srgb(0.95, 0.95, 1.0),
            square: true,
        });
    }

    // Tiny gold-cyan MiningBot blips
    for pos in &world_q.bot_q {
        let size = 2.5;
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: Color::srgb(0.95, 0.90, 0.35),
            border_px: 0.0,
            border_color: Color::NONE,
            square: false,
        });
    }

    // Tiny gold dots for Bonus Boxes
    for (pickup, pos) in &world_q.loot_q {
        if pickup.kind != LootKind::BonusBox {
            continue;
        }
        let size = 2.5;
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: Color::srgb(1.0, 0.85, 0.25),
            border_px: 0.0,
            border_color: Color::NONE,
            square: false,
        });
    }

    // Neutral ambient ship blips
    for (ship, pos) in &world_q.ambient_q {
        let (color, size) = match ship.kind {
            AmbientShipKind::CargoFreighter => (Color::srgb(0.45, 0.62, 0.72), 3.5),
            AmbientShipKind::BasePatrolDrone => (Color::srgb(0.38, 0.72, 0.68), 2.5),
        };
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: color,
            border_px: 0.0,
            border_color: Color::NONE,
            square: false,
        });
    }

    // Warp Core & Defense Turret blips
    for pos in &world_q.core_q {
        let size = 7.5;
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: Color::srgb(1.0, 0.85, 0.25),
            border_px: 1.5,
            border_color: Color::srgb(0.35, 1.0, 1.0),
            square: false,
        });
    }
    for pos in &world_q.turret_q {
        let size = 3.5;
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: Color::srgb(0.30, 0.95, 0.85),
            border_px: 0.0,
            border_color: Color::NONE,
            square: false,
        });
    }

    // Personal Fleet emerald-cyan blips
    for (unit, pos) in &world_q.fleet_q {
        let (color, size) = match unit.kind {
            FleetUnitKind::VanguardInterceptor => (Color::srgb(0.35, 0.95, 1.0), 3.5),
            FleetUnitKind::AegisSupportDrone => (Color::srgb(0.25, 1.0, 0.72), 3.5),
            FleetUnitKind::SiegeFrigate => (Color::srgb(0.40, 0.82, 1.0), 4.5),
        };
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: color,
            border_px: 0.0,
            border_color: Color::NONE,
            square: false,
        });
    }

    // Alien enemy blips
    for (alien, pos) in &world_q.alien_q {
        let (color, size) = match alien.alien_type {
            AlienType::Swarmer => (Color::srgb(1.0, 0.45, 0.15), 3.0),
            AlienType::Skirmisher => (Color::srgb(1.0, 0.9, 0.2), 3.5),
            AlienType::Sniper => (Color::srgb(1.0, 0.2, 0.35), 3.5),
            AlienType::Juggernaut => (Color::srgb(0.95, 0.25, 1.0), 5.0),
            AlienType::AegisWeaver => (Color::srgb(0.2, 0.95, 0.90), 4.0),
            AlienType::HiveCarrier => (Color::srgb(0.85, 0.30, 1.0), 5.5),
            AlienType::Mite => (Color::srgb(1.0, 0.35, 0.15), 2.0),
            AlienType::Sapper => (Color::srgb(1.0, 0.62, 0.15), 3.5),
        };
        specs.push(BlipSpec {
            left: ((pos.0.x / config.width) * MINIMAP_W - size * 0.5).clamp(0.0, MINIMAP_W - size),
            bottom: ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                .clamp(0.0, MINIMAP_H - size),
            size,
            bg: color,
            border_px: 0.0,
            border_color: Color::NONE,
            square: false,
        });
    }

    // Grow pool on demand if active blips exceed current pool capacity
    if specs.len() > pool.slots.len()
        && let Ok(map_entity) = map_q.single()
    {
        let start_idx = pool.slots.len();
        let mut new_entities = Vec::with_capacity(specs.len() - start_idx);
        commands.entity(map_entity).with_children(|map| {
            for spec in &specs[start_idx..] {
                let id = map
                    .spawn((
                        MinimapBlipSlot,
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

    // Update active pooled slots in place and hide unused slots via Display::None
    for (idx, &slot_entity) in pool.slots.iter().enumerate() {
        let Ok((mut node, mut bg, mut border)) = slot_q.get_mut(slot_entity) else {
            continue;
        };
        if let Some(spec) = specs.get(idx) {
            node.display = Display::Flex;
            node.left = Val::Px(spec.left);
            node.bottom = Val::Px(spec.bottom);
            node.width = Val::Px(spec.size);
            node.height = Val::Px(spec.size);
            node.border = UiRect::all(Val::Px(spec.border_px));
            node.border_radius = if spec.square {
                BorderRadius::all(Val::Px(1.0))
            } else {
                BorderRadius::MAX
            };
            bg.0 = spec.bg;
            *border = BorderColor::all(spec.border_color);
        } else {
            node.display = Display::None;
        }
    }
}
