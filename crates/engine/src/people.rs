//! The people of the Indigenti's lit street (`docs/design/indigenti-world.md`, "The first piece"; `data/indigenti.toml`). Each has a name,
//! a home, a trade and a day. Where one is and what one does is a pure function of the clock (`Person::at`): the server steps nobody,
//! saves nobody, and one followed home really lives there. The streets are a grid the city knows (`world::City`), so a way is worked out
//! from it (`way`) and not searched for block by block.
use crate::same::Same;
use crate::world::{BEDS, HALL, HOMES, LOT, WORKS};
use serde::Deserialize;
use std::sync::LazyLock;

/// The first of their ids on the wire (`net::Animal::id`), over any animal's.
pub const FIRST: u32 = 0xF000_0000;
/// The creature row they are drawn as (`data/creatures.toml`).
pub const KIND: &str = "indigenti";
/// Their day, s of the world's clock: there is no night to tell it by. So long that a visit sees some of them come and go.
pub const DAY_S: f64 = 1200.0;
/// How fast they walk, m/s.
pub const PACE: f64 = 1.2;
/// How far they are talked to from, m, eye to body.
pub const NEAR: f64 = 4.5;

/// Where a trade is worked.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Post {
    Furnace,
    Bench,
    Door,
    Gallery,
    Hall,
    Lamps,
    Street,
    Garden,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Trade {
    name: String,
    count: usize,
    post: Post,
    dark: Vec<String>,
    lit: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Say {
    hello: Vec<String>,
    again: Vec<String>,
    dark: Vec<String>,
    lighting: Vec<String>,
    mending: Vec<String>,
    done: Vec<String>,
    home: Vec<String>,
    friend: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    names: Vec<String>,
    say: Say,
    trade: Vec<Trade>,
}

static FILE: LazyLock<File> = LazyLock::new(|| toml::from_str(include_str!("../../../data/indigenti.toml")).unwrap_or_else(|e| panic!("data/indigenti.toml: {e}")));

/// A place on the street, columns from the middle of the city's face (`world::City::column`), which are a metre each there.
type At = [f64; 2];

/// What somebody is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Walk,
    Work,
    /// With the others on the avenue.
    Rest,
    /// At home, by the bed.
    Home,
}

/// One stretch of a day: a way walked, and a stay at its end.
struct Leg {
    from: f64,
    way: Vec<At>,
    walk: f64,
    /// Which way they look while they stay.
    face: At,
    doing: Doing,
}

pub struct Person {
    pub name: &'static str,
    pub trade: &'static str,
    /// Which of `world::HOMES` they live in.
    pub home: usize,
    lines: usize,
    /// How far into their day they are at time 0, s.
    ahead: f64,
    day: Vec<Leg>,
    mate: usize,
    friend: usize,
}

/// Where somebody is: their feet from the middle of the city's face, how high over the street, and which way they look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub u: f64,
    pub v: f64,
    pub up: f64,
    pub face: At,
    pub doing: Doing,
}

/// What has come of the first delivery (`Mending::street`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Street {
    Dark,
    Lighting,
    /// The works and the houses.
    Mending,
    Done,
}

/// The sidewalks along the avenue, and its middle: v.
const NORTH: f64 = 45.5;
const SOUTH: f64 = 2.5;
const MIDDLE: f64 = 24.0;
/// The avenue is crossed between a lamp and a tree.
fn crossing(u: f64) -> f64 {
    ((u - 3.0) / 12.0).round() * 12.0 + 3.0
}

/// A place somebody stays at: the way in from the avenue, from a sidewalk to the place itself.
struct Place {
    way: Vec<At>,
    face: At,
}

/// Bed n of home h: in at the door that looks on the avenue, and beside the bed.
fn bed(h: usize, n: usize) -> Place {
    let (a, b) = HOMES[h];
    let (x0, y0) = ((a * LOT + 5) as f64, (b * LOT + 5) as f64);
    let mid = x0 + 19.0;
    let ([bx, by], to) = [([11.5, 16.5], [-1.0, 0.0]), ([11.5, 23.5], [-1.0, 0.0]), ([26.5, 16.5], [1.0, 0.0]), ([26.5, 23.5], [1.0, 0.0]), ([19.0, 28.5], [0.0, 1.0])][n];
    // (over the avenue it is the mirror of that)
    let (side, y, to) = if b > 0 { (NORTH, y0 + by, to) } else { (SOUTH, y0 + 38.0 - by, [to[0], -to[1]]) };
    Place { way: vec![[mid, side], [mid, y], [x0 + bx, y]], face: to }
}

