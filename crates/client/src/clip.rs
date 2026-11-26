//! GIF clips (ADR 0228): the last 30 s of frames, kept small, saved as an animated GIF by a key in play
//! or by `gif=` at the end of any run. The frame thread only copies the frame to a free readback buffer and maps it;
//! the map's callback hands the buffer to the worker, which downscales it into the ring and unmaps it. Saving
//! encodes on its own thread from a snapshot of the ring.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// The span kept, the frame rate and the width of a clip's frames.
pub(crate) const SPAN: f64 = 30.0;
pub(crate) const FPS: f64 = 12.0;
pub(crate) const WIDTH: u32 = 480;
/// Readback buffers in flight; with none free a frame is skipped, the frame thread never waits.
const SLOTS: usize = 3;
/// A pixel within this of what the GIF already shows there is left transparent (unchanged).
const SAME: u8 = 6;

/// At `t`: whether a frame is due by `next`, which moves on a frame; after a stall it starts again from `t`.
fn step(next: &mut f64, t: f64) -> bool {
    if t < *next {
        return false;
    }
    *next = if t - *next >= 1.0 / FPS { t } else { *next } + 1.0 / FPS;
    true
}

/// A downscaled frame: RGB, `w * h * 3` bytes, at `t` seconds.
pub(crate) struct Shot {
    pub(crate) t: f64,
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) rgb: Vec<u8>,
}

/// The frames of the last `SPAN` seconds, oldest first.
#[derive(Default)]
pub(crate) struct Ring(pub(crate) VecDeque<Arc<Shot>>);

impl Ring {
    pub(crate) fn push(&mut self, s: Shot) {
        let t = s.t;
        self.0.push_back(Arc::new(s));
        // by time, and by count as well should the clock run fast
        while self.0.front().is_some_and(|f| t - f.t > SPAN) || self.0.len() as f64 > SPAN * FPS + 1.0 {
            self.0.pop_front();
        }
    }
}

/// A BGRA or RGBA frame with padded rows, box-filtered down to `WIDTH` wide (never up).
pub(crate) fn downscale(src: &[u8], sw: u32, sh: u32, row: usize, bgra: bool) -> (u32, u32, Vec<u8>) {
    let w = WIDTH.min(sw);
    let h = ((sh as u64 * w as u64 + sw as u64 / 2) / sw as u64).max(1) as u32;
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for oy in 0..h {
        let (y0, y1) = (oy * sh / h, ((oy + 1) * sh / h).max(oy * sh / h + 1));
        for ox in 0..w {
            let (x0, x1) = (ox * sw / w, ((ox + 1) * sw / w).max(ox * sw / w + 1));
            let mut s = [0u32; 3];
            for y in y0..y1 {
                let r = &src[y as usize * row + x0 as usize * 4..y as usize * row + x1 as usize * 4];
                for p in r.chunks_exact(4) {
                    (s[0], s[1], s[2]) = (s[0] + p[0] as u32, s[1] + p[1] as u32, s[2] + p[2] as u32);
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            let (a, b) = if bgra { (2, 0) } else { (0, 2) };
            out.extend_from_slice(&[(s[a] / n) as u8, (s[1] / n) as u8, (s[b] / n) as u8]);
        }
    }
    (w, h, out)
}

/// The frames as an animated GIF that loops: each frame its own palette of 255 colours, index 255 transparent where
/// the picture already shows that colour, the delays from the frames' times.
pub(crate) fn encode(shots: &[Arc<Shot>]) -> Result<Vec<u8>, String> {
    use rayon::prelude::*;
    let Some(last) = shots.last() else { return Err("no frames".into()) };
    // frames from before a change of the render size are left out
    let shots: Vec<&Arc<Shot>> = shots.iter().filter(|s| (s.w, s.h) == (last.w, last.h)).collect();
    let (first, w, h) = (shots[0], last.w, last.h);
    // what the GIF shows so far, and per frame which pixels change it (sequential, cheap)
    let mut canvas = first.rgb.clone();
    let masks: Vec<Vec<bool>> = shots
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let m: Vec<bool> = (0..(w * h) as usize)
                .map(|p| i == 0 || (0..3).any(|c| s.rgb[p * 3 + c].abs_diff(canvas[p * 3 + c]) > SAME))
                .collect();
            for (p, &on) in m.iter().enumerate() {
                if on {
                    canvas[p * 3..p * 3 + 3].copy_from_slice(&s.rgb[p * 3..p * 3 + 3]);
                }
            }
            m
        })
        .collect();
    let cs = |t: f64| ((t - first.t) * 100.0).round() as i64;
    let frames: Vec<gif::Frame<'static>> = shots
        .par_iter()
        .zip(masks.par_iter())
        .enumerate()
        .map(|(i, (s, m))| {
            let rgba: Vec<u8> = s.rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
            let nq = color_quant::NeuQuant::new(10, 255, &rgba);
            let px: Vec<u8> = rgba.chunks_exact(4).zip(m).map(|(p, &on)| if on { nq.index_of(p) as u8 } else { 255 }).collect();
            let end = shots.get(i + 1).map_or(cs(s.t) + (100.0 / FPS) as i64, |n| cs(n.t));
            let mut f = gif::Frame {
                width: w as u16,
                height: h as u16,
                buffer: px.into(),
                palette: Some(nq.color_map_rgb()),
                transparent: Some(255),
                dispose: gif::DisposalMethod::Keep,
                delay: (end - cs(s.t)).clamp(1, u16::MAX as i64) as u16,
                ..Default::default()
            };
            f.make_lzw_pre_encoded();
            f
        })
        .collect();
    let mut out = Vec::new();
    {
        let mut e = gif::Encoder::new(&mut out, w as u16, h as u16, &[]).map_err(|e| e.to_string())?;
        e.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
        for f in &frames {
            e.write_lzw_pre_encoded_frame(f).map_err(|e| e.to_string())?;
        }
    }
    Ok(out)
}

