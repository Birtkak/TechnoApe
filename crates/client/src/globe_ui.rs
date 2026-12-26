//! The globe map in the game (docs/design/navigation.md part 3, ADR 0077; the system view, ADR 0201, "The map
//! zooms out to the system"): M opens it as a menu page over the world. A drag turns the globe, the wheel zooms,
//! out past the whole globe into the system round the focused body (every body where the sky has it, its orbit,
//! its name); a double click on the globe makes a waypoint there and opens its settings, a click on
//! one picks it, to edit or delete (ADR 0476); a click on a body in the system focuses it; a button a body goes to its globe from any zoom. What it
//! draws comes from `globe.rs`; what the GPU gets from here is a 128-byte view a frame while it is open, the
//! pictures as they are made and the seen-masks when they changed.
use crate::app::App;
use crate::menu::Menu;
use crate::places::{self, line, Act, Button, Card, Pick, Row, Shown, Sign, View, AMBER, DIM, GREEN, GREY, RED, WHITE, YELLOW};
use crate::{globe, hud, nav, ways};
use engine::blocks::BLOCKS;
use engine::net::ToServer;
use engine::ship::{Can, Dock, Goal, What, STATION};
use engine::survey::Finding;
use engine::world::INERTIAL;
use glam::DVec3;
use std::time::Instant;

/// The globe's pixel blocks, UI pixels.
const PX: f64 = 3.0;
/// The UI rectangle's glyph of a plainly shaded ball (overlay.wgsl): a body with no picture, any body in the system.
const GLYPH_DISC: u32 = 201;
/// Under this radius, pixels, the focused body is a ball, not the globe's picture; its marks show from `MARKS_PX`.
const GLOBE_PX: f64 = 24.0;
/// Your ship and you are one mark on the map when they are nearer each other than this, px.
const ONE_PX: f32 = 14.0;

/// The names written beside the marks on the globe, so none is written over another: the upper left corner and the width of each.
#[derive(Default)]
struct Names(Vec<[f32; 3]>);

impl Names {
    /// A name's height with its ground, and how far under each other two are.
    const HIGH: f32 = 16.0;
    const LINE: f32 = 17.0;

    /// The height to write a name `w` wide at, which would stand at (x, y): there, or the first line under it that is free.
    fn free(&mut self, x: f32, y: f32, w: f32) -> f32 {
        let mut top = y;
        while let Some(o) = self.0.iter().find(|o| x < o[0] + o[2] && o[0] < x + w && (o[1] - top).abs() < Self::HIGH) {
            top = o[1] + Self::LINE;
        }
        self.0.push([x, top, w]);
        top
    }

    /// `t` on a dark ground at (x, y), or under the names that are there.
    fn write(&mut self, p: &mut hud::Paint, x: f32, y: f32, t: &str, ink: [f32; 4]) {
        let w = hud::text_width(t) * hud::SMALL / hud::PX + 4.0;
        let y = self.free(x, y, w);
        p.rect(x, y, w, Self::HIGH, [0.0, 0.0, 0.0, 0.55 * ink[3]], 0);
        p.text_px(x + 2.0, y + 2.0, t, ink, hud::SMALL);
    }
}
const MARKS_PX: f64 = 40.0;
/// The most satellites whose next round is drawn on the map, the newest.
const TRACKS: usize = 24;
/// Columns worked out again a frame after edits (`globe::State::refresh`).
const TOPS_A_FRAME: usize = 64;
/// The station's number among the places (`Server::places`).
const STATION_ID: u64 = 0;
/// The colours of ships, the station and satellites on the map.
const SHIP: [f32; 3] = [0.44, 0.83, 1.0];
const ORBITS: [f32; 3] = [0.75, 0.87, 1.0];
const STATION_NAME: &str = "Space station";
const TOP_DOWN: &str = "Rock, from the top down";

/// The goal that a huge ship on the map is, by its place's number (`server::places`: a ship that flies is its body's, over bit 40).
fn big_ship(id: u64) -> Option<u16> {
    (id >> 40 == 1).then(|| Goal::host(id as u32).code())
}

/// Who found it, and whether it is still there.
fn found_by(f: &Finding) -> String {
    format!("Found by {}{}", f.by, if f.mined { ", mined out" } else { "" })
}

/// The sun's colour on the map.
const SUN: [f32; 3] = [1.0, 0.86, 0.45];

/// Whether a place is a drone, a camera's or a player's.
fn drone(p: &engine::ship::Place) -> bool {
    matches!(p.what, What::Drone { .. } | What::Avatar { .. })
}

impl App {
    /// Every frame of play: marks what the player sees, starts and takes the pictures of the bodies whose maps are
    /// in, works out edited columns under a budget, and while the map is open hands the GPU its view and masks.
    pub(crate) fn globe_frame(&mut self) {
        self.site_frame();
        self.lay_frame();
        let on = self.world.frame_at(self.me.pos);
        // (marking costs 1 us walking, 1 ms from orbit: twice a second at the most, and only after a move)
        let due = self.globe.marked.is_none_or(|(t, at)| t.elapsed().as_secs_f64() > 0.5 && (at - self.me.pos).length() > 1.0);
        if due && self.globe.seen.get(on).is_some_and(Option::is_some) {
            let b = &self.world.bodies[on];
            let rel = self.me.pos - b.centre;
            let rho = globe::horizon(b.radius, rel.length() - b.height(rel.normalize()));
            if self.globe.seen[on].as_mut().unwrap().mark(rel, self.globe.zeros[on], rho) {
                self.globe.dirty = (true, true);
            }
            self.globe.marked = Some((Instant::now(), self.me.pos));
        }
        // what a mapping satellite passes over is uncovered too ([draft]), each on its own second
        let sec = self.world.time.floor();
        if self.globe.passed != sec {
            self.globe.passed = sec;
            let map = engine::orbit::of(engine::orbit::Does::Map);
            for s in self.globe.sats.iter().filter(|s| s.kind == map.kind && s.id != engine::orbit::PLANNED) {
                let i = s.orbit.body as usize;
                let b = &self.world.bodies[i];
                let rel = s.orbit.at(&self.world, self.world.time) - b.centre;
                if let Some(Some(seen)) = self.globe.seen.get_mut(i) {
                    if seen.mark(rel, self.globe.zeros[i], map.sees(rel.length() - b.radius, b.radius)) {
                        self.globe.dirty = (true, true);
                    }
                }
            }
        }
        if self.globe.saved.elapsed().as_secs() >= 60 {
            self.globe_save();
        }
        // a body's picture once its map is in (a body loaded on approach, ADR 0175, when it comes)
        for b in 0..self.world.bodies.len().min(self.globe.asked.len()) {
            if !self.globe.asked[b] && self.world.loaded(b) {
                if let Some(m) = self.world.bodies[b].map().cloned() {
                    self.globe.ask(b, m);
                }
            }
        }
        // a body loaded on approach that is not in yet: its map alone, on the worker, once it is looked at
        let b = self.globe.body;
        if self.menu == Some(Menu::Globe) && !self.globe.asked.get(b).is_none_or(|a| *a) {
            if let Some(map) = self.world.later_map(b) {
                self.globe.ask_with(b, map);
            }
        }
        // the server is asked for the air of another planet while the map shows it
        let far = (self.menu == Some(Menu::Globe) && b != 0 && self.globe.mode.live() && self.world.rows.get(b).is_some_and(|r| r.gases.is_some())).then_some(b as u16);
        if far != self.far_sky.asked {
            self.link.send(ToServer::FarSky(far));
            self.far_sky.asked = far;
        }
        // the focused body's picture in the mode shown, again as the air's columns land in a live one
        if self.menu == Some(Menu::Globe) {
            // an airless body's heat is its dust's under the sun now (bugs/2026-11-28_22-41-54), drawn again every 10 s
            let dusty = self.globe.mode == globe::Mode::Heat && !self.world.bodies[b].air;
            let stamp = if dusty {
                (self.world.time / 10.0).floor()
            } else if b == 0 {
                self.sky.stamp()
            } else {
                self.far_sky.of(b).map_or(0.0, |f| f.1)
            };
            if self.globe.stale(b, stamp) {
                if let Some(m) = self.world.bodies[b].map().cloned().or_else(|| self.globe.maps[b].clone()) {
                    let sky = self.globe.mode.live().then(|| self.globe_live(b)).flatten();
                    let dust = dusty.then(|| self.world.dust(b, 0.0, false));
                    self.globe.redraw(b, m, sky, dust, stamp);
                }
            }
        }
        self.globe.refresh(&self.world, TOPS_A_FRAME);
        let (lw, lh) = self.ui_size();
        let mini = self.minimap();
        if let Some((b, _)) = mini {
            self.globe.back_to_terrain(b);
        }
        let w = &self.world;
        let Some(gpu) = self.gpu.as_mut() else { return };
        // (the body looked at has room before its picture is in: it reads as empty till then)
        if let (Some(s), true) = (self.globe.slots.get(b).copied().flatten(), self.menu == Some(Menu::Globe)) {
            gpu.globe_room(s.end());
        }
        while let Some(b) = self.globe.take() {
            let slot = self.globe.slots[b].expect("a picture is asked only of a body with a slot");
            gpu.globe_room(slot.end());
        }
        // (in play a part of it a frame, so a picture that comes then is no late frame)
        let part = if self.menu == Some(Menu::Globe) { usize::MAX } else { globe::TEXELS_A_FRAME };
        let slots = self.globe.slots.clone();
        self.globe.shown(part, |b, from, p| {
            let slot = slots[b].expect("a picture has a slot");
            gpu.queue.write_buffer(&gpu.globe_buf, ((slot.pic + from) * 4) as u64, bytemuck::cast_slice(p));
        });
        // what building and digging made of the columns the client was told of, in the picture itself (the shader
        // shows it on charted land only, as all of it); at most the texels of `TOPS_A_FRAME` columns
        for (b, k, texel) in self.globe.stained() {
            let slot = self.globe.slots[b].expect("a picture has a slot");
            gpu.queue.write_buffer(&gpu.globe_buf, ((slot.pic + k) * 4) as u64, bytemuck::bytes_of(&texel));
        }
        let g = &mut self.globe;
        // the masks, the first time and as the player uncovers more
        if g.dirty.0 && (self.menu == Some(Menu::Globe) || mini.is_some()) {
            if let Some(first) = g.slots.iter().flatten().next() {
                gpu.queue.write_buffer(&gpu.globe_buf, (first.mask * 4) as u64, bytemuck::cast_slice(&g.masks()));
            }
            g.dirty.0 = false;
        }
        if self.menu != Some(Menu::Globe) {
            // the minimap's view (minimap.rs): the same picture from straight above, always lit
            if let Some((b, slot, v)) = mini.and_then(|(b, v)| Some((b, g.slots[b]?, v))) {
                let mut head = v.head(g.zeros[b], 1.0, v.axes(g.zeros[b])[2], slot, self.creative, lw as f64, false, g.relief[b]);
                head[globe::FLAT] = 1f32.to_bits();
                g.blocks(w, b, &v, crate::minimap::WINDOW, &mut head, |at, d| gpu.queue.write_buffer(&gpu.globe_buf, (at * 4) as u64, bytemuck::cast_slice(d)));
                g.flat = 0.0;
                gpu.queue.write_buffer(&gpu.globe_buf, 0, bytemuck::cast_slice(&head));
            }
            return;
        }
        // by the shorter side: a tall window (ADR 0279) holds the whole globe too
        // (the Factory view's panel stands at the right: the globe in the middle of what it leaves)
        let mid = if g.mode == globe::Mode::Factory && !globe::system(g.zoom) { places::middle(lw, crate::factory::frame(lw, lh)[0]) } else { lw * 0.5 };
        (g.view.cx, g.view.cy, g.view.r) = (mid as f64, lh as f64 * 0.5, globe::fit(lw.min(lh) as f64) * g.zoom);
        let b = g.body;
        if let Some(slot) = g.slots.get(b).copied().flatten() {
            // a data mode lit from the viewer, so its colours read on the night side too
            let sun = if g.mode.picture() == globe::Mode::Terrain { w.from_inertial(b, w.sky.sun(w.time)) - w.bodies[b].centre } else { g.view.axes(g.zeros[b])[2] };
            let mut head = g.view.head(g.zeros[b], PX, sun, slot, self.creative, lw as f64, w.bodies[b].air, g.relief[b]);
            let v = globe::View { ..g.view };
            g.blocks(w, b, &v, [0.0, 0.0, lw as f64, lh as f64], &mut head, |at, d| gpu.queue.write_buffer(&gpu.globe_buf, (at * 4) as u64, bytemuck::cast_slice(d)));
            gpu.queue.write_buffer(&gpu.globe_buf, 0, bytemuck::cast_slice(&head));
        }
    }

