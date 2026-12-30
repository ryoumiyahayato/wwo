mod city_nameplates;
mod landmark_callout;
pub(crate) mod country_labels;
pub(crate) mod floating;
mod legend;
mod military_sites;
pub(crate) use military_sites::SiteEdges;
mod atlas;
mod network;
mod market_hubs;

use crate::{camera::Camera,overlay::{Atlas,Mesh},world::{Place,World}};
use std::cmp::Ordering;
use std::collections::HashSet;
use crate::{map_facilities::{self, Facility}, map_markers};
#[derive(Clone,Copy)]
pub enum Ink { HudArtGlass, ClockGears, Solid, LandCells(u32,u32), Text, CountryText, Flag, HudArt, HudText, Instrument, MenuArt, PrologueArt, ProloguePaper, OpeningCloud, HistoryLight }

const GOLD:[u8;4]=[183,151,95,255];

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Mode { Geographic, Political, Economic, Military }
impl Mode {
    pub fn index(self)->u8 {self as u8}
    pub fn transport_overlay(self)->bool {matches!(self,Self::Political|Self::Economic)}
    // Military corridors share route geometry, but not civilian traffic or travel picks.
    pub fn route_overlay(self)->bool {matches!(self,Self::Political|Self::Military)}
    pub fn landmarks(self)->bool {matches!(self,Self::Geographic|Self::Political)}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Object {Place(usize),Polity(usize),Administration(usize)}
#[derive(Clone, Copy)]
pub(crate) enum SearchHit { Place(Object), Topic(crate::thematic_map::atlas::catalog::Entry) }
#[derive(Clone,Copy)]
pub enum CountryView {Summary,Record,Affairs{page:usize,summary:bool},Directory(usize),Region {page:usize,index:usize}}
#[derive(Clone,Copy)]
pub struct CountryPanel {pub polity:usize,pub view:CountryView}
impl CountryPanel {
    pub fn rect(self,[width,height]:[u32;2])->[f32;4] {
        if matches!(self.view,CountryView::Summary) {return [77.,114.,300.,222.];}
        let w=(width as f32-44.).min(550.);
        let h:f32=match self.view {CountryView::Affairs{..}=>430.,CountryView::Directory(_)=>392.,_=>311.};
        [(width as f32-w)*0.32,114.,w,h.min(height as f32-126.)]
    }
    pub fn rows(self,size:[u32;2])->usize {
        ((self.rect(size)[3]-116.)/29.).floor().max(1.) as usize
    }
}
#[derive(Clone,Copy)]
pub enum CountryAction {Close,Back,Record,Affairs(usize),Directory,Page(i32),Region(usize),Boundary(usize)}
#[derive(Clone,Copy)]
pub enum Action {
    Floating(floating::Kind),
    Mode(Mode),Home,Back,Search,Close,Details,Locate,Select(Object),Country(CountryAction),DeskSurface,
    Hud(crate::formal_ui::Command),
    Resources(crate::resource_map::Command),
    Logistics(crate::logistics_ui::Command),
    Thematic(crate::thematic_map::Command),
    Catalog(crate::thematic_map::atlas::catalog::Entry),
}
#[derive(Clone,Copy)]
pub struct Hit {pub area:[f32;4],pub action:Action}
struct Label<'a> {
    object: Object,
    xy: [f32; 2],
    name: &'a str,
    rank: u32,
    territory: Option<&'a crate::world::country_label::LabelTerritory>,
    regional: bool,
}
#[derive(Clone, Copy)]
pub struct LandmarkTips([[f32;2];4]);

#[derive(Clone, Copy)]
pub enum LandmarkBounds {
    Resident([f64;2], [f32;4], Option<&'static str>, Option<LandmarkTips>),
    Independent(usize, [f32;4]),
    ModelCaption(usize, [f32;4], LandmarkTips),
}

pub struct Ui<'a> {
    pub mode:Mode,
    pub date:&'a str,
    pub camera:&'a Camera,
    pub size:[u32;2],
    pub selected:Option<Object>,
    pub gameplay_visible:bool,
    pub admin:&'a str,
    pub details:bool,
    pub country:Option<CountryPanel>,
    pub search:Option<&'a str>,
    pub(crate) search_results:&'a [SearchHit],
    pub econ_label:&'a str,
    pub econ_legend:&'a [(String,[u8;4])],
    pub resources: &'a crate::resource_map::State,
    pub logistics_ui: &'a crate::logistics_ui::State,
    pub logistics_station_bounds: &'a [[f32;4]],
    pub caption_cell: Option<(wwo_map_lab::military_grid::MilitaryCell,bool)>,
    pub military_hover_km: Option<u8>,
    pub military_edges: Option<&'a Mesh>,
    pub landmark_bounds: &'a [LandmarkBounds],
    pub city_roofs: &'a [[f32;4]],
    pub terminal_bounds: &'a [[f32;4]],
    pub logistics: &'a crate::thematic_map::Logistics,
    pub resource_controls: bool,
    pub thematic: &'a crate::thematic_map::State,
    pub year: i32,
    pub labels:bool,
    pub transport_detail:Option<&'a crate::transport_ui::Detail>,
    pub formal:crate::formal_ui::Display<'a>,
}

pub fn active(date:&str,from:&str,to:&str)->bool {(from.is_empty() || date>=from) && (to.is_empty() || date<to)}
fn labels<'a>(world:&'a World,ui:&Ui<'a>,projection:&crate::camera::PointProjection,ordinary:bool)->Vec<Label<'a>> {
    let mut list=Vec::new();
    let threshold=ui.camera.mpp;
    if ui.labels && ui.mode==Mode::Political && World::active_politics(ui.date) && threshold>=crate::flag_territory::FLAG_START_MPP {
        let extend=ordinary && (1025.0..4600.0).contains(&threshold);
        let [w,h]=ui.size.map(f64::from);
        let km=threshold*0.001;
        for (i,p) in world.polities.iter().enumerate() {
            if !p.active(ui.date) {continue;}
            let territory = world.country_labels.get(i).and_then(Option::as_ref);
            // Reject small footprints before projecting anchors. Only the actual
            // projected spans and the measured glyph run can admit a name.
            let extra=p.rank>2 && threshold>=1250. && ui.thematic.atlas.selected.is_none();
            let candidate=extend && p.rank>2
                && !p.display_only && territory.is_some_and(|t|t.room.is_some()
                    && t.area_km2 >= (75.*km).powi(2) && t.clearance>=18.*km);
            if extra && !candidate {continue;}
            let anchor = territory.map_or_else(|| crate::camera::frame(p.coordinates)[2], |shape| shape.anchor);
            if let Some(xy)=projection.project(anchor) {
                let regional=candidate && (xy[0]-w*0.5).abs()<w*0.32 && (xy[1]-h*0.5).abs()<h*0.33;
                if extra && !regional {continue;}
                list.push(Label{object:Object::Polity(i),xy:xy.map(|v|v as f32),name:ui.formal.skin.country_name(p),rank:p.rank+1,territory,regional});
            }
        }
    }
    list.sort_by(|a,b| {
        if a.object==b.object {return Ordering::Equal;}
        if a.regional!=b.regional {return a.regional.cmp(&b.regional);}
        if Some(a.object)==ui.selected {return Ordering::Less;}
        if Some(b.object)==ui.selected {return Ordering::Greater;}
        if a.regional {
            let distance=|p:[f32;2]| (p[0]-ui.size[0] as f32*0.5).powi(2)+(p[1]-ui.size[1] as f32*0.5).powi(2);
            return distance(a.xy).total_cmp(&distance(b.xy));
        }
        a.rank.cmp(&b.rank).then(a.name.cmp(b.name))
    });
    list
}
fn panel(m:&mut Mesh,x:f32,y:f32,w:f32,h:f32) {
    crate::skin1900::panel(m,[x,y,w,h]);
}
fn intersects([x,y,w,h]:[f32;4],[a,b,c,d]:[f32;4])->bool{x<a+c && x+w>a && y<b+d && y+h>b}

// Match sky() in globe.wgsl. The moon follows the chart origin, not
// geographic coordinates or the pitch-adjusted terrestrial horizon.
fn below_moon(ui:&Ui<'_>,[left,top,width,height]:[f32;4])->f32 {
    let radius=1./((ui.camera.mpp/crate::camera::EARTH) as f32);
    if radius>=0.516*ui.size[1] as f32 {return top;}
    let [cx,cy]=ui.camera.projection(ui.size).1.map(|v|v as f32);
    let (mx,my,r)=(cx+1.26*radius,cy-0.58*radius,0.158*radius);
    let dx=mx-mx.clamp(left,left+width);
    let dy=my-my.clamp(top,top+height);
    if dx*dx+dy*dy<r*r {(my+r+8.).ceil()} else {top}
}

// Use the same projected horizon as Camera::vector. The farthest corner
// includes the shadow, even when the star itself is just inside the limb.
#[derive(Clone,Copy)]
struct GlobeEdge {
    center:[f32;2],
    radius:f32,
    pitch:f32,
}
impl GlobeEdge {
    fn projected(ui:&Ui<'_>)->Option<Self> {
        (ui.camera.level==crate::camera::Level::World).then(||Self {
            center:ui.camera.projection(ui.size).1.map(|v|v as f32),
            radius:((1.+ui.camera.blend()*(std::f64::consts::FRAC_PI_2-1.))*crate::camera::EARTH/ui.camera.mpp) as f32,
            pitch:ui.camera.pitch().cos() as f32,
        })
    }

    fn contains(self,[x,y,w,h]:[f32;4])->bool {
        let dx=(x+w*0.5-self.center[0]).abs()+w*0.5;
        let dy=((y+h*0.5-self.center[1]).abs()+h*0.5)/self.pitch;
        dx*dx+dy*dy<=self.radius*self.radius
    }

    // Move the outermost corner just inside the projected horizon.
    // Refuse a remote callout rather than detach a name from its anchor.
    fn inset(self,area:[f32;4],anchor:[f32;2])->Option<[f32;4]> {
        if self.contains(area) {return Some(area);}
        let [x,y,w,h]=area;
        let dx=x+w*0.5-self.center[0];
        let dy=y+h*0.5-self.center[1];
        let u=dx.abs()+w*0.5;
        let v=dy.abs()+h*0.5;
        let fraction=1.-(self.radius-1.)/u.hypot(v/self.pitch);
        let x=x-dx.signum()*(u*fraction).min(dx.abs());
        let y=y-dy.signum()*(v*fraction).min(dy.abs());
        let gap=(anchor[0]-anchor[0].clamp(x,x+w)).hypot(anchor[1]-anchor[1].clamp(y,y+h));
        (gap<=12. && self.contains([x,y,w,h])).then_some([x,y,w,h])
    }
}

#[derive(Clone,Copy)]
struct PlayerPin {
    tip:[f32;2],
    center:[f32;2],
    area:[f32;4],
    direction:f32,
}

impl PlayerPin {
    fn at_tip(tip:[f32;2],cx:f32,direction:f32,length:f32)->Self {
        let cy=tip[1]-direction*length;
        let top=if direction>0. {cy-12.} else {tip[1]-2.};
        Self{tip,center:[cx,cy],area:[cx-12.,top,24.,length+14.],direction}
    }

