//! An automatic switch's page and its links made by clicking ([draft], `engine::signal`): what it counts, what it stops, in words; "Link" shuts the page,
//! and every machine used then is linked or let go, each marked in the world, until the switch is used again or Esc.
use crate::app::App;
use crate::hud::{self, Paint};
use crate::menu::Menu;
use engine::blocks::{AIR, BLOCKS};
use engine::items::ITEMS;
use engine::net::ToServer;
use engine::signal::{self, Ask, Told};
use engine::world::Block;
use glam::{DVec3, Mat4};
use std::collections::HashSet;

/// The switch last used, whether its links are being made, and what every switch of the world holds.
#[derive(Default)]
pub(crate) struct Signals {
    pub(crate) told: Option<Told>,
    pub(crate) linking: bool,
    pub(crate) held: HashSet<Block>,
}

impl Signals {
    /// Whether a switch holds the machine or belt that the block at `b` is a piece of.
    pub(crate) fn holds(&self, w: &engine::world::World, b: Block) -> bool {
        !self.held.is_empty() && self.held.contains(&engine::multiblocks::of(w, b).unwrap_or(b))
    }
}

/// What a row of the page does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Does {
    Nothing,
    Mode,
    /// One stack more of a counted thing, one less with the right button.
    More(u16, u16),
    Count(u16),
    Link,
    Unlink,
    Back,
}

/// The kinds of thing offered to count too, at most.
const OFFERS: usize = 24;

/// What a switch hangs on, as its page speaks of it.
#[derive(Clone, Copy, PartialEq)]
enum On {
    Nothing,
    Dial,
    Battery,
    Gantry,
    Holder,
}

fn on(t: &Told) -> On {
    use engine::power::{Kind, MACHINES};
    if t.on == AIR {
        return On::Nothing;
    }
    let name = BLOCKS.get(t.on).map_or("", |d| d.name.as_str());
    if matches!(MACHINES.of(t.on).map(|r| r.kind), Some(Kind::Store { .. })) {
        On::Battery
    } else if name.starts_with("launch gantry") {
        On::Gantry
    } else if engine::dials::of(t.on).is_some() {
        On::Dial
    } else {
        On::Holder
    }
}

/// The page's rows, each with its tone and what a press does; `hands`: the things in the player's quick slots, offered with those in the holder.
fn rows(t: &Told, hands: &[u16]) -> Vec<(String, u8, Does)> {
    let on = on(t);
    if on == On::Nothing {
        let unlink = (!t.set.links.is_empty()).then(|| ("Unlink all".to_string(), 0, Does::Unlink));
        return unlink.into_iter().chain([("Back".into(), 0, Does::Back)]).collect();
    }
    let mut out = Vec::new();
    if on == On::Gantry {
        out.push(("The rocket leaves when all its cargo is here".into(), 2, Does::Nothing));
    }
    if matches!(on, On::Gantry | On::Holder) {
        if t.set.goods.is_empty() {
            out.push((if on == On::Gantry { "No cargo picked: it leaves as it did" } else { "Waits for: a full load of anything" }.into(), 3, Does::Nothing));
        }
        out.extend(t.set.goods.iter().map(|&(i, n)| (format!("Waits for: {n} {} of {}", if n == 1 { "stack" } else { "stacks" }, ITEMS.name(i)), 0, Does::More(i, n))));
    }
    let way = match (on, t.set.starts) {
        (On::Dial, false) => "run while its rule holds",
        (On::Dial, true) => "stop while its rule holds",
        (On::Battery, false) => "stop when it is charged",
        (On::Battery, true) => "run once it is charged, until low",
        (_, false) => "stop when it is full",
        (_, true) => "run once it is full, until empty",
    };
    out.push(("Machines and belts".into(), 2, Does::Nothing));
    out.push((format!("They {way}"), 0, Does::Mode));
    out.push((match t.set.links.len() { 0 => "Link a machine or belt".to_string(), n => format!("Link more ({n} linked)") }, hud::ACTION, Does::Link));
    if !t.set.links.is_empty() {
        out.push(("Unlink all".into(), 0, Does::Unlink));
    }
    if matches!(on, On::Gantry | On::Holder) && t.set.goods.len() < signal::GOODS {
        let mut seen: HashSet<u16> = t.set.goods.iter().map(|g| g.0).collect();
        let offers: Vec<u16> = hands.iter().chain(&t.has).copied().filter(|i| !(on == On::Gantry && engine::orbit::launch_part(*i)) && seen.insert(*i)).take(OFFERS).collect();
        if !offers.is_empty() {
            out.push((if on == On::Gantry { "Its cargo" } else { "Wait for one thing" }.into(), 2, Does::Nothing));
            out.extend(offers.into_iter().map(|i| (format!("Count {}", ITEMS.name(i)), 0, Does::Count(i))));
        }
    }
    out.push(("Back".into(), 0, Does::Back));
    out
}

