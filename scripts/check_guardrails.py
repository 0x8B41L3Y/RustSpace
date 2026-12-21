#!/usr/bin/env python3
"""Fast zero-dependency repository guardrail checker for Spacegame (Rust + Bevy 0.20.1).

Runs as Step 1 of ./scripts/verify.sh (fail-fast in < 1s before Cargo compilation).
Requires only Python 3.11+ standard library (uses stdlib `tomllib`).

Metrics & Policies:
- FILE_SIZE_BUDGET counts production lines (excluding `#[cfg(test)]` blocks) per
  `crates/*/src/**/*.rs` file, capped at 700 lines, with shrinking ratchet baselines
  in `scripts/guardrail_baselines.json`.
- All Rust scans run on comment-and-string-sanitized production code (preserving exact
  line numbers) so comments, string literals, and `#[cfg(test)]` modules never produce
  false positives.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

REPO_ROOT = Path(__file__).resolve().parent.parent
BASELINES_PATH = REPO_ROOT / "scripts" / "guardrail_baselines.json"

DEFAULT_FILE_SIZE_CAP = 700

# Crates or Bevy features strictly forbidden in headless `crates/sim/Cargo.toml`.
SIM_BANNED_DEPS_OR_FEATURES = frozenset(
    {
        "bevy_render",
        "bevy_winit",
        "bevy_window",
        "bevy_audio",
        "bevy_ui",
        "bevy_gizmos",
        "bevy_sprite",
        "bevy_text",
        "bevy_pbr",
        "bevy_core_pipeline",
        "bevy_post_process",
        "bevy_picking",
        "bevy_ui_widgets",
        "bevy_remote",
        "rodio",
        "winit",
        "wgpu",
        "cpal",
        "egui",
        "bevy_egui",
        "x11",
        "wayland",
        "wav",
        "vorbis",
        "mp3",
        "flac",
        "default_font",
        "tonemapping_luts",
        "smaa_luts",
        "ktx2",
        "zstd_rust",
        "png",
        "hdr",
        "dynamic_linking",
    }
)

# Explicitly verified Startup/asset-initialization locations allowed to call
# `Assets<Mesh>::add` or `Assets<ColorMaterial>::add` in `crates/app/src/`.
# Value `None` allows the entire file; a set of function names restricts `.add(`
# calls to those specific Startup/initializer functions inside mixed files.
GPU_ALLOC_ALLOWLIST: dict[str, set[str] | None] = {
    "crates/app/src/visuals/assets.rs": None,
    "crates/app/src/backdrop.rs": {"new"},
    "crates/app/src/boss_visuals/mod.rs": {"init_boss_vector_assets"},
    "crates/app/src/stronghold_visuals.rs": {"init_stronghold_vector_assets"},
    "crates/app/src/vfx/mod.rs": {"init_vfx_assets"},
}

DEFAULT_GPU_ASSET_IDENTS = frozenset(
    {"materials", "meshes", "mesh_assets", "material_assets"}
)

# Clippy lints permitted ONLY within existing pinned ratchet baselines.
RATCHETABLE_CLIPPY_LINTS = frozenset(
    {"clippy::too_many_arguments", "clippy::type_complexity"}
)


@dataclass(frozen=True)
class Violation:
    rule: str
    file: str
    line: int
    what: str
    fix: str
    anchor: str

    def format(self) -> str:
        return (
            f"[GUARDRAIL:{self.rule}] {self.file}:{self.line} — {self.what} "
            f"-> FIX: {self.fix} (See RECIPES.md#{self.anchor})"
        )


@dataclass(frozen=True)
class Hint:
    rule: str
    message: str

    def format(self) -> str:
        return f"[GUARDRAIL:HINT:{self.rule}] {self.message}"


_RUST_TOKEN_START_RE = re.compile(
    r"//|/\*|(?<![A-Za-z0-9_])[bc]?r#*\"|(?<![A-Za-z0-9_])[bc]\"|\"|(?<![A-Za-z0-9_])b'|'"
)
_BLOCK_COMMENT_DELIM_RE = re.compile(r"/\*|\*/")
_STR_END_RE = re.compile(r'\\.|"', re.DOTALL)
_NON_NEWLINE_RE = re.compile(r"[^\n]")


def _blank_preserving_newlines(chunk: str) -> str:
    return _NON_NEWLINE_RE.sub(" ", chunk)


def sanitize_rust(source: str) -> str:
    """Replaces Rust comments and string/char literals with spaces, preserving newlines.

    Handles:
    - Line comments (`// ...`)
    - Nested block comments (`/* ... /* ... */ ... */`)
    - Normal, byte, and C string literals (`"..."`, `b"..."`, `c"..."`)
    - Raw, raw-byte, and raw-C string literals (`r#"..."#`, `br#"..."#`, `cr#"..."#`)
    - Char and byte literals (`'x'`, `'\\''`, `b'\\n'`) without misclassifying lifetimes (`'a`)
    """
    n = len(source)
    out: list[str] = []
    pos = 0

    while pos < n:
        match = _RUST_TOKEN_START_RE.search(source, pos)
        if not match:
            out.append(source[pos:])
            break

        start = match.start()
        end = match.end()
        tok = match.group(0)
        if start > pos:
            out.append(source[pos:start])

        # Line comment: // ...
        if tok == "//":
            nl = source.find("\n", end)
            if nl == -1:
                out.append(" " * (n - start))
                pos = n
            else:
                out.append(" " * (nl - start))
                pos = nl
            continue

        # Nested block comment: /* ... */
        if tok == "/*":
            depth = 1
            scan = end
            while depth > 0:
                dm = _BLOCK_COMMENT_DELIM_RE.search(source, scan)
                if not dm:
                    scan = n
                    break
                depth += 1 if dm.group(0) == "/*" else -1
                scan = dm.end()
            out.append(_blank_preserving_newlines(source[start:scan]))
            pos = scan
            continue

        # Raw string literal: r"...", r#"..."#, br#"..."#, cr#"..."#
        if tok.endswith('"') and "r" in tok:
            hashes = tok.count("#")
            close_seq = '"' + ("#" * hashes)
            close_idx = source.find(close_seq, end)
            scan = n if close_idx == -1 else close_idx + len(close_seq)
            out.append(_blank_preserving_newlines(source[start:scan]))
            pos = scan
            continue

        # Normal / byte / C string literal: "...", b"...", c"..."
        if tok.endswith('"'):
            scan = end
            while True:
                sm = _STR_END_RE.search(source, scan)
                if not sm:
                    scan = n
                    break
                scan = sm.end()
                if sm.group(0) == '"':
                    break
            out.append(_blank_preserving_newlines(source[start:scan]))
            pos = scan
            continue

        # Char or byte literal: 'x', '\'', b'\n' (never lifetimes like 'a)
        q_idx = end - 1
        char_end = _match_char_literal_end(source, q_idx)
        if char_end is not None:
            out.append(_blank_preserving_newlines(source[start:char_end]))
            pos = char_end
        else:
            out.append(tok)
            pos = end

    return "".join(out)


def _match_char_literal_end(source: str, quote_idx: int) -> int | None:
    """If `source[quote_idx]` starts a valid char literal, returns end index (exclusive)."""
    n = len(source)
    if quote_idx + 2 >= n or source[quote_idx] != "'":
        return None
    nxt = source[quote_idx + 1]
    if nxt == "\n" or nxt == "'":
        return None
    if nxt == "\\":
        j = quote_idx + 2
        if j >= n:
            return None
        # Skip escaped character (e.g. \', \\, \n, \x7f, \u{1F600})
        j += 1
        limit = min(n, quote_idx + 18)
        while j < limit and source[j] != "\n":
            if source[j] == "'":
                return j + 1
            j += 1
        return None
    if source[quote_idx + 2] == "'":
        return quote_idx + 3
    return None


CFG_TEST_RE = re.compile(
    r"#\s*\[\s*(?:cfg\s*\(\s*(?:test|all\s*\((?![^)]*not\s*\(\s*test\s*\))[^)]*\btest\b[^)]*\))\s*\)|(?:[A-Za-z0-9_]+::)*test)\s*\]"
)


def strip_cfg_test(sanitized: str) -> tuple[str, int]:
    """Masks out all `#[cfg(test)]` items while preserving newlines.

    Returns `(production_sanitized, production_line_count)`.
    """
    n = len(sanitized)
    total_lines = len(sanitized.splitlines())
    if total_lines == 0:
        return sanitized, 0

    first_match = CFG_TEST_RE.search(sanitized)
    if not first_match:
        return sanitized, total_lines

    out: list[str] = []
    test_line_indices: set[int] = set()
    copy_pos = 0
    match: re.Match[str] | None = first_match

    while match is not None:
        item_start = match.start()
        j = match.end()

        # Skip whitespace and any chained outer attributes `#[...]`
        while j < n:
            while j < n and sanitized[j].isspace():
                j += 1
            if j + 1 < n and sanitized[j] == "#" and sanitized[j + 1] == "[":
                bracket_depth = 0
                j += 1
                while j < n:
                    if sanitized[j] == "[":
                        bracket_depth += 1
                    elif sanitized[j] == "]":
                        bracket_depth -= 1
                        if bracket_depth == 0:
                            j += 1
                            break
                    j += 1
            else:
                break

        # Advance to item terminator (`;` at depth 0 or matching `{ ... }`)
        paren_depth = 0
        bracket_depth = 0
        item_end = n
        while j < n:
            c = sanitized[j]
            if c == "(":
                paren_depth += 1
            elif c == ")":
                paren_depth = max(0, paren_depth - 1)
            elif c == "[":
                bracket_depth += 1
            elif c == "]":
                bracket_depth = max(0, bracket_depth - 1)
            elif paren_depth == 0 and bracket_depth == 0:
                if c == ";":
                    item_end = j + 1
                    break
                if c == "{":
                    brace_depth = 1
                    j += 1
                    while j < n and brace_depth > 0:
                        if sanitized[j] == "{":
                            brace_depth += 1
                        elif sanitized[j] == "}":
                            brace_depth -= 1
                        j += 1
                    item_end = j
                    break
            j += 1

        start_line = sanitized.count("\n", 0, item_start)
        end_line = sanitized.count("\n", 0, max(item_start, item_end - 1))
        for ln in range(start_line, end_line + 1):
            test_line_indices.add(ln)

        out.append(sanitized[copy_pos:item_start])
        out.append(_blank_preserving_newlines(sanitized[item_start:item_end]))
        copy_pos = item_end
        match = CFG_TEST_RE.search(sanitized, max(item_end, match.end()))

    out.append(sanitized[copy_pos:])
    prod_lines = max(0, total_lines - len(test_line_indices))
    return "".join(out), prod_lines


def line_of(text: str, offset: int) -> int:
    return text.count("\n", 0, offset) + 1


def find_toml_line(raw_toml: str, needle: str) -> int:
    for idx, line in enumerate(raw_toml.splitlines(), 1):
        if needle in line:
            return idx
    return 1


def _collect_toml_dep_tables(data: dict) -> list[dict]:
    tables: list[dict] = []
    for key in ("dependencies", "dev-dependencies", "build-dependencies"):
        tbl = data.get(key)
        if isinstance(tbl, dict):
            tables.append(tbl)
    target = data.get("target")
    if isinstance(target, dict):
        for target_cfg in target.values():
            if isinstance(target_cfg, dict):
                for key in ("dependencies", "dev-dependencies", "build-dependencies"):
                    tbl = target_cfg.get(key)
                    if isinstance(tbl, dict):
                        tables.append(tbl)
    return tables


def check_crate_boundaries(
    domain_toml_text: str, sim_toml_text: str
) -> list[Violation]:
    violations: list[Violation] = []

    # 1. crates/domain must have ZERO bevy dependencies
    domain_data = tomllib.loads(domain_toml_text)
    for tbl in _collect_toml_dep_tables(domain_data):
        for dep_name, spec in tbl.items():
            pkg_name = spec.get("package", dep_name) if isinstance(spec, dict) else dep_name
            if "bevy" in dep_name.lower() or "bevy" in str(pkg_name).lower():
                violations.append(
                    Violation(
                        rule="CRATE_BOUNDARY",
                        file="crates/domain/Cargo.toml",
                        line=find_toml_line(domain_toml_text, dep_name),
                        what=f"crates/domain must have ZERO bevy dependencies (found '{dep_name}')",
                        fix="keep pure Rust formulas in crates/domain and move ECS types to crates/sim",
                        anchor="recipe-2",
                    )
                )

    # 2. crates/sim must stay 100% headless (no rendering/window/audio/UI crates or features)
    sim_data = tomllib.loads(sim_toml_text)
    for tbl in _collect_toml_dep_tables(sim_data):
        for dep_name, spec in tbl.items():
            pkg_name = spec.get("package", dep_name) if isinstance(spec, dict) else dep_name
            lower_dep = dep_name.lower()
            lower_pkg = str(pkg_name).lower()

            if lower_dep in SIM_BANNED_DEPS_OR_FEATURES or lower_pkg in SIM_BANNED_DEPS_OR_FEATURES:
                violations.append(
                    Violation(
                        rule="CRATE_BOUNDARY",
                        file="crates/sim/Cargo.toml",
                        line=find_toml_line(sim_toml_text, dep_name),
                        what=f"crates/sim forbids rendering/window/audio/UI crate '{dep_name}'",
                        fix="move rendering/window/audio/UI dependencies to crates/app/Cargo.toml",
                        anchor="recipe-2",
                    )
                )

            if lower_pkg == "bevy":
                if not isinstance(spec, dict) or spec.get("default-features") is not False:
                    violations.append(
                        Violation(
                            rule="CRATE_BOUNDARY",
                            file="crates/sim/Cargo.toml",
                            line=find_toml_line(sim_toml_text, dep_name),
                            what="crates/sim bevy dependency must set `default-features = false`",
                            fix='set `default-features = false` on bevy in crates/sim/Cargo.toml',
                            anchor="recipe-2",
                        )
                    )
                if isinstance(spec, dict):
                    for feat in spec.get("features", []):
                        if str(feat).lower() in SIM_BANNED_DEPS_OR_FEATURES:
                            violations.append(
                                Violation(
                                    rule="CRATE_BOUNDARY",
                                    file="crates/sim/Cargo.toml",
                                    line=find_toml_line(sim_toml_text, str(feat)),
                                    what=f"crates/sim bevy feature '{feat}' pulls rendering/window/audio/UI",
                                    fix="remove GPU/window/audio/UI features from crates/sim and keep them in crates/app",
                                    anchor="recipe-2",
                                )
                            )

    return violations


BEVY_020_PATTERNS: list[tuple[re.Pattern[str], str, str, str]] = [
    (
        re.compile(
            r"\b(?:SpriteBundle|MaterialMesh2dBundle|Camera2dBundle|Text2dBundle|SpatialBundle|AudioBundle)\b"
        ),
        "legacy pre-0.20 `*Bundle` struct",
        "spawn required components directly: `(Mesh2d(mesh), MeshMaterial2d(mat), Transform::...)`, `Camera2d`, or `(AudioPlayer::new(h), PlaybackSettings::DESPAWN)`",
        "recipe-1",
    ),
    (
        re.compile(r"\b(?:NodeBundle|TextBundle|ButtonBundle|ImageBundle)\b"),
        "legacy pre-0.20 UI `*Bundle` struct",
        "use Bevy 0.20 `Node`/`Text`/`UiButton` + `Hovered` via `crates/app/src/ui/widgets.rs`",
        "recipe-5",
    ),
    (
        re.compile(r"\bChildBuilder\b"),
        "legacy `ChildBuilder` hierarchy builder type",
        "use `&mut ChildSpawnerCommands` in Bevy 0.20 `.with_children(...)` helpers",
        "recipe-5",
    ),
    (
        re.compile(r"\.\s*despawn_recursive\s*\("),
        "removed `.despawn_recursive()` method",
        "use `commands.entity(e).despawn()` (recursive by default in Bevy 0.20)",
        "recipe-1",
    ),
    (
        re.compile(r"\.\s*get_single(?:_mut)?\s*\("),
        "removed `.get_single()` / `.get_single_mut()` query method",
        "use `query.single()` / `query.single_mut()` (returns `Result` directly in Bevy 0.20)",
        "recipe-1",
    ),
    (
        re.compile(r"\.\s*add_event\s*(?:::<|\()"),
        "legacy `.add_event(...)` buffered event registration",
        "use `app.add_message::<T>()` with `#[derive(Message)]`",
        "recipe-1",
    ),
    (
        re.compile(r"\bEventReader\s*<"),
        "legacy `EventReader<T>` parameter",
        "use `MessageReader<T>`",
        "recipe-1",
    ),
    (
        re.compile(r"\bEventWriter\s*<"),
        "legacy `EventWriter<T>` parameter",
        "use `MessageWriter<T>` and `writer.write(...)`",
        "recipe-1",
    ),
    (
        re.compile(r"#\s*\[\s*derive\s*\([^]]*\bEvent\b[^]]*\)\s*\]"),
        "legacy `#[derive(Event)]` where buffered `Message` is required",
        "use `#[derive(Message)]` + `app.add_message::<T>()` (or `#[derive(EntityEvent)]` for targeted observers)",
        "recipe-1",
    ),
]


def check_bevy_020_api(rel_path: str, prod_code: str) -> list[Violation]:
    violations: list[Violation] = []
    for pattern, what, fix, anchor in BEVY_020_PATTERNS:
        for match in pattern.finditer(prod_code):
            tok = " ".join(match.group(0).split())
            violations.append(
                Violation(
                    rule="BEVY_020_API",
                    file=rel_path,
                    line=line_of(prod_code, match.start()),
                    what=f"{what} (`{tok}`)",
                    fix=fix,
                    anchor=anchor,
                )
            )
    return violations


PROD_PANIC_RE = re.compile(
    r"(?:\.\s*unwrap\s*\(\s*\)|\.\s*expect\s*\(|\bpanic!\s*[\(\[\{]|\btodo!\s*[\(\[\{]|\bunimplemented!\s*[\(\[\{])"
)


def find_prod_panics(prod_code: str) -> list[tuple[int, str]]:
    hits: list[tuple[int, str]] = []
    for match in PROD_PANIC_RE.finditer(prod_code):
        tok = " ".join(match.group(0).split())
        hits.append((line_of(prod_code, match.start()), tok))
    return hits


ALLOW_ATTR_RE = re.compile(r"#!?\s*\[\s*allow\s*\(([^]]*)\)\s*\]", re.DOTALL)


def find_flagged_allows(prod_code: str) -> tuple[list[tuple[int, str]], list[tuple[int, str]]]:
    """Returns `(always_forbidden_hits, ratchetable_clippy_hits)` as `(line, lint_name)`."""
    forbidden: list[tuple[int, str]] = []
    ratchetable: list[tuple[int, str]] = []

    for match in ALLOW_ATTR_RE.finditer(prod_code):
        attr_line = line_of(prod_code, match.start())
        raw_lints = match.group(1)
        for part in raw_lints.split(","):
            lint = "".join(part.split())
            if not lint:
                continue
            if lint == "dead_code" or lint == "unused" or lint.startswith("unused_"):
                forbidden.append((attr_line, lint))
            elif lint.startswith("clippy::"):
                if lint in RATCHETABLE_CLIPPY_LINTS:
                    ratchetable.append((attr_line, lint))
                else:
                    forbidden.append((attr_line, lint))

    return forbidden, ratchetable


FN_DEF_RE = re.compile(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)\b")
ASSET_PARAM_RE = re.compile(
    r"\b(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*:\s*(?:ResMut\s*<\s*(?:'[A-Za-z_][A-Za-z0-9_]*\s*,\s*)?|&\s*(?:'[A-Za-z_][A-Za-z0-9_]*\s+)?mut\s+(?:ResMut\s*<\s*(?:'[A-Za-z_][A-Za-z0-9_]*\s*,\s*)?)?)Assets\s*<\s*(?:Mesh|[A-Za-z_][A-Za-z0-9_:]*Material)\s*>"
)
ADD_SYSTEMS_START_RE = re.compile(
    r"\.\s*add_systems\s*\(\s*(Startup|PreStartup|PostStartup|Update|FixedUpdate|PreUpdate|PostUpdate)\s*,"
)
SCHEDULE_MODIFIER_START_RE = re.compile(
    r"\.\s*(?:after|before|run_if|distributive_run_if|in_set|ambiguous_with|ambiguous_with_all)\s*\("
)
PATH_IDENT_RE = re.compile(r"\b(?:[A-Za-z_][A-Za-z0-9_]*::)*([A-Za-z_][A-Za-z0-9_]*)\b")


def _strip_schedule_modifiers(expr: str) -> str:
    """Strips `.after(...)` / `.before(...)` / `.run_if(...)` / `.in_set(...)` argument spans."""
    chars = list(expr)
    n = len(expr)
    pos = 0
    while True:
        m = SCHEDULE_MODIFIER_START_RE.search(expr, pos)
        if not m:
            break
        j = m.end()
        depth = 1
        while j < n and depth > 0:
            if expr[j] == "(":
                depth += 1
            elif expr[j] == ")":
                depth -= 1
            j += 1
        for k in range(m.start(), j):
            if chars[k] != "\n":
                chars[k] = " "
        pos = j
    return "".join(chars)


def discover_startup_only_system_fns(app_prod_files: dict[str, str]) -> set[str]:
    """Finds system function names registered in `*Startup` and never in `*Update`."""
    startup_fns: set[str] = set()
    update_fns: set[str] = set()

    for code in app_prod_files.values():
        n = len(code)
        for m in ADD_SYSTEMS_START_RE.finditer(code):
            sched = m.group(1)
            j = m.end()
            depth = 1
            while j < n and depth > 0:
                if code[j] == "(":
                    depth += 1
                elif code[j] == ")":
                    depth -= 1
                j += 1
            body = _strip_schedule_modifiers(code[m.end() : max(m.end(), j - 1)])
            names = {
                im.group(1)
                for im in PATH_IDENT_RE.finditer(body)
                if im.group(1) != "chain"
            }
            if "Startup" in sched:
                startup_fns.update(names)
            else:
                update_fns.update(names)

    return startup_fns - update_fns


def _find_function_spans(prod_code: str) -> list[tuple[str, int, int]]:
    """Returns list of `(fn_name, body_start, body_end)` spans in sanitized Rust code."""
    spans: list[tuple[str, int, int]] = []
    n = len(prod_code)

    for match in FN_DEF_RE.finditer(prod_code):
        name = match.group(1)
        j = match.end()
        paren_depth = 0
        bracket_depth = 0
        while j < n:
            c = prod_code[j]
            if c == "(":
                paren_depth += 1
            elif c == ")":
                paren_depth = max(0, paren_depth - 1)
            elif c == "[":
                bracket_depth += 1
            elif c == "]":
                bracket_depth = max(0, bracket_depth - 1)
            elif paren_depth == 0 and bracket_depth == 0:
                if c == ";":
                    break
                if c == "{":
                    body_start = j
                    brace_depth = 1
                    j += 1
                    while j < n and brace_depth > 0:
                        if prod_code[j] == "{":
                            brace_depth += 1
                        elif prod_code[j] == "}":
                            brace_depth -= 1
                        j += 1
                    spans.append((name, body_start, j))
                    break
            j += 1
    return spans


def check_runtime_gpu_alloc(
    rel_path: str, prod_code: str, startup_only_fns: set[str] | None = None
) -> list[Violation]:
    if not rel_path.startswith("crates/app/src/"):
        return []

    if rel_path.startswith("crates/app/src/visuals/assets/"):
        return []

    if rel_path in GPU_ALLOC_ALLOWLIST and GPU_ALLOC_ALLOWLIST[rel_path] is None:
        return []

    allowed_fns = set(GPU_ALLOC_ALLOWLIST.get(rel_path) or set())
    if startup_only_fns:
        allowed_fns.update(startup_only_fns)

    idents = set(DEFAULT_GPU_ASSET_IDENTS)
    for m in ASSET_PARAM_RE.finditer(prod_code):
        idents.add(m.group(1))

    add_re = re.compile(
        r"\b(?:" + "|".join(re.escape(i) for i in sorted(idents)) + r")\s*\.\s*add\s*\("
    )
    matches = list(add_re.finditer(prod_code))
    if not matches:
        return []

    fn_spans = _find_function_spans(prod_code) if allowed_fns else []
    violations: list[Violation] = []

    for m in matches:
        offset = m.start()
        allowed = False
        for fn_name, start, end in fn_spans:
            if start <= offset < end and fn_name in allowed_fns:
                allowed = True
                break
        if not allowed:
            tok = " ".join(m.group(0).split())
            violations.append(
                Violation(
                    rule="NO_RUNTIME_GPU_ALLOC",
                    file=rel_path,
                    line=line_of(prod_code, offset),
                    what=f"runtime GPU asset allocation `{tok}...)` outside Startup asset initializer",
                    fix="pre-allocate meshes/materials in a `Startup`-registered asset system (e.g. `VectorAssets`/`BossVectorAssets`) and `.clone()` handles in `Update`",
                    anchor="recipe-1",
                )
            )

    return violations


AUDIO_PARTIAL_DRAIN_RE = re.compile(
    r"\.\s*read\s*\(\s*\)\s*\.\s*next\s*\(\s*\)"
)


def check_audio_full_drain(rel_path: str, prod_code: str) -> list[Violation]:
    if not rel_path.startswith("crates/app/src/"):
        return []
    violations: list[Violation] = []
    for m in AUDIO_PARTIAL_DRAIN_RE.finditer(prod_code):
        violations.append(
            Violation(
                rule="AUDIO_FULL_DRAIN",
                file=rel_path,
                line=line_of(prod_code, m.start()),
                what="partial MessageReader drain `.read().next()` leaks queued events to later frames",
                fix="drain the full cursor with `drain_any(&mut reader)` or `for _ in reader.read()`",
                anchor="recipe-4",
            )
        )
    return violations


LEGACY_MIGRATION_ITEM_RE = re.compile(
    r"\b(?:struct|enum|type|fn|const)\s+([A-Za-z0-9_]*(?:Legacy|Migrat[A-Za-z0-9_]*|SaveDataV\d+|SaveFileEnvelopeV\d+|EnvelopeV\d+)[A-Za-z0-9_]*)\b",
    re.IGNORECASE,
)
LEGACY_VERSION_BRANCH_RE = re.compile(
    r"(?:\bmatch\s+envelope\s*\.\s*version\b|\benvelope\s*\.\s*version\s*(?:<=|<)\s*(?:\d+|SAVE_FORMAT_VERSION)\b|\benvelope\s*\.\s*version\s*==\s*\d+\b)"
)
STRICT_VERSION_CHECK_RE = re.compile(
    r"(?:\benvelope\s*\.\s*version\s*!=\s*SAVE_FORMAT_VERSION\b|\bSAVE_FORMAT_VERSION\s*!=\s*envelope\s*\.\s*version\b)"
)
DECODE_FN_RE = re.compile(r"\bfn\s+decode_and_validate_save\b")
FROZEN_GOLDEN_FIXTURE_RE = re.compile(
    r"\b(?:GOLDEN_SAVE(?:_V\d+)?|LEGACY_V\d+_SAVE|FROZEN_V\d+_SAVE)\b",
    re.IGNORECASE,
)


def check_no_legacy_save_migrations(
    rel_path: str, full_sanitized: str, prod_code: str
) -> list[Violation]:
    if rel_path != "crates/domain/src/save.rs" and not rel_path.startswith(
        "crates/domain/src/save/"
    ):
        return []
    violations: list[Violation] = []

    if DECODE_FN_RE.search(prod_code) and not STRICT_VERSION_CHECK_RE.search(prod_code):
        violations.append(
            Violation(
                rule="NO_LEGACY_SAVE_MIGRATIONS",
                file=rel_path,
                line=1,
                what="missing strict `envelope.version != SAVE_FORMAT_VERSION` check in `decode_and_validate_save`",
                fix="keep strict version equality rejection and bump `SAVE_FORMAT_VERSION` on schema changes (zero legacy migrations pre-launch)",
                anchor="recipe-3",
            )
        )

    for m in LEGACY_MIGRATION_ITEM_RE.finditer(prod_code):
        violations.append(
            Violation(
                rule="NO_LEGACY_SAVE_MIGRATIONS",
                file=rel_path,
                line=line_of(prod_code, m.start()),
                what=f"legacy save migration item `{m.group(1)}` violates pre-launch zero-migration policy",
                fix="remove legacy migration shims and cleanly bump `SAVE_FORMAT_VERSION` instead",
                anchor="recipe-3",
            )
        )

    for m in LEGACY_VERSION_BRANCH_RE.finditer(prod_code):
        tok = " ".join(m.group(0).split())
        violations.append(
            Violation(
                rule="NO_LEGACY_SAVE_MIGRATIONS",
                file=rel_path,
                line=line_of(prod_code, m.start()),
                what=f"multi-version save branching `{tok}` violates pre-launch zero-migration policy",
                fix="reject any `envelope.version != SAVE_FORMAT_VERSION` and bump `SAVE_FORMAT_VERSION` cleanly",
                anchor="recipe-3",
            )
        )

    for m in FROZEN_GOLDEN_FIXTURE_RE.finditer(full_sanitized):
        violations.append(
            Violation(
                rule="NO_LEGACY_SAVE_MIGRATIONS",
                file=rel_path,
                line=line_of(full_sanitized, m.start()),
                what=f"frozen legacy save fixture `{m.group(0)}` violates pre-launch policy",
                fix="delete obsolete frozen v1 save fixtures and test current `SAVE_FORMAT_VERSION` round-trips",
                anchor="recipe-3",
            )
        )

    return violations


SPAWN_CALL_RE = re.compile(r"\.\s*spawn\s*\(")
CHILDREN_MACRO_RE = re.compile(r"\bchildren!\s*\[")
UI_BUTTON_RE = re.compile(r"\bUiButton\b")
TEXT_NEW_RE = re.compile(r"\bText\s*::\s*new\s*\(")
PICKABLE_IGNORE_RE = re.compile(r"\bPickable\s*::\s*IGNORE\b")
CHAIN_METHOD_RE = re.compile(r"\s*\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*(?:::<[^>]*>\s*)?\(")
LET_BIND_BEFORE_SPAWN_RE = re.compile(
    r"\blet\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*=\s*[^;{}]*$"
)


def _find_balanced_end(text: str, open_idx: int, open_ch: str, close_ch: str) -> int | None:
    """Returns the exclusive end index matching `text[open_idx] == open_ch`."""
    n = len(text)
    if open_idx >= n or text[open_idx] != open_ch:
        return None
    depth = 1
    j = open_idx + 1
    while j < n and depth > 0:
        c = text[j]
        if c == open_ch:
            depth += 1
        elif c == close_ch:
            depth -= 1
        j += 1
    return j if depth == 0 else None


def _find_children_macro_spans(text: str, start: int, end: int) -> list[tuple[int, int, int]]:
    """Returns `(macro_start, bracket_body_start, macro_end)` for top-level `children![...]` in `text[start:end]`."""
    spans: list[tuple[int, int, int]] = []
    pos = start
    while pos < end:
        m = CHILDREN_MACRO_RE.search(text, pos, end)
        if not m:
            break
        open_bracket = m.end() - 1
        macro_end = _find_balanced_end(text, open_bracket, "[", "]")
        if macro_end is None or macro_end > end:
            break
        spans.append((m.start(), open_bracket + 1, macro_end))
        pos = macro_end
    return spans


def _mask_spans(chunk: str, base_offset: int, spans: list[tuple[int, int]]) -> str:
    """Replaces `[s - base_offset : e - base_offset]` spans with spaces, preserving newlines."""
    if not spans:
        return chunk
    chars = list(chunk)
    for s, e in spans:
        rel_s = max(0, s - base_offset)
        rel_e = min(len(chars), e - base_offset)
        for k in range(rel_s, rel_e):
            if chars[k] != "\n":
                chars[k] = " "
    return "".join(chars)


def _split_top_level_commas(chunk: str) -> list[tuple[int, int]]:
    """Splits a slice on top-level commas (outside `()`, `[]`, `{}`), returning `(s, e)` ranges."""
    parts: list[tuple[int, int]] = []
    paren = 0
    bracket = 0
    brace = 0
    seg_start = 0
    for idx, c in enumerate(chunk):
        if c == "(":
            paren += 1
        elif c == ")":
            paren = max(0, paren - 1)
        elif c == "[":
            bracket += 1
        elif c == "]":
            bracket = max(0, bracket - 1)
        elif c == "{":
            brace += 1
        elif c == "}":
            brace = max(0, brace - 1)
        elif c == "," and paren == 0 and bracket == 0 and brace == 0:
            parts.append((seg_start, idx))
            seg_start = idx + 1
    if seg_start < len(chunk):
        parts.append((seg_start, len(chunk)))
    return parts


def _check_children_macro_items(
    rel_path: str,
    prod_code: str,
    body_start: int,
    body_end: int,
    seen_offsets: set[int],
    violations: list[Violation],
) -> None:
    chunk = prod_code[body_start:body_end]
    for rel_s, rel_e in _split_top_level_commas(chunk):
        item_s = body_start + rel_s
        item_e = body_start + rel_e
        if not prod_code[item_s:item_e].strip():
            continue
        nested = _find_children_macro_spans(prod_code, item_s, item_e)
        for _, n_body_s, n_end in nested:
            _check_children_macro_items(
                rel_path, prod_code, n_body_s, n_end - 1, seen_offsets, violations
            )
        masked = _mask_spans(
            prod_code[item_s:item_e], item_s, [(s, e) for s, _, e in nested]
        )
        tm = TEXT_NEW_RE.search(masked)
        if tm and not PICKABLE_IGNORE_RE.search(masked):
            abs_off = item_s + tm.start()
            if abs_off not in seen_offsets:
                seen_offsets.add(abs_off)
                violations.append(
                    Violation(
                        rule="UI_BUTTON_PICKABLE_IGNORE",
                        file=rel_path,
                        line=line_of(prod_code, abs_off),
                        what="descendant `Text::new(...)` inside a `UiButton` is missing `Pickable::IGNORE`",
                        fix="add `Pickable::IGNORE` to the child `Text::new(...)` bundle (or use `crates/app/src/ui/widgets.rs` button builders)",
                        anchor="recipe-5",
                    )
                )


def _check_button_children_block(
    rel_path: str,
    prod_code: str,
    block_start: int,
    block_end: int,
    seen_offsets: set[int],
    violations: list[Violation],
) -> None:
    """Checks all descendant `.spawn(...)` and `children![...]` bundles inside a `UiButton` subtree."""
    for sm in SPAWN_CALL_RE.finditer(prod_code, block_start, block_end):
        open_paren = sm.end() - 1
        call_end = _find_balanced_end(prod_code, open_paren, "(", ")")
        if call_end is None or call_end > block_end:
            continue
        arg_s = open_paren + 1
        arg_e = call_end - 1

        # Recurse into any `children![...]` inside this descendant spawn.
        nested_macros = _find_children_macro_spans(prod_code, arg_s, arg_e)
        for _, m_body_s, m_end in nested_macros:
            _check_children_macro_items(
                rel_path, prod_code, m_body_s, m_end - 1, seen_offsets, violations
            )

        # Also inspect chained `.insert(...)` calls attached to this descendant spawn.
        chain_inserts: list[str] = []
        scan = call_end
        while scan < block_end:
            cm = CHAIN_METHOD_RE.match(prod_code, scan, block_end)
            if not cm:
                break
            m_open = cm.end() - 1
            m_end = _find_balanced_end(prod_code, m_open, "(", ")")
            if m_end is None or m_end > block_end:
                break
            if cm.group(1) in ("insert", "insert_if_new"):
                chain_inserts.append(prod_code[m_open + 1 : m_end - 1])
            scan = m_end

        masked_arg = _mask_spans(
            prod_code[arg_s:arg_e], arg_s, [(s, e) for s, _, e in nested_macros]
        )
        tm = TEXT_NEW_RE.search(masked_arg)
        if tm:
            has_ignore = bool(PICKABLE_IGNORE_RE.search(masked_arg)) or any(
                PICKABLE_IGNORE_RE.search(ins) for ins in chain_inserts
            )
            if not has_ignore:
                abs_off = arg_s + tm.start()
                if abs_off not in seen_offsets:
                    seen_offsets.add(abs_off)
                    violations.append(
                        Violation(
                            rule="UI_BUTTON_PICKABLE_IGNORE",
                            file=rel_path,
                            line=line_of(prod_code, abs_off),
                            what="descendant `Text::new(...)` inside a `UiButton` is missing `Pickable::IGNORE`",
                            fix="add `Pickable::IGNORE` to the child `Text::new(...)` bundle (or use `crates/app/src/ui/widgets.rs` button builders)",
                            anchor="recipe-5",
                        )
                    )


def _find_var_with_children_in_block(
    prod_code: str, var_name: str, search_start: int
) -> list[tuple[int, int]]:
    """Finds `<var_name>.with_children(...)` spans within the enclosing `{ ... }` block."""
    results: list[tuple[int, int]] = []
    n = len(prod_code)
    var_call_re = re.compile(
        rf"\b{re.escape(var_name)}\s*\.\s*with_children\s*\("
    )
    shadow_re = re.compile(rf"\blet\s+(?:mut\s+)?{re.escape(var_name)}\b")
    brace_depth = 0
    pos = search_start
    while pos < n:
        c = prod_code[pos]
        if c == "{":
            brace_depth += 1
            pos += 1
            continue
        if c == "}":
            if brace_depth == 0:
                break
            brace_depth -= 1
            pos += 1
            continue
        if brace_depth == 0:
            if shadow_re.match(prod_code, pos):
                break
            vm = var_call_re.match(prod_code, pos)
            if vm:
                open_p = vm.end() - 1
                end_p = _find_balanced_end(prod_code, open_p, "(", ")")
                if end_p is None:
                    break
                results.append((open_p + 1, end_p - 1))
                pos = end_p
                continue
        pos += 1
    return results


def check_ui_button_pickable_ignore(rel_path: str, prod_code: str) -> list[Violation]:
    """Ensures every descendant `Text::new(...)` inside a `UiButton` carries `Pickable::IGNORE`."""
    if not rel_path.startswith("crates/app/src/ui/"):
        return []
    if not UI_BUTTON_RE.search(prod_code):
        return []

    violations: list[Violation] = []
    seen_offsets: set[int] = set()
    n = len(prod_code)

    for sm in SPAWN_CALL_RE.finditer(prod_code):
        open_paren = sm.end() - 1
        call_end = _find_balanced_end(prod_code, open_paren, "(", ")")
        if call_end is None:
            continue
        arg_s = open_paren + 1
        arg_e = call_end - 1

        # Mask inline `children![...]` before checking whether THIS spawn is a `UiButton`.
        inline_macros = _find_children_macro_spans(prod_code, arg_s, arg_e)
        own_bundle = _mask_spans(
            prod_code[arg_s:arg_e], arg_s, [(s, e) for s, _, e in inline_macros]
        )
        if not UI_BUTTON_RE.search(own_bundle):
            continue

        # 1. Check inline `children![...]` attached to this `UiButton`.
        for _, m_body_s, m_end in inline_macros:
            _check_children_macro_items(
                rel_path, prod_code, m_body_s, m_end - 1, seen_offsets, violations
            )

        # 2. Check chained `.with_children(...)` directly following `.spawn(...)`.
        scan = call_end
        while scan < n:
            cm = CHAIN_METHOD_RE.match(prod_code, scan)
            if not cm:
                break
            m_open = cm.end() - 1
            m_end = _find_balanced_end(prod_code, m_open, "(", ")")
            if m_end is None:
                break
            if cm.group(1) == "with_children":
                _check_button_children_block(
                    rel_path, prod_code, m_open + 1, m_end - 1, seen_offsets, violations
                )
            scan = m_end

        # 3. Check `let mut cmd = parent.spawn((UiButton, ...)); ... cmd.with_children(...)`.
        stmt_start = max(
            prod_code.rfind(";", 0, sm.start()),
            prod_code.rfind("{", 0, sm.start()),
            prod_code.rfind("}", 0, sm.start()),
        )
        prefix = prod_code[stmt_start + 1 : sm.start()]
        lm = LET_BIND_BEFORE_SPAWN_RE.search(prefix)
        if lm:
            var_name = lm.group(1)
            semi_pos = prod_code.find(";", scan)
            if semi_pos != -1:
                for child_s, child_e in _find_var_with_children_in_block(
                    prod_code, var_name, semi_pos + 1
                ):
                    _check_button_children_block(
                        rel_path, prod_code, child_s, child_e, seen_offsets, violations
                    )

    return violations


def load_baselines(path: Path) -> dict:
    if not path.exists():
        raise FileNotFoundError(
            f"Missing guardrail baseline file: {path.relative_to(REPO_ROOT)}"
        )
    with path.open("r", encoding="utf-8") as fh:
        return json.load(fh)


def discover_src_rs_files(repo_root: Path) -> list[Path]:
    return sorted(repo_root.glob("crates/*/src/**/*.rs"))


def run_repo_checks(
    repo_root: Path, baselines: dict
) -> tuple[list[Violation], list[Hint], dict[str, dict[str, int]]]:
    violations: list[Violation] = []
    hints: list[Hint] = []

    size_cap = int(baselines.get("file_size_cap_prod_lines", DEFAULT_FILE_SIZE_CAP))
    size_baseline: dict[str, int] = dict(baselines.get("file_size_budget", {}))
    allows_baseline: dict[str, int] = dict(baselines.get("no_new_allows", {}))
    panics_baseline: dict[str, int] = dict(baselines.get("no_prod_panics", {}))

    # 1. Crate boundaries
    domain_toml = (repo_root / "crates/domain/Cargo.toml").read_text(encoding="utf-8")
    sim_toml = (repo_root / "crates/sim/Cargo.toml").read_text(encoding="utf-8")
    violations.extend(check_crate_boundaries(domain_toml, sim_toml))

    live_size_oversized: dict[str, int] = {}
    live_allows_counts: dict[str, int] = {}
    live_panics_counts: dict[str, int] = {}

    seen_files: set[str] = set()
    parsed_files: list[tuple[str, str, str, int]] = []
    app_prod_files: dict[str, str] = {}

    for path in discover_src_rs_files(repo_root):
        rel = path.relative_to(repo_root).as_posix()
        seen_files.add(rel)
        raw = path.read_text(encoding="utf-8")
        full_sanitized = sanitize_rust(raw)
        prod_code, prod_lines = strip_cfg_test(full_sanitized)
        parsed_files.append((rel, full_sanitized, prod_code, prod_lines))
        if rel.startswith("crates/app/src/"):
            app_prod_files[rel] = prod_code

    startup_only_fns = discover_startup_only_system_fns(app_prod_files)

    # Detect split monolith directories (e.g. `foo.rs` split into `foo/*.rs` before baseline update)
    split_parent_allows: dict[str, list[tuple[str, list[tuple[int, str]]]]] = {}
    for old_rel in allows_baseline:
        if old_rel not in seen_files and old_rel.endswith(".rs") and not old_rel.endswith("/mod.rs"):
            split_parent_allows[old_rel[:-3] + "/"] = []

    for rel, full_sanitized, prod_code, prod_lines in parsed_files:
        # 2. Bevy 0.20 API
        violations.extend(check_bevy_020_api(rel, prod_code))

        # 3. Production panics (ratchet-aware)
        panic_hits = find_prod_panics(prod_code)
        panic_count = len(panic_hits)
        if panic_count > 0:
            live_panics_counts[rel] = panic_count
        panic_limit = panics_baseline.get(rel, 0)
        if panic_count > panic_limit:
            for ln, tok in panic_hits:
                violations.append(
                    Violation(
                        rule="NO_PROD_PANICS",
                        file=rel,
                        line=ln,
                        what=f"production panic/unwrap `{tok}` is prohibited (count {panic_count} > baseline {panic_limit})",
                        fix="handle None/Err via `let ... else`, `if let`, `.unwrap_or*`, or return `Result`/`Option`",
                        anchor="recipe-1",
                    )
                )
        elif rel in panics_baseline and panic_count < panic_limit:
            hints.append(
                Hint(
                    "NO_PROD_PANICS",
                    f"{rel} dropped from {panic_limit} to {panic_count}; tighten `no_prod_panics` in scripts/guardrail_baselines.json",
                )
            )

        # 4. No new #[allow(...)] suppressions
        forbidden_allows, ratchetable_allows = find_flagged_allows(prod_code)
        for ln, lint in forbidden_allows:
            violations.append(
                Violation(
                    rule="NO_NEW_ALLOWS",
                    file=rel,
                    line=ln,
                    what=f"forbidden suppression `#[allow({lint})]` in production code",
                    fix="fix the underlying warning or remove unused code instead of silencing it",
                    anchor="recipe-1",
                )
            )
        allow_count = len(ratchetable_allows)
        if allow_count > 0:
            live_allows_counts[rel] = allow_count

        matched_split_prefix = next(
            (
                prefix
                for prefix in split_parent_allows
                if rel not in allows_baseline and rel.startswith(prefix)
            ),
            None,
        )
        if matched_split_prefix is not None:
            if ratchetable_allows:
                split_parent_allows[matched_split_prefix].append((rel, ratchetable_allows))
        else:
            allow_limit = allows_baseline.get(rel, 0)
            if allow_count > allow_limit:
                allow_locs = ", ".join(f"L{ln}({lint})" for ln, lint in ratchetable_allows)
                violations.append(
                    Violation(
                        rule="NO_NEW_ALLOWS",
                        file=rel,
                        line=ratchetable_allows[0][0],
                        what=f"`#[allow(clippy::...)]` count {allow_count} exceeds baseline {allow_limit} (found at {allow_locs})",
                        fix="group system arguments with `#[derive(SystemParam)]` or alias complex queries with `type`",
                        anchor="recipe-1",
                    )
                )
            elif rel in allows_baseline and allow_count < allow_limit:
                hints.append(
                    Hint(
                        "NO_NEW_ALLOWS",
                        f"{rel} dropped from {allow_limit} to {allow_count} allows; tighten `no_new_allows` in scripts/guardrail_baselines.json",
                    )
                )

        # 5. File-size budget (production lines excluding #[cfg(test)])
        if prod_lines > size_cap:
            live_size_oversized[rel] = prod_lines
        size_limit = size_baseline.get(rel, size_cap)
        if prod_lines > size_limit:
            if rel in size_baseline:
                what = f"baselined monolith grew ({prod_lines} > pinned {size_limit} prod lines; cap {size_cap})"
            else:
                what = f"file exceeds {size_cap}-line production budget ({prod_lines} prod lines)"
            violations.append(
                Violation(
                    rule="FILE_SIZE_BUDGET",
                    file=rel,
                    line=1,
                    what=what,
                    fix="split this module into `<module>/mod.rs` + submodules (`<= 700` prod lines each) and update `scripts/guardrail_baselines.json` — do NOT cram lines (`cargo fmt` will re-expand)",
                    anchor="recipe-7",
                )
            )
        elif rel in size_baseline and prod_lines < size_limit:
            action = (
                "remove from" if prod_lines <= size_cap else f"lower to {prod_lines} in"
            )
            hints.append(
                Hint(
                    "FILE_SIZE_BUDGET",
                    f"{rel} shrank from {size_limit} to {prod_lines} prod lines; {action} `file_size_budget` in scripts/guardrail_baselines.json",
                )
            )

        # 6. No runtime GPU allocations outside Startup asset initializers
        violations.extend(check_runtime_gpu_alloc(rel, prod_code, startup_only_fns))

        # 7. Audio full drain
        violations.extend(check_audio_full_drain(rel, prod_code))

        # 8. No legacy save migrations
        violations.extend(check_no_legacy_save_migrations(rel, full_sanitized, prod_code))

        # 9. UiButton child Text nodes must carry Pickable::IGNORE
        violations.extend(check_ui_button_pickable_ignore(rel, prod_code))

    # Validate any split monoliths' aggregate `no_new_allows` against their former `<module>.rs` baseline
    handled_deleted_allows: set[str] = set()
    for prefix, child_entries in sorted(split_parent_allows.items()):
        if not child_entries:
            continue
        old_rel = prefix[:-1] + ".rs"
        handled_deleted_allows.add(old_rel)
        old_limit = allows_baseline[old_rel]
        total_split_allows = sum(len(hits) for _, hits in child_entries)
        if total_split_allows > old_limit:
            first_rel, first_hits = child_entries[0]
            violations.append(
                Violation(
                    rule="NO_NEW_ALLOWS",
                    file=first_rel,
                    line=first_hits[0][0],
                    what=f"split submodules under `{prefix}` total {total_split_allows} `#[allow]` items, exceeding former `{old_rel}` baseline {old_limit}",
                    fix="group system arguments with `#[derive(SystemParam)]` or alias complex queries with `type` so total allows do not increase",
                    anchor="recipe-1",
                )
            )
        else:
            breakdown = ", ".join(f'"{r}": {len(h)}' for r, h in child_entries)
            hints.append(
                Hint(
                    "NO_NEW_ALLOWS",
                    f"`{old_rel}` was split into `{prefix}*` ({total_split_allows} <= {old_limit} allows); replace `{old_rel}` in scripts/guardrail_baselines.json with {{{breakdown}}}",
                )
            )

    # Emit shrink hints for baselined files that were deleted or refactored away
    for rule_name, base_map in (
        ("FILE_SIZE_BUDGET", size_baseline),
        ("NO_NEW_ALLOWS", allows_baseline),
        ("NO_PROD_PANICS", panics_baseline),
    ):
        for rel in sorted(base_map):
            if rel not in seen_files and not (
                rule_name == "NO_NEW_ALLOWS" and rel in handled_deleted_allows
            ):
                hints.append(
                    Hint(
                        rule_name,
                        f"baselined file `{rel}` no longer exists; remove stale entry from scripts/guardrail_baselines.json",
                    )
                )

    observed = {
        "file_size_budget": dict(sorted(live_size_oversized.items())),
        "no_new_allows": dict(sorted(live_allows_counts.items())),
        "no_prod_panics": dict(sorted(live_panics_counts.items())),
    }
    return violations, hints, observed


def run_self_tests() -> int:
    """In-memory verification that every guardrail catches real violations and avoids false positives."""
    passed = 0

    def run_case(name: str, fn: Callable[[], None]) -> None:
        nonlocal passed
        fn()
        passed += 1
        print(f"  [PASS] {name}")

    def test_sanitizer_and_cfg_test() -> None:
        sample = r'''
// .unwrap() SpriteBundle materials.add()
/* outer /* nested panic!() */ still comment */
pub fn ok<'a>(s: &'a str) -> char {
    let a = "EventReader<Foo> .unwrap() }";
    let b = r#"todo!() }"#;
    let c = '}';
    let d = '\'';
    let _ = (s, a, b, c, d);
    return'"';
}

#[test]
fn bare_top_level_unit_test() {
    assert_eq!(Some(42).unwrap(), 42);
}

#[cfg(test)]
mod tests {
    #[allow(dead_code)]
    fn helper() -> [u32; 2] {
        let brace = "}";
        let _ = Some(1).unwrap();
        let _ = Some(2).expect("ok in test");
        assert_eq!(brace, "}");
        [1, 2]
    }
}
'''
        san = sanitize_rust(sample)
        prod, prod_lines = strip_cfg_test(san)
        assert find_prod_panics(prod) == [], f"false panic hit: {find_prod_panics(prod)}"
        assert check_bevy_020_api("crates/sim/src/x.rs", prod) == []
        forb, ratch = find_flagged_allows(prod)
        assert forb == [] and ratch == []
        assert prod_lines == 13, f"expected 13 prod lines, got {prod_lines}"

        # Ensure #[cfg(all(unix, not(test)))] is still treated as production code
        not_test_code = "#[cfg(all(unix, not(test)))]\nfn prod_fn() { let _ = Some(1).unwrap(); }\n"
        prod_nt, _ = strip_cfg_test(sanitize_rust(not_test_code))
        assert len(find_prod_panics(prod_nt)) == 1

    def test_crate_boundary() -> None:
        good_domain = '[package]\nname="domain"\n[dependencies]\nserde = "1"\n'
        good_sim = (
            '[package]\nname="sim"\n[dependencies]\n'
            'bevy = { version = "0.20.1", default-features = false, features = ["std"] }\n'
        )
        assert check_crate_boundaries(good_domain, good_sim) == []

        bad_domain = '[dependencies]\nbevy_ecs = "0.20"\n'
        v_dom = check_crate_boundaries(bad_domain, good_sim)
        assert len(v_dom) == 1 and v_dom[0].rule == "CRATE_BOUNDARY"

        bad_sim_crate = good_sim + 'rodio = "0.19"\n'
        v_sim1 = check_crate_boundaries(good_domain, bad_sim_crate)
        assert any(v.rule == "CRATE_BOUNDARY" for v in v_sim1)

        bad_sim_feat = (
            '[dependencies]\n'
            'bevy = { version = "0.20.1", default-features = false, features = ["bevy_render"] }\n'
        )
        v_sim2 = check_crate_boundaries(good_domain, bad_sim_feat)
        assert any("bevy_render" in v.what for v in v_sim2)

        bad_sim_default = '[dependencies]\nbevy = "0.20.1"\n'
        v_sim3 = check_crate_boundaries(good_domain, bad_sim_default)
        assert any("default-features" in v.what for v in v_sim3)

    def test_bevy_020_api() -> None:
        bad = """
