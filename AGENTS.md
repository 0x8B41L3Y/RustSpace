# Spacegame — AI Agent Operating Rules

High-performance **Rust + Bevy 0.20.1** space game (`crates/domain`, `crates/sim`, `crates/app`).

## 1. Mandatory Verification Gate (`./scripts/verify.sh`)
- Run **`./scripts/verify.sh`** before marking ANY task complete. It auto-enters the `rust-dev` Distrobox container on SteamOS (for manual Cargo commands from the host, prefix with `distrobox enter rust-dev -- <cmd>`).
- What `./scripts/verify.sh` enforces automatically (`[1/6]`..`[6/6]`, fail-fast `< 1s` before Cargo):
  1. `[1/6]` `scripts/check_guardrails.py` — crate boundaries (`domain` = zero `bevy`; `sim` = headless), Bevy 0.20 APIs only (no `*Bundle`/`EventReader`/`EventWriter`/`.add_event`/`ChildBuilder`/`.despawn_recursive`/`.get_single`), zero production panics/unwraps, no new `#[allow(...)]`, `<= 700` production lines/file (ratcheted), no runtime GPU `meshes.add`/`materials.add`, full audio `MessageReader` drains, zero legacy save migrations, and `UI_BUTTON_PICKABLE_IGNORE` (`Pickable::IGNORE` on every `UiButton` child `Text::new`).
  2. `[2/6]` `cargo fmt --all -- --check` — workspace formatting.
  3. `[3/6]` `cargo clippy --workspace --all-targets -- -D warnings` — zero lint warnings.
  4. `[4/6]` `cargo test -p domain` — pure domain unit suites.
  5. `[5/6]` `cargo test -p sim` — headless ECS integration suites.
  6. `[6/6]` `cargo test -p app` — client/UI suites.

## 2. Read-Before-Edit & Execution Discipline
1. **Read First:** Before editing or searching, read [`ARCHITECTURE.md`](./ARCHITECTURE.md), the matching recipe in [`RECIPES.md`](./RECIPES.md), and **1 neighboring module** in your target crate.
2. **Strict Scope:** Stay inside the requested crate/module scope (no drive-by refactors of unrelated files). Splitting a touched baselined monolith ([`RECIPES.md#recipe-7`](./RECIPES.md#recipe-7)) or grouping params with `#[derive(SystemParam)]` to satisfy guardrails IS in-scope—never cram lines onto one line to dodge `FILE_SIZE_BUDGET` (`cargo fmt` will re-expand them). When unsure of a Bevy 0.20.1 signature, inspect `~/.cargo/registry/src/*/bevy*-0.20.1/` or run `cargo check` immediately.
3. **Anti-Cheating:** Never delete or weaken existing tests. Never increase counts or smuggle violations in `scripts/guardrail_baselines.json` or `scripts/check_guardrails.py` (only shrink/remove entries, or redistribute a split file's `no_new_allows` with `sum <= original`).
4. **Anti-Spiral (3-Strike Stop):** If `./scripts/verify.sh` fails on the **same root compiler, clippy, or test error 3 times**, STOP immediately and report the exact error instead of piling on workarounds.

## 3. Architecture & Gameplay Invariants (Non-Mechanical)
- **3-Crate Split & Zero Duplication:**
  - `crates/domain`: Pure Rust math, balance, catalogs, AI/boid/raid/industry rules, and `SaveData` validation. Extract shared rules here—never duplicate logic across active sectors, off-screen `SectorRegistry`, or `app` UI. Unit-test every formula and edge case.
  - `crates/sim`: Headless ECS Components, Resources, buffered `Message`s, and `FixedUpdate`/`Update` systems. Add headless tests via `crates/sim/tests/common/mod.rs` covering every acceptance scenario (including off-screen & save/reset paths where applicable).
  - `crates/app`: Thin client shell (input -> `sim` intents, 100% procedural `Mesh2d` + HDR `ColorMaterial` + `Gizmos` visuals, procedural WAV audio, UI). Zero gameplay rules, zero external raster PNG sprites.
- **Pre-Launch Save Policy:** Zero backward-compatible save migrations pre-launch; bump `SAVE_FORMAT_VERSION` cleanly and keep every save/reset touchpoint in sync ([`RECIPES.md#recipe-3`](./RECIPES.md#recipe-3)).
- **200+ Unit Performance Hygiene:**
  - Broad-phase queries MUST use `SpatialIndex` (no `O(N²)` entity scans).
  - Reuse `Local<...>` scratch structs in 60 Hz `FixedUpdate` loops (zero per-tick `Vec`/`HashMap` allocs).
  - Put 60 Hz timers in `SimClockTimers` (never `ResMut<SectorRegistry>` every tick) and gate UI refreshes on `EmpireOverviewCache.revision`.
  - Cull world `Gizmos`/`NpcNameplate`s with `ViewportAabb`, mutate `MeshMaterial2d`/tethers in place, and guard HUD `Text` writes with `set_text_if_changed` + quantized `Local<...>` caches.
- **UI Test Maintenance Rule:** Whenever adding or modifying an `ActiveModal`, `UiAction`, modal/HUD hotkey, or transient client resource, update `crates/app/tests/ui_headless.rs` (compile-time enforced by zero-wildcard exhaustive matches in `modals_and_input.rs` and `actions_exhaustive.rs`) and keep `Pickable::IGNORE` + `UiScrollable` + `clear_transient_client_state` invariants green.
- **Living Docs Sync:** Update [`ARCHITECTURE.md`](./ARCHITECTURE.md) in the same task whenever modules, resources, schedule sets, or `SAVE_FORMAT_VERSION` change.

## 4. Task Router -> `RECIPES.md`

| Task | Read This First |
|---|---|
| Bevy 0.20 APIs, `Message`, `Local<Scratch>`, `SystemParam`, `Mesh2d` | [`RECIPES.md#recipe-1`](./RECIPES.md#recipe-1) |
| Add ship, enemy, weapon, turret, or outpost structure (`domain` -> `sim` -> `app`) | [`RECIPES.md#recipe-2`](./RECIPES.md#recipe-2) |
| Add/change persistent `SaveData` state, `SAVE_FORMAT_VERSION`, or reset | [`RECIPES.md#recipe-3`](./RECIPES.md#recipe-3) |
| Wire a cross-crate `Message` into visuals, VFX, or audio (`Update` sets) | [`RECIPES.md#recipe-4`](./RECIPES.md#recipe-4) |
| Build modals, buttons (`Pickable::IGNORE`), click blocking, or cached HUD text | [`RECIPES.md#recipe-5`](./RECIPES.md#recipe-5) |
| Write a headless `crates/sim` integration test (randomized schedule) | [`RECIPES.md#recipe-6`](./RECIPES.md#recipe-6) |
| Split a monolith `.rs` file (`> 700` production lines) & shrink baseline | [`RECIPES.md#recipe-7`](./RECIPES.md#recipe-7) |
