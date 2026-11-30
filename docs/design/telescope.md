# The dev telescope (design; the developer's calls taken 2026-11-30, waiting for lane 3's stream merge)

bugs/2026-11-29_15-30-09: "a dev telescope which can zoom in as much as you want; zoomed deep enough on any place you
see its live things, so it actually loads what is there". Built 2026-11-30 as below (`play::Scope`, `ToServer::Watch`);
the decision entry is in multiplayer-saves-and-data.md. Not built from this page: Esc putting it down (Z does), the
place line (the line over the hotbar gives zoom and distance), the player's own chunks pinned while it is up (so it
is a spectator's, or creative's only while flying), water tiles near the watch point, and a point on a body in the
sky (Luna from Terra: land within 2 km only). The point is kept at its distance as the view pans or the player
moves, so it can slide off the land; Z twice aims again.

## The developer's calls (2026-11-30)

1. **Optics: the eye moves along the line of sight.** One camera, no change to the LOD rules: zooming moves the drawing
   eye towards what the middle of the view looks at, so it passes through hills between (it sees what a real
   telescope could not; fine for a dev tool).
2. **A dev key now, in creative and spectator only;** a craftable telescope in survival later (then with its own
   limits, decided when it is made).
3. **Live things load by themselves** once the view is near enough (below), no click.

## What it does

A creative or spectator key (a free one, say Z) brings the telescope up: a reticle, and a line with the zoom, the
distance to what the middle looks at and where that is (the F3 place line). The wheel zooms in and out, each notch
about 1.25 times. Zoom has no top. Mouse movement pans around the point zoomed on. Esc or the key again puts it down,
the zoom kept for next time.

## How the zoom works

When the telescope comes up, the point zoomed on is fixed: the open cell before the land the middle of the view meets, within 2 km (built: land only;
a body in the sky, Luna from Terra, is for later). At zoom Z the drawing eye stands on the line from the
player's eye to that point, at the point's distance over Z, with the normal field of view; the player does not move,
only the camera does, as F5's third-person camera does. So a deep zoom ends a few metres from one block, an ant on it
seen whole, and the stream's LOD, which goes by the camera's distance, chooses the fine chunks there by itself.

## Loading what is there

- **The ground.** Land is made from the seed and the bake on the client already: the moved eye makes the stream ask
  for the fine chunks there, as a teleport would. The player's own surroundings stay
  loaded (a second focus the stream keeps, not evicted while the telescope is up), so putting it down is instant.
- **Live things.** The server sends a client what is near *it*: animals, other players, bodies and events within
  `net::SEE` (80 m), water within `WATER_RANGE` (256 m); block edits already go to every client. A new message
  `ToServer::Watch { at: Option<[f64; 3]> }` gives the server a second centre for that client while the zoomed view's
  ground is under about 200 m across; each of those "near" tests becomes "near the player or near its watch point".
  Animals asleep there wake as for a player (the server's `awake` by distance), so the herd seen is the live herd.
  It is sent by itself (call 3) and is creative and spectator only (it would be a spy glass in survival).

## What it costs (estimates, to measure once built, principle 14)

- **Client:** while the telescope is up, a second set of chunks: about what a teleport loads (the near field,
  some 100 to 300 MB of VRAM at default settings) plus the meshing of it (one to three seconds of the workers, as a
  teleport's). The frame draws one view, not two, so frame time stays as now; the player's own set is only kept.
- **Server:** one more centre per watching client in the per-client near tests (animals, movers, events, water
  tiles): at most twice what that client costs now; the animals woken there tick as if a player stood there.
- **Wire:** the movers, animals and water near the watch point, as a second player there would get.
