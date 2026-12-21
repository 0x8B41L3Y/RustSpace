# Spacegame Architecture Map

Living baseline for AI agents and planners. Keep this file updated whenever modules, core resources, schedule sets, or shared helpers change.

## 1. 3-Crate Dependency Contract

1. **`crates/domain` (pure Rust, zero `bevy` deps):** Gameplay formulas, catalogs, placement validation, AI/boid/raid math, `SpatialGrid`, and versioned save schema/validation (`serde` + `serde_json` only).
2. **`crates/sim` (headless Bevy 0.20.1 ECS, `default-features = false`):** Zero windowing, rendering, or audio deps. Owns all Components, Resources, buffered `Message`s, `FixedUpdate` + `Update` simulation systems, and headless integration tests.
3. **`crates/app` (thin Bevy 0.20.1 client, optional `dev` feature for `dynamic_linking` + `bevy_remote`):** Maps OS input to `sim`, renders procedural `Mesh2d` + HDR `ColorMaterial` + `Gizmos` + VFX + procedural PCM WAV audio, hosts the UI overlay, and handles disk I/O for settings/saves. Zero gameplay rules.

## 2. Current Module Map

### `crates/domain/src/`
- `lib.rs`: Public re-exports (`clamp_f32`, `Faction`, `Position`, `Rect`, `Vec2D`, `Vec2d`, `Velocity`, `WorldBounds`, `SpatialGrid`).
- `models.rs`: Core data models (`+X` right, `+Y` up, CCW radians from `+X`).
- `math.rs` / `spatial.rs`: `f32` vector/angle utilities and uniform 2D `SpatialGrid` for `O(N)` broad-phase queries.
- `config/` (`mod.rs`, `catalog.rs`) / `economy.rs`: Core world/combat/ammo/alien constants (`mod.rs`), compact 12-item catalog (4 Lasers, 4 Shields, 4 Engines), 4 Weapon Emitters (`WeaponEmitterId`), 3 Shield Modulators (`ShieldModulatorId`), reactor cores, and ammo packs (`catalog.rs`); buy/sell/upgrade cost math (`economy.rs`).
- `equipment.rs` / `progression.rs`: Slot & MW reactor grid validation, combat-lock & max-shield helpers (`can_switch_shield_modulator`, `calculate_effective_max_shield`, `next_unlocked_weapon_emitter`), `ShipHullId`s (`2L/2G`..`4L/5G`), permanent system upgrades, and Auto-Rocket CPU tech metadata (`auto_rocket_cpu_cost`).
- `quests.rs`: Teaching quest catalog (`QuestId`, `UiMilestoneKind`, `ContextualHintId`), centralized `QuestReward` table, `QuestStateData`/`QuestProgress`, auto-sort, and pagination.
- `combat.rs` / `projectile.rs`: Damage distribution, SAB drain, spread/homing/cone/EMP geometry.
- `status_effects.rs` / `repair.rs`: Cryo Chill, Acid Corrode, Chain Lightning targeting, hull/shield regen.
- `movement.rs` / `ai.rs` / `spawn.rs` / `loot.rs`: Dash kinematics, alien AI vectors, per-archetype attack cadences & telegraph constants, coordinated squad tables, safe-zone spawn validation, bonus-box & cargo tables + tractor pull.
- `boss.rs`: Reusable 3-phase Boss Engine profiles (`AmberOverseer`, `CrimsonLeviathan`, `GalaxyGateWarden`), phase transition & Phase 1/Phase 2 burst-clamp rules (`clamp_boss_phase_hp`), orbiting Shield Pylon positioning, sweeping beam geometry, and radial barrage math.
- `sector.rs` / `defense.rs`: Multi-sector jump-gate topology (`SectorId`) and Galaxy Gate turret/wave formulas, Wave 10 Warden Boss flag, Gate Clear payout constants, and Galaxy Gate Mastery multipliers (`+15%` turret DMG/Shield & fleet DMG).
- `stronghold.rs`: Fortified Alien Stronghold profiles (`AmberBelt`, `CrimsonRift`), hostile `AlienTurretKind` stats, garrison compositions, liberation & Replay Siege payouts, `+25%` liberated mining bonus, `+15%` Conqueror's Overclock damage buff, raid suppression, and outpost exclusion rules.
- `fleet/` (`mod.rs`, `pools.rs`, `kinematics.rs`): Canonical `FleetUnitKind` / `ALL_FLEET_UNIT_KINDS` data-driven `FleetUnitStats` table (`fleet_unit_stats`), hull command caps, `MAX_SECTOR_FLEET_UNITS`, supply caps (`mod.rs`); kind-indexed `EmpireReservePool`, `SectorSweepOrder`, sweep reinforcement & `TransitSquad` helpers (`pools.rs`); `MAX_BOID_NEIGHBORS`, boids, formations, and transit durations (`kinematics.rs`).
- `guide.rs`: Programmatic guide sections, quest tips, contextual hints, and tooltips reading live `domain` constants.
- `industry/` (`mod.rs`, `asteroids.rs`, `factories.rs`, `placement.rs`, `raids.rs`): Shared outpost enums/constants & re-exports (`mod.rs`), deterministic per-sector asteroid layouts & fractional off-screen ore carryover (`asteroids.rs`, `step_offscreen_ore_yield_with_bonus`), Mining Hub tiers, factory/forge/shipyard recipes & repair/refund rules (`factories.rs`), placement validation (`placement.rs`, `can_place_outpost_structure_with_stronghold`), and contested-sector raid threat/plans & persistent sector snapshots (`raids.rs`).
- `empire.rs`: Empire telemetry, unified defender counting (`count_outpost_defenders`), outpost defense ratings (liberation-aware), and off-screen raid resolution math.
- `save/` (`mod.rs`, `validate.rs`) / `settings/` (`mod.rs`, `graphics.rs`): Checksummed `SaveData` + `decode_and_validate_save` / `validate_and_normalize_save_data` (including `liberated_sectors`, `ore_remainder`, and `quest_state`); display, graphics presets & granular visual settings (`GraphicsPreset`, `GraphicsSettings`), HUD (`HudSettings`, `MinimapSize`, world/minimap coord helpers), tooltip/hint toggles, and audio settings model.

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
- `messages.rs`: All buffered Bevy 0.20 `Message` types for combat, boss/stronghold, economy, fleet/stances, sweeps, defense, outposts, quests/hints, and save/load.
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
- `systems/economy/` (`mod.rs`, `dev_commands.rs`): Shop/hangar/hull/loadout command processor (`mod.rs`) and Dev Bar command handler (`dev_commands.rs`).
- `systems/defense/`:
  - `mod.rs`: Galaxy Gate Wave Director, Wave 10 `GalaxyGateWarden` boss finale, `DefensePhase::Victory` payout & Mastery unlock, `ExtractDefenseGateMessage` vs `ContinueDefenseEndlessMessage`, `DevCommandMessage::SkipToDefenseWave10`.
  - `cleanup.rs`: `evacuate_defense_gate_to_frontier_bay` safe evacuation and `despawn_hostile_arena_hazards` Victory-transition projectile/mine cleanup.
  - `turrets.rs`: `defense_turret_system` (`Local<TurretAiScratch>`, Mastery damage scaling, invulnerable Phase 2 Boss filtering) and `defense_turret_destruction_system`.
