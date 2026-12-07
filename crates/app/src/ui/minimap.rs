//! Bottom-right live tactical minimap overlay.

use bevy::prelude::*;
use domain::models::AlienType;
use sim::{Alien, Player, Position2D, WorldConfig};

use super::theme::{CYAN_BORDER, panel_shadow};

const MINIMAP_W: f32 = 200.0;
const MINIMAP_H: f32 = 100.0;

#[derive(Component)]
pub(super) struct MinimapContainer;

#[derive(Component)]
pub(super) struct MinimapPlayerDot;

#[derive(Component)]
pub(super) struct MinimapAlienBlip;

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
            // Base Safe Zone box on minimap
            map.spawn((
                Node {
                    position_type: PositionType::Absolute,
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

pub(super) fn update_minimap(
    mut commands: Commands,
    config: Res<WorldConfig>,
    player_q: Query<&Position2D, With<Player>>,
    alien_q: Query<(&Alien, &Position2D)>,
    map_q: Query<Entity, With<MinimapContainer>>,
    mut player_dot_q: Query<&mut Node, With<MinimapPlayerDot>>,
    existing_blips_q: Query<Entity, With<MinimapAlienBlip>>,
) {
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
            for (alien, pos) in &alien_q {
                let (color, size) = match alien.alien_type {
                    AlienType::Swarmer => (Color::srgb(1.0, 0.45, 0.15), 3.0),
                    AlienType::Skirmisher => (Color::srgb(1.0, 0.9, 0.2), 3.5),
                    AlienType::Sniper => (Color::srgb(1.0, 0.2, 0.35), 3.5),
                    AlienType::Juggernaut => (Color::srgb(0.95, 0.25, 1.0), 5.0),
                };
                let left = ((pos.0.x / config.width) * MINIMAP_W - size * 0.5)
                    .clamp(0.0, MINIMAP_W - size);
                let bottom = ((pos.0.y / config.height) * MINIMAP_H - size * 0.5)
                    .clamp(0.0, MINIMAP_H - size);
                map.spawn((
                    MinimapAlienBlip,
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
