//! Direct combat hit resolution, shield drain, thorns retaliation, and chain lightning jumps.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::boss::clamp_boss_phase_hp;
use domain::combat::{calculate_shield_drain, distribute_damage, is_destroyed};
use domain::config::{
    CHAIN_LIGHTNING_DAMAGE_FALLOFF, CHAIN_LIGHTNING_MAX_JUMPS, CHAIN_LIGHTNING_RADIUS,
    SHIELD_DAMAGE_RATIO, THORNS_RETALIATION_RANGE, laser_ammo_stats,
};
use domain::math::distance;
use domain::models::{Faction, LaserAmmoType};
use domain::status_effects::{
    ChainLightningCandidate, apply_ammo_status_effect, find_chain_lightning_targets,
};

use crate::components::{
    Alien, AlienDefenseTurret, Boss, BossShieldPylon, CombatDamageTimer, Combatant, DashState,
    Health, HomingRocket, LaserProjectile, LastHitTime, Player, Position2D, ProximityMine, Shield,
    StatusEffects, StrongholdCore, StrongholdShieldPylon,
};
use crate::from_bevy_vec2;
use crate::messages::{
    AlienHitMessage, ChainLightningMessage, PlayerHitMessage, ShieldDrainMessage, ThornsArcMessage,
};
use crate::resources::{SpatialIndex, WorldConfig};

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
        Option<&'static Boss>,
        Option<&'static BossShieldPylon>,
        (
            Option<&'static StrongholdCore>,
            Option<&'static StrongholdShieldPylon>,
            Option<&'static AlienDefenseTurret>,
        ),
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

/// Reusable scratch buffers eliminating per-hit heap allocations in [`apply_combat_hit`].
#[derive(Default)]
pub struct CombatHitScratch {
    pub(crate) nearby: Vec<Entity>,
    chain_candidates: Vec<(Entity, u64, Vec2)>,
    domain_chain_candidates: Vec<ChainLightningCandidate>,
}

/// Per-hit attacker/target payload for [`apply_combat_hit`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct CombatHitParams {
    pub attacker_faction: Faction,
    pub owner_entity: Option<Entity>,
    pub target_entity: Entity,
    pub hit_origin: Option<Vec2>,
    pub damage: f32,
    pub ammo_type: LaserAmmoType,
}

/// Shared per-tick world & player-modifier context for [`apply_combat_hit`].
#[derive(Clone, Copy)]
pub(crate) struct CombatHitContext<'a> {
    pub now_secs: f64,
    pub config: &'a WorldConfig,
    pub player_shield_damage_ratio: f32,
    pub player_thorns_ratio: f32,
    pub spatial_index: &'a SpatialIndex,
}

