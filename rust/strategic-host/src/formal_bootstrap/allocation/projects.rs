use super::*;
use super::super::{army::MILITARY_GOODS, organization_registration::lifecycle::CivicState};
use super::super::council::meeting_date;

pub(super) struct Project {
    pub key: String,
    pub name: String,
    pub basis: String,
    pub external: Option<AllocationPhase>,
}

fn commodity(good: &str) -> &str {
    match good {
        "small_arms" => "轻武器", "ammunition" => "弹药", "paper" => "纸张",
        "coal" => "煤", "coke" => "焦炭", "pig_iron" => "生铁", "steel" => "钢材",
        "crude_petroleum" => "原油", "machinery" => "机械", "maize" => "玉米",
        "lumber" => "木材", "wheat" => "小麦", "rice" => "稻米", "timber" => "原木",
        "cotton_cloth" => "棉布", "iron_ore" => "铁矿", "cement" => "水泥",
        "preserved_food" => "罐头", _ => good,
    }
}

impl InitialWorld {
    /// All merchandise and ordnance records use thousandths of the traded
    /// unit. Display the same quantity for stores, projects and shipments.
    pub(in crate::formal_bootstrap) fn allocation_quantity(&self, good: &str, n: i128) -> String {
        let unit = self.macro_economy.commodity_info(good).map_or("单位", |v| v.2);
        let amount = n.unsigned_abs();
        let sign = if n < 0 { "−" } else { "" };
        let value = format!("{sign}{}.{:03}", amount / 1000, amount % 1000);
        format!("{}{}", value.trim_end_matches('0').trim_end_matches('.'), unit)
    }

    // A dependency may own its local treasury without a sovereign cabinet,
    // foreign arms mandate or vote. The original payer keeps its contracts.
    pub(super) fn civic_payer(&self,row:&Org)->bool {
        row.kind().is_government()
            || row.kind()==Kind::Department && self.fiscal_subject(row.id().as_str()).is_some()
    }

    // The payer after an auction can operate several plants. Their old
    // legal owners keep historical invoices but cannot set the new shifts.
    pub(super) fn operated_plants(&self,id:&str)->Vec<(&str,i64)> {
        let credit=self.private_credit();
        if credit.active_operator(id)!=Some(id) {return Vec::new();}
        let mut firms=Vec::new();
        if let Some(site)=credit.sites.get(id) {
            if !self.enterprises.construction.removed(&site.firm) {
                firms.push((site.firm.as_str(),site.daily_capacity));
            }
        } else {
            if let Some(firm)=self.organization(id).and_then(|o|o.firm.as_deref())
                .filter(|f|!self.enterprises.construction.removed(f)) {
                if let Some(plant)=self.funded_site_base(firm) {firms.push((firm,plant.daily_capacity));}
            }
        }
        if credit.operator_assets.get(id).is_some_and(|assets|assets.iter().any(|x|x!=id)) {
            for s in credit.sites().filter(|s|s.organization!=id && credit.active_operator(&s.operator)==Some(id)
                && !self.enterprises.construction.removed(&s.firm)) {
                firms.push((s.firm.as_str(),s.daily_capacity));
            }
        }
        firms
    }

    pub(in crate::formal_bootstrap) fn organization_operating(&self, id:&str) -> bool {
        OrgId::new(id).ok().and_then(|id| self.org_registry.live(&id).ok())
            .is_some_and(|o| o.status() == Status::Active)
            && !self.removed_factory(id)
            && self.private_credit().sites.get(id).is_none_or(|s| s.status ==
                super::super::finance::private_credit::EnterpriseStatus::Operating)
    }

    pub(super) fn paper_eligible(&self, id: &str) -> bool {
        OrgId::new(id).ok().and_then(|id| self.org_registry.live(&id).ok())
            .is_some_and(|row| matches!(row.kind(), Kind::Party | Kind::Guild))
            && self.civic_state(id).is_none_or(|s| s == CivicState::Active)
            && self.association_size(id) > 0
    }

    pub(super) fn association_size(&self, id: &str) -> u64 {
        self.civic_chapter(id).map(|c| c.members.len() as u64)
            .or_else(|| self.labor_union(id).map(|u| u.member_count()))
            .or_else(|| self.chamber(id).map(|c| c.members().count() as u64))
            .or_else(|| self.civic_organization(id).map(|c| c.initial_members_estimate))
            .unwrap_or_else(|| self.volunteer_count(id))
    }

