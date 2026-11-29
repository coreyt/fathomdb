#!/usr/bin/env bash
# scripts/check-dev-hygiene.sh — Advisory (loud-warn, non-blocking) dev/ sediment
# & build-artifact monitor (0.8.33 Slice 20; relaxed to loud-warn).
#
# Hygiene findings emit a bordered warning banner on stderr (plus GitHub Actions
# ::warning annotations when GITHUB_ACTIONS=true) and exit 0. Only CLI usage
# errors (exit 2) or git invocation errors (exit 1) return non-zero.
#
# Usage:
#   bash scripts/check-dev-hygiene.sh [--root <dir>] [--untracked-only]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DEFAULT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

ROOT="$DEFAULT_ROOT"
UNTRACKED_ONLY=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --root)
      if [ "$#" -lt 2 ]; then
        printf 'FAIL check-dev-hygiene: --root requires a directory argument\n' >&2
        exit 2
      fi
      ROOT="$2"
      shift 2
      ;;
    --untracked-only)
      UNTRACKED_ONLY=1
      shift
      ;;
    *)
      printf 'FAIL check-dev-hygiene: unknown argument: %s\n' "$1" >&2
      exit 2
      ;;
  esac
done

exec python3 - "$ROOT" "$UNTRACKED_ONLY" <<'PY'
from __future__ import annotations

import os
import re
import subprocess
import sys
from pathlib import Path

root = Path(sys.argv[1]).resolve()
untracked_only = sys.argv[2] == "1"

# ---------------------------------------------------------------------------
# Advisory loud-warn thresholds & rationale
#
# All thresholds below are intentionally calibrated to catch genuine sediment
# spikes (thousands of untracked dumps, multi-megabyte binary commits, or
# bloated 100+ KiB monolithic specs) while leaving generous multi-release
# headroom so normal development never triggers alert fatigue.
#
# Intentionally NOT checked (removed after 0.8.33):
# - Maintained design-doc count cap (was 25): design doc governance already
#   lives in dev/design/document-lifecycle.json + scripts/lint-design-status.sh;
#   an arbitrary numeric cap fired false alarms whenever a real subsystem landed.
# - Top-level dev/ filename allowlist: forced script churn whenever a legitimate
#   internal doc was added at dev/*.md.
# ---------------------------------------------------------------------------

# Baseline after 0.8.33 detox is ~355 tracked files under dev/.
# Setting the advisory ceiling to 750 (~2x baseline) leaves ~395 files of
# headroom across multiple releases while still warning well before dev/
# drifts back toward the pre-0.8.33 11,500+ file sprawl.
MAX_TRACKED_FILES = 750

# Baseline after 0.8.33 detox is ~7.4 MiB tracked under dev/.
# Setting the advisory ceiling to 25 MiB (>3x baseline) accommodates normal
# Markdown/JSON planning and ADR growth while catching accidental binary,
# trace, or dataset commits early.
MAX_TRACKED_BYTES = 25 * 1024 * 1024  # 25 MiB (26,214,400 bytes)

# Baseline after 0.8.33 Option A refactor is 13.8 KiB max per file under
# dev/interfaces/**/*.md. Setting the advisory ceiling to 50 KiB (~3.6x
# baseline) leaves ample room for new capability sections while catching drift
# back toward the pre-0.8.33 150 KiB single-file monoliths that blew agent
# context budgets.
MAX_INTERFACE_FILE_BYTES = 50 * 1024  # 50 KiB (51,200 bytes)

# Raw binaries, archives, SQLite databases, logs, coverage dumps, CSV/HTML
# reports, and scratch Cargo.lock files under dev/plans/** are the #1 source
# of permanent Git object bloat (pre-0.8.33 dev/plans/ reached 363 MiB).
BANNED_PLAN_SUFFIXES = (
    ".bin",
    ".whl",
    ".tgz",
    ".tar.gz",
    ".gz",
    ".sqlite",
    ".sqlite3",
    ".sqlite-wal",
    ".sqlite-shm",
    ".jsonl",
    ".profdata",
    ".lcov",
    ".bundle",
    ".mi",
    ".log",
    ".csv",
    ".html",
)
BANNED_PLAN_EXACT_NAMES = frozenset({"Cargo.lock"})

# Preserved workstation-only untracked/ignored trees under dev/ that must never
# trigger build-dir false positives.
PRESERVED_UNTRACKED_PREFIXES = (
    ("dev", "research", "eu-0"),
    ("dev", "notes", "production-readiness"),
)

# Every tracked dev/interfaces/**/*.md must declare YAML `status:` frontmatter
# so agents and contributors can distinguish active vs. deprecated contracts.
STATUS_KEY_RE = re.compile(r"""^(?:status|"status"|'status')\s*:\s*(\S.*)$""")

warnings: list[str] = []


def emit_loud_warnings(items: list[str], *, scope: str = "") -> None:
    count = len(items)
    scope_suffix = f" ({scope})" if scope else ""
    bar = "=" * 80
    sep = "-" * 80
    lines = [
        bar,
        f"WARNING: check-dev-hygiene{scope_suffix} found {count} advisory violation(s) (non-blocking; exit 0)",
        sep,
    ]
    for idx, msg in enumerate(items, start=1):
        lines.append(f"  [WARN {idx}/{count}] {msg}")
    lines.append(bar)
    print("\n".join(lines), file=sys.stderr)

    if os.environ.get("GITHUB_ACTIONS") == "true":
        for msg in items:
            escaped = msg.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
            print(f"::warning title=dev-hygiene::{escaped}")


