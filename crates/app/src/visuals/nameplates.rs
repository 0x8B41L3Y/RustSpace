use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::text::FontSize;
use domain::config::{alien_display_name, is_sector_boss_or_elite};
use domain::fleet::{FleetUnitKind, fleet_unit_stats};
use domain::industry::{AsteroidGrade, FactoryKind, factory_stats};
use domain::models::AlienType;
use domain::status_effects::StatusEffectKind;
use sim::{
    Alien, AmbientShip, AmbientShipKind, AsteroidNode, FleetUnit, MiningHub, OutpostFactory,
    Position2D, StatusEffects,
};

use crate::input::FleetSelection;

use super::{HasNameplate, NameplateCache, NpcNameplate};

#[derive(SystemParam)]
pub struct SpawnNameplateQueries<'w, 's> {
    alien_q: Query<'w, 's, (Entity, &'static Alien, &'static Position2D), Without<HasNameplate>>,
    ambient_q:
        Query<'w, 's, (Entity, &'static AmbientShip, &'static Position2D), Without<HasNameplate>>,
    fleet_q:
        Query<'w, 's, (Entity, &'static FleetUnit, &'static Position2D), Without<HasNameplate>>,
    hub_q: Query<'w, 's, (Entity, &'static MiningHub, &'static Position2D), Without<HasNameplate>>,
    factory_q: Query<
        'w,
        's,
        (Entity, &'static OutpostFactory, &'static Position2D),
        Without<HasNameplate>,
    >,
    asteroid_q:
        Query<'w, 's, (Entity, &'static AsteroidNode, &'static Position2D), Without<HasNameplate>>,
}

pub fn spawn_npc_nameplates(mut commands: Commands, q: SpawnNameplateQueries) {
    for (entity, alien, pos) in &q.alien_q {
        commands.entity(entity).insert(HasNameplate);
        let label = alien_display_name(alien.alien_type);
        let color = if is_sector_boss_or_elite(alien.alien_type) {
            Color::srgb(0.95, 0.38, 0.52)
        } else {
            Color::srgb(0.95, 0.72, 0.35)
        };
        let y_offset = match alien.alien_type {
            AlienType::Mite => 20.0,
            AlienType::Juggernaut | AlienType::HiveCarrier => 52.0,
            _ => 34.0,
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, ship, pos) in &q.ambient_q {
        commands.entity(entity).insert(HasNameplate);
        let (label, y_offset) = match ship.kind {
            AmbientShipKind::CargoFreighter => ("CARGO FREIGHTER", 28.0),
            AmbientShipKind::BasePatrolDrone => ("BASE PATROL", 24.0),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgb(0.62, 0.78, 0.85)),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, unit, pos) in &q.fleet_q {
        commands.entity(entity).insert(HasNameplate);
        let y_offset = match unit.kind {
            FleetUnitKind::SiegeFrigate => 36.0,
            _ => 28.0,
        };
        let label = fleet_unit_stats(unit.kind).display_name;
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(label),
            TextFont {
                font_size: FontSize::Px(11.0),
                ..default()
            },
            TextColor(Color::srgb(0.55, 0.92, 1.0)),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, _, pos) in &q.hub_q {
        commands.entity(entity).insert(HasNameplate);
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset: 54.0,
            },
            NameplateCache::default(),
            Text2d::new("MINING HUB"),
            TextFont {
                font_size: FontSize::Px(11.5),
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.88, 0.35)),
            Transform::from_xyz(pos.0.x, pos.0.y - 54.0, 12.0),
        ));
    }

    for (entity, factory, pos) in &q.factory_q {
        commands.entity(entity).insert(HasNameplate);
        let stats = factory_stats(factory.kind);
        let y_offset = stats.hit_radius + 14.0;
        let color = match factory.kind {
            FactoryKind::ScrapSmelter => Color::srgb(1.0, 0.68, 0.30),
            FactoryKind::MunitionsForge => Color::srgb(0.45, 0.88, 1.0),
            FactoryKind::FleetShipyard => Color::srgb(0.35, 1.0, 0.72),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(stats.display_name),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 12.0),
        ));
    }

    for (entity, node, pos) in &q.asteroid_q {
        commands.entity(entity).insert(HasNameplate);
        let y_offset = node.radius + 14.0;
        let color = match node.grade {
            AsteroidGrade::Standard => Color::srgb(0.75, 0.72, 0.58),
            AsteroidGrade::Rich => Color::srgb(1.0, 0.82, 0.32),
            AsteroidGrade::Pristine => Color::srgb(0.95, 0.52, 1.0),
        };
        commands.spawn((
            NpcNameplate {
                target: entity,
                y_offset,
            },
            NameplateCache::default(),
            Text2d::new(node.grade.display_name()),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(color),
            Transform::from_xyz(pos.0.x, pos.0.y - y_offset, 11.0),
        ));
    }
}