- `systems/sectors.rs`: Jump gates, sector teardown/reposition helpers, and tractor-beam loot collection.
- `systems/stronghold/`:
  - `mod.rs`: `spawn_sector_stronghold`, `process_conquest_commands_system`, `stronghold_director_system` (`StrongholdAiScratch` — Shield Pylon orbits, barrier unlock, garrison scramble & capped reinforcements).
  - `destruction.rs`: `stronghold_destruction_and_liberation_system` (Core-to-Boss finale, Sector Liberation rewards, raid suppression, Replay Siege payouts).
  - `turrets.rs`: `alien_defense_turret_system` (`AlienTurretScratch` hostile Plasma Battery & Beam Pylon targeting/firing).
- `systems/quests.rs`: `process_quest_commands_system` (consuming live and `OffscreenOreDepositedMessage` ore events), `award_quest_reward`, `notify_quest_completed`, and `sync_retroactive_quests`.
- `systems/save_load.rs`: `SaveSnapshotInput`, `extract_save_data`, `extract_save_data_from_world`, and `save_load_system`.
- `systems/fleet/`:
  - `mod.rs`: Shared `FleetSpawnParams`, `spawn_fleet_unit`, `default_order_for_stance`, and `fleet_destruction_system`.
  - `commands.rs`: Recruitment, dismissal, stances + `IssueStanceOrderMessage` full-wing stances, RTS orders, garrison assignment/recall, cross-sector transit dispatch.
  - `ai.rs` + `ai_goals.rs`: 200+ unit boids (`FleetAiScratch`), sweep/garrison/RTS goals, weapon fire, in-place `AlliedShieldTether` updates.
  - `sweep.rs`: Sector Sweep commands and periodic auto-reinforcement director.
  - `transit.rs`: Cross-sector squad travel timer, arrival deployment, and reserve overflow routing.
