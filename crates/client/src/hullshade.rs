//! The walls of the ship round the eye stop the sun. A flying body's blocks are drawn as particles and are not in the traced scene, so the sun
//! fell through them into a closed cabin. The shader walks the sun's ray through that one body's cells instead (shader_light.wgsl `hull_hides`),
//! which lie behind the lamp grid in its buffer. A body's lamps light nothing either, so its closed rooms have a light of their own there
//! (`cabin_light`), or they would be black.
// shortcut: the ground in a flying ship's box takes its shadow, that beyond the box none.
// shortcut: one body, the nearest to the eye; another ship beside it is lit through as before. When two are looked at from close by, more of them.
use crate::app::App;
use crate::gpu::LAMP_GRID_LEN;
use engine::blocks::BLOCKS;
use engine::rigid::Rigid;
use glam::{DMat3, DVec3, IVec3};
use std::sync::Arc;

/// A cell as the shader reads it, two bits: lets the sun by; stops it; a wall that is no whole block (a slope, a door), which stops it only
/// for what is inside, for outside the sun grazes past its slope; air that is shut in.
const STOPS: u32 = 1;
const WALL: u32 = 2;
const INSIDE: u32 = 3;
/// The most cells of a body told: a ship's box, and the space station's.
const CELLS: usize = 1 << 18;
/// Words before the cells: how a point from the camera is turned into cells (three rows of four), the box, one spare.
const HEAD: usize = 16;
pub(crate) const HULL_LEN: usize = HEAD + CELLS / 16;
/// How far from its box the eye still picks a body, m.
const NEAR: f64 = 60.0;

/// Which body's cells the buffer holds now.
#[derive(Default)]
pub(crate) struct Told {
    cells: Option<Arc<[u32]>>,
    on: bool,
}

/// The cells of `b` as the shader reads them; empty for one too big.
pub(crate) fn cells(b: &Rigid) -> Arc<[u32]> {
    let d = b.dims;
    if d.cmple(IVec3::ZERO).any() || d.as_i64vec3().element_product() as usize > CELLS {
        return Arc::new([]);
    }
    let at = |c: IVec3| ((c.z * d.y + c.y) * d.x + c.x) as usize;
    // (a door left open lets the air out, not the light)
    let shut = |c: IVec3| b.solid(c) || engine::leak::open_door(b.cell(c)).is_some();
    let within = |c: &IVec3| c.cmpge(IVec3::ZERO).all() && c.cmplt(d).all();
    // the air that is outside, from the box's edge in
    let mut out = vec![false; b.cells.len()];
    let mut todo = Vec::new();
    let mut come = |c: IVec3, todo: &mut Vec<IVec3>| {
        if !shut(c) && !std::mem::replace(&mut out[at(c)], true) {
            todo.push(c);
        }
    };
    let every = || (0..d.z).flat_map(move |z| (0..d.y).flat_map(move |y| (0..d.x).map(move |x| IVec3::new(x, y, z))));
    every().filter(|c| c.cmpeq(IVec3::ZERO).any() || c.cmpeq(d - 1).any()).for_each(|c| come(c, &mut todo));
    while let Some(c) = todo.pop() {
        engine::pipes::FACES.iter().map(|f| c + *f).filter(within).for_each(|c| come(c, &mut todo));
    }
    let open = |c: IVec3| !within(&c) || out[at(c)];
    // what stands in a cell beside shut-in air and lets the sun by is of that room: its faces are lit as the room is
    let in_room = |c: IVec3| if engine::pipes::FACES.iter().any(|f| within(&(c + *f)) && !shut(c + *f) && !open(c + *f)) { INSIDE } else { 0 };
    let mut words = vec![0u32; b.cells.len().div_ceil(16)];
    for c in every() {
        let m = b.cell(c);
        let code = if !shut(c) {
            if open(c) { 0 } else { INSIDE }
        } else if !BLOCKS.opaque(m) {
            // (glass, a ship's window: its frame is the room's)
            in_room(c)
        } else if BLOCKS.get(m).is_none_or(|d| d.model.is_none()) {
            STOPS
        } else if engine::pipes::FACES.iter().any(|f| open(c + *f)) {
            WALL
        } else {
            // (a machine or a seat in the cabin)
            in_room(c)
        };
        words[at(c) / 16] |= code << (2 * (at(c) % 16));
    }
    words.into()
}

