#!/usr/bin/env bash
# scripts/agent-lint-shell.sh — the enforced shell lint. Invoked by
# scripts/agent-lint.sh as `run_capped lint-shell`; runnable standalone.
#
# 0.8.21 Slice 30 (SHELLCHECK), design of record
# dev/design/ci-verify-robustness-review.md R1.1 / §3.1 / §2.5.
#
# WHY THIS EXISTS. Before this slice shellcheck was invoked NOWHERE: 140 tracked
# shell files, 123 of them under `set -euo pipefail`, zero linting. All 43
# `shellcheck` string hits in the tree were `# shellcheck ...` comment
# directives — the repo already spoke the annotation dialect but never ran the
# tool. Slice 25 was the FOURTH hand-fix of the same `cmd | head` SIGPIPE /
# fail-open class. This is the gate that stops the fifth.
#
# THREE LEGS, all enforced:
#
#   leg 1  shellcheck DEFAULT RULESET, every tracked *.sh, --severity=style.
#          Two info-level checks are deferred and NAMED below, on the command
#          line rather than hidden in .shellcheckrc.
#
#   leg 2  shellcheck SC2312 (check-extra-masked-returns), RATCHETED coverage.
#          SC2312 is optional in shellcheck and off unless requested; it is the
#          check for the masked-return family, so it is never suppressed
#          globally. Files not yet clean are enumerated in
#          scripts/shellcheck-sc2312-ratchet.txt and that list may only shrink.
#
#   leg 3  the EARLY-EXITING-CONSUMER detector (scripts/lib/shell-early-consumer.sh),
#          also ratcheted. ⚠ This leg is not redundant with leg 2: measured on
#          the pinned shellcheck 0.11.0, NO shellcheck check — SC2312 included,
#          and none of the eleven optional ones — flags the verbatim 2026-08-04
#          line or the P0 `if producer | grep -q .` shape. See that library's
#          header for the measurement and for the correction it records to the
#          design doc's line 738. Without leg 3 this slice would ship a gate
#          that does not cover the bug it was commissioned to stop.
#
# Leg 1 passes --exclude=SC2312 because .shellcheckrc enables it repo-wide (so
# editors agree with the gate); SC2312 is NOT skipped, it is adjudicated by
# leg 2 against its ratchet. Excluding it here only prevents double-reporting.
#
# ⛔ NOTHING here may turn a real failure into a pass or a skip. There is no
# "shellcheck not installed -> skip" branch (TC-37: agent-lint-md.sh once exited
# 0 when markdownlint-cli2 was absent and hid a red `main` for three weeks). A
# missing or wrong-version shellcheck is a FAILED lint.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/shellcheck-version.sh
. "$SCRIPT_DIR/lib/shellcheck-version.sh"
# shellcheck source=lib/shell-early-consumer.sh
. "$SCRIPT_DIR/lib/shell-early-consumer.sh"
# `git rev-parse` failing here used to degrade to `cd ""` — a bash no-op that
# leaves the script running in an arbitrary cwd. Bind and check it instead.
_repo_toplevel="$(git rev-parse --show-toplevel)" || exit 1
cd "$_repo_toplevel" || exit 1

SC2312_RATCHET="scripts/shellcheck-sc2312-ratchet.txt"
EARLY_CONSUMER_RATCHET="scripts/shell-early-consumer-ratchet.txt"

# DEFERRED — named here, not disabled in .shellcheckrc, and tracked as follow-up
# FUP-SHELLCHECK-1. Both are info-level style checks with no relationship to the
# masked-return/SIGPIPE class this slice exists to close, and both are dominated
# by deliberate idioms, so clearing them is a large mechanical diff that would
# compete with the real work in the same slice:
#   SC2016  (91 sites) "Expressions don't expand in single quotes" — fired by
#           single-quoted heredocs and awk/jq/python programs written for a
#           DIFFERENT interpreter, where non-expansion is the whole point.
#   SC2015  (40 sites) "A && B || C is not if-then-else" — fired by the test
#           harnesses' `cmd && pass … || fail …` reporting idiom.
# Removing either name from this list is the follow-up's definition of done.
DEFERRED_CHECKS="SC2016,SC2015"

