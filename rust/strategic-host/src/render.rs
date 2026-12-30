use crate::{camera::{Camera,EARTH},compact::{Raster,Vertex},overlay::Mesh,politics::FlagUniform,terrain::{self,Terrain},ui::Ink,world::{Pixels,Tile}};
use crate::landmarks::{self, ModelKey, ModelMesh, ModelVertex, VisibleModel};
use crate::city_models::{self, ActiveCityLoads, CityLoadMemory, MODULES};
use crate::city_plan::PlanDraw;
use crate::terrain_detail;
mod relief;
pub(crate) mod opening;
use crate::landscape::{Landscape,LandscapeCounts};
use crate::hydrology::Rivers;
use crate::flag_territory::PieceTexture;
use crate::state::{ADMIN_PALETTE_ROW_BYTES, LEGACY_PALETTE_BYTES};
use crate::world::{AdministrativeIdDomain, AdministrativePixel, PoliticalIds};
use bytemuck::{Pod,Zeroable};
use std::collections::{HashMap, HashSet};
use std::{fs::File,io,ops::Range,path::{Path,PathBuf},sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex},time::{Duration,Instant}};
use wgpu::util::DeviceExt;
use winit::window::Window;
use wwo_map_lab::diagnostics::{self, Diagnostic};
use wwo_map_lab::military_grid::{GridTopology, MilitaryCell, BAND_COUNT, BAND_LONGITUDE_DEGREES, GRID_EARTH_RADIUS_M, MAX_GRID_LATITUDE_DEGREES};

mod blocks;
mod flag_pages;
mod ground_bands;
const OWNER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Uint;
const FLAG_POSE_ROW_BYTES: usize = std::mem::size_of::<FlagUniform>();
const FLAG_POSE_TEXEL_BYTES: u32 = 4;
const MAX_DIRECT_PALETTE_WRITES: usize = 8;

#[repr(C)]
#[derive(Clone,Copy,Pod,Zeroable)]
pub struct Edit {pub area:[f32;4],pub state:[f32;4]}
#[repr(C)]
#[derive(Clone,Copy,Pod,Zeroable)]
struct MilitaryMark {cell:[f32;4],band:[u32;4]}
impl MilitaryMark {
    fn new(cell:MilitaryCell)->Self {
        let band=cell.band.map_or([0,1,0,0],|band|[u32::from(band.index()),0,0,0]);
        Self {cell:cell.highlight(),band}
    }
}
#[repr(C)]
#[derive(Clone,Copy,Pod,Zeroable)]
pub struct View {
    axes:[[f32;4];3],
    viewport:[f32;4],
    // East axis uses its fourth lane for surface animation time.
    projection_axes:[[f32;4];3],
    projection_origin:[f32;4],
    pub settings:[f32;4],
    pub selection:[f32;4],
    pub map_style:[f32;4],
    pub edits:[Edit;crate::timeline::MAX_SITES],
    pub natural_lod:[[f32;4];2],
    pub close_sample:[f32;3],
    water_clock:u32,
    // Isolation, lobby, previous ink scale, unprinted political ground.
    pub road_layer:[u32;4],
    military_selected:MilitaryMark,
    military_hover:MilitaryMark,
    military_legacy:[f32;4],
    military_chart:[f32;4],
    pub administration:[u32;4],
    // Keep all original View member offsets and the QWG sign flag unchanged.
    military_edge_v2:[u32;4],
    sky:[f32;4],
    weather_drift:[f32;4],
    weather_cells:[f32;4],
    scene_flags:[u32;4], // x: geographic night detail carried by the resident housing kits
}
impl View {
    pub fn new(camera:&Camera,size:[u32;2])->Self {
        let mut result=Self::zeroed();
        result.axes=camera.axes.map(|[x,y,z]|[x as f32,y as f32,z as f32,0.]);
        result.viewport=[size[0] as f32,size[1] as f32,(camera.mpp/EARTH) as f32,camera.blend() as f32];
        let (axes,[x,y])=camera.projection(size);
        result.projection_axes=axes.map(|[x,y,z]|[x as f32,y as f32,z as f32,0.]);
        result.projection_origin=[x as f32,y as f32,camera.pitch().cos() as f32,0.];
        result
    }

    pub fn set_water_phase(&mut self,phase:f32) {
        self.axes[0][3]=phase;
    }

    pub fn set_water_paused(&mut self,paused:bool) {
        self.projection_axes[1][3]=f32::from(paused);
    }

    pub fn set_plain_political_ground(&mut self, plain:bool) {
        self.road_layer[3]=u32::from(plain);
    }

    fn plain_political_ground(&self) -> bool {
        self.road_layer[3]!=0 && self.settings[1]==1. && self.viewport[3]==1.
            && self.selection[1]==0. && self.selection[2]==0. && self.road_layer[1]==0
    }

    pub fn set_month(&mut self,month:f32) {
        self.axes[1][3]=month;
    }

    pub fn set_solar_time(&mut self, minutes:f64, date:crate::timeline::Date) {
        // Reduce long periods before converting to shader precision. None of
        // these values belong in GroundKey or the vegetation's month lane.
        use std::f64::consts::{PI,TAU};
        let days=minutes/1440.;
        let fraction=days.fract();
        let year_days=crate::timeline::Date::new(date.year,12,31).ordinal();
        let season=(f64::from(date.ordinal()-1)+fraction)/f64::from(year_days);
        let declination=0.4091*((season-79./365.)*TAU).sin();
        let (east,greenwich)=(PI*(1.-2.*fraction)).sin_cos();
        let (north,radius)=declination.sin_cos();
        self.sky=[(east*radius) as f32,north as f32,(greenwich*radius) as f32,
            (0.043*days).rem_euclid(TAU) as f32];
        self.axes[2][3]=(TAU*(days/29.53059+0.32).fract()) as f32;
        // Translate the noise lattice in whole blocks. 100 cells also move
        // the detail and edge octaves by integral amounts (341 and 827).
        for (i,speed) in [0.097,0.052,-0.064].into_iter().enumerate() {
            let displacement=speed*days;
            let blocks=(displacement/100.).round();
            self.weather_cells[i]=blocks as f32;
            self.weather_drift[i]=(displacement-100.*blocks) as f32;
        }
        self.weather_drift[3]=(0.69*(0.149*days).sin()) as f32;
        let length=wwo_map_lab::calendar::month_length(date.year,date.month);
        self.weather_cells[3]=date.month_phase()+(fraction/f64::from(length)) as f32;
    }

    // One light for the close chart. Remove the vertical at the visible
    // centre, then use the same unpitched chart axes as cold_scene::View.
    // Neither the model clock nor the ground cache owns the solar phase.
    fn building_light(&self, mpp:f64) -> u32 {
        let h=(0..3).map(|i|self.sky[i]*self.axes[2][i]).sum::<f32>();
        let day=crate::camera::smooth(-0.19,0.14,f64::from(h)) as f32;
        let night=(1.-day)*(1.-crate::camera::smooth(48.,94.,mpp) as f32);
        // Bound the lateral component by the original key. Fade it at
        // the zenith instead of normalising a near-zero horizontal vector.
        let gain=0.684*day/(1.-h*h).max(0.36).sqrt();
        let close=1.-crate::camera::smooth(52.,120.,mpp) as f32;
        let axis=|basis:[f32;4], fill:f32| {
            let tangent=(0..3).map(|i|basis[i]*(self.sky[i]-h*self.axes[2][i])).sum::<f32>();
            let key=fill+close*(gain*tangent-fill);
            (1024.+(key*1023.).round()) as u32
        };
        // ReliefGrid.pad.y: two biased 11-bit components and 10 bits of
        // night coverage. Zero is reserved for the original fixed lighting.
        axis(self.projection_axes[0],-0.54) | (axis(self.projection_axes[1],-0.42)<<11)
            | (((night*1023.).round() as u32)<<22)
    }

    pub(crate) fn sky_interval(&self) -> Duration {
        let incidence=(0..3).map(|i|self.axes[2][i]*self.sky[i]).sum::<f32>();
        let horizon=self.viewport[2]*self.viewport[0].hypot(self.viewport[1])*0.5;
        Duration::from_millis(if self.viewport[3]<1. || incidence.abs()<0.30+horizon {
            50
        } else if incidence>0. { 80 } else { 100 })
    }

    pub fn set_terrain_exact(&mut self,exact:bool) {
        self.projection_origin[3]=if exact {1.} else {0.};
    }

    pub fn set_military_grid(&mut self, size_km:u8, selected:Option<MilitaryCell>,
        hover:Option<MilitaryCell>, legacy:Option<MilitaryCell>) {
        self.military_edge_v2=[0;4];
        self.map_style[3]=f32::from(size_km)*1000.;
        self.military_chart=[BAND_LONGITUDE_DEGREES as f32,GRID_EARTH_RADIUS_M as f32,
            MAX_GRID_LATITUDE_DEGREES as f32,f32::from(BAND_COUNT-1)];
        self.military_selected=selected.map(MilitaryMark::new).unwrap_or_else(MilitaryMark::zeroed);
        self.military_hover=hover.filter(|cell|Some(*cell)!=selected).map(MilitaryMark::new)
            .unwrap_or_else(MilitaryMark::zeroed);
        self.military_legacy=legacy.map_or([0.;4],MilitaryCell::highlight);
    }

    pub fn set_military_grid_edge_v2(&mut self, size_km: u8,
        selected: Option<MilitaryCell>, hover: Option<MilitaryCell>) {
        let is_edge_v2=|cell: &MilitaryCell| cell.topology()==GridTopology::EdgeV2;
        self.set_military_grid(size_km,selected.filter(is_edge_v2),hover.filter(is_edge_v2),None);
        self.military_edge_v2[0]=1;
    }
}
#[repr(C)]
#[derive(Clone,Copy,Pod,Zeroable)]
struct TileState {
    extent:[f32;4],core:[f32;4],region:[f32;4],options:[f32;4],edges:[f32;4],edge_ready:[f32;4],
    administration:[u32;4],
}
impl TileState {
    fn new(tile:&Tile,opacity:f32,edges:[f32;4],edge_ready:[f32;4],domain:AdministrativeIdDomain)->Self {
        let cast=|values:[f64;4]| values.map(|a|a as f32);
        let city_style = if tile.city_ink_only {
            if tile.city_blocks { 5. } else if tile.city_streets { 4. }
            else if tile.city_area { 3. } else { 2. }
        } else {
            u8::from(tile.city) as f32
        };
        let encoding = match domain {
            AdministrativeIdDomain::HistoricalDisplay => 0,
            AdministrativeIdDomain::FixedLevel2 => 1,
            AdministrativeIdDomain::HistoricalAndFixed => 2,
            AdministrativeIdDomain::Refined => 3,
        };
        Self {extent:cast(tile.bounds),core:cast(tile.core),region:cast(tile.group),
              options:[opacity,f32::from(tile.printed+u8::from(tile.cover)),city_style,u8::from(tile.level==0) as f32],
              edges,edge_ready,administration:[encoding, tile.size[1], tile.size[0], tile.political_size()[1]]}
    }
}
// Keep a CPU copy of the packed overview for zooming out. City and cover
// remain bound independently of the political overlay.
struct Overview {
    selectors:Option<Vec<u8>>,
    ids:Vec<u8>,
    size:[u32;2],
    format:wgpu::TextureFormat,
    cover:Option<wgpu::TextureView>,
    city:Option<wgpu::TextureView>,
    resident:bool,
}
// Keep a weak directory. The last resident page frees the whole array.
// Each 2D view exposes the original dimensions and mip chain to the shader.
struct SurveyArray {
    texture: std::sync::Weak<wgpu::Texture>,
    slots: Vec<std::sync::Weak<SurveySlot>>,
}
struct SurveySlot {
    texture: Arc<wgpu::Texture>,
    layer: u32,
}
impl Renderer {
    fn survey_slot(&self, w:u32, h:u32, levels:u32, format:wgpu::TextureFormat) -> Arc<SurveySlot> {
        let mut pool=self.survey_arrays.lock().unwrap();
        pool.retain(|a| a.texture.strong_count()!=0);
        for array in pool.iter_mut() {
            let Some(texture)=array.texture.upgrade() else {continue};
            if (texture.width(),texture.height(),texture.mip_level_count(),texture.format())!=(w,h,levels,format) {continue;}
            if let Some(layer)=array.slots.iter().position(|s|s.strong_count()==0) {
                let slot=Arc::new(SurveySlot{texture,layer:layer as u32});
                array.slots[layer]=Arc::downgrade(&slot);
                return slot;
            }
        }
        // Limit slack for unusual dimensions. Do not pin a full region
        // when only a single outlying survey is present.
        let layers=match (w,h) {
            (232,232)=>8, (400,400)=>4, (524|536,588|600)=>2, _=>1,
        };
        let texture=Arc::new(create_texture_mips(&self.device,[w,h,layers],format,levels));
        let slot=Arc::new(SurveySlot{texture,layer:0});
        let mut slots=vec![std::sync::Weak::new();layers as usize];
        slots[0]=Arc::downgrade(&slot);
        pool.push(SurveyArray{texture:Arc::downgrade(&slot.texture),slots});
        slot
    }
}
pub struct Page {
    overview:Option<Box<Overview>>,
    group:wgpu::BindGroup,
    uniform:wgpu::Buffer,
    ids:Arc<PoliticalIds>,
    water:Vec<u8>,
    pub bytes:usize,
    pub picking_only:bool,
    near_city:bool,
    // A view of the existing city layer, not a second texture.
    city_layer:Option<(wgpu::TextureView,usize)>,
    _survey_slot:Option<Arc<SurveySlot>>,
    survey_green:bool,
    prefetched_city:Option<Box<PrefetchedCity>>,
}

// Compress streamed mip levels on the survey worker. The main thread still
// chooses the visible channels and owns all GPU resources.
pub(crate) fn encode_city_blocks(pixels: &mut Pixels, [w,h]: [u32;2], levels: u32) {
    if pixels.city.is_empty() { return; }
    let mut start = 0;
    for level in 0..levels {
        let size = [(w >> level).max(1), (h >> level).max(1), 1];
        let end = start + (size[0]*size[1]*2) as usize;
        pixels.city_blocks.push(blocks::encode(size, &pixels.city[start..end], true));
        start = end;
    }
}

// Regional files are already streamed by the tile reader. Keep the encoded
// survey with its picking IDs while city_ink is identically transparent.
// This does not involve the opening scene, model buffers or terrain pages.
struct PrefetchedCity {
    size:[u32;2],
    format:wgpu::TextureFormat,
    mips:Vec<Vec<u8>>,
}
// Match the staging row alignment so the frame budget includes row padding.
const POLITICAL_UPLOAD_BUDGET: usize = 1024 * 1024;

struct PoliticalRows {
    size: [u32; 2],
    channels: u32,
    next_row: u32,
}

impl PoliticalRows {
    fn row_bytes(&self) -> usize {
        self.size[0] as usize * self.channels as usize
    }

    fn take(&mut self, budget: usize) -> Range<u32> {
        let alignment = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;
        let stride = self.row_bytes().div_ceil(alignment) * alignment;
        let start = self.next_row;
        let count = (budget / stride).min((self.size[1] - start) as usize);
        self.next_row += count as u32;
        start..self.next_row
    }

    fn complete(&self) -> bool {
        self.next_row == self.size[1]
    }
}

struct PoliticalTexture {
    texture: wgpu::Texture,
    rows: PoliticalRows,
    pieces: Option<PieceTexture>,
}

struct PreparedMapPage {
    page: Page,
    politics: Option<PoliticalTexture>,
}

impl PreparedMapPage {
    fn upload_politics(&mut self, queue: &wgpu::Queue, budget: usize) -> bool {
        let Some(politics) = &mut self.politics else { return true; };
        let rows = politics.rows.take(budget);
        if !rows.is_empty() {
            let bytes = politics.pieces.as_ref().map_or(self.page.ids.bytes.as_slice(), |p| p.bytes.as_slice());
            let stride = politics.rows.row_bytes();
            let data = &bytes[rows.start as usize * stride..rows.end as usize * stride];
            let start = crate::map_timing::timer();
            write_texture_region(queue, &politics.texture,
                [politics.rows.size[0], rows.end - rows.start, 1], politics.rows.channels,
                data, 0, wgpu::Origin3d { x: 0, y: rows.start, z: 0 });
            if let Some(start) = start {
                crate::map_timing::sample(|end| crate::map_timing::Event::LayerUpload {
                    layer: "politics", cpu_ms: crate::map_timing::delta_ms(end, start),
                    bytes: data.len(), levels: 1,
                });
            }
        }
        politics.rows.complete()
    }
}

enum RegionalPage {
    Decoded(Tile, Pixels, Option<PieceTexture>, bool),
    Uploading(PreparedMapPage),
    Ready(Page),
}

struct RegionalUpload {
    id: usize,
    requested: Instant,
    page: RegionalPage,
}

#[cfg(test)]
mod ocean_shader_tests;

#[cfg(test)]
mod political_upload_tests {
    use super::*;

    #[test]
    fn survey_words_share_runs_without_changing_rgba() {
        let input: Vec<_> = (0..67u32).map(|i| 0xff00_0000 | (i % 16)).collect();
        let packed = pack_rows::<8>(bytemuck::cast_slice(&input));
        assert!(packed.len() < input.len());
        for (i, value) in input.into_iter().enumerate() {
            assert_eq!(packed[packed[i / 8] as usize + i % 8], value);
        }
    }

    #[test]
    fn a_multi_megabyte_texture_is_uploaded_in_order_within_each_frame_budget() {
        for channels in [4, 8, 16] {
            let mut rows = PoliticalRows { size: [2048, 1025], channels, next_row: 0 };
            let mut covered = 0;
            let mut frames = 0;
            while !rows.complete() {
                let part = rows.take(POLITICAL_UPLOAD_BUDGET);
                assert_eq!(part.start, covered);
                assert!(!part.is_empty());
                assert!((part.end - part.start) as usize * rows.row_bytes() <= POLITICAL_UPLOAD_BUDGET);
                covered = part.end;
                frames += 1;
            }
            assert_eq!(covered, 1025);
            assert!(frames > 1);
            assert!(rows.take(POLITICAL_UPLOAD_BUDGET).is_empty());
        }
    }

    #[test]
    fn row_padding_counts_toward_the_budget() {
        let mut rows = PoliticalRows { size: [257, 3], channels: 4, next_row: 0 };
        assert_eq!(rows.row_bytes(), 1028);
        assert!(rows.take(1279).is_empty());
        assert_eq!(rows.take(2559), 0..1);
        assert_eq!(rows.take(2560), 1..3);
        assert!(rows.complete());
    }
}

impl Page {
    pub fn near_only(&self)->bool {self.picking_only || self.near_city}
    pub fn ids_at(&self, tile: &Tile, point: [f64; 2]) -> (Option<usize>, AdministrativePixel) {
        if self.ids.bytes.is_empty() {
            return (None, AdministrativePixel::Unmapped);
        }
        let pixel = tile.offset_of(point);
        let (owner, admin) = self.ids.point_at(tile, point);
        if self.water[pixel] >= 192 {
            let admin = match admin {
                AdministrativePixel::FixedLevel2(_) => admin,
                _ => AdministrativePixel::Unmapped,
            };
            return (None, admin);
        }
        (owner, admin)
    }

    pub fn historical_ids_at(&self, tile: &Tile, point: [f64; 2]) -> (Option<usize>, AdministrativePixel) {
        if self.ids.bytes.is_empty() {
            return (None, AdministrativePixel::Unmapped);
        }
        let pixel = tile.offset_of(point);
        if self.water[pixel] >= 192 {
            return (None, AdministrativePixel::Unmapped);
        }
        (self.ids.at(pixel).0, self.ids.historical_at(pixel))
    }
}

struct MeshBuffers {
    vertex:wgpu::Buffer,
    index:wgpu::Buffer,
    vertex_bytes:u64,
    index_bytes:u64,
    count:u32,
}
impl MeshBuffers {
    fn new(device:&wgpu::Device,vertex_bytes:u64,index_bytes:u64)->Self {
        let buffer=|size,usage|device.create_buffer(&wgpu::BufferDescriptor {
            label:Some("WWO interface geometry"),size,usage:usage|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false
        });
        Self {vertex:buffer(vertex_bytes,wgpu::BufferUsages::VERTEX),index:buffer(index_bytes,wgpu::BufferUsages::INDEX),
              vertex_bytes,index_bytes,count:0}
    }
    fn upload(&mut self,device:&wgpu::Device,queue:&wgpu::Queue,mesh:&Mesh) {
        let vertices=bytemuck::cast_slice(&mesh.vertices);
        let indices=bytemuck::cast_slice(&mesh.indices);
        let v=vertices.len() as u64;
        let i=indices.len() as u64;
        if v>self.vertex_bytes || i>self.index_bytes {
            // wgpu adds one byte to a vertex allocation. Leave room for
            // that byte inside the bucket instead of doubling its size.
            let capacity=(v+256).next_power_of_two()-256;
            *self=Self::new(device,capacity.max(self.vertex_bytes),i.next_power_of_two().max(self.index_bytes));
        }
        self.count=mesh.indices.len() as u32;
        if self.count>0 {
            queue.write_buffer(&self.vertex,0,vertices);
            queue.write_buffer(&self.index,0,indices);
        }
    }
    fn draw(&self,pass:&mut wgpu::RenderPass<'_>) {
        self.draw_range(pass,0..self.count);
    }
    fn draw_range(&self,pass:&mut wgpu::RenderPass<'_>,range:std::ops::Range<u32>) {
        if range.is_empty() {return;}
        pass.set_vertex_buffer(0,self.vertex.slice(..));
        pass.set_index_buffer(self.index.slice(..),wgpu::IndexFormat::Uint32);
        pass.draw_indexed(range,0,0..1);
    }
}

// Exactly one acquisition in flight. Reconfiguration must wait for
// the worker and drop any outstanding texture before calling configure.
struct WindowSurface {
    surface: Arc<wgpu::Surface<'static>>,
    acquire: mpsc::Sender<()>,
    pending: bool,
    queue_idle: Arc<AtomicBool>,
    reconfigure: bool,
    ready: Option<wgpu::SurfaceTexture>,
}

impl WindowSurface {
    fn new(surface: wgpu::Surface<'static>, events: winit::event_loop::EventLoopProxy<crate::HostEvent>,
           device:wgpu::Device, queue:wgpu::Queue) -> io::Result<Self> {
        let surface = Arc::new(surface);
        let worker = surface.clone();
        let queue_idle = Arc::new(AtomicBool::new(true));
        let idle = queue_idle.clone();
        let (acquire, requests) = mpsc::channel();
        std::thread::Builder::new().name("map-present".into()).spawn(move || {
            let mut last = Instant::now();
            while let Ok(()) = requests.recv() {
                let start = Instant::now();
                // Retire old submissions before reusing the presentation
                // semaphores. Only wake the queue when a new frame is due.
                idle.store(device.poll(wgpu::Maintain::Poll).is_queue_empty(), Ordering::Relaxed);
                if start.duration_since(last) >= Duration::from_millis(500) {
                    let _ = queue.submit([]);
                }
                last = start;
                let result = worker.get_current_texture();
                if events.send_event(crate::HostEvent::FrameReady(result, start.elapsed())).is_err() { break; }
            }
        })?;
        Ok(Self {surface, acquire, pending:false, queue_idle, reconfigure:false, ready:None})
    }
}

enum RenderTarget {
    Window(WindowSurface,wgpu::SurfaceConfiguration),
    Offscreen(wgpu::Texture),
}

struct RiverLayer {
    rivers: Option<Rivers>,
    pipeline: wgpu::RenderPipeline,
    mesh: MeshBuffers,
}

fn screen_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRIBUTES:[wgpu::VertexAttribute;3]=wgpu::vertex_attr_array![0=>Float32x2,1=>Unorm8x4,2=>Float32x2];
    wgpu::VertexBufferLayout{array_stride:std::mem::size_of::<Vertex>() as u64,
        step_mode:wgpu::VertexStepMode::Vertex,attributes:&ATTRIBUTES}
}

fn map_shader(device:&wgpu::Device,globe:&str,scenery:&str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor{
        label:Some("WWO globe and landscape"),
        source:wgpu::ShaderSource::Wgsl(format!("{globe}\n{scenery}\n{}\n{}",include_str!("city_material.wgsl"),concat!(include_str!("cold_scene/forests.wgsl"),"\n",include_str!("relief.wgsl"))).into()),
    })
}

fn render_pipeline(device:&wgpu::Device,format:wgpu::TextureFormat,groups:&[&wgpu::BindGroupLayout],
    module:&wgpu::ShaderModule,vertex:&str,fragment:&str,buffers:&[wgpu::VertexBufferLayout]) -> wgpu::RenderPipeline {
    overlay_pipeline(device,format,groups,module,vertex,fragment,buffers,None)
}

fn overlay_pipeline(device:&wgpu::Device,format:wgpu::TextureFormat,groups:&[&wgpu::BindGroupLayout],
    module:&wgpu::ShaderModule,vertex:&str,fragment:&str,buffers:&[wgpu::VertexBufferLayout],
    face:Option<wgpu::StencilFaceState>) -> wgpu::RenderPipeline {
    let stamping = face.is_some_and(|state| state.pass_op == wgpu::StencilOperation::Replace);
    let writes = if stamping { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL };
    let depth_stencil = face.map(|state| wgpu::DepthStencilState {
        format: SurveyStencil::FORMAT, depth_write_enabled:false, depth_compare:wgpu::CompareFunction::Always,
        stencil:wgpu::StencilState { front:state, back:state, read_mask:1, write_mask:u32::from(stamping) },
        bias:Default::default(),
    });
    let layout=device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor{label:None,bind_group_layouts:groups,push_constant_ranges:&[]});
    let started=Instant::now();
    // The near-ground target stores coverage in A. Blending here would
    // erase the RGB of dry land (coverage zero).
    let blend=(!matches!(fragment,"near_ground"|"near_alpine"|"political_piece")).then_some(wgpu::BlendState::ALPHA_BLENDING);
    let second=match fragment {
        "marked_map"=>Some(wgpu::TextureFormat::R8Unorm),
        "near_alpine"=>Some(NearGround::SLOPE),
        _=>None,
    };
    let targets=[Some(wgpu::ColorTargetState{format,blend,write_mask:writes}),
        second.map(|format|wgpu::ColorTargetState{format,blend,write_mask:writes})];
    let pipeline=device.create_render_pipeline(&wgpu::RenderPipelineDescriptor{
        label:Some(fragment),layout:Some(&layout),primitive:Default::default(),depth_stencil,
        multisample:Default::default(),multiview:None,cache:None,
        vertex:wgpu::VertexState{module,entry_point:Some(vertex),compilation_options:Default::default(),buffers},
        fragment:Some(wgpu::FragmentState{module,entry_point:Some(fragment),compilation_options:Default::default(),
            targets:&targets[..1+usize::from(second.is_some())]}),
    });
    if started.elapsed().as_millis()>=100 {
        eprintln!("Pipeline {fragment} {:.2} ms",started.elapsed().as_secs_f64()*1000.);
    }
    pipeline
}

struct SurveyStencil {
    stamp: wgpu::RenderPipeline,
    map: wgpu::RenderPipeline,
    roads: wgpu::RenderPipeline,
    solid: wgpu::RenderPipeline,
    target: Option<([u32; 2], wgpu::TextureView, Instant)>,
}

impl SurveyStencil {
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
    const COVERAGE_MATCH: wgpu::StencilFaceState = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::Equal, ..wgpu::StencilFaceState::IGNORE
    };

    fn map_pipelines(device:&wgpu::Device, format:wgpu::TextureFormat, groups:&[&wgpu::BindGroupLayout],
        shader:&wgpu::ShaderModule) -> [wgpu::RenderPipeline; 2] {
        [("map_triangle","map"), ("triangle","map_roads")].map(|(vertex,entry)|
            overlay_pipeline(device,format,groups,shader,vertex,entry,&[],Some(Self::COVERAGE_MATCH)))
    }

    fn attachment(&self, load:wgpu::LoadOp<u32>, store:wgpu::StoreOp) -> wgpu::RenderPassDepthStencilAttachment<'_> {
        wgpu::RenderPassDepthStencilAttachment {
            view:&self.target.as_ref().unwrap().1, depth_ops:None,
            stencil_ops:Some(wgpu::Operations { load,store }),
        }
    }

    fn stamp_coverage(&self, pass:&mut wgpu::RenderPass<'_>, screen:&wgpu::BindGroup, plan:&MeshBuffers) {
        pass.set_stencil_reference(1);
        pass.set_pipeline(&self.stamp);
        pass.set_bind_group(0,screen,&[]);
        plan.draw(pass);
        pass.set_stencil_reference(0);
    }

    fn bytes(&self) -> u64 {
        self.target.as_ref().map_or(0, |([w,h],_,_)| u64::from(*w) * u64::from(*h) * 4)
    }

    fn prepare(&mut self, device:&wgpu::Device, size:[u32;2], uploads:&mut CityUploads, now:Instant) -> bool {
        if self.target.as_ref().is_none_or(|(previous,_,_)| previous != &size) {
            let bytes = u64::from(size[0]) * u64::from(size[1]) * 4;
            let Some(view) = uploads.allocate(bytes, 1, || {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("WWO replacement city plan stencil"), size:extent([size[0],size[1],1]), mip_level_count:1,
                    sample_count:1, dimension:wgpu::TextureDimension::D2, format:Self::FORMAT,
                    usage:wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats:&[],
                }).create_view(&Default::default())
            }) else { return false; };
            self.target = Some((size,view,now));
        }
        self.target.as_mut().unwrap().2 = now;
        true
    }
}