- `systems/industry/`:
  - `mod.rs`: `tick_sector_registry_clock_system`, `count_total_empire_supply_and_cap`, orphaned factory rebinding.
  - `commands.rs` / `logistics.rs`: Build/sell/upgrade/recipe/repair; reserve deploy/recall, pause/output toggles, full-outpost repair.
  - `production.rs`: Active Mining Bots (`MiningBotScratch`) and active `OutpostFactory` production.
  - `background.rs`: 5s off-screen catch-up production/regen & active structure/bot destruction.
  - `raids.rs` / `raid_transitions.rs`: Contested-sector threat (`0.5s` `SimClockTimers` accumulator), live/off-screen raids, live-to-off-screen demotion on warp/death/save, and seamless live-join promotion on warp.
  - `overview.rs`: 0.5s `EmpireOverviewCache` snapshot refresh & bottleneck alerts.
  - `spawns.rs`: Outpost/asteroid spawners and `SectorRegistry` snapshot/restore helpers.
- `tests/sim_integration.rs` + `tests/common/mod.rs` + `tests/suites/` (28 integration suites in 1 binary): Shared headless `App` harness (`build_headless_sim_app`, `step_ticks`, `clear_all_aliens`, `warp_to_sector`), including `stronghold_conquest.rs`, `quests_sim.rs`, `freeze_soak.rs`, and `coverage_gaps.rs`.

### `crates/app/src/` & `crates/app/tests/`
- `lib.rs` / `main.rs`: Library root exporting `AppSet`, `run()`, `#[cfg(feature = "dev")]` `RemotePlugin`/`RemoteHttpPlugin` + reflected `AppExit`, and `pub` client test surfaces (`ui`, `input`, `camera`, `settings`, `save_io`, `audio`); thin `main.rs` delegates to `app::run()`.
- `input/` / `camera.rs`: `ControlMode`, `FleetSelection`, OS-to-`sim` input bridging, and decoupled zoom/pan/shake.
  - `input/mod.rs`: `ControlMode`, `FleetSelection` (selection set, marquee drag, control groups), `toggle_control_mode`, and shared drag/click constants; `pub` re-exports keep all `crate::input::*` imports unchanged.
  - `input/pilot.rs`: `toggle_control_mode_system` (`Tab`) and `bridge_os_input` (WASD/thrust, cursor aim, ammo/emitter/weapon hotkeys, skills, jump gate).
  - `input/rts.rs`: `tactical_rts_input_system` (marquee box selection, control groups `Ctrl+1–4` / `1–4`, move/attack-move/focus/garrison orders, inspector clicks, and structure/turret build placement).
