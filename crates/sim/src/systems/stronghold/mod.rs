//! Alien Stronghold fortress spawning, Shield Pylon barriers, garrison scrambles,
//! Sector Boss finale transitions, and Sector Liberation rewards.

mod turrets;

pub use turrets::alien_defense_turret_system;

use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::boss::boss_profile;
use domain::combat::is_destroyed;
use domain::empire::AlertSeverity;
use domain::fleet::FleetAssignment;
use domain::models::{AlienBehavior, Faction, WorldBounds};
use domain::movement::clamp_to_world_bounds;
use domain::sector::{SectorId, sector_definition};
use domain::stronghold::{
    ALIEN_TURRET_HIT_RADIUS, STRONGHOLD_AGGRO_RADIUS, STRONGHOLD_CORE_HIT_RADIUS,
    STRONGHOLD_EXCLUSION_RADIUS, STRONGHOLD_PYLON_HIT_RADIUS, alien_turret_stats,
    sector_is_conquerable, stronghold_garrison_composition, stronghold_payout, stronghold_profile,
    stronghold_pylon_position, stronghold_turret_layout,
};

use crate::components::{
    Alien, AlienDefenseTurret, CombatDamageTimer, Combatant, FleetUnit, Health, Player, Position2D,
    SectorScoped, Shield, SquadMember, StatusEffects, StrongholdCore, StrongholdGarrisonMember,
    StrongholdShieldPylon,
};
use crate::messages::{
    BossDefeatedMessage, DevCommandMessage, EmpireAlertMessage, LaunchReplaySiegeMessage,
    SectorLiberatedMessage, StrongholdBarrierBrokenMessage, StrongholdCoreDestroyedMessage,
    StrongholdPylonDestroyedMessage,
};
use crate::resources::{
    ActiveSector, ActiveStrongholdBoss, ConquestState, NextAlienId, NextSquadId, PlayerProgression,
    SectorRaidState, SimRng, SpatialIndex, WorldConfig,
};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::spawn_alien_entity;

const STRONGHOLD_PYLON_ORBIT_SPEED: f32 = 0.22;
const ALIEN_TURRET_CREDIT_REWARD: u32 = 180;
const ALIEN_TURRET_SCRAP_REWARD: u32 = 5;
const ALIEN_TURRET_XP_REWARD: u32 = 35;

#[derive(Default)]
pub struct StrongholdAiScratch {
    candidates: Vec<Entity>,
}

