//! The device for what is made again when the render size changes (gi.rs, upscale.rs, fsr.rs): its pipelines and shader
//! modules are made once and handed out again, so a change of size costs textures and bind groups only. (Made anew they
//! took 35 to 65 ms of a frame, with the pipeline cache on disk; Dynamic resolution steps in play.)
use std::collections::HashMap;
use std::sync::Mutex;

pub(crate) struct Maker {
    device: wgpu::Device,
    render: Mutex<HashMap<String, wgpu::RenderPipeline>>,
    compute: Mutex<HashMap<String, wgpu::ComputePipeline>>,
    modules: Mutex<HashMap<String, wgpu::ShaderModule>>,
}

impl std::ops::Deref for Maker {
    type Target = wgpu::Device;
    fn deref(&self) -> &wgpu::Device {
        &self.device
    }
}

impl Maker {
    pub(crate) fn new(device: &wgpu::Device) -> Maker {
        Maker { device: device.clone(), render: Default::default(), compute: Default::default(), modules: Default::default() }
    }

    /// By its label: a label is one source.
    pub(crate) fn create_shader_module(&self, d: wgpu::ShaderModuleDescriptor) -> wgpu::ShaderModule {
        let key = d.label.expect("a label to keep it by").to_string();
        self.modules.lock().unwrap().entry(key).or_insert_with(|| self.device.create_shader_module(d)).clone()
    }

    /// By its label, entry points and states: its layout and module are the same for the same label.
    pub(crate) fn create_render_pipeline(&self, d: &wgpu::RenderPipelineDescriptor) -> wgpu::RenderPipeline {
        let f = d.fragment.as_ref().map(|f| (f.entry_point, f.targets, f.compilation_options.constants));
        let key = format!("{:?}", (d.label, d.vertex.entry_point, f, &d.primitive, &d.depth_stencil));
        let mut kept = self.render.lock().unwrap();
        // (the upscale's hold the window's size and the sharpness: a window dragged larger makes one a step)
        if kept.len() > 100 {
            kept.clear();
        }
        kept.entry(key).or_insert_with(|| self.device.create_render_pipeline(d)).clone()
    }

    pub(crate) fn create_compute_pipeline(&self, d: &wgpu::ComputePipelineDescriptor) -> wgpu::ComputePipeline {
        let key = format!("{:?}", (d.label, d.entry_point));
        self.compute.lock().unwrap().entry(key).or_insert_with(|| self.device.create_compute_pipeline(d)).clone()
    }
}
