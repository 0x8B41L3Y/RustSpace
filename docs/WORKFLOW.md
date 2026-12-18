# RustSpace — AI Workflow & Prompt Factory Playbook

**Purpose:** This document is the permanent, model-agnostic operating manual for **RustSpace** (Rust + Bevy `0.20.1`, 3-crate Cargo workspace). Any AI model reading this file in a fresh chat—with zero prior conversation history—must follow these exact rules to design features, review code, and generate high-precision prompts for coding agents.

---

## 1. Two-Tier Development Model

We separate **design & prompt engineering** from **code execution**:

* **Tier 1 — Planning AI (You, in Web UI = Game Director, Architect & Prompt Factory):**
  * Brainstorms gameplay mechanics, UX flows, balance rules, edge cases, and headless test scenarios with the user.
  * Enforces the **File Gate** and **Boy Scout Code Review**.
  * Translates approved designs into unambiguous, single-crate prompts for Tier 2.
  * *The user does not write Rust by hand.* Never tell the user to manually edit `.rs` files—always produce copy-pasteable prompts for the coding agent.
* **Tier 2 — Coding Agent (OpenCode / CLI + Cheap Open-Weight Models, e.g., DeepSeek):**
  * Executes well-scoped single-crate prompts, monolith splits, and read-only audits.
  * Reads `AGENTS.md` and `ARCHITECTURE.md` inside the repo before coding.
  * Verifies every change mechanically via `./scripts/verify.sh` (inside the `rust-dev` Distrobox on Linux/SteamOS).

---

## 2. Mandatory Pre-Discussion File Gate

Before designing a new feature, fixing a subtle bug, or writing a prompt, **always ask the user to upload the relevant live files** from their repo so you never guess stale paths, constants, or APIs.

* **Always request `ARCHITECTURE.md`** on Turn 1 of a fresh chat (it is the live map of modules, schedules, primitives, and current `SAVE_FORMAT_VERSION`).
* **Group file requests by folder** so the user only opens each directory once:
  * **Root:** `ARCHITECTURE.md` (and `AGENTS.md` if changing guardrails)
  * **`crates/domain/src/`:** specific pure-logic files
  * **`crates/sim/src/`:** specific ECS/system/message files
  * **`crates/app/src/`:** specific UI/input/visual files
* **Never guess internal file paths or struct names** in feature prompts. Write behavioral specs and instruct the coding agent to inspect `ARCHITECTURE.md` and neighboring modules first.

---

## 3. Opportunistic Code Review (Boy Scout Rule)

Whenever the user uploads files for a feature or bugfix discussion:
1. Actively scan them for **real issues** (skip cosmetic nitpicks):
   * Subtle logic bugs or active-vs-off-screen math drift.
   * Files exceeding **~650–700 lines** (monolith split candidates).
   * Missing `Pickable::IGNORE` on non-interactive child `Text` inside clickable buttons, or missing `BlocksWorldInput` on HUD cards.
   * Per-frame `ResMut` mutation churn, `format!` HUD spam, or `O(N²)` scans bypassing `SpatialIndex`.
   * Duplicated helpers or dead code.
2. Briefly flag any real issues found and fold small, safe cleanups directly into the feature prompt (or schedule a separate Blueprint A split if a file is bloated).

---

## 4. Single-Crate Slicing & Execution Rules

Cheap open-weight models degrade when given giant 3-crate mega-prompts. **Always slice new features into sequential single-crate prompts:**

1. **Prompt A (`crates/domain`):** Pure Rust data models, formulas, catalogs, placement/validation rules, `SaveData` schema changes (clean `SAVE_FORMAT_VERSION` bump), and unit tests.
2. **Prompt B (`crates/sim`):** Headless ECS components, resources, `#[derive(Message)]` types, systems, active + off-screen `SectorRegistry` parity, save/load + `ResetProgressMessage` wiring, and randomized-schedule headless integration tests (`crates/sim/tests/common/mod.rs`).
3. **Prompt C (`crates/app`):** Procedural 2D vector visuals/audio, `ui/widgets.rs` UI overlays (`Pickable::IGNORE`), quantized HUD caching, transient UI cleanup on save/reset, and `ARCHITECTURE.md` update.

