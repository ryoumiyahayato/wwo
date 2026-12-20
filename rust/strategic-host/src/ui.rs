mod city_nameplates;
pub(crate) mod country_labels;
pub(crate) mod floating;

use crate::{camera::Camera,overlay::{Atlas,Mesh},world::{Place,World}};
use std::cmp::Ordering;
use std::collections::HashSet;
use crate::{map_facilities::{self, Facility, PlaceFilter}, map_markers};
#[derive(Clone,Copy)]
pub enum Ink { HudArtGlass, ClockGears, Solid, Text, CountryText, Flag, HudArt, HudText, Instrument, MenuArt, PrologueArt, ProloguePaper, OpeningCloud, Loading, HistoryLight }

const LIGHT:[u8;4]=[241,230,206,255];
const SUBTLE:[u8;4]=[199,191,168,255];
const GOLD:[u8;4]=[183,151,95,255];
const PANEL:[u8;4]=[15,25,34,245];
const LINE:[u8;4]=[92,94,84,230];

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Mode { Geographic, Political, Economic, Military }
impl Mode {
    pub fn index(self)->u8 {self as u8}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Object {Place(usize),Polity(usize),Administration(usize)}
#[derive(Clone,Copy)]
pub enum CountryView {Summary,Record,Directory(usize),Region {page:usize,index:usize}}
#[derive(Clone,Copy)]
pub struct CountryPanel {pub polity:usize,pub view:CountryView}
impl CountryPanel {
    pub fn rect(self,[width,height]:[u32;2])->[f32;4] {
        if matches!(self.view,CountryView::Summary) {return [12.,83.,300.,222.];}
        let w=(width as f32-44.).min(550.);
        let h:f32=match self.view {CountryView::Directory(_)=>392.,_=>311.};
        [(width as f32-w)*0.5,103.,w,h.min(height as f32-115.)]
    }
    pub fn rows(self,size:[u32;2])->usize {
        ((self.rect(size)[3]-116.)/29.).floor().max(1.) as usize
    }
}
#[derive(Clone,Copy)]
pub enum CountryAction {Close,Back,Record,Directory,Page(i32),Region(usize),Boundary(usize)}
#[derive(Clone,Copy)]
pub enum Action {
    Mode(Mode),Home,Back,Search,Close,Details,Locate,Select(Object),Country(CountryAction),DeskSurface,
    PlaceFilter(Mode,PlaceFilter),
    Hud(crate::formal_ui::Command),
    Resources(crate::resource_map::Command),
    Thematic(crate::thematic_map::Command),
}
#[derive(Clone,Copy)]
pub struct Hit {pub area:[f32;4],pub action:Action}
struct Label<'a> {
    object: Object,
    xy: [f32; 2],
    name: &'a str,
    rank: u32,
    territory: Option<&'a crate::world::country_label::LabelTerritory>,
}
pub struct Ui<'a> {
    pub mode:Mode,
    pub date:&'a str,
    pub camera:&'a Camera,
    pub size:[u32;2],
    pub selected:Option<Object>,
    pub gameplay_visible:bool,
    pub admin:&'a str,
    pub map_name_visible:&'a dyn Fn(Object)->bool,
    pub details:bool,
    pub country:Option<CountryPanel>,
    pub search:Option<&'a str>,
    pub search_results:&'a [Object],
    pub econ_label:&'a str,
    pub econ_legend:&'a [(String,[u8;4])],
    pub resources: Option<&'a crate::resource_map::State>,
    pub thematic: Option<&'a crate::thematic_map::State>,
    pub thematic_hover: Option<crate::administrative::AdminId>,
    pub year: i32,
    pub labels:bool,
    pub transport_detail:Option<&'a crate::transport_ui::Detail>,
    pub formal:crate::formal_ui::Display<'a>,
}

/// Navigation names use the current UI locale; documents retain their own literacy gate.
pub(crate) fn readable_map_name<'a>(world:&'a World,skin:&'a crate::formal_ui::Skin,
    visible:bool,object:Object)->Option<&'a str> {
    visible.then(||object_name(world,skin,object))
}

