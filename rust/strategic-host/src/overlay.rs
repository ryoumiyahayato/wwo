use crate::compact::Vertex;
use serde::Deserialize;
use std::{collections::HashMap, fs::File, io, path::Path};
use wwo_map_lab::diagnostics::{Diagnostic, DiagnosticReport};

#[derive(Deserialize)]
pub struct Atlas(HashMap<String, [f32; 3]>);

impl Atlas {
    pub fn open(path: &Path) -> io::Result<Self> {
        let read = || -> io::Result<Self> {
            Ok(serde_json::from_reader(File::open(path)?)?)
        };
        let atlas = read().map_err(|error| Diagnostic::error(
            "ui.type_atlas.read", "ui.map_text", "asset-load", "地图文字图集无法加载", error,
        ).with_path(path).with_expected("type.json 字形坐标表".to_owned()).into_io())?;
        let mut report = DiagnosticReport::new("asset-load");
        // Preserve validation of the three published ASCII atlas variants.
        for variant in 0..3 {
            for character in b' '..=b'~' {
                let key = format!("{variant}:{}", char::from(character));
                if !atlas.0.contains_key(&key) {
                    report.push(Diagnostic::error(
                        "ui.type_atlas.missing_glyph", "ui.map_text", "asset-load",
                        "该字号的地图文字会缺失或在绘制时越界", "缺少必需字形",
                    ).with_path(path).with_record(key.clone())
                        .with_dependency(format!("overlay::Atlas::open -> {key}")));
                }
            }
        }
        if report.has_errors() { return Err(report.into_io()); }
        Ok(atlas)
    }
}

#[derive(Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    /// Append a bounded overlay without changing its projected geometry.
    pub fn append(&mut self, other: &Self) {
        let end = self.vertices.len().checked_add(other.vertices.len())
            .expect("overlay vertex count overflow");
        assert!(end <= u32::MAX as usize, "overlay index capacity exceeded");
        let offset = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|index| offset + index));
    }

    pub fn image(&mut self,[x,y,w,h]:[f32;4],[u,v,a,b]:[f32;4],color:[u8;4]) {
        self.image_quad([[x,y],[x+w,y],[x+w,y+h],[x,y+h]],[u,v,a,b],color);
    }
    pub(crate) fn image_quad(&mut self, points: [[f32; 2]; 4], [u,v,a,b]: [f32; 4], color: [u8; 4]) {
        self.polygon(&points, [[u,v],[a,v],[a,b],[u,b]], color);
    }
    pub fn shape(&mut self, points:&[[f32;2]], color:[u8;4]) {
        let start=self.vertices.len() as u32;
        self.vertices.extend(points.iter().map(|&position|Vertex{position,color,uv:[0.;2]}));
        for i in 2..points.len() as u32 {
            self.indices.extend([start,start+i-1,start+i]);
        }
    }
    fn polygon(&mut self, points: &[[f32; 2]], uv: [[f32; 2]; 4], color: [u8; 4]) {
        let start = self.vertices.len() as u32;
        self.vertices.extend(points.iter().zip(uv).map(|(&position, uv)| Vertex { position, color, uv }));
        for i in 2..points.len() as u32 {
            self.indices.extend([start, start + i - 1, start + i]);
        }
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [u8; 4]) {
        self.polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], [[0.; 2]; 4], color);
    }

    pub fn line(&mut self, [x,y]:[f32;2], [a,b]:[f32;2], width:f32, color:[u8;4]) {
        let [dx,dy]=[a-x,b-y];
        let length=dx.hypot(dy);
        if length<0.02 {return;}
        let [u,v]=[-dy*width/(2.*length),dx*width/(2.*length)];
        self.polygon(&[[x+u,y+v],[a+u,b+v],[a-u,b-v],[x-u,y-v]],[[0.;2];4],color);
    }

    fn flag_rect([x,y,w,h]:[f32;4])->[f32;4] {
        let height=h.max(0.).min(w.max(0.)*0.5);
        let width=2.*height;
        [x+(w-width)*0.5,y+(h-height)*0.5,width,height]
    }
    pub fn flag(&mut self, area: [f32; 4], slot: u8) {
        self.flag_wave(area, slot, 0., 255.);
    }
    // One quad for both paths. The flag shader owns the continuous phase;
    // red carries the motion envelope, alpha remains the cross-fade.
    pub fn flag_wave(&mut self, area: [f32; 4], slot: u8, motion: f32, opacity: f32) {
        let [x,y,w,h]=Self::flag_rect(area);
        let center=[f32::from(slot%16)+0.5,f32::from(slot/16)+0.5];
        let [l,t]=center.map(|c|(c-0.495)/16.);
        let [r,b]=center.map(|c|(c+0.495)/16.);
        self.polygon(&[[x,y],[x+w,y],[x+w,y+h],[x,y+h]],[[l,t],[r,t],[r,b],[l,b]],
            [(motion.clamp(0.,1.) * 255.).round() as u8, 255, 255, opacity as u8]);
    }
}

