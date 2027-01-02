//! Player-facing projection. Every row has one registered owner. The viewer
//! comes from the live world, never from an opening country or a selected map cell.
use super::*;
use crate::tech_pm::{catalog, ProductionMethod};
#[path="formal_personal_tech/adoption.rs"]
mod adoption;
pub(in crate::formal_bootstrap) use adoption::Adoption;

/// Only live, receipted classes of this sponsor. Seats are bookings, not graduates.
#[derive(Default)]
pub struct SchoolSummary {
    pub seats: u64,
    pub instructors: u64,
    pub lesson_hours: u64,
    pub practice_hours: u64,
    pub research_conditions: [bool; 2],
}

pub struct OrganizationTechnology<'a> {
    pub owner: &'a str,
    pub guidance:BTreeMap<&'a str,(&'static str,Option<String>)>,
    pub known: Vec<(&'a str, &'a Technology)>,
    pub adoption:BTreeMap<String,Vec<String>>,
    /// Unique subjects in the visible category. Signed and installed can overlap.
    pub adoption_totals:Option<[usize;4]>,
    pub active: Option<(ResearchProgress<'a>, &'a Technology)>,
    pub observations: Vec<(&'a str, &'a Technology, usize, u32, (&'static str, &'static str))>,
    pub methods: Vec<(&'static ProductionMethod, MethodStatus)>,
    pub order: Option<ResearchOrder>,
    pub autonomy: Option<ResearchOrder>,
    pub paused: bool,
    pub factory_teaching: bool,
    pub active_category: Option<Category>,
    pub school: Option<SchoolSummary>,
    pub named: BTreeMap<&'a str, ResearchOrder>,
    pub after: Option<ResearchOrder>,
    pub pause_after: bool,
    pub patent: Option<(bool,ResearchOrder)>,
    pub automatic_listing:bool,
    pub live_listing:bool,
    pub partnerships:Vec<(String,ResearchOrder)>,
    pub proposal_note:Option<String>,
    pub partner:Option<String>,
    pub news:Vec<(String,Option<ResearchOrder>)>,
    pub alloy:Vec<(String,Option<ResearchOrder>)>,
    pub flight:Vec<(String,Option<ResearchOrder>)>,
    pub spares:Vec<(String,Option<ResearchOrder>)>,
    pub grid:Vec<(String,Option<ResearchOrder>)>,
    pub refining:Vec<(String,Option<ResearchOrder>)>,
    pub freezing:Vec<(String,Option<ResearchOrder>)>,
    pub tracks:Vec<(String,Option<ResearchOrder>)>,
    pub welding:Vec<(String,Option<ResearchOrder>)>,
    pub intermodal:Vec<(String,Option<ResearchOrder>)>,
    pub trucks:Vec<(String,Option<ResearchOrder>)>,
    pub workshop_wait:Option<String>,
    pub drawings:Vec<DrawingOffer<'a>>,
    pub pending_license:Option<(&'a str,ResearchOrder)>,
    pub licensed_shifts:Option<usize>,
    pub workshop: Option<(usize, Option<usize>, bool)>,
}

pub struct DrawingOffer<'a> {
    pub seller:&'a str,
    pub place:&'a str,
    pub name:&'a str,
    pub here:bool,
    pub order:ResearchOrder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodStatus {
    Installed,
    Produced { day: u32, batches: i64 },
    Converting,
    Mastered,
    Researching,
}

#[derive(Clone, PartialEq, Eq)]
struct Attempt {
    id: String,
    start: i64,
    payment: Option<String>,
}

#[derive(Clone)]
enum Directive {
    Alloy(String),
    Flight(String),
    Spares(String),
    Grid(String),
    Refine(String),
    Track(String),
    Road(String),
    Prefab(String),
    Rebuild(String),
    Statistics(String),
    Train(String),
    Inquiry(String),
    Telephone(String),
    Weld(String),
    Freeze(String),
    Through(String),
    Truck(String),
    Arts(String),
    News(String),
    Propose(institutes::Proposal,bool),
    Collaborate{firm:String,subject:String,closed:i64},
    Patent { tech:String, listed:bool },
    Drawings { seller:String, tech:String },
    RecallDrawings { seller:String, minute:i64 },
    IdleToggle,
    CompletionToggle,
    Cancel,
    Assign { id: String, named: bool },
}

// Undiscovered project names remain private, even in the quote. All
// changes bind to the exact live attempt, including same-minute restarts.
#[derive(Clone)]
pub struct ResearchOrder {
    trial:Option<preliminary::Trial>,
    owner: String,
    action: Directive,
    previous: Option<Attempt>,
    pub days: u16,
    was_paused: bool,
    was_pending: bool,
}

/// UI-only personal passenger quote. It neither holds a seat nor authorizes
/// any withdrawal from the buyer's treasury.
pub struct PatentFare {
    order:ResearchOrder,
    person:String,
    origin:String,
    destination:String,
    departure:i64,
    arrival:i64,
    cost:i64,
}

impl PatentFare {
    pub fn details(&self,order:&ResearchOrder)->Option<(i64,i64,i64)> {
        if self.order.owner!=order.owner || self.order.days!=order.days || self.order.previous!=order.previous
            || self.order.was_paused!=order.was_paused || self.order.was_pending!=order.was_pending {return None;}
        match (&self.order.action,&order.action) {
            (Directive::Drawings{seller:a,tech:t},Directive::Drawings{seller:b,tech:u}) if a==b && t==u =>
                Some((self.cost,self.departure,self.arrival)),
            _=>None,
        }
    }
}

impl InitialWorld {
    pub fn quote_patent_trip(&mut self,order:&ResearchOrder)->io::Result<PatentFare> {
        self.ensure_no_incomplete_day()?;
        self.check_leisure()?;
        let Directive::Drawings{seller,tech}=&order.action else {return Err(invalid("未选中工艺挂牌"));};
        if !self.may_direct_research(&order.owner) || self.character_engine.commission.is_some()
            || self.current_attempt(&order.owner)!=order.previous
            || !self.public_drawings(&order.owner).iter().any(|&(s,t)|s==seller && t==tech)
            || self.technologies().get(tech).is_none_or(|t|t.research_days!=order.days) {
            return Err(invalid("工艺挂牌、买方权限或在途委任已变更"));
        }
        let destination=self.organization(seller).ok_or_else(||invalid("受访厂不存在"))?.place.clone();
        let origin=self.player_current_place().ok_or_else(||invalid("尚未到站"))?.to_owned();
        if origin==destination || !self.can_book_transport_to(&destination) {return Err(invalid("无须或不能前往该站"));}
        let plan=self.quote_player_travel(&destination,crate::transport::ModeSet::ALL)?;
        if plan.route().to!=destination {return Err(invalid("旅程无法直达登记接洽地点"));}
        Ok(PatentFare{order:order.clone(),person:self.player.clone(),origin,destination,
            departure:plan.first_departure_minute(),arrival:plan.arrival_minute(),cost:plan.fare_centimes()})
    }

    pub fn confirm_patent_trip(&mut self,quote:&PatentFare,order:&ResearchOrder)->io::Result<()> {
        if quote.details(order).is_none() || quote.person!=self.player {
            return Err(invalid("旅客或受访厂已变更"));
        }
        let current=self.quote_patent_trip(order)?;
        if current.origin!=quote.origin || current.destination!=quote.destination || current.cost!=quote.cost
            || current.departure!=quote.departure || current.arrival!=quote.arrival {
            return Err(invalid("个人旅票报价或时刻已变更，请重新询价"));
        }
        let Directive::Drawings{seller,tech}=&order.action else {return Err(invalid("工艺挂牌已失效"));};
        self.depart_career_visit(crate::formal_character::career_events::CareerVisit::PatentIntroduction{
            buyer:order.owner.clone(),grantor:seller.clone(),process:tech.clone()})?;
        Ok(())
    }
}
impl ResearchOrder {
    pub fn assignment_owner(&self) -> Option<&str> {
        matches!(&self.action, Directive::Assign { .. }).then_some(self.owner.as_str())
    }
    pub fn maximum_fee(&self)->i64{i64::from(self.days)+self.trial.as_ref().map_or(0,|t|t.total())}
    pub fn sample_note(&self)->Option<String>{
        if let Directive::Assign{id,..}=&self.action{return Some(self.trial.as_ref()?.detail(id));}
        None
    }
    pub fn shop_reservation(&self,world:&InitialWorld)->bool {
        matches!(&self.action,Directive::Assign{id,..} if world.shop_process_matches(&self.owner,id))
    }
    pub fn replacing(&self) -> bool { self.previous.is_some() }
    pub fn confirmation(&self) -> &'static str {
        match &self.action {
            Directive::Propose(_,true)=>"已撤回本届共研提议，未扣款",
            Directive::Propose(_,false)=>"提议已递交，未预扣。仅此届本题在有效期内通过院方评审后分摊付款。",
            Directive::Collaborate{..}=>"双方已实付，仅共享本题。按本地教员实到且工厂带薪生产的班日推进。",
            Directive::Arts(_)=>"本周夜校文艺补助已付，下一周按新履约重新核定名额",
            Directive::News(_)=>"已办理本期电稿指令，实际刊发仍须当地付印",
            Directive::Alloy(_)=>"含铜件或刀片授权已更新。刀片另签，按制备、运输和返修实付。船厂件按熔制、分段运输和试装实付。暂停后已订运段照结。",
            Directive::Spares(_)=>"备件委托已更新。封箱、检验各付工时，验收后付实收货款。",
            Directive::Flight(_)=>"航空令已更新。分期签发，逐班核工料、出勤和余额。撤回保留已付工序。",
            Directive::Grid(_)=>"电网委托已更新。建线须复核两端工厂、区间和实付工料。",
            Directive::Refine(_)=>"催化炼油单已更新。到班复核工料、油罐和购油需求。",
            Directive::Track(_)=>"铁路改造令已更新。施工前复核工料、权限和预算。",
            Directive::Road(_)=>"道路工令已更新。逐班复核全程路权、工料和预算，验收后才通车或提级。",
            Directive::Prefab(_)=>"住宅工令已更新。成批制件和吊装先付款，供水、道路、实购电力验线齐备后入册。",
            Directive::Rebuild(_)=>"战区工令已更新。原住宅维修和预制房验线先留款，后续实付班次占用新建住房预算。",
            Directive::Statistics(_)=>"统计局委托已更新。收齐同档实付资料后才录入、核算，按班实付，未使用额度不扣款。",
            Directive::Train(key) if key.starts_with("fuel:loss:")=>"停运油票已报损，保留原票和未行运费退款，余油不入库。",
            Directive::Train(key) if key.starts_with("fuel:")=>"单批油料签令已更新。装车付油款和运费，到站后实付卸车才入罐。",
            Directive::Train(key) if key.starts_with("kit:")=>"柴电车组与检修棚签令已更新，等候余班与工料。原有专班不变。",
            Directive::Train(key) if key.starts_with("oil:")=>"已签一次柴电往返，实领本棚余油，修料、清洗料、工班和返空另付。",
            Directive::Train(_)=>"专班授权已更新。实单另付机车工料、司炉与修料。重车实交冲回原运费，返空占一槽另付，受阻按未行程退回。",
            Directive::Inquiry(_)=>"按在柜签令办理。两局费用在发报时收取，撤回不退。收报时复核同一经理、章程、可见报价和库存，最多发一单。",
            Directive::Telephone(_)=>"电话局单班令已更新。到班复核签字、专业实训、出勤和供电。",
            Directive::Weld(key) if key.starts_with("lift:")=>"船段运单已签。运输舰队保留至指定船坞卸货，合拢须另签工令。",
            Directive::Weld(_)=>"船段工令已更新。逐班复核工料、技工资格和军费上限。",
            Directive::Freeze(_)=>"速冻单已更新。复核肉厂实班、家庭缺口、冷库和运力后发运。",
            Directive::Through(_)=>"联运签认已更新。续运须三方同意，重新核定余货、运费与铁路运力。",
            Directive::Truck(key) if key.starts_with("motor:rifles:")=>"步枪换装指令已更新。已领专件及专弹随部队保管，未领部分按新指令执行。",
            Directive::Truck(key) if key.starts_with("motor:chassis:parts:")=>"履带修理包调拨指令已更新。凭装车实付货票发运，到站后另签卸装。",
            Directive::Truck(key) if key.starts_with("motor:chassis:cancel:")=>"已撤回履带车辆委托，未扣款。",
            Directive::Truck(key) if key.starts_with("motor:chassis:tank:")=>"坦克修造委托已更新。复核底盘、乘员、工料和指定燃油后整单付款。",
            Directive::Truck(key) if key.starts_with("motor:chassis:")=>"履带底盘委托已更新。装配交割后入库，另行整合装甲。",
            Directive::Truck(key) if key.starts_with("tyres:")=>"重载后胎订单已更新。复核原车、供方、工料及签令后按实支付。出车另签。",
            Directive::Truck(_)=>"车辆调度已更新。出车时按订单支付车款、工料、往返燃油和工资。",
            Directive::Drawings{..}=>"已签署许可购买指令。查本厂待办或许可班次确认成交。",
            Directive::RecallDrawings{..}=>"已撤回许可购买指令，未扣款",
            Directive::Patent{listed:true,..}=>"已撤牌，原有许可继续有效",
            Directive::Patent{listed:false,..}=>"已挂牌，允许按公示价格签发工艺许可",
            Directive::IdleToggle if self.was_paused => "已恢复自主研究",
            Directive::IdleToggle => "已暂停自主研究",
            Directive::CompletionToggle if self.was_pending => "已撤回完成后暂停指令",
            Directive::CompletionToggle => "本项目完成后将暂停自主研究",
            Directive::Cancel => "研究已取消，自主研究已暂停",
            Directive::Assign { .. } if self.was_paused || self.was_pending =>
                "研究已启动，完成后将继续自主研究",
            Directive::Assign { .. } => "研究项目已启动",
        }
    }
}

