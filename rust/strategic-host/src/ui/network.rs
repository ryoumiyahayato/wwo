//! One key for dated freight, operating routes and city connections.
//! Prices remain the delivered quotes for the current commodity.
use super::{Action, Hit, Mesh, Ui, floating::Kind};
use crate::{skin1900, thematic_map::{Command, atlas::Choice},
    transport_scene::logistics::network::{Lens, INTERRUPTIONS}};

type Rect=[f32;4];

pub(super) fn rect(ui:&Ui<'_>)->Rect {
    let lens=ui.logistics.lens();
    let extra=if ui.econ_legend.is_empty() {0.} else {36.+ui.econ_legend.len().div_ceil(2) as f32*22.};
    let height=217.+lens.rows().len().div_ceil(2) as f32*23.+extra;
    let top=(ui.size[1] as f32-height-216.).clamp(81.,116.);
    ui.formal.hud.floating.bounds(Kind::LogisticsLegend,ui.size,[14.,top,300.,height])
}

pub(super) fn draw(ui:&Ui<'_>,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>) {
    let lens=ui.logistics.lens();
    let skin=ui.formal.skin;
    let p=skin1900::palette();
    let bounds @ [left,top,width,_]=rect(ui);
    let x=left+11.;
    let w=width-22.;
    hits.push(Hit {area:bounds,action:Action::Floating(Kind::LogisticsLegend)});
    skin1900::panel(m,bounds);
    skin.text(t,skin.choose("交通网络","Transport"),0,[x,top+8.],w-116.,p.gold);
    let mut tab=|area, label:&str, target:Lens| {
        let active=target==lens;
        skin1900::button_state(m,area,active,true,crate::lobby::contains(area,ui.formal.cursor));
        skin.tab_label(t,label,area,if active {p.gold} else {p.ivory});
        hits.push(Hit{area,action:Action::Thematic(Command::Atlas(Choice::Network(target)))});
    };
    tab([x+w-110.,top+5.,110.,25.],skin.choose("返回物流","Freight"),Lens::Freight);
    for (i,(view,zh,en)) in Lens::ALL.into_iter().enumerate() {
        tab([x+(i%2) as f32*(w+4.)*0.5,top+37.+(i/2) as f32*31.,(w-4.)*0.5,28.],skin.choose(zh,en),view);
    }
    let mut y=top+103.;
    for entries in [lens.rows(),&INTERRUPTIONS[..]] {
        for (i,&(color,zh,en)) in entries.iter().enumerate() {
            let dx=x+(i%2) as f32*w*0.5;
            let dy=y+(i/2) as f32*23.;
            if lens==Lens::Hubs && y==top+103. {
                crate::transport_scene::logistics::hub_key(m,[dx+11.,dy+11.],i,color);
            } else {
                m.rect(dx+2.,dy+8.,20.,5.,p.shade);
                m.rect(dx+2.,dy+9.,20.,3.,color);
            }
            skin.tab_label(t,skin.choose(zh,en),[dx+24.,dy,w*0.5-26.,22.],p.ivory);
        }
        y+=entries.len().div_ceil(2) as f32*23.+5.;
        skin1900::rule(m,x,y-4.,w);
    }
    let note=if ui.logistics.snapshot().is_none() {
        skin.choose("暂无可见运输记录","No visible records")
    } else if crate::transport_ribbons::logistics_opacity(ui.camera.mpp)<=0.01 {
        skin.choose("缩小地图查看运输网络","Zoom out for network")
    } else {lens.note(skin.english())};
    skin.tab_label(t,note,[x,y,w,23.],p.gold);
    if ui.econ_legend.is_empty() {return;}
    y+=27.;
    skin1900::rule(m,x,y,w);
    skin.tab_label(t,ui.econ_label,[x,y+4.,w,25.],p.gold);
    for (i,(label,color)) in ui.econ_legend.iter().enumerate() {
        let dx=x+(i%2) as f32*w*0.5;
        let dy=y+31.+(i/2) as f32*22.;
        if color[3]>0 {m.rect(dx,dy+6.,17.,11.,*color);}
        else {m.line([dx,dy+16.],[dx+17.,dy+5.],1.5,p.muted);}
        skin.tab_label(t,label,[dx+19.,dy,w*0.5-21.,22.],p.ivory);
    }
}

pub(super) fn names(ui:&Ui<'_>,m:&mut Mesh,t:&mut Mesh,occupied:&mut Vec<Rect>) {
    if ui.logistics.lens()!=Lens::Hubs || !ui.labels { return; }
    let Some(world)=ui.formal.written_world else { return; };
    let skin=ui.formal.skin;
    let p=skin1900::palette();
    let [w,h]=ui.size.map(|n|n as f32);
    let mut dots=ui.logistics.hub_labels().filter(|(_,_,_,links,local)| *local || *links>=3).collect::<Vec<_>>();
    dots.sort_by_key(|&(_,_,_,links,local)|(!local,std::cmp::Reverse(links)));
    let mut count=0;
    for (id,[x,y],r,links,local) in dots {
        let name=world.place_display_name(id,skin.english());
        if name.is_empty() || name==id {continue;}
        let label=if skin.english() {format!("{name} · {links} links")} else {format!("{name} · {links}条")};
        let width=(skin.width(&label,0)+14.).min(164.);
        let gap=r+5.;
        let major=local || links>=6;
        let nearby=[(gap,-12.),(-gap-width,-12.),(-width*0.5,gap),(-width*0.5,-gap-24.)];
        // In a dense junction the four adjacent boxes can all be occupied.
        // Reserve the callout before labelling smaller stations.
        let offsets=[28.,51.,77.,104.].into_iter().flat_map(|d| [
            (gap+d,-12.),(-gap-width-d,-12.),
            (gap+d*0.5,d),(-gap-width-d*0.5,d),
            (gap+d*0.5,-24.-d),(-gap-width-d*0.5,-24.-d),
            (-width*0.5,gap+d),(-width*0.5,-gap-24.-d)
        ]);
        // Leave the horizontal band for the city plate and the centre for the junction.
        let diagonals=[(gap+6.,-54.),(-gap-width-6.,-54.),(gap+6.,32.),(-gap-width-6.,32.)];
        for (dx,dy) in diagonals.into_iter().chain(nearby).chain(offsets.take(if major {32} else {0})) {
            let rect=[x+dx,y+dy,width,24.];
            if rect[0]<3. || rect[0]+width>w-3. || rect[1]<3. || rect[1]+24.>h-3.
                || occupied.iter().any(|&area|super::intersects(area,rect)) {continue;}
            let end=[x.clamp(rect[0],rect[0]+width),y.clamp(rect[1],rect[1]+24.)];
            let len=(end[0]-x).hypot(end[1]-y);
            if len>gap+1. {
                let start=[x+(end[0]-x)*r/len,y+(end[1]-y)*r/len];
                m.line(start,end,3.,p.shade);
                m.line(start,end,1.,p.gold);
            }
            m.rect(rect[0],rect[1],width,24.,skin1900::alpha(p.shade,232));
            m.rect(rect[0],rect[1]+23.,width,if major {2.} else {1.},if major {p.gold} else {p.edge});
            skin.tab_label(t,&label,rect,if major {p.gold} else {p.ivory});
            occupied.push(rect);
            count+=1;
            break;
        }
        if count==10 {break;}
    }
}