    /// Keeps what was seen beside the save; says so when it cannot.
    pub(crate) fn globe_save(&mut self) {
        self.globe.saved = Instant::now();
        // the server keeps it by the player's name too, so a remote server's player keeps its map
        // (bugs/2026-11-30_20-01-19)
        if self.globe.dirty.1 {
            self.link.send(engine::net::ToServer::Charts(self.globe.bytes()));
        }
        if let Err(e) = self.globe.save() {
            self.note(format!("the map of what you have seen could not be saved: {e}"));
        }
    }

    /// The least zoom on the focused body: the whole system in view (`globe::least`).
    fn globe_least(&self) -> f64 {
        let b = self.globe.body;
        globe::least(self.world.bodies[b].radius, globe::extent(&self.world, b))
    }

    pub(crate) fn globe_most(&self) -> f64 {
        let (lw, lh) = self.ui_size();
        globe::most(self.world.bodies[self.globe.body].radius, lw.min(lh) as f64)
    }

    /// The map opened on the body the player is at; at a ship's helm in the Travel view, on where the ship is bound.
    pub(crate) fn globe_open(&mut self) {
        // (between two worlds, on the one ahead)
        self.globe_focus(self.world_ahead().unwrap_or(self.world.whereabouts(self.me.pos).0), true);
        (self.globe.picked, self.globe.list) = (None, 0);
        if let Some(h) = self.helm.filter(|h| h.bag.is_none()) {
            if self.globe.page != View::Travel {
                self.globe.before.get_or_insert(self.globe.page);
            }
            self.globe_view(View::Travel);
            self.globe.picked = h.to.map(Goal::of).map(|g| g.body().map_or(Pick::Place(STATION_ID), |b| Pick::World(b as usize)));
            if let Some(id) = h.to.and_then(|t| self.globe.places.iter().map(|p| p.id).find(|id| big_ship(*id) == Some(t))) {
                self.globe.picked = Some(Pick::Place(id));
            }
            if self.site_bound() {
                match self.world_ahead() {
                    Some(_) => self.globe_go(Pick::Site),
                    None => self.globe.picked = Some(Pick::Site),
                }
            }
        } else {
            // (the view from before the helm, or the last one while there still is one)
            let v = self.globe.before.take().unwrap_or(self.globe.page);
            self.globe_view(if self.globe_views().contains(&v) { v } else { View::Land });
        }
        self.set_menu(Some(Menu::Globe));
    }

    /// The views there are now: Travel only once there is something to travel with or to (ADR 0608), Launches once there is a gantry or anything that one sent up.
    fn globe_views(&self) -> Vec<View> {
        let g = &self.globe;
        let travels = self.creative || self.goes_places() || g.places.iter().any(|p| !drone(p)) || (1..self.world.bodies.len()).contains(&self.world.frame_at(self.me.pos));
        View::ALL.into_iter().filter(|v| (travels || *v != View::Travel) && (*v != View::Launches || g.page == *v || self.has_launches())).collect()
    }

    /// The map in view `v`: its first picture, no ore alone, no card.
    pub(crate) fn globe_view(&mut self, v: View) {
        if v == View::Travel {
            self.ways_pics();
        }
        if self.globe.page != v {
            (self.globe.page, self.globe.mode, self.globe.ore, self.globe.picked, self.globe.list) = (v, v.modes()[0], None, None, 0);
        }
    }

    /// The globe's inputs (`act`): map opens or closes (at a ship's helm in its Travel view); globe:spin:dx:dy turns it as a drag of that many px;
    /// globe:zoom:f zooms by f; globe:zoomto:z sets zoom (1 whole globe, under 1 the system, 0 the whole system);
    /// globe:focus:<body> goes to that body's globe; globe:click clicks at the pointer (acts=);
    /// globe:mode:<view or picture> switches the view, globe:pick:<name> clicks that row of the list, globe:list:<n> scrolls it.
    pub(crate) fn globe_act(&mut self, a: &str) {
        let num = |k: usize| a.split(':').nth(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        match a {
            "map" if self.menu == Some(Menu::Globe) => self.set_menu(None),
            "map" if self.menu.is_none() && !self.texting() => self.globe_open(),
            a if self.lay_choosing() && a.starts_with("globe:lay:") => self.lay_act(&a["globe:lay:".len()..]),
            _ if self.menu != Some(Menu::Globe) => {}
            a if a.starts_with("globe:spin:") => self.globe_turn(num(2), num(3)),
            a if a.starts_with("globe:zoom:") => self.globe.zoom = (self.globe.zoom * num(2)).clamp(self.globe_least(), self.globe_most()),
            a if a.starts_with("globe:zoomto:") => self.globe.zoom = num(2).clamp(self.globe_least(), self.globe_most()),
            a if a.starts_with("globe:focus:") => {
                let name = &a["globe:focus:".len()..];
                match self.world.bodies.iter().position(|b| b.name.eq_ignore_ascii_case(name)) {
                    Some(k) => self.globe_focus(k, false),
                    None => self.note(format!("no body '{name}' on the map")),
                }
            }
            "globe:click" => self.globe_click(),
            // the next view; or one by its name, or by a picture it has
            "globe:mode" => {
                let v = self.globe_views();
                let k = v.iter().position(|v| *v == self.globe.page).map_or(0, |k| (k + 1) % v.len());
                self.globe_view(v[k]);
            }
            a if a.starts_with("globe:mode:") => {
                let name = &a["globe:mode:".len()..];
                if let Some(&v) = View::ALL.iter().find(|v| v.name().eq_ignore_ascii_case(name)) {
                    self.globe_view(v);
                } else if let Some(&m) = globe::Mode::ALL.iter().find(|m| m.name().eq_ignore_ascii_case(name)) {
                    if !self.globe.page.modes().contains(&m) {
                        self.globe_view(View::of(m));
                    }
                    self.globe.mode = m;
                } else {
                    self.note(format!("no map view '{name}'"));
                }
            }
            "globe:lay" => self.lay_act(""),
            a if a.starts_with("globe:lay:") => self.lay_act(&a["globe:lay:".len()..]),
            // (a place by its latitude and longitude, for films)
            a if a.starts_with("globe:site:") => {
                let d = globe::dir(num(2), num(3), self.globe.zeros[self.globe.body]);
                self.site_pick(self.globe.body, d);
                self.globe_go(Pick::Site);
            }
            a if a.starts_with("globe:do:") => {
                let words = &a["globe:do:".len()..];
                match self.globe_card().and_then(|c| c.acts.into_iter().find(|x| x.1 == words)) {
                    Some((a, _)) => self.globe_do(a),
                    None => self.note(format!("no key '{words}' on the map's card")),
                }
            }
            a if a.starts_with("globe:list:") => {
                let sh = self.globe_shown();
                let (lw, lh) = self.ui_size();
                let first = places::sheet(&sh, lw, lh).rows.start;
                self.globe.list = (first as f64 + num(2)).max(0.0) as usize;
            }
            a if a.starts_with("globe:pick:") => {
                let name = &a["globe:pick:".len()..];
                match self.globe_shown().rows.into_iter().find(|r| if let Pick::World(b) = r.pick { self.world.bodies[b].name.eq_ignore_ascii_case(name) } else { r.name.eq_ignore_ascii_case(name) }) {
                    Some(r) => self.globe_go(r.pick),
                    // (a moon behind its planet)
                    None if self.world.bodies.iter().any(|b| b.name.eq_ignore_ascii_case(name)) => self.globe_go(Pick::World(self.world.bodies.iter().position(|b| b.name.eq_ignore_ascii_case(name)).unwrap())),
                    None => self.note(format!("no '{name}' in the map's list")),
                }
            }
            _ => {}
        }
    }

    /// Body k's globe, whole (zoom 1); a body newly focused (or `fresh`, as the map opens) turned to where the player
    /// is when they are on it, else to its meridian, the focused one left as it was turned.
    fn globe_focus(&mut self, k: usize, fresh: bool) {
        let w = &self.world;
        if fresh || k != self.globe.body {
            let (lat, lon) = if w.frame_at(self.me.pos) == k { nav::geo(self.me.pos - w.bodies[k].centre, self.globe.zeros[k]) } else { (0.0, 0.0) };
            (self.globe.view.lat, self.globe.view.lon) = (lat.clamp(-89.0, 89.0), lon);
        }
        (self.globe.body, self.globe.zoom) = (k, 1.0);
    }

    /// A press on the globe (not on a button): a drag begins; it is a click if the pointer has not moved
    /// when it is let go (`globe_release`).
    pub(crate) fn globe_press(&mut self) {
        let (lw, lh) = self.ui_size();
        if places::sheet(&self.globe_shown(), lw, lh).covers(self.pointer) {
            return;
        }
        self.globe.drag = Some((self.pointer, false));
    }

    /// The wheel `y` notches up: the list scrolls under the pointer, else the globe comes nearer.
    pub(crate) fn globe_wheel(&mut self, y: f64) {
        if self.factory_wheel(y) {
            return;
        }
        let (lw, lh) = self.ui_size();
        if places::sheet(&self.globe_shown(), lw, lh).on_list(self.pointer) {
            // (a trackpad's small steps add up to rows)
            self.globe.wheel -= y * 2.0;
            let rows = self.globe.wheel.trunc();
            self.globe.wheel -= rows;
            return self.act(&format!("globe:list:{rows}"));
        }
        self.act(&format!("globe:zoom:{}", 1.25f64.powf(y)));
    }

    /// The pointer moved to `to` (UI pixels): a drag turns the globe with it.
    pub(crate) fn globe_move(&mut self, to: (f32, f32)) {
        if let Some(((x, y), moved)) = self.globe.drag {
            let (dx, dy) = ((to.0 - self.pointer.0) as f64, (to.1 - self.pointer.1) as f64);
            let moved = moved || (to.0 - x).hypot(to.1 - y) > 4.0;
            self.globe.drag = Some(((x, y), moved));
            if moved {
                self.globe_turn(dx, dy);
            }
        }
    }

    /// A drag of (dx, dy) pixels: turns the shown globe, and in the system view all that is round it.
    fn globe_turn(&mut self, dx: f64, dy: f64) {
        let g = &mut self.globe;
        g.view.drag(dx, dy);
        if globe::system(g.zoom) {
            g.look = globe::turned(g.look, dx, dy);
        }
    }

    pub(crate) fn globe_release(&mut self) {
        if let Some((_, false)) = self.globe.drag.take() {
            self.globe_click();
        }
    }

    /// The thing of the list drawn nearest the pointer on the shown body, within 12 pixels.
    fn globe_mark_under(&self) -> Option<Pick> {
        let (b, g) = (self.globe.body, &self.globe);
        let (x, y) = (self.pointer.0 as f64, self.pointer.1 as f64);
        let far = |rel: DVec3| g.at(b, &g.view, rel).map(|(px, py)| (px - x).hypot(py - y)).filter(|d| *d < 12.0);
        // (every satellite is drawn, and those of a kind share a row)
        let sats = g.sats.iter().filter(|s| g.page == View::Launches && s.id != engine::orbit::PLANNED && s.orbit.body as usize == b).map(|s| (Pick::Sats(s.kind), s.orbit.at(&self.world, self.world.time) - self.world.bodies[b].centre));
        let rows = self.globe_things(b).into_iter().filter(|r| !matches!(r.pick, Pick::Finding(_) | Pick::Sats(_) | Pick::You)).filter_map(|r| Some((r.pick, r.at?)));
        crate::friends::under(rows.chain(sats).filter_map(|(p, rel)| Some((p, far(rel)?))))
    }

    /// Where a finding is drawn (ADR 0475) and half its blotch's width: the hole's reach, or enough to see; none in the system.
    fn globe_blotch(&self, f: &Finding) -> Option<(f32, f32, f32)> {
        let (b, g) = (self.globe.body, &self.globe);
        if globe::system(g.zoom) || f.at.body as usize != b {
            return None;
        }
        let body = &self.world.bodies[b];
        let r = (engine::survey::REACH * g.view.r / body.radius).max(8.0);
        g.at(b, &g.view, self.world.block_centre(f.at) - body.centre).map(|(x, y)| (x as f32, y as f32, r as f32))
    }

    /// The findings the map shows: the Land and Ore views'.
    fn globe_blotches(&self) -> Vec<(&Finding, Vec<u16>)> {
        if matches!(self.globe.page, View::Land | View::Ore) || self.globe.page == View::Travel && self.world_ahead() == Some(self.globe.body) { self.globe.blotches(self.globe.body) } else { Vec::new() }
    }

    /// The finding drawn nearest the pointer, within its blotch.
    fn globe_finding_under(&self) -> Option<&Finding> {
        // (a base in hand hides under its words)
        if self.lay_held().is_some() {
            return None;
        }
        let far = |f: &Finding| self.globe_blotch(f).map(|(x, y, r)| ((x - self.pointer.0).hypot(y - self.pointer.1), r));
        let near = self.globe_blotches().into_iter().filter_map(|(f, _)| far(f).filter(|d| d.0 < d.1 + 2.0).map(|d| (f, d.0)));
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0)
    }