    // Simulation coefficients. Organization and faction effects are recomputed
    // from live data. Openness mitigates diversion, control and administration
    // offset the coordination cost of scale. No office is created for a score.
    // Quoting, budgeting and dispatch need only the number of places.
    // Build a localized explanation only for an actual inspection.
    fn execution_capacity(&self, row: &Org) -> (usize, impl FnOnce() -> String) {
        let id = row.id().as_str();
        let org = self.organization(id);
        let army = (row.kind() == Kind::MilitaryUnit).then(|| self.armies().get(id)).flatten();
        let government = row.kind().is_government().then_some(id)
            .or_else(|| army.map(|a| a.government.as_str()))
            .or_else(|| org.and_then(|o| self.administrative_opening.places.get(&o.place))
                .and_then(|d| self.administration().get(*d))
                .and_then(|s| s.controlling_government_org_id.as_deref()))
            .or_else(|| row.treasury().map(OrgId::as_str));
        let tech = self.administrative_work(id).into_iter().flatten().count() as i32;
        let count = government.and_then(|g| self.government_cabinet(g)).map_or(0, |c| c.members().count());
        let control = i32::from(self.org_registry.office_control(row.id()));
        let ability = i32::from(self.office_ability(row.id()));
        let openness = i32::from(row.charter().openness.get());
        let social = self.org_behavior_modifiers(row.id()).unwrap_or_default().modifiers;
        let cooperation = (i32::from(social.civic_organization.get())
            - i32::from(crate::formal_population::ethos::Bp::NEUTRAL.get())) / 250;
        let organization = cooperation + (openness - 50) / 5;
        let factions: i32 = row.factions().iter().map(|f| {
            let greed = i32::from(f.traits.greed.get()) * (100 - openness / 2) / 100;
            let mobilized = i32::from(f.traits.zeal.get()) + i32::from(f.traits.gratitude.get());
            (mobilized - greed - i32::from(f.discontent.get())) * i32::from(f.control.get())
        }).sum::<i32>() / 400;
        let local_admin = org.map_or(0, |o| o.jobs.len().min(6) as i32);
        let management = count.min(8) as i32 * 2 + local_admin
            + if self.org_registry.office_is_acting(row.id()) { -6 } else { 0 };
        let scale = if self.civic_payer(row) {
            let unit=org.map(|o|o.unit.as_str()).or_else(||self.fiscal_subject(id)
                .and_then(|(s,_)|self.sources.polity_population_bindings().get(s.polity.trim_start_matches("state:")))
                .map(String::as_str));
            unit.and_then(|unit| self.population.population_total(unit)).unwrap_or_default() / 1000
        } else if let Some(a) = army { a.strength }
        else if matches!(row.kind(), Kind::Guild | Kind::Party) { self.association_size(id) }
        else { org.map_or(0, |o| o.terms.map_or_else(||
            o.firm.as_ref().and_then(|f| self.enterprises.industry_staffed_positions.get(f))
                .copied().unwrap_or(o.jobs.len() as i64).max(0) as u64,
            |t| t.positions as u64)) };
        let size = i32::from(scale.max(1).ilog2().min(18) as u8);
        let scale_effect = size * (control + management + tech * 4 - 55) / 32;
        let management_effect = (ability * control / 100 - 25) / 2;
        let reading = self.reading_participation(id);
        let points = 55 + reading + tech * 7 + management + organization + factions + management_effect + scale_effect;
        let capacity = if row.status() == Status::Active { (points / 20).clamp(1, 12) as usize } else { 0 };
        let detail = move || format!("本期有据实务 {tech} 项 +{} · 在地阅览 +{reading} · 行政 {management:+} · 组织 {organization:+} · 派系 {factions:+} · 能力 {ability} · 掌控 {control}% · 规模 {scale_effect:+}", tech * 7);
        (capacity, detail)
    }

    // A split shipment has one installation site. Distinct plants under the
    // same operator each consume a slot until their own work is finished.
    fn equipment_projects(&self, id: &str, firm: &str) -> BTreeMap<String, AllocationPhase> {
        let mut sites = BTreeMap::new();
        if self.funded_site_base(firm).is_none() || !self.organization_operating(id) { return sites; }
        for lot in self.allocation_lots().filter(|lot| lot.owner() == firm) {
            if let Some(site) = lot.pending_equipment_site() {
                if self.equipment_operator(lot) == Some(id) {
                    let stored = lot.pending_equipment_order().is_some_and(|h|
                        self.org_registry.allocation.kit_stored(h) || self.org_registry.allocation.kit_terminated(h));
                    sites.insert(site.to_owned(), if stored { AllocationPhase::Terminated } else { AllocationPhase::Waiting });
                }
            }
        }
        for (plant, _) in self.operated_plants(id) {
            if self.production_method(plant).is_some_and(|m| m.retrofit().is_some()) {
                if let Some(base) = self.funded_site_base(plant) {
                    sites.insert(base.organization(), AllocationPhase::Active);
                }
            }
        }
        sites
    }

    // A project row may summarize several live lots or outlast its last vote.
    // Sample the underlying contracts without changing policy serials.
    #[cfg(test)]
    pub(in crate::formal_bootstrap) fn waiting_contracts(
        &self, id: &str, item: &AllocationItem, quotes: &BTreeMap<u64, String>,
    ) -> BTreeMap<String, String> {
        let mut waits = BTreeMap::<String, String>::new();
        let good = item.id.strip_prefix("trade:");
        let site = item.id.strip_prefix("equipment:")
            .or_else(|| (item.id == "equipment").then_some(id));
        if let Some(org) = self.organization(id).filter(|_| site.is_some() || good.is_some()) {
            if site == Some(id) {
                for (hold, account, cap) in self.ledger.machine_holds() {
                    if org.account.as_deref() == Some(account) {
                        waits.insert(hold.to_owned(), format!("reserved {cap}"));
                    }
                }
            }
            for lot in self.allocation_lots().filter(|l| Some(l.owner()) == org.firm.as_deref()) {
                if let Some(good) = good {
                    if lot.good != good { continue; }
                    let unpaid = self.unpaid_cargo_bill(lot.id);
                    if lot.is_open_merchandise() || unpaid {
                        waits.insert(format!("lot:{}", lot.id),
                            format!("{:?} remaining {} unpaid {unpaid}", lot.state, lot.quantity_milli));
                    }
                } else if lot.pending_equipment_site() == site && self.equipment_operator(lot) == Some(id) {
                    if let Some(order) = lot.pending_equipment_order() {
                        waits.entry(order.to_owned()).or_insert_with(|| item.detail.clone())
                            .push_str(&format!(" lot:{} {:?}{}", lot.id, lot.state,
                                quotes.get(&lot.id).map_or("", String::as_str)));
                    }
                }
            }
        }
        if waits.is_empty() || self.org_registry.allocation.current(id, &item.id)
            .is_some_and(|r| r.phase == AllocationPhase::Waiting && r.lot.is_none()) {
            waits.insert(format!("#{}", item.serial), item.detail.clone());
        }
        waits
    }