impl InitialWorld {
    fn current_attempt(&self, owner:&str) -> Option<Attempt> {
        let state = self.technology.research.get(owner)?;
        let active = state.active.as_ref()?;
        Some(Attempt { id: active.technology.clone(), start: active.start_day,
            payment: state.appropriations.get(&active.technology).map(|r| r.payment.clone()) })
    }
    fn may_direct_research(&self, owner: &str) -> bool {
        self.finance.private_credit.active_operator(owner) == Some(owner)
            && self.player_research_owner(owner).is_ok()
            && self.organization(owner).is_none_or(|o| !o.kind.accepts_members()
                || self.civic_research_limit(owner, 1).is_some())
    }
    // The 1900 baseline is a one-time source for an opening firm's trade.
    // No later government discovery or other firm's project is inherited.
    pub(in crate::formal_bootstrap) fn seed_enterprise_technology(&mut self) {
        if self.technology.dated_enterprise_opening { return; }
        let catalog = Arc::make_mut(&mut self.technology.catalog);
        // An old save references its own immutable opening era. Reconstruct only
        // those historical entitlements; never apply them to a new campaign.
        let mut trades = BTreeMap::<&str, BTreeSet<String>>::new();
        for method in crate::tech_pm::catalog().methods() {
            // New bills cannot widen an old enterprise's opening knowledge.
            if method.required_technologies().any(|id| crate::tech_pm::expansion::trial(id).is_some()) { continue; }
            let trade = trades.entry(&method.recipe).or_default();
            let mut pending: Vec<_> = method.required_technologies().map(str::to_owned).collect();
            while let Some(id) = pending.pop() {
                if trade.insert(id.clone()) {
                    pending.extend(catalog.technologies[&id].prerequisites.iter().cloned());
                }
            }
        }
        for plant in self.enterprise_opening.industry.values() {
            if plant.is_historical_operation_only() { continue; }
            let Some(trade) = trades.get(plant.recipe.as_str()) else {
                continue;
            };
            let polity = format!("state:{}", plant.polity);
            let Some(seed) = self
                .organization_directory
                .governments
                .for_polity(&polity)
                .and_then(|owner| catalog.opening.get(owner))
            else {
                continue;
            };
            let unlocked = trade.intersection(&seed.unlocked).cloned().collect();
            catalog.opening.insert(
                plant.organization(),
                Opening {
                    unlocked,
                    agenda: Vec::new(),
                },
            );
        }
    }

