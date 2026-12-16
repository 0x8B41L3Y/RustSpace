//! Out-of-combat shield regeneration and allied fleet hull repair.

use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::repair::{
    ENTITY_SHIELD_REGEN_DELAY_SECS, FLEET_HULL_REPAIR_DELAY_SECS, FLEET_HULL_REPAIR_RATE_PER_SEC,
    SHIP_SHIELD_REGEN_RATE_PER_SEC, STRUCTURE_SHIELD_REGEN_RATE_PER_SEC,
    calculate_out_of_combat_regen,
};

use crate::components::{
    Alien, CombatDamageTimer, DefenseTurret, FleetUnit, Health, MiningBot, MiningHub,
    OutpostFactory, Player, Shield, WarpCore,
};

/// Regenerates shields out-of-combat (`6.0s` delay) for all `Alien`, `FleetUnit`, `MiningBot`,
/// `MiningHub`, `OutpostFactory`, `DefenseTurret`, and `WarpCore` entities, plus
/// out-of-combat (`8.0s` delay) hull repair for allied `FleetUnit`s in `SimSet::Repair`.
#[allow(clippy::type_complexity)]
pub fn entity_shield_and_fleet_repair_system(
    time: Res<Time<Fixed>>,
    mut entities_q: Query<
        (
            &mut CombatDamageTimer,
            &mut Health,
            &mut Shield,
            Option<&Alien>,
            Option<&FleetUnit>,
            Option<&MiningBot>,
            Option<&MiningHub>,
            Option<&OutpostFactory>,
            Option<&DefenseTurret>,
            Option<&WarpCore>,
        ),
        Without<Player>,
    >,
) {
    let dt = time.delta_secs();
    for (
        mut timer,
        mut health,
        mut shield,
        alien,
        fleet_unit,
        mining_bot,
        hub,
        factory,
        turret,
        warp_core,
    ) in &mut entities_q
    {
        if is_destroyed(health.current) {
            continue;
        }
        timer.secs_since_damage += dt;

        let shield_rate = if alien.is_some() || fleet_unit.is_some() || mining_bot.is_some() {
            SHIP_SHIELD_REGEN_RATE_PER_SEC
        } else if hub.is_some() || factory.is_some() || turret.is_some() || warp_core.is_some() {
            STRUCTURE_SHIELD_REGEN_RATE_PER_SEC
        } else {
            0.0
        };

        if shield_rate > 0.0 {
            shield.current = calculate_out_of_combat_regen(
                shield.current,
                shield.max,
                timer.secs_since_damage,
                ENTITY_SHIELD_REGEN_DELAY_SECS,
                shield_rate,
                dt,
            );
        }

        if fleet_unit.is_some() {
            health.current = calculate_out_of_combat_regen(
                health.current,
                health.max,
                timer.secs_since_damage,
                FLEET_HULL_REPAIR_DELAY_SECS,
                FLEET_HULL_REPAIR_RATE_PER_SEC,
                dt,
            );
        }
    }
}
