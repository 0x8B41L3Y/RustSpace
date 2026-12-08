//! Combat damage application, alien destruction rewards, and player death/respawn handling.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::{
    calculate_reward_healing, calculate_shield_drain, distribute_damage, is_destroyed,
};
use domain::config::{
    BASE_SAFE_ZONE, CHAIN_LIGHTNING_DAMAGE_FALLOFF, CHAIN_LIGHTNING_MAX_JUMPS,
    CHAIN_LIGHTNING_RADIUS, KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN, SHIELD_DAMAGE_RATIO,
    THORNS_RETALIATION_RANGE, alien_stats, laser_ammo_stats,
};
use domain::fleet::{FleetAssignment, calculate_escort_slot_position};
use domain::loot::{LootKind, roll_enemy_cargo_drop};
use domain::math::distance;
use domain::models::{AlienType, Faction, LaserAmmoType};
use domain::movement::clamp_to_world_bounds;
use domain::repair::calculate_out_of_combat_regen;
use domain::sector::{SectorId, sector_definition};
use domain::status_effects::{
    ChainLightningCandidate, apply_ammo_status_effect, find_chain_lightning_targets,
};

use crate::components::{
    Alien, AlliedShieldTether, AmbientShip, AsteroidNode, BaseSafeZone, CarrierSpawner,
    CombatDamageTimer, Combatant, DashState, DefenseTurret, FleetOrder, FleetUnit, Health,
    HomingRocket, JumpGate, LaserProjectile, LastHitTime, LootPickup, MiningBot, MiningHub,
    MiteOwner, OutpostFactory, Player, Position2D, ProximityMine, Shield, SniperTelegraph,
    StatusEffects, WarpCore,
};
use crate::messages::{
    AlienDestroyedMessage, AlienHitMessage, ChainLightningMessage, PlayerDestroyedMessage,
    PlayerHitMessage, SectorChangedMessage, ShieldDrainMessage, ThornsArcMessage,
};
use crate::resources::{
    ActiveSector, DefensePhase, DefenseWaveState, FleetCommandState, NextAlienId,
    PendingAlienRespawns, PendingBonusBoxRespawns, PlayerProgression, SectorRegistry, SimRng,
    SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::industry::snapshot_active_sector_outposts;
use super::sectors::{CARGO_DROP_LIFETIME_SECS, populate_sector_entities};

/// Unified query over all combatant entities for multi-faction hit resolution.
pub type CombatantHitQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Combatant,
        &'static Position2D,
        &'static mut Health,
        &'static mut Shield,
        Option<&'static mut StatusEffects>,
        Option<&'static mut LastHitTime>,
        Option<&'static DashState>,
        Option<&'static Alien>,
        Option<&'static Player>,
        Option<&'static mut CombatDamageTimer>,
    ),
    (
        Without<LaserProjectile>,
        Without<HomingRocket>,
        Without<ProximityMine>,
    ),
>;

/// Grouped message writers emitted during unified combat hit resolution.
#[derive(SystemParam)]
pub struct CombatHitMessages<'w> {
    pub alien_hit: MessageWriter<'w, AlienHitMessage>,
    pub player_hit: MessageWriter<'w, PlayerHitMessage>,
    pub chain: MessageWriter<'w, ChainLightningMessage>,
    pub drain: MessageWriter<'w, ShieldDrainMessage>,
    pub thorns: MessageWriter<'w, ThornsArcMessage>,
}