    pub fn player_technology_name(&self, owner: &str, id: &str) -> Option<&str> {
        let owner = self.visible_technology_owner(owner)?;
        if !self.technology_known_by(owner, id, self.clock.current_day()) {
            return None;
        }
        Some(&self.technologies().get(id)?.name)
    }

    // Acquired sites retain their own books. Their current operator may
    // inspect them, but cannot issue orders on the former owner's account.
    fn visible_technology_owner(&self, owner: &str) -> Option<&str> {
        let owner = self.research_owner(owner)?;
        let operator = self.finance.private_credit.active_operator(owner)?;
        self.player_research_owner(operator).ok()?;
        Some(owner)
    }

    pub fn player_controls_research(&self, owner: &str) -> bool {
        self.visible_technology_owner(owner).is_some()
    }

    // Resolve the live payer with the same authorization as an assignment.
    // A parent company cannot spend an acquired site's research account.
    pub fn player_research_funds(&self, owner: &str) -> Option<(i64, i64)> {
        let owner = self.player_research_owner(owner).ok()?;
        let (payer, _, budget) = self.research_funding(owner).ok()?;
        let actor = self.ledger.registered_account_owner(&payer)?;
        let balance = self.ledger.default_account(actor).filter(|a| a.account_id == payer)
            .or_else(|| self.organization_fund(owner).filter(|a| a.account_id == payer))?;
        Some((balance.cash, budget))
    }