/// A place in the works, metres from its corner: in at the west door, along the aisle on that side of the line.
fn in_works(x: f64, y: f64, face: At) -> Place {
    let (u, v) = (WORKS.0 as f64, WORKS.1 as f64);
    let aisle = if y < 16.0 { 13.7 } else { 22.0 };
    Place { way: vec![[u - 2.5, NORTH], [u - 2.5, v + aisle], [u + x, v + aisle], [u + x, v + y]], face }
}

fn place(post: Post, n: usize) -> Place {
    let street = |u: f64, v: f64, face: At| Place { way: vec![[crossing(u), MIDDLE], [u, v]], face };
    match post {
        Post::Bench => in_works(17.0 + 12.0 * n as f64, 13.7, [0.0, -1.0]),
        Post::Furnace => in_works(23.0 + if n % 2 == 0 { 0.0 } else { 2.0 } + 48.0 * (n / 2) as f64, 23.6, [0.0, 1.0]),
        Post::Door => in_works(3.5, 20.5, [-1.0, 0.0]),
        Post::Gallery => {
            let (u, v) = (WORKS.0 as f64, WORKS.1 as f64);
            Place { way: vec![[u - 2.5, NORTH], [u - 2.5, v + 13.7], [u + 1.5, v + 13.7], [u + 1.5, v + 3.0], [u + 34.0, v + 3.0]], face: [0.0, 1.0] }
        }
        Post::Hall => {
            // on the square, before the steps, looking up at the ribs
            let (x, y) = [(72.0, 0.0), (68.0, 30.0), (68.0, -30.0), (52.0, 58.0), (52.0, -58.0)][n % 5];
            let r = hyp(x, y);
            Place { way: vec![[HALL.0 as f64 + 96.0, MIDDLE], [HALL.0 as f64 + x, HALL.1 as f64 + y]], face: [-x / r, -y / r] }
        }
        Post::Lamps => street(150.0 + 48.0 * n as f64, if n % 2 == 0 { 31.5 } else { 16.5 }, [0.0, if n % 2 == 0 { 1.0 } else { -1.0 }]),
        Post::Street => street(171.0 + 36.0 * n as f64, if n % 2 == 0 { 20.0 } else { 28.0 }, [1.0, 0.0]),
        Post::Garden => street(161.0 + 60.0 * n as f64, 33.5, [0.4, 0.9]),
    }
}

/// Seat n of the ring the friends stand in on the avenue's middle: who stands with whom.
fn ring(group: usize, n: usize, of: usize) -> Place {
    let u = 159.0 + 36.0 * group as f64;
    let an = std::f64::consts::TAU * (n as f64 + 0.5) / of as f64;
    let (s, c) = an.sin_cos_same();
    Place { way: vec![[crossing(u), MIDDLE], [u + 1.7 * c, MIDDLE + 1.7 * s]], face: [-c, -s] }
}

/// The way from one place to another by the avenue: out, along the sidewalk, across where it is clear, along again and in. `lane`: how far
/// off a sidewalk's middle this one keeps, so they do not walk in a row.
fn way(from: &Place, to: &Place, lane: f64) -> Vec<At> {
    let off = |[u, v]: At| [u, v + if v == NORTH || v == MIDDLE { lane } else if v == SOUTH { -lane } else { 0.0 }];
    let mut out: Vec<At> = from.way.iter().rev().map(|&p| off(p)).collect();
    let (a, b) = (from.way[0], to.way[0]);
    if a[1] != b[1] {
        let x = crossing(b[0]);
        out.push(off([x, a[1]]));
        out.push(off([x, b[1]]));
    }
    out.extend(to.way.iter().map(|&p| off(p)));
    out.dedup();
    out
}
fn hyp(x: f64, y: f64) -> f64 {
    x.hypot_same(y)
}
fn long(w: &[At]) -> f64 {
    w.windows(2).map(|p| hyp(p[1][0] - p[0][0], p[1][1] - p[0][1])).sum()
}