/// Spawns `sector`'s Alien Stronghold Core, Shield Pylons, and hostile Alien Defense Turrets.
pub fn spawn_sector_stronghold(commands: &mut Commands, sector: SectorId, is_replay: bool) {
    let Some(profile) = stronghold_profile(sector) else {
        return;
    };
    let core_pos = to_bevy_vec2(profile.position);

    commands.spawn((
        SectorScoped,
        StrongholdCore {
            sector,
            barrier_active: profile.pylon_count > 0,
            initial_pylons: profile.pylon_count as u8,
            aggro_triggered: false,
            reinforce_cooldown: 0.0,
            reinforce_waves_remaining: profile.max_garrison_reinforcements as u8,
            is_replay,
        },
        Combatant {
            faction: Faction::Enemy,
            hit_radius: STRONGHOLD_CORE_HIT_RADIUS,
            is_targetable: true,
        },
        Position2D(core_pos),
        Transform::from_xyz(core_pos.x, core_pos.y, 4.5),
        Health {
            current: profile.core_hp,
            max: profile.core_hp,
        },
        Shield {
            current: profile.core_shield,
            max: profile.core_shield,
        },
        CombatDamageTimer::default(),
        StatusEffects::default(),
    ));

    let pylon_denom = profile.pylon_count.max(1) as f32;
    for idx in 0..profile.pylon_count {
        let angle = (idx as f32 / pylon_denom) * TAU + 0.35;
        let pylon_pos = to_bevy_vec2(stronghold_pylon_position(
            profile.position,
            profile.pylon_orbit_radius,
            idx,
            profile.pylon_count,
        ));
        commands.spawn((
            SectorScoped,
            StrongholdShieldPylon {
                sector,
                slot_index: idx as u8,
                orbit_angle: angle,
                core_pos,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: STRONGHOLD_PYLON_HIT_RADIUS,
                is_targetable: true,
            },
            Position2D(pylon_pos),
            Transform::from_xyz(pylon_pos.x, pylon_pos.y, 4.7),
            Health {
                current: profile.pylon_hp,
                max: profile.pylon_hp,
            },
            Shield {
                current: profile.pylon_shield,
                max: profile.pylon_shield,
            },
            CombatDamageTimer::default(),
            StatusEffects::default(),
        ));
    }

    for (idx, (t_pos_domain, kind)) in stronghold_turret_layout(sector).into_iter().enumerate() {
        let t_pos = to_bevy_vec2(t_pos_domain);
        let stats = alien_turret_stats(kind);
        let outward_angle = (t_pos - core_pos).to_angle();
        commands.spawn((
            SectorScoped,
            AlienDefenseTurret {
                sector,
                kind,
                aim_angle: outward_angle,
                fire_cooldown: 0.4 + (idx as f32) * 0.22,
                beam_flash_timer: 0.0,
                beam_target: None,
            },
            Combatant {
                faction: Faction::Enemy,
                hit_radius: ALIEN_TURRET_HIT_RADIUS,
                is_targetable: true,
            },
            Position2D(t_pos),
            Transform::from_xyz(t_pos.x, t_pos.y, 4.8)
                .with_rotation(Quat::from_rotation_z(outward_angle)),
            Health {
                current: stats.hp,
                max: stats.hp,
            },
            Shield {
                current: stats.shield,
                max: stats.shield,
            },
            CombatDamageTimer::default(),
            StatusEffects::default(),
        ));
    }
}

fn spawn_stronghold_garrison_wave(
    commands: &mut Commands,
    sector: SectorId,
    core_pos: Vec2,
    bounds: WorldBounds,
    next_id: &mut NextAlienId,
    next_squad_id: &mut NextSquadId,
    rng: &mut SimRng,
) {
    let squad_id = next_squad_id.allocate();
    let comp = stronghold_garrison_composition(sector);
    let total = comp.len().max(1);
    for (idx, alien_type) in comp.into_iter().enumerate() {
        let angle = (idx as f32 / total as f32) * TAU + rng.next_f32() * 0.25;
        let ring = 210.0 + (idx % 2) as f32 * 55.0;
        let raw = core_pos + Vec2::new(angle.cos(), angle.sin()) * ring;
        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(from_bevy_vec2(raw), bounds));
        let ent = spawn_alien_entity(commands, alien_type, spawn_pos, next_id, rng);
        commands.entity(ent).insert((
            StrongholdGarrisonMember { sector },
            SquadMember { squad_id },
        ));
    }
}

