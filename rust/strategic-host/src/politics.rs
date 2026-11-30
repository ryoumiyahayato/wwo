mod historical;
pub(crate) use historical::restore_opening_politics;
use crate::{compact::Raster, ui::active, world::{World, POLITICAL_OPENING_DATE}};
use bytemuck::{Pod, Zeroable};
use serde::Deserialize;
use std::{fs::File, io::{self, Read}, path::Path};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct FlagUniform {
    bounds: [f32; 4],
    transform: [f32; 4],
    rotation: [f32; 4],
}

#[derive(Deserialize)]
pub struct PoliticalVisual {
    pub id: String,
    pub color: String,
    pub flag: u8,
    #[serde(default, deserialize_with = "deserialize_visual")]
    pub(crate) visual: String,
    #[serde(default)]
    pub bounds: [f64; 4],
    #[serde(default)]
    scale: [f32; 2],
    #[serde(default)]
    offset: [f32; 2],
    #[serde(default)]
    rotation: f32,
    #[serde(default)]
    valid_from: String,
    #[serde(default)]
    valid_to: String,
}
fn deserialize_visual<'de, D: serde::Deserializer<'de>>(de: D) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(de)?.unwrap_or_default())
}
#[derive(Deserialize)]
pub struct PoliticalVisuals {
    #[serde(default)]
    map_release: String,
    polities: Vec<PoliticalVisual>,
    #[serde(default)]
    sources: std::collections::BTreeMap<String, historical::Source>,
    #[serde(skip)]
    historical_cells: Vec<(u8, Option<&'static [u8]>)>,
}

impl PoliticalVisuals {
    pub fn open(root: &Path, world: &World) -> io::Result<Self> {
        let mut result: Self = serde_json::from_reader(File::open(root.join("political-flags.json"))?)?;
        if !world.map_release.is_empty() && result.map_release != world.map_release {
            return Err(io::Error::other(format!(
                "领土旗纹资源版本不匹配。需要 {}，实际为 {:?}",
                world.map_release, result.map_release,
            )));
        }
        if result.polities.len() != world.polities.len()
            || result.polities.iter().zip(&world.polities).any(|(v, p)| v.id != p.id)
        {
            return Err(io::Error::other("political visuals and map identities differ"));
        }
        if result.polities.len() > 255 { return Err(io::Error::other("political palette full")); }
        result.bind_historical_flags(world)?;
        Ok(result)
    }

    pub fn record(&self, polity: usize) -> &PoliticalVisual {
        &self.polities[polity]
    }

    pub fn uniforms(&self, date: &str) -> [FlagUniform; 256] {
        let mut result = [FlagUniform::zeroed(); 256];
        for (i, flag) in self.polities.iter().enumerate() {
            if !flag.active(date) {
                continue;
            }
            let [sx, sy] = flag.scale;
            let [ox, oy] = flag.offset;
            let (sine, cosine) = flag.rotation.to_radians().sin_cos();
            result[i + 1] = FlagUniform {
                bounds: flag.bounds.map(|x| x as f32),
                transform: [sx, sy, ox, oy],
                rotation: [cosine, sine, f32::from(flag.flag), 0.],
            };
        }
        result
    }

    pub fn read_atlas(path: &Path) -> io::Result<Raster> {
        Self::decode_atlas(File::open(path)?)
    }

    pub fn decode_atlas(source: impl Read) -> io::Result<Raster> {
        let mut reader = png::Decoder::new(source).read_info()?;
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels)?;
        if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight
            || !matches!([info.width, info.height], [2048,1024]|[4096,2048])
        {
            return Err(io::Error::other("invalid political flag atlas"));
        }
        pixels.truncate(info.buffer_size());
        Ok(Raster { size: [info.width, info.height], pixels })
    }
}
impl PoliticalVisual {
    pub fn active(&self, date: &str) -> bool {
        // Keep the attested opening flag until simulation state changes its owner.
        // A historical flag's end date is not a simulated regime-change command.
        self.flag != 0 && World::active_politics(date)
            && active(POLITICAL_OPENING_DATE, &self.valid_from, &self.valid_to)
    }

    pub fn fallback_color(&self) -> [u8; 4] {
        let rgb = self.color.strip_prefix('#').and_then(|s| u32::from_str_radix(s, 16).ok());
        let value = rgb.unwrap_or(0x6b8075).to_be_bytes();
        [value[1], value[2], value[3], 255]
    }

    pub fn focus(&self, size: [u32; 2]) -> Option<([f64; 2], f64)> {
        crate::camera::fit_bounds(self.bounds,size)
    }
}