/// Everybody, in the order of the file's names.
pub fn all() -> &'static [Person] {
    static ALL: LazyLock<Vec<Person>> = LazyLock::new(|| {
        let trades: Vec<(usize, usize)> = FILE.trade.iter().enumerate().flat_map(|(k, t)| (0..t.count).map(move |n| (k, n))).collect();
        let count = trades.len();
        assert_eq!(count, FILE.names.len(), "data/indigenti.toml: a name for each of the trades' people");
        assert!(count <= HOMES.len() * BEDS, "data/indigenti.toml: more people than beds");
        // (whoever shares a trade shares neither a home nor a ring for that)
        let home = |i: usize| i % HOMES.len();
        let group = |i: usize| (i / 2 + i * 3) % 6;
        let ringed = |g: usize| (0..count).filter(|&i| group(i) == g).collect::<Vec<_>>();
        (0..count)
            .map(|i| {
                let (k, n) = trades[i];
                let mates: Vec<usize> = (0..count).filter(|&j| home(j) == home(i)).collect();
                let friends = ringed(group(i));
                let seat = friends.iter().position(|&j| j == i).unwrap();
                let post = FILE.trade[k].post;
                let (work, rest, sleep) = (place(post, n), ring(group(i), seat, friends.len()), bed(home(i), i / HOMES.len()));
                let lane = (i % 4) as f64 * 0.5 - 0.75;
                let stops = [(&sleep, &work, 0.55, Doing::Work), (&work, &rest, 0.25, Doing::Rest), (&rest, &sleep, 0.20, Doing::Home)];
                let ways: Vec<Vec<At>> = stops.iter().map(|s| way(s.0, s.1, lane)).collect();
                let left = DAY_S - ways.iter().map(|w| long(w) / PACE).sum::<f64>();
                let mut from = 0.0;
                let day = stops
                    .iter()
                    .zip(ways)
                    .map(|(s, way)| {
                        let walk = long(&way) / PACE;
                        let leg = Leg { from, way, walk, face: s.1.face, doing: s.3 };
                        from += walk + left * s.2;
                        leg
                    })
                    .collect();
                let next = |v: &[usize]| v[(v.iter().position(|&j| j == i).unwrap() + 1) % v.len()];
                Person { name: &FILE.names[i], trade: &FILE.trade[k].name, home: home(i), lines: k, ahead: DAY_S * ((i * 7) % count) as f64 / count as f64, day, mate: next(&mates), friend: next(&friends) }
            })
            .collect()
    });
    &ALL
}

/// The one of wire id `id`.
pub fn of(id: u32) -> Option<&'static Person> {
    all().get(id.checked_sub(FIRST)? as usize)
}

impl Person {
    /// Where they are at time `t` of the world's clock, s.
    pub fn at(&self, t: f64) -> Stand {
        let s = (t + self.ahead).rem_euclid(DAY_S);
        let leg = self.day.iter().rev().find(|l| l.from <= s).unwrap_or(&self.day[0]);
        let mut go = (s - leg.from) * PACE;
        if s - leg.from < leg.walk {
            for p in leg.way.windows(2) {
                let (d, l) = ([p[1][0] - p[0][0], p[1][1] - p[0][1]], long(p));
                if go < l {
                    let (u, v) = (p[0][0] + d[0] * go / l, p[0][1] + d[1] * go / l);
                    return Stand { u, v, up: up(u, v), face: [d[0] / l, d[1] / l], doing: Doing::Walk };
                }
                go -= l;
            }
        }
        let [u, v] = *leg.way.last().expect("a way of two places");
        Stand { u, v, up: up(u, v), face: leg.face, doing: leg.doing }
    }

