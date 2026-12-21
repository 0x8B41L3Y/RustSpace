//! Stronghold Shield Pylon, Alien Defense Turret, Citadel Core destruction,
//! Sector Boss finale spawning, and Sector Liberation rewards (`SimSet::Combat`).

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::boss::boss_profile;
use domain::combat::is_destroyed;
use domain::empire::AlertSeverity;
use domain::sector::{SectorId, sector_definition};
use domain::stronghold::{stronghold_payout, stronghold_profile};

use crate::components::{
    AlienDefenseTurret, Health, Position2D, StrongholdCore, StrongholdGarrisonMember,
    StrongholdShieldPylon,
};
use crate::messages::{
    BossDefeatedMessage, EmpireAlertMessage, SectorLiberatedMessage,
    StrongholdCoreDestroyedMessage, StrongholdPylonDestroyedMessage,
};
use crate::resources::{
    ActiveStrongholdBoss, ConquestState, NextAlienId, PlayerProgression, SectorRaidState, SimRng,
};

const ALIEN_TURRET_CREDIT_REWARD: u32 = 180;
const ALIEN_TURRET_SCRAP_REWARD: u32 = 5;
const ALIEN_TURRET_XP_REWARD: u32 = 35;

#[derive(SystemParam)]
pub struct StrongholdDestructionResources<'w> {
    progression: ResMut<'w, PlayerProgression>,
    conquest_state: ResMut<'w, ConquestState>,
    raid_state: ResMut<'w, SectorRaidState>,
    next_alien_id: ResMut<'w, NextAlienId>,
    rng: ResMut<'w, SimRng>,
}

#[derive(SystemParam)]
pub struct StrongholdDestructionMessages<'w, 's> {
    boss_defeated_msgs: MessageReader<'w, 's, BossDefeatedMessage>,
    pylon_destroyed_msgs: MessageWriter<'w, StrongholdPylonDestroyedMessage>,
    core_destroyed_msgs: MessageWriter<'w, StrongholdCoreDestroyedMessage>,
    liberated_msgs: MessageWriter<'w, SectorLiberatedMessage>,
    alert_msgs: MessageWriter<'w, EmpireAlertMessage>,
}

type StrongholdPylonDestructQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static StrongholdShieldPylon,
        &'static Position2D,
        &'static Health,
    ),
>;
type StrongholdTurretDestructQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static AlienDefenseTurret, &'static Health),
    (Without<StrongholdShieldPylon>, Without<StrongholdCore>),
>;
type StrongholdCoreDestructQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static StrongholdCore,
        &'static Position2D,
        &'static Health,
    ),
    (Without<StrongholdShieldPylon>, Without<AlienDefenseTurret>),
>;
type StrongholdGarrisonDestructFilter = (
    Without<StrongholdShieldPylon>,
    Without<AlienDefenseTurret>,
    Without<StrongholdCore>,
);

#[derive(SystemParam)]
pub struct StrongholdDestructionQueries<'w, 's> {
    pylon_q: StrongholdPylonDestructQuery<'w, 's>,
    turret_q: StrongholdTurretDestructQuery<'w, 's>,
    core_q: StrongholdCoreDestructQuery<'w, 's>,
    garrison_q: Query<
        'w,
        's,
        (Entity, &'static StrongholdGarrisonMember),
        StrongholdGarrisonDestructFilter,
    >,
}

/// Processes destroyed Stronghold Shield Pylons, Alien Defense Turrets, Citadel Cores
/// (spawning the matching Sector Boss), and Sector Boss defeats -> Sector Liberation (`SimSet::Combat`).
pub fn stronghold_destruction_and_liberation_system(
    mut commands: Commands,
    mut res: StrongholdDestructionResources,
    mut msgs: StrongholdDestructionMessages,
    q: StrongholdDestructionQueries,
) {
    let pylon_q = &q.pylon_q;
    let turret_q = &q.turret_q;
    let core_q = &q.core_q;
    let garrison_q = &q.garrison_q;

    let (mut alive_amber, mut alive_crimson) = (0u8, 0u8);
    for (_, pylon, _, hp) in pylon_q {
        if !is_destroyed(hp.current) {
            match pylon.sector {
                SectorId::AmberBelt => alive_amber = alive_amber.saturating_add(1),
                SectorId::CrimsonRift => alive_crimson = alive_crimson.saturating_add(1),
                SectorId::FrontierBay | SectorId::DefenseGate => {}
            }
        }
    }

    for (entity, pylon, pos, hp) in pylon_q {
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
        msgs.pylon_destroyed_msgs
            .write(StrongholdPylonDestroyedMessage {
                sector: pylon.sector,
                pos: pos.0,
                remaining_pylons: remaining,
            });
        commands.entity(entity).despawn();
    }

    for (entity, _, hp) in turret_q {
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

    for (entity, core, core_pos, hp) in core_q {
        if !is_destroyed(hp.current) {
            continue;
        }
        if let Some(prof) = stronghold_profile(core.sector) {
            super::super::boss::spawn_boss_entity(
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
            msgs.core_destroyed_msgs
                .write(StrongholdCoreDestroyedMessage {
                    sector: core.sector,
                    core_pos: core_pos.0,
                    boss_profile: prof.boss_profile,
                });
            let boss_name = boss_profile(prof.boss_profile).name;
            msgs.alert_msgs.write(EmpireAlertMessage {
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

    for msg in msgs.boss_defeated_msgs.read() {
        let Some(active_boss) = res.conquest_state.active_stronghold_boss else {
            continue;
        };
        if msg.boss_id != active_boss.boss_id {
            continue;
        }

        res.conquest_state.active_stronghold_boss = None;
        let sector = active_boss.sector;

        // Despawn all surviving hostile perimeter turrets, pylons, cores, and garrison for this sector.
        for (e, t, _) in turret_q {
            if t.sector == sector {
                commands.entity(e).despawn();
            }
        }
        for (e, p, _, _) in pylon_q {
            if p.sector == sector {
                commands.entity(e).despawn();
            }
        }
        for (e, c, _, _) in core_q {
            if c.sector == sector {
                commands.entity(e).despawn();
            }
        }
        for (e, g) in garrison_q {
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

        msgs.liberated_msgs.write(SectorLiberatedMessage {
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
        msgs.alert_msgs.write(EmpireAlertMessage {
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