pub fn active(date:&str,from:&str,to:&str)->bool {(from.is_empty() || date>=from) && (to.is_empty() || date<to)}
fn labels<'a>(world:&'a World,ui:&Ui<'a>,projection:&crate::camera::PointProjection)->Vec<Label<'a>> {
    let mut list=Vec::new();
    let threshold=ui.camera.mpp;
    if ui.mode==Mode::Political && World::active_politics(ui.date) && threshold>=crate::flag_territory::FLAG_START_MPP {
        for (i,p) in world.polities.iter().enumerate() {
            if !p.active(ui.date) {continue;}
            let territory = world.country_labels.get(i).and_then(Option::as_ref);
            if p.rank>2 && threshold>=1250. {continue;}
            let anchor = territory.map_or_else(|| crate::camera::frame(p.coordinates)[2], |shape| shape.anchor);
            if let Some(xy)=projection.project(anchor) {
                list.push(Label{object:Object::Polity(i),xy:xy.map(|v|v as f32),name:ui.formal.skin.country_name(p),rank:p.rank+1,territory});
            }
        }
    }
    list.sort_by(|a,b| {
        if a.object==b.object {return Ordering::Equal;}
        if Some(a.object)==ui.selected {return Ordering::Less;}
        if Some(b.object)==ui.selected {return Ordering::Greater;}
        a.rank.cmp(&b.rank).then(a.name.cmp(b.name))
    });
    list
}
fn panel(m:&mut Mesh,x:f32,y:f32,w:f32,h:f32) {
    m.rect(x,y,w,h,PANEL);m.rect(x,y,w,1.,GOLD);m.rect(x,y+h-1.,w,1.,LINE);
}
fn intersects([x,y,w,h]:[f32;4],[a,b,c,d]:[f32;4])->bool{x<a+c && x+w>a && y<b+d && y+h>b}

fn place_visible(ui:&Ui<'_>,place:&Place,kind:&str,facility:Option<Facility>)->bool {
    let filter=ui.formal.hud.place_filter(ui.mode);
    if filter!=PlaceFilter::Overview {
        return filter.visible(place,kind,facility);
    }
    match ui.mode {
        Mode::Geographic=>true,
        Mode::Political=>matches!(facility, Some(Facility::Industrial|Facility::Mining)) || kind=="port" || facility.is_none_or(|facility|facility.mode()==Mode::Political)
            && !PlaceFilter::Military.visible(place,kind,facility)
            && !PlaceFilter::Transport.visible(place,kind,facility),
        Mode::Economic=>matches!(kind,"capital"|"city"|"town"|"station"|"bridge"|"port")
            || PlaceFilter::Economy.visible(place,kind,facility) || PlaceFilter::Aviation.visible(place,kind,facility),
        Mode::Military=>PlaceFilter::Military.visible(place,kind,facility) ||
            matches!(kind,"capital"|"admin_primary"|"admin_secondary"|"city"|"bridge"|"station"|"port"),
    }
}

fn fade_new(mesh:&mut Mesh,first:usize,alpha:f32) {
    if alpha<1. {
        for vertex in &mut mesh.vertices[first..] {
            vertex.color=city_nameplates::fade(vertex.color,alpha);
        }
    }
}