    /// What they say to `player` on the `turn`th word of a talk (0: the first), `met` whether they have spoken before.
    pub fn says(&self, player: &str, turn: usize, met: bool, street: Street, next: &str) -> String {
        let (say, trade) = (&FILE.say, &FILE.trade[self.lines]);
        let now = match street {
            Street::Dark => &say.dark,
            Street::Lighting => &say.lighting,
            Street::Mending => &say.mending,
            Street::Done => &say.done,
        };
        let me = all().iter().position(|p| std::ptr::eq(p, self)).unwrap_or(0);
        let pick = |v: &[String], k: usize| v[(me + k) % v.len()].clone();
        // (a street that lights up is all they talk of)
        let line = match (turn % 6, street) {
            (0, _) => if met || turn > 0 { pick(&say.again, turn / 6) } else { pick(&say.hello, 0) },
            (k, Street::Lighting) => pick(now, k),
            (1, _) => pick(if street == Street::Dark { &trade.dark } else { &trade.lit }, turn / 6),
            (2, _) => pick(now, turn / 6),
            (3, _) => pick(&say.home, turn / 6),
            (4, _) => pick(now, 1 + turn / 6),
            _ => pick(&say.friend, turn / 6),
        };
        line.replace("{player}", player).replace("{friend}", all()[self.friend].name).replace("{mate}", all()[self.mate].name).replace("{next}", next)
    }
}

/// How high over the street one walks at a place: the stair and the gallery of the works.
fn up(u: f64, v: f64) -> f64 {
    let (x, y) = (u - WORKS.0 as f64, v - WORKS.1 as f64);
    if (2.0..5.0).contains(&y) && (0.0..95.0).contains(&x) { (x - 1.0).floor().clamp(0.0, 9.0) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::BLOCKS;
    use crate::world::City;

    /// Nobody walks or stands in a wall, over a hole or in a lamp, all day long, in the city as it stands and as the first delivery leaves it.
    #[test]
    fn everybody_has_room_all_day() {
        let c = City { n: 6144 };
        let solid = |u: f64, v: f64, k: i32, mended: bool| {
            let (i, j) = c.column(u.floor() as i32, v.floor() as i32);
            BLOCKS.solid(c.cell(City::FACE, i, j, k, mended).block())
        };
        for p in all() {
            for s in 0..(DAY_S as usize * 2) {
                let a = p.at(s as f64 * 0.5);
                for mended in [false, true] {
                    let k = a.up as i32;
                    assert!((0..2).all(|z| !solid(a.u, a.v, k + z, mended)), "{} at {a:?} ({} from the works' corner), mended {mended}", p.name, a.u - WORKS.0 as f64);
                    assert!(solid(a.u, a.v, k - 1, mended), "{} stands on nothing at {a:?}, mended {mended}", p.name);
                }
            }
        }
    }

    /// A day goes round without a jump, and at any time some work, some rest, some are home and a few are on their way.
    #[test]
    fn a_day_goes_round() {
        for p in all() {
            for s in 0..2400 {
                let (a, b) = (p.at(s as f64 * 0.5), p.at(s as f64 * 0.5 + 0.5));
                assert!(hyp(a.u - b.u, a.v - b.v) < PACE * 0.5 + 0.01, "{} jumps from {a:?} to {b:?}", p.name);
            }
        }
        for t in 0..60 {
            let n = |d: Doing| all().iter().filter(|p| p.at(t as f64 * 20.0).doing == d).count();
            assert!(n(Doing::Work) >= 6 && n(Doing::Rest) >= 2 && n(Doing::Home) >= 2 && n(Doing::Walk) >= 1, "at {t}: {:?}", [Doing::Work, Doing::Rest, Doing::Home, Doing::Walk].map(n));
        }
    }

    /// Every line fits a card when filled in with a long name, and no blank is left open.
    #[test]
    fn they_speak_on_cards() {
        let mut bad = Vec::new();
        for p in all() {
            assert!(p.name.len() <= crate::notice::TITLE);
            for (street, turn, met) in [Street::Dark, Street::Lighting, Street::Mending, Street::Done].into_iter().flat_map(|s| (0..24).flat_map(move |t| [(s, t, false), (s, t, true)])) {
                let l = p.says("Birkenstock", turn, met, street, "the house by the works");
                if l.contains('{') || l.chars().count() > 72 {
                    bad.push(l);
                }
            }
        }
        bad.sort();
        bad.dedup();
        assert!(bad.is_empty(), "{bad:#?}");
        assert!(all()[0].says("Ape", 0, false, Street::Dark, "").contains("Ape"));
    }
}