    /// The system view's dots now (`globe::dots`): every body, then the sun.
    fn globe_dots(&self) -> Vec<globe::Dot> {
        let (g, w) = (&self.globe, &self.world);
        globe::dots(w, g.body, g.look, (g.view.cx, g.view.cy), g.view.r / w.bodies[g.body].radius)
    }

    /// A click at the pointer. System view: focuses a body (as near as it was, same px a metre); on the focused body's
    /// disc once its marks show, the globe. On the globe: a click picks the thing there (or none); a double click
    /// opens a waypoint's settings, or makes one on bare ground (survival: charted land only, ADR 0077) and opens it.
    fn globe_click(&mut self) {
        let (at, now) = (self.pointer, Instant::now());
        let last = self.globe.clicked.replace((at, now));
        let double = last.is_some_and(|((x, y), t)| (at.0 - x).hypot(at.1 - y) < 8.0 && (now - t).as_secs_f32() < crate::inventory::DOUBLE_S);
        if globe::system(self.globe.zoom) {
            let d = self.globe_dots();
            match globe::system_click(&d[..self.world.bodies.len()], self.globe.body, self.pointer.0 as f64, self.pointer.1 as f64, MARKS_PX) {
                globe::SystemClick::Globe => {}
                globe::SystemClick::Focus(k) if self.launches_chosen(k) => return,
                globe::SystemClick::Focus(k) => {
                    let (was, zoom) = (self.world.bodies[self.globe.body].radius, self.globe.zoom);
                    self.globe_focus(k, false);
                    self.globe.zoom = (zoom * self.world.bodies[k].radius / was).clamp(self.globe_least(), self.globe_most());
                    self.globe.picked = (self.globe.page == View::Travel).then_some(Pick::World(k));
                    return;
                }
                _ => return,
            }
        }
        if self.lay_click() {
            return;
        }
        // (the Factory view picks machines alone, by their rows)
        if self.factory_on() {
            return;
        }
        self.globe.picked = self.globe_mark_under().or_else(|| self.globe_finding_under().map(|f| Pick::Finding(f.at)));
        // (at a ship's helm the ground itself is a place to land)
        if self.globe.picked.is_none() && self.globe.page == View::Travel && !double {
            let b = self.globe.body;
            if let Some(d) = self.globe.pick(b, &self.globe.view, at.0 as f64, at.1 as f64).filter(|d| self.globe_charted(b, *d) || self.world_ahead() == Some(b)) {
                self.site_pick(b, d);
            }
        }
        // (a double click on anything but a waypoint makes none over it)
        if !double || self.globe.picked.is_some_and(|p| !matches!(p, Pick::Waypoint(_) | Pick::Site)) {
            return;
        }
        // (the next click begins anew)
        self.globe.clicked = None;
        if let Some(Pick::Waypoint(k)) = self.globe.picked {
            self.waypoint_from_list = false;
            return self.set_menu(Some(Menu::Waypoint(k)));
        }
        let b = self.globe.body;
        let Some(d) = self.globe.pick(b, &self.globe.view, at.0 as f64, at.1 as f64) else { return };
        if !matches!(self.globe.seen.get(b), Some(Some(_))) {
            return;
        }
        if !self.globe_charted(b, d) {
            self.notice(engine::notice::Notice::new(engine::notice::Tone::Care, "map", "That land is not charted yet", "Go and see it first"));
            return;
        }
        let body = &self.world.bodies[b];
        self.drop_waypoint(b, body.stand_point(d) - body.centre);
        self.open_new_waypoint();
    }

    /// Whether the player has the land at `d` from body `b`'s middle on its map.
    fn globe_charted(&self, b: usize, d: DVec3) -> bool {
        let (lat, lon) = nav::geo(d, self.globe.zeros[b]);
        self.creative || matches!(self.globe.seen.get(b), Some(Some(seen)) if seen.get(globe::texel(lat, lon, seen.size)))
    }

    /// The settings of the waypoint just made, picked on the map behind them.
    fn open_new_waypoint(&mut self) {
        let k = self.waypoints.len() - 1;
        self.globe.picked = Some(Pick::Waypoint(k));
        self.waypoint_from_list = false;
        self.set_menu(Some(Menu::Waypoint(k)));
    }

    /// The bodies the list has rows for, in its order, each with how deep a moon it is and how many moons of its own wait behind it
    /// (`globe::listed`). Kept beside the planet looked at's: a moon you or another player are on, the picked one, the one flown to, one
    /// with a ship, a drone or, in the Launches view, a gantry or a landing pad.
    fn globe_order(&self, on: &[Vec<String>]) -> Vec<(usize, usize, usize)> {
        let w = &self.world;
        let parents: Vec<usize> = w.bodies.iter().map(|b| b.parent).collect();
        let mut keep: Vec<usize> = (0..parents.len()).filter(|&b| !on[b].is_empty()).chain([w.frame_at(self.me.pos)]).collect();
        keep.extend(self.helm.and_then(|h| Goal::of(h.to?).body()).map(|b| b as usize));
        keep.extend(if let Some(Pick::World(b)) = self.globe.picked { Some(b) } else { None });
        // (and those with something of this view on them)
        match self.globe.page {
            View::Launches => keep.extend(self.launches_worlds()),
            View::Factory => keep.extend(self.alarms.list.iter().map(|a| a.body as usize)),
            View::Land | View::Travel => keep.extend(self.globe.places.iter().filter(|p| p.what != What::Station && !(drone(p) && self.globe.page == View::Travel)).map(|p| p.body as usize)),
            _ => {}
        }
        let shown = globe::listed(&parents, self.globe.body, &keep);
        let hidden = |b: usize| (0..parents.len()).filter(|&i| parents[i] == b && !shown[i]).count();
        globe::order(&w.bodies.iter().map(|b| (b.parent, b.orbit)).collect::<Vec<_>>()).into_iter().filter(|b| shown[b.0]).map(|(b, d)| (b, d, hidden(b))).collect()
    }

    /// What the list has of world `b` in this view, nearest first within a kind: you, the friends, home, the station and the ships, the satellites, the
    /// finds, the waypoints.
    fn globe_things(&self, b: usize) -> Vec<Row> {
        let (g, w) = (&self.globe, &self.world);
        let travel = g.page == View::Travel;
        let row = |pick: Pick, name: String, note: String, icon: ([f32; 3], usize), at: DVec3| Row { pick, name, tint: None, note: (note, GREY), icon: Some(icon), depth: 1, at: Some(at) };
        let far = |rel: DVec3| self.far_from(b, rel).map_or(String::new(), nav::far_text);
        // (the ones a distance apart sorted by it)
        let near = |mut v: Vec<(f64, Row)>| {
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v.into_iter().map(|r| r.1)
        };
        let mut out = Vec::new();
        if w.frame_at(self.me.pos) == b {
            out.push(row(Pick::You, "You".into(), String::new(), ([1.0, 0.85, 0.2], 3), self.me.pos - w.bodies[b].centre));
        }
        if g.page == View::Factory {
            return out;
        }
        if matches!(g.page, View::Land | View::Travel) {
            out.extend(near(crate::friends::on(w, &g.others, g.id, b).into_iter().map(|(id, name, rel)| {
                (self.far_from(b, rel).unwrap_or(f64::INFINITY), row(Pick::Friend(id), name, far(rel), (crate::friends::colour(id), hud::PERSON), rel))
            }).collect()));
        }
        if g.page != View::Ore {
            out.extend(self.marks.iter().filter(|m| m.body == b).map(|m| row(Pick::Mark(m.colour), m.name.clone(), far(m.rel), (nav::colour(m.colour), m.icon), m.rel)));
        }
        if g.page == View::Launches {
            out.extend(self.launches_things(b));
        }
        if matches!(g.page, View::Land | View::Travel) {
            out.extend(g.places.iter().filter(|p| p.body as usize == b && (travel && !self.yarded() || p.what != What::Station) && !(travel && drone(p))).map(|p| self.globe_place(p)));
        }
        out.extend(g.places.iter().filter(|p| p.body as usize == b && self.launches_place(p.what)).map(|p| self.globe_place(p)));
        if travel {
            if let Some((_, rel)) = self.site_spot().filter(|s| s.0 == b) {
                out.push(row(Pick::Site, crate::site::NAME.into(), far(rel), ([GREEN[0], GREEN[1], GREEN[2]], 1), rel));
            }
        }
        if g.page == View::Launches {
            for pay in engine::orbit::PAYLOADS.iter() {
                let mut up = g.sats.iter().filter(|s| s.kind == pay.kind && s.orbit.body as usize == b && s.id != engine::orbit::PLANNED);
                if let Some(s) = up.next() {
                    let n = 1 + up.count();
                    out.push(row(Pick::Sats(pay.kind), pay.name.clone(), if n > 1 { format!("x{n}") } else { String::new() }, (ORBITS, 2), s.orbit.at(w, w.time) - w.bodies[b].centre));
                }
            }
        }
        if g.page == View::Ore {
            out.extend(near(g.blotches(b).into_iter().map(|(f, _)| {
                let rel = w.block_centre(f.at) - w.bodies[b].centre;
                let name = if f.ores.is_empty() { "nothing".to_string() } else { f.ores.iter().map(|o| o.gives.as_str()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(", ") };
                let c = f.ores.first().and_then(|o| BLOCKS.get(o.block)).map_or([0.5; 3], |d| d.colour);
                (self.far_from(b, rel).unwrap_or(f64::INFINITY), row(Pick::Finding(f.at), name, far(rel), (if f.mined { c.map(|v| v * 0.5) } else { c }, 1), rel))
            }).collect()));
        }
        out.extend(near(self.waypoints.iter().enumerate().filter(|(_, p)| p.body == b).map(|(k, p)| {
            let c = nav::colour(p.colour).map(|v| if p.hidden { v * 0.45 } else { v });
            (self.waypoint_far(p).unwrap_or(f64::INFINITY), row(Pick::Waypoint(k), p.name.clone(), far(p.rel), (c, p.icon), p.rel))
        }).collect()));
        out
    }

    /// Whether you fly the ship `p`.
    fn globe_mine(&self, p: &engine::ship::Place) -> bool {
        self.globe.others.iter().any(|o| o.id == self.globe.id && o.name == p.pilot)
    }

    /// The list's row of a ship or the station.
    fn globe_place(&self, p: &engine::ship::Place) -> Row {
        let rel = glam::IVec3::from_array(p.at).as_dvec3();
        let (name, icon) = match p.pilot.as_str() {
            _ if p.what == What::Station => (STATION_NAME.to_string(), 1),
            _ if drone(p) => (self.drone_name(p), 2),
            _ if big_ship(p.id).is_some_and(|t| self.globe_way(t).is_some()) => ("Big ship".into(), 0),
            "" => ("Ship".into(), 0),
            _ if self.globe_mine(p) => ("Your ship".into(), 0),
            name => (format!("Ship, {name}"), 0),
        };
        let note = match p.what {
            What::Flies => "flying".into(),
            What::Docked => "docked".into(),
            What::Drone { .. } | What::Avatar { .. } if !p.pilot.is_empty() => "in use".into(),
            What::Drone { battery, .. } if battery < 100 => format!("{battery} %"),
            What::Avatar { covered: false, .. } => "no robots".into(),
            _ => self.far_from(p.body as usize, rel).map_or(String::new(), nav::far_text),
        };
        Row { pick: Pick::Place(p.id), name, tint: None, note: (note, GREY), icon: Some((SHIP, icon)), depth: 1, at: Some(rel) }
    }

    /// The name of drone `p`, numbered on its world as its console does.
    fn drone_name(&self, p: &engine::ship::Place) -> String {
        let player = |p: &engine::ship::Place| matches!(p.what, What::Avatar { .. });
        let n = self.globe.places.iter().filter(|o| drone(o) && player(o) == player(p) && o.body == p.body).position(|o| o.id == p.id).unwrap_or(0) + 1;
        format!("{} drone {n}", if player(p) { "Player" } else { "Camera" })
    }

    /// The card of drone `p`: where it is, its battery, and its view for who can have it.
    fn drone_card(&self, p: &engine::ship::Place, there: String) -> Option<Card> {
        let (mut lines, held, look) = match p.what {
            What::Drone { battery, home } => (
                vec![line(Sign::Spot, if home { "At its dock" } else { "Away from its dock" }, WHITE), line(Sign::Fuel, format!("Battery {battery} %"), if battery > 20 { GREEN } else { AMBER })],
                true,
                "Look through it",
            ),
            What::Avatar { home, covered } => (vec![line(Sign::Spot, if home { "Over its pad" } else { "Away from its pad" }, WHITE)], covered, "Take control"),
            _ => return None,
        };
        let mut acts = Vec::new();
        if !p.pilot.is_empty() {
            lines.push(line(Sign::Ape, p.pilot.clone(), WHITE));
        } else if !held {
            lines.push(line(Sign::Warn, "No robot station reaches its pad", AMBER));
            lines.push(line(Sign::Do, "Set one up within 32 m of it", WHITE));
        } else if self.relayed(p.body) || self.globe.console {
            acts.push((Act::Look, look.to_string()));
        } else {
            lines.push(line(Sign::Warn, "Go to a drone console to use it", AMBER));
            lines.push(line(Sign::Do, "Or send up a relay satellite", WHITE));
        }
        lines.push(line(Sign::Do, there, GREY));
        Some(Card { title: self.drone_name(p), lines, acts, pic: None })
    }

    /// Where a thing of the map is: its world, and from that world's centre. A satellite of a kind: one over the world looked at, if there is.
    pub(crate) fn globe_spot(&self, pick: Pick) -> Option<(usize, DVec3)> {
        let (g, w) = (&self.globe, &self.world);
        let on = |b: usize, rel: DVec3| (b < w.bodies.len()).then_some((b, rel));
        match pick {
            Pick::World(_) => None,
            Pick::You => Some(w.whereabouts(self.me.pos)),
            Pick::Friend(id) => crate::friends::spot(w, &g.others, id),
            Pick::Site => self.site_spot(),
            Pick::Mark(k) => self.marks.iter().find(|m| m.colour == k).and_then(|m| on(m.body, m.rel)),
            Pick::Waypoint(k) => self.waypoints.get(k).and_then(|p| on(p.body, p.rel)),
            Pick::Finding(at) => w.bodies.get(at.body as usize).map(|b| (at.body as usize, w.block_centre(at) - b.centre)),
            Pick::Place(id) => g.places.iter().find(|p| p.id == id).and_then(|p| on(p.body as usize, glam::IVec3::from_array(p.at).as_dvec3())),
            Pick::Gantry(b) | Pick::Pad(b) => self.launches_spot(b),
            Pick::Flight(..) | Pick::Alarm(..) => None,
            Pick::Sats(kind) => {
                let s = g.sats.iter().filter(|s| s.kind == kind).min_by_key(|s| s.orbit.body as usize != g.body)?;
                w.bodies.get(s.orbit.body as usize).map(|b| (s.orbit.body as usize, s.orbit.at(w, w.time) - b.centre))
            }
        }
    }

    /// Where the ship flown can go, as the server last said it, and whether it is set to go there.
    fn globe_way(&self, to: u16) -> Option<(&engine::ship::Way, bool)> {
        let h = self.helm.filter(|h| h.bag.is_none())?;
        let v = self.ways.list.iter().find(|v| v.to == to)?;
        let bound = h.to.map(Goal::of).is_some_and(|g| g == Goal::of(to) || g.body() == Some(to)) && (h.dock == Dock::Away || to != STATION);
        Some((v, bound))
    }

    /// Whether the ship flown is of a shipyard, its station (ADR 0616), and what the map calls that.
    fn yarded(&self) -> bool {
        self.helm.is_some_and(|h| h.yard)
    }
    fn port_name(&self) -> &'static str {
        if self.yarded() { "Shipyard" } else { STATION_NAME }
    }

