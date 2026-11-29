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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Drawer {
    #[default]
    Closed,
    Region(usize),
    Economy,
    Research,
    Diplomacy,
    People,
    Events,
}

#[derive(Clone, Copy)]
pub enum Control {
    Open(Drawer),
    People(PeopleTab),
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
    Blockade,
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum PeopleTab {
    #[default]
    Profile,
    Organizations,
    Attendance,
    Finance,
    Property,
}

#[derive(Default)]
pub struct Desk {
    pub drawer: Drawer,
    pub offset: usize,
    pub category: usize,
    pub partner: Option<usize>,
    pub people_tab: PeopleTab,
    pub select_cession: bool,
    pub proposal: Option<(DiplomaticOrder, ProposalAssessment)>,
    pub deferred: BTreeSet<usize>,
    pub message: String,
}

impl Desk {
    pub fn open(&mut self, drawer: Drawer) {
        self.drawer = drawer;
        self.offset = 0;
        self.select_cession = false;
        self.message.clear();
    }

    pub fn pending(&self, world: &InitialWorld) -> Option<usize> {
        world
            .historical_event_log()
            .iter()
            .enumerate()
            .position(|(i, row)| row.outcome.is_none() && !self.deferred.contains(&i))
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

const FACE: [u8; 4] = [24, 26, 31, 251];
const BLUE: [u8; 4] = [66, 80, 96, 255];
const GREEN: [u8; 4] = [99, 133, 107, 255];
const RED: [u8; 4] = [166, 113, 104, 255];
fn act(c: Control) -> Action {
    Action::Hud(Command::Gameplay(c))
}
pub fn drawer_rect([w, h]: [u32; 2]) -> [f32; 4] {
    let width = 416_f32.min(w as f32 - 16.);
    [w as f32 - width - 8., 77., width, (h as f32 - 85.).max(50.)]
}

enum Entry {
    Text(String, [u8; 4]),
    Button(String, Action),
    Progress(String, f32),
}
struct List(Vec<Entry>);
impl List {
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
        panel(m, a, if active { BLUE } else { [37, 39, 43, 255] });
        let scale = (w - 12.).max(1.).min(self.skin.width(label, 0).max(1.))
            / self.skin.width(label, 0).max(1.);
        let span = self.skin.width(label, 0) * scale;
        self.skin.paragraph(
            t,
            label,
            0,
            [x + (w - span) * 0.5, y + (h - 22. * scale) * 0.5, w + 1., h],
            IVORY,
            scale,
        );
        hits.push(Hit { area: a, action });
    }

    pub(crate) fn gameplay(
        &self,
        map: &World,
        world: &InitialWorld,
        m: &mut Mesh,
        art: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
    ) {
        let [w, _] = self.size.map(|n| n as f32);
        let desk = &self.hud.desk;
        panel(m, [0., 0., w, 69.], FACE);
        let country = &world.sources().polities()[world.opening_source()].name_zh;
        let treasury = world
            .ledger()
            .default_account(&owner(world))
            .map_or("未建账".into(), |a| format!("{} 生丁", a.available));
        let market = if world.governs() {
            world.domestic_market()
        } else {
            world
                .player_current_place()
                .and_then(|p| world.market_unit_at(p))
        };
        let title = if world.governs() {
            self.session.and_then(|s| s.character.as_ref()).map_or_else(
                || format!("{country}  ·  政府"),
                |c| format!("{country}  ·  政府  ·  {}", c.profile.name),
            )
        } else {
            format!("{country}  ·  {}", world.character().name)
        };
        self.skin
            .paragraph(t, &title, 1, [10., 4., w * 0.30 - 12., 24.], IVORY, 0.83);
        let session = self.session.expect("native desk has session");
        let date = format!("{}  {:02}:{:02}", self.date, session.hour, session.minute);
        self.skin.text(t, &date, 0, [w * 0.30, 4.], 174., BRASS);
        let mut finance = format!(
            "国库 {treasury}   ·   市场 {}",
            market.map_or("无记录", |unit| world
                .sources()
                .polities()
                .get(unit)
                .map_or(unit, |p| p.name_zh.as_str()))
        );
        if let Some(m) = market.and_then(|unit| world.macro_economy().markets().get(unit)) {
            finance.push_str(&format!(
                "   ·   贸易差额 {:+} 生丁",
                m.trade_balance_centimes
            ));
        }
        self.skin.paragraph(
            t,
            &finance,
            0,
            [w * 0.30 + 178., 4., (w * 0.70 - 190.).max(1.), 23.],
            MUTED,
            0.9,
        );
        hits.push(Hit {
            area: [w * 0.30 + 178., 0., (w * 0.70 - 178.).max(1.), 31.],
            action: act(Control::Open(Drawer::Economy)),
        });
        let mut buttons = Vec::from([
            (
                "地理",
                Action::Mode(Mode::Geographic),
                self.mode == Mode::Geographic,
            ),
            (
                "政治",
                Action::Mode(Mode::Political),
                self.mode == Mode::Political,
            ),
            (
                "经济",
                Action::Mode(Mode::Economic),
                self.mode == Mode::Economic,
            ),
            (
                "军事",
                Action::Mode(Mode::Military),
                self.mode == Mode::Military,
            ),
        ]);
        for (name, d) in [
            ("科技", Drawer::Research),
            ("外交", Drawer::Diplomacy),
            ("人物", Drawer::People),
            ("事件日志", Drawer::Events),
        ] {
            buttons.push((name, act(Control::Open(d)), desk.drawer == d));
        }
        for (index, name) in ["暂停", "1×", "2×", "3×", "4×"].into_iter().enumerate() {
            buttons.push((
                name,
                Action::Hud(Command::Clock(index as u32)),
                if session.paused {
                    index == 0
                } else {
                    index as u32 == session.speed
                },
            ));
        }
        buttons.push((
            "系统",
            Action::Hud(Command::Menu(super::Menu::System)),
            false,
        ));
        let unit = (w - 14.) / buttons.len() as f32;
        for (i, (label, action, on)) in buttons.into_iter().enumerate() {
            self.desk_button(
                m,
                t,
                hits,
                [7. + i as f32 * unit, 34., unit - 3., 28.],
                label,
                action,
                on,
            );
        }
        if let Some(event) = desk.pending(world) {
            self.event_dialog(world, event, m, t, hits);
            return;
        }
        if let Some(proposal) = &desk.proposal {
            self.negotiation_dialog(world, map, proposal, m, t, hits);
            return;
        }
        if self.hud.menu != super::Menu::None {
            self.menu(m, t, hits);
            return;
        }
        match self.hud.page {
            super::Page::Travel => {
                self.travel_page(m, art, t, hits);
                return;
            }
            super::Page::Market => {
                self.market(m, art, t, hits);
                return;
            }
            super::Page::Map => {}
            super::Page::Finance => {
                self.finance(m, art, t, hits);
                return;
            }
            super::Page::Relations => {
                self.relations(m, t, hits);
                return;
            }
            super::Page::Character => {
                self.character(m, art, t, hits);
                return;
            }
            super::Page::Property => {
                self.property(m, art, t, hits);
                return;
            }
            super::Page::Technology => {}
        }
        if desk.drawer == Drawer::Closed {
            return;
        }
        let mut list = List(Vec::new());
        let title = match desk.drawer {
            Drawer::Closed => return,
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
                self.diplomacy(&mut list, map, world);
                "外交与条约"
            }
            Drawer::People => {
                self.people(&mut list, world);
                "人物与组织"
            }
            Drawer::Events => {
                self.events(&mut list, world);
                "事件日志"
            }
        };
        self.desk_list(title, list, m, t, hits);
    }

