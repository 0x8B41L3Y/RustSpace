//! Headless coverage tests for previously untested command messages and destruction systems:
//! - Commands: `DismissFleetUnitMessage`, `SellTurretMessage`, `RecallGarrisonToWingMessage`,
//!   `AssignUnitsToSweepMessage`, `ToggleSectorAutoReinforceMessage`, `RepairStructureMessage`
//! - Destruction systems: `defense_turret_destruction_system`, `outpost_destruction_system`,
//!   `mining_bot_destruction_system`.

use bevy::prelude::*;
use domain::defense::{TurretKind, WARP_CORE_POSITION, turret_sell_refund};
use domain::fleet::{FleetAssignment, FleetUnitKind, dismiss_credit_refund};
use domain::industry::{
    FactoryKind, MINING_HUB_CREDIT_COST, MINING_HUB_SCRAP_COST, StructureKind,
    calculate_structure_repair_cost, sector_asteroid_nodes,
};
use domain::sector::SectorId;
use sim::{
    AssignFleetToGarrisonMessage, AssignUnitsToSweepMessage, DefenseTurret,
    DismissFleetUnitMessage, FleetUnit, Health, MiningBot, MiningHub, OutpostFactory,
    OutpostStructureDestroyedMessage, PlaceOutpostStructureMessage, PlaceTurretMessage,
    PlayerLoadout, PlayerProgression, RecallGarrisonToWingMessage, RecruitFleetUnitMessage,
    RepairStructureMessage, SectorRegistry, SellTurretMessage, ToggleSectorAutoReinforceMessage,
};

use crate::common::{build_headless_sim_app, clear_all_aliens, step_ticks, warp_to_sector};

#[test]
fn dismiss_fleet_unit_refunds_credits_despawns_and_frees_capacity() {
    let mut app = build_headless_sim_app(0xC0AE_0001);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    // DartMk1 has 4 CMD cap -> recruit 4 Vanguards to saturate cap.
    for _ in 0..4 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let unit_id = {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let units: Vec<u64> = fq.iter(app.world()).map(|u| u.id).collect();
        assert_eq!(units.len(), 4);
        units[0]
    };

    let credits_before = app.world().resource::<PlayerProgression>().credits;
    app.world_mut()
        .write_message(DismissFleetUnitMessage { unit_id });
    step_ticks(&mut app, 2);

    let expected_refund = dismiss_credit_refund(FleetUnitKind::VanguardInterceptor);
    assert_eq!(
        app.world().resource::<PlayerProgression>().credits,
        credits_before + expected_refund,
        "DismissFleetUnitMessage must refund exact domain credit amount"
    );
    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        assert_eq!(fq.iter(app.world()).count(), 3);
        assert!(fq.iter(app.world()).all(|u| u.id != unit_id));
    }

    // Freed CMD slot allows recruiting another Vanguard cleanly.
    app.world_mut().write_message(RecruitFleetUnitMessage {
        kind: FleetUnitKind::VanguardInterceptor,
    });
    step_ticks(&mut app, 2);
    assert_eq!(
        app.world_mut()
            .query::<&FleetUnit>()
            .iter(app.world())
            .count(),
        4
    );
}

#[test]
fn sell_turret_message_despawns_defense_turret_and_refunds_resources() {
    let mut app = build_headless_sim_app(0xC0AE_0002);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    warp_to_sector(&mut app, SectorId::DefenseGate);
    let turret_pos = Vec2::new(WARP_CORE_POSITION.x + 240.0, WARP_CORE_POSITION.y);
    app.world_mut().write_message(PlaceTurretMessage {
        kind: TurretKind::FlakBattery,
        position: turret_pos,
    });
    step_ticks(&mut app, 2);

    let turret_entity = {
        let mut tq = app
            .world_mut()
            .query_filtered::<Entity, With<DefenseTurret>>();
        tq.single(app.world()).expect("FlakBattery must spawn")
    };
    let credits_before = app.world().resource::<PlayerProgression>().credits;
    let scrap_before = app.world().resource::<PlayerProgression>().scrap;

    app.world_mut().write_message(SellTurretMessage {
        entity: turret_entity,
    });
    step_ticks(&mut app, 2);

    let (c_ref, s_ref) = turret_sell_refund(TurretKind::FlakBattery);
    let prog = *app.world().resource::<PlayerProgression>();
    assert_eq!(prog.credits, credits_before + c_ref);
    assert_eq!(prog.scrap, scrap_before + s_ref);
    assert_eq!(
        app.world_mut()
            .query::<&DefenseTurret>()
            .iter(app.world())
            .count(),
        0,
        "SellTurretMessage must despawn sold DefenseTurret"
    );
}