fn place_symbols(world:&World,ui:&Ui<'_>,occupied:&mut Vec<[f32;4]>,previous:&mut HashSet<usize>,
    art:&mut Mesh,text:&mut Mesh,map:&mut Mesh,hits:&mut Vec<Hit>)
{
    use crate::formal_ui::{Command, IVORY};
    use city_nameplates::{Plate, Tier, WorldCity};
    let [w,h]=ui.size.map(|n|n as f32);
    let skin=ui.formal.skin;
    let regional=ui.camera.level!=crate::camera::Level::World;
    let overview=ui.mode==Mode::Political && !ui.formal.population_debug
        && ui.formal.hud.place_filter(ui.mode)==PlaceFilter::Overview;
    let overview_mpp=crate::camera::Camera::overview(ui.size);
    let player=ui.formal.session.map(|s|s.coordinates.as_slice()).and_then(|point| {
        let [lon,lat]=point else {return None;};
        ui.camera.project([*lon,*lat],ui.size).map(|p|p.map(|n|n as f32))
    });
    if !regional && overview && ui.labels {
        if let Some([x,y])=player {occupied.push([x-12.,y-29.,24.,31.]);}
    }
    let mut candidates=Vec::new();
    for (index,place) in world.places.iter().enumerate() {
        let kind=map_facilities::symbol(&place.symbol);
        let facility=Facility::at(place, ui.date);
        if !regional && kind=="settlement" && facility.is_none() {continue;}
        let urban=city_nameplates::urban(kind);
        // Unmarked settlements can still have regional names.
        let name_only=regional && urban && !place.reference && facility.is_none() && !place.display_symbol;
        let filter_kind=if kind=="settlement" && facility.is_none() {"town"} else {kind};
        let ordinary_marker=ui.labels && (place.display_symbol || name_only) && place_visible(ui,place,filter_kind,facility);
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
        if no_icon && !(ui.map_name_visible)(Object::Place(index)) {continue;}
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
    for (i,place,kind,[x,y,px,_],chosen,_,_,facility,tier,opacity) in candidates {
        if placed.len()>=(if regional {160} else {24}) {break;}
        if (!chosen || ui.search.is_some()) && occupied.iter().any(|&old|intersects([x-2.,y-2.,px+4.,px+4.],old)) {continue;}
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
            let alpha=if overview || tier==Some(Tier::Town) && !ui.formal.population_debug {opacity} else {1.};
            skin.tinted_sprite(art,&asset,[x-1.25,y-1.25,px+2.5,px+2.5],city_nameplates::fade([25,38,36,217],alpha));
            let color=if place.selectable {[255;4]} else {[184,184,184,153]};
            skin.tinted_sprite(art,&asset,[x,y,px,px],city_nameplates::fade(color,alpha));
        }
        if overview {fade_new(map,first,opacity);}
        if chosen {map.line([x+px/2.-4.,y+px+2.],[x+px/2.+4.,y+px+2.],1.5,GOLD);}
        if place.selectable {hits.push(Hit{area:pick,action:Action::Select(Object::Place(i))});}
        previous.insert(i);
        placed.push((i,place,[x,y,px,px],chosen,tier,opacity));
    }
    if regional && ui.labels {
        if let Some([x,y])=player {occupied.push([x-12.,y-29.,24.,31.]);}
    }
    placed.sort_by_key(|&(_,_,_,chosen,tier,_)|std::cmp::Reverse((chosen,tier)));
    for (i,place,anchor,chosen,tier,opacity) in placed {
        if opacity<=0. {continue;}
        // Keep world symbols through the region transition. The larger
        // regional captions still yield space until their normal zoom.
        let opacity=if regional && overview && tier==Some(Tier::Capital) && !chosen {
            let far=crate::camera::smooth(1025.,1250.,ui.camera.mpp) as f32;
            if far>0. {
                let [x,y,w,h]=anchor;
                city_nameplates::capital_star(map,[x+w*0.5,y+h*0.5],city_nameplates::fade(GOLD,opacity*far));
            }
            opacity*(1.-far)
        } else if regional && overview && !chosen && place.city_population.is_some() {
            let end=if tier==Some(Tier::Hub) {1250.} else {625.};
            opacity.min((1.-crate::camera::smooth(end*0.82,end,ui.camera.mpp)) as f32)
        } else {opacity};
        if city_nameplates::fade([255;4],opacity)[3]==0 {continue;}
        let object=Object::Place(i);
        let name=readable_map_name(world,skin,(ui.map_name_visible)(object),object);
        if let (Some(tier), Some(name))=(tier,name) {
            let plate=Plate {tier,opacity,anchor,chosen};
            if let Some(area)=plate.draw(skin,name,[w,h],occupied,map,text) {
                occupied.push(area);
                if place.selectable {hits.push(Hit{area,action:Action::Select(object)});}
            }
            continue;
        }
        let [x,y,px,_]=anchor;
        if px==0. {continue;}
        let [x,y]=[x+px+4.,y+px*0.5-7.];
        let width=name.map_or(36., |name|skin.width(name,0));
        let area=[x-2.,y-2.,width+4.,19.];
        if x+width>w||((!chosen || ui.search.is_some()) && occupied.iter().any(|&old|intersects(area,old))) {continue;}
        occupied.push(area);
        let first=map.vertices.len();
        let Some(name)=name else {
            ui.formal.ink_block(map,[x,y+6.,width,9.]);
            if overview {fade_new(map,first,opacity);}
            continue;
        };
        for [dx,dy] in [[-1.,0.],[1.,0.],[0.,-1.],[0.,1.]] {
            skin.text(text,name,0,[x+dx,y+dy],width+1.,city_nameplates::fade([41,48,43,230],if overview {opacity} else {1.}));
        }
        skin.text(text,name,0,[x,y],width+1.,city_nameplates::fade(IVORY,if overview {opacity} else {1.}));
        if place.selectable {
            hits.push(Hit { area, action: Action::Select(Object::Place(i)) });
        }
    }
    if let Some([x,y])=player {
            if x>=0.&&x<w&&y>=0.&&y<h {
                let cy=y-17.;
                let blue=[67,143,227,255];
                let white=[255;4];
                map.shape(&[[x,y],[x-8.,cy+4.],[x+8.,cy+4.]],white);
                map.shape(&[[x,y-3.],[x-6.,cy+3.],[x+6.,cy+3.]],blue);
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
                hits.push(Hit{area:[x-12.,cy-12.,24.,31.],action:Action::Hud(Command::PlayerMarker)});
            }
    }
}

