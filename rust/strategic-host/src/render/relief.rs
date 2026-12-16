use super::*;

struct Drape {
    size: [u32; 2],
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

pub(super) struct Relief {
    pub grid: wgpu::Buffer,
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
    output: wgpu::BindGroup,
    sample: wgpu::ComputePipeline,
    limit: [wgpu::ComputePipeline; 2],
    mesh: wgpu::RenderPipeline,
    material: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    drape: Option<Drape>,
    cells: [u32; 2],
}

fn storage(binding: u32, stage: wgpu::ShaderStages, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    entry(
        binding,
        stage,
        wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

pub(super) fn height_binding() -> wgpu::BindGroupLayoutEntry {
    storage(2, wgpu::ShaderStages::VERTEX, true)
}

impl Relief {
    const MAX_POINTS: u32 = 512 * 512;
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        map: &wgpu::ShaderModule,
        groups: [&wgpu::BindGroupLayout; 3],
    ) -> Self {
        let grid = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Metre elevations"),
            size: 36 + 4 * Self::MAX_POINTS as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let writer = layout(device, &[storage(11, wgpu::ShaderStages::COMPUTE, false)]);
        let output = bind(device, &writer, &[buf_resource(11, &grid)]);
        let reader = layout(device, &[height_binding()]);
        let group = bind(device, &reader, &[buf_resource(2, &grid)]);
        let material = layout(device, &[sampled(0), sampler_entry(1)]);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let stages = |layouts: &[&wgpu::BindGroupLayout]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("DEM drape"),
                bind_group_layouts: layouts,
                push_constant_ranges: &[],
            })
        };
        let layout = stages(&[groups[0], &writer, groups[1], groups[2]]);
        let compute = |name| device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(name),
            layout: Some(&layout),
            module: map,
            entry_point: Some(name),
            compilation_options: Default::default(),
            cache: None,
        });
        let sample = compute("sample_relief");
        let limit = [compute("limit_columns"), compute("limit_rows")];
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Terrain mesh"),
            source: wgpu::ShaderSource::Wgsl(
                concat!(
                    include_str!("../ground_frame.wgsl"),
                    "\n",
                    include_str!("../relief_mesh.wgsl")
                )
                .into(),
            ),
        });
        let mesh = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Terrain mesh"),
            layout: Some(&stages(&[&reader, &material])),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("terrain_vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("terrain_color"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: ModelLayer::DEPTH,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        Self {
            grid,
            layout: reader,
            group,
            output,
            sample,
            limit,
            mesh,
            material,
            sampler,
            drape: None,
            cells: [0; 2],
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        mpp: f32,
        cos: f32,
    ) {
        if cos >= 1. {
            if self.drape.take().is_some() {
                queue.write_buffer(&self.grid, 16, &[0; 8]);
            }
            return;
        }
        if self.drape.as_ref().is_none_or(|t| t.size != size) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("Terrain drape"),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default());
            let group = bind(
                device,
                &self.material,
                &[tex_resource(0, &view), sampler_resource(1, &self.sampler)],
            );
            self.drape = Some(Drape { size, view, group });
        }
        let mut step = 6;
        loop {
            self.cells = size.map(|v| v.div_ceil(step));
            if (self.cells[0] + 1) * (self.cells[1] + 1) <= Self::MAX_POINTS {
                break;
            }
            step += 1;
        }
        let [x, y] = self.cells;
        queue.write_buffer(
            &self.grid,
            0,
            bytemuck::cast_slice(&[
                (size[0] as f32).to_bits(),
                (size[1] as f32).to_bits(),
                mpp.to_bits(),
                cos.to_bits(),
                x,
                y,
                0,
                0,
            ]),
        );
    }

    pub fn target<'a>(&'a self, image: &'a wgpu::TextureView) -> &'a wgpu::TextureView {
        self.drape.as_ref().map_or(image, |t| &t.view)
    }

    pub fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        image: &wgpu::TextureView,
        depth: Option<&([u32; 2], wgpu::TextureView)>,
        groups: [&wgpu::BindGroup; 3],
    ) -> bool {
        let Some(drape) = &self.drape else {
            return false;
        };
        let depth = &depth.expect("tilted map depth").1;
        let [x, y] = self.cells;
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&self.sample);
            for (i, g) in [groups[0], &self.output, groups[1], groups[2]]
                .into_iter()
                .enumerate()
            {
                pass.set_bind_group(i as u32, g, &[]);
            }
            pass.dispatch_workgroups((x + 1).div_ceil(8), (y + 1).div_ceil(8), 1);
            for (pipeline, lines) in self.limit.iter().zip([x + 1, y + 1]) {
                pass.set_pipeline(pipeline);
                pass.dispatch_workgroups(lines.div_ceil(64), 1, 1);
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Drape ground and infrastructure"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: image,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.mesh);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_bind_group(1, &drape.group, &[]);
        pass.draw(0..6 * x * y, 0..1);
        true
    }
}
