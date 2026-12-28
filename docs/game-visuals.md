# Game visuals

What the `game-visuals-designer` agent knows and checks about the game world: the map (land, water, buildings, roads, labels), the marks on it (player, route, goal, shops), area states such as locked, and motion or effects in the world. The interface is in `docs/game-ui.md`. Researched on 2026-12-28; the numbers in brackets point to the sources at the end.

## Freedom

The maintainer wants this designer free to change anything about the existing visuals: Carto colours, road widths, labels, marks, motion, the whole look. `docs/design-system.md` describes today's look, so it is a starting point for the world, not a limit. What the maintainer picks replaces it there. Only these hold:

- The maintainer picks from real-looking pictures before any code.
- 60 fps on average (`docs/benchmarking.md`).
- The map stays a true map of Sofia: a street may look different, but not be somewhere else.
- The OpenStreetMap attribution stays readable.
- The "Must hold" rules below, because players with poor or colour-blind sight depend on them.

A proposal that goes beyond the request says so next to its picture, and one proposal always does only what was asked.

## Must hold

- What the player needs to act on (player, route, goal, shops, text) has 4.5:1 contrast with what is under it when small, 3:1 when large. Text on locked or inactive things: 3:1. Over a busy map, measure at the worst spot, not the average [1].
- Colour alone never carries a meaning. Add shape, pattern, icon, text or a clear light/dark difference. For unavailable things the guideline names graying as not enough by itself: pair it with a second cue [2].
- Nothing flashes more than 3 times a second or over 20% of the window or more. A flash is a 10% luminance change whose dark side is under 0.8. Saturated red is the worst case [3].
- No camera shake or bob, and no moving decoration that can't be turned off [4].

## What the player sees first

- Decide the read order before the look. Team Fortress 2 orders friend or foe, then class, then weapon, and gives each level its own tool: colour, then silhouette, then the place of highest contrast [5]. Here, unless the maintainer says otherwise: the player, his route and goal; where he can go; shops; streets and names; everything else.
- The world is less saturated than the things that matter in it [5]. Muted colours dominate and small areas of saturation give interest [6]. If everything is vivid, nothing is.
- Light against dark ranks things most strongly. Size, value, saturation and transparency stand out by themselves; hue, shape and orientation only group things [7].
- A mark must be known by its silhouette alone, filled with one colour [5].
- Leave out fine detail. Dense texture overpowers the deliberate use of value to point at gameplay, and a hint of repetition is enough [6].
- A light edge separates a thing from a busy background better than a dark outline in an illustrative style [6]. The white casings here do that job.
- Show a state of the world by changing the whole world: Left 4 Dead drains the colour at the last strike [8]. Keep that for states that matter.

## The map as a stage

- Figure and ground: the figure separates from the ground by brightness and colour first, then by edge, enclosure and size. Closed shapes and small shapes read as figure more easily [9].
- A muted base map is nearly gray with a hint of colour (blue water, pale green woods) and low contrast. Its own hierarchy is flat, so what lies over it stands out [10]. A road map is the opposite: bold and high contrast.
- Set styles at a few zooms and blend between them, and show features only from the zoom where they help [11]. Check every proposal at zoom 13, 14.5, 16 and 18.
- Check categories in grayscale; two that turn into the same gray need another difference [12]. At most about eight distinct lightness steps [12].
- Real-world graphics people already know make a map game clear from one screenshot. Mini Metro kept the language of subway maps and one typeface [13].
- Much of the fun of Mini Motorways is in watching many small agents move predictably [14]. The walker's own motion deserves more care than decoration.

## Places the player can't use

- Strategy games separate "never seen" (black or fully covered) from "known, not active" (gray, terrain still visible) [15]. A locked area here is known: show its streets, dimmed.
- Civilization VI players complained about unseen land in another style: at a glance they had to switch between two ways of reading, terrain types merged and resources were hard to see [16]. These are opinions from one forum, but they point the same way: mute the same map, don't replace it.
- The border tells the player where the rule changes. Make it sharp, or fade it inside one side only, so that no street looks half open [17].
- Opening an area is a reward. One tower defence game shows the terrain at once and fades the fog over about a second [17]. Pausing must hold such a fade, and a reload must not replay it.
- At low zoom nearly all of the city may be locked. The view must still look finished, not switched off.
- Never use a gray that the open map also uses for land (`0xe0dfdf` residential, `0xd9d0c9` buildings) as the only sign of "locked".

## Graying, technically

The game writes sRGB values directly and blends them.

- A flat veil of gray G at alpha a gives `a * G + (1 - a) * map` per channel. It shrinks every difference in the map, hue and light alike, by the factor `1 - a`, and pulls all of it towards G. So it can't remove colour without also removing contrast. At 0.5, half of the road and label contrast is gone. (Derived from the blend equation [18].)
- Real desaturation keeps light and dark and removes only hue. Fixed blending can't do it. It needs the map's fragment shader (`src/render.rs`): mix each colour towards its own gray. Perceived lightness is L in OKLab, and scaling a and b towards 0 lowers colour without changing it [19]. A luma mix (`0.2126 R + 0.7152 G + 0.0722 B` [20], strictly for linear values) is cheaper and usually close enough.
- The two combine: some desaturation, then a light veil. Usually that beats much of either.
- Colours can be mixed on the CPU instead when each feature already has its own colour, but one tile can hold both locked and open land.
- Blending in linear light is not always better than in sRGB; judge by eye [21].
- The contrast ratio is `(L1 + 0.05) / (L2 + 0.05)` on linear luminance [20]. Compute it; don't guess from a picture.
- Antialiased map meshes and labels are drawn in separate passes. A veil between them leaves the labels at full strength, which can be right or wrong, but must be chosen.

