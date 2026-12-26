//! Simple signals ([draft]; the developer, 2026-12-24: "a machine or belt stops when a chest is full, or a rocket leaves when its cargo is
//! complete"): what an automatic switch is set to. It hangs on a holder and stops what it is linked to while that is full, or lets it run only
//! then; no wire, no logic to write. The server keeps the settings under the switch's cell as a sign's text is kept (`signs`): among the chests',
//! in stacks that are no things (`is_mark`), so a save, a ship's list of chests and a plan carry them with no format of their own.
use crate::blocks::BLOCKS;
use crate::items::{Slot, Stack, CHEST_SLOTS};
use glam::IVec3;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// Kinds of thing a switch counts at most, and stacks of each: a pod's cargo and some.
pub const GOODS: usize = 6;
pub const MOST: u16 = 16;
/// Links of one switch at most, and how far off along each axis, m: a belt stopped stops all behind it, so a few do.
pub const LINKS: usize = 2 * (CHEST_SLOTS - LINKS_AT);
pub const FAR: i32 = 64;

/// The payload of a counted kind, its low byte how many stacks: no real stack's. Its item is the thing itself, one of it (a load splits what is
/// more than a stack), so a save names it as it names every item.
const COUNTED: u64 = 0x5167_6E61_6C00_0000;
/// The top 16 bits of the switch's own marks; under them the way it works, or two links of 24 bits.
const WAY: u64 = 0x5157;
const LINK: u64 = 0x514C;
const MODE_AT: usize = GOODS;
const LINKS_AT: usize = GOODS + 1;

/// The switch upright, and closed (what a mark is a stack of).
static SWITCH: LazyLock<(u16, u16)> = LazyLock::new(|| (BLOCKS.id("automatic switch"), BLOCKS.id("automatic switch off")));

/// Whether block `m` is an automatic switch, and if so whether it is closed: what it is linked to runs.
pub fn of(m: u16) -> Option<bool> {
    let up = BLOCKS.get(m)?.upright();
    if up == SWITCH.0 { Some(true) } else if up == SWITCH.1 { Some(false) } else { None }
}

/// How many stacks of its item the mark `s` counts.
fn counted(s: &Stack) -> Option<u16> {
    (s.payload & !0xFF == COUNTED).then_some((s.payload & 0xFF) as u16)
}

/// Whether a stack is one of a switch's settings, no thing to have.
pub fn is_mark(s: &Stack) -> bool {
    counted(s).is_some() || s.item == SWITCH.0 && matches!(s.payload >> 48, WAY | LINK)
}

/// What a switch is set to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    /// It lets what it is linked to run only once its holder is full, until that is empty; else it stops it then, until half is gone.
    pub starts: bool,
    /// The things it counts and how many stacks of each; none: all the holder has room for.
    pub goods: Vec<(u16, u16)>,
    /// Steps from the switch to what it is linked to.
    pub links: Vec<IVec3>,
}

fn pack(o: IVec3) -> u64 {
    // (never 0: a step to itself is no link)
    o.to_array().iter().fold(0, |v, c| v << 8 | (c + 128) as u64)
}

fn unpack(v: u64) -> Option<IVec3> {
    let c = |k: u32| ((v >> k) & 0xFF) as i32 - 128;
    (v & 0xFF_FFFF != 0).then(|| IVec3::new(c(16), c(8), c(0))).filter(|o| reaches(*o))
}

/// Whether a switch can be linked to what stands `o` from it.
pub fn reaches(o: IVec3) -> bool {
    // (not by `abs`, which leaves the lowest number of all as it is)
    o != IVec3::ZERO && o.to_array().iter().all(|c| (-FAR..=FAR).contains(c))
}

