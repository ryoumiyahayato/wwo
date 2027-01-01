//! A public corridor order buys its bill of materials and reserves its payroll.
//! Only paid shifts taken from the district's same-day labor budget commission it.
use super::{invalid, private_credit::BankStatus, BondOrder, BondPurpose, InitialWorld, MAX_AMOUNT};
use crate::{
    administrative::AdminId, formal_bootstrap::organization_diplomacy::Conflict,
    formal_ledger::{Ledger, PaymentLeg}, formal_macro::LocalInputs, transport::TransportMode,
};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[path = "rail_recovery.rs"]
mod rail_recovery;
#[path = "roads.rs"]
pub(super) mod roads;
#[path = "rail_loads.rs"]
pub(in crate::formal_bootstrap) mod rail_loads;
#[path = "rail_concessions.rs"]
mod rail_concessions;
use rail_concessions::{RailConcession,RailOrder};
use crate::formal_bootstrap::organization_registration::TerritorialEvent;

const MAX_SLOTS: u32 = 128;
const MAX_MEMBERS: usize = 4;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct CorridorWork {
    #[serde(default,skip_serializing_if="Option::is_none")] concession: Option<RailConcession>,
    serial: u64, pub(super) government: String, operator: String, center: String, unit: String,
    district: Option<AdminId>, slots: u32, installed_before: u32, canal: bool,
    pub(super) subscribed: BTreeMap<String,String>, materials_paid: i64, hourly_wage: i64,
    hours: u32, last_day: i64, arrears: i64,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")] pub(super) earmarked:BTreeMap<String,i64>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DisplacedWork {
    edge: String,
    cession: String,
    pub(super) work: CorridorWork,
}

impl super::Finance {
    pub(in crate::formal_bootstrap) fn freight_track_open(&self,edge:&str)->bool{
        self.works.get(edge).is_none_or(|w|w.concession.is_none() && w.subscribed.is_empty())
    }
    fn next_corridor_serial(&self) -> u64 {
        (self.works.len() + self.displaced_works.len()) as u64 + 1
    }

    pub(super) fn retain_corridor_receipts(&self, ledger: &Ledger, live: &mut crate::formal_ledger::Retention) {
        self.roads.retain(live);
        for work in self.works.values().chain(self.displaced_works.iter().map(|r| &r.work)) {
            live.ids.insert(format!("corridor-materials:{}", work.serial));
            live.ids.extend(ledger.corridor_shift_ids(work.serial).map(str::to_owned));
            live.references.extend(work.subscribed.keys().map(|id| format!("bond:{id}")));
        }
    }
}

impl CorridorWork {
    fn signed_by(&self, owner: &str) -> bool {
        self.operator == owner || self.government == owner
            || self.concession.as_ref().is_some_and(|c| c.sovereign == owner)
    }

