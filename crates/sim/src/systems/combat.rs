//! Combat damage application, alien destruction rewards, and player death/respawn handling.

use bevy::prelude::*;
use domain::combat::{
    calculate_reward_healing, calculate_shield_drain, distribute_damage, is_destroyed,
};
use domain::config::{
    BASE_SAFE_ZONE, CHAIN_LIGHTNING_DAMAGE_FALLOFF, CHAIN_LIGHTNING_MAX_JUMPS,
    CHAIN_LIGHTNING_RADIUS, KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN, SHIELD_DAMAGE_RATIO,
    alien_stats, laser_ammo_stats,
};
use domain::loot::{LootKind, roll_enemy_cargo_drop};
use domain::models::{AlienType, LaserAmmoType};
use domain::sector::{SectorId, sector_definition};
use domain::status_effects::{
    ChainLightningCandidate, apply_ammo_status_effect, find_chain_lightning_targets,
};

use crate::components::{
    Alien, AmbientShip, BaseSafeZone, CarrierSpawner, DashState, Health, HomingRocket, JumpGate,
    LaserProjectile, LastHitTime, LootPickup, MiteOwner, Player, Position2D, ProximityMine, Shield,
    SniperTelegraph, StatusEffects,
};
use crate::messages::{
    AlienDestroyedMessage, AlienHitMessage, ChainLightningMessage, PlayerDestroyedMessage,
    SectorChangedMessage, ShieldDrainMessage,
};
use crate::resources::{
    ActiveSector, NextAlienId, PendingAlienRespawns, PendingBonusBoxRespawns, PlayerProgression,
    SimRng, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::sectors::{CARGO_DROP_LIFETIME_SECS, populate_sector_entities};

/// Applies direct hit damage + elemental effects (Cryo, Acid, Arc Chain Lightning, SAB drain) to an alien.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn apply_player_hit_to_alien(
    target_entity: Entity,
    damage: f32,
    ammo_type: LaserAmmoType,
    player_pos: Vec2,
    player_shield: &mut Shield,
    alien_q: &mut Query<
        (
            Entity,
            &Alien,
            &Position2D,
            &mut Health,
            &mut Shield,
            &mut StatusEffects,
        ),
        (
            Without<LaserProjectile>,
            Without<HomingRocket>,
            Without<Player>,
        ),
    >,
    alien_hit_messages: &mut MessageWriter<AlienHitMessage>,
    chain_messages: &mut MessageWriter<ChainLightningMessage>,
    drain_messages: &mut MessageWriter<ShieldDrainMessage>,
) {
    let ammo_stats = laser_ammo_stats(ammo_type);

    // Snapshot alien positions for Arc Chain Lightning before mutating target
    let chain_candidates: Vec<(Entity, u64, Vec2)> = if ammo_type == LaserAmmoType::Arc {
        alien_q
            .iter()
            .filter(|(_, _, _, hp, _, _)| !is_destroyed(hp.current))
            .map(|(e, a, p, _, _, _)| (e, a.id, p.0))
            .collect()
    } else {
        Vec::new()
    };

    let Ok((entity, alien, pos, mut health, mut shield, mut status)) =
        alien_q.get_mut(target_entity)
    else {
        return;
    };
    if is_destroyed(health.current) {
        return;
    }

    let target_pos = pos.0;
    let target_id = alien.id;

    let (shield_damage, hp_damage) = if ammo_stats.shield_drain {
        let drain = calculate_shield_drain(
            shield.current,
            player_shield.current,
            player_shield.max,
            damage,
        );
        shield.current = drain.remaining_target_shield;
        player_shield.current = drain.new_player_shield;
        if drain.drained_amount > 0.0 {
            drain_messages.write(ShieldDrainMessage {
                from: target_pos,
                to: player_pos,
                amount: drain.drained_amount,
            });
        }
        (drain.drained_amount, 0.0)
    } else {
        let dmg = distribute_damage(damage, shield.current, health.current, SHIELD_DAMAGE_RATIO);
        shield.current = dmg.remaining_shield;
        health.current = dmg.remaining_hp;
        (dmg.shield_damage, dmg.hp_damage)
    };

    apply_ammo_status_effect(&mut status.active, ammo_type);

    alien_hit_messages.write(AlienHitMessage {
        alien_entity: entity,
        alien_id: target_id,
        position: target_pos,
        damage: shield_damage + hp_damage,
        shield_damage,
        hp_damage,
        ammo_type,
    });

    // Arc (X4) Chain Lightning jumps to up to 2 nearby aliens within 300px for 50% damage
    if ammo_type == LaserAmmoType::Arc && !chain_candidates.is_empty() {
        let domain_candidates: Vec<ChainLightningCandidate> = chain_candidates
            .iter()
            .map(|&(_, id, p)| ChainLightningCandidate {
                id,
                position: from_bevy_vec2(p),
            })
            .collect();

        let jumped_ids = find_chain_lightning_targets(
            target_id,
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
                && let Ok((je, ja, jp, mut jhp, mut jsh, _)) = alien_q.get_mut(jump_entity)
                && !is_destroyed(jhp.current)
            {
                let dmg =
                    distribute_damage(chain_damage, jsh.current, jhp.current, SHIELD_DAMAGE_RATIO);
                jsh.current = dmg.remaining_shield;
                jhp.current = dmg.remaining_hp;

                chain_messages.write(ChainLightningMessage {
                    from: prev_pos,
                    to: jump_pos,
                });
                alien_hit_messages.write(AlienHitMessage {
                    alien_entity: je,
                    alien_id: ja.id,
                    position: jp.0,
                    damage: dmg.shield_damage + dmg.hp_damage,
                    shield_damage: dmg.shield_damage,
                    hp_damage: dmg.hp_damage,
                    ammo_type,
                });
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
        } else if alien.alien_type != AlienType::Mite {
            respawns.timers.push(config.alien_respawn_delay_secs);
        }

        commands.entity(entity).despawn();
    }
}

/// Handles player destruction: emits `PlayerDestroyedMessage`, respawns at Frontier Bay's
/// Base Safe Zone with full HP/Shield (repopulating Frontier Bay and emitting `SectorChangedMessage`
/// if destroyed in a deep sector), resets `DashState` & `LastHitTime`, and clears `SniperTelegraph` locks.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn player_death_and_respawn_system(
    mut commands: Commands,
    mut active_sector: ResMut<ActiveSector>,
    mut config: ResMut<WorldConfig>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut alien_respawns: ResMut<PendingAlienRespawns>,
    mut box_respawns: ResMut<PendingBonusBoxRespawns>,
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
    old_sector_entities: Query<
        Entity,
        Or<(
            With<Alien>,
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

    if active_sector.current != SectorId::FrontierBay {
        let from = active_sector.current;
        for entity in &old_sector_entities {
            commands.entity(entity).despawn();
        }
        alien_respawns.timers.clear();
        box_respawns.timers.clear();

        active_sector.current = SectorId::FrontierBay;
        populate_sector_entities(
            &mut commands,
            SectorId::FrontierBay,
            &mut config,
            &mut rng,
            &mut next_alien_id,
        );

        let respawn_pos = to_bevy_vec2(BASE_SAFE_ZONE.center());
        player_pos.0 = respawn_pos;
        sector_messages.write(SectorChangedMessage {
            from,
            to: SectorId::FrontierBay,
            arrival_pos: respawn_pos,
        });
    } else {
        player_pos.0 = to_bevy_vec2(config.safe_zone_rect().center());
        for alien_entity in &sniper_telegraphs {
            commands.entity(alien_entity).remove::<SniperTelegraph>();
        }
    }

    player_hp.current = player_hp.max;
    player_shield.current = player_shield.max;
    *dash = DashState::default();
    last_hit.0 = -100.0;
}
