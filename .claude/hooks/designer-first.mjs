// Keeps visual work from starting without the game-visuals-designer agent (CLAUDE.md, step 2).
// UserPromptSubmit: reminds when the message sounds like visual work.
// PreToolUse (Write, Edit): denies visual files and mockups until it was called in the session.
// SubagentStop (game-visuals-designer): sends it back once if it did not read the design docs (for a
// review, design-rules.mjs is enough) or its report has no rules check.
import { readFileSync } from "node:fs";

const UI_WORDS =
  /\b(ui|ux|gui|panel|mock-?ups?|buttons?|icons?|colou?rs?|fonts?|labels?|layout|(re)?design|tooltips?|chrome|pills?|overlay|markers?|debug window|visuals?|gr[ae]y(er|ed)?|animat\w+|shaders?)\b/i;
const UI_FILES =
  /\/(src\/(ui|game_panel|shop_card|menu|loading|debug_ui|editor_panel|render|area_map|label_draw|style|hover|graph_overlay|tile_overlay)\.rs$|assets\/icons\/|target\/mockups\/)/i;

const input = JSON.parse(readFileSync(0, "utf8"));
const reply = (fields) =>
  console.log(
    JSON.stringify({ hookSpecificOutput: { hookEventName: input.hook_event_name, ...fields } }),
  );

if (input.hook_event_name === "UserPromptSubmit") {
  if (UI_WORDS.test(input.prompt)) {
    reply({
      additionalContext:
        "If this request reviews, designs or changes what the OSM Walker window shows, call the game-visuals-designer agent first, before any critique, mockup or code of your own. A new request needs a new call, even if game-visuals-designer already ran in this session. Otherwise ignore this.",
    });
  }
} else if (input.hook_event_name === "SubagentStop") {
  const missing = input.stop_hook_active ? [] : missingFromReport(input);
  if (missing.length) {
    console.log(
      JSON.stringify({
        decision: "block",
        reason: `Not done yet: ${missing.join("; ")}. Then give your full report again.`,
      }),
    );
  }
} else if (isUi(input.tool_input) && input.agent_type !== "game-visuals-designer" && !designerCalled()) {
  reply({
    permissionDecision: "deny",
    permissionDecisionReason:
      "This file decides what the window shows, and the game-visuals-designer agent has not been called in this session. CLAUDE.md requires it first: call game-visuals-designer, get the user's pick, then retry. If you are a subagent, stop and report this to the main session.",
  });
}

function isUi({ file_path = "", new_string = "", old_string = "", content = "" }) {
  const path = file_path.replaceAll("\\", "/");
  // main.rs is mostly not UI: only edits that touch its draw_* code count.
  if (/\/src\/main\.rs$/i.test(path)) return /\bdraw_/.test(old_string + new_string + content);
  return UI_FILES.test(path);
}

// Quoted text is escaped (\") in the transcript, so only a real agent call matches.
function designerCalled() {
  return /"subagent_type":\s*"game-visuals-designer"/.test(readFileSync(input.transcript_path, "utf8"));
}

function missingFromReport({ agent_transcript_path, last_assistant_message = "" }) {
  const calls = toolInputs(readFileSync(agent_transcript_path, "utf8"));
  const asked = (name) => calls.some((call) => call.includes(name));
  const isReview = /^\W*(approved|changes needed)/i.test(last_assistant_message);
  const missing =
    isReview && asked("design-rules.mjs")
      ? []
      : ["game-ui.md", "game-visuals.md", "design-system.md"]
          .filter((doc) => !asked(doc))
          .map((doc) => `read docs/${doc}`);
  if (!/^#+ *rules check/im.test(last_assistant_message)) {
    missing.push('end the report with a "## Rules check" section');
  }
  return missing;
}

// Only what the agent's own tool calls asked for: a prompt that names a doc is not a read.
function toolInputs(transcript) {
  return transcript
    .split("\n")
    .filter(Boolean)
    .flatMap((line) => JSON.parse(line).message?.content ?? [])
    .filter((part) => part.type === "tool_use")
    .map((part) => JSON.stringify(part.input));
}