#[test]
fn recall_garrison_to_wing_respects_flagship_command_capacity() {
    let mut app = build_headless_sim_app(0xC0AE_0003);
    clear_all_aliens(&mut app);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 300_000;
        prog.scrap = 600;
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let hub_id = {
        let mut hq = app.world_mut().query::<&MiningHub>();
        hq.single(app.world()).unwrap().structure_id
    };

    // Recruit 3 Vanguards and move them into the hub garrison, then recruit 2 more into FlagshipWing (2/4 CMD used).
    for _ in 0..3 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);
    let garrison_ids: Vec<u64> = {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        fq.iter(app.world()).map(|u| u.id).collect()
    };
    app.world_mut().write_message(AssignFleetToGarrisonMessage {
        unit_ids: garrison_ids.clone(),
        hub_id,
    });
    step_ticks(&mut app, 2);

    for _ in 0..2 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    // Attempt to recall all 3 garrison units -> DartMk1 CMD cap is 4, so exactly 2 recall and 1 stays garrisoned.
    let max_cmd = app.world().resource::<PlayerLoadout>().command_capacity();
    assert_eq!(max_cmd, 4);

    app.world_mut().write_message(RecallGarrisonToWingMessage {
        unit_ids: garrison_ids,
    });
    step_ticks(&mut app, 2);

    let mut fq = app.world_mut().query::<&FleetUnit>();
    let wing_count = fq
        .iter(app.world())
        .filter(|u| u.assignment == FleetAssignment::FlagshipWing)
        .count();
    let remaining_garrison = fq
        .iter(app.world())
        .filter(|u| matches!(u.assignment, FleetAssignment::Garrison { .. }))
        .count();
    assert_eq!(
        wing_count, 4,
        "Recall must stop cleanly at flagship CMD cap"
    );
    assert_eq!(
        remaining_garrison, 1,
        "Overflow garrison unit must remain stationed at hub"
    );
}

#[test]
fn assign_units_to_sweep_and_toggle_auto_reinforce_update_sector_registry() {
    let mut app = build_headless_sim_app(0xC0AE_0004);
    clear_all_aliens(&mut app);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    for _ in 0..2 {
        app.world_mut().write_message(RecruitFleetUnitMessage {
            kind: FleetUnitKind::VanguardInterceptor,
        });
    }
    step_ticks(&mut app, 2);

    let unit_ids: Vec<u64> = {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        fq.iter(app.world()).map(|u| u.id).collect()
    };
    assert_eq!(unit_ids.len(), 2);

    app.world_mut().write_message(AssignUnitsToSweepMessage {
        unit_ids,
        auto_reinforce: true,
    });
    step_ticks(&mut app, 2);

    {
        let mut fq = app.world_mut().query::<&FleetUnit>();
        let sweep_count = fq
            .iter(app.world())
            .filter(|u| {
                u.assignment
                    == FleetAssignment::SectorSweep {
                        sector: SectorId::FrontierBay,
                    }
            })
            .count();
        assert_eq!(sweep_count, 2);

        let entry = app
            .world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::FrontierBay)
            .expect("FrontierBay sweep order must exist");
        assert!(entry.sweep_order.enabled);
        assert!(entry.sweep_order.auto_reinforce);
        assert_eq!(entry.sweep_order.target_vanguards, 2);
    }

    // Toggle auto_reinforce OFF -> ON cleanly via ToggleSectorAutoReinforceMessage.
    app.world_mut()
        .write_message(ToggleSectorAutoReinforceMessage {
            sector: SectorId::FrontierBay,
            auto_reinforce: false,
        });
    step_ticks(&mut app, 2);
    assert!(
        !app.world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::FrontierBay)
            .unwrap()
            .sweep_order
            .auto_reinforce
    );

    app.world_mut()
        .write_message(ToggleSectorAutoReinforceMessage {
            sector: SectorId::FrontierBay,
            auto_reinforce: true,
        });
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::FrontierBay)
            .unwrap()
            .sweep_order
            .auto_reinforce
    );
}

#[test]
fn repair_structure_message_deducts_cost_and_restores_hub_hp() {
    let mut app = build_headless_sim_app(0xC0AE_0005);
    clear_all_aliens(&mut app);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 200_000;
        prog.scrap = 400;
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);

    let (hub_id, expected_credits, expected_scrap) = {
        let mut hq = app.world_mut().query::<(&MiningHub, &mut Health)>();
        let (hub, mut hp) = hq.single_mut(app.world_mut()).unwrap();
        hp.current = hp.max * 0.40;
        let (c, s) = calculate_structure_repair_cost(
            hp.current,
            hp.max,
            MINING_HUB_CREDIT_COST,
            MINING_HUB_SCRAP_COST,
        );
        (hub.structure_id, c, s)
    };
    assert!(expected_credits > 0);

    let credits_before = app.world().resource::<PlayerProgression>().credits;
    let scrap_before = app.world().resource::<PlayerProgression>().scrap;

    app.world_mut().write_message(RepairStructureMessage {
        structure_id: hub_id,
    });
    step_ticks(&mut app, 2);

    let prog = *app.world().resource::<PlayerProgression>();
    assert_eq!(prog.credits, credits_before - expected_credits);
    assert_eq!(prog.scrap, scrap_before - expected_scrap);
    let mut hq = app.world_mut().query::<(&MiningHub, &Health)>();
    let (_, hp) = hq.single(app.world()).unwrap();
    assert!((hp.current - hp.max).abs() < 1e-3);
}

