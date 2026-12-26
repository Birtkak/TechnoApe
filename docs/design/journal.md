# The journal: what the world can do, readable from the start

- **Status:** built (steps 1 to 3); since 2026-11-30 (draft ADR journal-open, the developer's call) **every entry is readable
  from the start**. Nothing is hidden, noticed or unlocked by doing or seeing: the ape opens the book and reads
  all of it. ADR 0027's "nothing is locked" holds; its "a journal fills in from what happens" does not. The event
  list (step 1, ADR 0149) stays exactly as it is: the effects and sounds play from it, and later systems may
  listen to it. The recipe viewer and the guides already show everything; nothing gates on the journal.
  Since 2026-12-09 (ADR 0405, the developer's call) the book **ticks what an ape has done**: a mark, no more.

## What it is for, since it hides nothing
A player who knows the game can do everything on a new world from memory, and should. The journal has
three jobs for everyone else:
1. **It says what the world can do**, so nobody needs a wiki to find that wet clay hardens by a fire.
2. **It keeps the numbers the ape measured**: this fire reached 600°, copper wanted 1,085°. Crafting's
   conditions are measured, not declared (`crafting.md`), so the journal is where the measurements stay.
3. **It may show a milestone's rule and how far along it is** (progression: milestones are measurements;
   there are no megaprojects, ADR 0301).

## Before draft ADR journal-open: the three states (no longer holds)
The proposal of 2026-11-11 gave each ape a state per entry: unknown (hidden), noticed (its question shown, from
looking at a thing or another entry pointing at it) and known (its text, from doing it once), held per ape (ADR
0047), with the open questions as the game's guidance. Built as steps 2 and 3 (ADR 0150, 0151) and
dropped on 2026-11-30 by the developer's call. The state stays on the wire and in old saves only so they
load: every ape now holds every entry known.

## The data
`data/journal.toml`, a row an entry, built into the binary and checked like the blocks, then a page for every
made item's recipe (ADR 0276):

```toml
[[entry]]
name = "clay"
age = "steam"
title = "Clay"
question = "Sticky earth that keeps the print of a hand."
text = "Clay is soft when wet ..."
points_at = ["crucible"]
```

- `age`: `steam`, `electric`, `compute` or `space` (ADR 0411, 0562), or a body's name as `data/bodies.toml` writes it
  (`"Luna"`, `"Mars"`; ADR 0618): that world's own part. Space ends with the landing on Luna. **A new world's part**
  is only its entries: `age = "<Name>"`, its landing (`at:<Name>`) first, `at` cells from [0, 0] of its own map; its row in the
  book's list appears by itself. A line is drawn only within one part; a lead to another part is on the page. The file covers everything made
  today, a family of things an entry, and its order is the order the goal walks the main path (ADR 0410).
- `points_at`: the entries its page leads to ("LEADS TO", a click opens them). It no longer notices anything.
- `noticed_by` and `known_by` (`look:block:<block>`, `have:<item>`) are still read and checked, so the file and
  older rows load, but they gate nothing; neither is needed. `do:`, `see:` and `need:` stay refused.
- `at:space` and `at:<body>` in `known_by` ([draft], 2026-12-22) are goals of a place: done once a survival ape is above the home's
  air, or within 48 m of that body's ground (`journal::places`, the server asks once a second). Such a row names its `icon`.
- `lies = "On the ground by water"`: where a thing to find lies, for the goal card (28 letters at most).
- `bring = [["space suit", 1]]` ([draft]): what to have along; the page's "BRING" row and the goal card's list. Gates nothing.
- The main path can be played in its order: a test (`journal`) refuses a main entry, or a thing it says to bring, that needs a
  world no entry before it has landed on. `engine::costs` works out the worlds and the raw cost of every item;
  `cargo run -p engine --example costs -- path` prints the path with its costs.
- The braces (`{temperature}`) are meant to be filled from a measured try; not built.
- A **milestone** (a measured rule, "a room above 0° for a whole night") may still be an entry
  with a `measure` and a gauge of how far the best try got: a page that shows progress, not a lock.
- Text is data, so another language is another file.
- The book's map (ADR 0403): `[[group]]` rows (`name`, `title`, `colour = [r, g, b]`) and three optional
  fields a row: `group` (the colour of its node and of the lines it sends out), `at = [column, row]` (its cell on
  its age's map, one entry a cell; left out, it stands on a shelf of 10 columns under the placed ones, as the
  recipes' pages do) and `icon` (the block or item its node shows; left out, the first thing `known_by` has).
  Place an entry so a line to what it `points_at` crosses no other node: leading right, or along a column.

## What the engine needs
- **Events out of the tick** (built, ADR 0149): the systems that decide things push small typed records, a pure
  result of the tick in a fixed order; the effects and the sounds listen to them. Unchanged by draft ADR journal-open.
- **The journal** (`engine::journal`): the rows, checked at load, and a state an entry for every ape: `Known`
  is done, the book's tick (ADR 0405); a new ape has none (`Journal::fresh`). When a survival ape's slots change
  the server ticks the entries whose `known_by` names a thing in them (`Journal::had`; `have:` only, a creative
  ape's slots tick nothing), keeps the done ones by name in the ape's save (`Journal::saved`, `load`; the field
  save 19 has), and tells its client each once (`ToClient::Journal`, variant and bytes unchanged); bots report
  them. Not in the state hash. `/journal` lists the entries by name.

## The book
- J opens it in the HUD's glass (ADR 0151), a quest book since ADR 0403 (the developer, 2026-12-08: as a
  modpack's quest book, colour coded, tied to the recipe window and the guides, the things' own textures and
  models on the nodes): a tab an age, one for all the worlds, then the recipes (WORLDS shows a list left of the map: the
  planets from the sun outwards, their moons set in under them, those with entries only; ADR 0618); the tab's map of nodes, each the entry's item as the
  inventory draws it in a gold frame on the age's main path (the row's `main = true`, ADR 0408) and a grey one
  when optional, its group's colour a tint inside, a line to each entry it points at, and under the map a line "NEXT" naming the entries to do next (not done, every entry that leads to them done; ADR 0407; the groups' legend stood there until then).
  The chosen entry's page: icon, title and group; its goal first (ADR 0410: the things `known_by` names,
  "GOAL: GET THIS" or "ONE OF THESE", left out where the page's head is that very thing, and the button that tracks the entry on the HUD), then its
  text; its recipe as slots with their numbers and one line on where it is made (the pointer names the things; several that do as well take
  turns in a slot); a page of RECIPES is every way to make its thing, drawn so, without a sentence; the things
  `noticed_by` names ("LOOK FOR"); all as slots, the head's picture too, that open the recipe window on them (Esc there comes back); a
  "PONDER" button for each guide of one of them, with its name where that is not the page's; "LEADS TO" and "COMES FROM" as nodes.
  **The goal** (ADR 0410, `docs/research/journal-ui.md`): the main path's first entry to do next, or the tracked
  one. The book opens on it; on the map an entry to do next has a breathing ring (the goal's the widest), one
  for later a veil; the strip names it in gold; a bar under each tab and "MAIN PATH n/m" in the title say how
  far along. On the HUD a card in the top right corner names it and what to get, and turns green with "DONE"
  for 5 s when an entry is done (the setting "Goal on the HUD" hides it).
  The journal's key over an item in the inventory opens the book on the entry about it.
  On a window of 1920 x 1080 or more the book is drawn larger than its layout (ADR 0406, `book::zoom`: 1.5 times
  at interface scale 1 or 2, 4/3 at 1.5), its text on whole screen pixels, a window over most of the screen.
  The client draws every entry whatever the server says; nothing is locked or hidden. An entry the server
  names known is ticked (ADR 0405): a green tick on its node, "DONE" on its page, and its tab counts them
  ("THE STEAM AGE  5/25"). A server from before the ticks names every entry known, so there all are ticked.
- Milestones would have their own page with their gauges.

## Tests
- Data alone: every trigger names a block or item that exists; every `points_at` exists.
- Every ape, survival or creative, new or back from an old save with noticed entries, is told every entry known
  once and nothing after, whatever it holds or looks at (server); a bot reports every entry known from its first
  report (bot); the book has every entry as a node from the start and a page leads to every entry it points at
  and from every one pointing at it, its things land a click on their recipes and its guide on its button (client).

## Order of building
1. The event list (built, ADR 0149).
2. The journal's data, message and save (built, ADR 0150; the states and triggers dropped by draft ADR journal-open).
3. The book (built, ADR 0151).
4. The braces filled from measured tries, with the process runner (`crafting.md`).
5. Milestones, when one is wanted (Home, with `needs.md`'s warmth).
