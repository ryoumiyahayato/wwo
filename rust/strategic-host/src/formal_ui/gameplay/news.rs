//! The newspaper and crisis desk read the live world; decisions use the player gateway.
use super::{act, panel, Control as DeskControl, Desk, Display, Drawer, List, BRASS, FACE, IVORY, MUTED};
use crate::{overlay::Mesh, ui::Hit, ui_layout::Layout, world::World};
use std::{cell::{Cell, RefCell}, collections::BTreeSet, io};
use wwo_map_lab::formal_bootstrap::{
    dynamic_crises::{CrisisKind, Decision, Occurrence, PlayerCrisisOption, Scope},
    telegraph::{DispatchQuery, Importance, Section, TelegraphDispatch},
    InitialWorld,
};

#[derive(Clone, Copy)]
pub(crate) enum Control {
    Section(Option<Section>),
    Read(u64),
    Locate(u64),
    ArticleScroll(i32),
    OpenCrisis(u64),
    LocateCrisis(u64),
    Share(u16),
    Prepare(u64, usize),
    Confirm,
    Cancel,
    Later,
}

struct Prepared {
    crisis: u64,
    index: usize,
    option: PlayerCrisisOption,
}

#[derive(Default)]
struct ArticleCache {
    key: Option<(u64, i64, u32, u64)>,
    lines: Vec<(String, usize, [u8;4])>,
}
#[derive(Default)]
struct OptionsCache {
    key: Option<(u64, i64, u16, u64, u64, bool)>,
    options: Vec<PlayerCrisisOption>,
}

pub(crate) struct State {
    pub section: Option<Section>,
    pub selected: Option<u64>,
    pub article_offset: usize,
    pub share_bp: u16,
    pub revision: u64,
    article_rows: Cell<usize>,
    article_visible: Cell<usize>,
    headline_rows: Cell<usize>,
    headline_visible: Cell<usize>,
    article_cache: RefCell<ArticleCache>,
    options_cache: RefCell<OptionsCache>,
    read: BTreeSet<u64>,
    deferred: BTreeSet<u64>,
    crisis: Option<u64>,
    prepared: Option<Prepared>,
}
impl Default for State {
    fn default() -> Self {
        Self { section: None, selected: None, article_offset: 0, share_bp: 2500,
            revision: 0, article_rows: Cell::new(0), article_visible: Cell::new(0),
            headline_rows: Cell::new(0), headline_visible: Cell::new(0),
            article_cache: RefCell::default(), options_cache: RefCell::default(),
            read: BTreeSet::new(), deferred: BTreeSet::new(), crisis: None, prepared: None }
    }
}

const SECTIONS: [(Option<Section>, &str); 6] = [
    (None, "全部"), (Some(Section::Diplomacy), "外交"), (Some(Section::Economy), "商情"),
    (Some(Section::Military), "军情"), (Some(Section::Science), "科工"), (Some(Section::Society), "社会"),
];
fn section_name(section: Section) -> &'static str {
    match section { Section::Diplomacy => "外交", Section::Economy => "商情", Section::Military => "军情",
        Section::Science => "科工", Section::Society => "社会" }
}
pub(crate) fn crisis_name(kind: CrisisKind) -> &'static str {
    match kind { CrisisKind::Famine => "饥荒", CrisisKind::GeneralStrike => "总罢工",
        CrisisKind::BankingPanic => "金融挤兑", CrisisKind::IndustrialMonopoly => "工业垄断",
        CrisisKind::TechFirstBreakthrough => "科技首报", CrisisKind::RevolutionaryUpheaval => "革命动荡" }
}

pub(crate) fn unread(state: &State, world: &InitialWorld) -> usize {
    world.world_telegraph().query(DispatchQuery::default()).filter(|r| !state.read.contains(&r.dispatch_id)).count()
}
pub(crate) fn active_crises(world: &InitialWorld) -> usize { world.active_dynamic_crises().count() }
pub(crate) fn headlines(world: &InitialWorld) -> impl Iterator<Item = &TelegraphDispatch> {
    world.world_telegraph().query(DispatchQuery::default())
        .filter(|r| r.importance == Importance::Headline).take(2)
}

