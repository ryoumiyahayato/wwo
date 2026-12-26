//! Draw only recorded market centres. Simulation reach is not a travel route.
use super::{Ui, Mesh, intersects};
use crate::skin1900;
use wwo_map_lab::thematic_overlays::MarketHub;

fn pin(m:&mut Mesh,[x,y]:[f32;2],r:f32,active:bool) {
    let p=skin1900::palette();
    let seal=|r:f32|[[x,y-r],[x+r,y-r*0.47],[x+r,y+r*0.47],[x,y+r],[x-r,y+r*0.47],[x-r,y-r*0.47]];
    m.shape(&seal(r+2.),p.shade);
    m.shape(&seal(r+1.),if active {p.ivory} else {p.gold});
    m.shape(&seal(r-0.6),p.raised);
    m.shape(&[[x-r*0.69,y-r*0.19],[x,y-r*0.60],[x+r*0.69,y-r*0.19]],p.ivory);
    for offset in [-0.43,0.,0.43] {
        m.rect(x+offset*r-0.7,y-r*0.07,1.4,r*0.4,p.ivory);
    }
    m.rect(x-r*0.61,y+r*0.38,r*1.22,1.2,p.ivory);
}

pub(super) fn draw(ui:&Ui<'_>, m:&mut Mesh, text:&mut Mesh, occupied:&mut Vec<[f32;4]>) {
    let Some(snapshot)=ui.thematic.cache.snapshot() else {return;};
    let skin=ui.formal.skin;
    let p=skin1900::palette();
    let [w,h]=ui.size.map(|n|n as f32);
    let cursor=ui.formal.cursor;
    let atlas=&ui.thematic.atlas;
    let mut points=Vec::new();
    for hub in &snapshot.hubs {
        if hub.observed_weight_bps==0 { continue; }
        if let Some(band)=atlas.isolate {
            let reading=hub.admin_id.and_then(|id|atlas.sheet.as_ref()?.read(id));
            if reading.is_none_or(|r| r.band!=band) {continue;}
        }
        let Some([x,y])=ui.camera.project(hub.coordinates,ui.size) else {continue;};
        let point=[x as f32,y as f32];
        if x<16. || x>f64::from(w)-16. || y<62. || y>f64::from(h)-62. {continue;}
        let r=6.+f32::from(hub.capacity_bps.min(10_000))*0.00065;
        let over=(x-cursor[0]).hypot(y-cursor[1])<=f64::from(r+3.);
        points.push((hub,point,r,over));
    }
    points.sort_by_key(|(hub,_,_,over)| (!*over,std::cmp::Reverse(hub.capacity_bps)));
    let mut labels=Vec::new();
    for (hub,[x,y],r,over) in points {
        let area=[x-r-4.,y-r-4.,2.*r+8.,2.*r+8.];
        if occupied.iter().any(|&old|intersects(old,area)) {continue;}
        pin(m,[x,y],r,over);
        occupied.push(area);
        labels.push((hub,[x,y],r,over));
        if labels.len()>=60 {break;}
    }
    for (i,(hub,[x,y],r,over)) in labels.into_iter().enumerate() {
        if !over && (!ui.labels || i>=16) {continue;}
        let name=label(ui,hub);
        let label=if over {format!("{} · {:.2}%",name,f32::from(hub.capacity_bps)/100.)} else {name};
        let width=(skin.width(&label,0)+16.).min(210.);
        for dx in [r+5.,-r-5.-width] {
            let area=[x+dx,y-12.,width,24.];
            if area[0]<3. || area[0]+width>w-3. || occupied.iter().any(|&old|intersects(old,area)) {continue;}
            m.rect(area[0],area[1],width,24.,skin1900::alpha(p.shade,237));
            m.rect(area[0],area[1]+23.,width,1.,p.gold);
            skin.tab_label(text,&label,area,if over {p.gold} else {p.ivory});
            occupied.push(area);
            break;
        }
    }
}

fn label(ui:&Ui<'_>,hub:&MarketHub)->String {
    if ui.formal.skin.english() {
        if let Some(place)=hub.market_id.strip_prefix("market:center:") {
            if let Some(world)=ui.formal.written_world {
                let name=world.place_display_name(place,true);
                if !name.is_empty() && name!=place {return name.to_owned();}
            }
        }
    }
    hub.name_zh.clone()
}
