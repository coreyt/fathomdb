#!/usr/bin/env bash
# Regression guard for Slice 15's pre-publish, local native-artifact runtime gate.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
CI_YML="${CI_YML:-$REPO_ROOT/.github/workflows/ci.yml}"
PS1_HELPER="${PS1_HELPER:-$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1}"

fail() {
  printf 'FAIL test-native-artifact-runtime-validation: %s\n' "$1" >&2
  exit 1
}

job_block() {
  awk '
    $0 == "  native-artifact-runtime-validation:" { found = 1; in_job = 1 }
    in_job { print }
    in_job && /^  [[:alnum:]_-]+:$/ && $0 != "  native-artifact-runtime-validation:" { exit }
    END { exit !found }
  ' "$CI_YML"
}

named_step() {
  local name="$1"
  awk -v name="$name" '
    $0 == "      - name: " name { found = 1; in_step = 1 }
    in_step { print }
    in_step && /^      - (name:|uses:|run:)/ && $0 != "      - name: " name { exit }
    END { exit !found }
  ' <<<"$block"
}

step_run_command() {
  awk '
    /^[[:space:]]*run:[[:space:]]*/ {
      command = $0
      sub(/^[[:space:]]*run:[[:space:]]*/, "", command)
      if (command ~ /^[|>][-+]?([[:space:]]*(#.*)?)?$/) {
        in_run = 1
        next
      }
      print command
      exit
    }
    in_run {
      if ($0 == "") {
        print
        next
      }
      if ($0 ~ /^          /) {
        command = $0
        sub(/^          /, "", command)
        print command
        next
      }
      exit
    }
  ' <<<"$1"
}

run_contains_invocation() {
  local command="$1"
  local required="$2"
  local continuation="$3"
  awk -v required="$required" -v continuation="$continuation" '
    function trim(value) {
      sub(/^[[:space:]]+/, "", value)
      sub(/[[:space:]]+$/, "", value)
      return value
    }
    function start_bash_heredoc(value, remainder, quote, closing) {
      if (index(value, "<<") == 0) {
        return 0
      }
      remainder = value
      if (remainder !~ /<<-?[[:space:]]*/) {
        return -1
      }
      heredoc_strip_tabs = remainder ~ /<<-[[:space:]]*/
      sub(/^.*<<-?[[:space:]]*/, "", remainder)
      quote = substr(remainder, 1, 1)
      if (quote == sprintf("%c", 39) || quote == "\"") {
        closing = index(substr(remainder, 2), quote)
        if (closing == 0) {
          return -1
        }
        heredoc_delimiter = substr(remainder, 2, closing - 1)
        remainder = substr(remainder, closing + 2)
      } else if (match(remainder, /^[A-Za-z_][A-Za-z0-9_]*/)) {
        heredoc_delimiter = substr(remainder, RSTART, RLENGTH)
        remainder = substr(remainder, RLENGTH + 1)
      } else {
        return -1
      }
      if (heredoc_delimiter !~ /^[A-Za-z_][A-Za-z0-9_]*$/ || remainder !~ /^[[:space:]]*(#.*)?$/) {
        return -1
      }
      return 1
    }
    function start_powershell_here_string(value, single_quote) {
      single_quote = sprintf("%c", 39)
      if (value == "@" single_quote) {
        here_string_end = single_quote "@"
        return 1
      }
      if (value == "@\"") {
        here_string_end = "\"@"
        return 1
      }
      if (index(value, "@" single_quote) != 0 || index(value, "@\"") != 0) {
        return -1
      }
      return 0
    }
    function check_invocation(value, suffix) {
      value = trim(value)
      gsub(/[[:space:]]+/, " ", value)
      if (substr(value, 1, length(required)) != required) {
        return
      }
      suffix = substr(value, length(required) + 1)
      if (suffix == "" || suffix ~ /^ (#[[:space:]]*|&&[[:space:]]+|\|\|[[:space:]]+|;[[:space:]]*)/) {
        found = 1
      }
    }
    {
      raw = $0
      if (heredoc_delimiter != "") {
        candidate = raw
        if (heredoc_strip_tabs) {
          sub(/^\t*/, "", candidate)
        }
        if (candidate == heredoc_delimiter) {
          heredoc_delimiter = ""
          heredoc_strip_tabs = 0
        }
        next
      }
      if (here_string_end != "") {
        if (raw == here_string_end) {
          here_string_end = ""
        }
        next
      }
      line = raw
      sub(/^[[:space:]]+/, "", line)
      if (line == "" || line ~ /^#/) {
        next
      }
      literal = start_bash_heredoc(line)
      if (literal < 0 || (literal > 0 && pending != "")) {
        invalid = 1
        next
      }
      if (literal > 0) {
        next
      }
      literal = start_powershell_here_string(line)
      if (literal < 0 || (literal > 0 && pending != "")) {
        invalid = 1
        next
      }
      if (literal > 0) {
        next
      }
      continues = 0
      if (continuation == "backslash" && line ~ /\\$/) {
        sub(/\\$/, "", line)
        continues = 1
      } else if (continuation == "backtick" && line ~ /`$/) {
        sub(/`$/, "", line)
        continues = 1
      }
      line = trim(line)
      pending = pending (pending == "" ? "" : " ") line
      if (!continues) {
        check_invocation(pending)
        pending = ""
      }
    }
    END {
      if (heredoc_delimiter != "" || here_string_end != "") {
        invalid = 1
      }
      if (pending != "") {
        check_invocation(pending)
      }
      exit !(found && !invalid)
    }
  ' <<<"$command"
}

block="$(job_block)" || fail 'missing native-artifact-runtime-validation job'
matrix_target="\${{ matrix.target }}"

if grep -qE '^  wheel-size-gate:$' "$CI_YML"; then
  fail 'standalone wheel-size-gate job must be folded into native-artifact-runtime-validation'
fi
grep -Fq 'BUDGET=$((20 * 1024 * 1024))' <<<"$block" \
  || fail 'inline wheel-size gate must enforce 20 MB regression budget'
baseline_count="$(grep -cE '^[[:space:]]+baseline_bytes:[[:space:]]+7400000$' <<<"$block" || true)"
[ "$baseline_count" -eq 5 ] \
  || fail "all 5 native-artifact-runtime-validation matrix rows must carry baseline_bytes: 7400000 (got $baseline_count)"
nofeature_step="$(named_step 'Build wheel (no default-embedder feature; informational)')" \
  || fail 'missing linux-x64-gnu informational no-feature wheel build step'
grep -Fqx "        if: matrix.label == 'linux-x64-gnu'" <<<"$nofeature_step" \
  || fail 'informational no-feature wheel build must run strictly on linux-x64-gnu'
grep -Fqx '      - name: Restore ARM64 manylinux Cargo target cache' <<<"$block" \
  || fail 'ARM64 manylinux Docker build must restore a keyed Cargo target cache'
grep -Fq -- '--user "$(id -u):$(id -g)"' <<<"$block" \
  || fail 'ARM64 manylinux Docker build must run with host UID:GID when bind-mounting target cache'
grep -Fq 'CARGO_TARGET_DIR=/tmp/fathomdb-cargo-target' <<<"$block" \
  || fail 'ARM64 manylinux Docker build must set CARGO_TARGET_DIR to the bind-mounted cache directory'

grep -Fq 'node-version: "26.13.1"' <<<"$block" \
  || fail 'local native artifact validation must use the development Node candidate'
grep -Fq -- "--node '26.13.1'" <<<"$block" \
  || fail 'the native artifact receipt must name the selected development Node runtime'

grep -Fqx '    needs: changes' <<<"$block" \
  || fail 'runtime job must run after the non-docs detector'
# Proportional routing: the job runs for the categories that actually feed the
# native artifacts (plus the ci.yml override), never for Markdown-only diffs,
# and not under [ci-lite]. The exact boolean shape is evaluated by
# scripts/tests/test_ci_proportional_routing.py; this guards the drivers.
grep -Fqx "    if: >-" <<<"$block" \
  || fail 'runtime job must carry a folded job-level routing condition'
for driver in ci_workflow rust python typescript native_artifact_harness; do
  grep -Fq "needs.changes.outputs.${driver} == 'true'" <<<"$block" \
    || fail "runtime job routing must include the ${driver} category"
done
grep -Fq "needs.changes.outputs.docs_only != 'true'" <<<"$block" \
  || fail 'runtime job must skip Markdown-only changes'
grep -Fq "needs.changes.outputs.ci_mode != 'lite'" <<<"$block" \
  || fail 'runtime job must be suppressed under [ci-lite]'
grep -Fqx "    runs-on: \${{ matrix.runner }}" <<<"$block" \
  || fail 'runtime job must execute on every selected native runner'

rows="$(awk '
  /^          - runner: / { runner = $0; sub(/^          - runner: /, "", runner); target = ""; label = ""; next }
  /^            target: / { target = $2; next }
  /^            label: / { label = $2; print runner "|" target "|" label; runner = ""; target = ""; label = "" }
' <<<"$block" | sort)"
expected="$(cat <<'EOF' | sort
macos-15|aarch64-apple-darwin|darwin-arm64
macos-15-intel|x86_64-apple-darwin|darwin-x64
ubuntu-24.04-arm|aarch64-unknown-linux-gnu|linux-arm64-gnu
ubuntu-latest|x86_64-unknown-linux-gnu|linux-x64-gnu
windows-latest|x86_64-pc-windows-msvc|win32-x64-msvc
EOF
)"
[ "$rows" = "$expected" ] || fail "runtime matrix must cover exactly the five release-ready native triples; got: ${rows:-<none>}"

grep -Fq '  workflow_dispatch:' "$CI_YML" \
  || fail 'exact-candidate native validation requires a manual workflow trigger'
grep -Fq "github.event_name == 'workflow_dispatch'" <<<"$block" \
  || fail 'manual native validation must retain its dispatch-only candidate guard'
grep -Fq '"$GITHUB_REF" != refs/heads/release/*' <<<"$block" \
  || fail 'manual native validation must remain restricted to release branches'
grep -Fq 'CANDIDATE_SHA" != "$GITHUB_SHA' <<<"$block" \
  || fail 'manual native validation must bind the requested candidate to the workflow SHA'

for required in \
  'Build local Python wheel' \
  'Build local N-API artifact and TypeScript package' \
  'scripts/release/smoke/smoke-local-native-artifacts.sh' \
  'scripts/release/smoke/smoke-local-native-artifacts.ps1'; do
  grep -Fq "$required" <<<"$block" \
    || fail "runtime job must locally consume both artifacts via ${required}"
done

python_build_step="$(named_step 'Build local Python wheel')" \
  || fail 'missing local Python wheel build step'
grep -Fqx '        uses: PyO3/maturin-action@e83996d129638aa358a18fbd1dfb82f0b0fb5d3b # v1.51.0' \
  <<<"$python_build_step" \
  || fail 'local Python wheel must use the pinned maturin-action release builder'
grep -Fqx "          target: $matrix_target" <<<"$python_build_step" \
  || fail 'local Python wheel must build for matrix.target'
grep -Fqx '          args: --release --out dist --features pyo3/extension-module,default-embedder -i python3.11' \
  <<<"$python_build_step" \
  || fail 'local Python wheel must be a release extension-module/default-embedder artifact'

napi_build_step="$(named_step 'Build local N-API artifact and TypeScript package')" \
  || fail 'missing local N-API/TypeScript build step'
grep -Fqx '        working-directory: src/ts' <<<"$napi_build_step" \
  || fail 'local N-API artifact must build from src/ts'
grep -Fqx "          CARGO_BUILD_TARGET: $matrix_target" <<<"$napi_build_step" \
  || fail 'local N-API artifact must target matrix.target'
grep -Fqx '          npm run build:native' <<<"$napi_build_step" \
  || fail 'local N-API artifact must invoke npm run build:native'
grep -Fqx '          npm exec -- tsc -p tsconfig.build.json' <<<"$napi_build_step" \
  || fail 'local TypeScript package must invoke its tsc build'

unix_validation_step="$(named_step 'Validate local wheel and N-API package')" \
  || fail 'missing Unix local-artifact validation step'
grep -Fqx "        if: matrix.label != 'win32-x64-msvc'" <<<"$unix_validation_step" \
  || fail 'Unix local-artifact validation must exclude the Windows runner'
grep -Fqx '        shell: bash' <<<"$unix_validation_step" \
  || fail 'Unix local-artifact validation must use bash'
unix_validation_command="$(step_run_command "$unix_validation_step")"
[ -n "$unix_validation_command" ] \
  || fail 'Unix local-artifact validation must define an executable run command'
run_contains_invocation \
  "$unix_validation_command" \
  "bash scripts/release/smoke/smoke-local-native-artifacts.sh \"\$PWD/src/python/dist\" \"\$PWD/src/ts\" \"\$PWD/src/ts/npm/\${{ matrix.label }}\" \"\${{ matrix.label }}\"" \
  backslash \
  || fail 'Unix local-artifact validation must pass the wheel, TypeScript, platform-package, and N-API label arguments'

windows_validation_step="$(named_step 'Validate local wheel and N-API package (Windows)')" \
  || fail 'missing Windows local-artifact validation step'
grep -Fqx "        if: matrix.label == 'win32-x64-msvc'" <<<"$windows_validation_step" \
  || fail 'Windows local-artifact validation must select only the Windows runner'
grep -Fqx '        shell: pwsh' <<<"$windows_validation_step" \
  || fail 'Windows local-artifact validation must use PowerShell'
windows_validation_command="$(step_run_command "$windows_validation_step")"
[ -n "$windows_validation_command" ] \
  || fail 'Windows local-artifact validation must define an executable run command'
run_contains_invocation \
  "$windows_validation_command" \
  "./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"\$PWD/src/python/dist\" -TsDirectory \"\$PWD/src/ts\" -PlatformPackageDirectory \"\$PWD/src/ts/npm/\${{ matrix.label }}\" -NapiLabel \"\${{ matrix.label }}\" -RetainedTestManifest \"\$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\"" \
  backtick \
  || fail 'Windows local-artifact validation must pass the wheel, TypeScript, platform-package, and N-API label arguments'

for helper_and_command in \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh:-m pip install --no-index --find-links" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh:npm install --offline" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh:Engine.open" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh:engine.search" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh:await engine.search" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1:python -m pip install --no-index" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1:npm install --offline" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1:Engine.open" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1:\$OutputEncoding = [System.Text.UTF8Encoding]::new(\$false)" \
  "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1:await engine.search"; do
  helper="${helper_and_command%%:*}"
  command="${helper_and_command#*:}"
  [ -f "$helper" ] || fail "missing local-artifact validation helper $helper"
  grep -Fq -- "$command" "$helper" \
    || fail "${helper##*/} must locally validate with ${command}"
done

if ! python3 - "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.ps1" <<'PY'
from pathlib import Path
import sys

path = Path(sys.argv[1])
try:
    path.read_bytes().decode("ascii")
except UnicodeDecodeError as exc:
    raise SystemExit(f"PowerShell 5.1 smoke must remain ASCII-safe: {exc}")
PY
then
  fail 'PowerShell 5.1 smoke must use ASCII-safe Unicode escapes'
fi

require_ps1_exit_check() {
  local invocation="$1"
  awk -v invocation="$invocation" '
    $0 == invocation {
      found = 1
      if (getline && $0 ~ /^[[:space:]]*if \(\$LASTEXITCODE -ne 0\)[[:space:]]*\{[[:space:]]*throw[[:space:]]+[^}]+[[:space:]]*\}[[:space:]]*$/) {
        valid = 1
      }
      exit
    }
    END { exit !(found && valid) }
  ' "$PS1_HELPER"
}

require_ps1_exit_check \
  "  & \$python -m pip install --no-index --find-links \$WheelDirectory fathomdb" \
  || fail 'PowerShell wheel install must immediately propagate its Python exit code'
require_ps1_exit_check \
  "'@ | & \$python -X utf8 - (Join-Path \$work 'python-smoke.fdb')" \
  || fail 'PowerShell Python smoke must immediately propagate its Python exit code'

for forbidden in \
  'smoke-pypi-wheel.sh' \
  'smoke-npm-package.sh' \
  'pip install --quiet "fathomdb==' \
  'npm install --silent "fathomdb@'; do
  if grep -Fq "$forbidden" <<<"$block"; then
    fail "pre-publish runtime job must not use registry smoke command ${forbidden}"
  fi
done

# Declaration layout is private; prove the public installed export through tsc.
for smoke in "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh" "$PS1_HELPER"; do
  grep -Fq 'check-installed-types.mjs' "$smoke" \
    || fail "${smoke##*/} must compile the isolated installed-package consumer"
done
if [ "${NATIVE_RUNTIME_VALIDATION_FIXTURE:-0}" != 1 ]; then
  type_work="$(mktemp -d)"
  trap 'rm -rf "$type_work"' EXIT
  # Execute the real fixture-reading prefix without opening a database; this
  # catches missing lexical imports in the independent Node heredoc.
  python3 - "$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh" "$type_work/frozen-prefix.mjs" <<'PYPREFIX'
from pathlib import Path
import re
import sys
bodies = re.findall(r"<<'JS'\n(.*?)\nJS", Path(sys.argv[1]).read_text(), re.S)
body, = [body for body in bodies if 'const fixture = JSON.parse(readFileSync' in body]
prefix = body.split('const engine =', 1)[0]
prefix = prefix.replace('import { Engine } from "fathomdb";', '')
Path(sys.argv[2]).write_text(prefix)
PYPREFIX
  printf 'fixture token\n' >"$type_work/token.txt"
  node "$type_work/frozen-prefix.mjs" "$REPO_ROOT/tests/fixtures/slice45_frozen_context_v3.json" "$type_work/unopened.sqlite" "$type_work/token.txt" \
    || fail 'frozen-context fixture prefix must resolve its actual file-reading bindings'
  type_consumer="$type_work/consumer"
  type_package="$type_consumer/node_modules/fathomdb"
  mkdir -p "$type_package/dist"
  cp "$REPO_ROOT/src/ts/package.json" "$type_package/package.json"
  node "$REPO_ROOT/src/ts/node_modules/typescript/bin/tsc" \
    -p "$REPO_ROOT/src/ts/tsconfig.build.json" --declaration --emitDeclarationOnly --outDir "$type_package/dist" \
    || fail 'current modular declaration fixture must build without native compilation'
  printf 'main fixture archive\n' >"$type_work/main.tgz"
  printf 'platform fixture archive\n' >"$type_work/native.tgz"
  node "$REPO_ROOT/scripts/release/smoke/check-installed-types.mjs" \
    "$type_consumer" "$REPO_ROOT/src/ts/node_modules/typescript/bin/tsc" "$type_work/main.tgz" "$type_work/native.tgz" \
    || fail 'current modular installed package must compile the public type consumer'
  python3 - "$type_package/dist/index.d.ts" <<'PYTYPE'
from pathlib import Path
import sys
p = Path(sys.argv[1])
s = p.read_text()
assert 'GraphEvidenceResolveRequestV1,' in s
p.write_text(s.replace('GraphEvidenceResolveRequestV1,', ''))
PYTYPE
  set +e
  missing_output="$(node "$REPO_ROOT/scripts/release/smoke/check-installed-types.mjs" \
    "$type_consumer" "$REPO_ROOT/src/ts/node_modules/typescript/bin/tsc" "$type_work/main.tgz" "$type_work/native.tgz" 2>&1)"
  missing_rc=$?
  set -e
  [ "$missing_rc" -ne 0 ] && [[ "$missing_output" == *"GraphEvidenceResolveRequestV1"* ]] \
    || fail 'consumer compilation must reject a missing public export, not borrow the internal declaration'
  grep -Fq 'interface GraphEvidenceResolveRequestV1' "$type_package/dist/graph.d.ts" \
    || fail 'missing-export control must leave the internal declaration intact'
fi

# Non-vacuous control: the exact-five assertion must reject a sixth matrix row,
# rather than merely finding the five required rows somewhere in the workflow.
if [ "${NATIVE_RUNTIME_VALIDATION_FIXTURE:-0}" != "1" ]; then
  fixture="$(mktemp)"
  ps1_fixture="$(mktemp)"
  trap 'rm -f "$fixture" "$ps1_fixture"; rm -rf "$type_work"' EXIT
  awk '
    $0 == "  native-artifact-runtime-validation:" { in_job = 1 }
    in_job && /^  [[:alnum:]_-]+:$/ && $0 != "  native-artifact-runtime-validation:" { in_job = 0 }
    in_job && $0 == "            label: linux-x64-gnu" && !inserted {
      print
      print "          - runner: ubuntu-latest"
      print "            target: x86_64-unknown-linux-musl"
      print "            label: linux-x64-musl"
      inserted = 1
      next
    }
    { print }
    END { exit !inserted }
  ' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'exact-five control accepted an unsupported sixth matrix row'
  fi

  # Substitute the job's invocation, not the classifier's path-filter entry for
  # the same script (which precedes the job in the workflow).
  sed '0,/bash scripts\/release\/smoke\/smoke-local-native-artifacts\.sh/s//bash scripts\/release\/smoke\/smoke-pypi-wheel.sh/' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'local-artifact command control accepted a registry smoke substitution'
  fi

  sed 's#"\$PWD/src/ts/npm/${{ matrix.label }}"#"\$PWD/src/ts/npm/not-the-matrix-label"#g' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a wrong platform-package path'
  fi

  sed 's/"${{ matrix.label }}"/"wrong-napi-label"/g' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a wrong N-API label'
  fi

  sed \
    -e 's#"\$PWD/src/ts/npm/${{ matrix.label }}"#"\$PWD/src/ts/npm/not-the-matrix-label"#g' \
    -e 's/-NapiLabel "${{ matrix.label }}"/-NapiLabel "wrong-napi-label"/g' \
    "$CI_YML" \
    | awk '
        $0 == "      - name: Validate local wheel and N-API package" { unix_step = 1 }
        unix_step && $0 == "        run: |" {
          print
          print "          # bash scripts/release/smoke/smoke-local-native-artifacts.sh \"$PWD/src/python/dist\" \"$PWD/src/ts\" \"$PWD/src/ts/npm/${{ matrix.label }}\" \"${{ matrix.label }}\""
          unix_step = 0
          next
        }
        $0 == "      - name: Validate local wheel and N-API package (Windows)" {
          print
          print "        # ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\""
          next
        }
        { print }
      ' > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted canonical invocations present only in comments'
  fi

  awk '
    $0 == "      - name: Validate local wheel and N-API package" { unix_step = 1 }
    unix_step && $0 == "        run: |" {
      print
      print "          cat <<'\''EOF'\''"
      print "          bash scripts/release/smoke/smoke-local-native-artifacts.sh \"$PWD/src/python/dist\" \"$PWD/src/ts\" \"$PWD/src/ts/npm/${{ matrix.label }}\" \"${{ matrix.label }}\""
      print "          EOF"
      print "          bash scripts/release/smoke/smoke-local-native-artifacts.sh \"$PWD/src/python/dist\" \"$PWD/src/ts\" \"$PWD/src/ts/npm/not-the-matrix-label\" \"wrong-napi-label\""
      replacing = 1
      next
    }
    replacing && /^      - name: / { replacing = 0; unix_step = 0; replaced = 1 }
    replacing { next }
    { print }
    END { exit !replaced }
  ' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a canonical Bash invocation inside a heredoc'
  fi

  awk '
    $0 == "        run: ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\"" {
      print "        run: |"
      print "          @'\''"
      print "          ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\""
      print "          '\''@"
      print "          ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/not-the-matrix-label\" -NapiLabel \"wrong-napi-label\""
      replaced = 1
      next
    }
    { print }
    END { exit !replaced }
  ' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a canonical PowerShell invocation inside a here-string'
  fi

  awk '
    $0 == "        run: ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\"" {
      print "        run: |"
      print "          Write-Output '\''./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\"'\''"
      print "          ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/not-the-matrix-label\" -NapiLabel \"wrong-napi-label\""
      replaced = 1
      next
    }
    { print }
    END { exit !replaced }
  ' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a PowerShell string spoof'
  fi

  awk '
    $0 == "        run: ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\"" {
      print "        run: |"
      print "          ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" `"
      print "            -TsDirectory \"$PWD/src/ts\" `"
      print "            -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" `"
      print "            -NapiLabel \"${{ matrix.label }}\" `"
      print "            -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\""
      replaced = 1
      next
    }
    { print }
    END { exit !replaced }
  ' "$CI_YML" > "$fixture"
  if ! NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard rejected a PowerShell backtick continuation'
  fi

  awk '
    $0 == "      - name: Validate local wheel and N-API package" { unix_step = 1 }
    unix_step && $0 == "        run: |" {
      print
      print "          bash scripts/release/smoke/smoke-local-native-artifacts.sh \\ "
      print "            \"$PWD/src/python/dist\" \\"
      print "            \"$PWD/src/ts\" \\"
      print "            \"$PWD/src/ts/npm/${{ matrix.label }}\" \\"
      print "            \"${{ matrix.label }}\""
      replacing = 1
      next
    }
    replacing && /^      - name: / { replacing = 0; unix_step = 0; replaced = 1 }
    replacing { next }
    { print }
    END { exit !replaced }
  ' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a Bash continuation with trailing whitespace'
  fi

  awk '
    $0 == "        run: ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" -TsDirectory \"$PWD/src/ts\" -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" -NapiLabel \"${{ matrix.label }}\" -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\"" {
      print "        run: |"
      print "          ./scripts/release/smoke/smoke-local-native-artifacts.ps1 -WheelDirectory \"$PWD/src/python/dist\" ` "
      print "            -TsDirectory \"$PWD/src/ts\" `"
      print "            -PlatformPackageDirectory \"$PWD/src/ts/npm/${{ matrix.label }}\" `"
      print "            -NapiLabel \"${{ matrix.label }}\" `"
      print "            -RetainedTestManifest \"$PWD/scripts/release/smoke/slice73-windows-napi-modules.json\""
      replaced = 1
      next
    }
    { print }
    END { exit !replaced }
  ' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'native validation guard accepted a PowerShell continuation with trailing whitespace'
  fi

  sed 's/default-embedder/default-embedder-removed/' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'wheel-build control accepted a missing default-embedder feature'
  fi

  sed 's/CARGO_BUILD_TARGET:/CARGO_BUILD_PLATFORM:/' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'N-API target control accepted a missing CARGO_BUILD_TARGET wiring'
  fi

  sed 's/npm run build:native$/npm run build:native:debug/' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'N-API build control accepted a non-release native build command'
  fi

  sed 's/npm exec -- tsc -p tsconfig.build.json/npm exec -- tsc -p tsconfig.json/' "$CI_YML" > "$fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 CI_YML="$fixture" bash "$0" >/dev/null 2>&1; then
    fail 'TypeScript build control accepted the wrong tsc configuration'
  fi

  awk '
    $0 == "'"'"'@ | & $python -X utf8 - (Join-Path $work '\''python-smoke.fdb'\'')" { after_python_smoke = 1 }
    after_python_smoke && /\$LASTEXITCODE -ne 0/ && !removed { removed = 1; next }
    { print }
    END { exit !removed }
  ' "$PS1_HELPER" > "$ps1_fixture"
  if NATIVE_RUNTIME_VALIDATION_FIXTURE=1 PS1_HELPER="$ps1_fixture" bash "$0" >/dev/null 2>&1; then
    fail 'PowerShell exit-code control accepted removal of the Python smoke guard'
  fi

  # ABI3 ownership: the proportional native row is the automatic owner of the
  # ARM64 wheel evidence formerly carried by the AArch64 preflight's
  # three-interpreter maturin build. The Bash smoke therefore asserts the
  # shipped stable-ABI tag structurally — filename and WHEEL metadata — before
  # any install. These controls run the real script against synthetic wheels.
  SH_HELPER="$REPO_ROOT/scripts/release/smoke/smoke-local-native-artifacts.sh"
  grep -Fq 'cp310-abi3' "$SH_HELPER" \
    || fail 'Bash smoke must assert the shipped cp310-abi3 wheel tag'
  grep -Fq 'WORK="$(cd "$WORK" && pwd -P)"' "$SH_HELPER" \
    || fail 'Bash smoke must canonicalize its temporary root before path-containment checks'
  abi3_root="$(mktemp -d)"
  trap 'rm -f "$fixture" "$ps1_fixture"; rm -rf "$abi3_root"' EXIT
  mkdir -p "$abi3_root/ts"
  : > "$abi3_root/ts/fathomdb.linux-x64-gnu.node"
  make_wheel() {
    # $1 wheel dir, $2 filename, $3 WHEEL metadata tag
    rm -rf "$1"
    mkdir -p "$1"
    python3 - "$1/$2" "$3" <<'PY'
import sys, zipfile
path, tag = sys.argv[1], sys.argv[2]
with zipfile.ZipFile(path, "w") as wheel:
    wheel.writestr(
        "fathomdb-0.0.0.dist-info/WHEEL",
        f"Wheel-Version: 1.0\nGenerator: fixture\nRoot-Is-Purelib: false\nTag: {tag}\n",
    )
PY
  }
  run_abi3_control() {
    # Echoes the script's stderr; ignores its exit status.
    { bash "$SH_HELPER" "$1" "$abi3_root/ts" "$abi3_root/ts" linux-x64-gnu >/dev/null; } 2>&1 || true
  }
  make_wheel "$abi3_root/wrong-name" fathomdb-0.0.0-cp311-cp311-linux_x86_64.whl cp311-cp311-linux_x86_64
  if bash "$SH_HELPER" "$abi3_root/wrong-name" "$abi3_root/ts" "$abi3_root/ts" linux-x64-gnu >/dev/null 2>&1; then
    fail 'ABI3 control accepted a wheel whose filename is not tagged cp310-abi3'
  fi
  abi3_output="$(run_abi3_control "$abi3_root/wrong-name")"
  [[ "$abi3_output" == *'not tagged cp310-abi3'* ]] \
    || fail 'ABI3 control did not name the expected cp310-abi3 tag for a mis-tagged filename'
  make_wheel "$abi3_root/wrong-meta" fathomdb-0.0.0-cp310-abi3-linux_x86_64.whl cp311-cp311-linux_x86_64
  if bash "$SH_HELPER" "$abi3_root/wrong-meta" "$abi3_root/ts" "$abi3_root/ts" linux-x64-gnu >/dev/null 2>&1; then
    fail 'ABI3 control accepted a cp310-abi3 filename over mismatched WHEEL metadata'
  fi
  abi3_output="$(run_abi3_control "$abi3_root/wrong-meta")"
  [[ "$abi3_output" == *'not tagged cp310-abi3'* ]] \
    || fail 'ABI3 control did not name the expected cp310-abi3 tag for mismatched WHEEL metadata'
  make_wheel "$abi3_root/consistent" fathomdb-0.0.0-cp310-abi3-linux_x86_64.whl cp310-abi3-linux_x86_64
  abi3_output="$(run_abi3_control "$abi3_root/consistent")"
  if [[ "$abi3_output" == *'not tagged cp310-abi3'* ]]; then
    fail 'ABI3 control rejected a consistently tagged cp310-abi3 wheel'
  fi
fi

printf 'PASS test-native-artifact-runtime-validation\n'
