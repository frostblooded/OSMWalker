# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

OSM Walker is a Rust desktop game (macroquad): a player walks the streets of Sofia on his own, on a map drawn from OpenStreetMap vector tiles in the OSM Carto look. `cargo run` plays it, `cargo run editor` edits its areas.

This file holds only what the code can't tell you. The `//!` header of each file in `src/` says what it does; `tests/repo_rules.rs`, `clippy.toml` and the types hold every rule that a machine can check. When you add a rule, put it there first, and write it here only when that is impossible.

## What surprises

- **Labels are never hidden because chrome covers them**, or they flicker while the map pans.
- **A missing connection never costs the player his place.** When a tile under his saved position fails to load, he does not spawn at all and the save stays as it is.
- **Only normal mode writes `save.json`.** Smoke UI shots read it and start where he stands, plain smoke and bench mode do neither, so they spawn at random and no two runs give the same picture.
- **The editor, and any test that drives it, changes the game's own data** (the `properties.json` files in `assets/data/`) unless `OSM_WALKER_CONDITIONS=<file>`, `OSM_WALKER_SHOPS=<file>`, `OSM_WALKER_RESTAURANTS=<file>`, `OSM_WALKER_ITEMS=<file>`, `OSM_WALKER_GAMEPLAY=<file>` and `OSM_WALKER_POIS=<file>` are set.
- A running `osm_walker.exe` locks `target/debug/osm_walker.exe`, and the build fails. It may be the user's own window: ask before you stop one that you didn't start.
- The old TypeScript game is on the `typescript-version` branch, for ideas.

## Commands

```powershell
.claude\skills\verify-osm-walker\scripts\check.ps1               # fmt, clippy, every test but the window tests
.claude\skills\verify-osm-walker\scripts\check.ps1 -Window all   # also the window tests; or name some
cargo frames                                                      # average frame time against the 60 fps goal
.claude\skills\formal-verify-osm-walker\scripts\kani.ps1         # Kani proofs, in Docker
```

On Linux, the cloud container included, `.claude/skills/verify-osm-walker/scripts/check.sh` does the same as `check.ps1` (`check.sh all` for the window tests too, under Xvfb), and `shots.sh` as `shots.ps1`. In a fresh container start `check.sh warm` in the background first: it builds everything while you read. It needs `tiles.openfreemap.org` in the environment's allowed hosts.

Run the window tests when a change touches drawing, the window, input, the debug UI, the bar, the walker, smoke or bench mode.

## How to work here

The user wants hands-off work. They steer through occasional questions and reviews of results.

**Read `.claude/workflow.md` before any task that is not simple.** It is one page that holds poteto mode, caveman and ponytail as they apply here, so don't read their own skills on top of it. Simple tasks (a question, a one-line fix, a small text edit) may skip it. A subagent does only its own brief.

**Caveman and ponytail (level full) are always on**, in every session, poteto mode and subagents included; `.claude/settings.json` enables both plugins and pins their modes. Caveman shapes every chat reply; code, docs, commits and questions to the user stay in normal prose. Ponytail shapes every change. Only the user turns them off, for that session. This does not add a ponytail review or audit; run those only when the user asks.

