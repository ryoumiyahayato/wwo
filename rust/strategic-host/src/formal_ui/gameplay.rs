use super::{arc, back_button, close_button, palette, skin1900, Command, Display};
use crate::{
    overlay::Mesh,
    ui::{Action, Hit, Mode},
    world::World,
};
use std::{collections::BTreeSet, f32::consts::TAU};
use wwo_map_lab::{
    administrative::AdminId,
    formal_bootstrap::{
        organization_diplomacy::{DiplomaticAction, DiplomaticOrder, ProposalAssessment, TreatyKind},
        InitialWorld,
    },
};

mod decisions;
pub(crate) mod commerce;
pub(super) mod pages;
pub(crate) mod operations;
pub(crate) mod briefings;
pub(crate) mod council;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Drawer {
    #[default]
    Closed,
    Commerce,
    Region(usize),
    Economy,
    Research,
    Diplomacy,
    Register,
    Council,
    // Navigation targets resolved by Desk::open, never active drawers.
    RegisterItem(usize),
    RegisterBack(usize),
    Events,
    Actions,
    Government,
    Forces,
    Finance,
    Telegraph,
    Crises,
}

pub(super) const REGISTER_ROW_HEIGHT: f32 = 36.;
fn register_rows(height: f32) -> usize {
    ((height-66.-51.)/REGISTER_ROW_HEIGHT).max(1.) as usize
}

enum RegisterEntry {
    Child(Drawer),
    Link(super::Page),
}
const REGISTER: &[(&str, RegisterEntry)] = &[
    ("科技研发", RegisterEntry::Child(Drawer::Research)),
    ("外交与条约", RegisterEntry::Child(Drawer::Diplomacy)),
    ("人物档案", RegisterEntry::Link(super::Page::Character)),
    ("组织议事", RegisterEntry::Child(Drawer::Council)),
    ("组织与任职", RegisterEntry::Link(super::Page::Relations)),
    ("赴任与通勤", RegisterEntry::Link(super::Page::Travel)),
    ("历史事件日志", RegisterEntry::Child(Drawer::Events)),
    ("财政与市场", RegisterEntry::Child(Drawer::Economy)),
    ("个人行动", RegisterEntry::Child(Drawer::Actions)),
    ("政务与继承", RegisterEntry::Child(Drawer::Government)),
    ("陆海军指挥", RegisterEntry::Child(Drawer::Forces)),
    ("银行与企业", RegisterEntry::Child(Drawer::Finance)),
    ("世界电讯报", RegisterEntry::Child(Drawer::Telegraph)),
    ("动态危机", RegisterEntry::Child(Drawer::Crises)),
];

