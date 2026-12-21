//! Developer Debug Bar command processor extracted from `economy/mod.rs`.

use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::boss::default_boss_for_sector;
use domain::combat::is_destroyed;
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, calculate_escort_slot_position,
    calculate_garrison_patrol_position, fleet_unit_stats, hull_command_capacity,
};
use domain::models::{AlienType, Position};
use domain::movement::clamp_to_world_bounds;

use crate::components::FleetOrder;
use crate::messages::DevCommandMessage;
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::boss::spawn_boss_entity;
use super::super::fleet::{FleetSpawnParams, default_order_for_stance, spawn_fleet_unit};
use super::super::spawn_alien_entity;
use super::{EconomyAuxResources, EconomyCoreResources, EconomyQueries};

pub(super) fn process_dev_commands(
    commands: &mut Commands,
    dev_cmds: &mut MessageReader<DevCommandMessage>,
    core: &mut EconomyCoreResources,
    aux: &mut EconomyAuxResources,
    q: &mut EconomyQueries,
) {
    for cmd in dev_cmds.read() {
        match *cmd {
            DevCommandMessage::AddResources { credits, scrap } => {
                core.progression.credits = core.progression.credits.saturating_add(credits);
                core.progression.scrap = core.progression.scrap.saturating_add(scrap);
            }
            DevCommandMessage::GrantIndustryResources => {
                core.progression.ore = core.progression.ore.saturating_add(2_000);
            }
            DevCommandMessage::RefillAllAmmo => {
                core.ammo.refill_all();
            }
            DevCommandMessage::FullHeal => {
                if let Ok((_, _, _, mut hp, mut shield, _)) = q.player_q.single_mut() {
                    hp.current = hp.max;
                    shield.current = shield.max;
                }
            }
            DevCommandMessage::SpawnJuggernautNearPlayer => {
                if let Ok((p_pos, ..)) = q.player_q.single() {
                    let candidate = clamp_to_world_bounds(
                        Position::new(p_pos.0.x - 320.0, p_pos.0.y + 120.0),
                        core.config.world_bounds(),
                    );
                    let spawn_pos = if core.config.is_in_safe_zone(candidate) {
                        Vec2::new(
                            core.config.safe_zone_x - 220.0,
                            core.config.safe_zone_y + 200.0,
                        )
                    } else {
                        to_bevy_vec2(candidate)
                    };
                    spawn_alien_entity(
                        commands,
                        AlienType::Juggernaut,
                        spawn_pos,
                        &mut aux.next_alien_id,
                        &mut aux.rng,
                    );
                }
            }
            DevCommandMessage::SpawnTestFleetWing => {
                if let Ok((p_pos, aim, ..)) = q.player_q.single() {
                    let max_cmd = hull_command_capacity(core.loadout.active_hull);
                    let mut used_cmd: u32 = 0;
                    let mut wing_count: usize = 0;
                    let mut total_count: usize = 0;
                    for (_, unit, hp) in &q.fleet_q {
                        if !is_destroyed(hp.current) {
                            total_count += 1;
                            if unit.assignment == FleetAssignment::FlagshipWing {
                                used_cmd = used_cmd
                                    .saturating_add(fleet_unit_stats(unit.kind).command_cost);
                                wing_count += 1;
                            }
                        }
                    }

                    let wing = [
                        FleetUnitKind::VanguardInterceptor,
                        FleetUnitKind::VanguardInterceptor,
                        FleetUnitKind::AegisSupportDrone,
                        FleetUnitKind::SiegeFrigate,
                    ];
                    let bounds = core.config.world_bounds();
                    for kind in wing {
                        let cost = fleet_unit_stats(kind).command_cost;
                        if total_count >= MAX_SECTOR_FLEET_UNITS
                            || used_cmd.saturating_add(cost) > max_cmd
                        {
                            continue;
                        }
                        let slot = wing_count;
                        wing_count += 1;
                        total_count += 1;
                        used_cmd = used_cmd.saturating_add(cost);
                        let raw_pos = calculate_escort_slot_position(
                            from_bevy_vec2(p_pos.0),
                            aim.angle,
                            slot,
                            wing_count,
                        );
                        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                        let order =
                            default_order_for_stance(aux.fleet_state.default_stance, spawn_pos);
                        spawn_fleet_unit(
                            commands,
                            &mut aux.fleet_state,
                            FleetSpawnParams {
                                kind,
                                pos: spawn_pos,
                                heading: aim.angle,
                                slot_index: slot,
                                order,
                                assignment: FleetAssignment::FlagshipWing,
                                hp_override: None,
                                shield_override: None,
                            },
                        );
                    }
                }
            }
            DevCommandMessage::SpawnGarrisonArmy => {
                if let Ok((p_pos, ..)) = q.player_q.single() {
                    let mut total_count: usize = q
                        .fleet_q
                        .iter()
                        .filter(|(_, _, hp)| !is_destroyed(hp.current))
                        .count();
                    let nearest_hub = q
                        .hubs_q
                        .iter()
                        .filter(|(_, _, hp)| !is_destroyed(hp.current))
                        .min_by(|(_, a, _), (_, b, _)| {
                            a.0.distance_squared(p_pos.0)
                                .total_cmp(&b.0.distance_squared(p_pos.0))
                        })
                        .map(|(h, pos, _)| (h.structure_id, pos.0));
                    let (hub_id, anchor) = nearest_hub.unwrap_or((0, p_pos.0));
                    let bounds = core.config.world_bounds();
                    let composition: [(FleetUnitKind, usize); 3] = [
                        (FleetUnitKind::VanguardInterceptor, 12),
                        (FleetUnitKind::AegisSupportDrone, 4),
                        (FleetUnitKind::SiegeFrigate, 8),
                    ];
                    let mut spawned_idx = 0usize;
                    for (kind, count) in composition {
                        for _ in 0..count {
                            if total_count >= MAX_SECTOR_FLEET_UNITS {
                                break;
                            }
                            let angle = (spawned_idx as f32 / 24.0) * TAU;
                            let radius = 190.0 + ((spawned_idx % 4) as f32) * 28.0;
                            let raw_pos = calculate_garrison_patrol_position(
                                from_bevy_vec2(anchor),
                                angle,
                                radius,
                            );
                            let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                            spawn_fleet_unit(
                                commands,
                                &mut aux.fleet_state,
                                FleetSpawnParams {
                                    kind,
                                    pos: spawn_pos,
                                    heading: angle,
                                    slot_index: total_count,
                                    order: FleetOrder::EscortFlagship,
                                    assignment: FleetAssignment::Garrison {
                                        sector: core.active_sector.current,
                                        hub_id,
                                    },
                                    hp_override: None,
                                    shield_override: None,
                                },
                            );
                            total_count += 1;
                            spawned_idx += 1;
                        }
                    }
                }
            }
            DevCommandMessage::SpawnBoss(profile_opt) => {
                if let Ok((p_pos, ..)) = q.player_q.single() {
                    let profile = profile_opt
                        .unwrap_or_else(|| default_boss_for_sector(core.active_sector.current));
                    let candidate = clamp_to_world_bounds(
                        Position::new(p_pos.0.x - 480.0, p_pos.0.y + 220.0),
                        core.config.world_bounds(),
                    );
                    let spawn_pos = if core.config.has_safe_zone
                        && core.config.safe_zone_rect().contains(candidate)
                    {
                        Vec2::new(
                            (core.config.safe_zone_x - 320.0).max(160.0),
                            (core.config.safe_zone_y + 260.0).min(core.config.height - 160.0),
                        )
                    } else {
                        to_bevy_vec2(candidate)
                    };
                    spawn_boss_entity(
                        commands,
                        profile,
                        spawn_pos,
                        &mut aux.next_alien_id,
                        &mut aux.rng,
                    );
                }
            }
            DevCommandMessage::SkipToDefenseWave10 | DevCommandMessage::WarpToStronghold => {
                // Handled in `process_defense_commands_system` / `process_conquest_commands_system`.
            }
        }
    }
}