def is_preserved_subtree(rel_parts: tuple[str, ...]) -> bool:
    for prefix in PRESERVED_UNTRACKED_PREFIXES:
        if rel_parts[: len(prefix)] == prefix:
            return True
    return False


def check_banned_build_dirs() -> None:
    """Warn on untracked/ignored Cargo `target/` directories under dev/.

    Pre-0.8.33, dev/tools/module-boundary-gate/target accumulated ~230 MiB
    inside dev/. Build outputs belong under the workspace root target/ dir.
    """
    dev_dir = root / "dev"
    if not dev_dir.is_dir():
        return
    for dirpath, dirnames, _filenames in os.walk(dev_dir, followlinks=False):
        rel = Path(dirpath).relative_to(root)
        rel_parts = rel.parts
        if is_preserved_subtree(rel_parts):
            dirnames[:] = []
            continue
        kept_dirs: list[str] = []
        for name in sorted(dirnames):
            child_parts = rel_parts + (name,)
            if is_preserved_subtree(child_parts):
                continue
            if name == "target":
                warnings.append(
                    f"banned build directory present under dev/: {'/'.join(child_parts)}"
                )
                continue
            kept_dirs.append(name)
        dirnames[:] = kept_dirs


def check_interface_frontmatter(rel: str) -> None:
    path = root / rel
    if not path.is_file():
        return
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    if not lines or lines[0].strip() != "---":
        warnings.append(f"{rel}: missing opening YAML frontmatter (status: required)")
        return
    try:
        end = lines.index("---", 1)
    except ValueError:
        warnings.append(f"{rel}: unterminated YAML frontmatter (status: required)")
        return
    if not any(STATUS_KEY_RE.match(line) for line in lines[1:end]):
        warnings.append(f"{rel}: YAML frontmatter missing non-empty status: key")


check_banned_build_dirs()

if untracked_only:
    if warnings:
        emit_loud_warnings(warnings, scope="--untracked-only")
        sys.exit(0)
    print(f"ok    dev-hygiene (--untracked-only): {root}")
    sys.exit(0)

# Enumerate git-tracked files under dev/.
proc = subprocess.run(
    ["git", "-C", str(root), "ls-files", "-z", "--", "dev"],
    check=False,
    capture_output=True,
    text=True,
)
if proc.returncode != 0:
    print(
        f"FAIL check-dev-hygiene: git ls-files failed (rc={proc.returncode}): {proc.stderr.strip()}",
        file=sys.stderr,
    )
    sys.exit(1)

tracked = [p for p in proc.stdout.split("\0") if p]

# 1. Vacuous-pass guard (TC-37): catches mispointed --root or broken git index
#    so a clean exit never masks an empty scan.
if not tracked:
    warnings.append("0 tracked files found under dev/ (vacuous-pass guard)")

# 2. Tracked dev/ file count advisory ceiling (<= 750; ~2x post-0.8.33 baseline).
if len(tracked) > MAX_TRACKED_FILES:
    warnings.append(
        f"tracked dev/ file count is {len(tracked)} (advisory ceiling {MAX_TRACKED_FILES} files)"
    )

# 3. Tracked dev/ total size advisory ceiling (<= 25 MiB; >3x post-0.8.33 baseline).
total_bytes = 0
for rel in tracked:
    p = root / rel
    if p.is_file() and not p.is_symlink():
        total_bytes += p.stat().st_size
if total_bytes > MAX_TRACKED_BYTES:
    warnings.append(
        f"tracked dev/ byte sum is {total_bytes} bytes (advisory ceiling {MAX_TRACKED_BYTES} bytes / 25 MiB)"
    )

# 4. Banned dump extensions under dev/plans/** (prevents permanent Git object
#    bloat from raw logs, SQLite files, wheels, coverage dumps, and CSV/HTML reports).
for rel in tracked:
    if not rel.startswith("dev/plans/"):
        continue
    name = rel.rsplit("/", 1)[-1]
    lower = name.lower()
    if name in BANNED_PLAN_EXACT_NAMES or any(lower.endswith(sfx) for sfx in BANNED_PLAN_SUFFIXES):
        warnings.append(f"banned dump artifact under dev/plans/: {rel}")

# 5. YAML frontmatter status:, no symlinks, and <= 50 KiB per-file advisory ceiling
#    on every tracked dev/interfaces/** (keeps contracts scannable and avoids
#    drifting back to 150 KiB monoliths or symlink-hidden size growth).
for rel in tracked:
    if not rel.startswith("dev/interfaces/"):
        continue
    p = root / rel
    if p.is_symlink():
        warnings.append(f"{rel}: symlinks should not be committed under dev/interfaces/")
        continue
    if rel.lower().endswith(".md"):
        check_interface_frontmatter(rel)
        if p.is_file():
            size = p.stat().st_size
            if size > MAX_INTERFACE_FILE_BYTES:
                warnings.append(
                    f"{rel}: size is {size} bytes (advisory ceiling {MAX_INTERFACE_FILE_BYTES} bytes / 50 KiB)"
                )

if warnings:
    emit_loud_warnings(warnings)
    sys.exit(0)

print(
    f"ok    dev-hygiene: {len(tracked)} tracked dev/ files, {total_bytes} bytes "
    f"({total_bytes / (1024 * 1024):.2f} MiB), 0 banned dirs/dumps"
)
PY