    /// Only live contracts count. A funded machine order turns into its paid
    /// shipment, then into installed capacity. A split retrofit is one project.
    fn native_execution_load(&self, row: &Org, open_lots: Option<usize>) -> usize {
        let id = row.id().as_str();
        let org = self.organization(id);
        let mut n = self.construction_records().filter(|r| r.project.organization == id
            && matches!(r.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended)).count();
        n += usize::from(self.research_progress(id).is_some());
        n += self.active_carrier_works(id).count();
        if row.kind().is_government() {n+=self.open_road_count(id);}
        if row.kind().is_government() || row.kind() == Kind::MilitaryUnit {
            n += self.active_policing(id).count();
        }
        if self.civic_payer(row) {n+=self.open_municipal_works(id,None);}
        if row.kind().is_government() {n+=self.open_arms_contracts(id);}
        if let Some(firm) = org.and_then(|o| o.firm.as_deref()) {
            if org.is_some_and(|o|o.is_merchant()) {
                n += open_lots.unwrap_or_else(|| self.allocation_lots().filter(|l| l.owner() == firm
                    && (l.is_open_merchandise() || self.unpaid_cargo_bill(l.id))).count());
            }
            n += self.equipment_projects(id,firm).values().filter(|p| p.active()).count();
            n += usize::from(self.funded_site_base(firm).is_some()
                && self.ledger.machine_holds().any(|(_,account,_)| org.and_then(|o| o.account.as_deref()) == Some(account)));
        }
        if row.kind() == Kind::MilitaryUnit {
            n += MILITARY_GOODS.iter().filter(|g| self.in_transit_army_milli(id,g) > 0).count();
        }
        n
    }

    fn execution_load(&self, row: &Org, open_lots: Option<usize>) -> usize {
        let book = &self.org_registry.allocation;
        let id = row.id().as_str();
        let explicit = book.policies.get(id).into_iter().flatten()
            .filter(|(k,_)| book.pending(id,k) && !k.starts_with("reship:")
                && !(row.kind() == Kind::MilitaryUnit && self.in_transit_army_milli(id,k) > 0)
                && !(row.kind().is_government() && self.arms_inbound(id,k)>0)).count();
        self.native_execution_load(row, open_lots) + explicit + book.extra_ration_slots(id)
    }

    pub(in crate::formal_bootstrap) fn allocation_room(&self, org: &str) -> usize {
        self.allocation_room_for(org, None)
    }

    // A replacement is a new paid research project. Only the displaced
    // project can surrender a slot, not any other grandfathered commitment.
    pub(in crate::formal_bootstrap) fn research_slot_available(&self, org: &str, replace: bool) -> bool {
        let Some(row) = OrgId::new(org).ok().and_then(|id| self.org_registry.live(&id).ok())
            else { return false };
        let returned = usize::from(replace && self.research_progress(org).is_some());
        self.execution_load(row, None).saturating_sub(returned) < self.execution_capacity(row).0
    }

    pub(in crate::formal_bootstrap) fn allocation_room_for(&self, org: &str, open_lots: Option<usize>) -> usize {
        let Some(row) = OrgId::new(org).ok().and_then(|id| self.org_registry.live(&id).ok())
            else { return 0 };
        self.execution_capacity(row).0.saturating_sub(self.execution_load(row,open_lots))
    }

    /// A default target is NOT a research appropriation. Only an enacted target
    /// or an authorized direct order can enable this particular use of the fund.
    pub(in crate::formal_bootstrap) fn civic_research_limit(&self, id: &str, surplus: i64) -> Option<i64> {
        let p=self.org_registry.allocation.policy(id,"civic_research_budget")?;
        (!p.stopped).then_some(p.player_target.or(p.charter_target)?.limit(surplus))
    }

    pub(in crate::formal_bootstrap) fn approved_member_target(&self,id:&str,key:&str)->Option<Satisfaction> {
        let p=self.org_registry.allocation.policy(id,key)?;
        (!p.stopped).then_some(p.player_target.or(p.charter_target)?)
    }

    pub(in crate::formal_bootstrap) fn daily_press_authorized(&self,id:&str,day:i64)->bool {
        if self.org_registry.allocation.policy(id,"daily_publication").is_none() {
            return !self.player_directs(id);
        }
        self.approved_member_target(id,"daily_publication").is_some_and(|q|q.scheduled(1,day)>0)
    }

    pub(in crate::formal_bootstrap) fn postal_subscribers(&self)->Vec<String> {
        self.org_registry.allocation.policies.keys().filter(|id|
            self.approved_member_target(id,"rural_reading").is_some()).cloned().collect()
    }

    pub(in crate::formal_bootstrap) fn reading_budgets(&self) -> impl Iterator<Item=(&str,Satisfaction)> {
        self.org_registry.allocation.policies.iter().filter_map(|(owner,items)| {
            let p=items.get("reading_budget")?;
            (!p.stopped).then_some((owner.as_str(),p.player_target.or(p.charter_target)?))
        })
    }

    pub(in crate::formal_bootstrap) fn teaching_copies(&self,id:&str, copies:i64)->i64 {
        let Some(p)=self.org_registry.allocation.policy(id,"evening_classes") else {return 0};
        if p.stopped {return 0;}
        p.player_target.or(p.charter_target).map_or(0,|t|t.limit(copies))
    }

    pub(super) fn projects(&self, row: &Org) -> Vec<Project> {
        self.project_rows(row, false)
    }

