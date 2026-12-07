//! Headless Save / Load snapshot extraction, state restoration, and full progress reset.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::config::{PLAYER_SPAWN_POSITION, reactor_core_catalog};
use domain::equipment::trim_loadout_for_hull;
use domain::movement::clamp_to_world_bounds;
use domain::progression::ShipHullId;
use domain::save::SaveData;
use domain::sector::{SectorId, sector_definition};

use crate::components::{
    AbilityCooldowns, Alien, AmbientShip, BaseSafeZone, Combatant, DashState, FireCooldown, Health,
    HomingRocket, JumpGate, LaserProjectile, LastHitTime, LootPickup, Player, Position2D,
    ProximityMine, Shield,
};
use crate::messages::{
    LoadSaveDataMessage, ResetProgressMessage, SectorChangedMessage, ShipHullChangedMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, NextAlienId, PendingAlienRespawns, PendingBonusBoxRespawns,
    PlayerInput, PlayerLoadout, PlayerProgression, SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::sectors::populate_sector_entities;

/// Captures a complete, serializable [`SaveData`] snapshot from live simulation resources and player state.
#[must_use]
pub fn extract_save_data(
    active_sector: &ActiveSector,
    player_pos: Vec2,
    player_hp: &Health,
    player_shield: &Shield,
    progression: &PlayerProgression,
    loadout: &PlayerLoadout,
    ammo: &AmmoStock,
) -> SaveData {
    SaveData {
        sector: active_sector.current,
        player_pos: from_bevy_vec2(player_pos),
        player_hp: player_hp.current.max(0.0),
        player_shield: player_shield.current.max(0.0),
        xp: progression.xp,
        credits: progression.credits,
        scrap: progression.scrap,
        aliens_defeated: progression.aliens_defeated,
        active_hull: loadout.active_hull,
        owned_hulls: loadout.owned_hulls.clone(),
        inventory: loadout.inventory.clone(),
        equipped_lasers: loadout.equipped_lasers.clone(),
        equipped_generators: loadout.equipped_generators.clone(),
        purchased_reactors: loadout.purchased_reactors.clone(),
        system_upgrades: loadout.system_upgrades,
        ammo_plasma: ammo.plasma,
        ammo_cryo: ammo.cryo,
        ammo_acid: ammo.acid,
        ammo_arc: ammo.arc,
        ammo_sab: ammo.sab,
        ammo_rockets: ammo.rockets,
    }
}

/// Convenience helper for headless tests to snapshot [`SaveData`] directly from a [`World`].
#[must_use]
pub fn extract_save_data_from_world(world: &mut World) -> Option<SaveData> {
    let (player_pos, player_hp, player_shield) = {
        let mut q = world.query_filtered::<(&Position2D, &Health, &Shield), With<Player>>();
        let (pos, hp, sh) = q.iter(world).next()?;
        (pos.0, *hp, *sh)
    };
    let active_sector = world.resource::<ActiveSector>();
    let progression = world.resource::<PlayerProgression>();
    let loadout = world.resource::<PlayerLoadout>();
    let ammo = world.resource::<AmmoStock>();
    Some(extract_save_data(
        active_sector,
        player_pos,
        &player_hp,
        &player_shield,
        progression,
        loadout,
        ammo,
    ))
}

#[derive(SystemParam)]
pub struct SaveLoadMessages<'w, 's> {
    load_msgs: MessageReader<'w, 's, LoadSaveDataMessage>,
    reset_msgs: MessageReader<'w, 's, ResetProgressMessage>,
    sector_changed: MessageWriter<'w, SectorChangedMessage>,
    hull_changed: MessageWriter<'w, ShipHullChangedMessage>,
}

#[derive(SystemParam)]
pub struct SectorWorldResources<'w> {
    active_sector: ResMut<'w, ActiveSector>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
}

type PlayerRestoreQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Position2D,
        &'static mut Transform,
        &'static mut Health,
        &'static mut Shield,
        &'static mut Combatant,
        &'static mut DashState,
        &'static mut LastHitTime,
        &'static mut FireCooldown,
        &'static mut AbilityCooldowns,
    ),
    With<Player>,
>;

type SectorEntityFilter = Or<(
    With<Alien>,
    With<LaserProjectile>,
    With<HomingRocket>,
    With<JumpGate>,
    With<LootPickup>,
    With<BaseSafeZone>,
    With<ProximityMine>,
    With<AmbientShip>,
)>;

