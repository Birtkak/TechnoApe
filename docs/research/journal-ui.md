# The journal as the game's progress screen: what works elsewhere

Research for the journal round of 2026-12-09 (ADR 0410; the developer: "the foundation of our way to show
progress": goals always reachable and clear, an overview of what the game has to offer, tied into the game,
spacing and colours that keep engagement). Where a claim comes from is said: a search of that day, or what is
known of a game from playing it (not looked up again). `ui-attention.md` holds the HUD's baseline; this builds on it.

## What the games do

| Game | Its progress screen | What to take |
|---|---|---|
| Modpack quest books (FTB Quests and its add-ons; searches) | A chapter a theme in a side list; each chapter a canvas of quests that pans and zooms; lines for what depends on what; quests pinned to the HUD (one add-on caps it at three, as small icons) | The map of nodes we have. A pin on the HUD. Keep the HUD's part small. |
| Minecraft advancements (minecraft.wiki) | A tab a tree; a toast slides in at the top right when one is made; goals and challenges have their own frame | One place on the screen that says "you did it", the moment it happens. A frame's shape or colour says what kind of entry it is. |
| Satisfactory (the wiki; a players' thread) | Milestones in tiers; a to-do list on the right of the screen fed from the recipe book, which sums the materials and drops an entry when it is built | The tracked goal names **what to get**, not a story line. It leaves the list by itself when done. |
| Factorio (from play) | The tech tree; the research in progress with its bar in the top right corner, always | One goal with a bar in a fixed corner is enough to never be lost. |
| Subnautica, Vintage Story (from play) | A handbook that fills as things are found, opened on the thing by a key over it | The key over an item opens its page (we have it: J over an item). |

## What the studies and guidelines say

- **The nearer the goal, the harder people try** (the goal-gradient effect: Kivetz, Urminsky and Zheng, 2006;
  the UX write-ups found by search all lean on it). A bar that fills, in steps, and a count ("5/17") make the
  distance seen. A bar that starts with something in it works better than an empty one (endowed progress, Nunes
  and Drèze, 2006): the first entry is picked up in the first minute, so the bar never stays at zero.
- **An unfinished task stays in mind** (Zeigarnik): one open goal in sight pulls; a list of twelve is a chore.
  One critic's caution found by search: a bar that never ends turns into pressure. So the card goes away when
  the main path is done, and it can be switched off.
- **Signs and feedback** (Hodent's usability pillars, by search): a sign invites an action, feedback confirms it.
  The goal's card is the sign; its turning green with a sound is the feedback. Good signs save tutorial text.
- **Autonomy and competence** (self-determination theory, by search): guide, do not gate. Nothing in the book is
  locked (ADR 0027 holds); the main path is a suggestion, any entry can be tracked instead.
- **Notifications not about the current objective can be put off or silenced** (Xbox Accessibility Guideline
  109, by search): one card, one setting to hide it, no stack of toasts.
- **The periphery needs size, contrast and change** (`ui-attention.md`): the card is off-centre, so it is a
  glass panel with a coloured edge and it changes colour when something happened.

## What follows for the journal

1. **One goal, always.** The main path's next entry, unless the ape tracks another. Named on the HUD with the
   thing to get, and J opens the book on it.
2. **Say it the moment it is done.** The card turns green, "DONE", a sound, and names what comes next.
3. **The map shows where you are at a glance.** Three states told apart without reading: done (ticked), to do
   next (lit, breathing), for later (under a veil). The goal's ring is the widest.
4. **Distance in numbers and bars.** A bar under each tab, the main path's count and bar in the title and along
   the card's foot.
5. **A page starts with its goal.** What to get, as slots that open their recipes, before the text.
6. **Colour means one thing each.** Gold: the main path and the goal. Green: done. Cyan: the interface and what
   can be clicked. Grey: optional. A group's colour only tints its nodes.

## Not built, in the order they would help

- **More of the ages to come** (ADR 0411 gave the Electric and Space ages their tabs with what is built today):
  the overview grows with the game, an entry a thing as it is made.
- **A step-by-step goal** ("3 of 5 sticks"): needs counts in the data (`have:stick:5`) and the server to count.
- **The goal's place in the world** (a mark on the compass to the nearest clay): the world would have to say
  where things are; copper alone is placed near the spawn.
- **Milestones with a gauge** (`journal.md`: "a room above 0° for a whole night").
- **A reward on a tick.** Quest books give loot; here the thing made is the reward. Left out on purpose.

Sources: [FTB Quests add-ons on CurseForge](https://www.curseforge.com/minecraft/mc-mods/ftb-quests-ui-overhaul) and
[Modrinth](https://modrinth.com/mod/trailmark), [Gimer's Quest](https://www.curseforge.com/minecraft/mc-mods/gimers-quest),
[minecraft.wiki: Toast notification](https://minecraft.wiki/w/Toast_notification),
[Satisfactory wiki: Milestones](https://satisfactory.wiki.gg/wiki/Milestones) and
[To-Do List](https://satisfactory.fandom.com/wiki/To-Do_List),
[LogRocket: the goal-gradient effect](https://blog.logrocket.com/ux-design/goal-gradient-effect),
[UX Collective: the power of perceived progress](https://uxdesign.cc/the-power-of-perceived-progress-motivating-users-through-design-e91b1957266b),
[Creative Bloq on Hodent's pillars](https://www.creativebloq.com/features/how-neuroscience-and-ux-impacts-video-game-design),
[Xbox Accessibility Guideline 109](https://devdocs.xbox.com/gaming/accessibility/xbox-accessibility-guidelines/109).