    /// The word beside a world or the station at a ship's helm: how long it takes, or what is missing.
    fn globe_note(&self, to: u16) -> Option<(String, [f32; 4])> {
        let (v, bound) = self.globe_way(to)?;
        Some(if bound { ("On the way".into(), hud::CYAN) } else { (v.short.clone(), places::tints(v).1) })
    }

    /// The colour of its name there; none: no ship is flown.
    fn globe_tint(&self, to: u16) -> Option<[f32; 4]> {
        // (white where the ship is going, and until the server has answered)
        self.goes_places().then(|| self.globe_way(to).filter(|(_, bound)| !bound).map_or(WHITE, |(v, _)| places::tints(v).0))
    }

    /// All the map's page shows now.
    pub(crate) fn globe_shown(&self) -> Shown {
        let (g, w) = (&self.globe, &self.world);
        // each world's name, and how many players are on it when any are
        let on = globe::players_on(w, &g.others, g.id);
        let mut rows = Vec::new();
        let goals = if g.page == View::Launches { self.launches_goals() } else { None };
        // (a destination being picked, the list has the worlds in reach alone)
        let order = if goals.is_none() { self.globe_order(&on) } else { Vec::new() };
        for (b, depth, moons) in order {
            let name = if on[b].is_empty() { w.bodies[b].name.clone() } else { format!("{} ({})", w.bodies[b].name, on[b].len()) };
            let ships = g.places.iter().filter(|p| p.body as usize == b && p.what != What::Station && !drone(p)).count();
            let note = match (g.page, ships) {
                (View::Launches, _) => self.launches_note(b),
                (View::Travel, _) if self.goes_places() => self.globe_note(b as u16).unwrap_or_default(),
                (View::Travel, 1) => ("1 ship".into(), GREY),
                (View::Travel, n) if n > 1 => (format!("{n} ships"), GREY),
                _ => Default::default(),
            };
            // (its moons, one click away)
            let note = match moons {
                0 => note,
                _ if !note.0.is_empty() => note,
                1 => ("1 moon".into(), GREY),
                n => (format!("{n} moons"), GREY),
            };
            let tint = if g.page == View::Travel { self.globe_tint(b as u16) } else { None };
            rows.push(Row { pick: Pick::World(b), name, tint, note, icon: None, depth, at: None });
            if g.page == View::Factory {
                rows.extend(self.alarm_rows(b, depth + 1));
            }
            // (the station is always listed: a ship may go there from any world)
            // (and at a helm the big ships it may dock on)
            let docks = |id: u64| id == STATION_ID && !self.yarded() || big_ship(id).is_some_and(|t| self.globe_way(t).is_some());
            let things = if b == g.body { self.globe_things(b) } else { g.places.iter().filter(|p| docks(p.id) && p.body as usize == b && g.page == View::Travel).map(|p| self.globe_place(p)).collect() };
            rows.extend(things.into_iter().map(|r| {
                let to = match r.pick {
                    Pick::Place(STATION_ID) => Some(STATION),
                    Pick::Place(id) => big_ship(id),
                    _ => None,
                };
                let to = to.filter(|_| g.page == View::Travel);
                let note = to.and_then(|t| self.globe_note(t)).unwrap_or(r.note);
                Row { depth: depth + 1, tint: to.and_then(|t| self.globe_tint(t)), note, ..r }
            }));
        }
        rows.extend(goals.into_iter().flatten());
        // (a pilot is told what a station takes while there is none)
        if let Some(note) = self.globe_note(STATION).filter(|_| g.page == View::Travel && (self.yarded() || !g.places.iter().any(|p| p.id == STATION_ID))) {
            rows.push(Row { pick: Pick::Place(STATION_ID), name: self.port_name().into(), tint: self.globe_tint(STATION), note, icon: Some((SHIP, 1)), depth: 0, at: None });
        }
        let ores = if g.page == View::Ore { g.ores(g.body).into_iter().map(|o| o.0).collect() } else { Vec::new() };
        // (the legend is at most this high: three rows of provinces)
        let foot = if g.mode.picture() == globe::Mode::Terrain { 0.0 } else { 210.0 };
        let panel = self.factory_on().then(|| self.factory_layout(self.ui_size().0, self.ui_size().1)).map(|l| (l.frame, l.keys(self.factory_told()).into_iter().map(|k| k.1).collect()));
        Shown { views: self.globe_views(), view: g.page, ores, rows, scroll: g.list, card: self.globe_card().filter(|_| g.page != View::Factory), panel, foot, alarms: self.alarms.list.len() }
    }

