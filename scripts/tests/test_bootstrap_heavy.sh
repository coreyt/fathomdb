#!/usr/bin/env bash
# Contract for verify's heavy-only bootstrap. This fixture executes the helper
# with controlled Python/npm tools and separately checks its CI ownership.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
HELPER="$REPO_ROOT/scripts/bootstrap-heavy.sh"
CI="$REPO_ROOT/.github/workflows/ci.yml"
NODE_BIN="${NODE_BIN:-node}"
YAML_MODULE="${YAML_MODULE:-$REPO_ROOT/node_modules/js-yaml}"

PASS=0
FAIL=0
pass() { printf 'PASS  %s\n' "$1"; PASS=$((PASS + 1)); }
fail() { printf 'FAIL  %s\n' "$1" >&2; FAIL=$((FAIL + 1)); }

WORK="$(mktemp -d)"
cleanup() {
  case "$WORK" in
    "${TMPDIR:-/tmp}"/*|/tmp/*) rm -rf "$WORK" ;;
    *) printf 'refusing to remove unexpected temp path: %s\n' "$WORK" >&2 ;;
  esac
}
trap cleanup EXIT

if [ ! -x "$HELPER" ]; then
  fail "heavy-only bootstrap exists and is executable"
else
  if grep -Fq 'create_venv_with_selected_python .venv' "$REPO_ROOT/scripts/setup-python-owned.sh"; then
    pass "heavy bootstrap uses the canonical checkout-venv selector"
  else
    fail "heavy bootstrap uses the canonical checkout-venv selector"
  fi

  FIXTURE="$WORK/repo"
  FAKE_BIN="$WORK/bin"
  CALLS="$WORK/calls"
  mkdir -p "$FIXTURE/src/python" "$FIXTURE/src/ts" "$FAKE_BIN"
  cp "$REPO_ROOT/src/python/pyproject.toml" "$FIXTURE/src/python/pyproject.toml"
  mkdir -p "$FIXTURE/src/rust/crates/fathomdb-py"
  cp "$REPO_ROOT/src/rust/crates/fathomdb-py/Cargo.toml" "$FIXTURE/src/rust/crates/fathomdb-py/"
  mkdir -p "$FIXTURE/scripts/tests" "$FIXTURE/scripts/lib"
  cp "$REPO_ROOT/scripts/tests/test_dev_environment_tools.sh" "$FIXTURE/scripts/tests/"
  cp "$REPO_ROOT/scripts/lib/"{shellcheck,gitleaks,actionlint}-version.sh "$FIXTURE/scripts/lib/"
  : >"$FIXTURE/src/ts/package.json"
  git -C "$FIXTURE" init --quiet
  git -C "$FIXTURE" -c user.name=Fixture -c user.email=fixture@example.invalid commit --allow-empty -qm fixture

  cat >"$FAKE_BIN/python3.13" <<'PYTHON'
#!/usr/bin/env bash
set -euo pipefail
if [ "$1" != "-m" ] || [ "$2" != "venv" ]; then exit 91; fi
mkdir -p "$3/bin"
cat >"$3/bin/python" <<'VENV'
#!/usr/bin/env bash
printf 'python' >> "$FAKE_CALL_LOG"
printf '|%s' "$@" >> "$FAKE_CALL_LOG"
printf '\n' >> "$FAKE_CALL_LOG"
if [ "${1:-} ${2:-} ${3:-}" = '-m pip install' ]; then
  printf '#!/usr/bin/env bash\nprintf "ruff 0.15.17\\n"\n' > .venv/bin/ruff
  printf '#!/usr/bin/env bash\nprintf "pyright 1.1.410\\n"\n' > .venv/bin/pyright
  chmod +x .venv/bin/ruff .venv/bin/pyright
fi
if [ "${1:-}" = - ]; then
  shift
  exec /usr/bin/python3 -c 'import os,sys; sys.prefix=os.environ["FAKE_REPO"]+"/.venv"; exec(sys.stdin.read())' "$@"
fi
if [ "${1:-} ${2:-}" = '-m maturin' ]; then
  while [ "$#" -gt 0 ]; do
    if [ "$1" = --out ]; then mkdir -p "$2"; printf fixture > "$2/fathomdb-fixture.whl"; break; fi
    shift
  done
fi
if [ "${1:-}" = -c ] && [[ "${2:-}" == *S10_NATIVE_PROBE* ]]; then
  /usr/bin/python3 - <<'PROBE'
import hashlib,json,os
from pathlib import Path
v=Path(os.environ['FAKE_REPO'])/'.venv';p=v/'lib/native.so';p.parent.mkdir(exist_ok=True);p.write_bytes(b'native-fixture')
print(json.dumps({'prefix':str(v),'module':str(p),'sha256':hashlib.sha256(p.read_bytes()).hexdigest(),'python':'fixture','abi':'fixture'}))
PROBE
fi
VENV
chmod +x "$3/bin/python"
PYTHON
  chmod +x "$FAKE_BIN/python3.13"

  printf '%s\n' \
    '#!/usr/bin/env bash' \
    'printf "npm|%s" "$PWD" >> "$FAKE_CALL_LOG"' \
    'printf "|%s" "$@" >> "$FAKE_CALL_LOG"' \
    'printf "\\n" >> "$FAKE_CALL_LOG"' \
    'if [ "$PWD" = "$FAKE_REPO" ]; then mkdir -p node_modules/js-yaml; fi' \
    'if [ "$PWD" = "$FAKE_REPO/src/ts" ]; then mkdir -p node_modules/typescript/bin node_modules/@napi-rs/cli && : >node_modules/typescript/bin/tsc && : >node_modules/@napi-rs/cli/package.json; fi' >"$FAKE_BIN/npm"
  chmod +x "$FAKE_BIN/npm"

  printf '#!/usr/bin/env bash\nprintf "1.7.12\\n"\n' >"$FAKE_BIN/actionlint"
  printf '#!/usr/bin/env bash\nprintf "version: 0.11.0\\n"\n' >"$FAKE_BIN/shellcheck"
  chmod +x "$FAKE_BIN/actionlint" "$FAKE_BIN/shellcheck"
  for forbidden in cargo go sudo apt-get lychee gitleaks; do
    printf '%s\n' \
      '#!/usr/bin/env bash' \
      'printf "forbidden|%s\\n" "$(basename "$0")" >> "$FAKE_CALL_LOG"' \
      'exit 97' >"$FAKE_BIN/$forbidden"
    chmod +x "$FAKE_BIN/$forbidden"
  done

  set +e
  helper_out="$(
    cd "$FIXTURE" &&
      HOME="$WORK/home" PATH="$FAKE_BIN:/usr/bin:/bin" FAKE_CALL_LOG="$CALLS" FAKE_REPO="$FIXTURE" bash "$HELPER" 2>&1
  )"
  helper_rc=$?
  set -e
  if [ "$helper_rc" -eq 0 ]; then
    pass "heavy bootstrap completes with only its declared toolchain"
  else
    fail "heavy bootstrap completes with only its declared toolchain (rc=$helper_rc output=$helper_out)"
  fi

  if [ -x "$FIXTURE/.venv/bin/python" ]; then
    pass "heavy bootstrap creates a checkout-owned virtualenv"
  else
    fail "heavy bootstrap creates a checkout-owned virtualenv"
  fi
  if grep -Fq 'python|-m|maturin|build|' "$CALLS" && ! grep -Fq '|install|-e|' "$CALLS"; then
    pass "heavy bootstrap builds noneditable Python with pinned developer dependencies"
  else
    fail "heavy bootstrap builds noneditable Python with pinned developer dependencies"
  fi
  if grep -Fxq 'python|-c|import pytest, hypothesis' "$CALLS"; then
    pass "heavy bootstrap verifies pytest and Hypothesis imports"
  else
    fail "heavy bootstrap verifies pytest and Hypothesis imports"
  fi
  if grep -Fxq "npm|$FIXTURE/src/ts|ci" "$CALLS"; then
    pass "heavy bootstrap installs the locked TypeScript dependencies in src/ts"
  else
    fail "heavy bootstrap installs the locked TypeScript dependencies in src/ts"
  fi
  if [ "$(grep -c '^npm|' "$CALLS" || true)" -eq 2 ]; then
    pass "heavy bootstrap installs root and TypeScript locked dependencies"
  else
    fail "heavy bootstrap installs root and TypeScript locked dependencies"
  fi
  if grep -Eq 'forbidden|--upgrade' "$CALLS"; then
    fail "heavy bootstrap excludes unrelated Cargo/OS tooling and unpinned upgrades"
  else
    pass "heavy bootstrap excludes unrelated Cargo/OS tooling and unpinned upgrades"
  fi
  set +e
  tool_out="$(cd "$FIXTURE" && HOME="$WORK/home" PATH="$FAKE_BIN:/usr/bin:/bin" bash scripts/tests/test_dev_environment_tools.sh 2>&1)"
  tool_rc=$?
  set -e
  if [ "$tool_rc" -eq 0 ]; then
    pass "cold heavy setup satisfies the real pinned-tool preflight"
  else
    fail "cold heavy setup misses actual prerequisites (rc=$tool_rc output=$tool_out)"
  fi
  if (cd "$FIXTURE" && HOME="$WORK/home" PATH="$FAKE_BIN:/usr/bin:/bin" FAKE_CALL_LOG="$CALLS" FAKE_REPO="$FIXTURE" bash "$HELPER" >/dev/null 2>&1); then
    pass "restored dependency directories retain deterministic heavy setup"
  else
    fail "restored dependency directories break heavy setup"
  fi
  printf '#!/usr/bin/env bash\nexit 71\n' >"$FAKE_BIN/actionlint"
  before="$(grep -c '^python|' "$CALLS" || true)"
  set +e
  (cd "$FIXTURE" && HOME="$WORK/home" PATH="$FAKE_BIN:/usr/bin:/bin" FAKE_CALL_LOG="$CALLS" FAKE_REPO="$FIXTURE" bash "$HELPER" >/dev/null 2>&1)
  bad_rc=$?
  set -e
  after="$(grep -c '^python|' "$CALLS" || true)"
  if [ "$bad_rc" -ne 0 ] && [ "$before" -eq "$after" ]; then
    pass "broken required installer fails before native Python installation"
  else
    fail "broken required installer did not stop heavy setup before native build"
  fi
fi

if ! command -v "$NODE_BIN" >/dev/null 2>&1 || [ ! -d "$YAML_MODULE" ]; then
  fail "declared js-yaml tooling is available; run bash scripts/bootstrap.sh"
else
  CONTRACT="$WORK/workflow-contract"
  "$NODE_BIN" - "$CI" "$YAML_MODULE" >"$CONTRACT" <<'JS'
const fs = require("fs");
const [workflowPath, yamlModule] = process.argv.slice(2);
const workflow = require(yamlModule).load(fs.readFileSync(workflowPath, "utf8"));
const jobs = workflow.jobs || {};
const runs = (name) => (jobs[name].steps || []).map((step) => String(step.run || ""));
const changeSteps = jobs.changes.steps || [];
const filterStep = changeSteps.find((step) => step.id === "filter") || {};
const filters = String((filterStep.with || {}).filters || "");
const heavyJobs = ["build-linux-test-artifacts", "verify-python", "verify-ts", "verify-heavy-slices", "verify"];
const heavyRuns = heavyJobs.flatMap((name) => runs(name));
const venvJobs = ["build-linux-test-artifacts", "verify-python", "verify-heavy-slices"];
const fastRuns = runs("verify-fast");

const uvVenvAll = venvJobs.every((name) =>
  runs(name).some((run) => run.includes("uv venv --seed --python 3.12 .venv") && run.includes("uv pip install --python .venv/bin/python"))
);
const verifyPythonPrebuilt = runs("verify-python").some((run) =>
  run.includes("FATHOMDB_TESTS_PREBUILT_WHEEL") && run.includes("uv pip install --python .venv/bin/python --no-deps")
);

console.log(`heavy-uv-venv=${uvVenvAll}`);
console.log(`heavy-prebuilt-wheel=${verifyPythonPrebuilt}`);
console.log(`heavy-full=${heavyRuns.filter((run) => run.includes("bash scripts/bootstrap.sh")).length}`);
console.log(`fast-tools=${fastRuns.filter((run) => run === "bash scripts/bootstrap.sh --tools-only").length}`);
console.log(`fast-full=${fastRuns.filter((run) => run === "bash scripts/bootstrap.sh").length}`);
console.log(`routed=${filters.includes("'scripts/bootstrap-heavy.sh'")}`);
JS

  if grep -Fxq 'heavy-uv-venv=true' "$CONTRACT" && grep -Fxq 'heavy-prebuilt-wheel=true' "$CONTRACT" && grep -Fxq 'heavy-full=0' "$CONTRACT"; then
    pass "split heavy CI jobs provision checkout .venv via uv and prebuilt wheel without full bootstrap"
  else
    fail "split heavy CI jobs must provision checkout .venv via uv and prebuilt wheel without full bootstrap"
  fi
  if grep -Fxq 'fast-full=0' "$CONTRACT" && grep -Fxq 'fast-tools=1' "$CONTRACT"; then
    pass "verify-fast provisions tools without constructing the heavy production wheel"
  else
    fail "verify-fast provisions tools without constructing the heavy production wheel"
  fi
  if grep -Fxq 'routed=true' "$CONTRACT"; then
    pass "heavy bootstrap changes route through verify_harness"
  else
    fail "heavy bootstrap changes route through verify_harness"
  fi
fi

if grep -Eq '^run_tier_maybe_suite heavy test-python-native-receipt ' "$REPO_ROOT/scripts/agent-test.sh"; then
  pass "real native Python consumer verification runs with the heavy production wheel"
else
  fail "real native Python consumer verification needs the heavy production wheel"
fi

printf '%s passed, %s failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
