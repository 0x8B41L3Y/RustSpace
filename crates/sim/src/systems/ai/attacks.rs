//! Per-archetype alien telegraph charge/lock-on and weapon firing.

use bevy::prelude::*;
use domain::ai::{
    JUGGERNAUT_BARRAGE_BOLT_COUNT, JUGGERNAUT_BARRAGE_CADENCE, JUGGERNAUT_BARRAGE_SPREAD_RAD,
    JUGGERNAUT_BARRAGE_TELEGRAPH_SECS, SKIRMISHER_FAN_BOLT_COUNT, SKIRMISHER_FAN_SPREAD_RAD,
    SNIPER_DAMAGE_MULT, SNIPER_RANGE, SNIPER_TELEGRAPH_TOTAL_SECS, SWARMER_LUNGE_BURST_SECS,
    SWARMER_LUNGE_TELEGRAPH_SECS, SWARMER_LUNGE_TRIGGER_RANGE, SWARMER_SNAP_BURST_SPREAD_RAD,
    alien_fire_cooldown_secs, is_sniper_telegraph_locked, should_alien_shoot,
};
use domain::math::calculate_angle;
use domain::models::{AlienType, Faction, LaserAmmoType, Position};
use domain::projectile::calculate_spread_angle;
use domain::sector::SectorId;

use crate::components::{
    FireCooldown, JuggernautBarrage, LaserProjectile, Position2D, SectorScoped, SniperTelegraph,
    SwarmerLunge,
};
use crate::from_bevy_vec2;
use crate::messages::{TelegraphCueKind, TelegraphCueMessage};

const JUGGERNAUT_BOLT_DAMAGE_MULT: f32 = 0.75;
const JUGGERNAUT_BOLT_OFFSET_PX: f32 = 14.0;
const JUGGERNAUT_BARRAGE_BOLT_DAMAGE_MULT: f32 = 0.70;
const SKIRMISHER_FAN_BOLT_DAMAGE_MULT: f32 = 0.60;
const SWARMER_SNAP_BOLT_DAMAGE_MULT: f32 = 0.65;

/// Read-only per-tick context for a single alien's attack phase.
pub(super) struct AlienAttackContext {
    pub entity: Entity,
    pub faction: Faction,
    pub alien_type: AlienType,
    pub sector: SectorId,
    pub dt: f32,
    pub current_pos: Vec2,
    pub updated_pos: Position,
    pub nearest_target: Option<Vec2>,
    pub effective_range: f32,
    pub frontier_dmg_scale: f32,
    pub laser_speed: f32,
    pub alien_damage: f32,
    pub shooting_range: f32,
}

/// Mutable attack components moved out of the alien query row for the attack phase.
pub(super) struct AlienAttackState<'a> {
    pub cooldown: Mut<'a, FireCooldown>,
    pub telegraph: Option<Mut<'a, SniperTelegraph>>,
    pub swarmer_lunge: Option<Mut<'a, SwarmerLunge>>,
    pub jugg_barrage: Option<Mut<'a, JuggernautBarrage>>,
}

#[allow(clippy::too_many_arguments)]
fn spawn_enemy_bolt(
    commands: &mut Commands,
    faction: Faction,
    owner: Entity,
    pos: Vec2,
    angle: f32,
    speed: f32,
    max_range: f32,
    damage: f32,
) {
    commands.spawn((
        SectorScoped,
        LaserProjectile {
            faction,
            owner_entity: Some(owner),
            ammo_type: LaserAmmoType::Plasma,
            angle,
            speed,
            traveled: 0.0,
            max_range,
            damage,
            is_mortar: false,
            splash_radius: 0.0,
        },
        Position2D(pos),
        Transform::from_xyz(pos.x, pos.y, 8.0).with_rotation(Quat::from_rotation_z(angle)),
    ));
}

