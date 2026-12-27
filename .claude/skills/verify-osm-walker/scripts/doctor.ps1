# Says whether the app can be driven now; read-only. Exits 1 with what to fix.
$bad = @()
Get-Process osm_walker -ErrorAction SilentlyContinue | ForEach-Object {
    $bad += "osm_walker runs as pid $($_.Id) since $($_.StartTime): if you started it, stop that pid; else it is the user's, ask"
}
$exe = Get-Item target\debug\osm_walker.exe -ErrorAction SilentlyContinue
$newest = Get-ChildItem src, Cargo.toml, Cargo.lock -Recurse -File | Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $exe -or $exe.LastWriteTime -lt $newest.LastWriteTime) { $bad += "the debug build is older than $($newest.Name): cargo build" }
try { $null = Invoke-WebRequest https://tiles.openfreemap.org/planet -UseBasicParsing -TimeoutSec 10 }
catch { $bad += "no tile server ($($_.Exception.Message)): only tiles already in cache\tiles will load" }
if ($bad) { $bad; exit 1 }
"ok"
