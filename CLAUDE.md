# CLAUDE.md

See [`AGENTS.md`](./AGENTS.md) for the complete, canonical operating rules and [`ARCHITECTURE.md`](./ARCHITECTURE.md) for the living codebase map.

## Quick Checklist
- **Read-First & Living Docs:** Read `ARCHITECTURE.md` before designing changes or searching the repo, and update it in the same task whenever modules, resources, schedule sets, or shared helpers change.
- **Container:** Run all Cargo commands inside `rust-dev` (`distrobox enter rust-dev -- ...` when on SteamOS host).
- **`./legacy/` is READ-ONLY:** Consult for formulas, stats, prices, and edge cases only. Never edit, format, lint, or run `npm` in `./legacy/`.
- **Bevy 0.20.1 strictly:** Never guess older Bevy 0.12–0.16 APIs (no deprecated `*Bundle` types). Verify signatures against `~/.cargo/registry/src/` or `cargo check`.
- **3-Crate Separation & Hygiene:**
  - `crates/domain`: pure Rust, ZERO `bevy` deps, 100% unit-tested formulas/rules; share pure rules here instead of duplicating active vs. off-screen logic.
  - `crates/sim`: headless Bevy ECS (`default-features = false`), multi-frame headless tests with schedule randomization covering every spec acceptance scenario.
  - `crates/app`: thin visual/audio/UI/input adapter (`bevy = "0.20.1"`, `bevy_remote`, `dev` feature for `dynamic_linking`). Use `ui/widgets.rs` + `Pickable::IGNORE` on button child `Text`; avoid `Update` asset allocation, unconditional HUD `format!`, or 60 Hz persistent-resource timer churn.
- **File-Size Cap:** Keep new or edited `.rs` files under ~650–700 lines by splitting along domain boundaries.
- **Save-Schema Synchronization (Mandatory):** Whenever adding, renaming, or modifying persistent player state (progression, inventory/equipment, hulls, upgrades, sectors, quests/bounties, ammo), update `crates/domain/src/save.rs` (`SaveData` + `decode_and_validate_save`), `crates/sim` (`extract_save_data` + `LoadSaveDataMessage` / `ResetProgressMessage`), and `crates/sim/tests/save_load.rs`. Additive `SaveData` fields MUST use `#[serde(default)]`; breaking schema changes MUST bump `SAVE_FORMAT_VERSION` with an explicit migration in `decode_and_validate_save`.
- **Verification Gate (Mandatory):** Run `./scripts/verify.sh` before completing any task. All 5 checks (`fmt`, `clippy -D warnings`, `test -p domain`, `test -p sim`, `test -p app`) must pass cleanly.
