//! Live-to-off-screen and off-screen-to-live outpost raid transitions and save snapshots.

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::empire::calculate_raider_squad_power;
use domain::industry::{
    MAX_OFFSCREEN_RAID_POWER, MAX_OFFSCREEN_RAIDERS, SavedOffscreenRaid, StructureKind,
    calculate_raid_plan,
};
use domain::models::AlienType;
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, sector_definition};

use crate::components::{Alien, Health, MiningHub, Position2D, RaiderTarget};
use crate::resources::{
    ActiveOffscreenRaid, ConquestState, NextAlienId, SectorRaidState, SectorRegistry, SimRng,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::spawn_alien_entity;

fn build_demoted_offscreen_raid<'a>(
    sector: SectorId,
    conquest_state: &ConquestState,
    live_hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health)>,
    live_raiders: impl IntoIterator<Item = (&'a Alien, &'a RaiderTarget, &'a Health)>,
) -> Option<SavedOffscreenRaid> {
    if !conquest_state.can_experience_raids(sector) {
        return None;
    }

    let mut raider_types: Vec<AlienType> = Vec::new();
    let mut first_target_pos: Option<Vec2> = None;
    for (alien, target, hp) in live_raiders {
        if !is_destroyed(hp.current) {
            if first_target_pos.is_none() {
                first_target_pos = Some(target.0);
            }
            raider_types.push(alien.alien_type);
        }
    }

    let target_pos = first_target_pos?;
    let hub_id = live_hubs
        .into_iter()
        .filter(|(h, _, hp)| h.structure_id > 0 && !is_destroyed(hp.current))
        .min_by(|(_, a, _), (_, b, _)| {
            a.0.distance_squared(target_pos)
                .total_cmp(&b.0.distance_squared(target_pos))
        })
        .map(|(h, _, _)| h.structure_id)?;

    let power = calculate_raider_squad_power(&raider_types).clamp(10.0, MAX_OFFSCREEN_RAID_POWER);
    Some(SavedOffscreenRaid {
        sector,
        target_hub_id: hub_id,
        raider_power: power,
        initial_raider_power: power,
        remaining_raiders: raider_types.len().clamp(1, MAX_OFFSCREEN_RAIDERS),
        low_hp_alerted: false,
    })
}

/// Demotes surviving live outpost raiders in `sector` into [`SectorRaidState::offscreen_raids`]
/// before sector-scoped entities are despawned (e.g., warp or player death), then clears
/// `active_raid_sector`.
pub(crate) fn demote_live_raid_to_offscreen<'a>(
    sector: SectorId,
    raid_state: &mut SectorRaidState,
    conquest_state: &ConquestState,
    live_hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health)>,
    live_raiders: impl IntoIterator<Item = (&'a Alien, &'a RaiderTarget, &'a Health)>,
) {
    if raid_state.active_raid_sector != Some(sector) {
        return;
    }
    if !raid_state
        .offscreen_raids
        .iter()
        .any(|r| r.sector == sector)
        && let Some(saved) =
            build_demoted_offscreen_raid(sector, conquest_state, live_hubs, live_raiders)
    {
        raid_state.offscreen_raids.push(ActiveOffscreenRaid {
            sector: saved.sector,
            target_hub_id: saved.target_hub_id,
            raider_power: saved.raider_power,
            initial_raider_power: saved.initial_raider_power,
            remaining_raiders: saved.remaining_raiders,
            alert_cooldown: 10.0,
            low_hp_alerted: saved.low_hp_alerted,
        });
    }
    raid_state.active_raid_sector = None;
}

