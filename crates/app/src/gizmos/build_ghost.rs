//! Outpost and Defense Gate turret placement ghosts, range rings, and valid/invalid highlights.

use bevy::prelude::*;
use domain::defense::{
    TURRET_HIT_RADIUS, TURRET_MAX_BUILD_RADIUS, WARP_CORE_POSITION, can_place_turret, turret_stats,
};
use domain::industry::{
    MINING_HUB_MAX_ASTEROID_DIST, MINING_HUB_TETHER_RADIUS, MINING_HUB_TURRET_PERIMETER_RADIUS,
    StructureKind, can_place_outpost_structure_with_stronghold, sector_asteroid_nodes,
    sector_supports_outposts, structure_stats,
};
use domain::sector::SectorId;
use sim::{
    Alien, AsteroidNode, DefenseTurret, Health, MiningHub, OutpostFactory, Position2D, Shield,
    WarpCore, from_bevy_vec2, to_bevy_vec2,
};

use super::{GizmoWorldState, ViewportAabb};

pub(super) type HubQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static MiningHub,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (
        Without<Alien>,
        Without<WarpCore>,
        Without<DefenseTurret>,
        Without<OutpostFactory>,
    ),
>;
pub(super) type TurretQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static DefenseTurret,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (
        Without<Alien>,
        Without<WarpCore>,
        Without<MiningHub>,
        Without<OutpostFactory>,
    ),
>;
pub(super) type FactoryQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static OutpostFactory,
        &'static Position2D,
        &'static Health,
        &'static Shield,
    ),
    (
        Without<Alien>,
        Without<WarpCore>,
        Without<DefenseTurret>,
        Without<MiningHub>,
    ),
>;
pub(super) type AsteroidQuery<'w, 's> = Query<'w, 's, (&'static AsteroidNode, &'static Position2D)>;
pub(super) type CoreQuery<'w, 's> = Query<
    'w,
    's,
    (&'static Position2D, &'static Health, &'static Shield),
    (With<WarpCore>, Without<Alien>),
>;

pub(super) struct BuildGhostQueries<'a, 'w, 's> {
    pub(super) hub_q: &'a HubQuery<'w, 's>,
    pub(super) turret_q: &'a TurretQuery<'w, 's>,
    pub(super) factory_q: &'a FactoryQuery<'w, 's>,
    pub(super) asteroid_q: &'a AsteroidQuery<'w, 's>,
    pub(super) core_q: &'a CoreQuery<'w, 's>,
}

