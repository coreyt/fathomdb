#!/usr/bin/env bash
# Regression coverage for the narrow long-running CI efficiency changes:
# dependency cache ownership, no one-off Ripgrep install, visible advisory BGE
# skips, serial default-embedder Node execution, and the advisory race report.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
CI="$REPO_ROOT/.github/workflows/ci.yml"
DEV_TOOLS_CONTRACT="$REPO_ROOT/scripts/tests/test_dev_environment_tools_contract.sh"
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

if ! command -v "$NODE_BIN" >/dev/null 2>&1 || [ ! -d "$YAML_MODULE" ]; then
  fail "declared js-yaml tooling is available; run bash scripts/bootstrap.sh"
  exit 1
fi

CONTRACT="$WORK/contract.json"
WARM_BODY="$WORK/warm-body.sh"
"$NODE_BIN" - "$CI" "$YAML_MODULE" "$CONTRACT" "$WARM_BODY" <<'JS'
const fs = require("fs");
const [workflowPath, yamlModule, contractPath, warmBodyPath] = process.argv.slice(2);
const workflow = require(yamlModule).load(fs.readFileSync(workflowPath, "utf8"));
const jobs = workflow.jobs || {};

function steps(jobName) { return (jobs[jobName] || {}).steps || []; }
function actionStep(jobName, action) {
  return steps(jobName).find((step) => String(step.uses || "").startsWith(action)) || {};
}
function namedStep(jobName, name) {
  return steps(jobName).find((step) => step.name === name) || {};
}
function cacheContract(jobName, action) {
  const step = actionStep(jobName, action);
  return {
    cache: String((step.with || {}).cache || (step.with || {})["enable-cache"] || ""),
    path: String((step.with || {})["cache-dependency-path"] || (step.with || {})["cache-dependency-glob"] || "").trim(),
  };
}
function hasSccache(jobName) {
  const job = jobs[jobName] || {};
  const env = job.env || {};
  const sccacheStep = actionStep(jobName, "mozilla-actions/sccache-action@");
  const configureStep = namedStep(jobName, "Configure sccache fail-open");
  const statsStep = namedStep(jobName, "Show sccache statistics");
  return String(env.RUSTC_WRAPPER || "") === "sccache"
    && String(env.CARGO_INCREMENTAL || "") === "0"
    && String(env.SCCACHE_GHA_ENABLED || "") === "true"
    && String(env.SCCACHE_GHA_RW_MODE || "").includes("READ_ONLY")
    && Boolean(sccacheStep.uses)
    && String((sccacheStep.with || {}).version || "") === "v0.20.1"
    && String(configureStep.run || "").includes("scripts/configure-sccache.sh")
    && String(statsStep.if || "") === "always()";
}
function rustCacheMainOnlyNoTarget(jobName) {
  const step = actionStep(jobName, "Swatinem/rust-cache@");
  const w = step.with || {};
  return String(w["cache-targets"]) === "false"
    && String(w["save-if"] || "") === "${{ github.ref == 'refs/heads/main' }}";
}

const fastRuns = steps("verify-fast").map((step) => String(step.run || ""));
const warm = namedStep("default-embedder-tests", "Warm BGE embedder cache (no-op on cache hit)");
const warmRun = String(warm.run || "");
const prebuiltNapiStep = namedStep("default-embedder-tests", "Verify prebuilt debug N-API artifact and stage into src/ts");
const nodeRun = String(namedStep(
  "default-embedder-tests",
  "Default-embedder and release-surface TypeScript tests",
).run || "");
const race = namedStep("rust-workspace-race-report", "Parallel Rust workspace race report");
const raceUpload = steps("rust-workspace-race-report").find(
  (step) => String(step.uses || "").startsWith("actions/upload-artifact@"),
) || {};

