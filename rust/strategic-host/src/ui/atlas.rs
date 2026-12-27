//! The selector and its key use the ordinary floating window stack. Every swatch
//! is backed by the same sheet as the district table in the renderer.
use super::{Action, Hit, Mesh, Mode, Ui, floating::Kind};
use crate::{formal_ui::close_button, skin1900, thematic_map::{Command, atlas::{Choice, Topic, Sheet, SECTIONS, UNKNOWN, FILTERED, MISSING_FILTERED}}};
use wwo_map_lab::thematic_overlays::ThematicLayer;

type Rect = [f32; 4];
const PER_PAGE: usize = 6;
const ROSTER_PAGE: usize = 14;

fn choose(choice: Choice) -> Action { Action::Thematic(Command::Atlas(choice)) }

pub(super) fn button_rect([width,height]: [u32;2]) -> Rect {
    let w = width as f32;
    if width >= 1160 {
        [w*0.5 + (w*0.056).clamp(52.,78.) + 76., height as f32-47., 113., 36.]
    } else {
        [w*0.5-55.,height as f32-118.,110.,35.]
    }
}

pub(super) fn selector_rect(ui: &Ui<'_>) -> Rect {
    let [w,h] = ui.size.map(|v| v as f32);
    let width = (w-20.).clamp(300.,416.);
    ui.formal.hud.floating.bounds(Kind::Atlas,ui.size,[(w-width)*0.5,(h-378.)*0.46,width,378.])
}

pub(super) fn legend_rect(ui: &Ui<'_>, sheet: &Sheet) -> Rect {
    let [w,h] = ui.size.map(|v| v as f32);
    let width = (w-54.).clamp(206.,282.);
    let mut height = 150. + sheet.charted.len().min(PER_PAGE) as f32 * 29.;
    if sheet.topic.diplomatic() { height+=33.; }
    if sheet.charted.len()>PER_PAGE { height+=33.; }
    ui.formal.hud.floating.bounds(Kind::Legend(ui.mode),ui.size,[w-width-45.,112f32.min(h-height-90.),width,height])
}

struct Controls<'a,'b> {
    ui: &'a Ui<'b>,
    m: &'a mut Mesh,
    text: &'a mut Mesh,
    hits: &'a mut Vec<Hit>,
}

