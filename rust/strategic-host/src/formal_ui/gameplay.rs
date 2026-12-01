use super::{panel, Command, Display, BRASS, IVORY, MUTED};
use crate::{
    overlay::Mesh,
    ui::{Action, Hit, Mode},
    world::World,
};
use std::collections::BTreeSet;
use wwo_map_lab::{
    administrative::AdminId,
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, ProposalAssessment, TreatyKind},
        InitialWorld,
    },
};

mod decisions;
mod pages;
pub(crate) mod operations;
pub(crate) mod news;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Drawer {
    #[default]
    Closed,
    Region(usize),
    Economy,
    Research,
    Diplomacy,
    Register,
    Events,
    Actions,
    Government,
    Forces,
    Finance,
    Telegraph,
}

#[derive(Clone, Copy)]
pub enum Control {
    Operations(operations::Control),
    News(news::Control),
    Open(Drawer),
    Category(usize),
    Scroll(usize),
    Research(usize),
    CancelResearch,
    Partner(usize),
    Partners,
    Propose(Terms),
    Submit,
    Dismiss,
    War,
    Embargo,
    CessionList,
    Cede(AdminId),
    Later(usize),
    Reopen(usize),
    Choose(usize, usize),
}
#[derive(Clone, Copy)]
pub enum Terms {
    Alliance,
    Trade,
    NonAggression,
    Armistice,
    Peace(Option<AdminId>),
}

#[derive(Default)]
pub struct Desk {
    pub operations: operations::State,
    pub news: news::State,
    pub revision: u64,
    cache: std::cell::RefCell<Option<CachedList>>,
    pub row_count: std::cell::Cell<usize>,
    pub drawer: Drawer,
    pub offset: usize,
    pub category: usize,
    pub partner: Option<usize>,
    pub select_cession: bool,
    pub proposal: Option<(DiplomaticOrder, ProposalAssessment)>,
    pub deferred: BTreeSet<usize>,
    pub message: String,
}

impl Desk {
    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.cache.get_mut().take();
    }

    pub fn open(&mut self, drawer: Drawer) {
        if self.drawer != drawer {
            while self.operations.dismiss() {}
        }
        self.invalidate();
        self.drawer = drawer;
        self.proposal = None;
        self.offset = 0;
        self.select_cession = false;
        self.message.clear();
    }

    pub fn pending(&self, world: &InitialWorld) -> Option<usize> {
        world
            .historical_event_log()
            .iter()
            .enumerate()
            .position(|(i, row)| row.outcome.is_none() && !self.deferred.contains(&i) && world.player_event(&row.event))
    }
}

pub fn owner(world: &InitialWorld) -> String {
    format!("organization:gov_{}", world.opening_source())
}

pub fn order(
    world: &InitialWorld,
    map: &World,
    partner: usize,
    decision: DiplomaticAction,
) -> Option<DiplomaticOrder> {
    let target = format!("organization:gov_{}", map.polities.get(partner)?.id);
    let issuer = owner(world);
    world.bilateral_relation(&issuer, &target)?;
    Some(DiplomaticOrder {
        id: format!("player_diplomacy_{}", world.diplomatic_events().len()),
        issuer,
        counterparty: target,
        decision,
    })
}

impl Terms {
    pub fn decision(self) -> DiplomaticAction {
        match self {
            Self::Alliance | Self::Trade | Self::NonAggression => DiplomaticAction::Conclude {
                treaty: match self {
                    Self::Alliance => TreatyKind::Alliance,
                    Self::Trade => TreatyKind::TradeAgreement,
                    _ => TreatyKind::NonAggression,
                },
                until_day: None,
            },
            Self::Armistice => DiplomaticAction::Armistice { until_day: None },
            Self::Peace(id) => DiplomaticAction::MakePeace {
                cede: id.into_iter().collect(),
            },
        }
    }
}

const FACE: [u8; 4] = [12, 22, 31, 249];
const BLUE: [u8; 4] = [66, 80, 96, 255];
const GREEN: [u8; 4] = [99, 133, 107, 255];
fn act(c: Control) -> Action {
    Action::Hud(Command::Gameplay(c))
}
pub fn drawer_rect(size: [u32; 2]) -> [f32; 4] {
    crate::ui_layout::Layout::new(size).main
}

