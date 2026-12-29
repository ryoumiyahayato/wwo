use super::*;

struct Drape {
    size: [u32; 2],
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

// The expensive map stage can run before the scene has a profile layout.
// Dropping the renderer closes both channels, including during opening.
pub(super) struct MarkedJob {
    profiles: Option<mpsc::SyncSender<wgpu::BindGroupLayout>>,
    pub(super) ready: mpsc::Receiver<MarkedForest>,
    // wgpu 24 error scopes belong to the device. Only a debug shader reload
    // waits on this lock. Frames and the profile handoff never take it.
    pub(super) current: Arc<Mutex<bool>>,
}

impl MarkedJob {
    pub(super) fn start(
        window: &std::sync::Weak<Window>, device: &wgpu::Device, format: wgpu::TextureFormat,
        shader: &wgpu::ShaderModule, groups: [&wgpu::BindGroupLayout; 4], relief: &Relief,
        validated_map: Option<wgpu::RenderPipeline>,
    ) -> Option<Self> {
        let (send, profiles) = mpsc::sync_channel(1);
        let (publish, ready) = mpsc::sync_channel(1);
        let current = Arc::new(Mutex::new(true));
        let gate = current.clone();
        let window = window.clone();
        let device = device.clone();
        let shader = shader.clone();
        let groups = groups.map(Clone::clone);
        let reader = relief.layout.clone();
        let material = relief.material.clone();
        let worker = std::thread::Builder::new().name("military-map".into()).spawn(move || {
            let map = if let Some(map) = validated_map { map } else {
                let active = gate.lock().unwrap();
                if !*active { return; }
                render_pipeline(&device, format, &groups.each_ref(), &shader, "map_triangle", "marked_map", &[])
            };
            // Never hold the reload lock while waiting for the city scene.
            let Ok(profiles) = profiles.recv() else { return; };
            let forest = {
                let active = gate.lock().unwrap();
                if !*active { return; }
                MarkedForest::new(&device, format, map, &reader, &material, profiles)
            };
            if publish.send(forest).is_ok() {
                if let Some(window) = window.upgrade() { window.request_redraw(); }
            }
        });
        if let Err(error) = worker {
            eprintln!("Military forest pipeline worker unavailable, keeping regular map: {error}");
            return None;
        }
        Some(Self { profiles: Some(send), ready, current })
    }

    pub(super) fn install_profiles(&mut self, scene: &crate::cold_scene::Scene) {
        if let Some(send) = self.profiles.take() {
            let _ = send.send(scene.profile_layout());
        }
    }
}

// A single R8 plane suffices on a flat chart. On a tilted chart the DEM
// pass produces the second plane at the same depth and UV as the colour.
pub(super) struct MarkedForest {
    pub(super) map: wgpu::RenderPipeline,
    forest: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    ground: Option<Drape>,
    screen: Option<Drape>,
}

impl MarkedForest {
    pub(super) fn new(
        device: &wgpu::Device, format: wgpu::TextureFormat,
        map: wgpu::RenderPipeline, reader: &wgpu::BindGroupLayout,
        material: &wgpu::BindGroupLayout, profiles: wgpu::BindGroupLayout,
    ) -> Self {
        let layout = layout(device, &[sampled(0)]);
        let forest = crate::cold_scene::marked_forest_pipeline(device, format, [reader, &profiles, &layout]);
        let mesh = Relief::mesh_pipeline(device, format, reader, material, Some(&layout));
        Self { map, forest, mesh, layout, ground: None, screen: None }
    }

    pub(super) fn prepare(
        &mut self, device: &wgpu::Device,
        size: [u32; 2], relief: &Relief,
    ) {
        let make_plane = || {
            let view = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Military cell stroke"),
                size: extent([size[0], size[1], 1]),
                mip_level_count: 1, sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }).create_view(&Default::default());
            let group = bind(device, &self.layout, &[tex_resource(0, &view)]);
            Drape { size, view, group }
        };
        if self.ground.as_ref().is_none_or(|plane| plane.size != size) {
            self.ground = Some(make_plane());
            self.screen = None;
        }
        if relief.drape.is_some() {
            self.screen.get_or_insert_with(make_plane);
        } else {
            self.screen = None;
        }
    }

    pub(super) fn release_targets(&mut self) {
        self.ground = None;
        self.screen = None;
    }

    pub(super) fn attachment(&self, tilted: bool) -> wgpu::RenderPassColorAttachment<'_> {
        let plane = if tilted { &self.screen } else { &self.ground };
        wgpu::RenderPassColorAttachment {
            view: &plane.as_ref().expect("prepared cell stroke").view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        }
    }

    pub(super) fn forest_bindings(&self) -> (&wgpu::RenderPipeline, &wgpu::BindGroup) {
        let plane = self.screen.as_ref().or(self.ground.as_ref()).expect("prepared cell stroke");
        (&self.forest, &plane.group)
    }
}

