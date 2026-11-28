# Where the eye looks: a baseline for the HUD and the menus

Research for the UI round of 2026-11-28 (ADR 0273). What is known about how players find information on a game's
screen, and what follows from it for TechnoApe.

## What the studies say

- **The centre holds the gaze.** In first-person games, players look at the middle of the screen, around the
  crosshair, nearly all the time. Anything at the edges is seen from the corner of the eye, if at all (Kenny et al.,
  eye tracking in FPS play; Penn State study at core.ac.uk).
- **The periphery needs size, contrast and motion.** Side vision is poor at detail and good at change. A HUD element
  off-centre must be big, bold and high-contrast, and it should change (flash, move, change colour) when it needs the
  player. Crowding it hurts (Game Developer, "Perceiving without looking").
- **Layout shapes the experience.** Where a HUD puts its parts, and how many there are, changes both performance and
  immersion (Caroux and Isbister, "Influence of head-up displays' characteristics on user experience in video games",
  hal-01455547).
- **Preattentive cues.** Colour, size, orientation and motion are seen before the eye searches; shape mostly is not
  (Healey and Enns, arxiv 1211.6711, with the caveat in arxiv 2601.20080 that this holds only for simple displays).
  So colour is the cheapest way to say "this value is bad" or "this is winter".
- **Grouping.** Things close together, or inside one border, are read as one group (Gestalt proximity and common
  region). One glass panel per meaning, not one per number.
- **Fitts's law and Hick-Hyman law.** A target is quicker to hit the bigger and nearer it is, and a choice is slower
  the more options there are. Big buttons and short lists.
- **Text size.** Xbox Accessibility Guideline 101: 26 px at 1080p as the console floor for body text. Handheld:
  at least 14 px, 18 px recommended. IGDA GASIG: 32 px for TV distance. A PC monitor sits closer, so smaller is fine,
  but text under about 16 px at 1080p is hard to read.
- **UI sound.** Its main job is feedback: it says the input was taken. Press, release and cancel sounds; a bright
  sound for success and a dull one for failure; quiet, short and consistent, never masking the world (Audiokinetic's
  UI sound series, parts 1 and 2).
- **Diegetic UI is a trade.** Removing the HUD can raise immersion, more so for experienced players (Iacovides et al.,
  "Removing the HUD", oro.open.ac.uk/46759). But a York University study (GEM 2015) found HUD ammo counters less
  disruptive than diegetic ones, and a 2025 VR study (doras.dcu.ie/32086) found diegetic designs can cost
  usability. Diegetic is best for slow, ambient information. Fast, critical numbers should stay readable.

## What we took from it

- Small text at whole font pixels (2 px a font pixel, `hud::SMALL`): crisper, and about 16 px tall at 1080p.
- An Auto interface scale that keeps the font's pixels whole (1080p 100 %, 1440p 150 %, 4K 200 %), as Minecraft's GUI
  scale does.
- Colour carries meaning where it is read at a glance: temperature cold-blue to hot-red, the season in its own colour,
  a furnace's heat as glowing metal, a tool's wear green to red, a furnace's state green (working) or red (too cold).
- Sounds for every inventory action: hover, lift, set down, open, close, and a tick for the viewer's buttons.
- Words that say what they mean: "Late autumn" rather than "autumn", "Tropics, no seasons" rather than "no season",
  "Uses left: 34 / 40", "Needs a workbench".

## Not done (ideas)

- Peripheral warnings that move or pulse (low health, thirst) instead of only changing colour.
- Diegetic parts for slow information: see the closing message of the round (season seen in the trees, a held
  compass, a journal for recipes).
