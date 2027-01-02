//! Run the actual production pipelines before presenting the selection globe.
//! No swapchain acquire, CPU readback or full-size intermediate image.
use super::*;

const SIDE: u32 = 16;

fn input<T: Pod>(device: &wgpu::Device, data: &[T], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Opening warmup inputs"), contents: bytemuck::cast_slice(data), usage,
    })
}

impl ModelLayer {
    fn warm_draw(&self, device: &wgpu::Device, pass: &mut wgpu::RenderPass<'_>) {
        use wgpu::BufferUsages as U;
        let matrix = glam::Mat4::IDENTITY.to_cols_array_2d();
        let vertices = input(device, &[[-1.,0.], [3.,0.], [-1.,3.]].map(|[x,y]| ModelVertex {
            position: [x,y,0.5], normal: [0.,0.,1.], color: [1.;4],
        }), U::VERTEX | U::STORAGE);
        let packed = input(device, &[[0u32,3], [10,13], [20,23]], U::VERTEX);
        let dictionary = bind(device, &self.dictionary_layout, &[buf_resource(1, &vertices)]);
        let instance = input(device, &[ModelInstance {
            clip_from_model: matrix, style: [0.,1.,0.,1.], scale_and_mpp: [1.;4],
        }], U::VERTEX);
        let footprint = input(device, &[landmarks::FootprintModel::new([0.;2], 0., [1.;3], 0.)], U::VERTEX);
        let uniform = input(device, &[CityBatchUniform {
            clip_from_page: matrix, fit: matrix, inverse_size_and_opacity: [1.;4],
            material: [1.;4], padding: [0;24],
        }], U::UNIFORM);
        let batch = bind(device, &self.city_pipeline.get_bind_group_layout(1), &[buf_resource(0, &uniform)]);
        pass.set_bind_group(0, &self.materials, &[]);
        // Move each triangle closer so the preceding depth writes cannot occlude it.
        for (i, pipeline) in [&self.pipeline, &self.city_overview_pipeline, &self.packed_pipeline,
                              &self.city_pipeline, &self.opaque_city_pipeline].into_iter().enumerate() {
            pass.set_viewport(0., 0., SIDE as f32, SIDE as f32, 0., 0.9 - i as f32 * 0.15);
            pass.set_pipeline(pipeline);
            if i == 2 { pass.set_bind_group(1, &dictionary, &[]); }
            if i >= 3 { pass.set_bind_group(1, &batch, &[0]); }
            pass.set_vertex_buffer(0, if i == 2 { packed.slice(..) } else { vertices.slice(..) });
            pass.set_vertex_buffer(1, if i >= 3 { footprint.slice(..) } else { instance.slice(..) });
            pass.draw(0..3, 0..1);
        }
    }
}

fn attachment(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::TextureView {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Opening warmup attachment"),
        size: extent([SIDE, SIDE, 1]),
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
    }).create_view(&Default::default())
}

fn render_pass<'a>(encoder: &'a mut wgpu::CommandEncoder, target: &wgpu::TextureView,
                   depth: Option<(&wgpu::TextureView, bool)>) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Opening warmup draw"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target, resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard },
        })],
        depth_stencil_attachment: depth.map(|(view, stencil)| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: (!stencil).then_some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.), store: wgpu::StoreOp::Discard,
            }),
            stencil_ops: stencil.then_some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard,
            }),
        }),
        occlusion_query_set: None, timestamp_writes: None,
    })
}

#[derive(Clone, Copy)]
pub(crate) enum Setup { Landscape, Battle, Surface, Cloud }

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Pass { Compute, Ground, Globe, Survey, Models, Instances, Sync, Ready }

impl Renderer {
    fn opening_format(&self) -> wgpu::TextureFormat {
        match &self.target {
            RenderTarget::Window(_, config) => config.format,
            RenderTarget::Offscreen(texture) => texture.format(),
        }
    }

