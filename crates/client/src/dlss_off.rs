//! dlss.rs in a build without DLSS (no `--features dlss`): the plain instance and device, and no DLSS.
pub(crate) fn instance(d: wgpu::InstanceDescriptor) -> wgpu::Instance {
    wgpu::Instance::new(d)
}

pub(crate) fn device(_: &wgpu::Adapter, _: &wgpu::DeviceDescriptor) -> Option<(wgpu::Device, wgpu::Queue)> {
    None
}

pub(crate) struct Kept;

impl Kept {
    pub(crate) fn new(_: &wgpu::Adapter) -> Kept {
        Kept
    }

    pub(crate) fn ready(&self) -> bool {
        false
    }
}

/// (none is ever made)
pub(crate) enum Dlss {}

impl Dlss {
    pub(crate) fn new(_: &crate::maker::Maker, _: &wgpu::Queue, _: &Kept, _: [&wgpu::TextureView; 3], _: crate::fsr::Motion) -> Option<Dlss> {
        None
    }

    pub(crate) fn record(&mut self, _: &mut wgpu::CommandEncoder, _: usize, _: [f32; 2], _: bool, _: &mut Vec<wgpu::CommandBuffer>) {
        match *self {}
    }
}