/// Applies direct hit damage, elemental effects (`Cryo`, `Acid`, `Arc` Chain Lightning, `SAB`
/// shield drain), and Reactive Shield Thorns retaliation from any attacker faction against any
/// hostile [`Combatant`] target.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_combat_hit(
    attacker_faction: Faction,
    owner_entity: Option<Entity>,
    target_entity: Entity,
    damage: f32,
    ammo_type: LaserAmmoType,
    now_secs: f64,
    config: &WorldConfig,
    player_thorns_ratio: f32,
    spatial_index: &SpatialIndex,
    combatants_q: &mut CombatantHitQuery,
    msgs: &mut CombatHitMessages,
) {
    let (target_pos, target_faction, is_player, alien_id_opt, had_shield) = {
        let Ok((_, combatant, pos, health, shield, _, _, dash, alien, player, _)) =
            combatants_q.get(target_entity)
        else {
            return;
        };
        if !combatant.is_targetable
            || is_destroyed(health.current)
            || !attacker_faction.is_hostile_to(combatant.faction)
        {
            return;
        }
        if dash.is_some_and(DashState::is_dashing) {
            return;
        }
        if combatant.faction == Faction::Player && config.is_in_safe_zone(from_bevy_vec2(pos.0)) {
            return;
        }
        (
            pos.0,
            combatant.faction,
            player.is_some(),
            alien.map(|a| a.id),
            shield.current > 0.0,
        )
    };

    let ammo_stats = laser_ammo_stats(ammo_type);

    // Gather Arc (X4) Chain Lightning candidates via SpatialIndex before mutating target
    let mut chain_candidates: Vec<(Entity, u64, Vec2)> = Vec::new();
    if ammo_type == LaserAmmoType::Arc {
        let mut nearby = Vec::with_capacity(16);
        spatial_index.query_radius(target_pos, CHAIN_LIGHTNING_RADIUS, &mut nearby);
        for cand_entity in nearby {
            if cand_entity == target_entity {
                continue;
            }
            if let Ok((_, cand_c, cand_pos, cand_hp, ..)) = combatants_q.get(cand_entity)
                && cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && attacker_faction.is_hostile_to(cand_c.faction)
                && !(cand_c.faction == Faction::Player
                    && config.is_in_safe_zone(from_bevy_vec2(cand_pos.0)))
            {
                chain_candidates.push((cand_entity, cand_entity.to_bits(), cand_pos.0));
            }
        }
    }

    // Read owner shield state before mutating target when applying SAB (X5) shield drain
    let owner_shield_info = if ammo_stats.shield_drain {
        owner_entity.and_then(|owner| {
            if owner == target_entity {
                return None;
            }
            combatants_q
                .get(owner)
                .ok()
                .filter(|(_, _, _, hp, ..)| !is_destroyed(hp.current))
                .map(|(_, _, pos, _, sh, ..)| (owner, pos.0, sh.current, sh.max))
        })
    } else {
        None
    };

    let mut owner_new_shield: Option<(Entity, f32, Vec2, f32)> = None;

    let (shield_damage, hp_damage) = {
        let Ok((_, _, _, mut health, mut shield, mut status, mut last_hit, _, _, _, mut dmg_timer)) =
            combatants_q.get_mut(target_entity)
        else {
            return;
        };

        let result = if ammo_stats.shield_drain {
            let (owner_cur, owner_max) =
                owner_shield_info.map_or((0.0, 0.0), |(_, _, cur, max)| (cur, max));
            let drain = calculate_shield_drain(shield.current, owner_cur, owner_max, damage);
            shield.current = drain.remaining_target_shield;
            if let Some((owner, owner_pos, _, _)) = owner_shield_info {
                owner_new_shield = Some((
                    owner,
                    drain.new_player_shield,
                    owner_pos,
                    drain.drained_amount,
                ));
            }
            (drain.drained_amount, 0.0)
        } else {
            let dmg =
                distribute_damage(damage, shield.current, health.current, SHIELD_DAMAGE_RATIO);
            shield.current = dmg.remaining_shield;
            health.current = dmg.remaining_hp;
            (dmg.shield_damage, dmg.hp_damage)
        };

        if let Some(ref mut last) = last_hit {
            last.0 = now_secs;
        }
        if (result.0 > 0.0 || result.1 > 0.0)
            && let Some(ref mut timer) = dmg_timer
        {
            timer.secs_since_damage = 0.0;
        }
        if let Some(ref mut st) = status {
            apply_ammo_status_effect(&mut st.active, ammo_type);
        }

        result
    };

    // Credit drained shield back to live owner entity
    if let Some((owner, new_shield, owner_pos, drained_amount)) = owner_new_shield {
        if let Ok((_, _, _, _, mut owner_sh, ..)) = combatants_q.get_mut(owner) {
            owner_sh.current = new_shield;
        }
        if drained_amount > 0.0 {
            msgs.drain.write(ShieldDrainMessage {
                from: target_pos,
                to: owner_pos,
                amount: drained_amount,
            });
        }
    }

    if is_player {
        msgs.player_hit.write(PlayerHitMessage {
            position: target_pos,
            damage: if ammo_stats.shield_drain {
                shield_damage + hp_damage
            } else {
                damage
            },
            shield_damage,
            hp_damage,
        });
    }

    if let Some(alien_id) = alien_id_opt {
        msgs.alien_hit.write(AlienHitMessage {
            alien_entity: target_entity,
            alien_id,
            position: target_pos,
            damage: shield_damage + hp_damage,
            shield_damage,
            hp_damage,
            ammo_type,
        });
    }

    // Reactive Shield Thorns retaliation against nearest live hostile within 600px when player is hit
    if is_player && had_shield && player_thorns_ratio > 0.0 {
        let mut nearby = Vec::with_capacity(16);
        spatial_index.query_radius(target_pos, THORNS_RETALIATION_RANGE, &mut nearby);
        let nearest = nearby
            .into_iter()
            .filter_map(|cand_entity| {
                let (_, cand_c, cand_pos, cand_hp, ..) = combatants_q.get(cand_entity).ok()?;
                if !cand_c.is_targetable
                    || is_destroyed(cand_hp.current)
                    || !target_faction.is_hostile_to(cand_c.faction)
                {
                    return None;
                }
                let dist = distance(from_bevy_vec2(target_pos), from_bevy_vec2(cand_pos.0));
                if dist <= THORNS_RETALIATION_RANGE {
                    Some((cand_entity, cand_pos.0.distance_squared(target_pos)))
                } else {
                    None
                }
            })
            .min_by(|(_, da), (_, db)| da.total_cmp(db))
            .map(|(e, _)| e);

        if let Some(thorns_target) = nearest
            && let Ok((
                te,
                _,
                tpos,
                mut thp,
                mut tsh,
                _,
                mut tlast,
                _,
                talien,
                tplayer,
                mut tdmg_timer,
            )) = combatants_q.get_mut(thorns_target)
        {
            let thorns_dmg = damage * player_thorns_ratio;
            let tdmg = distribute_damage(thorns_dmg, tsh.current, thp.current, SHIELD_DAMAGE_RATIO);
            tsh.current = tdmg.remaining_shield;
            thp.current = tdmg.remaining_hp;
            if let Some(ref mut last) = tlast {
                last.0 = now_secs;
            }
            if (tdmg.shield_damage > 0.0 || tdmg.hp_damage > 0.0)
                && let Some(ref mut timer) = tdmg_timer
            {
                timer.secs_since_damage = 0.0;
            }

            msgs.thorns.write(ThornsArcMessage {
                from: target_pos,
                to: tpos.0,
            });
            if let Some(alien) = talien {
                msgs.alien_hit.write(AlienHitMessage {
                    alien_entity: te,
                    alien_id: alien.id,
                    position: tpos.0,
                    damage: tdmg.shield_damage + tdmg.hp_damage,
                    shield_damage: tdmg.shield_damage,
                    hp_damage: tdmg.hp_damage,
                    ammo_type: LaserAmmoType::Arc,
                });
            }
            if tplayer.is_some() {
                msgs.player_hit.write(PlayerHitMessage {
                    position: tpos.0,
                    damage: thorns_dmg,
                    shield_damage: tdmg.shield_damage,
                    hp_damage: tdmg.hp_damage,
                });
            }
        }
    }

    // Arc (X4) Chain Lightning jumps to up to 2 nearby hostiles within 300px for 50% damage
    if ammo_type == LaserAmmoType::Arc && !chain_candidates.is_empty() {
        let domain_candidates: Vec<ChainLightningCandidate> = chain_candidates
            .iter()
            .map(|&(_, id, p)| ChainLightningCandidate {
                id,
                position: from_bevy_vec2(p),
            })
            .collect();

        let jumped_ids = find_chain_lightning_targets(
            target_entity.to_bits(),
            from_bevy_vec2(target_pos),
            &domain_candidates,
            CHAIN_LIGHTNING_MAX_JUMPS,
            CHAIN_LIGHTNING_RADIUS,
        );

        let chain_damage = damage * CHAIN_LIGHTNING_DAMAGE_FALLOFF;
        let mut prev_pos = target_pos;

        for jump_id in jumped_ids {
            if let Some(&(jump_entity, _, jump_pos)) =
                chain_candidates.iter().find(|&&(_, id, _)| id == jump_id)
                && let Ok((
                    je,
                    _,
                    jp,
                    mut jhp,
                    mut jsh,
                    _,
                    mut jlast,
                    _,
                    jalien,
                    jplayer,
                    mut jdmg_timer,
                )) = combatants_q.get_mut(jump_entity)
                && !is_destroyed(jhp.current)
            {
                let dmg =
                    distribute_damage(chain_damage, jsh.current, jhp.current, SHIELD_DAMAGE_RATIO);
                jsh.current = dmg.remaining_shield;
                jhp.current = dmg.remaining_hp;
                if let Some(ref mut last) = jlast {
                    last.0 = now_secs;
                }
                if (dmg.shield_damage > 0.0 || dmg.hp_damage > 0.0)
                    && let Some(ref mut timer) = jdmg_timer
                {
                    timer.secs_since_damage = 0.0;
                }

                msgs.chain.write(ChainLightningMessage {
                    from: prev_pos,
                    to: jump_pos,
                });
                if let Some(alien) = jalien {
                    msgs.alien_hit.write(AlienHitMessage {
                        alien_entity: je,
                        alien_id: alien.id,
                        position: jp.0,
                        damage: dmg.shield_damage + dmg.hp_damage,
                        shield_damage: dmg.shield_damage,
                        hp_damage: dmg.hp_damage,
                        ammo_type,
                    });
                }
                if jplayer.is_some() {
                    msgs.player_hit.write(PlayerHitMessage {
                        position: jp.0,
                        damage: chain_damage,
                        shield_damage: dmg.shield_damage,
                        hp_damage: dmg.hp_damage,
                    });
                }
                prev_pos = jump_pos;
            }
        }
    }
}

