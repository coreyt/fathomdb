#!/usr/bin/env bash
# Regression coverage for the staged-index and reachable-history Gitleaks
# guards. The only credential-shaped value exists in a temporary repository and
# is constructed from fragments so it cannot become a tracked secret.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
STAGED_GUARD="$REPO_ROOT/scripts/security/gitleaks-staged.sh"
HISTORY_GUARD="$REPO_ROOT/scripts/security/gitleaks-history.sh"
CURRENT_GUARD="$REPO_ROOT/scripts/security/gitleaks-current.sh"
CURRENT_CONFIG="$REPO_ROOT/scripts/security/gitleaks-current.toml"
CURRENT_CONFIG_CHECK="$REPO_ROOT/scripts/security/check-gitleaks-current-config.py"
PERFORMANCE_DIGEST_AUTHORITY="$REPO_ROOT/scripts/security/performance-digest-allowlist.json"
PRE_COMMIT="$REPO_ROOT/scripts/hooks/pre-commit"
CI="$REPO_ROOT/.github/workflows/ci.yml"
INSTALLER="$REPO_ROOT/scripts/install-gitleaks.sh"
BOOTSTRAP="$REPO_ROOT/scripts/bootstrap.sh"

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

expect_nonzero() {
  local rc="$1" description="$2"
  if [ "$rc" -ne 0 ]; then
    pass "$description"
  else
    fail "$description (expected non-zero exit)"
  fi
}

expect_zero() {
  local rc="$1" description="$2"
  if [ "$rc" -eq 0 ]; then
    pass "$description"
  else
    fail "$description (exit $rc)"
  fi
}

[ -x "$STAGED_GUARD" ] || fail "staged Gitleaks guard exists and is executable"
[ -x "$HISTORY_GUARD" ] || fail "history Gitleaks guard exists and is executable"
[ -x "$CURRENT_GUARD" ] || fail "current-tree Gitleaks guard exists and is executable"
[ -x "$INSTALLER" ] || fail "pinned Gitleaks installer exists and is executable"
[ -f "$PERFORMANCE_DIGEST_AUTHORITY" ] || fail "performance digest exception has one data authority"

if ! command -v gitleaks >/dev/null 2>&1; then
  fail "Gitleaks is installed for guard regression coverage"
  printf '%s passed, %s failed\n' "$PASS" "$FAIL"
  exit 1
fi

for marker in \
  'Slice 72 CE tokenizer digest is artifact-integrity metadata' \
  '^tests/fixtures/slice72-ce/ce-profile-manifest\.json$'; do
  if ! grep -Fq "$marker" "$CURRENT_CONFIG"; then
    printf 'FAIL gitleaks current config lost the narrow Slice 72 CE allowlist: %s\n' "$marker" >&2
    exit 1
  fi
done
GITLEAKS_BIN="$(command -v gitleaks)"

if "$CURRENT_CONFIG_CHECK" "$CURRENT_CONFIG" >/dev/null 2>&1; then
  pass "current-tree policy admits only the reviewed exceptions"
else
  fail "current-tree policy admits only the reviewed exceptions"
fi

if "$CURRENT_CONFIG_CHECK" "$CURRENT_CONFIG" "$PERFORMANCE_DIGEST_AUTHORITY" >/dev/null 2>&1; then
  pass "performance digest authority reproduces its exact policy entry"
else
  fail "performance digest authority reproduces its exact policy entry"
fi

if python3 - "$CURRENT_GUARD" <<'PY'
from pathlib import Path
import sys

text = Path(sys.argv[1]).read_text()
required = (
    '--config "$SCRIPT_DIR/gitleaks-current.toml"',
    "--ignore-gitleaks-allow",
    '--report-template "$SCRIPT_DIR/gitleaks-safe-report.tmpl"',
    "git -C \"$repo\" ls-files -z",
)
forbidden = ("--baseline-path", "--gitleaks-ignore-path", "--exit-code 0")
if any(token not in text for token in required) or any(token in text for token in forbidden):
    raise SystemExit(1)