pub(crate) fn place_card(selected:Option<Object>,map_page:bool)->Option<usize> {
    match selected {Some(Object::Place(i)) if map_page => Some(i), _ => None}
}

fn card_topic(world:&World,i:usize,mode:Mode,date:&str)->Option<Mode> {
            let place=&world.places[i];
            let facility=Facility::at(place,date);
            if PlaceFilter::Military.visible(place,&place.symbol,facility) {
                Some(Mode::Military)
            } else { facility.map(Facility::mode).or(match map_facilities::symbol(&place.symbol) {
                "historic_site"|"castle"|"fort"|"monument"|"religious"|"eiffel"|"clock_tower"|"pyramids"=>Some(Mode::Geographic),
                "station"|"bridge"|"port"=>Some(Mode::Economic),
                _=>None,
            }) }.filter(|candidate| *candidate!=mode)
}

pub(crate) fn card_bounds(hud:&crate::formal_ui::Hud,size:[u32;2],debug:bool,topic:Option<Mode>)->[f32;4] {
    let height=(if debug {200.} else {148.}) + if topic.is_some(){32.}else{0.};
    hud.floating.bounds(floating::Kind::Selection,size,[17.,73.,300.,height])
}

pub(crate) fn map_card_bounds(world:&World,i:usize,mode:Mode,date:&str,hud:&crate::formal_ui::Hud,size:[u32;2],debug:bool)->[f32;4] {
    card_bounds(hud,size,debug,card_topic(world,i,mode,date))
}

pub(crate) fn place_detail_bounds(hud:&crate::formal_ui::Hud,size:[u32;2],stations:usize)->[f32;4] {
    let height=294. + 56.*stations.saturating_sub(1) as f32;
    hud.floating.bounds(floating::Kind::PlaceDetails,size,[size[0] as f32*0.5-252.,105.,504.,height])
}

pub type Layers = [(Mesh,Ink);13];

