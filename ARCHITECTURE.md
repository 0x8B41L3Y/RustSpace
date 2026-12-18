# Spacegame Architecture Map

Living baseline for AI agents and planners. Keep this file updated whenever modules, core resources, schedule sets, or shared helpers change.

## 1. 3-Crate Dependency Contract

1. **`crates/domain` (pure Rust, zero `bevy` deps):** Gameplay formulas, catalogs, placement validation, AI/boid/raid math, `SpatialGrid`, and versioned save schema/validation (`serde` + `serde_json` only).
2. **`crates/sim` (headless Bevy 0.20.1 ECS, `default-features = false`):** Zero windowing, rendering, or audio deps. Owns all Components, Resources, buffered `Message`s, `FixedUpdate` + `Update` simulation systems, and headless integration tests.
3. **`crates/app` (thin Bevy 0.20.1 client, `bevy_remote`, optional `dev` dynamic linking):** Maps OS input to `sim`, renders procedural `Mesh2d` + HDR `ColorMaterial` + `Gizmos` + VFX + procedural PCM WAV audio, hosts the UI overlay, and handles disk I/O for settings/saves. Zero gameplay rules.

## 2. Current Module Map

### `crates/domain/src/`
- `lib.rs`: Public re-exports (`clamp_f32`, `Faction`, `Position`, `Rect`, `Vec2D`, `Vec2d`, `Velocity`, `WorldBounds`, `SpatialGrid`).
- `models.rs`: Core data models (`+X` right, `+Y` up, CCW radians from `+X`).
- `math.rs` / `spatial.rs`: `f32` vector/angle utilities and uniform 2D `SpatialGrid` for `O(N)` broad-phase queries.
- `config.rs` / `economy.rs`: Compact 12-item catalog (4 Lasers, 4 Shields, 4 Engines), 4 Weapon Emitters (`WeaponEmitterId`), 3 Shield Modulators (`ShieldModulatorId`), reactor cores, ammo packs; buy/sell/upgrade cost math.
- `equipment.rs` / `progression.rs`: Slot & MW reactor grid validation, combat-lock & max-shield helpers (`can_switch_shield_modulator`, `calculate_effective_max_shield`, `next_unlocked_weapon_emitter`), `ShipHullId`s (`2L/2G`..`4L/5G`), permanent system upgrades, and Auto-Rocket CPU tech metadata (`auto_rocket_cpu_cost`).
- `quests.rs`: Teaching quest catalog (`QuestId`, `UiMilestoneKind`, `ContextualHintId`), centralized `QuestReward` table, `QuestStateData`/`QuestProgress`, auto-sort, and pagination.
- `combat.rs` / `projectile.rs`: Damage distribution, SAB drain, spread/homing/cone/EMP geometry.
- `status_effects.rs` / `repair.rs`: Cryo Chill, Acid Corrode, Chain Lightning targeting, hull/shield regen.
- `movement.rs` / `ai.rs` / `spawn.rs` / `loot.rs`: Dash kinematics, alien AI vectors, per-archetype attack cadences & telegraph constants, coordinated squad tables, safe-zone spawn validation, bonus-box & cargo tables + tractor pull.
- `boss.rs`: Reusable 3-phase Boss Engine profiles (`AmberOverseer`, `CrimsonLeviathan`, `GalaxyGateWarden`), phase transition & Phase 1/Phase 2 burst-clamp rules (`clamp_boss_phase_hp`), orbiting Shield Pylon positioning, sweeping beam geometry, and radial barrage math.
- `sector.rs` / `defense.rs`: Multi-sector jump-gate topology (`SectorId`) and Galaxy Gate turret/wave formulas, Wave 10 Warden Boss flag, Gate Clear payout constants, and Galaxy Gate Mastery multipliers (`+15%` turret DMG/Shield & fleet DMG).
- `stronghold.rs`: Fortified Alien Stronghold profiles (`AmberBelt`, `CrimsonRift`), hostile `AlienTurretKind` stats, garrison compositions, liberation & Replay Siege payouts, `+25%` liberated mining bonus, `+15%` Conqueror's Overclock damage buff, raid suppression, and outpost exclusion rules.
- `fleet.rs`: Fleet unit stats, hull command caps, `MAX_SECTOR_FLEET_UNITS`, `MAX_BOID_NEIGHBORS`, boids, formations, sweeps, supply caps.
- `guide.rs`: Programmatic guide sections, quest tips, contextual hints, and tooltips reading live `domain` constants.
- `industry.rs`: Asteroids, Mining Hubs, Factories, placement validation (`can_place_outpost_structure_with_stronghold`), fractional off-screen ore carryover (`step_offscreen_ore_yield_with_bonus`), persistent sector snapshots.
- `empire.rs`: Empire telemetry, unified defender counting (`count_outpost_defenders`), outpost defense ratings (liberation-aware), and off-screen raid resolution math.
- `save/` (`mod.rs`, `validate.rs`) / `settings.rs`: Checksummed `SaveData` + `decode_and_validate_save` / `validate_and_normalize_save_data` (`SAVE_FORMAT_VERSION = 7`, including `liberated_sectors`, `ore_remainder`, and `quest_state`); display, HUD (`HudSettings`, `MinimapSize`, world/minimap coord helpers), tooltip/hint toggles, and audio settings model.