    /// The card of what is picked; at a helm with nothing picked, what to do.
    fn globe_card(&self) -> Option<Card> {
        let (g, w) = (&self.globe, &self.world);
        let far = |body: usize, rel: DVec3| self.far_from(body, rel).map_or(String::new(), |m| format!("{} away", nav::far_text(m)));
        let act = |a: Act, s: &str| (a, s.to_string());
        // (at a ship's helm a place has a key that lands there)
        let land = |b: usize| if g.page == View::Travel && self.site_key(b) { vec![act(Act::Land, "Land here")] } else { Vec::new() };
        let launches = g.page == View::Launches;
        if let Some(c) = self.lay_card() {
            return Some(c);
        }
        match g.picked {
            // (while a destination is picked, and of what this view alone has)
            None | Some(Pick::Gantry(_) | Pick::Pad(_) | Pick::Flight(..)) if launches => self.launches_card(),
            Some(Pick::World(_)) if launches => self.launches_card(),
            Some(Pick::Gantry(_) | Pick::Pad(_) | Pick::Flight(..) | Pick::Alarm(..)) => None,
            Some(Pick::Place(STATION_ID)) if launches => Some(Card { title: self.port_name().into(), lines: self.launches_station(), acts: Vec::new(), pic: Some(0) }),
            None if self.goes_places() && g.page == View::Travel => Some(Card { title: "Where to?".into(), lines: self.globe_busy().unwrap_or(vec![line(Sign::Bare, if self.flies() { "Pick a world" } else { "The pilot picks" }, WHITE), line(Sign::Bare, "Yellow: one way", YELLOW), line(Sign::Bare, "Grey: out of reach", DIM)]), ..Default::default() }),
            None | Some(Pick::You) => None,
            Some(Pick::Friend(id)) => {
                let (b, rel) = self.globe_spot(Pick::Friend(id))?;
                let name = g.others.iter().find(|o| o.id == id)?.name.clone();
                let lines = vec![line(Sign::Ape, format!("On {}", w.bodies[b].name), WHITE), line(Sign::Do, far(b, rel), GREY)];
                let there = (self.creative || self.spectator).then(|| act(Act::Goto, "Go there"));
                let acts = land(b).into_iter().chain(there).chain([act(Act::Mark, "Make a waypoint")]).collect();
                Some(Card { title: name, lines, acts, pic: None })
            }
            Some(Pick::Site) => {
                let (b, rel) = self.site_spot()?;
                let (mut lines, acts) = self.site_way();
                lines.push(line(Sign::Do, far(b, rel), GREY));
                lines.extend(self.site_line());
                Some(Card { title: format!("{} on {}", crate::site::NAME, w.bodies[b].name), lines, acts, pic: None })
            }
            Some(Pick::World(b)) => {
                let (mut lines, acts) = self.globe_trip(b as u16, "Needs a ship");
                let body = w.bodies.get(b)?;
                if w.frame_at(self.me.pos) == b && self.helm.is_none() {
                    lines = vec![line(Sign::Spot, "You are here", GREY)];
                }
                if body.gas && !lines.iter().any(|l| places::ground(&l.text)) {
                    lines.push(line(Sign::Warn, "No ground to land on", AMBER));
                }
                if self.world_ahead() == Some(b) && !body.gas {
                    lines.push(line(Sign::Do, "Click ground to scan it", WHITE));
                }
                lines.extend(self.globe_air(b));
                lines.extend(places::nature(w, b));
                lines.extend(places::weather(w, b));
                lines.splice(0..0, w.rows.get(b).and_then(places::saying));
                Some(Card { title: body.name.clone(), lines, acts, pic: Some(b + 1) })
            }
            Some(Pick::Place(STATION_ID)) => {
                let (lines, acts) = self.globe_trip(STATION, "Needs a ship or a crew capsule");
                Some(Card { title: self.port_name().into(), lines, acts, pic: Some(0) })
            }
            Some(Pick::Place(id)) => {
                let p = g.places.iter().find(|p| p.id == id)?;
                let there = far(p.body as usize, glam::IVec3::from_array(p.at).as_dvec3());
                if drone(p) {
                    return self.drone_card(p, there);
                }
                let on = w.bodies.get(p.body as usize).map_or("", |b| b.name.as_str());
                let does = match p.what {
                    What::Docked => "Docked".to_string(),
                    What::Flies => format!("Flying near {on}"),
                    _ => format!("On {on}"),
                };
                let mut lines = vec![line(Sign::Spot, does, WHITE)];
                if !p.pilot.is_empty() && !self.globe_mine(p) {
                    lines.push(line(Sign::Ape, p.pilot.clone(), WHITE));
                }
                lines.push(line(Sign::Do, there, GREY));
                if let Some(to) = big_ship(id).filter(|t| self.globe_way(*t).is_some()) {
                    let (more, acts) = self.globe_trip(to, "");
                    lines.extend(more);
                    return Some(Card { title: "Big ship".into(), lines, acts, pic: None });
                }
                let mut acts = if p.what == What::Stands && !self.globe_mine(p) { land(p.body as usize) } else { Vec::new() };
                acts.extend((p.what == What::Stands).then(|| act(Act::Mark, "Make a waypoint")));
                Some(Card { title: if self.globe_mine(p) { "Your ship" } else { "Ship" }.into(), lines, acts, pic: None })
            }
            Some(Pick::Mark(k)) => {
                let m = self.marks.iter().find(|m| m.colour == k)?;
                let what = match m.colour {
                    nav::DEATH_K => "What you dropped lies here",
                    nav::FIND_K => self.find.map_or("", |f| f.kind.holds()),
                    _ => "You wake up here",
                };
                Some(Card { title: m.name.clone(), lines: vec![line(Sign::Spot, what, WHITE), line(Sign::Do, far(m.body, m.rel), GREY)], acts: land(m.body), pic: None })
            }
            Some(Pick::Waypoint(k)) => {
                let p = self.waypoints.get(k)?;
                let mut lines = vec![line(Sign::Do, far(p.body, p.rel), WHITE)];
                if p.hidden {
                    lines.push(line(Sign::Bare, "Hidden outside the map", GREY));
                }
                let acts = land(p.body).into_iter().chain([act(Act::Edit, "Edit"), act(Act::Share, "Share with friends"), act(Act::Hide, if p.hidden { "Show it" } else { "Hide it" }), act(Act::Delete, "Delete")]).collect();
                Some(Card { title: p.name.clone(), lines, acts, pic: None })
            }
            Some(Pick::Finding(at)) => {
                let f = g.findings.iter().find(|f| f.at == at)?;
                let body = at.body as usize;
                let mut lines = vec![line(Sign::Do, far(body, w.block_centre(at) - w.bodies.get(body)?.centre), GREY)];
                lines.extend(f.ore_lines().into_iter().map(|l| line(Sign::Bare, l, WHITE)));
                lines.push(line(Sign::Bare, TOP_DOWN, hud::CYAN));
                lines.extend(f.layer_lines().into_iter().map(|l| line(Sign::Bare, l, GREY)));
                Some(Card { title: found_by(f), lines, acts: land(body).into_iter().chain([act(Act::Mined, if f.mined { "Not mined out" } else { "Mined out" }), act(Act::Mark, "Make a waypoint")]).collect(), pic: None })
            }
            Some(Pick::Sats(kind)) => {
                let pay = engine::orbit::of(kind);
                let n = g.sats.iter().filter(|s| s.kind == kind && s.orbit.body as usize == g.body && s.id != engine::orbit::PLANNED).count();
                (n > 0).then(|| Card { title: pay.name.clone(), lines: std::iter::once(line(Sign::Bare, pay.brief.as_str(), WHITE)).chain(self.launches_until(kind, g.body)).collect(), ..Default::default() })
            }
        }
    }

    /// What a ship between two worlds says, which nothing can be asked of.
    pub(crate) fn globe_busy(&self) -> Option<Vec<places::Line>> {
        let h = self.helm.filter(|h| h.eta > 0.0)?;
        let name = |b: usize| self.world.rows.get(b).map_or(String::new(), |r| r.name.clone());
        Some(vec![line(Sign::Do, ways::doing(&h, &name(self.world.near(self.me.pos)), |b| name(b as usize)), WHITE), line(Sign::Time, ways::clock(h.eta), WHITE)])
    }

    /// The card's words and key about a trip to `to` with the ship flown; `without`: what is said with none.
    pub(crate) fn globe_trip(&self, to: u16, without: &str) -> (Vec<places::Line>, Vec<(Act, String)>) {
        if !self.goes_places() {
            return (vec![line(Sign::Do, without, GREY)], Vec::new());
        }
        if let Some(s) = self.globe_busy() {
            return (s, Vec::new());
        }
        match self.globe_way(to) {
            None => (vec![line(Sign::Time, "...", GREY)], Vec::new()),
            // (a copilot reads the way there, and sends the ship nowhere)
            Some((_, true)) if !self.flies() => (vec![line(Sign::Do, "On the way", hud::CYAN)], Vec::new()),
            Some((_, true)) => (vec![line(Sign::Do, "On the way", hud::CYAN)], vec![(Act::Stop, "Call it off".into())]),
            Some((v, _)) if v.can == Can::Go && self.flies() => (places::trip(v), vec![(Act::Fly(to), places::go(v).into())]),
            Some((v, _)) => (places::trip(v), Vec::new()),
        }
    }

    /// What the air of world `b` does to an ape without a suit; nothing when it is fit to breathe or a suit is worn (`globe::air_lines`).
    fn globe_air(&self, b: usize) -> Option<places::Line> {
        if engine::items::suit_worn(&self.inv).is_some() {
            return None;
        }
        let gases = match self.globe.totals.iter().find(|t| t.body as usize == b) {
            Some(t) => t.air.map(|a| a.gases()),
            None => self.world.rows.get(b).and_then(|r| r.gases),
        };
        match globe::air_lines(gases.as_ref(), 0.0).into_iter().map(|l| l.1).max() {
            _ if gases.is_none() => Some(line(Sign::Warn, "No air: wear a suit", RED)),
            Some(globe::Safe::Deadly) => Some(line(Sign::Warn, "Deadly air: wear a suit", RED)),
            Some(globe::Safe::Hard) => Some(line(Sign::Warn, "Air is hard to breathe", AMBER)),
            _ => None,
        }
    }

    /// A row of the list clicked: a world's globe, or the globe turned to a thing on it and its card.
    fn globe_go(&mut self, pick: Pick) {
        if let Pick::Alarm(b, id) = pick {
            return self.alarm_go(b, id);
        }
        if let Pick::World(b) = pick {
            if self.launches_chosen(b) {
                return;
            }
            self.globe_focus(b, false);
            self.globe.picked = (self.globe.page == View::Travel).then_some(pick);
            // (the last world's things leave the list: what is clicked stays on it)
            let k = self.globe_shown().rows.iter().position(|r| r.pick == pick).unwrap_or(0);
            self.globe.list = self.globe.list.min(k);
            return;
        }
        self.globe.picked = Some(pick);
        // (a station not built yet has a card and no place)
        let Some((b, rel)) = self.globe_spot(pick) else { return };
        // (as near as it was, when it was a globe)
        let zoom = if b == self.globe.body { self.globe.zoom.max(1.0) } else { 1.0 };
        self.globe_focus(b, false);
        let (lat, lon) = nav::geo(rel, self.globe.zeros[b]);
        (self.globe.view.lat, self.globe.view.lon, self.globe.zoom) = (lat.clamp(-89.0, 89.0), lon, zoom);
    }

    /// The thing of the list whose row is under the pointer.
    pub(crate) fn globe_row_under(&self) -> Option<Pick> {
        let (lw, lh) = self.ui_size();
        let (x, y) = self.pointer;
        let keys = places::sheet(&self.globe_shown(), lw, lh).keys;
        keys.into_iter().find_map(|k| if let Button::Go(p) = k.what { (x >= k.at[0] && x < k.at[0] + k.at[2] && y >= k.at[1] && y < k.at[1] + k.at[3]).then_some(p) } else { None })
    }

    /// Key k of the map's page (`places::sheet`).
    pub(crate) fn globe_button(&mut self, k: usize) {
        let (lw, lh) = self.ui_size();
        let Some(what) = places::sheet(&self.globe_shown(), lw, lh).keys.get(k).map(|k| k.what) else { return };
        match what {
            Button::View(v) => self.globe_view(v),
            Button::Mode(m) => self.globe.mode = m,
            // (the ore shown alone, pressed again: all of them)
            Button::Ore(k) => {
                let ore = self.globe.ores(self.globe.body).into_iter().nth(k).map(|o| o.0);
                self.globe.ore = ore.filter(|o| self.globe.ore.as_ref() != Some(o));
                // (no card of a find the map no longer shows)
                let shown = |at| self.globe.blotches(self.globe.body).iter().any(|f| f.0.at == at);
                if matches!(self.globe.picked, Some(Pick::Finding(at)) if !shown(at)) {
                    self.globe.picked = None;
                }
            }
            Button::Go(pick) => self.globe_go(pick),
            Button::Close => self.set_menu(None),
            Button::Here => {
                let at = self.me.pos;
                let body = self.world.frame_at(at);
                if body == INERTIAL {
                    self.notice(engine::notice::Notice::new(engine::notice::Tone::Care, "waypoint", "No waypoints in space", "Land somewhere first"));
                } else {
                    self.drop_waypoint(body, at - self.world.bodies[body].centre);
                    self.open_new_waypoint();
                }
            }
            Button::Panel(k) => self.factory_press(k),
            Button::Act(a) => self.globe_do(a),
        }
    }

    /// The card's key `a` pressed.
    fn globe_do(&mut self, a: Act) {
        let picked = self.globe.picked;
        match (a, picked) {
            (Act::Fly(_) | Act::Stop, _) => {
                self.link.send(ToServer::Bound(if let Act::Fly(to) = a { Some(to) } else { None }));
                self.set_menu(None);
            }
            (Act::Land, Some(pick)) => self.site_go(pick),
            (Act::Lay, _) => self.lay_open(),
            (Act::Done, _) => _ = self.lay_stop(),
            (Act::Look, Some(Pick::Place(id))) => self.link.send(ToServer::Drone(engine::drone::Order::Look(id))),
            (Act::Choose | Act::Back | Act::Knob(_) | Act::Now | Act::Pause | Act::Pad, _) => self.launches_do(a),
            (Act::Edit, Some(Pick::Waypoint(k))) => {
                self.waypoint_from_list = false;
                self.set_menu(Some(Menu::Waypoint(k)));
            }
            (Act::Share, Some(Pick::Waypoint(k))) => self.share_waypoint(k),
            (Act::Goto, Some(Pick::Friend(id))) => {
                if let Some(name) = self.globe.others.iter().find(|o| o.id == id).map(|o| o.name.clone()) {
                    self.link.send(ToServer::Chat(format!("/goto friend {name}")));
                    self.set_menu(None);
                }
            }
            (Act::Hide, Some(Pick::Waypoint(k))) => self.hide_waypoint(k),
            (Act::Delete, Some(Pick::Waypoint(k))) => self.remove_waypoint(k),
            (Act::Mined, Some(Pick::Finding(at))) => {
                if let Some(f) = self.globe.findings.iter().find(|f| f.at == at) {
                    self.link.send(ToServer::Mined(at, !f.mined));
                }
            }
            (Act::Mark, Some(pick)) => {
                if let Some((b, rel)) = self.globe_spot(pick) {
                    self.drop_waypoint(b, rel);
                    self.open_new_waypoint();
                }
            }
            _ => {}
        }
    }

