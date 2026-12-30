//! Generate only instance transforms from the map's existing resident pages.
//! No mesh, terrain or water reader is attached to this layer.
use super::*;
use wgpu::util::DeviceExt;
use wwo_map_lab::transport::TransportMode;

const KINDS: [&str; 3] = [
    "global_forest_broadleaf",
    "global_forest_conifer",
    "global_forest_tropical",
];
const LIMIT: u64 = 16_384;
const CHUNKS: usize = 4096;
const DRAW: u64 = 20;
const ROW_OFFSET: u64 = (6 * DRAW).next_multiple_of(16);
const BIN: i32 = 4;
const COLS: i32 = 360 * BIN;
const ROWS: i32 = 180 * BIN;

// Quarter-degree bins, including a guard band for the widest grove. Entries
// are lon/lat endpoints, or lon/lat + radius with an out-of-range latitude.
#[derive(Default)]
struct Exclusions(BTreeMap<usize, Vec<[f32; 4]>>);
impl Exclusions {
    fn add(&mut self, a: Geo, mut b: Geo, radius: Option<f64>) {
        b[0] = a[0] + (b[0] - a[0] + 180.).rem_euclid(360.) - 180.;
        let row = radius
            .map_or([a[0], a[1], b[0], b[1]], |r| [a[0], a[1], r, -180.])
            .map(|x| x as f32);
        let pad = (radius.unwrap_or(55.) + 1_200.) / 110_000.;
        let dx = pad
            / (a[1].abs().max(b[1].abs()) + pad)
                .to_radians()
                .cos()
                .max(0.003);
        let bin = |value: f64| (value * f64::from(BIN)).floor() as i32;
        let x0 = bin(180. + a[0].min(b[0]) - dx);
        let x1 = bin(180. + a[0].max(b[0]) + dx);
        let y0 = bin(90. + a[1].min(b[1]) - pad).max(0);
        let y1 = bin(90. + a[1].max(b[1]) + pad).min(ROWS - 1);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.0
                    .entry((y * COLS + x.rem_euclid(COLS)) as usize)
                    .or_default()
                    .push(row);
            }
        }
    }
    fn encode(self) -> Vec<u32> {
        // Two words per 32 bins: presence bits and the first range index.
        // Ordered traversal keeps adjacent range ends shared, including across groups.
        let base = (COLS * ROWS) as usize / 32 * 2;
        let end = base + self.0.len();
        let mut words = vec![0u32; end + 1];
        for (i, (slot, entries)) in self.0.into_iter().enumerate() {
            let group = slot / 32 * 2;
            if words[group] == 0 {
                words[group + 1] = (base + i) as u32;
            }
            words[group] |= 1 << (slot % 32);
            words[base + i] = words.len() as u32;
            words.extend(entries.into_iter().flatten().map(f32::to_bits));
        }
        words[end] = words.len() as u32;
        words
    }
    fn opening(
        network: &TransportNetwork,
        fixed: &[Pose],
        legacy: &[Footprint],
        catalog: &Catalog,
    ) -> io::Result<Self> {
        let mut mask = Self::default();
        let cores: std::collections::BTreeSet<_> = catalog
            .0
            .iter()
            .filter(|&(&name, _)| {
                name == "kyoto"
                    || placement::LANDMARKS.iter().any(|&(_, key)| key == name)
                    || name.ends_with("_core_civic")
                    || name.ends_with("_regional_core")
                    || name.ends_with("_civic_square")
                    || name.ends_with("_rural_hub")
            })
            .map(|(_, (a, _))| a.id)
            .collect();
        for pose in fixed {
            let extent = pose.asset.extent() * pose.scale;
            let core = if cores.contains(&pose.asset.id) {
                480.
            } else {
                0.
            };
            let p = camera::geographic(pose.up.to_array());
            mask.add(p, p, Some(extent.x.hypot(extent.z).max(core) + 25.));
        }
        for site in legacy {
            mask.add(site.point, site.point, Some(site.radius + 25.));
        }
        let map = network.map_geometry()?;
        for edge in network
            .segments()
            .filter(|e| matches!(e.mode, TransportMode::Road | TransportMode::Rail))
        {
            if let Some(track) = map.tracks.get(&edge.id) {
                for part in &track.parts {
                    for pair in part.windows(2) {
                        mask.add(pair[0], pair[1], None);
                    }
                }
            } else if edge.mode == TransportMode::Road && edge.prototype_only {
                // Same mapped straight links as TransportScene's road overlay.
                if let (Some(a), Some(b)) = (
                    network.node_coordinates(&edge.from),
                    network.node_coordinates(&edge.to),
                ) {
                    mask.add(a, b, None);
                }
            }
        }
        Ok(mask)
    }
}