- `settings.rs`: `DisplaySettingsPlugin` (UI scale, bloom, VSync/FPS pacer, settings persistence, FPS overlay).
- `save_io.rs`: `SavePersistencePlugin` with injectable `SaveStorageConfig` (`saves_dir`, defaulting to `./saves/`) for isolated headless tests, startup autoload, atomic autosave/export/import via `extract_save_data_from_world` so live `QuestState` progress is persisted, and `pub clear_transient_client_state` reset cleanup.
- `shaders/` (`mod.rs`, `backdrop_shader.rs`, `nebula_backdrop.wgsl`, `plasma_core.rs`, `plasma_core.wgsl`, `hex_shield.rs`, `hex_shield.wgsl`, `hull_tint.rs`, `hull_tint.wgsl`): `CustomShadersPlugin` registering embedded WGSL `Material2d` shaders (Bevy 0.20 `embedded_asset!` / `MATERIAL_2D_BIND_GROUP_INDEX = 2`, 16-byte-aligned `Vec4` uniforms) for the 4-sector pause-synced parallax nebula backdrop (`SectorShaderBackdrop`, live `BackdropQuality` toggle with static fallback), animated plasma reactor/jump-gate vortex cores (`PlasmaCoreVisual`, `PlasmaCoreAssets`), translucent Fresnel honeycomb energy shields (`HexShieldAssets` 5 shared handles + 8-slot interactive impact-flare pool with pre-attach slot reclamation, local-space directional impact flares, and wing-bank counter-scaling), and opaque vertex-colored hull tinting (`HullTintMaterial` / `HullTintAssets` for crisp white hit-flashes and status tints over dark armor).
- `meshes/` (`mod.rs`, `ships.rs`, `aliens.rs`, `structures.rs`) / `visuals/` / `boss_visuals/` (`mod.rs`, `gizmos.rs`) / `stronghold_visuals.rs` / `backdrop.rs`: Shared `build_2d_mesh` + `ColorMeshBuilder` (multi-toned vertex-colored armored plates + selective HDR neon accents batched under `vertex_color_mat`), `VectorAssets`, `BossVectorAssets`, `StrongholdVectorAssets`, & pre-allocated `BackdropAssets` palettes, Boss/Pylon/Stronghold hit-flash & `ViewportAabb`-culled gizmos, `ViewportAabb`-culled `NpcNameplate` (`Text2d`), parallax starfield & sector backdrops.
  - `visuals/mod.rs`: Submodule declarations and `pub` re-exports (callers keep `crate::visuals::*` imports).
  - `visuals/assets.rs`: `VectorAssets` resource and `Startup` init of shared procedural meshes and HDR `ColorMaterial` palettes (`vertex_color_mat` opaque for solid hulls/structures; `ribbon_mat` blended for bolts/muzzle stars/ribbons/flames).
  - `visuals/attach_ships.rs` / `visuals/attach_world.rs`: `Without<Mesh2d>` visual attachment systems for player/fleet/aliens/ambient ships (ships) and vertex-colored laser bolts/mortar orbs with muzzle flashes, rockets, mines, warp core, gates, loot, asteroids, hubs, bots, factories, and turrets (world).
  - `visuals/nameplates.rs`: `NpcNameplate`, `NameplateCache`, `HasNameplate`, and `ViewportAabb`-culled `Text2d` nameplate spawn/sync systems.
  - `visuals/animate.rs`: Ship/alien orientation, opaque `MeshMaterial2d<HullTintMaterial>` hit-flash & status swaps, and gate/loot/mine/weaver animations.
  - `visuals/articulated.rs`: Live-toggled (`GraphicsSettings::articulated_parts`) target-tracking recoil turrets (`ArticulatedTurret` with rotated world hardpoint origin & Boss volley recoil), counter-spinning rings (`CounterSpinRing`), pseudo-3D turn banking squash (`WingBankTracker` preserving `base_scale` + `NoWingBank` skip marker), and velocity/dash-scaled flickering engine flame cones (`EngineFlameCone`, keeping a static minimal flagship plume in Performance mode).