#[inline]
fn sync_plate_transform(transform: &mut Mut<Transform>, pos: Vec2, y_offset: f32) {
    let target = Vec2::new(pos.x, pos.y - y_offset);
    if transform
        .as_ref()
        .translation
        .truncate()
        .distance_squared(target)
        > 1e-4
    {
        transform.translation.x = target.x;
        transform.translation.y = target.y;
        transform.rotation = Quat::IDENTITY;
    }
}

type AlienNameplateQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Alien, &'static Position2D, &'static StatusEffects),
    Without<NpcNameplate>,
>;

#[derive(SystemParam)]
pub struct SyncNameplateTargets<'w, 's> {
    alien_q: AlienNameplateQuery<'w, 's>,
    ambient_q: Query<'w, 's, &'static Position2D, (With<AmbientShip>, Without<NpcNameplate>)>,
    fleet_q: Query<'w, 's, (&'static FleetUnit, &'static Position2D), Without<NpcNameplate>>,
    hub_q: Query<'w, 's, &'static Position2D, (With<MiningHub>, Without<NpcNameplate>)>,
    factory_q: Query<'w, 's, &'static Position2D, (With<OutpostFactory>, Without<NpcNameplate>)>,
    asteroid_q: Query<'w, 's, &'static Position2D, (With<AsteroidNode>, Without<NpcNameplate>)>,
}

type NameplatePlateQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static NpcNameplate,
        &'static mut NameplateCache,
        &'static mut Transform,
        &'static mut Text2d,
        &'static mut Visibility,
    ),
    Without<Camera2d>,
>;

pub fn sync_npc_nameplates(
    mut commands: Commands,
    fleet_selection: Res<FleetSelection>,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    targets: SyncNameplateTargets,
    mut plates_q: NameplatePlateQuery,
) {
    let (cam_scale, viewport) = camera_q.single().ok().map_or((1.0, None), |(tf, proj)| {
        let scale = match proj {
            Projection::Orthographic(ortho) => ortho.scale,
            _ => 1.0,
        };
        (
            scale,
            Some(crate::gizmos::compute_visible_aabb_with_margin(
                tf, proj, 140.0,
            )),
        )
    });
    let in_view = |p: Vec2| viewport.is_none_or(|v| v.contains(p));
    let total_fleet = targets.fleet_q.iter().count();
    let hide_mass_fleet_plates = total_fleet > 24 || cam_scale > 1.8;

    for (plate_entity, plate, mut cache, mut transform, mut text, mut vis) in &mut plates_q {
        if let Ok((alien, pos, status)) = targets.alien_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis == Visibility::Hidden {
                continue;
            }
            sync_plate_transform(&mut transform, pos.0, plate.y_offset);

            let chilled = status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Chill && e.remaining_ms > 0.0);
            let corroded = status
                .active
                .iter()
                .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0);

            if chilled != cache.chilled || corroded != cache.corroded {
                cache.chilled = chilled;
                cache.corroded = corroded;
                let base = alien_display_name(alien.alien_type);
                text.0 = match (chilled, corroded) {
                    (true, true) => format!("{base} [CHILL][ACID]"),
                    (true, false) => format!("{base} [CHILL]"),
                    (false, true) => format!("{base} [ACID]"),
                    (false, false) => base.to_string(),
                };
            }
        } else if let Ok(pos) = targets.ambient_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                sync_plate_transform(&mut transform, pos.0, plate.y_offset);
            }
        } else if let Ok((unit, pos)) = targets.fleet_q.get(plate.target) {
            let is_selected = fleet_selection.is_selected(unit.id);
            let desired_vis = if !in_view(pos.0) || (hide_mass_fleet_plates && !is_selected) {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                sync_plate_transform(&mut transform, pos.0, plate.y_offset);
            }
        } else if let Ok(pos) = targets.hub_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                sync_plate_transform(&mut transform, pos.0, plate.y_offset);
            }
        } else if let Ok(pos) = targets.factory_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                sync_plate_transform(&mut transform, pos.0, plate.y_offset);
            }
        } else if let Ok(pos) = targets.asteroid_q.get(plate.target) {
            let desired_vis = if in_view(pos.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if *vis != desired_vis {
                *vis = desired_vis;
            }
            if desired_vis != Visibility::Hidden {
                sync_plate_transform(&mut transform, pos.0, plate.y_offset);
            }
        } else {
            commands.entity(plate_entity).despawn();
        }
    }
}
