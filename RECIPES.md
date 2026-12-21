# Spacegame — Canonical Coding Recipes (Bevy 0.20.1)

Copy-paste idioms & wiring checklists verified against the live codebase. Read only the recipe matching your task.

<a id="recipe-1"></a>
## Recipe 1: Bevy 0.20.1 Idioms & Performance Patterns

- **Bevy 0.20 Quick Signatures:** `query.single()` / `query.single_mut()` return `Result` directly (no `.get_single()`); `commands.entity(e).despawn()` is recursive (no `.despawn_recursive()`); UI children take `&mut ChildSpawnerCommands` (no `ChildBuilder`), `FontSize::Px(12.0)`, `BorderColor::all(c)`, and `Node { border_radius: BorderRadius::all(Val::Px(6.0)), ..default() }`.
- **Buffered `Message`s** (`crates/sim/src/messages.rs`, `crates/sim/src/lib.rs`) — never `#[derive(Event)]`, `.add_event()`, `EventReader`, or `EventWriter`:
```rust
#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub struct MyHitMessage { pub pos: Vec2, pub damage: f32 }
// Register: app.add_message::<MyHitMessage>();
// Write:    writer.write(MyHitMessage { pos, damage });   // or world.write_message(...) in tests
// Read:     for msg in reader.read() { ... }
```
- **Procedural 2D Entities (`Mesh2d` + `MeshMaterial2d`)** — pre-allocate handles in a `Startup`-registered asset system (`crates/app/src/visuals/assets.rs`, `boss_visuals.rs`, `stronghold_visuals.rs`, `backdrop.rs`, `vfx/mod.rs`); only `.clone()` handles in `Update`:
```rust
commands.entity(entity).insert((
    Mesh2d(assets.player_mesh.clone()),
    MeshMaterial2d(assets.player_mat.clone()),
));
```
- **Fixed 60 Hz Loop + `Local<Scratch>` + `SpatialIndex`** (`crates/sim/src/systems/defense/turrets.rs`):
```rust
#[derive(Default)]
pub struct MyAiScratch { nearby: Vec<Entity> }
pub fn my_ai_system(
    time: Res<Time<Fixed>>,
    spatial_index: Res<SpatialIndex>,
    mut scratch: Local<MyAiScratch>,
) {
    let dt = time.delta_secs();
    scratch.nearby.clear();
    spatial_index.query_radius(origin, range, &mut scratch.nearby);
}
```
- **`#[derive(SystemParam)]` & `'static` `Query` Type Aliases** (avoids `#[allow(clippy::too_many_arguments, clippy::type_complexity)]`, see `crates/sim/src/systems/combat/damage.rs`):
```rust
use bevy::ecs::system::SystemParam;
pub type CombatantHitQuery<'w, 's> = Query<'w, 's, (Entity, &'static Combatant, &'static mut Health, &'static mut Shield), (Without<LaserProjectile>, Without<HomingRocket>)>;

#[derive(SystemParam)]
pub struct CombatHitMessages<'w> {
    pub alien_hit: MessageWriter<'w, AlienHitMessage>,
    pub player_hit: MessageWriter<'w, PlayerHitMessage>,
}
```
- **Zero Production Panics:** Never use `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()` in non-test `src/`. Use `let Ok(x) = q.single() else { return; };`, `if let Some(...)`, `.unwrap_or*`, or `Result`.

<a id="recipe-2"></a>
## Recipe 2: Adding New Content (Ship / Enemy / Weapon / Structure)

