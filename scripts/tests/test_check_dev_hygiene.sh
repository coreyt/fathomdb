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
  local out rc=0
  out="$("$@" 2>&1)" || rc=$?
  if [ "$rc" -eq 0 ]; then
    pass "$label"
  else
    fail "$label (expected exit 0, got rc=$rc): $out"
  fi
}

assert_fail() {
  local label="$1" needle="$2"
  shift 2
  local out rc=0
  out="$("$@" 2>&1)" || rc=$?
  if [ "$rc" -ne 0 ] && grep -Fq "$needle" <<<"$out"; then
    pass "$label"
  else
    fail "$label (expected nonzero with '$needle', got rc=$rc): $out"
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

# Arm 2: Vacuous-pass guard (0 tracked dev/ files) fails.
FIX2="$TMP_ROOT/empty-dev"
mkdir -p "$FIX2"
git -C "$FIX2" init -q
git -C "$FIX2" config user.email "test@example.com"
git -C "$FIX2" config user.name "Test"
printf 'hi\n' >"$FIX2/README.md"
git -C "$FIX2" add -A
git -C "$FIX2" commit -q -m "no dev"
assert_fail "vacuous-pass guard rejects 0 tracked dev/ files" "0 tracked" \
  bash "$CHECKER" --root "$FIX2"

# Arm 3: Tracked dev/ count >= 400 fails.
FIX3="$TMP_ROOT/too-many-files"
make_valid_repo "$FIX3"
python3 - "$FIX3/dev/adr" <<'PY'
from pathlib import Path
import sys
base = Path(sys.argv[1])
for i in range(398):
    (base / f"ADR-{i:04d}.md").write_text("# adr\n", encoding="utf-8")
PY
git -C "$FIX3" add -A
git -C "$FIX3" commit -q -m "push over 400"
assert_fail "tracked dev/ >= 400 files fails" "400" \
  bash "$CHECKER" --root "$FIX3"

# Arm 4: Tracked dev/ byte sum > 10 MiB fails.
FIX4="$TMP_ROOT/too-many-bytes"
make_valid_repo "$FIX4"
truncate -s 10485761 "$FIX4/dev/adr/large.bin"
git -C "$FIX4" add -A
git -C "$FIX4" commit -q -m "push over 10 MiB"
assert_fail "tracked dev/ > 10 MiB fails" "10485760" \
  bash "$CHECKER" --root "$FIX4"

# Arm 5: Banned build directories under dev/ fail (including gitignored target/).
for banned_rel in "dev/tools/module-boundary-gate/target" "dev/target" "dev/tools/sub/target"; do
  FIX5="$TMP_ROOT/banned-$(printf '%s' "$banned_rel" | tr '/' '_')"
  make_valid_repo "$FIX5"
  mkdir -p "$FIX5/$banned_rel"
  printf 'x\n' >"$FIX5/$banned_rel/stamp"
  assert_fail "banned build dir fails: $banned_rel" "$banned_rel" \
    bash "$CHECKER" --root "$FIX5"
done

# Arm 6: --root <dir> --untracked-only dry-run mode checks only banned build dirs.
FIX6="$TMP_ROOT/untracked-only"
mkdir -p "$FIX6/dev/research/eu-0" "$FIX6/dev/notes/production-readiness"
printf 'ok\n' >"$FIX6/dev/research/eu-0/a.json"
printf 'ok\n' >"$FIX6/dev/notes/production-readiness/b.md"
assert_pass "--root --untracked-only passes with preserved research/notes dirs" \
  bash "$CHECKER" --root "$FIX6" --untracked-only
mkdir -p "$FIX6/dev/tools/module-boundary-gate/target"
assert_fail "--root --untracked-only catches dev/tools/module-boundary-gate/target" \
  "dev/tools/module-boundary-gate/target" \
  bash "$CHECKER" --root "$FIX6" --untracked-only

# Arm 7: > 25 maintained design docs in document-lifecycle.json fails.
FIX7="$TMP_ROOT/too-many-maintained"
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
assert_fail "> 25 maintained design docs fails" "maintained" \
  bash "$CHECKER" --root "$FIX7"

# Arm 8: Banned dump extensions under dev/plans/** fail.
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
  assert_fail "banned dev/plans dump fails: $dump_name" "$dump_name" \
    bash "$CHECKER" --root "$FIX8"
done

# Arm 9: Unapproved tracked dev/ root file fails.
FIX9="$TMP_ROOT/unapproved-root"
make_valid_repo "$FIX9"
printf 'stray\n' >"$FIX9/dev/stray-root-file.md"
git -C "$FIX9" add -A
git -C "$FIX9" commit -q -m "add stray dev root file"
assert_fail "unapproved dev/ root file fails" "dev/stray-root-file.md" \
  bash "$CHECKER" --root "$FIX9"

# Arm 10: Missing YAML frontmatter status: on dev/interfaces/**/*.md (top-level & nested) fails.
FIX10="$TMP_ROOT/missing-iface-status"
make_valid_repo "$FIX10"
cat >"$FIX10/dev/interfaces/python.md" <<'EOF'
# Python interface without frontmatter
EOF
git -C "$FIX10" add -A
git -C "$FIX10" commit -q -m "add interface missing status"
assert_fail "dev/interfaces/*.md without status frontmatter fails" "dev/interfaces/python.md" \
  bash "$CHECKER" --root "$FIX10"

FIX10B="$TMP_ROOT/missing-nested-iface-status"
make_valid_repo "$FIX10B"
mkdir -p "$FIX10B/dev/interfaces/contracts"
cat >"$FIX10B/dev/interfaces/contracts/missing-status.md" <<'EOF'
# Nested contract without frontmatter
EOF
git -C "$FIX10B" add -A
git -C "$FIX10B" commit -q -m "add nested interface missing status"
assert_fail "nested dev/interfaces/contracts/*.md without status frontmatter fails" \
  "dev/interfaces/contracts/missing-status.md" \
  bash "$CHECKER" --root "$FIX10B"

# Arm 10c: Any dev/interfaces/**/*.md > 35,840 B (35 KiB) fails (Slice 30).
FIX10C="$TMP_ROOT/oversized-iface"
make_valid_repo "$FIX10C"
mkdir -p "$FIX10C/dev/interfaces/contracts"
python3 - "$FIX10C/dev/interfaces/contracts/oversized.md" <<'PY'
import sys
header = "---\nstatus: locked\n---\n\n# Oversized\n\n"
pad = "a" * (35841 - len(header))
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    fh.write(header + pad)
PY
git -C "$FIX10C" add -A
git -C "$FIX10C" commit -q -m "add 35841 B interface doc"
assert_fail "dev/interfaces/**/*.md > 35840 B fails" "35840" \
  bash "$CHECKER" --root "$FIX10C"

# Arm 10d: Committed symlink under dev/interfaces/ fails closed (prevents size/frontmatter bypass).
FIX10D="$TMP_ROOT/symlink-iface"
make_valid_repo "$FIX10D"
mkdir -p "$FIX10D/dev/interfaces/contracts"
python3 - "$FIX10D/dev/design/large-target.md" <<'PY'
import sys
header = "---\nstatus: ACTIVE\n---\n\n# Large target\n\n"
with open(sys.argv[1], "w", encoding="utf-8") as fh:
    fh.write(header + ("x" * (40000 - len(header))))
PY
ln -s "../../design/large-target.md" "$FIX10D/dev/interfaces/contracts/linked.md"
git -C "$FIX10D" add -A
git -C "$FIX10D" commit -q -m "add symlinked interface doc"
assert_fail "symlink under dev/interfaces/ fails" "symlink" \
  bash "$CHECKER" --root "$FIX10D"

# Arm 11: Real repository passes.
assert_pass "real repository passes scripts/check-dev-hygiene.sh" \
  bash "$CHECKER" --root "$REPO_ROOT"

printf 'check-dev-hygiene tests: %d passed, %d failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