## Motion and effects

- Each effect says which event it marks and why that event matters. Polish has three jobs: tuning how things move, amplifying important events ("juice"), and quietly supporting the player [22].
- More is not better. In a large study, medium and high juiciness beat both none and extreme on experience, motivation, play time and performance (Kao, as reported in [22]). This is a calm walking game, so aim for medium at most and spend it on arrivals, purchases and opened areas.
- Durations: about 100 ms for simple feedback, 200 to 300 for a large change, up to 400 only for large movements; beyond 500 feels slow [23]. Desktop is quicker than mobile: 150 to 200 [24]. A rare reward may last longer (the arrival takes up to 1.5 s today).
- Ease out what enters, ease in what leaves, and make exits shorter than entries [23].
- Motion takes attention by itself, even at the edge of sight. Ambient motion must be slow, faint and away from the route, or not be there [25].

## Checklist

1. Squint, or blur the picture: do the player, route and goal still come first?
2. Turn it gray: is every state still clear?
3. Zoom 13, 14.5, 16 and 18: does it hold, and does nothing pop while zooming or panning?
4. Over a park, water, a dense centre, a motorway and an unmapped edge.
5. Contrast computed at the worst spot.
6. The rare states: everything locked, everything open, the player next to a border, the goal at the edge.
7. Does it look like one game with the chrome?
8. The cost: what it draws each frame, and whether it needs a shader.

## Sources

Read in full or in the part named, unless marked.

1. Microsoft, [XAG 102: Contrast](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/102)
2. Microsoft, [XAG 103: Additional channels](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/103)
3. Microsoft, [XAG 118: Photosensitivity](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/118)
4. Microsoft, [XAG 117: Visual distractions and motion](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/117)
5. Valve, [Connecting Visuals to Gameplay (2008)](https://cdn.fastly.steamstatic.com/apps/valve/2008/MIGS08_ConnectingVisualsToGameplay.pdf), slides on read hierarchy, silhouettes and environment
6. Mitchell, Francke, Eng, [Illustrative Rendering in Team Fortress 2 (2007)](https://www.cs.princeton.edu/courses/archive/fall07/cos597B/papers/mitchell-team-fortress.pdf), sections 3 and 4
7. Wikipedia, [Visual variable](https://en.wikipedia.org/wiki/Visual_variable)
8. Game Developer, [How Valve makes art to enhance gameplay](https://gamedeveloper.com/art/in-depth-how-valve-makes-art-to-enhance-gameplay)
9. Wikipedia, [Figure-ground (cartography)](https://en.wikipedia.org/wiki/Figure-ground_(cartography))
10. Ordnance Survey, [Cartographic house styles](https://ordnancesurvey.co.uk/blog/os-cartographic-house-styles)
11. Google, [Style zoom levels](https://developers.google.com/maps/documentation/javascript/cloud-customization/zoom-levels)
12. University of Minnesota, [Mapping, Society, and Technology: Design and Symbolization](https://open.lib.umn.edu/mapping/chapter/4-design-and-symbolization/)
13. Game Developer, [Postmortem: Mini Metro](https://www.gamedeveloper.com/audio/postmortem-dinosaur-polo-club-s-i-mini-metro-i-)
14. Thumbsticks, [How Mini Motorways built its Wuselfaktor](https://www.thumbsticks.com/hustle-and-bustle-how-mini-motorways-built-its-wuselfaktor/)
15. Wikipedia, [Fog of war, in video games](https://en.wikipedia.org/wiki/Fog_of_war)
16. CivFanatics, [New Fog of War makes the map harder to use](https://forums.civfanatics.com/threads/new-fog-of-war-makes-the-map-harder-to-use.600464/)
17. Wedvich, [Fog over locked regions](https://github.com/Wedvich/tower-defense/pull/531), one hobby project
18. LearnOpenGL, [Blending](https://learnopengl.com/Advanced-OpenGL/Blending)
19. Björn Ottosson, [OKLab](https://bottosson.github.io/posts/oklab/)
20. W3C, [WCAG 2.1: relative luminance and contrast ratio](https://www.w3.org/TR/WCAG21/#dfn-relative-luminance)
21. Aras Pranckevičius, [Gradients in linear space aren't better](https://aras-p.info/blog/2021/11/29/Gradients-in-linear-space-arent-better/)
22. Pichlmair and Johansen, [Designing Game Feel: a survey (2020)](https://arxiv.org/abs/2011.09201); Kao's study itself was not read
23. NN/g, [Animation duration](https://www.nngroup.com/articles/animation-duration/)
24. Google, [Material 1: duration and easing](https://m1.material.io/motion/duration-easing.html), no longer maintained
25. NN/g, [The role of animation in UX](https://www.nngroup.com/articles/animation-purpose-ux/)