pub struct TransportOverlay<'a> {
    pub network: Option<(u64, &'a Mesh)>,
    pub economy: Option<(u64, &'a Mesh)>,
    pub vehicles: Option<(u64, &'a Mesh)>,
    pub logistics: bool,
}

fn road_scissor(camera: &Camera, size: [u32; 2], [w,s,e,n]: [f64; 4]) -> Option<[u32; 4]> {
    let mut low=[f64::INFINITY;2];
    let mut high=[f64::NEG_INFINITY;2];
    for point in [[w,s],[w,n],[e,s],[e,n]] {
        let projected=camera.project(point,size)?;
        for i in 0..2 {
            low[i]=low[i].min(projected[i]);
            high[i]=high[i].max(projected[i]);
        }
    }
    // The projective bounds cover the small chart curvature between corners.
    let pad=2.+180./camera.mpp;
    let low: [u32;2]=std::array::from_fn(|i| (low[i]-pad).floor().clamp(0.,f64::from(size[i])) as u32);
    let high: [u32;2]=std::array::from_fn(|i| (high[i]+pad).ceil().clamp(0.,f64::from(size[i])) as u32);
    (high[0]>low[0] && high[1]>low[1]).then(|| [low[0],low[1],high[0]-low[0],high[1]-low[1]])
}

fn city_geometry_word(bytes: &[u8], word: usize) -> u32 {
    let start = word * 4;
    u32::from_le_bytes(bytes[start..start + 4].try_into().expect("embedded city geometry word"))
}

// Immutable RGBA texels in survey masks repeat in long runs.
// One offset per row segment addresses the original words without quantization.
fn pack_rows<const N: usize>(pixels: &[u8]) -> Vec<u32> {
    let mut offsets = std::collections::HashMap::new();
    let count = pixels.len().div_ceil(4*N);
    let mut words = vec![0; count];
    for (i, chunk) in pixels.chunks(4*N).enumerate() {
        let offset = *offsets.entry(chunk).or_insert_with(|| {
            let start = words.len() as u32;
            words.extend(chunk.chunks_exact(4).map(|p| u32::from_le_bytes(p.try_into().unwrap())));
            start
        });
        words[i] = offset;
    }
    words
}

fn road_sources(bytes: &mut Vec<u8>) -> (Vec<[f64; 4]>, u32) {
    const FINE_CELL_METRES: f32 = 64.;
    const EDGE_METRES: f32 = 240.;
    // The embedded format stores PTM first and OHM second. Keep their paving
    // palettes with the source rows instead of choosing a palette by longitude.
    let embedded = [(0, 1), (city_geometry_word(bytes, 28) as usize, 0)];
    let mut bounds = Vec::new();
    let mut rows = Vec::new();
    for (site, (header, paint)) in embedded.into_iter().enumerate() {
        let projection: [f32; 8] = std::array::from_fn(|i| f32::from_bits(city_geometry_word(bytes, header + i)));
        let [lon, lat, sx, sy, west, south, east, north] = projection;
        let fine = city_geometry_word(bytes, 20 + site) as usize;
        let width = city_geometry_word(bytes, fine) as usize;
        let height = city_geometry_word(bytes, fine + 1) as usize;
        let mut low = [width, height];
        let mut high = [0, 0];
        for y in 0..height {
            for x in 0..width {
                let cell = fine + 2 + 2 * (y * width + x);
                if city_geometry_word(bytes, cell) < city_geometry_word(bytes, cell + 1) {
                    low = [low[0].min(x), low[1].min(y)];
                    high = [high[0].max(x + 1), high[1].max(y + 1)];
                }
            }
        }
        if high == [0, 0] { continue; }
        // The existing index has empty padding around the survey. Only the
        // occupied range and its edge feather can replace raster roads.
        let footprint = [
            (west + low[0] as f32 * FINE_CELL_METRES - EDGE_METRES).max(west),
            (south + low[1] as f32 * FINE_CELL_METRES - EDGE_METRES).max(south),
            (west + high[0] as f32 * FINE_CELL_METRES + EDGE_METRES).min(east),
            (south + high[1] as f32 * FINE_CELL_METRES + EDGE_METRES).min(north),
        ];
        bounds.push(std::array::from_fn(|i| {
            let (origin, scale) = if i % 2 == 0 { (lon, sx) } else { (lat, sy) };
            f64::from(origin) + f64::from(footprint[i]) / f64::from(scale)
        }));
        let lod = 22 + 3 * site;
        rows.push([header as u32, fine as u32, city_geometry_word(bytes, lod),
            city_geometry_word(bytes, lod + 1), city_geometry_word(bytes, lod + 2), paint,
            footprint[0].to_bits(), footprint[1].to_bits(), footprint[2].to_bits(), footprint[3].to_bits()]);
    }
    // Append a runtime directory to the existing GPU buffer. On-disk indices
    // and the park and ground payloads keep their formats.
    let directory = (bytes.len() / 4) as u32;
    for word in [rows.len() as u32, EDGE_METRES.to_bits()].into_iter().chain(rows.into_iter().flatten()) {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    (bounds, directory)
}

pub struct Renderer {
    target:RenderTarget,
    surface_presented_at: Option<Instant>,
    device:wgpu::Device,
    queue:wgpu::Queue,
    warp_device_loss: Option<Arc<Mutex<Option<String>>>>,
    pub gpu:String,
    frame_timer:Option<FrameTimer>,
    city_upload_timing: Option<CityUploadTiming>,
    city_upload_costs: CityUploadCosts,
    pub frame_acquire_ms:f64,
    models: ModelLayer,
    relief: relief::Relief,
    marked_window: Option<std::sync::Weak<Window>>,
    marked_job: Option<relief::MarkedJob>,
    marked_forest: Option<relief::MarkedForest>,
    cold_meshes: Arc<crate::glb_cold_loader::ColdMeshes>,
    cold_upload_ms: f64,
    cold_shore: Option<Arc<wwo_map_lab::water_geometry::WaterGeometry>>,
    cold_scene: Option<crate::cold_scene::Scene>,
    city_plan: Option<CityPlanGpu>,
    survey_stencil: SurveyStencil,
    city_plan_active: bool,
    transport_network: Option<(u64, MeshBuffers)>,
    transport_economy: Option<(u64, MeshBuffers)>,
    transport_vehicles: Option<(u64, MeshBuffers)>,
    battle: Option<crate::battle_render::Scene>,
    battle_pipeline: Option<wgpu::RenderPipeline>,
    landscape_pipelines: Option<crate::landscape::Pipelines>,
    opening_done: Option<Arc<AtomicBool>>,
    hold_opening_cloud: bool,
    landscape: Option<Landscape>,
    map_layout: wgpu::BindGroupLayout,
    landscape_shader: wgpu::ShaderModule,
    surface: GroundSurface,
    roads: wgpu::RenderPipeline,
    view:wgpu::Buffer,
    globals:wgpu::BindGroup,
    globe_textures: [wgpu::TextureView;8],
    world_sampler: wgpu::Sampler,
    pages:wgpu::BindGroupLayout,
    regional_upload: Option<RegionalUpload>,
    palette:wgpu::Buffer,
    flag_poses:wgpu::Texture,
    svg_pages:Option<flag_pages::Pages>,
    suspended_flags:Option<flag_pages::Pages>,
    uploaded_palette: Vec<u8>,
    pending_palette: Option<Vec<u8>>,
    uploaded_flag_poses: Vec<u8>,
    fallback:[wgpu::TextureView;3],
    survey_arrays: Mutex<Vec<SurveyArray>>,
    globe:wgpu::RenderPipeline,
    political_globe:wgpu::RenderPipeline,
    land_cells:Option<wgpu::RenderPipeline>,
    atmosphere:wgpu::RenderPipeline,
    map_flag_bytes:usize,
    scenario_pixels:Vec<u8>,
    district_bytes:usize,
    near:NearGround,
    terrain:Option<Terrain>,
    rivers:Option<RiverLayer>,
    water_pages:Option<crate::hydrology::WaterPages>,
    close_extent:Option<[f64;4]>,
    close_layout:wgpu::BindGroupLayout,
    close_group:wgpu::BindGroup,
    detail:Option<terrain_detail::Stream>,
    solid:wgpu::RenderPipeline,
    skin_solid:wgpu::RenderPipeline,
    skin_art:wgpu::BindGroup,
    text:wgpu::RenderPipeline,
    glyph:wgpu::RenderPipeline,
    country_glyph:wgpu::RenderPipeline,
    flag:wgpu::RenderPipeline,
    history_light:wgpu::RenderPipeline,
    clock_gears:wgpu::RenderPipeline,
    clock_face:wgpu::RenderPipeline,
    font:wgpu::BindGroup,
    flag_art:wgpu::BindGroup,
    hud_art:wgpu::BindGroup,
    hud_type:wgpu::BindGroup,
    hud_type_texture:wgpu::Texture,
    country_type:wgpu::BindGroup,
    hud_alpha:Vec<u8>,
    menu_art:OpeningArt,
    prologue:Option<(wgpu::Texture,wgpu::BindGroup)>,
    prologue_scene:Option<usize>,
    prologue_paper:OpeningArt,
    opening_cloud:OpeningArt,
    menu_layout:wgpu::BindGroupLayout,
    menu_sampler:wgpu::Sampler,
    instrument:wgpu::RenderPipeline,
    instrument_view:wgpu::BindGroup,
    screen:wgpu::BindGroup,
    screen_size:wgpu::Buffer,
    meshes:Vec<MeshBuffers>,
}

pub struct BattleFrame<'a> {
    pub exercise: bool,
    pub view: &'a crate::battle_view::Camera,
    pub state: &'a wwo_map_lab::land_battle::LandBattle,
    pub terrain: &'a wwo_map_lab::battlefield_terrain::BattlefieldTerrain,
}

// Cache only the material pass. QWG shore tint, moving water, roads,
// the scene and HUD are composited at native resolution every frame.
struct NearGround {
    resolve: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    political: Option<PoliticalTarget>,
    bake: wgpu::RenderPipeline,
    alpine: wgpu::RenderPipeline,
    present: wgpu::RenderPipeline,
    motion: wgpu::RenderPipeline,
    target: Option<GroundTarget>,
}

struct PoliticalTarget {
    resolved: Option<([[f32;4];3],[f32;4],[f32;4],[u32;4],u64)>,
    size: [u32;2],
    pieces: wgpu::TextureView,
    page: wgpu::BindGroup,
    state: TileState,
    uniform: wgpu::Buffer,
    source: Option<(u64,wgpu::BindGroup,wgpu::Texture)>,
    source_bytes: usize,
    draws: Vec<(u32,[u32;4])>,
}

impl PoliticalTarget {
    fn new(device:&wgpu::Device, layout:&wgpu::BindGroupLayout, size:[u32;2],
           fallback:&[wgpu::TextureView;3], pieces:wgpu::TextureView) -> Self {
        let mut state=TileState::zeroed();
        state.extent=[-180.,-90.,180.,90.];
        state.core=state.extent;
        state.region=state.extent;
        state.options=[1.,0.,0.,1.];
        state.administration=[4,size[1],size[0],size[1]];
        let uniform=device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label:Some("Resolved political page"),contents:bytemuck::bytes_of(&state),
            usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST,
        });
        let page=bind(device,layout,&[buf_resource(0,&uniform),
            tex_resource(1,&fallback[0]),tex_resource(2,&pieces),
            tex_resource(3,&fallback[1]),tex_resource(4,&fallback[2])]);
        Self{size,pieces,page,state,uniform,resolved:None,source:None,source_bytes:0,draws:Vec::new()}
    }
}

struct GroundTarget {
    size: [u32;2],
    color: wgpu::TextureView,
    slope: Option<wgpu::TextureView>,
    page: wgpu::BindGroup,
    projection: wgpu::Buffer,
    key: Option<GroundKey>,
    baked_cap: Option<terrain::DryGroundCap>,
    moving: Option<GroundKey>,
    transient: bool,
    transform: [f32;4],
}

#[derive(Clone,Copy,PartialEq)]
struct DryProjection {
    axes: [crate::camera::V3;3],
    origin: [f64;2],
    mpp: f64,
    pitch: f64,
    // The economic paper wash is part of the stored colour.
    economic: bool,
}

#[derive(Clone,Copy,PartialEq)]
struct GroundKey {
    axes: [[f32;4];3],
    origin: [f32;4],
    viewport: [f32;4],
    theme: f32,
    month: f32,
    level: f32,
    lod: [[f32;4];2],
    close: [f32;3],
    road_layer: u32,
    pages: u64,
    water: u64,
    paused_phase: Option<f32>,
    political: bool,
    geographic: bool,
    alpine: bool,
    dry: Option<DryProjection>,
}

impl GroundKey {
    // Compare against the original bake, never against a reprojected frame.
    // Only a moving dry-colour pass may use a fractional offset.
    fn dry_translation(&self,previous:&Self,allow_fractional:bool)->Option<([f32;4],bool)> {
        let current=self.dry?;
        let prior=previous.dry?;
        let mut aligned=*previous;
        aligned.dry.as_mut()?.origin=current.origin;
        aligned.origin[..2].copy_from_slice(&self.origin[..2]);
        if aligned!=*self {return None;}
        let mut transform=[previous.origin[0],previous.origin[1],0.,0.];
        let mut fractional=false;
        for i in 0..2 {
            let shift=prior.origin[i]-current.origin[i];
            let projected=f64::from(previous.origin[i])-f64::from(self.origin[i]);
            let limit=f64::from(self.viewport[i])*0.06;
            if prior.origin[i] as f32!=previous.origin[i] || current.origin[i] as f32!=self.origin[i]
                || !shift.is_finite() || shift.abs()>=limit || projected.abs()>=limit {return None;}
            if shift.fract()==0. {
                if shift!=projected {return None;}
            } else {
                // Use the displayed chart origins. Never round a fractional
                // gesture to an apparently exact integer cache hit.
                if !allow_fractional || (projected as f32).fract()==0. {return None;}
                fractional=true;
            }
            transform[2+i]=projected as f32;
        }
        Some((transform,fractional))
    }
}

impl NearGround {
    // One attachment changes roles when the passes are mutually exclusive.
    // Cached political composition needs both views in the same draw.
    fn attachment(device:&wgpu::Device,size:[u32;2])->wgpu::TextureView {
        Self::plane(device,size,Self::FORMAT,"Ground colour or packed political IDs")
    }

    fn plane(device:&wgpu::Device,size:[u32;2],format:wgpu::TextureFormat,label:&str)->wgpu::TextureView {
        device.create_texture(&wgpu::TextureDescriptor {
            label:Some(label),size:extent([size[0],size[1],1]),
            mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,
            format,view_formats:&[],
            usage:wgpu::TextureUsages::RENDER_ATTACHMENT|wgpu::TextureUsages::TEXTURE_BINDING,
        }).create_view(&Default::default())
    }

    fn ground(device:&wgpu::Device,size:[u32;2],layout:&wgpu::BindGroupLayout,
              fallback:&[wgpu::TextureView;3],color:wgpu::TextureView,alpine:bool)->GroundTarget {
        let projection=buffer(device,std::mem::size_of::<TileState>());
        // Only the presentation page owns these views. A bake reads base.group.
        let slope=alpine.then(||Self::plane(device,size,Self::SLOPE,"Weighted alpine normals"));
        let page=bind(device,layout,&[buf_resource(0,&projection),tex_resource(1,&fallback[0]),
            tex_resource(2,slope.as_ref().unwrap_or(&fallback[0])),tex_resource(3,&color),tex_resource(4,&fallback[2])]);
        GroundTarget{size,color,slope,page,projection,key:None,baked_cap:None,moving:None,transient:false,transform:[1.,1.,0.,0.]}
    }

    // Near ground is already display-referred RGB plus [0,1] water coverage.
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const SLOPE: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;

    fn new(device:&wgpu::Device, format:wgpu::TextureFormat, groups:&[&wgpu::BindGroupLayout],
           shader:&wgpu::ShaderModule) -> Self {
        // Join all pipelines before presenting, including those only used on zoom.
        let ((composite,alpine),(bake,motion))=rayon::join(
            ||rayon::join(
                ||render_pipeline(device,format,groups,shader,"triangle","political_surface",&[]),
                ||render_pipeline(device,Self::FORMAT,groups,shader,"triangle","near_alpine",&[]),
            ),
            ||rayon::join(
                ||render_pipeline(device,Self::FORMAT,groups,shader,"triangle","near_ground",&[]),
                ||render_pipeline(device,format,groups,shader,"triangle","near_motion",&[]),
            ),
        );
        Self {
            resolve:render_pipeline(device,Self::FORMAT,groups,shader,"piece_layer","political_piece",&[]),
            composite,bake,alpine,motion,
            political:None,
            present:render_pipeline(device,format,groups,shader,"triangle","near_map",&[]),
            target:None,
        }
    }

    fn prepare(&mut self,device:&wgpu::Device,queue:&wgpu::Queue,encoder:&mut wgpu::CommandEncoder,
        size:[u32;2],layout:&wgpu::BindGroupLayout,base:&Page,fallback:&[wgpu::TextureView;3],
        groups:[&wgpu::BindGroup;3],key:GroundKey,settled:bool,capture:bool,moving:bool,
        pan:Option<(&Terrain,terrain::DryGroundCap)>) -> (&wgpu::BindGroup,&wgpu::RenderPipeline) {
        if self.target.as_ref().is_some_and(|t| t.size!=size) {self.target=None;}
        if self.target.as_ref().is_none_or(|t|t.slope.is_some()!=key.alpine) {
            let color=self.target.take().map_or_else(||Self::attachment(device,size),|t|t.color);
            self.target=Some(Self::ground(device,size,layout,fallback,color,key.alpine));
        }
        let target=self.target.as_mut().unwrap();
        if key.dry.is_some() {
            let allow_fractional=moving && key.close[0]==0. && target.moving.as_ref()!=Some(&key);
            let reuse=target.key.as_ref().filter(|_|settled && !target.transient && !capture)
                .and_then(|old|key.dry_translation(old,allow_fractional));
            let (transform,fractional)=reuse.unwrap_or(([key.origin[0],key.origin[1],0.,0.],false));
            // World page with the material in the unused city slot. The bake
            // binds base.group, so it never samples its own colour attachment.
            let mut state=TileState::zeroed();
            state.extent=[-180.,-90.,180.,90.];
            state.core=state.extent;
            state.region=state.extent;
            state.options=[1.,0.,0.,1.];
            state.administration=[if fractional {6} else {5},size[1],size[0],size[1]];
            state.edge_ready=transform;
            queue.write_buffer(&target.projection,0,bytemuck::bytes_of(&state));
            // Request a sharp follow-up even if the pointer stops mid-drag.
            // Keep target.key anchored at the original unfiltered bake.
            target.moving=fractional.then_some(key);
            if reuse.is_some() {return (&target.page,&self.present);}
        }
        // At idle clocks an immediate full-screen material bake can saturate
        // the GPU for several presentation intervals. Reproject only a short
        // gesture from the original bake. Never accumulate filtered samples.
        if let Some(prev)=target.key.as_ref().filter(|prev|moving && !capture
            && key.dry.is_none() && prev.dry.is_none()) {
            // Local pan and anchored zoom change region.offset, not the
            // projection basis. Match the same chart coordinates in both
            // views, including the pitch-dependent north/south scale.
            let sx=key.viewport[2]/prev.viewport[2];
            let sy=sx*prev.origin[2]/key.origin[2];
            let tx=prev.origin[0]-key.origin[0]*sx;
            let ty=prev.origin[1]-key.origin[1]*sy;
            // Only paused geographic pans can reuse a larger strip. The motion
            // shader redraws exposed and mixed pixels against the live QWG mask.
            // Keep the old diagonal budget: 1 - (1 - .06)^2 of the viewport.
            let mut aligned=*prev;
            aligned.origin[..2].copy_from_slice(&key.origin[..2]);
            // Relax only the motion comparison. Keep the original bake's
            // revision and footprint until a full draw replaces both.
            if prev.pages!=key.pages && settled && !target.transient {
                if let (Some((terrain,current)),Some(baked))=(pan.as_ref(),target.baked_cap.as_ref()) {
                    let mut same_pan=aligned;
                    same_pan.pages=key.pages;
                    if same_pan==key && terrain.pan_fade_outside(prev.pages,baked,current) {
                        aligned.pages=key.pages;
                    }
                }
            }
            let within=if key.geographic && key.paused_phase.is_some() && aligned==key {
                let dx=(tx.abs()/key.viewport[0]).min(1.);
                let dy=(ty.abs()/key.viewport[1]).min(1.);
                dx+dy-dx*dy < 0.1164
            } else {
                tx.abs()<key.viewport[0]*0.06 && ty.abs()<key.viewport[1]*0.06
            };
            let small=within
                && (sx-1.).abs()<0.08 && (sy-1.).abs()<0.08
                && prev.axes==key.axes && prev.theme==key.theme && prev.level==key.level
                && prev.month==key.month
                && prev.road_layer==key.road_layer && prev.paused_phase==key.paused_phase
                && prev.political==key.political && prev.geographic==key.geographic;
            // A colour sampled before a page or QWG handoff cannot be
            // validated from its alpha. Reuse only the same settled inputs.
            let streaming=aligned.pages!=key.pages || prev.water!=key.water || !settled || target.transient;
            if small && !streaming && (prev.origin!=key.origin || prev.viewport!=key.viewport)
                && target.moving.as_ref()!=Some(&key) {
                let mut old=TileState::zeroed();
                old.extent=[sx,sy,tx,ty];
                target.transform=old.extent;
                old.options[0]=0.;
                queue.write_buffer(&target.projection,0,bytemuck::bytes_of(&old));
                target.moving=Some(key);
                return (&target.page,&self.motion);
            }
        }
        target.moving=None;
        target.transform=[1.,1.,0.,0.];
        if capture || !settled || target.transient || target.key.as_ref()!=Some(&key) {
            let attachment=|view|wgpu::RenderPassColorAttachment {
                view,resolve_target:None,
                ops:wgpu::Operations{load:wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),store:wgpu::StoreOp::Store},
            };
            let planes=[Some(attachment(&target.color)),target.slope.as_ref().map(attachment)];
            let mut pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label:Some("Near material resolve"),
                color_attachments:&planes[..1+usize::from(key.alpine)],
                depth_stencil_attachment:None,occlusion_query_set:None,timestamp_writes:None,
            });
            pass.set_pipeline(if key.alpine {&self.alpine} else {&self.bake});
            for (i,group) in [groups[0],&base.group,groups[1],groups[2]].into_iter().enumerate() {
                pass.set_bind_group(i as u32,group,&[]);
            }
            pass.draw(0..3,0..1);
            target.transient=!settled;
            target.key=Some(key);
            target.baked_cap=pan.map(|(_,cap)|cap);
        }
        (&target.page,&self.present)
    }
}

// Rebase only the local survey at cold start. Road cell ranges are
// absolute word indices; park and land-use texels use relative offsets.
// Preserve the historic header order (London, Paris) for street weights.
struct LocalSurvey {
    prefix: Vec<u8>,
    offsets: [u32;3],
}
fn local_survey(roads:&[u8], directory:u32, parks:&[u8], historic:&[u8], site:usize)->LocalSurvey {
    let read=|at|city_geometry_word(roads,at);
    let dir=directory as usize;
    let row=dir+2+site*10;
    let header=read(row) as usize;
    let mut out=vec![0u32;8];
    for (i,v) in out.iter_mut().enumerate(){*v=read(header+i);}
    let mut entry=[0u32;10];
    for i in 1..=4 {
        let old=read(row+i) as usize;
        let cells=(read(old)*read(old+1)) as usize;
        let first=old+2+cells*2;
        let end=(0..cells).map(|j|read(old+3+2*j) as usize).max().unwrap().max(first);
        let start=out.len();
        entry[i]=start as u32;
        out.extend((old..end).map(read));
        for word in &mut out[start+2..start+2+cells*2] {
            if *word!=0 {*word=(*word as usize-old+start) as u32;}
        }
    }
    for i in 5..10 {entry[i]=read(row+i);}
    let local_dir=out.len() as u32;
    out.extend([1,read(dir+1)]);
    out.extend(entry);
    let local_park=out.len() as u32;
    let h=1+site*8;
    let start=city_geometry_word(parks,h+5) as usize;
    let end=city_geometry_word(parks,h+6) as usize;
    out.push(1);
    out.extend((h..h+8).map(|i|city_geometry_word(parks,i)));
    out[local_park as usize+6]=9;
    out[local_park as usize+7]=9+(end-start) as u32;
    out.extend((start..end).map(|i|city_geometry_word(parks,i)));
    let local_hist=out.len() as u32;
    let site=1-site;
    let h=1+site*6;
    let start=city_geometry_word(historic,h+5) as usize;
    let end=if site==0 {city_geometry_word(historic,h+11) as usize} else {historic.len()/4};
    out.push(2);
    out.resize(local_hist as usize+13,0);
    for i in 0..5 {out[local_hist as usize+h+i]=city_geometry_word(historic,h+i);}
    out[local_hist as usize+h+5]=13;
    out.extend(pack_rows::<8>(&historic[4*start..4*end]));
    LocalSurvey{prefix:bytemuck::cast_slice(&out).to_vec(),offsets:[local_dir,local_hist,local_park]}
}

// Keep a single compact survey across a wheel reversal. Partially written
// buffers stay mapped and cannot enter a bind group.
struct LocalGround {
    site:usize,
    band:usize,
    buffer:wgpu::Buffer,
    written:usize,
}

struct GroundSurface {
    layout:wgpu::BindGroupLayout,
    group:wgpu::BindGroup,
    repeat:wgpu::Sampler,
    landscape:[wgpu::TextureView;2],
    pbr_details:wgpu::TextureView,
    materials:wgpu::TextureView,
    city_materials:wgpu::TextureView,
    water:wgpu::Buffer,
    city_water:wgpu::Buffer,
    city_source:Vec<u8>,
    survey_bounds:Vec<[f64;4]>,
    local_surveys:Option<[LocalSurvey;2]>,
    active_site:Option<usize>,
    last_local:Option<LocalGround>,
    bands:Vec<Vec<u32>>,
    active_band:Option<usize>,
    district_offset:u64,
    road_bounds:Vec<[f64;4]>,
    city_masks:Arc<[crate::cold_scene::CityMask]>,
    water_pixels:wgpu::Buffer,
    water_raster:Option<WaterRaster>,
    loaded:bool,
    custom_art:bool,
}

struct WaterRaster {
    pipeline:wgpu::ComputePipeline,
    view:wgpu::BindGroup,
    gaps:[wgpu::BindGroup;2],
    buffers:Option<wgpu::BindGroup>,
    size:[u32;2],
    previous:Option<([[f32;4];3],[f32;4],[f32;4],u64,bool)>,
}

fn water_storage(binding:u32, visibility:wgpu::ShaderStages, read_only:bool)->wgpu::BindGroupLayoutEntry {
    entry(binding,visibility,wgpu::BindingType::Buffer {
        ty:wgpu::BufferBindingType::Storage {read_only},has_dynamic_offset:false,min_binding_size:None,
    })
}

fn water_pixels(device:&wgpu::Device, bytes:u64)->wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label:Some("Water surface viewport classification"),size:bytes,
        usage:wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,mapped_at_creation:false,
    })
}

impl GroundSurface {
    fn new(device:&wgpu::Device, pbr_details:wgpu::TextureView, materials:wgpu::TextureView, city_materials:wgpu::TextureView, water_available:bool)->Self {
        let entries=[texture_entry(0,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array),sampler_entry(1),wgpu::BindGroupLayoutEntry{
                visibility:wgpu::ShaderStages::FRAGMENT|wgpu::ShaderStages::COMPUTE,
                ..texture_entry(2,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array)
            },water_storage(3,wgpu::ShaderStages::FRAGMENT|wgpu::ShaderStages::COMPUTE,true),water_storage(4,wgpu::ShaderStages::FRAGMENT,true),
            texture_entry(6,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array),
            water_storage(7,wgpu::ShaderStages::FRAGMENT|wgpu::ShaderStages::COMPUTE,true),wgpu::BindGroupLayoutEntry{
                visibility:wgpu::ShaderStages::FRAGMENT|wgpu::ShaderStages::COMPUTE,
                ..texture_entry(8,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array)
            }];
        let placeholder=create_texture(device,[1,1,1],wgpu::TextureFormat::Rgba8Unorm);
        let landscape=std::array::from_fn(|_|placeholder.create_view(&wgpu::TextureViewDescriptor{
            dimension:Some(wgpu::TextureViewDimension::D2Array),..Default::default()}));
        let layout=layout(device,&entries);
        let repeat=device.create_sampler(&wgpu::SamplerDescriptor{
            address_mode_u:wgpu::AddressMode::Repeat,address_mode_v:wgpu::AddressMode::Repeat,
            mag_filter:wgpu::FilterMode::Linear,min_filter:wgpu::FilterMode::Linear,
            mipmap_filter:wgpu::FilterMode::Linear,..Default::default()
        });
        let water=crate::hydrology::water_buffer(device,water_available);
        let mut city_geometry=zstd::stream::decode_all(&include_bytes!("city-geometry.bin.zst")[..])
            .expect("embedded city geometry");
        let (road_bounds, road_directory)=road_sources(&mut city_geometry);
        let park_offset=(city_geometry.len()/4) as u32;
        city_geometry.extend_from_slice(crate::city_parks::data());
        let historic_surface_offset=(city_geometry.len()/4) as u32;
        let historic=zstd::stream::decode_all(&include_bytes!("historical-city-surface.bin.zst")[..])
            .expect("embedded historical city surface");
        let city_masks=crate::cold_scene::CityMask::read(&historic);
        // Bound every embedded survey, including gardens outside the street
        // footprint. Global districts, climate and canal banks stay separate.
        let mut survey_bounds=road_bounds.clone();
        for i in 0..city_geometry_word(&historic,0) as usize {
            survey_bounds.push(std::array::from_fn(|k|
                f64::from(f32::from_bits(city_geometry_word(&historic,1+6*i+k)))));
        }
        let parks=crate::city_parks::data();
        for i in 0..city_geometry_word(parks,0) as usize {
            let word=|k:usize| f64::from(f32::from_bits(city_geometry_word(parks,1+8*i+k)));
            let [x,y]=[0.5/word(2).abs(),0.5/word(3).abs()];
            survey_bounds.push([word(0)-x,word(1)-y,word(0)+x,word(1)+y]);
        }
        let local_surveys=(road_bounds.len()==2 && city_geometry_word(parks,0)==2
            && city_geometry_word(&historic,0)==2).then(||std::array::from_fn(|site|
                local_survey(&city_geometry,road_directory,parks,&historic,site)));
        let header=4*(1+6*city_geometry_word(&historic,0) as usize);
        city_geometry.extend_from_slice(&historic[..header]);
        let packed=pack_rows::<8>(&historic[header..]);
        city_geometry.extend_from_slice(bytemuck::cast_slice(&packed));
        let district_offset=city_geometry.len() as u64;
        city_geometry.resize(city_geometry.len()+crate::terrain::CITY_WORDS*4,0);
        let banks=crate::overlay::CANAL_BANKS;
        city_geometry.extend_from_slice(bytemuck::cast_slice(banks));
        city_geometry.extend_from_slice(&(banks.len() as u32).to_le_bytes());
        city_geometry.extend_from_slice(&crate::terrain::climate_normals());
        city_geometry.extend_from_slice(&((district_offset/4) as u32).to_le_bytes());
        city_geometry.extend_from_slice(&road_directory.to_le_bytes());
        city_geometry.extend_from_slice(&historic_surface_offset.to_le_bytes());
        city_geometry.extend_from_slice(&park_offset.to_le_bytes());
        // Cold start has no view yet. Upload only climate, then select
        // the visible survey before the first map draw.
        let mut initial=vec![0u8;16];
        initial.extend_from_slice(&city_geometry[city_geometry.len()-crate::terrain::CLIMATE_BYTES-16..]);
        let end=initial.len();
        initial[end-16..].fill(0);
        let city_water=Self::city_buffer(device,&initial);
        let water_pixels=water_pixels(device,4);
        let group=Self::bind(device,&layout,&repeat,&pbr_details,&landscape,&materials,&water,&water_pixels,&city_water);
        Self{layout,group,repeat,landscape,pbr_details,materials,city_materials,water,city_water,city_source:city_geometry,survey_bounds,local_surveys,active_site:None,last_local:None,bands:Vec::new(),active_band:None,district_offset,road_bounds,city_masks:city_masks.into(),water_pixels,water_raster:None,loaded:false,custom_art:false}
    }