### `crates/sim/src/` & `crates/sim/tests/`
- `lib.rs`: `SimPlugin` (`SIM_FIXED_HZ = 60.0`), resource/reflection/message setup, `FixedUpdate` + `Update` schedule wiring.
- `components.rs`: All ECS components (`Player`, `Combatant`, `CombatDamageTimer`, `SectorScoped`, `SquadMember`, `SwarmerLunge`, `JuggernautBarrage`, `SniperTelegraph`, `Boss`, `BossSweepingBeam`, `BossShieldPylon`, `StrongholdCore`, `StrongholdShieldPylon`, `AlienDefenseTurret`, `StrongholdGarrisonMember`, `FleetUnit`, `AlliedShieldTether`, `ShieldTether`, `MiningHub`, `OutpostFactory`, etc.).
- `resources/`:
  - `mod.rs`: Submodule declarations and `pub` re-exports so all `sim::*` and `crate::resources::*` paths remain unchanged.
  - `player.rs`: Player input/loadout/progression (`PlayerInput`, `PlayerLoadout`, `PlayerProgression`, `AmmoStock`, `SimPaused`).
  - `quests.rs`: Teaching quest state and toast queue (`QuestState`, `PendingQuestToasts`).
  - `world.rs`: Active sector, spatial index, RNG/ID counters, and sim clock/tick resources (`ActiveSector`, `SpatialIndex`, `SimRng`, `NextAlienId`, `NextSquadId`, `WorldConfig`, `SimClockTimers`, `SimTickCounter`, pending respawn queues).
  - `empire.rs`: Persistent sector registry, fleet command/transit/reserve state, and overview cache (`SectorRegistry`, `PersistentSectorData`, `FleetCommandState`, `FleetTransitRegistry`, `EmpireReserveState`, `EmpireOverviewCache`).
  - `conquest.rs`: Defense Gate waves, sector raids, and stronghold conquest state (`DefensePhase`, `DefenseWaveState`, `SectorRaidState`, `ActiveOffscreenRaid`, `ActiveStrongholdBoss`, `ConquestState`).