    pub(crate) fn globe_items(&self) -> Vec<String> {
        let (lw, lh) = self.ui_size();
        places::sheet(&self.globe_shown(), lw, lh).keys.into_iter().map(|k| k.words).collect()
    }

    /// The mode's legend in the page's lower right: its ramp with its units, or its swatches.
    fn globe_legend(&self, p: &mut hud::Paint, lw: f32, lh: f32) {
        use globe::Mode;
        let (g, w) = (&self.globe, &self.world);
        let b = g.body;
        let live = if b == 0 { !self.sky.cur.is_empty() } else { self.far_sky.of(b).is_some() };
        let stops = self.globe_stops(b);
        let (lo, hi) = g.range[b];
        // the rock provinces the legend lists, by id (Rock mode's)
        let mut ids = 0..0;
        let (title, bar, unit, swatches): (&str, Vec<(f32, [f32; 3])>, &str, Vec<(String, [f32; 3])>) = match g.mode {
            Mode::Terrain | Mode::Factory => return,
            Mode::Height => ("Height over the sea", globe::height_stops(lo, hi, w.bodies[b].air), "m", Vec::new()),
            Mode::Heat if !w.bodies[b].air => ("The ground's surface, now", globe::DUST_HEAT.to_vec(), "C", globe::MELT_HEAT.iter().filter(|_| w.bodies[b].melts().iter().any(|m| !m.done(w.bodies[b].radius))).map(|m| (m.0.to_string(), m.1)).collect()),
            Mode::Heat => (if live { "Air at the ground, now" } else { "Air at the ground, the year's mean" }, stops.heat, "C", Vec::new()),
            Mode::Wind => ("Surface wind, now", stops.wind, "m/s", Vec::new()),
            Mode::Rain => (
                if live { "Rain and snow, now" } else { "Rain and snow, the year's mean" },
                globe::RAIN.to_vec(),
                "mm/h",
                vec![("clear".into(), globe::DRY), ("cloud".into(), globe::CLOUD)],
            ),
            Mode::Rock => {
                // the provinces the map holds: Terra's six, Luna's three, Mars's and Mercury's five each, none (a grey) on the rest
                let map = w.bodies[b].map().or(g.maps[b].as_ref());
                ids = match map {
                    Some(m) if engine::bake::luna::is(m.version) => 6..9,
                    Some(m) if engine::bake::mars::is(m.version) => 9..14,
                    Some(m) if engine::bake::venus::is(m.version) => {
                        let k = engine::bake::venus::province(engine::bake::venus::PLAIN) as usize;
                        k..k + 3
                    }
                    Some(m) if engine::bake::mercury::is(m.version) => engine::bake::rock::MERCURY_CRUST as usize..engine::bake::rock::MERCURY_JUMBLED as usize + 1,
                    Some(m) if engine::bake::crusts::is(m.version) => engine::bake::crusts::of(m.version).map_or(0..0, |c| c.rocks()),
                    Some(m) if !m.rock.is_empty() => 0..6,
                    _ => 0..0,
                };
                let names = ids.clone().map(|k| (engine::bake::rock::NAMES[k].to_string(), globe::rock_colour(k))).collect::<Vec<_>>();
                let names = if names.is_empty() { vec![("no provinces on this body".to_string(), globe::NONE)] } else { names };
                ("Rock provinces", Vec::new(), "", names)
            }
        };
        // a live mode with neither the server's air nor the map's year of it
        let none = g.mode.live() && !live && !(g.mode == Mode::Heat && !w.bodies[b].air) && (b != 0 || g.mode == Mode::Wind || w.bodies[b].map().is_none_or(|m| m.climate.is_none()));
        let line = if none { globe::no_air(&w.rows[b]) } else { String::new() };
        let (pw, cols, col) = legend_size(title, &line, swatches.iter().map(|s| s.0.as_str()), lw - 48.0);
        let rows = if none { 1 } else { usize::from(!bar.is_empty()) + swatches.len().div_ceil(cols) };
        let ph = 40.0 + 34.0 * rows as f32;
        let (x0, y0) = (lw - pw - 24.0, lh - ph - 60.0);
        p.rect(x0, y0, pw, ph, [0.08, 0.08, 0.11, 0.88], 0);
        p.text_px(x0 + 12.0, y0 + 10.0, title, [1.0, 1.0, 1.0, 0.95], hud::PX * 0.8);
        let ink = [0.85, 0.85, 0.9, 0.95];
        let mut y = y0 + 32.0;
        if none {
            p.text_px(x0 + 12.0, y, &line, ink, hud::SMALL);
            return;
        }
        if let (Some(a), Some(z)) = (bar.first(), bar.last()) {
            let (bx, bw) = (x0 + 12.0, pw - 24.0);
            for k in 0..64 {
                let c = globe::ramp(&bar, a.0 + (z.0 - a.0) * (k as f32 + 0.5) / 64.0).map(|v| v / 255.0);
                p.rect(bx + bw * k as f32 / 64.0, y, bw / 64.0 + 0.5, 10.0, [c[0], c[1], c[2], 1.0], 0);
            }
            let label = |v: f32| if v.abs() >= 100.0 || v == v.round() { format!("{v:.0}") } else if v.abs() < 0.1 { format!("{v:.2}") } else { format!("{v:.1}") };
            let (l, m, r) = (format!("{} {unit}", label(a.0)), label(0.5 * (a.0 + z.0)), format!("{} {unit}", label(z.0)));
            p.text_px(bx, y + 14.0, &l, ink, hud::PX * 0.8);
            p.text_px(bx + bw / 2.0 - hud::text_width(&m) * 0.4, y + 14.0, &m, ink, hud::PX * 0.8);
            p.text_px(bx + bw - hud::text_width(&r) * 0.8, y + 14.0, &r, ink, hud::PX * 0.8);
            y += 34.0;
        }
        for (k, (name, c)) in swatches.iter().enumerate() {
            let (sx, sy) = (x0 + 12.0 + (k % cols) as f32 * col, y + (k / cols) as f32 * 34.0);
            let c = c.map(|v| v / 255.0);
            p.rect(sx, sy, 14.0, 14.0, [c[0], c[1], c[2], 1.0], 0);
            p.text_px(sx + 20.0, sy + 1.0, name, ink, hud::PX * 0.8);
        }
        // the province under the pointer, on its swatch or on the globe, says what it is (bugs/2026-11-28_22-39-00)
        if ids.is_empty() {
            return;
        }
        let (px, py) = self.pointer;
        let on_swatch = (0..ids.len()).find(|&k| {
            let (sx, sy) = (x0 + 12.0 + (k % cols) as f32 * col, y + (k / cols) as f32 * 34.0);
            px >= sx && px < sx + col && py >= sy - 4.0 && py < sy + 22.0
        });
        let under = on_swatch.map(|k| ids.start + k).or_else(|| {
            let map = w.bodies[b].map().or(g.maps[b].as_ref())?;
            let d = g.pick(b, &g.view, px as f64, py as f64)?;
            globe::rock_at(map, engine::bake::grid::Grid::bare(map.m as usize, 1.0).locate(d) as usize).map(usize::from)
        });
        let Some(prov) = under.and_then(|k| engine::rock::ROCKS.provinces.get(k)).filter(|p| !p.about.is_empty()) else { return };
        let (tw, step) = (440.0, 8.0 * hud::SMALL + 4.0);
        let lines = hud::wrap(&prov.about, ((tw - 24.0) / (hud::ADV * hud::SMALL)) as usize);
        let (tx, bh) = (lw - tw - 24.0, 40.0 + lines.len() as f32 * step);
        let by = y0 - bh - 8.0;
        p.rect(tx, by, tw, bh, [0.08, 0.08, 0.11, 0.92], 0);
        p.text_px(tx + 12.0, by + 10.0, &prov.name, [1.0, 0.85, 0.45, 1.0], hud::PX * 0.8);
        for (k, l) in lines.iter().enumerate() {
            p.text_px(tx + 12.0, by + 34.0 + k as f32 * step, l, ink, hud::SMALL);
        }
    }

    /// The live air the map colours body `b` by, None before the server told of it.
    fn globe_live(&self, b: usize) -> Option<globe::Live> {
        if b == 0 { (!self.sky.cur.is_empty()).then(|| globe::Live::Home(self.sky.cur.clone())) } else { self.far_sky.of(b).map(|f| globe::Live::Far(f.0.clone())) }
    }

    /// The ramps of body `b`'s heat and wind, as its picture is drawn on.
    fn globe_stops(&self, b: usize) -> globe::Stops {
        self.far_sky.of(b).filter(|_| b != 0).map(|f| f.2.clone()).unwrap_or_default()
    }

    /// The wind's streaks over the focused globe in the wind mode: one every `STREAK_GAP` pixels where the globe is,
    /// from the server's column there, along the wind and as long as it is strong on its planet's ramp, its head bright.
    fn globe_streaks(&self, p: &mut hud::Paint, lw: f32, lh: f32) {
        const STREAK_GAP: f32 = 34.0;
        let (g, b) = (&self.globe, self.globe.body);
        if g.mode != globe::Mode::Wind || g.view.r < MARKS_PX {
            return;
        }
        let far = self.far_sky.of(b).filter(|_| b != 0);
        // (another planet's winds on its own ramp's scale, as many times Terra's)
        let scale = far.map_or(1.0, |f| f.2.wind[f.2.wind.len() - 1].0 / globe::WIND[globe::WIND.len() - 1].0);
        let wind_at = |d| match far {
            Some(f) => globe::sky_at(&f.0[..], d).map(|c| c.decode().2),
            None if b == 0 => globe::sky_at(&self.sky.cur, d).map(|c| engine::weather::decode(c).2),
            None => None,
        };
        let (v, zero, r) = (g.view, g.zeros[b], self.world.bodies[b].radius);
        let (nx, ny) = ((lw / STREAK_GAP) as usize, (lh / STREAK_GAP) as usize);
        for (i, j) in (0..nx * ny).map(|k| (k % nx, k / nx)) {
            let (x, y) = ((i as f32 + 0.5) * STREAK_GAP, (j as f32 + 0.5) * STREAK_GAP);
            let Some(d) = v.pick(x as f64, y as f64, zero) else { continue };
            let Some(wind) = wind_at(d) else { continue };
            let speed = wind[0].hypot(wind[1]) / scale;
            if speed < 0.5 {
                continue;
            }
            let along = crate::weather::wind_at(d, wind).normalize_or_zero();
            let (Some(a), Some(e)) = (g.at(b, &v, d * r), g.at(b, &v, (d + along * 0.01 / g.zoom).normalize() * r)) else { continue };
            let (dx, dy) = ((e.0 - a.0) as f32, (e.1 - a.1) as f32);
            let len = dx.hypot(dy).max(1e-3);
            let px = (8.0 + speed * 2.0).clamp(10.0, 30.0);
            let (ux, uy) = (dx / len, dy / len);
            let (ax, ay) = (a.0 as f32 - ux * px / 2.0, a.1 as f32 - uy * px / 2.0);
            for t in 0..(px / 2.0) as usize {
                let s = t as f32 * 2.0;
                p.rect(ax + ux * s - 1.0, ay + uy * s - 1.0, 2.0, 2.0, [1.0, 1.0, 1.0, 0.35 + 0.5 * s / px], 0);
            }
            p.rect(ax + ux * px - 2.0, ay + uy * px - 2.0, 4.0, 4.0, [1.0, 1.0, 1.0, 0.95], 0);
        }
    }