pub fn compose(world:&World,_:&Atlas,ui:Ui<'_>,markers:&mut HashSet<usize>)->(Layers,Vec<Hit>) {
    let [w,h]=ui.size.map(|x|x as f32);
    let mut map=Mesh::default();let mut labels_mesh=Mesh::default();
    let mut panels=Mesh::default();let text=Mesh::default();let mut flags=Mesh::default();
    let mut hud_art=Mesh::default();let mut hud_type=Mesh::default();let mut instrument=Mesh::default();let mut clock=Mesh::default();
    let mut marker_art=Mesh::default();
    let mut marker_type=Mesh::default();
    let mut hits=Vec::new();
    if ui.formal.hud.menu.modal() {
        ui.formal.draw(&mut panels,&mut hud_art,&mut hud_type,&mut clock,&mut flags,&mut instrument,&mut hits);
        return ([(map,Ink::Solid),(instrument,Ink::Instrument),(Mesh::default(),Ink::HistoryLight),
            (marker_art,Ink::HudArt),(labels_mesh,Ink::CountryText),(marker_type,Ink::HudText),(panels,Ink::Solid),(text,Ink::Text),(flags,Ink::Flag),(ui.formal.clock_gears(),Ink::ClockGears),(hud_art,if ui.formal.hud.mechanical.hidden {Ink::HudArt}else{Ink::HudArtGlass}),(clock,Ink::Solid),(hud_type,Ink::HudText)],hits);
    }
    let mut occupied=vec![[0.,0.,w,55.],[0.,h-51.,w,51.]];
    let search_bounds=ui.search.map(|_|[w/2.-226.,61.,452.,78.+ui.search_results.len() as f32*30.]);
    if let Some([x,y,width,height])=search_bounds {
        // Keep the marker's expanded hit area out of the search input too.
        occupied.push([x-2.,y-2.,width+4.,height+4.]);
    }
    if ui.formal.population_debug {occupied.push(crate::pop_debug_ui::bounds(ui.size));}
    let card=place_card(ui.selected,ui.formal.hud.page==crate::formal_ui::Page::Map);
    let card=card.map(|object| {
        let topic=card_topic(world,object,ui.mode,ui.date);
        (object,topic,card_bounds(ui.formal.hud,ui.size,ui.formal.debug.is_some(),topic))
    });
    if let Some((_,_,rect))=card {occupied.push(rect);}
    if ui.gameplay_visible && ui.formal.hud.desk.drawer!=crate::formal_ui::gameplay::Drawer::Closed {occupied.push(ui.formal.hud.drawer_bounds(ui.size));}
    if let Some(rect)=ui.formal.page_rect(){occupied.push(rect);}
    if let Some(thematic)=ui.thematic {
        occupied.extend(thematic.interaction_bounds(ui.size,ui.mode));
        thematic.draw_layer(&ui.formal,&mut occupied,&mut map,&mut marker_type);
    }
    if let Some(resources)=ui.resources.filter(|resources| resources.open) {
        occupied.push(crate::resource_map::bounds(ui.size));
        crate::resource_map::draw_layer(resources,&ui.formal,ui.year,&mut map,&mut marker_type,&mut hits);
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
    let readable=ui.formal.can_read_world();
    let projection = ui.camera.point_projection(ui.size);
    for label in labels(world,&ui,&projection).into_iter().filter(|_|ui.labels) {
        if occupied.len()>95 {break;}
        let readable=(ui.map_name_visible)(label.object);
        let [x,y]=label.xy;
        if x<8. || x>w-8. || y<55. || y>h-51. {continue;}
        let selected=Some(label.object)==ui.selected;
        let m=ui.camera.mpp;
        let alpha=(crate::camera::smooth(312.5,375.,m)
            * if label.rank>3 {1.-crate::camera::smooth(1025.,1250.,m)} else {1.}) as f32;
        if readable {
            let Some(mut layout) = country_labels::layout(ui.formal.skin, label.name, label.xy, label.territory, &projection) else {continue;};
            if ui.formal.hud.place_filter(ui.mode)==PlaceFilter::Overview {
                if let Object::Polity(i)=label.object {
                    let polity=&world.polities[i];
                    if !polity.display_only && !polity.capital.is_empty() {
                        if let Some(point)=ui.camera.project(polity.capital_coordinates,ui.size) {
                            // Allow for the sprite outline and the difference
                            // between the polity and place coordinates.
                            layout.clear_capital(point.map(|v|v as f32),map_markers::PLACE_SIZE*0.5+5.);
                        }
                    }
                }
            }
            let area = layout.area;
            if area[0]<4. || area[0]+area[2]>w-3. || area[1]<0. || area[1]+area[3]>h
                || occupied.iter().any(|old|intersects(area,*old)) {continue;}
            let start=(labels_mesh.vertices.len(),marker_type.vertices.len());
            layout.draw(&mut labels_mesh, &mut marker_type, selected);
            fade_new(&mut labels_mesh,start.0,alpha);
            fade_new(&mut marker_type,start.1,alpha);
            occupied.push(area);
            hits.push(Hit{area,action:Action::Select(label.object)});
            continue;
        }
        let length=42.;
        let pad=-length*0.5;
        let area=[x+pad-4.,y-10.,length+10.,22.];
        if area[0]<4. || area[0]+area[2]>w-3.
            || occupied.iter().any(|old|intersects(area,*old)) {continue;}
        occupied.push(area);
        let first=map.vertices.len();
        ui.formal.ink_block(&mut map,[x+pad,y-3.,length,10.]);
        fade_new(&mut map,first,alpha);
        hits.push(Hit{area,action:Action::Select(label.object)});
    }
    place_symbols(world,&ui,&mut occupied,markers,&mut marker_art,&mut marker_type,&mut map,&mut hits);
    let skin=ui.formal.skin;
    if let Some((i,topic,[x,y,width,height]))=card {
        let object=Object::Place(i);
        let transport=ui.formal.written_world.and_then(|host|
            (host.player_alive() && host.can_book_transport_to(&world.places[i].id)).then_some(i));
        let has_debug=ui.formal.debug.is_some();
        let extra_row=if topic.is_some() {32.} else {0.};
        panel(&mut panels,x,y,width,height);
        let p=&world.places[i];
        let label=skin.choose("地点","Place");
        let desc=format!("{:.4} / {:.4}",p.coordinates[0],p.coordinates[1]);
        skin.text(&mut hud_type,label,0,[x+15.,y+9.],230.,GOLD);
        crate::formal_ui::close_button(&mut panels, &mut hits, [x + width - 15., y + 8.], Action::Close);
        if let Some(name)=readable_map_name(world,skin,(ui.map_name_visible)(object),object) {
            skin.text(&mut hud_type,name,1,[x+15.,y+35.],270.,LIGHT);
        } else {
            ui.formal.ink_block(&mut panels,[x+15.,y+42.,123.,12.]);
        }
        if readable {
            let context=if ui.mode==Mode::Political {ui.admin} else {&desc};
            skin.text(&mut hud_type,context,0,[x+15.,y+68.],270.,SUBTLE);
        } else {
            ui.formal.ink_block(&mut panels,[x+15.,y+72.,217.,12.]);
        }
        if has_debug { skin.text(&mut hud_type,skin.choose("地图记录已选中", "Map record selected"),0,[x+15.,y+151.+extra_row],270.,SUBTLE); }
        if let Some(mode)=topic {
            let label=match mode {
                Mode::Economic=>skin.choose("在经济地图显示","Show in economic map"),
                Mode::Military=>skin.choose("在军事地图显示","Show in military map"),
                Mode::Geographic=>skin.choose("在地理地图显示","Show in geographic map"),
                Mode::Political=>skin.choose("在政治地图显示","Show in political map"),
            };
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,y+139.,267.,26.],label,Some(Action::Mode(mode)),false);
        }
        ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,y+103.,123.,28.],skin.choose("定位地点","Focus location"),Some(Action::Locate),false);
        if let Some(i) = transport {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+147.,y+103.,135.,28.],
                skin.choose("运往此处","Transport here"),
                Some(Action::Hud(crate::formal_ui::Command::Transport("city",i))),false);
        } else {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+147.,y+103.,135.,28.],skin.choose("完整资料","Full record"),Some(Action::Details),false);
        }
    }
    if ui.details {
        if let Some(Object::Place(i))=ui.selected {
            let object=Object::Place(i);
            let [x,y,width,height]=detail_bounds;
            panel(&mut panels,x,y,width,height);
            if let Some(name)=readable_map_name(world,skin,(ui.map_name_visible)(object),object) {
                skin.text(&mut hud_type,name,1,[x+22.,y+16.],420.,LIGHT);
            }
            else { ui.formal.ink_block(&mut panels,[x+22.,y+23.,174.,11.]); }
            crate::formal_ui::close_button(&mut panels, &mut hits, [x + width - 15., y + 8.], Action::Details);
            let p=&world.places[i];
            let mut lines=vec![format!("{}  {:.6}",skin.choose("经度","Longitude"),p.coordinates[0]),
                format!("{}  {:.6}",skin.choose("纬度","Latitude"),p.coordinates[1])];
            if ui.formal.debug.is_some() {
                lines.push(format!("{}  {}",skin.choose("地图标注等级","Map label rank"),p.rank));
            }
            if !opening_stations.is_empty() {
                lines.push(skin.choose("团本部驻地 · 1900-01-01", "Regimental central station · 1900-01-01").into());
                for station in opening_stations {
                    lines.push(skin.choose(&station.name_zh, &station.name).into());
                    lines.push(station.source.clone());
                }
            }
            for (i,line) in lines.iter().enumerate(){
                if readable {
                    skin.text(&mut hud_type,line,0,[x+22.,y+75.+i as f32*28.],460.,LIGHT);
                } else {
                    ui.formal.ink_block(&mut panels,[x+22.,y+81.+i as f32*28.,184.,10.]);
                }
            }
        }
    }
    if let (Some(query),Some([x,y,width,height]))=(ui.search,search_bounds) {
        panel(&mut panels,x,y,width,height);
        skin.text(&mut hud_type,skin.choose("搜索地点、国家或经纬度","Search for a place, country, or coordinates"),0,[x+15.,70.],420.,LIGHT);
        skin.text(&mut hud_type,&format!("{query}_"),1,[x+15.,94.],420.,LIGHT);
        for (i,&object) in ui.search_results.iter().enumerate() {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,132.+i as f32*30.,420.,27.],
                readable_map_name(world,skin,(ui.map_name_visible)(object),object).unwrap_or_default(),Some(Action::Select(object)),i==0);
        }
    }
    let mut debug_right=145.;
    if crate::resource_map::available(ui.mode,ui.formal.hud.page,ui.formal.hud.menu,ui.formal.hud.market_map,ui.transport_detail.is_some())
        && ui.thematic.is_none_or(|thematic|thematic.layer(ui.mode).is_none()) {
        let geographic=ui.mode==Mode::Geographic;
        let title=if geographic {skin.choose("自然资源","Natural resources")} else {ui.econ_label};
        let legend=if geographic {&[][..]} else {ui.econ_legend};
        let width=legend.iter().fold(skin.width(title,0)+25., |width, (label,_)| {
            width.max(skin.width(label,0)+46.)
        }).clamp(219.,374.);
        let x=w-width-17.;
        let lines=legend.len();
        let extra=if ui.resources.is_some(){28.}else{0.};
        panel(&mut panels,x,121.,width,51.+lines as f32*20.+extra);
        skin.text(&mut hud_type,title,0,[x+12.,130.],width-24.,LIGHT);
        for (i,(value,color)) in legend.iter().enumerate() {
            let y=158.+i as f32*20.;
            panels.rect(x+12.,y+6.,13.,10.,*color);
            skin.text(&mut hud_type,value,0,[x+34.,y],width-46.,SUBTLE);
        }
        if let Some(resources)=ui.resources {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+12.,166.+lines as f32*20.,width-24.,25.],
                skin.choose("资源分布","Resources"),Some(Action::Resources(crate::resource_map::Command::Toggle)),resources.open);
            if resources.open {
                crate::resource_map::draw_panel(resources,world,&ui.formal,ui.size,ui.year,&mut panels,&mut hud_type,&mut hits);
            }
        }
        debug_right=182.+lines as f32*20.+extra;
    }
    if let Some(thematic)=ui.thematic {
        thematic.draw_panel(&ui.formal,ui.thematic_hover,&mut panels,&mut hud_type,&mut hits);
        if ui.mode == Mode::Economic && thematic.layer(ui.mode).is_some() {debug_right=350.;}
    }
    if ui.formal.hud.market_map && ui.formal.hud.menu==crate::formal_ui::Menu::None {
        if let Some(market)=ui.formal.session.and_then(|s|s.market.as_ref()) {
            use crate::formal_ui::Command::Market;
            let left=(w-506.)/2.;
            panel(&mut panels,left,64.,506.,44.);
            skin.text(&mut hud_type,&format!("{} · 点击交易地点",market.good_label),1,[left+12.,74.],273.,LIGHT);
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[left+290.,72.,91.,27.],"搜索地点",
                Some(Action::Hud(Market("search_locations",0))),false);
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[left+389.,72.,105.,27.],"返回商品",
                Some(Action::Hud(Market("market_back",0))),false);
            let mut placed=Vec::new();
            for (index,site) in market.sites.iter().enumerate() {
                let Some([x,y])=ui.camera.project(site.point,ui.size).map(|p|p.map(|n|n as f32)) else{continue;};
                if x<16.||x>w-16.||y<113.||y>h-80. {continue;}
                let area=[x-12.,y-12.,24.,24.];
                if placed.iter().any(|old|intersects(area,*old)) {continue;}
                placed.push(area);
                map.shape(&[[x,y-9.],[x+9.,y],[x,y+9.],[x-9.,y]],[28,44,40,255]);
                let ink=if site.ask.is_some(){[242,206,115,255]}else{[126,214,183,255]};
                map.shape(&[[x,y-6.],[x+6.,y],[x,y+6.],[x-6.,y]],ink);
                let span=skin.width(&site.name,0).min(148.);
                let label=[x+12.,y-9.,span+4.,20.];
                if x+span+16.<w && !occupied.iter().any(|old|intersects(label,*old)) {
                    occupied.push(label);
                    map.rect(label[0],label[1],label[2],label[3],[27,42,39,225]);
                    skin.text(&mut marker_type,&site.name,0,[label[0]+2.,label[1]],span,LIGHT);
                    hits.push(Hit{area:label,action:Action::Hud(Market("location",index))});
                }
                hits.push(Hit{area,action:Action::Hud(Market("location",index))});
            }
            if market.sites.is_empty() {
                skin.text(&mut hud_type,"暂无已知交易地点",0,[left+12.,113.],260.,LIGHT);
            }
        }
    }
    if let Some(detail)=ui.transport_detail {
        ui.formal.transport_detail(detail,&mut panels,&mut hud_type,&mut hits);
    }
    if !ui.formal.population_debug && !ui.formal.hud.messages && ui.country.is_none() && ui.search.is_none() && !ui.details && ui.transport_detail.is_none() {
        let left=match ui.selected{Some(Object::Polity(_))=>359.,Some(_)=>293.,None=>145.};
        ui.formal.diagnostics(&mut panels,&mut hud_type,left,debug_right);
    }
    let history_light=ui.formal.history_light();
    ui.formal.draw(&mut panels,&mut hud_art,&mut hud_type,&mut clock,&mut flags,&mut instrument,&mut hits);
    ([(map,Ink::Solid),(instrument,Ink::Instrument),(history_light,Ink::HistoryLight),
      (marker_art,Ink::HudArt),(labels_mesh,Ink::CountryText),(marker_type,Ink::HudText),
      (panels,Ink::Solid),(text,Ink::Text),(flags,Ink::Flag),(ui.formal.clock_gears(),Ink::ClockGears),(hud_art,if ui.formal.hud.mechanical.hidden {Ink::HudArt}else{Ink::HudArtGlass}),(clock,Ink::Solid),(hud_type,Ink::HudText)],hits)
}

pub fn object_name<'a>(world:&'a World,skin:&'a crate::formal_ui::Skin,object:Object)->&'a str {
    match object {
        Object::Place(i)=>{let p=&world.places[i];skin.opening_name(world, &p.id,
            if skin.english()||p.name_zh.is_empty(){&p.name}else{&p.name_zh})},
        Object::Polity(i)=>skin.country_name(&world.polities[i]),
        Object::Administration(i)=>skin.division_name(&world.admin[i]),
    }
}