    fn project_rows(&self, row: &Org, explain_equipment: bool) -> Vec<Project> {
        let id = row.id().as_str();
        let currency = self.organization_currency(id);
        let quantity = |good: &str, n: i64| self.allocation_quantity(good, i128::from(n));
        let mut v = Vec::new();
        let mut add = |key: &str, name: &str, basis: &str, external| {
            v.push(Project { key: key.into(), name: name.into(), basis: basis.into(), external });
        };
        if self.organization(id).is_some_and(|org| org.kind.accepts_members())
            && self.organization_fund(id).is_some() && !self.civic_retired(id) {
            if self.organization(id).is_some_and(|o|o.kind==super::super::organization_registration::OrganizationKind::LaborUnion) {
                add("evening_classes","工会夜校教材授权",
                    "默认不开。按核准比例将下期实付公刊供教员读后授课，每份每晚一对一。降额或停止当期生效，不另付费。",None);
            }
            if self.organization(id).is_some_and(|o|o.kind.is_civic()){
                add("disc_room","出版方电气刻盘室",
                    "默认关闭。经核准后租电话局余班，每班付一小时当地工资为租金，另付两班实训、装机和双坯工料。每次质量验收耗一盘，另一盘付陆运。原稿七日内有效，到站时岗位仍有空缺才排听讲，逾期不退。逐班限于可用结余的核准比例。",None);
                add("film_voice","巡回片对白专款",
                    "默认关闭。按录放及交换两项核准额中较低者的议定比例，片方另付双坯、刻录班和独立运费，接映方装同步器、付带电班。讲者另占一小时，未到仍默映，停项不退已付款。",None);
                add("disc_hall","阅览室唱片接收",
                    "默认关闭。按可用结余核准比例租场、实训两班、装机和支付实到后的放盘值班。须有当期实付阅览席。停办不退已付工料。",None);
                add("film_location","在建工程和战后住房实录",
                    "默认不开。另批本地实景拍摄，限在场自愿操作员用一小时，现场记录纸按异地交换核准额比例实付。其余制片与发行沿用交换专款。停项中止新支出，不追收旧款。",None);
                add("film_series","巡回续片授权",
                    "默认不开。原片异地结场或运单到期四周后封存，先备一卷片基候拍，未映不计观众。每卷重新购买底片、冲印、运送和包场，限于异地交换余款的核准比例。停项保留原票。",None);
                add("film_exchange","新闻短片制作与异地交换",
                    "默认不开。仅用本会器械，在放映专款的核准份额内逐晚购料、拍摄、付一次陆运和订场，允许本会操作员接映外片。发运日起七日内收件排映，停项不退实付。",None);
                add("film_opening","首映开场实录授权",
                    "默认不准拍。按核准比例在四日内排可拍日，允许异会操作员只录公开片名、揭幕、场所及总人次，不披露观众身份。不另支款。",None);
                add("film_sessions","巡回放映专款",
                    "默认关闭。授权在任协调人每晚一小时、六批工料制作一卷，另订异会阅览室。每晚支出限于扣除欠薪、纸款、冻结款及争议后的可用半数乘授权比例。包场只付实到未自购席位、场租和照明。停项中止未付单，不退既付。",None);
            }
            add("daily_publication","本市行情日报发行",
                "直属组织须另批增印，比例按每四日排期。编辑须单独同意个人纸款与投递工资。停项不影响原周刊或已投递日报。",None);
            add("rural_reading","乡邮异地周刊订阅",
                "默认不订。须掌握乡村投递，每七日限一份。订费和全程运费合计限于扣除保留款后半数结余乘核准比例。末段须有公路，到站后由当地收件人阅读。停订不撤已发运件，过期或停运不退款。",None);
            add("foreign_reading","城市社团跨境航空订刊",
                "默认不订。另经授权后，每七日至多一份，运费与订费合计限于本地订阅余额乘核准比例。双方须有实刊、在场签字人与识字读者。停订不追改已交件。",None);
            add("daily_reading","本市行情日报另订",
                "默认不订。须先订周刊。每个非正期日限一份，按本期阅读额度扣除已付订费后的余额乘核准比例。缺稿、缺人或停项不续购。",None);
            add("reading_budget","本地公刊订阅授权",
                "默认不订。每七日最多购一期，以扣除欠薪、纸张和争议款后结余的一半乘核准比例为限。停止后不再续购。",None);
            if self.historical_subscription_body(id) {
                add("research_dues","会员研究筹资",
                    "默认关闭。须经会员表决并另批研究预算。下期在原会费限额内先补纸款，余额按核准比例最多补足一项研究的经费和保留款。停项后不再筹集。",None);
            }
            add("civic_research_budget","自有经费研究授权",
                "默认不拨款；须先核定目标。保护冻结款和办公、活动纸张后，以结余的一半乘核准比例为单项上限，不新设账户。",None);
        }
        if self.civic_payer(row) && self.ledger.default_account(id).is_some() {
            if row.kind().is_government() && self.technology_known_by(id,"public_higher_education",self.clock.current_day()) {
                add("engineering_class","公费工程扩招一班",
                    "直管须逐班启动。四周内最多一班，住房、卫生和原学务报价优先。按本地实付师薪、纸煤及工程实习余位开班，工程证须修满二十四学期。停止不撤已付课程。",None);
            }
            add("housing","住房、卫生与学务","按辖区城乡人口和卫生负荷核定四周限额，学务按实开班。居民可候位，直管须明定本科目目标，原单及教学优先，余款才付基层照护。",None);
            add("services","公共服务",&format!("按城镇、铁路、港口与驻军负荷采购{}",self.service_history(id)),None);
        }
        if row.kind().is_government() && self.ledger.default_account(id).is_some() {
            if row.kind() == Kind::CentralGovernment {
                let signed = self.org_registry.allocation.ration_signed(id);
                let basis = if explain_equipment { self.ration_details(id) } else { String::from("在辖区按日常口粮及冬储缺口采购") };
                add("rations", "公粮采购", &basis, signed.then_some(AllocationPhase::Waiting));
            }
            for good in ["small_arms","ammunition","paper","machinery"] {
                let stock = self.public_stores(id,good);
                let inbound = self.arms_inbound(id,good);
                let target = self.public_store_target(id,"",good);
                if good=="machinery" && stock==0 && (target==0 || self.active_opponent(id).is_none()) {continue;}
                let basis = match good {
                    "paper"=>"每人一份 5 克表格",
                    "machinery"=>"战时按所供部队的机械编制，从辖区当日完工批次采购，库限七日",
                    _=>"现役与千分之一人口应急编制取较大值，枪每人一支，弹每日五发备四周",
                };
                add(good,&format!("储备{}",commodity(good)),&format!("{basis}。目标 {}，已有 {}，合约待交付 {}",
                    quantity(good,target), quantity(good,stock), quantity(good,inbound)),
                    (inbound>0).then_some(AllocationPhase::Waiting));
            }
        }
        if row.kind() == Kind::MilitaryUnit {
            if let Some(army) = self.armies().get(id) {
                let mut goods = army.daily_military_demand(true);
                let current = self.current_army_demand(id);
                let personnel = army.strength.saturating_add(army.condition.wounded);
                if personnel>0 {
                    goods.insert("preserved_food".into(), (personnel as i64).saturating_mul(self.staple_weight_target() as i64));
                }
                let equipment = army.equipment_targets();
                for (k,q) in &equipment { *goods.entry(k.clone()).or_default() += *q; }
                for good in MILITARY_GOODS {
                    if !goods.contains_key(good) && (self.in_transit_army_milli(id, good) > 0
                        || self.org_registry.allocation.stopped(id, good) || self.allocation_serial(id, good).is_some()) {
                        goods.insert(good.to_owned(), 0);
                    }
                }
                for (good, q) in goods {
                    let cargo = self.in_transit_army_milli(id,&good);
                    let stock = army.ordnance.equipment_milli.get(&good).copied().unwrap_or_default()
                        + self.unissued_army_freight_milli(id,&good);
                    let label = if good=="preserved_food" { "军粮（含伤员）" } else { commodity(&good) };
                    let held = self.interrupted_depot_milli(id, &good);
                    let moving = cargo - held;
                    let daily = if good=="preserved_food" {q} else {current.get(&good).copied().unwrap_or(0)};
                    let mut basis = format!("当日日耗 {}，战时编制上限 {}，已配及待发 {}，在途 {}",
                        quantity(&good, daily), quantity(&good, q), quantity(&good, stock), quantity(&good, moving));
                    if daily > 0 && !equipment.contains_key(&good) {
                        basis.push_str("。按当期实发结案，未发日耗不累加");
                    }
                    if held > 0 {
                        basis.push_str(&format!("，停站待续运 {}", quantity(&good, held)));
                        if held == cargo { basis.push_str("。终止后原货主保留实停地库存，恢复受理不续原单"); }
                    }
                    add(&good,label,&basis,(cargo > 0).then_some(AllocationPhase::Waiting));
                }
            }
        }
        if matches!(row.kind(),Kind::Party | Kind::Guild) && self.paper_eligible(id) {
            let members=self.association_size(id);
            for (key,label,grams) in [("office","日常办公",5),("activity","组织活动",10)] {
                let (target,issued,_)=self.association_paper_need(id,key,self.clock.current_day());
                let stock=self.org_registry.allocation.policy(id,key).and_then(|p|p.printed).unwrap_or_default().detail();
                add(key,label,&format!("{members} 人每四周每人 {grams} 克纸，采购目标 {target} 批，已领 {issued} 批，每批 {} 克。{stock}", self.paper_pack()/100),None);
            }
        }
        if let Some(bank) = self.private_credit().banks().find(|b| b.organization==id) {
            let basis = format!("按贷款申请分批，受银行准备金、抵押品和单户限额约束。法定准备金 {}",currency.amount(bank.required_reserve()));
            add("working_credit","周转授信",&basis,None);
            add("investment_credit","扩产授信",&basis,None);
        }
        let plants=self.operated_plants(id);
        if !plants.is_empty() {
            let installed=plants.iter().fold(0i64,|n,(_,count)|n.saturating_add(*count));
            add("production","生产班次",&format!("实营 {} 厂，装机 {installed} 条，按工时、原料、实单和可用资金结算",plants.len()),None);
            add("consumables","日常耗材","按实际完成工班核定钢件和机器零件，与到期检修共用本厂资金",None);
            add("upkeep","设备维护","以到期未检修生产线为限",None);
        }
        if let Some(org) = self.organization(id) {
            if let Some(firm) = &org.firm {
                if self.funded_site_base(firm).is_some() {
                    let order = self.ledger.machine_holds().find(|(_,a,_)| org.account.as_deref() == Some(*a));
                    let sites = self.equipment_projects(id,firm);
                    if let Some((_,_,cap)) = order {
                        add("equipment","设备投资",&format!("设备采购已冻结 {}，尚未成交",currency.amount(cap)),Some(AllocationPhase::Waiting));
                    }
                    for (site,phase) in &sites {
                        let key = if site == id { "equipment".into() } else { format!("equipment:{site}") };
                        let state = if *phase == AllocationPhase::Active { "已付设备改装施工中".to_owned() }
                            else if *phase == AllocationPhase::Terminated && self.equipment_execution_pending(id,&key) {
                                "待件执行已终止，保留原货原款，不占名额。须另案恢复原单".to_owned()
                            }
                            else if *phase == AllocationPhase::Terminated {
                                let mut detail = "整套原地封存，不占名额，复用须重新取得名额并支付安装费".to_owned();
                                if explain_equipment {
                                    detail.push_str("。复用后按当前条件评估，");
                                    detail.push_str(&self.equipment_progress(id, site));
                                }
                                detail
                            }
                            else if explain_equipment { self.equipment_progress(id, site) }
                            else { "设备已购，等待运达与安装".to_owned() };
                        let name = OrgId::new(site).map_or_else(|_| site.clone(), |id| self.council_name(&id));
                        let stops = if explain_equipment { self.interruption_detail(site) } else { String::new() };
                        add(&key,"设备投资",&format!("{name}，{state}{stops}"),Some(*phase));
                    }
                    if !sites.is_empty() {
                        for lot in self.allocation_lots() {
                            let Some((key,cap,extra,day))=self.operated_offer(lot,id) else {continue;};
                            let detail=format!("货批 {}，{} 报价需追加 {}，授权上限 {}。余程按实付，沿用原名额。撤销追加不改变货权。",
                                lot.id, meeting_date(day), currency.amount(extra), currency.amount(cap));
                            add(&key,"设备续运追加运费",&detail,None);
                        }
                    }
                }
                if org.is_merchant() {
                    for good in &org.goods {
                        let lots = self.allocation_lots().filter(|l| l.owner() == firm && l.good == *good
                            && (l.is_open_merchandise() || self.unpaid_cargo_bill(l.id)));
                        let (n, volume) = lots.fold((0usize,0i64),|(n,qty),l|
                            (n+1,qty.saturating_add(if l.is_open_merchandise() {l.quantity_milli} else {0})));
                        add(&format!("trade:{good}"),&format!("经销{}",self.macro_economy.commodity_info(good).map_or(commodity(good),|v|v.0)),
                            &format!("以目的地净买单、运力及到岸成本为限。未结货批 {n} 批，含待结票据。余货 {}", quantity(good,volume)),
                            (n > 0).then_some(AllocationPhase::Waiting));
                    }
                }
            }
        }
        if let Some(project) = self.research_progress(id) {
            let title = self.technologies().get(project.technology).map_or(project.technology, |t| t.name.as_str());
            add("research","研究",&format!("{}，已用 {} / {} 日", title, project.elapsed_days, project.required_days),
                Some(AllocationPhase::Active));
        }
        if row.kind().is_government() || row.kind() == Kind::MilitaryUnit {
            for (decision, army, left) in self.active_policing(id) {
                let order = &decision.order;
                let present = self.can_garrison(&order.government, order.district, army);
                let status = if present { "驻防中" } else { "驻防中断，保留原预付和名额" };
                add(&format!("security:{}", order.id), "治安派遣",
                    &format!("区 {}，{} 派遣 {}，已预付 {}，剩余 {left} 日，{status}。签发后本区冷却 42 日",
                        order.district.index(), self.org_registry.reporting_row(&order.government)
                            .map_or_else(|| "原政府".into(), |org| self.council_name(org.id())),
                        self.org_registry.reporting_row(army).map_or_else(|| "原驻军".into(), |org| self.council_name(org.id())),
                        self.organization_currency(&order.government).amount(decision.paid)),
                    Some(if present { AllocationPhase::Active } else { AllocationPhase::Waiting }));
            }
        }
        for r in self.construction_records().filter(|r| r.project.organization == id
            && matches!(r.phase(), ConstructionPhase::Building | ConstructionPhase::Suspended)) {
            add(&r.project.id,"厂房建设",&format!("{} m²，地块与建设合同已占用", r.project.footprint_m2),
                Some(if r.phase() == ConstructionPhase::Building { AllocationPhase::Active } else { AllocationPhase::Waiting }));
        }
        if self.civic_payer(row) {self.open_municipal_works(id,Some(&mut v));}
        for (edge,done,total,held,paused) in self.active_carrier_works(id) {
            v.push(Project{key:format!("corridor:{edge}"),name:"交通走廊建设".into(),
                basis:format!("线路 {edge}，已付工时 {done}/{total}，工资冻结 {}{}",currency.amount(held),
                    if paused {"，工区控制权变动，停工保留合同"} else {""}),
                external:Some(if paused {AllocationPhase::Waiting} else {AllocationPhase::Active})});
        }
        for (serial,edge,cession,done,total,materials,wages,released) in self.displaced_carrier_works(id) {
            v.push(Project{key:format!("corridor-closed:{serial}"),name:"交通走廊建设".into(),
                basis:format!("线路 {edge}，工区割让后终止（{cession}），已付工时 {done}/{total}，材料实付 {}，工资实付 {}，解除冻结 {}",
                    currency.amount(materials),currency.amount(wages),currency.amount(released)),
                external:Some(AllocationPhase::Terminated)});
        }
        v
    }

