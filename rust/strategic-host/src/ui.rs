use crate::{camera::Camera,overlay::{Atlas,Mesh},world::{Place,World}};
use std::cmp::Ordering;
use std::collections::HashSet;
use crate::{map_facilities::{self, Facility, PlaceFilter}, map_markers};
use wwo_character_core::Language;
use wwo_map_lab::display_names as names;
#[derive(Clone,Copy)]
pub enum Ink { HudArtGlass, ClockGears, Solid, Text, Flag, HudArt, HudText, Instrument, MenuArt, PrologueArt, ProloguePaper, OpeningCloud, Loading, HistoryLight }

pub(crate) const LIGHT:[u8;4]=[241,230,206,255];
pub(crate) const SUBTLE:[u8;4]=[199,191,168,255];
pub(crate) const GOLD:[u8;4]=[183,151,95,255];
pub(crate) const PANEL:[u8;4]=[15,25,34,245];
pub(crate) const LINE:[u8;4]=[92,94,84,230];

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
    pub fn rect(self,size:[u32;2])->[f32;4] {
        let mut area=crate::ui_layout::Layout::new(size).main;
        if matches!(self.view,CountryView::Summary) { area[3]=area[3].min(250.); }
        area
    }
    pub fn rows(self,size:[u32;2])->usize {
        ((self.rect(size)[3]-116.)/29.).floor().max(1.) as usize
    }
}
#[derive(Clone,Copy)]
pub enum CountryAction {Close,Back,Record,Directory,Page(i32),Region(usize),Boundary(usize)}
#[derive(Clone,Copy)]
pub enum Action {
    Mode(Mode),Home,Back,Search,Close,Details,Locate,Select(Object),Country(CountryAction),
    PlaceFilter(Mode,PlaceFilter),
    Hud(crate::formal_ui::Command),
    Resources(crate::resource_map::Command),
    Thematic(crate::thematic_map::Command),
}
#[derive(Clone,Copy)]
pub struct Hit {pub area:[f32;4],pub action:Action}
pub struct Label<'a> {pub object:Object,pub xy:[f32;2],pub name:&'a str,pub rank:u32}
pub struct Ui<'a> {
    pub mode:Mode,
    pub date:&'a str,
    pub camera:&'a Camera,
    pub size:[u32;2],
    pub selected:Option<Object>,
    pub admin:&'a str,
    pub selected_admin_status:Option<&'a str>,
    pub selected_admin_state:Option<&'a crate::administrative::AdminState>,
    pub selected_admin_market:&'a [String],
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

pub fn can_read_object(world: &World, written: Option<&wwo_map_lab::formal_bootstrap::InitialWorld>, object: Object) -> bool {
    written.is_none_or(|written| match object {
        Object::Place(index) => {
            let place=&world.places[index];
            written.can_read_place_record(&place.id)
                || (place.transport_reference() && written.can_read_opening_language())
        }
        Object::Polity(index) => written.can_read_polity_record(&world.polities[index].id),
        Object::Administration(i) => world.admin.get(i).is_some_and(|region| world.admin_parent(region)
            .map_or_else(|| written.can_read_opening_language(), |polity| written.can_read_polity_record(&polity.id))),
    })
}