pub(crate) fn ticker(display: &Display<'_>, world: &InitialWorld, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
    let [x,y,w,h]=Layout::new(display.size).ticker;
    panel(m,[x,y,w,h],[15,25,34,218]);
    display.skin.text(t,"电讯快讯",0,[x+12.,y+7.],84.,BRASS);
    hits.push(Hit { area:[x,y,w,h], action:act(DeskControl::Open(Drawer::Telegraph)) });
    if !world.can_read_opening_language() {
        display.skin.text(t,"尚不能阅读书面电讯",0,[x+100.,y+7.],w-112.,MUTED); return;
    }
    let mut rows=headlines(world);
    if let Some(row)=rows.next() {
        display.skin.text(t,&row.title,0,[x+100.,y+7.],w-112.,IVORY);
        if h>=45. {
            if let Some(second)=rows.next() { display.skin.text(t,&second.title,0,[x+100.,y+29.],w-112.,MUTED); }
            else { display.skin.text(t,"点击展开世界电讯报",0,[x+100.,y+29.],w-112.,MUTED); }
        }
    } else {
        display.skin.text(t,"今日尚未收到头条电讯",0,[x+100.,y+7.],w-112.,MUTED);
    }
}

pub(crate) fn modal_id(state: &State, world: &InitialWorld) -> Option<u64> {
    if !world.can_read_opening_language() { return None; }
    state.crisis.filter(|id| world.dynamic_crisis_log().iter().any(|r| r.id == *id))
        .or_else(|| world.active_dynamic_crises().find(|r| r.choice.is_none()
            && r.signal.kind != CrisisKind::TechFirstBreakthrough && !state.deferred.contains(&r.id)
            && world.player_crisis_disabled_reason(r.id).is_none()).map(|r| r.id))
}

/// Escape first dismisses confirmation, then postpones this card only.
pub(crate) fn dismiss(state: &mut State, world: &InitialWorld) -> bool {
    if state.prepared.take().is_some() { state.revision = state.revision.wrapping_add(1); return true; }
    let Some(id) = modal_id(state, world) else { return false; };
    state.deferred.insert(id);
    state.crisis = None;
    state.revision = state.revision.wrapping_add(1);
    true
}

fn dispatch(world: &InitialWorld, id: u64) -> Option<&TelegraphDispatch> {
    world.world_telegraph().query(DispatchQuery::default()).find(|r| r.dispatch_id == id)
}
fn district_point(map: &World, id: wwo_map_lab::administrative::AdminId) -> Option<[f64; 2]> {
    let area = map.admin.get(map.fixed_admin_index(id)?)?;
    let [west, south, east, north] = area.bounds;
    Some([(west + (east-west).rem_euclid(360.) * 0.5 + 180.).rem_euclid(360.) - 180., (south+north)*0.5])
}
fn place_point(world: &InitialWorld, map: &World, id: &str) -> Option<[f64; 2]> {
    let id = id.strip_prefix("market:center:").unwrap_or(id);
    map.places.iter().find(|p| p.id == id).map(|p| p.coordinates)
        .or_else(|| world.transport().node_coordinates(id))
}
fn news_point(world: &InitialWorld, map: &World, row: &TelegraphDispatch) -> Option<[f64; 2]> {
    row.locations.iter().find_map(|id| place_point(world, map, id))
        .or_else(|| row.districts.iter().find_map(|&id| district_point(map, id)))
        .or_else(|| row.polity.as_deref().and_then(|id| map.polities.iter().find(|p| p.id == id)).map(|p| p.capital_coordinates))
}
fn crisis_point(world: &InitialWorld, map: &World, row: &Occurrence) -> Option<[f64; 2]> {
    row.signal.center.as_deref().and_then(|id| place_point(world, map, id))
        .or_else(|| match row.signal.scope { Scope::District(id) => district_point(map, id), _ => None })
        .or_else(|| match &row.signal.scope {
            Scope::Bank(id) | Scope::Government(id) => world.organization(id).and_then(|o| place_point(world,map,&o.place)),
            _ => None,
        })
}
fn scope_name(display: &Display<'_>, world: &InitialWorld, map: &World, row: &Occurrence) -> String {
    let name = match &row.signal.scope {
        Scope::District(id) => map.fixed_admin_index(*id).map(|i| display.skin.division_name(&map.admin[i]).to_owned()).unwrap_or_else(|| "受影响政区".into()),
        Scope::Bank(id) | Scope::Government(id) => world.organization_display_name(id, false),
        Scope::Technology(id) => wwo_map_lab::display_names::entity_or("technologies", id,
            world.technologies().get(id).map_or("", |t| t.name.as_str()), false),
        Scope::Commodity { good, .. } => world.macro_economy().commodity_info(good).map_or("受影响商品", |c| c.0).to_owned(),
    };
    if name.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) && !name.contains('_') && !name.contains(':') {
        name
    } else { "受影响地区".into() }
}
fn crisis_summary(row: &Occurrence) -> String {
    let i = &row.signal.indicators;
    match row.signal.kind {
        CrisisKind::Famine => format!("触发时：粮食可支撑 {:.1} 日，食价指数 {:.0}%，营养满足 {:.0}%。", i.stock_days, i.price_bp as f64/100., i.nutrition_bp as f64/100.),
        CrisisKind::GeneralStrike => format!("触发时：动荡 {:.0}%，实际工资 {:.0}%，近14日劳工行动 {} 次。", i.unrest_bp as f64/100., i.real_wage_bp as f64/100., i.labor_actions_14d),
        CrisisKind::BankingPanic => format!("触发时：不良贷款 {:.0}%，准备金覆盖 {:.0}%，企业破产 {} 家。", i.npl_bp as f64/100., i.reserve_cover_bp as f64/100., i.bankruptcies),
        CrisisKind::IndustrialMonopoly => format!("触发时：市场集中度 {:.0}%，食价指数 {:.0}%。", i.concentration_bp as f64/100., i.price_bp as f64/100.),
        CrisisKind::TechFirstBreakthrough => "最早研发成果已进入首报记录，科研声望与追赶信号由世界规则结算。".into(),
        CrisisKind::RevolutionaryUpheaval => format!("触发时：动荡 {:.0}%，战争疲惫 {:.0}%，激进思潮 {:.0}%。", i.unrest_bp as f64/100., i.war_exhaustion_bp as f64/100., i.radical_bp as f64/100.),
    }
}