    pub(crate) fn prepare_opening_pipelines(&mut self, step: Setup) -> io::Result<Option<Setup>> {
        let format = self.opening_format();
        let device = &self.device;
        Ok(match step {
            Setup::Landscape => {
                if self.landscape_pipelines.is_none() && self.landscape.is_none() {
                    self.landscape_pipelines = Some(crate::landscape::Pipelines::new(device, format,
                        [&self.map_layout, &self.pages, &self.close_layout, &self.surface.layout],
                        &self.landscape_shader));
                }
                Some(Setup::Battle)
            }
            Setup::Battle => {
                self.battle_pipeline.get_or_insert_with(|| crate::battle_render::pipeline(device, format));
                Some(Setup::Surface)
            }
            Setup::Surface => {
                if !self.surface.loaded {
                    if let Some(terrain) = &mut self.terrain {
                        self.surface.load(device, &self.queue, terrain.enable_landscape(device))?;
                    }
                }
                Some(Setup::Cloud)
            }
            Setup::Cloud => {
                self.opening_cloud.prepare(true, device, &self.queue, &self.menu_layout, &self.menu_sampler)?;
                self.hold_opening_cloud = true;
                None
            }
        })
    }

    fn opening_fence(&mut self) -> Pass {
        let done = Arc::new(AtomicBool::new(false));
        self.opening_done = Some(done.clone());
        self.queue.on_submitted_work_done(move || done.store(true, Ordering::Release));
        Pass::Sync
    }

