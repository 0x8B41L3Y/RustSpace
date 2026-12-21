//! Economy, Station Shop purchases, Ship Hangar loadout/upgrades, and Dev Bar commands.

mod dev_commands;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::combat::is_destroyed;
use domain::config::{
    ammo_pack_for, item_catalog, reactor_core_catalog, shield_modulator_def, weapon_emitter_def,
};
use domain::economy::{
    calculate_upgrade_cost, calculate_upgraded_item, can_afford, can_purchase_item,
    can_upgrade_item, process_purchase,
};
use domain::equipment::{
    can_equip_item, can_switch_shield_modulator, next_unlocked_weapon_emitter,
    trim_loadout_for_hull,
};
use domain::fleet::{FleetAssignment, FleetUnitKind, fleet_unit_stats, hull_command_capacity};
use domain::models::{AmmoPackKind, InventoryItem, ItemType, LaserAmmoType};
use domain::progression::{
    MAX_SHIP_UPGRADE_TIER, auto_rocket_cpu_cost, ship_hull_def, ship_upgrade_cost,
};
use domain::quests::QuestId;

use crate::components::{
    AimState, Combatant, FleetUnit, Health, LastHitTime, MiningHub, Player, Position2D, Shield,
};
use crate::from_bevy_vec2;
use crate::messages::{
    CycleWeaponEmitterMessage, DevCommandMessage, PurchaseAmmoPackMessage,
    PurchaseAutoRocketCpuMessage, PurchaseItemMessage, PurchaseReactorMessage,
    PurchaseShieldModulatorMessage, PurchaseShipHullMessage, PurchaseSystemUpgradeMessage,
    PurchaseWeaponEmitterMessage, SelectShieldModulatorMessage, SelectShipHullMessage,
    SelectWeaponEmitterMessage, ShipHullChangedMessage, ToggleAutoRocketCpuMessage,
    ToggleEquipMessage, UpgradeItemMessage,
};
use crate::resources::{
    ActiveSector, AmmoStock, EmpireReserveState, FleetCommandState, NextAlienId, PlayerLoadout,
    PlayerProgression, SimRng, WorldConfig,
};

use super::quests::QuestTracker;
use dev_commands::process_dev_commands;

/// Grouped core resources for `process_economy_and_loadout_system`.
#[derive(SystemParam)]
pub struct EconomyCoreResources<'w> {
    pub(super) sim_time: Res<'w, Time<Fixed>>,
    pub(super) active_sector: Res<'w, ActiveSector>,
    pub(super) config: Res<'w, WorldConfig>,
    pub(super) progression: ResMut<'w, PlayerProgression>,
    pub(super) loadout: ResMut<'w, PlayerLoadout>,
    pub(super) ammo: ResMut<'w, AmmoStock>,
}

/// Grouped message readers/writers for `process_economy_and_loadout_system` (keeps parameter count <= 16).
#[derive(SystemParam)]
pub struct EconomyMessages<'w, 's> {
    purchase_item: MessageReader<'w, 's, PurchaseItemMessage>,
    purchase_reactor: MessageReader<'w, 's, PurchaseReactorMessage>,
    purchase_ammo: MessageReader<'w, 's, PurchaseAmmoPackMessage>,
    purchase_hull: MessageReader<'w, 's, PurchaseShipHullMessage>,
    select_hull: MessageReader<'w, 's, SelectShipHullMessage>,
    purchase_sys_upg: MessageReader<'w, 's, PurchaseSystemUpgradeMessage>,
    toggle_equip: MessageReader<'w, 's, ToggleEquipMessage>,
    upgrade_item: MessageReader<'w, 's, UpgradeItemMessage>,
    dev_cmd: MessageReader<'w, 's, DevCommandMessage>,
    hull_changed: MessageWriter<'w, ShipHullChangedMessage>,
}

/// Grouped emitter, modulator, and Auto-Rocket CPU tech message readers.
#[derive(SystemParam)]
pub struct TechAndModMessages<'w, 's> {
    purchase_emitter: MessageReader<'w, 's, PurchaseWeaponEmitterMessage>,
    select_emitter: MessageReader<'w, 's, SelectWeaponEmitterMessage>,
    cycle_emitter: MessageReader<'w, 's, CycleWeaponEmitterMessage>,
    purchase_modulator: MessageReader<'w, 's, PurchaseShieldModulatorMessage>,
    select_modulator: MessageReader<'w, 's, SelectShieldModulatorMessage>,
    purchase_auto_rocket: MessageReader<'w, 's, PurchaseAutoRocketCpuMessage>,
    toggle_auto_rocket: MessageReader<'w, 's, ToggleAutoRocketCpuMessage>,
}

