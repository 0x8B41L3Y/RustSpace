# Spacegame

High-performance 2D space combat, fleet command, outpost industry, and stronghold conquest game built in Rust and Bevy 0.20.1 (`crates/domain`, `crates/sim`, `crates/app`).

## Quick Commands

*(On SteamOS host, prefix manual `cargo` commands with `distrobox enter rust-dev -- `; `./scripts/verify.sh` auto-enters `rust-dev`.)*

```bash
# Fast development build (dynamic linking + Bevy Remote Protocol HTTP server)
cargo run -p app --features dev

# Optimized release build (thin LTO, single codegen unit, stripped symbols, no remote server)
cargo run -p app --release

# Mandatory 6-step verification gate (guardrails, fmt, clippy -D warnings, domain/sim/app tests)
./scripts/verify.sh

# On-demand live GPU/window + Bevy Remote Protocol (BRP) smoke test
python3 scripts/smoke_brp.py
```

## Documentation

- [`ARCHITECTURE.md`](./ARCHITECTURE.md) — 3-crate layout, module map, schedule pipeline, and reusable primitives
- [`AGENTS.md`](./AGENTS.md) — operating rules, verification gate, and task router (`RECIPES.md`)
- [`docs/WORKFLOW.md`](./docs/WORKFLOW.md) — development workflow and verification practices