const raceJob = jobs["rust-workspace-race-report"] || {};
const raceCache = actionStep("rust-workspace-race-report", "Swatinem/rust-cache@");
const resourceSteps = steps("rust-workspace-race-report").filter((step) => String(step.name || "").startsWith("Resource snapshot"));
const sccacheJobs = [
  "verify-fast",
  "verify-rust-build",
  "verify-rust-doctests",
  "build-linux-test-artifacts",
  "verify-ts",
  "verify-heavy-slices",
  "security",
  "default-embedder-tests",
];
const uvJobs = [
  "verify-fast",
  "build-linux-test-artifacts",
  "verify-python",
  "verify-heavy-slices",
  "default-embedder-tests",
];
const securityNextest = actionStep("security", "taiki-e/install-action@");
const securityLychee = namedStep("security", "Cache Lychee binary");
const artifactBuildRun = String(namedStep(
  "build-linux-test-artifacts",
  "Build candidate Python wheel, debug N-API addon, and SHA-256 manifest",
).run || "");
const pythonPrepRun = String(namedStep(
  "verify-python",
  "Provision checkout .venv and install verified prebuilt candidate wheel",
).run || "");
const nodeRunCode = nodeRun
  .split("\n")
  .filter((line) => !line.trim().startsWith("#"))
  .join("\n");
const releaseSurfaceCmd = "RELEASE_SURFACE_TESTS=1 node --test dist/tests/release-surface.test.js";
const contract = {
  raceBuildJobs: String((raceJob.env || {}).CARGO_BUILD_JOBS || ""),
  raceDebug: String((raceJob.env || {}).CARGO_PROFILE_TEST_DEBUG || ""),
  raceIncremental: String((raceJob.env || {}).CARGO_INCREMENTAL || ""),
  raceNoPostCacheArchive: String((raceCache.with || {})["save-if"]) === "false",
  raceNoTargetCache: String((raceCache.with || {})["cache-targets"]) === "false",
  raceResourceSnapshots: resourceSteps.length >= 3 && resourceSteps.every((step) => String(step.run || "").includes("df -B1") && String(step.run || "").includes("free -b")),
  raceParallelTests: !String(race.run || "").includes("--test-threads=1"),
  sccacheWired: sccacheJobs.every(hasSccache),
  rustCacheMainOnlyNoTargets: sccacheJobs.every(rustCacheMainOnlyNoTarget),
  securityPrebuiltNextest: String((securityNextest.with || {}).tool || "") === "nextest@0.9.152",
  securityLycheeCache: String((securityLychee.with || {}).path || "") === "~/.cargo/bin/lychee"
    && String((securityLychee.with || {}).key || "").includes("ubuntu-22.04"),
  artifactsIncludeCliAndInspector: artifactBuildRun.includes("cargo build --locked -p fathomdb-cli --bin fathomdb")
    && artifactBuildRun.includes("cargo build --locked -p fathomdb-inspector --bin fathomdb-inspector")
    && artifactBuildRun.includes('"binaries"'),
  pythonReceivesBinariesAndNpmCi: pythonPrepRun.includes("npm ci")
    && pythonPrepRun.includes('manifest["binaries"]')
    && pythonPrepRun.includes("fathomdb-test-bin")
    && pythonPrepRun.includes("GITHUB_PATH"),
  uvCached: uvJobs.every((name) => {
    const c = cacheContract(name, "astral-sh/setup-uv@");
    return c.cache === "true" && c.path === "src/python/pyproject.toml";
  }),
  fastNode: cacheContract("verify-fast", "actions/setup-node@"),
  artifactBuilderNode: cacheContract("build-linux-test-artifacts", "actions/setup-node@"),
  pythonNode: cacheContract("verify-python", "actions/setup-node@"),
  tsNode: cacheContract("verify-ts", "actions/setup-node@"),
  embedderNode: cacheContract("default-embedder-tests", "actions/setup-node@"),
  noRipgrepInstall: !fastRuns.some((run) => /apt-get[^\n]*ripgrep|install[^\n]*ripgrep/i.test(run)),
  warmUsesCacheEnv: Boolean(warm.env && warm.env.BGE_CACHE_HIT && warmRun.includes("$BGE_CACHE_HIT")),
  warmWarns: warmRun.includes("::warning title=BGE live-model coverage skipped::"),
  warmSummarizes: warmRun.includes("GITHUB_STEP_SUMMARY") && warmRun.includes("live-model-tests: skipped"),
  warmExportsSkip: warmRun.includes("FATHOMDB_SKIP_NETWORK_TESTS=1") && warmRun.includes("GITHUB_ENV"),
  warmRestoresErrexit: warmRun.includes("set +e") && warmRun.includes("set -e"),
  embedderReusesPrebuiltNapi: String(prebuiltNapiStep.run || "").includes("fathomdb.linux-test-artifacts/v1")
    && !steps("default-embedder-tests").some((s) => String(s.run || "").includes("npm run build:native:debug")),
  nodeBoundedAndIsolatedRelease: nodeRunCode.includes("xargs -r -n1 -P 2 env RELEASE_SURFACE_TESTS=1 node --test")
    && nodeRunCode.includes(releaseSurfaceCmd)
    && !nodeRunCode.slice(0, nodeRunCode.indexOf(releaseSurfaceCmd)).includes("release-surface.test.js"),
  raceAdvisory: String(race.run || "").includes("set +e")
    && String(race.run || "").includes("::warning title=Rust workspace parallel report::")
    && String(race.run || "").includes("exit 0")
    && raceUpload.if === "always()",
};

