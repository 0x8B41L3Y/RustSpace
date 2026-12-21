//! Boss and Shield Pylon destruction, defeat rewards, cargo drops, and cleanup.

use std::collections::{HashMap, HashSet};
use std::f32::consts::TAU;

use bevy::prelude::*;
use domain::boss::boss_profile;
use domain::combat::is_destroyed;
use domain::config::{KILL_REWARD_HP_GAIN, KILL_REWARD_SHIELD_GAIN};
use domain::loot::{LootKind, roll_enemy_cargo_drop};
use domain::models::AlienType;
use domain::movement::clamp_to_world_bounds;

use crate::components::{
    Boss, BossShieldPylon, Health, LootPickup, Player, Position2D, SectorScoped, Shield,
};
use crate::messages::{BossDefeatedMessage, BossPylonDestroyedMessage};
use crate::resources::{ActiveSector, PlayerProgression, SimRng, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::super::sectors::CARGO_DROP_LIFETIME_SECS;

#[derive(Default)]
pub struct BossDestructScratch {
    live_bosses: HashSet<Entity>,
    live_pylons_per_boss: HashMap<Entity, usize>,
}

type PylonDestructQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static BossShieldPylon,
        &'static Position2D,
        &'static Health,
    ),
    (Without<Boss>, Without<Player>),
>;

#[derive(bevy::ecs::system::SystemParam)]
pub struct BossDestructResources<'w> {
    active_sector: Res<'w, ActiveSector>,
    config: Res<'w, WorldConfig>,
    rng: ResMut<'w, SimRng>,
    progression: ResMut<'w, PlayerProgression>,
    boss_defeated_msgs: MessageWriter<'w, BossDefeatedMessage>,
    pylon_destroyed_msgs: MessageWriter<'w, BossPylonDestroyedMessage>,
}

/// Processes destroyed [`BossShieldPylon`]s and [`Boss`]es, awarding rewards, spawning cargo drops,
/// emitting boss-defeated events, and cleaning up orphaned pylons.
pub fn boss_and_pylon_destruction_system(
    mut commands: Commands,
    mut res: BossDestructResources,
    boss_q: Query<(Entity, &Boss, &Position2D, &Health), Without<Player>>,
    pylon_q: PylonDestructQuery,
    mut player_q: Query<(&mut Health, &mut Shield), With<Player>>,
    mut scratch: Local<BossDestructScratch>,
) {
    let active_sector = &res.active_sector;
    let config = &res.config;
    let rng = &mut res.rng;
    let progression = &mut res.progression;
    let boss_defeated_msgs = &mut res.boss_defeated_msgs;
    let pylon_destroyed_msgs = &mut res.pylon_destroyed_msgs;
    scratch.live_bosses.clear();
    scratch.live_pylons_per_boss.clear();

    for (entity, _, _, hp) in &boss_q {
        if !is_destroyed(hp.current) {
            scratch.live_bosses.insert(entity);
        }
    }

    for (_, pylon, _, hp) in &pylon_q {
        if !is_destroyed(hp.current) && scratch.live_bosses.contains(&pylon.boss_entity) {
            *scratch
                .live_pylons_per_boss
                .entry(pylon.boss_entity)
                .or_insert(0) += 1;
        }
    }

    for (pylon_entity, pylon, pos, hp) in &pylon_q {
        if !scratch.live_bosses.contains(&pylon.boss_entity) {
            commands.entity(pylon_entity).despawn();
            continue;
        }
        if is_destroyed(hp.current) {
            let remaining = scratch
                .live_pylons_per_boss
                .get(&pylon.boss_entity)
                .copied()
                .unwrap_or(0);
            pylon_destroyed_msgs.write(BossPylonDestroyedMessage {
                boss_entity: pylon.boss_entity,
                pos: pos.0,
                remaining_pylons: remaining,
            });
            commands.entity(pylon_entity).despawn();
        }
    }

    for (boss_entity, boss, pos, hp) in &boss_q {
        if !is_destroyed(hp.current) {
            continue;
        }
        let prof = boss_profile(boss.profile);
        progression.aliens_defeated += 1;
        progression.xp = progression.xp.saturating_add(prof.xp_reward);
        progression.credits = progression.credits.saturating_add(prof.credits_reward);
        progression.scrap = progression.scrap.saturating_add(prof.scrap_reward);

        if let Ok((mut player_hp, mut player_sh)) = player_q.single_mut()
            && !is_destroyed(player_hp.current)
        {
            let healed = domain::combat::calculate_reward_healing(
                player_hp.current,
                player_sh.current,
                player_hp.max,
                player_sh.max,
                KILL_REWARD_HP_GAIN * 2.0,
                KILL_REWARD_SHIELD_GAIN * 10.0,
            );
            player_hp.current = healed.new_hp;
            player_sh.current = healed.new_shield;
        }

        let bounds = config.world_bounds();
        for i in 0..prof.cargo_drop_count {
            let angle = (i as f32 / prof.cargo_drop_count.max(1) as f32) * TAU;
            let raw_drop =
                pos.0 + Vec2::new(angle.cos(), angle.sin()) * (38.0 + rng.next_f32() * 30.0);
            let drop_pos = to_bevy_vec2(clamp_to_world_bounds(from_bevy_vec2(raw_drop), bounds));
            let cargo_reward =
                roll_enemy_cargo_drop(AlienType::Juggernaut, active_sector.current, rng.next_f32());
            commands.spawn((
                SectorScoped,
                LootPickup {
                    kind: LootKind::CargoDrop,
                    reward: cargo_reward,
                    lifetime_secs: CARGO_DROP_LIFETIME_SECS,
                    is_being_pulled: false,
                },
                Position2D(drop_pos),
                Transform::from_xyz(drop_pos.x, drop_pos.y, 4.0),
            ));
        }

        boss_defeated_msgs.write(BossDefeatedMessage {
            boss_entity,
            boss_id: boss.id,
            profile: boss.profile,
            pos: pos.0,
            credits: prof.credits_reward,
            scrap: prof.scrap_reward,
            xp: prof.xp_reward,
        });

        commands.entity(boss_entity).despawn();
    }
}
