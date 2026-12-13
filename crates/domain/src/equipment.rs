//! Equipment slot validation, Reactor MW power grid checks, and stat aggregation.

use crate::config::{SHIELD_MODULATOR_COMBAT_LOCK_SECS, laser_ammo_stats, shield_modulator_def};
use crate::models::{
    CalculatedStats, InventoryItem, ItemType, LaserAmmoType, ShieldModulatorId, WeaponEmitterId,
};

/// Result of updating max shield with equipment bonuses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UpdatedShield {
    pub max_shield: f32,
    pub current_shield: f32,
}

/// Checks if `item` can be equipped given slot limits, uniqueness, and Reactor MW capacity.
#[must_use]
pub fn can_equip_item(
    item: &InventoryItem,
    inventory: &[InventoryItem],
    equipped_laser_ids: &[String],
    equipped_generator_ids: &[String],
    max_lasers: usize,
    max_generators: usize,
    max_power_capacity: f32,
) -> bool {
    let slot_available = match item.item_type {
        ItemType::Laser => {
            !equipped_laser_ids.contains(&item.id) && equipped_laser_ids.len() < max_lasers
        }
        ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
            !equipped_generator_ids.contains(&item.id)
                && equipped_generator_ids.len() < max_generators
        }
    };

    if !slot_available {
        return false;
    }

    let current_draw =
        calculate_total_power_draw(inventory, equipped_laser_ids, equipped_generator_ids);
    current_draw + item.stats.power_draw <= max_power_capacity + 1e-4
}

/// Sums the reactor power draw (MW) of all currently equipped lasers and generators.
#[must_use]
pub fn calculate_total_power_draw(
    inventory: &[InventoryItem],
    equipped_lasers: &[String],
    equipped_generators: &[String],
) -> f32 {
    let mut draw = 0.0_f32;
    for id in equipped_lasers.iter().chain(equipped_generators.iter()) {
        if let Some(item) = inventory.iter().find(|i| &i.id == id) {
            draw += item.stats.power_draw;
        }
    }
    draw
}

/// Calculates aggregated pure hardware stats from all currently equipped lasers and generators.
#[must_use]
pub fn calculate_equipment_bonuses(
    inventory: &[InventoryItem],
    equipped_lasers: &[String],
    equipped_generators: &[String],
    max_power_capacity: f32,
) -> CalculatedStats {
    let mut total_damage_bonus = 0.0_f32;
    let mut total_shield_bonus = 0.0_f32;
    let mut total_speed_multiplier = 1.0_f32;
    let mut total_power_draw = 0.0_f32;

    for item_id in equipped_lasers {
        if let Some(item) = inventory.iter().find(|i| &i.id == item_id) {
            if let Some(dmg) = item.stats.damage {
                total_damage_bonus += dmg;
            }
            total_power_draw += item.stats.power_draw;
        }
    }

    for item_id in equipped_generators {
        if let Some(item) = inventory.iter().find(|i| &i.id == item_id) {
            if let Some(shield) = item.stats.shield {
                total_shield_bonus += shield;
            }
            if let Some(speed_bonus) = item.stats.speed_bonus {
                total_speed_multiplier += speed_bonus;
            }
            total_power_draw += item.stats.power_draw;
        }
    }

    CalculatedStats {
        total_damage_bonus,
        total_shield_bonus,
        total_speed_multiplier,
        ammo_consumption: equipped_lasers.len().max(1) as u32,
        total_power_draw,
        max_power_capacity,
    }
}

/// Returns `true` when the player is allowed to switch their active [`ShieldModulatorId`]:
/// either inside the Base Safe Zone OR at least `5.0s` have elapsed since taking damage.
#[must_use]
pub fn can_switch_shield_modulator(in_safe_zone: bool, secs_since_damage: f32) -> bool {
    in_safe_zone
        || (secs_since_damage.is_finite() && secs_since_damage >= SHIELD_MODULATOR_COMBAT_LOCK_SECS)
}