- `messages.rs`: All buffered Bevy 0.20 `Message` types for combat, boss phase/pylon/defeat & attack telegraph cues, stronghold barrier/core/liberation & replay siege commands, economy (`OreDepositedMessage`, `OffscreenOreDepositedMessage`), fleet (`IssueStanceOrderMessage` for non-RTS full-wing stance orders alongside `IssueFleetOrderMessage` and `SetFleetStanceMessage`), sweeps, defense, outposts, quests/hints (`UiMilestoneMessage`, `ClaimQuestMessage`, `ClaimAllQuestsMessage`, `PinQuestMessage`, `MarkHintSeenMessage`, `ResetHintsMessage`), and save/load.
- `systems/mod.rs`: `SimSet`, `SimUpdateSet`, `sim_is_playing`, `increment_sim_tick`, `rebuild_spatial_index_system`, `spawn_initial_world`, `sync_position_to_transform_system`.
- `systems/player.rs`: Player movement, Micro-Warp Dash, aiming, and auto-repair.
- `systems/weapons.rs` / `projectiles.rs`: Player weapons & abilities; laser/homing rocket stepping.
- `systems/combat/`:
  - `mod.rs`: Submodule declarations and `pub` / `pub(crate)` re-exports (`apply_combat_hit`, `CombatHitMessages`, `CombatantHitQuery`, `alien_destruction_system`, `player_death_and_respawn_system`, `PlayerRespawnResources`, `entity_shield_and_fleet_repair_system`).
  - `damage.rs`: `apply_combat_hit` (direct damage, SAB shield drain, status effects, Reactive Shield Thorns retaliation, and Arc Chain Lightning jumps), `CombatantHitQuery`, and `CombatHitMessages`.
  - `destruction.rs`: `alien_destruction_system` (rewards, kill-heal, cargo drops, respawn scheduling) and `player_death_and_respawn_system` (`PlayerRespawnResources`, Frontier Bay transition, telegraph cleanup).
  - `repair.rs`: `entity_shield_and_fleet_repair_system` (out-of-combat shield regen and allied fleet hull repair).
- `systems/npc_roles.rs`: `AegisWeaver`/`HiveCarrier`/`Sapper`/ambient ships.
- `systems/boss/`:
  - `mod.rs`: Submodule declarations, `pub` re-exports, `spawn_boss_entity`, and `spawn_boss_entity_scaled`.
  - `ai.rs`: `BossAiScratch`, `BossEventMessages`, `boss_ai_and_phase_system` (3-phase transitions, Shield Pylon spawning/orbits/lockdown, sweeping beams, volleys, Phase 3 radial barrages).
  - `destruction.rs`: `BossDestructScratch`, `boss_and_pylon_destruction_system` (defeat rewards, cargo drops, orphaned pylon cleanup).
- `systems/ai/`:
  - `mod.rs`: Submodule declarations and `pub` re-exports (`alien_ai_system`, `alien_respawn_system`, `tick_status_effects_system`, `AlienAiScratch`).
  - `status_effects.rs`: `tick_status_effects_system` (Cryo Chill / Acid Corrode ticking, pruning, and 1.0s DoT respecting Boss/Core invulnerability and phase clamps).
  - `movement.rs`: `AlienAiScratch`, shared `900px` squad aggro propagation, `SpatialIndex`-backed `find_nearest_hostile_target`, behavior selection, safe-zone retreat, and orbit/chase/wander steering.
  - `attacks.rs`: Per-archetype telegraph charge/lock-on and firing (Sniper lock, Swarmer lunge + snap burst, Juggernaut barrage, Skirmisher fan, HiveCarrier/Mite/AegisWeaver/Sapper bolts).
  - `respawn.rs`: `alien_respawn_system` (coordinated squad packs and loose respawn director respecting sector caps and liberation delays).
- `systems/economy.rs`: Shop/hangar/dev commands.
- `systems/defense/`:
  - `mod.rs`: Galaxy Gate Wave Director, Wave 10 `GalaxyGateWarden` boss finale, `DefensePhase::Victory` payout & Mastery unlock, `ExtractDefenseGateMessage` vs `ContinueDefenseEndlessMessage`, `DevCommandMessage::SkipToDefenseWave10`, and safe evacuation.
  - `turrets.rs`: `defense_turret_system` (`Local<TurretAiScratch>`, Mastery damage scaling, invulnerable Phase 2 Boss filtering) and `defense_turret_destruction_system`.