    /// The globe's page (`build`): the system when zoomed out past the globe, the focused globe, the marks on
    /// it, the buttons and what is under the pointer. Returns the buttons' boxes. `fwd` is where the player looks.
    pub(crate) fn globe_draw(&self, p: &mut hud::Paint, lw: f32, lh: f32, fwd: DVec3, season: (f64, f64)) -> Vec<[f32; 4]> {
        let (g, w) = (&self.globe, &self.world);
        let (b, zero, v) = (g.body, g.zeros[g.body], g.view);
        let body = &w.bodies[b];
        let s = v.r / body.radius;
        let sys = globe::system(g.zoom);
        let row = |i: usize| w.rows.get(i).map_or([0.7; 3], |r| r.colour);
        let shown = self.globe_shown();
        let sheet = places::sheet(&shown, lw, lh);
        // (opaque: the map covers the whole screen, and the world behind it is not drawn while it is open, ADR 0534)
        p.rect(0.0, 0.0, lw, lh, [0.02, 0.02, 0.05, 1.0], 0);
        let n = w.bodies.len();
        let dots = if sys { self.globe_dots() } else { Vec::new() };
        let ball = |p: &mut hud::Paint, d: &globe::Dot, c: [f32; 3]| p.rect((d.x - d.r) as f32, (d.y - d.r) as f32, 2.0 * d.r as f32, 2.0 * d.r as f32, [c[0], c[1], c[2], 1.0], GLYPH_DISC);
        let on_screen = |x: f64, y: f64, m: f64| x > -m && y > -m && x < lw as f64 + m && y < lh as f64 + m;
        if sys {
            // the orbits: each its body's colour, a line of 2 px dots a dot's width apart, clipped to the screen, round
            // its parent where it is now (made each frame, `globe::orbit`, so it runs through the body); a moon's too
            // small to tell from its planet is left out
            let c = w.pose(b, w.time).centre;
            let mut left = 12000;
            for i in 0..n {
                let line = globe::orbit(w, i, globe::ORBIT_POINTS);
                let parent = if w.bodies[i].parent == INERTIAL { w.sky.sun(w.time) } else { w.pose(w.bodies[i].parent, w.time).centre };
                let xy = |o: DVec3| {
                    let o = globe::seen_from(parent + o - c, g.look);
                    (v.cx + o.x * s, v.cy - o.y * s)
                };
                if line[0].length() * s < 8.0 {
                    continue;
                }
                let col = row(i);
                for k in 0..line.len() - 1 {
                    let Some((a, e)) = globe::clip(xy(line[k]), xy(line[k + 1]), (lw as f64, lh as f64)) else { continue };
                    let steps = (((e.0 - a.0).hypot(e.1 - a.1) / 2.0).ceil().max(1.0) as usize).min(left);
                    for t in 0..steps {
                        let u = t as f64 / steps as f64;
                        let (x, y) = (a.0 + (e.0 - a.0) * u, a.1 + (e.1 - a.1) * u);
                        p.rect(x as f32 - 1.0, y as f32 - 1.0, 2.0, 2.0, [col[0], col[1], col[2], 0.5], 0);
                    }
                    left -= steps;
                }
            }
        }
        // every body but the focused one, and the sun, the farthest first; those behind the focused one before it, the rest over it
        let mut order: Vec<usize> = (0..dots.len()).filter(|&i| i != b && on_screen(dots[i].x, dots[i].y, dots[i].r)).collect();
        order.sort_by(|&i, &j| dots[i].z.total_cmp(&dots[j].z));
        let (behind, before) = order.split_at(order.partition_point(|&i| dots[i].z <= 0.0));
        let balls = |p: &mut hud::Paint, of: &[usize]| of.iter().for_each(|&i| ball(p, &dots[i], if i == n { SUN } else { row(i) }));
        balls(p, behind);
        // the focused body: its picture once made, else a ball in its colour
        let picture = g.slots.get(b).is_some_and(Option::is_some) && g.got[b];
        if picture && v.r >= GLOBE_PX {
            let r = v.r as f32;
            p.rect(v.cx as f32 - r, v.cy as f32 - r, 2.0 * r, 2.0 * r, [1.0; 4], globe::GLYPH);
        } else {
            ball(p, &globe::Dot { x: v.cx, y: v.cy, r: v.r.max(globe::MIN_PX), z: 0.0 }, row(b));
        }
        balls(p, before);
        if !sys && g.asked[b] && !g.got[b] {
            p.text(v.cx as f32 - hud::text_width("drawing the map...") / 2.0, v.cy as f32, "drawing the map...", [1.0, 1.0, 1.0, 0.9]);
        }
        if sys {
            self.launches_draw(p, |i| dots.get(i).map(|d| (d.x as f32, d.y as f32)));
        }
        // a mark sits on the ground the shader draws, its relief included
        let at = |rel: DVec3| g.at(b, &v, rel).map(|(x, y)| (x as f32, y as f32));
        let marks = v.r >= MARKS_PX;
        if !sys {
            self.globe_streaks(p, lw, lh);
        }
        if marks {
            self.vents_draw(p, &at);
            self.quake_draw(p, &at);
            self.floods_draw(p, &at);
        }
        // the other players on this body, with their names
        for o in &g.others {
            let pos = DVec3::from_array(o.pos);
            if o.id == g.id || w.frame_at(pos) != b || !marks {
                continue;
            }
            if let Some((x, y)) = at(pos - body.centre) {
                let c = crate::friends::colour(o.id);
                hud::icon(p, x + 1.0, y + 1.0, 6.0, hud::PERSON, [0.0, 0.0, 0.0, 0.8]);
                hud::icon(p, x, y, 6.0, hud::PERSON, [c[0], c[1], c[2], 1.0]);
                p.text_px(x + 9.0, y - 6.0, &o.name, [1.0, 1.0, 1.0, 0.85], hud::SMALL);
            }
        }
        // the ground each satellite passes over in its next round (ADR 0611): dots a second or more apart, so far apart where it is fast, fading ahead
        // of it; the one planned at mission control in orange, three rounds of it
        for s in g.sats.iter().rev().filter(|s| s.orbit.body as usize == b && marks && (g.page == View::Launches)).take(TRACKS) {
            let planned = s.id == engine::orbit::PLANNED;
            let (n, rounds) = if planned { (360, 3.0) } else { (120, 1.0) };
            let c = if planned { [1.0, 0.62, 0.2] } else { [0.55, 0.78, 1.0] };
            // (the planned one as from its launch: over the ground that is the same whenever it is)
            let from = if planned { s.up } else { w.time };
            for k in 1..n {
                let u = k as f64 / n as f64;
                if let Some((x, y)) = at((s.orbit.at(w, from + u * rounds * s.orbit.period) - body.centre).normalize() * body.radius) {
                    p.rect(x.round() - 1.0, y.round() - 1.0, 3.0, 3.0, [c[0], c[1], c[2], 0.95 - 0.6 * u as f32], 0);
                }
            }
        }
        // the satellites over this side of the body ([draft]): a small blue square with its two wings, and its name
        for s in g.sats.iter().filter(|s| s.orbit.body as usize == b && marks && (g.page == View::Launches)) {
            if let Some((x, y)) = at(s.orbit.at(w, if s.id == engine::orbit::PLANNED { s.up } else { w.time }) - body.centre) {
                p.rect(x - 7.0, y - 2.0, 14.0, 4.0, [0.20, 0.38, 0.72, 1.0], 0);
                p.rect(x - 2.0, y - 3.0, 4.0, 6.0, [0.95, 0.78, 0.25, 1.0], 0);
                let name = &engine::orbit::of(s.kind).name;
                let name = if s.id == engine::orbit::PLANNED { format!("planned: {name}") } else { name.clone() };
                p.text_px(x + 10.0, y - 6.0, &name, [0.75, 0.87, 1.0, 0.9], hud::SMALL);
            }
        }
        // home, the ships and the station as the list has them (ADR 0608)
        let here = |r: &&Row| match r.pick {
            Pick::Mark(_) => true,
            Pick::Gantry(at) | Pick::Pad(at) => at.body as usize == b,
            Pick::Place(id) => g.places.iter().any(|p| p.id == id && p.body as usize == b),
            _ => false,
        };
        let me = (w.frame_at(self.me.pos) == b).then(|| at(self.me.pos - body.centre)).flatten();
        // (one who flies a ship is where it is: the two marks have one name between them, `you` below)
        let mut flies = false;
        // (ships, waypoints and you often stand at one spot, as at a base or the station: one name under the other)
        let mut names = Names::default();
        for r in shown.rows.iter().filter(here).filter(|_| marks) {
            if let (Some((x, y)), Some((c, kind))) = (r.at.and_then(at), r.icon) {
                let mine = matches!(r.pick, Pick::Place(id) if g.places.iter().any(|p| p.id == id && !drone(p) && self.globe_mine(p)));
                if mine && me.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < ONE_PX) {
                    flies = true;
                    continue;
                }
                hud::icon(p, x + 1.5, y + 1.5, 8.0, kind, [0.0, 0.0, 0.0, 0.8]);
                hud::icon(p, x, y, 8.0, kind, [c[0], c[1], c[2], 1.0]);
                names.write(p, x + 10.0, y - 8.0, &r.name, [c[0], c[1], c[2], 1.0]);
            }
        }
        // what the prospecting drills found (ADR 0475): a blotch in its ores' colours on a dark edge, faint once mined out; a hole that
        // met none is grey
        for (f, ores) in self.globe_blotches() {
            let Some((x, y, r)) = self.globe_blotch(f).filter(|&(x, y, r)| on_screen(x as f64, y as f64, r as f64)) else { continue };
            // (in the Travel view faint: a base may be laid out over it)
            let a = if f.mined || g.page == View::Travel { 0.3 } else { 1.0 };
            let c = r / 2.5;
            let cells = (0..25usize).map(|k| (k % 5, k / 5)).filter(|(i, j)| (i % 4, j % 4) != (0, 0));
            for (i, j) in cells.clone() {
                p.rect(x - r + i as f32 * c - 1.5, y - r + j as f32 * c - 1.5, c + 3.0, c + 3.0, [0.0, 0.0, 0.0, a], 0);
            }
            for (i, j) in cells {
                let m = ores.get((i + 2 * j) % ores.len().max(1)).and_then(|m| BLOCKS.get(*m));
                let [cr, cg, cb] = m.map_or([0.5; 3], |d| d.colour);
                // (a shade off its neighbour's, as an ore's block is speckled)
                let k = if (i * 3 + j * 5) % 4 == 0 { 0.8 } else { 1.0 };
                p.rect(x - r + i as f32 * c, y - r + j as f32 * c, c, c, [cr * k, cg * k, cb * k, a], 0);
            }
        }
        // (over the ores: they may lie right where one lands)
        self.site_draw(p, s, GLYPH_DISC, at);
        // the waypoints, each with how far it is (a hidden one faint, so it can be shown again; K's are the world's)
        if marks {
            for wp in self.waypoints.iter().filter(|wp| wp.body == b) {
                let a = if wp.hidden { 0.35 } else { 1.0 };
                if let Some((x, y)) = at(wp.rel) {
                    let c = nav::COLOURS[wp.colour % nav::COLOURS.len()];
                    hud::icon(p, x + 1.5, y + 1.5, 8.0, wp.icon, [0.0, 0.0, 0.0, 0.8 * a]);
                    hud::icon(p, x, y, 8.0, wp.icon, [c[0], c[1], c[2], a]);
                    let far = self.waypoint_far(wp).map_or(String::new(), |m| format!("  {}", nav::far_text(m)));
                    let t = format!("{}{far}", wp.name);
                    names.write(p, x + 10.0, y - 8.0, &t, [c[0], c[1], c[2], a]);
                }
            }
        }
        // you: a ring with a tail the way you look
        let mine = w.frame_at(self.me.pos);
        if mine == b && marks {
            let rel = self.me.pos - body.centre;
            if let Some((x, y)) = at(rel) {
                let up = rel.normalize();
                let ahead = (fwd - up * fwd.dot(up)).normalize_or_zero();
                if let Some((ax, ay)) = at(rel + ahead * body.radius * 0.02 / g.zoom) {
                    let (dx, dy) = (ax - x, ay - y);
                    let len = dx.hypot(dy).max(1e-3);
                    for k in 1..=4 {
                        let s = 8.0 + 5.0 * k as f32;
                        p.rect(x + dx / len * s - 3.0, y + dy / len * s - 3.0, 6.0, 6.0, [0.0, 0.0, 0.0, 0.8], 0);
                        p.rect(x + dx / len * s - 2.0, y + dy / len * s - 2.0, 4.0, 4.0, [1.0, 0.85, 0.2, 1.0], 0);
                    }
                }
                p.rect(x - 9.0, y - 9.0, 18.0, 18.0, [0.0, 0.0, 0.0, 0.7], 0);
                hud::icon(p, x, y, 8.0, 3, [1.0, 0.85, 0.2, 1.0]);
                names.write(p, x + 13.0, y - 8.0, if flies { "You, in your ship" } else { "You" }, [1.0, 0.85, 0.2, 1.0]);
            }
        }
        if sys {
            // every body's name, a moon on its planet named with it (`globe::labels`)
            let names: Vec<String> = w.bodies.iter().map(|b| b.name.clone()).chain(["Sun".to_string()]).collect();
            let width = |s: &str| (hud::text_width(s) * 0.75) as f64;
            for (d, l) in dots.iter().zip(globe::labels(&dots, &names, width)) {
                if let Some(l) = l.filter(|_| on_screen(d.x, d.y, d.r)) {
                    let (x, y) = ((d.x + d.r) as f32 + 5.0, d.y as f32 - 6.0);
                    p.text_px(x + 1.0, y + 1.0, &l, [0.0, 0.0, 0.0, 0.8], hud::SMALL);
                    p.text_px(x, y, &l, [0.92, 0.92, 0.96, 0.95], hud::SMALL);
                }
            }
            // every player: under each body's ball who is on it (the focused globe marks its own when it is large),
            // one out in space a dot where it is (the sky's frame), you a ring there
            for (i, names) in globe::players_on(w, &g.others, g.id).iter().enumerate() {
                let (Some(t), Some(d)) = (globe::crowd(names), dots.get(i)) else { continue };
                if (i == b && marks) || !on_screen(d.x, d.y, d.r) {
                    continue;
                }
                let ink = if names.iter().any(|n| n == "you") { [1.0, 0.85, 0.2, 0.95] } else { [1.0, 1.0, 1.0, 0.95] };
                let (x, y) = (d.x as f32 - 3.0, (d.y + d.r) as f32 + 6.0);
                p.rect(x - 1.0, y - 1.0, 8.0, 8.0, [0.0, 0.0, 0.0, 0.8], 0);
                p.rect(x, y, 6.0, 6.0, ink, 0);
                p.text_px(x + 10.0, y - 1.0, &t, ink, hud::SMALL);
            }
            let c = w.pose(b, w.time).centre;
            let xy = |pos: DVec3| {
                let x = globe::seen_from(w.to_inertial(pos) - c, g.look);
                ((v.cx + x.x * s) as f32, (v.cy - x.y * s) as f32)
            };
            for o in g.others.iter().filter(|o| o.id != g.id && w.frame_at(DVec3::from_array(o.pos)) == INERTIAL) {
                let (x, y) = xy(DVec3::from_array(o.pos));
                p.rect(x - 2.0, y - 2.0, 4.0, 4.0, [1.0, 1.0, 1.0, 1.0], 0);
            }
            if mine == INERTIAL {
                let (x, y) = xy(self.me.pos);
                p.rect(x - 7.0, y - 7.0, 14.0, 14.0, [0.0, 0.0, 0.0, 0.6], 0);
                hud::icon(p, x, y, 6.0, 3, [1.0, 0.85, 0.2, 1.0]);
                p.text_px(x - 8.0, y + 10.0, "you", [1.0, 0.85, 0.2, 0.95], hud::SMALL);
            }
        }
        // the page's keys, its list and its card (`places`), the body's name, and the place under the pointer in compass notation
        let ores = g.ores(b);
        let on = |k: Button| match k {
            Button::View(v) => v == g.page,
            Button::Mode(m) => m == g.mode,
            Button::Ore(k) => g.ore.as_ref() == ores.get(k).map(|o| &o.0),
            Button::Go(pick) => g.picked.filter(|_| g.page != View::Factory).map_or(pick == Pick::World(b), |p| p == pick),
            _ => false,
        };
        let ore = |k: usize| ores.get(k).and_then(|o| BLOCKS.get(o.1)).map_or([0.5; 3], |d| d.colour);
        if self.factory_on() {
            self.factory_spots(p, lw, lh);
        }
        places::draw(p, &shown, &sheet, self.pointer, on, ore, |p, k, x, y, px| {
            if let Some(Some(pic)) = self.ways.pics.get(k) {
                pic.draw(p, x, y, px);
            }
        });
        p.text_px(24.0, 20.0, &body.name, [1.0, 1.0, 1.0, 0.95], hud::PX * 1.5);
        if self.factory_on() {
            self.factory_draw(p, lw, lh, season);
        } else if !sys {
            self.globe_legend(p, lw, lh);
        }
        if !sys && g.page == View::Weather && shown.card.is_none() {
            // the body's air by volume and its liquids by kind, in the upper right under the tabs: the server's totals
            // (ADR 0333), the row's air until they come
            let told = g.totals.iter().find(|t| t.body as usize == b);
            let air = match told {
                Some(t) => t.air.map(|a| (a.gases(), a.warming())),
                None => w.rows.get(b).and_then(|r| r.gases).map(|g| (g, 0.0)),
            };
            let liquids = told.map_or_else(|| vec!["not told yet".to_string()], |t| globe::liquid_lines(&t.liquids)).into_iter().map(|l| (l, globe::Safe::Plain)).collect();
            let (pw, x0, step) = (240.0, lw - 264.0, 8.0 * hud::SMALL + 6.0);
            let mut y = 70.0;
            // the air's lines coloured by how they stand for an ape breathing it (`globe::Safe`)
            for (title, lines) in [("Air", globe::air_lines(air.as_ref().map(|a| &a.0), air.map_or(0.0, |a| a.1))), ("Liquids", liquids)] {
                let h = 36.0 + step * lines.len() as f32;
                p.rect(x0, y, pw, h, [0.08, 0.08, 0.11, 0.88], 0);
                p.text_px(x0 + 12.0, y + 10.0, title, [1.0, 1.0, 1.0, 0.95], hud::PX * 0.8);
                for (k, (l, safe)) in lines.iter().enumerate() {
                    p.text_px(x0 + 12.0, y + 34.0 + step * k as f32, l, safe.colour(), hud::SMALL);
                }
                y += h + 8.0;
            }
        }
        // the coordinates under the pointer are creative's, like those under the compass (ADR 0077)
        let under = g.pick(b, &v, self.pointer.0 as f64, self.pointer.1 as f64).filter(|_| self.creative && !sys).map(|d| format!("{} {}", body.name, nav::geo_text(nav::geo(d, zero))));
        let hint = if sys {
            "Drag to turn, click a world to go to it, wheel to come nearer."
        } else if g.page == View::Factory && !self.alarms.list.is_empty() {
            "Click a red line to go there, right click to let it go."
        } else if self.factory_on() {
            self.factory_foot(lw, lh)
        } else {
            "Drag to turn, wheel to come nearer."
        };
        // (the map covers the card that says a waypoint was shared)
        match self.notices.said("shared", std::time::Instant::now()) {
            Some((s, _)) => p.text(24.0, lh - 34.0, &s, [1.0, 0.85, 0.4, 1.0]),
            None => p.text(24.0, lh - 34.0, hint, [0.8, 0.8, 0.85, 0.85]),
        }
        if let Some(s) = under {
            p.text(lw - 24.0 - hud::text_width(&s), lh - 34.0, &s, [1.0, 1.0, 1.0, 0.95]);
        }
        // how waypoints are made and changed, beside a mouse with its left button lit
        // (where there is room for it between the list and the legend)
        if marks && g.page == View::Land && lw >= 1200.0 {
            let (w, h) = (380.0, 56.0);
            // (left of the legend on a narrow page)
            let (x, y) = (((lw - w) / 2.0).min(lw - 336.0 - w), lh - h - 44.0);
            p.rect(x, y, w, h, [0.08, 0.08, 0.11, 0.88], 0);
            p.rect(x + 14.0, y + 10.0, 24.0, 36.0, [0.85, 0.85, 0.9, 1.0], 0);
            p.rect(x + 16.0, y + 12.0, 20.0, 32.0, [0.15, 0.15, 0.2, 1.0], 0);
            p.rect(x + 16.0, y + 12.0, 9.0, 13.0, [0.35, 0.9, 0.4, 1.0], 0);
            p.rect(x + 16.0, y + 25.0, 20.0, 2.0, [0.85, 0.85, 0.9, 1.0], 0);
            p.rect(x + 25.0, y + 12.0, 2.0, 13.0, [0.85, 0.85, 0.9, 1.0], 0);
            p.text_px(x + 52.0, y + 12.0, "Double click: new waypoint", [0.35, 0.9, 0.4, 1.0], hud::PX * 0.8);
            p.text_px(x + 52.0, y + 33.0, "Click a thing: what it is", [0.9, 0.9, 0.95, 1.0], hud::PX * 0.8);
        }
        // the finding under the pointer: who found it, its ores and its rock
        if let Some(f) = self.globe_finding_under().filter(|f| self.globe.drag.is_none() && (sheet.cut || g.picked != Some(Pick::Finding(f.at))) && !sheet.covers(self.pointer)) {
            let lines = [vec![found_by(f)], f.ore_lines(), vec![TOP_DOWN.into()], f.layer_lines()].concat();
            let step = 8.0 * hud::SMALL + 6.0;
            let pw = lines.iter().map(|l| hud::text_width(l)).fold(0.0, f32::max) * hud::SMALL / hud::PX + 24.0;
            let ph = step * lines.len() as f32 + 14.0;
            let (x, y) = ((self.pointer.0 + 18.0).min(lw - pw - 4.0).max(4.0), (self.pointer.1 - ph - 8.0).max(4.0));
            p.rect(x, y, pw, ph, [0.08, 0.08, 0.11, 0.94], 0);
            for (k, l) in lines.iter().enumerate() {
                let ink = if k == 0 || k == 1 + f.ore_lines().len() { [0.95, 0.85, 0.45, 1.0] } else { [0.92, 0.92, 0.96, 1.0] };
                p.text_px(x + 12.0, y + 10.0 + step * k as f32, l, ink, hud::SMALL);
            }
        }
        if g.page == View::Travel {
            self.ways_ask();
        }
        sheet.keys.iter().map(|k| k.at).collect()
    }
}