    fn equipment_progress(&self, org: &str, site: &str) -> String {
        use crate::formal_bootstrap::freight::FreightState;
        let (mut arrived, mut moving, mut stopped, mut awaiting) = (0, 0, 0, 0);
        let mut at_station = 0;
        let mut policy=None;
        let mut restriction=None;
        let mut missing = None;
        let mut expansion = None;
        for lot in self.allocation_lots().filter(|l| l.pending_equipment_site() == Some(site)
            && self.equipment_operator(l) == Some(org)) {
            if let Some(destination) = lot.expansion_destination() {
                expansion = Some((destination, lot.purchase_centimes));
            }
            match lot.state {
                FreightState::Delivered { .. } => { arrived += 1; continue; }
                FreightState::InTransit { reservation_id, .. } if self.economic_opening.industry_shift_fuel()
                    && self.transport.completed(reservation_id).is_some() => at_station += 1,
                FreightState::InTransit { .. } => moving += 1,
                FreightState::Interrupted { .. } => {
                    stopped += 1;
                    if restriction.is_none() {
                        restriction=self.equipment_restriction(lot,policy.get_or_insert_with(||self.trade_policy()));
                    }
                }
                FreightState::Purchased => awaiting += 1,
                FreightState::Sold { .. } => continue,
            }
            missing.get_or_insert(lot.good.as_str());
        }
        let total = arrived + moving + stopped + awaiting + at_station;
        if total == 0 { return "待核对设备货批".into(); }
        let mut status = format!("已购设备到厂 {arrived}/{total} 批");
        if let Some(good) = missing {
            if moving > 0 { status.push_str(&format!("，在途 {moving} 批")); }
            if at_station > 0 { status.push_str(&format!("，抵站待验 {at_station} 批")); }
            if stopped > 0 { status.push_str(&format!("，中断待续运 {stopped} 批")); }
            if awaiting > 0 { status.push_str(&format!("，待发 {awaiting} 批")); }
            let name = self.macro_economy.commodity_info(good).map_or(commodity(good), |v| v.0);
            status.push_str(&format!("，尚缺{name}"));
            if let Some(reason)=restriction {status.push_str(&format!("，{reason}"));}
        } else {
            status.push('，');
            status.push_str(&self.delivered_equipment_status(site, org, expansion));
        }
        status
    }