- `gizmos/` / `vfx/`: `ViewportAabb`-culled gizmos with `BuildGhostScratch`; capped `CombatVfxPlugin` (`OutpostStructurePlacedMessage` rings).
  - `gizmos/mod.rs`: `ViewportAabb`, `compute_visible_aabb_with_margin`, `BuildGhostScratch`, and `pub` re-exports (`GizmoWorldState`, `draw_world_gizmos`).
  - `gizmos/world.rs`: `GizmoWorldState` and `draw_world_gizmos` (gate spokes, HP/shield bars, selection rings/orders, tethers, miners/factories, proximity mines).
  - `gizmos/overlays.rs`: Chamfered sci-fi safe-zone barrier (double-line inset, corner pylon diamonds, traveling edge ticks) and radial-fading Tactical Command coordinate grid with major `+` crosshair ticks.
  - `gizmos/build_ghost.rs`: `draw_build_ghost_gizmos` (outpost/turret placement ghosts, range/perimeter/tether rings, asteroid highlights).
  - `vfx/mod.rs`: `CombatVfxPlugin`, shared VFX components/constants, `VfxAssets`/`VfxRng`, `alien_class_hdr_color`, procedural shard meshes (`build_2d_mesh`), and `pub` re-exports.
  - `vfx/light_pools.rs`: Toggleable `LightPoolVfx` (impact/explosion radial glows), `AmbientLightPool` (persistent landmark/capital-ship glows synced live in `AppSet::VisualSync`), and budget-capped `MuzzleFlashVfx` vector star flashes gated by `GraphicsSettings::light_pools`.
  - `vfx/ribbons.rs`: Single-mesh batched tapering vector ribbon trails (`RibbonBatchEntity` with `NoFrustumCulling`, `RibbonTrail` inline ring buffer, `NoRibbonTrail` skip marker, in-place zero-alloc `Mesh` attribute updates, warp/death/hull-change resets, deterministic tie-broken 96-trail cap, live `RibbonQuality` toggle).
  - `vfx/spawners.rs`: Message-driven combat VFX (hits/shield ripples, hull-shatter debris, impact light pools, dash/rocket embers, beams, sector/mine/wave rings).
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
  - `spawn_bars.rs`: Top-of-screen control-mode pill, defense wave & raid alert banners, Boss HUD bar shell, reusable telemetry bar track builder, and marked HUD button helpers (`HudButtonSpec`, `spawn_marked_hud_btn`, `spawn_marked_text_btn`).
  - `telemetry.rs` / `action_bar.rs`: Quantized `HudTelemetryCache` bars & jump-gate prompt (`telemetry.rs`); bottom action bar cooldown sweeps, Auto-Rocket CPU toggle, and ammo 1–5 slots (`action_bar.rs`).
  - `bars.rs` / `build_bars.rs` / `boss_bar.rs` / `inspectors.rs` / `quests_hud.rs`: Mode pill, visibility sync & fleet stance strip (`bars.rs`); Defense Gate wave banner & turret/outpost build bars (`build_bars.rs`); top-of-screen Boss HUD Bar (phase, shield lockdown pylon counter, HP/shield bars); Hub/Factory inspectors & raid banner; `QUESTS [L]` badge button & collapsible pinned quest tracker.
- `ui/actions/`: `mod.rs` (pointer-click observer + nav/fleet/defense), `fleet_defense.rs` (`IssueStanceOrderMessage` stance orders + tactical-view milestones), `quests.rs` (quest paging derived from `QUEST_COUNT`/`QUESTS_PER_PAGE`, claim guards, hint dismissal), `shop_hangar.rs`, `outpost.rs`, `empire.rs`.
- `ui/shop/` (`mod.rs`, `cards.rs`) / `hangar.rs` / `empire_modal/` (`mod.rs`, `outposts.rs`, `economy.rs`, `operations.rs`) / `quests_modal/` (`mod.rs`, `quests_tab.rs`, `guide_tab.rs`) / `victory_modal.rs` / `settings_modal/` (`mod.rs`, `display_hud.rs`, `graphics.rs`, `audio_save.rs`, `first_boot.rs`): Tabbed modal UI builders (including `[L]` 2-tab `QUESTS` & `GUIDE` modal, Conquest status & `[REPLAY SIEGE]` controls, Galaxy Defense Gate Cleared Victory modal, mandatory first-boot Graphics Preset picker, and 5-tab Settings modal with `GRAPHICS`). Tooltips are sourced from `domain::guide` and built in `ui/shop/cards.rs`, `ui/shop/mod.rs`, and `hangar.rs`.
- `ui/minimap/`:
  - `mod.rs`: Minimap components/resources (`MinimapBlipPool`, `MinimapPanState`, blip query/system-param types) and `pub`/`pub(super)` re-exports.
  - `spawn.rs`: Minimap container/overlay spawning, resize/layout sync, and Tactical/Pilot click-to-pan input.
  - `blips.rs`: Pooled minimap blip positioning/visibility updates, camera viewport frame, player dot, and autopilot waypoint marker/line.
