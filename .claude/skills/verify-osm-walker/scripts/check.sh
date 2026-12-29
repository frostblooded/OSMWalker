#!/usr/bin/env bash
# check.ps1 for Linux: every check on the current code, with a short summary; full output goes to
# target/verify/check. Exits 1 if any failed.
# Usage: check.sh [all | "<live test name> <live test name>"]
# all also runs the window tests; names run only those. The steps run side by side (cargo itself
# queues the builds).
cd "$(dirname "$0")/../../../.." || exit 1
out=$PWD/target/verify/check
mkdir -p "$out"

# The pointer rests in the middle of the screen, which has to be outside the windows. Without
# -noreset the server restarts whenever no app is open, maybe just as one connects.
window=(env OSM_WALKER_WINDOW_TESTS=1 xvfb-run -a -s "-screen 0 2600x1600x24 -noreset" cargo test)

step() {
  local name=$1 clock=$SECONDS state=ok show='^test result'
  shift
  if ! "$@" >"$out/$name.log" 2>&1; then
    state=FAILED
    show='^test result|FAILED|^not ok|panicked|^error|^warning|-->|left:|right:|^Diff in|^env: |command not found'
  fi
  printf '%-7s %-6s %4d s  %s\n' "$name" $state $((SECONDS - clock)) "$out/$name.log"
  grep -E "$show" "$out/$name.log" | head -100 | sed 's/^/  /'
  [ $state = ok ]
}

names=()
pids=()
start() {
  step "$@" >"$out/$1.summary" &
  names+=("$1")
  pids+=($!)
}
start fmt cargo fmt --check
start clippy cargo clippy --all-targets -- -D warnings
if [ "$1" = all ]; then
  start test "${window[@]}" --no-fail-fast
else
  start test cargo test --no-fail-fast
fi
start hook node .claude/hooks/designer-first.test.mjs
if [ -n "$1" ] && [ "$1" != all ]; then
  # Unquoted: each word is a test name.
  start window "${window[@]}" --test live -- $1
fi

failed=0
for i in "${!pids[@]}"; do
  wait "${pids[$i]}" || failed=1
  cat "$out/${names[$i]}.summary"
done
exit $failed