    pub(crate) fn warm_opening_frame(&mut self, step: Pass, view: &View, base: &Page) -> Pass {
        if let Some(terrain) = &mut self.terrain {
            terrain.reveal_pages(&HashSet::new(), Instant::now());
            if !terrain.selected_ready() {
                return if step == Pass::Ready { Pass::Sync } else { step };
            }
        }
        if matches!(step, Pass::Sync | Pass::Ready) {
            let Some(done) = &self.opening_done else { return Pass::Compute; };
            let _ = self.device.poll(wgpu::Maintain::Poll);
            return if done.load(Ordering::Acquire) { Pass::Ready } else { Pass::Sync };
        }
        if step == Pass::Compute && self.opening_done.is_some() {
            // Reuse resident pipelines, but fence this visit's page writes.
            self.queue.submit([]);
            return self.opening_fence();
        }
        let format = self.opening_format();
        let device = &self.device;
        let queue = &self.queue;
        let mut encoder = device.create_command_encoder(&Default::default());
        let target = attachment(device, format);
        let depth = ([SIDE; 2], attachment(device, ModelLayer::DEPTH));
        let screen = || input(device, &[[0.,0.], [2.,0.], [0.,2.]].map(|uv| Vertex {
            position: [uv[0] * view.viewport[0], uv[1] * view.viewport[1]], color: [255;4], uv,
        }), wgpu::BufferUsages::VERTEX);
        let mut warm = *view;
        let scale = warm.viewport[0].min(warm.viewport[1]).max(1.) / SIDE as f32;
        warm.viewport[0] = SIDE as f32;
        warm.viewport[1] = SIDE as f32;
        warm.viewport[2] *= scale;
        warm.projection_origin[0] = SIDE as f32 / 2.;
        warm.projection_origin[1] = SIDE as f32 / 2.;
        warm.projection_axes[0][3] = 1.;
        queue.write_buffer(&self.view, 0, bytemuck::bytes_of(&warm));
        let surface = [&self.globals, &self.close_group, &self.surface.group];
        let map = [&self.globals, &base.group, &self.close_group, &self.surface.group];
        let bind_map = |pass: &mut wgpu::RenderPass<'_>| {
            for (i, group) in map.into_iter().enumerate() {
                pass.set_bind_group(i as u32, group, &[]);
            }
        };
        if step == Pass::Compute {
            if let Some(water) = &self.surface.water_raster {
                // The live screen classification must remain paired with its
                // original viewport, even when returning from a previous game.
                let output = water_pixels(device, 4 + u64::from(SIDE * SIDE));
                let buffers = bind(device, &water.pipeline.get_bind_group_layout(3),
                    &[buf_resource(3, &self.surface.water), buf_resource(5, &output)]);
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&water.pipeline);
                for (i, group) in [&water.view, &water.gaps[0], &water.gaps[1], &buffers].into_iter().enumerate() {
                    pass.set_bind_group(i as u32, group, &[]);
                }
                pass.dispatch_workgroups(1, 1, 1);
            }
            if let Some(layer) = &self.landscape_pipelines {
                layer.warm_compute(device, &mut encoder, map);
            }
            if let Some(scene) = &self.cold_scene {
                scene.forest.warm_compute(&mut encoder, surface);
            }
            self.relief.prepare(device, queue, [SIDE; 2], format, 32., 0.8, warm.settings[3], 0);
            self.relief.draw(&mut encoder, &target, Some(&depth), surface, None);
            self.relief.release_target();
        }
        if step == Pass::Ground {
            let ground = attachment(device, NearGround::FORMAT);
            let mut pass = render_pass(&mut encoder, &ground, None);
            bind_map(&mut pass);
            pass.set_pipeline(&self.near.bake);
            pass.draw(0..3, 0..1);
            // An empty run directory clips the synthetic political layer.
            let empty = bind(device, &self.pages, &[buf_resource(0, &base.uniform),
                tex_resource(1, &self.fallback[0]), tex_resource(2, &self.fallback[0]),
                tex_resource(3, &self.fallback[1]), tex_resource(4, &self.fallback[2])]);
            pass.set_bind_group(1, &empty, &[]);
            pass.set_pipeline(&self.near.resolve);
            pass.draw(0..3, 0..1);
        }
        if step == Pass::Globe {
            let mut pass = render_pass(&mut encoder, &target, None);
            bind_map(&mut pass);
            for pipeline in [&self.globe, &self.political_globe, &self.roads,
                             &self.near.composite, &self.near.present, &self.near.motion] {
                pass.set_pipeline(pipeline);
                pass.draw(0..3, 0..1);
            }
            let screen = screen();
            pass.set_vertex_buffer(0, screen.slice(..));
            if let Some(rivers) = &self.rivers {
                pass.set_pipeline(&rivers.pipeline);
                pass.draw(0..3, 0..1);
            }
            pass.set_bind_group(0, &self.screen, &[]);
            for pipeline in [&self.solid, &self.clock_gears, &self.history_light] {
                pass.set_pipeline(pipeline);
                pass.draw(0..3, 0..1);
            }
            for (pipeline, group) in [(&self.skin_solid, &self.skin_art), (&self.glyph, &self.hud_type),
                (&self.country_glyph, &self.country_type), (&self.text, &self.font),
                (&self.flag, &self.flag_art), (&self.clock_face, &self.hud_art)] {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, group, &[]);
                pass.draw(0..3, 0..1);
            }
            pass.set_pipeline(&self.instrument);
            pass.set_bind_group(2, &self.instrument_view, &[]);
            pass.draw(0..3, 0..1);
        }
        if step == Pass::Survey {
            let stencil = attachment(device, SurveyStencil::FORMAT);
            let mut pass = render_pass(&mut encoder, &target, Some((&stencil, true)));
            bind_map(&mut pass);
            for pipeline in [&self.survey_stencil.map, &self.survey_stencil.roads] {
                pass.set_pipeline(pipeline);
                pass.draw(0..3, 0..1);
            }
            let screen = screen();
            pass.set_vertex_buffer(0, screen.slice(..));
            pass.set_bind_group(0, &self.screen, &[]);
            for pipeline in [&self.survey_stencil.stamp, &self.survey_stencil.solid] {
                pass.set_pipeline(pipeline);
                pass.draw(0..3, 0..1);
            }
        }
        if step == Pass::Models {
            let mut pass = render_pass(&mut encoder, &target, Some((&depth.1, false)));
            if let Some(pipeline) = &self.battle_pipeline {
                crate::battle_render::warmup(device, &mut pass, pipeline, &self.fallback[0]);
            }
            if let Some(layer) = &self.landscape_pipelines {
                layer.warm_draw(device, &mut pass, map);
            }
            self.models.warm_draw(device, &mut pass);
        }
        if let Some(scene) = self.cold_scene.as_mut().filter(|_| step == Pass::Instances) {
            let mut pass = render_pass(&mut encoder, &target, Some((&depth.1, false)));
            let transform = input(device, &[[0.8f32,0.,0.,0.], [0.,0.4,0.,0.],
                [0.,1.6,0.,0.], [0.,-0.8,0.95,1.]], wgpu::BufferUsages::VERTEX);
            scene.warm_draw(queue, &mut pass, &self.relief.group, &self.cold_meshes, &transform);
        }
        queue.submit([encoder.finish()]);
        match step {
            Pass::Compute => Pass::Ground,
            Pass::Ground => Pass::Globe,
            Pass::Globe => Pass::Survey,
            Pass::Survey => Pass::Models,
            Pass::Models => Pass::Instances,
            Pass::Instances => self.opening_fence(),
            Pass::Sync | Pass::Ready => unreachable!(),
        }
    }
}