enum Msg {
    Frame { t: f64, buf: wgpu::Buffer, free: Arc<AtomicBool>, w: u32, h: u32, row: usize, bgra: bool },
    /// Write the clip to the path; the line saying how it went goes to the sender. With it the frame thread's
    /// cost: its seconds spent on clip frames, those frames, and the frames skipped.
    Save(String, Sender<String>, (f64, u32, u32), Arc<AtomicBool>),
}

struct Slot {
    buf: wgpu::Buffer,
    free: Arc<AtomicBool>,
    size: (u32, u32),
}

/// The frame thread's side.
pub(crate) struct Clips {
    slots: Vec<Slot>,
    next: f64,
    tx: Sender<Msg>,
    /// Lines for the chat, one per saved clip.
    pub(crate) said: Receiver<String>,
    said_tx: Sender<String>,
    /// Frames skipped because every readback buffer was still in flight.
    skipped: u32,
    /// The frame thread's seconds spent on clip frames (`due` and `sent`), and how many.
    spent: (f64, u32),
    /// A save is being encoded: another waits for it (they share the rayon pool with meshing).
    saving: Arc<AtomicBool>,
}

impl Clips {
    pub(crate) fn new() -> Self {
        let (tx, rx) = channel::<Msg>();
        std::thread::Builder::new()
            .name("clips".into())
            .spawn(move || {
                let mut ring = Ring::default();
                // this thread's seconds per frame, summed, and the frames
                let mut work = (0.0, 0u32);
                for m in rx {
                    match m {
                        Msg::Frame { t, buf, free, w, h, row, bgra } => {
                            let t0 = std::time::Instant::now();
                            {
                                let data = buf.slice(..).get_mapped_range().unwrap();
                                let (w, h, rgb) = downscale(&data, w, h, row, bgra);
                                ring.push(Shot { t, w, h, rgb });
                            }
                            buf.unmap();
                            free.store(true, Ordering::Release);
                            work = (work.0 + t0.elapsed().as_secs_f64(), work.1 + 1);
                        }
                        Msg::Save(path, reply, (spent, n, skipped), saving) => {
                            let shots: Vec<Arc<Shot>> = ring.0.iter().cloned().collect();
                            std::thread::spawn(move || {
                                let t0 = std::time::Instant::now();
                                let secs = shots.last().map_or(0.0, |l| l.t - shots[0].t);
                                let r = encode(&shots).and_then(|b| {
                                    if let Some(d) = std::path::Path::new(&path).parent() {
                                        let _ = std::fs::create_dir_all(d);
                                    }
                                    std::fs::write(&path, &b).map(|_| b.len()).map_err(|e| e.to_string())
                                });
                                let _ = reply.send(match r {
                                    Ok(b) => format!(
                                        "Clip saved: {path} ({secs:.0} s, {} frames, {:.1} MB; encoded in {:.1} s, a frame {:.0} us on the frame thread, {:.1} ms on the clips thread, {skipped} skipped)",
                                        shots.len(),
                                        b as f64 / 1e6,
                                        t0.elapsed().as_secs_f64(),
                                        spent * 1e6 / n.max(1) as f64,
                                        work.0 * 1e3 / work.1.max(1) as f64
                                    ),
                                    Err(e) => format!("Clip not saved: {e}"),
                                });
                                saving.store(false, Ordering::Release);
                            });
                        }
                    }
                }
            })
            .expect("clips thread");
        let (said_tx, said) = channel();
        Clips { slots: Vec::new(), next: 0.0, tx, said, said_tx, skipped: 0, spent: (0.0, 0), saving: Arc::default() }
    }