#[derive(Event)]
struct OldMsg;
fn bad(mut r: EventReader<OldMsg>, mut w: EventWriter<OldMsg>, mut app: App, mut cmd: Commands, q: Query<&Transform>) {
    app.add_event::<OldMsg>();
    let _ = SpriteBundle::default();
    let _ = MaterialMesh2dBundle::default();
    let _ = NodeBundle::default();
    let _ = TextBundle::default();
    let _ = ButtonBundle::default();
    let _ = q.get_single();
    cmd.entity(Entity::PLACEHOLDER).despawn_recursive();
}
fn ui_helper(_p: &mut ChildBuilder) {}
"""
        prod, _ = strip_cfg_test(sanitize_rust(bad))
        v = check_bevy_020_api("crates/sim/src/messages.rs", prod)
        assert len(v) == 12, f"expected 12 BEVY_020_API violations, got {len(v)}: {v}"
        ui_anchors = {x.anchor for x in v if "NodeBundle" in x.what or "ChildBuilder" in x.what}
        assert ui_anchors == {"recipe-5"}, f"expected UI violations to route to recipe-5, got {ui_anchors}"

        good = """
// SpriteBundle EventReader<T> .add_event() #[derive(Event)]
#[derive(Message)]
struct GoodMsg;
#[derive(EntityEvent)]
struct ClickTrigger;
fn ok(mut r: MessageReader<GoodMsg>, mut w: MessageWriter<GoodMsg>, _on: On<PointerClick>) {
    let _ = "MaterialMesh2dBundle";
}
"""
        prod_ok, _ = strip_cfg_test(sanitize_rust(good))
        assert check_bevy_020_api("crates/app/src/ui/mod.rs", prod_ok) == []

    def test_no_prod_panics() -> None:
        bad = """
