//! Equipment slot validation, Reactor MW power grid checks, and stat aggregation.

use crate::config::{
    AUTO_REPAIR_DELAY_MS, AUTO_REPAIR_MIN_DELAY_MS, MAX_THORNS_RATIO, laser_ammo_stats,
};
use crate::models::{CalculatedStats, InventoryItem, ItemType, LaserAmmoType, WeaponArchetype};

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

/// Calculates aggregated stats from all currently equipped lasers and generators.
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
    let mut regen_delay_reduction_ms = 0.0_f32;
    let mut thorns_sum = 0.0_f32;

    let mut archetype_counts = [0usize; 4];

    for item_id in equipped_lasers {
        if let Some(item) = inventory.iter().find(|i| &i.id == item_id) {
            if let Some(dmg) = item.stats.damage {
                total_damage_bonus += dmg;
            }
            total_power_draw += item.stats.power_draw;

            let archetype = item
                .stats
                .weapon_archetype
                .unwrap_or(WeaponArchetype::Pulse);
            archetype_counts[archetype_index(archetype)] += 1;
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
            if let Some(reduction) = item.stats.regen_delay_reduction_ms {
                regen_delay_reduction_ms += reduction;
            }
            if let Some(thorns) = item.stats.thorns_ratio {
                thorns_sum += thorns;
            }
            total_power_draw += item.stats.power_draw;
        }
    }

    let dominant_weapon_archetype = select_dominant_archetype(archetype_counts);
    let effective_regen_delay_ms =
        (AUTO_REPAIR_DELAY_MS - regen_delay_reduction_ms).max(AUTO_REPAIR_MIN_DELAY_MS);
    let thorns_damage_ratio = thorns_sum.clamp(0.0, MAX_THORNS_RATIO);

    CalculatedStats {
        total_damage_bonus,
        total_shield_bonus,
        total_speed_multiplier,
        ammo_consumption: equipped_lasers.len().max(1) as u32,
        total_power_draw,
        max_power_capacity,
        dominant_weapon_archetype,
        effective_regen_delay_ms,
        thorns_damage_ratio,
    }
}

const fn archetype_index(archetype: WeaponArchetype) -> usize {
    match archetype {
        WeaponArchetype::Pulse => 0,
        WeaponArchetype::Flak => 1,
        WeaponArchetype::Railgun => 2,
        WeaponArchetype::Mortar => 3,
    }
}

fn select_dominant_archetype(counts: [usize; 4]) -> WeaponArchetype {
    const ORDER: [WeaponArchetype; 4] = [
        WeaponArchetype::Pulse,
        WeaponArchetype::Flak,
        WeaponArchetype::Railgun,
        WeaponArchetype::Mortar,
    ];

    let mut best_idx = 0;
    let mut best_count = 0;
    for (i, &count) in counts.iter().enumerate() {
        if count > best_count {
            best_count = count;
            best_idx = i;
        }
    }
    ORDER[best_idx]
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
        let las_9 = inv.iter().find(|i| i.id == "las_9").unwrap(); // 22 MW

        // Fits within 100 MW
        assert!(can_equip_item(
            las_9,
            &inv,
            &[],
            &[],
            10,
            10,
            PLAYER_BASE_REACTOR_POWER_MW
        ));

        // Duplicate rejected
        assert!(!can_equip_item(
            las_9,
            &inv,
            &["las_9".to_string()],
            &[],
            10,
            10,
            PLAYER_BASE_REACTOR_POWER_MW
        ));

        // Exceeds reactor MW budget (22 + 22 > 30 MW)
        assert!(!can_equip_item(
            inv.iter().find(|i| i.id == "shd_9").unwrap(), // 22 MW
            &inv,
            &["las_9".to_string()],
            &[],
            10,
            10,
            30.0
        ));
    }

    #[test]
    fn calculate_equipment_bonuses_aggregates_stats_archetype_regen_and_capped_thorns() {
        let inv = sample_inventory();
        let equipped_lasers = vec![
            "las_6".to_string(),
            "las_7".to_string(),
            "las_1".to_string(),
        ];
        let equipped_generators = vec![
            "shd_1".to_string(), // Deflector (-250ms)
            "shd_8".to_string(), // Reactive (0.15 thorns)
            "spd_9".to_string(), // +12% speed
        ];

        let stats = calculate_equipment_bonuses(
            &inv,
            &equipped_lasers,
            &equipped_generators,
            PLAYER_BASE_REACTOR_POWER_MW,
        );

        assert!(approximately(stats.total_damage_bonus, 800.0, 1e-4));
        assert!(approximately(stats.total_shield_bonus, 30_000.0, 1e-4));
        assert!(approximately(stats.total_speed_multiplier, 1.12, 1e-4));
        assert_eq!(stats.ammo_consumption, 3);
        assert_eq!(stats.dominant_weapon_archetype, WeaponArchetype::Railgun);
        assert!(approximately(
            stats.effective_regen_delay_ms,
            AUTO_REPAIR_DELAY_MS - 250.0,
            1e-4
        ));
        assert!(approximately(stats.thorns_damage_ratio, 0.15, 1e-4));
        assert!(approximately(
            stats.total_power_draw,
            14.0 + 16.0 + 6.0 + 5.0 + 18.0 + 18.0,
            1e-4
        ));
    }

    #[test]
    fn thorns_ratio_is_capped_at_max() {
        let mut custom = Vec::new();
        let mut gen_ids = Vec::new();
        for idx in 0..5 {
            let id = format!("reactive_{idx}");
            let mut item = InventoryItem::from(
                item_catalog()
                    .into_iter()
                    .find(|i| i.id == "shd_8")
                    .unwrap(),
            );
            item.id = id.clone();
            custom.push(item);
            gen_ids.push(id);
        }

        let stats = calculate_equipment_bonuses(&custom, &[], &gen_ids, 200.0);
        assert!(approximately(
            stats.thorns_damage_ratio,
            MAX_THORNS_RATIO,
            1e-5
        ));
    }

    #[test]
    fn trim_loadout_for_hull_unequips_overflow_slots_and_power_without_deleting_inventory() {
        let inv = sample_inventory();
        let mut lasers: Vec<String> = (1..=8).map(|i| format!("las_{i}")).collect();
        let mut gens: Vec<String> = (1..=7).map(|i| format!("shd_{i}")).collect();

        // Trim to DartMk1 (6 lasers, 6 gens, 100 MW)
        let removed = trim_loadout_for_hull(&inv, &mut lasers, &mut gens, 6, 6, 100.0);
        assert!(!removed.is_empty());
        assert!(lasers.len() <= 6);
        assert!(gens.len() <= 6);
        assert!(calculate_total_power_draw(&inv, &lasers, &gens) <= 100.0 + 1e-4);
        assert_eq!(inv.len(), 27, "inventory must remain untouched");
    }
}