- `systems/sectors.rs`: Jump gates, sector teardown/reposition helpers, and tractor-beam loot collection.
- `systems/stronghold/`:
  - `mod.rs`: `spawn_sector_stronghold`, `process_conquest_commands_system`, `stronghold_director_system` (`StrongholdAiScratch` — Shield Pylon orbits, barrier unlock, garrison scramble & capped reinforcements), and `stronghold_destruction_and_liberation_system` (Core-to-Boss finale, Sector Liberation rewards, raid suppression, Replay Siege payouts).
  - `turrets.rs`: `alien_defense_turret_system` (`AlienTurretScratch` hostile Plasma Battery & Beam Pylon targeting/firing).
- `systems/quests.rs`: `process_quest_commands_system` (consuming live and `OffscreenOreDepositedMessage` ore events), `award_quest_reward`, `notify_quest_completed`, and `sync_retroactive_quests`.
- `systems/save_load.rs`: `SaveSnapshotInput`, `extract_save_data`, `extract_save_data_from_world`, and `save_load_system`.
- `systems/fleet/`:
  - `mod.rs`: Shared `FleetSpawnParams`, `spawn_fleet_unit`, `default_order_for_stance`.
  - `commands.rs`: Recruitment, dismissal, stances + `IssueStanceOrderMessage` full-wing stances, RTS orders, garrison assignment/recall, destruction.
  - `ai.rs` + `ai_goals.rs`: 200+ unit boids (`FleetAiScratch`), sweep/garrison/RTS goals, weapon fire, in-place `AlliedShieldTether` updates.
  - `sweep.rs`: Sector Sweep commands and periodic auto-reinforcement director.
  - `transit.rs`: Cross-sector squad travel timer, arrival deployment, and reserve overflow routing.
- `systems/industry/`:
  - `mod.rs`: `tick_sector_registry_clock_system`, `count_total_empire_supply_and_cap`, orphaned factory rebinding.
  - `commands.rs` / `logistics.rs`: Build/sell/upgrade/recipe/repair; reserve deploy/recall, pause/output toggles, full-outpost repair.
  - `production.rs`: Active Mining Bots (`MiningBotScratch`) and active `OutpostFactory` production.
  - `background.rs`: 5s off-screen catch-up production/regen & active structure/bot destruction.
  - `raids.rs`: Contested-sector threat, live/off-screen raids, and seamless live-join promotion on warp.
  - `overview.rs`: 0.5s `EmpireOverviewCache` snapshot refresh & bottleneck alerts.
  - `spawns.rs`: Outpost/asteroid spawners and `SectorRegistry` snapshot/restore helpers.
- `tests/common/mod.rs` + 24 integration test suites: Shared headless `App` harness (`build_headless_sim_app`, `step_ticks`, `warp_to_sector`), including `stronghold_conquest.rs` and `quests_sim.rs`.

### `crates/app/src/`
- `main.rs`: `AppSet`, `DefaultPlugins`, `RemotePlugin`, `Startup` + `Update` orchestration.
- `input/` / `camera.rs`: `ControlMode`, `FleetSelection`, OS-to-`sim` input bridging, and decoupled zoom/pan/shake.
  - `input/mod.rs`: `ControlMode`, `FleetSelection` (selection set, marquee drag, control groups), `toggle_control_mode`, and shared drag/click constants; `pub` re-exports keep all `crate::input::*` imports unchanged.
  - `input/pilot.rs`: `toggle_control_mode_system` (`Tab`) and `bridge_os_input` (WASD/thrust, cursor aim, ammo/emitter/weapon hotkeys, skills, jump gate).
  - `input/rts.rs`: `tactical_rts_input_system` (marquee box selection, control groups `Ctrl+1–4` / `1–4`, move/attack-move/focus/garrison orders, inspector clicks, and structure/turret build placement).