// Only register captions and drawer headings pass through this lookup.
fn register_caption(skin: &super::Skin, zh: &'static str) -> &'static str {
    skin.choose(zh, match zh {
        "政务簿" => "Government register",
        "科技研发" => "Research",
        "外交与条约" => "Diplomacy and treaties",
        "人物档案" => "Character profile",
        "组织议事" => "Organization councils",
        "组织与任职" => "Organizations and posts",
        "赴任与通勤" => "Travel and commuting",
        "历史事件日志" => "Historical event log",
        "事件日志" => "Event log",
        "财政与市场" => "Budget and markets",
        "个人行动" => "Personal actions",
        "政务与继承" => "Government and succession",
        "陆海军指挥" => "Army and navy command",
        "银行与企业" => "Banks and businesses",
        "世界电讯报" => "World Telegraph",
        "动态危机" => "Dynamic crises",
        "动荡与危机" => "Unrest and crises",
        _ => zh,
    })
}

#[derive(Clone, Copy)]
pub enum Control {
    Commerce(commerce::Order),
    Operations(operations::Control),
    Briefings(briefings::Control),
    Council(council::Input),
    VisitOrganization,
    Open(Drawer),
    FocusCrisis,
    Category(usize),
    Scroll(usize),
    Research(usize),
    PatentFare(usize,bool),
    DropPatentVisit(u64),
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
    ContactOrg(usize),
    RegionRefreshFulcrum,
    RegionLeverAmplify,
    RegionLeverReduce,
    RegionLeverCash,
    RegionLeverReferral,
    RegionLeverLeverage,
    RegionLeverBroker,
    DistrictMineralSurvey(usize),
    DistrictMineralInvest(usize),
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
    commerce: commerce::State,
    published_list: std::cell::RefCell<Option<(Drawer, String, List)>>,
    pub(crate) modal: std::cell::Cell<bool>,
    pub operations: operations::State,
    pub(crate) council: council::State,
    pub briefings: briefings::State,
    pub row_count: std::cell::Cell<usize>,
    pub(super) forces_height: std::cell::Cell<Option<([u32; 2], f32)>>,
    pub leverage: Option<u64>,
    pub drawer: Drawer,
    pub offset: usize,
    register_return: Option<(usize, usize)>, // visible start and selected item
    register_capacity: std::cell::Cell<usize>,
    pub category: usize,
    pub patent_fare: Option<wwo_map_lab::formal_bootstrap::tech::PatentFare>,
    pub research_orders: std::cell::RefCell<Vec<wwo_map_lab::formal_bootstrap::tech::ResearchOrder>>,
    pub region_orgs: std::cell::RefCell<Vec<String>>,
    pub region_mineral_ops: std::cell::RefCell<Vec<(AdminId, String, wwo_map_lab::resource_layers::contract::MineralSurveyKind, bool)>>,
    pub selected_region_org: Option<String>,
    pub partner: Option<usize>,
    pub select_cession: bool,
    pub proposal: Option<(DiplomaticOrder, ProposalAssessment)>,
    pub(crate) meeting_portraits: [Option<super::mirror_avatar::Likeness>; 2],
    pub deferred: BTreeSet<usize>,
    pub message: String,
}

impl Desk {
    pub fn open(&mut self, drawer: Drawer) {
        // Only a register row arms the direct return arrow. The flag and
        // shortcuts open the same drawers independently of this context.
        let mut offset=0;
        let drawer=match drawer {
            Drawer::RegisterItem(i) => {
                if self.drawer!=Drawer::Register {return;}
                let Some((_, RegisterEntry::Child(target)))=REGISTER.get(i) else {return;};
                self.register_return=Some((self.offset,i));
                *target
            }
            Drawer::RegisterBack(rows) => {
                if let Some((start,item))=self.register_return.take() {
                    let rows=rows.max(1);
                    // Keep a partial wheel scroll exactly. After a resize,
                    // return to the page containing the original choice.
                    offset=if self.register_capacity.get()==rows && start<=item && item-start<rows {
                        start
                    } else {
                        item/rows*rows
                    };
                }
                Drawer::Register
            }
            other => {
                self.register_return=None;
                other
            }
        };
        self.forces_height.set(None);
        if self.drawer != drawer {
            self.commerce = commerce::State::default();
            self.council = council::State::default();
            while self.operations.dismiss() {}
            while self.briefings.dismiss() {}
            self.selected_region_org = None;
        }
        self.research_orders.get_mut().clear();
        self.patent_fare=None;
        self.region_mineral_ops.get_mut().clear();
        self.drawer = drawer;
        self.proposal = None;
        self.offset = offset;
        self.select_cession = false;
        self.message.clear();
    }

    pub fn pending(&self, world: &InitialWorld) -> Option<usize> {
        world.pending_player_event_index(&self.deferred)
    }
}

pub fn owner(world: &InitialWorld) -> String {
    format!("organization:gov_{}", world.opening_source())
}

pub fn diplomatic_issuer(world: &InitialWorld) -> String {
    world.appointed_government().map(str::to_owned).unwrap_or_else(|| owner(world))
}

pub fn order(
    world: &InitialWorld,
    map: &World,
    partner: usize,
    decision: DiplomaticAction,
) -> Option<DiplomaticOrder> {
    let target = format!("organization:gov_{}", map.polities.get(partner)?.id);
    let issuer = diplomatic_issuer(world);
    if !world.player_commands_government(&issuer) { return None; }
    world.bilateral_relation(&issuer, &target)?;
    Some(DiplomaticOrder {
        id: world.next_diplomatic_order_id(),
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

fn act(c: Control) -> Action {
    Action::Hud(Command::Gameplay(c))
}

fn organization_amount(world: &InitialWorld, id: &str, centimes: i64) -> String {
    // A retired buyer's location may no longer be available. The player's
    // present location cannot establish the currency of an earlier payment.
    if let Some(unit) = world.regime_legal_polity(id).or_else(|| world.organization(id).map(|org| org.unit.as_str())) {
        return wwo_map_lab::display_currency::currency(unit).ledger_amount(i128::from(centimes));
    }
    let value = centimes.unsigned_abs();
    format!("{}{}.{:02} 记账法郎", if centimes < 0 { "−" } else { "" }, value / 100, value % 100)
}

pub fn drawer_rect([w, h]: [u32; 2]) -> [f32; 4] {
    [22., 84., (w as f32 * 0.44).clamp(250., 416.), (h as f32 - 264.).max(120.)]
}

pub(super) fn crisis_badge_bounds(width: f32) -> [f32; 4] {
    [width - super::clock_radius(width) - 70., 3., 56., 56.]
}

fn medallion_disc(mesh: &mut Mesh, [x, y]: [f32; 2], radius: f32, color: [u8; 4]) {
    let points: Vec<_> = (0..48).map(|i| {
        let (s, c) = (TAU * i as f32 / 48.).sin_cos();
        [x + c * radius, y + s * radius]
    }).collect();
    mesh.shape(&points, color);
}

#[derive(Clone)]
enum Entry {
    RouteControls(Vec<(String, Action)>),
    DiplomaticRow(String, String, Option<Action>),
    LedgerTitle(String),
    LedgerRow(String, String, bool), // caption, localized value, market quote
    FinanceTabs(usize),
    Text(String, [u8; 4]),
    Headline(String, Action),
    Person(String, [u8; 4]),
    Button(String, Action),
    Category(String, usize),
    Parent(String, Action),
    Progress(String, f32),
}
#[derive(Default)]
struct List {
    route_summary: Vec<String>,
    // Current zero-based page and count for the open destination directory only.
    destination_pages: Option<(usize, usize)>,
    entries: Vec<Entry>,
    // Source row of each log record, including unresolved definitions.
    event_starts: Vec<usize>,
    back: Option<Control>,
    // Display-only identifier for the selected, authorised fleet. Reused
    // when its home port has scrolled out of this list's current page.
    fleet_heading: Option<(usize, String)>,
}
impl List {
    fn route_controls(&mut self, controls: Vec<(String, Control)>) {
        for pair in controls.chunks(2) {
            self.entries.push(Entry::RouteControls(pair.iter()
                .map(|(label, action)| (label.clone(), act(*action))).collect()));
        }
    }
    fn back(&mut self, c: Control) {
        self.back = Some(c);
    }
    fn text(&mut self, v: impl Into<String>) {
        self.entries.push(Entry::Text(v.into(), palette().ivory));
    }
    fn person(&mut self, name: impl Into<String>, color: [u8; 4]) {
        self.entries.push(Entry::Person(name.into(), color));
    }
    fn note(&mut self, v: impl Into<String>) {
        self.entries.push(Entry::Text(v.into(), palette().muted));
    }
    fn heading(&mut self, v: impl Into<String>) {
        self.entries.push(Entry::Text(v.into(), palette().gold));
    }
    fn button(&mut self, v: impl Into<String>, c: Control) {
        self.entries.push(Entry::Button(v.into(), act(c)));
    }
    fn link(&mut self, v: impl Into<String>, cmd: Command) {
        self.entries.push(Entry::Button(v.into(), Action::Hud(cmd)));
    }
    fn disabled(&mut self, label: impl Into<String>, reason: impl Into<String>) {
        self.note(format!("{} · {}", label.into(), reason.into()));
    }
    // Functional choices remain ordinary rows in the original scrolling list.
    fn tabs(&mut self, choices: Vec<(String, Control, bool)>) {
        for (label, control, selected) in choices {
            if selected { self.heading(format!("当前 · {label}")); }
            else { self.button(label, control); }
        }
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
        self.button_face(m,a,active,true);
        hits.push(Hit {area:a,action});
        let margin = if w < 65. { 4. } else { 9. };
        let width = w - 2. * margin;
        let scale = (width / self.skin.width(label, 0).max(1.)).min(1.);
        self.skin.text_scaled(t,label,0,[x+margin,y+(h-21.*scale)*0.5,width+0.1],palette().ivory,scale,false);
    }

    pub(crate) fn pending_drawer(&self, map: &World, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        let desk = &self.hud.desk;
        if desk.drawer == Drawer::Closed { return; }
        if desk.drawer == Drawer::Council {
            council::draw(self, None, m, t, hits);
            return;
        }
        let published = desk.published_list.borrow();
        if let Some((_, title, list)) = published.as_ref().filter(|(drawer, ..)| *drawer == desk.drawer) {
            self.desk_list(title, Some(list), m, t, hits);
            return;
        }
        let title = if let Drawer::Region(i) = desk.drawer {
            let label = self.skin.choose("政区与经济", "District and economy");
            map.admin.get(i).map_or_else(|| label.to_owned(), |r| format!("{label} · {}", self.skin.division_name(r)))
        } else { self.skin.choose("资料", "Records").to_owned() };
        self.desk_list(&title, None, m, t, hits);
    }

    pub(crate) fn gameplay(
        &self,
        map: &World,
        world: &InitialWorld,
        thematic: &crate::thematic_map::State,
        m: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
    ) {
        let desk = &self.hud.desk;
        desk.row_count.set(0);
        let event = desk.pending(world);
        desk.modal.set(event.is_some());
        if let Some(event) = event {
            self.event_dialog(world,event,m,t,hits);
            return;
        }
        if desk.drawer == Drawer::Closed { return; }
        let mut list = List::default();
        let title = match desk.drawer {
            Drawer::Closed | Drawer::RegisterItem(_) | Drawer::RegisterBack(_) => return,
            Drawer::Council => return council::draw(self, Some(world), m, t, hits),
            Drawer::Commerce => {
                commerce::draw(&mut list, &desk.commerce, world);
                self.skin.choose("商簿", "Trade ledger")
            }
            Drawer::Region(i) => {
                self.district(&mut list, map, world, i);
                self.skin.choose("政区与经济","District and economy")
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
                for (i,(label,entry)) in REGISTER.iter().enumerate() {
                    let label=register_caption(self.skin,label);
                    match entry {
                        RegisterEntry::Child(_) => list.button(label,Control::Open(Drawer::RegisterItem(i))),
                        RegisterEntry::Link(page) => list.link(label,Command::Page(*page)),
                    }
                }
                "政务簿"
            }
            Drawer::Events => {
                self.events(&mut list, world);
                "事件日志"
            }
            Drawer::Actions => { operations::draw(self, &mut list, map, world, operations::Panel::Actions); "个人行动" }
            Drawer::Government => { operations::draw(self, &mut list, map, world, operations::Panel::Government); "政务与继承" }
            Drawer::Forces => { operations::draw(self, &mut list, map, world, operations::Panel::Forces); "陆海军指挥" }
            Drawer::Finance => { operations::draw(self, &mut list, map, world, operations::Panel::Finance); "银行与企业" }
            Drawer::Telegraph => { briefings::draw(self, &mut list, map, world, false); "世界电讯报" }
            Drawer::Crises => {
                if self.mode == Mode::Political {
                    for (label, command) in thematic.crisis_controls() {
                        list.entries.push(match command {
                            crate::thematic_map::Command::Overview => Entry::Parent(label.into(), Action::Thematic(command)),
                            _ => Entry::Button(label.into(), Action::Thematic(command)),
                        });
                    }
                }
                briefings::draw(self, &mut list, map, world, true);
                "动荡与危机"
            }
        };
        let title=register_caption(self.skin,title);
        self.desk_list(title, Some(&list), m, t, hits);
        *desk.published_list.borrow_mut() = Some((desk.drawer, title.to_owned(), list));
    }

    pub(crate) fn crisis_badge(&self, active: usize, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        if active == 0 { return; }
        let bounds = crisis_badge_bounds(self.size[0] as f32);
        let radius = bounds[2] * 0.5;
        let center = [bounds[0] + radius, bounds[1] + radius];
        let [x, y] = center;
        let hovering = (self.cursor[0] as f32 - x).hypot(self.cursor[1] as f32 - y) <= radius;
        let selected = self.hud.desk.drawer == Drawer::Crises;
        medallion_disc(m, [x, y + 2.], radius + 1., skin1900::alpha(palette().shade,210));
        medallion_disc(m, center, radius - 2., if selected || hovering { palette().accent } else { palette().face });
        for (r, w, color) in [(27., 3., palette().edge), (26., 1.2, palette().ivory), (23., 1.4, palette().gold), (20.5, 0.8, palette().edge)] {
            arc(m, center, r, 0., TAU, w, color);
        }
        for i in 0..16 {
            let (s, c) = (TAU * (i as f32 + 0.5) / 16.).sin_cos();
            let point = |r| [x + c * r, y + s * r];
            m.line(point(21.3), point(22.7), 0.8, palette().ivory);
        }

        // Separate silhouettes stay legible on the native HUD at one pixel per unit.
        let mut shape = |points: &[[f32; 2]], color| {
            let translated: Vec<_> = points.iter().map(|p| [x + p[0], y + p[1]]).collect();
            m.shape(&translated, color);
        };
        // Sword, flame and the two open leaves of the book.
        shape(&[[14., -15.], [14., -8.], [3., 5.], [0., 3.]], palette().ivory);
        shape(&[[1., 1.], [7., 6.], [5., 8.], [-1., 3.]], palette().gold);
        shape(&[[-8., -14.], [-3., -19.], [-4., -13.], [0., -10.], [-2., -5.], [-8., -5.], [-11., -9.]], [215, 142, 69, 255]);
        shape(&[[-8., -9.], [-5., -12.], [-3., -8.], [-5., -5.], [-8., -6.]], palette().ivory);
        shape(&[[-9., -5.], [-3., -5.], [-5., 3.], [-7., 3.]], palette().gold);
        shape(&[[-16., 5.], [-8., 5.], [0., 9.], [0., 17.], [-8., 13.], [-16., 13.]], palette().ivory);
        shape(&[[0., 9.], [8., 5.], [16., 5.], [16., 13.], [8., 13.], [0., 17.]], palette().edge);
        for offset in [0., 3.] {
            m.line([x - 14., y + 7. + offset], [x - 4., y + 9. + offset], 0.75, palette().edge);
            m.line([x + 4., y + 9. + offset], [x + 14., y + 7. + offset], 0.75, palette().edge);
        }

        let count = if active > 999 { "999+".into() } else { active.to_string() };
        let [bx, by] = [x + 18., y - 17.];
        medallion_disc(m, [bx, by], 10., palette().gold);
        medallion_disc(m, [bx, by], 8.7, [108, 41, 41, 255]);
        let scale = (16. / self.skin.width(&count, 0).max(1.)).min(0.62);
        let text_width = self.skin.width(&count, 0) * scale;
        self.skin.paragraph(t, &count, 0, [bx - text_width * 0.5, by - 6., text_width + 1., 15.], palette().ivory, scale);
        hits.push(Hit { area: bounds, action: act(Control::FocusCrisis) });
    }

    fn register_line(&self, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>, area: [f32;4],
        number: usize, label: &str, action: Action) {
        let [x,y,w,h]=area;
        let p=palette();
        let cy=y+h*0.5;
        let hovered=crate::lobby::contains(area,self.cursor);
        if hovered {
            skin1900::button(m,area,true,true);
        } else {
            m.rect(x+6.,y+h,w-12.,1.,p.line);
        }
        self.center(t,&format!("{number:02}"),5,[x+26.,cy-9.],32.,p.gold);
        m.rect(x+51.,cy-8.,1.,16.,p.edge);
        self.skin.text(t,label,0,[x+65.,cy-10.],w-94.,p.ivory);
        for sign in [-1.,1.] {m.line([x+w-21.,cy+sign*4.],[x+w-17.,cy],1.,p.gold);}
        hits.push(Hit {area,action});
    }

    // The three existing Forces tabs occupy their original rows. The current
    // tab is heading text, so only the other two receive button hit areas.
    fn force_tab(&self, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>,
        row: usize, area @ [x,y,w,h]: [f32;4], label: &str, action: Option<Action>) {
        let p = palette();
        let (cx, cy) = (x + 18., y + h * 0.5);
        if let Some(action) = action {
            self.button_face(m, area, false, true);
            hits.push(Hit { area, action });
            for s in [-1., 1.] {
                m.line([x+w-19.,cy+s*4.], [x+w-15.,cy], 1.3, p.gold);
            }
        } else {
            // Use the theme's active finish without hover or a new hit target.
            skin1900::button(m, area, true, true);
            super::diamond(m, [x+w-17.,cy], 3.8, p.gold);
        }
        let ink = if action.is_some() { p.gold } else { p.ivory };
        match row {
            0 => { // crossed sabres
                for s in [-1., 1.] {
                    m.shape(&[[cx+6.7*s,cy-7.5],[cx+6.1*s,cy-4.5],
                        [cx-3.4*s,cy+4.8],[cx-4.8*s,cy+3.4]], ink);
                    m.line([cx-2.3*s,cy+6.], [cx-6.*s,cy+2.3], 1.4, ink);
                    m.line([cx-4.*s,cy+4.], [cx-6.6*s,cy+6.6], 2., ink);
                }
            }
            1 => { // anchor
                m.rect(cx-1.,cy-5.,2.,12.,ink);
                m.rect(cx-4.5,cy-3.5,9.,1.5,ink);
                super::diamond(m,[cx,cy-6.],2.3,ink);
                for s in [-1.,1.] {
                    m.line([cx,cy+7.], [cx+s*6.,cy+3.5], 2., ink);
                    m.shape(&[[cx+s*7.,cy+0.2],[cx+s*7.,cy+5.],[cx+s*3.,cy+3.]],ink);
                }
            }
            _ => { // transport on water
                m.shape(&[[cx-8.,cy],[cx+8.,cy],[cx+4.,cy+4.],[cx-5.,cy+4.]],ink);
                m.rect(cx-4.,cy-3.5,8.,2.5,ink);
                m.rect(cx-1.,cy-7.,2.5,4.,ink);
                for d in [-7.,0.,7.] {
                    m.line([cx+d-3.,cy+6.8],[cx+d+2.,cy+5.8],1.35,ink);
                }
            }
        }
        m.rect(x+34.,cy-7.,1.,14.,p.edge);
        let span = w - 74.;
        let scale = (span / self.skin.width(label,0).max(1.)).min(1.);
        self.skin.text_scaled(t, label, 0, [x+45.,cy-10.*scale,span+1.], p.ivory, scale, false);
    }

    fn desk_list(&self, title: &str, list: Option<&List>, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>) {
        let desk=&self.hud.desk;
        // Size ordinary force lists from the whole list, never the scrolled tail.
        // Use the same wrapped rows for layout and painting.
        // Confirmation sheets replace the tabs. Only recognise actual tab actions.
        let has_force_tabs = |rows: &[Entry]| desk.drawer == Drawer::Forces
            && rows.iter().take(3).any(|e| matches!(e,
                Entry::Button(_, Action::Hud(Command::Gameplay(Control::Operations(
                    operations::Control::Tab(operations::Panel::Forces, _)))))));
        let mut force_rows = Vec::new();
        desk.forces_height.set(None);
        let ordinary=drawer_rect(self.size)[3];
        let fleet_limit=if desk.drawer==Drawer::Forces && desk.message.is_empty()
            && list.is_some_and(|list|list.fleet_heading.is_some()) {
            // Only a complete fleet detail can borrow the space above the controls.
            (self.size[1] as f32-2.*96.).max(ordinary)
        } else {ordinary};
        if let Some(list) = list.filter(|list| has_force_tabs(&list.entries)
            && list.route_summary.is_empty() && list.destination_pages.is_none()
            && (list.entries.len() as f32 * 24. + 117. < ordinary
                || (fleet_limit>ordinary && list.entries.len() as f32 * 24. + 117. <= fleet_limit))
            && list.entries.iter().all(|row| matches!(row, Entry::Text(..) | Entry::Button(..))
                || (list.fleet_heading.is_some() && matches!(row, Entry::Progress(..))))) {
            let width = drawer_rect(self.size)[2] - 44.;
            let mut needed = 66. + if desk.message.is_empty() { 51. } else { 94. };
            for row in &list.entries {
                match row {
                    Entry::Text(s, color) => {
                        for line in self.skin.wrapped_lines(s, 0, width, 1.) {
                            force_rows.push(Entry::Text(line, *color));
                            needed += 24.;
                        }
                    }
                    _ => {
                        // Fleet progress bars use the same 34 px stride as buttons.
                        force_rows.push(row.clone());
                        needed += 34.;
                    }
                }
            }
            if !force_rows.is_empty() {
                let height=if needed<=fleet_limit {needed} else {ordinary};
                desk.forces_height.set(Some((self.size, height)));
            }
        }
        let area @ [x, y, w, h] = self.hud.drawer_bounds(self.size);
        let p=palette();
        let register=desk.drawer==Drawer::Register;
        let events=desk.drawer==Drawer::Events;
        if register {desk.register_capacity.set(register_rows(h));}
        let margin=if register {w*0.09} else {22.};
        let left=x+margin;
        let width=w-2.*margin;
        hits.push(Hit { area, action: Action::Floating(self.hud.drawer_kind()) });
        skin1900::panel(m,area);
        skin1900::heading(m,area,56.);
        let fleet = list.filter(|_|desk.drawer==Drawer::Forces)
            .and_then(|rows|rows.fleet_heading.as_ref());
        if fleet.is_none() && (!events || list.is_none()) {
            self.center(t,title,1,[x+w*0.5,y+21.],w-114.,p.ivory);
        }
        // Keep the control inside the strip excluded from dragging by ui::floating.
        close_button(m,hits,[x+w-23.,y+21.],act(Control::Open(Drawer::Closed)));
        skin1900::rule(m,left,y+56.,width);
        let Some(list)=list else {
            self.skin.text(t,self.skin.choose("正在更新资料","Updating records"),0,[left,y+68.],width,p.muted);
            return;
        };
        let msg=&desk.message;
        let diplomatic=desk.drawer==Drawer::Diplomacy && msg.contains('\n');
        let receipt=matches!(desk.drawer, Drawer::Commerce | Drawer::Research | Drawer::Finance) && !msg.is_empty();
        let message_scale=if diplomatic || receipt {1.} else {0.84};
        let message_height=if diplomatic {
            let lines=self.skin.wrapped_lines(msg,0,width-20.,message_scale).len().max(2);
            (lines as f32*(super::HUD_FONT_EMS[0]+5.)+15.).ceil().min((h-149.).max(40.))
        } else if receipt {
            let lines = self.skin.wrapped_lines(msg, 0, width-20., message_scale).len();
            (lines as f32 * (super::HUD_FONT_EMS[0] + 5.) + 10.).ceil().min((h-174.).max(30.))
        } else {40.};
        let bottom=y+h-if msg.is_empty(){51.}else{54.+message_height};
        // Keep the current route in view while the player pages through controls.
        let unwrapped = if force_rows.is_empty() { list.entries.as_slice() } else { &[] };
        let mut entries=force_rows;
        let mut list_top = y + 66.;
        let nav_height = if list.destination_pages.is_some() { 34. } else { 0. };
        let line_height = ((bottom - list_top - nav_height - 38.) / list.route_summary.len().max(1) as f32).min(23.);
        for (i, line) in list.route_summary.iter().enumerate() {
            let color = if i == 0 { p.gold } else { p.ivory };
            if line_height >= 16. {
                let scale = (width / (self.skin.width(line, 0) + 1.)).min(line_height / 23.);
                self.skin.text_scaled(t, line, 0, [left, list_top, width], color, scale, false);
                list_top += line_height;
            } else {
                entries.push(Entry::Text(line.clone(), color));
            }
        }
        if let Some((page, pages)) = list.destination_pages {
            // Keep directory navigation fixed while the footer scrolls within a page.
            let part = (width - 12.) / 4.;
            for (i, (label, target)) in [
                (self.skin.choose("-10页", "-10"), page.checked_sub(10)),
                (self.skin.choose("上一页", "Prev"), page.checked_sub(1)),
                (self.skin.choose("下一页", "Next"), page.checked_add(1)),
                (self.skin.choose("+10页", "+10"), page.checked_add(10)),
            ].into_iter().enumerate() {
                let action = target.filter(|&n| n < pages)
                    .map(|n| act(Control::Commerce(commerce::Order::Page(n))));
                self.row(m, t, hits, [left + i as f32 * (part + 4.), list_top, part, 27.],
                    label, action, false);
            }
            list_top += nav_height;
        }
        // Keep the government columns or the treasury owner on every page.
        // Keep it out of the wheel count, page offsets and scrollbar extent.
        let (column_key,unwrapped)=match unwrapped.split_first() {
            Some((key @ Entry::DiplomaticRow(_,_,None),rows)) if desk.drawer==Drawer::Diplomacy =>
                (Some(key),rows),
            Some((key @ Entry::LedgerTitle(_),rows)) if desk.drawer==Drawer::Economy =>
                (Some(key),rows),
            _ => (None,unwrapped),
        };
        let key_height=if column_key.is_some() {24.} else {0.};
        list_top+=key_height;
        let mut event_rows=Vec::new();
        let mut starts=list.event_starts.iter().copied().peekable();
        for (source,row) in unwrapped.iter().cloned().enumerate() {
            if events && starts.peek()==Some(&source) {
                event_rows.push(entries.len());
                starts.next();
            }
            match row {
                Entry::Text(s,color) => {
                    for line in self.skin.wrapped_lines(&s,0,width,1.) {
                        entries.push(Entry::Text(line,color));
                    }
                }
                Entry::Headline(title,action) => {
                    // A headline can span pages. Every line opens the same dispatch.
                    for line in self.skin.wrapped_lines(&title,0,width-18.,1.) {
                        entries.push(Entry::Headline(line,action));
                    }
                }
                other => entries.push(other),
            }
        }
        desk.row_count.set(entries.len());
        let force_tabs = has_force_tabs(&entries);
        let row_height=|entry: &Entry| -> f32 {
            match entry {
                Entry::Text(_,_) | Entry::Headline(_,_) | Entry::DiplomaticRow(_,_,None)
                    | Entry::LedgerTitle(_)=>24.,
                Entry::LedgerRow(label,value,_) =>
                    if self.skin.width(label,0)+self.skin.width(value,0)+30.>width {46.} else {24.},
                Entry::Person(name,_)=>if self.skin.width(name,0)<=width-1. {24.} else {44.},
                Entry::Button(_,_) if register=>REGISTER_ROW_HEIGHT,
                _ if receipt && !list.route_summary.is_empty() && h < 410. => 32.,
                _=>34.,
            }
        };
        // Pack whole wrapped rows backwards, using the same height as painting.
        let page_before=|end: usize| {
            let mut room=bottom-list_top;
            let mut start=end;
            while start>0 {
                let height=row_height(&entries[start-1]);
                if height>room {break;}
                room-=height;
                start-=1;
            }
            start
        };
        let fleet_detail=fleet.is_some() && force_tabs && list.route_summary.is_empty()
            && list.destination_pages.is_none();
        let last_start=if fleet_detail {page_before(entries.len())} else {entries.len()};
        let offset=desk.offset.min(entries.len().saturating_sub(1)).min(last_start);
        let mut event_previous=0;
        let mut event_context=None;
        let mut limit=entries.len();
        if events {
            // One forward pass defines both button directions. A wheel offset
            // can begin inside any record, so measure its suffix independently.
            if event_rows.is_empty() {event_rows.push(0);}
            event_rows.push(entries.len());
            let room=bottom-list_top;
            let mut used=0.;
            let mut start=0;
            'records: for (record,pair) in event_rows.windows(2).enumerate() {
                let (first,last)=(pair[0],pair[1]);
                // A wheel scroll or a long entry can start inside a record.
                // Repeat only its actual, unwrapped heading in the title strip.
                if first<offset && offset<last {
                    if let Some(Entry::Text(heading,ink))=list.event_starts.get(record)
                        .and_then(|&source|list.entries.get(source)) {
                        if *ink==p.gold {event_context=Some(heading);}
                    }
                }
                let height=entries[first..last].iter().map(&row_height).sum::<f32>();
                for i in first..last {
                    if i==offset && start!=offset {
                        event_previous=start;
                        start=offset;
                        used=0.;
                    }
                    let stride=row_height(&entries[i]);
                    // Even an oversized record should start on a fresh page.
                    let need=if i==first {height.min(room)} else {stride};
                    if i>start && used+need>room {
                        if i>offset {
                            limit=i;
                            break 'records;
                        }
                        event_previous=start;
                        start=i;
                        used=0.;
                    }
                    used+=stride;
                }
            }
            let top=if event_context.is_some() {6.} else {21.};
            self.center(t,title,1,[x+w*0.5,y+top],w-114.,p.ivory);
            if let Some(heading)=event_context {
                self.skin.tab_label(t,heading,[x+57.,y+31.,w-114.,21.],p.gold);
            }
        }
        if let Some((number,port)) = fleet {
            let fleet_label=self.skin.choose("舰队","Fleet");
            let caption = if offset > 3 {
                let home=self.skin.choose("母港","Home port");
                format!("{fleet_label} {number} · {home} {port}")
            } else {
                format!("{title} · {fleet_label} {number}")
            };
            let span=(w-106.).max(1.);
            let run=self.skin.width(&caption,1);
            let scale=(span/(run+1.)).min(1.);
            self.skin.text_scaled(t,&caption,1,
                [x+(w-run*scale)*0.5,y+21.+11.*(1.-scale),span],p.ivory,scale,false);
        }
        let mut yy=list_top-key_height;
        let mut end=offset;
        for entry in column_key.into_iter().chain(&entries[offset..limit]) {
            let height=row_height(entry);
            if yy+height>bottom {break;}
            let a=[left,yy,width,29.];
            match entry {
                Entry::LedgerTitle(name) => {
                    let continuation=yy<list_top && matches!(entries.get(offset),Some(Entry::LedgerRow(_,_,true)));
                    let caption=if continuation {
                        format!("{name} · {}",self.skin.choose("国内市场报价","Domestic market quotes"))
                    } else {name.clone()};
                    m.rect(left,yy,width,23.,skin1900::alpha(p.shade,180));
                    m.rect(left,yy+22.,width,1.,p.edge);
                    let span=width-14.;
                    let scale=(span/(self.skin.width(&caption,0)+1.)).min(1.);
                    self.skin.text_scaled(t,&caption,0,[left+7.,yy+11.-10.*scale,span],p.gold,scale,false);
                }
                Entry::LedgerRow(label,value,quote) => {
                    let split=height>24.;
                    let span=width-14.;
                    let fill=if !*quote {skin1900::alpha(p.raised,105)}
                        else if end%2==0 {skin1900::alpha(p.shade,110)}
                        else {skin1900::alpha(p.raised,45)};
                    m.rect(left,yy,width,height-1.,fill);
                    for (text,right,ink) in [(label,false,p.ivory),(value,true,if *quote {p.ivory} else {p.gold})] {
                        let scale=(span/(self.skin.width(text,0)+1.)).min(1.);
                        let anchor=if right {left+width-7.} else {left+7.};
                        let cy=yy+if split && right {34.} else {12.};
                        self.skin.text_scaled(t,text,0,[anchor,cy-10.*scale,span],ink,scale,right);
                    }
                }
                Entry::DiplomaticRow(name, score, action) => {
                    // Use only the published signed score. Conflict text belongs to the name column.
                    let value = if action.is_some() { score.parse::<i16>().ok() } else { None };
                    let score_ink = match value {
                        Some(n) if n > 0 => p.success,
                        Some(n) if n < 0 => p.danger,
                        Some(_) => skin1900::alpha(p.muted, 224),
                        None => p.gold,
                    };
                    if let Some(action) = action {
                        let hover = crate::lobby::contains(a,self.cursor);
                        let fill = if hover { p.raised } else if end % 2 == 0 {
                            skin1900::alpha(p.raised,90)
                        } else { skin1900::alpha(p.shade,148) };
                        m.rect(left,yy,width,29.,fill);
                        m.rect(left,yy+28.,width,1.,skin1900::alpha(p.line,142));
                        if value.is_some_and(|n| n != 0) {
                            m.rect(left+width-80.,yy+7.,2.,15.,score_ink);
                        } else {
                            m.rect(left+width-80.,yy+4.,1.,21.,skin1900::alpha(p.line,175));
                        }
                        if hover {m.rect(left,yy,3.,29.,p.gold);}
                        hits.push(Hit { area: a, action: *action });
                    } else {
                        m.rect(left,yy,width,22.,skin1900::alpha(p.shade,175));
                        m.rect(left,yy+21.,width,1.,p.edge);
                    }
                    let ink = if action.is_some() { p.ivory } else { p.gold };
                    let cy = yy + if action.is_some() { 14.5 } else { 10. };
                    let score_width = 66.;
                    let span = width - score_width - 29.;
                    let scale = (span / (self.skin.width(name, 0) + 1.)).min(1.);
                    self.skin.text_scaled(t, name, 0, [left+9., cy-10.*scale, span], ink, scale, false);
                    self.skin.text_scaled(t, score, 0, [left+width-9., cy-10., score_width], score_ink, 1., true);
                }
                Entry::RouteControls(buttons) => {
                    let stride = (width + 6.) / buttons.len() as f32;
                    for (i, (label, action)) in buttons.iter().enumerate() {
                        self.desk_button(m,t,hits,[left + i as f32 * stride, yy, stride-6.,29.],
                            label,*action,false);
                    }
                }
                Entry::FinanceTabs(active)=>{
                    let span=(width+4.)/3.;
                    for (i,(zh,en)) in [("企业经营","Firms"),("贷款与银行","Credit"),("破产与兼并","Estates")].into_iter().enumerate() {
                        let area=[left+span*i as f32,yy,span-4.,29.];
                        self.button_face(m,area,*active==i,true);
                        self.skin.tab_label(t,self.skin.choose(zh,en),area,if *active==i {p.gold} else {p.ivory});
                        if *active!=i {
                            let action=act(Control::Operations(operations::Control::Tab(operations::Panel::Finance,i)));
                            hits.push(Hit {area,action});
                        }
                    }
                }
                Entry::Button(label, action) if force_tabs && end < 3 =>
                    self.force_tab(m,t,hits,end,a,label,Some(*action)),
                Entry::Text(label, _) if force_tabs && end < 3 =>
                    self.force_tab(m,t,hits,end,[left,yy,width,height-2.],label,None),
                Entry::Text(s,c) if desk.drawer == Drawer::Forces => {
                    if *c == p.gold {
                        m.rect(left-7.,yy+3.,2.,15.,p.edge);
                        m.rect(left,yy+21.,width,1.,p.line);
                    } else if *c == p.muted {
                        m.rect(left-7.,yy+1.,2.,22.,p.line);
                    }
                    self.skin.text(t,s,0,[left,yy],width+1.,*c);
                }
                Entry::Text(s,c) if events => {
                    if *c==p.gold {
                        // Headings retain their full text width and original stride.
                        if end>offset && event_rows.binary_search(&end).is_ok() {
                            m.rect(left,yy-2.,width,1.,p.line);
                        }
                        m.rect(left-7.,yy+3.,2.,15.,p.gold);
                    }
                    self.skin.text_raw(t,s,0,[left,yy],width+1.,*c);
                }
                Entry::Text(s,c) if desk.drawer==Drawer::Telegraph=>
                    self.skin.text_raw(t,s,0,[left,yy],width+1.,*c),
                Entry::Text(s,c)=>self.skin.text(t,s,0,[left,yy],width+1.,*c),
                Entry::Headline(line,action)=>{
                    let area=[left,yy,width,height];
                    let hovered=crate::lobby::contains(area,self.cursor);
                    m.rect(left,yy,width,height,if hovered {p.accent} else {p.shade});
                    self.skin.text_raw(t,line,0,[left+9.,yy],width-17.,p.ivory);
                    hits.push(Hit {area,action:*action});
                }
                Entry::Person(name,color)=>{
                    self.skin.person_name(t,name,0,[left,yy,width,height-2.],*color,1.);
                }
                Entry::Button(label,action) if register=>{
                    self.register_line(m,t,hits,[left,yy,width,34.],end+1,label,*action);
                }
                Entry::Button(label,action)=>self.desk_button(m,t,hits,a,label,*action,false),
                Entry::Parent(label,action)=>{
                    back_button(m,hits,[left,yy,41.,29.],*action);
                    self.skin.text(t,label,0,[left+48.,yy+4.],width-48.,p.ivory);
                }
                Entry::Category(label,index)=>{
                    let selected=desk.category==*index;
                    self.desk_button(m,t,hits,a,label,act(Control::Category(*index)),selected);
                    if selected {super::diamond(m,[left+width-18.,yy+14.],4.,p.gold);}
                }
                Entry::Progress(s,frac)=>{
                    self.skin.text(t,s,0,[left,yy],width,p.ivory);
                    m.rect(left,yy+23.,width,4.,p.line);
                    m.rect(left,yy+23.,width*frac.clamp(0.,1.),4.,p.gold);
                }
            }
            if column_key.is_none() || !(matches!(entry,Entry::DiplomaticRow(_,_,None))
                || (yy<list_top && matches!(entry,Entry::LedgerTitle(_)))) {
                end+=1;
            }
            yy+=height;
        }
        if diplomatic || receipt {
            // Keep the recorded outcome beside the controls even on a tall drawer.
            let top=(yy+6.).min(bottom+2.);
            m.rect(left,top,width,message_height,p.shade);
            m.rect(left,top,3.,message_height,p.gold);
            let inset=if receipt {4.} else {6.};
            self.skin.paragraph(t,msg,0,[left+12.,top+inset,width-20.,message_height-inset],p.ivory,message_scale);
        } else if !msg.is_empty() {
            self.skin.paragraph(t,msg,0,[left,bottom+2.,width,message_height],p.gold,message_scale);
        }
        let footer=y+h-44.;
        if !matches!(desk.drawer,Drawer::Register|Drawer::Region(_)) {
            let parent=list.back.unwrap_or_else(|| {
                if desk.register_return.is_some() {
                    let height=self.hud.register_bounds(self.size)[3];
                    Control::Open(Drawer::RegisterBack(register_rows(height)))
                } else {
                    Control::Open(Drawer::Register)
                }
            });
            back_button(m,hits,[left,footer,36.,27.],act(parent));
        }
        if events && end>offset {
            // Use the margins of the existing title strip, clear of its close button.
            let side=(w-self.skin.width(title,1).min(w-114.))*0.5-8.;
            let cue_y=if event_context.is_some() {9.} else {24.};
            for (index,caption,anchor,span,right) in [
                (offset,self.skin.choose("接上页","Cont."),x+16.,side-16.,false),
                (end,self.skin.choose("下页续","More"),x+w-58.,side-58.,true),
            ] {
                if span>0. && event_rows.binary_search(&index).is_err() {
                    let scale=(span/(self.skin.width(caption,0)+1.)).min(1.);
                    self.skin.text_scaled(t,caption,0,[anchor,y+cue_y+10.*(1.-scale),span],p.muted,scale,right);
                }
            }
        }
        let paged=offset>0 || end<entries.len();
        let part=((width-51.)*0.5).min(86.);
        if (register || events) && end>offset {
            let start=left+if register {0.} else {42.};
            let span=left+width-start-if paged {2.*part+12.} else {0.};
            if span>0. {
                // Count painted rows, including wrapped lines and pending choices.
                let range=if offset+1==end {end.to_string()} else {format!("{}–{end}",offset+1)};
                let label=|rows:&str|if self.skin.english() {format!("Rows {rows}")} else {format!("{rows} 行")};
                let mut caption=label(&format!("{range} / {}",entries.len()));
                if self.skin.width(&caption,0)*0.78>span {caption=label(&range);}
                let scale=(span/(self.skin.width(&caption,0)+1.)).min(1.);
                self.skin.text_scaled(t,&caption,0,[start,footer+4.+10.*(1.-scale),span],p.muted,scale,false);
            }
        }
        if paged {
            // Scrolling a screen of destinations leaves the directory page unchanged.
            let directory = desk.drawer == Drawer::Commerce && entries.iter().any(|e|
                matches!(e, Entry::Button(_, Action::Hud(Command::Gameplay(
                    Control::Commerce(commerce::Order::Destination(_)))))));
            let prev = if directory || fleet_detail { self.skin.choose("上一屏","Scroll up") } else { self.skin.choose("上一页","Previous") };
            let next_screen = if directory || fleet_detail { self.skin.choose("下一屏","Scroll down") } else { self.skin.choose("下一页","Next") };
            if fleet_detail && end>offset {
                let span=width-2.*part-58.;
                let range=format!("{}–{} / {}",offset+1,end,entries.len());
                let label=if self.skin.english() {format!("Rows {range}")} else {format!("{range} 行")};
                let caption=if self.skin.width(&label,0)+2.<=span {&label} else {&range};
                let run=self.skin.width(caption,0);
                if run+2.<=span {
                    self.skin.text(t,caption,0,[(left+44.+(span-run)*0.5).round(),footer+4.],run+2.,p.muted);
                }
            }
            let previous=if events {event_previous}
            else if register || fleet_detail || column_key.is_some() {page_before(offset)}
            else {offset.saturating_sub((end-offset).max(1))};
            for (i,(label,next,enabled)) in [
                (prev,previous,offset>0),
                (next_screen,end.min(last_start),end<entries.len()),
            ].into_iter().enumerate() {
                let xpos=left+width-part-(1-i) as f32*(part+6.);
                let fleet_scroll=fleet_detail && self.skin.english();
                self.row(m,t,hits,[xpos,footer,part,27.],if fleet_scroll {""} else {label},
                    enabled.then_some(act(Control::Scroll(next))),false);
                if fleet_scroll {
                    // Keep both directions legible inside the original scrolling controls.
                    let span=part-10.;
                    let run=self.skin.width(label,0);
                    let scale=(span/(run+1.)).min(1.);
                    self.skin.text_scaled(t,label,0,
                        [xpos+(part-run*scale)*0.5,footer+(27.-21.*scale)*0.5,span],
                        if enabled {p.ivory} else {p.muted},scale,false);
                }
            }
            if let Some((track,thumb))=super::drawer_scrollbar([x,list_top+1.,w,bottom-list_top-1.],end-offset,entries.len(),offset) {
                m.rect(track[0],track[1],1.,track[3],p.line);
                m.rect(thumb[0]-1.,thumb[1],3.,thumb[3],p.gold);
            }
        }
    }
}
