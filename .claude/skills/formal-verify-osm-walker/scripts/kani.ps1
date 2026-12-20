# Runs the Kani proofs (src/kani_proofs.rs) in the osm-walker-kani Docker image.
# Usage: kani.ps1 [-Harness <name>]   (from anywhere; mounts the repo read-only)
param([string]$Harness)
$repo = (Resolve-Path "$PSScriptRoot\..\..\..\..").Path
docker version --format '{{.Server.Version}}' *> $null
if (-not $?) { Write-Error 'Docker is not running: start Docker Desktop.'; exit 2 }
docker image inspect osm-walker-kani *> $null
if (-not $?) { docker build -t osm-walker-kani "$PSScriptRoot\..\kani"; if (-not $?) { exit 2 } }
$kargs = @('kani', '--lib')
if ($Harness) { $kargs += @('--harness', $Harness) }
# Target and registry live in named volumes so reruns are incremental and never touch target\.
docker run --rm -v "${repo}:/src:ro" -v osm-walker-kani-target:/target -v osm-walker-kani-registry:/usr/local/cargo/registry `
    -e CARGO_TARGET_DIR=/target -w /src osm-walker-kani cargo @kargs
exit $LASTEXITCODE
