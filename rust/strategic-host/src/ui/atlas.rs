//! The selector and its key use the ordinary floating window stack. Every swatch
//! is backed by the same sheet as the district table in the renderer.
use super::{Action, Hit, Mesh, Mode, Ui, floating::Kind};
use crate::{formal_ui::close_button, skin1900, thematic_map::{Command, atlas::{Choice, Topic, Sheet, catalog::{Entry,Group,root_label}, UNKNOWN, FILTERED, MISSING_FILTERED}}};


type Rect = [f32; 4];
const PER_PAGE: usize = 6;
const ROSTER_PAGE: usize = 14;

// The overview raster supplies one sample per fixed district. Index only
// immutable sample IDs; names, readings and filters always come from this frame.
#[derive(Default)]
struct DistrictSamples {
    source: (usize,usize),
    buckets: std::collections::BTreeMap<[i8;3], Vec<crate::administrative::AdminId>>,
}
thread_local! {
    static SAMPLES: std::cell::RefCell<DistrictSamples> = Default::default();
}

pub(super) fn district_names(ui:&Ui<'_>,world:&crate::world::World,sheet:&Sheet,
    occupied:&[Rect],plates:&mut Mesh,text:&mut Mesh,center_admin:impl FnOnce([f64;2])->Option<usize>) {
    let anchors=&world.atlas_anchors;
    if anchors.is_empty() || ui.thematic.atlas.selected!=Some(sheet.topic)
        || !(900. ..=3200.).contains(&ui.camera.mpp) || ui.camera.level!=crate::camera::Level::Region
        || matches!(sheet.topic,Topic::Markets|Topic::Capacity) {return;}
    let [w,h]=ui.size.map(|v|v as f32);
    let Some(center)=ui.camera.vector([f64::from(w)*0.5,f64::from(h)*0.5],ui.size) else {return;};
    let bucket=|point:crate::camera::V3|point.map(|v|(v*8.).floor() as i8);
    let [a,b,c]=bucket(center);
    let projection=ui.camera.point_projection(ui.size);
    let skin=ui.formal.skin;
    let p=skin1900::palette();
    let mut shown:Vec<(&crate::world::Admin,&str,Rect,String,[f32;2])> = Vec::new();
    SAMPLES.with(|cache| {
        let mut index=cache.borrow_mut();
        let source=(anchors.as_ptr() as usize,anchors.len());
        if index.source!=source {
            index.source=source;
            index.buckets.clear();
            for (slot,point) in anchors.iter().enumerate() {
                let Some(point)=point else {continue;};
                let Some(id)=u16::try_from(slot).ok().and_then(crate::administrative::AdminId::from_pixel) else {continue;};
                index.buckets.entry(bucket(*point)).or_default().push(id);
            }
        }
        // Probe only the neighbourhood of the view centre, including across
        // the date line. Crowded views do not need a complete enumeration.
        let mut budget=384;
        for x in [a,a-1,a+1] {
            for y in [b,b-1,b+1] {
                for z in [c,c-1,c+1] {
                    let Some(ids)=index.buckets.get(&[x,y,z]) else {continue;};
                    for &id in ids {
                        if budget==0 {return;}
                        budget-=1;
                        let Some(point)=anchors[id.index()] else {continue;};
                        let Some([u,v])=projection.project(point) else {continue;};
                        let (u,v)=(u.round() as f32,v.round() as f32);
                        if u<60. || u>w-60. || v<105. || v>h-115. {continue;}
                        let Some(row)=sheet.read(id) else {continue;};
                        if ui.thematic.atlas.isolate.is_some_and(|band|band!=row.band) {continue;}
                        let Some(area)=world.fixed_admin_index(id).and_then(|i|world.admin.get(i)) else {continue;};
                        if area.admin_id!=Some(id) {continue;}
                        let name=wwo_map_lab::display_names::safe_label(crate::host::district_display_name(skin,area),true,"").trim();
                        if name.is_empty() || name.contains('\n') || name==area.id {continue;}
                        // Only compete for annotation space. Keep each reading and
                        // each name attached to its own registered district.
                        let alias=shown.iter().position(|(old,_,_,_,_)| {
                            !area.name.is_empty() && old.name==area.name
                                && area.polity_id().is_some() && area.polity_id()==old.polity_id()
                        });
                        let local=|s:&str| !skin.english() && s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
                        if alias.is_some_and(|i| !local(name) || local(shown[i].1))
                            || shown.iter().enumerate().any(|(i,(_,old,rect,_,_))|Some(i)!=alias &&
                                (*old==name || super::intersects(*rect,[u-90.,v-46.,180.,92.]))) {continue;}
                        let label=format!("{} · {name}",skin.choose("政区","District"));
                        let width=skin.width(&label,0).ceil()+14.;
                        let left=(u-width*0.5).round();
                        let pad=[left-28.,v-31.,width+56.,62.];
                        if width>210. || left<16. || left+width>w-16.
                            || occupied.iter().any(|&r|super::intersects(pad,r)) {continue;}
                        let candidate=(area,name,pad,label,[u,v]);
                        if let Some(i)=alias {shown[i]=candidate;} else {shown.push(candidate);}
                        if shown.len()>=3 {return;}
                    }
                }
            }
        }
    });
    let centre_fallback=shown.is_empty();
    if centre_fallback {
        // The centre is a point query, not a replacement district anchor.
        let Some(i)=center_admin(crate::camera::geographic(center)) else {return;};
        let Some(area)=world.admin.get(i) else {return;};
        let Some(id)=area.admin_id.filter(|&id|world.fixed_admin_index(id)==Some(i)) else {return;};
        let Some(row)=sheet.read(id) else {return;};
        if ui.thematic.atlas.isolate.is_some_and(|band|band!=row.band) {return;}
        let name=wwo_map_lab::display_names::safe_label(crate::host::district_display_name(skin,area),true,"").trim();
        if name.is_empty() || name.contains('\n') || name==area.id {return;}
        let label=format!("{} · {name}",skin.choose("画面中心政区","District at centre"));
        let width=skin.width(&label,0).ceil()+14.;
        let (cx,cy)=(w*0.5,h*0.5);
        let middle=(cx-width*0.5).round();
        if width>320. || middle<32. {return;}
        let west=(cx-width-18.).floor();
        let east=(cx+18.).ceil();
        // Keep the same three rows and a single pass over reservations per
        // row. Both diagonal captions still straddle cx within their padding.
        'row: for offset in [50.,-50.,0.] {
            let v=(cy+offset).round();
            if v<105. || v>h-115. {continue;}
            let (mut lo,mut hi)=(32_f32,w-width-32.);
            for &[x,y,rw,rh] in occupied {
                if y<v+31. && y+rh>v-31. {
                    if x+rw<=cx {lo=lo.max(x+rw+28.);}
                    else if x>=cx {hi=hi.min(x-width-28.);}
                    else {continue 'row;}
                }
                // The nearest point on the caption must also leave the
                // entire leader clear, with the original four-pixel margin.
                if y<v.max(cy)+4. && y+rh>v.min(cy)-4. {
                    if x+rw<=cx-4. {lo=lo.max(x+rw+4.-width);}
                    else if x>=cx+4. {hi=hi.min(x-4.);}
                    else {continue 'row;}
                }
            }
            let left=if (lo..=hi).contains(&west) {west}
                else if offset!=0. && (lo..=hi).contains(&east) {east}
                else if offset!=0. && (lo..=hi).contains(&middle) {middle}
                else {continue;};
            shown.push((area,name,[left-28.,v-31.,width+56.,62.],label,[cx,cy]));
            break;
        }
    }
    for (_,_,[x,y,w,_],label,point @ [u,v]) in shown {
        // Both the sample and its caption fit inside the original 62px clearance.
        // The centre lookup keeps its separate, more distant caption.
        let top=if centre_fallback {y+20.} else {y+2.};
        let edge=if centre_fallback {[u.clamp(x+28.,x+w-28.),v.clamp(top,top+22.)]}
            else {[u,top+22.]};
        plates.line(edge,point,3.,skin1900::alpha(p.shade,208));
        plates.line(edge,point,1.,p.ivory);
        plates.rect(u-2.5,v-2.5,5.,5.,p.shade);
        plates.rect(u-1.5,v-1.5,3.,3.,p.ivory);
        plates.rect(x+28.,top,w-56.,22.,skin1900::alpha(p.shade,202));
        skin.text(text,&label,0,[x+35.,top+1.],w-68.,p.ivory);
    }
}

fn choose(choice: Choice) -> Action { Action::Thematic(Command::Atlas(choice)) }

struct Directory {
    area: Rect,
    columns: usize,
    divider: f32,
    entries: usize,
}

fn directory(ui: &Ui<'_>) -> Directory {
    let [w,h] = ui.size.map(|v| v as f32);
    let atlas = &ui.thematic.atlas;
    let root = atlas.root.unwrap_or(ui.mode);
    let width = (w*0.5-48.).clamp(320.,416.).min(w-20.);
    let groups = Group::ALL.iter().filter(|g| g.root()==root).count();
    let columns = if groups>4 && !ui.formal.skin.english() {3} else {2};
    let divider = 46. + groups.div_ceil(columns) as f32 * 32.;
    let entries = atlas.section.filter(|g| g.root()==root)
        .map_or(0, |group| Entry::all().filter(|e| e.group()==group).count());
    let height = if atlas.picking {378.} else {divider + 76. + entries.div_ceil(2) as f32 * 30.};
    let layout = &ui.formal.hud.floating;
    // Keep the category tabs stationary as the list grows below them.
    let max_rows = match root { Mode::Economic | Mode::Military => 3, _ => 4 };
    let max_height = if atlas.picking {height} else {divider+76.+max_rows as f32*30.};
    let mut top = 116f32;
    if root==Mode::Economic && !atlas.picking && !layout.hidden(Kind::LogisticsLegend) {
        if let Some([x,y,b,a])=ui.logistics.legend_bounds(&ui.formal,ui.econ_legend) {
            if x<15.+width && x+b>15. && y<top+max_height && y+a>top {
                top = y+a+8.;
            }
        }
    }
    top = top.min(h-max_height-8.);
    let left = if top+max_height>h-181. {150.} else {15.};
    let area = layout.bounds(Kind::Atlas,ui.size,[left,top,width,height]);
    Directory {area,columns,divider,entries}
}

pub(super) fn selector_rect(ui: &Ui<'_>) -> Rect {
    directory(ui).area
}

// Numeric bands have fixed thresholds. Only fill gaps inside the reported
// span, and only when all original filter rows fit on that same page.
fn numeric_span(sheet: &Sheet) -> Option<std::ops::RangeInclusive<usize>> {
    if sheet.range.is_none() || sheet.bands.len()>PER_PAGE {return None;}
    Some(*sheet.charted.first()?..=*sheet.charted.last()?)
}

pub(super) fn legend_rect(ui: &Ui<'_>, sheet: &Sheet) -> Rect {
    let [w,h] = ui.size.map(|v| v as f32);
    let preferred: f32 = if ui.formal.skin.english() {356.} else {306.};
    let width = (w-54.).clamp(206.,preferred.min((w*0.38).max(282.)));
    let rows=numeric_span(sheet).map_or(sheet.charted.len().min(PER_PAGE), |span| span.count());
    let mut height = 156. + rows as f32 * 29.;
    if sheet.topic.diplomatic() { height+=33.; }
    if sheet.charted.len()>PER_PAGE { height+=33.; }
    let top=112f32.min(h-height-90.);
    // Reclaim only the footer margin. Keep the header, swatches and hits fixed.
    if rows==5 && !sheet.topic.diplomatic() && sheet.charted.len()<=PER_PAGE {
        height-=(top+height-(h-98.)).clamp(0.,8.);
    }
    ui.formal.hud.floating.bounds(Kind::Legend(ui.mode),ui.size,[w-width-45.,top,width,height])
}

struct Controls<'a,'b> {
    ui: &'a Ui<'b>,
    m: &'a mut Mesh,
    text: &'a mut Mesh,
    hits: &'a mut Vec<Hit>,
}

impl Controls<'_, '_> {
    // A read-only 26px row. Keep the quantity and its unit together; split
    // the explanation at its natural boundary before shrinking the quantity.
    fn note(&mut self, [x,y,w,_]: Rect, value:&str, scope:&str, detail:&str, ink:[u8;4]) {
        let skin=self.ui.formal.skin;
        let p=skin1900::palette();
        let vw=skin.width(value,0);
        let note=format!("{scope} · {detail}");
        let run=skin.width(&note,0);
        let stacked=vw+run+20.>w;
        let nw=if stacked {skin.width(scope,7).max(skin.width(detail,7))} else {run};
        let scale=((w-20.)/(vw+nw).max(1.)).min(1.);
        let split=(x+(w+(vw-nw)*scale)*0.5).round();
        self.m.rect(split,y+4.,1.,18.,p.line);
        skin.tab_label(self.text,value,[x,y,split-x-4.,26.],p.ivory);
        if stacked {
            let room=x+w-split-9.;
            let factor=(room/(nw+1.)).min(1.);
            for (i,line) in [scope,detail].into_iter().enumerate() {
                let left=split+6.+(room-skin.width(line,7)*factor)*0.5;
                skin.text_scaled(self.text,line,7,[left,y-2.+12.*i as f32+7.*(1.-factor),room],ink,factor,false);
            }
        } else {
            skin.tab_label(self.text,&note,[split+4.,y,x+w-split-4.,26.],ink);
        }
    }

    fn tab(&mut self, area: Rect, label: &str, action: Action, active: bool) {
        let p = skin1900::palette();
        skin1900::button_state(self.m,area,active,true,crate::lobby::contains(area,self.ui.formal.cursor));
        self.ui.formal.skin.tab_label(self.text,label,area,if active {p.gold} else {p.ivory});
        self.hits.push(Hit {area, action});
    }

    fn header(&mut self, kind: Kind, area: Rect, label: &str, close: Choice) {
        let [x,y,w,_] = area;
        self.hits.push(Hit {area,action:Action::Floating(kind)});
        skin1900::panel(self.m,area);
        self.ui.formal.skin.text(self.text,label,0,[x+14.,y+10.],w-62.,skin1900::palette().gold);
        close_button(self.m,self.hits,[x+w-10.,y+6.],choose(close));
        skin1900::rule(self.m,x+12.,y+36.,w-24.);
    }

    fn pages(&mut self, [x,y,w,h]: Rect, index: usize, count: usize, choice: fn(usize)->Choice) {
        let last = count.saturating_sub(1);
        let prev = index.saturating_sub(1);
        let next = (index+1).min(last);
        for (left,label,target) in [(x,"<<",0),(x+39.,"<",prev),(x+w-75.,">",next),(x+w-36.,">>",last)] {
            self.tab([left,y,36.,h],label,choose(choice(target)),false);
        }
        let label = format!("{} / {}",index+1,count.max(1));
        self.ui.formal.skin.tab_label(self.text,&label,[x+76.,y,w-152.,h],skin1900::palette().ivory);
    }
}

pub(super) fn selector(ui: &Ui<'_>, m: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    let a = &ui.thematic.atlas;
    let skin = ui.formal.skin;
    let mut c = Controls {ui,m,text,hits};
    let Directory {area,columns,divider,entries} = directory(ui);
    let [x,y,w,height] = area;
    let x=x+13.;
    let w=w-26.;
    let half=(w-6.)*0.5;
    let row=|i:usize,top:f32,pitch:f32| [x+(i%2) as f32*(half+6.),y+top+(i/2) as f32*pitch,half,pitch-4.];
    if a.picking {
        c.header(Kind::Atlas,area,skin.choose("外交参照政府","Reference government"),Choice::Governments);
        let count = a.governments.len().div_ceil(ROSTER_PAGE);
        let page = a.roster_page.min(count.saturating_sub(1));
        let start=page*ROSTER_PAGE;
        for (i,(key,label)) in a.governments.iter().skip(start).take(ROSTER_PAGE).enumerate() {
            c.tab(row(i,45.,35.),label,choose(Choice::Government(start+i)),a.reference.as_ref()==Some(key));
        }
        c.pages([x,y+296.,w,29.],page,count,Choice::RosterPage);
        c.tab([x,y+334.,w,31.],skin.choose("返回专题目录","Back to atlas"),choose(Choice::Governments),false);
        return;
    }
    let root=a.root.unwrap_or(ui.mode);
    let (zh,en)=root_label(root);
    let title = format!("{} · {}", skin.choose(zh,en), skin.choose("专题目录","Atlas"));
    c.header(Kind::Atlas,area,&title,Choice::Toggle);
    let group=a.section.filter(|g|g.root()==root);
    let span=(w+6.)/columns as f32;
    for (i,g) in Group::ALL.iter().copied().filter(|g|g.root()==root).enumerate() {
        let rect=[x+(i%columns) as f32*span,y+44.+(i/columns) as f32*32.,span-6.,28.];
        c.tab(rect,g.label(skin.english()),choose(Choice::Section(g)),group==Some(g));
    }
    let p=skin1900::palette();
    let top=y+divider;
    skin1900::rule(c.m,x,top,w);
    if let Some(group)=group {
        let label=format!("{} · {}",group.label(skin.english()),skin.choose("专题","Layers"));
        skin.tab_label(c.text,&label,[x,top+3.,w,24.],p.gold);
        for (i,entry) in Entry::all().filter(|e|e.group()==group).enumerate() {
            let active=match entry {
                Entry::District(t)=>a.selected==Some(t), Entry::Resources=>ui.resources.open,
                Entry::Unrest=>ui.thematic.layer(ui.mode).is_some(),
                Entry::Network(lens)=>ui.mode==Mode::Economic && ui.logistics.lens()==lens && !ui.resources.open,
                Entry::Supply=>ui.mode==Mode::Military && !ui.formal.hud.military_grid,
                Entry::Deployment=>ui.mode==Mode::Military && ui.formal.hud.military_grid,
            };
            let mut area=row(i,divider+28.,30.);
            if i+1==entries && entries%2==1 {
                area[2]=w;
            }
            let [left,up,b,h]=area;
            let hovered=crate::lobby::contains(area,ui.formal.cursor);
            if active || hovered {
                skin1900::button_state(c.m,area,active,true,hovered);
            } else {
                c.m.rect(left,up,b,h,p.shade);
                c.m.rect(left,up+h-1.,b,1.,p.line);
            }
            skin.tab_label(c.text,entry.title(skin.english()),area,if active {p.gold} else {p.ivory});
            c.hits.push(Hit {area,action:Action::Catalog(entry)});
        }
    } else {
        skin.tab_label(c.text,skin.choose("选择分类查看专题","Choose a category to see its layers"),
            [x,top+3.,w,26.],p.muted);
    }
    c.tab([x,y+height-41.,w,28.],skin.choose("返回当前主图","Show base map"),Action::Mode(root),false);
}

pub(super) fn legend(ui: &Ui<'_>, world:&crate::world::World, sheet: &Sheet, m: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    let a = &ui.thematic.atlas;
    let skin = ui.formal.skin;
    let p = skin1900::palette();
    let mut c = Controls {ui,m,text,hits};
    let area @ [x,y,w,_] = legend_rect(ui,sheet);
    let market_points = sheet.topic==Topic::Markets && sheet.charted.len()>PER_PAGE && !world.atlas_anchors.is_empty();
    let sparse=sheet.mapped>0 && sheet.missing>sheet.mapped/2;
    let info_ink=if sparse {p.ivory} else {p.muted};
    c.header(Kind::Legend(ui.mode),area,sheet.topic.title(skin.english()),Choice::Clear);
    if market_points {
        let title_width=skin.width(sheet.topic.title(skin.english()),0);
        let caption=if a.isolate.is_some() {skin.choose("屏内代表点数 · 含其他档","All anchors in view")}
            else {skin.choose("屏内政区代表点数","District anchors in view")};
        skin.tab_label(c.text,caption,
            [x+20.+title_width,y+6.,w-66.-title_width,26.],p.muted);
    } else if sparse && a.isolate.is_none() {
        // Filtered-out records can also be grey. Explain unfiltered fills only.
        let title_width=skin.width(sheet.topic.title(skin.english()),0);
        let room=w-66.-title_width;
        let note=skin.choose("灰色缺测","Grey: missing");
        let detail=skin.choose("灰色缺测 · 非低值","Grey: missing, not low");
        let note=if sheet.range.is_some() && skin.width(detail,0)+4.<=room {detail} else {note};
        if skin.width(note,0)+4.<=room {
            skin.tab_label(c.text,note,[x+20.+title_width,y+6.,room,26.],p.ivory);
        }
    }
    let x=x+12.;
    let w=w-24.;
    let source = sheet.topic.source(skin.english());
    let scope=if world.atlas_anchors.is_empty() {skin.choose("档案","Registry")} else {skin.choose("全球","Global")};
    let source_line = if sheet.topic.geography() {
        format!("{source} · 1900")
    } else { format!("{source} · {}", sheet.date) };
    let info = match &sheet.range {
        Some(range) if !matches!(sheet.charted.as_slice(), [i] if sheet.bands[*i].label == *range) =>
            format!("{scope}{} · {range}",skin.choose("有记录区"," reported range")),
        _ if sheet.mapped > 0 => format!("{scope}{} {} / {}{}",
            skin.choose("有记录", " reports"), sheet.mapped.saturating_sub(sheet.missing),
            sheet.mapped,skin.choose(" 区", " districts")),
        _ => format!("{scope} · {}",skin.choose("统计范围未定","Scope unavailable")),
    };
    let mut order=sheet.charted.clone();
    let mut visible=Vec::new();
    if order.len()>PER_PAGE {
        let projection=ui.camera.point_projection(ui.size);
        let [width,height]=ui.size.map(f64::from);
        visible.resize(sheet.bands.len(),0usize);
        for (anchor,row) in world.atlas_anchors.iter().zip(&sheet.rows) {
            let (Some(point), Some(row)) = (anchor,row) else {continue;};
            if let Some([px,py])=projection.project(*point) {
                if px>=0. && px<width && py>=0. && py<height {visible[row.band]+=1;}
            }
        }
        order.sort_by_key(|&i|std::cmp::Reverse(visible[i]));
    }
    if let Some((band,n)) = a.isolate.filter(|_| market_points).and_then(|id|sheet.bands.get(id).zip(visible.get(id))) {
        // Fit all three lines above the first swatch without shifting page controls.
        let label = format!("{} · {} · {n}", skin.choose("已选", "Selected"), band.label);
        for (i, (line, ink)) in [(&source_line, p.ivory), (&info, info_ink)]
            .into_iter().enumerate() {
            let run = skin.width(line, 0);
            let scale = ((w - 4.) / (run + 1.)).min(0.83);
            skin.text_scaled(c.text, line, 0,
                [x + (w - run * scale) * 0.5, y + 38. + 16. * i as f32, w], ink, scale, false);
        }
        // Keep the selection key beside its text, separate from the clickable column.
        let run = skin.width(&label, 0);
        let scale = ((w - 34.) / (run + 1.)).min(0.92);
        let left = x + (w - 30. - run * scale) * 0.5;
        c.m.rect(left, y+71., 24., 16., p.gold);
        c.m.rect(left+1., y+72., 22., 14., p.shade);
        c.m.rect(left+1., y+72., 22., 14., band.color);
        skin.text_scaled(c.text, &label, 0,
            [left+30., y+69.+10.*(1.-scale), w-30.], p.gold, scale, false);
    } else {
        skin.tab_label(c.text,&source_line,[x,y+40.,w,22.],p.ivory);
        skin.tab_label(c.text,&info,[x,y+63.,w,22.],info_ink);
    }
    let mut top=y+91.;
    if sheet.topic.diplomatic() {
        let name = sheet.reference.as_deref().unwrap_or(skin.choose("选择政府","Choose government"));
        let label = format!("{} · {name}",skin.choose("参照","Reference"));
        c.tab([x,top,w,29.],&label,choose(Choice::Governments),a.picking);
        top+=33.;
    }
    let count = sheet.charted.len().div_ceil(PER_PAGE);
    let page = a.legend_page.min(count.saturating_sub(1));
    let start = page*PER_PAGE;
    let selection_page=a.isolate.and_then(|id|order.iter().position(|&i|i==id))
        .map(|i|i/PER_PAGE);
    if let Some(span)=numeric_span(sheet) {
        order.clear();
        order.extend(span);
    }
    let mut zero_in_view=false;
    for i in order.into_iter().skip(start).take(PER_PAGE) {
        let band=&sheet.bands[i];
        let area=[x,top,w,26.];
        if sheet.range.is_some() && !sheet.charted.contains(&i) {
            // Use the absent swatch's space for the interval. Neither column is clickable.
            let interval=band.label.replace(" – <","–<").replace(" – ","–");
            let status=format!("{scope}{}",skin.choose("无记录"," · no records"));
            c.note(area,&interval,&status,skin.choose("不可选","Disabled"),p.muted);
            top+=29.;
            continue;
        }
        let selected=a.isolate==Some(i);
        if selected || crate::lobby::contains(area,ui.formal.cursor) {skin1900::button(c.m,area,selected,true);}
        let ink=if selected {p.gold} else if a.isolate.is_some() {p.muted} else {p.ivory};
        if sheet.within_band {
            // One continuous swatch still selects the original full interval.
            let strip = (w * 0.27).min(76.);
            for step in 0..24 {
                let color = crate::thematic_map::atlas::band_shade(band.color, f64::from(step) / 23.);
                let left = (strip * step as f32 / 24.).round();
                let right = (strip * (step+1) as f32 / 24.).round();
                c.m.rect(x+4.+left,top+5.,right-left,16.,color);
            }
            let label = format!("{} · {}", band.label,
                skin.choose("色深值高", "Darker is higher"));
            skin.tab_label(c.text,&label,[x+strip+9.,top,w-strip-10.,26.],ink);
        } else {
            if market_points && a.isolate.is_some() && !selected && ui.camera.mpp>=crate::flag_territory::FLAG_START_MPP {
                // Retain the category key beside the fill actually used on the map.
                c.m.rect(x+4.,top+5.,8.,16.,band.color);
                c.m.rect(x+13.,top+5.,14.,16.,FILTERED);
            } else {
                if selected && market_points {c.m.rect(x+3.,top+4.,25.,18.,p.gold);}
                c.m.rect(x+4.,top+5.,23.,16.,band.color);
            }
        }
        if market_points {
            let n=visible[i];
            zero_in_view |= n==0;
            let number=n.to_string();
            let gutter=(skin.width(&number,0)+13.).max(32.);
            skin.tab_label(c.text,&band.label,[x+31.,top,w-32.-gutter,26.],ink);
            c.m.rect(x+w-gutter,top+5.,1.,16.,p.line);
            skin.text_scaled(c.text,&number,0,[x+w-5.,top+3.,gutter-9.],
                if n==0 && !selected {p.muted} else {ink},1.,true);
        } else if !sheet.within_band {
            skin.tab_label(c.text,&band.label,[x+31.,top,w-32.,26.],ink);
        }
        c.hits.push(Hit{area,action:choose(Choice::Isolate(i))});
        top+=29.;
    }
    if count>1 {
        c.pages([x,top,w,28.],page,count,Choice::LegendPage);
        top+=33.;
    }
    // Consume at most the three spare pixels below the final filter hit.
    if count<=1 {top-=(top+65.-(y+area[3])).clamp(0.,3.);}
    let missing_color = if a.isolate.is_some() { MISSING_FILTERED } else { UNKNOWN };
    if sparse {c.m.rect(x,top+1.,w,23.,skin1900::alpha(p.shade,156));}
    c.m.rect(x+4.,top+5.,23.,16.,missing_color);
    if sheet.missing>0 {
        c.m.line([x+8.,top+19.],[x+23.,top+7.],3.,p.shade);
        c.m.line([x+8.,top+19.],[x+23.,top+7.],1.5,p.ivory);
    }
    let occupation=sheet.topic==Topic::Occupied && sheet.missing>0;
    if sheet.mapped>0 && !sheet.charted.is_empty() && (occupation || zero_in_view) {
        let value=format!("{}/{}{}",sheet.missing,sheet.mapped,skin.choose(" 区"," districts"));
        let status=format!("{scope}{}",skin.choose("缺测"," missing"));
        let detail=if occupation {skin.choose("占领状态未知","Occupation unknown")}
            else {skin.choose("0 表示屏内无代表点","0 = no anchors in view")};
        c.note([x+31.,top,w-32.,26.],&value,&status,detail,info_ink);
    } else {
        let missing=if sheet.mapped==0 {
            format!("{scope} · {} —",skin.choose("缺测区","Missing"))
        } else if sheet.charted.is_empty() {
            format!("{scope} · {} {}{}",skin.choose("无记录","No records in"),sheet.mapped,skin.choose(" 区"," districts"))
        } else {
            format!("{scope}{} {} / {}{}",skin.choose("缺测"," missing"),sheet.missing,sheet.mapped,skin.choose(" 区"," districts"))
        };
        skin.tab_label(c.text,&missing,[x+31.,top,w-32.,25.],info_ink);
    }
    skin1900::rule(c.m,x,top+26.,w);
    let page_tip;
    let tip=if sheet.mapped==0 {
        skin.choose("暂无可统计政区","No districts in scope")
    } else if sheet.charted.is_empty() {
        sheet.unavailable
    } else if ui.camera.mpp<crate::flag_territory::FLAG_START_MPP {
        skin.choose("缩小地图显示政区底色","Zoom out for district fills")
    } else if let Some(target)=selection_page.filter(|&target|market_points && target!=page) {
        page_tip=if skin.english() {format!("Others grey · reselect on p. {} to clear",target+1)}
            else {format!("其他档灰显 · 第 {} 页再点取消",target+1)};
        page_tip.as_str()
    } else if market_points && a.isolate.is_some() {
        skin.choose("其他档灰显 · 再点所选色块取消","Others grey · reselect to clear")
    } else if a.isolate.is_some() {
        skin.choose("其他档 · 再点所选色块取消","Other bands · reselect to reset")
    } else if sheet.within_band {
        skin.choose("同档内按全球范围着色 · 点色块筛选","One band · global range · click to filter")
    } else if sheet.charted.len()==1 {
        skin.choose("有记录的政区均为同一档","One band across reported districts")
    } else if matches!(sheet.topic,Topic::Markets|Topic::Capacity) {
        skin.choose("市集章大小表示能力指数 · 点色块筛选","Size shows capacity · click to filter")
    } else {
        skin.choose("点色块筛选 · 悬停政区查值","Click to filter · hover districts for values")
    };
    let inset = if a.isolate.is_some() && ui.camera.mpp >= crate::flag_territory::FLAG_START_MPP {
        c.m.rect(x+4.,top+31.,23.,16.,FILTERED);
        31.
    } else { 0. };
    skin.tab_label(c.text,tip,[x+inset,top+29.,w-inset,22.],p.gold);
}
