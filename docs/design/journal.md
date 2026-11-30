# The journal: what the world can do, readable from the start

- **Status:** built (steps 1 to 3); since 2026-11-30 (draft ADR journal-open, the developer's call) **every entry is readable
  from the start**. Nothing is hidden, noticed or unlocked by doing or seeing: the ape opens the book and reads
  all of it. ADR 0027's "nothing is locked" holds; its "a journal fills in from what happens" does not. The event
  list (step 1, ADR 0149) stays exactly as it is: the effects and sounds play from it, and later systems may
  listen to it. The recipe viewer and the guides already show everything; nothing gates on the journal.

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

- `points_at`: the entries its page leads to ("LEADS TO", a click opens them). It no longer notices anything.
- `noticed_by` and `known_by` (`look:block:<block>`, `have:<item>`) are still read and checked, so the file and
  older rows load, but they gate nothing; neither is needed. `do:`, `see:` and `need:` stay refused.
- The braces (`{temperature}`) are meant to be filled from a measured try; not built.
- A **milestone** (a measured rule, "a room above 0° for a whole night") may still be an entry
  with a `measure` and a gauge of how far the best try got: a page that shows progress, not a lock.
- Text is data, so another language is another file.

## What the engine needs
- **Events out of the tick** (built, ADR 0149): the systems that decide things push small typed records, a pure
  result of the tick in a fixed order; the effects and the sounds listen to them. Unchanged by draft ADR journal-open.
- **The journal** (`engine::journal`): the rows, checked at load, and every ape's journal all known
  (`Journal::fresh`). The server runs no triggers and keeps no journal in the save or the state hash; it still
  tells each named ape every entry known once (`ToClient::Journal`, variant and bytes unchanged) and bots report
  it. `/journal` lists the entries by name.

## The book
- J opens it in the HUD's glass (ADR 0151): every entry by title under its age's heading, in the file's order,
  then the recipes; the chosen entry's page: its title, text and a "LEADS TO" line for each entry it points at.
  The client draws every entry whatever the server says (an older server's states change nothing).
- Milestones would have their own page with their gauges.

## Tests
- Data alone: every trigger names a block or item that exists; every `points_at` exists.
- Every ape, survival or creative, new or back from an old save with noticed entries, is told every entry known
  once and nothing after, whatever it holds or looks at (server); a bot reports every entry known from its first
  report (bot); the book lists every entry from the start and a page leads to every entry it points at (client).

## Order of building
1. The event list (built, ADR 0149).
2. The journal's data, message and save (built, ADR 0150; the states and triggers dropped by draft ADR journal-open).
3. The book (built, ADR 0151).
4. The braces filled from measured tries, with the process runner (`crafting.md`).
5. Milestones, when one is wanted (Home, with `needs.md`'s warmth).