fn f(x: Option<i32>) {
    let _ = x.unwrap();
    let _ = x.expect("nope");
    if x.is_none() { panic!("bad"); }
    todo!();
    unimplemented!();
}
"""
        prod, _ = strip_cfg_test(sanitize_rust(bad))
        hits = find_prod_panics(prod)
        assert len(hits) == 5, f"expected 5 panic hits, got {hits}"

        good = """
fn f(x: Option<i32>) -> i32 {
    let a = x.unwrap_or(0);
    let b = x.unwrap_or_else(|| 1);
    let c = x.unwrap_or_default();
    // x.unwrap() panic!("comment")
    let _s = "x.expect(1)";
    a + b + c
}
#[cfg(test)]
mod tests {
    #[test]
    fn t() { assert_eq!(Some(1).unwrap(), 1); }
}
"""
        prod_ok, _ = strip_cfg_test(sanitize_rust(good))
        assert find_prod_panics(prod_ok) == []

    def test_no_new_allows() -> None:
        code = """
#[allow(dead_code)]
fn a() {}
#[allow(unused_variables)]
fn b() {}
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn c() {}
#[allow(clippy::unwrap_used)]
fn d() {}
#[cfg(test)]
mod tests {
    #[allow(dead_code)]
    fn t() {}
}
"""
        prod, _ = strip_cfg_test(sanitize_rust(code))
        forb, ratch = find_flagged_allows(prod)
        assert [l for _, l in forb] == ["dead_code", "unused_variables", "clippy::unwrap_used"]
        assert [l for _, l in ratch] == ["clippy::too_many_arguments", "clippy::type_complexity"]

    def test_file_size_prod_lines() -> None:
        prod_part = "\n".join(f"fn f{i}() {{}}" for i in range(650))
        test_part = "\n#[cfg(test)]\nmod tests {\n" + "\n".join(f"    fn t{i}() {{}}" for i in range(300)) + "\n}\n"
        _, prod_lines = strip_cfg_test(sanitize_rust(prod_part + test_part))
        assert prod_lines == 650, f"expected 650 prod lines, got {prod_lines}"

    def test_no_runtime_gpu_alloc() -> None:
        bad_other = """
