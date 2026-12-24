//! Where a ship breaks as it crashes (ADR 0640; the developer, 2026-12-23: "The ship should also break on its weakpoitns"): across the planes where the fewest
//! and weakest blocks hold its parts together, for how much hangs on each. The harder it strikes the more pieces.
use crate::blocks::{AIR, BLOCKS};
use crate::ship::weighs;
use glam::IVec3;

/// A knock harder than this breaks a ship, m/s: over the hardest rough landing people walk away from.
pub const BREAKS: f64 = 15.0;
/// Every so many m/s over it makes a piece more, up to `MOST`.
const A_PIECE: f64 = 8.0;
const MOST: usize = 8;
/// A break leaves at least this share of the weight on either side, or only its corners would come off.
const LEAST: f64 = 0.08;

/// How many pieces a knock of `v` m/s breaks a ship into; 1: it holds.
pub fn pieces_at(v: f64) -> usize {
    if v < BREAKS { 1 } else { (2 + ((v - BREAKS) / A_PIECE) as usize).min(MOST) }
}

/// How well block `m` holds on to the next: its hardness, a door, a chest or a pane next to nothing.
fn holds(m: u16) -> f64 {
    BLOCKS.get(m).map_or(0.0, |d| if d.model.is_some() { 0.3 } else { (d.hardness as f64).clamp(0.3, 8.0) })
}

/// The ship of `cells` (x fastest, `dims`) in at most `n` pieces, its bits hanging by nothing with the nearest: each the indices of its cells, the heaviest
/// first. The same on every run.
pub fn pieces(dims: IVec3, cells: &[u16], n: usize) -> Vec<Vec<usize>> {
    let all: Vec<usize> = (0..cells.len()).filter(|k| cells[*k] != AIR).collect();
    let mut out = vec![all];
    let kg = |p: &[usize]| p.iter().map(|k| weighs(cells[*k])).sum::<f64>();
    // (one no plane parts stays whole)
    let mut whole: Vec<Vec<usize>> = Vec::new();
    while out.len() + whole.len() < n {
        let Some(at) = (0..out.len()).max_by(|a, b| kg(&out[*a]).total_cmp(&kg(&out[*b])).then(b.cmp(a))) else { break };
        let p = out.swap_remove(at);
        match part(dims, cells, &p) {
            Some((a, b)) => out.extend([a, b]),
            None => whole.push(p),
        }
    }
    out.extend(whole);
    out.retain(|p| !p.is_empty());
    out.sort_by(|a, b| kg(b).total_cmp(&kg(a)).then(a[0].cmp(&b[0])));
    out
}

/// Piece `p` parted across its weakest plane.
fn part(dims: IVec3, cells: &[u16], p: &[usize]) -> Option<(Vec<usize>, Vec<usize>)> {
    let step = [1, dims.x as usize, (dims.x * dims.y) as usize];
    let along = |k: usize, a: usize| k / step[a] % dims[a] as usize;
    let mut mine = vec![false; cells.len()];
    p.iter().for_each(|k| mine[*k] = true);
    let all: f64 = p.iter().map(|k| weighs(cells[*k])).sum();
    let mut best: Option<(f64, usize, usize)> = None;
    for a in 0..3 {
        let n = dims[a] as usize;
        // the weight in each layer, and what holds it to the next
        let (mut kg, mut join) = (vec![0.0; n], vec![0.0; n]);
        for &k in p {
            let i = along(k, a);
            kg[i] += weighs(cells[k]);
            if i + 1 < n && mine[k + step[a]] {
                join[i] += holds(cells[k]).min(holds(cells[k + step[a]]));
            }
        }
        let mut low = 0.0;
        for i in 0..n.saturating_sub(1) {
            low += kg[i];
            let share = (low / all).min(1.0 - low / all);
            let weak = join[i] / share.max(1e-9);
            if share >= LEAST && best.is_none_or(|b| weak < b.0) {
                best = Some((weak, a, i));
            }
        }
    }
    let (_, a, i) = best?;
    Some(p.iter().partition(|k| along(**k, a) <= i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(dims: IVec3, on: impl Fn(IVec3) -> bool) -> Vec<u16> {
        let m = BLOCKS.id("stone");
        (0..dims.z).flat_map(|z| (0..dims.y).flat_map(move |y| (0..dims.x).map(move |x| IVec3::new(x, y, z)))).map(|c| if on(c) { m } else { AIR }).collect()
    }

    /// Two boxes on a neck part at the neck; no cell is lost or in two pieces, however many there are; a soft knock breaks nothing.
    #[test]
    fn a_ship_breaks_at_its_neck_and_loses_nothing() {
        let d = IVec3::new(5, 5, 14);
        let cells = block(d, |c| c.z < 5 || c.z > 7 || (c.x, c.y) == (2, 2));
        let two = pieces(d, &cells, 2);
        let z = |k: usize| k as i32 / 25;
        assert_eq!(two.len(), 2);
        let (lo, hi) = if z(two[0][0]) < z(two[1][0]) { (&two[0], &two[1]) } else { (&two[1], &two[0]) };
        assert!(lo.iter().all(|k| z(*k) <= 7) && hi.iter().all(|k| z(*k) >= 5), "at the neck");
        for n in 1..=8 {
            let mut all: Vec<usize> = pieces(d, &cells, n).concat();
            all.sort();
            assert_eq!(all, (0..cells.len()).filter(|k| cells[*k] != AIR).collect::<Vec<_>>(), "{n}");
            assert_eq!(pieces(d, &cells, n).len(), n);
        }
        assert_eq!((pieces_at(6.0), pieces_at(14.9), pieces_at(15.0), pieces_at(500.0)), (1, 1, 2, MOST));
        assert_eq!(pieces(IVec3::ONE, &[BLOCKS.id("stone")], 5).len(), 1, "one block does not break");
    }
}
