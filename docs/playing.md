# Playing: keys, commands, scripted input

Moved out of CLAUDE.md (principle 15) so a feature's keys do not touch the file every session loads.

- Play: `technoape.exe run=play onscreen=1` (WASD, space; Shift held crouches (the Down key, rebindable: on the ground, walking at 30 % with no sprint, the eye 0.3 m lower, an edge over half a block high holds you, a jump still goes over; others see the figure lean over its hips, sneaking (bugs/2026-11-30_18-28-02; `crouch=1` holds it a whole run, to film it); bots `crouch on|off`; ADR 0307); a ladder (seven sticks at the workbench make three, `S S / SSS / S S`; `/give ladder`) is placed facing the way you look, against the wall ahead: walk into it and forward or space climbs, Shift goes down, neither holds you on it, and Shift walking off a ledge onto one takes you down; left click digs a block (in survival held, by its hardness, ADR 0034) (a tree's trunk cut, the leaves no wood holds within 6 cells through leaves fall within 6 s, leaf decay, ADR 0413; one in 20 drops its tree's sapling, which placed on dirt, grass or farmland grows into that tree in about 40 minutes, the tree's blocks only where air is, ADR 0416); six trees bear fruit (apple, cherry, orange, mango, banana plant, date palm; wild in worlds of generation 38 on, from a sapling or `/grow apple tree` in any): right click on ripe leaves picks the fruit into the pack, and it is back in about two days, not under 5 C, right click places one (in survival the first tools are flint bound on a twig at a workbench, two flint over two logs in the inventory's grid making the bench (the hand axe is gone, ADR 0331); the tool in hand digs only the blocks of its own kind in hardness / speed, any other at bare hands' time, and wears out, ADR 0110; with a hammer or a flint pick in hand right click on rock or ore prospects, once a second, a use each: a line in the chat for each ore, "Iron 200m EAST, 21m DOWN", and the nearest's way on the compass ("Prospecting" further down); loose ore samples, nuggets and pebbles, lie over every body, taken by hand, ADR 0138; a thing on the ground (a twig, a stone, flint, a mushroom, berries, a sample, fallen leaves) is aimed at by its own shape, nearer than the block behind it, and outlined on itself: left click takes it at once (fallen leaves give nothing: the click breaks them, and they fall again next autumn), right click held 0.3 s on it with the hand empty picks it up; the small plants that give something (grass, ferns, reeds, flowers) are aimed at by a box round them and a left click cuts one, for good and for everyone: grass, ferns and flowers give 1 plant fibre, tall grass and reeds 2 (`gives` in data/clutter.toml); none grows on a column where a pick-up that gives something lies in any season, ADR 0147; a bot's `pick dx dy dz` cuts one the same way, ADR 0144);
  H the build hammer (creative only), B its shape, wheel its height; the bucket is the one in hand (`/give steel bucket of lava`, `/give bucket of oil 2`: a full one of any fluid, [draft]; creative's V bucket tool is gone, the developer 2026-11-30): the copper bucket or the steel bucket (three steel plates at the workbench) scoops any fluid under the heat its metal melts at (copper 1085 C, steel 1480 C; the tooltip names what it holds and how hot), and melts in a hotter one, which stays; fluids lie in layers by density, up to 4 in a gap: a pour lands on the top layer and a denser one sinks through in seconds (water through oil), oil spreads over water as a dark slick, a pour onto a gap of 4 layers is refused and the bucket keeps it, and the bucket scoops only the top layer's fluid; lava meeting water freezes a block of itself to basalt a second where they touch and boils the water off by its heat, with steam (`fx=1` off-screen); lava glows, flows 64 times thicker, does not hold a player up and burns their feet; other fluids are poured for testing by a stand run, through its server: `pour=t:di:dj:dl:fluid,...` a block of the fluid (a row of `data/fluids.toml`; the server's `/fluid` chooses it) t seconds after loading into that cell around the stand point (at the spawn, on land, unless `at=`), e.g. `run=stand eye=14 pitch=-89 pour=1:2:0:0:lava,1.1:2:0:0:lava,2:2:7:0:water capture_ms=1500 sheet=out/lava.png`);
  in space the mouse pitches you freely and Q/E roll, gravity rights you as it pulls (ADR 0024); C held zooms 3x; the telescope (an item, a glass over two copper ingots in a column at the workbench, bugs/2026-11-30_19-20-07): in hand, the right button held looks through it, your own view zoomed 8x wherever you look, the sky too, the wheel zooming it 2x to 64x while you look (off-screen `acts="1:say:/give telescope,2:R,3:glass:20,6:r"`); Z the dev telescope (a spectator's, or creative's while flying; bugs/2026-11-29_15-30-09, docs/design/telescope.md): up, it fixes the point the middle of the view meets (land within 2 km; not yet a body in the sky), the wheel zooms 1.25x a notch without a top, and the drawing eye moves along the line of sight to that point's distance over the zoom (the player stays; the land there loads fine as for a teleport; it sees through hills between; the deepest zoom ends in the air before the land's face; the hand is not drawn); the mouse pans as much slower, the point kept at its distance (it can slide off the land: Z twice aims again); once the eye is within 150 m of the point the server is sent it as a watch point and the players, animals and events within 80 m of it come too, live (the line over the hotbar says `live`); Z again puts it down; off-screen `acts="8:telescope,9:scope:40"` (`scope:<zoom>` sets the zoom); F5 the view (ADR 0208): first person, from 4 m behind the head, from 4 m ahead looking back at you, and first person again (off-screen `acts="1:f5"`, once a step); every other player within 64 m has its name over its head, seen through walls (bugs/2026-11-30_19-46-46); every player is an ape of one of twenty looks (four species in five colours, ADR 0209), drawn by the others as it walks, runs, flies, swims, looks up and down, swings and holds its tool (ADR 0212), yours given at random the first time you join a universe and kept by its server, your bare arm in its colour; `/look` says yours and lists them, `/look <species> <colour>` (gorilla, chimp, orangutan, mandrill; brown, black, ginger, white, blue) takes one, `/look random` another (a bot: `say /look chimp white`, its `report` gains `"look"` and `"near"`);
  the dev laser and dev heat gun (ADR draft-dev-tools: an operator's, everyone's on singleplayer; no recipe: `/give dev laser`, `/give dev heat gun` or creative's items tab): in hand, either mouse button held fires the beam from the eye along the look, up to 160 m; the wheel sets its power (1.25x a notch, 1x to 10,000x, each tool its own; the number keys still pick the slot), shown over the hotbar's right end as `Laser 340x`; the laser takes the power's blocks a second (no drops), nearest the cell it meets within a ball that grows with the power, so at 10,000x it tunnels and cuts some 10,000 blocks a second (all beams together at most 500 a tick); the heat gun puts 10 MW a power into what it meets: rock warms (3 K a second at 1x) until it melts into lava where it stood (some 20 m3 a second at 10,000x), what burns catches at 300 C, water boils away (some 38 m3 a second at 10,000x, as steam into the near gas), and with nothing in reach the air 3 m ahead warms (to 1500 K at most); off-screen `acts="1:say:/give dev laser,2:1,3:devpower:10000,4:L,9:l"` (`devpower:<p>` sets the power of the tool in hand); a bot `say /give dev laser; hold 0; beam 10000; wait 2; beam 0` fires it straight down (`beam 0` lets go; `beam <power> dx dy dz` at the block at that offset from its feet); every player near sees the others' beams, drawn as their own (ADR 0361); rock it heated cools and its heat spreads into the rock round it; a metal block melts into its molten metal, which glows, runs and freezes back into its block, snow and ice into water, rock and ore into lava ([draft] Molten metals);
  Q drops one of the stack in hand on the ground, Ctrl+Q (Shift too or not) the whole stack, over a slot of the open inventory too (out in free flight Q rolls instead; acts `drop`, `dropall`); right click with clothes, armour, a pack or steam gear in hand puts it on, what was worn there comes into the hand (the inventory's ape stands between what it wears: cap, shirt, trousers and boots down its left, the pack, a chest plate and leggings down its right, an outline in each empty one; armour goes over the clothes in its own two slots, a helmet and boots share the cap's and boots'; copper keeps little cold off, the cloth under it warms; ADR 0479) (creative's screen has those slots too); F swaps the stack in hand with the offhand (ADR 0321; act `offhand`): the offhand slot sits right of the hotbar in the inventory and in its own pane left of the HUD's hotbar, drawn in the left hand (creative's inventory has it beside the Pack slot); nothing is placed from it, a pick-up tops up its stack of the same item, and a torch there lights as one in hand; 1-9 or the wheel the hotbar (the Controls page's Pick the tool to dig with, off by default: a held survival dig takes the hotbar's fastest tool for the block in hand, never one from the pack); Tab the inventory (ADR 0074, 0075: survival the hotbar, two rows of nine and a worn pack's rows past them (basket one, hide pack two, frame pack three, ADR 0288), a click lifts and puts, right click halves or puts one, shift-click moves across, outside throws a pile; with a pile lifted, press and drag over slots spreads it evenly over them when let go (right button: one each), the rest kept lifted, each slot showing what it gets while the drag goes on (bugs/2026-11-30_20-10-16); 1-9 (the hotbar's keys) with the pointer over a slot swaps it with that hotbar slot (act `swap:<k>`, k from 0); a double-click on a slot gathers the pack's and hotbar's other piles of that item into it up to a full stack (acts `point_slot:<k>` puts the pointer on slot k, `press`, `rpress` and `release` hold and let go); Sort at the right of the pack's heading, or S while the screen is open, merges the pack's piles and lays them in the item list's order, the hotbar as it was (a bot: `sort`); creative every block and item in twelve categories, a list left of the grid (nature, plants, rocks, ores, building, decoration, lights, machines, tools, food, gear, materials), a click takes a stack, the ape between its clothes, armour and Pack slot, the offhand under it, in a column at the left, and the rows carried over the hotbar, with the item viewer docked at the right as survival's recipe viewer (its width the Accessibility page's Item list width, 4 to 12 items a row, default 8, or drag the grip on its left edge; never wider than fits beside the window; a hovered slot or item names itself, with its data row's `tip` lines under the name): its search (which the grid shows too), every item, a click lifts a stack and shows its recipe, right click one, shift-click into the slots, the wheel over it scrolls it; creative's bare hands dig or place a block at the press and again 4 times a second while held, with no held ghost (the hammer keeps its drag); middle click picks a block in the world; dug blocks fall as piles, walked over to pick up (aimed at, a pile is named in the panel at the top and outlined, bugs/2026-11-30_19-15-13); in survival rock and hard ore leave their rubble, a falling block dug again into the slots, ADR 0093; `/give basket`, `hide pack`, `frame pack` open 9, 18, 27 slots worn; survival's crafting grid at the right (ADR 0140): 2 x 2 in the inventory, 3 x 3 at a workbench (two flint over two logs of any kind in the 2 x 2 make one, ADR 0213; flint fibre-bound on a twig at the bench makes the flint pick, axe and shovel, flint over a twig by hand the knife; a cast saw blade over a stick is the copper saw, which over a log cuts 4 planks and stays in its cell, worn a use; planks make a chair, a table and a wooden door at the bench, and eight round an empty middle a chest: placed and right clicked it opens its window, 18 slots in two rows over the hotbar and pack (shift-click from them sends a stack in, from it back out; Stack at the right of its heading moves in from the pack's rows every item it already holds, onto its stacks first, the hotbar left as it was; Sort beside it merges and orders the chest's slots as the pack's Sort does, and S with the pointer over the chest sorts the chest (bugs/2026-11-30_20-24-43); anyone within 6 m may use it; dug, it drops all it holds; a bot's `put`/`take` reach it by its cell; ADR 0261); a copper saw blade over three loose stone at the bench makes the BlockCutter (ADR 0420): placed and right clicked its window opens, a block put in its slot at the top left shows large in the middle as 8 x 8 x 8 cubes in its own look; drag in the view to look round it, click a cube to cut it away, shift-click to cut its whole layer (across the side clicked; held shift lights the layer); the list at the left holds the slab, stairs and vertical slab, then your saved designs, each with its picture (a click loads it, a right click forgets one of yours, the wheel scrolls it); the buttons at the right: Undo and Redo, Turn X/Y/Z (a quarter turn of the shape itself, in orange), Flip X/Y/Z (mirrors it), Save (keeps the shape by the name typed in the field under the view; the same name again overwrites it) and Craft (the block in the slot used up, the piece into the pack); a piece is placed turned to face you, collides as its shape (stand on a slab half up, walk up stairs) and is dug by hand back into the same piece; only a whole solid block can be cut; acts `cutter:<button>` (`cutter:turn y`, `cutter:flip x`, `cutter:craft`, ...), `cutter:cube:x y z` (each 0 to 7), `cutter:layer:x y z` (shift-click there), `cutter:row:k`, `cutter:name:<text>` and `cutter:look:yaw pitch` script it (commas too where the acts are not comma-separated); the wooden door is one item two blocks high (placed only with the cell over it free), right click on either half opens or shuts both, the open door walked through, a dig of either half takes both and drops one door; right click on a chair sits on it (the eye low, held in place, the look free), jump or shift stands up (ADR 0216); six plant fibre at the bench make a `fibre bedroll`, a bed before the saw, placed two cells long as the bed is and lain on low, Home as a bed is (ADR 0409, 0435); three plant fibre over three planks make a bed at the bench, placed two cells long the way you look (its head one cell beyond the aimed cell, which must be free; a dig of either half takes both and drops one bed): right click on either half lies on it (on your back along both cells, the head on the pillow, the eye just over the mattress, the look turned up along the bed; jump or shift gets up beside it) and makes it Home (room to stand on it, no fire needed), and lying there `/sleep <hours>` (1 to 24) sleeps that many hours, on a server once more than half the players answer `/sleep yes` (ADR 0287; spectators, the dead and those still loading do not count), or lie down and give their own hours: the fewer count; the others see the question on a pane under the look-at panel with a green Yes and a red No, clicked once T frees the pointer (act `vote:yes|no`; `hear:<line>` takes a chat line as if the server sent it; bugs/2026-11-30_20-11-03), the hours passing as a time warp over about 5 s (crops grow, snow lies and melts, the air turns with the night) and the warp before it back after; lying down on it opens the sleep panel: a slider of 1 to 24 hours (the last kept, `sleep_hours` in `settings.txt`), with the time now, the time one wakes and whether it is light then; Sleep sends `/sleep <hours>`, "Sleep until morning" the hours until the sun is up (none where it does not rise within 24), Back or Esc closes it and leaves you lying, getting up closes it (off-screen `acts="2:sleep"` opens it); three copper ingots (`["I I", " I "]`) make a bucket at the bench: in hand (in creative too), right click on water takes up to a block of it (the slot shows the water bucket; a shallow cell fills it part way), and held it scoops again four times a second until the bucket is full; shift and right click on a face pours what it holds there and it flows (a right click alone never pours; ADR 0432); lava is refused, it would melt copper (ADR 0217; `/give bucket`); place it, then right click it: the place button on a workbench opens it whatever is in hand; walking out of 6 m closes it); lay a recipe of `data/recipes.toml` by its shape (anywhere in the grid, mirrored left to right too), click the output to take one, shift-click as many as the cells hold; closing the screen puts the cells back into the pack (the feet when full); a workbench or a crucible opens its own smaller window, not the inventory (ADR 0143): titled by the block, its part on top (the 3 x 3, or the crucible's slots, fire, heat and casts), the pack's rows and the hotbar under it, no ape, pile or Pack slot; Esc or Tab closes it; the item list stands docked at the right edge, opaque, whenever the inventory or a block's window is open (in creative too), as JEI's: `<` k/n `>` pages at its top, the wheel scrolls it, the search at its foot; the favourites docked at the left edge, its mirror (A over any item adds or removes one, kept in `favourites.txt` beside the settings, `favs=` another file); click an item there for its recipes, right click for its uses (creative's click lifts a stack), or R / U over any item (list, favourites, slot, window), and the recipe window opens in the middle over the inventory (ADR 0278, as JEI's and GregTech's): the item and its name, Recipes and Uses tabs, `< Back` (or Backspace) and `x`; a tab a category along its top (the hand's 2 x 2, the workbench, each furnace by the coolest hot enough, its station's icon; hover names it); down its left the stations that do it, clicked (or a tab right clicked, or the station on a row) for all that station makes; the category's name and `<` k/n `>`; its recipes as rows to scroll with the wheel: the inputs, an arrow, the output with its count, the station, a work's heat and time, and on the inventory and workbench a `+` at the row's lower right that lays that recipe in the grid from the pack, what lay in the grid going back first (when a piece is missing nothing moves: red the cells you lack; dim at the 2 x 2 for a bench recipe) and closes the window; any item on it clicked for its own recipes, right click its uses; an item with no recipe says where it comes from; Esc or a click beside it closes the window back to the inventory; the R, U and A keys are on the Keys page; acts `view:<item>`, `uses:<item>`, `cat:<k>`, `turn:1`, `turn:-1`, `wheel:<n>`, `viewback`, `fill` (the first row), `recipes`, `uses`, `favourite` (over the pointer) script it; the copper tools are a head above a stick, a worn copper tool leaves its stick; the crucible (ADR 0324, as Vintage Story's): five clay at a workbench (`["C C", "CCC"]`) make a raw crucible, fired in a campfire's In (500 C, 15 s) into the crucible, an item to carry or place (placed, it only stands: no window); a campfire's window has a Crucible slot under Out, and a crucible put in it opens the second In and the Mould slot under it, banks the fire to 1100 C and works only the metals' melts and the casts (no cooking in the pot; without a crucible no metal melts, tin as little as copper); a furnace refuses what it cannot work now (ADR 0325: tin or ingots in a campfire without the crucible, dirt in a bloomery, meat in the crucible), so the crucible goes in first, and the crucible in it is drawn standing in the fire for everyone (stand run `pot=1` draws every placed campfire so); shift-click from the pack sends a crucible to the Crucible slot, fuel to Fuel, a mould to Mould, the rest to In (anyone within 6 m may use it; dug, it drops all it holds); the window shows its fire's seconds, its heat as a number and a bar marked at what the work needs (1085 C for copper), the work's arrow, "Put in a crucible" for ore in a fire without one, and under the heat what the mould in it casts; a copper gravel melts to a copper nugget, 9 copper nuggets or 1 malachite or chalcopyrite rubble to an ingot (an ingot is nine nuggets: nine at a workbench make one, one splits into nine by hand), ingots with a mould make one of that mould's head (a head stacks 1, so a cast fills Out and the crucible stops until it is taken), the mould kept (ADR 0323: a mould a shape; clay laid out as it makes the raw mould, fired in a campfire's In at 500 C for 7.5 s into the mould: by hand two side by side the hoe head's, two one over the other the shovel head's, two corner to corner the knife blade's, three in an L the axe head's, four in a square the hammer head's; at a workbench three in a row the saw blade's, `["CCC", "C C"]` the pick head's); a stick burns cool and short, a log hot enough, a coal lump hotter; a fuel is an energy and a fire burns it at its own power (ADR 0414), so a log lasts about 15 min in a campfire, 8 in a bloomery or a portable boiler, 4 in a blast furnace and 2 in a steel boiler, a charcoal half that, a coal lump over one and a half times, a twig a fifth, a sawn stick a sixteenth; the viewer shows the melts and casts under its "Crucible in a campfire" tab, the crucible and the campfire its stations, with no Fill; while it burns it plays the furnace model's fire, smoke, sound and light; acts `sslot:<k>` shift-clicks pack slot k); tin and bronze (ADR 0142): a campfire with a crucible has two In slots side by side (the mould now under Out; shift-click sends a stack to the first In that holds it or is empty, else the second); 4 tin pebbles, 2 tin gravel or 1 cassiterite rubble melt to a tin ingot at 232 C (in the crucible; a twig's fire will do), and 3 copper ingots in one In with 1 tin ingot in the other (either way round) melt to 4 bronze ingots at 1085 C; a melt of one input runs only while the other In is empty; the ingots in In pick the metal of the mould's cast (bronze casts at 950 C), and bronze heads above a stick make the bronze pick, axe, shovel, knife and hammer (grade 2 as copper, faster, 400 uses); the viewer shows an alloy's two inputs side by side; charcoal (ADR 0284): a log of any kind in a lit fire's In (a campfire will do) chars into 1 charcoal at 400 C in 10 s, and charcoal burns at 1450 C (about 4 min in a bloomery), the one fuel hot enough for a bloomery; the bloomery (ADR 0284): three clay over a row of loose stone with two more under its ends (`["CCC", "S S", "SSS"]`) at a workbench, placed and right clicked opens the furnace window (In, Fuel, Out), a closed furnace to 1400 C (lit with the bow drill like a campfire): 1 bog iron, 1 hematite rubble or 4 iron pebbles melt to an iron ingot at 1400 C in 5 s, on charcoal only (a log's 1150 C and coal's 1300 C fall short; charcoal put in takes over from a log still burning); iron is not cast: at a workbench iron ingots over sticks, under a hammer that stays (ADR 0409), make the iron pick (3 ingots), axe (3), shovel (1), knife (2) and hammer (5), grade 3, faster than bronze, 800 uses, but bridgmanite and iron-nickel are grade 4 and wait for a later tool (core mining is a late megaproject); J opens the journal's book, a quest book (ADR 0151, ADR 0403; J or Esc closes it; drawn larger, with larger text, on a window of 1920 x 1080 or more, ADR 0406): a tab an age (Space ends with the landing on Luna), one for the worlds with a list of them beside the map (a click opens one, the wheel moves a long list) and one for the recipes; each a map of its entries as nodes, readable from the start (ADR 0302), a node the entry's own item in a gold frame when it is on the age's main path and a grey one when it is optional (the crusher, a chest; ADR 0408; its tooltip then says "(optional)"), the main path's lines gold too; a page names its entry's group (wood, fire, metal, food, power) in its colour; under the map a line NEXT names the entries to do next, the main path's first (not done, everything that leads to them done; ADR 0407), a line from an entry to each it leads to; an entry is ticked as done (a green tick on its node, DONE on its page, and its tab counts them, `5/25`) once you have held one of its MAKE OR FIND things in survival (ADR 0405; kept with your ape in the save, creative's slots tick nothing); click a node for its page at the right (its icon, title and text; MAKE OR FIND and LOOK FOR, the things it is about as slots: click one for its recipes in the recipe window, right click for its uses, Esc there comes back to the page; PONDER plays a guide of one of them and closes back to the page; LEADS TO and COMES FROM as nodes, click one to go there); drag the map or wheel over it where it runs over its room, the wheel over the page scrolls the page; its last tab, Upgrades, holds nine small upgrades of the ape itself (quicker hands and legs, a longer reach, a wider pick-up, a softer landing, slower hunger, longer breath, faster healing, tools that last), each made with its MAKE button from what is in the pack and yours for good, a line under the goal's card while one can be made; J over an item in the inventory or the recipe window (its tooltip then says "J: journal") opens the book on the entry about it, an item with none on its recipe's page; acts `journal` opens or closes it, `entry:<name>` chooses an entry and brings its node into view; G held half a second over a thing with a guide (an item or block under the pointer in the inventory or item viewer, its tooltip then says "Hold G to ponder" and a gold bar fills under the pointer; or the block looked at, which without a guide opens its page of the journal) opens its guide, the Ponder screen (ADR 0239, 0453): every guide in a list at its left, grouped (a click opens one, the wheel over it scrolls), the scene built up step by step with callouts at its cells and pictures of what goes in and comes out, a bar a step, the step's text and Back, Pause, Next, Replay under it, playing on by itself; drag turns it, the wheel zooms, Left and Right step, a click on a step's mark goes to it, Space pauses, R plays it again, G or Esc closes it (back to the inventory when opened there; opened from a workbench or crucible window it closes that window, as leaving it does); `/guide` opens the last one with the list beside it, `/guide <name>` opens one (`controls` the basic keys, `crucible`, `machines` the water wheel, shafts and crusher; `oil-derrick`, `refinery-column`, `windmill`, `power-lines` the transformer and poles, `charging-bench` the battery tools); acts `guide:<name>`, `guide:next|back|pause|again|close`, `guide:turn:<deg>`, `guide:zoom:<x>`; guides are data, `data/guides/*.toml` (a template for a multiblock's in `data/guides/templates/`); creative shows the compass, where you are and the waypoints
  (ADR 0030, 0476, 0533: waypoints are made and changed on the map, and the waypoint menu can also make one where you stand: two quick clicks on the globe make one there and open its settings (name, colour, icon, where it shows, Show from anywhere, Delete), a click on one, or on its row in the map's list, opens its card with Edit, Hide and Delete, two quick clicks on it open its settings, Mark my position makes one where you stand; Pause > Waypoints opens the waypoint menu, all of them nearest first: New waypoint here makes one at your feet (not in space) and opens its settings, Waypoints shown puts all of them on or off (as K does), a click on a row opens it, the Hide/Show button beside it (or left/right on the row) hides or shows it in the world, right click or Delete removes it, Back returns to the pause menu; on its page a click on Colour, Icon or Shown opens every choice drawn and a click takes one; a name typed is kept by Enter or a click anywhere else, Esc keeps the old one, as in every menu field; K hides their marks in the world, ADR 0036, the map shows them still, hidden ones faint; off-screen `acts="2:map,3:point:760:420,3.1:globe:click,3.2:globe:click"`); while a world is made or a server's map fetched, the loading screen's Quit button under its bar quits the game; M the map (ADR 0077, ADR 0201, "The map zooms out to the system"): the globe of the body you are on, a drag turns it, the wheel zooms in to 64 times (the picture about 12 m a texel on the 8 km Terra; what was built and dug shows in its blocks' colours from about 9 times, every column on the screen); what you have charted is kept by your name on the server's save too (`<save>.charts`), so a remote server's map is yours again after a rejoin and out past the globe into the system, every body and the sun where they are now with their orbits and names, a drag there turns the whole system and tips it from edge-on to seen from above; a volcano, geyser or ice volcano at rest says in how long it goes next; a click there focuses a body (on the focused body's disc once it is large, it is the globe's: two quick clicks make a waypoint), the list at the left has every world (moons under their planet) and under the one you look at what is on it: you, home and your last death, ships, waypoints and, by view, the space station, satellites and finds, with how far each is; a click on a world goes to its globe from any zoom, one on a thing turns the globe to it and opens its card at the right, which says what it is and has only the keys that do something to it (a click on the mark on the globe does the same; the wheel over the list scrolls it); the views along the top say what you look for, and Tab goes to the next: **Land** (Terrain, Height), **Travel** (once there is a ship, a satellite, the station, on another world, or in creative: how long a trip takes and Fly here, see the ships below), **Ore** (Terrain, Rock), **Weather** (Heat, Wind, Rain) and **Factory** (P, below); the row under them switches the picture (ADR 0241): Terrain, Height (over the sea, the sea by its depth), Heat (the air at the ground now, from the server's air; the year's mean without it; on a body without air, Luna, Mars, Callisto, the ground's surface now from its dust's day under the sun, -180 to 120 C, drawn again every 10 s), Wind (its speed, and white streaks along it), Rain (rain and snow now, else the cloud over dry ground) and Rock (the provinces; the pointer on a province, on the globe or its swatch in the legend, says what it is in a sentence or two, `about` in `data/rocks.toml`), each with its legend and units; in the Weather view, in the upper right, the body's air and liquids (ADR 0333): its pressure at the datum, each gas's share by volume (N2, O2, Ar, CO2; under 0.1 % in ppm) and how much warmer its CO2 makes it, coloured by what an ape could breathe (green fine, amber hard, red deadly, a verdict line on top; in survival the same limits hurt you, each on its own: amber a point every 20 s, red a point a second, ADR 0334; the air you breathe is the room's own, so a fire in a closed room fills it with CO2 and smoke, and water over your head presses on you, ADR 0335), from the server's whole air of the body (fires and furnaces burn its oxygen to CO2), and every liquid on it together and by kind (the seas and lakes, what was poured or taken, lava where it is stored); acts `globe:mode` (the next view), `globe:mode:<view or picture>`, `globe:pick:<name>` (that row of the list), `globe:list:<rows>` (scrolls it), `map`, `globe:zoom:<f>`, `globe:zoomto:<z>` (1 the globe, 0 the whole system), `globe:focus:<body>`, `globe:spin:<dx>:<dy>`, `globe:click`, `click:<k>` the k-th button; space swims up in water, ADR 0020; T chats, / runs a command (Tab completes it from the list /help prints, one list for both); while the chat is open the pointer is free, the wheel scrolls back through older lines and a line with a place written x,y,z (a volcano's) is marked green and underlined, a click on it goes there in creative (`/goto x,y,z`, Terra's ground over that direction, `/goto x,y,z h` h metres over it to watch the whole planet; acts `chatwheel:<n>` scrolls n rows back, `chatclick` clicks at the pointer); /time (the sun time where you stand, on any body, and on Terra the season there ("no season" within 10 degrees of the equator), which the top bar shows beside the temperature too: /time set noon is noon there; `/time set storm` goes to just before the next dust storm on Mars, acid rain on Venus or hurricane on Titan; in space the spawn's clock), /playmode, /give,
  (roles, ADR 0262: on singleplayer every command is yours; on a dedicated server, for now, too (ADR 0271); started with `roles=1` only an operator's, and any other
  player plays survival with /help, /look, /journal and /time (read, not set) alone; the server's console makes one:
  `op <name>`, `deop <name>` (in survival again at once), `ops` lists them, kept beside the save as `<save>.ops`),
  /place <block> [face i j layer], /structure <name> [seed] (a file of data/structures five blocks ahead, ADR 0052), /grow [tree] (that tree grown on the ground five blocks ahead; alone, every sapling within 32 m grown now; ADR 0417),
  /meteor [ahead] [size] [speed] [angle deg] (size and speed with a unit or none, the developer 2026-12-03: a plain number is metres and m/s; `30cm`, `2m`, `1.5km`; `250m/s`, `20km/s`, `3600km/h`, e.g. `/meteor ahead 10km 2km/s`) or /meteor [ahead] destroyer (ADR 0230, 0338; the destroyer, an iron 0.37 of the radius across at 20 km/s on the 4 km planet, past its binding energy: a front of fire runs round the planet in 40 s and melts its surface, builds and life with it, what lies 8 blocks deep or more lasts; lava seas fill the low land under a dark red sky, and it cools from the peaks down over 20 days, 10 hours, until the seas are back (`/time add 18000` half way, `/time add 27000` all crust, `/time add 36000` over); until then the open air chokes and burns within minutes, 8 blocks deep under a roof is safe, and the lava's fresh crust breaks under who stands still on it; with a ring of debris in the sky, ADR 0404, draft-molten; off-screen `acts="1:say:/playmode creative,2:playtest:15"`, which strikes 30 s after; sizes 0.3 m to 100 km, ADR 0351: a crater past the blocks' 100 m reshapes the land itself, a bowl a fifth as deep as wide with a raised rim (ADR 0404: its melt is its floor, glowing ground that cools to rock; loose stacks and debris within 2 crater radii are buried, a death pile stays), e.g. `/meteor ahead 60 2500 60` a scar 757 m across and 151 m deep: a meteorite of iron-nickel at the crosshair, or `ahead` 60 m on the ground before you, creative's or a spectator's; it comes in from beyond the point, towards you, on a real path by gravity, seen for 5 s as a fireball, and strikes the first thing in its way (build in its path and it hits that, ADR 0343), and digs a crater by the impact scaling law, about 11 m in stone and 20 m in dirt for the default 1.9 m at 1000 m/s, 30 degrees up (ADR 0345: one law, the ground's strength holding small ones; a slow one, `/meteor 1 5`, is a rock dropped that meets the ground whole and lies there as iron-nickel, at 30 m/s it crushes a pit and lodges in it): the bowl a fifth as deep as wide with the impactor in its floor, 160 blocks of what was dug thrown as bodies, the rest laid as the rim and a blanket out to 3 radii, deepest nearest, trees flattened under it; its heat melts ground into the floor as lava by its energy (about 1 m³ at the default, a glowing pool of some 20 m³ at a real meteorite's 12 km/s: `/meteor ahead 1 12000`) and kills every creature within 2 crater radii; the chat counts it; F10's meteorite row and `run=impact` set it off), /body <n 1-8> [block] [build] (ADR 0226, 0227: an n-cube rigid body dropped a few metres ahead: debris snaps back into the grid at rest, a build stays a body and is saved; until then you stand on it and ride it as it moves, left click breaks its block (held for its dig time in survival, a fitting tool wears a use, ADR 0247), right click puts the block in hand on it), /spawn <creature>[:speed] (a row of data/creatures.toml walking in place ahead: this player's preview, ADR 0053; `/spawn <creature> live` a real animal, ADR 0083: herds by biome from `data/herds.toml` (`/spawn fish live` only aimed over water 1.5 m deep, ADR 0299), bots' `report` lists the animals near), /goto terra|luna|mars|jupiter|sun (mars in a world of generation 5 on, jupiter 6 on: its cloud tops; creative's `/goto x,y,z` a place on Terra), /timewarp (. and , step it; the heat of lava, water and ice runs by it too: water freezes to ice under freezing air from the top down, ice melts back to its block of water in warm air or beside lava, water on rock over its boiling point boils off, draft "Water freezes, melts and boils"), /erupt (fills the nearest live volcano's chamber to bursting, so it erupts by the rule the next second: a world of generation 10 on; its melt over its rest, 1 % of the chamber, pours as lava at 20 m3/s from a vent on the flank, 8 m under the outer lip of the crater's lowest rim, runs down the cone and freezes to basalt, throws 4 glowing lava bombs a second (24 in flight at most) that trail smoke and cool to scoria 70 m out as they fly (one landing hot splashes its cubic metre of lava, ADR 0243), with an ash plume, a glowing lava fountain and a rumble heard within 3 km (the plume seen within 6 km, ADR 0220); every live volcano does so by itself about every 3 game years, with a chat line when its chamber nears bursting, when it erupts and when it is quiet again; off-screen: `acts=1:say:/erupt` in `run=play`, or `erupt=t` (seconds after loading) in any run, e.g. `run=stand length=3 planet=768 seed=3 save=0 at=-0.327,-0.938,0.116 eye=70 pitch=-89 time=900 erupt=1 capture_ms=8000 capture_w=1280 sheet=out/eruption.png`; `technoape-server report=1` lists each live chamber's fill, what its plug holds, its pressure and the years to its next eruption), /heal, /feed [n], /hurt <points> (the hurt show wounds, up to 6, each where its blow landed (ADR 0348), and flash red for 0.4 s, flinch and cry out when hurt again, ADR 0229, 0349; F5 shows your own; the dead fall onto their side, lie 3 s and go in a white puff, ADR 0231), /journal (lists the journal's entries by name; every one is readable from the start, draft ADR journal-open), /players (who is online, anyone's to ask; bugs/2026-11-30_19-46-31)
  (survival's health and hunger, ADR 0040: impacts hurt, hunger drains, the bars over the hotbar are
  survival's; left click on an animal within 4 m hits it (a fist 1, the hand axe 4; a hare dies in one axe blow, a deer in three, a boar in four and charges and bites back; killed, it leaves raw meat to eat; ADR 0211); a cooking fire (two loose stones and two twigs crossed in the 2 x 2 grid, placed; right click opens the crucible's window; fuel in it waits unlit until lit: tinder is two plant fibre side by side in the 2 x 2, a bow drill three twigs and a plant fibre (`/give bow_drill`, `/give tinder`), and right click with the drill in hand on a campfire or crucible with fuel lights it at once, using one tinder from the fuel slot or the pack and a use of the drill (20 uses; a crucible only with work in it); the flint and steel (a flint beside an iron ingot by hand, 64 uses, `/give flint_and_steel`) lights the same at one right click with no tinder, on a fire with fuel or on anything that burns, with sparks and a strike; lit, it burns its fuel on its own, keeps lighting the next while its embers are warm and is out once burnt out and cold (ADR 0283; a bot: `hold k` the drill, `strike dx dy dz` on the fire); fire spreads (ADR 0286): the drill struck on a log, leaves, planks or anything else of wood or plant sets it alight (a tinder in the pack used, the drill worn a use) (a burning cell is the glowing `fire` block; a log burns about 75 s and leaves ash, leaves about 10 s, to air), and it spreads to what burns beside it, mostly upwards and downwind; lava beside wood lights it in seconds, a lit campfire only what hangs right over it, rarely; water beside it or rain on it under the open sky puts it out; feet in or on fire lose a point of health every 0.3 s, but the cell you stand in never catches; water or rain keeps a cell from catching again for 10 s; digging a fire puts it out and gives nothing; off-screen, a tree by lava: `run=stand length=2.5 save=0 planet=768 eye=14 pitch=-89 falls=1 fx=1 fxedit=0.5:4:0:0:log,0.52:4:0:1:log,...,0.9:3:0:-1:air pour=3:3:0:-1:lava capture_ms=5000 sheet=out/fire.png` (fxedit with falls=1 builds the tree through the server; place= is the client's alone); it warms who stands by it, and raw meat in it cooks to cooked meat that feeds twice as much; a bed of leaves beside it is a sleeping place; ADR 0251); right click with a food in hand (berries, a mushroom: `feeds` in `data/items.toml`) eats one, not when hunger is full (ADR 0210), and empty hunger starves to death; breath, needs.md: a pale bar over health's only while it is short, 30 s with the head under water or above the air (1,500 m; Luna has none), 10 s buried, then a point of health a second, to "drowned", "ran out of air" or "was buried"; 2 s of air brings it back; at 0 health the death screen's `click:0` respawns; death's cost, draft: what was carried lies in a pile where the ape died, a bone-white "Death" waypoint on it until it is emptied; right click with an empty hand on a leaves block with a torch beside it, two empty cells over it, out of the water and in sight claims it as a sleeping place (after a pick-up there) ("you will wake here", a green "Home" waypoint), and a respawn wakes there while it stands, else at the spawn), /help; /sound <name> plays a row of `data/sounds.toml` (ADR 0032:
  simple farming (ADR 0285): wild potatoes (temperate woods, grassland) and wild carrots (cold forest, grassland, tundra) lie rarely on open ground, spring to autumn (all year near the equator), taken by hand for 1 to 3; a potato or carrot in hand is food (right click eats it, held it eats on until full) and its own seed; a hoe (flint: two flint, fibre and a stick at the workbench, `["FF", " R", " S"]`; copper or bronze: a cast hoe head over a stick, the crucible's `hoe head` cast from one ingot; `/give flint_hoe`) right clicked on dirt or grass with its top open tills it into farmland, a use a till; a potato or a carrot right clicked on farmland plants it (one used) instead of eating it; it is ripe in about a day in its best seasons (potato spring and autumn, carrot spring and summer) and about two in the others (near the equator, without seasons, always about a day); air under 0 C or over 32 C stops a potato, under -4 C or over 28 C a carrot, until it is over (wheat grain, corn, turnip and pumpkin the same way, each tip telling its seasons and air: `/give wheat_grain 9`, `/give corn`, `/give turnip`, `/give pumpkin`; wheat grain comes of the wild wheat and is no food: three bake into a bread at a fire); broken (left click, at once) a ripe one drops 2 to 4, an unripe one its seed; farmland dug gives dirt; the stages are blocks, `potato sprout`, `young potato`, `grown potato`, `ripe potato`, the same for carrot, and `dead crop`, for `/place` and `place=`;
  a recording `data/sounds/<name>.wav` replaces the code-made one; a painting `data/textures/<block>[_top|_side|_bottom].png`
  replaces a block's pattern, live within a second, a refused file named on stderr (ADR 0045; `textures=dir` reads another folder); a model `data/models/<name>.toml` (ADR 0047, voxels of 1/8 m)
  is drawn where a block row names `model =` and in hand for a block of its name, live the same way (`models=dir`; `model=name[:clip]` on any run
  stands one 3 m ahead; `run=models n=` the benchmark); a sound row may be made `from` bases (other rows, the `base.*` set, or
  `data/sounds/base/<name>.wav`) through a `chain` of steps with a per-take `spread` (ADR 0048, the file's header), and
  a running game makes a changed `data/sounds.toml` or `data/sounds/` again within a second (`sound_dir=dir` reads both from another folder); `sounds=1` prints every sound in numbers (its bases, chain, `ms`);
  off-screen runs are silent unless `sound=1`, and a play run's JSON counts what it played under `audio`); Tab completes a command, the arrows pick, else the up arrow
  recalls the last line; every text field (the chat, F9's form, a menu's name or number, the recipe list's search) takes the left and right arrows, Home, End, Delete, Ctrl with the arrows, Backspace or Delete by words, Shift to select, Ctrl+A all, Ctrl+Z undo (a word at a time), Ctrl+Y or Ctrl+Shift+Z redo, Ctrl+C, X and V the clipboard (by the layout's letter: AZERTY's A is Ctrl+A); the field opened last has the keys, so F9's form over the recipe list takes them (bugs/2026-11-29_15-21-22; off-screen `acts="5:f9,6:type:x y,7:key:ctrl+shift+left,8:key:ctrl+undo"`: `key:[ctrl+][shift+]left|right|home|end|back|delete|all|undo|redo|copy|cut|paste`); in creative (/playmode creative) space twice flies, the wheel its speed (not the hotbar) up to
  10 km/s (ADR 0073); `/playmode spectator` (draft "Spectator mode", 2026-11-24; `/playmode survival` or `creative` leaves it,
  `/playmode` alone names your mode): you fly through blocks and fluids along the look, no gravity, no harm, hunger or
  breath, the wheel sets the speed; you cannot dig, place, pick up, use or move items, the herds ignore you and no other
  player is sent you, nor `/give`, `/place` or `/structure`; leaving it (or quitting in it) stands you on the open ground of
  your column, out of a cave or the air, unhurt (over a gas body or in space: where you went in); leaving it for creative keeps you
  flying where the camera is, unless that is in a block; the HUD drops the bars,
  the held block and the hand;
  off-screen `acts="0.5:say:/playmode spectator"`, a bot `say /playmode spectator` (its `report` gains `"spectator"`); the panel at the top names what the crosshair is on: a block with its live readings, one word a value in a colour of its kind (Shaft +3000 W, Wire -180 W, Steam 12 bar, Water 60%, Heat 422 °C from 50 °C or at freezing, Needs, Blocked, Stage 2/4), a fluid, or a creature with its health left of its most and a bar; F3 a few numbers (frame, tick, place, biome, time), Shift+F3 all of them (acts `f3`, `f3all`), the overlay of
  numbers in groups: Performance, Simulation, Position, Ground (biome, rock province, the rock's heat at the feet's layer,
  the fluid at feet and eye, snow in eighths, the generation and map version), Sky (the clock, the local
  sun time and season on Terra, with "polar night" or "polar day" where Sol does not cross the horizon that day, Sol's height, Luna's phase, lit share, elongation and height), World (air, weather, `Felt`:
  the felt temperature at the eye, the air's and the mean radiant temperature; field, seed, sizes), Player; Position's
  `Looking at` the look-at panel's lines; the compass has the ground's name in a tag at its right (the biome, Luna's,
  Mars's or the icy moon's kind of ground, else the rock province; none on a gas giant), for 6 s when it changes; the line under the compass says the world and the season for 6 s when they are new, and the felt temperature at the eye only while it gets through your clothes or suit (bare: under 10 or over 30 °C; F3 has them all; the setting `Coordinates in creative` puts those there), `-4 °C` (the
  operative temperature of the air and the heat of lava in sight within 48 m, by 384 rays a few a frame, a set in about half a second;
  a wall blocks it; in lava, the lava's), worked out four times a second; the look-at panel
  under the compass names the block or the fluid (the sea's water, a river, lava, oil) the crosshair meets first, with its
  heat (only when hot or freezing) and, for a fluid, its depth; a layer of snow (or ice short of a block) on the ground is named; snow
  in layers (ADR 0189, "Snow and ice in eighths") builds where snow falls under freezing air within 16 m of a player, eight eighths a snow block stood on; in a
  layer one sinks to the ground and walks slower (half its depth's share: 3 eighths 0.81 of the pace); digging the cell over a layer takes the layer, no item; `/weather snow` and `/timewarp 1800` build eighths in seconds (an eighth in about 11 s at that warp); a run's JSON carries `"felt"` and `"look"`, a
  bot's `report` `"felt"`; F7 the overlays (`docs/design/overlays.md`; also Esc, Overlays): a page to switch on what you want to see over the world, power, turning shafts, pipes, belts, machines, gases and heat, which then stays on while you walk and build until you switch it off there; a pane at the left says which are on, what their colours mean and which key changes it; look at a cable with Power on and the pane says what its network makes, uses and has stored (off-screen `acts="4:overlay:power"`, and so `turning`, `pipes`, `belts`, `machines`, `gases`, `heat`: each switches; `overlay:off` all off; `overlays` opens and shuts the page); Gases (ADR 0337) is the gas near you drawn in the world as translucent boxes, seen through the ground, within 24 m and updated once a second, a box where a gas is well over the air there: oxygen green, CO2 dark red, nitrogen light red, argon purple, steam pale blue, smoke brown, more solid the denser; every other open cell within 8 m a faint box of one gas of the air, in the odds of its mix (Terra: mostly light red with green), grey for vacuum (Luna, Mars), fading out with distance; a legend at the left says which colour is which gas and how much of each is in front of the block you aim at, or at your eyes with none in reach (%, ppm, smoke in mg/m3), and the pressure there in kPa; `gas_alpha=0.05` on the command line sets how solid the air's boxes are 4.5 m away, nearer ones more (off-screen `acts="4:gas"`; `/ignite 8` by a tree or a meteorite shows it); F1 the console (the Console key, ADR 0281): the game's output over the world or any menu, the newest line at the bottom, the wheel scrolls, F1 or Esc closes; a line at its bottom types a command or a chat line as T does (Enter runs it, the up arrow recalls, Tab completes) and the chat's lines and replies show in it too (bugs/2026-11-28_22-34-37; off-screen `acts="3:console,4:type:/time,5:enter"`); it holds the last 2,000 lines when the game was started with nowhere to write (a double-click), and says the output goes to the terminal when one started it (the exe is a windowed program: typed in cmd or PowerShell without a pipe or redirect the prompt comes back at once and the output lands under it; off-screen `acts="3:console"`; `boot=1` shows the boot loading screen off-screen too); F9 a report: a form that asks what it is about (Bug, Gameplay, Looks, Sound, Balance, Lag or Idea: Tab, Shift+Tab or a click; `client/src/report.rs`) and takes your words; Enter saves `bugs/<UTC time>/` with them, a screenshot, where you stood and the game's state (Bug, Looks and Lag with a copy of the save too) and adds a line to `bugs/reports.md`, the list of them all; off-screen `acts="5:f9,6:about:idea,7:type:x,8:enter"` (a crash writes one too: `bugs/<UTC time>-crash/crash.md` holds the panic, where, a backtrace, the console's last lines and the F3 state and chat as noted the second before; the server and the bot write theirs under their own `bugs/`; `crash=1` panics on purpose to see it; a freeze writes `bugs/<UTC time>-freeze-<loop>/freeze.md`: the frame thread 5 s without a frame or the server's tick 10 s without a tick (`watchdog=` seconds, `0` off; the dedicated server's own `watchdog=`, 10 by default) gives which loop, how late, every thread's stack and the noted state, and a "Recovered" line if it comes back, with `{"freeze_recovered":...}` on stderr; `freeze=7` makes the frame thread sleep 7 s once, 3 s in, to see it; the freeze watchdog, ADR draft); F8 saves the last 30 s as a GIF clip to `clips/<UTC time>.gif` (480 px wide, 12 fps, a moving clip about 10 MB; the chat says where; off-screen `acts="30:f8"`, and any run's `gif=out/x.gif` writes its last 30 s when it ends; ADR 0228); F10 the playtest menu, the sky's sights found in the orbits from now (draft 2026-11-24): a total and a partial eclipse of the sun from Terra, a total and a partial eclipse of Luna, Terra over the sun from Luna, the gas giant's moon over the sun from its cloud tops, and Luna's eight phases; each sets the clock and puts you 40 m over where it is seen (a total eclipse of the sun 20 s before), looking at it, a survival player as a spectator (`/playmode survival` to go back), and a chat line says what, when (day, hour, world time) and where to look; a phase is never one in an eclipse; off-screen `acts="1:playtest:<row>"` (rows from 0, in the menu's order); row 14 is the big meteorite (bugs/2026-11-29_15-27-54; the small one 60 m ahead is gone, ADR 0338): `/meteor ahead 6 400 20`, and you stood as a spectator 300 m to the side of its path, 120 m over the strike (higher over a hill), turned to its strike, so it is seen crossing the sky to the ground (on Luna too; a fireball and its impact are told within 6 km); `run=impact` is a played run with no save that sets it off 4 s in and ends 30 s later (add `gif=out/x.gif` to film it; on the moon: `run=impact acts=0.5:say:/goto luna gif=out/x.gif`); row 15 is the planet destroyer (ADR 0338): `/meteor ahead destroyer`, an iron 0.37 of the radius of the body you stand on across (20 km/s on the 4 km planet), 60 degrees up, seen coming for 30 s; you watch from 1.5 km off its path, 600 m up; `run=impact destroyer=1` sets it off 4 s in and ends 130 s later, the dust up (a GIF keeps the last 30 s: `seconds=60` films the strike and its crater forming); rows 16 to 32 run a command, the server's reply in the chat: the nearest live volcano erupts (`/erupt`), the weather forced clear, cloudy, rain, storm, windy or snow, or the air's own again (`/weather`), dust that darkens the sky (`/dust 1e7`), fire round you (`/ignite 8`), a dev laser, dev heat gun, space suit, oxygen tank or portable boiler (`/give`, not as a spectator), and to Luna, Mars or home (`/goto`; in survival wear the suit first, the vacuum kills); `/heat <K>` lays K more warmth on the whole planet's air (`/heat -20` colder, `/heat 0` the sun's own again; it settles over a few game hours, a time warp speeds it; not saved; ice sheets stay at their melting point; bugs/2026-11-29_15-18-00); `/dust <kg> [reach m]` lofts kg of fine dust into the air's upper layers over the columns within reach of you (3000 m if left out; nearer ones more), as an impact's would (ADR 0339): its optical depth (3 m2 a gram) dims the sunlight on the ground by exp(-depth), so the ground cools under it, and the sky over its column turns a dark brown grey and the land's light with it (seen at the air's next step, up to about 10 s of game time); the wind carries it and rain washes it down; `/dust 1e5` gives a depth of some 30 overhead, `/dust 1e7` night at noon; saved with the air; `/ignite [r]` sets alight what burns within r m of you (1 to 16, 3 if left out; a dev command to try and film fire: a burning block stays itself, its flames on it, bugs/2026-11-29_15-09-43; off-screen `acts="1:say:/structure oak,2:say:/ignite 8"`); Esc the menu: Your ape changes your species and the colour of your fur, with a picture (`/look` does the same; [draft], 2026-12-26); Settings opens one screen of its own (2026-12-18): a panel with the pages as tabs along its top (Display, Graphics, Controls, Keys, Sound,
  Accessibility; a click on one, Q and E, or the act `tab:<k>`, `tab:next`, `tab:prev`), a search on top of every page (it finds settings and keys on all pages, by a row's name, an option or a key's name, each page's under its own heading), the page's rows on the left under headings (none folds; the wheel scrolls), each a label and its value in one column (a choice `< value >`: a click or its right arrow the next, right click or its left arrow the one before; on/off a switch; a slider a bar and its number, dragged or the number clicked to type one; a key row its two keys, the second cell or a right click the second key), and on the right what the lit row does, what it costs on the Graphics page, its options with the current one marked and its default; Done or Esc goes back to where Settings was opened from (the title or the pause menu); in a world a calm piece of music of two to three minutes comes now and then, each world with its own track (`data/music.toml`), the first a minute or two in and then 3 to 9 minutes of quiet between, its level the Sound page's Music slider (the title's music too; 0 silences it; `/music` in the chat plays this world's now, `/music mars` that one; `cargo test --release -p client music_sample -- --ignored` writes them all to `out/music/`); Accessibility's Outline colours draws the aimed-at outline as a moving rainbow, a still one or plain black (bugs/2026-11-30_19-45-27); Accessibility's Interface scale is Auto by default (100 % at 1080p, 150 % at 1440p, 200 % at 4K) or a fixed 75 to 200 %, and the inventory ticks on hover, knocks on a lift and a set-down and swishes open and shut, ADR 0274; hurt under 40 % health you limp, hear your heart and the screen's edge beats dark red, felt cold frosts the edge and heat warms it, the teeth chatter every few seconds while the cold shakes the view, a sprint's pant is a soft breath (none in creative flight; bugs/2026-11-30_19-21-09, 19-36-33), a round sign over the vitals shows the core body temperature (ADR 0296: a snowflake icy, a pale blue orb cold, amber warm, a flame hot, nothing while you are well; it flashes when the level changes and shakes icy or hot): the felt temperature pulls it over minutes outside 10 to 30 C, and under 35 C or over 40 C it pulses and costs a point of health every 5 s; a word beside it says how it is unless you are well; up right of the sign the radiation readout (Luna features 5 and 6, `data/radiation.toml`): the dose in mSv and its rate a game hour, yellow, orange from 500 mSv, red from 1 Sv (a point of health every 20 s; from 4 Sv every 5 s), shown where the sky lets some through (Luna, Mars, space; Terra's air and field leave none), and a solar storm under it: one in each 10 game days at a time from the seed, told in chat and on the HUD 180 s ahead, then 4 game hours at 50 times the rate, counted down; get under rock (a lava tube's roof, or dig 2 m down: 5 m leaves nothing), where on an airless body the felt temperature is the rock's steady one too (no new key or command: `/time add` jumps the clock to one); clothes keep it up in the cold (ADR 0298): the inventory's Clothes 2 x 2 under the ape (head, chest, legs, feet; shift-click puts clothes on their part; worn ones show on the figure, yours in F5 and the inventory and the other players' to you, ADR 0300), the warmth they keep beside it, fibre ones of plant fibre, leather ones of leather (a killed deer or boar leaves hide, a hide under any knife makes 2 leather), a furnace glows red to white with its heat, the journal (J) has a page under RECIPES for every item that can be made, and a tool in hand wears down at its head, ADR 0276; Display and Accessibility's Head bob and sway, 0 to 100 %, scales the first-person camera's bob a step, sway a stride, dip on a landing from a fall and shiver below -2 C felt, ADR 0263; under 5 C felt your breath shows ahead of you, quicker running; past 10 s of sprint you pant, heard and felt, until rested; your steps leave prints in sand, dirt and snow (two a stride, the last 48, gone after 90 s), a sprint's step or a landing on sand or dry dirt kicks up its grains, and a step wading rings the water round your shins, ADR 0266; birds call round you by day, most at dawn and dusk, and crickets on warm nights where grass and plants grow, both still in rain, cold, caves and space; the wind gusts and drops under cover, and your steps are louder the faster and crunch on snow, ADR 0268; calm animals within 14 m turn their heads to watch you, a scared one cries out and its herd near runs with it, and digging or placing within 8 m of one startles it into flight, ADR 0269; standing still your view rises and falls with a slow breath, and a standing animal with nobody to watch looks about now and then, ADR 0270), every key rebindable (Keys: grouped, searchable, a shared key red), kept in `settings.txt`, ADR 0023 and 0028; `dump=1` prints a
  settings file's meaning as JSON). `acts="t:action,..."`
  scripts those inputs off-screen (ADR 0017; `say:/time set noon`, `f3`, `f9`, `type:text`, `tab`, `enter`, `esc`, `click:1`, `point:x:y`, `yaw:deg` turns the body that many degrees, `pitch:deg` sets the look up or down, `size:w:h` resizes the window as a drag of its edge does (a played window is resizable; the UI follows at any size, ADR 0279), `C`/`c` the zoom, `next`/`prev`/`go`/`nudge+` the menu by keys, `bind:KeyW`, `key+:KeyW`/`key-:KeyW` a real key through the bindings;
  `lines=stdin` runs each line another program writes to the game as if typed and sent (the Studio's Try in game),
  `seconds=` ends a play run, `stream_log=1` prints the streamer's state every 30th frame as a JSON line on stderr (`stream_t`, chunks missing, holes, requests, jobs in flight, slots: how long a /goto's ground takes), `settings=out/x.txt` keeps the real settings out of it), and a
  filmstrip shows the result.
- The star telescope ([draft], Steam Age: glass, three bronze ingots and two sticks, `["GBB", " B ", "S S"]`): placed, right click
  looks through it (the handheld telescope's zoom with no button held, 16x at first, the wheel 2x to 64x, the mouse aims, a clock
  drive turns the view with the sky so what you aim at stays put, the feet stay still; right click again, Esc or a step of 3 m away
  leaves it); held left click on Luna for half a second names her rock province there and the
  minerals that form in it, from her baked map ("Luna, kreep terrane: merrillite pocket (thorium)"); a meteorite coming in is boxed
  where it is, with "will land near 2.4 km north-east in 40 s" in the band at the foot of the view, under Luna's line. Off-screen: `acts="2:playtest:10,6:say:/place star
  telescope,7:mount,8:glass:24,9:L"` (`mount` looks through the star telescope under the feet; F10's "Luna full" row first).
  Meteorite falls ([draft]): `falls` in data/bodies.toml (Terra 4 a year, some 27 hours of play) by themselves, from the seed and
  the clock, seen coming 60 s from space; on land, never within 100 m of a bed, a chest, a furnace, a crop or any block put; each player who saw it is
  told "a meteorite fell 1.2 km south-west of you". Its crater holds meteoric iron (an iron pick; the bloomery: 2 iron ingots a
  block), one in three a lump of taenite too (the blast furnace: 2 nickel ingots and an iron ingot); nickel makes the
  nickel-iron battery (5 kWh, 4000 W). `/meteor` leaves meteoric iron now too. `/fall` (creative or spectator) sets the clock a second before the next fall and tells you where it will land (`/goto` takes the place); on a world without air it brings a shower of them to where you stand, 25 s ahead, red rings where they land (`data/strikes.toml`); filmed from 1.5 km: `planet=6144 seed=1 acts="1:say:/playmode creative,2:say:/goto 3567,-2340,778,4:pitch:12,4.1:yaw:57,5:say:/fall" seconds=74 gif=out/x.gif`.
- The map zoomed in all the way (ADR 0609) shows every block: each column is a square in its top block's colour, your base's floor plan with it.
- The minimap (ADR 0598): the blocks round you at the top left, north up, you in the middle, with your waypoints and the other players. Settings, Accessibility, "Minimap" turns it off.
- The clock: the time where you stand, on the minimap's corner, and at its foot how long you play until dusk or dawn (orange in the last three minutes of light). With the minimap off it stands in its place. Settings, Accessibility, "Clock" turns it off.
- The map's Factory view (ADR 0592): P opens the map on it (P, M or Esc closes; its key along the top and Tab reach it too). At the right: how many machines
  of the planet work, which stand still and why, and what is made and used a minute; on the globe a red square on each that stands still.
  On top stands what to mend first: a red row that "holds up 34" is a drill, a machine or a generator that 34 others wait for, straight or further down the
  line. An orange row only waits for a red one: mend that and it goes on by itself.
  Click a row to see its nearest machine on the map and have it marked in the world until you are there. Another planet's factory:
  its row in the list. The wheel goes through a list; click an item for its graph over 10 minutes, 1 hour or 10 hours, how much was ever made of it, and
  which machines wait for it; and which machines make it and use it, how much each kind: click one to find the nearest. "Too few make it: build more"
  stands there when all that make it work, all of it is used and others still wait. When all your machines together have made and dug 1 000 things a card says so to
  everyone, and again at each ten times that. The watts at its top right open the same page for power: made, used, how long the batteries last, and what takes the most.
  "Materials" on an item's page: set how many you want a minute with - and +, and it lists the materials that takes a minute, step by step down to the ore.
  It goes by the machines you already use; fuel and power are not in it.
  "Lay out" at the item or at one of its rows ([draft]) puts the machines you still miss for it in your hand as a blueprint, in a line with chests, belts and sorters: set it down as
  ghosts, build them, bring one cable to it and fill the chests it names. The missing steps before it come along, a line each, the belt of one feeding the next:
  copper wire is five lines from chalcopyrite rubble on. Where two missing things meet, one is made there and the other goes in a chest. Not for fires, sun
  furnaces and what wants water to cool it, a vacuum pump or another world's air. It can be turned, not flipped: a sorter only gives to its left.
  Off-screen: `acts="1:say:/start compute,6:factory"`, `globe:mode:factory`; `factory:plan:9` the open item's plan at 60 a minute, `factory:lay:1` its second row laid out; `factory:0` clicks the first row,
  `factory:item:iron ingot` opens an item and `factory:item:power` the power, `factory:span:1` shows its hour, `factory:rows:8` turns the list.
- Signal lights ([draft]): every machine has a small light on top. Green: it works. Amber, slowly breathing: it waits (nothing to do, or full; a battery or flywheel: nearly empty). Red, blinking twice: it is stuck
  (no power, a missing part, no water). By night they, your lamps, fires and lit windows are seen from the air and from orbit. `glints=0` on the command line leaves all
  of them out, to compare; F3 counts them.
- Alarms ([draft]): a factory far from you that loses its power, or stops making something it made by itself, says so once ("Mars has no power"); P within
  30 s goes there: into your player drone when one stands there, else to the map over the machine. What is still wrong stands in red under its world in the
  Factory view: click goes there, right click lets it go until it has worked again. Off-screen: `alarm:Mars,alarm:Luna:titanium ingot` shows two
  that are not real.
- The camera drone ([draft], Electric Age): a `drone dock` at a base on any planet or moon keeps one drone; right click on a `drone
  console` with power (150 W by wire) and you fly it, its camera your whole view, from any other planet too: the walk keys fly, jump
  and crouch climb and sink, sprint is fast (9 and 26 m/s), the mouse looks, left click is its lamp, the wheel takes the next
  drone, H sends it over its dock, right click or Esc leaves it. It keeps within 400 m of its dock (1200 m with a
  relay satellite over that planet), stops at blocks, and flies 15 minutes on a
  charge; left, it hangs where it was, and a dock with 200 W charges it, wherever it hangs, in under four. Your body stays at the console: harm, a step
  away or the power gone brings you back. It looks and flies only, it touches nothing. Others see it. Off-screen: `/give drone dock`,
  `/give drone console`, `/goto luna`. The map's Land view lists every drone: **Look through it** on its card works at a drone
  console with power, and from anywhere once a relay satellite is over the drone's world.
- Factories from the helm ([draft]): between two worlds a ship's own radio reaches every base. Right click at the helm and you are at a drone:
  the one you used last, else a player drone before a camera drone, of the world you left first; the map's Land view picks another. No console and no
  satellite needed, and anybody aboard may, out of their chair. L in a camera drone opens the blueprints, and you lay them out from the air for the robots to build.
  X (player drone) or right click (camera drone) is back to the helm. A card tells you a minute before the world ahead, at 20 s you are back by yourself, and at once
  when something breaks aboard that no robot mends. Off-screen, in creative: `/place robot station`, `/place player drone` some blocks on, `/stage trip Luna`, then `acts=` with `R`.
- The player drone ([draft], Venus): place a `player drone` at a base on any world, within 32 m of a robot station. Open the map's Land view
  at a drone console with power, or anywhere once a relay satellite is over that world, pick the drone and click **Take control**; beside
  its pad, right click. You mine, build, craft and work machines there as on foot, with slots of its own (it wears a pack, no clothes or armour); its first slot holds its arm, a
  steel pick, axe and shovel in one that never wears out. The walk keys fly, jump and crouch climb and sink, sprint is fast (6 and 12 m/s).
  It stays within 32 m of the robot stations linked to its pad. Its lamp goes on by itself at night and under a
  roof. X leaves it: it hangs there and keeps what it carries. Your body waits,
  unharmed. Off-screen: `/give player drone`, `/give robot station`, `/give drone console`.
- The rover (ADR 0627, Space Age): put it down with the place button where three by two blocks are free, right click to get in; a friend takes the other
  seat. The walk keys drive, jump brakes, left click is its lamps, crouch gets out, F5 shows it from outside. The keys of whatever you drive, fly or steer stand at the left until they have stood there for 20 s, then only how you get out; a tap of G (act `keys`) shows them all, to stay, and another folds them. Right click on the crate on its back
  opens it (27 slots); left click takes the rover up when the crate is empty. It drives up one block, not two. On the smallest moons (Phobos, Deimos, Nereid) it goes slower, for at full speed it would leave the ground for good. 12 km on a full battery (over the hotbar stand how far it still goes and how fast it drives); its roof fills that in
  the sun, a `rover charger` (2 kW by wire) within 5 m in a minute and a half, and an empty one still crawls. Park it in a ship's cabin to take it along. It is solid: nobody walks
  through it, another rover stops it, and from 4 m/s on it throws who is in its way (a friend is not hurt, an animal is). Players and animals shoulder each other aside softly, so a friend in a doorway never holds you up
  and nobody is pushed off an edge.
  Off-screen: `/give rover`, then `acts=` with `R` on the ground, `R` on the rover, `walk`, `jump` to brake and `steer:0.5` (left).
- A flat-world scene of pipes, cables, clear pipe states or boiler parts, framed and scored (a sheet with only grass fails rather than
  passing): `python -I tools/scene_shot.py --scene pipes --out out/scene-pipes.png`, `--scene clear` for a 3 x 3
  window patch, `--scene clearline` for a clear line between copper caps, `--gif out/scene-pipes.gif` for the game's clip, `--model "copper pipe"` for one model, `--close` or
  `--auto` for a nearer or busiest pose. Its
  `--check` validates the place strings and that a lawn scores nothing without running the game.
- Bots (`technoape-bot`), the BlockCutter (ADR 0420): `design <name> <shape>` saves a design, `cut <shape>` cuts the block in the crafting grid's first cell at an open cutter, `placecut dx dy dz` places the piece in hand there, `designs` reports this player's designs; a shape is a preset (`slab`, `stairs`, `vslab`) or a design's name followed by steps `rx ry rz` (a quarter turn) and `fx fy fz` (a mirror); a `block` line carries `"cut":{"block","turn","cubes"}` for a piece.
- Building and decorating (ADR 0419; none of it is in the journal: find the recipes in the item list, R over an item): placed with right click, used with right click, dug as any block, `/give <name>` for each. **Fences and openings:** `wooden fence` (planks and sticks, `PSP / PSP`, makes 3), `wattle fence` (sticks and plant fibre, `SFS / SFS`, 3), `palisade` (three logs one over the other, 3; taller than a block), `stone wall` (six loose stones, `RRR / RRR`, 6), `copper railing` and `iron railing` (ingots, `III / I I`, 6): each joins the fence, wall, railing or gate beside it and a whole block beside it, and no animal hops over one (the body meets it as a whole block: you can still jump onto it). `wooden gate` (`SPS / SPS`) and `wattle gate` (`FSF / FSF`) go down across the way you look; right click swings both leaves open, and shut again (not while someone stands in it). `wooden trapdoor` (six planks, `PPP / PPP`, 2) and `iron hatch` (four iron plates) are the lid of their cell, hinged on the far side as you look; right click opens it, and open it hangs down that side with rungs on it: walk into it and climb as a ladder. `iron ladder` (seven iron ingots, as the ladder's shape, 6) is the ladder in iron. Each swing has its own sound (gate, hatch, iron). A bot uses one with `use dx dy dz`, and places one facing its look with `place dx dy dz <id>` (`wooden gate` is 610).
  Doors and windows: every door is two blocks tall, faces the way you place it and swings on the place button:
  `wooden door`, `iron door` (six iron plates, `II / II / II`), `sliding door` (`SFS` three times: sticks and plant
  fibre). `glass pane` (four glass, 8), `wooden window` (`SGS / SGS`: sticks and glass, 2) and `wooden shutter`
  (`PSP` three times: planks and sticks, 2) swing open and are then climbed through; `iron bars` (`I I` three times:
  iron ingots, 8) join as a fence.
  Things that hold things: right click one with a stack in hand to put one of it there, with the hand empty (or
  the holder full) to take the last one back; dug, what it held drops. `flower pot` (three clay, `C C / _C_`; holds
  1), `planter` (`P P / PPP` planks; 3), `wall shelf` (`PPP / S S` planks over sticks, 2; holds 3, against the wall
  you face), `display stand` (`_R_ / _R_ / RRR` loose stones; 1), `tool rack` (`S S / PPP / S S`; 3), `open crate`
  (`P P / P P / PPP` planks; 4). Anything can go on them: a sapling in a pot, tools on the rack.
  Signs: put down or right clicked a sign opens its page: four lines of sixteen plain characters, Enter for the next line
  and after the last to write it; all lines empty wipe it, Esc leaves it as it was. Crouch to place against one. `/sign line one|line two` does the
  same to the sign you look at, within 6 m. `wooden sign` (`PPP / _S_` planks over a stick, 2; on a post, both
  faces), `wall sign` (`PPP`, 2; against the wall you face), `hanging sign` (`F F / PPP` plant fibre over planks,
  2; both faces). The text is read up to 16 m away.
  Light (one with a flame, a torch too, stands dark without oxygen: about 1,000 m up, on Luna or Mars, under water; in a sealed room with air it burns): `candle` (`F / C` plant fibre over clay, 2; weak), `lantern` (`I / T / I` iron ingots round a torch),
  `hanging lantern` (`F / I / T`; under the block above), `wall sconce` (`IT`, 2; on the wall you face),
  `chandelier` (`TIT / _I_ / TIT`; under the block above, the brightest),
  `lamp post` (`T / S / S`; nearly two blocks tall), `fireplace` (`RRR / RTR / RRR` loose stones round a torch; its
  mouth toward you). Candle, sconce, chandelier and fireplace are fires: out under water.
  Furniture: `stool` (`P / S`), `bench` (`PPP / S S / S S`) and `armchair` (`P__ / PLP / S S`, leather) are seats
  (right click sits, crouch or jump stands up); `bookshelf` (`PPP / LLL / PPP`), `rug` (`FF / FF / FF`, 2; walked over; rugs side by side join into one carpet, bordered only round the outside, ADR 0435),
  `side table` (`PP / SS`).
  Things the world moves: `weathervane` (`CI / _I / _S` copper, iron, a stick; its arrow points into the wind),
  `wind chimes` (`S / F / C`; under the block above, swing and ring faster the harder it blows),
  `chimney` (`C C / C C / C C` clay, 4) and `chimney cap`
  (`RRR / C C`; smokes while a fire, a torch or a working furnace is under it, down a flue of up to six cells of
  chimney or air), `pendulum clock` (`PGP / PCP / PPP`; swings and ticks). Factory dressing: `vent fan`
  (`_I_ / ISI / _I_`; on the wall you face, turning), `gauge` (`C / G` copper over glass, 2; its needle trembles),
  `barrel` (`PIP / P P / PIP`, 2), `catwalk` (`III / S S`, 4; a grate at the top of its cell), `hazard plate`
  (`IC` iron and coal, 2).
  (`wind=8` on a run of a world with no air, `flat=1`, blows an east wind of 8 m/s to film by.)
  Cloth, which swings with the wind where you stand (lazily in still air, fast in a storm): `banner`
  (`SSS / FFF / FFF` sticks over plant fibre, 2; on the wall you face), `flag` (`SFF / SFF / S__`; a pole nearly
  two blocks tall), `curtain` (`SSS / F F / F F`, 2; right click draws it open or shut, shut it stops you),
  `awning` (`FFF / S S`, 2; out from the wall you face), `bunting` (`F F / _F_ / F F`, 4; a cord of pennants).
  By age ([draft], 2026-12-26), 65 blocks in the tabs Building, Decoration and Lights, each of what its age gives at a workbench (the recipes are in
  the item list, R over an item). None is a machine, takes power or wears out; the lamps burn by themselves.
  Camp: `thatch`, `daub wall`, `cobblestone`, `log seat`, `stone table`, `standing torch`, `clay lamp`, `clay jar`, `hide rug`, `drying rack`,
  `hide screen`, `cairn`. Steam: `red bricks`, `checkered floor`, `bronze wall`, `bronze railing`, `iron window`, `gas lamp`, `turning gears`,
  `puffing pipes`, `bronze stool`, `riveted table`, `globe`, `small beam engine`. Electric: `concrete`, `tread plate`, `white tiles`,
  `red neon tube`, `blue neon tube`, `green neon tube`, `shade lamp` (hangs), `warning light`, `tesla coil` (sparks, harmless), `desk fan`,
  `radio`, `swivel chair`, `steel desk`, `chain-link fence`, `traffic cone`, `cable reel table`. Compute: `light panel` (a block that is a
  lamp), `circuit wall`, `data floor`, `glass railing`, `server rack`, `hologram globe`, `wall screen`, `console desk`, `operator chair`,
  `blue light strip`, `violet light strip`, `cable tray`, `office plant`. Space: `padded wall`, `gold foil wall`, `deck plate`,
  `regolith bricks`, `porthole`, `orrery`, `flight chair`, `cabin table`, `plant tube`, `landing light`, `moon flag`, `dish antenna`.
  The seat, the stool and the three chairs are sat on with right click.
- Bots (`technoape-bot`): `report` carries `"shown"`, what it was told lies or is shown in cells: `{"at":[i,j,layer],"is":"1 oak sapling"}` a pile or a holder, a sign its lines (`"Hello|from a bot||"`; ADR 0419). `look dx dy dz` looks at the middle of the block there until the next walk; `report` carries `"journal":{"flint":"known",..}` (the entries it has done, the book's ticks: ADR 0405). `eat` eats one of the food in hand (ADR 0210); `hit` hits the nearest animal it knows (ADR 0211); `report` carries
  `"vitals":[health,hunger,breath]`, `"death"` and `"home"` the centres of its death pile's cell and its sleeping place (null without); `use dx dy dz` on a bed claims it. `prospect dx dy dz` strikes the prospecting tool in hand on that block and prints the answer
  as one JSON line, `{"bot":..,"prospect":["Iron 200m EAST, 21m DOWN",..],"reach":1280,"way":90}` (empty: nothing within `reach` m; `"way":null`: right under or over it); `prospect dx dy dz iron` asks about one ore; `hold k` first.
  `follow m` walks m metres the way the last answer pointed (ADR 0242).
  Crafting as a player does: the grid's cells are slots 55 to 63 (a 3 x 3 row by row; 55, 56, 58, 59 the 2 x 2),
  filled by `move a b n`; `craft [n]` takes the output n times (1 if left out); `use dx dy dz` uses the block there
  (a workbench opens its 3 x 3), `close` closes the screen (the cells back into the pack); `slots` after a
  `wait 0.5` shows what came of it. A crucible (ADR 0141): `use dx dy dz` opens it, `put a dx dy dz k n` and
  `take dx dy dz k a n` at its cell reach its slots (0 in, 1 fuel, 2 mould, 3 out, 4 the second input for an alloy),
  `furnace` prints the open one's slots, heat, fire and work as one JSON line.
- (Tune it by numbers with `technoape-studio tune=-`, then `hand`, `set snap 3`, `save`; ADR 0171.) The hand's swing: `data/hand.toml` holds its numbers (length, curve, reach, aim, chop, the bare arm's pose; ADR 0172) and a running game reads it again within a second of a change.
- Graphics, Best for this PC (under Preset): shows the preset this PC's graphics memory and threads call for (High at 8 GB and 12 threads; the weaker of the two decides) and sets it when clicked.
- Graphics' first row, Render scale (50 Performance, 59 Balanced, 67 Quality, 77, 85 or 100 % Native, default 100): the scene is drawn at that share of
  the window's size and upscaled to it by an edge-aware upscale and a sharpen (FSR 1's EASU and RCAS); the HUD, the
  menus and the block outline stay at full size (rendering-and-lighting.md "Render scale and upscaling", ADR 0272).
  Any run's `render_scale=77` sets it over the settings. Under it, Sharpness (0 to 100 %, default 85; the upscale's
  sharpen, so it acts below 100 % and with TAA; `sharpness=`) and Anti-aliasing (off, FXAA, TAA; default off; FXAA smooths the
  scene's edges before the upscale, at 100 % alone; TAA gathers the picture over frames; `aa=fxaa|taa|off`; ADR 0277).
  Dynamic resolution (off) steps the scale down while the graphics card misses Max FPS (`dynamic=ms` holds any run to that). Upscaling (FSR 1, rebuilt,
  FSR 3 or DLSS; `upscale=fsr1|rebuilt|fsr3|dlss`) is how the smaller picture fills the window. DLSS shows on RTX cards only, with
  `nvngx_dlss.dll` beside the exe; with TAA at 100 % it runs at full size; it takes no scale under 50 %. `tools/playtest.sh` and `tools/deploy.sh` build it in
  where `~/Tools` holds `dlss-sdk` (github.com/NVIDIA/DLSS at v310.9.1), `vulkan-sdk` (LunarG's, installed with `copy_only=1`) and
  `llvm` (`bin/libclang.dll` and `lib/clang`), and leave it out elsewhere (`tools/dlss.sh`). On Display, VSync is off,
  on, fast or adaptive, and Low latency lets one frame wait for the screen, not two. Credits, on the title, names
  who made the game and NVIDIA DLSS (a DLSS build only) and AMD FSR 3 with their notices; Esc or Back goes back. Started without
  arguments, the loading screens show those names at their foot, and the splash what is left of 2.5 s of them before the title; any key or click ends it;
  `splash=1` shows it in any title run. Block textures' row is followed by Bump mapping (off by default): each texel of a block's painting tilted by its brightness, so low light catches the texels and the faces gain depth, the texels as crisp as before (the look pass, 2026-11-29); any run's `bump=k` sets its strength to k / 2 (2 the setting's, 0 off). Then Ray tracing (on by default): off casts no ray at
  all, so no sun or lamp shadows, no bounce light (the flat fill), sky-only reflections and simple water whatever
  their own rows say (ADR 0273). Under it, Volumetric fog (off, low, high; default off, so the fixed views and the speed baseline stay as they are): a mist lying on the ground
  under you, thickest round dawn and dusk, and a thin haze, lit by the sun through its traced shadow (shafts) and
  the sky (ADR 0275); any run's `vfog=off|low|high` sets it, `fog_k=2` doubles its density to judge it.
  Sky and effects' Atmosphere (scattered by default; flat the old hand-made sky): the sun's light scattered
  through the planet's air, so the sky is blue overhead and paler at the horizon, far land sinks into a blue
  haze (the sky's light that way, as much of it as the air before the land has gathered, ADR 0353), a low sun reddens it, and from orbit the air
  is a lit rim round the planet (ADR 0342); any run's `atmo=0|1`.
- **Far colour** (ADR 0352; on, any run's `farcolour=0` the rules before): a far cell is coloured
  (8 m and up) by what its whole area holds: its ground and its canopy mixed by how much of it the crowns cover,
  its biome's commonest ground with the patches as a tint; and makes the trees of the 2 m and 4 m levels their
  own blocks counted into the larger cells (crowns over air, trunks), not columns of leaves. No keys or commands.
- Display's FPS counter (off by default): the frame rate, averaged over the last 240 frames, at the top right
  while F3 is not up. Controls' Sprint: hold (as before) or press once, which sprints on until the walk ahead
  stops (no forward key). Sound's first row, Sound device: the system's default, or one of its outputs by name; a
  change moves the sound there at once (an unplugged one falls back to the default). A run's JSON lists the outputs
  under `"audio":{"devices":[..]}`; `sound_device=2` in a settings file picks the second (ADR 0280).
- Display's Brightness (under View, also on the Accessibility page): 0.5 to 1.5 times, 1.0 by default (today's
  picture); a gamma lift at the end of the frame, for dark nights and caves (`brightness=` in the settings file)
- `clouds_res=full` marches the clouds for every pixel, `clouds_res=half` one ray for each 2 x 2 pixels
  (sky-weather-and-water.md "Clouds at half resolution"); the default marches a quarter of those a frame and takes the rest
  from the last picture (ADR 0400): take a shot of each to compare.
- Lightning ([draft], `engine::lightning`): in rain of 2 mm an hour or more, more in heavier rain (a strike round you every
  2.5 minutes in `/weather rain`'s 4 mm, every 40 s at 8 mm, every 13 s in `/weather storm`), the server strikes the tallest
  thing near where each comes down: a tree, a tower, a pole, a player on a hilltop (rolling sphere: within 32 m, its height
  less d^2/90). What burns is set alight (the rain may put it out), sand fuses to glass, the breakers of a power network
  within 2.5 m trip, and a player is hurt 14 of 20 (armour helps; creative players and spectators are never struck). On
  water it meets the surface (a swimmer within 4 m is hurt; nothing under it). A fast time warp (over 100) strikes only
  a share of the storm. A
  bolt runs down from the clouds, the land flashes, and the thunder comes a second later for every 343 m. A `lightning
  rod` (3 copper ingots make 2; stack them into a mast) takes every strike within 4 times its height (32 m at most)
  into the ground when it is grounded: rods, metal blocks or wires lead from it down or sideways to unedited ground that
  does not burn (a rod on the soil is; one on a wooden roof needs a copper cable down the wall). Not grounded it is just
  a tall thing to strike, and sets alight what burns round it. `/strike [m]` (creative or spectator) strikes the ground m
  metres ahead (40 if left out) now, as a storm's strike would, and says what it met. Film it: `run=play save=0 time=900 seconds=40
  acts="1:say:/weather storm" gif=out/storm.gif`.
- The sea follows its water (a new world's, generation 39 on): `/sea 3` in creative brings the water for it to stand 3 m over where it first stood, `/sea
  -5` takes it away, `/sea 0` sets it back, `/sea` says where it stands. It moves by itself, some three minutes for 3 m, and a card warns first; low
  ground floods, shut rooms stay dry. `sea=3` starts a run with it there, to look at.
- Sky sights: `/weather fog`, `/weather hail` and `/weather rainbow` (stand with your back to a low sun) bring them at once, `/weather auto`
  lets them come by themselves; F10 has "A comet, the next bright one" and "A night of shooting stars". Pictures: `fog=0..1`,
  `bow=0..1`, `whirls=1`, `comet=0`, and `look=sun`, `bow` or `comet` for a `run=stand`.
- Looking at something (`run=stand`, CLAUDE.md): `weather=clear` (or another `/weather` name) forces the weather from
  the start, `creatures=0` makes the local server keep no animals (no herd is made, live data is off, no save is read or written), so a fixed
  viewpoint is the same picture however long its load took, and `flow=0` holds the local server's water still (no step, no fall), so a
  view's shore is too (all three on every line of `tests/views/views.txt`).
- Filming (footage at the window's size, where `gif=` is a 480 px clip): `film=out/x.mp4` on any run (`film_fps=30`,
  `film_from=S`, `film_step=1` for one frame a tick on a slow machine, `deep=S` for the large one under Europa's ice S seconds in, `film_enc="-c:v h264_nvenc ..."`, `ffmpeg=path`), `hud=0` without the outline, the HUD and the menus;
  a stand run's camera moves with `yaw2=`, `pitch2=`, `eye2=` (end values), `move=ahead,right` (metres) and `ease=1`, or goes through places: `path=ahead,right,up;..`. `craft=ahead,right,up;..` has a diving craft swim along, `look=craft` watches it.
  The run's last stderr line says how many frames it wrote and how many ticks had none. Film at 1920 x 1080.
- The water's budget (ADR 0468): `technoape-server water_cap=60000`
  steps at most that many awake water nodes a step (the farthest from the players wait), `sim=256` lets water more
  than that many metres from every player sleep until one comes near; `0` turns either off. The local server of
  `technoape` keeps the defaults. With no player on, all water out of reach waits.
  `depth=m` stands m metres under the ground, in the rock (a new world's grid goes 1248 m down through the
  mantle, ADR 0152): `place=` with `air` digs the room around the stand cell, lamps light it, e.g.
  `run=stand depth=1000 place=0:0:0:air,0:0:1:air,0:0:2:air,1:0:1:lamp,...`; `floor=k` instead stands on the
  bottom of layer k (`floor=3 place=...` with `air` down to `0:0:-3` opens the floor onto the metal sea).
- `gen=k` (the game, the server and `report=1`): a new world of generation k, 27 (`world::OLDEST`) to the newest: ADR
  0470 dropped every generation before 27 (and `mantle=0`); a save or recording of one is refused, "made by an older
  build: generation N is no longer played", and the title's world list shows it as an older world. (What each generation brought: `docs/decisions/`; from 27 also `crates/engine/src/world/mod.rs`.) A world keeps
  its generation in its save and sends it to clients and bots; `report=1` prints it as `gen`. For tests and for
  comparing one seed's worlds; a new world without it is the newest.
- `city=1` (the game, the server; the title's new world page: Land, Indigenti city): the Indigenti's city as a first look, a world of its own ([draft]).
  You arrive on the avenue, the hall before you and the sun that never sets behind. The people work, rest and go home by the clock (a day of 20 minutes); right click
  one to talk, again for more. The works are on the right as you walk to the hall: in by the end nearest the hall, where the stair to the gallery is on your right.
  `/deliver` brings the first antimatter: a minute of light down the kerbs, the lamps and the windows, then the works, then three houses, five minutes in all; `/deliver back`
  undoes it in 12 s, to see it again. What you build stays. In any other world `/goto indigenti` says where to find it. Off-screen:
  `run=play save=0 city=1 planet=1536 mode=creative acts="20:say:/deliver"`; places to stand for `run=stand`: `N=6144 cargo test -p engine --lib city_views -- --ignored --nocapture`.
- `flat=1` (the game, the server; the title's new world page: Land, natural or flat): the flat world for tests and
  views (ADR 0417): Terra one height everywhere (24 m over a sea that is never met), grass over dirt over rock in
  layers, no mountain, cave, ore, tree, clutter, river or lake; Luna and the rest as a new world's. Its save keeps
  it flat. E.g. `run=play save=0 flat=1 planet=768 acts="1:say:/playmode creative,2:say:/grow oak"`.
- Volcanoes (generation 10, docs/design/volcanoes.md): a few cones on Terra's volcanic arcs (six on the 4 km planet,
  one on a small one, two in three alive), a summit crater; a live one's crater holds a level lake of glowing lava fed
  by a conduit from a chamber far under it, all generated lava; feet in lava burn as in the metal sea (a point every
  `BURN` steps). `technoape-server report=1 seed= planet=` lists them under `volcanoes`: `at` (a direction for
  `run=stand at=x,y,z`), the rim's height, the crater's radius, `alive`, the lake's layer. Dig into the lake's floor
  or the conduit's wall and the lava runs in, counted.
- Ground water (generation 12, ADR 0190): under the land stands a water table. A cave whose floor lies under it is
  flooded to it, a spring where it meets the ground starts a stream, and a hole dug under it fills from the rock at the
  rock's rate through the walls it wets (ADR 0527: a shaft 3 m under the table in sandstone is half full in about two hours, a deeper one
  sooner; a gallery two high 12 m under it takes a twentieth of a bucket a column a minute, 100 m under it a third, in basalt a tenth of that), to the
  table and no higher; bail it and it seeps back as slowly, counted: a sump bailed now and then keeps a mine dry. No keys or commands. `technoape-server report=1 seed=
  planet=` prints `ground_water`: the table's depth by province, in the wettest and driest quarters, the share of
  tight land (no table), springs and their streams, the flooded caves and the depth at and round the spawn.
- Hill country (generation 15, ADR 0207): a new world's land is hills and uplands between the ranges, most of all on
  the big planets, and trees grow up to 150 m; Mars's volcanoes are broad lobed domes. A world made before keeps
  its land and its Mars.
- The bake's coarser year (generation 14, ADR 0204): a new world's climate is run on an air grid twice as coarse, so
  the 4 km planet bakes in about a minute where it took three.
- The conformal grid (generation 13, ADR 0131): every body's block tops are square, a metre at a face's middle and
  at its edges, smaller only near the cube's 8 corners (about 0.43 m 100 columns from one, 0.3 m in its last 32). A
  world of generation 12 or older kept the old grid (1.09 x 0.77 m tops at a face edge's middle). No keys or commands; the trial's `warp=` argument is gone, the grid follows the
  generation.
- Mars (generation 5): `/goto mars` lands on its day side; `run=stand body=2 at=x,y,z` stands on it (`body=0` Terra,
  `1` Luna), `look=Mars` (or `look=Terra`, `look=Luna`) faces that body's centre from where you stand; `report=1`
  prints a `mars` section (its kinds' shares, heights, the tubes its map marks). Its ground loads when you near
  it (from a pixel across, on a thread of its own): `/goto mars` says "going to Mars: its ground is loading" and
  takes you there when it is in (a far world nobody has been to is made first, some seconds: "making Pluto for the first
  time: you go there in a few seconds"; over a minute, "Pluto isn't made yet: try again in a couple of minutes", and the
  making goes on); flying in, you are held where you are, your speed kept, 600 m over its mean ground
  (200 over the highest any ground can be) until it is; nothing can be dug, placed or dropped there before. A ground
  that cannot be loaded sends you back to the spawn and /goto says so.
  `run=approach` (`run=leave`) films the way in from 3,000 km to 2 m over its day side (and out), `body=` another.
  `drop_home=1`: Terra and Luna stream by their size on screen too, as Mars does (off by default for now).
- Venus (generation 34, a new world only; from generation 38 plumes under her crust shape her rises, volcanoes and rifts): `/goto venus` lands on her day side. Her air is 92 bar of CO2 at 460 C: bare you die in
  2 seconds, in a space suit in 4. Her sky is orange and shuts the view in haze past a kilometre. The `hard suit` (6 titanium plates round a space suit, glass over it, an electric motor under)
  holds 120 bar and cools you about 20 minutes, until its battery is flat. `metal frost` on her highest peaks washes to lead
  concentrate or roasts at 700 C to `bismuth ingot`, 2 of which and a copper ingot bake to 4 superconducting tape. `/give hard suit`. Machines work in her heat as at home; the rain wants them under a roof.
  Check: `cargo test -p server venus -- --nocapture`; `cargo test -p engine venus_air_cost -- --ignored --nocapture` prices her gas.
- Vents (Venus): red rings on the map, in worlds made before too; named are those that stir and the one you point at, else the next to go (faults and ice volcanoes too). Each erupts about once an hour: the ground shakes five minutes ahead, then lava
  covers part of the area for 100 s and burns what is built there; sometimes the ground falls in after. Outside the ring every building is safe,
  and a vent under something built before there were rings never erupts and has none.
  "Sinking crust" rings lie at the edges of the highlands: about every two hours the ground there drops a few metres and lava floods it.
  You are warned five minutes ahead only within 150 m of a ring, or as you walk into one that is about to go.
  The tag beside the compass says when you stand in one. `/erupt` on Venus says where the next one is due and when, `/erupt go` (creative) takes you to its ring.
- Quakes ([draft], 2026-12-24): 16 worlds shake (Terra, Luna, Mars, Venus, Mercury, Io, Europa, Ganymede, Enceladus, Dione, Titan, Miranda, Ariel, Triton,
  Pluto, Phobos), every 12 to 75 minutes somewhere on each. On the ground the view shakes, it rumbles and a line says what it was; the map marks where for ten
  minutes. They harm nothing. `/quake` says when and where the next is, `/quake go` (creative) takes you there and says how to bring it on.
  Rings on the map of a new world (generation 40) also mark faults ("fault": the ground slips a few metres about every two hours, five times) and "cracking
  ice" (it tears further open about hourly, three times). `/erupt` and `/erupt go` find these too, until they have gone all they go. Check: `cargo test -p server faults`.
- Auroras of other worlds and thin hazes: Jupiter, Saturn, Uranus, Neptune and Ganymede round their magnetic poles, Io over its whole night, Mars in a solar
  storm. `sunstorm=0..1` blows one for the picture; `run=stand body=3 over=magnet,75 eye=2000 pitch=10` stands under Jupiter's at midnight. Pluto's and Triton's haze:
  `look=sun` with the sun low (`sun=-2`).
- Jupiter, the gas giant (generation 6; the name is a working one): `/goto jupiter` puts you 300 m over its clouds on the day side,
  2.5 times Terra's pull, and you fall in. Gas has no blocks: nothing digs or places there. The air carries you round with it; it has no
  oxygen, and it gets denser and hotter until it kills you, bare in some 20 s, a hard suit after five minutes and some 4 km. A ship
  flies down to 10 bar, some 1.2 km, and out again (Down key, Jump). What you drop is lost.
  Under the clouds of all four gas planets lie layers, for creative players and spectators so far: `/goto jupiter -10400` goes that
  many metres under the cloud tops (`-99999` is the bed; over 0 is over them), and flying down works too; the chat names each layer.
  Jupiter: a glowing sea of hydrogen from 5.6 km, helium rain 7.8, liquid metal 9.9, the core 12.4. Saturn: 5.2, 7.5, 10.4, 12.6.
  Uranus: a hot green sea 3.5, diamond rain 4.6, hot black ice you can stand on 5.8. Neptune: 3.3, 4.3, 5.4.
  Jupiter's great storm rages for whoever is in it, from just over the clouds to under the thunder clouds: torn cloud and hail racing
  past, forked lightning near, a howl, hard gusts and a shaking view (Head bob and sway scales the shaking): `/goto jupiter storm`
  (creative and spectators; Neptune has one too).
  `run=stand body=3 eye=50000 look=jupiter` films it from 50 km over its cloud tops (`eye=` is the height over
  them; under 0 is in the clouds; `deep=0` leaves its air undrawn). F3 lists it as "gas" under Size, and "Feet in" gives the pressure, heat and wind. `report=1` gives every body's
  `gas`, `masses` (of Terra's) and `soi_m` under `interior`.
- The rest of the solar system (generation 38, a new world only): `/goto` takes Io, Europa, Ganymede, Amalthea, Saturn, Mimas, Enceladus, Tethys, Dione, Rhea, Titan,
  Iapetus, Hyperion, Phoebe, Uranus, Miranda, Ariel, Umbriel, Titania, Oberon, Puck, Neptune, Triton, Proteus, Nereid, Pluto, Charon, Ceres, Phobos and Deimos. On the map
  a click on a planet opens its moons. A picture of a world's whole ground: `technoape-server bakemap=data/bodies.toml body=Pluto seed=1`.
- Callisto, the giant's icy moon (generation 7; the name is a working one): `/goto callisto` waits for its ground
  ("going to Callisto: its ground is loading") and stands you on it. Its pull is light (1.85 m/s^2, a third of
  Luna's: high jumps); it keeps one face to the giant, which hangs 14.4 degrees wide and never rises or sets there;
  from the far side it is never seen. Its day is its orbit, 49 minutes of play. The ground: dark lag over dusty ice
  over clean ice on the old plains, bright ice in young craters and their rays, paler dusty ice on the flat middles
  of its two ringed basins, frost at the poles; nothing grows. In worlds of generation 38 on, shocked iron (iridium) lies 8 to
  26 m under those pale floors. `run=stand body=4 at=-1,0,0
  look=jupiter` stands under the giant (`at=1,0,0` the far side); `report=1` prints a `callisto` section.
- Europa's sea (worlds of generation 38 on, her trenches from 40; from 43 one sea under all of the ice, small halls before): `/goto europa` lands on the broken
  ground, where the ice is thinnest, `/goto europa sea` in the water under it (creative). `/give diving craft` and put it in the water or down a hole of 3 by 3.
  Walk keys swim, jump goes up, sprint down, left click takes what you look at or else switches the lamps, crouch gets out. The steel hull holds
  40 m, titanium 80, nacre any depth. A space suit holds 25 m, a hard suit 150. A `vent turbine` within 2 blocks of a hot vent makes 300 kW; a closed room
  with a running `habitat air unit` is pumped dry. An icequake over 0.15 strong closes unlined holes near it. `acts=<s>:deep one` in a trench deeper than 34 m
  makes the large one come by now; else about once in five minutes.
- The gas planets' deep: `/give nacre diving craft`, then `iridium`, `magnet` and `diamond diving craft`. From your ship in the clouds look out at the gas and right click: the craft hangs on
  the ship, and one gets in from up to 14 m off. The same keys as in the sea; it sinks 35 m/s, so Jupiter's core is six minutes down. Nacre holds to the edge of the glowing seas, iridium in them, magnet in
  the rain, diamond everywhere. Crouch (Shift) within 9 m of the ship hangs it there again and stands you aboard; the ship fills its battery. In the diamond rain of Uranus and Neptune the crate fills with
  diamonds, on their bed with `black ice`. With no ship near you are in it at once: `/goto uranus -4900`, right click.
- Jupiter's other great moons (ADR 0646, block ids 3600 up; worlds of generation 38 on): `/goto io`, `/goto europa`, `/goto ganymede`. Her radiation
  belts give 7,000 mSv a day in the open on Io (sick in 5 minutes, dead in 20), 1,300 on Europa, 130 on Ganymede: two metres of ice or rock, or the belt
  suit, stop them. An ice borer on Europa's broken ground (30 kW, a chest behind it) reaches the sea some 10 m down; the shaft fills and freezes over in half a minute.
  A flux mast makes 60 kW on Io from Jupiter's field, a third on Europa, a tenth on Ganymede. An isotope column (40 kW) makes 8 deuterium of a heavy ice.
- Luna's lit rims and solar power (research features 7 and 8): polar ground lit 80 % of the year or more is
  speckled regolith (the `lit rim` kind); `report=1`'s `luna.lit_rims` counts them and gives `nearest_ice_at`, a
  stand line on the rim nearest the polar ice (`run=stand body=1 at=...`). Electric machines (`data/power.toml`):
  `solar panel`, `solar tracker`, `electric flywheel`, `electric lamp`, `copper cable` (and the `thick cable` and `bus bar`, which carry more); put them face to face (or joined by
  cable) and they are one network: the lamp lights full with nearly all of its 60 W, dim from about a fifth (ADR 0442), from the panels by day and the
  flywheel by night. A cable looked at reads its rating and what is seen of it (`Short` where a bare one touches water, `Smoking` when hot);
  with a `multimeter` in hand ([draft]) it reads what it carries of its limit, what it loses and leaks, warming or smoking (`Flow 2100/3600 W, Loss 84 W, Leak 58 W`; ADR 0443), and any machine
  looked at its watts now of its rating (`Wire -45/60 W`). `bare wire` (three copper wire) is cheap but leaks to ground wet: about 58 W a metre in rain open
  to the sky, 960 W a metre touching water, enough in a stream to melt it; the coated cables never leak. `refined cable` (refined copper over rubber; the
  electrolyser plates 8 copper ingots and a sulfuric acid into 8 refined copper at 60 C) carries 20 kW and loses a fifth less than thick cable; a `pole transformer` (100 kW; `transformer` before) steps a network up to a pole line's 11 kV and a second one steps it down at the far end (ADR 0636): place `wooden power pole`s (24 m reach) or `steel power pole`s (48 m), one touching each transformer, and string them by hand: right click a pole with a `line coil` (two copper wire and a stick) in hand, then the next pole within reach (one coil a span, the line drawn sagging between; right click the same pole twice to let go); a coil used on a strung pair, or a right click with a pick on a pole, takes its lines down and gives the coils back, and a pole dug drops its lines' coils (creative pays its coil too); a line is solid (walked into, stood on) and so is a pole's post and crossarm, a line through the ground or a building is refused, and no block is placed in a line's way; looked at, a line is outlined and its panel reads its flow, loss, 11 kV and length, and a right click on it with a coil or a pick takes that one span down, its coil back; off-screen `run=stand strung=1 place=...` strings the placed poles each to the next. Only strung poles are joined: two lines side by side stay apart, a pole beside a cable with no transformer is not joined, a pole past the shorter reach is refused, and with the multimeter a pole reads the line through it (200 m at 10 kW loses some 19 W, against 467 W in thick cable); the `porcelain insulator` they take is clay fired at 1250 C in a bloomery or an electric furnace; a bot's `look dx dy dz` asks for it and its `report` gives it as `cable`. No keys: place them as any block (creative or `/give solar_tracker 4`). Right click a `switch` to open it (the network parts there) and again to close it; a `circuit breaker` trips open by itself past 20 kW through it, and a right click resets it (or opens it by hand); an `electric heater` (2 kW) warms the air beside it while it has power, and a `vent fan` (200 W) pushes the air behind it, smoke and all, out of its front (ADR 0636). A `screen` placed touching a
  `compute box` on a network lights while it has power (50 W, the box 30 W); a right click opens its panel: made, drawn and their
  balance, the batteries and the time to empty or full, the five biggest users and sources, and ten minutes of made and drawn,
  once a second; Back or Esc closes it ([draft]). A `weather station` (5 W; dark without power) read with a right click shows the live air where it
  stands: heat, pressure, wind, rain now and over the last hour, smog, the lightning strikes within 2 km over the last game hour,
  and a forecast from three hours of its glass (falling 1 hPa: rain likely); on a network with a screen and Compute Box its rows show on the screen's panel too. A `drill head` on a turning shaft bores a
  cased well straight down (about a metre a second and a half, to 512 m or rock of 250 C); swapped for a `well head` with water piped to
  any face, the rock's heat boils it and turns its shaft as an engine (a steel boiler's shaft at 250 C rock, none under 100 C); it
  draws only the heat its shaft's work costs (100 W of heat a watt of shaft), the rock it draws from cools and the rock around warms
  it back over some two weeks of days, and its right click reads depth, rock, heat drawn and the half-life left. An `air liquefier` (20 kW) takes the planet's own air into liquid nitrogen, oxygen and argon by the mix,
  0.2 m3 a minute; a right click with an empty bucket fills it from its fullest tank, otherwise its panel; such a bucket boils off
  in the warm (about 0.7 of a day), in a `fridge` it keeps the fridge cold with no power ([draft]). Cooling, vacuum and the clean
  room ([draft]): a machine at work warms (look at it: `Heat 92 °C, Speed 47%`); past 60 °C it slows, at 120 °C it stops. Water in a
  pipe or tank on its faces takes the heat; a `radiator` in the line gives it to the air; a `cooling tower` (a `cooling tower interface`
  with 26 `tower slat` behind and over it, as the steel boiler is built) piped into the loop cools it by boiling some off into the sky:
  keep a pump on its line. A `vacuum pump` reads `Vacuum` on the panel and seals tubes only under 1 Pa (some 2.5 minutes of pumping);
  a `crystal puller` or `chip fab` with a pump on its face waits for its vacuum. A save keeps each casing's heat and each pump's vacuum
  ([draft]; `cargo test -p server heat_and_vacuum`). The `chip fab` stands 4 x 4 x 4 (it needs that much air
  ahead of you to place); walled into a sealed room with `air filter`s (64 m3 each, 300 W) it reads `Air ISO 5, Good 100%`, in the open
  `Air ISO 9, Good 3%`. Off-screen, a stand run's `working=1` plays every placed model's `working` state (the tower's plume). In the bloomery:
  merrillite rubble + charcoal makes rare earth oxide; a water bucket + 10 oxide thorium oxide; oxide + 2 iron
  ingots a rare earth magnet; mare regolith helium-3.
- Far bodies are points of light under a pixel (Mars, the giant, Terra from Mars, Luna), brightest at night,
  hidden by day and under the horizon: `run=stand time=900 look=Jupiter` (or `look=Mars`) faces one at night.
- Under the mantle's floor (layer 0 of a new world) lies the liquid outer core, a white-hot sea of iron and
  nickel: dig out a floor block and it glows up the hole, calm, at the floor's bottom; it holds you up like the
  floor did, but feet in it burn, a point of health every 0.1 s (survival; "<name> burned in the liquid metal").
- The aurora (0164-magnetic-field): curtains of green light with red-violet tops in a ring round each pole at
  night, about 70 degrees latitude at Terra's field; seen from the ground there and from orbit over the night side.
  `field=x` (the game) scales the home's magnetic field for the run (as core mining will lower it): the ring
  widens toward the equator and dims, at `field=0` there is none (held to 0..10; not a number reads as 1). The field is in F3 (World, Field) and in the
  run's JSON line (`field`).
- Joined to a remote server (`connect=host[:7777]`, or the title's Multiplayer): when the connection is lost the screen says "Connection lost" and tries the server again for ten minutes (after 5, 5.5, 6, 6.5 and 7 s, then every 10 s: the server gives the name back once the old connection has been silent 5 s), each on a worker thread; once it lets players in, the game joins again as the same player (`name=`, each join counted as 12 tries in `rejoin=` until the player stands in the world, so a server that hangs up on it is joined six times at most); after that "Try again" starts over; "Main menu" stops it. When the home server came back updated, a friends' build fetches its own update, starts again and joins as the same player by itself; until that update is handed out the title says to try again in a few minutes. Singleplayer's own server is not tried again. Check: `cargo test -p client reconnect`.
- The goal's card (ADR 0410): in survival the top right corner names the journal's goal and what to get for it,
  and turns green with "DONE" when an entry is done; J opens the book on it. A page's button "TRACK ON THE HUD"
  makes that entry the goal instead; Settings, "Goal on the HUD" hides the card.
- First-hour hints: one line under the compass for 7 s the first time a flint is in your slots, the core temperature's sign turns cold or hot, the sun is down where you stand (joining at night too), you die, or you open the inventory (lines in `data/hints.toml`; each once per player and install, kept in `settings.txt` as `hints_seen`, a bit a trigger: delete the line to see them again); Settings > Accessibility > First-hour hints turns them off. Off-screen: `run=play settings=out/x.txt acts="3:inventory"` shows the inventory's.
- A server of another version (other blocks or items) no longer closes the game: a played `connect=` run on screen goes back to the title, which says why under its name; a failed join or world step says so there too. `note=text` starts the title with such a line (off-screen: `run=play title=1 save=0 planet=768 "note=..." capture_ms=3000 sheet=out/x.png`). Scripted and off-screen runs still stop with the reason (bugs/2026-11-30_18-48-24-crash).
- Dying far from home ([draft], 2026-12-26): one wakes on a bed on another world only while a room, a ship or a station keeps air round it; else at the
  start, told so, and the bed stays home until its room is whole. Making a bed home where there is no air says so. Awake there, one is told to put on another suit.
- What only rests says when it goes on ([draft], 2026-12-26): the ground's name by a geyser ("geyser, blows in 40 s") and in a flood valley, a solar panel looked at
  by night ("Night: sun in 12 min"), and a world's card on the map for the next dust storm or acid rain.
- What lies loose in a ship lies on its floor and goes along in flight, over a restart too, and lies there still once it has landed ([draft], 2026-12-26).
- Oxygen on every world ([draft], 2026-12-26): every water ice but `heavy ice` melts into a `water tank` in any fire (`dusty ice`, `old dark ice` and `burnt ice` two blocks a tank; methane, nitrogen and ammonia ice are no water), and the electrolyser splits it.
  Where there is no water it takes an empty tank and 2 of Luna's or Mercury's dust at 1400 C, or 1 `sulfur frost` on Io at 900 C. Check: `cargo test -p server every_world_gives_oxygen`.
- Luna's water, air and suit ([number at merge, 2026-12-02]): her polar shadow's ice (under 1 m of dust) digs as `ice`; ice dug out or carried into her sun sublimates (a block in a few game hours, at the energy balance), in shade or under a roof it keeps. In a furnace: ice and an `empty tank` (eight iron ingots, workbench) melt into a `water tank` at any fire; the `electrolyser` (iron, glass, copper) splits a water tank and an empty one into a `hydrogen tank` and an `oxygen tank`, and melts 2 regolith with an empty tank into an oxygen tank and silicon (1400 C, charcoal); the bloomery reduces 8 ilmenite rubble with a hydrogen tank into reduced ilmenite and a water tank. A hydrogen and an oxygen tank make `rocket propellant` (no rocket yet). The `space suit` (chest slot; leather, glass, iron, copper) keeps the vacuum off and is breathed from out of air (20 minutes), its battery holding you warm through 20 minutes of her -180 C night or cool through 20 of her 112 C noon; the O2 and BAT bars show right of the core's sign; right click with an oxygen tank in hand fills it. Check: `cargo test -p engine suit` and `polar_ice`; `/give space_suit`, `/give oxygen_tank`.
- Luna's industry ([draft], data/blocks.toml ids 2500 up; `/goto luna`). The `regolith harvester` (`["PMP", "GCG", "P P"]`: steel plate, electric
  motor, cut gear, conveyor; 8 kW), placed facing away from you, strips the dust within 12 m and 4 deep into the chest or chute behind it;
  dust under anything stays. The `helium extractor` (`["PLP", "GEG", "PWP"]`; 15 kW) bakes 8 mare regolith into 8 helium-3, or 4 regolith into 2
  `sintered regolith`; it wants a vacuum: Luna's own, or a vacuum pump against it at home. In the open at Luna's noon machines overheat: roof them.
  `thorium fuel rod`: 4 thorium oxide, a pitchblende rubble and 2 steel plates in a chemical reactor. The `thorium reactor` is its interface in the
  middle of the front's bottom row of 26 `shielded casing`: up to 100 kW, water on its walls to keep it there. Titanium: 4 reduced ilmenite and an
  empty tank in the electrolyser. `superconducting tape`: 2 rare earth oxide and a copper ingot at 900 C; with rubber or plastic it is
  `superconducting cable` (10 MW). The `fusion reactor`: its interface and 74 `fusion casing`, 5 x 5 x 3, up to 2 MW on `fusion cell`s (an empty cell,
  32 helium-3 and 32 deuterium in a chemical reactor). Quick look: `/give thorium_reactor_interface`, `/give shielded_casing 26`, `/give thorium_fuel_rod 4`.
  `habitat air unit` (`["AFA", "GHG", "APA"]`: aluminium plate, air filter, pressure gauge, electric heater, copper pipe; 1 kW), inside a walled
  room or in its wall, with an oxygen tank in it: no suit needed, crops grow; an open door loses the air, two doors make an airlock.
  `lunar armour` (chest slot; `["PSP", "HUH", "PSP"]`: titanium plate, superconducting tape, helium-3, space suit): a space suit with 30
  minutes of air that flies: jump twice in the air to take off, again or touch the ground to stop, Space up, the Down key down; 10 m/s, 400 m over
  sea level, ten minutes on 64 helium-3 (the HE3 bar; also its heater's power). Right click with helium-3 fills it. `/give lunar_armour`.
  `mass driver`: its interface (titanium plate, `driver coil`, Compute Box, chest) and eight `driver coil`s in a straight line behind it, 100 kW at any
  coil, where there is no air and eight blocks before the far end are open: it throws what is put in its interface, a stack every ten seconds, into
  a wired `cargo catcher` (2 kW) on another world. `/give mass_driver_interface`, `/give driver_coil 8`, `/give cargo_catcher`.
  Check: `cargo test -p server tests::luna`.
- A factory on every world ([draft]). A huge ship's machines run aboard: its wires are the hull, its power its batteries and dynamos; use a machine as on the
  ground, and it goes on with the same work from the ship's chests and back into them, but for what you take out by hand. A wired `cargo catcher` aboard takes what a mass
  driver throws up from the world under it. A huge ship crosses to Jupiter's moons in 40 minutes on `methane tank`s in its chests, for there and back.
- What a world gives the others ([draft]). Mars: the `methane rocket` (refit a `carrier rocket`, fill it in a chemical reactor with a methane and an oxygen tank): 16 stacks
  a supply pod instead of 9, no canisters, and it lands empty on a clear landing pad. Mercury: the `magnet motor`, against any wired machine (a big one's interface): half as fast
  again for half as much more power. Callisto: the `iridium mining drill` (8 kW), twice as fast. Ganymede: `heavy ice` melts, a piece of a stack in ten seconds, where it is above
  freezing; a `fridge` with power or liquid nitrogen keeps it, a ship's hold does not. `/give magnet_motor`, `/give iridium_mining_drill`, `/give methane_rocket`, `/give heavy_ice 16`.
- Uranus, Neptune and their moons (ADR 0650, block ids 3800 up; worlds of generation 38 on; `/goto triton`, `/goto miranda`, `/goto uranus` ...). Triton: a geyser
  at the dark end of each soot streak on the southern cap blows 30 s in every 75; stand in its mouth to ride it. A `geyser turbine` (`["TCT", "MSM", "TCT"]`: titanium
  plate, copper pipe, samarium-cobalt magnet, steam turbine) on the mouth's floor gives 200 kW. Miranda: a cliff of over 300 m, and `ammonia ice` under the ringed fields;
  six aluminium plates, two copper pipes and one ammonia ice make 2 `ammonia radiator`, which cool a machine they touch with no water.
- Mercury ([draft], block ids 2900 up; worlds of generation 35 on; `/goto mercury` lands at dawn). Noon is 346 C and night -184 C; dig in, or find a lava
  tube. The `mirror suit` (`["AAA", "ASA", "PBP"]`: aluminium plate, space suit, copper pipe, battery pack) cools for about 15 minutes at noon.
  Under the bright hollows lies `oldhamite`, 6 to 14 m down. The `solar furnace` (`["AAA", "ACA", "STS"]`: aluminium plate, crucible, steel plate, solar tracker)
  needs open sky and nothing else: 970 C at home, 1720 C on Mercury, where 2 oldhamite rubble give 2 samarium and 4 cobalt, or 16 hollow dust (the
  regolith harvester strips it) 1 and 2; a rubble and 4 hollow dust give 2 `sulfide ceramic`. 1 samarium and 2 cobalt at 1150 C in any fire give
  2 `samarium-cobalt magnet`. The `solar dish` (`["ACA", "CMC", "STS"]`: aluminium plate, sulfide ceramic, magnet, steel plate, electric motor) makes 9 kW there.
  Quick look: `/give mirror_suit`, `/give solar_furnace`, `/give oldhamite_rubble 16`. Check: `cargo test -p server tests::mercury`, `cargo test -p engine mercury`.
- The first machines (ADR 0374): a `water wheel` (planks round a hub of sticks, `["PSP", "SPS", "PSP"]`), `wooden
  shaft` (two planks end to end make 2, ADR 0409), `crusher` (`["PCP", "P P", "SSS"]`: planks, a copper ingot, rubble of any rock) and `chute`
  (`["P P", "P P"]` makes 2), all at a workbench. A wheel or a shaft runs along the way you look as you place it; put
  the wheel in a running river (water in the lower half of its cell; where it is shallower dig the bed a block deeper, the river fills it) and shafts in line along its axle to a crusher,
  which takes a shaft on any of its four sides, its own shaft lining up with it (ADR 0391; stand run `turning=1`, with `belted=log,iron_ingot` things on its belts, draws
  every placed shaft part at work): the line turns (each part drawn turning), faster in a brisker stream,
  slower with more crushers on it, not at all in still water. The crusher's window has In and Out: chalcopyrite,
  malachite, cassiterite or hematite rubble crushes three at a time into four crushed ore (18 s at full rate, ADR 0415; the window says whether
  its shaft turns), each melting into an ingot where the rubble did. A chute passes one item a half second from the
  chest or furnace over it (a furnace's Out) to the chest or furnace under it (fuel to the Fuel slot, the rest to In);
  stack chutes for a longer drop. A whole line, top to bottom: a chest of rubble, a chute, the crusher (its shaft and
  wheel beside it), a chute, a lit campfire with a crucible and charcoal, a chute, a chest: ingots come out with no
  hand on them. Check: `cargo test -p server machines`, `cargo test -p engine shaft`.
- Look at a machine that does nothing and its panel says why: a lamp, fridge, lift, sorter or belt with no cable needs power, a flux mast a giant planet's field and open sky,
  a rectenna a power satellite, a well head a bored well, hot rock and water; a drill head says when its rock is hot enough.
- A windmill turns on Terra alone (at three of four places, 18 m up): no other world has wind enough at its ground, and one that stands still says why when
  looked at. Venus's clouds let 2.5 % of the sun through to panels, solar furnaces and rovers, Titan's haze 10 % (`sunlight` in data/bodies.toml).
- The windmill ([draft], `server::wind`), as Create's, built free-form from general blocks plus three of its own: a `windmill
  bearing` (`["PIP", "ISI", "PIP"]`: planks, iron plates, a wooden shaft; a white nacelle) is a shaft part whose axle runs along the
  way you look as you place it; a `windmill blade` (`["A", "S", "A"]`: two aluminium plates on a steel plate, makes 2) is a slim white
  blade; a `windmill hub` (`[" A ", "ASA", " A "]`) a white spinner. Build its tower and housing of anything: `white steel`
  (`["SS", "SS"]`: four steel plates make 4) is a smooth off-white general block, cut into slabs, stairs or a slim column in the
  blockcutter like any full block, and an `iron ladder` climbs it. Build blades in any pattern in front of the bearing (1 to 3 layers out along its axle), joined to it
  through each other and through a hub, steel, iron, planks or logs, and join a shaft to its back (the nacelle's tail covers it). Blades
  in a straight row are drawn as one tapered blade (root, middles, tip). Right click the bearing: the blades and the frame that joins
  them (up to 256 blocks within 12 m of its axle; never a tower or a wall beside them) become one body that turns about it, driving the
  shaft line by the wind along its axle (it does not yaw: build it square to the wind there): ½ ρ A v³ Cp at its best (Cp 0.45 once
  6 % of the disc its farthest blade sweeps is blade), none under 3 m/s, held at 12 m/s's, furled past 25 m/s; stronger with height
  over the ground (the 1/7 law) and on a hill. A heavy rotor spins up slowly. Right click again: it stops on the nearest quarter turn
  and settles back into blocks; one whose place was taken goes beside it, nothing is lost. A turning one is saved and turns on after a
  load. `/windmill` builds a turbine 14 m ahead as a player could (a white steel tower with an iron ladder up its side, the nacelle
  18 m up, a hub and two blades of 9; refused where anything stands in its place) and sets it turning;
  `/weather windy` forces an 8 m/s breeze. Film: `run=play planet=768 seed=5 save=0 seconds=18
  acts="1:say:/weather windy,2:say:/windmill,3:yaw:180,3.1:walk,5.5:halt,5.6:yaw:180,5.7:pitch:32" gif=out/windmill.gif`.
  Check: `cargo test -p server wind`, `cargo test -p engine links`.
- The portable boiler (ADR 0384): the first boiler (`[" B ", "BKB", "SSS"]`: 3 bronze ingots, a bucket, 3 rubble of any rock, at a
  workbench), a block and a half tall. A shaft runs through it, laid as a shaft is (out of the side clicked, on a top
  along the look); join shafts or a crusher to either end. Right click: a water bucket in In, wood, coal or charcoal in
  Fuel; light it with the bow drill as any furnace (water first: dry, it will not light).
  In about 20 s it has steam up and turns the shaft: two crushers at full rate, a third slows them all. A full bucket
  lasts 10 minutes, then the empty one lies in Out; dry, it burns no more fuel and stops. A chest of water buckets and wood
  over it with a chute, and a chute under it to a chest for the empty ones, keeps it going. Dug up, it gives itself and
  what was in it. `/give portable_boiler`. Check: `cargo test -p server boiler`, `cargo test -p engine boiler`.
- Twigs and sticks: what lies on the ground is a `twig`; a copper saw over planks (`["W", "P"]`, in the 2 x 2) cuts 4 `stick` a plank, 16 a
  log. Every recipe that names a stick takes a twig as well. Check: `cargo test -p engine twigs`.
- The gearbox and the sawmill (ADR 0398), both at a workbench. The `gearbox` (`["CSC", "SGS", "CSC"]`: 4 copper
  ingots, 4 wooden shafts, a bronze cog) takes a shaft's end on each of its four sides: a line goes round a corner or splits, all at one
  speed. The `sawmill` (`["PBP", "PSP", "P P"]`: 5 planks, a copper saw blade, a wooden shaft) lines up with the shaft or
  gearbox beside it as the crusher does; right click: any log in In gives 4 planks and a plank 4 sticks (3 s each at full rate), as the hand saw does,
  with no saw worn; chutes feed and empty it. A portable boiler runs a crusher and a sawmill together. `/give gearbox`,
  `/give sawmill`. The look-at panel says what a boiler gives at most and what a machine takes at full rate
  ("Shaft +375 W", "Shaft -150 W"). Check: `cargo test -p server gearbox`, `cargo test -p engine gearbox`.
- The trip hammer (ADR 0399), at a workbench (`["III", "PSP", "PIP"]`: 4 iron ingots, 4 planks, a wooden shaft): lines up with a shaft
  or gearbox as the crusher does; right click: a copper, bronze or iron ingot in In gives a plate of it (4 s at full rate).
  Iron plates make the empty tank, the electric flywheel and the electrolyser. `/give trip_hammer`. Check: `cargo test -p server trip_hammer`.
- Parts and packs (ADR 0402): a hammer over a copper or bronze ingot beats a plate by hand (a use of the hammer each). 3 copper plates make 3
  `copper pipe`, 4 bronze plates round a hole 4 `bronze cog`, a block of glass in a bloomery 8 `blown glass`; glass, a plate and a pipe in a
  column a `pressure gauge`; 7 steel plates and a pipe a `pressure tank`. `basket` (7 plant fibre), `hide pack` (a basket in 7 leather), `frame pack`
  (a hide pack, 6 sticks, 2 leather). Steel tools as iron's.
- Copper armour (ADR 0402): `copper helmet`, `copper chestplate`, `copper leggings`, `copper boots`, each the leather piece and copper plates at a
  workbench, worn in the armour's four slots down the ape's right, over the clothes (ADR 0481; the inventory's headings and readings are outlines, its click hints and the keys for an item show while the pointer is on the mouse outline at its foot). The set takes a third off bites and falling rock. Iron's and steel's (ADR 0480): `iron helmet`,
  `iron chestplate`, ... and `steel helmet`, ..., the same grids in iron or steel plate; iron's set takes 45 % off, steel's 55 %, as little warmth. Wolves hunt at night in the colder lands:
  stay within 8 m of a burning campfire or furnace (a torch is too small), or behind a wall, or sprint.
- Steam on your back (ADR 0402): the `steam tank` (a pressure tank, 4 leather, a gauge, a pipe) and the `steam jetpack` (a steam tank, another
  pressure tank, 2 pipes, 2 steel and 2 bronze plates) go in the Pack slot (shift-click, as clothes). With the jetpack hold jump in the air:
  12 s of push, up to 20 blocks over what is straight below; let go to fall, tap to brake. The STEAM bar shows what is left; stand
  within 2.5 m of a boiler with steam up to fill it. Off-screen: `acts="1:say:/give steam jetpack,2:wear,3:key+:Space,9:key-:Space"`
  (`wear` puts on what the hotbar holds).
  The `steam drill` (2 steel plates, a steel ingot, 2 bronze cogs, a pipe, a stick) digs rock and its rubble twice as fast as a steel pick while you wear steam.
  The `grapple gun` (a steel ingot, a pipe, a steel plate, 2 copper wire, a bronze cog, a stick): hold the place button on a block within 24 m and it
  pulls you onto it, or hangs you from it; let go to drop. A second of pull takes a second of steam, hanging none.
  Off-screen: `acts="1:say:/give steam tank,2:wear,3:say:/give grapple gun,4:pitch:35,5:R,8:r"`.
- The steel boiler (ADR 0402, 0455): boilers side by side or back to back may share the wall between them (ADR 0477: build the next onto it). hold a `steel boiler interface` (5 steel plates, 2 iron plates, a pressure gauge and a portable
  boiler) and the whole boiler shows where it would stand, 3 x 3 x 3 behind it. Put it down, front to you, and fill the 26 cells with
  `boiler casing`s (4 steel plates make 4); the last block makes them the boiler. An empty cell shows its block solid in a blue outline,
  a right one is outlined green, a wrong one red (the ground too: dig it). It shows while you look at the interface, or hold one of its
  pieces within 16 m. The place button on the interface, with no block in hand, opens its guide until it is built; then its window.
  Any outer casing may be a part instead, any number of each, anywhere (ADR 0452): the boiler intake, the safety valve, the generator and
  the `shaft outlet` (a casing and a wooden shaft), the only way its shaft comes out; only the casing at its core stays one.
  Its water comes by pipe (ADR 0430): a `boiler intake` (a casing
  and a copper pipe) becomes an
  inlet that holds a block of water as a pressure tank does; lay a pipe to it from a pump or a tank. A boiler with no intake forms and
  stays dry. The place button on its interface, or anywhere on it with no block in hand, opens its window: fuel, lit as the portable boiler; its water, per cent of its inlets' room,
  and one line that says which of its fire (out, under 100 °C), its water (it boils less than its fire could) and its demand (its shaft
  uses less than all its steam) holds it back, or "At full power"; looking at it says the same in a few words. 3000 W by shaft; at 100 °C
  or more its fire boils 91 units a second (a block in 45 s), whatever is asked of it: pipes on its walls take steam out of that, the rest
  goes to the air. The boiler gives no steam at an inlet, but joined lines share their steam: a wall pipe joined to the feed line sends steam back into the inlet, where it turns to water again. Its shaft turns with the share of steam it gets, so a half-fed boiler or one whose wall pipes take steam gives less. A boiler built round a firebox, before the interface, comes apart when its world loads: put the interface in its front and fill it up again. Steam it makes and you do not use raises its pressure: under about a fifth
  used it whistles, then bursts at 20 bar, and so it does when it runs dry over a fire. A `safety valve` (a casing, a gauge, a copper wire) keeps it safe from both. Dig one block and the rest are casings again. Looking at it tells the pressure.
  A `generator` (a casing, 2 dynamos, 2 copper wire; ADR 0434) gives
  2500 W by wire: lay cable from its outer face. As a dynamo, it loads the boiler only while its wires ask;
  with a full fire and full water it gives all 2500 W, short of steam it turns slower and gives less (half fed about 1100 W). Looking at it tells its own power.
  A chute onto it feeds its fire. Its shape is its row of `data/multiblocks.toml` (ADR 0429); `/guide steel-boiler` shows it built
  layer by layer (a guide drawn from the row).
- The `pump` (2 bronze plates, a bronze cog, 3 copper pipes, a bucket; ADR 0402) is an offshore pump ([draft] offshore pump), two blocks
  long like a bed: stand on the shore looking at the water and place it on the shore's edge. Its base, on a shaft (the end of the
  boiler's own will do), goes in the cell you aim at, its intake one cell on over the water; refused if that cell is not free. Its hose
  draws from the water under the intake and follows it down as the lake drains, up to 24 blocks, at its full rate down to 8 and
  slower deeper (8 over the depth: a third at 24). Beside a portable boiler it keeps the boiler's bucket full; the boiler needs that first
  bucket from you. A one-cell pump from an older save still draws from its own column or one beside it, up to 8 under it.
- The `electric pump` (2 steel plates, an electric motor, 3 copper pipes, a bucket; [draft] electric pump): the same offshore pump run
  by wire instead of a shaft, 700 W from a network on its base's faces, four times the shaft pump's water at its full share. It draws
  only while it has water under its intake and a boiler or pipe to fill; with no power it stands. `/give electric pump 1`.
  Check: `cargo test -p server pump`.
  Beside a steel boiler it fills only a pipe on it, which carries the water to an intake (ADR 0430).
  `/give boiler casing 26`, `/give boiler intake 2`, `/give shaft outlet 1`, `/give generator 1`. Check: `cargo test -p engine boiler`, `cargo test -p server boiler`, `cargo test -p server pump`.
- The `copper pipe` is a block (3 from 3 copper plates; ADR 0418): pipes joined face to face carry counted water. A pump with no
  thirsty boiler beside it pushes what it lifts into a pipe on any of its faces, up to 10 blocks of head over the pump: water
  climbs a pipe about 9 blocks above the pump and no higher. A boiler beside any pipe drinks from it. A pipe dug pours its water out
  where it lay. Looking at a pipe tells how full it is and its pressure over the air's, if there is any. Check: `cargo test -p engine pipes::`,
  `cargo test -p server pipe`. A `pressure tank` (7 steel plates and a pipe) is a block on the line too: it holds a block of
  water, filled and drunk from like a pipe, for when the pump stops (`cargo test -p server tank`).
  A `copper wrench` (two copper ingots over a stick) in hand, right click on a copper pipe cuts it open: what is in it is seen, as full as it is and
  moving as fast as it does, steam white; again and it is solid.
  Steam in pipes (ADR 0425): a boiler with its fire burning and steam up fills a pipe beside it with steam, up to its own pressure;
  looking at a pipe tells its steam's pressure, and what it bursts at once it is close to that. Steam cools to water along the line, about half of its pressure left
  after 30 blocks and next to none after 90; the water runs back to the boiler, which drinks it, along a level or rising line, but a line that runs down from
  the boiler needs a pipe going down into a pressure tank to catch it. Check: `cargo test -p engine pipes::`, `cargo test -p server steam`.
  A copper pipe bursts over 16 bar and a pressure tank over 25 (ADR 0427), of steam or of its water's head: it is left lying,
  its water spills, and who stands within 3 m is hurt; a safety valve on the steel boiler keeps its pipes under that. Check:
  `cargo test -p server burst`.
  Heat in pipes (ADR 0445): steam cools faster in cold air and slower in warm, none in air as hot as it. The `lagged pipe` (3 from
  3 plant fibre over 3 copper pipes, at the workbench) is a pipe in every other way and loses a quarter. The water in a pipe keeps
  its heat (pumped water comes in at 20 C, condensed steam as hot as the steam) and cools toward the air, never under 20 C; looking at a pipe or tank
  with water says its temperature from 50 C. A steel boiler whose inlets hold hot water boils more: 103 units a second at 100 C, 121 at 180.
  A `safety valve` set face to face with a pipe or tank lets out that cell's steam over 13 bar and blows off as the boiler's
  does: put it on the pipe beside a boiler with no valve of its own and that line stays under 16 bar. Check: `cargo test -p engine pipes::`, `cargo test -p server lagged`,
  `cargo test -p server valve`.
  Any liquid in the pipes ([draft]): a line (pipes and tanks joined face to face) holds one liquid at a time, water or any other of
  `data/fluids.toml` (oil, liquid nitrogen, ...). Shift and right click with a bucket that holds a liquid on the cell beside a pipe or
  tank pours it into that line, filling it no higher than the cell it is poured at (what does not fit stays in the bucket); right
  click with an empty or part full bucket there scoops from the line. A line that holds one liquid refuses another ("the line holds
  oil: drain it before water goes in", on a card): scoop it dry and it takes any. A liquid hotter than the line takes is refused too:
  a copper pipe (bare, lagged, clear, a radiator) to 250 °C, a steel tank or a boiler's inlet to 450 °C, so lava and molten metals stay
  out of copper; a pipe that would join two lines of two liquids, or a copper pipe onto a line too hot for it, is not laid. A liquid's
  pressure is its head times its density (oil presses 0.85 of water); a viscous one runs slower. Pumps lift only water and steam is
  water's alone: a boiler, a pump, a cooling tower or a well take or give nothing on a line of another liquid. A machine with an
  empty bucket in an input slot beside a pipe fills it there, a full bucket at a time, when one of its works takes that liquid's full
  bucket (the water bucket, or any liquid's full bucket a work names). Looking at a pipe names its liquid ("Oil 40%, ..."); a clear copper
  pipe shows it in the liquid's colour. Check: `cargo test -p engine pipes::`, `cargo test -p server pipe_liquids`.
- More on a shaft's line (ADR 0402). A wooden shaft placed on the top or the underside of a gearbox, or on the end of an upright shaft, stands: a line goes up and
  down. The `step gear` (4 bronze cogs, 3 iron plates, 2 wooden shafts) turns the end its arrow points to, away from what you put it on, twice as fast with half the
  torque; turned round it gives twice the torque at half the speed, so a boiler too weak for a load starts it. Gears that ask two speeds of one
  shaft jam the line. The `clutch` (a stick, 2 wooden shafts, leather, 2 iron plates, planks): the place button throws its lever and parts the line,
  or joins it; with a block in hand it places. The `flywheel` (8 iron ingots, a wooden shaft) stores spin: slow to start, and it carries the machines on for a
  while. Parts are seen turning at their own pace, a doubling a step. Check: `cargo test -p engine shaft`, `cargo test -p server clutch`.
- The `conveyor` (2 iron plates, leather, 2 copper wire and a wooden shaft make 4; ADR 0402, ADR 0559): each belt has a motor of its own, 10 W by wire. Belts and machines
  that touch are one network, so one cable (or a dynamo) at any belt runs the whole line and the machines it touches: 2 metres a second, one on less than nine tenths of
  the power it wants, none under a fifth. Hold the place button and sweep to lay a line: it follows the aim, turns a corner when you aim two blocks off to a side, and
  runs the way you lay it; aimed at a belt from above it goes on from that belt's end. One click places one belt along your look. It carries what lies on it and who stands on it. The machine
  behind its start (at its level or one up) puts items on it one by one, on two lanes (ADR 0556): 16 a second at full power; the machine or chute at its end
  takes what comes, and while it is full the line stands packed. A chest, a fridge or a silo gives and takes by a `funnel` alone (below). A belt run into another's side fills the lane on its side, so two feeders fill a lane each. Throw a
  stack on a turning belt and it goes on item by item. The place button on a belt takes what lies on that block; walking along it takes nothing.
- The `fast conveyor` ([draft]; `["CRC", "SMS", "CRC"]`: 4 conveyors, 2 rubber, 2 steel plates, an electric motor make 4): a conveyor with a rubber belt and yellow cleats,
  4 metres a second and 32 items a second at full power, 30 W by wire. It is laid, turned and fed as the conveyor is and joins with it; the slower of two in a row sets the
  pace. A sorter it feeds keeps up with it; funnels do too. Ctrl+U over an old line swaps its belts for it and leaves what lies on them. `/give fast conveyor 64`.
  Check: `cargo test -p engine a_fast_belt`, `cargo test -p server an_old_line_becomes_a_fast_one`.
- How much one machine makes ([draft]): a recipe of a machine says it a minute under its time, and the pointer over that text lists all it gives and takes; with an
  assembler open its recipes say it too. The window of a machine at work says it beside how far it is, at full power. `acts="4:inventory,7:view:solder,8:point:600:200"`.
- The `belt tunnel` ([draft]; `["C C", "PPP"]`: 2 conveyors and 3 iron plates make 2) takes a line under whatever is in its way: set one down at the end of a belt, then a second
  further on in the same line, with up to 7 blocks between them. The first is the way in, the second becomes the way out by itself. Items keep their order and pace, and the
  power goes through too (10 W an end). It takes from behind only. `/give belt tunnel 8`. Check: `cargo test -p engine a_tunnel`, `cargo test -p server a_belt_tunnel`.
- A chest's name: the Name button in its window (act `name`), up to 20 letters; empty takes it away. It stands over the window and where you look at the
  chest, for everyone, and stays on a chest aboard a ship.
- The `funnel` (ADR 0613; `["PCP", " P "]`: 3 planks and a copper ingot make 2) moves things between a chest and a belt, no power of its own. Set it on the belt beside
  the chest (the chest at the belt's level or one up), or in line between the two: it finds the chest and the way by itself, out over a belt's start, in over its end.
  Its wide end takes and its narrow end gives, as the yellow arrows point; the place button on it turns the way round (with a block in hand that is placed). On a belt that
  runs by, one that gives fills the lane on its side, and one that takes lets go on what its chest has no room for. Between two holders with no belt it passes two a second.
  Machines, ore carts, the fuel loader, gantries, pads and sorters need none. A world of before funnels gets one over every belt's end at a chest as it loads; where something
  is in the way the belt works on as it did until that is gone. `/give funnel 8`. Check: `cargo test -p server funnels`, `cargo test -p engine a_funnel`.
- The `prospecting drill` (4 logs, a steel ingot, a steel plate, 2 bronze cogs, a wooden shaft; ADR 0475, 0478): it stands over a 2 x 2 (its cell, and the next ones
  forward and left of it), on bare rock under all four, on a shaft (one portable boiler). Use a `steel drill bit` (3 steel ingots, `["I I", " I "]`) on it to fit one;
  it bores 64 m down in about 3 minutes and takes nothing: the rock turns to `cracked stone`, ore and caves are left. The place button on it opens its page: how far
  it is or what holds it, and once done every ore body within 16 m (depth, how far beside, about how many blocks) and the rock top down, with `Save to the map`.
  On the map (M) a saved hole is a blotch in its ores' colours, the same for everyone; the pointer over it reads it, in the Ore view the list has every find by distance and the ore buttons keep the map to one
  ore; a click on a blotch or its row opens its card, with `Mined out` and `Make a waypoint`. A hole wears the bit out: take the drill up and move it. `/give prospecting drill 1`, `/give steel drill bit 4`
  (F10's give rows). Check: `cargo test -p engine survey`, `cargo test -p server prospecting`, `cargo test -p client the_map_keeps`.
- Checks for the conveyor: `cargo test -p engine belt::`, `cargo test -p server conveyors`.
- The `rail` (6 iron ingots round a stick, `["I I", "ISI", "I I"]`, make 16; ADR 0402): lies along your look and turns to meet the rails beside it, round a bend or up a
  block. The `driven rail` (`["IGI", "ISI", "IGI"]`: 6 iron ingots, 2 bronze cogs and a wooden shaft make 4) on a shaft pulls a cart on while the shaft turns, 8 m/s off
  one boiler, and stops it when the shaft stands. The `minecart` (5 iron plates): the place button on a rail puts it there, on the cart rides it; forward pushes off
  the way you look, back brakes, crouch or jump gets out, the dig button takes it up. The `lift` (steel plates, an electric motor and copper wire), powered (3 kW): the place button on it stands you on its floor and it rides
  its shaft of free cells at 2 m/s to the next floor up (a solid cell beside the shaft with room over it), else down, or the shaft's end, and
  stands you on it there; jump gets off on the way. It rides on the power at its shaft's foot (a cable or machine beside the
  bottom cell), and waits on the way while that network falls short. With nothing that places in hand, the place button aimed into
  its shaft from another floor calls the car there, empty. The `ore cart` (a chest over a minecart) carries 27 stacks: the place button opens it, walk against
  it to push it. A conveyor that ends at the rail, and a chute over it fill it where it stands; a chute under its rail and a conveyor that starts beside it
  empty it. Check: `cargo test -p engine rail`, `cargo test -p server cart`; off-screen `acts="2:R,3:walk,6:halt"` (`walk` the forward key held, `jump` the jump key, `halt` lets go).
- What uses the planet's gravity ([draft]): the `gravity rail` (6 steel ingots round a bronze ingot, `["S S", "SBS", "S S"]`, make 16) lies and turns as the rail does, straight or up a
  block only; a cart on it falls by the true pull and loses nothing, so along a straight tunnel between two points (a chord through the rock, deepest in its middle) a
  cart let go at one end coasts to near the other with no power in pi sqrt(R / g) (44 s on the 4 km Terra, 63 s on the 8 km one). The `gravimeter` (`["PGP", "WSW", "PPP"]`:
  steel plates, glass, copper wire, a steel ingot): placed, the place button on it says on a card the pull there, the planet's mean and the difference in mm/s2 (dense ore
  under it reads more, soil and caves less) and which way the ground pulls most; move it and read again. The `balloon` (no recipe since 2026-12-24: an airship does the same; `/give balloon`):
  placed, the place button on it with a `hydrogen tank` in hand fills it (the tank comes back empty) and you stand in its basket; it climbs to where the air holds it (about
  1 km up, under the 1,500 m where breath ends) and drifts with the wind; back vents hydrogen to come down, forward lets its 10 kg of ballast go to climb; you are told when half the ballast and
  all of it is gone; jump gets out (aloft, you fall); down and empty of you it packs into its block. Check: `cargo test -p engine --lib -- gravimeter a_cart_falls balloon`,
  `cargo test -p server --lib -- a_gravimeter_tells a_balloon_climbs`; off-screen (`planet=6144 seed=7`) the balloon
  `acts="2:say:/give balloon,3:say:/give hydrogen tank,3.5:yaw:180,4:1,5:pitch:-65,6:R,6.2:r,8:2,9:R,9.2:r"`, the gravimeter `acts="1:say:/playmode creative,2:say:/give gravimeter,3:1,4:pitch:-35,5:R,5.2:r,7:R,7.2:r"`.
- To the first circuit (ADR 0402): `lead ingot` from 4 lead pebbles, galena rubble or crushed galena in a crucible; a lead and a tin ingot there make 2 `solder`. The `dynamo`
  (`["WIW", "ISI", "WIW"]`: 4 copper wire, 4 iron plates, a wooden shaft) takes 240 W by shaft and gives up to 200 W by wire: about 90 W straight on a portable boiler's
  shaft, 165 W behind one step gear. `copper cable` joins it to what it touches: an `electric lamp` (60 W, full with nearly all of it, dim short of it) and the `vacuum pump`
  (`[" G ", "BCB", "IWI"]`: a pressure gauge, 2 bronze plates, a copper pipe, 2 iron plates, copper wire), which takes 100 W while it has work and turns an `open tube`
  (`["GG", "WI"]`: 2 blown glass, copper wire, an iron plate make 2) into a `vacuum tube`. `["TWT", "WSW", "PPP"]` (2 vacuum tubes, 3 copper wire, solder, 3 planks) makes the
  `circuit`; the world's first is told to everyone. Check: `cargo test -p server dynamo`, `cargo test -p server circuit`.
- Steel (ADR 0399): the `blast furnace` (`["ISI", "SBS", "SSS"]`: 2 iron plates, 6 rubble of any rock, a bloomery) with `bellows` (`["PPP", "LLL",
  "ISC"]`: 3 planks, 3 leather, an iron plate, a wooden shaft, a copper pipe) beside it, turned by a shaft: an iron ingot on `coke` gives a
  steel ingot (1540 C, 6 s); charcoal is not hot enough. Coke: a coal lump in a bloomery (1000 C, 5 s). Its window says "Needs turning bellows" without them; then it does a bloomery's works, and lights no
  fuel for steel until they turn (gone cold, over a minute, it needs the bow drill again). A trip
  hammer makes steel plates, and beats an iron plate into 8 `iron rivet`s; 4 rivets and 2 steel plates make 2 `boiler plate`, which the
  boiler casing, the steel boiler interface and the pressure tank take. Check: `cargo test -p server bellows`.
- Glass (ADR 0399): 4 sand and 1 limestone or marble rubble in a bloomery on charcoal give 3 glass (6 s), with 1 shells in its place 2. Shells lie within 2 blocks of water on most banks and beaches, and are washed up again some days after they were taken. A solar panel takes silicon too.
  Check: `cargo test -p engine glass_is`.
- The wire drawer (ADR 0399), at a workbench (`["PIP", "CSC", "PIP"]`: 2 iron plates, 4 planks, 2 bronze cogs, a wooden shaft): on a shaft as the
  trip hammer; a copper plate in In gives 2 coils of copper wire (4 s at full rate). Three coils over a rubber make 3 copper cable (rubber: strike a knife on a rubber tree's log, R, for a latex every 2 s, the tree kept; the rubber tree grows in the rain forest; two latex in any fire's In cure to a rubber; ADR 0412), one and
  a glass an electric lamp. `/give wire_drawer`. Check: `cargo test -p server wire_drawer`.
- The Electric age's first machines ([draft]): the `electric furnace` (`["PWP", "WBW", "PPP"]`: 5 steel plates, 3 copper wire, a bloomery)
  takes no fuel; on a network it draws 3000 W while it has work and heats toward 1500 C by the share it gets (a bloomery's works, not steel).
  The `electric motor` (`["IWI", "WSW", "IWI"]`: 4 iron plates, 4 copper wire, a wooden shaft) draws 1000 W while its line has work and turns the shaft along
  its axle as a boiler does: a crusher and the bellows at full rate; placed on the top or underside of an upright shaft or
  a gearbox it stands, its axle up, as a wooden shaft does. `/give electric_furnace`, `/give electric_motor`.
  Check: `cargo test -p server electric_`, `cargo test -p engine electric`.
- The `sorter` ([draft]; `["IFI", " C "]`: 2 iron plates, a steel plate, a conveyor): a conveyor piece. The place button with an item in hand
  sets what it picks (one shown on its gate; with the hand empty it gives it back); that item goes off its left side, into a chest or chute
  there or onto a belt, and waits while that is full or gone, the rest straight on. With nothing set (and no shredder at its side) it splits: one aside, one on, all one way
  while the other is full, so a line of them feeds a row of assemblers. `/give sorter`. Check: `cargo test -p server sorter`.
- The `shredder` ([draft]; `["P P", "PCP", "PMP"]`: 6 steel plates, a crusher, an electric motor; 500 W by wire): destroys for good what a belt, a
  funnel, a chute, a bucket elevator or a drill in front of it brings; on less than a fifth of its power it takes nothing. At the left of a sorter with nothing
  set, or at the end of a belt from there, it gets only what has no room further on: the chest at the line's end fills first, and the line runs on. A line
  that only stands (no power, a slower belt, another belt that joins) loses nothing; with a second sorter on the way it is full after 3 s with nothing going on.
  Beside a sorter that is set to an item it destroys all of that. Nothing goes in by hand, and a switch stops it. `/give shredder`. Check: `cargo test -p server shred`.
- The `steam turbine` ([draft]; `["SBS", "BGB", "SBS"]`: 4 steel plates, 4 bronze plates, a generator): put in the steel boiler's casing as a
  generator is; formed, it gives up to 15 kW by wire from the boiler's steam (thick cable carries it), and what it gives the shaft loses.
  `/give steam_turbine`. Check: `cargo test -p server steam_turbine`.
- The `mining drill` ([draft]; `["PMP", "PBP", "P P"]`: 5 steel plates, an electric motor, a steel drill bit): placed facing away from you
  (its head ahead), on a network it draws 4 kW while it has rock ahead and digs a tunnel 3 by 3 along its line, 16 deep at most, a cell at a time (stone in
  2.5 s at full power), through its own hole and caves; what it digs (a pick's rubble, coal's lumps) goes into the chest or chute behind it
  (while that is full it stops and draws nothing), else lies there. It stops at water or lava, anything built, rock no iron pick takes and the end of its reach. `/give mining_drill`.
  Check: `cargo test -p server mining_drill`.
- Welding and the machine shop ([draft], step 4): the `arc welder` (`["STS", "WIW", "SSS"]`: 5 steel plates, thick cable, 2 copper wire, an iron
  ingot), the `lathe` and the `milling machine` (`["SMS", "IGI", "SSS"]` and `["SMS", "GIG", "SSS"]`: steel plates, an electric motor, steel
  ingots, bronze cogs) are machines with a furnace's window, run by wire (5, 3 and 3 kW) at the share they get. The welder joins 2 steel plates into a `welded
  plate`; 4 of them make 4 `welded boiler casing` and 7 round a copper pipe a `welded pressure tank` at a workbench; the lathe a `true shaft` of 2 steel ingots or 4
  `ball bearing` of one and a charcoal; the mill 2 `cut gear` of a steel plate. A steel boiler built of welded casings with no riveted one bursts at 40 bar,
  not 20 (its unused steam never bursts it; dry it still does), the look-at panel says so; the welded tank holds 60 bar on the pipe line, the
  riveted one 25. A true shaft between two ball bearings makes 2 `steel shaft`, a shaft of a tenth of the oak axle's friction. The crystal
  puller now takes a true shaft, 2 ball bearings and a cut gear. `/give arc_welder`, `/give lathe`, `/give milling_machine`.
  Check: `cargo test -p engine welded`, `cargo test -p engine machine_shop`, `cargo test -p engine steel_shaft`.
- The `assembler` ([draft]; `["SMS", "GWG", "SSS"]`: 5 steel plates, an electric motor, 2 bronze cogs, a workbench) makes any grid recipe
  by itself, by wire (2 kW, two seconds for each cell the recipe fills; a carrier rocket four minutes, a compute box, a guidance unit, a satellite bus, a pod or a station module one): place it, open it, click an item in the list and press + on its
  recipe. Its empty slots show faintly what it waits for. Chutes and belts put parts in and take what it made; it takes only its recipe's
  items. Choosing another recipe hands you what no longer belongs. A recipe that keeps a tool (planks with a saw, plates with a hammer) stays
  handwork. `/give assembler`. Check: `cargo test -p engine assembler`, `cargo test -p server assembler`.
- The `machine works` ([draft]) is a multiblock: its `machine works interface` (`["SMS", "GAG", "SSS"]`: steel plates, a motor, 2 cut gears, an assembler)
  with 17 `bus casing`, 3 x 3 x 2, 20 kW. 4 `reduction gear`, 8 motors and 64 steel plates give a `drive unit`; 4 `control board`, 16 copper cable and 32 steel
  plates give a `control unit`, 60 s each. Gears and boards are made only in an assembler. `/give machine_works_interface`, `/give drive_unit 4`.
  Check: `cargo test -p engine bigger_machines`, `cargo test -p server rocket_parts mixed_inputs`.
- Battery tools ([draft], after the machine shop): a `battery pack` (`["PWP", "PBP"]`: steel plates, copper wire, a lead-acid
  battery) holds 300 kJ; carry it anywhere in the hotbar, the rows or the offhand and the tool in hand draws on the first with charge left.
  The `electric drill` (`["DGM", " RP"]`: steel drill bit, cut gear, electric motor, ball bearing, steel plate) mines stone, ore and the rubble rock leaves, the
  `chainsaw` (`["PPG", "PPM", "  R"]`) fells trees and cuts wood, the `angle grinder` (`["QRM", " P "]`: quartz, ball bearing, motor, plate)
  cuts anything metal (machines, metal blocks, cables, rails) loose: each 2.5 times a steel tool's speed, drawing 500 W, 2 kW and 1 kW for
  the dig's seconds. With every pack empty the tool digs as a bare hand. The pack's slot shows its charge as a bar, its tooltip in kJ. The
  `charging bench` (`["WMW", "PPP", "P P"]`: copper cable, electric motor, steel plates) has a chest's slots: packs put in it fill at 1 kW
  while it has power (5 minutes empty to full), and it draws nothing when they are full. A space suit put in it fills its battery too (4 minutes; the lunar armour runs on helium-3). `/give electric_drill`, `/give battery_pack`.
  Off-screen: `acts="1:say:/give electric drill,1:say:/give battery pack,2:pitch:-60,3:L,9:l"`.
  Check: `cargo test -p engine electric_drill battery_pack`, `cargo test -p server charging_bench electric_drill`.
- The `aluminium smelter` and the `arc furnace` are multiblocks ([draft], ADR 0506), built as the steel boiler is: hold the interface and its
  ghost shows the cells still to fill. The smelter: its `aluminium smelter interface` (`["SUS", "TCT", "SSS"]`) in the middle of the front of
  23 `bus casing` (`["SBS"]`: 2 steel plates and a bus bar make 2), 4 deep, 3 wide, 2 high; 8 alumina, 8 coke and 1 `cryolite` in its window
  give 32 aluminium ingots at 960 C in 240 s; with fewer than 8 alumina, 8 coke and 1 cryolite (its bath) it stands warm and makes nothing ([draft]). Cryolite: dig `fluorite` (purple, in
  hydrothermal veins 15 to 80 m down under any land; old worlds get them on their next load), crush 3 rubble to 4 `crushed fluorite`, and in the
  chemical reactor 2 crushed fluorite, 2 sulfuric acid and 1 alumina make 2 cryolite at 250 C. `/give cryolite 4`, `/give fluorite 16`.
  Check: `cargo test -p engine smelters_cryolite`, `cargo test -p server cryolite_bath`. It draws 100 kW by wire, more than a bus bar carries: every wall carries power, so bring cables to several walls. Short of
  power it stands warm and makes nothing. The arc furnace: its `arc furnace interface` (`["CTC", "SUS", "SSS"]`) in the middle of the front
  of 17 bus casings, 3 by 3 by 2; quartz and coke as before, 20 kW into any wall. It needs a cooling loop, as a real one's water-cooled
  walls do: alone it is past 60 C in about 2 minutes, makes no silicon and slows to a tenth of its draw; a copper pipe of water on its
  walls or roof, running to radiators or a cooling tower, holds it cool at full draw. The smelter is cooled by air and needs no loop
  (`cargo test -p server tests::cooling`). A lone old arc furnace block no longer forms anything:
  dig it and build the multiblock. The electrolyser no longer makes aluminium. `/give aluminium_smelter_interface`, `/give bus_casing 32`.
  Check: `cargo test -p server great_current`, `cargo test -p engine powered_through_their_walls`.
- Oil ([draft]): oil lies in basins, a 3 m lens of `oil-bearing limestone` at the top of the limestone right under the shale, on the crest
  of a fold; lumps of `bitumen` (tar) lie on the ground over each field, the prospecting drill names `oil` near one and the gravimeter
  reads less over it (the rock is lighter). An `oil derrick` (`["S S", "SMS", "SPS"]`: steel plates, an electric motor, a copper pipe;
  15 kW by wire) set over a field bores a cased well straight down (to 200 m), and once in the oil pumps crude into its tank of 16
  buckets, a bucket in 30 s while 256 m3 or more of oil rock lie within 16 m of the well's foot, slower as the field drains (the rock it
  emptied turns to limestone; two derricks on one field split it, each drawing only cells the other does not). Right click it with an
  empty bucket for a bucket of crude (the copper one becomes a `crude oil bucket`, any other holds `oil`), otherwise its panel reads the
  well; dug up, it pours its crude out where it stood. Crude goes by bucket. The `refinery column` is a multiblock: its `refinery column interface` (`["SGS", "PHP", "SSS"]`)
  under 5 `column section` (`["SPS", "SBS"]` make 2), one block across and six high; 30 kW by wire into any section heats it to 450 C. A
  full bucket of crude (any bucket; a part-full one is refused) in its window gives a `naphtha`, a `diesel` and a `heavy residue` at 350 C (the bucket back); a heavy residue gives a
  `lubricant` and a `bitumen` at 400 C. Naphtha and diesel are fuels over three times a coal lump; naphtha with a water bucket makes 4
  `plastic` in the chemical reactor (steam cracking; Bakelite still makes it early); plastic coats copper wire into cable as rubber does (`["CCC", " P "]`, 3) and every chip now takes one; lubricant on the lathe turns 6
  ball bearings from a steel ingot; `["GBG"]` (gravel, bitumen) lays 3 `asphalt`, walked on 1.3 times as fast. `/give oil_derrick`,
  `/give refinery_column_interface`, `/give column_section 5`, `/give crude_oil_bucket` or `/give steel bucket of oil`. Check: `cargo test -p server tests::oil`,
  `cargo test -p engine oil`, `cargo test -p engine road_of_asphalt`.
- Mirror building (ADR 0614): look at the block in the middle of what you build, along its length, and press N: what you place on one side also goes down on the other, turned as in a
  mirror and paid for from your pack. N again puts the middle between two blocks (for an even width), and once more turns it off. The plane is drawn, and the other half's ghost
  shows before you place. A panel says it is on and what N does next; walking 160 m away, or into a player drone and back, turns it off. Digging takes one side only, and pieces of the BlockCutter go down on one side only. Check: `cargo test -p server a_mirror`, `cargo test -p engine mirror::`.
- Spaceships ([draft]): lay `launch pad` blocks as a floor and build on them, of any blocks: what is joined to the `cockpit` is the ship. It
  needs a `ship engine` (845 kN, lifts about 60 t) under it with nothing right below it but the pad, and a `fuel tank` (1000 kg); `ship hull` and `ship window`
  are the light walls. Use `propellant canister`s on a tank to fill it (250 kg each, the empty canister comes back). The place button on the cockpit sits you down
  and the ship says which keys do what. Before it leaves the ground a checklist stands at the left: READY or NOT READY, and under it only what is wrong (of destination, engines,
  fuel, life support, way up, crew, the map of Luna): red keeps it down, amber is your own risk. When READY, a tap of jump, or a world picked with the map key, starts the count: 10 s on a ship's first flight, 5 later.
  The engines light at 3 and it climbs to 30 m by itself; sprint (Ctrl), or the same world picked again, stops the count. Everyone on the server is told of a first flight and of a trip to another
  world. A ship that cannot fly shows all that is wrong with it on the same list. Check: `cargo test -p server tests::liftoff`.
  On another world the list has a line "Way home" when there is not enough fuel to fly to Terra: how many canisters more that takes. The panel shown on landing always has it.
  "Reach" stands there when the fuel takes it to no other world, or to some but not back; the map shows which. At the right stands a picture of your craft, an airship's too while it
  stands on the ground: cut open and seen from its side, what flies it framed and named (cockpit, fuel, engines; wheel, burner, propellers). Too heavy on one side, the ship is seen from behind, and the
  middle of its weight, an arrow and "Move weight left" say what to do (on a screen too small for the picture the list says it). A leak in the cabin is framed red. A craft that cannot fly shows the same picture, for 15 s after you use its cockpit or wheel, with
  what keeps it down in red (empty tanks, engines too weak, a second seat, no launch pad under it). Check: `cargo test -p client shipcheck`.
  In flight jump climbs, sprint (Ctrl) sinks and lands, crouch (Shift) gets you up from the seat, forward, back and the sides fly it
  the way you look; let go and it hovers. Over 1,500 m the air has ended and it flies free: a push goes on until you brake (back), and with enough
  speed sideways (about 350 m/s, 2 km over Terra) it goes round with the engines off; with less it falls. A line in the sky shows where you go with the engines off: green stays up, amber and red comes down, a cross where. On it stand its highest and lowest point, and a ring where to burn for the world you picked, which is ringed and named in the sky too. With only what coming down takes left in the tanks it says so and lands. **Y turns the ship by hand** (low down it hovers until you first turn it or burn): W and S tip its top
  forward and back, A and D sideways, Q and E roll it, Space burns along the way its engines point and sprint (Ctrl) burns gently; let go it stays so. A ball at the
  bottom shows sky, ground and the directions of the flight, and 1 to 7, in the hotbar's place, have the computer hold one: still, prograde, retrograde, radial out and in, normal and
  antinormal, each with a plain word under its sign (Still, Ahead, Back, Up, Down, Left, Right). The keys that fly it stand at the left (after 20 s behind a tap of G), those of the computer's way or of yours, whichever holds. Under 60 m, or falling too fast to stop in time, the computer flies it again; Y, X or a trip hands it back too. **To another world** the autopilot climbs, tips over into an orbit, waits for the side away from its goal, burns there, is braked into an orbit at the goal, goes round a little and lands; a world too small to go round it leaves and meets straight.
  Between two worlds a line shows how far of the way is behind you (with the time left, for who walks about); the view from outside rises over your ship, so that you see that world past it. On the last way to the space station it turns by itself until the station stands beside your ship, unless you move the mouse. "Whole ship" on the checklist warns of hull, engines or legs that touch the ship but stand off the launch pad: they stay behind.
  Come down on another world and its name stands large on the screen, with whether anybody was ever there before you and what waits outside for you in what you wear: the air, the cold or heat, the pull. Everyone else hears who landed where.
  Take the stick or press Y on the way up or in orbit and the goal stays marked: the strip counts down to the burn, a ring in the sky says "Burn here", and the crossing begins once your own way leads there. The goal catches the ship and you have it back in orbit. It costs no more than the autopilot; a burn elsewhere only makes your orbit wider. `/stage burn` begins 30 s before that burn by hand, `/stage auto` the same with the autopilot (both need the full-size world: at `planet=768` there is no orbit to wait in). Check: `cargo test -p server the_autopilot_goes a_pilot_flies_to_luna a_trip`.
  A ship that strikes the ground at 15 m/s or more breaks where it is weakest, more pieces the faster, with a bang,
  dust and a crater (a few metres, 16 m at the most); the pieces lie there as blocks, its cargo round them, its propellant is gone. A ship that comes fast through air burns: fire round it, a tail behind it, shaking and a roar (it harms nothing, and there is none without air). A huge ship never lands, but with empty tanks and a path that ends in the air it breaks up there, and you stand on the ground unhurt. `/stage` puts you straight into one of these to look at or to film, in creative and from the ground (the ready-made ship is built beside you): `/stage pad` at the helm with the lift-off checklist up, `/stage orbit` and `/stage fall` at the helm 2,200 m up, on a green path and on a red one, `/stage hand` turning it by hand, `/stage trip`, `burn` and `auto` as above and below, `/stage arrive [Mars]` the last seconds of a trip and the landing after it, `/stage entry` at the helm 1,700 m up, coming in at 260 m/s in fire, `/stage dock` in one that flies the last 50 m or so to the space station with its tanks low (a station with fuel is put up if there is none, and stays), `/stage streak [m/s]` (240) a burning ship that crosses the sky before you and strikes, `/stage huge` a huge ship with empty tanks that breaks up in the air ahead, `/stage crash [m/s]` (45, 1 to 300) a ship that falls 45 m ahead of you (off-screen `run=play flat=1 planet=768 save=0 seconds=15 acts="1:say:/playmode creative,2:m:0:-470,4:say:/stage crash 40,4.4:photo"`). **X matches speed**: look at another ship or
  the station (within 3 km) and the ship goes as that goes, look anywhere else and it stands still over the ground; X again, or a new push on the stick, lets go. Under 300 m
  the landing view at the right shows the ground under the ship from straight above, its footprint green where it stands even and red where it does not.
  Engines count where they stand: a ship whose weight is far off its engines handles slower (never less than half, and it never tips over), and without `side thruster`s it brakes and
  slides by leaning only. A side thruster (2 from the rocket works) pushes away from its nozzle, which faces you as you place it; put one on every side. **The map key (M) opens the map in its Travel view**: beside the station and every world
  stands how long it takes or what is missing (its name grey: out of reach; yellow: one way, without fuel to come back on); a click on one gives its card with `Fly here`, and the ship flies there and lands by itself (Luna 5 minutes, Venus 15,
  Mars 20). With no place picked it lands where you last left that world, or the first time beside your probe, on level ground, or the least uneven near it for a wide ship. Landing by itself it falls, and brakes late: that saves fuel. It says how many canisters to take along for the way back. `Call it off` on the same world gives you the helm back, `Fly here` on the world you are over lands it. A click on the ground there picks a landing spot, on this world or another: zoom in, click, `Land here`, which says first how long it takes or what is missing; it comes
  down on the nearest even ground, shown green (home, waypoints and other ships have `Land here` on their cards too).
  **On the way to another world the map opens on it** ([draft]): click its ground and the ship scans it (6 s, 400 m round: `[scan]` in `data/voyage.toml`), which puts its large ores on your map; `Land here` makes it the landing spot, as often as you like, and
  `Lay out a base` puts a blueprint in your hand over the map: click lays it out, `R` turns, `F` mirrors, `Ctrl+Z` takes back, `Esc` or `Done` ends. Red is in the way or where the ship comes down. The ghosts are blue on the map and stand there when you land. Any ship, small ones too.
  Off-screen: `/stage trip Luna`, then `map`, `globe:site:<latitude>:<longitude>`, `globe:do:Land here`, `globe:lay`, `globe:lay:turn`, `back`, `flip`, `stop`, `globe:lay:block:<name>`. Check: `cargo test -p server sites::`. The strip at the top
  says what the ship is doing, the time left and the fuel, and warns when something is wrong. (1 to 9 pick a world without the screen, Terra first.) Luna wants a `luna probe` landed there first, for its map (not in creative, nor by hand). Get up over the air and the ship waits, engines off (match speed on: it holds its place); outside, within 150 m, you float along with it: the walk keys, jump and the down key move you round it and back in. It lands by itself when it comes down to the air, when it falls so fast that braking cannot wait, or a minute after everybody has gone more than 1 km away (in an orbit that stays, not while somebody who left the server was aboard); who still floats beside it is taken in first. The crouch key (Shift) gets you up from the cockpit, between two
  worlds too: walk about in flight, open the chests and use the workbench aboard, and see at the top how long yet. With nobody at the helm
  it lands itself under 1,500 m. F5 shows the whole ship. Landed, it is blocks again. In creative: `/structure ship`, five blocks
  ahead of you or further where it would stand on you, filled when you sit down. If the cabin lets its air out, the checklist's "Life support" line says what
  is open and where from the seat, and the drawing beside it marks the place red. Off-screen: `acts="1:say:/playmode creative,2:say:/structure ship"`. Check: `cargo test -p server tests::ships`,
  `cargo test -p engine ship::`.
  A `fuel loader` against the edge of the launch pad (level with it, or on the ground beside a pad laid flush) fills every tank over that pad by itself, four
  canisters or fusion cells a second. Belts and chutes put only fuel into it and take only the empties out. Over its window stands how full the ship is or what is
  missing. (So it does over a robot station, robot chests, a mass driver, a cargo catcher and an air unit: what each needs next, [draft], 2026-12-26; aboard in flight a life support tells how long its oxygen lasts, a robot station whether it mends the ship.) `/give fuel_loader`. Check: `cargo test -p server tests::ships`.
  **A cargo run** ([draft], 2026-12-26, `server::cargo`): a ship remembers the last two launch pads it left from. At its helm on the second one the match speed key (X) makes
  it fly between the two by itself, with nobody aboard; the same key stops it, and flying it down anywhere else does too. Get out: a `cargo unloader` against the edge of the
  pad empties its chests, a `cargo loader` there fills them (belts feed and empty both; four stacks a second each), it waits for a `fuel loader` with fuel beside the pad, and
  leaves when it is full, or a minute after the last thing was loaded. It comes down on the very cells it stood on. It does not leave with someone in or on it, with something over it, with something on its
  other pad, or without fuel for both ways (for one way, if a fuel loader stands at the other pad). What it waits for stands over the loaders' windows, and trouble that lasts a
  minute is told on a card. It carries what lies in chests, fridges and silos. Not for airships, nor for ships too big to land. Check: `cargo test -p server tests::cargo`.
  A larger engine, 3 x 3 x 3 with its interface at the middle of the bottom: 26 `engine frame`s make the `large ship engine` (7.77 MN). It
  flies whole or not at all: lay pads under all of it. A `ship life support` with an oxygen tank in it keeps a closed cabin fit to breathe; `airlock
  hatch`es close it. `fuel tank`s that touch, on any side and in any shape, are one tank: they look like one, fill as one, by the stack, and one dug out leaves
  its fuel to the rest as far as that has room. `/structure large-ship` stands a ready-made one. The
  `fusion ship engine` is as large (its interface in 26 `engine frame`s, 12 MN), holds its own 27 `fusion cell`s and flies on no ship with kerosene aboard:
  Luna 2 minutes, Venus 6, Mars 8, Mercury 10, Ceres 11, Jupiter 15, Saturn 20, Uranus 25, Neptune 30, Pluto 33, their moons the same (over a gas giant the ship circles). `/structure fusion-ship`.
  To shape a hull: `ship hull slope` and `ship hull overhang` lean in and out, `ship hull edge` rounds an upright corner, `ship hull corner` a slope's; they turn as
  you face. `dark ship hull` and `dark ship hull edge` are the heat shield's colour. `landing leg`s on a `landing foot`; a `ship nose` caps a hull 7 wide, a `large ship nose`
  one 9 wide (one block, set on the middle of the roof). The ready-made large and fusion ship are boarded by the `iron ladder` up their side to the hatch.
  The landing legs and any ladder that hangs under the ship or down its side fold away by themselves from 80 m up and come down again under 50 m; no key.
- A copilot ([draft], 2026-12-26): put a `copilot seat` (melted together at the rocket works: 8 hull panels and a wiring harness) in the cabin and sit down with the place button.
  You see what the pilot sees (speed, height, fuel, the checklist, the path in the sky, the map with all trips) and fly nothing. F5 looks from inside or outside, the place
  button shows the ship cut open with how hard its engines burn and any hole framed red, M opens the map, Shift gets you up. On the way to another world you may leave it for a drone at a base,
  as the pilot may, and sit in it again after. As many seats as you like, on an airship too;
  a ship with only copilots aboard does what a ship without a pilot does. Check: `cargo test -p server copilot`.
- A ship in flight (ADR 0634): its blocks can be mined, chests give what they hold to you, but not the cockpit or the last engine or tank, and nothing can be placed. Who
  steps off in free flight keeps the ship's speed; between two worlds you are put back beside the cockpit. Sitting down at a cockpit or an airship wheel shows the ship from
  behind (third person); getting up gives back the view you had. In space the engines are heard only inside a cabin with life support, faintly.
- Dangers in space (ADR 0610, `data/dangers.toml`): on a ship's crossing a meteoroid may come (none on the way to a space station; about one in every second trip to Luna, two or three on
  a chemical trip to Mars). You are told 30 s ahead which side it strikes, and the place is marked. Through the cabin's wall it makes a hole that loses 2.5 kg of oxygen a
  second from the life support (a full tank lasts some five minutes) and takes 2 hearts from who stands beside it, never the last. The place button on
  the hole with a `hull patch` (`["R", "P", "R"]`: rubber, hull panel; makes 4) closes it; a `robot station` aboard with a `builder robot` in it does it by itself
  in 12 s with patches from any chest aboard. A shut door cuts a leak off. A `meteor shield` (`["PFP"]`: duralumin plate, carbon fibre; makes 4, 60 kg) set
  outside the hull stops one, as does any block outside the cabin's own walls. A solar storm comes through a ship's walls by their weight: behind one
  wall of ship hull a whole one just makes you sick, between full tanks it does nothing. Nothing strikes or leaks while anyone aboard is logged off, and landing closes
  the holes. `/shiphit` (creative) sends one at the ship you are in. Check: `cargo test -p server tests::dangers`, `cargo test -p engine dangers::`.
- Things break on a long trip ([draft], `[fault]` in `data/dangers.toml`): rarely on the way to Luna, about two on a trip to Mars, five to Jupiter; none with somebody aboard logged off, and
  none in a ship with no cabin. A coolant leak in a cabin wall halves the ship's speed; a short circuit stops a life support after two minutes (a second one goes on). Each is marked in
  the ship and named at the top of the screen. The place button on the spot, 12 times, mends it; with a `copper pipe` (leak) or a `copper wire` (short circuit) in the pack 3 times. A builder robot
  in a robot station aboard does it by itself in 20 s. A ship whose engines push twice what it needs leaks half as often. `/shipfault [coolant, short]` (creative) breaks something.
- Life on a long flight ([draft], `data/voyage.toml`; all of it works in any ship with a cabin):
  Between two worlds jump, held at the helm, boosts the engines (data/voyage.toml `[boost]`): the hotter the bar, the faster, up to six times;
  too long over its red end, which moves, and they stop and a coolant pipe bursts. Try: `/stage trip Luna`, then hold Space.
  `sleeping pod` (`["PGP","PBP","PWP"]`: hull panel, glass, bed, wiring harness; two blocks long): the place button lies down in it, jump or the down key gets up. Between two worlds, with everyone
  aboard in one, the trip runs up to 100 times as fast, so any takes about half a minute; the rest of the world goes on at its own pace. The crew is woken 45 s before the end, and
  at once when something needs hands that no robot sees to. What the ship does on the way (its garden, repairs, meteoroids, oxygen lost) goes on at the ship's pace.
  `garden bed` (`["LDL","PWP"]`: electric lamp, dirt, hull panel, water bucket; makes 2): the place button with a crop in hand plants it, and picks what is ripe, which is sown again. It
  needs no water and no sun, and grows twice as fast as a field; on the ground too.
  A `star telescope` standing in the ship: the place button looks through it, past the hull and straight at the world the ship flies to, and stays on it as the ship turns; hold the dig button on the world the ship flies to and every 8 s an ore body near the sight is on everyone's
  map, the largest from far off, smaller ones nearer. `ship window`s side by side have no bars between them.
  To see it at once: `/stage trip` (creative, on the ground; `/stage trip Luna` for another world) puts you in a ship with all of it a minute after it set out, `/shipfault` breaks something. Off-screen the act `aboard:<name>` turns the look to
  the nearest such block (`acts="2:say:/playmode creative,8:say:/stage trip,16:R,22:aboard:sleeping pod,27:R"`).
  Check: `cargo test -p server tests::voyage`, `cargo test -p engine voyage::`.
- Airships (ADR 0612, hold G on the airship wheel for its Ponder page): build a bag of `balloon cloth` (8 plant fibre make 24; red, black, green and orange with berries, charcoal, a copper
  nugget or clay), any shape, a round one too (cloth holds to cloth corner to corner), closed at the top and sides and open below. Join a deck to it with a `balloon burner` under the opening and an `airship wheel`. Put wood,
  charcoal or coal in the burner and use the wheel: jump climbs, sprint (Ctrl) sinks and lands, crouch (Shift) gets you up, let go and it hangs in the wind. The strip on top says how hot the bag is and how long the fuel
  lasts; the wheel says what is wrong when it cannot fly, and how much more bag it needs. Use the place button on the burner in flight with fuel in hand to feed it.
  `airship propeller`s looking the way the wheel looks, with an `airship engine` (coal) or an electric motor and batteries: forward and back push it, left and right turn it. A
  `hydrogen valve` with a hydrogen tank floats it for no fuel; any fire aboard then sets it alight. To try it: `/start airship`. Breaking the wheel lets the bag's hydrogen go. Numbers in `data/airships.toml`.
  Check: `cargo test -p server tests::airships`, `cargo test -p engine airship::`.
- Dials you place (ADR 0615): `gauge` (how full), `height dial`, `speed dial`, `air dial`, `horizon ball` and `nav table`, for a ship, an airship or a wall at home. A dial faces you as you
  place it. On a wall the gauge reads what it hangs on (a ship's tanks, a pipe or tank of a liquid, a battery, a chest), the speed dial the wind, the air dial the room of a habitat air unit or
  the open air; look at one for its number. Aboard they show the ship's own fuel, height, speed and the oxygen left, the same for everyone, and red is low. The height dial ends at
  1,500 m, where the air does, with more room for the last 100 m; each quarter of the speed dial is ten times as fast as the one before. The ball's blue half stays up. The nav table shows a globe of
  the world you fly to, and the place button on it opens the map.
  **A dial can act**: the place button on it (no block in hand; aboard in flight too) goes through its rules and back to none. Gauge: alarm under 20 %, under 50 %, or when full; air: alarm, or shut the doors beside
  it, under 20 %; height: alarm under 100 m, shut the doors beside it over 1,400 m, or open them under that; speed: alarm over 20 or 100 m/s. The alarm rings six seconds and says why to all within 48 m.
  An `automatic switch` hanging on a dial is closed while its rule holds, for a lamp or a pump. Check: `cargo test -p server tests::dials`.
- Rocket parts ([draft]; the whole chain and its costs are in `docs/plans/rocket-parts.md`): ten machines run by wire. The `hydraulic press`
  and `extruder` make plates, tubes and wire 8 at a time, the `ball mill` and `flotation cell` do ore in batches, the `machining centre`,
  `autoclave` and `cryocooler` make blades, composites and liquid oxygen, and the `industrial assembler` is an assembler at four times
  the speed. Two are multiblocks: the `induction furnace interface` with 17 `bus casing` (3 x 3 x 2, batches of 32 ingots,
  bronze, solder and duralumin) and the `rocket works interface` with 74 `works casing` (5 x 5 x 3, engines, heat shields and landing struts). `/give hydraulic_press`,
  `/give rocket_works_interface`, `/give works_casing 74`, `/give engine_core`, `/give propellant_canister 16`. The journal's Compute
  age walks through it. Check: `cargo test -p server rocket_parts`, `cargo test -p engine recipes::`.
- Big power ([draft]; `docs/plans/electric-to-space.md`): the `diesel generator` (40 kW), the `steam plant interface` with 35 `plant casing` (4 deep, 3 wide,
  3 high: 250 kW) and the `uranium reactor interface` with 99 `reactor casing` (5 x 5 x 4: 1.5 MW) start by themselves when their network asks and burn by what it asks.
  Diesel and coal burn only where the air holds oxygen, so on Terra or in a sealed room of air; elsewhere they keep their fuel and say so. Reactors and isotopes need none.
  The reactor burns `uranium rod`s, wants a cooling loop and radiates from its front. `busway` carries 300 kW, a `grid transformer` with steel power poles 2 MW, a
  `battery rack` holds 17 kWh, a `radioisotope generator` gives 500 W for ever. `/give diesel_generator`, `/give steam_plant_interface`, `/give plant_casing 35`,
  `/give uranium_reactor_interface`, `/give reactor_casing 99`, `/give uranium_rod`. Check: `cargo test -p server bigpower`.

## Satellites and flights to Luna

- Build a **launch gantry** under open sky, and **mission control** (200 W by wire) within 96 m of it. Use mission control: the map opens in its **Launches** view,
  with every gantry and landing pad, what a gantry still lacks, what flies and what is in orbit. **Stop its launches** holds a gantry's rockets back, **Land on any
  pad** picks the landing pad when there are more. Zoomed out, lines show the cargo routes and dots what flies along them. The map key shows the same from anywhere.
- A gantry is set on its card there: at its lit mission control, or from anywhere once a **relay satellite** is over that world.
  Nobody having set it, it flies to a world with ground in reach. From the moons of Jupiter, Saturn, Uranus and Neptune, from Pluto and
  Ceres no rocket reaches Terra, and picking a destination there says so: a mass driver throws cargo home where there is no air, your ship takes it from
  everywhere ([draft], 2026-12-26). Check: `cargo test -p server what_is_mined`.
- Put a carrier rocket, propellant canisters and one payload in the gantry (by hand, chute or belt) and close it: it launches after ten
  seconds. Open it again to stop the count.
- Payloads: survey, mapping, weather, relay and power satellite (the last needs a **rectenna** on the ground), luna probe, and after a probe has landed, supply pod
  (it takes up to nine other stacks in the gantry along).
- The space station: launch a **station module** and the station stands over the gantry's side of the planet; each one after it makes it
  longer (8 at the most). Launch a **crew capsule** and stand beside the gantry: it takes you up. There is air inside, none outside. Stand on
  the yellow **docking hatch** in the floor for five seconds to go home. The station is dug and built on as any block build.
- **Refuel at the station** (ADR 0588): launch a **fuel tanker** with more propellant canisters in the gantry than the launch burns (8), up to four
  stacks, or with fusion cells: they fill the station's tanks (80 t of propellant and 648 kg of fusion cells for each module), the empties stay in the
  gantry. With a landing pad on the ground its rocket and the tanker come back. At a ship's helm the map key, the station in the list and `Fly here` flies there (2 minutes, fusion 1); it docks
  at the tunnel and fills up by itself; the map key then shows where to go next, jump casts off. A trip the tanks do not reach stops at the station by itself when that
  is enough. Docked, `Step inside` on the station's card takes you inside, and the yellow hatch leads back to the ship. Mission control shows the station's fuel. `/give fuel_tanker`. In
  creative a docked ship fills up for nothing. Check: `cargo test -p server station`, `cargo test -p server tanker`.
- **Orbits:** each satellite has its own path (survey and mapping low over the poles, the others over one place on the equator), and mission control can
  set another for its gantry. With the satellite in the gantry, **Another path** on its card goes through the ready-made ones: over the poles, tilted, round the equator, stretched with its lowest or
  its longest part over here, and back to the satellite's own. **Low point**, **High point** and **Tilt** change one thing a step at a time, **Slowest over here** swaps the low and the high end. The card says how much of the ground it can see, how long a round takes and the
  smallest ore body it finds; mission control says when the canisters are too few (higher takes more). The map (M) shows the ground it will pass over in orange, and where every satellite goes next in blue. Low sees small ore bodies
  in a narrow strip; high sees a wide strip but only the large ones. Check: `cargo test -p server tests::space`, `cargo test -p engine orbit::`.
- A **lab capsule** is back after 10 minutes with 8 crystals for each module of the station; they make crystal solar panels (45 %, a plain one is 20 %).
- **Cargo routes:** a **landing pad** (a chest) on the other body takes the supply pod with its rocket whole, so both can fly again: the way back costs
  propellant alone. A gantry and a pad on Terra and on Luna, belts from pad to gantry, and goods go round by themselves. A
  rocket fed by belts leaves when it is full, or after five minutes with what it has; closed by hand it goes at once. A full pad holds the
  next rocket on the ground until there is room. A route with no launch for 15 minutes says on
  a card what it is missing.
- **Other planets:** **Fly somewhere else** on a gantry's card lists the worlds a carrier rocket reaches from there, the nearest first, with the time; click one. To begin with
  it is the moon (Mars: 20 min and 48 canisters). Send a probe
  first, or build a landing pad there. Give each destination a gantry of its own.
- To try it at once in creative: place the three blocks, then `/give carrier_rocket`, `/give propellant_canister 8` and `/give survey_satellite`.
- Trains by wire ([draft]): an `electric rail` (200 W) pulls a cart to 14 m/s and passes its current to the rail beside it; one every 20 blocks keeps a
  line moving. A `station rail` holds an ore cart while things go in or out, and sends it the way its arrows point 5 s after the last; a rider pushes
  off with forward. Two that point at each other make a shuttle.
- Digging, lifting and storing ([draft]; `docs/plans/electric-to-space.md`): the `quarry` (9 x 9, 48 deep, 40 kW) and the `tunnel borer` (3 x 3, 64 long, 30 kW) dig
  ahead of themselves into the chest or belt behind. `bucket elevator`s stacked lift what a belt brings to the top (wire at the lowest). A `silo` holds 8192 of one
  thing: use a stack on it to put it in, anything else to take one. Check: `cargo test -p server goods`, `cargo test -p server diggers`.
- Simple signals ([draft]): hang an `automatic switch` on a chest, silo, machine, battery, dial or launch gantry and right click it for its page. **Link** closes the page: right click each
  machine, belt or funnel it should stop (again to let go; up to 22, 64 m off), Esc when done. They stop when what it hangs on is full and go on at half, or the other way round (run once full,
  until empty). **Count** makes it wait for a thing: left click a stack more, right click one less, 0 takes it off. The wire through it is still cut and joined as well. On a launch gantry, count its cargo: the
  supply rocket or tanker leaves when all of that is there and not before, and belts bring only that; with nothing counted it leaves as without a switch. What a switch stops says so when looked at and in the Factory view.
  Check: `cargo test -p server signals::`, `cargo test -p engine signal::`.

## Flying robots

- Wire a **robot station** (10 kW), put **cargo robots** and **builder robots** in it. It covers 32 m; stations within 64 m of each
  other work as one network.
- Carrying: robots take from **supply chests** and **storage chests** and fill **request chests**. A request chest's top row says what it
  wants: one item there asks for a full stack, two for two. Belts, chutes and robots leave that row alone.
- Building: with a **building plan** in hand, the place button on two corners draws what is built between them (at most 48 blocks a side,
  4096 blocks); used on a ship's cockpit it saves the whole ship on its pad at once, and says how many of each block it takes; the place button with the **drawn plan** lays it out on the block looked at, turned with you, and again takes it back. The
  robots take the blocks from the chests, or fill the ghosts in by hand: each block goes down turned as its ghost, and the plan says what you still need. A **clearing plan** on two corners marks what is to go, and again unmarks it.
- Repair: what a fire, an impact or a melt takes within a station's reach is laid out to be built again by itself. So is what only a furnace makes: glass, sintered regolith, a ship engine ([draft], 2026-12-26).
- When builder robots can't go on with what is laid out, the nearest robot station says why ([draft]): no builder robot, or how many of which
  block its chests are short of, as soon as it is laid out. It stands in the map's Factory view too (P): click it to find the station.
- `/robots` says how the networks stand; `/robots cancel` drops all work laid out.

## Blueprints ([draft])

- **Copy**: `Ctrl+C`, then two corners (click both, or press on one and let go on the other). The box takes in what stands on it; the wheel
  makes it higher, `Shift`+wheel deeper; at most 128 blocks a side, 32,768 blocks. What machines are set to comes along: recipes, filters,
  signs, request chests, power lines. The copy is in your hand at once.
- **In your hand**: click lays it out as ghosts, `R` turns it (`Shift+R` back), `F` mirrors it, the wheel lifts it, `Esc` puts it away.
  Its panel names all these keys for 20 s, then only `Esc` and, with something in the way that can be built over, `Shift`+click; a tap of G shows them all, to stay.
  What is in the way has a red outline and stays; `Shift`+click builds over it (never over natural rock). `Ctrl+V`: the last copy again.
- **Ghosts**: the place button on one builds it out of your pack (hold and sweep), the dig button lets it go. Builder robots in reach
  build them by themselves and set the machines. In creative they stand at once.
- **A ghost of any block**: `L`, All blocks, click one; or the pick button (middle mouse) on a block or ghost you have none of (Shift: always the ghost). Drag to lay a row; belts run
  the way you drag, round one corner.
- `Ctrl+X` copies and marks what stands there to go; `Delete` only marks it, and drops ghosts.
- **Upgrade in one sweep**: `Ctrl+U` and two corners lays out the better kind of every machine there (`Ctrl+Shift+U` the plainer); a robot
  swaps each in place, contents and settings kept. What is better than what: `data/upgrades.toml`.
- **What the ghosts take** (2026-12-26): with ghosts within 32 m, a card at the right counts them and shows each thing they are built of as "you hold/needed", what you are short of first. It goes with the last ghost. Not in creative.
- `Ctrl+Z` takes back what you laid out, `Ctrl+Y` lays it out again.
- **From a ship on its way**: `Lay out a base` on the map, see the ships above.
- **The window** (`L`): keep, name, delete; books hold 64 each (`Shift`+wheel in hand turns the page); Share gives the chosen blueprint or
  book to everyone playing, who find it on top of their own; Copy text gives a line to send to a friend who isn't, Paste text takes one. They are kept in `blueprints.txt` beside the settings, for every world you play.
- For films: `acts=` takes `prints`, `prints:blocks`, `bp:copy`, `cut`, `clear`, `upgrade`, `down`, `paste`, `undo`, `redo`, `turn`, `flip`, `bp:ghost:<block>`,
  `bp:use:<n>` (the n-th kept, from 0).

## Saturn's moons (ADR 0653)

- `/goto titan`, `/goto enceladus` and the rest land there. Titan's air is thick but has no oxygen: wear a suit.
- **Wings** (`/give wings`), worn on the back: jump, then hold jump in the air to glide where you look; forward flaps and climbs. On Titan
  you fly by your own strength; at home you only glide.
- A **methane pump** on the shore of a methane lake or sea (up to four blocks over it), with power, fills empty tanks. A **plume catcher** in the mouth of one of
  Enceladus's jets (south pole) fills empty tanks with water and needs no wire.
- **Soot sand** from Titan's dunes gives plastic in the chemical reactor.
- **A boat** (`/give boat`): look at a sea and place it, get in as in a rover. A battery and a crate, two seats; it floats on water too.
- **Waves** stand up to 4 m high far out on Titan's seas and pass slowly; near the shore there are none.
- **Flood valleys**: blue dots on the map ring each. Every two hours one floods, up to 6 blocks over the river, five minutes after its storm
  gathers; machines under it are washed loose, walls stand. `/flood` tells of the nearest, `/flood go` (creative) stands you at the next one due.
- **Ice volcanoes**: red dots, as Venus's vents, with slush for lava. `/erupt` and `/erupt go` work there.
- **Fuel works** (beside a lake; ice and 16 empty canisters make 16 of rocket fuel) and **plastic works** (2 soot sand make 32 plastic).
- `murk=0` leaves Titan's and Venus's haze out, `jets=0` the drawn jets and geysers.
- Asteroids drift by on every long trip: thick between Mars and Jupiter and past Neptune, a few everywhere else. They are solid: the autopilot goes
  round them, and flown by hand a ship that hits one bounces off with holes in its hull (6 m/s or more; from 25 m/s its engines leak coolant too). You are told of a rock
  ahead some seconds before. None breaks a ship up or kills you, and there are none close to a world. `/stage rock [m/s]` (creative, on the ground) puts you
  400 m before one. You can't land on them or mine them, and out of the ship you float through them. Pictures: `run=stand trip=Terra,Jupiter,540 yaw=35` looks out of a fusion ship 540 s into that crossing (yaw 0: ahead); `rocks=0` leaves them
  out, `rocks_speed=` shows them as from a ship that fast (m/s).
- Planets' rings: fly into Saturn's and there is ice all round you (a ship bounces off lumps of some 5 m across or more, and goes through the smaller). Keep pace with it and you drift among the rocks.
  Look at a planet with the sun behind it to see its dust rings glow: Jupiter, Uranus and Neptune have them too. Pictures: `run=stand body=11 at=1,0.4,0.0004
  eye=<0.75 of its radius>` stands in the thick one, its plane upright before you.
- Many pictures of one load: `run=stand stops=<file> shot=out/x.png`, a line a picture: `name body=17 at=x,y,z eye=4 pitch=-4 yaw=90 sun=30
  settle=6`; what a line leaves out stays as before. `sun=` picks the time by the sun's height; `over=saturn,14,90` picks the place, where that
  world stands 14 degrees up (`over=sun,...` the sun, `over=magnet,75` the stand's own northern magnetic pole, the side counted from midnight); `over=saturn,14,sun`
  with `sun=` waits until it is well lit there, the sun up behind you. `from_sun=150` picks the yaw, 150 degrees round from the sun (180 has it at your back).
  `craft=boat,9` lays a boat (or a rover) nine metres ahead; `craft=boat,12,0.5` has it go round and round there at half power (`fx=1` for its wake).

## The small moons and the icy ones ([draft])

- New worlds only (generation 40). `/goto hyperion`, `/goto amalthea`, `phoebe`, `puck`, `proteus`, `nereid`: each has ground of its own now. `/goto callisto` comes down near
  a field of ice spires.
- Look for ice arches, boulders, stone tables, crystals and frost blades on the icy moons of Jupiter, Saturn and Uranus.

## Rare finds ([draft])

- Once you have copper tools, now and then something rare turns up 450 to 1200 m away: a card says what and which way, a gold ring marks it on the map, the
  minimap and in the world with the minutes left. 25 minutes later it is gone, but not while you are near it.
- **Fresh meteorite:** five star iron in its crater; three and a stick at the workbench, with a hammer, make a pick or an axe a third faster than steel.
  **Crystal hollow:** steps lead down to glowing amethyst (a lamp without power) and six diamonds. **Rich vein:** some 130 blocks of ore in an open trench.
- Try them: `/find`, or `/find meteorite`, `/find hollow`, `/find vein` (creative or spectator); `/find go` sets you beside it, and once more into it. Numbers: `data/finds.toml`.

## Starting a playtest at any age ([draft])

- F10, the first rows, or `/start <name>` in the chat: `steam` (bare hands), `iron`, `electric`, `compute`, `space` (the first launch), `ship`
  (build your own spaceship) and `liftoff` (a ship stands ready on its pad). `/start` alone lists them.
- It finds level, dry ground that nobody has built on within 160 m, clears it, and sets a camp there: chests with a sign each at the front, the
  machines of the ages before it behind them on one power network, whole multiblocks too. You stand before the chests in survival, dressed, with tools in
  the hotbar, at full health, in the morning. The journal is ticked up to that point, so its goal is the next step (what other players of that world have done stays ticked: friends share the journal).
- What you had goes into the last chests. Earlier camps stay. An operator's command, like `/give`.
- The camps from Electric on make their power from diesel generators that light themselves; the Electric camp's steel boiler stands beside its own, for the bow drill
  and a pump.
  Both ship starts have `fuel loader`s with canisters at the edge of the pads; at `liftoff` they fill the ship in under a minute.
  The ship starts send a probe that lands on Luna after 20 s, so the ship's computer has a map.
- The contents are rows of `data/starts.toml`. A machine that a new main journal page is about is stood in later camps by itself.
  Check: `cargo test -p engine starts::`, `cargo test -p server starts::`. Off-screen: `acts="1:say:/start compute"`.

### The huge factory (ADR 0607)

- F10, "Start: A huge factory", or `/start factory`: a working factory from ore to launch on 156 by 124 blocks, 165 machines, made from the recipes
  (`engine::megafactory`), so a new price or speed in the data makes another one. `/start factory 2` is twice as much work, 0.1 to 3 go.
- You stand on a lookout over the pits; a stair goes down to the avenue through the middle. Every hall has a sign with what it makes.
- It needs a big, fairly even piece of land and levels it: hills up to 32 blocks high are cut and filled. The land is sought within 480 m each way,
  and within 1440 m where nothing nearer fits.
- Its stores are full at the start, so all of it runs at once. The pits last about an hour. Goods no belt or robot can bring yet (oil, chips,
  graphite, solder) come out of full silos.
- Its speed: `technoape-server factory=1` (the gate-and-perf skill). On screen: `acts="1:say:/start factory"`.

## Watching the bot play the Steam Age

`crates/bot/examples/playthrough.rs` plays from bare hands by the survival rules and prints each milestone's game time. From the repository's folder, once the
planet is baked:

- **Watch it live** (a window through the bot's eyes, at the clock's pace, each step in the chat; close the window to end it):
  `cargo build --profile play -p client && cargo run --profile play -p bot --example playthrough -- watch=1`
- **Measure it** (no window, as fast as the PC goes): `cargo run --profile play -p bot --example playthrough`. Its last line counts the shortcuts: long ways
  are teleports charged at walking speed, and it knows where everything lies.
- It plays to the first circuit. `keep=1` saves the world after each stage to `out/playthrough-<n>.sav`, and `from=out/playthrough-<n>` carries on from there
  (a stage that fails can be tried again without the ones before). Its lines then say `resumed_from`: the time lost in failed tries is not counted.
- **On to the first rocket:** `cargo run --profile play -p bot --example to_rocket -- keep=1` plays from the first circuit to the lift-off on a levelled yard, with ores,
  ingots, wood and crude handed out and counted. `from=out/to_rocket-<n>` carries on after a step, for one machine tried by itself.
- `seed=` and `planet=` pick the world (1337 and 6144 left out); `survey=1` only prints how far what it needs lies; `port=` the watch server's port, on this PC only.
- Any client looks through a player's eyes with `run=play connect=host watch=<player's name>`: it joins as a spectator, and is an ordinary one again when that player leaves.
  It needs the right to spectate (on a `roles=1` server, an operator's): refused, you play as yourself.

## Profiling with Tracy

One timeline of the frame, the server's tick, the bake and the worker threads (ADR [draft] in
`process-gate-and-performance.md`, "The Tracy profiler behind a feature"). Only a build with the feature has it; the
ordinary and `play` builds have no hooks at all.

- **The GUI:** Tracy **0.15.0** (it must match: the game's `tracy-client` 0.19.1 speaks 0.15.0), the Windows zip from
  https://github.com/wolfpld/tracy/releases/tag/v0.15.0, unpacked to `~/Tools/tracy/` (not the repository); run `tracy-profiler.exe`.
- **Build:** `cargo build --profile play -p client --features tracy` (the client, with its own server), or
  `-p server --features tracy` for a dedicated server. It builds into the same `target/play/` as the ordinary build:
  build again without the feature before `tools/playtest.sh` or a measured run.
- **Use:** start the game (`target/play/technoape.exe run=play onscreen=1`, any run), then in the GUI pick it from the
  list (the client announces itself on the network) or Connect to `127.0.0.1` (port 8086); recording starts then, nothing is
  kept before. A dedicated server on another machine: Connect to its address. Zones: `frame` with its stages (named as F3's
  CPU stages), `tick` with its parts (as `TICK_LAPS=1`), `bake` with its stages (as `BAKE_LAPS=1`), `mesh job`, `tile job`;
  threads `frame`, `server`, `worker N`. The stages are listed as `lap` in the statistics (one source location), named in the timeline.
- **Cost:** none without the feature. With it and no GUI: a connection check (a lap also a small allocation, freed) a zone, about 50 a frame and tick. Connected: well under a
  microsecond a zone, and the GUI's memory grows with the capture.
- The inventory's mouse (ADR 0529, Minecraft's with Mouse Tweaks): a click lifts a stack and puts it, on another item it swaps and that one is held; right click half, put one; a left drag spreads, a right drag gives one a slot and one more each time over it; shift-click sends a stack across, shift held with the button down every slot passed; the wheel over a slot sends one across (down) or brings one back (up; into a crafting cell from the pack); two quick clicks gather; Q over a slot drops one of it (Sprint held: the stack); a hotbar key over a slot swaps. Off-screen: `point_slot:k`, `press`, `rpress`, `release`, `sclick`, `wheel:1` / `wheel:-1`.
- Prospecting: a hammer or a flint pick in hand (no better pick, since 2026-12-25) shows over the hotbar what it looks for; Shift and the wheel change it (acts `seek:up`, `seek:down`): any ore, or one of those that form on this body and the tool is good enough for (`data/prospecting.toml`). The choice is kept in the settings file (`prospect_for`). A strike on bare rock answers on a card at the bottom left, a line an ore, in the ore's colour, nearest first: `Iron 200m EAST, 21m DOWN`, with an arrow and a distance that follow you as you walk; `Iron 21m DOWN` when you stand over it; `(under water)` for a patch in a lake bed. Any names the three nearest ores and always iron and tin; one ore alone names its nearest patch at the ground and its nearest deep vein. A flint pick finds only copper gravel and bog iron (its wheel offers Any, Copper and Iron; `seeks` in `data/items.toml`), a hammer every ore. It hears 80 times the tool's range (a flint pick 1,280 m, a copper hammer 2,880 m). The nearest's exact way stays on the compass as long as you go there (20 s, or up to five minutes). The gravimeter's line says what its reading means and where to set it down next.

## The space elevator ([draft])
- Build the anchor within 10 degrees of the equator (on Luna: of the middle of her near side): 7 x 7 x 3 `anchor footing`, with a `space
  elevator interface`, an `elevator desk` and an `elevator cabin` among them; the journal's entry has the shape. A right click on the desk lists what
  the next stage still takes, how the elevator does and what it waits for, or how far off the equator it stands and which way to go. The line over the
  anchor's hold says as much, and the one over a pod pad why no pod comes.
- Feed `tether spool`s (8 steel ingots in the wire drawer) and the stage's parts by belt through any wall. Wire goes to any wall too.
- `pod pad`: put one of each thing you want in it. An anchor with a tether, power, `cargo pod`s and those things in its hold sends them; from
  the second stage to pads on other bodies too. A belt from the pad always leaves one of each behind.
- Right click on the cabin door: two minutes up, to the yard in orbit where huge ships are built, and down again. Wear a space suit: the yard's hose feeds it.
- **The yard** (ADR 0616): a floor of plates 40 m wide, between arms with cranes over it, 64 m long at the first stage, then 96, 128, 160 and 200. Its store (the pad beside the cabin door)
  is a `pod pad` that is part of the yard: put one of each block you build with in it, and the climbers keep it filled from the anchor's hold. Blocks you
  place in the yard come out of the store first, then out of your pack, and what you dig there goes into your pack. Ships are at most 32 m high. Step off
  the edge and your line draws you back.
  The arms, gangways, tower, hub and wings round it are solid: your boots hold to them and your suit gets air there. Walk into a part to climb it (it takes you round an edge over
  your head; Ctrl or your sneak key goes down). The cranes and their hooks are not solid.
- Use a cockpit in the yard and all that holds on to it is a ship, docked where it was built. Jump casts off. What has no cockpit stays: a
  station. A ship too big for the ground (over 4,096 blocks, or over 63 m) never lands: from the "Where to?" screen (`M`) it flies into orbit round another body, or back to its yard.
  By hand it goes as low as 1.5 km, where the air starts. Leave the helm while it falls and the computer brings it back into orbit, as long as it has fuel.
- Docked at its yard a ship fills its tanks from the store (canisters or fusion cells). "Shipyard" on that screen then sets it down as blocks, to repair it or build it bigger.
- **Build a ship from a plan** (ADR 0626): use a `building plan` on a cockpit in the berth and the whole ship is saved on it, up to 65,536 blocks. Use the drawn
  plan on the berth and the cranes build that ship across the middle of it, where there is room nearest to where you point: you see the finished ship through, and robots bring
  its blocks from the store. What the store lacks comes up by itself once it lies in the elevator's hold; a card and the control desk say what that is. The cranes put down 4 blocks
  a second at the first stage and 16 at the last, and one more for each `builder robot` in the yard's store (32 at most). Pointed at a ship that lost blocks, its plan makes it
  whole again. A drawn plan used on the control desk stops the cranes. A ship saved on the ground can be built in the yard too, and in creative it costs nothing.
- **A small ship on a big one** (ADR 0628): put a `docking clamp` on top of the hull of a ship that is too big to land, with room over it. At the helm of a small ship
  the map then lists the big ship: pick it, and the autopilot brings you there and sets you down on the clamp. The small ship goes wherever the big one goes, and its tanks fill from
  the big ship's (which keeps a quarter for itself) or from fuel in its chests. Over a world, pick that world on the map to land there, or jump to cast off. Nothing leaves while the big ship is
  on its way between two worlds, and a big ship can't be set down in its yard with small ones on it. One ship to a clamp; how many fit is up to the hull.
- Beside the berth you can build a station up to 7 m out from the frame. A ship's life support takes full oxygen tanks out of the store when docked. Once
  a ship is set down, use its chests to empty them into the store.
- Heavy things (a machine of several tonnes) go up in parts: the climber takes longer over them.
- `/elevator [1-5]` in creative: an elevator of that stage, and you in its yard.
- The monolith (ADR 0591, generation 36, new worlds only): a dark tower a kilometre tall with lit seams and carved signs, 2 to 3 km from the start.
  Nothing digs, melts or breaks it. `/goto monolith` (creative) goes to its foot. Its signs go on under the ground, all the way down.
- `/goto <friend's name>` (creative, spectator; `/goto friend <name>` for one named as a world): beside them, also aboard the ship they fly in. The map's card of a friend has it as **Go there**.
- Held left click goes on (2026-12-23): in survival from block to block, also after looking at nothing for a moment, and over plants looked at one after another; creative the same at its own pace. Shift and right click with a block or a filled bucket in hand puts it against a chest, a workbench or a door instead of opening it. Low things (a bedroll, a bench, a planter; `low` in `data/blocks.toml`) are walked onto without a jump. A stack taken with the pointer out of a furnace, a chest or the crafting cells has left it at once. Food is eaten only while the hunger bar is not full.
- Home (the last bed) is a waypoint of yours like the others: rename, hide or delete it from the waypoint list or the map. Deleted, it comes back only with another bed. Waypoints on a server you join by its address are kept on your computer (`saves/servers/`), a file for each name and world there: a world of another seed, size or generation begins with none.
- A recipe of two or three different things, one of each (a saw and a log, a hammer and an ingot, a head and a stick), is made however they lie in the grid (2026-12-23); the others keep their pattern.
- `copper chest`, `iron chest`, `steel chest` (ADR 0636; 8 plates round a `chest`): 18 slots as the wooden one, and they do not burn.
- The journal (its title row) and the Ponder window (over its list) have a search field: click it and type; Enter opens the first found, Esc lets it go. It looks through every age's entries, by title, item and text.
- `dev generator` (ADR 0636; creative or `/give`, no recipe): 10 MW, always, to whatever touches it or is wired to it.
- A chest's lid is up while you or a friend has it open.
- Emotes (2026-12-23): hold V, move the mouse to Wave, Point or Sit and let go; the others near you see it. A wave lasts 3 s, pointing 6 s along your look, sitting until you walk, jump or crouch (or Sit again); you can wave or point sitting down, and working with your hands ends a wave or a point. A chair, a stool or a bench is sat on. Off-screen: `acts="1:emote:wave"` (`point`, `sit`), the wheel `emotes`, let go `emotes-`; a bot `gesture sit wave`, `gesture off`. Check: `cargo test -p server gestures`.
- Ping (2026-12-26): look at a place within 512 m and press the key left of 1 (`` ` ``, rebindable: "Ping: show others a place"). Everyone sees your name and how far it is over that place, through what stands between, and on the compass, for 12 s; your arm points at it. One a player, the last. On a ship under way it stays on the part you looked at, in space too, so a crew can show each other a leak or an engine. Off-screen `acts="1:ping"`; a bot `ping dx dy dz`. Check: `cargo test -p server a_ping`.
- Finding a friend (2026-12-26): everyone on your world is on the compass, a small figure in the colour of their pings; look their way and their name and distance stand under it. K hides them with the waypoints. On the map they are in the list under their world (Land and Travel), with a card and "Make a waypoint". Off-screen `globe:pick:<name>`.
- Your worlds (2026-12-26): right click a world under Singleplayer (or an arrow key on its row) for its page: click its name to change it, make a copy to try things in (it starts from
  the last save and is a world of its own), or remove it. Delete still asks to remove it straight away.
- Backups of your worlds (2026-12-26): the first time a new version of the game opens a world, it is set aside as it was (`saves/<world>.backups/`, the last two and one a day for three days). "Bring back" on the world's page makes
  a world of its own of one; the world as it is now stays. Not for a server's world, which has its own hourly backup.
- Eating from the pack (2026-12-26): E eats the food of your pack that fills you best without waste, whatever is in hand; again for more. On a flight without gravity E still rolls. Act `meal`.
- What you pick up (2026-12-26) shows at the bottom right for 4 s: its picture, how many came in, its name and how many you have now; the same thing again adds up. Not in creative, nor what a window moves. Settings, Accessibility, "Show what you pick up" turns it off.
- Subtitles (2026-12-26): Settings, Accessibility, "Subtitles" (off as the game comes) names the sounds you hear at the right edge, four at the most, with `<` or `>` to the side they come from, or "(behind)". A call or a bang is told each time, rain or a machine as it starts, and again after 8 s of quiet; your own steps, digging and gear are not told. They work with the sound turned down. The words are `data/captions.toml`; a new sound of the world needs its row there. Not shown at a helm or over an open window.
- To-do list (2026-12-26): Esc, "To-do list" keeps your own short notes for this world. "New note" and type, Enter keeps it; a click ticks one off, right click or Delete removes it. The first four open ones stand at the right of the screen under the goal and the pinned recipes. Kept beside the world's waypoints (`<save>.notes`), 50 at the most.
- World rules (2026-12-26): Esc, "World rules" makes this world easier for everyone in it: you keep your things when you die, nobody gets hungry, falls don't hurt. All are off in a new world
  and go back off as easily. On a server with roles only an operator changes them. Check: `cargo test -p server the_worlds_rules`.
- Sharing a waypoint (2026-12-26): "Share with friends" on a waypoint's card on the map, or on its page. Everyone else playing then has it among their own waypoints, to rename, hide or delete as they like; one that stands there already is not doubled. A card says with whom it is shared. A bot `share dx dy dz <name>`; `sharerow <n> <block>` shares a blueprint. Check: `cargo test -p server a_waypoint_is`.
- Photo mode (2026-12-23): F6. The interface is gone and the camera leaves your eyes: the walk keys, jump and crouch move it (sprint faster), the mouse turns it, Q and E tilt it, the wheel zooms 1x to 3x, F5 goes to your face, your back or your own eyes, V held gives the emotes. Left click or F2 saves the picture to `screenshots/<UTC time>.png` in the game's folder; F6 or Esc leaves. The camera stays within 6 m of your head and where your head can see it, so not behind a wall. The world runs on and you stand still: being hurt ends it. Off-screen: `acts="1:photo,3:photo:1,0.3,2.5,5:screenshot"` (metres to the right, up and ahead of you).
- F2 saves the screen as it is, the interface with it, at any time (2026-12-23). Off-screen `screenshot`.
- Lighting a fire (2026-12-25): the bow drill without tinder says so on a card; on a fire with no fuel it opens the window. Charcoal put under
  iron takes over from a log still burning. A prospecting tool used on soil says that only bare rock tells of ore.
- The recipe list (2026-12-25): in the inventory and at a workbench, what you can make now from what you hold comes first, with a green edge.
- Pinned recipes (2026-12-26): in the inventory, P over an item (or the pin on a row of the recipe window) puts what the recipe takes on the screen, under the goal: how many
  you hold of how many, green when you have enough. Shift with it asks for one make more, P again takes it down, and it goes by itself once all of it came in. Four at most; kept in
  `pinned.txt` beside the settings (a line a pin, `2 workbench`). Survival only.
  Where a part is itself made of something, the foot of the list says what is still to gather for all the pins together, down to ore, logs and what else no recipe makes, less what
  you hold already; another ore of the same metal you hold counts as well. The fires' fuel, the crucible and the machines are not
  counted. "You hold all it takes": nothing more to fetch, only to make.
- Refill the hotbar (2026-12-26, Settings > Controls, on by default): put down the last block of a stack, eat the last bite or break a tool, and the next stack of the same comes out
  of the pack's rows into that slot. A stack you drop or move yourself is not replaced.
- Finding a thing in an open chest (2026-12-26): click the search under the item list and type: in the chest and your pack too, everything it doesn't name goes dark while the field has the keys. A click elsewhere, Enter or Esc ends it.
- A pick, axe or shovel says how many times as fast as a bare hand it digs what it is for, and how that compares with the fastest of its kind you carry that works now (2026-12-26); a pick also when it breaks harder rock. In the item list and at the workbench too, before you make it.
- What your chests hold (2026-12-26): in the inventory, a click on RECIPES above the item list turns it to STORED: everything in the chests on this world, the most first, with
  how many; the search works on it too. Left click an item there, or press F over any item in the inventory, and the window closes and every chest, shelf and machine that holds it
  (48 at most) gets a pulsing orange frame, seen through walls, the nearest five with how many each holds, for two minutes or until you open them. None here: the item says how much lies on other worlds or in ships in flight. Off-screen `stored`, `find`.
- Beside the menu (Esc, 2026-12-26): who else is playing, how far off or on which world, and what you did in this world: time, walked on foot, blocks dug and placed, crafted, deaths. The server
  counts and saves it under your name, from this version on.
- Copy settings (2026-12-26): `I` on a machine or a ghost copies what it is set to, `O` on another gives it that; `O` held does every machine you sweep over. An assembler's recipe goes on any
  assembler; a sorter's filter, a request chest's asks, a sign's or dial's writing and what an automatic switch goes by go on another of the same kind. What it was set to with goes to your pack, what it
  needs comes out of your pack or the robots' chests. Off-screen `sets`, `setput`, `setput-`.
- Settings, Accessibility (2026-12-26): the crosshair (cross and dot, cross, dot, circle, off), its colour and its size; how long a new chat line stays (2 to 60 s, 10 at first).
- A tool in your hotbar that comes down to a tenth of its uses (20 at the most) says so once on a card.
- Come back to a server after ten minutes or more and a card says what its factories made meanwhile, less what other machines used of it.
- Auto-run (2026-12-26): `R` and you walk on by yourself, also with a window or the map open, at a run if sprint is held as you press it; R, back or forward ends it, a seat too (act `autorun`). Settings, Controls: Crouch "press once" stays down until the next press or a jump; Invert scroll wheel.
- Look at a chest within reach (2026-12-26) and the panel at the top shows what is in it: a picture and a number for each of the ten things it has most of, how many kinds more, and its free slots.
- U (2026-12-26) brings the next row of your pack into the hotbar, and Shift+U the one before: the rows go round, so a few presses bring your first hotbar back (acts `row`, `row-`). In a settings file where U is already another key's, it has no key until you give it one.
- The `+` of a recipe (2026-12-26) lays it out from your pack; with Shift it lays the recipe out for as many as your pack makes, so Shift and a click on the result makes them all.
- Stack nearby (2026-12-26): the button beside Sort in the inventory puts what the pack's rows hold into the chests within 16 m that hold the same already, the nearest first;
  a card says what went. The hotbar stays; request chests, machines and chests aboard a flying ship get nothing. Off-screen `stash`.
- Bin (2026-12-26): the slot with a bin at the right of the inventory, level with the hotbar. Put a stack in, or press Delete over one, and it is out of your pack; take it out again if you didn't mean it. It is gone
  for good when something else goes in, when you leave, or as you go into or out of a drone. Off-screen `bin` after `point_slot:<slot>`.
- Lock a place (2026-12-26): `L` over a place in your pack's rows locks it (a small padlock), L again frees it. Sort, a chest's Stack and Stack nearby leave what lies in it alone, and Sort
  leaves an empty one empty; by hand you still take and put as you like. The lock is the place's, not the item's: U moves the rows past it. Kept in `locked.txt` beside the settings, for every world and for your drone's pack too (act `lock`).
- Pick block in survival (2026-12-26): the middle mouse button on a block takes the same block in hand: from the hotbar, else out of the pack into an empty hotbar slot (none empty:
  in exchange for what is in hand). A block you have none of itself, but what it drops, gives that. With none at all, or with Shift, it is a ghost of it as before.
- Plan (2026-12-26): in the recipe window, beside Recipes and Uses: how many machines making so many of the item a minute takes, step by step down to what comes out of the
  world, how busy each is and what they draw together. The - and + beside the amount change it; a click on an item or a machine shows its recipes, Back returns. It counts the coolest
  fire hot enough and the plain assembler; two things out of one machine count once, and a tank or bucket that comes back is used again. Fuel, what turns the shafts and vacuum pumps are not counted. Off-screen `plan`, `plan+`, `plan-`.