struct CachedList {
    key: (Drawer, i64, u64, u32),
    title: &'static str,
    entries: Vec<Entry>,
}

enum Entry {
    Text(String, [u8; 4]),
    Button(String, Action),
    Progress(String, f32),
    Disabled(String, String),
    Tabs(Vec<(String,Control,bool)>),
}
struct List(Vec<Entry>);
impl List {
    fn tabs(&mut self, choices:Vec<(String,Control,bool)>) { self.0.push(Entry::Tabs(choices)); }
    fn disabled(&mut self, label: impl Into<String>, reason: impl Into<String>) {
        self.0.push(Entry::Disabled(label.into(), reason.into()));
    }
    fn text(&mut self, v: impl Into<String>) {
        self.0.push(Entry::Text(v.into(), IVORY));
    }
    fn note(&mut self, v: impl Into<String>) {
        self.0.push(Entry::Text(v.into(), MUTED));
    }
    fn heading(&mut self, v: impl Into<String>) {
        self.0.push(Entry::Text(v.into(), BRASS));
    }
    fn button(&mut self, v: impl Into<String>, c: Control) {
        self.0.push(Entry::Button(v.into(), act(c)));
    }
    fn link(&mut self, v: impl Into<String>, cmd: Command) {
        self.0.push(Entry::Button(v.into(), Action::Hud(cmd)));
    }
}