PY
then
  pass "current-tree guard fixes scanner policy and safe output"
else
  fail "current-tree guard fixes scanner policy and safe output"
fi

if grep -Fq -- '--config "$SCRIPT_DIR/gitleaks-current.toml"' "$STAGED_GUARD"; then
  pass "staged guard uses the machine-checked exact exception policy"
else
  fail "staged guard uses the machine-checked exact exception policy"
fi

set +e
current_out="$(GITLEAKS_BIN="$GITLEAKS_BIN" "$CURRENT_GUARD" "$REPO_ROOT" 2>&1)"
current_rc=$?
set -e
expect_zero "$current_rc" "current-tree guard accepts the tracked repository"
if [[ "$current_out" == *"synthetic_"* ]]; then
  fail "current-tree guard emits only its fixed safe report"
else
  pass "current-tree guard emits only its fixed safe report"
fi

TMPROOT="$(mktemp -d)"
trap 'rm -rf "$TMPROOT"' EXIT

for mutation in duplicate-path wrong-key wrong-value arbitrary-path; do
  python3 - "$PERFORMANCE_DIGEST_AUTHORITY" "$TMPROOT/performance-$mutation.json" "$mutation" <<'PY'
import json
from pathlib import Path
import sys

source = Path(sys.argv[1])
target = Path(sys.argv[2])
mutation = sys.argv[3]
value = json.loads(source.read_text())
if mutation == "duplicate-path":
    value["paths"].append(value["paths"][0])
elif mutation == "wrong-key":
    value["key"] = "api_key"
elif mutation == "wrong-value":
    value["sha256"] = "0" * 64
elif mutation == "arbitrary-path":
    value["paths"][0] = "dev/**/*.json"
target.write_text(json.dumps(value, indent=2) + "\n")
PY
  set +e
  "$CURRENT_CONFIG_CHECK" "$CURRENT_CONFIG" "$TMPROOT/performance-$mutation.json" >/dev/null 2>&1
  authority_mutation_rc=$?
  set -e
  expect_nonzero "$authority_mutation_rc" "performance digest authority rejects $mutation mutation"
done

FIXTURE="$TMPROOT/repo"
mkdir -p "$FIXTURE"
git -C "$FIXTURE" init -q
git -C "$FIXTURE" config user.email gitleaks-test@example.invalid
git -C "$FIXTURE" config user.name 'Gitleaks Test'

cp "$CURRENT_CONFIG" "$TMPROOT/current-policy-loose.toml"
sed -i '0,/condition = "AND"/d' "$TMPROOT/current-policy-loose.toml"
set +e
"$CURRENT_CONFIG_CHECK" "$TMPROOT/current-policy-loose.toml" >/dev/null 2>&1
loose_condition_rc=$?
set -e
expect_nonzero "$loose_condition_rc" "current-tree policy rejects a deleted AND condition"

cp "$CURRENT_CONFIG" "$TMPROOT/current-policy-path.toml"
sed -i '0,/scripts\\/check-cuda-release-contract\\.py/s//.*/' "$TMPROOT/current-policy-path.toml"
set +e
"$CURRENT_CONFIG_CHECK" "$TMPROOT/current-policy-path.toml" >/dev/null 2>&1
loose_path_rc=$?
set -e
expect_nonzero "$loose_path_rc" "current-tree policy rejects a broadened path"

cp "$CURRENT_CONFIG" "$TMPROOT/current-policy-regex.toml"
sed -i '0,/CUDA_DEFAULT_EMBEDDER_TOKENIZER_SHA256/s//.*/' "$TMPROOT/current-policy-regex.toml"
set +e
"$CURRENT_CONFIG_CHECK" "$TMPROOT/current-policy-regex.toml" >/dev/null 2>&1
loose_regex_rc=$?
set -e
expect_nonzero "$loose_regex_rc" "current-tree policy rejects a loosened digest condition"

