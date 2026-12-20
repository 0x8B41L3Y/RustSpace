//! Economy, Station Shop purchases, Ship Hangar loadout/upgrades, and Dev Bar commands.

use std::f32::consts::TAU;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use domain::boss::default_boss_for_sector;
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
use domain::fleet::{
    FleetAssignment, FleetUnitKind, MAX_SECTOR_FLEET_UNITS, calculate_escort_slot_position,
    calculate_garrison_patrol_position, fleet_unit_stats, hull_command_capacity,
};
use domain::models::{AlienType, AmmoPackKind, InventoryItem, ItemType, LaserAmmoType, Position};
use domain::movement::clamp_to_world_bounds;
use domain::progression::{
    MAX_SHIP_UPGRADE_TIER, auto_rocket_cpu_cost, ship_hull_def, ship_upgrade_cost,
};
use domain::quests::QuestId;

use crate::components::{
    AimState, Combatant, FleetOrder, FleetUnit, Health, LastHitTime, MiningHub, Player, Position2D,
    Shield,
};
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
use crate::{from_bevy_vec2, to_bevy_vec2};

use super::boss::spawn_boss_entity;
use super::fleet::{FleetSpawnParams, default_order_for_stance, spawn_fleet_unit};
use super::quests::QuestTracker;
use super::spawn_alien_entity;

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
    rng: ResMut<'w, SimRng>,
    next_alien_id: ResMut<'w, NextAlienId>,
    fleet_state: ResMut<'w, FleetCommandState>,
    reserve_state: ResMut<'w, EmpireReserveState>,
}