    fn school_summary(&self, owner: &str) -> SchoolSummary {
        let mut summary = SchoolSummary::default();
        for (pool, course) in self.population.invoiced_classes().filter(|(_, c)| c.government == owner) {
            let Some(term) = &course.term else { continue };
            if term.invoice.as_ref().is_none_or(|i| i.reassigned)
                || self.verified_invoice(pool, course, true).is_none() { continue; }
            let (lessons, practice) = term.adoption_hours();
            summary.seats += course.graduates;
            summary.instructors += term.instructors;
            summary.lesson_hours += lessons;
            summary.practice_hours += practice;
        }
        summary.research_conditions = self.school_research_conditions(owner);
        summary
    }

    pub fn player_technology(&self, category: Category) -> Vec<OrganizationTechnology<'_>> {
        let mut owners = BTreeSet::new();
        if let Some(owner) = self.appointed_government() {
            owners.insert(owner);
        }
        // A commissioned branch can be signed for by an organization.
        // Use the detail view's live operator check even before its first project.
        owners.extend(self.organizations().filter(|o| o.firm.is_some()
            || o.kind.accepts_members() && self.civic_research_limit(&o.id, 1).is_some())
            .map(|o| o.id.as_str()));
        owners.extend(self.technology.research.keys().map(String::as_str));
        owners
            .into_iter()
            .filter_map(|id| self.player_organization_technology(id, category))
            .collect()
    }

    pub fn player_organization_technology(
        &self,
        owner: &str,
        category: Category,
    ) -> Option<OrganizationTechnology<'_>> {
        let owner = self.visible_technology_owner(owner)?;
        let tree = self.technologies();
        let mut known:Vec<_> = tree
            .iter()
            .filter(|(id, row)| {
                row.category == category && i64::from(row.available_from)<=self.clock.current_date().year
                    && self.technology_known_by(owner, id, self.clock.current_day())
            })
            .map(|(id, row)| (id.as_str(), row))
            .collect();
        let mut observations: Vec<_> = self.local_study_evidence(owner).into_iter().filter_map(|(id, count, last, source)| {
            let row = tree.get(id)?;
            (row.category == category).then_some((id, row, count, last, source))
        }).collect();
        let progress = self.research_progress(owner);
        let current = progress.as_ref().map(|p| p.technology);
        let methods = self.organization_method_rows(owner, category, current);
        let active = progress
            .filter(|p| tree[p.technology].category == category)
            .map(|p| {
                let row = &tree[p.technology];
                (p, row)
            });
        let paused = self.autonomous_research_paused(owner);
        let authorized = self.may_direct_research(owner);
        let state = self.technology.research.get(owner);
        let pause_after = state.is_some_and(|s| s.pause_after_project);
        let previous = self.current_attempt(owner);
        let quote = |action, days| ResearchOrder {
            trial:match &action{Directive::Assign{id,..}=>self.production_trial_quote(owner,id),_=>None},
            owner: owner.into(), action, previous: previous.clone(), days,
            was_paused: paused, was_pending: pause_after,
        };
        let partner=state.and_then(OwnerResearch::joint).and_then(|a|
            a.parties().into_iter().find(|&id|id!=owner).map(|id|format!("{} · {}",self.organization_display_name(id,false),self.partnership_status(a))));
        let mut partnerships=Vec::new();
        let mut proposal_note=None;
        if authorized && self.organization(owner).is_some_and(|o|o.firm.is_some()) {
            if let Some(q)=state.and_then(|s|s.proposal.as_ref()) {
                proposal_note=Some(format!("共研提议 · {} · 本届第 {} 日结课 · 第 {} 日截止 · {} · 未预留经费或名额",
                    self.organization_display_name(&q.government,false),q.close,q.expiry(),self.proposal_status(owner,q)));
            }
            if let Some(q)=self.open_proposal(owner) {
                partnerships.push(("撤回本届共研提议".into(),quote(Directive::Propose(q.clone(),true),0)));
            } else {
                for q in self.firm_agreements(owner,true) {
                    let row=&tree[&q.topic];
                    if row.category!=category {continue;}
                    let title=if observations.iter().any(|(id,_,_,_,_)|*id==q.topic.as_str()) {
                        row.name.as_str()
                    } else {"本方向未公开课题"};
                    let fee=i64::from(row.research_days);
                    let label=format!("向 {} 提议共研 · {} · 厂付 {} · 院付 {} · 第 {} 日截止",
                        self.organization_display_name(&q.government,false),title,self.organization_currency(owner).amount(fee/2),
                        self.organization_currency(&q.government).amount(fee-fee/2),q.expiry());
                    partnerships.push((label,quote(Directive::Propose(q,false),row.research_days)));
                }
            }
        }
        if authorized && self.player_directs(owner) && self.political_organization(owner).is_some() {
            for (firm,subject,closed) in self.partnership_quotes(owner) {
                let row=&tree[&subject];
                if row.category!=category {continue;}
                let title=if observations.iter().any(|(id,_,_,_,_)|*id==subject.as_str()) {
                    row.name.as_str()
                } else {"本方向未公开课题"};
                let half=i64::from(row.research_days)/2;
                let label=format!("签署共研 · {} · {} · 政府 {} · 企业 {}",self.organization_display_name(&firm,false),
                    title,self.organization_currency(owner).amount(i64::from(row.research_days)-half),
                    self.organization_currency(&firm).amount(half));
                partnerships.push((label,quote(Directive::Collaborate{firm,subject,closed},row.research_days)));
            }
        }
        let military=self.political_organization(owner).is_some();
        let trucks=if authorized && category==(if military {Category::Military} else {Category::Industry}) {
            let mut rows=if military {Vec::new()} else {self.truck_choices(owner)};
            rows.extend(self.motor_choices(owner));
            rows.into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Truck(key),0)))).collect()
        } else {Vec::new()};
        let alloy=if authorized && category==Category::Industry {
            self.alloy_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Alloy(key),0)))).collect()
        } else {Vec::new()};
        let flight=if authorized && matches!(category,Category::Transport|Category::Military|Category::Industry) {
            (category==Category::Military).then(||self.air_watch_choices(owner)).into_iter().flatten().chain(self.flight_choices(owner))
                .chain((category==Category::Industry).then(||self.air_engine_choices(owner)).into_iter().flatten()).map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Flight(key),0)))).collect()
        } else {Vec::new()};
        let spares=if authorized && category==Category::Industry {
            self.spare_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Spares(key),0)))).collect()
        } else {Vec::new()};
        let intermodal=if authorized && category==Category::Transport {
            self.intermodal_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Through(key),0)))).collect()
        } else {Vec::new()};
        let welding=if authorized && category==Category::Industry {
            self.welding_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Weld(key),0))))
                .chain(self.statistics_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Statistics(key),0)))))
                .chain(self.phone_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Telephone(key),0))))).collect()
        } else {Vec::new()};
        let tracks=if authorized && category==Category::Transport {
            self.rail_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Track(key),0))))
                .chain(self.road_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Road(key),0)))))
                .chain(self.panel_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Prefab(key),0)))))
                .chain(self.rebuilding_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Rebuild(key),0)))))
                .chain(self.train_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Train(key),0)))))
                .chain(self.inquiry_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Inquiry(key),0)))))
                .chain(self.call_choices(owner).into_iter().map(|(key,label)|
                    (label,(!key.is_empty()).then(||quote(Directive::Telephone(key),0))))).collect()
        } else {Vec::new()};
        let freezing=if authorized && category==Category::Industry {
            self.freezing_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Freeze(key),0)))).collect()
        } else {Vec::new()};
        let refining=if authorized && category==Category::Industry {
            self.refining_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Refine(key),0)))).collect()
        } else {Vec::new()};
        let grid=if authorized && category==Category::Industry {
            self.grid_choices(owner).into_iter().map(|(key,label)|
                (label,(!key.is_empty()).then(||quote(Directive::Grid(key),0)))).collect()
        } else {Vec::new()};
        let mut news:Vec<_>=if authorized && tree["news_agencies"].category==category {
            self.news_choices(owner).into_iter().map(|(key,label)|{
                (label,(!key.is_empty()).then(||quote(Directive::News(key),0)))
            }).collect()
        } else {Vec::new()};
        if authorized && tree["arts_funding"].category==category {
            if let Some((key,label))=self.arts_choice(owner){news.push((label,Some(quote(Directive::Arts(key),0))));}
        }
        let patent=if authorized {
            self.patent_offer(owner).filter(|(tech,_)|tree[*tech].category==category)
                .map(|(tech,listed)|(listed,quote(Directive::Patent{tech:tech.into(),listed},tree[tech].research_days)))
        } else {None};
        let mut drawings=Vec::new();
        let mut pending_license=None;
        let mut licensed_shifts=None;
        if authorized {
            if let Some((seller,tech,minute))=self.patent_request(owner).filter(|(_,tech,_)|tree[*tech].category==category) {
                pending_license=Some((seller,quote(Directive::RecallDrawings{seller:seller.into(),minute},tree[tech].research_days)));
            }
            for (seller,tech) in self.public_drawings(owner) {
                if tree[tech].category!=category {continue;}
                let Some(target)=self.organization(seller) else {continue};
                let here=self.player_current_place()==Some(target.place.as_str());
                if !here && !self.can_book_transport_to(&target.place) {continue;}
                let order=quote(Directive::Drawings{seller:seller.into(),tech:tech.into()},tree[tech].research_days);
                drawings.push(DrawingOffer{seller,place:&target.place,name:&tree[tech].name,here,order});
            }
            for tech in ["machine_tools","steam_railway"] {
                if tree[tech].category==category && self.shop_process_matches(owner,tech) && current!=Some(tech) {
                    licensed_shifts=self.workshop_acceptances(owner,tech).1;
                }
            }
        }
        let autonomy = (authorized && current.is_none()).then(|| quote(Directive::IdleToggle,0));
        let after = (authorized && active.is_some()).then(|| quote(Directive::CompletionToggle,0));
        let workshop = active.as_ref().and_then(|(p,_)| {
            let s = state?;
            if !s.active.as_ref()?.workshop_required { return None; }
            let (count,licensed) = self.workshop_acceptances(owner,p.technology);
            Some((count,licensed,s.legacy_unreceipted.contains(p.technology)))
        });
        let mut named = BTreeMap::new();
        let mut order = (authorized && active.is_some()).then(|| quote(Directive::Cancel,0));
        if authorized && partner.is_none() && self.research_slot_available(owner,current.is_some())
            && (current.is_none() || !observations.is_empty()) {
            if let Ok((_,_,cash)) = self.research_funding(owner) {
                if current.is_none() {
                    order = self.eligible_research(owner)
                        .filter(|(id,t,_)| t.category == category && self.study_cost(owner,id,t.research_days) <= cash
                            && !observations.iter().any(|(seen,_,_,_,_)| seen == id))
                        .min_by_key(|(id,t,rank)| (*rank,t.research_days,*id))
                        .map(|(id,t,_)| quote(Directive::Assign { id: id.into(), named:false },t.research_days));
                }
                if !observations.is_empty() {
                    let effects = self.research_effects(owner);
                    let empty = OwnerResearch::default();
                    for &(id,t,_,_,_) in &observations {
                        if current != Some(id) && self.study_cost(owner,id,t.research_days) <= cash && effects.contains_key(id)
                            && self.can_study(owner,state.unwrap_or(&empty),id,self.clock.current_day(),self.clock.current_date().year) {
                            named.insert(id,quote(Directive::Assign { id:id.into(), named:true },t.research_days));
                        }
                    }
                }
            }
        }
        // Never project the unopened catalogue or names used as duration analogues.
        let archive=&self.research_foundation().research;
        let direction=|id:&str|archive.existing.get(id).map(|r|&r.direction)
            .or_else(||archive.additions.get(id).map(|r|&r.direction))
            .and_then(|key|archive.directions.get(key)).map_or("其他",|d|d.name.as_str());
        known.sort_by_key(|(id,_)|(direction(id),*id));
        observations.sort_by_key(|(id,..)|(direction(id),*id));
        let guidance=known.iter().copied()
            .chain(observations.iter().map(|&(id,row,..)|(id,row)))
            .chain(active.iter().map(|(p,row)|(p.technology,*row)))
            .map(|(id,row)|{
                let price=authorized.then(||{
                    let basis=if archive.existing.contains_key(id){"目录"}else{"同类试办"};
                    let fee=self.organization_currency(owner).amount(i64::from(row.research_days));
                    format!("单项基准 · {basis}{}天 × 1账簿分/天 = {fee}",row.research_days)
                });
                (id,(direction(id),price))
            }).collect();
        let (adoption,adoption_totals)=self.adoption_rows(owner,&known);
        Some(OrganizationTechnology {
            active_category: current.map(|id| tree[id].category),
            school: (authorized && category == Category::AgriculturePopulation
                && (self.political_organization(owner).is_some()
                    || self.organization(owner).is_some_and(|o| o.firm.is_some())))
                .then(|| self.school_summary(owner)),
            guidance,
            owner,
            workshop_wait:self.shop_wait_note(owner,category),
            adoption,adoption_totals,
            known,
            active,
            methods,
            factory_teaching: self.organization(owner).and_then(|o|o.firm.as_deref())
                .is_some_and(|f|self.enterprises.lines.contains_key(f)),
            observations, partnerships,proposal_note,partner,news,alloy,flight,spares,grid,refining,freezing,intermodal,tracks,welding,trucks, order, autonomy, paused, named, after, pause_after, workshop,
            live_listing:patent.is_some() && self.live_patent_listing(owner),
            automatic_listing:self.automatic_patent(owner),drawings,pending_license,licensed_shifts,patent,
        })
    }

    fn organization_method_rows(&self, owner: &str, category: Category, current: Option<&str>)
        -> Vec<(&'static ProductionMethod, MethodStatus)> {
        let tree = self.technologies();
        let line = self
            .organization(owner)
            .and_then(|o| o.firm.as_deref())
            .and_then(|firm| self.production_method(firm));
        let own_plant=self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|firm|self.funded_site_base(firm));
        let upgrade = own_plant.and_then(|plant| {
            let signer=self.retrofit_signer(plant)?;
            if self.administration().get(plant.district_id).is_some_and(|r|r.contested)
                || self.pending_kit(owner).is_some() {return None;}
            Some((plant,line?.operating_id()?,signer))
        });
        catalog()
            .methods()
            .filter_map(|m| {
                if own_plant.is_none_or(|p|p.recipe!=m.recipe ||
                    !crate::tech_pm::industrial::installation_valid(p.registered_key(),&m.id)){return None;}
                if !m.required_technologies().any(|id| tree[id].category == category) {
                    return None;
                }
                let status = if line.is_some_and(|l| l.current_id() == m.id) {
                    self.last_production_close(owner).map_or(MethodStatus::Installed,
                        |(day, batches)| MethodStatus::Produced { day, batches })
                } else if line
                    .and_then(|l| l.retrofit())
                    .is_some_and(|j| j.target_id == m.id)
                {
                    MethodStatus::Converting
                } else {
                    let (plant,from,signer)=upgrade.as_ref()?;
                    if !self.research_conversion(plant,from,m) {
                        return None;
                    }
                    let researching = signer==owner && m.required_technologies().any(|id| current == Some(id));
                    if !m.unlocked(self.clock, |id| {
                        researching && current==Some(id)
                            || self.operator_pm_known_on(signer,plant,id,self.clock.current_day())
                    }) {
                        return None;
                    }
                    if researching {
                        MethodStatus::Researching
                    } else {
                        MethodStatus::Mastered
                    }
                };
                Some((m, status))
            })
            .collect()
    }

    pub fn submit_research_order(&mut self, order: &ResearchOrder) -> io::Result<()> {
        if !self.may_direct_research(&order.owner) {
            return Err(invalid("当前无权签署该组织研究命令"));
        }
        let state = self.technology.research.get(&order.owner);
        if self.autonomous_research_paused(&order.owner) != order.was_paused
            || state.is_some_and(|s|s.pause_after_project) != order.was_pending
            || self.current_attempt(&order.owner) != order.previous {
            return Err(invalid("研究委托或后续安排已变更，请刷新"));
        }
        if let Some(attempt) = &order.previous {
            let s = state.ok_or_else(||invalid("在研项目不存在"))?;
            let valid = s.appropriations.get(&attempt.id).map_or_else(
                || s.legacy_unreceipted.contains(&attempt.id),
                |r| self.verify_appropriation(&order.owner,&attempt.id,r,attempt.start));
            if !valid { return Err(invalid("无法核实在研项目凭据")); }
        }
        match &order.action {
            Directive::Propose(q,withdraw)=>self.submit_institute_proposal(&order.owner,q,*withdraw),
            Directive::Collaborate{firm,subject,closed}=>self.sign_partnership(&order.owner,firm,subject,*closed,true),
            Directive::Arts(key)=>self.sign_arts(&order.owner,key),
            Directive::News(key)=>self.sign_news_choice(&order.owner,key),
            Directive::Alloy(key)=>self.sign_alloy_choice(&order.owner,key),
            Directive::Flight(key) if key.starts_with("watch:")=>self.sign_air_watch(&order.owner,key),
            Directive::Flight(key)=>self.sign_flight(&order.owner,key),
            Directive::Spares(key)=>self.sign_spares(&order.owner,key),
            Directive::Grid(key)=>self.sign_grid(&order.owner,key),
            Directive::Refine(key)=>self.sign_refining(&order.owner,key),
            Directive::Track(key)=>self.sign_track(&order.owner,key),
            Directive::Road(key)=>self.sign_road(&order.owner,key),
            Directive::Prefab(key)=>self.sign_panels(&order.owner,key),
            Directive::Rebuild(key)=>self.sign_rebuilding(&order.owner,key),
            Directive::Statistics(key)=>self.sign_statistics(&order.owner,key),
            Directive::Train(key)=>self.sign_train(&order.owner,key),
            Directive::Inquiry(key)=>self.sign_inquiry(&order.owner,key),
            Directive::Telephone(key)=>self.sign_phone(&order.owner,key),
            Directive::Weld(key)=>self.sign_welding(&order.owner,key),
            Directive::Freeze(key)=>self.sign_freezing(&order.owner,key),
            Directive::Through(key)=>self.sign_intermodal(&order.owner,key),
            Directive::Truck(key) if key.starts_with("motor:")=>self.sign_motor_choice(&order.owner,key),
            Directive::Truck(key)=>self.sign_truck_choice(&order.owner,key),
            Directive::RecallDrawings{seller,minute}=>{
                if !self.patent_request(&order.owner).is_some_and(|(s,_,at)|s==seller && at==*minute) {
                    return Err(invalid("许可购买指令已变更或到期"));
                }
                self.cancel_patent_request(&order.owner);
                Ok(())
            }
            Directive::Drawings{seller,tech}=>{
                if self.technologies().get(tech).is_none_or(|t|t.research_days!=order.days)
                    || self.present_drawings(&order.owner,seller,tech)?==DrawingDecision::Rejected {
                    return Err(invalid("须本人到场。请复核卖方挂牌、工场验收、停令和本厂可用结余"));
                }
                Ok(())
            }
            Directive::Patent{tech,listed}=>{
                if self.patent_offer(&order.owner)!=Some((tech.as_str(),*listed))
                    || self.technologies().get(tech).is_none_or(|t|t.research_days!=order.days)
                    || !self.list_workshop_patent(&order.owner,!*listed)? {
                    return Err(invalid("挂牌资格或报价已变更，请刷新"));
                }
                Ok(())
            }
            Directive::IdleToggle if order.previous.is_none() => {
                self.withdraw_proposals(&order.owner);
                self.suspend_drawing_orders(&order.owner);
                self.technology.research.entry(order.owner.clone()).or_default()
                    .autonomous_research_paused = !order.was_paused;
                Ok(())
            }
            Directive::CompletionToggle if order.previous.is_some() => {
                self.suspend_drawing_orders(&order.owner);
                self.technology.research.get_mut(&order.owner).unwrap().pause_after_project = !order.was_pending;
                Ok(())
            }
            Directive::Cancel if order.previous.is_some() => self.cancel_research(&order.owner),
            Directive::Assign { id, named } => {
                let seen = self.local_study_evidence(&order.owner).iter().any(|(k,_,_,_)| *k == id.as_str());
                if *named != seen || self.technologies().get(id).is_none_or(|t|t.research_days != order.days)
                    || order.trial!=self.production_trial_quote(&order.owner,id) {
                    return Err(invalid("研究发现或报价已变更，请刷新"));
                }
                self.switch_research(&order.owner,id)
            }
            _ => Err(invalid("研究安排不符合当前状态")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::WorldBootstrap;
    use Category::{AgriculturePopulation as Agriculture, Industry};

    #[test]
    fn personal_tech_office_and_company_secrets_are_separate() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let mut world = bootstrap.create("german_empire")?;
        let government = "organization:gov_german_empire";
        let shop = "organization:opening_berlin_merchant";
        assert!(!world.player_controls_research(government));
        assert!(world.player_organization_technology(shop, Industry).is_none());
        world.accept_organization_partnership(shop)?;
        world.fund_research_fixture(shop, 500);
        assert!(world.player_technology(Industry).iter().any(|r| r.owner == shop));
        assert!(world
            .player_organization_technology(shop, Industry)
            .unwrap()
            .known
            .is_empty());
        assert!(world
            .player_organization_technology(shop, Industry)
            .unwrap()
            .methods
            .is_empty());
        assert!(world.player_technology_name(government, "ironworks").is_none());
        assert!(world
            .player_technology_name("state:german_empire", "ironworks")
            .is_none());
        assert!(world.switch_research(government, "abrasive_wheels").is_err());
        assert!(world.switch_research(shop, "machine_tools").is_err());
        let before = world.player_organization_technology(shop, Industry).unwrap();
        let pause = before.autonomy.unwrap();
        let old_order = before.order.unwrap();
        let firm = world.organization(shop).unwrap().firm.clone().unwrap();
        let cash = |w: &InitialWorld| w.ledger.default_account(&firm).unwrap().cash;
        let initial = cash(&world);
        world.submit_research_order(&pause)?;
        assert!(world.submit_research_order(&pause).is_err());
        assert!(world.submit_research_order(&old_order).is_err());
        let paused = world.player_organization_technology(shop, Industry).unwrap();
        assert!(paused.paused);
        let resume = paused.autonomy.unwrap();
        world.submit_research_order(&resume)?;
        assert!(!world.autonomous_research_paused(shop));
        assert_eq!(cash(&world), initial);
        world.switch_research(shop, "metric_standards")?;
        assert!(world.submit_research_order(&pause).is_err());
        let record = world.player_organization_technology(shop, Industry).unwrap();
        assert_eq!(record.active.unwrap().0.technology, "metric_standards");
        assert!(record.methods.is_empty() && record.autonomy.is_none());
        let cancel = record.order.unwrap();
        let after = record.after.unwrap();
        let paid_balance = cash(&world);
        world.submit_research_order(&after)?;
        assert!(world.submit_research_order(&after).is_err());
        assert!(world.submit_research_order(&cancel).is_err());
        assert_eq!(cash(&world), paid_balance);
        let mut restored = bootstrap.restore_native(serde_json::from_value(world.snapshot())?)?;
        assert!(restored
            .player_organization_technology(shop, Industry)
            .unwrap()
            .active
            .is_some());
        let live = restored.player_organization_technology(shop, Industry).unwrap();
        assert!(live.pause_after);
        restored.submit_research_order(&live.after.unwrap())?;
        assert_eq!(cash(&restored), paid_balance);
        restored.submit_research_order(&cancel)?;
        assert!(restored.submit_research_order(&cancel).is_err());
        assert!(restored
            .player_organization_technology(shop, Industry)
            .unwrap()
            .methods
            .is_empty());
        let order = restored
            .player_organization_technology(shop, Industry)
            .unwrap()
            .order
            .unwrap();
        restored.submit_research_order(&order)?;
        assert!(restored.submit_research_order(&order).is_err());
        restored.player = "person:formal_generated_british_isles_1900_0001".into();
        assert!(restored.player_organization_technology(shop, Industry).is_none());
        assert!(restored.cancel_research(shop).is_err());
        assert!(restored.research_progress(shop).is_some());
        Ok(())
    }

    #[test]
    fn personal_tech_only_shows_own_completed_or_active_work() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        for country in ["german_empire", "empire_of_japan", "united_states_1900"] {
            let mut world = bootstrap.create_sovereign(country)?;
            let owner = format!("organization:gov_{country}");
            let rival = "organization:gov_qing_empire";
            world.fund_research_fixture(rival, 500);
            world.start_research(rival, "vital_registers")?;
            assert!(world.player_organization_technology(rival, Agriculture).is_none());
            assert!(world
                .player_organization_technology("organization:standard_oil_nj", Industry)
                .is_none());
            let records = world.player_technology(Agriculture);
            let ours = records.iter().find(|r| r.owner == owner).unwrap();
            assert!(ours.known.iter().any(|(id, _)| *id == "field_trials"));
            assert!(ours.known.iter().all(|(id, _)| *id != "mendelian_breeding"));
            assert!(ours.methods.is_empty(), "the treasury owns no wheat farm");
            assert!(ours.methods.iter().all(|(m, _)| m.id != "farm_wheat.spring"));
            assert!(!records.iter().any(|r| r.owner == rival));
        }
        Ok(())
    }

    #[test]
    fn tech_panel_paid_refinery_project_only_reveals_its_own_method() -> io::Result<()> {
        let mut world = WorldBootstrap::load()?.create("german_empire")?;
        let owner = "organization:standard_oil_nj";
        let unauthorized = "organization:opening_berlin_merchant";
        let days = crate::calendar::year_start_day(1913) - crate::calendar::year_start_day(1900);
        world.clock.advance_minutes(days * MINUTES_PER_DAY)?;
        let rows = |w: &InitialWorld| w.organization_method_rows(owner, Industry,
            w.research_progress(owner).map(|r| r.technology));
        assert!(rows(&world).iter().all(|(m, _)| m.id != "oil_refinery.cracking"));
        world.start_research(owner, "refinery_cracking")?;
        assert!(world.player_organization_technology(owner, Industry).is_none());
        assert!(rows(&world).iter().any(|(m, s)| m.id == "oil_refinery.cracking" && *s == MethodStatus::Researching));
        assert!(world.organization_method_rows(unauthorized, Industry, None).is_empty());
        let duration = world.technologies()["refinery_cracking"].research_days;
        world.clock.advance_minutes(i64::from(duration) * MINUTES_PER_DAY)?;
        world.settle_research_day(world.clock);
        assert!(rows(&world).iter().any(|(m, s)| m.id == "oil_refinery.cracking" && *s == MethodStatus::Mastered));
        assert!(rows(&world).iter().any(|(m, s)| m.id == "oil_refinery" && *s == MethodStatus::Installed));
        Ok(())
    }

    #[test]
    fn personal_tech_restores_build_490_lines_without_masking_partial_loss() -> io::Result<()> {
        let bootstrap = WorldBootstrap::load()?;
        let world = bootstrap.create("united_states_1900")?;
        let firms: Vec<_> = world
            .industrial_plants()
            .filter(|(p, _)| p.recipe == "oil_refinery")
            .map(|(p, _)| p.firm())
            .collect();
        assert!(firms.len() >= 2);
        let mut legacy = world.snapshot();
        for (i, firm) in firms.iter().enumerate() {
            assert!(legacy["production_methods"]
                .as_object_mut()
                .unwrap()
                .remove(firm)
                .is_some());
            if i == 0 {
                assert!(bootstrap
                    .restore_native(serde_json::from_value(legacy.clone())?)
                    .is_err());
            }
        }
        let restored = bootstrap.restore_native(serde_json::from_value(legacy)?)?;
        for firm in firms {
            assert_eq!(
                restored.production_method(&firm).unwrap().current_id(),
                "oil_refinery"
            );
            assert!(restored.player_production_method(&firm).is_none());
        }
        Ok(())
    }

    #[test]
    fn personal_tech_new_discoveries_do_not_transfer_to_domestic_plants() -> io::Result<()> {
        let mut world = WorldBootstrap::load()?.create("german_empire")?;
        let gov = "organization:gov_german_empire";
        let mill = "organization:fried_krupp";
        assert!(world.technology_known_by(mill, "ironworks", 0));
        assert!(!world.technology_known_by(mill, "cream_separator", 0));
        assert!(world.technology_known_by(gov, "cream_separator", 0));
        world.fund_research_fixture(gov, 500);
        world.start_research(gov, "census_tabulation")?;
        let mut boundary = world.clock;
        boundary.advance_minutes(
            i64::from(world.technologies()["census_tabulation"].research_days) * MINUTES_PER_DAY,
        )?;
        world.settle_research_day(boundary);
        assert!(world.technology_known_by(gov, "census_tabulation", boundary.current_day()));
        assert!(!world.technology_known_by(mill, "census_tabulation", boundary.current_day()));
        Ok(())
    }
}