pub(super) fn draw(display: &Display<'_>, list: &mut List, map: &World, world: &InitialWorld, events: bool) {
    if !world.can_read_opening_language() { list.note("当前人物尚不能阅读本国书面公报，可在人物页学习语言。"); return; }
    if !events {
        list.note("按分栏筛选电讯，点选标题阅读并定位。");
        for row in world.world_telegraph().query(DispatchQuery { section: display.hud.desk.news.section, ..Default::default() }) {
            list.button(&row.title, DeskControl::News(Control::Read(row.dispatch_id)));
        }
        return;
    }
    list.heading("动态危机");
    let mut any = false;
    for row in world.active_dynamic_crises() {
        any = true;
        let place = scope_name(display, world, map, row);
        list.button(format!("{} · {place}", crisis_name(row.signal.kind)), DeskControl::News(Control::OpenCrisis(row.id)));
        list.note(if row.choice.is_some() { "决定已提交，等待危机指标恢复" }
            else if world.player_crisis_disabled_reason(row.id).is_none() { "待你决策" } else { "当地政府处理中" });
    }
    if !any { list.note("当前没有活跃的动态危机"); }
    list.heading("历史事件");
    display.events(list, world);
}

fn button(display: &Display<'_>, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>, rect: [f32;4], label: &str, control: Control, active: bool) {
    display.desk_button(m, t, hits, rect, label, act(DeskControl::News(control)), active);
}

pub(crate) fn reader_layout(size: [u32;2]) -> crate::ui_layout::news::ReaderLayout {
    crate::ui_layout::news::ReaderLayout::new(size)
}

/// Headline and article columns each keep their own bounded scroll position.
pub(crate) fn scroll(desk: &mut Desk, size: [u32;2], point: [f64;2], steps: isize) -> bool {
    if desk.drawer != Drawer::Telegraph { return false; }
    let layout=reader_layout(size);
    if crate::ui_layout::contains(layout.article,point) {
        let max=desk.news.article_rows.get().saturating_sub(desk.news.article_visible.get());
        desk.news.article_offset=desk.news.article_offset.saturating_add_signed(steps).min(max);
    } else if crate::ui_layout::contains(layout.headlines,point) {
        let max=desk.news.headline_rows.get().saturating_sub(desk.news.headline_visible.get());
        desk.offset=desk.offset.saturating_add_signed(steps).min(max);
    } else { return crate::ui_layout::contains(layout.panel,point); }
    desk.news.revision=desk.news.revision.wrapping_add(1);
    true
}

