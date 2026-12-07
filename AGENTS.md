# Spacegame — AI Agent Operating Rules

This repository is a clean, high-performance **Rust + Bevy 0.20.1** port of a previous TypeScript/Phaser space game.

## 1. Execution Environment (`rust-dev` Distrobox on SteamOS)
- All Rust, Cargo, and linker commands must execute inside the `rust-dev` Distrobox container.
- If `$CONTAINER_ID` is not `rust-dev`, wrap commands with:
  `distrobox enter rust-dev -- <command>`
- The root verification script (`./scripts/verify.sh`) handles container wrapping automatically.

## 2. `./legacy/` Read-Only Reference Rule
- `./legacy/` contains the previous TypeScript/Phaser implementation for **reference only** (exact formulas, item stats, prices, mechanics, and edge cases).
- **PROHIBITED:**
  - Never create, edit, delete, lint, or format any file inside `./legacy/`.
  - Never run `npm`, `npx`, `yarn`, `pnpm`, or Node/TypeScript tooling inside `./legacy/`.
  - Never copy TypeScript/OOP idioms blindly—translate mechanics into idiomatic Rust + Bevy 0.20 ECS patterns (Components, Resources, Messages/Events, States, Systems).

## 3. Strict Bevy 0.20.1 API Discipline
- Target **`bevy = "0.20.1"`** strictly.
- **PROHIBITED:** Do NOT guess legacy Bevy 0.12–0.16 APIs (such as deprecated `*Bundle` structs like `Camera2dBundle` or `SpriteBundle`—use required-component constructors like `Camera2d`, `Sprite`, `Transform`, etc.).
- Whenever unsure about a Bevy 0.20.1 signature, inspect the local Cargo registry source in `~/.cargo/registry/src/` or run `cargo check` immediately.

## 4. 3-Crate Architecture Golden Rules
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

## 5. Save-Schema Synchronization Rule & Backward Compatibility
- Whenever ANY task adds, renames, or modifies persistent player state (e.g., progression counters, inventory/equipment, ship hulls, system upgrades, sectors, quests/bounties, or ammo types), you MUST audit and update:
  1. `crates/domain/src/save.rs` (`SaveData` fields + `decode_and_validate_save` validation checks).
  2. `crates/sim` (`extract_save_data` and `LoadSaveDataMessage` / `ResetProgressMessage` handlers).
  3. `crates/sim/tests/save_load.rs` (asserting the new field survives a full save -> encode -> decode -> restore round-trip).
- **Backward Compatibility Policy:**
  - Additive fields on `SaveData` MUST use `#[serde(default)]` so existing `saves/autosave.json` and exported save files remain loadable.
  - Breaking structural changes MUST increment `SAVE_FORMAT_VERSION` and include an explicit migration step from previous versions in `decode_and_validate_save`.

## 6. Mandatory Verification Gate
Before marking ANY task complete, run `./scripts/verify.sh` and confirm all 5 checks pass with 0 warnings and 0 errors:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test -p domain`
4. `cargo test -p sim`
5. `cargo check -p app`