fs.writeFileSync(contractPath, JSON.stringify(contract, null, 2));
fs.writeFileSync(warmBodyPath, warmRun);
JS

contract_value() {
  "$NODE_BIN" - "$CONTRACT" "$1" <<'JS'
const fs = require("fs");
const [contractPath, dottedKey] = process.argv.slice(2);
let value = JSON.parse(fs.readFileSync(contractPath, "utf8"));
for (const key of dottedKey.split(".")) value = value[key];
process.stdout.write(String(value));
JS
}

expect_value() {
  local key="$1" expected="$2" description="$3" actual
  actual="$(contract_value "$key")"
  if [ "$actual" = "$expected" ]; then
    pass "$description"
  else
    fail "$description (expected=$expected actual=$actual)"
  fi
}

expect_value raceBuildJobs 2 "parallel diagnostic bounds Cargo build concurrency"
expect_value raceDebug 0 "parallel diagnostic omits test debug artifacts"
expect_value raceIncremental 0 "parallel diagnostic disables incremental artifacts"
expect_value raceNoPostCacheArchive true "parallel diagnostic disables post-job cache archive peaks"
expect_value raceNoTargetCache true "parallel diagnostic does not restore/save target directories"
expect_value raceResourceSnapshots true "parallel diagnostic records resource transitions around cache and artifact work"
expect_value raceParallelTests true "parallel diagnostic preserves libtest concurrency"

expect_value noRipgrepInstall true "verify-fast has no package-manager Ripgrep installation"
if grep -Fq 'rg -Fq' "$DEV_TOOLS_CONTRACT"; then
  fail "developer-environment contract still requires Ripgrep for fixed-string matching"
else
  pass "developer-environment contract uses no Ripgrep executable"
fi

expect_value sccacheWired true "Linux Rust jobs wire pinned sccache v0.20.1 fail-open compilation cache"
expect_value rustCacheMainOnlyNoTargets true "sccache-enabled jobs use main-only Swatinem/rust-cache with cache-targets=false"
expect_value securityPrebuiltNextest true "security job installs prebuilt nextest@0.9.152 before bootstrap"
expect_value securityLycheeCache true "security job caches ubuntu-22.04-scoped ~/.cargo/bin/lychee"
expect_value artifactsIncludeCliAndInspector true "build-linux-test-artifacts builds and manifests fathomdb CLI and fathomdb-inspector binaries"
expect_value pythonReceivesBinariesAndNpmCi true "verify-python verifies CLI/inspector binaries onto GITHUB_PATH and runs root npm ci"
expect_value uvCached true "Python provisioning jobs enable keyed setup-uv cache"
expect_value fastNode.cache npm "verify-fast enables npm caching"
expect_value fastNode.path $'package-lock.json\nsrc/ts/package-lock.json' \
  "verify-fast keys npm cache from root and TypeScript locks"
