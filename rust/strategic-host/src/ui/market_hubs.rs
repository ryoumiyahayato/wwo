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
    let blocked=|area|ui.terminal_bounds.iter().any(|&terminal|intersects(area,terminal));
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
        let over=(x-cursor[0]).hypot(y-cursor[1])<=f64::from(r+3.)
            && !blocked([point[0]-r-4.,point[1]-r-4.,2.*r+8.,2.*r+8.]);
        points.push((hub,point,r,over));
    }
    points.sort_by_key(|(hub,_,_,over)| (!*over,std::cmp::Reverse(hub.capacity_bps)));
    let mut labels=Vec::new();
    for (hub,[cx,cy],r,_) in points {
        let bounds=|x:f32,y:f32|[x-r-4.,y-r-4.,2.*r+8.,2.*r+8.];
        let anchor=bounds(cx,cy);
        if occupied.iter().any(|&old|intersects(old,anchor)) {continue;}
        let mut point=[cx,cy];
        if blocked(anchor) {
            // The terminal remains at its real location with its original pick.
            // Only offset the seal, never the observation or transport geometry.
            let offsets=[[0.,-1.],[0.,1.],[1.,0.],[-1.,0.],[1.,-1.],[-1.,1.],[1.,1.],[-1.,-1.]];
            let offsets=[r+16.,r+26.].into_iter().flat_map(|gap|
                offsets.into_iter().map(move |[u,v]|[cx+u*gap,cy+v*gap]));
            let Some(free)=offsets.into_iter().find_map(|[x,y]| {
                let area=bounds(x,y);
                (x>r+5. && x<w-r-5. && y>r+5. && y<h-r-5. && !blocked(area)
                    && !occupied.iter().any(|&old|intersects(old,area))).then_some([x,y])
            }) else {continue;};
            point=free;
            let length=(free[0]-cx).hypot(free[1]-cy);
            let mut start=free;
            for i in 1..length as usize {
                let t=i as f32/length;
                let at=[free[0]+(cx-free[0])*t,free[1]+(cy-free[1])*t];
                let sample=[at[0]-1.,at[1]-1.,2.,2.];
                if blocked(sample) || occupied.iter().any(|&old|intersects(old,sample)) {break;}
                start=at;
            }
            if start!=free {
                m.line(start,free,3.,p.shade);
                m.line(start,free,1.,p.gold);
            }
        }
        let area=bounds(point[0],point[1]);
        let over=(f64::from(point[0])-cursor[0]).hypot(f64::from(point[1])-cursor[1])<=f64::from(r+3.);
        pin(m,point,r,over);
        occupied.push(area);
        labels.push((hub,point,r,over));
        if labels.len()>=60 {break;}
    }
    labels.sort_by_key(|row|!row.3);
    for (i,(hub,[x,y],r,over)) in labels.into_iter().enumerate() {
        if !over && (!ui.labels || i>=16) {continue;}
        let name=label(ui,hub);
        let label=if over {format!("{} · {} {:.2}%",name,skin.choose("能力指数","Capacity"),f32::from(hub.capacity_bps)/100.)} else {name};
        let width=(skin.width(&label,0)+16.).min(210.);
        for [dx,dy] in [[r+5.,-12.],[-r-5.-width,-12.],[-width*0.5,r+5.],[-width*0.5,-r-29.]] {
            let area=[x+dx,y+dy,width,24.];
            if area[0]<3. || area[0]+width>w-3. || area[1]<3. || area[1]+24.>h-3.
                || blocked(area) || occupied.iter().any(|&old|intersects(old,area)) {continue;}
            m.rect(area[0],area[1],width,24.,skin1900::alpha(p.shade,237));
            m.rect(area[0],area[1]+23.,width,1.,p.gold);
            skin.tab_label(text,&label,area,if over {p.gold} else {p.ivory});
            occupied.push(area);
            break;
        }
    }
}

fn label(ui:&Ui<'_>,hub:&MarketHub)->String {
    let Some(world)=ui.formal.written_world else {return hub.name_zh.clone();};
    crate::thematic_map::atlas::market_label(world,&hub.market_id,&hub.name_zh,ui.formal.skin.english())
}