> **Pinned Monolith Note:** Files listed in `scripts/guardrail_baselines.json` have **0 line headroom**. If your task adds production lines to one, split/extract a submodule first ([Recipe 7](#recipe-7)).

Wire strictly in order `crates/domain` -> `crates/sim` -> `crates/app`:
1. **`crates/domain`** (pure Rust, zero `bevy`):
   - Add enum variant & stats/cost catalog (`models.rs`, `config.rs`, `progression.rs`, `defense.rs`, `fleet.rs`, `industry.rs`, `boss.rs`, or `stronghold.rs`).
   - Put shared validation/scaling/off-screen formulas here (e.g., `structure_max_pools_with_mastery`, `can_place_outpost_structure_with_stronghold`) so active sector, off-screen `SectorRegistry`, and `app` UI share one truth.
   - Add inline `#[cfg(test)] mod tests` unit tests (excluded from the 700-line production cap).
2. **`crates/sim`** (headless ECS):
   - Add components (`components.rs`) and buffered `Message`s (`messages.rs`); re-export, `.register_type::<T>()`, and `.add_message::<M>()` in `crates/sim/src/lib.rs`.
   - Tag every non-player sector entity with **`SectorScoped`** (auto-cleaned by `despawn_sector_scoped` & `WorldResetEntityFilter` on warp/reset).
   - Tag combat targets with `Combatant`, `Position2D`, `Health`, `Shield`, and **`CombatDamageTimer`** (`rebuild_spatial_index_system` auto-indexes all live targetable `Combatant`s into `SpatialIndex` in `SimSet::Weapons`).
   - Register command handlers in `SimUpdateSet` (`Update`) and 60 Hz systems in `SimSet::{Input,Movement,Aiming,Weapons,Projectiles,Ai,Combat,Repair,Cleanup}` (`FixedUpdate`, `.run_if(sim_is_playing)`).
   - If persistent across warps, update `systems/industry/spawns.rs` (`snapshot_active_sector_outposts` / `restore_sector_outposts`) and follow [Recipe 3](#recipe-3).
   - Add headless integration test(s) via [Recipe 6](#recipe-6).
3. **`crates/app`** (thin procedural client):
   - Build vector geometry with `build_2d_mesh` (`meshes.rs` or feature module) and pre-allocate `Handle<Mesh>` / `Handle<ColorMaterial>` in a **`Startup`**-registered system (`visuals/assets.rs`, `boss_visuals.rs`, `stronghold_visuals.rs`, or new `.add_systems(Startup, init_...)`).
   - Attach meshes in `AppSet::VisualSync` using `Query<Entity, (With<MyComp>, Without<Mesh2d>)>` (`visuals/attach_ships.rs` or `attach_world.rs`).
   - Add UI/VFX/Audio wiring via [Recipe 4](#recipe-4) and [Recipe 5](#recipe-5); update `ARCHITECTURE.md`.

<a id="recipe-3"></a>
## Recipe 3: Adding or Changing Persistent State (`SaveData` & Reset)

Pre-launch policy: **zero legacy migration shims** — bump `SAVE_FORMAT_VERSION` cleanly (see `crates/domain/src/save/mod.rs` and `ARCHITECTURE.md` for the current value).
1. **`crates/domain/src/save/`** (`mod.rs` for schema/version, `validate.rs` for normalization; and `crates/domain/src/industry.rs` for sector-outpost structs):
   - Bump `pub const SAVE_FORMAT_VERSION: u32`.
   - Add/update field(s) on `SaveData`; keep strict `if envelope.version != SAVE_FORMAT_VERSION` rejection in `decode_and_validate_save`.
   - Validate and normalize the new field in `validate_and_normalize_save_data` (finite/non-negative via `check_non_negative_finite`, ID checks, clamping/dedup).
   - Update `sample_save_data()` and add rejection/normalization unit tests.
2. **`crates/sim/src/systems/save_load.rs`**:
   - Add field to `SaveSnapshotInput`, populate in `extract_save_data` and `extract_save_data_from_world`.
   - Restore in `save_load_system` (`LoadSaveDataMessage`) and reset to default in `ResetProgressMessage` (ensure new sector entities match `WorldResetEntityFilter`).
3. **`crates/app/src/save_io.rs`**:
   - Populate the new field in `extract_save_data_from_world` (called by `handle_save_ui_commands_system`).
   - If you added client transient state (modal/selection/camera/alert), clear it in the free function `clear_transient_client_state` (runs on `ImportFile` and `ConfirmResetProgress`).
4. **`crates/sim/tests/save_load.rs` & `ARCHITECTURE.md`**:
   - Assert the field survives `extract_save_data_from_world` -> `encode_save` -> `decode_and_validate_save` -> `ResetProgressMessage` -> `LoadSaveDataMessage`, and resets cleanly on `ResetProgressMessage`.
   - Update `SAVE_FORMAT_VERSION` in `ARCHITECTURE.md`.

<a id="recipe-4"></a>
## Recipe 4: Cross-Crate `Message` -> Visuals / VFX / Audio

- **Canonical `Update` order (`crates/app/src/main.rs`):**
  `AppSet::Input` -> `SimUpdateSet` -> `AppSet::Camera` -> `AppSet::VisualSync` -> `AppSet::Vfx` -> `AppSet::Ui` -> `AppSet::Audio`
- **`FixedUpdate` -> `Update` full-drain rule:** `FixedUpdate` can run 0, 1, or N ticks per rendered frame. ALWAYS drain the entire `MessageReader` cursor (`for msg in reader.read()`, `reader.read().last().copied()`, or `drain_any(&mut reader)`). Never call `.read().next().is_some()`; the `AUDIO_FULL_DRAIN` guardrail enforces full drains across `crates/app/src/audio/`.
- **VFX (`crates/app/src/vfx/mod.rs` + `spawners.rs`, `AppSet::Vfx`):** Add `MessageReader` to `VfxMessageReaders` (split into a new `vfx/<part>.rs` via [Recipe 7](#recipe-7) if adding lines), iterate `for msg in msgs.my_msg.read()`, and respect `MAX_ACTIVE_PARTICLES` / `MAX_ACTIVE_DEBRIS_SHARDS` / `MAX_ACTIVE_FLOATING_TEXT`.
- **Audio (`crates/app/src/audio/mod.rs` + `systems.rs`, `AppSet::Audio`):**
  - Add `SoundId` variant (bump `SoundId::COUNT`), synth generator in `audio/synth/`, and `SynthAudioAssets` field initialized at `Startup` (`init_synth_audio_assets`).
  - Use `drain_any(&mut reader)` and bitwise `|` (never short-circuit `||`!) when combining multiple readers:
```rust
if drain_any(&mut pylon_msgs) | drain_any(&mut lockdown_msgs) {
    try_play_sound(&mut commands, audio, &assets, &mut cooldowns, now, SoundId::PylonShatter);
}
```

<a id="recipe-5"></a>
## Recipe 5: Interactive UI, Modals & Cached HUD Text

- **Shared builders (`crates/app/src/ui/widgets.rs`, `pub(super)` inside `ui/`):** Import via `use super::widgets::{...};` (`spawn_modal_shell` with `ModalShellConfig::large` / `::medium`, `spawn_card`, `spawn_styled_button`, `spawn_styled_button_with`, `spawn_small_button`, `spawn_tab_pill`, `spawn_label`, `spawn_stat_row`).
- **Pointer clicks (`crates/app/src/ui/actions/`):** Add variant to `UiAction` (`ui/mod.rs`) and handle it in `handle_ui_button_clicks` (`On<PointerClick>`). Every clickable button carries `(UiButton, Hovered::default(), UiAction::..., UiButtonStyle::...)` and MUST attach **`Pickable::IGNORE`** on non-interactive child `Text` (automatic when using `widgets.rs`, and statically enforced by the `UI_BUTTON_PICKABLE_IGNORE` guardrail in `scripts/check_guardrails.py`).
- **Headless UI regression coverage (`crates/app/tests/ui_headless.rs`):** Every new `ActiveModal`, `UiAction`, modal hotkey, or transient client resource MUST be wired into the exhaustive headless client suite (`modals_and_input.rs`, `actions_setup.rs`, `actions_exhaustive.rs`, `invariants_and_save.rs`). Zero-wildcard `match` blocks fail compilation in `cargo test -p app` if any variant is omitted.
- **Blocking world input (`crates/app/src/ui/mod.rs`):** Tag non-button opaque HUD panels with `(BlocksWorldInput, Hovered::default())` so `ui_blocks_world_input(&ui_state, &hovered_q)` suppresses firing/RTS drags. Trigger modal rebuilds via `ui_state.modal_dirty = true` (rebuilt by `modals::rebuild_modal_if_dirty`).
- **Cached HUD text (`crates/app/src/ui/hud/mod.rs` + `telemetry.rs`):** Quantize values in a `Local<...Cache>` and write with `set_text_if_changed` so idle frames allocate zero strings and skip cosmic-text re-shaping:
```rust
let hp_key = (hp.current.round() as i32, hp.max.round() as i32);
if cache.hp_pair != Some(hp_key) && let Ok(mut text) = hp_text_q.single_mut() {
    cache.hp_pair = Some(hp_key);
    set_text_if_changed(&mut text, &format!("{} / {}", hp_key.0, hp_key.1));
}
```

<a id="recipe-6"></a>
## Recipe 6: Writing Headless `sim` & `app` Integration Tests

- **`crates/sim` headless tests:** Add new suites under `crates/sim/tests/suites/<name>.rs`, register them in `crates/sim/tests/sim_integration.rs`, and import `crate::common::{build_headless_sim_app, step_ticks, warp_to_sector}` (`build_headless_sim_app` enables `SingleThreadedExecutor`, `ambiguity_detection: LogLevel::Error`, and `shuffle_seed` on `FixedUpdate`). Send messages via `app.world_mut().write_message(...)` (never `.send_event(...)`):
```rust
use bevy::prelude::*;
use crate::common::{build_headless_sim_app, step_ticks, warp_to_sector};
use domain::sector::SectorId;
use sim::{ActiveSector, DevCommandMessage, PlayerInput, SimTickCounter};

#[test]
fn feature_acceptance_scenario() {
    let mut app = build_headless_sim_app(0x5EED_0042);
    app.world_mut().write_message(DevCommandMessage::FullHeal);
    warp_to_sector(&mut app, SectorId::AmberBelt);
    app.world_mut().resource_mut::<PlayerInput>().move_axis = Vec2::X;
    step_ticks(&mut app, 30);

    assert_eq!(app.world().resource::<ActiveSector>().current, SectorId::AmberBelt);
    assert!(app.world().resource::<SimTickCounter>().ticks >= 30);
}
```
- **`crates/app` headless UI/input/save tests:** Add tests under the single integration binary `crates/app/tests/ui_headless.rs` using `HeadlessClientHarness` (`MinimalPlugins + SimPlugin + GameUiPlugin + SavePersistencePlugin` with temp `SaveStorageConfig`). Never touch repo-root `saves/` or `spacegame_settings.json`.
- **Live GPU/BRP smoke test (on-demand):** Run `python3 scripts/smoke_brp.py` to launch `--features dev` in an isolated temp CWD, verify BRP `world.*` liveness + WGSL/stderr cleanliness, and shut down cleanly via `AppExit::Success`.

<a id="recipe-7"></a>
## Recipe 7: Splitting a Monolith File (`> 700` Lines)

1. Pick cohesive domain submodules (model after `crates/app/src/visuals/` -> `mod.rs` + `assets.rs` + `attach_ships.rs` + `attach_world.rs` + `animate.rs` + `nameplates.rs`, or `crates/sim/src/systems/defense/` -> `mod.rs` + `turrets.rs`).
2. Move `foo.rs` to `foo/mod.rs` + `foo/<part>.rs`, keeping every file `<= 700` production lines (lines excluding `#[cfg(test)]` and `#[test]` items). Never cram code onto single lines—`cargo fmt` will expand it back.
3. Re-export the public API from `foo/mod.rs` (`pub use part::{...};`) so external callers require zero import changes.
4. Update the module map in `ARCHITECTURE.md`.
5. Update `scripts/guardrail_baselines.json` (follow `[GUARDRAIL:HINT:...]` output): remove `foo.rs` from `file_size_budget`, and if `foo.rs` was in `no_new_allows`, either eliminate those allows via `#[derive(SystemParam)]`/`type` aliases or replace `foo.rs` with the split `foo/<part>.rs` counts (`sum <= original`).
6. Run `./scripts/verify.sh` and confirm 0 hints, 0 violations, 0 warnings, and all tests pass.