/// Processes destroyed aliens: awards XP/Credits/Scrap, applies kill-heal, spawns physical
/// Enemy Cargo Drops, schedules respawn, and despawns the alien.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn alien_destruction_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut progression: ResMut<PlayerProgression>,
    mut respawns: ResMut<PendingAlienRespawns>,
    mut destroyed_messages: MessageWriter<AlienDestroyedMessage>,
    alien_q: Query<(Entity, &Alien, &Position2D, &Health, Option<&MiteOwner>), Without<Player>>,
    mut carrier_q: Query<&mut CarrierSpawner, With<Alien>>,
    mut player_q: Query<(&mut Health, &mut Shield), With<Player>>,
) {
    let sector_def = sector_definition(active_sector.current);

    for (entity, alien, pos, health, mite_owner) in &alien_q {
        if !is_destroyed(health.current) {
            continue;
        }

        let stats = alien_stats(alien.alien_type);
        let scaled_credits =
            (stats.credits_reward as f32 * sector_def.credit_multiplier).round() as u32;
        let scaled_scrap = (stats.scrap_reward as f32 * sector_def.scrap_multiplier).round() as u32;

        progression.aliens_defeated += 1;
        progression.xp = progression.xp.saturating_add(stats.experience_reward);
        progression.credits = progression.credits.saturating_add(scaled_credits);
        progression.scrap = progression.scrap.saturating_add(scaled_scrap);

        if let Ok((mut player_hp, mut player_shield)) = player_q.single_mut()
            && !is_destroyed(player_hp.current)
        {
            let healed = calculate_reward_healing(
                player_hp.current,
                player_shield.current,
                player_hp.max,
                player_shield.max,
                KILL_REWARD_HP_GAIN,
                KILL_REWARD_SHIELD_GAIN,
            );
            player_hp.current = healed.new_hp;
            player_shield.current = healed.new_shield;
        }

        if alien.alien_type != AlienType::Mite {
            let cargo_reward =
                roll_enemy_cargo_drop(alien.alien_type, active_sector.current, rng.next_f32());
            commands.spawn((
                LootPickup {
                    kind: LootKind::CargoDrop,
                    reward: cargo_reward,
                    lifetime_secs: CARGO_DROP_LIFETIME_SECS,
                    is_being_pulled: false,
                },
                Position2D(pos.0),
                Transform::from_xyz(pos.0.x, pos.0.y, 4.0),
            ));
        }

        destroyed_messages.write(AlienDestroyedMessage {
            alien_entity: entity,
            alien_id: alien.id,
            alien_type: alien.alien_type,
            position: pos.0,
        });

        if let Some(owner) = mite_owner {
            if let Ok(mut spawner) = carrier_q.get_mut(owner.0) {
                spawner.active_mites = spawner.active_mites.saturating_sub(1);
            }
        } else if alien.alien_type != AlienType::Mite
            && active_sector.current != SectorId::DefenseGate
        {
            respawns.timers.push(config.alien_respawn_delay_secs);
        }

        commands.entity(entity).despawn();
    }
}