    // Only move the portrait after the actual city sprites have been admitted.
    // The point on the map, including any existing station offset, stays put.
    fn clear_head(self,ui:&Ui<'_>,occupied:&[[f32;4]],marker_start:usize,legend:Option<[f32;4]>)->Self {
        let [cx,cy]=self.center;
        let touches=|y:f32,[left,top,w,h]:[f32;4]| {
            let dx=cx-cx.clamp(left,left+w);
            let dy=y-y.clamp(top,top+h);
            dx*dx+dy*dy<12.*12.
        };
        let [w,h]=ui.size.map(|n|n as f32);
        let handle=message_tab_reservation(w,h);
        let tab=ui.formal.session.is_some_and(|s|!s.observer) && touches(cy,handle);
        if !tab && !occupied[marker_start..].iter().any(|&area|touches(cy,area)) {return self;}
        // Do not reverse across an offset station or a market diamond.
        let fixed_side=ui.mode==Mode::Economic
            || matches!(ui.thematic.atlas.selected,Some(crate::thematic_map::atlas::Topic::Markets | crate::thematic_map::atlas::Topic::Capacity));
        let reach=|d:f32| {
            if !tab {return 31.;}
            let edge=if d>0. {handle[1]} else {handle[1]+handle[3]};
            ((self.tip[1]-edge)*d+13.).clamp(17.,36.)
        };
        let d=self.direction;
        for (direction,length) in [(-d,17.),(d,reach(d)),(-d,reach(-d))] {
            if fixed_side && direction!=self.direction {continue;}
            let pin=Self::at_tip(self.tip,cx,direction,length);
            let y=pin.center[1];
            if y<12. || y>h-12. || legend.is_some_and(|area|touches(y,area))
                || occupied.iter().any(|&area|area!=self.area && touches(y,area))
                || ui.logistics_station_bounds.iter().any(|&area|intersects(pin.area,area))
                || ui.terminal_bounds.iter().any(|&area|touches(y,area)) {continue;}
            return pin;
        }
        self
    }

    fn touches_station(self, [x,y]:[f32;2], radius:f32)->bool {
        let [cx,cy]=self.center;
        let [tx,ty]=self.tip;
        if (x-cx).abs()>12.+radius || (y-cy).abs()>17.+radius {return false;}
        if (x-cx).powi(2)+(y-cy).powi(2)<(11.+radius).powi(2) {return true;}
        // The stem's base is inside the disc. Test both slanted sides
        // from the unchanged tip, including pins tucked into a side edge.
        [-8.,8.].into_iter().any(|side| {
            let dx=cx+side-tx;
            let dy=cy+4.*self.direction-ty;
            let t=(((x-tx)*dx+(y-ty)*dy)/(dx*dx+dy*dy)).clamp(0.,1.);
            (x-tx-t*dx).powi(2)+(y-ty-t*dy).powi(2)<radius*radius
        })
    }
}

fn message_tab_reservation(w:f32,h:f32)->[f32;4] {
    [w-37.,h*0.5-64.,37.,128.]
}

fn player_pin(ui:&Ui<'_>)->Option<PlayerPin> {
    let [lon,lat]=ui.formal.session?.coordinates.as_slice() else {return None;};
    let [x,y]=ui.camera.project([*lon,*lat],ui.size)?.map(|n|n as f32);
    let [w,h]=ui.size.map(|n|n as f32);
    if !(x>=0. && x<w && y>=0. && y<h) {return None;}
    let gap=player_pin_gap(ui,x,y);
    // Keep the tip over the projection and the original logistics clearance.
    // Only the disc moves sideways. Flip the stem, never the portrait.
    let cx=x.clamp(12.,(w-12.).max(12.));
    let pin=|direction:f32|PlayerPin::at_tip([x,y-direction*gap],cx,direction,17.);
    if y-gap<29. {return Some(pin(-1.));}
    let above=pin(1.);
    if ui.mode!=Mode::Economic || ui.logistics_station_bounds.is_empty() || y+gap+29.>h {
        return Some(above);
    }
    let below=pin(-1.);
    use crate::transport_scene::logistics::network::Lens;
    let rim=match ui.logistics.lens() {Lens::Freight=>2.4,Lens::Hubs=>2.,_=>1.5};
    let mut blocked=false;
    for &[left,top,w,_] in ui.logistics_station_bounds {
        let extent=w*0.5;
        let point=[left+extent,top+extent];
        // Logistics reserves radius + 3 + 3 + 0.7 for selection corners.
        // Compare the painted station ring, not the unused square corners.
        let radius=extent-6.7+rim;
        if below.touches_station(point,radius) {return Some(above);}
        blocked=blocked || above.touches_station(point,radius);
    }
    Some(if blocked {below} else {above})
}

fn player_pin_gap(ui:&Ui<'_>,x:f32,y:f32)->f32 {
    if ui.mode==Mode::Economic && ui.logistics.node_at([f64::from(x),f64::from(y)]).is_some()
        || matches!(ui.thematic.atlas.selected,Some(crate::thematic_map::atlas::Topic::Markets | crate::thematic_map::atlas::Topic::Capacity)) {14.} else {0.}
}

fn fade_new(mesh:&mut Mesh,first:usize,alpha:f32) {
    if alpha<1. {
        for vertex in &mut mesh.vertices[first..] {
            vertex.color=city_nameplates::fade(vertex.color,alpha);
        }
    }
}

fn landmark_anchor(place:&crate::world::Place,ui:&Ui<'_>)->Option<([f32;4],Option<LandmarkTips>)> {
    if ui.landmark_bounds.is_empty() || !place.id.starts_with("landmark:") {return None;}
    let [lon,lat]=place.coordinates;
    // The atlas and the GLB directory round anchors independently.
    let cosine=lat.to_radians().cos();
    ui.landmark_bounds.iter().find_map(|&bounds| {
        let LandmarkBounds::Resident([x,y],area,registration,tips)=bounds else {return None;};
        if let Some(id)=registration {return (place.id==id).then_some((area,tips));}
        if crate::cold_scene::registered_palace(&place.id) {return None;}
        let d=((lon-x)*cosine).hypot(lat-y)*111195.;
        (d<=55.).then_some((area,tips))
    })
}

// Share the same projected corners between caption clearance and the military key.
fn caption_cell_bounds(ui:&Ui<'_>)->Option<([f32;4],bool)> {
    let (cell,hover)=ui.caption_cell?;
    let step=cell.step_m();
    let lo=if cell.size_km==50 {wwo_map_lab::battlefield_terrain::REGION_BOUNDS[0]} else {-step*0.5};
    let hi=lo+step;
    let (mut x0,mut y0,mut x1,mut y1)=(f32::INFINITY,f32::INFINITY,f32::NEG_INFINITY,f32::NEG_INFINITY);
    for point in [[lo,lo],[lo,hi],[hi,lo],[hi,hi]] {
        let [x,y]=ui.camera.project(cell.local_to_lon_lat(point),ui.size)?.map(|v|v as f32);
        if !x.is_finite() || !y.is_finite() {return None;}
        x0=x0.min(x); y0=y0.min(y); x1=x1.max(x); y1=y1.max(y);
    }
    Some(([x0,y0,x1-x0,y1-y0],hover))
}

