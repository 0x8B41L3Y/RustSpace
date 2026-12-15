//! Viewport-culled 2D world Gizmos: floating HP/shield bars, aiming reticle, sniper telegraphs,
//! shield tethers, proximity mine trigger rings, and Tactical Command coordinate grid overlay.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::defense::{
    TURRET_HIT_RADIUS, TURRET_MAX_BUILD_RADIUS, TurretKind, WARP_CORE_POSITION, can_place_turret,
    turret_stats,
};
use domain::fleet::{FleetUnitKind, rect_from_drag_points};
use domain::industry::{
    MINING_HUB_MAX_ASTEROID_DIST, MINING_HUB_TETHER_RADIUS, MINING_HUB_TURRET_PERIMETER_RADIUS,
    StructureKind, can_place_outpost_structure_with_stronghold, factory_stats,
    sector_asteroid_nodes, sector_supports_outposts, structure_stats,
};
use domain::models::{AlienType, Position};
use domain::sector::SectorId;
use sim::{
    ActiveSector, AimState, Alien, AlliedShieldTether, AsteroidNode, Combatant, DefenseTurret,
    FleetOrder, FleetUnit, Health, JumpGate, LootPickup, MiningBot, MiningBotState, MiningHub,
    OutpostFactory, Player, PlayerInput, PlayerProgression, Position2D, ProximityMine, Shield,
    ShieldTether, SniperTelegraph, StrongholdCore, WarpCore, WorldConfig, from_bevy_vec2,
    to_bevy_vec2,
};

use crate::input::{ControlMode, FleetSelection};

const CULL_MARGIN_PX: f32 = 120.0;
const TACTICAL_GRID_CELL_PX: f32 = 256.0;

#[derive(Clone, Copy)]
pub(crate) struct ViewportAabb {
    pub(crate) min: Vec2,
    pub(crate) max: Vec2,
}

impl ViewportAabb {
    #[inline]
    #[must_use]
    pub(crate) fn contains(self, pos: Vec2) -> bool {
        pos.x >= self.min.x && pos.x <= self.max.x && pos.y >= self.min.y && pos.y <= self.max.y
    }

    #[inline]
    #[must_use]
    pub(crate) fn contains_with_margin(self, pos: Vec2, extra_margin: f32) -> bool {
        pos.x >= self.min.x - extra_margin
            && pos.x <= self.max.x + extra_margin
            && pos.y >= self.min.y - extra_margin
            && pos.y <= self.max.y + extra_margin
    }
}

pub(crate) fn compute_visible_aabb_with_margin(
    cam_transform: &Transform,
    projection: &Projection,
    margin_px: f32,
) -> ViewportAabb {
    let center = cam_transform.translation.truncate();
    if let Projection::Orthographic(ortho) = projection
        && ortho.area.width() > 1.0
        && ortho.area.height() > 1.0
    {
        return ViewportAabb {
            min: center + ortho.area.min - Vec2::splat(margin_px),
            max: center + ortho.area.max + Vec2::splat(margin_px),
        };
    }
    let fallback_half = Vec2::new(1400.0, 900.0);
    ViewportAabb {
        min: center - fallback_half - Vec2::splat(margin_px),
        max: center + fallback_half + Vec2::splat(margin_px),
    }
}

fn compute_visible_aabb(cam_transform: &Transform, projection: &Projection) -> ViewportAabb {
    compute_visible_aabb_with_margin(cam_transform, projection, CULL_MARGIN_PX)
}

#[derive(Default)]
pub struct BuildGhostScratch {
    existing_hubs: Vec<Position>,
    existing_other: Vec<Position>,
}