#[derive(SystemParam)]
pub struct PlayerRespawnResources<'w> {
    active_sector: ResMut<'w, ActiveSector>,
    config: ResMut<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    alien_respawns: ResMut<'w, PendingAlienRespawns>,
    box_respawns: ResMut<'w, PendingBonusBoxRespawns>,
    defense_state: ResMut<'w, DefenseWaveState>,
    sector_registry: ResMut<'w, SectorRegistry>,
    fleet_state: ResMut<'w, FleetCommandState>,
}

/// Handles player destruction: emits `PlayerDestroyedMessage`, respawns at Frontier Bay's
/// Base Safe Zone with full HP/Shield (snapshotting outposts & repopulating Frontier Bay and
/// emitting `SectorChangedMessage` if destroyed in a deep sector), resets `DashState` &
/// `LastHitTime`, and clears `SniperTelegraph` locks.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn player_death_and_respawn_system(
    mut commands: Commands,
    mut res: PlayerRespawnResources,
    mut destroyed_messages: MessageWriter<PlayerDestroyedMessage>,
    mut sector_messages: MessageWriter<SectorChangedMessage>,
    mut player_q: Query<
        (
            &mut Position2D,
            &mut Health,
            &mut Shield,
            &mut DashState,
            &mut LastHitTime,
        ),
        With<Player>,
    >,
    sniper_telegraphs: Query<Entity, (With<Alien>, With<SniperTelegraph>)>,
    mut fleet_q: Query<
        (
            Entity,
            &mut FleetUnit,
            &mut Position2D,
            &mut Transform,
            &mut Shield,
            &Health,
        ),
        Without<Player>,
    >,
    hubs_q: Query<
        (&MiningHub, &Position2D, &Health, &Shield),
        (Without<Player>, Without<FleetUnit>),
    >,
    turrets_q: Query<
        (&DefenseTurret, &Position2D, &Health, &Shield),
        (
            Without<Player>,
            Without<FleetUnit>,
            Without<MiningHub>,
            Without<OutpostFactory>,
        ),
    >,
    factories_q: Query<
        (&OutpostFactory, &Position2D, &Health, &Shield),
        (
            Without<Player>,
            Without<FleetUnit>,
            Without<MiningHub>,
            Without<DefenseTurret>,
        ),
    >,
    old_sector_entities: Query<
        Entity,
        Or<(
            With<Alien>,
            With<WarpCore>,
            With<DefenseTurret>,
            With<MiningHub>,
            With<OutpostFactory>,
            With<MiningBot>,
            With<AsteroidNode>,
            With<LaserProjectile>,
            With<HomingRocket>,
            With<JumpGate>,
            With<LootPickup>,
            With<BaseSafeZone>,
            With<ProximityMine>,
            With<AmbientShip>,
        )>,
    >,
) {
    let Ok((mut player_pos, mut player_hp, mut player_shield, mut dash, mut last_hit)) =
        player_q.single_mut()
    else {
        return;
    };

    if !is_destroyed(player_hp.current) {
        return;
    }

    destroyed_messages.write(PlayerDestroyedMessage {
        position: player_pos.0,
    });

    if res.active_sector.current != SectorId::FrontierBay {
        let from = res.active_sector.current;
        snapshot_active_sector_outposts(
            from,
            &mut res.sector_registry,
            hubs_q.iter(),
            turrets_q.iter(),
            factories_q.iter(),
            fleet_q.iter().map(|(_, u, _, _, sh, hp)| (u, hp, sh)),
        );
        for entity in &old_sector_entities {
            commands.entity(entity).despawn();
        }
        for (entity, unit, _, _, _, _) in &fleet_q {
            if matches!(unit.assignment, FleetAssignment::Garrison { .. }) {
                commands.entity(entity).despawn();
            }
        }
        res.alien_respawns.timers.clear();
        res.box_respawns.timers.clear();
        res.defense_state.active = false;
        res.defense_state.phase = DefensePhase::Inactive;
        res.defense_state.enemies_remaining_to_spawn.clear();

        res.active_sector.current = SectorId::FrontierBay;
        populate_sector_entities(
            &mut commands,
            SectorId::FrontierBay,
            &mut res.config,
            &mut res.rng,
            &mut res.next_alien_id,
            &res.sector_registry,
            &mut res.fleet_state,
        );

        let respawn_pos = to_bevy_vec2(BASE_SAFE_ZONE.center());
        player_pos.0 = respawn_pos;
        sector_messages.write(SectorChangedMessage {
            from,
            to: SectorId::FrontierBay,
            arrival_pos: respawn_pos,
        });
    } else {
        player_pos.0 = to_bevy_vec2(res.config.safe_zone_rect().center());
        for alien_entity in &sniper_telegraphs {
            commands.entity(alien_entity).remove::<SniperTelegraph>();
        }
    }

    player_hp.current = player_hp.max;
    player_shield.current = player_shield.max;
    *dash = DashState::default();
    last_hit.0 = -100.0;

    // Warp surviving FlagshipWing units back to Frontier Bay Base Safe Zone and restore shields
    let respawn_center = player_pos.0;
    let bounds = res.config.world_bounds();
    let total_wing = fleet_q
        .iter()
        .filter(|(_, u, _, _, _, hp)| {
            !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
        })
        .count();
    let mut slot = 0usize;
    for (entity, mut unit, mut fpos, mut ftf, mut fshield, fhp) in &mut fleet_q {
        if is_destroyed(fhp.current) || unit.assignment != FleetAssignment::FlagshipWing {
            continue;
        }
        unit.slot_index = slot;
        unit.order = FleetOrder::EscortFlagship;
        let raw_slot =
            calculate_escort_slot_position(from_bevy_vec2(respawn_center), 0.0, slot, total_wing);
        let clamped = to_bevy_vec2(clamp_to_world_bounds(raw_slot, bounds));
        fpos.0 = clamped;
        ftf.translation.x = clamped.x;
        ftf.translation.y = clamped.y;
        fshield.current = fshield.max;
        commands.entity(entity).remove::<AlliedShieldTether>();
        slot += 1;
    }
}

