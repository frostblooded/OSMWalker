// Run: node --test .claude/hooks/designer-first.test.mjs
import assert from "node:assert";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

const hook = join(import.meta.dirname, "designer-first.mjs");
const dir = mkdtempSync(join(tmpdir(), "ui-hook-"));
after(() => rmSync(dir, { recursive: true }));

const quoted = JSON.stringify({ text: '"subagent_type":"game-visuals-designer"' });
const call = JSON.stringify({ name: "Agent", input: { subagent_type: "game-visuals-designer" } });
const before = join(dir, "before.jsonl");
const called = join(dir, "called.jsonl");
writeFileSync(before, quoted + "\n");
writeFileSync(called, quoted + "\n" + call + "\n");

function run(input) {
  const { status, stdout, stderr } = spawnSync("node", [hook], {
    input: JSON.stringify(input),
    encoding: "utf8",
  });
  assert.equal(status, 0, stderr);
  const output = stdout ? JSON.parse(stdout) : null;
  return output?.hookSpecificOutput ?? output;
}
const edit = (file_path, transcript_path, more = {}) =>
  run({
    hook_event_name: "PreToolUse",
    transcript_path,
    tool_input: { file_path, new_string: more.text },
    agent_type: more.agent,
  });
const prompt = (text) => run({ hook_event_name: "UserPromptSubmit", prompt: text });

test("UI files are denied until game-visuals-designer was called", () => {
  for (const path of [
    "C:\\r\\src\\ui.rs",
    "C:/r/src/style.rs",
    "C:/r/src/render.rs",
    "C:\\r\\assets\\icons\\a.png",
    "C:\\r\\target\\mockups\\x\\index.html",
  ]) {
    assert.equal(edit(path, before)?.permissionDecision, "deny", path);
    assert.equal(edit(path, called), null, path);
    assert.equal(edit(path, before, { agent: "game-visuals-designer" }), null, path);
  }
});

test("main.rs counts only when the edit touches draw code", () => {
  const main = "C:\\r\\src\\main.rs";
  assert.equal(edit(main, before, { text: "draw_player(p)" })?.permissionDecision, "deny");
  assert.equal(edit(main, before, { text: "let x = 1;" }), null);
});

test("other files pass", () => {
  assert.equal(edit("C:\\r\\src\\route.rs", before), null);
});

test("UI prompts get the reminder, others do not", () => {
  assert.match(prompt("Do a quick ui pass").additionalContext, /game-visuals-designer/);
  assert.match(prompt("Make locked areas grayer").additionalContext, /game-visuals-designer/);
  assert.equal(prompt("build the A* route faster"), null);
});

test("game-visuals-designer is sent back once without the docs or the rules check", () => {
  const docs = ["game-ui.md", "game-visuals.md", "design-system.md"];
  const task = JSON.stringify({ message: { content: "Read " + docs.join(", ") } });
  const stop = (name, read, report, active = false) => {
    const path = join(dir, name);
    const reads = read.map((doc) =>
      JSON.stringify({
        message: { content: [{ type: "tool_use", input: { file_path: `C:\\r\\docs\\${doc}` } }] },
      }),
    );
    writeFileSync(path, [task, ...reads].join("\n") + "\n");
    return run({
      hook_event_name: "SubagentStop",
      agent_type: "game-visuals-designer",
      agent_transcript_path: path,
      last_assistant_message: report,
      stop_hook_active: active,
    });
  };
  const good = "**Approved**\n\n## Rules check\n- follows";
  assert.equal(stop("good.jsonl", docs, good), null);
  const unread = stop("unread.jsonl", docs.slice(1), good);
  assert.equal(unread.decision, "block");
  assert.match(unread.reason, /read docs\/game-ui\.md/);
  assert.match(stop("bare.jsonl", docs, "**Approved**").reason, /Rules check/);
  assert.equal(stop("again.jsonl", [], "**Approved**", true), null);
  // `design-rules.mjs` prints what a review needs, but not what a design does.
  assert.equal(stop("review.jsonl", ["design-rules.mjs"], good), null);
  const design = "Proposal A\n\n## Rules check\n- follows";
  assert.equal(stop("design.jsonl", ["design-rules.mjs"], design).decision, "block");
});

test("design-rules.mjs prints the rules and the named sections", () => {
  const rules = (...sections) =>
    spawnSync("node", [join(import.meta.dirname, "design-rules.mjs"), ...sections], {
      encoding: "utf8",
    });
  const all = rules();
  assert.equal(all.status, 0, all.stderr);
  assert.equal(all.stdout.match(/^## Must hold/gm).length, 2);
  assert.match(all.stdout, /^Sections of .*Motion/m);
  assert.match(rules("Motion").stdout, /^## Motion/m);
  assert.equal(rules("No such").status, 1);
});
