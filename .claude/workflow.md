# The workflow in one page

Poteto mode, caveman and ponytail as they apply in this repo. Read this file instead of their skills, the playbooks and pstack's Claude Code notes. `CLAUDE.md` wins where the two differ. Open an original in `.claude/vendor/` only for something named here that you need in full, or for a playbook not listed below.

## Before the work

- Restate the goal and the smallest change that meets it.
- Fresh Linux container: start `.claude/skills/verify-osm-walker/scripts/check.sh warm` in the background at once. It builds everything and fills the tile cache while you read.
- Pick the playbook and put its steps in the checklist.

| Task | Steps |
| --- | --- |
| Feature | Trace the code it touches. Name the data shape first. Across a function boundary, sketch two shapes and take the one where each piece of state has one owner and callers need to know least. Build, then prove it on the real app. |
| Bug fix | Reproduce it yourself first. Rule out causes with evidence from the running code, not by reading. Fix the root cause once, after a grep of every caller. The failing test comes before the fix when it is cheap. The first repro must pass. Revert what a wrong guess added. |
| Refactoring | Pin today's behaviour with a test first. Delete before you add. Move every caller at once, with no old path left. Prove that nothing changed. |
| Performance | Measure, change one thing, measure again (`docs/benchmarking.md`). |

Other work: `.claude/vendor/pstack/skills/poteto-mode/playbooks/` (investigation, prototype, visual parity, multi-phase plan and more).

## Who writes the code

- The main session writes it when one worker would do. It has the code in context already, and a helper would read it all again.
- Use `poteto-agent` helpers for two or more independent parts with no shared files, or when the reading would flood the main context (a sweep over most of `src/`). One round of helpers, each with its files, data shape and success criteria. The brief starts with `Read .claude/workflow.md before anything else.` and asks for a report under 200 words.
- A helper follows only its brief, starts no other helpers and never commits. Check its diff yourself.
- Settle a question by running something small, not by asking. Pause only for steps that can't be undone.
- Two failed fixes that share an assumption: test the assumption before a third.

## Spend few tokens

Every call sends the whole conversation again, so fewer calls matter more than shorter ones.

- Put all calls that don't depend on each other in one message, and chain shell steps in one command.
- Find with `grep -n`, then read the lines you need. Don't read a whole file over 500 lines, or one you have read or just written.
- Make all edits for a step together, then build once.
- Keep output short: `check.sh` and `check.ps1` print a summary, and the logs are for failures.
- Never poll. Run a slow command in the background, do the other work, and act when it ends.

## Which checks, when

1. While coding: `cargo test <filter>` and the window tests that the change touches.
2. Code done: deslop the diff (extra comments, needless guards, deep nesting, anything unlike the file around it).
3. Then once, on the final code: the full check, `all` when the window tests apply. Start the designer's review next to it.
4. After a later edit, rerun what failed and what the edit can reach. Run the full check again only if the edit goes beyond a small fix, or a rebase brought in code.

A change to docs or `.claude/` only needs `cargo test --test repo_rules` and `node --test .claude/hooks/designer-first.test.mjs`.

## Ponytail, level full

Take the first that fully works: not building it, code that is already here, the standard library, an installed dependency, one clear line, the least new code. No options, layers or "for later" code that nobody asked for. Finish every caller, test and fixture the change reaches. New logic leaves one small test. Never cut validation at the edges, handling that prevents data loss, security, accessibility, or anything the user asked for. A shortcut with a known limit gets the comment `shortcut: <the limit>, <when to upgrade>`. End the reply with a line or two on what was skipped or not checked.

## Caveman, in chat only

Answer first, then the reason, then the next step. No greeting, hedging, recap or closing offer. Short words, one idea per sentence, fragments are fine. Never drop a "not", "never" or "only". Commands, paths, numbers and errors stay exact. Full sentences for warnings, steps that can't be undone, questions to the user, and everything kept outside chat (code, docs, commits).

## Prose

Plain words, whole sentences, active voice, sentence case headings. No dashes as punctuation, no filler, no praise. Say what was measured and what is a guess.
