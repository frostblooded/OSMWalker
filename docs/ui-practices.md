# UI practices: the reviewer's checklist

The `ui-designer` agent reads this before every review. `docs/design-guidelines.md` holds the settled project rules and wins on any conflict; this file builds on it. Adapted on 2026-12-20 from the researched checklist of the maintainer's Guessdle project, cut to what applies to a desktop map game drawn by hand in macroquad.

## How to review (borrowed from good review agents)

- Look at the real pixels before the code. Judge only what the screenshot shows, not what the code intends.
- Assume the change looks wrong until the pictures prove otherwise. "Different" is not "better".
- Describe what you see, then judge. Measure in pixels when a finding depends on a number (gaps, sizes, offsets).
- Compare before and after side by side when both exist.
- Grade findings Blocker, High, Medium, Nit. Say the effect on the player in one sentence and give a concrete fix in this repo's terms (file, constant, layout function, style token).

## Compact chrome

- Count chrome rows per corner and for the bar. More than the guidelines allow is High.
- A box or row holding one control is a finding: merge it with a neighbour.
- Status shown as a block instead of a compact line or chip is a finding.
- "Label: value" text where an icon or the value alone would read is a Nit or Medium.
- Compact means fewer rows and words, not smaller hit areas.

## Spacing and alignment

- Gaps come from the 4 px scale (4, 8, 12, 16, 24). Any other value is a finding.
- Inner gaps smaller than outer gaps; two gaps meant to differ differ by at least one step.
- Shared edges: chrome in the same corner shares one left (or right) edge and the same margin to the window edge. A 1-8 px offset is a finding. The attribution strip is flush with the corner by design.
- Text baselines in a row line up; icons are centred in their buttons; padding is equal on all sides of a surface unless a rule says otherwise.
- Controls never touch; at least 4 px, normally 8 px.

## Hierarchy and type

- At most three type sizes across the chrome; at most one prominent control.
- Rank with colour and weight first. Quiet things (FPS, attribution) look quiet.
- Long text (a long Cyrillic street name, a 5-decimal coordinate) is cut with "…" before it reaches a neighbour, and hovering it shows the full text. Numbers and money are never cut. The bar may grow up to 8 px from the top-right chrome, in one row or two; any other card taller than one row never passes half the window, except the shop card in a small one.

## Over the map

- Text contrast on chrome surfaces: 4.5:1 (WCAG 1.4.3). Control edges, focus marks and meaningful icons: 3:1 (WCAG 1.4.11).
- Map marks (player, route, goal) read at 3:1 on the Carto colours under them: roads (orange, yellow, white), parks (green), water (blue), buildings (beige). Check them on a screenshot where they cross several.
- Chrome separates from the map with a shadow or hairline, not a heavy border.
- Saturated colours that Carto also uses (road orange, park green, water blue) are not used for chrome or player marks.

## States

- Loading, loading failed, searching ("finding route"), walking, no goal, a very long goal name, a coordinate goal, show path off, Free, arrival (also a second one during the first). Shop: nothing affordable (no badge), cart empty and full, trip queued, walking to the shop, items received, no shop in the open areas.
- Hover and pressed states on every control: hover changes colour only, never size or layout.
- A small window (resize to ~480x360): nothing overlaps, nothing goes off screen.

## Debug window

- Dense is fine; it is a maintainer tool. It still uses the same tokens, gaps and type sizes as the game chrome, so the app looks like one product.
- Sections have headings; checkboxes and buttons align on one left edge; numbers right-align.

## Screenshot checklist

1. Nothing broken: no overlap, nothing clipped or off screen, layout test passes.
2. Chrome: rows per corner within the rules, no single-control rows, status compact.
3. Spacing: scale only, no touching controls, consistent same-kind gaps.
4. Alignment: shared edges and baselines.
5. Hierarchy: three sizes or fewer, one prominent control, quiet things quiet.
6. Contrast: text 4.5:1 on surfaces, marks 3:1 on the map.
7. States: the list above, as far as the driver can reach them; say plainly which you could not.

## Sources

- NN/g, [Proximity](https://www.nngroup.com/articles/gestalt-proximity/), [Closeness of actions and objects](https://www.nngroup.com/articles/closeness-of-actions-and-objects-gui/), [Consequential options](https://www.nngroup.com/articles/proximity-consequential-options/), [Common region](https://www.nngroup.com/articles/common-region/), [5 principles of visual design](https://www.nngroup.com/articles/principles-visual-design/), [Icon usability](https://www.nngroup.com/articles/icon-usability/), [Content-chrome ratio](https://www.nngroup.com/articles/content-chrome-ratio/), [Indicators, validations and notifications](https://www.nngroup.com/articles/indicators-validations-notifications/), [Dark mode issues](https://www.nngroup.com/articles/dark-mode-users-issues/)
- Refactoring UI, [Labels are a last resort](https://www.refactoringui.com/previews/labels-are-a-last-resort)
- Every Layout, [The Stack](https://every-layout.dev/layouts/stack/) and [The Switcher](https://every-layout.dev/layouts/switcher/)
- Apple HIG, [Buttons](https://developer.apple.com/design/human-interface-guidelines/buttons), [Layout](https://developer.apple.com/design/human-interface-guidelines/layout), [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars)
- Google, [Material dark theme](https://design.google/library/material-design-dark-theme)
- W3C WAI, [Target size (minimum)](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum), [Non-text contrast](https://www.w3.org/WAI/WCAG21/Understanding/non-text-contrast.html)
- OneRedOak, [design-review agent](https://raw.githubusercontent.com/OneRedOak/claude-code-workflows/main/design-review/design-review-agent.md); wshobson, [ui-visual-validator](https://cdn.jsdelivr.net/npm/rstack-agents@2.3.1/plugins/quality-testing/accessibility-compliance/agents/ui-visual-validator.md)
- Guessdle's full checklist: [docs/agents/practices/ui-designer.md](https://github.com/frostblooded/guessdle/blob/master/docs/agents/practices/ui-designer.md)
