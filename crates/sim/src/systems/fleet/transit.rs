//! Cross-sector troop transit timer tick, arrival deployment, and overflow-to-reserve routing.

use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::empire::AlertSeverity;
use domain::fleet::{
    FleetAssignment, MAX_SECTOR_FLEET_UNITS, SavedGarrisonUnit, TransitSquad,
    calculate_garrison_patrol_position,
};
use domain::industry::{StructureKind, sector_supports_outposts};
use domain::movement::clamp_to_world_bounds;
use domain::sector::sector_definition;

use crate::components::{FleetOrder, FleetUnit, Health, MiningHub, Position2D};
use crate::messages::{EmpireAlertMessage, TransitSquadArrivedMessage};
use crate::resources::{
    ActiveSector, EmpireReserveState, FleetCommandState, FleetTransitRegistry, SectorRegistry,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::{FleetSpawnParams, spawn_fleet_unit};

#[derive(SystemParam)]
pub struct TransitResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    fleet_state: ResMut<'w, FleetCommandState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    transit_registry: ResMut<'w, FleetTransitRegistry>,
    reserve_state: ResMut<'w, EmpireReserveState>,
}

#[derive(SystemParam)]
pub struct TransitMessages<'w> {
    arrived: MessageWriter<'w, TransitSquadArrivedMessage>,
    alerts: MessageWriter<'w, EmpireAlertMessage>,
}

