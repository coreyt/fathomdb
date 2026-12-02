param(
  [Parameter(Mandatory = $true)][string]$WheelDirectory,
  [string]$FixturesDirectory = ''
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot '../../..')
if ([string]::IsNullOrWhiteSpace($FixturesDirectory)) {
  $FixturesDirectory = Join-Path $repoRoot 'dev/fixtures'
}

if (Test-Path $WheelDirectory -PathType Container) {
  $wheels = @(Get-ChildItem -Path $WheelDirectory -Filter 'fathomdb_cli-*.whl' -File)
  if ($wheels.Count -ne 1) {
    throw "smoke-cli-wheel-migrate: expected exactly 1 fathomdb_cli-*.whl in '$WheelDirectory', found $($wheels.Count)"
  }
  $wheelPath = $wheels[0].FullName
} elseif (Test-Path $WheelDirectory -PathType Leaf) {
  $wheelPath = (Resolve-Path $WheelDirectory).Path
} else {
  throw "smoke-cli-wheel-migrate: wheel path not found: '$WheelDirectory'"
}

$work = Join-Path ([System.IO.Path]::GetTempPath()) ("fathomdb-cli-wheel-smoke-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
try {
  python -m venv "$work/venv"
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

  $venvScripts = Join-Path $work 'venv/Scripts'
  $venvPy = Join-Path $venvScripts 'python.exe'
  & $venvPy -m pip install --quiet --no-deps --no-index $wheelPath
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

  $cli = Join-Path $venvScripts 'fathomdb.exe'
  if (-not (Test-Path $cli)) {
    throw "smoke-cli-wheel-migrate: expected fathomdb.exe in '$venvScripts'"
  }

  $prevPath = $env:PATH
  $prevPythonPath = $env:PYTHONPATH
  try {
    # Strip cargo/rustc from PATH while keeping System32 for Windows runtime DLLs,
    # and clear PYTHONPATH so the isolated venv cannot import outside packages.
    Remove-Item Env:PYTHONPATH -ErrorAction SilentlyContinue
    $sys32 = Join-Path $env:SystemRoot 'System32'
    $env:PATH = "$venvScripts;$sys32"
    & $venvPy (Join-Path $PSScriptRoot 'cli_wheel_migrate_smoke.py') $FixturesDirectory
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  } finally {
    $env:PATH = $prevPath
    if ($null -ne $prevPythonPath) {
      $env:PYTHONPATH = $prevPythonPath
    } else {
      Remove-Item Env:PYTHONPATH -ErrorAction SilentlyContinue
    }
  }
} finally {
  if (Test-Path $work) {
    Remove-Item -Recurse -Force $work
  }
}