    fn city_buffer(device:&wgpu::Device,contents:&[u8])->wgpu::Buffer {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label:Some("Near-map city streets, parks, and ground coverage"),
            contents,usage:wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        })
    }

    fn update_city_ground(&mut self,device:&wgpu::Device,view:&View,camera:&Camera,size:[u32;2],approaching:bool) {
        // Match the outer guard in district_ground, including f32 rounding.
        // The inner town_ground fade is unreachable once district_ground exits.
        // Both geographic and political views use the same district,
        // park and road guards. Other layers may inspect survey data directly.
        let full=view.settings[1]>1. || view.road_layer[0]!=0;
        let district=full || view.viewport[2]*(crate::camera::EARTH as f32)<250.;
        // map_roads is a separate pass. Surveyed arterials outlive the
        // district fill and remain visible up to ROAD_MPP.
        let warm=approaching && (300.0..500.0).contains(&camera.mpp) && !full
            && self.active_site.is_none() && self.active_band.is_none()
            && self.city_water.size() as usize==crate::terrain::CLIMATE_BYTES+32;
        let visible=|[w,s,e,n]:[f64;4]| (camera.mpp<300. || warm)
            && road_scissor(camera,size,[w-0.15,s-0.15,e+0.15,n+0.15]).is_some();
        let survey=full || self.survey_bounds.iter().copied().any(visible);
        let site=if survey && !full && self.local_surveys.is_some() {
            // Road/park order is Paris, London. Historic land use is reversed.
            let hits=[0,1].map(|i|[i,3-i,4+i].iter().any(|&j|visible(self.survey_bounds[j])));
            match hits {[true,false]=>Some(0),[false,true]=>Some(1),_=>None}
        } else {None};
        // District offsets are relative to their own root. A zero prefix
        // provides empty survey directories without dropping any road in view.
        // At a surveyed city the road buffer is needed just before districts
        // become visible. Include the compact local band in that first write
        // instead of copying the same survey again at the next threshold.
        let band=if (district || site.is_some()) && !full && !self.bands.is_empty() && (!survey || site.is_some()) {
            ground_bands::select(camera,size,self.active_band)
        } else {None};
        let district=district || band.is_some();
        if warm && (site.is_none() || band.is_none()) {return;}
        let distant=self.city_source.len()-crate::terrain::CLIMATE_BYTES-16;
        let district_start=self.district_offset as usize;
        let suffix=district_start+crate::terrain::CITY_WORDS*4;
        let prefix=site.map(|i|&self.local_surveys.as_ref().unwrap()[i]);
        let start=if district {district_start} else {distant};
        let tail=&self.city_source[start..];
        let len=if survey && site.is_none() {self.city_source.len()} else {
            prefix.map_or(16,|local|local.prefix.len()) + tail.len()
                - band.map_or(0,|i|4*(crate::terrain::CITY_WORDS-self.bands[i].len()))
        };
        if self.active_site==site && self.active_band==band && len as u64==self.city_water.size() {return;}
        if warm && len>20*1024*1024 {return;}
        let reused=if site.is_some() || survey || district {
            self.last_local.take().filter(|old|site==Some(old.site) && band==Some(old.band)
                && old.buffer.size()==len as u64)
        } else {
            if let (Some(old_site),Some(old_band))=(self.active_site,self.active_band) {
                // Paris with its district band occupies 18.9 MiB.
                if self.city_water.size()<=20*1024*1024 {
                    self.last_local=Some(LocalGround{site:old_site,band:old_band,
                        buffer:self.city_water.clone(),written:self.city_water.size() as usize});
                }
            }
            None
        };
        let next=if reused.as_ref().is_some_and(|old|old.written==len) {
            if warm {self.last_local=reused;return;}
            reused.unwrap().buffer
        }
        else if survey && site.is_none() {Self::city_buffer(device,&self.city_source)} else {
            // Write the selected street and district slices directly into the
            // mapped buffer instead of first concatenating a second city image.
            let written=reused.as_ref().map_or(0,|old|old.written);
            let buffer=reused.map(|old|old.buffer).unwrap_or_else(||device.create_buffer(&wgpu::BufferDescriptor {
                label:Some("Near-map city streets, parks, and ground coverage"),
                size:len as u64,usage:wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation:true,
            }));
            // Spread the 18.9 MiB Paris survey over the approach. A direct
            // jump still finishes the entire remaining slice before drawing.
            let end=if warm {len.min(written+4*1024*1024)} else {len};
            {
                let mut bytes=buffer.slice(..).get_mapped_range_mut();
                let (head,offsets):(&[u8],_)=prefix.map_or((&[0u8;16][..],[0;3]),|local|(&local.prefix,local.offsets));
                let root=if district {(head.len()/4) as u32} else {0};
                let mut at=0;
                let mut copy=|part:&[u8]| {
                    let lo=written.max(at);
                    let hi=end.min(at+part.len());
                    if lo<hi {bytes[lo..hi].copy_from_slice(&part[lo-at..hi-at]);}
                    at+=part.len();
                };
                copy(head);
                let data=if let Some(i)=band {
                    copy(bytemuck::cast_slice(&self.bands[i]));
                    &self.city_source[suffix..]
                } else {tail};
                copy(&data[..data.len()-16]);
                copy(&root.to_le_bytes());
                copy(bytemuck::cast_slice(&offsets));
                debug_assert_eq!(at,len);
            }
            if end==len {buffer.unmap();}
            if warm {
                self.last_local=Some(LocalGround{site:site.unwrap(),band:band.unwrap(),buffer,written:end});
                return;
            }
            buffer
        };
        self.active_site=site;
        self.active_band=band;
        self.city_water=next;
        self.group=Self::bind(device,&self.layout,&self.repeat,&self.pbr_details,&self.landscape,
            &self.materials,&self.water,&self.water_pixels,&self.city_water);
    }

    fn bind(device:&wgpu::Device, layout:&wgpu::BindGroupLayout, repeat:&wgpu::Sampler,
            pbr_details:&wgpu::TextureView, landscape:&[wgpu::TextureView;2], materials:&wgpu::TextureView,
            water:&wgpu::Buffer, pixels:&wgpu::Buffer, city_water:&wgpu::Buffer)->wgpu::BindGroup {
        let entries=[tex_resource(0,pbr_details),sampler_resource(1,repeat),tex_resource(2,&landscape[0]),
            buf_resource(3,water),buf_resource(4,pixels),tex_resource(6,materials),buf_resource(7,city_water),
            tex_resource(8,&landscape[1])];
        bind(device,layout,&entries)
    }

    fn load(&mut self, device:&wgpu::Device, queue:&wgpu::Queue, landscape:Option<[wgpu::TextureView;2]>)->io::Result<()> {
        if self.loaded {return Ok(());}
        let _ = queue;
        if let Some(landscape)=landscape {self.landscape=landscape;}
        self.group=Self::bind(device,&self.layout,&self.repeat,&self.pbr_details,&self.landscape,
            &self.materials,&self.water,&self.water_pixels,&self.city_water);
        self.loaded=true;
        Ok(())
    }

    fn create_water_raster(device:&wgpu::Device,shader:&wgpu::ShaderModule,view:&wgpu::Buffer) -> WaterRaster {
        let pipeline=device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor{
            label:Some("Project visible water boundaries"),layout:None,module:shader,
            entry_point:Some("raster_water"),compilation_options:Default::default(),cache:None,
        });
        let view=bind(device,&pipeline.get_bind_group_layout(0),&[buf_resource(0,view)]);
        let gaps=[1,2].map(|i|bind(device,&pipeline.get_bind_group_layout(i),&[]));
        WaterRaster{pipeline,view,gaps,buffers:None,size:[0,0],previous:None}
    }

    fn project_water(&mut self,device:&wgpu::Device,queue:&wgpu::Queue,encoder:&mut wgpu::CommandEncoder,
                     size:[u32;2],view:&View,revision:u64,grid_mask:Option<&[u8]>) {
        // The military grid still needs QWG land coverage after the water
        // material has faded out. Its upper limit matches the QWG prefetch.
        if (view.viewport[2]*EARTH as f32>=crate::hydrology::WATER_MPP as f32 && view.map_style[3]<=0.)
            || view.projection_origin[3]>0.5 {return;}
        let Some(raster)=&mut self.water_raster else {return;};
        // One dispatch timestamp followed by four packed samples per word.
        let bytes=4+u64::from(size[0].div_ceil(4))*u64::from(size[1])*4;
        if raster.size!=size && raster.buffers.is_some() && self.water_pixels.size()>=bytes
            && self.water_pixels.size()<=bytes*3 {
            // QWG indexes rows using the current viewport stride.
            // Reuse the allocation when switching to a smaller window.
            raster.size=size;
            raster.previous=None;
        }
        if raster.size!=size {
            let allocation_start=crate::map_timing::timer();
            raster.size=size;
            let fits=bytes<=u64::from(device.limits().max_storage_buffer_binding_size);
            self.water_pixels=water_pixels(device,if fits {bytes} else {4});
            raster.buffers=fits.then(||bind(device,&raster.pipeline.get_bind_group_layout(3),
                &[buf_resource(3,&self.water),buf_resource(5,&self.water_pixels)]));
            self.group=Self::bind(device,&self.layout,&self.repeat,&self.pbr_details,&self.landscape,
                &self.materials,&self.water,&self.water_pixels,&self.city_water);
            raster.previous=None;
            crate::map_timing::stage_end("water_resize_storage_bind",allocation_start);
        }
        let Some(buffers)=&raster.buffers else {return;};
        let key=(view.projection_axes,view.projection_origin,view.viewport,revision,grid_mask.is_some());
        if raster.previous==Some(key) {return;}
        raster.previous=Some(key);
        if let Some(mask) = grid_mask {
            queue.write_buffer(&self.water_pixels,4,mask);
        }
        let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor{
            label:Some("Project visible water boundaries"),timestamp_writes:None,
        });
        pass.set_pipeline(&raster.pipeline);
        pass.set_bind_group(0,&raster.view,&[]);
        pass.set_bind_group(1,&raster.gaps[0],&[]);
        pass.set_bind_group(2,&raster.gaps[1],&[]);
        pass.set_bind_group(3,buffers,&[]);
        pass.dispatch_workgroups(size[0].div_ceil(8),size[1].div_ceil(8),1);
        crate::map_timing::sample(|_|crate::map_timing::Event::WaterDispatch{groups:[size[0].div_ceil(8),size[1].div_ceil(8)]});
    }
}

#[repr(C)]
#[derive(Clone,Copy,Pod,Zeroable)]
struct ModelInstance {
    clip_from_model:[[f32;4];4],
    style:[f32;4],
    scale_and_mpp:[f32;4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CityBatchUniform {
    clip_from_page: [[f32;4];4],
    fit: [[f32;4];4],
    inverse_size_and_opacity: [f32;4],
    // Align each dynamic uniform to the WebGPU 256-byte offset alignment.
    material: [f32;4],
    padding: [u32;24],
}

struct DrawBufferRows<T> {
    rows: Vec<T>,
    active: usize,
    dirty: bool,
}

impl<T: Pod> DrawBufferRows<T> {
    fn new() -> Self {
        Self { rows: Vec::new(), active: 0, dirty: false }
    }

    fn begin_frame(&mut self) {
        // The inactive tail remains in the GPU buffer after a shorter draw.
        self.active = 0;
        self.dirty = false;
    }

    fn push(&mut self, row: T) {
        if let Some(previous) = self.rows.get_mut(self.active) {
            if self.dirty || bytemuck::bytes_of(previous) != bytemuck::bytes_of(&row) {
                *previous = row;
                self.dirty = true;
            }
        } else {
            self.rows.push(row);
            self.dirty = true;
        }
        self.active += 1;
    }

    fn visible(&self) -> &[T] {
        &self.rows[..self.active]
    }
}

struct CityBatchDraw {
    page: ModelKey,
    kit: ModelKey,
    module: usize,
    instances: [std::ops::Range<u32>; city_models::MAX_INSTANCE_RUNS],
    depth_pixels: [f32; city_models::MAX_INSTANCE_RUNS],
    opaque: bool,
}

impl CityBatchDraw {
    fn indices(&self, kit: &ResidentModel, run: usize) -> std::ops::Range<u32> {
        match kit.facade_lod {
            Some(lod) if self.depth_pixels[run] * lod.relief_metres <= 0.25 => lod.start..kit.count,
            Some(lod) => 0..lod.start,
            None => 0..kit.count,
        }
    }
}

// First and last ranks of the 4×4 Bayer coverage test in landmark.wgsl.
const MIN_MODEL_RANK: f32 = 0.5 / 16.0;
const MAX_MODEL_RANK: f32 = 15.5 / 16.0;

struct ResidentModel {
    dictionary:Option<wgpu::BindGroup>,
    vertex_range:std::ops::Range<u64>,
    index_range:std::ops::Range<u64>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_format: wgpu::IndexFormat,
    count: u32,
    facade_lod: Option<landmarks::FacadeLod>,
    instance_buffer: wgpu::Buffer,
    transforms: DrawBufferRows<ModelInstance>,
    overview_indices: Option<std::ops::Range<u32>>,
    city_instances: Option<[Option<wgpu::Buffer>;MODULES]>,
    last_drawn: Instant,
    mesh_uploaded: [usize; 2],
    instances_uploaded: [usize; MODULES],
}

impl ResidentModel {
    fn gpu_bytes(&self) -> u64 {
        self.vertex_range.end-self.vertex_range.start + (self.index_range.end-self.index_range.start) + self.instance_buffer.size()
            + self.city_instances.iter().flatten().flatten().map(wgpu::Buffer::size).sum::<u64>()
    }

    fn mesh_ready(&self) -> bool {
        self.mesh_uploaded == [(self.vertex_range.end-self.vertex_range.start) as usize, (self.index_range.end-self.index_range.start) as usize]
    }

    fn detail_ready(&self) -> bool {
        self.city_instances.as_ref().is_some_and(|buffers| buffers.iter().zip(self.instances_uploaded)
            .all(|(buffer, uploaded)| buffer.as_ref().is_none_or(|buffer| buffer.size() == uploaded as u64)))
    }

    fn into_buffers(self) -> impl Iterator<Item = wgpu::Buffer> {
        [self.vertices, self.indices, self.instance_buffer].into_iter()
            .chain(self.city_instances.into_iter().flatten().flatten())
    }
}

#[derive(Clone, Copy)]
struct CityUploadCosts {
    allocation_per_buffer: Duration,
    chunk_write: Duration,
    draw_writes: Duration,
}

impl Default for CityUploadCosts {
    fn default() -> Self {
        Self {
            allocation_per_buffer: Duration::from_micros(75),
            chunk_write: Duration::from_micros(125),
            draw_writes: Duration::from_micros(250),
        }
    }
}

impl CityUploadCosts {
    fn next_frame(self) -> Self {
        let initial = Self::default();
        // Keep recent peaks while letting recovery from a driver stall restore throughput.
        let decay = |recent: Duration, initial: Duration| (recent - recent / 8).max(initial);
        Self {
            allocation_per_buffer: decay(self.allocation_per_buffer, initial.allocation_per_buffer),
            chunk_write: decay(self.chunk_write, initial.chunk_write),
            draw_writes: decay(self.draw_writes, initial.draw_writes),
        }
    }
}

struct CityUploads {
    started: Instant,
    used: u64,
    written: u64,
    draw_payload: u64,
    draw_time: Duration,
    costs: CityUploadCosts,
    retry: bool,
    reclaiming: bool,
    cpu: Option<Duration>,
}

#[derive(Clone, Copy, serde::Serialize)]
pub(crate) struct CityUploadTiming {
    commit_cpu_ms: f64,
    submitted_payload_bytes: u64,
    retry: bool,
}

impl CityUploads {
    const GPU_LIMIT: u64 = 512 * 1024 * 1024;
    const FRAME_LIMIT: u64 = 4 * 1024 * 1024;
    const CHUNK: usize = 256 * 1024;
    const TIME: Duration = Duration::from_millis(2);

    fn fits_time(&self, now: Instant, cost: Duration) -> bool {
        // Frame-dependent draw writes still follow streaming. Give them time, and keep a
        // window for progress when a previous driver call took unusually long.
        let reserve = (cost + self.costs.draw_writes + Duration::from_micros(75))
            .min(Self::TIME - Duration::from_micros(300));
        now.duration_since(self.started) + reserve < Self::TIME
    }

    fn allocate<T>(&mut self, bytes: u64, buffers: u32, create: impl FnOnce() -> T) -> Option<T> {
        if bytes + Self::FRAME_LIMIT > Self::GPU_LIMIT.saturating_sub(self.used) {
            self.retry |= self.reclaiming || self.written != 0;
            return None;
        }
        let started = Instant::now();
        if !self.fits_time(started, self.costs.allocation_per_buffer * buffers) {
            self.retry = true;
            return None;
        }
        self.used += bytes;
        let result = create();
        let elapsed = started.elapsed();
        self.costs.allocation_per_buffer = self.costs.allocation_per_buffer.max(elapsed / buffers);
        if let Some(cpu) = &mut self.cpu { *cpu += elapsed; }
        Some(result)
    }

    fn write(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer, bytes: &[u8], uploaded: &mut usize) {
        if *uploaded == bytes.len() { return; }
        let started = self.cpu.is_some().then(Instant::now);
        while *uploaded < bytes.len() && self.written < Self::FRAME_LIMIT {
            let count = (bytes.len() - *uploaded).min(Self::CHUNK).min((Self::FRAME_LIMIT - self.written) as usize)
                .min(Self::GPU_LIMIT.saturating_sub(self.used) as usize);
            if count == 0 { break; }
            let write = Instant::now();
            if !self.fits_time(write, self.costs.chunk_write) { break; }
            queue.write_buffer(buffer, *uploaded as u64, &bytes[*uploaded..*uploaded + count]);
            self.costs.chunk_write = self.costs.chunk_write.max(write.elapsed());
            *uploaded += count;
            self.written += count as u64;
            self.used += count as u64;
        }
        self.retry |= *uploaded < bytes.len();
        if let Some(started) = started { *self.cpu.as_mut().unwrap() += started.elapsed(); }
    }

    // These frame-dependent buffers must be current when the draw is encoded.
    fn write_draw_buffer(&mut self, queue: &wgpu::Queue, buffer: &wgpu::Buffer, bytes: &[u8]) {
        let started = Instant::now();
        queue.write_buffer(buffer, 0, bytes);
        self.draw_payload += bytes.len() as u64;
        let elapsed = started.elapsed();
        self.draw_time += elapsed;
        self.costs.draw_writes = self.costs.draw_writes.max(self.draw_time);
        if let Some(cpu) = &mut self.cpu { *cpu += elapsed; }
    }
}

#[derive(serde::Serialize)]
pub(crate) struct CityRenderMemory {
    fixed_gpu_bytes: u64,
    resident_page_gpu_bytes: u64,
    resident_kit_gpu_bytes: u64,
    resident_plan_gpu_bytes: u64,
    submitted_upload_payload_bytes: u64,
    retiring_buffer_gpu_bytes: u64,
    shared_model_depth_gpu_bytes: u64,
    renderer_cpu_bytes: usize,
    decoded_kit_cpu_bytes: usize,
    pending_kit_jobs: usize,
    upload_retry: bool,
}

struct SubmittedCityGpu {
    // Upload admission uses the original streaming and retired-buffer budget.
    budget_bytes: u64,
    streamed_payload_bytes: u64,
    draw_payload_bytes: u64,
    _buffers: Vec<wgpu::Buffer>,
    done: Arc<AtomicBool>,
}

struct CityPlanGpu {
    revision: u64,
    buffers: MeshBuffers,
    uploaded: [usize; 2],
    used: Instant,
}

impl CityPlanGpu {
    fn gpu_bytes(&self) -> u64 {
        self.buffers.vertex_bytes + self.buffers.index_bytes
    }

    fn into_buffers(self) -> [wgpu::Buffer; 2] {
        [self.buffers.vertex, self.buffers.index]
    }
}

struct ModelLayer {
    dictionary_layout:wgpu::BindGroupLayout,
    packed_pipeline:wgpu::RenderPipeline,
    pipeline: wgpu::RenderPipeline,
    city_overview_pipeline: wgpu::RenderPipeline,
    city_pipeline: wgpu::RenderPipeline,
    opaque_city_pipeline: wgpu::RenderPipeline,
    city_uniforms: wgpu::Buffer,
    city_bindings: wgpu::BindGroup,
    city_batches: Vec<CityBatchDraw>,
    city_batch_uniforms: DrawBufferRows<CityBatchUniform>,
    materials: wgpu::BindGroup,
    depth: Option<([u32; 2], wgpu::TextureView)>,
    residents: HashMap<ModelKey, ResidentModel>,
    opening_details: HashSet<ModelKey>,
    visible: HashSet<ModelKey>,
    previous_visible: HashSet<ModelKey>,
    pending: HashSet<ModelKey>,
    failed: HashSet<ModelKey>,
    events: winit::event_loop::EventLoopProxy<crate::HostEvent>,
    city_override: Option<std::sync::Arc<[u8]>>,
    city_revision: u64,
    city_meshes: HashMap<ModelKey, ModelMesh>,
    city_loads: Option<Arc<ActiveCityLoads>>,
    city_upload_due: bool,
    city_submitted: Vec<SubmittedCityGpu>,
}

impl ModelLayer {
    const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, surface: &GroundSurface, grid:&wgpu::Buffer,
           events: winit::event_loop::EventLoopProxy<crate::HostEvent>) -> Self {
        let material_layout=layout(device,&[
            texture_entry(0,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array),
            sampler_entry(1),relief::height_binding(),
        ]);
        let materials=bind(device,&material_layout,&[tex_resource(0,&surface.city_materials),sampler_resource(1,&surface.repeat),buf_resource(2,grid)]);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label:Some("WWO landmarks and city materials"),
            source:wgpu::ShaderSource::Wgsl(format!("{}\n{}",concat!(include_str!("ground_frame.wgsl"),"\n",include_str!("landmark.wgsl")),
                include_str!("city_material.wgsl")).into()),
        });
        let city_layout=layout(device,&[entry(0,wgpu::ShaderStages::VERTEX,wgpu::BindingType::Buffer {
            ty:wgpu::BufferBindingType::Uniform, has_dynamic_offset:true, min_binding_size:None,
        })]);
        let batch_bytes=std::mem::size_of::<CityBatchUniform>() as u64;
        let city_uniforms=device.create_buffer(&wgpu::BufferDescriptor {
            label:Some("WWO city batch transforms"), size:batch_bytes*(city_models::MAX_RESIDENT*MODULES) as u64,
            usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false,
        });
        let city_bindings=bind(device,&city_layout,&[wgpu::BindGroupEntry{binding:0,
            resource:wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer:&city_uniforms,offset:0,size:std::num::NonZeroU64::new(batch_bytes),
        })}]);
        let dictionary_layout=layout(device,&[entry(1,wgpu::ShaderStages::VERTEX,wgpu::BindingType::Buffer {
            ty:wgpu::BufferBindingType::Storage{read_only:true},has_dynamic_offset:false,min_binding_size:None,
        })]);
        let pipeline=|vertex_entry,fragment_entry,instance_bytes,attributes:&[wgpu::VertexAttribute],groups:&[&wgpu::BindGroupLayout],blend| {
            let packed=vertex_entry=="packed_vertex";
            let words=wgpu::vertex_attr_array![0=>Uint32x2];
            let full=wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4];
            let stages=device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label:Some("WWO static model"),bind_group_layouts:groups,push_constant_ranges:&[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("WWO static models"), layout: Some(&stages), primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: Self::DEPTH, depth_write_enabled: true, depth_compare: wgpu::CompareFunction::Less,
                    stencil: Default::default(), bias: Default::default(),
                }),
                multisample: Default::default(), multiview: None, cache: None,
                vertex: wgpu::VertexState {
                    module: &shader, entry_point: Some(vertex_entry), compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: if packed {8} else {std::mem::size_of::<ModelVertex>() as u64},
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: if packed {&words} else {&full},
                    }, wgpu::VertexBufferLayout {
                        array_stride: instance_bytes,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes,
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader, entry_point: Some(fragment_entry), compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
            })
        };
        let city_pipeline_for = |fragment| pipeline("city_vertex",fragment,std::mem::size_of::<landmarks::FootprintModel>() as u64,
            &wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x3,5=>Float32x3],
            &[&material_layout,&city_layout],None);
        let city_pipeline = city_pipeline_for("model_fragment");
        let opaque_city_pipeline = city_pipeline_for("opaque_city_fragment");
        let model_pipeline=|fragment,blend| pipeline("model_vertex",fragment,std::mem::size_of::<ModelInstance>() as u64,
            &wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4],
            &[&material_layout],blend);
        let city_overview_pipeline=model_pipeline("city_overview_fragment",Some(wgpu::BlendState::ALPHA_BLENDING));
        let packed_pipeline=pipeline("packed_vertex","model_fragment",std::mem::size_of::<ModelInstance>() as u64,
            &wgpu::vertex_attr_array![3=>Float32x4,4=>Float32x4,5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4],
            &[&material_layout,&dictionary_layout],None);
        let pipeline=model_pipeline("model_fragment",None);
        Self { pipeline, packed_pipeline,dictionary_layout,city_overview_pipeline, city_pipeline, opaque_city_pipeline, city_uniforms, city_bindings, city_batches:Vec::new(),city_batch_uniforms:DrawBufferRows::new(),
            materials, depth: None, residents: HashMap::new(), opening_details: HashSet::new(), visible: HashSet::new(), previous_visible: HashSet::new(),
            pending: HashSet::new(), failed: HashSet::new(), events, city_override:None,city_revision:0,
            city_meshes:HashMap::new(),city_loads:None,city_upload_due:false,city_submitted:Vec::new() }
    }

    fn retire_city_gpu(&mut self, queue: &wgpu::Queue, buffers: Vec<wgpu::Buffer>, streamed_payload_bytes: u64, draw_payload_bytes: u64) {
        if buffers.is_empty() && streamed_payload_bytes == 0 && draw_payload_bytes == 0 { return; }
        let budget_bytes = buffers.iter().map(wgpu::Buffer::size).sum::<u64>() + streamed_payload_bytes;
        let done = Arc::new(AtomicBool::new(false));
        let completed = Arc::clone(&done);
        queue.on_submitted_work_done(move || completed.store(true, Ordering::Release));
        self.city_submitted.push(SubmittedCityGpu { budget_bytes, streamed_payload_bytes, draw_payload_bytes, _buffers:buffers, done });
    }

    fn maintain_city_gpu(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, now: Instant) {
        if !self.city_submitted.is_empty() {
            let _ = device.poll(wgpu::Maintain::Poll);
            let mut released_streaming_bytes = false;
            self.city_submitted.retain(|batch| {
                let done = batch.done.load(Ordering::Acquire);
                released_streaming_bytes |= done && batch.budget_bytes != 0;
                !done
            });
            self.city_upload_due |= released_streaming_bytes;
        }
        let expired = self.residents.iter().filter(|(key, resident)| key.is_city() && !self.opening_details.contains(key) && !self.visible.contains(key)
            && now.saturating_duration_since(resident.last_drawn) >= city_models::PAGE_RETENTION)
            .map(|(&key, _)| key).collect::<Vec<_>>();
        let buffers = expired.into_iter().filter_map(|key| self.residents.remove(&key))
            .flat_map(ResidentModel::into_buffers).collect();
        self.retire_city_gpu(queue, buffers, 0, 0);
    }

    fn idle(&mut self, now: Instant) {
        for (key, model) in &mut self.residents {
            if key.is_city() && self.visible.contains(key) { model.last_drawn = now; }
        }
        self.visible.clear();
        self.city_meshes.clear();
        self.city_upload_due = false;
    }

    fn prepare(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2], models: &[VisibleModel],
        mpp:f32, uploads:&mut CityUploads, cold:Option<&crate::cold_scene::Scene>)
    {
        let now = Instant::now();
        self.city_batches.clear();
        self.city_batch_uniforms.begin_frame();
        std::mem::swap(&mut self.visible, &mut self.previous_visible);
        self.visible.extend(models.iter().filter(|model| model.lod_range[0] < model.lod_range[1]
            || model.city_page.is_some()).map(|model| model.key));
        for city in models.iter().filter_map(|model|model.city_page.as_ref()).filter(|city|city.preload) {
            self.visible.extend(city.geometry.instances.iter().enumerate().filter(|(_,rows)|!rows.is_empty())
                .map(|(module,_)|ModelKey::city_detail(city.kit,module)));
        }
        self.residents.retain(|key, model| {
            if key.is_city() && self.previous_visible.contains(key) && !self.visible.contains(key) { model.last_drawn = now; }
            self.visible.contains(key) || key.is_city() || self.opening_details.contains(key)
        });
        self.previous_visible.clear();
        self.city_meshes.retain(|key, _| self.visible.contains(key));
        for (key, resident) in &mut self.residents {
            resident.transforms.begin_frame();
            resident.transforms.dirty = !key.is_city();
        }
        if mpp>=150. && models.is_empty() && !cold.is_some_and(crate::cold_scene::Scene::visible) {
            self.depth = None;
            return;
        }
        if self.depth.as_ref().is_none_or(|(previous, _)| *previous != size) {
            let [width, height] = size;
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("WWO static model depth"), size: extent([width, height, 1]), mip_level_count: 1,
                sample_count: 1, dimension: wgpu::TextureDimension::D2, format: Self::DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT, view_formats: &[],
            });
            self.depth = Some((size, texture.create_view(&Default::default())));
        }
        let mut kits = self.city_meshes.keys().copied().collect::<Vec<_>>();
        kits.sort_unstable_by_key(|key| key.model());
        for key in kits {
            let mesh = self.city_meshes.remove(&key).unwrap();
            if !self.stage_city_mesh(device, queue, key, &mesh, uploads, now) {
                self.city_meshes.insert(key, mesh);
            }
        }
        for model in models {
            let key = model.key;
            if let Some(city)=&model.city_page {
                if !self.stage_city_mesh(device,queue,key,&city.geometry.mesh,uploads,now) { continue; }
                if city.preload {
                    self.stage_city_instances(device,queue,key,&city.geometry.instances,uploads);
                }
            }
            let lod_range=self.lod_range(model);
            if let Some(resident) = self.residents.get_mut(&key).filter(|resident| resident.mesh_ready()) {
                let city_material = model.city_page.as_ref().filter(|city|city.kit.is_none()).map_or(0., |city|
                    if city.paris {2.} else {1.});
                if let Some(city)=model.city_page.as_ref().filter(|city|city.preload) {
                    if lod_range[0] > MIN_MODEL_RANK {
                        // The affine map bounds the projected length of any horizontal metre.
                        let [east, _, south, _] = model.clip_from_model;
                        let [half_width, half_height] = size.map(|v| v as f32 * 0.5);
                        let pixels_per_metre = (east[0].hypot(south[0]) * half_width)
                            .hypot(east[1].hypot(south[1]) * half_height);
                        for (module,batch) in city.batches.iter().enumerate().filter_map(|(i,b)|b.as_ref().map(|b|(i,b))) {
                            let [x,y,z]=batch.inverse_size;
                            self.city_batch_uniforms.push(CityBatchUniform {
                                clip_from_page:model.clip_from_model,fit:batch.fit,
                                inverse_size_and_opacity:[x,y,z,lod_range[0]],
                                material:[city_material,mpp,0.,0.],padding:[0;24],
                            });
                            self.city_batches.push(CityBatchDraw {page:key,kit:ModelKey::city_detail(city.kit,module),
                                module, instances:batch.instances.clone(),
                                depth_pixels:batch.max_depth.map(|depth| depth * z * pixels_per_metre),
                                opaque:lod_range[0] > MAX_MODEL_RANK });
                        }
                        resident.last_drawn=now;
                    }
                }
                if lod_range[0]<lod_range[1] && lod_range[0]<=MAX_MODEL_RANK && lod_range[1]>MIN_MODEL_RANK {
                    let overview = model.city_page.as_ref().map(|city| city.overview_indices.clone());
                    if overview.as_ref().is_some_and(|indices| indices.is_empty()) { continue; }
                    let [low,high]=lod_range;
                    let waterline=f32::from(u8::from(key.clips_at_waterline()));
                    let [x,y,z]=model.model_scale;
                    // Draw-only sites use the same authored material as pickable
                    // landmarks. The asset kind is independent of the hit target.
                    // This is a shading tag, never a texture or city batch index.
                    const AUTHORED_LANDMARK: f32 = -1.;
                    let material = if key.is_landmark() {
                        AUTHORED_LANDMARK
                    } else {city_material};
                    resident.overview_indices = overview;
                    resident.transforms.push(ModelInstance{clip_from_model:model.clip_from_model,
                        style:[low,high,waterline,material],scale_and_mpp:[x,y,z,mpp]});
                    resident.last_drawn = now;
                }
            }
        }
        if self.city_batch_uniforms.dirty {
            uploads.write_draw_buffer(queue, &self.city_uniforms, bytemuck::cast_slice(self.city_batch_uniforms.visible()));
        }
        let mut city_jobs = self.pending.iter().filter(|key| key.is_city()).count() + self.city_meshes.len();
        // A missing key in the resident map must never trigger a zoom-time decode.
        for &key in self.visible.iter().take_while(|_| cold.is_none()) {
            if self.residents.get(&key).is_some_and(ResidentModel::mesh_ready) || (key.is_city() && city_jobs >= 6)
                || key.is_city_page() || self.city_meshes.contains_key(&key)
                || self.failed.contains(&key) || !self.pending.insert(key) {continue;}
            let events = self.events.clone();
            let revision=if key.is_city() {self.city_revision}else{0};
            let bytes=self.city_override.clone().filter(|_|key.is_city());
            let memory = if key.is_city() { CityLoadMemory::start(self.city_loads.as_ref()) } else { None };
            let created = std::thread::Builder::new().name("WWO model loading".into()).spawn(move || {
                let result = landmarks::decode(key, bytes.as_deref(), memory.as_deref());
                if let Some(memory) = &memory {
                    memory.queued(result.as_ref().map_or(0, city_models::model_mesh_bytes));
                }
                let _ = events.send_event(crate::HostEvent::Model(revision, key, result, memory));
            });
            if let Err(error) = created {
                self.pending.remove(&key);
                self.failed.insert(key);
                let _ = self.events.send_event(crate::HostEvent::Model(revision,key,Err(error),None));
            } else {
                city_jobs += usize::from(key.is_city());
            }
        }
        for (key, resident) in self.residents.iter_mut().filter(|(_, model)| !model.transforms.visible().is_empty()) {
            let transforms = bytemuck::cast_slice(resident.transforms.visible());
            let resized = transforms.len() as u64 > resident.instance_buffer.size();
            if resized {
                resident.instance_buffer = Self::instance_buffer(device, transforms.len().next_power_of_two() as u64);
            }
            if key.is_city() {
                if resized || resident.transforms.dirty {
                    uploads.write_draw_buffer(queue, &resident.instance_buffer, transforms);
                }
            } else {
                queue.write_buffer(&resident.instance_buffer, 0, transforms);
            }
        }
    }

    fn lod_range(&self,model:&VisibleModel)->[f32;2] {
        if let Some(city)=&model.city_page {
            if !self.residents.get(&model.key).is_some_and(ResidentModel::detail_ready)
                || city.batches.iter().enumerate().any(|(i,batch)|batch.is_some()
                    && !self.residents.get(&ModelKey::city_detail(city.kit,i)).is_some_and(ResidentModel::mesh_ready)) {
                return [0.,model.lod_range[1]];
            }
        }
        if let Some((key,opacity))=model.alternate {
            if !self.residents.get(&key).is_some_and(ResidentModel::mesh_ready) {return [0.,opacity];}
        }
        model.lod_range
    }

    fn instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("WWO static model instances"), size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
        })
    }

    fn complete(&mut self, device: &wgpu::Device, key: ModelKey, model: io::Result<ModelMesh>) -> io::Result<()> {
        self.pending.remove(&key);
        if key.is_city() && !self.visible.contains(&key) { return Ok(()); }
        let model = model.inspect_err(|_| { self.failed.insert(key); })?;
        if !self.visible.contains(&key) { return Ok(()); }
        if key.is_city() { self.city_meshes.insert(key, model); }
        else { self.upload(device,key,&model); }
        Ok(())
    }

    fn upload(&mut self, device:&wgpu::Device, key:ModelKey, model:&ModelMesh) {
        self.upload_batch(device, std::iter::once((key,model)),|bytes|{
            Ok((device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label:Some("WWO static model geometry"), contents:&bytes,
                usage:wgpu::BufferUsages::VERTEX|wgpu::BufferUsages::INDEX|wgpu::BufferUsages::STORAGE,
            }),()))
        }).expect("standalone mesh upload");
    }

    // Opening meshes have the same lifetime. One allocation avoids a power-of-two
    // reservation per vertex/index buffer and keeps every index mesh-local.
    fn upload_batch<'a,T>(&mut self,device:&wgpu::Device,models:impl Iterator<Item=(ModelKey,&'a ModelMesh)>,
        allocate:impl FnOnce(Vec<u8>)->io::Result<(wgpu::Buffer,T)>)->io::Result<T> {
        let mut bytes=Vec::<u8>::new();
        let mut draws=Vec::new();
        // Positions repeat across seams. Shading repeats across faces.
        // Keep both as original f32 words at absolute offsets in this arena.
        let mut points=HashMap::<[u32;3],u32>::new();
        let mut shades=HashMap::<[u32;7],u32>::new();
        for (key,model) in models {
            let mut append=|src:&[u8]| {
                let at=bytes.len();
                bytes.extend_from_slice(src);
                bytes.resize(bytes.len().next_multiple_of(4),0);
                at as u64..bytes.len() as u64
            };
            // Merge only bit-identical vertices. Preserve every triangle, all
            // material seams, and the original index ranges used by facade LOD.
            let mut vertices=Vec::new();
            let mut unique=HashMap::<[u32;10],u32>::new();
            let indices:Vec<u32>=model.indices.iter().map(|&i|{
                let vertex=model.vertices[i as usize];
                *unique.entry(bytemuck::cast(vertex)).or_insert_with(||{
                    vertices.push(vertex);
                    (vertices.len()-1) as u32
                })
            }).collect();
            let (index_format,indices)=if vertices.len()<=65536 {
                let short:Vec<u16>=indices.into_iter().map(|i|i as u16).collect();
                (wgpu::IndexFormat::Uint16,append(bytemuck::cast_slice(&short)))
            } else {
                (wgpu::IndexFormat::Uint32,append(bytemuck::cast_slice(&indices)))
            };
            let vertices=if key.is_city() {
                append(bytemuck::cast_slice(&vertices))
            } else {
                let pairs:Vec<[u32;2]>=vertices.into_iter().map(|v| {
                    let data:[u32;10]=bytemuck::cast(v);
                    let point:[u32;3]=data[..3].try_into().unwrap();
                    let shade:[u32;7]=data[3..].try_into().unwrap();
                    let p=*points.entry(point).or_insert_with(|| (append(bytemuck::bytes_of(&point)).start/4) as u32);
                    let s=*shades.entry(shade).or_insert_with(|| (append(bytemuck::bytes_of(&shade)).start/4) as u32);
                    [p,s]
                }).collect();
                append(bytemuck::cast_slice(&pairs))
            };
            draws.push((key,model,vertices,indices,index_format));
        }
        let (arena,result)=allocate(bytes)?;
        let dictionary=bind(device,&self.dictionary_layout,&[buf_resource(1,&arena)]);
        for (key,model,vertex_range,index_range,index_format) in draws {
            let mesh_uploaded=[(vertex_range.end-vertex_range.start) as usize,(index_range.end-index_range.start) as usize];
            self.residents.insert(key, ResidentModel {
                dictionary:(!key.is_city()).then(||dictionary.clone()),
                vertices:arena.clone(),indices:arena.clone(),index_format,vertex_range,index_range,
                facade_lod: model.facade_lod,
                count: model.indices.len() as u32, instance_buffer: Self::instance_buffer(device, std::mem::size_of::<ModelInstance>() as u64),
                transforms: DrawBufferRows::new(), overview_indices:None,city_instances:None,last_drawn: Instant::now(),
                mesh_uploaded,
                instances_uploaded:[0;MODULES],
            });
        }
        Ok(result)
    }

    fn stage_city_mesh(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: ModelKey,
        mesh: &ModelMesh, uploads: &mut CityUploads, now: Instant) -> bool
    {
        let vertices = bytemuck::cast_slice::<_, u8>(&mesh.vertices);
        let indices = bytemuck::cast_slice::<_, u8>(&mesh.indices);
        let instance_bytes = size_of::<ModelInstance>() as u64;
        if !self.residents.contains_key(&key) {
            let buffer = |size, usage| device.create_buffer(&wgpu::BufferDescriptor {
                label:Some("WWO streamed city mesh"),size,usage:usage|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false,
            });
            let bytes = (vertices.len() + indices.len()) as u64 + instance_bytes;
            let Some(resident) = uploads.allocate(bytes, 3, || ResidentModel {
                dictionary:None,
                vertex_range:0..vertices.len() as u64,index_range:0..indices.len() as u64,
                index_format:wgpu::IndexFormat::Uint32,
                vertices:buffer(vertices.len() as u64,wgpu::BufferUsages::VERTEX),
                indices:buffer(indices.len() as u64,wgpu::BufferUsages::INDEX),
                facade_lod: mesh.facade_lod,
                count:mesh.indices.len() as u32,instance_buffer:Self::instance_buffer(device,instance_bytes),
                transforms:DrawBufferRows::new(),overview_indices:None,city_instances:None,
                last_drawn:now,mesh_uploaded:[0;2],instances_uploaded:[0;MODULES],
            }) else { return false; };
            self.residents.insert(key, resident);
        }
        let resident = self.residents.get_mut(&key).unwrap();
        uploads.write(queue, &resident.vertices, vertices, &mut resident.mesh_uploaded[0]);
        uploads.write(queue, &resident.indices, indices, &mut resident.mesh_uploaded[1]);
        resident.mesh_ready()
    }

    fn stage_city_instances(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: ModelKey,
        instances: &[Vec<landmarks::FootprintModel>;MODULES], uploads: &mut CityUploads)
    {
        let resident = self.residents.get_mut(&key).unwrap();
        if resident.city_instances.is_none() {
            let bytes = instances.each_ref().map(|rows| std::mem::size_of_val(rows.as_slice()) as u64);
            let buffers = bytes.iter().filter(|&&size| size != 0).count() as u32;
            resident.city_instances = if buffers == 0 {
                Some(bytes.map(|_| None))
            } else {
                uploads.allocate(bytes.iter().sum(), buffers, || {
                    bytes.map(|size| (size > 0).then(|| Self::instance_buffer(device, size)))
                })
            };
        }
        for (module, buffer) in resident.city_instances.iter().flatten().enumerate() {
            if let Some(buffer) = buffer {
                uploads.write(queue, buffer, bytemuck::cast_slice(&instances[module]), &mut resident.instances_uploaded[module]);
            }
        }
    }

    fn draw(&self, encoder: &mut wgpu::CommandEncoder, image: &wgpu::TextureView,
        cold: Option<&crate::cold_scene::Scene>, meshes: &crate::glb_cold_loader::ColdMeshes, queries: Option<&wgpu::QuerySet>, grid:&wgpu::BindGroup, tilted:bool,
        marked:Option<(&wgpu::RenderPipeline,&wgpu::BindGroup)>) {
        let Some((_, depth)) = &self.depth else { return; };
        if self.residents.is_empty() && cold.is_none() { return; }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("WWO static models"), color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: image, resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth, depth_ops: Some(wgpu::Operations { load: if tilted {wgpu::LoadOp::Load} else {wgpu::LoadOp::Clear(1.)}, store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }), occlusion_query_set: queries, timestamp_writes: None,
        });
        for (city, pipeline) in [(false,&self.pipeline),(true,&self.city_overview_pipeline)] {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0,&self.materials,&[]);
            for model in self.residents.values().filter(|model| model.overview_indices.is_some()==city
                && !model.transforms.visible().is_empty()) {
                if let Some(group)=&model.dictionary {
                    pass.set_pipeline(&self.packed_pipeline);
                    pass.set_bind_group(1,group,&[]);
                } else {
                    pass.set_pipeline(pipeline);
                }
                pass.set_vertex_buffer(0, model.vertices.slice(model.vertex_range.clone()));
                pass.set_vertex_buffer(1, model.instance_buffer.slice(..));
                pass.set_index_buffer(model.indices.slice(model.index_range.clone()), model.index_format);
                let count = model.facade_lod.map_or(model.count, |lod| lod.start);
                let indices = model.overview_indices.clone().unwrap_or(0..count);
                pass.draw_indexed(indices, 0, 0..model.transforms.visible().len() as u32);
            }
        }
        if !self.city_batches.is_empty() {
            pass.set_pipeline(&self.city_pipeline);
            let mut opaque = false;
            for (slot,batch) in self.city_batches.iter().enumerate() {
                if opaque != batch.opaque {
                    opaque = batch.opaque;
                    pass.set_pipeline(if opaque { &self.opaque_city_pipeline } else { &self.city_pipeline });
                }
                let kit=&self.residents[&batch.kit];
                let page=&self.residents[&batch.page];
                let instances=page.city_instances.as_ref().unwrap()[batch.module].as_ref().unwrap();
                pass.set_bind_group(1,&self.city_bindings,&[(slot*std::mem::size_of::<CityBatchUniform>()) as u32]);
                pass.set_vertex_buffer(0,kit.vertices.slice(kit.vertex_range.clone()));
                pass.set_vertex_buffer(1,instances.slice(..));
                pass.set_index_buffer(kit.indices.slice(kit.index_range.clone()),kit.index_format);
                for (i, run) in batch.instances.iter().take_while(|run| !run.is_empty()).enumerate() {
                    pass.draw_indexed(batch.indices(kit, i), 0, run.clone());
                }
            }
        }
        if let Some(scene) = cold { scene.draw_visible_instances(&mut pass, grid, meshes,queries.is_some(),marked); }
    }
}