#[derive(SystemParam)]
pub struct GizmoWorldState<'w, 's> {
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    control_mode: Res<'w, ControlMode>,
    fleet_selection: Res<'w, FleetSelection>,
    player_input: Res<'w, PlayerInput>,
    progression: Res<'w, PlayerProgression>,
    stronghold_q: Query<'w, 's, (&'static Position2D, &'static Health), With<StrongholdCore>>,
    ghost_scratch: Local<'s, BuildGhostScratch>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn draw_world_gizmos(
    time: Res<Time>,
    mut gizmos: Gizmos,
    mut state: GizmoWorldState,
    camera_q: Query<(&Transform, &Projection), With<Camera2d>>,
    player_q: Query<(&Position2D, &AimState, &Health, &Shield), With<Player>>,
    alien_q: Query<
        (
            Entity,
            &Alien,
            &Position2D,
            &Health,
            &Shield,
            Option<&SniperTelegraph>,
            Option<&ShieldTether>,
        ),
        With<Alien>,
    >,
    fleet_q: Query<
        (
            &FleetUnit,
            &Combatant,
            &Position2D,
            &Health,
            &Shield,
            Option<&AlliedShieldTether>,
        ),
        Without<Alien>,
    >,
    core_q: Query<(&Position2D, &Health, &Shield), (With<WarpCore>, Without<Alien>)>,
    turret_q: Query<
        (&DefenseTurret, &Position2D, &Health, &Shield),
        (
            Without<Alien>,
            Without<WarpCore>,
            Without<MiningHub>,
            Without<OutpostFactory>,
        ),
    >,
    hub_q: Query<
        (&MiningHub, &Position2D, &Health, &Shield),
        (
            Without<Alien>,
            Without<WarpCore>,
            Without<DefenseTurret>,
            Without<OutpostFactory>,
        ),
    >,
    factory_q: Query<
        (&OutpostFactory, &Position2D, &Health, &Shield),
        (
            Without<Alien>,
            Without<WarpCore>,
            Without<DefenseTurret>,
            Without<MiningHub>,
        ),
    >,
    bot_q: Query<(&MiningBot, &Position2D)>,
    asteroid_q: Query<(&AsteroidNode, &Position2D)>,
    gate_q: Query<(&Position2D, &JumpGate)>,
    loot_q: Query<(&Position2D, &LootPickup)>,
    mine_q: Query<(&Position2D, &ProximityMine)>,
) {
    let active_sector = &state.active_sector;
    let config = &state.config;
    let control_mode = &state.control_mode;
    let fleet_selection = &state.fleet_selection;
    let player_input = &state.player_input;
    let progression = &state.progression;

    let visible = camera_q
        .single()
        .ok()
        .map(|(tf, proj)| compute_visible_aabb(tf, proj));

    // Tactical Command coordinate grid overlay (clipped to visible camera bounds & sector bounds)
    if **control_mode == ControlMode::TacticalCommand
        && let Some(aabb) = visible
    {
        draw_tactical_grid_overlay(&mut gizmos, config, aabb);
    }

    if config.has_safe_zone {
        let safe_zone = config.safe_zone_rect();
        let safe_center = to_bevy_vec2(safe_zone.center());
        gizmos.rect_2d(
            Isometry2d::from_translation(safe_center),
            Vec2::new(safe_zone.width, safe_zone.height),
            Color::srgba(0.15, 1.8, 0.85, 0.7),
        );
    }

    // Rotating concentric Jump Gate energy spokes & interaction rings
    let t = time.elapsed_secs();
    for (gate_pos, gate) in &gate_q {
        let center = gate_pos.0;
        if visible.is_some_and(|aabb| !aabb.contains(center)) {
            continue;
        }
        gizmos.circle_2d(
            Isometry2d::from_translation(center),
            gate.radius,
            Color::srgba(0.30, 2.2, 3.0, 0.35),
        );
        for i in 0..4 {
            let angle = t * 1.15 + (i as f32) * std::f32::consts::FRAC_PI_2;
            let dir = Vec2::new(angle.cos(), angle.sin());
            gizmos.line_2d(
                center + dir * 74.0,
                center + dir * 94.0,
                Color::srgb(0.45, 2.6, 3.4),
            );
            let inner_angle = -t * 1.65 + (i as f32) * std::f32::consts::FRAC_PI_2;
            let inner_dir = Vec2::new(inner_angle.cos(), inner_angle.sin());
            gizmos.line_2d(
                center + inner_dir * 32.0,
                center + inner_dir * 60.0,
                Color::srgb(2.1, 0.5, 3.2),
            );
        }
    }

    if let Ok((pos, aim, health, shield)) = player_q.single() {
        draw_status_bars(&mut gizmos, pos.0, 44.0, health, shield);

        // Glowing cyan tractor-beam tether to any pickup currently being pulled
        for (loot_pos, pickup) in &loot_q {
            if pickup.is_being_pulled {
                gizmos.line_2d(pos.0, loot_pos.0, Color::srgba(0.25, 2.5, 3.4, 0.85));
            }
        }

        if **control_mode == ControlMode::TacticalCommand {
            // Pulsing flagship beacon ring in Tactical Command mode
            let beacon_pulse = 1.0 + 0.14 * (t * 4.5).sin();
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                48.0 * beacon_pulse,
                Color::srgba(0.25, 2.5, 3.2, 0.85),
            );
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                66.0 * beacon_pulse,
                Color::srgba(2.4, 1.7, 0.25, 0.45),
            );
        } else {
            if let Some(wp) = state.player_input.autopilot_target {
                let in_view = visible.is_none_or(|aabb| aabb.contains(wp));
                if in_view {
                    let wp_pulse = 0.5 + 0.5 * (t * 4.5).sin();
                    let outer_r = 18.0 + 6.0 * wp_pulse;
                    let ring_color = Color::srgba(0.30, 2.2, 2.9, 0.45 + 0.35 * wp_pulse);
                    gizmos.circle_2d(Isometry2d::from_translation(wp), outer_r, ring_color);
                    gizmos.circle_2d(
                        Isometry2d::from_translation(wp),
                        8.0,
                        Color::srgba(0.40, 2.5, 3.2, 0.75),
                    );
                    let tick = 5.0;
                    gizmos.line_2d(
                        wp + Vec2::new(-outer_r - tick, 0.0),
                        wp + Vec2::new(-outer_r + 2.0, 0.0),
                        ring_color,
                    );
                    gizmos.line_2d(
                        wp + Vec2::new(outer_r - 2.0, 0.0),
                        wp + Vec2::new(outer_r + tick, 0.0),
                        ring_color,
                    );
                    gizmos.line_2d(
                        wp + Vec2::new(0.0, -outer_r - tick),
                        wp + Vec2::new(0.0, -outer_r + 2.0),
                        ring_color,
                    );
                    gizmos.line_2d(
                        wp + Vec2::new(0.0, outer_r - 2.0),
                        wp + Vec2::new(0.0, outer_r + tick),
                        ring_color,
                    );
                }
            }

            let to_cursor = aim.target_world - pos.0;
            let clamped_dist = to_cursor.length().min(config.shooting_range);
            if clamped_dist > 10.0 {
                let sight_end = pos.0 + to_cursor.normalize_or_zero() * clamped_dist;
                gizmos.line_2d(pos.0, sight_end, Color::srgba(0.2, 1.6, 2.0, 0.2));
            }

            let reticle = aim.target_world;
            let cyan = Color::srgb(0.3, 2.2, 2.8);
            gizmos.circle_2d(Isometry2d::from_translation(reticle), 10.0, cyan);
            gizmos.line_2d(
                reticle + Vec2::new(-16.0, 0.0),
                reticle + Vec2::new(-6.0, 0.0),
                cyan,
            );
            gizmos.line_2d(
                reticle + Vec2::new(6.0, 0.0),
                reticle + Vec2::new(16.0, 0.0),
                cyan,
            );
            gizmos.line_2d(
                reticle + Vec2::new(0.0, -16.0),
                reticle + Vec2::new(0.0, -6.0),
                cyan,
            );
            gizmos.line_2d(
                reticle + Vec2::new(0.0, 6.0),
                reticle + Vec2::new(0.0, 16.0),
                cyan,
            );
        }
    }

    let pulse = 0.55 + 0.45 * (t * 28.0).sin().abs();
    for (_, alien, pos, health, shield, telegraph, tether) in &alien_q {
        let in_view = visible.is_none_or(|aabb| aabb.contains(pos.0));
        if in_view {
            let bar_offset = match alien.alien_type {
                AlienType::Mite => 20.0,
                AlienType::Juggernaut | AlienType::HiveCarrier => 54.0,
                _ => 42.0,
            };
            draw_status_bars(&mut gizmos, pos.0, bar_offset, health, shield);
        }
        if let Some(tele) = telegraph
            && (in_view || visible.is_none_or(|aabb| aabb.contains(tele.target_pos)))
        {
            if tele.locked {
                let locked_end =
                    pos.0 + Vec2::new(tele.locked_angle.cos(), tele.locked_angle.sin()) * 580.0;
                gizmos.line_2d(pos.0, locked_end, Color::srgba(3.8, 0.95, 0.95, 0.96));
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    34.0,
                    Color::srgba(3.6, 0.35, 0.45, 0.92),
                );
            } else {
                gizmos.line_2d(pos.0, tele.target_pos, Color::srgba(3.0, 0.2, 0.2, pulse));
            }
        }
        if let Some(tether) = tether
            && (in_view || visible.is_none_or(|aabb| aabb.contains(tether.target_pos)))
        {
            gizmos.line_2d(pos.0, tether.target_pos, Color::srgba(0.25, 2.8, 3.0, 0.85));
        }
    }

    // Viewport-culled HP/shield bars, selection rings, order lines & healing beams for Personal Fleet units
    let is_tactical = **control_mode == ControlMode::TacticalCommand;
    for (unit, combatant, pos, health, shield, tether) in &fleet_q {
        let in_view = visible.is_none_or(|aabb| aabb.contains(pos.0));
        let is_selected = fleet_selection.is_selected(unit.id);

        if in_view {
            let bar_offset = match unit.kind {
                FleetUnitKind::SiegeFrigate => 38.0,
                _ => 28.0,
            };
            draw_status_bars(&mut gizmos, pos.0, bar_offset, health, shield);

            if is_selected {
                let ring_r = combatant.hit_radius + 7.0;
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    ring_r,
                    Color::srgba(0.20, 2.8, 1.25, 0.92),
                );
            }
        }

        if is_tactical && is_selected {
            match unit.order {
                FleetOrder::MoveTo(dest) => {
                    gizmos.line_2d(pos.0, dest, Color::srgba(0.20, 2.2, 1.35, 0.35));
                    gizmos.circle_2d(
                        Isometry2d::from_translation(dest),
                        6.0,
                        Color::srgba(0.25, 2.4, 1.45, 0.55),
                    );
                }
                FleetOrder::AttackMove(dest) => {
                    gizmos.line_2d(pos.0, dest, Color::srgba(2.4, 1.4, 0.25, 0.42));
                    gizmos.circle_2d(
                        Isometry2d::from_translation(dest),
                        6.5,
                        Color::srgba(2.6, 1.5, 0.25, 0.65),
                    );
                }
                FleetOrder::FocusTarget(target_entity) => {
                    if let Ok((_, _, tpos, ..)) = alien_q.get(target_entity) {
                        gizmos.line_2d(pos.0, tpos.0, Color::srgba(2.8, 0.30, 0.35, 0.50));
                    }
                }
                FleetOrder::EscortFlagship | FleetOrder::HoldPosition(_) => {}
            }
        }

        if let Some(tether) = tether
            && (in_view || visible.is_none_or(|aabb| aabb.contains(tether.target_pos)))
        {
            gizmos.line_2d(pos.0, tether.target_pos, Color::srgba(0.25, 3.0, 2.4, 0.90));
        }
    }

    // Tactical Command marquee drag-selection box & Attack-Move amber crosshair
    if is_tactical {
        if let Some((start, current)) = fleet_selection.active_drag_box() {
            let rect = rect_from_drag_points(from_bevy_vec2(start), from_bevy_vec2(current));
            let center = to_bevy_vec2(rect.center());
            gizmos.rect_2d(
                Isometry2d::from_translation(center),
                Vec2::new(rect.width, rect.height),
                Color::srgba(0.25, 2.8, 1.65, 0.90),
            );
        }

        if fleet_selection.attack_move_armed {
            let cursor = player_input.aim_world_pos;
            let amber = Color::srgb(3.0, 1.6, 0.25);
            gizmos.circle_2d(Isometry2d::from_translation(cursor), 14.0, amber);
            gizmos.line_2d(
                cursor + Vec2::new(-22.0, 0.0),
                cursor + Vec2::new(-8.0, 0.0),
                amber,
            );
            gizmos.line_2d(
                cursor + Vec2::new(8.0, 0.0),
                cursor + Vec2::new(22.0, 0.0),
                amber,
            );
            gizmos.line_2d(
                cursor + Vec2::new(0.0, -22.0),
                cursor + Vec2::new(0.0, -8.0),
                amber,
            );
            gizmos.line_2d(
                cursor + Vec2::new(0.0, 8.0),
                cursor + Vec2::new(0.0, 22.0),
                amber,
            );
        }
    }

    // Warp Core & Defense Turrets HP/shield bars, aura rings, and interactive placement ghost
    for (pos, hp, sh) in &core_q {
        if visible.is_none_or(|aabb| aabb.contains(pos.0)) {
            draw_status_bars(&mut gizmos, pos.0, 72.0, hp, sh);
            let pulse = 1.0 + 0.05 * (t * 3.0).sin();
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                66.0 * pulse,
                Color::srgba(2.8, 2.0, 0.45, 0.45),
            );
        }
    }

    for (turret, pos, hp, sh) in &turret_q {
        if visible.is_none_or(|aabb| aabb.contains(pos.0)) {
            draw_status_bars(&mut gizmos, pos.0, 34.0, hp, sh);
            if turret.kind == TurretKind::ShieldDome {
                let stats = turret_stats(turret.kind);
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    stats.range,
                    Color::srgba(0.25, 2.4, 2.0, 0.22),
                );
            }
        }
    }

    // Viewport-culled HP/shield bars & subtle tether rings for open-sector Mining Hubs
    for (hub, pos, hp, sh) in &hub_q {
        if visible.is_none_or(|aabb| aabb.contains(pos.0)) {
            draw_status_bars(&mut gizmos, pos.0, 56.0, hp, sh);
            let is_selected_hub = fleet_selection.selected_hub_id == Some(hub.structure_id);
            gizmos.circle_2d(
                Isometry2d::from_translation(pos.0),
                hub.tether_radius,
                if is_selected_hub {
                    Color::srgba(2.8, 2.0, 0.40, 0.36)
                } else {
                    Color::srgba(2.2, 1.65, 0.35, 0.14)
                },
            );
            if is_selected_hub {
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    52.0,
                    Color::srgba(0.35, 3.0, 2.6, 0.92),
                );
            }
        }
    }

    // Viewport-culled pulsing HDR amber-gold mining beams & spark arcs for active MiningBots
    for (bot, pos) in &bot_q {
        if bot.state != MiningBotState::Mining {
            continue;
        }
        if visible.is_some_and(|aabb| !aabb.contains(pos.0) && !aabb.contains(bot.target_pos)) {
            continue;
        }
        let beam_pulse = 0.70 + 0.30 * (t * 22.0 + pos.0.x * 0.05).sin().abs();
        let dir = (bot.target_pos - pos.0).normalize_or(Vec2::X);
        let muzzle = pos.0 + dir * 11.0;
        let impact = bot.target_pos - dir * 18.0;
        gizmos.line_2d(
            muzzle,
            impact,
            Color::srgba(3.2 * beam_pulse, 2.1 * beam_pulse, 0.35, 0.92),
        );
        // Tiny glowing spark arcs at the asteroid contact point
        let perp = Vec2::new(-dir.y, dir.x);
        let spark_a = ((t * 18.0 + pos.0.y).sin()) * 9.0;
        let spark_b = ((t * 23.0 + pos.0.x).cos()) * 8.0;
        gizmos.line_2d(
            impact,
            impact - dir * 7.0 + perp * spark_a,
            Color::srgba(3.6, 2.6, 0.65, 0.85),
        );
        gizmos.line_2d(
            impact,
            impact - dir * 6.0 - perp * spark_b,
            Color::srgba(3.4, 2.2, 0.45, 0.78),
        );
    }

    // Viewport-culled HP/shield bars, neon energy tethers & production progress bars for Outpost Factories
    for (factory, pos, hp, sh) in &factory_q {
        let in_view = visible.is_none_or(|aabb| aabb.contains(pos.0));
        if let Some((_, hpos, _, _)) = hub_q
            .iter()
            .find(|(h, _, _, _)| h.structure_id == factory.parent_hub_id)
            && (in_view || visible.is_none_or(|aabb| aabb.contains(hpos.0)))
        {
            let tether_pulse = 0.65 + 0.35 * (t * 4.0 + pos.0.x * 0.02).sin();
            gizmos.line_2d(
                hpos.0,
                pos.0,
                Color::srgba(0.35 * tether_pulse + 0.55, 2.2 * tether_pulse, 2.0, 0.42),
            );
        }

        if in_view {
            let fstats = factory_stats(factory.kind);
            draw_status_bars(&mut gizmos, pos.0, fstats.hit_radius + 14.0, hp, sh);

            let bar_w = 50.0;
            let bar_y = pos.0.y - fstats.hit_radius - 6.0;
            let prog = factory.cycle_progress.clamp(0.0, 1.0);
            gizmos.line_2d(
                Vec2::new(pos.0.x - bar_w * 0.5, bar_y),
                Vec2::new(pos.0.x + bar_w * 0.5, bar_y),
                Color::srgba(0.08, 0.12, 0.18, 0.85),
            );
            if prog > 0.0 {
                gizmos.line_2d(
                    Vec2::new(pos.0.x - bar_w * 0.5, bar_y),
                    Vec2::new(pos.0.x - bar_w * 0.5 + bar_w * prog, bar_y),
                    Color::srgb(0.30, 2.6, 3.0),
                );
            }

            if fleet_selection.selected_factory_id == Some(factory.structure_id) {
                gizmos.circle_2d(
                    Isometry2d::from_translation(pos.0),
                    fstats.hit_radius + 10.0,
                    Color::srgba(0.35, 3.0, 2.6, 0.92),
                );
            }
        }
    }

    // Open-sector Outpost placement ghost, range rings, and pulsing AsteroidNode highlights
    if sector_supports_outposts(active_sector.current)
        && let Some(kind) = fleet_selection.pending_outpost_structure
    {
        let cursor = player_input.aim_world_pos;
        state.ghost_scratch.existing_hubs.clear();
        state
            .ghost_scratch
            .existing_hubs
            .extend(hub_q.iter().map(|(_, p, _, _)| from_bevy_vec2(p.0)));
        state.ghost_scratch.existing_other.clear();
        state.ghost_scratch.existing_other.extend(
            turret_q
                .iter()
                .map(|(_, p, _, _)| from_bevy_vec2(p.0))
                .chain(factory_q.iter().map(|(_, p, _, _)| from_bevy_vec2(p.0))),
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
                let ring_pulse = 1.0 + 0.12 * (t * 5.0).sin();
                for (node, apos) in &asteroid_q {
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
                for (_, hpos, _, _) in &hub_q {
                    gizmos.circle_2d(
                        Isometry2d::from_translation(hpos.0),
                        MINING_HUB_TURRET_PERIMETER_RADIUS,
                        Color::srgba(0.35, 2.0, 2.4, 0.28),
                    );
                }
            }
            StructureKind::Factory(_) => {
                for (_, hpos, _, _) in &hub_q {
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
        let core_pos = core_q
            .single()
            .map_or(WARP_CORE_POSITION, |(p, _, _)| from_bevy_vec2(p.0));
        let core_bevy = to_bevy_vec2(core_pos);
        gizmos.circle_2d(
            Isometry2d::from_translation(core_bevy),
            TURRET_MAX_BUILD_RADIUS,
            Color::srgba(0.35, 1.8, 2.2, 0.22),
        );

        state.ghost_scratch.existing_other.clear();
        state
            .ghost_scratch
            .existing_other
            .extend(turret_q.iter().map(|(_, p, _, _)| from_bevy_vec2(p.0)));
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

    // Viewport-culled dotted trigger-radius ring around every ProximityMine
    for (mine_pos, mine) in &mine_q {
        if visible.is_some_and(|aabb| !aabb.contains(mine_pos.0)) {
            continue;
        }
        let armed = mine.arm_timer <= 0.0;
        let ring_color = if armed {
            Color::srgba(2.4, 0.25, 0.30, 0.38)
        } else {
            Color::srgba(1.4, 0.45, 0.25, 0.22)
        };
        let segments = 12usize;
        let step = std::f32::consts::TAU / segments as f32;
        for i in 0..segments {
            let a0 = i as f32 * step;
            let a1 = a0 + step * 0.45;
            let p0 = mine_pos.0 + Vec2::new(a0.cos(), a0.sin()) * mine.trigger_radius;
            let p1 = mine_pos.0 + Vec2::new(a1.cos(), a1.sin()) * mine.trigger_radius;
            gizmos.line_2d(p0, p1, ring_color);
        }
    }
}

fn draw_tactical_grid_overlay(gizmos: &mut Gizmos, config: &WorldConfig, aabb: ViewportAabb) {
    let bounds = config.world_bounds();
    let min_x = aabb.min.x.max(bounds.min_x);
    let max_x = aabb.max.x.min(bounds.max_x);
    let min_y = aabb.min.y.max(bounds.min_y);
    let max_y = aabb.max.y.min(bounds.max_y);

    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let minor_color = Color::srgba(0.14, 0.85, 1.0, 0.14);
    let major_color = Color::srgba(0.22, 1.15, 1.35, 0.28);

    let start_gx = (min_x / TACTICAL_GRID_CELL_PX).ceil() as i32;
    let end_gx = (max_x / TACTICAL_GRID_CELL_PX).floor() as i32;
    for gx in start_gx..=end_gx {
        let x = gx as f32 * TACTICAL_GRID_CELL_PX;
        let color = if gx % 4 == 0 {
            major_color
        } else {
            minor_color
        };
        gizmos.line_2d(Vec2::new(x, min_y), Vec2::new(x, max_y), color);
    }

    let start_gy = (min_y / TACTICAL_GRID_CELL_PX).ceil() as i32;
    let end_gy = (max_y / TACTICAL_GRID_CELL_PX).floor() as i32;
    for gy in start_gy..=end_gy {
        let y = gy as f32 * TACTICAL_GRID_CELL_PX;
        let color = if gy % 4 == 0 {
            major_color
        } else {
            minor_color
        };
        gizmos.line_2d(Vec2::new(min_x, y), Vec2::new(max_x, y), color);
    }
}

fn draw_status_bars(
    gizmos: &mut Gizmos,
    origin: Vec2,
    y_offset: f32,
    health: &Health,
    shield: &Shield,
) {
    const BAR_WIDTH: f32 = 56.0;
    let half_w = BAR_WIDTH * 0.5;
    let hp_y = origin.y + y_offset;
    let sh_y = hp_y + 7.0;

    let hp_ratio = if health.max > 0.0 {
        (health.current / health.max).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let sh_ratio = if shield.max > 0.0 {
        (shield.current / shield.max).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let bg = Color::srgba(0.08, 0.08, 0.12, 0.85);
    let hp_color = Color::srgb(0.2, 1.6, 0.45);
    let sh_color = Color::srgb(0.25, 0.9, 2.2);

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, hp_y),
        Vec2::new(origin.x + half_w, hp_y),
        bg,
    );
    if hp_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, hp_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * hp_ratio, hp_y),
            hp_color,
        );
    }

    gizmos.line_2d(
        Vec2::new(origin.x - half_w, sh_y),
        Vec2::new(origin.x + half_w, sh_y),
        bg,
    );
    if sh_ratio > 0.0 {
        gizmos.line_2d(
            Vec2::new(origin.x - half_w, sh_y),
            Vec2::new(origin.x - half_w + BAR_WIDTH * sh_ratio, sh_y),
            sh_color,
        );
    }
}
