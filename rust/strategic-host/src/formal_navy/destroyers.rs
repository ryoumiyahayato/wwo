use super::*;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::{Ledger, PaymentLeg, MAX_AMOUNT},
    org_core::parliament::{Bill, is_veto}, transport::operations::Traffic};

// One 500 t escort, at the existing dockyard rates. Construction coal is
// consumed ashore. The new vessel must buy bunker coal before training.
const MATERIALS: [(&str, i64); 3] = [("steel", 350_000), ("coal", 100_000), ("machinery", 5_000)];
const BUILD_DAYS: i64 = 60;
const PREFIX: &str = "fleet:destroyer:";
fn hull() -> ShipComposition { ShipComposition { escorts: 1, ..Default::default() } }

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Commission {
    #[serde(default)]
    pub(super) service:adoption::Service,
    minute: i64,
    market: String,
    prices: [i64; 3],
}

struct Quote {
    unit: String,
    center: String,
    market: String,
    prices: [i64; 3],
    total: i64,
}

impl InitialWorld {
    pub fn commissioned_destroyer(&self, fleet: &str) -> bool {
        fleet.strip_prefix(PREFIX).is_some_and(|id| self.navy.destroyers.contains_key(id)
            && self.navy.shipyards.get(id).is_some_and(|o| o.completed))
    }

    pub(super) fn domestic_yard(&self, owner: &str, port: &str) -> bool {
        let Some(p) = catalogue().ok().and_then(|c| c.ports.get(port)) else {return false};
        p.dockyard && self.port_owner(port).as_deref() == Some(owner)
            && self.naval_harbour_access(owner, port)
            && self.naval_port_district(p).and_then(|d| self.imperial_district(d))
                .is_none_or(|(subject,parent)| owner == parent.organization
                    && self.fiscal_affiliation(subject,parent).is_some_and(|a|
                        a.obligations.military_service && a.can_direct(crate::org_core::SuperiorRight::Command)
                        && a.can_direct(crate::org_core::SuperiorRight::Finance)))
    }

    pub(super) fn naval_demand(&self, owner: &str, port: &str) -> bool {
        if self.naval_blockade_pressure(owner) {return true;}
        let Ok(c) = catalogue() else {return false};
        c.routes.values().filter(|r| r.from_port_id == port || r.to_port_id == port)
            .any(|r| self.transport.reserved_legs(&r.id).any(|leg| leg.moving
                && matches!(leg.traffic, Traffic::Trade | Traffic::PlayerFreight)
                && self.transport.plan(leg.id).is_some_and(|plan|
                    [plan.naval_origin(),plan.route().to.as_str()].into_iter().any(|node|
                        self.administrative_opening.station_district(self.transport.network(),node)
                            .and_then(|d|self.jurisdiction_controller(d)) == Some(owner)))))
    }

