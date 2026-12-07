//! Combat damage application, alien destruction rewards, and player death/respawn handling.

use bevy::prelude::*;
use domain::combat::{
    calculate_reward_healing, calculate_shield_drain, distribute_damage, is_destroyed,
};
use domain::config::{
    CHAIN_LIGHTNING_DAMAGE_FALLOFF, CHAIN_LIGHTNING_MAX_JUMPS, CHAIN_LIGHTNING_RADIUS,
    KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN, SHIELD_DAMAGE_RATIO, alien_stats,
    laser_ammo_stats,
};
use domain::models::LaserAmmoType;
use domain::status_effects::{
    ChainLightningCandidate, apply_ammo_status_effect, find_chain_lightning_targets,
};

use crate::components::{
    Alien, DashState, Health, HomingRocket, LaserProjectile, LastHitTime, Player, Position2D,
    Shield, SniperTelegraph, StatusEffects,
};
use crate::messages::{
    AlienDestroyedMessage, AlienHitMessage, ChainLightningMessage, PlayerDestroyedMessage,
    ShieldDrainMessage,
};
use crate::resources::{PendingAlienRespawns, PlayerProgression, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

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

/// Processes destroyed aliens: awards XP/Credits/Scrap, applies kill-heal, schedules respawn, and despawns.
#[allow(clippy::too_many_arguments)]
pub fn alien_destruction_system(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut progression: ResMut<PlayerProgression>,
    mut respawns: ResMut<PendingAlienRespawns>,
    mut destroyed_messages: MessageWriter<AlienDestroyedMessage>,
    alien_q: Query<(Entity, &Alien, &Position2D, &Health), Without<Player>>,
    mut player_q: Query<(&mut Health, &mut Shield), With<Player>>,
) {
    for (entity, alien, pos, health) in &alien_q {
        if !is_destroyed(health.current) {
            continue;
        }

        let stats = alien_stats(alien.alien_type);
        progression.aliens_defeated += 1;
        progression.xp = progression.xp.saturating_add(stats.experience_reward);
        progression.credits = progression.credits.saturating_add(stats.credits_reward);
        progression.scrap = progression.scrap.saturating_add(stats.scrap_reward);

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

        destroyed_messages.write(AlienDestroyedMessage {
            alien_entity: entity,
            alien_id: alien.id,
            alien_type: alien.alien_type,
            position: pos.0,
        });
        respawns.timers.push(config.alien_respawn_delay_secs);
        commands.entity(entity).despawn();
    }
}

/// Handles player destruction: emits `PlayerDestroyedMessage`, respawns at Base Safe Zone center
/// with full HP/Shield, resets `DashState` & `LastHitTime`, and clears active `SniperTelegraph` locks.
#[allow(clippy::type_complexity)]
pub fn player_death_and_respawn_system(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut destroyed_messages: MessageWriter<PlayerDestroyedMessage>,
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

    player_pos.0 = to_bevy_vec2(config.safe_zone_rect().center());
    player_hp.current = player_hp.max;
    player_shield.current = player_shield.max;
    *dash = DashState::default();
    last_hit.0 = -100.0;

    for alien_entity in &sniper_telegraphs {
        commands.entity(alien_entity).remove::<SniperTelegraph>();
    }
}
