// The parts of the design docs that a visual review checks against, in place of the whole files.
// Usage: node .claude/hooks/design-rules.mjs ["<design-system section>" ...]
// Without a section it also lists the ones there are.
import { readFileSync } from "node:fs";
import { join } from "node:path";

const read = (doc) =>
  readFileSync(join(import.meta.dirname, "../../docs", doc), "utf8")
    .split(/^(?=## )/m)
    .slice(1)
    .map((text) => ({ title: text.slice(3, text.indexOf("\n")).trim(), text: text.trim() }));

const system = read("design-system.md");
const wanted = process.argv.slice(2);
const unknown = wanted.filter((title) => !system.some((section) => section.title === title));
const always = { "game-ui.md": ["Must hold", "Review"], "game-visuals.md": ["Must hold", "Checklist"] };

for (const [doc, titles] of Object.entries(always)) {
  for (const title of titles) {
    const section = read(doc).find((one) => one.title === title);
    if (!section) throw new Error(`docs/${doc} has no section "${title}"`);
    console.log(`# docs/${doc}\n${section.text}\n`);
  }
}
for (const { title, text } of system) {
  if (wanted.includes(title)) console.log(`# docs/design-system.md\n${text}\n`);
}
if (unknown.length || !wanted.length) {
  if (unknown.length) console.log(`No section: ${unknown.join(", ")}`);
  console.log(`Sections of docs/design-system.md: ${system.map(({ title }) => title).join(" | ")}`);
}
process.exitCode = unknown.length ? 1 : 0;