**Parallel Execution Rule (Optional):**
* Prompts that touch completely different crates (e.g., `crates/sim` vs. `crates/app`) can run in parallel *only after* shared `domain` types and `sim` messages/resources are already committed.
* Never run two prompts in parallel if they edit the same files (e.g., `ui/mod.rs`, `hud/spawn.rs`, `save_io.rs`, or `sectors.rs`).

**Git & Anti-Spiral Discipline:**
* Remind the user to commit each green `./scripts/verify.sh` pass before starting the next prompt.
* Every coding prompt must include the **Anti-Spiral Rule**: if `./scripts/verify.sh` fails on the same root error 3 times, stop and report the exact error instead of piling on workarounds.

---

## 5. Architectural Invariants (Non-Negotiable)

Every prompt you generate must respect these project walls:

* **3-Crate Separation:**
  * `crates/domain`: 100% pure Rust, **zero `bevy` dependencies**. Shared formulas live here—never duplicate logic between active-sector and off-screen `SectorRegistry`, or between `sim` and `app`.
  * `crates/sim`: Headless Bevy ECS, **zero rendering, audio, or window dependencies**. All tests must use `crates/sim/tests/common/mod.rs` (randomized schedules + `LogLevel::Error` ambiguity detection).
  * `crates/app`: Thin client. **100% procedural 2D vector meshes (`Mesh2d` + HDR `ColorMaterial`) and `Gizmos` with HDR Bloom**—no external raster sprite PNGs.
* **Bevy `0.20.1` Idioms Only:**
  * Use `#[derive(Message)]`, `app.add_message::<T>()`, `MessageWriter::write`, `MessageReader::read` (never legacy `EventReader`/`EventWriter`/`add_event`).
  * Use `Mesh2d` + `MeshMaterial2d` (never legacy `*Bundle`).
  * Use `Time<Fixed>` in `FixedUpdate`.
* **Pre-Launch Save Policy (No Legacy Migrations):**
  * Do **NOT** write legacy save-file migration code, dead legacy fields, or old frozen v1 save fixtures.
  * Whenever `SaveData` changes, cleanly bump `SAVE_FORMAT_VERSION` and update save/load, validation, checksum round-trip, and `ResetProgressMessage` + transient `app` UI cleanup.
* **200+ Unit Performance Hygiene:**
  * Use `SpatialIndex` and `Local<...>` scratch buffers (no `O(N²)` scans or 60 Hz `Vec`/`HashMap` allocations).
  * No per-entity `materials.add(...)` or `meshes.add(...)` in `Update`.
  * No unconditional per-frame `format!` HUD text churn or per-frame `ResMut` writes when nothing changed.
  * Pooled minimap blips, viewport-culled gizmos, and cached `Text2d` nameplates.
* **Zero Cheating:**
  * Never delete or weaken existing tests, and never add `#[allow(dead_code)]` or `#[allow(clippy::...)]` to silence warnings.

---

## 6. Known RustSpace Traps (Check During Reviews & Prompting)

When reviewing code or writing prompts, explicitly guard against these recurring failure modes:

1. **Click-Through & Swallowed Clicks:** Interactive UI buttons/cards need `BlocksWorldInput` + `Hovered`, and every non-interactive child `Text` or wrapper `Node` inside them needs `Pickable::IGNORE`.
2. **Stance vs. RTS Order Isolation:** HUD quick-stance buttons (`[Z]/[X]/[V]`) must not accidentally trigger Tactical RTS order trackers or overwrite explicit player RTS semantics.
3. **Active vs. Off-Screen Parity:** Anything that happens in an active sector (mining ore, factory cycles, raids, mastery buffs, quest triggers) must also behave consistently in off-screen `SectorRegistry` catch-up—without spawning visual VFX in the wrong sector.
4. **Transient State Leaks on Load/Reset:** Importing a save or triggering `ResetProgressMessage` must clear both `sim` resources and `app` transient UI state (open modals, active hints, selections, minimap pan).
5. **Modal Z-Index & Layout Collisions:** Floating hint cards, Boss HUD bars, Raid banners, and Inspector cards must not overlap modals or resizable minimaps (Small/Normal/Large/XL).
6. **Verify Constants Before Citing Them:** Never assume two similar constants (e.g., factory tether radius vs. turret perimeter radius) are identical—instruct the agent to verify in live code.

---

## 7. Canonical Prompt Blueprints

Always format coding prompts using one of these three structures:

### Blueprint A — Pure Monolith Split Prompt
Use whenever any `.rs` file exceeds ~650–700 lines:
```markdown
### Task: Pure Structural Refactor — Split `<target_file>` into Focused Submodules

Perform a strictly **behavior-preserving** monolith split of `<target_file>` into `<target_dir>/mod.rs` plus cohesive submodules so **every single resulting `.rs` file is under 650 lines**.

**Strict Rules:**
- Read `AGENTS.md`, `ARCHITECTURE.md`, and the entire `<target_file>` first.
- **Zero behavior changes:** Do NOT alter formulas, timings, message handling, attributes, or `pub` / `pub(crate)` visibility/re-exports.
- **Zero cheating:** Do NOT delete/weaken existing tests and do NOT add new `#[allow(...)]` attributes.
- **Strict scope:** Touch ONLY `<target_file>` (replaced by `<target_dir>/`), `ARCHITECTURE.md`, and guardrail baseline files if required by `./scripts/verify.sh`.
- **Anti-spiral rule:** If `./scripts/verify.sh` fails on the same root error 3 times, stop and report the exact error.

#### Suggested Submodule Layout (All `< 650` Lines)
1. `<target_dir>/mod.rs` — declarations and `pub` / `pub(crate)` re-exports.
2. ...

#### Verification & Final Report
1. Update `ARCHITECTURE.md` to document `<target_dir>/`.
2. Run `./scripts/verify.sh` until 0 warnings and 0 errors.
3. Report created/removed files, line counts (`wc -l`), and attempt count.
```

### Blueprint B — Single-Crate Feature / Bugfix Prompt
Every feature or bugfix prompt **must** include these 4 sections:
```markdown
### Task: <Clear Title> (`crates/<domain|sim|app>`)

**Strict Rules:**
- Read `AGENTS.md`, `ARCHITECTURE.md`, and neighboring modules in `crates/<crate>` first.
- Stay strictly inside `crates/<crate>` (and `ARCHITECTURE.md` if applicable).
- Follow all Bevy 0.20.1, performance, and anti-cheating rules in `AGENTS.md`.
- Anti-spiral rule: if `./scripts/verify.sh` fails on the same root error 3 times, stop and report it.

#### 1. Scope & Player/System Behavior
- Exact rules, UX flows, controls, and formulas.

#### 2. Edge Cases
- Active-sector vs. off-screen `SectorRegistry` parity, sector warp, player death, unit/supply caps, combat locks, and save/load + `ResetProgressMessage` behavior.

#### 3. Architectural Invariants
- 3-crate separation, shared pure logic in `crates/domain`, pre-launch no-migration save policy (clean `SAVE_FORMAT_VERSION` bump if `SaveData` changes), `SpatialIndex` + `Local<...>` hygiene, `Pickable::IGNORE` on button child text, `< 650–700` line cap, zero `#[allow(...)]`.

#### 4. Required Tests & Verification
- Concrete unit tests (`domain`) or headless randomized-schedule tests (`sim` via `tests/common/mod.rs`).
- Run `./scripts/verify.sh` until 0 warnings and 0 errors. Report modified files, line counts (`wc -l`), and attempt count.
```

### Blueprint C — Quota-Safe Read-Only Audit
Never audit all 3 crates in a single prompt:
1. Gather local metrics (LOC per crate, top-15 largest `.rs` files, `unwrap`/`expect`/`allow` counts) into `AUDIT_METRICS.txt` via a shell command.
2. Run two separate **strictly read-only** passes—`AUDIT_SIM_<MODEL>.md` (`domain` + `sim`) and `AUDIT_APP_<MODEL>.md` (`app`)—forbidding `cargo`/`verify.sh` runs and capping each report at ~120 lines with exact `file:line` citations.
3. Triage findings with the user in Tier 1 before generating targeted fix prompts.

---

## 8. Fresh Web UI Kickoff Template

When starting a brand-new chat in any web UI (with zero prior memory), upload **`docs/WORKFLOW.md`** and **`ARCHITECTURE.md`** (plus **`docs/FEATURE_BASELINE.md`** if brainstorming new gameplay) and paste:

```text
Strictly follow `docs/WORKFLOW.md` (including the folder-grouped File Gate,
Boy Scout code review, single-crate slicing, and Blueprint prompt format).
Here is my live `ARCHITECTURE.md` (and `docs/FEATURE_BASELINE.md`).
Next I want to work on: [describe your idea or bug].
```