expect_value artifactBuilderNode.cache npm "build-linux-test-artifacts enables npm caching"
expect_value artifactBuilderNode.path src/ts/package-lock.json \
  "build-linux-test-artifacts keys npm cache from TypeScript lock"
expect_value pythonNode.cache npm "verify-python enables npm caching for markdownlint-cli2"
expect_value pythonNode.path package-lock.json \
  "verify-python keys npm cache from root lock"
expect_value tsNode.cache npm "verify-ts enables npm caching"
expect_value tsNode.path src/ts/package-lock.json \
  "verify-ts keys npm cache from TypeScript lock"
expect_value embedderNode.cache npm "default-embedder enables npm caching"
expect_value embedderNode.path src/ts/package-lock.json \
  "default-embedder keys npm cache from the TypeScript lock"

expect_value warmUsesCacheEnv true "BGE warm step receives cache-hit state through its environment"
expect_value warmWarns true "BGE warm failure emits an explicit GitHub warning"
expect_value warmSummarizes true "BGE warm failure records skipped live-model coverage"
expect_value warmExportsSkip true "BGE warm failure exports the network-test skip gate"
expect_value warmRestoresErrexit true "BGE warm step restores fail-fast behavior after Cargo"
expect_value embedderReusesPrebuiltNapi true "default-embedder reuses verified prebuilt debug N-API artifact"
expect_value nodeBoundedAndIsolatedRelease true "default-embedder runs 7 BGE Node files bounded (-P 2) and release-surface.test.js sequentially"
expect_value raceAdvisory true "Rust race report remains independent and advisory"

warm_uses_cache_env="$(contract_value warmUsesCacheEnv)"
warm_warns="$(contract_value warmWarns)"
warm_summarizes="$(contract_value warmSummarizes)"
if [ "$warm_uses_cache_env" = true ] &&
  [ "$warm_warns" = true ] &&
  [ "$warm_summarizes" = true ]; then
  FAKE_BIN="$WORK/bin"
  mkdir -p "$FAKE_BIN"
  printf '%s\n' \
    '#!/usr/bin/env bash' \
    'printf "fake cargo rc=%s\\n" "${FAKE_CARGO_RC:-0}"' \
    'exit "${FAKE_CARGO_RC:-0}"' >"$FAKE_BIN/cargo"
  chmod +x "$FAKE_BIN/cargo"

  : >"$WORK/success-env"
  : >"$WORK/success-summary"
  set +e
  success_out="$(PATH="$FAKE_BIN:$PATH" FAKE_CARGO_RC=0 BGE_CACHE_HIT=false \
    GITHUB_ENV="$WORK/success-env" GITHUB_STEP_SUMMARY="$WORK/success-summary" \
    bash "$WARM_BODY" 2>&1)"
  success_rc=$?
  set -e
  if [ "$success_rc" -eq 0 ] && [ ! -s "$WORK/success-env" ] &&
    [[ "$success_out" != *"::warning"* ]] && [ ! -s "$WORK/success-summary" ]; then
    pass "successful BGE warm leaves live-model coverage enabled"
  else
    fail "successful BGE warm changed skip state (rc=$success_rc output=$success_out)"
  fi

  : >"$WORK/fail-env"
  : >"$WORK/fail-summary"
  set +e
  fail_out="$(PATH="$FAKE_BIN:$PATH" FAKE_CARGO_RC=73 BGE_CACHE_HIT=false \
    GITHUB_ENV="$WORK/fail-env" GITHUB_STEP_SUMMARY="$WORK/fail-summary" \
    bash "$WARM_BODY" 2>&1)"
  fail_rc=$?
  set -e
  if [ "$fail_rc" -eq 0 ] &&
    grep -Fxq 'FATHOMDB_SKIP_NETWORK_TESTS=1' "$WORK/fail-env" &&
    grep -Fq 'live-model-tests: skipped' "$WORK/fail-summary" &&
    grep -Fq 'warm-cache-exit-code: 73' "$WORK/fail-summary" &&
    [[ "$fail_out" == *"::warning title=BGE live-model coverage skipped::"* ]]; then
    pass "failed BGE warm visibly skips live-model tests without gating"
  else
    fail "failed BGE warm lost advisory evidence (rc=$fail_rc output=$fail_out)"
  fi

  set +e
  PATH="$FAKE_BIN:$PATH" FAKE_CARGO_RC=73 BGE_CACHE_HIT=false \
    GITHUB_ENV="$WORK/unwritable-env" GITHUB_STEP_SUMMARY="$WORK/missing/summary" \
    bash "$WARM_BODY" >"$WORK/write-failure.out" 2>&1
  write_failure_rc=$?
  set -e
  if [ "$write_failure_rc" -ne 0 ]; then
    pass "BGE warm step does not hide failure to record its advisory state"
  else
    fail "BGE warm step hid failure to record its advisory state"
  fi