fn layout(device:&wgpu::Device,entries:&[wgpu::BindGroupLayoutEntry])->wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor{label:None,entries})
}
fn entry(binding:u32,visibility:wgpu::ShaderStages,ty:wgpu::BindingType)->wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {binding,visibility,ty,count:None}
}
fn uniform(binding:u32,stage:wgpu::ShaderStages)->wgpu::BindGroupLayoutEntry {
    entry(binding,stage,wgpu::BindingType::Buffer {ty:wgpu::BufferBindingType::Uniform,
          has_dynamic_offset:false,min_binding_size:None})
}
fn texture_entry(binding:u32,kind:wgpu::TextureSampleType,dim:wgpu::TextureViewDimension)->wgpu::BindGroupLayoutEntry {
    entry(binding,wgpu::ShaderStages::FRAGMENT,wgpu::BindingType::Texture {sample_type:kind,view_dimension:dim,multisampled:false})
}
fn sampled(binding:u32)->wgpu::BindGroupLayoutEntry {
    texture_entry(binding,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2)
}
fn sampler_entry(binding:u32)->wgpu::BindGroupLayoutEntry {
    entry(binding,wgpu::ShaderStages::FRAGMENT,wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering))
}
fn tex_resource(binding:u32,texture:&wgpu::TextureView)->wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry{binding,resource:wgpu::BindingResource::TextureView(texture)}
}
fn sampler_resource(binding:u32,sampler:&wgpu::Sampler)->wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry{binding,resource:wgpu::BindingResource::Sampler(sampler)}
}
fn buf_resource(binding:u32,buffer:&wgpu::Buffer)->wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry{binding,resource:buffer.as_entire_binding()}
}
fn bind(device:&wgpu::Device,layout:&wgpu::BindGroupLayout,entries:&[wgpu::BindGroupEntry<'_>])->wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor{label:None,layout,entries})
}
fn buffer(device:&wgpu::Device,size:usize)->wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor{label:None,size:size as u64,usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false})
}
fn create_texture(device:&wgpu::Device,size:[u32;3],format:wgpu::TextureFormat)->wgpu::Texture {
    create_texture_mips(device,size,format,1)
}
// Glyph atlases use white ink. Color comes from the HUD vertices.
fn glyph_alpha(pixels: &[u8]) -> Vec<u8> {
    pixels.chunks_exact(4).map(|pixel| pixel[3]).collect()
}

// One allocation, independent 2D views. Keep the original glyph pixels
// and normalize UVs against the actual row count of the growing array.
fn glyph_views(device:&wgpu::Device,queue:&wgpu::Queue,layout:&wgpu::BindGroupLayout,
               sampler:&wgpu::Sampler,alpha:&[u8],rows:u32)->(wgpu::Texture,wgpu::BindGroup,wgpu::BindGroup) {
    let w=crate::formal_ui::HUD_TYPE_WIDTH;
    let texture=create_texture(device,[w,rows,2],wgpu::TextureFormat::R8Unorm);
    let h=crate::formal_ui::PACKED_TYPE_HEIGHT;
    write_texture(queue,&texture,[w,h,1],1,&alpha[..(w*h) as usize]);
    let bind_layer=|layer| {
        let view=texture.create_view(&wgpu::TextureViewDescriptor {
            dimension:Some(wgpu::TextureViewDimension::D2),
            base_array_layer:layer,array_layer_count:Some(1),..Default::default()
        });
        bind(device,layout,&[tex_resource(0,&view),sampler_resource(1,sampler)])
    };
    let hud=bind_layer(0);
    let country=bind_layer(1);
    crate::formal_ui::system_glyphs::reset_uploads();
    crate::ui::country_labels::fonts::reset_uploads();
    (texture,hud,country)
}

struct OpeningArt {
    source: Raster,
    binding: Option<wgpu::BindGroup>,
}
impl OpeningArt {
    fn new(source: Raster) -> Self { Self {source,binding:None} }
    fn prepare(&mut self, used:bool, device:&wgpu::Device, queue:&wgpu::Queue,
               layout:&wgpu::BindGroupLayout,sampler:&wgpu::Sampler)->io::Result<()> {
        if !used { self.binding=None; }
        else if self.binding.is_none() {
            let texture=upload_ui_texture(device,queue,&self.source)?;
            self.binding=Some(bind(device,layout,&[
                tex_resource(0,&texture.create_view(&Default::default())),sampler_resource(1,sampler),
            ]));
        }
        Ok(())
    }
    fn group(&self)->&wgpu::BindGroup { self.binding.as_ref().expect("visible opening art") }
}

fn upload_ui_texture(device:&wgpu::Device,queue:&wgpu::Queue,image:&Raster)->io::Result<wgpu::Texture> {
    let [width,height]=image.size;
    let limit=device.limits().max_texture_dimension_2d;
    if image.size.into_iter().any(|dimension|dimension==0||dimension>limit) {
        return Err(io::Error::other(format!("UI texture dimensions {width}x{height} must be within 1..={limit} pixels")));
    }
    if image.pixels.len() as u64 != u64::from(width)*u64::from(height)*4 {
        return Err(io::Error::other("Invalid UI texture RGBA byte count"));
    }
    if let Some(texture) = blocks::art(device, queue, image) {
        return Ok(texture);
    }
    let texture=create_texture(device,[width,height,1],wgpu::TextureFormat::Rgba8Unorm);
    write_texture(queue,&texture,[width,height,1],4,&image.pixels);
    Ok(texture)
}

fn checked_surface_size(device:&wgpu::Device,size:[u32;2])->io::Result<[u32;2]> {
    let size=size.map(|dimension|dimension.max(1));
    let limit=device.limits().max_texture_dimension_2d;
    if size.into_iter().any(|dimension|dimension>limit) {
        return Err(Diagnostic::error("GPU_VIEWPORT_INVALID", "render", "renderer.configure",
            "窗口尺寸超过显卡支持的渲染上限。", "Surface dimensions exceed the device texture limit")
            .with_actual(format!("{}x{}",size[0],size[1]))
            .with_expected(format!("1..={limit} pixels per side")).into_io());
    }
    Ok(size)
}

fn material_texture(device:&wgpu::Device,queue:&wgpu::Queue,art:Raster)->wgpu::TextureView {
    let [width,height]=art.size;
    let levels=width.min(height).ilog2()+1;
    let texture=create_texture_mips(device,[width,height,1],wgpu::TextureFormat::Rgba8Unorm,levels);
    let mut pixels=art.pixels;
    for level in 0..levels {
        let [w,h]=[width>>level,height>>level];
        write_texture_mip(queue,&texture,[w,h,1],4,&pixels,level);
        if level+1<levels {pixels=downsample_rgba(&pixels,w,h);}
    }
    texture.create_view(&Default::default())
}

fn surface_materials(device:&wgpu::Device,queue:&wgpu::Queue)->io::Result<wgpu::TextureView> {
    const LAYERS:u32=12;
    let art=crate::decode_rgba(&include_bytes!("surface-materials.png")[..])?;
    let [side,height]=art.size;
    if !side.is_power_of_two() || height!=side*LAYERS {
        return Err(io::Error::other("Invalid WWO surface material layers"));
    }
    Ok(upload_array_mips(device,queue,side,LAYERS,art.pixels))
}

const TERRAIN_PBR_LAYERS:u32=14;

fn upload_array_mips(device:&wgpu::Device,queue:&wgpu::Queue,side:u32,layers:u32,pixels:Vec<u8>)->wgpu::TextureView {
    array_mips(device,queue,side,layers,pixels).create_view(&wgpu::TextureViewDescriptor{
        dimension:Some(wgpu::TextureViewDimension::D2Array),..Default::default()})
}

fn array_mips(device:&wgpu::Device,queue:&wgpu::Queue,side:u32,layers:u32,mut pixels:Vec<u8>)->wgpu::Texture {
    let levels=side.ilog2()+1;
    let bc=side>=4 && blocks::supported(device);
    let format=if bc {wgpu::TextureFormat::Bc3RgbaUnorm} else {wgpu::TextureFormat::Rgba8Unorm};
    let texture=create_texture_mips(device,[side,side,layers],format,levels);
    for level in 0..levels {
        let width=side>>level;
        if bc { blocks::write(queue,&texture,[width,width,layers],&pixels,level,0); }
        else { write_texture_mip(queue,&texture,[width,width,layers],4,&pixels,level); }
        if level+1<levels {
            pixels=pixels.chunks_exact((width*width*4) as usize)
                .flat_map(|layer|downsample_rgba(layer,width,width)).collect();
        }
    }
    texture
}

fn read_pbr_array(path:&Path)->io::Result<Raster> {
    let bytes=std::fs::read(path)?;
    let art=crate::decode_rgba(bytes.as_slice())?;
    let [side,height]=art.size;
    if !side.is_power_of_two() || height!=side*TERRAIN_PBR_LAYERS {
        return Err(io::Error::other(format!("Invalid PBR terrain strip dimensions {}x{} in {}",side,height,path.display())));
    }
    Ok(art)
}

fn upload_pbr_pair(device:&wgpu::Device,queue:&wgpu::Queue,mut albedo:Raster,detail:Raster)
    ->io::Result<(wgpu::TextureView,wgpu::TextureView)> {
    let side=albedo.size[0];
    if side==detail.size[0] && device.limits().max_texture_array_layers>=2*TERRAIN_PBR_LAYERS {
        // Two views of one allocation avoid rounding each half up
        // independently. Preserve every packed channel and mip.
        albedo.pixels.extend(detail.pixels);
        let texture=array_mips(device,queue,side,2*TERRAIN_PBR_LAYERS,albedo.pixels);
        let view=|first|texture.create_view(&wgpu::TextureViewDescriptor{
            dimension:Some(wgpu::TextureViewDimension::D2Array),
            base_array_layer:first,array_layer_count:Some(TERRAIN_PBR_LAYERS),
            ..Default::default()});
        return Ok((view(0),view(TERRAIN_PBR_LAYERS)));
    }
    return Ok((upload_array_mips(device,queue,side,TERRAIN_PBR_LAYERS,albedo.pixels),
        upload_array_mips(device,queue,detail.size[0],TERRAIN_PBR_LAYERS,detail.pixels)));
}

fn load_pbr_terrain_arrays(device:&wgpu::Device,queue:&wgpu::Queue,root:&Path)->io::Result<(wgpu::TextureView,wgpu::TextureView)> {
    let albedo_path=root.join("materials/terrain_albedo_height.png");
    let detail_path=root.join("materials/terrain_normal_rough_ao.png");
    if albedo_path.is_file() && detail_path.is_file() {
        match (read_pbr_array(&albedo_path),read_pbr_array(&detail_path)) {
            (Ok(albedo),Ok(detail))=>return upload_pbr_pair(device,queue,albedo,detail),
            (Err(e),_)|(_,Err(e))=>eprintln!("WWO warning: failed reading data/materials PBR pack ({e}); using fallback"),
        }
    }
    let fallback=crate::decode_rgba(&include_bytes!("surface-materials.png")[..])?;
    let [side,_]=fallback.size;
    let layer_bytes=(side*side*4) as usize;
    let mut albedo_pixels=Vec::with_capacity(layer_bytes*TERRAIN_PBR_LAYERS as usize);
    for i in 0..TERRAIN_PBR_LAYERS as usize {
        let src=(i.min(11))*layer_bytes;
        albedo_pixels.extend_from_slice(&fallback.pixels[src..src+layer_bytes]);
    }
    let albedo=upload_array_mips(device,queue,side,TERRAIN_PBR_LAYERS,albedo_pixels);
    let mut detail_pixels=Vec::with_capacity(4*TERRAIN_PBR_LAYERS as usize);
    for _ in 0..TERRAIN_PBR_LAYERS {
        detail_pixels.extend_from_slice(&[128,128,200,255]);
    }
    let detail=upload_array_mips(device,queue,1,TERRAIN_PBR_LAYERS,detail_pixels);
    Ok((albedo,detail))
}
fn create_texture_mips(device:&wgpu::Device,size:[u32;3],format:wgpu::TextureFormat,levels:u32)->wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label:Some("WWO map inputs"),size:extent(size),mip_level_count:levels,sample_count:1,dimension:wgpu::TextureDimension::D2,
        format,usage:wgpu::TextureUsages::COPY_DST|wgpu::TextureUsages::TEXTURE_BINDING,view_formats:&[]
    })
}
fn extent([width,height,depth_or_array_layers]:[u32;3])->wgpu::Extent3d {wgpu::Extent3d{width,height,depth_or_array_layers}}

fn offscreen_texture(device:&wgpu::Device,[width,height]:[u32;2])->wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label:Some("WWO offscreen frame"),size:extent([width,height,1]),mip_level_count:1,
        sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba8Unorm,
        usage:wgpu::TextureUsages::RENDER_ATTACHMENT|wgpu::TextureUsages::COPY_SRC,view_formats:&[],
    })
}
fn write_texture(queue:&wgpu::Queue,tex:&wgpu::Texture,[w,h,layers]:[u32;3],channels:u32,bytes:&[u8]) {
    write_texture_mip(queue,tex,[w,h,layers],channels,bytes,0);
}
fn write_texture_mip(queue:&wgpu::Queue,tex:&wgpu::Texture,size:[u32;3],channels:u32,bytes:&[u8],level:u32) {
    write_texture_region(queue, tex, size, channels, bytes, level, wgpu::Origin3d::ZERO);
}
fn write_texture_region(queue: &wgpu::Queue, tex: &wgpu::Texture, [w, h, layers]: [u32; 3],
                        channels: u32, bytes: &[u8], level: u32, origin: wgpu::Origin3d) {
    let stamp=crate::map_timing::timer();
    queue.write_texture(wgpu::TexelCopyTextureInfo {texture:tex,mip_level:level,origin,aspect:wgpu::TextureAspect::All},
        bytes,wgpu::TexelCopyBufferLayout {offset:0,bytes_per_row:Some(w*channels),rows_per_image:Some(h)},extent([w,h,layers]));
    crate::map_timing::upload(stamp,bytes.len());
}

fn globe_group(device:&wgpu::Device, layout:&wgpu::BindGroupLayout, view:&wgpu::Buffer,
    linear:&wgpu::Sampler, wrap:&wgpu::Sampler, palette:&wgpu::Buffer, textures:&[wgpu::TextureView;8]) -> wgpu::BindGroup {
    let [scenario, flags, poses, chart, ocean, terrain, detail, index] = textures;
    bind(device, layout, &[buf_resource(0,view),sampler_resource(1,linear),sampler_resource(2,wrap),
        buf_resource(3,palette),tex_resource(4,scenario),tex_resource(5,flags),tex_resource(6,poses),
        tex_resource(7,chart),tex_resource(8,ocean),tex_resource(10,terrain),tex_resource(11,detail),tex_resource(12,index)])
}

fn changed_ranges<const UNIT: usize>(previous: &[u8], bytes: &[u8],
                                     mut changed: impl FnMut(Range<usize>)) -> bool {
    debug_assert_eq!(bytes.len() % UNIT, 0);
    if previous == bytes { return false; }
    if previous.len() != bytes.len() {
        if !bytes.is_empty() { changed(0..bytes.len()); }
        return true;
    }

    let mut start = None;
    for (index, (old, new)) in previous.chunks_exact(UNIT).zip(bytes.chunks_exact(UNIT)).enumerate() {
        let offset = index * UNIT;
        if old != new {
            start.get_or_insert(offset);
        } else if let Some(first) = start.take() {
            changed(first..offset);
        }
    }
    if let Some(first) = start {
        changed(first..bytes.len());
    }
    true
}

pub struct CloseSample {
    extent:[f32;4],
    image:Raster,
}

impl CloseSample {
    pub fn read(manifest:&Path)->io::Result<Self> {
        #[derive(serde::Deserialize)]
        struct Manifest {extent:[f32;4],image:PathBuf}
        let Manifest{extent,image}=serde_json::from_reader(File::open(manifest)?)?;
        let [west,south,east,north]=extent;
        if !(-180.<=west && west<east && east<=180. && -90.<=south && south<north && north<=90.) {
            return Err(io::Error::other("Invalid close terrain sample extent"));
        }
        let image=crate::decode_rgba(File::open(manifest.with_file_name(image))?)?;
        if image.size.iter().any(|&side| !(8..=2048).contains(&side) || side%8!=0) {
            return Err(io::Error::other("Close terrain sample dimensions must be multiples of eight, up to 2048"));
        }
        Ok(Self{extent,image})
    }

    fn upload(sample:Option<Self>,device:&wgpu::Device,queue:&wgpu::Queue)->(wgpu::TextureView,wgpu::Buffer) {
        let bounds=buffer(device,std::mem::size_of::<[f32;4]>());
        let texture=if let Some(Self{extent,image})=sample {
            queue.write_buffer(&bounds,0,bytemuck::bytes_of(&extent));
            let [mut width,mut height]=image.size;
            let texture=create_texture_mips(device,[width,height,1],wgpu::TextureFormat::Rgba8Unorm,4);
            let mut pixels=image.pixels;
            for level in 0..4 {
                write_texture_mip(queue,&texture,[width,height,1],4,&pixels,level);
                if level==3 { break; }
                pixels=downsample_rgba(&pixels,width,height);
                width/=2;
                height/=2;
            }
            texture
        }else{
            create_texture(device,[1,1,1],wgpu::TextureFormat::Rgba8Unorm)
        };
        (texture.create_view(&Default::default()),bounds)
    }
}

fn downsample_rgba(pixels:&[u8],width:u32,height:u32)->Vec<u8> {
    // Mip extents round down, even when the source has an odd edge.
    let [next_width,next_height]=[(width/2).max(1),(height/2).max(1)];
    let mut reduced=Vec::with_capacity(next_width as usize*next_height as usize*4);
    for y in 0..next_height {
        let y0=(y*2).min(height-1);
        let y1=(y0+1).min(height-1);
        for x in 0..next_width {
            let x0=(x*2).min(width-1);
            let x1=(x0+1).min(width-1);
            let at=|x:u32,y:u32| (y as usize*width as usize+x as usize)*4;
            let [a,b,c,d]=[at(x0,y0),at(x1,y0),at(x0,y1),at(x1,y1)];
            for channel in 0..4 {
                let sum=u16::from(pixels[a+channel])+u16::from(pixels[b+channel])
                    +u16::from(pixels[c+channel])+u16::from(pixels[d+channel]);
                reduced.push(((sum+2)/4) as u8);
            }
        }
    }
    reduced
}

pub(crate) fn write_texture_layer(queue:&wgpu::Queue,texture:&wgpu::Texture,level:u32,layer:u32,
                                  size:u32,bytes:&[u8]) {
    queue.write_texture(wgpu::TexelCopyTextureInfo {
        texture,mip_level:level,origin:wgpu::Origin3d{x:0,y:0,z:layer},aspect:wgpu::TextureAspect::All,
    },bytes,wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(size*4),rows_per_image:None},
    extent([size,size,1]));
}

const FRAME_TIMESTAMP_FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY
    .union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

struct TimestampSlot {
    buffer: wgpu::Buffer,
    pending: Option<(usize, std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>)>,
}

struct FrameTimer {
    queries: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    slots: Vec<TimestampSlot>,
    samples: Vec<(usize, f64)>,
}

impl FrameTimer {
    fn new(device: &wgpu::Device) -> Self {
        let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Game frame timestamps"), size: 16, usage, mapped_at_creation: false,
        });
        Self {
            queries: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Game frame timestamps"), ty: wgpu::QueryType::Timestamp, count: 2,
            }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            slots: (0..8).map(|_| TimestampSlot {
                buffer: buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST),
                pending: None,
            }).collect(),
            samples: Vec::new(),
        }
    }

    fn collect(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, final_read: bool) {
        let _ = device.poll(if final_read { wgpu::Maintain::Wait } else { wgpu::Maintain::Poll });
        for slot in &mut self.slots {
            let Some((frame, ready)) = &slot.pending else { continue; };
            match ready.try_recv() {
                Ok(Ok(())) => {
                    let values = slot.buffer.slice(..).get_mapped_range();
                    let begin = u64::from_le_bytes(values[..8].try_into().unwrap());
                    let end = u64::from_le_bytes(values[8..].try_into().unwrap());
                    let gpu_ms = end.saturating_sub(begin) as f64
                        * f64::from(queue.get_timestamp_period()) / 1_000_000.;
                    self.samples.push((*frame, gpu_ms));
                    drop(values);
                    slot.buffer.unmap();
                    slot.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                _ => slot.pending = None,
            }
        }
    }
}

impl Renderer {
    #[allow(dead_code)] // Read-only entry point for world-instance producers.
    pub fn cold_meshes(&self) -> &crate::glb_cold_loader::ColdMeshes { &self.cold_meshes }
    pub(crate) fn has_cold_scene(&self) -> bool { self.cold_scene.is_some() }

    pub(crate) fn isolated_opening_site(&self, model: &VisibleModel, point: [f64; 2]) -> bool {
        self.models.opening_details.contains(&model.key) && self.has_model(model)
            && self.cold_scene.as_ref().is_some_and(|scene| scene.outside_landmark_districts(point))
    }

    pub(crate) fn landmark_bounds(&self, camera: &Camera, size: [u32; 2],
        covered: impl Fn([f64; 2]) -> bool, roofs: Option<&mut Vec<[f32;4]>>) -> Vec<crate::ui::LandmarkBounds> {
        self.cold_scene.as_ref().map(|scene| scene.landmark_bounds(camera, size, covered, roofs))
            .unwrap_or_default()
    }

    pub(crate) fn site_bounds(&self, camera: &Camera, size: [u32; 2],
        covered: impl Fn([f64; 2]) -> bool) -> Vec<crate::cold_scene::SiteBounds> {
        self.cold_scene.as_ref().map(|scene| scene.site_bounds(camera, size, covered))
            .unwrap_or_default()
    }

    pub(crate) fn reuse_cold_rails(&self, transport: &mut crate::transport_scene::TransportScene) {
        if let Some(scene) = &self.cold_scene { transport.reuse_rails(&scene.rails); }
    }