/// Handles [`LoadSaveDataMessage`] and [`ResetProgressMessage`] in `Update` (even while paused).
#[allow(clippy::too_many_arguments)]
pub fn save_load_system(
    mut commands: Commands,
    mut player_input: ResMut<PlayerInput>,
    mut progression: ResMut<PlayerProgression>,
    mut loadout: ResMut<PlayerLoadout>,
    mut ammo: ResMut<AmmoStock>,
    mut sector_res: SectorWorldResources,
    mut msgs: SaveLoadMessages,
    mut player_q: PlayerRestoreQuery,
    old_entities_q: Query<Entity, SectorEntityFilter>,
) {
    let pending_load = msgs.load_msgs.read().last().cloned();
    let mut pending_reset = false;
    for _ in msgs.reset_msgs.read() {
        pending_reset = true;
    }

    // If both arrive in the same frame, reset takes precedence only if no load was sent,
    // or handle reset first then load. Normally only one is emitted per frame.
    if pending_reset && pending_load.is_none() {
        *progression = PlayerProgression::default();
        *loadout = PlayerLoadout::default();
        *ammo = AmmoStock::default();
        player_input.weapon_archetype_override = None;

        for entity in &old_entities_q {
            commands.entity(entity).despawn();
        }
        sector_res.alien_respawns.timers.clear();
        sector_res.box_respawns.timers.clear();

        let prev_sector = sector_res.active_sector.current;
        sector_res.active_sector.current = SectorId::FrontierBay;

        populate_sector_entities(
            &mut commands,
            SectorId::FrontierBay,
            &mut sector_res.config,
            &mut sector_res.rng,
            &mut sector_res.next_alien_id,
        );

        let spawn_pos = to_bevy_vec2(PLAYER_SPAWN_POSITION);
        let max_hp = loadout.effective_max_hp();
        let max_shield = loadout.effective_base_shield() + loadout.stats.total_shield_bonus;

        if let Ok((
            mut pos,
            mut transform,
            mut hp,
            mut shield,
            mut combatant,
            mut dash,
            mut last_hit,
            mut fire_cd,
            mut ability_cd,
        )) = player_q.single_mut()
        {
            pos.0 = spawn_pos;
            transform.translation.x = spawn_pos.x;
            transform.translation.y = spawn_pos.y;
            hp.max = max_hp;
            hp.current = max_hp;
            shield.max = max_shield;
            shield.current = max_shield;
            combatant.hit_radius = loadout.hit_radius();
            *dash = DashState::default();
            last_hit.0 = -100.0;
            fire_cd.0 = 0.0;
            *ability_cd = AbilityCooldowns::default();
        }

        msgs.sector_changed.write(SectorChangedMessage {
            from: prev_sector,
            to: SectorId::FrontierBay,
            arrival_pos: spawn_pos,
        });
        msgs.hull_changed.write(ShipHullChangedMessage {
            hull: ShipHullId::DartMk1,
        });
        return;
    }

    let Some(load_msg) = pending_load else {
        return;
    };
    let data = load_msg.data;

    // 1. Restore progression
    progression.xp = data.xp;
    progression.credits = data.credits;
    progression.scrap = data.scrap;
    progression.aliens_defeated = data.aliens_defeated;

    // 2. Restore loadout, recalculate reactor bonus MW, trim defensively, recalculate stats
    let reactors = reactor_core_catalog();
    let reactor_bonus_mw: f32 = data
        .purchased_reactors
        .iter()
        .filter_map(|id| reactors.iter().find(|r| r.id == *id))
        .map(|r| r.bonus_mw)
        .sum();

    loadout.active_hull = data.active_hull;
    loadout.owned_hulls = data.owned_hulls;
    loadout.system_upgrades = data.system_upgrades;
    loadout.inventory = data.inventory;
    loadout.equipped_lasers = data.equipped_lasers;
    loadout.equipped_generators = data.equipped_generators;
    loadout.purchased_reactors = data.purchased_reactors;
    loadout.reactor_bonus_mw = reactor_bonus_mw;

    let max_lasers = loadout.max_laser_slots();
    let max_gens = loadout.max_generator_slots();
    let max_mw = loadout.max_power_capacity();
    let l = &mut *loadout;
    trim_loadout_for_hull(
        &l.inventory,
        &mut l.equipped_lasers,
        &mut l.equipped_generators,
        max_lasers,
        max_gens,
        max_mw,
    );
    loadout.recalculate_stats();
    player_input.weapon_archetype_override = None;

    // 3. Restore ammo capacities and clamped reserves
    ammo.sync_capacities(&loadout.system_upgrades);
    ammo.plasma = data.ammo_plasma.min(ammo.plasma_capacity);
    ammo.cryo = data.ammo_cryo.min(ammo.cryo_capacity);
    ammo.acid = data.ammo_acid.min(ammo.acid_capacity);
    ammo.arc = data.ammo_arc.min(ammo.arc_capacity);
    ammo.sab = data.ammo_sab.min(ammo.sab_capacity);
    ammo.rockets = data.ammo_rockets.min(ammo.rockets_capacity);

    // 4. Transition and cleanly repopulate target sector
    for entity in &old_entities_q {
        commands.entity(entity).despawn();
    }
    sector_res.alien_respawns.timers.clear();
    sector_res.box_respawns.timers.clear();

    let prev_sector = sector_res.active_sector.current;
    sector_res.active_sector.current = data.sector;

    populate_sector_entities(
        &mut commands,
        data.sector,
        &mut sector_res.config,
        &mut sector_res.rng,
        &mut sector_res.next_alien_id,
    );

    // 5. Place player at clamped position with clamped HP/Shield
    let sector_def = sector_definition(data.sector);
    let clamped_pos = clamp_to_world_bounds(data.player_pos, sector_def.world_bounds);
    let arrival_pos = to_bevy_vec2(clamped_pos);
    let new_max_hp = loadout.effective_max_hp();
    let new_max_shield = loadout.effective_base_shield() + loadout.stats.total_shield_bonus;

    if let Ok((
        mut pos,
        mut transform,
        mut hp,
        mut shield,
        mut combatant,
        mut dash,
        mut last_hit,
        mut fire_cd,
        mut ability_cd,
    )) = player_q.single_mut()
    {
        pos.0 = arrival_pos;
        transform.translation.x = arrival_pos.x;
        transform.translation.y = arrival_pos.y;
        hp.max = new_max_hp;
        hp.current = data.player_hp.clamp(0.0, new_max_hp);
        shield.max = new_max_shield;
        shield.current = data.player_shield.clamp(0.0, new_max_shield);
        combatant.hit_radius = loadout.hit_radius();
        *dash = DashState::default();
        last_hit.0 = -100.0;
        fire_cd.0 = 0.0;
        *ability_cd = AbilityCooldowns::default();
    }

    msgs.sector_changed.write(SectorChangedMessage {
        from: prev_sector,
        to: data.sector,
        arrival_pos,
    });
    msgs.hull_changed.write(ShipHullChangedMessage {
        hull: data.active_hull,
    });
}