else
  fail "BGE warm behavior could not be executed because its workflow contract is incomplete"
fi

# Verify configure-sccache.sh fails open when Actions tokens are absent or unreachable.
SCCACHE_ABSENT_ENV="$WORK/sccache-absent-env"
: >"$SCCACHE_ABSENT_ENV"
absent_out="$(env -u ACTIONS_CACHE_URL -u ACTIONS_RUNTIME_URL -u ACTIONS_RUNTIME_TOKEN -u ACTIONS_RESULTS_URL \
  SCCACHE_GHA_ENABLED=true GITHUB_ENV="$SCCACHE_ABSENT_ENV" \
  bash "$REPO_ROOT/scripts/configure-sccache.sh" 2>&1)"
if grep -Fxq 'SCCACHE_GHA_ENABLED=false' "$SCCACHE_ABSENT_ENV" \
  && grep -Fxq 'RUSTC_WRAPPER=' "$SCCACHE_ABSENT_ENV" \
  && [[ "$absent_out" == *"::warning title=sccache fail-open::"* ]]; then
  pass "configure-sccache fails open cleanly when Actions cache tokens are absent"
else
  fail "configure-sccache failed to disable sccache without Actions tokens (out=$absent_out)"
fi

if command -v sccache >/dev/null 2>&1; then
  SCCACHE_FAIL_ENV="$WORK/sccache-fail-env"
  : >"$SCCACHE_FAIL_ENV"
  conn_out="$(env ACTIONS_CACHE_URL=http://127.0.0.1:9/ ACTIONS_RESULTS_URL=http://127.0.0.1:9/ ACTIONS_RUNTIME_TOKEN=dummy \
    SCCACHE_GHA_ENABLED=true GITHUB_ENV="$SCCACHE_FAIL_ENV" \
    bash "$REPO_ROOT/scripts/configure-sccache.sh" 2>&1)"
  if grep -Fxq 'SCCACHE_GHA_ENABLED=false' "$SCCACHE_FAIL_ENV" \
    && grep -Fxq 'RUSTC_WRAPPER=' "$SCCACHE_FAIL_ENV" \
    && [[ "$conn_out" == *"::warning title=sccache fail-open::"* ]]; then
    pass "configure-sccache fails open cleanly when sccache GHA startup fails"
  else
    fail "configure-sccache failed to disable sccache when startup fails (out=$conn_out)"
  fi
fi

printf '%s passed, %s failed\n' "$PASS" "$FAIL"
[ "$FAIL" -eq 0 ]