    /// At `t` seconds: the readback buffer this frame copies to, if a frame is due and one is free.
    pub(crate) fn due(&mut self, t: f64, device: &wgpu::Device) -> Option<usize> {
        if !step(&mut self.next, t) {
            return None;
        }
        let t0 = std::time::Instant::now();
        let size = (crate::gpu::w(), crate::gpu::h());
        let i = self.slots.iter().position(|s| s.free.load(Ordering::Acquire));
        let i = match i {
            Some(i) => i,
            None if self.slots.len() < SLOTS => {
                let buf = crate::gpu::capture_buf(device);
                self.slots.push(Slot { buf, free: Arc::new(AtomicBool::new(true)), size });
                self.slots.len() - 1
            }
            None => {
                self.skipped += 1;
                return None;
            }
        };
        // the render size changed (the settings): a buffer of the new size
        if self.slots[i].size != size {
            self.slots[i] = Slot { buf: crate::gpu::capture_buf(device), free: Arc::new(AtomicBool::new(true)), size };
        }
        self.slots[i].free.store(false, Ordering::Release);
        self.spent.0 += t0.elapsed().as_secs_f64();
        Some(i)
    }

    pub(crate) fn buf(&self, i: usize) -> &wgpu::Buffer {
        &self.slots[i].buf
    }

