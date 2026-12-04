#!/usr/bin/env bash
# Verify that agent-test registrations form a total, disjoint fast/heavy set
# and (when a repo root is inspected) reach every tracked scripts/tests/test_* file.
set -euo pipefail

usage() {
  printf 'Usage: check-agent-test-tier-totality.sh [--script PATH] [--repo-root PATH] [--check-heavy-groups]\n' >&2
}

SCRIPT=""
REPO_ROOT=""
EXPLICIT_SCRIPT=0
CHECK_HEAVY_GROUPS=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --script)
      shift
      if [ "$#" -eq 0 ] || [ -z "$1" ]; then
        usage
        exit 2
      fi
      SCRIPT="$1"
      EXPLICIT_SCRIPT=1
      ;;
    --repo-root)
      shift
      if [ "$#" -eq 0 ] || [ -z "$1" ]; then
        usage
        exit 2
      fi
      REPO_ROOT="$1"
      ;;
    --check-heavy-groups)
      CHECK_HEAVY_GROUPS=1
      ;;
    *)
      usage
      exit 2
      ;;
  esac
  shift
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -z "$SCRIPT" ]; then
  if [ -n "$REPO_ROOT" ]; then
    SCRIPT="$REPO_ROOT/scripts/agent-test.sh"
  else
    SCRIPT="$SCRIPT_DIR/agent-test.sh"
    REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
  fi
fi
if [ ! -f "$SCRIPT" ]; then
  printf 'FAIL agent-test tier totality: script not found: %s\n' "$SCRIPT" >&2
  exit 2
fi
if [ "$CHECK_HEAVY_GROUPS" -eq 0 ] && grep -qE '^agent_test_heavy_group=' "$SCRIPT"; then
  CHECK_HEAVY_GROUPS=1
fi