fn update_sys(mut materials: ResMut<Assets<ColorMaterial>>, mut meshes: ResMut<Assets<Mesh>>) {
    let _ = materials.add(ColorMaterial::default());
    let _ = meshes.add(Circle::new(5.0));
}
"""
        v1 = check_runtime_gpu_alloc("crates/app/src/ui/hud/bars.rs", sanitize_rust(bad_other))
        assert len(v1) == 2

        bad_custom_name = """
fn update_sys(mut custom_mats: ResMut<Assets<ColorMaterial>>) {
    let _ = custom_mats.add(ColorMaterial::default());
}
"""
        v2 = check_runtime_gpu_alloc("crates/app/src/visuals/animate.rs", sanitize_rust(bad_custom_name))
        assert len(v2) == 1

        bad_custom_material2d = """
fn update_sys(mut shield_mats: ResMut<Assets<HexShieldMaterial>>) {
    let _ = shield_mats.add(HexShieldMaterial::default());
}
"""
        v_mat2d = check_runtime_gpu_alloc(
            "crates/app/src/shaders/hex_shield.rs", sanitize_rust(bad_custom_material2d)
        )
        assert len(v_mat2d) == 1

        bad_mixed_update = """
fn init_vfx_assets(mut meshes: ResMut<Assets<Mesh>>) {
    let _ = meshes.add(Circle::new(1.0));
}
fn spawn_combat_vfx_from_messages(mut materials: ResMut<Assets<ColorMaterial>>) {
    let _ = materials.add(ColorMaterial::default());
}
"""
        v3 = check_runtime_gpu_alloc("crates/app/src/vfx/mod.rs", sanitize_rust(bad_mixed_update))
        assert len(v3) == 1 and v3[0].line == 6

        good_animate = """