/// Processes `[M]` Counter-Offensive Replay Siege requests and `[DEV]` WarpToStronghold triggers.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_conquest_commands_system(
    mut commands: Commands,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut conquest_state: ResMut<ConquestState>,
    mut replay_msgs: MessageReader<LaunchReplaySiegeMessage>,
    mut dev_msgs: MessageReader<DevCommandMessage>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    cores_q: Query<(Entity, &StrongholdCore, &Health)>,
    pylons_q: Query<(Entity, &StrongholdShieldPylon), Without<StrongholdCore>>,
    turrets_q: Query<
        (Entity, &AlienDefenseTurret),
        (Without<StrongholdCore>, Without<StrongholdShieldPylon>),
    >,
    garrison_q: Query<
        (Entity, &StrongholdGarrisonMember),
        (
            Without<StrongholdCore>,
            Without<StrongholdShieldPylon>,
            Without<AlienDefenseTurret>,
        ),
    >,
    mut player_q: Query<(&mut Position2D, &mut Transform), With<Player>>,
    mut wing_q: Query<
        (&FleetUnit, &mut Position2D, &mut Transform),
        (Without<Player>, Without<StrongholdCore>),
    >,
) {
    let mut launched_replay_sectors: Vec<SectorId> = Vec::new();
    for msg in replay_msgs.read() {
        if !sector_is_conquerable(msg.sector)
            || !conquest_state.is_liberated(msg.sector)
            || launched_replay_sectors.contains(&msg.sector)
        {
            continue;
        }
        let already_live_core = cores_q
            .iter()
            .any(|(_, c, hp)| c.sector == msg.sector && !is_destroyed(hp.current));
        let already_live_boss = conquest_state
            .active_stronghold_boss
            .is_some_and(|b| b.sector == msg.sector);
        if already_live_core || already_live_boss {
            continue;
        }
        launched_replay_sectors.push(msg.sector);

        conquest_state.replay_siege_sector = Some(msg.sector);
        let sec_name = sector_definition(msg.sector).name;
        if active_sector.current == msg.sector {
            // Defensively clear any leftover stronghold structures/garrison so turrets can never stack.
            for (e, c, _) in &cores_q {
                if c.sector == msg.sector {
                    commands.entity(e).despawn();
                }
            }
            for (e, p) in &pylons_q {
                if p.sector == msg.sector {
                    commands.entity(e).despawn();
                }
            }
            for (e, t) in &turrets_q {
                if t.sector == msg.sector {
                    commands.entity(e).despawn();
                }
            }
            for (e, g) in &garrison_q {
                if g.sector == msg.sector {
                    commands.entity(e).despawn();
                }
            }
            spawn_sector_stronghold(&mut commands, msg.sector, true);
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Warning,
                sector: msg.sector,
                hub_id: None,
                title: format!("COUNTER-OFFENSIVE DETECTED IN {sec_name}"),
                detail: "Stronghold re-fortified for replay siege!".to_string(),
            });
        } else {
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Logistics,
                sector: msg.sector,
                hub_id: None,
                title: format!("COUNTER-OFFENSIVE ARMED IN {sec_name}"),
                detail: "Warp to the sector to engage the fortified Stronghold.".to_string(),
            });
        }
    }

    for msg in dev_msgs.read() {
        if matches!(msg, DevCommandMessage::WarpToStronghold)
            && let Some(profile) = stronghold_profile(active_sector.current)
            && let Ok((mut p_pos, mut p_tf)) = player_q.single_mut()
        {
            let core_pos = to_bevy_vec2(profile.position);
            let raw = core_pos - Vec2::new(STRONGHOLD_EXCLUSION_RADIUS + 460.0, 120.0);
            let dest = to_bevy_vec2(clamp_to_world_bounds(
                from_bevy_vec2(raw),
                config.world_bounds(),
            ));
            p_pos.0 = dest;
            p_tf.translation.x = dest.x;
            p_tf.translation.y = dest.y;
            for (idx, (_, mut f_pos, mut f_tf)) in wing_q
                .iter_mut()
                .filter(|(u, ..)| u.assignment == FleetAssignment::FlagshipWing)
                .enumerate()
            {
                let angle = (idx as f32) * 0.75;
                let f_dest = to_bevy_vec2(clamp_to_world_bounds(
                    from_bevy_vec2(dest + Vec2::new(angle.cos(), angle.sin()) * 90.0),
                    config.world_bounds(),
                ));
                f_pos.0 = f_dest;
                f_tf.translation.x = f_dest.x;
                f_tf.translation.y = f_dest.y;
            }
        }
    }
}

