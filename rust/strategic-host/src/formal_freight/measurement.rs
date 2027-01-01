//! Cross-market comparisons use a merchant's own completed contracts.
//! Cargo mass limits the pace of learning. It is never a length reading,
//! a certificate from a manufacturer or evidence about a market producer.
use super::*;

const SUBJECT:&str="metric_standards";
const COUNT:usize=5;

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
struct Acceptance {
    lot:u64,
    day:i64,
}

#[derive(Default,Deserialize,Serialize)]
#[serde(transparent)]
pub(in crate::formal_bootstrap) struct Comparisons(BTreeMap<String,Vec<Acceptance>>);

impl Comparisons {
    pub(in crate::formal_bootstrap) fn empty(&self)->bool {self.0.is_empty()}

    pub(in crate::formal_bootstrap) fn mastered(&self,owner:&str,id:&str,day:i64)->bool {
        id==SUBJECT && self.0.get(owner).is_some_and(|v|v.len()==COUNT && v[COUNT-1].day<=day)
    }

    pub(in crate::formal_bootstrap) fn observations(&self,owner:&str)->Option<(&'static str,usize,u32)> {
        let v=self.0.get(owner)?;
        Some((SUBJECT,v.len(),v.last()?.day.try_into().ok()?))
    }

    pub(super) fn pins(&self)->BTreeSet<u64> {
        self.0.values().flatten().map(|v|v.lot).collect()
    }
}

struct Evidence<'a> {
    destination:&'a str,
    good:&'a str,
    day:i64,
    slots:u32,
}

// Discovery plus four comparisons over the original study duration.
// A single load slot gives fewer opportunities than a multi-slot shipment.
fn interval(days:u16,slots:u32)->i64 {
    i64::from(days.div_ceil(COUNT as u16-1))*if slots==1 {2} else {1}
}

impl InitialWorld {
    fn settled_comparison<'a>(&'a self,owner:&str,lot:&'a FreightLot,booking:bool)->Option<Evidence<'a>> {
        let FreightState::Sold {destination,revenue_centimes,..}=&lot.state else {return None};
        let [leg]=lot.dispatches.as_slice() else {return None};
        let firm=self.organization(owner)?;
        if !firm.is_merchant() || firm.firm.as_deref()!=Some(lot.owner.as_str())
            || self.work_opening.organization(&lot.owner)!=Some(owner)
            || firm.place!=lot.origin || !firm.goods.contains(&lot.good)

            || lot.equipment.is_some() || lot.consignee_army.is_some() || !lot.fills().is_empty()
            || lot.quantity_milli<=0 || leg.lost_milli!=0 || leg.ordinary_marine_loss.is_some()
            || leg.refund_centimes!=0 || leg.landed.as_ref()!=Some(destination) || leg.to!=*destination
            || self.transport.network().routing_node(&lot.origin)?!=self.transport.network().routing_node(&leg.from)?
            || self.transport.network().routing_node(&leg.from)?==self.transport.network().routing_node(destination)?
        {return None;}
        let slots=leg.mass_slots?;
        if slots==0 || self.macro_economy.freight_mass(&lot.good).ok()?.slots_milli(lot.quantity_milli).ok()?!=slots {return None;}
        let payer=self.ledger.default_account(&lot.owner)?.account_id;
        let purchase=lot.purchase_reference();
        let sale=lot.sale_reference(destination,self.transport.network());
        let buy_id=format!("purchase:{purchase}");
        let sell_id=format!("sale:{sale}");
        let fare=format!("transport:fare:{}",leg.reservation_id);
        let bought=self.ledger.payment_minute(&buy_id)?;
        let sent=self.ledger.payment_minute(&fare)?;
        let sold=self.ledger.payment_minute(&sell_id)?;
        let market=|place:&str|self.market_unit_at(place).and_then(|u|self.macro_economy.markets().get(u))
            .map(|m|Ledger::market_account_id(&m.id));
        if bought<0 || bought>sent || sent>=sold || sold>self.clock.snapshot().total_minutes
            || leg.posted_fare(&self.ledger,payer).ok()?<=0
            || !self.ledger.has_payment(&buy_id,payer,&market(&lot.origin)?,lot.purchase_centimes,"purchase",&purchase)
            || !self.ledger.has_payment(&sell_id,&market(destination)?,payer,*revenue_centimes,"freight_sale",&sale)
            || booking && [&buy_id,&sell_id,&fare,&format!("spot-freight:{}",lot.id)].into_iter().any(|r|self.ledger.disputed(r))
        {return None;}
        Some(Evidence{destination,good:&lot.good,day:sold/MINUTES_PER_DAY,slots})
    }