fn place_symbols<'a>(world:&'a World,ui:&'a Ui<'_>,occupied:&mut Vec<[f32;4]>,countries:std::ops::Range<usize>,legend:Option<[f32;4]>,previous:&mut HashSet<usize>,
    player:Option<PlayerPin>,protected:Option<([f32;4],bool)>,
    art:&mut Mesh,text:&mut Mesh,map:&mut Mesh,plates:&mut Mesh,hits:&mut Vec<Hit>)->Vec<network::City<'a>>
{
    use crate::formal_ui::Command;
    use city_nameplates::{Plate, Tier, WorldCity};
    let mut cities=Vec::new();
    let hubs=ui.mode==Mode::Economic && !ui.logistics_station_bounds.is_empty()
        && ui.logistics.lens()==crate::transport_scene::logistics::network::Lens::Hubs;
    let [w,h]=ui.size.map(|n|n as f32);
    let skin=ui.formal.skin;
    let theme=crate::skin1900::palette();
    let regional=ui.camera.level!=crate::camera::Level::World;
    let globe=GlobeEdge::projected(ui);
    let overview=ui.mode==Mode::Political && !ui.formal.population_debug;
    let overview_mpp=crate::camera::Camera::overview(ui.size);
    let pin_slot=occupied.len();
    if !regional && overview && ui.labels {
        if let Some(pin)=player {occupied.push(pin.area);}
    }
    // Independent models keep the original sprite reservation and hit.
    occupied.extend(ui.landmark_bounds.iter().filter_map(|&bounds| match bounds {
        LandmarkBounds::Resident(_,area,..)=>Some(area),
        LandmarkBounds::Independent(..) | LandmarkBounds::ModelCaption(..)=>None,
    }));
    let mut candidates=Vec::new();
    let mut monuments=Vec::new();
    for (index,place) in world.places.iter().enumerate() {
        let kind=map_facilities::symbol(&place.symbol);
        let facility=Facility::at(place, ui.date);
        if !regional && kind=="settlement" && facility.is_none() {continue;}
        let urban=city_nameplates::urban(kind);
        // Unmarked settlements can still have regional names.
        let name_only=regional && urban && !place.reference && facility.is_none() && !place.display_symbol;
        let filter_kind=if kind=="settlement" && facility.is_none() {"town"} else {kind};
        let eligible=(place.display_symbol || name_only)
            && map_facilities::visible(ui.mode,place,filter_kind,facility);
        let ordinary_marker=ui.labels && eligible;
        if (eligible || map_facilities::geographic_palace(ui.mode,place,facility))
            && active(ui.date,&place.from_date,&place.to_date) {
            if let Some((area,tips))=landmark_anchor(place,ui) {
                let object=Object::Place(index);
                let chosen=ui.selected==Some(object);
                if place.selectable {hits.push(Hit { area, action:Action::Select(object) });}
                // The GLB already supplies the visible symbol. A caption does
                // not require a corresponding entry in the icon sprite atlas.
                if ui.labels && (chosen || ui.camera.mpp<=place.max_mpp) {
                    monuments.push((chosen,index,(area,tips)));
                }
                continue;
            }
        }
        let population_marker=ui.formal.population_debug && place.selectable &&
            matches!(kind,"capital"|"admin_primary"|"admin_secondary"|"city"|"town"|"village");
        if !(ordinary_marker || population_marker) || !active(ui.date,&place.from_date,&place.to_date) {continue;}
        let chosen=ui.selected==Some(Object::Place(index));
        let generated=facility.map(Facility::symbol);
        let sprite=skin.map_symbols.get(kind);
        let Some(spec)=generated.as_ref().or(sprite)
            .or_else(||(kind=="port").then(||skin.map_symbols.get("city")).flatten()) else {continue;};
        let mut limit=if regional {spec.region_max_mpp} else {spec.world_max_mpp};
        if place.reference {
            if !regional {continue;}
            limit=limit.min(place.max_mpp);
        }
        let world_city=if overview && !chosen && spec.world && facility.is_none() {
            WorldCity::classify(kind,place.city_population,spec.world_max_mpp,overview_mpp)
        } else {None};
        if let Some(city)=&world_city {limit=city.limit;}
        let retained=previous.contains(&index);
        if !chosen && ((!regional&&!spec.world)||ui.camera.mpp>limit*if retained {1.12} else {1.}) {continue;}
        let Some(point)=ui.camera.project(place.coordinates,ui.size) else {continue;};
        let [x,y]=point.map(|n|n as f32);
        if x<0. || y<0. || x>w || y>h {continue;}
        // Preserve marker/text geometry when only population debug enabled this marker.
        let tier=if regional && ordinary_marker {
            Tier::classify(world,ui.formal.written_world,ui.date,place,kind,facility)
        } else {world_city.as_ref().map(|city|city.tier)};
        let opacity=if overview && !chosen {
            let end=limit.min(match tier {
                _ if map_facilities::military(place)=>limit,
                _ if world_city.is_some()=>limit,
                _ if facility.is_some()=>125.,
                Some(Tier::Capital)=>limit,
                Some(Tier::Hub)=>1250.,
                Some(Tier::City)=>625.,
                _=>125.,
            });
            (1.-crate::camera::smooth(end*0.82,end,ui.camera.mpp)) as f32
        } else {tier.map_or(1., |t|t.opacity(ui.camera.mpp,limit,chosen))};
        // A fade that rounds to zero must not reserve space or accept clicks.
        if overview && city_nameplates::fade([255;4],opacity)[3]==0 {continue;}
        let no_icon=(name_only && !population_marker) || (sprite.is_none() && facility.is_none());
        if !population_marker && (no_icon || tier==Some(Tier::Town)) && opacity<=0. {continue;}
        let px=if no_icon {0.} else {map_markers::PLACE_SIZE*if regional {1.} else {0.78}};
        let area=[x-px/2.,y-px/2.,px,px];
        if area[0]<0.||area[1]<0.||area[0]+px>w||area[1]+px>h {continue;}
        let priority=if let Some(city)=world_city.filter(|_|!regional) {(city.priority,place.city_population)} else {
            (match tier {Some(Tier::Capital)=>100,Some(Tier::Hub)=>92,_=>spec.priority},None)
        };
        candidates.push((index,place,kind,area,chosen,retained,priority,facility,tier,opacity));
    }
    candidates.sort_by(|a,b| b.4.cmp(&a.4).then(b.6.cmp(&a.6)).then(b.5.cmp(&a.5)).then(a.1.id.cmp(&b.1.id)));
    let mut placed=Vec::new();
    previous.clear();
    monuments.sort_by_key(|&(chosen,i,_)|(!chosen,i));
    // Let roofs emerge below the marker at street and district scales.
    // Keep the original centre, collision reservation and full hit box.
    let local_detail=if regional && ui.mode.landmarks() && !ui.formal.population_debug {
        1.-crate::camera::smooth(96.,165.,ui.camera.mpp) as f32
    } else {0.};
    // At regional scales the economic overlay carries the primary marks.
    // Ease ordinary city ink back in as the camera approaches street level.
    let economic_context=if regional && ui.mode==Mode::Economic && ui.formal.native_session
        && !ui.formal.population_debug && !ui.resources.open && !ui.formal.hud.market_map {
        let freight=ui.thematic.atlas.selected.is_none() && ui.resource_controls;
        let atlas=ui.thematic.atlas.sheet.as_ref().is_some_and(|s|ui.thematic.atlas.selected==Some(s.topic));
        let weight=if freight {1.} else if atlas {0.88} else {0.};
        weight * crate::camera::smooth(180.,1450.,ui.camera.mpp) as f32
    } else {0.};
    let orbit=globe.filter(|_|overview && ui.search.is_none() && ui.thematic.atlas.selected.is_none())
        .map_or(0.,|edge|((500.-edge.radius)/280.).clamp(0.,1.));
    let mut terminals=crate::transport_scene::TerminalProximity::default();
    if orbit>0. && !regional && ui.transport_detail.is_none() {
        for &[x,y,w,h] in ui.terminal_bounds {
            terminals.add([x+w*0.5,y+h*0.5]);
        }
    }
    let marker_start=occupied.len();
    let marker_hits=hits.len();
    let mut pending_icons=Vec::new();
    for (i,place,kind,[x,y,px,_],chosen,_,_,facility,tier,opacity) in candidates {
        if placed.len()>=(if regional {160} else {24}) {break;}
        if ui.mode==Mode::Economic && tier.is_some() {
            // A visible freight marker replaces the city's symbol as its caption anchor.
            if let Some(anchor)=city_nameplates::station_anchor([x+px/2.,y+px/2.],ui.logistics_station_bounds) {
                if opacity>0. {placed.push((i,place,anchor,chosen,tier,opacity.max(0.95)));}
                continue;
            }
        }
        // A sprite-free capital can still show the seven-pixel star during
        // the regional transition. Reserve it before laying out any names.
        if px==0. && regional && overview && tier==Some(Tier::Capital) && !chosen && ui.camera.mpp>1025. {
            let star=[x-7.,y-7.,14.,14.];
            if occupied.iter().any(|&old|intersects(star,old)) {continue;}
            occupied.push(star);
            placed.push((i,place,star,chosen,tier,opacity));
            continue;
        }
        if (!chosen || ui.search.is_some()) && occupied.iter().any(|&old|intersects([x-2.,y-2.,px+4.,px+4.],old)) {
            // At city scale a monument may occupy the capital's centre.
            // Keep that model and its pick intact. Try a separate nameplate.
            if regional && tier==Some(Tier::Capital) && matches!(ui.mode,Mode::Geographic | Mode::Political)
                && ui.camera.mpp<=125. && ui.search.is_none() {
                placed.push((i,place,[x+px/2.,y+px/2.,0.,0.],chosen,tier,opacity));
            }
            continue;
        }
        if px==0. {
            placed.push((i,place,[x,y,0.,0.],chosen,tier,opacity));
            continue;
        }
        occupied.push([x-2.,y-2.,px+4.,px+4.]);
        let pick=[x-4.,y-4.,px+8.,px+8.];
        let first=map.vertices.len();
        if let Some(facility)=facility {
            facility.draw(map,[x,y,px,px],place.selectable);
        } else if kind=="station" {
            let mut ink=map_markers::GOLD;
            if !place.selectable {ink[3]=158;}
            map_markers::glyph(map,"station",[x+px/2.,y+px/2.],px,ink);
        } else {
            let asset=format!("map_{kind}");
            let alpha=if regional && overview && tier==Some(Tier::Capital) && !chosen {
                opacity*(1.-crate::camera::smooth(1025.,1250.,ui.camera.mpp) as f32)
            } else if overview || tier==Some(Tier::Town) && !ui.formal.population_debug {opacity} else {1.};
            let detail=if !chosen && tier.is_some() && city_nameplates::urban(kind) && kind!="port" {
                local_detail
            } else {0.};
            // Only earlier, higher priority sites contribute to crowding. The
            // world pass admits at most 24. Keep the full icon anchor and pick.
            let relief=if orbit>0. && !chosen && tier.is_some() {
                let zone=[x-29.,y-24.,px+58.,px+48.];
                let neighbours=occupied[marker_start..].iter().rev().skip(1)
                    .filter(|&&r|intersects(zone,r)).take(2).count();
                let near_player=player.is_some_and(|pin|intersects(zone,pin.area));
                let major=tier==Some(Tier::Capital) && place.city_population.is_some_and(|n|n>=500_000);
                orbit * if near_player {1.} else {neighbours as f32 * 0.5}
                    * if major {0.48} else {1.}
            } else {0.};
            let star_relief=if tier==Some(Tier::Capital) {relief} else {0.};
            let context=if economic_context>0. && !chosen && matches!(kind,"admin_primary"|"admin_secondary"|"city"|"town") {
                economic_context * match tier {
                    Some(Tier::Hub)=>0.68,
                    Some(Tier::City)=>0.88,
                    Some(Tier::Town)=>1.,
                    _=>0.,
                }
            } else {0.};
            let inset=px*(detail*0.235+relief*0.175+star_relief*0.035+context*0.145);
            let alpha=alpha*(1.-0.23*relief-0.05*star_relief-0.24*context);
            let side=px-2.*inset;
            let near_pin_or_terminal=if orbit>0. && !regional && ui.transport_detail.is_none()
                && !chosen && tier==Some(Tier::Capital) {
                let point=[x+px*0.5,y+px*0.5];
                let pin=player.map_or(0.,|pin|{
                    let [u,v]=pin.center;
                    let [dx,dy]=[pin.tip[0]-u,pin.tip[1]-v];
                    let t=(((point[0]-u)*dx+(point[1]-v)*dy)/(dx*dx+dy*dy)).clamp(0.,1.);
                    ((24.-(point[0]-u-t*dx).hypot(point[1]-v-t*dy))/12.).clamp(0.,1.)
                });
                pin.max(terminals.near(point))*orbit.sqrt()
            } else {0.};
            let halo=1.25-0.52*detail-0.48*star_relief-0.4*near_pin_or_terminal-0.43*context;
            let mut color=if place.selectable {[255;4]} else {[184,184,184,153]};
            if context>0. {
                // Temper the cream highlights while retaining the dark roof outline.
                color[0]=(color[0] as f32*(1.-0.16*context)).round() as u8;
                color[1]=(color[1] as f32*(1.-0.08*context)).round() as u8;
            }
            let icon=move |art:&mut Mesh| {
                skin.tinted_sprite(art,&asset,[x+inset-halo,y+inset-halo,side+2.*halo,side+2.*halo],
                    city_nameplates::fade([25,38,36,217],alpha*(1.-0.24*near_pin_or_terminal)));
                skin.tinted_sprite(art,&asset,[x+inset,y+inset,side,side],city_nameplates::fade(color,alpha));
            };
            let projected=if tier.is_none() && place.reference && ui.labels {
                ui.landmark_bounds.iter().find_map(|&bounds| match bounds {
                    LandmarkBounds::Independent(place,area) if place==i=>Some(area),
                    _=>None,
                })
            } else {None};
            if let Some(bounds)=projected {
                pending_icons.push((i,bounds,alpha,art.indices.len(),icon));
            } else { icon(art); }
        }
        if overview {fade_new(map,first,opacity);}
        if chosen {map.line([x+px/2.-4.,y+px+2.],[x+px/2.+4.,y+px+2.],1.5,GOLD);}
        if place.selectable {hits.push(Hit{area:pick,action:Action::Select(Object::Place(i))});}
        previous.insert(i);
        placed.push((i,place,[x,y,px,px],chosen,tier,opacity));
    }
    let adjusted=player.map(|pin|pin.clear_head(ui,occupied,marker_start,legend));
    let moved=player.zip(adjusted).is_some_and(|(a,b)|a.center!=b.center);
    let player=adjusted;
    if let Some(pin)=player.filter(|_|ui.labels) {
        if regional || !overview {occupied.push(pin.area);} else {occupied[pin_slot]=pin.area;}
    }
    // Political and travel terminals are behind the city sprites, but captions
    // must clear both. Keep this after symbol selection so capitals retain their art.
    occupied.extend_from_slice(ui.terminal_bounds);
    occupied.extend(legend);
    // Only the regional political lettering bridges the sprite-to-star change.
    // Keep the same admitted places and the country and terminal reservations.
    let regional_names=regional && overview && ui.labels && ui.search.is_none()
        && ui.transport_detail.is_none() && !ui.formal.hud.market_map;
    let economic_sheet=regional && ui.mode==Mode::Economic
        && ui.search.is_none() && ui.transport_detail.is_none() && !ui.formal.hud.market_map
        && ui.thematic.atlas.sheet.as_ref().is_some_and(|sheet| {
            use crate::thematic_map::atlas::Topic;
            ui.thematic.atlas.selected==Some(sheet.topic) && !matches!(sheet.topic,Topic::Markets|Topic::Capacity)
        });
    let ordinary_plates=regional_names && ui.thematic.atlas.selected.is_none()
        || economic_sheet && !ui.formal.population_debug;
    let geographic_plates=regional && ui.mode==Mode::Geographic && ui.labels
        && ui.thematic.atlas.selected.is_none() && ui.search.is_none()
        && ui.transport_detail.is_none() && !ui.formal.hud.market_map;
    let regional_gap=if regional_names {
        6.*crate::camera::smooth(1025.,2400.,ui.camera.mpp) as f32
    } else {0.};
    // Add breathing room for lettering only, after all icon picks are fixed.
    if orbit>0. {
        let pad=2.+2.*orbit;
        for [x,y,w,h] in &mut occupied[countries] {
            *x-=pad;
            *y-=pad;
            *w+=2.*pad;
            *h+=2.*pad;
        }
        if let Some(PlayerPin{area:[x,y,w,h],..})=player {
            occupied.push([x-pad,y-pad,w+2.*pad,h+2.*pad]);
        }
    }
    placed.sort_by_key(|&(_,_,_,chosen,tier,_)|std::cmp::Reverse((chosen,tier)));
    // Space only the lettering. Do not enlarge geographical symbol bounds.
    let caption_gap=(orbit*7.+orbit*(1.-orbit)*6.).max(regional_gap);
    let local_scale=local_detail*(25.5/ui.camera.mpp.max(25.5)).sqrt() as f32;
    // The regional pass admits at most 160 symbols. Record only the
    // existing mesh ranges, without a second layout or a new heap buffer.
    let mut capitals=[None;160];
    let mut capital_count=0;
    for (i,place,anchor,chosen,tier,opacity) in placed {
        if opacity<=0. {continue;}
        // The capital star replaces only the sprite. Its caption follows
        // the admitted marker's own fade through the regional/world handoff.
        let opacity=if regional && overview && tier==Some(Tier::Capital) && !chosen {
            let far=crate::camera::smooth(1025.,1250.,ui.camera.mpp) as f32;
            if far>0. {
                let [x,y,w,h]=anchor;
                let alpha=opacity*far;
                city_nameplates::capital_star(map,[x+w*0.5,y+h*0.5],
                    city_nameplates::fade(GOLD,alpha),Some(city_nameplates::fade(theme.shade,alpha)));
            }
            if regional_names {opacity} else {opacity*(1.-far)}
        } else if regional && overview && !chosen && place.city_population.is_some() {
            // Use the city's own reported population, never its district's.
            // The original marker cutoff and collisions remain upper bounds.
            let end=match tier {
                Some(Tier::Hub | Tier::City) if regional_names
                    && place.city_population.is_some_and(|n|n>=100_000) => 3900.,
                Some(Tier::Hub) if regional_names => 1950.,
                Some(Tier::Hub) => 1250.,
                _ => 625.,
            };
            opacity.min((1.-crate::camera::smooth(end*0.82,end,ui.camera.mpp)) as f32)
        } else {opacity};
        if city_nameplates::fade([255;4],opacity)[3]==0 {continue;}
        // At the limb, foreshortening puts an inward caption far from its
        // apparent coast. Retain the actual symbol and its original pick area.
        let distant = globe.filter(|edge| edge.radius < 480. && !ui.formal.population_debug
            && matches!(ui.mode,Mode::Geographic|Mode::Political));
        if !chosen && anchor[2]>0. && distant.is_some_and(|edge| {
            let [x,y,b,a]=anchor;
            let dx=x+b*0.5-edge.center[0];
            let dy=(y+a*0.5-edge.center[1])/edge.pitch;
            let inset=((480.-edge.radius)*0.12).min(28.);
            dx.hypot(dy)>edge.radius-inset
        }) {continue;}
        let object=Object::Place(i);
        let name=object_name(world,skin,object);
        if let Some(tier)=tier {
            let plain_city=geographic_plates && !chosen && place.facility.is_none()
                && city_nameplates::urban(map_facilities::symbol(&place.symbol));
            let plain_capital=plain_city && tier==Tier::Capital;
            // Once a name is admitted to the transport overlay, keep its
            // lettering readable against the lines until its normal cutoff.
            let opacity=if ui.mode==Mode::Economic && !ui.logistics_station_bounds.is_empty() {
                opacity.max(0.89)
            } else if plain_capital && opacity<1. {
                // The original byte-alpha gate above drops the caption just
                // before the tier cutoff. Ease to zero at that same boundary.
                let tail=crate::camera::smooth(0.5/255.,0.01,f64::from(opacity)) as f32;
                tail*opacity/(opacity+(1.-opacity)/1024.)
            } else if opacity<1. && (plain_city || economic_sheet && tier==Tier::Capital && !chosen) {
                // Only the admitted caption changes. Keep both ends of the fade
                // fixed, including the original zero-alpha rejection above.
                opacity/(opacity+(1.-opacity)/48.)
            } else if ordinary_plates && !chosen && tier!=Tier::Capital && opacity<1.
                && place.facility.is_none() && city_nameplates::urban(map_facilities::symbol(&place.symbol)) {
                // The original fade already admitted this caption. Compress
                // its translucent tail without altering the symbol or cutoff.
                opacity/(opacity+(1.-opacity)/64.)
            } else if regional && overview && !chosen && (regional_names || ui.thematic.atlas.selected.is_some())
                && ui.search.is_none() && matches!(tier,Tier::Capital | Tier::Hub)
                && ui.camera.mpp>1025. && ui.camera.mpp<1250. {
                // Ease admitted plates whose marker itself fades at this zoom.
                // Both ends of the original opacity range remain fixed.
                let ramp=crate::camera::smooth(1025.,1160.,ui.camera.mpp) as f32;
                let legible=1.-(1.-opacity).powi(12);
                opacity+(legible-opacity)*ramp
            } else {opacity};
            let station_anchor=anchor;
            let anchor=if overview && globe.is_some_and(|edge|edge.radius<680.) {
                // A nearby transport diamond is not the city's position.
                anchor
            } else {city_nameplates::caption_anchor(anchor,ui.terminal_bounds,ui.camera.mpp)};
            let plate=Plate {tier,opacity,anchor,chosen};
            let local=local_scale>0. && city_nameplates::urban(map_facilities::symbol(&place.symbol));
            // Hover affects the site in that cell only, never adjacent captions.
            let avoid=protected.and_then(|(rect,hover)| {
                let [ax,ay,aw,ah]=anchor;
                (!hover || crate::lobby::contains(rect,[f64::from(ax+aw*0.5),f64::from(ay+ah*0.5)]))
                    .then_some(rect)
            });
            let first=[plates.vertices.len(),text.vertices.len()];
            let area=if local || globe.is_some() || avoid.is_some() {
                let roofs=if local {ui.city_roofs} else {&[]};
                // Try all clear positions before allowing the original city
                // placement. Roofs never change marker admission or picks.
                let count=occupied.len();
                occupied.extend_from_slice(roofs);
                let area=plate.draw_local(skin,name,[w,h],occupied,plates,text,local_scale,globe,avoid,orbit,roofs,plain_city);
                occupied.truncate(count);
                if area.is_none() && !roofs.is_empty() {
                    plate.draw_local(skin,name,[w,h],occupied,plates,text,local_scale,globe,avoid,orbit,roofs,plain_city)
                } else {area}
            } else if plain_city {
                plate.draw_local(skin,name,[w,h],occupied,plates,text,0.,None,None,0.,&[],true)
            } else {
                plate.draw(skin,name,[w,h],occupied,plates,text)
            };
            if let Some(area)=area {
                let gap=caption_gap;
                let padded=[area[0]-gap,area[1]-gap,area[2]+gap*2.,area[3]+gap*2.];
                occupied.push(padded);
                if hubs && !name.is_empty() {
                    cities.push((place.id.as_str(),name,station_anchor,padded));
                }
                // The capital star has its own hit area in the symbol pass.
                if place.selectable && (!plain_capital || opacity>=0.18) {
                    if plain_capital && !ui.formal.population_debug && ui.camera.mpp<625.
                        && avoid.is_none() && station_anchor[2]>0. && gap==0.
                        && city_nameplates::side_after_close(anchor,area,local_scale) {
                        capitals[capital_count]=Some((anchor,occupied.len()-1,hits.len(),first,
                            [plates.vertices.len(),text.vertices.len()]));
                        capital_count+=1;
                    }
                    hits.push(Hit{area,action:Action::Select(object)});
                }
            }
            continue;
        }
        if anchor[2]==0. {continue;}
        let [u,v,px,ph]=city_nameplates::caption_anchor(anchor,ui.terminal_bounds,ui.camera.mpp);
        let width=skin.width(name,0);
        let right=[u+px+4.,v+ph*0.5-7.];
        let bounds=|[x,y]:[f32;2]|[x-2.,y-2.,width+4.,19.];
        let blocked=|area|occupied.iter().any(|&old|intersects(area,old));
        let [x,y]=if let Some(edge)=globe.filter(|edge|!edge.contains(bounds(right))) {
            // Swap sides only at the rim. Stay beside the original symbol.
            let mid=u+(px-width)*0.5;
            let left=u-width-4.;
            let inward=if u+px*0.5>edge.center[0] {left} else {right[0]};
            let vertical=if v+ph*0.5>edge.center[1] {v-20.} else {v+ph+4.};
            let Some(pos)=[[left,right[1]],[mid,vertical],[inward,vertical]]
                .into_iter().find(|&pos| {
                    let area=bounds(pos);
                    edge.contains(area) && area[0]>=0. && area[0]+area[2]<=w && !blocked(area)
                }) else {continue;};
            pos
        } else {
            if right[0]+width>w || blocked(bounds(right)) {continue;}
            right
        };
        let area=bounds([x,y]);
        occupied.push(area);
        if let Some(edge)=distant.filter(|_|ui.mode==Mode::Geographic) {
            let alpha=(154.*((480.-edge.radius)/160.).min(1.)) as u8;
            plates.rect(area[0],area[1],area[2],area[3],crate::skin1900::alpha(theme.shade,alpha));
        }
        let before=text.vertices.len();
        for [dx,dy] in [[-1.,0.],[1.,0.],[0.,-1.],[0.,1.]] {
            skin.text(text,name,0,[x+dx,y+dy],width+1.,city_nameplates::fade(crate::skin1900::alpha(theme.shade,230),if overview {opacity} else {1.}));
        }
        skin.text(text,name,0,[x,y],width+1.,city_nameplates::fade(theme.ivory,if overview {opacity} else {1.}));
        // Replace the two sprite quads only once real lettering fits.
        // Keep the short leader between the padded model and the name.
        if text.vertices.len()>before {
            if let Some(slot)=pending_icons.iter().position(|row|row.0==i) {
                let (_, [left,top,width,height],alpha,_,_)=&pending_icons[slot];
                let from=[*left+*width,*top+*height*0.5];
                let to=[area[0]-1.,area[1]+area[3]*0.5];
                let own=[anchor[0]-2.,anchor[1]-2.,anchor[2]+4.,anchor[3]+4.];
                let line=[from[0],from[1].min(to[1])-1.5,to[0]-from[0],(from[1]-to[1]).abs()+3.];
                if line[2]>=3. && !occupied.iter().any(|&old|old!=own && intersects(line,old)) {
                    map.line(from,to,3.,city_nameplates::fade(theme.shade,*alpha));
                    map.line(from,to,1.25,city_nameplates::fade(theme.ivory,*alpha));
                    drop(pending_icons.remove(slot));
                }
            }
        }
        if place.selectable {
            hits.push(Hit { area, action: Action::Select(Object::Place(i)) });
        }
    }
    // previous was cleared before marker placement. Only an icon already
    // placed this frame can suppress its independent model caption here.
    for &bounds in ui.landmark_bounds {
        let LandmarkBounds::ModelCaption(i,area,tips)=bounds else {continue;};
        let place=&world.places[i];
        let chosen=ui.selected==Some(Object::Place(i));
        if ui.labels && !previous.contains(&i) && place.display_symbol
            && (chosen || ui.camera.mpp<=place.max_mpp)
            && active(ui.date,&place.from_date,&place.to_date)
            && map_facilities::visible(ui.mode,place,map_facilities::symbol(&place.symbol),Facility::at(place,ui.date)) {
            monuments.push((chosen,i,(area,Some(tips))));
        }
    }
    // City lettering has first choice. Keep landmark leaders clear of
    // the same roofs as the plates without enlarging any model's hit.
    let mut caption_hit=|i:usize,area| {
        previous.insert(i);
        if world.places[i].selectable {
            hits.push(Hit {area,action:Action::Select(Object::Place(i))});
        }
    };
    monuments.retain(|&(chosen,i,(anchor,tips))| {
        let object=Object::Place(i);
        let name=object_name(world,skin,object);
        let count=occupied.len();
        occupied.extend_from_slice(ui.city_roofs);
        let label=landmark_callout::draw(skin,name,[w,h],anchor,tips,chosen,occupied,plates,text);
        occupied.truncate(count);
        let Some((area,line))=label else {return tips.is_some();};
        occupied.extend([area,line]);
        caption_hit(i,area);
        false
    });
    // Keep the normal four slots and every existing pick first. A
    // fallback leader can only identify an already projected monument.
    for (chosen,i,(anchor,tips)) in monuments {
        if ui.formal.hud.desk.modal.get() {break;}
        let Some(tips)=tips else {continue;};
        let name=object_name(world,skin,Object::Place(i));
        let count=occupied.len();
        occupied.extend_from_slice(ui.city_roofs);
        let label=landmark_callout::side(skin,name,[w,h],anchor,tips,chosen,occupied,plates,text);
        occupied.truncate(count);
        if let Some((area,line))=label {
            occupied.extend([area,line]);
            caption_hit(i,area);
        }
    }
    // Keep all admissions and callouts fixed. Move the plate, its lettering
    // and its own pick together, before the player hit can be inserted.
    for &(anchor,slot,hit,first,end) in capitals[..capital_count].iter().flatten() {
        let area=occupied[slot];
        let obstacles=occupied[..slot].iter().chain(&occupied[slot+1..]).chain(ui.city_roofs).copied()
            .chain(ui.landmark_bounds.iter().map(|bounds|match *bounds {
                    LandmarkBounds::Resident(_,r,..) | LandmarkBounds::Independent(_,r)
                    | LandmarkBounds::ModelCaption(_,r,_)=>r,
            }));
        let Some(next)=city_nameplates::capital_above(anchor,area,[w,h],ui.camera.mpp,obstacles)
            else {continue;};
        for vertex in plates.vertices[first[0]..end[0]].iter_mut()
            .chain(&mut text.vertices[first[1]..end[1]]) {
            vertex.position[0]+=next[0]-area[0];
            vertex.position[1]+=next[1]-area[1];
        }
        occupied[slot]=next;
        hits[hit].area=next;
    }
    // A blocked name or leader keeps both sprite quads at the original
    // depth in the marker layer. Restore later positions first.
    for (_,_,_,at,icon) in pending_icons.into_iter().rev() {
        let start=art.indices.len();
        icon(art);
        let count=art.indices.len()-start;
        art.indices[at..].rotate_right(count);
    }
    if let Some(PlayerPin{tip,center:[x,cy],area,direction:d})=player {
                let blue=[67,143,227,255];
                let white=[255;4];
                let inner=[tip[0]+(x-tip[0])*3./((cy-tip[1]).abs()-4.),tip[1]-3.*d];
                map.shape(&[tip,[x-8.*d,cy+4.*d],[x+8.*d,cy+4.*d]],white);
                map.shape(&[inner,[x-6.*d,cy+3.*d],[x+6.*d,cy+3.*d]],blue);
                let circle=|mesh:&mut Mesh,center:[f32;2],radius:f32,color| {
                    let points=std::array::from_fn::<_,24,_>(|i|{
                        let angle=i as f32*std::f32::consts::TAU/24.;
                        [center[0]+radius*angle.cos(),center[1]+radius*angle.sin()]
                    });
                    mesh.shape(&points,color);
                };
                circle(map,[x,cy],11.,white);
                circle(map,[x,cy],9.,blue);
                circle(map,[x,cy-3.],2.5,white);
                let mut prev=[x-4.5,cy+5.];
                for step in 1..=12 {
                    let angle=std::f32::consts::PI*(1.+step as f32/12.);
                    let next=[x+4.5*angle.cos(),cy+5.+4.5*angle.sin()];
                    map.line(prev,next,2.,white);
                    prev=next;
                }
                let action=Action::Hud(Command::PlayerMarker);
                if moved {
                    // A sprite drawn over the stem keeps its original pick.
                    hits.insert(marker_hits,Hit{area,action});
                    hits.push(Hit{area:[x-11.,cy-11.,22.,22.],action});
                } else {hits.push(Hit{area,action});}
    }
    cities
}

