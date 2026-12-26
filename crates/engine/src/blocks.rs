//! The block registry: every block's id, name and look, from `data/blocks.toml` (ADR 0013). The file is built
//! into the binary, so a client and a server from one build agree, and may be reloaded in a running game
//! (`live::apply`, ADR 0134: the server sends its files to its clients); `Welcome` carries `BLOCKS.hash` so
//! builds whose rows still do not agree refuse each other.
use serde::Deserialize;

/// A block id (ADR 0062): 16 bits, of which the registry uses the low 8 until the shader reads more.
pub const AIR: u16 = 0;

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
/// The numbers are the shader's (`shader.wgsl`, `Look.info`).
pub enum Pattern {
    #[default]
    Plain = 0,
    Grass = 1,
    Stone = 2,
    Pebbles = 3,
    Speckle = 4,
    Frame = 5,
    Weave = 6,
    Planks = 7,
    Tiles = 8,
    Bricks = 9,
    Rings = 10,
    /// Leafy texels with holes of `size` texels, `amount` of them (ADR 0069); a hole is empty on a cutout block,
    /// a dark texel on any other.
    Leaves = 11,
}

impl Pattern {
    /// A pattern with parts' default `size` and `amount` (tools/review/workbench.html `PATTERNS[..].def`);
    /// plain, grass and stone take neither.
    pub fn defaults(self) -> Option<(u8, f32)> {
        use Pattern::*;
        match self {
            Plain | Grass | Stone => None,
            Pebbles => Some((1, 0.5)),
            Speckle => Some((5, 0.6)),
            Frame => Some((2, 0.8)),
            Weave => Some((4, 0.35)),
            Planks => Some((4, 0.5)),
            Tiles => Some((8, 0.3)),
            Bricks => Some((4, 0.5)),
            Rings => Some((2, 0.5)),
            Leaves => Some((2, 0.3)),
        }
    }
}

/// The page's `darker` and `lighter`, rounded to two places as it writes them.
fn two_places(v: f32) -> f32 {
    ((v as f64 * 100.0).round() / 100.0) as f32
}
fn darker(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| two_places(v * 0.55))
}
fn lighter(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| two_places((v * 1.25 + 0.2).min(1.0)))
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Raw {
    id: u16,
    name: String,
    #[serde(default = "yes")]
    solid: bool,
    #[serde(default = "grey")]
    colour: [f32; 3],
    #[serde(default)]
    pattern: Pattern,
    colour2: Option<[f32; 3]>,
    colour3: Option<[f32; 3]>,
    size: Option<u8>,
    amount: Option<f32>,
    #[serde(default = "one")]
    contrast: f32,
    side: Option<String>,
    #[serde(default)]
    light: [f32; 3],
    #[serde(default = "once")]
    glow: u8,
    #[serde(default)]
    metal: f32,
    #[serde(default)]
    was: Vec<String>,
    #[serde(default = "stone")]
    sound: String,
    #[serde(default)]
    hardness: f32,
    #[serde(default)]
    loose: bool,
    #[serde(default)]
    falls: bool,
    #[serde(default)]
    hangs: bool,
    #[serde(default)]
    hung: bool,
    #[serde(default)]
    flame: bool,
    #[serde(default)]
    soft: bool,
    model: Option<String>,
    #[serde(default)]
    see: See,
    #[serde(default)]
    stagger: f32,
    #[serde(default)]
    joins: bool,
    rim: Option<u8>,
    #[serde(default)]
    grain: bool,
    #[serde(default)]
    wood: bool,
    fluff: Option<Fluff>,
    rubble: Option<u16>,
    #[serde(default)]
    bedding: f32,
    #[serde(default)]
    joints: u16,
    #[serde(default)]
    span: u16,
    #[serde(default = "full")]
    stack: u16,
    holds: Option<(String, f32)>,
    gas: Option<(String, f32, f32)>,
    melts: Option<(String, f32)>,
    yields: Option<(String, u16)>,
    tool: Option<String>,
    #[serde(default)]
    grade: u8,
    #[serde(default)]
    later: bool,
    window: Option<String>,
    opens: Option<String>,
    drops: Option<String>,
    alike: Option<String>,
    #[serde(alias = "head")]
    above: Option<String>,
    #[serde(default)]
    turn: u8,
    #[serde(default)]
    seat: bool,
    #[serde(default)]
    lie: bool,
    #[serde(default)]
    seat_h: Option<f64>,
    #[serde(default)]
    low: Option<f64>,
    /// A block that lies on its side (a log's twin turned along the ground, `turn` 0 along i and 1 along j):
    /// placed so by `edit::facing` when the look crosses the ground, and its upright row when the look is down or up.
    #[serde(default)]
    lays: bool,
    #[serde(default)]
    climb: bool,
    /// The ids of its turned twins (`with_turns`): one (the row lies along i, its twin along j) or three (every way).
    #[serde(default)]
    turns: Vec<u16>,
    /// Set by `with_turns`, never read from the file: the row this one is a turn of (`Def::faces`).
    #[serde(skip)]
    faces: Option<u16>,
    #[serde(default)]
    fence: bool,
    #[serde(default)]
    carpet: bool,
    #[serde(default)]
    decor: bool,
    #[serde(default)]
    diagonal: bool,
    dial: Option<crate::dials::Kind>,
    swing: Option<String>,
    #[serde(default)]
    shows: Vec<[f32; 4]>,
    sign: Option<[f32; 5]>,
    #[serde(default)]
    burns: f32,
    #[serde(default)]
    catches: f32,
    ash: Option<String>,
    #[serde(default)]
    radiates: f32,
    /// What it weighs, kg/m3 ([draft], the gravimeter): an ore's real density; 0, by its sound (`recipes::density_of`).
    #[serde(default)]
    density: f64,
    /// The block it becomes when it cools under `cools_at`, C (ADR 0436).
    cools: Option<String>,
    #[serde(default)]
    cools_at: f32,
    /// The tooltip's lines under its name (`items::tip_line`).
    #[serde(default)]
    tip: Vec<String>,
    spring: Option<RawTone>,
    autumn: Option<RawTone>,
    winter: Option<RawTone>,
}
/// What a season's table may name: look fields only, nothing the server reads.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
struct RawTone {
    colour: Option<[f32; 3]>,
    colour2: Option<[f32; 3]>,
    colour3: Option<[f32; 3]>,
    amount: Option<f32>,
    contrast: Option<f32>,
}
/// The fluff of a cutout block (ADR 0090): the planes its faces open on air stand out of the plant, so a crown, a
/// shrub is a soft mass, not cubes. `fluff` in its row; what it leaves out is the broadleaf's.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Fluff {
    /// A plane's width in faces, 0..3 (0: no fluff).
    pub size: f32,
    /// How far it stands out, metres, 0..1.2 (more at a clump, less in a dent).
    pub push: f32,
    /// How far its outer parts hang down, metres a metre out, 0..1.2 (conifers, willows).
    pub droop: f32,
    /// Its length over its width, 1..4, along the way from the wood (a frond).
    pub long: f32,
    /// The share of faces that have one, 0..1.
    pub dense: f32,
    /// The share of the sun one face of it lets through to a shadow ray, 0..1 (fast leaves; a ray through a crown
    /// passes two faces or more): the shade under it.
    pub light: f32,
}

impl Default for Fluff {
    fn default() -> Self {
        Fluff { size: 1.7, push: 0.35, droop: 0.0, long: 1.0, dense: 1.0, light: 0.5 }
    }
}

impl Fluff {
    /// Six bits a number for the shader's look row (`vs_fluff` reads them back): size / 0.05, push / 0.025,
    /// droop / 0.025, (long - 1) / 0.05, dense * 63.
    pub fn packed(&self) -> u32 {
        let q = |v: f32, step: f32| ((v / step).round() as u32).min(63);
        q(self.size, 0.05) | q(self.push, 0.025) << 6 | q(self.droop, 0.025) << 12 | q(self.long - 1.0, 0.05) << 18 | ((self.dense * 63.0).round() as u32).min(63) << 24
    }

    fn check(&self) -> bool {
        (0.0..=3.0).contains(&self.size) && (0.0..=1.2).contains(&self.push) && (0.0..=1.2).contains(&self.droop) && (1.0..=4.0).contains(&self.long) && (0.0..=1.0).contains(&self.dense) && (0.0..=1.0).contains(&self.light)
    }
}

/// How a block is seen through (docs/design/see-through-and-boxes.md, ADR 0069): `see` in its row.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum See {
    /// Every pixel there: the block hides what is behind it (every block before ADR 0069).
    #[default]
    Opaque,
    /// Pixels wholly there or wholly empty (alpha 255 or 0): leaves, a shrub.
    Cutout,
    /// Pixels partly clear (any alpha), drawn blended after the light and tinting the light through it (ADR 0081).
    Glass,
}

/// The part of a look a season may change (docs/design/seasonal-looks.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    pub colour: [f32; 3],
    pub colour2: [f32; 3],
    pub colour3: [f32; 3],
    pub amount: f32,
    pub contrast: f32,
}
fn stone() -> String {
    "stone".into()
}
fn one() -> f32 {
    1.0
}
fn once() -> u8 {
    1
}
fn yes() -> bool {
    true
}
fn full() -> u16 {
    crate::items::STACK
}
/// The kinds of tool a block may name (items.md "Tools"; saw and wrench come later).
pub const TOOLS: [&str; 6] = ["axe", "pick", "shovel", "hammer", "knife", "saw"];

/// Seconds a rubble block takes by hand (mining.md: fast).
pub const RUBBLE_S: f32 = 0.5;
fn grey() -> [f32; 3] {
    [0.5, 0.5, 0.5]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    block: Vec<Raw>,
}

/// The highest `Def::low`, metres: under half a block by more than `phys::STEP`'s margin, so that from a low block a whole one, or a
/// fence, beside it is still too high to walk onto.
pub const LOW_MOST: f64 = 0.47;

