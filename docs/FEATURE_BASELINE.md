# RustSpace — Verified Feature Baseline

**Purpose:** Plain-English overview of what is currently built in **RustSpace** so any planning AI understands the existing game pillars before designing new features.

*Note: Keep volatile numbers (exact LOC, current `SAVE_FORMAT_VERSION`, and exact module paths) in `ARCHITECTURE.md`—update this file only when a major gameplay pillar is added or reworked.*

---

## Technical Foundation
* **Stack:** Rust + Bevy `0.20.1`, 3-crate Cargo workspace (`crates/domain` pure Rust, `crates/sim` headless ECS, `crates/app` procedural 2D vector + HDR Bloom client).
* **Zero External Raster Assets:** All ships, turrets, stations, bosses, VFX, and audio are 100% procedural.
* **Verification:** Automated `./scripts/verify.sh` running formatting, `clippy -D warnings`, pure domain unit tests, randomized-schedule headless `sim` integration tests, and static guardrails.

---

## Core ARPG Loop
* **World:** 3 open sectors (`FrontierBay`, `AmberBelt`, `CrimsonRift`) connected by Jump Gates, plus the Galaxy Defense Gate arena.
* **Ships & Loadout:** 4 unlockable hulls with slot budgets, compact 12-item equipment catalog, Reactor Power Grid (MW), decoupled **Weapon Emitters** (Pulse, Flak, Mortar, Railgun) and **Shield Modulators** (Deflector, Reactive, Bulwark with out-of-combat lock), and Auto-Rocket CPU tech.
* **Combat & Controls:** 5 elemental ammo types (Plasma X1, Cryo X2, Acid X3, Arc X4, SAB X5), Homing Rockets, Dash, EMP, cargo tractor beam, Pilot autopilot & minimap click-to-navigate, resizable minimap, customizable HUD settings tab, procedural audio/VFX, and checksum-validated Save/Load.

---

## Pillar 1 — Fleet & RTS
* **Tactical Command View (`Tab`):** Seamless zoom-out RTS mode alongside Pilot mode.
* **Fleet Classes:** 3 unit classes (`VanguardInterceptor`, `AegisSupportDrone`, `SiegeFrigate`) with boid flocking.
* **Orders:** Box selection, Move, Attack-Move, Focus Fire, control groups, and Pilot quick stances (`[Z]/[X]/[V]`).

---

## Pillar 2 — Tower Defense (Galaxy Defense Gate)
* **Arena:** Dedicated Warp Core defense mode with 4 procedural turret types (Flak, Railgun, Cryo, Shield Dome) and escalating enemy waves.
* **Boss Finale & Mastery:** Wave 10 **Galaxy Gate Warden** 3-phase boss encounter, **Gate Cleared** victory modal (**Extract** vs. **Continue Endless**), and permanent **Galaxy Gate Mastery** (+15% Turret DMG/Shield and +15% Fleet DMG across both active and off-screen paths).

---

## Pillar 3 — Empire & Industry
* **Persistent Sectors:** `SectorRegistry` tracks active and off-screen sector state with background catch-up.
* **Mining & Factories:** Asteroid Nodes, Tier 1–3 Mining Hubs with autonomous Mining Bots, and 3 modular Factories (`ScrapSmelter`, `MunitionsForge`, `FleetShipyard`) with energy tethers and recipe/pause controls.
* **Empire Logistics:** Docked Empire Reserves, Global Supply Cap, Outpost Garrisons (up to 200 active ships/sector), Cross-Sector Troop Transit, Autonomous Sector Sweep with 50% Auto-Reinforce, `[M]` Empire Command Dashboard, and Economy Telemetry.
* **Defense & Upkeep:** Live on-screen and off-screen Base Raids with clickable HUD Alert Stack, universal out-of-combat shield regen, auto fleet hull repair, and paid structure repair.

---

## Pillar 4 — Bosses & Territorial Conquest
* **Tactical AI & Boss Engine:** Per-archetype telegraphed enemy attacks, coordinated squads with shared aggro, and a reusable 3-phase Boss Engine (`AmberOverseer`, `CrimsonLeviathan`, `GalaxyGateWarden`).
* **Alien Strongholds:** Fortified strongholds in `AmberBelt` (Rift Citadel) and `CrimsonRift` (Crimson Dread-Spire) with Shield Pylons and hostile Alien Turrets.
* **Sector Liberation:** Conquering a stronghold grants permanent liberation rewards (+50 Global Supply Cap/sector, permanent Base Raid suppression, +25% sector ore output, +15% flagship damage) plus optional `[REPLAY SIEGE]` counter-offensives.

---

## Onboarding, Quests, Guide & Tooltips
* **15-Quest Teaching Progression:** Passive background tracking with retroactive checks, sub-steps, Claim / Claim All rewards, pinned HUD tracker, and toast alerts.
* **In-Game Guide & Tooltips:** Dedicated Guide tab inside the Quests modal, programmatic hover tooltips (`UiTooltip`) across Shop/Hangar/HUD, and 6 dismissible one-shot contextual hints (Shop, Hangar, Tactical View, Jump Gate, Defense Gate, Empire Command) with settings toggles.