awk -v check_heavy_groups="$CHECK_HEAVY_GROUPS" '
  function fail(message) { print "FAIL agent-test tier totality: " message > "/dev/stderr"; failed = 1 }
  function brace_delta(text, copy) {
    copy = text
    opens = gsub(/\{/, "", copy)
    copy = text
    closes = gsub(/\}/, "", copy)
    return opens - closes
  }
  function canonical_raw_registration(text) {
    if (current_function == "run_tier_suite") {
      return text ~ /^[[:space:]]*run_suite[[:space:]]+"\$label"[[:space:]]+"\$@"[[:space:]]*$/
    }
    if (current_function == "run_tier_maybe_suite") {
      return text ~ /^[[:space:]]*skip_suite[[:space:]]+"\$label"[[:space:]]+"\$skip_reason"[[:space:]]*$/ \
        || text ~ /^[[:space:]]*run_suite[[:space:]]+"\$label"[[:space:]]+"\$@"[[:space:]]*$/
    }
    return 0
  }
  {
    line = $0
    began_function = 0
    if (!in_function && $1 ~ /\(\)$/ && $2 == "{") {
      current_function = $1
      sub(/\(\)$/, "", current_function)
      function_depth = brace_delta(line)
      in_function = 1
      began_function = 1
    }

    if (check_heavy_groups && line ~ /^[[:space:]]*_AGENT_NEXT_SUITE_GROUP=/) {
      group_val = line
      sub(/^[[:space:]]*_AGENT_NEXT_SUITE_GROUP=/, "", group_val)
      gsub(/["[:space:]]/, "", group_val)
      if (group_val != "") {
        if (pending_group != "") {
          fail("overlapping _AGENT_NEXT_SUITE_GROUP assignment at line " NR " (" pending_group " overwritten by " group_val ")")
        }
        pending_group = group_val
      } else if (!in_function) {
        pending_group = ""
      }
    }

    if (line ~ /^[[:space:]]*(run_tier_suite|run_tier_maybe_suite)[[:space:]]+/) {
      tier = $2
      label = $3
      if (tier == "" || label == "") {
        fail("malformed tier registration at line " NR)
      } else if (tier != "fast" && tier != "heavy") {
        fail("unassigned registration " label " at line " NR " has tier " tier)
      } else if (label in assignment) {
        fail("duplicate suite label " label " at line " NR "; first assigned to " assignment[label] ", again assigned to " tier)
      } else {
        assignment[label] = tier
        labels++
        count[tier]++
        if (check_heavy_groups) {
          if (tier == "heavy") {
            if (pending_group != "rust" && pending_group != "python" && pending_group != "ts" && pending_group != "heavy-slices") {
              fail("heavy suite " label " at line " NR " has invalid or missing heavy group [" pending_group "]")
            } else {
              group_count[pending_group]++
            }
          } else if (pending_group != "") {
            fail("fast suite " label " at line " NR " unexpectedly carries heavy group [" pending_group "]")
          }
          pending_group = ""
        }
      }
    }

    if (line !~ /^[[:space:]]*#/ \
      && line ~ /(^|[;[:space:]])(run_suite|skip_suite)[[:space:]]+/ \
      && !canonical_raw_registration(line)) {
      fail("raw run_suite registration at line " NR " bypasses fast/heavy assignment")
    }

    if (in_function) {
      if (!began_function) function_depth += brace_delta(line)
      if (function_depth <= 0) {
        in_function = 0
        current_function = ""
      }
    }
  }
  END {
    if (count["fast"] == 0) fail("fast tier has no registrations")
    if (count["heavy"] == 0) fail("heavy tier has no registrations")
    if (labels == 0) fail("no tiered registrations found")
    if (check_heavy_groups) {
      if (pending_group != "") fail("dangling _AGENT_NEXT_SUITE_GROUP=" pending_group " with no following registration")
      split("rust python ts heavy-slices", required_groups, " ")
      for (idx in required_groups) {
        g = required_groups[idx]
        if (group_count[g] == 0) fail("heavy group " g " has no registrations")
      }
    }
    if (!failed) {
      printf "ok agent-test tier totality: %d labels (fast registrations=%d heavy registrations=%d)\n", labels, count["fast"], count["heavy"]
    }
    exit failed ? 1 : 0
  }
' "$SCRIPT"

# Repo-wide scripts/tests/test_* reachability guard: enabled when --repo-root is
# passed or when checking the default repo scripts/agent-test.sh without --script.
if [ -n "$REPO_ROOT" ] || [ "$EXPLICIT_SCRIPT" -eq 0 ]; then
  python3 - "$REPO_ROOT" "$SCRIPT" <<'PY'
import fnmatch
from pathlib import Path
import re
import subprocess
import sys

repo_root = Path(sys.argv[1]).resolve()
agent_test_path = Path(sys.argv[2]).resolve()

# Sole deliberate LOCAL-ONLY test allowlist (G1-01): test_check_design_refs.sh
# asserts it is absent from scripts/agent-test.sh and .github/**.
LOCAL_ONLY_ALLOWLIST = {
    # G1-01 local-only design-ref verifier (manual/operator use).
    "scripts/tests/test_check_design_refs.sh",
    # Bare-metal perf-host readiness probe (requires >=8 CPUs, `performance`
    # CPU governor, and an idle host with zero concurrent cargo/rustc; cannot
    # pass on 4-vCPU CI runners or inside a parallel test pool).
    "scripts/tests/test_slice80_collector_readiness.sh",
    # Bare-metal AMD k10temp:Tctl perf-host runner contract (invokes
    # run-slice80-ac072-cell.sh, whose snapshot() fails closed without an AMD
    # /sys/class/hwmon/.../Tctl sensor; absent on virtualized CI runners).
    "scripts/tests/test_slice80_ac072_prebuilt_runner.sh",
}

proc = subprocess.run(
    ["git", "-C", str(repo_root), "ls-files", "-z", "--", "scripts/tests/test_*"],
    check=False,
    capture_output=True,
    text=True,
)
if proc.returncode != 0:
    print(
        f"FAIL agent-test tier totality: git ls-files failed (rc={proc.returncode}): {proc.stderr.strip()}",
        file=sys.stderr,
    )
    raise SystemExit(1)

tracked_tests = sorted(p for p in proc.stdout.split("\0") if p)
if not tracked_tests:
    print("FAIL agent-test tier totality: 0 tracked scripts/tests/test_* files found", file=sys.stderr)
    raise SystemExit(1)

# Strip comments and join backslash-continued commands so every registered
# run_tier_suite / run_tier_maybe_suite invocation is inspected as one logical
# command line (preventing cross-directory `-p` glob leakage or comment/string
# spoofing inside child test files).
raw_lines = agent_test_path.read_text(encoding="utf-8", errors="replace").splitlines()
active_lines = [line for line in raw_lines if not line.lstrip().startswith("#")]
joined_text = re.sub(r"\\\n[ \t]*", " ", "\n".join(active_lines))

# Extract only registered suite commands (`run_tier_suite` / `run_tier_maybe_suite`)
# including multi-line bash -c '...' blocks that immediately follow.
registered_blocks: list[str] = []
in_quoted_cmd = False
for line in joined_text.splitlines():
    stripped = line.strip()
    if re.match(r"^run_tier_(?:maybe_)?suite\s+(?:fast|heavy)\s+", stripped):
        registered_blocks.append(line)
        if stripped.endswith("bash -c '"):
            in_quoted_cmd = True
    elif in_quoted_cmd:
        registered_blocks.append(line)
        if stripped == "'":
            in_quoted_cmd = False

registered_text = "\n".join(registered_blocks)

# Direct references to scripts/tests/test_* inside registered suite commands.
direct_refs = set(re.findall(r"(?<![A-Za-z0-9_./-])scripts/tests/(test_[A-Za-z0-9_.-]+)", registered_text))

# `unittest discover` globs scoped STRICTLY to `-s scripts/tests`.
glob_patterns: list[str] = []
for m in re.finditer(
    r"""unittest\s+discover\b[^\n]*?(?:-s\s+["']?scripts/tests["']?\s+-p\s+["']?(test_[^"'\s]+)["']?|-p\s+["']?(test_[^"'\s]+)["']?\s+-s\s+["']?scripts/tests["']?)""",
    registered_text,
):
    pat = m.group(1) or m.group(2)
    if pat:
        glob_patterns.append(pat)

reachable: set[str] = set()
for rel in tracked_tests:
    name = Path(rel).name
    if name in direct_refs or any(fnmatch.fnmatch(name, pat) for pat in glob_patterns):
        reachable.add(rel)

unwired = [
    rel for rel in tracked_tests
    if rel not in reachable and rel not in LOCAL_ONLY_ALLOWLIST
]
if unwired:
    for rel in unwired:
        print(f"FAIL agent-test tier totality: unwired test script {rel}", file=sys.stderr)
    raise SystemExit(1)

print(
    f"ok agent-test test reachability: {len(reachable)}/{len(tracked_tests)} tracked scripts/tests/test_* reachable "
    f"(allowlisted local-only={len(LOCAL_ONLY_ALLOWLIST & set(tracked_tests))})"
)
PY
fi
