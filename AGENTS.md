# Spacegame — AI Agent Operating Rules

This repository is a clean, high-performance **Rust + Bevy 0.20.1** space game.

## 0. Read-First & Living Documentation
- **Read `ARCHITECTURE.md` First:** Agents and planner/orchestrator steps MUST read [`ARCHITECTURE.md`](./ARCHITECTURE.md) before designing changes or searching the repository.
- **Keep `ARCHITECTURE.md` Alive:** Update `ARCHITECTURE.md` in the same task whenever a module is added, split, or removed, or whenever a core resource, schedule set, or shared helper is introduced or changed.

## 1. Execution Environment (`rust-dev` Distrobox on SteamOS)
- All Rust, Cargo, and linker commands must execute inside the `rust-dev` Distrobox container.
- If `$CONTAINER_ID` is not `rust-dev`, wrap commands with:
  `distrobox enter rust-dev -- <command>`
- The root verification script (`./scripts/verify.sh`) handles container wrapping automatically.

## 2. Agent Execution & Bevy 0.20.1 Guardrails
- **Read Before Writing:** Always read [`ARCHITECTURE.md`](./ARCHITECTURE.md) and at least one neighboring module in the target crate before creating files or systems.
- **Bevy 0.20.1 APIs Only:** Target **`bevy = "0.20.1"`** strictly.
  - Buffered messages: `app.add_message::<T>()` + `#[derive(Message)]` + `MessageWriter::write` / `MessageReader::read` (NOT legacy `app.add_event::<T>()`, `EventReader`, or `EventWriter`).
  - 2D entities: `Mesh2d` + `MeshMaterial2d` (NOT `MaterialMesh2dBundle` or other legacy `*Bundle` structs).
  - UI: `UiButton` + `Hovered`.
  - Fixed timestep: use `Time<Fixed>` in `FixedUpdate`.
  - 60 Hz scratch buffers: reuse `Local<...>` scratch structs/collections in `FixedUpdate` systems instead of allocating per-tick `Vec` or `HashMap` buffers.
  - **PROHIBITED:** Do NOT guess legacy Bevy 0.12–0.16 APIs. When unsure of a signature, inspect `~/.cargo/registry/src/` or run `cargo check` immediately.
- **Scope & Anti-Spiral Rule:** Stay strictly within the requested crate/module scope (no drive-by refactors of unrelated files). If `./scripts/verify.sh` fails on the same root error 3 times, stop and report the exact error instead of piling on workarounds.
- **Zero Shortcuts / Anti-Cheating:**
  - Never delete or weaken existing unit/integration tests.
  - Never add `#[allow(dead_code)]` or `#[allow(clippy::...)]` to silence warnings instead of fixing the root cause.
  - Never leave legacy save migrations behind (pre-launch policy: bump `SAVE_FORMAT_VERSION` cleanly).
- **Docs Sync:** Update `ARCHITECTURE.md` whenever modules, resources, schedule sets, or `SAVE_FORMAT_VERSION` change.

## 3. 3-Crate Architecture Golden Rules
1. **`crates/domain` (pure Rust library):**
   - Contains pure game math, formulas, equipment/reactor logic, AI vectors, status effects, economy, and config structs.
   - **STRICT RULE:** ZERO `bevy` dependencies. Only lightweight standard crates (e.g., `serde`).
   - Requires thorough unit test coverage for every formula, state transition, and edge case.
2. **`crates/sim` (headless Bevy ECS library):**
   - Depends on `domain` and minimal `bevy` (`default-features = false`, no windowing or GPU rendering).
   - Contains all ECS Components, Resources, Messages/Events, States, and gameplay Systems.
   - Must remain 100% runnable headless inside `cargo test -p sim`, including multi-frame simulation tests with synthetic input (`ButtonInput<KeyCode>`, pointer aim) and Bevy 0.20 schedule randomization enabled.
3. **`crates/app` (thin binary shell):**
   - Depends on `domain`, `sim`, and `bevy = "0.20.1"` (with `bevy_remote` enabled, and `dev` feature enabling `bevy/dynamic_linking`).
   - Responsible ONLY for windowing, cameras, procedural 2D vector meshes, 2D materials/HDR bloom, particle visuals, audio, UI overlays, and mapping raw OS input into `sim` intents.
   - **Procedural-Only Visual Policy:** This project uses **100% procedural 2D vector meshes (`Mesh2d` + HDR `ColorMaterial`) and `Gizmos` with HDR Bloom**—do NOT load external raster sprite PNGs.
   - Keep gameplay logic out of `crates/app`.

## 4. Codebase Hygiene, File-Size & Duplication Guardrails
- **File-Size Cap:** Keep every `.rs` file under ~650–700 lines; split proactively into `module/mod.rs` + cohesive submodules by domain responsibility rather than appending to monoliths.
- **Active vs. Off-Screen Parity:** Never duplicate simulation rules across active-sector and off-screen loops—extract pure logic into `crates/domain` and invoke it from both paths.
- **UI Widget & Pointer Hygiene:** Always use `crates/app/src/ui/widgets.rs` builders for new modals, cards, and buttons, and always attach `Pickable::IGNORE` to non-interactive child `Text` inside clickable buttons so pointer clicks are never swallowed.
- **Hot-Path Allocation & Dirtying Bans:** Never add per-entity `materials.add`/`meshes.add` in `Update`, never write unconditional `format!` strings to HUD `Text` every frame (use `set_text_if_changed` + quantized caches), and never mutate persistent resources (e.g., `SectorRegistry`) every 60 Hz tick just to decrement a timer (use `SimClockTimers`).

## 5. Spec-Driven Execution Rule
- When given a feature spec without explicit file paths, inspect `ARCHITECTURE.md` and the relevant modules first, plan the cleanest placement within existing crate/module boundaries, and add headless `crates/sim` tests covering every stated acceptance scenario (including off-screen simulation and save/load/reset paths where applicable).
- New `crates/sim` integration tests MUST reuse `crates/sim/tests/common/mod.rs` (`build_headless_sim_app`, `step_ticks`, `warp_to_sector`) so schedule randomization and ambiguity detection are always enabled.

## 6. Save-Schema Synchronization Rule (Pre-Launch Policy)
- Whenever ANY task adds, renames, or modifies persistent player state (e.g., progression counters, inventory/equipment, weapon emitters, shield modulators, ship hulls, system upgrades, sectors, or ammo types), you MUST audit and update:
  1. `crates/domain/src/save.rs` (`SaveData` fields + `decode_and_validate_save` validation checks).
  2. `crates/sim` (`extract_save_data` and `LoadSaveDataMessage` / `ResetProgressMessage` handlers).
  3. `crates/sim/tests/save_load.rs` (asserting the new field survives a full save -> encode -> decode -> restore round-trip and reset).
- **Pre-Launch Policy:**
  - Backward-compatible save-file migrations are **deferred until launch**. Do NOT keep dead legacy fields or frozen obsolete save fixtures—bump `SAVE_FORMAT_VERSION` cleanly so incompatible older saves are rejected by version mismatch, and update save test fixtures to match the current schema.

## 7. Mandatory Verification Gate
Before marking ANY task complete, run `./scripts/verify.sh` and confirm all 5 checks pass with 0 warnings and 0 errors:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test -p domain`
4. `cargo test -p sim`
5. `cargo test -p app`