/// Share the resident meshes, masks and picking IDs across frames. Only the
/// small set of opening sites and the two scenario texture layers are copied.
pub(crate) struct ColdBuild {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    meshes: Arc<crate::glb_cold_loader::ColdMeshes>,
    shader: wgpu::ShaderModule,
    grid: wgpu::BindGroupLayout,
    layouts: [wgpu::BindGroupLayout; 3],
    water: Arc<wwo_map_lab::water_geometry::WaterGeometry>,
    ids: Arc<PoliticalIds>,
    tile: Tile,
    sites: crate::cold_scene::OpeningSites,
    elevation: Option<crate::terrain::SharedElevation>,
    masks: Arc<[crate::cold_scene::CityMask]>,
    art: Vec<u8>,
}

pub(super) struct PreparedScene {
    pub(super) scene: crate::cold_scene::Scene,
    pub(super) words: Vec<u32>,
    pub(super) bands: Vec<Vec<u32>>,
    pub(super) atlas: wgpu::Texture,
    pub(super) district_bytes: usize,
    pub(super) encode_ms: f64,
}

impl Renderer {
    pub(crate) fn cold_build(&self, places: &[crate::world::Place], base: &Page, tile: &Tile,
        legacy: Option<&landmarks::Landmarks>, elevation: Option<&crate::terrain::SharedElevation>,
    ) -> Option<ColdBuild> {
        Some(ColdBuild {
            water: self.cold_shore.clone()?,
            device: self.device.clone(), queue: self.queue.clone(), format: self.opening_format(),
            meshes: self.cold_meshes.clone(), shader: self.landscape_shader.clone(),
            grid: self.relief.layout.clone(),
            layouts: [self.map_layout.clone(), self.close_layout.clone(), self.surface.layout.clone()],
            ids: base.ids.clone(), tile: tile.clone(),
            sites: crate::cold_scene::OpeningSites::collect(places, legacy),
            elevation: elevation.cloned(), masks: self.surface.city_masks.clone(),
            art: self.scenario_pixels.clone(),
        })
    }
}

impl ColdBuild {
    pub(super) fn run(self, network: &wwo_map_lab::transport::TransportNetwork,
        districts: &std::collections::BTreeMap<wwo_map_lab::administrative::AdminId, u32>,
        transport: &mut crate::transport_scene::TransportScene,
        report: &dyn Fn(u32) -> io::Result<()>,
    ) -> io::Result<PreparedScene> {
        let mut ground = crate::terrain::CityGround::default();
        let scene = crate::cold_scene::Scene::startup_cold_upload(
            &self.device, self.format, &self.meshes, &self.shader, &self.grid, self.layouts.each_ref(),
            &self.water, network, districts, self.sites, &self.ids, &self.tile, report,
            self.elevation.as_ref(), &self.masks, &mut ground, transport)?;
        report(79)?;
        let indexing = Instant::now();
        let (words, masks) = ground.encode()?;
        if words.len() > crate::terrain::CITY_WORDS { return Err(io::Error::other("P77 surface capacity exceeded")); }
        let layers = 2 + (masks.len() / (256*256*4)) as u32;
        if layers > self.device.limits().max_texture_array_layers { return Err(io::Error::other("district layer limit")); }
        report(81)?;
        let bands = ground_bands::build(&words);
        let mut art = self.art;
        art.resize(256*256*4*2, 0);
        art.extend_from_slice(&masks);
        report(83)?;
        let atlas = blocks::rgba(&self.device, &self.queue, [256,256,layers], &art);
        let district_bytes = masks.len() / if blocks::supported(&self.device) { 4 } else { 1 };
        let encode_ms = indexing.elapsed().as_secs_f64() * 1000.;
        Ok(PreparedScene { scene, words, bands, atlas, district_bytes, encode_ms })
    }
}