# A temporary local rule makes the fixture deterministic without carrying a
# real credential or depending on a particular upstream default-rule release.
printf '%s\n' \
  'title = "gitleaks guard fixture"' \
  '[[rules]]' \
  'id = "synthetic-secret"' \
  'description = "temporary credential-shaped fixture"' \
  "regex = '''synthetic_[A-Z0-9]{24}'''" >"$FIXTURE/.gitleaks.toml"
printf 'safe=true\n' >"$FIXTURE/safe.txt"
git -C "$FIXTURE" add .gitleaks.toml safe.txt

set +e
GITLEAKS_BIN="$TMPROOT/missing-gitleaks" "$STAGED_GUARD" "$FIXTURE" >"$TMPROOT/missing.out" 2>&1
missing_rc=$?
set -e
expect_nonzero "$missing_rc" "staged guard fails closed when scanner is unavailable"

set +e
GITLEAKS_BIN="$GITLEAKS_BIN" "$STAGED_GUARD" "$FIXTURE" >"$TMPROOT/clean.out" 2>&1
clean_rc=$?
set -e
expect_zero "$clean_rc" "staged guard accepts a clean staged index"

token="$(printf '%s%s%s%s%s%s%s' \
  'synthetic_' 'ABCD' 'EF12' '3456' '7890' 'ABCD' 'EF12')"
printf 'credential=%s\n' "$token" >"$FIXTURE/credential.txt"
git -C "$FIXTURE" add credential.txt

CURRENT_FIXTURE="$TMPROOT/current-fixture"
mkdir -p "$CURRENT_FIXTURE/scripts"
git -C "$CURRENT_FIXTURE" init -q
git -C "$CURRENT_FIXTURE" config user.email gitleaks-current-test@example.invalid
git -C "$CURRENT_FIXTURE" config user.name 'Gitleaks Current Test'
artifact_digest="$(printf '%s%s%s%s' \
  '0123456789abcdef' '0123456789abcdef' '0123456789abcdef' '0123456789abcdef')"
printf '    "tokenizer.json": "%s",\n' "$artifact_digest" >"$CURRENT_FIXTURE/scripts/check-cuda-release-contract.py"
git -C "$CURRENT_FIXTURE" add scripts/check-cuda-release-contract.py

set +e
current_fixture_clean_out="$(GITLEAKS_BIN="$GITLEAKS_BIN" "$CURRENT_GUARD" "$CURRENT_FIXTURE" 2>&1)"
current_fixture_clean_rc=$?
set -e
expect_zero "$current_fixture_clean_rc" "current-tree policy accepts its exact artifact-digest syntax"
if [[ "$current_fixture_clean_out" == *"$artifact_digest"* ]]; then
  fail "current-tree policy does not emit its reviewed artifact digest"
else
  pass "current-tree policy keeps reviewed artifact digest out of output"
fi

printf 'credential=%s\n' "$token" >>"$CURRENT_FIXTURE/scripts/check-cuda-release-contract.py"
git -C "$CURRENT_FIXTURE" add scripts/check-cuda-release-contract.py
set +e
current_fixture_secret_out="$(GITLEAKS_BIN="$GITLEAKS_BIN" "$CURRENT_GUARD" "$CURRENT_FIXTURE" 2>&1)"
current_fixture_secret_rc=$?
set -e
expect_nonzero "$current_fixture_secret_rc" "current-tree policy rejects a synthetic key in an allowed path"
if [[ "$current_fixture_secret_out" == *"$token"* ]]; then
  fail "current-tree policy redacts synthetic key in an allowed path"
else
  pass "current-tree policy redacts synthetic key in an allowed path"
fi

PERFORMANCE_FIXTURE="$TMPROOT/performance-fixture"
performance_path='experiments/configs/graph-retrieval-01/musique-native-expand.v1.json'
mkdir -p "$PERFORMANCE_FIXTURE/$(dirname "$performance_path")"
git -C "$PERFORMANCE_FIXTURE" init -q
git -C "$PERFORMANCE_FIXTURE" config user.email gitleaks-performance-test@example.invalid
git -C "$PERFORMANCE_FIXTURE" config user.name 'Gitleaks Performance Test'
printf '{"tokenizer.json": "%s", "credential": "%s"}\n' \
  'd241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66' \
  "$token" >"$PERFORMANCE_FIXTURE/$performance_path"