fn animate(mut materials: ResMut<Assets<ColorMaterial>>) {
    // materials.add(ColorMaterial::default())
    let _ = materials.get_mut(&Handle::default());
}
"""
        assert check_runtime_gpu_alloc("crates/app/src/visuals/animate.rs", sanitize_rust(good_animate)) == []
        assert check_runtime_gpu_alloc("crates/app/src/visuals/assets.rs", sanitize_rust(bad_other)) == []

        # Dynamic Startup registration allows new *_visuals.rs Startup initializers (even returning [Handle<Mesh>; 2])
        # while still rejecting functions also registered in Update or SystemParam-'w lifetime Update allocs.
        main_rs = sanitize_rust("""
fn build(app: &mut App) {
    app.add_systems(Startup, (carrier_visuals::init_carrier_assets, sneaky_both).after(other_sys))
       .add_systems(Update, (carrier_visuals::attach_carrier_visuals, sneaky_both));
}
""")
        carrier_rs = sanitize_rust("""
fn init_carrier_assets(mut meshes: ResMut<Assets<Mesh>>) -> [Handle<Mesh>; 2] {
    [meshes.add(Circle::new(4.0)), meshes.add(Circle::new(8.0))]
}
fn sneaky_both(mut meshes: ResMut<Assets<Mesh>>) {
    let _ = meshes.add(Circle::new(2.0));
}
struct Param<'w> { mats: ResMut<'w, Assets<ColorMaterial>> }
fn attach_carrier_visuals(mut p: Param) {
    let _ = p.mats.add(ColorMaterial::default());
}
""")
        startup_only = discover_startup_only_system_fns(
            {"crates/app/src/main.rs": main_rs, "crates/app/src/carrier_visuals.rs": carrier_rs}
        )
        assert startup_only == {"init_carrier_assets"}, f"unexpected startup_only: {startup_only}"
        v4 = check_runtime_gpu_alloc("crates/app/src/carrier_visuals.rs", carrier_rs, startup_only)
        assert [x.line for x in v4] == [6, 10], f"expected lines [6, 10], got {v4}"

    def test_audio_full_drain() -> None:
        bad = """
