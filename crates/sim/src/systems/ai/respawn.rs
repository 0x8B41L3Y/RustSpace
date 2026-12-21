//! Sector squad/alien respawn director honoring sector caps and liberation delays.

use bevy::prelude::*;
use domain::models::AlienType;
use domain::movement::clamp_to_world_bounds;
use domain::sector::{determine_sector_alien_type_with_caps, sector_definition};
use domain::spawn::{
    SectorSquadRequest, calculate_squad_member_offset, choose_sector_squad, is_advanced_alien,
    sector_uses_squads,
};
use domain::stronghold::sector_ambient_respawn_delay_mult;

use crate::components::{Alien, SquadMember};
use crate::resources::{
    ActiveSector, ConquestState, NextAlienId, NextSquadId, PendingAlienRespawns, SimRng,
    WorldConfig,
};
use crate::systems::{pick_valid_alien_spawn, spawn_alien_entity};
use crate::{from_bevy_vec2, to_bevy_vec2};

#[derive(bevy::ecs::system::SystemParam)]
pub struct AlienRespawnResources<'w> {
    time: Res<'w, Time<Fixed>>,
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    conquest_state: Res<'w, ConquestState>,
    respawns: ResMut<'w, PendingAlienRespawns>,
    rng: ResMut<'w, SimRng>,
    next_id: ResMut<'w, NextAlienId>,
    next_squad_id: ResMut<'w, NextSquadId>,
}

/// Ticks pending alien respawn timers and spawns replacements (coordinated squads in Amber Belt
/// and Crimson Rift; loose enemies in Frontier Bay) respecting sector caps.
pub fn alien_respawn_system(
    mut commands: Commands,
    res: AlienRespawnResources,
    aliens_q: Query<&Alien>,
) {
    let AlienRespawnResources {
        time,
        active_sector,
        config,
        conquest_state,
        mut respawns,
        mut rng,
        mut next_id,
        mut next_squad_id,
    } = res;
    if respawns.timers.is_empty() {
        return;
    }

    let delay_mult =
        sector_ambient_respawn_delay_mult(active_sector.current, &conquest_state.liberated_sectors);
    let dt = time.delta_secs() / delay_mult.max(0.01);
    let mut ready_count = 0usize;
    let mut oldest_ready = 0.0_f32;
    for timer in &mut respawns.timers {
        *timer -= dt;
        if *timer <= 0.0 {
            ready_count += 1;
            oldest_ready = oldest_ready.min(*timer);
        }
    }

    if ready_count == 0 {
        return;
    }

    let mut juggernauts = 0usize;
    let mut carriers = 0usize;
    let mut live_non_mite = 0usize;
    for alien in &aliens_q {
        if alien.alien_type != AlienType::Mite {
            live_non_mite += 1;
        }
        if is_advanced_alien(alien.alien_type) {
            juggernauts += 1;
        }
        if alien.alien_type == AlienType::HiveCarrier {
            carriers += 1;
        }
    }

    let sector_def = sector_definition(active_sector.current);
    let bounds = config.world_bounds();
    let effective_alien_cap = if conquest_state.is_liberated(active_sector.current) {
        (sector_def.alien_cap * 3) / 5
    } else {
        sector_def.alien_cap
    };

    if sector_uses_squads(active_sector.current) {
        // Wait for >= 3 ready respawns to form a tactical pack unless a slot has waited > 6s extra
        if ready_count < 3 && oldest_ready > -6.0 {
            return;
        }

        let mut remaining_slots = effective_alien_cap
            .saturating_sub(live_non_mite)
            .min(ready_count);
        if remaining_slots == 0 {
            respawns.timers.retain(|timer| *timer > 0.0);
            return;
        }

        let mut consumed = 0usize;
        while remaining_slots > 0 {
            let squad_members = choose_sector_squad(SectorSquadRequest {
                sector: active_sector.current,
                remaining_slots,
                juggernauts,
                max_juggernauts: sector_def.max_juggernauts,
                carriers,
                max_carriers: sector_def.max_carriers,
                roll: rng.next_f32(),
                extra_swarmer_roll: rng.next_f32(),
            });
            if squad_members.is_empty() {
                break;
            }
            let squad_id = next_squad_id.allocate();
            let anchor = pick_valid_alien_spawn(&config, &mut rng);
            let total = squad_members.len();

            for (idx, alien_type) in squad_members.into_iter().enumerate() {
                if is_advanced_alien(alien_type) {
                    juggernauts += 1;
                }
                if alien_type == AlienType::HiveCarrier {
                    carriers += 1;
                }
                let offset = to_bevy_vec2(calculate_squad_member_offset(idx, total, 95.0));
                let pos = to_bevy_vec2(clamp_to_world_bounds(
                    from_bevy_vec2(anchor + offset),
                    bounds,
                ));
                let entity =
                    spawn_alien_entity(&mut commands, alien_type, pos, &mut next_id, &mut rng);
                commands.entity(entity).insert(SquadMember { squad_id });
                remaining_slots -= 1;
                consumed += 1;
            }
        }

        let mut to_remove = consumed;
        respawns.timers.retain(|timer| {
            if *timer <= 0.0 && to_remove > 0 {
                to_remove -= 1;
                false
            } else {
                true
            }
        });
        return;
    }

    // FrontierBay / loose respawn (clamped to effective_alien_cap like squad sectors)
    let spawn_count = effective_alien_cap
        .saturating_sub(live_non_mite)
        .min(ready_count);
    respawns.timers.retain(|timer| *timer > 0.0);
    for _ in 0..spawn_count {
        let alien_type = determine_sector_alien_type_with_caps(
            active_sector.current,
            juggernauts,
            carriers,
            rng.next_f32(),
        );
        if is_advanced_alien(alien_type) {
            juggernauts += 1;
        }
        if alien_type == AlienType::HiveCarrier {
            carriers += 1;
        }
        let pos = pick_valid_alien_spawn(&config, &mut rng);
        spawn_alien_entity(&mut commands, alien_type, pos, &mut next_id, &mut rng);
    }
}
