//! NVIDIA's DLSS (the crate dlss_wgpu) in the place of rebuild.wgsl, as fsr.rs: the scene, its depth and its motion into
//! the window-sized `Upscale::grown[0]`. Built with `--features dlss` only, which needs NVIDIA's SDK (docs/playing.md);
//! dlss_off.rs stands in for it without. Where it cannot run, `upscale::NO_DLSS` is set and its setting is FSR 3.
use crate::gpu::{h, sh, sw, w};
use crate::upscale::NO_DLSS;
use dlss_wgpu::super_resolution::{DlssSuperResolution, DlssSuperResolutionExposure, DlssSuperResolutionRenderParameters};
use dlss_wgpu::{DlssFeatureFlags, DlssPerfQualityMode, DlssSdk, FeatureSupport};
use std::sync::{atomic::Ordering, Arc, Mutex};

/// The game's name to NVIDIA's library, made up once.
const PROJECT: uuid::Uuid = uuid::Uuid::from_u128(0x81a30a8c_39fb_4d2b_8385_2e23f6d0bc25);

/// The instance, with the extensions DLSS asks for where the driver knows it.
pub(crate) fn instance(d: wgpu::InstanceDescriptor) -> wgpu::Instance {
    dlss_wgpu::create_instance(PROJECT, &d, &mut FeatureSupport::default()).unwrap_or_else(|e| {
        eprintln!("[technoape] no DLSS: {e}");
        wgpu::Instance::new(d)
    })
}

/// The device with DLSS's extensions: None where it cannot run (`NO_DLSS` is set), and the plain one is made.
pub(crate) fn device(adapter: &wgpu::Adapter, d: &wgpu::DeviceDescriptor) -> Option<(wgpu::Device, wgpu::Queue)> {
    NO_DLSS.store(true, Ordering::Relaxed);
    let info = adapter.get_info();
    // (NVIDIA's library lies beside the exe, tools/dlss.sh, or in the SDK a shell names)
    let beside = std::env::current_exe().is_ok_and(|p| p.with_file_name("nvngx_dlss.dll").exists());
    if info.vendor != 0x10de || !info.name.contains("RTX") || !(beside || std::env::var_os("DLSS_SDK").is_some()) {
        return None;
    }
    let mut can = FeatureSupport::default();
    let made = dlss_wgpu::request_device(PROJECT, adapter, d, &mut can, Some(d.required_limits.clone()));
    match made {
        Ok(made) => {
            NO_DLSS.store(!can.super_resolution_supported, Ordering::Relaxed);
            Some(made)
        }
        Err(e) => {
            eprintln!("[technoape] no DLSS: {e}");
            None
        }
    }
}

type Context = Arc<Mutex<DlssSuperResolution>>;
type Sdk = Arc<std::sync::OnceLock<Result<Arc<Mutex<DlssSdk>>, String>>>;

/// NVIDIA's library on this device, and its last context: one does for every render size of a window under 100 %, so a
/// step of Dynamic resolution makes one only to or from 100 % with TAA. The library takes 2 to 3 s to start (an RTX 3070),
/// so a thread starts it when DLSS is first wanted; till then the picture is rebuilt by ours (`Dlss::new`).
pub(crate) struct Kept {
    adapter: wgpu::Adapter,
    sdk: Sdk,
    started: std::sync::atomic::AtomicBool,
    ctx: Mutex<Option<([u32; 2], bool, Context)>>,
}

/// Why there is no context.
enum No {
    Starting,
    Failed(String),
}

impl Kept {
    pub(crate) fn new(adapter: &wgpu::Adapter) -> Kept {
        Kept { adapter: adapter.clone(), sdk: Default::default(), started: Default::default(), ctx: Default::default() }
    }

    /// Whether the library's start has ended, well or not.
    pub(crate) fn ready(&self) -> bool {
        self.sdk.get().is_some()
    }

