#!/usr/bin/env bash
# Fixture-based TDD recurrence guard for scripts/check-dev-hygiene.sh (0.8.33 Slice 20).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
CHECKER="$REPO_ROOT/scripts/check-dev-hygiene.sh"

TMP_ROOT="$(mktemp -d)"
trap 'rm -rf "$TMP_ROOT"' EXIT

PASS=0
FAIL=0

pass() {
  printf 'PASS  %s\n' "$1"
  PASS=$((PASS + 1))
}

fail() {
  printf 'FAIL  %s\n' "$1" >&2
  FAIL=$((FAIL + 1))
}

# Build a minimal valid git fixture repo at $1.
make_valid_repo() {
  local dir="$1"
  mkdir -p "$dir/dev/design" "$dir/dev/interfaces" "$dir/dev/plans" "$dir/dev/adr"
  git -C "$dir" init -q
  git -C "$dir" config user.email "test@example.com"
  git -C "$dir" config user.name "Test"

  cat >"$dir/.gitignore" <<'EOF'
dev/research/eu-0/
dev/notes/production-readiness/
**/target/
EOF

  # Valid subset of the 15-file dev/ root allowlist (deliberately omitting
  # dev/DOC-INDEX.md so Slice 30 retirement remains valid).
  printf '# dev\n' >"$dir/dev/README.md"
  printf '# hygiene\n' >"$dir/dev/hygiene-roadmap.md"

  # Valid dev/interfaces/*.md with YAML frontmatter status:
  cat >"$dir/dev/interfaces/rust.md" <<'EOF'
---
status: locked
---
# Rust interface
EOF

  # Valid dev/design/document-lifecycle.json with exactly 25 maintained docs
  python3 - "$dir/dev/design/document-lifecycle.json" <<'PY'
import json, sys
docs = [
    {
        "path": f"dev/design/doc-{i:02d}.md",
        "class": "maintained",
        "topic": f"topic-{i:02d}",
        "role": "design",
        "owner": f"dev/design/doc-{i:02d}.md",
        "release": "current:0.8.32",
        "successor": None,
    }
    for i in range(25)
]
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    json.dump({"schema_version": 1, "documents": docs}, fh, indent=2)
PY

  printf '# plan\n' >"$dir/dev/plans/README.md"

  git -C "$dir" add -A
  git -C "$dir" commit -q -m "seed valid fixture"

  # Preserved workstation directories (gitignored/untracked) must NEVER trigger a false positive.
  mkdir -p "$dir/dev/research/eu-0" "$dir/dev/notes/production-readiness"
  printf '{"ok": true}\n' >"$dir/dev/research/eu-0/data.json"
  printf '# private\n' >"$dir/dev/notes/production-readiness/report.md"
}

assert_pass() {
  local label="$1"
  shift
  local out err rc=0
  local out_file="$TMP_ROOT/assert_pass.out"
  local err_file="$TMP_ROOT/assert_pass.err"
  "$@" >"$out_file" 2>"$err_file" || rc=$?
  out="$(cat "$out_file")"
  err="$(cat "$err_file")"
  if [ "$rc" -eq 0 ] && [ -z "$err" ] && grep -Fq "ok    dev-hygiene" <<<"$out"; then
    pass "$label"
  else
    fail "$label (expected clean exit 0 with empty stderr and ok line, got rc=$rc, out='$out', err='$err')"
  fi
}

assert_loud_warn() {
  local label="$1" needle="$2"
  shift 2
  local err rc=0
  local out_file="$TMP_ROOT/assert_warn.out"
  local err_file="$TMP_ROOT/assert_warn.err"
  "$@" >"$out_file" 2>"$err_file" || rc=$?
  err="$(cat "$err_file")"
  if [ "$rc" -eq 0 ] \
    && grep -Fq "WARNING: check-dev-hygiene" <<<"$err" \
    && grep -Fq "[WARN " <<<"$err" \
    && grep -Fq "$needle" <<<"$err"; then
    pass "$label"
  else
    fail "$label (expected exit 0 with loud stderr warning containing '$needle', got rc=$rc, err='$err')"
  fi
}

assert_cli_error() {
  local label="$1" needle="$2"
  shift 2
  local out rc=0
  out="$("$@" 2>&1)" || rc=$?
  if [ "$rc" -eq 2 ] && grep -Fq "$needle" <<<"$out"; then
    pass "$label"
  else
    fail "$label (expected exit 2 with '$needle', got rc=$rc): $out"
  fi
}

if [ ! -x "$CHECKER" ]; then
  printf 'FAIL  missing executable checker at %s\n' "$CHECKER" >&2
  exit 1
