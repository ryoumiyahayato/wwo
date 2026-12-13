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
    // optional coastal diagnostics
}
"#;

#[test]
#[ignore = "requires a compute adapter; WWO_OCEAN_PNG optionally supplies the release material"]
fn ocean_closeup_keeps_visible_phase_locked_waves_and_dry_banks() {
    run_ocean_probe(false);
}

#[test]
#[ignore = "requires a compute adapter; set WWO_COAST_REFERENCE to the 606e8d7d globe shader for A/B"]
fn coastal_shoals_roll_freeze_and_fade_over_marine_pixels_only() {
    run_ocean_probe(true);
}

fn run_ocean_probe(coastal: bool) {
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
    let coast_x = if coastal { 16 } else { 8 };
    let samples: Vec<u32> = (0..N).map(|i| if i % 64 < coast_x { 1 } else { 2 }).collect();
    let pixels = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(&samples),
        usage: Usage::STORAGE | Usage::COPY_DST,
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
    let compile = |globe: &str, probe_code: &str| {
        let module = map_shader(
            &device,
            globe,
            &format!("{}\n{probe_code}", include_str!("../landscape.wgsl")),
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
    let shader = compile(include_str!("../globe.wgsl"), PROBE);
    // Optional A/B against a separately checked-out baseline, with identical
    // device, atlas, mip chain, viewpoints and phase.
    let reference = if coastal {
        "WWO_COAST_REFERENCE"
    } else {
        "WWO_OCEAN_REFERENCE"
    };
    let baseline = std::env::var_os(reference).map(|path| compile(&std::fs::read_to_string(path).unwrap(), PROBE));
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

    if coastal {
        // These taps are test-only. The colour probe above remains identical for
        // both shaders, including the unmodified 606e8d7d comparison source.
        let diagnostic = PROBE.replace(
            "// optional coastal diagnostics",
            r#"
    let profile=coastal_profile(world,pixel,shore,sample_water_metrics(pixel,shore),view.viewport.z*EARTH);
    let ink=chart_coastal_water(ll,world,vec3f(0.,0.,1.),pixel,shore);
    readings[id.y*64u+id.x]=vec4f(profile,ink.g,abs(ink.g-chart.g));
"#,
        );
        let masks = compile(include_str!("../globe.wgsl"), &diagnostic);
        // Central rows exclude the finite image edge when measuring the shelf.
        let band_mean = |v: &[[f32; 4]], left: usize, right: usize, channel: usize| {
            v.chunks_exact(64)
                .skip(16)
                .take(32)
                .flat_map(|r| &r[left..right])
                .map(|p| p[channel])
                .sum::<f32>()
                / (32 * (right - left)) as f32
        };
        for (theme, oblique) in [(0., false), (0., true), (1., false), (1., true)] {
            let mut camera = Camera::new([64, 64]);
            camera.local_models = true;
            camera.oblique = oblique;
            for mpp in [25., crate::camera::MIN_MPP, 62.5, 125., 150., 820., 1250.] {
                camera.focus_at([180., -18.], mpp, [0., 0.], [64, 64]);
                let mut view = View::new(&camera, [64, 64]);
                // Also exercise the requested exact 25 m/px input: the game
                // clamps to 25.5. Change only this offscreen test uniform.
                view.viewport[2] = (mpp / EARTH) as f32;
                view.settings[3] = theme;
                view.set_water_phase(10.);
                let rgb = probe(&shader, &view);
                let profile = probe(&masks, &view);
                let g = band_mean(&rgb, 16, 20, 1) * 255.;
                let foam = band_mean(&profile, 16, 20, 1);
                let shelf = band_mean(&profile, 16, 20, 0);
                let outer = band_mean(&profile, 28, 32, 0);
                let chart = band_mean(&profile, 16, 20, 3) * 255.;
                println!("coast theme={theme} oblique={oblique} mpp={mpp} mean_g255={g:.3} shelf={shelf:.4} foam={foam:.4} chart_dg255={chart:.3}");
                assert_eq!(outer, 0.);
                assert!(profile.chunks_exact(64).all(|row| row[..16]
                    .iter()
                    .chain(&row[32..])
                    .all(|p| p[0] == 0. && p[1] == 0. && p[3] == 0.)));
                if mpp <= 25.5 {
                    assert!(foam > 0.12 && shelf > 0.75 && chart > 15.);
                    assert!(g > band_mean(&rgb, 48, 64, 1) * 255. + 18.);
                    // No jump at the 4 px ring. The shelf has a real falloff,
                    // not the same colour on all pixels inside a radius.
                    for row in profile.chunks_exact(64).skip(16).take(32) {
                        for pair in row[17..28].windows(2) {
                            let drop = pair[0][0] - pair[1][0];
                            assert!(drop > 0. && drop < 0.17, "shelf drop {drop}");
                        }
                    }
                } else if mpp == 125. {
                    assert!(shelf > 0.20 && foam < 0.055 && chart > 3.);
                }
                if mpp >= 150. {
                    assert!(profile.iter().all(|p| p[1] == 0.));
                }
                if mpp >= 820. {
                    assert!(profile.iter().all(|p| p[0] == 0. && p[3] == 0.));
                }
                if let Some(old) = &baseline {
                    let before = probe(old, &view);
                    let g0 = band_mean(&before, 16, 20, 1) * 255.;
                    let unchanged = rgb
                        .iter()
                        .zip(&before)
                        .enumerate()
                        .filter(|(i, _)| mpp >= 820. || !(16..28).contains(&(i % 64)))
                        .flat_map(|(_, (a, b))| (0..3).map(move |k| (a[k] - b[k]).abs()))
                        .fold(0f32, f32::max);
                    println!(
                        "  baseline_g255={g0:.3} dg255={:.3} protected_max_rgb_delta={unchanged:.7}",
                        g - g0
                    );
                    println!(
                        "  mean_rgb255={:.2},{g0:.2},{:.2} -> {:.2},{g:.2},{:.2}",
                        band_mean(&before, 16, 20, 0) * 255.,
                        band_mean(&before, 16, 20, 2) * 255.,
                        band_mean(&rgb, 16, 20, 0) * 255.,
                        band_mean(&rgb, 16, 20, 2) * 255.
                    );
                    assert!(unchanged < 1e-5);
                    if mpp <= 25.5 {
                        assert!(g - g0 > 14.);
                    }
                    if mpp == 125. {
                        assert!(g - g0 > 3.);
                    }
                }
                view.water_clock += 20;
                view.projection_axes[0][3] += 60.;
                assert_eq!(profile, probe(&masks, &view), "paused surf");
                assert_eq!(rgb, probe(&shader, &view), "paused water");
                view.set_water_phase(16.25);
                let advancing = probe(&masks, &view);
                let pulse = (foam - band_mean(&advancing, 16, 20, 1)).abs();
                println!("  frozen_delta=0 half_cycle_foam_delta={pulse:.4}");
                if mpp <= 25.5 {
                    assert!(pulse > 0.035);
                }
                if mpp >= 150. {
                    assert_eq!(pulse, 0.);
                }
            }
        }
        // No white rims around lakes, absent QWG neighbours, or pages that
        // have only just arrived and are still handing off their classification.
        let mut camera = Camera::new([64, 64]);
        camera.focus_at([0., 0.], crate::camera::MIN_MPP, [0., 0.], [64, 64]);
        let mut view = View::new(&camera, [64, 64]);
        view.water_clock = 71;
        for (bank, wet) in [(1u32, 3u32), (0, 2), ((71 << 2) | 1, 2), (1, (71 << 2) | 2)] {
            let classes: Vec<u32> = (0..N).map(|i| if i % 64 < 16 { bank } else { wet }).collect();
            queue.write_buffer(&pixels, 0, bytemuck::cast_slice(&classes));
            assert!(probe(&masks, &view)
                .iter()
                .all(|p| p[0] == 0. && p[1] == 0. && p[3] == 0.));
        }
        // Rotate and reverse the synthetic bank. The width in map metres
        // stays constant, so tilting a north-facing beach shortens its run
        // in screen pixels. A diagonal bank must still produce a contiguous ramp.
        let mut shelves = Vec::new();
        for direction in 0..4 {
            let classes: Vec<u32> = (0..N)
                .map(|i| {
                    let (x, y) = (i % 64, i / 64);
                    let land = match direction {
                        0 => x < 16,
                        1 => x >= 48,
                        2 => y < 16,
                        _ => x + y < 48,
                    };
                    if land {
                        1
                    } else {
                        2
                    }
                })
                .collect();
            queue.write_buffer(&pixels, 0, bytemuck::cast_slice(&classes));
            shelves.push(probe(&masks, &view));
        }
        for offset in 0..16 {
            let a = shelves[0][32 * 64 + 16 + offset][0];
            assert_eq!(a, shelves[1][32 * 64 + 47 - offset][0]);
            assert_eq!(a, shelves[2][(16 + offset) * 64 + 32][0]);
        }
        let diagonal = &shelves[3][24 * 64 + 24..24 * 64 + 44];
        assert!(diagonal[0][0] > 0.7 && diagonal[10][0] > 0.12 && diagonal[19][0] == 0.);
        assert!(diagonal[1..].windows(2).all(|p| p[0][0] >= p[1][0]));
        camera.local_models = true;
        camera.oblique = true;
        let tilted = View::new(&camera, [64, 64]);
        let horizontal: Vec<u32> = (0..N).map(|i| if i / 64 < 16 { 1 } else { 2 }).collect();
        queue.write_buffer(&pixels, 0, bytemuck::cast_slice(&horizontal));
        let compressed = probe(&masks, &tilted);
        assert!(compressed[21 * 64 + 32][0] < shelves[2][21 * 64 + 32][0]);
        return;
    }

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
                    // Coastal pixels intentionally differ up to 820 m/px.
                    // They are checked separately against 606e8d7d above.
                    .enumerate()
                    .filter(|(i, _)| mpp >= 820. || !(8..20).contains(&(i % 64)))
                    .flat_map(|(_, (a, b))| (0..3).map(move |c| (a[c] - b[c]).abs()))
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