#[derive(Clone, Debug, PartialEq)]
pub struct Def {
    pub id: u16,
    pub name: String,
    pub solid: bool,
    pub colour: [f32; 3],
    pub pattern: Pattern,
    /// A pattern's second and third parts (ADR 0039); default a darker and a lighter `colour`.
    pub colour2: [f32; 3],
    pub colour3: [f32; 3],
    /// A pattern's scale in texels, 1..8, and how much of its parts it shows, 0..1; 0 for plain, grass, stone.
    pub size: u8,
    pub amount: f32,
    /// How strong the three tones of grain are, 0..2; 1 is the look before ADR 0039.
    pub contrast: f32,
    /// The block whose look its four sides and foot take: a grass block's under its fringe, any other's
    /// wholly. Its own id when it names none.
    pub side: u16,
    /// The light it gives (ADR 0022), as a colour times its strength; zero for most blocks.
    pub light: [f32; 3],
    /// How many times brighter than its colour a block that gives light shows, 1..4: over 1 it stands out by day and through the haze.
    pub glow: u8,
    /// How much it reflects like a metal, 0..1.
    pub metal: f32,
    /// Names it had before: a save that knew it by one of them still loads.
    pub was: Vec<String>,
    /// Its material's sound (docs/design/sound.md): digging it plays `dig.<sound>`, walking on it
    /// `step.<sound>`. The client checks that those rows exist.
    pub sound: String,
    /// Seconds a survival player digs it with bare hands (ADR 0034); every solid block has one.
    pub hardness: f32,
    /// Bare hands take it (dirt, sand, a lamp): dug in survival it goes into the inventory. A block that is
    /// not loose breaks by hand in its time but gives nothing (the tools that take it come later).
    pub loose: bool,
    /// It falls when the cell under it opens and slides off a step of two (sand, gravel; ADR 0079).
    pub falls: bool,
    /// It needs a solid block under it or beside it (a torch, ADR 0117): placed only there, dropped as itself
    /// when the last one goes (`fall::held_from`).
    pub hangs: bool,
    /// It hangs on a chain from the solid block over it (a hanging lantern, a chandelier): placed only under one, dropped
    /// as itself when that goes (`fall::held_from`).
    pub hung: bool,
    /// A fire (a torch, ADR 0117): out under water and where there is no oxygen (`World::flame_out`), held or placed; its light and flame then are none.
    pub flame: bool,
    /// Sound passes it without an echo (leaves, a shrub): no wall to the cave reverb (ADR 0054).
    pub soft: bool,
    /// The model (`data/models/<model>.toml`, ADR 0047) drawn in its cell in place of the cube; the cell
    /// still collides as a whole block, unless it is a low one (`low`).
    pub model: Option<String>,
    /// Whether it may have empty pixels (ADR 0069): the mesher keeps the faces behind a cutout block.
    pub see: See,
    /// Its looks in spring, autumn and winter; the row's own look is summer's, and a season the row does not
    /// name is that too. None: the block looks the same all year.
    pub seasons: Option<[Tone; 3]>,
    /// How far a column's season runs ahead of or behind the place's, days either way, 0..10: trees turn one by one.
    pub stagger: f32,
    /// Neighbours of it in a wall join into one surface (lamps, ADR 0085): the mesher tells each face which of its
    /// four sides meet the same block, and the shader reads that side's frame texels from inside instead.
    pub joins: bool,
    /// How wide a joining block's painted frame is, 1/32 m (`RIM` when its row names none): what goes from a joined side.
    pub rim: u8,
    /// Its painting is grain and rivets up to that frame, so what is inside is mirrored over a joined side's frame; else its edge is drawn out
    /// over it, as even glow, plain plate and bands along it want.
    pub grain: bool,
    /// Wood a tree grows from (log, branches): a bare crown's twigs start at it (ADR 0090).
    pub wood: bool,
    /// A cutout block's fluff (ADR 0090); None for any other.
    pub fluff: Option<Fluff>,
    /// The loose block a survival dig leaves in its cell (rock and ore, mining.md 4): `<name> rubble`, made from
    /// this row with the id it names. None: the dig takes the block itself.
    pub rubble: Option<u16>,
    /// Layered rock (ADR 0094): metres between its bedding planes, 0 for none.
    pub bedding: f32,
    /// Massive rock: about how many columns between its joints, 0 for none.
    pub joints: u16,
    /// Bedded rock that drops by undercut (ADR 0112): the columns a roof of it carries from its support, 0 never.
    pub span: u16,
    /// The rock or ore a rubble block is of; None for any other block.
    pub rubble_of: Option<u16>,
    /// The kind of tool that digs it faster (`TOOLS`, items.md "Tools"; ADR 0110), None for air and water.
    pub tool: Option<String>,
    /// Least grade of that tool that takes it when not loose (0 hands, 1 stone, 2 copper and bronze, 3 iron, 4 steel).
    pub grade: u8,
    /// No tool of its grade can be made yet: the data test lets it wait.
    pub later: bool,
    /// How many make a full slot (ADR 0074), 1..64.
    pub stack: u16,
    /// What a generated, never-edited cell of it may hold besides itself, and the chance (ADR 0097: flint in
    /// gravel): an item by name, as the items' rows read these (`edit::held` resolves it).
    pub holds: Option<(String, f32)>,
    /// What a shock over its pressure drives off (carbonates' CO2, ADR 0332): a gas (`gas::SPECIES`' name), the share
    /// of the block's mass, and the pressure, GPa (`impact::dig`). Its rubble's the same.
    pub gas: Option<(String, f32, f32)>,
    /// What it melts into when heated through (the dev heat gun): a fluid (data/fluids.toml) and the share of a block
    /// of it (snow's water). None: by `melt_into`'s default. Its rubble's the same.
    pub melts: Option<(String, f32)>,
    /// What a survival dig of it gives in place of itself or its rubble, and how many: an item by name (coal's lumps,
    /// bugs/2026-11-30_20-32-19); its rubble twin gives them too, and the dug cell is left open (`edit::dug`).
    pub yields: Option<(String, u16)>,
    /// The window the place button opens on it (`WINDOWS`, ADR 0140): a use of the block, not a
    /// place against it. None for most blocks.
    pub window: Option<String>,
    /// The block the place button turns it into, and back (a door and its open twin, ADR 0213): each of the pair
    /// names the other. A use of the block, as a window is.
    pub opens: Option<u16>,
    /// What a dig gives in its place (an open door gives the door); None: itself.
    pub drops: Option<u16>,
    /// The block whose shaft part and furnace a turned twin is, when it drops something else (a formed boiler, ADR 0402).
    pub alike: Option<u16>,
    /// The block set in the cell over it with it, and dug with it (a door's top half, ADR 0215):
    /// placed only where that cell is free too; either half dug takes both and drops the lower once.
    pub above: Option<u16>,
    /// Quarter turns of its model and of the way to its other half when it lies along the ground (a bed, whose row
    /// names its head half `head`, the same field as `above`): 0 the grid's +i, 1 +j, 2 -i, 3 -j (`edit::TURNS`).
    pub turn: u8,
    /// The block this one is `above` of (a door's top half: its lower half), found from the rows.
    pub below: Option<u16>,
    /// The place button sits the player on it (a chair, ADR 0216).
    pub seat: bool,
    /// A seat lain on, not sat on (a bed, the developer 2026-11-28): `phys::lie_dir`.
    pub lie: bool,
    /// The seat's height in its cell, metres, when not `phys::SEAT_H` (a bedroll lies low, 2026-12-09).
    pub seat_h: Option<f64>,
    /// How high it stands in its cell, metres, when its model is low (a bedroll, a bench): a player collides with that
    /// much of the cell alone, and walks up it without a jump (bugs/2026-12-23_14-10-36). None: the whole cell.
    pub low: Option<f64>,
    /// A block that lies on its side (a log's twin): `edit::facing` puts it down when the look crosses the ground,
    /// `turn` 0 its length along the grid's i and 1 along its j. It is solid and lain on as its upright row.
    pub lays: bool,
    /// Climbed (a ladder, ADR 0307): a box in its cell does not fall, rises with forward or jump
    /// and goes down with the down key (`phys::step`); placed turned to face the look (`edit::facing`).
    pub climb: bool,
    /// The row this one is a turn of, itself for the row the file has (its `turns`, ADR 0419): placed turned to face
    /// the look (`edit::facing`), the twins `<name> 1` to `<name> 3` made from the row and dropping what it drops.
    pub faces: Option<u16>,
    /// A fence, a wall, a railing (ADR 0419): it joins sideways to another of these and to a whole solid block
    /// (`links::linked`), and is no ledge an animal or an ape hops onto (`phys::ledge`).
    pub fence: bool,
    /// A carpet (a rug, the developer 2026-12-09): it joins sideways to its own row (`links::linked`), its model's
    /// border drawn only on the sides not joined, so rugs side by side are one.
    pub carpet: bool,
    /// Building and decoration (ADR 0419): the journal has no page for it, not its recipe's either (`journal`).
    pub decor: bool,
    /// A model with turned twins whose shape lies between two of the grid's ways (a hull's corner, solid towards -i and -j at turn 0): a mirror turns
    /// it as one (`mirror`).
    pub diagonal: bool,
    /// What it shows as a dial (ADR 0615, `dials`).
    pub dial: Option<crate::dials::Kind>,
    /// Its swing's sounds (a gate, a hatch; `opens`): `open.<swing>` and `close.<swing>` in data/sounds.toml. None:
    /// its `place.<sound>` both ways, as the first door.
    pub swing: Option<String>,
    /// A holder (ADR 0419, family 3: pot, shelf, rack): up to four places, one slot each, shown at x, y, z in the
    /// model's cell (0 to 1, y up; turned with the row) at a draw scale; the place button puts an item in or takes one
    /// back. Empty for others.
    pub shows: Vec<[f32; 4]>,
    /// A sign (ADR 0419, family 4): `/sign` writes four lines on it (`signs`), drawn on its board: [x, y, z] the
    /// middle of the board's face toward the one who placed it (the model's cell, 0 to 1, y up, as `shows`), the
    /// text's width in metres, and how thick the board is when its back is written too (0: the front only).
    pub sign: Option<[f32; 5]>,
    /// The tooltip's lines under its name, each plain or `colour: text` (`items::tip_line`).
    pub tip: Vec<String>,
    /// Seconds a cell of it burns once alight (fire that spreads, `fire`), 0: it does not burn.
    pub burns: f32,
    /// The chance a second that a burning neighbour beside it sets it alight (0..1; more upwards, downwind).
    pub catches: f32,
    /// What a cell of it leaves when it has burnt out (ash for a log); None: air.
    pub ash: Option<u16>,
    /// The temperature its flame radiates at, C, to the felt temperature's rays (the fire block); 0: none.
    pub radiates: f32,
    /// What a hot block (one that `radiates`: magma, a glowing crust) becomes when the heat in its cell falls under a
    /// temperature, C, and that block (ADR 0436: phase change by temperature, the server's heat map).
    pub cools: Option<(f32, u16)>,
    /// Its row's density, kg/m3; 0: by its sound (`recipes::density_of`).
    pub density: f64,
}

/// Windows a block may open: the workbench's (inventory with the 3 x 3 grid); a furnace's (four slots and heat, ADR
/// 0141; numbers in a `furnace` row of data/recipes.toml); a chest's (`items::CHEST_SLOTS` over the player's); the
/// BlockCutter's (ADR 0420: input at `items::CRAFT_AT`, designs, shape); the prospecting drill's (ADR 0475: its page);
/// the star telescope's (none; client only, [draft]); a drone console's (none: the view of a camera drone, `drone`).
pub const WINDOWS: [&str; 9] = ["workbench", "crucible", "chest", "cutter", "drill", "screen", "telescope", "drone", "map"];

/// Turned twins (`turns`, ADR 0419) as rows after the row: `<name> k` with id `turns[k - 1]`, turned k quarter turns;
/// its pair (`opens`, `above`) gets the same turn.
fn with_turns(rows: Vec<Raw>) -> Result<Vec<Raw>, String> {
    let mut out = Vec::with_capacity(rows.len());
    for mut r in rows {
        if !matches!(r.turns.len(), 0 | 1 | 3) || !r.turns.is_empty() && (r.turn != 0 || r.rubble.is_some() || r.lays) {
            return Err(format!("block '{}': turns names one twin (the row along i, it along j) or three (every way), on a row of turn 0 that makes no rubble and does not lay", r.name));
        }
        let ids = std::mem::take(&mut r.turns);
        r.faces = (!ids.is_empty()).then_some(r.id);
        let twins: Vec<Raw> = ids
            .iter()
            .enumerate()
            .map(|(k, &id)| {
                let of = |n: &Option<String>| n.as_ref().map(|n| format!("{n} {}", k + 1));
                Raw { id, name: format!("{} {}", r.name, k + 1), turn: k as u8 + 1, was: r.was.iter().map(|n| format!("{n} {}", k + 1)).collect(), drops: r.drops.clone().or(Some(r.name.clone())), opens: of(&r.opens), above: of(&r.above), ..r.clone() }
            })
            .collect();
        out.push(r);
        out.extend(twins);
    }
    Ok(out)
}

