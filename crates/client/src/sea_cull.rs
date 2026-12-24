//! The sea's draws that lie whole behind the land, dropped on the GPU before its pass (shader_cull.wgsl).
use crate::gpu::{sh, sw, DrawIndexed, IND_SEA, MAX_CHUNKS};

/// shader_cull.wgsl's CULL_TILE.
const TILE: u32 = 16;

pub(crate) struct SeaCull {
    layout: wgpu::BindGroupLayout,
    far: wgpu::ComputePipeline,
    sea: wgpu::ComputePipeline,
    span: wgpu::Buffer,
    tiles: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

impl SeaCull {
    /// `shader` and `main`: the terrain's module and its bind group's layout; `indirect` the buffer of the draws.
    pub(crate) fn new(device: &wgpu::Device, shader: &wgpu::ShaderModule, main: &wgpu::BindGroupLayout, cache: Option<&wgpu::PipelineCache>, indirect: &wgpu::Buffer, depth: &wgpu::TextureView) -> SeaCull {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None };
        let store = |read_only| wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sea cull"),
            entries: &[
                entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(1, store(false)),
                entry(2, store(false)),
                entry(3, store(true)),
            ],
        });
        let of = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("sea cull"), bind_group_layouts: &[Some(main), Some(&layout)], immediate_size: 0 });
        let pipe = |name| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some(name), layout: Some(&of), module: shader, entry_point: Some(name), compilation_options: Default::default(), cache });
        let span = device.create_buffer(&wgpu::BufferDescriptor { label: Some("sea spans"), size: MAX_CHUNKS as u64 * 16, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let (tiles, bind) = SeaCull::bound(device, &layout, &span, indirect, depth);
        SeaCull { far: pipe("cull_far"), sea: pipe("cull_sea"), layout, span, tiles, bind }
    }

    fn bound(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, span: &wgpu::Buffer, indirect: &wgpu::Buffer, depth: &wgpu::TextureView) -> (wgpu::Buffer, wgpu::BindGroup) {
        let size = (sw().div_ceil(TILE) * sh().div_ceil(TILE)) as u64 * 4;
        let tiles = device.create_buffer(&wgpu::BufferDescriptor { label: Some("far tiles"), size, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let draws = wgpu::BufferBinding { buffer: indirect, offset: IND_SEA, size: std::num::NonZeroU64::new(MAX_CHUNKS as u64 * 20) };
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sea cull"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 1, resource: tiles.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Buffer(draws) },
                wgpu::BindGroupEntry { binding: 3, resource: span.as_entire_binding() },
            ],
        });
        (tiles, bind)
    }

    /// The scene's depth is another texture now.
    pub(crate) fn resize(&mut self, device: &wgpu::Device, indirect: &wgpu::Buffer, depth: &wgpu::TextureView) {
        (self.tiles, self.bind) = SeaCull::bound(device, &self.layout, &self.span, indirect, depth);
    }

    /// Drops the hidden ones of the draws `args`, whose water lies between the layers `spans`; the depth is finished.
    pub(crate) fn record(&self, queue: &wgpu::Queue, enc: &mut wgpu::CommandEncoder, main: &wgpu::BindGroup, args: &[DrawIndexed], spans: &[[f32; 2]]) {
        let n = args.len();
        let rows: Vec<[f32; 4]> = spans.iter().map(|s| [s[0], s[1], n as f32, 0.0]).collect();
        queue.write_buffer(&self.span, 0, bytemuck::cast_slice(&rows));
        // (0: nearer than any depth)
        enc.clear_buffer(&self.tiles, 0, None);
        let mut cp = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("sea cull"), timestamp_writes: None });
        cp.set_bind_group(0, main, &[]);
        cp.set_bind_group(1, &self.bind, &[]);
        cp.set_pipeline(&self.far);
        cp.dispatch_workgroups(sw().div_ceil(TILE), sh().div_ceil(TILE), 1);
        cp.set_pipeline(&self.sea);
        cp.dispatch_workgroups((n as u32).div_ceil(16), 1, 1);
    }
}