    /// The context for the window and scene as they are.
    fn context(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Context, No> {
        if !self.started.swap(true, Ordering::Relaxed) {
            let (sdk, device) = (self.sdk.clone(), device.clone());
            std::thread::spawn(move || {
                let t0 = std::time::Instant::now();
                let made = DlssSdk::new(PROJECT, device.clone()).map_err(|e| {
                    // (dlss_wgpu leaves NVIDIA's library open when it fails, and that crashes the exit once the device is gone)
                    std::mem::forget(device);
                    e.to_string()
                });
                eprintln!("[technoape] DLSS: NVIDIA's library started in {:.2} s", t0.elapsed().as_secs_f64());
                let _ = sdk.set(made);
            });
        }
        let sdk = match self.sdk.get() {
            None => return Err(No::Starting),
            Some(Err(e)) => return Err(No::Failed(e.clone())),
            Some(Ok(sdk)) => sdk.clone(),
        };
        let (size, native) = ([w(), h()], (sw(), sh()) == (w(), h()));
        let mut ctx = self.ctx.lock().unwrap();
        if let Some((s, n, c)) = &*ctx {
            if (*s, *n) == (size, native) {
                return Ok(c.clone());
            }
        }
        *ctx = None;
        let t0 = std::time::Instant::now();
        let mode = if native { DlssPerfQualityMode::Dlaa } else { DlssPerfQualityMode::Quality };
        let flags = DlssFeatureFlags::LowResolutionMotionVectors | DlssFeatureFlags::InvertedDepth;
        let c = DlssSuperResolution::new(size, mode, flags, sdk, device, queue).map_err(|e| No::Failed(e.to_string()))?;
        eprintln!("[technoape] DLSS: {:?}, renders at {:?}, made in {:.1} ms", c.render_resolution(), c.render_resolution_range(), t0.elapsed().as_secs_f64() * 1000.0);
        let c = Arc::new(Mutex::new(c));
        *ctx = Some((size, native, c.clone()));
        Ok(c)
    }
}

impl Drop for Kept {
    /// On a lost device NVIDIA's library cannot be closed, and dlss_wgpu panics when it tries: left as it is.
    fn drop(&mut self) {
        if crate::gpu::DEVICE_LOST.load(Ordering::Relaxed) {
            std::mem::forget((self.sdk.clone(), self.ctx.get_mut().unwrap().take()));
        }
    }
}

pub(crate) struct Dlss {
    motion: crate::fsr::Motion,
    ctx: Context,
    device: wgpu::Device,
    adapter: wgpu::Adapter,
    /// The scene, its depth, the picture made.
    of: [wgpu::TextureView; 3],
    /// Nothing is drawn yet.
    first: bool,
}

impl Dlss {
    /// None while NVIDIA's library starts, and when it fails: `NO_DLSS` is then set, and the next frame's targets are FSR 3's.
    pub(crate) fn new(device: &crate::maker::Maker, queue: &wgpu::Queue, kept: &Kept, of: [&wgpu::TextureView; 3], motion: crate::fsr::Motion) -> Option<Dlss> {
        match kept.context(device, queue) {
            Ok(ctx) => Some(Dlss { motion, ctx, device: (**device).clone(), adapter: kept.adapter.clone(), of: of.map(|v| v.clone()), first: true }),
            Err(No::Starting) => None,
            Err(No::Failed(e)) => {
                failed(&e);
                None
            }
        }
    }

    /// This frame's picture (`p`, `jit` and `anew` as `Fsr::record`'s). DLSS takes a command buffer of its own: what `enc`
    /// held till now and that one go into `before`, to be submitted ahead of `enc`, which starts anew.
    pub(crate) fn record(&mut self, enc: &mut wgpu::CommandEncoder, p: usize, jit: [f32; 2], anew: bool, before: &mut Vec<wgpu::CommandBuffer>) {
        self.motion.draw(enc, p);
        if std::mem::take(&mut self.first) {
            // wgpu does not see DLSS write its picture, and would clear it at its first reading, after DLSS: cleared before
            let ops = wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store };
            enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("dlss-first"), color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &self.of[2], depth_slice: None, resolve_target: None, ops })], ..Default::default() });
        }
        let size = [sw() as f32, sh() as f32];
        let [color, depth, dlss_output] = &self.of;
        let params = DlssSuperResolutionRenderParameters {
            color,
            depth,
            motion_vectors: &self.motion.to,
            // (the scene is in the screen's colours already: it reads no exposure)
            exposure: DlssSuperResolutionExposure::Automatic,
            bias: None,
            dlss_output,
            reset: anew,
            jitter_offset: [jit[0] * size[0], jit[1] * size[1]],
            partial_texture_size: Some([sw(), sh()]),
            motion_vector_scale: Some(size),
        };
        match self.ctx.lock().unwrap().render(params, enc, &self.adapter) {
            Ok(made) => before.extend([std::mem::replace(enc, self.device.create_command_encoder(&Default::default())).finish(), made]),
            Err(e) => failed(&e.to_string()),
        }
    }
}

fn failed(why: &str) {
    eprintln!("[technoape] DLSS failed, FSR 3 instead: {why}");
    NO_DLSS.store(true, Ordering::Relaxed);
}