/// Applies direct hit damage, elemental effects (`Cryo`, `Acid`, `Arc` Chain Lightning, `SAB`
/// shield drain), and Reactive Shield Thorns retaliation from any attacker faction against any
/// hostile [`Combatant`] target.
pub(crate) fn apply_combat_hit(
    hit: CombatHitParams,
    ctx: &CombatHitContext<'_>,
    combatants_q: &mut CombatantHitQuery,
    msgs: &mut CombatHitMessages,
    scratch: &mut CombatHitScratch,
) -> bool {
    let CombatHitParams {
        attacker_faction,
        owner_entity,
        target_entity,
        hit_origin,
        damage,
        ammo_type,
    } = hit;
    let CombatHitContext {
        now_secs,
        config,
        player_shield_damage_ratio,
        player_thorns_ratio,
        spatial_index,
    } = *ctx;
    let (target_pos, target_faction, is_player, hit_id_opt, had_shield) = {
        let Ok((
            _,
            combatant,
            pos,
            health,
            shield,
            _,
            _,
            dash,
            alien,
            player,
            _,
            boss,
            pylon,
            (sh_core, sh_pylon, sh_turret),
        )) = combatants_q.get(target_entity)
        else {
            return false;
        };
        if !combatant.is_targetable
            || is_destroyed(health.current)
            || !attacker_faction.is_hostile_to(combatant.faction)
            || boss.is_some_and(Boss::is_invulnerable)
            || sh_core.is_some_and(StrongholdCore::is_invulnerable)
        {
            return false;
        }
        if dash.is_some_and(DashState::is_dashing) {
            return false;
        }
        if combatant.faction == Faction::Player && config.is_in_safe_zone(from_bevy_vec2(pos.0)) {
            return false;
        }
        let hit_id = alien
            .map(|a| a.id)
            .or_else(|| boss.map(|b| b.id))
            .or_else(|| pylon.map(|_| target_entity.to_bits()))
            .or_else(|| sh_core.map(|_| target_entity.to_bits()))
            .or_else(|| sh_pylon.map(|_| target_entity.to_bits()))
            .or_else(|| sh_turret.map(|_| target_entity.to_bits()));
        (
            pos.0,
            combatant.faction,
            player.is_some(),
            hit_id,
            shield.current > 0.0,
        )
    };

    let ammo_stats = laser_ammo_stats(ammo_type);

    // Gather Arc (X4) Chain Lightning candidates via SpatialIndex before mutating target
    scratch.chain_candidates.clear();
    if ammo_type == LaserAmmoType::Arc {
        spatial_index.query_radius(target_pos, CHAIN_LIGHTNING_RADIUS, &mut scratch.nearby);
        for &cand_entity in &scratch.nearby {
            if cand_entity == target_entity {
                continue;
            }
            if let Ok((
                _,
                cand_c,
                cand_pos,
                cand_hp,
                _,
                _,
                _,
                _,
                _,
                _,
                _,
                cand_boss,
                _,
                (cand_sh_core, _, _),
            )) = combatants_q.get(cand_entity)
                && cand_c.is_targetable
                && !is_destroyed(cand_hp.current)
                && !cand_boss.is_some_and(Boss::is_invulnerable)
                && !cand_sh_core.is_some_and(StrongholdCore::is_invulnerable)
                && attacker_faction.is_hostile_to(cand_c.faction)
                && !(cand_c.faction == Faction::Player
                    && config.is_in_safe_zone(from_bevy_vec2(cand_pos.0)))
            {
                scratch
                    .chain_candidates
                    .push((cand_entity, cand_entity.to_bits(), cand_pos.0));
            }
        }
    }

    let resolved_hit_origin = hit_origin.or_else(|| {
        owner_entity.and_then(|owner| combatants_q.get(owner).ok().map(|(_, _, pos, ..)| pos.0))
    });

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
        let Ok((
            _,
            _,
            _,
            mut health,
            mut shield,
            mut status,
            mut last_hit,
            _,
            _,
            _,
            mut dmg_timer,
            boss,
            _,
            _,
        )) = combatants_q.get_mut(target_entity)
        else {
            return false;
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
            let shield_ratio = if is_player {
                player_shield_damage_ratio
            } else {
                SHIELD_DAMAGE_RATIO
            };
            let prev_hp = health.current;
            let dmg = distribute_damage(damage, shield.current, health.current, shield_ratio);
            let final_hp = if let Some(b) = boss {
                clamp_boss_phase_hp(dmg.remaining_hp, health.max, b.phase, b.lockdown_completed)
            } else {
                dmg.remaining_hp
            };
            shield.current = dmg.remaining_shield;
            health.current = final_hp;
            (dmg.shield_damage, (prev_hp - final_hp).max(0.0))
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
            hit_origin: resolved_hit_origin,
            damage: if ammo_stats.shield_drain {
                shield_damage + hp_damage
            } else {
                damage
            },
            shield_damage,
            hp_damage,
        });
    }

    if let Some(alien_id) = hit_id_opt {
        msgs.alien_hit.write(AlienHitMessage {
            alien_entity: target_entity,
            alien_id,
            position: target_pos,
            hit_origin: resolved_hit_origin,
            damage: shield_damage + hp_damage,
            shield_damage,
            hp_damage,
            ammo_type,
        });
    }

    // Reactive Shield Thorns retaliation against nearest live hostile within 600px when player is hit
    if is_player && had_shield && player_thorns_ratio > 0.0 {
        spatial_index.query_radius(target_pos, THORNS_RETALIATION_RANGE, &mut scratch.nearby);
        let nearest = scratch
            .nearby
            .iter()
            .copied()
            .filter_map(|cand_entity| {
                let (
                    _,
                    cand_c,
                    cand_pos,
                    cand_hp,
                    _,
                    _,
                    _,
                    _,
                    _,
                    _,
                    _,
                    cand_boss,
                    _,
                    (cand_sh_core, _, _),
                ) = combatants_q.get(cand_entity).ok()?;
                if !cand_c.is_targetable
                    || is_destroyed(cand_hp.current)
                    || cand_boss.is_some_and(Boss::is_invulnerable)
                    || cand_sh_core.is_some_and(StrongholdCore::is_invulnerable)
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
                _,
                mut tdmg_timer,
                tboss,
                tpylon,
                (tsh_core, tsh_pylon, tsh_turret),
            )) = combatants_q.get_mut(thorns_target)
        {
            let thorns_dmg = damage * player_thorns_ratio;
            let prev_hp = thp.current;
            let tdmg = distribute_damage(thorns_dmg, tsh.current, thp.current, SHIELD_DAMAGE_RATIO);
            let final_hp = if let Some(b) = tboss {
                clamp_boss_phase_hp(tdmg.remaining_hp, thp.max, b.phase, b.lockdown_completed)
            } else {
                tdmg.remaining_hp
            };
            tsh.current = tdmg.remaining_shield;
            thp.current = final_hp;
            let hp_delta = (prev_hp - final_hp).max(0.0);
            if (tdmg.shield_damage > 0.0 || hp_delta > 0.0)
                && let Some(ref mut timer) = tdmg_timer
            {
                timer.secs_since_damage = 0.0;
            }
            if let Some(ref mut last) = tlast {
                last.0 = now_secs;
            }

            msgs.thorns.write(ThornsArcMessage {
                from: target_pos,
                to: tpos.0,
            });
            if let Some(id) = talien
                .map(|a| a.id)
                .or_else(|| tboss.map(|b| b.id))
                .or_else(|| tpylon.map(|_| te.to_bits()))
                .or_else(|| tsh_core.map(|_| te.to_bits()))
                .or_else(|| tsh_pylon.map(|_| te.to_bits()))
                .or_else(|| tsh_turret.map(|_| te.to_bits()))
            {
                msgs.alien_hit.write(AlienHitMessage {
                    alien_entity: te,
                    alien_id: id,
                    position: tpos.0,
                    hit_origin: Some(target_pos),
                    damage: tdmg.shield_damage + hp_delta,
                    shield_damage: tdmg.shield_damage,
                    hp_damage: hp_delta,
                    ammo_type: LaserAmmoType::Arc,
                });
            }
        }
    }

    // Arc (X4) Chain Lightning jumps to up to 2 nearby hostiles within 300px for 50% damage
    if ammo_type == LaserAmmoType::Arc && !scratch.chain_candidates.is_empty() {
        scratch.domain_chain_candidates.clear();
        for &(_, id, p) in &scratch.chain_candidates {
            scratch
                .domain_chain_candidates
                .push(ChainLightningCandidate {
                    id,
                    position: from_bevy_vec2(p),
                });
        }

        let jumped_ids = find_chain_lightning_targets(
            target_entity.to_bits(),
            from_bevy_vec2(target_pos),
            &scratch.domain_chain_candidates,
            CHAIN_LIGHTNING_MAX_JUMPS,
            CHAIN_LIGHTNING_RADIUS,
        );

        let chain_damage = damage * CHAIN_LIGHTNING_DAMAGE_FALLOFF;
        let mut prev_pos = target_pos;

        for jump_id in jumped_ids {
            if let Some(&(jump_entity, _, jump_pos)) = scratch
                .chain_candidates
                .iter()
                .find(|&&(_, id, _)| id == jump_id)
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
                    jboss,
                    jpylon,
                    (jsh_core, jsh_pylon, jsh_turret),
                )) = combatants_q.get_mut(jump_entity)
                && !is_destroyed(jhp.current)
            {
                let prev_hp = jhp.current;
                let dmg =
                    distribute_damage(chain_damage, jsh.current, jhp.current, SHIELD_DAMAGE_RATIO);
                let final_hp = if let Some(b) = jboss {
                    clamp_boss_phase_hp(dmg.remaining_hp, jhp.max, b.phase, b.lockdown_completed)
                } else {
                    dmg.remaining_hp
                };
                jsh.current = dmg.remaining_shield;
                jhp.current = final_hp;
                let hp_delta = (prev_hp - final_hp).max(0.0);
                if let Some(ref mut last) = jlast {
                    last.0 = now_secs;
                }
                if (dmg.shield_damage > 0.0 || hp_delta > 0.0)
                    && let Some(ref mut timer) = jdmg_timer
                {
                    timer.secs_since_damage = 0.0;
                }

                msgs.chain.write(ChainLightningMessage {
                    from: prev_pos,
                    to: jump_pos,
                });
                if let Some(id) = jalien
                    .map(|a| a.id)
                    .or_else(|| jboss.map(|b| b.id))
                    .or_else(|| jpylon.map(|_| je.to_bits()))
                    .or_else(|| jsh_core.map(|_| je.to_bits()))
                    .or_else(|| jsh_pylon.map(|_| je.to_bits()))
                    .or_else(|| jsh_turret.map(|_| je.to_bits()))
                {
                    msgs.alien_hit.write(AlienHitMessage {
                        alien_entity: je,
                        alien_id: id,
                        position: jp.0,
                        hit_origin: Some(prev_pos),
                        damage: dmg.shield_damage + hp_delta,
                        shield_damage: dmg.shield_damage,
                        hp_damage: hp_delta,
                        ammo_type,
                    });
                }
                if jplayer.is_some() {
                    msgs.player_hit.write(PlayerHitMessage {
                        position: jp.0,
                        hit_origin: Some(prev_pos),
                        damage: chain_damage,
                        shield_damage: dmg.shield_damage,
                        hp_damage: hp_delta,
                    });
                }
                prev_pos = jump_pos;
            }
        }
    }

    true
}