shellcheck_bin="$(require_shellcheck_bin lint-shell)"

# NUL-delimited, via a temp file rather than a process substitution: `git`
# runs as its own command so `set -e` sees its exit status (a failing
# `git ls-files` inside `< <(...)` would read as "no shell files" and pass), and
# a command substitution cannot be used because it strips NUL bytes.
shell_file_list="$(mktemp)"
trap 'rm -f "$shell_file_list"' EXIT
git ls-files -z '*.sh' >"$shell_file_list"
mapfile -t -d '' shell_files <"$shell_file_list"
if [ "${#shell_files[@]}" -eq 0 ]; then
  printf 'FAIL lint-shell: no tracked *.sh files found; refusing to report a vacuous pass.\n' >&2
  exit 1
fi
tracked_index=" ${shell_files[*]} "

rc=0

# ---------------------------------------------------------------------------
# Ratchet plumbing, shared by legs 2 and 3.
#
# The invariant, in one sentence: a ratchet lists files that are NOT YET
# covered, everything else IS covered (so new files are covered by default and
# nothing has to be remembered), and the list may only SHRINK. Becoming clean
# is only half of that invariant: protected CI also compares the current list
# with its trustworthy base revision, so a still-dirty file cannot be added as
# a fresh exemption.
# ---------------------------------------------------------------------------

# read_ratchet <path> -> populates the global array `ratchet`
ratchet=()
read_ratchet() {
  local path="$1" line
  ratchet=()
  if [ ! -f "$path" ]; then
    printf 'FAIL lint-shell: %s is missing; its ratchet cannot be evaluated.\n' "$path" >&2
    return 1
  fi
  while IFS= read -r line; do
    case "$line" in
      '' | '#'*) continue ;;
    esac
    ratchet+=("$line")
  done <"$path"
  return 0
}

# is_exempt <file> — 0 when the file is on the ratchet just read.
is_exempt() {
  local file="$1" entry
  for entry in "${ratchet[@]+"${ratchet[@]}"}"; do
    [ "$file" = "$entry" ] || continue
    return 0
  done
  return 1
}

# ratchet_history_base -> writes the commit that a protected CI run must compare
# against. A PR needs its base ref and main needs its parent; an unavailable
# base is a hard failure, never an opportunity to grow an exemption list. Local
# runs deliberately do not impose this history policy so that developers can
# lint an uncommitted worktree. A one-commit main repository is the explicit
# bootstrap case; its ratchets still pass all non-vacuity and current-finding
# checks below, but there is no predecessor from which an addition could be
# distinguished.
ratchet_history_base() {
  local base_ref parent
  case "${GITHUB_EVENT_NAME:-}/${GITHUB_REF:-}" in
    pull_request/*)
      if [ -z "${GITHUB_BASE_REF:-}" ]; then
        printf 'FAIL lint-shell: pull-request ratchet enforcement needs GITHUB_BASE_REF.\n' >&2
        return 1
      fi
      base_ref="origin/${GITHUB_BASE_REF}"
      if ! git rev-parse --verify --quiet "${base_ref}^{commit}" >/dev/null; then
        printf 'FAIL lint-shell: cannot resolve %s for ratchet enforcement; require a full checkout.\n' "$base_ref" >&2
        return 1
      fi
      if ! git merge-base HEAD "$base_ref"; then
        printf 'FAIL lint-shell: cannot find a merge base with %s for ratchet enforcement.\n' "$base_ref" >&2
        return 1
      fi
      ;;
    */refs/heads/main)
      if parent="$(git rev-parse --verify --quiet HEAD^)"; then
        printf '%s\n' "$parent"
      else
        return 2
      fi
      ;;
    *) return 2 ;;
  esac
}

