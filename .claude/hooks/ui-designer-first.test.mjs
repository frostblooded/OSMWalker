// Run: node --test .claude/hooks/ui-designer-first.test.mjs
import assert from "node:assert";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

const hook = join(import.meta.dirname, "ui-designer-first.mjs");
const dir = mkdtempSync(join(tmpdir(), "ui-hook-"));
after(() => rmSync(dir, { recursive: true }));

const quoted = JSON.stringify({ text: '"subagent_type":"ui-designer"' });
const call = JSON.stringify({ name: "Agent", input: { subagent_type: "ui-designer" } });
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
  return stdout ? JSON.parse(stdout).hookSpecificOutput : null;
}
const edit = (file_path, transcript_path, more = {}) =>
  run({
    hook_event_name: "PreToolUse",
    transcript_path,
    tool_input: { file_path, new_string: more.text },
    agent_type: more.agent,
  });
const prompt = (text) => run({ hook_event_name: "UserPromptSubmit", prompt: text });

test("UI files are denied until ui-designer was called", () => {
  for (const path of [
    "C:\\r\\src\\ui.rs",
    "C:/r/src/style.rs",
    "C:\\r\\assets\\icons\\a.png",
    "C:\\r\\target\\mockups\\x\\index.html",
  ]) {
    assert.equal(edit(path, before)?.permissionDecision, "deny", path);
    assert.equal(edit(path, called), null, path);
    assert.equal(edit(path, before, { agent: "ui-designer" }), null, path);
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
  assert.match(prompt("Do a quick ui pass").additionalContext, /ui-designer/);
  assert.equal(prompt("build the A* route faster"), null);
});