    fn payer(&self) -> String {
        self.concession.as_ref().map(|g| g.investor_account.clone())
            .unwrap_or_else(|| format!("account:treasury:{}", self.government))
    }
    fn required_hours(&self) -> u32 { self.slots * if self.canal { 160 } else { 80 } }
    fn completed(&self) -> bool { self.hours == self.required_hours() }
    fn lots(&self, maintenance: bool) -> [(&'static str,i64); 3] {
        let n = i64::from(self.slots);
        let materials = if self.canal { [("cement",2400),("steel",350),("machinery",120)] }
            else { [("railway_equipment",1000),("steel",500),("lumber",650)] };
        materials.map(|(g,q)| (g, if maintenance { (q*n+999)/1000 } else { q*n }))
    }
    fn payroll_hold(&self) -> String {format!("corridor-payroll:{}",self.serial)}
    fn budget(&self) -> i64 {self.hourly_wage*i64::from(self.required_hours()-self.hours)}
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn active_carrier_works<'a>(&'a self,owner:&'a str)
        ->impl Iterator<Item=(&'a str,u32,u32,i64,bool)>+'a {
        self.finance.works.iter().filter_map(move |(edge,w)|
            (!w.completed() && w.signed_by(owner))
            .then(|| (edge.as_str(),w.hours,w.required_hours(),w.budget(),self.corridor_paused(w))))
    }

    fn corridor_paused(&self, w: &CorridorWork) -> bool {
        w.district.is_none_or(|d| self.administration().get(d).is_none_or(|s| s.contested
            || s.occupation == crate::administrative::Occupation::Occupied)
            || self.fiscal_district_owner(d) != Some(&w.government))
    }

    pub(in crate::formal_bootstrap) fn displaced_carrier_works<'a>(&'a self, owner: &'a str)
        -> impl Iterator<Item=(u64,&'a str,&'a str,u32,u32,i64,i64,i64)>+'a {
        self.finance.displaced_works.iter().rev().filter(move |r| r.work.signed_by(owner)).map(|r| {
            let w = &r.work;
            (w.serial, r.edge.as_str(), r.cession.as_str(), w.hours, w.required_hours(),
                w.materials_paid, i64::from(w.hours)*w.hourly_wage, w.budget())
        })
    }

    fn displaced_by(&self, w: &CorridorWork, event: &TerritorialEvent) -> bool {
        let parent = self.fiscal_subject(&w.government).map(|(_, p)| p.organization.as_str());
        !w.completed() && w.last_day <= event.minute / crate::formal_clock::MINUTES_PER_DAY
            && w.district.is_some_and(|d| event.cedes(d, &w.government, parent))
    }

    pub(in crate::formal_bootstrap) fn close_ceded_works(&mut self, event: &TerritorialEvent) -> io::Result<()> {
        let orders = self.finance.works.iter().filter(|(_, w)| self.displaced_by(w, event))
            .map(|(edge, _)| (edge.clone(), event.order.id.clone())).collect();
        self.release_displaced_works(orders)
    }

    pub(super) fn close_legacy_displaced_works(&mut self) -> io::Result<()> {
        let orders = self.finance.works.iter().filter_map(|(edge, w)| {
            if w.completed() || self.fiscal_district_owner(w.district?) == Some(&w.government) { return None; }
            let event = self.territorial_events().iter().rev().find(|e| !e.rejected
                && e.order.occupation == crate::administrative::Occupation::Unoccupied
                && e.changes.iter().any(|c| Some(c.admin_id) == w.district))?;
            self.displaced_by(w, event).then(|| (edge.clone(), event.order.id.clone()))
        }).collect();
        self.release_displaced_works(orders)
    }

    fn release_displaced_works(&mut self, orders: Vec<(String,String)>) -> io::Result<()> {
        // Validate every distinct hold before changing any of them or committing the peace.
        for (edge, _) in &orders {
            let w = &self.finance.works[edge];
            if !self.ledger.corridor_payroll_reserved(&w.payroll_hold(), &w.payer(), w.budget()) {
                return Err(invalid("割让工区的工资预留与合同不符。"));
            }
        }
        for (edge, cession) in orders {
            let w = &self.finance.works[&edge];
            self.ledger.release(&w.payroll_hold(), w.budget())?;
            let work = self.finance.works.remove(&edge).unwrap();
            self.finance.displaced_works.push(DisplacedWork { edge, cession, work });
        }
        Ok(())
    }

    pub(super) fn works_district(&self, place:&str) -> Option<AdminId> {
        self.administrative_opening.places.get(place).copied().or_else(||
            self.administrative_opening.district_at(self.transport.network().node_coordinates(place)?))
    }

    /// Award the works only for a real carrier's line and the host's own territory.
    /// Cross-border routes require a jointly permitted end; finance does not confer sovereignty.
    pub(in crate::formal_bootstrap) fn propose_carrier_works(&mut self, edge_id:&str, operator:&str, actor:&str, slots:u32) -> io::Result<()> {
        if let Some(order) = self.autonomous_foreign_rail(edge_id, operator)? {
            return self.authorize_works(edge_id, operator, actor, slots, None, Some(order));
        }
        self.authorize_works(edge_id,operator,actor,slots,None,None)
    }

    /// The treasury and carrier both sign; a carrier manager cannot vote another
    /// government's funds, nor can a public officer pledge an unrelated carrier's tolls.
    pub fn authorize_corridor_works(&mut self, edge_id:&str, operator:&str, carrier_agent:&str, slots:u32, treasury_agent:&str) -> io::Result<()> {
        self.authorize_works(edge_id,operator,carrier_agent,slots,Some(treasury_agent),None)
    }

    fn authorize_works(&mut self,edge_id:&str,operator:&str,actor:&str,slots:u32,treasury_agent:Option<&str>,grant:Option<RailOrder>)->io::Result<()> {
        let mandate=if treasury_agent.is_none() {self.carrier_mandate(operator,actor)}
            else {self.org_can_borrow_or_transfer_asset(operator,actor)};
        if self.finance.works.contains_key(edge_id) || !(1..=MAX_SLOTS).contains(&slots)
            || !mandate || self.allocation_room(operator)==0 {
            return Err(invalid("工程已经立项或缺少承办授权。"));
        }
        let net=self.transport.network();
        let edge=net.segment(edge_id).ok_or_else(||invalid("没有这条线路。"))?;
        if edge.prototype_only || !matches!(edge.mode,TransportMode::Rail|TransportMode::InlandWaterway)
            || !net.availability(edge_id).is_some_and(|a|a.open && a.cause.is_none()) {
            return Err(invalid("此段不能立项。"));
        }
        let before=edge.profile.capacity_units;
        self.transport.expanded_capacity(edge_id,slots)?;
        let canal=edge.mode==TransportMode::InlandWaterway;
        let org=self.organization(operator).ok_or_else(||invalid("承办商号未登记。"))?;
        let account=self.ledger.default_account(org.firm.as_deref().unwrap_or(""))
            .ok_or_else(||invalid("承办商号无营业账户。"))?.account_id;
        let carriers=self.bulk_carriers();
        let serves=|p:&str| carriers.get(p).is_some_and(|s|s==account)
            || net.segment(&format!("transfer:{p}")).is_some_and(|e|carriers.get(&e.from).is_some_and(|s|s==account));
        let (from,to)=if let Some(request)=&grant {
            if !serves(&edge.from) && !serves(&edge.to) {return Err(invalid("承办商号没有本线运输业务。"))}
            if self.works_district(&edge.from).and_then(|d|self.fiscal_district_owner(d))==Some(&request.host) {
                (&edge.from,&edge.to)
            } else { (&edge.to,&edge.from) }
        } else if serves(&edge.from) {(&edge.from,&edge.to)} else if serves(&edge.to) {
            (&edge.to,&edge.from)
        } else {return Err(invalid("承办商号没有本线运输业务。"))};
        let district=self.works_district(from).ok_or_else(||invalid("工区未定。"))?;
        let other=self.works_district(to).and_then(|d|self.fiscal_district_owner(d)).ok_or_else(||invalid("线路终点辖权未定。"))?;
        let government=self.fiscal_district_owner(district).filter(|g|self.public_works_authorized(g,treasury_agent))
            .ok_or_else(||invalid("须有当地国库的公共工程授权。"))?.to_owned();
        if self.allocation_room(&government)==0 {return Err(invalid("财政签约方执行名额已满。"));}
        if other!=government && !self.corridor_commercial_access(&government,other) {
            return Err(invalid("跨境工段尚无通商准入。"));
        }
        let unit=self.market_unit_at(from).ok_or_else(||invalid("工区无市场。"))?.to_owned();
        let center=self.administrative_market_book().and_then(|b|b.districts.get(&district))
            .map(|(c,_)|c.to_owned()).filter(|c|self.macro_economy.local.get(c).is_some_and(|n|n.unit==unit))
            .ok_or_else(||invalid("工区无本地工料市场。"))?;
        let hourly_wage=org.terms.as_ref().map(|r|r.wage_per_hour).filter(|n| (1..=1_000_000).contains(n))
            .or_else(||org.jobs.iter().filter_map(|j|self.work_opening.job(j).map(|j|j.wage_per_hour).filter(|n|(1..=1_000_000).contains(n))).min())
            .ok_or_else(||invalid("工区无可核定工价。"))?;
        let concession=grant.map(|order|self.sign_rail_grant(order,operator,&government,other,canal)).transpose()?;
        if concession.as_ref().is_some_and(|g|self.allocation_room(&g.sovereign)==0) {
            return Err(invalid("特许合同签约方执行名额已满。"));
        }
        let mut row=CorridorWork{concession,serial:self.finance.next_corridor_serial(), government,operator:operator.into(),unit,center,
            district:Some(district),slots,installed_before:before,canal,hourly_wage,last_day:self.clock.current_day(),..Default::default()};
        let lots=row.lots(false);
        let quote=lots.iter().try_fold(0i64,|s,(g,q)|self.macro_economy.construction_input_quote(&row.unit,&row.center,g,*q)
            .and_then(|n| s.checked_add(n).filter(|v|*v<=MAX_AMOUNT).ok_or_else(||invalid("工程造价超限。"))))?;
        let total=quote.checked_add(row.budget()).filter(|&n|n<=MAX_AMOUNT).ok_or_else(||invalid("工程造价超限。"))?;
        let payer=if let Some(g)=&row.concession {g.investor_account.clone()}else{self.ledger.treasury_account(&row.government)?};
        let own=if let Some(g)=&row.concession {
            if self.concession_funding(g)?<total {return Err(invalid("外方实缴工料款不足。"))}
            total
        }else{self.discretionary_cash(&row.government).max(0).min(total)};
        if row.concession.is_none() && (own < total.div_euclid(5) || self.fiscal_standing(&row.government).is_none_or(|s| s.under_pressure)) {
            return Err(invalid("国库无足够自筹款，或尚有到期欠款。"));
        }
        let mut gap=total-own;
        let mut tranches=Vec::new();
        if gap>0 {
            let freeze_foreign=self.foreign_subscription_suspended(&row.government);
            let coupon=self.sovereign_coupon(&row.government,gap,90,100);
            let mut books=self.finance.private_credit.banks.values().filter_map(|bank|{
                if bank.status!=BankStatus::Operating || self.player_directs(&bank.organization) {return None}
                let district=self.works_district(&self.organization(&bank.organization)?.place)?;
                let issuer=self.fiscal_district_owner(district)?;
                if issuer!=row.government && (freeze_foreign || !self.corridor_commercial_access(&row.government,issuer)) {return None}
                let cash=bank.balance(&self.ledger)?;
                // Single-government exposure across every open concession. Do not extend deposit reserves.
                let outstanding=self.government_bonds(&row.government).filter(|b|b.investor==bank.organization)
                    .map(|b|i128::from(b.principal-self.bond_payments(&b.id).map_or(0,|p|p.principal))).sum::<i128>();
                let cap=(i128::from(bank.single_borrower_limit())-outstanding).max(0) as i64;
                let limit=cap.min(bank.cash_for_new_risk(cash.available)).min(cash.cash.saturating_sub(bank.reserve_commitment()));
                (limit>0).then_some((issuer!=row.government,std::cmp::Reverse(limit),bank.organization.clone()))
            }).collect::<Vec<_>>();
            books.sort_unstable();
            for (foreign,std::cmp::Reverse(limit),bank) in books.into_iter().take(MAX_MEMBERS) {
                let n=gap.min(limit); if n==0 {break}
                let id=format!("corridor_{}_{}",row.serial,tranches.len()+1);
                row.subscribed.insert(id.clone(),bank.clone());
                tranches.push(BondOrder{id,government:row.government.clone(),investor:bank,purpose:BondPurpose::Construction,
                    principal:n,coupon_bp:if foreign{coupon.saturating_add(50).min(10_000)}else{coupon},period_days:90,periods:8});
                gap-=n;
            }
        }
        if gap!=0 {return Err(invalid("承销不足，工程未开。"));}
        let minute=self.clock.snapshot().total_minutes;
        self.ledger.treasury_account(&row.government)?;
        if !self.ledger.corridor_payroll_reserved(&row.payroll_hold(),&payer,0){return Err(invalid("工程工资编号已用。"));}
        if self.ledger.default_account(&row.government).is_none_or(|a|a.cash>MAX_AMOUNT-(total-own))
            || self.ledger.default_account(&format!("cohort:producers:{}:0",row.center)).is_none()
            || self.macro_economy.local[&row.center].receipts_due>MAX_AMOUNT-quote {
            return Err(invalid("工程账户或交易额度不足。"));
        }
        let market=self.macro_economy.markets()[&row.unit].id.clone();
        self.ledger.ensure_market_seller(&market)?;
        let seller=Ledger::market_account_id(&market);
        let order=format!("corridor-materials:{}",row.serial);
        if self.ledger.room_for_receipt(&seller).unwrap_or(0)<quote || self.ledger.has_payment_batch(&order)
            || lots.iter().any(|(g,_)|self.ledger.payment(&format!("{order}:{g}")).is_some()) {
            return Err(invalid("材料收款账户已满。"));
        }
        self.underwrite_works(&row,&tranches,&payer,minute)?;
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&row.unit,&row.center,&lots,|costs|{
            let ids=lots.map(|(good,_)|format!("{order}:{good}"));
            let legs=costs.iter().zip(lots.iter()).zip(ids.iter()).map(|((&amount,&(good,_)),id)|
                PaymentLeg{id,from:&payer,to:&seller,amount,kind:"goods",reference:good}).collect::<Vec<_>>();
            ledger.batch_payment(&order,&legs,minute,&BTreeMap::new())
        })?;
        self.ledger.reserve(&row.payroll_hold(),&payer,row.budget())?;
        row.materials_paid=quote;
        if let Some(g)=row.concession.as_mut() {
            if g.redemption == 0 {g.redemption=total;}
            self.report_rail_grant(&row.government,&g.sovereign,edge_id,"缔约","两方签订铁路特许合同，工料与工钱已有着落。",minute);
        }
        self.finance.works.insert(edge_id.to_owned(),row);
        Ok(())
    }