/// Regenerates shields out-of-combat (`6.0s` delay) for all `Alien`, `FleetUnit`,
/// `MiningHub`, `OutpostFactory`, `DefenseTurret`, and `WarpCore` entities, plus
/// out-of-combat (`8.0s` delay) hull repair for allied `FleetUnit`s in `SimSet::Repair`.
#[allow(clippy::type_complexity)]
pub fn entity_shield_and_fleet_repair_system(
    time: Res<Time<Fixed>>,
    mut entities_q: Query<
        (
            &mut CombatDamageTimer,
            &mut Health,
            &mut Shield,
            Option<&Alien>,
            Option<&FleetUnit>,
            Option<&MiningHub>,
            Option<&OutpostFactory>,
            Option<&DefenseTurret>,
            Option<&WarpCore>,
        ),
        Without<Player>,
    >,
) {
    const SHIELD_REGEN_DELAY_SECS: f32 = 6.0;
    const SHIP_SHIELD_REGEN_RATE_PER_SEC: f32 = 0.08;
    const STRUCTURE_SHIELD_REGEN_RATE_PER_SEC: f32 = 0.06;
    const FLEET_HULL_REPAIR_DELAY_SECS: f32 = 8.0;
    const FLEET_HULL_REPAIR_RATE_PER_SEC: f32 = 0.05;

    let dt = time.delta_secs();
    for (mut timer, mut health, mut shield, alien, fleet_unit, hub, factory, turret, warp_core) in
        &mut entities_q
    {
        if is_destroyed(health.current) {
            continue;
        }
        timer.secs_since_damage += dt;

        let shield_rate = if alien.is_some() || fleet_unit.is_some() {
            SHIP_SHIELD_REGEN_RATE_PER_SEC
        } else if hub.is_some() || factory.is_some() || turret.is_some() || warp_core.is_some() {
            STRUCTURE_SHIELD_REGEN_RATE_PER_SEC
        } else {
            0.0
        };

        if shield_rate > 0.0 {
            shield.current = calculate_out_of_combat_regen(
                shield.current,
                shield.max,
                timer.secs_since_damage,
                SHIELD_REGEN_DELAY_SECS,
                shield_rate,
                dt,
            );
        }

        if fleet_unit.is_some() {
            health.current = calculate_out_of_combat_regen(
                health.current,
                health.max,
                timer.secs_since_damage,
                FLEET_HULL_REPAIR_DELAY_SECS,
                FLEET_HULL_REPAIR_RATE_PER_SEC,
                dt,
            );
        }
    }
}