pub(crate) struct Forest {
    assets: [GpuMeshId; 3],
    select: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    chunks: wgpu::Buffer,
    draws: wgpu::Buffer,
    previous: Option<(Camera, [u32; 2], u32, u64, f32)>,
    requested: Vec<[u32; 4]>,
    dirty: bool,
}
impl Forest {
    pub(super) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        layouts: [&wgpu::BindGroupLayout; 3],
        meshes: &ColdMeshes,
        catalog: &Catalog,
        network: &TransportNetwork,
        fixed: &[Pose],
        legacy: &[Footprint],
    ) -> io::Result<Self> {
        use wgpu::BufferUsages as U;
        let [a, b, c] = KINDS.map(|key| catalog.get(key));
        let assets = [a?.id, b?.id, c?.id];
        let mut commands = [[0u32; 5]; 6];
        for (i, id) in assets.iter().enumerate() {
            commands[i][0] = meshes.mesh(*id).unwrap().index_count;
            commands[i + 3][0] = 6; // non-indexed ground shadow
        }
        let initial = |label, contents: &[u32], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytemuck::cast_slice(contents),
                usage,
            })
        };
        // Two storage bindings remain after QWG and road data on downlevel
        // devices. Prefix the matrix buffer with commands, and the read-only
        // exclusion index with the changing list of visible chunks.
        let capacity = 3 * LIMIT;
        let mut output =
            vec![0u32; (ROW_OFFSET + capacity * size_of::<Upright>() as u64) as usize / 4];
        output[..30].copy_from_slice(commands.as_flattened());
        let draws = initial(
            "Forest commands and instances",
            &output,
            U::INDIRECT | U::VERTEX | U::COPY_DST | U::COPY_SRC | U::STORAGE,
        );
        let mut input = vec![0u32; CHUNKS * 4];
        input.extend(Exclusions::opening(network, fixed, legacy, catalog)?.encode());
        let chunks = initial(
            "Forest chunks and clearances",
            &input,
            U::STORAGE | U::COPY_DST,
        );
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Forest compute buffers"),
            entries: &[9, 10].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                count: None,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage {
                        read_only: binding == 9,
                    },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            }),
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Forest compute"),
            layout: &layout,
            entries: &[(9, &chunks), (10, &draws)].map(|(binding, buf)| wgpu::BindGroupEntry {
                binding,
                resource: buf.as_entire_binding(),
            }),
        });
        let pipeline = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Forest selection"),
            bind_group_layouts: &[layouts[0], &layout, layouts[1], layouts[2]],
            push_constant_ranges: &[],
        });
        let compute = |name| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline),
                module: shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        Ok(Self {
            assets,
            select: compute("forest_select"),
            finish: compute("forest_finish"),
            group,
            chunks,
            draws,
            previous: None,
            requested: Vec::new(),
            dirty: false,
        })
    }
    pub(crate) fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        camera: &Camera,
        size: [u32; 2],
        enabled: bool,
        terrain: u32,
        water: u64,
        month: f32,
    ) {
        // Match the end of forest_select's fade, beyond the 20 km ruler.
        if !enabled || camera.mpp >= 300. {
            self.previous = None;
            self.requested.clear();
            self.dirty = false;
            return;
        }
        if let Some((old, viewport, t, w, date)) = &self.previous {
            if old == camera && *viewport == size && *t == terrain && *w == water && *date == month
            {
                return;
            }
        }
        self.requested.clear();
        crate::landscape::visible_chunks(camera, size, &mut self.requested, 64);
        self.requested.truncate(CHUNKS);
        self.previous = Some((camera.clone(), size, terrain, water, month));
        self.dirty = self.visible();
        if self.dirty {
            queue.write_buffer(&self.chunks, 0, bytemuck::cast_slice(&self.requested));
        }
    }
    pub(crate) fn visible(&self) -> bool {
        !self.requested.is_empty()
    }
    pub(crate) fn warm_compute(&self, encoder: &mut wgpu::CommandEncoder, groups: [&wgpu::BindGroup; 3]) {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        for (i, group) in [groups[0], &self.group, groups[1], groups[2]].into_iter().enumerate() {
            pass.set_bind_group(i as u32, group, &[]);
        }
        for pipeline in [&self.select, &self.finish] {
            pass.set_pipeline(pipeline);
            pass.dispatch_workgroups(1, 1, 1);
        }
    }

    pub(crate) fn compute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        groups: [&wgpu::BindGroup; 3],
    ) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        for i in 0..3 {
            encoder.clear_buffer(&self.draws, i * DRAW + 4, Some(4));
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("Forest cull and LOD"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.select);
        for (i, g) in [groups[0], &self.group, groups[1], groups[2]]
            .into_iter()
            .enumerate()
        {
            pass.set_bind_group(i as u32, g, &[]);
        }
        pass.dispatch_workgroups(4, 4, self.requested.len() as u32);
        pass.set_pipeline(&self.finish);
        pass.dispatch_workgroups(1, 1, 1);
    }
    pub(super) fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        meshes: &ColdMeshes,
        shadow: &wgpu::RenderPipeline,
        solid: &wgpu::RenderPipeline,
        marked: Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)>,
    ) {
        if !self.visible() {
            return;
        }
        let bytes = LIMIT * size_of::<Upright>() as u64;
        pass.set_pipeline(shadow);
        for i in 0..3 {
            pass.set_vertex_buffer(
                0,
                self.draws
                    .slice(ROW_OFFSET + i * bytes..ROW_OFFSET + (i + 1) * bytes),
            );
            pass.draw_indirect(&self.draws, (3 + i) * DRAW);
        }
        if let Some((pipeline, mask)) = marked {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, mask, &[]);
        } else {
            pass.set_pipeline(solid);
        }
        for (i, id) in self.assets.iter().enumerate() {
            let mesh = meshes.mesh(*id).unwrap();
            let start = ROW_OFFSET + i as u64 * bytes;
            pass.set_vertex_buffer(0, mesh.vertices.slice(mesh.vertex_range.clone()));
            pass.set_vertex_buffer(1, self.draws.slice(start..start + bytes));
            pass.set_index_buffer(mesh.indices.slice(mesh.index_range.clone()), ColdMeshes::INDEX_FORMAT);
            pass.draw_indexed_indirect(&self.draws, i as u64 * DRAW);
        }
    }
    pub(super) fn input_bytes(&self) -> u64 {
        self.chunks.size()
    }
    pub(crate) fn commands(&self) -> &wgpu::Buffer {
        &self.draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forest_compute_is_valid_with_the_map_materials() {
        let source = concat!(
            include_str!("../globe.wgsl"),
            "\n",
            include_str!("../landscape.wgsl"),
            "\n",
            include_str!("../city_material.wgsl"),
            "\n",
            include_str!("forests.wgsl"),"\n",include_str!("../relief.wgsl")
        );
        let module = wgpu::naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
    }

    #[test]
    fn forest_mask_wraps_city_buffers_and_short_roads_across_dateline() {
        let mut mask = Exclusions::default();
        mask.add([179.999, 0.], [179.999, 0.], Some(500.));
        mask.add([179.98, 0.], [-179.98, 0.], None);
        let words = mask.encode();
        let row = (ROWS / 2 * COLS) as usize;
        let span = |col: usize| {
            let group = (row + col) / 32 * 2;
            let bit = 1 << ((row + col) % 32);
            if words[group] & bit == 0 { return 0; }
            let i = (words[group + 1] + (words[group] & (bit - 1)).count_ones()) as usize;
            words[i + 1] - words[i]
        };
        assert_eq!(span(0), 8);
        assert_eq!(span(COLS as usize - 1), 8);
        assert_eq!(span(COLS as usize / 2), 0);
        let ranges = (ROWS * COLS) as usize / 32 * 2;
        assert_eq!(words[words[ranges] as usize - 1] as usize, words.len());
    }

    #[test]
    fn forest_chunks_wrap_and_cover_close_to_midrange_views() {
        let size = [1280, 720];
        let mut camera = Camera::new(size);
        camera.axes = camera::frame([179.99, 53.]);
        for mpp in [25.5, 62.5, 125., 249.] {
            camera.mpp = mpp;
            let mut chunks = vec![];
            crate::landscape::visible_chunks(&camera, size, &mut chunks, 64);
            assert!(chunks.len() < CHUNKS);
            assert!(chunks.iter().any(|c| c[0] == 0));
            assert!(chunks.iter().any(|c| c[0] + 64 == c[2]));
        }
    }
}