fn play(mut msgs: MessageReader<Foo>) {
    if msgs.read().next().is_some() {}
    if msgs
        .read()
        .next()
        .is_some() {}
}
"""
        v = check_audio_full_drain("crates/app/src/audio/systems.rs", sanitize_rust(bad))
        assert len(v) == 2
        v_ui = check_audio_full_drain("crates/app/src/ui/mod.rs", sanitize_rust(bad))
        assert len(v_ui) == 2

        good = """
/// Prevents `.read().next().is_some()` leaks.
fn play(mut msgs: MessageReader<Foo>) {
    if drain_any(&mut msgs) {}
    for _ in msgs.read() {}
}
#[cfg(test)]
mod tests {
    fn t(mut msgs: MessageReader<Foo>) { let _ = msgs.read().next().is_some(); }
}
"""
        prod_ok, _ = strip_cfg_test(sanitize_rust(good))
        assert check_audio_full_drain("crates/app/src/audio/mod.rs", prod_ok) == []

    def test_no_legacy_save_migrations() -> None:
        good = """
const FNV1A_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
pub fn fnv1a_64(bytes: &[u8]) -> u64 { FNV1A_OFFSET_BASIS ^ bytes.len() as u64 }
pub fn decode_and_validate_save(raw: &str) {
    if envelope.version != SAVE_FORMAT_VERSION { return; }
}
#[cfg(test)]
mod tests {
    fn rejects_old_v4_save_version_cleanly() {}
}
"""
        san_ok = sanitize_rust(good)
        prod_ok, _ = strip_cfg_test(san_ok)
        assert check_no_legacy_save_migrations("crates/domain/src/save.rs", san_ok, prod_ok) == []
        # Split save/validate.rs without decode_and_validate_save must not false-positive
        val_only = "pub fn validate_and_normalize_save_data() {}\n"
        assert (
            check_no_legacy_save_migrations(
                "crates/domain/src/save/validate.rs", val_only, val_only
            )
            == []
        )

        bad = """