/// The line under the page's title: what it hangs on, how far that is, and what the linked things do.
pub(crate) fn hint(t: &Told) -> String {
    let name = BLOCKS.get(t.on).map_or("", |d| d.name.as_str());
    let does = match (t.set.links.is_empty(), t.runs) {
        (true, _) => "Nothing is linked yet.",
        (_, true) => "What it is linked to runs.",
        (_, false) => "What it is linked to waits.",
    };
    // (a press either way changes a count: nothing else says so)
    let less = if t.set.goods.is_empty() { "" } else { " Left click a count: one more. Right click: one less." };
    match on(t) {
        On::Nothing => "Hang it on a chest, a machine, a battery, a dial or a launch gantry.".into(),
        On::Dial => format!("On the {name}: its rule {}. {does}", if t.full > 0.0 { "holds" } else { "does not hold" }),
        On::Battery => format!("On the {name}, {:.0} % charged. {does}", t.full * 100.0),
        _ => format!("On the {name}, {:.0} % full. {does}{less}", t.full * 100.0),
    }
}

impl App {
    fn signal_list(&self) -> Vec<(String, u8, Does)> {
        let hands: Vec<u16> = self.inv.iter().take(engine::items::HOTBAR).flatten().map(|s| s.item).collect();
        self.signals.told.as_ref().map_or(vec![("Back".into(), 0, Does::Back)], |t| rows(t, &hands))
    }

    pub(crate) fn signal_rows(&self) -> Vec<(String, u8)> {
        self.signal_list().into_iter().map(|r| (r.0, r.1)).collect()
    }

    /// Row `k` of the page pressed, `back` with the right button.
    pub(crate) fn signal_press(&mut self, k: usize, back: bool) {
        let (Some((_, _, does)), Some(t)) = (self.signal_list().into_iter().nth(k), self.signals.told.as_ref()) else { return self.set_menu(None) };
        let at = t.at;
        let ask = match does {
            Does::Nothing => return,
            Does::Back => return self.set_menu(None),
            Does::Link => {
                self.set_menu(None);
                self.signals.linking = true;
                return;
            }
            Does::Mode => Ask::Starts(!t.set.starts),
            Does::More(i, n) => Ask::Count(i, if back { n - 1 } else { (n + 1).min(signal::MOST) }),
            Does::Count(i) => Ask::Count(i, 1),
            Does::Unlink => Ask::Unlink,
        };
        self.link.send(ToServer::Signal(at, ask));
    }

    /// What the server told of a switch: its page opens when it was used, or the open one says it anew.
    pub(crate) fn signal_told(&mut self, t: Told) {
        let opens = t.opens && self.menu.is_none();
        self.signals.told = Some(t);
        if opens {
            self.signals.linking = false;
            self.set_menu(Some(Menu::Signal));
        }
    }

    /// Links made by hand: whether the button `a` was theirs. The switch used again ends it and opens its page, as any use does.
    pub(crate) fn signal_act(&mut self, a: &str) -> bool {
        if !self.signals.linking || self.menu.is_some() {
            return false;
        }
        let Some(at) = self.signals.told.as_ref().map(|t| t.at).filter(|at| signal::of(self.world.block(*at)).is_some()) else {
            self.signals.linking = false;
            return false;
        };
        match a {
            "esc" => self.signals.linking = false,
            "R" => match self.aim.map(|a| a.0) {
                Some(b) if b == at => {
                    self.signals.linking = false;
                    self.link.send(ToServer::Use(at));
                }
                Some(b) => {
                    self.link.send(ToServer::Signal(at, Ask::Link(b)));
                    self.swung(self.start.elapsed().as_secs_f64(), engine::hand::Swing::Place);
                }
                None => {}
            },
            _ => return false,
        }
        true
    }
}