- `settings.rs`: `DisplaySettingsPlugin` (UI scale, bloom, VSync/FPS pacer, settings persistence, FPS overlay).
- `save_io.rs`: `SavePersistencePlugin` (startup autoload, atomic autosave/export/import via `extract_save_data_from_world` so live `QuestState` progress is persisted, reset cleanup).
- `meshes.rs` / `visuals/` / `boss_visuals.rs` / `stronghold_visuals.rs` / `backdrop.rs`: Shared `build_2d_mesh` + procedural meshes, `VectorAssets`, `BossVectorAssets`, `StrongholdVectorAssets`, & pre-allocated `BackdropAssets` palettes, Boss/Pylon/Stronghold hit-flash & `ViewportAabb`-culled gizmos, `ViewportAabb`-culled `NpcNameplate` (`Text2d`), parallax starfield & sector backdrops.
  - `visuals/mod.rs`: Submodule declarations and `pub` re-exports (callers keep `crate::visuals::*` imports).
  - `visuals/assets.rs`: `VectorAssets` resource and `Startup` init of shared procedural meshes and HDR `ColorMaterial` palettes.
  - `visuals/attach_ships.rs` / `visuals/attach_world.rs`: `Added<...>` visual attachment systems for player/fleet/aliens/ambient ships (ships) and projectiles, rockets, mines, warp core, gates, loot, asteroids, hubs, bots, factories, and turrets (world).
  - `visuals/nameplates.rs`: `NpcNameplate`, `NameplateCache`, `HasNameplate`, and `ViewportAabb`-culled `Text2d` nameplate spawn/sync systems.
  - `visuals/animate.rs`: Ship/alien orientation, status/hit-flash `MeshMaterial2d` swaps, gate/loot/mine/weaver animations, and fixed-rate player thruster exhaust.
- `gizmos/` / `vfx/`: `ViewportAabb`-culled gizmos with `BuildGhostScratch`; capped `CombatVfxPlugin` (`OutpostStructurePlacedMessage` rings).
  - `gizmos/mod.rs`: `ViewportAabb`, `compute_visible_aabb_with_margin`, `BuildGhostScratch`, and `pub` re-exports (`GizmoWorldState`, `draw_world_gizmos`).
  - `gizmos/world.rs`: `GizmoWorldState` and `draw_world_gizmos` (safe zone, tactical grid, gate spokes, HP/shield bars, selection rings/orders, tethers, miners/factories, proximity mines).
  - `gizmos/build_ghost.rs`: `draw_build_ghost_gizmos` (outpost/turret placement ghosts, range/perimeter/tether rings, asteroid highlights).
  - `vfx/mod.rs`: `CombatVfxPlugin`, shared VFX components/constants, `VfxAssets`/`VfxRng`, `alien_class_hdr_color`, procedural shard meshes, and `pub` re-exports.
  - `vfx/spawners.rs`: Message-driven combat VFX (hits/shield ripples, hull-shatter debris, dash/rocket embers, beams, sector/mine/wave rings).
  - `vfx/boss_vfx.rs`: Boss phase/pylon/lockdown/defeat and Stronghold barrier/core VFX.
  - `vfx/floating_text.rs`: Floating damage/loot/ore/production text spawning plus drift/fade animation.
  - `vfx/animate.rs`: Per-frame expanding-ring, beam, particle, debris, and shield-ripple animation/despawn.
- `audio/`:
  - `mod.rs`: `ProceduralAudioPlugin` (44.1 kHz PCM WAV synth startup init with full `drain_any` message draining), `AudioCategory`, `SoundId`, `UiSoundEvent`, `SynthAudioAssets`, and `AudioCooldowns`.
  - `systems.rs`: Polyphony-throttled combat/world, boss/telegraph, raid-alert, and UI audio routing systems.
  - `synth/mod.rs` + `weapons.rs` / `explosions.rs` / `abilities.rs` / `feedback.rs` / `boss.rs`: Pure procedural PCM synthesis, RIFF/WAVE encoding, DSP helpers, and WAV validity tests.
