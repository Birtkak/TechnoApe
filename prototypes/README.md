# Prototypes

Throwaway spikes: each folder's README states its question and the measured answer. Their code was removed on
2026-12-20 (commit 256c8f48); a README's run commands refer to it, and `git show 256c8f48^:prototypes/<name>` brings it back.

- [`air`](air/README.md): Air grid spike: Terra's air (ADR 0010, `docs/design/air.md`, worldgen plan W3)
- [`block-look`](block-look/README.md): Block look spike
- [`deep-shells`](deep-shells/README.md): Deep shells: can blocks stay near 1 m all the way to the centre?
- [`effects`](effects/README.md): Effects spike (ADR 0031)
- [`fall-band`](fall-band/README.md): Fall band spike: a river waterfall as a band of stored water
- [`far-colour`](far-colour/README.md): Far colour spike: what speckles a far forest, and does averaging cure it
- [`fine-cells`](fine-cells/README.md): Fine cells spike (ADR 0078 and 0079; fine cells were dropped, ADR 0303)
- [`globe-map`](globe-map/README.md): Globe map spike (W2b, ADR 0077)
- [`greedy-sphere`](greedy-sphere/README.md): Greedy quads on the sphere (ADR 0025, package I)
- [`ground-water`](ground-water/README.md): Ground-water spike: a water table held by a formula, counted when touched
- [`lighting`](lighting/README.md): Lighting spike: hardware ray queries on the planet's terrain
- [`liquids`](liquids/README.md): Water spike: which liquid model carries the whole game
- [`near-gas`](near-gas/README.md): Near-gas spike: gas near players, conserving with the 128 m air cells, and fire as a reaction
- [`pipe-links`](pipe-links/README.md): pipe-links: what does a pipe network cost on the water's own scheme?
- [`rigid-bodies`](rigid-bodies/README.md): Rigid bodies of blocks: our own solver (ADR 0226)
- [`river-reach`](river-reach/README.md): River reach spike: a reach at rest is generated, a touched one is live
- [`see-through`](see-through/README.md): Spike: see-through leaves and still box models (2026-11-12)
- [`sphere-grid`](sphere-grid/README.md): Sphere grid spike: which grid wraps a small planet of 0.5 m blocks
- [`square-blocks`](square-blocks/README.md): Square blocks: is there a cube-sphere grid without the stretch?
- [`tide-force`](tide-force/README.md): Tide-force spike: derived tides, and the tide as a head term on the water's links (built, then removed: no tides)
- [`tides`](tides/README.md): Tides spike: a sea level that moves with Luna (built, then removed: no tides)
- [`water-cycle`](water-cycle/README.md): Water cycle spike (ADR 0236 stage 3, first part)
- [`water-phases`](water-phases/README.md): Water-phases spike: ice, water and vapour as one ledger, moved by heat
- [`water-tiles`](water-tiles/README.md): Water on flat tiles: 1.3 times as fast, not worth moving to
- [`wire-rings`](wire-rings/README.md): wire-rings: what do rings in a wire network cost to solve?
- [`wire-tree`](wire-tree/README.md): wire-tree: what does one wire network cost to solve?
- [`world-bake`](world-bake/README.md): World bake spike: the land of Terra (worldgen W1)