impl Controls<'_, '_> {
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

pub(super) fn button(ui: &Ui<'_>, m: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    let a = &ui.thematic.atlas;
    let skin = ui.formal.skin;
    let mut c = Controls {ui,m,text,hits};
    c.tab(button_rect(ui.size),skin.choose("专题地图","Map atlas"),choose(Choice::Toggle),a.open || a.selected.is_some());
}

pub(super) fn selector(ui: &Ui<'_>, m: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    let a = &ui.thematic.atlas;
    let skin = ui.formal.skin;
    let mut c = Controls {ui,m,text,hits};
    let area @ [x,y,w,_] = selector_rect(ui);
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
    c.header(Kind::Atlas,area,skin.choose("专题地图","Map atlas"),Choice::Toggle);
    use crate::transport_scene::logistics::network::Lens;
    let network=ui.mode==Mode::Economic && ui.logistics.lens()!=Lens::Freight;
    let fourth=(w-15.)/4.;
    for (i,(mode,zh,en)) in [(Mode::Geographic,"地理","Terrain"),(Mode::Political,"政治","Political"),
        (Mode::Economic,"经济物流","Logistics"),(Mode::Military,"军事","Military")].into_iter().enumerate() {
        c.tab([x+i as f32*(fourth+5.),y+45.,fourth,31.],skin.choose(zh,en),Action::Mode(mode),
            mode==ui.mode && !network && !ui.resources.open && a.selected.is_none() && ui.thematic.layer(ui.mode).is_none());
    }
    let third=(w-10.)/3.;
    skin1900::rule(c.m,x,y+84.,w);
    for (i,&(zh,en)) in SECTIONS.iter().enumerate() {
        c.tab([x+(i%3) as f32*(third+5.),y+93.+(i/3) as f32*34.,third,30.],
            skin.choose(zh,en),choose(Choice::Section(i)),a.section==i);
    }
    skin1900::rule(c.m,x,y+166.,w);
    for (i,&topic) in Topic::ALL.iter().filter(|topic|topic.section()==a.section).enumerate() {
        c.tab(row(i,175.,36.),topic.title(skin.english()),choose(Choice::Read(topic)),a.selected==Some(topic));
    }
    skin1900::rule(c.m,x,y+324.,w);
    let slot=(w-16.)/5.;
    let footer=|i:f32|[x+i*(slot+4.),y+334.,slot,31.];
    c.tab(footer(0.),skin.choose("交通网络","Routes"),choose(Choice::Network(Lens::Routes)),network);
    c.tab(footer(1.),skin.choose("市场分布","Markets"),choose(Choice::Read(Topic::Markets)),a.selected==Some(Topic::Markets));
    c.tab(footer(2.),skin.choose("资源分布","Resources"),choose(Choice::Resources),ui.resources.open);
    c.tab(footer(3.),skin.choose("动荡","Unrest"),
        Action::Thematic(Command::Select(ThematicLayer::Unrest)),ui.thematic.layer(ui.mode).is_some());
    c.tab(footer(4.),skin.choose("清除专题","Clear"),choose(Choice::Clear),false);
}

pub(super) fn legend(ui: &Ui<'_>, world:&crate::world::World, sheet: &Sheet, m: &mut Mesh, text: &mut Mesh, hits: &mut Vec<Hit>) {
    let a = &ui.thematic.atlas;
    let skin = ui.formal.skin;
    let p = skin1900::palette();
    let mut c = Controls {ui,m,text,hits};
    let area @ [x,y,w,_] = legend_rect(ui,sheet);
    c.header(Kind::Legend(ui.mode),area,sheet.topic.title(skin.english()),Choice::Clear);
    let x=x+12.;
    let w=w-24.;
    let source = sheet.topic.source(skin.english());
    let scope=if world.atlas_anchors.is_empty() {skin.choose("档案","Registry")} else {skin.choose("全球底图","Base map")};
    let source_line = if sheet.range.is_some() { format!("{source} · {}", sheet.date) } else { source.to_owned() };
    skin.tab_label(c.text,&source_line,[x,y+40.,w,22.],p.ivory);
    let info = match &sheet.range {
        Some(range)=>{
            let coverage = if world.atlas_anchors.is_empty() { skin.choose("档案有记录区","Reported districts") }
                else { skin.choose("全球有记录区","Global reported districts") };
            format!("{coverage} · {range}")
        }
        None if sheet.mapped > 0 => format!("{} · {} {}{}", sheet.date,
            skin.choose("有记录", "Reported"), sheet.mapped.saturating_sub(sheet.missing),
            skin.choose("区", " districts")),
        None=>sheet.date.clone(),
    };
    skin.tab_label(c.text,&info,[x,y+63.,w,22.],p.muted);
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
    let mut order=sheet.charted.clone();
    if order.len()>PER_PAGE {
        let projection=ui.camera.point_projection(ui.size);
        let [width,height]=ui.size.map(f64::from);
        let mut visible=vec![0usize;sheet.bands.len()];
        for (anchor,row) in world.atlas_anchors.iter().zip(&sheet.rows) {
            let (Some(point), Some(row)) = (anchor,row) else {continue;};
            if let Some([px,py])=projection.project(*point) {
                if px>=0. && px<width && py>=0. && py<height {visible[row.band]+=1;}
            }
        }
        order.sort_by_key(|&i|std::cmp::Reverse(visible[i]));
    }
    for i in order.into_iter().skip(start).take(PER_PAGE) {
        let band=&sheet.bands[i];
        let area=[x,top,w,26.];
        let selected=a.isolate==Some(i);
        if selected || crate::lobby::contains(area,ui.formal.cursor) {skin1900::button(c.m,area,selected,true);}
        c.m.rect(x+4.,top+5.,23.,16.,band.color);
        let ink=if selected {p.gold} else if a.isolate.is_some() {p.muted} else {p.ivory};
        skin.tab_label(c.text,&band.label,[x+31.,top,w-32.,26.],ink);
        c.hits.push(Hit{area,action:choose(Choice::Isolate(i))});
        top+=29.;
    }
    if count>1 {
        c.pages([x,top,w,28.],page,count,Choice::LegendPage);
        top+=33.;
    }
    let missing_color = if a.isolate.is_some() { MISSING_FILTERED } else { UNKNOWN };
    c.m.rect(x+4.,top+5.,23.,16.,missing_color);
    let missing=if sheet.mapped==0 {
        format!("{scope} · {} —",skin.choose("缺测区","Missing"))
    } else {
        format!("{scope} · {} {}/{}",skin.choose("缺测区","Missing"),sheet.missing,sheet.mapped)
    };
    skin.tab_label(c.text,&missing,[x+31.,top,w-32.,25.],p.muted);
    skin1900::rule(c.m,x,top+26.,w);
    let tip=if sheet.mapped==0 {
        skin.choose("暂无可统计政区","No districts in scope")
    } else if sheet.charted.is_empty() {
        sheet.unavailable
    } else if ui.camera.mpp<crate::flag_territory::FLAG_START_MPP {
        skin.choose("缩小地图显示政区底色","Zoom out for district fills")
    } else if a.isolate.is_some() {
        skin.choose("未选档 · 再点选中档取消","Filtered out · click again to reset")
    } else if sheet.charted.len()==1 {
        skin.choose("有记录的政区均为同一档","One band across reported districts")
    } else if matches!(sheet.topic,Topic::Markets|Topic::Capacity) {
        skin.choose("市集章大小按能力指数 · 点色阶筛选","Symbol size = capacity · filter by color")
    } else {
        skin.choose("仅列有记录档 · 点击筛选 · 悬停查值","Reported bands · click to filter · hover for values")
    };
    let inset = if a.isolate.is_some() && ui.camera.mpp >= crate::flag_territory::FLAG_START_MPP {
        c.m.rect(x+4.,top+31.,23.,16.,FILTERED);
        31.
    } else { 0. };
    skin.tab_label(c.text,tip,[x+inset,top+29.,w-inset,22.],p.gold);
}