pub(crate) fn reader(display: &Display<'_>, map: &World, world: &InitialWorld, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
    let layout = reader_layout(display.size);
    let state = &display.hud.desk.news;
    panel(m, layout.panel, FACE);
    display.skin.text(t, "1900 世界电讯报", 1, [layout.title[0],layout.title[1]],layout.title[2], IVORY);
    display.desk_button(m,t,hits,layout.close,"关闭",act(DeskControl::Open(Drawer::Closed)),false);
    for ((section,label),rect) in SECTIONS.into_iter().zip(layout.filters) { button(display,m,t,hits,rect,label,Control::Section(section),state.section==section); }
    if !world.can_read_opening_language() {
        display.skin.paragraph(t,"当前人物尚不能阅读本国书面公报，可在人物页学习语言。",0,layout.headlines,MUTED,1.); return;
    }
    let [lx,ly,lw,lh] = layout.headlines;
    m.rect(lx+lw+6.,ly,1.,lh,[92,94,84,180]);
    let visible = (lh/76.).floor().max(1.) as usize;
    let query = || DispatchQuery { section: state.section, ..Default::default() };
    let count = world.world_telegraph().query(query()).count();
    state.headline_rows.set(count);
    state.headline_visible.set(visible);
    state.article_rows.set(0);
    state.article_visible.set(0);
    let offset = display.hud.desk.offset.min(count.saturating_sub(1));
    if count==0 { display.skin.paragraph(t,"本栏尚未收到电讯。世界发生可报道事项后，将自动收录。",0,layout.headlines,MUTED,1.); }
    for (i,row) in world.world_telegraph().query(query()).skip(offset).take(visible).enumerate() {
        let y = ly+i as f32*76.;
        let rect=[lx,y,lw,70.];
        display.row(m,t,hits,rect,"",Some(act(DeskControl::News(Control::Read(row.dispatch_id)))),state.selected==Some(row.dispatch_id));
        let status=if state.read.contains(&row.dispatch_id) { "" } else { " · 未读" };
        display.skin.text(t,&format!("{} · {}{status}",section_name(row.section),row.date),0,[lx+8.,y+5.],lw-16.,MUTED);
        display.skin.paragraph(t,&row.title,0,[lx+8.,y+28.,lw-16.,38.],IVORY,0.95);
    }
    if offset>0 { display.desk_button(m,t,hits,layout.previous,"上一页",act(DeskControl::Scroll(offset.saturating_sub(visible))),false); }
    if offset+visible<count { display.desk_button(m,t,hits,layout.next,"下一页",act(DeskControl::Scroll(offset+visible)),false); }
    let [rx,ry,rw,rh]=layout.article;
    let Some(row)=state.selected.and_then(|id|dispatch(world,id)) else {
        display.skin.paragraph(t,"点选左栏标题阅读全文。\n\n电讯中的地点可直接定位到战略地图。",0,layout.article,MUTED,1.); return;
    };
    let mut cached=state.article_cache.borrow_mut();
    let key=(row.dispatch_id,row.day,rw.to_bits(),display.hud.desk.revision);
    if cached.key!=Some(key) {
        cached.key=Some(key);
        cached.lines.clear();
        cached.lines.extend(display.skin.wrapped_lines(&row.title,1,rw,1.).into_iter().map(|s|(s,1,IVORY)));
        cached.lines.push((format!("{}  ·  {}",row.date,row.dateline),0,BRASS));
        cached.lines.extend(display.skin.wrapped_lines(&row.summary,0,rw,1.).into_iter().map(|s|(s,0,IVORY)));
    }
    let article=&cached.lines;
    let row_h=28.; let capacity=((rh-72.)/row_h).floor().max(1.) as usize;
    state.article_rows.set(article.len());
    state.article_visible.set(capacity);
    let start=state.article_offset.min(article.len().saturating_sub(1));
    for (i,(s,font,color)) in article.iter().skip(start).take(capacity).enumerate() { display.skin.text(t,s,*font,[rx,ry+i as f32*row_h],rw,*color); }
    let bottom=ry+rh-62.;
    let link=[rx,bottom,rw,27.];
    if news_point(world,map,row).is_some() { button(display,m,t,hits,link,"定位电讯地点",Control::Locate(row.dispatch_id),false); }
    else { display.row(m,t,hits,link,"未登记可定位地点",None,false); }
    if start>0 { button(display,m,t,hits,[rx,bottom+33.,(rw-8.)/2.,25.],"上文",Control::ArticleScroll(-(capacity as i32)),false); }
    if start+capacity<article.len() { button(display,m,t,hits,[rx+(rw+8.)/2.,bottom+33.,(rw-8.)/2.,25.],"下文",Control::ArticleScroll(capacity as i32),false); }
}