pub(crate) fn place_card(selected:Option<Object>,map_page:bool)->Option<usize> {
    match selected {Some(Object::Place(i)) if map_page => Some(i), _ => None}
}

fn card_topic(world:&World,i:usize,mode:Mode,date:&str)->Option<Mode> {
            let place=&world.places[i];
            let facility=Facility::at(place,date);
            if map_facilities::military(place) {
                Some(Mode::Military)
            } else { facility.map(Facility::mode).or(match map_facilities::symbol(&place.symbol) {
                "historic_site"|"castle"|"fort"|"monument"|"religious"|"eiffel"|"clock_tower"|"pyramids"=>Some(Mode::Geographic),
                "station"|"bridge"|"port"=>Some(Mode::Economic),
                _=>None,
            }) }.filter(|candidate| *candidate!=mode)
}

pub(crate) fn card_bounds(hud:&crate::formal_ui::Hud,size:[u32;2],debug:bool,topic:Option<Mode>)->[f32;4] {
    let height=(if debug {200.} else {148.}) + if topic.is_some(){32.}else{0.};
    hud.floating.bounds(floating::Kind::Selection,size,[17.,83.,300.,height])
}

pub(crate) fn map_card_bounds(world:&World,i:usize,mode:Mode,date:&str,hud:&crate::formal_ui::Hud,size:[u32;2],debug:bool)->[f32;4] {
    card_bounds(hud,size,debug,card_topic(world,i,mode,date))
}