    pub(crate) fn startup_cold_upload(
        &mut self,
        network: &wwo_map_lab::transport::TransportNetwork,
        districts: &std::collections::BTreeMap<wwo_map_lab::administrative::AdminId, u32>,
        places: &[crate::world::Place],
        base: &Page,
        tile: &Tile,
        landmarks: Option<&crate::landmarks::Landmarks>,
        elevation: Option<&crate::terrain::SharedElevation>,
        transport: &mut crate::transport_scene::TransportScene,
    ) -> io::Result<()> {
        if let Some(scene) = &self.cold_scene {
            transport.reuse_rails(&scene.rails);
            return Ok(());
        }
        // A legacy map without QWG cannot prove a footprint is on land.
        let Some(build) = self.cold_build(places, base, tile, landmarks, elevation) else { return Ok(()); };
        let prepared = build.run(network, districts, transport, &|_| Ok(()))?;
        self.install_cold_scene(prepared, true);
        Ok(())
    }

    fn install_cold_scene(&mut self, prepared: opening::PreparedScene, wait: bool) {
        let opening::PreparedScene { scene, words, atlas, district_bytes, bands, encode_ms } = prepared;
        self.surface.last_local=None;
        self.surface.bands=bands;
        self.scenario_pixels=Vec::new();
        self.district_bytes=district_bytes;
        self.globe_textures[0]=atlas.create_view(&wgpu::TextureViewDescriptor{
            dimension:Some(wgpu::TextureViewDimension::D2Array),..Default::default()});
        self.globals=globe_group(&self.device,&self.map_layout,&self.view,&self.menu_sampler,
            &self.world_sampler,&self.palette,&self.globe_textures);
        let upload=Instant::now();
        let district=bytemuck::cast_slice(&words);
        let first=self.surface.district_offset as usize;
        self.surface.city_source[first..first+district.len()].copy_from_slice(district);
        if let Some(site)=self.surface.active_site {
            let off=self.surface.local_surveys.as_ref().unwrap()[site].prefix.len();
            self.queue.write_buffer(&self.surface.city_water,off as u64,district);
        } else if self.surface.city_water.size()==self.surface.city_source.len() as u64 {
            self.queue.write_buffer(&self.surface.city_water,self.surface.district_offset,district);
        } else if self.surface.city_water.size()==(16+self.surface.city_source.len()-first) as u64 {
            self.queue.write_buffer(&self.surface.city_water,16,district);
        }
        // Direct world loads have no progress screen. Selection uses the final
        // offscreen queue callback to cover this upload and all subsequent draws.
        let submitted=self.queue.submit([]);
        if wait {
            let _=self.device.poll(wgpu::Maintain::WaitForSubmissionIndex(submitted));
            eprintln!("P77 ground encode={encode_ms:.2} ms upload+fence={:.2} ms",upload.elapsed().as_secs_f64()*1000.);
        } else {
            eprintln!("P77 ground encode={encode_ms:.2} ms upload submitted");
        }
        self.near.target=None;
        self.surface.city_masks=Arc::default();
        self.cold_shore=None;
        if let Some(job)=&mut self.marked_job { job.install_profiles(&scene); }
        self.cold_scene=Some(scene);
        self.opening_done=None;
    }

    pub(crate) fn prepare_cold_instances(&mut self, camera: &Camera, size: [u32; 2], mode: crate::ui::Mode,
        resident: bool, active: Option<&wwo_map_lab::transport::TransportNetwork>,
        cargo: &mut [crate::freight_overlay::Marker], phase: f64, paused: bool,
        motion: &mut crate::cold_scene::traffic::Motion,
        activity: Option<(&wwo_map_lab::formal_bootstrap::InitialWorld, bool)>,
        covered: impl Fn([f64; 2]) -> bool) {
        for marker in cargo.iter_mut() { marker.admitted = false; }
        if let Some(scene) = &mut self.cold_scene {
            let water = self.water_pages.as_ref();
            scene.prepare(&self.queue, camera, size, mode, resident, active, cargo,
                |ll| water.and_then(|pages|pages.point_is_water(ll)), phase, paused, motion, activity, covered);
        } else {
            motion.visible = false;
        }
    }

    pub fn start_frame_timing(&mut self) {
        self.frame_timer = self.device.features().contains(FRAME_TIMESTAMP_FEATURES)
            .then(|| FrameTimer::new(&self.device));
    }

    pub fn finish_frame_timing(&mut self) -> Option<Vec<(usize, f64)>> {
        let mut timer = self.frame_timer.take()?;
        timer.collect(&self.device, &self.queue, true);
        Some(timer.samples)
    }

    pub(crate) fn cargo_water(&self) -> Option<&crate::hydrology::WaterPages> {
        self.water_pages.as_ref()
    }

    pub fn water_upload(&self) -> Option<crate::hydrology::WaterUpload> {
        self.water_pages.as_ref().map(|pages| pages.upload)
    }

    pub fn political_water_at(&self, point: [f64; 2]) -> Option<bool> {
        self.water_pages.as_ref()?.political_water_at(point)
    }

    pub fn military_water_at(&self, camera: &Camera, size: [u32; 2], point: [f64; 2]) -> Option<bool> {
        self.water_pages.as_ref()?.grid_water_at(camera, size, point)
    }

    pub(crate) fn show_prologue_scene(&mut self, index: usize) -> std::io::Result<()> {
        if self.prologue_scene == Some(index) { return Ok(()); }
        let raster = crate::prologue_ui::scene_raster(index)?;
        let [width, height] = raster.size;
        if raster.size != crate::prologue_ui::SCENE_SIZE {
            return Err(std::io::Error::other("invalid opening scene size"));
        }
        let (texture,_)=self.prologue.get_or_insert_with(||{
            let tex=create_texture(&self.device,[width,height,1],wgpu::TextureFormat::Rgba8Unorm);
            let group=bind(&self.device,&self.menu_layout,&[tex_resource(0,&tex.create_view(&Default::default())),sampler_resource(1,&self.menu_sampler)]);
            (tex,group)
        });
        write_texture(&self.queue, texture, [width, height, 1], 4, &raster.pixels);
        self.prologue_scene = Some(index);
        Ok(())
    }

    pub async fn new(window:Arc<Window>, atlas:Raster, flags:Raster, hud:[Raster;5], globe_art:[Raster;2], layout_bytes:&[u8], admin_slots:usize, natural:Option<(terrain::Catalogue,winit::event_loop::EventLoopProxy<crate::HostEvent>)>, detail:Option<terrain_detail::Catalogue>, events:winit::event_loop::EventLoopProxy<crate::HostEvent>, observe:bool, data_root:&Path,opening_models:Option<&landmarks::Landmarks>)->io::Result<Self> {
        let size=window.inner_size().into();
        Self::with_target(Some(window),size,atlas,flags,hud,globe_art,layout_bytes,admin_slots,natural,None,detail,events,observe,false,data_root,opening_models).await
    }

    pub async fn new_offscreen(size:[u32;2], atlas:Raster, flags:Raster, hud:[Raster;5], globe_art:[Raster;2], layout_bytes:&[u8], admin_slots:usize, natural:Option<(terrain::Catalogue,winit::event_loop::EventLoopProxy<crate::HostEvent>)>, close:Option<CloseSample>, detail:Option<terrain_detail::Catalogue>, events:winit::event_loop::EventLoopProxy<crate::HostEvent>,observe_warp:bool,data_root:&Path,opening_models:Option<&landmarks::Landmarks>)->io::Result<Self> {
        Self::with_target(None,size,atlas,flags,hud,globe_art,layout_bytes,admin_slots,natural,close,detail,events,false,observe_warp,data_root,opening_models).await
    }