impl Def {
    /// The block this one is a part of (a shaft, furnace or machine): a turned twin's row (`turns`, ADR 0419; `switch
    /// off 1` is the open switch turned); else the row it is `alike` or drops; else itself.
    pub fn upright(&self) -> u16 {
        self.faces.or(self.alike).or(self.drops).filter(|_| self.turn != 0).unwrap_or(self.id)
    }
    /// Look in season `s`: 0 summer (the row's own), 1 spring, 2 autumn, 3 winter, from the renderer's look table.
    pub fn tone(&self, s: usize) -> Tone {
        let base = Tone { colour: self.colour, colour2: self.colour2, colour3: self.colour3, amount: self.amount, contrast: self.contrast };
        match (s, self.seasons) {
            (1..=3, Some(t)) => t[s - 1],
            _ => base,
        }
    }
}

/// A joining block's frame when its row names no `rim`, 1/32 m: the lamps'.
pub const RIM: u8 = 4;

/// The seasons in the year's order (`<block>@<season>.png`, the Studio's tabs); `ROW[k]` is season k's look in
/// `Def::tone` and the renderer's look table.
pub const SEASONS: [&str; 4] = ["spring", "summer", "autumn", "winter"];
pub const ROW: [usize; 4] = [1, 0, 2, 3];

/// Blocks taken out of `data/blocks.toml`: their ids stay unused, and a save that holds one loads it as air, its stacks
/// as empty slots (server `save.rs`).
pub const DELETED: &[(u16, &str)] = &[(21, "reed"), (754, "brazier"), (776, "sundial"), (380, "boiler axle"), (381, "boiler axle 1")];

/// How many block ids there are, 0..IDS: 12 bits, as a mesh quad and the renderer's look table carry them
/// (mesh.rs `id_bits`, shader_vertex.wgsl `IDS`).
pub const IDS: usize = 4096;

pub struct Registry {
    defs: Vec<Option<Def>>,
    pub hash: u64,
    /// The `cut::ROW` row's id, which every piece's id reads as (ADR 0420); 0 where there is none (a test's rows).
    cut: u16,
    /// Each name's id (`id`: the server asks for some by name for every machine a tick).
    names: std::collections::HashMap<String, u16>,
}

/// Which row of a table a block is, by its id: each table's rows are few and its lookups many, some for every machine a tick.
#[derive(Clone, Debug, Default)]
pub struct Rows(Vec<u16>);

impl Rows {
    /// Of (block, row): a block named twice is its first row's.
    pub fn new(of: impl Iterator<Item = (u16, usize)>) -> Rows {
        let mut v = Vec::new();
        for (id, row) in of {
            if v.len() <= id as usize {
                v.resize(id as usize + 1, u16::MAX);
            }
            if v[id as usize] == u16::MAX {
                v[id as usize] = row as u16;
            }
        }
        Rows(v)
    }

    pub fn get(&self, id: u16) -> Option<usize> {
        self.0.get(id as usize).filter(|r| **r != u16::MAX).map(|r| *r as usize)
    }
}