#[test]
fn turret_outpost_and_mining_bot_destruction_systems_despawn_and_clean_persistence() {
    let mut app = build_headless_sim_app(0xC0AE_0006);
    clear_all_aliens(&mut app);
    {
        let mut prog = app.world_mut().resource_mut::<PlayerProgression>();
        prog.credits = 300_000;
        prog.scrap = 600;
        prog.ore = 400;
    }

    let asteroid = sector_asteroid_nodes(SectorId::FrontierBay)[0].position;
    let hub_pos = Vec2::new(asteroid.x + 140.0, asteroid.y);
    let factory_pos = Vec2::new(hub_pos.x + 150.0, hub_pos.y);
    let turret_pos = Vec2::new(hub_pos.x - 150.0, hub_pos.y);

    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::MiningHub,
        position: hub_pos,
    });
    step_ticks(&mut app, 2);
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Factory(FactoryKind::ScrapSmelter),
        position: factory_pos,
    });
    app.world_mut().write_message(PlaceOutpostStructureMessage {
        kind: StructureKind::Turret(TurretKind::FlakBattery),
        position: turret_pos,
    });
    step_ticks(&mut app, 2);

    // 1. MiningBot lethal damage -> despawns cleanly via `mining_bot_destruction_system`.
    let bot_entity = {
        let mut bq = app.world_mut().query_filtered::<Entity, With<MiningBot>>();
        bq.iter(app.world())
            .next()
            .expect("MiningHub must spawn at least one MiningBot")
    };
    app.world_mut()
        .get_mut::<Health>(bot_entity)
        .unwrap()
        .current = 0.0;
    step_ticks(&mut app, 2);
    assert!(
        app.world().get::<MiningBot>(bot_entity).is_none(),
        "Destroyed MiningBot must despawn cleanly"
    );

    // 2. DefenseTurret lethal damage -> despawns, emits OutpostStructureDestroyedMessage, removes from SectorRegistry.
    let (turret_entity, turret_id) = {
        let mut tq = app.world_mut().query::<(Entity, &DefenseTurret)>();
        let (e, t) = tq.single(app.world()).unwrap();
        (e, t.structure_id)
    };
    let mut destroyed_cursor = app
        .world()
        .resource::<Messages<OutpostStructureDestroyedMessage>>()
        .get_cursor();
    app.world_mut()
        .get_mut::<Health>(turret_entity)
        .unwrap()
        .current = 0.0;
    step_ticks(&mut app, 1);

    let turret_msgs: Vec<_> = destroyed_cursor
        .read(
            app.world()
                .resource::<Messages<OutpostStructureDestroyedMessage>>(),
        )
        .copied()
        .collect();
    assert!(
        turret_msgs
            .iter()
            .any(|m| m.kind == StructureKind::Turret(TurretKind::FlakBattery)),
        "defense_turret_destruction_system must emit OutpostStructureDestroyedMessage"
    );
    assert!(app.world().get::<DefenseTurret>(turret_entity).is_none());
    assert!(
        app.world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::FrontierBay)
            .is_none_or(|s| s.structures.iter().all(|st| st.structure_id != turret_id))
    );

    // 3. MiningHub + OutpostFactory lethal damage -> `outpost_destruction_system` despawns, emits messages, cleans SectorRegistry.
    let (hub_entity, hub_id) = {
        let mut hq = app.world_mut().query::<(Entity, &MiningHub)>();
        let (e, h) = hq.single(app.world()).unwrap();
        (e, h.structure_id)
    };
    let (fac_entity, fac_id) = {
        let mut fq = app.world_mut().query::<(Entity, &OutpostFactory)>();
        let (e, f) = fq.single(app.world()).unwrap();
        (e, f.structure_id)
    };
    app.world_mut()
        .get_mut::<Health>(hub_entity)
        .unwrap()
        .current = 0.0;
    app.world_mut()
        .get_mut::<Health>(fac_entity)
        .unwrap()
        .current = 0.0;
    step_ticks(&mut app, 1);

    let outpost_msgs: Vec<_> = destroyed_cursor
        .read(
            app.world()
                .resource::<Messages<OutpostStructureDestroyedMessage>>(),
        )
        .copied()
        .collect();
    assert!(
        outpost_msgs
            .iter()
            .any(|m| m.kind == StructureKind::MiningHub)
    );
    assert!(
        outpost_msgs
            .iter()
            .any(|m| m.kind == StructureKind::Factory(FactoryKind::ScrapSmelter))
    );
    assert!(app.world().get::<MiningHub>(hub_entity).is_none());
    assert!(app.world().get::<OutpostFactory>(fac_entity).is_none());
    assert!(
        app.world()
            .resource::<SectorRegistry>()
            .sectors
            .get(&SectorId::FrontierBay)
            .is_none_or(|s| s
                .structures
                .iter()
                .all(|st| st.structure_id != hub_id && st.structure_id != fac_id))
    );
}