/// Runs the per-archetype telegraph and firing phase for one alien. Every early exit
/// corresponds to the original per-entity loop `continue` paths.
pub(super) fn run_alien_attacks(
    commands: &mut Commands,
    telegraph_msgs: &mut MessageWriter<TelegraphCueMessage>,
    ctx: &AlienAttackContext,
    state: AlienAttackState,
) {
    let AlienAttackState {
        mut cooldown,
        telegraph,
        swarmer_lunge,
        mut jugg_barrage,
    } = state;

    // 1. Handle active Sniper 0.75s telegraph (0.50s tracking + 0.25s locked aim)
    if let Some(mut tele) = telegraph {
        let Some(target_pos_bevy) = ctx.nearest_target else {
            commands.entity(ctx.entity).remove::<SniperTelegraph>();
            return;
        };
        tele.timer -= ctx.dt;
        if !tele.locked {
            if is_sniper_telegraph_locked(tele.timer) {
                tele.locked = true;
                tele.target_pos = ctx.current_pos
                    + Vec2::new(tele.locked_angle.cos(), tele.locked_angle.sin()) * SNIPER_RANGE;
                telegraph_msgs.write(TelegraphCueMessage {
                    kind: TelegraphCueKind::SniperLock,
                    pos: ctx.current_pos,
                });
            } else {
                tele.target_pos = target_pos_bevy;
                tele.locked_angle =
                    calculate_angle(ctx.updated_pos, from_bevy_vec2(target_pos_bevy));
            }
        }
        if tele.timer <= 0.0 {
            let shot_angle = tele.locked_angle;
            let spawn_pos = ctx.current_pos + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
            spawn_enemy_bolt(
                commands,
                ctx.faction,
                ctx.entity,
                spawn_pos,
                shot_angle,
                ctx.laser_speed * 1.25,
                SNIPER_RANGE * 1.15,
                ctx.alien_damage * SNIPER_DAMAGE_MULT,
            );
            cooldown.0 = alien_fire_cooldown_secs(AlienType::Sniper, ctx.sector);
            commands.entity(ctx.entity).remove::<SniperTelegraph>();
        }
        return;
    }

    // 2. Handle active Swarmer 0.40s lunge telegraph + burst dash + 2-shot snap burst
    if let Some(mut lunge) = swarmer_lunge {
        if lunge.telegraph_timer > 0.0 {
            if let Some(t_pos) = ctx.nearest_target {
                lunge.target_pos = t_pos;
                lunge.lunge_angle = calculate_angle(ctx.updated_pos, from_bevy_vec2(t_pos));
            }
            lunge.telegraph_timer = (lunge.telegraph_timer - ctx.dt).max(0.0);
            if lunge.telegraph_timer <= 0.0 {
                lunge.lunge_timer = SWARMER_LUNGE_BURST_SECS;
            }
        } else if lunge.lunge_timer > 0.0 {
            lunge.lunge_timer = (lunge.lunge_timer - ctx.dt).max(0.0);
            if !lunge.fired_burst && lunge.lunge_timer <= SWARMER_LUNGE_BURST_SECS * 0.65 {
                let shot_angle = ctx.nearest_target.map_or(lunge.lunge_angle, |t| {
                    calculate_angle(ctx.updated_pos, from_bevy_vec2(t))
                });
                for i in 0..2 {
                    let angle =
                        calculate_spread_angle(shot_angle, i, 2, SWARMER_SNAP_BURST_SPREAD_RAD);
                    let spawn_pos = ctx.current_pos + Vec2::new(angle.cos(), angle.sin()) * 20.0;
                    spawn_enemy_bolt(
                        commands,
                        ctx.faction,
                        ctx.entity,
                        spawn_pos,
                        angle,
                        ctx.laser_speed * 0.85,
                        ctx.shooting_range,
                        ctx.alien_damage * SWARMER_SNAP_BOLT_DAMAGE_MULT * ctx.frontier_dmg_scale,
                    );
                }
                lunge.fired_burst = true;
            }
            if lunge.lunge_timer <= 0.0 {
                cooldown.0 = alien_fire_cooldown_secs(AlienType::Swarmer, ctx.sector);
                commands.entity(ctx.entity).remove::<SwarmerLunge>();
            }
        } else {
            commands.entity(ctx.entity).remove::<SwarmerLunge>();
        }
        return;
    }

    // 3. Handle active Juggernaut 0.65s 5-bolt spread salvo telegraph
    if let Some(ref mut barrage) = jugg_barrage
        && barrage.telegraph_timer > 0.0
    {
        if let Some(t_pos) = ctx.nearest_target
            && barrage.telegraph_timer > 0.20
        {
            barrage.aim_angle = calculate_angle(ctx.updated_pos, from_bevy_vec2(t_pos));
        }
        barrage.telegraph_timer = (barrage.telegraph_timer - ctx.dt).max(0.0);
        if barrage.telegraph_timer <= 0.0 {
            for i in 0..JUGGERNAUT_BARRAGE_BOLT_COUNT {
                let angle = calculate_spread_angle(
                    barrage.aim_angle,
                    i,
                    JUGGERNAUT_BARRAGE_BOLT_COUNT,
                    JUGGERNAUT_BARRAGE_SPREAD_RAD,
                );
                let spawn_pos = ctx.current_pos + Vec2::new(angle.cos(), angle.sin()) * 30.0;
                spawn_enemy_bolt(
                    commands,
                    ctx.faction,
                    ctx.entity,
                    spawn_pos,
                    angle,
                    ctx.laser_speed * 0.78,
                    ctx.shooting_range * 1.15,
                    ctx.alien_damage * JUGGERNAUT_BARRAGE_BOLT_DAMAGE_MULT,
                );
            }
            cooldown.0 = alien_fire_cooldown_secs(AlienType::Juggernaut, ctx.sector);
        }
        return;
    }

    let Some(target_pos_bevy) = ctx.nearest_target else {
        return;
    };
    let target_pos = from_bevy_vec2(target_pos_bevy);
    let dist_to_target = ctx.current_pos.distance(target_pos_bevy);

    // 4. Initiate archetype attacks when cooldown ready
    if cooldown.0 <= 0.0
        && should_alien_shoot(ctx.updated_pos, target_pos, ctx.effective_range, false)
    {
        match ctx.alien_type {
            AlienType::Swarmer => {
                let shot_angle = calculate_angle(ctx.updated_pos, target_pos);
                if dist_to_target <= SWARMER_LUNGE_TRIGGER_RANGE {
                    commands.entity(ctx.entity).insert(SwarmerLunge {
                        target_pos: target_pos_bevy,
                        lunge_angle: shot_angle,
                        telegraph_timer: SWARMER_LUNGE_TELEGRAPH_SECS,
                        lunge_timer: 0.0,
                        fired_burst: false,
                    });
                    telegraph_msgs.write(TelegraphCueMessage {
                        kind: TelegraphCueKind::SwarmerLunge,
                        pos: ctx.current_pos,
                    });
                } else {
                    let spawn_pos =
                        ctx.current_pos + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 22.0;
                    spawn_enemy_bolt(
                        commands,
                        ctx.faction,
                        ctx.entity,
                        spawn_pos,
                        shot_angle,
                        ctx.laser_speed * 0.80,
                        ctx.shooting_range * 1.05,
                        ctx.alien_damage * ctx.frontier_dmg_scale,
                    );
                    cooldown.0 = alien_fire_cooldown_secs(AlienType::Swarmer, ctx.sector);
                }
            }
            AlienType::Skirmisher => {
                let base_angle = calculate_angle(ctx.updated_pos, target_pos);
                for i in 0..SKIRMISHER_FAN_BOLT_COUNT {
                    let angle = calculate_spread_angle(
                        base_angle,
                        i,
                        SKIRMISHER_FAN_BOLT_COUNT,
                        SKIRMISHER_FAN_SPREAD_RAD,
                    );
                    let spawn_pos = ctx.current_pos + Vec2::new(angle.cos(), angle.sin()) * 24.0;
                    spawn_enemy_bolt(
                        commands,
                        ctx.faction,
                        ctx.entity,
                        spawn_pos,
                        angle,
                        ctx.laser_speed * 0.78,
                        ctx.shooting_range * 1.1,
                        ctx.alien_damage * SKIRMISHER_FAN_BOLT_DAMAGE_MULT * ctx.frontier_dmg_scale,
                    );
                }
                cooldown.0 = alien_fire_cooldown_secs(AlienType::Skirmisher, ctx.sector);
            }
            AlienType::Sniper => {
                let init_angle = calculate_angle(ctx.updated_pos, target_pos);
                commands.entity(ctx.entity).insert(SniperTelegraph {
                    target_pos: target_pos_bevy,
                    locked_angle: init_angle,
                    timer: SNIPER_TELEGRAPH_TOTAL_SECS,
                    locked: false,
                });
            }
            AlienType::Juggernaut => {
                let shot_angle = calculate_angle(ctx.updated_pos, target_pos);
                let trigger_barrage = if let Some(mut barrage) = jugg_barrage {
                    barrage.attack_count = barrage.attack_count.wrapping_add(1);
                    if barrage
                        .attack_count
                        .is_multiple_of(JUGGERNAUT_BARRAGE_CADENCE)
                    {
                        barrage.telegraph_timer = JUGGERNAUT_BARRAGE_TELEGRAPH_SECS;
                        barrage.aim_angle = shot_angle;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };

                if trigger_barrage {
                    telegraph_msgs.write(TelegraphCueMessage {
                        kind: TelegraphCueKind::JuggernautBarrage,
                        pos: ctx.current_pos,
                    });
                } else {
                    let forward = Vec2::new(shot_angle.cos(), shot_angle.sin());
                    let perp = Vec2::new(-forward.y, forward.x);
                    for sign in [-1.0_f32, 1.0_f32] {
                        let spawn_pos = ctx.current_pos
                            + forward * 28.0
                            + perp * (JUGGERNAUT_BOLT_OFFSET_PX * sign);
                        spawn_enemy_bolt(
                            commands,
                            ctx.faction,
                            ctx.entity,
                            spawn_pos,
                            shot_angle,
                            ctx.laser_speed * 0.75,
                            ctx.shooting_range * 1.1,
                            ctx.alien_damage * JUGGERNAUT_BOLT_DAMAGE_MULT,
                        );
                    }
                    cooldown.0 = alien_fire_cooldown_secs(AlienType::Juggernaut, ctx.sector);
                }
            }
            AlienType::HiveCarrier => {
                let shot_angle = calculate_angle(ctx.updated_pos, target_pos);
                let forward = Vec2::new(shot_angle.cos(), shot_angle.sin());
                let perp = Vec2::new(-forward.y, forward.x);
                for sign in [-1.0_f32, 1.0_f32] {
                    let spawn_pos = ctx.current_pos
                        + forward * 28.0
                        + perp * (JUGGERNAUT_BOLT_OFFSET_PX * sign);
                    spawn_enemy_bolt(
                        commands,
                        ctx.faction,
                        ctx.entity,
                        spawn_pos,
                        shot_angle,
                        ctx.laser_speed * 0.72,
                        ctx.shooting_range * 1.1,
                        ctx.alien_damage * JUGGERNAUT_BOLT_DAMAGE_MULT,
                    );
                }
                cooldown.0 = alien_fire_cooldown_secs(AlienType::HiveCarrier, ctx.sector);
            }
            AlienType::Mite => {
                let shot_angle = calculate_angle(ctx.updated_pos, target_pos);
                let spawn_pos =
                    ctx.current_pos + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 14.0;
                spawn_enemy_bolt(
                    commands,
                    ctx.faction,
                    ctx.entity,
                    spawn_pos,
                    shot_angle,
                    ctx.laser_speed * 0.88,
                    260.0,
                    ctx.alien_damage * 0.35,
                );
                cooldown.0 = alien_fire_cooldown_secs(AlienType::Mite, ctx.sector);
            }
            AlienType::AegisWeaver | AlienType::Sapper => {
                let shot_angle = calculate_angle(ctx.updated_pos, target_pos);
                let spawn_pos =
                    ctx.current_pos + Vec2::new(shot_angle.cos(), shot_angle.sin()) * 24.0;
                spawn_enemy_bolt(
                    commands,
                    ctx.faction,
                    ctx.entity,
                    spawn_pos,
                    shot_angle,
                    ctx.laser_speed * 0.78,
                    ctx.shooting_range * 1.1,
                    ctx.alien_damage * ctx.frontier_dmg_scale,
                );
                cooldown.0 = alien_fire_cooldown_secs(ctx.alien_type, ctx.sector);
            }
        }
    }
}
