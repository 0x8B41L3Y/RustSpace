//! Headless Bevy 0.20.1 client integration suite for `crates/app`.
//!
//! Consolidated into a single integration test binary (`ui_headless`) mounting
//! `MinimalPlugins + SimPlugin + GameUiPlugin + SavePersistencePlugin` with an
//! isolated per-test temporary save directory and zero GPU/window/audio dependencies.

#[path = "ui_headless/actions_exhaustive.rs"]
mod actions_exhaustive;
#[path = "ui_headless/actions_setup.rs"]
mod actions_setup;
#[path = "ui_headless/e2e_flows.rs"]
mod e2e_flows;
#[path = "ui_headless/harness.rs"]
mod harness;
#[path = "ui_headless/invariants_and_save.rs"]
mod invariants_and_save;
#[path = "ui_headless/modals_and_input.rs"]
mod modals_and_input;