impl Signal {
    /// What the slots under a switch say. A real stack among them is a setting of before there were links: that many stacks of it.
    pub fn read(slots: &[Slot]) -> Signal {
        let mut s = Signal::default();
        for st in slots.iter().flatten() {
            if let Some(n) = counted(st).or((!is_mark(st)).then_some(st.n)) {
                s.count(st.item, n);
            } else if st.payload >> 48 == WAY {
                s.starts = st.payload & 1 == 1;
            } else {
                for o in [st.payload, st.payload >> 24].into_iter().filter_map(unpack) {
                    s.link(o);
                }
            }
        }
        s
    }

    /// The slots that say it: a chest's number of them, for a save holds no other list.
    pub fn slots(&self) -> Vec<Slot> {
        let mut out: Vec<Slot> = vec![None; CHEST_SLOTS];
        let own = |payload| Some(Stack { item: SWITCH.0, n: 1, payload });
        for (k, &(item, n)) in self.goods.iter().take(GOODS).enumerate() {
            out[k] = Some(Stack { item, n: 1, payload: COUNTED | n as u64 });
        }
        if self.starts {
            out[MODE_AT] = own(WAY << 48 | 1);
        }
        for (k, two) in self.links.chunks(2).take(LINKS / 2).enumerate() {
            out[LINKS_AT + k] = own(two.iter().enumerate().fold(LINK << 48, |v, (i, o)| v | pack(*o) << (24 * i)));
        }
        out
    }

    /// Whether it can be a switch's: one from elsewhere (a blueprint) is trusted with nothing.
    pub fn sound(&self) -> bool {
        self.goods.len() <= GOODS && self.goods.iter().all(|g| crate::items::ITEMS.known(g.0) && (1..=MOST).contains(&g.1)) && self.links.len() <= LINKS && self.links.iter().all(|o| *o != IVec3::ZERO && reaches(*o))
    }

    pub fn is_default(&self) -> bool {
        *self == Signal::default()
    }

    /// `n` stacks of `item` counted; 0: not any more. False with no room for another kind.
    pub fn count(&mut self, item: u16, n: u16) -> bool {
        let n = n.min(MOST);
        match self.goods.iter().position(|g| g.0 == item) {
            Some(k) if n == 0 => drop(self.goods.remove(k)),
            Some(k) => self.goods[k].1 = n,
            None if n == 0 => {}
            None if self.goods.len() < GOODS => self.goods.push((item, n)),
            None => return false,
        }
        true
    }

    /// The link to what stands `o` from it made. False: too far, or no room for another.
    pub fn link(&mut self, o: IVec3) -> bool {
        if self.links.contains(&o) {
            return true;
        }
        let fits = reaches(o) && self.links.len() < LINKS;
        if fits {
            self.links.push(o);
        }
        fits
    }

    /// Whether what it is linked to runs now, with `full` the share of what it waits for that is there and `on` whether it ran: it stops at all of
    /// it and starts again at half; one that starts then stops when nothing is left.
    pub fn runs(&self, full: f64, on: bool) -> bool {
        match (self.starts, on) {
            (false, true) => full < 1.0,
            (false, false) => full <= 0.5,
            (true, true) => full > 0.0,
            (true, false) => full >= 1.0,
        }
    }

    /// The same with every link's step put through `to` (a plan or a ship turned): one that then lies too far is let go.
    pub fn mapped(&self, to: impl Fn(IVec3) -> IVec3) -> Signal {
        Signal { links: self.links.iter().map(|o| to(*o)).filter(|o| reaches(*o)).collect(), ..self.clone() }
    }
}

/// `slots` as they are kept under a block, for the block turned or mirrored by `to`: a switch's links go with it, any other block's slots stay.
pub fn mapped(slots: &[Slot], to: impl Fn(IVec3) -> IVec3) -> Vec<Slot> {
    if slots.iter().flatten().any(is_mark) { Signal::read(slots).mapped(to).slots() } else { slots.to_vec() }
}

/// `slots` with only the links whose steps `inside` keeps: what a copied piece of a factory takes along.
pub fn kept(slots: &[Slot], inside: impl Fn(IVec3) -> bool) -> Vec<Slot> {
    if !slots.iter().flatten().any(is_mark) {
        return slots.to_vec();
    }
    let mut s = Signal::read(slots);
    s.links.retain(|o| inside(*o));
    s.slots()
}

