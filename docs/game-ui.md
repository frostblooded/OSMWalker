# Game UI

What the `game-visuals-designer` agent knows and checks about the interface: the bar, shop, menus, loading screen, icons, type, and how they move. The game world is in `docs/game-visuals.md`. Researched on 2026-12-28; the numbers in brackets point to the sources at the end. Most of this field is the opinion of people who make games, so each point says what it rests on when that is more than opinion.

## Course

On 2026-12-28 the maintainer said that the UI "looks nothing like a game" and "doesn't really look fun", and asked for a redesign from the ground up, layout and menu structure included. Until a new look is picked and built, `docs/design-guidelines.md` and `docs/design-system.md` describe what the app draws today and nothing more. The picked look replaces them in the change that builds it.

Why the first look reads as a web app: white cards with hairline edges and soft shadows, gray captions, one blue accent, the same neutral typeface at 11 to 17 px, segmented controls and thin progress lines. Every piece could belong to any map site. Nothing in it says who the player is, where he is, or what he is playing at.

## What makes an interface feel like a game

- **A theme with a source.** Build the chrome from things in the game's world. Persona 5's art director looks for UI ideas in roads, signs, people and vehicles [1]. Mini Metro borrowed the language of subway maps, which people can already read [2]. Mini Motorways chose the symbols and bright colours of a tourist map [3]. This game has Sofia: street signs, tram tickets, yellow paving, kiosks, receipts, market price tags, courier slips.
- **One signature colour.** Persona 3 was teal, 4 yellow, 5 crimson; the interface was then chosen against that colour, with text in black and white and flat fills [1]. Pick the colour against the map it lies on.
- **A clear button language.** Everything that can be pressed looks alike, and like a button [4]. Depth, a rim, or a thick edge that sinks on the press gives it weight. About eight colours in all, each with one meaning [4].
- **Big where it matters.** If a value matters, blow it up instead of putting it in a corner [4]. Money, the reward and the distance left deserve display type; a caption size for them says "settings page".
- **Pictures before words.** Symbols instead of labels, where they are clear [4]. Shop items are the exception: a plain list without pictures, as the user asked.
- **Everything answers.** Each press is seen at once, and motion shows cause: coins fly to the wallet, a stamp lands on the ticket. The menu opens without lag [1]. See "Motion and effects" in `docs/game-visuals.md` for how much and how long.
- **A display typeface** for names and numbers, with a readable one for running text. Both need Cyrillic with the Bulgarian street names, a licence that allows bundling (OFL), and digits that don't jump.
- **A voice.** Short words in the game's own tone ("Delivered!", "Next stop") instead of system messages.

A theme is not decoration on the same layout. If the new look is today's white bar with another texture, it has failed.

## What goes where

