//! Server: what the overlays a player chose show of the cables, shafts, pipes and belts near them ([draft], `engine::overlay`). Worked out once a second
//! for who has one on, and nothing for anyone else; only what changed is sent.
use super::*;
use engine::overlay::{self, Layer, Line, Mark, Tone, Told, LAYERS, MOST, REACH};
use engine::world::FxMap;

/// Ticks at least between two answers to a player who switches overlays on and off.
const ANSWER: u64 = 5;

/// What a client has on, and the marks it was last told.
#[derive(Default)]
pub(super) struct Shown {
    bits: u8,
    /// Switched since: told anew without waiting for the second.
    due: bool,
    at: u64,
    marks: FxMap<(Layer, Block), Mark>,
    line: Option<Line>,
}

impl Shown {
    fn on(&self, l: Layer) -> bool {
        self.bits & l.bit() != 0
    }
}

/// The first item of a belt's two lanes, by which one that moved is told from one that stands.
pub(super) type Heads = [Option<u32>; 2];

impl Server {
    /// Client i chose what it sees (`ToServer::Overlays`).
    pub(super) fn choose_overlays(&mut self, i: usize, bits: u8) {
        let c = &mut self.clients[i].shown;
        c.bits = LAYERS.iter().filter(|l| l.asked()).fold(0, |a, l| a | (bits & l.bit()));
        c.due = c.bits != 0;
        // (the client forgets what it switched off itself)
        let on = c.bits;
        c.marks.retain(|k, _| k.0.bit() & on != 0);
        c.line = c.line.filter(|_| on & Layer::Power.bit() != 0);
    }

    /// Every tick: who has an overlay on is told what changed, once a second. After `power`, the pipes and the belts, whose last step it reads.
    pub(super) fn overlays(&mut self) {
        let hz = TICK_HZ as u64;
        if self.clients.iter().all(|c| c.shown.bits == 0) {
            self.belt_heads.clear();
            return;
        }
        let now = self.tick;
        let told = |c: &Client| c.shown.bits != 0 && (now.is_multiple_of(hz) || c.shown.due && now >= c.shown.at + ANSWER);
        // (which belts stand: where their first items were a tick ago; a full belt looks the same a second apart)
        if self.clients.iter().any(|c| c.shown.on(Layer::Belts) && (c.shown.due || (now + 1).is_multiple_of(hz))) {
            let heads = self.heads();
            if self.clients.iter().any(told) {
                self.tell_overlays(told);
            }
            self.belt_heads = heads;
        } else if self.clients.iter().any(told) {
            self.tell_overlays(told);
        }
    }

    /// Where the first items are of every belt near a player who watches belts.
    fn heads(&self) -> FxMap<Block, Heads> {
        let eyes: Vec<_> = self.clients.iter().filter(|c| c.shown.on(Layer::Belts)).map(|c| Eye::new(&self.world, c)).collect();
        (self.world.belts.cells.iter())
            .filter(|(b, _)| eyes.iter().any(|e| e.far(&self.world, **b).is_some()))
            .map(|(b, l)| (*b, head(l)))
            .collect()
    }

    fn tell_overlays(&mut self, told: impl Fn(&Client) -> bool) {
        for i in 0..self.clients.len() {
            if !told(&self.clients[i]) {
                continue;
            }
            let c = &self.clients[i];
            let eye = Eye::new(&self.world, c);
            let far = |b: Block| eye.far(&self.world, b);
            let mut all: Vec<(f64, (Layer, Block), Mark)> = Vec::new();
            for l in LAYERS.into_iter().filter(|l| c.shown.on(*l)) {
                let mut put = |d: f64, b: Block, m: Mark| all.push((d, (l, b), m));
                match l {
                    Layer::Power => self.power_marks(&far, &mut put),
                    Layer::Shafts => self.shaft_marks(&far, &mut put),
                    Layer::Pipes => self.pipe_marks(&far, &mut put),
                    Layer::Belts => self.belt_marks(&far, &mut put),
                    Layer::Machines | Layer::Gases | Layer::Heat => {}
                }
            }
            if all.len() > MOST {
                all.select_nth_unstable_by(MOST, |a, b| a.0.total_cmp(&b.0));
                all.truncate(MOST);
            }
            let line = c.look.filter(|_| c.shown.on(Layer::Power)).and_then(|b| self.power_line(b));
            let now: FxMap<(Layer, Block), Mark> = all.into_iter().map(|a| (a.1, a.2)).collect();
            let c = &mut self.clients[i];
            let was = std::mem::replace(&mut c.shown.marks, now);
            let now = &c.shown.marks;
            let gone = was.keys().filter(|k| !now.contains_key(k)).map(|k| (k.0, k.1, None));
            let marks: Vec<_> = gone.chain(now.iter().filter(|(k, m)| was.get(k) != Some(m)).map(|(k, m)| (k.0, k.1, Some(*m)))).collect();
            (c.shown.due, c.shown.at) = (false, self.tick);
            if !marks.is_empty() || line != c.shown.line {
                c.shown.line = line;
                c.link.send(ToClient::Overlay(Told { marks, line }));
            }
        }
    }

