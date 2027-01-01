//! The open book is a view of a single world. Navigation never calls a
//! mutating world method and no appointments are created by opening a page.
use super::{act, back_button, close_button, palette, register_rows, skin1900, Control, Desk,
    Display, Drawer, Hit, Mesh};
use crate::ui::Action;
use std::{cell::{Cell, RefCell}, io};
use wwo_map_lab::{
    formal_bootstrap::{
        allocation::{AllocationChange, Priority, Satisfaction},
        council::{meeting_date as date, PoolQuote, Ballot, Directory, Levy, Measure, Negotiation, PolicyAxis, Request, Stage},
        market_party::OrgId,
        organization_registration::{AssociationApplication, AssociationForm},
        regime::ConstitutionCommand, InitialWorld,
    },
    negotiation_balance::Balance,
    org_core::{OfficeCommand, Org, Power, Principal},
};

mod sheets;
mod painting;
pub(super) use painting::draw;

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum Tab {
    #[default] Summary, Charter, Factions, Assets, Motions, Hierarchy,
}

impl Tab {
    const ALL: [(Self, &'static str); 6] = [
        (Self::Summary, "概况"), (Self::Charter, "章程人事"), (Self::Factions, "派系"),
        (Self::Assets, "资产分配"), (Self::Motions, "议案"), (Self::Hierarchy, "隶属"),
    ];
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ProjectFilter { All, Active, Waiting, Manual }

#[derive(Clone)]
enum Page {
    Main(Tab),
    Projects(ProjectFilter),
    Item(String),
    Issue(Measure),
    Motion(u64),
    Talk(Negotiation),
    Agreements,
    Journal,
    FactoryWork,
    CharterList,
    OfficeList,
    Constitution,
    Weights(Power),
    Confirm(Decision),
}

#[derive(Clone)]
enum Decision {
    Leave,
    Partnership(i64),
    LaborEntry((String,i64,i64,i64)),
    ApplyDock(i64, i64),
    CancelDock(i64),
    ApplyFactory(String, String, i64),
    CancelFactory(String, i64),
    LeaveFactory(String),
    Chair(usize),
    ReturnMandate(usize, (i64, Option<u64>)),
    Office(OfficeCommand),
    Credential(OrgId, bool),
    Constitution(ConstitutionCommand),
    Issue(Measure),
    Sponsor(usize, Measure),
    GuestAuthor(String),
    Liaison(String),
    PoolCover(PoolQuote),
    IncomeCover((u64,String,String,i64,i64,i64,i64)),
    Consumer(u64,u8,String),
    Pension(u64,u8,String),
    InjuryCover((u64,String,String,i64,i64)),
    DisclosureAppeal(u64),
    Settlement(u64,u8,String),
    WageTerms(u64),
    Conference(u64),
    Mandate(u64,Option<(u64,bool)>),
    Agree(Negotiation),
    Vote(u64, Principal, Ballot),
}

impl Decision {
    fn personal_work_title(&self) -> Option<&'static str> {
        match self {
            Self::ApplyDock(..) => Some("报名卸货班"),
            Self::CancelDock(_) => Some("撤回卸货报名"),
            Self::ApplyFactory(..) => Some("报名工厂班"),
            Self::CancelFactory(..) => Some("撤回工厂报名"),
            Self::LeaveFactory(_) => Some("工厂离职"),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Choice {
    Draft(AssociationForm, i64),
    Sign(AssociationApplication),
    Section(Tab),
    Detail(Page),
    Terms(Negotiation),
    DeclineExchange,
    Visit(OrgId),
    Docket(OrgId),
    Enroll,
    Support(Option<usize>),
    Affiliate(Option<usize>),
    Commit(Decision),
}

#[derive(Clone, Copy)]
pub enum Input {
    Directory(Directory), DirectoryPage(usize), Switch(usize), Back, Row(u64, usize), Refresh,
    Search, Caret(usize), Clear, Found,
}

#[derive(Default)]
pub(crate) struct State {
    filter: Directory,
    query: String,
    // UTF-8 byte boundaries in the committed text. IME composition lives
    // outside the query so a partial syllable never filters the directory.
    caret: usize,
    anchor: usize,
    pub(crate) preedit: String,
    pub(crate) ime_position: Cell<[f32; 2]>,
    pub(crate) searching: bool,
    index: usize,
    selected: Option<OrgId>,
    forming: Option<(AssociationForm, i64)>,
    tab: Tab,
    trail: Vec<(Page, usize)>,
    directory: RefCell<Option<Catalog>>,
    sheet: RefCell<Option<Sheet>>,
    generation: Cell<u64>,
}

struct Catalog {
    day: i64,
    place: Option<String>,
    list: Vec<OrgId>,
}

struct Sheet {
    hour: i64,
    generation: u64,
    id: Option<OrgId>,
    title: String,
    identity: String,
    rows: Vec<Line>,
    choices: Vec<Choice>,
    visible: Vec<(String, String, bool, usize)>,
    start: usize,
    total: usize,
    per_page: usize,
}

enum Line {
    Section(String),
    Note(String),
    Fact(String, String),
    Officeholder(crate::formal_ui::mirror_avatar::Likeness, String, String),
    Text(String),
    Bar(String, u32, u32),
    Options(Vec<(String, Option<usize>, bool)>),
    Scale(Balance, f64, f64, bool),
}

impl Sheet {
    fn section(&mut self, title: impl Into<String>) { self.rows.push(Line::Section(title.into())); }
    fn note(&mut self, text: impl Into<String>) { self.rows.push(Line::Note(text.into())); }
    fn text(&mut self, text: impl Into<String>) { self.rows.push(Line::Text(text.into())); }
    fn fact(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.rows.push(Line::Fact(key.into(), value.into()));
    }
    fn bar(&mut self, key: impl Into<String>, value: u32, total: u32) {
        self.rows.push(Line::Bar(key.into(), value, total));
    }
    fn store(&mut self, choice: Choice) -> usize {
        let n = self.choices.len();
        self.choices.push(choice);
        n
    }
    fn button(&mut self, label: impl Into<String>, choice: Choice) {
        self.options([(label.into(), Some(choice), false)]);
    }
    fn confirm(&mut self, label: impl Into<String>, decision: Decision) {
        self.button(label, Choice::Detail(Page::Confirm(decision)));
    }
    fn options(&mut self, items: impl IntoIterator<Item=(String, Option<Choice>, bool)>) {
        let entries: Vec<_> = items.into_iter().map(|(label, choice, on)| {
            (label, choice.map(|c| self.store(c)), on)
        }).collect();
        if !entries.is_empty() { self.rows.push(Line::Options(entries)); }
    }
}

impl State {
    fn default_section(&mut self) {
        self.section(if self.filter == Directory::Proceedings { Tab::Motions } else { Tab::Summary });
    }
    fn restart_list(&mut self) {
        self.index = 0;
        self.selected = None;
        self.default_section();
        self.invalidate();
    }
    pub(crate) fn type_query(&mut self, text: &str) {
        self.preedit.clear();
        let room = 48 - (self.query.chars().count() - self.selection().chars().count());
        let insertion: String = text.chars().filter(|c| !c.is_control()).take(room).collect();
        if insertion.is_empty() { return; }
        self.replace_selection(&insertion);
    }
    fn range(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub(crate) fn selection(&self) -> &str { &self.query[self.range()] }
    pub(crate) fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.query.len();
    }
    fn replace_selection(&mut self, text: &str) {
        let range = self.range();
        self.caret = range.start + text.len();
        self.anchor = self.caret;
        self.query.replace_range(range, text);
        self.restart_list();
    }
    pub(crate) fn move_caret(&mut self, right: bool, edge: bool, extend: bool) {
        self.caret = if edge {
            if right { self.query.len() } else { 0 }
        } else if !extend && self.caret != self.anchor {
            if right { self.range().end } else { self.range().start }
        } else if right {
            self.caret + self.query[self.caret..].chars().next().map_or(0, char::len_utf8)
        } else {
            self.caret - self.query[..self.caret].chars().next_back().map_or(0, char::len_utf8)
        };
        if !extend { self.anchor = self.caret; }
    }
    pub(crate) fn delete_query(&mut self, forward: bool) {
        if self.selection().is_empty() { self.move_caret(forward, false, true); }
        if !self.selection().is_empty() { self.replace_selection(""); }
    }
    fn clear_query(&mut self) {
        self.select_all();
        self.replace_selection("");
    }
    pub(crate) fn end_search(&mut self) {
        self.searching = false;
        self.preedit.clear();
        self.anchor = self.caret;
    }
    pub(crate) fn browse(&mut self, down: bool) {
        let Some((start, page, total)) = self.sheet.get_mut().as_ref()
            .map(|s| (s.start, s.per_page, s.total)) else { return };
        let to = if down { start + page } else { start.saturating_sub(page) };
        if to == start || to >= total { return; }
        self.index = to;
        self.selected = None;
        self.default_section();
    }
    pub(crate) fn visit(&mut self, id: OrgId) {
        self.selected = Some(id);
        self.section(Tab::Summary);
    }
    fn section(&mut self, tab: Tab) {
        self.forming = None;
        self.tab = tab;
        self.trail.clear();
        self.sheet.take();
    }
    pub(crate) fn back(&mut self) -> bool {
        self.sheet.take();
        if self.forming.take().is_some() { return true; }
        if self.trail.pop().is_some() { return true; }
        if self.tab != Tab::Summary { self.section(Tab::Summary); return true; }
        false
    }
    fn invalidate(&mut self) {
        self.directory.take();
        self.sheet.take();
    }
    fn refresh(&self, w: &InitialWorld, per_page: usize) {
        let today = w.clock().current_day();
        let hour = w.clock().current_hour();
        let place = w.player_current_place();
        let mut catalog = self.directory.borrow_mut();
        if catalog.as_ref().is_none_or(|d| d.day != today || d.place.as_deref() != place) {
            let mut list = w.find_organizations(self.filter, &self.query);
            if self.filter == Directory::Proceedings {
                list.sort_by_cached_key(|id| w.next_council_business(id)
                    .map_or((u8::MAX, i64::MAX), |(rank, day, _)| (rank, day)));
            }
            *catalog = Some(Catalog { day: today, place: place.map(str::to_owned), list });
            self.sheet.take();
        }
        if self.sheet.borrow().as_ref().is_some_and(|s| s.hour == hour && s.per_page == per_page) {
            return;
        }
        let list = &catalog.as_ref().unwrap().list;
        let start = self.index.min(list.len().saturating_sub(1)) / per_page * per_page;
        let id = self.selected.clone().or_else(|| list.get(start).cloned());
        let generation = self.generation.get().wrapping_add(1);
        self.generation.set(generation);
        let mut sheet = Sheet { hour, generation, id: id.clone(), title: String::new(),
            identity: String::new(), rows: Vec::new(), choices: Vec::new(),
            visible: Vec::new(), start, total: list.len(), per_page };
        for other in list.iter().skip(start).take(per_page) {
            let Ok(org) = w.organization_registry().get(other) else { continue };
            let docket = self.filter == Directory::Proceedings;
            let n = sheet.store(if docket { Choice::Docket(other.clone()) } else { Choice::Visit(other.clone()) });
            let agenda = (docket || self.filter == Directory::Mine)
                .then(|| w.next_council_business(other)).flatten();
            let desc = match agenda {
                Some((0, day, _)) => format!("可表决  ·  距决定 {} 日", (day-today).max(0)),
                Some((1 | 3, day, stage)) if docket => format!("{stage}  ·  {}", date(day)),
                Some((_, _, stage)) if docket => format!("{}  ·  {stage}", org.kind().label()),
                _ => {
                    let marker = if w.can_join_local_association(other.as_str()) { "可加入" } else { w.council_role(other) };
                    format!("{}  ·  {}", org.kind().label(), marker)
                }
            };
            sheet.visible.push((w.council_name(other), desc, id.as_ref() == Some(other), n));
        }
        if let Some((form, fee)) = self.forming {
            sheet.application(w, form, fee);
        } else if let Some(id) = id {
            match w.organization_registry().get(&id) {
                Ok(org) if w.convened(org) && (w.council_access(&id) > 0 || w.has_capital_mandate(&id)) => {
                    let page = self.trail.last().map(|v| v.0.clone()).unwrap_or(Page::Main(self.tab));
                    let work = match &page {
                        Page::FactoryWork => Some("工厂上工与薪资"),
                        Page::Confirm(action) => action.personal_work_title(),
                        _ => None,
                    };
                    if let Some(title) = work {
                        sheet.title = title.into();
                        sheet.identity = format!("个人事务  ·  {}", date(today));
                        for row in &mut sheet.visible { row.2 = false; }
                    } else {
                        sheet.title = w.council_name(&id);
                        sheet.identity = format!("{}  ·  {}  ·  {}",
                            org.kind().label(), w.council_role(&id), date(today));
                    }
                    sheet.populate(w, &id, org, page);
                }
                _ => {
                    sheet.title = "组织资料已变更".into();
                    sheet.note("该组织已退出或资料不再公开，请从名录重新选择。");
                }
            }
        } else {
            if self.query.trim().is_empty() {
                sheet.title = "此分类暂无可查组织".into();
                sheet.note("可从当地名录查询驻地组织，或切换至其他分类。");
            } else {
                sheet.title = "当前分类没有匹配项".into();
                sheet.note("可按组织、驻地或国家检索。切换分类会保留检索词。");
            }
        }
        *self.sheet.borrow_mut() = Some(sheet);
    }
}

#[cfg(windows)]
pub(crate) fn apply(input: Input, desk: &mut Desk, w: &mut InitialWorld) -> io::Result<bool> {
    if desk.drawer != Drawer::Council { return Ok(false); }
    let state = &mut desk.council;
    let old_offset = std::mem::take(&mut desk.offset);
    desk.message.clear();
    let mut changed = false;
    if !matches!(input, Input::Search | Input::Caret(_)) { state.end_search(); }
    match input {
        Input::Found => {
            if state.forming.is_some() { state.back(); }
            else {
                state.forming = Some((AssociationForm::default(), AssociationForm::FEES[0]));
                state.sheet.take();
            }
        }
        Input::Search => {
            state.searching = true;
            state.move_caret(true, true, false);
            desk.offset = old_offset;
        }
        Input::Caret(index) => {
            if state.preedit.is_empty() && state.query.is_char_boundary(index) {
                state.searching = true;
                state.caret = index;
                state.anchor = index;
            }
            desk.offset = old_offset;
        }
        Input::Clear => state.clear_query(),
        Input::Refresh => { state.invalidate(); desk.offset = old_offset; }
        Input::Switch(i) => {
            if let Some((tab, _)) = Tab::ALL.get(i) { state.section(*tab); }
        }
        Input::Directory(filter) => {
            state.filter = filter;
            state.restart_list();
        }
        Input::DirectoryPage(start) => {
            state.index = start;
            state.selected = None;
            state.default_section();
        }
        Input::Back => {
            desk.offset = state.trail.last().map_or(0, |(_, offset)| *offset);
            state.back();
        }
        Input::Row(generation, index) => {
            let stale = || io::Error::other("当前资料已变化，请重新选择");
            let (id, choice) = {
                let sheet = state.sheet.borrow();
                let view = sheet.as_ref().filter(|v| v.generation == generation).ok_or_else(stale)?;
                (view.id.clone(), view.choices.get(index).cloned().ok_or_else(stale)?)
            };
            state.sheet.take();
            let id = match &choice {
                Choice::Draft(form, fee) if state.forming.is_some() => {
                    state.forming = Some((*form, *fee));
                    return Ok(false);
                }
                Choice::Sign(application) if state.forming.is_some() => {
                    let id = w.sign_association_application(application)?;
                    desk.message = "发起人已签署。会费已从本人账户转入本会基金。".into();
                    state.filter = Directory::Mine;
                    state.clear_query();
                    state.visit(id);
                    return Ok(true);
                }
                Choice::Visit(id) => { state.visit(id.clone()); return Ok(false); }
                Choice::Docket(id) => {
                    state.selected = Some(id.clone());
                    state.section(Tab::Motions);
                    return Ok(false);
                }
                _ => id.ok_or_else(stale)?,
            };
            state.selected = Some(id.clone());
            if w.council_access(&id) == 0 && !w.has_capital_mandate(&id) { return Err(stale()); }
            match choice {
                Choice::Draft(..) | Choice::Sign(_) | Choice::Visit(_) | Choice::Docket(_) => return Err(stale()),
                Choice::Section(tab) => state.section(tab),
                Choice::Detail(Page::Projects(filter)) => {
                    if let Some((Page::Projects(current), _)) = state.trail.last_mut() {
                        *current = filter;
                    } else {
                        state.trail.push((Page::Projects(filter), old_offset));
                    }
                }
                Choice::Detail(page) => state.trail.push((page, old_offset)),
                Choice::DeclineExchange => {
                    let Some((Page::Talk(offer), offset)) = state.trail.last() else { return Err(stale()); };
                    if !matches!(offer.request, Request::Endorsement(_)) { return Err(stale()); }
                    desk.offset = *offset;
                    state.trail.pop();
                    desk.message = "已拒绝本次交换。未缴费、未登记新票，原有指示和协议不变。".into();
                }
                Choice::Terms(offer) => {
                    let Some((Page::Talk(terms), _)) = state.trail.last_mut() else { return Err(stale()); };
                    *terms = offer;
                    desk.offset = old_offset;
                }
                Choice::Enroll => {
                    w.join_local_association(id.as_str())?;
                    desk.message = "已登记为会员。可以支持派系，经营和表决仍需授权。".into();
                    state.section(Tab::Factions);
                    changed = true;
                }
                Choice::Support(slot) => {
                    w.support_faction(&id, slot)?;
                    desk.message = if slot.is_some() { "已登记支持立场。派系尚未承诺代提议案。" }
                        else { "已撤回支持。" }.into();
                    desk.offset = old_offset;
                    changed = true;
                }
                Choice::Affiliate(slot) => {
                    w.join_faction(&id, slot)?;
                    desk.message = if slot.is_some() { "已入派。代表权另行协商。" } else { "已退派并交回授权。" }.into();
                    desk.offset = old_offset;
                    changed = true;
                }
                Choice::Commit(decision) => {
                    let factory = matches!(&decision, Decision::ApplyFactory(..) | Decision::CancelFactory(..) | Decision::LeaveFactory(_));
                    let (tab, msg) = commit(w, &id, decision)?;
                    state.section(tab);
                    if factory { state.trail.push((Page::FactoryWork, 0)); }
                    desk.message = msg;
                    changed = true;
                }
            }
        }
    }
    if changed { state.invalidate(); }
    Ok(changed)
}

fn commit(w: &mut InitialWorld, id: &OrgId, decision: Decision) -> io::Result<(Tab, String)> {
    Ok(match decision {
        Decision::Leave => {
            w.leave_local_association(id.as_str())?;
            (Tab::Summary, "已退出组织，相关派系授权已注销。".into())
        }
        Decision::Partnership(price) => {
            if w.organization_partnership_offer(id.as_str()) != Some(price) {
                return Err(io::Error::other("出资条件已改变，请重新查看"));
            }
            w.accept_organization_partnership(id.as_str())?;
            (Tab::Assets, "出资已在本人账户和企业账本登记。".into())
        }
        Decision::ApplyDock(day, wage) => {
            w.apply_dock_work(id.as_str(), day, wage)?;
            (Tab::Summary, "卸货班已报名。请在概况查录用和结薪记录。".into())
        }
        Decision::ApplyFactory(site, operator, start) => {
            w.apply_factory_shift(&site, &operator, start)?;
            (Tab::Summary, "工厂班次已登记，按实做结薪。".into())
        }
        Decision::CancelFactory(site, start) => {
            w.cancel_factory_shift(&site, start)?;
            (Tab::Summary, "工厂报名已撤回。".into())
        }
        Decision::LeaveFactory(operator) => {
            w.resign_factory(&operator)?;
            (Tab::Summary, "已离职，旧工资债权保留。".into())
        }
        Decision::CancelDock(day) => {
            w.cancel_dock_work(id.as_str(), day)?;
            (Tab::Summary, "已撤回本班报名。".into())
        }
        Decision::ReturnMandate(i, mandate) => {
            w.return_faction_mandate(id, i, mandate)?;
            (Tab::Factions, format!("已交还{}代表权，保留派籍和原有协议。", w.faction_name(id, i)))
        }
        Decision::Chair(i) => {
            w.seek_faction_chair(id, i)?;
            (Tab::Factions, format!("已取得{}领导职务。", w.faction_name(id, i)))
        }
        Decision::Office(cmd) => {
            w.issue_office_command(id, cmd)?;
            (Tab::Charter, "职务记录已更新，相关权力随任职关系转移。".into())
        }
        Decision::Credential(bloc, grant) => {
            w.change_civic_credential(id.as_str(), bloc.as_str(), grant)?;
            (Tab::Charter, if grant { "已签发议会资格，下次听证按实际支持计票。" }
                else { "已撤回议会资格，上次听证记录保留。" }.into())
        }
        Decision::Constitution(cmd) => {
            w.issue_constitution_command(id, cmd)?;
            (Tab::Charter, "已依现行宪制登记。".into())
        }
        Decision::Issue(measure) => {
            let tab = if matches!(measure, Measure::Allocate(_)) { Tab::Assets }
                else if matches!(measure, Measure::Affiliation { .. }) { Tab::Hierarchy } else { Tab::Charter };
            w.issue_organization_order(id, measure)?;
            (tab, "行政命令已生效。".into())
        }
        Decision::LaborEntry(q) => {
            w.sign_labor_entry(id.as_str(),&q)?;
            (Tab::Motions,"已付入会费并记入本会实名簿。".into())
        }
        Decision::GuestAuthor(key) => {
            w.sign_guest_author(id.as_str(),&key)?;
            (Tab::Motions,"本人已付稿纸款，本小时撰写。译页仅限本日晚课。".into())
        }
        Decision::Liaison(key)=>{
            w.sign_liaison(id.as_str(),&key)?;
            (Tab::Motions,"本会已付款并交付动员纸。次晨军方另核值班。".into())
        }
        Decision::PoolCover(q) => {
            w.take_pooled_cover(id,&q)?;
            (Tab::Motions,"异业保证和工会准备金分别冻结，尚未给付。".into())
        }
        Decision::IncomeCover(q) => {
            w.take_income_cover(id,&q)?;
            (Tab::Motions,format!("已在岗投保，工会冻结 {} 分。限原厂破产解约。",q.5))
        }
        Decision::Consumer(n,a,label) => (Tab::Motions,w.sign_consumer(id,n,a,&label)?),
        Decision::Pension(n,a,label) => (Tab::Motions,w.sign_pension(id,n,a,&label)?),
        Decision::InjuryCover(q) => {
            w.take_injury_cover(id,&q)?;
            (Tab::Motions,format!("已参保，工会预留 {} 分。限原合同岗位一次工伤。",q.3))
        }
        Decision::Settlement(ticket,action,label) => {
            (Tab::Motions,w.sign_settlement_choice(id.as_str(),ticket,action,&label)?)
        }
        Decision::DisclosureAppeal(n) => {
            w.sign_disclosure_appeal(id,n)?;
            (Tab::Motions,format!("本人申诉成立，第 {n} 号强制公开案已终止。上级恢复权限后须重新提案。"))
        }
        Decision::WageTerms(n) => {
            w.sign_wage_terms(id,n)?;
            (Tab::Motions,format!("第 {n} 号已签署当前阶段。调解建议须双方签收，补薪须等新班结算。"))
        }
        Decision::Conference(n) => {
            w.sign_conference(id,n)?;
            (Tab::Motions,format!("已签第 {n} 号联席授权，未改变章程。"))
        }
        Decision::Mandate(n,action) => {
            w.use_mandate(id,n,action)?;
            (Tab::Motions,format!("第 {n} 号单项委任已用印。"))
        }
        Decision::Sponsor(slot, measure) => {
            let n = w.propose_organization_measure(id, slot, measure)?;
            (Tab::Motions, format!("{}已提出第 {n} 号议案。", w.faction_name(id, slot)))
        }
        Decision::Agree(terms) => {
            let tab = if terms.request == Request::Representation { Tab::Factions } else { Tab::Motions };
            (tab, w.settle_council_offer(id, terms)?)
        }
        Decision::Vote(n, voice, vote) => {
            w.cast_organization_vote(id, n, voice, vote)?;
            if w.organization_motions(id).iter().any(|m|m.number==n && m.secret_ballot()) {
                (Tab::Motions,format!("第 {n} 号议案已封票。表决日前本人可调整。"))
            } else {
                (Tab::Motions, format!("第 {n} 号议案已登记{}。表决日前可调整未承诺的立场。", vote.label()))
            }
        }
    })
}