struct LegacySaveData;
fn migrate_v1_save() {}
pub fn decode_and_validate_save(raw: &str) {
    match envelope.version {
        1 => {}
        _ => {}
    }
}
#[cfg(test)]
mod tests {
    const GOLDEN_SAVE_V1: &str = "{}";
}
"""
        san_bad = sanitize_rust(bad)
        prod_bad, _ = strip_cfg_test(san_bad)
        v = check_no_legacy_save_migrations("crates/domain/src/save.rs", san_bad, prod_bad)
        assert len(v) == 5, f"expected 5 legacy save violations, got {len(v)}: {v}"

    def test_ratchet_behavior() -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "crates/domain/src").mkdir(parents=True)
            (root / "crates/sim/src").mkdir(parents=True)
            (root / "crates/domain/Cargo.toml").write_text(
                '[package]\nname="domain"\n[dependencies]\nserde="1"\n', encoding="utf-8"
            )
            (root / "crates/sim/Cargo.toml").write_text(
                '[package]\nname="sim"\n[dependencies]\nbevy={version="0.20.1",default-features=false,features=["std"]}\n',
                encoding="utf-8",
            )
            # File pinned at 720 lines, currently 710 lines -> PASS with shrink hint
            (root / "crates/sim/src/shrunk.rs").write_text(
                "\n".join(f"fn a{i}() {{}}" for i in range(710)) + "\n", encoding="utf-8"
            )
            # File pinned at 720 lines, grew to 721 -> FAIL
            (root / "crates/sim/src/grew.rs").write_text(
                "\n".join(f"fn b{i}() {{}}" for i in range(721)) + "\n", encoding="utf-8"
            )
            # Unbaselined file at 701 -> FAIL
            (root / "crates/sim/src/new_big.rs").write_text(
                "\n".join(f"fn c{i}() {{}}" for i in range(701)) + "\n", encoding="utf-8"
            )
            # Split monolith `crates/sim/src/combat.rs` (had 3 allows) into `combat/mod.rs` (2) + `combat/hit.rs` (1) -> PASS with hint
            (root / "crates/sim/src/combat").mkdir(parents=True)
            (root / "crates/sim/src/combat/mod.rs").write_text(
                "#[allow(clippy::too_many_arguments)]\nfn s1() {}\n#[allow(clippy::type_complexity)]\nfn s2() {}\n",
                encoding="utf-8",
            )
            (root / "crates/sim/src/combat/hit.rs").write_text(
                "#[allow(clippy::too_many_arguments)]\nfn s3() {}\n",
                encoding="utf-8",
            )
            baselines = {
                "file_size_cap_prod_lines": 700,
                "file_size_budget": {
                    "crates/sim/src/shrunk.rs": 720,
                    "crates/sim/src/grew.rs": 720,
                    "crates/sim/src/deleted.rs": 750,
                },
                "no_new_allows": {
                    "crates/sim/src/combat.rs": 3,
                },
                "no_prod_panics": {},
            }
            violations, hints, _ = run_repo_checks(root, baselines)
            v_files = sorted(v.file for v in violations)
            assert v_files == [
                "crates/sim/src/grew.rs",
                "crates/sim/src/new_big.rs",
            ], f"unexpected ratchet violations: {violations}"
            assert any("shrunk.rs" in h.message for h in hints), f"missing shrink hint: {hints}"
            assert any("deleted.rs" in h.message for h in hints), f"missing deleted hint: {hints}"
            assert any("combat.rs" in h.message and "was split" in h.message for h in hints), (
                f"missing split allow hint: {hints}"
            )

    def test_ui_button_pickable_ignore() -> None:
        good = """