/// The rectangle on a screen of `w` by `h` that the cell `b` is seen in; None: a part of it is behind the eye.
fn seen(app: &App, b: Block, vp: &Mat4, eye: DVec3, w: f32, h: f32) -> Option<[f32; 4]> {
    let body = &app.world.bodies[b.body as usize];
    let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for k in 0..8 {
        let c = b.pos.as_dvec3() + DVec3::new((k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2) as f64);
        let at = body.centre + body.dir(b.face as usize, c.x, c.y) * body.layer_r(c.z);
        let clip = *vp * (at - eye).as_vec3().extend(1.0);
        if clip.w < 0.1 {
            return None;
        }
        let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * w, (0.5 - clip.y / clip.w * 0.5) * h);
        r = [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)];
    }
    (r[0] < w && r[1] < h && r[2] > 0.0 && r[3] > 0.0).then_some(r)
}

/// While links are made: a frame round the switch and each thing linked, and what to do.
pub(crate) fn draw(app: &App, p: &mut Paint, vp: &Mat4, eye: DVec3) {
    let Some(t) = app.signals.told.as_ref().filter(|_| app.signals.linking && app.menu.is_none()) else { return };
    for (k, step) in std::iter::once(glam::IVec3::ZERO).chain(t.set.links.iter().copied()).enumerate() {
        let b = Block { pos: t.at.pos + step, ..t.at };
        let Some([x, y, x1, y1]) = seen(app, b, vp, eye, p.w, p.h) else { continue };
        let colour = if k == 0 { [0.45, 0.85, 1.0, 1.0] } else if t.runs { [0.45, 0.95, 0.55, 1.0] } else { [1.0, 0.62, 0.32, 1.0] };
        hud::brackets(p, [x, y, x1 - x, y1 - y], (x1 - x).min(y1 - y) * 0.2, true, colour);
    }
}

/// What to do while linking, in the middle: where it begins and how far over the foot of the view its top is.
pub(crate) fn words(app: &App, p: &mut Paint) -> Option<(f32, f32)> {
    let t = app.signals.told.as_ref().filter(|_| app.signals.linking && app.menu.is_none())?;
    let lines = [format!("Linking: {} of {} linked", t.set.links.len(), signal::LINKS), "Right click a machine or belt. Esc when done.".to_string()];
    for (k, line) in lines.iter().enumerate() {
        let w = hud::text_width(line);
        let (x, y) = ((p.w - w) / 2.0, p.h * 0.7 + k as f32 * 24.0);
        p.rect(x - 8.0, y - 4.0, w + 16.0, 24.0, [0.0, 0.0, 0.0, 0.55], 0);
        p.text(x, y, line, [0.95, 0.95, 0.95, 1.0]);
    }
    let wide = lines.iter().map(|l| hud::text_width(l)).fold(0.0, f32::max);
    Some(((p.w - wide) / 2.0 - 8.0, p.h * 0.3 + 4.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::signal::Signal;

    fn told(on: &str, set: Signal) -> Told {
        let at = Block { body: 0, face: 0, pos: glam::IVec3::ONE };
        Told { at, on: BLOCKS.id(on), set, full: 0.5, runs: true, has: vec![ITEMS.named("iron ingot").unwrap()], opens: true }
    }

    #[test]
    fn its_page_says_in_words_what_it_does() {
        let iron = ITEMS.named("iron ingot").unwrap();
        let t = told("chest", Signal::default());
        let list = |t: &Told| rows(t, &[iron]).into_iter().map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(list(&t), ["Waits for: a full load of anything", "Machines and belts", "They stop when it is full", "Link a machine or belt", "Wait for one thing", "Count iron ingot", "Back"], "one offer, though it is in hand too");
        assert_eq!(hint(&t), "On the chest, 50 % full. Nothing is linked yet.");
        let mut set = Signal { starts: true, ..Signal::default() };
        set.count(iron, 2);
        set.link(glam::IVec3::X);
        let l = list(&told("launch gantry", set.clone()));
        assert!(hint(&told("chest", set.clone())).ends_with("Left click a count: one more. Right click: one less."), "{}", hint(&told("chest", set.clone())));
        assert_eq!(l, ["The rocket leaves when all its cargo is here", "Waits for: 2 stacks of iron ingot", "Machines and belts", "They run once it is full, until empty", "Link more (1 linked)", "Unlink all", "Back"]);
        // a battery and a dial count no things, a switch on nothing says where it goes
        for on in ["lead-acid battery", "air"] {
            assert!(!list(&told(on, Signal::default())).iter().any(|r| r.contains("Count")), "{on}");
        }
        assert_eq!(list(&told("air", Signal::default())), ["Back"]);
        // every row fits its button
        assert!(l.iter().all(|r| r.len() <= 60));
    }
}