/// Processes Shop purchases, Hangar equip/unequip & upgrades, Weapon Emitters, Shield Modulators,
/// Auto-Rocket CPU tech, Ship Hull swaps, and Dev Bar commands.
/// Runs in `Update` even while [`crate::SimPaused`] is `true` so UI modals respond immediately.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn process_economy_and_loadout_system(
    mut commands: Commands,
    sim_time: Res<Time<Fixed>>,
    active_sector: Res<ActiveSector>,
    config: Res<WorldConfig>,
    mut progression: ResMut<PlayerProgression>,
    mut loadout: ResMut<PlayerLoadout>,
    mut ammo: ResMut<AmmoStock>,
    mut aux: EconomyAuxResources,
    mut msgs: EconomyMessages,
    mut tech_msgs: TechAndModMessages,
    mut quest: QuestTracker,
    mut player_q: Query<
        (
            &Position2D,
            &AimState,
            &LastHitTime,
            &mut Health,
            &mut Shield,
            &mut Combatant,
        ),
        With<Player>,
    >,
    fleet_q: Query<(Entity, &FleetUnit, &Health), (Without<Player>, Without<MiningHub>)>,
    hubs_q: Query<(&MiningHub, &Position2D, &Health), (Without<Player>, Without<FleetUnit>)>,
) {
    let mut hardware_changed = false;
    let mut modulator_changed = false;
    let mut hull_swapped = false;
    let old_base_shield = loadout.effective_base_shield();
    let old_shield_bonus = loadout.stats.total_shield_bonus;

    let (player_in_safe_zone, player_can_swap_loadout) =
        player_q
            .single()
            .ok()
            .map_or((false, false), |(p_pos, _, last_hit, ..)| {
                let in_safe_zone = config.is_in_safe_zone(from_bevy_vec2(p_pos.0));
                let secs_since_damage = (sim_time.elapsed_secs_f64() - last_hit.0) as f32;
                (
                    in_safe_zone,
                    can_switch_shield_modulator(in_safe_zone, secs_since_damage),
                )
            });

    // 1. Developer Debug Commands (processed first so resource grants apply to same-frame purchases)
    for cmd in msgs.dev_cmd.read() {
        match *cmd {
            DevCommandMessage::AddResources { credits, scrap } => {
                progression.credits = progression.credits.saturating_add(credits);
                progression.scrap = progression.scrap.saturating_add(scrap);
            }
            DevCommandMessage::GrantIndustryResources => {
                progression.ore = progression.ore.saturating_add(2_000);
            }
            DevCommandMessage::RefillAllAmmo => {
                ammo.refill_all();
            }
            DevCommandMessage::FullHeal => {
                if let Ok((_, _, _, mut hp, mut shield, _)) = player_q.single_mut() {
                    hp.current = hp.max;
                    shield.current = shield.max;
                }
            }
            DevCommandMessage::SpawnJuggernautNearPlayer => {
                if let Ok((p_pos, ..)) = player_q.single() {
                    let candidate = clamp_to_world_bounds(
                        Position::new(p_pos.0.x - 320.0, p_pos.0.y + 120.0),
                        config.world_bounds(),
                    );
                    let spawn_pos = if config.is_in_safe_zone(candidate) {
                        Vec2::new(config.safe_zone_x - 220.0, config.safe_zone_y + 200.0)
                    } else {
                        to_bevy_vec2(candidate)
                    };
                    spawn_alien_entity(
                        &mut commands,
                        AlienType::Juggernaut,
                        spawn_pos,
                        &mut aux.next_alien_id,
                        &mut aux.rng,
                    );
                }
            }
            DevCommandMessage::SpawnTestFleetWing => {
                if let Ok((p_pos, aim, ..)) = player_q.single() {
                    let max_cmd = hull_command_capacity(loadout.active_hull);
                    let mut used_cmd: u32 = 0;
                    let mut wing_count: usize = 0;
                    let mut total_count: usize = 0;
                    for (_, unit, hp) in &fleet_q {
                        if !is_destroyed(hp.current) {
                            total_count += 1;
                            if unit.assignment == FleetAssignment::FlagshipWing {
                                used_cmd = used_cmd
                                    .saturating_add(fleet_unit_stats(unit.kind).command_cost);
                                wing_count += 1;
                            }
                        }
                    }

                    let wing = [
                        FleetUnitKind::VanguardInterceptor,
                        FleetUnitKind::VanguardInterceptor,
                        FleetUnitKind::AegisSupportDrone,
                        FleetUnitKind::SiegeFrigate,
                    ];
                    let bounds = config.world_bounds();
                    for kind in wing {
                        let cost = fleet_unit_stats(kind).command_cost;
                        if total_count >= MAX_SECTOR_FLEET_UNITS
                            || used_cmd.saturating_add(cost) > max_cmd
                        {
                            continue;
                        }
                        let slot = wing_count;
                        wing_count += 1;
                        total_count += 1;
                        used_cmd = used_cmd.saturating_add(cost);
                        let raw_pos = calculate_escort_slot_position(
                            from_bevy_vec2(p_pos.0),
                            aim.angle,
                            slot,
                            wing_count,
                        );
                        let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                        let order =
                            default_order_for_stance(aux.fleet_state.default_stance, spawn_pos);
                        spawn_fleet_unit(
                            &mut commands,
                            &mut aux.fleet_state,
                            FleetSpawnParams {
                                kind,
                                pos: spawn_pos,
                                heading: aim.angle,
                                slot_index: slot,
                                order,
                                assignment: FleetAssignment::FlagshipWing,
                                hp_override: None,
                                shield_override: None,
                            },
                        );
                    }
                }
            }
            DevCommandMessage::SpawnGarrisonArmy => {
                if let Ok((p_pos, ..)) = player_q.single() {
                    let mut total_count: usize = fleet_q
                        .iter()
                        .filter(|(_, _, hp)| !is_destroyed(hp.current))
                        .count();
                    let nearest_hub = hubs_q
                        .iter()
                        .filter(|(_, _, hp)| !is_destroyed(hp.current))
                        .min_by(|(_, a, _), (_, b, _)| {
                            a.0.distance_squared(p_pos.0)
                                .total_cmp(&b.0.distance_squared(p_pos.0))
                        })
                        .map(|(h, pos, _)| (h.structure_id, pos.0));
                    let (hub_id, anchor) = nearest_hub.unwrap_or((0, p_pos.0));
                    let bounds = config.world_bounds();
                    let composition: [(FleetUnitKind, usize); 3] = [
                        (FleetUnitKind::VanguardInterceptor, 12),
                        (FleetUnitKind::AegisSupportDrone, 4),
                        (FleetUnitKind::SiegeFrigate, 8),
                    ];
                    let mut spawned_idx = 0usize;
                    for (kind, count) in composition {
                        for _ in 0..count {
                            if total_count >= MAX_SECTOR_FLEET_UNITS {
                                break;
                            }
                            let angle = (spawned_idx as f32 / 24.0) * TAU;
                            let radius = 190.0 + ((spawned_idx % 4) as f32) * 28.0;
                            let raw_pos = calculate_garrison_patrol_position(
                                from_bevy_vec2(anchor),
                                angle,
                                radius,
                            );
                            let spawn_pos = to_bevy_vec2(clamp_to_world_bounds(raw_pos, bounds));
                            spawn_fleet_unit(
                                &mut commands,
                                &mut aux.fleet_state,
                                FleetSpawnParams {
                                    kind,
                                    pos: spawn_pos,
                                    heading: angle,
                                    slot_index: total_count,
                                    order: FleetOrder::EscortFlagship,
                                    assignment: FleetAssignment::Garrison {
                                        sector: active_sector.current,
                                        hub_id,
                                    },
                                    hp_override: None,
                                    shield_override: None,
                                },
                            );
                            total_count += 1;
                            spawned_idx += 1;
                        }
                    }
                }
            }
            DevCommandMessage::SpawnBoss(profile_opt) => {
                if let Ok((p_pos, ..)) = player_q.single() {
                    let profile = profile_opt
                        .unwrap_or_else(|| default_boss_for_sector(active_sector.current));
                    let candidate = clamp_to_world_bounds(
                        Position::new(p_pos.0.x - 480.0, p_pos.0.y + 220.0),
                        config.world_bounds(),
                    );
                    let spawn_pos =
                        if config.has_safe_zone && config.safe_zone_rect().contains(candidate) {
                            Vec2::new(
                                (config.safe_zone_x - 320.0).max(160.0),
                                (config.safe_zone_y + 260.0).min(config.height - 160.0),
                            )
                        } else {
                            to_bevy_vec2(candidate)
                        };
                    spawn_boss_entity(
                        &mut commands,
                        profile,
                        spawn_pos,
                        &mut aux.next_alien_id,
                        &mut aux.rng,
                    );
                }
            }
            DevCommandMessage::SkipToDefenseWave10 | DevCommandMessage::WarpToStronghold => {
                // Handled in `process_defense_commands_system` / `process_conquest_commands_system`.
            }
        }
    }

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
        let mut wing: Vec<(usize, u64, Entity, FleetUnitKind, u32)> = fleet_q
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
            player_q.single_mut()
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