impl Registry {
    /// Reads and checks a registry: 0 is a non-solid "air", ids and names are unique, every `side` exists,
    /// colours lie in 0..1, `size`, `amount` and `contrast` in their ranges. `hash` covers the whole text,
    /// so a client and a server whose looks differ in any field refuse each other.
    pub fn parse(text: &str) -> Result<Registry, String> {
        let mut f: File = toml::from_str(text).map_err(|e| e.to_string())?;
        f.block = with_turns(f.block)?;
        // as long as the highest id in use (a row or a rubble), not IDS: a reload keeps its old table (`live`)
        let top = f.block.iter().flat_map(|r| [r.id, r.rubble.unwrap_or(0)]).max().unwrap_or(0) as usize;
        let mut defs: Vec<Option<Def>> = vec![None; (top + 1).min(IDS)];
        for r in &f.block {
            if r.id as usize >= IDS {
                return Err(format!("block '{}': id {} over {}, the most a mesh quad carries", r.name, r.id, IDS - 1));
            }
            if defs[r.id as usize].is_some() {
                return Err(format!("block id {} is used twice", r.id));
            }
            if f.block.iter().filter(|o| o.name == r.name).count() > 1 {
                return Err(format!("block name '{}' is used twice", r.name));
            }
            if r.colour.iter().any(|c| !(0.0..=1.0).contains(c)) {
                return Err(format!("block '{}': colour outside 0..1", r.name));
            }
            if r.light.iter().any(|c| !(0.0..=4.0).contains(c)) {
                return Err(format!("block '{}': light outside 0..4", r.name));
            }
            if !(1..=4).contains(&r.glow) || r.glow > 1 && r.light == [0.0; 3] {
                return Err(format!("block '{}': glow outside 1..4, or without light", r.name));
            }
            if !(0.0..=1.0).contains(&r.metal) {
                return Err(format!("block '{}': metal outside 0..1", r.name));
            }
            for (c, what) in [(r.colour2, "colour2"), (r.colour3, "colour3")] {
                if c.is_some_and(|c| c.iter().any(|c| !(0.0..=1.0).contains(c))) {
                    return Err(format!("block '{}': {what} outside 0..1", r.name));
                }
            }
            if !(0.0..=2.0).contains(&r.contrast) {
                return Err(format!("block '{}': contrast outside 0..2", r.name));
            }
            let (size, amount) = match r.pattern.defaults() {
                None if r.size.is_some() || r.amount.is_some() => {
                    return Err(format!("block '{}': pattern {:?} takes no size or amount", r.name, r.pattern));
                }
                None => (0, 0.0),
                Some((s, a)) => (r.size.unwrap_or(s), r.amount.unwrap_or(a)),
            };
            if r.pattern.defaults().is_some() && !(1..=8).contains(&size) {
                return Err(format!("block '{}': size outside 1..8 texels", r.name));
            }
            if !(0.0..=1.0).contains(&amount) {
                return Err(format!("block '{}': amount outside 0..1", r.name));
            }
            if r.solid && !(r.hardness > 0.0 && r.hardness <= 60.0) {
                return Err(format!("block '{}': a solid block needs a hardness in 0..60 s", r.name));
            }
            let side = match &r.side {
                None => r.id,
                Some(s) => f.block.iter().find(|o| &o.name == s).ok_or(format!("block '{}': no block '{s}' for its side", r.name))?.id,
            };
            if !(0.0..=10.0).contains(&r.stagger) {
                return Err(format!("block '{}': stagger outside 0..10 days", r.name));
            }
            let base = Tone { colour: r.colour, colour2: r.colour2.unwrap_or(darker(r.colour)), colour3: r.colour3.unwrap_or(lighter(r.colour)), amount, contrast: r.contrast };
            let mut seasons = [base; 3];
            for (o, (s, season)) in seasons.iter_mut().zip([(r.spring, "spring"), (r.autumn, "autumn"), (r.winter, "winter")]) {
                let Some(s) = s else { continue };
                if [s.colour, s.colour2, s.colour3].iter().flatten().flatten().any(|c| !(0.0..=1.0).contains(c)) {
                    return Err(format!("block '{}': {season}: a colour outside 0..1", r.name));
                }
                if s.amount.is_some_and(|a| r.pattern.defaults().is_none() || !(0.0..=1.0).contains(&a)) {
                    return Err(format!("block '{}': {season}: amount outside 0..1, or on a pattern that takes none", r.name));
                }
                if s.contrast.is_some_and(|c| !(0.0..=2.0).contains(&c)) {
                    return Err(format!("block '{}': {season}: contrast outside 0..2", r.name));
                }
                // a season's colour brings its own darker and lighter parts, unless the season or the row names them
                let colour = s.colour.unwrap_or(base.colour);
                let part = |named: Option<[f32; 3]>, rows: Option<[f32; 3]>, made: [f32; 3]| named.or(rows).unwrap_or(made);
                *o = Tone { colour, colour2: part(s.colour2, r.colour2, darker(colour)), colour3: part(s.colour3, r.colour3, lighter(colour)), amount: s.amount.unwrap_or(amount), contrast: s.contrast.unwrap_or(r.contrast) };
            }
            if r.fluff.is_some() && r.see != See::Cutout {
                return Err(format!("block '{}': fluff on a block that is not see = \"cutout\"", r.name));
            }
            let fluff = (r.see == See::Cutout).then(|| r.fluff.unwrap_or_default());
            if fluff.is_some_and(|f| !f.check()) {
                return Err(format!("block '{}': fluff outside its ranges (size 0..3, push and droop 0..1.2, long 1..4, dense and light 0..1)", r.name));
            }
            let seasons = (r.spring.is_some() || r.autumn.is_some() || r.winter.is_some()).then_some(seasons);
            if seasons.is_none() && r.stagger != 0.0 {
                return Err(format!("block '{}': a stagger without a season", r.name));
            }
            if !(r.bedding == 0.0 || (1.0..=50.0).contains(&r.bedding)) || r.joints == 1 || r.joints > 100 || (r.bedding > 0.0 || r.joints > 0) && r.rubble.is_none() {
                return Err(format!("block '{}': bedding 1..50 m, joints 2..100 columns, and only on a rock that makes rubble", r.name));
            }
            if let Some((g, share, gpa)) = &r.gas {
                if !crate::gas::SPECIES.iter().any(|s| s.name == g) || !(0.0..=1.0).contains(share) || !(*gpa > 0.0) || !r.solid {
                    return Err(format!("block '{}': gas names a species of gas::SPECIES, a share 0..1 and a pressure over 0 GPa, on a solid block", r.name));
                }
            }
            if let Some((f, share)) = &r.melts {
                if crate::fluids::FLUIDS.now().kind(f).is_none() || !(*share > 0.0 && *share <= 1.0) || !r.solid {
                    return Err(format!("block '{}': melts names a fluid of data/fluids.toml and a share over 0 to 1, on a solid block", r.name));
                }
            }
            // a joining face's sides and corners ride on the quad's bits 20-27, a cutout's twigs', a crack's and a slope's place
            if r.joins && (r.see == See::Cutout || r.falls || r.bedding > 0.0 || r.joints > 0) {
                return Err(format!("block '{}': joins is for a block that is not cutout, does not fall and has no bedding or joints", r.name));
            }
            if r.grain && !r.joins {
                return Err(format!("block '{}': grain is for a block that joins", r.name));
            }
            if r.rim.is_some_and(|w| !r.joins || !(1..=8).contains(&w)) {
                return Err(format!("block '{}': rim 1..8 (1/32 m), only on a block that joins", r.name));
            }
            if r.span > 16 || r.span > 0 && r.bedding == 0.0 {
                return Err(format!("block '{}': span 1..16 columns, only on bedded rock", r.name));
            }
            if !(1..=crate::items::STACK).contains(&r.stack) {
                return Err(format!("block '{}': stack outside 1..64", r.name));
            }
            if r.tool.as_ref().is_some_and(|t| !TOOLS.contains(&t.as_str())) || r.grade > 4 || ((r.grade > 0 || r.later) && (r.tool.is_none() || r.loose)) || (r.tool.is_some() && !r.solid && r.hardness == 0.0) {
                return Err(format!("block '{}': tool is one of {TOOLS:?} on a solid block (or one not solid with a hardness: an open door, the campfire), grade 0..4 and later only with a tool on a block that is not loose", r.name));
            }
            if (r.hangs || r.hung) && (r.solid || r.falls) || r.hangs && r.hung {
                return Err(format!("block '{}': hangs or hung (not both) is for a block that is not solid and does not fall", r.name));
            }
            if r.sign.is_some_and(|s| s[..3].iter().any(|v| !(0.0..=1.0).contains(v)) || !(s[3] > 0.0 && s[3] <= 2.0) || !(0.0..=1.0).contains(&s[4])) || r.sign.is_some() && (!r.shows.is_empty() || r.window.is_some() || r.opens.is_some()) {
                return Err(format!("block '{}': sign is [x, y, z, width, thick], x, y, z and thick from 0 to 1 and the width over 0, on a block that holds nothing, has no window and does not swing", r.name));
            }
            if r.shows.len() > 4 || r.shows.iter().any(|s| s[..3].iter().any(|v| !(0.0..=1.0).contains(v)) || !(s[3] > 0.0 && s[3] <= 4.0)) || !r.shows.is_empty() && (r.window.is_some() || r.opens.is_some()) {
                return Err(format!("block '{}': shows is at most four places [x, y, z, scale], each of x, y, z from 0 to 1 and the scale over 0, on a block without a window that does not swing", r.name));
            }
            if r.holds.as_ref().is_some_and(|h| !(h.1 > 0.0 && h.1 <= 1.0) || !r.loose) {
                return Err(format!("block '{}': holds is for a loose block, with a chance over 0 and at most 1", r.name));
            }
            if r.yields.as_ref().is_some_and(|y| !(1..=crate::items::STACK).contains(&y.1)) || (r.yields.is_some() && (r.bedding > 0.0 || r.joints > 0 || r.span > 0)) {
                // shortcut: a cell loosened along a crack takes the dug block's rubble, so a block that yields does not crack
                return Err(format!("block '{}': yields 1..64 of an item, on a block without bedding, joints or span", r.name));
            }
            let def = Def { id: r.id, name: r.name.clone(), solid: r.solid, colour: r.colour, pattern: r.pattern, colour2: r.colour2.unwrap_or(darker(r.colour)), colour3: r.colour3.unwrap_or(lighter(r.colour)), size, amount, contrast: r.contrast, side, light: r.light, glow: r.glow, metal: r.metal, was: r.was.clone(), sound: r.sound.clone(), hardness: r.hardness, loose: r.loose, falls: r.falls, hangs: r.hangs, hung: r.hung, flame: r.flame, soft: r.soft, model: r.model.clone(), see: r.see, seasons, stagger: r.stagger, joins: r.joins, rim: r.rim.unwrap_or(RIM), grain: r.grain, rubble: r.rubble, rubble_of: None, stack: r.stack, holds: r.holds.clone(), gas: r.gas.clone(), melts: r.melts.clone(), yields: r.yields.clone(), tool: r.tool.clone(), grade: r.grade, later: r.later, wood: r.wood, fluff, bedding: r.bedding, joints: r.joints, span: r.span, window: r.window.clone(), opens: None, drops: None, alike: None, above: None, below: None, seat: r.seat, lie: r.lie, seat_h: r.seat_h, low: r.low, diagonal: r.diagonal, dial: r.dial, lays: r.lays, climb: r.climb, faces: r.faces, fence: r.fence, carpet: r.carpet, decor: r.decor, swing: r.swing.clone(), shows: r.shows.clone(), sign: r.sign, turn: r.turn, tip: r.tip.clone(), burns: r.burns, catches: r.catches, ash: None, radiates: r.radiates, cools: None, density: r.density };
            if r.seat_h.is_some_and(|h| !(0.0..=1.0).contains(&h)) || r.seat_h.is_some() && !r.seat {
                return Err(format!("block '{}': seat_h is 0..1 m in its cell, on a seat", r.name));
            }
            if r.low.is_some_and(|h| !(h > 0.0 && h <= LOW_MOST) || !r.solid || r.model.is_none() || r.fence) {
                return Err(format!("block '{}': low is over 0 and at most {LOW_MOST} m in its cell, on a solid block with a model, no fence", r.name));
            }
            if !(0.0..30_000.0).contains(&r.density) {
                return Err(format!("block '{}': a density is kg/m3, 0 (by its sound) to 30,000", r.name));
            }
            if r.cools.is_some() != (r.cools_at != 0.0) || r.cools.is_some() && !(r.cools_at < r.radiates) {
                return Err(format!("block '{}': cools and cools_at together, under what it radiates", r.name));
            }
            if !(0.0..=600.0).contains(&r.burns) || !(0.0..=1.0).contains(&r.catches) || (r.burns > 0.0) != (r.catches > 0.0) || r.ash.is_some() && r.burns == 0.0 || r.radiates < 0.0 {
                return Err(format!("block '{}': burns 0..600 s and catches 0..1 together, ash only on a block that burns", r.name));
            }
            if r.window.as_ref().is_some_and(|w| !WINDOWS.contains(&w.as_str()) || (!r.solid && r.hardness == 0.0) || r.falls) {
                return Err(format!("block '{}': window is one of {WINDOWS:?}, on a block that does not fall, solid or with a hardness", r.name));
            }
            if let Some(t) = r.rubble {
                // the twin: the rock's colours in pebbles, loose and falling (ADR 0093)
                let name = format!("{} rubble", r.name);
                if t as usize >= IDS || defs[t as usize].is_some() || f.block.iter().any(|o| o.id == t || o.name == name) {
                    return Err(format!("block '{}': its rubble's id {t} or name is taken or over {}", r.name, IDS - 1));
                }
                if r.loose || r.falls || !r.solid {
                    return Err(format!("block '{}': only a solid block that is not loose makes rubble", r.name));
                }
                // the twin is a plain falling block: a window, fire or furniture of the rock's would either be
                // inherited by it (a window on pebbles, a fire with no ash) or refuse the twin's own invariants
                if r.window.is_some() || r.burns > 0.0 || r.seat || r.lie || r.climb || r.turn > 0 || r.opens.is_some() || r.drops.is_some() || r.above.is_some() {
                    return Err(format!("block '{}': rubble is plain rock (no window, fire, seat, ladder or pair)", r.name));
                }
                defs[t as usize] = Some(Def { id: t, name, pattern: Pattern::Pebbles, size: 2, amount: 0.6, side: t, light: [0.0; 3], was: Vec::new(), hardness: RUBBLE_S, loose: true, falls: true, hangs: false, hung: false, flame: false, model: None, see: See::Opaque, seasons: None, stagger: 0.0, joins: false, rubble: None, rubble_of: Some(r.id), holds: None, tool: Some("shovel".into()), grade: 0, later: false, wood: false, fluff: None, bedding: 0.0, joints: 0, span: 0, ..def.clone() });
            }
            if defs[r.id as usize].is_some() {
                return Err(format!("block id {} is used twice", r.id));
            }
            defs[r.id as usize] = Some(def);
        }
        // a door's pair and what a block drops are named, read once every row has its id (ADR 0213)
        for r in &f.block {
            let id = |n: &Option<String>| match n {
                None => Ok(None),
                // (a rock's rubble too, which has no row)
                Some(n) => f.block.iter().find_map(|o| if &o.name == n { Some(o.id) } else { o.rubble.filter(|_| n.strip_suffix(" rubble") == Some(&o.name)) }).map(Some).ok_or(format!("block '{}': no block '{n}'", r.name)),
            };
            let (opens, drops, alike, above, ash) = (id(&r.opens)?, id(&r.drops)?, id(&r.alike)?, id(&r.above)?, id(&r.ash)?);
            let cools = id(&r.cools)?.map(|c| (r.cools_at, c));
            if let Some(o) = opens {
                let back = f.block.iter().find(|x| x.id == o).and_then(|x| x.opens.as_deref());
                if o == r.id || back != Some(r.name.as_str()) || r.window.is_some() {
                    return Err(format!("block '{}': opens another block that opens back into it, and has no window", r.name));
                }
                // swung open or shut, it digs alike (bug 2026-11-30_20-26-26: an open door had no hardness):
                // every field a dig reads, not just its time (loose what it yields, grade and flame what takes it)
                let twin = f.block.iter().find(|x| x.id == o).unwrap();
                if twin.hardness != r.hardness || twin.tool != r.tool || twin.grade != r.grade || twin.loose != r.loose || twin.later != r.later || twin.flame != r.flame {
                    return Err(format!("block '{}': digs as its twin '{}' (hardness, tool, grade, loose)", r.name, twin.name));
                }
            }
            if r.turn > 3 {
                return Err(format!("block '{}': turn is 0 to 3 quarter turns", r.name));
            }
            // a block that lays has its upright row as `drops` and one twin a ground axis (`edit::facing`)
            if r.lays && (r.turn > 1 || r.drops.is_none()) {
                return Err(format!("block '{}': a block that lays drops its upright row and turns 0 or 1 (i or j)", r.name));
            }
            if above == Some(r.id) {
                return Err(format!("block '{}': above names itself", r.name));
            }
            let d = defs[r.id as usize].as_mut().unwrap();
            // (a row that is below one and above another makes a chain, in whichever order the rows are written)
            if above.is_some() && d.below.is_some() {
                return Err(format!("block '{}': it is below one block and above another (a pair is one step)", r.name));
            }
            (d.opens, d.drops, d.alike, d.above, d.ash, d.cools) = (opens, drops, alike, above, ash, cools);
            if let Some(a) = above {
                let t = defs[a as usize].as_mut().unwrap();
                // one above and one below (`edit::other_half` walks a single step): another row above it, or an
                // above that is itself above one, would make the pair order dependent and unreachable
                if t.below.is_some() || t.above.is_some() {
                    return Err(format!("block '{}': '{}' already has a block above or below it (a pair is one step)", r.name, t.name));
                }
                t.below = Some(r.id);
            }
        }
        match &defs[0] {
            Some(d) if d.name == "air" && !d.solid => {}
            _ => return Err("block 0 must be a non-solid 'air'".into()),
        }
        let cut = defs.iter().flatten().find(|d| d.name == crate::cut::ROW).map_or(0, |d| d.id);
        let names = defs.iter().flatten().map(|d| (d.name.clone(), d.id)).collect();
        Ok(Registry { defs, hash: text_hash(crate::world::FNV0, text), cut, names })
    }

    /// Block `id`'s row; a piece's (`cut::is`) is the `cut::ROW` row's (ADR 0420).
    pub fn get(&self, id: u16) -> Option<&Def> {
        let id = if crate::cut::is(id) && self.cut != 0 { self.cut } else { id };
        self.defs.get(id as usize)?.as_ref()
    }

    /// The id of a block the code itself names (generation); a missing one is a broken data file.
    pub fn id(&self, name: &str) -> u16 {
        *self.names.get(name).unwrap_or_else(|| panic!("data/blocks.toml has no block '{name}'"))
    }

    pub fn solid(&self, id: u16) -> bool {
        self.get(id).is_some_and(|d| d.solid)
    }

    /// Whether block `id` hides what is behind it: not air, not cutout; an id with no row counts as opaque.
    pub fn opaque(&self, id: u16) -> bool {
        id != AIR && self.get(id).is_none_or(|d| d.see == See::Opaque)
    }

    /// Whether block `id` is glass (ADR 0081).
    pub fn glass(&self, id: u16) -> bool {
        self.get(id).is_some_and(|d| d.see == See::Glass)
    }

    /// Whether block `id` joins its neighbours in a wall (ADR 0085).
    pub fn joins(&self, id: u16) -> bool {
        self.get(id).is_some_and(|d| d.joins)
    }

    /// Whether block `id` is a tree's wood (ADR 0090).
    pub fn wood(&self, id: u16) -> bool {
        self.get(id).is_some_and(|d| d.wood)
    }

    /// Every block but air, in id order.
    pub fn placeable(&self) -> impl Iterator<Item = &Def> {
        self.defs.iter().flatten().filter(|d| d.id != AIR)
    }

