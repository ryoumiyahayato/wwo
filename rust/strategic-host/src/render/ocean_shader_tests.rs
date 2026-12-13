use super::*;

// Invoke the actual lighting functions on a 64x64 synthetic shore, not a
// second Rust implementation. No window, full map textures or screenshots.
const PROBE: &str = r#"
@group(0) @binding(9) var<storage,read_write> readings: array<vec4f>;
@compute @workgroup_size(8,8)
fn wave_probe(@builtin(global_invocation_id) id:vec3u) {
    let pixel = vec2f(id.xy) + .5;
    let xy = (pixel-view.chart_origin.xy)*view.viewport.z*vec2f(1.,-1./view.chart_origin.z);
    let world = chart_normal(xy,length(xy),view.viewport.w);
    let ll = degrees(vec2f(atan2(world.x,world.z),atan2(world.y,length(world.xz))));
    let shore = pixel_shore(vec2i(id.xy),vec2i(64),screen_water(pixel));
    let color = natural_water_color(vec3f(.18,.37,.43),ll,world,pixel,0.,shore.wet,
                                    view.viewport.z*EARTH,shore);
    let chart = chart_ocean(ll,world,vec3f(0.,0.,1.));
    readings[id.y*64u+id.x] = vec4f(theme_grade_color(color,world,shore.wet),chart.g);
}
"#;

#[test]
#[ignore = "requires a compute adapter; WWO_OCEAN_PNG optionally supplies the release material"]
fn ocean_closeup_keeps_visible_phase_locked_waves_and_dry_banks() {
    use wgpu::BufferUsages as Usage;
    const N: usize = 64 * 64;
    const BYTES: u64 = (N * 16) as u64;
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
    let art = match std::env::var_os("WWO_OCEAN_PNG") {
        Some(path) => crate::decode_rgba(File::open(path).unwrap()).unwrap(),
        None => Raster {
            size: [1, 1],
            pixels: vec![71, 128, 128, 186],
        },
    };
    println!("adapter={:?}, ocean={:?}", adapter.get_info(), art.size);
    let texture = material_texture(&device, &queue, art);
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let samples: Vec<u32> = (0..N).map(|i| if i % 64 < 8 { 1 } else { 2 }).collect();
    let pixels = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&samples),
        usage: Usage::STORAGE,
    });
    let uniform = buffer(&device, std::mem::size_of::<View>());
    let storage = |usage| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: BYTES,
            usage,
            mapped_at_creation: false,
        })
    };
    let out = storage(Usage::STORAGE | Usage::COPY_SRC);
    let read = storage(Usage::COPY_DST | Usage::MAP_READ);
    let compile = |globe: &str| {
        let module = map_shader(
            &device,
            globe,
            &format!("{}\n{PROBE}", include_str!("../landscape.wgsl")),
        );
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            module: &module,
            layout: None,
            entry_point: Some("wave_probe"),
            compilation_options: Default::default(),
            cache: None,
        });
        let group =
            |i, entries: &[wgpu::BindGroupEntry<'_>]| bind(&device, &pipeline.get_bind_group_layout(i), entries);
        let groups = [
            group(
                0,
                &[
                    buf_resource(0, &uniform),
                    sampler_resource(2, &sampler),
                    tex_resource(8, &texture),
                    buf_resource(9, &out),
                ],
            ),
            group(1, &[]),
            group(2, &[]),
            group(3, &[sampler_resource(1, &sampler), buf_resource(4, &pixels)]),
        ];
        (pipeline, groups)
    };
    let shader = compile(include_str!("../globe.wgsl"));
    // Optional A/B against a separately checked-out baseline, with identical
    // device, atlas, mip chain, viewpoints and phase.
    let baseline = std::env::var_os("WWO_OCEAN_REFERENCE").map(|path| compile(&std::fs::read_to_string(path).unwrap()));
    let probe = |(pipeline, groups): &(wgpu::ComputePipeline, [wgpu::BindGroup; 4]), view: &View| -> Vec<[f32; 4]> {
        queue.write_buffer(&uniform, 0, bytemuck::bytes_of(view));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(pipeline);
            for (i, group) in groups.iter().enumerate() {
                pass.set_bind_group(i as u32, group, &[]);
            }
            pass.dispatch_workgroups(8, 8, 1);
        }
        encoder.copy_buffer_to_buffer(&out, 0, &read, 0, BYTES);
        let submitted = queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        let _ = device.poll(wgpu::Maintain::WaitForSubmissionIndex(submitted));
        let values = bytemuck::cast_slice::<u8, [f32; 4]>(&read.slice(..).get_mapped_range()).to_vec();
        read.unmap();
        assert!(values.iter().flatten().all(|v| (0.0..=1.).contains(v)));
        values
    };

    // x >= 40 is open sea even at the outer 32 px fetch radius.
    let sigma = |values: &[[f32; 4]], channel: usize| {
        let sea = values
            .chunks_exact(64)
            .flat_map(|r| &r[40..])
            .map(|p| p[channel] * 255.);
        let n = (64 * 24) as f32;
        let mean = sea.clone().sum::<f32>() / n;
        (sea.map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt()
    };
    for (theme, oblique) in [(0., false), (0., true), (1., false), (1., true)] {
        let mut camera = Camera::new([64, 64]);
        camera.local_models = true;
        camera.oblique = oblique;
        for mpp in [crate::camera::MIN_MPP, 42., 62.5, 125., 1250.] {
            camera.focus_at([180., -18.], mpp, [0., 0.], [64, 64]);
            let mut view = View::new(&camera, [64, 64]);
            view.settings[3] = theme;
            view.set_water_phase(17.);
            let samples = probe(&shader, &view);
            let spread = sigma(&samples, 1);
            println!("theme={theme} oblique={oblique} mpp={mpp} green_sigma_255={spread:.3}");
            if mpp >= 62.5 {
                assert!(
                    samples.iter().all(|p| (p[3] - 0.20).abs() < 0.00001),
                    "regional ink changed"
                );
            }
            if let Some(old) = &baseline {
                let before = probe(old, &view);
                let delta = samples
                    .iter()
                    .zip(&before)
                    .flat_map(|(a, b)| (0..3).map(move |c| (a[c] - b[c]).abs()))
                    .fold(0f32, f32::max);
                println!("  baseline={:.3} max_rgb_delta={delta:.7}", sigma(&before, 1));
                if mpp >= 62.5 {
                    assert!(delta < 0.00001);
                }
                if mpp == crate::camera::MIN_MPP {
                    assert!(spread > sigma(&before, 1));
                }
            }
            if mpp == crate::camera::MIN_MPP {
                assert!(spread > 1. && sigma(&samples, 3) > 1., "flat near water");
                view.water_clock += 20;
                assert_eq!(samples, probe(&shader, &view), "residency clock must not advance waves");
                view.set_water_phase(18.);
                let moving = probe(&shader, &view);
                assert!((40..64).any(|i| samples[i][1] != moving[i][1]), "frozen open sea");
                for (a, b) in samples.chunks_exact(64).zip(moving.chunks_exact(64)) {
                    for i in 0..7 {
                        assert_eq!(a[i][..3], b[i][..3], "dry bank");
                    }
                }
                assert!(
                    (0..64).any(|y| samples[y * 64 + 8][1] != moving[y * 64 + 8][1]),
                    "flat wet edge"
                );
            }
        }
    }
}