type TransitHubQuery<'w, 's> =
    Query<'w, 's, (&'static MiningHub, &'static Position2D, &'static Health), Without<FleetUnit>>;

/// Ticks all active cross-sector troop transit squads in `SimSet::Ai`, deploying arrived units
/// into the active sector or destination sector's persisted garrison (routing any overflow over
/// `MAX_SECTOR_FLEET_UNITS` safely into [`EmpireReserveState`]) and emitting [`TransitSquadArrivedMessage`].
pub fn fleet_transit_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    mut res: TransitResources,
    mut msgs: TransitMessages,
    fleet_q: Query<&Health, With<FleetUnit>>,
    hubs_q: TransitHubQuery,
) {
    if res.transit_registry.squads.is_empty() {
        return;
    }

    let dt = time.delta_secs();
    let mut arrived: Vec<TransitSquad> = Vec::new();
    res.transit_registry.squads.retain_mut(|squad| {
        squad.remaining_secs -= dt;
        if squad.remaining_secs <= 0.0 {
            arrived.push(TransitSquad {
                id: squad.id,
                from_sector: squad.from_sector,
                to_sector: squad.to_sector,
                target_hub_id: squad.target_hub_id,
                units: std::mem::take(&mut squad.units),
                remaining_secs: squad.remaining_secs,
                total_secs: squad.total_secs,
            });
            false
        } else {
            true
        }
    });

    if arrived.is_empty() {
        return;
    }

    let mut active_fleet_count = fleet_q
        .iter()
        .filter(|hp| !is_destroyed(hp.current))
        .count();

    for squad in arrived {
        let requested_hub_id = squad.target_hub_id.unwrap_or(0);
        let mut deployed_count = 0usize;
        let mut overflow_to_reserve = 0usize;
        let mut resolved_hub_id: Option<u64> = None;

        if !sector_supports_outposts(squad.to_sector) {
            for u in squad.units {
                res.reserve_state.pool.add(u.kind, 1);
                overflow_to_reserve += 1;
            }
        } else if squad.to_sector == res.active_sector.current {
            let bounds = sector_definition(squad.to_sector).world_bounds;
            let resolved = hubs_q
                .iter()
                .find(|(h, _, hp)| {
                    requested_hub_id > 0
                        && h.structure_id == requested_hub_id
                        && !is_destroyed(hp.current)
                })
                .or_else(|| {
                    hubs_q
                        .iter()
                        .filter(|(_, _, hp)| !is_destroyed(hp.current))
                        .min_by_key(|(h, _, _)| h.structure_id)
                })
                .map(|(h, p, _)| (h.structure_id, p.0));

            if let Some((hub_id, anchor)) = resolved {
                resolved_hub_id = Some(hub_id);
                let unit_total = squad.units.len().max(1);
                for (idx, u) in squad.units.into_iter().enumerate() {
                    if active_fleet_count >= MAX_SECTOR_FLEET_UNITS {
                        res.reserve_state.pool.add(u.kind, 1);
                        overflow_to_reserve += 1;
                        continue;
                    }
                    let angle = (idx as f32 / unit_total as f32) * TAU;
                    let radius = 190.0 + ((idx % 4) as f32) * 24.0;
                    let raw_pos =
                        calculate_garrison_patrol_position(from_bevy_vec2(anchor), angle, radius);
                    let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                    spawn_fleet_unit(
                        &mut commands,
                        &mut res.fleet_state,
                        FleetSpawnParams {
                            kind: u.kind,
                            pos: clamped,
                            heading: angle,
                            slot_index: active_fleet_count,
                            order: FleetOrder::EscortFlagship,
                            assignment: FleetAssignment::Garrison {
                                sector: squad.to_sector,
                                hub_id,
                            },
                            hp_override: Some(u.hp),
                            shield_override: Some(u.shield),
                        },
                    );
                    active_fleet_count += 1;
                    deployed_count += 1;
                }
            } else {
                for u in squad.units {
                    res.reserve_state.pool.add(u.kind, 1);
                    overflow_to_reserve += 1;
                }
            }
        } else {
            let entry = res
                .sector_registry
                .sectors
                .entry(squad.to_sector)
                .or_default();
            let resolved = entry
                .structures
                .iter()
                .find(|s| {
                    requested_hub_id > 0
                        && s.kind == StructureKind::MiningHub
                        && s.structure_id == requested_hub_id
                        && s.hp > 0.0
                })
                .or_else(|| {
                    entry
                        .structures
                        .iter()
                        .filter(|s| s.kind == StructureKind::MiningHub && s.hp > 0.0)
                        .min_by_key(|s| s.structure_id)
                })
                .map(|s| s.structure_id);

            if let Some(hub_id) = resolved {
                resolved_hub_id = Some(hub_id);
                for u in squad.units {
                    if entry.garrison_units.len() + entry.sweep_units.len()
                        >= MAX_SECTOR_FLEET_UNITS
                    {
                        res.reserve_state.pool.add(u.kind, 1);
                        overflow_to_reserve += 1;
                        continue;
                    }
                    entry.garrison_units.push(SavedGarrisonUnit {
                        kind: u.kind,
                        hp: u.hp,
                        shield: u.shield,
                        hub_id,
                    });
                    deployed_count += 1;
                }
            } else {
                for u in squad.units {
                    res.reserve_state.pool.add(u.kind, 1);
                    overflow_to_reserve += 1;
                }
            }
        }

        let def = sector_definition(squad.to_sector);
        let report_hub = resolved_hub_id.or(squad.target_hub_id);
        if deployed_count > 0 {
            msgs.arrived.write(TransitSquadArrivedMessage {
                to_sector: squad.to_sector,
                hub_id: report_hub,
                unit_count: deployed_count,
            });
            let noun = if deployed_count == 1 { "ship" } else { "ships" };
            let detail = if overflow_to_reserve > 0 {
                format!(
                    "{deployed_count} {noun} arrived in {} ({overflow_to_reserve} overflow routed to Reserves)",
                    def.name
                )
            } else {
                format!("{deployed_count} {noun} arrived in {}", def.name)
            };
            msgs.alerts.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector: squad.to_sector,
                hub_id: report_hub,
                title: "REINFORCEMENTS ARRIVED".to_string(),
                detail,
            });
        } else if overflow_to_reserve > 0 {
            let noun = if overflow_to_reserve == 1 {
                "ship"
            } else {
                "ships"
            };
            msgs.alerts.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector: squad.to_sector,
                hub_id: report_hub,
                title: "TRANSIT OVERFLOW TO RESERVES".to_string(),
                detail: format!(
                    "{} unavailable or at {} ship cap — {overflow_to_reserve} {noun} docked into Empire Reserves",
                    def.name, MAX_SECTOR_FLEET_UNITS
                ),
            });
        }
    }
}