- `ui/mod.rs` / `theme.rs` / `widgets.rs` / `modals.rs`: `GameUiPlugin`, `UiState`, `UiAction`, `BlocksWorldInput` + `UiBlockQuery` / `ui_blocks_world_input`, `UiScrollable` + `scroll_ui_containers_system` (mouse-wheel modal list scrolling), `player_can_swap_loadout`, `compute_live_empire_supply`, shared builders, dirty-flag modal lifecycle (quantized transit signature) & guarded hotkeys.
- `ui/hud/`:
  - `mod.rs`: `HudAnimationState`, `set_text_if_changed`.
  - `spawn.rs` / `spawn_panels.rs`: Main HUD layout, Defense/Outpost build bars, tactical Hub/Factory inspector shells.
  - `spawn_bars.rs`: Top-of-screen control-mode pill, defense wave & raid alert banners, Boss HUD bar shell, and reusable telemetry bar track builder.
  - `telemetry.rs`: Quantized `HudTelemetryCache` bars, action bar cooldowns/ammo, jump-gate prompt.
  - `bars.rs` / `boss_bar.rs` / `inspectors.rs` / `quests_hud.rs`: Mode/stance/defense/outpost bars; top-of-screen Boss HUD Bar (phase, shield lockdown pylon counter, HP/shield bars); Hub/Factory inspectors & raid banner; `QUESTS [L]` badge button & collapsible pinned quest tracker.
- `ui/actions/`: `mod.rs` (pointer-click observer + nav/fleet/defense), `fleet_defense.rs` (`IssueStanceOrderMessage` stance orders + tactical-view milestones), `quests.rs` (quest paging derived from `QUEST_COUNT`/`QUESTS_PER_PAGE`, claim guards, hint dismissal), `shop_hangar.rs`, `outpost.rs`, `empire.rs`.
- `ui/shop/` (`mod.rs`, `cards.rs`) / `hangar.rs` / `empire_modal/` (`mod.rs`, `outposts.rs`, `economy.rs`, `operations.rs`) / `quests_modal/` (`mod.rs`, `quests_tab.rs`, `guide_tab.rs`) / `victory_modal.rs` / `settings_modal/` (`mod.rs`, `display_hud.rs`, `audio_save.rs`): Tabbed modal UI builders (including `[L]` 2-tab `QUESTS` & `GUIDE` modal, Conquest status & `[REPLAY SIEGE]` controls, and Galaxy Defense Gate Cleared Victory modal). `ui/shop/cards.rs` accepts an optional `UiTooltip` on shop/wide cards (defaulting to title + stats/subtitle); `ui/shop/mod.rs` supplies programmatic `domain::guide` tooltips for fleet units, weapon emitters, shield modulators, and ammo packs, and `hangar.rs` formats live `UPGRADE_STAT_MULTIPLIER` / `MAX_UPGRADE_TIER` upgrade tooltips.
- `ui/minimap/`:
  - `mod.rs`: Minimap components/resources (`MinimapBlipPool`, `MinimapPanState`, blip query/system-param types) and `pub`/`pub(super)` re-exports.
  - `spawn.rs`: Minimap container/overlay spawning, resize/layout sync, and Tactical/Pilot click-to-pan input.
  - `blips.rs`: Pooled minimap blip positioning/visibility updates, camera viewport frame, player dot, and autopilot waypoint marker/line.
- `ui/alerts.rs` / `toast.rs` / `tooltips.rs` / `hints.rs` / `dev_bar.rs`: Alert stack (`HudAlertFeed`), toasts (including combined quest-ready toasts), pooled `UiTooltip` hover overlay (`GlobalZIndex(60)`), one-shot `ContextualHintId` card (`show_hints`) anchored bottom-left (`left: 12px`, `bottom: 160px`, `GlobalZIndex(55)` above modals and below tooltips) with a deduped `UiState::pending_hints` queue, suppression reset when `seen_hints` is empty, and `Pickable::IGNORE` on non-interactive descendants; collapsible dev bar.