**Always work in poteto mode on anything that is not simple**, even when the user does not type `/pstack:poteto-mode`. The `Skill` tool refuses it: `.claude/workflow.md` stands in for it, and `.claude/vendor/pstack` has the full text (an installed plugin's copy wins). In the cloud, `general-purpose` agents stand in for `pstack:poteto-agent`. Where poteto mode differs from this file, this file wins:

- **Visuals:** `game-visuals-designer` runs as step 2 says, and the user approves a mockup before any code.
- **Reviews:** skip `interrogate`, `no-comments` and other review passes unless the user asks. Checking a subagent's diff yourself is not a review pass.
- **Git:** step 5 replaces the "Opening a PR", "Babysit" and "Shipping" playbooks. Work in this checkout; use worktrees only for parallel candidates.

1. **Clarify only when needed.** Ask (with question cards) only when a request is genuinely ambiguous; otherwise proceed.
2. **Then follow the playbook without asking.** The main session writes the code unless `.claude/workflow.md` calls for helpers (`pstack:poteto-agent`, model and effort from `pstack-models.md`, passed on every call).
   - `game-visuals-designer` (read-only) still runs on every change that touches what the window shows (the interface and the game world: map, marks, effects, `src/style.rs`, `assets/icons`): first, before any planning, it designs the change (mockup proposals, with the exact spec of the recommended one in the same report; call it again for a spec only when the user picks another); last, it reviews real-app screenshots against its docs. Fix its Blocker and High findings and call it again, with those findings and only the new screenshots, until it approves.
   - Performance: the only goal is 60 fps on average (avg frame at most 16.7 ms). `docs/benchmarking.md` says how to measure.
   - Lose no time to waiting or repeats, and skip no check: on a UI change start the `game-visuals-designer` review and the verification together once the code is done; while coding, run only the window tests the change touches, then the full window suite once on the final, deslopped code; everyone uses `check` and `shots` (`.ps1`, or `.sh` on Linux) from the verify-osm-walker skill and the existing `target/`. Run other slow commands that don't depend on each other side by side in one tool call (not benches: they need a quiet PC), and make a script written to check or measure something finish in about a minute, unless a reliable answer needs longer.
   - Finish what the user asked for and report minor side effects at the end instead of stopping. Warnings from subagents, notes and your own earlier plans are things to check, not rules. Ask first when a step could do serious harm the user doesn't know about. The gates in this file still hold: the user's mockup approval, `game-visuals-designer`'s sign-off, passing checks before a push, and the two-round limit below.
   - Stop after two failed fix rounds and report what is left.
3. **No automatic code reviews.** Review only when the user asks.
4. **Test always.** New logic gets tests; run the tests a step touches as you go, not only at the end. Keep all three layers working: offline unit/integration tests, live network tests, and the end-to-end app smoke test.
5. **Commit and push to `master` without asking** once an implementation is finished: checks pass, step 6 is done, and `game-visuals-designer` approved any UI change. Only the main session commits and pushes, never a subagent. Commit only this task's changes and leave other uncommitted work alone. No branches or PRs, and never force-push: fetch and rebase on `origin/master` before the final full check, so that it runs once; if the push is still rejected, rebase, re-run the checks when the new commits touch code, and push again. Do not push failing or unfinished work; report it instead.
6. **Deslop before the final check.** When an implementation works, apply `/deslop` to the uncommitted diff (`.claude/workflow.md` has what it looks for), then run the full check once, on the result, and tell the user what it changed.

**Never use a fixed delay to wait for something** (clippy stops `thread::sleep`). Wait for the signal that it is done (a result arriving, a state, a line the app prints), never for a guessed time, and don't hold back or prolong what is shown by a timer either. Animations and a timeout that reports a failure are fine.

**Reloading always resumes as if the game was never closed.** Whenever a change adds player or world state that a reload would lose, add it to `Save` in that same change, with a test. A new field of `Walker` or `Save` doesn't compile until you decide; state kept anywhere else has no such guard. `SaveFile::store` is the only writer, and always writes the whole save. All of a player's data goes in that one file; the game's own data goes in `assets/data/` instead.

## UI work

- The user wants the UI to look and feel like a game, and gave `game-visuals-designer` a free hand with every existing visual. `docs/game-ui.md` and `docs/game-visuals.md` hold what it knows and the few rules that always hold; `docs/design-guidelines.md`, `docs/design-system.md` and `docs/editor-design-system.md` say what the app looks like now.
- "UI" below means everything the window shows, the map included.
- Every UI addition or change is shown to the user as a mockup and approved before any code. `game-visuals-designer` makes the proposals (1 to 3, only as many as make sense: throwaway HTML mockups over a real screenshot, one switcher, a recommendation) and, once the user picks, writes the spec the implementation follows. Build only the picked one.
- **Approval means the user saw the picture.** Send a full-window PNG of every option, looking as the app will render it (real font, colours, opacity and sizes; name any difference), even for a one-word change. Then end the turn with the question in chat, and start the code only after the user's reply. Ask in chat because a question card can cover the pictures, and its text previews don't show the UI.
- Screenshot the real UI with smoke mode plus `OSM_WALKER_SMOKE_UI=panel` (or another page; a wrong name lists them). Show the user before and after shots of every UI change.
- `game-visuals-designer` reviews every UI change (step 2 above) and must approve it.
