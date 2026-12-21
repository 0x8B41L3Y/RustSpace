#!/usr/bin/env python3
"""On-demand live GPU/window smoke test for Spacegame using Bevy 0.20.1 Remote Protocol (BRP).

Zero third-party dependencies (Python 3 standard library only).
Not part of `./scripts/verify.sh` (which stays 100% headless); run manually on a desktop/Wayland/X11
session (or under `xvfb-run -a`) to verify live GPU startup, WGSL shader compilation, 60 Hz FixedUpdate
progression, initial entity spawns, and clean BRP shutdown without touching repo saves or settings.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
BRP_HOST = "127.0.0.1"
BRP_PORT = 15702
BRP_URL = f"http://{BRP_HOST}:{BRP_PORT}/"

SEEDED_SETTINGS = {
    "graphics_preset_chosen": True,
    "fps_limit": "Cap60",
    "audio": {"master_enabled": False},
}

STDERR_FORBIDDEN_PATTERNS = (
    ("Rust panic", re.compile(r"panicked at")),
    ("Bevy query conflict", re.compile(r"\bB0001\b")),
    ("WGSL shader error", re.compile(r"\bWGSL\b")),
    ("wgpu error", re.compile(r"wgpu::")),
    ("Shader error", re.compile(r"\bShader\b")),
    ("Validation error", re.compile(r"validation error", re.IGNORECASE)),
    ("Tracing ERROR", re.compile(r" ERROR ")),
)


def maybe_reexec_in_distrobox(argv: list[str]) -> None:
    """Mirrors `scripts/verify.sh`: re-execs inside `rust-dev` Distrobox when available on SteamOS."""
    if os.environ.get("CONTAINER_ID") == "rust-dev":
        return
    distrobox = shutil.which("distrobox")
    if distrobox is not None:
        cmd = [
            distrobox,
            "enter",
            "rust-dev",
            "--",
            "python3",
            str(Path(__file__).resolve()),
            *argv,
        ]
        os.execvp(distrobox, cmd)
    if shutil.which("cargo") is None:
        print(
            "ERROR: `cargo` is not on PATH and `distrobox` is not available.",
            file=sys.stderr,
        )
        raise SystemExit(1)


def check_display_available() -> None:
    if not os.environ.get("WAYLAND_DISPLAY") and not os.environ.get("DISPLAY"):
        print(
            "ERROR: Neither WAYLAND_DISPLAY nor DISPLAY is set.\n"
            "Run `python3 scripts/smoke_brp.py` inside a desktop Wayland/X11 session, "
            "or wrap with `xvfb-run -a python3 scripts/smoke_brp.py`.",
            file=sys.stderr,
        )
        raise SystemExit(1)


def is_port_accepting(host: str, port: int) -> bool:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.settimeout(0.3)
        return sock.connect_ex((host, port)) == 0


def brp_call(method: str, params: dict | None = None, req_id: int = 1) -> dict:
    payload: dict = {"jsonrpc": "2.0", "id": req_id, "method": method}
    if params is not None:
        payload["params"] = params
    body = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(
        BRP_URL,
        data=body,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=5.0) as resp:
        data = json.loads(resp.read().decode("utf-8"))
    if "error" in data:
        raise RuntimeError(f"BRP `{method}` returned error: {data['error']}")
    return data


def read_tail(path: Path, max_lines: int = 40) -> str:
    if not path.exists():
        return "<no output>"
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    if len(lines) <= max_lines:
        return "\n".join(lines) if lines else "<empty>"
    return "\n".join([f"... ({len(lines) - max_lines} earlier lines omitted)", *lines[-max_lines:]])


def poll_brp_ready(
    proc: subprocess.Popen[bytes], stderr_path: Path, timeout_secs: float
) -> float:
    start = time.monotonic()
    deadline = start + timeout_secs
    while time.monotonic() < deadline:
        rc = proc.poll()
        if rc is not None:
            raise RuntimeError(
                f"App exited prematurely with code {rc} before BRP became ready.\n"
                f"--- stderr ---\n{read_tail(stderr_path)}"
            )
        try:
            brp_call("rpc.discover", req_id=1)
            return time.monotonic() - start
        except (urllib.error.URLError, ConnectionError, OSError, TimeoutError):
            time.sleep(0.15)
    raise RuntimeError(
        f"Timed out after {timeout_secs:.1f}s waiting for BRP at {BRP_URL}.\n"
        f"--- stderr ---\n{read_tail(stderr_path)}"
    )


def unwrap_paused(val: object) -> bool:
    if isinstance(val, bool):
        return val
    if isinstance(val, list) and len(val) == 1 and isinstance(val[0], bool):
        return val[0]
    raise RuntimeError(f"Unexpected SimPaused BRP payload: {val!r}")


def check_stderr_hygiene(stderr_path: Path) -> list[str]:
    if not stderr_path.exists():
        return []
    hits: list[str] = []
    for idx, line in enumerate(
        stderr_path.read_text(encoding="utf-8", errors="replace").splitlines(), 1
    ):
        for label, pattern in STDERR_FORBIDDEN_PATTERNS:
            if pattern.search(line):
                hits.append(f"L{idx} [{label}]: {line}")
                break
    return hits


def run_smoke(no_build: bool, timeout_secs: float) -> int:
    check_display_available()

    if is_port_accepting(BRP_HOST, BRP_PORT):
        print(
            f"ERROR: Port {BRP_HOST}:{BRP_PORT} is already in use.\n"
            "Close any running Spacegame `--features dev` instance before running smoke_brp.py.",
            file=sys.stderr,
        )
        return 1

    if not no_build:
        print("[1/4] Building `app --features dev`...")
        build = subprocess.run(
            ["cargo", "build", "-p", "app", "--features", "dev"],
            cwd=REPO_ROOT,
            check=False,
        )
        if build.returncode != 0:
            print("ERROR: `cargo build -p app --features dev` failed.", file=sys.stderr)
            return build.returncode
    else:
        print("[1/4] Skipping build (--no-build).")

    with tempfile.TemporaryDirectory(prefix="spacegame_brp_smoke_") as tmp:
        tmp_dir = Path(tmp)
        (tmp_dir / "spacegame_settings.json").write_text(
            json.dumps(SEEDED_SETTINGS, indent=2), encoding="utf-8"
        )
        stdout_path = tmp_dir / "app_stdout.log"
        stderr_path = tmp_dir / "app_stderr.log"

        print(f"[2/4] Launching live dev binary in isolated CWD ({tmp_dir})...")
        run_cmd = ["cargo", "run"]
        cargo_config = REPO_ROOT / ".cargo" / "config.toml"
        if cargo_config.exists():
            run_cmd.extend(["--config", str(cargo_config)])
        run_cmd.extend(
            [
                "--manifest-path",
                str(REPO_ROOT / "Cargo.toml"),
                "-p",
                "app",
                "--features",
                "dev",
            ]
        )
        with stdout_path.open("wb") as out_f, stderr_path.open("wb") as err_f:
            proc = subprocess.Popen(
                run_cmd,
                cwd=tmp_dir,
                stdout=out_f,
                stderr=err_f,
            )

            try:
                boot_secs = poll_brp_ready(proc, stderr_path, timeout_secs)
                print(f"[3/4] BRP ready in {boot_secs:.2f}s; running world assertions...")

                # 1. SimPaused == false
                paused_resp = brp_call(
                    "world.get_resources",
                    {"resource": "sim::resources::player::SimPaused"},
                    req_id=2,
                )
                paused = unwrap_paused(paused_resp["result"]["value"])
                if paused:
                    raise RuntimeError(
                        f"Expected SimPaused == false, got true ({paused_resp})"
                    )

                # 2. ActiveSector resource exists & FrontierBay WorldConfig (`has_safe_zone == true`).
                # Note: `ActiveSector.current` is `#[reflect(ignore)]` (pure `domain::SectorId`),
                # so check `current == "FrontierBay"` if reflected plus `WorldConfig.has_safe_zone`.
                sector_resp = brp_call(
                    "world.get_resources",
                    {"resource": "sim::resources::world::ActiveSector"},
                    req_id=3,
                )
                sector_val = sector_resp["result"]["value"]
                if isinstance(sector_val, dict) and "current" in sector_val:
                    if sector_val["current"] != "FrontierBay":
                        raise RuntimeError(
                            f"Expected ActiveSector == FrontierBay, got {sector_val!r}"
                        )
                world_cfg = brp_call(
                    "world.get_resources",
                    {"resource": "sim::resources::world::WorldConfig"},
                    req_id=9,
                )["result"]["value"]
                if not world_cfg.get("has_safe_zone", False):
                    raise RuntimeError(
                        f"Expected FrontierBay WorldConfig.has_safe_zone == true, got {world_cfg!r}"
                    )
                current_sector = "FrontierBay"

                # 3. SimTickCounter advances over 0.5s
                ticks_1 = brp_call(
                    "world.get_resources",
                    {"resource": "sim::resources::world::SimTickCounter"},
                    req_id=4,
                )["result"]["value"]["ticks"]
                time.sleep(0.5)
                ticks_2 = brp_call(
                    "world.get_resources",
                    {"resource": "sim::resources::world::SimTickCounter"},
                    req_id=5,
                )["result"]["value"]["ticks"]
                if not (isinstance(ticks_1, int) and isinstance(ticks_2, int) and ticks_2 > ticks_1):
                    raise RuntimeError(
                        f"Expected SimTickCounter to advance over 0.5s (t1={ticks_1!r}, t2={ticks_2!r})"
                    )

                # 4. Exactly 1 live Player with Health.current > 0
                player_rows = brp_call(
                    "world.query",
                    {
                        "data": {
                            "components": [
                                "sim::components::Position2D",
                                "sim::components::Health",
                            ]
                        },
                        "filter": {"with": ["sim::components::Player"]},
                    },
                    req_id=6,
                )["result"]
                if len(player_rows) != 1:
                    raise RuntimeError(
                        f"Expected exactly 1 Player entity, got {len(player_rows)}: {player_rows}"
                    )
                player_hp = player_rows[0]["components"]["sim::components::Health"]["current"]
                if not (isinstance(player_hp, (int, float)) and player_hp > 0):
                    raise RuntimeError(f"Expected Player Health.current > 0, got {player_hp!r}")

                # 5. At least 1 live Alien spawned in FrontierBay
                alien_rows = brp_call(
                    "world.query",
                    {"data": {}, "filter": {"with": ["sim::components::Alien"]}},
                    req_id=7,
                )["result"]
                if len(alien_rows) < 1:
                    raise RuntimeError("Expected >= 1 Alien entity in initial sector, got 0")

                # 6. Clean shutdown via reflected AppExit::Success
                print("[4/4] Sending AppExit::Success over BRP...")
                brp_call(
                    "world.write_message",
                    {"message": "bevy_app::app::AppExit", "value": "Success"},
                    req_id=8,
                )
                try:
                    exit_code = proc.wait(timeout=5.0)
                except subprocess.TimeoutExpired as exc:
                    proc.terminate()
                    try:
                        proc.wait(timeout=3.0)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
                    raise RuntimeError(
                        "App did not exit within 5.0s after AppExit::Success.\n"
                        f"--- stderr ---\n{read_tail(stderr_path)}"
                    ) from exc

                if exit_code != 0:
                    raise RuntimeError(
                        f"Expected clean exit code 0, got {exit_code}.\n"
                        f"--- stderr ---\n{read_tail(stderr_path)}"
                    )
            except Exception:
                if proc.poll() is None:
                    proc.terminate()
                    try:
                        proc.wait(timeout=3.0)
                    except subprocess.TimeoutExpired:
                        proc.kill()
                        proc.wait()
                raise

        bad_lines = check_stderr_hygiene(stderr_path)
        if bad_lines:
            print("ERROR: Forbidden error/shader/panic lines found in stderr:", file=sys.stderr)
            for item in bad_lines[:20]:
                print(f"  {item}", file=sys.stderr)
            return 1

        tick_delta = ticks_2 - ticks_1
        print(
            f"BRP SMOKE PASS: boot={boot_secs:.2f}s | sector={current_sector} | "
            f"ticks=+{tick_delta} ({ticks_1}->{ticks_2}) | player_hp={player_hp:.0f} | "
            f"aliens={len(alien_rows)} | exit=0 | stderr=clean"
        )
        return 0


def main(argv: list[str] | None = None) -> int:
    raw_argv = sys.argv[1:] if argv is None else argv
    maybe_reexec_in_distrobox(raw_argv)

    parser = argparse.ArgumentParser(
        description="On-demand live GPU/BRP smoke test for Spacegame (Bevy 0.20.1)."
    )
    parser.add_argument(
        "--no-build",
        action="store_true",
        help="Skip `cargo build -p app --features dev` before launching.",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=30.0,
        help="Seconds to wait for BRP readiness after launch (default: 30).",
    )
    args = parser.parse_args(raw_argv)

    try:
        return run_smoke(no_build=args.no_build, timeout_secs=args.timeout)
    except Exception as exc:
        print(f"BRP SMOKE FAILED: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
