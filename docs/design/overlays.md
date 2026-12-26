# Overlays: what you choose to see over the world

**Status:** in the game. Decision: "Overlays: chosen on a page, on until switched off" in
[`../decisions/player-and-feel.md`](../decisions/player-and-feel.md).

F7 (or Esc, Overlays) opens a page with a row for each overlay. Switch on what you want and close it: it stays drawn over the world while you
walk and build, several at once if you like, until you switch it off there.

| Overlay | What it draws | Who works it out |
|---|---|---|
| Power | Cables, pole lines and wired belts by how near their limit they are, machines by whether they get their power, what makes it, batteries by how full. Look at a cable, or a machine that uses or makes power: the pane says what its network makes, uses and has stored | The server |
| Turning shafts | What turns, what drives it, machines turned too slowly | The server |
| Pipes | What is in each pipe and tank, in the liquid's own colour, how full a tank is, and pipes about to burst | The server |
| Belts | An arrow the way each belt runs: moving, standing full, without power, empty | The server |
| Machines | Each machine by its signal light | The client, from the lights it is told of anyway |
| Gases | The gases in the air round you, and how much of each where you look | The client, from the gas it is told of anyway |
| Heat | Air that is warm, hot (35 °C) or dangerous (60 °C) | The client, from the warm air it is told of anyway |

## Rules

- **An overlay that is on says so.** A pane at the left names each one, says what its colours mean, and ends with the key that changes it or turns it
  off. A player who switched one on by accident can read what it is and how to be rid of it. The pane hides only behind a menu, the opened chat and F3, and gives up the
  colours of the later overlays, never their names, where the cards need the room.
- **A colour means one thing on all of them** (`engine::overlay::Tone`): green is well, amber needs a look, red needs you (and it beats), light blue
  gives, dark blue stores, grey is idle or empty. Gases and liquids have their own colours.
- **Seen through walls, but fainter there,** so a cable in a floor is found, and what is in front still reads as in front.
- They last for the visit: nothing is on when the game starts.

## What it costs

- The server looks at one player's marks once a second, only for a player who asked, within 48 m, 6,000 marks at most (the nearest), and sends only
  what changed. A level has eight steps, so a steady factory is told of once.
- The client keeps each cell's boxes at a place of their own in one buffer, makes changed cells anew for a millisecond a frame at most, and writes only those. Numbers:
  [`../perf-debt.md`](../perf-debt.md).

## A new one

1. A `Layer` in `engine::overlay` (`asked` when the server must say it), its marks in `server::overlay`, its shape in `client::overlays::shape`.
2. Its name, line and colours in `client::overlays` (`named`, `legend`): plain words, checked to fit by a test.
3. A row in the table above.