pub(crate) fn modal_rect(size: [u32;2]) -> [f32;4] { crate::ui_layout::news::CrisisLayout::new(size,false,0).panel }
pub(crate) fn modal(display: &Display<'_>, map: &World, world: &InitialWorld, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) -> bool {
    let state=&display.hud.desk.news;
    let Some(id)=modal_id(state,world) else { return false; };
    let Some(row)=world.dynamic_crisis_log().iter().find(|r|r.id==id) else { return false; };
    let money=matches!(row.signal.kind,CrisisKind::Famine|CrisisKind::BankingPanic|CrisisKind::IndustrialMonopoly);
    let mut cached=state.options_cache.borrow_mut();
    let key=(id,world.clock().snapshot().total_minutes,state.share_bp,display.hud.desk.revision,state.revision,row.choice.is_some());
    if cached.key!=Some(key) {
        cached.key=Some(key);
        cached.options=world.player_crisis_options(id,state.share_bp);
    }
    let options=&cached.options;
    let l=crate::ui_layout::news::CrisisLayout::new(display.size,money,options.len());
    hits.clear();
    m.rect(0.,0.,display.size[0] as f32,display.size[1] as f32,[3,8,13,150]);
    panel(m,modal_rect(display.size),FACE);
    let text=|t:&mut Mesh,value:&str,font,rect:[f32;4],color| display.skin.text(t,value,font,[rect[0],rect[1]],rect[2],color);
    text(t,&format!("{} · {}",crisis_name(row.signal.kind),scope_name(display,world,map,row)),1,l.title,IVORY);
    button(display,m,t,hits,l.later,"稍后",Control::Later,false);
    let age=world.clock().current_day().saturating_sub(row.opened_day);
    let status=if row.active() { format!("持续 {age} 日") } else { "已经解除".into() };
    text(t,&status,0,l.status,BRASS);
    display.skin.paragraph(t,&crisis_summary(row),0,l.summary,MUTED,0.95);
    if let Some(prepared)=state.prepared.as_ref().filter(|p|p.crisis==id) {
        text(t,&format!("确认：{}",prepared.option.label),1,l.confirmation_title,BRASS);
        display.skin.paragraph(t,&prepared.option.detail,0,l.confirmation_body,IVORY,1.);
        button(display,m,t,hits,l.cancel,"返回选项",Control::Cancel,false);
        button(display,m,t,hits,l.confirm,"确认执行",Control::Confirm,true);
    } else if let Some(choice)=&row.choice {
        display.skin.paragraph(t,&format!("已提交决定：{}\n实际记账金额：{} 生丁\n{}",decision_name(&choice.decision),choice.paid_centimes,
            if choice.decision==Decision::ParliamentaryReform && choice.reform_enacted_day.is_none() { "改革仍在法定表决程序中；尚未生效。" } else { "决定不会立即抹去危机；恢复由后续世界指标判定。" }),0,l.result,IVORY,1.);
    } else {
        if money {
            text(t,"调拨份额",0,l.share_label,MUTED);
            for (bp,rect) in [1000_u16,2500,5000,10000].into_iter().zip(l.shares) {
                button(display,m,t,hits,rect,&format!("{}%",bp/100),Control::Share(bp),state.share_bp==bp);
            }
        }
        if options.is_empty() { display.skin.paragraph(t,"此项为科研首报，无需政府作出危机决定。",0,l.result,IVORY,1.); }
        for (i,option) in options.iter().enumerate() {
            let enabled=option.disabled_reason.is_none() && option.decision.is_some();
            display.row(m,t,hits,l.option_buttons[i],option.label,enabled.then_some(act(DeskControl::News(Control::Prepare(id,i)))),false);
            let detail=option.disabled_reason.unwrap_or(&option.detail);
            display.skin.paragraph(t,detail,0,l.option_details[i],if enabled{MUTED}else{[148,144,139,255]},0.86);
        }
    }
    if !display.hud.desk.message.is_empty() {
        display.skin.paragraph(t,&display.hud.desk.message,0,l.message,BRASS,0.88);
    } else if crisis_point(world,map,row).is_some() {
        button(display,m,t,hits,l.locate,"定位受影响地区",Control::LocateCrisis(id),false);
    }
    true
}