- Ask which moment a thing belongs to. What the player needs now goes on the HUD; past and future (upgrades, history, the plan) go in a menu [5].
- Keep the world visible while the player acts. The Crew turned its full-screen rewards into small strips over the running game and its playtests were positive (developer's account, no numbers) [5].
- Opening a menu is a breather the player chose. It may take the whole window and set its own mood; that is a real option for the shop, as long as it opens and closes at once.
- Objects from the world as interface work for one clear cue at a time, at most three or four, with an ordinary fallback for what must always be readable [6].
- Navigation help has a price. Easy Delivery Co. removed its map marker because it kept players from learning the roads (second-hand account) [7]. Consider how loud the route has to be.
- One main action per screen, visibly dominant. In Pokémon GO a main button smaller than its neighbour confuses which matters (student critique) [8].
- Show what can be afforded right on the shop's button and on the item, with shape or a badge as well as colour.

## Must hold

- Text 4.5:1 on what is behind it, 3:1 from 24 px or 19 px bold. Control edges and meaningful icons 3:1. Measure: a real project's textured panel failed at 4.48:1 in its own test [9].
- Decoration never lies behind small text with visible contrast.
- State never by colour alone.
- The goal, its distance, the money and the save warning are always reachable; money and distance are never cut. A long street name is cut with "…" and its full form can be seen.
- Mouse targets at least 24x24, main controls 28 or more; 4 px between any two.
- Nothing overlaps or leaves the window from 480x360 up. The one exception, which the maintainer asked for: the sign of the area he points at always shows, over the chrome where no spot is free, so that he can buy the area.
- The OpenStreetMap, OpenMapTiles and OpenFreeMap credits stay readable.
- No fixed delays, and no animation the player must wait for.
- A key never destroys progress, and neither does a double click.
- The map isn't covered more than the moment needs. Chrome that is always there is small, however rich.

## What macroquad can draw

The interface is drawn by hand each frame: filled and outlined shapes, triangles, textures (PNG, also nine-slice drawn by hand), text from TTF files, render targets, and custom shaders. There is no blur, no layout engine, and no vector art at runtime.

- Icons and art come as PNG at 2x or more, or from simple shapes. Every picture in a proposal must be something this project can own: made here, or under a licence that allows it, named with its source.
- Rotated text and thick rough edges work, but small rotated text looks soft; keep small text level.
- Textures (paper grain, print dots) are one tiled image, kept faint.
- Each surface says how it is drawn, so that the spec can be built.

## The debug window and editor

Tools for the maintainer. They stay dense and plain, and follow the picked look only in colour, type and buttons. An overhaul of the game doesn't redesign them unless the maintainer asks.

## Review

- Look at the pixels before the code. Assume the change looks wrong until the pictures prove otherwise. "Different" is not "better".
- Describe, then judge. Measure when a finding depends on a number.
- Grade Blocker, High, Medium, Nit: the effect on the player in one sentence, and a fix with file, constant and value.

1. Nothing broken: no overlap, clipping, or text off its surface.
2. Is it a game? Cover the map: could the interface belong to a bank or a map site? Then it fails.
3. One system: the same button, corner, edge, depth and type everywhere.
4. Read order: the goal and the main action first, quiet things quiet.
5. Spacing: one scale, shared edges and baselines, inner gaps smaller than outer. A theme may tilt or overlap on purpose; it must look meant.
6. Every state: loading, loading failed, waiting for orders, no restaurant, picking one, searching, walking, at the restaurant, a very long goal name, a coordinate goal, path off, follow off, arrival (also a second during the first), save failed. Orders: none, three to pick from, one taken, one that comes while the shop is open. Shop: nothing affordable, empty and full cart, trip queued, walking there, items received, no shop in the open areas. Menu: saved, save failed, settings, reset question, reset failed. Hover, pressed and disabled on every control.
7. 480x360, five-digit money and the longest street name.
8. Contrast, computed.

## Sources

1. Interview with Persona 5's art and sound leads, 2016, in translation: [SEGAbits](https://segabits.com/blog/2016/09/12/extensive-famitsu-interview-persona-5-art-audio-leads/), [Persona Central](https://personacentral.com/persona-5-interview-ui-design-sound-music/). Developer's account
2. Game Developer, [Postmortem: Mini Metro](https://www.gamedeveloper.com/audio/postmortem-dinosaur-polo-club-s-i-mini-metro-i-). Developer's account
3. Game Developer, [Mini Motorways and the delicate art of marrying complexity and minimalism](https://www.gamedeveloper.com/audio/-i-mini-motorways-i-and-the-delicate-art-of-marrying-complexity-and-minimalism). Developer's account
4. Kyle Kukshtel, [Some game UI principles](https://kylekukshtel.com/game-ui-principles). Opinion, from making Cantata
5. GDKeys, [Menus and HUD: the temporality perspective](https://gdkeys.com/menus-hud-the-temporality-perspective/). Opinion
6. Indie Klem, [The diegetic dilemma](https://indieklem.substack.com/p/19-the-diegetic-dilemma-benefits); Unity, [Immerse your players through effective UI](https://unity.com/blog/games/how-to-immerse-your-players-through-effective-ui-and-game-design). Opinion
7. Wikipedia, [Easy Delivery Co.](https://en.wikipedia.org/wiki/Easy_Delivery_Co.), citing a developer log that was not read
8. Pratt, [Design critique: Pokémon GO](https://ixd.prattsi.org/2026/09/design-critique-pokemon-go/). A student's opinion
9. PetrStastny1, [postcard-trail, pull request 21](https://github.com/PetrStastny1/postcard-trail/pull/21). One hobby project, unfinished
10. W3C, [Contrast (minimum)](https://www.w3.org/TR/WCAG21/#contrast-minimum), [Non-text contrast](https://www.w3.org/WAI/WCAG21/Understanding/non-text-contrast.html), [Target size](https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum). The numbers under "Must hold"