/// Grouped fleet, reserve, and RNG resources for `process_economy_and_loadout_system`.
#[derive(SystemParam)]
pub struct EconomyAuxResources<'w> {
    pub(super) rng: ResMut<'w, SimRng>,
    pub(super) next_alien_id: ResMut<'w, NextAlienId>,
    pub(super) fleet_state: ResMut<'w, FleetCommandState>,
    pub(super) reserve_state: ResMut<'w, EmpireReserveState>,
}

type EconomyPlayerRow = (
    &'static Position2D,
    &'static AimState,
    &'static LastHitTime,
    &'static mut Health,
    &'static mut Shield,
    &'static mut Combatant,
);

type EconomyFleetQuery<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static FleetUnit, &'static Health),
    (Without<Player>, Without<MiningHub>),
>;
type EconomyHubsQuery<'w, 's> = Query<
    'w,
    's,
    (&'static MiningHub, &'static Position2D, &'static Health),
    (Without<Player>, Without<FleetUnit>),
>;

/// Grouped player, fleet, and mining hub queries for `process_economy_and_loadout_system`.
#[derive(SystemParam)]
pub struct EconomyQueries<'w, 's> {
    pub(super) player_q: Query<'w, 's, EconomyPlayerRow, With<Player>>,
    pub(super) fleet_q: EconomyFleetQuery<'w, 's>,
    pub(super) hubs_q: EconomyHubsQuery<'w, 's>,
}

/// Processes Shop purchases, Hangar equip/unequip & upgrades, Weapon Emitters, Shield Modulators,
/// Auto-Rocket CPU tech, Ship Hull swaps, and Dev Bar commands.
/// Runs in `Update` even while [`crate::SimPaused`] is `true` so UI modals respond immediately.
pub fn process_economy_and_loadout_system(
    mut commands: Commands,
    mut core: EconomyCoreResources,
    mut aux: EconomyAuxResources,
    mut msgs: EconomyMessages,
    mut tech_msgs: TechAndModMessages,
    mut quest: QuestTracker,
    mut q: EconomyQueries,
) {
    let mut hardware_changed = false;
    let mut modulator_changed = false;
    let mut hull_swapped = false;
    let old_base_shield = core.loadout.effective_base_shield();
    let old_shield_bonus = core.loadout.stats.total_shield_bonus;

    let (player_in_safe_zone, player_can_swap_loadout) =
        q.player_q
            .single()
            .ok()
            .map_or((false, false), |(p_pos, _, last_hit, ..)| {
                let in_safe_zone = core.config.is_in_safe_zone(from_bevy_vec2(p_pos.0));
                let secs_since_damage = (core.sim_time.elapsed_secs_f64() - last_hit.0) as f32;
                (
                    in_safe_zone,
                    can_switch_shield_modulator(in_safe_zone, secs_since_damage),
                )
            });

    // 1. Developer Debug Commands (processed first so resource grants apply to same-frame purchases)
    process_dev_commands(
        &mut commands,
        &mut msgs.dev_cmd,
        &mut core,
        &mut aux,
        &mut q,
    );

    let EconomyCoreResources {
        mut progression,
        mut loadout,
        mut ammo,
        ..
    } = core;

    // 2. Purchase Equipment (auto-equips immediately if slot & Reactor MW allow)
    let catalog = item_catalog();
    for msg in msgs.purchase_item.read() {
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

        // Auto-equip if out-of-combat (or in safe zone) and slot & Reactor MW capacity permit
        if player_can_swap_loadout
            && let Some(added) = loadout.inventory.iter().find(|i| i.id == item_id).cloned()
            && can_equip_item(
                &added,
                &loadout.inventory,
                &loadout.equipped_lasers,
                &loadout.equipped_generators,
                loadout.max_laser_slots(),
                loadout.max_generator_slots(),
                loadout.max_power_capacity(),
            )
        {
            match item_type {
                ItemType::Laser => {
                    loadout.equipped_lasers.push(item_id);
                }
                ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
                    loadout.equipped_generators.push(item_id);
                }
            }
        }
        hardware_changed = true;
        quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
    }

    // 3. Purchase Reactor Core Upgrades
    let reactors = reactor_core_catalog();
    for msg in msgs.purchase_reactor.read() {
        let Some(core_item) = reactors.iter().find(|r| r.id == msg.reactor_id) else {
            continue;
        };
        if loadout.purchased_reactors.contains(&core_item.id)
            || !can_afford(progression.credits, core_item.price)
        {
            continue;
        }
        if let Some(remaining) = process_purchase(progression.credits, core_item.price) {
            progression.credits = remaining;
            loadout.purchased_reactors.push(core_item.id.clone());
            loadout.reactor_bonus_mw += core_item.bonus_mw;
            hardware_changed = true;
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
        }
    }

    // 4. Purchase Repeatable Ammo & Rocket Packs
    for msg in msgs.purchase_ammo.read() {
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
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
        }
    }

    // 4b. Purchase / Select / Cycle Weapon Emitters (allowed anytime)
    for msg in tech_msgs.purchase_emitter.read() {
        if loadout.owns_weapon_emitter(msg.emitter) {
            continue;
        }
        let def = weapon_emitter_def(msg.emitter);
        if let Some(remaining) = process_purchase(progression.credits, def.price) {
            progression.credits = remaining;
            loadout.unlocked_weapon_emitters.push(msg.emitter);
            loadout.active_weapon_emitter = msg.emitter;
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
        }
    }
    for msg in tech_msgs.select_emitter.read() {
        if loadout.owns_weapon_emitter(msg.emitter) {
            loadout.active_weapon_emitter = msg.emitter;
        }
    }
    for _ in tech_msgs.cycle_emitter.read() {
        loadout.active_weapon_emitter = next_unlocked_weapon_emitter(
            loadout.active_weapon_emitter,
            &loadout.unlocked_weapon_emitters,
        );
    }
    // 4c. Purchase / Select Shield Modulators (switching locked while in combat)
    for msg in tech_msgs.purchase_modulator.read() {
        if loadout.owns_shield_modulator(msg.modulator) {
            continue;
        }
        let def = shield_modulator_def(msg.modulator);
        if let Some(remaining) = process_purchase(progression.credits, def.price) {
            progression.credits = remaining;
            loadout.unlocked_shield_modulators.push(msg.modulator);
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
            if player_can_swap_loadout {
                loadout.active_shield_modulator = msg.modulator;
                modulator_changed = true;
            }
        }
    }
    for msg in tech_msgs.select_modulator.read() {
        if !loadout.owns_shield_modulator(msg.modulator)
            || loadout.active_shield_modulator == msg.modulator
            || !player_can_swap_loadout
        {
            continue;
        }
        loadout.active_shield_modulator = msg.modulator;
        modulator_changed = true;
    }
    // 4d. Purchase & Toggle Auto-Rocket CPU tech module
    for _ in tech_msgs.purchase_auto_rocket.read() {
        if loadout.auto_rocket_cpu_unlocked {
            continue;
        }
        let cost = auto_rocket_cpu_cost();
        if progression.credits >= cost.credits && progression.scrap >= cost.scrap {
            progression.credits -= cost.credits;
            progression.scrap -= cost.scrap;
            loadout.auto_rocket_cpu_unlocked = true;
            loadout.auto_rocket_cpu_enabled = true;
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
        }
    }
    for _ in tech_msgs.toggle_auto_rocket.read() {
        if loadout.auto_rocket_cpu_unlocked {
            loadout.auto_rocket_cpu_enabled = !loadout.auto_rocket_cpu_enabled;
        }
    }

    // 5. Toggle Equip / Unequip (locked while in combat outside Base Safe Zone)
    for msg in msgs.toggle_equip.read() {
        if !player_can_swap_loadout {
            continue;
        }
        if let Some(pos) = loadout
            .equipped_lasers
            .iter()
            .position(|id| id == &msg.item_id)
        {
            loadout.equipped_lasers.remove(pos);
            hardware_changed = true;
            continue;
        }
        if let Some(pos) = loadout
            .equipped_generators
            .iter()
            .position(|id| id == &msg.item_id)
        {
            loadout.equipped_generators.remove(pos);
            hardware_changed = true;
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
                loadout.max_laser_slots(),
                loadout.max_generator_slots(),
                loadout.max_power_capacity(),
            )
        {
            match item.item_type {
                ItemType::Laser => {
                    loadout.equipped_lasers.push(item.id);
                }
                ItemType::ShieldGenerator | ItemType::SpeedGenerator => {
                    loadout.equipped_generators.push(item.id);
                }
            }
            hardware_changed = true;
        }
    }

    // 6. Scrap + Credits Upgrade (+15% stats, up to Tier 5)
    for msg in msgs.upgrade_item.read() {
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
            hardware_changed = true;
        }
    }

    // 7. Purchase Playable Ship Hulls (auto-equips if out of combat or in Base Safe Zone)
    for msg in msgs.purchase_hull.read() {
        if loadout.owns_hull(msg.hull) {
            continue;
        }
        let def = ship_hull_def(msg.hull);
        if let Some(remaining) = process_purchase(progression.credits, def.price) {
            progression.credits = remaining;
            loadout.owned_hulls.push(msg.hull);
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
            if player_can_swap_loadout {
                loadout.active_hull = msg.hull;
                let max_lasers = loadout.max_laser_slots();
                let max_gens = loadout.max_generator_slots();
                let max_mw = loadout.max_power_capacity();
                let l = &mut *loadout;
                trim_loadout_for_hull(
                    &l.inventory,
                    &mut l.equipped_lasers,
                    &mut l.equipped_generators,
                    max_lasers,
                    max_gens,
                    max_mw,
                );
                msgs.hull_changed
                    .write(ShipHullChangedMessage { hull: msg.hull });
                hardware_changed = true;
                hull_swapped = true;
            }
        }
    }

    // 8. Select an already-owned Ship Hull (locked while in combat; safely trims overflow slots / MW)
    for msg in msgs.select_hull.read() {
        if !player_can_swap_loadout
            || !loadout.owns_hull(msg.hull)
            || loadout.active_hull == msg.hull
        {
            continue;
        }
        loadout.active_hull = msg.hull;
        let max_lasers = loadout.max_laser_slots();
        let max_gens = loadout.max_generator_slots();
        let max_mw = loadout.max_power_capacity();
        let l = &mut *loadout;
        trim_loadout_for_hull(
            &l.inventory,
            &mut l.equipped_lasers,
            &mut l.equipped_generators,
            max_lasers,
            max_gens,
            max_mw,
        );
        msgs.hull_changed
            .write(ShipHullChangedMessage { hull: msg.hull });
        hardware_changed = true;
        hull_swapped = true;
    }

    // Auto-dock excess FlagshipWing units into EmpireReserveState on hull downsize
    if hull_swapped {
        let new_cap = hull_command_capacity(loadout.active_hull);
        let mut wing: Vec<(usize, u64, Entity, FleetUnitKind, u32)> = q
            .fleet_q
            .iter()
            .filter(|(_, u, hp)| {
                !is_destroyed(hp.current) && u.assignment == FleetAssignment::FlagshipWing
            })
            .map(|(e, u, _)| {
                (
                    u.slot_index,
                    u.id,
                    e,
                    u.kind,
                    fleet_unit_stats(u.kind).command_cost,
                )
            })
            .collect();
        wing.sort_by_key(|&(slot, id, ..)| (slot, id));
        let mut used_cmd = 0u32;
        for (_, _, entity, kind, cost) in wing {
            if used_cmd.saturating_add(cost) > new_cap {
                aux.reserve_state.pool.add(kind, 1);
                commands.entity(entity).despawn();
            } else {
                used_cmd = used_cmd.saturating_add(cost);
            }
        }
    }

    // 9. Purchase Permanent Ship System Upgrades (Tier 0 -> Max Tier 4)
    for msg in msgs.purchase_sys_upg.read() {
        let current_tier = loadout.system_upgrades.tier(msg.kind);
        if current_tier >= MAX_SHIP_UPGRADE_TIER {
            continue;
        }
        let cost = ship_upgrade_cost(msg.kind, current_tier + 1);
        if progression.credits >= cost.credits && progression.scrap >= cost.scrap {
            progression.credits -= cost.credits;
            progression.scrap -= cost.scrap;
            loadout.system_upgrades.increment(msg.kind);
            ammo.sync_capacities(&loadout.system_upgrades);
            hardware_changed = true;
            quest.mark_sub_step(QuestId::OutfittingAndGrid, 0);
        }
    }

    // Recompute stats & sync Player max HP and max shield when loadout/hull/upgrades/modulator changed
    if hardware_changed || modulator_changed {
        if hardware_changed {
            loadout.recalculate_stats();
        }
        let new_max_hp = loadout.effective_max_hp();
        let new_base_shield = loadout.effective_base_shield();
        let new_shield_bonus = loadout.stats.total_shield_bonus;
        let new_max_shield = loadout.effective_max_shield();

        if let Ok((_, _, _, mut player_hp, mut player_shield, mut player_combatant)) =
            q.player_q.single_mut()
        {
            player_combatant.hit_radius = loadout.hit_radius();
            let hp_delta = if player_in_safe_zone {
                (new_max_hp - player_hp.max).max(0.0)
            } else {
                0.0
            };
            player_hp.max = new_max_hp;
            if !is_destroyed(player_hp.current) {
                player_hp.current = (player_hp.current + hp_delta).clamp(1.0, player_hp.max);
            }

            // Never grant free HP or shield outside the Base Safe Zone (or from switching
            // Shield Modulators); preserve current pools clamped to [1.0, max_hp] / [0.0, max_shield].
            let hardware_shield_delta = if player_in_safe_zone && hardware_changed {
                ((new_base_shield + new_shield_bonus) - (old_base_shield + old_shield_bonus))
                    .max(0.0)
            } else {
                0.0
            };
            player_shield.max = new_max_shield;
            player_shield.current =
                (player_shield.current + hardware_shield_delta).clamp(0.0, player_shield.max);
        }
    }
}