## 3. Schedule & Ordering Pipeline

- **`FixedUpdate` (60 Hz `SIM_FIXED_HZ`, all systems `.run_if(sim_is_playing)`):**
  1. `SimSet::Input`: `increment_sim_tick -> tick_sector_registry_clock_system`
  2. `SimSet::Movement`: `player_movement_and_dash_system -> jump_gate_system`
  3. `SimSet::Aiming`: `player_aiming_system`
  4. `SimSet::Weapons`: `rebuild_spatial_index_system -> player_weapons_and_abilities_system -> defense_turret_system -> alien_defense_turret_system`
  5. `SimSet::Projectiles`: `step_projectiles_system -> step_homing_rockets_system`
  6. `SimSet::Ai`: `tick_status_effects_system -> alien_ai_system -> aegis_weaver_support_system -> hive_carrier_spawn_system -> sapper_mine_system -> boss_ai_and_phase_system -> stronghold_director_system -> fleet_ai_system -> fleet_transit_system -> sector_sweep_reinforce_system -> mining_hub_and_bots_system -> outpost_factory_production_system -> background_sector_production_system -> sector_base_raid_system -> refresh_empire_overview_system -> defense_wave_director_system -> ambient_ships_system`
  7. `SimSet::Combat`: `alien_destruction_system -> boss_and_pylon_destruction_system -> stronghold_destruction_and_liberation_system -> fleet_destruction_system -> defense_turret_destruction_system -> outpost_destruction_system -> mining_bot_destruction_system -> player_death_and_respawn_system`
  8. `SimSet::Repair`: `player_auto_repair_system -> entity_shield_and_fleet_repair_system`
  9. `SimSet::Cleanup`: `alien_respawn_system -> step_loot_and_tractor_system -> sync_position_to_transform_system`
- **`Update` (deterministic cross-plugin chain):**
  1. `AppSet::Input`: `toggle_control_mode_system -> bridge_os_input -> tactical_rts_input_system`
  2. `SimUpdateSet`: `process_economy_and_loadout_system -> process_fleet_commands_system -> process_sector_sweep_commands_system -> process_defense_commands_system -> process_outpost_commands_system -> process_conquest_commands_system -> process_quest_commands_system -> handle_save_ui_commands_system -> save_load_system` (runs even while paused)
  3. `AppSet::Camera`: camera zoom/pan/follow + display camera sync
  4. `AppSet::VisualSync`: backdrop, mesh/material attach, animations, `NpcNameplate`, gizmos
  5. `AppSet::Vfx`: `CombatVfxPlugin`
  6. `AppSet::Ui`: `GameUiPlugin`, `autosave_system`, settings UI/FPS pacer
  7. `AppSet::Audio`: `ProceduralAudioPlugin` (consumes messages last)
- **`Startup`:** `startup_autoload_system` runs `.after(sim::systems::spawn_initial_world)`.

## 4. Mandatory Reusable Primitives & Patterns