    fn shaft_marks(&self, far: &dyn Fn(Block) -> Option<f64>, put: &mut dyn FnMut(f64, Block, Mark)) {
        use engine::shaft::{Kind, LEVELS, SHAFTS};
        for k in self.shafts.cells() {
            let b = unkey(k);
            let Some(d) = far(b) else { continue };
            let turns = self.world.turning.get(&b).copied().unwrap_or(0) as f64 / LEVELS as f64;
            let mark = match SHAFTS.of(self.world.block(b)).map(|p| p.kind) {
                None => continue,
                Some(Kind::Wheel { .. } | Kind::Engine { .. }) if self.shafts.put.get(&k).is_some_and(|w| *w > 0.0) => Mark::new(Tone::Gives, turns),
                _ if turns == 0.0 => Mark::new(Tone::Idle, 0.0),
                // (a machine on the line, at its share of its full rate)
                Some(Kind::Load { .. }) => overlay::user(self.shafts.drive(k) as f64),
                _ => Mark::new(Tone::Good, turns),
            };
            put(d, b, mark);
        }
    }

    fn pipe_marks(&self, far: &dyn Fn(Block) -> Option<f64>, put: &mut dyn FnMut(f64, Block, Mark)) {
        use engine::pipes::{burst, is_cell};
        for (k, &m) in &self.pipes.cells {
            let b = unkey(*k);
            let Some(d) = far(b) else { continue };
            let mark = match self.pipes.told.get(k) {
                Some(&(fill, _, steam, _, _, kind)) => {
                    let press = if is_cell(m) { steam as f64 / burst(m) as f64 } else { 0.0 };
                    if press >= overlay::TIGHT {
                        Mark::new(Tone::Bad, press)
                    } else if steam > 0 && fill < 50 {
                        Mark::new(Tone::Steam, press.max(0.01))
                    } else {
                        Mark::new(if fill > 0 { Tone::Holds(kind) } else { Tone::Idle }, fill as f64 / 100.0)
                    }
                }
                None => Mark::new(Tone::Idle, 0.0),
            };
            put(d, b, mark);
        }
    }

    fn belt_marks(&self, far: &dyn Fn(Block) -> Option<f64>, put: &mut dyn FnMut(f64, Block, Mark)) {
        for (k, &m) in &self.elec.machines {
            if engine::belt::runs(m).is_none() {
                continue;
            }
            let b = unkey(*k);
            let Some(d) = far(b) else { continue };
            let lanes = self.world.belts.cells.get(&b).map(head).unwrap_or_default();
            let runs = self.world.turning.get(&b).is_some_and(|l| *l > 0);
            let was = self.belt_heads.get(&b).copied().unwrap_or_default();
            let stands = lanes.iter().zip(&was).all(|(l, w)| l.is_none() || l == w);
            let mark = if self.told_to_wait(*k) {
                Mark::new(Tone::Care, 1.0)
            } else if !runs {
                Mark::new(Tone::Bad, 0.0)
            } else if lanes == [None; 2] {
                Mark::new(Tone::Idle, 0.0)
            } else {
                Mark::new(if stands { Tone::Care } else { Tone::Good }, 1.0)
            };
            put(d, b, mark);
        }
    }
}

fn head(lanes: &[Vec<engine::belt::Item>; 2]) -> Heads {
    [0, 1].map(|l| lanes[l].first().map(|i| i.s.to_bits()))
}

/// Where a player's overlays are seen from: the block it stands in, to leave out most of a world by the grid alone.
struct Eye {
    pos: glam::DVec3,
    at: Block,
}

impl Eye {
    fn new(w: &World, c: &Client) -> Eye {
        // (a camera drone's pilot sees through it)
        let pos = c.stands().last().unwrap_or(c.phys.pos);
        Eye { pos, at: w.block_at(pos) }
    }

    /// How far `b` is, None past `REACH`.
    fn far(&self, w: &World, b: Block) -> Option<f64> {
        // (blocks are about a metre, never under half of one; one on another face is measured)
        if b.body != self.at.body || b.face == self.at.face && (b.pos - self.at.pos).abs().max_element() > 2 * REACH as i32 {
            return None;
        }
        let d = w.block_centre(b).distance(self.pos);
        (d <= REACH).then_some(d)
    }
}
