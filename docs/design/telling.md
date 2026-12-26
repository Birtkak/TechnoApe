# How the game tells the player something

**Status:** in the game. The rule for every system, old and new. Decision: "One way to tell the player something" in
[`../decisions/player-and-feel.md`](../decisions/player-and-feel.md).

Players of a small game cannot look up a guide, so each system says itself what to do next. Every text has one place:

| What is told | Where | Code |
|---|---|---|
| What players type, answers to commands, who joins or leaves, deaths, sleep | The chat | `Server::say`, `ToClient::Chat` |
| Something just happened, or a press was refused | A card at the bottom left | `engine::notice::Notice`, `Client::tell` (one player), `Server::announce` (all) |
| Why a machine stands still | The panel of the machine looked at, as what it needs next | `engine::factory::Why::needs` |
| What a holder of things (a robot chest, a fuel loader, a mass driver, a space elevator, a pod pad) needs, or that it works | A line over its open window, kept up to date | `server::doing`, `ToClient::Doing` |
| The player's own body: hunger, cold, heat, bad air, a suit running empty, radiation | A card before it hurts, and one as it turns deadly | `engine::vitals::Unwell`, `Harm::says` |
| A tool that will not do | A card as the dig begins | `engine::edit::wrong_tool` |
| What the factories made while a player was away from a server | One card, 20 s after they are in again | `server::away` |
| A tool of the hotbar almost worn out | One card as it comes to its last tenth of uses, twenty at the most | `client::inventory::wearing` |
| What to do next | The goal card at the right: the journal's next entry, where the thing is made and what it takes | `client::book::card` |
| What a key has switched on and left on (the build hammer, faster time) | A line at the left under the minimap for as long as it is on, with the key that ends it | `client::modes` |
| The keys of what one is at the controls of: a ship, as its computer or the pilot's hand flies it now, a rover, a diving craft, a drone, the star telescope | The top of that list: all of them until they have stood there for 20 s, then how one leaves, the rest behind a tap of the guide's key; the pilot's strip has only what matters now | `client::modes` |
| Which chest an item lies in | Marks in the world and one card after the player asks; none found: a line at the item | `client::stores` |
| A small upgrade for the ape itself that can be made now | A line under the goal card for as long as it can; what each takes in the journal's Upgrades tab | `client::boosts` |
| What a recipe the player pinned takes, and how much of it is held | The list under the goal card (survival, not at a helm) | `client::pins` |
| Something far away, or an overview | A view, a row or a card on the map; never a new screen | [`navigation.md`](navigation.md) |
| How something works | A page of the journal, and a Ponder guide where it has to be built | `data/journal.toml`, [`journal.md`](journal.md) |
| A way of building that stays on (linking, a blueprint in hand, the mirror) | Its panel in the middle for as long as it is on: what it does and the key that ends it. A blueprint's keys fold after 20 s to that key, the rest behind a tap of the guide's key (`modes::Keys`). No card says the same | `signals::words`, `App::print_draw` |
| What a cable, pipe, belt or machine does now, all of them at once | An overlay the player switches on; while it is on a pane names it and says how to turn it off | [`overlays.md`](overlays.md) |
| A big moment, or a list that stays (a lift-off, another world reached, a hull leak) | Its own panel, and then no card about the same | `client::liftoff`, `hud::danger` |

## A card

- **Title:** what is the matter, 32 letters at most. **Below it:** what to do, one line of 60 letters at most.
  Leave the second line out when there is nothing to do.
- No card for what one sees happen, asked for a moment ago, or reads in the pilot's strip (docked, the ship on the ground), and none that comes back every few seconds as a gauge: only what is new and asks for something.
- Plain words, and no number the player cannot act on (no thrust, no tonnes).
- `about` is a word for its subject. A new card about the same replaces the old one, so a held key or a retry never piles cards up.
- `Tone`: `Info`, `Good`, `Care` (refused, or something needs you), `Bad` (danger). Danger stays longest.
- What a card said no longer holds and one sees so (the trip called off): `Notice::over` takes it off, no second card says it.
- At most three show at once. All of them can be read back in the opened chat (T).
- A card shows four lines of 33 letters below its title, and cuts the rest: name two things of a long list, and how many more.
- Cards and chat stand over what is told in the middle (linking a switch, a blueprint in hand, the mirror) where the screen is too narrow for both.

## A new system ships with

1. A reason from `Why` for every way its machine can stand still, or a new one with its words in `Why::needs`.
2. A journal page (or its things on a page there is), and a guide if it is built from several blocks.
3. No line of its own in the chat.