fn decision_name(decision: &Decision) -> &'static str {
    match decision { Decision::Relief{..}=>"开仓赈灾",Decision::DutyHoliday=>"紧急免税进口",Decision::Requisition{..}=>"强力征粮",
        Decision::MediateWages=>"劳资调解",Decision::LimitedConcession=>"有限妥协",Decision::Suppress=>"军警镇压",
        Decision::Rescue{..}=>"国库注资救助",Decision::WindDown=>"银行倒闭出清",Decision::PriceCap=>"反托拉斯限价",
        Decision::Charter{..}=>"特许保护换税收",Decision::ParliamentaryReform=>"立宪／议会改革",Decision::MartialLaw=>"军事戒严" }
}

pub(crate) fn apply(control: Control, desk: &mut Desk, world: &mut InitialWorld, map: &World) -> io::Result<Option<[f64;2]>> {
    if !world.can_read_opening_language() { return Err(io::Error::other("当前人物尚不能阅读本国书面公报")); }
    let state=&mut desk.news;
    let invalid=||io::Error::other("电讯或危机已更新，请重新选择");
    let mut location=None;
    match control {
        Control::Section(section)=>{state.section=section;state.selected=None;state.article_offset=0;desk.offset=0;},
        Control::Read(id)=>{dispatch(world,id).ok_or_else(invalid)?;state.selected=Some(id);state.read.insert(id);state.article_offset=0;},
        Control::Locate(id)=>{let row=dispatch(world,id).ok_or_else(invalid)?;location=news_point(world,map,row);state.read.insert(id);},
        Control::ArticleScroll(steps)=>{state.article_offset=state.article_offset.saturating_add_signed(steps as isize);},
        Control::OpenCrisis(id)=>{world.dynamic_crisis_log().iter().find(|r|r.id==id).ok_or_else(invalid)?;state.crisis=Some(id);state.prepared=None;},
        Control::LocateCrisis(id)=>{let row=world.dynamic_crisis_log().iter().find(|r|r.id==id).ok_or_else(invalid)?;location=crisis_point(world,map,row);state.deferred.insert(id);state.crisis=None;state.prepared=None;},
        Control::Share(bp)=>{if ![1000,2500,5000,10000].contains(&bp) {return Err(invalid());}state.share_bp=bp;state.prepared=None;},
        Control::Prepare(id,index)=>{
            if modal_id(state,world)!=Some(id) {return Err(invalid());}
            let option=world.player_crisis_options(id,state.share_bp).into_iter().nth(index).ok_or_else(invalid)?;
            if let Some(reason)=option.disabled_reason {return Err(io::Error::other(reason));}
            if option.decision.is_none() {return Err(invalid());}
            state.prepared=Some(Prepared{crisis:id,index,option});
        },
        Control::Confirm=>{
            let old=state.prepared.as_ref().ok_or_else(invalid)?;
            let current=world.player_crisis_options(old.crisis,state.share_bp).into_iter().nth(old.index).ok_or_else(invalid)?;
            if let Some(reason)=current.disabled_reason {return Err(io::Error::other(reason));}
            if current!=old.option {
                state.prepared.as_mut().unwrap().option=current;
                desk.message="库存或金额已经变化，请核对后再次确认".into();
                state.revision=state.revision.wrapping_add(1);
                return Ok(None);
            }
            let id=old.crisis;
            let decision=old.option.decision.clone().ok_or_else(invalid)?;
            if let Err(error)=world.choose_player_dynamic_crisis(id,decision) {
                eprintln!("Dynamic crisis decision rejected: {error}");
                return Err(io::Error::other("决定未执行：权限、库存、国库或政务议程已变化，请重新核对"));
            }
            state.prepared=None;state.crisis=Some(id);
            desk.message="决定已提交，实际支出与后续效果已交由世界结算".into();
        },
        Control::Cancel=>{state.prepared=None;desk.message.clear();},
        Control::Later=>{if let Some(id)=modal_id(state,world) {state.deferred.insert(id);}state.crisis=None;state.prepared=None;desk.message.clear();},
    }
    // The bounded newspaper may retire old brief records. Its UI memory is bounded too.
    state.read.retain(|id|dispatch(world,*id).is_some());
    state.revision=state.revision.wrapping_add(1);
    Ok(location)
}