    fn corridor_commercial_access(&self,a:&str,b:&str)->bool {
        let treaties=self.opening_commercial_instruments();
        self.diplomacy_status_bridge(treaties.as_ref()).bilateral(a,b).is_some_and(|r|
            r.conflict!=Conflict::War && !r.exporter_embargoes_importer && !r.importer_embargoes_exporter
            && (r.mutual_trade_agreement || r.peace_mfn || r.import_terms.is_some_and(|t| t.has_commercial_clause)))
    }

    fn underwrite_works(&mut self,works:&CorridorWork,shares:&[BondOrder],treasury:&str,minute:i64)->io::Result<()> {
        if shares.is_empty(){return Ok(())}
        let mut rows=Vec::new();
        for order in shares {
            if self.finance.bonds.contains_key(&order.id) {return Err(invalid("工程债编号已用。"))}
            let debt=order.debt(minute,&self.ledger)?;
            let bank=&self.finance.private_credit.banks[&order.investor];
            bank.check_reserve(&self.ledger)?;
            if bank.corridor_face.checked_add(order.principal).is_none_or(|v|v>MAX_AMOUNT) {
                return Err(invalid("承销敞口超限。"));
            }
            let reference=format!("bond:{}",order.id);
            rows.push((format!("issue:{reference}"),reference,debt));
        }
        let legs=rows.iter().zip(shares).map(|((id,reference,d),o)| PaymentLeg{
            id,from:&d.creditor_account,to:treasury,amount:o.principal,kind:"bond_issue",reference
        }).collect::<Vec<_>>();
        self.ledger.batch_payment(&format!("corridor-subscription:{}",works.serial),&legs,minute,&BTreeMap::new())?;
        for ((_,reference,debt),order) in rows.into_iter().zip(shares) {
            self.finance.private_credit.banks.get_mut(&order.investor).unwrap().corridor_face+=order.principal;
            self.finance.debts.insert(reference,debt);
            self.finance.bonds.insert(order.id.clone(),super::IssuedBond{order:order.clone(),minute});
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn domestic_war_track(&self,edge:&str,gov:&str)->bool{
        self.finance.works.get(edge).is_none_or(|w|w.government==gov && w.completed()
            && !w.canal && w.arrears==0 && w.concession.is_none() && !self.corridor_paused(w))
    }

    /// Unpaid, already due maintenance only. Quote a complete kit at the
    /// checkout ticks without requiring stock. Settlement still buys it locally.
    pub(in crate::formal_bootstrap) fn rail_upkeep_inquiries(&self, day: i64)
        -> BTreeMap<String, BTreeMap<String, f64>> {
        let mut requests = BTreeMap::<String, BTreeMap<String, f64>>::new();
        let mut spending = BTreeMap::<String, i64>::new();
        let mut receipts = BTreeMap::<String, i64>::new();
        let mut counter = BTreeMap::<String, i64>::new();
        for (edge, row) in &self.finance.works {
            if row.canal || !row.completed() || row.last_day != day || row.arrears <= 0
                || self.corridor_paused(row)
                || self.transport.network().segment(edge).is_none_or(|s| s.prototype_only
                    || s.mode != TransportMode::Rail
                    || s.profile.capacity_units < row.installed_before.saturating_add(row.slots)) {
                continue;
            }
            let Some(node) = self.macro_economy.local.get(&row.center).filter(|m| m.unit == row.unit)
                else { continue };
            let mut lots = row.lots(true);
            for (_, q) in &mut lots { *q *= row.arrears.min(30); }
            let Some(total) = self.macro_economy.factory_service_budget_quote(&row.center, &lots)
                .filter(|&v| v > 0) else { continue };
            let (payer, budget) = if let Some(g) = row.concession.as_ref().filter(|g| g.foreign_operation()) {
                if g.unrecovered > MAX_AMOUNT - total { continue; }
                let Ok(room) = self.concession_funding(g) else { continue };
                (g.investor_account.clone(), room)
            } else {
                let payer = format!("account:treasury:{}", row.government);
                let Ok(room) = self.ledger.opening_cash_available(&payer) else { continue };
                (payer, room.min(self.discretionary_cash(&row.government)))
            };
            let seller = Ledger::market_account_id(&self.macro_economy.markets()[&row.unit].id);
            let used = spending.entry(payer).or_default();
            let received = receipts.entry(seller.clone()).or_default();
            let local = counter.entry(row.center.clone()).or_default();
            if budget - *used < total || self.ledger.room_for_receipt(&seller).unwrap_or(0) - *received < total
                || MAX_AMOUNT - node.receipts_due - *local < total { continue; }
            *used += total;
            *received += total;
            *local += total;
            // The market combines these once with other one-off needs before
            // deducting shelf and inbound stock shared by multiple corridors.
            let cart = requests.entry(row.center.clone()).or_default();
            for (good, milli) in lots {
                *cart.entry(good.into()).or_default() += milli as f64 / 1000.;
            }
        }
        requests
    }

    pub(in crate::formal_bootstrap) fn settle_corridor_works(&mut self,day:i64,minute:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let start = std::time::Instant::now();
        self.settle_municipal_works(day, minute, local)?;
        crate::formal_bootstrap::step::detail_since("corridors.municipal", start);
        let start = std::time::Instant::now();
        self.close_rebuilding_shift(day);
        crate::formal_bootstrap::step::detail_since("corridors.rebuild", start);
        let start = std::time::Instant::now();
        self.prepare_farm_improvements(day, minute, local)?;
        crate::formal_bootstrap::step::detail_since("corridors.farm", start);
        let start = std::time::Instant::now();
        self.settle_rail_recovery(day, minute, local)?;
        crate::formal_bootstrap::step::detail_since("corridors.rail", start);
        let start = std::time::Instant::now();
        self.settle_civil_wire_repairs(minute, local)?;
        crate::formal_bootstrap::step::detail_since("corridors.wire", start);
        let keys=self.finance.works.keys().cloned().collect::<Vec<_>>();
        for edge in keys {
            if self.finance.works[&edge].concession.is_some() && rail_concessions::review(&edge,day) {
                self.review_rail_concession(&edge,day,minute)?;
            }
            let row=&self.finance.works[&edge];
            if row.last_day>=day {continue}
            let row=row.clone();
            let district=row.district.ok_or_else(||invalid("工程无辖区。"))?;
            if self.corridor_paused(&row) {
                // A disputed worksite cannot charge or consume absent labor.
                continue
            }
            if !row.completed() {
                let Some(input)=local.get_mut(&row.center) else{continue};
                if input.classes[0]<=0. {continue}
                let Some(budget)=input.resources.district_budget(district) else{continue};
                let hours=(budget.min(input.hours).floor().max(0.) as u32).min(row.slots*8)
                    .min(row.required_hours()-row.hours);
                if hours==0 {continue}
                let capacity=self.transport.expanded_capacity(&edge,row.slots)?;
                let cost=i64::from(hours)*row.hourly_wage;
                let from=row.concession.as_ref().map(|g|g.investor_account.clone())
                    .unwrap_or(self.ledger.treasury_account(&row.government)?);
                let to=self.ledger.default_account(&format!("cohort:producers:{}:0",row.center)).ok_or_else(||invalid("当地工人账户缺失。"))?;
                if to.cash>MAX_AMOUNT-cost {continue}
                let worker=to.account_id.to_owned();
                let id=format!("corridor-shift:{}:{day}",row.serial);
                let hold=row.payroll_hold();
                self.ledger.batch_payment(&id,&[PaymentLeg{id:&format!("{id}:wage"),from:&from,to:&worker,amount:cost,kind:"wage",reference:&edge}],
                    minute,&BTreeMap::from([(hold.as_str(),cost)]))?;
                *budget-=f64::from(hours);
                input.hours-=f64::from(hours);
                let work=self.finance.works.get_mut(&edge).unwrap();
                work.hours+=hours;
                work.last_day=day;
                if work.completed(){
                    self.transport.install_expanded_capacity(&edge,capacity);
                    if self.gauge_conversion_mandated(&edge){self.transport.commission_regauged(&edge);}
                    self.refresh_administrative_markets();
                }
            } else {
                // Every operating day creates a physical maintenance order. Unfulfilled
                // requirements remain due; they are not counted as performed maintenance.
                let days=row.arrears.saturating_add(1).min(MAX_AMOUNT);
                let mut lots=row.lots(true);
                let n=days.min(30);
                for (_,q) in &mut lots{*q*=n;}
                let invoice=lots.iter().try_fold(0i64,|s,(g,q)| self.macro_economy.construction_input_quote(&row.unit,&row.center,g,*q)
                    .ok().and_then(|a|s.checked_add(a)).filter(|x|*x<=MAX_AMOUNT));
                let mut paid_days=0;
                let foreign=row.concession.as_ref().filter(|g|g.foreign_operation());
                let budget=if let Some(g)=foreign {self.concession_funding(g)?}else{self.discretionary_cash(&row.government)};
                if let Some(total)=invoice.filter(|&v|v<=budget && foreign.is_none_or(|g|g.unrecovered<=MAX_AMOUNT-v)
                    && self.macro_economy.local[&row.center].receipts_due<=MAX_AMOUNT-v){
                    let from=foreign.map(|g|g.investor_account.clone()).unwrap_or(self.ledger.treasury_account(&row.government)?);
                    let market=self.macro_economy.markets()[&row.unit].id.clone();
                    let seller=Ledger::market_account_id(&market);
                    if self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)>=total{
                        let id=format!("corridor-upkeep:{}:{day}",row.serial);
                        let ledger=&mut self.ledger;
                        self.macro_economy.purchase_construction_inputs(&row.unit,&row.center,&lots,|costs|{
                            let ids=lots.map(|(g,_)|format!("{id}:{g}"));
                            let legs=costs.iter().zip(&lots).zip(&ids).map(|((&amount,&(good,_)),id)|
                                PaymentLeg{id,from:&from,to:&seller,amount,kind:"goods",reference:good}).collect::<Vec<_>>();
                            ledger.with_market_seller(&market,|ledger|ledger.batch_payment(&id,&legs,minute,&BTreeMap::new()))
                        })?;
                        if foreign.is_some() {
                            self.finance.works.get_mut(&edge).unwrap().concession.as_mut().unwrap().unrecovered+=total;
                        }
                        paid_days=n;
                    }
                }
                let work=self.finance.works.get_mut(&edge).unwrap();
                work.last_day=day;
                work.arrears=days-paid_days;
            }
        }
        self.settle_rail_loads(day,minute,local)?;
        self.settle_roads(day,minute,local)
    }

    pub(in crate::formal_bootstrap) fn settle_pledged_carrier_fare(&mut self,reservation:u64)->io::Result<()>{
        if self.finance.works.is_empty(){return Ok(())}
        let Some(plan)=self.transport.plan(reservation) else{return Ok(())};
        let Some(carrier)=plan.route().carrier_account_id.clone() else{return Ok(())};
        let receipt=format!("transport:carrier:{reservation}");
        if !self.ledger.has_payment(&receipt,crate::formal_ledger::TRANSPORT_ACCOUNT,&carrier,
            plan.fare_centimes(),"freight",&format!("transport:{reservation}")){return Ok(())}
        self.finance.divide_rail_fares(plan,&mut self.ledger,reservation,&carrier,self.clock.snapshot().total_minutes)?;
        let mut assigned=BTreeMap::<String,i64>::new();
        for (i,l) in plan.route().legs.iter().enumerate(){
            if self.finance.works.contains_key(&l.segment_id){*assigned.entry(l.segment_id.clone()).or_default()+=plan.leg_fare(i);}
        }
        let day=self.clock.current_day();
        let minute=self.clock.snapshot().total_minutes;
        for (edge,mut fare) in assigned{
            let row=&self.finance.works[&edge];
            if !row.completed() || row.subscribed.is_empty(){continue}
            if self.organization(&row.operator).and_then(|org|org.firm.as_ref()).and_then(|f|self.ledger.default_account(f))
                .is_none_or(|a|a.account_id!=carrier){continue}
            let issuer=row.government.clone();
            for id in row.subscribed.keys().cloned().collect::<Vec<_>>(){
                let key=format!("corridor-rent:{id}:{reservation}");
                if let Some(posted)=self.ledger.payment(&key) {fare=fare.saturating_sub(posted.amount);continue}
                let Some(debt)=self.finance.debts.get(&format!("bond:{id}")) else{continue};
                if !debt.defaulted || !debt.late(day) {continue}
                let customs = self.finance.customs_pledges.get(&issuer).filter(|p|p.bond==id)
                    .map_or(0, |p|p.held);
                let already=self.finance.works[&edge].earmarked.get(&id).copied().unwrap_or(0) + customs;
                let due=debt.due(day);
                let unpaid=(due.principal-debt.paid.principal).saturating_add(due.interest-debt.paid.interest);
                let treasury=self.ledger.treasury_account(&issuer)?;
                let available=self.organization(&self.finance.works[&edge].operator).and_then(|org|org.firm.as_ref())
                    .and_then(|firm|self.ledger.default_account(firm)).map_or(0,|a|a.available);
                let n=fare.min(available).min(unpaid.saturating_sub(already)).min(MAX_AMOUNT-self.ledger.default_account(&issuer).unwrap().cash);
                if n<=0{continue}
                self.ledger.transfer(&key,&carrier,&treasury,n,minute,"lease_rent",&edge)?;
                self.ledger.add_corridor_security(&format!("corridor-lien:{id}"),&treasury,n)?;
                *self.finance.works.get_mut(&edge).unwrap().earmarked.entry(id).or_default()+=n;
                fare-=n;
            }
        }
        Ok(())
    }

    pub(super) fn validate_corridor_works(&self,book:&super::Finance)->io::Result<()> {
        let mut ids=BTreeSet::new();
        let active = book.works.iter().map(|(edge, w)| (edge, w, None));
        let closed = book.displaced_works.iter().map(|r| (&r.edge, &r.work, Some(&r.cession)));
        let mut endings = BTreeSet::new();
        for (edge,r,cession) in active.chain(closed) {
            let Some(s)=self.transport.network().segment(edge) else{return Err(invalid("工程引用了不存在的线路。"))};
            if let Some(g)=&r.concession {
                self.validate_rail_grant(r,g)?;
            }
            if s.prototype_only || !matches!(s.mode,TransportMode::Rail|TransportMode::InlandWaterway)
                || r.canal!=(s.mode==TransportMode::InlandWaterway) || r.serial==0 || r.serial>=book.next_corridor_serial() || !ids.insert(r.serial)
                || !(1..=MAX_SLOTS).contains(&r.slots) || r.installed_before==0 || r.installed_before>s.profile.capacity_units
                || !(1..=1_000_000).contains(&r.hourly_wage) || r.hours>r.required_hours()
                || !(1..=MAX_AMOUNT).contains(&r.materials_paid) || !(0..=self.clock.current_day()).contains(&r.last_day)
                || !(0..=r.last_day).contains(&r.arrears) || !r.completed() && r.arrears!=0
                || self.organization(&r.operator).is_none() || !self.recognized_fiscal_owner(&r.government)
                || !r.district.is_some_and(|d|self.administration().get(d).is_some())
                || self.macro_economy.local.get(&r.center).is_none_or(|n|n.unit!=r.unit)
                || r.earmarked.iter().any(|(id,&n)|n<=0 || !r.subscribed.contains_key(id)
                    || !self.ledger.corridor_payroll_reserved(&format!("corridor-lien:{id}"),&format!("account:treasury:{}",r.government),n))
                || r.subscribed.len()>MAX_MEMBERS || r.subscribed.iter().enumerate().any(|(n,(id,_))|
                    id!=&format!("corridor_{}_{}",r.serial,n+1))
                || r.completed() && s.profile.capacity_units<r.installed_before.saturating_add(r.slots)
                || !self.ledger.corridor_payroll_reserved(&r.payroll_hold(), &r.payer(), if cession.is_some() {0} else {r.budget()}){
                return Err(invalid("工程工时、财政预留或线路状态不相符。"));
            }
            if let Some(id) = cession {
                if !endings.insert((edge,id)) || !r.earmarked.is_empty()
                    || !self.territorial_events().iter().any(|e| &e.order.id == id && self.displaced_by(r, e)) {
                    return Err(invalid("终止工程缺少相应的工区割让记录或重复清算。"));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn peace_cession_releases_only_unearned_corridor_payroll() -> io::Result<()> {
    use crate::formal_bootstrap::{WorldBootstrap, organization_registration::{TerritorialChange, TerritorialOrder}};
    use crate::administrative::Occupation;
    let mut world = WorldBootstrap::load()?.create("empire_of_japan")?;
    let japan = "organization:gov_empire_of_japan";
    let usa = "organization:gov_united_states_1900";
    let tokyo = AdminId::from_pixel(4957).unwrap();
    let payer = world.ledger.treasury_account(japan)?;
    let donor = world.named_people().filter_map(|id| world.ledger.default_account(id))
        .find(|a| a.available >= 100).unwrap().account_id.to_owned();
    world.ledger.transfer("case:corridor-budget", &donor, &payer, 100, 0, "employer_reserve", japan)?;
    let (edge, installed_before) = world.transport.network().segments()
        .find(|s| !s.prototype_only && s.mode == TransportMode::Rail && s.profile.capacity_units > 0)
        .map(|s| (s.id.clone(), s.profile.capacity_units)).unwrap();
    let operator = world.organizations().find(|org| org.is_merchant()).unwrap().id.clone();
    let (center, unit) = world.macro_economy.local.iter().next().map(|(k,v)| (k.clone(),v.unit.clone())).unwrap();
    let w = CorridorWork { serial: 1, government: japan.into(), operator: operator.clone(), district: Some(tokyo),
        center, unit, installed_before, slots: 1, hours: 8, hourly_wage: 1, materials_paid: 20, ..Default::default() };
    world.ledger.transfer("corridor-shift:1:0:wage", &payer, &donor, 8, 0, "wage", &edge)?;
    world.ledger.reserve(&w.payroll_hold(), &payer, w.budget())?;
    world.finance.works.insert(edge.clone(), w);
    let before = world.ledger.default_account(japan).unwrap().available;
    let order = TerritorialOrder { id: "diplomacy:cession:case".into(), occupation: Occupation::Unoccupied,
        change: TerritorialChange::Transfer { from: japan.into(), to: usa.into(), regions: [tokyo].into() }};
    world.settle_peace_territory(&[japan.into(), usa.into()], "case", Some(order))?;
    world.close_legacy_displaced_works()?;
    assert_eq!(world.ledger.default_account(japan).unwrap().available, before + 72);
    assert!(!world.finance.works.contains_key(&edge));
    assert_eq!(world.finance.next_corridor_serial(), 2);
    for owner in [japan, &operator] {
        assert_eq!(world.active_carrier_works(owner).count(), 0);
        assert_eq!(world.displaced_carrier_works(owner).next().unwrap().6, 8);
    }
    let mut live = crate::formal_ledger::Retention::default();
    world.finance.retain_corridor_receipts(&world.ledger, &mut live);
    assert!(live.ids.contains("corridor-shift:1:0:wage"));
    let mut book: super::Finance = serde_json::from_value(serde_json::to_value(&world.finance)?)?;
    world.validate_corridor_works(&book)?;
    book.displaced_works.push(book.displaced_works[0].clone());
    assert!(world.validate_corridor_works(&book).is_err());
    Ok(())
}