/// The legend's width, and its swatches' columns and how far apart they stand: 300 wide with two columns, wider for a
/// title, a line or names that need it, one column where two are wider than `room`.
fn legend_size<'a>(title: &str, line: &str, names: impl Iterator<Item = &'a str>, room: f32) -> (f32, usize, f32) {
    let wide = |s: &str, px: f32| s.chars().count() as f32 * hud::ADV * px;
    let col = names.map(|n| wide(n, hud::PX * 0.8) + 32.0).fold(144.0, f32::max);
    let cols = if 12.0 + 2.0 * col <= room.max(300.0) { 2 } else { 1 };
    let pw = [300.0, wide(title, hud::PX * 0.8) + 24.0, wide(line, hud::SMALL) + 24.0, 12.0 + cols as f32 * col].into_iter().fold(0.0, f32::max);
    (pw, cols, col)
}

/// The moons' rock names ("titania bright crater") ran into each other, "the year's mean" off the window.
#[test]
fn the_legend_has_room_for_its_words() {
    assert_eq!(legend_size("Rock provinces", "", ["shield", "folded belt"].into_iter(), 1200.0), (300.0, 2, 144.0), "short names: as it was");
    let title = "Air at the ground, the year's mean";
    assert!(legend_size(title, "", std::iter::empty(), 1200.0).0 >= 24.0 + title.len() as f32 * hud::ADV * hud::PX * 0.8);
    for room in [592.0, 1200.0] {
        let (pw, cols, col) = legend_size("Rock provinces", "", engine::bake::rock::NAMES.into_iter(), room);
        for n in engine::bake::rock::NAMES {
            assert!(20.0 + n.chars().count() as f32 * hud::ADV * hud::PX * 0.8 < col, "'{n}' runs into the next");
        }
        assert!(pw <= room && 12.0 + cols as f32 * col <= pw, "{room}: {pw}");
    }
    assert_eq!(legend_size("Rock provinces", "", ["titania bright crater"].into_iter(), 400.0).1, 1, "a narrow window: one under the other");
}

#[cfg(test)]
mod tests {
    use super::Names;

    #[test]
    fn names_at_one_spot_stand_under_each_other() {
        let mut n = Names::default();
        assert_eq!(n.free(100.0, 50.0, 80.0), 50.0);
        assert_eq!(n.free(103.0, 50.0, 30.0), 67.0);
        assert_eq!(n.free(101.0, 52.0, 60.0), 84.0, "under both, though it began between them");
        assert_eq!(n.free(190.0, 50.0, 60.0), 50.0, "beside them it stays");
        assert_eq!(n.free(100.0, 20.0, 80.0), 20.0, "and over them");
    }
}