fi

# Arm 1: Healthy fixture (with preserved ignored/untracked dirs and DOC-INDEX omitted) passes.
FIX1="$TMP_ROOT/valid"
make_valid_repo "$FIX1"
assert_pass "valid fixture with preserved ignored/untracked dirs and subset root" \
  bash "$CHECKER" --root "$FIX1"

# Arm 2: Vacuous-pass guard (0 tracked dev/ files) loud-warns (exit 0).
FIX2="$TMP_ROOT/empty-dev"
mkdir -p "$FIX2"
git -C "$FIX2" init -q
git -C "$FIX2" config user.email "test@example.com"
git -C "$FIX2" config user.name "Test"
printf 'hi\n' >"$FIX2/README.md"
git -C "$FIX2" add -A
git -C "$FIX2" commit -q -m "no dev"
assert_loud_warn "vacuous-pass guard loud-warns on 0 tracked dev/ files" "0 tracked" \
  bash "$CHECKER" --root "$FIX2"

# Arm 3: Tracked dev/ count <= 750 passes cleanly; > 750 loud-warns (exit 0).
FIX3_OK="$TMP_ROOT/files-within-budget"
make_valid_repo "$FIX3_OK"
python3 - "$FIX3_OK/dev/adr" <<'PY'
from pathlib import Path
import sys
base = Path(sys.argv[1])
for i in range(405):
    (base / f"ADR-{i:04d}.md").write_text("# adr\n", encoding="utf-8")
PY
git -C "$FIX3_OK" add -A
git -C "$FIX3_OK" commit -q -m "410 files well within 750 advisory threshold"
assert_pass "tracked dev/ of 410 files passes cleanly under 750 threshold" \
  bash "$CHECKER" --root "$FIX3_OK"

FIX3="$TMP_ROOT/too-many-files"
make_valid_repo "$FIX3"
python3 - "$FIX3/dev/adr" <<'PY'
from pathlib import Path
import sys
base = Path(sys.argv[1])
for i in range(748):
    (base / f"ADR-{i:04d}.md").write_text("# adr\n", encoding="utf-8")
PY
git -C "$FIX3" add -A
git -C "$FIX3" commit -q -m "push over 750"
assert_loud_warn "tracked dev/ > 750 files loud-warns" "750" \
  bash "$CHECKER" --root "$FIX3"

# Arm 4: Tracked dev/ byte sum <= 25 MiB passes cleanly; > 25 MiB loud-warns (exit 0).
FIX4_OK="$TMP_ROOT/bytes-within-budget"
make_valid_repo "$FIX4_OK"
truncate -s 11534336 "$FIX4_OK/dev/adr/ok-11mib.dat"
git -C "$FIX4_OK" add -A
git -C "$FIX4_OK" commit -q -m "11 MiB within 25 MiB threshold"
assert_pass "tracked dev/ of 11 MiB passes cleanly under 25 MiB threshold" \
  bash "$CHECKER" --root "$FIX4_OK"

FIX4="$TMP_ROOT/too-many-bytes"
make_valid_repo "$FIX4"
truncate -s 26214401 "$FIX4/dev/adr/large.bin"
git -C "$FIX4" add -A
git -C "$FIX4" commit -q -m "push over 25 MiB"
assert_loud_warn "tracked dev/ > 25 MiB loud-warns" "26214400" \
  bash "$CHECKER" --root "$FIX4"

# Arm 5: Banned build directories under dev/ loud-warn (including gitignored target/).
for banned_rel in "dev/tools/module-boundary-gate/target" "dev/target" "dev/tools/sub/target"; do
  FIX5="$TMP_ROOT/banned-$(printf '%s' "$banned_rel" | tr '/' '_')"
  make_valid_repo "$FIX5"
  mkdir -p "$FIX5/$banned_rel"
  printf 'x\n' >"$FIX5/$banned_rel/stamp"
  assert_loud_warn "banned build dir loud-warns: $banned_rel" "$banned_rel" \
    bash "$CHECKER" --root "$FIX5"
done

# Arm 6: --root <dir> --untracked-only dry-run mode checks only banned build dirs.
FIX6="$TMP_ROOT/untracked-only"
mkdir -p "$FIX6/dev/research/eu-0" "$FIX6/dev/notes/production-readiness"
printf 'ok\n' >"$FIX6/dev/research/eu-0/a.json"
printf 'ok\n' >"$FIX6/dev/notes/production-readiness/b.md"
assert_pass "--root --untracked-only passes cleanly with preserved research/notes dirs" \
  bash "$CHECKER" --root "$FIX6" --untracked-only