/// Manages Stronghold Shield Pylon orbits, barrier unlocking, garrison scramble alerts,
/// and capped garrison reinforcements (`SimSet::Ai`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn stronghold_director_system(
    mut commands: Commands,
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    spatial_index: Res<SpatialIndex>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut next_squad_id: ResMut<NextSquadId>,
    mut rng: ResMut<SimRng>,
    mut scratch: Local<StrongholdAiScratch>,
    mut barrier_msgs: MessageWriter<StrongholdBarrierBrokenMessage>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    mut core_q: Query<
        (&mut StrongholdCore, &Position2D, &Health, &Shield),
        (
            Without<StrongholdShieldPylon>,
            Without<StrongholdGarrisonMember>,
        ),
    >,
    mut pylon_q: Query<
        (
            &mut StrongholdShieldPylon,
            &mut Position2D,
            &Health,
            &Shield,
        ),
        (Without<StrongholdCore>, Without<StrongholdGarrisonMember>),
    >,
    mut garrison_q: Query<
        (&mut Alien, &StrongholdGarrisonMember, &Health),
        (Without<StrongholdCore>, Without<StrongholdShieldPylon>),
    >,
    hostile_q: Query<
        (&Combatant, &Position2D, &Health),
        (
            Without<StrongholdCore>,
            Without<StrongholdShieldPylon>,
            Without<StrongholdGarrisonMember>,
        ),
    >,
) {
    let dt = time.delta_secs();
    let bounds = config.world_bounds();

    for (mut pylon, mut pos, hp, _) in &mut pylon_q {
        if is_destroyed(hp.current) {
            continue;
        }
        let Some(prof) = stronghold_profile(pylon.sector) else {
            continue;
        };
        pylon.orbit_angle = (pylon.orbit_angle + STRONGHOLD_PYLON_ORBIT_SPEED * dt).rem_euclid(TAU);
        pos.0 = pylon.core_pos
            + Vec2::new(pylon.orbit_angle.cos(), pylon.orbit_angle.sin()) * prof.pylon_orbit_radius;
    }

    for (mut core, core_pos, core_hp, core_sh) in &mut core_q {
        if is_destroyed(core_hp.current) {
            continue;
        }
        let Some(prof) = stronghold_profile(core.sector) else {
            continue;
        };

        let mut live_pylons = 0usize;
        let mut pylon_damaged = false;
        for (pylon, _, p_hp, p_sh) in &pylon_q {
            if pylon.sector == core.sector && !is_destroyed(p_hp.current) {
                live_pylons += 1;
                if p_sh.current < p_sh.max || p_hp.current < p_hp.max {
                    pylon_damaged = true;
                }
            }
        }

        if core.barrier_active && live_pylons == 0 {
            core.barrier_active = false;
            barrier_msgs.write(StrongholdBarrierBrokenMessage {
                sector: core.sector,
                core_pos: core_pos.0,
            });
        }

        if !core.aggro_triggered {
            let core_damaged = core_sh.current < core_sh.max || core_hp.current < core_hp.max;
            let mut hostile_in_perimeter = false;
            if !core_damaged && !pylon_damaged {
                scratch.candidates.clear();
                spatial_index.query_radius(
                    core_pos.0,
                    STRONGHOLD_AGGRO_RADIUS,
                    &mut scratch.candidates,
                );
                for &cand in &scratch.candidates {
                    if let Ok((combatant, cand_pos, hp)) = hostile_q.get(cand)
                        && combatant.is_targetable
                        && !is_destroyed(hp.current)
                        && Faction::Enemy.is_hostile_to(combatant.faction)
                        && core_pos.0.distance(cand_pos.0) <= STRONGHOLD_AGGRO_RADIUS
                    {
                        hostile_in_perimeter = true;
                        break;
                    }
                }
            }

            if core_damaged || pylon_damaged || hostile_in_perimeter {
                core.aggro_triggered = true;
                core.reinforce_cooldown = prof.reinforce_cooldown_secs;
                spawn_stronghold_garrison_wave(
                    &mut commands,
                    core.sector,
                    core_pos.0,
                    bounds,
                    &mut next_alien_id,
                    &mut next_squad_id,
                    &mut rng,
                );
                alert_msgs.write(EmpireAlertMessage {
                    severity: AlertSeverity::Critical,
                    sector: core.sector,
                    hub_id: None,
                    title: format!("{} GARRISON SCRAMBLED!", prof.name),
                    detail: "Destroy all Stronghold Shield Pylons to breach the Citadel Core."
                        .to_string(),
                });
            }
        } else {
            let mut live_garrison = 0usize;
            for (mut alien, g, g_hp) in &mut garrison_q {
                if g.sector == core.sector && !is_destroyed(g_hp.current) {
                    live_garrison += 1;
                    alien.behavior = AlienBehavior::Chasing;
                }
            }

            if core.reinforce_waves_remaining > 0 {
                core.reinforce_cooldown = (core.reinforce_cooldown - dt).max(0.0);
                if core.reinforce_cooldown <= 0.0 && live_garrison <= 1 {
                    core.reinforce_waves_remaining -= 1;
                    core.reinforce_cooldown = prof.reinforce_cooldown_secs;
                    spawn_stronghold_garrison_wave(
                        &mut commands,
                        core.sector,
                        core_pos.0,
                        bounds,
                        &mut next_alien_id,
                        &mut next_squad_id,
                        &mut rng,
                    );
                }
            }
        }
    }
}