pub(crate) fn place_detail_bounds(hud:&crate::formal_ui::Hud,size:[u32;2],stations:usize)->[f32;4] {
    let height=if stations==0 {244.} else {
        (276. + 56.*(stations-1) as f32).min((size[1] as f32-116.).max(276.))
    };
    let width=(size[0] as f32-24.).clamp(280.,504.);
    hud.floating.bounds(floating::Kind::PlaceDetails,size,[(size[0] as f32-width)*0.5,105.,width,height])
}

fn place_category(p:&Place,date:&str,skin:&crate::formal_ui::Skin)->&'static str {
    let (zh,en)=match Facility::at(p,date) {
        Some(Facility::Industrial)=>("工业设施","Industrial facility"),
        Some(Facility::Mining)=>("矿业设施","Mining facility"),
        Some(Facility::Government) if p.reference=>("政务建筑","Civic landmark"),
        Some(Facility::Government)=>("政府机关","Government building"),
        Some(Facility::MilitaryBase)=>("军事基地","Military base"),
        Some(Facility::Aviation)=>("航空设施","Airfield"),
        None=>match map_facilities::symbol(&p.symbol) {
            "historic_site"=>("历史遗址","Historic site"), "castle"=>("城堡","Castle"),
            "fort"=>("要塞","Fort"), "monument"=>("纪念建筑","Monument"),
            "religious"=>("宗教建筑","Religious landmark"), "eiffel"=>("铁塔","Tower"),
            "clock_tower"=>("钟楼","Clock tower"), "pyramids"=>("金字塔","Pyramids"),
            "station"=>("车站","Station"), "bridge"=>("桥梁","Bridge"), "port"=>("港口","Port"),
            "capital"=>("首都","Capital"), "admin_primary"|"admin_secondary"=>("行政中心","Administrative seat"),
            "town"|"city"=>("城镇","Town or city"), "village"|"settlement"=>("聚落","Settlement"),
            _=>("地点","Place"),
        },
    };
    skin.choose(zh,en)
}

pub type Layers = [(Mesh,Ink);13];

#[cfg(test)]
pub fn compose(world:&World,atlas:&Atlas,ui:Ui<'_>,markers:&mut HashSet<usize>)->(Vec<(Mesh,Ink)>,Vec<Hit>) {
    let mut windows=floating::Stack::default();
    let (mut layers,mut hits,_)=compose_frame(world,atlas,ui,markers,&mut windows,&[],|_|None);
    windows.publish(&mut floating::Layout::default(),&mut layers,&mut hits);
    (layers,hits)
}

