#!/usr/bin/env bash
# shots.ps1 for Linux: several smoke screenshots at once, under Xvfb.
# Usage: shots.sh <out dir> "<name>[:<ui page>[:earn|thinking|failed]],..." [<width>x<height>] [<dir to run in>]
# The names, pages and states are those of shots.ps1. Prints each shot's exit code; the app's output
# is in <name>.log. Exits 1 if any failed.
cd "$(dirname "$0")/../../../.." || exit 1
if [ $# -lt 2 ]; then
  sed -n 3p "$0"
  exit 1
fi
mkdir -p "$1" && out=$(cd "$1" && pwd)
exe=$PWD/target/debug/osm_walker
IFS=, read -ra shots <<<"$2"
cd "${4:-.}" || exit 1

names=()
pids=()
for shot in "${shots[@]}"; do
  IFS=: read -r name page state <<<"$shot"
  vars=(OSM_WALKER_SMOKE_SCREENSHOT="$out/$name.png")
  [ -n "$page" ] && vars+=(OSM_WALKER_SMOKE_UI="$page")
  [ -n "$3" ] && vars+=(OSM_WALKER_SMOKE_SIZE="$3")
  [ "$state" = earn ] && vars+=(OSM_WALKER_SMOKE_EARN=1)
  [ "$state" = thinking ] && vars+=(OSM_WALKER_SMOKE_THINKING=1)
  [ "$state" = failed ] && vars+=(OSM_WALKER_SMOKE_SAVE_FAILED=1)
  env "${vars[@]}" xvfb-run -a -s "-screen 0 2600x1600x24 -noreset" "$exe" >"$out/$name.log" 2>&1 &
  names+=("$name")
  pids+=($!)
done
failed=0
for i in "${!pids[@]}"; do
  wait "${pids[$i]}"
  code=$?
  echo "${names[$i]} exit $code"
  if [ $code != 0 ]; then
    failed=1
    tail -3 "$out/${names[$i]}.log"
  fi
done
exit $failed