- `ui/alerts.rs` / `toast.rs` / `tooltips.rs` / `hints.rs` / `dev_bar.rs`: Alert stack (`HudAlertFeed`), toasts (including combined quest-ready toasts), pooled `UiTooltip` hover overlay, one-shot `ContextualHintId` card (`show_hints`) with a deduped `UiState::pending_hints` queue, suppression reset when `seen_hints` is empty, and `Pickable::IGNORE` on non-interactive descendants; collapsible dev bar.
- `tests/ui_headless.rs` + `tests/ui_headless/{harness,modals_and_input,actions_setup,actions_exhaustive,invariants_and_save,e2e_flows}.rs`: Single headless client integration binary mounting `MinimalPlugins + SimPlugin + GameUiPlugin + SavePersistencePlugin` (temp `SaveStorageConfig`), enforcing compile-time exhaustive coverage of all 8 `ActiveModal`s and all 107 `UiAction`s (pinned via `UiAction::VARIANT_COUNT`), hotkey routing, `BlocksWorldInput`, `Pickable::IGNORE` / `UiScrollable` structural invariants, `clear_transient_client_state` reset hygiene, and full-loop client E2E flows.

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
  1. `AppSet::Input`: `minimap::minimap_click_to_pan_system` (before `bridge_os_input`) -> `toggle_control_mode_system -> bridge_os_input -> tactical_rts_input_system`
  2. `SimUpdateSet`: `process_economy_and_loadout_system -> process_fleet_commands_system -> process_sector_sweep_commands_system -> process_defense_commands_system -> process_outpost_commands_system -> process_conquest_commands_system -> process_quest_commands_system -> save_load_system`, plus `handle_save_ui_commands_system` ordered `.after(AppSet::Input)`, `.after(process_outpost_commands_system)`, `.before(save_load_system)` in `save_io.rs` (runs even while paused)
  3. `AppSet::Camera`: `sync_camera_zoom_from_settings_system` (`.before(handle_camera_zoom_and_pan_system)`) -> `handle_camera_zoom_and_pan_system -> update_camera_transform_system`
  4. `AppSet::VisualSync`: backdrop (`update_parallax_starfield`, `rebuild_backdrop_on_sector_change`, `animate_sector_backdrops`), `CustomShadersPlugin` (`sync_nebula_backdrop_system`, `sync_plasma_core_visibility_system`, `tick_plasma_core_time_system`, `hex_shield::{reclaim_hex_shield_slots_system, attach_hex_shields_system, trigger_hex_shield_flares_system, sync_hex_shields_system}`), mesh/material attach, `visuals/articulated.rs` (`attach_wing_bank_trackers_system`, `update_articulated_turrets_system`, `update_counter_spin_rings_system`, `update_wing_banking_system`, `update_engine_flame_cones_system`), animations, `NpcNameplate`, `vfx::sync_ambient_light_pools_system`, gizmos
  5. `AppSet::Vfx`: `CombatVfxPlugin`
  6. `AppSet::Ui`: `GameUiPlugin`, `autosave_system`, `DisplaySettingsPlugin` UI/bloom/FPS overlay
  7. `AppSet::Audio`: `ProceduralAudioPlugin` (consumes messages last)
- **`Last`:** `DisplaySettingsPlugin`'s `frame_pacer_system`.
- **`Startup`:** `startup_autoload_system` runs `.after(sim::systems::spawn_initial_world)`.

## 4. Mandatory Reusable Primitives & Patterns

