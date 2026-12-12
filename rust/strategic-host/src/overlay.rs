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
        let [x,y,w,h]=Self::flag_rect(area);
        let center=[f32::from(slot%16)+0.5,f32::from(slot/16)+0.5];
        let [l,t]=center.map(|c|(c-0.495)/16.);
        let [r,b]=center.map(|c|(c+0.495)/16.);
        self.polygon(&[[x,y],[x+w,y],[x+w,y+h],[x,y+h]],[[l,t],[r,t],[r,b],[l,b]],[255;4]);
    }
    pub fn flag_wave(&mut self, area: [f32; 4], slot: u8, seconds: f32, opacity: f32) {
        let [x,y,w,h]=Self::flag_rect(area);
        let center = [f32::from(slot % 16) + 0.5, f32::from(slot / 16) + 0.5];
        let [u, v] = center.map(|c| (c - 0.495) / 16.);
        let [r, b] = center.map(|c| (c + 0.495) / 16.);
        // Move interior cloth strips only; the two endpoints and 2:1 silhouette stay fixed.
        let wave=|p:f32| if seconds==0. {0.} else {(seconds*2.4-p*5.4).sin()*p*(1.-p)*0.08};
        for strip in 0..8 {
            let a = strip as f32 / 8.;
            let d = (strip + 1) as f32 / 8.;
            let [left,right]=[x+w*(a+wave(a)),x+w*(d+wave(d))];
            let [ul, ur] = [u + (r - u) * a, u + (r - u) * d];
            self.polygon(&[[left,y],[right,y],[right,y+h],[left,y+h]],
                [[ul, v], [ur, v], [ur, b], [ul, b]], [255, 255, 255, opacity as u8]);
        }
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
        for time in [0.,1.] {
            let mut moving=Mesh::default();
            moving.flag_wave(rect,21,time,255.);
            for strip in moving.vertices.chunks_exact(4) {
                assert!((strip[3].position[1]-strip[0].position[1]-44.).abs()<0.0001);
                assert!((strip[2].position[1]-strip[1].position[1]-44.).abs()<0.0001);
                assert!(strip[0].uv[0]<strip[1].uv[0] && strip[0].uv[1]<strip[3].uv[1]);
            }
            assert_eq!(moving.vertices[0].position,still.vertices[0].position);
            assert_eq!(moving.vertices.last().unwrap().uv[1],still.vertices[2].uv[1]);
        }
    }
}