// A slot has its own network and plant districts, which may differ from
// the new-game map. Build from the decoded candidate before publishing it.
#[cfg(windows)]
pub(crate) struct RestoredMap(PreparedScene, crate::transport_scene::TransportScene);

#[cfg(windows)]
impl ColdBuild {
    pub(crate) fn restore(self, world: &wwo_map_lab::formal_bootstrap::InitialWorld,
        progress: std::sync::Weak<std::sync::atomic::AtomicU32>,
    ) -> io::Result<Box<RestoredMap>> {
        let report = |value| {
            let target = progress.upgrade().ok_or_else(||
                io::Error::new(io::ErrorKind::Interrupted, "已取消读档"))?;
            target.store(value, Ordering::Relaxed);
            Ok(())
        };
        report(12)?;
        let _span = wwo_map_lab::runtime_perf::span("restore.map");
        let mut scene = crate::transport_scene::TransportScene::new(world.transport())?;
        let prepared = self.run(world.transport(), &world.district_plant_counts(), &mut scene, &report)?;
        report(96)?;
        Ok(Box::new(RestoredMap(prepared, scene)))
    }
}

#[cfg(windows)]
impl RestoredMap {
    pub(crate) fn install(self: Box<Self>, renderer: &mut Renderer) -> crate::transport_scene::TransportScene {
        let Self(prepared, transport) = *self;
        renderer.install_cold_scene(prepared, false);
        transport
    }
}

#[cfg(windows)]
pub(crate) struct CityJob {
    percent: Arc<std::sync::atomic::AtomicU32>,
    worker: std::thread::JoinHandle<io::Result<Box<(PreparedScene, crate::transport_scene::TransportScene)>>>,
}

#[cfg(windows)]
impl CityJob {
    pub(crate) fn start(renderer: &Renderer, mut map: Box<crate::native_start::OpeningMap>,
        places: &[crate::world::Place], base: &Page, tile: &Tile,
        legacy: Option<&landmarks::Landmarks>, elevation: Option<&crate::terrain::SharedElevation>,
    ) -> io::Result<Self> {
        let build = renderer.cold_build(places, base, tile, legacy, elevation)
            .ok_or_else(|| io::Error::other("无法准备开局城市场景，缺少 QWG 水陆边界"))?;
        let percent = Arc::new(std::sync::atomic::AtomicU32::new(15));
        let progress = Arc::downgrade(&percent);
        let worker = std::thread::Builder::new().name("opening-cities".into()).spawn(move || {
            let report = |value| {
                // Dropping the stage cancels at the next batch. No partial
                // scene or atlas is installed on error or cancellation.
                let target = progress.upgrade().ok_or_else(||
                    io::Error::new(io::ErrorKind::Interrupted, "已取消开局城市场景构建"))?;
                target.store(value, Ordering::Relaxed);
                Ok(())
            };
            let prepared = build.run(&map.network, &map.districts, &mut map.scene, &report)?;
            Ok(Box::new((prepared, map.scene)))
        })?;
        Ok(Self { percent, worker })
    }

    pub(crate) fn percent(&self) -> u32 { self.percent.load(Ordering::Relaxed) }
    pub(crate) fn finished(&self) -> bool { self.worker.is_finished() }

    pub(crate) fn install(self, renderer: &mut Renderer) -> io::Result<crate::transport_scene::TransportScene> {
        let (prepared, transport) = *self.worker.join()
            .map_err(|_| io::Error::other("开局城市场景构建中断"))??;
        renderer.install_cold_scene(prepared, false);
        Ok(transport)
    }
}