- **Combat & Scale:** `Faction`, `Combatant`, `CombatDamageTimer`, `SpatialIndex` (rebuilt once/tick in `SimSet::Weapons`), `MAX_SECTOR_FLEET_UNITS` (`200`), `MAX_BOID_NEIGHBORS` (`10`), `Local<...>` scratch buffers owned by their systems (see `systems/fleet/ai.rs`, `systems/industry/production.rs`, `systems/ai/movement.rs`, `systems/boss/ai.rs`, `systems/defense/turrets.rs`, and `systems/stronghold/`) for zero per-tick allocations, and in-place tether updates (`AlliedShieldTether` / `ShieldTether` mutated directly; `insert`/`remove` only on state transitions).
- **Entity Lifecycle:** Tag all non-player sector entities with `SectorScoped`. Reuse `systems/sectors.rs` helpers (`despawn_sector_scoped`, `despawn_non_wing_fleet_units`, `reposition_flagship_wing`, `populate_sector_entities`) and `WorldResetEntityFilter` in `save_load.rs`.
- **Active vs. Off-Screen Parity:** `SectorRegistry` (`PersistentSectorData`) persists off-screen sectors. Both active and off-screen loops must share pure `domain` helpers (see `crates/domain/src/{industry,empire,fleet,defense}.rs`) plus `count_total_empire_supply_and_cap` and `collect_offscreen_raids_for_save` (`crates/sim/src/systems/industry/`). Put 60 Hz timers in `SimClockTimers` (never mutate `SectorRegistry` every tick) and gate UI refreshes on `EmpireOverviewCache.revision` (0.5s cadence).
- **UI & Client Hygiene:**
  - Build modals/cards/buttons via `ui/widgets.rs` (`spawn_modal_shell`, `spawn_styled_button`, `spawn_styled_button_with`, `spawn_small_button`, `spawn_card`, `spawn_stat_row`); always attach `Pickable::IGNORE` on non-interactive child `Text` inside clickable buttons.
  - Guard HUD text updates with `set_text_if_changed` + quantized `Local<HudTelemetryCache>`.
  - Mutate RTS selection only through `FleetSelection` (`HashSet`-backed `is_selected`, `set_selected`, `add_selected`, `toggle_selected`, `clear_selected`, `prune_id`, `retain_live_ids`).
  - Reuse `VectorAssets` and `BackdropAssets` shared material/mesh handles (never `materials.add`/`meshes.add` in `Update`), `MinimapBlipPool` for minimap dots, `ViewportAabb`-culled `Gizmos` and `NpcNameplate`s (`NameplateCache` + `HasNameplate`), and `BlocksWorldInput` + `Hovered` on opaque HUD panels so clicks never leak into world fire/RTS selection.
- **Persistence (Pre-Launch Policy):** `SAVE_FORMAT_VERSION = 8`. Breaking schema changes bump `SAVE_FORMAT_VERSION` cleanly without legacy migration shims until launch. Live persistence in `save_io.rs` snapshots via `extract_save_data_from_world` (which copies `QuestState::data`, including seen hints), while headless helpers use `SaveSnapshotInput` -> `extract_save_data`; validate via `decode_and_validate_save` / `validate_and_normalize_save_data`. Reset/import MUST clear both sim (`save_load_system`) and all app transient state (`clear_transient_client_state` in `save_io.rs`: `UiState` including `active_hint`/`pending_hints`, `FleetSelection`, `HudAlertFeed`, `ControlMode::Pilot`, `MinimapPanState`, `HudAnimationState`, `LiveCameraState`).

## 5. Testing & Verification Gate

- Run `./scripts/verify.sh` (auto-wraps in `rust-dev` Distrobox) to enforce all 6 checks: `python3 scripts/check_guardrails.py` (9 rules including `UI_BUTTON_PICKABLE_IGNORE`, pinned to `scripts/guardrail_baselines.json` with `file_size_budget: {}`, `no_new_allows: {}`, `no_prod_panics: {}`), `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p domain` (153 unit tests), `cargo test -p sim` (118 tests: 1 unit + 117 integration in 1 `tests/sim_integration.rs` binary), `cargo test -p app` (43 tests: 33 unit + 10 headless integration tests in `crates/app/tests/ui_headless.rs`).
- New `sim` integration tests belong in `crates/sim/tests/suites/<name>.rs` registered in `crates/sim/tests/sim_integration.rs`, importing `crate::common::{build_headless_sim_app, step_ticks, clear_all_aliens, warp_to_sector}`, which enables `SingleThreadedExecutor`, `ambiguity_detection: LogLevel::Error`, and randomized `shuffle_seed` on `FixedUpdate`.
- New `app` UI/input/save changes must keep `crates/app/tests/ui_headless.rs` exhaustive over all `ActiveModal` and `UiAction` variants and pass `Pickable::IGNORE` + `UiScrollable` invariants.
- For an on-demand live GPU/window + WGSL shader + 60 Hz BRP smoke test (outside headless `verify.sh`), run `python3 scripts/smoke_brp.py`.
