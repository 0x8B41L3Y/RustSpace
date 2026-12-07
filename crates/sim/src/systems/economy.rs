//! Economy, Station Shop purchases, Ship Hangar loadout/upgrades, and Dev Bar commands.

use bevy::prelude::*;
use domain::config::{
    MAX_GENERATOR_SLOTS, MAX_LASER_SLOTS, PLAYER_MAX_SHIELD, ammo_pack_for, item_catalog,
    reactor_core_catalog,
};
use domain::economy::{
    calculate_upgrade_cost, calculate_upgraded_item, can_afford, can_purchase_item,
    can_upgrade_item, process_purchase,
};
use domain::equipment::{can_equip_item, update_shield_with_bonus};
use domain::models::{AlienType, AmmoPackKind, InventoryItem, ItemType, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;

use crate::components::{Health, Player, Position2D, Shield};
use crate::messages::{
    DevCommandMessage, PurchaseAmmoPackMessage, PurchaseItemMessage, PurchaseReactorMessage,
    ToggleEquipMessage, UpgradeItemMessage,
};
use crate::resources::{
    AmmoStock, NextAlienId, PlayerInput, PlayerLoadout, PlayerProgression, SimRng, WorldConfig,
};
use crate::to_bevy_vec2;

use super::spawn_alien_entity;

/// Processes Shop purchases, Hangar equip/unequip & upgrades, and Dev Bar commands.
/// Runs in `Update` even while [`crate::SimPaused`] is `true` so UI modals respond immediately.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_economy_and_loadout_system(
    mut commands: Commands,
    config: Res<WorldConfig>,
    mut player_input: ResMut<PlayerInput>,
    mut progression: ResMut<PlayerProgression>,
    mut loadout: ResMut<PlayerLoadout>,
    mut ammo: ResMut<AmmoStock>,
    mut rng: ResMut<SimRng>,
    mut next_alien_id: ResMut<NextAlienId>,
    mut purchase_item_msgs: MessageReader<PurchaseItemMessage>,
    mut purchase_reactor_msgs: MessageReader<PurchaseReactorMessage>,
    mut purchase_ammo_msgs: MessageReader<PurchaseAmmoPackMessage>,
    mut toggle_equip_msgs: MessageReader<ToggleEquipMessage>,
    mut upgrade_msgs: MessageReader<UpgradeItemMessage>,
    mut dev_msgs: MessageReader<DevCommandMessage>,
    mut player_q: Query<(&Position2D, &mut Health, &mut Shield), With<Player>>,
) {
    let mut loadout_changed = false;

    // 1. Developer Debug Commands (processed first so resource grants apply to same-frame purchases)
    for cmd in dev_msgs.read() {
        match *cmd {
            DevCommandMessage::AddResources { credits, scrap } => {
                progression.credits = progression.credits.saturating_add(credits);
                progression.scrap = progression.scrap.saturating_add(scrap);
            }
            DevCommandMessage::RefillAllAmmo => {
                ammo.refill_all();
            }
            DevCommandMessage::FullHeal => {
                if let Ok((_, mut hp, mut shield)) = player_q.single_mut() {
                    hp.current = hp.max;
                    shield.current = shield.max;
                }
            }
            DevCommandMessage::SpawnJuggernautNearPlayer => {
                if let Ok((p_pos, _, _)) = player_q.single() {
                    let candidate = clamp_to_world_bounds(
                        Position::new(p_pos.0.x - 320.0, p_pos.0.y + 120.0),
                        config.world_bounds(),
                    );
                    let spawn_pos = if config.safe_zone_rect().contains(candidate) {
                        Vec2::new(config.safe_zone_x - 220.0, config.safe_zone_y + 200.0)
                    } else {
                        to_bevy_vec2(candidate)
                    };
                    spawn_alien_entity(
                        &mut commands,
                        AlienType::Juggernaut,
                        spawn_pos,
                        &mut next_alien_id,
                        &mut rng,
                    );
                }
            }
        }
    }

    // 2. Purchase Equipment (auto-equips immediately if slot & Reactor MW allow)
    let catalog = item_catalog();
    for msg in purchase_item_msgs.read() {
        let Some(shop_item) = catalog.iter().find(|i| i.id == msg.item_id) else {
            continue;
        };
        let owned_ids: Vec<String> = loadout.inventory.iter().map(|i| i.id.clone()).collect();
        if !can_purchase_item(progression.credits, shop_item, &owned_ids) {
            continue;
        }
        let Some(remaining) = process_purchase(progression.credits, shop_item.price) else {
            continue;
        };
        progression.credits = remaining;

        let inv_item = InventoryItem::from(shop_item.clone());
        let item_type = inv_item.item_type;
        let item_id = inv_item.id.clone();
        loadout.inventory.push(inv_item);

        // Auto-equip if slot and Reactor MW capacity permit
        if let Some(added) = loadout.inventory.iter().find(|i| i.id == item_id).cloned()
            && can_equip_item(
                &added,
                &loadout.inventory,
                &loadout.equipped_lasers,
                &loadout.equipped_generators,
                MAX_LASER_SLOTS,
                MAX_GENERATOR_SLOTS,
                loadout.max_power_capacity(),
            )
        {
            match item_type {
                ItemType::Laser => {
                    loadout.equipped_lasers.push(item_id);
                    player_input.weapon_archetype_override = None;
                }
                ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
                    loadout.equipped_generators.push(item_id);
                }
            }
        }
        loadout_changed = true;
    }

    // 3. Purchase Reactor Core Upgrades
    let reactors = reactor_core_catalog();
    for msg in purchase_reactor_msgs.read() {
        let Some(core) = reactors.iter().find(|r| r.id == msg.reactor_id) else {
            continue;
        };
        if loadout.purchased_reactors.contains(&core.id)
            || !can_afford(progression.credits, core.price)
        {
            continue;
        }
        if let Some(remaining) = process_purchase(progression.credits, core.price) {
            progression.credits = remaining;
            loadout.purchased_reactors.push(core.id.clone());
            loadout.reactor_bonus_mw += core.bonus_mw;
            loadout_changed = true;
        }
    }

    // 4. Purchase Repeatable Ammo & Rocket Packs
    for msg in purchase_ammo_msgs.read() {
        if ammo.is_pack_full(msg.pack) {
            continue;
        }
        let pack = ammo_pack_for(msg.pack);
        if let Some(remaining) = process_purchase(progression.credits, pack.price) {
            progression.credits = remaining;
            match msg.pack {
                AmmoPackKind::Plasma => ammo.add(LaserAmmoType::Plasma, pack.amount),
                AmmoPackKind::Cryo => ammo.add(LaserAmmoType::Cryo, pack.amount),
                AmmoPackKind::Acid => ammo.add(LaserAmmoType::Acid, pack.amount),
                AmmoPackKind::Arc => ammo.add(LaserAmmoType::Arc, pack.amount),
                AmmoPackKind::Sab => ammo.add(LaserAmmoType::Sab, pack.amount),
                AmmoPackKind::Rockets => ammo.add_rockets(pack.amount),
            }
        }
    }

    // 5. Toggle Equip / Unequip
    for msg in toggle_equip_msgs.read() {
        if let Some(pos) = loadout
            .equipped_lasers
            .iter()
            .position(|id| id == &msg.item_id)
        {
            loadout.equipped_lasers.remove(pos);
            player_input.weapon_archetype_override = None;
            loadout_changed = true;
            continue;
        }
        if let Some(pos) = loadout
            .equipped_generators
            .iter()
            .position(|id| id == &msg.item_id)
        {
            loadout.equipped_generators.remove(pos);
            loadout_changed = true;
            continue;
        }

        if let Some(item) = loadout
            .inventory
            .iter()
            .find(|i| i.id == msg.item_id)
            .cloned()
            && can_equip_item(
                &item,
                &loadout.inventory,
                &loadout.equipped_lasers,
                &loadout.equipped_generators,
                MAX_LASER_SLOTS,
                MAX_GENERATOR_SLOTS,
                loadout.max_power_capacity(),
            )
        {
            match item.item_type {
                ItemType::Laser => {
                    loadout.equipped_lasers.push(item.id);
                    player_input.weapon_archetype_override = None;
                }
                ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
                    loadout.equipped_generators.push(item.id);
                }
            }
            loadout_changed = true;
        }
    }

    // 6. Scrap + Credits Upgrade (+15% stats, up to Tier 5)
    for msg in upgrade_msgs.read() {
        let Some(idx) = loadout.inventory.iter().position(|i| i.id == msg.item_id) else {
            continue;
        };
        let current_item = &loadout.inventory[idx];
        if !can_upgrade_item(current_item, progression.credits, progression.scrap) {
            continue;
        }
        let cost = calculate_upgrade_cost(current_item);
        if let Some(upgraded) = calculate_upgraded_item(current_item) {
            progression.credits -= cost.credits;
            progression.scrap -= cost.scrap;
            loadout.inventory[idx] = upgraded;
            loadout_changed = true;
        }
    }

    // Recompute stats & sync Player max shield when loadout changed
    if loadout_changed {
        let old_shield_bonus = loadout.stats.total_shield_bonus;
        loadout.recalculate_stats();
        let new_shield_bonus = loadout.stats.total_shield_bonus;

        if let Ok((_, _, mut player_shield)) = player_q.single_mut() {
            let bonus_delta = (new_shield_bonus - old_shield_bonus).max(0.0);
            let updated = update_shield_with_bonus(
                PLAYER_MAX_SHIELD,
                new_shield_bonus,
                player_shield.current + bonus_delta,
            );
            player_shield.max = updated.max_shield;
            player_shield.current = updated.current_shield;
        }
    }
}