#[derive(SystemParam)]
pub struct StrongholdDestructionResources<'w> {
    progression: ResMut<'w, PlayerProgression>,
    conquest_state: ResMut<'w, ConquestState>,
    raid_state: ResMut<'w, SectorRaidState>,
    next_alien_id: ResMut<'w, NextAlienId>,
    rng: ResMut<'w, SimRng>,
}

/// Processes destroyed Stronghold Shield Pylons, Alien Defense Turrets, Citadel Cores
/// (spawning the matching Sector Boss), and Sector Boss defeats -> Sector Liberation (`SimSet::Combat`).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn stronghold_destruction_and_liberation_system(
    mut commands: Commands,
    mut res: StrongholdDestructionResources,
    mut boss_defeated_msgs: MessageReader<BossDefeatedMessage>,
    mut pylon_destroyed_msgs: MessageWriter<StrongholdPylonDestroyedMessage>,
    mut core_destroyed_msgs: MessageWriter<StrongholdCoreDestroyedMessage>,
    mut liberated_msgs: MessageWriter<SectorLiberatedMessage>,
    mut alert_msgs: MessageWriter<EmpireAlertMessage>,
    pylon_q: Query<(Entity, &StrongholdShieldPylon, &Position2D, &Health)>,
    turret_q: Query<
        (Entity, &AlienDefenseTurret, &Health),
        (Without<StrongholdShieldPylon>, Without<StrongholdCore>),
    >,
    core_q: Query<
        (Entity, &StrongholdCore, &Position2D, &Health),
        (Without<StrongholdShieldPylon>, Without<AlienDefenseTurret>),
    >,
    garrison_q: Query<
        (Entity, &StrongholdGarrisonMember),
        (
            Without<StrongholdShieldPylon>,
            Without<AlienDefenseTurret>,
            Without<StrongholdCore>,
        ),
    >,
) {
    let (mut alive_amber, mut alive_crimson) = (0u8, 0u8);
    for (_, pylon, _, hp) in &pylon_q {
        if !is_destroyed(hp.current) {
            match pylon.sector {
                SectorId::AmberBelt => alive_amber = alive_amber.saturating_add(1),
                SectorId::CrimsonRift => alive_crimson = alive_crimson.saturating_add(1),
                SectorId::FrontierBay | SectorId::DefenseGate => {}
            }
        }
    }

    for (entity, pylon, pos, hp) in &pylon_q {
        if !is_destroyed(hp.current) {
            continue;
        }
        let remaining = match pylon.sector {
            SectorId::AmberBelt => alive_amber,
            SectorId::CrimsonRift => alive_crimson,
            SectorId::FrontierBay | SectorId::DefenseGate => 0,
        };
        res.progression.credits = res.progression.credits.saturating_add(750);
        res.progression.scrap = res.progression.scrap.saturating_add(15);
        res.progression.xp = res.progression.xp.saturating_add(150);
        pylon_destroyed_msgs.write(StrongholdPylonDestroyedMessage {
            sector: pylon.sector,
            pos: pos.0,
            remaining_pylons: remaining,
        });
        commands.entity(entity).despawn();
    }

    for (entity, _, hp) in &turret_q {
        if !is_destroyed(hp.current) {
            continue;
        }
        res.progression.credits = res
            .progression
            .credits
            .saturating_add(ALIEN_TURRET_CREDIT_REWARD);
        res.progression.scrap = res
            .progression
            .scrap
            .saturating_add(ALIEN_TURRET_SCRAP_REWARD);
        res.progression.xp = res.progression.xp.saturating_add(ALIEN_TURRET_XP_REWARD);
        commands.entity(entity).despawn();
    }

    for (entity, core, core_pos, hp) in &core_q {
        if !is_destroyed(hp.current) {
            continue;
        }
        if let Some(prof) = stronghold_profile(core.sector) {
            super::boss::spawn_boss_entity(
                &mut commands,
                prof.boss_profile,
                core_pos.0,
                &mut res.next_alien_id,
                &mut res.rng,
            );
            res.conquest_state.active_stronghold_boss = Some(ActiveStrongholdBoss {
                sector: core.sector,
                boss_id: res.next_alien_id.0,
                is_replay: core.is_replay,
            });
            core_destroyed_msgs.write(StrongholdCoreDestroyedMessage {
                sector: core.sector,
                core_pos: core_pos.0,
                boss_profile: prof.boss_profile,
            });
            let boss_name = boss_profile(prof.boss_profile).name;
            alert_msgs.write(EmpireAlertMessage {
                severity: AlertSeverity::Critical,
                sector: core.sector,
                hub_id: None,
                title: format!("{} BREACHED — {} EMERGING!", prof.name, boss_name),
                detail: format!(
                    "Defeat {boss_name} to liberate {}!",
                    sector_definition(core.sector).name
                ),
            });
        }
        commands.entity(entity).despawn();
    }

    for msg in boss_defeated_msgs.read() {
        let Some(active_boss) = res.conquest_state.active_stronghold_boss else {
            continue;
        };
        if msg.boss_id != active_boss.boss_id {
            continue;
        }

        res.conquest_state.active_stronghold_boss = None;
        let sector = active_boss.sector;

        // Despawn all surviving hostile perimeter turrets, pylons, cores, and garrison for this sector.
        for (e, t, _) in &turret_q {
            if t.sector == sector {
                commands.entity(e).despawn();
            }
        }
        for (e, p, _, _) in &pylon_q {
            if p.sector == sector {
                commands.entity(e).despawn();
            }
        }
        for (e, c, _, _) in &core_q {
            if c.sector == sector {
                commands.entity(e).despawn();
            }
        }
        for (e, g) in &garrison_q {
            if g.sector == sector {
                commands.entity(e).despawn();
            }
        }

        let is_replay = active_boss.is_replay;
        let is_first_liberation = if is_replay {
            res.conquest_state.replay_siege_sector = None;
            false
        } else {
            res.conquest_state.mark_liberated(sector)
        };

        let (credits, scrap, ore) = stronghold_payout(sector, is_replay);
        res.progression.credits = res.progression.credits.saturating_add(credits);
        res.progression.scrap = res.progression.scrap.saturating_add(scrap);
        res.progression.ore = res.progression.ore.saturating_add(ore);

        res.raid_state.sectors.remove(&sector);
        if res.raid_state.active_raid_sector == Some(sector) {
            res.raid_state.active_raid_sector = None;
        }
        res.raid_state
            .offscreen_raids
            .retain(|r| r.sector != sector);

        liberated_msgs.write(SectorLiberatedMessage {
            sector,
            boss_profile: msg.profile,
            is_first_liberation,
            is_replay,
            credits,
            scrap,
            ore,
        });

        let sec_name = sector_definition(sector).name;
        let detail = if is_replay {
            format!("Counter-Offensive repelled! +{credits} C / +{scrap} Scrap / +{ore} Ore")
        } else {
            let extra = if sector == SectorId::CrimsonRift {
                ", +15% Flagship DMG"
            } else {
                ""
            };
            format!(
                "+50 Supply Cap, Raids Suppressed, +25% Ore{extra}. Payout: +{credits} C / +{scrap} Scrap / +{ore} Ore"
            )
        };
        alert_msgs.write(EmpireAlertMessage {
            severity: AlertSeverity::Logistics,
            sector,
            hub_id: None,
            title: if is_replay {
                format!("{sec_name} COUNTER-OFFENSIVE CLEARED!")
            } else {
                format!("{sec_name} LIBERATED!")
            },
            detail,
        });
    }
}
