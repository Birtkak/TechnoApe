# Applies the spike's one change to the copied liquid.rs: `settle` cut at a fall's links (run once after copying).
import sys
p = sys.argv[1]
s = open(p, encoding="utf-8").read()

def sub(old, new):
    global s
    assert s.count(old) == 1, old
    s = s.replace(old, new)

sub("    films: FxMap<u32, f64>,\n}",
    "    films: FxMap<u32, f64>,\n    /// fall-band spike: a link between floors more than this many blocks apart is a fall's (0: none cut).\n    pub cut: i32,\n}")
# gather: a fall's link neither joins the body nor counts against its calm
sub("""            for l in &n.links {
                calm &= (l.v as i64) < VSLOW;
                let b = &self.nodes[l.to as usize];""",
    """            for l in &n.links {
                let b = &self.nodes[l.to as usize];
                if self.cut > 0 && (b.floor - n.floor).abs() > self.cut {
                    continue;
                }
                calm &= (l.v as i64) < VSLOW;""")
# flatten: a node pouring over a fall's link keeps that link's flow and stays awake
sub("""        for &a in body {
            let n = &mut self.nodes[a as usize];
            let (now, up) = (w(n, lo), w(n, lo + 1));""",
    """        let cut = self.cut;
        let floors: Vec<i32> = if cut > 0 { self.nodes.iter().map(|n| n.floor).collect() } else { Vec::new() };
        for &a in body {
            let n = &mut self.nodes[a as usize];
            let (now, up) = (w(n, lo), w(n, lo + 1));""")
sub("""            (n.quiet, n.laid) = (u16::MAX, n.eta);
            for l in &mut n.links {
                (l.v, l.out, l.frac, l.fin, l.vin) = (0, 0, 0, 0, 0);
            }""",
    """            (n.quiet, n.laid) = (u16::MAX, n.eta);
            let nf = n.floor;
            for l in &mut n.links {
                if cut > 0 && (floors[l.to as usize] - nf).abs() > cut {
                    if l.v > 0 {
                        n.quiet = 0;
                    }
                    continue;
                }
                (l.v, l.out, l.frac, l.fin, l.vin) = (0, 0, 0, 0, 0);
            }""")
open(p, "w", encoding="utf-8").write(s)
print("patched")

# second change: a body laid flat over a dry or lower neighbour it can spill onto stays awake at that edge
s = open(p, encoding="utf-8").read()
def sub2(old, new):
    global s
    assert s.count(old) == 1, old
    s = s.replace(old, new)
sub2("    pub cut: i32,\n}", "    pub cut: i32,\n    /// fall-band spike: `flatten` keeps awake a node that can spill onto a lower neighbour outside its body.\n    pub wake_shore: bool,\n}")
sub2("        debug_assert_eq!(left, 0);\n", """        debug_assert_eq!(left, 0);
        if self.wake_shore {
            let spill: Vec<u32> = body
                .iter()
                .copied()
                .filter(|&a| {
                    let n = &self.nodes[a as usize];
                    n.water > 0
                        && n.links.iter().any(|l| {
                            let b = &self.nodes[l.to as usize];
                            let (lo, _) = window(n, b);
                            body.binary_search(&l.to).is_err() && n.surface() > lo && spreads(n, b) && moves(n.surface() - b.surface().max(lo))
                        })
                })
                .collect();
            spill.into_iter().for_each(|a| self.wake(a));
        }
""")
open(p, "w", encoding="utf-8").write(s)
print("patched shore")

# third change: with `cut_fast`, a link as fast as VSLOW either way is cut too (settle per calm part of a body)
s = open(p, encoding="utf-8").read()
sub2("    pub wake_shore: bool,\n}", "    pub wake_shore: bool,\n    /// fall-band spike: `settle` cuts every link flowing VSLOW or faster, so a calm part of a body lies flat apart.\n    pub cut_fast: bool,\n}")
sub2("""                if self.cut > 0 && (b.floor - n.floor).abs() > self.cut {
                    continue;
                }""", """                if self.cut > 0 && (b.floor - n.floor).abs() > self.cut || self.cut_fast && (l.v as i64).max(b.links[l.back as usize].v as i64) >= VSLOW {
                    continue;
                }""")
sub2("""        let cut = self.cut;
        let floors: Vec<i32> = if cut > 0 { self.nodes.iter().map(|n| n.floor).collect() } else { Vec::new() };""", """        let cut = self.cut;
        let floors: Vec<i32> = if cut > 0 { self.nodes.iter().map(|n| n.floor).collect() } else { Vec::new() };
        // links that carry a fast flow out of the body keep it (decided before any link is zeroed)
        let fast: FxMap<(u32, usize), ()> = if self.cut_fast {
            body.iter()
                .flat_map(|&a| self.nodes[a as usize].links.iter().enumerate().map(move |(k, l)| (a, k, l)))
                .filter(|(_, _, l)| (l.v as i64).max(self.nodes[l.to as usize].links[l.back as usize].v as i64) >= VSLOW)
                .map(|(a, k, _)| ((a, k), ()))
                .collect()
        } else {
            FxMap::default()
        };
        let mut edge: Vec<u32> = Vec::new();""")
sub2("""            let nf = n.floor;
            for l in &mut n.links {""", """            let nf = n.floor;
            for (k, l) in n.links.iter_mut().enumerate() {
                if fast.contains_key(&(a, k)) {
                    edge.push(a);
                    continue;
                }""")
sub2("""        debug_assert_eq!(left, 0);
        if self.wake_shore {""", """        debug_assert_eq!(left, 0);
        edge.dedup();
        edge.into_iter().for_each(|a| self.wake(a));
        if self.wake_shore {""")
open(p, "w", encoding="utf-8").write(s)
print("patched fast")