    pub fn allocation_view(&self, org: &str) -> io::Result<AllocationView> {
        self.allocation_rows(org, true)
    }

    pub(in crate::formal_bootstrap) fn allocation_summary(&self, org: &str) -> io::Result<AllocationView> {
        self.allocation_rows(org, false)
    }

    fn allocation_rows(&self, org: &str, explain_equipment: bool) -> io::Result<AllocationView> {
        let row = self.org_registry.get(&OrgId::new(org)?)?;
        let (capacity, explain) = self.execution_capacity(row);
        let mut factors = explain();
        let account = row.account_balance(&self.ledger).ok();
        if let Some(balance) = &account {
            if balance.reserved > 0 { factors.push_str(&format!(" · 另冻结 {}", self.organization_currency(org).amount(balance.reserved))); }
        } else { factors.push_str(" · 无独立可用账户"); }
        if row.kind()==Kind::MilitaryUnit && self.armies().get(org).is_some_and(|a|self.army_supplied_by_home(a)) {
            factors.push_str(" · 采购从供给国库实付");
        }
        let available = account.map_or(0,|a| a.available);
        let book = &self.org_registry.allocation;
        let items = self.project_rows(row, explain_equipment).into_iter().map(|p| {
            let policy = book.policy(org,&p.key);
            let stopped = policy.is_some_and(|p| p.stopped);
            let manual = policy.is_some_and(|p| p.player_target.is_some());
            let target = book.target(org,&p.key);
            let mut detail = p.basis;
            let last = policy.and_then(|p| p.last.as_ref());
            let amount = |n: i64, unit: &str| match unit {
                "分" => self.organization_currency(org).amount(n),
                "千分单位" if matches!(p.key.as_str(), "office" | "activity") => format!("{n} 批"),
                "千分单位" => self.allocation_quantity(&p.key, i128::from(n)),
                _ => format!("{n}{unit}"),
            };
            if let Some(last) = last {
                let action = if p.key=="rations" {"当轮签购"} else if last.unit == "分" { "实付" } else { "已完成" };
                detail.push_str(&format!(" · {} {action} {}，本批需求 {}",
                    meeting_date(last.day), amount(last.spent,&last.unit), amount(last.gap,&last.unit)));
            }
            if manual && target != Satisfaction::Full { detail.push_str(" · 玩家限定"); }
            if let Some(policy) = policy.filter(|p| !p.credit_due.is_empty()) {
                let count = policy.credit_due.len();
                let label = if book.pending(org,&p.key) { "原批待审" } else { "上次周审未付" };
                detail.push_str(&format!(" · {label} {count} 户"));
            }
            if let Some(record)=book.current(org,&p.key) {
                let serial = policy.unwrap().serial;
                detail.push_str(&format!(" · 第 {serial} 号于 {} 立项，{}",meeting_date(record.day),record.phase.label()));
                if let Some(note)=record.note.as_ref() {detail.push_str(&format!(" · {note}"));}
                if let Some(n)=record.remaining.filter(|_|record.phase.active()) {
                    detail.push_str(&format!(" · 本批尚需 {}", amount(n,last.map_or("",|r|r.unit.as_str()))));
                }
                for old in book.recent_results(serial) {
                    let r=&book.results[old];
                    detail.push_str(&format!(" · #{old} {}",r.phase.label()));
                    if let Some(note)=r.note.as_ref() {detail.push_str(&format!("（{note}）"));}
                }
            }
            let phase = p.external.or_else(|| stopped.then_some(AllocationPhase::Terminated))
                .or_else(|| book.current(org,&p.key).map(|r| r.phase))
                .unwrap_or_else(|| if stopped { AllocationPhase::Terminated }
                    else if last.is_some_and(|r| r.gap > 0 && r.spent >= r.gap) { AllocationPhase::Completed }
                    else { AllocationPhase::Idle });
            AllocationItem { id:p.key, name:p.name, detail, phase, active:phase.active(), stopped, manual, target,
                serial:policy.map_or(0,|p| p.serial), priority:policy.and_then(|p| p.priority).unwrap_or_default(),
                share:policy.and_then(|p| p.share) }
        }).collect();
        Ok(AllocationView {capacity,active:self.execution_load(row,None),factors,available,items})
    }
}