fn spawn_good(parent: &mut ChildSpawnerCommands) {
    // Non-button panel spawning Text::new without Pickable::IGNORE must NOT trigger.
    parent.spawn((Node::default(),)).with_children(|panel| {
        panel.spawn((Text::new("HEADER"), TextFont::default()));
    });

    // Direct chained UiButton with Pickable::IGNORE on child Text passes cleanly.
    parent.spawn((UiButton, Hovered::default())).with_children(|btn| {
        btn.spawn((Text::new("BUY"), Pickable::IGNORE));
    });

    // Variable-bound EntityCommands UiButton with Pickable::IGNORE passes cleanly.
    let mut cmd = parent.spawn((UiButton, Hovered::default()));
    cmd.insert(Node::default());
    cmd.with_children(|btn| {
        btn.spawn((Pickable::IGNORE, Text::new("EQUIP"), TextFont::default()));
    });

    // Inline children![...] macro with Pickable::IGNORE passes cleanly.
    parent.spawn((
        UiButton,
        children![(Pickable::IGNORE, Text::new("OK"))],
    ));
}
"""
        prod_good, _ = strip_cfg_test(sanitize_rust(good))
        assert check_ui_button_pickable_ignore("crates/app/src/ui/shop/mod.rs", prod_good) == []

        bad = """
fn spawn_bad(parent: &mut ChildSpawnerCommands) {
    parent.spawn((UiButton, Hovered::default())).with_children(|btn| {
        btn.spawn((Text::new("BUY"), TextFont::default()));
    });

    let mut cmd = parent.spawn((UiButton, Hovered::default()));
    cmd.with_children(|btn| {
        btn.spawn((Text::new("SELL"), TextColor(Color::WHITE)));
    });

    parent.spawn((
        UiButton,
        children![(Text::new("MACRO_BTN"), TextFont::default())],
    ));
}
"""
        prod_bad, _ = strip_cfg_test(sanitize_rust(bad))
        v = check_ui_button_pickable_ignore("crates/app/src/ui/shop/mod.rs", prod_bad)
        assert len(v) == 3, f"expected 3 UI_BUTTON_PICKABLE_IGNORE violations, got {len(v)}: {v}"
        assert all(x.rule == "UI_BUTTON_PICKABLE_IGNORE" and x.anchor == "recipe-5" for x in v)

        # Outside crates/app/src/ui/, rule does not apply.
        assert check_ui_button_pickable_ignore("crates/app/src/settings.rs", prod_bad) == []

    print("Running guardrail self-tests...")
    run_case("sanitizer_and_cfg_test", test_sanitizer_and_cfg_test)
    run_case("CRATE_BOUNDARY", test_crate_boundary)
    run_case("BEVY_020_API", test_bevy_020_api)
    run_case("NO_PROD_PANICS", test_no_prod_panics)
    run_case("NO_NEW_ALLOWS", test_no_new_allows)
    run_case("FILE_SIZE_BUDGET", test_file_size_prod_lines)
    run_case("NO_RUNTIME_GPU_ALLOC", test_no_runtime_gpu_alloc)
    run_case("AUDIO_FULL_DRAIN", test_audio_full_drain)
    run_case("NO_LEGACY_SAVE_MIGRATIONS", test_no_legacy_save_migrations)
    run_case("UI_BUTTON_PICKABLE_IGNORE", test_ui_button_pickable_ignore)
    run_case("ratchet_behavior", test_ratchet_behavior)
    print(f"All {passed} guardrail self-test suites passed.")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Spacegame mechanical guardrail checker.")
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in in-memory tests proving all rules catch violations with zero false positives.",
    )
    parser.add_argument(
        "--print-observed",
        action="store_true",
        help="Print observed live ratchet counts as JSON (diagnostic only; does not modify files).",
    )
    args = parser.parse_args(argv)

    if args.self_test:
        return run_self_tests()

    if args.print_observed:
        empty_baselines = {
            "file_size_cap_prod_lines": DEFAULT_FILE_SIZE_CAP,
            "file_size_budget": {},
            "no_new_allows": {},
            "no_prod_panics": {},
        }
        _, _, observed = run_repo_checks(REPO_ROOT, empty_baselines)
        print(json.dumps(observed, indent=2, sort_keys=False))
        return 0

    baselines = load_baselines(BASELINES_PATH)
    violations, hints, _ = run_repo_checks(REPO_ROOT, baselines)

    for hint in hints:
        print(hint.format())

    if violations:
        for v in violations:
            print(v.format(), file=sys.stderr)
        print(
            f"\nGuardrail check FAILED with {len(violations)} violation(s).",
            file=sys.stderr,
        )
        return 1

    print("Guardrail checks passed (9 rules, 0 violations).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
