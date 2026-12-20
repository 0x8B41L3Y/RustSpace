//! Alien Chill/Corrode status-effect ticking, pruning, and status-driven damage.

use bevy::prelude::*;
use domain::boss::clamp_boss_phase_hp;
use domain::combat::{distribute_damage, is_destroyed};
use domain::config::SHIELD_DAMAGE_RATIO;
use domain::models::LaserAmmoType;
use domain::status_effects::{
    StatusEffectKind, calculate_corrosion_tick_damage, prune_expired_effects,
};

use crate::components::{
    Alien, AlienDefenseTurret, Boss, BossShieldPylon, CombatDamageTimer, Health, Position2D,
    Shield, StatusEffects, StrongholdCore, StrongholdShieldPylon,
};
use crate::messages::AlienHitMessage;

#[allow(clippy::type_complexity)]
type StatusEffectsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Position2D,
        &'static mut Health,
        &'static mut Shield,
        &'static mut StatusEffects,
        Option<&'static mut CombatDamageTimer>,
        Option<&'static Alien>,
        Option<&'static Boss>,
        Option<&'static BossShieldPylon>,
        (
            Option<&'static StrongholdCore>,
            Option<&'static StrongholdShieldPylon>,
            Option<&'static AlienDefenseTurret>,
        ),
    ),
>;

/// Ticks status effects (`Chill`, `Corrode`) across aliens, bosses, shield pylons, and stronghold
/// structures, pruning expired effects and applying 1.0s Acid DoT ticks (respecting Boss/Core
/// invulnerability and Boss phase burst clamping).
pub fn tick_status_effects_system(
    time: Res<Time<Fixed>>,
    mut alien_hit_messages: MessageWriter<AlienHitMessage>,
    mut entities_q: StatusEffectsQuery,
) {
    let dt = time.delta_secs();
    let dt_ms = dt * 1000.0;

    for (
        entity,
        pos,
        mut health,
        mut shield,
        mut status,
        mut dmg_timer,
        alien,
        boss,
        pylon,
        (sh_core, sh_pylon, sh_turret),
    ) in &mut entities_q
    {
        if status.active.is_empty() || is_destroyed(health.current) {
            status.corrosion_tick_timer = 0.0;
            continue;
        }

        let invulnerable = boss.is_some_and(Boss::is_invulnerable)
            || sh_core.is_some_and(StrongholdCore::is_invulnerable);
        let has_corrode = status
            .active
            .iter()
            .any(|e| e.kind == StatusEffectKind::Corrode && e.remaining_ms > 0.0);

        if has_corrode && !invulnerable {
            status.corrosion_tick_timer += dt;
            if status.corrosion_tick_timer >= 1.0 {
                status.corrosion_tick_timer -= 1.0;
                let dot = calculate_corrosion_tick_damage(&status.active, 1.0);
                if dot > 0.0 {
                    let dmg =
                        distribute_damage(dot, shield.current, health.current, SHIELD_DAMAGE_RATIO);
                    let final_hp = if let Some(b) = boss {
                        clamp_boss_phase_hp(
                            dmg.remaining_hp,
                            health.max,
                            b.phase,
                            b.lockdown_completed,
                        )
                    } else {
                        dmg.remaining_hp
                    };
                    let hp_delta = (health.current - final_hp).max(0.0);
                    shield.current = dmg.remaining_shield;
                    health.current = final_hp;

                    if (dmg.shield_damage > 0.0 || hp_delta > 0.0)
                        && let Some(ref mut timer) = dmg_timer
                    {
                        timer.secs_since_damage = 0.0;
                    }

                    let hit_id = alien
                        .map(|a| a.id)
                        .or_else(|| boss.map(|b| b.id))
                        .or_else(|| pylon.map(|_| entity.to_bits()))
                        .or_else(|| sh_core.map(|_| entity.to_bits()))
                        .or_else(|| sh_pylon.map(|_| entity.to_bits()))
                        .or_else(|| sh_turret.map(|_| entity.to_bits()));

                    if let Some(alien_id) = hit_id {
                        alien_hit_messages.write(AlienHitMessage {
                            alien_entity: entity,
                            alien_id,
                            position: pos.0,
                            hit_origin: None,
                            damage: dmg.shield_damage + hp_delta,
                            shield_damage: dmg.shield_damage,
                            hp_damage: hp_delta,
                            ammo_type: LaserAmmoType::Acid,
                        });
                    }
                }
            }
        } else {
            status.corrosion_tick_timer = 0.0;
        }

        prune_expired_effects(&mut status.active, dt_ms);
    }
}