    pub(in crate::formal_bootstrap) fn naval_research_subjects(&self, owner: &str)
        -> impl Iterator<Item=&'static str> {
        let yard = self.navy.fleets.values().any(|f| f.government == owner
            && self.domestic_yard(owner,&f.home_port_id) && self.naval_demand(owner,&f.home_port_id));
        let escort = self.navy.fleets.values().any(|f|f.government==owner && self.commissioned_destroyer(&f.id)
            && self.naval_demand(owner,&f.home_port_id));
        yard.then_some("destroyers").into_iter().chain(escort.then_some("convoy_escort"))
            .chain((yard && self.declared_opponent(owner).is_some()).then_some("coastal_submarines"))
            .chain((self.declared_opponent(owner).is_some() && !self.technology_known_by(owner,"ocean_submarines",self.clock.current_day())
                && self.ocean_demand(owner,None)).then_some("ocean_submarines"))
            .chain((escort && self.technology_known_by(owner,"convoy_escort",self.clock.current_day())).then_some("active_sonar"))
    }

    fn destroyer_quote(&self, id: &str, automatic: bool) -> io::Result<Quote> {
        let f = self.navy.fleets.get(id).ok_or_else(||invalid("舰队不存在"))?;
        let owner = &f.government;
        let NavalStation::Port(port) = &f.station else {return Err(invalid("订造驱逐舰须驻港"))};
        if !self.public_works_authorized(owner, (!automatic).then_some(self.player.as_str()))
            || self.navy.convoys.contains_key(id) || f.voyage.is_some() || f.repairing || f.embarked_army.is_some()
            || !self.domestic_yard(owner,port) || !self.technology_known_by(owner,"destroyers",self.clock.current_day())
            || self.navy.shipyards.values().any(|o| o.port_id == *port && !o.completed)
        {return Err(invalid("须有本国空闲船坞、军政及国库授权和驱逐舰技术"));}
        let p = &catalogue()?.ports[port];
        let unit = self.market_unit_at(&p.transport_node_id).unwrap_or(&p.market_unit).to_owned();
        let center = self.stock_center(&unit,&p.transport_node_id);
        let market = self.macro_economy.markets().get(&unit).ok_or_else(||invalid("港市未登记"))?;
        let mut prices = [0;3];
        let mut total = 0i64;
        for (i,(g,q)) in MATERIALS.into_iter().enumerate() {
            prices[i] = self.macro_economy.construction_input_quote(&unit,&center,g,q)?;
            total = total.checked_add(prices[i]).filter(|&n| prices[i]>0 && n<=MAX_AMOUNT)
                .ok_or_else(||invalid("船材报价无效"))?;
        }
        let treasury = self.ledger.default_account(owner).ok_or_else(||invalid("无国库账户"))?;
        let net = i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(treasury.account_id));
        // Simulation policy: one autonomous order may spend at most a tenth
        // of cash left after debt, payroll and existing commitments.
        if i128::from(total) > net / if automatic {10} else {1} || self.military_pay_overdue(owner)
            || self.ledger.room_for_receipt(&Ledger::market_account_id(&market.id)).unwrap_or(MAX_AMOUNT)<total
            || self.macro_economy.local.get(&center).is_none_or(|m|m.receipts_due>MAX_AMOUNT-total)
        {return Err(invalid("造舰可用预算或港市收款额度不足"));}
        Ok(Quote {unit,center,market:market.id.clone(),prices,total})
    }

    pub fn player_destroyer_price(&self,id:&str)->io::Result<i64> {
        self.player_fleet_owner(id)?;
        Ok(self.destroyer_quote(id,false)?.total)
    }

    pub fn order_player_destroyer(&mut self,id:&str,price:i64)->io::Result<()> {
        self.player_fleet_owner(id)?;
        let quote=self.destroyer_quote(id,false)?;
        if price!=quote.total {return Err(invalid("造舰报价已变化"));}
        self.order_destroyer(id,quote)
    }

    fn order_destroyer(&mut self,id:&str,q:Quote)->io::Result<()> {
        let f=&self.navy.fleets[id];
        let owner=f.government.clone();
        let NavalStation::Port(port)=f.station.clone() else {return Err(invalid("舰队已离港"))};
        let minute=self.clock.snapshot().total_minutes;
        // Legacy shipyard IDs are caller-supplied. Never reserve a prefix in
        // older saves or let one such ID abort a later automatic review.
        let key=(self.navy.shipyards.len()..).map(|n|format!("dd:{minute}:{n}")).find(|key|
            !self.navy.shipyards.contains_key(key) && !self.navy.fleets.contains_key(&format!("{PREFIX}{key}"))
            && !self.ledger.has_payment_batch(key) && !self.ledger.retired_order(key)
            && MATERIALS.iter().all(|(g,_)|self.ledger.payment(&format!("{key}:{g}")).is_none()))
            .ok_or_else(||invalid("无可用造舰编号"))?;
        self.review_budget_bill(&owner,Bill::Navy(hull().tonnage()))?;
        let payer=self.ledger.treasury_account(&owner)?;
        let seller=Ledger::market_account_id(&q.market);
        let ids=MATERIALS.map(|(g,_)|format!("{key}:{g}"));
        let ledger=&mut self.ledger;
        self.macro_economy.purchase_construction_inputs(&q.unit,&q.center,&MATERIALS,|prices|{
            if prices!=q.prices.as_slice() {return Err(invalid("船材报价已变化"));}
            let legs:Vec<_>=MATERIALS.iter().enumerate().map(|(i,(good,_))|PaymentLeg {
                id:&ids[i],from:&payer,to:&seller,amount:prices[i],kind:"goods",reference:good
            }).collect();
            ledger.with_market_seller(&q.market,|l|l.batch_payment(&key,&legs,minute,&BTreeMap::new()))
        })?;
        self.navy.shipyards.insert(key.clone(),ShipyardOrder{id:key.clone(),fleet:id.into(),port_id:port,
            ships:hull(),completes_day:self.clock.current_day()+BUILD_DAYS,completed:false});
        self.navy.destroyers.insert(key,Commission{minute,market:q.market,prices:q.prices,service:Default::default()});
        Ok(())
    }

    pub(super) fn review_destroyers(&mut self,day:i64,ids:&[String])->io::Result<()> {
        let mut considered=BTreeSet::new();
        for id in ids {
            let f=&self.navy.fleets[id];
            let owner=f.government.clone();
            if self.player_directs(&owner) || !self.technology_known_by(&owner,"destroyers",day)
                || self.license_research_stopped(&owner) || self.fiscal_standing(&owner).is_some_and(|s|s.under_pressure)
                || self.navy.convoys.contains_key(id) || !self.public_works_authorized(&owner,None) || f.voyage.is_some() || f.repairing
                || f.embarked_army.is_some() {continue;}
            let NavalStation::Port(port)=&f.station else {continue};
            if self.commissioned_destroyer(id) {
                if f.readiness_bp<10000 && self.naval_harbour_access(&owner,port) {
                    let need=f.daily_coal_milli()*(u64::from(10000-f.readiness_bp).div_ceil(250)+10);
                    self.funded_patrol_coaling(&owner,id,&catalogue()?.ports[port],need)?;
                }
                continue;
            }
            // One local picket per threatened or trading dockyard. Revisit weekly.
            if day.rem_euclid(7)!=0 || considered.contains(&owner)
                || self.navy.destroyers.keys().any(|key|self.navy.shipyards[key].port_id==*port
                    && self.navy.fleets[&self.navy.shipyards[key].fleet].government==owner)
                || !self.naval_demand(&owner,port) {continue;}
            let Ok(q)=self.destroyer_quote(id,true) else {continue};
            considered.insert(owner);
            if let Err(e)=self.order_destroyer(id,q) {
                if !is_veto(&e) {return Err(e);}
            }
        }
        Ok(())
    }

    pub fn bunker_player_destroyer(&mut self,id:&str)->io::Result<()> {
        let owner=self.player_fleet_owner(id)?;
        let f=&self.navy.fleets[id];
        let NavalStation::Port(p)=&f.station else {return Err(invalid("补煤须驻港"))};
        if !self.commissioned_destroyer(id) || !self.public_works_authorized(&owner,Some(&self.player))
            || f.voyage.is_some() || !self.naval_harbour_access(&owner,p)
            || f.fuel_milli>=60*f.daily_coal_milli() {return Err(invalid("当前无法补煤"));}
        if !self.funded_patrol_coaling(&owner,id,&catalogue()?.ports[p],60*f.daily_coal_milli())? {
            return Err(invalid("本港煤炭或可用预算不足"));
        }
        Ok(())
    }

    pub(super) fn deliver_destroyer(&mut self,key:&str) {
        let o=&self.navy.shipyards[key];
        let owner=self.navy.fleets[&o.fleet].government.clone();
        if !self.domestic_yard(&owner,&o.port_id) {return;}
        let id=format!("{PREFIX}{key}");
        self.navy.fleets.insert(id.clone(),NavalFleet{id,government:owner,home_port_id:o.port_id.clone(),
            station:NavalStation::Port(o.port_id.clone()),ships:hull(),integrity_bp:10000,readiness_bp:0,
            fuel_milli:0,voyage:None,repairing:false,blockade_target:None,embarked_army:None,opening_theater:String::new()});
        self.navy.shipyards.get_mut(key).unwrap().completed=true;
        self.navy.destroyers.get_mut(key).unwrap().service.delivered=Some(self.clock.current_day());
    }

    pub(in crate::formal_bootstrap) fn destroyer_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.navy.destroyers.keys().flat_map(|id|MATERIALS.map(|(g,_)|format!("{id}:{g}")))
            .chain(self.submarine_receipts())
            .chain(self.sonar_receipts())
    }

    pub(super) fn validate_destroyer_orders(&self)->io::Result<()> {
        for (key,c) in &self.navy.destroyers {
            let o=self.navy.shipyards.get(key).ok_or_else(||invalid("缺失驱逐舰订单"))?;
            let sponsor=self.navy.fleets.get(&o.fleet).ok_or_else(||invalid("缺失订舰舰队"))?;
            let owner=&sponsor.government;
            let payer=format!("account:treasury:{owner}");
            let seller=Ledger::market_account_id(&c.market);
            let day=c.minute/MINUTES_PER_DAY;
            let delivered=self.navy.fleets.get(&format!("{PREFIX}{key}"));
            if !(0..=self.clock.snapshot().total_minutes).contains(&c.minute)
                || !c.service.valid(o,self.clock.current_day(),true)
                || !key.strip_prefix(&format!("dd:{}:",c.minute)).is_some_and(|n|n.parse::<u64>().is_ok_and(|v|v.to_string()==n))
                || !self.ledger.has_payment_batch(key) || o.ships!=hull()
                || o.completes_day!=day+BUILD_DAYS || !self.technology_known_by(owner,"destroyers",day)
                || o.completed!=delivered.is_some() || o.completed && o.completes_day>self.clock.current_day()
                || delivered.is_some_and(|f| f.government!=*owner || f.home_port_id!=o.port_id || f.ships!=hull())
                || MATERIALS.iter().enumerate().any(|(i,(g,_))|{
                    let payment=format!("{key}:{g}");
                    c.prices[i]<=0 || self.ledger.payment_minute(&payment)!=Some(c.minute)
                        || !self.ledger.has_payment(&payment,&payer,&seller,c.prices[i],"goods",g)
                })
            {return Err(invalid("驱逐舰合同、技术、交付或付款记录不符"));}
        }
        if self.navy.fleets.keys().any(|id|id.starts_with(PREFIX) && !self.commissioned_destroyer(id)) {
            return Err(invalid("驱逐舰缺少原订单"));
        }
        Ok(())
    }
}