pub(crate) fn compose_frame(world:&World,_:&Atlas,ui:Ui<'_>,markers:&mut HashSet<usize>,
    windows:&mut floating::Stack,sites:&[crate::cold_scene::SiteBounds],
    center_admin:impl FnOnce([f64;2])->Option<usize>)->(Vec<(Mesh,Ink)>,Vec<Hit>,Option<[f32;4]>) {
    let [w,h]=ui.size.map(|x|x as f32);
    let mut map=Mesh::default();let mut labels_mesh=Mesh::default();
    let mut panels=Mesh::default();let text=Mesh::default();let mut flags=Mesh::default();
    let mut hud_art=Mesh::default();let mut hud_type=Mesh::default();let mut instrument=Mesh::default();let mut clock=Mesh::default();
    let mut marker_art=Mesh::default();
    let mut marker_type=Mesh::default();
    let mut hits=Vec::new();
    if ui.formal.hud.menu.modal() {
        let reference=ui.formal.draw(&mut panels,&mut hud_art,&mut hud_type,&mut clock,&mut flags,&mut instrument,&mut hits,None);
        return (vec![(map,Ink::Solid),(instrument,Ink::Instrument),(Mesh::default(),Ink::HistoryLight),
            (marker_art,Ink::HudArt),(labels_mesh,Ink::CountryText),(marker_type,Ink::HudText),(panels,Ink::Solid),(text,Ink::Text),(flags,Ink::Flag),(ui.formal.clock_gears(),Ink::ClockGears),(hud_art,if ui.formal.hud.mechanical.hidden {Ink::HudArt}else{Ink::HudArtGlass}),(clock,Ink::Solid),(hud_type,Ink::HudText)],hits,reference);
    }
    let mut occupied=vec![[0.,0.,w,55.],[0.,h-51.,w,51.]];
    occupied.extend([[w-269.,h-98.,269.,98.],[w-130.,0.,130.,112.]]);
    if ui.formal.session.is_some_and(|s| !s.observer) {
        occupied.push(crate::formal_ui::status_plaque(ui.size));
        occupied.push([29.,h-210.,101.,135.]);
        occupied.push([8.,h-68.,138.,68.]);
        occupied.push(message_tab_reservation(w,h));
    }
    use floating::Kind;
    let layout=&ui.formal.hud.floating;
    // A submitted miss may remain in feedback while the user edits the query.
    // Coordinates are accepted separately from the place and topic list.
    let missed=ui.formal.search_miss() && ui.search_results.is_empty() && ui.search.is_some_and(|query| {
        if query.trim().is_empty() {return false;}
        let mut parts=query.split(|ch:char| ch.is_whitespace() || ch==',').filter(|s|!s.is_empty());
        !matches!((parts.next().and_then(|s|s.parse::<f64>().ok()),
            parts.next().and_then(|s|s.parse::<f64>().ok()),parts.next()),
            (Some(lon),Some(lat),None) if (-180. ..=180.).contains(&lon) && (-90. ..=90.).contains(&lat))
    });
    let search_rows=ui.search_results.len()+usize::from(missed);
    let search_area=layout.bounds(Kind::Search,ui.size,[w/2.-226.,ui.formal.search_default_top(),452.,78.+search_rows as f32*30.]);
    if ui.search.is_some() {
        let [x,y,width,height]=search_area;
        occupied.push([x-2.,y-2.,width+4.,height+4.]);
    }
    let market_height=if ui.formal.session.and_then(|s|s.market.as_ref()).is_some_and(|m|m.sites.is_empty()) {69.} else {44.};
    let market_area=layout.bounds(Kind::MarketMap,ui.size,[(w-506.)/2.,83.,506.,market_height]);
    if ui.formal.hud.market_map {occupied.push(market_area);}
    ui.formal.reserve_compass_seals(&mut occupied);
    ui.formal.reserve_character_card(&mut occupied);
    if ui.formal.population_debug {occupied.push(crate::pop_debug_ui::placement(ui.formal.hud, ui.size).rect);}
    let card=place_card(ui.selected,ui.formal.hud.page==crate::formal_ui::Page::Map)
        .filter(|_| !layout.hidden(Kind::Selection));
    let card=card.map(|object| {
        let topic=card_topic(world,object,ui.mode,ui.date);
        (object,topic,card_bounds(ui.formal.hud,ui.size,ui.formal.debug.is_some(),topic))
    });
    if let Some((_,_,rect))=card {occupied.push(rect);}
    if ui.gameplay_visible && ui.formal.hud.desk.drawer!=crate::formal_ui::gameplay::Drawer::Closed {occupied.push(ui.formal.hud.drawer_bounds(ui.size));}
    if let Some(rect)=ui.formal.page_rect(){occupied.push(rect);}
    let resource_detail=ui.resource_controls && ui.resources.open;
    let logistics=ui.mode==Mode::Economic && ui.thematic.atlas.selected.is_none() && ui.resource_controls && ui.formal.native_session;
    // Search hides the controls while the map still draws the stations.
    let label_limit=95+ui.logistics_station_bounds.len();
    if logistics && !layout.hidden(Kind::Logistics) {occupied.push(ui.logistics_ui.panel_bounds(ui.formal.hud,ui.size));}
    let network_active=logistics && !resource_detail &&
        ui.logistics.lens()!=crate::transport_scene::logistics::network::Lens::Freight;
    if network_active && !layout.hidden(Kind::LogisticsLegend) {occupied.push(network::rect(&ui));}
    if logistics && !resource_detail && !network_active && !layout.hidden(Kind::LogisticsLegend) {
        if let Some(area)=ui.logistics.legend_bounds(&ui.formal,ui.econ_legend) {occupied.push(area);}
    }
    occupied.extend_from_slice(ui.logistics_station_bounds);
    let map_page=ui.formal.hud.page==crate::formal_ui::Page::Map && !ui.formal.hud.market_map
        && !ui.formal.population_debug;
    let atlas_visible=map_page && ui.formal.native_session && ui.formal.hud.menu==crate::formal_ui::Menu::None
        && ui.search.is_none() && ui.country.is_none() && !ui.details && ui.transport_detail.is_none();
    let atlas_sheet=ui.thematic.atlas.sheet.as_ref().filter(|_|atlas_visible);
    let hidden_topic=atlas_sheet.filter(|_|layout.hidden(Kind::Legend(ui.mode)))
        .map(|sheet|sheet.topic.title(ui.formal.skin.english()));
    if hidden_topic.is_some() {occupied.push([w-269.,h-118.,269.,20.]);}
    if atlas_visible {
        if ui.thematic.atlas.open {occupied.push(atlas::selector_rect(&ui));}
    }
    if let Some(sheet)=atlas_sheet.filter(|_| !layout.hidden(Kind::Legend(ui.mode))) {
        occupied.push(atlas::legend_rect(&ui,sheet));
    }
    let protected=caption_cell_bounds(&ui);
    let map_pin=player_pin(&ui);
    let map_key = (atlas_sheet.is_none() && ui.formal.hud.page==crate::formal_ui::Page::Map && !ui.formal.hud.market_map
        && !layout.hidden(Kind::Legend(ui.mode)) && ui.formal.hud.menu==crate::formal_ui::Menu::None && ui.search.is_none()
        && ui.country.is_none() && !ui.details && ui.transport_detail.is_none())
        .then(|| legend::Key::new(&ui,world,protected,map_pin,&occupied)).flatten();
    if let Some(key)=&map_key { occupied.push(key.area); }
    let mut map_ink=Ink::Solid;
    // Regional freight needs the pin only in place_symbols.
    let globe=GlobeEdge::projected(&ui);
    let player=if resource_detail || network_active || globe.is_some() {map_pin} else {None};
    if resource_detail {
        occupied.push(crate::resource_map::panel_bounds(ui.resources,ui.formal.hud,ui.size));
        let pin_slot=occupied.len();
        if let Some(PlayerPin{area:[x,y,w,h],direction,..})=player {
            occupied.push([x-1.,y-if direction>0. {1.} else {0.},w+2.,h+1.]);
        }
        let land=crate::resource_map::draw_layer(ui.resources,&ui.formal,ui.year,&mut map,&mut marker_type,&mut hits,&mut occupied);
        if player.is_some() {occupied.remove(pin_slot);}
        if !land.is_empty() {map_ink=Ink::LandCells(land.start,land.end);}
    } else if atlas_sheet.is_none() && map_page && ui.labels && (!matches!(ui.mode,Mode::Military|Mode::Economic)
        || (ui.mode==Mode::Military && ui.camera.mpp<crate::camera::CITY_INK_MPP && ui.formal.written_world.is_some())) {
        ui.resources.draw_overview(ui.camera,ui.size,ui.year,ui.mode,ui.formal.written_world,&mut map);
    }
    let overview_end=map.vertices.len();
    if let Some(edges) = ui.military_edges.filter(|m| !m.indices.is_empty()) {
        let start = map.indices.len() as u32;
        map.append(edges);
        map_ink = Ink::LandCells(start, map.indices.len() as u32);
    }
    let mut hubs=Vec::new();
    if map_page {
        ui.thematic.draw_layer(&ui.formal,&mut occupied,&mut map,&mut marker_type);
        if network_active {
            if let Some(pin)=player {occupied.push(pin.area);}
            hubs=network::names(&ui,&mut occupied);
        }
        use crate::thematic_map::atlas::Topic;
        if atlas_sheet.is_some_and(|sheet|matches!(sheet.topic,Topic::Markets|Topic::Capacity)) {
            market_hubs::draw(&ui,&mut map,&mut marker_type,&mut occupied);
        }
    }
    let opening_stations = match ui.selected {
        Some(Object::Place(index)) if ui.details && ui.mode == Mode::Military => ui.formal.written_world
            .map_or(&[][..], |host| host.regimental_opening_stations(&world.places[index].id)),
        _ => &[],
    };
    let detail_bounds=place_detail_bounds(ui.formal.hud,ui.size,opening_stations.len());
    if ui.details && matches!(ui.selected,Some(Object::Place(_))) {occupied.push(detail_bounds);}
    if let Some(country)=ui.country {occupied.push(ui.formal.hud.country_bounds(country,ui.size));}
    if let Some(detail)=ui.transport_detail {occupied.push(detail.floating_rect(ui.formal.hud,ui.size));}
    let projection = ui.camera.point_projection(ui.size);
    let player_area=globe.and(player).map(|pin|pin.area);
    let country_start=occupied.len();
    let ordinary=map_page && ui.thematic.atlas.selected.is_none() && ui.thematic.atlas.sheet.is_none();
    let (mut probes,mut added)=(0,0);
    for label in labels(world,&ui,&projection,ordinary) {
        if occupied.len()>label_limit {break;}
        let [x,y]=label.xy;
        if x<8. || x>w-8. || y<55. || y>h-51. {continue;}
        let selected=Some(label.object)==ui.selected;
        if atlas_sheet.is_some() {
            let skin=ui.formal.skin;
            let p=crate::skin1900::palette();
            let name=skin.country_label_text(label.name);
            let width=(skin.width(&name,0)+16.).clamp(46.,154.);
            let rect=[x-width*0.5,y-12.,width,24.];
            if globe.is_some_and(|edge|!edge.contains(rect)) || player_area.is_some_and(|pin|intersects(pin,rect)) {continue;}
            if rect[0]<4. || rect[0]+width>w-4. || occupied.iter().any(|&old|intersects(old,rect)) {continue;}
            map.rect(rect[0],rect[1],width,24.,crate::skin1900::alpha(p.shade,220));
            map.rect(rect[0]+3.,rect[1]+23.,width-6.,1.,p.edge);
            skin.tab_label(&mut marker_type,&name,rect,p.ivory);
            occupied.push(rect);
            hits.push(Hit{area:rect,action:Action::Select(label.object)});
            continue;
        }
        let m=ui.camera.mpp;
        let alpha=(crate::camera::smooth(312.5,375.,m)
            * if label.regional {1.-crate::camera::smooth(3600.,4600.,m)}
              else if label.rank>3 {1.-crate::camera::smooth(1025.,1250.,m)} else {1.}) as f32;
        // A nearly invisible minor label must not reserve a city slot or a hit.
        if ordinary && label.rank>3 && m>=1025. && alpha<0.45 {continue;}
        {
            let run=if label.regional {
                if probes>=6 || added>=3 {break;}
                probes+=1;
                let Some(t)=label.territory else {continue;};
                country_labels::regional_layout(ui.formal.skin,label.name,label.xy,t,&projection,m)
            } else {
                country_labels::layout(ui.formal.skin,label.name,label.xy,label.territory,&projection)
            };
            let Some(mut layout)=run else {continue;};
            let mut capital=None;
            if let Object::Polity(i)=label.object {
                let polity=&world.polities[i];
                if !polity.display_only && !polity.capital.is_empty() {
                    if let Some(point)=ui.camera.project(polity.capital_coordinates,ui.size) {
                        // Allow for the sprite outline and the difference
                        // between the polity and place coordinates.
                        let [cx,cy]=point.map(|v|v as f32);
                        let r=map_markers::PLACE_SIZE*0.5+5.;
                        layout.clear_capital([cx,cy],r);
                        capital=Some([cx-r,cy-r,2.*r,2.*r]);
                    }
                }
            }
            if let Some(territory)=label.territory {
                let required=label.regional && m>=1125.;
                if !layout.fit_ends(territory,ui.camera,ui.size,&occupied,required) && required {continue;}
            }
            let mut leader=None;
            if let Some(edge)=globe {
                let Some(area)=edge.inset(layout.area,label.xy) else {continue;};
                if area!=layout.area {
                    if capital.is_some_and(|star|intersects(star,area)) {continue;}
                    let [u,v,a,b]=area;
                    let end=[x.clamp(u,u+a),y.clamp(v,v+b)];
                    if (end[0]-x).hypot(end[1]-y)>1. {
                        let line=[x.min(end[0])-1.,y.min(end[1])-1.,(x-end[0]).abs()+2.,(y-end[1]).abs()+2.];
                        if occupied.iter().any(|&old|intersects(old,line))
                            || player_area.is_some_and(|pin|intersects(pin,line))
                            || capital.is_some_and(|star|intersects(star,line)) {continue;}
                        leader=Some((end,line));
                    }
                    layout.move_to([u,v]);
                }
                if player_area.is_some_and(|pin|intersects(pin,area)) {continue;}
            }
            let area = layout.area;
            if label.regional && map_pin.is_some_and(|pin|intersects(pin.area,area)) {continue;}
            if area[0]<4. || area[0]+area[2]>w-3. || area[1]<0. || area[1]+area[3]>h
                || occupied.iter().any(|old|intersects(area,*old)) {continue;}
            if let Some((end,line))=leader {
                map.line(label.xy,end,2.5,[13,16,19,220]);
                map.line(label.xy,end,1.,GOLD);
                occupied.push(line);
            }
            let start=(labels_mesh.vertices.len(),marker_type.vertices.len());
            layout.draw(&mut labels_mesh, &mut marker_type, selected);
            fade_new(&mut labels_mesh,start.0,alpha);
            fade_new(&mut marker_type,start.1,alpha);
            occupied.push(area);
            hits.push(Hit{area,action:Action::Select(label.object)});
            if label.regional {added+=1;}
        }
    }
    let countries=country_start..occupied.len();
    // Reserve all market diamonds before placing city and market captions.
    let mut market_points=Vec::new();
    if ui.formal.hud.market_map && ui.formal.hud.menu==crate::formal_ui::Menu::None {
        if let Some(market)=ui.formal.session.and_then(|s|s.market.as_ref()) {
            let start=occupied.len();
            for (index,site) in market.sites.iter().enumerate() {
                let Some([x,y])=ui.camera.project(site.point,ui.size).map(|p|p.map(|n|n as f32)) else{continue;};
                if x<16.||x>w-16.||y<113.||y>h-80. {continue;}
                let area=[x-12.,y-12.,24.,24.];
                if intersects(area,market_area) || occupied[start..].iter().any(|old|intersects(area,*old)) {continue;}
                occupied.push(area);
                market_points.push((index,[x,y],area));
            }
        }
    }
    let show_resources=crate::resource_map::available(ui.mode,ui.formal.hud.page,ui.formal.hud.menu,ui.formal.hud.market_map,ui.transport_detail.is_some())
        && (ui.mode==Mode::Geographic || (!ui.formal.native_session && !ui.econ_label.is_empty()));
    // Use the same moved/resized legend for map lettering and the window.
    let resource_legend=if show_resources && !logistics && atlas_sheet.is_none() && map_key.is_none()
        && !layout.hidden(Kind::Legend(ui.mode)) {
        let skin=ui.formal.skin;
        let geographic=ui.mode==Mode::Geographic;
        let title=if geographic {skin.choose("自然资源","Natural resources")} else {ui.econ_label};
        let legend=if geographic {&[][..]} else {ui.econ_legend};
        let width=legend.iter().fold(skin.width(title,0)+25., |width, (label,_)| {
            width.max(skin.width(label,0)+46.)
        }).clamp(219.,374.);
        let extra=if ui.resource_controls {28.}else{0.};
        let height=51.+legend.len() as f32*20.+extra;
        let left=w-width-17.;
        let mut top=121_f32;
        if geographic {
            let below=below_moon(&ui,[left,top,width,height]);
            if below+height<=h-98. {top=below;}
        }
        let area=layout.bounds(Kind::Legend(ui.mode),ui.size,[left,top,width,height]);
        Some((title,legend,area))
    } else {None};
    let mut plates=Mesh::default();
    let before_places=occupied.len();
    let cities=crate::map_timing::timed("place_labels",||place_symbols(world,&ui,&mut occupied,countries,
        resource_legend.map(|(_,_,area)|area),markers,map_pin,protected,&mut marker_art,&mut marker_type,&mut map,&mut plates,&mut hits));
    if !hubs.is_empty() {
        network::draw_names(&ui,hubs,&cities,&mut occupied,&mut map,&mut marker_type);
    }
    if let Some(sheet)=atlas_sheet.filter(|_|ui.labels && ui.mode!=Mode::Military && !resource_detail
        && !ui.thematic.atlas.open && occupied.len()<before_places+16) {
        atlas::district_names(&ui,world,sheet,&occupied,&mut plates,&mut marker_type,center_admin);
    }
    if !sites.is_empty() && atlas_visible && atlas_sheet.is_none() && !resource_detail
        && !ui.thematic.atlas.open && ui.labels && ui.mode.landmarks() {
        // Industry is last and non-interactive. Do not displace a marker,
        // change its hit area, or feed these reservations back into city LOD.
        let count=occupied.len();
        occupied.extend(hits.iter().map(|hit|hit.area));
        occupied.extend_from_slice(ui.city_roofs);
        landmark_callout::sites(ui.formal.skin,[w,h],sites,&mut occupied,
            &map.vertices[..overview_end],&mut plates,&mut marker_type);
        occupied.truncate(count);
    }
    // Finish the entire base HUD, including compass lettering, before the
    // first window. Reverse hit traversal then follows the same painter order.
    if let Some(world)=ui.formal.written_world {
        ui.formal.hud.crisis_badge.set(world.player_active_crises().count());
    }
    let history_light=ui.formal.history_light();
    let marker_end=hits.len();
    let reference=crate::map_timing::timed("formal_hud",||ui.formal.draw(&mut panels,&mut hud_art,&mut hud_type,&mut clock,&mut flags,&mut instrument,&mut hits,hidden_topic));
    if ui.gameplay_visible {
        ui.formal.crisis_badge(ui.formal.hud.crisis_badge.get(),&mut panels,&mut hud_type,&mut hits);
    }
    let (base_surface, base_text) = (panels, hud_type);
    let (mut panels, mut hud_type) = (Mesh::default(), Mesh::default());
    let mut finish_window = |surface: &mut Mesh, text: &mut Mesh, controls:&mut Vec<Hit>| {
        if !surface.indices.is_empty() || !text.indices.is_empty() {
            windows.capture(vec![(std::mem::take(surface), Ink::Solid), (std::mem::take(text), Ink::HudText)],controls);
        }
    };
    let skin=ui.formal.skin;
    let theme=crate::skin1900::palette();
    if let Some((i,topic,[x,y,width,height]))=card {
        let object=Object::Place(i);
        let transport=ui.formal.written_world.and_then(|host|
            (host.player_alive() && host.can_book_transport_to(&world.places[i].id)).then_some(i));
        let has_debug=ui.formal.debug.is_some();
        let extra_row=if topic.is_some() {32.} else {0.};
        hits.push(Hit{area:[x,y,width,height],action:Action::Floating(Kind::Selection)});
        panel(&mut panels,x,y,width,height);
        let p=&world.places[i];
        let label=place_category(p,ui.date,skin);
        let desc=format!("{:.4} / {:.4}",p.coordinates[0],p.coordinates[1]);
        skin.text(&mut hud_type,label,0,[x+15.,y+9.],230.,theme.gold);
        crate::formal_ui::close_button(&mut panels, &mut hits, [x + width - 15., y + 8.], Action::Close);
        skin.text(&mut hud_type,object_name(world,skin,object),1,[x+15.,y+35.],270.,theme.ivory);
        let context=if ui.mode==Mode::Political {ui.admin} else {&desc};
        skin.text(&mut hud_type,context,0,[x+15.,y+68.],270.,theme.muted);
        if has_debug { skin.text(&mut hud_type,skin.choose("地图记录已选中", "Map record selected"),0,[x+15.,y+151.+extra_row],270.,theme.muted); }
        if let Some(mode)=topic {
            let label=match mode {
                Mode::Economic=>skin.choose("在经济地图显示","Show in economic map"),
                Mode::Military=>skin.choose("在军事地图显示","Show in military map"),
                Mode::Geographic=>skin.choose("在地理地图显示","Show in geographic map"),
                Mode::Political=>skin.choose("在政治地图显示","Show in political map"),
            };
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,y+139.,267.,26.],label,Some(Action::Mode(mode)),false);
        }
        let focus=skin.choose("定位地点","Focus");
        if let Some(i) = transport {
            let actions=[
                (focus,Action::Locate),
                (skin.choose("完整资料","Details"),Action::Details),
                (skin.choose("运往此处","Ship here"),Action::Hud(crate::formal_ui::Command::Transport("city",i))),
            ];
            // Keep both gaps and the outer margins. Share spare width after
            // reserving the nine-pixel text inset at each end of a button.
            let widths=actions.map(|(label,_)|skin.width(label,0).ceil()+18.);
            let span=width-15.-18.-2.*6.;
            let total=widths.iter().sum::<f32>();
            let mut left=x+15.;
            for ((label,action),need) in actions.into_iter().zip(widths) {
                let w=if total<=span {need+(span-total)/3.} else {need*span/total};
                let area=[left,y+103.,w,28.];
                ui.formal.row(&mut panels,&mut hud_type,&mut hits,area,if w>=need {label} else {""},Some(action),false);
                if w<need {skin.tab_label(&mut hud_type,label,area,theme.ivory);}
                left+=w+6.;
            }
        } else {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,y+103.,123.,28.],focus,Some(Action::Locate),false);
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+147.,y+103.,135.,28.],skin.choose("完整资料","Full record"),Some(Action::Details),false);
        }
    }
    finish_window(&mut panels,&mut hud_type,&mut hits);
    if ui.details {
        if let Some(Object::Place(i))=ui.selected {
            let object=Object::Place(i);
            let [x,y,width,height]=detail_bounds;
            hits.push(Hit{area:detail_bounds,action:Action::Floating(Kind::PlaceDetails)});
            panel(&mut panels,x,y,width,height);
            let title=object_name(world,skin,object);
            skin.text(&mut hud_type,title,1,[x+22.,y+16.],width-79.,theme.ivory);
            crate::formal_ui::close_button(&mut panels, &mut hits, [x + width - 15., y + 8.], Action::Details);
            let p=&world.places[i];
            let mut lines=vec![place_category(p,ui.date,skin).to_owned()];
            if let Some(alias)=[p.name.as_str(),p.name_zh.as_str()].into_iter()
                .find(|name|!name.is_empty() && *name!=title && *name!=p.id.as_str()) {
                lines[0].push_str(&format!("  ·  {alias}"));
            }
            let area=ui.formal.written_world.and_then(|host|host.atlas_place_district(&p.id,p.coordinates))
                .and_then(|id|world.fixed_admin_index(id)).and_then(|i|world.admin.get(i));
            if let Some(admin)=area {
                let country=world.admin_parent(admin).map(|c|format!("{} · ",skin.country_name(c))).unwrap_or_default();
                lines.push(format!("{}   {country}{}",skin.choose("开局所在地","Opening location"),skin.division_name(admin)));
            }
            lines.push(format!("{}  {:.6}°    {}  {:.6}°",skin.choose("经度","Longitude"),p.coordinates[0],
                skin.choose("纬度","Latitude"),p.coordinates[1]));
            let period=match (p.from_date.as_str(),p.to_date.as_str()) {
                ("","")=>None,
                (a,"")=>Some(format!("{} {a}",skin.choose("地图收录自","Mapped from"))),
                ("",b)=>Some(format!("{} {b}",skin.choose("地图收录至该日之前","Mapped before"))),
                (a,b)=>Some(format!("{}  {a} — {b} {}",skin.choose("地图收录期","Mapped"),skin.choose("前","(exclusive)"))),
            };
            if let Some(period)=period {lines.push(period);}
            crate::skin1900::rule(&mut panels,x+18.,y+51.,width-36.);
            if opening_stations.is_empty() {
                let shipping=ui.formal.written_world.is_some_and(|host|host.player_alive() && host.can_book_transport_to(&p.id));
                let span=width-44.;
                let button=if shipping {(span-8.)*0.5} else {span};
                ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+22.,y+192.,button,31.],
                    skin.choose("定位地点","Focus"),Some(Action::Locate),false);
                if shipping {
                    ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+30.+button,y+192.,button,31.],
                        skin.choose("运往此处","Ship here"),Some(Action::Hud(crate::formal_ui::Command::Transport("city",i))),false);
                }
            }
            let pitch=if opening_stations.is_empty() {28.} else {26.};
            for (i,line) in lines.iter().enumerate(){
                let scale=((width-44.)/skin.width(line,0).max(1.)).min(1.);
                skin.text_scaled(&mut hud_type,line,0,[x+22.,y+63.+i as f32*pitch,width-44.],
                    if i==0 {theme.gold} else {theme.ivory},scale,false);
            }
            if !opening_stations.is_empty() {
                // Read-only opening records, separate from the map coverage dates.
                let span=width-44.;
                let divider=y+67.+lines.len() as f32*pitch;
                panels.rect(x+22.,divider,span,1.,theme.line);
                let header=skin.choose("团本部驻地 · 开局记录","Regimental central station · Opening record");
                let date="1900-01-01";
                let date_w=skin.width(date,0)+2.;
                let title_w=span-date_w-12.;
                let scale=((title_w-1.)/skin.width(header,0).max(1.)).min(1.);
                skin.text_scaled(&mut hud_type,header,0,[x+22.,divider+8.,title_w],theme.gold,scale,false);
                skin.text(&mut hud_type,date,0,[x+width-22.-date_w,divider+8.],date_w,theme.ivory);
                let top=divider+35.;
                let step=((y+height-14.-top)/opening_stations.len() as f32).min(56.);
                for (j,station) in opening_stations.iter().enumerate() {
                    let row=top+j as f32*step;
                    let name=skin.choose(&station.name_zh,&station.name);
                    let source=format!("{}  {}",skin.choose("来源","Source"),station.source);
                    let name_scale=((span-1.)/skin.width(name,1).max(1.)).min(step/54.).min(1.);
                    let source_scale=((span-1.)/skin.width(&source,0).max(1.)).min(step/48.).min(1.);
                    skin.text_scaled(&mut hud_type,name,1,[x+22.,row,span],theme.ivory,name_scale,false);
                    skin.text_scaled(&mut hud_type,&source,0,[x+22.,row+step*0.49,span],theme.muted,source_scale,false);
                }
            }
        }
    }
    finish_window(&mut panels,&mut hud_type,&mut hits);
    if let Some(query)=ui.search {
        let [x,y,width,_]=search_area;
        hits.push(Hit{area:search_area,action:Action::Floating(Kind::Search)});
        crate::skin1900::panel(&mut panels,search_area);
        skin.text(&mut hud_type,skin.choose("搜索地点、国家、专题或经纬度","Search places, countries, layers or coordinates"),0,[x+15.,y+9.],420.,theme.gold);
        panels.rect(x+13.,y+31.,width-26.,32.,theme.shade);
        crate::skin1900::rule(&mut panels,x+13.,y+63.,width-26.);
        let input=skin.search_input(query,width-40.);
        skin.text_raw(&mut hud_type,&input,1,[x+19.,y+33.],width-40.,theme.ivory);
        if missed {
            skin.tab_label(&mut hud_type,ui.formal.feedback,[x+15.,y+71.,420.,27.],theme.muted);
        }
        for (i,&result) in ui.search_results.iter().enumerate() {
            let (label,action)=match result {
                SearchHit::Place(o)=>(format!("{} · {}",skin.choose("地点","Place"),object_name(world,skin,o)), Action::Select(o)),
                SearchHit::Topic(entry)=>(format!("{} · {}",skin.choose("专题","Layer"),entry.title(skin.english())),Action::Catalog(entry)),
            };
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,y+71.+i as f32*30.,420.,27.],
                &label,Some(action),i==0);
        }
    }
    finish_window(&mut panels,&mut hud_type,&mut hits);
    let mut debug_right=145.;
    if let Some(sheet)=atlas_sheet.filter(|_|!layout.hidden(Kind::Legend(ui.mode))) {
        let [_,y,_,height]=atlas::legend_rect(&ui,sheet);
        debug_right=y+height+10.;
        atlas::legend(&ui,world,sheet,&mut panels,&mut hud_type,&mut hits);
    } else if let Some(key)=map_key {
        debug_right=key.area[1]+key.area[3]+10.;
        key.draw(&ui,&mut panels,&mut hud_type,&mut hits);
    } else if logistics {
        if resource_detail {
            crate::resource_map::draw_panel(ui.resources,world,&ui.formal,ui.size,ui.year,&mut panels,&mut hud_type,&mut hits);
        } else if !layout.hidden(Kind::LogisticsLegend) {
            if network_active {
                network::draw(&ui,&mut panels,&mut hud_type,&mut hits);
            } else {
                ui.logistics.legend(&ui.formal,ui.econ_label,ui.econ_legend,&mut panels,&mut hud_type,&mut hits);
            }
        }
        finish_window(&mut panels,&mut hud_type,&mut hits);
        if !layout.hidden(Kind::Logistics) {
            ui.logistics_ui.draw(&ui.formal,ui.logistics,resource_detail,&mut panels,&mut hud_type,&mut hits);
            let [_,y,_,height]=ui.logistics_ui.panel_bounds(ui.formal.hud,ui.size);
            debug_right=y+height+6.;
        }
    } else if show_resources {
        if let Some((title,legend,area @ [x,top,width,height]))=resource_legend {
        let lines=legend.len();
        hits.push(Hit{area,action:Action::Floating(Kind::Legend(ui.mode))});
        panel(&mut panels,x,top,width,height);
        skin.text(&mut hud_type,title,0,[x+12.,top+9.],width-24.,theme.ivory);
        for (i,(value,color)) in legend.iter().enumerate() {
            let y=top+37.+i as f32*20.;
            panels.rect(x+12.,y+6.,13.,10.,*color);
            skin.text(&mut hud_type,value,0,[x+34.,y],width-46.,theme.muted);
        }
        if ui.resource_controls {
            let resources=ui.resources;
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+12.,top+45.+lines as f32*20.,width-24.,25.],
                skin.choose("资源分布","Resources"),Some(Action::Resources(crate::resource_map::Command::Toggle)),resources.open);
        }
        debug_right=top+height+10.;
        }
        if resource_detail {
            finish_window(&mut panels,&mut hud_type,&mut hits);
            crate::resource_map::draw_panel(ui.resources,world,&ui.formal,ui.size,ui.year,&mut panels,&mut hud_type,&mut hits);
        }
    }
    if atlas_visible && ui.thematic.atlas.open {
        finish_window(&mut panels,&mut hud_type,&mut hits);
        atlas::selector(&ui,&mut panels,&mut hud_type,&mut hits);
        finish_window(&mut panels,&mut hud_type,&mut hits);
    }
    if ui.formal.hud.market_map && ui.formal.hud.menu==crate::formal_ui::Menu::None {
        if let Some(market)=ui.formal.session.and_then(|s|s.market.as_ref()) {
            finish_window(&mut panels,&mut hud_type,&mut hits);
            use crate::formal_ui::Command::Market;
            let [left,top,width,height]=market_area;
            let empty=market.sites.is_empty();
            hits.push(Hit{area:market_area,action:Action::Floating(Kind::MarketMap)});
            panel(&mut panels,left,top,width,height);
            crate::formal_ui::back_button(&mut panels,&mut hits,[left+10.,top+8.,38.,27.],Action::Hud(Market("market_back",0)));
            skin.text(&mut hud_type,&format!("{} · 点击交易地点",market.good_label),1,[left+57.,top+9.],321.,theme.ivory);
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[left+388.,top+8.,106.,27.],"搜索地点",
                Some(Action::Hud(Market("search_locations",0))),false);
            let mut market_hits=Vec::new();
            for (index,[x,y],area) in market_points {
                let site=&market.sites[index];
                map.shape(&[[x,y-9.],[x+9.,y],[x,y+9.],[x-9.,y]],[28,44,40,255]);
                let ink=if site.ask.is_some(){[242,206,115,255]}else{[126,214,183,255]};
                map.shape(&[[x,y-6.],[x+6.,y],[x,y+6.],[x-6.,y]],ink);
                let span=skin.width(&site.name,0).min(148.);
                let label=[x+12.,y-9.,span+4.,20.];
                if x+span+16.<w && !occupied.iter().any(|old|intersects(label,*old)) {
                    occupied.push(label);
                    plates.rect(label[0],label[1],label[2],label[3],theme.shade);
                    skin.text(&mut marker_type,&site.name,0,[label[0]+2.,label[1]],span,theme.ivory);
                    market_hits.push(Hit{area:label,action:Action::Hud(Market("location",index))});
                }
                market_hits.push(Hit{area,action:Action::Hud(Market("location",index))});
            }
            hits.splice(marker_end..marker_end,market_hits);
            if empty {
                skin.text(&mut hud_type,"暂无已知交易地点",0,[left+12.,top+39.],260.,theme.muted);
            }
        }
    }
    finish_window(&mut panels,&mut hud_type,&mut hits);
    if let Some(detail)=ui.transport_detail {
        hits.push(Hit{area:detail.floating_rect(ui.formal.hud,ui.size),action:Action::Floating(Kind::Transport)});
        ui.formal.transport_detail(detail,&mut panels,&mut hud_type,&mut hits);
        finish_window(&mut panels,&mut hud_type,&mut hits);
    }
    if !ui.formal.hud.messages && ui.country.is_none() && ui.search.is_none() && !ui.details && ui.transport_detail.is_none() {
        let left=match ui.selected{Some(Object::Polity(_))=>359.,Some(_)=>293.,None=>145.};
        ui.formal.diagnostics(&mut panels,&mut hud_type,&mut hits,left,debug_right,&mut finish_window);
    }
    finish_window(&mut panels,&mut hud_type,&mut hits);
    let mut layers = Vec::with_capacity(16);
    layers.extend([(map,map_ink),(instrument,Ink::Instrument),(history_light,Ink::HistoryLight),
        (marker_art,Ink::HudArt),(plates,Ink::Solid),(labels_mesh,Ink::CountryText),(marker_type,Ink::HudText),
        (base_surface,Ink::Solid),(flags,Ink::Flag),(ui.formal.clock_gears(),Ink::ClockGears),
        (hud_art,if ui.formal.hud.mechanical.hidden {Ink::HudArt}else{Ink::HudArtGlass}),(clock,Ink::Solid),(base_text,Ink::HudText)]);
    if ui.formal.hud.page != crate::formal_ui::Page::Map {
        let (mut surface,mut art,mut text) = (Mesh::default(),Mesh::default(),Mesh::default());
        ui.formal.draw_page(&mut surface,&mut art,&mut text,&mut hits);
        windows.capture(vec![(surface,Ink::Solid),(art,Ink::HudArt),(text,Ink::HudText)],&mut hits);
    }
    if ui.formal.country.is_some() {
        let (mut surface,mut art,mut text,mut flags) = (Mesh::default(),Mesh::default(),Mesh::default(),Mesh::default());
        ui.formal.draw_country(&mut surface,&mut art,&mut text,&mut flags,&mut hits);
        windows.capture(vec![(surface,Ink::Solid),(flags,Ink::Flag),(art,Ink::HudArt),(text,Ink::HudText)],&mut hits);
    }
    (layers,hits,reference)
}

pub fn object_name<'a>(world:&'a World,skin:&'a crate::formal_ui::Skin,object:Object)->&'a str {
    match object {
        Object::Place(i)=>{let p=&world.places[i];skin.opening_name(world, &p.id,
            if skin.english()||p.name_zh.is_empty(){&p.name}else{&p.name_zh})},
        Object::Polity(i)=>skin.country_name(&world.polities[i]),
        Object::Administration(i)=>skin.division_name(&world.admin[i]),
    }
}
