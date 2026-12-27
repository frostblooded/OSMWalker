# Every check on the current code, with a short summary; full output goes to -Out. Exits 1 if any failed.
# Usage: check.ps1 [-Window all | "<live test name> <live test name>"] [-Out <dir>]
# -Window all also runs the window tests; names run only those. The steps run side by side (cargo
# itself queues the builds), on the hidden desktop so the real mouse can't disturb a test.
param([string]$Window = "", [string]$Out = "target\verify\check")

$Out = [IO.Path]::GetFullPath($Out)
New-Item -ItemType Directory -Force $Out | Out-Null
$steps = [ordered]@{
  fmt    = "cargo fmt --check"
  clippy = "cargo clippy --all-targets -- -D warnings"
  test   = "cargo test --no-fail-fast"
  hook   = "node .claude/hooks/ui-designer-first.test.mjs"
}
if ($Window -eq "all") { $steps.test = "set OSM_WALKER_WINDOW_TESTS=1&& cargo test --no-fail-fast" }
elseif ($Window) { $steps.window = "set OSM_WALKER_WINDOW_TESTS=1&& cargo test --test live -- $Window" }

$results = $steps.GetEnumerator() | ForEach-Object -ThrottleLimit 4 -Parallel {
  $log = "$using:Out\$($_.Key).log"
  $clock = [Diagnostics.Stopwatch]::StartNew()
  # Its own process: hidden.ps1 compiles a type, which parallel runspaces would race on.
  pwsh -NoProfile -File "$using:PSScriptRoot\hidden.ps1" -Log $log -Cmd $_.Value | Out-Null
  [pscustomobject]@{ name = $_.Key; ok = $LASTEXITCODE -eq 0; s = $clock.Elapsed.TotalSeconds; log = $log }
}
foreach ($r in $results | Sort-Object { @($steps.Keys).IndexOf($_.name) }) {
  "{0,-7} {1} {2,4:n0} s  {3}" -f $r.name, ($r.ok ? "ok    " : "FAILED"), $r.s, $r.log
  $show = $r.ok ? "^test result" : "^test result|FAILED|^not ok|panicked|^error|^warning|-->|left:|right:|^Diff in"
  Select-String -Path $r.log -Pattern $show | Select-Object -First 40 | ForEach-Object { "  " + $_.Line }
}
exit [int]($results.ok -contains $false)