impl Display<'_> {
    fn desk_button(
        &self,
        m: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
        a: [f32; 4],
        label: &str,
        action: Action,
        active: bool,
    ) {
        let [x, y, w, h] = a;
        self.row(m, t, hits, a, "", Some(action), active);
        let margin = if w < 65. { 4. } else { 9. };
        let width = w - 2. * margin;
        let scale = (width / self.skin.width(label, 0).max(1.)).min(1.);
        self.skin.paragraph(t, label, 0, [x + margin, y + (h - 18. * scale) * 0.5, width + 0.1, h], IVORY, scale);
    }

    pub(crate) fn gameplay(
        &self,
        map: &World,
        world: &InitialWorld,
        m: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
    ) {
        let desk = &self.hud.desk;
        if news::modal_id(&desk.news,world).is_some() {
            if desk.drawer==Drawer::Telegraph {news::reader(self,map,world,m,t,hits);}
            news::modal(self,map,world,m,t,hits);
            return;
        }
        if let Some(event) = desk.pending(world) {
            self.event_dialog(world,event,m,t,hits);
            return;
        }
        if desk.drawer == Drawer::Telegraph {
            news::reader(self, map, world, m, t, hits);
            return;
        }
        if desk.drawer == Drawer::Closed { return; }
        let key = (desk.drawer, world.clock().snapshot().total_minutes, desk.revision, self.size[0]);
        let rebuild = desk.cache.borrow().as_ref().is_none_or(|c| c.key != key);
        if rebuild {
        let mut list = List(Vec::new());
        let title = match desk.drawer {
            Drawer::Closed | Drawer::Telegraph => return,
            Drawer::Region(i) => {
                self.district(&mut list, map, world, i);
                "政区与经济"
            }
            Drawer::Economy => {
                self.economy(&mut list, world);
                "财政与市场"
            }
            Drawer::Research => {
                self.research(&mut list, world);
                "科技研发"
            }
            Drawer::Diplomacy => {
                if let Some((order, assessment)) = &desk.proposal {
                    self.proposal_terms(&mut list,world,map,order,assessment);
                } else { self.diplomacy(&mut list, map, world); }
                "外交与条约"
            }
            Drawer::Register => {
                list.heading(&world.sources().polities()[world.opening_source()].name_zh);
                list.text(&world.character().name);
                list.button("科技研发", Control::Open(Drawer::Research));
                list.button("外交与条约", Control::Open(Drawer::Diplomacy));
                list.link("人物档案", Command::Page(super::Page::Character));
                list.link("组织与任职", Command::Page(super::Page::Relations));
                list.link("赴任与通勤", Command::Page(super::Page::Travel));
                list.button("历史事件日志", Control::Open(Drawer::Events));
                list.button("财政与市场", Control::Open(Drawer::Economy));
                "政务簿"
            }
            Drawer::Actions => { operations::draw(self, &mut list, map, world, operations::Panel::Actions); "个人行动与秘密斗争" }
            Drawer::Government => { operations::draw(self, &mut list, map, world, operations::Panel::Government); "政务、政体与意志继承" }
            Drawer::Forces => { operations::draw(self, &mut list, map, world, operations::Panel::Forces); "军团与海军指挥" }
            Drawer::Finance => { operations::draw(self, &mut list, map, world, operations::Panel::Finance); "银行信贷与企业经营" }
            Drawer::Events => {
                news::draw(self, &mut list, map, world, true);
                "事件与动态危机"
            }
        };
        let width = crate::ui_layout::ListLayout::new(drawer_rect(self.size), false).body[2];
        let mut entries = Vec::new();
        for row in list.0 {
            match row {
                Entry::Text(s, color) => {
                    entries.extend(self.skin.wrapped_lines(&s, 0, width, 1.)
                        .into_iter().map(|line| Entry::Text(line, color)));
                }
                other => entries.push(other),
            }
        }
        *desk.cache.borrow_mut() = Some(CachedList {key, title, entries});
        }
        let cache = desk.cache.borrow();
        if let Some(cache) = cache.as_ref() {
            self.desk_list(cache.title, &cache.entries, m, t, hits);
        }
    }

    fn desk_list(&self, title: &str, entries: &[Entry], m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        let desk = &self.hud.desk;
        let layout = crate::ui_layout::ListLayout::new(drawer_rect(self.size), !desk.message.is_empty());
        panel(m, layout.panel, crate::ui::PANEL);
        self.skin.text(t,title,1,[layout.title[0],layout.title[1]],layout.title[2],IVORY);
        self.desk_button(m,t,hits,layout.close,"关闭",act(Control::Open(Drawer::Closed)),false);
        desk.row_count.set(entries.len());
        let offset = desk.offset.min(entries.len().saturating_sub(1));
        let heights: Vec<f32> = entries.iter().map(|e| match e {
            Entry::Text(_,_) => crate::ui_layout::TEXT_ROW_HEIGHT, Entry::Disabled(_,_) => crate::ui_layout::DISABLED_ROW_HEIGHT, _ => crate::ui_layout::CONTROL_ROW_HEIGHT
        }).collect();
        let rows = layout.rows(&heights, offset);
        let end = rows.last().map_or(offset, |(i,_)| i+1);
        for (index,[x,y,width,height]) in rows {
            match &entries[index] {
                Entry::Tabs(choices) => {
                    for (i,(label,control,active)) in choices.iter().enumerate() {
                        self.desk_button(m,t,hits,crate::ui_layout::columns([x,y,width,height-5.],choices.len(),6.,i),label,act(*control),*active);
                    }
                }
                Entry::Text(label,color) => self.skin.text(t,label,0,[x,y+2.],width,*color),
                Entry::Button(label,action) => self.desk_button(m,t,hits,[x,y,width,height-5.],label,*action,false),
                Entry::Progress(label,progress) => {
                    self.skin.text(t,label,0,[x,y+2.],width,IVORY);
                    m.rect(x,y+27.,width,4.,BLUE);
                    m.rect(x,y+27.,width*progress.clamp(0.,1.),4.,GREEN);
                }
                Entry::Disabled(label,reason) => {
                    self.row(m,t,hits,[x,y,width,29.],label,None,false);
                    self.skin.paragraph(t,reason,0,[x+8.,y+32.,width-16.,20.],MUTED,0.85);
                }
            }
        }
        if !desk.message.is_empty() {
            self.skin.paragraph(t,&desk.message,0,layout.message,BRASS,0.88);
        }
        if offset>0 {
            self.desk_button(m,t,hits,layout.previous,"上一页",act(Control::Scroll(offset.saturating_sub((end-offset).max(1)))),false);
        }
        if end<entries.len() {
            self.desk_button(m,t,hits,layout.next,"下一页",act(Control::Scroll(end)),false);
        }
        if let Some((track,thumb)) = super::drawer_scrollbar(layout.body, end-offset, entries.len(), offset) {
            m.rect(track[0]+10.,track[1],3.,track[3],BLUE);
            m.rect(thumb[0]+10.,thumb[1],3.,thumb[3],BRASS);
        }
    }
}