pub(super) struct Relief {
    pub grid: wgpu::Buffer,
    pub layout: wgpu::BindGroupLayout,
    pub group: wgpu::BindGroup,
    output: wgpu::BindGroup,
    sample: wgpu::ComputePipeline,
    mesh: wgpu::RenderPipeline,
    pub(super) material: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    drape: Option<Drape>,
    header: [u32; 8],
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
        let sample = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Sample elevation"),
            layout: Some(&stages(&[groups[0], &writer, groups[1], groups[2]])),
            module: map,
            entry_point: Some("sample_relief"),
            compilation_options: Default::default(),
            cache: None,
        });
        let mesh = Self::mesh_pipeline(device, format, &reader, &material, None);
        Self {
            grid,
            layout: reader,
            group,
            output,
            sample,
            mesh,
            material,
            sampler,
            drape: None,
            header: [0; 8],
        }
    }

    fn mesh_pipeline(
        device: &wgpu::Device, format: wgpu::TextureFormat,
        reader: &wgpu::BindGroupLayout, material: &wgpu::BindGroupLayout,
        mask: Option<&wgpu::BindGroupLayout>,
    ) -> wgpu::RenderPipeline {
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
        let attachments = [Some(format.into()), Some(wgpu::TextureFormat::R8Unorm.into())];
        let groups = [reader, material].into_iter().chain(mask).collect::<Vec<_>>();
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Terrain mesh"),
            layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("DEM drape"),
                bind_group_layouts: &groups,
                push_constant_ranges: &[],
            })),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("terrain_vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if mask.is_some() { "marked_terrain" } else { "terrain_color" }),
                targets: &attachments[..1 + usize::from(mask.is_some())],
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
        })
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        mpp: f32,
        cos: f32,
        map_theme: f32,
        building_light: u32,
    ) {
        // Cold models also read the header on a flat chart. Only the
        // elevation grid disappears when the camera points straight down.
        let mut cells = [0; 2];
        if cos >= 1. {
            self.drape = None;
        } else if self.drape.as_ref().is_none_or(|t| t.size != size) {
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
        if self.drape.is_some() {
            let mut step = 6;
            loop {
                cells = size.map(|v| v.div_ceil(step));
                if (cells[0] + 1) * (cells[1] + 1) <= Self::MAX_POINTS {
                    break;
                }
                step += 1;
            }
        }
        // ReliefGrid.pad.x carries MapStyleTheme::shader_index. The DEM
        // compute pass writes metres only, so unchanged headers persist.
        let header = [
            (size[0] as f32).to_bits(), (size[1] as f32).to_bits(),
            mpp.to_bits(), cos.to_bits(), cells[0], cells[1], map_theme as u32, building_light,
        ];
        if self.header != header {
            queue.write_buffer(&self.grid, 0, bytemuck::cast_slice(&header));
            self.header = header;
        }
    }

    pub(super) fn release_target(&mut self) {
        self.drape = None;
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
        marked: Option<&MarkedForest>,
    ) -> bool {
        let Some(drape) = &self.drape else {
            return false;
        };
        let depth = &depth.expect("tilted map depth").1;
        let [x, y] = [self.header[4], self.header[5]];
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
        }
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: image,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                store: wgpu::StoreOp::Store,
            },
        }), marked.map(|m| m.attachment(true))];
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Drape ground and infrastructure"),
            color_attachments: &attachments[..1 + usize::from(marked.is_some())],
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
        if let Some(marked) = marked {
            pass.set_pipeline(&marked.mesh);
            pass.set_bind_group(2, &marked.ground.as_ref().expect("ground stroke").group, &[]);
        } else {
            pass.set_pipeline(&self.mesh);
        }
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_bind_group(1, &drape.group, &[]);
        pass.draw(0..6 * x * y, 0..1);
        true
    }
}