#[cfg(test)]
mod flag_geometry_tests {
    use super::*;
    #[test]
    fn flag_static_and_wave_use_exact_atlas_aspect_without_changing_uv_orientation() {
        let rect=[14.,22.,88.,44.];
        let mut still=Mesh::default();
        still.flag(rect,21);
        assert_eq!(still.vertices[0].position,[14.,22.]);
        assert_eq!(still.vertices[2].position,[102.,66.]);
        assert_eq!(still.vertices[0].color[0], 0);
        for motion in [0.,0.5,1.] {
            let mut moving=Mesh::default();
            moving.flag_wave(rect,21,motion,170.);
            assert_eq!((moving.vertices.len(), moving.indices.len()), (4, 6));
            assert_eq!(moving.vertices[0].color, [(motion * 255.).round() as u8, 255, 255, 170]);
            for strip in moving.vertices.chunks_exact(4) {
                assert!((strip[3].position[1]-strip[0].position[1]-44.).abs()<0.0001);
                assert!((strip[2].position[1]-strip[1].position[1]-44.).abs()<0.0001);
                assert!(strip[0].uv[0]<strip[1].uv[0] && strip[0].uv[1]<strip[3].uv[1]);
            }
            assert_eq!(moving.vertices[0].position,still.vertices[0].position);
            assert_eq!(moving.vertices.last().unwrap().uv[1],still.vertices[2].uv[1]);
        }
    }

    #[test]
    fn hud_flag_shader_validates() {
        let shader = wgpu::naga::front::wgsl::parse_str(include_str!("hud.wgsl")).unwrap();
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all()).validate(&shader).unwrap();
    }

    #[test]
    #[ignore = "requires a wgpu compute adapter"]
    fn land_flag_projection_keeps_aspect_across_dateline_and_zoom() {
        // Execute the map's own WGSL helpers on the device, without a camera or a world.
        let globe = include_str!("globe.wgsl");
        let helpers = &globe[globe.find("fn flag_plane(").unwrap()..globe.find("fn fixed_flag(").unwrap()];
        let source = [helpers, r#"
            @group(0) @binding(0) var<storage,read_write> out_uv: array<vec4f,3>;
            @compute @workgroup_size(1) fn check_flag() {
                let bounds=vec4f(170.,58.,-170.,62.);
                let center=vec2f(180.,60.);
                let a=flag_plane(bounds,center,vec2f(-178.,59.),400.,2.);
                let b=flag_plane(bounds,center,vec2f(182.,59.),3200.,2.);
                out_uv[0]=vec4f(flag_uv_from_plane(a.xy,2.),flag_uv_from_plane(b.xy,2.));
                let thin=flag_plane(vec4f(-1.,-30.,1.,30.),vec2f(0.),vec2f(.5,-.5),800.,2.);
                out_uv[1]=vec4f(thin.xy,a.z/b.z,flag_visibility(120.,300.,vec2f(1280.,720.)));
                out_uv[2]=vec4f(flag_visibility(120.,500.,vec2f(1280.,720.)),
                    flag_visibility(120.,700.,vec2f(1280.,720.)),
                    flag_visibility(120.,900.,vec2f(1280.,720.)),
                    flag_visibility(1600.,900.,vec2f(1280.,720.)));
            }
        "#].concat();
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default(), None)).unwrap();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None, source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None, layout: None, module: &module, entry_point: Some("check_flag"),
            compilation_options: Default::default(), cache: None,
        });
        let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: 48, usage, mapped_at_creation: false,
        });
        let output = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let read = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: output.as_entire_binding() }],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &read, 0, 48);
        let submission = queue.submit([encoder.finish()]);
        let slice = read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |result| result.unwrap());
        let _ = device.poll(wgpu::Maintain::WaitForSubmissionIndex(submission));
        let bytes = slice.get_mapped_range();
        let values: &[f32] = bytemuck::cast_slice(&bytes);
        let expected = [0.6, 0.7, 0.6, 0.7, 1./3., 1./3., 8., 0., 0.5, 1., 1., 0.35];
        for (&actual, target) in values.iter().zip(expected) {
            assert!((actual - target).abs() < 0.0001, "{values:?}");
        }
    }
}