fn admin_context<'a>(world: &'a World, skin: &'a crate::formal_ui::Skin, index: usize)
    -> (String, &'a str)
{
    let region = &world.admin[index];
    let Some(registration) = region.registration() else { return (String::new(), ""); };
    if let Some(coverage) = region.coverage {
        let (zh, en) = coverage.label();
        return (skin.choose(zh, en).to_owned(), &registration.source_title);
    }
    let name = world.admin_parent(region).map_or("", |polity| skin.country_name(polity));
    let context = registration.source_year.map_or_else(|| name.to_owned(),
        |year| format!("{name} · {year}{}", skin.choose(" 年", "")));
    (context, &registration.source_title)
}

pub fn readable_map_name<'a>(world: &'a World, skin: &'a crate::formal_ui::Skin,
    written: Option<&wwo_map_lab::formal_bootstrap::InitialWorld>, object: Object) -> Option<&'a str> {
    let fallback = object_name(world, skin, object);
    let Some(written) = written else { return Some(fallback); };
    let Object::Place(index) = object else {
        return can_read_object(world, Some(written), object).then_some(fallback);
    };
    use Language::*;
    let place = &world.places[index];
    let key=place.id.strip_prefix("place:").unwrap_or(&place.id);
    let variants: &[(Language, &str)] = match key {
        "london" => &[(English,"London"),(French,"Londres"),(German,"London"),(Russian,"Лондон"),(Japanese,"ロンドン")],
        "paris" => &[(French,"Paris"),(English,"Paris"),(German,"Paris"),(Russian,"Париж"),(Japanese,"パリ")],
        "berlin" => &[(German,"Berlin"),(French,"Berlin"),(English,"Berlin"),(Russian,"Берлин"),(Japanese,"ベルリン")],
        "moscow" => &[(Russian,"Москва"),(French,"Moscou"),(English,"Moscow"),(German,"Moskau"),(Japanese,"モスクワ")],
        _ => &[],
    };
    let variants = || variants.iter().copied().chain(
        (!place.name_zh.is_empty()).then_some((WrittenChinese, place.name_zh.as_str())));
    let opening = written.opening_language();
    variants().find(|&(language, _)| Some(language) == opening && written.can_read_language(language))
        .or_else(|| variants().find(|&(language, _)| written.can_read_language(language)))
        .map(|_| fallback)
        .or_else(|| can_read_object(world, Some(written), object).then_some(fallback))
}