# reject_ratchet_growth <path> — ratchet additions are forbidden on PR/main.
# A baseline without the file is allowed exactly once for its bootstrap commit;
# the already-enforced covered-file and stale-entry checks make that bootstrap
# non-vacuous. Every later base has the file and every new non-comment entry is
# named as a failure.
reject_ratchet_growth() {
  local path="$1" base base_file entry known added=0 history_rc
  base="$(ratchet_history_base)"
  history_rc=$?
  if [ "$history_rc" -eq 2 ]; then
    if [ "${GITHUB_REF:-}" = 'refs/heads/main' ]; then
      printf 'note lint-shell: %s is in explicit first-commit bootstrap mode; no predecessor exists for shrink-only comparison.\n' "$path" >&2
    fi
    return 0
  fi
  [ "$history_rc" -eq 0 ] || return 1

  if ! git cat-file -e "$base:$path" 2>/dev/null; then
    printf 'note lint-shell: %s has no ratchet baseline at %s; treating this commit as its explicit bootstrap.\n' \
      "$path" "$base" >&2
    return 0
  fi

  base_file="$(mktemp)"
  if ! git show "$base:$path" >"$base_file"; then
    rm -f "$base_file"
    printf 'FAIL lint-shell: could not read %s from ratchet base %s.\n' "$path" "$base" >&2
    return 1
  fi

  for entry in "${ratchet[@]+"${ratchet[@]}"}"; do
    known=0
    while IFS= read -r base_entry; do
      case "$base_entry" in '' | \#*) continue ;; esac
      [ "$entry" = "$base_entry" ] || continue
      known=1
      break
    done <"$base_file"
    [ "$known" -eq 1 ] && continue
    printf 'FAIL lint-shell: %s adds exemption(s) on protected CI: %s. Ratchets may only shrink; fix the finding instead.\n' \
      "$path" "$entry" >&2
    added=1
  done
  rm -f "$base_file"
  [ "$added" -eq 0 ]
}

# ---------------------------------------------------------------------------
# legs 1 & 2 — single-pass parallel shellcheck over all tracked *.sh files.
# Running ONE sharded --format=json1 pass across up to 8 workers checks leg 1
# (default ruleset, --severity=style), leg 2 covered (SC2312 on non-ratchet
# files), and leg 2 ratchet shrinkage simultaneously without parsing every file
# three times single-threaded. Any failing file is re-run through shellcheck's
# default tty/text formatter so diagnostics remain verbatim.
# ---------------------------------------------------------------------------
read_ratchet "$SC2312_RATCHET" || exit 1
sc2312_ratchet=("${ratchet[@]+"${ratchet[@]}"}")
reject_ratchet_growth "$SC2312_RATCHET" || rc=1

covered=()
for file in "${shell_files[@]}"; do
  is_exempt "$file" || covered+=("$file")
done

if [ "${#covered[@]}" -eq 0 ]; then
  printf 'FAIL lint-shell: %s exempts every tracked shell file; that is a vacuous pass.\n' "$SC2312_RATCHET" >&2
  exit 1
fi

valid_sc2312_ratchet=()
for entry in "${sc2312_ratchet[@]+"${sc2312_ratchet[@]}"}"; do
  case "$tracked_index" in
    *" $entry "*) valid_sc2312_ratchet+=("$entry") ;;
    *)
      printf 'FAIL lint-shell: %s lists "%s", which is not a tracked *.sh file. Remove the stale line.\n' \
        "$SC2312_RATCHET" "$entry" >&2
      rc=1
      ;;
  esac
done

set +e
python3 - "$shellcheck_bin" "$DEFERRED_CHECKS" "$SC2312_RATCHET" \
  "${#shell_files[@]}" "${shell_files[@]}" \
  "${#valid_sc2312_ratchet[@]}" "${valid_sc2312_ratchet[@]+"${valid_sc2312_ratchet[@]}"}" <<'PY_SC_ALL'