    async fn with_target(window:Option<Arc<Window>>, size:[u32;2], atlas:Raster, flags:Raster, hud:[Raster;5], globe_art:[Raster;2], layout_bytes:&[u8], admin_slots:usize, natural:Option<(terrain::Catalogue,winit::event_loop::EventLoopProxy<crate::HostEvent>)>, close:Option<CloseSample>, detail:Option<terrain_detail::Catalogue>, events:winit::event_loop::EventLoopProxy<crate::HostEvent>, observe:bool,observe_warp:bool,data_root:&Path,opening_models:Option<&landmarks::Landmarks>)->io::Result<Self> {
        diagnostics::set_stage("render.initialize");
        #[cfg(feature = "visual-audit")]
        if observe_warp {
            let _ = env_logger::Builder::from_env(
                env_logger::Env::default().default_filter_or("warn,wgpu_core=info,wgpu_hal=info"),
            ).try_init();
            eprintln!("Initializing Direct3D 12 WARP offscreen renderer");
        }
        let (backends, dependency) = if observe_warp {
            (wgpu::Backends::DX12, "Direct3D 12 WARP")
        } else {
            (wgpu::Backends::VULKAN, "Vulkan")
        };
        let mut instance_options = wgpu::InstanceDescriptor { backends, ..Default::default() };
        if observe_warp {
            instance_options.backend_options.dx12 = wgpu::Dx12BackendOptions::from_env_or_default();
        }
        let instance = wgpu::Instance::new(&instance_options);
        let marked_window=window.as_ref().map(Arc::downgrade);
        let surface=window.map(|window|instance.create_surface(window)).transpose().map_err(|error|
            Diagnostic::error("GPU_SURFACE_INIT_FAILED", "render", "renderer.init", "无法创建游戏窗口的显示表面。", error).into_io())?;
        let adapter=instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference:wgpu::PowerPreference::HighPerformance,compatible_surface:surface.as_ref(),force_fallback_adapter:observe_warp
        }).await.ok_or_else(|| Diagnostic::error("GPU_ADAPTER_MISSING", "render", "renderer.init", "没有可用的游戏渲染设备。",
            format!("A {dependency} adapter{} is required", if surface.is_some() {" with window presentation"} else {""}))
            .with_dependency(dependency).into_io())?;
        let info=adapter.get_info();
        if observe_warp {
            eprintln!("Rendering adapter: {info:?}");
        }
        let mut features=if natural.is_some() {wgpu::Features::TEXTURE_COMPRESSION_BC}else{wgpu::Features::empty()};
        if !adapter.features().contains(features) {
            return Err(Diagnostic::error("GPU_TEXTURE_FEATURE_MISSING", "render", "renderer.init", "显卡无法读取地形 BC7 纹理。",
                format!("{dependency} 显卡 {} 缺少 BC7 纹理支持。", info.name))
                .with_record(info.name.clone()).with_expected("TEXTURE_COMPRESSION_BC").into_io());
        }
        if observe {
            features |= adapter.features() & (wgpu::Features::TIMESTAMP_QUERY|wgpu::Features::PIPELINE_STATISTICS_QUERY);
        }
        if observe && adapter.features().contains(FRAME_TIMESTAMP_FEATURES) {
            features |= FRAME_TIMESTAMP_FEATURES;
        }
        let (device,queue)=adapter.request_device(&wgpu::DeviceDescriptor {
            label:Some("WWO strategic map host"),required_features:features,
            // Reserve the adapter's resolution limit for later window resizes too.
            required_limits:wgpu::Limits {max_texture_dimension_2d:adapter.limits().max_texture_dimension_2d,
                max_sampled_textures_per_shader_stage:16,
                ..wgpu::Limits::downlevel_defaults()},
            memory_hints:wgpu::MemoryHints::MemoryUsage
        },None).await.map_err(|error| Diagnostic::error("GPU_DEVICE_INIT_FAILED", "render", "renderer.init", "无法初始化游戏渲染设备。", error)
            .with_record(info.name.clone()).with_dependency(dependency).into_io())?;
        let warp_device_loss = observe_warp.then(|| {
            let loss = Arc::new(Mutex::new(None));
            let reported = Arc::clone(&loss);
            device.set_device_lost_callback(move |reason, message| {
                let error = format!("WARP device lost ({reason:?}): {message}");
                *reported.lock().unwrap() = Some(error);
            });
            loss
        });
        let (target,format)=if let Some(surface)=surface {
            let [width,height]=checked_surface_size(&device,size)?;
            let caps=surface.get_capabilities(&adapter);
            let format=caps.formats.iter().copied().find(|f| matches!(f,wgpu::TextureFormat::Bgra8Unorm|wgpu::TextureFormat::Rgba8Unorm))
                .ok_or_else(|| Diagnostic::error("GPU_SURFACE_FORMAT_MISSING", "render", "renderer.init", "窗口显示格式不受支持。",
                    "An 8-bit UNORM surface is required").with_record(info.name.clone()).into_io())?;
            let config=wgpu::SurfaceConfiguration {
                usage:wgpu::TextureUsages::RENDER_ATTACHMENT|(caps.usages&wgpu::TextureUsages::COPY_SRC),
                format,width,height,
                present_mode:wgpu::PresentMode::Fifo,
                // Leave one more image available while the GPU wakes from an
                // idle map. Keep FIFO and the host's 60 Hz submission cap.
                desired_maximum_frame_latency:2,alpha_mode:caps.alpha_modes[0],view_formats:Vec::new()
            };
            surface.configure(&device,&config);
            (RenderTarget::Window(WindowSurface::new(surface,events.clone(),device.clone(),queue.clone())?,config),format)
        }else{
            if size.into_iter().any(|n|n==0||n>device.limits().max_texture_dimension_2d) {
                return Err(Diagnostic::error("GPU_VIEWPORT_INVALID", "render", "renderer.init", "无法创建离屏渲染目标。", "Invalid offscreen viewport size")
                    .with_actual(format!("{}x{}", size[0], size[1])).into_io());
            }
            let image=offscreen_texture(&device,size);
            let format=image.format();
            (RenderTarget::Offscreen(image),format)
        };
        let fragment=wgpu::ShaderStages::FRAGMENT;
        let compute_fragment=fragment|wgpu::ShaderStages::COMPUTE;
        let global_entries=[uniform(0,compute_fragment|wgpu::ShaderStages::VERTEX),
            wgpu::BindGroupLayoutEntry{visibility:compute_fragment,..sampler_entry(1)},sampler_entry(2),water_storage(3,fragment,true),
            texture_entry(4,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array),
            sampled(5),
            sampled(6),sampled(7),sampled(8),
            texture_entry(10,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array),
            wgpu::BindGroupLayoutEntry{visibility:compute_fragment,..texture_entry(11,wgpu::TextureSampleType::Float{filterable:true},wgpu::TextureViewDimension::D2Array)},
            wgpu::BindGroupLayoutEntry{visibility:compute_fragment,..texture_entry(12,wgpu::TextureSampleType::Uint,wgpu::TextureViewDimension::D2)}];
        let glob=layout(&device,&global_entries);
        let close_layout=layout(&device,&[sampled(0),uniform(1,fragment)]);
        let pages=layout(&device,&[uniform(0,fragment),sampled(1),sampled(2),sampled(3),
            texture_entry(4,wgpu::TextureSampleType::Uint,wgpu::TextureViewDimension::D2)]);
        let screen_layout=layout(&device,&[uniform(0,wgpu::ShaderStages::VERTEX_FRAGMENT)]);
        let instrument_layout=layout(&device,&[uniform(0,fragment)]);
        let font_layout=layout(&device,&[sampled(0),sampler_entry(1)]);
        let linear=device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter:wgpu::FilterMode::Linear,min_filter:wgpu::FilterMode::Linear,
            mipmap_filter:wgpu::FilterMode::Linear,..Default::default()
        });
        let wrap=device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u:wgpu::AddressMode::Repeat,mag_filter:wgpu::FilterMode::Linear,min_filter:wgpu::FilterMode::Linear,
            mipmap_filter:wgpu::FilterMode::Linear,..Default::default()
        });
        let view=buffer(&device,std::mem::size_of::<View>());
        let instrument_view=bind(&device,&instrument_layout,&[buf_resource(0,&view)]);
        let screen_size=buffer(&device,32);
        let screen=bind(&device,&screen_layout,&[buf_resource(0,&screen_size)]);
        let palette=device.create_buffer(&wgpu::BufferDescriptor{
            label:Some("Map palette"),size:(LEGACY_PALETTE_BYTES + admin_slots * ADMIN_PALETTE_ROW_BYTES) as u64,
            usage:wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST,mapped_at_creation:false,
        });
        let assets_start=Instant::now();
        let scenario_size=if layout_bytes.is_empty(){[1,1,2]}else{[256,256,2]};
        let scenario=create_texture(&device,scenario_size,wgpu::TextureFormat::Rgba8Unorm);
        write_texture(&queue,&scenario,scenario_size,4,if layout_bytes.is_empty(){&[0;8]}else{layout_bytes});
        let scenario=scenario.create_view(&wgpu::TextureViewDescriptor{dimension:Some(wgpu::TextureViewDimension::D2Array),..Default::default()});
        let flag_pose_width=FLAG_POSE_ROW_BYTES as u32 / FLAG_POSE_TEXEL_BYTES;
        let flag_poses=create_texture(&device,[flag_pose_width,256,1],wgpu::TextureFormat::Rgba8Unorm);
        let flag_pose_view=flag_poses.create_view(&Default::default());
        let max_dim = device.limits().max_texture_dimension_2d;
        let hud_w = (max_dim.min(2048) & !15).max(16);
        let hud_flags_raster = crate::politics::PoliticalVisuals::resize_atlas(&flags, [hud_w, hud_w / 2]);
        let flag_texture=blocks::rgba(&device,&queue,[hud_w,hud_w/2,1],&hud_flags_raster.pixels);
        let hud_flags=flag_texture.create_view(&Default::default());
        // Keep a complete lower mip resident, including SVG-backed slots.
        // No slot remap, allocation or first-use upload on a wheel crossing.
        let bc=blocks::supported(&device);
        let map_w=max_dim.min(flags.size[0]).min(if bc {3072} else {1536}) & !127;
        let map_flags_raster=crate::politics::PoliticalVisuals::resize_atlas(&flags,[map_w,map_w/2]);
        let extended_flags=crate::politics::PoliticalVisuals::extend_flag_cells(&map_flags_raster);
        let map_flag_texture=blocks::rgba(&device,&queue,[map_w,map_w/2,1],&extended_flags.pixels);
        let map_flag_bytes=(map_w*map_w/2) as usize * if bc {1} else {4};
        let map_flags=map_flag_texture.create_view(&Default::default());
        let [chart,ocean]=globe_art;
        let [w,h]=chart.size;
        // The galactic wash uses only the first few steps of each channel.
        // Preserve those steps instead of reducing the endpoints to RGB565.
        let texture=create_texture(&device,[w,h,1],wgpu::TextureFormat::Rgba8Unorm);
        write_texture(&queue,&texture,[w,h,1],4,&chart.pixels);
        let galactic_chart=texture.create_view(&Default::default());
        let ocean_material=material_texture(&device,&queue,ocean);
        let river_source=natural.as_ref().and_then(|(catalogue,_)|catalogue.river_lines()).map(Path::to_owned);
        let water_source=natural.as_ref().and_then(|(catalogue,_)|catalogue.water_geometry()).map(Path::to_owned);
        let terrain_start=Instant::now();
        let terrain=natural.map(|(catalogue,proxy)|Terrain::new(&device,&queue,catalogue,proxy)).transpose()?;
        let terrain_time=terrain_start.elapsed();
        let [terrain_world,terrain_detail,terrain_index]=if let Some(terrain)=&terrain {
            terrain.views()
        }else{
            let empty=||create_texture(&device,[1,1,1],wgpu::TextureFormat::Rgba8Unorm)
                .create_view(&wgpu::TextureViewDescriptor{dimension:Some(wgpu::TextureViewDimension::D2Array),..Default::default()});
            [empty(),empty(),create_texture(&device,[1,1,1],wgpu::TextureFormat::R32Uint).create_view(&Default::default())]
        };
        let city_materials=surface_materials(&device,&queue)?;
        let (materials,pbr_details)=load_pbr_terrain_arrays(&device,&queue,data_root)?;
        let mut surface=GroundSurface::new(&device,pbr_details,materials,city_materials,water_source.is_some());
        let water_pages=water_source.as_ref().map(|source| {
            crate::hydrology::WaterPages::open(source,&queue,&surface.water).map_err(|error|
                Diagnostic::error("QWG_LOAD_FAILED", "hydrology", "renderer.init", "全球水陆边界不可用，无法显示正式地图。", error)
                    .with_path(source).with_dependency("QWG water geometry").into_io())
        }).transpose()?;
        let close_extent=close.as_ref().map(|sample|sample.extent.map(f64::from));
        let (close_surface,close_bounds)=CloseSample::upload(close,&device,&queue);
        let close_group=bind(&device,&close_layout,&[tex_resource(0,&close_surface),buf_resource(1,&close_bounds)]);
        let globe_textures=[scenario,map_flags,flag_pose_view,galactic_chart,ocean_material,terrain_world,terrain_detail,terrain_index];
        let globals=globe_group(&device,&glob,&view,&linear,&wrap,&palette,&globe_textures);
        let flag_art=bind(&device,&font_layout,&[tex_resource(0,&hud_flags),sampler_resource(1,&linear)]);
        let [w,h]=atlas.size;
        let font=blocks::rgba(&device,&queue,[w,h,1],&atlas.pixels);
        let font=bind(&device,&font_layout,&[tex_resource(0,&font.create_view(&Default::default())),sampler_resource(1,&linear)]);
        let upload_hud=|image|->io::Result<_>{
            let texture=upload_ui_texture(&device,&queue,&image)?;
            Ok((bind(&device,&font_layout,&[tex_resource(0,&texture.create_view(&Default::default())),sampler_resource(1,&linear)]),texture))
        };
        let [hud_art,hud_type,menu_art,prologue_paper,opening_cloud]=hud;
        let (hud_art,_)=upload_hud(hud_art)?;
        let (skin_art,_)=upload_hud(crate::skin1900::sheet()?)?;
        let hud_alpha=glyph_alpha(&hud_type.pixels);
        let (hud_type_texture,hud_type,country_type)=glyph_views(&device,&queue,&font_layout,&linear,&hud_alpha,2304);
        let menu_art=OpeningArt::new(menu_art);
        let prologue_paper=OpeningArt::new(prologue_paper);
        let opening_cloud=OpeningArt::new(opening_cloud);
        let fallback=[wgpu::TextureFormat::Rgba8Unorm,wgpu::TextureFormat::Rg8Unorm,OWNER_FORMAT].map(|format|{
            let tex=create_texture(&device,[1,1,1],format);
            let n=format.block_copy_size(None).unwrap();
            write_texture(&queue,&tex,[1,1,1],n,&[0;4][..n as usize]);
            tex.create_view(&Default::default())
        });
        let texture_time=assets_start.elapsed();
        let shader_start=Instant::now();
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let globe_shader=map_shader(&device,include_str!("globe.wgsl"),include_str!("landscape.wgsl"));
        if water_pages.is_some() {surface.water_raster=Some(GroundSurface::create_water_raster(&device,&globe_shader,&view));}
        let hud_shader=device.create_shader_module(wgpu::include_wgsl!("hud.wgsl"));
        let mesh_layout=[screen_vertex_layout()];
        let pipeline=|groups:&[&wgpu::BindGroupLayout],module:&wgpu::ShaderModule,v,f,buffers:&[wgpu::VertexBufferLayout]| {
            render_pipeline(&device,format,groups,module,v,f,buffers)
        };
        let map_groups=[&glob,&pages,&close_layout,&surface.layout];
        let (vertex,fragment)=if observe_warp { ("triangle","map_audit_overview") } else { ("map_triangle","map") };
        let (globe,(near,roads,rivers,political_globe))=rayon::join(
            ||pipeline(&map_groups,&globe_shader,vertex,fragment,&[]),
            || {
                let near=NearGround::new(&device,format,&map_groups,&globe_shader);
                let political_globe=if observe_warp {None} else {
                    Some(pipeline(&map_groups,&globe_shader,"triangle","political_globe",&[]))
                };
                let roads=pipeline(&map_groups,&globe_shader,"triangle","map_roads",&[]);
                let rivers=river_source.map(|source| {
                    let proxy=events.clone();
                    std::thread::spawn(move || {
                        let result=Rivers::open(&source).map_err(|error| {
                            error.get_ref().and_then(|inner|inner.downcast_ref::<Diagnostic>()).cloned()
                                .unwrap_or_else(|| Diagnostic::warning("RIVER_CENTRELINES_LOAD_FAILED", "hydrology", "runtime.load",
                                    "河流中心线不可用；保留 QWG 水陆边界。", error)
                                    .with_path(&source).with_record("global river centrelines")
                                    .with_dependency("QHL river centrelines").with_expected("WWORIV01; 20-byte segment records"))
                        });
                        let _=proxy.send_event(crate::HostEvent::Rivers(result));
                    });
                    RiverLayer {
                        rivers:None,
                        pipeline:pipeline(&[&glob,&pages,&close_layout,&surface.layout],&globe_shader,"river_stroke","river_ink",&mesh_layout),
                        mesh:MeshBuffers::new(&device,16384,4096),
                    }
                });
                (near,roads,rivers,political_globe)
            },
        );
        let atmosphere=pipeline(&map_groups,&globe_shader,"triangle","atmosphere",&[]);
        let [stencil_map, stencil_roads] = SurveyStencil::map_pipelines(&device,format,&map_groups,&globe_shader);
        let screen_stencil = |fragment, face| overlay_pipeline(&device,format,&[&screen_layout],&hud_shader,
            "screen_vertex",fragment,&mesh_layout,Some(face));
        let survey_stencil = SurveyStencil {
            stamp: screen_stencil("plan_coverage", wgpu::StencilFaceState {
                pass_op:wgpu::StencilOperation::Replace, ..wgpu::StencilFaceState::IGNORE
            }),
            map:stencil_map, roads:stencil_roads, solid:screen_stencil("solid", wgpu::StencilFaceState::IGNORE),
            target:None,
        };
        let skin_solid=pipeline(&[&screen_layout,&font_layout],&hud_shader,"screen_vertex","skin_solid",&mesh_layout);
        let solid=pipeline(&[&screen_layout],&hud_shader,"screen_vertex","solid",&mesh_layout);
        let glyph=pipeline(&[&screen_layout,&font_layout],&hud_shader,"screen_vertex","glyph",&mesh_layout);
        let country_glyph=pipeline(&[&screen_layout,&font_layout],&hud_shader,"screen_vertex","country_glyph",&mesh_layout);
        let text=pipeline(&[&screen_layout,&font_layout],&hud_shader,"screen_vertex","image",&mesh_layout);
        let flag=pipeline(&[&screen_layout,&font_layout],&hud_shader,"screen_vertex","flag",&mesh_layout);
        let clock_face=pipeline(&[&screen_layout,&font_layout],&hud_shader,"screen_vertex","clock_face",&mesh_layout);
        let clock_gears=pipeline(&[&screen_layout],&hud_shader,"screen_vertex","clock_gears",&mesh_layout);
        let history_light=pipeline(&[&screen_layout],&hud_shader,"screen_vertex","history_light",&mesh_layout);
        let instrument=pipeline(&[&screen_layout,&font_layout,&instrument_layout],&hud_shader,"screen_vertex","instrument",&mesh_layout);
        if let Some(error)=device.pop_error_scope().await {
            return Err(Diagnostic::error("GPU_SHADER_PIPELINE_INVALID", "render", "renderer.init",
                "内嵌地图或界面着色器无法创建渲染管线。", error)
                .embedded("rust/strategic-host/src/globe.wgsl + rust/strategic-host/src/landscape.wgsl + rust/strategic-host/src/hud.wgsl")
                .with_record(info.name.clone()).into_io());
        }
        let meshes=Vec::new();
        let relief=relief::Relief::new(&device,format,&globe_shader,[&glob,&close_layout,&surface.layout]);
        let mut models=ModelLayer::new(&device,format,&surface,&relief.grid,events);
        let shader_time=shader_start.elapsed();
        // Flush texture staging before allocating the cold geometry arena.
        // This boundary is only used during renderer initialization.
        queue.submit([]);
        device.poll(wgpu::Maintain::Wait);
        let started = Instant::now();
        let mut opening=Vec::new();
        if let Some(landmarks)=opening_models {
            for key in landmarks.opening_models() {
                if models.opening_details.insert(key) {
                    opening.push((key,landmarks::decode(key,None,None)?));
                }
            }
        }
        let cold_meshes=models.upload_batch(&device,opening.iter().map(|(key,mesh)|(*key,mesh)),
            |bytes|crate::glb_cold_loader::ColdMeshes::upload_with_prefix(&device,bytes))?;
        let cold_upload_ms = started.elapsed().as_secs_f64()*1000.;
        let cold_shore = water_source.as_deref().map(wwo_map_lab::water_geometry::WaterGeometry::open).transpose()?;
        if observe {
            eprintln!("Startup textures={:.2} ms (terrain={:.2} ms) shaders+pipelines={:.2} ms meshes+shore={:.2} ms",
                texture_time.as_secs_f64()*1000.,terrain_time.as_secs_f64()*1000.,
                shader_time.as_secs_f64()*1000.,started.elapsed().as_secs_f64()*1000.);
        }
        // Start after the required startup pipelines. No forest can be
        // installed without QWG. Offscreen captures don't have a redraw loop.
        let marked_window=marked_window.filter(|_| cold_shore.is_some() && !observe_warp);
        let marked_job=marked_window.as_ref().and_then(|window| relief::MarkedJob::start(
            window,&device,format,&globe_shader,map_groups,&relief,None));
        Ok(Self{target,surface_presented_at:None,device,queue,warp_device_loss,gpu:format!("{} {:?}",info.name,info.backend),
                cold_meshes: Arc::new(cold_meshes), cold_upload_ms, cold_shore: cold_shore.map(Arc::new), cold_scene: None,
                frame_timer:None,city_upload_timing:None,city_upload_costs:CityUploadCosts::default(),
                map_flag_bytes,scenario_pixels:layout_bytes.to_vec(),district_bytes:0,
                frame_acquire_ms:0.,view,globals,globe_textures,world_sampler:wrap,pages,regional_upload:None,palette,flag_poses,svg_pages:None,suspended_flags:None,fallback,survey_arrays:Mutex::default(),
                uploaded_palette: Vec::new(), pending_palette: None, uploaded_flag_poses: Vec::new(),
                political_globe:political_globe.unwrap_or_else(||globe.clone()),globe,atmosphere,near,roads,terrain,rivers,water_pages,close_extent,close_layout,close_group,detail:detail.map(terrain_detail::Stream::new),
                land_cells:None,solid,skin_solid,skin_art,text,glyph,flag,history_light,clock_gears,clock_face,font,flag_art,hud_art,hud_type,hud_type_texture,menu_art,
                country_type,country_glyph,hud_alpha,
                prologue:None,prologue_scene:None,prologue_paper,opening_cloud,marked_window,marked_job,marked_forest:None,
                menu_layout:font_layout,menu_sampler:linear,instrument,instrument_view,screen,screen_size,meshes,models,relief,
                battle:None,battle_pipeline:None,landscape:None,landscape_pipelines:None,opening_done:None,hold_opening_cloud:false,
                map_layout:glob,landscape_shader:globe_shader,surface,survey_stencil,city_plan:None,city_plan_active:false,transport_network:None,
                transport_economy:None,transport_vehicles:None})
    }

    pub fn reload_map_shader(&mut self, root: &Path) -> io::Result<bool> {
        let read = |name| match std::fs::read_to_string(root.join(name)) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        };
        let globe=read("globe.wgsl")?;
        let scenery=read("landscape.wgsl")?;
        if globe.is_none() && scenery.is_none() {return Ok(false);}
        let format=match &self.target {
            RenderTarget::Window(_, config)=>config.format,
            RenderTarget::Offscreen(texture)=>texture.format(),
        };
        let device=&self.device;
        let groups=[&self.map_layout,&self.pages,&self.close_layout,&self.surface.layout];
        let mut current=self.marked_job.as_ref().map(|job|job.current.lock().unwrap());
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader=map_shader(device,globe.as_deref().unwrap_or(include_str!("globe.wgsl")),
            scenery.as_deref().unwrap_or(include_str!("landscape.wgsl")));
        let map=render_pipeline(device,format,&groups,&shader,"map_triangle","map",&[]);
        // Validate the override's alternate entry point in the same debug
        // transaction. On failure leave the live scene and its job untouched.
        let marked_map=self.marked_window.as_ref().map(|_|
            render_pipeline(device,format,&groups,&shader,"map_triangle","marked_map",&[]));
        let political_globe=render_pipeline(device,format,&groups,&shader,"triangle","political_globe",&[]);
        let atmosphere=render_pipeline(device,format,&groups,&shader,"triangle","atmosphere",&[]);
        let roads=render_pipeline(device,format,&groups,&shader,"triangle","map_roads",&[]);
        let near=NearGround::new(device,format,&groups,&shader);
        let stencil_maps=SurveyStencil::map_pipelines(device,format,&groups,&shader);
        let rivers=self.rivers.as_ref().map(|_|render_pipeline(device,format,&groups,&shader,
            "river_stroke","river_ink",&[screen_vertex_layout()]));
        let water=self.water_pages.as_ref().map(|_|GroundSurface::create_water_raster(device,&shader,&self.view));
        let landscape=Landscape::new(device,format,groups,&shader);
        if let Some(error)=pollster::block_on(device.pop_error_scope()) {
            return Err(io::Error::other(format!("{error}")));
        }
        if let Some(active)=current.as_deref_mut() { *active=false; }
        drop(current);
        self.near=near;
        self.globe=map;
        self.marked_forest=None;
        self.marked_job=self.marked_window.as_ref().and_then(|window| relief::MarkedJob::start(
            window,device,format,&shader,groups,&self.relief,marked_map));
        if let (Some(job),Some(scene))=(&mut self.marked_job,&self.cold_scene) {
            job.install_profiles(scene);
        }
        self.political_globe=political_globe;
        self.land_cells=None;
        self.atmosphere=atmosphere;
        self.roads=roads;
        [self.survey_stencil.map,self.survey_stencil.roads]=stencil_maps;
        if let (Some(layer),Some(pipeline))=(&mut self.rivers,rivers) {layer.pipeline=pipeline;}
        self.surface.water_raster=water;
        self.landscape_shader=shader;
        self.landscape_pipelines=None;
        self.opening_done=None;
        self.landscape=Some(landscape);
        Ok(true)
    }

    pub fn reload_land_texture(&mut self, root: &Path) -> io::Result<bool> {
        let albedo_path=root.join("terrain_albedo_height.png");
        let detail_path=root.join("terrain_normal_rough_ao.png");
        if !albedo_path.is_file() || !detail_path.is_file() { return Ok(false); }
        let (materials,pbr_details)=upload_pbr_pair(&self.device,&self.queue,read_pbr_array(&albedo_path)?,read_pbr_array(&detail_path)?)?;
        let surface=&mut self.surface;
        surface.group=GroundSurface::bind(&self.device,&surface.layout,&surface.repeat,&pbr_details,&surface.landscape,
            &materials,&surface.water,&surface.water_pixels,&surface.city_water);
        surface.materials=materials;
        surface.pbr_details=pbr_details;
        surface.custom_art=true;
        self.near.target=None;
        Ok(true)
    }

    pub fn replace_menu_painting(&mut self,image:Raster)->io::Result<()> {
        let mut art=OpeningArt::new(image);
        art.prepare(true,&self.device,&self.queue,&self.menu_layout,&self.menu_sampler)?;
        self.menu_art=art;
        Ok(())
    }

    pub fn reload_menu_painting(&mut self,image:Raster) -> io::Result<()> {
        self.replace_menu_painting(image)
    }

    pub fn prepare_battle(&mut self, terrain: &wwo_map_lab::battlefield_terrain::BattlefieldTerrain, root: &Path) -> io::Result<()> {
        if self.battle.is_none() {
            let format = match &self.target {
                RenderTarget::Window(_, config) => config.format,
                RenderTarget::Offscreen(texture) => texture.format(),
            };
            let pipeline=self.battle_pipeline.get_or_insert_with(||crate::battle_render::pipeline(&self.device, format));
            self.battle = Some(crate::battle_render::Scene::new(&self.device, &self.queue, format, terrain, root, pipeline.clone())?);
        }
        Ok(())
    }

    pub fn battle_uses_original_model(&self) -> bool {
        self.battle.as_ref().is_some_and(crate::battle_render::Scene::uses_original_model)
    }

    pub fn clear_battle(&mut self) {
        self.battle = None;
    }

    pub fn update_close_terrain(&mut self,camera:&Camera,size:[u32;2],enabled:bool,now:Instant)->[f32;3] {
        if let (Some(detail),Some(terrain))=(&mut self.detail,&self.terrain) {
            if let Some(index)=detail.update(camera,size,enabled,now) {
                if terrain.request_detail(index,detail.catalogue.clone()) {detail.requested(index);}
            }
            let survey=detail.resident.is_some_and(|index| {
                matches!(detail.catalogue.regions[index].surface,terrain_detail::Surface::Survey)
            });
            return [detail.weight,1.,if survey {1.} else {0.}];
        }
        let weight=self.close_extent.and_then(|extent|terrain_detail::viewport(camera,size)
            .map(|corners|terrain_detail::extent_weight(extent,corners))).unwrap_or(0.);
        [weight,0.,0.]
    }

    pub fn close_terrain_ready(&mut self,index:usize,result:Result<Vec<u8>,Diagnostic>)->Result<(),Diagnostic> {
        let Some(detail)=&mut self.detail else {return Ok(());};
        if !detail.awaiting(index) {return Ok(());}
        let blocks=match result {
            Ok(blocks)=>blocks,
            Err(error)=>{
                detail.completed(index,false);
                return Err(error);
            }
        };
        if !detail.completed(index,true) {return Ok(());}
        let region=&detail.catalogue.regions[index];
        let [w,h]=region.size;
        let texture=create_texture_mips(&self.device,[w,h,1],wgpu::TextureFormat::Bc7RgbaUnorm,terrain_detail::MIPS);
        let mut offset=0;
        for (level,[width,height],length) in terrain_detail::mips(region.size) {
            self.queue.write_texture(wgpu::TexelCopyTextureInfo {
                texture:&texture,mip_level:level,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All,
            },&blocks[offset..offset+length],wgpu::TexelCopyBufferLayout {
                offset:0,bytes_per_row:Some(width*4),rows_per_image:None,
            },extent([width,height,1]));
            offset+=length;
        }
        let view=texture.create_view(&Default::default());
        let bounds=buffer(&self.device,std::mem::size_of::<[f32;4]>());
        self.queue.write_buffer(&bounds,0,bytemuck::bytes_of(&region.extent.map(|d| d as f32)));
        self.near.target=None;
        self.close_group=bind(&self.device,&self.close_layout,&[tex_resource(0,&view),buf_resource(1,&bounds)]);
        Ok(())
    }

    pub fn close_terrain_status(&self)->Option<serde_json::Value> {
        self.detail.as_ref().map(terrain_detail::Stream::status)
    }

    pub fn replace_city_models(&mut self, bytes:Vec<u8>) {
        let layer=&mut self.models;
        layer.city_revision+=1;
        layer.city_override=Some(bytes.into());
        let city: Vec<_> = layer.residents.keys().copied().filter(|key|key.is_city()).collect();
        let buffers = city.into_iter().filter_map(|key|layer.residents.remove(&key))
            .flat_map(ResidentModel::into_buffers).collect();
        layer.retire_city_gpu(&self.queue,buffers,0,0);
        layer.city_meshes.clear();
        layer.pending.retain(|key|!key.is_city());
        layer.failed.retain(|key|!key.is_city());
    }

    pub fn model_ready(&mut self, revision:u64,key: ModelKey, mesh: io::Result<ModelMesh>) -> io::Result<()> {
        if key.is_city() && self.models.city_revision!=revision {return Ok(());}
        self.models.complete(&self.device, key, mesh)
    }

    pub fn resident_models(&self) -> Vec<(&'static str, &'static str)> {
        let mut models:Vec<_>=self.models.residents.iter().filter(|(_, resident)|resident.mesh_ready())
            .map(|(key,_)|(key.model(),key.lod())).collect();
        models.sort_unstable();
        models
    }

    pub fn model_instances(&self) -> Vec<(&'static str, usize)> {
        let mut counts:HashMap<_,_>=self.models.residents.iter()
            .map(|(key,model)|(*key,model.transforms.visible().len())).collect();
        for batch in &self.models.city_batches {
            *counts.entry(batch.kit).or_default() += batch.instances.iter().map(|run| run.len()).sum::<usize>();
        }
        let mut models:Vec<_>=counts.into_iter().filter(|&(_,count)|count>0)
            .map(|(key,count)|(key.model(),count)).collect();
        models.sort_unstable();
        models
    }

    pub fn has_model(&self, model:&VisibleModel) -> bool {
        let [low,high]=self.models.lod_range(model);
        low<high && self.models.residents.get(&model.key).is_some_and(ResidentModel::mesh_ready)
    }

    pub(crate) fn city_page_ready(&self, revision: u64, page: usize) -> bool {
        self.models.residents.get(&ModelKey::city_page(revision, page)).is_some_and(ResidentModel::mesh_ready)
    }

    pub(crate) fn city_plan_revision(&self) -> Option<u64> {
        self.city_plan.as_ref().filter(|plan|self.city_plan_active && plan.buffers.count > 0)
            .map(|plan|plan.revision)
    }

    pub(crate) fn city_upload_timing(&self) -> Option<CityUploadTiming> { self.city_upload_timing }

    pub(crate) fn measure_city_loads(&mut self, loads: Option<Arc<ActiveCityLoads>>) {
        self.models.city_loads = loads;
    }

    pub(crate) fn city_render_memory(&self) -> CityRenderMemory {
        let layer = &self.models;
        let (mut resident_page_gpu_bytes, mut resident_kit_gpu_bytes, mut transform_bytes) = (0, 0, 0);
        for (key, model) in layer.residents.iter().filter(|(key, _)| key.is_city()) {
            if key.is_city_page() { resident_page_gpu_bytes += model.gpu_bytes(); }
            else { resident_kit_gpu_bytes += model.gpu_bytes(); }
            transform_bytes += model.transforms.rows.capacity() * size_of::<ModelInstance>();
        }
        CityRenderMemory {
            fixed_gpu_bytes: layer.city_uniforms.size() + self.survey_stencil.bytes(),
            resident_page_gpu_bytes,
            resident_kit_gpu_bytes,
            resident_plan_gpu_bytes: self.city_plan.as_ref().map_or(0, CityPlanGpu::gpu_bytes),
            submitted_upload_payload_bytes: layer.city_submitted.iter()
                .map(|batch| batch.streamed_payload_bytes + batch.draw_payload_bytes).sum(),
            retiring_buffer_gpu_bytes: layer.city_submitted.iter().map(|batch| batch.budget_bytes - batch.streamed_payload_bytes).sum(),
            shared_model_depth_gpu_bytes: layer.depth.as_ref().map_or(0, |([w,h],_)| u64::from(*w) * u64::from(*h) * 4),
            renderer_cpu_bytes: transform_bytes + layer.city_batches.capacity() * size_of::<CityBatchDraw>()
                + layer.city_batch_uniforms.rows.capacity() * size_of::<CityBatchUniform>()
                + (layer.visible.capacity() + layer.previous_visible.capacity()) * size_of::<ModelKey>(),
            decoded_kit_cpu_bytes: layer.city_meshes.values().map(city_models::model_mesh_bytes).sum(),
            pending_kit_jobs: layer.pending.iter().filter(|key| key.is_city()).count(),
            upload_retry: layer.city_upload_due,
        }
    }

    pub(crate) fn maintain_city_gpu(&mut self, now: Instant) -> bool {
        if self.survey_stencil.target.as_ref().is_some_and(|(_,_,used)| now.saturating_duration_since(*used) >= city_models::PAGE_RETENTION) {
            self.survey_stencil.target = None;
        }
        if !self.city_plan_active && self.city_plan.as_ref().is_some_and(|plan| now.saturating_duration_since(plan.used) >= city_models::PAGE_RETENTION) {
            let buffers = self.city_plan.take().unwrap().into_buffers();
            self.models.retire_city_gpu(&self.queue,buffers.into(),0,0);
        }
        self.models.maintain_city_gpu(&self.device,&self.queue,now);
        self.models.city_upload_due
    }
    pub fn update_terrain(&mut self,camera:&Camera,size:[u32;2],now:Instant)->io::Result<()> {
        if let Some(terrain)=&mut self.terrain {
            crate::map_timing::timed("qpk_update_inclusive",||terrain.update(&self.queue,camera,size,now));
            if let Some(water)=&mut self.water_pages {
                crate::map_timing::timed("water_page_update",||water.update(&self.queue,&self.surface.water,camera,size,now))?;
            }
            if terrain.view_demand()>=3 && !self.surface.loaded {
                let landscape=crate::map_timing::timed("first_landscape_textures",||terrain.enable_landscape(&self.device));
                crate::map_timing::timed("first_surface_bind",||self.surface.load(&self.device,&self.queue,landscape))?;
            }
            // A predecoded Z3 page can upload immediately and needs the landscape atlas.
            crate::map_timing::timed("qpk_stream",||terrain.stream_pages(&self.queue,now));
        }
        Ok(())
    }

    // A discontinuous jump has no overlapping ground to reproject. Keep
    // the last presented image while the new page table and water settle.
    // Queue writes must still drain even when we skip the draw.
    pub fn jump_ready(&mut self, camera:&Camera, size:[u32;2], now:Instant) -> bool {
        let Some(terrain)=self.terrain.as_mut() else {return true;};
        if !Landscape::outside_model_scale(camera.mpp,size) {return true;}
        terrain.reveal_pages(&HashSet::new(),now);
        let ready=terrain.selected_ready() && !self.water_pages.as_ref().is_some_and(|p|p.jump_pending());
        if !ready { self.queue.submit([]); }
        ready
    }

    fn prepare_landscape(&mut self,camera:&Camera,size:[u32;2],enabled:bool,now:Instant,seconds:f32,month:f32) {
        let Some(terrain)=&mut self.terrain else {return;};
        let enabled=enabled&&terrain.view_max().max(terrain.view_demand())>=6;
        if let Some(scene)=&mut self.cold_scene {
            if let Some(water)=&self.water_pages {
                scene.forest.prepare(&self.queue,camera,size,enabled && terrain.landscape_cover(),
                    terrain.landscape_revision(),water.revision(),month);
            }
        }
        if enabled && camera.mpp<1460. && terrain.landscape_cover() {
            if self.landscape.is_none() && !Landscape::outside_model_scale(camera.mpp, size) {
                let format=match &self.target {
                    RenderTarget::Window(_, config)=>config.format,
                    RenderTarget::Offscreen(texture)=>texture.format(),
                };
                self.landscape=Some(crate::map_timing::timed("first_landscape_new",||{
                    if let Some(pipelines)=self.landscape_pipelines.take() {
                        Landscape::with_pipelines(&self.device,pipelines)
                    } else {
                        Landscape::new(&self.device,format,[&self.map_layout,&self.pages,&self.close_layout,&self.surface.layout],&self.landscape_shader)
                    }
                }));
            }
        }
        if let Some(layer)=&mut self.landscape {
            crate::map_timing::timed("landscape_prepare",||layer.prepare(&self.queue,camera,size,terrain,enabled,seconds));
            terrain.reveal_pages(layer.awaiting_pages(),now);
        } else {
            terrain.reveal_pages(&HashSet::new(),now);
        }
    }

    pub fn prepare_rivers(&mut self,camera:&Camera,size:[u32;2],enabled:bool) {
        let Some(layer)=&mut self.rivers else {return;};
        let river_start=crate::map_timing::timer();
        if let Some(mesh)=layer.rivers.as_mut().and_then(|rivers|rivers.project(camera,size,enabled)) {
            layer.mesh.upload(&self.device,&self.queue,mesh);
        }
        crate::map_timing::stage_end("rivers_project_upload",river_start);
    }

    pub fn rivers_ready(&mut self,result:Result<Rivers,Diagnostic>)->Result<(),Diagnostic> {
        if let Some(layer)=&mut self.rivers {
            match result {
                Ok(rivers)=>layer.rivers=Some(rivers),
                Err(error)=>{
                    self.rivers=None;
                    return Err(error);
                }
            }
        }
        Ok(())
    }

    pub fn terrain_ready(&mut self,completion:terrain::Completion)->io::Result<()> {
        if let Some(terrain)=&mut self.terrain {terrain.complete(&self.queue,completion)?;}
        Ok(())
    }

    pub fn terrain_regional_ready(&mut self,ticket:terrain::DecodeTicket,result:io::Result<Vec<u8>>)->io::Result<()> {
        if let Some(terrain)=&mut self.terrain {terrain.complete_regional(&self.queue,ticket,result)?;}
        Ok(())
    }

    pub fn terrain_max_level(&self)->u32 {self.terrain.as_ref().map_or(0,Terrain::max_level)}

    pub fn terrain_view_level(&self)->u32 {self.terrain.as_ref().map_or(0,Terrain::view_max)}
    pub fn terrain_viewport_mix(&self)->[[f32;4];2] {self.terrain.as_ref().map_or([[-1.;4];2],Terrain::viewport_mix)}

    pub fn has_near_ground(&self) -> bool {
        self.water_pages.is_some() && self.terrain_max_level() >= 6 && !self.terrain_exact()
    }
    pub fn terrain_exact(&self)->bool {self.terrain.as_ref().is_some_and(Terrain::exact)}

    pub(crate) fn draws_atmosphere(&self,view:&View,camera:&Camera)->bool {
        self.warp_device_loss.is_none() && view.projection_origin[3]==0. && view.road_layer[0]==0
            && (view.settings[1]==0. || camera.mpp>crate::camera::ENTER || view.plain_political_ground())
    }

    pub fn packed_terrain(&self)->bool {self.terrain.as_ref().is_some_and(Terrain::packed)}

    pub fn terrain_status(&self) -> Option<serde_json::Value> {
        self.terrain.as_ref().map(|terrain|{
            let mut status=terrain.status();
            let mut arenas=Vec::new();
            for model in self.models.residents.values() {
                if !arenas.contains(&&model.vertices) {arenas.push(&model.vertices);}
                if !arenas.contains(&&model.indices) {arenas.push(&model.indices);}
            }
            let mut cold_buffers:Vec<_>=arenas.into_iter().map(wgpu::Buffer::size).collect();
            cold_buffers.sort_unstable_by(|a,b|b.cmp(a));
            status["largest_model_buffers"]=serde_json::json!(&cold_buffers[..cold_buffers.len().min(8)]);
            if self.menu_art.binding.is_some() {
                status["menu_art_size"]=self.menu_art.source.size.into();
            }
            if let Some(p)=&self.svg_pages {
                let [wanted,resident,bias]=p.usage();
                status["svg_pages"]=serde_json::json!({"wanted":wanted,"resident":resident,"bias":bias});
            }
            status["legacy_flag_bytes"]=self.map_flag_bytes.into();
            status["country_rows"]=self.hud_type_texture.height().into();
            status["survey_arrays"]=self.survey_arrays.lock().unwrap().iter().filter_map(|a|{
                let t=a.texture.upgrade()?;
                Some(serde_json::json!([t.width(),t.height(),t.mip_level_count(),t.depth_or_array_layers(),
                    format!("{:?}",t.format()),a.slots.iter().filter(|s|s.strong_count()!=0).count()]))
            }).collect::<Vec<_>>().into();
            status["depth_bytes"]=self.models.depth.as_ref().map_or(0,|([w,h],_)|w*h*4).into();
            status["palette_bytes"]=self.palette.size().into();
            status["largest_ui_vertex_bytes"]=self.meshes.iter().map(|m|m.vertex_bytes).max().into();
            status["largest_ui_index_bytes"]=self.meshes.iter().map(|m|m.index_bytes).max().into();
            status["ui_buffers"]=self.meshes.iter().enumerate()
                .filter(|(_,m)|m.vertex_bytes.max(m.index_bytes)>=512*1024)
                .map(|(i,m)|serde_json::json!([i,m.vertex_bytes,m.index_bytes]))
                .collect::<Vec<_>>().into();
            status["flag_pages_pending"]=self.svg_pages.as_ref().is_some_and(|t|t.pending()).into();
            status["flag_bytes"]=(self.map_flag_bytes+self.svg_pages.as_ref().map_or(0,|p|(p.ink.width()*p.ink.height()*4) as usize)).into();
            status["district_mask_bytes"]=self.district_bytes.into();
            status["city_ground_bytes"]=self.surface.city_water.size().into();
            status["near_ground_bytes"]=self.near.target.as_ref()
                .map_or(0,|t|t.size[0]*t.size[1]*(4+2*u32::from(t.slope.is_some()))).into();
            status["political_target_bytes"]=self.near.political.as_ref().map_or(0,|t|t.size[0]*t.size[1]*4).into();
            status["political_runs_bytes"]=self.near.political.as_ref().map_or(0,|t|t.source_bytes).into();
            if let RenderTarget::Window(_,config)=&self.target {
                status["present_mode"]=format!("{:?}",config.present_mode).into();
            }
            status["cold_mesh_upload_ms"]=self.cold_upload_ms.into();
            status["landmark_upload_ms"]=self.cold_meshes.landmark_upload_ms.into();
            status["cold_scene"]=self.cold_scene.as_ref().map(crate::cold_scene::Scene::status).into();
            status["landscape_chunks"]=self.landscape.as_ref().map_or(0,Landscape::visible_chunks).into();
            status["landscape_cached_chunks"]=self.landscape.as_ref().map_or(0,Landscape::cached_chunks).into();
            status["landscape_built_chunks"]=self.landscape.as_ref().map_or(0,Landscape::built_chunks).into();
            status["landscape_pending"]=self.landscape.as_ref().is_some_and(Landscape::pending).into();
            status["surface_material_loaded"]=self.surface.loaded.into();
            status["river_centrelines_ready"]=self.rivers.as_ref().is_some_and(|layer|layer.rivers.is_some()).into();
            if let Some(water)=&self.water_pages {
                status["water_cached_pages"]=water.cached_pages().into();
                let (resident, wanted)=water.status();
                status["water_geometry_resident"]=resident[0].into();
                status["water_geometry_wanted"]=wanted[0].into();
                status["water_geometry_view_resident"]=resident[1].into();
                status["water_geometry_view_wanted"]=wanted[1].into();
                status["water_geometry_view_missing_outside_budget"]=water.missing_view_pages_outside_budget().into();
                status["water_geometry_buffer_bytes"]=self.surface.water.size().into();
                status["water_geometry_handoff_active"]=water.handoff_active().into();
                status["water_viewport_buffer_bytes"]=self.surface.water_pixels.size().into();
            }
            status
        })
    }

    pub fn terrain_frame_samples(&self,camera:&Camera,size:[u32;2])->Option<serde_json::Value> {
        self.terrain.as_ref().map(|terrain|terrain.frame_samples(camera,size))
    }

    pub fn terrain_fading(&self)->bool {
        self.near.target.as_ref().is_some_and(|t|t.moving.is_some())
            || self.svg_pages.as_ref().is_some_and(|t|t.pending())
            || self.terrain.as_ref().is_some_and(Terrain::fading)
            || self.detail.as_ref().is_some_and(terrain_detail::Stream::fading)
            || self.landscape.as_ref().is_some_and(Landscape::needs_redraw)
            || self.water_pages.as_ref().is_some_and(crate::hydrology::WaterPages::pending)
    }

    pub fn landscape_counts(&self)->io::Result<LandscapeCounts> {
        if let Some(scene)=self.cold_scene.as_ref().filter(|s|s.forest.visible()) {
            return Landscape::forest_counts(&self.device,&self.queue,scene.forest.commands());
        }
        self.landscape.as_ref().map_or(Ok(LandscapeCounts::default()),|layer|layer.counts(&self.device,&self.queue))
    }

    pub fn upload_pending(&self) -> bool {
        self.models.city_upload_due || self.regional_upload_active()
    }

    pub fn has_map_targets(&self) -> bool {
        self.near.target.is_some() || self.near.political.is_some() || self.models.depth.is_some()
            || self.surface.last_local.is_some()
    }
    pub fn release_map_targets(&mut self) {
        self.surface.last_local=None;
        self.near.target=None;
        self.near.political=None;
        self.models.depth=None;
        self.survey_stencil.target=None;
        self.relief.release_target();
        if let Some(marked)=&mut self.marked_forest {marked.release_targets();}
        for mesh in &mut self.meshes {
            // The next frame always uploads these transient screen meshes.
            if mesh.vertex_bytes+mesh.index_bytes>=1024*1024 {
                *mesh=MeshBuffers::new(&self.device,256,256);
            }
        }
        // Retire completed submissions without presenting another frame.
        let _=self.device.poll(wgpu::Maintain::Poll);
    }
    pub fn frame_pending(&self) -> bool {
        matches!(&self.target, RenderTarget::Window(s,_) if s.pending)
    }

    pub fn frame_available(&self) -> bool {
        matches!(&self.target, RenderTarget::Window(s,_) if s.ready.is_some())
    }

    pub fn discard_frame(&mut self) {
        if let RenderTarget::Window(s,_) = &mut self.target { s.ready = None; }
    }

    pub fn queue_idle_at_acquire(&self) -> Option<bool> {
        match &self.target {
            RenderTarget::Window(s,_) => Some(s.queue_idle.load(Ordering::Relaxed)),
            _ => None,
        }
    }

    pub fn request_frame(&mut self) -> io::Result<bool> {
        let RenderTarget::Window(s,_) = &mut self.target else { return Ok(true); };
        if s.ready.is_some() { return Ok(true); }
        if !s.pending {
            s.acquire.send(()).map_err(|_| io::Error::other("Surface acquisition stopped"))?;
            s.pending = true;
        }
        Ok(false)
    }

    pub fn frame_ready(&mut self, result: Result<wgpu::SurfaceTexture,wgpu::SurfaceError>, elapsed: Duration) -> io::Result<()> {
        let RenderTarget::Window(s,config) = &mut self.target else { return Ok(()); };
        self.frame_acquire_ms = elapsed.as_secs_f64() * 1000.;
        s.pending = false;
        match result {
            Ok(frame) => s.ready = Some(frame),
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => s.reconfigure = true,
            Err(wgpu::SurfaceError::Timeout) => (),
            Err(e) => return Err(io::Error::other(e)),
        }
        if s.reconfigure {
            s.ready = None;
            s.surface.configure(&self.device,config);
            s.reconfigure = false;
        }
        Ok(())
    }

    pub fn resize(&mut self,size:[u32;2])->io::Result<()> {
        if let RenderTarget::Window(surface,config)=&mut self.target {
            let [width,height]=checked_surface_size(&self.device,size)?;
            if [config.width,config.height]==[width,height] && !surface.reconfigure {return Ok(());}
            self.near.political=None;
            self.near.target=None;
            config.width=width;config.height=height;
            surface.ready = None;
            if surface.pending { surface.reconfigure = true; }
            else { surface.surface.configure(&self.device,config); }
        }
        Ok(())
    }
    pub fn political_colors(&self, size:usize) -> Vec<u8> {
        self.pending_palette.as_ref().unwrap_or(&self.uploaded_palette)[..size].to_vec()
    }

    pub fn set_politics(&mut self, palette: Vec<u8>, flags: &[FlagUniform; 256]) {
        if palette.len() as u64 > self.palette.size() {
            self.palette = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Map palette"), size: (palette.len() as u64).next_power_of_two(),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
            });
            self.globals = globe_group(&self.device,&self.map_layout,&self.view,&self.menu_sampler,
                &self.world_sampler,&self.palette,&self.globe_textures);
            self.uploaded_palette.clear();
        }
        if let Some(pages) = &mut self.svg_pages { pages.invalidate(); }
        self.pending_palette = Some(palette);
        let flag_bytes = bytemuck::cast_slice(flags);
        if self.uploaded_flag_poses != flag_bytes {
            let size=if self.flag_poses.width()==16 {[16,256,1]} else {[2048,2,1]};
            write_texture_region(&self.queue,&self.flag_poses,size,4,flag_bytes,0,wgpu::Origin3d::ZERO);
            self.uploaded_flag_poses.clear();
            self.uploaded_flag_poses.extend_from_slice(flag_bytes);
        }
    }

    fn upload_palette(&mut self, encoder: &mut wgpu::CommandEncoder) {
        let Some(bytes) = self.pending_palette.take() else { return; };
        let mut ranges = Vec::new();
        changed_ranges::<{ wgpu::COPY_BUFFER_ALIGNMENT as usize }>(&self.uploaded_palette, &bytes, |range| {
            ranges.push(range);
        });
        if ranges.len() <= MAX_DIRECT_PALETTE_WRITES {
            for range in ranges {
                self.queue.write_buffer(&self.palette, range.start as u64, &bytes[range]);
            }
        } else {
            // A queue write allocates staging per range. Pack sparse changes into one copy source.
            let mut data = Vec::with_capacity(ranges.iter().map(|range| range.len()).sum());
            for range in &ranges {
                data.extend_from_slice(&bytes[range.clone()]);
            }
            let staging = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Map palette updates"),
                contents: &data,
                usage: wgpu::BufferUsages::COPY_SRC,
            });
            let mut offset = 0;
            for range in ranges {
                let size = range.len() as u64;
                encoder.copy_buffer_to_buffer(&staging, offset, &self.palette, range.start as u64, size);
                offset += size;
            }
        }
        self.uploaded_palette = bytes;
    }
    // The overview must be resident before the window draws its first frame.
    pub fn upload_overview(&self, tile: &Tile, pixels: Pixels, pieces: Option<PieceTexture>) -> Page {
        // Retire the cold geometry staging buffers before uploading the
        // overview. Neither fence is used when changing map modes.
        let geometry = self.queue.submit([]);
        let _ = self.device.poll(wgpu::Maintain::WaitForSubmissionIndex(geometry));
        let mut prepared = self.prepare_map_page(tile, pixels, pieces, false);
        prepared.upload_politics(&self.queue, usize::MAX);
        if let (Some(cpu),Some(politics))=(&mut prepared.page.overview,prepared.politics) {
            cpu.ids=politics.pieces.map_or_else(||prepared.page.ids.bytes.clone(),|p|p.bytes);
        }
        let overview = self.queue.submit([]);
        let _ = self.device.poll(wgpu::Maintain::WaitForSubmissionIndex(overview));
        prepared.page
    }

    pub fn previous_ink_scale(&self) -> f32 {
        self.svg_pages.as_ref().or(self.suspended_flags.as_ref()).map_or(0., |pages| pages.last_complete_scale)
    }

    pub fn awaiting_flag_ink(&self)->bool {
        self.svg_pages.as_ref().is_some_and(|pages|pages.missing_visible())
    }

    pub fn update_overview(&mut self,base:&mut Page,view:&View,camera:&Camera,size:[u32;2],
                           index:&crate::world::Index,frames:&crate::flag_territory::TerritoryFrames,ink_target:Option<&Camera>) {
        let mpp=camera.mpp;
        let runs=frames.political_runs();
        let resolve=crate::flag_territory::vector_flags(mpp)
            && view.settings[1]==1. && view.settings[2]>0.5 && view.administration[0]!=0
            && view.viewport[3]==1. && view.map_style[1]>0.5 && view.projection_origin[3]==0.
            && view.selection[1]==0. && view.selection[2]==0. && view.road_layer[1]==0
            && frames.political_runs_cover(camera,size);
        if !resolve || self.near.political.as_ref().is_some_and(|t|t.size!=size) {
            // Keep the shared colour attachment across a direct transition
            // to near terrain. Its key includes the political mode.
            let previous=self.near.political.take();
            if mpp>=crate::flag_territory::FLAG_START_MPP || view.viewport[3]!=1. {
                self.near.target=None;
            } else if let Some(old)=previous.filter(|t|t.size==size && self.near.target.is_none()) {
                self.near.target=Some(NearGround::ground(&self.device,size,&self.pages,&self.fallback,old.pieces,false));
            }
        }
        // Drop the outgoing bind groups before allocating the incoming
        // buffers on a long jump. Never block an interactive frame on a fence.
        // The vector flag path also relinquishes the street buffer at distance.
        let drop_streets=view.viewport[2]*(crate::camera::EARTH as f32)>=250.;
        let approaching=ink_target.is_some_and(|dest|dest.mpp<mpp);
        if drop_streets {crate::map_timing::timed("city_ground",||self.surface.update_city_ground(&self.device,view,camera,size,approaching));}
        let approaching_ink=ink_target.is_some_and(|c|c.mpp>=crate::flag_territory::FLAG_START_MPP);
        let svg=view.settings[1]==1. && view.settings[2]>0.5
            // Preserve prefetch on the way to 50 km. The 20 km stop itself
            // has no political ink, even when the player leaves it parked.
            // Keep a small atlas beside city buffers. Large atlases retain
            // their CPU pages and the always-bound coarse mip instead.
            && (mpp>250. || approaching_ink || self.svg_pages.as_ref().is_some_and(|p|p.ink.height()<=512));
        let mut rebind=false;
        if svg {
            let pages=self.svg_pages.get_or_insert_with(||self.suspended_flags.take()
                .unwrap_or_else(||flag_pages::Pages::new(&self.flag_poses)));
            if let Ok(flags)=bytemuck::try_cast_slice(&self.uploaded_flag_poses) {
                crate::map_timing::timed("svg_pages", || {
                    let warm=pages.warm_view(ink_target.filter(|_|mpp>250. || approaching_ink));
                    if mpp<=250. && !approaching_ink && !pages.pending() { return; }
                    let request=warm.as_ref().unwrap_or(camera);
                    let legacy=view.administration[0]==0;
                    pages.update(&self.device,&self.queue,frames,flags,request,size,resolve,legacy);
                    pages.remember_complete_scale(request,legacy);
                });
            }
            if self.flag_poses!=pages.ink {
                self.flag_poses=pages.ink.clone();
                rebind=true;
            }
        } else if let Some(mut pages)=self.svg_pages.take() {
            self.flag_poses=create_texture(&self.device,[16,256,1],wgpu::TextureFormat::Rgba8Unorm);
            if !self.uploaded_flag_poses.is_empty() {
                write_texture_region(&self.queue,&self.flag_poses,[16,256,1],4,&self.uploaded_flag_poses,0,wgpu::Origin3d::ZERO);
            }
            pages.suspend(&self.flag_poses);
            self.suspended_flags=Some(pages);
            rebind=true;
        }
        if rebind {
            self.globe_textures[2]=self.flag_poses.create_view(&Default::default());
            self.globals=globe_group(&self.device,&self.map_layout,&self.view,&self.menu_sampler,
                &self.world_sampler,&self.palette,&self.globe_textures);
        }
        crate::map_timing::timed("overview_textures",||self.update_political_overview(base,view,mpp,resolve));
        if !drop_streets {crate::map_timing::timed("city_ground",||self.surface.update_city_ground(&self.device,view,camera,size,false));}
        if !resolve {return;}
        if self.near.political.is_none() {
            let pieces=self.near.target.take().filter(|t|t.size==size)
                .map_or_else(||NearGround::attachment(&self.device,size),|t|t.color);
            self.near.political=Some(PoliticalTarget::new(&self.device,&self.pages,size,&self.fallback,pieces));
        }
        let target=self.near.political.as_mut().unwrap();
        if target.source.as_ref().is_none_or(|(v,_,_)|*v!=runs.version) {
            let dims=[1024,(runs.texels.len()/1024) as u32,1];
            let (_,source,tex)=target.source.take().filter(|(_,_,t)|t.height()>=dims[1]).unwrap_or_else(|| {
                // Growing by a few rows on each zoom tick can leave several
                // old textures in flight. Reuse the current allocation class.
                let h=dims[1].next_power_of_two().min(self.device.limits().max_texture_dimension_2d);
                let tex=create_texture(&self.device,[1024,h,1],wgpu::TextureFormat::Rgba32Uint);
                let data=tex.create_view(&Default::default());
                let source=bind(&self.device,&self.pages,&[buf_resource(0,&base.uniform),
                    tex_resource(1,&self.fallback[0]),tex_resource(2,&self.fallback[0]),
                    tex_resource(3,&self.fallback[1]),tex_resource(4,&data)]);
                (runs.version,source,tex)
            });
            write_texture(&self.queue,&tex,dims,16,bytemuck::cast_slice(&runs.texels));
            target.source_bytes=tex.height() as usize*1024*16;
            target.source=Some((runs.version,source,tex));
            target.resolved=None;
        }
        if self.pending_palette.is_some() {target.resolved=None;}
        target.draws.clear();
        for (i,&id) in runs.layers.iter().enumerate() {
            let rect=if id==0 {Some([0,0,size[0],size[1]])} else {index.scissor(id,camera,size)};
            if let Some(r)=rect {target.draws.push((i as u32,r));}
        }
    }

    fn update_political_overview(&mut self,base:&mut Page,view:&View,mpp:f64,resolve:bool) {
        // Thematic modes can show IDs at any scale.
        let flags=view.settings[1]>=1.5 || view.selection[1]!=0. || view.selection[2]!=0. || view.road_layer[1]!=0
            || (view.settings[1]==1. && mpp>=crate::flag_territory::FLAG_START_MPP);
        let Some(cpu)=&mut base.overview else {return;};
        let visible=flags && !resolve;
        if visible==cpu.resident {return;}
        let bytes=cpu.ids.len()+cpu.selectors.as_ref().map_or(0,Vec::len);
        let mut admin=None;
        let mut mask=None;
        if visible {
            let [w,h]=cpu.size;
            let tex=create_texture(&self.device,[w,h,1],cpu.format);
            write_texture(&self.queue,&tex,[w,h,1],cpu.format.block_copy_size(None).unwrap(),&cpu.ids);
            admin=Some(tex.create_view(&Default::default()));
            if let Some(data)=&cpu.selectors {
                mask=Some(blocks::admin_view(&self.device,&self.queue,w*2,data));
            }
            base.bytes+=bytes;
        } else {base.bytes-=bytes;}
        base.group=bind(&self.device,&self.pages,&[buf_resource(0,&base.uniform),
            tex_resource(1,mask.as_ref().unwrap_or(&self.fallback[0])),
            tex_resource(2,cpu.cover.as_ref().unwrap_or(&self.fallback[0])),
            tex_resource(3,cpu.city.as_ref().unwrap_or(&self.fallback[1])),
            tex_resource(4,admin.as_ref().unwrap_or(&self.fallback[2]))]);
        cpu.resident=visible;
    }

    // Match prepare_map_page(..., picking_only=true) when a previously
    // visible survey crosses into the vector pass. Keep CPU IDs and city
    // ink in place so switching modes does not require a second upload.
    pub fn release_regional_politics(&self, page:&mut Page, city:bool) {
        let layer=page.city_layer.take();
        page.group=bind(&self.device,&self.pages,&[buf_resource(0,&page.uniform),
            tex_resource(1,&self.fallback[0]),tex_resource(2,&self.fallback[0]),
            tex_resource(3,layer.as_ref().map_or(&self.fallback[1],|(view,_)|view)),
            tex_resource(4,&self.fallback[2])]);
        page.bytes=layer.map_or(0,|(_,bytes)|bytes);
        page.near_city=city;
        page.picking_only=!city;
    }

    pub fn bind_prefetched_city(&self,page:&mut Page) {
        let Some(city)=page.prefetched_city.take() else {return;};
        let [w,h]=city.size;
        let slot=self.survey_slot(w,h,city.mips.len() as u32,city.format);
        let mut bytes=0;
        for (level,data) in city.mips.iter().enumerate() {
            let size=[(w>>level).max(1),(h>>level).max(1),1];
            blocks::upload(&self.queue,&slot.texture,size,data,level as u32,slot.layer);
            bytes+=data.len();
        }
        let view=slot.texture.create_view(&wgpu::TextureViewDescriptor {
            dimension:Some(wgpu::TextureViewDimension::D2),
            base_array_layer:slot.layer,array_layer_count:Some(1),..Default::default()
        });
        page.group=bind(&self.device,&self.pages,&[buf_resource(0,&page.uniform),
            tex_resource(1,&self.fallback[0]),tex_resource(2,&self.fallback[0]),
            tex_resource(3,&view),tex_resource(4,&self.fallback[2])]);
        page.city_layer=Some((view,bytes));
        page._survey_slot=Some(slot);
        page.bytes+=bytes;
        page.picking_only=false;
    }

    pub fn queue_regional_upload(&mut self, id: usize, requested: Instant, tile: Tile,
                                 pixels: Pixels, pieces: Option<PieceTexture>, near:bool) {
        self.regional_upload = Some(RegionalUpload { id, requested, page: RegionalPage::Decoded(tile, pixels, pieces, near) });
    }

    pub fn regional_upload_active(&self) -> bool {
        self.regional_upload.is_some()
    }

    pub fn resolve_regional_upload(&mut self, candidates: &[usize]) -> Option<(usize, Instant, Option<Page>)> {
        let upload = self.regional_upload.as_ref()?;
        let wanted = candidates.contains(&upload.id);
        if wanted && !matches!(upload.page, RegionalPage::Ready(_)) {
            return None;
        }
        let RegionalUpload { id, requested, page } = self.regional_upload.take().unwrap();
        let ready = match page {
            RegionalPage::Ready(page) if wanted => Some(page),
            _ => None,
        };
        Some((id, requested, ready))
    }

    fn advance_regional_upload(&mut self) {
        let Some(mut upload) = self.regional_upload.take() else { return; };
        let mut prepared = match upload.page {
            RegionalPage::Decoded(tile, pixels, pieces, near) => self.prepare_map_page(&tile, pixels, pieces, near && !tile.city_ink_only),
            RegionalPage::Uploading(prepared) => prepared,
            RegionalPage::Ready(_) => {
                self.regional_upload = Some(upload);
                return;
            }
        };
        upload.page = if prepared.upload_politics(&self.queue, POLITICAL_UPLOAD_BUDGET) {
            RegionalPage::Ready(prepared.page)
        } else {
            RegionalPage::Uploading(prepared)
        };
        self.regional_upload = Some(upload);
    }

    pub fn compress_city(&self, tile: &Tile) -> bool {
        blocks::supported(&self.device) && tile.size.iter().all(|n| n%4==0)
    }

    fn prepare_map_page(&self, tile: &Tile, pixels: Pixels, mut pieces: Option<PieceTexture>, picking_only:bool) -> PreparedMapPage {
        let mut encoded = pixels.city_blocks.into_iter();
        let domain = pixels.ids.admin_domain;
        let uniform=self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:None,
            contents:bytemuck::bytes_of(&TileState::new(tile,1.,[0.;4],[0.;4],domain)),usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST});
        let [w,h]=tile.size;
        let rgba = matches!(domain, AdministrativeIdDomain::HistoricalAndFixed | AdministrativeIdDomain::Refined);
        let wide = pieces.as_ref().is_some_and(|p| p.wide);
        let owner_format = match (rgba, wide) {
            (true, true) => wgpu::TextureFormat::Rgba32Uint,
            (true, false) => wgpu::TextureFormat::Rgba16Uint,
            (false, true) => wgpu::TextureFormat::Rg32Uint,
            (false, false) => OWNER_FORMAT,
        };
        // At street scale the political overlay is fully transparent. Keep
        // the source IDs for hit testing without allocating a duplicate GPU page.
        let packed=!picking_only && rgba && self.warp_device_loss.is_none() && self.terrain_max_level()>0
            && pieces.as_mut().is_some_and(|p|blocks::packed_ids(p,w as usize,tile.political_size()[1] as usize).is_some());
        let selectors=if !packed && tile.level==0 && rgba && blocks::supported(&self.device) && self.warp_device_loss.is_none()
            && self.terrain_max_level()>0 {
            pieces.as_mut().and_then(|p|blocks::admin(p,w as usize,tile.political_size()[1] as usize))
        } else {None};
        let owner_width=if packed {w/4} else if selectors.is_some(){w/2}else{w};
        let owner_bytes = if picking_only {0} else {pieces.as_ref().map_or(pixels.ids.bytes.len(), |p| p.bytes.len())};
        let politics = (owner_bytes != 0).then(|| {
            let channels = owner_format.block_copy_size(None).unwrap();
            let size = [owner_width, (owner_bytes / (owner_width * channels) as usize) as u32];
            let rows = PoliticalRows { size, channels, next_row: 0 };
            debug_assert!(rows.row_bytes() <= POLITICAL_UPLOAD_BUDGET);
            PoliticalTexture {
                texture: create_texture_mips(&self.device, [size[0], size[1], 1], owner_format, 1),
                rows, pieces,
            }
        });
        // Natural maps sample QPK heights and QWG water. Keep the original
        // CPU bytes for picking, but allocate the old height texture only for
        // the legacy renderer and the separate WARP overview.
        let legacy = if self.terrain_max_level() == 0 || self.warp_device_loss.is_some() {
            pixels.terrain.as_slice()
        } else { &[] };
        // Only omit levels below the finest possible camera footprint.
        // Historic city pages are always sampled through city_ink.
        let mut skip=0u32;
        if tile.city_ink_only && !pixels.city.is_empty() {
            let [west,south,east,north]=tile.bounds;
            let lat=if south*north<=0. {0.} else {south.abs().min(north.abs())};
            let texel=111195.*((east-west)*lat.to_radians().cos().max(0.08)/w as f64)
                .min((north-south)/h as f64);
            while skip+1<tile.city_levels() && texel*(2u32<<skip) as f64<=crate::camera::MIN_MPP &&
                w%(8<<skip)==0 && h%(8<<skip)==0 {skip+=1;}
        }
        let red_only=pixels.city.chunks_exact(2).all(|rg|rg[1]==0);
        let survey_green=picking_only && tile.level>0 && tile.city && !red_only && !tile.city_ink_only && w%4==0 && h%4==0
            && blocks::supported(&self.device) && pixels.city.chunks_exact(2).all(|rg|rg[0]==0);
        let single_plane=red_only || survey_green;
        let mut survey_slot=None;
        let mut prefetched_city=None;
        let mut textures=[
            (wgpu::TextureFormat::Rgba8Unorm,legacy),
            (wgpu::TextureFormat::Rgba8Unorm,if picking_only {&[][..]} else {pixels.cover.as_slice()}),
            (wgpu::TextureFormat::Rg8Unorm,pixels.city.as_slice()),
        ].into_iter().enumerate().map(|(index,(format,data))|{
            if let (0,Some(bytes))=(index,&selectors) {
                return Some(blocks::admin_view(&self.device,&self.queue,w,bytes));
            }
            if data.is_empty(){return None;}
            let levels=match index {
                1 if tile.surface_span>0 => w.max(h).ilog2()+1,
                2 => tile.city_levels(),
                _ => 1,
            };
            let layer_start=crate::map_timing::timer();
            let bc=index==2 && self.compress_city(tile);
            let gpu_format=if !bc {format} else if single_plane {
                wgpu::TextureFormat::Bc4RUnorm
            } else {wgpu::TextureFormat::Bc5RgUnorm};
            let first=if index==2 {skip}else{0};
            if bc && picking_only && tile.city && !tile.city_ink_only && tile.level>0 {
                let mut start=0;
                let mips=(0..levels).map(|level| {
                    let dims=[(w>>level).max(1),(h>>level).max(1),1];
                    let end=start+(dims[0]*dims[1]*2) as usize;
                    let mut bytes=encoded.next().unwrap_or_else(|| blocks::encode(dims,&data[start..end],true));
                    if single_plane {blocks::retain_plane(&mut bytes,usize::from(survey_green));}
                    start=end;
                    bytes
                }).collect();
                prefetched_city=Some(Box::new(PrefetchedCity{size:[w,h],format:gpu_format,mips}));
                return None;
            }
            let (tex,layer)=if bc {
                let slot=self.survey_slot(w>>first,h>>first,levels-first,gpu_format);
                let pair=(slot.texture.as_ref().clone(),slot.layer);
                survey_slot=Some(slot);
                pair
            } else {(create_texture_mips(&self.device,[w>>first,h>>first,1],gpu_format,levels-first),0)};
            let channels=format.block_copy_size(None).unwrap();
            let mut start=0;
            for level in 0..levels {
                let size=[(w>>level).max(1),(h>>level).max(1),1];
                let end=start+(size.into_iter().product::<u32>()*channels) as usize;
                let compressed = if bc { encoded.next() } else { None };
                if level>=first {
                    if let Some(mut bytes) = compressed {
                        if single_plane { blocks::retain_plane(&mut bytes,0); }
                        blocks::upload(&self.queue,&tex,size,&bytes,level-first,layer);
                    } else if bc {blocks::write(&self.queue,&tex,size,&data[start..end],level-first,layer);}
                    else {write_texture_mip(&self.queue,&tex,size,channels,&data[start..end],level-first);}
                }
                start=end;
            }
            let view=tex.create_view(&wgpu::TextureViewDescriptor{
                dimension:Some(wgpu::TextureViewDimension::D2),
                base_array_layer:layer,array_layer_count:Some(1),..Default::default()
            });
            if let Some(start)=layer_start {crate::map_timing::sample(|end|crate::map_timing::Event::LayerUpload{
                layer:["terrain","cover","city"][index],cpu_ms:crate::map_timing::delta_ms(end,start),bytes:data.len(),levels});}
            Some(view)
        }).collect::<Vec<_>>();
        let layer=|index:usize| textures[index].as_ref().unwrap_or_else(||&self.fallback[index.saturating_sub(1)]);
        let political_view = politics.as_ref().map(|p| p.texture.create_view(&Default::default()));
        let group=bind(&self.device,&self.pages,&[buf_resource(0,&uniform),tex_resource(1,layer(0)),
            tex_resource(2,layer(1)),tex_resource(3,layer(2)),
            tex_resource(4,political_view.as_ref().unwrap_or(&self.fallback[2]))]);
        let city_bytes=if prefetched_city.is_some() || pixels.city.is_empty(){0}else{
            (skip..tile.city_levels()).map(|l|{
                let (x,y)=((w>>l).max(1),(h>>l).max(1));
                if blocks::supported(&self.device) && w%4==0 && h%4==0 {
                    (x.div_ceil(4)*y.div_ceil(4)*if single_plane {8}else{16}) as usize
                }else{(x*y*2) as usize}
            }).sum()
        };
        let bytes=legacy.len()+city_bytes+owner_bytes+selectors.as_ref().map_or(0,Vec::len)+if picking_only {0} else {pixels.cover.len()};
        let water=pixels.terrain.chunks_exact(4).map(|p|p[2]).collect();
        let overview=politics.as_ref().filter(|_|tile.level==0 && self.terrain_max_level()>0
            && self.warp_device_loss.is_none()).map(|p|Box::new(Overview{
                selectors,ids:Vec::new(),size:p.rows.size,format:owner_format,
                cover:textures[1].clone(),city:textures[2].clone(),resident:true,
            }));
        let city_layer=textures[2].take().map(|view|(view,city_bytes));
        let page = Page { overview, group, uniform, ids: Arc::new(pixels.ids), water, bytes, city_layer,_survey_slot:survey_slot,survey_green,
            picking_only:picking_only && (!tile.city || prefetched_city.is_some()), near_city:picking_only && tile.city,
            prefetched_city };
        PreparedMapPage { page, politics }
    }
    fn prepare_static_overlay(device:&wgpu::Device,queue:&wgpu::Queue,
        draw:Option<(u64,&Mesh)>,cache:&mut Option<(u64,MeshBuffers)>)
    {
        if let Some((revision,mesh))=draw {
            if cache.as_ref().is_none_or(|(previous,_)|*previous!=revision) {
                let (previous,buffers)=cache.get_or_insert_with(|| {
                    (revision,MeshBuffers::new(device,4096,2048))
                });
                buffers.upload(device,queue,mesh);
                *previous=revision;
            }
        }
    }

    fn prepare_city_plan(&mut self, draw: Option<(u64, &Mesh)>, uploads: &mut CityUploads, now: Instant) -> bool {
        let Some((revision, mesh)) = draw else {
            if std::mem::replace(&mut self.city_plan_active, false) {
                if let Some(plan) = self.city_plan.as_mut() { plan.used = now; }
            }
            return false;
        };
        let vertices = bytemuck::cast_slice::<_, u8>(&mesh.vertices);
        let indices = bytemuck::cast_slice::<_, u8>(&mesh.indices);
        let needed = [vertices.len() as u64, indices.len() as u64];
        if self.city_plan.as_ref().is_none_or(|plan| {
            needed[0] > plan.buffers.vertex_bytes || needed[1] > plan.buffers.index_bytes
        }) {
            let Some(plan) = uploads.allocate(needed.iter().sum(), 2, || CityPlanGpu {
                revision, used:now, uploaded:[0;2],
                buffers:MeshBuffers::new(&self.device,needed[0],needed[1]),
            }) else {
                if std::mem::replace(&mut self.city_plan_active, false) {
                    if let Some(plan) = self.city_plan.as_mut() { plan.used = now; }
                }
                return false;
            };
            if let Some(old) = self.city_plan.replace(plan) {
                self.models.retire_city_gpu(&self.queue,old.into_buffers().into(),0,0);
            }
        }
        self.city_plan_active = true;
        let plan = self.city_plan.as_mut().unwrap();
        plan.used = now;
        if plan.revision != revision {
            plan.revision = revision;
            plan.uploaded = [0;2];
        }
        uploads.write(&self.queue,&plan.buffers.vertex,vertices,&mut plan.uploaded[0]);
        uploads.write(&self.queue,&plan.buffers.index,indices,&mut plan.uploaded[1]);
        let ready = plan.uploaded == [vertices.len(),indices.len()];
        plan.buffers.count = if ready { mesh.indices.len() as u32 } else { 0 };
        ready
    }

    fn prepare_transport(&mut self, overlay: Option<TransportOverlay<'_>>) -> [bool;3] {
        let Some(overlay)=overlay else {return [false;3];};
        for (draw,cache) in [(overlay.network,&mut self.transport_network),(overlay.economy,&mut self.transport_economy),
            (overlay.vehicles,&mut self.transport_vehicles)] {
            Self::prepare_static_overlay(&self.device,&self.queue,draw,cache);
        }
        [overlay.network.is_some(),overlay.economy.is_some(),overlay.vehicles.is_some()]
    }

    fn wait_for_warp<T>(&self, ready: &mpsc::Receiver<T>, stage: &str) -> io::Result<T> {
        let loss = self.warp_device_loss.as_ref().expect("WARP renderer");
        let deadline = Instant::now() + Duration::from_secs(75);
        loop {
            let _ = self.device.poll(wgpu::Maintain::Poll);
            if let Some(error) = loss.lock().unwrap().as_ref() {
                return Err(io::Error::other(format!("{stage}: {error}")));
            }
            match ready.recv_timeout(Duration::from_millis(10)) {
                Ok(result) => return Ok(result),
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                Err(error) => return Err(io::Error::other(format!("{stage}: {error}"))),
            }
        }
    }

    pub(crate) fn surface_presented_at(&self) -> Option<Instant> { self.surface_presented_at }

    pub fn render(&mut self, view:&View,base:&Page,pages:&[(&Page,&Tile,[u32;4],f32)],
                  meshes:&[(Mesh,Ink)],journal:&[(Mesh,Ink)],fade:Option<&crate::ui::Layers>,seconds:f32,show_map:bool,capture:Option<&Path>,models:&[VisibleModel],
                  city_plan:Option<PlanDraw<'_>>,transport:Option<TransportOverlay<'_>>,
                  (camera,landscape_enabled,moving,now):(&Camera,bool,bool,Instant),
                  battle:Option<BattleFrame<'_>>,timing_frame:Option<usize>)->io::Result<Option<io::Result<()>>> {
        self.surface_presented_at=None;
        if let Some(job)=&self.marked_job {
            match job.ready.try_recv() {
                Ok(forest)=>{
                    self.marked_forest=Some(forest);
                    self.marked_job=None;
                }
                Err(mpsc::TryRecvError::Disconnected)=>{
                    eprintln!("Military forest worker stopped, keeping regular map");
                    self.marked_job=None;
                }
                Err(mpsc::TryRecvError::Empty)=>(),
            }
        }
        // Keep the software adapter on the world overview, with the regular HUD compositing pass.
        let audit_overview = self.warp_device_loss.is_some();
        let pages = if audit_overview { &[][..] } else { pages };
        let map_frame = !audit_overview && battle.is_none();
        let show_atmosphere = show_map && map_frame && self.draws_atmosphere(view,camera);
        let building_light=if show_atmosphere && view.settings[1]==0. && view.map_style[1]>0.5
            && view.viewport[3]==1. && view.road_layer[1]==0 && camera.mpp<120.
            && self.cold_scene.as_ref().is_some_and(|scene|scene.residential_active()) {
            view.building_light(camera.mpp)
        } else {0};
        if !show_map && self.has_map_targets() { self.release_map_targets(); }
        let layers=||meshes.iter().chain(journal).chain(fade.into_iter().flatten());
        let country=layers().any(|(mesh,ink)|matches!(ink,Ink::CountryText) && !mesh.indices.is_empty());
        let glyph_start=crate::map_timing::timer();
        let mut h=crate::formal_ui::system_glyphs::resident_rows();
        if country {h=h.max(crate::ui::country_labels::fonts::resident_rows());}
        if h>self.hud_type_texture.height() {
            (self.hud_type_texture,self.hud_type,self.country_type)=glyph_views(&self.device,&self.queue,
                &self.menu_layout,&self.menu_sampler,&self.hud_alpha,h.next_multiple_of(256));
        }
        crate::formal_ui::system_glyphs::upload(|[x,y], pixels| {
            let cell = crate::formal_ui::system_glyphs::CELL;
            write_texture_region(&self.queue, &self.hud_type_texture, [cell,cell,1], 1, &glyph_alpha(pixels), 0, wgpu::Origin3d { x, y, z: 0 });
        });
        if country {
            crate::ui::country_labels::fonts::upload(|[x,y],[width,height],pixels| {
                write_texture_region(&self.queue,&self.hud_type_texture,[width,height,1],1,&glyph_alpha(pixels),0,wgpu::Origin3d{x,y,z:1});
            });
        }
        crate::map_timing::stage_end("glyph_upload",glyph_start);
        let frame=if let RenderTarget::Window(surface,config)=&mut self.target {
            if let Some(ready) = surface.ready.take() { Some(ready) }
            else {
                // Only the initial splash draw happens before the event loop.
                if surface.pending { return Ok(None); }
                let start = Instant::now();
                let result = surface.surface.get_current_texture();
                self.frame_acquire_ms = start.elapsed().as_secs_f64() * 1000.;
                match result {
                    Ok(frame)=>Some(frame),
                    Err(wgpu::SurfaceError::Outdated|wgpu::SurfaceError::Lost)=>{
                        surface.surface.configure(&self.device,config);return Ok(None);
                    }
                    Err(wgpu::SurfaceError::Timeout)=>return Ok(None),
                    Err(e)=>return Err(io::Error::other(e))
                }
            }
        }else{None};
        let size=match &self.target {
            RenderTarget::Window(_,config)=>[config.width,config.height],
            RenderTarget::Offscreen(texture)=>[texture.width(),texture.height()],
        };
        if battle.is_none() { crate::map_timing::timed("regional_upload",||self.advance_regional_upload()); }
        if map_frame {crate::map_timing::timed("landscape_total_inclusive",||self.prepare_landscape(camera,size,landscape_enabled,now,seconds,view.axes[1][3]));}
        let city_start=crate::map_timing::timer();
        self.maintain_city_gpu(now);
        let mut encoder=self.device.create_command_encoder(&Default::default());
        if map_frame || (audit_overview && show_map) { self.upload_palette(&mut encoder); }
        let submitted = self.models.city_submitted.iter().map(|batch|batch.budget_bytes).sum::<u64>();
        let resident = self.models.residents.iter().filter(|(key,_)|key.is_city()).map(|(_,model)|model.gpu_bytes()).sum::<u64>();
        let used = submitted + resident + self.models.city_uniforms.size() + self.survey_stencil.bytes()
            + self.city_plan.as_ref().map_or(0,CityPlanGpu::gpu_bytes);
        let reclaiming = submitted != 0 || self.models.residents.keys().any(|key|key.is_city() && !self.models.visible.contains(key));
        let mut city_uploads = CityUploads { started:Instant::now(),used,written:0,draw_payload:0,
            draw_time:Duration::ZERO,costs:self.city_upload_costs.next_frame(),retry:false,reclaiming,
            cpu:timing_frame.map(|_| Duration::ZERO) };
        let city_plan=city_plan.filter(|_|show_map && battle.is_none());
        let replaces_survey = city_plan.is_some_and(|plan| plan.replaces_survey_ink);
        let stencil_ready = !replaces_survey || self.survey_stencil.prepare(&self.device,size,&mut city_uploads,now);
        let plan_geometry = city_plan.filter(|_| stencil_ready).map(|plan| (plan.revision,plan.mesh));
        let draw_city_plan=self.prepare_city_plan(plan_geometry,&mut city_uploads,now);
        let logistics = transport.as_ref().is_some_and(|layer|layer.logistics);
        let [draw_network,draw_economy,draw_vehicles]=self.prepare_transport(transport.filter(|_|show_map && battle.is_none() && view.road_layer[0]==0));
        let (texture,copy_src)=match &self.target {
            RenderTarget::Window(_,config)=>(&frame.as_ref().unwrap().texture,config.usage.contains(wgpu::TextureUsages::COPY_SRC)),
            RenderTarget::Offscreen(texture)=>(texture,true),
        };
        let [w,h]=[texture.width(),texture.height()];
        let format=texture.format();
        crate::map_timing::stage_end("city_palette_transport_prep",city_start);
        let model_start=crate::map_timing::timer();
        if map_frame {
            let cold = self.cold_scene.as_ref().filter(|_| show_map);
            self.models.prepare(&self.device,&self.queue,[w,h],models,camera.mpp as f32,&mut city_uploads,cold);
        } else { self.models.idle(now); }
        crate::map_timing::stage_end("model_prepare",model_start);
        let upload_start=crate::map_timing::timer();
        let cache_political=map_frame && show_map && self.near.political.is_some()
            && view.projection_axes[1][3]>0. && self.terrain.is_some() && self.water_pages.is_some();
        let grid_enabled = map_frame && show_map && view.map_style[3]>0. && view.projection_origin[3]<=0.5;
        if let Some(water)=&mut self.water_pages {
            water.update_grid(camera,[w,h],grid_enabled,moving)?;
        }
        if map_frame || (audit_overview && show_map) {
            let mut frame_view=*view;
            frame_view.projection_axes[0][3]=seconds;
            frame_view.projection_axes[2][3]=f32::from(cache_political);
            frame_view.scene_flags[0]=u32::from(building_light!=0);
            if let Some(water)=&self.water_pages {
                frame_view.water_clock=water.shader_clock(now);
                // The sign enables the unused eighth bit of each QWG screen
                // sample. The magnitude remains the last valid chart index.
                if water.grid_mask(camera,[w,h]).is_some() {
                    frame_view.military_chart[3] = -frame_view.military_chart[3];
                }
            }
            self.queue.write_buffer(&self.view,0,bytemuck::bytes_of(&frame_view));
        }
        self.models.city_upload_due=city_uploads.retry;
        self.city_upload_costs=city_uploads.costs;
        self.city_upload_timing = city_uploads.cpu.map(|cpu| CityUploadTiming {
            commit_cpu_ms: cpu.as_secs_f64() * 1000.,
            submitted_payload_bytes: city_uploads.written + city_uploads.draw_payload,
            retry: city_uploads.retry,
        });
        self.queue.write_buffer(&self.screen_size,0,bytemuck::cast_slice(&[w as f32,h as f32,0.,0.,1.,seconds,0.,0.]));
        for (page,tile,_,opacity) in pages {
            let edges=if tile.city {
                let [w,s,e,n]=tile.bounds;
                [((e-w)*5./f64::from(tile.size[0])) as f32,((n-s)*5./f64::from(tile.size[1])) as f32,
                 ((e-w)*5./f64::from(tile.size[0])) as f32,((n-s)*5./f64::from(tile.size[1])) as f32]
            } else {[tile.surface_inset as f32;4]};
            let mut edge_ready=[0.;4];
            if tile.surface_span>0 || tile.city {
                let [west,south,east,north]=tile.core;
                for (_,neighbor,_,alpha) in pages.iter().filter(|(_,neighbor,_,_)| {
                    if tile.city {neighbor.city&&neighbor.group==tile.group}
                    else {neighbor.surface_span==tile.surface_span}
                }) {
                    let [w,s,e,n]=neighbor.core;
                    let shared=(*alpha/opacity.max(0.001)).min(1.);
                    if s==south&&n==north {
                        if e==west {edge_ready[0]=shared;}
                        if w==east {edge_ready[2]=shared;}
                    }
                    if w==west&&e==east {
                        if n==south {edge_ready[1]=shared;}
                        if s==north {edge_ready[3]=shared;}
                    }
                }
            }
            let mut state=TileState::new(tile,*opacity,edges,edge_ready,page.ids.admin_domain);
            if page.survey_green {state.options[2]=1.25;}
            self.queue.write_buffer(&page.uniform,0,bytemuck::bytes_of(&state));
        }
        let mut opening=[false;4];
        for (_,ink) in layers().filter(|(mesh,_)| !mesh.indices.is_empty()) {
            match ink {
                Ink::LandCells(..) if show_map && self.land_cells.is_none()=>{
                    let groups=[&self.map_layout,&self.pages,&self.close_layout,&self.surface.layout];
                    self.land_cells=Some(render_pipeline(&self.device,format,&groups,&self.landscape_shader,
                        "land_cell_stroke","land_cell_ink",&[screen_vertex_layout()]));
                }
                Ink::MenuArt=>opening[0]=true,
                Ink::ProloguePaper=>opening[1]=true,
                Ink::OpeningCloud=>opening[2]=true,
                Ink::PrologueArt=>opening[3]=true,
                _=>{}
            }
        }
        if !opening[3] && show_map { self.prologue=None; self.prologue_scene=None; }
        opening[1]|=opening[3] && self.prologue.is_none();
        if opening[2] { self.hold_opening_cloud=false; }
        opening[2]|=self.hold_opening_cloud;
        for (art,used) in [&mut self.menu_art,&mut self.prologue_paper,&mut self.opening_cloud].into_iter().zip(opening) {
            art.prepare(used,&self.device,&self.queue,&self.menu_layout,&self.menu_sampler)?;
        }
        // Keep a reusable buffer per painter layer. A fixed zip would silently
        // drop the topmost windows when the stack also contains a transition.
        let needed = meshes.len() + journal.len() + fade.map_or(0, |layers| layers.len());
        if self.meshes.len() < needed {
            self.meshes.resize_with(needed, || MeshBuffers::new(&self.device,256,256));
        }
        for ((mesh,_),draw) in layers().zip(self.meshes.iter_mut()) {draw.upload(&self.device,&self.queue,mesh);}
        let image=texture.create_view(&Default::default());
        let gpu_slot = timing_frame.and_then(|frame| {
            let timer = self.frame_timer.as_mut()?;
            timer.collect(&self.device, &self.queue, false);
            let slot = timer.slots.iter().position(|slot| slot.pending.is_none())?;
            encoder.write_timestamp(&timer.queries, 0);
            Some((frame, slot))
        });
        crate::map_timing::stage_end("view_page_mesh_gpu_encode_prep",upload_start);
        let passes_start=crate::map_timing::timer();
        if show_map && !audit_overview {
            if let Some(water)=&self.water_pages {
                if let Some(scene)=&mut self.cold_scene {
                    scene.forest.compute(&mut encoder,[&self.globals,&self.close_group,&self.surface.group]);
                }
                crate::map_timing::timed("project_water_cpu_encode",||self.surface.project_water(
                    &self.device,&self.queue,&mut encoder,[w,h],view,water.revision(),water.grid_mask(camera,[w,h])));
            }
        }
        let mut site_results=None;
        if let Some(battle) = battle {
            let scene = self.battle.as_mut().ok_or_else(|| io::Error::other("battle renderer not initialized"))?;
            scene.draw(&self.device, &self.queue, &mut encoder, &image, size, battle.view, battle.state, battle.terrain, battle.exercise);
        } else if audit_overview && show_map {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("WWO audit world overview"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &image, resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None, occlusion_query_set: None, timestamp_writes: None,
            });
            crate::map_timing::pipeline(&mut pass,&self.globe);
            pass.set_bind_group(0, &self.globals, &[]);
            pass.set_bind_group(1, &base.group, &[]);
            pass.set_bind_group(2, &self.close_group, &[]);
            pass.set_bind_group(3, &self.surface.group, &[]);
            pass.draw(0..3, 0..1);
        } else if !audit_overview {
            let distant=show_map && map_frame && camera.mpp>=crate::camera::EXIT && pages.is_empty()
                && view.settings[1]==1. && view.settings[2]>0.5 && view.administration[0]!=0
                && view.map_style[1]>0.5 && view.projection_origin[3]==0. && view.road_layer[0]==0
                && view.selection[1]==0. && view.selection[2]==0.;
            let draw_city=show_map&&pages.iter().any(|(_,tile,_,_)|tile.city_ink_only);
            let road_scissor=if show_map && camera.mpp<300. && view.road_layer[0]<2 {
                self.surface.road_bounds.iter().filter_map(|&bounds| road_scissor(camera,size,bounds))
                    .reduce(|[ax,ay,aw,ah],[bx,by,bw,bh]| {
                        let x=ax.min(bx);
                        let y=ay.min(by);
                        [x,y,(ax+aw).max(bx+bw)-x,(ay+ah).max(by+bh)-y]
                    })
            } else {None};
            let draw_roads=road_scissor.is_some();
            let mask_survey = draw_city_plan && replaces_survey && (draw_city || draw_roads);
            // The geographic base contains survey road color before the overlay pass.
            let mask_ground = draw_city_plan && replaces_survey && view.map_style[1] > 0.5 && view.settings[1] < 0.5;
            // At this scale political_opacity is zero. All non-city pages
            // would redraw the identical natural ground under their ID masks.
            let no_fill=camera.mpp<=65. || (view.settings[1]==1. && camera.mpp<crate::flag_territory::FLAG_START_MPP)
                || (view.settings[1]==0. && view.map_style[1]>0.5 && camera.mpp<=250.);
            let use_near=show_map && !mask_ground && no_fill && view.viewport[3]==1.
                && view.projection_origin[3]==0. && (view.map_style[2]>=7. || view.settings[1]==1.) && view.settings[1]<1.5
                && view.selection[1]==0. && view.selection[2]==0. && view.road_layer[1]==0;
            // On the local military chart the world pass already draws QPK
            // ground, parks and the live QWG-clipped grid. A regional ID page
            // contributes no ink here. Keep every city pass and all pick data.
            let military_base_only=grid_enabled && view.settings[1]==3. && camera.mpp<180.
                && view.viewport[3]==1. && self.has_near_ground() && view.map_style[1]>0.5 && view.map_style[2]>=7.
                && view.selection[0]==0. && view.selection[1]==0. && view.selection[2]==0.
                && view.road_layer[0]==0 && view.road_layer[1]==0;
            // Without price ink, regional ID pages repeat the world pass's
            // QPK ground, QWG shoreline and economic paper tint. Keep the
            // full world shader, city ink and the ID pages used for picking.
            let economic_ground=show_map && logistics && view.settings[1]==2. && view.settings[2]==0.
                && view.administration[0]!=0 && view.viewport[3]==1.
                && self.has_near_ground() && view.map_style[1]>0.5
                && view.selection[0]==0. && view.selection[1]==0. && view.selection[2]==0.
                && view.road_layer[0]==0 && view.road_layer[1]==0 && view.projection_origin[3]==0.;
            let economic_base_only=economic_ground && camera.mpp<180. && view.map_style[2]>=7.;
            // Regional views still draw fresh ground. Only the world pass
            // blends sky at the horizon, so exclude its entire feather band
            // using map_color's projected radius at the farthest corner.
            let regional_economic_ground=economic_ground && camera.level==crate::camera::Level::Region
                && camera.mpp<crate::hydrology::WATER_MPP && view.map_style[3]==0. && view.road_layer[3]==0
                && size==[w,h] && view.viewport[..2]==[w as f32,h as f32]
                && {
                    let [x,y,cos_pitch,_]=view.projection_origin;
                    let dx=x.abs().max((w as f32-x).abs());
                    let dy=y.abs().max((h as f32-y).abs());
                    cos_pitch>0. && (dx.hypot(dy/cos_pitch)+1.2)*view.viewport[2]<std::f32::consts::FRAC_PI_2
                }
                // A city drawn in the ground pass can change the colour under
                // later pages. Separate city ink is composited afterwards.
                && pages.iter().all(|(_,tile,_,_)|tile.city_ink_only || (tile.ids && tile.level>0 && !tile.city));
            let dry_pages=if (military_base_only || economic_base_only) && capture.is_none() && view.projection_origin[3]==0.
                && size==[w,h] && view.viewport[..2]==[w as f32,h as f32]
                && !self.detail.as_ref().is_some_and(terrain_detail::Stream::fading)
                && self.water_pages.as_ref().is_some_and(|water|water.dry_ground_ready(camera,size,now)) {
                self.terrain.as_ref().and_then(|terrain|terrain.dry_ground_revision(camera,size))
            } else {None};
            let cache_dry=dry_pages.is_some();
            let resolve=show_map && !mask_ground && self.near.political.is_some();
            let mut cached_page=None;
            // The paused compositor already computes full-quality terrain
            // outside the cached region. On a stationary chart use that
            // path for the entire screen, with an empty reprojection.
            let direct=cache_political && !moving && view.map_style[3]==0.;
            if cache_political && resolve && !direct {
                let water=self.water_pages.as_ref().unwrap();
                let key=GroundKey {
                    axes:view.projection_axes,origin:view.projection_origin,viewport:view.viewport,
                    month:view.axes[1][3],theme:view.settings[3],level:view.map_style[2],
                    lod:view.natural_lod,close:view.close_sample,road_layer:view.road_layer[0],
                    pages:self.terrain.as_ref().unwrap().ground_revision(),water:water.revision(),
                    paused_phase:Some(view.axes[0][3]),political:true,geographic:false,alpine:false,dry:None,
                };
                self.near.prepare(&self.device,&self.queue,&mut encoder,size,&self.pages,base,&self.fallback,
                    [&self.globals,&self.close_group,&self.surface.group],key,!water.handoff_active(),capture.is_some(),moving,None);
                let ground=self.near.target.as_ref().unwrap();
                let target=self.near.political.as_ref().unwrap();
                // World pages have no feathered edges. Use their spare lanes for
                // the exact chart transform, leaving the resolved IDs untouched.
                let mut state=target.state;
                state.edge_ready=ground.transform;
                self.queue.write_buffer(&target.uniform,0,bytemuck::bytes_of(&state));
                cached_page=Some(bind(&self.device,&self.pages,&[buf_resource(0,&target.uniform),
                    tex_resource(1,&self.fallback[0]),tex_resource(2,&target.pieces),
                    tex_resource(3,&ground.color),tex_resource(4,&self.fallback[2])]));
            } else if resolve {
                self.near.target=None;
                if direct {
                    let target=self.near.political.as_ref().unwrap();
                    self.queue.write_buffer(&target.uniform,0,bytemuck::bytes_of(&target.state));
                }
            }
            let near=if let Some(target)=self.near.political.as_mut().filter(|_|resolve) {
                // SVG arrivals do not change land IDs. Reuse only at the
                // exact same projection with unchanged QWG and ownership.
                let key=(view.projection_axes,view.projection_origin,view.viewport,view.administration,
                    self.water_pages.as_ref().map_or(0,|w|w.revision()));
                if target.resolved!=Some(key) {
                    let mut pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label:Some("Resolve land IDs"),color_attachments:&[Some(wgpu::RenderPassColorAttachment {
                            view:&target.pieces,resolve_target:None,ops:wgpu::Operations {
                                load:wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),store:wgpu::StoreOp::Store},
                        })],depth_stencil_attachment:None,occlusion_query_set:None,timestamp_writes:None,
                    });
                    crate::map_timing::pipeline(&mut pass,&self.near.resolve);
                    pass.set_bind_group(0,&self.globals,&[]);
                    pass.set_bind_group(1,&target.source.as_ref().unwrap().1,&[]);
                    pass.set_bind_group(2,&self.close_group,&[]);
                    pass.set_bind_group(3,&self.surface.group,&[]);
                    for &(layer,[x,y,w,h]) in &target.draws {
                        pass.set_scissor_rect(x,y,w,h);
                        pass.draw(0..3,layer..layer+1);
                    }
                    drop(pass);
                    target.resolved=Some(key);
                }
                let pipeline=if cache_political && view.map_style[3]==0. {
                    &self.near.composite
                } else {&self.globe};
                Some((cached_page.as_ref().unwrap_or(&target.page),pipeline))
            } else if use_near && !moving && view.projection_axes[1][3]>0.
                && self.terrain.is_some() && self.water_pages.is_some() {
                // With the clock stopped, ground_pixel already includes the
                // water, grades and parks. No later pass needs its alpha.
                self.near.target=None;
                Some((&base.group,&self.near.motion))
            } else if let (true,Some(terrain),Some(water))=(use_near || cache_dry,&self.terrain,&self.water_pages) {
                let key=GroundKey {
                    axes:view.projection_axes,origin:view.projection_origin,viewport:view.viewport,
                    month:view.axes[1][3],
                    theme:view.settings[3],level:view.map_style[2],lod:view.natural_lod,close:view.close_sample,
                    road_layer:view.road_layer[0],pages:dry_pages.unwrap_or_else(||terrain.ground_revision()),water:water.revision(),
                    paused_phase:(view.projection_axes[1][3]>0.).then_some(view.axes[0][3]),political:false,
                    geographic:view.settings[1]==0.,
                    alpine:view.settings[1]==0. && view.settings[3]<0.5 && view.map_style[1]>0.5
                        && view.road_layer[0]==0 && view.viewport[2]*(crate::camera::EARTH as f32)<125.,
                    dry:cache_dry.then(|| {
                        let (axes,origin)=camera.projection(size);
                        DryProjection{axes,origin,mpp:camera.mpp,pitch:camera.pitch(),economic:economic_base_only}
                    }),
                };
                // Survey streets and garden plans can be baked into dry
                // colour. Keep exact sampling throughout their padded bounds.
                let motion=moving && (!cache_dry || !self.surface.survey_bounds.iter()
                    .any(|&bounds|self::road_scissor(camera,size,bounds).is_some()));
                // The dry path already checked every active water handoff
                // against this projection. Keep the full water revision key.
                let pan=if use_near && !cache_dry && key.geographic && key.paused_phase.is_some()
                    && motion && capture.is_none() && size==[w,h] && !water.handoff_active()
                    && !self.detail.as_ref().is_some_and(terrain_detail::Stream::fading) {
                    let chart=View::new(camera,size);
                    // The fourth lanes carry clock and pause state, already
                    // compared by GroundKey. Only xyz defines the chart cap.
                    if chart.viewport==key.viewport && (0..3).all(|i|chart.projection_axes[i][..3]==key.axes[i][..3])
                        && chart.projection_origin==key.origin {
                        terrain.pan_cap(camera,size).map(|cap|(terrain,cap))
                    } else {None}
                } else {None};
                let (page,pipeline)=self.near.prepare(&self.device,&self.queue,&mut encoder,size,&self.pages,base,&self.fallback,
                    [&self.globals,&self.close_group,&self.surface.group],key,cache_dry || !water.handoff_active(),capture.is_some(),motion,pan);
                // Keep the full grid, water, park and selection pass live.
                Some((page,if cache_dry {&self.globe} else {pipeline}))
            } else {
                self.near.target=None;
                None
            };
            self.relief.prepare(&self.device,&self.queue,[w,h],format,camera.mpp as f32,
                if show_map && map_frame {view.projection_origin[2]} else {1.},view.settings[3],building_light);
            let forest_marks=grid_enabled && view.settings[1]==3.
                && (view.military_selected.cell[3]>0. || view.military_hover.cell[3]>0.);
            let marked=if let Some(scene)=self.cold_scene.as_ref().filter(|s|forest_marks && s.forest.visible()) {
                if matches!(&self.target,RenderTarget::Offscreen(_)) && self.marked_forest.is_none() {
                    let groups=[&self.map_layout,&self.pages,&self.close_layout,&self.surface.layout];
                    let map=render_pipeline(&self.device,format,&groups,&self.landscape_shader,"map_triangle","marked_map",&[]);
                    self.marked_forest=Some(relief::MarkedForest::new(&self.device,format,map,
                        &self.relief.layout,&self.relief.material,scene.profile_layout()));
                }
                self.marked_forest.as_mut().map(|masks|{
                    masks.prepare(&self.device,[w,h],&self.relief);
                    &*masks
                })
            } else {
                // Keep the compiled variants when leaving the chart. Retain
                // planes across short hover gaps while still on that chart.
                if !grid_enabled || view.settings[1]!=3. {
                    if let Some(masks)=&mut self.marked_forest {masks.release_targets();}
                }
                None
            };
            let map_pipeline=marked.map_or(&self.globe,|m|&m.map);
            let ground_image=self.relief.target(&image);
            let attachments=[Some(wgpu::RenderPassColorAttachment{
                view:ground_image,resolve_target:None,ops:wgpu::Operations {load:wgpu::LoadOp::Clear(wgpu::Color::BLACK),store:wgpu::StoreOp::Store}
            }),marked.map(|m|m.attachment(false))];
            let mut pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label:Some("WWO map"),color_attachments:&attachments[..1+usize::from(marked.is_some())],
                depth_stencil_attachment:mask_ground.then(|| self.survey_stencil.attachment(wgpu::LoadOp::Clear(0),
                    if mask_survey { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard })),
                occlusion_query_set:None,timestamp_writes:None
            });
            if show_map {
                let bind_map = |pass:&mut wgpu::RenderPass<'_>| {
                    pass.set_bind_group(0,&self.globals,&[]);
                    pass.set_bind_group(1,&base.group,&[]);
                    pass.set_bind_group(2,&self.close_group,&[]);
                    pass.set_bind_group(3,&self.surface.group,&[]);
                };
                let draw_base = |pass:&mut wgpu::RenderPass<'_>, instance:u32| {
                    bind_map(pass);
                    if let Some((ground,pipeline))=near {
                        crate::map_timing::pipeline(pass,marked.map_or(pipeline,|m|&m.map));
                        pass.set_bind_group(1,ground,&[]);
                        pass.draw(0..3,instance..instance+1);
                        crate::map_timing::pipeline(pass,map_pipeline);
                        pass.set_bind_group(1,&base.group,&[]);
                    } else {
                        pass.draw(0..3,instance..instance+1);
                    }
                    for (page,_,[x,y,w,h],_) in pages.iter()
                        .filter(|(_,tile,_,_)|!resolve && !tile.city_ink_only
                            && (tile.city || (near.is_none() && !military_base_only && !economic_base_only
                                && !regional_economic_ground))) {
                        pass.set_scissor_rect(*x,*y,*w,*h);
                        pass.set_bind_group(1,&page.group,&[]);
                        pass.draw(0..3,instance..instance+1);
                    }
                };
                if mask_ground {
                    self.survey_stencil.stamp_coverage(&mut pass,&self.screen,&self.city_plan.as_ref().unwrap().buffers);
                    crate::map_timing::pipeline(&mut pass,&self.survey_stencil.map);
                    draw_base(&mut pass,0);
                    pass.set_stencil_reference(1);
                    pass.set_scissor_rect(0,0,w,h);
                } else {
                    let pipeline=if distant {&self.political_globe} else {map_pipeline};
                    crate::map_timing::pipeline(&mut pass,pipeline);
                }
                draw_base(&mut pass,u32::from(mask_ground));
                if let Some(layer)=self.rivers.as_ref().filter(|layer|layer.rivers.as_ref().is_some_and(Rivers::visible)) {
                    if mask_ground || marked.is_some() {
                        drop(pass);
                        pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label:Some("WWO rivers"),color_attachments:&[Some(wgpu::RenderPassColorAttachment {
                                view:ground_image,resolve_target:None,
                                ops:wgpu::Operations{load:wgpu::LoadOp::Load,store:wgpu::StoreOp::Store},
                            })],depth_stencil_attachment:None,occlusion_query_set:None,timestamp_writes:None,
                        });
                        bind_map(&mut pass);
                    }
                    pass.set_scissor_rect(0,0,w,h);
                    crate::map_timing::pipeline(&mut pass,&layer.pipeline);
                    layer.mesh.draw(&mut pass);
                }
            }
            drop(pass);
            if let Some(layer)=&mut self.landscape {
                layer.draw(&self.device,&mut encoder,ground_image,[&self.globals,&base.group,&self.close_group,&self.surface.group],[w,h]);
            }
            if draw_city||draw_roads||draw_city_plan||(!logistics && (draw_network||draw_economy||draw_vehicles)) {
                let mut pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label:Some("WWO map overlays"),
                    color_attachments:&[Some(wgpu::RenderPassColorAttachment {
                        view:ground_image,resolve_target:None,
                        ops:wgpu::Operations{load:wgpu::LoadOp::Load,store:wgpu::StoreOp::Store},
                    })],
                    depth_stencil_attachment:mask_survey.then(|| self.survey_stencil.attachment(
                        if mask_ground { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(0) },wgpu::StoreOp::Discard)),
                    occlusion_query_set:None,timestamp_writes:None,
                });
                if mask_survey && !mask_ground {
                    self.survey_stencil.stamp_coverage(&mut pass,&self.screen,&self.city_plan.as_ref().unwrap().buffers);
                }
                if draw_city {
                    crate::map_timing::pipeline(&mut pass,if mask_survey { &self.survey_stencil.map } else { &self.globe });
                    pass.set_bind_group(0,&self.globals,&[]);
                    pass.set_bind_group(2,&self.close_group,&[]);
                    pass.set_bind_group(3,&self.surface.group,&[]);
                    for (blocks,streets) in [(false,false),(true,false),(false,true)] {
                        for (page,_,[x,y,w,h],_) in pages.iter()
                            .filter(|(_,tile,_,_)|tile.city_ink_only && tile.city_blocks==blocks && tile.city_streets==streets) {
                            pass.set_scissor_rect(*x,*y,*w,*h);
                            pass.set_bind_group(1,&page.group,&[]);
                            pass.draw(0..3,0..1);
                        }
                    }
                    pass.set_scissor_rect(0,0,w,h);
                }
                if let Some([x,y,width,height])=road_scissor {
                    crate::map_timing::pipeline(&mut pass,if mask_survey { &self.survey_stencil.roads } else { &self.roads });
                    pass.set_bind_group(0,&self.globals,&[]);
                    pass.set_bind_group(1,&base.group,&[]);
                    pass.set_bind_group(2,&self.close_group,&[]);
                    pass.set_bind_group(3,&self.surface.group,&[]);
                    pass.set_scissor_rect(x,y,width,height);
                    pass.draw(0..3,0..1);
                    pass.set_scissor_rect(0,0,w,h);
                }
                crate::map_timing::pipeline(&mut pass,if mask_survey { &self.survey_stencil.solid } else { &self.solid });
                pass.set_bind_group(0,&self.screen,&[]);
                if draw_city_plan {self.city_plan.as_ref().unwrap().buffers.draw(&mut pass);}
                if !logistics {
                    if draw_network {self.transport_network.as_ref().unwrap().1.draw(&mut pass);}
                    if draw_economy {self.transport_economy.as_ref().unwrap().1.draw(&mut pass);}
                    if draw_vehicles {self.transport_vehicles.as_ref().unwrap().1.draw(&mut pass);}
                }
            }
            let cold = self.cold_scene.as_ref().filter(|scene| show_map && scene.visible());
            // Only screenshots request visibility results. Normal map frames
            // have no query set, copy or wait.
            let names=cold.filter(|_|capture.is_some()).map(|scene|scene.capture_names()).unwrap_or_default();
            let count=names.len() as u32;
            let queries=(count>0).then(||self.device.create_query_set(&wgpu::QuerySetDescriptor {
                label:Some("Captured city sites"),ty:wgpu::QueryType::Occlusion,count
            }));
            let tilted=self.relief.draw(&mut encoder,&image,self.models.depth.as_ref(),[&self.globals,&self.close_group,&self.surface.group],marked);
            self.models.draw(&mut encoder, &image, cold, &self.cold_meshes,queries.as_ref(),&self.relief.group,tilted,
                marked.map(relief::MarkedForest::forest_bindings));
            if let Some(queries)=queries {
                let resolved=self.device.create_buffer(&wgpu::BufferDescriptor {
                    label:Some("Captured site visibility"),size:u64::from(count)*8,
                    usage:wgpu::BufferUsages::QUERY_RESOLVE|wgpu::BufferUsages::COPY_SRC,mapped_at_creation:false
                });
                encoder.resolve_query_set(&queries,0..count,&resolved,0);
                site_results=Some((names,resolved));
            }
        }
        {
            let load = if audit_overview && !show_map {
                // Keep the background below the PNG gate's brightness cutoff.
                wgpu::LoadOp::Clear(wgpu::Color { r:4./255., g:6./255., b:8./255., a:1. })
            } else {
                wgpu::LoadOp::Load
            };
            let mut pass=encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label:Some("WWO HUD"),color_attachments:&[Some(wgpu::RenderPassColorAttachment{
                    view:&image,resolve_target:None,ops:wgpu::Operations {load,store:wgpu::StoreOp::Store}
                })],depth_stencil_attachment:None,occlusion_query_set:None,timestamp_writes:None
            });
            // Leave labels, logistics symbols, and the rest of the UI unlit.
            if show_atmosphere {
                crate::map_timing::pipeline(&mut pass,&self.atmosphere);
                pass.set_bind_group(0,&self.globals,&[]);
                pass.set_bind_group(1,&base.group,&[]);
                pass.set_bind_group(2,&self.close_group,&[]);
                pass.set_bind_group(3,&self.surface.group,&[]);
                pass.draw(0..3,0..1);
            }
            // Logistics uses the same screen coordinates as picking. Do not
            // warp these marks through terrain relief or stencil them out
            // under city models. Keep the network behind place labels and
            // put the pickable hubs above city icons, below panel surfaces.
            if logistics && draw_network {
                crate::map_timing::pipeline(&mut pass,&self.solid);
                pass.set_bind_group(0,&self.screen,&[]);
                self.transport_network.as_ref().unwrap().1.draw(&mut pass);
            }
            for (index,((_,ink),draw)) in layers().zip(self.meshes.iter()).enumerate() {
                if logistics && index==4 && (draw_economy||draw_vehicles) {
                    crate::map_timing::pipeline(&mut pass,&self.solid);
                    pass.set_bind_group(0,&self.screen,&[]);
                    if draw_economy {self.transport_economy.as_ref().unwrap().1.draw(&mut pass);}
                    if draw_vehicles {self.transport_vehicles.as_ref().unwrap().1.draw(&mut pass);}
                }
                if draw.count==0 {continue;}
                match ink {
                    Ink::ClockGears=>crate::map_timing::pipeline(&mut pass,&self.clock_gears),
                    Ink::LandCells(start,end)=>{
                        // Split only the filled index range, retaining the exact HUD order
                        // of catalogue outlines, coastal markers and logistics symbols.
                        if *start>0 {
                            crate::map_timing::pipeline(&mut pass,&self.skin_solid);
                            pass.set_bind_group(0,&self.screen,&[]);
                            pass.set_bind_group(1,&self.skin_art,&[]);
                            draw.draw_range(&mut pass,0..*start);
                        }
                        if let Some(pipeline)=self.land_cells.as_ref().filter(|_|show_map) {
                            crate::map_timing::pipeline(&mut pass,pipeline);
                            pass.set_bind_group(0,&self.globals,&[]);
                            pass.set_bind_group(1,&base.group,&[]);
                            pass.set_bind_group(2,&self.close_group,&[]);
                            pass.set_bind_group(3,&self.surface.group,&[]);
                            draw.draw_range(&mut pass,*start..*end);
                        }
                        if *end<draw.count {
                            crate::map_timing::pipeline(&mut pass,&self.skin_solid);
                            pass.set_bind_group(0,&self.screen,&[]);
                            pass.set_bind_group(1,&self.skin_art,&[]);
                            draw.draw_range(&mut pass,*end..draw.count);
                        }
                        continue;
                    }
                    Ink::Solid=>{
                        crate::map_timing::pipeline(&mut pass,&self.skin_solid);
                        pass.set_bind_group(1,&self.skin_art,&[]);
                    }
                    Ink::HistoryLight=>crate::map_timing::pipeline(&mut pass,&self.history_light),
                    Ink::CountryText=>{
                        crate::map_timing::pipeline(&mut pass,&self.country_glyph);
                        pass.set_bind_group(1,&self.country_type,&[]);
                    }
                    Ink::Instrument=>{
                        crate::map_timing::pipeline(&mut pass,&self.instrument);
                        pass.set_bind_group(1,&self.hud_art,&[]);
                        pass.set_bind_group(2,&self.instrument_view,&[]);
                    }
                    Ink::Text|Ink::Flag|Ink::HudArtGlass|Ink::HudArt|Ink::HudText|Ink::MenuArt|Ink::PrologueArt|Ink::ProloguePaper|Ink::OpeningCloud=>{
                        crate::map_timing::pipeline(&mut pass,if matches!(ink,Ink::Flag){&self.flag}else if matches!(ink,Ink::HudArtGlass){&self.clock_face}else if matches!(ink,Ink::HudText){&self.glyph}else{&self.text});
                        let texture=match ink{Ink::Flag=>&self.flag_art,Ink::HudArt|Ink::HudArtGlass=>&self.hud_art,Ink::HudText=>&self.hud_type,Ink::MenuArt=>self.menu_art.group(),Ink::PrologueArt=>self.prologue.as_ref().map_or_else(||self.prologue_paper.group(),|p|&p.1),Ink::ProloguePaper=>self.prologue_paper.group(),Ink::OpeningCloud=>self.opening_cloud.group(),_=>&self.font};
                        pass.set_bind_group(1,texture,&[]);
                    }
                }
                pass.set_bind_group(0,&self.screen,&[]);
                draw.draw(&mut pass);
            }
        }
        crate::map_timing::stage_end("encode_passes",passes_start);
        let padded=(w*4).div_ceil(256)*256;
        if let Some((_, slot)) = gpu_slot {
            let timer = self.frame_timer.as_ref().unwrap();
            encoder.write_timestamp(&timer.queries, 1);
            encoder.resolve_query_set(&timer.queries, 0..2, &timer.resolved, 0);
            encoder.copy_buffer_to_buffer(&timer.resolved, 0, &timer.slots[slot].buffer, 0, 16);
        }
        let pixels=u64::from(padded)*u64::from(h);
        let readback=capture.filter(|_|copy_src).map(|_|{
            let data=self.device.create_buffer(&wgpu::BufferDescriptor {label:Some("WWO capture"),size:pixels+site_results.as_ref().map_or(0,|(_,buffer)|buffer.size()),
                usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
            encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo {texture,mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},
                wgpu::TexelCopyBufferInfo {buffer:&data,layout:wgpu::TexelCopyBufferLayout{offset:0,bytes_per_row:Some(padded),rows_per_image:Some(h)}},
                extent([w,h,1]));
            if let Some((_,buffer))=&site_results {
                encoder.copy_buffer_to_buffer(buffer,0,&data,pixels,buffer.size());
            }
            data
        });
        let submission = crate::map_timing::timed("submit",||self.queue.submit([encoder.finish()]));
        let draw_payload = if self.models.city_loads.is_some() { city_uploads.draw_payload } else { 0 };
        self.models.retire_city_gpu(&self.queue,Vec::new(),city_uploads.written,draw_payload);
        if let Some((frame, slot)) = gpu_slot {
            let slot = &mut self.frame_timer.as_mut().unwrap().slots[slot];
            let (send, ready) = std::sync::mpsc::channel();
            slot.buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
            slot.pending = Some((frame, ready));
        }
        if let Some(frame)=frame {
            crate::map_timing::timed("present",||frame.present());
            // A screen-space transition starts before any optional screenshot readback.
            self.surface_presented_at=Some(Instant::now());
        }
        if self.warp_device_loss.is_some() && readback.is_none() {
            // An offscreen texture has no presentation to pace the next frame.
            let (send, ready) = mpsc::channel();
            self.queue.on_submitted_work_done(move || { let _ = send.send(()); });
            self.wait_for_warp(&ready, "WARP frame submission")?;
        }
        let saved=(|| -> io::Result<()> {
            let Some(path)=capture else{return Ok(());};
            let data=readback.ok_or_else(||io::Error::other("Window surface does not support screenshot readback"))?;
            let slice=data.slice(..);
            let (send,receive)=std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read,move |result|{let _=send.send(result);});
            if self.warp_device_loss.is_some() {
                self.wait_for_warp(&receive, "WARP screenshot readback")?
                    .map_err(|error| io::Error::other(format!("WARP screenshot mapping failed: {error}")))?;
            } else {
                self.device.poll(wgpu::Maintain::WaitForSubmissionIndex(submission));
                receive.recv().map_err(io::Error::other)?.map_err(io::Error::other)?;
            }
            let raw=slice.get_mapped_range();
            let mut rgba=Vec::with_capacity((w*h*4) as usize);
            let (image,results)=raw.split_at(pixels as usize);
            if let Some((names,_))=&site_results {
                for (name,word) in names.iter().zip(results.chunks_exact(8)) {
                    let visible=u64::from_le_bytes(word.try_into().unwrap())!=0;
                    eprintln!("supercity capture {} {name} visible={visible}",path.display());
                }
            }
            for row in image.chunks_exact(padded as usize) {rgba.extend_from_slice(&row[..(w*4) as usize]);}
            if format==wgpu::TextureFormat::Bgra8Unorm {
                for pixel in rgba.chunks_exact_mut(4) {pixel.swap(0,2);}
            }
            let mut png=png::Encoder::new(std::fs::File::options().write(true).create_new(true).open(path)?,w,h);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            let mut writer=png.write_header()?;
            writer.write_image_data(&rgba)?;
            writer.finish()?;
            Ok(())
        })();
        Ok(Some(saved))
    }
}