pub(super) fn draw_build_ghost_gizmos(
    gizmos: &mut Gizmos,
    time_secs: f32,
    visible: Option<ViewportAabb>,
    state: &mut GizmoWorldState,
    queries: &BuildGhostQueries<'_, '_, '_>,
) {
    let active_sector = &state.active_sector;
    let config = &state.config;
    let fleet_selection = &state.fleet_selection;
    let player_input = &state.player_input;
    let progression = &state.progression;

    // Open-sector Outpost placement ghost, range rings, and pulsing AsteroidNode highlights
    if sector_supports_outposts(active_sector.current)
        && let Some(kind) = fleet_selection.pending_outpost_structure
    {
        let cursor = player_input.aim_world_pos;
        state.ghost_scratch.existing_hubs.clear();
        state
            .ghost_scratch
            .existing_hubs
            .extend(queries.hub_q.iter().map(|(_, p, _, _)| from_bevy_vec2(p.0)));
        state.ghost_scratch.existing_other.clear();
        state.ghost_scratch.existing_other.extend(
            queries
                .turret_q
                .iter()
                .map(|(_, p, _, _)| from_bevy_vec2(p.0))
                .chain(
                    queries
                        .factory_q
                        .iter()
                        .map(|(_, p, _, _)| from_bevy_vec2(p.0)),
                ),
        );
        let asteroids = sector_asteroid_nodes(active_sector.current);
        let active_stronghold_pos = state
            .stronghold_q
            .iter()
            .find(|(_, hp)| hp.current > 0.0)
            .map(|(p, _)| from_bevy_vec2(p.0));

        let stats = structure_stats(kind);
        let affordable = progression.credits >= stats.credit_cost
            && progression.scrap >= stats.scrap_cost
            && progression.ore >= stats.ore_cost;
        let valid = affordable
            && can_place_outpost_structure_with_stronghold(
                active_sector.current,
                kind,
                from_bevy_vec2(cursor),
                &state.ghost_scratch.existing_hubs,
                &state.ghost_scratch.existing_other,
                &asteroids,
                active_stronghold_pos,
            )
            .is_ok();

        let (ghost_color, range_color) = if valid {
            (
                Color::srgba(0.25, 3.0, 1.35, 0.85),
                Color::srgba(0.25, 2.6, 1.45, 0.32),
            )
        } else {
            (
                Color::srgba(3.0, 0.30, 0.30, 0.85),
                Color::srgba(2.8, 0.25, 0.25, 0.32),
            )
        };

        gizmos.circle_2d(
            Isometry2d::from_translation(cursor),
            stats.hit_radius,
            ghost_color,
        );
        if stats.range > 0.0 {
            gizmos.circle_2d(
                Isometry2d::from_translation(cursor),
                stats.range,
                range_color,
            );
        }

        match kind {
            StructureKind::MiningHub => {
                let ring_pulse = 1.0 + 0.12 * (time_secs * 5.0).sin();
                for (node, apos) in queries.asteroid_q {
                    let dist = cursor.distance(apos.0);
                    if dist <= MINING_HUB_MAX_ASTEROID_DIST {
                        gizmos.circle_2d(
                            Isometry2d::from_translation(apos.0),
                            (node.radius + 12.0) * ring_pulse,
                            Color::srgba(3.0, 2.0, 0.35, 0.88),
                        );
                        gizmos.line_2d(cursor, apos.0, Color::srgba(2.8, 1.85, 0.35, 0.45));
                    } else if visible.is_none_or(|aabb| aabb.contains(apos.0)) {
                        gizmos.circle_2d(
                            Isometry2d::from_translation(apos.0),
                            node.radius + 8.0,
                            Color::srgba(2.2, 1.5, 0.30, 0.25),
                        );
                    }
                }
            }
            StructureKind::Turret(_) => {
                for (_, hpos, _, _) in queries.hub_q {
                    gizmos.circle_2d(
                        Isometry2d::from_translation(hpos.0),
                        MINING_HUB_TURRET_PERIMETER_RADIUS,
                        Color::srgba(0.35, 2.0, 2.4, 0.28),
                    );
                }
            }
            StructureKind::Factory(_) => {
                for (_, hpos, _, _) in queries.hub_q {
                    gizmos.circle_2d(
                        Isometry2d::from_translation(hpos.0),
                        MINING_HUB_TETHER_RADIUS,
                        Color::srgba(0.45, 2.4, 2.0, 0.30),
                    );
                }
            }
        }
    }

    if active_sector.current == SectorId::DefenseGate
        && let Some(kind) = fleet_selection.pending_turret
    {
        let core_pos = queries
            .core_q
            .single()
            .map_or(WARP_CORE_POSITION, |(p, _, _)| from_bevy_vec2(p.0));
        let core_bevy = to_bevy_vec2(core_pos);
        gizmos.circle_2d(
            Isometry2d::from_translation(core_bevy),
            TURRET_MAX_BUILD_RADIUS,
            Color::srgba(0.35, 1.8, 2.2, 0.22),
        );

        state.ghost_scratch.existing_other.clear();
        state.ghost_scratch.existing_other.extend(
            queries
                .turret_q
                .iter()
                .map(|(_, p, _, _)| from_bevy_vec2(p.0)),
        );
        let cursor = player_input.aim_world_pos;
        let stats = turret_stats(kind);
        let affordable =
            progression.credits >= stats.credit_cost && progression.scrap >= stats.scrap_cost;
        let valid = affordable
            && can_place_turret(
                from_bevy_vec2(cursor),
                core_pos,
                &state.ghost_scratch.existing_other,
                config.world_bounds(),
            )
            .is_ok();

        let (ghost_color, range_color) = if valid {
            (
                Color::srgba(0.25, 3.0, 1.35, 0.85),
                Color::srgba(0.25, 2.6, 1.45, 0.32),
            )
        } else {
            (
                Color::srgba(3.0, 0.30, 0.30, 0.85),
                Color::srgba(2.8, 0.25, 0.25, 0.32),
            )
        };
        gizmos.circle_2d(
            Isometry2d::from_translation(cursor),
            TURRET_HIT_RADIUS,
            ghost_color,
        );
        gizmos.circle_2d(
            Isometry2d::from_translation(cursor),
            stats.range,
            range_color,
        );
    }
}
