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

/// NVIDIA's library on this device, started when DLSS is first chosen, and its last context: one does for every render
/// size of a window, so a step of Dynamic resolution makes none.
pub(crate) struct Kept {
    adapter: wgpu::Adapter,
    sdk: Mutex<Option<Arc<Mutex<DlssSdk>>>>,
    ctx: Mutex<Option<([u32; 2], bool, Context)>>,
}

impl Kept {
    pub(crate) fn new(adapter: &wgpu::Adapter) -> Kept {
        Kept { adapter: adapter.clone(), sdk: Default::default(), ctx: Default::default() }
    }

    /// The context for the window and scene as they are.
    fn context(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Context, String> {
        let (size, native) = ([w(), h()], (sw(), sh()) == (w(), h()));
        let mut ctx = self.ctx.lock().unwrap();
        if let Some((s, n, c)) = &*ctx {
            if (*s, *n) == (size, native) {
                return Ok(c.clone());
            }
        }
        *ctx = None;
        let mut sdk = self.sdk.lock().unwrap();
        if sdk.is_none() {
            *sdk = Some(DlssSdk::new(PROJECT, device.clone()).map_err(|e| {
                // (dlss_wgpu leaves NVIDIA's library open when it fails, and that crashes the exit once the device is gone)
                std::mem::forget(device.clone());
                e.to_string()
            })?);
        }
        let mode = if native { DlssPerfQualityMode::Dlaa } else { DlssPerfQualityMode::Quality };
        let flags = DlssFeatureFlags::LowResolutionMotionVectors | DlssFeatureFlags::InvertedDepth;
        let c = DlssSuperResolution::new(size, mode, flags, sdk.clone().unwrap(), device, queue).map_err(|e| e.to_string())?;
        eprintln!("[technoape] DLSS: {:?}, renders at {:?}", c.render_resolution(), c.render_resolution_range());
        let c = Arc::new(Mutex::new(c));
        *ctx = Some((size, native, c.clone()));
        Ok(c)
    }
}

impl Drop for Kept {
    /// On a lost device NVIDIA's library cannot be closed, and dlss_wgpu panics when it tries: left as it is.
    fn drop(&mut self) {
        if crate::gpu::DEVICE_LOST.load(Ordering::Relaxed) {
            std::mem::forget((self.sdk.get_mut().unwrap().clone(), self.ctx.get_mut().unwrap().take()));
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
}

impl Dlss {
    /// None when it fails: `NO_DLSS` is set, and the next frame's targets are FSR 3's.
    pub(crate) fn new(device: &crate::maker::Maker, queue: &wgpu::Queue, kept: &Kept, of: [&wgpu::TextureView; 3], motion: crate::fsr::Motion) -> Option<Dlss> {
        match kept.context(device, queue) {
            Ok(ctx) => Some(Dlss { motion, ctx, device: (**device).clone(), adapter: kept.adapter.clone(), of: of.map(|v| v.clone()) }),
            Err(e) => {
                failed(&e);
                None
            }
        }
    }

    /// This frame's picture (`p`, `jit` and `anew` as `Fsr::record`'s). DLSS takes a command buffer of its own: what `enc`
    /// held till now and that one go into `before`, to be submitted ahead of `enc`, which starts anew.
    pub(crate) fn record(&mut self, enc: &mut wgpu::CommandEncoder, p: usize, jit: [f32; 2], anew: bool, before: &mut Vec<wgpu::CommandBuffer>) {
        self.motion.draw(enc, p);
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