/// Computes effective max shield after applying the active [`ShieldModulatorId`]'s multiplier
/// (`(base_max_shield + shield_bonus) * max_shield_mult`).
#[must_use]
pub fn calculate_effective_max_shield(
    base_max_shield: f32,
    shield_bonus: f32,
    modulator: ShieldModulatorId,
) -> f32 {
    (base_max_shield + shield_bonus) * shield_modulator_def(modulator).max_shield_mult
}

/// Cycles to the next unlocked [`WeaponEmitterId`] in canonical progression order,
/// wrapping around to the first unlocked emitter.
#[must_use]
pub fn next_unlocked_weapon_emitter(
    active: WeaponEmitterId,
    unlocked: &[WeaponEmitterId],
) -> WeaponEmitterId {
    let ordered: Vec<WeaponEmitterId> = WeaponEmitterId::all()
        .into_iter()
        .filter(|id| unlocked.contains(id))
        .collect();
    if ordered.is_empty() {
        return WeaponEmitterId::Pulse;
    }
    let Some(pos) = ordered.iter().position(|&id| id == active) else {
        return ordered[0];
    };
    ordered[(pos + 1) % ordered.len()]
}

/// Returns the damage multiplier for `ammo_type`.
#[must_use]
pub const fn get_ammo_multiplier(ammo_type: LaserAmmoType) -> f32 {
    laser_ammo_stats(ammo_type).damage_multiplier
}

/// Calculates total weapon damage `(base_damage + damage_bonus) * ammo_multiplier`.
#[must_use]
pub fn calculate_effective_damage(
    base_damage: f32,
    damage_bonus: f32,
    ammo_multiplier: f32,
) -> f32 {
    (base_damage + damage_bonus) * ammo_multiplier
}

/// Calculates effective movement speed `base_speed * speed_multiplier`.
#[must_use]
pub fn calculate_effective_speed(base_speed: f32, speed_multiplier: f32) -> f32 {
    base_speed * speed_multiplier
}

/// Computes updated max shield and clamps current shield to the new maximum.
#[must_use]
pub fn update_shield_with_bonus(
    base_max_shield: f32,
    shield_bonus: f32,
    current_shield: f32,
) -> UpdatedShield {
    let max_shield = base_max_shield + shield_bonus;
    UpdatedShield {
        max_shield,
        current_shield: current_shield.min(max_shield),
    }
}