git -C "$PERFORMANCE_FIXTURE" add "$performance_path"
set +e
performance_secret_out="$(GITLEAKS_BIN="$GITLEAKS_BIN" "$CURRENT_GUARD" "$PERFORMANCE_FIXTURE" 2>&1)"
performance_secret_rc=$?
set -e
expect_nonzero "$performance_secret_rc" "performance digest exception rejects a synthetic credential in an allowed path"
if [[ "$performance_secret_out" == *"$token"* ]]; then
  fail "performance digest exception redacts a synthetic credential"
else
  pass "performance digest exception redacts a synthetic credential"
fi

ENUM_FIXTURE="$TMPROOT/current-enumeration-fixture"
mkdir -p "$ENUM_FIXTURE"
git -C "$ENUM_FIXTURE" init -q
git -C "$ENUM_FIXTURE" config user.email gitleaks-enumeration-test@example.invalid
git -C "$ENUM_FIXTURE" config user.name 'Gitleaks Enumeration Test'
printf 'clean=true\n' >"$ENUM_FIXTURE/proof.log"
git -C "$ENUM_FIXTURE" add proof.log

mkdir -p "$TMPROOT/fail-git"
printf '%s\n' \
  '#!/usr/bin/env bash' \
  'if [[ " $* " == *" ls-files -z -- *.log "* ]]; then' \
  '  exit 77' \
  'fi' \
  'exec "$REAL_GIT" "$@"' >"$TMPROOT/fail-git/git"
chmod +x "$TMPROOT/fail-git/git"
real_git="$(command -v git)"
set +e
enumeration_failure_out="$(PATH="$TMPROOT/fail-git:$PATH" REAL_GIT="$real_git" GITLEAKS_BIN="$GITLEAKS_BIN" "$CURRENT_GUARD" "$ENUM_FIXTURE" 2>&1)"
enumeration_failure_rc=$?
set -e
expect_nonzero "$enumeration_failure_rc" "current-tree guard fails closed when tracked-log enumeration fails"
if [[ "$enumeration_failure_out" == *"synthetic_"* ]]; then
  fail "tracked-log enumeration failure keeps fixed safe output"
else
  pass "tracked-log enumeration failure keeps fixed safe output"
fi

set +e
staged_out="$(GITLEAKS_BIN="$GITLEAKS_BIN" "$STAGED_GUARD" "$FIXTURE" 2>&1)"
staged_rc=$?
set -e
expect_nonzero "$staged_rc" "staged guard rejects a synthetic staged credential"
if [[ "$staged_out" == *"$token"* ]]; then
  fail "staged guard redacts the synthetic credential from output"
else
  pass "staged guard redacts the synthetic credential from output"
fi

git -C "$FIXTURE" commit -qm 'fixture secret history'
set +e
history_out="$(GITLEAKS_BIN="$GITLEAKS_BIN" "$HISTORY_GUARD" "$FIXTURE" 2>&1)"
history_rc=$?
set -e
expect_nonzero "$history_rc" "history guard rejects a reachable synthetic credential"
if [[ "$history_out" == *"$token"* ]]; then
  fail "history guard redacts the synthetic credential from output"
else
  pass "history guard redacts the synthetic credential from output"
fi

if grep -Fq 'gitleaks-staged.sh' "$PRE_COMMIT"; then
  pass "tracked pre-commit hook invokes the staged guard"
else
  fail "tracked pre-commit hook invokes the staged guard"
fi

if grep -Fq 'install-gitleaks.sh' "$BOOTSTRAP"; then
  pass "bootstrap installs the pinned Gitleaks binary"
else
  fail "bootstrap installs the pinned Gitleaks binary"
fi