/// The cells told to wait where no switch is turned over by the server (aboard a ship under way): of every switch in `cells` (its cell, block and
/// slots) the links, when `full` (the share there of what it waits for, by its cell, block and settings; None: it watches nothing) says so.
pub fn held<'a>(cells: impl Iterator<Item = (IVec3, u16, &'a [Slot])>, full: impl Fn(IVec3, u16, &Signal) -> Option<f64>) -> std::collections::HashSet<IVec3> {
    let mut out = std::collections::HashSet::new();
    for (c, m, slots) in cells {
        let Some(on) = of(m) else { continue };
        let s = Signal::read(slots);
        if !s.links.is_empty() && full(c, m, &s).is_some_and(|f| !s.runs(f, on)) {
            out.extend(s.links.iter().map(|o| c + *o));
        }
    }
    out
}

/// Whether block `m` can be linked: what runs by wire or shaft, belts and funnels, and a launch gantry. Not a fire
/// (it burns on), not what makes power, no lamp and no lift.
pub fn stops(m: u16) -> bool {
    use crate::power::{Kind, MACHINES};
    let Some(d) = BLOCKS.get(m) else { return false };
    if crate::belt::runs(m).is_some() || crate::belt::funnel(m).is_some() || matches!(d.name.as_str(), "launch gantry" | "chute") {
        return true;
    }
    if crate::phys::is_lift(m) || matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Dynamo { .. } | Kind::Store { .. } | Kind::Wire { .. } | Kind::Panel { .. })) || matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Use { lit, .. }) if !lit.is_empty()) {
        return false;
    }
    let shaft = crate::shaft::SHAFTS.of(m).is_some_and(|p| matches!(p.kind, crate::shaft::Kind::Load { .. }));
    shaft || matches!(MACHINES.of(m).map(|r| r.kind), Some(Kind::Use { .. }))
}

/// What the server last told of the switch whose page is open ([`crate::net::ToClient::Signal`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub at: crate::world::Block,
    /// What it hangs on, upright; 0: nothing it can watch.
    pub on: u16,
    pub set: Signal,
    /// The share of what it waits for that is there, and whether what it is linked to runs.
    pub full: f32,
    pub runs: bool,
    /// The kinds of thing in what it hangs on, to pick from.
    pub has: Vec<u16>,
    /// The player used it just now: its page opens.
    pub opens: bool,
}