/// Safely unequips trailing items (never deleting them from `inventory`) when switching to a
/// smaller ship hull whose slot limits or Reactor MW capacity are lower than the current loadout.
///
/// Returns the IDs of any items unequipped during trimming.
pub fn trim_loadout_for_hull(
    inventory: &[InventoryItem],
    equipped_lasers: &mut Vec<String>,
    equipped_generators: &mut Vec<String>,
    max_lasers: usize,
    max_generators: usize,
    max_power_mw: f32,
) -> Vec<String> {
    let mut unequipped = Vec::new();

    while equipped_lasers.len() > max_lasers {
        if let Some(id) = equipped_lasers.pop() {
            unequipped.push(id);
        }
    }

    while equipped_generators.len() > max_generators {
        if let Some(id) = equipped_generators.pop() {
            unequipped.push(id);
        }
    }

    while calculate_total_power_draw(inventory, equipped_lasers, equipped_generators)
        > max_power_mw + 1e-4
    {
        if let Some(id) = equipped_generators.pop() {
            unequipped.push(id);
        } else if let Some(id) = equipped_lasers.pop() {
            unequipped.push(id);
        } else {
            break;
        }
    }

    unequipped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{PLAYER_BASE_REACTOR_POWER_MW, item_catalog};
    use crate::math::approximately;

    fn sample_inventory() -> Vec<InventoryItem> {
        item_catalog()
            .into_iter()
            .map(InventoryItem::from)
            .collect()
    }

    #[test]
    fn can_equip_enforces_slot_limits_uniqueness_and_reactor_mw_cap() {
        let inv = sample_inventory();
        let las_4 = inv.iter().find(|i| i.id == "las_4").unwrap(); // 46 MW

        // Fits within 100 MW
        assert!(can_equip_item(
            las_4,
            &inv,
            &[],
            &[],
            4,
            5,
            PLAYER_BASE_REACTOR_POWER_MW
        ));

        // Duplicate rejected
        assert!(!can_equip_item(
            las_4,
            &inv,
            &["las_4".to_string()],
            &[],
            4,
            5,
            PLAYER_BASE_REACTOR_POWER_MW
        ));

        // Exceeds reactor MW budget (46 + 44 > 80 MW)
        assert!(!can_equip_item(
            inv.iter().find(|i| i.id == "shd_4").unwrap(), // 44 MW
            &inv,
            &["las_4".to_string()],
            &[],
            4,
            5,
            80.0
        ));
    }

    #[test]
    fn calculate_equipment_bonuses_aggregates_pure_hardware_stats() {
        let inv = sample_inventory();
        let equipped_lasers = vec![
            "las_1".to_string(),
            "las_2".to_string(),
            "las_3".to_string(),
        ];
        let equipped_generators = vec![
            "shd_1".to_string(),
            "shd_4".to_string(),
            "spd_4".to_string(), // +16% speed
        ];

        let stats = calculate_equipment_bonuses(
            &inv,
            &equipped_lasers,
            &equipped_generators,
            PLAYER_BASE_REACTOR_POWER_MW,
        );

        assert!(approximately(
            stats.total_damage_bonus,
            180.0 + 350.0 + 600.0,
            1e-4
        ));
        assert!(approximately(
            stats.total_shield_bonus,
            8_000.0 + 45_000.0,
            1e-4
        ));
        assert!(approximately(stats.total_speed_multiplier, 1.16, 1e-4));
        assert_eq!(stats.ammo_consumption, 3);
        assert!(approximately(
            stats.total_power_draw,
            14.0 + 22.0 + 32.0 + 12.0 + 44.0 + 34.0,
            1e-4
        ));
    }

    #[test]
    fn emitter_cycling_and_modulator_combat_lock_rules() {
        assert_eq!(
            next_unlocked_weapon_emitter(WeaponEmitterId::Pulse, &[WeaponEmitterId::Pulse]),
            WeaponEmitterId::Pulse
        );
        let unlocked = vec![WeaponEmitterId::Pulse, WeaponEmitterId::Railgun];
        assert_eq!(
            next_unlocked_weapon_emitter(WeaponEmitterId::Pulse, &unlocked),
            WeaponEmitterId::Railgun
        );
        assert_eq!(
            next_unlocked_weapon_emitter(WeaponEmitterId::Railgun, &unlocked),
            WeaponEmitterId::Pulse
        );

        assert!(!can_switch_shield_modulator(false, 0.0));
        assert!(!can_switch_shield_modulator(false, 4.99));
        assert!(can_switch_shield_modulator(false, 5.0));
        assert!(can_switch_shield_modulator(true, 0.0));

        assert!(approximately(
            calculate_effective_max_shield(6_000.0, 8_000.0, ShieldModulatorId::Deflector),
            14_000.0,
            1e-3
        ));
        assert!(approximately(
            calculate_effective_max_shield(6_000.0, 8_000.0, ShieldModulatorId::Bulwark),
            18_200.0,
            1e-3
        ));
    }

    #[test]
    fn trim_loadout_for_hull_unequips_overflow_slots_and_power_without_deleting_inventory() {
        let inv = sample_inventory();
        let mut lasers: Vec<String> = (1..=4).map(|i| format!("las_{i}")).collect();
        let mut gens: Vec<String> = vec![
            "shd_1".to_string(),
            "shd_2".to_string(),
            "shd_3".to_string(),
            "shd_4".to_string(),
            "spd_1".to_string(),
        ];

        // Trim from AegisTitan (4L / 5G) to DartMk1 (2L / 2G, 100 MW)
        let removed = trim_loadout_for_hull(&inv, &mut lasers, &mut gens, 2, 2, 100.0);
        assert!(!removed.is_empty());
        assert!(lasers.len() <= 2);
        assert!(gens.len() <= 2);
        assert!(calculate_total_power_draw(&inv, &lasers, &gens) <= 100.0 + 1e-4);
        assert_eq!(inv.len(), 12, "inventory must remain untouched");
    }
}