if python3 - "$CI" <<'PY'
from pathlib import Path
import re
import sys

text = Path(sys.argv[1]).read_text()
jobs_start = text.find("jobs:\n")
if jobs_start < 0:
    raise SystemExit(1)
jobs_text = text[jobs_start + len("jobs:\n") :]
jobs = list(re.finditer(r"^  ([A-Za-z0-9_-]+):\n", jobs_text, re.M))
for index, job in enumerate(jobs):
    if job.group(1) == "governance-tree":
        end = jobs[index + 1].start() if index + 1 < len(jobs) else len(jobs_text)
        body = jobs_text[job.end() : end]
        break
else:
    raise SystemExit(1)
required = ("install-gitleaks.sh", "gitleaks-current.sh")
if any(item not in body for item in required):
    raise SystemExit(1)
# Full-history scanning moved off the per-push path: it is owned by the
# dispatchable gitleaks-history workflow and the release advisory job below.
if "gitleaks-history.sh" in body or "fetch-depth: 0" in body:
    raise SystemExit(1)
gitleaks_step_match = re.search(
    r"^      - name: Scan current tracked tree \(gitleaks\)\n(.*?)(?=^      - |\Z)",
    body,
    re.M | re.S,
)
if not gitleaks_step_match or not re.search(r"^        continue-on-error:\s*true\s*$", gitleaks_step_match.group(1), re.M):
    raise SystemExit(1)
if len(re.findall(r"continue-on-error:", body)) != 1:
    raise SystemExit(1)
if re.search(r"^    needs:", body, re.M) or re.search(r"^    if:", body, re.M):
    raise SystemExit(1)
PY
then
  pass "always-on CI report-only current-tree guard has no docs-only bypass and no per-push history scan"
else
  fail "always-on CI report-only current-tree guard has no docs-only bypass and no per-push history scan"
fi

HISTORY_WORKFLOW="$REPO_ROOT/.github/workflows/gitleaks-history.yml"
RELEASE="$REPO_ROOT/.github/workflows/release.yml"
if python3 - "$HISTORY_WORKFLOW" "$RELEASE" <<'PY'
from pathlib import Path
import re
import sys

history_path, release_path = Path(sys.argv[1]), Path(sys.argv[2])
if not history_path.is_file():
    raise SystemExit(1)
history = history_path.read_text()
trigger = history.split("permissions:\n", 1)[0]
if re.search(r"^  workflow_dispatch:\s*$", trigger, re.M) is None:
    raise SystemExit(1)
if re.search(r"^  (?:push|pull_request|schedule):", trigger, re.M):
    raise SystemExit(1)
for item in ("fetch-depth: 0", "install-gitleaks.sh", "gitleaks-history.sh"):
    if item not in history:
        raise SystemExit(1)

release = release_path.read_text()
jobs_text = release[release.find("jobs:\n") + len("jobs:\n") :]
jobs = list(re.finditer(r"^  ([A-Za-z0-9_-]+):\n", jobs_text, re.M))
advisory = None
for index, job in enumerate(jobs):
    end = jobs[index + 1].start() if index + 1 < len(jobs) else len(jobs_text)
    body = jobs_text[job.end() : end]
    if job.group(1) == "gitleaks-history-advisory":
        advisory = body
    elif "gitleaks-history-advisory" in body:
        raise SystemExit(1)  # no build, publish, smoke, or promotion job may need it
if advisory is None:
    raise SystemExit(1)
if re.search(r"^    needs:", advisory, re.M):
    raise SystemExit(1)
if not re.search(r"^    continue-on-error:\s*true\s*$", advisory, re.M):
    raise SystemExit(1)
for item in ("fetch-depth: 0", "install-gitleaks.sh", "gitleaks-history.sh"):
    if item not in advisory:
        raise SystemExit(1)
PY
then
  pass "full-history guard is dispatchable and an independent advisory release job"
else
  fail "full-history guard is dispatchable and an independent advisory release job"
fi

printf '%s passed, %s failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