/// The words before the cells: a point from the camera times `turn`, `off` added, is in cells of a box of `dims`.
fn head(turn: DMat3, off: DVec3, dims: IVec3) -> [u32; HEAD] {
    let (rows, mut head) = (turn.transpose(), [0u32; HEAD]);
    for (k, row) in [rows.x_axis, rows.y_axis, rows.z_axis].into_iter().enumerate() {
        (0..4).for_each(|i| head[k * 4 + i] = (if i < 3 { row[i] } else { off[k] } as f32).to_bits());
    }
    head[12..15].copy_from_slice(&dims.as_uvec3().to_array());
    head
}

impl App {
    /// The walls of the ship nearest the eye at `eye`, for the shader; `cams`: each world's camera and its turn into the camera's frame.
    pub(crate) fn tell_hull(&self, eye: DVec3, cams: &[(DVec3, DMat3)]) {
        let now = self.posed_at;
        let far = |s: &crate::rigid::Seen| {
            let (pos, rot) = s.pose(now);
            let com = s.body.shape.as_ref().map_or(DVec3::ZERO, |s| s.com);
            let p = rot.inverse() * (eye - pos) + com;
            p.distance(p.clamp(DVec3::ZERO, s.body.dims.as_dvec3()))
        };
        let near = self.rigid.values().filter(|s| s.body.loose.is_none() && !s.yard && self.scoped() != Some(s.body.id)).map(|s| (far(s), s)).filter(|s| s.0 < NEAR && !s.1.walls().is_empty()).min_by(|a, b| {
            // (its own ship first, then of two whose boxes it is in the small one, on the other's deck)
            let key = |s: &(f64, &crate::rigid::Seen)| (self.aboard.map(|a| a.0) != Some(s.1.body.id), s.0, s.1.body.cells.len());
            key(a).partial_cmp(&key(b)).expect("no such distance is NaN")
        });
        let Some(gpu) = self.gpu.as_ref() else { return };
        let mut told = self.hull_told.borrow_mut();
        let put = |at: usize, w: &[u32]| gpu.queue.write_buffer(&gpu.lamp_cells, ((LAMP_GRID_LEN + at) * 4) as u64, bytemuck::cast_slice(w));
        let Some((_, s)) = near else {
            if std::mem::take(&mut told.on) {
                put(0, &[0; HEAD]);
            }
            return;
        };
        let (pos, rot) = s.pose(now);
        let (bi, pos, rot) = crate::rigid::on_body(&self.world, pos, rot);
        let (cam, m) = cams[bi];
        let back = DMat3::from_quat(rot.inverse());
        let com = s.body.shape.as_ref().expect("made in Seen::new").com;
        put(0, &head(back * m.transpose(), back * (cam - pos) + com, s.body.dims));
        let walls = s.walls();
        if !told.cells.as_ref().is_some_and(|c| Arc::ptr_eq(c, walls)) {
            put(HEAD, walls);
            told.cells = Some(walls.clone());
        }
        told.on = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room of 5 x 5 x 5 blocks of hull, `put` in it.
    fn room(put: &[(IVec3, &str)]) -> Rigid {
        let d = IVec3::splat(5);
        let hull = BLOCKS.id("ship hull");
        let mut cells = vec![hull; 125];
        let at = |c: IVec3| ((c.z * d.y + c.y) * d.x + c.x) as usize;
        (1..4).for_each(|z| (1..4).for_each(|y| (1..4).for_each(|x| cells[at(IVec3::new(x, y, z))] = engine::blocks::AIR)));
        put.iter().for_each(|(c, n)| cells[at(*c)] = if *n == "air" { engine::blocks::AIR } else { BLOCKS.id(n) });
        let mut bodies = engine::rigid::Bodies::default();
        bodies.spawn(d, cells, DVec3::ZERO, glam::DQuat::IDENTITY, false);
        bodies.list.pop().unwrap()
    }

    fn code(w: &[u32], c: IVec3) -> u32 {
        let i = ((c.z * 5 + c.y) * 5 + c.x) as usize;
        w[i / 16] >> (2 * (i % 16)) & 3
    }

    #[test]
    fn a_cabins_walls_stop_the_sun_and_its_windows_do_not() {
        let (slope, pane, planter) = (IVec3::new(0, 2, 2), IVec3::new(4, 2, 2), IVec3::new(2, 2, 1));
        let w = cells(&room(&[(slope, "ship hull slope"), (pane, "ship window"), (planter, "chest")]));
        assert_eq!([IVec3::ZERO, slope, pane, IVec3::splat(2)].map(|c| code(&w, c)), [STOPS, WALL, INSIDE, INSIDE]);
        assert_eq!(code(&w, planter), INSIDE, "what stands in the cabin is no wall, and lit as the cabin is");
    }

    #[test]
    fn air_with_a_way_out_is_not_inside() {
        let w = cells(&room(&[(IVec3::new(0, 2, 2), "air")]));
        assert_eq!(code(&w, IVec3::splat(2)), 0);
    }

    /// In a turned room the shader finds the sun where it comes in through the one window, and the room's own light at every point inside.
    #[test]
    fn the_sun_falls_in_through_a_window_alone() {
        let w = cells(&room(&[(IVec3::new(4, 2, 2), "ship window"), (IVec3::new(0, 2, 2), "ship hull slope")]));
        let turn = DMat3::from_axis_angle(DVec3::new(1.0, 2.0, 0.5).normalize(), 0.7);
        let off = DVec3::new(3.0, -8.0, 5.0);
        let mut words = head(turn, off, IVec3::splat(5)).to_vec();
        words.extend(w.iter());
        // (in cells: the point, its face, the way to the sun; whether the sun is hidden, whether it is inside)
        let cases = [
            (DVec3::new(1.0, 2.5, 2.5), DVec3::X, DVec3::X, false, true),
            (DVec3::new(1.0, 1.5, 2.5), DVec3::X, DVec3::X, true, true),
            (DVec3::new(2.5, 2.5, 1.0), DVec3::Z, DVec3::Z, true, true),
            (DVec3::new(2.5, 2.5, 1.0), DVec3::Z, DVec3::new(-1.0, 0.0, 1.0), true, true),
            (DVec3::new(2.5, 2.5, 5.0), DVec3::Z, DVec3::Z, false, false),
            // (past the slope from inside it does not, from its own outer face it does)
            (DVec3::new(4.0, 2.5, 2.5), DVec3::NEG_X, DVec3::NEG_X, true, true),
            (DVec3::new(0.5, 2.5, 2.5), DVec3::NEG_X, DVec3::NEG_X, false, false),
        ];
        let src = include_str!("shader_light.wgsl");
        let (a, b) = (src.find("// ---- the walls of a flying ship").unwrap(), src.find("// ---- end of the walls of a flying ship").unwrap());
        let vec = |v: DVec3| format!("vec3f({:?}, {:?}, {:?})", v.x as f32, v.y as f32, v.z as f32);
        let back = turn.transpose();
        let asked: Vec<String> = cases.iter().map(|(p, n, s, ..)| format!("array<vec3f, 3>({}, {}, {})", vec(back * (*p - off)), vec(back * *n), vec(back * s.normalize()))).collect();
        let wgsl = format!(
            "{}\n@group(0) @binding(0) var<storage, read> lamp_cells: array<u32>;\n@group(0) @binding(1) var<storage, read_write> outs: array<vec2u>;\n\
             @compute @workgroup_size(1) fn main(@builtin(global_invocation_id) id: vec3u) {{\n if (id.x >= {n}u) {{ return; }}\n\
             var asked = array<array<vec3f, 3>, {n}>({});\n let c = asked[id.x];\n\
             outs[id.x] = vec2u(u32(hull_hides(c[0], c[1], c[2])), u32(any(cabin_light(c[0], c[1]) > vec3f(0.0))));\n}}",
            src[a..b].replace(&format!("const HULL_AT: u32 = {LAMP_GRID_LEN}u;"), "const HULL_AT: u32 = 0u;"),
            asked.join(", "),
            n = cases.len(),
        );
        let Some(out) = crate::gi::tests::run_on_gpu::<u32, [u32; 2]>(wgsl, &words, false) else { return };
        for (k, c) in cases.iter().enumerate() {
            assert_eq!(out[k], [c.3 as u32, c.4 as u32], "case {k}: {c:?}");
        }
    }

    #[test]
    fn the_shader_reads_the_walls_where_they_lie() {
        let s = include_str!("shader_light.wgsl");
        assert!(s.contains(&format!("const HULL_AT: u32 = {LAMP_GRID_LEN}u;")), "HULL_AT is {LAMP_GRID_LEN}");
        assert!(s.contains(&format!("const HULL_HEAD: u32 = {HEAD}u;")));
    }
}
