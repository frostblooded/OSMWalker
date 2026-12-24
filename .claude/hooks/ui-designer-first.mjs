// Keeps UI work from starting without the ui-designer agent (CLAUDE.md, "How to work here").
// UserPromptSubmit: reminds when the message sounds like UI work.
// PreToolUse (Write, Edit): denies UI files and mockups until ui-designer was called in the session.
import { readFileSync } from "node:fs";

const UI_WORDS =
  /\b(ui|ux|gui|panel|mock-?ups?|buttons?|icons?|colou?rs?|fonts?|labels?|layout|(re)?design|tooltips?|chrome|pills?|overlay|markers?|debug window)\b/i;
const UI_FILES =
  /\/(src\/(ui|game_panel|debug_ui|label_draw|style|hover|graph_overlay|tile_overlay)\.rs$|assets\/icons\/|target\/mockups\/)/i;

const input = JSON.parse(readFileSync(0, "utf8"));
const reply = (fields) =>
  console.log(
    JSON.stringify({ hookSpecificOutput: { hookEventName: input.hook_event_name, ...fields } }),
  );

if (input.hook_event_name === "UserPromptSubmit") {
  if (UI_WORDS.test(input.prompt)) {
    reply({
      additionalContext:
        "If this request reviews, designs or changes what the OSM Walker window shows, call the ui-designer agent first, before any critique, mockup or code of your own. A new UI request needs a new call, even if ui-designer already ran in this session. Otherwise ignore this.",
    });
  }
} else if (isUi(input.tool_input) && input.agent_type !== "ui-designer" && !designerCalled()) {
  reply({
    permissionDecision: "deny",
    permissionDecisionReason:
      "This is a UI file and the ui-designer agent has not been called in this session. CLAUDE.md requires it first: call ui-designer, get the user's pick, then retry. If you are a subagent, stop and report this to the main session.",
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
  return /"subagent_type":\s*"ui-designer"/.test(readFileSync(input.transcript_path, "utf8"));
}
