//! Headless integration tests for Pilot-mode minimap click-to-navigate flagship autopilot.

mod common;

use bevy::prelude::*;
use domain::movement::AUTOPILOT_ARRIVAL_RADIUS;
use domain::sector::SectorId;
use sim::{Health, Player, PlayerInput, Position2D, ResetProgressMessage, SimPaused, WorldConfig};

use common::{build_headless_sim_app, step_ticks, warp_to_sector};

fn player_pos(app: &mut App) -> Vec2 {
    app.world_mut()
        .query_filtered::<&Position2D, With<Player>>()
        .single(app.world())
        .expect("player must exist")
        .0
}

#[test]
fn autopilot_navigates_to_target_and_clears_within_arrival_radius() {
    let mut app = build_headless_sim_app(101);
    let start = player_pos(&mut app);
    let target = start + Vec2::new(260.0, 120.0);

    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_target = Some(target);

    // Step 10 ticks: flagship should move steadily toward target and still have waypoint active.
    step_ticks(&mut app, 10);
    let mid = player_pos(&mut app);
    assert!(
        mid.distance(target) < start.distance(target) - 20.0,
        "flagship should advance toward autopilot target (start={start:?}, mid={mid:?})"
    );
    assert_eq!(
        app.world().resource::<PlayerInput>().autopilot_target,
        Some(target)
    );

    // While paused or suspended (Tactical Command mode), flagship must not advance.
    app.world_mut().resource_mut::<SimPaused>().0 = true;
    step_ticks(&mut app, 10);
    assert_eq!(player_pos(&mut app), mid);
    app.world_mut().resource_mut::<SimPaused>().0 = false;

    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_suspended = true;
    step_ticks(&mut app, 10);
    assert_eq!(player_pos(&mut app), mid);
    assert_eq!(
        app.world().resource::<PlayerInput>().autopilot_target,
        Some(target)
    );
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_suspended = false;

    // Step until arrival (260x120 ≈ 286px at ~5.5px/tick ≈ 52 ticks; give generous budget).
    step_ticks(&mut app, 120);
    let arrived = player_pos(&mut app);
    assert!(
        arrived.distance(target) <= AUTOPILOT_ARRIVAL_RADIUS + 0.1,
        "flagship should stop within {AUTOPILOT_ARRIVAL_RADIUS}px of target (dist={})",
        arrived.distance(target)
    );
    assert_eq!(app.world().resource::<PlayerInput>().autopilot_target, None);
}

#[test]
fn manual_wasd_and_dash_immediately_cancel_autopilot() {
    let mut app = build_headless_sim_app(202);
    let start = player_pos(&mut app);
    let target = start + Vec2::new(600.0, 0.0);

    // 1. WASD override cancels autopilot and obeys manual axis.
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_target = Some(target);
    step_ticks(&mut app, 5);
    assert!(
        app.world()
            .resource::<PlayerInput>()
            .autopilot_target
            .is_some()
    );

    let before_wasd = player_pos(&mut app);
    app.world_mut().resource_mut::<PlayerInput>().move_axis = Vec2::new(0.0, -1.0);
    step_ticks(&mut app, 3);
    app.world_mut().resource_mut::<PlayerInput>().move_axis = Vec2::ZERO;

    assert_eq!(app.world().resource::<PlayerInput>().autopilot_target, None);
    let after_wasd = player_pos(&mut app);
    assert!(
        after_wasd.y < before_wasd.y,
        "manual downward WASD input must move ship down immediately"
    );

    // 2. Micro-Warp Dash override cancels autopilot immediately.
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_target = Some(after_wasd + Vec2::new(800.0, 0.0));
    step_ticks(&mut app, 2);
    assert!(
        app.world()
            .resource::<PlayerInput>()
            .autopilot_target
            .is_some()
    );

    app.world_mut().resource_mut::<PlayerInput>().dash_pressed = true;
    step_ticks(&mut app, 2);
    assert_eq!(app.world().resource::<PlayerInput>().autopilot_target, None);
}

#[test]
fn autopilot_clamps_out_of_bounds_and_clears_on_warp_respawn_and_reset() {
    let mut app = build_headless_sim_app(303);
    let bounds = app.world().resource::<WorldConfig>().world_bounds();

    // 1. Out-of-bounds target clamps strictly to active sector bounds.
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_target = Some(Vec2::new(bounds.max_x + 2500.0, bounds.min_y - 1200.0));
    step_ticks(&mut app, 2);
    let clamped = app
        .world()
        .resource::<PlayerInput>()
        .autopilot_target
        .expect("clamped waypoint should remain active while en route");
    assert_eq!(clamped, Vec2::new(bounds.max_x, bounds.min_y));

    // 2. Sector warp clears active autopilot waypoint.
    warp_to_sector(&mut app, SectorId::AmberBelt);
    assert_eq!(app.world().resource::<PlayerInput>().autopilot_target, None);

    // 3. Player death & respawn clears active autopilot waypoint.
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_target = Some(Vec2::new(2000.0, 1500.0));
    {
        let mut q = app
            .world_mut()
            .query_filtered::<&mut Health, With<Player>>();
        q.single_mut(app.world_mut()).expect("player hp").current = 0.0;
    }
    step_ticks(&mut app, 2);
    assert_eq!(app.world().resource::<PlayerInput>().autopilot_target, None);

    // 4. Progress reset clears active autopilot waypoint.
    app.world_mut()
        .resource_mut::<PlayerInput>()
        .autopilot_target = Some(Vec2::new(1500.0, 900.0));
    app.world_mut().write_message(ResetProgressMessage);
    step_ticks(&mut app, 2);
    assert_eq!(app.world().resource::<PlayerInput>().autopilot_target, None);
}
