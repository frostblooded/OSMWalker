# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

OSM Walker is a Rust desktop game (macroquad): a player walks the streets of Sofia on his own, on a map drawn from OpenStreetMap vector tiles in the OSM Carto look. `cargo run` plays it, `cargo run editor` edits its areas.

This file holds only what the code can't tell you. The `//!` header of each file in `src/` says what it does; `tests/repo_rules.rs`, `clippy.toml` and the types hold every rule that a machine can check. When you add a rule, put it there first, and write it here only when that is impossible.

## What surprises

- **Pixels are logical.** The window is 800x600 logical pixels; the framebuffer and every screenshot are that times Windows' display scale (1000x750 at 125%).
- **Text can vanish.** macroquad drops text whose glyphs are first cached in the middle of a frame. `LabelFont` loads Latin, Cyrillic and `COMMON_EXTRA` before the first frame: chrome strings use only those.
- **Labels are never hidden because chrome covers them**, or they flicker while the map pans. New chrome is opaque and adds its rect to `blocked` in `src/main.rs` instead, which keeps the goal marker clear of it.
- **A missing connection never costs the player his place.** When a tile under his saved position fails to load, he does not spawn at all and the save stays as it is.
- **Only normal mode writes `save.json`.** Smoke UI shots read it and start where he stands, plain smoke and bench mode do neither, so they spawn at random and no two runs give the same picture.
- **The editor, and any test that drives it, changes the game's own data** (`assets/data/areas/properties.json`) unless `OSM_WALKER_CONDITIONS=<file>` is set.
- **Closed areas bind only the player.** The debug window's Pathfind page ignores them on purpose.
- A running `osm_walker.exe` locks `target/debug/osm_walker.exe`, and the build fails. It may be the user's own window: ask before you stop one that you didn't start.
- Plain `cargo test` skips the window tests and still says ok. They run only with `OSM_WALKER_WINDOW_TESTS=1`.
- The old TypeScript game is on the `typescript-version` branch, for ideas.

## Commands

```powershell
.claude\skills\verify-osm-walker\scripts\check.ps1               # fmt, clippy, every test but the window tests
.claude\skills\verify-osm-walker\scripts\check.ps1 -Window all   # also the window tests; or name some
cargo frames                                                      # average frame time against the 60 fps goal
.claude\skills\formal-verify-osm-walker\scripts\kani.ps1         # Kani proofs, in Docker
```

Run the window tests when a change touches drawing, the window, input, the debug UI, the bar, the walker, smoke or bench mode.

## How to work here

The user wants hands-off work. They steer through occasional questions and reviews of results.

**Caveman and ponytail (level full) are always on**, in every session, poteto mode and subagents included; `.claude/settings.json` enables both plugins and pins their modes. Caveman shapes every chat reply: answer first, terse, no filler; code, docs, commits and questions to the user stay in normal prose. Ponytail shapes every change: the smallest one that fully solves the task, reusing what exists, and a closing line or two on what was skipped or not checked. If their session-start text is missing, invoke the `caveman:caveman` and `ponytail:ponytail` skills. Only the user turns them off, for that session. This does not add a ponytail review or audit; run those only when the user asks.

**Always work in poteto mode on anything that is not simple**, even when the user does not type `/pstack:poteto-mode`. Simple tasks (a question, a one-line fix, a small text edit) may skip it. The `Skill` tool refuses it, so before starting, read `<pstack>/skills/poteto-mode/SKILL.md` and `<pstack>/docs/harness/claude-code.md` (`<pstack>` is its `installPath` in `~/.claude/plugins/installed_plugins.json`), then the matching playbook, and follow them. This is for the main session; a subagent does only its own brief. Poteto mode decides which agents do the work. Where it differs from this file on anything else, this file wins:

- **UI:** `ui-designer` runs as step 2 says, and the user approves a mockup before any code.
- **Reviews:** skip `interrogate`, `no-comments` and other review passes unless the user asks. Checking a subagent's diff yourself is not a review pass.
- **Git:** step 5 replaces the "Opening a PR", "Babysit" and "Shipping" playbooks. Work in this checkout; use worktrees only for parallel candidates.