    fn desk_list(&self, title: &str, list: List, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        let [x, y, w, h] = drawer_rect(self.size);
        panel(m, [x, y, w, h], FACE);
        self.skin
            .text(t, title, 1, [x + 16., y + 9.], w - 70., IVORY);
        self.desk_button(
            m,
            t,
            hits,
            [x + w - 50., y + 8., 39., 25.],
            "关闭",
            act(Control::Open(Drawer::Closed)),
            false,
        );
        let width = w - 32.;
        let msg = &self.hud.desk.message;
        let bottom = y + h - if msg.is_empty() { 40. } else { 80. };
        let mut entries = Vec::new();
        for row in list.0 {
            match row {
                Entry::Text(s, color) => {
                    for line in self.skin.wrapped_lines(&s, 0, width, 1.) {
                        entries.push(Entry::Text(line, color));
                    }
                }
                other => entries.push(other),
            }
        }
        let offset = self.hud.desk.offset.min(entries.len().saturating_sub(1));
        let mut yy = y + 47.;
        let mut end = offset;
        for entry in &entries[offset..] {
            let height = match entry {
                Entry::Text(_, _) => 24.,
                _ => 34.,
            };
            if yy + height > bottom {
                break;
            }
            match entry {
                Entry::Text(s, c) => self.skin.text(t, s, 0, [x + 16., yy], width + 1., *c),
                Entry::Button(s, a) => {
                    self.desk_button(m, t, hits, [x + 16., yy, width, 29.], s, *a, false)
                }
                Entry::Progress(s, frac) => {
                    self.skin.text(t, s, 0, [x + 16., yy], width, IVORY);
                    m.rect(x + 16., yy + 23., width, 4., BLUE);
                    m.rect(x + 16., yy + 23., width * frac.clamp(0., 1.), 4., GREEN);
                }
            }
            yy += height;
            end += 1;
        }
        if !msg.is_empty() {
            self.skin
                .paragraph(t, msg, 0, [x + 16., bottom + 2., width, 40.], BRASS, 0.84);
        }
        if offset > 0 {
            self.desk_button(
                m,
                t,
                hits,
                [x + 16., y + h - 33., 92., 26.],
                "上一页",
                act(Control::Scroll(
                    offset.saturating_sub((end - offset).max(1)),
                )),
                false,
            );
        }
        if end < entries.len() {
            self.desk_button(
                m,
                t,
                hits,
                [x + w - 108., y + h - 33., 92., 26.],
                "下一页",
                act(Control::Scroll(end)),
                false,
            );
        }
    }
}