    /// After the submit that copied into slot `i`: map it; the worker gets it once the GPU is done.
    pub(crate) fn sent(&mut self, i: usize, t: f64, bgra: bool) {
        let t0 = std::time::Instant::now();
        let s = &self.slots[i];
        let (tx, buf, free) = (self.tx.clone(), s.buf.clone(), s.free.clone());
        let (w, h) = s.size;
        let row = crate::gpu::row_bytes() as usize;
        s.buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            if r.is_ok() {
                let _ = tx.send(Msg::Frame { t, buf, free, w, h, row, bgra });
            } else {
                free.store(true, Ordering::Release);
            }
        });
        self.spent = (self.spent.0 + t0.elapsed().as_secs_f64(), self.spent.1 + 1);
    }

    /// Saves the last `SPAN` seconds to `path`; the line saying so comes on `said`. False while another is saved.
    pub(crate) fn save(&self, path: String) -> bool {
        if self.saving.swap(true, Ordering::AcqRel) {
            return false;
        }
        let _ = self.tx.send(Msg::Save(path, self.said_tx.clone(), (self.spent.0, self.spent.1, self.skipped), self.saving.clone()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(t: f64, w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Shot {
        Shot { t, w, h, rgb: (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect() }
    }

    #[test]
    fn the_ring_keeps_the_last_span_and_drops_the_oldest() {
        let mut r = Ring::default();
        for i in 0..(SPAN * FPS * 3.0) as usize {
            r.push(shot(i as f64 / FPS, 2, 2, |_, _| [0; 3]));
        }
        let (a, b) = (r.0.front().unwrap().t, r.0.back().unwrap().t);
        assert!(b - a <= SPAN && b - a >= SPAN - 1.0 / FPS, "kept {a}..{b}");
        assert!(r.0.len() as f64 <= SPAN * FPS + 1.0, "bounded: {}", r.0.len());
        assert_eq!(b, (SPAN * FPS * 3.0 - 1.0) / FPS, "the newest is kept");
        // a clock running fast is held to the count
        let mut r = Ring::default();
        for i in 0..2000 {
            r.push(shot(i as f64 * 0.001, 1, 1, |_, _| [0; 3]));
        }
        assert_eq!(r.0.len(), (SPAN * FPS) as usize + 1);
    }

    #[test]
    fn a_stall_gives_one_frame_not_two_back_to_back() {
        let mut n = 0.0;
        let due: Vec<f64> = [0.0, 0.01, 0.09, 2.0, 2.01, 2.02, 2.09].into_iter().filter(|&t| step(&mut n, t)).collect();
        assert_eq!(due, [0.0, 0.09, 2.0, 2.09]);
    }

    #[test]
    fn a_frame_is_box_filtered_to_the_clip_width() {
        let (sw, sh) = (WIDTH * 2, 4);
        let row = (sw as usize * 4).div_ceil(256) * 256;
        let mut src = vec![0u8; row * sh as usize];
        for y in 0..sh as usize {
            for x in 0..sw as usize {
                // BGRA: blue 200 on even columns, 100 on odd ones; red the row's number times 10
                src[y * row + x * 4..y * row + x * 4 + 4].copy_from_slice(&[if x % 2 == 0 { 200 } else { 100 }, 0, (y * 10) as u8, 255]);
            }
        }
        let (w, h, rgb) = downscale(&src, sw, sh, row, true);
        assert_eq!((w, h), (WIDTH, 2));
        assert_eq!(&rgb[..3], &[5, 0, 150], "red from rows 0 and 1, blue the two columns' mean");
        assert_eq!(&rgb[(w as usize) * 3..(w as usize) * 3 + 3], &[25, 0, 150]);
    }

    #[test]
    fn synthetic_frames_encode_and_decode_back() {
        let (w, h) = (256, 128);
        // a square moving over a gradient: most of each frame stays, the square's old and new places change
        let shots: Vec<Arc<Shot>> = (0..6)
            .map(|i| {
                Arc::new(shot(i as f64 / FPS, w, h, move |x, y| {
                    if (i * 32..i * 32 + 32).contains(&x) && (32..64).contains(&y) { [250, 20, 20] } else { [x as u8, (y * 2) as u8, 120] }
                }))
            })
            .collect();
        let bytes = encode(&shots).unwrap();
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::RGBA);
        let mut d = o.read_info(&bytes[..]).unwrap();
        let mut screen = vec![0u8; (w * h * 4) as usize];
        let mut n = 0;
        let mut delays = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() {
            assert_eq!((f.width, f.height, f.left, f.top), (w as u16, h as u16, 0, 0));
            delays.push(f.delay);
            for (p, px) in f.buffer.chunks_exact(4).enumerate() {
                if px[3] != 0 {
                    screen[p * 4..p * 4 + 4].copy_from_slice(px);
                }
            }
            // what is shown matches the source within the palette's error (32k colours into 255: about 5 at best), and the square
            let s = &shots[n];
            let err = |p: usize| (0..3).map(|c| s.rgb[p * 3 + c].abs_diff(screen[p * 4 + c])).max().unwrap() as f64;
            let mean = (0..(w * h) as usize).map(err).sum::<f64>() / (w * h) as f64;
            assert!(mean <= 10.0, "frame {n} differs by {mean:.1} on average");
            let centre = (48 * w + n as u32 * 32 + 16) as usize;
            assert!(err(centre) <= 12.0, "frame {n}'s square is {:?}", &screen[centre * 4..centre * 4 + 3]);
            n += 1;
        }
        assert_eq!(n, 6);
        assert!(delays.iter().all(|&d| (8..=9).contains(&d)), "12 fps is 8 or 9 cs a frame: {delays:?}");
    }
}