1. **Clarify only when needed.** Ask (with question cards) only when a request is genuinely ambiguous; otherwise proceed.
2. **Then follow the playbook without asking**, with its own subagents (`pstack:poteto-agent`, model and effort from `pstack-models.md`, passed on every call).
   - `ui-designer` (read-only) still runs on every change that touches what the window shows (chrome, map marks, debug window, `src/style.rs`, `assets/icons`): first, before any planning, it designs the change (mockup proposals, then the exact spec of the picked one, following good UI practice); last, it reviews real-app screenshots against the design docs. Fix its Blocker and High findings and call it again until it approves.
   - Performance: the only goal is 60 fps on average (avg frame at most 16.7 ms). `docs/benchmarking.md` says how to measure.
   - Lose no time to waiting or repeats, and skip no check: on a UI change start the `ui-designer` review and the verification together once the code is done; while coding, run only the window tests the change touches, then the full window suite once on the final code; everyone uses `check.ps1` and `shots.ps1` from the verify-osm-walker skill and the existing `target/`. Run other slow commands that don't depend on each other side by side in one tool call (not benches: they need a quiet PC), and make a script written to check or measure something finish in about a minute, unless a reliable answer needs longer.
   - Finish what the user asked for and report minor side effects at the end instead of stopping. Warnings from subagents, notes and your own earlier plans are things to check, not rules. Ask first when a step could do serious harm the user doesn't know about. The gates in this file still hold: the user's mockup approval, `ui-designer`'s sign-off, passing checks before a push, and the two-round limit below.
   - Stop after two failed fix rounds and report what is left.
3. **No automatic code reviews.** Review only when the user asks.
4. **Test always.** New logic gets tests; run `cargo test` often, not only at the end. Keep all three layers working: offline unit/integration tests, live network tests, and the end-to-end app smoke test.
5. **Commit and push to `master` without asking** once an implementation is finished: checks pass, step 6 is done, and `ui-designer` approved any UI change. Only the main session commits and pushes, never a subagent. Commit only this task's changes and leave other uncommitted work alone. No branches or PRs, and never force-push: if the push is rejected, rebase on `origin/master`, re-run the checks and push again. Do not push failing or unfinished work; report it instead.
6. **Deslop before the commit.** When an implementation is done and tested, apply `/deslop` (cursor-team-kit: `~/.claude/plugins/marketplaces/cursor-plugins/cursor-team-kit/skills/deslop/SKILL.md`) to the change's uncommitted diff, re-run fmt, clippy and the tests, and tell the user what it changed.

**Never use a fixed delay to wait for something** (clippy stops `thread::sleep`). Wait for the signal that it is done (a result arriving, a state, a line the app prints), never for a guessed time, and don't hold back or prolong what is shown by a timer either. Animations and a timeout that reports a failure are fine.

**Reloading always resumes as if the game was never closed.** Whenever a change adds player or world state that a reload would lose, add it to `Save` in that same change, with a test. A new field of `Walker` or `Save` doesn't compile until you decide; state kept anywhere else has no such guard. `SaveFile::store` is the only writer, and always writes the whole save. All of a player's data goes in that one file; the game's own data goes in `assets/data/` instead.

## UI work

- Read `docs/design-guidelines.md` before any UI change, plus `docs/design-system.md` (and `docs/editor-design-system.md` for the editor); `docs/ui-practices.md` is the reviewer's checklist.
- Every UI addition or change is shown to the user as a mockup and approved before any code. `ui-designer` makes the proposals (up to 3 when there are ideas: throwaway HTML mockups over a real screenshot, one switcher, a recommendation) and, once the user picks, writes the spec the implementation follows. Build only the picked one.
- **Approval means the user saw the picture.** Send a full-window PNG of every option, looking as the app will render it (real font, colours, opacity and sizes; name any difference), even for a one-word change. Then end the turn with the question in chat, and start the code only after the user's reply. Ask in chat because a question card can cover the pictures, and its text previews don't show the UI.
- Screenshot the real UI with smoke mode plus `OSM_WALKER_SMOKE_UI=panel` (or another page; a wrong name lists them). Show the user before and after shots of every UI change.
- `ui-designer` reviews every UI change (step 2 above) and must approve it.
