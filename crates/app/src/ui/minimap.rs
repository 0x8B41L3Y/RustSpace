//! Bottom-right live tactical minimap overlay.

use bevy::prelude::*;
use domain::loot::LootKind;
use domain::models::AlienType;
use sim::{
    Alien, AmbientShip, AmbientShipKind, JumpGate, LootPickup, Player, Position2D, WorldConfig,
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

#[derive(Component)]
pub(super) struct MinimapDynamicBlip;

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
    player_q: Query<&Position2D, With<Player>>,
    alien_q: Query<(&Alien, &Position2D)>,
    ambient_q: Query<(&AmbientShip, &Position2D)>,
    gate_q: Query<&Position2D, With<JumpGate>>,
    loot_q: Query<(&LootPickup, &Position2D)>,
    map_q: Query<Entity, With<MinimapContainer>>,
    mut safe_zone_q: Query<&mut Node, (With<MinimapSafeZoneBox>, Without<MinimapPlayerDot>)>,
    mut player_dot_q: Query<&mut Node, (With<MinimapPlayerDot>, Without<MinimapSafeZoneBox>)>,
    existing_blips_q: Query<Entity, With<MinimapDynamicBlip>>,
) {
    if let Ok(mut sz_node) = safe_zone_q.single_mut() {
        sz_node.display = if config.has_safe_zone {
            Display::Flex
        } else {
            Display::None
        };
    }

    if let (Ok(p_pos), Ok(mut dot_node)) = (player_q.single(), player_dot_q.single_mut()) {
        dot_node.left =
            Val::Px(((p_pos.0.x / config.width) * MINIMAP_W - 2.5).clamp(0.0, MINIMAP_W - 5.0));
        dot_node.bottom =
            Val::Px(((p_pos.0.y / config.height) * MINIMAP_H - 2.5).clamp(0.0, MINIMAP_H - 5.0));
    }

    for blip in &existing_blips_q {
        commands.entity(blip).despawn();
    }

    if let Ok(map_entity) = map_q.single() {
        commands.entity(map_entity).with_children(|map| {
            // Jump Gate cyan/violet ring markers
            for pos in &gate_q {
                let size = 8.0;
                let left = ((pos.0.x / config.width) * MINIMAP_W - size * 0.5)
                    .clamp(0.0, MINIMAP_W - size);
                let bottom = ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                    .clamp(0.0, MINIMAP_H - size);
                map.spawn((
                    MinimapDynamicBlip,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        bottom: Val::Px(bottom),
                        width: Val::Px(size),
                        height: Val::Px(size),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.45, 0.15, 0.85, 0.35)),
                    BorderColor::all(Color::srgb(0.35, 0.95, 1.0)),
                ));
            }

            // Tiny gold dots for Bonus Boxes
            for (pickup, pos) in &loot_q {
                if pickup.kind != LootKind::BonusBox {
                    continue;
                }
                let size = 2.5;
                let left = ((pos.0.x / config.width) * MINIMAP_W - size * 0.5)
                    .clamp(0.0, MINIMAP_W - size);
                let bottom = ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                    .clamp(0.0, MINIMAP_H - size);
                map.spawn((
                    MinimapDynamicBlip,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        bottom: Val::Px(bottom),
                        width: Val::Px(size),
                        height: Val::Px(size),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(1.0, 0.85, 0.25)),
                ));
            }

            // Neutral ambient ship blips (dim blue-gray)
            for (ship, pos) in &ambient_q {
                let (color, size) = match ship.kind {
                    AmbientShipKind::CargoFreighter => (Color::srgb(0.45, 0.62, 0.72), 3.5),
                    AmbientShipKind::BasePatrolDrone => (Color::srgb(0.38, 0.72, 0.68), 2.5),
                };
                let left = ((pos.0.x / config.width) * MINIMAP_W - size * 0.5)
                    .clamp(0.0, MINIMAP_W - size);
                let bottom = ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                    .clamp(0.0, MINIMAP_H - size);
                map.spawn((
                    MinimapDynamicBlip,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        bottom: Val::Px(bottom),
                        width: Val::Px(size),
                        height: Val::Px(size),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(color),
                ));
            }

            // Alien enemy blips
            for (alien, pos) in &alien_q {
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
                let left = ((pos.0.x / config.width) * MINIMAP_W - size * 0.5)
                    .clamp(0.0, MINIMAP_W - size);
                let bottom = ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                    .clamp(0.0, MINIMAP_H - size);
                map.spawn((
                    MinimapDynamicBlip,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(left),
                        bottom: Val::Px(bottom),
                        width: Val::Px(size),
                        height: Val::Px(size),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(color),
                ));
            }
        });
    }
}