mkdir -p "$FIX6/dev/tools/module-boundary-gate/target"
assert_loud_warn "--root --untracked-only loud-warns on dev/tools/module-boundary-gate/target" \
  "dev/tools/module-boundary-gate/target" \
  bash "$CHECKER" --root "$FIX6" --untracked-only

# Arm 7: Arbitrary > 25 maintained design doc count NO LONGER triggers false warnings.
FIX7="$TMP_ROOT/twenty-six-maintained"
make_valid_repo "$FIX7"
python3 - "$FIX7/dev/design/document-lifecycle.json" <<'PY'
import json, sys
p = sys.argv[1]
data = json.loads(open(p, encoding="utf-8").read())
data["documents"].append({
    "path": "dev/design/doc-25.md",
    "class": "maintained",
    "topic": "topic-25",
    "role": "design",
    "owner": "dev/design/doc-25.md",
    "release": "current:0.8.32",
    "successor": None,
})
with open(p, "w", encoding="utf-8") as fh:
    json.dump(data, fh, indent=2)
PY
git -C "$FIX7" add -A
git -C "$FIX7" commit -q -m "26 maintained docs"
assert_pass "26 maintained design docs passes cleanly (arbitrary 25-doc cap removed)" \
  bash "$CHECKER" --root "$FIX7"

# Arm 8: Banned dump extensions under dev/plans/** loud-warn (exit 0).
for dump_name in \
  "sample.bin" "pkg.whl" "arc.tgz" "arc.tar.gz" "data.gz" \
  "db.sqlite" "db.sqlite3" "db.sqlite-wal" "db.sqlite-shm" \
  "events.jsonl" "cov.profdata" "cov.lcov" "repo.bundle" \
  "trace.mi" "run.log" "table.csv" "report.html" "Cargo.lock"; do
  FIX8="$TMP_ROOT/dump-$(printf '%s' "$dump_name" | tr '.' '_')"
  make_valid_repo "$FIX8"
  mkdir -p "$FIX8/dev/plans/0.8.33/sub"
  printf 'x\n' >"$FIX8/dev/plans/0.8.33/sub/$dump_name"
  git -C "$FIX8" add -A
  git -C "$FIX8" commit -q -m "add banned dump $dump_name"
  assert_loud_warn "banned dev/plans dump loud-warns: $dump_name" "$dump_name" \
    bash "$CHECKER" --root "$FIX8"
done

# Arm 9: Legitimate new tracked dev/ root file passes cleanly (rigid root allowlist removed).
FIX9="$TMP_ROOT/new-root-doc"
make_valid_repo "$FIX9"
printf '# New internal doc\n' >"$FIX9/dev/new-internal-doc.md"
git -C "$FIX9" add -A
git -C "$FIX9" commit -q -m "add legitimate dev root doc"
assert_pass "new tracked dev/ root file passes cleanly (rigid allowlist removed)" \
  bash "$CHECKER" --root "$FIX9"

# Arm 10: Missing YAML frontmatter status: on dev/interfaces/**/*.md (top-level & nested) loud-warns.
FIX10="$TMP_ROOT/missing-iface-status"
make_valid_repo "$FIX10"
cat >"$FIX10/dev/interfaces/python.md" <<'EOF'
# Python interface without frontmatter
EOF
git -C "$FIX10" add -A
git -C "$FIX10" commit -q -m "add interface missing status"
assert_loud_warn "dev/interfaces/*.md without status frontmatter loud-warns" "dev/interfaces/python.md" \
  bash "$CHECKER" --root "$FIX10"

FIX10B="$TMP_ROOT/missing-nested-iface-status"
make_valid_repo "$FIX10B"
mkdir -p "$FIX10B/dev/interfaces/contracts"
cat >"$FIX10B/dev/interfaces/contracts/missing-status.md" <<'EOF'
# Nested contract without frontmatter
EOF
git -C "$FIX10B" add -A
git -C "$FIX10B" commit -q -m "add nested interface missing status"
assert_loud_warn "nested dev/interfaces/contracts/*.md without status frontmatter loud-warns" \
  "dev/interfaces/contracts/missing-status.md" \
  bash "$CHECKER" --root "$FIX10B"