/// Collects all persisted off-screen raids for saving, demoting any surviving live outpost raiders
/// in `active_sector` into a [`SavedOffscreenRaid`] targeting the threatened [`MiningHub`] so
/// active on-screen raids are preserved across save & reload.
#[must_use]
pub fn collect_offscreen_raids_for_save<'a>(
    active_sector: SectorId,
    raid_state: &SectorRaidState,
    conquest_state: &ConquestState,
    live_hubs: impl IntoIterator<Item = (&'a MiningHub, &'a Position2D, &'a Health)>,
    live_raiders: impl IntoIterator<Item = (&'a Alien, &'a RaiderTarget, &'a Health)>,
) -> Vec<SavedOffscreenRaid> {
    let mut raids = raid_state.to_saved_offscreen_raids();
    if raids.iter().any(|r| r.sector == active_sector) {
        return raids;
    }
    if let Some(demoted) =
        build_demoted_offscreen_raid(active_sector, conquest_state, live_hubs, live_raiders)
    {
        raids.push(demoted);
        raids.sort_by_key(|r| r.sector.number());
    }
    raids
}

/// Seamless Live Join helper: if `destination` had an active off-screen raid when the player
/// warps in, promotes the remaining raiders into live [`Alien`] + [`RaiderTarget`] entities.
pub(crate) fn promote_offscreen_raid_to_live(
    commands: &mut Commands,
    destination: SectorId,
    arrival_pos: Vec2,
    raid_state: &mut SectorRaidState,
    registry: &SectorRegistry,
    next_alien_id: &mut NextAlienId,
    rng: &mut SimRng,
) {
    let Some(raid_idx) = raid_state
        .offscreen_raids
        .iter()
        .position(|r| r.sector == destination)
    else {
        return;
    };

    let raid = raid_state.offscreen_raids.remove(raid_idx);
    let target_pos = registry
        .sectors
        .get(&destination)
        .and_then(|d| {
            d.structures
                .iter()
                .find(|s| {
                    s.kind == StructureKind::MiningHub && s.structure_id == raid.target_hub_id
                })
                .map(|s| to_bevy_vec2(s.position))
        })
        .unwrap_or(arrival_pos);

    let raid_level = raid_state
        .sectors
        .get(&destination)
        .map_or(1, |e| e.raid_count.max(1));
    let plan = calculate_raid_plan(destination, 3, raid_level);
    let spawn_count = raid.remaining_raiders.clamp(1, MAX_OFFSCREEN_RAIDERS);
    let enemies = (0..spawn_count).map(|idx| {
        if plan.enemies.is_empty() {
            AlienType::Skirmisher
        } else {
            plan.enemies[idx % plan.enemies.len()]
        }
    });
    let bounds = sector_definition(destination).world_bounds;
    spawn_raiders_at_nearest_edge(commands, enemies, target_pos, bounds, next_alien_id, rng);
    raid_state.active_raid_sector = Some(destination);
}

pub(super) fn spawn_raiders_at_nearest_edge(
    commands: &mut Commands,
    alien_types: impl IntoIterator<Item = AlienType>,
    target_pos: Vec2,
    bounds: domain::models::WorldBounds,
    next_alien_id: &mut NextAlienId,
    rng: &mut SimRng,
) {
    let edge_candidates = [
        Vec2::new(bounds.min_x + 140.0, target_pos.y),
        Vec2::new(bounds.max_x - 140.0, target_pos.y),
        Vec2::new(target_pos.x, bounds.min_y + 140.0),
        Vec2::new(target_pos.x, bounds.max_y - 140.0),
    ];
    let spawn_anchor = edge_candidates
        .into_iter()
        .min_by(|a, b| {
            a.distance_squared(target_pos)
                .total_cmp(&b.distance_squared(target_pos))
        })
        .unwrap_or(Vec2::new(140.0, target_pos.y));

    for alien_type in alien_types {
        let jitter = Vec2::new(
            (rng.next_f32() - 0.5) * 220.0,
            (rng.next_f32() - 0.5) * 220.0,
        );
        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(
            from_bevy_vec2(spawn_anchor + jitter),
            bounds,
        ));
        let entity = spawn_alien_entity(commands, alien_type, spawn_pos, next_alien_id, rng);
        commands.entity(entity).insert(RaiderTarget(target_pos));
    }
}
