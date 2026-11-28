# Index of decisions

Every number 0001-0167 once. A code comment's "ADR NNNN" is resolved here: the topic document (and
heading) that carries what holds today, and the state. The numbered files are the record, in
`archive/`. New entries take the next number (see CLAUDE.md, principle 2) and get their line here.

States: `in force`; `amended by NNNN` (the topic document states the current form); `replaced by NNNN`;
`history only` (a measurement or a round, no standing decision).

| No. | Title | Where it stands | State |
|---|---|---|---|
| 0001 | Planets first: small spherical worlds of 0.5 m blocks | [vision-and-scope.md](vision-and-scope.md) - The developer's calls | amended by 0033 |
| 0002 | Our own engine in Rust + wgpu, and what it does differently | [vision-and-scope.md](vision-and-scope.md) - Engine and code | amended by 0033 |
| 0003 | The planet grid is an equi-angular cube-sphere; its seams are part of the world | [grid-and-planets.md](grid-and-planets.md) - The grid | amended by 0131 |
| 0004 | The dev PC is the reference machine; the frame budget and how it is measured | [process-gate-and-performance.md](process-gate-and-performance.md) - Reference machine and budget | in force |
| 0005 | Windows client, Linux server on the home server, automatic updates | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Platforms, hosting and the home server | amended by 0130 |
| 0006 | Client and server split: one server crate, channels as the wire | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Client and server split | in force |
| 0007 | Player movement: shared fixed-step physics, server-authoritative | [player-and-feel.md](player-and-feel.md) - Movement | amended by 0132 |
| 0008 | Game feel and planet rules: brush tools, harsh survival, megaprojects | [vision-and-scope.md](vision-and-scope.md) - Planet rules | amended by 0017 |
| 0009 | Progression spine: an ape, a steam starter, electricity in tiers, free-form megaprojects | [vision-and-scope.md](vision-and-scope.md) - Ages and progression | amended by 0137 |
| 0010 | The planet's air: water cycle, weather, pollution and radiation | [vision-and-scope.md](vision-and-scope.md) - The planet's air | in force |
| 0011 | Test harness I: soak, state hash, flight recorder, one gate | [process-gate-and-performance.md](process-gate-and-performance.md) - Test harness and the gate | in force |
| 0012 | Cheap speed levers: a column cache, Fx for edits, mimalloc, low-priority workers | [process-gate-and-performance.md](process-gate-and-performance.md) - Speed rules that hold | in force |
| 0013 | The block registry: one TOML data file, built into the binary | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Block registry and ids | amended by 0062 |
| 0014 | Edits as boxes, whole or nothing; survival counts blocks on the server | [mining-and-digging.md](mining-and-digging.md) - Edit shapes | amended by 0074 |
| 0015 | Edit prediction: show at once, put back what the server did not confirm | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Edit prediction | in force |
| 0016 | Saves: only what differs from the seed, written whole, renamed into place | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Saves | in force |
| 0017 | Mining and building like Lay of the Land: shape tools, world physics, blueprints | [player-and-feel.md](player-and-feel.md) - Building like Lay of the Land | amended by 0024 |
| 0018 | Test harness II: viewpoints by number, a crack detector, the feel report | [process-gate-and-performance.md](process-gate-and-performance.md) - Test harness and the gate | in force |
| 0019 | Input steps and reconciliation | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Input steps and reconciliation | in force |
| 0020 | Water: shallow water on column gaps, a counted sea, tiles to the clients | [sky-weather-and-water.md](sky-weather-and-water.md) - The water's simulation (`crates/engine/src/liquid.rs`) | amended by 0067 |
| 0021 | A continental planet; 4 km standard, 8 km huge | [grid-and-planets.md](grid-and-planets.md) - Planets and their sizes | amended by 0033, 0265 |
| 0022 | Ray-traced light, and a sky that moves: spin, orbits, eclipses | [rendering-and-lighting.md](rendering-and-lighting.md) - The ray-traced light | amended by 0041 |
| 0023 | Chat, commands, the F3 overlay and bug reports | [player-and-feel.md](player-and-feel.md) - Chat, commands and the debug UI | amended by 0073 |
| 0024 | Gravity from every body, and the player's own orientation | [grid-and-planets.md](grid-and-planets.md) - The player's own orientation | amended by 0132 |
| 0025 | The optimisation pass before world generation | [process-gate-and-performance.md](process-gate-and-performance.md) - The speed guard | amended by 0096 |
| 0026 | Terra and Luna, simulated once when the world is made | [grid-and-planets.md](grid-and-planets.md) - Bodies are simulated once (the direction) | in force |
| 0027 | Luna at 1 km, learning by doing, hostile creatures, made things at the corners | [grid-and-planets.md](grid-and-planets.md) - The developer's calls | amended by 0041 |
| 0028 | Settings as rows of data, key bindings, a frame cap | [player-and-feel.md](player-and-feel.md) - Settings pages and key bindings | in force |
| 0029 | (number never used; no file) | - | - |
| 0030 | Latitude and longitude, a compass, waypoints; one look for the HUD | [player-and-feel.md](player-and-feel.md) - Navigation and the HUD's look | in force |
| 0031 | One effects system: particles and motion | [effects-and-sound.md](effects-and-sound.md) - Particle effects (`crates/client/src/fx.rs`, `data/effects.toml`) | amended by 0050 |
| 0032 | Sound: rows of data and our own mixer | [effects-and-sound.md](effects-and-sound.md) - Sound: rows and our own mixer (`crates/client/src/audio.rs`) | in force |
| 0033 | Blocks of 1 m | [grid-and-planets.md](grid-and-planets.md) - The grid | in force |
| 0034 | Survival dig time, as in Minecraft | [mining-and-digging.md](mining-and-digging.md) - Survival dig time and the hold | amended by 0110 |
| 0035 | (number never used; no file) | - | - |
| 0036 | The keys page's groups and search, waypoint pages, the playtest menu, /place | [player-and-feel.md](player-and-feel.md) - The playtest menu (F10) | in force |
| 0037 | Gravity by size, rare blood moons, and a batch of play-test fixes | [grid-and-planets.md](grid-and-planets.md) - Gravity | amended by 0041 |
| 0038 | Three seams: the window between worlds, the ground in fast flight, the far planet's band | [streaming-and-meshing.md](streaming-and-meshing.md) - The LOD walk and the cover | amended by 0073 |
| 0039 | Block patterns with parts | [items-and-crafting.md](items-and-crafting.md) - Block patterns with parts [0039] | amended by 0045 |
| 0040 | Health, hunger, impact and death | [player-and-feel.md](player-and-feel.md) - Health, hunger and impact | amended by 0132, 0210 |
| 0041 | The evening play-test batch of 2026-11-11 | [player-and-feel.md](player-and-feel.md) - Play-test fixes of 2026-11-11 evening (mixed batch) | amended by 0132 |
| 0042 | Terra's climate from the air grid, and fifteen biomes | [bake-and-landforms.md](bake-and-landforms.md) - The air grid and the climate | amended by 0060 |
| 0043 | The bake in the engine: Terra's map, biome ground and still plants | [bake-and-landforms.md](bake-and-landforms.md) - The bake in the engine | amended by 0058 |
| 0044 | The Studio: our own art tool, and hand-made looks | [studio-and-art.md](studio-and-art.md) - The developer's calls | in force |
| 0045 | Block textures from PNG files | [studio-and-art.md](studio-and-art.md) - Textures: PNG files and the Textures page | in force |
| 0046 | The Studio's program and its interface library | [studio-and-art.md](studio-and-art.md) - Program, libraries and headless runs | amended by 0155 |
| 0047 | Nine slots and packs, death drops a pile, a night that hurts, a journal per ape / Voxel models in the game (two files) | [player-and-feel.md](player-and-feel.md) - The developer's calls; [studio-and-art.md](studio-and-art.md) - Voxel models and the model file | in force; in force |
| 0048 | Sound bases and chains | [effects-and-sound.md](effects-and-sound.md) - Sound bases and chains (`crates/client/src/audio/chain.rs`) | in force |
| 0049 | The game's renderer in the Studio | [studio-and-art.md](studio-and-art.md) - The game's renderer in the Studio | in force |
| 0050 | The effects grow, and a model's states | [effects-and-sound.md](effects-and-sound.md) - Model states (`crates/engine/src/models.rs`, `crates/client/src/models.rs`) | in force |
| 0051 | The Studio's Sounds and Effects pages | [effects-and-sound.md](effects-and-sound.md) - The Studio's Sounds and Effects pages (`crates/studio`) | in force |
| 0052 | Structures and grown flora | [plants-and-creatures.md](plants-and-creatures.md) - Structure files and grown flora | amended by 0133 |
| 0053 | Creatures and the walk rig | [plants-and-creatures.md](plants-and-creatures.md) - Creature rows and the walk rig | in force |
| 0054 | Cave reverb from rays at the head | [effects-and-sound.md](effects-and-sound.md) - Cave reverb (`crates/client/src/audio.rs`) | in force |
| 0055 | Terra's axial tilt, the seasons and the air's temperature in F3 | [bodies-and-orbits.md](bodies-and-orbits.md) - Axial tilt and seasons | amended by 0060 |
| 0056 | River lines and beds in the bake | [bake-and-landforms.md](bake-and-landforms.md) - Rivers and lakes | amended by 0059 |
| 0057 | Bake and download progress on the title screen | [bake-and-landforms.md](bake-and-landforms.md) - Bake progress on the title screen | in force |
| 0058 | Ground detail by slope, biome and height | [bake-and-landforms.md](bake-and-landforms.md) - Ground detail by slope | in force |
| 0059 | Rivers and lakes hold water | [bake-and-landforms.md](bake-and-landforms.md) - Rivers and lakes | in force |
| 0060 | The live air grid, and the bake's climate over a year with seasons | [bake-and-landforms.md](bake-and-landforms.md) - The air grid and the climate | in force |
| 0061 | Seasonal looks: four rows a block, mixed in the shader | [sky-weather-and-water.md](sky-weather-and-water.md) - Seasonal looks | in force |
| 0062 | 16-bit block ids, and one generated block for every reader | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Block registry and ids | in force |
| 0063 | Rock, caves by rock, ore bodies and the ore ledger | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Ore bodies | amended by 0166 |
| 0064 | The Studio's Textures page made plain: the block in view, patterns first, variants that explain themselves | [studio-and-art.md](studio-and-art.md) - Textures: PNG files and the Textures page | in force |
| 0065 | The Studio's model view: where am I, where does the click land | [studio-and-art.md](studio-and-art.md) - The Models page | amended by 0135 |
| 0066 | Sounds from outside files in the Studio | [effects-and-sound.md](effects-and-sound.md) - Sound import in the Studio (`crates/studio`) | in force |
| 0067 | Tides: a sea level that follows Luna | [bodies-and-orbits.md](bodies-and-orbits.md) - Tides | amended by 0236 stage 2 (derived in every world, a force in stored water) |
| 0068 | See-through leaves take light through a candidate loop; still box models are 8-byte quads in the chunk mesh | [rendering-and-lighting.md](rendering-and-lighting.md) - Cutout blocks (leaves, shrub, reed) [0068, 0069, 0088] | amended by 0069 |
| 0069 | Cutout blocks: see-through leaves, shrub and reed, a Leaves setting, light through the holes | [rendering-and-lighting.md](rendering-and-lighting.md) - Cutout blocks (leaves, shrub, reed) [0068, 0069, 0088] | amended by 0088 |
| 0070 | Luna's bake | [bake-and-landforms.md](bake-and-landforms.md) - Luna's bake | amended by 0165 |
| 0071 | The water's look: clear, traced, on the pixel grid; and blocks set into water | [sky-weather-and-water.md](sky-weather-and-water.md) - The water's look (`fs_water`, `shader_water.wgsl`, post.wgsl) | in force |
| 0072 | The light and sky bug round (2026-11-12) | [rendering-and-lighting.md](rendering-and-lighting.md) - Block light | amended by 0108 |
| 0073 | Streaming, LOD and interface bugs: 10 km/s flight, coarse cover, one window, still outline | [streaming-and-meshing.md](streaming-and-meshing.md) - One window, loading screen | in force |
| 0074 | Items, slots and piles | [items-and-crafting.md](items-and-crafting.md) - Items, slots and piles [0074] | amended by 0093 |
| 0075 | The inventory screens | [items-and-crafting.md](items-and-crafting.md) - The inventory screens [0075] | amended by 0113 |
| 0076 | The weather made visible: clouds, rain, wind, storms, snow | [sky-weather-and-water.md](sky-weather-and-water.md) - Clouds (`clouds.wgsl`, post.wgsl) | amended by 0105 |
| 0077 | The globe map | [sky-weather-and-water.md](sky-weather-and-water.md) - The globe map (`crates/client/src/globe.rs`) [0077] | in force |
| 0078 | Fine cells: where they live, and the dig's chips on their lattice | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Fine cells | in force |
| 0079 | Loose blocks fall and slide; collapse designed | [mining-and-digging.md](mining-and-digging.md) - Loose blocks fall | amended by 0106 |
| 0080 | The palette grows where you paint; recovery on the Models and Sounds pages | [studio-and-art.md](studio-and-art.md) - Palette | in force |
| 0081 | Glass, and models of painted boxes | [rendering-and-lighting.md](rendering-and-lighting.md) - Glass [0081] | in force |
| 0082 | Clutter and pick-ups: computed from the seed, only what was taken is kept | [mining-and-digging.md](mining-and-digging.md) - Clutter and pick-ups | amended by 0144 |
| 0083 | Peaceful animals in the world | [plants-and-creatures.md](plants-and-creatures.md) - Peaceful animals in the world | amended by 0134 |
| 0084 | Every block painted: calm, readable textures from a script | [studio-and-art.md](studio-and-art.md) - Painted block textures (the generator) | in force |
| 0085 | Lamps side by side glow as one surface | [rendering-and-lighting.md](rendering-and-lighting.md) - Block light | in force |
| 0086 | Beds under water: sand, clay, gravel, stone and dirt by what the bake knows | [sky-weather-and-water.md](sky-weather-and-water.md) - Beds under water (`Body::bed`, engine `world.rs`) | in force |
| 0087 | Mining: read the rock, clear the rubble | [mining-and-digging.md](mining-and-digging.md) - The developer's calls | in force |
| 0088 | Fast leaves with open holes | [rendering-and-lighting.md](rendering-and-lighting.md) - Cutout blocks (leaves, shrub, reed) [0068, 0069, 0088] | in force |
| 0089 | Flora: fluffy crowns, plants of planes, more trees | [plants-and-creatures.md](plants-and-creatures.md) - The developer's calls | in force |
| 0090 | Fluffy crowns, twigs from the wood, leaves in the wind | [plants-and-creatures.md](plants-and-creatures.md) - Crowns: fluff, twigs, sway, light | amended by 0099 |
| 0091 | Plants of crossed painted planes | [plants-and-creatures.md](plants-and-creatures.md) - Small plants | amended by 0099 |
| 0092 | Trees with branches, tiers, sizes and more species | [plants-and-creatures.md](plants-and-creatures.md) - Trees of the planet | amended by 0100 |
| 0093 | Mining (a): rock digs into rubble, small stacks | [mining-and-digging.md](mining-and-digging.md) - Rubble | in force |
| 0094 | Mining (b): cracks in the rock and the drop along them | [mining-and-digging.md](mining-and-digging.md) - Cracks and the drop along them | its look replaced by 0233 |
| 0095 | The changed rock around ore bodies | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Alteration halos | in force |
| 0096 | Features first, speed in batches; sharing the PC | [process-gate-and-performance.md](process-gate-and-performance.md) - Sharing the PC | in force |
| 0097 | Flint: on the ground by water and limestone, and inside gravel | [mining-and-digging.md](mining-and-digging.md) - Flint | in force |
| 0098 | Sky, shadow and hand fixes | [rendering-and-lighting.md](rendering-and-lighting.md) - Sky, shadow and hand fixes [0098] | amended by 0105 |
| 0099 | Flora look fixes: crowns' fluff as cards over the faces, bigger clutter, taller grass | [plants-and-creatures.md](plants-and-creatures.md) - Crowns: fluff, twigs, sway, light | in force |
| 0100 | Forest in the far chunks, trees over the face seams, animals clear of trees | [streaming-and-meshing.md](streaming-and-meshing.md) - Far chunks: forest, seams | in force |
| 0101 | Powders: a calmer slide, slopes drawn on their tops, blocks that glide | [mining-and-digging.md](mining-and-digging.md) - Dormant: slopes, slides, glides (behind `fall::SLOPES_AND_SLIDES`) | amended by 0106 |
| 0102 | Optimisation batch: CPU | [process-gate-and-performance.md](process-gate-and-performance.md) - Speed rules that hold | history only |
| 0103 | Optimisation batch: the G-buffer pass | [process-gate-and-performance.md](process-gate-and-performance.md) - Speed rules that hold | in force |
| 0104 | Rays and clouds: the bounce skips the plants, open sky skips the cloud cells | [process-gate-and-performance.md](process-gate-and-performance.md) - Speed rules that hold | in force |
| 0105 | Taller mountains, clouds at 250 m | [bake-and-landforms.md](bake-and-landforms.md) - Taller mountains and the landform principle | in force |
| 0106 | Powders only fall: ADR 0101's slopes, slides and glides switched off | [mining-and-digging.md](mining-and-digging.md) - Loose blocks fall | in force |
| 0107 | Polar ice caps: a colder count for ice toward the poles, sea and lake ice as a sheet | [bake-and-landforms.md](bake-and-landforms.md) - Polar ice caps | in force |
| 0108 | Light snapped to texels, rain only under the clouds, fairer clouds | [sky-weather-and-water.md](sky-weather-and-water.md) - Light snapped to texels [0108] | in force |
| 0109 | Builds seen from afar | [streaming-and-meshing.md](streaming-and-meshing.md) - Builds seen from afar | in force |
| 0110 | The first tools: flint knapped into a hand axe | [items-and-crafting.md](items-and-crafting.md) - Tools and knapping [0110] | in force |
| 0111 | Optimisation batch: the orbit spike, the walk at detail 8, the forest at 2560 x 1440 | [process-gate-and-performance.md](process-gate-and-performance.md) - Speed rules that hold | in force |
| 0112 | Mining (c): undercut and drop | [mining-and-digging.md](mining-and-digging.md) - Undercut and drop | in force |
| 0113 | The inventory's look: one window, the ape, pictures of things | [items-and-crafting.md](items-and-crafting.md) - The look of the inventory [0113] | amended by 0114 |
| 0114 | Dropped items drawn as their models; painted boxes on the instance path; an item's size | [items-and-crafting.md](items-and-crafting.md) - Dropped items and the model in hand [0114] | in force |
| 0115 | The bare hand: the ape's own arm in hand, and one swing for everything held | [items-and-crafting.md](items-and-crafting.md) - The bare hand and the swing [0115] | amended by 0172 |
| 0116 | The ape, the animals, the furnace and the leaf as painted boxes | [studio-and-art.md](studio-and-art.md) - Painted figures | in force |
| 0117 | The torch, and the light a held lit item gives | [rendering-and-lighting.md](rendering-and-lighting.md) - Held light and the torch [0117, 0098] | in force |
| 0118 | Sprint, and swimming | [player-and-feel.md](player-and-feel.md) - Sprint | in force |
| 0119 | Body shadows: the players' bodies as shadow proxies in the traced scene | [rendering-and-lighting.md](rendering-and-lighting.md) - Body shadows [0119] | in force |
| 0120 | Optimisation batch: the LOD walk at detail 8, dispatch, the looks in slots, the bots' clock | [process-gate-and-performance.md](process-gate-and-performance.md) - Speed rules that hold | in force |
| 0121 | (number never used; no file) | - | - |
| 0122 | (number never used; no file) | - | - |
| 0123 | (number never used; no file) | - | - |
| 0124 | (number never used; no file) | - | - |
| 0125 | (number never used; no file) | - | - |
| 0126 | (number never used; no file) | - | - |
| 0127 | (number never used; no file) | - | - |
| 0128 | (number never used; no file) | - | - |
| 0129 | (number never used; no file) | - | - |
| 0130 | The home server's container and its web page | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Platforms, hosting and the home server | in force |
| 0131 | The conformal grid, as a trial behind warp= | [grid-and-planets.md](grid-and-planets.md) - The conformal warp | in force |
| 0132 | Terra pulls twice the Earth's | [grid-and-planets.md](grid-and-planets.md) - Gravity | in force |
| 0133 | The Studio catches up: plants, leaves' fluff, painted figures | [studio-and-art.md](studio-and-art.md) - Plants and Maps pages | in force |
| 0134 | Blocks, items and creatures reload in a running game | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Live definitions | in force |
| 0135 | The Studio paints figures on the model, shows fluff live, and says plainly what went wrong | [studio-and-art.md](studio-and-art.md) - The Models page | in force |
| 0136 | No corner landmarks; the story is written down; the docs brought up to date | [vision-and-scope.md](vision-and-scope.md) - Story, lore and docs | in force |
| 0137 | The Steam Age is the first age; three furnaces | [vision-and-scope.md](vision-and-scope.md) - Ages and progression | in force |
| 0138 | Ore samples on the ground and a prospecting strike | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Ore samples and prospecting | in force |
| 0139 | Hand crafting by a recipe list, and the copper tools | [items-and-crafting.md](items-and-crafting.md) - Copper tools [0139] | amended by 0140 |
| 0140 | A crafting grid, a workbench and a recipe viewer | [items-and-crafting.md](items-and-crafting.md) - Crafting grid and workbench [0140] | amended by 0143, 0213 |
| 0141 | The crucible: the first furnace | [items-and-crafting.md](items-and-crafting.md) - The crucible [0141] | amended by 0142 |
| 0142 | Tin and bronze: a furnace's second input | [items-and-crafting.md](items-and-crafting.md) - Tin and bronze [0142] | in force |
| 0143 | Block windows apart from the inventory, the recipe viewer docked right | [items-and-crafting.md](items-and-crafting.md) - The inventory screens [0075] | in force |
| 0144 | Things on the ground are aimed at themselves | [player-and-feel.md](player-and-feel.md) - Aiming at things | in force |
| 0145 | Thirst and drinking (needs step 1) | [player-and-feel.md](player-and-feel.md) - Health, hunger and impact | in force |
| 0146 | Breath (needs step 2) | [player-and-feel.md](player-and-feel.md) - Health, hunger and impact | in force |
| 0147 | Plants are cut by hand and give plant fibre | [items-and-crafting.md](items-and-crafting.md) - Plant fibre [0147] | in force |
| 0148 | What death costs (needs step 3) | [player-and-feel.md](player-and-feel.md) - Death and what it costs | in force |
| 0149 | The event list | [player-and-feel.md](player-and-feel.md) - The journal | in force |
| 0150 | The journal's data, state, message and save (journal step 2) | [player-and-feel.md](player-and-feel.md) - The journal | in force |
| 0151 | The journal's book (journal step 3) | [player-and-feel.md](player-and-feel.md) - The journal | in force |
| 0152 | The deep grid is layered: one grid to the liquid core, plain cubes inside it | [deep-world.md](deep-world.md) - The zones of a planet | in force |
| 0153 | Studio maps: the file, tiling and looping, CPU evaluation | [studio-and-art.md](studio-and-art.md) - Plants and Maps pages | in force |
| 0154 | The mantle: a new world's grid goes down to R/√2 | [deep-world.md](deep-world.md) - The mantle (step 1) | amended by 0160 |
| 0155 | The Studio looks like a modern creative tool | [studio-and-art.md](studio-and-art.md) - Pages and layout | in force |
| 0156 | The metal sea: the liquid outer core under the mantle's floor | [deep-world.md](deep-world.md) - The metal sea (step 2) | in force |
| 0157 | The game reads Studio maps for the plants' wind and the particles' turbulence | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - The game reads Studio maps | in force |
| 0158 | Pressure as a field, and rock and minerals that form by pressure and heat | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Pressure | in force |
| 0159 | Cave kinds by rock and formation: lava tubes and fissures | [caves.md](caves.md) - Lava tubes (basalt; rift and volcanic arc) | amended by 0160 |
| 0160 | A world's generation number; basalt flows on the arcs; round lava tubes; only copper near the spawn | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Generation number | in force |
| 0161 | Dry karst in the basins' limestone (generation 3) | [caves.md](caves.md) - Karst (limestone; the basin; generation 3 on) | in force |
| 0162 | A body's interior from its row | [deep-world.md](deep-world.md) - A body's interior from its row | in force |
| 0163 | Any number of bodies, each posed on its parent | [bodies-and-orbits.md](bodies-and-orbits.md) - The bodies | in force |
| 0164 | The magnetic field as a value of the world, seen as the aurora | [bodies-and-orbits.md](bodies-and-orbits.md) - The magnetic field | in force |
| 0165 | One bake of named stages; Luna's rock field (generation 4) | [bake-and-landforms.md](bake-and-landforms.md) - One bake of named stages | amended by 0167 |
| 0166 | Luna's ore and caves by her rock | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Luna's rock and ore | in force |
| 0167 | The Mars-like planet's baked map (planet-model step 5a) | [bake-and-landforms.md](bake-and-landforms.md) - The Mars-like planet's baked map | in force |
| 0168 | A link's limits and its ping | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - A link's limits and its ping | in force |
| 0169 | The view runs a small planet | [studio-and-art.md](studio-and-art.md) - The view runs a small planet | in force |
| 0170 | Block ids past 255 | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Block ids past 255 | in force |
| 0171 | Tuning by numbers: `tune=` | [studio-and-art.md](studio-and-art.md) - Program, libraries and headless runs | in force |
| 0172 | The swing's numbers in a data file | [items-and-crafting.md](items-and-crafting.md) - The swing's numbers in a data file | in force |
| 0173 | Mars is a body in the world | [bodies-and-orbits.md](bodies-and-orbits.md) - Mars is a body in the world | in force |
| 0174 | A gas giant, and far bodies as points of light | [bodies-and-orbits.md](bodies-and-orbits.md) - A gas giant, and far bodies as points of light | in force |
| 0175 | Sixteen bodies, loaded on approach | [bodies-and-orbits.md](bodies-and-orbits.md) - Sixteen bodies, loaded on approach | in force |
| 0176 | The giant's icy moon | [bodies-and-orbits.md](bodies-and-orbits.md) - The giant's icy moon | in force |
| 0177 | Liquids and gases are one system, and nothing is faked | [sky-weather-and-water.md](sky-weather-and-water.md) - The developer's calls | in force |
| 0178 | Mars turns | [bodies-and-orbits.md](bodies-and-orbits.md) - Mars turns | in force |
| 0179 | Closed floor: layer 0 of a body with no metal sea cannot be dug | [deep-world.md](deep-world.md) - Closed floor | in force |
| 0180 | A stronger constant of gravity; no pull set by hand | [vision-and-scope.md](vision-and-scope.md) - The developer's calls | in force |
| 0181 | Real gravity: one G, Kepler's periods, derived tides (generation 8) | [bodies-and-orbits.md](bodies-and-orbits.md) - Real gravity | in force |
| 0182 | Liquid cores, derived magnetic fields, a deep grid for every body | [vision-and-scope.md](vision-and-scope.md) - The developer's calls | in force |
| 0183 | A bare bones model of the universe: matter changes phase, water first | [vision-and-scope.md](vision-and-scope.md) - The developer's calls | in force |
| 0184 | Every body with blocks gets the deep grid (generation 9) | [deep-world.md](deep-world.md) - Every body gets the deep grid | in force |
| 0185 | A field needs a churning core; Mars's core is liquid | [bodies-and-orbits.md](bodies-and-orbits.md) - A field needs a churning core | in force |
| 0186 | Fluids are rows of data/fluids.toml; lava, one kind a gap, no mixing | [sky-weather-and-water.md](sky-weather-and-water.md) - Fluids are rows; lava, with no mixing | in force |
| 0187 | Weather-driven heat runs at the calendar's pace (about 52x); source heat at real rates | [sky-weather-and-water.md](sky-weather-and-water.md) - Weather-driven heat runs at the calendar's pace | replaced by 0200 |
| 0188 | Volcanoes and vents, fed by the planet's heat | [bake-and-landforms.md](bake-and-landforms.md) - Volcanoes and vents, fed by the planet's heat | in force |
| 0189 | Snow lies in thin layers that build and melt, counted water | [sky-weather-and-water.md](sky-weather-and-water.md) - Snow lies in thin layers that build and melt | in force |
| 0190 | Ground water: a baked table, flooded caves, springs, wells, at the calendar's pace (generation 12, map 10) | [sky-weather-and-water.md](sky-weather-and-water.md) - Ground water: a table, flooded caves, springs | in force |
| 0191 | Gas near the ground as sparse 1 m cells; fire spreads by heat, a minute a block | [sky-weather-and-water.md](sky-weather-and-water.md) - Gas near the ground and fire that spreads | in force |
| 0192 | Volcanoes on Terra's arcs: cone, conduit, chamber, a lake of generated lava (generation 10) | [bake-and-landforms.md](bake-and-landforms.md) - Volcanoes on Terra's arcs | in force |
| 0193 | Lava lights, carries a body by its density, and freezes to basalt at real rates | [sky-weather-and-water.md](sky-weather-and-water.md) - Lava lights, carries a body, and freezes to basalt | in force |
| 0194 | Fluids lie in layers by density (oil on water); lava and water react to basalt and steam | [sky-weather-and-water.md](sky-weather-and-water.md) - Fluids lie in layers by density; lava and water react | in force |
| 0195 | Stored water freezes to ice from the top, ice melts back to its water, water boils by local pressure; the sea stays the formula's | [sky-weather-and-water.md](sky-weather-and-water.md) - Water freezes, melts and boils: one ledger over three phases | in force |
| 0196 | Eruptions: a live chamber fills, bursts its plug and pours counted lava at the rim until its excess is spent | [bake-and-landforms.md](bake-and-landforms.md) - Eruptions: a chamber fills, bursts its plug and pours counted lava | in force; amended by 0236 stage 4 (the melt enters at the conduit's foot, not the lip; bulk 12 MPa, effuse 80) |
| 0197 | The geotherm: rock's heat at depth is a sphere's steady conduction from the province's surface gradient (generation 11) | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - The geotherm: a sphere's steady conduction from the province's gradient | in force |
| 0198 | Lava is drawn as a dark crust broken by glowing cracks, oil as a glossy slick with a film; water unchanged | [sky-weather-and-water.md](sky-weather-and-water.md) - Lava drawn as a cracked crust, oil as a glossy slick with a film | in force |
| 0199 | Felt temperature (air plus lava's radiant heat by rays), degrees on the HUD, the look-at panel names fluids with heat and hardness | [player-and-feel.md](player-and-feel.md) - Felt temperature, and the look-at panel names fluids with heat and hardness | in force |
| 0200 | Heat runs on two constants: every flow at a pace of 6, blocks and fluids store a fiftieth; lava's own cooling at half | [sky-weather-and-water.md](sky-weather-and-water.md) - Heat runs on two constants: a pace of 6 and blocks that store a fiftieth | in force |
| 0201 | The map zooms out to the system (every body, orbits, players), globes with relief, building and digging shown on it | [sky-weather-and-water.md](sky-weather-and-water.md) - The map zooms out to the system; building and digging show on it | in force |
| 0202 | Spectator mode (/playmode spectator), the F3 panel and compass tag, and the playtest menu rebuilt on the orbits' own eclipses and phases | [player-and-feel.md](player-and-feel.md) - Spectator mode, and the playtest menu rebuilt on the orbits' own times | in force |
| 0203 | The conformal grid is the default: world generation 13 carries it, older worlds keep their grid; metres counted in the columns of their place | [grid-and-planets.md](grid-and-planets.md) - The generation carries the grid | in force |
| 0204 | The bake's year on an air grid twice as coarse: world generation 14, map version 11; a new world in a third of the time | [bake-and-landforms.md](bake-and-landforms.md) - The bake's year on an air grid twice as coarse | in force |
| 0205 | Hot ground: from generation 14 no animal is made, stands or walks on a live volcano's crater and bare cone or on lava, one caught there flees or dies; no rain or snow falls onto lava; the view from inside lava | [plants-and-creatures.md](plants-and-creatures.md) - Hot ground | in force |
| 0206 | Clouds at half resolution: the march once per 2 x 2 pixels, laid on the picture by each pixel's own distance; `clouds_res=full` the march per pixel | [sky-weather-and-water.md](sky-weather-and-water.md) - Clouds at half resolution | in force |
| 0207 | Hill country (the shields rise as high as a range, hills 700 m apart, the peaks' stretch from 10 m, the tree line at 150 m) and Mars's shields as lobed domes: world generation 15, Terra's map version 12, Mars's 202 | [bake-and-landforms.md](bake-and-landforms.md) - Hill country, and Mars's shields as domes | in force |
| 0208 | The third-person view on F5: first person, from 4 m behind, from 4 m ahead looking back; the camera stops short of a block, the aim stays the eye's, the player's own figure drawn | [player-and-feel.md](player-and-feel.md) - The third-person view on F5 | amended by 0209 |
| 0209 | The players' looks and figures: twenty apes (four species, five coats) by a hash of the universe's seed and the player's name; the other players drawn, eased between rosters; the figures walk and run | [player-and-feel.md](player-and-feel.md) - The players' looks and figures | amended by 0212 |
| 0210 | Eating: `feeds` on an item's row (berries 2, mushroom 3), the place button with a food in hand eats one (`ToServer::Eat`), empty hunger now kills | [player-and-feel.md](player-and-feel.md) - Eating | in force |
| 0211 | Hurting animals: `health`, `meat`, `bite` on a creature row; the dig button on an animal hits it (`ToServer::Hit`); killed it leaves raw meat; a hurt boar charges and bites; wounds heal in 5 min | [plants-and-creatures.md](plants-and-creatures.md) - Hurting animals | in force |
| 0212 | The players' looks kept by the server and sent (`Looks`), `/look` to choose one; near players sent ten times a second with what they do (`Near`); the figures fly, swim, pitch their heads, swing and hold | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - The players' looks kept by the server, and their figures ten times a second; [player-and-feel.md](player-and-feel.md) - The figures live | in force |
| 0213 | Flint tools, the saw, planks, furniture and doors: the workbench two flint over two logs; hafted flint pick, axe, shovel, knife; a cast copper saw kept in the grid (`keep`) cuts a log into 4 planks; chair, table, door; `opens`/`drops` swing a door | [items-and-crafting.md](items-and-crafting.md) - Flint tools, the saw, planks, furniture and doors | in force |
| 0214 | Pebbles and twigs are pick-ups (a loose stone, a stick): what looks takeable can be taken | [mining-and-digging.md](mining-and-digging.md) - Pebbles and twigs are pick-ups | in force |
| 0215 | The wooden door is one item two blocks high: placed with the cell over it free, swings and digs as one, drops one door; old one-high doors keep working | [items-and-crafting.md](items-and-crafting.md) - The wooden door is one item, two blocks high | in force |
| 0216 | Sitting on a chair: right click sits (server-held seat, low eye, look free), jump or shift stands at the kept stand point | [player-and-feel.md](player-and-feel.md) - Sitting on a chair | in force |
| 0217 | Real buckets: a copper bucket (3 ingots) takes up to a block of water into its payload and pours it back; lava refused by `melts`; survival's V bucket only pours old saves' water | [items-and-crafting.md](items-and-crafting.md) - Real buckets: copper, water only | in force |
| 0218 | The open chat frees the pointer, scrolls, and its x,y,z places go there (`/goto x,y,z`, creative); one command list for /help and completion; creative's held hands repeat 4 a second | [player-and-feel.md](player-and-feel.md) - The open chat scrolls and goes to places; one command list; creative's held hands | in force |
| 0219 | Creative's item viewer docked at the right as survival's recipe viewer; the viewer's list fills the screen's height | [items-and-crafting.md](items-and-crafting.md) - Creative's item viewer, a long list | in force |
| 0220 | An eruption is an event: lava at 20 m3/s from a flank vent 8 m under the lip, `Event::Erupt` each second, ash plume, lava fountain, glow and rumble | [bake-and-landforms.md](bake-and-landforms.md) - An eruption is an event: 20 m3/s, ash, a fountain, glow and a rumble | in force; amended by 0236 stage 4 (no flank vent: the lake spills over its lip; 80 m3/s) |
| 0221 | The gentle rise: 0.6 of the extra peak height as a broad swell (1200 m blur, eased from the coast, top kept, drainage kept downhill); map version 13, world generation 16 | [bake-and-landforms.md](bake-and-landforms.md) - The gentle rise: highlands as broad swells, world generation 16 | in force |
| 0222 | Coastal cliffs by rock and exposure: hard provinces' coasts facing open sea raised by their `cliff` (m) where the smooth ground passes 0.3 m; world generation 17, same map | [bake-and-landforms.md](bake-and-landforms.md) - Coastal cliffs by rock and exposure | in force |
| 0223 | Hillside cave mouths: round tubes and karst passages open into a steep slope within 40 m through a level side passage, 2 a passage at most; world generation 18 | [caves.md](caves.md) - Hillside mouths | in force |
| 0224 | Natural cliffs: height and line wander, two tiers with a ledge, scree at the foot, the band rock on a cliff column; world generation 18 | [bake-and-landforms.md](bake-and-landforms.md) - Natural cliffs | in force |
| 0225 | Sea caves: a level passage from the water's edge into a cliff, floor at the highest tide, 4-9 m wide narrowing inward, 12-45 m; may lie beside the sea under its floor; world generation 19 | [caves.md](caves.md) - Sea caves | in force |
| 0226 | One rigid-body physics for everything that moves (own solver, bonds break by impulse and load, cut-off ground falls); impacts melt, boil and throw | [physics-and-destruction.md](physics-and-destruction.md) - The developer's calls | in force |
| 0227 | Rigid bodies on the planet's grid, `ToClient::Rigid` on the wire, a tenth save tail, debris snapped to the nearest open cell, bodies drawn as turned particle cubes, `/body` | [physics-and-destruction.md](physics-and-destruction.md) - Bodies in the engine | amended by 0235 |
| 0228 | GIF clips: the last 30 s at 480 px and 12 fps kept off the frame thread, F8 saves to `clips/`, `gif=` on any run; the `gif` crate | [process-gate-and-performance.md](process-gate-and-performance.md) - Test harness and the gate | in force |
| 0229 | Wounds on the hurt: `hurt` (a share of 255) on `Animal` and `Mover`, 1-6 blood clots by it, a flinch and the hurt cry when it rises; a broken block shrinks out, a placed one pops | [plants-and-creatures.md](plants-and-creatures.md) - Wounds, the flinch and the cry | in force |
| 0230 | The meteorite: crater by the Collins et al. scaling law, bowl a fifth as deep, impactor in the floor, 160 ejecta bodies and the rest laid as rim and blanket by (R/r)^3, `/meteor`, F10 row, `run=impact`, `Event::Meteor`/`Impact` | [physics-and-destruction.md](physics-and-destruction.md) - The meteorite | in force |
| 0231 | The dead fall and go: `Event::Killed`, `Died` on `/hurt`, a made-up ragdoll (topple onto the side, limbs slack) for 3 s, then a white puff | [plants-and-creatures.md](plants-and-creatures.md) - The dead fall and go | in force; its fall replaced by 0232 |
| 0232 | The dead fall as a ragdoll: each model part four verlet points held rigid, joined at pivots, its box corners on the real ground, a kill knocks it away; client only | [plants-and-creatures.md](plants-and-creatures.md) - The dead fall as a ragdoll | in force |
| 0233 | The view model drawn in front (its depth in the nearest tenth), hafted tools held head ahead, the sun's glint on water by the half vector, no crack or bedding lines on rock | [rendering-and-lighting.md](rendering-and-lighting.md) - View model, tools in hand, the sun's glint, no seams | in force |
| 0234 | Tooltip lines (`tip`, `colour: text`) in item and block rows; creative shows the Pack slot and rows; the item viewer's width `item_list_columns` (default 8, a grip drags it); a creature's health on the look-at panel from `Animal::hurt`, no wire change | [items-and-crafting.md](items-and-crafting.md) - Tooltip lines in the data, the item viewer's width a setting | in force |
| 0235 | Players stand on rigid bodies (`World::rigid`, `phys::in_a_body`), aim at them (`Bodies::aim`) and break or place their cells (`ToServer::Body`, `Rigid::set_cell`) | [physics-and-destruction.md](physics-and-destruction.md) - Bodies in the engine | in force |
| 0236 | Only real liquids: every fake (booked units, the counted sea and reaches, the tide as a level, the counted pour) goes, in four stages; the water cycle on two scales of one physics (air vapour, the map's coarse land, stored water near players) | [sky-weather-and-water.md](sky-weather-and-water.md) - Real water, in stages | in force; stage 1 built (generation 21: lakes held by sills, falls of rock stored and running, 0071's booking gone); stage 2 built (the tide a force; Terra's kept real, 0.55 mm); stage 3 built (generation 22, map version 14: the coarse land under the air, one owner a store at the stored region's edge, the bake's rivers from the air's runoff); stage 4 built (the melt enters at the conduit's foot and lifts the lake over its lip; bigger eruptions, 83 % of a chamber) |
| 0237 | Hillside caves: a level passage into the foot of a steep face inland, by rock (karst cave, lava cave, rock shelter); `report=1` counts inland mouths a km2; world generation 20 | [caves.md](caves.md) - Hillside caves | in force |
| 0238 | Water a darker, defined blue: deeper fog colour and absorption, 2.5 m minimum tint, 4 % Fresnel floor, depth along the refracted ray | [rendering-and-lighting.md](rendering-and-lighting.md) - Water a darker, defined blue | in force |
| 0239 | Guides: how-to dioramas from `data/guides/*.toml`, the guide key held over a thing, drawn on the CPU into UI rects | [player-and-feel.md](player-and-feel.md) - Guides | in force |
| 0240 | The recipe viewer as JEI's: an item's Recipes and Uses on cards (inputs, arrow, output, station), paged, an item on a card clicked for its own, Back | [items-and-crafting.md](items-and-crafting.md) - The viewer as JEI's | amended by 0278 |
| 0241 | The map's view modes: Terrain, Height, Heat, Wind, Rain, Rock (Tab or tabs, a legend each); live from `ToClient::Sky`'s columns, no wire change, same picture worker, no shader change | [sky-weather-and-water.md](sky-weather-and-water.md) - The map's view modes | in force |
| 0242 | Prospecting points the way: `ToClient::Prospect` gains an `ore::Bearing` (none at traces, 4 ways at some, 8 ways and up/down at strong and rich); hammers prospect 1.5x their head; strikes hear bodies across a face's seam | [rock-minerals-and-ore.md](rock-minerals-and-ore.md) - Prospecting points the way | in force |
| 0243 | Lava bombs: an open conduit throws 4 one-block (24 in flight at most) `lava bomb` bodies a second on ballistic arcs; they cool to `scoria` 70 m from the crater and are laid at rest, one at rest still hot splashes its m3 as lava; the client trails glow and smoke | [physics-and-destruction.md](physics-and-destruction.md) - Lava bombs | in force |
| 0244 | Each body breathes its own air: `[body.gases]` (`pa` at the datum, `mix` of n2, o2, ar, co2) gives `bodies::Gases` (molar mass, cp); `phases::pressure` falls by the body's own scale height; Mars 610 Pa of CO2, Luna none | [sky-weather-and-water.md](sky-weather-and-water.md) - Each body breathes its own air | in force |
| 0245 | A column's pressure: `Air::pressure` thins the body's own air by its scale height over the column's ground and adds the equilibrium tide's rise (dp = p rise / H, about 0.01 Pa on Terra); nothing reads it yet | [sky-weather-and-water.md](sky-weather-and-water.md) - A column's pressure: gravity and the tide in the air grid | in force |
| 0246 | Drinking takes its water from the world: a full thirst bar is 8 units (about 2 l), scooped from the held cell a unit at a time and booked as removed | [player-and-feel.md](player-and-feel.md) - Drinking takes its water from the world | in force |
| 0247 | A tool wears one use an action, on a rigid body's cell too (the developer: no wear by hardness) | [items-and-crafting.md](items-and-crafting.md) - A tool wears on a body's block as on the ground's | in force |
| 0248 | The season trails the sun by what holds the heat (the developer: derived per place): `sky::season_lag(sea, year)`, the phase of a column's answer to the year's sun (Budyko B, a 50 m mixed layer, the rock's effusivity on the world's heat); 12.7 days at sea, 1.3 inland | [sky-weather-and-water.md](sky-weather-and-water.md) - The season trails the sun by what holds the heat | in force |
| 0249 | Ice sublimates into the air's own vapour: a followed ice block under freezing air sublimates at its energy balance, driven by its vapour pressure less the live air's (`Air::humidity`, `Weather::humidity`, `cool_fluids_with`); none followed where no live air gives humidity | [sky-weather-and-water.md](sky-weather-and-water.md) - Ice sublimates into the air's own vapour | in force |
| 0250 | Far water: past the whole tiles' 256 m a coarse copy every 5 s (`ToClient::FarWater`: per 4 x 4 columns' cell where stored fluid stands over generation, its mean surface and fluid), drawn as flat 4 m tops; a whole tile held past 320 m taken back; glowing fluids' lamps looked for on every face within reach | [sky-weather-and-water.md](sky-weather-and-water.md) - Water on the wire and in the client | in force |
| 0251 | The cooking fire: a `campfire` block of two stones and two sticks, an open furnace (`open = true`, 600 C) that burns for warmth and cooks raw meat to cooked meat (feeds 6); `World::fires` lets the felt temperature's rays see a burning fire; a bed beside it is a sleeping place | [items-and-crafting.md](items-and-crafting.md) - The cooking fire | in force |
| 0252 | The airless dust's day from its regolith's heat: Hayne 2017's lunar regolith solved to its periodic day per latitude (`regolith::Cycle`) at the world's heat pace; Moon 385 K noon, 95 K dawn; Luna 112 C, -181 C midnight | [sky-weather-and-water.md](sky-weather-and-water.md) - The airless dust's day from its regolith's heat | in force |
| 0253 | Knees and elbows in the walk (`knees`, `elbows` in a creature row), the step grown by dynamic similarity, a run's flight past Froude 0.5; the apes with two-part limbs and rounder shapes | [player-and-feel.md](player-and-feel.md) - Knees, elbows and a run that leaves the ground; rounder apes | in force |
| 0254 | The near-gas store: sparse 1 m gas cells by column and layer (`gas.rs`), the body's mix at rest, ledgers closing in whole units; a source holds its cell a second; not yet stepped by the server | [sky-weather-and-water.md](sky-weather-and-water.md) - The near-gas store, sparse 1 m cells by column and layer | in force |
| 0255 | The wind sea: a coarse 64 m wave field over the planet's sea (`engine::waves`), grown from the air's 10 m wind toward the Pierson-Moskowitz limit, carried at the group speed, broken on shallows; stepped each second on the server, its rest state laid on a worker; `ToClient::Waves` (Hs, period, direction) near each player every 5 s; drawn as a 4-band x 6-direction spectrum scaled by it | [sky-weather-and-water.md](sky-weather-and-water.md) - Water on the wire and in the client | in force |
| 0256 | Items weigh their matter: a block item its cell (density by sound x 1 m3), an item row's `mass`, a grid's or a cast's output what it takes; melts, knapping and wear only lose matter, booked by cause in `Server::matter_out` (fire, worn, chips, eaten) | [items-and-crafting.md](items-and-crafting.md) - Items weigh their matter | in force |
| 0257 | The air over lava, warmed by the near gas: free convection off lava near players (`gas::h_free`, McAdams' hot plate), the server steps the near gas each tick and sends players the warm air (`ToClient::WarmAir`, `World::warm_air`) the felt temperature reads; cells capped at 20,000 | [sky-weather-and-water.md](sky-weather-and-water.md) - The air over lava, warmed by the near gas | in force |
| 0258 | The wind sea on every body: one field a body with seas or lakes under an air grid; growth time scaled by the liquid's density over the air's (the air's from its gases at the surface's pressure and temperature), the liquid's viscosity a 4 nu k^2 toll in the exact relaxation; lakes in the field, joined only to water at their own level; `ToClient::Waves` names its body, six texture layers a body | [sky-weather-and-water.md](sky-weather-and-water.md) - Water on the wire and in the client | in force |
| 0259 | A creature's gait seen in the Studio (Fauna: `look:`, `view:`, `phase:`, `frames=n` films; knee and elbow pickers); knees on the boar and the deer | [studio-and-art.md](studio-and-art.md) - A creature's gait seen in the Studio; knees on the boar and the deer | in force |
| 0260 | The compiled pipelines kept on disk: a Vulkan pipeline cache of the client's own (`cache/pipelines-<adapter key>.bin`, wgpu `PipelineCache`), read at the start, written when it grew; a start 113 s -> under 1 s | [rendering-and-lighting.md](rendering-and-lighting.md) - The compiled pipelines kept on disk | in force |
| 0261 | The wooden chest: block `chest` (eight planks at a workbench) with a window of 18 slots (`Holder::Chest`, `ToClient::Chest`), kept by cell on the server, spilled when broken; saved in `held.piles` as an 18-slot list, no new save version | [items-and-crafting.md](items-and-crafting.md) - The wooden chest | in force |
| 0262 | Roles: on a dedicated server only operators run world-changing commands and play creative; the console's `op`/`deop`/`ops`, kept as `<save>.ops` beside the save; singleplayer's player always admin | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Roles: operators on a dedicated server | in force |
| 0263 | The body felt through the eye: the first-person camera bobs a step, sways a stride, dips on a landing, shivers in the cold, pants after 10 s of sprint; a breath seen under 5 C felt; setting "Head bob and sway" | [player-and-feel.md](player-and-feel.md) - The body felt through the eye: bob, sway, landing, shiver, breath | in force |
| 0264 | The air grid's wind from its forces: the hydrostatic pressure gradient under a lid, the spin's Coriolis, mixing between layers (5 m2/s) and columns (50 m2/s), log-law drag by the ground's roughness; the push 0.05 of the real one (sea 5.3-5.7 m/s); the columns' winds the saved state; generation 23, map version 15, older worlds keep the bands | [sky-weather-and-water.md](sky-weather-and-water.md) - The air grid's wind from its forces | in force |
| 0265 | New worlds are the 8 km Terra (`bodies::NEW_TERRA`, run=play's and a new server's) or the 16 km giant; 1, 2 and 4 km no longer offered (the 4 km north pole ran warm under 0264); old worlds load at their size; measured runs and tests keep 4 km | [grid-and-planets.md](grid-and-planets.md) - New worlds are the 8 km Terra or the 16 km giant | in force |
| 0266 | The ground answers the feet: prints in sand, dirt and snow as contact shadows (two a stride, the last 48, 90 s), a sprint or landing kicks up the ground's grains, a wading step rings the water; acts `yaw:deg` | [player-and-feel.md](player-and-feel.md) - The ground answers the feet: prints, kicked grains, ripples | in force |
| 0267 | A body's columns kept to six significant bits (`bodies::size_columns`, an odd part of at most 63 chunks): at most 63 roots a face edge; the 16 km Terra's Mars 13280 -> 13312 (218 million roots, the 164 ms select), no other size changes; the 16 km giant back on the new-world page | [grid-and-planets.md](grid-and-planets.md) - A body's columns kept to six significant bits | in force |
| 0268 | The land's sounds answer the world: birds by day and twilight, crickets on warm nights where things grow, quiet in rain, cold, caves and airless places; the wind gusts and is kept out under cover; steps louder the faster and crunching on snow | [effects-and-sound.md](effects-and-sound.md) - Birds, crickets, gusts, shelter, steps by speed and on snow | in force |
| 0269 | Animals answer the player: calm ones within 14 m turn their necks after them (drawn only); a scared one cries out and its mates within 12 m run with it; a player's dig or place within 8 m startles them into flight | [plants-and-creatures.md](plants-and-creatures.md) - Animals answer the player: watch, alarm, startle | in force |
| 0270 | Idle: standing still the first-person head breathes (2.5 mm, every 4.2 s); a standing animal with nobody to watch looks about in held turns from a hash of its id | [player-and-feel.md](player-and-feel.md) - Idle: a resting breath, animals looking about | in force |
| 0271 | Everyone an operator on a dedicated server for now (the developer, until a full playthrough); `roles=1` brings back 0262's operators only | [multiplayer-saves-and-data.md](multiplayer-saves-and-data.md) - Everyone an operator for now |
| 0272 | Render scale (50 to 100 %, default 100): the scene drawn smaller and upscaled to the window by FSR 1-style EASU and RCAS, the HUD at full size; DLSS researched (dlss_wgpu on Vulkan, needs motion vectors and jitter), not built | [rendering-and-lighting.md](rendering-and-lighting.md) - Render scale and upscaling | in force |
| 0273 | Ray tracing on/off in Graphics: off casts no ray (no sun or lamp shadows, no bounce, sky-only reflections, simple water) | [rendering-and-lighting.md](rendering-and-lighting.md) - Ray tracing off | in force |
| 0274 | Interface scale Auto by default (height / 1080 to the nearest half, at least 1); small text at whole font pixels; inventory sounds (hover, lift, set down, open, close); colour-coded words (temperature dark blue, grey 10 to 30 °C, deep red; season early/mid/late; furnace glow; tool wear) | [player-and-feel.md](player-and-feel.md) - Interface scale Auto, clearer words and UI sounds | amended by 0279 |
| 0275 | Volumetric fog off/low/high (default off): a ground mist thickest at dawn and dusk plus haze, marched at half resolution and lit by the sun through traced shadow rays (shafts) and the sky | [rendering-and-lighting.md](rendering-and-lighting.md) - Volumetric fog | in force |
| 0276 | Diegetic: low health limps, a heartbeat and a red beating screen edge; frost and heat edges; furnaces glow by their heat (`ToClient::Heats`, 25 C steps); recipe pages in the journal, known by having the item; a held tool's head wears down | [player-and-feel.md](player-and-feel.md) - The body and the world tell what the HUD told | in force |
| 0277 | Anti-aliasing (off, FXAA; default off) and Sharpness (0-100 %, default 85, the upscale's RCAS) in Graphics; the picture's last passes a chain: FXAA, EASU, RCAS | [rendering-and-lighting.md](rendering-and-lighting.md) - Anti-aliasing and sharpness | in force |
| 0278 | The recipe window in the middle as JEI's and GregTech's: category tabs, the stations on its left (clicked for all they make), rows scrolled and paged with a `+` to fill the grid; favourites docked at the left (A); R, U and A keys; a work's station the coolest furnace hot enough | [items-and-crafting.md](items-and-crafting.md) - The recipe window in the middle, stations on its left | in force |
| 0279 | The UI at any window size: one scale from the window (Auto by the tighter of width/1920 and height/1080), held so the UI is at least 1024 x 600 of its pixels (smaller windows draw it smaller); the played window resizable; `acts=size:w:h` | [player-and-feel.md](player-and-feel.md) - The UI at any window size | in force |
| 0280 | Sound device (the system's default or an output by its place in the list), Sprint hold or press once (until the walk ahead stops), an FPS counter at the top right | [player-and-feel.md](player-and-feel.md) - Sound device, press-once sprint, an FPS counter | in force |
| 0281 | One window from a double-click: the exe a windows-subsystem program (a terminal that starts it gets its output, pipes and files as they were), a CPU-painted loading screen while a session starts, F1 the console of the output kept when there is nowhere to write | [streaming-and-meshing.md](streaming-and-meshing.md) - One window, loading screen | in force |
| 0282 | The title menu stands on the 500 m planet (planet=768): its first start bakes in about 24 s, not 3 minutes; the whole small planet framed beside the menu | [streaming-and-meshing.md](streaming-and-meshing.md) - One window, loading screen | in force |
| 0283 | Fires need a light: tinder (two plant fibre) and the bow drill (three sticks and a fibre, a `fire` tool, 20 uses) struck on a furnace with fuel light it at one right click; lit while burning or warmer than the air, out once cold; old saves' burning furnaces stay lit; no fire striker | [items-and-crafting.md](items-and-crafting.md) - Fires need a light: tinder and the bow drill | in force |
| 0284 | Charcoal and iron from the bloomery: a log in a lit fire chars to 2 charcoal (1450 C, the one fuel past 1400); the bloomery (1400 C) gives iron ingots straight out, no bloom or bellows; iron tools from ingots and sticks at the bench (grade 3, 800 uses); the lower mantle and the core wait at grade 4 | [items-and-crafting.md](items-and-crafting.md) - Charcoal and iron from the bloomery | in force |
| 0285 | Simple farming: wild potatoes and carrots (clutter pick-ups, 1 to 3), hoes till dirt or grass into farmland, a crop's item planted on it grows 4 stage blocks in its seasons (potato spring and autumn, 0 to 32 C; carrot spring and summer, -4 to 28 C), dies outside its air; ripe gives 2 to 4 | [plants-and-creatures.md](plants-and-creatures.md) - Simple farming | in force |