from concurrent.futures import ThreadPoolExecutor
import json
import os
import subprocess
import sys

shellcheck_bin = sys.argv[1]
deferred_checks = sys.argv[2]
ratchet_path = sys.argv[3]
n_files = int(sys.argv[4])
shell_files = sys.argv[5 : 5 + n_files]
n_ratchet = int(sys.argv[5 + n_files])
valid_ratchet = sys.argv[6 + n_files : 6 + n_files + n_ratchet]
ratchet_set = set(valid_ratchet)

workers = min(max(1, os.cpu_count() or 1), 16, len(shell_files))
# Longest-processing-time-first (size-descending) bin packing balances large
# test scripts across workers so no single shard dominates wall-clock latency.
sized = sorted(shell_files, key=lambda p: os.path.getsize(p) if os.path.isfile(p) else 0, reverse=True)
shards: list[list[str]] = [[] for _ in range(workers)]
shard_loads = [0] * workers
for path in sized:
    lightest = min(range(workers), key=shard_loads.__getitem__)
    shards[lightest].append(path)
    shard_loads[lightest] += os.path.getsize(path) if os.path.isfile(path) else 1


def run_shard(shard: list[str]) -> list[dict]:
    cmd = [
        shellcheck_bin,
        "--severity=style",
        "--enable=check-extra-masked-returns",
        f"--exclude={deferred_checks}",
        "--format=json1",
        "--",
        *shard,
    ]
    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode > 1:
        sys.stderr.write(proc.stderr)
        raise RuntimeError(f"shellcheck failed with exit {proc.returncode}")
    payload = json.loads(proc.stdout)
    return payload.get("comments", [])


comments: list[dict] = []
try:
    with ThreadPoolExecutor(max_workers=workers) as pool:
        for chunk in pool.map(run_shard, shards):
            comments.extend(chunk)
except Exception as exc:
    print(f"FAIL lint-shell: {exc}", file=sys.stderr)
    raise SystemExit(2)

leg1_dirty: set[str] = set()
sc2312_dirty: set[str] = set()
for item in comments:
    if not isinstance(item, dict):
        continue
    file_path = item.get("file")
    code = item.get("code")
    if not isinstance(file_path, str):
        continue
    if code == 2312:
        sc2312_dirty.add(file_path)
    else:
        leg1_dirty.add(file_path)

rc = 0
if leg1_dirty:
    failing = sorted(leg1_dirty)
    subprocess.run(
        [
            shellcheck_bin,
            "--severity=style",
            f"--exclude=SC2312,{deferred_checks}",
            "--",
            *failing,
        ],
        check=False,
    )
    print(
        "FAIL lint-shell: shellcheck reported findings above (default ruleset, --severity=style).",
        file=sys.stderr,
    )
    rc = 1

sc2312_covered_dirty = sorted(f for f in sc2312_dirty if f not in ratchet_set)
if sc2312_covered_dirty:
    subprocess.run(
        [
            shellcheck_bin,
            "--severity=style",
            "--include=SC2312",
            "--",
            *sc2312_covered_dirty,
        ],
        check=False,
    )
    print("FAIL lint-shell: SC2312 (masked-return class) findings above.", file=sys.stderr)
    print(
        f"Fix the site — do NOT add the file to {ratchet_path}. That list only shrinks.",
        file=sys.stderr,
    )
    rc = 1

for entry in valid_ratchet:
    if entry not in sc2312_dirty:
        print(
            f"FAIL lint-shell: {entry} is now SC2312-clean. Delete its line from {ratchet_path} (the ratchet only shrinks).",
            file=sys.stderr,
        )
        rc = 1

raise SystemExit(rc)
PY_SC_ALL
sc_all_rc=$?
set -e
if [ "$sc_all_rc" -ne 0 ]; then
  rc=1
fi