    fn measured_sale<'a>(&'a self,owner:&str,lot:&'a FreightLot,booking:bool)->Option<Evidence<'a>> {
        if !matches!(lot.good.as_str(),"steel"|"lumber"|"cotton_cloth"|"wool_cloth"|"machinery"|"railway_equipment") {return None;}
        self.settled_comparison(owner,lot,booking)
    }

    pub(super) fn complete_port_sale(&self,owner:&str,lot:&FreightLot)->bool {
        self.settled_comparison(owner,lot,true).is_some()
    }
    fn accepts_comparison(&self,owner:&str,e:&Evidence<'_>,prior:Option<&Acceptance>)->bool {
        let row=&self.technologies()[SUBJECT];
        if self.industrial_observations_started(owner,SUBJECT) || e.day<=0 || i64::from(row.available_from)>crate::calendar::date_at_day(e.day-1).0
            || !self.retained_prerequisites(owner,row,e.day-1)
            || self.technology_known_by(owner,SUBJECT,e.day-1) {return false;}
        let Some(p)=prior else {return true};
        if e.day-p.day<interval(row.research_days,e.slots) {return false;}
        let Some(previous)=self.freight.lots.get(&p.lot) else {return false};
        let FreightState::Sold {destination,..}=&previous.state else {return false};
        previous.good==e.good && self.transport.network().routing_node(destination)!=self.transport.network().routing_node(e.destination)
    }

    pub(super) fn observe_merchant_measurement(&mut self,id:u64) {
        let lot=&self.freight.lots[&id];
        let Some(owner)=self.work_opening.organization(&lot.owner) else {return};
        let prior=self.technology_v2.comparisons.0.get(owner);
        if !matches!(lot.good.as_str(),"steel"|"lumber"|"cotton_cloth"|"wool_cloth"|"machinery"|"railway_equipment") {return;}
        let day=self.clock.current_day();
        if day>0 && self.technology_known_by(owner,SUBJECT,day-1) {
            if self.measured_sale(owner,lot,true).is_some_and(|e|e.day==day) {
                self.technology_v2.measured.insert(owner.into(),(id,day));
            }
            return;
        }
        if prior.is_some_and(|v|v.len()>=COUNT || v.iter().any(|r|r.lot==id))
            || self.research_committed_from(owner,SUBJECT).is_some()
            || self.technology_known_by(owner,SUBJECT,self.clock.current_day()) {return;}
        let Some(e)=self.measured_sale(owner,lot,true) else {return};
        if e.day!=self.clock.current_day() || !self.accepts_comparison(owner,&e,prior.and_then(|v|v.last())) {return;}
        let row=Acceptance{lot:id,day:e.day};
        self.technology_v2.comparisons.0.entry(owner.into()).or_default().push(row);
    }

    pub(in crate::formal_bootstrap) fn pending_merchant_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        id==SUBJECT && self.technology_v2.comparisons.0.get(owner).is_some_and(|v|
            v.len()+1==COUNT && (0..=interval(self.technologies()[id].research_days,1)).contains(&(day-v[COUNT-2].day))
            && v.iter().all(|r|self.freight.lots.get(&r.lot).and_then(|l|self.measured_sale(owner,l,true)).is_some()))
    }

    // Called only after the ordinary freight validator has checked contracts,
    // carrier payments, route identities, delivered quantities and refunds.
    pub(super) fn validate_merchant_comparisons(&self)->io::Result<()> {
        let bad=||invalid("商号计量观察与原购销货单、运费或到货时间不符");
        let mut used=BTreeSet::new();
        for (owner,&(id,day)) in &self.technology_v2.measured {
            if day<=0 || day>self.clock.current_day() || !used.insert(id)
                || !self.technology_known_by(owner,SUBJECT,day-1)
                || self.freight.lots.get(&id).and_then(|lot|self.measured_sale(owner,lot,false)).is_none_or(|e|e.day!=day)
            {return Err(bad());}
        }
        for (owner,v) in &self.technology_v2.comparisons.0 {
            let paid=self.research_committed_from(owner,SUBJECT);
            if v.is_empty() || v.len()>COUNT || v.len()==COUNT && paid.is_some() {return Err(bad());}
            let mut prior=None;
            for row in v {
                let lot=self.freight.lots.get(&row.lot).ok_or_else(bad)?;
                let evidence=self.measured_sale(owner,lot,false).ok_or_else(bad)?;
                if row.day!=evidence.day || paid.is_some_and(|d|d<row.day) || !used.insert(row.lot)
                    || !self.accepts_comparison(owner,&evidence,prior) {return Err(bad());}
                prior=Some(row);
            }
        }
        Ok(())
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn current_measurement(&self,owner:&str)->Option<i64> {
        let &(id,day)=self.technology_v2.measured.get(owner)?;
        if !(0..28).contains(&(self.clock.current_day()-day)) {return None;}
        self.measured_sale(owner,self.freight.lots.get(&id)?,true).filter(|e|e.day==day).map(|e|e.day)
    }
}