#[cfg(test)]
#[test]
fn idle_shift_releases_only_its_slot_while_machine_order_stays_frozen() -> io::Result<()> {
    let data = crate::formal_bootstrap::WorldBootstrap::load()?;
    let mut w = data.create("empire_of_japan")?;
    w.clock.advance_minutes(56 * crate::formal_clock::MINUTES_PER_DAY)?;
    let firm = "firm:carnegie_steel";
    let plant = &w.enterprise_opening.industry[firm];
    let org = plant.organization();
    let account = plant.account();
    let hold = format!("machine-order:56|{firm}|{}", w.credit_center(plant)?);
    let before = w.allocation_view(&org)?.active;
    if w.ledger.default_account(firm).unwrap().available == 0 {
        let payer = w.ledger.cash_accounts().filter(|(_, role, _)| *role == "r1_cohort")
            .max_by_key(|(_, _, cash)| *cash).unwrap().0.to_owned();
        w.ledger.transfer("fixture:machine", &payer, &account, 1, w.clock.snapshot().total_minutes, "goods", firm)?;
    }
    w.ledger.reserve(&hold, &account, 1)?;
    w.validate_machine_orders()?;
    let reserved = w.ledger.default_account(firm).unwrap().reserved;
    // Yesterday's unfilled request has no new completed shift to supply.
    w.org_registry.allocation.start(&org, "consumables".into(), 55);
    let serial = w.allocation_serial(&org, "consumables").unwrap();
    assert_eq!(w.allocation_view(&org)?.active, before + 2);
    w.advance_allocations()?;
    assert_eq!(w.allocation_phase(&org, "consumables", serial), Some(AllocationPhase::Failed));
    let view = w.allocation_view(&org)?;
    assert_eq!(view.active, before + 1);
    assert!(view.items.iter().any(|item| item.id == "equipment" && item.active));
    assert_eq!(w.ledger.default_account(firm).unwrap().reserved, reserved);
    w.validate_machine_orders()
}