- **Combat & Scale:** `Faction`, `Combatant`, `CombatDamageTimer`, `SpatialIndex` (rebuilt once/tick in `SimSet::Weapons`), `MAX_SECTOR_FLEET_UNITS` (`200`), `MAX_BOID_NEIGHBORS` (`10`), `Local<...>` scratch buffers (`FleetAiScratch`, `MiningBotScratch`, `ActiveFactoryScratch`, `RaidTickScratch`, `ProjectileStepScratch`, `HomingRocketScratch`, `AlienAiScratch`, `BossAiScratch`, `TurretAiScratch`, `AlienTurretScratch`, `StrongholdAiScratch`) for zero per-tick allocations, and in-place tether updates (`AlliedShieldTether` / `ShieldTether` mutated directly; `insert`/`remove` only on state transitions).
- **Entity Lifecycle:** Tag all non-player sector entities with `SectorScoped`. Reuse `systems/sectors.rs` helpers (`despawn_sector_scoped`, `despawn_non_wing_fleet_units`, `reposition_flagship_wing`, `populate_sector_entities`) and `WorldResetEntityFilter` in `save_load.rs`.
- **Active vs. Off-Screen Parity:** `SectorRegistry` (`PersistentSectorData`) persists off-screen sectors. Both active and off-screen loops must share pure `domain` helpers (`step_factory_cycle`, `step_offscreen_ore_yield_with_bonus`, `factory_has_power`, `structure_max_pools`, `structure_max_pools_with_mastery`, `turret_damage_mult`, `turret_shield_mult`, `fleet_damage_mult`, `calculate_out_of_combat_regen`, `turret_belongs_to_hub`, `factory_belongs_to_hub`, `structure_belongs_to_outpost`, `calculate_global_supply_cap`, `count_outpost_defenders`, `calculate_defender_power`, `calculate_offscreen_raid_step`, `MAX_SECTOR_FLEET_UNITS`) plus `count_total_empire_supply_and_cap` and `collect_offscreen_raids_for_save`. Put 60 Hz timers in `SimClockTimers` (never mutate `SectorRegistry` every tick) and gate UI refreshes on `EmpireOverviewCache.revision` (0.5s cadence).
- **UI & Client Hygiene:**
  - Build modals/cards/buttons via `ui/widgets.rs` (`spawn_modal_shell`, `spawn_styled_button`, `spawn_styled_button_with`, `spawn_small_button`, `spawn_card`, `spawn_stat_row`); always attach `Pickable::IGNORE` on non-interactive child `Text` inside clickable buttons.
  - Guard HUD text updates with `set_text_if_changed` + quantized `Local<HudTelemetryCache>`.
  - Mutate RTS selection only through `FleetSelection` (`HashSet`-backed `is_selected`, `set_selected`, `add_selected`, `toggle_selected`, `clear_selected`, `prune_id`, `retain_live_ids`).
  - Reuse `VectorAssets` and `BackdropAssets` shared material/mesh handles (never `materials.add`/`meshes.add` in `Update`), `MinimapBlipPool` for minimap dots, `ViewportAabb`-culled `Gizmos` and `NpcNameplate`s (`NameplateCache` + `HasNameplate`), and `BlocksWorldInput` + `Hovered` on opaque HUD panels so clicks never leak into world fire/RTS selection.
- **Persistence (Pre-Launch Policy):** `SAVE_FORMAT_VERSION = 7`. Breaking schema changes bump `SAVE_FORMAT_VERSION` cleanly without legacy migration shims until launch. Live persistence in `save_io.rs` snapshots via `extract_save_data_from_world` (which copies `QuestState::data`, including seen hints), while headless helpers use `SaveSnapshotInput` -> `extract_save_data`; validate via `decode_and_validate_save` / `validate_and_normalize_save_data`. Reset/import MUST clear both sim (`save_load_system`) and all app transient state (`clear_transient_client_state` in `save_io.rs`: `UiState` including `active_hint`/`pending_hints`, `FleetSelection`, `HudAlertFeed`, `ControlMode::Pilot`, `MinimapPanState`, `HudAnimationState`, `LiveCameraState`).

## 5. Testing & Verification Gate

- Run `./scripts/verify.sh` (auto-wraps in `rust-dev` Distrobox) to enforce all 6 checks: `python3 scripts/check_guardrails.py` (pinned to `scripts/guardrail_baselines.json`), `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p domain`, `cargo test -p sim`, `cargo test -p app`.
- New `sim` integration tests must use `crates/sim/tests/common/mod.rs` (`build_headless_sim_app`, `step_ticks`, `warp_to_sector`), which enables `SingleThreadedExecutor`, `ambiguity_detection: LogLevel::Error`, and randomized `shuffle_seed` on `FixedUpdate`.
