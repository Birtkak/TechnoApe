# The dev telescope (design, waiting for the developer's call)

bugs/2026-11-29_15-30-09: "a dev telescope which can zoom in as much as you want; zoomed deep enough on any place you
see its live things, so it actually loads what is there". Not built: it waits for lane 3's stream work to merge
(the far loading below is the stream's), and for the three calls at the end.

## What it does

A creative or spectator key (a free one, say Z) brings the telescope up: the view narrows, the wheel zooms in and out
(each notch about 1.25 times), a reticle and a line show the zoom, the distance to what the middle looks at and
where that is (the F3 place line). Zoom has no top: past what narrowing the view can do it goes on by moving the
eye along the line of sight (below). Esc or the key again puts it down, the zoom kept for next time.

## How the zoom works

Two ranges, joined so a wheel notch always feels the same:

1. **Narrowing (1x to about 200x).** The field of view is the normal one over the zoom. The camera stays at the eye,
   so hills in between still hide what is behind them, as a real telescope sees. The world's LOD is chosen by
   *angular* size, not distance: the stream splits a chunk when the camera is nearer than k chunk edges, so with a
   zoom Z the distance it measures is divided by Z (one number into `View`; the frustum is already the narrow one).
   The land at the middle of the view then loads as fine as if the eye stood Z times nearer.
2. **Moving in (past about 200x).** Narrower still, f32 depth and pixel steps start to shake, so the view stays at
   200x and the drawing eye moves along the line of sight instead, to where it would stand at that zoom (a distance of
   the hit point over Z/200). The player does not move; only the camera does, as F5's third-person camera does. With
   no top, a deep zoom ends a few metres from one block, an ant on it seen whole.

The point zoomed on is fixed when the zoom starts (the hit of the middle of the view, any distance, on any body: the
sky's bodies included, so Luna from Terra works), so moving the mouse pans around it at the zoom's speed.

## Loading what is there

- **The ground.** Land is made from the seed and the bake on the client already: the narrowed LOD (1) and the moved
  eye (2) make the stream ask for the fine chunks there, as a teleport would. The player's own surroundings stay
  loaded (a second focus the stream keeps, not evicted while the telescope is up), so putting it down is instant.
- **Live things.** The server sends a client what is near *it*: animals, other players, bodies and events within
  `net::SEE` (80 m), water within `WATER_RANGE` (256 m); block edits already go to every client. A new message
  `ToServer::Watch { at: Option<[f64; 3]> }` gives the server a second centre for that client while the zoomed view's
  ground is under about 200 m across; each of those "near" tests becomes "near the player or near its watch point".
  Animals asleep there wake as for a player (the server's `awake` by distance), so the herd seen is the live herd.
  Watch is creative and spectator only (it would be a spy glass in survival).

## What it costs (estimates, to measure once built, principle 14)

- **Client:** while the telescope is up, a second set of chunks: about what a teleport loads (the near field,
  some 100 to 300 MB of VRAM at default settings) plus the meshing of it (one to three seconds of the workers, as a
  teleport's). The frame draws one view, not two, so frame time stays as now; the player's own set is only kept.
- **Server:** one more centre per watching client in the per-client near tests (animals, movers, events, water
  tiles): at most twice what that client costs now; the animals woken there tick as if a player stood there.
- **Wire:** the movers, animals and water near the watch point, as a second player there would get.

## Calls for the developer

1. **Optics:** narrowing first, then moving the eye along the line (above)? Or always the moving eye (simpler: one
   camera, no LOD change, but it passes through hills between, so it sees what a real telescope could not)?
2. **The key and who has it:** a dev key in creative and spectator only (proposed), or an item, a craftable
   telescope in survival later (then without the live watch point, or with it only within some range)?
3. **When live things load:** under about 200 m of ground across the view (proposed), or only on a click
   ("look here")?
