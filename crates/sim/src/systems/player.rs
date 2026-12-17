//! Player movement, Micro-Warp Dash, aiming, and out-of-combat auto-repair systems.

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::math::{calculate_angle, distance};
use domain::movement::{
    AUTOPILOT_ARRIVAL_RADIUS, calculate_dash_endpoint, calculate_keyboard_movement,
    calculate_movement, can_use_dash, clamp_to_world_bounds, is_facing_left,
};
use domain::quests::QuestId;
use domain::repair::{apply_repair, calculate_repair_tick, should_start_repair};

use crate::components::{AimState, DashState, Health, LastHitTime, Player, Position2D, Shield};
use crate::messages::PlayerDashMessage;
use crate::resources::{PlayerInput, PlayerLoadout, WorldConfig};
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::quests::QuestTracker;

/// Handles WASD keyboard movement and Micro-Warp Dash (300px, 120ms travel, 3s cooldown).
pub fn player_movement_and_dash_system(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut input: ResMut<PlayerInput>,
    mut dash_messages: MessageWriter<PlayerDashMessage>,
    mut quest: QuestTracker,
    mut player_q: Query<(&mut Position2D, &mut DashState, &AimState), With<Player>>,
) {
    let Ok((mut pos, mut dash, aim)) = player_q.single_mut() else {
        return;
    };

    let dt = time.delta_secs();
    let now_secs = time.elapsed_secs_f64();

    if dash.is_dashing() {
        dash.active_timer = (dash.active_timer - dt).max(0.0);
        let progress = if config.dash_duration_secs > 0.0 {
            1.0 - (dash.active_timer / config.dash_duration_secs).clamp(0.0, 1.0)
        } else {
            1.0
        };
        pos.0 = dash.start.lerp(dash.end, progress);
        input.dash_pressed = false;
        input.autopilot_target = None;
        return;
    }

    if input.dash_pressed {
        input.dash_pressed = false;
        input.autopilot_target = None;
        let now_ms = (now_secs * 1000.0) as f32;
        let last_ms = (dash.last_dash_time * 1000.0) as f32;
        let cooldown_ms = config.dash_cooldown_secs * 1000.0 * loadout.dash_cooldown_mult();

        if can_use_dash(now_ms, last_ms, cooldown_ms) {
            let dir_angle = if input.move_axis.length_squared() > 1e-4 {
                input.move_axis.y.atan2(input.move_axis.x)
            } else {
                aim.angle
            };
            let end_domain = calculate_dash_endpoint(
                from_bevy_vec2(pos.0),
                dir_angle,
                config.dash_distance,
                Some(config.world_bounds()),
            );
            let start = pos.0;
            let end = to_bevy_vec2(end_domain);

            dash.last_dash_time = now_secs;
            dash.active_timer = (config.dash_duration_secs - dt).max(0.0);
            dash.start = start;
            dash.end = end;

            let progress = if config.dash_duration_secs > 0.0 {
                1.0 - (dash.active_timer / config.dash_duration_secs).clamp(0.0, 1.0)
            } else {
                1.0
            };
            pos.0 = start.lerp(end, progress);

            dash_messages.write(PlayerDashMessage { start, end });
            quest.mark_sub_step(QuestId::FlightCheck, 2);
            return;
        }
    }

    let step_speed = config.player_speed_per_60hz
        * loadout.speed_mult()
        * loadout.stats.total_speed_multiplier
        * (dt * 60.0);
    let bounds = config.world_bounds();

    if input.move_axis.length_squared() > 1e-4 {
        // Manual directional flight always overrides active autopilot immediately.
        input.autopilot_target = None;
        let move_res = calculate_keyboard_movement(
            from_bevy_vec2(pos.0),
            input.move_axis.y > 0.0,
            input.move_axis.y < 0.0,
            input.move_axis.x < 0.0,
            input.move_axis.x > 0.0,
            step_speed,
            Some(bounds),
        );
        pos.0 = to_bevy_vec2(move_res.new_pos);
    } else if !input.autopilot_suspended
        && let Some(raw_target) = input.autopilot_target
    {
        let clamped_target = clamp_to_world_bounds(from_bevy_vec2(raw_target), bounds);
        let move_res = calculate_movement(
            from_bevy_vec2(pos.0),
            clamped_target,
            step_speed,
            AUTOPILOT_ARRIVAL_RADIUS,
            Some(bounds),
        );
        if !move_res.did_move {
            input.autopilot_target = None;
        } else {
            pos.0 = to_bevy_vec2(move_res.new_pos);
            if distance(move_res.new_pos, clamped_target) <= AUTOPILOT_ARRIVAL_RADIUS {
                input.autopilot_target = None;
            } else {
                input.autopilot_target = Some(to_bevy_vec2(clamped_target));
            }
        }
    }
}

/// Computes 360° aim angle and hemisphere-flip state from player position to cursor world pos.
pub fn player_aiming_system(
    input: Res<PlayerInput>,
    mut player_q: Query<(&Position2D, &mut AimState), With<Player>>,
) {
    let Ok((pos, mut aim)) = player_q.single_mut() else {
        return;
    };

    aim.target_world = input.aim_world_pos;
    let delta = input.aim_world_pos - pos.0;
    if delta.length_squared() > 1e-4 {
        aim.angle = calculate_angle(from_bevy_vec2(pos.0), from_bevy_vec2(input.aim_world_pos));
        aim.facing_left = is_facing_left(aim.angle);
    }
}

/// Regenerates player HP and shield after `effective_regen_delay_ms` has elapsed since `LastHitTime`.
pub fn player_auto_repair_system(
    time: Res<Time<Fixed>>,
    config: Res<WorldConfig>,
    loadout: Res<PlayerLoadout>,
    mut player_q: Query<(&mut Health, &mut Shield, &LastHitTime), With<Player>>,
) {
    let Ok((mut health, mut shield, last_hit)) = player_q.single_mut() else {
        return;
    };

    if is_destroyed(health.current) {
        return;
    }

    let dt = time.delta_secs();
    let now_ms = (time.elapsed_secs_f64() * 1000.0) as f32;
    let last_hit_ms = (last_hit.0 * 1000.0) as f32;
    let delay_ms = loadout.effective_regen_delay_ms();

    let repairing = should_start_repair(
        health.current,
        health.max,
        now_ms,
        last_hit_ms,
        delay_ms,
        Some((shield.current, shield.max)),
    );
    if !repairing {
        return;
    }

    let repair_mult = loadout.repair_rate_mult();
    let tick = calculate_repair_tick(
        health.current,
        shield.current,
        health.max,
        shield.max,
        config.auto_repair_hp_per_tick * repair_mult * dt,
        config.auto_repair_shield_rate * repair_mult * dt,
        true,
    );
    let repaired = apply_repair(
        health.current,
        shield.current,
        health.max,
        shield.max,
        tick.hp_gain,
        tick.shield_gain,
    );
    health.current = repaired.new_hp;
    shield.current = repaired.new_shield;
}