    /// The cutout blocks (leaves; none drawn as a model, which is never a canopy) by id: a far cell names its canopy's leaves by their place here + 1, in 8 bits
    /// (far colour's spike, `world::FAR_COVER`; the client's look rows hold the same list, gpu.rs `looks_in`).
    // shortcut: 255 kinds of leaves; a wider place in the quad, or a table of its own, past that
    pub fn cutouts(&self) -> impl Iterator<Item = u16> + '_ {
        self.placeable().filter(|d| d.see == See::Cutout && d.model.is_none()).map(|d| d.id).take(255)
    }
}

/// A data file's hash from `h`, over its text without carriage returns: a checkout with Windows line endings and
/// one with Unix ones are the same build (bugs/2026-11-30_18-48-24-crash).
pub(crate) fn text_hash(h: u64, text: &str) -> u64 {
    text.bytes().filter(|&b| b != b'\r').fold(h, |h, b| crate::world::fnv(h, &[b]))
}

/// The block rows in force: the compiled-in file until a reload (`live::apply`, ADR 0134).
pub static BLOCKS: crate::live::Live<Registry> =
    crate::live::Live::new(|| Registry::parse(crate::live::BLOCKS_TOML).unwrap_or_else(|e| panic!("data/blocks.toml: {e}")));

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR 0419: a row's `turns` makes its turned twins, each dropping the row and placed as it is; the twins of a
    /// pair (a gate and its open twin) open into each other turn by turn; decoration, fences and swings are flagged.
    #[test]
    fn a_row_makes_its_turned_twins() {
        let get = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap();
        let (gate, open) = (get("wooden gate"), get("open wooden gate"));
        let (gate1, open1) = (get("wooden gate 1"), get("open wooden gate 1"));
        assert_eq!((gate1.id, gate1.turn, gate1.drops, gate1.faces, gate.faces, gate.turn), (611, 1, Some(gate.id), Some(gate.id), Some(gate.id), 0));
        assert_eq!((gate1.opens, open1.opens, open1.drops, open1.faces), (Some(open1.id), Some(gate1.id), Some(gate.id), Some(open.id)));
        assert!(gate.solid && !open1.solid && gate1.decor && gate1.fence && gate1.swing.as_deref() == Some("gate") && gate1.was.is_empty());
        let hatch: Vec<u8> = (1..4).map(|k| get(&format!("open wooden trapdoor {k}")).turn).collect();
        assert_eq!(hatch, [1, 2, 3]);
        assert!(get("wooden fence").faces.is_none() && get("ladder").faces.is_none() && !get("ladder").decor && !get("planks").fence);
        // a holder (family 3) shows what it holds at its row's places, its twins at the same ones
        assert_eq!((get("flower pot").shows.len(), get("wall shelf").shows.len(), get("wall shelf 2").shows.len(), get("planks").shows.len()), (1, 3, 3, 0));
        assert!(get("wall shelf").decor && get("wall shelf").window.is_none());
        // light and furniture (family 5): a light's twins give its light and are flames; seats seat, turned too; a rug
        // and a candle stop no one; none is in the journal
        let lit = |n: &str| get(n).light.iter().sum::<f32>();
        assert!(lit("wall sconce 2") > 0.3 && lit("wall sconce 2") == lit("wall sconce") && get("wall sconce 3").flame && lit("candle") < lit("lantern") && lit("lantern") < lit("chandelier"));
        assert!(!get("hanging lantern").flame && get("fireplace 1").flame && lit("lamp post") > 0.5 && !get("candle").solid && get("candle").hangs);
        assert!(get("stool").seat && get("bench 1").seat && get("armchair 3").seat && !get("bookshelf").seat && !get("rug").solid && get("side table").solid);
        assert!(["candle", "lantern", "hanging lantern", "wall sconce", "chandelier", "lamp post", "fireplace", "stool", "bench", "armchair", "bookshelf", "rug", "side table"].iter().all(|n| get(n).decor && get(n).model.as_deref() == Some(*n)));
        // the brazier and the sundial were taken out of the game (the developer, 2026-12-09: "remove brazier",
        // "drop the sundial": its gnomon cast no shadow it could be read by)
        assert!(BLOCKS.defs.iter().flatten().all(|d| d.name != "brazier" && d.name != "sundial"));
        // a sign (family 4) and its twins take a text; no holder does
        assert!(get("wooden sign").sign.is_some() && get("wooden sign 3").sign == get("wooden sign").sign && get("hanging sign 1").sign.is_some() && get("wall shelf").sign.is_none() && get("wooden sign").shows.is_empty());
        // refused: two twins, twins of a turned row or of a rock with rubble, an id that is taken
        let file = |more: &str| format!("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"a\"\nhardness = 1\n{more}");
        let made = Registry::parse(&file("turns = [2]")).unwrap();
        assert_eq!(made.get(2).map(|d| (d.name.as_str(), d.turn, d.drops)), Some(("a 1", 1, Some(1))));
        for bad in ["sign = [0.5, 0.5, 0.5, 0.8, 0.0]
shows = [[0.5, 0.5, 0.5, 1.0]]", "sign = [0.5, 0.5, 2.0, 0.8, 0.0]", "sign = [0.5, 0.5, 0.5, 0.0, 0.0]", "turns = [2, 3]", "turns = [2]\nturn = 1", "turns = [1]", "turns = [2]\nrubble = 3", "shows = [[0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0], [0.5, 0.5, 0.5, 1.0]]", "shows = [[0.5, 1.5, 0.5, 1.0]]", "shows = [[0.5, 0.5, 0.5, 1.0]]\nwindow = \"chest\""] {
            assert!(Registry::parse(&file(bad)).is_err(), "{bad}");
        }
    }

    /// The same rows checked out with Windows or Unix line endings are one build: a client whose data folder
    /// had LF was refused by a server whose archive had CRLF (bugs/2026-11-30_18-48-24-crash).
    #[test]
    fn line_endings_do_not_change_the_hashes() {
        let lf = |t: &str| t.replace("\r\n", "\n");
        let crlf = |t: &str| lf(t).replace('\n', "\r\n");
        let (b, i) = (crate::live::BLOCKS_TOML, crate::live::ITEMS_TOML);
        assert_eq!(Registry::parse(&lf(b)).unwrap().hash, Registry::parse(&crlf(b)).unwrap().hash, "blocks");
        assert_eq!(crate::items::Items::parse(&lf(i)).unwrap().hash, crate::items::Items::parse(&crlf(i)).unwrap().hash, "items");
        assert_ne!(Registry::parse(&lf(b)).unwrap().hash, Registry::parse(&format!("{}\n# x", lf(b))).unwrap().hash, "other text");
    }

    /// ADR 0090: a cutout block's fluff is data: a row's `fluff` table, the rest the broadleaf's, packed six bits
    /// a number for the shader; a row may name none (size 0), a number out of range is refused by name.
    #[test]
    fn a_cutout_rows_fluff_is_data_with_defaults_and_packs_for_the_shader() {
        let row = |extra: &str| format!("[[block]]
id = 0
name = \"air\"
solid = false
[[block]]
id = 1
name = \"leaf\"
see = \"cutout\"
colour = [0.2, 0.4, 0.1]
hardness = 0.3
{extra}");
        let r = Registry::parse(&row("")).unwrap();
        assert_eq!(r.get(1).unwrap().fluff, Some(Fluff::default()));
        assert_eq!(Fluff::default(), Fluff { size: 1.7, push: 0.35, droop: 0.0, long: 1.0, dense: 1.0, light: 0.5 });
        let r = Registry::parse(&row("fluff = { size = 1.2, droop = 0.4, long = 2.5, dense = 0.5 }")).unwrap();
        let f = r.get(1).unwrap().fluff.unwrap();
        assert_eq!((f.size, f.push, f.droop, f.long, f.dense), (1.2, 0.35, 0.4, 2.5, 0.5));
        // six bits each, in turn: size / 0.05, push / 0.025, droop / 0.025, (long - 1) / 0.05, dense * 63
        assert_eq!(f.packed(), 24 | 14 << 6 | 16 << 12 | 30 << 18 | 32 << 24);
        assert_eq!(Fluff { size: 0.0, ..f }.packed() & 63, 0, "size 0: no fluff");
        assert!(Registry::parse(&row("fluff = { size = 4.0 }")).err().unwrap().contains("leaf"));
        assert!(Registry::parse(&row("fluff = { long = 0.5 }")).is_err());
        assert!(Registry::parse(&row("fluff = { light = 1.5 }")).is_err());
        assert_eq!(BLOCKS.get(BLOCKS.id("acacia leaves")).unwrap().fluff.unwrap().light, 0.75, "sparse leaves let more through");
        // an opaque block has none, and naming one is refused
        assert_eq!(BLOCKS.get(BLOCKS.id("stone")).unwrap().fluff, None);
        assert!(Registry::parse(&row("fluff = { size = 1.0 }").replace("see = \"cutout\"
", "")).err().unwrap().contains("cutout"));
        assert!(BLOCKS.get(BLOCKS.id("spruce leaves")).unwrap().fluff.unwrap().droop > 0.0, "conifers droop");
    }

    #[test]
    fn the_data_file_loads_and_names_what_generation_needs() {
        for n in ["air", "grass", "dirt", "stone"] {
            BLOCKS.id(n);
        }
        assert!(!BLOCKS.solid(AIR) && BLOCKS.solid(BLOCKS.id("stone")));
        assert_eq!(BLOCKS.get(BLOCKS.id("grass")).unwrap().side, BLOCKS.id("dirt"));
    }

    #[test]
    fn every_solid_block_takes_its_time_and_bare_hands_take_only_loose_things() {
        // a block that is not solid (a torch, ADR 0117) goes at once
        for d in BLOCKS.placeable().filter(|d| d.solid) {
            assert!(d.hardness > 0.0 && d.hardness <= 60.0, "{}: {} s", d.name, d.hardness);
        }
        let get = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap().clone();
        let (dirt, stone) = (get("dirt"), get("stone"));
        assert!(dirt.loose && dirt.hardness < 1.0, "dirt goes by hand in under a second");
        assert!(!stone.loose && stone.hardness > 5.0, "stone is slow by hand and gives nothing");
    }

    /// ADR 0110 (items.md "Tools"): each solid block names the tool kind that digs it: soil and sand a shovel, wood and
    /// leaves an axe, rock a pick with a grade, rubble a shovel; air none. A bad kind or grade over 4 is refused.
    #[test]
    fn every_solid_block_names_its_tool() {
        for d in BLOCKS.placeable().filter(|d| d.solid) {
            assert!(d.tool.is_some(), "{} names no tool", d.name);
        }
        assert!(BLOCKS.get(AIR).unwrap().tool.is_none());
        let tool = |n: &str| BLOCKS.get(BLOCKS.id(n)).map(|d| (d.tool.clone().unwrap_or_default(), d.grade)).unwrap();
        for (n, t, g) in [("dirt", "shovel", 0), ("sand", "shovel", 0), ("gravel", "shovel", 0), ("log", "axe", 0), ("oak leaves", "axe", 0), ("stone", "pick", 1), ("granite", "pick", 1), ("stone rubble", "shovel", 0)] {
            assert_eq!(tool(n), (t.to_string(), g), "{n}");
        }
        let one = |extra: &str| Registry::parse(&format!("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"x\"\nhardness = 1\n{extra}"));
        assert!(one("tool = \"pick\"\ngrade = 2\n").is_ok());
        assert!(one("tool = \"spoon\"\n").is_err_and(|e| e.contains("tool")) && one("tool = \"pick\"\ngrade = 5\n").is_err_and(|e| e.contains("grade")));
        assert!(one("grade = 1\n").is_err() && one("tool = \"pick\"\nloose = true\nlater = true\n").is_err(), "a grade without a tool, later on a loose block");
    }

    /// ADR 0093 (mining.md 4): every rock and hard ore digs into a rubble twin that falls and bare hands take;
    /// soil, sand, wood and leaves do not; rock, rubble and ore stack to 16.
    #[test]
    fn rock_and_hard_ore_dig_into_rubble_and_stack_by_16() {
        let rocks = crate::rock::ROCKS.provinces.iter().flat_map(|p| p.layers.iter().map(|l| l.0));
        let ores = crate::ore::MINERALS.kinds.iter().map(|k| k.block);
        let luna = ["anorthosite", "mare basalt", "kreep", "stone", "iron-stained rock", "copper-stained rock", "quartz-veined rock", "greisen", "bleached rock"].map(|n| BLOCKS.id(n));
        for id in rocks.chain(ores).chain(luna) {
            let d = BLOCKS.get(id).unwrap();
            if d.loose {
                // loose ore stacks as the gravel or soil it is (bug 2026-11-30_20-03-54: copper gravel by 16)
                assert!(d.rubble.is_none() && d.stack == 64, "{}: loose ore goes as itself, by 64", d.name);
                continue;
            }
            assert_eq!(d.stack, 16, "{}", d.name);
            // (a lump of metal comes out whole: nothing in it to crush)
            if d.name == "taenite" {
                assert!(d.rubble.is_none());
                continue;
            }
            let r = BLOCKS.get(d.rubble.unwrap_or_else(|| panic!("{} makes no rubble", d.name))).unwrap();
            assert!(r.solid && r.loose && r.falls && r.hardness < 1.0 && r.stack == 16 && r.name == format!("{} rubble", d.name), "{}", r.name);
            assert_eq!((r.colour, r.sound.as_str()), (d.colour, d.sound.as_str()), "{} looks and sounds like its rock", r.name);
        }
        for n in ["dirt", "grass", "sand", "gravel", "log", "spruce leaves", "clay", "ice", "copper", "glass"] {
            let d = BLOCKS.get(BLOCKS.id(n)).unwrap();
            assert!(d.rubble.is_none() && d.stack == 64, "{n}");
        }
        let air = "[[block]]
id = 0
name = \"air\"
solid = false
";
        let rock = |extra: &str| Registry::parse(&format!("{air}[[block]]
id = 1
name = \"x\"
hardness = 1
{extra}"));
        assert!(rock("rubble = 2
").is_ok_and(|r| r.get(2).is_some_and(|t| t.name == "x rubble")));
        assert!(rock("rubble = 1
").is_err() && rock("rubble = 0
").is_err() && rock("rubble = 2
loose = true
").is_err(), "a taken id, a loose rock");
        assert!(rock("stack = 0
").is_err() && rock("stack = 65
").is_err());
        // a span (ADR 0112): only on bedded rock, 1..16 columns; shale 1, limestone and sandstone 2, massive rock none
        assert!(rock("rubble = 2\nbedding = 2\nspan = 2\n").is_ok() && rock("rubble = 2\nspan = 2\n").is_err() && rock("rubble = 2\nbedding = 2\nspan = 17\n").is_err());
        let span = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap().span;
        assert_eq!(["shale", "limestone", "sandstone", "granite", "basalt", "stone"].map(span), [1, 2, 2, 0, 0, 0]);
        // a second drop (ADR 0097): a loose block's, a chance in (0, 1]
        assert!(rock("loose = true
holds = [\"flint\", 0.25]
").is_ok() && rock("holds = [\"flint\", 0.25]
").is_err() && rock("loose = true
holds = [\"flint\", 1.5]
").is_err());
    }

    /// Derived relations are one-to-one and one step, rubble plain: no two rows name one `above`, an `above` cannot
    /// have one (`edit::other_half` walks a step), a twin digs alike, and a rock with a window or fire makes no rubble.
    #[test]
    fn block_relations_and_rubble_are_checked() {
        let head = "[[block]]\nid = 0\nname = \"air\"\nsolid = false\n";
        let row = |id: u16, name: &str, extra: &str| format!("[[block]]\nid = {id}\nname = \"{name}\"\nhardness = 2\ntool = \"axe\"\n{extra}");
        let parse = |rows: String| Registry::parse(&format!("{head}{rows}"));
        let (top, a, b) = (row(1, "top", ""), row(2, "a", "above = \"top\"\n"), row(3, "b", "above = \"top\"\n"));
        assert!(parse(format!("{top}{a}{b}")).err().is_some_and(|e| e.contains("above")), "two blocks above one");
        let (top, mid, low) = (row(1, "top", ""), row(2, "mid", "above = \"top\"\n"), row(3, "low", "above = \"mid\"\n"));
        assert!(parse(format!("{top}{mid}{low}")).err().is_some_and(|e| e.contains("above")), "an above of an above");
        // a door's twin: loose (what a dig yields) counts as much as its time
        let shut = row(1, "shut", "opens = \"open\"\n");
        let open = row(2, "open", "opens = \"shut\"\nloose = true\n");
        assert!(parse(format!("{shut}{open}")).err().is_some_and(|e| e.contains("twin")), "a twin that digs otherwise");
        // rubble is plain rock: a window would be inherited by pebbles and never drawn
        assert!(parse(row(1, "x", "rubble = 2\nwindow = \"crucible\"\n")).err().is_some_and(|e| e.contains("rubble")), "rubble with a window");
    }

    /// ADR 0054: a forest is no cave. Plants let sound through; ground and rock, the grass blocks too, echo.
    #[test]
    fn plants_are_soft_and_ground_is_not() {
        for d in BLOCKS.placeable() {
            // (and the crops, simple farming)
            let plant = d.name.ends_with("leaves") || crate::farm::crop_of(d.id).is_some() || d.name == crate::farm::DEAD || d.name == "shrub" || d.name.ends_with(" sapling");
            assert_eq!(d.soft, plant, "{}", d.name);
        }
    }

    /// ADR 0069: the plants are seen through, and of the rest only glass (ADR 0081; a clear pipe's window too) and a torch (ADR 0117).
    #[test]
    fn leaves_and_shrub_are_cutout() {
        for d in BLOCKS.placeable().filter(|d| !d.name.ends_with("glass") && d.name != "clear copper pipe") {
            // (and a ladder, ADR 0307: the wall shows between its rungs; and a rail, ADR 0402)
            // (and building's open work, ADR 0419: a fence, a railing, a gate, by its own row)
            let plant = d.name.ends_with("leaves") || d.climb || crate::rail::ends(d.id).is_some() || ["shrub", "torch", "coal torch", "fire", "ship window"].contains(&d.name.as_str()) || d.name.starts_with("open airlock hatch") || (d.decor || d.dial.is_some()) && d.see == See::Cutout;
            assert_eq!(d.see == See::Cutout, plant, "{}", d.name);
            assert_eq!(BLOCKS.opaque(d.id), !plant, "{}", d.name);
        }
        assert!(DELETED.iter().all(|d| BLOCKS.get(d.0).is_none()), "a deleted block's id is taken again");
        assert!(!BLOCKS.opaque(AIR) && BLOCKS.opaque(250), "air is not opaque, an unknown id is");
        let air = "[[block]]
id = 0
name = \"air\"
solid = false
";
        assert!(Registry::parse(&format!("{air}[[block]]
id = 1
name = \"x\"
hardness = 1
see = \"opaque\"
")).is_ok());
        assert!(Registry::parse(&format!("{air}[[block]]
id = 1
name = \"x\"
hardness = 1
see = \"glass\"
")).is_ok(), "glass, ADR 0081");
    }

    /// ADR 0081: the glass rows are glass, seen through and not cutout.
    #[test]
    fn glass_is_glass() {
        let g: Vec<_> = BLOCKS.placeable().filter(|d| d.name.ends_with("glass")).collect();
        assert!(g.len() >= 3);
        for d in g {
            assert_eq!(d.see, See::Glass, "{}", d.name);
            assert!(BLOCKS.glass(d.id) && !BLOCKS.opaque(d.id) && d.solid, "{}", d.name);
        }
        assert!(!BLOCKS.glass(AIR) && !BLOCKS.glass(BLOCKS.id("stone")));
    }

    #[test]
    fn bad_files_are_refused() {
        let air = "[[block]]\nid = 0\nname = \"air\"\nsolid = false\n";
        assert!(Registry::parse(air).is_ok());
        assert!(Registry::parse(&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 0.5\nloose = true\n")).is_ok());
        for (bad, why) in [
            ("[[block]]\nid = 0\nname = \"rock\"\n", "0 is not air"),
            (&format!("{air}[[block]]\nid = 0\nname = \"x\"\n"), "id twice"),
            (&format!("{air}[[block]]\nid = 1\nname = \"air\"\n"), "name twice"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nside = \"y\"\n"), "unknown side"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\ncolour = [2.0, 0, 0]\n"), "colour"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 3\nwobble = 3\n"), "unknown field"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\n"), "a solid block without its hardness"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 100\n"), "hardness"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nlight = [5.0, 0, 0]\n"), "light"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nmetal = 1.5\n"), "metal"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nglow = 3\n"), "glow"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\npattern = \"bricks\"\nsize = 0\n"), "size 0"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\npattern = \"bricks\"\nsize = 9\n"), "size 9"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\npattern = \"tiles\"\namount = 1.2\n"), "amount"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\ncontrast = 2.5\n"), "contrast"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\ncolour2 = [0, -1, 0]\n"), "colour2"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\ncolour3 = [0, 1.5, 0]\n"), "colour3"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nsize = 4\n"), "size on plain"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\npattern = \"stone\"\namount = 0.5\n"), "amount on stone"),
            (&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\npattern = \"marble\"\n"), "unknown pattern"),
        ] {
            assert!(Registry::parse(bad).is_err(), "{why}");
        }
    }

    #[test]
    fn a_row_may_name_its_seasons_looks() {
        let head = "[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"x\"\nhardness = 1\ncolour = [0.2, 0.4, 0.2]\n";
        let r = Registry::parse(&format!("{head}pattern = \"speckle\"\nstagger = 3.0\n[block.autumn]\ncolour = [0.6, 0.4, 0.2]\ncolour3 = [0.9, 0.1, 0.1]\namount = 0.9\n[block.winter]\ncontrast = 0.5\n")).unwrap();
        let d = r.get(1).unwrap();
        let (base, autumn, winter) = (d.tone(0), d.tone(2), d.tone(3));
        assert_eq!(d.stagger, 3.0);
        assert_eq!((base.colour, base.amount, base.contrast), ([0.2, 0.4, 0.2], 0.6, 1.0), "the row's own look is summer's");
        assert_eq!(d.tone(1), base, "a season it does not name is the base");
        // a season's colour brings its own darker part unless the season or the row names one
        assert_eq!((autumn.colour, autumn.colour2, autumn.colour3, autumn.amount), ([0.6, 0.4, 0.2], [0.33, 0.22, 0.11], [0.9, 0.1, 0.1], 0.9));
        assert_eq!(winter, Tone { contrast: 0.5, ..base });
        assert_eq!(r.get(0).unwrap().seasons, None);
        assert!(Registry::parse(&format!("{head}colour2 = [0.1, 0.1, 0.1]\n[block.spring]\ncolour = [0.5, 0.5, 0.5]\n")).unwrap().get(1).unwrap().tone(1).colour2 == [0.1, 0.1, 0.1], "the row's named part stays");
        for (bad, why) in [
            ("[block.autumn]\npattern = \"bricks\"\n", "a season names look fields only"),
            ("[block.autumn]\nsolid = false\n", "nothing the server reads"),
            ("[block.summer]\ncolour = [0.5, 0.5, 0.5]\n", "summer is the row itself"),
            ("[block.winter]\ncolour = [1.5, 0, 0]\n", "colour"),
            ("[block.winter]\ncolour2 = [0, -1, 0]\n", "colour2"),
            ("[block.winter]\namount = 0.5\n", "amount on plain"),
            ("[block.winter]\ncontrast = 3.0\n", "contrast"),
            ("stagger = 3.0\n", "a stagger without a season"),
            ("stagger = 11.0\n[block.winter]\ncontrast = 0.5\n", "stagger"),
            ("stagger = -1.0\n[block.winter]\ncontrast = 0.5\n", "stagger"),
        ] {
            assert!(Registry::parse(&format!("{head}{bad}")).is_err(), "{why}");
        }
        // the first rows with seasons; the evergreens keep one look
        for (n, has) in [("grass", true), ("broadleaf leaves", true), ("shrub", true), ("meadow grass", true), ("spruce leaves", false), ("jungle leaves", false), ("savanna grass", false), ("dirt", false)] {
            assert_eq!(BLOCKS.get(BLOCKS.id(n)).unwrap().seasons.is_some(), has, "{n}");
        }
    }

    #[test]
    fn a_row_may_name_a_model() {
        let r = Registry::parse("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"furnace\"\nhardness = 3\nmodel = \"furnace\"\n").unwrap();
        assert_eq!(r.get(1).unwrap().model.as_deref(), Some("furnace"));
        // ADR 0117: the torch: walked through, seen through, a warm light weaker than the lamp's, hangs on a floor or
        // wall, a flame, breaks into itself, stacks to 64; the crucible has its own model (ADR 0141) and is solid.
        let with: Vec<&str> = BLOCKS.placeable().filter(|d| d.model.is_some() && !d.decor && !(d.faces.is_some() && d.turn != 0)).map(|d| d.name.as_str()).collect();
        assert_eq!(with, ["torch", "coal torch", "workbench", "crucible", "chair", "table", "wooden door", "open wooden door", "wooden door top", "open wooden door top", "campfire", "chest", "bloomery", "bed", "potato sprout", "young potato", "grown potato", "ripe potato", "carrot sprout", "young carrot", "grown carrot", "ripe carrot", "dead crop", "bed foot", "bed head", "bed foot 1", "bed head 1", "bed foot 2", "bed head 2", "bed foot 3", "bed head 3", "ladder", "ladder 1", "ladder 2", "ladder 3", "electrolyser", "solar tracker", "electric flywheel", "electric lamp", "electric lamp lit", "copper cable", "water wheel", "water wheel 1", "wooden shaft", "wooden shaft 1", "crusher", "chute", "portable boiler", "portable boiler 1", "gearbox", "sawmill", "trip hammer", "wire drawer", "bellows", "blast furnace", "steel boiler interface", "safety valve", "steel boiler", "boiler valve", "pump", "flywheel", "flywheel 1", "clutch", "clutch 1", "open clutch", "open clutch 1", "upright shaft", "step gear", "step gear 1", "step gear 2", "step gear 3", "conveyor", "conveyor 1", "conveyor 2", "conveyor 3", "prospecting drill", "rail", "rail 1", "rail curve", "rail curve 1", "rail curve 2", "rail curve 3", "rail slope", "rail slope 1", "rail slope 2", "rail slope 3", "driven rail", "driven rail 1", "driven rail 2", "driven rail 3", "dynamo", "vacuum pump", "fibre bedroll", "spruce sapling", "broadleaf sapling", "jungle tree sapling", "acacia sapling", "birch sapling", "oak sapling", "pine sapling", "willow sapling", "palm sapling", "bamboo sapling", "rubber tree sapling", "copper pipe", "pressure tank", "fast conveyor", "belt tunnel", "belt tunnel out", "cut block", "blockcutter", "gauge", "boiler intake", "boiler inlet", "boiler inlet 1", "generator", "boiler generator", "bedroll foot", "bedroll head", "bedroll foot 1", "bedroll head 1", "bedroll foot 2", "bedroll head 2", "bedroll foot 3", "bedroll head 3", "thick cable", "bus bar", "electric lamp dim", "lagged pipe", "shaft outlet", "boiler outlet", "clear copper pipe", "lead-acid battery", "ore washer", "centrifuge", "arc furnace", "crystal puller", "chip fab", "compute box", "chemical reactor", "floodlight", "floodlight lit", "floodlight dim", "fridge", "electric oven", "switch", "switch off", "circuit breaker", "circuit breaker tripped", "electric heater", "screen", "screen lit", "electric furnace", "electric motor", "sorter", "sorter 1", "sorter 2", "sorter 3", "electric motor 1", "steam turbine", "boiler turbine", "mining drill", "electric motor upright", "lift", "lift lit", "gravity rail", "gravity rail 1", "gravity rail slope", "gravity rail slope 1", "gravity rail slope 2", "gravity rail slope 3", "gravimeter", "balloon", "star telescope", "nickel-iron battery", "weather station", "drill head", "well head", "air liquefier", "well head 1", "bare wire", "refined cable", "arc welder", "welded pressure tank", "lathe", "milling machine", "steel shaft", "steel shaft 1", "aluminium smelter interface", "aluminium smelter", "arc furnace interface", "radiator", "cooling tower interface", "cooling tower", "air filter", "chip fab body", "pump intake", "electric pump", "electric pump intake", "pole transformer", "wooden power pole", "steel power pole", "windmill bearing", "windmill hub", "charging bench", "oil derrick", "refinery column interface", "refinery column", "column section", "column tray", "wheat sprout", "young wheat", "grown wheat", "ripe wheat", "corn sprout", "young corn", "grown corn", "ripe corn", "turnip sprout", "young turnip", "grown turnip", "ripe turnip", "pumpkin sprout", "young pumpkin", "grown pumpkin", "ripe pumpkin", "assembler", "cockpit", "ship engine", "fuel tank", "ship window", "large ship engine interface", "large ship engine", "large ship engine frame", "large fuel tank interface", "large fuel tank", "large fuel tank wall", "ship life support", "airlock hatch", "open airlock hatch", "airlock hatch top", "open airlock hatch top", "fusion ship engine interface", "fusion ship engine", "fusion ship engine frame", "ship hull slope", "ship hull overhang", "ship hull edge", "ship hull corner", "dark ship hull edge", "landing leg", "landing foot", "ship nose", "large ship nose", "hydraulic press", "extruder", "machining centre", "autoclave", "industrial assembler", "cryocooler", "ball mill", "flotation cell", "induction furnace interface", "induction furnace", "rocket works interface", "rocket works", "regolith harvester", "helium extractor", "thorium reactor interface", "thorium reactor", "fusion reactor interface", "fusion reactor", "superconducting cable", "habitat air unit", "driver coil", "driver rail", "mass driver interface", "mass driver", "cargo catcher", "sabatier reactor interface", "sabatier reactor", "copilot seat", "launch gantry", "rectenna", "rocket engine", "rocket engine lit", "rocket stage", "rocket nose", "luna probe lander", "landed pod", "mission control", "landing pad", "shredder", "cargo loader", "cargo unloader", "solar furnace", "solar dish", "diesel generator", "steam plant interface", "steam plant", "uranium reactor interface", "uranium reactor", "battery rack", "grid transformer", "radioisotope generator", "quarry", "tunnel borer", "bucket elevator", "silo", "automatic switch", "automatic switch off", "electric rail", "station rail", "robot station", "supply chest", "request chest", "storage chest", "drone dock", "drone console", "player drone", "space elevator interface", "space elevator", "elevator desk", "elevator control desk", "pod pad", "magnet motor", "iridium mining drill", "machine works interface", "machine works", "fuel loader", "airship wheel", "balloon burner", "airship engine", "airship propeller", "side thruster", "height dial", "speed dial", "air dial", "horizon ball", "nav table", "hydrogen valve", "funnel", "funnel in", "rover charger", "copper chest", "iron chest", "steel chest", "folded landing leg", "folded iron ladder", "folded ladder", "stowed landing leg", "stowed landing foot", "stowed iron ladder", "stowed ladder", "sleeping pod", "sleeping pod foot", "sleeping pod head", "sleeping pod foot 1", "sleeping pod head 1", "sleeping pod foot 2", "sleeping pod head 2", "sleeping pod foot 3", "sleeping pod head 3", "garden bed", "isotope column", "ice borer", "flux mast", "vent turbine", "fuel works", "plastic works", "methane pump", "plume catcher", "geyser turbine", "ammonia radiator", "apple tree sapling", "cherry tree sapling", "orange tree sapling", "mango tree sapling", "banana plant sapling", "date palm sapling"]);
        // ADR 0213: the door and its open twin name each other; the open one is walked through and gives the door
        let get = |n: &str| BLOCKS.get(BLOCKS.id(n)).unwrap();
        let (door, open, top, open_top) = (get("wooden door"), get("open wooden door"), get("wooden door top"), get("open wooden door top"));
        assert_eq!((door.opens, open.opens, open.drops, door.drops), (Some(open.id), Some(door.id), Some(door.id), None));
        assert!(door.solid && !open.solid && top.solid && !open_top.solid);
        // ADR 0215: each has its top half over it, which drops the door and knows its lower half
        assert_eq!((door.above, open.above, top.below, open_top.below), (Some(top.id), Some(open_top.id), Some(door.id), Some(open.id)));
        assert_eq!((top.opens, open_top.opens, top.drops, open_top.drops), (Some(open_top.id), Some(top.id), Some(door.id), Some(door.id)));
        assert!(get("chair").seat && !door.seat && !get("chair").lie && get("bed").seat && get("bed").lie);
        // its swing is no dig: no break effect, no dig sound; a real dig of it still is one
        assert!(crate::edit::swings(door.id, open.id) && !crate::edit::breaks(door.id, open.id) && crate::edit::breaks(door.id, AIR));
        let pair = |a: &str, b: &str| format!("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"a\"\nhardness = 1\nopens = \"{a}\"\n[[block]]\nid = 2\nname = \"b\"\nhardness = 1\nopens = \"{b}\"\n");
        assert!(Registry::parse(&pair("b", "a")).is_ok());
        assert!(Registry::parse(&pair("b", "b")).is_err(), "b opens into itself, a gets no way back");
        assert!(Registry::parse(&pair("c", "a")).is_err(), "no block c");
        let open = get("open wooden door");
        assert!(open.hardness == door.hardness && open.tool == door.tool, "an open door digs as the shut one");
        // and its dig is a break (the effect, the sound), as is the campfire's (not solid, with a hardness)
        assert!(crate::edit::breaks(open.id, AIR) && crate::edit::breaks(BLOCKS.id("campfire"), AIR) && !crate::edit::breaks(BLOCKS.id("torch"), AIR));
        assert!(Registry::parse(&pair("b", "a").replacen("hardness = 1
opens = \"a\"", "hardness = 2
opens = \"a\"", 1)).is_err(), "twins dig alike");
        assert!(BLOCKS.get(BLOCKS.id("crucible")).is_some_and(|d| d.solid && d.model.as_deref() == Some("crucible")));
        let (t, lamp) = (BLOCKS.get(BLOCKS.id("torch")).unwrap(), BLOCKS.get(BLOCKS.id("lamp")).unwrap());
        assert_eq!(t.model.as_deref(), Some("torch"));
        assert!(!t.solid && t.see == See::Cutout && t.hangs && t.flame && t.loose && t.stack == 64);
        assert!(t.light.iter().zip(lamp.light).all(|(a, b)| *a > 0.0 && *a < b) && t.light[0] > t.light[2] * 2.0, "warm, weaker than the lamp: {:?}", t.light);
        assert!(!lamp.flame && !lamp.hangs);
        // the coal torch (bug 2026-11-30_20-32-19): a torch, a bit brighter, still under the lamp
        let coal = BLOCKS.get(BLOCKS.id("coal torch")).unwrap();
        assert!(!coal.solid && coal.hangs && coal.flame && coal.loose && coal.model.as_deref() == Some("coal torch"));
        assert!(coal.light.iter().zip(t.light).zip(lamp.light).all(|((c, t), l)| *c > t && *c < l), "{:?}", coal.light);
        assert!(Registry::parse("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nhangs = true\n").is_err(), "a solid block never hangs");
    }

    /// Draft ADR crafting-grid: the workbench is the one block with a window, an axe's, loose so hands take it back;
    /// a window of another name, or on a block that is not solid or falls, is refused with the row's name.
    #[test]
    fn the_workbench_opens_its_window_and_other_windows_are_refused() {
        let with: Vec<(&str, &str)> = BLOCKS.placeable().filter_map(|d| Some((d.name.as_str(), d.window.as_deref()?))).collect();
        assert_eq!(with, [("workbench", "workbench"), ("campfire", "crucible"), ("chest", "chest"), ("bloomery", "crucible"), ("electrolyser", "crucible"), ("crusher", "crucible"), ("portable boiler", "crucible"), ("portable boiler 1", "crucible"), ("sawmill", "crucible"), ("trip hammer", "crucible"), ("wire drawer", "crucible"), ("blast furnace", "crucible"), ("steel boiler", "crucible"), ("steel boiler 1", "crucible"), ("prospecting drill", "drill"), ("vacuum pump", "crucible"), ("blockcutter", "cutter"), ("steel boiler 2", "crucible"), ("steel boiler 3", "crucible"), ("ore washer", "crucible"), ("centrifuge", "crucible"), ("arc furnace", "crucible"), ("crystal puller", "crucible"), ("chip fab", "crucible"), ("chemical reactor", "crucible"), ("fridge", "chest"), ("electric oven", "crucible"), ("screen", "screen"), ("screen lit", "screen"), ("electric furnace", "crucible"), ("screen 1", "screen"), ("screen 2", "screen"), ("screen 3", "screen"), ("screen lit 1", "screen"), ("screen lit 2", "screen"), ("screen lit 3", "screen"), ("star telescope", "telescope"), ("weather station", "screen"), ("drill head", "screen"), ("well head", "screen"), ("air liquefier", "screen"), ("well head 1", "screen"), ("arc welder", "crucible"), ("lathe", "crucible"), ("milling machine", "crucible"), ("aluminium smelter", "crucible"), ("aluminium smelter 1", "crucible"), ("aluminium smelter 2", "crucible"), ("aluminium smelter 3", "crucible"), ("arc furnace 1", "crucible"), ("arc furnace 2", "crucible"), ("arc furnace 3", "crucible"), ("chip fab 1", "crucible"), ("chip fab 2", "crucible"), ("chip fab 3", "crucible"), ("charging bench", "chest"), ("oil derrick", "screen"), ("refinery column", "crucible"), ("refinery column 1", "crucible"), ("refinery column 2", "crucible"), ("refinery column 3", "crucible"), ("assembler", "crucible"), ("ship life support", "chest"), ("hydraulic press", "crucible"), ("extruder", "crucible"), ("machining centre", "crucible"), ("autoclave", "crucible"), ("industrial assembler", "crucible"), ("cryocooler", "crucible"), ("ball mill", "crucible"), ("flotation cell", "crucible"), ("induction furnace", "crucible"), ("induction furnace 1", "crucible"), ("induction furnace 2", "crucible"), ("induction furnace 3", "crucible"), ("rocket works", "crucible"), ("rocket works 1", "crucible"), ("rocket works 2", "crucible"), ("rocket works 3", "crucible"), ("helium extractor", "crucible"), ("thorium reactor", "crucible"), ("thorium reactor 1", "crucible"), ("thorium reactor 2", "crucible"), ("thorium reactor 3", "crucible"), ("fusion reactor", "crucible"), ("fusion reactor 1", "crucible"), ("fusion reactor 2", "crucible"), ("fusion reactor 3", "crucible"), ("habitat air unit", "chest"), ("mass driver", "chest"), ("mass driver 1", "chest"), ("mass driver 2", "chest"), ("mass driver 3", "chest"), ("cargo catcher", "chest"), ("sabatier reactor", "crucible"), ("sabatier reactor 1", "crucible"), ("sabatier reactor 2", "crucible"), ("sabatier reactor 3", "crucible"), ("launch gantry", "chest"), ("landed pod", "chest"), ("mission control", "screen"), ("mission control 1", "screen"), ("mission control 2", "screen"), ("mission control 3", "screen"), ("landing pad", "chest"), ("cargo loader", "chest"), ("cargo unloader", "chest"), ("solar furnace", "crucible"), ("diesel generator", "crucible"), ("diesel generator 1", "crucible"), ("diesel generator 2", "crucible"), ("diesel generator 3", "crucible"), ("steam plant", "crucible"), ("steam plant 1", "crucible"), ("steam plant 2", "crucible"), ("steam plant 3", "crucible"), ("uranium reactor", "crucible"), ("uranium reactor 1", "crucible"), ("uranium reactor 2", "crucible"), ("uranium reactor 3", "crucible"), ("bucket elevator", "chest"), ("robot station", "chest"), ("supply chest", "chest"), ("request chest", "chest"), ("storage chest", "chest"), ("drone console", "drone"), ("drone console 1", "drone"), ("drone console 2", "drone"), ("drone console 3", "drone"), ("space elevator", "chest"), ("space elevator 1", "chest"), ("space elevator 2", "chest"), ("space elevator 3", "chest"), ("elevator control desk", "screen"), ("elevator cabin door", "screen"), ("pod pad", "chest"), ("machine works", "crucible"), ("machine works 1", "crucible"), ("machine works 2", "crucible"), ("machine works 3", "crucible"), ("fuel loader", "chest"), ("balloon burner", "chest"), ("airship engine", "chest"), ("nav table", "map"), ("hydrogen valve", "chest"), ("copper chest", "chest"), ("iron chest", "chest"), ("steel chest", "chest"), ("isotope column", "crucible"), ("fuel works", "crucible"), ("plastic works", "crucible"), ("methane pump", "crucible"), ("plume catcher", "crucible")]);
        let b = BLOCKS.get(BLOCKS.id("workbench")).unwrap();
        assert!(b.solid && b.loose && !b.falls && b.tool.as_deref() == Some("axe") && !crate::items::hard_rock(b));
        // the crucible (ADR 0141; placed, no window since ADR 0324): loose, so hands take it back; no knapping on it
        let c = BLOCKS.get(BLOCKS.id("crucible")).unwrap();
        assert!(c.solid && c.loose && !c.falls && !crate::items::hard_rock(c));
        let row = |more: &str| Registry::parse(&format!("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"x\"\nhardness = 1\n{more}"));
        assert!(row("window = \"workbench\"\n").is_ok() && row("window = \"crucible\"\n").is_ok());
        // not solid it takes a hardness (the campfire, walked into: bugs/2026-11-30_19-47-34)
        assert!(row("window = \"crucible\"\nsolid = false\n").is_ok() && BLOCKS.get(BLOCKS.id("campfire")).is_some_and(|d| !d.solid && d.hardness > 0.0));
        assert!(Registry::parse("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n[[block]]\nid = 1\nname = \"x\"\nsolid = false\nwindow = \"workbench\"\n").is_err());
        for bad in ["window = \"kiln\"\n", "window = \"workbench\"\nfalls = true\n"] {
            assert!(row(bad).err().is_some_and(|e| e.contains("block 'x'") && e.contains("window")), "{bad}");
        }
    }

    #[test]
    fn every_pattern_with_parts_parses_with_the_pages_defaults() {
        // the defaults are tools/review/workbench.html `PATTERNS[..].def`, `darker` and `lighter`
        let mut text = String::from("[[block]]\nid = 0\nname = \"air\"\nsolid = false\n");
        let all = [
            ("pebbles", 1, 0.5),
            ("speckle", 5, 0.6),
            ("frame", 2, 0.8),
            ("weave", 4, 0.35),
            ("planks", 4, 0.5),
            ("tiles", 8, 0.3),
            ("bricks", 4, 0.5),
            ("rings", 2, 0.5),
        ];
        for (i, (p, _, _)) in all.iter().enumerate() {
            text += &format!("[[block]]\nid = {}\nname = \"{p}\"\nhardness = 1\npattern = \"{p}\"\ncolour = [0.6, 0.4, 0.8]\n", i + 1);
        }
        text += "[[block]]\nid = 20\nname = \"set\"\nhardness = 1\npattern = \"bricks\"\ncolour2 = [0.1, 0.2, 0.3]\ncolour3 = [0.9, 0.8, 0.7]\nsize = 8\namount = 1.0\ncontrast = 0.0\nside = \"rings\"\n";
        let r = Registry::parse(&text).unwrap();
        for (i, (p, size, amount)) in all.iter().enumerate() {
            let d = r.get(i as u16 + 1).unwrap();
            assert_eq!((d.pattern as u8, d.size, d.amount, d.contrast), (i as u8 + 3, *size, *amount, 1.0), "{p}");
            assert_eq!(d.colour2, [0.33, 0.22, 0.44], "{p}: darker");
            assert_eq!(d.colour3, [0.95, 0.7, 1.0], "{p}: lighter");
        }
        let d = r.get(20).unwrap();
        assert_eq!((d.colour2, d.colour3, d.size, d.amount, d.contrast), ([0.1, 0.2, 0.3], [0.9, 0.8, 0.7], 8, 1.0, 0.0));
        assert_eq!(d.side, r.id("rings"), "any block may take another's look on its sides");
    }

    /// Ids run to 4095 (12 bits, mesh.rs `id_bits`): rows, rubble and side blocks up there load; 4096 is refused by
    /// name. Joining blocks are neither cutout nor bedded (bits 24-27).
    #[test]
    fn ids_up_to_4095_load_and_4096_is_refused() {
        let air = "[[block]]\nid = 0\nname = \"air\"\nsolid = false\n";
        let r = Registry::parse(&format!("{air}[[block]]\nid = 300\nname = \"high\"\nhardness = 1\nside = \"top\"\nrubble = 4000\n[[block]]\nid = 4095\nname = \"top\"\nhardness = 1\n")).unwrap();
        let (high, top) = (r.get(300).unwrap(), r.get(4095).unwrap());
        assert_eq!((high.name.as_str(), high.side, high.rubble, top.name.as_str()), ("high", 4095, Some(4000), "top"));
        assert_eq!(r.get(4000).map(|d| (d.name.as_str(), d.rubble_of)), Some(("high rubble", Some(300))));
        assert_eq!(r.id("top"), 4095);
        let e = Registry::parse(&format!("{air}[[block]]\nid = 4096\nname = \"past\"\nhardness = 1\n")).err().unwrap();
        assert!(e.contains("'past'") && e.contains("over 4095"), "{e}");
        let e = Registry::parse(&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nrubble = 4096\n")).err().unwrap();
        assert!(e.contains("'x'") && e.contains("over 4095"), "{e}");
        let joins = |extra: &str| Registry::parse(&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\njoins = true\n{extra}"));
        assert!(joins("rim = 6\n").is_ok() && joins("rim = 0\n").is_err() && joins("rim = 9\n").is_err());
        assert!(Registry::parse(&format!("{air}[[block]]\nid = 1\nname = \"x\"\nhardness = 1\nrim = 6\n")).is_err(), "a rim on a block that does not join");
        assert!(joins("").is_ok() && joins("see = \"cutout\"\n").is_err() && joins("falls = true\n").is_err() && joins("rubble = 2\nbedding = 2\n").is_err());
    }
}