pub fn active(date:&str,from:&str,to:&str)->bool {(from.is_empty() || date>=from) && (to.is_empty() || date<to)}
fn labels<'a>(world:&'a World,ui:&Ui<'a>)->Vec<Label<'a>> {
    let mut list=Vec::new();
    let threshold=ui.camera.mpp;
    if ui.mode==Mode::Political && World::active_politics(ui.date) && threshold>570. {
        for (i,p) in world.polities.iter().enumerate() {
            if p.rank>2 && threshold>6100. || !p.active(ui.date) {continue;}
            if let Some(xy)=ui.camera.project(p.coordinates,ui.size) {
                list.push(Label{object:Object::Polity(i),xy:xy.map(|v|v as f32),name:ui.formal.skin.country_name(p),rank:p.rank+1});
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
        Mode::Political=>facility.is_none_or(|facility|facility.mode()==Mode::Political)
            && !PlaceFilter::Military.visible(place,kind,facility)
            && !PlaceFilter::Transport.visible(place,kind,facility),
        Mode::Economic=>matches!(kind,"capital"|"city"|"town"|"station"|"bridge"|"port")
            || PlaceFilter::Economy.visible(place,kind,facility) || PlaceFilter::Aviation.visible(place,kind,facility),
        Mode::Military=>PlaceFilter::Military.visible(place,kind,facility) ||
            matches!(kind,"capital"|"admin_primary"|"admin_secondary"|"city"|"bridge"|"station"|"port"),
    }
}

fn place_symbols(world:&World,ui:&Ui<'_>,occupied:&mut Vec<[f32;4]>,previous:&mut HashSet<usize>,
    art:&mut Mesh,text:&mut Mesh,map:&mut Mesh,hits:&mut Vec<Hit>)
{
    use crate::formal_ui::{Command, IVORY};
    let [w,h]=ui.size.map(|n|n as f32);
    let skin=ui.formal.skin;
    let regional=ui.camera.level!=crate::camera::Level::World;
    let mut candidates=Vec::new();
    for (index,place) in world.places.iter().enumerate() {
        let kind=map_facilities::symbol(&place.symbol);
        let facility=Facility::at(place, ui.date);
        if kind=="settlement" && facility.is_none() {continue;}
        let ordinary_marker=ui.labels && place.display_symbol && place_visible(ui,place,kind,facility);
        let population_marker=ui.formal.population_debug && place.selectable &&
            matches!(kind,"capital"|"admin_primary"|"admin_secondary"|"city"|"town"|"village");
        if !(ordinary_marker || population_marker) || !active(ui.date,&place.from_date,&place.to_date) {continue;}
        let chosen=ui.selected==Some(Object::Place(index));
        let generated=facility.map(Facility::symbol);
        let Some(spec)=generated.as_ref().or_else(||skin.map_symbols.get(kind)) else {continue;};
        let mut limit=if regional {spec.region_max_mpp} else {spec.world_max_mpp};
        if place.reference {
            if !regional {continue;}
            limit=limit.min(place.max_mpp);
        }
        let retained=previous.contains(&index);
        if !chosen && ((!regional&&!spec.world)||ui.camera.mpp>limit*if retained {1.12} else {1.}) {continue;}
        let Some(point)=ui.camera.project(place.coordinates,ui.size) else {continue;};
        let [x,y]=point.map(|n|n as f32);
        let px=map_markers::PLACE_SIZE*if regional {1.} else {0.78};
        let area=[x-px/2.,y-px/2.,px,px];
        if area[0]<0.||area[1]<0.||area[0]+px>w||area[1]+px>h {continue;}
        candidates.push((index,place,kind,area,chosen,retained,spec.priority,facility));
    }
    candidates.sort_by(|a,b| b.4.cmp(&a.4).then(b.6.cmp(&a.6)).then(b.5.cmp(&a.5)).then(a.1.id.cmp(&b.1.id)));
    let mut placed=Vec::new();
    previous.clear();
    for (i,place,kind,[x,y,px,_],chosen,_,_,facility) in candidates {
        if placed.len()>=(if regional {160} else {24}) {break;}
        if !chosen&&occupied.iter().any(|&old|intersects([x-2.,y-2.,px+4.,px+4.],old)) {continue;}
        occupied.push([x-2.,y-2.,px+4.,px+4.]);
        let pick=[x-4.,y-4.,px+8.,px+8.];
        if let Some(facility)=facility {
            facility.draw(map,[x,y,px,px],place.selectable);
        } else if kind=="station" {
            let mut ink=map_markers::GOLD;
            if !place.selectable {ink[3]=158;}
            map_markers::glyph(map,"station",[x+px/2.,y+px/2.],px,ink);
        } else {
            let asset=format!("map_{kind}");
            skin.tinted_sprite(art,&asset,[x-1.25,y-1.25,px+2.5,px+2.5],[25,38,36,217]);
            let color=if place.selectable {[255;4]} else {[184,184,184,153]};
            skin.tinted_sprite(art,&asset,[x,y,px,px],color);
        }
        if chosen {map.line([x+px/2.-4.,y+px+2.],[x+px/2.+4.,y+px+2.],1.5,GOLD);}
        if place.selectable {hits.push(Hit{area:pick,action:Action::Select(Object::Place(i))});}
        previous.insert(i);
        placed.push((i,place,[x+px+4.,y+px*0.5-7.],chosen));
    }
    for (i,place,[x,y],chosen) in placed {
        let name=readable_map_name(world,skin,ui.formal.written_world,Object::Place(i));
        let width=name.map_or(36., |name|skin.width(name,0));
        let area=[x-2.,y-2.,width+4.,19.];
        if x+width>w||(!chosen&&occupied.iter().any(|&old|intersects(area,old))) {continue;}
        occupied.push(area);
        let Some(name)=name else {
            ui.formal.ink_block(map,[x,y+6.,width,9.]);
            continue;
        };
        for [dx,dy] in [[-1.,0.],[1.,0.],[0.,-1.],[0.,1.]] {
            skin.text(text,name,0,[x+dx,y+dy],width+1.,[41,48,43,230]);
        }
        skin.text(text,name,0,[x,y],width+1.,IVORY);
        if place.selectable {
            hits.push(Hit { area, action: Action::Select(Object::Place(i)) });
        }
    }
    if let Some([lon,lat])=ui.formal.session.map(|s|s.coordinates.as_slice()) {
        if let Some([x,y])=ui.camera.project([*lon,*lat],ui.size).map(|p|p.map(|n|n as f32)) {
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
}

pub type Layers = [(Mesh,Ink);13];

pub fn compose(world:&World,_:&Atlas,ui:Ui<'_>,markers:&mut HashSet<usize>)->(Layers,Vec<Hit>) {
    let [w,h]=ui.size.map(|x|x as f32);
    let layout=crate::ui_layout::Layout::new(ui.size);
    let show_selection=ui.formal.hud.page==crate::formal_ui::Page::Map
        && ui.formal.hud.desk.drawer==crate::formal_ui::gameplay::Drawer::Closed
        && ui.country.is_none() && ui.search.is_none() && !ui.details && ui.transport_detail.is_none()
        && !ui.formal.hud.market_map && ui.resources.is_none_or(|r|!r.open);
    let mut map=Mesh::default();let labels_mesh=Mesh::default();
    let mut panels=Mesh::default();let text=Mesh::default();let mut flags=Mesh::default();
    let mut hud_art=Mesh::default();let mut hud_type=Mesh::default();let mut instrument=Mesh::default();let mut clock=Mesh::default();
    let mut marker_art=Mesh::default();
    let mut marker_type=Mesh::default();
    let mut hits=Vec::new();
    if ui.formal.hud.menu.modal() {
        ui.formal.draw(&mut panels,&mut hud_art,&mut hud_type,&mut clock,&mut flags,&mut instrument,&mut hits);
        return ([(map,Ink::Solid),(labels_mesh,Ink::Text),(instrument,Ink::Instrument),(Mesh::default(),Ink::HistoryLight),
            (marker_art,Ink::HudArt),(marker_type,Ink::HudText),(panels,Ink::Solid),(text,Ink::Text),(flags,Ink::Flag),(ui.formal.clock_gears(),Ink::ClockGears),(hud_art,if ui.formal.hud.mechanical.hidden {Ink::HudArt}else{Ink::HudArtGlass}),(clock,Ink::Solid),(hud_type,Ink::HudText)],hits);
    }
    let mut occupied=vec![layout.top,layout.navigation,layout.bottom,layout.ticker];
    if ui.formal.hud.desk.drawer!=crate::formal_ui::gameplay::Drawer::Closed {occupied.push(layout.main);}
    if ui.formal.population_debug {occupied.push(crate::pop_debug_ui::bounds(ui.size));}
    if show_selection && matches!(ui.selected,Some(Object::Place(_)|Object::Administration(_))){occupied.push(selection_rect(ui.size));}
    if let Some(rect)=ui.formal.page_rect(){occupied.push(rect);}
    if let Some(thematic)=ui.thematic {
        occupied.push(thematic.interaction_bounds(ui.size,ui.mode));
        thematic.draw_layer(&ui.formal,&mut occupied,&mut map,&mut marker_type);
    }
    if let Some(resources)=ui.resources.filter(|resources| resources.open) {
        occupied.push(crate::resource_map::bounds(ui.size));
        crate::resource_map::draw_layer(resources,ui.camera,ui.size,ui.year,&mut map,&mut hits);
        crate::resource_map::draw_labels(resources,ui.camera,ui.size,ui.year,&ui.formal,&mut marker_type);
    }
    let opening_stations = match ui.selected {
        Some(Object::Place(index)) if ui.details && ui.mode == Mode::Military => ui.formal.written_world
            .map_or(&[][..], |host| host.regimental_opening_stations(&world.places[index].id)),
        _ => &[],
    };
    let detail_height = layout.main[3];
    if ui.details {occupied.push(layout.main);}
    if let Some(country)=ui.country {occupied.push(country.rect(ui.size));}
    if let Some(detail)=ui.transport_detail {occupied.push(detail.rect(ui.size,ui.formal.hud.transport_detail_expanded));}
    for label in labels(world,&ui).into_iter().filter(|_|ui.labels) {
        let readable = can_read_object(world, ui.formal.written_world, label.object);
        if occupied.len()>95 {break;}
        let [x,y]=label.xy;
        let variant=usize::from(label.rank==0 && ui.camera.mpp<10000.);
        let length=if readable { ui.formal.skin.width(label.name,variant) } else { 42. };
        let pad=-length*0.5;
        let area=[x+pad-4.,y-10.,length+10.,22.];
        if x<8. || x>w-8. || y<55. || y>h-51. || area[0]<4. || area[0]+area[2]>w-3.
            || occupied.iter().any(|old|intersects(area,*old)) {continue;}
        occupied.push(area);
        let selected=Some(label.object)==ui.selected;
        let top=y-13.;
        if !readable {
            ui.formal.ink_block(&mut map,[x+pad,y-3.,length,10.]);
            hits.push(Hit{area,action:Action::Select(label.object)});
            continue;
        }
        for [dx,dy] in [[-1.,0.],[1.,0.],[0.,-1.],[0.,1.]] {
            ui.formal.skin.text(&mut marker_type,label.name,variant,[x+pad+dx,top+dy],length+1.,[16,28,30,230]);
        }
        ui.formal.skin.text(&mut marker_type,label.name,variant,[x+pad,top],length+1.,if selected{[255,222,138,255]}else{LIGHT});
        hits.push(Hit{area,action:Action::Select(label.object)});
    }
    place_symbols(world,&ui,&mut occupied,markers,&mut marker_art,&mut marker_type,&mut map,&mut hits);
    let skin=ui.formal.skin;
    if let Some(object)=ui.selected.filter(|o|show_selection&&!matches!(o,Object::Polity(_))) {
        let [x,y,width,_]=selection_rect(ui.size);
        let transport = match object {
            Object::Place(i) => ui.formal.written_world.and_then(|host|
                (host.player_alive() && host.can_book_transport_to(&world.places[i].id)).then_some(i)),
            _ => None,
        };
        let has_debug=ui.formal.debug.is_some();
        let topic=if let Object::Place(i)=object {
            let place=&world.places[i];
            let facility=Facility::at(place,ui.date);
            if PlaceFilter::Military.visible(place,&place.symbol,facility) {
                Some(Mode::Military)
            } else { facility.map(Facility::mode).or(match map_facilities::symbol(&place.symbol) {
                "historic_site"|"castle"|"fort"|"monument"|"religious"|"eiffel"|"clock_tower"|"pyramids"=>Some(Mode::Geographic),
                "station"|"bridge"|"port"=>Some(Mode::Economic),
                _=>None,
            }) }.filter(|mode| *mode!=ui.mode)
        } else {None};
        let extra_row=if topic.is_some() {32.} else {0.};
        panel(&mut panels,x,y,width,if has_debug {200.+extra_row} else {148.+extra_row});
        let (label,desc,extra)=match object {
            Object::Polity(_)=>unreachable!(),
            Object::Place(i)=>{
                let p=&world.places[i];
                (skin.choose("地点","Place"),format!("{:.4} / {:.4}",p.coordinates[0],p.coordinates[1]),ui.admin.into())
            },
            Object::Administration(i)=>{
                let (context, source) = admin_context(world, skin, i);
                let record = &world.admin[i];
                let title = if record.coverage.is_some() {
                    skin.choose("行政区", "Administrative area")
                } else {
                    skin.choose("历史行政区", "Historical administrative area")
                };
                (title,context,source.into())
            }
        };
        skin.text(&mut hud_type,label,0,[x+15.,y+9.],230.,GOLD);
        crate::formal_ui::close_button(&mut panels, &mut hits, [x + width - 15., y + 8.], Action::Close);
        if let Some(name)=readable_map_name(world,skin,ui.formal.written_world,object) {
            skin.text(&mut hud_type,name,1,[x+15.,y+35.],270.,LIGHT);
        } else {
            ui.formal.ink_block(&mut panels,[x+15.,y+42.,123.,12.]);
        }
        if ui.mode!=Mode::Political || can_read_object(world,ui.formal.written_world,object) {
            let context=if ui.mode==Mode::Political && ui.selected_admin_status.is_none() { &extra } else { &desc };
            skin.text(&mut hud_type,context,0,[x+15.,y+68.],270.,SUBTLE);
        } else {
            ui.formal.ink_block(&mut panels,[x+15.,y+72.,217.,12.]);
        }
        if let Some(status) = ui.selected_admin_status.filter(|_| matches!(object, Object::Administration(_))) {
            skin.text(&mut hud_type,status,0,[x+15.,y+86.],270.,SUBTLE);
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
        if let Some(object)=ui.selected {
            let [x,y,width,_]=layout.main;
            panel(&mut panels,x,y,width,detail_height);
            if let Some(name)=readable_map_name(world,skin,ui.formal.written_world,object) {
                skin.text(&mut hud_type,name,1,[x+22.,y+16.],420.,LIGHT);
            }
            else { ui.formal.ink_block(&mut panels,[x+22.,y+23.,174.,11.]); }
            crate::formal_ui::close_button(&mut panels, &mut hits, [x + width - 15., y + 8.], Action::Details);
            let mut lines=match object {
                Object::Polity(_)=>Vec::new(),
                Object::Place(i)=>{
                    let p=&world.places[i];
                    let mut details=vec![format!("{}  {:.6}",skin.choose("经度","Longitude"),p.coordinates[0]),
                        format!("{}  {:.6}",skin.choose("纬度","Latitude"),p.coordinates[1])];
                    if ui.formal.debug.is_some() {
                        details.push(format!("{}  {}",skin.choose("地图标注等级","Map label rank"),p.rank));
                    }
                    details
                }
                Object::Administration(i)=>{
                    let (context, source) = admin_context(world, skin, i);
                    let mut details=vec![context, source.to_owned()];
                    if can_read_object(world, ui.formal.written_world, object) {
                        if let Some(state) = ui.selected_admin_state {
                            let unknown = skin.choose("未知", "Unknown");
                            if ui.mode == Mode::Political {
                                let legal = state.legal_polity_id.as_deref().map(|id| {
                                    world.polities.iter()
                                        .find(|p| p.id == id.strip_prefix("state:").unwrap_or(id))
                                        .map_or_else(|| names::entity_ref("political_units", id, skin.english()).unwrap_or(unknown), |p| skin.country_name(p))
                                });
                                details.push(format!("{}  {}", skin.choose("法理归属", "Legal polity"), legal.unwrap_or(unknown)));
                                details.push(format!("{}  {}", skin.choose("实控政府", "Controlling government"),
                                    state.controlling_government_org_id.as_deref().map(|id| names::name(id, skin.english())).unwrap_or_else(|| unknown.into())));
                            } else if ui.mode == Mode::Economic {
                                use crate::administrative::CommodityState;
                                details.push(format!("{}  {}", skin.choose("市场", "Market"), state.market_id.as_deref().map(|id| names::name(id, skin.english())).unwrap_or_else(|| unknown.into())));
                                match &state.commodity {
                                    CommodityState::Unselected => {}
                                    CommodityState::NoCoverage { commodity_id } | CommodityState::NoQuote { commodity_id } =>
                                        details.push(format!("{}  {}", skin.choose("商品", "Commodity"), names::entity("commodities", commodity_id, skin.english()))),
                                    CommodityState::Quoted { commodity_id, .. } => {
                                        details.push(format!("{}  {}", skin.choose("商品", "Commodity"), names::entity("commodities", commodity_id, skin.english())));
                                        if state.market_observation.is_none() {
                                            details.push(skin.choose("已有报价记录", "Quote recorded").into());
                                        }
                                    }
                                }
                                details.extend_from_slice(ui.selected_admin_market);
                            }
                            if let Some(status) = ui.selected_admin_status { details.push(status.to_owned()); }
                        }
                    }
                    if ui.formal.debug.is_some() {
                        details.push(skin.choose("行政区记录已选中", "Administrative record selected").into());
                    }
                    details
                }
            };
            if !opening_stations.is_empty() {
                lines.push(skin.choose("团本部驻地 · 1900-01-01", "Regimental central station · 1900-01-01").into());
                for station in opening_stations {
                    lines.push(skin.choose(&station.name_zh, &station.name).into());
                    lines.push(station.source.clone());
                }
            }
            let lines:Vec<_>=lines.iter().flat_map(|line|skin.wrapped_lines(line,0,width-44.,1.)).collect();
            let capacity=((detail_height-106.)/28.).max(1.) as usize;
            let offset=ui.formal.hud.details_offset.min(lines.len().saturating_sub(1));
            for (i,line) in lines.iter().skip(offset).take(capacity).enumerate(){
                skin.text(&mut hud_type,line,0,[x+22.,y+75.+i as f32*28.],width-44.,LIGHT);
            }
            skin.text(&mut hud_type,"滚轮阅读 · 返回键关闭本层",0,[x+22.,y+detail_height-25.],width-44.,SUBTLE);
        }
    }
    if let Some(query)=ui.search {
        let [x,y,width,height]=layout.modal([560.,(78.+ui.search_results.len() as f32*30.).min(layout.content[3])]);
        panel(&mut panels,x,y,width,height);
        skin.text(&mut hud_type,"搜索地点、国家或经纬度",0,[x+15.,y+9.],width-30.,LIGHT);
        skin.text(&mut hud_type,&format!("{query}_"),1,[x+15.,y+33.],width-30.,LIGHT);
        for (i,&object) in ui.search_results.iter().take(((height-78.)/30.).max(0.) as usize).enumerate() {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+15.,y+71.+i as f32*30.,width-30.,27.],
                readable_map_name(world,skin,ui.formal.written_world,object).unwrap_or_default(),Some(Action::Select(object)),i==0);
        }
    }
    let mut debug_right=145.;
    if ui.formal.hud.desk.drawer==crate::formal_ui::gameplay::Drawer::Closed
        && (ui.mode==Mode::Economic || ui.resources.is_some_and(|r|r.open))
        && crate::resource_map::available(ui.mode,ui.formal.hud.page,ui.formal.hud.menu,ui.formal.hud.market_map,ui.transport_detail.is_some())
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
        let top=layout.content[1];
        panel(&mut panels,x,top,width,51.+lines as f32*20.+extra);
        skin.text(&mut hud_type,title,0,[x+12.,top+9.],width-24.,LIGHT);
        for (i,(value,color)) in legend.iter().enumerate() {
            let y=top+37.+i as f32*20.;
            panels.rect(x+12.,y+6.,13.,10.,*color);
            skin.text(&mut hud_type,value,0,[x+34.,y],width-46.,SUBTLE);
        }
        if let Some(resources)=ui.resources {
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[x+12.,top+45.+lines as f32*20.,width-24.,25.],
                skin.choose("资源分布","Resources"),Some(Action::Resources(crate::resource_map::Command::Toggle)),resources.open);
            if resources.open {
                crate::resource_map::draw_panel(resources,world,&ui.formal,ui.size,ui.year,&mut panels,&mut hud_type,&mut hits);
            }
        }
        debug_right=top+61.+lines as f32*20.+extra;
    }
    if let Some(thematic)=ui.thematic {
        thematic.draw_panel(&ui.formal,ui.thematic_hover,&mut panels,&mut hud_type,&mut hits);
        if thematic.layer(ui.mode).is_some() {debug_right=350.;}
    }
    if ui.formal.hud.market_map && ui.formal.hud.menu==crate::formal_ui::Menu::None {
        if let Some(market)=ui.formal.session.and_then(|s|s.market.as_ref()) {
            use crate::formal_ui::Command::Market;
            let left=(w-506.)/2.;
            let top=layout.content[1];
            panel(&mut panels,left,top,506.,44.);
            skin.text(&mut hud_type,&format!("{} · 点击交易地点",market.good_label),1,[left+12.,top+10.],273.,LIGHT);
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[left+290.,top+8.,91.,27.],"搜索地点",
                Some(Action::Hud(Market("search_locations",0))),false);
            ui.formal.row(&mut panels,&mut hud_type,&mut hits,[left+389.,top+8.,105.,27.],"返回商品",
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
                skin.text(&mut hud_type,"暂无已知交易地点",0,[left+12.,top+49.],260.,LIGHT);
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
    bottom_bar(&ui,&mut panels,&mut hud_type,&mut hits);
    ([(map,Ink::Solid),(labels_mesh,Ink::Text),(instrument,Ink::Instrument),(history_light,Ink::HistoryLight),
      (marker_art,Ink::HudArt),(marker_type,Ink::HudText),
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


pub(crate) fn selection_rect(size:[u32;2])->[f32;4] {
    let [x,y,w,h]=crate::ui_layout::Layout::new(size).main;
    [x,y,w.min(344.),h.min(232.)]
}

pub(crate) fn feedback_rect(size:[u32;2],selection:bool)->[f32;4] {
    let [x,y,w,h]=crate::ui_layout::Layout::new(size).main;
    let offset=if selection {selection_rect(size)[3]+8.} else {0.};
    [x,y+offset,w,56_f32.min((h-offset).max(0.))]
}

fn bottom_bar(ui:&Ui<'_>,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>) {
    use crate::formal_ui::{Command,Layer};
    use wwo_map_lab::thematic_overlays::ThematicLayer;
    let layout=crate::ui_layout::Layout::new(ui.size);
    let chrome=crate::ui_layout::ChromeLayout::new(ui.size);
    crate::formal_ui::panel(m,layout.bottom,PANEL);
    let actions=[Action::Mode(Mode::Geographic),Action::Mode(Mode::Political),Action::Mode(Mode::Economic),Action::Mode(Mode::Military),
        Action::Hud(Command::Layer(Layer::Resources)),Action::Hud(Command::Layer(Layer::Freight)),
        Action::Hud(Command::Layer(Layer::Unrest)),Action::Hud(Command::Layer(Layer::MarketCapacity)),
        Action::Hud(Command::MilitaryGrid),Action::Search];
    let grid=ui.formal.military_grid_km.map(|km|format!("{km}公里网格"));
    for (i,(label,action)) in crate::ui_layout::MAP_LABELS.into_iter().zip(actions).enumerate() {
        let selected=match action {
            Action::Mode(mode)=>ui.mode==mode,
            Action::Hud(Command::Layer(Layer::Resources))=>ui.resources.is_some_and(|r|r.open),
            Action::Hud(Command::Layer(Layer::Freight))=>ui.formal.hud.freight_overlay,
            Action::Hud(Command::Layer(Layer::Unrest))=>ui.thematic.is_some_and(|s|s.layer(ui.mode)==Some(ThematicLayer::Unrest)),
            Action::Hud(Command::Layer(Layer::MarketCapacity))=>ui.thematic.is_some_and(|s|s.layer(ui.mode)==Some(ThematicLayer::MarketCapacity)),
            Action::Hud(Command::MilitaryGrid)=>ui.formal.hud.military_grid,
            Action::Search=>ui.formal.search_open,_=>false,
        };
        let label=if i==8 {grid.as_deref().unwrap_or(label)} else {label};
        ui.formal.row(m,t,hits,chrome.modes[i],label,Some(action),selected);
    }
}
