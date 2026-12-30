# Takes several smoke screenshots at once.
# Usage: shots.ps1 -Out <dir> -Shots "<name>[:<ui page>[:earn|thinking|failed]],..." [-Jobs 4] [-Exe <path>] [-Cwd <dir>]
# "plain" is a bare map shot, "p1:panel" shows the chrome, "e:panel:earn" the arrival feedback,
# "t:panel:thinking" the bar while he chooses a goal,
# "f:panel:failed" (or menu) a failed save, "r:menu_confirm:failed" a failed reset.
# Prints each shot's exit code; the app's output is in <name>.log and <name>.out. Exits 1 if any failed.
param([Parameter(Mandatory)][string]$Out, [Parameter(Mandatory)][string]$Shots, [int]$Jobs = 4,
  [string]$Exe = "target\debug\osm_walker.exe", [string]$Cwd = (Get-Location).Path)

$Out = [IO.Path]::GetFullPath($Out)
$Exe = [IO.Path]::GetFullPath($Exe)
New-Item -ItemType Directory -Force $Out | Out-Null
$running = @()
$all = foreach ($shot in $Shots -split ",") {
  while (@($running | Where-Object { -not $_.app.HasExited }).Count -ge $Jobs) { Start-Sleep -Milliseconds 100 }
  $name, $page, $state = $shot.Trim() -split ":"
  # A child gets the environment as it is when it starts; an empty value removes the variable.
  $env:OSM_WALKER_SMOKE_SCREENSHOT = "$Out\$name.png"
  $env:OSM_WALKER_SMOKE_UI = $page
  $env:OSM_WALKER_SMOKE_EARN = if ($state -eq "earn") { "1" } else { "" }
  $env:OSM_WALKER_SMOKE_THINKING = if ($state -eq "thinking") { "1" } else { "" }
  $env:OSM_WALKER_SMOKE_SAVE_FAILED = if ($state -eq "failed") { "1" } else { "" }
  $app = Start-Process $Exe -WorkingDirectory $Cwd -PassThru -NoNewWindow `
    -RedirectStandardError "$Out\$name.log" -RedirectStandardOutput "$Out\$name.out"
  $null = $app.Handle  # keeps the exit code readable after it exits
  $one = [pscustomobject]@{ name = $name; app = $app }
  $running += $one
  $one
}
$failed = $false
foreach ($one in $all) {
  $one.app.WaitForExit()
  "$($one.name) exit $($one.app.ExitCode)"
  if ($one.app.ExitCode -ne 0) { $failed = $true; Get-Content "$Out\$($one.name).log" -Tail 3 }
}
exit [int]$failed
