# CLAUDE.md

All canonical operating rules live in [`AGENTS.md`](./AGENTS.md).

- Read [`ARCHITECTURE.md`](./ARCHITECTURE.md) and the relevant section of [`RECIPES.md`](./RECIPES.md) before editing.
- All Cargo/Rust commands run inside the `rust-dev` Distrobox container (`distrobox enter rust-dev -- <cmd>`).
- Run `./scripts/verify.sh` before finishing any task (runs mechanical guardrails + `fmt` + `clippy -D warnings` + `domain`/`sim`/`app` tests).
- Never weaken tests or bump `scripts/guardrail_baselines.json`; stop after 3 failed attempts on the same root error.