# Arm 10c: dev/interfaces/**/*.md <= 50 KiB passes cleanly; > 51,200 B (50 KiB) loud-warns (exit 0).
FIX10C_OK="$TMP_ROOT/iface-40kib"
make_valid_repo "$FIX10C_OK"
mkdir -p "$FIX10C_OK/dev/interfaces/contracts"
python3 - "$FIX10C_OK/dev/interfaces/contracts/medium.md" <<'PY'
import sys
header = "---\nstatus: locked\n---\n\n# Medium\n\n"
pad = "a" * (40960 - len(header))
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    fh.write(header + pad)
PY
git -C "$FIX10C_OK" add -A
git -C "$FIX10C_OK" commit -q -m "add 40 KiB interface doc"
assert_pass "dev/interfaces/**/*.md of 40 KiB passes cleanly under 50 KiB threshold" \
  bash "$CHECKER" --root "$FIX10C_OK"

FIX10C="$TMP_ROOT/oversized-iface"
make_valid_repo "$FIX10C"
mkdir -p "$FIX10C/dev/interfaces/contracts"
python3 - "$FIX10C/dev/interfaces/contracts/oversized.md" <<'PY'
import sys
header = "---\nstatus: locked\n---\n\n# Oversized\n\n"
pad = "a" * (51201 - len(header))
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    fh.write(header + pad)
PY
git -C "$FIX10C" add -A
git -C "$FIX10C" commit -q -m "add 51201 B interface doc"
assert_loud_warn "dev/interfaces/**/*.md > 51200 B loud-warns" "51200" \
  bash "$CHECKER" --root "$FIX10C"

# Arm 10d: Committed symlink under dev/interfaces/ loud-warns (exit 0).
FIX10D="$TMP_ROOT/symlink-iface"
make_valid_repo "$FIX10D"
mkdir -p "$FIX10D/dev/interfaces/contracts"
python3 - "$FIX10D/dev/design/large-target.md" <<'PY'
import sys
header = "---\nstatus: ACTIVE\n---\n\n# Large target\n\n"
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    fh.write(header + ("x" * (60000 - len(header))))
PY
ln -s "../../design/large-target.md" "$FIX10D/dev/interfaces/contracts/linked.md"
git -C "$FIX10D" add -A
git -C "$FIX10D" commit -q -m "add symlinked interface doc"
assert_loud_warn "symlink under dev/interfaces/ loud-warns" "symlink" \
  bash "$CHECKER" --root "$FIX10D"

# Arm 10e: Under GITHUB_ACTIONS=true, warnings also emit ::warning title=dev-hygiene:: annotations on stdout.
GHA_OUT="$TMP_ROOT/gha.out"
GHA_ERR="$TMP_ROOT/gha.err"
GHA_RC=0
GITHUB_ACTIONS=true bash "$CHECKER" --root "$FIX10" >"$GHA_OUT" 2>"$GHA_ERR" || GHA_RC=$?
GHA_OUT_TEXT="$(cat "$GHA_OUT")"
GHA_ERR_TEXT="$(cat "$GHA_ERR")"
if [ "$GHA_RC" -eq 0 ] \
  && grep -Fq "::warning title=dev-hygiene::" <<<"$GHA_OUT_TEXT" \
  && grep -Fq "dev/interfaces/python.md" <<<"$GHA_OUT_TEXT" \
  && grep -Fq "WARNING: check-dev-hygiene" <<<"$GHA_ERR_TEXT"; then
  pass "GITHUB_ACTIONS=true emits ::warning annotation on stdout plus loud stderr banner"
else
  fail "GITHUB_ACTIONS=true annotation check failed (rc=$GHA_RC, out='$GHA_OUT_TEXT', err='$GHA_ERR_TEXT')"
fi

# Arm 10f: CLI usage errors still exit 2.
assert_cli_error "unknown flag still exits 2" "unknown argument" \
  bash "$CHECKER" --definitely-unknown
assert_cli_error "missing --root value still exits 2" "requires a directory" \
  bash "$CHECKER" --root

# Arm 10g: scripts/agent-lint.sh does NOT wrap check-dev-hygiene.sh in run_capped (which swallows exit-0 stderr).
if grep -Eq 'run_capped[[:space:]]+dev-hygiene' "$REPO_ROOT/scripts/agent-lint.sh"; then
  fail "scripts/agent-lint.sh still wraps check-dev-hygiene.sh in run_capped (would swallow exit-0 warnings)"
elif grep -Fq 'check-dev-hygiene.sh' "$REPO_ROOT/scripts/agent-lint.sh"; then
  pass "scripts/agent-lint.sh invokes check-dev-hygiene.sh directly so loud warnings are not swallowed"
else
  fail "scripts/agent-lint.sh does not invoke check-dev-hygiene.sh"
fi

# Arm 11: Real repository passes cleanly.
assert_pass "real repository passes scripts/check-dev-hygiene.sh cleanly" \
  bash "$CHECKER" --root "$REPO_ROOT"

printf 'check-dev-hygiene tests: %d passed, %d failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
