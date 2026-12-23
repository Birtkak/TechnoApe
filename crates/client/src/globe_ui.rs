//! The globe map in the game (docs/design/navigation.md part 3, ADR 0077; the system view, ADR 0201, "The map
//! zooms out to the system"): M opens it as a menu page over the world. A drag turns the globe, the wheel zooms,
//! out past the whole globe into the system round the focused body (every body where the sky has it, its orbit,
//! its name); a double click on the globe makes a waypoint there and opens its settings, a click on
//! one picks it, to edit or delete (ADR 0476); a click on a body in the system focuses it; a button a body goes to its globe from any zoom. What it
//! draws comes from `globe.rs`; what the GPU gets from here is a 128-byte view a frame while it is open, the
//! pictures as they are made and the seen-masks when they changed.
use crate::app::App;
use crate::menu::Menu;
use crate::{globe, hud, nav};
use engine::blocks::BLOCKS;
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
const MARKS_PX: f64 = 40.0;
/// Columns worked out again a frame after edits (`globe::State::refresh`).
const TOPS_A_FRAME: usize = 64;
/// The sun's colour on the map.
const SUN: [f32; 3] = [1.0, 0.86, 0.45];

impl App {
    /// Every frame of play: marks what the player sees, starts and takes the pictures of the bodies whose maps are
    /// in, works out edited columns under a budget, and while the map is open hands the GPU its view and masks.
    pub(crate) fn globe_frame(&mut self) {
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
            for s in self.globe.sats.iter().filter(|s| s.kind == map.kind) {
                let i = s.orbit.body as usize;
                let b = &self.world.bodies[i];
                let rel = s.orbit.at(&self.world, self.world.time) - b.centre;
                if let Some(Some(seen)) = self.globe.seen.get_mut(i) {
                    if seen.mark(rel, self.globe.zeros[i], map.swath / b.radius) {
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
            if let Some(l) = self.world.lazy.get(b).and_then(Option::as_ref).filter(|l| !l.loaded) {
                let body = &self.world.bodies[b];
                let (row, seed, n, hash) = (self.world.rows[b].clone(), l.seed, body.n, l.hash);
                self.globe.ask_with(b, move || row.bake.as_ref()?.for_hash(seed, n, hash));
            }
        }
        // the focused body's picture in the mode shown, again as the air's columns land in a live one (Terra's sky alone)
        if self.menu == Some(Menu::Globe) {
            // an airless body's heat is its dust's under the sun now (bugs/2026-11-28_22-41-54), drawn again every 10 s
            let dusty = self.globe.mode == globe::Mode::Heat && !self.world.bodies[b].air;
            let stamp = if b == 0 && !dusty { self.sky.stamp() } else if dusty { (self.world.time / 10.0).floor() } else { 0.0 };
            if self.globe.stale(b, stamp) {
                if let Some(m) = self.world.bodies[b].map().cloned().or_else(|| self.globe.maps[b].clone()) {
                    let sky = (b == 0 && self.globe.mode.live() && !self.sky.cur.is_empty()).then(|| self.sky.cur.clone());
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
        let mid = if g.mode == globe::Mode::Factory && !globe::system(g.zoom) { (lw - crate::factory::W + 200.0) * 0.5 } else { lw * 0.5 };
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

    /// The globe of the body the player is at.
    pub(crate) fn globe_open(&mut self) {
        (self.globe.picked, self.globe.finding) = (None, None);
        let on = self.world.frame_at(self.me.pos);
        self.globe_focus(if on < self.world.bodies.len() { on } else { 0 }, true);
        self.set_menu(Some(Menu::Globe));
    }

    /// The globe's inputs (`act`): map opens or closes (at a ship's helm the worlds it can fly to, `ways`); globe:spin:dx:dy turns it as a drag of that many px;
    /// globe:zoom:f zooms by f; globe:zoomto:z sets zoom (1 whole globe, under 1 the system, 0 the whole system);
    /// globe:focus:<body> goes to that body's globe; globe:click clicks at the pointer (acts=).
    pub(crate) fn globe_act(&mut self, a: &str) {
        let num = |k: usize| a.split(':').nth(k).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        match a {
            "map" if self.menu == Some(Menu::Globe) => self.set_menu(None),
            "map" if self.menu == Some(Menu::Ways) || self.menu.is_none() && !self.texting() && self.helm.is_some() => self.ways_open(),
            "map" if self.menu.is_none() && !self.texting() => self.globe_open(),
            _ if self.menu != Some(Menu::Globe) => {}
            a if a.starts_with("globe:spin:") => self.globe.view.drag(num(2), num(3)),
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
            "globe:mode" => self.globe.mode = self.globe.mode.next(),
            a if a.starts_with("globe:mode:") => match globe::Mode::ALL.iter().find(|m| m.name().eq_ignore_ascii_case(&a["globe:mode:".len()..])) {
                Some(&m) => self.globe.mode = m,
                None => self.note(format!("no map mode '{}'", &a["globe:mode:".len()..])),
            },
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
        self.globe.drag = Some((self.pointer, false));
    }

    /// The pointer moved to `to` (UI pixels): a drag turns the globe with it.
    pub(crate) fn globe_move(&mut self, to: (f32, f32)) {
        if let Some(((x, y), moved)) = self.globe.drag {
            let (dx, dy) = ((to.0 - self.pointer.0) as f64, (to.1 - self.pointer.1) as f64);
            let moved = moved || (to.0 - x).hypot(to.1 - y) > 4.0;
            self.globe.drag = Some(((x, y), moved));
            if moved {
                self.globe.view.drag(dx, dy);
            }
        }
    }

    pub(crate) fn globe_release(&mut self) {
        if let Some((_, false)) = self.globe.drag.take() {
            self.globe_click();
        }
    }

    /// The waypoint drawn nearest the pointer on the shown body, within 12 pixels.
    fn globe_mark_under(&self) -> Option<usize> {
        let (b, g) = (self.globe.body, &self.globe);
        let (x, y) = (self.pointer.0 as f64, self.pointer.1 as f64);
        self.waypoints
            .iter()
            .enumerate()
            .filter(|(_, p)| p.body == b)
            .filter_map(|(k, p)| g.at(b, &g.view, p.rel).map(|(px, py)| (k, (px - x).hypot(py - y))))
            .filter(|(_, d)| *d < 12.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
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

    /// The finding drawn nearest the pointer, within its blotch.
    fn globe_finding_under(&self) -> Option<&Finding> {
        let far = |f: &Finding| self.globe_blotch(f).map(|(x, y, r)| ((x - self.pointer.0).hypot(y - self.pointer.1), r));
        let near = self.globe.blotches(self.globe.body).into_iter().filter_map(|(f, _)| far(f).filter(|d| d.0 < d.1 + 2.0).map(|d| (f, d.0)));
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0)
    }

    /// The picked finding while the map shows it, and its blotch.
    fn globe_found(&self) -> Option<(&Finding, (f32, f32, f32))> {
        if self.factory_on() {
            return None;
        }
        let at = self.globe.finding?;
        let f = self.globe.blotches(self.globe.body).into_iter().find(|f| f.0.at == at)?.0;
        self.globe_blotch(f).map(|b| (f, b))
    }

    /// The system view's dots now (`globe::dots`): every body, then the sun.
    fn globe_dots(&self) -> Vec<globe::Dot> {
        let (g, w) = (&self.globe, &self.world);
        globe::dots(w, g.body, (g.view.cx, g.view.cy), g.view.r / w.bodies[g.body].radius)
    }

    /// A click at the pointer. System view: focuses a body (as near as it was, same px a metre); on the focused body's
    /// disc once its marks show, the globe. On the globe: a click picks the waypoint there (or none); a double click
    /// opens its settings, or makes one on bare ground (survival: charted land only, ADR 0077) and opens it.
    fn globe_click(&mut self) {
        let (at, now) = (self.pointer, Instant::now());
        let last = self.globe.clicked.replace((at, now));
        let double = last.is_some_and(|((x, y), t)| (at.0 - x).hypot(at.1 - y) < 8.0 && (now - t).as_secs_f32() < crate::inventory::DOUBLE_S);
        if globe::system(self.globe.zoom) {
            let d = self.globe_dots();
            match globe::system_click(&d[..self.world.bodies.len()], self.globe.body, self.pointer.0 as f64, self.pointer.1 as f64, MARKS_PX) {
                globe::SystemClick::Globe => {}
                globe::SystemClick::Focus(k) => {
                    let (was, zoom) = (self.world.bodies[self.globe.body].radius, self.globe.zoom);
                    self.globe_focus(k, false);
                    self.globe.zoom = (zoom * self.world.bodies[k].radius / was).clamp(self.globe_least(), self.globe_most());
                    return;
                }
                _ => return,
            }
        }
        if self.factory_on() {
            return;
        }
        self.globe.picked = self.globe_mark_under();
        self.globe.finding = self.globe_finding_under().map(|f| f.at).filter(|_| self.globe.picked.is_none());
        // (a double click on a finding makes no waypoint over it)
        if !double || self.globe.finding.is_some() {
            return;
        }
        // (the next click begins anew)
        self.globe.clicked = None;
        if let Some(k) = self.globe.picked {
            self.waypoint_from_list = false;
            return self.set_menu(Some(Menu::Waypoint(k)));
        }
        let b = self.globe.body;
        let Some(Some(seen)) = self.globe.seen.get(b) else { return };
        let Some(d) = self.globe.pick(b, &self.globe.view, at.0 as f64, at.1 as f64) else { return };
        let (lat, lon) = nav::geo(d, self.globe.zeros[b]);
        if !self.creative && !seen.get(globe::texel(lat, lon, seen.size)) {
            self.note("That land is not charted yet: go and see it first".into());
            return;
        }
        let body = &self.world.bodies[b];
        self.drop_waypoint(b, body.stand_point(d) - body.centre);
        self.open_new_waypoint();
    }

    /// The settings of the waypoint just made, picked on the map behind them.
    fn open_new_waypoint(&mut self) {
        let k = self.waypoints.len() - 1;
        (self.globe.picked, self.globe.finding) = (Some(k), None);
        self.waypoint_from_list = false;
        self.set_menu(Some(Menu::Waypoint(k)));
    }

    /// The picked waypoint where the map shows it now: which, and its place on the page.
    fn globe_picked(&self) -> Option<(usize, (f32, f32))> {
        let (b, g) = (self.globe.body, &self.globe);
        // (the Factory view picks machines alone: no waypoint's buttons under its panel)
        let k = g.picked.filter(|_| !self.factory_on())?;
        let p = self.waypoints.get(k).filter(|p| p.body == b && g.view.r >= MARKS_PX)?;
        g.at(b, &g.view, p.rel).map(|(x, y)| (k, (x as f32, y as f32)))
    }

    /// The bodies in the buttons' order, each with how deep a moon it is: every body that circles the sun in row
    /// order, its moons (and theirs) under it.
    fn globe_order(&self) -> Vec<(usize, usize)> {
        globe::order(&self.world.bodies.iter().map(|b| b.parent).collect::<Vec<_>>())
    }

    /// The ores' buttons, their words and blocks; in the Factory view the rows of machines that stand still in their place.
    fn globe_ores(&self) -> Vec<(String, u16)> {
        if self.factory_on() {
            let n = self.factory_layout(self.ui_size().0, self.ui_size().1).stuck.len();
            return vec![(String::new(), 0); n];
        }
        self.globe.ores(self.globe.body)
    }

    /// What button `k` is, of a page of `bodies` bodies and `rows` of `globe_ores`.
    fn globe_what(&self, k: usize, bodies: usize, rows: usize) -> Option<globe::Button> {
        match globe::button(k, bodies, rows, self.globe_found().is_some()) {
            Some(globe::Button::Ore(k)) if self.factory_on() => Some(globe::Button::Stuck(k)),
            b => b,
        }
    }

    /// Button k of the globe's page (`globe::button`).
    pub(crate) fn globe_button(&mut self, k: usize) {
        use globe::Button;
        let order = self.globe_order();
        let ores = self.globe_ores();
        let found = self.globe_found().map(|(f, _)| (f.at, f.mined));
        match self.globe_what(k, order.len(), ores.len()) {
            Some(Button::Stuck(k)) => self.factory_click(k),
            // (the ore shown alone, pressed again: all of them)
            Some(Button::Ore(k)) => self.globe.ore = Some(ores[k].0.clone()).filter(|o| self.globe.ore.as_ref() != Some(o)),
            Some(Button::Mined) => {
                if let Some((at, mined)) = found {
                    self.link.send(engine::net::ToServer::Mined(at, !mined));
                }
            }
            Some(Button::Body(k)) => self.globe_focus(order[k].0, false),
            // (at a ship's helm the map's other page: the worlds to fly to, `ways`)
            Some(Button::Back) => if self.helm.is_some() { self.ways_open() } else { self.set_menu(None) },
            Some(Button::Waypoints) => {
                self.waypoints_back = Menu::Globe;
                self.set_menu(Some(Menu::Waypoints));
            }
            Some(Button::Edit) => {
                if let Some(k) = self.globe.picked {
                    self.waypoint_from_list = false;
                    self.set_menu(Some(Menu::Waypoint(k)));
                }
            }
            Some(Button::Delete) => {
                if let Some(k) = self.globe.picked.take() {
                    self.remove_waypoint(k);
                }
            }
            Some(Button::Here) => {
                let at = self.me.pos;
                let body = self.world.frame_at(at);
                if body == INERTIAL {
                    self.note("No waypoints out in space yet: land somewhere first".into());
                } else {
                    self.drop_waypoint(body, at - self.world.bodies[body].centre);
                    self.open_new_waypoint();
                }
            }
            Some(Button::Tab(m)) => self.globe.mode = m,
            None => {}
        }
    }

    pub(crate) fn globe_items(&self) -> Vec<String> {
        // each body's name, and how many players are on it when any are
        let on = globe::players_on(&self.world, &self.globe.others, self.globe.id);
        let named = |b: usize| match on[b].len() {
            0 => self.world.bodies[b].name.clone(),
            n => format!("{} ({n})", self.world.bodies[b].name),
        };
        let modes = globe::Mode::ALL.iter().map(|m| m.name().to_string());
        let mut words = globe::WORDS.map(String::from);
        if self.helm.is_some() {
            words[0] = "Where to fly".into();
        }
        self.globe_order().iter().map(|&(b, _)| named(b)).chain(words).chain(modes).chain(self.globe_ores().into_iter().map(|o| o.0)).chain(self.globe_picks()).collect()
    }

    /// The words of the buttons under what is picked: a finding's one, or a waypoint's two.
    fn globe_picks(&self) -> Vec<String> {
        match (self.globe_found(), self.globe_picked()) {
            (Some((f, _)), _) => vec![if f.mined { "Not mined out" } else { "Mined out" }.into()],
            (_, Some(_)) => globe::PICKED.map(String::from).into(),
            _ => Vec::new(),
        }
    }

    /// The buttons' boxes: a body's a row, a moon's indented under its planet, then `globe::WORDS`; then the modes' tabs in a row
    /// along the top, in the middle of a page `lw` wide; the ores' in rows under them; then those under what is picked.
    fn globe_boxes(&self, lw: f32, lh: f32) -> Vec<[f32; 4]> {
        let order = self.globe_order();
        let mut boxes: Vec<[f32; 4]> = order.iter().enumerate().map(|(k, &(_, d))| [24.0 + 18.0 * d as f32, 70.0 + 36.0 * k as f32, 200.0 - 18.0 * d as f32, 30.0]).collect();
        boxes.extend((0..globe::WORDS.len()).map(|k| [24.0, 78.0 + 36.0 * (order.len() + k) as f32, 248.0, 30.0]));
        let widths: Vec<f32> = globe::Mode::ALL.iter().map(|m| hud::text_width(m.name()) + 28.0).collect();
        let mut x = (lw - widths.iter().sum::<f32>() - 6.0 * (widths.len() - 1) as f32) / 2.0;
        for w in widths {
            boxes.push([x, 16.0, w, 30.0]);
            x += w + 6.0;
        }
        // (between the bodies' column and the air's)
        let (mut x, mut y) = (288.0, 52.0);
        if self.factory_on() {
            boxes.extend(self.factory_layout(lw, lh).stuck);
        }
        for (o, _) in self.globe_ores().into_iter().filter(|_| !self.factory_on()) {
            let w = hud::text_width(&o) + 48.0;
            if x + w > lw - 280.0 && x > 288.0 {
                (x, y) = (288.0, y + 36.0);
            }
            boxes.push([x, y, w, 30.0]);
            x += w + 6.0;
        }
        if let Some((_, (x, y, r))) = self.globe_found() {
            let w = hud::text_width("Not mined out") + 24.0;
            boxes.push([(x - w / 2.0).clamp(4.0, lw - w - 4.0), (y + r + 8.0).min(lh - 140.0), w, 30.0]);
        } else if let Some((_, (x, y))) = self.globe_picked() {
            // (whole on the page wherever the waypoint is, over the hint at its foot)
            let (x, y) = (x.clamp(112.0, lw - 126.0), (y + 18.0).min(lh - 140.0));
            boxes.extend([[x - 108.0, y, 100.0, 30.0], [x - 2.0, y, 124.0, 30.0]]);
        }
        boxes
    }

    /// The mode's legend in the page's lower right: its ramp with its units, or its swatches.
    fn globe_legend(&self, p: &mut hud::Paint, lw: f32, lh: f32) {
        use globe::Mode;
        let (g, w) = (&self.globe, &self.world);
        let b = g.body;
        let live = b == 0 && !self.sky.cur.is_empty();
        let (lo, hi) = g.range[b];
        // the rock provinces the legend lists, by id (Rock mode's)
        let mut ids = 0..0;
        let (title, bar, unit, swatches): (&str, Vec<(f32, [f32; 3])>, &str, Vec<(String, [f32; 3])>) = match g.mode {
            Mode::Terrain | Mode::Factory => return,
            Mode::Height => ("Height over the sea", globe::height_stops(lo, hi, w.bodies[b].air), "m", Vec::new()),
            Mode::Heat if !w.bodies[b].air => ("The ground's surface, now", globe::DUST_HEAT.to_vec(), "C", globe::MELT_HEAT.iter().filter(|_| w.bodies[b].melts().iter().any(|m| !m.done(w.bodies[b].radius))).map(|m| (m.0.to_string(), m.1)).collect()),
            Mode::Heat => (if live { "Air at the ground, now" } else { "Air at the ground, the year's mean" }, globe::HEAT.to_vec(), "C", Vec::new()),
            Mode::Wind => ("Surface wind, now", globe::WIND.to_vec(), "m/s", Vec::new()),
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
                    Some(m) if m.version == engine::bake::mercury::VERSION => engine::bake::rock::MERCURY_CRUST as usize..engine::bake::rock::NAMES.len(),
                    Some(m) if !m.rock.is_empty() => 0..6,
                    _ => 0..0,
                };
                let names = ids.clone().map(|k| (engine::bake::rock::NAMES[k].to_string(), globe::ROCK[k])).collect::<Vec<_>>();
                let names = if names.is_empty() { vec![("no provinces on this body".to_string(), globe::NONE)] } else { names };
                ("Rock provinces", Vec::new(), "", names)
            }
        };
        // a live mode with neither the server's air nor the map's year of it
        let none = g.mode.live() && !live && !(g.mode == Mode::Heat && !w.bodies[b].air) && (g.mode == Mode::Wind || w.bodies[b].map().is_none_or(|m| m.climate.is_none()));
        let rows = if none { 1 } else { usize::from(!bar.is_empty()) + swatches.len().div_ceil(2) };
        let (pw, ph) = (300.0, 40.0 + 34.0 * rows as f32);
        let (x0, y0) = (lw - pw - 24.0, lh - ph - 60.0);
        p.rect(x0, y0, pw, ph, [0.08, 0.08, 0.11, 0.88], 0);
        p.text_px(x0 + 12.0, y0 + 10.0, title, [1.0, 1.0, 1.0, 0.95], hud::PX * 0.8);
        let ink = [0.85, 0.85, 0.9, 0.95];
        let mut y = y0 + 32.0;
        if none {
            p.text_px(x0 + 12.0, y, &format!("no air on {}", w.bodies[b].name), ink, hud::SMALL);
            return;
        }
        if let (Some(a), Some(z)) = (bar.first(), bar.last()) {
            let (bx, bw) = (x0 + 12.0, pw - 24.0);
            for k in 0..64 {
                let c = globe::ramp(&bar, a.0 + (z.0 - a.0) * (k as f32 + 0.5) / 64.0).map(|v| v / 255.0);
                p.rect(bx + bw * k as f32 / 64.0, y, bw / 64.0 + 0.5, 10.0, [c[0], c[1], c[2], 1.0], 0);
            }
            let label = |v: f32| if v.abs() >= 100.0 || v == v.round() { format!("{v:.0}") } else { format!("{v:.1}") };
            let (l, m, r) = (format!("{} {unit}", label(a.0)), label(0.5 * (a.0 + z.0)), format!("{} {unit}", label(z.0)));
            p.text_px(bx, y + 14.0, &l, ink, hud::PX * 0.8);
            p.text_px(bx + bw / 2.0 - hud::text_width(&m) * 0.4, y + 14.0, &m, ink, hud::PX * 0.8);
            p.text_px(bx + bw - hud::text_width(&r) * 0.8, y + 14.0, &r, ink, hud::PX * 0.8);
            y += 34.0;
        }
        for (k, (name, c)) in swatches.iter().enumerate() {
            let (sx, sy) = (x0 + 12.0 + (k % 2) as f32 * (pw / 2.0 - 6.0), y + (k / 2) as f32 * 34.0);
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
            let (sx, sy) = (x0 + 12.0 + (k % 2) as f32 * (pw / 2.0 - 6.0), y + (k / 2) as f32 * 34.0);
            px >= sx && px < sx + pw / 2.0 - 6.0 && py >= sy - 4.0 && py < sy + 22.0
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

    /// The wind's streaks over the focused globe in the wind mode: one every `STREAK_GAP` pixels where the globe is,
    /// from the server's column there, along the wind and as long as it is strong, its head bright.
    fn globe_streaks(&self, p: &mut hud::Paint, lw: f32, lh: f32) {
        const STREAK_GAP: f32 = 34.0;
        let (g, b) = (&self.globe, self.globe.body);
        if g.mode != globe::Mode::Wind || b != 0 || self.sky.cur.is_empty() || g.view.r < MARKS_PX {
            return;
        }
        let (v, zero, r) = (g.view, g.zeros[b], self.world.bodies[b].radius);
        let (nx, ny) = ((lw / STREAK_GAP) as usize, (lh / STREAK_GAP) as usize);
        for (i, j) in (0..nx * ny).map(|k| (k % nx, k / nx)) {
            let (x, y) = ((i as f32 + 0.5) * STREAK_GAP, (j as f32 + 0.5) * STREAK_GAP);
            let Some(d) = v.pick(x as f64, y as f64, zero) else { continue };
            let Some(cell) = globe::sky_at(&self.sky.cur, d) else { continue };
            let wind = engine::weather::decode(cell).2;
            let speed = wind[0].hypot(wind[1]);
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
                let xy = |o: DVec3| (v.cx + (parent + o - c).x * s, v.cy - (parent + o - c).y * s);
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
            // every body but the focused one (drawn next, as its globe or ball), and the sun
            for (i, d) in dots.iter().enumerate().filter(|&(i, d)| i != b && on_screen(d.x, d.y, d.r)) {
                ball(p, d, if i == n { SUN } else { row(i) });
            }
        }
        // the focused body: its picture once made, else a ball in its colour
        let picture = g.slots.get(b).is_some_and(Option::is_some) && g.got[b];
        if picture && v.r >= GLOBE_PX {
            let r = v.r as f32;
            p.rect(v.cx as f32 - r, v.cy as f32 - r, 2.0 * r, 2.0 * r, [1.0; 4], globe::GLYPH);
        } else {
            ball(p, &globe::Dot { x: v.cx, y: v.cy, r: v.r.max(globe::MIN_PX) }, row(b));
        }
        if !sys && g.asked[b] && !g.got[b] {
            p.text(v.cx as f32 - hud::text_width("drawing the map...") / 2.0, v.cy as f32, "drawing the map...", [1.0, 1.0, 1.0, 0.9]);
        }
        // a mark sits on the ground the shader draws, its relief included
        let at = |rel: DVec3| g.at(b, &v, rel).map(|(x, y)| (x as f32, y as f32));
        let marks = v.r >= MARKS_PX;
        if !sys {
            self.globe_streaks(p, lw, lh);
        }
        // the other players on this body, small and white with their names
        for o in &g.others {
            let pos = DVec3::from_array(o.pos);
            if o.id == g.id || w.frame_at(pos) != b || !marks {
                continue;
            }
            if let Some((x, y)) = at(pos - body.centre) {
                p.rect(x - 3.0, y - 3.0, 6.0, 6.0, [0.0, 0.0, 0.0, 0.8], 0);
                p.rect(x - 2.0, y - 2.0, 4.0, 4.0, [1.0, 1.0, 1.0, 1.0], 0);
                p.text_px(x + 6.0, y - 6.0, &o.name, [1.0, 1.0, 1.0, 0.85], hud::SMALL);
            }
        }
        // the satellites over this side of the body ([draft]): a small blue square with its two wings, and its name
        for s in g.sats.iter().filter(|s| s.orbit.body as usize == b && marks) {
            if let Some((x, y)) = at(s.orbit.at(w, w.time) - body.centre) {
                p.rect(x - 7.0, y - 2.0, 14.0, 4.0, [0.20, 0.38, 0.72, 1.0], 0);
                p.rect(x - 2.0, y - 3.0, 4.0, 6.0, [0.95, 0.78, 0.25, 1.0], 0);
                p.text_px(x + 10.0, y - 6.0, &engine::orbit::of(s.kind).name, [0.75, 0.87, 1.0, 0.9], hud::SMALL);
            }
        }
        // what the prospecting drills found (ADR 0475): a blotch in its ores' colours on a dark edge, faint once mined out; a hole that
        // met none is grey
        for (f, ores) in g.blotches(b) {
            let Some((x, y, r)) = self.globe_blotch(f).filter(|&(x, y, r)| on_screen(x as f64, y as f64, r as f64)) else { continue };
            let a = if f.mined { 0.3 } else { 1.0 };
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
                    p.rect(x + 10.0, y - 8.0, hud::text_width(&t) * hud::SMALL / hud::PX + 4.0, 16.0, [0.0, 0.0, 0.0, 0.55 * a], 0);
                    p.text_px(x + 12.0, y - 6.0, &t, [c[0], c[1], c[2], a], hud::SMALL);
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
                p.text_px(x + 12.0, y + 6.0, "you", [1.0, 0.85, 0.2, 0.95], hud::SMALL);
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
                let x = w.to_inertial(pos) - c;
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
        // The buttons (focused body's lit), the body's name, and the place under the pointer in compass notation.
        let boxes = self.globe_boxes(lw, lh);
        let items = self.globe_items();
        let order = self.globe_order();
        let ores = self.globe_ores();
        for (k, bx) in boxes.iter().enumerate() {
            let what = self.globe_what(k, order.len(), ores.len());
            // (drawn with the panel)
            if matches!(what, Some(globe::Button::Stuck(_))) {
                continue;
            }
            // (the waypoints' three: your own gold marks where you are, green edits, red deletes)
            let tint = match what {
                Some(globe::Button::Here) => Some(([1.0, 0.85, 0.2], 3)),
                Some(globe::Button::Edit) => Some(([0.35, 0.9, 0.4], 1)),
                Some(globe::Button::Delete) => Some(([1.0, 0.35, 0.3], usize::MAX)),
                _ => None,
            };
            let on = match what {
                Some(globe::Button::Body(k)) => order[k].0 == b,
                Some(globe::Button::Tab(m)) => m == g.mode,
                Some(globe::Button::Ore(k)) => g.ore.as_ref() == Some(&ores[k].0),
                _ => false,
            };
            let lit = on || self.pointer.0 >= bx[0] && self.pointer.0 < bx[0] + bx[2] && self.pointer.1 >= bx[1] && self.pointer.1 < bx[1] + bx[3];
            let [r, gr, bl] = tint.map_or([0.95, 0.85, 0.45], |t| t.0);
            p.rect(bx[0], bx[1], bx[2], bx[3], if lit { [r, gr, bl, 0.9] } else if tint.is_some() { [r * 0.25, gr * 0.25, bl * 0.25, 0.9] } else { [0.15, 0.15, 0.2, 0.85] }, 0);
            let ink = if lit { [0.05, 0.05, 0.08, 1.0] } else { [1.0, 1.0, 1.0, 0.95] };
            let mut x = bx[0] + 12.0;
            if let Some(([r, gr, bl], kind)) = tint {
                let (c, y) = (if lit { ink } else { [r, gr, bl, 1.0] }, bx[1] + bx[3] / 2.0);
                // (a minus for Delete, beside `hud::icon`'s plus)
                if kind == usize::MAX { p.rect(x, y - 3.0, 18.0, 6.0, c, 0) } else { hud::icon(p, x + 9.0, y, 9.0, kind, c) }
                x += 28.0;
            }
            // (an ore's button has its colour)
            if let Some([r, gr, bl]) = ores.get(if let Some(globe::Button::Ore(k)) = what { k } else { usize::MAX }).and_then(|o| BLOCKS.get(o.1)).map(|d| d.colour) {
                p.rect(x - 1.0, bx[1] + 8.0, 14.0, 14.0, [0.0, 0.0, 0.0, 1.0], 0);
                p.rect(x, bx[1] + 9.0, 12.0, 12.0, [r, gr, bl, 1.0], 0);
                x += 20.0;
            }
            p.text_flat(x, bx[1] + 8.0, &items[k], ink, hud::PX);
        }
        p.text_px(24.0, 20.0, &body.name, [1.0, 1.0, 1.0, 0.95], hud::PX * 1.5);
        if self.factory_on() {
            self.factory_draw(p, lw, lh, season);
        } else if !sys {
            self.globe_legend(p, lw, lh);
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
        // the coordinates under the pointer are creative's, like the compass's read-out (ADR 0077)
        let under = g.pick(b, &v, self.pointer.0 as f64, self.pointer.1 as f64).filter(|_| self.creative && !sys).map(|d| format!("{} {}", body.name, nav::geo_text(nav::geo(d, zero))));
        let hint = if sys {
            "The system: a click on a body focuses it, the wheel zooms in to its globe. A button goes to a body's globe. M or Esc closes."
        } else if self.factory_on() {
            "Click a machine that stands still: shown here, and marked in the world. M or Esc closes."
        } else {
            "Drag turns the globe, the wheel zooms. M or Esc closes."
        };
        p.text(24.0, lh - 34.0, hint, [0.8, 0.8, 0.85, 0.85]);
        if let Some(s) = under {
            p.text_px(24.0, lh - 34.0 - hud::LINE * 1.6, &s, [1.0, 1.0, 1.0, 0.95], hud::PX * 1.25);
        }
        // how waypoints are made and changed, beside a mouse with its left button lit
        if marks && !self.factory_on() {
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
            p.text_px(x + 52.0, y + 33.0, "Click a waypoint: edit or delete", [0.9, 0.9, 0.95, 1.0], hud::PX * 0.8);
        }
        // the finding under the pointer: who found it, its ores and its rock
        if let Some(f) = self.globe_finding_under().filter(|_| self.globe.drag.is_none()) {
            let head = format!("Found by {}{}", f.by, if f.mined { ", mined out" } else { "" });
            let lines = [vec![head], f.ore_lines(), vec!["Rock, from the top down".into()], f.layer_lines()].concat();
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
        boxes
    }
}