# ---------------------------------------------------------------------------
# leg 3 — early-exiting-consumer detector over its own ratcheted file set.
# ---------------------------------------------------------------------------
read_ratchet "$EARLY_CONSUMER_RATCHET" || exit 1
early_ratchet=("${ratchet[@]+"${ratchet[@]}"}")
reject_ratchet_growth "$EARLY_CONSUMER_RATCHET" || rc=1

early_covered=()
for file in "${shell_files[@]}"; do
  is_exempt "$file" || early_covered+=("$file")
done

if [ "${#early_covered[@]}" -eq 0 ]; then
  printf 'FAIL lint-shell: %s exempts every tracked shell file; that is a vacuous pass.\n' "$EARLY_CONSUMER_RATCHET" >&2
  exit 1
fi

valid_early_ratchet=()
for entry in "${early_ratchet[@]+"${early_ratchet[@]}"}"; do
  case "$tracked_index" in
    *" $entry "*) valid_early_ratchet+=("$entry") ;;
    *)
      printf 'FAIL lint-shell: %s lists "%s", which is not a tracked *.sh file. Remove the stale line.\n' \
        "$EARLY_CONSUMER_RATCHET" "$entry" >&2
      rc=1
      ;;
  esac
done

# Single-process batched equivalent of scripts/lib/shell-early-consumer.sh
# (inline here so isolated temp-repo test fixtures stay self-contained).
set +e
python3 - "$EARLY_CONSUMER_RATCHET" "${#early_covered[@]}" "${early_covered[@]}" "${valid_early_ratchet[@]+"${valid_early_ratchet[@]}"}" <<'PY_EARLY'
import re
import sys

ratchet_path = sys.argv[1]
covered_count = int(sys.argv[2])
covered_files = sys.argv[3 : 3 + covered_count]
ratchet_files = sys.argv[3 + covered_count :]

# Exact regex parity with scripts/lib/shell-early-consumer.sh:detect_early_consumer.
EARLY_RE = re.compile(
    r"(^|[^|])\|&?[ \t]*(head([ \t]|$)|grep([ \t]+[^| \t]+)*[ \t]+(-[A-Za-z0-9]*q[A-Za-z0-9]*|--quiet)([ \t]|$))"
)
COMMENT_RE = re.compile(r"^[ \t]*#")


def scan_file(path: str) -> list[str]:
    hits: list[str] = []
    with open(path, encoding="utf-8", errors="replace") as fh:
        for lineno, raw in enumerate(fh, 1):
            line = raw.rstrip("\r\n")
            if COMMENT_RE.match(line):
                continue
            if EARLY_RE.search(line):
                hits.append(f"{lineno}:{line}")
    return hits


failed = 0
early_hit = False
for path in covered_files:
    hits = scan_file(path)
    if not hits:
        continue
    if not early_hit:
        print(
            "FAIL lint-shell: a producer is piped into an early-exiting consumer under pipefail.\n"
            "The consumer (`head`, `grep -q`) closes the pipe while the producer is still\n"
            "writing; the producer dies of SIGPIPE and pipefail poisons the rc. Inside an\n"
            "`if` condition `set -e` is suspended, so the guard silently fails OPEN.\n"
            "Use `grep -m1` (the producer stops itself), or read the producer to completion\n"
            "into a variable and test the value.",
            file=sys.stderr,
        )
        early_hit = True
    print(f"--- {path}\n" + "\n".join(hits), file=sys.stderr)

if early_hit:
    print(
        f"Fix the site — do NOT add the file to {ratchet_path}. That list only shrinks.",
        file=sys.stderr,
    )
    failed = 1

for entry in ratchet_files:
    if not scan_file(entry):
        print(
            f"FAIL lint-shell: {entry} no longer pipes into an early-exiting consumer. Delete its line from {ratchet_path} (the ratchet only shrinks).",
            file=sys.stderr,
        )
        failed = 1

raise SystemExit(failed)
PY_EARLY
early_batch_rc=$?
set -e
if [ "$early_batch_rc" -ne 0 ]; then
  rc=1
fi

exit "$rc"