#[cfg(test)]
#[test]
fn research_replacement_requires_room_after_downgrade() -> io::Result<()> {
    use crate::org_core::{Amendment, Percent};
    let data = crate::formal_bootstrap::WorldBootstrap::load()?;
    // Opening merchants have no rail-mail receipt. Use a sovereign with
    // competing public projects and a directly authorized signatory.
    let mut w = data.create_sovereign("qing_empire")?;
    let shop = "organization:gov_qing_empire";
    assert_eq!(w.player, "person:historical_guangxu");
    assert!(!w.player_commands_government(shop), "the head of state is not the cabinet signatory");
    let signer = w.government_mandate(shop).unwrap().signatory.expect("actual Qing signatory").to_owned();
    assert_eq!(signer, "person:historical_cixi");
    // Select the already authorized actor; do not change the constitution or grant any office.
    w.player = signer.clone();
    assert!(w.player_commands_government(shop));
    w.fund_research_fixture(shop, 1_000);
    let id = OrgId::new(shop)?;
    for i in 0..w.org_registry.get(&id)?.factions().len() {
        w.org_registry.set_discontent(&id, i, Percent::new(50)?)?;
    }
    // Select the first charter step which adds room for a paid project.
    w.org_registry.amend(&id, Amendment::Openness(Percent::new(0)?))?;
    let base = w.allocation_room(shop);
    for openness in (10..=100).step_by(10) {
        w.org_registry.amend(&id, Amendment::Openness(Percent::new(openness)?))?;
        if w.allocation_room(shop) > base { break; }
    }
    assert!(w.allocation_room(shop) > base);
    let choices: Vec<_> = w.eligible_research(shop).filter(|(_, t, _)| t.research_days <= 400)
        .take(2).map(|(key, _, _)| key.to_owned()).collect();
    assert_eq!(choices.len(), 2);
    w.switch_research(shop, &choices[0])?;
    for key in ["housing", "services", "paper", "ammunition", "small_arms", "rations"] {
        if w.allocation_room(shop) == 0 { break; }
        let proposal = AllocationChange::Start(key.into());
        if w.check_allocation(shop, &proposal).is_ok() {
            w.apply_player_allocation(shop, proposal)?;
        }
    }
    assert_eq!(w.allocation_room(shop), 0);
    w.switch_research(shop, &choices[1])?;
    w.org_registry.amend(&id, Amendment::Openness(Percent::new(0)?))?;
    assert_eq!(w.player, signer);
    assert!(w.player_commands_government(shop));
    let view = w.allocation_view(shop)?;
    assert!(view.active > view.capacity);
    let cash = w.ledger.default_account(shop).unwrap().available;
    w.switch_research(shop, &choices[1])?;
    let rejected = w.switch_research(shop, &choices[0]).unwrap_err();
    assert!(rejected.to_string().contains("组织执行名额已满"));
    assert_eq!(w.ledger.default_account(shop).unwrap().available, cash);
    assert_eq!(w.research_progress(shop).unwrap().technology, choices[1]);
    w.cancel_research(shop)?;
    assert!(w.start_research(shop, &choices[0]).is_err());
    assert_eq!(w.ledger.default_account(shop).unwrap().available, cash);
    Ok(())
}

type Procedure=(&'static str,i64,&'static str,i64,&'static str);

impl InitialWorld {
    // A process contributes at most one slot weight. Evidence expiry only
    // affects new admissions. No signed obligation is removed here.
    fn administrative_work(&self,owner:&str)->[Option<Procedure>;6] {
        let table=self.active_tabulation(owner);
        let day=self.clock.current_day();
        let quality=self.organization(owner).and_then(|o|o.firm.as_deref())
            .and_then(|f|self.enterprises.lines.get(f))
            .filter(|l|l.state.operating_id()==Some("machine_works.inspected")
                && l.plant.organization()==owner && self.paid_commercial_shift(&l.plant)
                && self.technology_known_by(owner,"statistical_process_control",day-1))
            .map(|_|(day,1,"机加工抽检返工","班"))
            .or_else(||self.process_control_log(owner).map(|(d,n)|(d,n,"备件多箱验量","箱")));
        [
            self.received_rail_post(owner).filter(|d|self.technology_known_by(owner,"railway_post",d-1)).map(|d|("railway_post",d,"铁路转陆路收刊",1,"件")),
            self.current_measurement(owner).map(|d|("metric_standards",d,"异地整批计量交收",1,"单")),
            table.map(|(d,_)|("census_tabulation",d,"同档市政分区制表",2,"地")),
            table.filter(|(_,n)|*n>0).map(|(d,n)|("vital_registers",d,"单一辖区上日死亡登记汇总",n,"人")),
            self.paid_exchange_duty(owner).map(|d|("telephone_repeaters",d,"本局双端实付接通",1,"次")),
            quality.map(|(d,n,label,unit)|("statistical_process_control",d,label,n,unit)),
        ]
    }

    pub(in crate::formal_bootstrap) fn administrative_adoption(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.birth_statistics_adoption(owner,out);
        self.printer_adoption(owner,out);
        if out.has("telephone_repeaters") {
            if let Some((day,center))=self.repeater_installation(owner) {
                out.installed("telephone_repeaters",day,center,"中继安装及本地回线带电验收");
            }
        }
        for (id,day,site,n,unit) in self.administrative_work(owner).into_iter().flatten() {
            out.used(id,day,site,n,unit);
            if id=="telephone_repeaters" {out.used("long_distance_telephony",day,site,n,unit);}
        }
    }
}