/// What a player asks of a switch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    Starts(bool),
    /// So many stacks of an item counted; 0: no longer.
    Count(u16, u16),
    /// The machine there linked, or let go if it was.
    Link(crate::world::Block),
    Unlink,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::ITEMS;

    fn a_signal() -> Signal {
        let id = |n: &str| ITEMS.named(n).unwrap();
        let mut s = Signal { starts: true, ..Signal::default() };
        assert!(s.count(id("iron plate"), 3) && s.count(id("copper plate"), 1));
        for k in 0..LINKS as i32 {
            assert!(s.link(IVec3::new(FAR - k, -FAR + k, k - 5)));
        }
        s
    }

    #[test]
    fn the_settings_come_back_from_their_slots_and_are_no_things() {
        let mut s = a_signal();
        assert!(!s.link(IVec3::new(1, 1, 1)), "no room for one more");
        let slots = s.slots();
        assert_eq!((slots.len(), Signal::read(&slots)), (CHEST_SLOTS, s.clone()));
        assert!(slots.iter().flatten().all(|st| st.n == 1 && is_mark(st) && crate::signs::is_text(st)));
        // (what a client may send: no link too far off, nor by the number whose absolute value is itself)
        for bad in [IVec3::new(i32::MIN, 0, 0), IVec3::new(0, FAR + 1, 0), IVec3::ZERO] {
            assert!(s.sound() && !Signal { links: vec![bad], ..s.clone() }.sound(), "{bad}");
        }
        // an odd number of links too, and none at all
        s.links.truncate(3);
        assert_eq!(Signal::read(&s.slots()), s);
        assert!(Signal::default().slots().iter().all(Option::is_none) && Signal::read(&[]).is_default());
        // real things are none of it, a switch lying in a chest neither; a real one under a switch is an older setting
        let real = Stack::new(ITEMS.named("iron plate").unwrap(), 2);
        assert!(!is_mark(&real) && !is_mark(&Stack::new(SWITCH.0, 1)));
        assert_eq!(Signal::read(&[Some(real)]).goods, [(real.item, 2)]);
    }

    #[test]
    fn a_link_reaches_so_far_and_not_to_itself() {
        let mut s = Signal::default();
        assert!(!s.link(IVec3::ZERO) && !s.link(IVec3::new(FAR + 1, 0, 0)));
        for o in [IVec3::new(FAR, -FAR, FAR), IVec3::new(-1, 0, 0), IVec3::new(0, 0, -FAR)] {
            assert!(s.link(o));
            assert_eq!(unpack(pack(o)), Some(o));
        }
    }

    #[test]
    fn a_turned_plan_turns_its_links_and_four_quarters_are_none() {
        let s = a_signal();
        let quarter = |v: &[Slot]| mapped(v, |o| crate::robots::turned_step(o, 1));
        let once = quarter(&s.slots());
        assert_eq!(Signal::read(&once).links[0], crate::robots::turned_step(s.links[0], 1));
        assert_eq!(quarter(&quarter(&quarter(&once))), s.slots());
        assert_eq!(Signal::read(&kept(&once, |o| o == Signal::read(&once).links[4])).links.len(), 1);
        let chest = [Some(Stack::new(ITEMS.named("iron plate").unwrap(), 2))];
        assert_eq!((mapped(&chest, |o| o * 2), kept(&chest, |_| false)), (chest.to_vec(), chest.to_vec()));
    }

    #[test]
    fn it_stops_at_full_until_half_and_starts_at_full_until_empty() {
        let stop = Signal::default();
        assert_eq!([(0.9, true), (1.0, true), (0.6, false), (0.5, false)].map(|(f, on)| stop.runs(f, on)), [true, false, false, true]);
        let start = Signal { starts: true, ..Signal::default() };
        assert_eq!([(0.9, false), (1.0, false), (0.1, true), (0.0, true)].map(|(f, on)| start.runs(f, on)), [false, true, true, false]);
    }

    #[test]
    fn a_list_of_switches_says_what_waits() {
        let mut s = Signal::default();
        s.link(IVec3::new(2, 0, 0));
        let (slots, on, at) = (s.slots(), BLOCKS.id("automatic switch"), IVec3::new(5, 5, 5));
        let list = |m, f| held([(at, m, &slots[..])].into_iter(), move |_, _, _| f);
        assert_eq!(list(on, Some(1.0)).into_iter().collect::<Vec<_>>(), [IVec3::new(7, 5, 5)]);
        assert!(list(on, Some(0.9)).is_empty() && list(on, None).is_empty() && list(BLOCKS.id("chest"), Some(1.0)).is_empty());
    }

    #[test]
    fn what_works_can_be_linked_and_what_only_stands_cannot() {
        for n in ["conveyor", "conveyor 2", "sorter 1", "funnel", "chute", "assembler", "electric furnace", "crusher", "mining drill", "launch gantry", "electric motor", "mass driver", "shredder"] {
            assert!(stops(BLOCKS.id(n)), "{n}");
        }
        for n in ["chest", "stone", "bloomery", "dynamo", "lead-acid battery", "copper cable", "electric lamp", "lift", "wooden shaft", "automatic switch", "diesel generator"] {
            assert!(!stops(BLOCKS.id(n)), "{n}");
        }
        assert_eq!(["automatic switch 3", "automatic switch off", "automatic switch off 1", "switch"].map(|n| of(BLOCKS.id(n))), [Some(true), Some(false), Some(false), None]);
    }
}
